//! Opt-in OMP label observations with an independent, generation-pinned schema.
//!
//! This view reads only task-call names, recognized task-result labels and
//! indexed filename stems. It does not create a claim, child link or task key.

use crate::adapter::{self, AdapterView};
use crate::adapter_label_extract::{
    association_for, collect_task_calls, collect_task_results, raw_occurrence, result_context,
};
use crate::adapter_label_schema::{
    compare_artifact, emit_generation_mismatch, emit_report, mismatch_report, occurrence_id,
    unsupported_report, unavailable_report, validate_artifact, Association, Diagnostic, Evidence,
    LabelArtifact, LabelOccurrence, LabelScope, COMMAND, LABEL_RULE, LABEL_SCHEMA, LABEL_VERSION,
    SELECTOR_VERSION,
};
use crate::cli_option::{has, opt};
use crate::cli_output::emit;
use ase_adapter_omp_stock::{fnv64, sha256_hex, StockView, ViewFile};
use ase_core::{err, Result, SpanRef};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;

fn require_generation(args: &[String]) -> Result<String> {
    let generation = opt(args, "--generation")
        .ok_or_else(|| err("adapter omp-stock labels requires --generation G"))?;
    crate::index::check_generation_pin(args, COMMAND)?;
    Ok(generation)
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    if has(args, "--reopen") {
        run_reopen(args)
    } else {
        run_scan(args)
    }
}

fn run_scan(args: &[String]) -> Result<()> {
    let requested_generation = require_generation(args)?;
    let view = adapter::label_view(args, false)?;
    if view.generation() != requested_generation {
        emit_generation_mismatch(&requested_generation, view.generation(), args);
        std::process::exit(4);
    }
    let scope = scope_from_args(args, view.files())?;
    let artifact = scan_labels(&view, scope)?;
    if let Some(path) = opt(args, "--out") {
        let bytes = serde_json::to_vec_pretty(&artifact)
            .map_err(|e| err(format!("serialize label view: {e}")))?;
        fs::write(&path, bytes).map_err(|e| err(format!("write label view {path}: {e}")))?;
    }
    let value = serde_json::to_value(&artifact)
        .map_err(|e| err(format!("render label view: {e}")))?;
    emit(&value, args);
    if matches!(artifact.status.as_str(), "partial" | "unavailable" | "stale") {
        std::process::exit(4);
    }
    Ok(())
}

fn run_reopen(args: &[String]) -> Result<()> {
    if has(args, "--session") || has(args, "--file") || has(args, "--all") || has(args, "--out") {
        return Err(err(
            "adapter omp-stock labels --reopen cannot be combined with selection flags or --out",
        ));
    }
    let requested_generation = require_generation(args)?;
    let path = opt(args, "--reopen").ok_or_else(|| err("--reopen needs LABELS.json"))?;
    let bytes = fs::read(&path).map_err(|e| err(format!("read label view {path}: {e}")))?;
    let artifact: LabelArtifact = match serde_json::from_slice(&bytes) {
        Ok(artifact) => artifact,
        Err(_) => {
            let report = unsupported_report(
                &requested_generation,
                &requested_generation,
                "artifact_schema_invalid",
            );
            emit_report(&report, args)?;
            std::process::exit(4);
        }
    };
    let view = adapter::label_view(args, true)?;
    if view.generation() != requested_generation {
        emit_generation_mismatch(&requested_generation, view.generation(), args);
        std::process::exit(4);
    }
    if artifact.generation != view.generation() {
        let report = mismatch_report(&artifact.generation, view.generation());
        emit_report(&report, args)?;
        std::process::exit(4);
    }
    if let Err(reason) = validate_artifact(&artifact) {
        let report = unsupported_report(&artifact.generation, view.generation(), reason);
        emit_report(&report, args)?;
        std::process::exit(4);
    }
    if let Err(reason) = validate_scope_files(&view, &artifact.scope) {
        let report = unavailable_report(&artifact, view.generation(), reason);
        emit_report(&report, args)?;
        std::process::exit(4);
    }
    let fresh = scan_labels(&view, artifact.scope.clone())?;
    let report = compare_artifact(&artifact, &fresh, view.generation());
    emit_report(&report, args)?;
    if report.status != "verified" {
        std::process::exit(4);
    }
    Ok(())
}

fn scope_from_args(args: &[String], files: &[ViewFile]) -> Result<LabelScope> {
    let file_ids: Vec<u32> = files.iter().map(|file| file.id).collect();
    let (selection, session_id, file_id) = if let Some(session) = opt(args, "--session") {
        ("session".to_string(), Some(session), None)
    } else if let Some(file) = opt(args, "--file") {
        let id = file
            .parse::<u32>()
            .map_err(|_| err("--file needs an integer file id"))?;
        ("file".to_string(), None, Some(id))
    } else if has(args, "--all") {
        ("all".to_string(), None, None)
    } else {
        return Err(err("labels needs --session ID, --file N or --all"));
    };
    Ok(LabelScope {
        selection,
        session_id,
        file_id,
        file_ids,
    })
}

fn validate_scope_files(
    view: &AdapterView,
    scope: &LabelScope,
) -> std::result::Result<(), &'static str> {
    let mut unique = HashSet::new();
    if scope.file_ids.iter().any(|id| !unique.insert(*id)) {
        return Err("scope_contains_duplicate_file_ids");
    }
    for id in &scope.file_ids {
        let Some(file) = view.files().iter().find(|file| file.id == *id) else {
            return Err("scope_file_unavailable");
        };
        if file.provider.label() != "omp" {
            return Err("scope_provider_unsupported");
        }
    }
    match scope.selection.as_str() {
        "all" => {
            let active_ids: Vec<u32> = view.files().iter().map(|file| file.id).collect();
            if scope.file_ids != active_ids {
                return Err("scope_all_file_set_mismatch");
            }
        }
        "session" => {
            let Some(session_id) = scope.session_id.as_deref() else {
                return Err("scope_session_id_missing");
            };
            let file_id = view
                .session_file_id(session_id)
                .map_err(|_| "scope_session_identity_unavailable")?;
            if scope.file_ids.first().copied() != Some(file_id) {
                return Err("scope_session_identity_mismatch");
            }
        }
        "file" => {}
        _ => return Err("scope_selection_unsupported"),
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub(crate) struct LabelScan {
    pub(crate) status: String,
    pub(crate) reason: Option<String>,
    pub(crate) occurrences: Vec<LabelOccurrence>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

fn scan_labels(view: &dyn StockView, scope: LabelScope) -> Result<LabelArtifact> {
    let scan = scan_selected_labels(view, &scope.file_ids);
    Ok(LabelArtifact {
        schema: LABEL_SCHEMA.to_string(),
        adapter: "omp-stock".to_string(),
        rule: LABEL_RULE.to_string(),
        version: LABEL_VERSION.to_string(),
        selector_version: SELECTOR_VERSION.to_string(),
        generation: view.generation().to_string(),
        provider: "omp".to_string(),
        status: scan.status,
        reason: scan.reason,
        scope,
        occurrences: scan.occurrences,
        diagnostics: scan.diagnostics,
    })
}

pub(crate) fn scan_project_labels(
    index: &str,
    generation: &str,
    file_ids: &[u32],
) -> Result<LabelScan> {
    if file_ids.is_empty() {
        return Ok(LabelScan {
            status: "missing".to_string(),
            reason: Some("no_supported_call_or_result_label_fields_in_scope".to_string()),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        });
    }
    let args = vec![
        "--index".to_string(),
        index.to_string(),
        "--generation".to_string(),
        generation.to_string(),
        "--all".to_string(),
    ];
    let requested = require_generation(&args)?;
    let view = adapter::label_view(&args, false)?;
    if view.generation() != requested {
        emit_generation_mismatch(&requested, view.generation(), &args);
        std::process::exit(4);
    }
    Ok(scan_selected_labels(&view, file_ids))
}

fn scan_selected_labels(view: &dyn StockView, file_ids: &[u32]) -> LabelScan {
    let available: HashMap<u32, &ViewFile> =
        view.files().iter().map(|file| (file.id, file)).collect();
    let mut selected = Vec::with_capacity(file_ids.len());
    let mut diagnostics = Vec::new();
    for id in file_ids {
        match available.get(id) {
            Some(file) if file.provider.label() == "omp" => selected.push(*file),
            Some(_) => diagnostics.push(Diagnostic {
                file_id: *id,
                event: None,
                status: "unsupported".to_string(),
                reason: "scope_provider_unsupported".to_string(),
            }),
            None => diagnostics.push(Diagnostic {
                file_id: *id,
                event: None,
                status: "unavailable".to_string(),
                reason: "scope_file_unavailable".to_string(),
            }),
        }
    }
    let filename_index = filename_index(&selected);
    let mut occurrences = Vec::new();
    let mut unavailable = !diagnostics.is_empty();
    let mut unsupported = false;
    for file in &selected {
        let events = match view.events(file.id) {
            Ok(events) => events,
            Err(_) => {
                unavailable = true;
                diagnostics.push(Diagnostic {
                    file_id: file.id,
                    event: None,
                    status: "unavailable".to_string(),
                    reason: "indexed_events_unavailable".to_string(),
                });
                continue;
            }
        };
        let bytes = match view.bytes(file.id) {
            Ok(bytes) => bytes,
            Err(_) => {
                unavailable = true;
                diagnostics.push(Diagnostic {
                    file_id: file.id,
                    event: None,
                    status: "unavailable".to_string(),
                    reason: "source_unavailable".to_string(),
                });
                continue;
            }
        };
        let mut pending = Vec::new();
        let mut call_counts: HashMap<String, usize> = HashMap::new();
        for event in &events {
            let line = match indexed_line(&bytes, file.id, event.span) {
                Ok(line) => line,
                Err(_) => {
                    unavailable = true;
                    diagnostics.push(Diagnostic {
                        file_id: file.id,
                        event: Some(event.event),
                        status: "unavailable".to_string(),
                        reason: "indexed_span_unavailable".to_string(),
                    });
                    continue;
                }
            };
            let checksum_matches = fnv64(line) == event.hash;
            if !checksum_matches {
                diagnostics.push(Diagnostic {
                    file_id: file.id,
                    event: Some(event.event),
                    status: "stale".to_string(),
                    reason: "indexed_span_checksum_mismatch".to_string(),
                });
            }
            let value: Value = match serde_json::from_slice(line) {
                Ok(value) => value,
                Err(_) => {
                    diagnostics.push(Diagnostic {
                        file_id: file.id,
                        event: Some(event.event),
                        status: "unsupported".to_string(),
                        reason: "indexed_event_not_json".to_string(),
                    });
                    unsupported = true;
                    continue;
                }
            };
            let first_pending = pending.len();
            collect_task_calls(
                &value,
                file.id,
                event,
                &mut pending,
                &mut call_counts,
                &mut diagnostics,
            );
            collect_task_results(&value, event, &mut pending);
            if pending.len() > first_pending {
                let line_sha256 = sha256_hex(line);
                for item in &mut pending[first_pending..] {
                    item.line_sha256.clone_from(&line_sha256);
                    item.index_checksum_matches = checksum_matches;
                }
            }
        }
        for item in pending {
            let result_context = if item.source_kind == "task_result_name" {
                Some(result_context(&item, &call_counts))
            } else {
                None
            };
            let association = association_for(
                &item.label,
                file.id,
                &filename_index,
                result_context.as_deref(),
            );
            occurrences.push(raw_occurrence(
                file,
                view.generation(),
                &item,
                result_context,
                association,
            ));
        }
    }
    for file in &selected {
        if let Some(stem) = filename_stem(&file.path) {
            let candidate_file_ids = filename_index.get(stem).cloned().unwrap_or_default();
            let collision = candidate_file_ids.len() > 1;
            let selector = format!("{SELECTOR_VERSION}|indexed-file-stem");
            let evidence = Evidence {
                kind: "indexed_filename".to_string(),
                provider: file.provider.label().to_string(),
                generation: view.generation().to_string(),
                file_id: file.id,
                selector_version: SELECTOR_VERSION.to_string(),
                selector: selector.clone(),
                coordinate: None,
                event: None,
                file_ordinal: None,
                span: None,
                span_checksum: None,
                line_sha256: None,
                block_sha256: None,
                manifest_sha256: None,
            };
            occurrences.push(LabelOccurrence {
                occurrence_id: occurrence_id(
                    view.generation(),
                    &evidence.provider,
                    file.id,
                    None,
                    None,
                    "indexed_filename_stem",
                    &selector,
                ),
                label: stem.to_string(),
                source_kind: "indexed_filename_stem".to_string(),
                basis: "derived".to_string(),
                status: if collision {
                    "ambiguous".to_string()
                } else {
                    "candidate".to_string()
                },
                reason: Some(if collision {
                    "multiple_indexed_files_share_exact_stem".to_string()
                } else {
                    "filename_is_index_metadata_not_raw_label_evidence".to_string()
                }),
                evidence,
                call_id: None,
                call_id_selector: None,
                call_shape: None,
                content_block: None,
                assignment_ordinal: None,
                occurrence_offset: None,
                result_shape: None,
                result_status: None,
                result_tool_kind: None,
                result_is_error: None,
                result_context: None,
                association: Some(Association {
                    status: if collision {
                        "ambiguous".to_string()
                    } else {
                        "candidate".to_string()
                    },
                    linked: false,
                    reason: if collision {
                        "same_stem_is_not_a_unique_file_identity".to_string()
                    } else {
                        "filename_stem_does_not_establish_a_child_or_session".to_string()
                    },
                    candidate_file_ids,
                }),
            });
        }
    }
    let raw_count = occurrences
        .iter()
        .filter(|occurrence| occurrence.evidence.kind == "raw_event")
        .count();
    let has_unavailable = unavailable
        || diagnostics
            .iter()
            .any(|diagnostic| diagnostic.status == "unavailable");
    let has_unsupported = unsupported
        || diagnostics
            .iter()
            .any(|diagnostic| diagnostic.status == "unsupported");
    let has_stale = diagnostics
        .iter()
        .any(|diagnostic| diagnostic.status == "stale");
    let status = if has_stale {
        "stale"
    } else if has_unavailable && raw_count > 0 {
        "partial"
    } else if has_unavailable {
        "unavailable"
    } else if raw_count > 0 && has_unsupported {
        "partial"
    } else if raw_count > 0 {
        "observed"
    } else if has_unsupported {
        "unsupported"
    } else {
        "missing"
    };
    let reason = if status == "missing" {
        Some("no_supported_call_or_result_label_fields_in_scope".to_string())
    } else if status == "unsupported" {
        Some("supported_label_source_could_not_be_reopened_or_parsed".to_string())
    } else if status == "unavailable" {
        Some("one_or_more_indexed_sources_could_not_be_read".to_string())
    } else if status == "stale" {
        Some("one_or_more_indexed_spans_did_not_match_source_bytes".to_string())
    } else if status == "partial" {
        Some("some_indexed_sources_or_events_were_unavailable_or_unsupported".to_string())
    } else {
        None
    };
    LabelScan {
        status: status.to_string(),
        reason,
        occurrences,
        diagnostics,
    }
}

fn filename_index(files: &[&ViewFile]) -> BTreeMap<String, Vec<u32>> {
    let mut index = BTreeMap::<String, Vec<u32>>::new();
    for file in files {
        if let Some(stem) = filename_stem(&file.path) {
            index.entry(stem.to_string()).or_default().push(file.id);
        }
    }
    for ids in index.values_mut() {
        ids.sort_unstable();
        ids.dedup();
    }
    index
}

fn filename_stem(path: &str) -> Option<&str> {
    let basename = path.rsplit(['/', '\\']).next()?;
    basename.strip_suffix(".jsonl")
}

fn indexed_line(bytes: &[u8], file_id: u32, span: SpanRef) -> Result<&[u8]> {
    if span.file != file_id {
        return Err(err("event span does not belong to its indexed file"));
    }
    let start = usize::try_from(span.off).map_err(|_| err("span offset is too large"))?;
    let length = span.len as usize;
    let end = start
        .checked_add(length)
        .ok_or_else(|| err("span end overflow"))?;
    bytes
        .get(start..end)
        .ok_or_else(|| err("indexed span is outside source bytes"))
}



