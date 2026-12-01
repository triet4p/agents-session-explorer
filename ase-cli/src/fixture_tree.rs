//! Synthetic journals for the pinned session-tree CLI workflow.
//!
//! Every id, token and path below is synthetic and is written only below the
//! caller's output directory. No real session, index, sidecar, log or
//! credential is read. The numeric facts are fixture oracles, not corpus or
//! invoice conclusions.

use crate::cli_option::opt;
use crate::cli_output::outln;
use ase_core::{err, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const TS: &str = "2026-10-02T00:00:00.000Z";

fn line(value: &Value) -> String {
    format!("{value}\n")
}

fn head(id: &str, parent: Option<&str>) -> Value {
    let mut header = json!({
        "type": "session", "version": 3, "id": id, "timestamp": TS,
        "cwd": "C:\\SYNTHETIC\\tree", "title": "synthetic tree fixture"
    });
    if let Some(parent) = parent {
        header["parentSession"] = json!(parent);
    }
    header
}

fn user(id: &str) -> Value {
    json!({
        "type": "message", "id": id, "timestamp": TS,
        "message": {"role": "user", "content": [{"type": "text", "text": "synthetic"}]}
    })
}

/// One producer-shaped assistant turn. Cost `None` omits only the amount;
/// `usage = false` omits the whole usage object.
#[allow(clippy::too_many_arguments)]
fn turn(
    id: &str,
    parent: &str,
    cost: Option<f64>,
    clock: Option<(i64, i64)>,
    duration: Option<f64>,
    usage: bool,
    text: &str,
) -> Value {
    let mut message = json!({
        "role": "assistant", "model": "synthetic-tree", "stopReason": "stop",
        "content": [{"type": "text", "text": text}]
    });
    if let Some((start, end)) = clock {
        message["timestamp"] = json!(start);
        message["completedAt"] = json!(end);
    }
    if let Some(duration) = duration {
        message["duration"] = json!(duration);
    }
    if usage {
        let mut cost_obj = json!({"input": 1, "output": 1});
        if let Some(cost) = cost {
            cost_obj["total"] = json!(cost);
        }
        message["usage"] = json!({
            "input": 1, "output": 1, "totalTokens": 2, "cost": cost_obj
        });
    }
    json!({
        "type": "message", "id": id, "parentId": parent, "timestamp": TS,
        "message": message
    })
}

fn write(path: &Path, rows: &[Value]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| err(format!("create {}: {e}", parent.display())))?;
    }
    let text: String = rows.iter().map(line).collect();
    fs::write(path, text).map_err(|e| err(format!("write {}: {e}", path.display())))
}

/// Root: two shared-prefix turns, three active turns, seven abandoned turns.
/// Child: eleven priced turns (one reuses a root entry id), one explicit zero
/// and one missing amount. The fixture oracle is leaf 16, all 23, outside 7
/// and a shared clock union of 20.
fn oracle_root() -> Vec<Value> {
    let mut rows = vec![
        head("tree-root", None),
        user("u1"),
        turn(
            "shared-prefix-1",
            "u1",
            Some(1.0),
            Some((0, 10)),
            Some(100.0),
            true,
            "synthetic",
        ),
        turn(
            "shared-prefix-2",
            "shared-prefix-1",
            Some(1.0),
            Some((5, 15)),
            Some(100.0),
            true,
            "synthetic",
        ),
    ];
    let mut previous = String::from("shared-prefix-2");
    for index in 1..=7 {
        let id = format!("abandoned-{index}");
        let clock = (index == 1).then_some((15, 20));
        rows.push(turn(
            &id,
            &previous,
            Some(1.0),
            clock,
            Some(100.0),
            true,
            "synthetic",
        ));
        previous = id;
    }
    let mut previous = String::from("shared-prefix-2");
    for index in 1..=3 {
        let id = format!("active-{index}");
        rows.push(turn(
            &id,
            &previous,
            Some(1.0),
            None,
            Some(100.0),
            true,
            "synthetic",
        ));
        previous = id;
    }
    rows
}

fn oracle_child() -> Vec<Value> {
    let mut rows = vec![head("tree-child", Some("tree-root")), user("cu1")];
    let mut previous = String::from("cu1");
    for index in 1..=11 {
        let id = if index == 1 {
            String::from("shared-prefix-1")
        } else {
            format!("child-{index}")
        };
        let clock = match index {
            1 => Some((5, 12)),
            2 => Some((0, 10)),
            _ => None,
        };
        rows.push(turn(
            &id,
            &previous,
            Some(1.0),
            clock,
            Some(100.0),
            true,
            "synthetic",
        ));
        previous = id;
    }
    rows.push(turn(
        "child-zero",
        &previous,
        Some(0.0),
        Some((30, 25)),
        Some(100.0),
        true,
        "synthetic",
    ));
    rows.push(turn(
        "child-missing",
        "child-zero",
        None,
        None,
        Some(100.0),
        true,
        "synthetic",
    ));
    rows
}

fn priced_child(id: &str, parent: &str, cost: f64, text: &str) -> Vec<Value> {
    vec![
        head(id, Some(parent)),
        user("nu1"),
        turn("n1", "nu1", Some(cost), None, Some(10.0), true, text),
    ]
}

/// Write a synthetic tree plus a second project with an unrelated rejected
/// component, an unresolved edge and a linked canary branch. Callers select
/// only indexed paths; the fixture never discovers other files.
pub fn run(args: &[String]) -> Result<()> {
    let out = PathBuf::from(opt(args, "--out").ok_or_else(|| err("fixture-tree needs --out DIR"))?);
    let main = out.join("roots").join("main");
    let stem = main.join("tree-root");
    let canary = out.join("roots").join("canary");
    let canary_clean = canary.join("clean");
    let canary_uncertain = canary.join("uncertain");
    write(&main.join("tree-root.jsonl"), &oracle_root())?;
    write(&stem.join("tree-child.jsonl"), &oracle_child())?;

    write(
        &canary_clean.join("ambiguous-a.jsonl"),
        &[head("tree-ambiguous-target", None), user("aa")],
    )?;
    write(
        &canary_clean.join("ambiguous-b.jsonl"),
        &[head("tree-ambiguous-target", None), user("ab")],
    )?;
    write(
        &canary_clean.join("ambiguous-child.jsonl"),
        &priced_child(
            "tree-ambiguous-child",
            "tree-ambiguous-target",
            7.0,
            "synthetic",
        ),
    )?;
    write(
        &canary_uncertain.join("unresolved-child.jsonl"),
        &priced_child(
            "tree-unresolved-child",
            "tree-absent-parent",
            11.0,
            "synthetic",
        ),
    )?;
    write(
        &stem.join("self-child.jsonl"),
        &priced_child("tree-self-child", "tree-self-child", 13.0, "synthetic"),
    )?;
    // A bare indexed filename is a diagnostic candidate, never a link.
    write(
        &canary_uncertain.join("filename-child.jsonl"),
        &priced_child("tree-filename-child", "tree-child.jsonl", 17.0, "synthetic"),
    )?;
    // Two mutually declaring sessions form a bounded cycle; neither is
    // reachable from the verified root and neither receives a random parent.
    write(
        &stem.join("cycle-a.jsonl"),
        &[head("tree-cycle-a", Some("tree-cycle-b")), user("ca")],
    )?;
    write(
        &stem.join("cycle-b.jsonl"),
        &[head("tree-cycle-b", Some("tree-cycle-a")), user("cb")],
    )?;
    let mut no_cost = vec![head("tree-no-cost", Some("tree-root")), user("ncu1")];
    no_cost.push(turn("nc1", "ncu1", None, None, None, true, "synthetic"));
    no_cost.push(turn("nc2", "nc1", None, None, None, true, "synthetic"));
    write(&stem.join("no-cost.jsonl"), &no_cost)?;
    write(
        &stem.join("empty.jsonl"),
        &[head("tree-empty", Some("tree-root")), user("eu1")],
    )?;

    write(
        &canary.join("canary.jsonl"),
        &priced_child(
            "tree-canary",
            "tree-root",
            99.0,
            "TREE_CANARY_SECRET_TOKEN synthetic canary prose",
        ),
    )?;

    outln!("wrote synthetic session-tree fixtures to {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_oracle_children_keep_the_fixture_cost_shape() {
        let rows = oracle_child();
        assert_eq!(rows.len(), 16);
        assert_eq!(rows[1]["id"], "cu1");
        assert_eq!(rows[2]["id"], "shared-prefix-1");
        assert_eq!(rows[13]["id"], "child-11");
        assert_eq!(rows[14]["message"]["usage"]["cost"]["total"], 0.0);
        assert!(rows[15]["message"]["usage"]["cost"].get("total").is_none());
    }
}
