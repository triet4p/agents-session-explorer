//! Explicit tool-postings search over one pinned publication.
//!
//! This command reads only the validated tool artifact. It never reads raw
//! source bytes, walks a source tree, executes a found command or falls back
//! to prose search. A missing or mismatched layer is `layer_unavailable`,
//! never a zero-hit report. Hits carry coordinates and pinned `open_args`;
//! no query, tool value or source path is ever rendered.

use std::collections::BTreeMap;

use crate::cli_option::{has, opt, positional};
use crate::cli_output::{emit, outln};
use crate::index::{index_path, load_with_publication};
use crate::search::open_args;
use crate::show::{freshness_json, span_label};
use ase_core::{err, Result};
use ase_index::sha256_hex;
use ase_postings::search_tool;
use serde_json::{json, Value};

/// Flag combinations that make the metadata-only text report ambiguous.
fn conflicting_text_flag(args: &[String]) -> Option<&'static str> {
    if !has(args, "--text") {
        return None;
    }
    ["--json", "--explain"]
        .into_iter()
        .find(|flag| has(args, flag))
}

pub(crate) fn search_tool_usage() {
    crate::help::print_entry_header(&["search-tool"]);
    outln!();
    outln!(
        "ase search-tool <QUERY> [--index FILE] [--phrase] [--top-k N] [--text] [--explain] [--json]\n\
         Query only the selected, validated tool postings artifact: no raw scan, no source tree walk,\n\
         no command execution and no silent fallback to prose or another provider/scope.\n\
         Tokenizer: unicode61 remove_diacritics 0. Terms are quoted exact tokens combined with AND;\n\
         --phrase treats the whole query as one exact phrase. Path separators (\\ / : .) split tokens,\n\
         so query a distinctive path component rather than a literal filesystem path.\n\
         metadata mode indexes only tool name and typed status: command, path and free-text error/output\n\
         are not searchable there, and zero hits are not evidence that contents were searched.\n\
         Field limits: name 64, command 4096, path 2048, text 8192 characters; over-long values are\n\
         truncated and the truncation is counted in the index report.\n\
         Every hit prints call/result kind, provider, effective scope/capability, coordinates and\n\
         open_args pinning the generation. Default JSON and --text stay metadata-only: no query,\n\
         value, snippet or source path is printed. A missing or mismatched layer exits 4 as\n\
         layer_unavailable, never as zero hits. Reopen a hit with `ase open` and its open_args."
    );
}

/// Capability of the publication being queried: fields that can match and
/// fields that cannot. No value or source path is included.
fn capability(published: &ase_postings::Publication) -> Value {
    let tool = published.tool.as_ref();
    let mode = tool.map(|t| t.mode.as_str()).unwrap_or("off");
    let (indexed, absent): (Vec<&str>, Vec<&str>) = if mode == "contents" {
        (
            vec!["name", "status", "command", "path", "text"],
            Vec::new(),
        )
    } else {
        (vec!["name", "status"], vec!["command", "path", "text"])
    };
    json!({
        "publication_mode": mode,
        "fields_indexed": indexed,
        "fields_not_indexed": absent,
        "limits": tool.map(|t| t.limits.clone()).unwrap_or_default(),
        "tokenizer": "unicode61 remove_diacritics 0",
        "result_kinds": ["call", "result"]
    })
}

/// Effective recorded scope: counts by provider only. Manifest roots hold
/// absolute paths and are deliberately not printed.
fn scope(published: &ase_postings::Publication) -> Value {
    let mut roots: BTreeMap<String, u32> = BTreeMap::new();
    let mut files: BTreeMap<String, u32> = BTreeMap::new();
    for source in &published.manifest.sources {
        *roots.entry(source.provider.clone()).or_default() += 1;
        *files.entry(source.provider.clone()).or_default() += source.files;
    }
    json!({ "roots_by_provider": roots, "files_by_provider": files })
}

/// Human-readable counterpart of the JSON hit list. It reads only the fields
/// already present in each metadata hit; no query or tool value is rendered.
fn render_text(
    generation: &str,
    index: &str,
    cap: &Value,
    scope: &Value,
    hits: &[Value],
) -> String {
    let mut out = format!(
        "tool search: {} hit(s), generation={}, mode={}, index={}\n",
        hits.len(),
        generation,
        cap["publication_mode"].as_str().unwrap_or(""),
        index
    );
    out.push_str(&format!(
        "scope: roots={} files={}\n",
        json_counts(&scope["roots_by_provider"]),
        json_counts(&scope["files_by_provider"])
    ));
    out.push_str(&format!(
        "capability: indexed={} not_indexed={}\n",
        json_list(&cap["fields_indexed"]),
        json_list(&cap["fields_not_indexed"])
    ));
    for (rank, hit) in hits.iter().enumerate() {
        out.push_str(&format!(
            "{}. kind={} provider={} field={} field_mode={} event={} file_ordinal={} span={} selector={} freshness={}\n",
            rank + 1,
            hit["kind"].as_str().unwrap_or(""),
            hit["provider"].as_str().unwrap_or(""),
            hit["field"].as_str().unwrap_or(""),
            hit["field_mode"].as_str().unwrap_or(""),
            hit["event"].as_u64().unwrap_or_default(),
            hit["file_ordinal"].as_u64().unwrap_or_default(),
            hit["span"].as_str().unwrap_or(""),
            hit["selector"].as_str().unwrap_or(""),
            hit["freshness"].as_str().unwrap_or("")
        ));
        let flags = hit["open_args"]["flags"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|v| v.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        out.push_str(&format!("   open_args: {flags}\n"));
    }
    out.push_str(
        "note: the leading number is display order only; reopen by event, selector, generation and index\n",
    );
    out.push_str(
        "note: no query, tool value, path or snippet is printed; --content on a verified open is the only reveal\n",
    );
    out.push_str("note: hits are unverified index coordinates; only open re-derives an allowlisted field from raw and enables navigation\n");
    out
}

fn json_list(value: &Value) -> String {
    value
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default()
}

fn json_counts(value: &Value) -> String {
    value
        .as_object()
        .map(|entries| {
            let mut parts: Vec<String> = entries
                .iter()
                .map(|(k, v)| format!("{k}={}", v.as_u64().unwrap_or_default()))
                .collect();
            parts.sort();
            parts.join(",")
        })
        .unwrap_or_default()
}

/// Text-mode status for an address that cannot supply a validated tool layer.
fn unavailable_text(reason: &str) -> [String; 4] {
    [
        "tool search: layer_unavailable".to_string(),
        "no search result was produced; this is not a zero-hit report".to_string(),
        format!("reason={reason}; reindex the same explicit roots with --tool-layer metadata or contents"),
        "note: the address and prose layers remain usable".to_string(),
    ]
}

fn unavailable_value(command: &str, reason: &str) -> Value {
    json!({
        "command": command,
        "status": "layer_unavailable",
        "reason": reason,
        "address_usable": true,
        "hits": [],
        "explain": [
            "The tool layer is absent, mismatched from the pinned generation, or not published.",
            "No prose, raw source or other provider was searched as a fallback.",
            "show / resolve / verify and prose search remain available against the binary address."
        ]
    })
}

pub fn run(args: &[String]) -> Result<()> {
    if crate::help::has_help(args) {
        search_tool_usage();
        return Ok(());
    }
    if let Some(flag) = conflicting_text_flag(args) {
        return Err(err(format!(
            "--text cannot be combined with {flag}; see `ase search-tool --help`"
        )));
    }
    let query = positional(args).ok_or_else(|| err("search-tool needs a query"))?;
    let (idx, _store, published, reason) = load_with_publication(args)?;
    let Some(published) = published else {
        let why = reason.unwrap_or_else(|| "unknown".to_string());
        if has(args, "--text") {
            for line in unavailable_text(&why) {
                outln!("{line}");
            }
        } else {
            emit(&unavailable_value("search-tool", &why), args);
        }
        std::process::exit(4);
    };
    if published.tool.is_none() || published.tool_path.is_none() {
        let why = "tool_layer_not_published".to_string();
        if has(args, "--text") {
            for line in unavailable_text(&why) {
                outln!("{line}");
            }
        } else {
            emit(&unavailable_value("search-tool", &why), args);
        }
        std::process::exit(4);
    }
    let top_k: u32 = opt(args, "--top-k")
        .and_then(|s| s.parse().ok())
        .unwrap_or(10)
        .clamp(1, 1000);
    let phrase = has(args, "--phrase");
    let index = index_path(args).to_string_lossy().into_owned();
    let cap = capability(&published);
    let scope = scope(&published);
    let hits = search_tool(&published, &idx, &query, phrase, top_k)?;
    let mut rendered: Vec<Value> = Vec::with_capacity(hits.len());
    let mut freshness_by_file = BTreeMap::new();
    for h in &hits {
        let fresh = freshness_by_file
            .entry(h.span.file)
            .or_insert_with(|| freshness_json(&idx, h.span.file));
        let file = idx.file(h.span.file)?;
        rendered.push(json!({
            "event": h.event,
            "file_ordinal": idx.event(h.event)?.ordinal(),
            "verification": "unverified_index_coordinate",
            "selector": h.selector,
            "span": span_label(h.span),
            "kind": h.kind,
            "provider": h.provider.label(),
            "field": h.field.label(),
            "field_mode": h.field.mode(),
            "publication_mode": h.mode,
            "truncated": h.truncated,
            "score": h.score,
            "session_local": h.session_local,
            "parent_idx": h.parent_idx,
            "encoding": file.encoding().label(),
            "coordinate": file.encoding().coordinate(),
            "freshness": fresh["status"],
            "open_args": open_args(h.event, &h.selector, &published.generation, &index)
        }));
    }
    if has(args, "--text") {
        outln!("{}", render_text(&published.generation, &index, &cap, &scope, &rendered));
        return Ok(());
    }
    let mut explain = vec![
        format!("pinned generation {}", published.generation),
        "FTS5 contentless tool index; only allowlisted field values were tokenizer input".to_string(),
        "ranking: FTS5 bm25 ascending, tie-break by posting rowid; top-k fixed".to_string(),
        "tokenizer: unicode61 remove_diacritics 0; path separators split tokens; query terms are quoted exact tokens".to_string(),
        "metadata mode indexes name/status only; command/path/free-text error are not searchable; zero hits do not prove contents were searched".to_string(),
        "field limits: name 64, command 4096, path 2048, text 8192 characters; over-long values are truncated and counted".to_string(),
        "no query, tool value or source path is stored in the report; reopen with --content only after verification".to_string(),
        format!("query digest {}", &sha256_hex(query.as_bytes())[..12]),
        "a hit is an index coordinate only; open re-derives the pinned tool field from raw before any navigation is offered".to_string(),
    ];
    if phrase {
        explain.push("query treated as one exact phrase".to_string());
    } else {
        explain.push("query terms combined with AND after unicode61 tokenization".to_string());
    }
    let v = json!({
        "command": "search-tool",
        "status": "ok",
        "generation": published.generation,
        "tool_layer": cap,
        "scope": scope,
        "top_k": top_k,
        "count": rendered.len(),
        "hits": rendered,
        "explain": if has(args, "--explain") { explain } else { Vec::<String>::new() }
    });
    emit(&v, args);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{conflicting_text_flag, json_counts, json_list, render_text, unavailable_text};
    use serde_json::json;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn test_text_conflicts_are_reported_before_index_access() {
        for flag in ["--json", "--explain"] {
            assert_eq!(
                conflicting_text_flag(&args(&["QUERY", "--text", flag])),
                Some(flag)
            );
        }
        assert_eq!(
            conflicting_text_flag(&args(&[
                "QUERY", "--text", "--phrase", "--top-k", "3", "--index",
                "dir with space/ase.index"
            ])),
            None
        );
    }

    #[test]
    fn test_text_render_shows_kind_provider_capability_and_open_args_without_values() {
        let hits = vec![json!({
            "kind": "call",
            "provider": "omp",
            "field": "command",
            "field_mode": "contents",
            "event": 7,
            "file_ordinal": 4,
            "span": "span:0:12:34",
            "selector": "tool-v1|omp|message.content[0]|toolCall|command",
            "freshness": "fresh",
            "open_args": {
                "flags": ["--event", "7", "--selector", "tool-v1|omp|message.content[0]|toolCall|command",
                          "--generation", "gen-1", "--index", "dir with space/ase.index"]
            },
            "query": "QUERY_CANARY",
            "value": "SYNTHETIC_CMD_ALPHA",
            "path": "journal-canary.jsonl"
        })];
        let cap = json!({
            "publication_mode": "contents",
            "fields_indexed": ["name", "status", "command", "path", "text"],
            "fields_not_indexed": []
        });
        let scope = json!({
            "roots_by_provider": {"omp": 2, "codex": 2},
            "files_by_provider": {"omp": 2, "codex": 2}
        });
        let text = render_text("gen-1", "dir with space/ase.index", &cap, &scope, &hits);
        assert!(text.contains("kind=call"));
        assert!(text.contains("file_ordinal=4"));
        assert!(text.contains("provider=omp"));
        assert!(text.contains("field=command"));
        assert!(text.contains("open_args: --event 7"));
        assert!(text.contains("--generation gen-1"));
        assert!(text.contains("scope: roots=codex=2,omp=2"));
        assert!(text.contains("not_indexed="));
        assert!(!text.contains("QUERY_CANARY"));
        assert!(!text.contains("SYNTHETIC_CMD_ALPHA"));
        assert!(!text.contains("journal-canary.jsonl"));
        assert_eq!(json_list(&cap["fields_not_indexed"]), "");
        assert_eq!(json_counts(&scope["files_by_provider"]), "codex=2,omp=2");
    }

    #[test]
    fn test_unavailable_text_never_claims_zero_hits() {
        let lines = unavailable_text("tool_layer_not_published");
        assert_eq!(lines[0], "tool search: layer_unavailable");
        assert!(lines[1].contains("not a zero-hit report"));
        assert!(lines[2].contains("reindex"));
        assert!(lines.iter().all(|line| !line.contains("0 hit")));
    }
}
