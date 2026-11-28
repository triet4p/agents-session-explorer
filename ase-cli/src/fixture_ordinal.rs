//! Synthetic journals for hit-to-`show` ordinal navigation.
//!
//! Every identifier and token is synthetic. All files are written below the
//! caller's output path; no source, index or profile outside it is read.

use crate::cli_option::opt;
use crate::cli_output::outln;
use ase_core::{err, Result};
use std::fs;
use std::path::PathBuf;

const TS: &str = "2026-04-05T06:07:08.000Z";

const MAIN_HEADER: &str = r#"{"type":"session","version":3,"id":"nav-main-session","timestamp":"2026-04-05T06:07:08.000Z","cwd":"C:\\SYNTHETIC\\nav","title":"ordinal navigation"}"#;
const DUP_HEADER: &str = r#"{"type":"session","version":3,"id":"nav-dup-session","timestamp":"2026-04-05T06:07:08.000Z","cwd":"C:\\SYNTHETIC\\nav","title":"duplicate id"}"#;

fn omp_user(id: &str, text: &str) -> String {
    format!("{{\"type\":\"message\",\"id\":\"{id}\",\"parentId\":null,\"timestamp\":\"{TS}\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}}}}")
}

fn omp_call(id: &str, call_id: &str, command: &str) -> String {
    format!("{{\"type\":\"message\",\"id\":\"{id}\",\"parentId\":null,\"timestamp\":\"{TS}\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"toolCall\",\"id\":\"{call_id}\",\"name\":\"Shell.Run\",\"args\":{{\"command\":\"{command}\",\"path\":\"C:\\\\SYNTHETIC\\\\nav.txt\"}}}}]}}}}")
}

fn omp_result(id: &str, call_id: &str) -> String {
    format!("{{\"type\":\"message\",\"id\":\"{id}\",\"parentId\":null,\"timestamp\":\"{TS}\",\"message\":{{\"role\":\"toolResult\",\"toolCallId\":\"{call_id}\",\"toolName\":\"Shell.Run\",\"content\":[{{\"type\":\"text\",\"text\":\"SYNTHETIC TOOL OUTPUT\"}}]}}}}")
}

fn main_journal() -> String {
    let mut lines = vec![MAIN_HEADER.to_string()];
    for ordinal in 1..=66u32 {
        let id = format!("nav-ev-{ordinal}");
        match ordinal {
            62 => lines.push(omp_call(&id, "nav-call-1", "NAV_CMD_TOKEN")),
            63 => lines.push(omp_result(&id, "nav-call-1")),
            _ => {
                let text = match ordinal {
                    1 => "NAV_EDGE_START",
                    55 => "NAV_PROSE_TOKEN",
                    66 => "NAV_EDGE_END",
                    _ => "FILLER ALPHA",
                };
                lines.push(omp_user(&id, text));
            }
        }
    }
    format!("{}\n", lines.join("\n"))
}

fn duplicate_journal(token: &str) -> String {
    format!(
        "{DUP_HEADER}\n{}\n",
        omp_user("nav-dup-ev-1", token)
    )
}

fn derived_journal() -> String {
    format!("{}\n", omp_user("nav-derived-ev-1", "NAV_DERIVED_TOKEN"))
}

/// Provider-written ordinals intentionally differ from the 0-based file
/// ordinals recorded by the decoder (0..3 here versus 900..903 below).
const CODEX_JOURNAL: &str = r#"{"timestamp":"TS_TOKEN","ordinal":900,"type":"session_meta","payload":{"id":"nav-codex-session","cwd":"C:\\SYNTHETIC\\nav"}}
{"timestamp":"TS_TOKEN","ordinal":901,"type":"event_msg","payload":{"type":"user_message","message":"NAV_CODEX_PROSE"}}
{"timestamp":"TS_TOKEN","ordinal":902,"type":"response_item","payload":{"type":"function_call","call_id":"nav-codex-call","name":"Shell.Run","arguments":"{\"command\":\"NAV_CODEX_CMD\",\"path\":\"C:\\\\SYNTHETIC\\\\nav.txt\"}"}}
{"timestamp":"TS_TOKEN","ordinal":903,"type":"response_item","payload":{"type":"function_call_output","call_id":"nav-codex-call","output":"SYNTHETIC CODEX OUTPUT"}}
"#;

fn codex_journal() -> String {
    CODEX_JOURNAL.replace("TS_TOKEN", TS)
}

pub fn run(args: &[String]) -> Result<()> {
    let out = PathBuf::from(
        opt(args, "--out").ok_or_else(|| err("fixture-ordinal needs --out DIR"))?,
    );
    let omp = out.join("omp");
    let codex = out.join("codex");
    fs::create_dir_all(&omp).map_err(|e| err(format!("create {}: {e}", omp.display())))?;
    fs::create_dir_all(&codex).map_err(|e| err(format!("create {}: {e}", codex.display())))?;
    for (name, body) in [
        ("nav-main.jsonl", main_journal()),
        ("nav-dup-a.jsonl", duplicate_journal("NAV_DUP_A_TOKEN")),
        ("nav-dup-b.jsonl", duplicate_journal("NAV_DUP_B_TOKEN")),
        ("nav-derived.jsonl", derived_journal()),
    ] {
        fs::write(omp.join(name), body)
            .map_err(|e| err(format!("write fixture {name}: {e}")))?;
    }
    fs::write(codex.join("nav-codex.jsonl"), codex_journal())
        .map_err(|e| err(format!("write codex fixture: {e}")))?;
    outln!(
        "wrote synthetic ordinal-navigation fixtures to {}",
        out.display()
    );
    Ok(())
}
