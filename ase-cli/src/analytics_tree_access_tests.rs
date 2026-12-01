use super::*;
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn write_noise_journal(path: &Path, session_id: &str, parent: Option<&str>) {
    let mut header = json!({
        "type": "session",
        "version": 3,
        "id": session_id,
        "timestamp": "2026-10-02T00:00:00.000Z",
        "cwd": "C:\\SYNTHETIC\\noise",
        "title": "synthetic noise"
    });
    if let Some(parent) = parent {
        header["parentSession"] = json!(parent);
    }
    let user_id = format!("{session_id}-user");
    let turn_id = format!("{session_id}-turn");
    let rows = [
        header,
        json!({
            "type": "message",
            "id": user_id,
            "timestamp": "2026-10-02T00:00:00.000Z",
            "message": {"role": "user", "content": [{"type": "text", "text": "synthetic noise"}]}
        }),
        json!({
            "type": "message",
            "id": turn_id,
            "parentId": user_id,
            "timestamp": "2026-10-02T00:00:01.000Z",
            "message": {
                "role": "assistant",
                "timestamp": 1,
                "completedAt": 2,
                "duration": 10,
                "usage": {"cost": {"total": 3.0}}
            }
        }),
    ];
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let contents: String = rows.iter().map(|row| format!("{row}\n")).collect();
    fs::write(path, contents).unwrap();
}

#[test]
fn test_scope_aware_reads_and_projects_only_tree_candidates() {
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join("tree prune trace");
    if scratch.exists() {
        fs::remove_dir_all(&scratch).unwrap();
    }
    fs::create_dir_all(&scratch).unwrap();
    let fixture = scratch.join("fixture");
    crate::fixture_tree::run(&[
        "--out".to_string(),
        fixture.to_string_lossy().into_owned(),
    ])
    .unwrap();

    let main_root = fixture.join("roots").join("main");
    for index in 0..24 {
        let root = format!("noise-root-{index}");
        let child = format!("noise-child-{index}");
        write_noise_journal(&main_root.join(format!("{root}.jsonl")), &root, None);
        write_noise_journal(
            &main_root.join(&root).join(format!("{child}.jsonl")),
            &child,
            Some(&root),
        );
    }
    let ambiguous = main_root.join("noise-ambiguous");
    write_noise_journal(
        &ambiguous.join("ambiguous-a.jsonl"),
        "noise-ambiguous-target",
        None,
    );
    write_noise_journal(
        &ambiguous.join("ambiguous-b.jsonl"),
        "noise-ambiguous-target",
        None,
    );
    write_noise_journal(
        &ambiguous.join("ambiguous-child.jsonl"),
        "noise-ambiguous-child",
        Some("noise-ambiguous-target"),
    );
    write_noise_journal(
        &main_root
            .join("uncertain")
            .join("uncertain-child.jsonl"),
        "uncertain-child",
        Some("absent-parent"),
    );

    let index_path = scratch.join("tree pruning.ase.index");
    crate::index::run(&[
        "--layer".to_string(),
        "all".to_string(),
        "--omp-root".to_string(),
        main_root.to_string_lossy().into_owned(),
        "--index".to_string(),
        index_path.to_string_lossy().into_owned(),
        "--json".to_string(),
    ])
    .unwrap();

    let tree_args = vec![
        "--session".to_string(),
        "tree-root".to_string(),
        "--index".to_string(),
        index_path.to_string_lossy().into_owned(),
        "--view".to_string(),
        "scope-aware".to_string(),
        "--json".to_string(),
    ];
    run(&tree_args).unwrap();
    let trace = access::take_tree_access_trace();
    let scope = index_scope::load(&tree_args, "analytics tree").unwrap();
    let idx = &scope.idx;
    let noise_files: BTreeSet<u32> = (0..idx.file_count)
        .filter(|file_id| {
            idx.file(*file_id)
                .is_ok_and(|file| file.path().contains("noise-"))
        })
        .collect();
    assert!(!noise_files.is_empty());
    let uncertain_file = (0..idx.file_count)
        .find(|file_id| {
            idx.file(*file_id)
                .is_ok_and(|file| file.path().ends_with("uncertain-child.jsonl"))
        })
        .expect("unresolved candidate was indexed");
    assert!(trace
        .raw_spans
        .iter()
        .any(|(file_id, _, _)| *file_id == uncertain_file));
    assert!(!trace.raw_files.contains(&uncertain_file));
    assert!(!trace.projected_files.contains(&uncertain_file));
    assert!(trace.raw_files.is_disjoint(&noise_files));
    assert!(trace
        .raw_spans
        .iter()
        .all(|(file_id, _, _)| !noise_files.contains(file_id)));
    assert_eq!(trace.projected_files, trace.raw_files);
    assert_eq!(trace.raw_files.len(), 4);
}
