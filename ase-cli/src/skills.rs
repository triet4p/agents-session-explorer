//! `ase skills` — install the Agent Skill bundled with this executable.
//!
//! The payload is embedded from the build tree's `skills/` directory, so an
//! extracted `ase.exe` carries its own instructions. Install writes only below
//! `<cwd>/.agents/skills/<name>`; it never searches a parent, home, or the
//! source tree, reads a profile or session, or opens a socket.
//!
//! Existing data is never overwritten. The command pre-checks the destination
//! and then relies on exclusive file creation, so a racing writer produces a
//! conflict instead of a replacement.

use ase_core::{err, Result};
use crate::cli_option::has;
use crate::cli_output::{emit, outln};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const SKILL_NAME: &str = "ase-session-evidence";
const TARGET_PARENT: &str = ".agents/skills";
const PAYLOAD: &[(&str, &str)] = &[
    (
        "SKILL.md",
        include_str!("../../skills/ase-session-evidence/SKILL.md"),
    ),
    (
        "references/evidence-workflow.md",
        include_str!("../../skills/ase-session-evidence/references/evidence-workflow.md"),
    ),
];

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

pub(crate) fn skills_usage() {
    crate::help::print_entry_header(&["skills"]);
    outln!();
    crate::help::print_children(&["skills"]);
    outln!();
    outln!("The payload is embedded at build time from the source tree's skills/");
    outln!("directory. `ase skills install` writes it below the caller's current");
    outln!("directory; no parent, home, profile, session, or network is consulted.");
}

pub(crate) fn skills_install_usage() {
    crate::help::print_entry_header(&["skills", "install"]);
    outln!();
    outln!("ase skills install [--json]");
    outln!("  Writes .agents/skills/{SKILL_NAME} under the current working directory.");
    outln!("  Re-running against identical files reports already_installed and writes");
    outln!("  nothing. A differing, extra, missing, mis-typed, or case-conflicting entry");
    outln!("  is refused with a nonzero exit and left untouched. Reparse points on the");
    outln!("  destination path are refused.");
}

pub fn run(args: &[String]) -> Result<()> {
    let Some(sub) = args.first().map(String::as_str) else {
        skills_usage();
        return Ok(());
    };
    if matches!(sub, "--help" | "-h") {
        skills_usage();
        return Ok(());
    }
    match sub {
        "install" => install(&args[1..]),
        other => Err(err(format!("unknown skills command: {other}"))),
    }
}

fn install(args: &[String]) -> Result<()> {
    if let Some(extra) = args.iter().find(|arg| arg.as_str() != "--json") {
        return Err(err(format!(
            "skills install: unexpected argument {extra}; only --json is accepted"
        )));
    }
    let json_output = has(args, "--json");
    validate_payload()?;
    let cwd = std::env::current_dir()
        .map_err(|e| err(format!("skills install: cannot read the current directory: {e}")))?;
    let skills_root = TARGET_PARENT
        .split('/')
        .fold(cwd.clone(), |path, part| path.join(part));
    let agents = skills_root
        .parent()
        .ok_or_else(|| err("skills install: cannot build the destination path"))?
        .to_path_buf();
    let skill_dir = skills_root.join(SKILL_NAME);

    check_destination(&agents)?;
    check_destination(&skills_root)?;
    check_destination(&skill_dir)?;
    if let Some(conflict) = case_conflict(&skills_root)? {
        return Err(err(format!(
            "skills install: {} conflicts by case with existing {conflict}; left unchanged",
            skill_dir.display()
        )));
    }

    let mut created = Created::default();
    let outcome = if path_exists(&skill_dir)? {
        match compare_tree(&skill_dir)? {
            TreeCheck::Identical => Outcome::AlreadyInstalled,
            TreeCheck::Conflict(reason) => {
                return Err(err(format!(
                    "skills install: {} already exists and differs ({reason}); left unchanged",
                    skill_dir.display()
                )))
            }
        }
    } else {
        write_payload(&agents, &skills_root, &skill_dir, &mut created).map_err(|e| {
            created.cleanup();
            e
        })?;
        Outcome::Installed
    };

    let total: usize = PAYLOAD.iter().map(|(_, body)| body.len()).sum();
    let files: Vec<Value> = PAYLOAD
        .iter()
        .map(|(rel, body)| json!({"path": rel, "bytes": body.len()}))
        .collect();
    let target = skill_dir.display().to_string();
    if json_output {
        emit(
            &json!({
                "status": outcome.status(),
                "skill": SKILL_NAME,
                "target": target,
                "files": files,
            }),
            args,
        );
    } else {
        outln!(
            "skills: {} {SKILL_NAME} at {target} ({} file(s), {total} bytes)",
            outcome.verb(),
            PAYLOAD.len()
        );
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Outcome {
    Installed,
    AlreadyInstalled,
}

impl Outcome {
    fn status(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::AlreadyInstalled => "already_installed",
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::AlreadyInstalled => "already installed",
        }
    }
}

#[derive(Default)]
struct Created {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
}

impl Created {
    fn cleanup(&mut self) {
        for file in self.files.drain(..).rev() {
            let _ = fs::remove_file(file);
        }
        for dir in self.dirs.drain(..).rev() {
            let _ = fs::remove_dir(dir);
        }
    }
}

fn path_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(err(format!(
            "skills install: cannot inspect {}: {e}",
            path.display()
        ))),
    }
}

fn is_reparse(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Refuse anything on the destination path that is not a real directory:
/// files, symlinks, junctions, and other reparse points are conflicts.
fn check_destination(path: &Path) -> Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(err(format!(
                "skills install: cannot inspect {}: {e}",
                path.display()
            )))
        }
    };
    if is_reparse(&metadata) {
        return Err(err(format!(
            "skills install: {} is a symlink or reparse point; refused",
            path.display()
        )));
    }
    if !metadata.is_dir() {
        return Err(err(format!(
            "skills install: {} exists and is not a directory; refused",
            path.display()
        )));
    }
    Ok(())
}

enum TreeCheck {
    Identical,
    Conflict(String),
}

fn compare_tree(skill_dir: &Path) -> Result<TreeCheck> {
    let actual = collect_tree(skill_dir)?;
    let expected: BTreeMap<&str, &str> = PAYLOAD.iter().copied().collect();
    for (rel, body) in &expected {
        match actual.get(*rel) {
            Some(existing) if existing.as_slice() == body.as_bytes() => {}
            Some(_) => return Ok(TreeCheck::Conflict(format!("{rel} was modified"))),
            None => {
                if let Some((found, _)) = actual
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(rel))
                {
                    return Ok(TreeCheck::Conflict(format!(
                        "{found} conflicts by case with {rel}"
                    )));
                }
                return Ok(TreeCheck::Conflict(format!("{rel} is missing")));
            }
        }
    }
    for name in actual.keys() {
        if expected.contains_key(name.as_str()) {
            continue;
        }
        if let Some(wanted) = expected
            .keys()
            .find(|wanted| wanted.eq_ignore_ascii_case(name.as_str()))
        {
            return Ok(TreeCheck::Conflict(format!(
                "{name} conflicts by case with {wanted}"
            )));
        }
        return Ok(TreeCheck::Conflict(format!("unexpected entry {name}")));
    }
    Ok(TreeCheck::Identical)
}

/// Build the target tree, refusing to replace anything. Each file is created
/// with an exclusive open, so an existing file or a racing writer is a conflict
/// rather than an overwrite.
fn write_payload(
    agents: &Path,
    skills_root: &Path,
    skill_dir: &Path,
    created: &mut Created,
) -> Result<()> {
    create_dir(agents, created)?;
    create_dir(skills_root, created)?;
    create_dir(skill_dir, created)?;
    for (rel, body) in PAYLOAD {
        let path = joined(skill_dir, rel);
        if let Some(parent) = path.parent() {
            create_dir(parent, created)?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| {
                err(format!(
                    "skills install: cannot create {}: {e}; no existing data was replaced",
                    path.display()
                ))
            })?;
        file.write_all(body.as_bytes()).map_err(|e| {
            err(format!(
                "skills install: cannot write {}: {e}",
                path.display()
            ))
        })?;
        created.files.push(path);
    }
    Ok(())
}

fn create_dir(path: &Path, created: &mut Created) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {
            created.dirs.push(path.to_path_buf());
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let metadata = fs::symlink_metadata(path).map_err(|e| {
                err(format!(
                    "skills install: cannot inspect {}: {e}",
                    path.display()
                ))
            })?;
            if is_reparse(&metadata) || !metadata.is_dir() {
                return Err(err(format!(
                    "skills install: {} appeared as a file, link, or reparse point; refused",
                    path.display()
                )));
            }
            Ok(())
        }
        Err(e) => Err(err(format!(
            "skills install: cannot create {}: {e}",
            path.display()
        ))),
    }
}

fn joined(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in rel.split('/') {
        path.push(part);
    }
    path
}

fn collect_tree(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|e| {
            err(format!(
                "skills install: cannot read {}: {e}; left unchanged",
                dir.display()
            ))
        })?;
        for entry in entries {
            let entry = entry.map_err(|e| {
                err(format!(
                    "skills install: cannot read {}: {e}; left unchanged",
                    dir.display()
                ))
            })?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let metadata = fs::symlink_metadata(entry.path()).map_err(|e| {
                err(format!(
                    "skills install: cannot inspect {}: {e}; left unchanged",
                    entry.path().display()
                ))
            })?;
            if is_reparse(&metadata) {
                return Err(err(format!(
                    "skills install: {} is a symlink or reparse point; refused",
                    entry.path().display()
                )));
            }
            if metadata.is_dir() {
                stack.push((entry.path(), rel));
            } else if metadata.is_file() {
                let bytes = fs::read(entry.path()).map_err(|e| {
                    err(format!(
                        "skills install: cannot read {}: {e}; left unchanged",
                        entry.path().display()
                    ))
                })?;
                out.insert(rel, bytes);
            } else {
                return Err(err(format!(
                    "skills install: {} is not a regular file or directory; refused",
                    entry.path().display()
                )));
            }
        }
    }
    Ok(out)
}

fn case_conflict(skills_root: &Path) -> Result<Option<String>> {
    if !path_exists(skills_root)? {
        return Ok(None);
    }
    let entries = fs::read_dir(skills_root).map_err(|e| {
        err(format!(
            "skills install: cannot read {}: {e}",
            skills_root.display()
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| {
            err(format!(
                "skills install: cannot read {}: {e}",
                skills_root.display()
            ))
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != SKILL_NAME && name.eq_ignore_ascii_case(SKILL_NAME) {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// Payload paths are fixed at compile time; validating them keeps a future
/// payload edit from escaping the target or colliding with Windows path rules.
fn validate_payload() -> Result<()> {
    validate_skill_name(SKILL_NAME)?;
    let mut seen: Vec<String> = Vec::new();
    for (rel, _) in PAYLOAD {
        validate_relpath(rel)?;
        if seen.iter().any(|other| other.eq_ignore_ascii_case(rel)) {
            return Err(err(format!(
                "skills install: payload path {rel} duplicates another entry by case"
            )));
        }
        seen.push((*rel).to_string());
    }
    Ok(())
}

fn validate_skill_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name.len() <= 64
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        });
    if valid {
        Ok(())
    } else {
        Err(err(format!(
            "skills install: invalid skill name {name:?} (expected lowercase words joined by single hyphens)"
        )))
    }
}

fn validate_relpath(rel: &str) -> Result<()> {
    let fail = |reason: &str| {
        Err(err(format!(
            "skills install: unsafe payload path {rel:?}: {reason}"
        )))
    };
    if rel.is_empty() {
        return fail("empty");
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return fail("absolute path");
    }
    if rel.contains('\\') {
        return fail("backslash separator");
    }
    if rel.contains(':') {
        return fail("drive prefix or alternate data stream");
    }
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return fail("empty, current, or parent component");
        }
        if part.ends_with('.') || part.ends_with(' ') {
            return fail("Windows strips a trailing dot or space");
        }
        let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit());
        if reserved {
            return fail("reserved Windows device name");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{joined, validate_relpath, validate_skill_name, PAYLOAD, SKILL_NAME, TARGET_PARENT};
    use std::path::Path;

    #[test]
    fn test_embedded_payload_matches_the_expected_shape() {
        assert!(validate_skill_name(SKILL_NAME).is_ok());
        assert_eq!(TARGET_PARENT, ".agents/skills");
        assert_eq!(PAYLOAD.len(), 2);
        assert_eq!(PAYLOAD[0].0, "SKILL.md");
        assert!(PAYLOAD[0].1.starts_with("---\nname: ase-session-evidence\n"));
        assert!(PAYLOAD.iter().all(|(rel, body)| {
            validate_relpath(rel).is_ok() && !body.is_empty()
        }));
    }

    #[test]
    fn test_unsafe_payload_paths_are_refused() {
        for rel in [
            "",
            "/absolute",
            "\\absolute",
            "../escape",
            "references/../../escape",
            "references\\escape",
            "C:/escape",
            "references/../../x:stream",
            "references//empty",
            "references/.",
            "references/name.",
            "references/name ",
            "CON",
            "references/LPT1.md",
        ] {
            assert!(validate_relpath(rel).is_err(), "{rel:?} was accepted");
        }
        for rel in ["SKILL.md", "references/evidence-workflow.md"] {
            assert!(validate_relpath(rel).is_ok(), "{rel:?} was refused");
        }
    }

    #[test]
    fn test_skill_name_rejects_uppercase_and_separators() {
        for name in ["", "Ase", "ase_skill", "ase/../skill", "ase--skill", "-ase", "ase-"] {
            assert!(validate_skill_name(name).is_err(), "{name:?} was accepted");
        }
        assert!(validate_skill_name("ase-session-evidence").is_ok());
    }

    #[test]
    fn test_payload_join_stays_below_the_skill_directory() {
        let joined = joined(Path::new("root"), "references/evidence-workflow.md");
        assert!(joined.starts_with(Path::new("root")));
        assert_eq!(joined, Path::new("root").join("references").join("evidence-workflow.md"));
    }
}
