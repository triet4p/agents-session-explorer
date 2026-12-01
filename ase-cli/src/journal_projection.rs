//! Index-backed journal projection shared by the work and analytics commands.
//!
//! Both groups resolve the address index, open the pinned raw store and check
//! projected evidence against the same generation. Selection, rendering and
//! command-specific output stay with the owning command module.

use ase_core::{err, RawStore, Result, SpanRef};
use ase_index::{FsRawStore, Index};
use ase_postings::publication;
use ase_work::{JournalProjection, ManifestEntry, Window};
use std::fs;
use std::sync::Arc;
use crate::cli_option::opt;
use crate::index::{open_address, resolve_source};
use ase_work::layout::{self, ClassifiedJournal, Selection};
use crate::index_scope::IndexedJournals;
use serde_json::Value;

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
) -> Result<ProjectedWork> {
    let view = idx.file(file.file_id)?;
    let bytes = store.bytes(file.file_id)?;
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


pub(crate) fn read_jsonl<T: serde::de::DeserializeOwned>(path: &str) -> Result<Vec<T>> {
    let bytes = fs::read(path).map_err(|e| err(format!("read {path}: {e}")))?;
    let text = String::from_utf8(bytes).map_err(|e| err(format!("read {path}: {e}")))?;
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
