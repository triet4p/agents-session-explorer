//! Opt-in OMP filename diagnostics remain separate from delegation links.
//!
//! Synthetic journals and canaries are isolated below the test scratch root;
//! candidate lookup reads only files represented in the selected index.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ase");

fn scratch_root(label: &str) -> PathBuf {
    let base = match option_env!("CARGO_TARGET_TMPDIR") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target"),
    };
    let root = base
        .join("ase-filename-candidates")
        .join(format!("{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    root
}

struct Fixture {
    root: PathBuf,
    fixture_dir: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Fixture {
        let root = scratch_root(label);
        fs::create_dir_all(&root).expect("scratch root");
        let fixture_dir = root.join("fx");
        fs::create_dir_all(&fixture_dir).expect("fixture directory");
        Fixture { root, fixture_dir }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(BIN)
            .args(args)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .output()
            .expect("run ase")
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("json output")
    }

    fn path(&self, value: &Path) -> String {
        value.to_string_lossy().into_owned()
    }
}

fn edge<'a>(audit: &'a Value, from_suffix: &str) -> &'a Value {
    audit["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .find(|edge| {
            edge["from"]["path"]
                .as_str()
                .unwrap_or("")
                .replace('\\', "/")
                .ends_with(from_suffix)
        })
        .unwrap_or_else(|| panic!("edge from {from_suffix} not found in {}", audit["edges"]))
}

fn edge_status(edge: &Value) -> &str {
    edge["status"].as_str().unwrap_or("")
}

fn relation<'a>(resolved: &'a Value, kind: &str) -> Option<&'a Value> {
    resolved["relations"]
        .as_array()?
        .iter()
        .find(|relation| relation["kind"] == kind)
}

fn write_project_journal(path: &Path, id: &str, parent: Option<&str>) {
    let parent_field = parent
        .map(|value| {
            format!(
                ",\"parentSession\":{}",
                serde_json::to_string(value).expect("serialize parentSession")
            )
        })
        .unwrap_or_default();
    let content = format!(
        "{{\"type\":\"session\",\"version\":3,\"id\":\"{id}\",\"timestamp\":\"2026-11-29T01:02:03.000Z\",\"cwd\":\"C:\\\\SYNTHETIC\\\\candidate-project\",\"title\":\"synthetic candidate fixture\"{parent_field}}}\n\
         {{\"type\":\"message\",\"id\":\"{id}-event\",\"parentId\":null,\"timestamp\":\"2026-11-29T01:02:04.000Z\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"synthetic fixture\"}}]}}}}\n"
    );
    fs::create_dir_all(path.parent().expect("journal parent")).expect("journal directory");
    fs::write(path, content).expect("write journal");
}


fn write_codex_journal(path: &Path, id: &str) {
    let content = format!(
        "{{\"timestamp\":\"2026-11-29T01:02:03.000Z\",\"ordinal\":0,\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"synthetic\"}}}}\n\
         {{\"timestamp\":\"2026-11-29T01:02:04.000Z\",\"ordinal\":1,\"type\":\"event_msg\",\"payload\":{{\"type\":\"user_message\",\"message\":\"synthetic\"}}}}\n"
    );
    fs::create_dir_all(path.parent().expect("journal parent")).expect("journal directory");
    fs::write(path, content).expect("write Codex journal");
}

fn index_roots(
    fixture: &Fixture,
    label: &str,
    roots: &[PathBuf],
    layer: &str,
) -> (PathBuf, Option<String>) {
    let index = fixture.fixture_dir.join(format!("{label}.ase.index"));
    let codex = fixture.fixture_dir.join("codex");
    fs::create_dir_all(&codex).expect("Codex root");
    let mut args: Vec<String> = vec![
        "index".into(),
        "--index".into(),
        fixture.path(&index),
    ];
    for root in roots {
        args.push("--omp-root".into());
        args.push(fixture.path(root));
    }
    args.push("--codex-root".into());
    args.push(fixture.path(&codex));
    args.extend(["--layer".into(), layer.into(), "--json".into()]);
    let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
    let output = fixture.run(&refs);
    assert!(
        output.status.success(),
        "index failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stats: Value = serde_json::from_slice(&output.stdout).expect("index JSON");
    let generation = stats["publication"]["generation"]
        .as_str()
        .map(str::to_string);
    (index, generation)
}

fn resolve_at(fixture: &Fixture, index: &Path, id: &str) -> Value {
    let target = format!("session:{id}");
    let index_label = fixture.path(index);
    fixture.json(&[
        "resolve",
        &target,
        "--index",
        &index_label,
        "--json",
    ])
}

#[test]
fn opt_in_filename_candidates_are_diagnostics_not_delegation_edges() {
    let fixture = Fixture::new("matrix");
    let first_root = fixture.root.join("one").join("same-project");
    let second_root = fixture.root.join("two").join("same-project");

    write_project_journal(
        &first_root.join("single-parent.jsonl"),
        "single-parent-id",
        None,
    );
    write_project_journal(
        &first_root.join("single-child.jsonl"),
        "single-child",
        Some("single-parent.jsonl"),
    );
    write_project_journal(
        &first_root.join("shared-parent.jsonl"),
        "shared-parent-one",
        None,
    );
    write_project_journal(
        &second_root.join("shared-parent.jsonl"),
        "shared-parent-two",
        None,
    );
    write_project_journal(
        &first_root.join("shared-child.jsonl"),
        "shared-child",
        Some("shared-parent.jsonl"),
    );
    write_project_journal(
        &first_root.join("exact-parent-id.jsonl"),
        "exact-parent.jsonl",
        None,
    );
    write_project_journal(
        &first_root.join("exact-parent.jsonl"),
        "different-file-session",
        None,
    );
    write_project_journal(
        &first_root.join("exact-child.jsonl"),
        "exact-child",
        Some("exact-parent.jsonl"),
    );
    write_project_journal(
        &first_root.join("self-child.jsonl"),
        "self-child.jsonl",
        Some("self-child.jsonl"),
    );
    write_project_journal(
        &first_root.join("duplicate-a.jsonl"),
        "duplicate-parent.jsonl",
        None,
    );
    write_project_journal(
        &first_root.join("duplicate-b.jsonl"),
        "duplicate-parent.jsonl",
        None,
    );
    write_project_journal(
        &first_root.join("duplicate-child.jsonl"),
        "duplicate-child",
        Some("duplicate-parent.jsonl"),
    );
    write_project_journal(
        &first_root.join("case-parent.jsonl"),
        "case-parent-id",
        None,
    );
    write_project_journal(
        &first_root.join("case-child.jsonl"),
        "case-child",
        Some("Case-Parent.jsonl"),
    );
    for (filename, id, parent) in [
        ("dot-child.jsonl", "dot-child", "."),
        ("dotdot-child.jsonl", "dotdot-child", ".."),
        ("relative-child.jsonl", "relative-child", "./single-parent.jsonl"),
        ("drive-relative-child.jsonl", "drive-relative-child", "C:single-parent.jsonl"),
        ("ambiguous-root-child.jsonl", "ambiguous-root-child", "//server/share/single-parent.jsonl"),
        ("unc-child.jsonl", "unc-child", r"\\server\share\single-parent.jsonl"),
        ("verbatim-child.jsonl", "verbatim-child", r"\\?\C:\SYNTHETIC\single-parent.jsonl"),
        ("ads-child.jsonl", "ads-child", "single-parent.jsonl:stream"),
    ] {
        write_project_journal(
            &first_root.join(filename),
            id,
            Some(parent),
        );
    }
    write_project_journal(
        &first_root.join("path-derived-child.jsonl"),
        "path-derived-child",
        Some("path-derived.jsonl"),
    );
    fs::write(
        first_root.join("path-derived.jsonl"),
        "{\"type\":\"future_entry_type\",\"timestamp\":\"2026-11-29T01:02:03.000Z\"}\n",
    )
    .expect("write path-derived indexed file");
    write_codex_journal(
        &fixture.fixture_dir.join("codex").join("cross-provider.jsonl"),
        "cross-provider-parent",
    );
    write_project_journal(
        &first_root.join("cross-provider-child.jsonl"),
        "cross-provider-child",
        Some("cross-provider.jsonl"),
    );
    let outside_root = fixture.root.join("outside");
    write_project_journal(
        &outside_root.join("outside-parent.jsonl"),
        "outside-parent-id",
        None,
    );
    write_project_journal(
        &first_root.join("outside-child.jsonl"),
        "outside-child",
        Some("outside-parent.jsonl"),
    );
    let full_path = fixture
        .path(&first_root.join("single-parent.jsonl"))
        .replace('\\', "/");
    write_project_journal(
        &first_root.join("full-path-child.jsonl"),
        "full-path-child",
        Some(&full_path),
    );

    let roots = [first_root.clone(), second_root.clone()];
    let (index, generation) = index_roots(&fixture, "candidate", &roots, "all");
    let generation = generation.expect("published generation");
    let index_label = fixture.path(&index);
    let legacy = fixture.json(&[
        "audit",
        "delegation",
        "--index",
        &index_label,
        "--json",
    ]);
    let audit = fixture.json(&[
        "audit",
        "delegation",
        "--index",
        &index_label,
        "--filename-candidates",
        "--json",
    ]);

    let single = edge(&audit, "single-child.jsonl");
    assert_eq!(edge_status(single), "unlinked_absent");
    assert!(single["target"].is_null());
    assert!(single["candidates"].as_array().unwrap().is_empty());
    let single_diagnostic = &single["filename_diagnostic"];
    assert_eq!(single_diagnostic["rule"]["version"], "filename-candidate-v1");
    assert_eq!(single_diagnostic["status"], "candidate");
    assert_eq!(single_diagnostic["evidence_scope"], "indexed_only");
    assert_eq!(single_diagnostic["decision"], "diagnostic_only");
    assert_eq!(single_diagnostic["candidate_file_count"], 1);
    assert_eq!(single_diagnostic["candidate_session_count"], 1);
    assert_eq!(
        single_diagnostic["candidates"][0]["sessions"][0]["session_id"],
        "single-parent-id"
    );
    assert!(single_diagnostic["candidates"][0].get("path").is_none());
    assert!(single_diagnostic["candidates"][0].get("file_id").is_none());
    assert!(single_diagnostic["candidates"][0].get("locator").is_none());
    assert!(single.get("task_key").unwrap().is_null());
    assert!(single.get("assigned_to").unwrap().is_null());
    assert!(edge(&legacy, "single-child.jsonl")
        .get("filename_diagnostic")
        .is_none());
    let exact_edge = edge(&audit, "exact-child.jsonl");
    assert_eq!(edge_status(exact_edge), "linked");
    assert_eq!(exact_edge["target"]["id"], "exact-parent.jsonl");
    assert_eq!(
        exact_edge["filename_diagnostic"]["candidates"][0]["sessions"][0]["session_id"],
        "different-file-session"
    );

    let shared = edge(&audit, "shared-child.jsonl");
    assert_eq!(edge_status(shared), "unlinked_absent");
    assert_eq!(
        shared["filename_diagnostic"]["status"],
        "ambiguous_candidate"
    );
    assert_eq!(shared["filename_diagnostic"]["candidate_file_count"], 2);
    assert_ne!(
        shared["filename_diagnostic"]["candidates"][0]["project"],
        shared["filename_diagnostic"]["candidates"][1]["project"]
    );

    for suffix in ["dot-child.jsonl", "dotdot-child.jsonl", "ads-child.jsonl"] {
        let candidate = edge(&audit, suffix);
        assert_eq!(edge_status(candidate), "unlinked_absent");
        assert_eq!(candidate["filename_diagnostic"]["status"], "no_candidate");
    }
    for suffix in [
        "relative-child.jsonl",
        "drive-relative-child.jsonl",
        "ambiguous-root-child.jsonl",
        "unc-child.jsonl",
        "verbatim-child.jsonl",
    ] {
        let candidate = edge(&audit, suffix);
        assert!(matches!(
            edge_status(candidate),
            "unlinked_absent" | "unlinked_unsupported"
        ));
        assert_eq!(
            candidate["filename_diagnostic"]["status"],
            "not_applicable"
        );
    }

    let path_derived = edge(&audit, "path-derived-child.jsonl");
    assert_eq!(edge_status(path_derived), "unlinked_absent");
    assert_eq!(
        path_derived["filename_diagnostic"]["status"],
        "candidate"
    );
    assert_eq!(
        path_derived["filename_diagnostic"]["candidate_session_count"],
        1
    );
    assert_eq!(
        path_derived["filename_diagnostic"]["candidates"][0]["sessions"][0]["session_id"],
        "path-derived"
    );
    for suffix in [
        "cross-provider-child.jsonl",
        "outside-child.jsonl",
        "case-child.jsonl",
    ] {
        let candidate = edge(&audit, suffix);
        assert_eq!(edge_status(candidate), "unlinked_absent");
        assert_eq!(candidate["filename_diagnostic"]["status"], "no_candidate");
        assert!(candidate["filename_diagnostic"]["candidates"]
            .as_array()
            .unwrap()
            .is_empty());
    }

    let self_edge = edge(&audit, "self-child.jsonl");
    assert_eq!(edge_status(self_edge), "unlinked_self");
    assert_eq!(self_edge["filename_diagnostic"]["status"], "candidate");
    let duplicate = edge(&audit, "duplicate-child.jsonl");
    assert_eq!(edge_status(duplicate), "unlinked_ambiguous");
    assert_eq!(duplicate["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(duplicate["filename_diagnostic"]["status"], "no_candidate");

    let full_path_edge = edge(&audit, "full-path-child.jsonl");
    assert_eq!(edge_status(full_path_edge), "linked");
    assert_eq!(full_path_edge["target"]["id"], "single-parent-id");
    assert_eq!(
        full_path_edge["filename_diagnostic"]["status"],
        "not_applicable"
    );

    let full_path_resolve = fixture.json(&[
        "resolve",
        "session:full-path-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--filename-candidates",
        "--json",
    ]);
    let resolved_full_path =
        relation(&full_path_resolve, "parent_session").expect("full-path parent relation");
    assert_eq!(resolved_full_path["link_status"], "linked");
    assert_eq!(resolved_full_path["target"], "single-parent-id");
    assert_eq!(
        resolved_full_path["filename_diagnostic"]["status"],
        "not_applicable"
    );
    let full_path_chain = fixture.json(&[
        "chain",
        "session",
        "session:full-path-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--filename-candidates",
        "--json",
    ]);
    assert_eq!(full_path_chain["parent"]["status"], "linked");
    assert_eq!(full_path_chain["parent"]["ready"], true);
    assert_eq!(
        full_path_chain["parent"]["filename_diagnostic"]["status"],
        "not_applicable"
    );

    let single_resolve = fixture.json(&[
        "resolve",
        "session:single-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--filename-candidates",
        "--json",
    ]);
    let resolved_single =
        relation(&single_resolve, "unresolved_parent").expect("unresolved parent relation");
    assert_eq!(resolved_single["link_status"], "unlinked_absent");
    assert_eq!(resolved_single["filename_diagnostic"], *single_diagnostic);
    assert!(resolved_single["target_session"].is_null());
    assert!(resolved_single["candidates"].as_array().unwrap().is_empty());
    assert!(relation(&single_resolve, "child_session").is_none());
    let legacy_resolve = resolve_at(&fixture, &index, "single-child");
    assert!(relation(&legacy_resolve, "unresolved_parent")
        .unwrap()
        .get("filename_diagnostic")
        .is_none());

    let human_resolve = fixture.run(&[
        "resolve",
        "session:single-child",
        "--index",
        &index_label,
        "--filename-candidates",
        "--generation",
        &generation,
    ]);
    assert!(human_resolve.status.success());
    let human_output = String::from_utf8_lossy(&human_resolve.stdout);
    assert!(human_output.contains("filename diagnostic: candidate"));
    assert!(human_output.contains("single-parent-id"));

    let exact_resolve = fixture.json(&[
        "resolve",
        "session:exact-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--filename-candidates",
        "--json",
    ]);
    let exact_parent = relation(&exact_resolve, "parent_session").expect("exact id parent");
    assert_eq!(exact_parent["link_status"], "linked");
    assert_eq!(exact_parent["target"], "exact-parent.jsonl");
    assert_eq!(exact_parent["filename_diagnostic"]["status"], "candidate");
    assert_eq!(
        exact_parent["filename_diagnostic"]["candidates"][0]["sessions"][0]["session_id"],
        "different-file-session"
    );

    let chain = fixture.json(&[
        "chain",
        "session",
        "session:single-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--filename-candidates",
        "--json",
    ]);
    assert_eq!(chain["parent"]["status"], "unlinked_absent");
    assert_eq!(chain["parent"]["ready"], false);
    assert!(chain["parent"].get("flags").is_none());
    assert_eq!(chain["parent"]["filename_diagnostic"], *single_diagnostic);
    let exact_chain = fixture.json(&[
        "chain",
        "session",
        "session:exact-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--filename-candidates",
        "--json",
    ]);
    assert_eq!(exact_chain["parent"]["status"], "linked");
    assert_eq!(exact_chain["parent"]["ready"], true);
    assert_eq!(
        exact_chain["parent"]["filename_diagnostic"]["status"],
        "candidate"
    );

    let legacy_chain = fixture.json(&[
        "chain",
        "session",
        "session:single-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--json",
    ]);
    assert_eq!(legacy_chain["parent"]["status"], "unlinked_absent");
    assert!(legacy_chain["parent"]
        .get("filename_diagnostic")
        .is_none());

    let (address_index, address_generation) =
        index_roots(&fixture, "direct-address", &roots, "address");
    assert!(address_generation.is_none());
    let address_label = fixture.path(&address_index);
    let direct_audit = fixture.json(&[
        "audit",
        "delegation",
        "--index",
        &address_label,
        "--filename-candidates",
        "--json",
    ]);
    assert_eq!(
        edge(&direct_audit, "single-child.jsonl")["filename_diagnostic"]["status"],
        "candidate"
    );
    let direct_resolve = fixture.json(&[
        "resolve",
        "session:single-child",
        "--index",
        &address_label,
        "--filename-candidates",
        "--json",
    ]);
    let direct_parent =
        relation(&direct_resolve, "unresolved_parent").expect("direct-address parent");
    assert_eq!(direct_parent["filename_diagnostic"]["status"], "candidate");
    assert!(direct_parent["target_session"].is_null());

    fs::remove_file(first_root.join("single-parent.jsonl"))
        .expect("remove indexed candidate source");
    let stale_candidate_audit = fixture.json(&[
        "audit",
        "delegation",
        "--index",
        &index_label,
        "--filename-candidates",
        "--json",
    ]);
    let stale_candidate = edge(&stale_candidate_audit, "single-child.jsonl");
    assert_eq!(
        stale_candidate["filename_diagnostic"]["status"],
        "candidate"
    );
    assert_eq!(
        stale_candidate["filename_diagnostic"]["evidence_scope"],
        "indexed_only"
    );
    let stale_candidate_resolve = fixture.json(&[
        "resolve",
        "session:single-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--filename-candidates",
        "--json",
    ]);
    let stale_parent =
        relation(&stale_candidate_resolve, "unresolved_parent").expect("stale parent");
    assert_eq!(stale_parent["filename_diagnostic"]["status"], "candidate");
    assert!(stale_parent["target_session"].is_null());
    let stale_candidate_chain = fixture.json(&[
        "chain",
        "session",
        "session:single-child",
        "--index",
        &index_label,
        "--generation",
        &generation,
        "--filename-candidates",
        "--json",
    ]);
    assert_eq!(stale_candidate_chain["parent"]["ready"], false);
    assert!(stale_candidate_chain["parent"].get("flags").is_none());
    assert_eq!(
        stale_candidate_chain["parent"]["filename_diagnostic"]["status"],
        "candidate"
    );

    fs::remove_file(first_root.join("single-child.jsonl")).expect("remove pinned raw source");
    let stale_resolve = fixture.run(&[
        "resolve",
        "session:single-child",
        "--index",
        &index_label,
        "--generation",
        "wrong-generation",
        "--filename-candidates",
        "--json",
    ]);
    assert_eq!(stale_resolve.status.code(), Some(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&stale_resolve.stdout).unwrap()["status"],
        "generation_mismatch"
    );
    let stale_chain = fixture.run(&[
        "chain",
        "session",
        "session:single-child",
        "--index",
        &index_label,
        "--generation",
        "wrong-generation",
        "--filename-candidates",
        "--json",
    ]);
    assert_eq!(stale_chain.status.code(), Some(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&stale_chain.stdout).unwrap()["status"],
        "generation_mismatch"
    );
}
