---
name: ase-evidence-sharing
description: Use when sharing redacted evidence with another reviewer, verifying or importing someone else's evidence bundle, or joining verdicts against an exact task catalog with ase. Covers export preview and redaction, bundle verification, import verdicts, join skill-gap, and the opt-in judge and llm layers that may write local config, prompts, or call a provider only when explicitly enabled.
---

# Share and compare evidence safely

An evidence bundle is a local, path-free artifact. It is not an upload, and it
is trusted only after `verify` reopens it. Assertions imported from a bundle
stay assertions; they do not become observations or task membership.

## Workflow

1. **Pin the cohort.** Run the motif query that defines the cohort on the
   current publication and keep its `motif:<id>`. Do not export an arbitrary
   occurrence id.
2. **Preview and redact.** `ase export` writes only to `--out`; the private
   local map stays outside the bundle. Inspect the bundle before sharing.
   Never add raw prose, absolute paths, credentials, or unapproved identity.
3. **Verify the bundle.** `ase verify <BUNDLE-DIR>` reopens its cited evidence.
   A failed identity, digest, or span check rejects the bundle.
4. **Import assertions.** `ase import verdicts FILE --bundle DIR --local-map
   FILE --store FILE` reopens the bundle first; accepted assertions stay in the
   local store.
5. **Join exactly.** `ase join skill-gap` is a read-only exact-catalog join of
   verified assertions. Keep assertion and observation labels distinct.
6. **Keep sharing local.** Do not upload, paste into a chat, or send the bundle
   to a provider unless the user explicitly asks and approves the destination.
7. **Model layers are opt-in.** `judge`/`llm` are the only model-related
   commands. A local runner is still explicit input; an API profile may write
   local config or a stored key from a hidden prompt and may send data to the
   configured endpoint. Remote session data needs
   `--allow-remote-session-data`. None of this is required to use the bundled
   skills.

## Stop conditions

- Bundle verify fails or cites a stale generation: reject it; do not import.
- Missing local map or unapproved address: stop; do not guess membership.
- A verdict is an assertion with no verified span: keep it labeled as an
  assertion.
- No explicit user request for an API call: stay offline.

Bundle and judge/llm details:
[sharing workflow](references/sharing-workflow.md) and
[judge and llm](references/judge-llm.md).
