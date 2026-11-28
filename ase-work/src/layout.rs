//! Layout classification for project journals recorded in an index.
//!
//! Two OMP shapes are supported. A collection tree has root journals at
//! `<project>/<journal>.jsonl` and children under `<project>/<journal-stem>/`.
//! A direct project has a root journal at `<journal>.jsonl` and children under
//! `<journal-stem>/`. Classification reads only the indexed relative paths: it
//! never enumerates a directory and never treats a child directory as a
//! project. A root plus tree key keeps same-named trees in different roots
//! distinct.

use ase_core::{err, Result};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const COLLECTION: &str = "collection";
pub const DIRECT: &str = "direct";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Collection,
    Direct,
}

impl Mode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            COLLECTION => Some(Self::Collection),
            DIRECT => Some(Self::Direct),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Collection => COLLECTION,
            Self::Direct => DIRECT,
        }
    }
}

/// One indexed journal, addressed by the root it was recorded under and its
/// forward-slash relative path below that root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalPath {
    pub root: String,
    pub rel: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ClassifiedJournal {
    pub root: String,
    pub rel: String,
    pub kind: &'static str,
    pub tree_relpath: String,
    pub tree_key: String,
    pub project: String,
    pub layout: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RootEvidence {
    pub root: String,
    pub observed: &'static str,
    pub root_journals: u64,
    pub child_journals: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RejectedPath {
    pub root: String,
    pub rel: String,
    pub reason: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Selection {
    pub mode: &'static str,
    pub evidence: &'static str,
    pub files: Vec<ClassifiedJournal>,
    pub roots: Vec<RootEvidence>,
    pub rejected: Vec<RejectedPath>,
}

#[derive(Clone, Debug)]
struct RootShape {
    root: String,
    observed: &'static str,
}

fn parts(rel: &str) -> Vec<&str> {
    rel.split('/').collect()
}

fn is_journal(rel: &str) -> bool {
    !rel.is_empty() && parts(rel).iter().all(|part| !part.is_empty()) && rel.ends_with(".jsonl")
}

fn stem(name: &str) -> &str {
    &name[..name.len() - 6]
}

fn root_label(root: &str) -> String {
    root.rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(root)
        .to_string()
}

fn shape(root: &str, rels: &[&str]) -> RootShape {
    let direct_stems: BTreeSet<&str> = rels
        .iter()
        .filter(|rel| parts(rel).len() == 1 && is_journal(rel))
        .map(|rel| stem(rel))
        .collect();
    let collection_roots = rels
        .iter()
        .filter(|rel| {
            let parts = parts(rel);
            parts.len() == 2 && is_journal(rel) && !direct_stems.contains(parts[0])
        })
        .count();
    let deep_children = rels
        .iter()
        .filter(|rel| parts(rel).len() > 2 && is_journal(rel))
        .count();
    let observed = if !direct_stems.is_empty() && collection_roots > 0 {
        "mixed"
    } else if !direct_stems.is_empty() {
        DIRECT
    } else if collection_roots > 0 || deep_children > 0 {
        COLLECTION
    } else {
        "none"
    };
    RootShape { root: root.to_string(), observed }
}

fn shapes_desc(shapes: &[RootShape]) -> String {
    shapes
        .iter()
        .map(|shape| format!("{}:{}", shape.root, shape.observed))
        .collect::<Vec<_>>()
        .join("; ")
}

fn classify_root(
    root: &str,
    rels: &[&str],
    mode: Mode,
) -> (Vec<ClassifiedJournal>, Vec<RejectedPath>) {
    let mut sorted = rels.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let direct_stems: BTreeSet<&str> = sorted
        .iter()
        .filter(|rel| parts(rel).len() == 1 && is_journal(rel))
        .map(|rel| stem(rel))
        .collect();
    let project = root_label(root);
    let mut files = Vec::new();
    let mut rejected = Vec::new();

    if mode == Mode::Direct {
        for rel in sorted {
            let parts = parts(rel);
            if !is_journal(rel) {
                rejected.push(RejectedPath { root: root.to_string(), rel: rel.to_string(), reason: "unclassified" });
                continue;
            }
            if parts.len() == 1 {
                files.push(ClassifiedJournal {
                    root: root.to_string(),
                    rel: rel.to_string(),
                    kind: "root",
                    tree_relpath: rel.to_string(),
                    tree_key: format!("{root}/{rel}"),
                    project: project.clone(),
                    layout: DIRECT,
                });
            } else if direct_stems.contains(parts[0]) {
                let tree_relpath = format!("{}.jsonl", parts[0]);
                files.push(ClassifiedJournal {
                    root: root.to_string(),
                    rel: rel.to_string(),
                    kind: "subagent",
                    tree_key: format!("{root}/{tree_relpath}"),
                    tree_relpath,
                    project: project.clone(),
                    layout: DIRECT,
                });
            } else {
                rejected.push(RejectedPath { root: root.to_string(), rel: rel.to_string(), reason: "orphan_child" });
            }
        }
        return (files, rejected);
    }

    let mut roots = BTreeSet::new();
    for rel in &sorted {
        let parts = parts(rel);
        if !is_journal(rel) {
            rejected.push(RejectedPath { root: root.to_string(), rel: (*rel).to_string(), reason: "unclassified" });
        } else if parts.len() == 2 {
            roots.insert((*rel).to_string());
            files.push(ClassifiedJournal {
                root: root.to_string(),
                rel: (*rel).to_string(),
                kind: "root",
                tree_relpath: (*rel).to_string(),
                tree_key: format!("{root}/{rel}"),
                project: parts[0].to_string(),
                layout: COLLECTION,
            });
        }
    }
    for rel in &sorted {
        let parts = parts(rel);
        if !is_journal(rel) || parts.len() <= 2 {
            continue;
        }
        let tree_relpath = format!("{}/{}.jsonl", parts[0], parts[1]);
        if !roots.contains(&tree_relpath) {
            rejected.push(RejectedPath { root: root.to_string(), rel: (*rel).to_string(), reason: "orphan_child" });
            continue;
        }
        files.push(ClassifiedJournal {
            root: root.to_string(),
            rel: (*rel).to_string(),
            kind: "subagent",
            tree_relpath,
            tree_key: format!("{root}/{}/{}.jsonl", parts[0], parts[1]),
            project: parts[0].to_string(),
            layout: COLLECTION,
        });
    }
    (files, rejected)
}

/// Classify every indexed journal under one effective layout. Without an
/// explicit choice, a single clear shape from the index is used; mixed or
/// insufficient evidence is an error so journals are never silently dropped.
pub fn classify(paths: &[JournalPath], explicit: Option<Mode>) -> Result<Selection> {
    let mut by_root: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for path in paths {
        by_root.entry(path.root.as_str()).or_default().push(path.rel.as_str());
    }
    let shapes: Vec<RootShape> = by_root.iter().map(|(root, rels)| shape(root, rels)).collect();

    if let Some(mode) = explicit {
        let wrong: Vec<String> = shapes
            .iter()
            .filter(|shape| {
                if shape.observed == "none" {
                    return false;
                }
                if mode == Mode::Collection {
                    shape.observed != COLLECTION
                } else {
                    shape.observed == COLLECTION
                }
            })
            .map(|shape| format!("{}:{}", shape.root, shape.observed))
            .collect();
        if !wrong.is_empty() {
            return Err(err(format!(
                "layout_unsupported: {}; --layout {} cannot classify these indexed journals",
                wrong.join("; "),
                mode.as_str()
            )));
        }
    } else if !paths.is_empty() {
        let mut modes: BTreeSet<&str> = BTreeSet::new();
        for shape in &shapes {
            if shape.observed != "none" {
                modes.insert(shape.observed);
            }
        }
        if modes.contains("mixed") || modes.len() > 1 {
            return Err(err(format!(
                "layout_mixed: {}; pass --layout collection|direct to select a layout explicitly",
                shapes_desc(&shapes)
            )));
        }
        if modes.is_empty() {
            return Err(err(format!(
                "layout_insufficient: {}; no root journal evidence in the indexed OMP files",
                shapes_desc(&shapes)
            )));
        }
    }

    let mode = explicit.or_else(|| {
        shapes
            .iter()
            .find(|shape| shape.observed != "none" && shape.observed != "mixed")
            .map(|shape| if shape.observed == DIRECT { Mode::Direct } else { Mode::Collection })
    }).unwrap_or(Mode::Collection);
    let evidence = if explicit.is_some() {
        "explicit"
    } else if paths.is_empty() {
        "empty"
    } else {
        "index"
    };

    let mut files = Vec::new();
    let mut rejected = Vec::new();
    let mut roots = Vec::new();
    for shape in &shapes {
        let (mut classified, mut refused) = classify_root(&shape.root, &by_root[shape.root.as_str()], mode);
        roots.push(RootEvidence {
            root: shape.root.clone(),
            observed: shape.observed,
            root_journals: classified.iter().filter(|file| file.kind == "root").count() as u64,
            child_journals: classified.iter().filter(|file| file.kind == "subagent").count() as u64,
        });
        files.append(&mut classified);
        rejected.append(&mut refused);
    }
    files.sort_by(|a, b| (a.root.as_str(), a.rel.as_str()).cmp(&(b.root.as_str(), b.rel.as_str())));
    rejected.sort_by(|a, b| (a.root.as_str(), a.rel.as_str()).cmp(&(b.root.as_str(), b.rel.as_str())));
    Ok(Selection { mode: mode.as_str(), evidence, files, roots, rejected })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(entries: &[(&str, &str)]) -> Vec<JournalPath> {
        entries.iter().map(|(root, rel)| JournalPath { root: (*root).to_string(), rel: (*rel).to_string() }).collect()
    }

    #[test]
    fn collection_layout_keeps_project_label_and_reports_orphans() {
        let selection = classify(&paths(&[
            ("root-a", "proj/one.jsonl"),
            ("root-a", "proj/one/worker.jsonl"),
            ("root-a", "proj/missing/worker.jsonl"),
            ("root-b", "proj/one.jsonl"),
        ]), None).expect("collection");
        assert_eq!(selection.mode, COLLECTION);
        assert_eq!(selection.evidence, "index");
        assert_eq!(selection.files.len(), 3);
        assert_eq!(selection.rejected.len(), 1);
        assert_eq!(selection.rejected[0].reason, "orphan_child");
        let roots: Vec<&str> = selection.files.iter().filter(|f| f.kind == "root").map(|f| f.tree_key.as_str()).collect();
        assert_eq!(roots, vec!["root-a/proj/one.jsonl", "root-b/proj/one.jsonl"]);
        assert!(selection.files.iter().all(|f| f.project == "proj"));
    }

    #[test]
    fn direct_layout_uses_root_as_project_and_child_directory_is_not_a_project() {
        let selection = classify(&paths(&[
            ("root-direct", "alpha.jsonl"),
            ("root-direct", "alpha/worker.jsonl"),
            ("root-direct", "beta.jsonl"),
        ]), None).expect("direct");
        assert_eq!(selection.mode, DIRECT);
        assert_eq!(selection.files.len(), 3);
        assert!(selection.files.iter().all(|f| f.project == "root-direct"));
        let child = selection.files.iter().find(|f| f.rel == "alpha/worker.jsonl").expect("child");
        assert_eq!(child.kind, "subagent");
        assert_eq!(child.tree_relpath, "alpha.jsonl");
    }

    #[test]
    fn mixed_evidence_needs_an_explicit_layout_and_orphans_are_reported() {
        let entries = paths(&[
            ("root-direct", "alpha.jsonl"),
            ("root-direct", "alpha/worker.jsonl"),
            ("root-direct", "ghost/worker.jsonl"),
        ]);
        assert!(classify(&entries, None).unwrap_err().to_string().contains("layout_mixed"));
        let explicit = classify(&entries, Some(Mode::Direct)).expect("explicit direct");
        assert_eq!(explicit.evidence, "explicit");
        assert_eq!(explicit.files.len(), 2);
        assert_eq!(explicit.rejected.len(), 1);
        assert_eq!(explicit.rejected[0].reason, "orphan_child");
        assert!(classify(&entries, Some(Mode::Collection)).unwrap_err().to_string().contains("layout_unsupported"));
    }
}
