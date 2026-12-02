//! Opt-in partial indexed project batches use only synthetic fixture journals.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const OUTSIDE_CANARY: &str = "CANARY-OUTSIDE-SCOPE";
const LATE_CANARY: &str = "CANARY-POST-INDEX";

struct Fixture {
    root: PathBuf,
    source: PathBuf,
    outside: PathBuf,
    index: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Fixture {
        let base = option_env!("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target"));
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = base
            .join("ase-project-batch")
            .join(format!("{label}-{}-{nonce}", std::process::id()));
        let source = root.join("synthetic source tree");
        let outside = root.join("separate outside root");
        fs::create_dir_all(&source).expect("fixture source root");
        fs::create_dir_all(&outside).expect("fixture outside root");
        fs::create_dir_all(root.join("cwd")).expect("fixture cwd");
        fs::create_dir_all(root.join("home")).expect("fixture home");
        Fixture {
            index: root.join("published index.ase"),
            root,
            source,
            outside,
        }
    }

    fn write(&self, path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture parent dir");
        fs::write(path, text).expect("fixture write");
    }

    fn standard_journals(&self) {
        self.write_journal(&self.source.join("alpha.jsonl"), "batch-alpha", 1, 1.25, 10.0, 5.0, 1_000);
        self.write_journal(&self.source.join("beta.jsonl"), "batch-beta", 20, 2.25, 20.0, 5.0, 50_000);
        self.write_journal(&self.source.join("gamma.jsonl"), "batch-gamma", 1, 3.25, 30.0, 5.0, 1_050);
        self.write_journal(
            &self.outside.join("outside.jsonl"),
            "batch-outside",
            1,
            99.0,
            99.0,
            5.0,
            99_000,
        );
        let outside = self.outside.join("outside.jsonl");
        let text = fs::read_to_string(&outside).expect("outside journal");
        fs::write(outside, text.replace("synthetic fixture entry", OUTSIDE_CANARY))
            .expect("outside canary");
    }

    fn write_journal(
        &self,
        path: &Path,
        session_id: &str,
        turns: usize,
        cost: f64,
        duration: f64,
        ttft: f64,
        clock_start: i64,
    ) {
        let mut text = String::new();
        text.push_str(&format!(
            "{}\n",
            json!({
                "type": "session",
                "version": 3,
                "id": session_id,
                "timestamp": "2026-12-01T00:00:00.000Z",
                "cwd": "C:/SYNTHETIC/project-batch",
                "title": "synthetic project-batch fixture"
            })
        ));
        let user_id = format!("{session_id}-user");
        text.push_str(&format!(
            "{}\n",
            json!({
                "type": "message",
                "id": user_id,
                "timestamp": "2026-12-01T00:00:00.000Z",
                "message": {"role": "user", "content": [{"type": "text", "text": "synthetic fixture entry"}]}
            })
        ));
        let mut parent = format!("{session_id}-user");
        for index in 0..turns {
            let id = format!("{session_id}-turn-{index:03}");
            let start = clock_start + index as i64 * 25;
            text.push_str(&format!(
                "{}\n",
                json!({
                    "type": "message",
                    "id": id,
                    "parentId": parent,
                    "timestamp": "2026-12-01T00:00:01.000Z",
                    "message": {
                        "role": "assistant",
                        "timestamp": start,
                        "completedAt": start + 100,
                        "duration": duration,
                        "ttft": ttft,
                        "model": "synthetic-model",
                        "stopReason": "stop",
                        "usage": {"cost": {"total": cost}, "totalTokens": 2}
                    }
                })
            ));
            parent = id;
        }
        self.write(path, &text);
    }

    fn publish(&self) -> (Value, String) {
        let args = vec![
            "index".to_string(),
            "--layer".to_string(),
            "all".to_string(),
            "--index".to_string(),
            self.index.to_string_lossy().into_owned(),
            "--omp-root".to_string(),
            self.source.to_string_lossy().into_owned(),
            "--omp-root".to_string(),
            self.outside.to_string_lossy().into_owned(),
            "--json".to_string(),
        ];
        let output = self.run(&args);
        assert!(
            output.status.success(),
            "index publish failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value = serde_json::from_slice::<Value>(&output.stdout).expect("index JSON");
        let generation = value["publication"]["generation"]
            .as_str()
            .expect("generation")
            .to_string();
        (value, generation)
    }

    fn project_args(&self, command: &str, extra: &[String]) -> Vec<String> {
        let mut parts = command.split(' ');
        let mut args = vec![
            parts.next().expect("group").to_string(),
            parts.next().expect("command").to_string(),
            "--index".to_string(),
            self.index.to_string_lossy().into_owned(),
            "--omp-root".to_string(),
            self.source.to_string_lossy().into_owned(),
            "--layout".to_string(),
            "direct".to_string(),
        ];
        args.extend(extra.iter().cloned());
        args
    }

    fn reopen_args(&self, command: &str, batch_report: &Path) -> Vec<String> {
        let mut parts = command.split(' ');
        vec![
            parts.next().expect("group").to_string(),
            parts.next().expect("command").to_string(),
            batch_report.to_string_lossy().into_owned(),
        ]
    }

    fn command(&self, args: &[String]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .current_dir(self.root.join("cwd"))
            .env("HOME", self.root.join("home"))
            .env("USERPROFILE", self.root.join("home"))
            .env("APPDATA", self.root.join("home"))
            .env("LOCALAPPDATA", self.root.join("home"))
            .env("XDG_CONFIG_HOME", self.root.join("home"))
            .env("ASE_OMP_ROOT", self.outside.join("environment-canary"))
            .env("ASE_CODEX_ROOT", self.outside.join("environment-canary"))
            .env_remove("OPENAI_API_KEY")
            .env_remove("GEMINI_API_KEY")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[String]) -> Output {
        self.command(args).output().expect("ase subprocess")
    }
}

fn batch_args(generation: &str, report: &Path, json_output: bool) -> Vec<String> {
    let mut args = vec![
        "--generation".to_string(),
        generation.to_string(),
        "--skip-stale-files".to_string(),
        "--batch-report".to_string(),
        report.to_string_lossy().into_owned(),
    ];
    if json_output {
        args.push("--json".to_string());
    }
    args
}

fn limited_batch_args(generation: &str, report: &Path) -> Vec<String> {
    let mut args = batch_args(generation, report, true);
    args.extend(["--limit".to_string(), "10".to_string()]);
    args
}

fn output_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("command JSON output")
}

fn change_last_cost(path: &Path, old: &str, new: &str) {
    assert_eq!(old.len(), new.len(), "fixture edits preserve file length");
    let mut text = fs::read_to_string(path).expect("fixture journal");
    let needle = format!("\"total\":{old}");
    let replacement = format!("\"total\":{new}");
    let offset = text.rfind(&needle).expect("last indexed cost");
    text.replace_range(offset..offset + needle.len(), &replacement);
    fs::write(path, text).expect("modify fixture snapshot");
}

fn append_blank_line(path: &Path) {
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(path)
        .expect("open fixture for append");
    file.write_all(b"\n").expect("append fixture newline");
}

#[test]
fn project_batches_keep_complete_and_partial_reports_atomic_and_reopenable() {
    let fixture = Fixture::new("atomic");
    fixture.standard_journals();
    let (_, generation) = fixture.publish();

    let late = fixture.source.join("late-after-index.jsonl");
    fixture.write(&late, &format!("{LATE_CANARY}\n"));
    let complete_work = fixture.root.join("work-complete.batch.json");
    let complete_analytics = fixture.root.join("analytics-complete.batch.json");
    for (command, report) in [
        ("work project", &complete_work),
        ("analytics project", &complete_analytics),
    ] {
        let args = fixture.project_args(command, &limited_batch_args(&generation, report));
        let output = fixture.run(&args);
        assert_eq!(output.status.code(), Some(0), "{command}: {}", String::from_utf8_lossy(&output.stderr));
        let value = output_json(&output);
        assert_eq!(value["status"], "ok");
        assert_eq!(value["batch"]["status"], "complete");
        assert_eq!(value["batch"]["coverage"]["eligible_files"], 3);
        assert_eq!(value["batch"]["coverage"]["accepted_files"], 3);
        assert_eq!(value["batch"]["coverage"]["skipped_files"], 0);
        assert_eq!(value["index_scope"]["index_files_in_scope"], 3);
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(!text.contains(OUTSIDE_CANARY));
        assert!(!text.contains(LATE_CANARY));
        assert!(report.exists());
    }
    for (command, report) in [
        ("work reopen", &complete_work),
        ("analytics reopen", &complete_analytics),
    ] {
        let output = fixture.run(&fixture.reopen_args(command, report));
        assert_eq!(output.status.code(), Some(0), "{command}: {}", String::from_utf8_lossy(&output.stderr));
        let value = output_json(&output);
        assert_eq!(value["status"], "verified");
        assert_eq!(value["source_status"], "complete");
        assert_eq!(value["reopen_status"], "verified");
        assert_eq!(value["coverage"]["eligible_files"], 3);
    }

    let mut changed_scope = fixture.reopen_args("work reopen", &complete_work);
    changed_scope.extend([
        "--omp-root".to_string(),
        fixture.outside.to_string_lossy().into_owned(),
    ]);
    let scope_output = fixture.run(&changed_scope);
    assert_eq!(scope_output.status.code(), Some(2));
    assert!(scope_output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&scope_output.stderr).contains("scope differs"));

    let beta = fixture.source.join("beta.jsonl");
    change_last_cost(&beta, "2.25", "9.25");
    for command in ["work project", "analytics project"] {
        let args = fixture.project_args(command, &[]);
        let output = fixture.run(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("snapshot mismatch"));
    }

    let work_batch = fixture.root.join("work-partial.batch.json");
    let work_args = fixture.project_args(
        "work project",
        &batch_args(&generation, &work_batch, true),
    );
    let work_output = fixture.run(&work_args);
    assert_eq!(work_output.status.code(), Some(3));
    let work = output_json(&work_output);
    assert_eq!(work["status"], "partial");
    assert_eq!(work["batch"]["coverage"]["eligible_files"], 3);
    assert_eq!(work["batch"]["coverage"]["accepted_files"], 2);
    assert_eq!(work["batch"]["coverage"]["skipped_files"], 1);
    assert_eq!(work["snapshot"]["files"], 2);
    assert_eq!(work["journals_written"], 2);
    assert_eq!(work["counts"]["turns_all_branches"], 2);

    assert_eq!(work["counts"]["episodes_primary_count"], 2);
    assert_eq!(
        work["batch"]["files"]
            .as_array()
            .expect("batch files")
            .iter()
            .filter(|file| file["status"] == "skipped")
            .count(),
        1
    );
    let skipped = work["batch"]["files"]
        .as_array()
        .expect("batch files")
        .iter()
        .find(|file| file["status"] == "skipped")
        .expect("one stale indexed file");
    assert_eq!(skipped["reason"], "indexed_event_digest_mismatch");
    assert!(skipped["event_index"].as_u64().is_some());
    let work_text = String::from_utf8_lossy(&work_output.stdout);
    assert!(!work_text.contains(OUTSIDE_CANARY));
    assert!(!work_text.contains(LATE_CANARY));
    let work_rows = work["journals"].as_array().expect("work rows");
    assert_eq!(work_rows.len(), 2);
    assert!(work_rows.iter().all(|row| row["session_id"] != "batch-beta"));
    let saved_work: Value = serde_json::from_slice(&fs::read(&work_batch).expect("work batch"))
        .expect("work batch JSON");
    assert!(saved_work["digest"].as_str().is_some());
    let saved_skips = saved_work["files"]
        .as_array()
        .expect("saved file outcomes")
        .iter()
        .filter(|file| file["status"] == "skipped")
        .count();
    assert_eq!(saved_skips, 1);

    let work_reopened = fixture.run(&fixture.reopen_args("work reopen", &work_batch));
    assert_eq!(work_reopened.status.code(), Some(3));
    let work_reopen = output_json(&work_reopened);
    assert_eq!(work_reopen["status"], "partial");
    assert_eq!(work_reopen["source_status"], "partial");
    assert_eq!(work_reopen["reopen_status"], "verified");
    assert_eq!(work_reopen["files_checked"], 2);
    assert_eq!(work_reopen["files_verified"], 2);
    assert_eq!(work_reopen["coverage"], work["batch"]["coverage"]);
    assert_eq!(work_reopen["files"], saved_work["files"]);

    let analytics_batch = fixture.root.join("analytics-partial.batch.json");
    let analytics_args = fixture.project_args(
        "analytics project",
        &batch_args(&generation, &analytics_batch, true),
    );
    let analytics_output = fixture.run(&analytics_args);
    assert_eq!(analytics_output.status.code(), Some(3));
    let analytics = output_json(&analytics_output);
    assert_eq!(analytics["status"], "partial");
    assert_eq!(analytics["batch"]["coverage"]["eligible_files"], 3);
    assert_eq!(analytics["batch"]["coverage"]["accepted_files"], 2);
    assert_eq!(analytics["batch"]["coverage"]["skipped_files"], 1);
    assert_eq!(analytics["files"], 2);
    assert_eq!(analytics["totals"]["turns"], 2);
    assert_eq!(analytics["totals"]["cost_usd"], 4.5);
    assert_eq!(analytics["totals"]["duration_ms"], 40.0);
    assert_eq!(analytics["totals"]["clock_union_ms"], 150);
    assert_eq!(analytics["reconciliation"]["turns_match_p1"], true);
    let analytics_text = String::from_utf8_lossy(&analytics_output.stdout);
    assert!(!analytics_text.contains(OUTSIDE_CANARY));
    assert!(!analytics_text.contains(LATE_CANARY));

    let analytics_reopened = fixture.run(&fixture.reopen_args("analytics reopen", &analytics_batch));
    assert_eq!(analytics_reopened.status.code(), Some(3));
    let analytics_reopen = output_json(&analytics_reopened);
    assert_eq!(analytics_reopen["status"], "partial");
    assert_eq!(analytics_reopen["source_status"], "partial");
    assert_eq!(analytics_reopen["reopen_status"], "verified");
    assert_eq!(analytics_reopen["files_checked"], 2);
    assert_eq!(analytics_reopen["files_verified"], 2);
    assert_eq!(analytics_reopen["coverage"], analytics["batch"]["coverage"]);

    let summary_batch = fixture.root.join("analytics-summary-partial.batch.json");
    let mut summary_args = batch_args(&generation, &summary_batch, true);
    summary_args.extend([
        "--summary".to_string(),
        "--summary-limit".to_string(),
        "1".to_string(),
    ]);
    let summary_output = fixture.run(&fixture.project_args("analytics project", &summary_args));
    assert_eq!(summary_output.status.code(), Some(3));
    let summary = output_json(&summary_output);
    assert_eq!(summary["status"], "partial");
    assert_eq!(summary["schema"], "project-analytics-summary-v1");
    assert_eq!(summary["batch"]["coverage"]["eligible_files"], 3);
    assert_eq!(summary["batch"]["coverage"]["accepted_files"], 2);
    assert_eq!(summary["batch"]["coverage"]["skipped_files"], 1);
    assert!(!String::from_utf8_lossy(&summary_output.stdout).contains(OUTSIDE_CANARY));
    let summary_reopened = fixture.run(&fixture.reopen_args("analytics reopen", &summary_batch));
    assert_eq!(summary_reopened.status.code(), Some(3));
    let summary_reopen = output_json(&summary_reopened);
    assert_eq!(summary_reopen["status"], "partial");
    assert_eq!(summary_reopen["reopen_status"], "verified");
    assert_eq!(summary_reopen["files_checked"], 2);

    let corrupted = fixture.root.join("corrupted-work-batch.json");
    let mut altered = saved_work.clone();
    altered["coverage"]["accepted_files"] = json!(99);
    fs::write(&corrupted, serde_json::to_vec(&altered).expect("corrupt batch JSON"))
        .expect("write corrupt batch");
    let corrupt_output = fixture.run(&fixture.reopen_args("work reopen", &corrupted));
    assert_eq!(corrupt_output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&corrupt_output.stderr).contains("digest mismatch"));

    let untyped = fixture.root.join("untyped-skip-batch.json");
    let mut altered = saved_work.clone();
    let skipped = altered["files"]
        .as_array_mut()
        .expect("batch files")
        .iter_mut()
        .find(|file| file["status"] == "skipped")
        .expect("skipped file");
    skipped["reason"] = json!("indexed_unrecognized_mismatch");
    let object = altered.as_object_mut().expect("batch object");
    object.remove("digest").expect("existing batch digest");
    let digest = ase_work::sha256_hex(
        &serde_json::to_vec(&altered).expect("canonical untyped batch"),
    );
    altered["digest"] = json!(digest);
    fs::write(
        &untyped,
        serde_json::to_vec(&altered).expect("serialize untyped batch"),
    )
    .expect("write untyped batch");
    let untyped_output = fixture.run(&fixture.reopen_args("work reopen", &untyped));
    assert_eq!(untyped_output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&untyped_output.stderr).contains("invalid file outcome"));

    change_last_cost(&fixture.source.join("alpha.jsonl"), "1.25", "9.25");
    for (command, report) in [
        ("work reopen", &work_batch),
        ("analytics reopen", &analytics_batch),
    ] {
        let output = fixture.run(&fixture.reopen_args(command, report));
        assert_eq!(output.status.code(), Some(3));
        let value = output_json(&output);
        assert_eq!(value["status"], "partial");
        assert_eq!(value["source_status"], "partial");
        assert_eq!(value["reopen_status"], "stale");
        assert_eq!(value["files_stale"], 1);
        assert_eq!(value["coverage"]["accepted_files"], 2);
        assert_eq!(value["coverage"]["skipped_files"], 1);
        assert_eq!(
            value["files"]
                .as_array()
                .expect("saved files")
                .iter()
                .filter(|file| file["status"] == "skipped")
                .count(),
            1
        );
    }
}

#[test]
fn precision_batch_reports_reopen_and_reject_tampering() {
    let fixture = Fixture::new("precision");
    for (name, session, turns, cost, duration, ttft, clock_start) in [
        ("alpha.jsonl", "precision-alpha", 1, 1.0, 1234.567, 123.456, 1_000),
        ("beta.jsonl", "precision-beta", 1, 0.5777777777770001, 2345.678, 234.567, 5_000),
        ("gamma.jsonl", "precision-gamma", 0, 0.0, 0.0, 0.0, 9_000),
    ] {
        fixture.write_journal(
            &fixture.source.join(name),
            session,
            turns,
            cost,
            duration,
            ttft,
            clock_start,
        );
    }
    let (_, generation) = fixture.publish();
    let complete_work = fixture.root.join("complete-work.batch.json");
    let complete_analytics = fixture.root.join("complete-analytics.batch.json");
    for (project, reopen, report) in [
        ("work project", "work reopen", &complete_work),
        ("analytics project", "analytics reopen", &complete_analytics),
    ] {
        let output = fixture.run(&fixture.project_args(
            project,
            &batch_args(&generation, report, true),
        ));
        assert_eq!(output.status.code(), Some(0), "{project}");
        let projected = output_json(&output);
        assert_eq!(projected["status"], "ok");
        if project == "analytics project" {
            assert_eq!(projected["totals"]["cost_usd"].as_f64(), Some(1.5777777777770001));
            for field in ["duration_ms", "ttft_ms"] {
                assert!(projected["totals"][field].as_f64().unwrap() > 0.0);
            }
        }
        let reopened = fixture.run(&fixture.reopen_args(reopen, report));
        assert_eq!(reopened.status.code(), Some(0), "{reopen}: {}", String::from_utf8_lossy(&reopened.stderr));
        assert_eq!(output_json(&reopened)["reopen_status"], "verified");
    }

    let mut altered: Value =
        serde_json::from_slice(&fs::read(&complete_analytics).expect("analytics batch"))
            .expect("analytics batch JSON");
    let cost = altered["report"]["totals"]["cost_usd"]
        .as_f64()
        .expect("analytics total cost");
    altered["report"]["totals"]["cost_usd"] = json!(cost + 1.0);
    let tampered = fixture.root.join("tampered-analytics.batch.json");
    fs::write(&tampered, serde_json::to_vec(&altered).expect("tampered batch JSON"))
        .expect("write tampered batch");
    let tampered_output = fixture.run(&fixture.reopen_args("analytics reopen", &tampered));
    assert_eq!(tampered_output.status.code(), Some(2));
    assert!(tampered_output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&tampered_output.stderr).contains("digest mismatch"));

    append_blank_line(&fixture.source.join("gamma.jsonl"));
    let partial_work = fixture.root.join("partial-work.batch.json");
    let partial_analytics = fixture.root.join("partial-analytics.batch.json");
    for (project, reopen, report) in [
        ("work project", "work reopen", &partial_work),
        ("analytics project", "analytics reopen", &partial_analytics),
    ] {
        let output = fixture.run(&fixture.project_args(
            project,
            &batch_args(&generation, report, true),
        ));
        assert_eq!(output.status.code(), Some(3), "{project}");
        assert_eq!(output_json(&output)["status"], "partial");
        let reopened = fixture.run(&fixture.reopen_args(reopen, report));
        assert_eq!(reopened.status.code(), Some(3), "{reopen}");
        let verified = output_json(&reopened);
        assert_eq!(verified["status"], "partial");
        assert_eq!(verified["source_status"], "partial");
        assert_eq!(verified["reopen_status"], "verified");
        assert_eq!(verified["coverage"]["accepted_files"], 2);
        assert_eq!(verified["coverage"]["skipped_files"], 1);
    }
}

#[test]
fn all_skipped_batches_stay_partial_with_zero_accepted_and_reopen_without_reimport() {
    let fixture = Fixture::new("zero-accepted");
    fixture.standard_journals();
    let (_, generation) = fixture.publish();
    for name in ["alpha.jsonl", "beta.jsonl", "gamma.jsonl"] {
        append_blank_line(&fixture.source.join(name));
    }

    let work_batch = fixture.root.join("all-skipped-work.json");
    let analytics_batch = fixture.root.join("all-skipped-analytics.json");
    for (command, report) in [
        ("work project", &work_batch),
        ("analytics project", &analytics_batch),
    ] {
        let output = fixture.run(&fixture.project_args(
            command,
            &batch_args(&generation, report, true),
        ));
        assert_eq!(output.status.code(), Some(3));
        let value = output_json(&output);
        assert_eq!(value["status"], "partial");
        assert_eq!(value["batch"]["status"], "partial");
        assert_eq!(value["batch"]["coverage"]["eligible_files"], 3);
        assert_eq!(value["batch"]["coverage"]["accepted_files"], 0);
        assert_eq!(value["batch"]["coverage"]["skipped_files"], 3);
        if command == "work project" {
            assert_eq!(value["snapshot"]["files"], 0);
            assert_eq!(value["journals"].as_array().map(Vec::len), Some(0));
        } else {
            assert_eq!(value["files"], 0);
            assert_eq!(value["totals"]["turns"], 0);
            assert_eq!(value["totals"]["cost_usd"], 0.0);
        }
    }

    for (command, report) in [
        ("work reopen", &work_batch),
        ("analytics reopen", &analytics_batch),
    ] {
        let output = fixture.run(&fixture.reopen_args(command, report));
        assert_eq!(output.status.code(), Some(3));
        let value = output_json(&output);
        assert_eq!(value["status"], "partial");
        assert_eq!(value["source_status"], "partial");
        assert_eq!(value["reopen_status"], "verified");
        assert_eq!(value["files_checked"], 0);
        assert_eq!(value["coverage"]["eligible_files"], 3);
        assert_eq!(value["coverage"]["accepted_files"], 0);
        assert_eq!(value["coverage"]["skipped_files"], 3);
        assert_eq!(
            value["files"]
                .as_array()
                .expect("saved file outcomes")
                .iter()
                .filter(|file| file["status"] == "skipped")
                .count(),
            3
        );
    }
}

#[test]
fn parser_layout_io_and_corrupt_index_errors_are_not_skipped() {
    let parser = Fixture::new("parser-error");
    let mut malformed = format!(
        "{}\n",
        json!({
            "type": "session",
            "version": 3,
            "id": "parser-root",
            "timestamp": "2026-12-01T00:00:00.000Z"
        })
    );
    malformed.push_str("not-json-synthetic\n");
    parser.write(&parser.source.join("parser.jsonl"), &malformed);
    let (_, parser_generation) = parser.publish();
    for command in ["work project", "analytics project"] {
        let report = parser.root.join(format!("{command}-parser.json"));
        let output = parser.run(&parser.project_args(
            command,
            &batch_args(&parser_generation, &report, true),
        ));
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("projection parser rejected"));
        assert!(!report.exists());
    }

    let layout = Fixture::new("layout-error");
    layout.standard_journals();
    let (_, layout_generation) = layout.publish();
    for command in ["work project", "analytics project"] {
        let report = layout.root.join(format!("{command}-layout.json"));
        let mut args = layout.project_args(
            command,
            &batch_args(&layout_generation, &report, true),
        );
        let layout_flag = args.iter().position(|arg| arg == "--layout").expect("layout flag");
        args[layout_flag + 1] = "invalid-layout".to_string();
        let output = layout.run(&args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--layout must be collection or direct"));
        assert!(!report.exists());
    }

    let missing = Fixture::new("io-error");
    missing.standard_journals();
    let (_, missing_generation) = missing.publish();
    fs::remove_file(missing.source.join("beta.jsonl")).expect("remove indexed fixture");
    for command in ["work project", "analytics project"] {
        let report = missing.root.join(format!("{command}-io.json"));
        let output = missing.run(&missing.project_args(
            command,
            &batch_args(&missing_generation, &report, true),
        ));
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("indexed source"));
        assert!(!report.exists());
    }

    let corrupt = Fixture::new("corrupt-index");
    corrupt.write_journal(
        &corrupt.source.join("address-only.jsonl"),
        "address-only-root",
        1,
        1.0,
        10.0,
        5.0,
        1_000,
    );
    let address_args = vec![
        "index".to_string(),
        "--layer".to_string(),
        "address".to_string(),
        "--index".to_string(),
        corrupt.index.to_string_lossy().into_owned(),
        "--omp-root".to_string(),
        corrupt.source.to_string_lossy().into_owned(),
        "--json".to_string(),
    ];
    let built = corrupt.run(&address_args);
    assert!(built.status.success(), "address build: {}", String::from_utf8_lossy(&built.stderr));
    for command in ["work project", "analytics project"] {
        let report = corrupt.root.join(format!("{command}-address-batch.json"));
        let extra = vec![
            "--skip-stale-files".to_string(),
            "--batch-report".to_string(),
            report.to_string_lossy().into_owned(),
        ];
        let output = corrupt.run(&corrupt.project_args(command, &extra));
        assert_eq!(output.status.code(), Some(0));
        let value = output_json(&output);
        assert_eq!(value["source_scope"]["source"], "address");
        let reopened = corrupt.run(&corrupt.reopen_args(
            if command == "work project" {
                "work reopen"
            } else {
                "analytics reopen"
            },
            &report,
        ));
        assert_eq!(reopened.status.code(), Some(0));
        assert_eq!(output_json(&reopened)["reopen_status"], "verified");
    }
    fs::write(&corrupt.index, b"corrupt-address-index").expect("corrupt address index");
    for command in ["work project", "analytics project"] {
        let report = corrupt.root.join(format!("{command}-index.json"));
        let mut extra = vec![
            "--skip-stale-files".to_string(),
            "--batch-report".to_string(),
            report.to_string_lossy().into_owned(),
        ];
        extra.push("--json".to_string());
        let output = corrupt.run(&corrupt.project_args(command, &extra));
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!report.exists());
    }
}

#[test]
fn stale_generation_and_republished_index_stop_before_raw_reads() {
    let fixture = Fixture::new("generation-mismatch");
    fixture.standard_journals();
    let (_, old_generation) = fixture.publish();
    let work_batch = fixture.root.join("pinned-work.batch.json");
    let analytics_batch = fixture.root.join("pinned-analytics.batch.json");
    for (command, report) in [
        ("work project", &work_batch),
        ("analytics project", &analytics_batch),
    ] {
        let output = fixture.run(&fixture.project_args(
            command,
            &batch_args(&old_generation, report, true),
        ));
        assert_eq!(output.status.code(), Some(0));
    }

    let (_, current_generation) = fixture.publish();
    assert_ne!(old_generation, current_generation);
    fs::remove_file(fixture.source.join("alpha.jsonl")).expect("remove raw canary file");

    for command in ["work project", "analytics project"] {
        let report = fixture.root.join(format!("{command}-mismatch.json"));
        let output = fixture.run(&fixture.project_args(
            command,
            &batch_args(&old_generation, &report, true),
        ));
        assert_eq!(output.status.code(), Some(4));
        let value = output_json(&output);
        assert_eq!(value["status"], "generation_mismatch");
        assert_eq!(value["requested_generation"], old_generation);
        assert_eq!(value["active_generation"], current_generation);
        assert!(!String::from_utf8_lossy(&output.stdout).contains(OUTSIDE_CANARY));
        assert!(!report.exists());
    }

    for (command, report) in [
        ("work reopen", &work_batch),
        ("analytics reopen", &analytics_batch),
    ] {
        let output = fixture.run(&fixture.reopen_args(command, report));
        assert_eq!(output.status.code(), Some(4));
        let value = output_json(&output);
        assert_eq!(value["status"], "generation_mismatch");
        assert_eq!(value["requested_generation"], old_generation);
        assert_eq!(value["active_generation"], current_generation);
        assert!(!String::from_utf8_lossy(&output.stdout).contains(OUTSIDE_CANARY));
    }
}
