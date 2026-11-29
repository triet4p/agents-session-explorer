//! Synthetic contract tests for pinned session-tree analytics.
//!
//! Every number below is an oracle for the small in-file fixture, not a claim
//! about a real corpus or an invoice.

use ase_work::{
    build_tree_report, project_bytes, reopen_tree, sha256_hex, source_id, tree_reconciled,
    tree_session_key,
    JournalAnalytics, ProjectOptions, TreeEvidenceRef, TreeLinkStatus, TreeParent, TreeSession,
    Window, TREE_RULE, TREE_VERSION,
};
use serde_json::json;
use std::collections::BTreeMap;

const GEN: &str = "gen-tree";
const EPS: f64 = 1e-9;

fn head(id: &str, parent: Option<&str>, ts: &str) -> String {
    let mut header = json!({
        "type": "session", "version": 3, "id": id, "timestamp": ts,
        "cwd": "C:\\SYNTHETIC\\tree", "title": "synthetic tree fixture"
    });
    if let Some(parent) = parent {
        header["parentSession"] = json!(parent);
    }
    format!("{header}\n")
}

fn user(id: &str, parent: Option<&str>, ts: &str) -> String {
    let mut entry = json!({
        "type": "message", "id": id, "timestamp": ts,
        "message": {"role": "user", "content": [{"type": "text", "text": "synthetic"}]}
    });
    if let Some(parent) = parent {
        entry["parentId"] = json!(parent);
    }
    format!("{entry}\n")
}

/// One assistant usage turn. `usage` false omits the whole object; `cost` None
/// omits only `usage.cost.total`, leaving a turn with a missing amount.
#[allow(clippy::too_many_arguments)]
fn turn(
    id: &str,
    parent: &str,
    entry_ts: &str,
    cost: Option<f64>,
    clock: Option<(i64, i64)>,
    duration: Option<f64>,
    usage: bool,
) -> String {
    let mut message = json!({
        "role": "assistant", "model": "synthetic-tree", "stopReason": "stop",
        "content": [{"type": "text", "text": "synthetic"}]
    });
    if let Some((start, end)) = clock {
        message["timestamp"] = json!(start);
        message["completedAt"] = json!(end);
    }
    if let Some(duration) = duration {
        message["duration"] = json!(duration);
    }
    if usage {
        let mut cost_obj = json!({"input": 1, "output": 1});
        if let Some(cost) = cost {
            cost_obj["total"] = json!(cost);
        }
        message["usage"] = json!({
            "input": 1, "output": 1, "totalTokens": 2, "cost": cost_obj
        });
    }
    let entry = json!({
        "type": "message", "id": id, "parentId": parent, "timestamp": entry_ts,
        "message": message
    });
    format!("{entry}\n")
}

fn analytics(name: &str, bytes: &[u8], window: Option<Window>) -> JournalAnalytics {
    let sha = sha256_hex(bytes);
    let id = source_id(name);
    let options = ProjectOptions {
        file_id: 0,
        path: name,
        source_id: &id,
        generation: GEN,
        sha256: &sha,
        event_base: 0,
        explicit_leaf: None,
        window,
    };
    let projection = project_bytes(&options, bytes).expect("synthetic journal projects");
    JournalAnalytics::new(projection, Some("synthetic".to_string()))
}

fn evidence(role: &str, key: &str) -> TreeEvidenceRef {
    TreeEvidenceRef {
        role: role.to_string(),
        session_key: key.to_string(),
        file_id: 0,
        span: None,
        generation: GEN.to_string(),
        verified: true,
    }
}

fn verified_parent(key: &str, child: &str) -> TreeParent {
    TreeParent::verified(
        key,
        vec![evidence("declaration", child), evidence("target", key)],
    )
}

/// Root: two shared-prefix turns, three active-branch turns, seven abandoned
/// turns. Child: eleven priced turns, one explicit zero, one missing amount.
/// Oracle cost: leaf 16, all 23, outside leaf 7; overlap clock union 20.
fn fixture(window: Option<Window>) -> (Vec<TreeSession>, BTreeMap<String, Vec<u8>>) {
    let mut root = head("tree-root", None, "2026-10-02T00:00:00.000Z");
    root.push_str(&user("u1", None, "2026-10-02T00:00:01.000Z"));
    root.push_str(&turn(
        "shared-prefix-1", "u1", "2026-10-02T00:00:02.000Z",
        Some(1.0), Some((0, 10)), Some(100.0), true,
    ));
    root.push_str(&turn(
        "shared-prefix-2", "shared-prefix-1", "2026-10-02T00:00:03.000Z",
        Some(1.0), Some((5, 15)), Some(100.0), true,
    ));
    let mut previous = "shared-prefix-2".to_string();
    for index in 1..=7 {
        let id = format!("abandoned-{index}");
        let entry = format!("2026-10-02T00:00:{:02}.000Z", index + 3);
        let clock = (index == 1).then_some((15, 20));
        root.push_str(&turn(
            &id, &previous, &entry, Some(1.0), clock, Some(100.0), true,
        ));
        previous = id;
    }
    let mut previous = "shared-prefix-2".to_string();
    for index in 1..=3 {
        let id = format!("active-{index}");
        let entry = format!("2026-10-02T00:00:{:02}.000Z", index + 10);
        root.push_str(&turn(
            &id, &previous, &entry, Some(1.0), None, Some(100.0), true,
        ));
        previous = id;
    }

    let mut child = head("tree-child", Some("tree-root"), "2026-10-02T00:00:00.000Z");
    child.push_str(&user("cu1", None, "2026-10-02T00:00:01.000Z"));
    let mut previous = "cu1".to_string();
    for index in 1..=11 {
        // The first child turn deliberately reuses a root entry id.
        let id = if index == 1 {
            "shared-prefix-1".to_string()
        } else {
            format!("child-{index}")
        };
        let entry = format!("2026-10-02T00:00:{:02}.000Z", index + 2);
        let clock = match index {
            1 => Some((5, 12)),
            2 => Some((0, 10)),
            _ => None,
        };
        child.push_str(&turn(
            &id, &previous, &entry, Some(1.0), clock, Some(100.0), true,
        ));
        previous = id;
    }
    child.push_str(&turn(
        "child-zero", &previous, "2026-10-02T00:00:15.000Z",
        Some(0.0), Some((30, 25)), Some(100.0), true,
    ));
    child.push_str(&turn(
        "child-missing", "child-zero", "2026-10-02T00:00:16.000Z",
        None, None, Some(100.0), true,
    ));

    let root_bytes = root.into_bytes();
    let child_bytes = child.into_bytes();
    let root_session = TreeSession::new("omp:0", analytics("root.jsonl", &root_bytes, window))
        .with_root(true, Some(evidence("root_header", "omp:0")));
    let child_session = TreeSession::new("omp:1", analytics("child.jsonl", &child_bytes, window))
        .with_parent(verified_parent("omp:0", "omp:1"));
    let mut raws = BTreeMap::new();
    raws.insert(source_id("root.jsonl"), root_bytes);
    raws.insert(source_id("child.jsonl"), child_bytes);
    (vec![root_session, child_session], raws)
}

#[test]
fn test_tree_totals_match_fixture_oracle_and_reconcile() {
    let (sessions, _) = fixture(None);
    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");

    assert_eq!(report.rule, TREE_RULE);
    assert_eq!(report.rule_version, TREE_VERSION);
    assert_eq!(tree_session_key("omp", 0), "omp:0");
    assert_eq!(report.rows.len(), 2);
    assert_eq!(report.rows[0].relation, "root");
    assert_eq!(report.rows[1].parent_key.as_deref(), Some("omp:0"));
    assert!(report.complete);
    assert_eq!(report.basis, "evidence_backed_subset");

    assert!((report.totals.leaf.cost_usd - 16.0).abs() < EPS);
    assert!((report.totals.all.cost_usd - 23.0).abs() < EPS);
    assert!((report.totals.outside_leaf.cost_usd - 7.0).abs() < EPS);
    assert_eq!(report.totals.leaf.coverage.turns, 18);
    assert_eq!(report.totals.all.coverage.turns, 25);
    assert_eq!(report.totals.outside_leaf.coverage.turns, 7);
    assert!(tree_reconciled(&report));

    // A stored zero is present in coverage; a missing amount is not.
    assert_eq!(report.totals.all.coverage.cost_present, 24);
    assert_eq!(
        report.totals.all.coverage.turns - report.totals.all.coverage.cost_present,
        1
    );
    assert_eq!(report.totals.all.coverage.clock_invalid, 1);
    assert_eq!(report.totals.all.clock_union_ms, 20);
    let per_session_union: u64 = report.rows.iter().map(|row| row.totals.all.clock_union_ms).sum();
    assert!(per_session_union > report.totals.all.clock_union_ms);
    assert_eq!(report.totals.all.duration_ms, 2500.0);
    assert_eq!(report.rows[0].totals.all.cost_usd, 12.0);
    assert_eq!(report.rows[1].totals.all.cost_usd, 11.0);
    assert_eq!(report.evidence.turns.len(), 25);
    assert!(report.evidence.header_refs.iter().all(|item| item.verified));
}

#[test]
fn test_shared_entry_id_counts_in_both_sessions_without_merging_turns() {
    let (sessions, _) = fixture(None);
    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    let shared: Vec<_> = report
        .evidence
        .turns
        .iter()
        .filter(|item| item.entry_id == "shared-prefix-1")
        .collect();
    assert_eq!(shared.len(), 2);
    assert_ne!(shared[0].session_key, shared[1].session_key);
    assert!((report.totals.all.cost_usd - 23.0).abs() < EPS);
}

#[test]
fn test_out_of_scope_and_duplicate_edges_are_excluded_without_changing_totals() {
    let (mut sessions, _) = fixture(None);
    let duplicate = sessions[1].parents[0].clone();
    sessions[1].parents.push(duplicate);

    let mut outside = head("tree-outside", Some("tree-root"), "2026-10-02T00:00:00.000Z");
    outside.push_str(&user("ou1", None, "2026-10-02T00:00:01.000Z"));
    outside.push_str(&turn(
        "outside-1", "ou1", "2026-10-02T00:00:02.000Z",
        Some(99.0), None, Some(100.0), true,
    ));
    let bytes = outside.into_bytes();
    let out_session = TreeSession::new("omp:2", analytics("outside.jsonl", &bytes, None))
        .with_parent(verified_parent("omp:0", "omp:2"))
        .out_of_scope();
    sessions.push(out_session);

    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    assert_eq!(report.rows.len(), 2);
    assert!((report.totals.all.cost_usd - 23.0).abs() < EPS);
    assert!(report.exclusions.iter().any(|item| item.reason == "out_of_scope"
        && item.session_key == "omp:2"));
    assert!(report
        .exclusions
        .iter()
        .any(|item| item.reason == "duplicate_reachability" && item.session_key == "omp:1"));
    assert!(!report.complete);
}

#[test]
fn test_unverified_and_non_selecting_edges_report_reasons() {
    let mut root = head("tree-root", None, "2026-10-02T00:00:00.000Z");
    root.push_str(&user("u1", None, "2026-10-02T00:00:01.000Z"));
    root.push_str(&turn(
        "root-1", "u1", "2026-10-02T00:00:02.000Z",
        Some(1.0), None, Some(10.0), true,
    ));
    let root_bytes = root.into_bytes();
    let mut sessions = vec![
        TreeSession::new("omp:0", analytics("root.jsonl", &root_bytes, None)).with_root(true, None),
    ];

    let cases = [
        ("omp:1", TreeLinkStatus::UnlinkedAbsent),
        ("omp:2", TreeLinkStatus::UnlinkedAmbiguous),
        ("omp:3", TreeLinkStatus::Stale),
    ];
    for (key, status) in cases {
        let mut child = head(key, Some("tree-root"), "2026-10-02T00:00:00.000Z");
        child.push_str(&user("u", None, "2026-10-02T00:00:01.000Z"));
        child.push_str(&turn(
            "child-1", "u", "2026-10-02T00:00:02.000Z",
            Some(5.0), None, Some(10.0), true,
        ));
        let bytes = child.into_bytes();
        sessions.push(
            TreeSession::new(key, analytics(key, &bytes, None)).with_parent(TreeParent::rejected(
                "omp:0",
                status,
                vec![evidence("declaration", key)],
            )),
        );
    }
    let self_bytes = root_bytes.clone();
    sessions.push(
        TreeSession::new("omp:4", analytics("self.jsonl", &self_bytes, None)).with_parent(
            TreeParent::rejected("omp:4", TreeLinkStatus::UnlinkedSelf, Vec::new()),
        ),
    );

    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    assert_eq!(report.rows.len(), 1);
    assert!((report.totals.all.cost_usd - 1.0).abs() < EPS);
    for reason in ["unresolved", "ambiguous", "stale"] {
        assert!(report.exclusions.iter().any(|item| item.reason == reason));
    }
    assert!(report
        .exclusions
        .iter()
        .any(|item| item.reason == "self" && item.session_key == "omp:4"));
    assert!(report.rejected_edges.len() >= 4);
    assert!(!report.complete);
}

#[test]
fn test_cycle_back_edge_is_excluded_without_revisiting_root() {
    let (mut sessions, _) = fixture(None);
    sessions[0] = sessions[0]
        .clone()
        .with_parent(verified_parent("omp:1", "omp:0"));
    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    assert!(report
        .exclusions
        .iter()
        .any(|item| item.reason == "cycle" && item.session_key == "omp:0"));
    assert_eq!(report.rows.len(), 2);
    assert!(!report.complete);
}

#[test]
fn test_clock_union_uses_half_open_intervals_and_ignores_bad_endpoints() {
    let mut journal = head("clock", None, "2026-10-02T00:00:00.000Z");
    journal.push_str(&user("u1", None, "2026-10-02T00:00:01.000Z"));
    journal.push_str(&turn(
        "a", "u1", "2026-10-02T00:00:02.000Z",
        Some(1.0), Some((0, 10)), None, true,
    ));
    journal.push_str(&turn(
        "b", "a", "2026-10-02T00:00:03.000Z",
        Some(1.0), Some((5, 15)), None, true,
    ));
    journal.push_str(&turn(
        "c", "b", "2026-10-02T00:00:04.000Z",
        Some(1.0), Some((15, 20)), None, true,
    ));
    journal.push_str(&turn(
        "bad", "c", "2026-10-02T00:00:05.000Z",
        Some(1.0), Some((30, 25)), None, true,
    ));
    journal.push_str(&turn(
        "missing", "bad", "2026-10-02T00:00:06.000Z",
        Some(1.0), None, None, true,
    ));
    let bytes = journal.into_bytes();
    let sessions = vec![
        TreeSession::new("omp:0", analytics("clock.jsonl", &bytes, None)).with_root(true, None),
    ];
    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    assert_eq!(report.totals.all.clock_union_ms, 20);
    assert_eq!(report.totals.all.coverage.clock_present, 3);
    assert_eq!(report.totals.all.coverage.clock_invalid, 1);
    assert_eq!(report.totals.all.duration_ms, 0.0);
}

#[test]
fn test_missing_amounts_are_coverage_not_a_zero_cost_claim() {
    let mut journal = head("gaps", None, "2026-10-02T00:00:00.000Z");
    journal.push_str(&user("u1", None, "2026-10-02T00:00:01.000Z"));
    for index in 1..=3 {
        journal.push_str(&turn(
            &format!("turn-{index}"), "u1", "2026-10-02T00:00:02.000Z",
            None, None, None, true,
        ));
    }
    let bytes = journal.into_bytes();
    let sessions = vec![
        TreeSession::new("omp:0", analytics("gaps.jsonl", &bytes, None)).with_root(true, None),
    ];
    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    assert_eq!(report.totals.all.coverage.turns, 3);
    assert_eq!(report.totals.all.coverage.cost_present, 0);
    assert_eq!(report.totals.all.cost_usd, 0.0);
    assert!(report.contract.missing_value_policy.contains("never zero-filled"));
    assert!(tree_reconciled(&report));
}

#[test]
fn test_period_totals_are_half_open_on_message_timestamp() {
    let window = Window { start_ms: 10, end_ms: 20 };
    let mut journal = head("period", None, "2026-10-02T00:00:00.000Z");
    journal.push_str(&user("u1", None, "2026-10-02T00:00:01.000Z"));
    journal.push_str(&turn(
        "inside", "u1", "2026-10-02T00:00:02.000Z",
        Some(1.0), Some((10, 11)), None, true,
    ));
    journal.push_str(&turn(
        "at-end", "inside", "2026-10-02T00:00:03.000Z",
        Some(2.0), Some((20, 21)), None, true,
    ));
    journal.push_str(&turn(
        "no-ts", "at-end", "2026-10-02T00:00:04.000Z",
        Some(4.0), None, None, true,
    ));
    let bytes = journal.into_bytes();
    let sessions = vec![
        TreeSession::new("omp:0", analytics("period.jsonl", &bytes, Some(window)))
            .with_root(true, None),
    ];
    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    let period = report.period.expect("scoped report carries period totals");
    assert_eq!(report.window.as_ref().expect("window").bounds, "half-open");
    assert_eq!(report.period_field, "message.timestamp");
    assert_eq!(period.all.turns, 1);
    assert_eq!(period.all.cost_usd, 1.0);
    assert_eq!(period.leaf.turns, 1);
    assert_eq!(report.totals.all.coverage.turns, 3);
}

#[test]
fn test_wrong_pin_is_refused_before_any_turn_is_counted() {
    let (sessions, _) = fixture(None);
    let wrong_projection = build_tree_report(&sessions, "omp:0", "other-generation")
        .expect_err("wrong generation is refused");
    assert!(wrong_projection.to_string().contains("generation_mismatch"));
    let mut stale_evidence = sessions.clone();
    let mut bad = evidence("declaration", "omp:1");
    bad.generation = "other-generation".to_string();
    stale_evidence[1].parents[0].evidence = vec![bad];
    let wrong_evidence = build_tree_report(&stale_evidence, "omp:0", GEN)
        .expect_err("evidence pin is checked too");
    assert!(wrong_evidence.to_string().contains("generation_mismatch"));
}

#[test]
fn test_reopen_detects_tampered_turn_bytes_and_missing_source() {
    let (sessions, raws) = fixture(None);
    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    let ok = reopen_tree(&sessions, &report, &raws, GEN);
    assert_eq!(ok.status, "verified");
    assert_eq!(ok.sources.len(), 2);
    assert!(ok.sources.iter().all(|item| item.runtime_checked == item.runtime_verified));
    let child_source = source_id("child.jsonl");
    let text = String::from_utf8(raws[&child_source].clone()).expect("synthetic utf8");
    let needle = "\"total\":1.0";
    let position = text.find(needle).expect("stored amount present");
    let mut bytes = text.into_bytes();
    bytes.splice(
        position..position + needle.len(),
        "\"total\":9.9".as_bytes().iter().copied(),
    );
    let mut tampered = raws.clone();
    tampered.insert(child_source.clone(), bytes.clone());
    let stale = reopen_tree(&sessions, &report, &tampered, GEN);
    assert_eq!(stale.status, "stale");
    assert!(stale.errors.iter().any(|error| error.contains("digest_mismatch")));

    // Advancing the pin's file digest does not repair an old projected amount:
    // the changed line must still be detected as a runtime mismatch.
    let mut advanced = sessions.clone();
    advanced[1].analytics.projection.sha256 = sha256_hex(&bytes);
    let changed_value = reopen_tree(&advanced, &report, &tampered, GEN);
    assert_eq!(changed_value.status, "stale");
    assert!(changed_value.errors.iter().any(|error| error.contains("runtime_mismatch")
        || error.contains("digest_mismatch:line")));
    let mut missing = raws.clone();
    missing.remove(&child_source);
    let absent = reopen_tree(&sessions, &report, &missing, GEN);
    assert_eq!(absent.status, "stale");
    assert!(absent.errors.iter().any(|error| error.contains("source_missing")));
    let wrong_pin = reopen_tree(&sessions, &report, &raws, "other-generation");
    assert_eq!(wrong_pin.status, "stale");
    assert!(wrong_pin.errors.iter().any(|error| error.contains("generation_mismatch")));
}

#[test]
fn test_unverified_root_stays_partial_and_each_row_keeps_its_own_leaf() {
    let (mut sessions, _) = fixture(None);
    sessions[0] = sessions[0].clone().with_root(false, None);
    let report = build_tree_report(&sessions, "omp:0", GEN).expect("fixture builds");
    assert!(!report.root.verified);
    assert!(!report.complete);
    assert!(report.completeness_reasons.iter().any(|item| item == "root_unverified"));
    assert_ne!(report.rows[0].leaf_entry_id, report.rows[1].leaf_entry_id);
    assert!((report.totals.all.cost_usd - 23.0).abs() < EPS);
}
