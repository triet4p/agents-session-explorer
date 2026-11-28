//! Subprocess checks for the bare global version flag.
//!
//! `ase --version` reports the crate build version in one stdout line, exits
//! `0` with empty stderr and touches no index, root, config or network. A
//! `--version` token after a command name is not a version request and keeps
//! that command's normal error.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn scratch_root(label: &str) -> PathBuf {
    let base = match option_env!("CARGO_TARGET_TMPDIR") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target"),
    };
    let root = base
        .join("ase-version")
        .join(format!("{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("scratch root");
    root
}

fn invoke(args: &[&str], cwd: &Path, home: &Path, omp: &Path, codex: &Path) -> Output {
    Command::new(BIN)
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("APPDATA", home)
        .env("LOCALAPPDATA", home)
        .env("XDG_CONFIG_HOME", home)
        .env("ASE_OMP_ROOT", omp)
        .env("ASE_CODEX_ROOT", codex)
        .env_remove("OPENAI_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .stdin(Stdio::null())
        .output()
        .expect("ase subprocess must start")
}

fn entries(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot inspect {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

fn isolated_dirs(scratch: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let cwd = scratch.join("empty-cwd");
    let home = scratch.join("home");
    let omp = scratch.join("omp-root");
    let codex = scratch.join("codex-root");
    for dir in [&cwd, &home, &omp, &codex] {
        fs::create_dir_all(dir).expect("isolated directory");
    }
    (cwd, home, omp, codex)
}

#[test]
fn test_version_reports_build_metadata_without_side_effects() {
    let scratch = scratch_root("read-only");
    let (cwd, home, omp, codex) = isolated_dirs(&scratch);
    fs::write(home.join("config-canary"), "synthetic config canary\n")
        .expect("seed config canary");
    fs::write(omp.join("canary.jsonl"), "{\"type\":\"session\"}\n")
        .expect("seed omp canary");
    fs::write(codex.join("canary.jsonl"), "synthetic codex canary\n")
        .expect("seed codex canary");

    let before = [
        (cwd.as_path(), entries(&cwd)),
        (home.as_path(), entries(&home)),
        (omp.as_path(), entries(&omp)),
        (codex.as_path(), entries(&codex)),
    ];

    let output = invoke(&["--version"], &cwd, &home, &omp, &codex);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "version exit: {:?}; stderr: {stderr}",
        output.status.code()
    );
    assert_eq!(stdout, format!("{VERSION}\n"), "version stdout");
    assert!(stderr.is_empty(), "version stderr: {stderr}");
    for (dir, snapshot) in &before {
        assert_eq!(entries(dir), *snapshot, "ase --version changed {}", dir.display());
    }

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_version_is_not_a_command_positional_or_extra_argument() {
    let scratch = scratch_root("negative");
    let (cwd, home, omp, codex) = isolated_dirs(&scratch);

    let negative: [&[&str]; 4] = [
        &["search", "--version"],
        &["--version", "search"],
        &["open", "--event", "--version", "--selector", "s", "--generation", "g"],
        &["--version", "--help"],
    ];
    for args in negative {
        let output = invoke(args, &cwd, &home, &omp, &codex);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
        assert!(!stdout.contains(VERSION), "{args:?} printed the version: {stdout}");
        assert!(stderr.contains("error:"), "{args:?} stderr: {stderr}");
        assert!(entries(&cwd).is_empty(), "{args:?} wrote to the empty cwd");
    }

    let help = invoke(&["--help"], &cwd, &home, &omp, &codex);
    let help_out = String::from_utf8_lossy(&help.stdout);
    let help_err = String::from_utf8_lossy(&help.stderr);
    assert_eq!(help.status.code(), Some(0), "help exit: {:?}", help.status.code());
    assert!(help_err.is_empty(), "help stderr: {help_err}");
    assert!(
        help_out.contains("ase (address index / derived search)"),
        "help stdout: {help_out}"
    );
    assert!(help_out.contains("ase --version"), "help missed --version: {help_out}");

    let _ = fs::remove_dir_all(&scratch);
}
