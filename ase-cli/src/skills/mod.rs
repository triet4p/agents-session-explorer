//! `ase skills` — install the Agent Skill set bundled with this executable.
//!
//! The payload is embedded from the build tree's `skills/` directory, so an
//! extracted `ase.exe` carries its own instructions. Install writes only below
//! `<cwd>/.agents/skills/<name>`; it never searches a parent, home, or the
//! source tree, reads a profile or session, or opens a socket.
//!
//! A fresh install writes the whole set. Re-running against identical bytes
//! writes nothing. A known earlier install is upgraded only after every one of
//! its files is recognized by size and SHA-256; user data, edited files, extra
//! entries, wrong path types, reparse points, and case conflicts are refused
//! before any write. Each replacement is staged beside the target and swapped,
//! so a mid-run error restores the previous owned directories.

use crate::cli_option::has;
use crate::cli_output::{emit, outln};
use ase_core::{err, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use apply::{apply_plan, case_conflict, check_destination, collect_tree, is_reparse, path_exists};

const TARGET_PARENT: &str = ".agents/skills";
const RELEASE_VERSION: &str = env!("CARGO_PKG_VERSION");

struct SkillPayload {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
}

const SKILLS: &[SkillPayload] = &[
    SkillPayload {
        name: "ase-session-evidence",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../skills/ase-session-evidence/SKILL.md"),
            ),
            (
                "references/lookup-workflow.md",
                include_str!("../../../skills/ase-session-evidence/references/lookup-workflow.md"),
            ),
        ],
    },
    SkillPayload {
        name: "ase-work-trace",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../skills/ase-work-trace/SKILL.md"),
            ),
            (
                "references/work-trace.md",
                include_str!("../../../skills/ase-work-trace/references/work-trace.md"),
            ),
        ],
    },
    SkillPayload {
        name: "ase-scope-reporting",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../skills/ase-scope-reporting/SKILL.md"),
            ),
            (
                "references/activity-reporting.md",
                include_str!(
                    "../../../skills/ase-scope-reporting/references/activity-reporting.md"
                ),
            ),
        ],
    },
    SkillPayload {
        name: "ase-pattern-cohort",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../skills/ase-pattern-cohort/SKILL.md"),
            ),
            (
                "references/pattern-cohort.md",
                include_str!("../../../skills/ase-pattern-cohort/references/pattern-cohort.md"),
            ),
        ],
    },
    SkillPayload {
        name: "ase-evidence-sharing",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../skills/ase-evidence-sharing/SKILL.md"),
            ),
            (
                "references/sharing-workflow.md",
                include_str!("../../../skills/ase-evidence-sharing/references/sharing-workflow.md"),
            ),
            (
                "references/judge-llm.md",
                include_str!("../../../skills/ase-evidence-sharing/references/judge-llm.md"),
            ),
        ],
    },
    SkillPayload {
        name: "ase-all-description",
        files: &[
            (
                "SKILL.md",
                include_str!("../../../skills/ase-all-description/SKILL.md"),
            ),
            (
                "references/command-tree.md",
                include_str!("../../../skills/ase-all-description/references/command-tree.md"),
            ),
            (
                "references/routing-and-install.md",
                include_str!(
                    "../../../skills/ase-all-description/references/routing-and-install.md"
                ),
            ),
            (
                "references/commands-evidence.md",
                include_str!("../../../skills/ase-all-description/references/commands-evidence.md"),
            ),
            (
                "references/commands-work-analytics.md",
                include_str!(
                    "../../../skills/ase-all-description/references/commands-work-analytics.md"
                ),
            ),
            (
                "references/commands-sharing.md",
                include_str!("../../../skills/ase-all-description/references/commands-sharing.md"),
            ),
            (
                "references/commands-fixtures.md",
                include_str!("../../../skills/ase-all-description/references/commands-fixtures.md"),
            ),
        ],
    },
];

struct KnownFile {
    rel: &'static str,
    bytes: usize,
    sha256: &'static str,
}

struct KnownSkill {
    name: &'static str,
    files: &'static [KnownFile],
}

struct KnownSet {
    skills: &'static [KnownSkill],
}

/// Recognized earlier installs. Ownership is proven by every file's size and
/// digest, never by a directory name.
const KNOWN_SETS: &[KnownSet] = &[
    KnownSet {
        skills: &[KnownSkill {
            name: "ase-session-evidence",
            files: &[
                KnownFile {
                    rel: "SKILL.md",
                    bytes: 2059,
                    sha256: "3f4cdeee01a34dee7c53b529b607a0adbb35d1ebd5077ea0cd773fa582989454",
                },
                KnownFile {
                    rel: "references/evidence-workflow.md",
                    bytes: 2926,
                    sha256: "a9ef59a681beab5bda7ac88b7ad07b70337b042a0f971564406a98c0b453e832",
                },
            ],
        }],
    },
    KnownSet {
        skills: &[
            KnownSkill {
                name: "ase-all-description",
                files: &[
                    KnownFile {
                        rel: "SKILL.md",
                        bytes: 536,
                        sha256: "e1788e78de52127e45ff0bebec044d2862e2342a7ac98e5b7ff7626cb2f394b7",
                    },
                    KnownFile {
                        rel: "references/command-map.md",
                        bytes: 205,
                        sha256: "d7e23620dabf70b346e80ce1bb28f15fcd0eb1c07e35b1c685e99bd58af29cd4",
                    },
                ],
            },
            KnownSkill {
                name: "ase-retired-guide",
                files: &[KnownFile {
                    rel: "SKILL.md",
                    bytes: 347,
                    sha256: "96908e1d0a79956365fe6285d29783508b25479a83c4301684e3d8a5ad224500",
                }],
            },
        ],
    },
];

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
    outln!("  Writes these bundled skills below .agents/skills:");
    for skill in SKILLS {
        outln!("    {}", skill.name);
    }
    outln!("  Re-running against identical files reports already_installed and writes");
    outln!("  nothing. A known earlier install is upgraded only when every owned file");
    outln!("  matches a known release; obsolete bundled files and skills are removed.");
    outln!("  User skills, edited or extra files, case conflicts, wrong path types,");
    outln!("  and reparse points are left untouched and reported with a nonzero exit");
    outln!("  before any write. There is no --target; change directory first.");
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
    let cwd = std::env::current_dir().map_err(|e| {
        err(format!(
            "skills install: cannot read the current directory: {e}"
        ))
    })?;
    let plan = plan_install(&cwd)?;
    let report = apply_plan(plan)?;

    if json_output {
        emit(&report_json(&report), args);
    } else {
        print_text(&report);
    }
    Ok(())
}

struct Plan {
    agents: PathBuf,
    skills_root: PathBuf,
    create_agents: bool,
    create_skills: bool,
    entries: Vec<PlanEntry>,
    removals: Vec<Removal>,
}

enum PlanEntry {
    New(&'static SkillPayload),
    Current(&'static SkillPayload),
    Upgrade(&'static SkillPayload, &'static KnownSkill),
}

struct Removal {
    known: &'static KnownSkill,
}

fn plan_install(cwd: &Path) -> Result<Plan> {
    let skills_root = TARGET_PARENT
        .split('/')
        .fold(cwd.to_path_buf(), |path, part| path.join(part));
    let agents = skills_root
        .parent()
        .ok_or_else(|| err("skills install: cannot build the destination path"))?
        .to_path_buf();

    check_destination(&agents)?;
    check_destination(&skills_root)?;
    let create_agents = !path_exists(&agents)?;
    let create_skills = !path_exists(&skills_root)?;

    let mut expected: BTreeSet<String> = SKILLS.iter().map(|s| s.name.to_string()).collect();
    for set in KNOWN_SETS {
        for skill in set.skills {
            expected.insert(skill.name.to_string());
        }
    }
    if let Some(conflict) = case_conflict(&skills_root, &expected)? {
        return Err(err(format!(
            "skills install: {} conflicts by case with a bundled skill; left unchanged. \
             Rename or remove it, then rerun.",
            skills_root.join(&conflict).display()
        )));
    }

    let current_names: BTreeSet<&str> = SKILLS.iter().map(|skill| skill.name).collect();
    let mut entries = Vec::new();
    let mut conflicts = Vec::new();
    for skill in SKILLS {
        let target = skills_root.join(skill.name);
        match inspect_target(&target)? {
            TargetState::Missing => entries.push(PlanEntry::New(skill)),
            TargetState::Directory(tree) => {
                if current_difference(&tree, skill).is_none() {
                    entries.push(PlanEntry::Current(skill));
                } else if let Some(known) = known_match(skill.name, &tree) {
                    entries.push(PlanEntry::Upgrade(skill, known));
                } else {
                    let reason = current_difference(&tree, skill)
                        .unwrap_or_else(|| "does not match a known installed release".to_string());
                    conflicts.push(format!("{} differs ({reason})", target.display()));
                }
            }
        }
    }

    let mut removals = Vec::new();
    for set in KNOWN_SETS {
        for known in set.skills {
            if current_names.contains(known.name) {
                continue;
            }
            let target = skills_root.join(known.name);
            match inspect_target(&target)? {
                TargetState::Missing => {}
                TargetState::Directory(tree) => {
                    if known_matches(&tree, known) {
                        removals.push(Removal { known });
                    } else {
                        conflicts.push(format!(
                            "{} differs from a known owned install; left unchanged",
                            target.display()
                        ));
                    }
                }
            }
        }
    }

    if !conflicts.is_empty() {
        return Err(err(format!(
            "skills install: cannot install the set; no files were written:\n  {}\n\
             Move or rename the conflicting entries, then rerun.",
            conflicts.join("\n  ")
        )));
    }

    Ok(Plan {
        agents,
        skills_root,
        create_agents,
        create_skills,
        entries,
        removals,
    })
}

enum TargetState {
    Missing,
    Directory(BTreeMap<String, Vec<u8>>),
}

fn inspect_target(path: &Path) -> Result<TargetState> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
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
            Ok(TargetState::Directory(collect_tree(path)?))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(TargetState::Missing),
        Err(e) => Err(err(format!(
            "skills install: cannot inspect {}: {e}",
            path.display()
        ))),
    }
}

fn known_match(name: &str, tree: &BTreeMap<String, Vec<u8>>) -> Option<&'static KnownSkill> {
    KNOWN_SETS
        .iter()
        .flat_map(|set| set.skills)
        .find(|known| known.name == name && known_matches(tree, known))
}

fn known_matches(tree: &BTreeMap<String, Vec<u8>>, known: &KnownSkill) -> bool {
    if tree.len() != known.files.len() {
        return false;
    }
    known.files.iter().all(|file| {
        tree.get(file.rel)
            .is_some_and(|body| body.len() == file.bytes && sha256(body) == file.sha256)
    })
}

fn sha256(bytes: &[u8]) -> String {
    ase_work::sha256_hex(bytes)
}

fn current_difference(tree: &BTreeMap<String, Vec<u8>>, skill: &SkillPayload) -> Option<String> {
    let expected: BTreeMap<&str, &str> = skill.files.iter().copied().collect();
    for (rel, body) in &expected {
        match tree.get(*rel) {
            Some(existing) if existing.as_slice() == body.as_bytes() => {}
            Some(_) => return Some(format!("{rel} was modified")),
            None => {
                if let Some((found, _)) =
                    tree.iter().find(|(name, _)| name.eq_ignore_ascii_case(rel))
                {
                    return Some(format!("{found} conflicts by case with {rel}"));
                }
                return Some(format!("{rel} is missing"));
            }
        }
    }
    for name in tree.keys() {
        if expected.contains_key(name.as_str()) {
            continue;
        }
        if let Some(wanted) = expected
            .keys()
            .find(|wanted| wanted.eq_ignore_ascii_case(name.as_str()))
        {
            return Some(format!("{name} conflicts by case with {wanted}"));
        }
        return Some(format!("unexpected entry {name}"));
    }
    None
}

struct Report {
    status: &'static str,
    skills: Vec<SkillReport>,
    warnings: Vec<String>,
}

struct SkillReport {
    name: &'static str,
    status: &'static str,
    target: PathBuf,
    files: Vec<(String, usize)>,
}

fn report_json(report: &Report) -> Value {
    let skills: Vec<Value> = report
        .skills
        .iter()
        .map(|skill| {
            let files: Vec<Value> = skill
                .files
                .iter()
                .map(|(path, bytes)| json!({"path": path, "bytes": bytes}))
                .collect();
            json!({
                "name": skill.name,
                "status": skill.status,
                "target": skill.target.display().to_string(),
                "files": files,
            })
        })
        .collect();
    json!({
        "command": "skills install",
        "status": report.status,
        "version": RELEASE_VERSION,
        "skills": skills,
        "warnings": report.warnings,
    })
}

fn print_text(report: &Report) {
    let files: usize = report.skills.iter().map(|skill| skill.files.len()).sum();
    let bytes: usize = report
        .skills
        .iter()
        .flat_map(|skill| skill.files.iter())
        .map(|(_, bytes)| *bytes)
        .sum();
    let root = report
        .skills
        .first()
        .and_then(|skill| skill.target.parent())
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let verb = match report.status {
        "installed" => "installed",
        "upgraded" => "upgraded",
        _ => "already installed",
    };
    outln!(
        "skills: {verb} {} skill(s) at {root} ({files} file(s), {bytes} bytes)",
        report.skills.len()
    );
    for skill in &report.skills {
        let label = skill.status.replace('_', " ");
        outln!("  {}: {label} ({} file(s))", skill.name, skill.files.len());
    }
    for warning in &report.warnings {
        outln!("  warning: {warning}");
    }
}

fn validate_payload() -> Result<()> {
    let mut names: Vec<&str> = Vec::new();
    for skill in SKILLS {
        validate_skill_name(skill.name)?;
        if names
            .iter()
            .any(|other| other.eq_ignore_ascii_case(skill.name))
        {
            return Err(err(format!(
                "skills install: payload skill {} duplicates another entry by case",
                skill.name
            )));
        }
        names.push(skill.name);
        let mut seen: Vec<&str> = Vec::new();
        for (rel, _) in skill.files {
            validate_relpath(rel)?;
            if seen.iter().any(|other| other.eq_ignore_ascii_case(rel)) {
                return Err(err(format!(
                    "skills install: payload path {rel} duplicates another entry by case"
                )));
            }
            seen.push(rel);
        }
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

mod apply;
#[cfg(test)]
mod tests;
