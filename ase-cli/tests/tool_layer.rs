//! Synthetic-fixture checks for the opt-in tool layer and its reopen contract.

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Cli {
    exe: PathBuf,
    cwd: PathBuf,
}

impl Cli {
    fn run(&self, args: &[String]) -> Output {
        Command::new(&self.exe)
            .args(args)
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

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("JSON report")
}

fn success(cli: &Cli, values: &[&str]) -> Value {
    let output = cli.run(&args(values));
    assert!(
        output.status.success(),
        "{}: {}",
        values.join(" "),
        String::from_utf8_lossy(&output.stderr)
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

fn generation_dir(index: &Path, generation: &str) -> PathBuf {
    index.parent().unwrap().join("generations").join(generation)
}

fn rows(db: &Path, generation: &str) -> Vec<(u32, String, String, String, String)> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT event_idx,selector,field,mode,kind FROM tool_fields WHERE generation=?1",
        )
        .unwrap();
    let found = stmt
        .query_map([generation], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
            ))
        })
        .unwrap();
    found.map(|row| row.unwrap()).collect()
}

fn has_bytes(path: &Path, needle: &str) -> bool {
    let bytes = fs::read(path).unwrap();
    bytes
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

fn open_tool(cli: &Cli, index: &Path, generation: &str, row: &(u32, String, String, String, String), content: bool) -> Output {
    let mut values = vec![
        "open".to_string(),
        "--event".to_string(),
        row.0.to_string(),
        "--selector".to_string(),
        row.1.clone(),
        "--generation".to_string(),
        generation.to_string(),
        "--index".to_string(),
        index.to_string_lossy().into_owned(),
        "--json".to_string(),
    ];
    if content {
        values.push("--content".to_string());
    }
    cli.run(&values)
}

#[test]
fn tool_layer_modes_reopen_and_refuse_stale_or_unverified_material() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = workspace.join(".tmp").join("tool-layer-acceptance");
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::create_dir_all(&root).unwrap();
    let cli = Cli {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_ase")),
        cwd: root.clone(),
    };
    let fixture = root.join("fixture");
    let generated = cli.run(&args(&[
        "fixture-tool",
        "--out",
        fixture.to_str().unwrap(),
    ]));
    assert!(generated.status.success());
    let omp = fixture.join("omp");
    let codex = fixture.join("codex");

    // Opt-in guards happen before any decode.
    let no_roots = cli.run(&args(&[
        "index", "--layer", "all", "--tool-layer", "contents", "--index",
        root.join("no-roots.ase.index").to_str().unwrap(), "--json",
    ]));
    assert_eq!(no_roots.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&no_roots.stderr).contains("explicit source roots"));
    let address_only = cli.run(&args(&[
        "index", "--layer", "address", "--tool-layer", "metadata", "--omp-root",
        omp.to_str().unwrap(), "--index", root.join("address.ase.index").to_str().unwrap(),
    ]));
    assert_eq!(address_only.status.code(), Some(2));
    let address_help = cli.run(&args(&["fixture-address", "--help"]));
    assert!(address_help.status.success());
    assert!(text(&address_help).contains("ase fixture-address --out DIR"));
    let tool_help = cli.run(&args(&["fixture-tool", "--help"]));
    assert!(tool_help.status.success());
    assert!(text(&tool_help).contains("ase fixture-tool --out DIR"));


    let indexes = root.join("index dir with space");
    let off = indexes.join("off.ase.index");
    let metadata = indexes.join("metadata.ase.index");
    let contents = indexes.join("contents.ase.index");
    for (mode, index) in [
        ("off", &off),
        ("metadata", &metadata),
        ("contents", &contents),
    ] {
        let output = cli.run(&index_args(mode, index, &omp, &codex));
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }

    let off_report = json(&cli.run(&index_args("off", &off, &omp, &codex)));
    let off_gen = off_report["publication"]["generation"].as_str().unwrap();
    let off_pointer_path = PathBuf::from(format!("{}.pub.json", off.to_string_lossy()));
    let off_pointer: Value = serde_json::from_slice(&fs::read(off_pointer_path).unwrap()).unwrap();
    assert_eq!(off_report["tool_layer"]["mode"], "off");
    let off_db = generation_dir(&off, off_gen).join("postings.sqlite");
    let tables = {
        let conn = Connection::open_with_flags(&off_db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .unwrap();
        let names: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        names
    };
    assert!(!tables.iter().any(|n| n == "tool_fields" || n == "fts_tool"));
    assert!(!has_bytes(&off_db, "CANARY_SECRET_VALUE"));
    assert_eq!(off_pointer["tool"], Value::Null);

    let metadata_report = json(&cli.run(&index_args("metadata", &metadata, &omp, &codex)));
    let metadata_gen = metadata_report["publication"]["generation"].as_str().unwrap();
    let metadata_tool = generation_dir(&metadata, metadata_gen).join("tool.sqlite");
    let metadata_rows = rows(&metadata_tool, metadata_gen);
    assert!(metadata_rows.iter().any(|r| r.2 == "name"));
    assert!(metadata_rows.iter().any(|r| r.2 == "status"));
    assert!(metadata_rows.iter().all(|r| r.3 == "metadata"));
    assert!(!has_bytes(&metadata_tool, "SYNTHETIC_CMD_ALPHA"));
    assert!(!has_bytes(&metadata_tool, "SYNTHETIC ERROR ALPHA"));

    let report = json(&cli.run(&index_args("contents", &contents, &omp, &codex)));
    let generation = report["publication"]["generation"].as_str().unwrap();
    assert_ne!(generation, metadata_gen);
    let tool_db = generation_dir(&contents, generation).join("tool.sqlite");
    let found = rows(&tool_db, generation);
    assert!(found.iter().any(|r| r.2 == "command" && r.1.contains("args.command")));
    assert!(found.iter().any(|r| r.2 == "path" && r.1.contains("codex|payload")));
    assert!(found.iter().any(|r| r.2 == "status"));
    assert!(found.iter().any(|r| r.3 == "contents"));
    assert!(!has_bytes(&tool_db, "CANARY_SECRET_VALUE"));
    assert!(report["tool_layer"]["truncated"].as_u64().unwrap() > 0);

    let omp_command = found
        .iter()
        .filter(|r| r.1.contains("|omp|") && r.1.ends_with("|args.command"))
        .find(|r| {
            json(&open_tool(&cli, &contents, generation, r, true))["tool_content"]["value"]
                == "SYNTHETIC_CMD_ALPHA"
        })
        .unwrap();
    let verified = open_tool(&cli, &contents, generation, omp_command, false);
    assert!(verified.status.success());
    let verified_report = json(&verified);
    assert_eq!(verified_report["status"], "verified_against_index_snapshot");
    assert!(verified_report["tool_content"].is_null());
    assert!(!text(&verified).contains("SYNTHETIC_CMD_ALPHA"));
    let revealed = json(&open_tool(&cli, &contents, generation, omp_command, true));
    assert_eq!(revealed["tool_content"]["value"], "SYNTHETIC_CMD_ALPHA");

    let status = found.iter().find(|r| r.2 == "status").unwrap();
    let status_report = json(&open_tool(&cli, &contents, generation, status, true));
    assert_eq!(status_report["status"], "verified_against_index_snapshot");
    assert_eq!(status_report["tool_content"]["value"], "error");
    let result_text = found
        .iter()
        .find(|r| r.1.contains("toolResult|text"))
        .unwrap();
    let text_report = json(&open_tool(&cli, &contents, generation, result_text, true));
    assert_eq!(text_report["tool_content"]["value"], "SYNTHETIC ERROR ALPHA");
    let codex_output = found
        .iter()
        .find(|r| r.1.contains("payload|function_call_output|output"))
        .unwrap();
    let codex_report = json(&open_tool(&cli, &contents, generation, codex_output, true));
    assert_eq!(codex_report["tool_content"]["value"], "SYNTHETIC CODEX OUTPUT");
    let codex_parameters = found
        .iter()
        .find(|r| r.1.contains("custom_tool_call|parameters.path"))
        .unwrap();
    let parameters_report = json(&open_tool(&cli, &contents, generation, codex_parameters, true));
    assert_eq!(parameters_report["tool_content"]["value"], "/SYNTHETIC/custom.txt");
    let long_output = found
        .iter()
        .filter(|r| r.1.contains("function_call_output|output"))
        .max_by_key(|r| r.0)
        .unwrap();
    let long_report = json(&open_tool(&cli, &contents, generation, long_output, true));
    assert_eq!(long_report["tool"]["truncated"], true);

    let unavailable = cli.run(&args(&[
        "open", "--event", &omp_command.0.to_string(), "--selector", &omp_command.1,
        "--generation", off_gen, "--index", off.to_str().unwrap(), "--json",
    ]));
    assert_eq!(unavailable.status.code(), Some(4));
    let unavailable_report = json(&unavailable);
    assert_eq!(unavailable_report["status"], "layer_unavailable");
    assert_eq!(unavailable_report["reason"], "tool_layer_not_published");

    let prose = success(
        &cli,
        &[
            "search", "SYNTHETIC PROSE TOKEN", "--index",
            contents.to_str().unwrap(), "--json", "--open-args",
        ],
    );
    assert_eq!(prose["generation"], generation);
    assert!(prose["count"].as_u64().unwrap() > 0);
    let hit = &prose["hits"][0];
    let prose_open = success(
        &cli,
        &[
            "open",
            "--event",
            &hit["event"].to_string(),
            "--selector",
            hit["selector"].as_str().unwrap(),
            "--generation",
            generation,
            "--index",
            contents.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(prose_open["status"], "verified_against_index_snapshot");

    let bad_selector = cli.run(&args(&[
        "open", "--event", &omp_command.0.to_string(), "--selector",
        "tool-v1|omp|message.content[99]|toolCall|name", "--generation", generation,
        "--index", contents.to_str().unwrap(), "--json",
    ]));
    assert_eq!(bad_selector.status.code(), Some(2));

    // A different published mode invalidates the old pin before raw is read.
    let republished = cli.run(&index_args("metadata", &contents, &omp, &codex));
    assert!(republished.status.success());
    let stale = cli.run(&args(&[
        "open", "--event", &omp_command.0.to_string(), "--selector", &omp_command.1,
        "--generation", generation, "--index", contents.to_str().unwrap(), "--json",
    ]));
    assert_eq!(stale.status.code(), Some(4));
    assert!(text(&stale).contains("generation_mismatch"));

    // A corrupted artifact is refused, not treated as an empty tool layer.
    let active = json(&cli.run(&index_args("contents", &contents, &omp, &codex)));
    let active_gen = active["publication"]["generation"].as_str().unwrap();
    let active_tool = generation_dir(&contents, active_gen).join("tool.sqlite");
    fs::write(&active_tool, b"not a sqlite artifact").unwrap();
    let corrupted = cli.run(&args(&[
        "open", "--event", &omp_command.0.to_string(), "--selector", &omp_command.1,
        "--generation", active_gen, "--index", contents.to_str().unwrap(), "--json",
    ]));
    assert_ne!(corrupted.status.code(), Some(0));
    assert!(!text(&corrupted).contains("verified_against_index_snapshot"));

    // Edited raw stays readable but is never verified and yields no content.
    let tampered = root.join("tampered");
    fs::create_dir_all(&tampered).unwrap();
    fs::copy(omp.join("tool-omp.jsonl"), tampered.join("tool-omp.jsonl")).unwrap();

    let tampered_index = root.join("tampered.ase.index");
    let tampered_report = json(&cli.run(&index_args(
        "contents",
        &tampered_index,
        &tampered,
        &codex,
    )));
    let tampered_gen = tampered_report["publication"]["generation"]
        .as_str()
        .unwrap();
    let tampered_db = generation_dir(&tampered_index, tampered_gen).join("tool.sqlite");
    let tampered_rows = rows(&tampered_db, tampered_gen);
    let tampered_row = tampered_rows
        .iter()
        .find(|r| r.1 == omp_command.1)
        .unwrap();
    let original = fs::read_to_string(tampered.join("tool-omp.jsonl")).unwrap();
    fs::write(
        tampered.join("tool-omp.jsonl"),
        original.replace("SYNTHETIC_CMD_ALPHA", "SYNTHETIC_CMD_BETHA"),
    )
    .unwrap();
    let unverified = json(&open_tool(
        &cli,
        &tampered_index,
        tampered_gen,
        tampered_row,
        true,
    ));
    assert_eq!(unverified["status"], "unverified");
    assert!(unverified["tool_content"].is_null());
    assert_eq!(unverified["evidence"]["raw_span_hash_match"], false);

    fs::remove_file(tampered.join("tool-omp.jsonl")).unwrap();
    let missing = cli.run(&args(&[
        "open", "--event", &tampered_row.0.to_string(), "--selector", &tampered_row.1,
        "--generation", tampered_gen, "--index", tampered_index.to_str().unwrap(), "--json",
    ]));
    assert_eq!(missing.status.code(), Some(2));
}
