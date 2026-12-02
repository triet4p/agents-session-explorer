# Agent Skills

`ase` ships one [Agent Skills](https://agentskills.io/specification) package
that teaches an agent the local evidence workflow: choose an index scope, start
metadata-only, reopen the exact locator, and refuse stale or ambiguous results.

The skill is for agents, not for the `ase` runtime. Installing it writes files;
it does not register the skill with any vendor, and no `ase` command loads it.

## Source and discovery

- Repository source: `skills/ase-session-evidence/SKILL.md` with
  `skills/ase-session-evidence/references/evidence-workflow.md`.
- Installed layout: `.agents/skills/ase-session-evidence/SKILL.md` plus
  `references/evidence-workflow.md`.
- The manifest has a YAML `name` that matches the directory and a `description`
  that states both the work and when to use it. Relative links point inside the
  installed directory, so nothing depends on the checkout layout.
- Discovery is agent-specific. This project documents the `.agents/skills`
  layout; it does not claim that every agent scans it automatically. If your
  agent uses another directory, point it at the installed `SKILL.md` or copy the
  directory yourself and keep the same structure.

## Install

Run the command from the project directory where the skill should live:

```text
cd C:\work\my-project
ase skills install
```

The executable carries the payload embedded from its own build tree. Install
resolves the destination from the current working directory only:

- target: `<cwd>/.agents/skills/ase-session-evidence`;
- no parent repository is searched, and there is no fallback to the home
  directory, an environment variable, or the source checkout;
- no network, profile, session, index, or credential store is read;
- no script from the skill is executed;
- files are written only below the target directory.

`--json` prints `status`, `skill`, `target`, and each installed path with its
byte length. Without it, the command prints one summary line.

Re-running against the identical payload reports `already_installed` and writes
nothing.

## Conflicts and errors

Install never overwrites or merges. It pre-checks the destination and creates
each file exclusively, so a racing writer becomes a conflict instead of a
replacement. A nonzero exit with `error:` leaves existing data unchanged when:

- a payload file was edited, is missing, or has extra entries;
- an entry with the same name differs by case;
- `.agents`, `skills`, or the skill directory exists as a file or another type;
- any component of the destination path is a symlink, junction, or other
  reparse point;
- the destination cannot be created or written.

Errors name the operation, the target path, and the reason. A failed first
install removes only the files and directories that command created.

The default target is the only target. There is no `--target` option, so the
base path is never ambiguous: change directory first.

## Use

After install, an agent that reads the file gets the workflow directly. A short
prompt is enough:

```text
Use .agents/skills/ase-session-evidence/SKILL.md to find and verify evidence
for TOKEN in the index at C:\work\my-project\ase.index. Do not read other roots.
```

The skill repeats the boundary that matters most: a search hit is not evidence
until the pinned reopen reports `verified_against_index_snapshot` with both
`raw_span_hash_match` and `block_digest_match` for the same generation.

## Remove

Delete the installed skill directory:

```text
Remove-Item -Recurse -Force .agents\skills\ase-session-evidence
```

Then remove `.agents/skills` or `.agents` if they are empty and nothing else in
the project uses them. The source checkout's `skills/` directory is not needed
at run time because the payload is embedded in `ase.exe`.

## Limits

- The payload is embedded, so it follows the executable version; updating the
  skill means using a newer `ase.exe`, not editing installed files by hand.
- The ZIP member list is unchanged: the archive still contains `ase.exe` and
  the published documents, not a separate `skills/` tree. A re-extracted EXE
  can install the skill from any working directory.
- Install does not follow reparse points and re-checks them before writing, but
  it cannot make an arbitrary hostile local filesystem race impossible. Run it
  in a directory you control.
- Windows path rules are enforced for payload entries: absolute paths, `..`,
  drive or UNC prefixes, alternate data streams, backslash separators, trailing
  dots or spaces, and reserved device names are refused.
