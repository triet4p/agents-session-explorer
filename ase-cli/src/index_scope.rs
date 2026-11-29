//! Index-bounded OMP journal scope for the work and analytics project reports.
//!
//! The address index file list is the only journal source. A publication's
//! recorded roots decide the default scope; an explicit root only narrows that
//! list and never discovers files. Without recorded roots, an explicit root
//! must be corroborated by indexed files before it selects anything.

use ase_core::{err, Provider, Result};
use ase_index::{FsRawStore, Index};
use ase_postings::publication;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use crate::cli_option::values;
use crate::index::{check_generation_pin, open_address, resolve_source};

pub(crate) struct ProjectScope {
    pub(crate) idx: Arc<Index>,
    pub(crate) store: FsRawStore,
    pub(crate) generation: String,
    pub(crate) report: Value,
    roots: Vec<PathBuf>,
    filters: Vec<PathBuf>,
}

pub(crate) struct IndexedJournals {
    pub(crate) files: Vec<IndexedJournal>,
    pub(crate) report: Value,
}

pub(crate) struct IndexedJournal {
    pub(crate) file_id: u32,
    pub(crate) root: String,
    pub(crate) rel: String,
}

/// Path identity is component-wise: a near-prefix such as `root-extra` never
/// matches `root`, and case or separator spelling cannot widen a scope.
fn identity(path: &Path) -> Vec<String> {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect()
}

fn same_path(a: &Path, b: &Path) -> bool {
    identity(a) == identity(b)
}

/// A directory is within itself as well as below it; journal files must still
/// be strictly below a root, which `relative_to` enforces separately.
fn contains(root: &Path, path: &Path) -> bool {
    let root = identity(root);
    let path = identity(path);
    path.len() >= root.len()
        && root.iter().zip(path.iter()).all(|(a, b)| a == b)
}

/// A recorded root contributes when an indexed OMP journal lies below it and,
/// with filters present, below one of them. Only index paths are examined.
fn indexed_match(idx: &Index, root: &Path, filters: &[PathBuf]) -> bool {
    (0..idx.file_count).any(|file_id| {
        idx.file(file_id)
            .map(|file| {
                if file.provider() != Provider::Omp {
                    return false;
                }
                let path = Path::new(file.path());
                contains(root, path)
                    && (filters.is_empty() || filters.iter().any(|filter| contains(filter, path)))
            })
            .unwrap_or(false)
    })
}

fn filter_matches(idx: &Index, recorded: &[PathBuf], filter: &Path) -> bool {
    (0..idx.file_count).any(|file_id| {
        idx.file(file_id)
            .map(|file| {
                if file.provider() != Provider::Omp {
                    return false;
                }
                let path = Path::new(file.path());
                recorded.iter().any(|root| contains(root, path)) && contains(filter, path)
            })
            .unwrap_or(false)
    })
}
fn relative_to(root: &Path, path: &Path) -> Option<String> {
    let root = identity(root);
    let path = identity(path);
    if path.len() <= root.len() || !root.iter().zip(path.iter()).all(|(a, b)| a == b) {
        return None;
    }
    Some(path[root.len()..].join("/"))
}

fn lexical_absolute(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn absolute(value: &str, command: &str) -> Result<PathBuf> {
    if value.trim().is_empty() {
        return Err(err(format!("{command}: empty --omp-root")));
    }
    std::path::absolute(value)
        .map(|path| lexical_absolute(&path))
        .map_err(|e| err(format!("{command}: resolve --omp-root {value}: {e}")))
}

fn display_roots(roots: &[PathBuf]) -> Vec<String> {
    roots.iter().map(|root| root.to_string_lossy().into_owned()).collect()
}

#[cfg(windows)]
fn is_reparse(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

/// A journal is read only when every existing prefix on its recorded path is
/// still physical. A source directory replaced by a link or junction must fail
/// the command instead of redirecting a raw read outside the published scope.
fn guard_source(path: &str, checked: &mut BTreeSet<PathBuf>) -> Result<()> {
    let file = Path::new(path);
    for prefix in file.ancestors() {
        if prefix.as_os_str().is_empty() {
            break;
        }
        if !checked.insert(prefix.to_path_buf()) {
            continue;
        }
        let meta = fs::symlink_metadata(prefix).map_err(|e| {
            err(format!(
                "indexed source {} is unreadable: {e}",
                prefix.display()
            ))
        })?;
        if is_reparse(&meta) {
            return Err(err(format!(
                "indexed source {} is or passes through a link/reparse point; refusing to read outside the published scope",
                prefix.display()
            )));
        }
    }
    Ok(())
}
/// Check a recorded source path before a one-off raw evidence reopen.
pub(crate) fn guard_indexed_source(path: &str) -> Result<()> {
    guard_source(path, &mut BTreeSet::new())
}


/// Resolve one command's address, generation and effective OMP roots without
/// consulting the environment or home directory for a source.
pub(crate) fn load(args: &[String], command: &str) -> Result<ProjectScope> {
    check_generation_pin(args, command)?;
    let (address, published, reason) = resolve_source(args);
    let idx = Arc::new(open_address(&address, reason.as_deref())?);
    let store = FsRawStore::new(idx.clone());
    let generation = match &published {
        Some(published) => published.generation.clone(),
        None => {
            let (_, digest) = publication::sha256_file(&address)?;
            format!("index-sha256:{digest}")
        }
    };

    let filters: Vec<PathBuf> = values(args, "--omp-root")?
        .iter()
        .map(|value| absolute(value, command))
        .collect::<Result<Vec<_>>>()?;
    let mut excluded: Vec<Value> = Vec::new();
    let mut recorded: Vec<PathBuf> = Vec::new();
    if let Some(published) = &published {
        for source in &published.manifest.sources {
            if source.provider != "omp" {
                continue;
            }
            if source.status != "indexed" || source.files == 0 {
                excluded.push(json!({ "root": source.root, "reason": source.status }));
                continue;
            }
            let root = absolute(&source.root, command)?;
            if !recorded.iter().any(|seen| same_path(seen, &root)) {
                recorded.push(root);
            }
        }
    }

    let roots: Vec<PathBuf>;
    let selection: &'static str;
    if !recorded.is_empty() {
        selection = "published_roots";
        roots = if filters.is_empty() {
            recorded.clone()
        } else {
            recorded
                .iter()
                .filter(|root| indexed_match(&idx, root, &filters))
                .cloned()
                .collect()
        };
        for filter in &filters {
            if !filter_matches(&idx, &recorded, filter) {
                excluded.push(json!({
                    "root": filter.to_string_lossy(),
                    "reason": "no_indexed_files"
                }));
            }
        }
        for root in &recorded {
            if !roots.iter().any(|selected| same_path(selected, root)) {
                excluded.push(json!({
                    "root": root.to_string_lossy(),
                    "reason": "outside_filter"
                }));
            }
        }
        if roots.is_empty() && !filters.is_empty() {
            excluded.push(json!({
                "root": display_roots(&filters).join(", "),
                "reason": "filter_no_match"
            }));
        }
    } else {
        if filters.is_empty() {
            return Err(err(format!(
                "{command}: the publication has no recorded OMP roots; pass --omp-root DIR or reindex on the intended root (no env/home fallback)"
            )));
        }
        selection = "corroborated_explicit_root";
        roots = filters
            .iter()
            .filter(|filter| {
                (0..idx.file_count).any(|file_id| {
                    idx.file(file_id)
                        .map(|file| {
                            file.provider() == Provider::Omp
                                && contains(filter, Path::new(file.path()))
                        })
                        .unwrap_or(false)
                })
            })
            .cloned()
            .collect();
        for filter in &filters {
            if !roots.iter().any(|root| same_path(root, filter)) {
                excluded.push(json!({
                    "root": filter.to_string_lossy(),
                    "reason": "no_indexed_files"
                }));
            }
        }
        if roots.is_empty() {
            return Err(err(format!(
                "{command}: no --omp-root matched an indexed OMP file; use the recorded root or reindex on the intended root"
            )));
        }
    }

    let report = json!({
        "source": if published.is_some() { "publication" } else { "address" },
        "selection": selection,
        "generation": generation,
        "generation_basis": if published.is_some() { "publication" } else { "address_sha256" },
        "recorded_roots": display_roots(&recorded),
        "filter_roots": display_roots(&filters),
        "effective_roots": display_roots(&roots),
        "excluded_roots": excluded,
        "environment_fallback": false
    });
    Ok(ProjectScope { idx, store, generation, report, roots, filters })
}

/// Select indexed OMP journals under the effective roots. Nothing is walked:
/// a file added to a source after the generation was built is never a candidate.
pub(crate) fn indexed_journals(scope: &ProjectScope) -> Result<IndexedJournals> {
    let mut files = Vec::new();
    let mut omp = 0u64;
    let mut inside = 0u64;
    let mut outside = 0u64;
    let mut checked = BTreeSet::new();
    for file_id in 0..scope.idx.file_count {
        let file = scope.idx.file(file_id)?;
        if file.provider() != Provider::Omp {
            continue;
        }
        omp += 1;
        let path = file.path();
        let Some((root, rel)) = scope
            .roots
            .iter()
            .find_map(|root| relative_to(root, Path::new(path)).map(|rel| (identity(root).join("/"), rel)))
        else {
            outside += 1;
            continue;
        };
        if !scope.filters.is_empty()
            && !scope.filters.iter().any(|filter| contains(filter, Path::new(path)))
        {
            outside += 1;
            continue;
        }
        guard_source(path, &mut checked)?;
        files.push(IndexedJournal { file_id, root, rel });
        inside += 1;
    }
    let report = json!({
        "index_files_omp": omp,
        "index_files_in_scope": inside,
        "index_files_outside_scope": outside,
        "raw_path_check": "reparse_free"
    });
    Ok(IndexedJournals { files, report })
}
