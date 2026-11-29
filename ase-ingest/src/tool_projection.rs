//! Allowlisted tool fields for the optional tool postings layer.
//!
//! Only explicitly named fields of known OMP/Codex tool events are projected.
//! Argument values outside `command`/`path`, tool output prose, identifiers
//! and inferred call links never become candidates. The same extractor is
//! used when writing the layer and when reopening a field from raw bytes.

use ase_core::{err, Provider, Result, TOOL_LAYER_VERSION};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const MODE_OFF: &str = "off";
pub const MODE_METADATA: &str = "metadata";
pub const MODE_CONTENTS: &str = "contents";
pub const NAME_LIMIT: usize = 64;
pub const COMMAND_LIMIT: usize = 4096;
pub const PATH_LIMIT: usize = 2048;
pub const TEXT_LIMIT: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolField {
    Name,
    Status,
    Command,
    Path,
    Text,
}

impl ToolField {
    pub fn label(self) -> &'static str {
        match self {
            ToolField::Name => "name",
            ToolField::Status => "status",
            ToolField::Command => "command",
            ToolField::Path => "path",
            ToolField::Text => "text",
        }
    }

    /// Metadata is always stored; contents fields need the explicit contents opt-in.
    pub fn mode(self) -> &'static str {
        match self {
            ToolField::Name | ToolField::Status => MODE_METADATA,
            ToolField::Command | ToolField::Path | ToolField::Text => MODE_CONTENTS,
        }
    }

    pub fn limit(self) -> usize {
        match self {
            ToolField::Name => NAME_LIMIT,
            ToolField::Status => 16,
            ToolField::Command => COMMAND_LIMIT,
            ToolField::Path => PATH_LIMIT,
            ToolField::Text => TEXT_LIMIT,
        }
    }
}

pub fn parse_mode(raw: &str) -> Result<&'static str> {
    match raw {
        MODE_OFF => Ok(MODE_OFF),
        MODE_METADATA => Ok(MODE_METADATA),
        MODE_CONTENTS => Ok(MODE_CONTENTS),
        _ => Err(err("--tool-layer must be off, metadata or contents")),
    }
}

pub fn limits() -> BTreeMap<String, u64> {
    [
        ("name_chars", NAME_LIMIT),
        ("command_chars", COMMAND_LIMIT),
        ("path_chars", PATH_LIMIT),
        ("text_chars", TEXT_LIMIT),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v as u64))
    .collect()
}

/// Public field/policy table. Neither values nor source paths appear here.
#[derive(Clone, Copy, Debug)]
pub struct SupportedField {
    pub provider: &'static str,
    pub event: &'static str,
    pub selector_shape: &'static str,
    pub field: &'static str,
    pub value_type: &'static str,
    pub mode: &'static str,
    pub limit: usize,
}

pub fn supported_fields() -> Vec<SupportedField> {
    vec![
        SupportedField { provider: "omp", event: "message/toolCall", selector_shape: "message.content[i]", field: "name", value_type: "string", mode: MODE_METADATA, limit: NAME_LIMIT },
        SupportedField { provider: "omp", event: "message/toolCall", selector_shape: "message.content[i]/args.command|arguments.command", field: "command", value_type: "string", mode: MODE_CONTENTS, limit: COMMAND_LIMIT },
        SupportedField { provider: "omp", event: "message/toolCall", selector_shape: "message.content[i]/args.path|arguments.path", field: "path", value_type: "string", mode: MODE_CONTENTS, limit: PATH_LIMIT },
        SupportedField { provider: "omp", event: "message/toolResult", selector_shape: "message.toolName", field: "name", value_type: "string", mode: MODE_METADATA, limit: NAME_LIMIT },
        SupportedField { provider: "omp", event: "message/toolResult", selector_shape: "message.isError", field: "status", value_type: "boolean", mode: MODE_METADATA, limit: 16 },
        SupportedField { provider: "omp", event: "message/toolResult", selector_shape: "message.content[i].text", field: "text", value_type: "string", mode: MODE_CONTENTS, limit: TEXT_LIMIT },
        SupportedField { provider: "codex", event: "response_item/function_call|custom_tool_call", selector_shape: "payload.name", field: "name", value_type: "string", mode: MODE_METADATA, limit: NAME_LIMIT },
        SupportedField { provider: "codex", event: "response_item/function_call|custom_tool_call", selector_shape: "payload.arguments[command]|parameters.command", field: "command", value_type: "string", mode: MODE_CONTENTS, limit: COMMAND_LIMIT },
        SupportedField { provider: "codex", event: "response_item/function_call|custom_tool_call", selector_shape: "payload.arguments[path]|parameters.path", field: "path", value_type: "string", mode: MODE_CONTENTS, limit: PATH_LIMIT },
        SupportedField { provider: "codex", event: "response_item/function_call_output|custom_tool_call_output", selector_shape: "payload.output", field: "text", value_type: "string", mode: MODE_CONTENTS, limit: TEXT_LIMIT },
    ]
}

#[derive(Clone, Debug)]
pub struct ToolCandidate {
    pub selector: String,
    pub field: ToolField,
    /// `call` or `result`; derived from the event shape, never from an id.
    pub kind: &'static str,
    pub value: String,
    pub truncated: bool,
    pub provider: Provider,
}

impl ToolCandidate {
    fn digest(&self) -> String {
        let input = format!(
            "{}|{}|{}|{}",
            self.selector,
            self.field.label(),
            self.value,
            self.truncated
        );
        let bytes = Sha256::digest(input.as_bytes());
        let mut out = String::with_capacity(16);
        for b in &bytes[..8] {
            out.push_str(&format!("{b:02x}"));
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct ToolExtraction {
    pub candidates: Vec<ToolCandidate>,
    /// Counts by rejection reason; never contains the rejected value.
    pub skipped: BTreeMap<String, u64>,
}

impl ToolExtraction {
    fn skip(&mut self, reason: &str) {
        *self.skipped.entry(reason.to_string()).or_insert(0) += 1;
    }
}

fn normalize_name(raw: &str) -> (String, bool) {
    let mut kept = String::new();
    let mut truncated = false;
    for (i, c) in raw.trim().to_lowercase().chars().enumerate() {
        if i == NAME_LIMIT {
            truncated = true;
            break;
        }
        kept.push(if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
            c
        } else {
            '_'
        });
    }
    if kept.is_empty() {
        ("unknown".to_string(), truncated)
    } else {
        (kept, truncated)
    }
}

fn truncate(value: &str, limit: usize) -> (String, bool) {
    let mut out = String::new();
    let mut truncated = false;
    for (i, c) in value.chars().enumerate() {
        if i == limit {
            truncated = true;
            break;
        }
        out.push(c);
    }
    (out, truncated)
}

fn push_string(
    out: &mut ToolExtraction,
    provider: Provider,
    selector: String,
    field: ToolField,
    kind: &'static str,
    value: Option<&Value>,
    normalize: bool,
) {
    let Some(value) = value else {
        out.skip("missing_field");
        return;
    };
    let Some(raw) = value.as_str() else {
        out.skip("wrong_type");
        return;
    };
    let (value, truncated) = if normalize {
        normalize_name(raw)
    } else {
        truncate(raw, field.limit())
    };
    if truncated {
        *out.skipped.entry("truncated".to_string()).or_insert(0) += 1;
    }
    let candidate = ToolCandidate {
        selector,
        field,
        kind,
        value,
        truncated,
        provider,
    };

    out.candidates.push(candidate);
}

fn push_status(out: &mut ToolExtraction, provider: Provider, selector: String, value: Option<&Value>) {
    let Some(value) = value else {
        out.skip("missing_field");
        return;
    };
    let Some(flag) = value.as_bool() else {
        out.skip("wrong_type");
        return;
    };
    let candidate = ToolCandidate {
        selector,
        field: ToolField::Status,
        kind: "result",
        value: if flag { "error" } else { "ok" }.to_string(),
        truncated: false,
        provider,
    };

    out.candidates.push(candidate);
}

/// Digest helper shared by the writer and the publication manifest.
pub fn field_digest(candidate: &ToolCandidate) -> String {
    candidate.digest()
}

fn args_object<'a>(map: &'a Map<String, Value>, parsed: &'a Option<Value>) -> Option<&'a Map<String, Value>> {
    map.get("args")
        .and_then(Value::as_object)
        .or_else(|| map.get("arguments").and_then(Value::as_object))
        .or_else(|| parsed.as_ref().and_then(Value::as_object))
}

fn extract_omp(v: &Value, out: &mut ToolExtraction) {
    if v.get("type").and_then(Value::as_str) != Some("message") {
        return;
    }
    let Some(message) = v.get("message").and_then(Value::as_object) else {
        return;
    };
    let role = message.get("role").and_then(Value::as_str).unwrap_or("");
    let content = message.get("content").and_then(Value::as_array);
    if role == "assistant" {
        let Some(blocks) = content else { return };
        for (i, block) in blocks.iter().enumerate() {
            if block.get("type").and_then(Value::as_str) != Some("toolCall") {
                continue;
            }
            let base = format!("{TOOL_LAYER_VERSION}|omp|message.content[{i}]|toolCall");
            push_string(
                out,
                Provider::Omp,
                format!("{base}|name"),
                ToolField::Name,
                "call",
                block.get("name"),
                true,
            );
            let parsed: Option<Value> = block
                .get("arguments")
                .and_then(Value::as_str)
                .and_then(|s| serde_json::from_str(s).ok());
            let Some(block_map) = block.as_object() else { continue };
            let args = args_object(block_map, &parsed);
            for (field, key) in [(ToolField::Command, "command"), (ToolField::Path, "path")] {
                let value = args.and_then(|a| a.get(key));
                if args.is_none() {
                    out.skip("missing_field");
                } else {
                    push_string(
                        out,
                        Provider::Omp,
                        format!("{base}|args.{key}"),
                        field,
                        "call",
                        value,
                        false,
                    );
                }
            }
        }
    } else if role == "toolResult" {
        let base = format!("{TOOL_LAYER_VERSION}|omp|message.toolResult");
        push_string(
            out,
            Provider::Omp,
            format!("{base}|toolName"),
            ToolField::Name,
            "result",
            message.get("toolName"),
            true,
        );
        push_status(
            out,
            Provider::Omp,
            format!("{base}|isError"),
            message.get("isError"),
        );
        let Some(blocks) = content else { return };
        for (i, block) in blocks.iter().enumerate() {
            if block.get("type").and_then(Value::as_str) != Some("text") {
                continue;
            }
            push_string(
                out,
                Provider::Omp,
                format!("{TOOL_LAYER_VERSION}|omp|message.content[{i}]|toolResult|text"),
                ToolField::Text,
                "result",
                block.get("text"),
                false,
            );
        }
    }
}

fn extract_codex(v: &Value, out: &mut ToolExtraction) {
    if v.get("type").and_then(Value::as_str) != Some("response_item") {
        return;
    }
    let Some(payload) = v.get("payload").and_then(Value::as_object) else {
        return;
    };
    let Some(kind) = payload.get("type").and_then(Value::as_str) else {
        return;
    };
    match kind {
        "function_call" | "custom_tool_call" => {
            let base = format!("{TOOL_LAYER_VERSION}|codex|payload|{kind}");
            push_string(
                out,
                Provider::Codex,
                format!("{base}|name"),
                ToolField::Name,
                "call",
                payload.get("name"),
                true,
            );
            let parsed: Option<Value> = payload
                .get("arguments")
                .and_then(Value::as_str)
                .and_then(|s| serde_json::from_str(s).ok());
            let arg_object = payload
                .get("arguments")
                .and_then(Value::as_object)
                .or_else(|| parsed.as_ref().and_then(Value::as_object));
            let (args, source) = match arg_object {
                Some(found) => (Some(found), "arguments"),
                None => (payload.get("parameters").and_then(Value::as_object), "parameters"),
            };
            for (field, key) in [(ToolField::Command, "command"), (ToolField::Path, "path")] {
                let value = args.and_then(|a| a.get(key));
                if args.is_none() {
                    out.skip("missing_field");
                } else {
                    push_string(
                        out,
                        Provider::Codex,
                        format!("{base}|{source}.{key}"),
                        field,
                        "call",
                        value,
                        false,
                    );
                }
            }
        }
        "function_call_output" | "custom_tool_call_output" => {
            push_string(
                out,
                Provider::Codex,
                format!("{TOOL_LAYER_VERSION}|codex|payload|{kind}|output"),
                ToolField::Text,
                "result",
                payload.get("output"),
                false,
            );
        }
        other if other.ends_with("_call") || other.ends_with("_output") => {
            out.skip("unsupported_event");
        }
        _ => {}
    }
}

/// Enumerate allowlisted fields from one raw line. Values are never logged.
pub fn tool_candidates(provider: Provider, line: &[u8]) -> ToolExtraction {
    let mut out = ToolExtraction::default();
    let Ok(value) = serde_json::from_slice::<Value>(line) else {
        out.skip("malformed_json");
        return out;
    };
    match provider {
        Provider::Omp => extract_omp(&value, &mut out),
        Provider::Codex => extract_codex(&value, &mut out),
    }
    out
}

/// Re-derive exactly one field from raw bytes for an evidence reopen.
pub fn extract_tool_field(
    provider: Provider,
    line: &[u8],
    selector: &str,
    field: ToolField,
) -> Result<ToolCandidate> {
    tool_candidates(provider, line)
        .candidates
        .into_iter()
        .find(|c| c.selector == selector && c.field == field)
        .ok_or_else(|| err("tool selector and field do not address an allowlisted raw field"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OMP: &str = r#"{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","name":"Shell.Run","args":{"command":"SYNTHETIC_CMD","path":"C:/SYNTHETIC/file.txt","secret":"CANARY"}},{"type":"toolCall","name":"Files.Read","arguments":{"path":42}}]}}"#;
    const CODEX: &str = r#"{"type":"response_item","payload":{"type":"function_call","name":"Shell.Run","arguments":"{\"command\":\"SYNTHETIC_CMD\",\"path\":\"C:/SYNTHETIC/file.txt\"}"}}"#;

    const CODEX_PARAMETERS: &str = r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"Files.Read","parameters":{"path":"/SYNTHETIC/custom.txt"}}}"#;
    #[test]
    fn extraction_ignores_non_allowlisted_values_and_counts_wrong_types() {
        let out = tool_candidates(Provider::Omp, OMP.as_bytes());
        let selectors: Vec<&str> = out.candidates.iter().map(|c| c.selector.as_str()).collect();
        assert!(selectors.contains(&"tool-v1|omp|message.content[0]|toolCall|args.command"));
        assert_eq!(out.candidates.len(), 4, "two calls: name/path/command only");
        assert_eq!(out.skipped.get("wrong_type"), Some(&1));
        assert!(out.candidates.iter().all(|c| c.value != "CANARY"));
        let codex = tool_candidates(Provider::Codex, CODEX.as_bytes());
        assert_eq!(codex.candidates.len(), 3);
        assert!(codex.candidates.iter().any(|c| c.field == ToolField::Command));
    }

    #[test]
    fn codex_parameters_are_indexed_with_an_honest_selector() {
        let out = tool_candidates(Provider::Codex, CODEX_PARAMETERS.as_bytes());
        assert!(out.candidates.iter().any(|c| {
            c.selector == "tool-v1|codex|payload|custom_tool_call|parameters.path"
                && c.value == "/SYNTHETIC/custom.txt"
        }));
        assert!(out
            .candidates
            .iter()
            .all(|c| !c.selector.contains("arguments.path")));
    }

    #[test]
    fn reopen_uses_the_same_digest_as_index_time() {
        let out = tool_candidates(Provider::Omp, OMP.as_bytes());
        let candidate = &out.candidates[0];
        let reopened = extract_tool_field(
            Provider::Omp,
            OMP.as_bytes(),
            &candidate.selector,
            candidate.field,
        )
        .unwrap();
        assert_eq!(field_digest(&reopened), field_digest(candidate));
    }

    #[test]
    fn over_limit_names_report_truncation_at_the_character_cap() {
        let at_limit = format!("ZQNAMEAT{}é", "a".repeat(NAME_LIMIT - 9));
        assert_eq!(at_limit.chars().count(), NAME_LIMIT);
        let over_limit = format!("{at_limit}-ZQNAMETAIL");
        let omp_call = |name: &str| {
            format!(
                r#"{{"type":"message","message":{{"role":"assistant","content":[{{"type":"toolCall","name":"{name}","args":{{"command":"SYNTHETIC_CMD"}}}}]}}}}"#
            )
        };

        let at = tool_candidates(Provider::Omp, omp_call(&at_limit).as_bytes());
        let at_name = at.candidates.iter().find(|c| c.field == ToolField::Name).unwrap();
        assert_eq!(at_name.value.chars().count(), NAME_LIMIT);
        assert!(!at_name.truncated);
        assert_eq!(at.skipped.get("truncated"), None);

        let raw = omp_call(&over_limit);
        let over = tool_candidates(Provider::Omp, raw.as_bytes());
        let name = over.candidates.iter().find(|c| c.field == ToolField::Name).unwrap();
        assert!(name.truncated);
        assert_eq!(name.value.chars().count(), NAME_LIMIT);
        assert_eq!(name.value, at_limit.to_lowercase());
        assert_eq!(over.skipped.get("truncated"), Some(&1));

        let reopened = extract_tool_field(
            Provider::Omp,
            raw.as_bytes(),
            &name.selector,
            ToolField::Name,
        )
        .unwrap();
        assert!(reopened.truncated);
        assert_eq!(field_digest(&reopened), field_digest(name));
    }
}
