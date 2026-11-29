//! Exact field/block extraction for the opt-in OMP label view.
use crate::adapter_label_schema::{
    occurrence_id, Association, Diagnostic, Evidence, LabelOccurrence, SELECTOR_VERSION,
};
use ase_adapter_omp_stock::{sha256_hex, SpanJson, ViewEvent, ViewFile};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
#[derive(Clone, Debug)]
pub(crate) struct PendingOccurrence {
    pub(crate) event: ViewEvent,
    pub(crate) line_sha256: String,
    pub(crate) index_checksum_matches: bool,
    pub(crate) label: String,
    pub(crate) source_kind: String,
    pub(crate) selector: String,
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
}
#[derive(Clone, Debug)]
struct ResultName {
    label: String,
    shape: &'static str,
    ordinal: usize,
    offset: usize,
    status: Option<String>,
}
pub(crate) fn association_for(
    label: &str,
    source_file: u32,
    filenames: &BTreeMap<String, Vec<u32>>,
    result_context: Option<&str>,
) -> Association {
    let candidate_file_ids: Vec<u32> = filenames
        .get(label)
        .into_iter()
        .flatten()
        .copied()
        .filter(|file_id| *file_id != source_file)
        .collect();
    let status = if candidate_file_ids.len() > 1 {
        "ambiguous"
    } else if candidate_file_ids.len() == 1 {
        "candidate"
    } else {
        "unresolved"
    };
    let reason = if candidate_file_ids.len() > 1 {
        "multiple_exact_filename_candidates"
    } else if result_context.is_some_and(|context| {
        matches!(
            context,
            "error_result" | "failed_result" | "non_task_tool_result" | "orphan_task_result"
        )
    }) {
        "result_context_does_not_support_a_child_link"
    } else if candidate_file_ids.len() == 1 {
        "basename_only_not_session_or_task_identity"
    } else {
        "no_exact_basename_in_selected_scope"
    };
    Association {
        status: status.to_string(),
        linked: false,
        reason: reason.to_string(),
        candidate_file_ids,
    }
}
pub(crate) fn collect_task_calls(
    value: &Value,
    file_id: u32,
    event: &ViewEvent,
    pending: &mut Vec<PendingOccurrence>,
    call_counts: &mut HashMap<String, usize>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if let Some(message) = value.get("message") {
        if message.get("role").and_then(Value::as_str) == Some("assistant") {
            if let Some(content) = message.get("content").and_then(Value::as_array) {
                for (block_index, block) in content.iter().enumerate() {
                    if block.get("type").and_then(Value::as_str) != Some("toolCall")
                        || block.get("name").and_then(Value::as_str) != Some("task")
                    {
                        continue;
                    }
                    let call_id = nonempty_string(block.get("id"));
                    if let Some(call_id) = &call_id {
                        *call_counts.entry(call_id.clone()).or_default() += 1;
                    }
                    collect_task_names(
                        block.get("arguments"),
                        file_id,
                        event,
                        call_id,
                        Some(format!("{SELECTOR_VERSION}|message.content[{block_index}].id")),
                        "assistant_tool_call",
                        Some(block_index),
                        true,
                        pending,
                        diagnostics,
                    );
                }
            }
        }
    }
    if value.get("type").and_then(Value::as_str) == Some("custom")
        && value.get("customType").and_then(Value::as_str) == Some("tool_execution_start")
    {
        if let Some(data) = value.get("data") {
            if data.get("toolName").and_then(Value::as_str) == Some("task") {
                let call_id = nonempty_string(data.get("toolCallId"));
                if let Some(call_id) = &call_id {
                    *call_counts.entry(call_id.clone()).or_default() += 1;
                }
                collect_task_names(
                    data.get("args"),
                    file_id,
                    event,
                    call_id,
                    Some(format!("{SELECTOR_VERSION}|data.toolCallId")),
                    "tool_execution_start",
                    None,
                    false,
                    pending,
                    diagnostics,
                );
            }
        }
    }
}


#[allow(clippy::too_many_arguments)]
fn collect_task_names(
    args: Option<&Value>,
    file_id: u32,
    event: &ViewEvent,
    call_id: Option<String>,
    call_id_selector: Option<String>,
    call_shape: &str,
    content_block: Option<usize>,
    assistant_call: bool,
    pending: &mut Vec<PendingOccurrence>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let tasks = args.and_then(|args| args.get("tasks")).and_then(Value::as_array);
    let Some(tasks) = tasks else {
        diagnostics.push(Diagnostic {
            file_id,
            event: Some(event.event),
            status: "unsupported".to_string(),
            reason: "task_call_tasks_missing_or_not_array".to_string(),
        });
        return;
    };
    for (assignment_ordinal, task) in tasks.iter().enumerate() {
        let Some(label) = task.get("name").and_then(Value::as_str) else {
            diagnostics.push(Diagnostic {
                file_id,
                event: Some(event.event),
                status: "unsupported".to_string(),
                reason: "task_call_name_missing_or_not_string".to_string(),
            });
            continue;
        };
        let selector = if assistant_call {
            format!(
                "{SELECTOR_VERSION}|message.content[{}].arguments#/tasks/{assignment_ordinal}/name",
                content_block.unwrap_or_default()
            )
        } else {
            format!("{SELECTOR_VERSION}|data.args#/tasks/{assignment_ordinal}/name")
        };
        pending.push(PendingOccurrence {
            event: event.clone(),
            line_sha256: String::new(),
            index_checksum_matches: true,
            label: label.to_string(),
            source_kind: "task_call_name".to_string(),
            selector,
            call_id: call_id.clone(),
            call_id_selector: call_id_selector.clone(),
            call_shape: Some(call_shape.to_string()),
            content_block,
            assignment_ordinal: Some(assignment_ordinal),
            occurrence_offset: None,
            result_shape: None,
            result_status: None,
            result_tool_kind: None,
            result_is_error: None,
        });
    }
}

pub(crate) fn collect_task_results(value: &Value, event: &ViewEvent, pending: &mut Vec<PendingOccurrence>) {
    let Some(message) = value.get("message") else {
        return;
    };
    if message.get("role").and_then(Value::as_str) != Some("toolResult") {
        return;
    }
    let call_id = nonempty_string(message.get("toolCallId"));
    let call_id_selector = Some(format!("{SELECTOR_VERSION}|message.toolCallId"));
    let result_tool_kind = match message.get("toolName").and_then(Value::as_str) {
        Some("task") => Some("task".to_string()),
        Some(_) => Some("other".to_string()),
        None => None,
    };
    let result_is_error = message.get("isError").and_then(Value::as_bool);
    let Some(content) = message.get("content").and_then(Value::as_array) else {
        return;
    };
    for (block_index, block) in content.iter().enumerate() {
        let Some(text) = block.get("text").and_then(Value::as_str) else {
            continue;
        };
        for hit in result_names(text) {
            let selector = format!(
                "{SELECTOR_VERSION}|message.content[{block_index}].text#{}[{}]@{}",
                hit.shape, hit.ordinal, hit.offset
            );
            pending.push(PendingOccurrence {
                event: event.clone(),
                line_sha256: String::new(),
                index_checksum_matches: true,
                label: hit.label,
                source_kind: "task_result_name".to_string(),
                selector,
                call_id: call_id.clone(),
                call_id_selector: call_id_selector.clone(),
                call_shape: None,
                content_block: Some(block_index),
                assignment_ordinal: None,
                occurrence_offset: Some(hit.offset),
                result_shape: Some(hit.shape.to_string()),
                result_status: hit.status,
                result_tool_kind: result_tool_kind.clone(),
                result_is_error,
            });
        }
    }
}

fn nonempty_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

pub(crate) fn result_context(item: &PendingOccurrence, call_counts: &HashMap<String, usize>) -> String {
    if item.result_is_error == Some(true) {
        return "error_result".to_string();
    }
    if item.result_status.as_deref() == Some("failed")
        || item.result_shape.as_deref() == Some("failed_preflight")
    {
        return "failed_result".to_string();
    }
    if item.result_tool_kind.as_deref() == Some("other") {
        return "non_task_tool_result".to_string();
    }
    let Some(call_id) = item.call_id.as_deref() else {
        return "missing_result_call_id".to_string();
    };
    match call_counts.get(call_id).copied().unwrap_or_default() {
        0 if item.result_tool_kind.as_deref() == Some("task") => {
            "orphan_task_result".to_string()
        }
        0 => "unmatched_result".to_string(),
        1 => "call_id_matches_one_task_call_in_journal".to_string(),
        _ => "ambiguous_task_call_id_in_journal".to_string(),
    }
}

fn result_names(text: &str) -> Vec<ResultName> {
    let mut output = Vec::new();
    let mut ordinals = HashMap::<&'static str, usize>::new();
    collect_delimited_names(text, "(job `", "`", "spawn_job", &mut ordinals, &mut output);
    collect_delimited_names(
        text,
        "Spawned agent `",
        "`",
        "spawned_agent",
        &mut ordinals,
        &mut output,
    );
    collect_task_result_tags(text, &mut ordinals, &mut output);
    collect_failed_preflight(text, &mut ordinals, &mut output);
    output.sort_by_key(|hit| hit.offset);
    output
}

fn collect_delimited_names(
    text: &str,
    marker: &str,
    delimiter: &str,
    shape: &'static str,
    ordinals: &mut HashMap<&'static str, usize>,
    output: &mut Vec<ResultName>,
) {
    let mut from = 0;
    while let Some(relative) = text[from..].find(marker) {
        let start = from + relative + marker.len();
        let Some(end_relative) = text[start..].find(delimiter) else {
            break;
        };
        let raw = &text[start..start + end_relative];
        let label = raw.trim();
        if valid_result_name(label) {
            let ordinal = ordinals.entry(shape).or_default();
            output.push(ResultName {
                label: label.to_string(),
                shape,
                ordinal: *ordinal,
                offset: start + raw.len() - raw.trim_start().len(),
                status: None,
            });
            *ordinal += 1;
        }
        from = start + end_relative + delimiter.len();
    }
}

fn collect_task_result_tags(
    text: &str,
    ordinals: &mut HashMap<&'static str, usize>,
    output: &mut Vec<ResultName>,
) {
    let shape = "task_result";
    let mut from = 0;
    while let Some(relative) = text[from..].find("<task-result") {
        let tag_start = from + relative;
        let tag_end = text[tag_start..]
            .find('>')
            .map(|end| tag_start + end)
            .unwrap_or(text.len());
        let tag = &text[tag_start..tag_end];
        if let Some(id_at) = tag.find("id=\"") {
            let start = id_at + 4;
            if let Some(end) = tag[start..].find('\"') {
                let raw = &tag[start..start + end];
                let label = raw.trim();
                if valid_result_name(label) {
                    let status = attribute(tag, "status").map(normalize_result_status);
                    let ordinal = ordinals.entry(shape).or_default();
                    output.push(ResultName {
                        label: label.to_string(),
                        shape,
                        ordinal: *ordinal,
                        offset: tag_start + start + raw.len() - raw.trim_start().len(),
                        status,
                    });
                    *ordinal += 1;
                }
            }
        }
        from = tag_end.max(tag_start + 1);
    }
}

fn collect_failed_preflight(
    text: &str,
    ordinals: &mut HashMap<&'static str, usize>,
    output: &mut Vec<ResultName>,
) {
    let shape = "failed_preflight";
    let mut from = 0;
    while let Some(relative) = text[from..].find(" failed") {
        let failed_at = from + relative;
        let prefix = &text[..failed_at];
        let task_at = prefix
            .rfind("Task ")
            .map(|at| at + "Task ".len())
            .or_else(|| prefix.rfind("task ").map(|at| at + "task ".len()));
        if let Some(start) = task_at {
            let raw = &text[start..failed_at];
            let label = raw.trim();
            if !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            {
                let ordinal = ordinals.entry(shape).or_default();
                output.push(ResultName {
                    label: label.to_string(),
                    shape,
                    ordinal: *ordinal,
                    offset: start + raw.len() - raw.trim_start().len(),
                    status: None,
                });
                *ordinal += 1;
            }
        }
        from = failed_at + " failed".len();
    }
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let marker = format!("{name}=\"");
    let start = tag.find(&marker)? + marker.len();
    let end = tag[start..].find('\"')?;
    Some(&tag[start..start + end])
}

fn normalize_result_status(status: &str) -> String {
    match status {
        "completed" | "failed" => status.to_string(),
        _ => "other".to_string(),
    }
}

fn valid_result_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}
pub(crate) fn raw_occurrence(
    file: &ViewFile,
    generation: &str,
    item: &PendingOccurrence,
    result_context: Option<String>,
    association: Association,
) -> LabelOccurrence {
    let event = &item.event;
    let provider = file.provider.label().to_string();
    let evidence = Evidence {
        kind: "raw_event".to_string(),
        provider: provider.clone(),
        generation: generation.to_string(),
        file_id: file.id,
        selector_version: SELECTOR_VERSION.to_string(),
        selector: item.selector.clone(),
        coordinate: Some(file.encoding.coordinate().to_string()),
        event: Some(event.event),
        file_ordinal: Some(event.ordinal),
        span: Some(SpanJson::from(event.span)),
        span_checksum: Some(format!("{:016x}", event.hash)),
        line_sha256: Some(item.line_sha256.clone()),
        block_sha256: Some(sha256_hex(item.label.as_bytes())),
        manifest_sha256: file.manifest_digest.clone(),
    };
    let occurrence_id = occurrence_id(
        generation,
        &provider,
        file.id,
        Some(event.event),
        item.call_id.as_deref(),
        &item.source_kind,
        &item.selector,
    );
    LabelOccurrence {
        occurrence_id,
        label: item.label.clone(),
        source_kind: item.source_kind.clone(),
        basis: "observed".to_string(),
        status: if item.index_checksum_matches {
            "observed".to_string()
        } else {
            "stale".to_string()
        },
        reason: if item.index_checksum_matches {
            None
        } else {
            Some("indexed_span_checksum_mismatch".to_string())
        },
        evidence,
        call_id: item.call_id.clone(),
        call_id_selector: item.call_id_selector.clone(),
        call_shape: item.call_shape.clone(),
        content_block: item.content_block,
        assignment_ordinal: item.assignment_ordinal,
        occurrence_offset: item.occurrence_offset,
        result_shape: item.result_shape.clone(),
        result_status: item.result_status.clone(),
        result_tool_kind: item.result_tool_kind.clone(),
        result_is_error: item.result_is_error,
        result_context,
        association: Some(association),
    }
}
