//! Versioned schema and pinned-reopen reporting for OMP label observations.

use crate::cli_output::emit;
use ase_adapter_omp_stock::{sha256_hex, SpanJson};
use ase_core::{err, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};

pub(crate) const LABEL_SCHEMA: &str = "omp-stock-label-view-v1";
pub(crate) const LABEL_RULE: &str = "omp-stock-label-observation";
pub(crate) const LABEL_VERSION: &str = "child-label-v1";
pub(crate) const SELECTOR_VERSION: &str = "child-label-sel-v1";
pub(crate) const COMMAND: &str = "adapter omp-stock labels";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct LabelScope {
    pub(crate) selection: String,
    pub(crate) session_id: Option<String>,
    pub(crate) file_id: Option<u32>,
    pub(crate) file_ids: Vec<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Association {
    pub(crate) status: String,
    pub(crate) linked: bool,
    pub(crate) reason: String,
    pub(crate) candidate_file_ids: Vec<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Evidence {
    pub(crate) kind: String,
    pub(crate) provider: String,
    pub(crate) generation: String,
    pub(crate) file_id: u32,
    pub(crate) selector_version: String,
    pub(crate) selector: String,
    pub(crate) coordinate: Option<String>,
    pub(crate) event: Option<u32>,
    pub(crate) file_ordinal: Option<u32>,
    pub(crate) span: Option<SpanJson>,
    pub(crate) span_checksum: Option<String>,
    pub(crate) line_sha256: Option<String>,
    pub(crate) block_sha256: Option<String>,
    pub(crate) manifest_sha256: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct LabelOccurrence {
    pub(crate) occurrence_id: String,
    pub(crate) label: String,
    pub(crate) source_kind: String,
    pub(crate) basis: String,
    pub(crate) status: String,
    pub(crate) reason: Option<String>,
    pub(crate) evidence: Evidence,
    pub(crate) call_id: Option<String>,
    pub(crate) call_id_selector: Option<String>,
    pub(crate) call_shape: Option<String>,
    pub(crate) content_block: Option<usize>,
    pub(crate) assignment_ordinal: Option<usize>,
    pub(crate) occurrence_offset: Option<usize>,
    pub(crate) result_shape: Option<String>,
    pub(crate) result_status: Option<String>,
    pub(crate) result_tool_kind: Option<String>,
    pub(crate) result_is_error: Option<bool>,
    pub(crate) result_context: Option<String>,
    pub(crate) association: Option<Association>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Diagnostic {
    pub(crate) file_id: u32,
    pub(crate) event: Option<u32>,
    pub(crate) status: String,
    pub(crate) reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct LabelArtifact {
    pub(crate) schema: String,
    pub(crate) adapter: String,
    pub(crate) rule: String,
    pub(crate) version: String,
    pub(crate) selector_version: String,
    pub(crate) generation: String,
    pub(crate) provider: String,
    pub(crate) status: String,
    pub(crate) reason: Option<String>,
    pub(crate) scope: LabelScope,
    pub(crate) occurrences: Vec<LabelOccurrence>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ReopenedOccurrence {
    pub(crate) occurrence_id: String,
    pub(crate) label: String,
    pub(crate) source_kind: String,
    pub(crate) status: String,
    pub(crate) reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ReopenReport {
    pub(crate) command: String,
    pub(crate) adapter: String,
    pub(crate) schema: String,
    pub(crate) status: String,
    pub(crate) generation: String,
    pub(crate) active_generation: String,
    pub(crate) scope: Option<LabelScope>,
    pub(crate) occurrences: Vec<ReopenedOccurrence>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) reason: Option<String>,
}

pub(crate) fn occurrence_id(
    generation: &str,
    provider: &str,
    file_id: u32,
    event: Option<u32>,
    call_id: Option<&str>,
    source_kind: &str,
    selector: &str,
) -> String {
    let file_id = file_id.to_string();
    let event = event.map(|value| value.to_string()).unwrap_or_default();
    let call_id = call_id.unwrap_or("");
    let mut key = Vec::with_capacity(128);
    for part in [
        generation.as_bytes(),
        provider.as_bytes(),
        file_id.as_bytes(),
        event.as_bytes(),
        call_id.as_bytes(),
        source_kind.as_bytes(),
        selector.as_bytes(),
    ] {
        key.extend_from_slice(&(part.len() as u64).to_le_bytes());
        key.extend_from_slice(part);
    }
    format!("occ-{}", sha256_hex(&key))
}

pub(crate) fn validate_artifact(artifact: &LabelArtifact) -> std::result::Result<(), &'static str> {
    if artifact.schema != LABEL_SCHEMA
        || artifact.adapter != "omp-stock"
        || artifact.rule != LABEL_RULE
        || artifact.version != LABEL_VERSION
        || artifact.selector_version != SELECTOR_VERSION
        || artifact.provider != "omp"
    {
        return Err("artifact_schema_or_capability_unsupported");
    }
    if !matches!(artifact.scope.selection.as_str(), "session" | "file" | "all") {
        return Err("scope_selection_unsupported");
    }
    let scope_shape_matches = match artifact.scope.selection.as_str() {
        "session" => {
            artifact.scope.session_id.is_some()
                && artifact.scope.file_id.is_none()
                && artifact.scope.file_ids.len() == 1
        }
        "file" => {
            artifact.scope.session_id.is_none()
                && artifact.scope.file_id.is_some_and(|file_id| {
                    artifact.scope.file_ids.len() == 1 && artifact.scope.file_ids[0] == file_id
                })
        }
        "all" => artifact.scope.session_id.is_none() && artifact.scope.file_id.is_none(),
        _ => false,
    };
    if !scope_shape_matches {
        return Err("scope_selection_fields_mismatch");
    }
    let mut ids = HashSet::new();
    if artifact
        .occurrences
        .iter()
        .any(|occurrence| !ids.insert(occurrence.occurrence_id.as_str()))
    {
        return Err("duplicate_occurrence_identity");
    }
    for occurrence in &artifact.occurrences {
        let evidence = &occurrence.evidence;
        if evidence.provider != "omp"
            || evidence.generation != artifact.generation
            || evidence.selector_version != SELECTOR_VERSION
            || !evidence.selector.starts_with(&format!("{SELECTOR_VERSION}|"))
        {
            return Err("selector_or_evidence_capability_unsupported");
        }
        if !artifact.scope.file_ids.contains(&evidence.file_id) {
            return Err("occurrence_outside_saved_scope");
        }
        let event = if evidence.kind == "raw_event" {
            evidence.event
        } else if evidence.kind == "indexed_filename" {
            None
        } else {
            return Err("evidence_kind_unsupported");
        };
        if occurrence.occurrence_id
            != occurrence_id(
                &artifact.generation,
                &evidence.provider,
                evidence.file_id,
                event,
                occurrence.call_id.as_deref(),
                &occurrence.source_kind,
                &evidence.selector,
            )
        {
            return Err("occurrence_identity_mismatch");
        }
    }
    Ok(())
}

pub(crate) fn compare_artifact(
    artifact: &LabelArtifact,
    fresh: &LabelArtifact,
    active_generation: &str,
) -> ReopenReport {
    let fresh_by_id: HashMap<&str, &LabelOccurrence> = fresh
        .occurrences
        .iter()
        .map(|occurrence| (occurrence.occurrence_id.as_str(), occurrence))
        .collect();
    let unavailable_files: HashSet<u32> = fresh
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.status == "unavailable")
        .map(|diagnostic| diagnostic.file_id)
        .collect();
    let occurrences: Vec<ReopenedOccurrence> = artifact
        .occurrences
        .iter()
        .map(|saved| {
            let current = fresh_by_id.get(saved.occurrence_id.as_str()).copied();
            let (status, reason) = match current {
                Some(current)
                    if current == saved
                        && saved.status == "observed"
                        && saved.evidence.kind == "raw_event" =>
                {
                    ("verified", None)
                }
                Some(current)
                    if current == saved
                        && saved.evidence.kind == "indexed_filename"
                        && matches!(saved.status.as_str(), "candidate" | "ambiguous") =>
                {
                    ("verified_metadata_only", None)
                }
                Some(_) => ("stale", Some("source_or_selector_did_not_match".to_string())),
                None if unavailable_files.contains(&saved.evidence.file_id) => (
                    "unavailable",
                    Some("indexed_source_unavailable".to_string()),
                ),
                None => ("stale", Some("source_occurrence_not_found".to_string())),
            };
            ReopenedOccurrence {
                occurrence_id: saved.occurrence_id.clone(),
                label: saved.label.clone(),
                source_kind: saved.source_kind.clone(),
                status: status.to_string(),
                reason,
            }
        })
        .collect();
    let status = if artifact.status == "missing" || artifact.occurrences.is_empty() {
        "missing"
    } else if artifact.status == "stale" || occurrences.iter().any(|row| row.status == "stale") {
        "stale"
    } else if artifact.status == "unavailable"
        || occurrences.iter().any(|row| row.status == "unavailable")
    {
        "unavailable"
    } else if artifact.status == "unsupported" || fresh.status == "unsupported" {
        "unsupported"
    } else if artifact.status == "partial" || fresh.status == "partial" {
        "partial"
    } else {
        "verified"
    };
    let reason = match status {
        "missing" => Some("artifact_contains_no_reopenable_label_observations".to_string()),
        "stale" => Some("one_or_more_source_occurrences_changed_or_no_longer_match".to_string()),
        "unavailable" => Some("one_or_more_indexed_sources_could_not_be_reopened".to_string()),
        "unsupported" => Some("required_label_capability_is_unsupported".to_string()),
        "partial" => Some("some_selected_sources_could_not_be_fully_assessed".to_string()),
        _ => None,
    };
    ReopenReport {
        command: COMMAND.to_string(),
        adapter: "omp-stock".to_string(),
        schema: LABEL_SCHEMA.to_string(),
        status: status.to_string(),
        generation: artifact.generation.clone(),
        active_generation: active_generation.to_string(),
        scope: Some(artifact.scope.clone()),
        occurrences,
        diagnostics: fresh.diagnostics.clone(),
        reason,
    }
}

pub(crate) fn emit_generation_mismatch(requested: &str, active: &str, args: &[String]) {
    let value = json!({
        "command": COMMAND,
        "status": "generation_mismatch",
        "requested_generation": requested,
        "active_generation": active,
        "reason": "refused_before_reading_raw",
    });
    emit(&value, args);
}

pub(crate) fn mismatch_report(generation: &str, active: &str) -> ReopenReport {
    ReopenReport {
        command: COMMAND.to_string(),
        adapter: "omp-stock".to_string(),
        schema: LABEL_SCHEMA.to_string(),
        status: "generation_mismatch".to_string(),
        generation: generation.to_string(),
        active_generation: active.to_string(),
        scope: None,
        occurrences: Vec::new(),
        diagnostics: Vec::new(),
        reason: Some("refused_before_reading_raw".to_string()),
    }
}

pub(crate) fn unsupported_report(generation: &str, active: &str, reason: &str) -> ReopenReport {
    ReopenReport {
        command: COMMAND.to_string(),
        adapter: "omp-stock".to_string(),
        schema: LABEL_SCHEMA.to_string(),
        status: "unsupported".to_string(),
        generation: generation.to_string(),
        active_generation: active.to_string(),
        scope: None,
        occurrences: Vec::new(),
        diagnostics: Vec::new(),
        reason: Some(reason.to_string()),
    }
}

pub(crate) fn unavailable_report(
    artifact: &LabelArtifact,
    active: &str,
    reason: &str,
) -> ReopenReport {
    ReopenReport {
        command: COMMAND.to_string(),
        adapter: "omp-stock".to_string(),
        schema: LABEL_SCHEMA.to_string(),
        status: "unavailable".to_string(),
        generation: artifact.generation.clone(),
        active_generation: active.to_string(),
        scope: Some(artifact.scope.clone()),
        occurrences: Vec::new(),
        diagnostics: Vec::new(),
        reason: Some(reason.to_string()),
    }
}

pub(crate) fn emit_report(report: &ReopenReport, args: &[String]) -> Result<()> {
    let value = serde_json::to_value(report)
        .map_err(|e| err(format!("render label reopen report: {e}")))?;
    emit(&value, args);
    Ok(())
}
