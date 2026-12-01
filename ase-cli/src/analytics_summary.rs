//! Bounded, source-path-free project analytics summaries.
//!
//! The summary is an opt-in view over the already selected indexed journals;
//! it does not discover sources or infer task membership from labels.

use crate::adapter_label_schema::LabelOccurrence;
use crate::adapter_labels::{self, LabelScan};
use crate::chain_root::root_verification;
use crate::index_scope::IndexedJournals;
use crate::journal_projection::{ProjectedWork, SelectedWork, WorkFile};
use crate::cli_option::{has, opt};
use ase_core::{err, Result};
use ase_index::{FsRawStore, Index};
use ase_work::{JournalProjection, RuntimeTurn, Window, COST_FIELD, PERIOD_FIELD};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

const SUMMARY_SCHEMA: &str = "project-analytics-summary-v1";
const SUMMARY_RULE: &str = "project-analytics-summary";
const DEFAULT_LIMIT: usize = 5;
const MAX_LIMIT: usize = 20;

pub(crate) fn parse_limit(args: &[String]) -> Result<usize> {
    if !has(args, "--summary-limit") {
        return Ok(DEFAULT_LIMIT);
    }
    let value = opt(args, "--summary-limit")
        .ok_or_else(|| err("--summary-limit needs N"))?;
    let limit = value
        .parse::<usize>()
        .map_err(|_| err("--summary-limit must be an integer from 1 to 20"))?;
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(err("--summary-limit must be an integer from 1 to 20"));
    }
    Ok(limit)
}

#[derive(Clone)]
struct FileIdentity {
    project: String,
    project_id: String,
    source_id: String,
}

#[derive(Clone)]
struct CostMetrics {
    turns: u64,
    known: u64,
    missing: u64,
    total_usd: f64,
    missing_timestamp: u64,
    outside_window: u64,
}

#[derive(Clone)]
struct FailureMetrics {
    active_leaf_turns: u64,
    failed_turns: u64,
    completed_turns: u64,
    unknown_turns: u64,
    latest_failed_ms: Option<i64>,
}

#[derive(Clone)]
struct RootSummary {
    project: String,
    project_id: String,
    source_id: String,
    file_id: u32,
    session_id: Option<String>,
    header_status: String,
    header_verified: bool,
    header_unique: bool,
    header_timestamp: Option<String>,
    navigation: Value,
    cost: CostMetrics,
    failures: FailureMetrics,
}

fn empty_label_scan() -> LabelScan {
    LabelScan {
        status: "unavailable".to_string(),
        reason: Some("published_generation_required".to_string()),
        occurrences: Vec::new(),
        diagnostics: Vec::new(),
    }
}

fn header_navigation(
    idx: &Index,
    store: &FsRawStore,
    file_id: u32,
    header_session_id: Option<&str>,
    index_label: &str,
    generation: &str,
    published: bool,
) -> Result<(Option<String>, String, bool, bool, Value)> {
    let Some(session_id) = header_session_id.filter(|id| !id.is_empty()) else {
        return Ok((
            None,
            "header_id_missing".to_string(),
            false,
            false,
            json!({"status": "refused", "reason": "session_id_missing"}),
        ));
    };

    let matches = idx.sessions_with_id(session_id);
    let mut local_matches = Vec::new();
    for session_idx in &matches {
        if idx.session(*session_idx)?.file() == file_id {
            local_matches.push(*session_idx);
        }
    }
    if local_matches.len() != 1 {
        let reason = if local_matches.is_empty() {
            "session_not_indexed"
        } else {
            "session_id_ambiguous_in_file"
        };
        return Ok((
            None,
            reason.to_string(),
            false,
            false,
            json!({"status": "refused", "reason": reason}),
        ));
    }

    let verdict = root_verification(idx, store, local_matches[0])?;
    let header = &verdict["header"];
    let hash_match = header["hash_match"].as_bool().unwrap_or(false);
    let id_match = header["id_match"].as_bool().unwrap_or(false);
    let id_source = verdict["session_id_source"].as_str().unwrap_or("");
    let identity_verified = hash_match && id_match && id_source == "header";
    let globally_unique = matches.len() == 1;
    let header_status = verdict["status"]
        .as_str()
        .unwrap_or("unverified")
        .to_string();
    let session_id = (identity_verified && globally_unique).then(|| session_id.to_string());

    let navigation = if !identity_verified {
        json!({
            "status": "refused",
            "reason": verdict["reason"].as_str().unwrap_or("session_header_unverified")
        })
    } else if !globally_unique {
        json!({"status": "refused", "reason": "session_id_ambiguous"})
    } else if !published {
        json!({"status": "unavailable", "reason": "published_generation_required"})
    } else {
        json!({
            "status": "ready",
            "kind": "work_session",
            "verified": true,
            "flags": [
                "work", "session", "--session", session_id.as_deref().unwrap_or(""),
                "--index", index_label, "--generation", generation
            ]
        })
    };
    Ok((
        session_id,
        header_status,
        identity_verified,
        globally_unique,
        navigation,
    ))
}

fn period_selected(turn: &RuntimeTurn, window: Option<Window>) -> bool {
    match window {
        None => true,
        Some(window) => turn.msg_ts_ms.is_some_and(|timestamp| window.contains(timestamp)),
    }
}

fn metrics(projection: &JournalProjection, window: Option<Window>) -> (CostMetrics, FailureMetrics) {
    let outcomes: HashMap<u32, &str> = projection
        .turns
        .iter()
        .map(|turn| (turn.ordinal, turn.outcome.as_str()))
        .collect();
    let mut cost = CostMetrics {
        turns: 0,
        known: 0,
        missing: 0,
        total_usd: 0.0,
        missing_timestamp: 0,
        outside_window: 0,
    };
    let mut failures = FailureMetrics {
        active_leaf_turns: 0,
        failed_turns: 0,
        completed_turns: 0,
        unknown_turns: 0,
        latest_failed_ms: None,
    };

    for turn in &projection.runtime {
        match (window, turn.msg_ts_ms) {
            (Some(_), None) => {
                cost.missing_timestamp += 1;
                continue;
            }
            (Some(window), Some(timestamp)) if !window.contains(timestamp) => {
                cost.outside_window += 1;
                continue;
            }
            (None, None) => cost.missing_timestamp += 1,
            _ => {}
        }
        if !period_selected(turn, window) {
            continue;
        }
        cost.turns += 1;
        match turn.cost_total_usd.filter(|amount| amount.is_finite()) {
            Some(amount) => {
                cost.known += 1;
                cost.total_usd += amount;
            }
            None => cost.missing += 1,
        }

        if turn.on_active_leaf {
            failures.active_leaf_turns += 1;
            match outcomes.get(&turn.ordinal).copied().unwrap_or("unknown") {
                "failed" => {
                    failures.failed_turns += 1;
                    failures.latest_failed_ms = match (failures.latest_failed_ms, turn.msg_ts_ms) {
                        (Some(previous), Some(current)) => Some(previous.max(current)),
                        (None, Some(current)) => Some(current),
                        (previous, None) => previous,
                    };
                }
                "completed" => failures.completed_turns += 1,
                _ => failures.unknown_turns += 1,
            }
        }
    }
    (cost, failures)
}

fn stable_order(a: &RootSummary, b: &RootSummary) -> std::cmp::Ordering {
    a.project_id
        .cmp(&b.project_id)
        .then_with(|| a.source_id.cmp(&b.source_id))
        .then_with(|| a.file_id.cmp(&b.file_id))
}

fn root_item(root: &RootSummary) -> Value {
    json!({
        "project": root.project,
        "project_id": root.project_id,
        "source_id": root.source_id,
        "file_id": root.file_id,
        "session_id": root.session_id,
        "session_header": {
            "status": root.header_status,
            "verified": root.header_verified,
            "unique": root.header_unique
        },
        "navigation": root.navigation
    })
}

fn truncation_notice(shown: usize, ranked: usize, limit: usize) -> Option<String> {
    (ranked > shown).then(|| {
        if limit < MAX_LIMIT {
            format!("showing {shown} of {ranked} ranked items; raise --summary-limit up to {MAX_LIMIT}")
        } else {
            format!("showing {shown} of {ranked} ranked items; the per-list limit is capped at {MAX_LIMIT}")
        }
    })
}

fn list_page(
    candidate_count: usize,
    ranked_count: usize,
    unranked_count: usize,
    limit: usize,
    items: Vec<Value>,
) -> Value {
    let shown = items.len();
    json!({
        "candidate_count": candidate_count,
        "ranked_count": ranked_count,
        "unranked_count": unranked_count,
        "shown": shown,
        "limit": limit,
        "truncated": ranked_count > shown,
        "notice": truncation_notice(shown, ranked_count, limit),
        "items": items
    })
}

fn counts_by_reason<'a>(reasons: impl Iterator<Item = &'a str>) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for reason in reasons {
        *counts.entry(reason.to_string()).or_insert(0) += 1;
    }
    counts
}

fn scope_summary(
    scope: &Value,
    indexed: &IndexedJournals,
    layout: &ase_work::layout::Selection,
    selected: &SelectedWork,
) -> Value {
    let excluded_reasons = scope["excluded_roots"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["reason"].as_str());
    let rejected_reasons = layout.rejected.iter().map(|item| item.reason);
    json!({
        "source": scope["source"],
        "selection": scope["selection"],
        "generation_basis": scope["generation_basis"],
        "recorded_root_count": scope["recorded_roots"].as_array().map_or(0, Vec::len),
        "effective_root_count": scope["effective_roots"].as_array().map_or(0, Vec::len),
        "filter_count": scope["filter_roots"].as_array().map_or(0, Vec::len),
        "excluded_roots_by_reason": counts_by_reason(excluded_reasons),
        "environment_fallback": false,
        "index_files_omp": indexed.report["index_files_omp"],
        "index_files_in_scope": indexed.report["index_files_in_scope"],
        "index_files_outside_scope": indexed.report["index_files_outside_scope"],
        "raw_path_check": indexed.report["raw_path_check"],
        "layout": {
            "mode": layout.mode,
            "evidence": layout.evidence,
            "root_count": layout.roots.len(),
            "root_journals": layout.roots.iter().map(|root| root.root_journals).sum::<u64>(),
            "subagent_journals": layout.roots.iter().map(|root| root.child_journals).sum::<u64>(),
            "classified_files": layout.files.len(),
            "rejected_paths": layout.rejected.len(),
            "rejected_by_reason": counts_by_reason(rejected_reasons)
        },
        "selection": {
            "root_journals_scanned": selected.root_journals_scanned,
            "root_journals_selected": selected.root_journals_selected,
            "index_files_in_scope": selected.index_files_in_scope,
            "index_files_outside_scope": selected.index_files_outside_scope,
            "layout_unclassified": selected.layout_unclassified,
            "layout_orphan_children": selected.layout_orphan_children,
            "layout_rejected": selected.layout_rejected
        }
    })
}

fn label_item(
    occurrence: &LabelOccurrence,
    identity: &FileIdentity,
    index_label: &str,
    generation: &str,
    published: bool,
) -> Value {
    let evidence = &occurrence.evidence;
    let exact_locator = occurrence.status == "observed"
        && evidence.kind == "raw_event"
        && evidence.provider == "omp"
        && evidence.generation == generation
        && evidence.event.is_some()
        && !evidence.selector.is_empty();
    let navigation = if !published {
        json!({"status": "unavailable", "reason": "published_generation_required"})
    } else if occurrence.status != "observed" {
        json!({
            "status": "refused",
            "reason": occurrence.reason.as_deref().unwrap_or("label_evidence_not_current")
        })
    } else if exact_locator {
        json!({
            "status": "ready",
            "kind": "label_occurrence",
            "verified": true,
            "occurrence_id": occurrence.occurrence_id,
            "flags": [
                "adapter", "omp-stock", "labels", "--file", evidence.file_id.to_string(),
                "--index", index_label, "--generation", generation
            ]
        })
    } else {
        json!({"status": "refused", "reason": "label_locator_unavailable"})
    };
    json!({
        "project": identity.project,
        "project_id": identity.project_id,
        "source_id": identity.source_id,
        "file_id": evidence.file_id,
        "label": occurrence.label,
        "source_kind": occurrence.source_kind,
        "basis": occurrence.basis,
        "status": occurrence.status,
        "occurrence_id": occurrence.occurrence_id,
        "association_status": occurrence.association.as_ref().map(|association| association.status.as_str()),
        "association_reason": occurrence.association.as_ref().map(|association| association.reason.as_str()),
        "provenance": {
            "provider": evidence.provider,
            "generation": evidence.generation,
            "event": evidence.event,
            "selector_version": evidence.selector_version,
            "selector": evidence.selector,
            "span": evidence.span,
            "span_checksum": evidence.span_checksum,
            "line_sha256": evidence.line_sha256
        },
        "navigation": navigation
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    idx: &Index,
    store: &FsRawStore,
    generation: &str,
    index_label: &str,
    published: bool,
    scope: &Value,
    indexed: &IndexedJournals,
    layout: &ase_work::layout::Selection,
    selected: &SelectedWork,
    files: &[WorkFile],
    projected: &[ProjectedWork],
    window: Option<Window>,
    limit: usize,
    analytics_ok: bool,
) -> Result<Value> {
    if files.len() != projected.len() {
        return Err(err("analytics summary file and projection counts differ"));
    }

    let indexed_roots: HashMap<u32, &str> = indexed
        .files
        .iter()
        .map(|file| (file.file_id, file.root.as_str()))
        .collect();
    let mut identities = HashMap::with_capacity(files.len());
    for (file, item) in files.iter().zip(projected) {
        let root = indexed_roots
            .get(&file.file_id)
            .ok_or_else(|| err("analytics summary file is outside the indexed scope"))?;
        let key = format!("{root}\0{}", file.project);
        identities.insert(
            file.file_id,
            FileIdentity {
                project: file.project.clone(),
                project_id: ase_work::sha256_hex(key.as_bytes()),
                source_id: item.projection.source_id.clone(),
            },
        );
    }

    let mut roots = Vec::new();
    for (file, item) in files.iter().zip(projected) {
        if file.layout.kind != "root" {
            continue;
        }
        let identity = identities
            .get(&file.file_id)
            .ok_or_else(|| err("analytics summary root identity is unavailable"))?;
        let (session_id, header_status, header_verified, header_unique, navigation) =
            header_navigation(
                idx,
                store,
                file.file_id,
                item.projection.header.session_id.as_deref(),
                index_label,
                generation,
                published,
            )?;
        let header_timestamp = if header_verified {
            item.projection.header.timestamp.clone()
        } else {
            None
        };
        let (cost, failures) = metrics(&item.projection, window);
        roots.push(RootSummary {
            project: identity.project.clone(),
            project_id: identity.project_id.clone(),
            source_id: identity.source_id.clone(),
            file_id: file.file_id,
            session_id,
            header_status,
            header_verified,
            header_unique,
            header_timestamp,
            navigation,
            cost,
            failures,
        });
    }

    let mut recent: Vec<&RootSummary> = roots
        .iter()
        .filter(|root| root.header_timestamp.is_some())
        .collect();
    recent.sort_by(|a, b| {
        b.header_timestamp
            .cmp(&a.header_timestamp)
            .then_with(|| stable_order(a, b))
    });
    let recent_ranked = recent.len();
    let recent_items = recent
        .iter()
        .take(limit)
        .map(|root| {
            let mut item = root_item(root);
            item["timestamp"] = json!(root.header_timestamp);
            item["timestamp_basis"] = json!("session_header.timestamp");
            item
        })
        .collect::<Vec<_>>();

    let mut cost_ranked: Vec<&RootSummary> = roots
        .iter()
        .filter(|root| root.cost.known > 0)
        .collect();
    cost_ranked.sort_by(|a, b| {
        b.cost
            .total_usd
            .total_cmp(&a.cost.total_usd)
            .then_with(|| stable_order(a, b))
    });
    let cost_ranked_count = cost_ranked.len();
    let cost_items = cost_ranked
        .iter()
        .take(limit)
        .map(|root| {
            let mut item = root_item(root);
            item["cost_usd"] = json!(root.cost.total_usd);
            item["cost_coverage"] = json!({
                "known_turns": root.cost.known,
                "missing_turns": root.cost.missing,
                "turns_considered": root.cost.turns,
                "status": if root.cost.missing == 0 { "complete" } else { "partial" }
            });
            item
        })
        .collect::<Vec<_>>();

    let mut failed_ranked: Vec<&RootSummary> = roots
        .iter()
        .filter(|root| root.failures.failed_turns > 0)
        .collect();
    failed_ranked.sort_by(|a, b| {
        b.failures
            .latest_failed_ms
            .cmp(&a.failures.latest_failed_ms)
            .then_with(|| stable_order(a, b))
    });
    let failed_ranked_count = failed_ranked.len();
    let failed_items = failed_ranked
        .iter()
        .take(limit)
        .map(|root| {
            let mut item = root_item(root);
            item["failed_turns"] = json!(root.failures.failed_turns);
            item["latest_failed_timestamp"] = json!(root.failures.latest_failed_ms.map(ase_work::format_iso_ms));
            item["active_leaf_turns"] = json!(root.failures.active_leaf_turns);
            item["completed_turns"] = json!(root.failures.completed_turns);
            item["unknown_outcome_turns"] = json!(root.failures.unknown_turns);
            item
        })
        .collect::<Vec<_>>();

    let file_ids = files.iter().map(|file| file.file_id).collect::<Vec<_>>();
    let label_scan = if published {
        adapter_labels::scan_project_labels(index_label, generation, &file_ids)?
    } else {
        empty_label_scan()
    };
    let mut label_occurrences: Vec<&LabelOccurrence> = label_scan
        .occurrences
        .iter()
        .filter(|item| {
            item.evidence.kind == "raw_event"
                && item.basis == "observed"
                && matches!(item.source_kind.as_str(), "task_call_name" | "task_result_name")
        })
        .collect();
    label_occurrences.sort_by(|a, b| {
        let key_a = (
            identities.get(&a.evidence.file_id).map(|item| item.project_id.as_str()).unwrap_or(""),
            identities.get(&a.evidence.file_id).map(|item| item.source_id.as_str()).unwrap_or(""),
            a.evidence.event.unwrap_or(u32::MAX),
            a.evidence.selector.as_str(),
            a.occurrence_id.as_str(),
        );
        let key_b = (
            identities.get(&b.evidence.file_id).map(|item| item.project_id.as_str()).unwrap_or(""),
            identities.get(&b.evidence.file_id).map(|item| item.source_id.as_str()).unwrap_or(""),
            b.evidence.event.unwrap_or(u32::MAX),
            b.evidence.selector.as_str(),
            b.occurrence_id.as_str(),
        );
        key_a.cmp(&key_b)
    });
    let label_total = label_occurrences.len();
    let label_items = label_occurrences
        .iter()
        .take(limit)
        .filter_map(|occurrence| {
            identities.get(&occurrence.evidence.file_id).map(|identity| {
                label_item(occurrence, identity, index_label, generation, published)
            })
        })
        .collect::<Vec<_>>();

    let all_turns = roots.iter().map(|root| root.cost.turns).sum::<u64>();
    let known_cost_turns = roots.iter().map(|root| root.cost.known).sum::<u64>();
    let missing_cost_turns = roots.iter().map(|root| root.cost.missing).sum::<u64>();
    let cost_total_usd = (known_cost_turns > 0)
        .then(|| roots.iter().map(|root| root.cost.total_usd).sum::<f64>());
    let active_leaf_turns = roots
        .iter()
        .map(|root| root.failures.active_leaf_turns)
        .sum::<u64>();
    let failed_turns = roots
        .iter()
        .map(|root| root.failures.failed_turns)
        .sum::<u64>();
    let completed_turns = roots
        .iter()
        .map(|root| root.failures.completed_turns)
        .sum::<u64>();
    let unknown_outcome_turns = roots
        .iter()
        .map(|root| root.failures.unknown_turns)
        .sum::<u64>();
    let missing_timestamps = roots
        .iter()
        .map(|root| root.cost.missing_timestamp)
        .sum::<u64>();
    let outside_window = roots
        .iter()
        .map(|root| root.cost.outside_window)
        .sum::<u64>();
    let unranked_cost_sessions = roots.len() - cost_ranked_count;
    let unranked_failed_sessions = roots.len() - failed_ranked_count;
    let unranked_recent_sessions = roots.len() - recent_ranked;

    let diagnostics_by_status = counts_by_reason(
        label_scan
            .diagnostics
            .iter()
            .map(|item| item.status.as_str()),
    );
    let label_stale = label_occurrences
        .iter()
        .filter(|item| item.status == "stale")
        .count();
    let label_observed = label_occurrences
        .iter()
        .filter(|item| item.status == "observed")
        .count();

    let window_value = window.map(|window| {
        json!({
            "start": ase_work::format_iso_ms(window.start_ms),
            "end": ase_work::format_iso_ms(window.end_ms),
            "bounds": "[start,end)",
            "timezone": "UTC"
        })
    });
    Ok(json!({
        "command": "analytics project",
        "view": "summary",
        "schema": SUMMARY_SCHEMA,
        "status": if analytics_ok { "ok" } else { "reconciliation_failed" },
        "rule": SUMMARY_RULE,
        "rule_version": SUMMARY_SCHEMA,
        "generation": generation,
        "pin": {
            "index": index_label,
            "generation": generation,
            "publication": published
        },
        "scope": scope_summary(scope, indexed, layout, selected),
        "period": {
            "field": PERIOD_FIELD,
            "window": window_value,
            "latest_sessions_basis": "session_header.timestamp; independent of the runtime window",
            "cost_and_failure_basis": "message.timestamp; [start,end) when a window is supplied, otherwise all turns"
        },
        "cost": {
            "field": COST_FIELD,
            "unit": "USD",
            "amount": "nominal producer-stored cost; no repricing",
            "branch_mode": "all branches",
            "missing_policy": "null and excluded from the sum; never zero-filled",
            "coverage": {
                "turns_considered": all_turns,
                "known_turns": known_cost_turns,
                "missing_turns": missing_cost_turns,
                "missing_message_timestamps": missing_timestamps,
                "outside_period": outside_window,
                "known_total_usd": cost_total_usd
            }
        },
        "failed": {
            "field": "message.stopReason",
            "unit": "active-leaf assistant usage turn",
            "failed_values": ["error", "aborted", "length"],
            "completed_values": ["stop", "toolUse"],
            "unknown_policy": "other or missing outcome; no text inference",
            "coverage": {
                "active_leaf_turns": active_leaf_turns,
                "failed_turns": failed_turns,
                "completed_turns": completed_turns,
                "unknown_outcome_turns": unknown_outcome_turns,
                "missing_message_timestamps": missing_timestamps,
                "outside_period": outside_window
            }
        },
        "limits": {
            "items_per_list": limit,
            "default": DEFAULT_LIMIT,
            "maximum": MAX_LIMIT
        },
        "latest_sessions": list_page(
            roots.len(), recent_ranked, unranked_recent_sessions, limit, recent_items
        ),
        "highest_cost_sessions": {
            "ranked_count": cost_ranked_count,
            "unranked_count": unranked_cost_sessions,
            "unknown_cost_sessions": unranked_cost_sessions,
            "shown": cost_items.len(),
            "limit": limit,
            "truncated": cost_ranked_count > cost_items.len(),
            "notice": truncation_notice(cost_items.len(), cost_ranked_count, limit),
            "coverage": {
                "turns_considered": all_turns,
                "known_turns": known_cost_turns,
                "missing_turns": missing_cost_turns
            },
            "items": cost_items
        },
        "failed_sessions": list_page(
            roots.len(), failed_ranked_count, unranked_failed_sessions, limit, failed_items
        ),
        "subagent_labels": {
            "status": label_scan.status,
            "reason": label_scan.reason,
            "basis": "observed structured task-call/result names",
            "observation_only": true,
            "association_is_membership": false,
            "candidate_count": label_total,
            "shown": label_items.len(),
            "limit": limit,
            "truncated": label_total > label_items.len(),
            "notice": truncation_notice(label_items.len(), label_total, limit),
            "observed_occurrences": label_observed,
            "stale_occurrences": label_stale,
            "files_considered": files.len(),
            "diagnostics_by_status": diagnostics_by_status,
            "items": label_items
        }
    }))
}
