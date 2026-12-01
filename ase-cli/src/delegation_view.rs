//! Delegation views over one address snapshot.
//!
//! Project keys come from the publication's recorded OMP roots and the same
//! layout classifier the work commands use; when they are unavailable the
//! delegation rule still runs and cross-project is reported as unknown.
//! Relations reopen header spans only to label evidence as reopened, and a
//! locator is emitted only when both endpoint headers verify.

use ase_core::{RawStore, Result};
use ase_delegation::{
    Declaration, Edge, ObservationKind, SessionInput, SessionRef, Status, TargetKey, RULE_NAME,
    RULE_VERSION,
};
use ase_index::Index;
use ase_ingest::util::fnv64;
use ase_postings::Publication;
use ase_work::layout::{self, JournalPath};
use ase_work::util::relpath;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

use crate::show::span_label;
use crate::session_nav::declared_session_id;

pub(crate) struct DelegationView {
    pub(crate) inputs: Vec<SessionInput>,
    pub(crate) project_scope: Value,
}
#[derive(Clone, Debug)]
pub(crate) struct TreeParentRelation {
    pub(crate) relation: Value,
    pub(crate) target_locator_ready: bool,
}

#[derive(Clone, Debug)]
struct HeaderVerification {
    event: Option<u32>,
    span: Option<String>,
    verified: bool,
    locator_ready: bool,
}

type HeaderCache = BTreeMap<u32, HeaderVerification>;


const FILENAME_CANDIDATE_RULE_NAME: &str = "parent-session-filename-candidate";
const FILENAME_CANDIDATE_RULE_VERSION: &str = "filename-candidate-v1";

struct FilenameCandidateFile {
    project: Option<String>,
    sessions: Vec<usize>,
}

/// Index exact OMP basenames from this address for opt-in diagnostics only.
pub(crate) struct FilenameCandidateIndex {
    by_basename: HashMap<String, Vec<FilenameCandidateFile>>,
}

impl FilenameCandidateIndex {
    pub(crate) fn new(idx: &Index, inputs: &[SessionInput]) -> Result<Self> {
        let mut sessions_by_file = vec![Vec::new(); idx.file_count as usize];
        for (position, input) in inputs.iter().enumerate() {
            if input.session.provider != "omp" {
                continue;
            }
            if let Some(sessions) = sessions_by_file.get_mut(input.session.file_id as usize) {
                sessions.push(position);
            }
        }

        let mut by_basename =
            HashMap::<String, Vec<FilenameCandidateFile>>::with_capacity(idx.file_count as usize);
        for file_id in 0..idx.file_count {
            let file = idx.file(file_id)?;
            if file.provider().label() != "omp" {
                continue;
            }
            let basename = file
                .path()
                .rsplit(|separator| separator == '/' || separator == '\\')
                .next()
                .unwrap_or("");
            if basename.is_empty() {
                continue;
            }
            let sessions = sessions_by_file
                .get_mut(file_id as usize)
                .map(std::mem::take)
                .unwrap_or_default();
            let project = sessions
                .first()
                .and_then(|position| inputs.get(*position))
                .and_then(|input| input.session.project.clone());
            by_basename
                .entry(basename.to_string())
                .or_default()
                .push(FilenameCandidateFile { project, sessions });
        }
        Ok(Self { by_basename })
    }

    pub(crate) fn diagnostic(&self, inputs: &[SessionInput], edge: &Edge) -> Value {
        let applicable = edge.from.provider == "omp"
            && edge.declaration.kind == ObservationKind::PayloadField
            && edge.declaration.field == "omp.parentSession"
            && matches!(&edge.target_key, TargetKey::SessionId);
        if !applicable {
            return json!({
                "rule": {
                    "name": FILENAME_CANDIDATE_RULE_NAME,
                    "version": FILENAME_CANDIDATE_RULE_VERSION
                },
                "status": "not_applicable",
                "reason": "only bare OMP parentSession payload values are diagnosed",
                "evidence_scope": "indexed_only",
                "decision": "diagnostic_only",
                "candidate_file_count": 0,
                "candidate_session_count": 0,
                "candidates": []
            });
        }

        let files = self
            .by_basename
            .get(&edge.declaration.declared_id)
            .map(|files| files.as_slice())
            .unwrap_or(&[]);
        let candidate_session_count = files.iter().map(|file| file.sessions.len()).sum::<usize>();
        let status = if files.is_empty() {
            "no_candidate"
        } else if files.len() > 1 || candidate_session_count > 1 {
            "ambiguous_candidate"
        } else if candidate_session_count == 0 {
            "insufficient_evidence"
        } else {
            "candidate"
        };
        let reason = match status {
            "no_candidate" => "no indexed in-scope OMP file has this exact basename",
            "ambiguous_candidate" => {
                "multiple indexed file or session candidates match; none is selected"
            }
            "insufficient_evidence" => {
                "an indexed file matches but has no indexed session identity"
            }
            _ => "one indexed file and session match; basename evidence never links a parent",
        };
        let candidates = files
            .iter()
            .map(|file| {
                let sessions = file
                    .sessions
                    .iter()
                    .filter_map(|position| inputs.get(*position))
                    .map(|input| {
                        json!({
                            "session_id": &input.session.id,
                            "session_idx": input.session.session_idx
                        })
                    })
                    .collect::<Vec<Value>>();
                json!({
                    "basename": &edge.declaration.declared_id,
                    "project": &file.project,
                    "sessions": sessions
                })
            })
            .collect::<Vec<Value>>();
        json!({
            "rule": {
                "name": FILENAME_CANDIDATE_RULE_NAME,
                "version": FILENAME_CANDIDATE_RULE_VERSION
            },
            "status": status,
            "reason": reason,
            "evidence_scope": "indexed_only",
            "decision": "diagnostic_only",
            "candidate_file_count": files.len(),
            "candidate_session_count": candidate_session_count,
            "candidates": candidates
        })
    }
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

/// Reopen one header span once per relation batch and memoize its evidence.
fn verified_header(
    idx: &Index,
    store: &dyn RawStore,
    session: &SessionRef,
    cache: &mut HeaderCache,
) -> HeaderVerification {
    if let Some(checked) = cache.get(&session.session_idx) {
        return checked.clone();
    }
    let mut checked = HeaderVerification {
        event: None,
        span: None,
        verified: false,
        locator_ready: false,
    };
    if let Ok(index_session) = idx.session(session.session_idx) {
        let header = index_session.header();
        checked.event = Some(header);
        if let (Ok(event), Ok(file)) = (idx.event(header), idx.file(session.file_id)) {
            let span = event.span();
            checked.span = Some(span_label(span));
            if event.session() == session.session_idx
                && index_session.file() == session.file_id
                && span.file == session.file_id
                && crate::index_scope::guard_indexed_source(file.path()).is_ok()
            {
                if let Ok(raw) = store.span(span) {
                    checked.verified = fnv64(&raw) == event.hash();
                    checked.locator_ready = checked.verified
                        && !index_session.path_derived()
                        && !session.id.is_empty()
                        && idx.sessions_with_id(&session.id).len() == 1
                        && declared_session_id(file.provider(), &raw).as_deref()
                            == Some(session.id.as_str());
                }
            }
        }
    }
    cache.insert(session.session_idx, checked.clone());
    checked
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
    store: &dyn RawStore,
    edge: &Edge,
    index_label: &str,
    generation: Option<&str>,
    inputs: &[SessionInput],
    filename_candidates: Option<&FilenameCandidateIndex>,
    cache: &mut HeaderCache,
) -> Value {
    let kind = match edge.status {
        Status::Linked => "parent_session",
        Status::UnlinkedAbsent => "unresolved_parent",
        Status::UnlinkedAmbiguous => "ambiguous_parent",
        Status::UnlinkedSelf => "self_parent",
        Status::UnlinkedUnsupported => "unsupported_parent",
    };
    let declaration_check = verified_header(idx, store, &edge.from, cache);
    let declaration_verified = declaration_check.verified;
    let mut evidence = vec![header_evidence(
        "declaration",
        &edge.from,
        (
            declaration_check.event,
            declaration_check.span.clone(),
            declaration_check.verified,
        ),
    )];
    let target_id = edge.target.as_ref().map(|target| target.id.clone());
    let mut target_session = Value::Null;
    if let Some(target) = &edge.target {
        let target_check = verified_header(idx, store, target, cache);
        let span = target_check.span.clone();
        evidence.push(header_evidence(
            "target",
            target,
            (
                target_check.event,
                target_check.span,
                target_check.verified,
            ),
        ));
        let linked_verified = declaration_verified && target_check.verified;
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
            let checked = verified_header(idx, store, candidate, cache);
            let mut value = session_value(candidate);
            value["span_verified"] = json!(checked.verified);
            value["locator"] = Value::Null;
            if let Some(span) = checked.span {
                value["header_span"] = json!(span);
            }
            value
        })
        .collect::<Vec<Value>>();
    let mut relation = json!({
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
    });
    if let Some(filename_candidates) = filename_candidates {
        relation["filename_diagnostic"] = filename_candidates.diagnostic(inputs, edge);
    }
    relation
}

fn child_relation(
    idx: &Index,
    store: &dyn RawStore,
    edge: &Edge,
    index_label: &str,
    generation: Option<&str>,
    inputs: &[SessionInput],
    filename_candidates: Option<&FilenameCandidateIndex>,
    cache: &mut HeaderCache,
) -> Value {
    let child_check = verified_header(idx, store, &edge.from, cache);
    let child_verified = child_check.verified;
    let mut parent_session = Value::Null;
    let mut evidence = vec![header_evidence(
        "child_declaration",
        &edge.from,
        (child_check.event, child_check.span.clone(), child_check.verified),
    )];
    if let Some(target) = edge.target.as_ref() {
        let parent_check = verified_header(idx, store, target, cache);
        let span = parent_check.span.clone();
        evidence.push(header_evidence(
            "parent",
            target,
            (
                parent_check.event,
                parent_check.span,
                parent_check.verified,
            ),
        ));
        parent_session = reopened_target(
            target,
            child_verified && parent_check.verified,
            span.as_deref(),
            index_label,
            generation,
        );
    }
    let mut child = session_value(&edge.from);
    child["span_verified"] = json!(child_verified);
    child["locator"] = Value::Null;
    let mut relation = json!({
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
    });
    if let Some(filename_candidates) = filename_candidates {
        relation["filename_diagnostic"] = filename_candidates.diagnostic(inputs, edge);
    }
    relation
}

/// Forward and reverse relations for one resolved session. Reverse relations
/// exist only for linked declarations; nothing is inferred for absent,
/// ambiguous, self or unsupported ones.
pub(crate) fn tree_parent_relations(
    idx: &Index,
    store: &dyn RawStore,
    view: &DelegationView,
    edges: &[Edge],
    children: &std::collections::BTreeSet<u32>,
    index_label: &str,
    generation: &str,
) -> Result<BTreeMap<u32, TreeParentRelation>> {
    let mut header_cache = HeaderCache::new();
    let mut out = BTreeMap::new();
    for edge in edges {
        if !children.contains(&edge.from.session_idx) {
            continue;
        }
        let relation = parent_relation(
            idx,
            store,
            edge,
            index_label,
            Some(generation),
            &view.inputs,
            None,
            &mut header_cache,
        );
        let target_locator_ready = edge.target.as_ref().is_some_and(|target| {
            verified_header(idx, store, target, &mut header_cache).locator_ready
        });
        out.insert(
            edge.from.session_idx,
            TreeParentRelation {
                relation,
                target_locator_ready,
            },
        );
    }
    Ok(out)
}

/// Forward and reverse relations for one resolved session. Reverse relations
/// exist only for linked declarations; nothing is inferred for absent,
/// ambiguous, self or unsupported ones.
pub(crate) fn session_relations(
    idx: &Index,
    store: &dyn RawStore,
    view: &DelegationView,
    session_idx: u32,
    index_label: &str,
    generation: Option<&str>,
    include_filename_diagnostics: bool,
) -> Result<Vec<Value>> {
    let audit = ase_delegation::audit(&view.inputs);
    let filename_candidates = if include_filename_diagnostics {
        Some(FilenameCandidateIndex::new(idx, &view.inputs)?)
    } else {
        None
    };
    let mut header_cache = HeaderCache::new();
    let mut out = Vec::new();
    if let Some(edge) = audit
        .edges
        .iter()
        .find(|edge| edge.from.session_idx == session_idx)
    {
        out.push(parent_relation(
            idx,
            store,
            edge,
            index_label,
            generation,
            &view.inputs,
            filename_candidates.as_ref(),
            &mut header_cache,
        ));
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
            out.push(child_relation(
                idx,
                store,
                edge,
                index_label,
                generation,
                &view.inputs,
                filename_candidates.as_ref(),
                &mut header_cache,
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{FilenameCandidateFile, FilenameCandidateIndex};
    use ase_delegation::{
        classify_target, Declaration, ObservationKind, SessionInput, SessionRef,
    };
    use std::collections::HashMap;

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

    #[test]
    fn filename_diagnostic_keeps_multiple_sessions_from_one_file_ambiguous() {
        let session = |session_idx, file_id, id: &str, path: &str| SessionRef {
            session_idx,
            id: id.to_string(),
            file_id,
            path: path.to_string(),
            provider: "omp".to_string(),
            header_span: String::new(),
            project: None,
        };
        let inputs = vec![
            SessionInput {
                session: session(0, 0, "child", "child.jsonl"),
                declaration: Some(Declaration {
                    declared_id: "parent.jsonl".to_string(),
                    kind: ObservationKind::PayloadField,
                    field: "omp.parentSession",
                    payload_span: Some("0:0:1".to_string()),
                    path_segment: None,
                }),
            },
            SessionInput {
                session: session(1, 1, "parent-one", "parent.jsonl"),
                declaration: None,
            },
            SessionInput {
                session: session(2, 1, "parent-two", "parent.jsonl"),
                declaration: None,
            },
        ];
        let filename_candidates = FilenameCandidateIndex {
            by_basename: HashMap::from([(
                "parent.jsonl".to_string(),
                vec![FilenameCandidateFile {
                    project: None,
                    sessions: vec![1, 2],
                }],
            )]),
        };
        let audit = ase_delegation::audit(&inputs);
        let diagnostic = filename_candidates.diagnostic(&inputs, &audit.edges[0]);

        assert_eq!(diagnostic["status"], "ambiguous_candidate");
        assert_eq!(diagnostic["candidate_file_count"], 1);
        assert_eq!(diagnostic["candidate_session_count"], 2);
        assert_eq!(diagnostic["candidates"][0]["sessions"].as_array().unwrap().len(), 2);
        assert!(diagnostic["candidates"][0].get("locator").is_none());
        let file_only_candidates = FilenameCandidateIndex {
            by_basename: HashMap::from([(
                "parent.jsonl".to_string(),
                vec![FilenameCandidateFile {
                    project: None,
                    sessions: Vec::new(),
                }],
            )]),
        };
        let insufficient = file_only_candidates.diagnostic(&inputs, &audit.edges[0]);
        assert_eq!(insufficient["status"], "insufficient_evidence");
        assert_eq!(insufficient["candidate_file_count"], 1);
        assert_eq!(insufficient["candidate_session_count"], 0);
    }
}
