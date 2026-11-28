//! Synthetic multi-root layouts for explicit OMP/Codex root selection.
//!
//! Every identifier and prose token is synthetic. Files are written only below
//! the caller's output path. Junction/cycle cases are built by the caller
//! because creating a reparse point is a host operation, not fixture data.

use crate::cli_option::opt;
use crate::cli_output::outln;
use ase_core::{err, Result};
use std::fs;
use std::path::{Path, PathBuf};

const OMP_FILES: &[(&str, &str, &str)] = &[
    ("root-a/project-one/one.jsonl", "fx-a-one", "ROOT ALPHA TOKEN"),
    ("root-a/project-one/extra.jsonl", "fx-a-extra", "ROOT ALPHA EXTRA"),
    ("root-b/project-two/one.jsonl", "fx-b-one", "ROOT BETA TOKEN"),
    ("root-b/project-two/deep/two.jsonl", "fx-b-two", "ROOT BETA DEEP"),
];

const CANARY_FILES: &[(&str, &str, &str)] = &[
    ("canary-omp/canary.jsonl", "canary-omp", "CANARY OMP TOKEN"),
    ("canary-codex/canary.jsonl", "canary-codex", "CANARY CODEX TOKEN"),
    (
        "home/.omp/agent/sessions/home-omp.jsonl",
        "canary-home-omp",
        "CANARY HOME OMP TOKEN",
    ),
    (
        "home/.codex/sessions/home-codex.jsonl",
        "canary-home-codex",
        "CANARY HOME CODEX TOKEN",
    ),
];

fn omp_session(id: &str, token: &str) -> String {
    format!(
        "{{\"type\":\"session\",\"version\":3,\"id\":\"{id}\",\"timestamp\":\"2026-04-05T06:07:08.000Z\",\"cwd\":\"C:\\\\SYNTHETIC\\\\roots\",\"title\":\"synthetic roots\"}}\n\
         {{\"type\":\"message\",\"id\":\"{id}-m1\",\"parentId\":null,\"timestamp\":\"2026-04-05T06:07:09.000Z\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"{token}\"}}]}}}}\n"
    )
}

fn codex_session(id: &str, token: &str) -> String {
    format!(
        "{{\"timestamp\":\"2026-04-05T06:07:08.000Z\",\"ordinal\":0,\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"C:\\\\SYNTHETIC\\\\roots\"}}}}\n\
         {{\"timestamp\":\"2026-04-05T06:07:09.000Z\",\"ordinal\":1,\"type\":\"event_msg\",\"payload\":{{\"type\":\"user_message\",\"message\":\"{token}\"}}}}\n"
    )
}

fn write_file(out: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let path = out.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| err(format!("create {}: {e}", parent.display())))?;
    }
    fs::write(&path, bytes).map_err(|e| err(format!("write {}: {e}", path.display())))
}

pub fn run(args: &[String]) -> Result<()> {
    let out = PathBuf::from(
        opt(args, "--out").ok_or_else(|| err("fixture-roots needs --out DIR"))?,
    );
    for (rel, id, token) in OMP_FILES {
        write_file(&out, rel, omp_session(id, token).as_bytes())?;
    }
    for (rel, id, token) in CANARY_FILES {
        write_file(&out, rel, omp_session(id, token).as_bytes())?;
    }
    let codex = codex_session("fx-c-one", "CODEX ONE TOKEN");
    write_file(&out, "codex/codex-one.jsonl", codex.as_bytes())?;
    let compressed = zstd::stream::encode_all(std::io::Cursor::new(codex.as_bytes()), 3)
        .map_err(|e| err(format!("zstd fixture: {e}")))?;
    write_file(&out, "codex/codex-one.jsonl.zst", &compressed)?;
    fs::create_dir_all(out.join("empty"))
        .map_err(|e| err(format!("create {}: {e}", out.join("empty").display())))?;
    outln!(
        "wrote multi-root synthetic fixtures to {} (root-a, root-b, codex, empty, canary-omp, canary-codex, home)",
        out.display()
    );
    Ok(())
}
