//! Pinned parent-root verification for chain navigation.
//!
//! Delegation owns the link-match result; this module proves only whether the
//! indexed session header supports a verified root conclusion.

use crate::index_scope::guard_indexed_source;
use crate::session_nav::declared_session_id_value;
use crate::show::span_label;
use ase_core::{Provider, RawStore, Result, NONE};
use ase_index::{FsRawStore, Index};
use ase_ingest::util::fnv64;
use serde_json::{json, Value};

fn parent_field_state(provider: Provider, header: &Value) -> &'static str {
    if provider != Provider::Omp {
        return "unsupported";
    }
    let Some(fields) = header.as_object() else {
        return "unavailable";
    };
    match fields.get("parentSession") {
        None => "absent",
        Some(Value::Null) => "null",
        Some(Value::String(value)) if value.is_empty() => "empty",
        Some(Value::String(_)) => "string",
        Some(_) => "invalid_type",
    }
}

fn verification_value(
    provider: Provider,
    status: &str,
    reason: &str,
    session_id_source: &str,
    field_state: &str,
    header: Value,
) -> Value {
    let field_name = (provider == Provider::Omp).then_some("parentSession");
    json!({
        "status": status,
        "reason": reason,
        "provider": provider.label(),
        "session_id_source": session_id_source,
        "parent_field": {
            "name": field_name,
            "state": field_state
        },
        "header": header
    })
}

/// Root verification is separate from delegation matching. Only an explicitly
/// identified OMP header with an absent parentSession proves a root.
pub(crate) fn root_verification(
    idx: &Index,
    store: &FsRawStore,
    session_idx: u32,
) -> Result<Value> {
    let session = idx.session(session_idx)?;
    let file = idx.file(session.file())?;
    let provider = file.provider();
    let id_source = if session.path_derived() {
        "file_name"
    } else {
        "header"
    };
    let header_idx = session.header();
    if header_idx == NONE {
        return Ok(verification_value(
            provider,
            "unverified",
            "header_missing",
            id_source,
            "unavailable",
            Value::Null,
        ));
    }
    let event = idx.event(header_idx)?;
    let span = event.span();
    let mut evidence = json!({
        "event": header_idx,
        "span": span_label(span),
        "hash_match": null,
        "id_match": null
    });
    if event.session() != session_idx || span.file != session.file() {
        return Ok(verification_value(
            provider,
            "unverified",
            "header_session_mismatch",
            id_source,
            "unavailable",
            evidence,
        ));
    }
    if guard_indexed_source(file.path()).is_err() {
        return Ok(verification_value(
            provider,
            "unverified",
            "header_source_unavailable",
            id_source,
            "unavailable",
            evidence,
        ));
    }
    let raw = match store.span(span) {
        Ok(raw) => raw,
        Err(_) => {
            return Ok(verification_value(
                provider,
                "unverified",
                "header_unreadable",
                id_source,
                "unavailable",
                evidence,
            ))
        }
    };
    let hash_match = fnv64(&raw) == event.hash();
    evidence["hash_match"] = json!(hash_match);
    if !hash_match {
        return Ok(verification_value(
            provider,
            "unverified",
            "header_stale",
            id_source,
            "unavailable",
            evidence,
        ));
    }
    let header = match serde_json::from_slice::<Value>(&raw) {
        Ok(header) => header,
        Err(_) => {
            return Ok(verification_value(
                provider,
                "unverified",
                "header_malformed",
                id_source,
                "unavailable",
                evidence,
            ))
        }
    };
    let field_state = parent_field_state(provider, &header);
    if !header.is_object() {
        return Ok(verification_value(
            provider,
            "unverified",
            "header_schema_unsupported",
            id_source,
            field_state,
            evidence,
        ));
    }
    let declared_id = declared_session_id_value(provider, &header);
    let id_match = declared_id
        .map(|id| !id.is_empty() && id == session.id())
        .unwrap_or(false);
    evidence["id_match"] = json!(id_match);
    if declared_id.is_none() || declared_id == Some("") {
        return Ok(verification_value(
            provider,
            "unverified",
            "header_id_missing",
            id_source,
            field_state,
            evidence,
        ));
    }
    if session.path_derived() {
        return Ok(verification_value(
            provider,
            "unverified",
            "session_id_path_derived",
            id_source,
            field_state,
            evidence,
        ));
    }
    if !id_match {
        return Ok(verification_value(
            provider,
            "unverified",
            "header_id_mismatch",
            id_source,
            field_state,
            evidence,
        ));
    }
    if provider != Provider::Omp {
        return Ok(verification_value(
            provider,
            "unsupported",
            "provider_parent_schema_unsupported",
            id_source,
            field_state,
            evidence,
        ));
    }
    let (status, reason) = match field_state {
        "absent" => ("verified_root", "parent_field_absent"),
        "string" => ("declared_parent", "parent_field_present"),
        "null" => ("unverified", "parent_field_null"),
        "empty" => ("unverified", "parent_field_empty"),
        "invalid_type" => ("unverified", "parent_field_invalid_type"),
        _ => ("unverified", "parent_field_unsupported"),
    };
    Ok(verification_value(
        provider,
        status,
        reason,
        id_source,
        field_state,
        evidence,
    ))
}
