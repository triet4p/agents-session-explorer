//! Parent-session delegation over synthetic fixtures: exact id matching inside
//! one provider namespace, lexical full-path matching, and explicit
//! abstention when a path is relative, ambiguous or outside the indexed scope.
//!
//! Every journal is synthetic and lives under the test scratch root. The
//! fixture embeds absolute paths only so the rule can be exercised; no real
//! session, profile or index is touched.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ase");

fn scratch_root(label: &str) -> PathBuf {
    let base = match option_env!("CARGO_TARGET_TMPDIR") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target"),
    };
    let root = base
        .join("ase-delegation-paths")
        .join(format!("{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    root
}

struct Fixture {
    root: PathBuf,
    fixture_dir: PathBuf,
    index: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Fixture {
        let root = scratch_root(label);
        fs::create_dir_all(&root).expect("scratch root");
        let fixture_dir = root.join("fx");
        let index = fixture_dir.join("ase.index");
        Fixture {
            root,
            fixture_dir,
            index,
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(BIN)
            .args(args)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .output()
            .expect("run ase")
    }

    fn path(&self, value: &Path) -> String {
        value.to_string_lossy().into_owned()
    }

    fn write_index(&self) {
        let fixture = self.path(&self.fixture_dir);
        let omp = self.path(&self.fixture_dir.join("omp"));
        let codex = self.path(&self.fixture_dir.join("codex"));
        let output = self.run(&["fixture-delegation", "--out", &fixture]);
        assert!(
            output.status.success(),
            "fixture-delegation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = self.run(&[
            "index",
            "--index",
            &self.path(&self.index),
            "--omp-root",
            &omp,
            "--codex-root",
            &codex,
            "--layer",
            "all",
            "--json",
        ]);
        assert!(
            output.status.success(),
            "index failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("json output")
    }

    fn audit(&self) -> Value {
        self.json(&[
            "audit",
            "delegation",
            "--index",
            &self.path(&self.index),
            "--json",
        ])
    }

    fn resolve(&self, id: &str) -> Value {
        let subject = format!("session:{id}");
        self.json(&[
            "resolve",
            &subject,
            "--index",
            &self.path(&self.index),
            "--json",
        ])
    }
}

fn edge<'a>(audit: &'a Value, from_suffix: &str) -> &'a Value {
    audit["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .find(|edge| {
            edge["from"]["path"]
                .as_str()
                .unwrap_or("")
                .replace('\\', "/")
                .ends_with(from_suffix)
        })
        .unwrap_or_else(|| panic!("edge from {from_suffix} not found in {}", audit["edges"]))
}

fn relation<'a>(resolved: &'a Value, kind: &str) -> Option<&'a Value> {
    resolved["relations"]
        .as_array()?
        .iter()
        .find(|relation| relation["kind"] == kind)
}

fn edge_status(edge: &Value) -> &str {
    edge["status"].as_str().unwrap_or("")
}

fn write_project_journal(path: &Path, id: &str, parent: Option<&str>) {
    let parent_field = parent
        .map(|value| format!(",\"parentSession\":\"{value}\""))
        .unwrap_or_default();
    let content = format!(
        "{{\"type\":\"session\",\"version\":3,\"id\":\"{id}\",\"timestamp\":\"2026-11-29T01:02:03.000Z\",\"cwd\":\"C:\\\\SYNTHETIC\\\\resolve-project\",\"title\":\"synthetic resolve project\"{parent_field}}}\n\
         {{\"type\":\"message\",\"id\":\"{id}-e1\",\"parentId\":null,\"timestamp\":\"2026-11-29T01:02:03.000Z\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"synthetic project journal\"}}]}}}}\n"
    );
    fs::create_dir_all(path.parent().expect("journal parent")).expect("journal directory");
    fs::write(path, content).expect("write journal");
}

fn index_roots(fixture: &Fixture, label: &str, roots: &[PathBuf]) -> PathBuf {
    let index = fixture.fixture_dir.join(format!("{label}.ase.index"));
    let codex = fixture.fixture_dir.join("codex");
    fs::create_dir_all(&codex).expect("codex root");
    let mut args: Vec<String> = vec![
        "index".into(),
        "--index".into(),
        fixture.path(&index),
    ];
    for root in roots {
        args.push("--omp-root".into());
        args.push(fixture.path(root));
    }
    args.push("--codex-root".into());
    args.push(fixture.path(&codex));
    args.extend(["--layer".into(), "all".into(), "--json".into()]);
    let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
    let output = fixture.run(&refs);
    assert!(
        output.status.success(),
        "index failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    index
}

fn resolve_at(fixture: &Fixture, index: &Path, id: &str) -> Value {
    let target = format!("session:{id}");
    fixture.json(&[
        "resolve",
        &target,
        "--index",
        &fixture.path(index),
        "--json",
    ])
}

#[test]
fn delegation_matches_full_paths_and_abstains_explicitly() {
    let fixture = Fixture::new("audit");
    fixture.write_index();
    let audit = fixture.audit();

    assert_eq!(audit["rule"]["version"], "delegation-v2");
    assert_eq!(audit["source"]["transcript_read"], false);
    assert_eq!(audit["source"]["project_scope"]["status"], "classified");

    let absolute = edge(&audit, "paths/del-path-parent/del-child-abs.jsonl");
    assert_eq!(edge_status(absolute), "linked");
    assert_eq!(absolute["basis"], "file_path");
    assert_eq!(absolute["declaration"]["target_form"], "file_path");
    assert_eq!(absolute["target"]["id"], "path-parent-id");
    assert_eq!(absolute["cross_project"], false);
    assert_eq!(absolute["evidence"]["evidence_scope"], "indexed_only");
    assert!(absolute["evidence"]["target_span"].is_string());
    assert!(absolute.get("locator").is_none());

    let dotdot = edge(&audit, "paths/del-path-parent/del-child-dotdot.jsonl");
    assert_eq!(edge_status(dotdot), "linked");
    assert_eq!(dotdot["target"]["id"], "path-parent-id");

    let relative = edge(&audit, "del-child-relative.jsonl");
    assert_eq!(edge_status(relative), "unlinked_unsupported");
    assert_eq!(relative["declaration"]["unsupported_reason"], "relative_path");
    assert!(relative["target"].is_null());

    let drive_relative = edge(&audit, "del-child-drive-relative.jsonl");
    assert_eq!(edge_status(drive_relative), "unlinked_unsupported");
    assert_eq!(
        drive_relative["declaration"]["unsupported_reason"],
        "drive_relative_path"
    );

    let verbatim = edge(&audit, "del-child-verbatim.jsonl");
    assert_eq!(edge_status(verbatim), "unlinked_unsupported");
    assert_eq!(
        verbatim["declaration"]["unsupported_reason"],
        "verbatim_path_prefix"
    );

    let unc = edge(&audit, "del-child-unc.jsonl");
    assert_eq!(edge_status(unc), "unlinked_absent");

    let self_edge = edge(&audit, "del-child-self.jsonl");
    assert_eq!(edge_status(self_edge), "unlinked_self");
    assert!(self_edge["target"].is_null());

    let basename = edge(&audit, "del-child-basename.jsonl");
    assert_eq!(edge_status(basename), "unlinked_absent");
    assert!(basename["candidates"].as_array().unwrap().is_empty());

    let collision = edge(&audit, "del-child-collision.jsonl");
    assert_eq!(edge_status(collision), "linked");
    assert_eq!(
        collision["target"]["id"], "collision-parent",
        "a complete path selects its own file, not a same-basename sibling"
    );

    let uuid = edge(&audit, "uuid-b/del-child-uuid.jsonl");
    assert_eq!(edge_status(uuid), "unlinked_absent");

    let cross = edge(&audit, "cross-b/del-cross-child.jsonl");
    assert_eq!(edge_status(cross), "linked");
    assert_eq!(cross["target"]["id"], "cross-parent-id");
    assert_eq!(cross["cross_project"], true);

    let outside = edge(&audit, "scope/del-scope-child.jsonl");
    assert_eq!(edge_status(outside), "unlinked_absent");
    assert!(outside["target"].is_null());
    for candidate in outside["candidates"].as_array().unwrap() {
        assert!(
            !candidate["path"]
                .as_str()
                .unwrap_or("")
                .contains("outside"),
            "an out-of-scope parent must never become a candidate"
        );
    }

    let namespaced = edge(&audit, "unique/del-child-unique.jsonl");
    assert_eq!(edge_status(namespaced), "linked");
    assert_eq!(namespaced["target"]["id"], "del-parent-unique");
    assert_eq!(namespaced["target"]["provider"], "omp");

    let ambiguous = edge(&audit, "ambiguous/del-child-ambiguous.jsonl");
    assert_eq!(edge_status(ambiguous), "unlinked_ambiguous");
    assert_eq!(ambiguous["candidates"].as_array().unwrap().len(), 2);

    let derived = edge(&audit, "path/2026-01-01_abcdefghijklmnopqrstuvwxyz1234/del-path-child.jsonl");
    assert_eq!(edge_status(derived), "linked");
    assert_eq!(derived["declaration"]["observation"], "path_derived");

    assert_eq!(audit["counts"]["unlinked_unsupported"], 3);
    assert_eq!(audit["counts"]["unsupported_targets"], 3);
    assert_eq!(audit["counts"]["unlinked_ambiguous"], 1);
}

#[test]
fn resolve_session_returns_both_directions_and_verified_headers() {
    let fixture = Fixture::new("resolve");
    fixture.write_index();

    let child = fixture.resolve("path-child-abs");
    assert_eq!(child["delegation"]["rule"]["version"], "delegation-v2");
    assert_eq!(child["delegation"]["project_scope"]["status"], "classified");
    let parent = relation(&child, "parent_session").expect("parent relation");
    assert_eq!(parent["target"], "path-parent-id");
    assert_eq!(parent["basis"], "windows_drive");
    assert_eq!(parent["declaration"]["target_form"], "file_path");
    assert_eq!(parent["evidence"].as_array().unwrap().len(), 2);
    for item in parent["evidence"].as_array().unwrap() {
        assert_eq!(item["span_verified"], true, "both headers reopen");
    }
    assert_eq!(parent["target_session"]["span_verified"], true);
    assert!(parent["target_session"]["locator"]["span"].is_string());
    assert!(parent["target_session"]["locator"]["generation"].is_string());

    let reverse = fixture.resolve("path-parent-id");
    let children = reverse["relations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|relation| relation["kind"] == "child_session")
        .collect::<Vec<_>>();
    assert_eq!(children.len(), 2, "both linked path children are reversed");
    let mut child_targets = children
        .iter()
        .map(|relation| relation["target"].as_str().unwrap_or("").to_string())
        .collect::<Vec<_>>();
    child_targets.sort();
    assert_eq!(child_targets, ["path-child-abs", "path-child-dotdot"]);
    for child in &children {
        assert_eq!(child["basis"], "windows_drive");
        assert!(child["parent_session"]["locator"]["span"].is_string());
    }

    let cross = fixture.resolve("cross-parent-id");
    let cross_child = relation(&cross, "child_session").expect("cross-project child");
    assert_eq!(cross_child["target"], "cross-child");
    assert_eq!(cross_child["cross_project"], true);

    let relative = fixture.resolve("path-child-relative");
    let unsupported = relation(&relative, "unsupported_parent").expect("unsupported parent");
    assert_eq!(unsupported["declaration"]["target_form"], "unsupported_path");
    assert!(unsupported["target_session"].is_null());
    assert!(unsupported["candidates"].as_array().unwrap().is_empty());
    assert!(relation(&relative, "child_session").is_none());

    let self_edge = fixture.resolve("path-child-self");
    assert!(relation(&self_edge, "self_parent").is_some());
    assert!(relation(&self_edge, "parent_session").is_none());
    assert!(relation(&self_edge, "child_session").is_none());

    let basename = fixture.resolve("path-child-basename");
    let unresolved = relation(&basename, "unresolved_parent").expect("unresolved parent");
    assert!(unresolved["target_session"].is_null());
    assert!(relation(&basename, "parent_session").is_none());

    let ambiguous = fixture.resolve("del-child-ambiguous");
    let ambiguous_parent = relation(&ambiguous, "ambiguous_parent").expect("ambiguous parent");
    assert_eq!(ambiguous_parent["candidates"].as_array().unwrap().len(), 2);
    assert!(ambiguous_parent["target_session"].is_null());
    assert!(relation(&ambiguous, "parent_session").is_none());

    let outside = fixture.resolve("scope-child");
    let outside_parent = relation(&outside, "unresolved_parent").expect("unresolved parent");
    assert!(outside_parent["target_session"].is_null());
}

#[test]
fn edited_header_reports_unverified_evidence_without_a_locator() {
    let fixture = Fixture::new("edited");
    fixture.write_index();
    let child_file = fixture
        .fixture_dir
        .join("omp")
        .join("paths")
        .join("del-path-parent")
        .join("del-child-dotdot.jsonl");
    let original = fs::read_to_string(&child_file).expect("read child");
    let edited = original.replacen("\"version\":3", "\"version\":4", 1);
    assert_ne!(original, edited, "header edit must change a byte");
    fs::write(&child_file, edited).expect("write edited child");

    let resolved = fixture.resolve("path-child-dotdot");
    let parent = relation(&resolved, "parent_session").expect("parent relation");
    let declaration = parent["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["role"] == "declaration")
        .expect("declaration evidence");
    assert_eq!(declaration["span_verified"], false);
    assert!(
        parent["target_session"]["locator"].is_null(),
        "an unverified declaration removes the target locator"
    );
    assert_eq!(parent["target_session"]["span_verified"], false);
}

#[test]
fn missing_target_header_reports_unverified_evidence_without_a_locator() {
    let fixture = Fixture::new("missing");
    fixture.write_index();
    let parent_file = fixture
        .fixture_dir
        .join("omp")
        .join("paths")
        .join("del-path-parent.jsonl");
    fs::remove_file(&parent_file).expect("remove indexed parent");

    let resolved = fixture.resolve("path-child-abs");
    let parent = relation(&resolved, "parent_session").expect("parent relation");
    let declaration = parent["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["role"] == "declaration")
        .expect("declaration evidence");
    assert_eq!(declaration["span_verified"], true);
    assert!(
        parent["target_session"]["header_span"].is_string(),
        "the indexed header address is still reported"
    );
    assert_eq!(parent["target_session"]["span_verified"], false);
    assert!(
        parent["target_session"]["locator"].is_null(),
        "an unreadable target header removes the locator"
    );
    assert_eq!(parent["target"], "path-parent-id");
}

#[test]
fn resolve_project_labels_follow_the_indexed_root_scope() {
    let fixture = Fixture::new("project-labels");
    let pairs = [
        (
            fixture.root.join("one").join("proj"),
            "one-parent",
            "one-child",
        ),
        (
            fixture.root.join("two").join("proj"),
            "two-parent",
            "two-child",
        ),
    ];
    for (root, parent_id, child_id) in &pairs {
        write_project_journal(&root.join("parent.jsonl"), parent_id, None);
        write_project_journal(&root.join("child.jsonl"), child_id, Some(parent_id));
    }
    let roots = pairs.iter().map(|pair| pair.0.clone()).collect::<Vec<_>>();
    let direct_index = index_roots(&fixture, "direct", &roots);
    let first = fixture.path(&pairs[0].0);
    let second = fixture.path(&pairs[1].0);
    assert_ne!(first, second, "same-basename roots must stay distinct");
    for (child_id, expected) in [("one-child", &first), ("two-child", &second)] {
        let resolved = resolve_at(&fixture, &direct_index, child_id);
        let parent = relation(&resolved, "parent_session").expect("parent relation");
        assert_eq!(
            parent["target_session"]["project"].as_str(),
            Some(expected.as_str()),
            "a direct root already names the project"
        );
        assert_eq!(
            parent["candidates"][0]["project"].as_str(),
            Some(expected.as_str())
        );
        assert_eq!(parent["cross_project"], false);
        assert_eq!(parent["link_status"], "linked");
    }

    let hub = fixture.root.join("hub");
    write_project_journal(&hub.join("alpha").join("parent.jsonl"), "alpha-parent", None);
    write_project_journal(
        &hub.join("alpha").join("child.jsonl"),
        "alpha-child",
        Some("alpha-parent"),
    );
    write_project_journal(&hub.join("beta").join("parent.jsonl"), "beta-parent", None);
    write_project_journal(
        &hub.join("beta").join("cross.jsonl"),
        "beta-cross",
        Some("alpha-parent"),
    );
    let collection_index = index_roots(&fixture, "collection", &[hub.clone()]);
    let hub_path = fixture.path(&hub);
    let alpha = format!("{hub_path}/alpha");
    let beta = format!("{hub_path}/beta");
    assert_ne!(alpha, beta, "collection projects stay distinct");

    let same_project = resolve_at(&fixture, &collection_index, "alpha-child");
    let parent = relation(&same_project, "parent_session").expect("parent relation");
    assert_eq!(parent["target_session"]["project"].as_str(), Some(alpha.as_str()));
    assert_eq!(parent["candidates"][0]["project"].as_str(), Some(alpha.as_str()));
    assert_eq!(parent["cross_project"], false);

    let cross_project = resolve_at(&fixture, &collection_index, "beta-cross");
    let parent = relation(&cross_project, "parent_session").expect("parent relation");
    assert_eq!(parent["target_session"]["project"].as_str(), Some(alpha.as_str()));
    assert_eq!(parent["candidates"][0]["project"].as_str(), Some(alpha.as_str()));
    assert_eq!(parent["cross_project"], true);
}
