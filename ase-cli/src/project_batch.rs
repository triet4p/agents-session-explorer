//! Shared reopen contract for indexed work and analytics project batches.
//!
//! Batch reports preserve the selected file set and its source scope. Reopen
//! recomputes that selection from the saved pin, then reads only accepted files.

use ase_core::{err, Result};
use ase_index::Index;
use ase_work::{JournalProjection, Window};
use serde_json::Value;
use crate::cli_option::opt;
use crate::cli_output::emit;
use crate::index_scope::{IndexedJournals, ProjectScope};
use crate::journal_projection::{
    batch_reopen_value, batch_scope, layout_report, layout_selection, parse_work_window,
    project_selection_options, selection_args, validate_batch_artifact, validate_batch_files,
    BatchReopenSummary, ProjectBatchArtifact, SelectedWork,
};

pub(crate) struct BatchReopenContext {
    pub(crate) scope: ProjectScope,
}

pub(crate) fn prepare_reopen<T, F>(
    args: &[String],
    artifact: &ProjectBatchArtifact<T>,
    artifact_command: &str,
    reopen_command: &str,
    collect: F,
) -> Result<BatchReopenContext>
where
    F: FnOnce(
        &Index,
        &IndexedJournals,
        &ase_work::layout::Selection,
        Option<Window>,
        Option<usize>,
    ) -> Result<SelectedWork>,
{
    validate_batch_artifact(artifact, artifact_command)?;
    let (scope, indexed) = batch_scope(
        args,
        &artifact.index_path,
        &artifact.generation,
        &artifact.source_scope,
        &artifact.index_scope,
        reopen_command,
    )?;
    let options = selection_args(&artifact.selection)?;
    let window = parse_work_window(&options)?;
    let limit = opt(&options, "--limit").and_then(|value| value.parse::<usize>().ok());
    if project_selection_options(&options, window, limit) != artifact.selection {
        return Err(err("project batch reopen selection options are inconsistent"));
    }
    let layout = layout_selection(&indexed, &options)?;
    if layout_report(&layout)? != artifact.layout {
        return Err(err("project batch reopen layout differs from the saved selection"));
    }
    let selected = collect(&scope.idx, &indexed, &layout, window, limit)?;
    validate_batch_files(&scope.idx, &artifact.files, &selected.files)?;
    Ok(BatchReopenContext { scope })
}

pub(crate) fn emit_reopen<T>(
    args: &[String],
    artifact: &ProjectBatchArtifact<T>,
    summary: &BatchReopenSummary,
    command: &str,
) -> Result<()> {
    let value: Value = batch_reopen_value(artifact, summary, command);
    emit(&value, args);
    if artifact.status == "partial" || summary.stale_files > 0 {
        std::process::exit(3);
    }
    Ok(())
}

pub(crate) fn reopen_work_rows(
    context: &BatchReopenContext,
    artifact: &ProjectBatchArtifact<JournalProjection>,
) -> Result<BatchReopenSummary> {
    let projections: Vec<&JournalProjection> = artifact.accepted.iter().collect();
    crate::journal_projection::reopen_accepted_batch(
        &context.scope.idx,
        &context.scope.store,
        &context.scope.generation,
        &artifact.files,
        &projections,
    )
}

pub(crate) fn reopen_work_batch<F>(
    args: &[String],
    artifact: ProjectBatchArtifact<JournalProjection>,
    collect: F,
) -> Result<()>
where
    F: FnOnce(
        &Index,
        &IndexedJournals,
        &ase_work::layout::Selection,
        Option<Window>,
        Option<usize>,
    ) -> Result<SelectedWork>,
{
    let context = prepare_reopen(
        args,
        &artifact,
        "work project",
        "work reopen",
        collect,
    )?;
    let summary = reopen_work_rows(&context, &artifact)?;
    emit_reopen(args, &artifact, &summary, "work reopen")
}
