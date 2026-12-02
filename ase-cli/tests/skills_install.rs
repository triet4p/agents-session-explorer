//! Portable checks for the embedded Agent Skill and `ase skills install`.
//!
//! The payload is compared byte-for-byte with the build tree's `skills/`
//! directory, and install runs from a working directory that is separate from
//! both the executable and the source checkout. Conflict cases must leave user
//! data untouched and report a nonzero exit.

use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::SystemTime;

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const SKILL: &str = "ase-session-evidence";

fn scratch_root() -> PathBuf {
    match option_env!("CARGO_TARGET_TMPDIR") {
        Some(dir) => PathBuf::from(dir).join("ase-skills-install"),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target")
            .join("ase-skills-install"),
    }
    .join(format!("p{}", std::process::id()))
}

fn source_skill_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("skills")
        .join(SKILL)
}

fn run(args: &[&str], cwd: &Path, home: &Path) -> Output {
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

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
            let entry = entry.expect("dir entry");
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let metadata = fs::symlink_metadata(entry.path()).expect("metadata");
            assert!(
                !metadata.file_type().is_symlink(),
                "unexpected link in fixture tree: {rel}"
            );
            if metadata.is_dir() {
                stack.push((entry.path(), rel));
            } else {
                out.insert(rel, fs::read(entry.path()).expect("read fixture file"));
            }
        }
    }
    out
}

fn snapshot(root: &Path) -> BTreeMap<String, (Vec<u8>, Option<SystemTime>)> {
    tree(root)
        .into_iter()
        .map(|(rel, bytes)| {
            let modified = fs::metadata(root.join(rel.split('/').collect::<PathBuf>()))
                .and_then(|metadata| metadata.modified())
                .ok();
            (rel, (bytes, modified))
        })
        .collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut out = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    out.sort();
    out
}

fn install_json(cwd: &Path, home: &Path) -> (Output, Value) {
    let output = run(&["skills", "install", "--json"], cwd, home);
    let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "skills install did not emit JSON: {e}; stdout={}; stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output, value)
}

fn skill_dir(cwd: &Path) -> PathBuf {
    cwd.join(".agents").join("skills").join(SKILL)
}

#[test]
fn test_install_from_a_separate_cwd_writes_the_exact_payload() {
    let scratch = scratch_root().join("install");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("project dir with spaces");
    let home = scratch.join("home");
    fs::create_dir_all(&cwd).expect("isolated cwd");
    fs::create_dir_all(&home).expect("isolated home");

    let (output, value) = install_json(&cwd, &home);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "install failed: {stderr}");
    assert!(output.stderr.is_empty(), "install wrote stderr: {stderr}");
    assert_eq!(value["status"], "installed");
    assert_eq!(value["skill"], SKILL);
    let target = PathBuf::from(value["target"].as_str().expect("target string"));
    assert_eq!(target, skill_dir(&cwd));
    let files = value["files"].as_array().expect("files array");
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["path"], "SKILL.md");
    assert_eq!(files[1]["path"], "references/evidence-workflow.md");

    let installed = tree(&skill_dir(&cwd));
    let source = tree(&source_skill_dir());
    assert_eq!(
        installed.keys().collect::<Vec<_>>(),
        source.keys().collect::<Vec<_>>(),
        "installed file set differs from the build tree"
    );
    for (rel, body) in &source {
        assert_eq!(
            installed.get(rel),
            Some(body),
            "{rel} was not installed byte-for-byte"
        );
    }
    for file in files {
        let rel = file["path"].as_str().expect("file path");
        assert_eq!(
            file["bytes"].as_u64().unwrap_or_default(),
            installed[rel].len() as u64,
            "{rel} advertised the wrong length"
        );
    }

    // Nothing outside the target tree was created.
    assert_eq!(names(&cwd), vec![".agents".to_string()]);
    assert_eq!(names(&cwd.join(".agents")), vec!["skills".to_string()]);
    assert_eq!(names(&cwd.join(".agents").join("skills")), vec![SKILL.to_string()]);
    assert_eq!(names(&scratch).len(), 2, "scratch root gained an unexpected entry");
    assert!(
        tree(&home).is_empty(),
        "install wrote into the isolated home: {:?}",
        tree(&home).keys().collect::<Vec<_>>()
    );

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_second_install_reports_already_installed_without_rewriting() {
    let scratch = scratch_root().join("idempotent");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    fs::create_dir_all(&cwd).expect("isolated cwd");
    fs::create_dir_all(&home).expect("isolated home");

    let (first, value) = install_json(&cwd, &home);
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(value["status"], "installed");
    let before = snapshot(&skill_dir(&cwd));

    let (second, value) = install_json(&cwd, &home);
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert_eq!(second.status.code(), Some(0), "second install failed: {stderr}");
    assert!(second.stderr.is_empty());
    assert_eq!(value["status"], "already_installed");
    assert_eq!(snapshot(&skill_dir(&cwd)), before, "second install rewrote files");

    let text = run(&["skills", "install"], &cwd, &home);
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert_eq!(text.status.code(), Some(0), "{stdout}");
    assert!(stdout.contains("already installed"), "{stdout}");
    assert_eq!(snapshot(&skill_dir(&cwd)), before, "text rerun rewrote files");

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_conflicts_keep_user_data_and_fail() {
    let scratch = scratch_root().join("conflicts");
    let _ = fs::remove_dir_all(&scratch);
    let home = scratch.join("home");
    fs::create_dir_all(&home).expect("isolated home");

    // A modified file.
    let cwd = scratch.join("modified");
    fs::create_dir_all(&cwd).expect("modified cwd");
    install_json(&cwd, &home);
    fs::write(skill_dir(&cwd).join("SKILL.md"), b"user edit").expect("user edit");
    let output = run(&["skills", "install", "--json"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "modified file was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("differs"), "{stderr}");
    assert_eq!(fs::read(skill_dir(&cwd).join("SKILL.md")).unwrap(), b"user edit");

    // An extra entry.
    let cwd = scratch.join("extra");
    fs::create_dir_all(&cwd).expect("extra cwd");
    install_json(&cwd, &home);
    fs::write(skill_dir(&cwd).join("notes.md"), b"keep me").expect("extra file");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "extra entry was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unexpected entry notes.md"), "{stderr}");
    assert_eq!(fs::read(skill_dir(&cwd).join("notes.md")).unwrap(), b"keep me");

    // A missing payload file.
    let cwd = scratch.join("missing");
    fs::create_dir_all(&cwd).expect("missing cwd");
    install_json(&cwd, &home);
    fs::remove_file(skill_dir(&cwd).join("references").join("evidence-workflow.md"))
        .expect("remove reference");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "missing file was repaired");
    assert!(!skill_dir(&cwd)
        .join("references")
        .join("evidence-workflow.md")
        .exists());

    // A file where the destination directory belongs.
    let cwd = scratch.join("type");
    fs::create_dir_all(&cwd).expect("type cwd");
    fs::write(cwd.join(".agents"), b"not a directory").expect("type conflict");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "file destination was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not a directory"), "{stderr}");
    assert_eq!(fs::read(cwd.join(".agents")).unwrap(), b"not a directory");

    // A file where the skill directory belongs.
    let cwd = scratch.join("skill-file");
    fs::create_dir_all(cwd.join(".agents").join("skills")).expect("skill file cwd");
    fs::write(
        cwd.join(".agents").join("skills").join(SKILL),
        b"occupied",
    )
    .expect("skill file");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "skill file was accepted");
    assert_eq!(
        fs::read(cwd.join(".agents").join("skills").join(SKILL)).unwrap(),
        b"occupied"
    );

    // A case-differing sibling keeps its canary, even with matching content.
    let cwd = scratch.join("case");
    let sibling = cwd.join(".agents").join("skills").join("ASE-Session-Evidence");
    fs::create_dir_all(sibling.join("references")).expect("case cwd");
    fs::write(
        sibling.join("SKILL.md"),
        fs::read(source_skill_dir().join("SKILL.md")).unwrap(),
    )
    .expect("case payload");
    fs::write(
        sibling.join("references").join("evidence-workflow.md"),
        fs::read(source_skill_dir().join("references/evidence-workflow.md")).unwrap(),
    )
    .expect("case payload");
    fs::write(sibling.join("canary.txt"), b"keep").expect("case canary");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "case sibling was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("conflicts by case"), "{stderr}");
    assert_eq!(fs::read(sibling.join("canary.txt")).unwrap(), b"keep");
    assert_eq!(
        names(&cwd.join(".agents").join("skills")),
        vec!["ASE-Session-Evidence".to_string()]
    );

    let _ = fs::remove_dir_all(&scratch);
}

#[cfg(windows)]
#[test]
fn test_install_refuses_a_junction_on_the_destination_path() {
    let scratch = scratch_root().join("junction");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    let outside = scratch.join("outside");
    fs::create_dir_all(&cwd).expect("cwd");
    fs::create_dir_all(&home).expect("home");
    fs::create_dir_all(&outside).expect("outside");

    let link = cwd.join(".agents");
    assert!(!link.display().to_string().contains(' '), "junction scratch path must not contain spaces");
    let command = format!("mklink /J {} {}", link.display(), outside.display());
    let created = Command::new("cmd")
        .args(["/C", &command])
        .current_dir(&cwd)
        .output()
        .expect("cmd must start");
    if !created.status.success() {
        eprintln!("skipping junction check: mklink /J is unavailable");
        let _ = fs::remove_dir_all(&scratch);
        return;
    }

    let output = run(&["skills", "install", "--json"], &cwd, &home);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "junction destination was accepted");
    assert!(
        stderr.contains("reparse") || stderr.contains("symlink"),
        "junction error did not name the reason: {stderr}"
    );
    assert!(
        tree(&outside).is_empty(),
        "install wrote through the junction: {:?}",
        tree(&outside).keys().collect::<Vec<_>>()
    );
    let _ = fs::remove_dir(&link);
    let _ = fs::remove_dir_all(&scratch);
}

#[cfg(windows)]
#[test]
fn test_unwritable_destination_fails_without_creating_the_skill() {
    let scratch = scratch_root().join("unwritable");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    let skills_root = cwd.join(".agents").join("skills");
    fs::create_dir_all(&skills_root).expect("skills root");
    fs::create_dir_all(&home).expect("home");

    let user = std::env::var("USERNAME").expect("USERNAME");
    let deny = format!("{user}:(OI)(CI)(W)");
    let applied = Command::new("icacls")
        .arg(&skills_root)
        .arg("/deny")
        .arg(&deny)
        .output()
        .expect("icacls must start");
    if !applied.status.success() {
        eprintln!(
            "skipping unwritable check: icacls deny failed: {}",
            String::from_utf8_lossy(&applied.stderr)
        );
        let _ = fs::remove_dir_all(&scratch);
        return;
    }

    let output = run(&["skills", "install", "--json"], &cwd, &home);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "unwritable destination was accepted");
    assert!(stderr.contains("skills install"), "{stderr}");
    assert!(
        !skill_dir(&cwd).exists(),
        "a refused install left the skill directory behind"
    );
    assert!(
        !skill_dir(&cwd).exists(),
        "a refused install created the skill directory"
    );

    let _ = Command::new("icacls")
        .arg(&skills_root)
        .arg("/reset")
        .arg("/T")
        .output();
    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_skill_source_matches_the_agent_skills_contract() {
    let source = source_skill_dir();
    assert_eq!(
        source.file_name().and_then(|name| name.to_str()),
        Some(SKILL)
    );
    let skill = fs::read_to_string(source.join("SKILL.md")).expect("read SKILL.md");
    assert!(skill.starts_with("---\n"), "frontmatter must open the file");
    let frontmatter_end = skill[4..].find("\n---\n").map(|at| at + 4).expect("frontmatter end");
    let frontmatter = &skill[4..frontmatter_end];
    let name = frontmatter
        .lines()
        .find_map(|line| line.strip_prefix("name:"))
        .map(str::trim)
        .expect("name field");
    assert_eq!(name, SKILL, "name must match the skill directory");
    let description = frontmatter
        .lines()
        .find_map(|line| line.strip_prefix("description:"))
        .map(str::trim)
        .expect("description field");
    assert!(description.len() > 20 && description.len() <= 1024);
    assert!(
        !frontmatter.lines().any(|line| line.starts_with("allowed-tools:")),
        "no vendor-specific fields are required"
    );
    let body = &skill[frontmatter_end + 5..];
    assert!(body.contains("(references/evidence-workflow.md)"), "relative link");
    assert!(
        source.join("references/evidence-workflow.md").is_file(),
        "linked reference must exist"
    );
    assert_eq!(
        tree(&source).keys().collect::<Vec<_>>(),
        vec!["SKILL.md", "references/evidence-workflow.md"],
        "the embedded payload and the source tree must agree"
    );
}

#[test]
fn test_unknown_options_do_not_install_or_print_help_as_success() {
    let scratch = scratch_root().join("options");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    fs::create_dir_all(&cwd).expect("cwd");
    fs::create_dir_all(&home).expect("home");

    for args in [
        &["skills", "install", "unexpected"][..],
        &["skills", "install", "--target", "elsewhere"][..],
    ] {
        let output = run(args, &cwd, &home);
        assert_eq!(output.status.code(), Some(2), "{args:?} was accepted");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("skills install"), "{args:?}: {stderr}");
        assert!(names(&cwd).is_empty(), "{args:?} wrote into cwd");
    }

    for args in [&["skills", "--help"][..], &["skills", "install", "-h"][..]] {
        let output = run(args, &cwd, &home);
        assert_eq!(output.status.code(), Some(0));
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.starts_with("ase skills"), "{stdout}");
        assert!(stdout.contains("ase skills install - "), "{stdout}");
    }
    assert!(names(&cwd).is_empty(), "help wrote into cwd");

    let _ = fs::remove_dir_all(&scratch);
}
