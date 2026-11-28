//! Ordinal-window navigation from one verified reopen.
//!
//! A successful `open` re-derives exactly one event and one block selector from
//! the pinned raw bytes. The ready-to-run `show` flags emitted here select a
//! small window of 0-based file ordinals around that event, clamped to the
//! contiguous run of events that share its session. They never claim that the
//! neighbouring events, the rest of the file or the parent graph were verified.

use crate::session_nav::{session_args, snapshot};
use ase_core::{err, EventIdx, Result, NONE};
use ase_index::{FsRawStore, Index};
use ase_postings::Publication;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Events on each side of the reopened hit included in the suggested window.
pub(crate) const CONTEXT: u32 = 3;

fn refused(
    reason: &str,
    detail: &str,
    event: EventIdx,
    file: u32,
    file_ordinal: Option<u32>,
) -> Value {
    let mut v = json!({
        "status": "refused",
        "reason": reason,
        "detail": detail,
        "event": event,
        "file": file,
        "note": "no show command is emitted for an unverified hit; span evidence stays addressable on the pinned snapshot"
    });
    if let Some(ordinal) = file_ordinal {
        v["file_ordinal"] = json!(ordinal);
    }
    v
}

/// 0-based file ordinals are the retained-line positions recorded in the
/// address. They are not global event indices, byte offsets, session ranks or
/// the ordinal a provider wrote into its own journal.
///
/// The window stops at the first adjacent event whose recorded session differs
/// from the hit's session, so a file that ever holds more than one session is
/// never replayed across that boundary.
pub(crate) fn window(idx: &Index, event: EventIdx) -> Result<Value> {
    let ev = idx.event(event)?;
    let span = ev.span();
    let file = idx.file(span.file)?;
    let session = ev.session();
    let ordinal = ev.ordinal();
    let mut by_ordinal: BTreeMap<u32, EventIdx> = BTreeMap::new();
    let mut file_lo = u32::MAX;
    let mut file_hi = 0u32;
    for e in file.event_start()..file.event_end() {
        let current = idx.event(e)?;
        let o = current.ordinal();
        by_ordinal.insert(o, e);
        file_lo = file_lo.min(o);
        file_hi = file_hi.max(o);
    }
    if !by_ordinal.contains_key(&ordinal) {
        return Err(err("reopened event is outside the pinned file range"));
    }
    let mut run_lo = ordinal;
    let mut run_hi = ordinal;
    while run_lo > 0 {
        let Some(&prev) = by_ordinal.get(&(run_lo - 1)) else {
            break;
        };
        if idx.event(prev)?.session() != session {
            break;
        }
        run_lo -= 1;
    }
    while run_hi < u32::MAX {
        let Some(&next) = by_ordinal.get(&(run_hi + 1)) else {
            break;
        };
        if idx.event(next)?.session() != session {
            break;
        }
        run_hi += 1;
    }
    let lo = run_lo.max(ordinal.saturating_sub(CONTEXT));
    let hi = run_hi.min(ordinal.saturating_add(CONTEXT));
    if hi < lo {
        return Err(err("no ordinal window inside the pinned session run"));
    }
    Ok(json!({
        "file": span.file,
        "file_ordinal": ordinal,
        "session": if session == NONE { Value::Null } else { json!(session) },
        "file_range": [file_lo, file_hi],
        "session_run": [run_lo, run_hi],
        "ordinal": [lo, hi],
        "count": hi - lo + 1
    }))
}

/// Ready-to-run navigation for one verified `open` result. `verified` is the
/// same decision `open` reports; an unverified block receives no command at
/// all. A session target is offered only when the header id is declared,
/// re-read and unique; otherwise the flags address the same pinned file and
/// still stop at the hit's session boundary.
pub(crate) fn show_args(
    idx: &Index,
    store: &FsRawStore,
    published: &Publication,
    event: EventIdx,
    verified: bool,
    index: &str,
) -> Result<Value> {
    let ev = idx.event(event)?;
    let file = ev.span().file;
    let ordinal = ev.ordinal();
    if !verified {
        return Ok(refused(
            "evidence_unverified",
            "the block did not match the pinned span and digest; reindex or restore the source before navigating",
            event,
            file,
            Some(ordinal),
        ));
    }
    let window = window(idx, event)?;
    let navigation = session_args(idx, store, published, event, verified, index)?;
    let ready = navigation["status"].as_str() == Some("ready");
    let (target, target_kind, shortcut) = if ready {
        let target = navigation["show"]["target"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        (
            target.clone(),
            "session",
            json!({"status": "ready", "target": target}),
        )
    } else {
        let reason = navigation["reason"]
            .as_str()
            .unwrap_or("session_shortcut_unavailable");
        let detail = navigation["detail"]
            .as_str()
            .unwrap_or("the session id is not a verified unique locator");
        (
            format!("file:{file}"),
            "file",
            json!({"status": "refused", "reason": reason, "detail": detail}),
        )
    };
    let ordinal_range = window["ordinal"].clone();
    let lo = ordinal_range[0].as_u64().unwrap_or_default();
    let hi = ordinal_range[1].as_u64().unwrap_or_default();
    let flags = json!([
        &target,
        "--ordinal",
        format!("{lo}:{hi}"),
        "--index",
        index,
        "--generation",
        &published.generation,
        "--limit",
        window["count"].to_string(),
        "--json"
    ]);
    Ok(json!({
        "status": "ready",
        "event": event,
        "selector_scope": "one pinned event and selector",
        "file": file,
        "target": target,
        "target_kind": target_kind,
        "session_shortcut": shortcut,
        "window": window,
        "snapshot": snapshot(published),
        "flags": flags,
        "verification_scope": "only the reopened event and its block selector were re-derived from raw; neighbouring events, the rest of the file and the parent graph are not verified by this open"
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ase_core::{
        DecodedEvent, DecodeStats, Encoding, EventKind, FileDecode, Provider, Role, SessionMeta,
        SourceFile, SpanRef, NONE,
    };
    use ase_index::{write_address, DecodedCorpus};
    use std::path::PathBuf;

    fn synthetic_two_session_index() -> (Index, PathBuf) {
        const N: u32 = 12;
        let mut events = Vec::new();
        for i in 0..N {
            // Session beta occupies one interior run; alpha resumes after it.
            let local = if (6..8).contains(&i) { 1 } else { 0 };
            events.push(DecodedEvent {
                ordinal: i,
                span: SpanRef { file: 0, off: u64::from(i) * 40, len: 30 },
                kind: EventKind::UserInput,
                role: Role::User,
                ts_ms: i as i64,
                source_type: "message".to_string(),
                tag: "user".to_string(),
                source_id: None,
                parent_id: None,
                parent_idx: NONE,
                call_id: None,
                link_idx: NONE,
                ext_id: None,
                session_local: local,
                hash: u64::from(i) + 1,
                valid_json: true,
            });
        }
        let decoded = FileDecode {
            events,
            sessions: vec![
                SessionMeta {
                    id: "nav-alpha".to_string(),
                    file: 0,
                    parent_session: None,
                    path_derived: false,
                    local_index: 0,
                },
                SessionMeta {
                    id: "nav-beta".to_string(),
                    file: 0,
                    parent_session: None,
                    path_derived: false,
                    local_index: 1,
                },
            ],
            stats: DecodeStats::default(),
            projections: Vec::new(),
        };
        let path = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/.tmp/show-nav-unit/address.bin"
        ));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        let corpus = DecodedCorpus {
            files: vec![SourceFile {
                id: 0,
                path: "SYNTHETIC/two-sessions.jsonl".to_string(),
                provider: Provider::Omp,
                encoding: Encoding::Jsonl,
                size: u64::from(N) * 40,
                mtime_secs: 1,
                mtime_nanos: 0,
            }],
            decoded: vec![decoded],
            bases: vec![0],
            total_events: N as usize,
            stats: DecodeStats::default(),
            file_digests: vec!["synthetic".to_string()],
            roots: Vec::new(),
        };
        write_address(&corpus, &path).expect("write synthetic address");
        (Index::open(&path).expect("open synthetic address"), path)
    }

    #[test]
    fn test_window_stops_at_a_second_session_inside_one_file() {
        let (idx, _path) = synthetic_two_session_index();
        // Alpha event at ordinal 5: a naive three-event context would reach 8,
        // which belongs to beta; the run must stop at 5.
        let w = window(&idx, 5).unwrap();
        assert_eq!(w["file_ordinal"], 5);
        assert_eq!(w["session_run"], json!([0, 5]));
        assert_eq!(w["ordinal"], json!([2, 5]));
        let w = window(&idx, 6).unwrap();
        assert_eq!(w["session_run"], json!([6, 7]));
        assert_eq!(w["ordinal"], json!([6, 7]));
        // Alpha resumes after beta; the window cannot reach backwards.
        let w = window(&idx, 8).unwrap();
        assert_eq!(w["session_run"], json!([8, 11]));
        assert_eq!(w["ordinal"], json!([8, 11]));
    }

    #[test]
    fn test_window_clamps_at_file_edges_and_reports_file_ordinal() {
        let (idx, _path) = synthetic_two_session_index();
        let first = window(&idx, 0).unwrap();
        assert_eq!(first["ordinal"], json!([0, 3]));
        assert_eq!(first["count"], 4);
        let last = window(&idx, 11).unwrap();
        assert_eq!(last["ordinal"], json!([8, 11]));
        let mid = window(&idx, 3).unwrap();
        assert_eq!(mid["file_ordinal"], 3);
        assert_eq!(mid["file_range"], json!([0, 11]));
    }
}
