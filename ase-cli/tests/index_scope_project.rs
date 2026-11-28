//! Index-bounded scope of `work project` and `analytics project`.
//!
//! Every journal, canary and junction target below is synthetic and stays in
//! the test scratch tree. The checks never open a real session, index, log or
//! user profile.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const CANARY: &str = "CANARY-SCOPE-TOKEN";

fn scratch_root(label: &str) -> PathBuf {
    let base = match option_env!("CARGO_TARGET_TMPDIR") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("target"),
    };
    let root = base
        .join("ase-index-scope")
        .join(format!("{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    root
}

fn journal(id: &str, token: &str, ts: &str) -> String {
    let session = json!({
        "type": "session", "version": 3, "id": id, "timestamp": ts,
        "cwd": "C:/SYNTHETIC/scope", "title": "synthetic scope fixture"
    });
    let user = json!({
        "type": "message", "id": format!("{id}-user"), "parentId": null,
        "timestamp": ts,
        "message": {"role": "user", "content": [{"type": "text", "text": token}]}
    });
    let assistant = json!({
        "type": "message", "id": format!("{id}-assistant"),
        "parentId": format!("{id}-user"), "timestamp": ts,
        "message": {
            "role": "assistant", "content": [{"type": "text", "text": "synthetic reply"}],
            "stopReason": "stop", "model": "synthetic-model",
            "duration": 1.0, "completedAt": ts,
            "usage": {
                "input": 1, "output": 1, "totalTokens": 2,
                "cost": {"input": 0.1, "output": 0.2, "cacheRead": 0, "cacheWrite": 0, "total": 0.3}
            }
        }
    });
    format!("{session}\n{user}\n{assistant}\n")
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Fixture {
        let fixture = Fixture { root: scratch_root(label) };
        let ts = "2026-04-05T06:07:08.000Z";
        fixture.write(
            "source roots/alpha tree/project-alpha/alpha.jsonl",
            &journal("fx-alpha", "ALPHA ROOT TOKEN", ts),
        );
        fixture.write(
            "source roots/alpha tree/project-alpha/alpha/child.jsonl",
            &journal("fx-alpha-child", "ALPHA CHILD TOKEN", ts),
        );
        fixture.write(
            "source roots/alpha tree-extra/project-beta/beta.jsonl",
            &journal("fx-beta", "BETA ROOT TOKEN", ts),
        );
        fixture.write(
            "source roots/alpha tree-extra/project-beta/beta/child.jsonl",
            &journal("fx-beta-child", "BETA CHILD TOKEN", ts),
        );
        fixture.write("canary-env/env.jsonl", &journal("fx-env", &format!("{CANARY} ENV"), ts));
        fixture.write(
            "home/.omp/agent/sessions/home.jsonl",
            &journal("fx-home", &format!("{CANARY} HOME"), ts),
        );
        fixture.write(
            "external/beta.jsonl",
            &journal("fx-external", &format!("{CANARY} LINKED"), ts),
        );
        fixture.write(
            "external/beta/child.jsonl",
            &journal("fx-external-child", &format!("{CANARY} LINKED CHILD"), ts),
        );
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

    fn alpha(&self) -> PathBuf {
        self.path("source roots/alpha tree")
    }

    fn beta(&self) -> PathBuf {
        self.path("source roots/alpha tree-extra")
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

    fn publish(&self, index: &Path) -> Value {
        let mut args = vec![
            "index".to_string(),
            "--layer".to_string(),
            "all".to_string(),
            "--index".to_string(),
            index.to_string_lossy().into_owned(),
        ];
        for root in [self.alpha(), self.beta()] {
            args.push("--omp-root".to_string());
            args.push(root.to_string_lossy().into_owned());
        }
        args.push("--json".to_string());
        self.run_json(&args)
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

    fn pointer(&self, index: &Path) -> Value {
        let sidecar = PathBuf::from(format!("{}.pub.json", index.display()));
        serde_json::from_slice(&fs::read(sidecar).expect("publication pointer")).expect("pointer JSON")
    }

    fn generation(&self, index: &Path) -> String {
        self.pointer(index)["generation"]
            .as_str()
            .expect("generation")
            .to_string()
    }

    fn address_paths(&self, index: &Path) -> Vec<String> {
        let pointer = self.pointer(index);
        let base = index.parent().expect("index parent");
        let address = base.join(pointer["address"]["path"].as_str().expect("address path"));
        let idx = ase_index::Index::open(&address).expect("pinned address");
        (0..idx.file_count)
            .map(|id| idx.file(id).expect("index file").path().to_string())
            .collect()
    }
}

fn failure(output: &Output, needle: &str) {
    assert!(!output.status.success(), "command unexpectedly succeeded");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(needle), "stderr missed {needle:?}: {stderr}");
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains(CANARY),
        "a failed read leaked a canary"
    );
}

fn has_excluded(value: &Value, reason: &str) -> bool {
    value["source_scope"]["excluded_roots"]
        .as_array()
        .is_some_and(|roots| roots.iter().any(|root| root["reason"] == reason))
}

#[test]
fn published_roots_select_only_indexed_journals() {
    let fixture = Fixture::new("published");
    let index = fixture.path("published.index");
    fixture.publish(&index);

    let work = fixture.project("work project", &index, &[]);
    assert_eq!(work["status"], "ok");
    assert_eq!(work["source_scope"]["source"], "publication");
    assert_eq!(work["source_scope"]["selection"], "published_roots");
    assert_eq!(work["source_scope"]["environment_fallback"], false);
    assert_eq!(work["generation"], work["source_scope"]["generation"]);
    assert_eq!(work["index_scope"]["index_files_omp"].as_u64(), Some(4));
    assert_eq!(work["index_scope"]["index_files_in_scope"].as_u64(), Some(4));
    assert_eq!(work["snapshot"]["root_files"].as_u64(), Some(2));
    assert_eq!(work["snapshot"]["subagent_files"].as_u64(), Some(2));

    let analytics = fixture.project("analytics project", &index, &[]);
    assert_eq!(analytics["source_scope"]["source"], "publication");
    assert_eq!(analytics["selection"]["index_files_omp"].as_u64(), Some(4));
    assert_eq!(analytics["selection"]["index_files_in_scope"].as_u64(), Some(4));
    assert_eq!(analytics["selection"]["scanned"].as_u64(), Some(2));
    assert_eq!(analytics["generation"], fixture.generation(&index));

    for (command, out_path) in [("work project", "rows.jsonl"), ("analytics project", "analytics.jsonl")] {
        let out = fixture.path(out_path);
        let args = fixture.args(
            command,
            &index,
            &["--out", &out.to_string_lossy()],
        );
        let value = fixture.run_json(&args);
        assert_eq!(value["status"], "ok");
        let rows = fs::read_to_string(&out).expect("projection rows");
        assert_eq!(rows.lines().count(), 4);
        assert!(!rows.contains(CANARY));
    }
    assert_eq!(analytics["generation"].as_str(), Some(fixture.generation(&index).as_str()));
}

#[test]
fn explicit_root_narrows_indexed_set_from_absolute_or_relative_cwd() {
    let fixture = Fixture::new("narrow");
    let index = fixture.path("narrow.index");
    fixture.publish(&index);
    let absolute = fixture.alpha().to_string_lossy().into_owned();
    let relative = "../source roots/alpha tree".to_string();

    for filter in [&absolute, &relative] {
        let work = fixture.project(
            "work project",
            &index,
            &["--omp-root", filter],
        );
        assert_eq!(work["status"], "ok");
        assert_eq!(work["source_scope"]["selection"], "published_roots");
        assert_eq!(work["source_scope"]["filter_roots"].as_array().map(Vec::len), Some(1));
        assert_eq!(work["source_scope"]["effective_roots"].as_array().map(Vec::len), Some(1));
        assert!(has_excluded(&work, "outside_filter"));
        assert_eq!(work["index_scope"]["index_files_in_scope"].as_u64(), Some(2));
        assert_eq!(work["snapshot"]["root_files"].as_u64(), Some(1));
        assert_eq!(work["snapshot"]["subagent_files"].as_u64(), Some(1));
        assert_eq!(work["source_scope"]["generation"], fixture.generation(&index));

        let analytics = fixture.project(
            "analytics project",
            &index,
            &["--omp-root", filter],
        );
        assert_eq!(analytics["selection"]["index_files_in_scope"].as_u64(), Some(2));
        assert_eq!(analytics["selection"]["scanned"].as_u64(), Some(1));
        assert_eq!(analytics["applied_filters"].as_array().map(Vec::len), Some(1));
    }
}

#[test]
fn filter_inside_a_recorded_root_selects_its_indexed_journals() {
    let fixture = Fixture::new("subdir");
    let index = fixture.path("subdir.index");
    fixture.publish(&index);
    let project_dir = "../source roots/alpha tree/project-alpha";

    let work = fixture.project("work project", &index, &["--omp-root", project_dir]);
    assert_eq!(work["status"], "ok");
    assert_eq!(work["source_scope"]["selection"], "published_roots");
    assert_eq!(work["source_scope"]["filter_roots"].as_array().map(Vec::len), Some(1));
    assert_eq!(work["source_scope"]["effective_roots"].as_array().map(Vec::len), Some(1));
    assert!(has_excluded(&work, "outside_filter"));
    assert!(!has_excluded(&work, "filter_no_match"));
    assert!(!has_excluded(&work, "no_indexed_files"));
    assert_eq!(work["index_scope"]["index_files_in_scope"].as_u64(), Some(2));
    assert_eq!(work["index_scope"]["index_files_outside_scope"].as_u64(), Some(2));
    assert_eq!(work["snapshot"]["root_files"].as_u64(), Some(1));
    assert_eq!(work["snapshot"]["subagent_files"].as_u64(), Some(1));
    assert_eq!(work["source_scope"]["generation"], fixture.generation(&index));

    let analytics = fixture.project("analytics project", &index, &["--omp-root", project_dir]);
    assert_eq!(analytics["selection"]["index_files_in_scope"].as_u64(), Some(2));
    assert_eq!(analytics["selection"]["index_files_outside_scope"].as_u64(), Some(2));
    assert_eq!(analytics["selection"]["scanned"].as_u64(), Some(1));
}

#[test]
fn near_prefix_and_unmatched_filters_report_empty_scope_with_reasons() {
    let fixture = Fixture::new("filters");
    let index = fixture.path("filters.index");
    fixture.publish(&index);

    for filter in [
        "../source roots/alpha tree-ex",
        "../source roots/unknown tree",
    ] {
        let work = fixture.project("work project", &index, &["--omp-root", filter]);
        assert_eq!(work["status"], "ok");
        assert_eq!(work["index_scope"]["index_files_omp"].as_u64(), Some(4));
        assert_eq!(work["index_scope"]["index_files_in_scope"].as_u64(), Some(0));
        assert_eq!(work["index_scope"]["index_files_outside_scope"].as_u64(), Some(4));
        assert_eq!(work["snapshot"]["root_journals_selected"].as_u64(), Some(0));
        assert_eq!(work["source_scope"]["generation"].as_str(), Some(fixture.generation(&index).as_str()));
        assert!(has_excluded(&work, "outside_filter"));

        let analytics = fixture.project("analytics project", &index, &["--omp-root", filter]);
        assert_eq!(analytics["selection"]["index_files_in_scope"].as_u64(), Some(0));
        assert_eq!(analytics["selection"]["index_files_outside_scope"].as_u64(), Some(4));
    }
}

#[test]
fn files_added_after_indexing_are_not_candidates() {
    let fixture = Fixture::new("canary");
    let index = fixture.path("canary.index");
    fixture.publish(&index);
    let before = fixture.pointer(&index);
    let paths_before = fixture.address_paths(&index);

    fixture.write(
        "source roots/alpha tree/project-alpha/canary.jsonl",
        &journal("fx-late", &format!("{CANARY} LATE"), "2026-04-05T06:07:08.000Z"),
    );
    fixture.write(
        "source roots/alpha tree/project-alpha/alpha/late-child.jsonl",
        &journal("fx-late-child", &format!("{CANARY} LATE CHILD"), "2026-04-05T06:07:08.000Z"),
    );

    for command in ["work project", "analytics project"] {
        let out = fixture.path(&format!("{}.jsonl", command.replace(' ', "-")));
        let args = fixture.args(command, &index, &["--out", &out.to_string_lossy()]);
        let value = fixture.run_json(&args);
        let text = serde_json::to_string(&value).expect("output JSON");
        assert!(!text.contains(CANARY), "{command} read a post-index canary");
        assert_eq!(value["index_scope"]["index_files_in_scope"].as_u64().or_else(|| {
            value["selection"]["index_files_in_scope"].as_u64()
        }), Some(4));
        assert!(!fs::read_to_string(&out).expect("rows").contains(CANARY));
    }
    assert_eq!(fixture.pointer(&index), before);
    assert_eq!(fixture.address_paths(&index), paths_before);
}

#[test]
fn standalone_address_requires_a_corroborated_explicit_root() {
    let fixture = Fixture::new("address");
    let index = fixture.path("standalone.index");
    let alpha = fixture.alpha().to_string_lossy().into_owned();
    let beta = fixture.beta().to_string_lossy().into_owned();
    let args = vec![
        "index".to_string(),
        "--layer".to_string(),
        "address".to_string(),
        "--index".to_string(),
        index.to_string_lossy().into_owned(),
        "--omp-root".to_string(),
        alpha.clone(),
        "--json".to_string(),
    ];
    assert!(fixture.run(&args).status.success());
    fs::remove_file(format!("{}.pub.json", index.display())).expect("remove address-only sidecar");

    failure(
        &fixture.run(&fixture.args("work project", &index, &[])),
        "--omp-root",
    );
    failure(
        &fixture.run(&fixture.args("analytics project", &index, &[])),
        "--omp-root",
    );
    failure(
        &fixture.run(&fixture.args("work project", &index, &["--omp-root", &beta])),
        "no --omp-root matched",
    );

    let work = fixture.project("work project", &index, &["--omp-root", &alpha]);
    assert_eq!(work["source_scope"]["source"], "address");
    assert_eq!(work["source_scope"]["selection"], "corroborated_explicit_root");
    assert_eq!(work["snapshot"]["root_files"].as_u64(), Some(1));
    assert_eq!(work["snapshot"]["subagent_files"].as_u64(), Some(1));
    let analytics = fixture.project("analytics project", &index, &["--omp-root", &alpha]);
    assert_eq!(analytics["source_scope"]["selection"], "corroborated_explicit_root");
    assert_eq!(analytics["selection"]["index_files_in_scope"].as_u64(), Some(2));
}

#[test]
fn stale_generation_pin_stops_before_raw() {
    let fixture = Fixture::new("pin");
    let index = fixture.path("pin.index");
    fixture.publish(&index);
    let first = fixture.generation(&index);
    fixture.publish(&index);
    let second = fixture.generation(&index);
    assert_ne!(first, second);

    let output = fixture.run(&fixture.args(
        "work project",
        &index,
        &["--generation", &first],
    ));
    assert_eq!(output.status.code(), Some(4));
    let text = String::from_utf8_lossy(&output.stdout);
    let value: Value = serde_json::from_str(&text).expect("generation mismatch JSON");
    assert_eq!(value["status"], "generation_mismatch");
    assert!(!text.contains(CANARY));
    assert_eq!(fixture.generation(&index), second);
}

#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let output = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .expect("cmd must start for junction fixture");
    assert!(
        output.status.success(),
        "junction {} -> {} failed: {}",
        link.display(),
        target.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(windows)]
#[test]
fn source_changed_to_junction_is_refused_before_raw() {
    let fixture = Fixture::new("junction");
    let index = fixture.path("junction.index");
    fixture.publish(&index);
    let before = fixture.pointer(&index);

    let original = fixture.path("source roots/alpha tree-extra/project-beta");
    fs::remove_dir_all(&original).expect("remove indexed source directory");
    junction(&original, &fixture.path("external"));

    for command in ["work project", "analytics project"] {
        failure(
            &fixture.run(&fixture.args(command, &index, &[])),
            "reparse",
        );
    }
    assert_eq!(fixture.pointer(&index), before);
}
