# Judge and LLM layers (opt-in)

These layers are not part of the default evidence path. Nothing here is
required to search, reopen, trace, report, or export evidence. Each command
below is explicit; `judge verify`, `judge report`, `judge show`, `llm status`,
and the read-only `llm config` form open no socket.

## Local judge runner

```text
ase judge fixture --out .\work\judge-fixture
ase judge run --root .\work\judge-fixture --manifest MANIFEST --units UNITS --private PRIVATE --store .\work\judge.db --slm-runner .\work\runner.exe --slm-model-id ID --slm-model-sha256 HEX --out .\work\report.json
ase judge verify --root .\work\judge-fixture --units UNITS --private PRIVATE --store .\work\judge.db
ase judge report --store .\work\judge.db
ase judge show --store .\work\judge.db --unit UNIT_ID
ase judge contract-runner --label split
```

- A local runner is a workspace process speaking the judge protocol over
  stdin/stdout. Its path, model id, and hash/weights are explicit inputs.
- `judge run --verification-only` avoids the model stages.
- `judge verify` reopens every stored evidence span. A stale or missing span
  fails verification; it never rewrites the store.
- `judge report` and `judge show` render stored decisions only.
- `judge contract-runner` is a protocol double for cache and contract checks;
  it writes no judged session data.

## API profiles

```text
ase llm config set --profile NAME --provider PROVIDER --type chat-completions --endpoint URL --model MODEL --effort medium --use
ase llm config enroll --profile NAME --provider PROVIDER --type responses --endpoint URL --model MODEL
ase llm key set --profile NAME
ase llm key clear --profile NAME
ase llm status --profile NAME
ase llm smoke --profile NAME --timeout-ms 5000
ase llm config
```

- `config set`, `config use`, and `config enroll` change non-secret local
  settings. `enroll` also reads one credential from a hidden prompt.
- `key set` reads the secret from hidden input only; the value is never accepted
  from argv. `key clear` removes the stored credential for the exact
  provider/origin pair. `status` reports redacted profile and credential state
  and prints the config path/source.
- Non-secret values resolve from the profile/config file, then from documented
  provider environment variables. A nonempty process API key overrides the
  stored key.
- `llm smoke` sends one fixed synthetic call with no session or journal data.
  It is the only local `llm` command that opens a socket.
- `judge run` may use an API profile instead of a local runner. A non-loopback
  endpoint that would receive session text is refused unless
  `--allow-remote-session-data` is passed, and the destination is printed.

## Safety rules

- Do not enroll, store, clear, or test a credential unless the user asked.
- Never pass a secret in argv or print one; use the hidden prompt.
- Do not enable remote session data or a provider call for a task that can be
  answered with local evidence.
- Treat judge decisions as stored assertions produced by an explicit run, not
  as evidence that overrides a failed reopen.
- Check `llm status` before assuming a profile is ready; a stored profile may
  still lack a usable credential.
