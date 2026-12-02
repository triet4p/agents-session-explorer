# Known skill-install fixtures

These directories are test data for `ase skills install` upgrade and conflict
checks. They are never part of the embedded payload.

- `legacy/` is the earlier single-skill install (`ase-session-evidence` with
  `references/evidence-workflow.md`). A current install must upgrade it in
  place and remove the obsolete reference.
- `previous/` is a synthetic earlier multi-skill layout. A current install must
  replace the older command map, remove its obsolete reference, and remove the
  retired guide.

`ase-cli/src/skills.rs` records the size and SHA-256 of every file here so it
can recognize an unmodified owned install without trusting a directory name.
