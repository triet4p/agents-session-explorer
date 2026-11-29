//! Analytics for one pinned session tree.
//!
//! Membership is derived only from a verified root and parent edges whose two
//! endpoint headers were reopened on the pinned generation. Nothing here
//! infers a tree from a directory, basename, entry id, path proximity or a
//! stock claim. Every included turn is a turn of a distinct indexed session;
//! a turn id shared by two sessions is two turns. Missing producer fields stay
//! missing and are reported in coverage, never converted into a zero amount.
//! The totals describe the evidence-backed part of the tree, not an assumed
//! complete tree.

use ase_core::{err, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::analytics::{
    duration_ns, ns_to_ms, BucketStats, PeriodBucket, StatBuild, WindowJson, CLOCK_END_FIELD,
    CLOCK_START_FIELD, COST_FIELD, DURATION_FIELD, LATENCY_FIELD, PERIOD_FIELD,
};
use crate::model::{RuntimeTurn, SpanJson, Window};
use crate::reopen::{reopen_bytes, ReopenReport};
use crate::JournalAnalytics;

pub const TREE_RULE: &str = "session-tree-analytics";
pub const TREE_VERSION: &str = "session-tree-analytics-v1";
const AMOUNT_EPSILON: f64 = 1e-9;

/// Scoped identity for one indexed session. The file name and turn entry id
/// are deliberately not inputs: two sessions in one file stay two keys.
pub fn tree_session_key(provider: &str, session_idx: u32) -> String {
    format!("{provider}:{session_idx}")
}

/// Status supplied by the delegation/reopen seam. Only `Verified` edges can
/// establish reachability; all other states are reported, never guessed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreeLinkStatus {
    Verified,
    UnlinkedAbsent,
    UnlinkedAmbiguous,
    UnlinkedSelf,
    UnlinkedUnsupported,
    Stale,
}

impl TreeLinkStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "linked_verified",
            Self::UnlinkedAbsent => "unlinked_absent",
            Self::UnlinkedAmbiguous => "unlinked_ambiguous",
            Self::UnlinkedSelf => "unlinked_self",
            Self::UnlinkedUnsupported => "unlinked_unsupported",
            Self::Stale => "stale",
        }
    }

    fn reason(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::UnlinkedAbsent => "unresolved",
            Self::UnlinkedAmbiguous => "ambiguous",
            Self::UnlinkedSelf => "self",
            Self::UnlinkedUnsupported => "unsupported",
            Self::Stale => "stale",
        }
    }

    fn usable(self) -> bool {
        self == Self::Verified
    }
}

/// Pinned locator for one header or turn. No raw declaration text or path is
/// copied: the generation and span are enough to reopen the exact bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEvidenceRef {
    pub role: String,
    pub session_key: String,
    pub file_id: u32,
    pub span: Option<SpanJson>,
    pub generation: String,
    pub verified: bool,
}

/// One declared parent edge, with the verification result of both endpoints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeParent {
    pub parent_key: String,
    pub status: TreeLinkStatus,
    pub declaration_verified: bool,
    pub target_verified: bool,
    pub evidence: Vec<TreeEvidenceRef>,
}

impl TreeParent {
    pub fn verified(parent_key: impl Into<String>, evidence: Vec<TreeEvidenceRef>) -> Self {
        Self {
            parent_key: parent_key.into(),
            status: TreeLinkStatus::Verified,
            declaration_verified: true,
            target_verified: true,
            evidence,
        }
    }

    pub fn rejected(
        parent_key: impl Into<String>,
        status: TreeLinkStatus,
        evidence: Vec<TreeEvidenceRef>,
    ) -> Self {
        Self {
            parent_key: parent_key.into(),
            status,
            declaration_verified: false,
            target_verified: false,
            evidence,
        }
    }

    fn usable(&self) -> bool {
        self.status.usable() && self.declaration_verified && self.target_verified
    }

    fn reason(&self) -> &str {
        if self.status.usable() {
            "stale"
        } else {
            self.status.reason()
        }
    }
}

/// One indexed session offered to the tree computation. `key` is a scoped
/// identity from the index (provider plus session index), never a file name or
/// a corpus-wide entry id. `in_scope` is set by the caller's root/filter
/// narrowing; narrowing can only remove sessions.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TreeSession {
    pub key: String,
    pub session_id: String,
    pub provider: String,
    pub project: Option<String>,
    pub in_scope: bool,
    pub root_verified: bool,
    pub root_evidence: Option<TreeEvidenceRef>,
    pub parents: Vec<TreeParent>,
    pub analytics: JournalAnalytics,
}

impl TreeSession {
    pub fn new(key: impl Into<String>, analytics: JournalAnalytics) -> Self {
        let session_id = analytics.projection.session_id.clone().unwrap_or_default();
        let provider = analytics
            .projection
            .runtime
            .first()
            .map(|turn| turn.evidence.provider.clone())
            .unwrap_or_default();
        Self {
            key: key.into(),
            session_id,
            provider,
            project: None,
            in_scope: true,
            root_verified: false,
            root_evidence: None,
            parents: Vec::new(),
            analytics,
        }
    }

    pub fn with_provider(mut self, provider: impl Into<String>) -> Self {
        self.provider = provider.into();
        self
    }

    pub fn with_project(mut self, project: Option<String>) -> Self {
        self.project = project;
        self
    }

    pub fn with_root(mut self, verified: bool, evidence: Option<TreeEvidenceRef>) -> Self {
        self.root_verified = verified;
        self.root_evidence = evidence;
        self
    }

    pub fn with_parent(mut self, parent: TreeParent) -> Self {
        self.parents.push(parent);
        self
    }

    pub fn out_of_scope(mut self) -> Self {
        self.in_scope = false;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeRootRef {
    pub key: String,
    pub session_id: String,
    pub verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeScope {
    pub basis: String,
    pub narrowed: bool,
    pub excluded_sessions: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TreeTotals {
    pub leaf: BucketStats,
    pub all: BucketStats,
    pub outside_leaf: BucketStats,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TreePeriodTotals {
    pub leaf: PeriodBucket,
    pub all: PeriodBucket,
    pub outside_leaf: PeriodBucket,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TreeReconciliation {
    pub all_turns: u64,
    pub leaf_turns: u64,
    pub outside_leaf_turns: u64,
    pub projected_all_turns: u64,
    pub projected_leaf_turns: u64,
    pub turns_match_projection: bool,
    pub all_cost_usd: f64,
    pub leaf_cost_usd: f64,
    pub outside_leaf_cost_usd: f64,
    pub cost_residual_usd: f64,
    pub cost_reconciled: bool,
    pub all_duration_ms: f64,
    pub leaf_duration_ms: f64,
    pub outside_leaf_duration_ms: f64,
    pub duration_residual_ms: f64,
    pub duration_reconciled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeSessionRow {
    pub key: String,
    pub session_id: String,
    pub provider: String,
    pub project: Option<String>,
    pub source_id: String,
    pub relation: String,
    pub depth: u32,
    pub parent_key: Option<String>,
    pub leaf_entry_id: Option<String>,
    pub totals: TreeTotals,
    pub period: Option<TreePeriodTotals>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeExclusion {
    pub session_key: String,
    pub session_id: String,
    pub parent_key: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeRejectedEdge {
    pub session_key: String,
    pub parent_key: String,
    pub status: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeTurnEvidence {
    pub session_key: String,
    pub session_id: String,
    pub entry_id: String,
    pub on_active_leaf: bool,
    pub selector: String,
    pub event: u32,
    pub ordinal: u32,
    pub span: SpanJson,
    pub generation: String,
    pub index_checksum: String,
    pub line_digest: String,
}

impl TreeTurnEvidence {
    fn new(key: &str, session_id: &str, turn: &RuntimeTurn) -> Self {
        Self {
            session_key: key.to_string(),
            session_id: session_id.to_string(),
            entry_id: turn.entry_id.clone(),
            on_active_leaf: turn.on_active_leaf,
            selector: turn.evidence.selector.clone(),
            event: turn.evidence.event,
            ordinal: turn.evidence.ordinal,
            span: turn.evidence.span.clone(),
            generation: turn.evidence.generation.clone(),
            index_checksum: turn.evidence.index_checksum.clone(),
            line_digest: turn.evidence.line_digest.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEvidenceSummary {
    pub header_refs: Vec<TreeEvidenceRef>,
    pub turns: Vec<TreeTurnEvidence>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeContract {
    pub consumer: String,
    pub membership: String,
    pub leaf_rule: String,
    pub cost: String,
    pub duration_vs_clock: String,
    pub missing_value_policy: String,
    pub scope: String,
    pub reopen: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeReport {
    pub rule: String,
    pub rule_version: String,
    pub generation: String,
    pub root: TreeRootRef,
    pub scope: TreeScope,
    pub basis: String,
    pub complete: bool,
    pub completeness_reasons: Vec<String>,
    pub window: Option<WindowJson>,
    pub period_field: String,
    pub cost_field: String,
    pub duration_field: String,
    pub latency_field: String,
    pub clock_fields: [String; 2],
    pub rows: Vec<TreeSessionRow>,
    pub totals: TreeTotals,
    pub period: Option<TreePeriodTotals>,
    pub reconciliation: TreeReconciliation,
    pub exclusions: Vec<TreeExclusion>,
    pub rejected_edges: Vec<TreeRejectedEdge>,
    pub evidence: TreeEvidenceSummary,
    pub contract: TreeContract,
}

fn to_period(stats: BucketStats) -> PeriodBucket {
    PeriodBucket {
        turns: stats.turns,
        cost_usd: stats.cost_usd,
        duration_ms: stats.duration_ms,
        ttft_ms: stats.ttft_ms,
        clock_union_ms: stats.clock_union_ms,
    }
}

fn in_period(window: Option<Window>, turn: &RuntimeTurn) -> bool {
    window.is_some_and(|w| turn.msg_ts_ms.is_some_and(|ts| w.contains(ts)))
}

/// Compute the evidence-backed subtree rooted at `root_key`. A wrong pin,
/// missing root, duplicate scoped key or mixed window is refused before any
/// turn is counted; rejection never falls back to a different generation.
pub fn build_tree_report(
    sessions: &[TreeSession],
    root_key: &str,
    generation: &str,
) -> Result<TreeReport> {
    let mut by_key = BTreeMap::new();
    for session in sessions {
        if by_key.insert(session.key.as_str(), session).is_some() {
            return Err(err(format!("duplicate_session_key:{}", session.key)));
        }
        if session.analytics.generation != generation
            || session.analytics.projection.generation != generation
        {
            return Err(err(format!("generation_mismatch:{}", session.key)));
        }
        let mut evidence = session
            .root_evidence
            .iter()
            .chain(session.parents.iter().flat_map(|parent| parent.evidence.iter()));
        if evidence.any(|item| item.generation != generation) {
            return Err(err(format!("evidence_generation_mismatch:{}", session.key)));
        }
    }
    let root = *by_key
        .get(root_key)
        .ok_or_else(|| err("root_session_missing"))?;
    if !root.in_scope {
        return Err(err("root_session_out_of_scope"));
    }
    let window = root.analytics.projection.window;
    if sessions
        .iter()
        .any(|s| s.in_scope && s.analytics.projection.window != window)
    {
        return Err(err("window_mismatch"));
    }

    let mut children: BTreeMap<&str, Vec<&TreeSession>> = BTreeMap::new();
    for session in sessions {
        for parent in &session.parents {
            children.entry(parent.parent_key.as_str()).or_default().push(session);
        }
    }

    let mut members: BTreeMap<&str, (u32, Option<String>)> = BTreeMap::new();
    members.insert(root_key, (0, None));
    let mut queue = VecDeque::from([root_key.to_string()]);
    let mut exclusions: Vec<TreeExclusion> = Vec::new();
    let mut rejected: Vec<TreeRejectedEdge> = Vec::new();
    let mut header_refs: Vec<TreeEvidenceRef> = Vec::new();
    let mut complete = true;
    let mut completeness_reasons: Vec<String> = Vec::new();

    if let Some(evidence) = &root.root_evidence {
        let mut pinned = evidence.clone();
        pinned.verified = pinned.verified && root.root_verified;
        header_refs.push(pinned);
    }
    if !root.root_verified {
        complete = false;
        completeness_reasons.push("root_unverified".to_string());
    }

    while let Some(key) = queue.pop_front() {
        for child in children.get(key.as_str()).map(Vec::as_slice).unwrap_or(&[]) {
            let parent = child
                .parents
                .iter()
                .find(|p| p.parent_key == key)
                .expect("child came from its parent bucket");
            if !parent.usable() {
                rejected.push(TreeRejectedEdge {
                    session_key: child.key.clone(),
                    parent_key: parent.parent_key.clone(),
                    status: parent.status.label().to_string(),
                    reason: parent.reason().to_string(),
                });
                continue;
            }
            if !child.in_scope {
                exclusions.push(TreeExclusion {
                    session_key: child.key.clone(),
                    session_id: child.session_id.clone(),
                    parent_key: Some(parent.parent_key.clone()),
                    reason: "out_of_scope".to_string(),
                });
                continue;
            }
            if members.contains_key(child.key.as_str()) {
                let mut ancestor = Some(key.as_str());
                let mut cycle = false;
                while let Some(current) = ancestor {
                    if current == child.key.as_str() {
                        cycle = true;
                        break;
                    }
                    ancestor = members.get(current).and_then(|entry| entry.1.as_deref());
                }
                let reason = if cycle { "cycle" } else { "duplicate_reachability" };
                exclusions.push(TreeExclusion {
                    session_key: child.key.clone(),
                    session_id: child.session_id.clone(),
                    parent_key: Some(parent.parent_key.clone()),
                    reason: reason.to_string(),
                });
                continue;
            }
            let depth = members
                .get(key.as_str())
                .map(|entry| entry.0 + 1)
                .unwrap_or(1);
            members.insert(child.key.as_str(), (depth, Some(key.clone())));
            header_refs.extend(parent.evidence.iter().cloned());
            queue.push_back(child.key.clone());
        }
    }

    for session in sessions {
        if members.contains_key(session.key.as_str())
            || exclusions
                .iter()
                .any(|entry| entry.session_key == session.key)
        {
            continue;
        }
        let reason = if !session.in_scope {
            "out_of_scope"
        } else {
            session
                .parents
                .iter()
                .find(|parent| !parent.usable())
                .map(|parent| parent.reason())
                .unwrap_or(if session.parents.is_empty() {
                    "no_parent_declaration"
                } else {
                    "not_reachable"
                })
        };
        exclusions.push(TreeExclusion {
            session_key: session.key.clone(),
            session_id: session.session_id.clone(),
            parent_key: session.parents.first().map(|p| p.parent_key.clone()),
            reason: reason.to_string(),
        });
        rejected.extend(session.parents.iter().filter(|p| !p.usable()).map(|p| {
            TreeRejectedEdge {
                session_key: session.key.clone(),
                parent_key: p.parent_key.clone(),
                status: p.status.label().to_string(),
                reason: p.reason().to_string(),
            }
        }));
    }
    if !exclusions.is_empty() {
        complete = false;
        completeness_reasons.push("excluded_sessions".to_string());
    }
    if !rejected.is_empty() {
        complete = false;
        completeness_reasons.push("rejected_edges".to_string());
    }

    let mut total_all = StatBuild::default();
    let mut total_leaf = StatBuild::default();
    let mut total_outside = StatBuild::default();
    let mut period_all = StatBuild::default();
    let mut period_leaf = StatBuild::default();
    let mut period_outside = StatBuild::default();
    let mut recon = TreeReconciliation::default();
    let mut turns: Vec<TreeTurnEvidence> = Vec::new();
    let mut rows: Vec<TreeSessionRow> = Vec::new();
    let mut all_ns = 0i128;
    let mut leaf_ns = 0i128;
    let mut outside_ns = 0i128;

    for (key, (depth, parent_key)) in &members {
        let session = by_key[*key];
        let projection = &session.analytics.projection;
        let mut local_all = StatBuild::default();
        let mut local_leaf = StatBuild::default();
        let mut local_outside = StatBuild::default();
        let mut local_period_all = StatBuild::default();
        let mut local_period_leaf = StatBuild::default();
        let mut local_period_outside = StatBuild::default();
        recon.projected_all_turns += projection.counts.turns_all_branches as u64;
        recon.projected_leaf_turns += projection.counts.turns_active_leaf as u64;
        for turn in &projection.runtime {
            total_all.add(turn, window);
            local_all.add(turn, window);
            if in_period(window, turn) {
                period_all.add(turn, window);
                local_period_all.add(turn, window);
            }
            if turn.on_active_leaf {
                total_leaf.add(turn, window);
                local_leaf.add(turn, window);
                if in_period(window, turn) {
                    period_leaf.add(turn, window);
                    local_period_leaf.add(turn, window);
                }
            } else {
                total_outside.add(turn, window);
                local_outside.add(turn, window);
                if in_period(window, turn) {
                    period_outside.add(turn, window);
                    local_period_outside.add(turn, window);
                }
            }
            if let Some(cost) = turn.cost_total_usd.filter(|value| value.is_finite()) {
                recon.all_cost_usd += cost;
                if turn.on_active_leaf {
                    recon.leaf_cost_usd += cost;
                } else {
                    recon.outside_leaf_cost_usd += cost;
                }
            }
            if let Some(duration) = turn.duration_ms.filter(|v| v.is_finite() && *v >= 0.0) {
                let ns = duration_ns(duration);
                all_ns += ns;
                if turn.on_active_leaf {
                    leaf_ns += ns;
                } else {
                    outside_ns += ns;
                }
            }
            turns.push(TreeTurnEvidence::new(key, &session.session_id, turn));
        }
        let local_totals = TreeTotals {
            leaf: local_leaf.finish(),
            all: local_all.finish(),
            outside_leaf: local_outside.finish(),
        };
        let period = window.map(|_| TreePeriodTotals {
            all: to_period(local_period_all.finish()),
            leaf: to_period(local_period_leaf.finish()),
            outside_leaf: to_period(local_period_outside.finish()),
        });
        rows.push(TreeSessionRow {
            key: key.to_string(),
            session_id: session.session_id.clone(),
            provider: session.provider.clone(),
            project: session.project.clone(),
            source_id: projection.source_id.clone(),
            relation: if parent_key.is_none() { "root" } else { "descendant" }.to_string(),
            depth: *depth,
            parent_key: parent_key.as_deref().map(str::to_string),
            leaf_entry_id: projection.active_leaf.entry_id.clone(),
            totals: local_totals,
            period,
        });
    }

    let totals = TreeTotals {
        leaf: total_leaf.finish(),
        all: total_all.finish(),
        outside_leaf: total_outside.finish(),
    };
    let period = window.map(|_| TreePeriodTotals {
        all: to_period(period_all.finish()),
        leaf: to_period(period_leaf.finish()),
        outside_leaf: to_period(period_outside.finish()),
    });
    recon.all_turns = totals.all.coverage.turns;
    recon.leaf_turns = totals.leaf.coverage.turns;
    recon.outside_leaf_turns = totals.outside_leaf.coverage.turns;
    recon.turns_match_projection = recon.all_turns == recon.projected_all_turns
        && recon.leaf_turns == recon.projected_leaf_turns
        && recon.all_turns == recon.leaf_turns + recon.outside_leaf_turns;
    recon.cost_residual_usd = recon.all_cost_usd - recon.leaf_cost_usd - recon.outside_leaf_cost_usd;
    recon.cost_reconciled = recon.cost_residual_usd.abs() <= AMOUNT_EPSILON;
    recon.all_duration_ms = ns_to_ms(all_ns);
    recon.leaf_duration_ms = ns_to_ms(leaf_ns);
    recon.outside_leaf_duration_ms = ns_to_ms(outside_ns);
    recon.duration_residual_ms = ns_to_ms(all_ns - leaf_ns - outside_ns);
    recon.duration_reconciled = all_ns - leaf_ns - outside_ns == 0;

    Ok(TreeReport {
        rule: TREE_RULE.to_string(),
        rule_version: TREE_VERSION.to_string(),
        generation: generation.to_string(),
        root: TreeRootRef {
            key: root_key.to_string(),
            session_id: root.session_id.clone(),
            verified: root.root_verified,
        },
        scope: TreeScope {
            basis: "indexed_in_scope".to_string(),
            narrowed: sessions.iter().any(|session| !session.in_scope),
            excluded_sessions: exclusions.len() as u64,
        },
        basis: "evidence_backed_subset".to_string(),
        complete,
        completeness_reasons,
        window: WindowJson::from_window(window),
        period_field: PERIOD_FIELD.to_string(),
        cost_field: COST_FIELD.to_string(),
        duration_field: DURATION_FIELD.to_string(),
        latency_field: LATENCY_FIELD.to_string(),
        clock_fields: [CLOCK_START_FIELD.to_string(), CLOCK_END_FIELD.to_string()],
        rows,
        totals,
        period,
        reconciliation: recon,
        exclusions,
        rejected_edges: rejected,
        evidence: TreeEvidenceSummary {
            header_refs,
            turns,
        },
        contract: TreeContract {
            consumer: "ase-tree-analytics".to_string(),
            membership: "verified root plus verified delegation edges only; no path, basename, proximity, entry id or claim inference".to_string(),
            leaf_rule: "each journal's own active leaf from the pinned projection; no shared entry id is applied across sessions".to_string(),
            cost: "nominal message.usage.cost.total stored by the producer; no repricing, no stats.db, not an invoice".to_string(),
            duration_vs_clock: "duration = fixed-point sum of message.duration; clock = union of [message.timestamp, message.completedAt) across sessions".to_string(),
            missing_value_policy: "missing/invalid producer fields count in coverage and are excluded from sums, never zero-filled".to_string(),
            scope: "root and filters only narrow the indexed in-scope set; totals cover the evidence-backed subset".to_string(),
            reopen: "reopen_tree recomputes each included projection from the same pinned generation before totals are trusted".to_string(),
        },
    })
}

/// True only when every per-mode reconciliation invariant holds.
pub fn reconciled(report: &TreeReport) -> bool {
    let reconciliation = &report.reconciliation;
    reconciliation.turns_match_projection
        && reconciliation.cost_reconciled
        && reconciliation.duration_reconciled
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TreeReopenSource {
    pub key: String,
    pub source_id: String,
    pub status: String,
    pub runtime_checked: u32,
    pub runtime_verified: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TreeReopenReport {
    pub status: String,
    pub generation: String,
    pub sources: Vec<TreeReopenSource>,
    pub errors: Vec<String>,
}

/// Recompute every projection that contributed a turn. Bytes are supplied by
/// the caller from the same pinned address; a missing source, wrong pin or
/// changed byte makes the whole report `stale` rather than relabelling it.
pub fn reopen_tree(
    sessions: &[TreeSession],
    report: &TreeReport,
    raws: &BTreeMap<String, Vec<u8>>,
    generation: &str,
) -> TreeReopenReport {
    let included: BTreeSet<&str> = report.rows.iter().map(|row| row.key.as_str()).collect();
    let mut result = TreeReopenReport {
        status: "verified".to_string(),
        generation: generation.to_string(),
        ..TreeReopenReport::default()
    };
    for session in sessions
        .iter()
        .filter(|session| included.contains(session.key.as_str()))
    {
        let source_id = &session.analytics.projection.source_id;
        let Some(bytes) = raws.get(source_id) else {
            result.status = "stale".to_string();
            result.errors.push(format!("source_missing:{source_id}"));
            continue;
        };
        let check: ReopenReport = reopen_bytes(&session.analytics.projection, bytes, generation);
        result.sources.push(TreeReopenSource {
            key: session.key.clone(),
            source_id: source_id.clone(),
            status: check.status.clone(),
            runtime_checked: check.runtime_checked,
            runtime_verified: check.runtime_verified,
        });
        for error in check.errors {
            result.errors.push(format!("{source_id}:{error}"));
        }
        if check.status != "verified" {
            result.status = "stale".to_string();
        }
    }
    result
}
