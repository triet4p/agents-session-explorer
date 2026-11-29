//! Synthetic two-project fixture for verified-open → parent → claim replay.
//!
//! Every token, id and path below is synthetic and written only below --out.
//! No real session, index, log, profile, sidecar or credential is touched.

use crate::cli_option::opt;
use crate::cli_output::outln;
use ase_core::{err, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const TS: &str = "2026-05-06T07:08:09.000Z";

fn absolute(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn write_jsonl(path: &Path, lines: &[Value]) -> Result<()> {
    let mut body = String::new();
    for line in lines {
        body.push_str(&serde_json::to_string(line).map_err(|e| err(format!("fixture json: {e}")))?);
        body.push('\n');
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| err(format!("create {}: {e}", parent.display())))?;
    }
    fs::write(path, body).map_err(|e| err(format!("write {}: {e}", path.display())))
}

fn session(id: &str, cwd: &str, parent: Option<&str>) -> Value {
    let mut value = json!({
        "type": "session",
        "version": 3,
        "id": id,
        "timestamp": TS,
        "cwd": cwd
    });
    if let Some(parent) = parent {
        value["parentSession"] = json!(parent);
    }
    value
}

fn user(id: &str, text: &str) -> Value {
    json!({
        "type": "message",
        "id": id,
        "parentId": null,
        "timestamp": TS,
        "message": {"role": "user", "content": [{"type": "text", "text": text}]}
    })
}

fn shell_call(id: &str, call_id: &str, command: &str, path: &str) -> Value {
    json!({
        "type": "message",
        "id": id,
        "parentId": null,
        "timestamp": TS,
        "message": {"role": "assistant", "content": [{
            "type": "toolCall", "id": call_id, "name": "Shell.Run",
            "args": {"command": command, "path": path}
        }]}
    })
}

fn shell_result(id: &str, call_id: &str, text: &str, is_error: bool) -> Value {
    json!({
        "type": "message",
        "id": id,
        "parentId": null,
        "timestamp": TS,
        "message": {"role": "toolResult", "toolCallId": call_id, "toolName": "Shell.Run",
                    "isError": is_error, "content": [{"type": "text", "text": text}]}
    })
}

fn task_call(call_id: &str, names: &[&str], prompt: &str) -> Value {
    let tasks: Vec<Value> = names
        .iter()
        .map(|name| json!({"name": name, "agent": "silver-task", "task": prompt}))
        .collect();
    json!({
        "type": "message",
        "id": format!("call-{call_id}"),
        "parentId": null,
        "timestamp": TS,
        "message": {"role": "assistant", "content": [{
            "type": "toolCall", "id": call_id, "name": "task",
            "arguments": {"i": "synthetic chain fixture", "tasks": tasks}
        }]}
    })
}

fn task_result(call_id: &str, text: &str) -> Value {
    json!({
        "type": "message",
        "id": format!("result-{call_id}"),
        "parentId": null,
        "timestamp": TS,
        "message": {"role": "toolResult", "toolCallId": call_id, "toolName": "task",
                    "content": [{"type": "text", "text": text}]}
    })
}

fn child_lines(id: &str, parent_ref: &str, prose: &str) -> Vec<Value> {
    vec![
        session(id, "C:\\SYNTHETIC\\alpha", Some(parent_ref)),
        user(&format!("{id}-user"), prose),
    ]
}

fn alpha_parent(parent_abs: &str, beta_abs: &str) -> Vec<Value> {
    vec![
        session("chain-alpha-parent", "C:\\SYNTHETIC\\alpha", None),
        user("alpha-prose", "CHAIN_PROSE_TOKEN"),
        shell_call(
            "alpha-shell",
            "alpha-call",
            "CHAIN_CMD_TOKEN",
            "C:\\SYNTHETIC\\alpha\\CHAIN_PATH_TOKEN.txt",
        ),
        shell_result("alpha-result", "alpha-call", "CHAIN_ERROR_TOKEN", true),
        task_call("alpha-task", &["CHAIN_TASK_A"], "Target: CHAIN_TASK_A CHAIN7_SIDECAR2_TOKEN attempt A1"),
        task_result("alpha-task", "Spawned agent `CHAIN_TASK_A` (job `CHAIN_TASK_A`)."),
        task_call(
            "alpha-multi",
            &["CHAIN_TASK_B1", "CHAIN_TASK_B2"],
            "Target: CHAIN_TASK_B1 CHAIN_TASK_B2 attempt A1",
        ),
        task_result(
            "alpha-multi",
            "Spawned 2 background agents using silver-task.\n- `CHAIN_TASK_B1` (job `CHAIN_TASK_B1`)\n- `CHAIN_TASK_B2` (job `CHAIN_TASK_B2`)",
        ),
        task_call("alpha-conflict", &["CHAIN_TASK_C"], "Target: CHAIN_TASK_C attempt A1"),
        task_result(
            "alpha-conflict",
            "Spawned agent `CHAIN_TASK_C` (job `CHAIN_TASK_C`).",
        ),
        task_call(
            "alpha-missing",
            &["CHAIN_TASK_MISSING"],
            "Target: CHAIN_TASK_MISSING attempt A1",
        ),
        task_result(
            "alpha-missing",
            "Task CHAIN_TASK_MISSING failed preflight: synthetic error",
        ),
        user("alpha-mention", "CHAIN_TASK_A mentioned again in synthetic prose"),
        user("alpha-foreign", &format!("outside parent {beta_abs}")),
        user("alpha-self-ref", &format!("this journal is {parent_abs}")),
    ]
}

fn beta_parent() -> Vec<Value> {
    vec![
        session("chain-beta-parent", "C:\\SYNTHETIC\\beta", None),
        user("beta-prose", "CHAIN_PROSE_BETA CHAIN_TASK_A"),
        task_call("beta-task", &["CHAIN_TASK_D"], "Target: CHAIN_TASK_D attempt A1"),
        task_result("beta-task", "Spawned agent `CHAIN_TASK_D` (job `CHAIN_TASK_D`)."),
    ]
}
fn codex_journal() -> String {
    format!(
        "{{\"timestamp\":\"{TS}\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"chain-codex-session\",\"cwd\":\"C:\\\\SYNTHETIC\\\\codex\"}}}}\n\
         {{\"timestamp\":\"{TS}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"user_message\",\"message\":\"CHAIN_PROSE_CODEX\"}}}}\n\
         {{\"timestamp\":\"{TS}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"function_call\",\"call_id\":\"chain-codex-call\",\"name\":\"Shell.Run\",\"arguments\":\"{{\\\"command\\\":\\\"CHAIN_CMD_CODEX\\\",\\\"path\\\":\\\"C:\\\\\\\\SYNTHETIC\\\\\\\\codex.txt\\\"}}\"}}}}\n\
         {{\"timestamp\":\"{TS}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"function_call_output\",\"call_id\":\"chain-codex-call\",\"output\":\"CHAIN_ERROR_CODEX\"}}}}\n"
    )
}

pub fn run(args: &[String]) -> Result<()> {
    let out = PathBuf::from(
        opt(args, "--out").ok_or_else(|| err("fixture-chain needs --out DIR"))?,
    );
    let alpha = out.join("roots").join("alpha");
    let beta = out.join("roots").join("beta");
    let codex = out.join("codex");
    for dir in [&alpha, &beta, &codex] {
        fs::create_dir_all(dir)
            .map_err(|e| err(format!("create {}: {e}", dir.display())))?;
    }
    let alpha_parent_path = alpha.join("alpha").join("parent.jsonl");
    let beta_parent_path = beta.join("beta").join("parent.jsonl");
    let alpha_abs = absolute(&alpha_parent_path);
    let beta_abs = absolute(&beta_parent_path);
    let alpha_children = alpha.join("alpha").join("parent");
    let beta_children = beta.join("beta").join("parent");

    write_jsonl(&alpha_parent_path, &alpha_parent(&alpha_abs, &beta_abs))?;
    write_jsonl(&beta_parent_path, &beta_parent())?;

    for name in ["CHAIN_TASK_A", "CHAIN_TASK_B1", "CHAIN_TASK_B2"] {
        let id = if name == "CHAIN_TASK_A" {
            "chain-alpha-child"
        } else {
            name
        };
        write_jsonl(
            &alpha_children.join(format!("{name}.jsonl")),
            &child_lines(
                id,
                &alpha_abs,
                if name == "CHAIN_TASK_A" {
                    "CHAIN_CHILD_PROSE synthetic child prose for chain navigation"
                } else {
                    "SYNTHETIC sibling child prose"
                },
            ),
        )?;
    }
    // The parent result names this child, but its header declares the other
    // project's parent: keep both facts, never tie-break.
    write_jsonl(
        &alpha_children.join("CHAIN_TASK_C.jsonl"),
        &child_lines("CHAIN_TASK_C", &beta_abs, "SYNTHETIC conflict child prose"),
    )?;
    fs::write(
        alpha_children.join("CHAIN_TASK_A.md"),
        "Synthetic handoff\n- task_id: CHAIN7_SIDECAR2_TOKEN\n- attempt_id: A1\n",
    )
    .map_err(|e| err(format!("write synthetic sidecar: {e}")))?;

    // Negative parent shapes live in the same indexed journals.
    write_jsonl(
        &alpha_children.join("chain-orphan-child.jsonl"),
        &[session("chain-orphan-child", "C:\\SYNTHETIC\\alpha", None), user(
            "chain-orphan-user",
            "CHAIN_ORPHAN_TOKEN",
        )],
    )?;
    let mut null_parent = session("chain-null-child", "C:\\SYNTHETIC\\alpha", None);
    null_parent["parentSession"] = Value::Null;
    write_jsonl(
        &alpha_children.join("chain-null-child.jsonl"),
        &[null_parent, user("chain-null-user", "SYNTHETIC null parent field")],
    )?;
    let mut empty_parent = session("chain-empty-child", "C:\\SYNTHETIC\\alpha", None);
    empty_parent["parentSession"] = json!("");
    write_jsonl(
        &alpha_children.join("chain-empty-child.jsonl"),
        &[empty_parent, user("chain-empty-user", "SYNTHETIC empty parent field")],
    )?;
    let mut wrong_type_parent = session("raw-wrong-type-id", "C:\\SYNTHETIC\\alpha", None);
    wrong_type_parent["parentSession"] = json!(17);
    write_jsonl(
        &alpha_children.join("chain-wrong-type-child.jsonl"),
        &[wrong_type_parent, user("chain-wrong-type-user", "SYNTHETIC wrong-type parent field")],
    )?;
    write_jsonl(
        &alpha_children.join("chain-no-id-child.jsonl"),
        &[
            json!({"type": "session", "version": 3, "timestamp": TS, "cwd": "C:\\SYNTHETIC\\alpha"}),
            user("chain-no-id-user", "SYNTHETIC header without session id"),
        ],
    )?;
    write_jsonl(
        &alpha_children.join("chain-no-header-child.jsonl"),
        &[user("chain-no-header-user", "SYNTHETIC session without header")],
    )?;
    let malformed_line = serde_json::to_string(&user(
        "chain-malformed-user",
        "SYNTHETIC malformed header",
    ))
    .map_err(|e| err(format!("fixture json: {e}")))?;
    fs::write(
        alpha_children.join("chain-malformed-child.jsonl"),
        format!("{{not-json\n{malformed_line}\n"),
    )
    .map_err(|_| err("write malformed synthetic journal"))?;
    write_jsonl(
        &alpha_children.join("chain-outside-child.jsonl"),
        &child_lines(
            "chain-outside-child",
            &absolute(&out.join("outside").join("not-indexed.jsonl")),
            "SYNTHETIC outside-parent child prose",
        ),
    )?;
    for name in ["dup-parent-1", "dup-parent-2"] {
        write_jsonl(
            &alpha.join("alpha").join(format!("{name}.jsonl")),
            &[session("chain-duplicate-parent", "C:\\SYNTHETIC\\alpha", None), user(
                name,
                "CHAIN_DUP_TOKEN",
            )],
        )?;
    }
    write_jsonl(
        &alpha_children.join("chain-dup-child.jsonl"),
        &child_lines("chain-dup-child", "chain-duplicate-parent", "SYNTHETIC duplicate-parent child prose"),
    )?;
    write_jsonl(
        &alpha_children.join("chain-self-child.jsonl"),
        &child_lines(
            "chain-self-child",
            "chain-self-child",
            "SYNTHETIC self parent",
        ),
    )?;
    write_jsonl(
        &alpha_children.join("chain-unsupported-child.jsonl"),
        &child_lines(
            "chain-unsupported-child",
            "../unsupported.jsonl",
            "SYNTHETIC unsupported parent form",
        ),
    )?;

    write_jsonl(
        &beta_children.join("CHAIN_TASK_D.jsonl"),
        &child_lines("chain-beta-child", &beta_abs, "SYNTHETIC beta child prose"),
    )?;
    fs::write(codex.join("chain-codex.jsonl"), codex_journal())
        .map_err(|e| err(format!("write codex fixture: {e}")))?;

    outln!("wrote synthetic evidence-chain fixtures to {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::codex_journal;

    #[test]
    fn test_codex_journal_uses_only_synthetic_tokens() {
        let body = codex_journal();
        for token in [
            "chain-codex-session",
            "CHAIN_PROSE_CODEX",
            "CHAIN_CMD_CODEX",
            "CHAIN_ERROR_CODEX",
        ] {
            assert!(body.contains(token));
        }
        assert!(!body.contains("C:\\Users"));
    }
}
