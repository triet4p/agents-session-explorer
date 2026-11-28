//! Synthetic naming and delegation fixtures for metadata-only audits.

use crate::cli_option::opt;
use crate::cli_output::outln;
use ase_core::{err, Result};
use std::fs;
use std::path::PathBuf;

// ------------------------------------------------------------ naming audit

// Only synthetic names are used for rule work. Each tuple is
// (parent directory, file basenames); project comes from the name itself.
const NAMING_FIXTURE: &[(&str, &[&str])] = &[
    ("multiple-splits", &["Proj18Task70BS01", "Proj18Task70SR02", "Proj18Task70DEP3"]),
    ("marker-t", &["Proj14T3ProviderA5", "Proj14T3ReviewB7"]),
    ("shared-prefix-tie", &["Proj813BoundaryGold23", "Proj813BoundarySilver24"]),
    ("missing-suffix", &["Proj14T3ProviderA", "Proj14T3OtherB9"]),
    ("collision-a", &["Proj18Task70BS01"]),
    ("collision-b", &["Proj18Task70BS01"]),
    ("cross-project", &["Proj18Task70BS01", "Proj19Task70BS01"]),
];
fn naming_fixture_content(sid: &str) -> String {
    format!(
        "{{\"type\":\"session\",\"version\":3,\"id\":\"{sid}\",\"timestamp\":\"2026-03-04T05:06:07.000Z\",\"cwd\":\"C:\\\\SYNTHETIC\\\\naming\",\"title\":\"synthetic naming fixture\",\"parentSession\":\"naming-parent\"}}\n{{\"type\":\"message\",\"id\":\"{sid}-e1\",\"parentId\":null,\"timestamp\":\"2026-03-04T05:06:08.000Z\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"SYNTHETIC NAMING TOKEN\"}}]}}}}\n"
    )
}

pub fn run_naming(args: &[String]) -> Result<()> {
    let out = PathBuf::from(opt(args, "--out").ok_or_else(|| err("fixture-naming needs --out DIR"))?);
    let omp = out.join("omp");
    let codex = out.join("codex");
    fs::create_dir_all(&omp).map_err(|e| err(format!("create {}: {e}", omp.display())))?;
    fs::create_dir_all(&codex).map_err(|e| err(format!("create {}: {e}", codex.display())))?;
    let mut written = 0usize;
    for (parent, names) in NAMING_FIXTURE {
        let dir = omp.join(parent);
        fs::create_dir_all(&dir).map_err(|e| err(format!("create {}: {e}", dir.display())))?;
        for name in *names {
            let sid = format!("naming-{parent}-{name}");
            let path = dir.join(format!("{name}.jsonl"));
            fs::write(&path, naming_fixture_content(&sid))
                .map_err(|e| err(format!("write {}: {e}", path.display())))?;
            written += 1;
        }
    }
    outln!("wrote {written} synthetic naming fixtures to {}", out.display());
    Ok(())
}

// ------------------------------------------------------- delegation audit

const DELEGATION_TS: &str = "2026-03-05T06:07:08.000Z";

// Only synthetic ids and paths are used. Tuples are
// (relative path under omp/, explicit session id or None, declared parent or None).
// A `None` id is a path-derived OMP session: the decoder reads the parent id
// from the sidecar directory name, recorded as a path observation.
const DELEGATION_FIXTURE: &[(&str, Option<&str>, Option<&str>)] = &[
    ("unique/del-parent-unique.jsonl", Some("del-parent-unique"), None),
    ("unique/del-child-unique.jsonl", Some("del-child-unique"), Some("del-parent-unique")),
    ("missing/del-child-missing.jsonl", Some("del-child-missing"), Some("del-parent-absent")),
    // Adjacent files share one id: the index's first-match parent_idx must not select one.
    ("ambiguous/del-parent-dup-a.jsonl", Some("del-parent-dup"), None),
    ("ambiguous/del-parent-dup-b.jsonl", Some("del-parent-dup"), None),
    ("ambiguous/del-child-ambiguous.jsonl", Some("del-child-ambiguous"), Some("del-parent-dup")),
    (
        "path/2026-01-01_abcdefghijklmnopqrstuvwxyz1234/del-path-child.jsonl",
        None,
        None,
    ),
    (
        "path/del-path-parent.jsonl",
        Some("2026-01-01_abcdefghijklmnopqrstuvwxyz1234"),
        None,
    ),
];

fn delegation_session_line(id: &str, parent: Option<&str>) -> String {
    let mut value = serde_json::json!({
        "type": "session",
        "version": 3,
        "id": id,
        "timestamp": DELEGATION_TS,
        "cwd": "C:\\SYNTHETIC\\delegation",
        "title": "synthetic delegation fixture",
    });
    if let Some(parent) = parent {
        value["parentSession"] = serde_json::json!(parent);
    }
    format!("{value}\n")
}

fn delegation_message_line(sid: &str) -> String {
    format!(
        "{{\"type\":\"message\",\"id\":\"{sid}-e1\",\"parentId\":null,\"timestamp\":\"{DELEGATION_TS}\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"SYNTHETIC DELEGATION TOKEN\"}}]}}}}\n"
    )
}

fn write_delegation_file(
    omp: &std::path::Path,
    rel: &str,
    id: Option<&str>,
    parent: Option<&str>,
    written: &mut usize,
) -> Result<()> {
    let path = omp.join(rel);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| err(format!("create {}: {e}", dir.display())))?;
    }
    let sid = id
        .map(str::to_string)
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("synthetic-path-derived")
                .to_string()
        });
    let mut content = String::new();
    if let Some(id) = id {
        content.push_str(&delegation_session_line(id, parent));
    }
    content.push_str(&delegation_message_line(&sid));
    fs::write(&path, content).map_err(|e| err(format!("write {}: {e}", path.display())))?;
    *written += 1;
    Ok(())
}

/// Absolute spelling without a Windows verbatim prefix, matching how the
/// address records source paths.
fn plain_absolute(path: &std::path::Path) -> String {
    let text = std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text
    }
}

/// Fixture path with a mixed-case, mixed-separator spelling on Windows. A
/// POSIX fixture keeps its exact spelling because that comparison stays
/// case-sensitive.
fn declared_path(omp: &std::path::Path, rel: &str) -> String {
    let absolute = plain_absolute(&omp.join(rel));
    if !cfg!(windows) {
        return absolute.replace('\\', "/");
    }
    let mut out = String::with_capacity(absolute.len());
    for (position, ch) in absolute.chars().enumerate() {
        match ch {
            '\\' if position % 2 == 0 => out.push('/'),
            other => out.push(other.to_ascii_uppercase()),
        }
    }
    out
}

fn codex_delegation_line(id: &str) -> String {
    let meta = serde_json::json!({
        "timestamp": DELEGATION_TS,
        "ordinal": 0,
        "type": "session_meta",
        "payload": {"id": id, "cwd": "C:/SYNTHETIC/delegation"}
    });
    let message = serde_json::json!({
        "timestamp": DELEGATION_TS,
        "ordinal": 1,
        "type": "event_msg",
        "payload": {"type": "user_message", "message": "SYNTHETIC DELEGATION CODEX TOKEN"}
    });
    format!("{meta}\n{message}\n")
}

pub fn run_delegation(args: &[String]) -> Result<()> {
    let out = PathBuf::from(
        opt(args, "--out").ok_or_else(|| err("fixture-delegation needs --out DIR"))?,
    );
    let omp = out.join("omp");
    let codex = out.join("codex");
    fs::create_dir_all(&omp).map_err(|e| err(format!("create {}: {e}", omp.display())))?;
    fs::create_dir_all(&codex).map_err(|e| err(format!("create {}: {e}", codex.display())))?;
    let mut written = 0usize;
    for &(rel, id, parent) in DELEGATION_FIXTURE {
        write_delegation_file(&omp, rel, id, parent, &mut written)?;
    }

    // Path-form declarations: each child names its parent by a complete file
    // path. Case, separators and lexically redundant segments vary; basenames
    // and UUID fragments alone never identify a target.
    write_delegation_file(
        &omp,
        "paths/del-path-parent.jsonl",
        Some("path-parent-id"),
        None,
        &mut written,
    )?;
    write_delegation_file(
        &omp,
        "collision/del-path-parent.jsonl",
        Some("collision-parent"),
        None,
        &mut written,
    )?;
    write_delegation_file(
        &omp,
        "uuid-c/01a1f9c1-d612-733a-afa2-56470b91dbae.jsonl",
        Some("uuid-c-parent"),
        None,
        &mut written,
    )?;
    write_delegation_file(
        &omp,
        "cross-a/del-cross-parent.jsonl",
        Some("cross-parent-id"),
        None,
        &mut written,
    )?;
    let parent_path = declared_path(&omp, "paths/del-path-parent.jsonl");
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-abs.jsonl",
        Some("path-child-abs"),
        Some(&parent_path),
        &mut written,
    )?;
    let parent_dir = declared_path(&omp, "paths");
    let dotdot = format!("{parent_dir}/del-path-parent/../del-path-parent.jsonl");
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-dotdot.jsonl",
        Some("path-child-dotdot"),
        Some(&dotdot),
        &mut written,
    )?;
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-relative.jsonl",
        Some("path-child-relative"),
        Some("..\\del-path-parent.jsonl"),
        &mut written,
    )?;
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-drive-relative.jsonl",
        Some("path-child-drive-relative"),
        Some("C:paths/del-path-parent.jsonl"),
        &mut written,
    )?;
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-verbatim.jsonl",
        Some("path-child-verbatim"),
        Some("\\\\?\\C:\\SYNTHETIC\\verbatim\\del-path-parent.jsonl"),
        &mut written,
    )?;
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-unc.jsonl",
        Some("path-child-unc"),
        Some("\\\\server\\share\\del-path-parent.jsonl"),
        &mut written,
    )?;
    let self_path = declared_path(&omp, "paths/del-path-parent/del-child-self.jsonl");
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-self.jsonl",
        Some("path-child-self"),
        Some(&self_path),
        &mut written,
    )?;
    let basename_path = declared_path(&omp, "collision-other/del-path-parent.jsonl");
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-basename.jsonl",
        Some("path-child-basename"),
        Some(&basename_path),
        &mut written,
    )?;
    let collision_path = declared_path(&omp, "collision/del-path-parent.jsonl");
    write_delegation_file(
        &omp,
        "paths/del-path-parent/del-child-collision.jsonl",
        Some("path-child-collision"),
        Some(&collision_path),
        &mut written,
    )?;
    let uuid_path = declared_path(&omp, "uuid-d/01a1f9c1-d612-733a-afa2-56470b91dbae.jsonl");
    write_delegation_file(
        &omp,
        "uuid-b/del-child-uuid.jsonl",
        Some("path-child-uuid"),
        Some(&uuid_path),
        &mut written,
    )?;
    let cross_path = declared_path(&omp, "cross-a/del-cross-parent.jsonl");
    write_delegation_file(
        &omp,
        "cross-b/del-cross-child.jsonl",
        Some("cross-child"),
        Some(&cross_path),
        &mut written,
    )?;

    // A parent outside the indexed OMP root: the declaration must stay absent
    // and the rule must never open the named file.
    let outside = out.join("outside");
    fs::create_dir_all(&outside).map_err(|e| err(format!("create {}: {e}", outside.display())))?;
    let outside_parent = outside.join("del-scope-parent.jsonl");
    fs::write(
        &outside_parent,
        format!(
            "{}{}",
            delegation_session_line("out-of-scope-parent-id", None),
            delegation_message_line("out-of-scope-parent-id")
        ),
    )
    .map_err(|e| err(format!("write {}: {e}", outside_parent.display())))?;
    let outside_declared = plain_absolute(&outside_parent);
    write_delegation_file(
        &omp,
        "scope/del-scope-child.jsonl",
        Some("scope-child"),
        Some(&outside_declared),
        &mut written,
    )?;

    // Same session id on the other provider: id matching is namespaced and the
    // OMP child above must not become ambiguous.
    let codex_file = codex.join("id-namespace.jsonl");
    fs::write(&codex_file, codex_delegation_line("del-parent-unique"))
        .map_err(|e| err(format!("write {}: {e}", codex_file.display())))?;
    written += 1;

    outln!(
        "wrote {written} synthetic delegation fixtures to {}",
        out.display()
    );
    Ok(())
}
