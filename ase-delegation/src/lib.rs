//! Evidence-backed `parentSession` delegation.
//!
//! This crate consumes indexed session metadata only. It never opens raw
//! bytes, decodes prose, consults file order or path proximity, or emits a
//! task key. A declared parent is recorded as a `delegated_from` edge with its
//! own rule version and evidence; it is never an `assigned_to` edge.
//!
//! A declaration is matched by exactly one basis: session-id equality inside
//! one provider namespace, or lexical full-path equality against a file
//! recorded in the same address snapshot. A declaration that looks like a
//! file path is never retried as a session id.

use std::collections::HashMap;

/// Stable identifier of the derivation rule recorded on every edge.
pub const RULE_NAME: &str = "parent-session-delegation";
/// Bump when target selection, evidence fields or status meanings change.
pub const RULE_VERSION: &str = "delegation-v2";

/// Where the declared parent id was observed. The two origins are kept apart:
/// a header span locates the file but does not prove the id text lives in a
/// payload field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObservationKind {
    /// `omp.parentSession` or an equivalent session-meta payload field.
    PayloadField,
    /// Sidecar directory name recorded by the decoder (`path_derived`).
    PathDerived,
}

impl ObservationKind {
    pub fn label(self) -> &'static str {
        match self {
            ObservationKind::PayloadField => "payload_field",
            ObservationKind::PathDerived => "path_derived",
        }
    }
}

/// Minimal, index-backed description of a session. `header_span` is a locator
/// only; it is not evidence that a name text lives in the payload. `project` is
/// an opaque key supplied by the caller from the pinned publication; `None`
/// means the project cannot be determined from that address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRef {
    pub session_idx: u32,
    pub id: String,
    pub file_id: u32,
    pub path: String,
    pub provider: String,
    pub header_span: String,
    pub project: Option<String>,
}

/// One declared parent, with the exact observation surface preserved.
#[derive(Clone, Debug)]
pub struct Declaration {
    /// Verbatim parent value from indexed session metadata.
    pub declared_id: String,
    pub kind: ObservationKind,
    /// Indexed field that produced the declaration.
    pub field: &'static str,
    /// Span of the event carrying a payload field; `None` for a path observation.
    pub payload_span: Option<String>,
    /// Directory segment carrying the id; `None` for a payload observation.
    pub path_segment: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SessionInput {
    pub session: SessionRef,
    pub declaration: Option<Declaration>,
}

/// Lexical identity of one absolute file path. `key` already includes the form
/// and the case policy, so two forms can never collide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedPath {
    /// `windows_drive`, `unc` or `posix`.
    pub form: &'static str,
    /// Forward-slash lexical normalization that keeps the observed case.
    pub normalized: String,
    /// Comparison key: form prefix plus case-folded (Windows) or exact (POSIX) text.
    pub key: String,
    /// True when the form compares case-insensitively.
    pub case_folded: bool,
}

impl NormalizedPath {
    pub fn comparison(&self) -> &'static str {
        if self.case_folded {
            "case_insensitive"
        } else {
            "case_sensitive"
        }
    }
}

/// How a declared parent is compared. The raw declaration text stays in
/// [`Declaration::declared_id`]; this is only the rule's reading of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetKey {
    /// Match as a session id in the declaring session's provider namespace.
    SessionId,
    /// Match as an absolute file path recorded in the index.
    FilePath(NormalizedPath),
    /// Looks like a path but cannot be normalized lexically.
    UnsupportedPath(&'static str),
}

impl TargetKey {
    pub fn form(&self) -> &'static str {
        match self {
            TargetKey::SessionId => "session_id",
            TargetKey::FilePath(_) => "file_path",
            TargetKey::UnsupportedPath(_) => "unsupported_path",
        }
    }

    pub fn path(&self) -> Option<&NormalizedPath> {
        match self {
            TargetKey::FilePath(path) => Some(path),
            _ => None,
        }
    }

    pub fn unsupported_reason(&self) -> Option<&'static str> {
        match self {
            TargetKey::UnsupportedPath(reason) => Some(reason),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Exactly one distinct indexed session matches the declaration.
    Linked,
    /// No indexed session matches the declaration.
    UnlinkedAbsent,
    /// More than one indexed session matches the declaration.
    UnlinkedAmbiguous,
    /// The declaration resolves to the source session itself.
    UnlinkedSelf,
    /// The declaration looks like a path whose lexical identity is undefined.
    UnlinkedUnsupported,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Linked => "linked",
            Status::UnlinkedAbsent => "unlinked_absent",
            Status::UnlinkedAmbiguous => "unlinked_ambiguous",
            Status::UnlinkedSelf => "unlinked_self",
            Status::UnlinkedUnsupported => "unlinked_unsupported",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub from: SessionRef,
    pub declaration: Declaration,
    pub status: Status,
    /// Set only for `Linked`: the unique match.
    pub target: Option<SessionRef>,
    /// Every match, retained verbatim. Never ranked or selected.
    pub candidates: Vec<SessionRef>,
    pub reason: String,
    pub target_key: TargetKey,
    /// `Some(true/false)` only when both endpoints have a project key.
    pub cross_project: Option<bool>,
    /// `Some` only for a linked target; id matches are always same-provider.
    pub cross_provider: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct RuleInfo {
    pub name: String,
    pub version: String,
    pub domain: String,
    pub abstention: String,
    pub normalization: String,
    pub task_boundary: String,
}

impl Default for RuleInfo {
    fn default() -> Self {
        Self {
            name: RULE_NAME.to_string(),
            version: RULE_VERSION.to_string(),
            domain: "A target is accepted only by exact session-id equality inside one provider namespace, or by lexical full-path equality against a file recorded in the same address snapshot. File order, path adjacency, basenames and the index's first-match parent_idx are never used to choose a target.".to_string(),
            abstention: "Zero matches stay unlinked_absent; more than one stays unlinked_ambiguous with every candidate retained; a self reference stays unlinked_self; a path form that cannot be normalized lexically stays unlinked_unsupported and is never retried as a session id. No tie-break is applied.".to_string(),
            normalization: "Windows drive and UNC paths fold both separators and Unicode-lowercase the comparison key; POSIX absolute paths stay case-sensitive. Relative, drive-relative, verbatim/device and ambiguous `//` roots are unsupported. The comparison is lexical only: no filesystem access, symlink resolution, cwd or path proximity is used.".to_string(),
            task_boundary: "A parent declaration is a delegated_from edge only. It never produces a TaskKey, an assigned_to edge, a task/role/attempt label or a chronology.".to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Audit {
    pub rule: RuleInfo,
    pub sessions: usize,
    pub declarations: usize,
    pub linked: usize,
    pub unlinked_absent: usize,
    pub unlinked_ambiguous: usize,
    pub unlinked_self: usize,
    pub unlinked_unsupported: usize,
    pub without_parent: usize,
    pub payload_declarations: usize,
    pub path_declarations: usize,
    pub id_targets: usize,
    pub path_targets: usize,
    pub unsupported_targets: usize,
    pub edges: Vec<Edge>,
    /// Sessions without a declared parent: no edge is emitted for them.
    pub sessions_without_parent: Vec<SessionRef>,
}

/// True when the raw declaration can only be read as a file path: it carries a
/// separator or a Windows drive prefix. Everything else stays a session id.
fn looks_like_path(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    raw.contains('/')
        || raw.contains('\\')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

/// Lexically fold `.`/`..` and repeated separators. Escaping the root is
/// rejected instead of being clamped: an undefined path is unsupported.
fn fold_segments<'a>(parts: impl Iterator<Item = &'a str>) -> Result<Vec<&'a str>, &'static str> {
    let mut out: Vec<&'a str> = Vec::new();
    for part in parts {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if out.pop().is_none() {
                return Err("path_escapes_root");
            }
            continue;
        }
        out.push(part);
    }
    Ok(out)
}

/// Normalize one absolute path without touching the filesystem.
pub fn normalize_path(raw: &str) -> Result<NormalizedPath, &'static str> {
    if raw.is_empty() {
        return Err("empty_path");
    }
    if raw.chars().any(|c| c == '\0' || c.is_control()) {
        return Err("control_character");
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        if bytes.len() < 3 || !matches!(bytes[2], b'\\' | b'/') {
            return Err("drive_relative_path");
        }
        let drive = (bytes[0] as char).to_ascii_uppercase();
        let segments = fold_segments(raw[2..].split(|c| c == '/' || c == '\\'))?;
        let joined = segments.join("/");
        let normalized = if joined.is_empty() {
            format!("{drive}:/")
        } else {
            format!("{drive}:/{joined}")
        };
        return Ok(NormalizedPath {
            form: "windows_drive",
            key: format!("win:{}", normalized.to_lowercase()),
            normalized,
            case_folded: true,
        });
    }
    if raw.starts_with("\\\\") {
        if raw.starts_with("\\\\?\\") || raw.starts_with("\\\\.\\") {
            return Err("verbatim_path_prefix");
        }
        let mut parts = raw[2..].split(|c| c == '\\' || c == '/');
        let server = parts.next().unwrap_or("");
        let share = parts.next().unwrap_or("");
        if server.is_empty() || share.is_empty() {
            return Err("malformed_unc_path");
        }
        if server == "?" || server == "." {
            return Err("verbatim_path_prefix");
        }
        let segments = fold_segments(parts)?;
        let mut normalized = format!("//{server}/{share}");
        if !segments.is_empty() {
            normalized.push('/');
            normalized.push_str(&segments.join("/"));
        }
        return Ok(NormalizedPath {
            form: "unc",
            key: format!("unc:{}", normalized.to_lowercase()),
            normalized,
            case_folded: true,
        });
    }
    if raw.starts_with("//") {
        return Err("ambiguous_root");
    }
    if raw.starts_with('\\') {
        return Err("drive_relative_path");
    }
    if raw.starts_with('/') {
        let segments = fold_segments(raw.split('/'))?;
        let normalized = format!("/{}", segments.join("/"));
        return Ok(NormalizedPath {
            form: "posix",
            key: format!("posix:{normalized}"),
            normalized,
            case_folded: false,
        });
    }
    Err("relative_path")
}

/// Read one declared parent as an id or as a file path.
pub fn classify_target(raw: &str) -> TargetKey {
    if !looks_like_path(raw) {
        return TargetKey::SessionId;
    }
    match normalize_path(raw) {
        Ok(path) => TargetKey::FilePath(path),
        Err(reason) => TargetKey::UnsupportedPath(reason),
    }
}

fn cross_project(from: &SessionRef, target: &SessionRef) -> Option<bool> {
    match (&from.project, &target.project) {
        (Some(a), Some(b)) => Some(a != b),
        _ => None,
    }
}

/// Derive delegation edges from indexed session metadata only.
pub fn audit(input: &[SessionInput]) -> Audit {
    let mut out = Audit {
        rule: RuleInfo::default(),
        sessions: input.len(),
        declarations: 0,
        linked: 0,
        unlinked_absent: 0,
        unlinked_ambiguous: 0,
        unlinked_self: 0,
        unlinked_unsupported: 0,
        without_parent: 0,
        payload_declarations: 0,
        path_declarations: 0,
        id_targets: 0,
        path_targets: 0,
        unsupported_targets: 0,
        edges: Vec::new(),
        sessions_without_parent: Vec::new(),
    };

    // Candidate maps are built once: one declaration never scans every session,
    // and duplicate ids or paths stay fully enumerable.
    let mut by_id: HashMap<(String, String), Vec<usize>> = HashMap::with_capacity(input.len());
    let mut by_path: HashMap<String, Vec<usize>> = HashMap::with_capacity(input.len());
    for (position, item) in input.iter().enumerate() {
        by_id
            .entry((item.session.provider.clone(), item.session.id.clone()))
            .or_default()
            .push(position);
        if let Ok(path) = normalize_path(&item.session.path) {
            by_path.entry(path.key).or_default().push(position);
        }
    }

    for item in input {
        let Some(decl) = &item.declaration else {
            out.without_parent += 1;
            out.sessions_without_parent.push(item.session.clone());
            continue;
        };
        out.declarations += 1;
        match decl.kind {
            ObservationKind::PayloadField => out.payload_declarations += 1,
            ObservationKind::PathDerived => out.path_declarations += 1,
        }

        let target_key = classify_target(&decl.declared_id);
        let mut candidates: Vec<SessionRef> = Vec::new();
        let reason: String;
        let mut detail: Option<&'static str> = None;
        let mut matches: Vec<usize> = match &target_key {
            TargetKey::SessionId => {
                out.id_targets += 1;
                by_id
                    .get(&(item.session.provider.clone(), decl.declared_id.clone()))
                    .cloned()
                    .unwrap_or_default()
            }
            TargetKey::FilePath(path) => {
                out.path_targets += 1;
                by_path.get(&path.key).cloned().unwrap_or_default()
            }
            TargetKey::UnsupportedPath(why) => {
                out.unsupported_targets += 1;
                detail = Some(why);
                Vec::new()
            }
        };
        matches.sort_unstable();
        matches.dedup();
        candidates.extend(matches.iter().map(|position| input[*position].session.clone()));

        if detail.is_some() {
            let why = detail.unwrap_or("unsupported_path");
            reason = format!(
                "the declared parent looks like a file path but its lexical identity is unsupported ({why}); it is not retried as a session id"
            );
        } else if candidates.is_empty() {
            reason = match &target_key {
                TargetKey::SessionId => {
                    "no indexed session in the same provider namespace has the declared parent id"
                        .to_string()
                }
                _ => {
                    "no indexed session has a file path that is lexically equal to the declared parent path"
                        .to_string()
                }
            };
        } else if candidates.len() > 1 {
            reason = "multiple indexed sessions match the declared parent; no file-order, path-proximity, basename or case-insensitive id tie-break is applied".to_string();
        } else if candidates[0].session_idx == item.session.session_idx {
            reason = "the declared parent resolves to the source session itself".to_string();
        } else {
            reason = match &target_key {
                TargetKey::SessionId => {
                    "exactly one indexed session in the same provider namespace has the declared parent id"
                        .to_string()
                }
                _ => {
                    "exactly one indexed session has a file path that is lexically equal to the declared parent path"
                        .to_string()
                }
            };
        }

        let (status, target) = match (detail.is_some(), candidates.len()) {
            (true, _) => (Status::UnlinkedUnsupported, None),
            (false, 0) => (Status::UnlinkedAbsent, None),
            (false, 1) if candidates[0].session_idx == item.session.session_idx => {
                (Status::UnlinkedSelf, None)
            }
            (false, 1) => (Status::Linked, Some(candidates[0].clone())),
            (false, _) => (Status::UnlinkedAmbiguous, None),
        };
        match status {
            Status::Linked => out.linked += 1,
            Status::UnlinkedAbsent => out.unlinked_absent += 1,
            Status::UnlinkedAmbiguous => out.unlinked_ambiguous += 1,
            Status::UnlinkedSelf => out.unlinked_self += 1,
            Status::UnlinkedUnsupported => out.unlinked_unsupported += 1,
        }
        let (cross_p, cross_v) = match &target {
            Some(target) => (
                cross_project(&item.session, target),
                Some(item.session.provider != target.provider),
            ),
            None => (None, None),
        };
        out.edges.push(Edge {
            from: item.session.clone(),
            declaration: decl.clone(),
            status,
            target,
            candidates,
            reason,
            target_key,
            cross_project: cross_p,
            cross_provider: cross_v,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(idx: u32, id: &str, path: &str, provider: &str, project: Option<&str>) -> SessionRef {
        SessionRef {
            session_idx: idx,
            id: id.to_string(),
            file_id: idx,
            path: path.to_string(),
            provider: provider.to_string(),
            header_span: format!("span:{idx}:0:10"),
            project: project.map(str::to_string),
        }
    }

    fn payload(declared: &str) -> Declaration {
        Declaration {
            declared_id: declared.to_string(),
            kind: ObservationKind::PayloadField,
            field: "omp.parentSession",
            payload_span: Some("span:0:0:10".to_string()),
            path_segment: None,
        }
    }

    fn one(input: Vec<SessionInput>) -> Edge {
        let audit = audit(&input);
        assert_eq!(audit.edges.len(), 1, "one declaration expected");
        audit.edges.into_iter().next().unwrap()
    }

    #[test]
    fn windows_paths_match_by_case_and_separator_lexically() {
        let edge = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\SYNTHETIC\\proj\\child.jsonl", "omp", None),
                declaration: Some(payload("c:\\synthetic\\PROJ\\child/../parent.jsonl")),
            },
            SessionInput {
                session: session(1, "parent", "C:\\Synthetic\\proj\\parent.jsonl", "omp", None),
                declaration: None,
            },
        ]);
        assert_eq!(edge.status, Status::Linked);
        assert_eq!(edge.target.unwrap().id, "parent");
        assert_eq!(edge.target_key.form(), "file_path");
        assert_eq!(edge.target_key.path().unwrap().comparison(), "case_insensitive");
    }

    #[test]
    fn posix_paths_stay_case_sensitive() {
        let edge = one(vec![
            SessionInput {
                session: session(0, "child", "/home/u/proj/child.jsonl", "omp", None),
                declaration: Some(payload("/home/u/PROJ/parent.jsonl")),
            },
            SessionInput {
                session: session(1, "parent", "/home/u/proj/parent.jsonl", "omp", None),
                declaration: None,
            },
        ]);
        assert_eq!(edge.status, Status::UnlinkedAbsent);
        assert_eq!(edge.target_key.path().unwrap().comparison(), "case_sensitive");
    }

    #[test]
    fn same_basename_in_another_directory_is_absent() {
        let edge = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\SYNTHETIC\\a\\child.jsonl", "omp", None),
                declaration: Some(payload("C:\\SYNTHETIC\\b\\parent.jsonl")),
            },
            SessionInput {
                session: session(1, "parent", "C:\\SYNTHETIC\\a\\parent.jsonl", "omp", None),
                declaration: None,
            },
        ]);
        assert_eq!(edge.status, Status::UnlinkedAbsent);
        assert!(edge.candidates.is_empty());
    }

    #[test]
    fn ids_match_only_inside_one_provider_namespace() {
        let edge = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\SYNTHETIC\\child.jsonl", "omp", None),
                declaration: Some(payload("shared-id")),
            },
            SessionInput {
                session: session(1, "codex-parent", "C:\\SYNTHETIC\\codex.jsonl", "codex", None),
                declaration: None,
            },
        ]);
        assert_eq!(edge.status, Status::UnlinkedAbsent);
    }

    #[test]
    fn duplicate_ids_are_ambiguous_with_every_candidate() {
        let edge = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\SYNTHETIC\\child.jsonl", "omp", None),
                declaration: Some(payload("parent-dup")),
            },
            SessionInput {
                session: session(1, "parent-dup", "C:\\SYNTHETIC\\a.jsonl", "omp", None),
                declaration: None,
            },
            SessionInput {
                session: session(2, "parent-dup", "C:\\SYNTHETIC\\b.jsonl", "omp", None),
                declaration: None,
            },
        ]);
        assert_eq!(edge.status, Status::UnlinkedAmbiguous);
        assert_eq!(edge.candidates.len(), 2);
    }

    #[test]
    fn duplicate_path_matches_are_ambiguous() {
        let edge = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\SYNTHETIC\\child.jsonl", "omp", None),
                declaration: Some(payload("C:\\SYNTHETIC\\parent.jsonl")),
            },
            SessionInput {
                session: session(1, "parent-a", "C:\\SYNTHETIC\\parent.jsonl", "omp", None),
                declaration: None,
            },
            SessionInput {
                session: session(2, "parent-b", "c:/synthetic/PARENT.jsonl", "omp", None),
                declaration: None,
            },
        ]);
        assert_eq!(edge.status, Status::UnlinkedAmbiguous);
        assert_eq!(edge.candidates.len(), 2);
    }

    #[test]
    fn self_references_stay_self_for_ids_and_paths() {
        let by_id = one(vec![SessionInput {
            session: session(0, "same", "C:\\SYNTHETIC\\same.jsonl", "omp", None),
            declaration: Some(payload("same")),
        }]);
        assert_eq!(by_id.status, Status::UnlinkedSelf);
        let by_path = one(vec![SessionInput {
            session: session(0, "same", "C:\\SYNTHETIC\\same.jsonl", "omp", None),
            declaration: Some(payload("c:/synthetic/SAME.jsonl")),
        }]);
        assert_eq!(by_path.status, Status::UnlinkedSelf);
    }

    #[test]
    fn unsafe_path_forms_never_fall_back_to_id_lookup() {
        for declared in [
            "..\\parent.jsonl",
            "C:parent.jsonl",
            "\\\\?\\C:\\SYNTHETIC\\parent.jsonl",
            "//server/share/parent.jsonl",
            "\\parent.jsonl",
        ] {
            let edge = one(vec![
                SessionInput {
                    session: session(0, "child", "C:\\SYNTHETIC\\child.jsonl", "omp", None),
                    declaration: Some(payload(declared)),
                },
                SessionInput {
                    session: session(1, declared, "C:\\SYNTHETIC\\other.jsonl", "omp", None),
                    declaration: None,
                },
            ]);
            assert_eq!(
                edge.status,
                Status::UnlinkedUnsupported,
                "declared {declared} must stay unsupported"
            );
            assert_eq!(edge.target_key.form(), "unsupported_path");
        }
    }

    #[test]
    fn cross_project_is_reported_only_when_both_projects_are_known() {
        let known = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\S\\b\\child.jsonl", "omp", Some("C:/S/b")),
                declaration: Some(payload("C:\\S\\a\\parent.jsonl")),
            },
            SessionInput {
                session: session(1, "parent", "C:\\S\\a\\parent.jsonl", "omp", Some("C:/S/a")),
                declaration: None,
            },
        ]);
        assert_eq!(known.cross_project, Some(true));
        assert_eq!(known.cross_provider, Some(false));

        let unknown = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\S\\b\\child.jsonl", "omp", None),
                declaration: Some(payload("C:\\S\\a\\parent.jsonl")),
            },
            SessionInput {
                session: session(1, "parent", "C:\\S\\a\\parent.jsonl", "omp", Some("C:/S/a")),
                declaration: None,
            },
        ]);
        assert_eq!(unknown.cross_project, None);
    }

    #[test]
    fn path_links_can_cross_providers_but_id_links_never_do() {
        let by_path = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\S\\child.jsonl", "omp", None),
                declaration: Some(payload("C:\\S\\codex.jsonl")),
            },
            SessionInput {
                session: session(1, "codex-id", "C:\\S\\codex.jsonl", "codex", None),
                declaration: None,
            },
        ]);
        assert_eq!(by_path.status, Status::Linked);
        assert_eq!(by_path.cross_provider, Some(true));

        let by_id = one(vec![
            SessionInput {
                session: session(0, "child", "C:\\S\\child.jsonl", "omp", None),
                declaration: Some(payload("codex-id")),
            },
            SessionInput {
                session: session(1, "codex-id", "C:\\S\\codex.jsonl", "codex", None),
                declaration: None,
            },
        ]);
        assert_eq!(by_id.status, Status::UnlinkedAbsent);
    }

    #[test]
    fn path_derived_and_payload_observations_stay_distinct() {
        let audit = audit(&[SessionInput {
            session: session(0, "child", "C:\\S\\p\\child.jsonl", "omp", None),
            declaration: Some(Declaration {
                declared_id: "p".to_string(),
                kind: ObservationKind::PathDerived,
                field: "source.path.parent_directory",
                payload_span: None,
                path_segment: Some("p".to_string()),
            }),
        }]);
        assert_eq!(audit.path_declarations, 1);
        assert_eq!(audit.payload_declarations, 0);
        assert_eq!(audit.id_targets, 1);
    }
}
