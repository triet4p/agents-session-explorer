mod common;

use common::label_fixture::{
    args, contains_key, filename_ids, fixture, has_string, label_scan, raw_labels, reopen, report,
    text,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
#[test]
fn test_label_view_preserves_sources_occurrences_and_abstentions() {
    let fixture = fixture("adapter-label-observations");
    let address_before = fs::read(&fixture.address_path).unwrap();
    let pointer_path = fixture
        .cli
        .cwd
        .join(format!("{}.pub.json", fixture.index));
    let pointer_before = fs::read(&pointer_path).unwrap();
    let legacy_args = args(&["--index", &fixture.index, "--json"]);
    let legacy_naming_before = fixture.cli.run(&[
        "audit".into(),
        "naming".into(),
        legacy_args[0].clone(),
        legacy_args[1].clone(),
        legacy_args[2].clone(),
    ]);
    assert!(legacy_naming_before.status.success(), "{}", text(&legacy_naming_before));
    let legacy_adapter_before = fixture.cli.run_words(&[
        "adapter",
        "omp-stock",
        "--all",
        "--index",
        &fixture.index,
        "--json",
    ]);
    assert!(legacy_adapter_before.status.success(), "{}", text(&legacy_adapter_before));

    let (_, labels) = label_scan(&fixture, &["--all"], "labels.json");
    assert_eq!(labels["schema"], "omp-stock-label-view-v1");
    assert_eq!(labels["status"], "observed");
    assert_eq!(labels["generation"], fixture.generation);
    assert_eq!(labels["provider"], "omp");

    for label in ["S15Publish", "S15PackageReview", "Sprint15Plan"] {
        assert!(!raw_labels(&labels, "task_call_name", label).is_empty());
        assert!(!raw_labels(&labels, "task_result_name", label).is_empty());
    }
    assert_eq!(raw_labels(&labels, "task_call_name", "S15Publish").len(), 3);
    assert_eq!(raw_labels(&labels, "task_result_name", "S15Publish").len(), 3);
    let publish_call_ids: HashSet<&str> = raw_labels(&labels, "task_call_name", "S15Publish")
        .iter()
        .map(|row| row["occurrence_id"].as_str().unwrap())
        .collect();
    assert_eq!(publish_call_ids.len(), 3);
    let publish_call_files: HashSet<u64> = raw_labels(&labels, "task_call_name", "S15Publish")
        .iter()
        .map(|row| row["evidence"]["file_id"].as_u64().unwrap())
        .collect();
    assert_eq!(publish_call_files.len(), 2);

    for row in raw_labels(&labels, "task_call_name", "S15Publish") {
        assert_eq!(row["call_shape"], "assistant_tool_call");
        assert_eq!(row["call_id_selector"], "child-label-sel-v1|message.content[0].id");
        assert_eq!(
            row["evidence"]["selector"],
            "child-label-sel-v1|message.content[0].arguments#/tasks/0/name"
        );
        assert_eq!(row["evidence"]["span_checksum"].as_str().unwrap().len(), 16);
        assert_eq!(row["evidence"]["line_sha256"].as_str().unwrap().len(), 64);
        assert_eq!(row["evidence"]["block_sha256"].as_str().unwrap().len(), 64);
    }
    let plan_call = raw_labels(&labels, "task_call_name", "Sprint15Plan")[0];
    assert_eq!(plan_call["call_shape"], "tool_execution_start");
    assert_eq!(plan_call["call_id_selector"], "child-label-sel-v1|data.toolCallId");
    assert_eq!(
        plan_call["evidence"]["selector"],
        "child-label-sel-v1|data.args#/tasks/0/name"
    );

    let publish_filename_ids = filename_ids(&labels, "S15Publish");
    assert_eq!(publish_filename_ids.len(), 2);
    for row in raw_labels(&labels, "task_result_name", "S15Publish") {
        assert_eq!(row["association"]["status"], "ambiguous");
        assert_eq!(row["association"]["linked"], false);
        let candidates: HashSet<u64> = row["association"]["candidate_file_ids"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_u64)
            .collect();
        assert_eq!(candidates, publish_filename_ids);
    }
    let different_child_id = filename_ids(&labels, "different-child")
        .into_iter()
        .next()
        .expect("different filename observation");
    assert!(!raw_labels(&labels, "task_result_name", "S15Publish")[0]["association"]["candidate_file_ids"]
        .as_array()
        .unwrap()
        .iter()
        .any(|candidate| candidate.as_u64() == Some(different_child_id)));

    let repeated_calls = raw_labels(&labels, "task_call_name", "S15Repeat");
    assert_eq!(repeated_calls.len(), 2);
    let assignment_ordinals: HashSet<u64> = repeated_calls
        .iter()
        .map(|row| row["assignment_ordinal"].as_u64().unwrap())
        .collect();
    assert_eq!(assignment_ordinals, HashSet::from([0, 1]));
    let repeated_results = raw_labels(&labels, "task_result_name", "S15Repeat");
    assert_eq!(repeated_results.len(), 2);
    assert_eq!(repeated_results[0]["content_block"], 1);
    assert_eq!(repeated_results[1]["content_block"], 2);
    for row in &repeated_results {
        assert!(row["evidence"]["selector"]
            .as_str()
            .unwrap()
            .contains(".text#spawned_agent[0]@"));
        assert!(row["evidence"]["selector"]
            .as_str()
            .unwrap()
            .contains(&format!("content[{}]", row["content_block"].as_u64().unwrap())));
    }

    let multi_a = raw_labels(&labels, "task_result_name", "S15MultiA");
    let multi_b = raw_labels(&labels, "task_result_name", "S15MultiB");
    assert_eq!(multi_a.len(), 1);
    assert_eq!(multi_b.len(), 1);
    assert_eq!(multi_a[0]["association"]["linked"], false);
    assert_eq!(multi_b[0]["association"]["linked"], false);

    let error = raw_labels(&labels, "task_result_name", "S15FailedError")[0];
    assert_eq!(error["result_context"], "error_result");
    assert_eq!(error["association"]["linked"], false);
    let failed = raw_labels(&labels, "task_result_name", "S15FailedTag")[0];
    assert_eq!(failed["result_status"], "failed");
    assert_eq!(failed["result_context"], "failed_result");
    assert_eq!(raw_labels(&labels, "task_result_name", "S15Preflight")[0]["result_context"], "failed_result");
    assert_eq!(raw_labels(&labels, "task_result_name", "S15Wait")[0]["result_context"], "non_task_tool_result");
    assert_eq!(raw_labels(&labels, "task_result_name", "S15Orphan")[0]["result_context"], "orphan_task_result");
    assert_eq!(
        raw_labels(&labels, "task_result_name", "S15AmbiguousResult")[0]["result_context"],
        "ambiguous_task_call_id_in_journal"
    );
    assert!(raw_labels(&labels, "task_call_name", "S15ProseOnly").is_empty());
    assert!(raw_labels(&labels, "task_result_name", "S15ProseOnly").is_empty());
    assert!(raw_labels(&labels, "task_call_name", "header-only").is_empty());
    assert!(raw_labels(&labels, "task_result_name", "header-only").is_empty());

    let grammar_label = raw_labels(&labels, "task_call_name", "S15T1Agent1");
    assert_eq!(grammar_label.len(), 1);
    assert!(raw_labels(&labels, "task_result_name", "S15T1Agent1").len() >= 1);
    for row in &grammar_label {
        assert_eq!(row["association"]["linked"], false);
    }
    assert!(!contains_key(&labels, "project"));
    assert!(!contains_key(&labels, "task"));
    assert!(!contains_key(&labels, "attempt"));
    assert!(!contains_key(&labels, "assigned"));
    assert!(!contains_key(&labels, "child_session_id"));
    assert!(!contains_key(&labels, "parent_session_id"));
    assert!(!contains_key(&labels, "parentSession"));
    assert!(!labels.to_string().contains("CANARY_LABEL"));
    assert!(!labels.to_string().contains("SYNTHETIC_SECRET"));
    assert!(!labels.to_string().contains("CANARY_SESSION"));
    assert!(!labels.to_string().contains("synthetic task prompt"));
    assert!(!labels.to_string().contains("unrelated S15Repeat mention"));
    assert!(!labels
        .to_string()
        .contains(fixture.cli.cwd.to_string_lossy().as_ref()));
    for row in labels["occurrences"].as_array().unwrap() {
        assert_eq!(row["evidence"]["provider"], "omp");
        assert_eq!(row["evidence"]["generation"], fixture.generation);
    }

    let reopened = reopen(&fixture, "labels.json", &fixture.generation);
    assert!(reopened.status.success(), "{}", text(&reopened));
    let reopened_report = report(&reopened);
    assert_eq!(reopened_report["status"], "verified");
    assert!(reopened_report["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["status"] == "verified_metadata_only"));

    let scoped = fixture.cli.run_words(&[
        "adapter",
        "omp-stock",
        "labels",
        "--session",
        "prose-only-session",
        "--index",
        &fixture.index,
        "--generation",
        &fixture.generation,
        "--json",
    ]);
    assert!(scoped.status.success(), "{}", text(&scoped));
    let scoped_report = report(&scoped);
    assert_eq!(scoped_report["status"], "missing");
    assert_eq!(scoped_report["scope"]["file_ids"].as_array().unwrap().len(), 1);
    assert!(raw_labels(&scoped_report, "task_result_name", "S15ProseOnly").is_empty());

    let (_, parent_session_report) =
        label_scan(&fixture, &["--session", "parent-a"], "parent-labels.json");
    assert_eq!(parent_session_report["scope"]["file_ids"].as_array().unwrap().len(), 1);
    let parent_session_reopened = reopen(&fixture, "parent-labels.json", &fixture.generation);
    assert!(parent_session_reopened.status.success(), "{}", text(&parent_session_reopened));
    assert_eq!(report(&parent_session_reopened)["status"], "verified");

    let parent_a_file_id = raw_labels(&labels, "task_call_name", "S15Publish")[0]["evidence"]
        ["file_id"]
        .as_u64()
        .unwrap();
    let parent_a_file_arg = parent_a_file_id.to_string();
    let (_, file_scoped_report) =
        label_scan(&fixture, &["--file", &parent_a_file_arg], "file-labels.json");
    assert_eq!(file_scoped_report["scope"]["file_ids"], json!([parent_a_file_id]));
    assert_eq!(
        raw_labels(&file_scoped_report, "task_call_name", "S15Publish").len(),
        2
    );
    assert!(filename_ids(&file_scoped_report, "S15Publish").is_empty());
    for row in raw_labels(&file_scoped_report, "task_call_name", "S15Publish") {
        assert_eq!(row["association"]["candidate_file_ids"], json!([]));
        assert_eq!(row["association"]["linked"], false);
    }
    let file_reopened = reopen(&fixture, "file-labels.json", &fixture.generation);
    assert!(file_reopened.status.success(), "{}", text(&file_reopened));
    assert_eq!(report(&file_reopened)["status"], "verified");

    let resolve = fixture.cli.run_words(&[
        "resolve",
        "task:TASK-77",
        "--project",
        "SYN-PROJECT",
        "--index",
        &fixture.index,
        "--json",
    ]);
    assert!(resolve.status.success(), "{}", text(&resolve));
    let resolve_report = report(&resolve);
    assert_eq!(resolve_report["status"], "assigned");
    assert_eq!(resolve_report["signals"]["dispatch_layer"]["unique_joins"], 1);
    assert!(has_string(&resolve_report, "TASK-77"));

    let legacy_naming_after = fixture.cli.run(&[
        "audit".into(),
        "naming".into(),
        "--index".into(),
        fixture.index.clone(),
        "--json".into(),
    ]);
    let legacy_adapter_after = fixture.cli.run_words(&[
        "adapter",
        "omp-stock",
        "--all",
        "--index",
        &fixture.index,
        "--json",
    ]);
    assert_eq!(legacy_naming_before.stdout, legacy_naming_after.stdout);
    assert_eq!(legacy_naming_before.stderr, legacy_naming_after.stderr);
    assert_eq!(legacy_adapter_before.stdout, legacy_adapter_after.stdout);
    assert_eq!(legacy_adapter_before.stderr, legacy_adapter_after.stderr);
    assert_eq!(address_before, fs::read(&fixture.address_path).unwrap());
    assert_eq!(pointer_before, fs::read(&pointer_path).unwrap());

    let direct_address = fixture.cli.cwd.join("legacy-address.ase.index");
    fs::copy(&fixture.address_path, &direct_address).unwrap();
    let legacy_direct = fixture.cli.run(&[
        "audit".into(),
        "naming".into(),
        "--index".into(),
        direct_address.to_string_lossy().into_owned(),
        "--json".into(),
    ]);
    assert!(legacy_direct.status.success(), "{}", text(&legacy_direct));
    let label_direct = fixture.cli.run(&[
        "adapter".into(),
        "omp-stock".into(),
        "labels".into(),
        "--all".into(),
        "--index".into(),
        direct_address.to_string_lossy().into_owned(),
        "--generation".into(),
        fixture.generation.clone(),
        "--json".into(),
    ]);
    assert_eq!(label_direct.status.code(), Some(2));
}

#[test]
fn test_label_reopen_pins_generation_selector_and_raw_bytes() {
    let fixture = fixture("adapter-label-reopen");
    let (_, labels) = label_scan(&fixture, &["--all"], "labels.json");
    let wrong_pin_args = vec![
        "adapter".to_string(),
        "omp-stock".to_string(),
        "labels".to_string(),
        "--reopen".to_string(),
        "labels.json".to_string(),
        "--index".to_string(),
        fixture.index.clone(),
        "--generation".to_string(),
        "wrong-generation".to_string(),
        "--json".to_string(),
    ];
    let original_parent = fs::read(&fixture.parent_a).unwrap();
    fs::remove_file(&fixture.parent_a).unwrap();
    let wrong_pin = fixture.cli.run(&wrong_pin_args);
    fs::write(&fixture.parent_a, &original_parent).unwrap();
    assert_eq!(wrong_pin.status.code(), Some(4));
    assert_eq!(report(&wrong_pin)["status"], "generation_mismatch");
    assert!(report(&wrong_pin)["note"]
        .as_str()
        .unwrap()
        .contains("before reading raw"));

    let good = reopen(&fixture, "labels.json", &fixture.generation);
    assert!(good.status.success(), "{}", text(&good));
    assert_eq!(report(&good)["status"], "verified");

    let mut bad_selector = labels.clone();
    let selector_row = bad_selector["occurrences"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["source_kind"] == "task_result_name")
        .unwrap();
    selector_row["evidence"]["selector"] = json!("child-label-sel-v1|unknown-field");
    fs::write(
        fixture.cli.cwd.join("bad-selector.json"),
        serde_json::to_vec(&bad_selector).unwrap(),
    )
    .unwrap();
    let unsupported = reopen(&fixture, "bad-selector.json", &fixture.generation);
    assert_eq!(unsupported.status.code(), Some(4));
    assert_eq!(report(&unsupported)["status"], "unsupported");

    let mut missing_selector = labels.clone();
    missing_selector["occurrences"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["source_kind"] == "task_result_name")
        .unwrap()["evidence"]
        .as_object_mut()
        .unwrap()
        .remove("selector");
    fs::write(
        fixture.cli.cwd.join("missing-selector.json"),
        serde_json::to_vec(&missing_selector).unwrap(),
    )
    .unwrap();
    let unsupported_missing = reopen(&fixture, "missing-selector.json", &fixture.generation);
    assert_eq!(unsupported_missing.status.code(), Some(4));
    assert_eq!(report(&unsupported_missing)["status"], "unsupported");

    let mut expanded_scope = labels.clone();
    expanded_scope["scope"]["selection"] = json!("file");
    expanded_scope["scope"]["file_id"] = labels["scope"]["file_ids"][0].clone();
    fs::write(
        fixture.cli.cwd.join("expanded-scope.json"),
        serde_json::to_vec(&expanded_scope).unwrap(),
    )
    .unwrap();
    let unsupported_scope = reopen(&fixture, "expanded-scope.json", &fixture.generation);
    assert_eq!(unsupported_scope.status.code(), Some(4));
    assert_eq!(report(&unsupported_scope)["status"], "unsupported");
    assert_eq!(
        report(&unsupported_scope)["reason"],
        "scope_selection_fields_mismatch"
    );

    let changed = String::from_utf8(original_parent.clone())
        .unwrap()
        .replace("Spawned agent `S15Publish`", "Spawned agent `S15Changed`");
    fs::write(&fixture.parent_a, changed).unwrap();
    let stale = reopen(&fixture, "labels.json", &fixture.generation);
    assert_eq!(stale.status.code(), Some(4));
    let stale_report = report(&stale);
    assert_eq!(stale_report["status"], "stale");
    assert!(stale_report["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["status"] == "stale"));

    let republish = vec![
        "index".to_string(),
        "--layer".to_string(),
        "all".to_string(),
        "--omp-root".to_string(),
        fixture.root_a.to_string_lossy().into_owned(),
        "--omp-root".to_string(),
        fixture.root_b.to_string_lossy().into_owned(),
        "--codex-root".to_string(),
        fixture.codex_root.to_string_lossy().into_owned(),
        "--index".to_string(),
        fixture.index.clone(),
        "--json".to_string(),
    ];
    let republished = fixture.cli.run(&republish);
    assert!(republished.status.success(), "{}", text(&republished));
    let active = report(&republished)["publication"]["generation"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(active, fixture.generation);
    let old_artifact = reopen(&fixture, "labels.json", &active);
    assert_eq!(old_artifact.status.code(), Some(4));
    assert_eq!(report(&old_artifact)["status"], "generation_mismatch");
    assert_eq!(report(&old_artifact)["generation"], fixture.generation);
    assert_eq!(report(&old_artifact)["active_generation"], active);
}
