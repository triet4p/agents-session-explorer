# Command tree and routing

Every reachable entry of the installed CLI appears once below. The detail
reference holds the purpose, when-to-use, minimal call, inputs/outputs, and
scope note for that entry. `ase --help` prints the same tree with one-line
summaries.

## Route from the question

| Question | Detail reference |
|---|---|
| Build or refresh an index; search prose or tool postings; reopen a hit. | [evidence commands](commands-evidence.md) |
| Trace parents/children, resolve identities, project work, compare attempts. | [work commands](commands-work-analytics.md) |
| Report cost/duration/activity for a scope or tree. | [work commands](commands-work-analytics.md) |
| Estimate a repeated pattern or cohort. | [work commands](commands-work-analytics.md) |
| Export, verify, import, or join shared evidence. | [sharing commands](commands-sharing.md) |
| Run or inspect the opt-in judge layer; configure model profiles. | [sharing commands](commands-sharing.md) |
| Reproduce a flow on synthetic data or time a read-only selection. | [fixtures and benchmarks](commands-fixtures.md) |
| Look up help, version, or the skill installer. | [routing and install](routing-and-install.md) |

## All entries

| Entry | Purpose | Detail |
|---|---|---|
| `ase index` | Build the address layer and optional postings/tool layer from selected roots. | [evidence](commands-evidence.md) |
| `ase show` | Reopen one indexed block or session by locator and show the ordinal window. | [evidence](commands-evidence.md) |
| `ase resolve` | Resolve a session, span, or task token to indexed metadata. | [evidence](commands-evidence.md) |
| `ase verify` | Re-read indexed spans or reopen an evidence bundle. | [evidence](commands-evidence.md) |
| `ase search` | Search derived prose postings for metadata-only hits. | [evidence](commands-evidence.md) |
| `ase search-tool` | Search the opt-in tool postings layer. | [evidence](commands-evidence.md) |
| `ase open` | Reopen one block by event and selector on a pinned generation. | [evidence](commands-evidence.md) |
| `ase chain` | Follow a verified hit to a parent route and advisory claims. | [evidence](commands-evidence.md) |
| `ase chain from-open` | Reopen one verified block and its opt-in claim replay. | [evidence](commands-evidence.md) |
| `ase chain session` | Reopen a session header and its parent route. | [evidence](commands-evidence.md) |
| `ase shingle` | Locate indexed events by content hash or event number. | [evidence](commands-evidence.md) |
| `ase audit` | Read-only naming, delegation, and marker audits. | [evidence](commands-evidence.md) |
| `ase audit naming` | Audit recorded naming rules and their evidence. | [evidence](commands-evidence.md) |
| `ase audit delegation` | Audit recorded parent-session delegation links. | [evidence](commands-evidence.md) |
| `ase audit markers` | Audit verified prose markers without assigning identity. | [evidence](commands-evidence.md) |
| `ase adapter` | Observe OMP stock adapter claims and published labels. | [evidence](commands-evidence.md) |
| `ase adapter omp-stock` | Scan or reopen advisory OMP stock claims. | [evidence](commands-evidence.md) |
| `ase adapter omp-stock labels` | Observe published OMP label fields without linking. | [evidence](commands-evidence.md) |
| `ase work` | Project, reopen, compare, and diff journal attempts. | [work](commands-work-analytics.md) |
| `ase work project` | Project selected journals into turn and episode rows. | [work](commands-work-analytics.md) |
| `ase work session` | Project one session leaf-aware into verified rows. | [work](commands-work-analytics.md) |
| `ase work reopen` | Reopen a work projection or batch report. | [work](commands-work-analytics.md) |
| `ase work compare` | Compare a projection against reference cost sources. | [work](commands-work-analytics.md) |
| `ase work delta` | Diff one task's explicit attempts before and after. | [work](commands-work-analytics.md) |
| `ase analytics` | Project stored cost and duration analytics. | [work](commands-work-analytics.md) |
| `ase analytics project` | Project stored cost and duration rows for a scope. | [work](commands-work-analytics.md) |
| `ase analytics session` | Project one session's stored cost and duration. | [work](commands-work-analytics.md) |
| `ase analytics tree` | Project a verified session tree with totals and coverage. | [work](commands-work-analytics.md) |
| `ase analytics reopen` | Reopen an analytics projection or batch report. | [work](commands-work-analytics.md) |
| `ase motif` | Find task motifs from dispatch-confirmed joins. | [work](commands-work-analytics.md) |
| `ase export` | Export one motif cohort as a path-free evidence bundle. | [sharing](commands-sharing.md) |
| `ase import` | Import verdicts into the local assertion store. | [sharing](commands-sharing.md) |
| `ase import verdicts` | Import verdict assertions into the local store. | [sharing](commands-sharing.md) |
| `ase join` | Join verified assertions against an exact task catalog. | [sharing](commands-sharing.md) |
| `ase join skill-gap` | Join verified assertions with an exact task catalog. | [sharing](commands-sharing.md) |
| `ase judge` | Run offline evaluation through local runners or API profiles. | [sharing](commands-sharing.md) |
| `ase judge run` | Run offline evaluation units through a local or API model. | [sharing](commands-sharing.md) |
| `ase judge verify` | Reopen every stored judge evidence span. | [sharing](commands-sharing.md) |
| `ase judge report` | Render the stored judge decisions. | [sharing](commands-sharing.md) |
| `ase judge show` | Show stored judge units and decisions. | [sharing](commands-sharing.md) |
| `ase judge fixture` | Write a synthetic judge contract fixture. | [sharing](commands-sharing.md) |
| `ase judge contract-runner` | Act as a local judge protocol double. | [sharing](commands-sharing.md) |
| `ase llm` | Configure local model profiles and credentials. | [sharing](commands-sharing.md) |
| `ase llm config` | Inspect or change non-secret model profiles. | [sharing](commands-sharing.md) |
| `ase llm config set` | Define one profile from explicit non-secret settings. | [sharing](commands-sharing.md) |
| `ase llm config use` | Select the active model profile. | [sharing](commands-sharing.md) |
| `ase llm config enroll` | Define a profile and read its key from hidden input. | [sharing](commands-sharing.md) |
| `ase llm key` | Store or clear a profile credential. | [sharing](commands-sharing.md) |
| `ase llm key set` | Read one credential from hidden input and store it. | [sharing](commands-sharing.md) |
| `ase llm key clear` | Remove the stored credential for a profile. | [sharing](commands-sharing.md) |
| `ase llm status` | Report redacted profile and credential status. | [sharing](commands-sharing.md) |
| `ase llm smoke` | Send one fixed synthetic call and report the result. | [sharing](commands-sharing.md) |
| `ase fixture` | Write synthetic OMP and Codex journals below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-address` | Write synthetic address-layer journals below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-roots` | Write synthetic multi-root layouts for explicit root selection. | [fixtures](commands-fixtures.md) |
| `ase fixture-tool` | Write synthetic tool-call journals below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-ordinal` | Write synthetic journals for ordinal navigation windows. | [fixtures](commands-fixtures.md) |
| `ase fixture-naming` | Write synthetic naming cases below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-delegation` | Write synthetic delegation cases below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-markers` | Write synthetic marker cases below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-resolve` | Write synthetic resolver cases below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-dispatch` | Write synthetic dispatch cases below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-delta` | Write synthetic work-delta cases below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-analytics` | Write synthetic analytics fixtures below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-adapter` | Write synthetic adapter fixtures below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-motif` | Write synthetic motif fixtures below `--out`. | [fixtures](commands-fixtures.md) |
| `ase fixture-chain` | Write two explicit OMP roots plus one Codex chain fixture. | [fixtures](commands-fixtures.md) |
| `ase fixture-tree` | Write synthetic session-tree fixtures below `--out`. | [fixtures](commands-fixtures.md) |
| `ase bench-show` | Time indexed block reopening on synthetic selections. | [fixtures](commands-fixtures.md) |
| `ase bench-search` | Time derived search over fixed synthetic probes. | [fixtures](commands-fixtures.md) |
| `ase skills` | Install the Agent Skills bundled with this executable. | [routing](routing-and-install.md) |
| `ase skills install` | Install or upgrade the bundled skill set below the current directory. | [routing](routing-and-install.md) |
