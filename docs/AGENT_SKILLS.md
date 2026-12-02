# Agent Skills

`ase` ships a set of [Agent Skills](https://agentskills.io/specification)
packages for agents that answer questions about local agent sessions. The set
is embedded in the executable: installing it writes files, it does not register
the skills with any vendor, and no `ase` command loads them.

## The bundled skills

| Skill | Use it when |
|---|---|
| `ase-session-evidence` | You need a specific fact, error, command, or tool result and must reopen it as verified evidence. |
| `ase-work-trace` | You are tracing a parent/child route, reconstructing what a session or task did, or comparing two attempts. |
| `ase-scope-reporting` | You are reporting stored cost, duration, activity, or coverage for a project, session, or tree. |
| `ase-pattern-cohort` | You are estimating how far a repeated pattern reaches or finding concrete examples. |
| `ase-evidence-sharing` | You are exporting, verifying, importing, or joining redacted evidence, or explaining the opt-in judge/llm layers. |
| `ase-all-description` | You need to find the right command or option and see what it reads, writes, or refuses. It maps every CLI entry, including fixtures, benchmarks, judge, llm, and `skills install`. |

`ase-all-description` is a routing map, not a duplicate of every `--help`
option. Each command entry states its purpose, when to use it, a minimal call,
inputs/outputs, and its scope or side effect; `ase <command> --help` remains
authoritative for flags.

## Source and installed layout

Source: `skills/<name>/SKILL.md` plus `skills/<name>/references/*.md`.

Installed: `<cwd>/.agents/skills/<name>/SKILL.md` plus the same references.

- Each manifest has a YAML `name` that matches its directory and a
  `description` that states the work and when to use it.
- Relative links point inside the installed skill directory; nothing depends on
  the checkout layout.
- Discovery is agent-specific. This project documents the `.agents/skills`
  layout; it does not claim every agent scans it automatically. Point an agent
  at the installed `SKILL.md` if it uses another directory.

## Install

Run the command from the project directory where the skills should live:

```powershell
cd C:\work\my-project
ase skills install
```

The executable carries the payload embedded from its own build tree. Install
resolves the destination from the current working directory only:

- target: `<cwd>/.agents/skills/<name>` for every bundled skill;
- no parent repository is searched, and there is no fallback to the home
  directory, an environment variable, or the source checkout;
- no network, profile, session, index, or credential store is read;
- no script from a skill is executed;
- files are written only below the target directories.

`--json` prints the whole set and each skill:

```json
{
  "command": "skills install",
  "status": "installed",
  "version": "<installed version>",
  "skills": [
    {
      "name": "ase-session-evidence",
      "status": "installed",
      "target": "C:\\work\\my-project\\.agents\\skills\\ase-session-evidence",
      "files": [{ "path": "SKILL.md", "bytes": 2507 }]
    }
  ],
  "warnings": []
}
```

The aggregate `status` is `installed`, `upgraded`, or `already_installed`. A
per-skill status is `installed`, `upgraded`, `already_installed`, or `removed`.
Without `--json`, the command prints one summary line and one line per skill.

Re-running against identical bytes reports `already_installed` and writes
nothing.

## Upgrade and migration

An install recognizes a known earlier release only by its file set, sizes, and
SHA-256 digests; a directory name alone never grants ownership. When every file
matches a known release, the installer may:

- replace a bundled skill with the current bytes;
- remove a bundled file that the current skill no longer contains;
- remove a bundled skill that is no longer part of the set.

The earlier single-skill install (`ase-session-evidence` with
`references/evidence-workflow.md`) upgrades in place: the old reference is
removed and the current payload is written. Any other recognized earlier layout
follows the same rule; unrecognized content is not treated as owned.

Anything that does not match a known release is not owned. Edited files, extra
entries, user skills, wrong path types, case-conflicting names, and reparse
points are left untouched. Detection happens for the whole set before any
write; the command then exits nonzero and names the conflicting paths and how to
proceed (usually move or rename them and rerun).

## Conflicts and errors

Install never overwrites or merges unowned data. It pre-checks every target and
stages each replacement beside it, so a mid-run error restores the previous
owned directories and removes files it created. A nonzero exit with `error:`
leaves existing data unchanged when:

- a bundled file was edited, is missing, or has extra entries;
- a user skill has the same name as a bundled skill but different content;
- an entry with a similar name differs by case;
- `.agents`, `skills`, or a skill directory exists as a file or another type;
- any component of the destination path is a symlink, junction, or other
  reparse point;
- the destination cannot be created or written;
- a target appears after planning (a racing writer is refused, not replaced).

Errors name the operation, the target path, and the reason. A failed first
install removes only the files and directories that command created. A failed
upgrade keeps the previous owned directories.

The default target is the only target. There is no `--target` option, so the
base path is never ambiguous: change directory first.

## Use

After install, an agent that reads a `SKILL.md` gets the workflow directly. A
short prompt is enough:

```text
Use .agents/skills/ase-all-description/SKILL.md to choose the right ase
command, then .agents/skills/ase-session-evidence/SKILL.md to find and verify
evidence for TOKEN in the index at C:\work\my-project\ase.index. Do not read
other roots.
```

The evidence skill repeats the boundary that matters most: a search hit is not
evidence until the pinned reopen reports `verified_against_index_snapshot` with
both `raw_span_hash_match` and `block_digest_match` for the same generation.

## Remove

Delete the installed skill directories:

```powershell
Remove-Item -Recurse -Force .agents\skills\ase-session-evidence, `
  .agents\skills\ase-work-trace, .agents\skills\ase-scope-reporting, `
  .agents\skills\ase-pattern-cohort, .agents\skills\ase-evidence-sharing, `
  .agents\skills\ase-all-description
```

Then remove `.agents/skills` or `.agents` if they are empty and nothing else in
the project uses them. Remove only directories you installed; user skills in the
same tree are separate. The source checkout's `skills/` directory is not needed
at run time because the payload is embedded in `ase.exe`.

## Limits

- The payload is embedded, so it follows the executable version; updating the
  skills means using a newer `ase.exe`, not editing installed files by hand.
- Release archives contain `ase.exe` and the published documents, not a
  separate `skills/` tree. A re-extracted EXE can install the skills from any
  working directory.
- Install does not follow reparse points and re-checks them before writing, but
  it cannot make an arbitrary hostile local filesystem race impossible. Run it
  in a directory you control.
- Windows path rules are enforced for payload entries: absolute paths, `..`,
  drive or UNC prefixes, alternate data streams, backslash separators, trailing
  dots or spaces, and reserved device names are refused.
- The skills are local instructions. They do not grant the `ase` binary new
  capabilities, and they do not require a model provider. Only the explicit
  `judge`/`llm` commands can call a provider or write local credentials.
