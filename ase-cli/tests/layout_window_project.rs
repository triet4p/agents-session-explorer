//! Layout and period-window behavior of `work project` / `analytics project`.
//!
//! Every journal, root and canary below is synthetic and stays in the test
//! scratch tree. No real session, index, log, profile or credential is read.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const CANARY: &str = "CANARY-LAYOUT-TOKEN";
const START: &str = "2026-06-01T00:00:00.000Z";
const END: &str = "2026-06-02T00:00:00.000Z";
const EARLY: &str = "2026-05-01T00:00:00.000Z";
const IN_WINDOW_TS: i64 = 1_780_273_800_000;
const LEAF_TS: i64 = 1_780_275_600_000;
const OUT_WINDOW_TS: i64 = 1_778_803_200_000;

fn session_line(id: &str, ts: &str) -> String {
    format!(
        "{}\n",
        json!({
            "type": "session", "version": 3, "id": id, "timestamp": ts,
            "cwd": "C:/SYNTHETIC/layout", "title": "synthetic layout fixture"
        })
    )
}

fn user_line(id: &str, ts: &str) -> String {
    format!(
        "{}\n",
        json!({
            "type": "message", "id": id, "parentId": null, "timestamp": ts,
            "message": {"role": "user", "content": [{"type": "text", "text": "synthetic question"}]}
        })
    )
}

fn assistant_line(id: &str, parent: &str, ts: &str, msg_ts: i64, cost: f64) -> String {
    format!(
        "{}\n",
        json!({
            "type": "message", "id": id, "parentId": parent, "timestamp": ts,
            "message": {
                "role": "assistant", "content": [{"type": "text", "text": "synthetic reply"}],
                "stopReason": "stop", "model": "synthetic-model", "duration": 2.0,
                "timestamp": msg_ts, "completedAt": msg_ts + 2000,
                "usage": {
                    "input": 1, "output": 1, "totalTokens": 2,
                    "cost": {"input": cost, "output": 0.0, "cacheRead": 0, "cacheWrite": 0, "total": cost}
                }
            }
        })
    )
}

/// Turns are `(id, line_timestamp, message.timestamp, stored cost)`.
fn journal(id: &str, header_ts: &str, turns: &[(&str, &str, i64, f64)]) -> String {
    let user_id = format!("{id}-user");
    let mut text = session_line(id, header_ts);
    text.push_str(&user_line(&user_id, header_ts));
    for (turn_id, line_ts, msg_ts, cost) in turns {
        text.push_str(&assistant_line(turn_id, &user_id, line_ts, *msg_ts, *cost));
    }
    text
}

fn one_turn(id: &str, header_ts: &str, msg_ts: i64) -> String {
    let turn_id = format!("{id}-turn");
    journal(id, header_ts, &[(&turn_id, "2026-06-01T01:00:00.000Z", msg_ts, 0.5)])
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Fixture {
        let base = match option_env!("CARGO_TARGET_TMPDIR") {
            Some(dir) => PathBuf::from(dir),
            None => Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target"),
        };
        let root = base
            .join("ase-layout-window")
            .join(format!("{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let fixture = Fixture { root };
        fs::create_dir_all(fixture.path("cwd")).expect("fixture cwd");
        fixture
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.path(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("fixture parent");
        }
        fs::write(path, content).expect("fixture write");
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
            .env("ASE_OMP_ROOT", self.path("canary-env"))
            .env("ASE_CODEX_ROOT", self.path("canary-env"))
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

    fn publish(&self, index: &Path, roots: &[&str]) {
        let mut args = vec![
            "index".to_string(),
            "--layer".to_string(),
            "all".to_string(),
            "--index".to_string(),
            index.to_string_lossy().into_owned(),
        ];
        for root in roots {
            args.push("--omp-root".to_string());
            args.push(self.path(root).to_string_lossy().into_owned());
        }
        args.push("--json".to_string());
        self.run_json(&args);
    }

    fn args(&self, command: &str, index: &Path, extra: &[&str]) -> Vec<String> {
        let mut parts = command.split(' ');
        let mut args = vec![
            parts.next().expect("command group").to_string(),
            parts.next().expect("command leaf").to_string(),
            "--index".to_string(),
            index.to_string_lossy().into_owned(),
        ];
        for value in extra {
            args.push(value.to_string());
        }
        args
    }

    fn project(&self, command: &str, index: &Path, extra: &[&str]) -> Value {
        self.run_json(&self.args(command, index, extra))
    }

    fn rows(&self, command: &str, index: &Path, extra: &[&str], out: &str) -> Vec<Value> {
        let path = self.path(out);
        let mut args = self.args(command, index, extra).into_iter().collect::<Vec<_>>();
        args.push("--out".to_string());
        args.push(path.to_string_lossy().into_owned());
        self.run_json(&args);
        let text = fs::read_to_string(path).expect("projection rows");
        assert!(!text.contains(CANARY), "rows leaked a canary");
        text.lines().map(|line| serde_json::from_str(line).expect("row JSON")).collect()
    }
}

fn collection_fixture() -> Fixture {
    let fixture = Fixture::new("collection");
    fixture.write(
        "collection-a/proj-one/one.jsonl",
        &journal(
            "fx-one-a",
            EARLY,
            &[
                ("fx-one-old", "2026-05-02T00:00:00.000Z", IN_WINDOW_TS, 0.25),
                ("fx-one-out", "2026-05-03T00:00:00.000Z", OUT_WINDOW_TS, 0.75),
                ("fx-one-new", "2026-06-01T01:00:00.000Z", LEAF_TS, 1.0),
            ],
        ),
    );
    fixture.write(
        "collection-a/proj-one/one/worker.jsonl",
        &one_turn("fx-one-a-child", EARLY, IN_WINDOW_TS),
    );
    fixture.write(
        "collection-a/proj-one/missing/worker.jsonl",
        &one_turn("fx-orphan-a", EARLY, IN_WINDOW_TS),
    );
    fixture.write(
        "collection-b/proj-one/one.jsonl",
        &one_turn("fx-one-b", EARLY, IN_WINDOW_TS),
    );
    fixture.write(
        "collection-b/proj-one/one/worker.jsonl",
        &one_turn("fx-one-b-child", EARLY, IN_WINDOW_TS),
    );
    fixture.write(
        "collection-b/proj-two/two.jsonl",
        &one_turn("fx-two-b", "2026-06-01T02:00:00.000Z", IN_WINDOW_TS),
    );
    fixture.write(
        "canary-env/canary.jsonl",
        &one_turn("fx-canary", EARLY, IN_WINDOW_TS),
    );
    fixture
}

fn direct_fixture() -> Fixture {
    let fixture = Fixture::new("direct");
    fixture.write(
        "direct-project/alpha.jsonl",
        &one_turn("fx-alpha", EARLY, IN_WINDOW_TS),
    );
    fixture.write(
        "direct-project/alpha/worker.jsonl",
        &one_turn("fx-alpha-child", EARLY, IN_WINDOW_TS),
    );
    fixture.write(
        "direct-project/beta.jsonl",
        &one_turn("fx-beta", EARLY, IN_WINDOW_TS),
    );
    fixture.write(
        "direct-project/ghost/worker.jsonl",
        &one_turn("fx-ghost", EARLY, IN_WINDOW_TS),
    );
    fixture.write(
        "canary-env/canary.jsonl",
        &one_turn("fx-canary", EARLY, IN_WINDOW_TS),
    );
    fixture
}

fn failure(output: &Output, needle: &str) {
    assert!(!output.status.success(), "command unexpectedly succeeded");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(needle), "stderr missed {needle:?}: {stderr}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains(CANARY), "failed read leaked a canary");
}

#[test]
fn collection_layout_keeps_same_named_trees_separate_and_reports_orphans() {
    let fixture = collection_fixture();
    let index = fixture.path("collection.index");
    fixture.publish(&index, &["collection-a", "collection-b"]);

    let work = fixture.project("work project", &index, &["--json"]);
    assert_eq!(work["status"], "ok");
    assert_eq!(work["layout"]["mode"], "collection");
    assert_eq!(work["layout"]["evidence"], "index");
    assert_eq!(work["layout"]["roots"].as_array().map(Vec::len), Some(2));
    assert_eq!(work["layout"]["rejected"].as_array().map(Vec::len), Some(1));
    assert_eq!(work["layout"]["rejected"][0]["reason"], "orphan_child");
    assert_eq!(work["selection_counts"]["layout_orphan_children"].as_u64(), Some(1));
    assert_eq!(work["index_scope"]["index_files_in_scope"].as_u64(), Some(6));
    assert_eq!(work["snapshot"]["root_files"].as_u64(), Some(3));
    assert_eq!(work["snapshot"]["subagent_files"].as_u64(), Some(2));

    let analytics = fixture.project("analytics project", &index, &["--json"]);
    assert_eq!(analytics["status"], "ok");
    assert_eq!(analytics["layout"]["mode"], "collection");
    assert_eq!(analytics["selection"]["scanned"].as_u64(), Some(3));
    assert_eq!(analytics["files"].as_u64(), Some(5));
    assert_eq!(analytics["selection"]["layout_orphan_children"].as_u64(), Some(1));
    let projects: Vec<&str> = analytics["buckets"]
        .as_array()
        .expect("buckets")
        .iter()
        .map(|bucket| bucket["project"].as_str().expect("project label"))
        .collect();
    assert_eq!(projects, vec!["proj-one", "proj-two"]);

    let narrowed = fixture.project(
        "work project",
        &index,
        &["--omp-root", &fixture.path("collection-b").to_string_lossy()],
    );
    assert_eq!(narrowed["snapshot"]["root_files"].as_u64(), Some(2));
    assert_eq!(narrowed["snapshot"]["subagent_files"].as_u64(), Some(1));

    let limited = fixture.project("work project", &index, &["--limit", "2", "--json"]);
    assert_eq!(limited["limited"], true);
    assert_eq!(limited["journals_written"].as_u64(), Some(2));
}

#[test]
fn direct_layout_is_selected_explicitly_and_uses_the_root_as_project() {
    let fixture = direct_fixture();
    let index = fixture.path("direct.index");
    fixture.publish(&index, &["direct-project"]);

    failure(
        &fixture.run(&fixture.args("work project", &index, &[])),
        "layout_mixed",
    );
    let work = fixture.project("work project", &index, &["--layout", "direct"]);
    assert_eq!(work["status"], "ok");
    assert_eq!(work["layout"]["mode"], "direct");
    assert_eq!(work["layout"]["evidence"], "explicit");
    assert_eq!(work["layout"]["roots"][0]["root_journals"].as_u64(), Some(2));
    assert_eq!(work["layout"]["roots"][0]["child_journals"].as_u64(), Some(1));
    assert_eq!(work["layout"]["rejected"][0]["reason"], "orphan_child");
    assert_eq!(work["snapshot"]["root_files"].as_u64(), Some(2));
    assert_eq!(work["snapshot"]["subagent_files"].as_u64(), Some(1));

    let analytics = fixture.project("analytics project", &index, &["--layout", "direct", "--json"]);
    assert_eq!(analytics["status"], "ok");
    assert_eq!(analytics["files"].as_u64(), Some(3));
    let projects: Vec<&str> = analytics["buckets"]
        .as_array()
        .expect("buckets")
        .iter()
        .map(|bucket| bucket["project"].as_str().expect("project label"))
        .collect();
    assert_eq!(projects, vec!["direct-project"]);
    let rows = fixture.rows(
        "analytics project",
        &index,
        &["--layout", "direct"],
        "direct-rows.jsonl",
    );
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row["project_source"] == "direct-layout:<root>/<journal>.jsonl"));

    failure(
        &fixture.run(&fixture.args("work project", &index, &["--layout", "collection"])),
        "layout_unsupported",
    );
    failure(
        &fixture.run(&fixture.args("work project", &index, &["--layout", "tree"])),
        "--layout must be collection or direct",
    );
}

#[test]
fn analytics_period_uses_message_timestamp_while_work_uses_header_time() {
    let fixture = collection_fixture();
    let index = fixture.path("window.index");
    fixture.publish(&index, &["collection-a", "collection-b"]);
    let window = ["--start", START, "--end", END];

    let work = fixture.project("work project", &index, &window);
    assert_eq!(work["status"], "ok");
    assert_eq!(work["snapshot"]["root_journals_scanned"].as_u64(), Some(3));
    assert_eq!(work["snapshot"]["root_journals_outside_window"].as_u64(), Some(2));
    assert_eq!(work["snapshot"]["root_journals_selected"].as_u64(), Some(1));
    assert_eq!(work["snapshot"]["root_files"].as_u64(), Some(1));
    assert_eq!(work["snapshot"]["subagent_files"].as_u64(), Some(0));

    let analytics = fixture.project("analytics project", &index, &["--json", "--start", START, "--end", END]);
    assert_eq!(analytics["status"], "ok");
    assert_eq!(analytics["files"].as_u64(), Some(5));
    assert_eq!(analytics["window"]["bounds"], "half-open");
    assert_eq!(analytics["period_field"], "message.timestamp");
    assert_eq!(analytics["totals"]["turns"].as_u64(), Some(7));
    assert_eq!(analytics["period"]["all"]["turns"].as_u64(), Some(6));
    assert_eq!(analytics["period"]["leaf"]["turns"].as_u64(), Some(5));
    assert_eq!(analytics["period"]["abandoned"]["turns"].as_u64(), Some(1));
    assert_eq!(analytics["reconciliation"]["turns_match_p1"], true);
    assert_eq!(analytics["layout"]["rejected"][0]["reason"], "orphan_child");

    let rows = fixture.rows(
        "work project",
        &index,
        &["--json"],
        "window-work-rows.jsonl",
    );
    let root = rows
        .iter()
        .find(|row| row["session_id"] == "fx-one-a")
        .expect("root row");
    assert_eq!(root["kind"], "root");
    assert_eq!(root["leaf_entry_id"], "fx-one-new");
    assert_eq!(root["turns_all_branches"].as_u64(), Some(3));
    assert_eq!(root["turns_active_leaf"].as_u64(), Some(1));
    assert_eq!(root["abandoned_turns"].as_u64(), Some(2));
    assert_eq!(root["episodes_primary_count"].as_u64(), Some(1));
}
