//! One-shot opt-in session-tree analytics over a pinned address index.
//!
//! The command composes the existing CLI header-verification seam with the
//! `ase-work` pinned tree computation. It never matches a basename, path,
//! proximity, entry id or claim to establish membership, and it emits only
//! metadata, scoped identities, totals, reasons and reopen locators.

use crate::journal_projection::validate_work_projection;
use ase_core::{err, Provider, RawStore, Result, SpanRef, NONE};
use ase_index::Index;
use ase_ingest::util::fnv64;
use ase_work::{
    build_tree_report, project_bytes, reopen_tree, sha256_hex, source_id, tree_reconciled,
    tree_session_key, JournalAnalytics, ProjectOptions, SpanJson, TreeEvidenceRef, TreeLinkStatus,
    TreeParent, TreeSession, TREE_RULE, TREE_VERSION,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use crate::chain_root::root_verification;
use crate::cli_option::opt;
use crate::cli_output::emit;
use crate::delegation_view::{delegation_inputs, session_relations, tree_parent_relations};
use crate::index::{index_path, resolve_source};
use crate::index_scope;
use crate::journal_projection::parse_work_window;
use crate::session_nav::declared_session_id;
use crate::show::{parse_span, span_label, unique_session};

#[path = "analytics_tree_scope.rs"]
mod scope;
#[path = "analytics_tree_plan.rs"]
mod plan;
#[path = "analytics_tree_access.rs"]
mod access;
#[cfg(test)]
#[path = "analytics_tree_access_tests.rs"]
mod access_tests;

use access::TreeRawStore;

use plan::TreeWorkPlan;


use scope::{
    scope_assessment, scope_aware_stale_sources, tree_edge_diagnostic, tree_report_view,
    ScopeEdgeDiagnostic, TreeReportView, TREE_SCOPE_VERSION,
};

const TREE_ANALYTICS_USAGE: &str =
    "ase analytics tree --session ID [--index FILE] [--generation G] [--omp-root DIR]...\n\
     [--view legacy|scope-aware] [--start ISO --end ISO] [--out REPORT.json] [--json]\n\
     (legacy keeps v1; scope-aware v2 reopens candidate headers and projects\n\
     the root plus verified descendants; metadata never proves membership;\n\
     unresolved candidates stay conservative; wrong pin exits 4)";

pub(crate) fn tree_usage() {
    crate::help::print_entry_header(&["analytics", "tree"]);
    crate::cli_output::outln!();
    crate::cli_output::outln!("{TREE_ANALYTICS_USAGE}");
}

pub(super) fn evidence_ref(
    role: &str,
    key: &str,
    file_id: u32,
    span: Option<&str>,
    generation: &str,
    verified: bool,
) -> TreeEvidenceRef {
    TreeEvidenceRef {
        role: role.to_string(),
        session_key: key.to_string(),
        file_id,
        span: span.and_then(parse_span).map(SpanJson::from),
        generation: generation.to_string(),
        verified,
    }
}

pub(super) fn bool_at(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// T1 root verdict, reduced to the fields needed by the tree and by a reader
/// that must not receive a raw header object or its recorded cwd.
fn root_check(
    idx: &Index,
    store: &dyn RawStore,
    session_idx: u32,
    key: &str,
    generation: &str,
) -> Result<(bool, TreeEvidenceRef, Value)> {
    let verdict = root_verification(idx, store, session_idx)?;
    let status = verdict["status"].as_str().unwrap_or("unverified");
    let header = &verdict["header"];
    let event = header
        .get("event")
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let span = header["span"].as_str().filter(|value| !value.is_empty());
    let hash_match = bool_at(header, "hash_match");
    let id_match = bool_at(header, "id_match");
    let verified = status == "verified_root" && hash_match && id_match;
    let file_id = idx.session(session_idx)?.file();
    let evidence = evidence_ref("root_header", key, file_id, span, generation, verified);
    let summary = json!({
        "status": status,
        "reason": verdict["reason"].clone(),
        "provider": verdict["provider"].clone(),
        "session_id_source": verdict["session_id_source"].clone(),
        "parent_field": verdict["parent_field"].clone(),
        "header": {
            "event": event,
            "span": span,
            "hash_match": hash_match,
            "id_match": id_match
        }
    });
    Ok((verified, evidence, summary))
}

/// The T3 locator rule without emitting flags: the target header must still
/// declare its unique indexed id from the exact pinned bytes.
fn locator_ready(idx: &Index, store: &dyn RawStore, session_idx: u32) -> bool {
    let Ok(session) = idx.session(session_idx) else {
        return false;
    };
    let Ok(file) = idx.file(session.file()) else {
        return false;
    };
    if session.path_derived() || session.id().is_empty() || session.header() == NONE {
        return false;
    }
    if idx.sessions_with_id(session.id()).len() != 1 {
        return false;
    }
    let Ok(event) = idx.event(session.header()) else {
        return false;
    };
    if event.session() != session_idx || event.span().file != session.file() {
        return false;
    }
    if index_scope::guard_indexed_source(file.path()).is_err() {
        return false;
    }
    let Ok(raw) = store.span(event.span()) else {
        return false;
    };
    fnv64(&raw) == event.hash()
        && declared_session_id(file.provider(), &raw).as_deref() == Some(session.id())
}

fn edge_status(kind: &str, evidence: &[TreeEvidenceRef]) -> TreeLinkStatus {
    if evidence.iter().any(|item| !item.verified) {
        return TreeLinkStatus::Stale;
    }
    match kind {
        "parent_session" => TreeLinkStatus::Verified,
        "ambiguous_parent" => TreeLinkStatus::UnlinkedAmbiguous,
        "self_parent" => TreeLinkStatus::UnlinkedSelf,
        "unsupported_parent" => TreeLinkStatus::UnlinkedUnsupported,
        _ => TreeLinkStatus::UnlinkedAbsent,
    }
}

/// Map one T1/T3 delegation relation into a core edge. Only `parent_session`
/// with both re-opened headers and a usable locator can carry reachability.
fn tree_parent(
    idx: &Index,
    store: &dyn RawStore,
    relation: &Value,
    child_key: &str,
    generation: &str,
    in_scope: &BTreeMap<u32, &str>,
    target_locator_ready: Option<bool>,
) -> Result<(TreeParent, Value)> {
    let kind = relation["kind"].as_str().unwrap_or("unresolved_parent");
    let evidence: Vec<TreeEvidenceRef> = relation["evidence"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    evidence_ref(
                        item["role"].as_str().unwrap_or("header"),
                        child_key,
                        item["file_id"].as_u64().unwrap_or(u32::MAX as u64) as u32,
                        item["span"].as_str(),
                        generation,
                        bool_at(item, "span_verified"),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let declaration_verified = bool_at(&relation["target_session"], "span_verified")
        && evidence
            .iter()
            .find(|item| item.role == "declaration")
            .is_some_and(|item| item.verified);
    let target_idx = relation["target_session"]["session_idx"]
        .as_u64()
        .map(|value| value as u32);
    let target_key = target_idx
        .map(|value| tree_session_key("omp", value))
        .unwrap_or_else(|| {
            relation["target"]
                .as_str()
                .unwrap_or("unresolved")
                .to_string()
        });
    let target_verified = target_idx.is_some_and(|value| {
        in_scope.contains_key(&idx.session(value).map(|s| s.file()).unwrap_or(u32::MAX))
    }) && target_idx.is_some_and(|value| {
        target_locator_ready.unwrap_or_else(|| locator_ready(idx, store, value))
    }) && bool_at(&relation["target_session"], "span_verified");
    let status = if kind == "parent_session" {
        if declaration_verified && target_verified {
            TreeLinkStatus::Verified
        } else {
            TreeLinkStatus::Stale
        }
    } else {
        edge_status(kind, &evidence)
    };
    let parent = if status == TreeLinkStatus::Verified {
        TreeParent::verified(target_key.clone(), evidence.clone())
    } else {
        TreeParent::rejected(target_key.clone(), status, evidence.clone())
    };
    let summary = json!({
        "kind": kind,
        "status": status.label(),
        "reason": relation["reason"].clone(),
        "rule": relation["rule"].clone(),
        "parent_key": target_key,
        "declaration_verified": declaration_verified,
        "target_verified": target_verified,
        "evidence_checked": evidence.len(),
        "evidence_verified": evidence.iter().filter(|item| item.verified).count()
    });
    Ok((parent, summary))
}

fn stale_refusal(index_label: &str, generation: &str, files: &[String]) -> ! {
    let value = json!({
        "command": "analytics tree",
        "status": "stale",
        "index": index_label,
        "generation": generation,
        "reason": "indexed_evidence_changed",
        "note": "the pinned turn bytes no longer match the address; no total was computed",
        "files_checked": files.len(),
        "files": files
    });
    emit(&value, &[]);
    std::process::exit(3);
}

fn span_flags(label: &str, index_label: &str, generation: &str) -> Value {
    json!([
        "show",
        label,
        "--index",
        index_label,
        "--generation",
        generation,
        "--json"
    ])
}


pub fn run(args: &[String]) -> Result<()> {
    if args
        .first()
        .is_some_and(|value| value == "--help" || value == "-h")
    {
        tree_usage();
        return Ok(());
    }
    let report_view = tree_report_view(args)?;
    let scope = index_scope::load(args, "analytics tree")?;
    let raw_store = TreeRawStore::new(&scope.store, cfg!(test));
    let indexed = index_scope::indexed_journals(&scope)?;
    let window = parse_work_window(args)?;
    let index_label = index_path(args).to_string_lossy().into_owned();
    let generation = scope.generation.clone();
    let root_id = opt(args, "--session").ok_or_else(|| err("analytics tree needs --session ID"))?;
    let root_idx = unique_session(&scope.idx, &root_id)?;
    let in_scope: BTreeMap<u32, &str> = indexed
        .files
        .iter()
        .map(|file| (file.file_id, file.rel.as_str()))
        .collect();

    let (_, published, _) = resolve_source(args);
    let mut view = delegation_inputs(&scope.idx, published.as_ref())?;
    view.inputs
        .retain(|input| in_scope.contains_key(&input.session.file_id));
    let tree_plan = (report_view == TreeReportView::ScopeAware)
        .then(|| TreeWorkPlan::new(&view.inputs, root_idx));

    let mut checked_sessions = Vec::new();
    let mut raws: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut stale_files: BTreeMap<String, String> = BTreeMap::new();
    let mut scope_edges: Vec<ScopeEdgeDiagnostic> = Vec::new();
    let root_key = tree_session_key("omp", root_idx);
    let mut root_verified = false;
    let mut root_summary = json!({
        "status": "unverified",
        "reason": "root_session_out_of_scope",
        "provider": "omp",
        "session_id_source": "header",
        "parent_field": {"name": "parentSession", "state": "unavailable"},
        "header": {"event": null, "span": null, "hash_match": false, "id_match": false}
    });
    let root_file = scope.idx.session(root_idx)?.file();
    let root_evidence;
    if in_scope.contains_key(&root_file) {
        let (verified, evidence, summary) =
            root_check(&scope.idx, &raw_store, root_idx, &root_key, &generation)?;
        root_verified = verified;
        root_summary = summary;
        root_evidence = evidence;
    } else {
        root_evidence = evidence_ref(
            "root_header",
            &root_key,
            root_file,
            None,
            &generation,
            false,
        );
    }
    let mut tree_parents: BTreeMap<u32, (TreeParent, Value)> = BTreeMap::new();
    let mut accepted_sessions = BTreeSet::new();
    if let Some(plan) = &tree_plan {
        let relations = tree_parent_relations(
            &scope.idx,
            &raw_store,
            &view,
            plan.edges(),
            plan.edge_sources(),
            &index_label,
            &generation,
        )?;
        let mut checked_parents = BTreeMap::new();
        for (session_idx, checked) in relations {
            let key = tree_session_key("omp", session_idx);
            let (parent, summary) = tree_parent(
                &scope.idx,
                &raw_store,
                &checked.relation,
                &key,
                &generation,
                &in_scope,
                Some(checked.target_locator_ready),
            )?;
            if parent.status == TreeLinkStatus::Stale {
                for evidence in parent.evidence.iter().filter(|item| !item.verified) {
                    let rel = in_scope
                        .get(&evidence.file_id)
                        .copied()
                        .unwrap_or("indexed-source");
                    let source = source_id(rel);
                    stale_files.insert(
                        source.clone(),
                        format!("{source}: indexed header bytes changed"),
                    );
                }
            }
            scope_edges.push(tree_edge_diagnostic(
                &checked.relation,
                &parent,
                &key,
                &generation,
            ));
            checked_parents.insert(session_idx, parent.clone());
            tree_parents.insert(session_idx, (parent, summary));
        }
        if !stale_files.is_empty() {
            let files: Vec<String> = stale_files.values().cloned().collect();
            stale_refusal(&index_label, &generation, &files);
        }
        accepted_sessions = plan.accepted_sessions(&checked_parents);
    }


    let mut sessions: Vec<TreeSession> = Vec::new();
    for session_idx in 0..scope.idx.session_count {
        let file = scope.idx.file(scope.idx.session(session_idx)?.file())?;
        if file.provider() != Provider::Omp {
            continue;
        }
        let key = tree_session_key("omp", session_idx);
        let session_id = scope.idx.session(session_idx)?.id().to_string();
        let is_in_scope = in_scope.contains_key(&file.id);
        let mut project = None;
        let projection;
        let should_project = is_in_scope
            && (report_view == TreeReportView::Legacy
                || accepted_sessions.contains(&session_idx));
        if should_project {
            let rel = in_scope[&file.id];
            project = rel
                .split('/')
                .next()
                .filter(|part| !part.is_empty())
                .map(str::to_string);
            let bytes = raw_store.bytes(file.id)?;
            raw_store.note_projection(file.id);
            let sha = sha256_hex(&bytes);
            let sid = source_id(rel);
            let options = ProjectOptions {
                file_id: file.id,
                path: file.path(),
                source_id: &sid,
                generation: &generation,
                sha256: &sha,
                event_base: file.event_start(),
                explicit_leaf: None,
                window,
            };
            projection = project_bytes(&options, &bytes)?;
            if let Err(error) = validate_work_projection(&scope.idx, &projection) {
                stale_files.insert(sid.clone(), format!("{sid}:{error}"));
            }
            raws.insert(sid.clone(), bytes.to_vec());
        } else {
            // Metadata-only placeholders retain scope accounting without reading the journal.
            let sid = source_id("");
            let options = ProjectOptions {
                file_id: file.id,
                path: "",
                source_id: &sid,
                generation: &generation,
                sha256: &sha256_hex(b""),
                event_base: file.event_start(),
                explicit_leaf: None,
                window: is_in_scope.then_some(window).flatten(),
            };
            projection = project_bytes(&options, b"")?;
        }

        let mut tree_session = TreeSession::new(&key, JournalAnalytics::new(projection, project))
            .with_provider("omp")
            .with_project(None);
        if !is_in_scope {
            tree_session = tree_session.out_of_scope();
        }
        if session_idx == root_idx {
            tree_session = tree_session.with_root(root_verified, Some(root_evidence.clone()));
        }
        let mut checks = json!({
            "session_key": key,
            "session_id": session_id,
            "in_scope": is_in_scope,
            "root": if session_idx == root_idx { root_summary.clone() } else { Value::Null },
            "parent": Value::Null
        });
        if is_in_scope {
            if report_view == TreeReportView::Legacy {
                let relations = session_relations(
                    &scope.idx,
                    &raw_store,
                    &view,
                    session_idx,
                    &index_label,
                    Some(&generation),
                    false,
                )?;
                if let Some(relation) = relations.iter().find(|item| {
                    matches!(
                        item["kind"].as_str().unwrap_or(""),
                        "parent_session"
                            | "unresolved_parent"
                            | "ambiguous_parent"
                            | "self_parent"
                            | "unsupported_parent"
                    )
                }) {
                    let (parent, summary) = tree_parent(
                        &scope.idx,
                        &raw_store,
                        relation,
                        &key,
                        &generation,
                        &in_scope,
                        None,
                    )?;
                    tree_session = tree_session.with_parent(parent);
                    checks["parent"] = summary;
                }
            } else if let Some((parent, summary)) = tree_parents.remove(&session_idx) {
                tree_session = tree_session.with_parent(parent);
                checks["parent"] = summary;
            }
        }
        if is_in_scope && report_view == TreeReportView::Legacy {
            checked_sessions.push(checks);
        }
        sessions.push(tree_session);
    }
    if report_view == TreeReportView::Legacy && !stale_files.is_empty() {
        let files: Vec<String> = stale_files.values().cloned().collect();
        stale_refusal(&index_label, &generation, &files);
    }

    let report = build_tree_report(&sessions, &root_key, &generation)?;
    let assessment = tree_plan.as_ref().map(|plan| {
        let mut assessment = scope_assessment(&report, &sessions, &scope_edges);
        scope::apply_pruned_scope(
            &mut assessment,
            &plan.pruned_session_reasons(),
            &plan.pruned_edge_reasons(),
        );
        assessment
    });
    if let Some(assessment) = &assessment {
        if !stale_files.is_empty() {
            let stale_sources = stale_files.keys().cloned().collect();
            let affected = scope_aware_stale_sources(
                &scope.idx,
                &raw_store,
                &sessions,
                &stale_sources,
                assessment,
            )?;
            if !affected.is_empty() {
                let files: Vec<String> = affected
                    .iter()
                    .filter_map(|source| stale_files.get(source).cloned())
                    .collect();
                stale_refusal(&index_label, &generation, &files);
            }
        }
    }
    // A second read of the same pinned sources catches any byte change between
    // projection and report; a wrong generation was already refused by load.
    let mut reopen_raws: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for row in &report.rows {
        if let Some(bytes) = raws.get(&row.source_id) {
            reopen_raws.insert(row.source_id.clone(), bytes.clone());
        }
    }
    let reopen = reopen_tree(&sessions, &report, &reopen_raws, &generation);
    if reopen.status != "verified" {
        stale_refusal(&index_label, &generation, &reopen.errors);
    }
    let status = match report_view {
        TreeReportView::Legacy => {
            if !report.root.verified {
                "root_unverified"
            } else if !report.complete || !tree_reconciled(&report) {
                "partial"
            } else {
                "verified"
            }
        }
        TreeReportView::ScopeAware => {
            if !report.root.verified {
                "root_unverified"
            } else if !assessment.as_ref().is_some_and(|view| view.complete) {
                "partial"
            } else {
                "verified"
            }
        }
    };
    let complete = match report_view {
        TreeReportView::Legacy => report.complete,
        TreeReportView::ScopeAware => assessment.as_ref().is_some_and(|view| view.complete),
    };
    let completeness_reasons = match report_view {
        TreeReportView::Legacy => report.completeness_reasons.clone(),
        TreeReportView::ScopeAware => assessment
            .as_ref()
            .map(|view| view.completeness_reasons.clone())
            .unwrap_or_default(),
    };

    let locators: Vec<Value> = report
        .evidence
        .header_refs
        .iter()
        .filter(|item| item.verified)
        .filter_map(|item| {
            item.span.map(|span| {
                let label = span_label(SpanRef {
                    file: span.file,
                    off: span.off,
                    len: span.len,
                });
                json!({
                    "role": item.role,
                    "session_key": item.session_key,
                    "file_id": item.file_id,
                    "span": label,
                    "verified": item.verified,
                    "generation": item.generation,
                    "flags": span_flags(&label, &index_label, &generation)
                })
            })
        })
        .collect();
    let value = match report_view {
        TreeReportView::Legacy => json!({
            "command": "analytics tree",
            "status": status,
            "rule": TREE_RULE,
            "rule_version": TREE_VERSION,
            "generation": generation,
            "index": {
                "path": index_label,
                "source": scope.report["source"],
                "selection": scope.report["selection"],
                "generation_basis": scope.report["generation_basis"],
                "pinned": opt(args, "--generation").is_some()
            },
            "root": {
                "session_id": root_id,
                "session_key": root_key,
                "verification": root_summary
            },
            "scope": indexed.report,
            "window": report.window,
            "basis": report.basis,
            "complete": report.complete,
            "completeness_reasons": report.completeness_reasons,
            "totals": report.totals,
            "period": report.period,
            "reconciliation": report.reconciliation,
            "rows": report.rows,
            "exclusions": report.exclusions,
            "rejected_edges": report.rejected_edges,
            "contract": report.contract,
            "evidence_locators": locators,
            "turn_evidence_count": report.evidence.turns.len(),
            "header_checks": checked_sessions,
            "reopen": reopen
        }),
        TreeReportView::ScopeAware => {
            let assessment = assessment.as_ref().expect("scope-aware assessment");
            let in_scope_sessions = sessions.iter().filter(|session| session.in_scope).count();
            let out_of_scope_sessions = sessions.len() - in_scope_sessions;
            json!({
                "command": "analytics tree",
                "status": status,
                "rule": TREE_RULE,
                "rule_version": TREE_SCOPE_VERSION,
                "view": "scope-aware",
                "generation": generation,
                "index": {
                    "path": index_label,
                    "source": scope.report["source"],
                    "selection": scope.report["selection"],
                    "generation_basis": scope.report["generation_basis"],
                    "pinned": opt(args, "--generation").is_some()
                },
                "root": {
                    "session_id": root_id,
                    "session_key": root_key,
                    "verification": root_summary
                },
                "scope": {
                    "index": indexed.report,
                    "basis": "indexed_paths_and_explicit_filters",
                    "narrowed": out_of_scope_sessions > 0,
                    "effective_roots": scope.report["effective_roots"],
                    "filter_roots": scope.report["filter_roots"],
                    "sessions": {
                        "indexed": sessions.len(),
                        "in_scope": in_scope_sessions,
                        "out_of_scope": out_of_scope_sessions,
                        "excluded_by_reason": {
                            "out_of_scope": out_of_scope_sessions
                        }
                    }
                },
                "window": report.window,
                "basis": report.basis,
                "complete": complete,
                "completeness_reasons": completeness_reasons,
                "totals": report.totals,
                "period": report.period,
                "reconciliation": report.reconciliation,
                "rows": report.rows,
                "exclusions": {
                    "session_counts_by_reason": assessment.session_counts_by_reason,
                    "edge_counts_by_reason": assessment.edge_counts_by_reason,
                    "relevant_sessions": assessment.relevant_exclusions
                },
                "rejected_edges": assessment.relevant_edges,
                "contract": {
                    "consumer": &report.contract.consumer,
                    "membership": &report.contract.membership,
                    "leaf_rule": &report.contract.leaf_rule,
                    "cost": &report.contract.cost,
                    "duration_vs_clock": &report.contract.duration_vs_clock,
                    "missing_value_policy": &report.contract.missing_value_policy,
                    "scope": "the effective indexed scope is separate; pinned metadata narrows raw work but never proves membership; components excluded by the candidate graph do not make this view partial, while unresolved or relevant edges remain uncertain; excluded raw bytes are not freshness-checked",
                    "status": "verified requires a verified root, reopened totals, reconciliation, and no relevant or uncertain edge",
                    "reopen": &report.contract.reopen
                },
                "evidence_locators": locators,
                "turn_evidence_count": report.evidence.turns.len(),
                "reopen": reopen
            })
        }
    };
    if let Some(out) = opt(args, "--out") {
        let content = serde_json::to_vec_pretty(&value)
            .map_err(|e| err(format!("serialize tree report: {e}")))?;
        fs::write(&out, content).map_err(|e| err(format!("write tree report {out}: {e}")))?;
    }
    #[cfg(test)]
    access::record_tree_access_trace(raw_store.trace());
    emit(&value, args);
    
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_edge_status_keeps_only_verified_parent() {
        let evidence = vec![evidence_ref(
            "declaration",
            "omp:1",
            1,
            Some("span:1:2:3"),
            "gen",
            true,
        )];
        assert_eq!(
            edge_status("parent_session", &evidence),
            TreeLinkStatus::Verified
        );
        assert_eq!(
            edge_status("ambiguous_parent", &evidence),
            TreeLinkStatus::UnlinkedAmbiguous
        );
        let stale = vec![evidence_ref(
            "declaration",
            "omp:1",
            1,
            Some("span:1:2:3"),
            "gen",
            false,
        )];
        assert_eq!(edge_status("parent_session", &stale), TreeLinkStatus::Stale);
    }

}
