//! Synthetic journal fixtures for the generic index and address corpus.
//!
//! All identifiers and prose are synthetic, and files are written only below
//! the caller's output path.

use crate::cli_option::opt;
use crate::cli_output::outln;
use ase_core::{err, Result};
use std::path::PathBuf;


const SYNTHETIC_OMP: &str = r#"{"type":"session","version":3,"id":"syn-session-omp-1","timestamp":"2026-01-02T03:04:05.000Z","cwd":"C:\\SYNTHETIC\\proj","title":"synthetic","parentSession":"syn-session-omp-parent"}
{"type":"message","id":"syn-e1","parentId":null,"timestamp":"2026-01-02T03:04:06.000Z","message":{"role":"user","content":[{"type":"text","text":"SYNTHETIC USER TOKEN"}]}}
{"type":"message","id":"syn-e2","parentId":"syn-e1","timestamp":"2026-01-02T03:04:07.000Z","message":{"role":"assistant","content":[{"type":"text","text":"SYNTHETIC ASSISTANT TOKEN"},{"type":"toolCall","id":"syn-call-1","name":"read","args":{"path":"C:\\SYNTHETIC\\file.txt"}}]}}
{"type":"custom","customType":"tool_execution_start","data":{"toolCallId":"syn-call-1","toolName":"read","args":{"path":"C:\\SYNTHETIC\\file.txt"}},"id":"syn-e3","parentId":"syn-e2","timestamp":"2026-01-02T03:04:08.000Z"}
{"type":"message","id":"syn-e4","parentId":"syn-e2","timestamp":"2026-01-02T03:04:09.000Z","message":{"role":"toolResult","toolCallId":"syn-call-1","toolName":"read","content":[{"type":"text","text":"SYNTHETIC TOOL OUTPUT"}]}}
{"type":"model_change","id":"syn-e5","parentId":"syn-e4","model":"synthetic/model","timestamp":"2026-01-02T03:04:10.000Z"}
{"type":"future_entry_type","id":"syn-e6","parentId":"syn-e5","timestamp":"2026-01-02T03:04:11.000Z","note":"SYNTHETIC"}
{this line is deliberately not json}
"#;

const SYNTHETIC_CODEX: &str = r#"{"timestamp":"2026-01-02T03:04:05.000Z","ordinal":0,"type":"session_meta","payload":{"id":"syn-session-codex-1","cwd":"C:\\SYNTHETIC\\proj"}}
{"timestamp":"2026-01-02T03:04:06.000Z","ordinal":1,"type":"event_msg","payload":{"type":"user_message","message":"SYNTHETIC USER TOKEN"}}
{"timestamp":"2026-01-02T03:04:07.000Z","ordinal":2,"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"text","text":"SYNTHETIC ASSISTANT TOKEN"}]}}
{"timestamp":"2026-01-02T03:04:08.000Z","ordinal":3,"type":"response_item","payload":{"type":"function_call","call_id":"syn-call-c1","name":"read","arguments":"{}"}}
{"timestamp":"2026-01-02T03:04:09.000Z","ordinal":4,"type":"response_item","payload":{"type":"function_call_output","call_id":"syn-call-c1","output":"SYNTHETIC OUTPUT"}}
{"timestamp":"2026-01-02T03:04:10.000Z","ordinal":5,"type":"token_count","payload":{"total_token_usage":{"input_tokens":1}}}
{"timestamp":"2026-01-02T03:04:11.000Z","ordinal":6,"type":"future_type","payload":{"note":"SYNTHETIC"}}
"#;

pub fn run(args: &[String]) -> Result<()> {
    let out = PathBuf::from(opt(args, "--out").ok_or_else(|| err("fixture needs --out DIR"))?);
    let omp = out.join("omp");
    let codex = out.join("codex");
    std::fs::create_dir_all(&omp).map_err(|e| err(format!("create {}: {e}", omp.display())))?;
    std::fs::create_dir_all(&codex).map_err(|e| err(format!("create {}: {e}", codex.display())))?;
    std::fs::write(omp.join("synthetic.jsonl"), SYNTHETIC_OMP)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    let cb = SYNTHETIC_CODEX.as_bytes();
    std::fs::write(codex.join("synthetic.jsonl"), cb)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    let compressed = zstd::stream::encode_all(std::io::Cursor::new(cb), 3)
        .map_err(|e| err(format!("zstd fixture: {e}")))?;
    std::fs::write(codex.join("synthetic.jsonl.zst"), compressed)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    outln!("wrote synthetic fixtures to {}", out.display());
    Ok(())
}

const ADDRESS_OMP: &str = r#"{"type":"session","version":3,"id":"addr-session-omp","timestamp":"2026-02-03T04:05:06.000Z","cwd":"C:\\SYNTHETIC\\addr","title":"synthetic"}
{"type":"message","id":"addr-e1","parentId":null,"timestamp":"2026-02-03T04:05:07.000Z","message":{"role":"user","content":[{"type":"text","text":"ADDRESS PROSE ALPHA \u00e9\u2603"},{"type":"text","text":"ADDRESS PROSE BETA"}]}}
{"type":"message","id":"addr-e2","parentId":"addr-e1","timestamp":"2026-02-03T04:05:08.000Z","message":{"role":"assistant","content":[{"type":"thinking","thinking":"ADDRESS EXCLUDED THINKING"},{"type":"text","text":"ADDRESS ASSISTANT GAMMA"},{"type":"toolCall","id":"addr-call-a","name":"alphaTool","args":{"path":"synthetic/a.txt","flag":true}},{"type":"toolCall","id":"addr-call-b","name":"betaTool","args":{"path":"synthetic/b.txt","count":2}},{"type":"toolCall","id":"addr-call-c","name":"gammaTool","args":{}}]}}
{"type":"message","id":"addr-e3","parentId":"addr-e1","timestamp":"2026-02-03T04:05:09.000Z","message":{"role":"toolResult","toolCallId":"addr-call-a","content":[{"type":"text","text":"ADDRESS EXCLUDED TOOL OUTPUT"}]}}
{"type":"message","id":"addr-e5","parentId":"addr-e2","timestamp":"2026-02-03T04:05:10.000Z","message":{"role":"assistant","content":[{"type":"text","text":"ADDRESS LINEAR DELTA"},{"type":"toolCall","id":"addr-call-e","name":"epsilonTool","args":{}}]}}
{"type":"message","id":"addr-e6","parentId":"addr-e5","timestamp":"2026-02-03T04:05:11.000Z","message":{"role":"assistant","content":[{"type":"text","text":"ADDRESS LINEAR ETA"},{"type":"toolCall","id":"addr-call-f","name":"zetaTool","args":{}}]}}
{"type":"message","id":"addr-fork-a","parentId":"addr-e2","timestamp":"2026-02-03T04:05:12.000Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"addr-call-ga","name":"forkATool","args":{}}]}}
{"type":"message","id":"addr-fork-b","parentId":"addr-e2","timestamp":"2026-02-03T04:05:13.000Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"addr-call-gb","name":"forkBTool","args":{}}]}}
{this line is deliberately not json}
"#;

const ADDRESS_CODEX: &str = r#"{"timestamp":"2026-02-03T04:05:06.000Z","ordinal":0,"type":"session_meta","payload":{"id":"addr-session-codex","cwd":"C:\\SYNTHETIC\\addr"}}
{"timestamp":"2026-02-03T04:05:07.000Z","ordinal":1,"type":"event_msg","payload":{"type":"user_message","message":"ADDRESS CODEX EPSILON \u00e9"}}
{"timestamp":"2026-02-03T04:05:08.000Z","ordinal":2,"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ADDRESS CODEX ZETA"},{"type":"output_text","text":"ADDRESS CODEX ETA"}]}}
{"timestamp":"2026-02-03T04:05:09.000Z","ordinal":3,"type":"response_item","payload":{"type":"function_call","call_id":"addr-call-x","name":"alphaTool","arguments":"{\"path\":\"synthetic/x.txt\",\"flag\":true}"}}
{"timestamp":"2026-02-03T04:05:10.000Z","ordinal":4,"type":"response_item","payload":{"type":"function_call_output","call_id":"addr-call-x","output":"ADDRESS EXCLUDED TOOL OUTPUT"}}
{"timestamp":"2026-02-03T04:05:11.000Z","ordinal":5,"type":"response_item","payload":{"type":"reasoning","summary":[{"type":"summary_text","text":"ADDRESS EXCLUDED THINKING"}]}}
"#;

const ADDRESS_CODEX_SECOND: &str = r#"{"timestamp":"2026-02-03T05:05:06.000Z","ordinal":0,"type":"session_meta","payload":{"id":"addr-session-codex-2","cwd":"C:\\SYNTHETIC\\addr"}}
{"timestamp":"2026-02-03T05:05:07.000Z","ordinal":1,"type":"response_item","payload":{"type":"function_call","call_id":"addr-call-x","name":"alphaTool","arguments":"{\"path\":\"synthetic/y.txt\",\"flag\":true}"}}
{"timestamp":"2026-02-03T05:05:08.000Z","ordinal":2,"type":"event_msg","payload":{"type":"user_message","message":"ADDRESS OTHER SESSION THETA"}}
"#;

pub fn run_address(args: &[String]) -> Result<()> {
    let out = PathBuf::from(opt(args, "--out").ok_or_else(|| err("fixture-address needs --out DIR"))?);
    let omp = out.join("omp");
    let codex = out.join("codex");
    std::fs::create_dir_all(&omp).map_err(|e| err(format!("create {}: {e}", omp.display())))?;
    std::fs::create_dir_all(&codex).map_err(|e| err(format!("create {}: {e}", codex.display())))?;
    std::fs::write(omp.join("synthetic-addr.jsonl"), ADDRESS_OMP)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    let codex_bytes = ADDRESS_CODEX.as_bytes();
    std::fs::write(codex.join("synthetic-addr.jsonl"), codex_bytes)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    let compressed = zstd::stream::encode_all(std::io::Cursor::new(codex_bytes), 3)
        .map_err(|e| err(format!("zstd fixture: {e}")))?;
    std::fs::write(codex.join("synthetic-addr.jsonl.zst"), compressed)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    std::fs::write(codex.join("synthetic-addr-second.jsonl"), ADDRESS_CODEX_SECOND)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    outln!("wrote synthetic address fixtures to {}", out.display());
    Ok(())
}

const TOOL_OMP: &str = r#"{"type":"session","version":3,"id":"tool-session-omp","timestamp":"2026-03-04T05:06:07.000Z","cwd":"C:\\SYNTHETIC\\tool","title":"synthetic"}
{"type":"message","id":"tool-e1","parentId":null,"timestamp":"2026-03-04T05:06:08.000Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"shared-call-id","name":"Shell.Run","args":{"command":"SYNTHETIC_CMD_ALPHA","path":"C:\\SYNTHETIC\\alpha.txt","secret":"CANARY_SECRET_VALUE"}},{"type":"toolCall","id":"tool-call-beta","name":"Files.Read","arguments":{"path":"C:\\SYNTHETIC\\beta.txt"}}]}}
{"type":"message","id":"tool-e2","parentId":"tool-e1","timestamp":"2026-03-04T05:06:09.000Z","message":{"role":"toolResult","toolCallId":"shared-call-id","toolName":"Shell.Run","isError":true,"content":[{"type":"text","text":"SYNTHETIC ERROR ALPHA"},{"type":"text","text":"SYNTHETIC ERROR BETA"}]}}
{"type":"message","id":"tool-e3","parentId":"tool-e2","timestamp":"2026-03-04T05:06:10.000Z","message":{"role":"toolResult","toolCallId":"shared-call-id","content":[{"type":"text","text":"SYNTHETIC_TOOL_OUTPUT_CANARY"}]}}
{"type":"message","id":"tool-e4","parentId":"tool-e3","timestamp":"2026-03-04T05:06:11.000Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"tool-call-bad","name":123,"args":{"path":42}}]}}
{"type":"message","id":"tool-e6","parentId":"tool-e5","timestamp":"2026-03-04T05:06:13.000Z","message":{"role":"user","content":[{"type":"text","text":"ASCII Tiếng Việt é 😀 quotes \" slash \\\\ newline \\n"}]}}
{"type":"message","id":"tool-e7","parentId":"tool-e6","timestamp":"2026-03-04T05:06:14.000Z","message":{"role":"user","content":[{"type":"text","text":"S"}]}}
"#;

const TOOL_OMP_OTHER: &str = r#"{"type":"session","version":3,"id":"tool-session-omp-other","timestamp":"2026-03-04T06:06:07.000Z","cwd":"C:\\SYNTHETIC\\tool-other","title":"synthetic"}
{"type":"message","id":"tool-e1","parentId":null,"timestamp":"2026-03-04T06:06:08.000Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"shared-call-id","name":"Other.Tool","args":{"command":"SYNTHETIC_CMD_OTHER","path":"C:\\SYNTHETIC\\other.txt","secret":"CANARY_SECRET_VALUE"}}]}}
"#;

const TOOL_CODEX: &str = r#"{"timestamp":"2026-03-04T05:06:07.000Z","ordinal":0,"type":"session_meta","payload":{"id":"tool-session-codex","cwd":"C:\\SYNTHETIC\\tool"}}
{"timestamp":"2026-03-04T05:06:08.000Z","ordinal":1,"type":"event_msg","payload":{"type":"user_message","message":"SYNTHETIC PROSE TOKEN"}}
{"timestamp":"2026-03-04T05:06:09.000Z","ordinal":2,"type":"response_item","payload":{"type":"function_call","call_id":"shared-codex-id","name":"Shell.Run","arguments":"{\"command\":\"SYNTHETIC_CODEX_CMD\",\"path\":\"C:\\\\SYNTHETIC\\\\codex.txt\"}"}}
{"timestamp":"2026-03-04T05:06:10.000Z","ordinal":3,"type":"response_item","payload":{"type":"function_call_output","call_id":"shared-codex-id","output":"SYNTHETIC CODEX OUTPUT"}}
{"timestamp":"2026-03-04T05:06:11.000Z","ordinal":4,"type":"response_item","payload":{"type":"custom_tool_call","call_id":"custom-id","name":"Files.Read","parameters":{"path":"/SYNTHETIC/custom.txt"}}}
{"timestamp":"2026-03-04T05:06:12.000Z","ordinal":5,"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"custom-id","output":"SYNTHETIC CUSTOM OUTPUT"}}
{"timestamp":"2026-03-04T05:06:13.000Z","ordinal":6,"type":"response_item","payload":{"type":"function_call","name":"Malformed.Tool","arguments":42}}
{"timestamp":"2026-03-04T05:06:14.000Z","ordinal":7,"type":"response_item","payload":{"type":"function_call_output","output":42}}
"#;

const TOOL_CODEX_OTHER: &str = r#"{"timestamp":"2026-03-04T06:06:07.000Z","ordinal":0,"type":"session_meta","payload":{"id":"tool-session-codex-other","cwd":"C:\\SYNTHETIC\\tool-other"}}
{"timestamp":"2026-03-04T06:06:08.000Z","ordinal":1,"type":"response_item","payload":{"type":"function_call","call_id":"shared-codex-id","name":"Other.Tool","arguments":"{\"command\":\"SYNTHETIC_CODEX_OTHER\",\"path\":\"/SYNTHETIC/other.txt\"}"}}
"#;

/// Synthetic multi-call/result fixture with canaries in non-allowlisted fields.
pub fn run_tool(args: &[String]) -> Result<()> {
    let out = PathBuf::from(opt(args, "--out").ok_or_else(|| err("fixture-tool needs --out DIR"))?);
    let omp = out.join("omp");
    let codex = out.join("codex");
    std::fs::create_dir_all(&omp).map_err(|e| err(format!("create {}: {e}", omp.display())))?;
    std::fs::create_dir_all(&codex).map_err(|e| err(format!("create {}: {e}", codex.display())))?;
    std::fs::write(omp.join("tool-omp.jsonl"), TOOL_OMP)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    std::fs::write(omp.join("tool-omp-other.jsonl"), TOOL_OMP_OTHER)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    let codex_text = format!(
        "{TOOL_CODEX}{{\"timestamp\":\"2026-03-04T05:06:15.000Z\",\"ordinal\":8,\"type\":\"response_item\",\"payload\":{{\"type\":\"function_call_output\",\"output\":\"{}\"}}}}\n",
        "L".repeat(9000)
    );
    std::fs::write(codex.join("tool-codex.jsonl"), &codex_text)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    std::fs::write(codex.join("tool-codex-other.jsonl"), TOOL_CODEX_OTHER)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    let compressed_text = codex_text.replacen(
        "\"id\":\"tool-session-codex\"",
        "\"id\":\"tool-session-codex-compressed\"",
        1,
    );
    let compressed = zstd::stream::encode_all(compressed_text.as_bytes(), 3)
        .map_err(|e| err(format!("zstd fixture: {e}")))?;
    std::fs::write(codex.join("tool-codex.jsonl.zst"), compressed)
        .map_err(|e| err(format!("write fixture: {e}")))?;
    outln!("wrote synthetic tool fixtures to {}", out.display());
    Ok(())
}
