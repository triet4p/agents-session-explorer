//! End-to-end synthetic check: tool/prose hit → verified open → context →
//! child/parent route → same-generation advisory claim replay.
//!
//! No real session, index, log, profile, credential or sidecar is opened.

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
    assert!(
        output.status.success(),
        "{}: {}",
        values.join(" "),
        combined(&output)
    );
    json(&output)
}

fn flags(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("flag array")
        .iter()
        .map(|v| v.as_str().expect("string flag").to_string())
        .collect()
}

fn assert_pin(flags_value: &Value, index: &str, generation: &str) {
    let values = flags(flags_value);
    assert!(values
        .windows(2)
        .any(|pair| pair[0] == "--index" && pair[1] == index));
    assert!(values
        .windows(2)
        .any(|pair| pair[0] == "--generation" && pair[1] == generation));
}


fn hit(cli: &Cli, command: &str, token: &str, index: &str) -> Value {
    let mut values = args(&[command, token, "--index", index, "--json"]);
    if command == "search" {
        values.push("--open-args".to_string());
    }
    let output = cli.run(&values);
    assert!(output.status.success(), "{}", combined(&output));
    let report = json(&output);
    let hits = report["hits"].as_array().expect("hits");
    assert_eq!(hits.len(), 1, "{command} {token}: {}", combined(&output));
    hits[0].clone()
}

fn run_flags(cli: &Cli, command: &str, navigation: &Value) -> Output {
    let mut values = vec![command.to_string()];
    values.extend(flags(&navigation["flags"]));
    if !values.iter().any(|value| value == "--json") {
        values.push("--json".to_string());
    }
    cli.run(&values)
}

fn open_hit(cli: &Cli, hit_value: &Value, extra: &[&str]) -> Output {
    let mut values = vec!["open".to_string()];
    values.extend(flags(&hit_value["open_args"]["flags"]));
    values.extend(extra.iter().map(|v| (*v).to_string()));
    cli.run(&values)
}

fn chain_hit(cli: &Cli, opened: &Value, extra: &[&str]) -> Output {
    let mut values = vec!["chain".to_string()];
    values.extend(flags(&opened["chain_args"]["flags"]));
    values.extend(extra.iter().map(|v| (*v).to_string()));
    cli.run(&values)
}

fn claim_file_claims(path: &Path) -> Vec<Value> {
    let file: Value = serde_json::from_slice(&fs::read(path).unwrap()).expect("claims file");
    file["claims"]
        .as_array()
        .expect("claims array")
        .clone()
}

fn state_of(chain: &Value, claim_id: &str) -> Option<Value> {
    chain["claims"]["claims"]
        .as_array()?
        .iter()
        .find(|claim| claim["claim_id"].as_str() == Some(claim_id))
        .cloned()
}

#[test]
fn test_verified_hit_to_parent_to_claim_replay_stays_scoped_and_advisory() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = workspace.join(".tmp").join("evidence-chain-acceptance");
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
        .run(&args(&["fixture-chain", "--out", fixture.to_str().unwrap()]))
        .status
        .success());
    let alpha = fixture.join("roots").join("alpha");
    let beta = fixture.join("roots").join("beta");
    let codex = fixture.join("codex");
    let index_dir = root.join("index dir & token");
    fs::create_dir_all(&index_dir).unwrap();
    let index = index_dir.join("chain.ase.index");
    let index = index.to_str().unwrap();
    let build = &[
        "index",
        "--layer",
        "all",
        "--tool-layer",
        "contents",
        "--omp-root",
        alpha.to_str().unwrap(),
        "--omp-root",
        beta.to_str().unwrap(),
        "--codex-root",
        codex.to_str().unwrap(),
        "--index",
        index,
        "--json",
    ];
    let publication = ok(&cli, build);
    let generation = publication["publication"]["generation"]
        .as_str()
        .unwrap()
        .to_string();

    // Tool-only command, path and error tokens plus one prose query; each hit
    // is still an unverified coordinate until open re-derives from raw.
    for token in ["CHAIN_CMD_TOKEN", "CHAIN_PATH_TOKEN", "CHAIN_ERROR_TOKEN"] {
        let tool = hit(&cli, "search-tool", token, index);
        assert_eq!(tool["verification"], "unverified_index_coordinate");
        let opened = open_hit(&cli, &tool, &["--show-args", "--chain-args", "--json"]);
        assert!(opened.status.success(), "{}", combined(&opened));
        let report = json(&opened);
        assert_eq!(report["status"], "verified_against_index_snapshot");
        assert_eq!(report["chain_args"]["status"], "ready");
        assert_eq!(report["show_args"]["status"], "ready");
        let shown = json(&run_flags(&cli, "show", &report["show_args"]));
        assert!(shown["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["event"] == tool["event"]));
    }

    let prose = hit(&cli, "search", "CHAIN_PROSE_TOKEN", index);
    assert!(prose["event"].as_u64().is_some());
    let opened = open_hit(&cli, &prose, &["--show-args", "--chain-args", "--json"]);
    assert!(opened.status.success(), "{}", combined(&opened));
    let opened = json(&opened);
    assert_eq!(opened["status"], "verified_against_index_snapshot");
    let shown = json(&run_flags(&cli, "show", &opened["show_args"]));
    assert!(shown["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|event| event["event"] == prose["event"]));
    assert_eq!(opened["chain_args"]["flags"][0], "from-open");
    assert!(flags(&opened["chain_args"]["flags"]).contains(&generation));

    // The chain route starts at a verified child hit, not the parent's prose.
    let child_hit = hit(&cli, "search", "CHAIN_CHILD_PROSE", index);
    let child_open = json(&open_hit(&cli, &child_hit, &["--show-args", "--chain-args", "--json"]));
    assert_eq!(child_open["status"], "verified_against_index_snapshot");
    assert_eq!(child_open["chain_args"]["status"], "ready");
    assert!(flags(&child_open["chain_args"]["flags"]).contains(&generation));
    assert_pin(&child_hit["open_args"]["flags"], index, &generation);
    assert_pin(&child_open["show_args"]["flags"], index, &generation);
    assert_pin(&child_open["chain_args"]["flags"], index, &generation);


    // The released session-args argv still resolves the same child on the pin.
    let legacy = json(&run_flags(&cli, "resolve", &child_open["chain_args"]["session_args"]["resolve"]));
    assert_eq!(legacy["status"], "exact");
    assert_eq!(legacy["subject"], "session:chain-alpha-child");

    let claims_path = root.join("claims-alpha.json");
    let claims_arg = claims_path.to_str().unwrap();
    assert!(cli
        .run(&args(&[
            "adapter",
            "omp-stock",
            "--session",
            "chain-alpha-parent",
            "--index",
            index,
            "--out",
            claims_arg,
            "--json",
        ]))
        .status
        .success());
    let saved = claim_file_claims(&claims_path);
    assert!(saved.iter().any(|claim| claim["layer"] == "task"));
    assert!(saved.iter().any(|claim| claim["layer"] == "parent_child"));

    let before_task = ok(&cli, &["resolve", "task:CHAIN_TASK_A", "--index", index, "--json"]);
    let before_motif = ok(&cli, &["motif", "CHAIN_TASK_A", "--index", index, "--json"]);
    let chain_output = chain_hit(&cli, &child_open, &["--claims", claims_arg]);
    assert!(
        chain_output.status.success(),
        "{}",
        combined(&chain_output)
    );
    let chain = json(&chain_output);
    assert_eq!(chain["status"], "ready");
    assert_eq!(chain["verified_open"]["block_digest_match"], true);
    assert_eq!(chain["parent"]["status"], "linked");
    assert_eq!(chain["parent"]["ready"], true);
    assert_eq!(chain["parent"]["declaration"]["target_form"], "file_path");
    assert_eq!(
        chain["parent"]["root_verification"]["status"],
        "declared_parent"
    );

    assert_eq!(chain["claims"]["status"], "ready");
    assert_eq!(chain["claims"]["generation"], generation);
    assert!(chain["parent"]["flags"].as_array().unwrap()[0] == "session");
    assert_pin(&chain["parent"]["flags"], index, &generation);
    assert_pin(
        &chain["parent"]["locator"]["resolve"]["flags"],
        index,
        &generation,
    );
    assert_pin(
        &chain["parent"]["locator"]["show"]["flags"],
        index,
        &generation,
    );

    let parent_chain = json(&run_flags(&cli, "chain", &chain["parent"]));
    assert_eq!(parent_chain["session"]["id"], "chain-alpha-parent");
    assert_eq!(parent_chain["claims"]["status"], "not_requested");
    let parent_resolve = json(&run_flags(&cli, "resolve", &chain["parent"]["locator"]["resolve"]));
    assert_eq!(parent_resolve["status"], "exact");

    // Every state from the explicit claims file is kept; nothing is promoted
    // by path match, sidecar replay or a confirmed rule in another layer.
    let chain_by_id: std::collections::HashMap<&str, &Value> = chain["claims"]["claims"]
        .as_array()
        .unwrap()
        .iter()
        .map(|claim| (claim["claim_id"].as_str().unwrap(), claim))
        .collect();
    for claim in &saved {
        if let Some(shown) = chain_by_id.get(claim["claim_id"].as_str().unwrap()) {
            assert_eq!(shown["state"], claim["state"]);
            assert_eq!(shown["rule"], claim["rule"]);
            assert_eq!(shown["rule_version"], claim["rule_version"]);
            assert_eq!(shown["basis"], claim["basis"]);
            assert!(shown["confidence"].is_null());
            assert!(shown["checks"].is_array());
        }
    }
    let sidecar_checks: Vec<&Value> = chain["claims"]["claims"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|claim| claim["checks"].as_array().unwrap())
        .filter(|check| check["sidecar"].as_bool().unwrap_or(false))
        .collect();
    assert!(!sidecar_checks.is_empty());
    assert!(sidecar_checks
        .iter()
        .all(|check| check["status"] == "unavailable"));
    let task_claim = saved
        .iter()
        .find(|claim| {
            claim["layer"] == "task"
                && claim["subject"]["session_id"].as_str() == Some("chain-alpha-parent")
        })
        .expect("parent-scoped task claim")
        .clone();
    let task_id = task_claim["claim_id"].as_str().unwrap();
    let replayed = state_of(&chain, task_id).expect("selected task claim");
    assert!(["confirmed", "candidate", "conflict", "multi_task", "missing"]
        .contains(&replayed["state"].as_str().unwrap()));
    assert!(["verified", "unverified"].contains(&replayed["replay"].as_str().unwrap()));
    let one = ok(
        &cli,
        &[
            "chain",
            "from-open",
            "--event",
            &child_hit["event"].to_string(),
            "--selector",
            child_hit["selector"].as_str().unwrap(),
            "--generation",
            &generation,
            "--index",
            index,
            "--claims",
            claims_arg,
            "--claim",
            task_id,
            "--json",
        ],
    );
    assert_eq!(one["claims"]["claim_ids"].as_array().unwrap().len(), 1);
    assert_eq!(state_of(&one, task_id).unwrap()["state"], replayed["state"]);

    // Claims never change resolve or motif membership, even with a duplicate
    // task token in the other indexed project.
    let after_task = ok(&cli, &["resolve", "task:CHAIN_TASK_A", "--index", index, "--json"]);
    let after_motif = ok(&cli, &["motif", "CHAIN_TASK_A", "--index", index, "--json"]);
    assert_eq!(before_task, after_task);
    assert_eq!(before_motif, after_motif);

    // Independent work/analytics/DAG and released JSON argv still run.
    assert!(ok(
        &cli,
        &["work", "session", "--session", "chain-alpha-parent", "--index", index, "--json"]
    )["projection"]
        .is_object());
    let analytics = ok(
        &cli,
        &["analytics", "session", "--session", "chain-alpha-parent", "--index", index, "--json"],
    );
    assert_eq!(analytics["command"], "analytics session");
    let resolve_child = ok(
        &cli,
        &["resolve", "session:chain-alpha-child", "--index", index, "--json"],
    );
    assert_eq!(resolve_child["status"], "exact");
    assert!(resolve_child["delegation"]["parent_relations"]
        .as_u64()
        .unwrap()
        >= 1);
    let span_target = prose["span"].as_str().unwrap();
    assert_eq!(
        ok(&cli, &["show", span_target, "--index", index, "--json"])["count"],
        1
    );

    // Negative parent shapes: absent, outside-indexed and ambiguous stay
    // evidence-backed but emit no route.
    for (id, kind, root_status) in [
        ("chain-orphan-child", "unresolved_parent", "verified_root"),
        ("chain-outside-child", "unresolved_parent", "declared_parent"),
    ] {
        let report = ok(
            &cli,
            &[
                "chain",
                "session",
                &format!("session:{id}"),
                "--index",
                index,
                "--generation",
                &generation,
                "--json",
            ],
        );
        assert_eq!(report["status"], "locator_only");
        assert_eq!(report["parent"]["kind"], kind);
        assert_eq!(report["parent"]["root_verification"]["status"], root_status);

        assert!(report["parent"]["flags"].is_null());
        assert_eq!(report["parent"]["ready"], false);
    }


    // Opt-in claims are explicit: no file means no claims; Codex navigation
    // with an OMP claims file reports unsupported, not not_found.
    let no_claims = ok(
        &cli,
        &[
            "chain",
            "session",
            "session:chain-alpha-child",
            "--index",
            index,
            "--generation",
            &generation,
            "--json",
        ],
    );
    assert_eq!(no_claims["claims"]["status"], "not_requested");
    let codex = ok(
        &cli,
        &[
            "chain",
            "session",
            "session:chain-codex-session",
            "--index",
            index,
            "--generation",
            &generation,
            "--claims",
            claims_arg,
            "--json",
        ],
    );
    assert_eq!(codex["claims"]["status"], "unsupported");
    assert_eq!(codex["claims"]["not_found"], false);
    let beta_claims = root.join("claims-beta.json");
    assert!(cli
        .run(&args(&[
            "adapter",
            "omp-stock",
            "--session",
            "chain-beta-parent",
            "--index",
            index,
            "--out",
            beta_claims.to_str().unwrap(),
            "--json",
        ]))
        .status
        .success());
    let foreign_id = claim_file_claims(&beta_claims)[0]["claim_id"]
        .as_str()
        .unwrap()
        .to_string();
    let foreign = ok(
        &cli,
        &[
            "chain",
            "from-open",
            "--event",
            &child_hit["event"].to_string(),
            "--selector",
            child_hit["selector"].as_str().unwrap(),
            "--generation",
            &generation,
            "--index",
            index,
            "--claims",
            claims_arg,
            "--claim",
            &foreign_id,
            "--json",
        ],
    );
    assert_eq!(foreign["claims"]["status"], "out_of_scope");

    // Editing a claim's source line makes its evidence stale while the hit
    // and parent headers used by navigation stay verified.
    let parent_file = alpha.join("alpha").join("parent.jsonl");
    let original = fs::read_to_string(&parent_file).unwrap();
    fs::write(
        &parent_file,
        original.replacen("Target: CHAIN_TASK_A CHAIN7_SIDECAR2_TOKEN attempt", "Target: CHAIN_TASK_A_EDITED CHAIN7_SIDECAR2_TOKEN attempt", 1),
    )
    .unwrap();
    let stale = ok(
        &cli,
        &[
            "chain",
            "from-open",
            "--event",
            &child_hit["event"].to_string(),
            "--selector",
            child_hit["selector"].as_str().unwrap(),
            "--generation",
            &generation,
            "--index",
            index,
            "--claims",
            claims_arg,
            "--json",
        ],
    );
    assert!(stale["claims"]["claims"]
        .as_array()
        .unwrap()
        .iter()
        .any(|claim| claim["replay"] == "stale"));

    // Republishing invalidates both the event pin and the claims generation.
    let republished = ok(&cli, build);
    let current = republished["publication"]["generation"].as_str().unwrap();
    assert_ne!(current, generation);
    let hidden_parent = parent_file.with_extension("jsonl.missing");
    fs::rename(&parent_file, &hidden_parent).unwrap();
    let stale_pin = cli.run(&args(&[
        "chain",
        "from-open",
        "--event",
        &prose["event"].to_string(),
        "--selector",
        prose["selector"].as_str().unwrap(),
        "--generation",
        &generation,
        "--index",
        index,
        "--json",
    ]));
    assert_eq!(stale_pin.status.code(), Some(4));
    assert_eq!(json(&stale_pin)["status"], "generation_mismatch");
    let stale_open = open_hit(&cli, &prose, &[]);
    assert_eq!(stale_open.status.code(), Some(4));
    assert_eq!(json(&stale_open)["status"], "generation_mismatch");
    let stale_show = run_flags(&cli, "show", &opened["show_args"]);
    assert_eq!(stale_show.status.code(), Some(4));
    assert_eq!(json(&stale_show)["status"], "generation_mismatch");
    let stale_resolve = run_flags(&cli, "resolve", &chain["parent"]["locator"]["resolve"]);
    assert_eq!(stale_resolve.status.code(), Some(4));
    assert_eq!(json(&stale_resolve)["status"], "generation_mismatch");
    fs::rename(&hidden_parent, &parent_file).unwrap();
    let fresh_hit = hit(&cli, "search", "CHAIN_PROSE_TOKEN", index);
    let fresh_open = json(&open_hit(&cli, &fresh_hit, &["--chain-args", "--json"]));
    let stale_claims = chain_hit(&cli, &fresh_open, &["--claims", claims_arg]);
    assert_eq!(stale_claims.status.code(), Some(4));
    assert_eq!(json(&stale_claims)["claims"]["status"], "generation_mismatch");

    // Read-only help for the new route names the exact opt-in flags.
    let chain_help_output = cli.run(&args(&["chain", "--help"]));
    let chain_help = String::from_utf8_lossy(&chain_help_output.stdout);
    assert!(chain_help.contains("--claims FILE"));
    assert!(chain_help.contains("--generation G"));
    let open_help_output = cli.run(&args(&["open", "--help"]));
    let open_help = String::from_utf8_lossy(&open_help_output.stdout);
    assert!(open_help.contains("--chain-args"));
    assert!(chain_help.contains("root_verification"));
}
