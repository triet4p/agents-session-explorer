//! Multi-root index selection: explicit-only sources, dedupe, rejection and
//! publication metadata for repeatable `--omp-root` trees.
//!
//! Every journal below is synthetic and lives under the test scratch root.
//! Canary environment and home roots prove that explicit selection never
//! reaches a provider root the caller did not name.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ase");
const CANARY: &str = "CANARY";

fn scratch_root(label: &str) -> PathBuf {
    let base = match option_env!("CARGO_TARGET_TMPDIR") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("target"),
    };
    let root = base
        .join("ase-index-roots")
        .join(format!("{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    root
}

fn omp_session(id: &str, token: &str) -> String {
    format!(
        "{}\n{}\n",
        json!({
            "type": "session",
            "version": 3,
            "id": id,
            "timestamp": "2026-04-05T06:07:08.000Z",
            "cwd": "C:/SYNTHETIC/roots",
            "title": "synthetic roots"
        }),
        json!({
            "type": "message",
            "id": format!("{id}-m1"),
            "parentId": null,
            "timestamp": "2026-04-05T06:07:09.000Z",
            "message": {
                "role": "user",
                "content": [{"type": "text", "text": token}]
            }
        })
    )
}

fn codex_session(id: &str, token: &str) -> String {
    format!(
        "{}\n{}\n",
        json!({
            "timestamp": "2026-04-05T06:07:08.000Z",
            "ordinal": 0,
            "type": "session_meta",
            "payload": {"id": id, "cwd": "C:/SYNTHETIC/roots"}
        }),
        json!({
            "timestamp": "2026-04-05T06:07:09.000Z",
            "ordinal": 1,
            "type": "event_msg",
            "payload": {"type": "user_message", "message": token}
        })
    )
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(label: &str) -> Fixture {
        let root = scratch_root(label);
        let fixture = Fixture { root };
        fixture.write(
            "root-a/project-one/one.jsonl",
            &omp_session("fx-a-one", "ROOT ALPHA TOKEN"),
        );
        fixture.write(
            "root-a/project-one/extra.jsonl",
            &omp_session("fx-a-extra", "ROOT ALPHA EXTRA"),
        );
        fixture.write("root-a/notes.txt", "SYNTHETIC unsupported suffix");
        fixture.write(
            "root-b/project-two/one.jsonl",
            &omp_session("fx-b-one", "ROOT BETA TOKEN"),
        );
        fixture.write(
            "root-b/project-two/deep/two.jsonl",
            &omp_session("fx-b-two", "ROOT BETA DEEP"),
        );
        let codex = codex_session("fx-c-one", "CODEX ONE TOKEN");
        fixture.write("codex/codex-one.jsonl", &codex);
        let compressed = zstd::stream::encode_all(std::io::Cursor::new(codex.as_bytes()), 3)
            .expect("zstd fixture");
        fs::write(fixture.path("codex/codex-one.jsonl.zst"), compressed)
            .expect("write zstd fixture");
        fixture.write(
            "canary-omp/canary.jsonl",
            &omp_session("canary-omp", &format!("{CANARY} OMP TOKEN")),
        );
        fixture.write(
            "canary-codex/canary.jsonl",
            &codex_session("canary-codex", &format!("{CANARY} CODEX TOKEN")),
        );
        fixture.write(
            "home/.omp/agent/sessions/home-omp.jsonl",
            &omp_session("canary-home-omp", &format!("{CANARY} HOME OMP TOKEN")),
        );
        fixture.write(
            "home/.codex/sessions/home-codex.jsonl",
            &codex_session("canary-home-codex", &format!("{CANARY} HOME CODEX TOKEN")),
        );
        fs::create_dir_all(fixture.path("empty")).expect("empty root");
        fs::create_dir_all(fixture.path("cwd")).expect("cwd");
        fixture
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.path(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("fixture parent");
        }
        fs::write(path, content).expect("fixture write");
    }

    fn base_command(&self, args: &[String]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .current_dir(self.path("cwd"))
            .env("HOME", self.path("home"))
            .env("USERPROFILE", self.path("home"))
            .env("APPDATA", self.path("home"))
            .env("LOCALAPPDATA", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("home"))
            .env_remove("OPENAI_API_KEY")
            .env_remove("GEMINI_API_KEY")
            .stdin(Stdio::null());
        command
    }

    fn command(&self, args: &[String]) -> Command {
        let mut command = self.base_command(args);
        command
            .env("ASE_OMP_ROOT", self.path("canary-omp"))
            .env("ASE_CODEX_ROOT", self.path("canary-codex"));
        command
    }

    fn command_without_env_roots(&self, args: &[String]) -> Command {
        let mut command = self.base_command(args);
        command
            .env_remove("ASE_OMP_ROOT")
            .env_remove("ASE_CODEX_ROOT");
        command
    }

    fn run(&self, args: &[String]) -> Output {
        self.command(args)
            .output()
            .expect("ase subprocess must start")
    }

    fn run_without_env_roots(&self, args: &[String]) -> Output {
        self.command_without_env_roots(args)
            .output()
            .expect("ase subprocess must start")
    }

    fn run_ok(&self, args: &[String]) -> Output {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "ase {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    fn run_json(&self, args: &[String]) -> Value {
        let output = self.run_ok(args);
        serde_json::from_slice(&output.stdout).expect("index JSON")
    }

    fn index_args(&self, roots: &[&Path], codex: Option<&Path>, index: &Path, layer: &str) -> Vec<String> {
        let mut args = vec![
            "index".to_string(),
            "--layer".to_string(),
            layer.to_string(),
            "--index".to_string(),
            index.to_string_lossy().into_owned(),
        ];
        for root in roots {
            args.push("--omp-root".to_string());
            args.push(root.to_string_lossy().into_owned());
        }
        if let Some(codex) = codex {
            args.push("--codex-root".to_string());
            args.push(codex.to_string_lossy().into_owned());
        }
        args.push("--json".to_string());
        args
    }

    fn publish(&self, roots: &[&Path], codex: Option<&Path>, index: &Path) -> Value {
        let args = self.index_args(roots, codex, index, "all");
        self.run_json(&args)
    }

    fn manifest(&self, index: &Path) -> Value {
        let sidecar = PathBuf::from(format!("{}.pub.json", index.display()));
        let pointer: Value = serde_json::from_slice(
            &fs::read(&sidecar).expect("publication sidecar"),
        )
        .expect("pointer JSON");
        let base = index.parent().expect("index parent");
        let manifest_path = base.join(pointer["manifest"]["path"].as_str().expect("manifest path"));
        serde_json::from_slice(&fs::read(manifest_path).expect("manifest"))
            .expect("manifest JSON")
    }

    fn address(&self, index: &Path) -> ase_index::Index {
        let sidecar = PathBuf::from(format!("{}.pub.json", index.display()));
        let pointer: Value = serde_json::from_slice(
            &fs::read(&sidecar).expect("publication sidecar"),
        )
        .expect("pointer JSON");
        let base = index.parent().expect("index parent");
        let address =
            base.join(pointer["address"]["path"].as_str().expect("address path"));
        ase_index::Index::open(&address).expect("pinned address")
    }

    fn address_paths(&self, index: &Path) -> Vec<String> {
        let index = self.address(index);
        (0..index.file_count)
            .map(|id| {
                index
                    .file(id)
                    .expect("address file")
                    .path()
                    .to_string()
            })
            .collect()
    }

    fn search_count(&self, index: &Path, query: &str) -> u64 {
        let args = vec![
            "search".to_string(),
            query.to_string(),
            "--index".to_string(),
            index.to_string_lossy().into_owned(),
            "--json".to_string(),
        ];
        let value = self.run_json(&args);
        value["count"].as_u64().expect("search count")
    }
}

fn failure(output: &Output, needle: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "command unexpectedly succeeded: {stderr}");
    assert!(
        stderr.contains(needle),
        "stderr missed {needle:?}: {stderr}"
    );
}

fn source_files(value: &Value) -> Vec<u64> {
    value["sources"]
        .as_array()
        .expect("sources array")
        .iter()
        .map(|source| source["files"].as_u64().expect("files"))
        .collect()
}

#[test]
fn two_explicit_roots_merge_once_without_canaries() {
    let fixture = Fixture::new("merge");
    let (a, b, codex) = (
        fixture.path("root-a"),
        fixture.path("root-b"),
        fixture.path("codex"),
    );
    let index = fixture.path("merge.index");
    let value = fixture.publish(&[&a, &b], Some(&codex), &index);
    assert_eq!(value["files"].as_u64(), Some(6), "{value}");
    assert_eq!(value["omp_files"].as_u64(), Some(4));
    assert_eq!(value["codex_files"].as_u64(), Some(2));
    assert_eq!(value["source_selection"], "explicit");
    assert_eq!(source_files(&value), vec![2, 2, 2]);
    assert_eq!(value["duplicates_removed"].as_u64(), Some(0));
    assert_eq!(value["skipped_reparse"].as_u64(), Some(0));

    let paths = fixture.address_paths(&index);
    assert_eq!(paths.len(), 6);
    assert!(paths.iter().all(|path| !path.contains("canary")
        && !path.contains("home")
        && !path.ends_with("notes.txt")));
    let basenames = paths
        .iter()
        .filter(|path| path.ends_with("/one.jsonl") || path.ends_with("\\one.jsonl"))
        .count();
    assert_eq!(basenames, 2, "same basename in two projects was collapsed: {paths:?}");
    let mut unique = paths.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), paths.len(), "manifest repeated a file: {paths:?}");
    assert_eq!(
        fixture.manifest(&index)["sources"]
            .as_array()
            .expect("manifest sources")
            .len(),
        3
    );
    assert_eq!(fixture.search_count(&index, CANARY), 0);
}

#[test]
fn reversed_root_order_selects_the_same_files() {
    let fixture = Fixture::new("order");
    let (a, b, codex) = (
        fixture.path("root-a"),
        fixture.path("root-b"),
        fixture.path("codex"),
    );
    let first = fixture.path("first.index");
    let second = fixture.path("second.index");
    fixture.publish(&[&a, &b], Some(&codex), &first);
    fixture.publish(&[&b, &a], Some(&codex), &second);
    assert_eq!(fixture.address_paths(&first), fixture.address_paths(&second));
    let one = fixture.manifest(&first);
    let two = fixture.manifest(&second);
    assert_eq!(one["files"], two["files"]);
    assert_eq!(one["counts"], two["counts"]);
}

#[test]
fn explicit_one_provider_does_not_read_the_other_environment_root() {
    let fixture = Fixture::new("isolation");
    let a = fixture.path("root-a");
    let codex = fixture.path("codex");
    let omp_only = fixture.path("omp-only.index");
    let value = fixture.publish(&[&a], None, &omp_only);
    assert_eq!(value["files"].as_u64(), Some(2), "{value}");
    assert_eq!(value["codex_files"].as_u64(), Some(0));
    assert_eq!(value["source_selection"], "explicit");
    assert_eq!(value["sources"].as_array().expect("sources").len(), 1);
    assert_eq!(fixture.search_count(&omp_only, CANARY), 0);
    assert!(fixture
        .address_paths(&omp_only)
        .iter()
        .all(|path| !path.contains("canary")));

    let codex_only = fixture.path("codex-only.index");
    let value = fixture.publish(&[], Some(&codex), &codex_only);
    assert_eq!(value["files"].as_u64(), Some(2));
    assert_eq!(value["omp_files"].as_u64(), Some(0));
    assert_eq!(value["sources"].as_array().expect("sources").len(), 1);
    assert_eq!(fixture.search_count(&codex_only, CANARY), 0);
}

#[test]
fn no_source_flag_keeps_and_reports_environment_roots() {
    let fixture = Fixture::new("environment");
    let index = fixture.path("environment.index");
    let args = fixture.index_args(&[], None, &index, "all");
    let value = fixture
        .command(&args)
        .output()
        .map(|output| {
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            serde_json::from_slice::<Value>(&output.stdout).expect("index JSON")
        })
        .expect("ase subprocess");
    assert_eq!(value["source_selection"], "environment");
    assert_eq!(value["files"].as_u64(), Some(2));
    let roots: Vec<&str> = value["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .map(|source| source["root"].as_str().expect("root"))
        .collect();
    assert_eq!(roots.len(), 2);
    assert!(roots[0].ends_with("canary-omp"), "{roots:?}");
    assert!(roots[1].ends_with("canary-codex"), "{roots:?}");
    assert!(fixture.search_count(&index, CANARY) >= 2);

    let home_index = fixture.path("home.index");
    let args = fixture.index_args(&[], None, &home_index, "all");
    let output = fixture.run_without_env_roots(&args);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let value: Value = serde_json::from_slice(&output.stdout).expect("home index JSON");
    let roots: Vec<&str> = value["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .map(|source| source["root"].as_str().expect("root"))
        .collect();
    assert!(roots[0].ends_with(".omp/agent/sessions") || roots[0].ends_with(r".omp\agent\sessions"), "{roots:?}");
    assert!(roots[1].ends_with(".codex/sessions") || roots[1].ends_with(r".codex\sessions"), "{roots:?}");
    assert_eq!(value["files"].as_u64(), Some(2));
}

#[test]
fn repeated_codex_root_is_refused() {
    let fixture = Fixture::new("codex-repeat");
    let a = fixture.path("root-a");
    let b = fixture.path("root-b");
    let index = fixture.path("repeat.index");
    let mut args = fixture.index_args(&[], None, &index, "all");
    args.push("--codex-root".to_string());
    args.push(a.to_string_lossy().into_owned());
    args.push("--codex-root".to_string());
    args.push(b.to_string_lossy().into_owned());
    let output = fixture.run(&args);
    failure(&output, "--codex-root accepts one directory");
    assert!(!fixture.path("repeat.index.pub.json").exists());
}

#[test]
fn source_flags_without_values_are_refused() {
    let fixture = Fixture::new("flag-value");
    for flag in ["--omp-root", "--codex-root"] {
        let args = vec![
            "index".to_string(),
            "--layer".to_string(),
            "all".to_string(),
            flag.to_string(),
        ];
        failure(&fixture.run(&args), &format!("{flag} needs a value"));
    }
}

#[test]
fn invalid_explicit_roots_are_refused_before_publication() {
    let fixture = Fixture::new("invalid");
    let index = fixture.path("invalid.index");
    let missing = fixture.path("root-missing");
    let args = fixture.index_args(&[&missing], None, &index, "all");
    failure(&fixture.run(&args), "source root missing");
    assert!(!fixture.path("invalid.index.pub.json").exists());
    assert!(!index.exists());

    let file_root = fixture.path("root-a/project-one/one.jsonl");
    let args = fixture.index_args(&[&file_root], None, &index, "all");
    failure(&fixture.run(&args), "is not a directory");
    assert!(!index.exists());
}

#[test]
fn failed_rebuild_keeps_the_active_generation_and_file_set() {
    let fixture = Fixture::new("rebuild");
    let a = fixture.path("root-a");
    let b = fixture.path("root-b");
    let codex = fixture.path("codex");
    let index = fixture.path("stable.index");
    fixture.publish(&[&a, &b], Some(&codex), &index);
    let before: Value = serde_json::from_slice(
        &fs::read(fixture.path("stable.index.pub.json")).expect("pointer"),
    )
    .expect("pointer JSON");
    let generation = before["generation"].clone();

    let missing = fixture.path("root-missing");
    let args = fixture.index_args(&[&missing], None, &index, "all");
    failure(&fixture.run(&args), "source root missing");

    let after: Value = serde_json::from_slice(
        &fs::read(fixture.path("stable.index.pub.json")).expect("pointer"),
    )
    .expect("pointer JSON");
    assert_eq!(after["generation"], generation);
    assert_eq!(after["counts"]["files"].as_u64(), Some(6));
    assert!(fixture.search_count(&index, "ROOT ALPHA TOKEN") >= 1);
}

#[cfg(windows)]
#[test]
fn overlapping_alias_roots_dedupe_without_dropping_files() {
    let fixture = Fixture::new("overlap");
    let a = fixture.path("root-a");
    let alias = PathBuf::from(a.to_string_lossy().replace('\\', "/").to_uppercase());
    let codex = fixture.path("codex");
    let index = fixture.path("overlap.index");
    let value = fixture.publish(&[&a, &a, &alias], Some(&codex), &index);
    assert_eq!(value["files"].as_u64(), Some(4), "{value}");
    assert_eq!(source_files(&value), vec![2, 0, 0, 2]);
    assert_eq!(value["duplicates_removed"].as_u64(), Some(4));
    let statuses: Vec<&str> = value["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .map(|source| source["status"].as_str().expect("status"))
        .collect();
    assert_eq!(
        statuses,
        vec!["indexed", "duplicate_only", "duplicate_only", "indexed"]
    );
    assert_eq!(fixture.address_paths(&index).len(), 4);
}

#[test]
fn every_layer_uses_the_same_root_selection() {
    let fixture = Fixture::new("layers");
    let a = fixture.path("root-a");
    let b = fixture.path("root-b");
    let codex = fixture.path("codex");
    let index = fixture.path("layers.index");

    let address_args = fixture.index_args(&[&a, &b], Some(&codex), &index, "address");
    let address = fixture.run_json(&address_args);
    assert_eq!(address["files"].as_u64(), Some(6));
    assert_eq!(address["sources"].as_array().expect("sources").len(), 3);
    assert_eq!(address["source_selection"], "explicit");

    let postings_args = fixture.index_args(&[&a, &b], Some(&codex), &index, "postings");
    let postings = fixture.run_json(&postings_args);
    assert_eq!(postings["publication"]["status"], "ready");
    assert_eq!(postings["sources"].as_array().expect("sources").len(), 3);
    let manifest = fixture.manifest(&index);
    assert_eq!(manifest["sources"].as_array().expect("sources").len(), 3);
    assert_eq!(manifest["sources"], postings["sources"]);

    let all_index = fixture.path("all.index");
    let all = fixture.publish(&[&a, &b], Some(&codex), &all_index);
    assert_eq!(all["sources"], postings["sources"]);
}

#[test]
fn empty_roots_explain_zero_files() {
    let fixture = Fixture::new("empty");
    let empty = fixture.path("empty");
    let index = fixture.path("empty.index");
    let value = fixture.publish(&[&empty], Some(&empty), &index);
    assert_eq!(value["files"].as_u64(), Some(0));
    assert_eq!(value["publication"]["status"], "ready");
    let statuses: Vec<&str> = value["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .map(|source| source["status"].as_str().expect("status"))
        .collect();
    assert_eq!(statuses, vec!["empty", "empty"]);

    let mut text_args = fixture.index_args(&[&empty], Some(&empty), &index, "address");
    text_args.retain(|arg| arg != "--json");
    let output = fixture.run_ok(&text_args);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("no supported journals"), "{text}");
}

#[test]
fn a_file_claimed_by_both_providers_is_refused() {
    let fixture = Fixture::new("two-providers");
    let a = fixture.path("root-a");
    let index = fixture.path("both.index");
    let mut args = fixture.index_args(&[&a], None, &index, "all");
    args.push("--codex-root".to_string());
    args.push(a.to_string_lossy().into_owned());
    failure(&fixture.run(&args), "both an OMP and a Codex root");
    assert!(!fixture.path("both.index.pub.json").exists());
}

#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .status()
        .expect("cmd must start for junction fixture");
    assert!(status.success(), "junction {} -> {} failed", link.display(), target.display());
}

#[cfg(windows)]
#[test]
fn child_junctions_are_skipped_and_junction_roots_are_refused() {
    let fixture = Fixture::new("junction");
    let a = fixture.path("root-a");
    let b = fixture.path("root-b");
    let codex = fixture.path("codex");
    let canary = fixture.path("canary-omp");
    junction(&a.join("project-one").join("loop"), &a);
    junction(&b.join("project-two").join("outside"), &canary);
    junction(&b.join("project-two").join("alias"), &b.join("project-two"));

    let index = fixture.path("junction.index");
    let value = fixture.publish(&[&a, &b], Some(&codex), &index);
    assert_eq!(value["files"].as_u64(), Some(6), "{value}");
    assert_eq!(value["duplicates_removed"].as_u64(), Some(0));
    assert_eq!(value["skipped_reparse"].as_u64(), Some(3));
    assert_eq!(fixture.search_count(&index, CANARY), 0);
    assert!(fixture
        .address_paths(&index)
        .iter()
        .all(|path| !path.contains("canary")
            && !path.contains("loop")
            && !path.contains("alias")));

    let junction_root = fixture.path("junction-root");
    junction(&junction_root, &a);
    let refused = fixture.path("junction-root.index");
    let args = fixture.index_args(&[&junction_root], Some(&codex), &refused, "all");
    failure(&fixture.run(&args), "link/reparse point");
    assert!(!fixture.path("junction-root.index.pub.json").exists());

    let pass_through = fixture.path("pass-through");
    junction(&pass_through, &fixture.root);
    let nested = pass_through.join("root-a");
    let nested_index = fixture.path("nested.index");
    let args = fixture.index_args(&[&nested], Some(&codex), &nested_index, "all");
    failure(&fixture.run(&args), "link/reparse point");
    assert!(!fixture.path("nested.index.pub.json").exists());

    let links_only = fixture.path("links-only");
    fs::create_dir_all(&links_only).expect("links-only root");
    junction(&links_only.join("external"), &canary);
    let only_index = fixture.path("links-only.index");
    let only_empty = fixture.path("empty");
    let mut args = fixture.index_args(&[&links_only], Some(&only_empty), &only_index, "address");
    args.retain(|arg| arg != "--json");
    let output = fixture.run_ok(&args);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("0 files"), "{text}");
    assert!(text.contains("link/reparse"), "{text}");
}
