//! Candidate selection for the pinned session-tree report.
//!
//! Index metadata narrows the raw work set but never establishes membership:
//! candidate edges are reopened before a session can enter the report.

use ase_delegation::{audit, Audit, Edge, SessionInput, Status};
use ase_work::TreeParent;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) struct TreeWorkPlan {
    audit: Audit,
    root_idx: u32,
    candidate_sessions: BTreeSet<u32>,
    edge_sources: BTreeSet<u32>,
    cycle_sessions: BTreeSet<u32>,
}

impl TreeWorkPlan {
    pub(super) fn new(inputs: &[SessionInput], root_idx: u32) -> Self {
        let audit = audit(inputs);
        let mut children_by_parent: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for edge in &audit.edges {
            if edge.status == Status::Linked {
                if let Some(target) = &edge.target {
                    children_by_parent
                        .entry(target.session_idx)
                        .or_default()
                        .push(edge.from.session_idx);
                }
            }
        }

        let mut candidate_sessions = BTreeSet::from([root_idx]);
        let mut queue = VecDeque::from([root_idx]);
        while let Some(parent) = queue.pop_front() {
            for child in children_by_parent
                .get(&parent)
                .map(Vec::as_slice)
                .unwrap_or(&[])
            {
                if candidate_sessions.insert(*child) {
                    queue.push_back(*child);
                }
            }
        }

        let edge_sources = audit
            .edges
            .iter()
            .filter(|edge| edge_may_affect_candidates(edge, &candidate_sessions))
            .map(|edge| edge.from.session_idx)
            .collect();
        let cycle_sessions = linked_cycle_sessions(&audit.edges);

        Self {
            audit,
            root_idx,
            candidate_sessions,
            edge_sources,
            cycle_sessions,
        }
    }

    pub(super) fn edges(&self) -> &[Edge] {
        &self.audit.edges
    }

    pub(super) fn edge_sources(&self) -> &BTreeSet<u32> {
        &self.edge_sources
    }


    pub(super) fn accepted_sessions(
        &self,
        checked_parents: &BTreeMap<u32, TreeParent>,
    ) -> BTreeSet<u32> {
        let mut children_by_parent: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for edge in &self.audit.edges {
            let Some(target) = &edge.target else {
                continue;
            };
            let Some(parent) = checked_parents.get(&edge.from.session_idx) else {
                continue;
            };
            if edge.status == Status::Linked
                && parent.status == ase_work::TreeLinkStatus::Verified
                && parent.declaration_verified
                && parent.target_verified
            {
                children_by_parent
                    .entry(target.session_idx)
                    .or_default()
                    .push(edge.from.session_idx);
            }
        }

        let mut accepted = BTreeSet::from([self.root_idx]);
        let mut queue = VecDeque::from([self.root_idx]);
        while let Some(parent) = queue.pop_front() {
            for child in children_by_parent
                .get(&parent)
                .map(Vec::as_slice)
                .unwrap_or(&[])
            {
                if accepted.insert(*child) {
                    queue.push_back(*child);
                }
            }
        }
        accepted
    }

    pub(super) fn pruned_session_reasons(&self) -> BTreeMap<u32, &'static str> {
        let mut reasons = BTreeMap::new();
        for session in &self.audit.sessions_without_parent {
            if !self.candidate_sessions.contains(&session.session_idx) {
                reasons.insert(session.session_idx, "no_parent_declaration");
            }
        }
        for edge in &self.audit.edges {
            if self.edge_sources.contains(&edge.from.session_idx) {
                continue;
            }
            let reason = if self.cycle_sessions.contains(&edge.from.session_idx) {
                "cycle"
            } else {
                match edge.status {
                    Status::Linked => "not_reachable",
                    Status::UnlinkedAbsent => "unresolved",
                    Status::UnlinkedAmbiguous => "ambiguous",
                    Status::UnlinkedSelf => "self",
                    Status::UnlinkedUnsupported => "unsupported",
                }
            };
            reasons.insert(edge.from.session_idx, reason);
        }
        reasons
    }

    pub(super) fn pruned_edge_reasons(&self) -> Vec<(u32, &'static str)> {
        self.audit
            .edges
            .iter()
            .filter(|edge| !self.edge_sources.contains(&edge.from.session_idx))
            .filter_map(|edge| {
                let reason = match edge.status {
                    Status::Linked if self.cycle_sessions.contains(&edge.from.session_idx) => {
                        Some("cycle")
                    }
                    Status::UnlinkedAmbiguous => Some("ambiguous"),
                    Status::UnlinkedSelf => Some("self"),
                    _ => None,
                }?;
                Some((edge.from.session_idx, reason))
            })
            .collect()
    }
}

fn edge_may_affect_candidates(edge: &Edge, candidates: &BTreeSet<u32>) -> bool {
    if candidates.contains(&edge.from.session_idx) {
        return true;
    }
    match edge.status {
        Status::Linked => edge
            .target
            .as_ref()
            .is_some_and(|target| candidates.contains(&target.session_idx)),
        Status::UnlinkedAmbiguous => edge
            .candidates
            .iter()
            .any(|candidate| candidates.contains(&candidate.session_idx)),
        // An absent or unsupported edge cannot be excluded using pinned
        // metadata. Keep it for conservative diagnostics.
        Status::UnlinkedAbsent | Status::UnlinkedUnsupported => true,
        Status::UnlinkedSelf => false,
    }
}

fn linked_cycle_sessions(edges: &[Edge]) -> BTreeSet<u32> {
    let parent_by_child: BTreeMap<u32, u32> = edges
        .iter()
        .filter(|edge| edge.status == Status::Linked)
        .filter_map(|edge| {
            edge.target
                .as_ref()
                .map(|target| (edge.from.session_idx, target.session_idx))
        })
        .collect();
    let mut cycles = BTreeSet::new();
    let mut finished = BTreeSet::new();
    for start in parent_by_child.keys() {
        if finished.contains(start) {
            continue;
        }
        let mut path = Vec::new();
        let mut positions = BTreeMap::new();
        let mut current = *start;
        loop {
            if finished.contains(&current) {
                break;
            }
            if let Some(position) = positions.get(&current) {
                cycles.extend(path[*position..].iter().copied());
                break;
            }
            positions.insert(current, path.len());
            path.push(current);
            let Some(parent) = parent_by_child.get(&current) else {
                break;
            };
            current = *parent;
        }
        finished.extend(path);
    }
    cycles
}
