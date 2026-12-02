//! Verified-open → parent → advisory claim navigation.
//!
//! This view composes existing seams only: the pinned reopen verification,
//! the versioned delegation rule and the OMP stock claim reopen path. It
//! never scans source trees, reads sidecars, calls `--all`, changes a resolver
//! input or writes membership. Claims stay advisory and keep their own states.

use crate::adapter::chain_view;
use crate::chain_root::root_verification;
use crate::cli_option::{has, opt, positional};
use crate::cli_output::emit;
use crate::delegation_view::{delegation_inputs, session_relations};
use crate::index::{check_generation_pin, index_path, require_publication};
use crate::index_scope::guard_indexed_source;

use crate::open::hash_bytes;
use std::sync::Arc;
use crate::session_nav::session_args;
use crate::show::{span_label, unique_session};
use ase_adapter_omp_stock::{reopen, ClaimsFile, SELECTOR_VERSION};
use ase_core::{err, Provider, RawStore, Result, SpanRef, NONE};
use ase_ingest::util::fnv64;
use ase_ingest::{field_digest, MODE_CONTENTS, MODE_METADATA};
use ase_index::{FsRawStore, Index};
use ase_postings::{block_by_selector, is_tool_selector, record_by_selector, Publication};
use serde_json::{json, Value};
use std::fs;

const CHAIN_USAGE: &str = "ase chain from-open --event N --selector S --generation G [--index FILE]\n\
     [--claims FILE] [--claim ID] [--filename-candidates] [--json]\n\
     ase chain session <session:ID> [--index FILE] [--generation G]\n\
     [--claims FILE] [--claim ID] [--filename-candidates] [--json]\n\
     (from-open re-verifies one pinned block but not session headers or the graph;\n\
     session reopens its header and reports root_verification separately from link status)\n\
     (verified_root needs an OMP header with the exact indexed id and no\n\
     parentSession field; null, empty or malformed values are not roots)\n\
     (a parent flag array is emitted only for one linked, header-verified target;\n\
     every emitted command keeps the logical --index and pins --generation)\n\
     (--filename-candidates lists exact indexed OMP basename candidates only; it never\n\
     links a parent or emits a locator from a basename)\n\
     (--claims FILE is explicit and must come from the same generation; no source\n\
     tree, sidecar, repo path or plan is scanned, and claims never become an\n\
     assignment, dispatch, motif cohort or work-delta membership)";

pub(crate) fn chain_usage() {
    crate::help::print_entry_header(&["chain"]);
    crate::cli_output::outln!();
    crate::help::print_children(&["chain"]);
    crate::cli_output::outln!();
    crate::cli_output::outln!("{CHAIN_USAGE}");
}

pub(crate) fn chain_from_open_usage() {
    crate::help::print_entry_header(&["chain", "from-open"]);
    crate::cli_output::outln!();
    crate::cli_output::outln!("{CHAIN_USAGE}");
}

pub(crate) fn chain_session_usage() {
    crate::help::print_entry_header(&["chain", "session"]);
    crate::cli_output::outln!();
    crate::cli_output::outln!("{CHAIN_USAGE}");
}

struct BlockCheck {
    span_ok: bool,
    block_ok: bool,
    span: SpanRef,
}

/// Re-derive the reopened block from raw bytes on the pinned publication.
/// A chain never trusts the `open` caller's own status field.
fn verify_block(
    idx: &Index,
    store: &FsRawStore,
    published: &Publication,
    event: u32,
    selector: &str,
) -> Result<BlockCheck> {
    if event >= idx.event_count {
        return Err(err("chain event outside the pinned address"));
    }
    let ev = idx.event(event)?;
    let span = ev.span();
    let file = idx.file(span.file)?;
    guard_indexed_source(file.path())
        .map_err(|_| err("chain: indexed source is unavailable or is a link/reparse point"))?;
    let raw = store.span(span)?;
    let span_ok = fnv64(&raw) == ev.hash();
    let block_ok = if is_tool_selector(selector) {
        let mode = published
            .tool
            .as_ref()
            .map(|tool| tool.mode.as_str())
            .unwrap_or("off");
        if mode == "off" {
            return Err(err("tool layer is not published in this generation"));
        }
        match record_by_selector(published, event, selector)? {
            Some(record) => {
                if span != record.span {
                    false
                } else {
                    let extracted = ase_ingest::extract_tool_field(
                        record.provider,
                        &raw,
                        selector,
                        record.field,
                    );
                    extracted
                        .map(|field| {
                            field.kind == record.kind
                                && field.truncated == record.truncated
                                && field_digest(&field) == record.digest
                        })
                        .unwrap_or(false)
                        && (record.field.mode() == MODE_METADATA || mode == MODE_CONTENTS)
                }
            }
            None => false,
        }
    } else {
        match block_by_selector(published, event, selector)? {
            Some(record) => {
                if span != record.span {
                    false
                } else {
                    ase_ingest::extract_block(idx.file(span.file)?.provider(), &raw, selector)
                        .map(|block| hash_bytes(&record.block_hash) == Some(block.block_hash))
                        .unwrap_or(false)
                }
            }
            None => false,
        }
    };
    Ok(BlockCheck {
        span_ok,
        block_ok,
        span,
    })
}

fn refusal(reason: &str, detail: &str) -> Value {
    json!({
        "command": "chain",
        "status": "refused",
        "reason": reason,
        "detail": detail,
        "note": "no parent flags, claim replay or next-open command is emitted"
    })
}

fn layer_unavailable() -> Value {
    json!({
        "command": "chain",
        "status": "layer_unavailable",
        "reason": "tool_layer_not_published",
        "note": "reindex the same explicit roots with --tool-layer metadata or contents; no raw was read"
    })
}


/// Parent status from the same delegation view `resolve session:` uses. A
/// route is emitted only for a linked, unique, header-verified target whose
/// session locator is itself ready on this pinned publication.
fn parent_view(
    idx: &Index,
    store: &FsRawStore,
    published: &Publication,
    session_idx: u32,
    index_label: &str,
    include_filename_diagnostics: bool,
) -> Result<Value> {
    let view = delegation_inputs(idx, Some(published))?;
    let relations = session_relations(
        idx,
        store,
        &view,
        session_idx,
        index_label,
        Some(published.generation.as_str()),
        include_filename_diagnostics,
    )?;
    let relation = relations
        .iter()
        .find(|r| {
            matches!(
                r["kind"].as_str().unwrap_or(""),
                "parent_session"
                    | "unresolved_parent"
                    | "ambiguous_parent"
                    | "self_parent"
                    | "unsupported_parent"
            )
        })
        .cloned()
        .unwrap_or_else(|| {
            json!({
                "kind": "unresolved_parent",
                "reason": "no_parent_declaration",
                "link_status": "unlinked_absent",
                "evidence": [],
                "candidates": []
            })
        });
    let kind = relation["kind"].as_str().unwrap_or("unresolved_parent");
    let linked = kind == "parent_session";
    let mut parent = json!({
        "status": relation["link_status"].clone(),
        "kind": kind,
        "reason": relation["reason"].clone(),
        "declaration": relation["declaration"].clone(),
        "basis": relation["basis"].clone(),
        "cross_project": relation["cross_project"].clone(),
        "rule": relation["rule"].clone(),
        "evidence": relation["evidence"].clone(),
        "candidates": relation["candidates"].clone(),
        "ready": false

    });
    if let Some(filename_diagnostic) = relation.get("filename_diagnostic") {
        parent["filename_diagnostic"] = filename_diagnostic.clone();
    }
    parent["root_verification"] = root_verification(idx, store, session_idx)?;
    if !linked {
        parent["route_reason"] = json!(
            "the declaration has no unique indexed target on this snapshot; no parent flags are emitted"
        );
        return Ok(parent);
    }
    let evidence_ok = relation["evidence"]
        .as_array()
        .map(|items| {
            !items.is_empty()
                && items
                    .iter()
                    .all(|item| item["span_verified"].as_bool().unwrap_or(false))
        })
        .unwrap_or(false);
    let candidates = relation["candidates"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let target = if candidates.len() == 1 {
        candidates[0].clone()
    } else {
        relation["target_session"].clone()
    };
    let unique = if candidates.len() == 1 {
        true
    } else {
        relation["target_session"].is_object()
    };
    let target_verified = target["span_verified"].as_bool().unwrap_or(false);
    let target_idx = target["session_idx"].as_u64().unwrap_or(u32::MAX as u64) as u32;
    if !evidence_ok || !unique || !target.is_object() || !target_verified || target_idx == u32::MAX {
        parent["route_reason"] = json!(
            "the parent declaration or target header did not reopen on this snapshot; no parent flags are emitted"
        );
        return Ok(parent);
    }
    let Ok(session) = idx.session(target_idx) else {
        parent["route_reason"] = json!("the parent session is not in the pinned address");
        return Ok(parent);
    };
    let header = session.header();
    if header == NONE {
        parent["route_reason"] = json!("the parent session has no header to verify");
        return Ok(parent);
    }
    let locator = session_args(idx, store, published, header, true, index_label)?;
    if locator["status"].as_str() != Some("ready") {
        parent["locator"] = locator;
        parent["route_reason"] = json!("the parent session locator is not ready on this snapshot");
        return Ok(parent);
    }
    let id = locator["id"].as_str().unwrap_or("");
    let target = format!("session:{id}");
    let flags = vec![
        "session".to_string(),
        target.clone(),
        "--index".to_string(),
        index_label.to_string(),
        "--generation".to_string(),
        published.generation.clone(),
        "--json".to_string(),
    ];
    parent["ready"] = json!(true);
    parent["target"] = json!(&target);
    parent["flags"] = json!(flags);
    parent["chain_target"] = json!(&target);
    parent["locator"] = locator;
    parent["next_open"] = json!({
        "index": index_label,
        "generation": &published.generation,
        "note": "the same pin applies when the parent hit is reopened; a stale pin exits 4 before raw is read"
    });
    Ok(parent)
}

fn evidence_value(claim: &ase_adapter_omp_stock::Claim) -> Value {
    claim
        .evidence
        .iter()
        .map(|ev| {
            json!({
                "provider": ev.provider,
                "generation_id": ev.generation_id,
                "coordinate": ev.coordinate,
                "file_id": ev.file_id,
                "path": ev.path,
                "event": ev.event,
                "selector": ev.selector,
                "selector_version": ev.selector_version,
                "span": {
                    "file": ev.span.file,
                    "off": ev.span.off,
                    "len": ev.span.len
                },
                "span_checksum": ev.span_checksum,
                "line_digest": ev.line_digest,
                "block_digest": ev.block_digest,
                "manifest_digest": ev.manifest_digest,
                "locator": {
                    "generation": ev.generation_id,
                    "event": ev.event,
                    "selector": ev.selector
                }
            })
        })
        .collect()
}

/// Explicit, same-generation claim comparison. The sidecar-disabled view keeps
/// sidecar-only evidence unverified; no claim state is promoted here.
fn claims_view(
    idx: &Arc<Index>,
    published: &Publication,
    provider: Provider,
    subjects: &[String],
    claims_path: &str,
    claim_id: Option<&str>,
    index_label: &str,
) -> Result<(Value, bool)> {
    if provider != Provider::Omp {
        return Ok((
            json!({
                "status": "unsupported",
                "reason": "stock_omp_task_claims_are_omp_only",
                "not_found": false,
                "note": "Codex can use prose and tool navigation; stock OMP task claims do not apply to this session"
            }),
            false,
        ));
    }
    let bytes =
        fs::read(claims_path).map_err(|e| err(format!("read claims {claims_path}: {e}")))?;
    let claims: ClaimsFile = serde_json::from_slice(&bytes)
        .map_err(|e| err(format!("parse claims {claims_path}: {e}")))?;
    if claims.adapter != "omp-stock" {
        return Ok((
            json!({
                "status": "unsupported",
                "reason": "claims_adapter_not_omp_stock",
                "not_found": false
            }),
            false,
        ));
    }
    if claims.generation != published.generation {
        return Ok((
            json!({
                "status": "generation_mismatch",
                "claims_generation": claims.generation,
                "active_generation": published.generation,
                "note": "claims file belongs to another generation; no evidence was read"
            }),
            true,
        ));
    }
    let scoped: Vec<ase_adapter_omp_stock::Claim> = claims
        .claims
        .iter()
        .filter(|claim| {
            claim
                .subject
                .session_id
                .as_deref()
                .map(|id| subjects.iter().any(|subject| subject == id))
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    if scoped.is_empty() {
        return Ok((
            json!({
                "status": "not_found",
                "scope": subjects,
                "note": "no claim names this session or its verified parent in the pinned claims file"
            }),
            false,
        ));
    }
    let selected: Vec<ase_adapter_omp_stock::Claim> = match claim_id {
        Some(id) => {
            let found: Vec<_> = scoped
                .into_iter()
                .filter(|claim| claim.claim_id == id)
                .collect();
            if found.is_empty() {
                return Ok((
                    json!({
                        "status": "out_of_scope",
                        "claim_id": id,
                        "note": "that claim does not name this session or its verified parent"
                    }),
                    false,
                ));
            }
            found
        }
        None => scoped,
    };
    let claim_ids: Vec<String> = selected.iter().map(|claim| claim.claim_id.clone()).collect();
    let filtered = ClaimsFile {
        adapter: claims.adapter.clone(),
        generation: claims.generation.clone(),
        evidence_selector_version: claims.evidence_selector_version.clone(),
        claims: selected.clone(),
    };
    let view = chain_view(idx.clone(), FsRawStore::new(idx.clone()), published);
    let report = reopen(&view, &filtered, None)?;
    let checks: std::collections::HashMap<&str, &ase_adapter_omp_stock::ReopenedClaim> = report
        .claims
        .iter()
        .map(|reopened| (reopened.claim_id.as_str(), reopened))
        .collect();
    let mut rows = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    for claim in &selected {
        let replay = checks.get(claim.claim_id.as_str()).copied();
        let evidence = evidence_value(claim);
        let sidecar_prefix = format!("{SELECTOR_VERSION}|sidecar.");
        let sidecar_only = claim
            .evidence
            .iter()
            .all(|ev| ev.selector.starts_with(&sidecar_prefix));
        let has_sidecar = claim
            .evidence
            .iter()
            .any(|ev| ev.selector.starts_with(&sidecar_prefix));
        let replay_status = if sidecar_only {
            "unverified"
        } else {
            let journal_stale = replay
                .map(|r| {
                    r.evidence.iter().any(|check| {
                        !check.selector.starts_with(&sidecar_prefix)
                            && check.status != "verified"
                    })
                })
                .unwrap_or(true);
            if journal_stale {
                "stale"
            } else if has_sidecar {
                "unverified"
            } else {
                "verified"
            }
        };
        let checks = replay
            .map(|r| {
                r.evidence
                    .iter()
                    .map(|check| {
                        let sidecar = check.selector.starts_with(&sidecar_prefix);
                        json!({
                            "index": check.index,
                            "path": check.path,
                            "selector": check.selector,
                            "status": if sidecar { "unavailable" } else { check.status.as_str() },
                            "errors": check.errors,
                            "sidecar": sidecar,
                            "note": if sidecar {
                                "chain never loads a sidecar; replay it only with an explicit adapter reopen"
                            } else {
                                ""
                            }
                        })
                    })
                    .collect::<Vec<Value>>()
            })
            .unwrap_or_default();
        *counts.entry(replay_status.to_string()).or_insert(0usize) += 1;
        rows.push(json!({
            "claim_id": claim.claim_id,
            "layer": claim.layer,
            "state": claim.state,
            "replay": replay_status,
            "predicate": claim.predicate,
            "value": claim.value,
            "basis": claim.basis,
            "rule": claim.rule,
            "rule_version": claim.rule_version,
            "confidence": Value::Null,
            "confidence_note": "the adapter emits a state, not a numeric confidence; no confidence is inferred",
            "subject": {
                "session_id": claim.subject.session_id,
                "file_id": claim.subject.file_id,
                "event": claim.subject.event,
                "call_id": claim.subject.call_id,
                "child_file_id": claim.subject.child_file_id,
                "segment": claim.subject.segment
            },
            "reasons": claim.reasons,
            "refutes": claim.refutes,
            "evidence": evidence,
            "checks": checks,
            "sidecar_evidence": has_sidecar,
            "locator": {
                "index": index_label,
                "generation": &published.generation,
                "selector_version": &claims.evidence_selector_version
            }
        }));
    }
    Ok((
        json!({
            "status": if report.status == "generation_mismatch" { "generation_mismatch" } else { "ready" },
            "adapter": claims.adapter,
            "generation": published.generation,
            "selector_version": claims.evidence_selector_version,
            "scope": subjects,
            "claim_ids": claim_ids,
            "counts": counts,
            "claims": rows,
            "notes": [
                "candidate, conflict, multi_task, missing and stale states are kept verbatim; a reopenable or ambiguous claim is never promoted",
                "confirmed of one rule is not an assigned task, a dispatch join or motif membership",
                "sidecar evidence is not loaded by this view; replay it only through the explicit adapter reopen command"
            ]
        }),
        false,
    ))
}

pub fn run(args: &[String]) -> Result<()> {
    if crate::help::has_help(args) {
        chain_usage();
        return Ok(());
    }
    let mode = args
        .first()
        .map(String::as_str)
        .ok_or_else(|| err("chain needs from-open or session"))?;
    let rest = &args[1..];
    check_generation_pin(rest, "chain")?;
    let (idx, store, published) = require_publication(rest)?;
    let index_label = index_path(rest).to_string_lossy().into_owned();
    let include_filename_diagnostics = has(rest, "--filename-candidates");
    let mut verified_open = Value::Null;
    let session_idx;

    if mode == "from-open" {
        let event: u32 = opt(rest, "--event")
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| err("chain from-open needs --event N"))?;
        let selector =
            opt(rest, "--selector").ok_or_else(|| err("chain from-open needs --selector S"))?;
        if is_tool_selector(&selector)
            && published
                .tool
                .as_ref()
                .map(|tool| tool.mode.as_str())
                .unwrap_or("off")
                == "off"
        {
            emit(&layer_unavailable(), args);
            std::process::exit(4);
        }
        let check = verify_block(&idx, &store, &published, event, &selector)?;
        if !check.span_ok || !check.block_ok {
            emit(
                &refusal(
                    "evidence_unverified",
                    "the event and selector did not re-derive from the pinned raw bytes; reindex or restore the source before navigating",
                ),
                args,
            );
            return Ok(());
        }
        let ev = idx.event(event)?;
        if ev.session() == NONE {
            emit(
                &refusal(
                    "session_not_recorded",
                    "the verified event has no indexed session record",
                ),
                args,
            );
            return Ok(());
        }
        session_idx = ev.session();
        verified_open = json!({
            "event": event,
            "selector": selector,
            "span": span_label(check.span),
            "raw_span_hash_match": check.span_ok,
            "block_digest_match": check.block_ok,
            "status": "verified_against_index_snapshot"
        });
    } else if mode == "session" {
        let target =
            positional(rest).ok_or_else(|| err("chain session needs a session:ID target"))?;
        let id = target
            .strip_prefix("session:")
            .ok_or_else(|| err("chain session target must be session:ID"))?;
        session_idx = unique_session(&idx, id)?;
    } else {
        return Err(err("chain needs from-open or session"));
    }

    let session = idx.session(session_idx)?;
    let file = idx.file(session.file())?;
    let provider = file.provider();
    let child_id = session.id().to_string();
    let parent = parent_view(
        &idx,
        &store,
        &published,
        session_idx,
        &index_label,
        include_filename_diagnostics,
    )?;
    let mut subjects = vec![child_id.clone()];
    if parent["ready"].as_bool().unwrap_or(false) {
        if let Some(id) = parent["locator"]["id"].as_str() {
            subjects.push(id.to_string());
        }
    }
    let claims_path = opt(rest, "--claims");
    let claim_id = opt(rest, "--claim");
    let (claims, mismatch) = match claims_path {
        Some(path) => claims_view(
            &idx,
            &published,
            provider,
            &subjects,
            &path,
            claim_id.as_deref(),
            &index_label,
        )?,
        None => (
            json!({
                "status": "not_requested",
                "reason": "claims_are_opt_in",
                "note": "pass an explicit --claims FILE from the same generation; no source tree, sidecar or --all scan is performed"
            }),
            false,
        ),
    };
    let v = json!({
        "command": "chain",
        "status": if verified_open.is_null() { "locator_only" } else { "ready" },
        "session": {
            "id": child_id,
            "session_idx": session_idx,
            "file_ordinal": idx.event(session.header())?.ordinal(),
            "provider": provider.label()
        },
        "verified_open": verified_open,
        "parent": parent,
        "claims": claims,
        "guarantees": [
            "from-open re-verifies one event and selector from pinned raw bytes; no neighbouring event, DAG edge or parent header is verified by that reopen",
            "parent flags exist only for a unique linked target with both declaration and target headers verified in this generation",
            "root verification is separate from link status and proves a root only from an OMP header with the exact indexed id and no parentSession field",

            "claim states are advisory and verbatim; no confidence, assignment, dispatch, work delta, motif or export membership is created",
            "claims evidence is replayed through the pinned index and raw store; sidecar-only evidence stays unavailable and unverified in this view"
        ]
    });
    emit(&v, args);
    if mismatch {
        std::process::exit(4);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::CHAIN_USAGE;

    #[test]
    fn test_usage_keeps_claims_opt_in_and_pin_explicit() {
        assert!(CHAIN_USAGE.contains("from-open --event N --selector S --generation G"));
        assert!(CHAIN_USAGE.contains("--claims FILE"));
        assert!(CHAIN_USAGE.contains("no source\ntree, sidecar, repo path or plan is scanned"));
        assert!(CHAIN_USAGE.contains("never become an\nassignment"));
    }
}
