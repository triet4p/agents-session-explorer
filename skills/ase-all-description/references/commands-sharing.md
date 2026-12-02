# Sharing, judge, and llm commands

Sharing commands stay local unless the user explicitly names a destination.
Judge and llm are opt-in model layers; read paths in those groups open no
socket.

### ase export

- Purpose: export one motif cohort as a path-free evidence bundle.
- Use when: already-redacted evidence must be shared with another reviewer.
- Minimal: `ase export motif:MOTIF_ID --out .\share\bundle --local-map .\share\private-map.json --address "PROJECT|TASK" --index .\work\ase.index --json`.
- Input/output: pinned motif id and full addresses in; bundle under `--out` and
  a private map outside it.
- Scope/side effects: writes only `--out` and the local map. Addresses repeat or
  come from a JSON file; every key is full. The motif id must come from the
  pinned query rerun on the current publication. No upload.

### ase import

- Purpose: group verdict import commands.
- Use when: a reviewer supplies verdict assertions for a verified bundle.
- Minimal: `ase import --help`.
- Input/output: prints the `verdicts` child.
- Scope/side effects: read-only until `verdicts` writes the store.

### ase import verdicts

- Purpose: import verdict assertions into the local assertion store.
- Use when: accepted assertions must be compared later.
- Minimal: `ase import verdicts .\share\verdicts.json --bundle .\share\bundle --local-map .\share\private-map.json --store .\work\assertions.db --json`.
- Input/output: verdict file, bundle, map, and store in; accepted/rejected
  assertions out.
- Scope/side effects: writes the local store; reopens the bundle first. A failed
  bundle or stale identity is rejected, not imported.

### ase join

- Purpose: group exact-catalog joins.
- Use when: verified assertions must be matched to a fixed task catalog.
- Minimal: `ase join --help`.
- Input/output: prints the `skill-gap` child.
- Scope/side effects: read-only.

### ase join skill-gap

- Purpose: join verified assertions with an exact task catalog.
- Use when: a review needs a read-only gap view.
- Minimal: `ase join skill-gap --store .\work\assertions.db --catalog .\work\tasks.json --bundle .\share\bundle --local-map .\share\private-map.json --json`.
- Input/output: store, catalog, bundle, and map in; join rows out.
- Scope/side effects: read-only; no store write. It does not widen the catalog
  or turn an assertion into membership.

### ase judge

- Purpose: group offline evaluation through local runners or API profiles.
- Use when: an explicit judged evaluation is requested.
- Minimal: `ase judge --help`.
- Input/output: prints the six child commands and the model-stage note.
- Scope/side effects: read-only except `judge run`/`verify` and their explicit
  stores; no read path calls a model.

### ase judge run

- Purpose: run offline evaluation units through a local or API model.
- Use when: the user explicitly asks for judged evaluation.
- Minimal: `ase judge run --root .\work\judge --manifest MANIFEST --units UNITS --private PRIVATE --store .\work\judge.db --slm-runner .\work\runner.exe --slm-model-id ID --slm-model-sha256 HEX --out .\work\report.json`.
- Input/output: roots, manifest, units, private map, store, runner/profile in;
  stored decisions and report out.
- Scope/side effects: writes the store/report and may start a workspace-local
  runner process. An API profile can call its endpoint; remote session data
  needs `--allow-remote-session-data`. `--verification-only` skips model stages.

### ase judge verify

- Purpose: reopen every stored judge evidence span.
- Use when: stored decisions must be checked against current raw bytes.
- Minimal: `ase judge verify --root .\work\judge --units UNITS --private PRIVATE --store .\work\judge.db`.
- Input/output: stored decisions in; per-span verification out.
- Scope/side effects: read-only; a stale or missing span fails, never rewrites
  the store.

### ase judge report

- Purpose: render the stored judge decisions.
- Use when: a review needs the stored result.
- Minimal: `ase judge report --store .\work\judge.db`.
- Input/output: store in; report out.
- Scope/side effects: read-only, no model call.

### ase judge show

- Purpose: show stored judge units and decisions.
- Use when: one unit or decision needs inspection.
- Minimal: `ase judge show --store .\work\judge.db --unit UNIT_ID`.
- Input/output: store and optional unit/decision filter in; stored records out.
- Scope/side effects: read-only.

### ase judge fixture

- Purpose: write a synthetic judge contract fixture.
- Use when: the judge protocol or cache path must be tested offline.
- Minimal: `ase judge fixture --out .\work\judge`.
- Input/output: synthetic fixture below `--out`; no real prose.
- Scope/side effects: writes only below `--out`.

### ase judge contract-runner

- Purpose: act as a local judge protocol double.
- Use when: a test needs a deterministic local model process.
- Minimal: `ase judge contract-runner --label split`.
- Input/output: protocol requests on stdin; synthetic decisions on stdout.
- Scope/side effects: local process only; `--fail` forces a failure result. No
  session data or network.

### ase llm

- Purpose: group local model profile and credential commands.
- Use when: an opt-in judge API profile must be configured.
- Minimal: `ase llm --help`.
- Input/output: prints the four children and resolution notes.
- Scope/side effects: only `smoke` opens a socket; the rest are local.

### ase llm config

- Purpose: inspect or change non-secret model profiles.
- Use when: a profile needs viewing or an explicit edit.
- Minimal: `ase llm config --json`.
- Input/output: redacted local status or profile settings out.
- Scope/side effects: without a subcommand it is read-only; `set`, `use`, and
  `enroll` change local non-secret settings.

### ase llm config set

- Purpose: define one profile from explicit non-secret settings.
- Use when: the user asks to create or update a model profile.
- Minimal: `ase llm config set --profile NAME --provider PROVIDER --type chat-completions --endpoint URL --model MODEL --use`.
- Input/output: profile settings in; local config updated.
- Scope/side effects: writes local config; no secret is accepted.

### ase llm config use

- Purpose: select the active model profile.
- Use when: an existing profile should become default.
- Minimal: `ase llm config use --profile NAME`.
- Input/output: profile name in; active selection updated.
- Scope/side effects: local config write only.

### ase llm config enroll

- Purpose: define a profile and read its key from hidden input.
- Use when: the user explicitly wants a profile plus stored credential.
- Minimal: `ase llm config enroll --profile NAME --provider PROVIDER --type responses --endpoint URL --model MODEL`.
- Input/output: non-secret settings in; hidden key prompt; local config and
  credential store updated.
- Scope/side effects: writes local config and may write the credential store.
  Never pass a secret in argv.

### ase llm key

- Purpose: group credential store and clear commands.
- Use when: an existing profile's credential needs management.
- Minimal: `ase llm key --help`.
- Input/output: prints `set` and `clear`.
- Scope/side effects: local only.

### ase llm key set

- Purpose: read one credential from hidden input and store it.
- Use when: the user explicitly asks to store a key.
- Minimal: `ase llm key set --profile NAME`.
- Input/output: hidden input in; stored credential status out.
- Scope/side effects: writes the local credential store; the secret is never
  read from argv or printed.

### ase llm key clear

- Purpose: remove the stored credential for a profile.
- Use when: a stored key should be deleted.
- Minimal: `ase llm key clear --profile NAME`.
- Input/output: profile in; deleted/no-stored status out.
- Scope/side effects: local store write only; does not touch environment keys.

### ase llm status

- Purpose: report redacted profile and credential status.
- Use when: checking whether a profile is configured and ready.
- Minimal: `ase llm status --json`.
- Input/output: redacted profile, config path/source, and credential source out.
- Scope/side effects: read-only; opens no socket.

### ase llm smoke

- Purpose: send one fixed synthetic call and report the result.
- Use when: a configured profile needs an explicit connectivity check.
- Minimal: `ase llm smoke --profile NAME --timeout-ms 5000`.
- Input/output: one fixed synthetic prompt in; status/latency out.
- Scope/side effects: opens a network socket to the selected profile. It sends
  no session or journal data, but it is still an explicit provider call.
