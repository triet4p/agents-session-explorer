//! Synthetic-only fixture construction and subprocess helpers for label tests.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const TS: &str = "2026-01-01T00:00:00.000Z";

pub(crate) struct Cli {
    pub(crate) exe: PathBuf,
    pub(crate) cwd: PathBuf,
}

impl Cli {
    pub(crate) fn run(&self, values: &[String]) -> Output {
        let home = self.cwd.join("isolated-home");
        Command::new(&self.exe)
            .args(values)
            .current_dir(&self.cwd)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("APPDATA", &home)
            .env("LOCALAPPDATA", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("ASE_OMP_ROOT", self.cwd.join("no-default-omp"))
            .env("ASE_CODEX_ROOT", self.cwd.join("no-default-codex"))
            .env_remove("OPENAI_API_KEY")
            .env_remove("GEMINI_API_KEY")
            .output()
            .expect("run ase")
    }

    pub(crate) fn run_words(&self, values: &[&str]) -> Output {
        self.run(&values.iter().map(|value| (*value).to_string()).collect::<Vec<_>>())
    }
}

pub(crate) struct Fixture {
    pub(crate) cli: Cli,
    pub(crate) index: String,
    pub(crate) generation: String,
    pub(crate) root_a: PathBuf,
    pub(crate) root_b: PathBuf,
    pub(crate) codex_root: PathBuf,
    pub(crate) parent_a: PathBuf,
    pub(crate) address_path: PathBuf,
}

fn scratch(name: &str) -> Cli {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let cwd = repo
        .join(".tmp")
        .join(format!("{name}-{}", std::process::id()));
    if cwd.exists() {
        fs::remove_dir_all(&cwd).unwrap();
    }
    fs::create_dir_all(&cwd).unwrap();
    Cli {
        exe: PathBuf::from(BIN),
        cwd,
    }
}

pub(crate) fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

pub(crate) fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

pub(crate) fn report(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("JSON output")
}

fn session(id: &str, parent: Option<&str>) -> Value {
    let mut header = json!({
        "type": "session",
        "version": 3,
        "id": id,
        "timestamp": TS,
        "cwd": "C:/SYNTHETIC/workspace",
        "title": "synthetic label fixture",
    });
    if let Some(parent) = parent {
        header["parentSession"] = json!(parent);
    }
    header
}

fn tasks(names: &[&str]) -> Vec<Value> {
    names
        .iter()
        .map(|name| {
            json!({
                "name": name,
                "agent": "gold-task",
                "task": "synthetic task prompt",
                "solutionSpace": "synthetic fixture",
            })
        })
        .collect()
}

fn task_call(call_id: &str, names: &[&str]) -> Value {
    json!({
        "type": "message",
        "timestamp": TS,
        "message": {
            "role": "assistant",
            "content": [{
                "type": "toolCall",
                "id": call_id,
                "name": "task",
                "arguments": {"tasks": tasks(names)},
            }],
        },
    })
}

fn custom_task_start(call_id: &str, names: &[&str]) -> Value {
    json!({
        "type": "custom",
        "timestamp": TS,
        "customType": "tool_execution_start",
        "data": {
            "toolName": "task",
            "toolCallId": call_id,
            "args": {"tasks": tasks(names)},
        },
    })
}

fn task_result(
    call_id: Option<&str>,
    tool_name: Option<&str>,
    is_error: Option<bool>,
    blocks: &[&str],
) -> Value {
    let content: Vec<Value> = blocks
        .iter()
        .map(|block| json!({"type": "text", "text": block}))
        .collect();
    let mut message = json!({"role": "toolResult", "content": content});
    if let Some(call_id) = call_id {
        message["toolCallId"] = json!(call_id);
    }
    if let Some(tool_name) = tool_name {
        message["toolName"] = json!(tool_name);
    }
    if let Some(is_error) = is_error {
        message["isError"] = json!(is_error);
    }
    json!({"type": "message", "timestamp": TS, "message": message})
}

fn dispatch_parent() -> Value {
    json!({
        "type": "custom",
        "timestamp": TS,
        "customType": "task_dispatch_v1",
        "data": {
            "dispatch_id": "11111111-1111-4111-8111-111111111111",
            "parent_session_id": "parent-a",
            "parent_tool_call_id": "dispatch-call",
            "spawn_index": 0,
            "project_id": "SYN-PROJECT",
            "task_id": "TASK-77",
            "attempt_id": "1",
        },
    })
}

fn dispatch_child() -> Value {
    json!({
        "type": "custom",
        "timestamp": TS,
        "customType": "task_dispatch_child_v1",
        "data": {
            "dispatch_id": "11111111-1111-4111-8111-111111111111",
            "session_id": "dispatch-session",
        },
    })
}

fn jsonl_bytes(rows: &[Value]) -> Vec<u8> {
    let mut output = Vec::new();
    for row in rows {
        output.extend_from_slice(&serde_json::to_vec(row).unwrap());
        output.push(b'\n');
    }
    output
}

fn write_jsonl(path: &Path, rows: &[Value]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, jsonl_bytes(rows)).unwrap();
}

fn write_child(root: &Path, stem: &str, id: &str, parent: &str) -> PathBuf {
    let path = root.join(format!("{stem}.jsonl"));
    write_jsonl(&path, &[session(id, Some(parent))]);
    path
}

fn add_task_filename_candidates(root: &Path) {
    for (stem, id) in [
        ("S15Publish", "sid-publish-a"),
        ("S15PackageReview", "sid-package"),
        ("Sprint15Plan", "sid-plan"),
        ("S15Repeat", "sid-repeat"),
        ("S15MultiA", "sid-multi-a"),
        ("S15MultiB", "sid-multi-b"),
        ("S15FailedError", "sid-error"),
        ("S15FailedTag", "sid-failed"),
        ("S15Wait", "sid-wait"),
        ("S15Orphan", "sid-orphan"),
        ("S15T1Agent1", "sid-grammar"),
    ] {
        write_child(root, stem, id, "parent-a");
    }
    write_child(root, "different-child", "S15Publish", "parent-a");
    write_child(root, "header-only", "sid-header-only", "parent-a");
    write_child(root, "duplicate-session-id", "sid-publish-a", "parent-a");
}

pub(crate) fn fixture(name: &str) -> Fixture {
    let cli = scratch(name);
    let root_a = cli.cwd.join("omp-a");
    let root_b = cli.cwd.join("omp-b");
    let codex_root = cli.cwd.join("codex");
    let canary_root = cli.cwd.join("outside-canary");
    fs::create_dir_all(&root_a).unwrap();
    fs::create_dir_all(&root_b).unwrap();
    fs::create_dir_all(&codex_root).unwrap();
    fs::create_dir_all(&canary_root).unwrap();

    let parent_a = root_a.join("parent-a.jsonl");
    let mut parent_a_rows = vec![session("parent-a", None)];
    parent_a_rows.extend([
        task_call("shared-call", &["S15Publish"]),
        task_result(Some("shared-call"), Some("task"), Some(false), &["Spawned agent `S15Publish`"]),
        task_call("repeat-publish", &["S15Publish"]),
        task_result(Some("repeat-publish"), Some("task"), Some(false), &["Spawned agent `S15Publish`"]),
        task_call("package-call", &["S15PackageReview"]),
        task_result(Some("package-call"), Some("task"), None, &["<task-result id=\"S15PackageReview\" status=\"completed\">"]),
        custom_task_start("plan-call", &["Sprint15Plan"]),
        task_result(Some("plan-call"), Some("task"), None, &["Spawned agent `Sprint15Plan`"]),
        task_call("repeat-call", &["S15Repeat", "S15Repeat"]),
        task_result(
            Some("repeat-call"),
            Some("task"),
            None,
            &[
                "unrelated S15Repeat mention",
                "Spawned agent `S15Repeat`",
                "Spawned agent `S15Repeat`",
            ],
        ),
        task_call("multi-call", &["S15MultiA", "S15MultiB"]),
        task_result(
            Some("multi-call"),
            Some("task"),
            None,
            &["Spawned agent `S15MultiA` and Spawned agent `S15MultiB`"],
        ),
        task_call("error-call", &["S15FailedError"]),
        task_result(Some("error-call"), Some("task"), Some(true), &["Spawned agent `S15FailedError`"]),
        task_call("failed-call", &["S15FailedTag"]),
        task_result(Some("failed-call"), Some("task"), None, &["<task-result id=\"S15FailedTag\" status=\"failed\">"]),
        task_result(None, Some("wait"), None, &["<task-result id=\"S15Wait\" status=\"completed\">"]),
        task_result(Some("orphan-call"), Some("task"), None, &["<task-result id=\"S15Orphan\" status=\"completed\">"]),
        task_result(Some("preflight-call"), Some("task"), None, &["Task S15Preflight failed preflight"]),
        task_call("grammar-call", &["S15T1Agent1"]),
        task_result(Some("grammar-call"), Some("task"), None, &["Spawned agent `S15T1Agent1`"]),
        json!({
            "type": "message",
            "timestamp": TS,
            "message": {
                "role": "user",
                "content": [{"type": "text", "text": "S15Publish S15PackageReview Sprint15Plan S15ProseOnly"}],
            },
        }),
        task_call("duplicate-call", &["S15DuplicateA"]),
        task_call("duplicate-call", &["S15DuplicateB"]),
        task_result(
            Some("duplicate-call"),
            Some("task"),
            None,
            &["<task-result id=\"S15AmbiguousResult\" status=\"completed\">"]
        ),
        task_call("dispatch-call", &["dispatch-display"]),
        dispatch_parent(),
    ]);
    write_jsonl(&parent_a, &parent_a_rows);

    let parent_b = root_b.join("parent-b.jsonl");
    write_jsonl(
        &parent_b,
        &[
            session("parent-b", None),
            task_call("shared-call", &["S15Publish"]),
            task_result(Some("shared-call"), Some("task"), None, &["Spawned agent `S15Publish`"]),
        ],
    );
    add_task_filename_candidates(&root_a);
    let dispatch_child_path = root_a.join("dispatch-control.jsonl");
    write_jsonl(&dispatch_child_path, &[session("dispatch-session", None), dispatch_child()]);
    write_child(&root_b, "S15Publish", "sid-publish-b", "parent-b");

    write_jsonl(
        &root_a.join("prose-only.jsonl"),
        &[
            session("prose-only-session", None),
            json!({
                "type": "message",
                "timestamp": TS,
                "message": {
                    "role": "user",
                    "content": [{"type": "text", "text": "S15ProseOnly"}],
                },
            }),
        ],
    );
    let canary_path = canary_root.join("CANARY_LABEL.jsonl");
    write_jsonl(&canary_path, &[session("CANARY_SESSION", None)]);
    write_jsonl(
        &codex_root.join("S15Publish.jsonl"),
        &[json!({
            "type": "session_meta",
            "payload": {"id": "S15Publish", "timestamp": TS},
        })],
    );
    let codex_zstd = jsonl_bytes(&[json!({
        "type": "session_meta",
        "payload": {"id": "S15Publish", "timestamp": TS},
    })]);
    let codex_zstd = zstd::stream::encode_all(Cursor::new(codex_zstd), 0).unwrap();
    fs::write(codex_root.join("S15Publish.jsonl.zst"), codex_zstd).unwrap();

    let index = "labels.ase.index".to_string();
    let index_output = cli.run(&args(&[
        "index",
        "--layer",
        "all",
        "--omp-root",
        root_a.to_str().unwrap(),
        "--omp-root",
        root_b.to_str().unwrap(),
        "--codex-root",
        codex_root.to_str().unwrap(),
        "--index",
        &index,
        "--json",
    ]));
    assert!(index_output.status.success(), "{}", text(&index_output));
    let generation = report(&index_output)["publication"]["generation"]
        .as_str()
        .expect("published generation")
        .to_string();
    let address_path = cli
        .cwd
        .join("generations")
        .join(&generation)
        .join("address.bin");
    Fixture {
        cli,
        index,
        generation,
        root_a,
        root_b,
        codex_root,
        parent_a,
        address_path,
    }
}

pub(crate) fn raw_labels<'a>(report: &'a Value, source_kind: &str, label: &str) -> Vec<&'a Value> {
    report["occurrences"]
        .as_array()
        .expect("occurrences")
        .iter()
        .filter(|occurrence| {
            occurrence["source_kind"] == source_kind && occurrence["label"] == label
        })
        .collect()
}

pub(crate) fn filename_ids(report: &Value, label: &str) -> HashSet<u64> {
    report["occurrences"]
        .as_array()
        .expect("occurrences")
        .iter()
        .filter(|occurrence| {
            occurrence["source_kind"] == "indexed_filename_stem"
                && occurrence["label"] == label
        })
        .filter_map(|occurrence| occurrence["evidence"]["file_id"].as_u64())
        .collect()
}

pub(crate) fn contains_key(value: &Value, target: &str) -> bool {
    match value {
        Value::Object(object) => {
            object.contains_key(target) || object.values().any(|value| contains_key(value, target))
        }
        Value::Array(values) => values.iter().any(|value| contains_key(value, target)),
        _ => false,
    }
}

pub(crate) fn has_string(value: &Value, target: &str) -> bool {
    match value {
        Value::String(text) => text == target,
        Value::Object(object) => object.values().any(|value| has_string(value, target)),
        Value::Array(values) => values.iter().any(|value| has_string(value, target)),
        _ => false,
    }
}

pub(crate) fn label_scan(fixture: &Fixture, selection: &[&str], output: &str) -> (Output, Value) {
    let mut command = vec![
        "adapter".to_string(),
        "omp-stock".to_string(),
        "labels".to_string(),
    ];
    command.extend(selection.iter().map(|value| (*value).to_string()));
    command.extend([
        "--index".to_string(),
        fixture.index.clone(),
        "--generation".to_string(),
        fixture.generation.clone(),
        "--out".to_string(),
        output.to_string(),
        "--json".to_string(),
    ]);
    let result = fixture.cli.run(&command);
    assert!(result.status.success(), "{}", text(&result));
    let json = report(&result);
    (result, json)
}

pub(crate) fn reopen(fixture: &Fixture, artifact: &str, generation: &str) -> Output {
    fixture.cli.run(&[
        "adapter".into(),
        "omp-stock".into(),
        "labels".into(),
        "--reopen".into(),
        artifact.into(),
        "--index".into(),
        fixture.index.clone(),
        "--generation".into(),
        generation.into(),
        "--json".into(),
    ])
}
