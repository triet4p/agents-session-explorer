//! Synthetic checks for scope-aware tree raw-access pruning.
//!
//! All journals are generated under ignored scratch directories; no live
//! corpus, user session or external path is read.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TS: &str = "2026-10-02T00:00:00.000Z";

struct Cli {
    exe: PathBuf,
    cwd: PathBuf,
}

impl Cli {
    fn run(&self, args: &[String]) -> Output {
        Command::new(&self.exe)
            .args(args)
            .current_dir(&self.cwd)
            .output()
            .expect("run synthetic CLI command")
    }

    fn ok(&self, args: &[String]) -> Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("JSON command output")
    }
}

struct TreeFixture {
    cli: Cli,
    main_root: PathBuf,
    index: String,
    generation: String,
}

fn scratch(name: &str) -> Cli {
    let cwd = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join(format!("tree-pruning-{name}"));
    if cwd.exists() {
        fs::remove_dir_all(&cwd).unwrap();
    }
    fs::create_dir_all(&cwd).unwrap();
    Cli {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_ase")),
        cwd,
    }
}

fn journal(id: &str, parent: Option<&str>) -> String {
    let mut header = json!({
        "type": "session",
        "version": 3,
        "id": id,
        "timestamp": TS,
        "cwd": "C:\\SYNTHETIC\\noise",
        "title": "synthetic noise"
    });
    if let Some(parent) = parent {
        header["parentSession"] = json!(parent);
    }
    let user_id = format!("{id}-user");
    let turn_id = format!("{id}-turn");
    [
        header,
        json!({
            "type": "message",
            "id": user_id,
            "timestamp": TS,
            "message": {"role": "user", "content": [{"type": "text", "text": "noise"}]}
        }),
        json!({
            "type": "message",
            "id": turn_id,
            "parentId": user_id,
            "timestamp": TS,
            "message": {
                "role": "assistant",
                "timestamp": 1,
                "completedAt": 2,
                "duration": 10,
                "usage": {"cost": {"total": 3.0}}
            }
        }),
    ]
    .iter()
    .map(|row| format!("{row}\n"))
    .collect()
}

fn write_journal(path: &Path, id: &str, parent: Option<&str>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, journal(id, parent)).unwrap();
}

fn build_fixture(name: &str, with_noise: bool) -> TreeFixture {
    let cli = scratch(name);
    let setup = cli.run(&[
        "fixture-tree".to_string(),
        "--out".to_string(),
        "fixture".to_string(),
    ]);
    assert!(setup.status.success(), "{}", String::from_utf8_lossy(&setup.stderr));

    let main_root = cli.cwd.join("fixture").join("roots").join("main");
    write_journal(
        &main_root.join("uncertain").join("uncertain-child.jsonl"),
        "uncertain-child",
        Some("absent-parent"),
    );
    if with_noise {
        for index in 0..24 {
            let root = format!("noise-root-{index}");
            let child = format!("noise-child-{index}");
            write_journal(&main_root.join(format!("{root}.jsonl")), &root, None);
            write_journal(
                &main_root.join(&root).join(format!("{child}.jsonl")),
                &child,
                Some(&root),
            );
        }
        let ambiguous = main_root.join("noise-ambiguous");
        write_journal(
            &ambiguous.join("ambiguous-a.jsonl"),
            "noise-ambiguous-target",
            None,
        );
        write_journal(
            &ambiguous.join("ambiguous-b.jsonl"),
            "noise-ambiguous-target",
            None,
        );
        write_journal(
            &ambiguous.join("ambiguous-child.jsonl"),
            "noise-ambiguous-child",
            Some("noise-ambiguous-target"),
        );
    }

    let index = "tree pruning index.ase.index".to_string();
    let publication = cli.ok(&[
        "index".to_string(),
        "--layer".to_string(),
        "all".to_string(),
        "--omp-root".to_string(),
        main_root.to_string_lossy().into_owned(),
        "--index".to_string(),
        index.clone(),
        "--json".to_string(),
    ]);
    let generation = publication["publication"]["generation"]
        .as_str()
        .expect("pinned fixture generation")
        .to_string();
    TreeFixture {
        cli,
        main_root,
        index,
        generation,
    }
}

fn tree(fixture: &TreeFixture) -> Value {
    fixture.cli.ok(&[
        "analytics".to_string(),
        "tree".to_string(),
        "--session".to_string(),
        "tree-root".to_string(),
        "--index".to_string(),
        fixture.index.clone(),
        "--generation".to_string(),
        fixture.generation.clone(),
        "--view".to_string(),
        "scope-aware".to_string(),
        "--json".to_string(),
    ])
}

fn summarized_rows(report: &Value) -> BTreeMap<String, Value> {
    report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let mut summary = row.clone();
            let fields = summary.as_object_mut().unwrap();
            fields.remove("key");
            fields.remove("parent_key");
            (
                row["session_id"].as_str().unwrap().to_string(),
                summary,
            )
        })
        .collect()
}

#[test]
fn test_scope_aware_keeps_tree_oracle_with_stale_disconnected_noise() {
    let base = build_fixture("base", false);
    let noisy = build_fixture("noisy", true);
    let stale_child = noisy
        .main_root
        .join("noise-root-0")
        .join("noise-child-0.jsonl");
    let before = fs::read_to_string(&stale_child).unwrap();
    let stale = before.replace(
        "\"parentSession\":\"noise-root-0\"",
        "\"parentSession\":\"changed-noise-root\"",
    );
    assert_ne!(before, stale);
    fs::write(stale_child, stale).unwrap();

    let baseline = tree(&base);
    let candidate = tree(&noisy);
    assert_eq!(baseline["rule_version"], "session-tree-analytics-v2");
    assert_eq!(candidate["rule_version"], "session-tree-analytics-v2");
    assert_eq!(baseline["status"], "partial");
    assert_eq!(candidate["status"], baseline["status"]);
    assert_eq!(candidate["complete"], baseline["complete"]);
    assert_eq!(candidate["totals"], baseline["totals"]);
    assert_eq!(candidate["period"], baseline["period"]);
    assert_eq!(candidate["reconciliation"], baseline["reconciliation"]);
    assert_eq!(summarized_rows(&candidate), summarized_rows(&baseline));
    assert_eq!(candidate["reopen"]["status"], "verified");
    assert_eq!(baseline["totals"]["all"]["cost_usd"], 23.0);
    assert_eq!(baseline["totals"]["leaf"]["cost_usd"], 16.0);
    assert_eq!(baseline["totals"]["outside_leaf"]["cost_usd"], 7.0);
    assert_eq!(baseline["totals"]["all"]["clock_union_ms"], 20.0);
    assert!(candidate["scope"]["sessions"]["in_scope"].as_u64().unwrap()
        > baseline["scope"]["sessions"]["in_scope"].as_u64().unwrap());
    assert_eq!(
        candidate["exclusions"]["edge_counts_by_reason"]["unresolved"]["uncertain"],
        1
    );
    assert!(candidate["rows"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| !row["session_id"].as_str().unwrap().starts_with("noise-")));
}
