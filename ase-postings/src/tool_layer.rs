//! Separate opt-in SQLite artifact for allowlisted tool fields.
//!
//! Metadata mode stores only tool names and typed error status. Contents mode
//! additionally indexes explicit command/path fields and selected result text.
//! Storage holds tokens plus digests; reopen always re-derives values from raw
//! bytes and never treats a stored token or value as evidence.

use ase_core::{
    err, Provider, Result, SpanRef, TOOL_CAPABILITY_VERSION, TOOL_LAYER_VERSION,
    TOOL_POLICY_VERSION, TOOL_SCHEMA_VERSION,
};
use ase_ingest::tool_projection::{
    field_digest, limits, parse_mode, tool_candidates, ToolField, MODE_METADATA, MODE_OFF,
};
use ase_index::{sha256_hex, DecodedCorpus, Index};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::publication::{ArtifactRef, Publication, ToolPublication};

/// Canonical metadata for one published tool artifact.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolCounts {
    pub fields: u64,
    pub truncated: u64,
    pub skipped: BTreeMap<String, u64>,
}

impl ToolCounts {
    pub fn flatten(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        out.insert("tool_fields".to_string(), self.fields);
        out.insert("tool_truncated".to_string(), self.truncated);
        for (reason, count) in &self.skipped {
            out.insert(format!("tool_skip_{reason}"), *count);
        }
        out
    }
}
#[derive(Clone)]
pub struct ToolWriterInput<'a> {
    pub corpus: &'a DecodedCorpus,
    pub generation: &'a str,
    pub core_digest: &'a str,
    pub mode: &'a str,
}

pub fn versions() -> BTreeMap<String, String> {
    [
        ("tool_capability", TOOL_CAPABILITY_VERSION),
        ("tool_policy", TOOL_POLICY_VERSION),
        ("tool_schema", TOOL_SCHEMA_VERSION),
        ("tool_selector", TOOL_LAYER_VERSION),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

pub fn validate_versions(stored: &BTreeMap<String, String>) -> Result<()> {
    let expected = versions();
    if stored != &expected {
        return Err(err("tool version set mismatch"));
    }
    Ok(())
}

/// Fingerprint binds mode, versions, limits and the core digest together. It
/// is recorded in the artifact, manifest and pointer before publication.
pub fn policy_fingerprint(mode: &str, core_digest: &str) -> String {
    let value = serde_json::json!({
        "mode": mode,
        "versions": versions(),
        "limits": limits(),
        "core_digest": core_digest,
    });
    sha256_hex(value.to_string().as_bytes())
}

fn schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "PRAGMA journal_mode=OFF;
         PRAGMA synchronous=OFF;
         PRAGMA temp_store=MEMORY;
         PRAGMA page_size=4096;
         BEGIN;
         CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE tool_fields (
             rowid INTEGER PRIMARY KEY,
             generation TEXT NOT NULL,
             event_idx INTEGER NOT NULL,
             file INTEGER NOT NULL,
             span_off INTEGER NOT NULL,
             span_len INTEGER NOT NULL,
             selector TEXT NOT NULL,
             provider TEXT NOT NULL,
             field TEXT NOT NULL,
             kind TEXT NOT NULL,
             mode TEXT NOT NULL,
             digest TEXT NOT NULL,
             truncated INTEGER NOT NULL,
             session_local INTEGER NOT NULL,
             parent_idx INTEGER NOT NULL
         );
         CREATE INDEX tool_fields_lookup ON tool_fields(generation, event_idx, selector);
         CREATE VIRTUAL TABLE fts_tool USING fts5(
             value, content='', tokenize='unicode61 remove_diacritics 0'
         );
         COMMIT;",
    )
    .map_err(|e| err(format!("tool schema: {e}")))
}

pub fn write_tool_layer(input: ToolWriterInput<'_>, out: &Path) -> Result<ToolCounts> {
    let mode = parse_mode(input.mode)?;
    if mode == MODE_OFF {
        return Err(err("tool artifacts require a metadata or contents mode"));
    }
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| err(format!("create {}: {e}", parent.display())))?;
    }
    let db = Connection::open(out).map_err(|e| err(format!("create tool db: {e}")))?;
    schema(&db)?;
    let tx = db.unchecked_transaction().map_err(|e| err(format!("tool transaction: {e}")))?;
    let mut insert = tx
        .prepare(
            "INSERT INTO tool_fields(rowid,generation,event_idx,file,span_off,span_len,selector,
                provider,field,kind,mode,digest,truncated,session_local,parent_idx)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        )
        .map_err(|e| err(format!("tool field prepare: {e}")))?;
    let mut fts = tx
        .prepare("INSERT INTO fts_tool(rowid, value) VALUES (?1, ?2)")
        .map_err(|e| err(format!("tool fts prepare: {e}")))?;
    let mut counts = ToolCounts::default();
    let mut rowid = 0i64;

    for (file_idx, decoded) in input.corpus.decoded.iter().enumerate() {
        let file = &input.corpus.files[file_idx];
        let bytes = ase_ingest::read_source_bytes(&file.path, file.encoding)?;
        let base = input.corpus.bases[file_idx];
        for (local, event) in decoded.events.iter().enumerate() {
            let line = bytes
                .get(event.span.off as usize..event.span.off as usize + event.span.len as usize)
                .ok_or_else(|| err("tool projection span outside raw source"))?;
            let extraction = tool_candidates(file.provider, line);
            for (reason, n) in &extraction.skipped {
                *counts.skipped.entry(reason.clone()).or_insert(0) += n;
            }
            for candidate in extraction.candidates {
                if mode == MODE_METADATA && candidate.field.mode() != MODE_METADATA {
                    continue;
                }
                rowid += 1;
                let digest = field_digest(&candidate);
                insert
                    .execute(params![
                        rowid,
                        input.generation,
                        (base + local as u32) as i64,
                        event.span.file as i64,
                        event.span.off as i64,
                        event.span.len as i64,
                        candidate.selector,
                        file.provider.label(),
                        candidate.field.label(),
                        candidate.kind,
                        candidate.field.mode(),
                        digest,
                        candidate.truncated as i64,
                        event.session_local as i64,
                        event.parent_idx as i64,
                    ])
                    .map_err(|e| err(format!("tool field insert: {e}")))?;
                // Value bytes exist only as tokenizer input in a contentless
                // FTS table; no column holds them for `open` to quote.
                fts.execute(params![rowid, candidate.value])
                    .map_err(|e| err(format!("tool fts insert: {e}")))?;
                counts.fields += 1;
                if candidate.truncated {
                    counts.truncated += 1;
                }
            }
        }
    }
    drop(insert);
    drop(fts);

    let mut meta = tx
        .prepare("INSERT INTO meta(key,value) VALUES (?1, ?2)")
        .map_err(|e| err(format!("tool meta prepare: {e}")))?;
    let digest = policy_fingerprint(mode, input.core_digest);
    let records: BTreeMap<String, String> = [
        ("generation", input.generation.to_string()),
        ("core_digest", input.core_digest.to_string()),
        ("mode", mode.to_string()),
        ("policy_fingerprint", digest),
        ("limits", serde_json::to_string(&limits()).unwrap()),
        ("counts", serde_json::to_string(&counts).unwrap()),
    ]
    .map(|(k, v)| (k.to_string(), v))
    .into_iter()
    .chain(versions().into_iter().map(|(k, v)| (format!("version_{k}"), v)))
    .collect();
    for (k, v) in records {
        meta.execute(params![k, v])
            .map_err(|e| err(format!("tool meta insert: {e}")))?;
    }
    drop(meta);
    tx.commit().map_err(|e| err(format!("tool commit: {e}")))?;
    Ok(counts)
}

pub fn publication(
    mode: &str,
    core_digest: &str,
    counts: &ToolCounts,
    artifact: ArtifactRef,
) -> ToolPublication {
    ToolPublication {
        mode: mode.to_string(),
        schema: crate::publication::SCHEMA,
        versions: versions(),
        limits: limits(),
        counts: counts.flatten(),
        policy_fingerprint: policy_fingerprint(mode, core_digest),
        artifact,
    }
}

/// Check the artifact's own metadata against the published fingerprint before
/// any reader uses it. A mixed or stale generation is rejected here.
pub fn validate_meta(path: &Path, generation: &str, core_digest: &str, tool: &ToolPublication) -> Result<()> {
    validate_versions(&tool.versions)?;
    if tool.schema != crate::publication::SCHEMA {
        return Err(err("tool schema mismatch"));
    }
    if tool.policy_fingerprint != policy_fingerprint(&tool.mode, core_digest) {
        return Err(err("tool policy fingerprint mismatch"));
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| err(format!("open tool db: {e}")))?;
    let mut stmt = db
        .prepare("SELECT key, value FROM meta")
        .map_err(|e| err(format!("tool meta query: {e}")))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| err(format!("tool meta rows: {e}")))?;
    let mut found = BTreeMap::new();
    for row in rows {
        let (k, v) = row.map_err(|e| err(format!("tool meta row: {e}")))?;
        found.insert(k, v);
    }
    for (k, v) in versions() {
        if found.get(&format!("version_{k}")) != Some(&v) {
            return Err(err("tool metadata version mismatch"));
        }
    }
    let expected = [
        ("generation", generation.to_string()),
        ("mode", tool.mode.clone()),
        ("policy_fingerprint", tool.policy_fingerprint.clone()),
        ("limits", serde_json::to_string(&tool.limits).unwrap()),
    ];
    for (k, v) in expected {
        if found.get(k) != Some(&v) {
            return Err(err(format!("tool metadata mismatch: {k}")));
        }
    }
    let stored_counts: ToolCounts = serde_json::from_str(
        found.get("counts").ok_or_else(|| err("tool metadata counts missing"))?,
    )
    .map_err(|e| err(format!("tool metadata counts: {e}")))?;
    if stored_counts.flatten() != tool.counts {
        return Err(err("tool metadata counts mismatch"));
    }
    let core = found.get("core_digest").ok_or_else(|| err("tool core digest missing"))?;
    if core != core_digest {
        return Err(err("tool core digest differs from publication"));
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct ToolRecord {
    pub event: u32,
    pub selector: String,
    pub provider: Provider,
    pub field: ToolField,
    pub kind: String,
    pub mode: String,
    pub span: SpanRef,
    pub digest: String,
    pub truncated: bool,
    pub session_local: u32,
    pub parent_idx: u32,
}

pub fn field_from_label(label: &str) -> Option<ToolField> {
    match label {
        "name" => Some(ToolField::Name),
        "status" => Some(ToolField::Status),
        "command" => Some(ToolField::Command),
        "path" => Some(ToolField::Path),
        "text" => Some(ToolField::Text),
        _ => None,
    }
}

pub fn is_tool_selector(selector: &str) -> bool {
    selector
        .strip_prefix(TOOL_LAYER_VERSION)
        .map(|rest| rest.starts_with('|'))
        .unwrap_or(false)
}

pub fn record_by_selector(
    published: &Publication,
    event: u32,
    selector: &str,
) -> Result<Option<ToolRecord>> {
    let Some(tool) = &published.tool else {
        return Err(err("tool layer unavailable for this publication"));
    };
    let Some(path) = &published.tool_path else {
        return Err(err("tool artifact missing from publication"));
    };
    let _ = tool;
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| err(format!("open tool db: {e}")))?;
    let mut stmt = db
        .prepare(
            "SELECT event_idx,selector,provider,field,kind,mode,file,span_off,span_len,digest,
                    truncated,session_local,parent_idx
             FROM tool_fields WHERE generation=?1 AND event_idx=?2 AND selector=?3",
        )
        .map_err(|e| err(format!("tool record prepare: {e}")))?;
    let mut rows = stmt
        .query_map(params![published.generation, event as i64, selector], |r| {
            let provider = match r.get::<_, String>(2)?.as_str() {
                "codex" => Provider::Codex,
                _ => Provider::Omp,
            };
            let field = field_from_label(&r.get::<_, String>(3)?)
                .ok_or_else(|| rusqlite::Error::InvalidQuery)?;
            Ok(ToolRecord {
                event: r.get(0)?,
                selector: r.get(1)?,
                provider,
                field,
                kind: r.get(4)?,
                mode: r.get(5)?,
                span: SpanRef {
                    file: r.get(6)?,
                    off: r.get::<_, i64>(7)? as u64,
                    len: r.get(8)?,
                },
                digest: r.get(9)?,
                truncated: r.get::<_, i64>(10)? != 0,
                session_local: r.get(11)?,
                parent_idx: r.get(12)?,
            })
        })
        .map_err(|e| err(format!("tool record query: {e}")))?;
    match rows.next() {
        Some(row) => row.map(Some).map_err(|e| err(format!("tool record row: {e}"))),
        None => Ok(None),
    }
}

/// Metadata-only hit from the opt-in tool FTS. No field value is carried.
#[derive(Clone, Debug)]
pub struct ToolSearchHit {
    pub rowid: i64,
    pub event: u32,
    pub selector: String,
    pub provider: Provider,
    pub field: ToolField,
    pub kind: String,
    pub mode: String,
    pub truncated: bool,
    pub score: f64,
    pub span: SpanRef,
    pub session_local: u32,
    pub parent_idx: u32,
}

/// Search only the validated tool artifact of one publication. This query
/// never reads raw source bytes, walks a source tree or falls back to prose.
/// A publication without a tool layer is an error, not an empty hit set.
pub fn search_tool(
    published: &Publication,
    index: &Index,
    query: &str,
    phrase: bool,
    top_k: u32,
) -> Result<Vec<ToolSearchHit>> {
    let expression = crate::reader::match_expression(query, phrase)?;
    let path = published
        .tool_path
        .as_ref()
        .ok_or_else(|| err("tool_layer_unavailable"))?;
    if published.tool.is_none() {
        return Err(err("tool_layer_unavailable"));
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| err(format!("open tool db: {e}")))?;
    let mut stmt = db
        .prepare(
            "SELECT tf.rowid, tf.event_idx, tf.selector, tf.provider, tf.field, tf.kind,
                    tf.mode, bm25(fts_tool) AS score, tf.file, tf.span_off, tf.span_len,
                    tf.truncated, tf.session_local, tf.parent_idx
             FROM fts_tool JOIN tool_fields tf ON tf.rowid = fts_tool.rowid
             WHERE fts_tool MATCH ?1 AND tf.generation = ?2
             ORDER BY score, tf.rowid LIMIT ?3",
        )
        .map_err(|e| err(format!("tool search prepare: {e}")))?;
    let rows = stmt
        .query_map(
            params![expression, published.generation, top_k as i64],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, f64>(7)?,
                    r.get::<_, u32>(8)?,
                    r.get::<_, i64>(9)? as u64,
                    r.get::<_, u32>(10)?,
                    r.get::<_, i64>(11)? != 0,
                    r.get::<_, u32>(12)?,
                    r.get::<_, u32>(13)?,
                ))
            },
        )
        .map_err(|e| err(format!("tool search: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        let (
            rowid, event, selector, provider_label, field_label, kind, mode, score, file, off, len,
            truncated, session_local, parent_idx,
        ) = row.map_err(|e| err(format!("tool search row: {e}")))?;
        let provider = match provider_label.as_str() {
            "omp" => Provider::Omp,
            "codex" => Provider::Codex,
            other => return Err(err(format!("tool search unknown provider: {other}"))),
        };
        let field = field_from_label(&field_label)
            .ok_or_else(|| err(format!("tool search unknown field: {field_label}")))?;
        if field.mode() != mode {
            return Err(err("tool field mode differs from projection"));
        }
        if kind != "call" && kind != "result" {
            return Err(err("tool field kind differs from projection"));
        }
        if event >= index.event_count {
            return Err(err("tool postings event index outside pinned address"));
        }
        let span = index.event(event)?.span();
        if span.file != file || span.off != off || span.len != len {
            return Err(err("tool postings span differs from pinned address"));
        }
        out.push(ToolSearchHit {
            rowid,
            event,
            selector,
            provider,
            field,
            kind,
            mode,
            truncated,
            score,
            span,
            session_local,
            parent_idx,
        });
    }
    Ok(out)
}
