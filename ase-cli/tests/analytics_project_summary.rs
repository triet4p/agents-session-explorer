//! Synthetic CLI coverage for the bounded project summary.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const CANARY: &str = "SUMMARY-CANARY-PRIVATE";
const START: &str = "2026-06-01T00:00:00.000Z";
const END: &str = "2026-06-02T00:00:00.000Z";
const START_MS: i64 = 1_780_272_000_000;
const END_MS: i64 = 1_780_358_400_000;
const LATEST: &str = "2026-06-03T00:00:00.000Z";
const EARLY: &str = "2026-06-01T00:00:00.000Z";

#[derive(Clone, Copy)]
struct Turn {
    cost: Option<f64>,
    stop: &'static str,
    timestamp_ms: Option<i64>,
}

fn event(value: Value) -> String {
    format!("{value}\n")
}

fn synthetic_journal(id: &str, header_timestamp: &str, turns: &[Turn], labels: &[&str]) -> String {
    let mut lines = vec![event(json!({
        "type": "session",
        "version": 3,
        "id": id,
        "timestamp": header_timestamp,
        "cwd": format!("C:/SYNTHETIC/{CANARY}"),
        "title": CANARY
    }))];
    let user_id = format!("{id}-user");
    lines.push(event(json!({
        "type": "message",
        "id": user_id,
        "parentId": null,
        "timestamp": header_timestamp,
        "message": {
            "role": "user",
            "content": [{"type": "text", "text": CANARY}]
        }
    })));

    let mut parent = format!("{id}-user");
    for (ordinal, turn) in turns.iter().enumerate() {
        let turn_id = format!("{id}-turn-{ordinal}");
        let entry_timestamp = if turn.timestamp_ms == Some(END_MS) {
            END
        } else {
            START
        };
        let mut message = json!({
            "role": "assistant",
            "content": [{"type": "text", "text": CANARY}],
            "stopReason": turn.stop,
            "usage": {"cost": {}}
        });
        if let Some(timestamp) = turn.timestamp_ms {
            message["timestamp"] = json!(timestamp);
        }
        if let Some(cost) = turn.cost {
            message["usage"]["cost"]["total"] = json!(cost);
        }
        lines.push(event(json!({
            "type": "message",
            "id": turn_id,
            "parentId": parent,
            "timestamp": entry_timestamp,
            "message": message
        })));
        parent = format!("{id}-turn-{ordinal}");
    }

    for (ordinal, label) in labels.iter().enumerate() {
        let call_id = format!("{id}-task-call-{ordinal}");
        let event_id = format!("{call_id}-event");
        lines.push(event(json!({
            "type": "message",
            "id": event_id,
            "parentId": parent,
            "timestamp": "2026-06-04T00:00:00.000Z",
            "message": {
                "role": "assistant",
                "content": [{
                    "type": "toolCall",
                    "id": call_id,
                    "name": "task",
                    "arguments": {
                        "i": CANARY,
                        "tasks": [{"name": label, "agent": "synthetic", "task": CANARY}]
                    }
                }]
            }
        })));
        parent = event_id;
    }
    lines.join("")
}

struct Fixture {
    root: PathBuf,
    root_a: PathBuf,
    root_b: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ase-summary-{}-{nonce}", std::process::id()));
        let root_a = root.join("source roots/alpha");
        let root_b = root.join("source roots/beta");
        let fixture = Fixture { root, root_a, root_b };

        fixture.write_journal(
            "alpha",
            "demo/zero.jsonl",
            "zero-session",
            EARLY,
            &[Turn { cost: Some(0.0), stop: "stop", timestamp_ms: Some(START_MS) },
              Turn { cost: Some(100.0), stop: "stop", timestamp_ms: Some(END_MS) }],
            &[],
        );
        fixture.write_journal(
            "alpha",
            "demo/missing.jsonl",
            "missing-session",
            EARLY,
            &[Turn { cost: None, stop: "mystery", timestamp_ms: Some(START_MS) }],
            &[],
        );
        fixture.write_journal(
            "alpha",
            "demo/expensive.jsonl",
            "expensive-session",
            LATEST,
            &[Turn { cost: Some(1.25), stop: "error", timestamp_ms: Some(START_MS) }],
            &["repeat-label", "repeat-label", "ambiguous-label"],
        );
        fixture.write_journal(
            "alpha",
            "demo/same-a.jsonl",
            "shared-session",
            EARLY,
            &[Turn { cost: Some(0.5), stop: "stop", timestamp_ms: Some(START_MS) }],
            &[],
        );
        fixture.write_journal(
            "beta",
            "demo/same-b.jsonl",
            "shared-session",
            EARLY,
            &[Turn { cost: Some(0.5), stop: "stop", timestamp_ms: Some(START_MS) }],
            &[],
        );
        fixture.write_journal(
            "alpha",
            "demo/unknown.jsonl",
            "unknown-session",
            EARLY,
            &[Turn { cost: Some(0.25), stop: "synthetic-unknown", timestamp_ms: Some(START_MS) }],
            &[],
        );
        fixture.write_journal(
            "alpha",
            "demo/same-a/ambiguous-label.jsonl",
            "child-a-session",
            EARLY,
            &[],
            &[],
        );
        fixture.write_journal(
            "beta",
            "demo/same-b/ambiguous-label.jsonl",
            "child-b-session",
            EARLY,
            &[],
            &[],
        );
        fixture.write_journal(
            "canary",
            "canary.jsonl",
            "unindexed-canary",
            LATEST,
            &[Turn { cost: Some(999.0), stop: "error", timestamp_ms: Some(START_MS) }],
            &[CANARY],
        );
        fs::create_dir_all(fixture.path("cwd")).expect("fixture cwd");
        fs::create_dir_all(fixture.path("home")).expect("fixture home");
        fixture
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn write_journal(
        &self,
        root: &str,
        relative: &str,
        id: &str,
        header_timestamp: &str,
        turns: &[Turn],
        labels: &[&str],
    ) {
        let base = match root {
            "alpha" => self.root_a.clone(),
            "beta" => self.root_b.clone(),
            "canary" => self.root.join("canary source"),
            _ => panic!("unknown synthetic root"),
        };
        let path = base.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("fixture parent");
        }
        fs::write(path, synthetic_journal(id, header_timestamp, turns, labels))
            .expect("fixture journal");
    }

    fn command(&self, args: &[String]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .current_dir(self.path("cwd"))
            .env("HOME", self.path("home"))
            .env("USERPROFILE", self.path("home"))
            .env("APPDATA", self.path("home"))
            .env("LOCALAPPDATA", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("home"))
            .env("ASE_OMP_ROOT", self.path("canary source"))
            .env("ASE_CODEX_ROOT", self.path("canary source"))
            .env_remove("OPENAI_API_KEY")
            .env_remove("GEMINI_API_KEY")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[String]) -> Output {
        self.command(args).output().expect("ase subprocess")
    }

    fn run_json(&self, args: &[String]) -> Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "ase {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("ase JSON output")
    }

    fn publish(&self, index: &Path) {
        let args = vec![
            "index".to_string(),
            "--layer".to_string(),
            "all".to_string(),
            "--omp-root".to_string(),
            self.root_a.to_string_lossy().into_owned(),
            "--omp-root".to_string(),
            self.root_b.to_string_lossy().into_owned(),
            "--index".to_string(),
            index.to_string_lossy().into_owned(),
            "--json".to_string(),
        ];
        let output = self.run_json(&args);
        assert_eq!(output["publication"]["status"], "ready");
    }

    fn analytics_args(&self, index: &Path, options: &[&str]) -> Vec<String> {
        let mut args = vec![
            "analytics".to_string(),
            "project".to_string(),
            "--index".to_string(),
            index.to_string_lossy().into_owned(),
        ];
        args.extend(options.iter().map(|value| (*value).to_string()));
        args.push("--json".to_string());
        args
    }

    fn summary(&self, index: &Path, limit: &str, start: &str, end: &str) -> Value {
        self.run_json(&self.analytics_args(
            index,
            &["--summary", "--summary-limit", limit, "--start", start, "--end", end],
        ))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}


#[test]
fn project_summary_keeps_cost_failures_labels_and_navigation_reopenable() {
    let fixture = Fixture::new();
    let index = fixture.path("analytics summary.ase.index");
    fixture.publish(&index);

    let summary = fixture.summary(&index, "20", START, END);
    assert_eq!(summary["schema"], "project-analytics-summary-v1");
    assert_eq!(summary["view"], "summary");
    assert_eq!(summary["status"], "ok");
    assert_eq!(summary["period"]["field"], "message.timestamp");
    assert_eq!(summary["period"]["window"]["bounds"], "[start,end)");
    assert_eq!(summary["cost"]["unit"], "USD");
    assert_eq!(summary["cost"]["branch_mode"], "all branches");
    assert_eq!(summary["failed"]["failed_values"][0], "error");
    assert_eq!(summary["failed"]["unit"], "active-leaf assistant usage turn");

    let recent = summary["latest_sessions"]["items"].as_array().expect("recent items");
    assert_eq!(recent.len(), 6);
    let duplicate_projects: Vec<&Value> = recent
        .iter()
        .filter(|item| item["project"] == "demo")
        .collect();
    assert_eq!(duplicate_projects.len(), 6);
    let distinct_project_ids: std::collections::BTreeSet<&str> = duplicate_projects
        .iter()
        .map(|item| item["project_id"].as_str().expect("project id"))
        .collect();
    assert_eq!(distinct_project_ids.len(), 2);
    let tied_project_ids: Vec<&str> = recent
        .iter()
        .filter(|item| item["timestamp"] == EARLY)
        .map(|item| item["project_id"].as_str().expect("project id"))
        .collect();
    let mut sorted_tied_project_ids = tied_project_ids.clone();
    sorted_tied_project_ids.sort_unstable();
    assert_eq!(tied_project_ids, sorted_tied_project_ids);

    let highest = summary["highest_cost_sessions"]["items"]
        .as_array()
        .expect("cost items");
    assert_eq!(highest[0]["session_id"], "expensive-session");
    assert_eq!(highest[0]["cost_usd"], 1.25);
    assert!(summary["highest_cost_sessions"]["truncated"] == false);
    assert_eq!(summary["highest_cost_sessions"]["unknown_cost_sessions"], 1);
    let zero = highest
        .iter()
        .find(|item| item["session_id"] == "zero-session")
        .expect("known zero cost stays rankable");
    assert_eq!(zero["cost_usd"], 0.0);
    assert_eq!(zero["cost_coverage"]["known_turns"], 1);
    assert_eq!(zero["cost_coverage"]["turns_considered"], 1);
    assert!(highest.iter().all(|item| item["session_id"] != "missing-session"));

    let failed = summary["failed_sessions"]["items"]
        .as_array()
        .expect("failed items");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["session_id"], "expensive-session");
    assert_eq!(failed[0]["failed_turns"], 1);
    assert_eq!(summary["failed"]["coverage"]["unknown_outcome_turns"], 2);

    let labels = summary["subagent_labels"]["items"]
        .as_array()
        .expect("label items");
    let repeated: Vec<&Value> = labels
        .iter()
        .filter(|item| item["label"] == "repeat-label")
        .collect();
    assert_eq!(repeated.len(), 2);
    assert_ne!(repeated[0]["occurrence_id"], repeated[1]["occurrence_id"]);
    let ambiguous = labels
        .iter()
        .find(|item| item["label"] == "ambiguous-label")
        .expect("ambiguous label occurrence");
    assert_eq!(ambiguous["association_status"], "ambiguous");
    assert_eq!(ambiguous["navigation"]["status"], "ready");
    assert_eq!(ambiguous["navigation"]["kind"], "label_occurrence");
    let label_args = ambiguous["navigation"]["flags"]
        .as_array()
        .expect("label locator flags")
        .iter()
        .map(|flag| flag.as_str().expect("string label flag").to_string())
        .collect::<Vec<_>>();
    let reopened_labels = fixture.run_json(&label_args);
    assert!(reopened_labels["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["occurrence_id"] == ambiguous["occurrence_id"]));


    let pinned = &highest[0]["navigation"];
    assert_eq!(pinned["status"], "ready");
    assert_eq!(pinned["kind"], "work_session");
    let flags = pinned["flags"].as_array().expect("work locator flags");
    let index_flag = flags.iter().position(|flag| flag == "--index").expect("index pin");
    let generation_flag = flags
        .iter()
        .position(|flag| flag == "--generation")
        .expect("generation pin");
    assert_eq!(flags[index_flag + 1], index.to_string_lossy().as_ref());
    assert_eq!(flags[generation_flag + 1], summary["generation"]);
    let work_args = flags
        .iter()
        .map(|flag| flag.as_str().expect("string work flag").to_string())
        .collect::<Vec<_>>();
    let work_session = fixture.run_json(&work_args);
    assert_eq!(work_session["command"], "work session");
    assert_eq!(work_session["projection"]["session_id"], "expensive-session");


    let ambiguous_sessions: Vec<&Value> = recent
        .iter()
        .filter(|item| item["session_header"]["unique"] == false)
        .collect();
    assert_eq!(ambiguous_sessions.len(), 2);
    assert!(ambiguous_sessions.iter().all(|item| {
        item["navigation"]["status"] == "refused"
            && item["navigation"].get("flags").is_none()
    }));

    let rendered = summary.to_string();
    assert!(!rendered.contains(CANARY));
    assert!(!rendered.contains(fixture.root_a.to_string_lossy().as_ref()));
    assert!(!rendered.contains(fixture.root_b.to_string_lossy().as_ref()));

    let legacy = fixture.run_json(&fixture.analytics_args(&index, &[]));
    assert_eq!(legacy["command"], "analytics project");
    assert!(legacy.get("schema").is_none());
    assert!(legacy.get("totals").is_some());
}

#[test]
fn project_summary_reports_empty_limits_and_refuses_stale_pins() {
    let fixture = Fixture::new();
    let index = fixture.path("analytics summary.ase.index");
    fixture.publish(&index);

    let empty = fixture.summary(
        &index,
        "20",
        "2026-06-05T00:00:00.000Z",
        "2026-06-06T00:00:00.000Z",
    );
    assert!(empty["highest_cost_sessions"]["items"].as_array().unwrap().is_empty());
    assert!(empty["failed_sessions"]["items"].as_array().unwrap().is_empty());
    assert_eq!(empty["highest_cost_sessions"]["truncated"], false);
    assert_eq!(empty["cost"]["coverage"]["known_total_usd"], Value::Null);

    let limited = fixture.summary(&index, "1", START, END);
    for section in ["latest_sessions", "highest_cost_sessions", "failed_sessions", "subagent_labels"] {
        assert!(limited[section]["items"].as_array().unwrap().len() <= 1);
    }
    assert_eq!(limited["highest_cost_sessions"]["truncated"], true);
    assert_eq!(limited["subagent_labels"]["truncated"], true);

    let stale_args = fixture.analytics_args(
        &index,
        &["--summary", "--generation", "stale-generation"],
    );
    let stale = fixture.run(&stale_args);
    assert_eq!(stale.status.code(), Some(4));
    let stale_report: Value = serde_json::from_slice(&stale.stdout).expect("stale pin JSON");
    assert_eq!(stale_report["status"], "generation_mismatch");
    assert!(!stale_report.to_string().contains(CANARY));

    let invalid_limit = fixture.run(&fixture.analytics_args(
        &index,
        &["--summary", "--summary-limit", "0"],
    ));
    assert_eq!(invalid_limit.status.code(), Some(2));
}

#[test]
fn project_summary_fails_closed_on_stale_indexed_journal() {
    let fixture = Fixture::new();
    let index = fixture.path("analytics summary.ase.index");
    fixture.publish(&index);

    fixture.write_journal(
        "alpha",
        "demo/expensive.jsonl",
        "expensive-session",
        LATEST,
        &[Turn { cost: Some(1.25), stop: "error", timestamp_ms: Some(START_MS) }],
        &["stale-labelx", "repeat-label", "ambiguous-label"],
    );
    let args = fixture.analytics_args(
        &index,
        &[
            "--summary",
            "--summary-limit",
            "20",
            "--start",
            START,
            "--end",
            END,
            "--json",
        ],
    );
    let output = fixture.run(&args);
    assert_eq!(
        output.status.code(),
        Some(2),
        "stale project summary must fail closed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("snapshot mismatch"));
    assert!(!stderr.contains(CANARY));
}
