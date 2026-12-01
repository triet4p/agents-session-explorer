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
        other => Err(err(format!("unknown command: {other}"))),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(2);
    }
}

fn usage() {
    outln!(
        "ase (address index / derived search)\n\n\
         ase --version   print the crate build version; no index, config or network\n\n\
         ase index   [--layer address|postings|all] [--omp-root DIR]... [--codex-root DIR]\n\
                    [--index FILE] [--tool-layer off|metadata|contents] [--fail-before-publish] [--json]\n\
                    (tool layer is off by default; contents requires explicit roots)\n\
                     (--omp-root repeats; any source flag reads only named roots;\n\
                     a published generation pins its address for every reader)\n\
         ase show    <span:F:OFF:LEN|session:ID|file:N> [--role ROLE] [--ordinal A:B]\n\
                     [--explain] [--content] [--generation G] [--limit N] [--json]\n\
                     (--ordinal A:B is an inclusive 0-based file-ordinal range)\n\
         ase resolve <session:ID|span:F:L:LEN|task:TOKEN> [--filename-candidates] [--explain] [--generation G] [--json]\n\
                     (task:TOKEN reconciles a bare token across resolver signals; assignment is not motif membership)\n\
         ase verify  [--all | --sample N] [--index FILE] [--json]\n\
         ase verify  <BUNDLE-DIR> [--local-map FILE] [--verdicts FILE] [--json]\n\
         ase bench-show [--n N] [--seed N] [--index FILE] [--json]\n\
         ase search  <QUERY> [--index FILE] [--phrase] [--top-k N] [--text] [--explain] [--open-args] [--json]\n\
                     (--text is metadata-only and excludes --json, --open-args and --explain)\n\
         ase search-tool <QUERY> [--index FILE] [--phrase] [--top-k N] [--text] [--explain] [--json]\
                     (tool-postings only; never scans raw, never runs a found command; metadata-only output)\
         ase open    --event N --selector S --generation G [--index FILE] [--text]\n\
                     [--session-args] [--show-args] [--chain-args] [--content] [--json]\n\
                    (--content prints tool fields only after verification on a tool-v1 selector)\n\
         (--generation G pins the active publication for show/resolve/work session; a stale locator exits 4)\n\
         ase shingle (--hash HASH | --event N) [--json]\n\
         ase chain   from-open --event N --selector S --generation G [--index FILE]\n\
                     [--claims FILE] [--claim ID] [--filename-candidates] [--json]\n\
         ase chain   session <session:ID> [--index FILE] [--generation G]\n\
                     [--claims FILE] [--claim ID] [--filename-candidates] [--json]\n\
                    (verified open to one parent route plus opt-in, same-generation claim replay;\n\
                     claims stay advisory and never become membership)\n\
         ase bench-search [--n N] [--seed N] [--top-k N] [--source all|jsonl|zstd] [--probe TERM] [--json]\n\
         ase fixture --out DIR\n\
         ase fixture-address --out DIR\n\
         ase fixture-tool --out DIR\n\
         ase fixture-ordinal --out DIR\n\
         ase fixture-roots --out DIR\n\
         ase audit  naming [--index FILE] [--project PROJECT] [--explain] [--json]\n\
         ase audit  delegation [--index FILE] [--filename-candidates] [--explain] [--json]\n\
         ase audit  markers [--index FILE] [--explain] [--json]\n\
         ase fixture-naming --out DIR\n\
         ase fixture-delegation --out DIR\n\
         ase fixture-markers --out DIR\n\
         ase fixture-resolve --out DIR\n\
         ase fixture-dispatch --out DIR\n\
         ase fixture-delta --out DIR\n\
         ase motif  [PROJECT|TASK|TOKEN]... [--tau F] [--k-min N] [--k-max N]\n\
                     [--max-gap N] [--band N] [--max-substitutions N]\n\
                     [--null-permutations N] [--min-tasks N] [--explain] [--json]\n\
                     (PROJECT|TASK filters the project before dispatch and admits only confirmed joins;\n\
                     a bare TOKEN stays ambiguous across projects; quote 'PROJECT|4' in PowerShell)\n\
         ase export motif:<id> --out DIR --local-map FILE\n\
                     --address 'PROJECT|TASK' [--address 'PROJECT|TASK' ...] [--addresses FILE]\n\
                     [--index FILE] [--omp-root DIR] [--codex-root DIR] [--json]\n\
                     (--address repeats; --addresses FILE takes JSON strings, not inline/CSV;\n\
                     both forms combine and dedupe; 'PROJECT|TASK' needs quoting in PowerShell;\n\
                     motif:<id> must be in the pinned cohort rerun on the current publication;\n\
                     the private map stays outside the bundle)\n\
         ase import verdicts FILE --bundle DIR --local-map FILE --store FILE [--json]\
                     (reopens the bundle first; accepted assertions stay in the local store)\
         ase join skill-gap --store FILE --catalog FILE --bundle DIR --local-map FILE [--verdicts FILE] [--json]\
                     (read-only exact-catalog join of verified assertions; no store write)\
         ase adapter omp-stock (--session ID | --file N | --all) [--limit N]\n\
                     [--no-sidecars] [--out CLAIMS.json] [--explain] [--json]\n\
         ase adapter omp-stock --reopen CLAIMS.json [--claim ID] [--json]\n\
         ase adapter omp-stock labels (--session ID | --file N | --all)\n\
                     --index FILE --generation G [--out LABELS.json] [--json]\n\
         ase adapter omp-stock labels --reopen LABELS.json --index FILE --generation G [--json]\n\
                     (published generation only; labels are observations, never task identity)\n\
         ase work project [--index FILE] [--omp-root DIR] [--start ISO --end ISO]\n\
                     [--out ROWS.jsonl] [--limit N] [--layout collection|direct] [--json]\n\
                    (journals come from the index; recorded publication roots set the scope,\n\
                    --omp-root only narrows it; --layout selects a layout when evidence is mixed)\n\
         ase work session (--session ID | --file N) [--leaf ENTRY_ID]\n\
                     [--omp-root DIR] [--out PROJECTION.json] [--json]\n\
         ase work reopen PROJECTION.json [--index FILE] [--json]\n\
         ase work compare --projection ROWS.jsonl --reference SOURCES.jsonl\n\
                     [--out REPORT.json] [--json]\n\
                     (leaf-aware Turn/Episode projection; task-agnostic;\n\
                     resolver and motif membership are never read or written)\n\
         ase work delta --task TOKEN [--project PROJECT] --before SESSION --after SESSION\n\
                     [--omp-root DIR] [--out DELTA.json] [--before-out F] [--after-out F]\n\
                     (explicit attempts of one dispatch-confirmed project/task;\n\
                     task order by dispatch time, not by attempt label)\n\
         ase analytics project [--index FILE] [--omp-root DIR]... [--start ISO --end ISO]\n\
                     [--out ROWS.jsonl] [--report REPORT.json] [--limit N] [--layout collection|direct] [--json]\n\
         ase analytics project --summary [--summary-limit N] [--index FILE] [--omp-root DIR]...\n\
                     [--start ISO --end ISO] [--layout collection|direct] [--json]\n\
                    (bounded, source-path-free summary; default project report stays unchanged)\n\
         ase analytics session (--session ID | --file N) [--leaf ENTRY_ID]\n\
                     [--omp-root DIR] [--out ROW.json] [--json]\n\
         ase analytics tree --session ID [--index FILE] [--generation G]\n\
                     [--omp-root DIR]... [--view legacy|scope-aware]\n\
                     [--start ISO --end ISO] [--out REPORT.json] [--json]\n\
         ase analytics reopen ROWS.jsonl [--index FILE] [--json]\n\
         ase fixture-analytics --out DIR\n\
                     (nominal stored cost, duration vs clock union, coverage;\n\
                     no repricing and no stats.db dependency)\n\
         ase fixture-tree --out DIR\n\
         ase fixture-adapter --out DIR [--parents N]\n\
                     (N synthetic parent journals, default 1; advisory claims only;\n\
                     resolver and motif membership unchanged)\n\
         ase fixture-motif --out DIR\n\
         ase judge run --root DIR --manifest FILE --units FILE --private FILE\n\
                     --store FILE [--scope primary|unknown|all] [--only-ordinal N]...\n\
                     [--limit N] [--workspace DIR] [--verification-only]\n\
                     [--slm-runner PROG --slm-arg ARG... --slm-model-id ID\n\
                      (--slm-model-sha256 HEX | --slm-weights FILE)] [...]\n\
                     [--slm-profile NAME [--slm-api-timeout-ms N]]\n\
                     [--judge-runner ... --judge-model-id ID ...]\n\
                     [--judge-profile NAME [--judge-api-timeout-ms N]]\n\
                     [--allow-remote-session-data] [--out REPORT.json]\n\
                     (API profiles come from `ase llm`; remote egress needs opt-in)\n\
         ase judge verify --root DIR --units FILE --private FILE --store FILE\n\
                     [--include-verification]   (reopen every stored evidence span)\n\
         ase judge report --store FILE [--include-verification]\n\
         ase judge show --store FILE [--unit ID] [--decision N] [--include-verification]\n\
         ase judge fixture --out DIR   (synthetic contract fixture; no real prose)\n\
         ase judge contract-runner [--label split|continue|unknown] [--fail]\n\
                     [--model-id ID] [--model-sha256 HEX]\n\
                     (local-model protocol double for cache/contract verification)\n\
         ase llm config [--json] [--profile NAME]\n\
                     (redacted local status; no network)\n\
         ase llm config set --profile NAME --provider NAME\n\
                     [--type chat-completions|responses|decision|gemini|gemini-decision] [--endpoint URL]\n\
                     [--model MODEL] [--effort minimal|low|medium|high]\n\
                     [--use] [--json]\n\
         ase llm config use --profile NAME [--json]\n\
         ase llm config enroll --profile NAME --provider NAME\n\
                     [--type ...] [--endpoint URL] [--model MODEL] [--effort ...]\n\
                     [--use] [--json]\n\
                     (non-secret settings plus one-time hidden key input)\n\
         ase llm key set [--profile NAME] [--json]   (hidden prompt; never argv)\n\
         ase llm key clear [--profile NAME] [--json]\n\
         ase llm status [--profile NAME] [--json]\n\
         ase fixture-address --out DIR"
    );
}
