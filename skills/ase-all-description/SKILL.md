---
name: ase-all-description
description: Use when you need to find the right ase command or option, confirm what a command reads, writes, or refuses, or locate the bundled Agent Skills. Maps every entry of the installed CLI — root, groups, nested groups, leaves, --help/-h, --version, fixtures, benchmarks, judge, llm, and skills install — to when to use it, a minimal call, inputs and outputs, and its scope or side effects.
---

# ase command map

Start with the question, then take the matching task skill. Use this skill when
the question is "which command?", "what does this command touch?", or "where do
I look this up?".

## Task skills

| Question | Skill |
|---|---|
| Which fact, error, command, or tool result is the evidence, and is it verified? | `ase-session-evidence` |
| What did a session/task do, how are sessions linked, how do two attempts differ? | `ase-work-trace` |
| What did a scope cost or how long did it take, and what is missing from the report? | `ase-scope-reporting` |
| How far does a repeated operation reach, and which examples support it? | `ase-pattern-cohort` |
| How do I share redacted evidence, verify a bundle, or import/join verdicts? | `ase-evidence-sharing` |

## Reference map

- [Full command tree](references/command-tree.md): every path and the exact
  reference section, plus routing from a task question.
- [Root, help, version, skills install](references/routing-and-install.md).
- [Index, search, reopen, chain, audit, adapter](references/commands-evidence.md).
- [Work, analytics, motif](references/commands-work-analytics.md).
- [Export, import, join, judge, llm](references/commands-sharing.md).
- [Fixtures and benchmarks](references/commands-fixtures.md).

Every command entry states its purpose, when to use it, a minimal call, its
inputs and outputs, and its important scope or side effect. The reference list
is the full installed surface; it is not a promise that every agent discovers
these files automatically. Point your agent at this `SKILL.md`.

## Global rules

- `ase --help`, `-h` at any known level, and `ase --version` are read-only: no
  index, config, session, or network access.
- Lookup and evidence flows are local and offline. Do not send session text to
  a provider unless the user explicitly opts in.
- `fixture*` and `bench*` commands write only below `--out` or read the index
  they name; their measurements are synthetic and do not represent a real
  corpus.
- `judge` and `llm` are the only model-related groups. `judge run`, `llm smoke`,
  and API profiles can call a provider; `llm key`/`config` can write local
  credentials/settings. Never make those calls part of a default lookup.
- A command's `--help` is authoritative for its options; this map describes the
  entry and its scope, not every flag.
