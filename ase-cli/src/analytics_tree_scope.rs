//! Scope-aware status and exclusion assessment for pinned session-tree reports.

use super::{bool_at, evidence_ref};
use ase_core::{err, Result};
use ase_index::Index;
use ase_work::{
    tree_session_key, TreeEvidenceRef, TreeLinkStatus, TreeParent, TreeReport, TreeSession,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const TREE_SCOPE_VERSION: &str = "session-tree-analytics-v2";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TreeReportView {
    Legacy,
    ScopeAware,
}

pub(super) fn tree_report_view(args: &[String]) -> Result<TreeReportView> {
    let views = crate::cli_option::values(args, "--view")?;
    match views.as_slice() {
        [] => Ok(TreeReportView::Legacy),
        [view] if view == "legacy" => Ok(TreeReportView::Legacy),
        [view] if view == "scope-aware" => Ok(TreeReportView::ScopeAware),
        [_] => Err(err("--view must be legacy or scope-aware")),
        _ => Err(err("--view may be specified only once")),
    }
}

#[derive(Clone, Debug)]
struct ScopeCandidate {
    key: String,
    header_verified: bool,
}

#[derive(Clone, Debug)]
pub(super) struct ScopeEdgeDiagnostic {
    pub(super) session_key: String,
    status: TreeLinkStatus,
    reason: &'static str,
    target_key: Option<String>,
    candidates: Vec<ScopeCandidate>,
    evidence: Vec<TreeEvidenceRef>,
    cross_project: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScopeImpact {
    Relevant,
    Uncertain,
    Irrelevant,
}

impl ScopeImpact {
    fn label(self) -> &'static str {
        match self {
            Self::Relevant => "relevant",
            Self::Uncertain => "uncertain",
            Self::Irrelevant => "irrelevant",
        }
    }
}

pub(super) struct ScopeAssessment {
    pub(super) session_counts_by_reason: BTreeMap<String, u64>,
    pub(super) edge_counts_by_reason: BTreeMap<String, BTreeMap<String, u64>>,
    pub(super) relevant_edges: Vec<Value>,
    pub(super) relevant_exclusions: Vec<Value>,
    pub(super) completeness_reasons: Vec<String>,
    pub(super) member_keys: BTreeSet<String>,
    potential_keys: BTreeSet<String>,
    proven_unrelated_keys: BTreeSet<String>,
    pub(super) complete: bool,
}

fn edge_reason(status: TreeLinkStatus) -> &'static str {
    match status {
        TreeLinkStatus::Verified => "verified",
        TreeLinkStatus::UnlinkedAbsent => "unresolved",
        TreeLinkStatus::UnlinkedAmbiguous => "ambiguous",
        TreeLinkStatus::UnlinkedSelf => "self",
        TreeLinkStatus::UnlinkedUnsupported => "unsupported",
        TreeLinkStatus::Stale => "stale",
    }
}

pub(super) fn tree_edge_diagnostic(
    relation: &Value,
    parent: &TreeParent,
    session_key: &str,
    generation: &str,
) -> ScopeEdgeDiagnostic {
    let target_key = relation["target_session"]["session_idx"]
        .as_u64()
        .map(|value| tree_session_key("omp", value as u32));
    let candidates: Vec<ScopeCandidate> = relation["candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|candidate| {
            let session_idx = candidate["session_idx"].as_u64()? as u32;
            Some(ScopeCandidate {
                key: tree_session_key("omp", session_idx),
                header_verified: bool_at(candidate, "span_verified"),
            })
        })
        .collect();
    let mut evidence = parent.evidence.clone();
    evidence.extend(
        relation["candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|candidate| {
                Some(evidence_ref(
                    "candidate_header",
                    &tree_session_key("omp", candidate["session_idx"].as_u64()? as u32),
                    candidate["file_id"].as_u64()? as u32,
                    candidate["header_span"].as_str(),
                    generation,
                    bool_at(candidate, "span_verified"),
                ))
            }),
    );
    ScopeEdgeDiagnostic {
        session_key: session_key.to_string(),
        status: parent.status,
        reason: edge_reason(parent.status),
        target_key,
        candidates,
        evidence,
        cross_project: relation["cross_project"].as_bool(),
    }
}

fn verified_parent(parent: &TreeParent) -> bool {
    parent.status == TreeLinkStatus::Verified
        && parent.declaration_verified
        && parent.target_verified
}

fn verified_cycle_keys(
    sessions: &[TreeSession],
    member_keys: &BTreeSet<String>,
) -> BTreeSet<String> {
    let by_key: BTreeMap<&str, &TreeSession> = sessions
        .iter()
        .map(|session| (session.key.as_str(), session))
        .collect();
    let mut cycle_keys = BTreeSet::new();
    let mut finished = BTreeSet::new();
    for start in sessions.iter().filter(|session| session.in_scope) {
        if member_keys.contains(&start.key) || finished.contains(&start.key) {
            continue;
        }
        let mut path = Vec::new();
        let mut positions = BTreeMap::new();
        let mut current = start.key.clone();
        loop {
            if member_keys.contains(&current) || finished.contains(&current) {
                break;
            }
            if let Some(position) = positions.get(&current) {
                cycle_keys.extend(path[*position..].iter().cloned());
                break;
            }
            let Some(session) = by_key.get(current.as_str()) else {
                break;
            };
            if !session.in_scope {
                break;
            }
            positions.insert(current.clone(), path.len());
            path.push(current.clone());
            let Some(parent) = session.parents.iter().find(|parent| verified_parent(parent)) else {
                break;
            };
            current = parent.parent_key.clone();
        }
        finished.extend(path);
    }
    cycle_keys
}

fn remember_header(headers: &mut BTreeMap<String, bool>, evidence: &TreeEvidenceRef) {
    headers
        .entry(evidence.session_key.clone())
        .and_modify(|verified| *verified &= evidence.verified)
        .or_insert(evidence.verified);
}

fn proven_unrelated(
    key: &str,
    by_key: &BTreeMap<&str, &TreeSession>,
    edge_by_child: &BTreeMap<&str, &ScopeEdgeDiagnostic>,
    member_keys: &BTreeSet<String>,
    header_verified: &BTreeMap<String, bool>,
    cycle_keys: &BTreeSet<String>,
    cache: &mut BTreeMap<String, bool>,
    visiting: &mut BTreeSet<String>,
) -> bool {
    if member_keys.contains(key) {
        return false;
    }
    if let Some(unrelated) = cache.get(key) {
        return *unrelated;
    }
    if cycle_keys.contains(key) {
        cache.insert(key.to_string(), true);
        return true;
    }
    let Some(session) = by_key.get(key) else {
        return false;
    };
    if !session.in_scope || !header_verified.get(key).copied().unwrap_or(false) {
        cache.insert(key.to_string(), false);
        return false;
    }
    if !visiting.insert(key.to_string()) {
        return false;
    }
    let unrelated = match session.parents.as_slice() {
        [] => true,
        [parent] if verified_parent(parent) => proven_unrelated(
            &parent.parent_key,
            by_key,
            edge_by_child,
            member_keys,
            header_verified,
            cycle_keys,
            cache,
            visiting,
        ),
        [parent] if parent.status == TreeLinkStatus::UnlinkedSelf => parent
            .evidence
            .iter()
            .any(|item| item.role == "declaration" && item.verified),
        [parent] if parent.status == TreeLinkStatus::UnlinkedAmbiguous => edge_by_child
            .get(key)
            .is_some_and(|edge| {
                !edge.candidates.is_empty()
                    && edge.candidates.iter().all(|candidate| {
                        candidate.header_verified
                            && proven_unrelated(
                                &candidate.key,
                                by_key,
                                edge_by_child,
                                member_keys,
                                header_verified,
                                cycle_keys,
                                cache,
                                visiting,
                            )
                    })
            }),
        _ => false,
    };
    visiting.remove(key);
    cache.insert(key.to_string(), unrelated);
    unrelated
}

fn edge_impact(
    edge: &ScopeEdgeDiagnostic,
    by_key: &BTreeMap<&str, &TreeSession>,
    edge_by_child: &BTreeMap<&str, &ScopeEdgeDiagnostic>,
    member_keys: &BTreeSet<String>,
    header_verified: &BTreeMap<String, bool>,
    cycle_keys: &BTreeSet<String>,
    cache: &mut BTreeMap<String, bool>,
) -> ScopeImpact {
    if member_keys.contains(&edge.session_key)
        || edge
            .target_key
            .as_ref()
            .is_some_and(|key| member_keys.contains(key))
        || edge
            .candidates
            .iter()
            .any(|candidate| member_keys.contains(&candidate.key))
    {
        return ScopeImpact::Relevant;
    }
    if proven_unrelated(
        &edge.session_key,
        by_key,
        edge_by_child,
        member_keys,
        header_verified,
        cycle_keys,
        cache,
        &mut BTreeSet::new(),
    ) {
        return ScopeImpact::Irrelevant;
    }
    if edge.status == TreeLinkStatus::UnlinkedAmbiguous
        && !edge.candidates.is_empty()
        && edge.candidates.iter().all(|candidate| {
            candidate.header_verified
                && proven_unrelated(
                    &candidate.key,
                    by_key,
                    edge_by_child,
                    member_keys,
                    header_verified,
                    cycle_keys,
                    cache,
                    &mut BTreeSet::new(),
                )
        })
    {
        return ScopeImpact::Irrelevant;
    }
    ScopeImpact::Uncertain
}


fn add_count(counts: &mut BTreeMap<String, u64>, reason: &str) {
    *counts.entry(reason.to_string()).or_default() += 1;
}

pub(super) fn scope_assessment(
    report: &TreeReport,
    sessions: &[TreeSession],
    edges: &[ScopeEdgeDiagnostic],
) -> ScopeAssessment {
    let by_key: BTreeMap<&str, &TreeSession> = sessions
        .iter()
        .map(|session| (session.key.as_str(), session))
        .collect();
    let edge_by_child: BTreeMap<&str, &ScopeEdgeDiagnostic> = edges
        .iter()
        .map(|edge| (edge.session_key.as_str(), edge))
        .collect();
    let member_keys: BTreeSet<String> = report
        .rows
        .iter()
        .map(|row| row.key.clone())
        .collect();
    let cycle_keys = verified_cycle_keys(sessions, &member_keys);
    let mut header_verified = BTreeMap::new();
    for evidence in &report.evidence.header_refs {
        remember_header(&mut header_verified, evidence);
    }
    for session in sessions {
        for parent in &session.parents {
            for evidence in &parent.evidence {
                remember_header(&mut header_verified, evidence);
            }
        }
    }
    for edge in edges {
        for evidence in &edge.evidence {
            remember_header(&mut header_verified, evidence);
        }
    }
    let mut proven_unrelated_keys = BTreeSet::new();
    let mut unrelated_cache = BTreeMap::new();
    for session in sessions {
        if proven_unrelated(
            &session.key,
            &by_key,
            &edge_by_child,
            &member_keys,
            &header_verified,
            &cycle_keys,
            &mut unrelated_cache,
            &mut BTreeSet::new(),
        ) {
            proven_unrelated_keys.insert(session.key.clone());
        }
    }

    let mut session_counts_by_reason = BTreeMap::new();
    let mut relevant_exclusions = Vec::new();
    let mut potential_keys = BTreeSet::new();
    for exclusion in &report.exclusions {
        let reason = if cycle_keys.contains(&exclusion.session_key) {
            "cycle"
        } else {
            exclusion.reason.as_str()
        };
        add_count(&mut session_counts_by_reason, reason);
        if member_keys.contains(&exclusion.session_key)
            && matches!(reason, "cycle" | "duplicate_reachability")
        {
            potential_keys.insert(exclusion.session_key.clone());
            relevant_exclusions.push(json!({
                "session_key": exclusion.session_key,
                "reason": reason
            }));
        }
    }

    let mut edge_counts_by_reason: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    let mut relevant_edges = Vec::new();
    for edge in edges {
        if edge.status == TreeLinkStatus::Verified {
            if cycle_keys.contains(&edge.session_key) {
                add_count(
                    edge_counts_by_reason
                        .entry("cycle".to_string())
                        .or_default(),
                    "irrelevant",
                );
            }
            continue;
        }
        let impact = edge_impact(
            edge,
            &by_key,
            &edge_by_child,
            &member_keys,
            &header_verified,
            &cycle_keys,
            &mut unrelated_cache,
        );
        add_count(
            edge_counts_by_reason
                .entry(edge.reason.to_string())
                .or_default(),
            impact.label(),
        );
        if impact != ScopeImpact::Irrelevant {
            potential_keys.insert(edge.session_key.clone());
            if let Some(target) = &edge.target_key {
                potential_keys.insert(target.clone());
            }
            potential_keys.extend(edge.candidates.iter().map(|candidate| candidate.key.clone()));
            relevant_edges.push(json!({
                "session_key": edge.session_key,
                "status": edge.status.label(),
                "reason": edge.reason,
                "impact": impact.label(),
                "target_key": edge.target_key,
                "candidate_keys": edge.candidates.iter().map(|candidate| &candidate.key).collect::<Vec<_>>(),
                "cross_project": edge.cross_project,
                "evidence": edge.evidence
            }));
        }
    }

    let mut completeness_reasons = Vec::new();
    if !report.root.verified {
        completeness_reasons.push("root_unverified".to_string());
    }
    if !relevant_edges.is_empty() || !relevant_exclusions.is_empty() {
        completeness_reasons.push("relevant_unverified_edges".to_string());
    }
    if !ase_work::tree_reconciled(report) {
        completeness_reasons.push("reconciliation_failed".to_string());
    }
    let complete = completeness_reasons.is_empty();
    ScopeAssessment {
        session_counts_by_reason,
        edge_counts_by_reason,
        relevant_edges,
        relevant_exclusions,
        completeness_reasons,
        member_keys,
        potential_keys,
        proven_unrelated_keys,
        complete,
    }
}

pub(super) fn apply_pruned_scope(
    assessment: &mut ScopeAssessment,
    session_reasons: &BTreeMap<u32, &'static str>,
    edge_reasons: &[(u32, &'static str)],
) {
    for reason in session_reasons.values().copied() {
        if reason == "no_parent_declaration" {
            continue;
        }
        let mut remove_empty = false;
        if let Some(count) = assessment
            .session_counts_by_reason
            .get_mut("no_parent_declaration")
        {
            *count = count.saturating_sub(1);
            remove_empty = *count == 0;
        }
        if remove_empty {
            assessment
                .session_counts_by_reason
                .remove("no_parent_declaration");
        }
        add_count(&mut assessment.session_counts_by_reason, reason);
    }
    for (_, reason) in edge_reasons {
        add_count(
            assessment
                .edge_counts_by_reason
                .entry((*reason).to_string())
                .or_default(),
            "irrelevant",
        );
    }
}

pub(super) fn scope_aware_stale_sources(
    idx: &Index,
    store: &dyn ase_core::RawStore,
    sessions: &[TreeSession],
    stale_sources: &BTreeSet<String>,
    assessment: &ScopeAssessment,
) -> Result<BTreeSet<String>> {
    let mut affected = BTreeSet::new();
    for session in sessions.iter().filter(|session| session.in_scope) {
        let source = &session.analytics.projection.source_id;
        if !stale_sources.contains(source) {
            continue;
        }
        if assessment.member_keys.contains(&session.key)
            || assessment.potential_keys.contains(&session.key)
        {
            affected.insert(source.clone());
            continue;
        }
        if assessment.proven_unrelated_keys.contains(&session.key) {
            continue;
        }
        if session.parents.is_empty() {
            let session_idx = session
                .key
                .strip_prefix("omp:")
                .and_then(|value| value.parse::<u32>().ok())
                .ok_or_else(|| err("invalid indexed tree session key"))?;
            let verdict = super::root_verification(idx, store, session_idx)?;
            if verdict["status"] == "verified_root" {
                continue;
            }
        }
        affected.insert(source.clone());
    }
    Ok(affected)
}
