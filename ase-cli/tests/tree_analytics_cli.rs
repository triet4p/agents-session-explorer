//! Subprocess checks for the one-shot pinned session-tree CLI workflow.
//!
//! All sources are synthetic and live under the scratch root; no real session,
//! index, sidecar, log, profile or credential is read. The cost values are
//! fixture oracles, not conclusions about a corpus or an invoice.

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
    values.iter().map(|value| (*value).to_string()).collect()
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
    assert!(
        output.status.success(),
        "{}: {}",
        values.join(" "),
        combined(&output)
    );
    json(&output)
}

fn scratch(name: &str) -> Cli {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cwd = workspace.join(".tmp").join(name);
    if cwd.exists() {
        fs::remove_dir_all(&cwd).unwrap();
    }
    fs::create_dir_all(&cwd).unwrap();
    Cli {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_ase")),
        cwd,
    }
}

struct TreeFixture {
    cli: Cli,
    index: String,
    generation: String,
    main_root: String,
}

impl TreeFixture {
    fn build(name: &str) -> Self {
        Self::build_with_index(name, "tree.ase.index")
    }

    fn build_with_index(name: &str, index_path: &str) -> Self {
        let cli = scratch(name);
        let setup = cli.run(&args(&["fixture-tree", "--out", "fixture"]));
        assert!(setup.status.success(), "{}", combined(&setup));
        let main_root = cli
            .cwd
            .join("fixture/roots/main")
            .to_string_lossy()
            .into_owned();
        let canary_root = cli
            .cwd
            .join("fixture/roots/canary")
            .to_string_lossy()
            .into_owned();
        let index = index_path.to_string();
        let publication = ok(
            &cli,
            &[
                "index",
                "--layer",
                "all",
                "--omp-root",
                &main_root,
                "--omp-root",
                &canary_root,
                "--index",
                &index,
                "--json",
            ],
        );
        let generation = publication["publication"]["generation"]
            .as_str()
            .expect("generation")
            .to_string();
        Self {
            cli,
            index,
            generation,
            main_root,
        }
    }

    fn tree(&self, session: &str, narrow: bool) -> Output {
        let roots = if narrow {
            vec![self.main_root.clone()]
        } else {
            Vec::new()
        };
        self.tree_with_roots_and_view(session, None, &roots)
    }

    fn tree_with_roots_and_view(
        &self,
        session: &str,
        view: Option<&str>,
        roots: &[String],
    ) -> Output {
        let mut values = vec![
            "analytics".to_string(),
            "tree".to_string(),
            "--session".to_string(),
            session.to_string(),
            "--index".to_string(),
            self.index.clone(),
            "--generation".to_string(),
            self.generation.clone(),
        ];
        if let Some(view) = view {
            values.push("--view".to_string());
            values.push(view.to_string());
        }
        for root in roots {
            values.push("--omp-root".to_string());
            values.push(root.clone());
        }
        values.push("--json".to_string());
        self.cli.run(&values)
    }
}

fn reasons(report: &Value, field: &str, reason: &str) -> usize {
    report[field]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["reason"] == reason)
        .count()
}

#[test]
fn test_analytics_tree_reports_verified_on_a_clean_root_and_child_index() {
    let cli = scratch("tree-cli-clean");
    let setup = cli.run(&args(&["fixture-tree", "--out", "fixture"]));
    assert!(setup.status.success(), "{}", combined(&setup));
    let clean = cli.cwd.join("clean/main");
    fs::create_dir_all(clean.join("tree-root")).unwrap();
    fs::copy(
        cli.cwd.join("fixture/roots/main/tree-root.jsonl"),
        clean.join("tree-root.jsonl"),
    )
    .unwrap();
    fs::copy(
        cli.cwd
            .join("fixture/roots/main/tree-root/tree-child.jsonl"),
        clean.join("tree-root/tree-child.jsonl"),
    )
    .unwrap();
    let root = clean.to_string_lossy().into_owned();
    let publication = ok(
        &cli,
        &[
            "index",
            "--layer",
            "all",
            "--omp-root",
            &root,
            "--index",
            "clean.ase.index",
            "--json",
        ],
    );
    let generation = publication["publication"]["generation"].as_str().unwrap();
    let report = ok(
        &cli,
        &[
            "analytics",
            "tree",
            "--session",
            "tree-root",
            "--index",
            "clean.ase.index",
            "--generation",
            generation,
            "--json",
        ],
    );
    assert_eq!(report["status"], "verified");
    assert!(report["complete"].as_bool().unwrap());
    assert_eq!(report["totals"]["leaf"]["cost_usd"], 16.0);
    assert_eq!(report["totals"]["all"]["cost_usd"], 23.0);
    assert_eq!(report["totals"]["all"]["clock_union_ms"], 20.0);
    assert_eq!(report["rows"].as_array().unwrap().len(), 2);
    assert!(report["exclusions"].as_array().unwrap().is_empty());
    assert!(report["rejected_edges"].as_array().unwrap().is_empty());
    assert_eq!(report["reopen"]["status"], "verified");
    assert!(report["reconciliation"]["cost_reconciled"]
        .as_bool()
        .unwrap());
    assert!(report["reconciliation"]["duration_reconciled"]
        .as_bool()
        .unwrap());
    assert!(report["reconciliation"]["turns_match_projection"]
        .as_bool()
        .unwrap());
}

#[test]
fn test_analytics_tree_returns_oracle_totals_with_verified_root_and_edge() {
    let fixture = TreeFixture::build("tree-cli-oracle");
    let clean = fixture
        .cli
        .cwd
        .join("fixture/roots/canary/clean")
        .to_string_lossy()
        .into_owned();
    let uncertain = fixture
        .cli
        .cwd
        .join("fixture/roots/canary/uncertain")
        .to_string_lossy()
        .into_owned();
    let roots = vec![fixture.main_root.clone(), clean, uncertain];
    let output = fixture.tree_with_roots_and_view("tree-root", None, &roots);
    assert!(output.status.success(), "{}", combined(&output));
    let report = json(&output);
    assert_eq!(report["command"], "analytics tree");
    assert_eq!(report["rule_version"], "session-tree-analytics-v1");
    assert_eq!(report["status"], "partial");
    assert_eq!(report["root"]["verification"]["status"], "verified_root");
    assert_eq!(report["root"]["verification"]["header"]["hash_match"], true);
    assert_eq!(report["root"]["verification"]["header"]["id_match"], true);
    assert_eq!(report["totals"]["leaf"]["cost_usd"], 16.0);
    assert_eq!(report["totals"]["all"]["cost_usd"], 23.0);
    assert_eq!(report["totals"]["outside_leaf"]["cost_usd"], 7.0);
    assert_eq!(report["totals"]["all"]["clock_union_ms"], 20.0);
    assert_eq!(report["reconciliation"]["all_cost_usd"], 23.0);
    assert!(report["reconciliation"]["cost_reconciled"]
        .as_bool()
        .unwrap());
    assert_eq!(report["reopen"]["status"], "verified");

    let child = report["header_checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["session_id"] == "tree-child")
        .expect("child header check")
        .clone();
    assert_eq!(child["parent"]["kind"], "parent_session");
    assert_eq!(child["parent"]["status"], "linked_verified");
    assert_eq!(child["parent"]["declaration_verified"], true);
    assert_eq!(child["parent"]["target_verified"], true);
    assert_eq!(child["parent"]["evidence_checked"], 2);
    assert_eq!(child["parent"]["evidence_verified"], 2);
    assert_eq!(child["parent"]["rule"]["version"], "delegation-v2");

    // A bare filename is only a diagnostic candidate; it never becomes an edge.
    let filename = report["rejected_edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["parent_key"] == "tree-child.jsonl")
        .expect("filename candidate remains a rejected edge");
    assert_eq!(filename["reason"], "unresolved");
    assert_eq!(filename["status"], "unlinked_absent");
    assert!(reasons(&report, "rejected_edges", "ambiguous") >= 1);
    assert!(reasons(&report, "rejected_edges", "self") >= 1);
    assert!(reasons(&report, "exclusions", "not_reachable") >= 2);
    assert!(reasons(&report, "exclusions", "out_of_scope") >= 1);
    assert!(!report["complete"].as_bool().unwrap());

    let rows: Vec<&Value> = report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["session_id"] == "tree-no-cost" || row["session_id"] == "tree-empty")
        .collect();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row["totals"]["all"]["cost_usd"], 0.0);
        let expected_turns = if row["session_id"] == "tree-no-cost" {
            2
        } else {
            0
        };
        assert_eq!(row["totals"]["all"]["turns"], expected_turns);
    }

    // Every emitted reopen locator keeps the logical index and generation pin.
    let locators = report["evidence_locators"].as_array().unwrap();
    assert!(!locators.is_empty());
    for locator in locators {
        let flags = locator["flags"].as_array().unwrap();
        assert_eq!(flags[0], "show");
        assert!(flags.contains(&Value::from("tree.ase.index")));
        assert!(flags.contains(&Value::from(fixture.generation.clone())));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("TREE_CANARY_SECRET_TOKEN"));
    assert!(!stdout.contains("tree-canary"));
    assert!(!stdout.contains("C:\\SYNTHETIC"));
    assert!(!stdout.contains("dispatch-v1"));
    assert!(!stdout.contains("task_id"));
}

#[test]
fn test_analytics_tree_scope_narrowing_controls_canary_membership() {
    let fixture = TreeFixture::build("tree-cli-scope");
    let wide = json(&fixture.tree("tree-root", false));
    assert_eq!(wide["totals"]["all"]["cost_usd"], 122.0);
    assert!(wide["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["session_id"] == "tree-canary"));
    let narrow = json(&fixture.tree("tree-root", true));
    assert_eq!(narrow["totals"]["all"]["cost_usd"], 23.0);
    assert!(!narrow["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["session_id"] == "tree-canary"));
    assert_eq!(narrow["scope"]["index_files_outside_scope"], 6);

    // A parent-declared session is not a verified root, even though the command
    // still reports the evidence-backed part of that subtree.
    let partial = json(&fixture.tree("tree-child", true));
    assert_eq!(partial["status"], "root_unverified");
    assert_eq!(partial["root"]["verification"]["status"], "declared_parent");
    assert_eq!(partial["totals"]["all"]["cost_usd"], 11.0);

    let scope_partial_output = fixture.tree_with_roots_and_view(
        "tree-child",
        Some("scope-aware"),
        &[fixture.main_root.clone()],
    );
    assert!(
        scope_partial_output.status.success(),
        "{}",
        combined(&scope_partial_output)
    );
    let scope_partial = json(&scope_partial_output);
    assert_eq!(scope_partial["status"], "root_unverified");
    assert_eq!(scope_partial["complete"], false);
    assert_eq!(scope_partial["totals"]["all"]["cost_usd"], 11.0);
    assert!(scope_partial["evidence_locators"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn test_scope_aware_view_separates_scope_and_irrelevant_edges_from_uncertainty() {
    let fixture = TreeFixture::build_with_index("tree scope-aware", "tree scope.ase.index");
    let canary_clean = fixture
        .cli
        .cwd
        .join("fixture/roots/canary/clean")
        .to_string_lossy()
        .into_owned();
    let roots = vec![fixture.main_root.clone(), canary_clean];
    let scoped = fixture.tree_with_roots_and_view("tree-root", Some("scope-aware"), &roots);
    assert!(scoped.status.success(), "{}", combined(&scoped));
    let report = json(&scoped);
    assert_eq!(report["rule_version"], "session-tree-analytics-v2");
    assert_eq!(report["view"], "scope-aware");
    assert_eq!(report["status"], "verified");
    assert_eq!(report["complete"], true);
    assert_eq!(report["index"]["path"], "tree scope.ase.index");
    assert_eq!(report["totals"]["leaf"]["cost_usd"], 16.0);
    assert_eq!(report["totals"]["all"]["cost_usd"], 23.0);
    assert_eq!(report["totals"]["outside_leaf"]["cost_usd"], 7.0);
    assert_eq!(report["totals"]["all"]["clock_union_ms"], 20.0);
    assert_eq!(report["totals"]["all"]["coverage"]["turns"], 27);
    assert_eq!(report["totals"]["all"]["coverage"]["cost_present"], 24);
    assert_eq!(report["reopen"]["status"], "verified");
    assert!(report.get("header_checks").is_none());
    assert!(report["rejected_edges"].as_array().unwrap().is_empty());
    assert!(
        report["scope"]["sessions"]["out_of_scope"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        report["exclusions"]["session_counts_by_reason"]["out_of_scope"],
        report["scope"]["sessions"]["out_of_scope"]
    );
    assert_eq!(
        report["exclusions"]["edge_counts_by_reason"]["ambiguous"]["irrelevant"],
        1
    );
    assert_eq!(
        report["exclusions"]["edge_counts_by_reason"]["self"]["irrelevant"],
        1
    );
    assert_eq!(
        report["exclusions"]["edge_counts_by_reason"]["cycle"]["irrelevant"],
        2
    );
    assert!(!String::from_utf8_lossy(&scoped.stdout).contains("TREE_CANARY_SECRET_TOKEN"));

    for locator in report["evidence_locators"].as_array().unwrap() {
        assert_eq!(locator["verified"], true);
        let flags = locator["flags"].as_array().unwrap();
        assert!(flags.contains(&Value::from("tree scope.ase.index")));
        assert!(flags.contains(&Value::from(fixture.generation.clone())));
    }

    let legacy_default =
        fixture.tree_with_roots_and_view("tree-root", None, &roots);
    let legacy_explicit =
        fixture.tree_with_roots_and_view("tree-root", Some("legacy"), &roots);
    assert_eq!(json(&legacy_default), json(&legacy_explicit));
    assert_eq!(json(&legacy_default)["rule_version"], "session-tree-analytics-v1");

    let wide = fixture.tree_with_roots_and_view("tree-root", Some("scope-aware"), &[]);
    assert!(wide.status.success(), "{}", combined(&wide));
    let wide_report = json(&wide);
    assert_eq!(wide_report["status"], "partial");
    assert_eq!(wide_report["complete"], false);
    assert_eq!(wide_report["totals"]["all"]["cost_usd"], 122.0);
    assert_eq!(wide_report["reopen"]["status"], "verified");
    assert!(
        wide_report["exclusions"]["edge_counts_by_reason"]["unresolved"]["uncertain"]
            .as_u64()
            .unwrap()
            >= 2
    );
    let unresolved: Vec<&Value> = wide_report["rejected_edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|edge| edge["reason"] == "unresolved")
        .collect();
    assert!(unresolved.len() >= 2);
    for edge in unresolved {
        assert_eq!(edge["impact"], "uncertain");
        assert!(edge.get("parent_key").is_none());
        assert!(edge["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item.get("flags").is_none()));
    }
}

#[test]
fn test_scope_aware_view_refuses_wrong_pins_and_stale_headers_or_turns() {
    let wrong_fixture = TreeFixture::build("tree scope wrong pin");
    let canary = wrong_fixture
        .cli
        .cwd
        .join("fixture/roots/canary/canary.jsonl");
    fs::write(&canary, "{not-json\n").expect("tamper only the out-of-scope canary");
    let wrong = wrong_fixture.cli.run(&args(&[
        "analytics",
        "tree",
        "--session",
        "tree-root",
        "--index",
        &wrong_fixture.index,
        "--generation",
        "stale-generation",
        "--omp-root",
        &wrong_fixture.main_root,
        "--view",
        "scope-aware",
        "--json",
    ]));
    assert_eq!(wrong.status.code(), Some(4));
    assert_eq!(json(&wrong)["status"], "generation_mismatch");
    assert!(wrong.stderr.is_empty());

    let stale_header_fixture = TreeFixture::build("tree scope stale header");
    let canary = stale_header_fixture
        .cli
        .cwd
        .join("fixture/roots/canary/canary.jsonl");
    let before = fs::read_to_string(&canary).unwrap();
    let changed = before.replacen(
        "\"parentSession\":\"tree-root\"",
        "\"parentSession\":\"tree-absent-parent\"",
        1,
    );
    assert_ne!(before, changed);
    fs::write(&canary, changed).expect("change indexed parent header");
    let stale_header = stale_header_fixture.tree_with_roots_and_view(
        "tree-root",
        Some("scope-aware"),
        &[],
    );
    assert_eq!(stale_header.status.code(), Some(3));
    assert_eq!(json(&stale_header)["status"], "stale");
    assert!(json(&stale_header).get("totals").is_none());

    let stale_turn_fixture = TreeFixture::build("tree scope stale turn");
    let child = stale_turn_fixture
        .cli
        .cwd
        .join("fixture/roots/main/tree-root/tree-child.jsonl");
    let before = fs::read_to_string(&child).unwrap();
    let changed = before.replacen("\"total\":1.0", "\"total\":9.0", 1);
    assert_ne!(before, changed);
    fs::write(&child, changed).expect("change an included turn");
    let stale_turn = stale_turn_fixture.tree_with_roots_and_view(
        "tree-root",
        Some("scope-aware"),
        &[stale_turn_fixture.main_root.clone()],
    );
    assert_eq!(stale_turn.status.code(), Some(3));
    assert_eq!(json(&stale_turn)["status"], "stale");
    assert!(json(&stale_turn).get("totals").is_none());
}

#[test]
fn test_analytics_tree_wrong_pin_stops_before_raw_and_changed_turns_are_stale() {
    let fixture = TreeFixture::build("tree-cli-pin");
    let canary = fixture.cli.cwd.join("fixture/roots/canary/canary.jsonl");
    // Widening the scope makes the tampered canary reachable; the wrong pin
    // must still refuse before any raw byte is read.
    fs::write(&canary, format!("{}\n", "{not-json")).expect("tamper only the out-of-scope canary");
    let wrong = fixture.cli.run(&args(&[
        "analytics",
        "tree",
        "--session",
        "tree-root",
        "--index",
        &fixture.index,
        "--generation",
        "stale-generation",
        "--json",
    ]));
    assert_eq!(wrong.status.code(), Some(4));
    let value = json(&wrong);
    assert_eq!(value["status"], "generation_mismatch");
    assert_eq!(value["command"], "analytics tree");
    assert!(wrong.stderr.is_empty());

    let fresh = TreeFixture::build("tree-cli-stale");
    let child = fresh
        .cli
        .cwd
        .join("fixture/roots/main/tree-root/tree-child.jsonl");
    let before = fs::read_to_string(&child).unwrap();
    fs::write(&child, before.replacen("\"total\":1.0", "\"total\":9.0", 1))
        .expect("tamper one included turn");
    let stale = fresh.tree("tree-root", true);
    assert_eq!(stale.status.code(), Some(3));
    let value = json(&stale);
    assert_eq!(value["status"], "stale");
    assert_eq!(value["reason"], "indexed_evidence_changed");
    assert!(value.get("totals").is_none());
    assert_eq!(value["files_checked"], 1);
}

#[test]
fn test_analytics_tree_is_additive_to_legacy_analytics_and_address_reader() {
    let fixture = TreeFixture::build("tree-cli-compat");
    let legacy = |command: &str| {
        fixture.cli.run(&args(&[
            "analytics",
            command,
            "--index",
            &fixture.index,
            "--generation",
            &fixture.generation,
            "--omp-root",
            &fixture.main_root,
            "--json",
        ]))
    };
    let project_before = legacy("project");
    let session_before = fixture.cli.run(&args(&[
        "analytics",
        "session",
        "--session",
        "tree-root",
        "--index",
        &fixture.index,
        "--generation",
        &fixture.generation,
        "--json",
    ]));
    assert!(project_before.status.success());
    assert!(session_before.status.success());

    let tree = json(&fixture.tree("tree-root", true));
    assert_eq!(tree["totals"]["all"]["cost_usd"], 23.0);

    let project_after = legacy("project");
    let session_after = fixture.cli.run(&args(&[
        "analytics",
        "session",
        "--session",
        "tree-root",
        "--index",
        &fixture.index,
        "--generation",
        &fixture.generation,
        "--json",
    ]));
    assert_eq!(project_before.stdout, project_after.stdout);
    assert_eq!(session_before.stdout, session_after.stdout);
    assert_eq!(project_before.stderr, project_after.stderr);
    assert_eq!(session_before.stderr, session_after.stderr);

    // The unchanged address-only index remains readable by an old reader and
    // by the new opt-in command with an explicit narrowed root.
    let address = fixture
        .cli
        .cwd
        .join("generations")
        .join(&fixture.generation)
        .join("address.bin");
    let copy = fixture.cli.cwd.join("old.ase.index");
    fs::copy(address, copy).unwrap();
    let old_reader = ok(
        &fixture.cli,
        &[
            "analytics",
            "session",
            "--session",
            "tree-root",
            "--index",
            "old.ase.index",
            "--omp-root",
            &fixture.main_root,
            "--json",
        ],
    );
    assert_eq!(old_reader["command"], "analytics session");
    assert_eq!(old_reader["projection"]["session_id"], "tree-root");
    let new_reader = ok(
        &fixture.cli,
        &[
            "analytics",
            "tree",
            "--session",
            "tree-root",
            "--index",
            "old.ase.index",
            "--omp-root",
            &fixture.main_root,
            "--json",
        ],
    );
    assert_eq!(new_reader["totals"]["all"]["cost_usd"], 23.0);
    assert_eq!(new_reader["index"]["pinned"], false);
    let scope_reader = ok(
        &fixture.cli,
        &[
            "analytics",
            "tree",
            "--session",
            "tree-root",
            "--index",
            "old.ase.index",
            "--omp-root",
            &fixture.main_root,
            "--view",
            "scope-aware",
            "--json",
        ],
    );
    assert_eq!(scope_reader["rule_version"], "session-tree-analytics-v2");
    assert_eq!(scope_reader["totals"]["all"]["cost_usd"], 23.0);
    assert_eq!(scope_reader["index"]["pinned"], false);

    // Republishing the same roots moves the generation; an old pinned report
    // cannot be replayed against the new publication or its raw bytes.
    let republished = ok(
        &fixture.cli,
        &[
            "index",
            "--layer",
            "all",
            "--omp-root",
            &fixture.main_root,
            "--index",
            &fixture.index,
            "--json",
        ],
    );
    assert_ne!(
        republished["publication"]["generation"].as_str().unwrap(),
        fixture.generation
    );
    let old_pin = fixture.cli.run(&args(&[
        "analytics",
        "tree",
        "--session",
        "tree-root",
        "--index",
        &fixture.index,
        "--generation",
        &fixture.generation,
        "--json",
    ]));
    assert_eq!(old_pin.status.code(), Some(4));
    assert_eq!(json(&old_pin)["status"], "generation_mismatch");
}

#[test]
fn test_analytics_tree_writes_the_same_report_to_out_file() {
    let fixture = TreeFixture::build("tree-cli-out");
    let values = vec![
        "analytics".to_string(),
        "tree".to_string(),
        "--session".to_string(),
        "tree-root".to_string(),
        "--index".to_string(),
        fixture.index.clone(),
        "--generation".to_string(),
        fixture.generation.clone(),
        "--omp-root".to_string(),
        fixture.main_root.clone(),
        "--out".to_string(),
        "report.json".to_string(),
        "--json".to_string(),
    ];
    let output = fixture.cli.run(&values);
    assert!(output.status.success(), "{}", combined(&output));
    let stdout = json(&output);
    let written: Value =
        serde_json::from_slice(&fs::read(fixture.cli.cwd.join("report.json")).unwrap()).unwrap();
    assert_eq!(stdout, written);
    let help = fixture.cli.run(&args(&["analytics", "tree", "--help"]));
    assert!(help.status.success());
    assert_eq!(help.stderr.len(), 0);
    assert!(String::from_utf8_lossy(&help.stdout).contains("ase analytics tree"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("--view legacy|scope-aware"));
}
