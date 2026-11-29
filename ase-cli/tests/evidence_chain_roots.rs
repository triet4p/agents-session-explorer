//! Synthetic checks for separating verified roots from parent-link matches.
//!
//! All sources live below the test scratch root; no real session, index,
//! sidecar, profile or credential is read.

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

fn flags(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("flag array")
        .iter()
        .map(|value| value.as_str().expect("string flag").to_string())
        .collect()
}

fn hit(cli: &Cli, token: &str, index: &str) -> Value {
    let output = cli.run(&args(&[
        "search",
        token,
        "--index",
        index,
        "--json",
        "--open-args",
    ]));
    assert!(output.status.success(), "{}", combined(&output));
    let report = json(&output);
    let hits = report["hits"].as_array().expect("hits");
    assert_eq!(hits.len(), 1, "{token}: {}", combined(&output));
    hits[0].clone()
}

fn open_hit(cli: &Cli, hit: &Value, extra: &[&str]) -> Output {
    let mut values = vec!["open".to_string()];
    values.extend(flags(&hit["open_args"]["flags"]));
    values.extend(extra.iter().map(|value| (*value).to_string()));
    cli.run(&values)
}

fn chain_hit(cli: &Cli, opened: &Value) -> Output {
    let mut values = vec!["chain".to_string()];
    values.extend(flags(&opened["chain_args"]["flags"]));
    cli.run(&values)
}

fn session_chain(cli: &Cli, id: &str, index: &str, generation: &str) -> Value {
    ok(
        cli,
        &[
            "chain",
            "session",
            &format!("session:{id}"),
            "--index",
            index,
            "--generation",
            generation,
            "--json",
        ],
    )
}

#[test]
fn test_chain_root_verification_stays_separate_from_parent_matching() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = workspace.join(".tmp").join("evidence-chain-roots");
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::create_dir_all(&root).unwrap();
    let cli = Cli {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_ase")),
        cwd: root.clone(),
    };
    let fixture = root.join("fixture");
    let setup = cli.run(&args(&[
        "fixture-chain",
        "--out",
        fixture.to_str().unwrap(),
    ]));
    assert!(setup.status.success(), "{}", combined(&setup));

    let alpha = fixture.join("roots").join("alpha");
    let beta = fixture.join("roots").join("beta");
    let codex = fixture.join("codex");
    let index_dir = root.join("index dir & token");
    fs::create_dir_all(&index_dir).unwrap();
    let index = index_dir.join("chain.ase.index");
    let index_arg = index.to_string_lossy().into_owned();
    let build_args = vec![
        "index".to_string(),
        "--layer".to_string(),
        "all".to_string(),
        "--tool-layer".to_string(),
        "contents".to_string(),
        "--omp-root".to_string(),
        alpha.to_string_lossy().into_owned(),
        "--omp-root".to_string(),
        beta.to_string_lossy().into_owned(),
        "--codex-root".to_string(),
        codex.to_string_lossy().into_owned(),
        "--index".to_string(),
        index_arg.clone(),
        "--json".to_string(),
    ];
    let publication = cli.run(&build_args);
    assert!(publication.status.success(), "{}", combined(&publication));
    let generation = json(&publication)["publication"]["generation"]
        .as_str()
        .unwrap()
        .to_string();

    let orphan = session_chain(&cli, "chain-orphan-child", &index_arg, &generation);
    assert_eq!(orphan["parent"]["status"], "unlinked_absent");
    assert_eq!(orphan["parent"]["kind"], "unresolved_parent");
    assert_eq!(orphan["parent"]["reason"], "no_parent_declaration");
    assert_eq!(orphan["parent"]["root_verification"]["status"], "verified_root");
    assert_eq!(orphan["parent"]["root_verification"]["header"]["hash_match"], true);
    assert_eq!(orphan["parent"]["root_verification"]["header"]["id_match"], true);
    assert!(orphan["parent"]["flags"].is_null());

    let orphan_hit = hit(&cli, "CHAIN_ORPHAN_TOKEN", &index_arg);
    let orphan_open = json(&open_hit(
        &cli,
        &orphan_hit,
        &["--chain-args", "--json"],
    ));
    assert_eq!(orphan_open["status"], "verified_against_index_snapshot");
    let orphan_from_open = json(&chain_hit(&cli, &orphan_open));
    assert_eq!(orphan_from_open["parent"]["root_verification"]["status"], "verified_root");

    let resolved = ok(
        &cli,
        &[
            "resolve",
            "session:chain-orphan-child",
            "--index",
            &index_arg,
            "--generation",
            &generation,
            "--json",
        ],
    );
    assert_eq!(resolved["status"], "exact");
    assert_eq!(resolved["delegation"]["parent_relations"], 0);
    let audit = ok(&cli, &["audit", "delegation", "--index", &index_arg, "--json"]);
    assert_eq!(audit["source"]["transcript_read"], false);
    assert!(audit["sessions_without_parent"]
        .as_array()
        .unwrap()
        .iter()
        .any(|session| session["id"] == "chain-orphan-child"));
    assert!(!audit["edges"]
        .as_array()
        .unwrap()
        .iter()
        .any(|edge| edge["from"]["id"] == "chain-orphan-child"));

    for (id, reason, field_state) in [
        ("chain-null-child", "parent_field_null", "null"),
        ("chain-empty-child", "parent_field_empty", "empty"),
        ("chain-wrong-type-child", "session_id_path_derived", "invalid_type"),
        ("chain-no-id-child", "header_id_missing", "absent"),
        ("chain-no-header-child", "header_id_missing", "absent"),
        ("chain-malformed-child", "header_malformed", "unavailable"),
    ] {
        let report = session_chain(&cli, id, &index_arg, &generation);
        assert_eq!(report["parent"]["status"], "unlinked_absent");
        assert_eq!(report["parent"]["root_verification"]["status"], "unverified");
        assert_eq!(report["parent"]["root_verification"]["reason"], reason);
        assert_eq!(report["parent"]["root_verification"]["parent_field"]["state"], field_state);
        assert!(report["parent"]["flags"].is_null());
    }
    let codex = session_chain(&cli, "chain-codex-session", &index_arg, &generation);
    assert_eq!(codex["parent"]["root_verification"]["status"], "unsupported");
    assert_eq!(
        codex["parent"]["root_verification"]["reason"],
        "provider_parent_schema_unsupported"
    );

    for (id, kind) in [
        ("chain-self-child", "self_parent"),
        ("chain-unsupported-child", "unsupported_parent"),
        ("chain-outside-child", "unresolved_parent"),
    ] {
        let report = session_chain(&cli, id, &index_arg, &generation);
        assert_eq!(report["parent"]["kind"], kind);
        assert_eq!(report["parent"]["root_verification"]["status"], "declared_parent");
        assert!(report["parent"]["flags"].is_null());
    }
    let ambiguous = session_chain(&cli, "chain-dup-child", &index_arg, &generation);
    assert_eq!(ambiguous["parent"]["kind"], "ambiguous_parent");
    assert_eq!(ambiguous["parent"]["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(ambiguous["parent"]["root_verification"]["status"], "declared_parent");
    assert!(ambiguous["parent"]["flags"].is_null());

    let child_hit = hit(&cli, "CHAIN_CHILD_PROSE", &index_arg);
    let child_open = json(&open_hit(
        &cli,
        &child_hit,
        &["--show-args", "--chain-args", "--json"],
    ));
    assert_eq!(child_open["status"], "verified_against_index_snapshot");
    let child_chain = json(&chain_hit(&cli, &child_open));
    assert_eq!(child_chain["parent"]["status"], "linked");
    assert_eq!(child_chain["parent"]["root_verification"]["status"], "declared_parent");

    let child_source = alpha.join("alpha").join("parent").join("CHAIN_TASK_A.jsonl");
    let original_child = fs::read_to_string(&child_source).unwrap();
    let stale_declaration = original_child.replacen("parent.jsonl", "xarent.jsonl", 1);
    fs::write(&child_source, &stale_declaration).unwrap();
    let stale_declaration_chain = json(&chain_hit(&cli, &child_open));
    assert_eq!(stale_declaration_chain["parent"]["status"], "linked");
    assert_eq!(stale_declaration_chain["parent"]["ready"], false);
    assert_eq!(stale_declaration_chain["parent"]["root_verification"]["status"], "unverified");
    assert_eq!(stale_declaration_chain["parent"]["root_verification"]["reason"], "header_stale");
    assert_eq!(stale_declaration_chain["parent"]["evidence"][0]["span_verified"], false);
    let stale_resolve = ok(
        &cli,
        &[
            "resolve",
            "session:chain-alpha-child",
            "--index",
            &index_arg,
            "--generation",
            &generation,
            "--json",
        ],
    );
    let stale_relation = stale_resolve["relations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|relation| relation["kind"] == "parent_session")
        .unwrap();
    assert_eq!(stale_relation["evidence"][0]["span_verified"], false);
    let stale_header_open = json(&open_hit(&cli, &child_hit, &["--chain-args", "--json"]));
    assert_eq!(stale_header_open["status"], "verified_against_index_snapshot");
    assert_eq!(stale_header_open["chain_args"]["status"], "refused");
    assert_eq!(stale_header_open["chain_args"]["reason"], "header_edited");
    fs::write(&child_source, &original_child).unwrap();

    let edited_child_event = original_child.replacen(
        "CHAIN_CHILD_PROSE",
        "CHAIN_CHILD_PROSE_EDITED",
        1,
    );
    fs::write(&child_source, &edited_child_event).unwrap();
    let stale_block_open = json(&open_hit(&cli, &child_hit, &["--chain-args", "--json"]));
    assert_eq!(stale_block_open["status"], "unverified");
    assert_eq!(stale_block_open["chain_args"]["reason"], "evidence_unverified");
    let stale_block_chain = json(&chain_hit(&cli, &child_open));
    assert_eq!(stale_block_chain["status"], "refused");
    assert_eq!(stale_block_chain["reason"], "evidence_unverified");
    assert!(stale_block_chain.get("parent").is_none());
    let stale_block_show = cli.run(&args(&[
        "show",
        child_hit["span"].as_str().unwrap(),
        "--index",
        &index_arg,
        "--generation",
        &generation,
        "--json",
        "--explain",
    ]));
    assert!(stale_block_show.status.success(), "{}", combined(&stale_block_show));
    assert_eq!(json(&stale_block_show)["events"][0]["hash_verified"], false);
    fs::write(&child_source, &original_child).unwrap();

    let target_source = alpha.join("alpha").join("parent.jsonl");
    let original_target = fs::read_to_string(&target_source).unwrap();
    let stale_target = original_target.replacen(
        "chain-alpha-parent",
        "chain-alpha-parent-edited",
        1,
    );
    fs::write(&target_source, &stale_target).unwrap();
    let stale_target_chain = json(&chain_hit(&cli, &child_open));
    assert_eq!(stale_target_chain["parent"]["status"], "linked");
    assert_eq!(stale_target_chain["parent"]["ready"], false);
    assert_eq!(stale_target_chain["parent"]["root_verification"]["status"], "declared_parent");
    assert_eq!(stale_target_chain["parent"]["evidence"][1]["span_verified"], false);
    assert!(stale_target_chain["parent"]["flags"].is_null());
    fs::write(&target_source, &original_target).unwrap();

    let orphan_source = alpha
        .join("alpha")
        .join("parent")
        .join("chain-orphan-child.jsonl");
    let hidden_orphan = orphan_source.with_extension("jsonl.missing");
    fs::rename(&orphan_source, &hidden_orphan).unwrap();
    let missing_header = session_chain(&cli, "chain-orphan-child", &index_arg, &generation);
    fs::rename(&hidden_orphan, &orphan_source).unwrap();
    assert_eq!(missing_header["parent"]["root_verification"]["status"], "unverified");
    assert_eq!(missing_header["parent"]["root_verification"]["reason"], "header_source_unavailable");
}
