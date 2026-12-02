//! `ase analytics` — runtime cost, duration and coverage reporting.
//!
//! Owns the command router, period selection and projection of journal turns
//! into analytics rows. Shared projection helpers live with the work command;
//! synthetic fixtures stay beside the rule they exercise.

use ase_core::{err, RawStore, Result};
use ase_work::{aggregate, reconciled, JournalAnalytics};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::fs;
use crate::config;
use crate::journal_projection::{
    complete_project_batch, layout_report, layout_selection, load_work, parse_batch_report,
    parse_work_window, project_batch_view, project_selection_options, project_work_file, work_file,
    read_jsonl_bytes, validate_work_projection, write_batch_report, SelectedWork, WorkFile,
    PROJECT_BATCH_SCHEMA,
};
use crate::cli_option::{has, opt, positional};
use crate::cli_output::{emit, outln};
use crate::show::unique_session;
use crate::index_scope::{self, IndexedJournals};

/// Session-level reports keep deriving their label from the recorded tree path.
fn analytics_project_of_tree(tree_relpath: &str) -> Option<String> {
    tree_relpath
        .split('/')
        .next()
        .filter(|segment| !segment.is_empty())
        .map(str::to_string)
}

// -------------------------------------------------------- runtime analytics

pub(crate) fn analytics_usage() {
    crate::help::print_entry_header(&["analytics"]);
    outln!();
    crate::help::print_children(&["analytics"]);
    outln!();
    outln!(
        "ase analytics project [--index FILE] [--omp-root DIR]... [--start ISO --end ISO]\n\
         [--out ROWS.jsonl] [--report REPORT.json] [--limit N] [--layout collection|direct] [--json]\n\
         [--skip-stale-files --batch-report REPORT.json]\n\
         ase analytics project --summary [--summary-limit N] [--index FILE] [--omp-root DIR]...\n\
         [--start ISO --end ISO] [--layout collection|direct]\n\
         [--skip-stale-files --batch-report REPORT.json] [--json]\n\
         (summary is bounded; skipped files require the reopenable batch report)\n\
         ase analytics session (--session ID | --file N) [--leaf ENTRY_ID] [--index FILE]\n\
         [--omp-root DIR] [--out ROW.json] [--json]\n\
         ase analytics tree --session ID [--index FILE] [--generation G]\n\
         [--omp-root DIR]... [--view legacy|scope-aware] [--start ISO --end ISO]\n\
         [--out REPORT.json] [--json]\n\
         (one pinned command composes verified root and parent headers with tree\n\
         totals, coverage, exclusions and reopen locators)\n\
         ase analytics reopen ROWS.jsonl|BATCH.json [--index FILE] [--json]\n\
         ase fixture-analytics --out DIR"
    );
}

pub fn run(args: &[String]) -> Result<()> {
    let Some(sub) = args.first().map(String::as_str) else {
        analytics_usage();
        return Err(err("analytics needs project, session, tree or reopen"));
    };
    let rest = &args[1..];
    if matches!(sub, "--help" | "-h") {
        analytics_usage();
        return Ok(());
    }
    match sub {
        "project" => cmd_analytics_project(rest),
        "session" => cmd_analytics_session(rest),
        "reopen" => cmd_analytics_reopen(rest),
        "tree" => crate::analytics_tree::run(rest),
        other => Err(err(format!("unknown analytics command: {other}"))),
    }
}




/// Analytics window selection follows the contracted `message.timestamp`
/// period field, not the session-header event time. A root journal that began
/// before the window can carry in-window turns, so a scoped analytics run
/// projects every root (and its subagents) with complete branch context;
/// `aggregate` builds its `period` totals from in-window turns only.
/// `ase work project` keeps its separate header-time selection contract.
fn collect_analytics_files(
    indexed: &IndexedJournals,
    layout: &ase_work::layout::Selection,
    limit: Option<usize>,
) -> Result<SelectedWork> {
    let mut roots: std::collections::BTreeMap<String, WorkFile> =
        std::collections::BTreeMap::new();
    let mut subagents: Vec<WorkFile> = Vec::new();
    let mut scanned = 0u64;
    for item in &layout.files {
        let file = work_file(indexed, item)?;
        if file.layout.kind == "root" {
            scanned += 1;
            roots.insert(item.tree_key.clone(), file);
        } else {
            subagents.push(file);
        }
    }
    let selected_trees: std::collections::BTreeSet<String> = roots.keys().cloned().collect();
    let mut files: Vec<WorkFile> = roots.into_values().collect();
    for sub in subagents {
        if selected_trees.contains(&sub.tree_key) {
            files.push(sub);
        }
    }
    files.sort_by(|a, b| a.rel.as_bytes().cmp(b.rel.as_bytes()));
    if let Some(limit) = limit {
        files.truncate(limit);
    }
    Ok(SelectedWork {
        files,
        root_journals_scanned: scanned,
        root_journals_selected: scanned,
        root_journals_outside_window: 0,
        root_journals_missing_header: 0,
        index_files_omp: indexed.report["index_files_omp"].as_u64().unwrap_or(0),
        index_files_in_scope: indexed.report["index_files_in_scope"].as_u64().unwrap_or(0),
        index_files_outside_scope: indexed.report["index_files_outside_scope"].as_u64().unwrap_or(0),
        layout_unclassified: layout.rejected.len() as u64,
        layout_orphan_children: layout.rejected.iter().filter(|r| r.reason == "orphan_child").count() as u64,
        layout_rejected: layout.rejected.len() as u64,
    })
}


fn cmd_analytics_project(args: &[String]) -> Result<()> {
    let summary = has(args, "--summary");
    let summary_limit = if summary {
        if has(args, "--limit") {
            return Err(err("--limit cannot be combined with --summary; use --summary-limit"));
        }
        if has(args, "--out") {
            return Err(err("--out writes detailed rows and cannot be combined with --summary"));
        }
        Some(crate::analytics_summary::parse_limit(args)?)
    } else {
        if has(args, "--summary-limit") {
            return Err(err("--summary-limit requires --summary"));
        }
        None
    };
    let skip_snapshot_mismatch = has(args, "--skip-stale-files");
    let batch_report = if has(args, "--batch-report") {
        Some(opt(args, "--batch-report").ok_or_else(|| err("--batch-report needs FILE"))?)
    } else {
        None
    };
    if skip_snapshot_mismatch && batch_report.is_none() {
        return Err(err("--skip-stale-files requires --batch-report FILE for pinned reopen"));
    }
    for output in [opt(args, "--out"), opt(args, "--report")] {
        if batch_report
            .as_deref()
            .is_some_and(|path| output.as_deref() == Some(path))
        {
            return Err(err("--batch-report must use a different file from --out and --report"));
        }
    }
    let scope = index_scope::load(args, "analytics project")?;
    let indexed = index_scope::indexed_journals(&scope)?;
    let layout = layout_selection(&indexed, args)?;
    let layout_value = layout_report(&layout)?;
    let window = parse_work_window(args)?;
    let limit = opt(args, "--limit").and_then(|s| s.parse::<usize>().ok());
    let selected = collect_analytics_files(&indexed, &layout, limit)?;
    let selection = project_selection_options(args, window, limit);
    let results = selected
        .files
        .par_iter()
        .map(|file| project_work_file(&scope.idx, &scope.store, file, &scope.generation, window))
        .collect::<Vec<_>>();
    let mut batch = complete_project_batch(
        &scope.idx,
        &selected.files,
        results,
        skip_snapshot_mismatch,
    )?;
    let projected = std::mem::take(&mut batch.accepted);
    let rows: Vec<JournalAnalytics> = projected
        .iter()
        .zip(batch.accepted_files.iter())
        .map(|(item, file)| {
            let mut row = JournalAnalytics::new(item.projection.clone(), Some(file.project.clone()));
            if layout.mode == ase_work::layout::DIRECT {
                row.project_source = ase_work::DIRECT_PROJECT_PROVENANCE.to_string();
            }
            row
        })
        .collect();
    let report = aggregate(&rows);
    let ok = reconciled(&report);
    let opt_in = skip_snapshot_mismatch || batch_report.is_some();
    let batch_value = opt_in.then(|| {
        project_batch_view(&batch, skip_snapshot_mismatch, batch_report.as_deref())
    });

    if let Some(out) = opt(args, "--out") {
        let mut content = String::new();
        for row in &rows {
            content.push_str(
                &serde_json::to_string(row)
                    .map_err(|e| err(format!("serialize analytics row: {e}")))?,
            );
            content.push('\n');
        }
        fs::write(&out, content).map_err(|e| err(format!("write analytics rows {out}: {e}")))?;
    }
    if let Some(out) = opt(args, "--report") {
        let mut report_value = serde_json::to_value(&report)
            .map_err(|e| err(format!("serialize analytics report: {e}")))?;
        if let Some(batch) = &batch_value {
            report_value["command"] = json!("analytics project");
            report_value["status"] = json!(if batch["status"] == "partial" {
                "partial"
            } else if ok {
                "ok"
            } else {
                "reconciliation_failed"
            });
            report_value["reconciliation_status"] =
                json!(if ok { "ok" } else { "reconciliation_failed" });
            report_value["source_scope"] = scope.report.clone();
            report_value["index_scope"] = indexed.report.clone();
            report_value["layout"] = layout_value.clone();
            report_value["batch"] = batch.clone();
        }
        let content = if batch_value.is_some() {
            serde_json::to_vec_pretty(&report_value)
        } else {
            serde_json::to_vec_pretty(&report)
        }
        .map_err(|e| err(format!("serialize analytics report: {e}")))?;
        fs::write(&out, content).map_err(|e| err(format!("write analytics report {out}: {e}")))?;
    }

    let write_batch = |value: &Value| -> Result<()> {
        let Some(path) = batch_report.as_deref() else {
            return Ok(());
        };
        let artifact = json!({
            "schema": PROJECT_BATCH_SCHEMA,
            "command": "analytics project",
            "index_path": crate::index::index_path(args).to_string_lossy().into_owned(),
            "generation": &scope.generation,
            "source_scope": &scope.report,
            "index_scope": &indexed.report,
            "layout": &layout_value,
            "selection": &selection,
            "status": &value["batch"]["status"],
            "policy": &value["batch"]["policy"],
            "coverage": &batch.coverage,
            "files": &batch.files,
            "report": value,
            "accepted": &rows
        });
        write_batch_report(path, artifact)?;
        Ok(())
    };

    if let Some(summary_limit) = summary_limit {
        let index_label = crate::index::index_path(args).to_string_lossy().into_owned();
        let mut value = crate::analytics_summary::build(
            &scope.idx,
            &scope.store,
            &scope.generation,
            &index_label,
            scope.report["source"].as_str() == Some("publication"),
            &scope.report,
            &indexed,
            &layout,
            &selected,
            &batch.accepted_files,
            &projected,
            window,
            summary_limit,
            ok,
        )?;
        if let Some(batch) = &batch_value {
            value["batch"] = batch.clone();
            value["reconciliation_status"] =
                json!(if ok { "ok" } else { "reconciliation_failed" });
            if batch["status"] == "partial" {
                value["status"] = json!("partial");
            }
        }
        write_batch(&value)?;
        emit(&value, args);
        if !ok || batch.coverage.skipped_files > 0 {
            std::process::exit(3);
        }
        return Ok(());
    }

    let mut value = serde_json::to_value(&report)
        .map_err(|e| err(format!("render analytics report: {e}")))?;
    value["command"] = json!("analytics project");
    value["status"] = json!(if ok { "ok" } else { "reconciliation_failed" });
    value["generation"] = json!(&scope.generation);
    value["source_scope"] = scope.report.clone();
    value["index_scope"] = indexed.report.clone();
    value["layout"] = layout_value.clone();
    value["applied_filters"] = scope.report["filter_roots"].clone();
    value["selection"] = json!({
        "scanned": selected.root_journals_scanned,
        "selected": selected.root_journals_selected,
        "outside_window": selected.root_journals_outside_window,
        "missing_header": selected.root_journals_missing_header,
        "index_files_omp": selected.index_files_omp,
        "index_files_in_scope": selected.index_files_in_scope,
        "index_files_outside_scope": selected.index_files_outside_scope,
        "layout_unclassified": selected.layout_unclassified,
        "layout_orphan_children": selected.layout_orphan_children,
        "layout_rejected": selected.layout_rejected,
        "root_selection": "all-root-journals; period totals filtered on message.timestamp"
    });
    if let Some(batch) = &batch_value {
        value["batch"] = batch.clone();
        value["reconciliation_status"] = json!(if ok {
            "ok"
        } else {
            "reconciliation_failed"
        });
        if batch["status"] == "partial" {
            value["status"] = json!("partial");
        }
    }
    if !has(args, "--json") {
        value["buckets"] = json!([]);
    }
    write_batch(&value)?;
    emit(&value, args);
    if !ok || batch.coverage.skipped_files > 0 {
        std::process::exit(3);
    }
    Ok(())
}


fn cmd_analytics_session(args: &[String]) -> Result<()> {
    let (idx, store, generation) = load_work(args)?;
    let omp_root = opt(args, "--omp-root").unwrap_or_else(|| config::omp_root());
    let file_id = if let Some(session) = opt(args, "--session") {
        let session_idx = unique_session(&idx, &session)?;
        idx.session(session_idx)?.file()
    } else if let Some(file) = opt(args, "--file").and_then(|s| s.parse::<u32>().ok()) {
        file
    } else {
        return Err(err("analytics session needs --session ID or --file N"));
    };
    let view = idx.file(file_id)?;
    let rel_opt = ase_work::relpath(view.path(), &omp_root);
    let rel = rel_opt
        .clone()
        .unwrap_or_else(|| ase_work::util::slash_path(view.path()));
    let bytes = store.bytes(file_id)?;
    let sha = ase_work::sha256_hex(&bytes);
    let sid = ase_work::source_id(&rel);
    let leaf = opt(args, "--leaf");
    let options = ase_work::ProjectOptions {
        file_id,
        path: view.path(),
        source_id: &sid,
        generation: &generation,
        sha256: &sha,
        event_base: view.event_start(),
        explicit_leaf: leaf.as_deref(),
        window: None,
    };
    let projection = ase_work::project_bytes(&options, &bytes)?;
    validate_work_projection(&idx, &projection)?;
    let project = rel_opt.as_deref().and_then(analytics_project_of_tree);
    let row = JournalAnalytics::new(projection, project);
    if let Some(out) = opt(args, "--out") {
        let content = serde_json::to_vec_pretty(&row)
            .map_err(|e| err(format!("serialize analytics row: {e}")))?;
        fs::write(&out, content).map_err(|e| err(format!("write analytics row {out}: {e}")))?;
    }
    let report = aggregate(&[row.clone()]);
    let mut value = serde_json::to_value(&row)
        .map_err(|e| err(format!("render analytics row: {e}")))?;
    value["command"] = json!("analytics session");
    value["reconciliation"] = serde_json::to_value(&report.reconciliation)
        .map_err(|e| err(format!("render reconciliation: {e}")))?;
    emit(&value, args);
    Ok(())
}


fn cmd_analytics_reopen(args: &[String]) -> Result<()> {
    let path = positional(args)
        .or_else(|| opt(args, "--projection"))
        .ok_or_else(|| err("analytics reopen needs ROWS.jsonl or BATCH.json"))?;
    let bytes = fs::read(&path).map_err(|e| err(format!("read {path}: {e}")))?;
    if let Some(artifact) = parse_batch_report::<JournalAnalytics>(&bytes, &path)? {
        let context = crate::project_batch::prepare_reopen(
            args,
            &artifact,
            "analytics project",
            "analytics reopen",
            |_idx, indexed, layout, _window, limit| {
                collect_analytics_files(indexed, layout, limit)
            },
        )?;
        let projections: Vec<_> = artifact
            .accepted
            .iter()
            .map(|row| &row.projection)
            .collect();
        let summary = crate::journal_projection::reopen_accepted_batch(
            &context.scope.idx,
            &context.scope.store,
            &context.scope.generation,
            &artifact.files,
            &projections,
        )?;
        return crate::project_batch::emit_reopen(
            args,
            &artifact,
            &summary,
            "analytics reopen",
        );
    }
    let rows: Vec<JournalAnalytics> = read_jsonl_bytes(&path, &bytes)?;
    let (idx, store, generation) = load_work(args)?;
    let mut checked = 0u64;
    let mut verified = 0u64;
    let mut stale = 0u64;
    let mut evidence_checked = 0u64;
    let mut evidence_verified = 0u64;
    let mut runtime_checked = 0u64;
    let mut runtime_verified = 0u64;
    let mut failures: Vec<String> = Vec::new();
    for row in &rows {
        checked += 1;
        let projection = &row.projection;
        let view = idx.file(projection.file_id)?;
        let path_ok = view.path() == projection.path;
        let raw = store.bytes(projection.file_id)?;
        let report = if path_ok {
            ase_work::reopen_bytes(projection, &raw, &generation)
        } else {
            let mut report = ase_work::ReopenReport {
                status: "stale".to_string(),
                generation: generation.clone(),
                file_id: projection.file_id,
                source_id: projection.source_id.clone(),
                ..ase_work::ReopenReport::default()
            };
            report
                .errors
                .push("file_mapping_mismatch:index maps this file id to another path".to_string());
            report
        };
        evidence_checked += report.evidence_checked as u64;
        evidence_verified += report.evidence_verified as u64;
        runtime_checked += report.runtime_checked as u64;
        runtime_verified += report.runtime_verified as u64;
        if report.status == "verified" {
            verified += 1;
        } else {
            stale += 1;
            failures.push(format!(
                "{}:{}:{}",
                row.source_id,
                report.status,
                report.errors.join(";")
            ));
        }
    }
    let value = json!({
        "command": "analytics reopen",
        "status": if stale == 0 { "verified" } else { "stale" },
        "generation": generation,
        "files_checked": checked,
        "files_verified": verified,
        "files_stale": stale,
        "evidence_checked": evidence_checked,
        "evidence_verified": evidence_verified,
        "runtime_checked": runtime_checked,
        "runtime_verified": runtime_verified,
        "failures_shown": failures.len().min(20),
        "failures": &failures[..failures.len().min(20)]
    });
    emit(&value, args);
    if stale > 0 {
        std::process::exit(3);
    }
    Ok(())
}
