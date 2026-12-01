//! Address span and session views over the binary index.
//!
//! Span parsing, freshness checks and event rendering are shared with the
//! metadata audits; `show` renders one session or span target.

use crate::cli_option::{has, opt, positional, values};
use crate::cli_output::outln;
use crate::index::{check_generation_pin, load};
use crate::index_scope::guard_indexed_source;

use ase_core::{err, EventIdx, RawStore, Result, Role, SpanRef, NONE};
use ase_ingest::util::fnv64;
use ase_index::{FsRawStore, Index};
use serde_json::{json, Value};


fn opt_idx(v: u32) -> Option<u32> {
    if v == NONE { None } else { Some(v) }
}

pub(crate) fn span_label(s: SpanRef) -> String {
    format!("span:{}:{}:{}", s.file, s.off, s.len)
}

pub(crate) fn parse_span(s: &str) -> Option<SpanRef> {
    let body = s.strip_prefix("span:").unwrap_or(s);
    let parts: Vec<&str> = body.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    Some(SpanRef {
        file: parts[0].parse().ok()?,
        off: parts[1].parse().ok()?,
        len: parts[2].parse().ok()?,
    })
}

fn parse_range(s: Option<String>) -> Option<(u32, u32)> {
    let s = s?;
    let mut p = s.split(':');
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?))
}

/// One session id must resolve to exactly one indexed record before a command
/// opens it. Duplicate header ids stay ambiguity, never an arbitrary pick.
pub(crate) fn unique_session(idx: &Index, id: &str) -> Result<u32> {
    let matches = idx.sessions_with_id(id);
    match matches.len() {
        0 => Err(err(format!("session not indexed: {id}"))),
        1 => Ok(matches[0]),
        count => Err(err(format!(
            "session id is ambiguous: {count} indexed sessions share {id}; select one by an explicit span or file address"
        ))),
    }
}

pub(crate) fn freshness_json(idx: &Index, file: u32) -> Value {
    let f = match idx.file(file) {
        Ok(f) => f,
        Err(_) => return json!({"status": "unknown"}),
    };
    let indexed_size = f.size() as i64;
    let (indexed_mtime, indexed_ns) = f.mtime();
    let meta = std::fs::metadata(f.path());
    let (status, current_size, current_mtime) = match meta {
        Ok(m) => {
            let cs = m.len() as i64;
            let cm = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let fresh = cs == indexed_size && cm == indexed_mtime;
            (if fresh { "fresh" } else { "stale" }, cs, cm)
        }
        Err(_) => ("unavailable", -1, -1),
    };
    json!({
        "status": status,
        "indexed_size": indexed_size,
        "current_size": current_size,
        "indexed_mtime_secs": indexed_mtime,
        "indexed_mtime_ns": indexed_ns,
        "current_mtime_secs": current_mtime
    })
}

fn set_content(v: &mut Value, bytes: &[u8], max_chars: Option<usize>) {
    let text = String::from_utf8_lossy(bytes);
    if let Some(max_chars) = max_chars {
        let mut chars = text.chars();
        let mut shown = String::new();
        let mut shown_count = 0;
        for ch in chars.by_ref().take(max_chars) {
            shown.push(ch);
            shown_count += 1;
        }
        v["content"] = json!(shown);
        if chars.next().is_some() {
            let scalar_count = shown_count + 1 + chars.count();
            v["content_truncation"] = json!({
                "truncated": true,
                "original_chars": scalar_count,
                "shown_chars": shown_count,
                "unit": "unicode_scalar_values"
            });
        }
    } else {
        v["content"] = json!(text.to_string());
    }
}


fn event_json(
    idx: &Index,
    store: &FsRawStore,
    ev_idx: EventIdx,
    explain: bool,
    content: bool,
    max_content_chars: Option<usize>,
) -> Result<Value> {
    let e = idx.event(ev_idx)?;
    let span = e.span();
    let f = idx.file(span.file)?;
    let mut v = json!({
        "event": ev_idx,
        "span": span_label(span),
        "file": span.file,
        "path": f.path(),
        "provider": f.provider().label(),
        "encoding": f.encoding().label(),
        "coordinate": f.encoding().coordinate(),
        "off": span.off,
        "len": span.len,
        "ordinal": e.ordinal(),
        "kind": e.kind().label(),
        "role": e.role().label(),
        "source_type": e.source_type(),
        "tag": e.tag(),
        "ts_ms": e.ts_ms(),
        "valid_json": e.valid_json(),
        "hash": format!("{:016x}", e.hash()),
        "parent": opt_idx(e.parent()),
        "link": opt_idx(e.link()),
        "session": opt_idx(e.session()),
        "freshness": freshness_json(idx, span.file)
    });
    if explain || content {
        guard_indexed_source(f.path())
            .map_err(|_| err("show: indexed source is unavailable or is a link/reparse point"))?;

        let bytes = store.span(span)?;
        let hash_ok = fnv64(&bytes) == e.hash();
        v["hash_verified"] = json!(hash_ok);
        if content && !hash_ok {
            return Err(err("show: indexed source bytes do not match the indexed event"));
        }
        if explain {
            v["explain"] = json!([
                format!("binary search over file {} event range [{}, {}) using source offset {}",
                    span.file, f.event_start(), f.event_end(), span.off),
                format!("span bytes addressed in {}", f.encoding().coordinate()),
                format!("re-read {} bytes from raw source; FNV-1a checksum match={}", bytes.len(), hash_ok),
                "relations are verbatim source metadata; no inference or model call"
            ]);
        }
        if content {
            set_content(&mut v, &bytes, max_content_chars);
        }
    }
    Ok(v)
}

pub fn run(args: &[String]) -> Result<()> {
    let target = positional(args).ok_or_else(|| err("show needs a target"))?;
    let explain = has(args, "--explain");
    let content = has(args, "--content");
    let limits = values(args, "--max-content-chars")?;
    if args
        .iter()
        .any(|arg| arg.starts_with("--max-content-chars="))
    {
        return Err(err("--max-content-chars expects a separate value"));
    }
    if limits.len() > 1 {
        return Err(err("--max-content-chars may be specified only once"));
    }
    let max_content_chars = limits
        .first()
        .map(|value| {
            value
                .parse::<usize>()
                .map_err(|_| err("--max-content-chars needs a non-negative integer"))
        })
        .transpose()?;
    if max_content_chars.is_some() && !content {
        return Err(err("--max-content-chars requires --content"));
    }
    check_generation_pin(args, "show")?;
    let (idx, store) = load(args)?;
    let role_filter = opt(args, "--role").and_then(|s| Role::from_label(&s));
    let ordinal = parse_range(opt(args, "--ordinal"));
    let limit: usize = opt(args, "--limit").and_then(|s| s.parse().ok()).unwrap_or(50);

    let mut found: Vec<EventIdx> = Vec::new();
    if let Some(id) = target.strip_prefix("session:") {
        let sidx = unique_session(&idx, id)?;
        for e in idx.session_events(sidx)? {
            let ev = idx.event(e)?;
            if let Some(r) = role_filter {
                if ev.role() != r {
                    continue;
                }
            }
            if let Some((a, b)) = ordinal {
                let o = ev.ordinal();
                if o < a || o > b {
                    continue;
                }
            }
            found.push(e);
        }
    } else if let Some(span) = parse_span(&target) {
        if let Some(e) = idx.event_at(span)? {
            if let Some((a, b)) = ordinal {
                let o = idx.event(e)?.ordinal();
                if o >= a && o <= b {
                    found.push(e);
                }
            } else {
                found.push(e);
            }
        }
    } else if let Some(file_id) = target.strip_prefix("file:") {
        let file_id: u32 = file_id
            .parse()
            .map_err(|_| err("file target must be file:N"))?;
        let f = idx.file(file_id)?;
        for e in f.event_start()..f.event_end() {
            let ev = idx.event(e)?;
            if let Some(r) = role_filter {
                if ev.role() != r {
                    continue;
                }
            }
            if let Some((a, b)) = ordinal {
                let o = ev.ordinal();
                if o < a || o > b {
                    continue;
                }
            }
            found.push(e);
        }
    } else {
        return Err(err("target must be span:F:OFF:LEN, session:ID or file:N"));
    }
    let truncated = found.len() > limit;
    found.truncate(limit);

    let mut events = Vec::new();
    for e in &found {
        events.push(event_json(&idx, &store, *e, explain, content, max_content_chars)?);
    }
    let v = json!({
        "command": "show",
        "target": target,
        "count": found.len(),
        "truncated": truncated,
        "events": events
    });
    if has(args, "--json") {
        outln!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        let empty_arr: Vec<Value> = Vec::new();
        for e in &events {
            let f = e["span"].as_str().unwrap_or("");
            outln!(
                "{} file={} {}/{} kind={} role={} tag={} ordinal={} freshness={}",
                f,
                e["file"],
                e["provider"].as_str().unwrap_or(""),
                e["encoding"].as_str().unwrap_or(""),
                e["kind"].as_str().unwrap_or(""),
                e["role"].as_str().unwrap_or(""),
                e["tag"].as_str().unwrap_or(""),
                e["ordinal"],
                e["freshness"]["status"].as_str().unwrap_or("")
            );
            if explain {
                for step in e["explain"].as_array().unwrap_or(&empty_arr) {
                    outln!("    - {}", step.as_str().unwrap_or(""));
                }
            }
            if content {
                if let Some(truncation) = e.get("content_truncation") {
                    outln!(
                        "    content (truncated: {} of {} Unicode scalar values): {}",
                        truncation["shown_chars"],
                        truncation["original_chars"],
                        e["content"].as_str().unwrap_or("")
                    );
                } else {
                    outln!("    content: {}", e["content"].as_str().unwrap_or(""));
                }
            }
        }
        outln!("show: {} event(s), truncated={}", found.len(), truncated);
    }
    Ok(())
}
