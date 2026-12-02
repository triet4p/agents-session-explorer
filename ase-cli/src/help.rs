//! Context-aware help for the CLI command tree.
//!
//! A help request is decided from argv alone. It is recognized only where a
//! flag is expected and only on a known command path, then prints that
//! command's usage to stdout. It never opens an index, reads configuration or
//! credentials, prompts, writes a file or opens a socket. Value positions are
//! skipped, so a value that resembles a help flag stays an ordinary value.

use crate::cli_output::outln;

const TOP_LEVEL: &[&str] = &[
    "index", "show", "resolve", "verify", "bench-show", "fixture", "fixture-address",
    "fixture-roots", "fixture-tool", "fixture-ordinal",
    "search-tool",
    "search", "open", "chain", "shingle", "bench-search", "audit", "fixture-naming",
    "fixture-delegation", "fixture-markers", "fixture-resolve", "fixture-dispatch",
    "fixture-delta", "motif", "export", "import", "join", "adapter", "work",
    "analytics", "judge", "llm", "fixture-analytics", "fixture-adapter",
    "fixture-motif", "fixture-chain", "fixture-tree",
    "skills",
];

const CHILDREN: &[(&[&str], &[&str])] = &[
    (&["audit"], &["naming", "delegation", "markers"]),
    (&["adapter"], &["omp-stock"]),
    (&["adapter", "omp-stock"], &["labels"]),
    (&["chain"], &["from-open", "session"]),
    (&["work"], &["project", "session", "reopen", "compare", "delta"]),
    (&["analytics"], &["project", "session", "tree", "reopen"]),
    (&["import"], &["verdicts"]),
    (&["join"], &["skill-gap"]),
    (
        &["judge"],
        &["run", "verify", "report", "show", "fixture", "contract-runner"],
    ),
    (&["llm"], &["config", "key", "status", "smoke"]),
    (&["llm", "config"], &["set", "use", "enroll"]),
    (&["llm", "key"], &["set", "clear"]),
    (&["skills"], &["install"]),
];

/// Flags whose next token is a value. A help-shaped token in that position is
/// not a help request; it must reach the command's own validation.
const VALUE_FLAGS: &[&str] = &[
    "--layer", "--tool-layer", "--omp-root", "--codex-root", "--index", "--sample", "--n",
    "--seed", "--top-k", "--event", "--selector", "--generation", "--hash", "--max-content-chars",
    "--source", "--probe", "--out", "--project", "--role", "--ordinal", "--tau",
    "--k-min", "--k-max", "--max-gap", "--band", "--max-substitutions",
    "--null-permutations", "--min-tasks", "--address", "--addresses",
    "--local-map", "--verdicts", "--bundle", "--store", "--catalog", "--limit", "--batch-report",
    "--parents", "--session", "--file",
    "--reopen", "--claim", "--claims", "--start", "--end", "--leaf", "--before", "--after",
    "--task", "--reference", "--report", "--scope", "--only-ordinal",
    "--workspace", "--slm-runner", "--slm-arg", "--slm-model-id",
    "--slm-model-sha256", "--slm-weights", "--slm-profile",
    "--slm-api-timeout-ms", "--judge-runner", "--judge-model-id",
    "--judge-profile", "--judge-api-timeout-ms", "--profile", "--provider",
    "--type", "--endpoint", "--model", "--effort", "--timeout-ms", "--label",
];
/// One line per command path. A parent listing renders the direct children of
/// its own path from this table, and every entry help starts with the same
/// summary, so selection text and per-command help cannot drift apart.
struct CommandHelp {
    path: &'static [&'static str],
    summary: &'static str,
}

const COMMANDS: &[CommandHelp] = &[
    CommandHelp { path: &["index"], summary: "build the address layer and the optional postings layer from selected roots" },
    CommandHelp { path: &["show"], summary: "reopen one indexed block and report its verification evidence" },
    CommandHelp { path: &["resolve"], summary: "resolve a session id, span, or task token to indexed metadata" },
    CommandHelp { path: &["verify"], summary: "re-read indexed spans or reopen an evidence bundle" },
    CommandHelp { path: &["bench-show"], summary: "time indexed block reopening on synthetic selections" },
    CommandHelp { path: &["fixture"], summary: "write synthetic OMP and Codex journals below --out" },
    CommandHelp { path: &["fixture-address"], summary: "write synthetic address-layer journals below --out" },
    CommandHelp { path: &["fixture-roots"], summary: "write synthetic multi-root layouts for explicit root selection" },
    CommandHelp { path: &["fixture-tool"], summary: "write synthetic tool-call journals below --out" },
    CommandHelp { path: &["fixture-ordinal"], summary: "write synthetic journals for ordinal navigation windows" },
    CommandHelp { path: &["search"], summary: "search derived prose postings for metadata-only hits" },
    CommandHelp { path: &["search-tool"], summary: "search the opt-in tool postings layer for metadata-only hits" },
    CommandHelp { path: &["open"], summary: "reopen one block by event and selector on a pinned generation" },
    CommandHelp { path: &["chain"], summary: "follow a verified hit to a parent route and advisory claims" },
    CommandHelp { path: &["shingle"], summary: "locate indexed events by content hash or event number" },
    CommandHelp { path: &["bench-search"], summary: "time derived search over fixed synthetic probes" },
    CommandHelp { path: &["audit"], summary: "read-only naming, delegation, and marker audits" },
    CommandHelp { path: &["fixture-naming"], summary: "write synthetic naming cases below --out" },
    CommandHelp { path: &["fixture-delegation"], summary: "write synthetic delegation cases below --out" },
    CommandHelp { path: &["fixture-markers"], summary: "write synthetic marker cases below --out" },
    CommandHelp { path: &["fixture-resolve"], summary: "write synthetic resolver cases below --out" },
    CommandHelp { path: &["fixture-dispatch"], summary: "write synthetic dispatch cases below --out" },
    CommandHelp { path: &["fixture-delta"], summary: "write synthetic work-delta cases below --out" },
    CommandHelp { path: &["motif"], summary: "find task motifs from dispatch-confirmed joins" },
    CommandHelp { path: &["export"], summary: "export one motif cohort as a path-free evidence bundle" },
    CommandHelp { path: &["import"], summary: "import verdicts into the local assertion store" },
    CommandHelp { path: &["join"], summary: "join verified assertions against an exact task catalog" },
    CommandHelp { path: &["adapter"], summary: "observe OMP stock adapter claims and published labels" },
    CommandHelp { path: &["work"], summary: "project, reopen, compare, and diff journal attempts" },
    CommandHelp { path: &["analytics"], summary: "project stored cost and duration analytics" },
    CommandHelp { path: &["judge"], summary: "run offline evaluation through local runners or API profiles" },
    CommandHelp { path: &["llm"], summary: "configure local model profiles and credentials" },
    CommandHelp { path: &["fixture-analytics"], summary: "write synthetic analytics fixtures below --out" },
    CommandHelp { path: &["fixture-adapter"], summary: "write synthetic adapter fixtures below --out" },
    CommandHelp { path: &["fixture-motif"], summary: "write synthetic motif fixtures below --out" },
    CommandHelp { path: &["fixture-chain"], summary: "write synthetic chain fixtures below --out" },
    CommandHelp { path: &["fixture-tree"], summary: "write synthetic session-tree fixtures below --out" },
    CommandHelp { path: &["skills"], summary: "install the Agent Skills bundled with this executable" },
    CommandHelp { path: &["audit", "naming"], summary: "audit recorded naming rules and their evidence" },
    CommandHelp { path: &["audit", "delegation"], summary: "audit recorded parentSession delegation links" },
    CommandHelp { path: &["audit", "markers"], summary: "audit verified prose markers without assigning identity" },
    CommandHelp { path: &["adapter", "omp-stock"], summary: "scan or reopen advisory OMP stock claims" },
    CommandHelp { path: &["adapter", "omp-stock", "labels"], summary: "observe published OMP label fields without linking" },
    CommandHelp { path: &["chain", "from-open"], summary: "reopen one verified block and its opt-in claim replay" },
    CommandHelp { path: &["chain", "session"], summary: "reopen a session header and its parent route" },
    CommandHelp { path: &["work", "project"], summary: "project selected journals into turn and episode rows" },
    CommandHelp { path: &["work", "session"], summary: "project one session leaf-aware into verified rows" },
    CommandHelp { path: &["work", "reopen"], summary: "reopen a work projection or batch report" },
    CommandHelp { path: &["work", "compare"], summary: "compare a projection against reference cost sources" },
    CommandHelp { path: &["work", "delta"], summary: "diff one task's explicit attempts before and after" },
    CommandHelp { path: &["analytics", "project"], summary: "project stored cost and duration rows for a scope" },
    CommandHelp { path: &["analytics", "session"], summary: "project one session's stored cost and duration" },
    CommandHelp { path: &["analytics", "tree"], summary: "project a verified session tree with totals and coverage" },
    CommandHelp { path: &["analytics", "reopen"], summary: "reopen an analytics projection or batch report" },
    CommandHelp { path: &["import", "verdicts"], summary: "import verdict assertions into the local store" },
    CommandHelp { path: &["join", "skill-gap"], summary: "join verified assertions with an exact task catalog" },
    CommandHelp { path: &["judge", "run"], summary: "run offline evaluation units through a local or API model" },
    CommandHelp { path: &["judge", "verify"], summary: "reopen every stored judge evidence span" },
    CommandHelp { path: &["judge", "report"], summary: "render the stored judge decisions" },
    CommandHelp { path: &["judge", "show"], summary: "show stored judge units and decisions" },
    CommandHelp { path: &["judge", "fixture"], summary: "write a synthetic judge contract fixture" },
    CommandHelp { path: &["judge", "contract-runner"], summary: "act as a local judge protocol double" },
    CommandHelp { path: &["llm", "config"], summary: "inspect or change non-secret model profiles" },
    CommandHelp { path: &["llm", "config", "set"], summary: "define one profile from explicit non-secret settings" },
    CommandHelp { path: &["llm", "config", "use"], summary: "select the active model profile" },
    CommandHelp { path: &["llm", "config", "enroll"], summary: "define a profile and read its key from hidden input" },
    CommandHelp { path: &["llm", "key"], summary: "store or clear a profile credential" },
    CommandHelp { path: &["llm", "key", "set"], summary: "read one credential from hidden input and store it" },
    CommandHelp { path: &["llm", "key", "clear"], summary: "remove the stored credential for a profile" },
    CommandHelp { path: &["llm", "status"], summary: "report redacted profile and credential status" },
    CommandHelp { path: &["llm", "smoke"], summary: "send one fixed synthetic call and report the result" },
    CommandHelp { path: &["skills", "install"], summary: "install or upgrade the bundled skill set below the current directory" },
];

fn summary(path: &[&str]) -> Option<&'static str> {
    COMMANDS
        .iter()
        .find(|entry| entry.path == path)
        .map(|entry| entry.summary)
}

/// First line of an entry's own help.
pub(crate) fn print_entry_header(path: &[&str]) {
    match summary(path) {
        Some(summary) => outln!("ase {} - {summary}", path.join(" ")),
        None => outln!("ase {}", path.join(" ")),
    }
}

/// Direct children of `prefix` as full command paths with their summaries.
pub(crate) fn print_children(prefix: &[&str]) {
    let entries: Vec<&CommandHelp> = COMMANDS
        .iter()
        .filter(|entry| entry.path.len() == prefix.len() + 1 && entry.path.starts_with(prefix))
        .collect();
    if entries.is_empty() {
        return;
    }
    outln!("Commands:");
    for entry in entries {
        outln!("  ase {} - {}", entry.path.join(" "), entry.summary);
    }
}

fn children_of(path: &[&str]) -> Option<&'static [&'static str]> {
    CHILDREN
        .iter()
        .find(|(parent, _)| *parent == path)
        .map(|(_, children)| *children)
}

/// Consume only the command names at the head of argv. An unknown group child
/// marks the path invalid so `--help` cannot turn a bad command into success.
fn command_path(args: &[String]) -> (Vec<&str>, bool) {
    let mut path: Vec<&str> = Vec::new();
    let Some(first) = args.first() else {
        return (path, false);
    };
    if !TOP_LEVEL.contains(&first.as_str()) {
        return (path, true);
    }
    path.push(first.as_str());
    let mut at = 1;
    while let Some(children) = children_of(&path) {
        let Some(next) = args.get(at) else {
            break;
        };
        if next.starts_with('-') {
            break;
        }
        if !children.contains(&next.as_str()) {
            return (path, true);
        }
        path.push(next.as_str());
        at += 1;
    }
    (path, false)
}

/// Look for a help flag at flag positions after `start`.
fn help_in_flags(args: &[String], start: usize) -> bool {
    let mut at = start;
    let mut positional_only = false;
    while at < args.len() {
        let token = args[at].as_str();
        if positional_only {
            at += 1;
            continue;
        }
        if token == "--" {
            positional_only = true;
            at += 1;
            continue;
        }
        if token == "--help" || token == "-h" {
            return true;
        }
        if VALUE_FLAGS.contains(&token) {
            at += 2;
            continue;
        }
        at += 1;
    }
    false
}

/// Grammar-aware replacement for a raw `--help` search inside a command.
pub(crate) fn has_help(args: &[String]) -> bool {
    help_in_flags(args, 0)
}

/// Print help for the known command path in argv, if argv asks for it.
pub(crate) fn try_print(args: &[String]) -> bool {
    let Some(first) = args.first() else {
        return false;
    };
    if first == "--help" || first == "-h" {
        crate::usage();
        return true;
    }
    let (path, invalid) = command_path(args);
    if invalid || !help_in_flags(args, path.len()) {
        return false;
    }
    print_usage(&path);
    true
}

const VERIFY_USAGE: &str = "ase verify [--all | --sample N] [--index FILE] [--json]\n\
     ase verify <BUNDLE-DIR> [--local-map FILE] [--verdicts FILE] [--json]\n\
     (all/sample re-read pinned spans; a positional directory reopens an evidence bundle)";
const SHOW_USAGE: &str = "ase show <span:F:OFF:LEN|session:ID|file:N> [--role ROLE] [--ordinal A:B]\n\
     [--explain] [--content] [--max-content-chars N] [--generation G] [--limit N] [--json]\n\
     (--max-content-chars requires --content and accepts a non-negative integer;\n\
     it limits each content value by Unicode scalar values after full-span verification;\n\
     without the option, content and metadata-only defaults are unchanged;\n\
     --generation G pins the active publication; a stale locator exits 4)";
const RESOLVE_USAGE: &str =
    "ase resolve <session:ID|span:F:L:LEN|task:TOKEN> [--filename-candidates] [--explain] [--generation G] [--json]\n\
     (--filename-candidates is session-only and reports indexed OMP basename candidates without linking them;\n\
     --generation G pins the active publication; a stale locator exits 4)\n\
     (session:ID resolves the declared parent by exact id inside one provider namespace or by\n\
     lexical full-path equality; ambiguous, self and unsupported path forms stay unlinked and\n\
     reverse child links exist only for linked declarations)\n\
     (task:TOKEN reconciles a bare token through naming, markers, delegation, path and dispatch signals;\n\
     an assigned result is not motif membership and carries no motif sample guarantee)";
const BENCH_SHOW_USAGE: &str = "ase bench-show [--n N] [--seed N] [--index FILE] [--json]\n\
     (reopens synthetic selections on the published index; read-only, no source write)";
const BENCH_SEARCH_USAGE: &str =
    "ase bench-search [--n N] [--seed N] [--top-k N] [--source all|jsonl|zstd] [--favour TERM] [--json]\n\
     (fixed synthetic probes over the published index; read-only, no source write)";
const SHINGLE_USAGE: &str = "ase shingle (--hash HASH | --event N) [--json]\n\
     (reports indexed coordinates only; no raw span or prose is printed)";
const FIXTURE_USAGE: &str = "ase fixture --out DIR\n\
     (writes only below --out; synthetic identifiers and tokens, never a real journal)";
const FIXTURE_ADDRESS_USAGE: &str = "ase fixture-address --out DIR\n\
     (writes only below --out; synthetic address-layer journals)";
const FIXTURE_TOOL_USAGE: &str = "ase fixture-tool --out DIR\n\
     (writes only below --out; synthetic tool calls and results)";

const AUDIT_USAGE: &str = "ase audit naming [--index FILE] [--project PROJECT] [--explain] [--json]\n\
     ase audit delegation [--index FILE] [--filename-candidates] [--explain] [--json]\n\
     ase audit markers [--index FILE] [--explain] [--json]";
const AUDIT_NAMING_USAGE: &str = "ase audit naming [--index FILE] [--project PROJECT] [--explain] [--json]\n\
     (metadata-only naming evidence; no raw span, postings, or model call)";
const AUDIT_DELEGATION_USAGE: &str = "ase audit delegation [--index FILE] [--filename-candidates] [--explain] [--json]\n\
     (exact id inside one provider namespace or lexical full-path equality; relative, drive-relative,\n\
     verbatim and ambiguous // path forms stay unlinked_unsupported; metadata only, no raw read)\n\
     (--filename-candidates adds indexed OMP basename candidates only; no link or locator is inferred)";
const AUDIT_MARKERS_USAGE: &str = "ase audit markers [--index FILE] [--explain] [--json]\n\
     (verified marker observations only; no task identity or membership is assigned)";
const MOTIF_USAGE: &str = "ase motif [PROJECT|TASK|TOKEN]... [--tau F] [--k-min N] [--k-max N]\n\
     [--max-gap N] [--band N] [--max-substitutions N]\n\
     [--null-permutations N] [--min-tasks N] [--explain] [--json]\n\
     (PROJECT|TASK filters the project before dispatch and admits only confirmed joins per attempt;\n\
     a bare TOKEN stays ambiguous when two projects share it; naming, markers, paths and claims\n\
     never create membership; quote 'PROJECT|4' in PowerShell)";
const EXPORT_USAGE: &str = "ase export motif:<id> --out DIR --local-map FILE\n\
     --address 'PROJECT|TASK' [--address 'PROJECT|TASK' ...] [--addresses FILE]\n\
     [--index FILE] [--omp-root DIR] [--codex-root DIR] [--json]\n\
     (--address repeats; --addresses FILE is a JSON array of strings or an object with an\n\
     `addresses` array of strings, not inline/CSV; both forms combine and dedupe before resolve;\n\
     every address needs a full project/task key; quote '|' in PowerShell; the private map stays\n\
     outside the bundle; motif:<id> must come from the pinned query rerun for this cohort\n\
     on the current publication, not an arbitrary occurrence id)";
const IMPORT_USAGE: &str = "ase import verdicts FILE --bundle DIR --local-map FILE --store FILE [--json]\n\
     (reopens the bundle first; accepted assertions stay in the local store)";
const JOIN_USAGE: &str = "ase join skill-gap --store FILE --catalog FILE --bundle DIR --local-map FILE\n\
     [--verdicts FILE] [--json]\n\
     (read-only exact-catalog join of verified assertions; no store write)";
const ADAPTER_USAGE: &str = "ase adapter omp-stock (--session ID | --file N | --all) [--limit N]\n\
     [--no-sidecars] [--out CLAIMS.json] [--explain] [--json]\n\
     ase adapter omp-stock --reopen CLAIMS.json [--claim ID] [--json]\n\
     ase adapter omp-stock labels (--session ID | --file N | --all) --index FILE --generation G\n\
     [--out LABELS.json] [--json]\n\
     ase adapter omp-stock labels --reopen LABELS.json --index FILE --generation G [--json]\n\
     (claims remain advisory; the separate label view requires a published generation and\n\
     reports field observations only, never a child link or task identity)";
const ADAPTER_LABELS_USAGE: &str = "ase adapter omp-stock labels (--session ID | --file N | --all)\n\
     --index FILE --generation G [--out LABELS.json] [--json]\n\
     ase adapter omp-stock labels --reopen LABELS.json --index FILE --generation G [--json]\n\
     (published generation only; filename matches remain candidates and never create links)";
const WORK_PROJECT_USAGE: &str =

    "ase work project [--index FILE] [--omp-root DIR]... [--start ISO --end ISO]\n\
     [--out ROWS.jsonl] [--limit N] [--layout collection|direct] [--json]\n\
     [--skip-stale-files --batch-report REPORT.json]\n\
     (journals come from the index; recorded publication roots set the scope,\n\
     --omp-root only narrows it; --layout selects a layout when evidence is mixed;\n\
     skipped files need the reopenable batch report)";

const WORK_SESSION_USAGE: &str =
    "ase work session (--session ID | --file N) [--leaf ENTRY_ID] [--index FILE]\n\
     [--generation G] [--omp-root DIR] [--out PROJECTION.json] [--json]\n\
     (--generation G pins the active publication; a stale locator exits 4)";
const WORK_REOPEN_USAGE: &str = "ase work reopen PROJECTION.json|BATCH.json [--index FILE] [--json]\n\
     (re-derives the stored rows and checks the recorded digests on the pinned index)";
const WORK_COMPARE_USAGE: &str =
    "ase work compare --projection ROWS.jsonl --reference SOURCES.jsonl\n\
     [--out REPORT.json] [--json]";
const WORK_DELTA_USAGE: &str = "ase work delta --task TOKEN [--project PROJECT] --before SESSION --after SESSION\n\
     [--omp-root DIR] [--out DELTA.json] [--before-out F] [--after-out F] [--json]\n\
     (explicit attempts of one dispatch-confirmed project/task; task order by dispatch time)";
const ANALYTICS_PROJECT_USAGE: &str =
    "ase analytics project [--index FILE] [--omp-root DIR]... [--start ISO --end ISO]\n\
     [--out ROWS.jsonl] [--report REPORT.json] [--limit N] [--layout collection|direct] [--json]\n\
     [--skip-stale-files --batch-report REPORT.json]\n\
     ase analytics project --summary [--summary-limit N] [--index FILE] [--omp-root DIR]...\n\
     [--start ISO --end ISO] [--layout collection|direct]\n\
     [--skip-stale-files --batch-report REPORT.json] [--json]\n\
     (bounded summary omits source paths; default report stays unchanged)\n\
     (journals come from the index; recorded publication roots set scope; --omp-root only narrows it;\n\
     skipped files require the reopenable batch report)";
const ANALYTICS_SESSION_USAGE: &str =
    "ase analytics session (--session ID | --file N) [--leaf ENTRY_ID] [--index FILE]\n\
     [--omp-root DIR] [--out ROW.json] [--json]";
const ANALYTICS_REOPEN_USAGE: &str = "ase analytics reopen ROWS.jsonl|BATCH.json [--index FILE] [--json]\n\
     (re-derives stored rows and checks the recorded digests on the pinned index)";
const FIXTURE_ANALYTICS_USAGE: &str =
    "ase fixture-analytics --out DIR\n\
     (nominal stored cost, duration vs clock union, coverage; no repricing and no stats.db dependency)";
const FIXTURE_TREE_USAGE: &str =
    "ase fixture-tree --out DIR\n\
     (synthetic tree totals, scoped and unresolved branches, disconnected ambiguous edges, self/cycle and canary fixtures)";
const FIXTURE_ADAPTER_USAGE: &str =
    "ase fixture-adapter --out DIR [--parents N]\n\
     (--parents adds N synthetic parent journals with matching children; default 1;\n\
     advisory claims only; resolver and motif membership unchanged)";
const FIXTURE_MOTIF_USAGE: &str = "ase fixture-motif --out DIR";
const JUDGE_RUN_USAGE: &str = "ase judge run --root DIR --manifest FILE --units FILE --private FILE\n\
     --store FILE [--scope primary|unknown|all] [--only-ordinal N]... [--limit N]\n\
     [--workspace DIR] [--verification-only]\n\
     [--slm-runner PROG --slm-arg ARG... --slm-model-id ID\n\
      (--slm-model-sha256 HEX | --slm-weights FILE)] [...]\n\
     [--slm-profile NAME [--slm-api-timeout-ms N]]\n\
     [--judge-runner ... --judge-model-id ID ...]\n\
     [--judge-profile NAME [--judge-api-timeout-ms N]]\n\
     [--allow-remote-session-data] [--out REPORT.json]\n\
     (API profiles come from `ase llm`; remote egress needs opt-in)";
const JUDGE_VERIFY_USAGE: &str =
    "ase judge verify --root DIR --units FILE --private FILE --store FILE\n\
     [--include-verification]   (reopen every stored evidence span)";
const JUDGE_REPORT_USAGE: &str = "ase judge report --store FILE [--include-verification]";
const JUDGE_SHOW_USAGE: &str =
    "ase judge show --store FILE [--unit ID] [--decision N] [--include-verification]";
const JUDGE_FIXTURE_USAGE: &str = "ase judge fixture --out DIR   (synthetic contract fixture; no real prose)";
const JUDGE_CONTRACT_RUNNER_USAGE: &str =
    "ase judge contract-runner [--label split|continue|unknown] [--fail]\n\
     [--model-id ID] [--model-sha256 HEX]\n\
     (local-model protocol double for cache/contract verification)";
const LLM_CONFIG_SET_USAGE: &str = "ase llm config set --profile NAME --provider NAME\n\
     [--type chat-completions|responses|decision|gemini|gemini-decision] [--endpoint URL]\n\
     [--model MODEL] [--effort none|minimal|low|medium|high] [--use] [--json]";
const LLM_CONFIG_USE_USAGE: &str = "ase llm config use --profile NAME [--json]";
const LLM_CONFIG_ENROLL_USAGE: &str = "ase llm config enroll --profile NAME --provider NAME\n\
     [--type chat-completions|responses|decision|gemini|gemini-decision] [--endpoint URL]\n\
     [--model MODEL] [--effort none|minimal|low|medium|high] [--use] [--json]\n\
     (non-secret settings plus one-time hidden key input)";
const LLM_KEY_SET_USAGE: &str = "ase llm key set [--profile NAME] [--json]   (hidden prompt; never argv)";
const LLM_KEY_CLEAR_USAGE: &str = "ase llm key clear [--profile NAME] [--json]";
const LLM_STATUS_USAGE: &str = "ase llm status [--profile NAME] [--json]";
const LLM_SMOKE_USAGE: &str =
    "ase llm smoke [--profile NAME] [--timeout-ms N] [--json]\n\
     (one fixed synthetic call; no session or journal data)";

/// Print the usage belonging to one command path. Shared modules expose their
/// own text so the global and context-specific help cannot drift apart.
pub(crate) fn print_usage(path: &[&str]) {
    match path {
        ["index"] => crate::index::index_usage(),
        ["search"] => crate::search::search_usage(),
        ["search-tool"] => crate::search_tool::search_tool_usage(),
        ["open"] => crate::open::open_usage(),
        ["work"] => crate::work::work_usage(),
        ["analytics"] => crate::analytics::analytics_usage(),
        ["judge"] => crate::judge::usage(),
        ["llm"] => crate::llm::llm_usage(),
        ["llm", "config"] => {
            print_entry_header(path);
            outln!();
            print_children(path);
            outln!();
            outln!("ase llm config [--json] [--profile NAME]");
            outln!("  Without a subcommand, prints redacted local status and opens no socket.");
            outln!("  `set`/`use`/`enroll` change non-secret settings; `enroll` also reads one");
            outln!("  credential from a hidden prompt.");
        }
        ["llm", "key"] => {
            print_entry_header(path);
            outln!();
            print_children(path);
            outln!();
            outln!("ase llm key set [--profile NAME] [--json]   (hidden prompt; never argv)");
            outln!("ase llm key clear [--profile NAME] [--json]");
        }
        ["skills"] => crate::skills::skills_usage(),
        ["skills", "install"] => crate::skills::skills_install_usage(),
        ["audit"] => {
            print_entry_header(path);
            outln!();
            print_children(path);
            outln!();
            outln!("{AUDIT_USAGE}");
        }
        ["adapter"] | ["adapter", "omp-stock"] => {
            print_entry_header(path);
            outln!();
            print_children(path);
            outln!();
            outln!("{ADAPTER_USAGE}");
        }
        ["show"] => print_leaf(path, SHOW_USAGE),
        ["resolve"] => print_leaf(path, RESOLVE_USAGE),
        ["verify"] => print_leaf(path, VERIFY_USAGE),
        ["bench-show"] => print_leaf(path, BENCH_SHOW_USAGE),
        ["fixture"] => print_leaf(path, FIXTURE_USAGE),
        ["fixture-tool"] => print_leaf(path, FIXTURE_TOOL_USAGE),
        ["fixture-address"] => print_leaf(path, FIXTURE_ADDRESS_USAGE),
        ["fixture-roots"] => print_leaf(
            path,
            "ase fixture-roots --out DIR\n\
     (writes only below --out; synthetic multi-root layouts for explicit root selection)",
        ),
        ["shingle"] => print_leaf(path, SHINGLE_USAGE),
        ["bench-search"] => print_leaf(path, BENCH_SEARCH_USAGE),
        ["audit", "naming"] => print_leaf(path, AUDIT_NAMING_USAGE),
        ["audit", "delegation"] => print_leaf(path, AUDIT_DELEGATION_USAGE),
        ["audit", "markers"] => print_leaf(path, AUDIT_MARKERS_USAGE),
        ["fixture-naming" | "fixture-delegation" | "fixture-markers" | "fixture-resolve"
        | "fixture-dispatch" | "fixture-delta" | "fixture-ordinal"] => {
            print_leaf(
                path,
                &format!(
                    "ase {} --out DIR\n(writes only below --out; synthetic cases, no real journal)",
                    path[0]
                ),
            )
        }
        ["motif"] => print_leaf(path, MOTIF_USAGE),
        ["export"] => print_leaf(path, EXPORT_USAGE),
        ["import"] => {
            print_entry_header(path);
            outln!();
            print_children(path);
            outln!();
            outln!("{IMPORT_USAGE}");
        }
        ["join"] => {
            print_entry_header(path);
            outln!();
            print_children(path);
            outln!();
            outln!("{JOIN_USAGE}");
        }
        ["import", "verdicts"] => print_leaf(path, IMPORT_USAGE),
        ["join", "skill-gap"] => print_leaf(path, JOIN_USAGE),
        ["adapter", "omp-stock", "labels"] => print_leaf(path, ADAPTER_LABELS_USAGE),
        ["chain"] => crate::chain::chain_usage(),
        ["chain", "from-open"] => crate::chain::chain_from_open_usage(),
        ["chain", "session"] => crate::chain::chain_session_usage(),
        ["work", "project"] => print_leaf(path, WORK_PROJECT_USAGE),
        ["work", "session"] => print_leaf(path, WORK_SESSION_USAGE),
        ["work", "reopen"] => print_leaf(path, WORK_REOPEN_USAGE),
        ["work", "compare"] => print_leaf(path, WORK_COMPARE_USAGE),
        ["work", "delta"] => print_leaf(path, WORK_DELTA_USAGE),
        ["analytics", "project"] => print_leaf(path, ANALYTICS_PROJECT_USAGE),
        ["analytics", "session"] => print_leaf(path, ANALYTICS_SESSION_USAGE),
        ["analytics", "reopen"] => print_leaf(path, ANALYTICS_REOPEN_USAGE),
        ["analytics", "tree"] => crate::analytics_tree::tree_usage(),
        ["fixture-analytics"] => print_leaf(path, FIXTURE_ANALYTICS_USAGE),
        ["fixture-adapter"] => print_leaf(path, FIXTURE_ADAPTER_USAGE),
        ["fixture-chain"] => print_leaf(
            path,
            "ase fixture-chain --out DIR\n\
     (two explicit OMP project roots plus one Codex journal; synthetic tool-only\n\
     command/path/error tokens, prose, parent/child links and conflicting claims)",
        ),
        ["fixture-tree"] => print_leaf(path, FIXTURE_TREE_USAGE),
        ["fixture-motif"] => print_leaf(path, FIXTURE_MOTIF_USAGE),
        ["judge", "run"] => print_leaf(path, JUDGE_RUN_USAGE),
        ["judge", "verify"] => print_leaf(path, JUDGE_VERIFY_USAGE),
        ["judge", "report"] => print_leaf(path, JUDGE_REPORT_USAGE),
        ["judge", "show"] => print_leaf(path, JUDGE_SHOW_USAGE),
        ["judge", "fixture"] => print_leaf(path, JUDGE_FIXTURE_USAGE),
        ["judge", "contract-runner"] => print_leaf(path, JUDGE_CONTRACT_RUNNER_USAGE),
        ["llm", "config", "set"] => print_leaf(path, LLM_CONFIG_SET_USAGE),
        ["llm", "config", "use"] => print_leaf(path, LLM_CONFIG_USE_USAGE),
        ["llm", "config", "enroll"] => print_leaf(path, LLM_CONFIG_ENROLL_USAGE),
        ["llm", "key", "set"] => print_leaf(path, LLM_KEY_SET_USAGE),
        ["llm", "key", "clear"] => print_leaf(path, LLM_KEY_CLEAR_USAGE),
        ["llm", "status"] => print_leaf(path, LLM_STATUS_USAGE),
        ["llm", "smoke"] => print_leaf(path, LLM_SMOKE_USAGE),
        _ => crate::usage(),
    }
}

fn print_leaf(path: &[&str], body: &str) {
    print_entry_header(path);
    outln!();
    outln!("{body}");
}

#[cfg(test)]
mod tests {
    use super::{command_path, has_help};

    fn args(tokens: &[&str]) -> Vec<String> {
        tokens.iter().map(|token| token.to_string()).collect()
    }

    #[test]
    fn test_every_command_has_one_unique_summary() {
        let mut paths: Vec<Vec<&str>> = crate::help::TOP_LEVEL
            .iter()
            .map(|name| vec![*name])
            .collect();
        for (parent, children) in crate::help::CHILDREN {
            for child in *children {
                let mut path = parent.to_vec();
                path.push(child);
                paths.push(path);
            }
        }
        for path in &paths {
            assert!(
                crate::help::summary(path).is_some(),
                "missing command summary for {path:?}"
            );
        }
        assert_eq!(
            crate::help::COMMANDS.len(),
            paths.len(),
            "summary table must describe exactly the reachable command paths"
        );
        let mut summaries = std::collections::BTreeSet::new();
        for entry in crate::help::COMMANDS {
            assert!(!entry.summary.is_empty());
            assert!(
                summaries.insert(entry.summary),
                "duplicate command summary {:?}",
                entry.summary
            );
        }
    }

    #[test]
    fn test_ase_all_description_covers_every_command_path() {
        let docs = concat!(
            include_str!("../../skills/ase-all-description/references/routing-and-install.md"),
            include_str!("../../skills/ase-all-description/references/commands-evidence.md"),
            include_str!("../../skills/ase-all-description/references/commands-work-analytics.md"),
            include_str!("../../skills/ase-all-description/references/commands-sharing.md"),
            include_str!("../../skills/ase-all-description/references/commands-fixtures.md"),
        );
        let tree = include_str!("../../skills/ase-all-description/references/command-tree.md");
        for entry in crate::help::COMMANDS {
            let path = entry.path.join(" ");
            let heading = format!("### ase {path}");
            let block = docs
                .split("\n### ")
                .find(|block| block.starts_with(&heading[4..]))
                .unwrap_or_else(|| panic!("missing entry for ase {path}"));
            for field in [
                "- Purpose:",
                "- Use when:",
                "- Minimal:",
                "- Input/output:",
                "- Scope/side effects:",
            ] {
                assert!(
                    block.contains(field),
                    "ase {path} is missing {field}"
                );
            }
            assert!(
                tree.contains(&format!("`ase {path}`")),
                "ase {path} is missing from the command tree"
            );
        }
        for heading in [
            "### ase",
            "### ase --help",
            "### ase -h",
            "### ase --version",
        ] {
            assert!(docs.lines().any(|line| line.trim_end() == heading), "{heading}");
        }
        for block in docs.split("\n### ").skip(1) {
            let heading = block.lines().next().unwrap_or_default();
            let path = heading.strip_prefix("ase ").unwrap_or(heading);
            let known = crate::help::COMMANDS
                .iter()
                .any(|entry| entry.path.join(" ") == path);
            assert!(
                known || matches!(path, "ase" | "--help" | "-h" | "--version"),
                "unknown command heading {heading}"
            );
        }
    }

    #[test]
    fn test_help_is_ignored_in_a_value_position() {
        assert!(!has_help(&args(&["--event", "--help", "--selector", "S"])));
        assert!(!has_help(&args(&["--index", "--help"])));
        assert!(has_help(&args(&["--index", "missing", "--help"])));
        assert!(!has_help(&args(&["--", "--help"])));
    }

    #[test]
    fn test_command_path_stops_on_unknown_group_child() {
        let bad = args(&["work", "not-a-leaf", "--help"]);
        let (path, invalid) = command_path(&bad);
        assert_eq!(path, vec!["work"]);
        assert!(invalid);
        let good = args(&["llm", "config", "set", "--help"]);
        let (path, invalid) = command_path(&good);
        assert_eq!(path, vec!["llm", "config", "set"]);
        assert!(!invalid);
    }
}
