//! Portable checks for the embedded Agent Skill set and `ase skills install`.
//!
//! The payload is compared byte-for-byte with the build tree's `skills/`
//! directory, and install runs from a working directory that is separate from
//! both the executable and the source checkout. Upgrade, migration, conflict,
//! reparse, and unwritable cases must leave user and source data untouched and
//! report a nonzero exit before any write.

use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::SystemTime;

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const SKILLS: &[&str] = &[
    "ase-session-evidence",
    "ase-work-trace",
    "ase-scope-reporting",
    "ase-pattern-cohort",
    "ase-evidence-sharing",
    "ase-all-description",
];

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

fn source_skills() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("skills")
}

fn fixture_root(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("known-skills")
        .join(name)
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

fn skills_root(cwd: &Path) -> PathBuf {
    cwd.join(".agents").join("skills")
}

fn copy_tree(src: &Path, dst: &Path) {
    let mut stack = vec![(src.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
            let entry = entry.expect("dir entry");
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if entry.path().is_dir() {
                fs::create_dir_all(dst.join(&rel)).expect("fixture directory");
                stack.push((entry.path(), rel));
            } else {
                let target = dst.join(rel.split('/').collect::<PathBuf>());
                fs::create_dir_all(target.parent().unwrap()).expect("fixture parent");
                fs::copy(entry.path(), target).expect("fixture file");
            }
        }
    }
}

fn write_known_install(cwd: &Path, fixture: &str) {
    fs::create_dir_all(skills_root(cwd)).expect("skills root");
    copy_tree(&fixture_root(fixture), &skills_root(cwd));
}

fn assert_no_install_residue(skills: &Path) {
    if !skills.exists() {
        return;
    }
    let leftovers: Vec<String> = fs::read_dir(skills)
        .expect("skills root")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.starts_with(".ase-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "install left staging residue: {leftovers:?}"
    );
}

fn assert_payload_matches_source(cwd: &Path) {
    let installed = tree(&skills_root(cwd));
    let source = tree(&source_skills());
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
}

#[test]
fn test_install_from_a_separate_cwd_writes_the_exact_payload() {
    let scratch = scratch_root().join("install");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("project dir with spaces");
    let home = scratch.join("home");
    fs::create_dir_all(&cwd).expect("isolated cwd");
    fs::create_dir_all(&home).expect("isolated home");
    let fixtures_before = snapshot(&fixture_root("legacy"));

    let (output, value) = install_json(&cwd, &home);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "install failed: {stderr}");
    assert!(output.stderr.is_empty(), "install wrote stderr: {stderr}");
    assert_eq!(value["status"], "installed");
    assert_eq!(value["command"], "skills install");
    assert!(value["version"]
        .as_str()
        .is_some_and(|version| !version.is_empty()));
    let skills = value["skills"].as_array().expect("skills array");
    assert_eq!(skills.len(), SKILLS.len());
    let mut listed: Vec<&str> = skills
        .iter()
        .map(|skill| skill["name"].as_str().expect("skill name"))
        .collect();
    listed.sort_unstable();
    let mut expected = SKILLS.to_vec();
    expected.sort_unstable();
    assert_eq!(listed, expected);
    for skill in skills {
        assert_eq!(skill["status"], "installed");
        let target = PathBuf::from(skill["target"].as_str().expect("target string"));
        assert_eq!(
            target,
            skills_root(&cwd).join(skill["name"].as_str().unwrap())
        );
        let files = skill["files"].as_array().expect("files array");
        assert!(!files.is_empty());
        for file in files {
            let rel = file["path"].as_str().expect("file path");
            let installed = cwd
                .join(".agents/skills")
                .join(skill["name"].as_str().unwrap())
                .join(rel.split('/').collect::<PathBuf>());
            assert_eq!(
                file["bytes"].as_u64().unwrap_or_default(),
                fs::metadata(&installed).expect("installed file").len()
            );
        }
    }

    assert_payload_matches_source(&cwd);

    // Nothing outside the target tree was created, and no source fixture moved.
    assert_eq!(names(&cwd), vec![".agents".to_string()]);
    assert_eq!(names(&cwd.join(".agents")), vec!["skills".to_string()]);
    assert_eq!(
        names(&skills_root(&cwd)),
        expected
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        names(&scratch).len(),
        2,
        "scratch root gained an unexpected entry"
    );
    assert!(
        tree(&home).is_empty(),
        "install wrote into the isolated home: {:?}",
        tree(&home).keys().collect::<Vec<_>>()
    );
    assert_eq!(snapshot(&fixture_root("legacy")), fixtures_before);
    assert_no_install_residue(&skills_root(&cwd));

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
    let before = snapshot(&skills_root(&cwd));

    let (second, value) = install_json(&cwd, &home);
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert_eq!(
        second.status.code(),
        Some(0),
        "second install failed: {stderr}"
    );
    assert!(second.stderr.is_empty());
    assert_eq!(value["status"], "already_installed");
    assert!(value["skills"]
        .as_array()
        .unwrap()
        .iter()
        .all(|skill| skill["status"] == "already_installed"));
    assert_eq!(
        snapshot(&skills_root(&cwd)),
        before,
        "second install rewrote files"
    );

    let text = run(&["skills", "install"], &cwd, &home);
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert_eq!(text.status.code(), Some(0), "{stdout}");
    assert!(stdout.contains("already installed"), "{stdout}");
    assert_eq!(
        snapshot(&skills_root(&cwd)),
        before,
        "text rerun rewrote files"
    );

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_legacy_single_skill_is_upgraded_and_its_obsolete_reference_removed() {
    let scratch = scratch_root().join("legacy");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    fs::create_dir_all(&cwd).expect("cwd");
    fs::create_dir_all(&home).expect("home");
    write_known_install(&cwd, "legacy");

    let legacy = skills_root(&cwd).join("ase-session-evidence");
    assert!(legacy.join("references/evidence-workflow.md").is_file());

    let (output, value) = install_json(&cwd, &home);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "legacy upgrade failed: {stderr}"
    );
    assert_eq!(value["status"], "upgraded");
    let changed = value["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|skill| skill["name"] == "ase-session-evidence")
        .expect("legacy skill");
    assert_eq!(changed["status"], "upgraded");
    assert!(!legacy.join("references/evidence-workflow.md").exists());
    assert!(legacy.join("references/lookup-workflow.md").is_file());
    assert_payload_matches_source(&cwd);
    assert_no_install_residue(&skills_root(&cwd));

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_known_previous_set_is_upgraded_and_the_retired_skill_removed() {
    let scratch = scratch_root().join("previous");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    fs::create_dir_all(&cwd).expect("cwd");
    fs::create_dir_all(&home).expect("home");
    write_known_install(&cwd, "previous");

    let old_map = skills_root(&cwd).join("ase-all-description");
    assert!(old_map.join("references/command-map.md").is_file());
    assert!(skills_root(&cwd).join("ase-retired-guide").is_dir());

    let (output, value) = install_json(&cwd, &home);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "previous upgrade failed: {stderr}"
    );
    assert_eq!(value["status"], "upgraded");
    let statuses: BTreeMap<&str, &str> = value["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|skill| {
            (
                skill["name"].as_str().unwrap(),
                skill["status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(statuses.get("ase-all-description"), Some(&"upgraded"));
    assert_eq!(statuses.get("ase-retired-guide"), Some(&"removed"));
    assert!(!old_map.join("references/command-map.md").exists());
    assert!(!skills_root(&cwd).join("ase-retired-guide").exists());
    assert_payload_matches_source(&cwd);
    assert_no_install_residue(&skills_root(&cwd));

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_conflicts_keep_user_data_and_fail_before_writing() {
    let scratch = scratch_root().join("conflicts");
    let _ = fs::remove_dir_all(&scratch);
    let home = scratch.join("home");
    fs::create_dir_all(&home).expect("isolated home");

    // A modified file in a current install.
    let cwd = scratch.join("modified");
    fs::create_dir_all(&cwd).expect("modified cwd");
    install_json(&cwd, &home);
    let edited = skills_root(&cwd).join("ase-work-trace/SKILL.md");
    fs::write(&edited, b"user edit").expect("user edit");
    let output = run(&["skills", "install", "--json"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "modified file was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("differs"), "{stderr}");
    assert_eq!(fs::read(&edited).unwrap(), b"user edit");

    // An extra entry.
    let cwd = scratch.join("extra");
    fs::create_dir_all(&cwd).expect("extra cwd");
    install_json(&cwd, &home);
    let extra = skills_root(&cwd).join("ase-scope-reporting/notes.md");
    fs::write(&extra, b"keep me").expect("extra file");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "extra entry was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unexpected entry notes.md"), "{stderr}");
    assert_eq!(fs::read(&extra).unwrap(), b"keep me");

    // A missing payload file.
    let cwd = scratch.join("missing");
    fs::create_dir_all(&cwd).expect("missing cwd");
    install_json(&cwd, &home);
    let missing = skills_root(&cwd).join("ase-all-description/references/command-tree.md");
    fs::remove_file(&missing).expect("remove reference");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "missing file was repaired");
    assert!(!missing.exists());

    // A modified known earlier install is a canary, not an upgrade.
    let cwd = scratch.join("legacy-canary");
    fs::create_dir_all(&cwd).expect("legacy canary cwd");
    write_known_install(&cwd, "legacy");
    let canary = skills_root(&cwd).join("ase-session-evidence/SKILL.md");
    fs::write(&canary, b"legacy user edit").expect("canary");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(
        output.status.code(),
        Some(2),
        "modified legacy install was accepted"
    );
    assert_eq!(fs::read(&canary).unwrap(), b"legacy user edit");
    assert_eq!(
        names(&skills_root(&cwd)),
        vec!["ase-session-evidence".to_string()]
    );

    // A user skill with a bundled name is not owned.
    let cwd = scratch.join("user-name");
    fs::create_dir_all(skills_root(&cwd).join("ase-pattern-cohort")).expect("user skill");
    fs::write(
        skills_root(&cwd).join("ase-pattern-cohort/SKILL.md"),
        b"user skill",
    )
    .expect("user skill");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(
        output.status.code(),
        Some(2),
        "user-named skill was replaced"
    );
    assert_eq!(
        fs::read(skills_root(&cwd).join("ase-pattern-cohort/SKILL.md")).unwrap(),
        b"user skill"
    );
    assert_eq!(
        names(&skills_root(&cwd)),
        vec!["ase-pattern-cohort".to_string()]
    );

    // A file where the destination directory belongs.
    let cwd = scratch.join("type");
    fs::create_dir_all(&cwd).expect("type cwd");
    fs::write(cwd.join(".agents"), b"not a directory").expect("type conflict");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(
        output.status.code(),
        Some(2),
        "file destination was accepted"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not a directory"), "{stderr}");
    assert_eq!(fs::read(cwd.join(".agents")).unwrap(), b"not a directory");

    // A file where a bundled skill directory belongs.
    let cwd = scratch.join("skill-file");
    fs::create_dir_all(skills_root(&cwd)).expect("skill file cwd");
    fs::write(skills_root(&cwd).join("ase-evidence-sharing"), b"occupied").expect("skill file");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "skill file was accepted");
    assert_eq!(
        fs::read(skills_root(&cwd).join("ase-evidence-sharing")).unwrap(),
        b"occupied"
    );

    // A case-differing sibling keeps its canary, even with matching content.
    let cwd = scratch.join("case");
    let sibling = skills_root(&cwd).join("ASE-All-Description");
    fs::create_dir_all(sibling.join("references")).expect("case cwd");
    fs::write(
        sibling.join("SKILL.md"),
        fs::read(source_skills().join("ase-all-description/SKILL.md")).unwrap(),
    )
    .expect("case payload");
    fs::write(sibling.join("canary.txt"), b"keep").expect("case canary");
    let output = run(&["skills", "install"], &cwd, &home);
    assert_eq!(output.status.code(), Some(2), "case sibling was accepted");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("conflicts by case"), "{stderr}");
    assert_eq!(fs::read(sibling.join("canary.txt")).unwrap(), b"keep");
    assert_eq!(
        names(&skills_root(&cwd)),
        vec!["ASE-All-Description".to_string()]
    );

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_unrelated_user_skill_and_canary_survive_a_successful_install() {
    let scratch = scratch_root().join("user-skill");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    let user = skills_root(&cwd).join("team-notes");
    fs::create_dir_all(&user).expect("user skill");
    fs::write(user.join("SKILL.md"), b"project notes").expect("user skill");
    fs::write(user.join("extra.txt"), b"canary").expect("canary");
    fs::create_dir_all(&home).expect("home");
    let before = snapshot(&user);

    let (output, value) = install_json(&cwd, &home);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(value["status"], "installed");
    assert_eq!(snapshot(&user), before);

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
    assert!(
        !link.display().to_string().contains(' '),
        "junction scratch path must not contain spaces"
    );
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
    assert_eq!(
        output.status.code(),
        Some(2),
        "junction destination was accepted"
    );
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
fn test_install_refuses_a_junction_inside_an_owned_skill() {
    let scratch = scratch_root().join("inner-junction");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    let outside = scratch.join("outside");
    fs::create_dir_all(skills_root(&cwd).join("ase-work-trace/references")).expect("skill");
    fs::create_dir_all(&home).expect("home");
    fs::create_dir_all(&outside).expect("outside");

    let link = skills_root(&cwd).join("ase-work-trace/references/link");
    let command = format!("mklink /J {} {}", link.display(), outside.display());
    let created = Command::new("cmd")
        .args(["/C", &command])
        .current_dir(&cwd)
        .output()
        .expect("cmd must start");
    if !created.status.success() {
        eprintln!("skipping inner junction check: mklink /J is unavailable");
        let _ = fs::remove_dir_all(&scratch);
        return;
    }

    let output = run(&["skills", "install", "--json"], &cwd, &home);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "inner junction was accepted");
    assert!(
        stderr.contains("reparse") || stderr.contains("symlink"),
        "inner junction error did not name the reason: {stderr}"
    );
    assert!(tree(&outside).is_empty());
    let _ = fs::remove_dir(&link);
    let _ = fs::remove_dir_all(&scratch);
}

#[cfg(windows)]
#[test]
fn test_unwritable_destination_fails_without_creating_the_skill_set() {
    let scratch = scratch_root().join("unwritable");
    let _ = fs::remove_dir_all(&scratch);
    let cwd = scratch.join("cwd");
    let home = scratch.join("home");
    let skills = skills_root(&cwd);
    fs::create_dir_all(&skills).expect("skills root");
    fs::create_dir_all(&home).expect("home");

    let user = std::env::var("USERNAME").expect("USERNAME");
    let deny = format!("{user}:(OI)(CI)(W)");
    let applied = Command::new("icacls")
        .arg(&skills)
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
    assert_eq!(
        output.status.code(),
        Some(2),
        "unwritable destination was accepted"
    );
    assert!(stderr.contains("skills install"), "{stderr}");

    let _ = Command::new("icacls")
        .arg(&skills)
        .arg("/reset")
        .arg("/T")
        .output();
    assert_eq!(
        names(&skills),
        Vec::<String>::new(),
        "a refused install left entries behind"
    );
    assert_no_install_residue(&skills);
    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn test_skill_sources_match_the_agent_skills_contract() {
    for name in SKILLS {
        let source = source_skills().join(name);
        assert_eq!(
            source.file_name().and_then(|name| name.to_str()),
            Some(*name)
        );
        let skill = fs::read_to_string(source.join("SKILL.md")).expect("read SKILL.md");
        assert!(skill.starts_with("---\n"), "frontmatter must open the file");
        let frontmatter_end = skill[4..]
            .find("\n---\n")
            .map(|at| at + 4)
            .expect("frontmatter end");
        let frontmatter = &skill[4..frontmatter_end];
        let parsed_name = frontmatter
            .lines()
            .find_map(|line| line.strip_prefix("name:"))
            .map(str::trim)
            .expect("name field");
        assert_eq!(parsed_name, *name, "name must match the skill directory");
        let description = frontmatter
            .lines()
            .find_map(|line| line.strip_prefix("description:"))
            .map(str::trim)
            .expect("description field");
        assert!(
            description.len() > 20 && description.len() <= 1024,
            "{name} description length"
        );
        assert!(
            description.to_ascii_lowercase().contains("use when"),
            "{name} description must state when to use it"
        );
        assert!(
            !frontmatter
                .lines()
                .any(|line| line.starts_with("allowed-tools:")),
            "no vendor-specific fields are required"
        );
        let body = &skill[frontmatter_end + 5..];
        assert!(!body.trim().is_empty());
        for (at, _) in body.match_indices("](references/") {
            let rest = &body[at + 2..];
            let link = rest.split(')').next().expect("link target");
            assert!(
                source.join(link).is_file(),
                "{name} links missing reference {link}"
            );
            assert!(!link.contains(".."), "{name} links outside its references");
        }
        assert!(source.join("SKILL.md").is_file());
        assert!(
            tree(&source).keys().all(|rel| !rel.contains('\\')),
            "{name} must use forward-slash payload paths"
        );
    }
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
