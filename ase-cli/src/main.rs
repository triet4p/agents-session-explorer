//! Command-line surface for the address index, derived search layer, task
//! resolution, work projection, judge and evidence-bundle layers.
//!
//! Decoding, addressing and projection derivation live in library crates; the
//! CLI only renders metadata and composes those layers. Command groups own
//! their parsing and output; this entry point reads argv, prints global help,
//! dispatches and reports process-level errors.

use ase_core::err;
use crate::cli_output::outln;

mod adapter;
mod adapter_labels;
mod adapter_label_extract;
mod adapter_label_schema;
mod adapter_fixture;
mod chain;
mod chain_root;
mod analytics;
mod analytics_fixture;
mod analytics_summary;
mod analytics_tree;
mod audit;
mod audit_fixture;
mod bench;
mod bundle_digest;
mod bundle_evidence;
mod bundle_input;
mod bundle_redaction;
mod bundle_report;
mod bundle_schema;
mod bundle_selector;
mod bundle_verdicts;
mod bundle_views;
mod cli_option;
mod cli_output;
mod config;
mod delegation_view;
mod export;
mod export_draft;
mod export_evidence;
mod export_guard;
mod export_policy;
mod export_query;
mod export_selection;
mod fixture;
mod fixture_dispatch;
mod fixture_chain;
mod fixture_tree;
mod fixture_ordinal;
mod fixture_roots;
mod help;
mod import;
mod index;
mod index_scope;
mod join;
mod journal_projection;
mod project_batch;
mod judge;
mod llm;
mod llm_smoke;
mod marker_audit;
mod motif;
mod motif_fixture;
mod open;
mod resolve;
mod resolve_fixture;
mod search;
mod search_tool;
mod session_nav;
mod show;
mod show_nav;
mod shingle;
mod skills;
mod verify;
mod verify_index;
mod work;
mod work_fixture;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if help::try_print(&args) {
        return;
    }

    // Only the bare top-level flag is a version request; a `--version` token
    // after a command keeps that command's own parsing and errors.
    if args.len() == 1 && args[0] == "--version" {
        outln!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.is_empty() {
        usage();
        return;
    }
    let rest = &args[1..];
    let result = match args[0].as_str() {
        "index" => index::run(rest),
        "show" => show::run(rest),
        "resolve" => resolve::run(rest),
        "verify" => verify_index::run(rest),
        "bench-show" => bench::run_show(rest),
        "fixture" => fixture::run(rest),
        "fixture-address" => fixture::run_address(rest),
        "fixture-tool" => fixture::run_tool(rest),
        "fixture-ordinal" => fixture_ordinal::run(rest),
        "fixture-roots" => fixture_roots::run(rest),
        "fixture-chain" => fixture_chain::run(rest),
        "search" => search::run(rest),
        "search-tool" => search_tool::run(rest),
        "open" => open::run(rest),
        "shingle" => shingle::run(rest),
        "bench-search" => bench::run_search(rest),
        "chain" => chain::run(rest),
        "audit" => audit::run(rest),
        "fixture-naming" => audit_fixture::run_naming(rest),
        "fixture-delegation" => audit_fixture::run_delegation(rest),
        "fixture-markers" => marker_audit::run_fixture(rest),
        "fixture-resolve" => resolve_fixture::run(rest),
        "fixture-dispatch" => fixture_dispatch::run(rest),
        "fixture-delta" => work_fixture::run(rest),
        "motif" => motif::run(rest),
        "export" => export::run(rest),
        "import" => import::run(rest),
        "join" => join::run(rest),
        "adapter" => adapter::run(rest),
        "work" => work::run(rest),
        "analytics" => analytics::run(rest),
        "judge" => judge::run(rest),
        "llm" => llm::run(rest),
        "fixture-analytics" => analytics_fixture::run(rest),
        "fixture-adapter" => adapter_fixture::run(rest),
        "fixture-motif" => motif_fixture::run(rest),
        "fixture-tree" => fixture_tree::run(rest),
        "skills" => skills::run(rest),
        other => Err(err(format!("unknown command: {other}"))),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(2);
    }
}

fn usage() {
    outln!("ase (address index / derived search)");
    outln!();
    outln!("Usage:");
    outln!("  ase <command> [options]");
    outln!("  ase <group> <command> [options]");
    outln!("  ase <command> --help");
    outln!("  ase --version   print the crate build version; no index, config or network");
    outln!();
    crate::help::print_children(&[]);
    outln!();
    outln!("Run `ase <command> --help` for its scope and options; groups list their");
    outln!("commands. A `--version` token after a command is not a version request.");
}
