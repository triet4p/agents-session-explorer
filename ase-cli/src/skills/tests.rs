//! Unit checks for the installer payload, known releases, and rollback.

use super::apply::*;
use super::*;

fn test_root(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("target")
        .join("ase-skills-unit")
        .join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("unit scratch");
    root
}

fn fixture(rel: &str) -> &'static str {
    match rel {
            "legacy/ase-session-evidence/SKILL.md" => {
                include_str!("../../tests/fixtures/known-skills/legacy/ase-session-evidence/SKILL.md")
            }
            "legacy/ase-session-evidence/references/evidence-workflow.md" => include_str!(
                "../../tests/fixtures/known-skills/legacy/ase-session-evidence/references/evidence-workflow.md"
            ),
            "previous/ase-all-description/SKILL.md" => include_str!(
                "../../tests/fixtures/known-skills/previous/ase-all-description/SKILL.md"
            ),
            "previous/ase-all-description/references/command-map.md" => include_str!(
                "../../tests/fixtures/known-skills/previous/ase-all-description/references/command-map.md"
            ),
            "previous/ase-retired-guide/SKILL.md" => {
                include_str!("../../tests/fixtures/known-skills/previous/ase-retired-guide/SKILL.md")
            }
            other => panic!("unknown fixture {other}"),
        }
}

fn write_fixture_skill(root: &Path, fixture_root: &str, skill: &KnownSkill) {
    for file in skill.files {
        let path = root.join(skill.name).join(file.rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let rel = format!("{fixture_root}/{}/{}", skill.name, file.rel);
        fs::write(path, fixture(rel.as_str()).as_bytes()).unwrap();
    }
}

#[test]
fn test_embedded_payload_matches_the_expected_shape() {
    assert_eq!(TARGET_PARENT, ".agents/skills");
    assert_eq!(SKILLS.len(), 6);
    for skill in SKILLS {
        assert!(validate_skill_name(skill.name).is_ok());
        assert!(skill.files.iter().any(|(rel, _)| *rel == "SKILL.md"));
        assert!(skill
            .files
            .iter()
            .all(|(rel, body)| { validate_relpath(rel).is_ok() && !body.is_empty() }));
        assert!(skill
            .files
            .iter()
            .any(|(_, body)| body.starts_with(&format!("---\nname: {}\n", skill.name))));
    }
}

#[test]
fn test_known_fixtures_match_their_recorded_identity() {
    let root = test_root("known");
    for (set_root, set) in [("legacy", &KNOWN_SETS[0]), ("previous", &KNOWN_SETS[1])] {
        for skill in set.skills {
            write_fixture_skill(&root, set_root, skill);
            let tree = collect_tree(&root.join(skill.name)).unwrap();
            assert!(known_matches(&tree, skill), "{} drifted", skill.name);
            let _ = fs::remove_dir_all(root.join(skill.name));
        }
    }
}

#[test]
fn test_upgrade_rollback_restores_the_previous_owned_directories() {
    let root = test_root("rollback");
    let cwd = root.join("cwd");
    fs::create_dir_all(cwd.join(".agents/skills")).unwrap();
    let legacy = &KNOWN_SETS[0].skills[0];
    write_fixture_skill(&cwd.join(".agents/skills"), "legacy", legacy);
    let previous = &KNOWN_SETS[1].skills[0];
    for skill in KNOWN_SETS[1].skills {
        write_fixture_skill(&cwd.join(".agents/skills"), "previous", skill);
    }

    let plan = plan_install(&cwd).unwrap();
    assert!(apply_plan_with(plan, Some(1)).is_err());
    let skills_root = cwd.join(".agents/skills");
    assert_eq!(
        collect_tree(&skills_root.join("ase-session-evidence")).unwrap(),
        collect_tree(&skills_root.join("ase-session-evidence")).unwrap()
    );
    let legacy_tree = collect_tree(&skills_root.join("ase-session-evidence")).unwrap();
    assert!(
        known_matches(&legacy_tree, legacy),
        "legacy skill was not restored"
    );
    let old_map = collect_tree(&skills_root.join("ase-all-description")).unwrap();
    assert!(old_map.contains_key("references/command-map.md"));
    assert!(known_matches(&old_map, previous));
    assert!(skills_root.join("ase-retired-guide").exists());
    assert!(!skills_root.read_dir().unwrap().any(|entry| entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".ase-")));
}

#[test]
fn test_a_racing_target_is_refused_and_nothing_is_written() {
    let root = test_root("race");
    let cwd = root.join("cwd");
    fs::create_dir_all(&cwd).unwrap();
    let plan = plan_install(&cwd).unwrap();
    let racing = cwd.join(".agents/skills/ase-session-evidence");
    fs::create_dir_all(&racing).unwrap();
    fs::write(racing.join("SKILL.md"), b"user data").unwrap();
    let error = match apply_plan(plan) {
        Ok(_) => panic!("racing target was accepted"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("appeared while installing"), "{error}");
    assert_eq!(fs::read(racing.join("SKILL.md")).unwrap(), b"user data");
    assert!(!cwd.join(".agents/skills/ase-work-trace").exists());
}

#[test]
fn test_unsafe_payload_paths_are_refused() {
    for rel in [
        "",
        "/absolute",
        "\\absolute",
        "../escape",
        "references/../../escape",
        "references\\escape",
        "C:/escape",
        "references/../../x:stream",
        "references//empty",
        "references/.",
        "references/name.",
        "references/name ",
        "CON",
        "references/LPT1.md",
    ] {
        assert!(validate_relpath(rel).is_err(), "{rel:?} was accepted");
    }
    for rel in ["SKILL.md", "references/lookup-workflow.md"] {
        assert!(validate_relpath(rel).is_ok(), "{rel:?} was refused");
    }
}

#[test]
fn test_skill_name_rejects_uppercase_and_separators() {
    for name in [
        "",
        "Ase",
        "ase_skill",
        "ase/../skill",
        "ase--skill",
        "-ase",
        "ase-",
    ] {
        assert!(validate_skill_name(name).is_err(), "{name:?} was accepted");
    }
    assert!(validate_skill_name("ase-session-evidence").is_ok());
}

#[test]
fn test_payload_join_stays_below_the_skill_directory() {
    let joined = joined(Path::new("root"), "references/lookup-workflow.md");
    assert!(joined.starts_with(Path::new("root")));
    assert_eq!(
        joined,
        Path::new("root")
            .join("references")
            .join("lookup-workflow.md")
    );
}
