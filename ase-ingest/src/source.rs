//! Root selection and file discovery for OMP and Codex journals.
//!
//! The caller supplies either explicit roots (repeatable for OMP) or the
//! environment defaults. Explicit roots are validated before any publication
//! work: a missing, unreadable, non-directory or link/reparse root is an
//! error. A directory walk never follows a link, junction or other reparse
//! point, so a root can only be left through the physical directory that was
//! granted.
//!
//! Files are stored as canonical absolute paths. Dedupe compares the same
//! normalized path identity (string prefix never decides a match): separators
//! are unified and, on Windows, comparison is case-insensitive. An explicit
//! root may be one project or a tree of projects; overlapping roots collapse
//! to one entry per file.

use ase_core::{err, Encoding, Provider, Result, Source, SourceFile};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Requested provider roots for one discovery pass.
///
/// `explicit` records whether a source flag selected these roots. Explicit
/// roots are validated and a missing root is an error; environment defaults
/// only report a missing root as an empty source.
#[derive(Clone, Debug, Default)]
pub struct DiscoveryRoots {
    pub omp: Vec<PathBuf>,
    pub codex: Vec<PathBuf>,
    pub explicit: bool,
}

impl DiscoveryRoots {
    pub fn implicit(omp: PathBuf, codex: PathBuf) -> Self {
        Self { omp: vec![omp], codex: vec![codex], explicit: false }
    }

    pub fn explicit(omp: Vec<PathBuf>, codex: Vec<PathBuf>) -> Self {
        Self { omp, codex, explicit: true }
    }
}

/// Per-root outcome recorded with the published generation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootReport {
    /// Provider label: `omp` or `codex`.
    pub provider: String,
    /// Canonical absolute root for a readable root; the requested path otherwise.
    pub root: String,
    pub explicit: bool,
    /// `indexed`, `empty`, `duplicate_only`, `missing` or `reparse_skipped`.
    pub status: String,
    /// Supported journals found below this root before dedupe.
    pub found: u32,
    /// Files newly attributed to this root after dedupe.
    pub files: u32,
    /// Files already selected through an earlier root of the same provider.
    pub duplicates: u32,
    /// Child links/junctions/reparse points skipped instead of followed.
    pub skipped_reparse: u32,
}

pub const ROOT_INDEXED: &str = "indexed";
pub const ROOT_EMPTY: &str = "empty";
pub const ROOT_DUPLICATE_ONLY: &str = "duplicate_only";
pub const ROOT_MISSING: &str = "missing";
pub const ROOT_REPARSE_SKIPPED: &str = "reparse_skipped";

/// One discovery pass: the deterministic file list plus the per-root report.
#[derive(Clone, Debug)]
pub struct Discovery {
    pub files: Vec<SourceFile>,
    pub roots: Vec<RootReport>,
}

pub struct OmpSource {
    pub root: PathBuf,
}

impl Source for OmpSource {
    fn discover(&self) -> Result<Vec<SourceFile>> {
        let requested = DiscoveryRoots {
            omp: vec![self.root.clone()],
            codex: Vec::new(),
            explicit: false,
        };
        Ok(discover_roots(&requested)?.files)
    }
}

pub struct CodexSource {
    pub root: PathBuf,
}

impl Source for CodexSource {
    fn discover(&self) -> Result<Vec<SourceFile>> {
        let requested = DiscoveryRoots {
            omp: Vec::new(),
            codex: vec![self.root.clone()],
            explicit: false,
        };
        Ok(discover_roots(&requested)?.files)
    }
}

fn encoding_for(provider: Provider, path: &Path) -> Option<Encoding> {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
    match provider {
        Provider::Omp => name.ends_with(".jsonl").then_some(Encoding::Jsonl),
        Provider::Codex => {
            if name.ends_with(".jsonl.zst") {
                Some(Encoding::JsonlZstd)
            } else if name.ends_with(".jsonl") {
                Some(Encoding::Jsonl)
            } else {
                None
            }
        }
    }
}

/// Normalized path identity used for dedupe and deterministic ordering.
/// Component boundaries are part of the key: two paths that merely share a
/// prefix are never the same file.
pub fn path_identity(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    if cfg!(windows) {
        normalized.to_lowercase()
    } else {
        normalized
    }
}

#[cfg(windows)]
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

#[cfg(not(windows))]
fn strip_verbatim(path: PathBuf) -> PathBuf {
    path
}

/// Make `path` absolute and remove `.`/`..` components without resolving links,
/// so every existing prefix can be checked for a reparse point first.
fn lexical_absolute(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)
        .map_err(|e| err(format!("resolve source root {}: {e}", path.display())))?;
    let absolute = strip_verbatim(absolute);
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    Ok(out)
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

enum PreparedRoot {
    Ready(PathBuf),
    Missing(String),
    ReparseSkipped(String),
}

fn prepare_root(root: &Path, explicit: bool) -> Result<PreparedRoot> {
    if root.as_os_str().is_empty() {
        return Err(err("source root path is empty"));
    }
    let lexical = lexical_absolute(root)?;
    for prefix in lexical.ancestors() {
        if prefix.as_os_str().is_empty() {
            continue;
        }
        let meta = match fs::symlink_metadata(prefix) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if explicit {
                    return Err(err(format!("source root missing: {}", lexical.display())));
                }
                return Ok(PreparedRoot::Missing(lexical.display().to_string()));
            }
            Err(e) => {
                return Err(err(format!(
                    "source root {} is not readable: {e}",
                    prefix.display()
                )))
            }
        };
        if is_reparse(&meta) {
            if explicit {
                return Err(err(format!(
                    "source root {} is or passes through a link/reparse point ({})",
                    lexical.display(),
                    prefix.display()
                )));
            }
            return Ok(PreparedRoot::ReparseSkipped(lexical.display().to_string()));
        }
        if prefix == lexical.as_path() {
            if !meta.is_dir() {
                return Err(err(format!(
                    "source root {} is not a directory",
                    lexical.display()
                )));
            }
        }
    }
    let physical = fs::canonicalize(&lexical)
        .map_err(|e| err(format!("source root {} is not readable: {e}", lexical.display())))?;
    Ok(PreparedRoot::Ready(strip_verbatim(physical)))
}

fn walk(
    dir: &Path,
    provider: Provider,
    out: &mut Vec<PathBuf>,
    skipped_reparse: &mut u32,
) -> Result<()> {
    let entries =
        fs::read_dir(dir).map_err(|e| err(format!("read_dir {}: {e}", dir.display())))?;
    let mut children = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| err(format!("dir entry {}: {e}", dir.display())))?;
        children.push(entry.path());
    }
    children.sort();
    for path in children {
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| err(format!("metadata {}: {e}", path.display())))?;
        if is_reparse(&meta) {
            *skipped_reparse += 1;
            continue;
        }
        if meta.is_dir() {
            walk(&path, provider, out, skipped_reparse)?;
        } else if meta.is_file() && encoding_for(provider, &path).is_some() {
            out.push(path);
        }
    }
    Ok(())
}

fn collect_root(
    provider: Provider,
    root: &Path,
    explicit: bool,
    seen: &mut HashSet<String>,
    files: &mut Vec<SourceFile>,
    reports: &mut Vec<RootReport>,
) -> Result<()> {
    let prepared = prepare_root(root, explicit)?;
    let physical = match prepared {
        PreparedRoot::Ready(path) => path,
        PreparedRoot::Missing(reported) => {
            reports.push(RootReport {
                provider: provider.label().to_string(),
                root: reported,
                explicit,
                status: ROOT_MISSING.to_string(),
                found: 0,
                files: 0,
                duplicates: 0,
                skipped_reparse: 0,
            });
            return Ok(());
        }
        PreparedRoot::ReparseSkipped(reported) => {
            reports.push(RootReport {
                provider: provider.label().to_string(),
                root: reported,
                explicit,
                status: ROOT_REPARSE_SKIPPED.to_string(),
                found: 0,
                files: 0,
                duplicates: 0,
                skipped_reparse: 1,
            });
            return Ok(());
        }
    };

    let mut paths = Vec::new();
    let mut skipped_reparse = 0u32;
    walk(&physical, provider, &mut paths, &mut skipped_reparse)?;
    let found = paths.len() as u32;
    let mut inserted = 0u32;
    for path in paths {
        let encoding = encoding_for(provider, &path)
            .ok_or_else(|| err(format!("unsupported source file {}", path.display())))?;
        let display = strip_verbatim(path).to_string_lossy().into_owned();
        if !seen.insert(path_identity(&display)) {
            continue;
        }
        let meta = fs::metadata(&display)
            .map_err(|e| err(format!("metadata {}: {e}", display)))?;
        let modified = meta
            .modified()
            .map_err(|e| err(format!("mtime {}: {e}", display)))?;
        let duration = modified
            .duration_since(UNIX_EPOCH)
            .unwrap_or(std::time::Duration::ZERO);
        files.push(SourceFile {
            id: 0,
            path: display,
            provider,
            encoding,
            size: meta.len(),
            mtime_secs: duration.as_secs() as i64,
            mtime_nanos: duration.subsec_nanos(),
        });
        inserted += 1;
    }

    let root = strip_verbatim(physical).to_string_lossy().into_owned();
    let status = if inserted > 0 {
        ROOT_INDEXED
    } else if found > 0 {
        ROOT_DUPLICATE_ONLY
    } else {
        ROOT_EMPTY
    };
    reports.push(RootReport {
        provider: provider.label().to_string(),
        root,
        explicit,
        status: status.to_string(),
        found,
        files: inserted,
        duplicates: found - inserted,
        skipped_reparse,
    });
    Ok(())
}

/// Discover every requested root into one deterministically ordered file list.
/// OMP roots come first in the request, then Codex roots; file ids are assigned
/// after the merged identity sort. A file claimed by both providers is refused.
pub fn discover_roots(requested: &DiscoveryRoots) -> Result<Discovery> {
    let mut files: Vec<SourceFile> = Vec::new();
    let mut reports: Vec<RootReport> = Vec::new();
    let mut omp_seen: HashSet<String> = HashSet::new();
    for root in &requested.omp {
        collect_root(
            Provider::Omp,
            root,
            requested.explicit,
            &mut omp_seen,
            &mut files,
            &mut reports,
        )?;
    }
    let mut codex_seen: HashSet<String> = HashSet::new();
    for root in &requested.codex {
        let before = files.len();
        collect_root(
            Provider::Codex,
            root,
            requested.explicit,
            &mut codex_seen,
            &mut files,
            &mut reports,
        )?;
        for file in &files[before..] {
            if omp_seen.contains(&path_identity(&file.path)) {
                return Err(err(format!(
                    "source file is under both an OMP and a Codex root: {}",
                    file.path
                )));
            }
        }
    }
    let mut keyed: Vec<(String, SourceFile)> = files
        .drain(..)
        .map(|file| (path_identity(&file.path), file))
        .collect();
    keyed.sort_by(|(a_key, a), (b_key, b)| {
        a_key.cmp(b_key).then_with(|| a.provider.label().cmp(b.provider.label()))
    });
    let mut files: Vec<SourceFile> = keyed.into_iter().map(|(_, file)| file).collect();
    for (id, file) in files.iter_mut().enumerate() {
        file.id = id as u32;
    }
    Ok(Discovery { files, roots: reports })
}

/// Discover both providers into one deterministically ordered file list.
/// Retained for callers that pass the environment-derived roots directly.
pub fn discover_all(omp_root: &Path, codex_root: &Path) -> Result<Vec<SourceFile>> {
    let requested =
        DiscoveryRoots::implicit(omp_root.to_path_buf(), codex_root.to_path_buf());
    Ok(discover_roots(&requested)?.files)
}

/// Strip a `.jsonl.zst` or `.jsonl` suffix from a path for path-derived ids.
pub fn base_name(path: &str) -> String {
    let mut s = path.to_string();
    if s.ends_with(".jsonl.zst") {
        s.truncate(s.len() - ".jsonl.zst".len());
    } else if s.ends_with(".jsonl") {
        s.truncate(s.len() - ".jsonl".len());
    }
    Path::new(&s)
        .file_name()
        .and_then(|x| x.to_str())
        .unwrap_or(&s)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{lexical_absolute, path_identity};
    use std::path::{Path, PathBuf};

    #[test]
    fn identity_keeps_components_and_folds_windows_case() {
        assert_ne!(
            path_identity(r"C:\fixture\one"),
            path_identity(r"C:\fixture\one-extra")
        );
        assert_eq!(
            path_identity(r"C:\fixture\one\a.jsonl"),
            path_identity("C:/fixture/one/a.jsonl")
        );
        if cfg!(windows) {
            assert_eq!(
                path_identity(r"C:\Fixture\One\a.jsonl"),
                path_identity(r"c:\fixture\one\A.JSONL")
            );
        }
    }

    #[test]
    fn lexical_absolute_removes_dot_and_parent_components() {
        let base = std::env::current_dir().expect("cwd");
        let root = lexical_absolute(Path::new(".")).expect("cwd absolute");
        assert_eq!(root, base);
        let normalized =
            lexical_absolute(Path::new("./child/../child/journal.jsonl")).expect("normalized");
        assert_eq!(normalized, base.join("child").join("journal.jsonl"));
        assert!(normalized.is_absolute());
        assert_eq!(
            lexical_absolute(&PathBuf::from("."))
                .expect("repeat")
                .file_name(),
            base.file_name()
        );
    }
}
