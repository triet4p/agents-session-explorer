# Root, help, version, and skills install

### ase

- Purpose: root entry; prints the global command tree and grammar.
- Use when: you need to see the top-level commands or confirm invocation shape.
- Minimal: `ase --help` (or `ase` with no arguments).
- Input/output: no input data; prints the tree to stdout and exits 0.
- Scope/side effects: read-only; opens no index, config, session, or socket.

### ase --help

- Purpose: print global help from argv alone.
- Use when: you are choosing a command or need the root listing.
- Minimal: `ase --help`.
- Input/output: stdout tree; no file reads.
- Scope/side effects: read-only, exit 0; a help-shaped token in a value
  position stays a value.

### ase -h

- Purpose: short alias for global help.
- Use when: same as `--help`.
- Minimal: `ase -h`.
- Input/output: identical to `ase --help`.
- Scope/side effects: read-only; at any known command level it prints that
  level's help instead.

### ase --version

- Purpose: print the crate build version.
- Use when: you need the exact installed build version.
- Minimal: `ase --version`.
- Input/output: one version line; no JSON.
- Scope/side effects: read-only; only the bare top-level flag is a version
  request. A `--version` after a command is not one.

### ase skills

- Purpose: show the bundled Agent Skills command and the installer scope.
- Use when: you need to install the skills or see the install grammar.
- Minimal: `ase skills --help`.
- Input/output: usage text; no files written.
- Scope/side effects: read-only until `install` is invoked.

### ase skills install

- Purpose: install or upgrade the bundled skill set below the current
  directory.
- Use when: an agent needs the offline workflow skills in this project.
- Minimal: `ase skills install` (add `--json` for machine output).
- Input/output: writes `<cwd>/.agents/skills/<name>/...`; reports the whole set
  and each skill as `installed`, `upgraded`, `already_installed`, or `removed`.
- Scope/side effects: writes only below `<cwd>/.agents/skills`; no parent,
  home, profile, session, network, or checkout is read. Re-running identical
  bytes writes nothing. A known earlier install upgrades in place only when its
  content matches a known release; user skills, edited or extra files,
  case-conflicting entries, wrong path types, and reparse points are left
  untouched and reported with a nonzero exit before any write. There is no
  `--target`; change directory first.
