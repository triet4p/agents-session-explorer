//! Synthetic-fixture checks for explicit tool-postings search: metadata-only
//! output, no raw scan, no command execution, and generation-pinned reopen.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Cli {
    exe: PathBuf,
    cwd: PathBuf,
}

impl Cli {
    fn run(&self, values: &[String]) -> Output {
        Command::new(&self.exe)
            .args(values)
            .current_dir(&self.cwd)
            .output()
            .expect("run ase")
    }
}

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_string()).collect()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("JSON report")
}

fn ok(cli: &Cli, values: &[&str]) -> Value {
    let output = cli.run(&args(values));
    assert!(
        output.status.success(),
        "{}: {}",
        values.join(" "),
        combined(&output)
    );
    json(&output)
}

fn index_args(mode: &str, index: &Path, omp: &Path, codex: &Path) -> Vec<String> {
    vec![
        "index".to_string(),
        "--layer".to_string(),
        "all".to_string(),
        "--tool-layer".to_string(),
        mode.to_string(),
        "--omp-root".to_string(),
        omp.to_string_lossy().into_owned(),
        "--codex-root".to_string(),
        codex.to_string_lossy().into_owned(),
        "--index".to_string(),
        index.to_string_lossy().into_owned(),
        "--json".to_string(),
    ]
}

fn tool_search(cli: &Cli, index: &Path, query: &str, extra: &[&str]) -> Output {
    let mut values = args(&["search-tool", query, "--index", index.to_str().unwrap()]);
    values.extend(extra.iter().map(|s| (*s).to_string()));
    cli.run(&values)
}

fn field_values(report: &Value, field: &str) -> Vec<String> {
    report["hits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["field"].as_str() == Some(field))
        .map(|h| h["selector"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn tool_search_queries_selected_postings_and_pins_reopen() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = workspace.join(".tmp").join("tool-search-acceptance");
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::create_dir_all(&root).unwrap();
    let cli = Cli {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_ase")),
        cwd: root.clone(),
    };

    let fixture = root.join("fixture");
    let generated = cli.run(&args(&["fixture-tool", "--out", fixture.to_str().unwrap()]));
    assert!(generated.status.success(), "{}", combined(&generated));
    let omp = fixture.join("omp");
    let codex = fixture.join("codex");

    // Index path deliberately carries spaces and punctuation for argv replay.
    let indexes = root.join("index dir & token");
    fs::create_dir_all(&indexes).unwrap();
    let off = indexes.join("off.ase.index");
    let metadata = indexes.join("metadata.ase.index");
    let contents = indexes.join("contents.ase.index");
    for (mode, index) in [
        ("off", &off),
        ("metadata", &metadata),
        ("contents", &contents),
    ] {
        let output = cli.run(&index_args(mode, index, &omp, &codex));
        assert!(output.status.success(), "{}", combined(&output));
    }
    let off_report = json(&cli.run(&index_args("off", &off, &omp, &codex)));
    let off_gen = off_report["publication"]["generation"].as_str().unwrap();
    let metadata_report = json(&cli.run(&index_args("metadata", &metadata, &omp, &codex)));
    let metadata_gen = metadata_report["publication"]["generation"]
        .as_str()
        .unwrap();
    let contents_report = json(&cli.run(&index_args("contents", &contents, &omp, &codex)));
    let contents_gen = contents_report["publication"]["generation"]
        .as_str()
        .unwrap();

    // An old-format (off) publication keeps prose search and its old open
    // flag array, and prose ranking is unchanged by the tool mode.
    let prose_off = ok(
        &cli,
        &[
            "search",
            "SYNTHETIC PROSE TOKEN",
            "--index",
            off.to_str().unwrap(),
            "--json",
            "--open-args",
        ],
    );
    let prose_contents = ok(
        &cli,
        &[
            "search",
            "SYNTHETIC PROSE TOKEN",
            "--index",
            contents.to_str().unwrap(),
            "--json",
            "--open-args",
        ],
    );
    assert!(prose_off["count"].as_u64().unwrap() > 0);
    let ranking = |report: &Value| -> Vec<(u64, String)> {
        report["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| {
                (
                    h["event"].as_u64().unwrap(),
                    h["selector"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    assert_eq!(ranking(&prose_off), ranking(&prose_contents));
    let prose_flags: Vec<String> = prose_off["hits"][0]["open_args"]["flags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let mut prose_open = vec!["open".to_string()];
    prose_open.extend(prose_flags.clone());
    let prose_reopen = cli.run(&prose_open);
    assert!(prose_reopen.status.success(), "{}", combined(&prose_reopen));
    assert_eq!(
        json(&prose_reopen)["status"],
        "verified_against_index_snapshot"
    );

    // No tool layer is `layer_unavailable`, never zero hits, in both modes.
    for extra in [vec!["--json"], vec!["--text"]] {
        let missing = tool_search(&cli, &off, "SYNTHETIC_CMD_ALPHA", &extra);
        assert_eq!(missing.status.code(), Some(4));
        let rendered = combined(&missing);
        assert!(rendered.contains("layer_unavailable"));
        assert!(!rendered.contains("0 hit"));
        assert!(!rendered.contains("SYNTHETIC_CMD_ALPHA"));
    }

    // Metadata is a partial capability: a content-only token is a valid
    // zero-hit query, explicitly annotated rather than treated as contents.
    let md_miss = json(&tool_search(
        &cli,
        &metadata,
        "SYNTHETIC_CMD_ALPHA",
        &["--json"],
    ));
    assert_eq!(md_miss["status"], "ok");
    assert_eq!(md_miss["count"], 0);
    assert_eq!(md_miss["tool_layer"]["publication_mode"], "metadata");
    assert_eq!(md_miss["tool_layer"]["fields_not_indexed"][0], "command");
    let md_name = json(&tool_search(&cli, &metadata, "Shell.Run", &["--json"]));
    assert!(md_name["count"].as_u64().unwrap() >= 1);
    assert!(field_values(&md_name, "name").len() >= 1);
    let md_status = json(&tool_search(&cli, &metadata, "error", &["--json"]));
    assert!(field_values(&md_status, "status").len() >= 1);

    // Contents: command, path and result text are found; unknown arguments,
    // prose and the query itself are never printed in the default report.
    let command_report = json(&tool_search(
        &cli,
        &contents,
        "SYNTHETIC CMD ALPHA",
        &["--json", "--explain"],
    ));
    assert_eq!(command_report["status"], "ok");
    assert_eq!(command_report["generation"], contents_gen);
    assert!(field_values(&command_report, "command").len() >= 1);
    let command_hit = command_report["hits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["field"] == "command" && h["provider"] == "omp")
        .unwrap();
    assert_eq!(command_hit["kind"], "call");
    assert_eq!(command_hit["field_mode"], "contents");
    assert_eq!(command_hit["publication_mode"], "contents");
    assert_eq!(command_hit["open_args"]["generation"], contents_gen);
    assert_eq!(command_hit["open_args"]["index"], contents.to_string_lossy().as_ref());
    assert!(!command_hit["selector"].as_str().unwrap().is_empty());
    let encoded = command_report.to_string();
    assert!(!encoded.contains("SYNTHETIC CMD ALPHA"));
    assert!(!encoded.contains("SYNTHETIC_CMD_ALPHA"));
    assert!(!encoded.contains("CANARY_SECRET_VALUE"));
    assert!(!encoded.contains("alpha.txt"));
    assert!(!encoded.contains("SYNTHETIC PROSE TOKEN"));
    assert!(command_report["explain"]
        .as_array()
        .unwrap()
        .iter()
        .any(|line| line.as_str().unwrap().contains("path separators")));

    let path_report = json(&tool_search(&cli, &contents, "alpha.txt", &["--json"]));
    assert!(field_values(&path_report, "path").len() >= 1);
    let error_report = json(&tool_search(
        &cli,
        &contents,
        "SYNTHETIC ERROR ALPHA",
        &["--json"],
    ));
    let result_hit = error_report["hits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["field"] == "text" && h["kind"] == "result")
        .unwrap();
    assert_eq!(result_hit["provider"], "omp");
    let prose_control = json(&tool_search(
        &cli,
        &contents,
        "SYNTHETIC PROSE TOKEN",
        &["--json"],
    ));
    assert_eq!(prose_control["count"], 0);

    // Text mode is metadata-only too, and carries the pinned open flags.
    let text_output = tool_search(&cli, &contents, "SYNTHETIC CMD ALPHA", &["--text"]);
    assert!(text_output.status.success(), "{}", combined(&text_output));
    let rendered = text(&text_output);
    assert!(rendered.contains("kind=call"));
    assert!(rendered.contains("provider=omp"));
    assert!(rendered.contains("field=command"));
    assert!(rendered.contains(&format!("--generation {contents_gen}")));
    assert!(rendered.contains("capability: indexed="));
    assert!(!rendered.contains("SYNTHETIC CMD ALPHA"));
    assert!(!rendered.contains("SYNTHETIC_CMD_ALPHA"));
    assert!(!rendered.contains("CANARY_SECRET_VALUE"));
    assert!(!rendered.contains("alpha.txt"));

    // Replay open_args: verified reopen, value only with explicit --content.
    let mut open_flags: Vec<String> = command_hit["open_args"]["flags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let mut reopen = vec!["open".to_string()];
    reopen.extend(open_flags.clone());
    let verified = cli.run(&reopen);
    assert!(verified.status.success(), "{}", combined(&verified));
    let verified_report = json(&verified);
    assert_eq!(
        verified_report["status"],
        "verified_against_index_snapshot"
    );
    assert!(verified_report["tool_content"].is_null());
    assert!(!text(&verified).contains("SYNTHETIC_CMD_ALPHA"));
    let mut with_content = reopen.clone();
    with_content.push("--content".to_string());
    let revealed = json(&cli.run(&with_content));
    assert_eq!(revealed["tool_content"]["value"], "SYNTHETIC_CMD_ALPHA");

    // Search does not need raw: hide every fixture source, then query again.
    let mut hidden: Vec<(PathBuf, PathBuf)> = Vec::new();
    for dir in [&omp, &codex] {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let moved = path.with_extension(format!(
                    "{}.hidden",
                    path.extension().unwrap().to_string_lossy()
                ));
                fs::rename(&path, &moved).unwrap();
                hidden.push((moved, path));
            }
        }
    }
    let no_raw = tool_search(&cli, &contents, "SYNTHETIC CMD ALPHA", &["--json"]);
    assert!(no_raw.status.success(), "{}", combined(&no_raw));
    let no_raw_report = json(&no_raw);
    assert!(field_values(&no_raw_report, "command").len() >= 1);
    assert!(no_raw_report["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|hit| hit["freshness"] == "unavailable"));
    let raw_open = cli.run(&reopen);
    assert!(!raw_open.status.success());
    for (moved, original) in hidden {
        fs::rename(moved, original).unwrap();
    }

    // Explicit reindex in a different mode makes the old open flags stale and
    // does not reuse the old generation's postings or locator.
    let republished = cli.run(&index_args("metadata", &contents, &omp, &codex));
    assert!(republished.status.success(), "{}", combined(&republished));
    let new_gen = json(&republished)["publication"]["generation"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(new_gen, contents_gen);
    let stale = cli.run(&reopen);
    assert_eq!(stale.status.code(), Some(4));
    let stale_report = json(&stale);
    assert_eq!(stale_report["status"], "generation_mismatch");
    assert_eq!(stale_report["requested_generation"], contents_gen);
    assert_eq!(stale_report["active_generation"], new_gen);
    let after_reindex = json(&tool_search(
        &cli,
        &contents,
        "SYNTHETIC CMD ALPHA",
        &["--json"],
    ));
    assert_eq!(after_reindex["generation"], new_gen);
    assert_eq!(after_reindex["count"], 0);
    assert_eq!(after_reindex["tool_layer"]["fields_not_indexed"][0], "command");

    // A failed publication leaves the active pointer and tool layer unchanged.
    let mut failed = index_args("contents", &contents, &omp, &codex);
    failed.push("--fail-before-publish".to_string());
    let injected = cli.run(&failed);
    assert_eq!(injected.status.code(), Some(2));
    let after_fault = json(&tool_search(&cli, &contents, "error", &["--json"]));
    assert_eq!(after_fault["generation"], new_gen);
    assert_eq!(after_fault["tool_layer"]["publication_mode"], "metadata");

    // Address-only index also reports unavailability instead of zero hits.
    let address = indexes.join("address.ase.index");
    let address_build = cli.run(&args(&[
        "index",
        "--layer",
        "address",
        "--omp-root",
        omp.to_str().unwrap(),
        "--index",
        address.to_str().unwrap(),
    ]));
    assert!(address_build.status.success(), "{}", combined(&address_build));
    let no_postings = tool_search(&cli, &address, "Shell.Run", &["--json"]);
    assert_eq!(no_postings.status.code(), Some(4));
    assert!(combined(&no_postings).contains("layer_unavailable"));

    // Help names the tokenizer, exact/phrase semantics, path delimiters,
    // metadata limits and truncation policy.
    let help = cli.run(&args(&["search-tool", "--help"]));
    assert!(help.status.success());
    let help_text = text(&help);
    for needle in [
        "unicode61",
        "exact phrase",
        "Path separators",
        "metadata mode",
        "8192",
        "truncated",
        "no silent fallback",
    ] {
        assert!(help_text.contains(needle), "help missing {needle}");
    }
    assert!(off_gen.starts_with("gen-") || !off_gen.is_empty());
    assert!(!metadata_gen.is_empty());
    // Keep the helper variable in use: it must be a distinct generation.
    assert_ne!(metadata_gen, contents_gen);
    open_flags.clear();
}
