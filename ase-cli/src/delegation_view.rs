//! Delegation views over one address snapshot.
//!
//! Project keys come from the publication's recorded OMP roots and the same
//! layout classifier the work commands use; when they are unavailable the
//! delegation rule still runs and cross-project is reported as unknown.
//! Relations reopen header spans only to label evidence as reopened, and a
//! locator is emitted only when both endpoint headers verify.

use ase_core::{RawStore, Result};
use ase_delegation::{
    Declaration, Edge, SessionInput, SessionRef, Status, TargetKey, RULE_NAME, RULE_VERSION,
};
use ase_index::{FsRawStore, Index};
use ase_ingest::util::fnv64;
use ase_postings::Publication;
use ase_work::layout::{self, JournalPath};
use ase_work::util::relpath;
use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::show::span_label;

pub(crate) struct DelegationView {
    pub(crate) inputs: Vec<SessionInput>,
    pub(crate) project_scope: Value,
}

/// Opaque project key per indexed file, plus why the labels are unavailable.
fn project_labels(
    idx: &Index,
    published: Option<&Publication>,
) -> (BTreeMap<u32, String>, Value) {
    let Some(published) = published else {
        return (
            BTreeMap::new(),
            json!({"status": "unavailable", "reason": "no_publication"}),
        );
    };
    let roots: Vec<String> = published
        .manifest
        .sources
        .iter()
        .filter(|source| source.provider == "omp" && source.status == "indexed")
        .map(|source| source.root.clone())
        .collect();
    if roots.is_empty() {
        return (
            BTreeMap::new(),
            json!({"status": "unavailable", "reason": "no_recorded_omp_roots"}),
        );
    }
    let mut paths = Vec::new();
    let mut file_by_rel = BTreeMap::new();
    for file_id in 0..idx.file_count {
        let Ok(file) = idx.file(file_id) else { continue };
        if file.provider().label() != "omp" {
            continue;
        }
        let Some((root, rel)) = roots
            .iter()
            .find_map(|root| relpath(file.path(), root).map(|rel| (root.clone(), rel)))
        else {
            continue;
        };
        file_by_rel.insert((root.clone(), rel.clone()), file_id);
        paths.push(JournalPath { root, rel });
    }
    let selection = match layout::classify(&paths, None) {
        Ok(selection) => selection,
        Err(e) => {
            return (
                BTreeMap::new(),
                json!({"status": "unavailable", "reason": e.to_string()}),
            )
        }
    };
    let mut labels = BTreeMap::new();
    for file in &selection.files {
        if let Some(file_id) = file_by_rel.get(&(file.root.clone(), file.rel.clone())) {
            // A direct root already names the project; a collection root needs
            // its project directory appended to stay scoped to that root.
            let project = if file.layout == layout::DIRECT {
                file.root.clone()
            } else {
                format!("{}/{}", file.root, file.project)
            };
            labels.insert(*file_id, project);
        }
    }
    let report = json!({
        "status": "classified",
        "roots": roots.len(),
        "journals": labels.len(),
        "layout": selection.mode,
    });
    (labels, report)
}

/// Build the rule inputs from indexed session metadata only.
pub(crate) fn delegation_inputs(
    idx: &Index,
    published: Option<&Publication>,
) -> Result<DelegationView> {
    let (labels, project_scope) = project_labels(idx, published);
    let mut inputs = Vec::with_capacity(idx.session_count as usize);
    for session_idx in 0..idx.session_count {
        let session = idx.session(session_idx)?;
        let file = idx.file(session.file())?;
        let provider = file.provider().label().to_string();
        let header_span = span_label(idx.event(session.header())?.span());
        let declared = session.parent_id();
        let declaration = if declared.is_empty() {
            None
        } else if session.path_derived() {
            let path_segment = std::path::Path::new(file.path())
                .parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str())
                .map(str::to_string);
            Some(Declaration {
                declared_id: declared.to_string(),
                kind: ase_delegation::ObservationKind::PathDerived,
                field: "source.path.parent_directory",
                payload_span: None,
                path_segment,
            })
        } else {
            Some(Declaration {
                declared_id: declared.to_string(),
                kind: ase_delegation::ObservationKind::PayloadField,
                field: if provider == "codex" {
                    "codex.session_meta.parent"
                } else {
                    "omp.parentSession"
                },
                payload_span: Some(header_span.clone()),
                path_segment: None,
            })
        };
        inputs.push(SessionInput {
            session: SessionRef {
                session_idx,
                id: session.id().to_string(),
                file_id: session.file(),
                path: file.path().to_string(),
                provider,
                header_span,
                project: labels.get(&session.file()).cloned(),
            },
            declaration,
        });
    }
    Ok(DelegationView { inputs, project_scope })
}

fn declaration_value(declaration: &Declaration, key: &TargetKey) -> Value {
    let path = key.path();
    json!({
        "declared_id": &declaration.declared_id,
        "observation": declaration.kind.label(),
        "field": declaration.field,
        "payload_span": &declaration.payload_span,
        "path_segment": &declaration.path_segment,
        "target_form": key.form(),
        "path": path.map(|path| json!({
            "form": path.form,
            "normalized": &path.normalized,
            "comparison": path.comparison(),
        })),
        "unsupported_reason": key.unsupported_reason(),
    })
}

fn session_value(session: &SessionRef) -> Value {
    json!({
        "session_id": &session.id,
        "session_idx": session.session_idx,
        "file_id": session.file_id,
        "path": &session.path,
        "provider": &session.provider,
        "project": &session.project,
        "header_span": &session.header_span,
    })
}

/// Reopen one header span and report whether the indexed digest still matches.
fn verified_header(
    idx: &Index,
    store: &FsRawStore,
    session: &SessionRef,
) -> (Option<u32>, Option<String>, bool) {
    let Ok(view) = idx.session(session.session_idx) else {
        return (None, None, false);
    };
    let header = view.header();
    let Ok(event) = idx.event(header) else {
        return (Some(header), None, false);
    };
    let span = event.span();
    let Ok(file) = idx.file(session.file_id) else {
        return (Some(header), None, false);
    };
    if crate::index_scope::guard_indexed_source(file.path()).is_err() {
        return (Some(header), Some(span_label(span)), false);
    }
    let verified = store
        .span(span)
        .map(|bytes| fnv64(&bytes) == event.hash())
        .unwrap_or(false);
    (Some(header), Some(span_label(span)), verified)
}

/// Evidence row for one header, built from one reopen result.
fn header_evidence(
    role: &str,
    session: &SessionRef,
    checked: (Option<u32>, Option<String>, bool),
) -> Value {
    let (event, span, verified) = checked;
    json!({
        "role": role,
        "session_id": &session.id,
        "file_id": session.file_id,
        "path": &session.path,
        "event": event,
        "span": span,
        "span_verified": verified,
    })
}

fn reopened_target(
    session: &SessionRef,
    verified: bool,
    span: Option<&str>,
    index_label: &str,
    generation: Option<&str>,
) -> Value {
    json!({
        "session_id": &session.id,
        "session_idx": session.session_idx,
        "file_id": session.file_id,
        "path": &session.path,
        "provider": &session.provider,
        "project": &session.project,
        "header_span": span,
        "span_verified": verified,
        "locator": if verified { span.map(|span| json!({"span": span, "index": index_label, "generation": generation})) } else { None },
    })
}

fn basis_label(key: &TargetKey) -> Value {
    match key {
        TargetKey::SessionId => json!("session_id"),
        TargetKey::FilePath(path) => json!(path.form),
        TargetKey::UnsupportedPath(_) => Value::Null,
    }
}

fn parent_relation(
    idx: &Index,
    store: &FsRawStore,
    edge: &Edge,
    index_label: &str,
    generation: Option<&str>,
) -> Value {
    let kind = match edge.status {
        Status::Linked => "parent_session",
        Status::UnlinkedAbsent => "unresolved_parent",
        Status::UnlinkedAmbiguous => "ambiguous_parent",
        Status::UnlinkedSelf => "self_parent",
        Status::UnlinkedUnsupported => "unsupported_parent",
    };
    let declaration_check = verified_header(idx, store, &edge.from);
    let declaration_verified = declaration_check.2;
    let mut evidence = vec![header_evidence("declaration", &edge.from, declaration_check)];
    let target_id = edge.target.as_ref().map(|target| target.id.clone());
    let mut target_session = Value::Null;
    if let Some(target) = &edge.target {
        let target_check = verified_header(idx, store, target);
        let target_verified = target_check.2;
        let span = target_check.1.clone();
        evidence.push(header_evidence("target", target, target_check));
        let linked_verified = declaration_verified && target_verified;
        target_session = reopened_target(
            target,
            linked_verified,
            span.as_deref(),
            index_label,
            generation,
        );
    }
    let candidates = edge
        .candidates
        .iter()
        .map(|candidate| {
            let checked = verified_header(idx, store, candidate);
            let mut value = session_value(candidate);
            value["span_verified"] = json!(checked.2);
            value["locator"] = Value::Null;
            if let Some(span) = checked.1 {
                value["header_span"] = json!(span);
            }
            value
        })
        .collect::<Vec<Value>>();
    json!({
        "kind": kind,
        "target": target_id.or_else(|| Some(edge.declaration.declared_id.clone())),
        "target_session": target_session,
        "candidates": candidates,
        "source_field": edge.declaration.field,
        "declaration": declaration_value(&edge.declaration, &edge.target_key),
        "basis": basis_label(&edge.target_key),
        "link_status": edge.status.label(),
        "cross_project": edge.cross_project,
        "cross_provider": edge.cross_provider,
        "reason": &edge.reason,
        "evidence": evidence,
        "rule": { "name": RULE_NAME, "version": RULE_VERSION }
    })
}

fn child_relation(
    idx: &Index,
    store: &FsRawStore,
    edge: &Edge,
    index_label: &str,
    generation: Option<&str>,
) -> Value {
    let child_check = verified_header(idx, store, &edge.from);
    let child_verified = child_check.2;
    let mut parent_session = Value::Null;
    let mut evidence = vec![header_evidence("child_declaration", &edge.from, child_check)];
    if let Some(target) = edge.target.as_ref() {
        let parent_check = verified_header(idx, store, target);
        let parent_verified = parent_check.2;
        let span = parent_check.1.clone();
        evidence.push(header_evidence("parent", target, parent_check));
        parent_session = reopened_target(
            target,
            child_verified && parent_verified,
            span.as_deref(),
            index_label,
            generation,
        );
    }
    let mut child = session_value(&edge.from);
    child["span_verified"] = json!(child_verified);
    child["locator"] = Value::Null;
    json!({
        "kind": "child_session",
        "target": edge.from.id.clone(),
        "target_session": child,
        "parent_session": parent_session,
        "source_field": edge.declaration.field,
        "declaration": declaration_value(&edge.declaration, &edge.target_key),
        "basis": basis_label(&edge.target_key),
        "link_status": edge.status.label(),
        "cross_project": edge.cross_project,
        "cross_provider": edge.cross_provider,
        "reason": "the child's declared parent resolves to this session by the delegation rule",
        "evidence": evidence,
        "rule": { "name": RULE_NAME, "version": RULE_VERSION }
    })
}

/// Forward and reverse relations for one resolved session. Reverse relations
/// exist only for linked declarations; nothing is inferred for absent,
/// ambiguous, self or unsupported ones.
pub(crate) fn session_relations(
    idx: &Index,
    store: &FsRawStore,
    view: &DelegationView,
    session_idx: u32,
    index_label: &str,
    generation: Option<&str>,
) -> Vec<Value> {
    let audit = ase_delegation::audit(&view.inputs);
    let mut out = Vec::new();
    if let Some(edge) = audit
        .edges
        .iter()
        .find(|edge| edge.from.session_idx == session_idx)
    {
        out.push(parent_relation(idx, store, edge, index_label, generation));
    }
    for edge in &audit.edges {
        if edge.status != Status::Linked {
            continue;
        }
        let linked_here = edge
            .target
            .as_ref()
            .map(|target| target.session_idx == session_idx)
            .unwrap_or(false);
        if linked_here {
            out.push(child_relation(idx, store, edge, index_label, generation));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use ase_delegation::classify_target;

    #[test]
    fn declaration_forms_are_read_lexically() {
        assert_eq!(classify_target("plain-session-id").form(), "session_id");
        assert_eq!(classify_target("C:\\SYNTHETIC\\parent.jsonl").form(), "file_path");
        assert_eq!(classify_target("C:/SYNTHETIC/parent.jsonl").form(), "file_path");
        assert_eq!(classify_target("\\\\server\\share\\parent.jsonl").form(), "file_path");
        assert_eq!(classify_target("/srv/project/parent.jsonl").form(), "file_path");
        assert_eq!(classify_target("..\\parent.jsonl").form(), "unsupported_path");
        assert_eq!(classify_target("C:parent.jsonl").form(), "unsupported_path");
    }
}
