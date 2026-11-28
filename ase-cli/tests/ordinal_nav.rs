//! Synthetic-fixture checks for hit → open → `show --ordinal` navigation.
//!
//! A hit is an unverified index coordinate; only a verified reopen emits a
//! generation-pinned window, clamped to the hit's session. Nothing here reads
//! a real session, index, profile or credential.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Cli {
    exe: PathBuf,
    cwd: PathBuf,
}

impl Cli {
    fn run(&self, values: &[String]) -> Output {
        Command::new(&self.exe)
            .args(values)
            .current_dir(&self.cwd)
            .output()
            .expect("run ase")
    }
}

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_string()).collect()
}

fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("JSON report")
}

fn ok(cli: &Cli, values: &[&str]) -> Value {
    let output = cli.run(&args(values));
    assert!(output.status.success(), "{}: {}", values.join(" "), combined(&output));
    json(&output)
}

fn string_flags(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("flag array")
        .iter()
        .map(|v| v.as_str().expect("string flag").to_string())
        .collect()
}

fn hit(cli: &Cli, command: &str, token: &str, index: &str) -> Value {
    let mut values = args(&[command, token, "--index", index, "--json"]);
    if command == "search" {
        values.push("--open-args".to_string());
    }
    let output = cli.run(&values);
    assert!(output.status.success(), "{}", combined(&output));
    let report = json(&output);
    let hits = report["hits"].as_array().expect("hit array");
    assert_eq!(
        hits.len(),
        1,
        "{command} {token}: {}",
        serde_json::to_string(&report).unwrap()
    );
    hits[0].clone()
}

fn open_hit(cli: &Cli, hit: &Value, extra: &[&str]) -> Output {
    let mut values = vec!["open".to_string()];
    values.extend(string_flags(&hit["open_args"]["flags"]));
    values.extend(extra.iter().map(|v| (*v).to_string()));
    cli.run(&values)
}

fn show_replay(cli: &Cli, navigation: &Value) -> Value {
    let mut values = vec!["show".to_string()];
    values.extend(string_flags(&navigation["flags"]));
    let output = cli.run(&values);
    assert!(
        output.status.success(),
        "{}: {}",
        values.join(" "),
        combined(&output)
    );
    json(&output)
}

fn ordinals(shown: &Value) -> Vec<u64> {
    shown["events"]
        .as_array()
        .expect("events")
        .iter()
        .map(|e| e["ordinal"].as_u64().unwrap())
        .collect()
}

fn assert_replay(cli: &Cli, navigation: &Value, hit: &Value, expected: &[u64]) -> Value {
    let shown = show_replay(cli, navigation);
    assert_eq!(
        &shown["command"],
        "show",
        "{}",
        serde_json::to_string(&shown).unwrap()
    );
    assert_eq!(ordinals(&shown), expected);
    assert_eq!(shown["count"].as_u64().unwrap(), expected.len() as u64);
    assert_eq!(shown["truncated"], false);
    let events = shown["events"].as_array().unwrap();
    assert!(events
        .iter()
        .any(|e| e["event"] == hit["event"]), "replayed window missed the hit");
    let file = navigation["window"]["file"].as_u64().unwrap();
    assert!(events.iter().all(|e| e["file"].as_u64().unwrap() == file));
    shown
}

/// The released field set stays present; ordinal fields are additions only.
fn assert_additive_schema(hit: &Value) {
    for field in ["event", "span", "selector", "freshness", "open_args"] {
        assert!(hit.get(field).is_some(), "missing released field {field}");
    }
    assert!(hit.get("file_ordinal").is_some());
    assert_eq!(hit["verification"], "unverified_index_coordinate");
}

#[test]
fn test_hit_to_open_to_ordinal_window_is_pinned_and_session_clamped() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = workspace.join(".tmp").join("ordinal-nav-acceptance");
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::create_dir_all(&root).unwrap();
    let cli = Cli {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_ase")),
        cwd: root.clone(),
    };

    let fixture = root.join("fixture");
    assert!(cli
        .run(&args(&["fixture-ordinal", "--out", fixture.to_str().unwrap()]))
        .status
        .success());
    let omp = fixture.join("omp");
    let codex = fixture.join("codex");
    let index_dir = root.join("index dir & token");
    fs::create_dir_all(&index_dir).unwrap();
    let index = index_dir.join("nav.ase.index");
    let index = index.to_str().unwrap();
    let build = &[
        "index",
        "--layer",
        "all",
        "--tool-layer",
        "contents",
        "--omp-root",
        omp.to_str().unwrap(),
        "--codex-root",
        codex.to_str().unwrap(),
        "--index",
        index,
        "--json",
    ];
    let report = ok(&cli, build);
    let generation = report["publication"]["generation"]
        .as_str()
        .unwrap()
        .to_string();

    // Hit past the default 50-event display cap, then verified navigation.
    let prose = hit(&cli, "search", "NAV_PROSE_TOKEN", index);
    assert_additive_schema(&prose);
    assert_eq!(prose["file_ordinal"], 55);
    let opened = open_hit(&cli, &prose, &["--show-args", "--json"]);
    assert!(opened.status.success(), "{}", combined(&opened));
    let v = json(&opened);
    assert_eq!(v["status"], "verified_against_index_snapshot");
    assert_eq!(v["file_ordinal"], 55);
    let nav = &v["show_args"];
    assert_eq!(nav["status"], "ready");
    assert_eq!(nav["target_kind"], "session");
    assert_eq!(nav["target"], "session:nav-main-session");
    assert_eq!(nav["window"]["ordinal"], serde_json::json!([52, 58]));
    assert_eq!(nav["session_shortcut"]["status"], "ready");
    let flags = string_flags(&nav["flags"]);
    assert_eq!(flags[0], "session:nav-main-session");
    assert!(flags.iter().any(|f| f == "--ordinal"));
    assert!(flags.iter().any(|f| f == "52:58"));
    assert!(flags.iter().any(|f| f == "--index"));
    assert!(flags.iter().any(|f| f == index));
    assert!(flags.iter().any(|f| f == "--generation"));
    assert!(flags.iter().any(|f| f == &generation));
    assert!(flags.iter().any(|f| f == "--limit"));
    assert!(flags.iter().any(|f| f == "--json"));
    assert!(nav["verification_scope"]
        .as_str()
        .unwrap()
        .contains("not verified by this open"));
    let shown = assert_replay(&cli, nav, &prose, &[52, 53, 54, 55, 56, 57, 58]);
    let sessions: Vec<u64> = shown["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["session"].as_u64().unwrap())
        .collect();
    assert!(sessions.iter().all(|s| *s == sessions[0]));
    // The released span target still resolves one event on the pinned address,
    // and an explicit ordinal filter applies to it without losing the address.
    let span_target = prose["span"].as_str().unwrap();
    let span_report = ok(&cli, &[
        "show", span_target, "--index", index, "--generation", &generation, "--json",
    ]);
    assert_eq!(span_report["count"], 1);
    assert_eq!(span_report["events"][0]["event"], prose["event"]);
    assert_eq!(span_report["events"][0]["ordinal"], prose["file_ordinal"]);
    let span_in = ok(&cli, &[
        "show", span_target, "--ordinal", "55:55", "--index", index, "--json",
    ]);
    assert_eq!(span_in["count"], 1);
    let span_out = ok(&cli, &[
        "show", span_target, "--ordinal", "1:2", "--index", index, "--json",
    ]);
    assert_eq!(span_out["count"], 0);

    // Both file edges clamp; neither replay relies on the first 50 events.
    let start = hit(&cli, "search", "NAV_EDGE_START", index);
    assert_eq!(start["file_ordinal"], 1);
    let start_open = json(&open_hit(&cli, &start, &["--show-args", "--json"]));
    let start_nav = &start_open["show_args"];
    assert_eq!(start_nav["window"]["ordinal"], serde_json::json!([0, 4]));
    assert_replay(&cli, start_nav, &start, &[0, 1, 2, 3, 4]);
    let end = hit(&cli, "search", "NAV_EDGE_END", index);
    assert_eq!(end["file_ordinal"], 66);
    let end_open = json(&open_hit(&cli, &end, &["--show-args", "--json"]));
    let end_nav = &end_open["show_args"];
    assert_eq!(end_nav["window"]["ordinal"], serde_json::json!([63, 66]));
    assert_replay(&cli, end_nav, &end, &[63, 64, 65, 66]);

    // Tool hits get the same ordinal window and the same non-overclaim note.
    let tool = hit(&cli, "search-tool", "NAV_CMD_TOKEN", index);
    assert_additive_schema(&tool);
    assert_eq!(tool["file_ordinal"], 62);
    let tool_open = json(&open_hit(&cli, &tool, &["--show-args", "--json"]));
    assert_eq!(tool_open["status"], "verified_against_index_snapshot");
    assert_eq!(tool_open["file_ordinal"], 62);
    let tool_nav = &tool_open["show_args"];
    assert_eq!(tool_nav["window"]["ordinal"], serde_json::json!([59, 65]));
    assert_replay(&cli, tool_nav, &tool, &[59, 60, 61, 62, 63, 64, 65]);
    assert!(!String::from_utf8_lossy(&open_hit(&cli, &tool, &["--text"]).stdout)
        .contains("NAV_CMD_TOKEN"));

    // Provider-written ordinals differ from the recorded 0-based file ordinal.
    let codex_tool = hit(&cli, "search-tool", "NAV_CODEX_CMD", index);
    assert_eq!(codex_tool["file_ordinal"], 2);
    let raw_codex = fs::read_to_string(codex.join("nav-codex.jsonl")).unwrap();
    assert!(raw_codex.contains("\"ordinal\":902"));
    let codex_open = json(&open_hit(&cli, &codex_tool, &["--show-args", "--json"]));
    let codex_nav = &codex_open["show_args"];
    assert_eq!(codex_nav["target"], "session:nav-codex-session");
    assert_replay(&cli, codex_nav, &codex_tool, &[0, 1, 2, 3]);
    let codex_prose = hit(&cli, "search", "NAV_CODEX_PROSE", index);
    assert_eq!(codex_prose["file_ordinal"], 1);

    // A duplicate declared id refuses the session shortcut but still provides
    // a file-target window that stays inside the reopened session.
    let dup = hit(&cli, "search", "NAV_DUP_A_TOKEN", index);
    let dup_open = json(&open_hit(&cli, &dup, &["--show-args", "--json"]));
    let dup_nav = &dup_open["show_args"];
    assert_eq!(dup_nav["status"], "ready");
    assert_eq!(dup_nav["target_kind"], "file");
    assert_eq!(dup_nav["session_shortcut"]["status"], "refused");
    assert_eq!(
        dup_nav["session_shortcut"]["reason"],
        "duplicate_session_id"
    );
    assert!(dup_nav["target"].as_str().unwrap().starts_with("file:"));
    let dup_shown = assert_replay(&cli, dup_nav, &dup, &[0, 1]);
    let dup_sessions: Vec<u64> = dup_shown["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["session"].as_u64().unwrap())
        .collect();
    assert!(dup_sessions.iter().all(|s| *s == dup_sessions[0]));

    // A path-derived id is not a session locator; the file target remains.
    let derived = hit(&cli, "search", "NAV_DERIVED_TOKEN", index);
    let derived_open = json(&open_hit(&cli, &derived, &["--show-args", "--json"]));
    let derived_nav = &derived_open["show_args"];
    assert_eq!(derived_nav["target_kind"], "file");
    assert_eq!(
        derived_nav["session_shortcut"]["reason"],
        "session_id_not_declared"
    );
    assert_replay(&cli, derived_nav, &derived, &[0]);

    // Editing the header leaves the hit verified but revokes the shortcut.
    let main = omp.join("nav-main.jsonl");
    let original = fs::read_to_string(&main).unwrap();
    fs::write(
        &main,
        original.replacen("nav-main-session", "nav-main-sessioN", 1),
    )
    .unwrap();
    let edited = json(&open_hit(&cli, &prose, &["--show-args", "--json"]));
    assert_eq!(edited["status"], "verified_against_index_snapshot");
    assert_eq!(
        edited["show_args"]["session_shortcut"]["reason"],
        "header_edited"
    );
    assert_eq!(edited["show_args"]["target_kind"], "file");
    assert_replay(&cli, &edited["show_args"], &prose, &[52, 53, 54, 55, 56, 57, 58]);

    // Editing the reopened line makes the hit unverified and emits no command.
    fs::write(
        &main,
        original.replacen("NAV_PROSE_TOKEN", "NAV_PROSE_EDITED", 1),
    )
    .unwrap();
    let unverified_output = open_hit(&cli, &prose, &["--show-args", "--json"]);
    assert!(unverified_output.status.success());
    let unverified = json(&unverified_output);
    assert_eq!(unverified["status"], "unverified");
    assert_eq!(unverified["show_args"]["status"], "refused");
    assert_eq!(unverified["show_args"]["reason"], "evidence_unverified");
    assert!(unverified["show_args"].get("flags").is_none());
    assert!(unverified["show_args"].get("target").is_none());
    assert!(unverified["show_args"].get("window").is_none());

    // A stale generation pin is refused before any raw read.
    let republished = ok(&cli, build);
    let new_generation = republished["publication"]["generation"].as_str().unwrap();
    assert_ne!(new_generation, generation);
    let stale = open_hit(&cli, &prose, &["--json"]);
    assert_eq!(stale.status.code(), Some(4));
    assert_eq!(json(&stale)["status"], "generation_mismatch");
    let stale_show = cli.run(&args(&[
        "show",
        "session:nav-main-session",
        "--index",
        index,
        "--generation",
        &generation,
        "--json",
    ]));
    assert_eq!(stale_show.status.code(), Some(4));
    assert_eq!(json(&stale_show)["status"], "generation_mismatch");

    // Help names the explicit target and flag used by the replayed argv.
    let show_help = String::from_utf8_lossy(
        &cli.run(&args(&["show", "--help"])).stdout,
    )
    .into_owned();
    assert!(show_help.contains("file:N"));
    assert!(show_help.contains("--ordinal A:B"));
    let open_help = String::from_utf8_lossy(
        &cli.run(&args(&["open", "--help"])).stdout,
    )
    .into_owned();
    assert!(open_help.contains("--show-args"));
}
