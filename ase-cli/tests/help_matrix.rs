//! Subprocess matrix for read-only help across the whole CLI command tree.
//!
//! Every dispatched command path is asked for `--help` and `-h` from an empty
//! working directory, both bare and with canary paths that must stay untouched.
//! Each parent listing and each entry's own help must carry the same summary.
//! Unknown commands, help-shaped values, missing arguments and misplaced
//! `--version` tokens must keep their normal errors, and a small fixture run
//! keeps representative non-help output and exit codes unchanged.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_ase");

/// Parent path and its direct children. The empty parent is the root listing.
type Group = (&'static [&'static str], &'static [&'static str]);

const TREE: &[Group] = &[
    (
        &[],
        &[
            "index", "show", "resolve", "verify", "bench-show", "fixture",
            "fixture-address", "fixture-roots", "fixture-tool", "fixture-ordinal",
            "search", "search-tool", "open", "chain", "shingle", "bench-search",
            "audit", "fixture-naming", "fixture-delegation", "fixture-markers",
            "fixture-resolve", "fixture-dispatch", "fixture-delta", "motif", "export",
            "import", "join", "adapter", "work", "analytics", "judge", "llm",
            "fixture-analytics", "fixture-adapter", "fixture-motif", "fixture-chain",
            "fixture-tree", "skills",
        ],
    ),
    (&["audit"], &["naming", "delegation", "markers"]),
    (&["adapter"], &["omp-stock"]),
    (&["adapter", "omp-stock"], &["labels"]),
    (&["chain"], &["from-open", "session"]),
    (&["work"], &["project", "session", "reopen", "compare", "delta"]),
    (&["analytics"], &["project", "session", "tree", "reopen"]),
    (&["import"], &["verdicts"]),
    (&["join"], &["skill-gap"]),
    (
        &["judge"],
        &["run", "verify", "report", "show", "fixture", "contract-runner"],
    ),
    (&["llm"], &["config", "key", "status", "smoke"]),
    (&["llm", "config"], &["set", "use", "enroll"]),
    (&["llm", "key"], &["set", "clear"]),
    (&["skills"], &["install"]),
];

fn all_paths() -> Vec<Vec<&'static str>> {
    let mut out = Vec::new();
    for (parent, children) in TREE {
        for child in *children {
            let mut path = parent.to_vec();
            path.push(*child);
            out.push(path);
        }
    }
    out
}

fn full(path: &[&str]) -> String {
    format!("ase {}", path.join(" "))
}

fn scratch_root() -> PathBuf {
    match option_env!("CARGO_TARGET_TMPDIR") {
        Some(dir) => PathBuf::from(dir).join("ase-help-matrix"),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target")
            .join("ase-help-matrix"),
    }
    .join(format!("p{}", std::process::id()))
}

fn invoke(args: &[&str], cwd: &Path, home: &Path) -> Output {
    Command::new(BIN)
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("APPDATA", home)
        .env("LOCALAPPDATA", home)
        .env("XDG_CONFIG_HOME", home)
        .env("ASE_OMP_ROOT", cwd.join("no-omp-root"))
        .env("ASE_CODEX_ROOT", cwd.join("no-codex-root"))
        .env_remove("OPENAI_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .output()
        .expect("ase subprocess must start")
}

fn assert_no_files(dir: &Path, label: &str) {
    let entries = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot inspect {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert!(entries.is_empty(), "{label} left files in {}: {entries:?}", dir.display());
}

fn assert_clean_help(output: &Output, path: &[&str], label: &str) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{label} exit: {:?}; stderr: {stderr}", output.status.code());
    assert!(stderr.is_empty(), "{label} wrote stderr: {stderr}");
    assert!(stdout.contains("error:") == false, "{label} reported an error: {stdout}");
    let header = full(path);
    let first = stdout.lines().next().unwrap_or_default();
    let prefix = format!("{header} - ");
    assert!(
        first.starts_with(&prefix) && first.len() > prefix.len(),
        "{label} missed its `{header}` summary line: {stdout}"
    );
}

/// Summary carried by a `-`-separated help line.
fn summary_after(line: &str, header: &str) -> Option<String> {
    let prefix = format!("  {header} - ");
    line.strip_prefix(&prefix).map(str::to_string)
}

fn parent_help_path(parent: &[&str]) -> Vec<&'static str> {
    // The static tree owns the slices; rebuild a leaked-free owned vector by
    // matching the parent against TREE entries.
    for (candidate, _) in TREE {
        if *candidate == parent {
            return candidate.to_vec();
        }
    }
    panic!("unknown parent {parent:?}");
}

#[test]
fn test_help_is_read_only_at_every_command_level() {
    let scratch = scratch_root().join("help");
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).expect("scratch root");
    let home = scratch.join("home");
    fs::create_dir_all(&home).expect("isolated home");

    let mut checked = 0usize;
    for path in all_paths() {
        for flag in ["--help", "-h"] {
            for canary in [false, true] {
                let cwd = scratch.join(format!("case-{checked:03}"));
                fs::create_dir_all(&cwd).expect("empty case cwd");
                let missing_index = scratch.join("canary-does-not-exist/ase.index");
                let missing_dir = scratch.join("canary-empty-root");
                let mut args = path.clone();
                args.push(flag);
                if canary {
                    args.extend([
                        "--index",
                        missing_index.to_str().expect("utf-8 scratch path"),
                        missing_dir.to_str().expect("utf-8 scratch path"),
                    ]);
                }
                let label = format!("ase {} {flag} canary={canary}", path.join(" "));
                let output = invoke(&args, &cwd, &home);
                assert_clean_help(&output, &path, &label);
                if canary {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    assert!(
                        !stdout.contains("canary-does-not-exist")
                            && !stdout.contains("canary-empty-root"),
                        "{label} echoed a canary path: {stdout}"
                    );
                    assert!(!missing_index.exists(), "{label} created the canary index");
                    assert!(!missing_dir.exists(), "{label} created the canary root");
                }
                assert_no_files(&cwd, &label);
                assert_no_files(&home, &label);
                fs::remove_dir_all(&cwd).expect("remove case cwd");
                checked += 1;
            }
        }
    }

    // Both verify modes and both adapter modes stay in their context help.
    let verify = invoke(&["verify", "--help"], &home, &home);
    let verify_out = String::from_utf8_lossy(&verify.stdout);
    assert!(verify_out.contains("ase verify <BUNDLE-DIR>"), "{verify_out}");
    let adapter = invoke(&["adapter", "omp-stock", "-h"], &home, &home);
    let adapter_out = String::from_utf8_lossy(&adapter.stdout);
    assert!(adapter_out.contains("--reopen"), "{adapter_out}");
    assert!(adapter_out.contains("--all"), "{adapter_out}");

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_parents_list_every_child_with_the_same_unique_summary() {
    let scratch = scratch_root().join("summaries");
    let home = scratch.join("home");
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&home).expect("isolated home");

    let mut summaries: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    for (parent, children) in TREE {
        let mut args = parent_help_path(parent);
        let is_root = parent.is_empty();
        if !is_root {
            args.push("--help");
        } else {
            args.push("--help");
        }
        let output = invoke(&args, &home, &home);
        assert!(
            output.status.success(),
            "parent {} help failed: {}",
            full(parent),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        if is_root {
            assert!(stdout.starts_with("ase (address index / derived search)"));
        }
        for child in *children {
            let mut path = parent.to_vec();
            path.push(*child);
            let header = full(&path);
            let listed = stdout
                .lines()
                .find_map(|line| summary_after(line, &header));
            let summary = listed.unwrap_or_else(|| {
                panic!("{header} is not listed under `{}`:\n{stdout}", full(parent))
            });
            assert!(!summary.trim().is_empty(), "{header} has an empty summary");
            if let Some(previous) = summaries.insert(header.clone(), summary.clone()) {
                if previous != summary {
                    panic!("{header} summary differs between listings");
                }
            }

            let own = invoke(&path_with_help(&path), &home, &home);
            let own_out = String::from_utf8_lossy(&own.stdout);
            let own_header = format!("{header} - {summary}");
            let first = own_out.lines().next().unwrap_or_default();
            assert_eq!(
                first, own_header,
                "{header} own help did not reuse the parent summary"
            );
        }
    }
    assert_eq!(summaries.len(), all_paths().len(), "a command path is missing a summary");
    let distinct: std::collections::BTreeSet<&str> =
        summaries.values().map(String::as_str).collect();
    assert_eq!(
        distinct.len(),
        summaries.len(),
        "two commands share one summary"
    );

    let _ = fs::remove_dir_all(&scratch);
}

fn path_with_help<'a>(path: &'a [&'a str]) -> Vec<&'a str> {
    let mut args = path.to_vec();
    args.push("--help");
    args
}

#[test]
fn test_unknown_commands_and_help_shaped_values_keep_their_errors() {
    let scratch = scratch_root().join("negative");
    let home = scratch_root().join("negative-home");
    let _ = fs::remove_dir_all(&scratch);
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&scratch).expect("negative scratch");
    fs::create_dir_all(&home).expect("isolated home");

    let wrong_commands: [(&[&str], &str); 4] = [
        (&["not-a-command", "--help"], "unknown command"),
        (&["work", "not-a-leaf", "--help"], "unknown work command"),
        (
            &["llm", "config", "not-a-leaf", "--help"],
            "unknown llm config command",
        ),
        (&["skills", "not-a-leaf", "-h"], "unknown skills command"),
    ];
    for (args, message) in wrong_commands {
        let output = invoke(args, &scratch, &home);
        assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stderr.contains(message), "{args:?} stderr: {stderr}");
        assert!(
            !stdout.contains("Commands:") && !stdout.contains("ase --version"),
            "{args:?} stdout: {stdout}"
        );
    }

    // `--help` after a value-taking flag is a value, not a help request.
    let value_cases: [&[&str]; 4] = [
        &["open", "--event", "--help", "--selector", "S", "--generation", "G"],
        &["search", "--index", "--help", "query"],
        &["index", "--layer", "bogus", "--index", "--help"],
        &["show", "--ordinal", "--help", "query"],
    ];
    for args in value_cases {
        let output = invoke(args, &scratch, &home);
        assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stdout.contains("Commands:"), "{args:?} printed usage: {stdout}");
        assert!(!stdout.contains("ase open - "), "{args:?} printed usage: {stdout}");
        assert!(!stdout.contains("ase show - "), "{args:?} printed usage: {stdout}");
        assert!(!stderr.is_empty(), "{args:?} had no error: {stderr}");
    }

    // Missing required arguments and unsupported option shapes stay errors.
    let missing: [&[&str]; 5] = [
        &["show"],
        &["open"],
        &["skills", "install", "unexpected"],
        &["skills", "install", "--target", "elsewhere"],
        &["work", "delta", "--task", "T"],
    ];
    for args in missing {
        let output = invoke(args, &scratch, &home);
        assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            !stdout.contains("Commands:") && !stdout.contains(" - install the bundled skill"),
            "{args:?} printed help: {stdout}"
        );
    }

    // A help flag after `--` stays a positional, and `--version` is only the
    // bare top-level flag.
    for args in [
        &["show", "--", "--help"][..],
        &["search", "query", "--", "--help"][..],
        &["skills", "--version"][..],
        &["work", "--version"][..],
    ] {
        let output = invoke(args, &scratch, &home);
        assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            !stdout.contains("Commands:") && !stdout.contains("ase index - "),
            "{args:?} printed help: {stdout}"
        );
    }

    assert_no_files(&scratch, "negative cases");
    assert_no_files(&home, "negative cases");

    let _ = fs::remove_dir_all(&home);
    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_non_help_commands_keep_output_and_exit_on_a_small_fixture() {
    let scratch = scratch_root().join("fixture-run");
    let home = scratch.join("home");
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&home).expect("isolated home");
    let fixture = scratch.join("fixture");
    let index = scratch.join("index dir").join("ase.index");

    let created = invoke(
        &["fixture", "--out", fixture.to_str().unwrap()],
        &scratch,
        &home,
    );
    assert_eq!(created.status.code(), Some(0), "{}", String::from_utf8_lossy(&created.stderr));
    assert!(created.stderr.is_empty());

    let built = invoke(
        &[
            "index",
            "--layer",
            "all",
            "--omp-root",
            fixture.join("omp").to_str().unwrap(),
            "--codex-root",
            fixture.join("codex").to_str().unwrap(),
            "--index",
            index.to_str().unwrap(),
            "--json",
        ],
        &scratch,
        &home,
    );
    assert_eq!(built.status.code(), Some(0), "{}", String::from_utf8_lossy(&built.stderr));
    let published: Value = serde_json::from_slice(&built.stdout).expect("index JSON");
    assert_eq!(published["publication"]["status"], "ready");
    assert_eq!(published["files"], 3);

    let searched = invoke(
        &[
            "search",
            "SYNTHETIC USER TOKEN",
            "--index",
            index.to_str().unwrap(),
            "--json",
            "--open-args",
        ],
        &scratch,
        &home,
    );
    assert_eq!(searched.status.code(), Some(0), "{}", String::from_utf8_lossy(&searched.stderr));
    let search: Value = serde_json::from_slice(&searched.stdout).expect("search JSON");
    let hit = &search["hits"][0];
    assert!(!hit.is_null(), "fixture search returned no hit: {search}");
    let flags = hit["open_args"]["flags"]
        .as_array()
        .expect("open args")
        .iter()
        .map(|value| value.as_str().expect("flag string").to_string())
        .collect::<Vec<_>>();
    let mut open_args: Vec<&str> = vec!["open"];
    open_args.extend(flags.iter().map(String::as_str));
    open_args.push("--json");
    let opened = invoke(&open_args, &scratch, &home);
    assert_eq!(opened.status.code(), Some(0), "{}", String::from_utf8_lossy(&opened.stderr));
    let reopen: Value = serde_json::from_slice(&opened.stdout).expect("open JSON");
    assert_eq!(reopen["status"], "verified_against_index_snapshot");
    assert_eq!(reopen["generation"], search["generation"]);
    assert_eq!(reopen["evidence"]["raw_span_hash_match"], true);
    assert_eq!(reopen["evidence"]["block_digest_match"], true);

    let _ = fs::remove_dir_all(&scratch);
}
