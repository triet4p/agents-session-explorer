//! Index-backed journal projection shared by the work and analytics commands.
//!
//! Both groups resolve the address index, open the pinned raw store and check
//! projected evidence against the same generation. Selection, rendering and
//! command-specific output stay with the owning command module.

use ase_core::{err, Encoding, Error, RawStore, Result, SpanRef};
use ase_index::{FsRawStore, Index};
use ase_postings::publication;
use ase_work::{JournalProjection, ManifestEntry, Window};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::sync::Arc;
use crate::cli_option::{opt, values};
use crate::index::{open_address, resolve_source};
use ase_work::layout::{self, ClassifiedJournal, Selection};
use crate::index_scope::{self, IndexedJournals, ProjectScope};

pub(crate) const PROJECT_BATCH_SCHEMA: &str = "indexed-project-batch-v1";
pub(crate) const PROJECT_BATCH_POLICY: &str = "skip_typed_snapshot_mismatch";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BatchCoverage {
    pub(crate) eligible_files: u64,
    pub(crate) accepted_files: u64,
    pub(crate) skipped_files: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BatchFile {
    pub(crate) file_id: u32,
    pub(crate) path: String,
    pub(crate) relative_path: String,
    pub(crate) status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) event_index: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ProjectBatchArtifact<T> {
    pub(crate) schema: String,
    pub(crate) command: String,
    pub(crate) index_path: String,
    pub(crate) generation: String,
    pub(crate) source_scope: Value,
    pub(crate) index_scope: Value,
    pub(crate) layout: Value,
    pub(crate) selection: Value,
    pub(crate) status: String,
    pub(crate) policy: String,
    pub(crate) coverage: BatchCoverage,
    pub(crate) files: Vec<BatchFile>,
    pub(crate) report: Value,
    pub(crate) accepted: Vec<T>,
    pub(crate) digest: String,
}

pub(crate) struct ProjectBatch {
    pub(crate) accepted: Vec<ProjectedWork>,
    pub(crate) accepted_files: Vec<WorkFile>,
    pub(crate) files: Vec<BatchFile>,
    pub(crate) coverage: BatchCoverage,
}

#[derive(Debug)]
pub(crate) struct SnapshotMismatch {
    pub(crate) reason: &'static str,
    pub(crate) event_index: Option<u32>,
}

#[derive(Debug)]
pub(crate) enum ProjectFileError {
    SnapshotMismatch(SnapshotMismatch),
    Fatal(Error),
}

impl std::fmt::Display for ProjectFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SnapshotMismatch(mismatch) => {
                write!(f, "snapshot mismatch: {}", mismatch.reason)?;
                if let Some(event_index) = mismatch.event_index {
                    write!(f, " (event {event_index})")?;
                }
                Ok(())
            }
            Self::Fatal(error) => write!(f, "{error}"),
        }
    }
}

impl From<Error> for ProjectFileError {
    fn from(error: Error) -> Self {
        Self::Fatal(error)
    }
}

fn snapshot_mismatch(reason: &'static str, event_index: Option<u32>) -> ProjectFileError {
    ProjectFileError::SnapshotMismatch(SnapshotMismatch { reason, event_index })
}

fn verify_indexed_snapshot(
    idx: &Index,
    file_id: u32,
    path: &str,
    encoding: Encoding,
    indexed_size: u64,
    bytes: &[u8],
) -> std::result::Result<(), ProjectFileError> {
    let current_size = match encoding {
        Encoding::Jsonl => bytes.len() as u64,
        Encoding::JsonlZstd => fs::metadata(path)
            .map_err(|e| ProjectFileError::Fatal(err(format!("stat {path}: {e}"))))?
            .len(),
    };
    if current_size != indexed_size {
        return Err(snapshot_mismatch("indexed_file_size_mismatch", None));
    }

    let view = idx.file(file_id)?;
    let event_start = view.event_start();
    let event_end = view.event_end();
    if event_start > event_end || event_end > idx.event_count {
        return Err(ProjectFileError::Fatal(err(format!(
            "invalid indexed event range for file {file_id}"
        ))));
    }

    let mut event_index = event_start;
    let mut offset = 0usize;
    for segment in bytes.split(|byte| *byte == b'\n') {
        if segment.is_empty() && offset >= bytes.len() {
            break;
        }
        let raw_len = segment.len();
        let mut line_len = raw_len;
        if line_len > 0 && segment[line_len - 1] == b'\r' {
            line_len -= 1;
        }
        let line = &segment[..line_len];
        let line_offset = offset as u64;
        offset = offset
            .checked_add(raw_len + 1)
            .ok_or_else(|| ProjectFileError::Fatal(err("source line offset overflow")))?;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if event_index >= event_end {
            return Err(snapshot_mismatch("indexed_event_count_mismatch", None));
        }

        let event = idx.event(event_index)?;
        let span = event.span();
        if span.file != file_id {
            return Err(ProjectFileError::Fatal(err(format!(
                "index event {event_index} belongs to another file"
            ))));
        }
        let line_len = u32::try_from(line_len)
            .map_err(|_| ProjectFileError::Fatal(err("source line exceeds index span limit")))?;
        if span.off != line_offset || span.len != line_len {
            return Err(snapshot_mismatch(
                "indexed_event_span_mismatch",
                Some(event_index),
            ));
        }
        if ase_ingest::util::fnv64(line) != event.hash() {
            return Err(snapshot_mismatch(
                "indexed_event_digest_mismatch",
                Some(event_index),
            ));
        }
        event_index += 1;
    }
    if event_index != event_end {
        return Err(snapshot_mismatch("indexed_event_count_mismatch", None));
    }
    Ok(())
}

// ---------------------------------------------------------- work projection

#[derive(Clone)]
pub(crate) struct WorkFile {
    pub(crate) file_id: u32,
    pub(crate) rel: String,
    pub(crate) layout: ase_work::util::Layout,
    pub(crate) project: String,
    pub(crate) tree_key: String,
}

pub(crate) struct SelectedWork {
    pub(crate) files: Vec<WorkFile>,
    pub(crate) root_journals_scanned: u64,
    pub(crate) root_journals_selected: u64,
    pub(crate) root_journals_outside_window: u64,
    pub(crate) root_journals_missing_header: u64,
    pub(crate) index_files_omp: u64,
    pub(crate) index_files_in_scope: u64,
    pub(crate) index_files_outside_scope: u64,
    pub(crate) layout_unclassified: u64,
    pub(crate) layout_orphan_children: u64,
    pub(crate) layout_rejected: u64,
}

pub(crate) struct ProjectedWork {
    pub(crate) projection: JournalProjection,
    pub(crate) entry: ManifestEntry,
}

pub(crate) fn project_selection_options(
    args: &[String],
    window: Option<Window>,
    limit: Option<usize>,
) -> Value {
    json!({
        "layout": opt(args, "--layout"),
        "start": window.map(|w| ase_work::format_iso_ms(w.start_ms)),
        "end": window.map(|w| ase_work::format_iso_ms(w.end_ms)),
        "limit": limit
    })
}

pub(crate) fn selection_args(selection: &Value) -> Result<Vec<String>> {
    let mut args = Vec::new();
    if let Some(layout) = selection["layout"].as_str() {
        args.extend(["--layout".to_string(), layout.to_string()]);
    }
    match (selection["start"].as_str(), selection["end"].as_str()) {
        (Some(start), Some(end)) => args.extend([
            "--start".to_string(),
            start.to_string(),
            "--end".to_string(),
            end.to_string(),
        ]),
        (None, None) => {}
        _ => return Err(err("invalid project batch selection window")),
    }
    if let Some(limit) = selection["limit"].as_u64() {
        let limit = usize::try_from(limit)
            .map_err(|_| err("project batch selection limit is too large"))?;
        args.extend(["--limit".to_string(), limit.to_string()]);
    } else if !selection["limit"].is_null() {
        return Err(err("invalid project batch selection limit"));
    }
    Ok(args)
}

pub(crate) fn complete_project_batch(
    idx: &Index,
    files: &[WorkFile],
    results: Vec<std::result::Result<ProjectedWork, ProjectFileError>>,
    skip_snapshot_mismatch: bool,
) -> Result<ProjectBatch> {
    if files.len() != results.len() {
        return Err(err("project batch file and result counts differ"));
    }
    let mut accepted = Vec::with_capacity(files.len());
    let mut accepted_files = Vec::with_capacity(files.len());
    let mut outcomes = Vec::with_capacity(files.len());
    for (file, result) in files.iter().zip(results) {
        let path = idx.file(file.file_id)?.path().to_string();
        match result {
            Ok(item) => {
                outcomes.push(BatchFile {
                    file_id: file.file_id,
                    path,
                    relative_path: file.rel.clone(),
                    status: "accepted".to_string(),
                    reason: None,
                    event_index: None,
                });
                accepted_files.push(file.clone());
                accepted.push(item);
            }
            Err(ProjectFileError::SnapshotMismatch(mismatch)) if skip_snapshot_mismatch => {
                outcomes.push(BatchFile {
                    file_id: file.file_id,
                    path,
                    relative_path: file.rel.clone(),
                    status: "skipped".to_string(),
                    reason: Some(mismatch.reason.to_string()),
                    event_index: mismatch.event_index,
                });
            }
            Err(error) => {
                return Err(err(format!("project file {}: {error}", file.rel)));
            }
        }
    }
    let coverage = BatchCoverage {
        eligible_files: files.len() as u64,
        accepted_files: accepted.len() as u64,
        skipped_files: (outcomes.len() - accepted.len()) as u64,
    };
    Ok(ProjectBatch { accepted, accepted_files, files: outcomes, coverage })
}

pub(crate) fn project_batch_view(
    batch: &ProjectBatch,
    skip_snapshot_mismatch: bool,
    report_path: Option<&str>,
) -> Value {
    let status = if batch.coverage.skipped_files > 0 {
        "partial"
    } else {
        "complete"
    };
    let files: Vec<Value> = batch
        .files
        .iter()
        .map(|file| {
            json!({
                "file_id": file.file_id,
                "status": file.status,
                "reason": file.reason,
                "event_index": file.event_index
            })
        })
        .collect();
    let mut value = json!({
        "schema": PROJECT_BATCH_SCHEMA,
        "policy": if skip_snapshot_mismatch { PROJECT_BATCH_POLICY } else { "fail_closed" },
        "status": status,
        "coverage": batch.coverage,
        "files": files,
        "exit_code_partial": 3,
        "reopen": {
            "accepted_files_only": true,
            "skipped_files_reused_without_raw_reads": true
        }
    });
    if let Some(path) = report_path {
        value["reopen"]["batch_report"] = json!(path);
    }
    value
}

pub(crate) fn validate_batch_artifact<T>(
    artifact: &ProjectBatchArtifact<T>,
    command: &str,
) -> Result<()> {
    if artifact.schema != PROJECT_BATCH_SCHEMA || artifact.command != command {
        return Err(err("project batch report command or schema mismatch"));
    }
    if artifact.index_path.is_empty() || artifact.generation.is_empty() {
        return Err(err("project batch report is missing its index pin"));
    }
    let mut accepted = 0u64;
    let mut skipped = 0u64;
    let mut seen = std::collections::BTreeSet::new();
    for file in &artifact.files {
        if !seen.insert(file.file_id) || file.path.is_empty() || file.relative_path.is_empty() {
            return Err(err("project batch report has an invalid file identity"));
        }
        match file.status.as_str() {
            "accepted" if file.reason.is_none() && file.event_index.is_none() => accepted += 1,
            "skipped"
                if matches!(
                    file.reason.as_deref(),
                    Some("indexed_file_size_mismatch")
                        | Some("indexed_event_count_mismatch")
                        | Some("indexed_event_span_mismatch")
                        | Some("indexed_event_digest_mismatch")
                ) =>
            {
                skipped += 1
            }
            _ => return Err(err("project batch report has an invalid file outcome")),
        }
    }
    if artifact.coverage.eligible_files != artifact.files.len() as u64
        || artifact.coverage.accepted_files != accepted
        || artifact.coverage.skipped_files != skipped
        || accepted + skipped != artifact.coverage.eligible_files
        || accepted != artifact.accepted.len() as u64
        || artifact.status != if skipped > 0 { "partial" } else { "complete" }
        || (artifact.policy != "fail_closed" && artifact.policy != PROJECT_BATCH_POLICY)
        || (skipped > 0 && artifact.policy != PROJECT_BATCH_POLICY)
    {
        return Err(err("project batch report coverage or status is inconsistent"));
    }
    let reported_coverage = serde_json::to_value(&artifact.coverage)
        .map_err(|e| err(format!("serialize batch coverage: {e}")))?;
    if artifact.report["command"].as_str() != Some(command)
        || artifact.report["generation"].as_str() != Some(artifact.generation.as_str())
        || artifact.report["batch"]["status"].as_str() != Some(artifact.status.as_str())
        || artifact.report["batch"]["coverage"] != reported_coverage
    {
        return Err(err("project batch report does not match its saved report"));
    }
    Ok(())
}

pub(crate) fn batch_scope(
    args: &[String],
    index_path: &str,
    generation: &str,
    source_scope: &Value,
    index_scope_report: &Value,
    command: &str,
) -> Result<(ProjectScope, IndexedJournals)> {
    if let Some(index) = opt(args, "--index") {
        if index != index_path {
            return Err(err("project batch reopen must use the saved logical --index path"));
        }
    }
    if let Some(pinned) = opt(args, "--generation") {
        if pinned != generation {
            return Err(err("project batch reopen --generation differs from the saved pin"));
        }
    }
    let saved_filters: Vec<String> = source_scope["filter_roots"]
        .as_array()
        .ok_or_else(|| err("project batch report has no saved source filters"))?
        .iter()
        .map(|root| {
            root.as_str()
                .map(str::to_string)
                .ok_or_else(|| err("project batch report has an invalid source filter"))
        })
        .collect::<Result<_>>()?;
    let supplied_filters = values(args, "--omp-root")?;
    if !supplied_filters.is_empty() && supplied_filters != saved_filters {
        return Err(err("project batch reopen scope differs from the saved source filters"));
    }

    let mut scope_args = vec!["--index".to_string(), index_path.to_string()];
    if source_scope["source"].as_str() == Some("publication") {
        scope_args.extend(["--generation".to_string(), generation.to_string()]);
    }
    for root in saved_filters {
        scope_args.extend(["--omp-root".to_string(), root]);
    }
    let scope = index_scope::load(&scope_args, command)?;
    if scope.generation != generation || &scope.report != source_scope {
        return Err(err("project batch reopen pin or source scope mismatch"));
    }
    let indexed = index_scope::indexed_journals(&scope)?;
    if indexed.report != *index_scope_report {
        return Err(err("project batch reopen indexed scope mismatch"));
    }
    Ok((scope, indexed))
}

pub(crate) fn validate_batch_files(
    idx: &Index,
    expected: &[BatchFile],
    selected: &[WorkFile],
) -> Result<()> {
    if expected.len() != selected.len() {
        return Err(err("project batch reopen file set differs from the saved selection"));
    }
    for (expected, selected) in expected.iter().zip(selected) {
        let view = idx.file(selected.file_id)?;
        let path = view.path();
        if expected.file_id != selected.file_id
            || expected.path.as_str() != path
            || expected.relative_path != selected.rel
        {
            return Err(err("project batch reopen file set differs from the saved selection"));
        }
    }
    Ok(())
}

pub(crate) struct BatchReopenSummary {
    pub(crate) checked_files: u64,
    pub(crate) verified_files: u64,
    pub(crate) stale_files: u64,
    pub(crate) evidence_checked: u64,
    pub(crate) evidence_verified: u64,
    pub(crate) runtime_checked: u64,
    pub(crate) runtime_verified: u64,
    pub(crate) failures: Vec<Value>,
}

pub(crate) fn reopen_accepted_batch(
    idx: &Index,
    store: &FsRawStore,
    generation: &str,
    files: &[BatchFile],
    projections: &[&JournalProjection],
) -> Result<BatchReopenSummary> {
    let accepted_files: Vec<&BatchFile> =
        files.iter().filter(|file| file.status == "accepted").collect();
    if accepted_files.len() != projections.len() {
        return Err(err("project batch accepted file and projection counts differ"));
    }
    let mut summary = BatchReopenSummary {
        checked_files: 0,
        verified_files: 0,
        stale_files: 0,
        evidence_checked: 0,
        evidence_verified: 0,
        runtime_checked: 0,
        runtime_verified: 0,
        failures: Vec::new(),
    };
    for (file, projection) in accepted_files.into_iter().zip(projections) {
        if projection.file_id != file.file_id
            || projection.path != file.path
            || projection.generation != generation
        {
            return Err(err("project batch accepted projection does not match its file pin"));
        }
        let view = idx.file(file.file_id)?;
        if view.path() != file.path {
            return Err(err("project batch file mapping differs from the pinned index"));
        }
        let bytes = store.bytes(file.file_id)?;
        let report = ase_work::reopen_bytes(projection, &bytes, generation);
        summary.checked_files += 1;
        summary.evidence_checked += report.evidence_checked as u64;
        summary.evidence_verified += report.evidence_verified as u64;
        summary.runtime_checked += report.runtime_checked as u64;
        summary.runtime_verified += report.runtime_verified as u64;
        if report.status == "verified" {
            summary.verified_files += 1;
        } else {
            summary.stale_files += 1;
            summary.failures.push(json!({
                "file_id": file.file_id,
                "status": report.status,
                "errors": report.errors
            }));
        }
    }
    Ok(summary)
}

pub(crate) fn batch_reopen_value<T>(
    artifact: &ProjectBatchArtifact<T>,
    summary: &BatchReopenSummary,
    command: &str,
) -> Value {
    let reopen_status = if summary.stale_files == 0 {
        "verified"
    } else {
        "stale"
    };
    let status = if artifact.status == "partial" {
        "partial"
    } else if reopen_status == "stale" {
        "stale"
    } else {
        "verified"
    };
    json!({
        "command": command,
        "status": status,
        "source_status": artifact.status,
        "reopen_status": reopen_status,
        "generation": artifact.generation,
        "index_path": artifact.index_path,
        "source_scope": artifact.source_scope,
        "index_scope": artifact.index_scope,
        "layout": artifact.layout,
        "selection": artifact.selection,
        "coverage": artifact.coverage,
        "files": artifact.files,
        "source_report": artifact.report,
        "files_checked": summary.checked_files,
        "files_verified": summary.verified_files,
        "files_stale": summary.stale_files,
        "evidence_checked": summary.evidence_checked,
        "evidence_verified": summary.evidence_verified,
        "runtime_checked": summary.runtime_checked,
        "runtime_verified": summary.runtime_verified,
        "failures": summary.failures,
        "exit_code_partial_or_stale": 3
    })
}

pub(crate) fn write_batch_report(path: &str, mut value: Value) -> Result<String> {
    if !value.is_object() {
        return Err(err("project batch report must be a JSON object"));
    }
    value.as_object_mut().unwrap().remove("digest");
    let bytes = serde_json::to_vec(&value)
        .map_err(|e| err(format!("serialize project batch report: {e}")))?;
    let digest = ase_work::sha256_hex(&bytes);
    value
        .as_object_mut()
        .unwrap()
        .insert("digest".to_string(), Value::String(digest.clone()));
    let content = serde_json::to_vec_pretty(&value)
        .map_err(|e| err(format!("serialize project batch report: {e}")))?;
    fs::write(path, content).map_err(|e| err(format!("write project batch report {path}: {e}")))?;
    Ok(digest)
}

pub(crate) fn parse_batch_report<T: DeserializeOwned>(
    bytes: &[u8],
    path: &str,
) -> Result<Option<ProjectBatchArtifact<T>>> {
    let Ok(mut value) = serde_json::from_slice::<Value>(bytes) else {
        return Ok(None);
    };
    if value["schema"].as_str() != Some(PROJECT_BATCH_SCHEMA) {
        return Ok(None);
    }
    let digest = value
        .as_object_mut()
        .and_then(|object| object.remove("digest"))
        .and_then(|value| value.as_str().map(str::to_string))
        .ok_or_else(|| err(format!("project batch report {path} has no digest")))?;
    let canonical = serde_json::to_vec(&value)
        .map_err(|e| err(format!("serialize project batch report {path}: {e}")))?;
    if ase_work::sha256_hex(&canonical) != digest {
        return Err(err(format!("project batch report {path} digest mismatch")));
    }
    value
        .as_object_mut()
        .ok_or_else(|| err(format!("project batch report {path} must be a JSON object")))?
        .insert("digest".to_string(), Value::String(digest));
    let artifact = serde_json::from_value(value)
        .map_err(|e| err(format!("parse project batch report {path}: {e}")))?;
    Ok(Some(artifact))
}


/// Resolve the optional explicit layout choice shared by the project commands.
pub(crate) fn layout_selection(indexed: &IndexedJournals, args: &[String]) -> Result<Selection> {
    let explicit = match opt(args, "--layout") {
        Some(value) => Some(
            layout::Mode::parse(&value)
                .ok_or_else(|| err(format!("--layout must be collection or direct, got {value}")))?,
        ),
        None => None,
    };
    let paths = indexed
        .files
        .iter()
        .map(|journal| layout::JournalPath {
            root: journal.root.clone(),
            rel: journal.rel.clone(),
        })
        .collect::<Vec<_>>();
    layout::classify(&paths, explicit)
}


pub(crate) fn layout_report(selection: &Selection) -> Result<Value> {
    serde_json::to_value(selection).map_err(|e| err(format!("serialize layout report: {e}")))
}


/// Reattach a pinned index file id to one classified journal path.
pub(crate) fn work_file(indexed: &IndexedJournals, item: &ClassifiedJournal) -> Result<WorkFile> {
    let file_id = indexed
        .files
        .iter()
        .find(|journal| journal.root == item.root && journal.rel == item.rel)
        .map(|journal| journal.file_id)
        .ok_or_else(|| err(format!("classified journal not found in index scope: {}", item.rel)))?;
    let tree_stem = item
        .tree_relpath
        .strip_suffix(".jsonl")
        .unwrap_or(&item.tree_relpath)
        .to_string();
    Ok(WorkFile {
        file_id,
        rel: item.rel.clone(),
        layout: ase_work::util::Layout {
            kind: item.kind,
            tree_relpath: item.tree_relpath.clone(),
            tree_stem,
        },
        project: item.project.clone(),
        tree_key: item.tree_key.clone(),
    })
}


/// Address-only projection: the named path is used when no publication pins
/// an address, but only when that path itself opens as an address index.
pub(crate) fn load_work(args: &[String]) -> Result<(Arc<Index>, FsRawStore, String)> {
    let (address, _, reason) = resolve_source(args);
    let idx = Arc::new(open_address(&address, reason.as_deref())?);
    let (_, digest) = publication::sha256_file(&address)?;
    let generation = format!("index-sha256:{digest}");
    let store = FsRawStore::new(idx.clone());
    Ok((idx, store, generation))
}


pub(crate) fn parse_work_window(args: &[String]) -> Result<Option<Window>> {
    let start = opt(args, "--start");
    let end = opt(args, "--end");
    match (start, end) {
        (None, None) => Ok(None),
        (Some(start), Some(end)) => {
            let start_ms = ase_work::parse_ts_opt(Some(&start))
                .ok_or_else(|| err(format!("invalid --start timestamp: {start}")))?;
            let end_ms = ase_work::parse_ts_opt(Some(&end))
                .ok_or_else(|| err(format!("invalid --end timestamp: {end}")))?;
            if end_ms <= start_ms {
                return Err(err("--end must be after --start"));
            }
            Ok(Some(Window { start_ms, end_ms }))
        }
        _ => Err(err("work project needs both --start and --end, or neither")),
    }
}


pub(crate) fn validate_work_projection(idx: &Index, projection: &JournalProjection) -> Result<()> {
    let check = |ev: &ase_work::EvidenceRef| -> Result<()> {
        let event = idx.event(ev.event)?;
        let expected = SpanRef { file: ev.span.file, off: ev.span.off, len: ev.span.len };
        if event.span() != expected {
            return Err(err(format!(
                "projection evidence span differs from index at event {}",
                ev.event
            )));
        }
        if format!("{:016x}", event.hash()) != ev.index_checksum {
            return Err(err(format!(
                "projection evidence checksum differs from index at event {}",
                ev.event
            )));
        }
        Ok(())
    };
    if let Some(ev) = &projection.active_leaf.evidence {
        check(ev)?;
    }
    for turn in &projection.turns {
        check(&turn.evidence)?;
    }
    for episode in projection.episodes_primary.iter().chain(projection.episodes_wide.iter()) {
        if let Some(ev) = &episode.evidence {
            check(ev)?;
        }
    }
    for turn in &projection.runtime {
        check(&turn.evidence)?;
    }
    Ok(())
}


pub(crate) fn project_work_file(
    idx: &Index,
    store: &FsRawStore,
    file: &WorkFile,
    generation: &str,
    window: Option<Window>,
) -> std::result::Result<ProjectedWork, ProjectFileError> {
    let view = idx.file(file.file_id)?;
    let bytes = store.bytes(file.file_id)?;
    verify_indexed_snapshot(
        idx,
        file.file_id,
        view.path(),
        view.encoding(),
        view.size(),
        &bytes,
    )?;
    let sha = ase_work::sha256_hex(&bytes);
    let sid = ase_work::source_id(&file.rel);
    let options = ase_work::ProjectOptions {
        file_id: file.file_id,
        path: view.path(),
        source_id: &sid,
        generation,
        sha256: &sha,
        event_base: view.event_start(),
        explicit_leaf: None,
        window,
    };
    let projection = ase_work::project_bytes(&options, &bytes)?;
    if projection.counts.parse_errors > 0 {
        return Err(ProjectFileError::Fatal(err(format!(
            "projection parser rejected {} record(s)",
            projection.counts.parse_errors
        ))));
    }
    validate_work_projection(idx, &projection)?;
    let head_len = bytes.len().min(4096);
    let tail_start = bytes.len().saturating_sub(4096);
    let entry = ManifestEntry {
        relpath: file.rel.clone(),
        size: bytes.len() as u64,
        sha256: sha.clone(),
        head_sha256: ase_work::sha256_hex(&bytes[..head_len]),
        tail_sha256: ase_work::sha256_hex(&bytes[tail_start..]),
        kind: file.layout.kind.to_string(),
        tree_relpath: file.layout.tree_relpath.clone(),
        session_id: projection.header.session_id.clone(),
        header_timestamp: projection.header.timestamp.clone(),
        parent_session: projection.header.parent_session.clone(),
        filename_timestamp: ase_work::filename_timestamp(&file.rel)
            .map(ase_work::format_iso_ms),
        header_ok: projection.header.header_ok,
    };
    Ok(ProjectedWork { projection, entry })
}


pub(crate) fn read_jsonl<T: DeserializeOwned>(path: &str) -> Result<Vec<T>> {
    let bytes = fs::read(path).map_err(|e| err(format!("read {path}: {e}")))?;
    read_jsonl_bytes(path, &bytes)
}

pub(crate) fn read_jsonl_bytes<T: DeserializeOwned>(path: &str, bytes: &[u8]) -> Result<Vec<T>> {
    let text = std::str::from_utf8(bytes).map_err(|e| err(format!("read {path}: {e}")))?;
    let mut out = Vec::new();
    for (line_no, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        out.push(
            serde_json::from_str::<T>(line)
                .map_err(|e| err(format!("parse {path}:{}: {e}", line_no + 1)))?,
        );
    }
    Ok(out)
}
