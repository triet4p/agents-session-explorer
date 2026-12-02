//! Transactional file operations for the bundled skill installer.
//!
//! Planning stays in the parent module. This module stages a complete skill,
//! swaps owned directories with backups, and restores those backups when any
//! step fails. Every path stays below the caller's `.agents/skills` root.

use ase_core::{err, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use super::{
    inspect_target, known_matches, KnownSkill, Plan, PlanEntry, Report, SkillPayload, SkillReport,
    TargetState,
};

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[derive(Default)]
struct ApplyState {
    created_dirs: Vec<PathBuf>,
    stages: Vec<PathBuf>,
    applied: Vec<Applied>,
}

struct Applied {
    target: PathBuf,
    backup: Option<PathBuf>,
    kind: AppliedKind,
}

enum AppliedKind {
    New,
    Replaced,
    Removed,
}

impl ApplyState {
    fn rollback(&mut self) {
        for applied in self.applied.drain(..).rev() {
            match applied.kind {
                AppliedKind::New => {
                    let _ = fs::remove_dir_all(&applied.target);
                }
                AppliedKind::Replaced => {
                    let _ = fs::remove_dir_all(&applied.target);
                    if let Some(backup) = &applied.backup {
                        let _ = fs::rename(backup, &applied.target);
                    }
                }
                AppliedKind::Removed => {
                    if let Some(backup) = &applied.backup {
                        let _ = fs::rename(backup, &applied.target);
                    }
                }
            }
        }
        for stage in self.stages.drain(..).rev() {
            let _ = fs::remove_dir_all(stage);
        }
        for dir in self.created_dirs.drain(..).rev() {
            let _ = fs::remove_dir(&dir);
        }
    }

    fn cleanup_backups(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();
        for applied in &self.applied {
            if let Some(backup) = &applied.backup {
                if let Err(e) = fs::remove_dir_all(backup) {
                    warnings.push(format!("could not remove backup {}: {e}", backup.display()));
                }
            }
        }
        self.applied.clear();
        warnings
    }
}

pub(super) fn apply_plan(plan: Plan) -> Result<Report> {
    apply_plan_with(plan, None)
}

pub(super) fn apply_plan_with(plan: Plan, fail_after_swaps: Option<usize>) -> Result<Report> {
    let mut state = ApplyState::default();
    let mut skills = Vec::new();
    let mut status = "already_installed";
    match apply_inner(&plan, &mut state, fail_after_swaps) {
        Ok(any_upgrade) => {
            if any_upgrade || !plan.removals.is_empty() {
                status = "upgraded";
            } else if skills_need_write(&plan) {
                status = "installed";
            }
        }
        Err(e) => {
            state.rollback();
            return Err(e);
        }
    }

    for entry in &plan.entries {
        let (skill, status) = match entry {
            PlanEntry::New(skill) => (skill, "installed"),
            PlanEntry::Upgrade(skill, _) => (skill, "upgraded"),
            PlanEntry::Current(skill) => (skill, "already_installed"),
        };
        skills.push(SkillReport {
            name: skill.name,
            status,
            target: plan.skills_root.join(skill.name),
            files: skill
                .files
                .iter()
                .map(|(rel, body)| ((*rel).to_string(), body.len()))
                .collect(),
        });
    }
    for removal in &plan.removals {
        skills.push(SkillReport {
            name: removal.known.name,
            status: "removed",
            target: plan.skills_root.join(removal.known.name),
            files: removal
                .known
                .files
                .iter()
                .map(|file| (file.rel.to_string(), file.bytes))
                .collect(),
        });
    }

    let warnings = state.cleanup_backups();
    Ok(Report {
        status,
        skills,
        warnings,
    })
}

fn skills_need_write(plan: &Plan) -> bool {
    plan.entries
        .iter()
        .any(|entry| !matches!(entry, PlanEntry::Current(_)))
}

fn apply_inner(
    plan: &Plan,
    state: &mut ApplyState,
    fail_after_swaps: Option<usize>,
) -> Result<bool> {
    if plan.create_agents {
        create_dir(&plan.agents)?;
        state.created_dirs.push(plan.agents.clone());
    }
    if plan.create_skills {
        create_dir(&plan.skills_root)?;
        state.created_dirs.push(plan.skills_root.clone());
    }
    check_destination(&plan.skills_root)?;

    let mut swaps = 0usize;
    let mut any_upgrade = false;
    for entry in &plan.entries {
        match entry {
            PlanEntry::Current(_) => {}
            PlanEntry::New(skill) => {
                let target = plan.skills_root.join(skill.name);
                if path_exists(&target)? {
                    return Err(err(format!(
                        "skills install: {} appeared while installing; refused",
                        target.display()
                    )));
                }
                let stage = stage_skill(&plan.skills_root, skill, state)?;
                fs::rename(&stage, &target).map_err(|e| {
                    err(format!(
                        "skills install: cannot move {} into place: {e}",
                        target.display()
                    ))
                })?;
                state.stages.retain(|path| path != &stage);
                state.applied.push(Applied {
                    target,
                    backup: None,
                    kind: AppliedKind::New,
                });
                swaps += 1;
                if fail_after(swaps, fail_after_swaps) {
                    return Err(simulated_failure());
                }
            }
            PlanEntry::Upgrade(skill, known) => {
                any_upgrade = true;
                let target = plan.skills_root.join(skill.name);
                recheck_known(&target, known)?;
                let stage = stage_skill(&plan.skills_root, skill, state)?;
                let backup = unique_path(&plan.skills_root, "backup")?;
                fs::rename(&target, &backup).map_err(|e| {
                    err(format!(
                        "skills install: cannot move the previous {} aside: {e}",
                        target.display()
                    ))
                })?;
                if let Err(e) = fs::rename(&stage, &target) {
                    let _ = fs::rename(&backup, &target);
                    return Err(err(format!(
                        "skills install: cannot move the new {} into place: {e}",
                        target.display()
                    )));
                }
                state.stages.retain(|path| path != &stage);
                state.applied.push(Applied {
                    target,
                    backup: Some(backup),
                    kind: AppliedKind::Replaced,
                });
                swaps += 1;
                if fail_after(swaps, fail_after_swaps) {
                    return Err(simulated_failure());
                }
            }
        }
    }

    for removal in &plan.removals {
        let target = plan.skills_root.join(removal.known.name);
        recheck_known(&target, removal.known)?;
        let backup = unique_path(&plan.skills_root, "backup")?;
        fs::rename(&target, &backup).map_err(|e| {
            err(format!(
                "skills install: cannot move the obsolete {} aside: {e}",
                target.display()
            ))
        })?;
        state.applied.push(Applied {
            target,
            backup: Some(backup),
            kind: AppliedKind::Removed,
        });
        swaps += 1;
        if fail_after(swaps, fail_after_swaps) {
            return Err(simulated_failure());
        }
    }
    Ok(any_upgrade)
}

fn fail_after(swaps: usize, limit: Option<usize>) -> bool {
    matches!(limit, Some(limit) if swaps == limit)
}

fn simulated_failure() -> ase_core::Error {
    err("skills install: simulated failure after a completed step")
}

fn recheck_known(target: &Path, known: &KnownSkill) -> Result<()> {
    match inspect_target(target)? {
        TargetState::Directory(tree) if known_matches(&tree, known) => Ok(()),
        _ => Err(err(format!(
            "skills install: {} changed after planning; left unchanged",
            target.display()
        ))),
    }
}

fn stage_skill(
    skills_root: &Path,
    skill: &SkillPayload,
    state: &mut ApplyState,
) -> Result<PathBuf> {
    let stage = create_stage(skills_root)?;
    state.stages.push(stage.clone());
    for (rel, body) in skill.files {
        let path = joined(&stage, rel);
        if let Some(parent) = path.parent() {
            create_dir(parent)?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| {
                err(format!(
                    "skills install: cannot create {}: {e}; no existing data was replaced",
                    path.display()
                ))
            })?;
        file.write_all(body.as_bytes()).map_err(|e| {
            err(format!(
                "skills install: cannot write {}: {e}",
                path.display()
            ))
        })?;
    }
    Ok(stage)
}

fn create_stage(skills_root: &Path) -> Result<PathBuf> {
    for attempt in 0..1000 {
        let path = skills_root.join(format!(".ase-stage-{}-{attempt}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(err(format!(
                    "skills install: cannot create a staging directory under {}: {e}",
                    skills_root.display()
                )))
            }
        }
    }
    Err(err(
        "skills install: cannot allocate a staging directory under .agents/skills",
    ))
}

fn unique_path(skills_root: &Path, kind: &str) -> Result<PathBuf> {
    for attempt in 0..1000 {
        let path = skills_root.join(format!(".ase-{kind}-{}-{attempt}", std::process::id()));
        if !path_exists(&path)? {
            return Ok(path);
        }
    }
    Err(err(
        "skills install: cannot allocate a staging path under .agents/skills",
    ))
}

pub(super) fn path_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(err(format!(
            "skills install: cannot inspect {}: {e}",
            path.display()
        ))),
    }
}

pub(super) fn is_reparse(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Refuse anything on the destination path that is not a real directory:
/// files, symlinks, junctions, and other reparse points are conflicts.
pub(super) fn check_destination(path: &Path) -> Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(err(format!(
                "skills install: cannot inspect {}: {e}",
                path.display()
            )))
        }
    };
    if is_reparse(&metadata) {
        return Err(err(format!(
            "skills install: {} is a symlink or reparse point; refused",
            path.display()
        )));
    }
    if !metadata.is_dir() {
        return Err(err(format!(
            "skills install: {} exists and is not a directory; refused",
            path.display()
        )));
    }
    Ok(())
}

fn create_dir(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let metadata = fs::symlink_metadata(path).map_err(|e| {
                err(format!(
                    "skills install: cannot inspect {}: {e}",
                    path.display()
                ))
            })?;
            if is_reparse(&metadata) || !metadata.is_dir() {
                return Err(err(format!(
                    "skills install: {} appeared as a file, link, or reparse point; refused",
                    path.display()
                )));
            }
            Ok(())
        }
        Err(e) => Err(err(format!(
            "skills install: cannot create {}: {e}",
            path.display()
        ))),
    }
}

pub(super) fn joined(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in rel.split('/') {
        path.push(part);
    }
    path
}

pub(super) fn collect_tree(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|e| {
            err(format!(
                "skills install: cannot read {}: {e}; left unchanged",
                dir.display()
            ))
        })?;
        for entry in entries {
            let entry = entry.map_err(|e| {
                err(format!(
                    "skills install: cannot read {}: {e}; left unchanged",
                    dir.display()
                ))
            })?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let metadata = fs::symlink_metadata(entry.path()).map_err(|e| {
                err(format!(
                    "skills install: cannot inspect {}: {e}; left unchanged",
                    entry.path().display()
                ))
            })?;
            if is_reparse(&metadata) {
                return Err(err(format!(
                    "skills install: {} is a symlink or reparse point; refused",
                    entry.path().display()
                )));
            }
            if metadata.is_dir() {
                stack.push((entry.path(), rel));
            } else if metadata.is_file() {
                let bytes = fs::read(entry.path()).map_err(|e| {
                    err(format!(
                        "skills install: cannot read {}: {e}; left unchanged",
                        entry.path().display()
                    ))
                })?;
                out.insert(rel, bytes);
            } else {
                return Err(err(format!(
                    "skills install: {} is not a regular file or directory; refused",
                    entry.path().display()
                )));
            }
        }
    }
    Ok(out)
}

pub(super) fn case_conflict(
    skills_root: &Path,
    expected: &BTreeSet<String>,
) -> Result<Option<String>> {
    if !path_exists(skills_root)? {
        return Ok(None);
    }
    let entries = fs::read_dir(skills_root).map_err(|e| {
        err(format!(
            "skills install: cannot read {}: {e}",
            skills_root.display()
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| {
            err(format!(
                "skills install: cannot read {}: {e}",
                skills_root.display()
            ))
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if expected.contains(&name) {
            continue;
        }
        if let Some(wanted) = expected
            .iter()
            .find(|wanted| wanted.eq_ignore_ascii_case(&name))
        {
            return Ok(Some(format!("{name} (wanted {wanted})")));
        }
    }
    Ok(None)
}
