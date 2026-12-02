# Sharing and verdict details

Examples use a synthetic motif cohort and an explicit index and output paths.

## 1. Export a path-free bundle

```text
ase export motif:MOTIF_ID --out .\share\bundle --local-map .\share\private-map.json --address "PROJECT|TASK" --index .\work\ase.index --json
```

- `motif:MOTIF_ID` must come from the pinned query rerun for this cohort on the
  current publication.
- `--address` repeats and every address needs a full `PROJECT|TASK` key; quote
  `|` in PowerShell. `--addresses FILE` is a JSON array or an object with an
  `addresses` array, not inline CSV. Both forms combine and dedupe.
- `--local-map` stays outside the bundle; it maps private identifiers for the
  local side and is not shipped.
- `--out` is the only write target.

Inspect the bundle before sharing. Do not add files, edit the manifest, or
re-encode evidence.

## 2. Verify a bundle

```text
ase verify .\share\bundle --json
ase verify .\share\bundle --local-map .\share\private-map.json --verdicts .\share\verdicts.json --json
```

Verification reopens the cited evidence and checks the bundle identity and
digests. A mismatch, missing span, or stale generation is a rejection. A
correct hash proves byte equality with the bundle reference, not who produced
it.

## 3. Import verdicts

```text
ase import verdicts .\share\verdicts.json --bundle .\share\bundle --local-map .\share\private-map.json --store .\work\assertions.db --json
```

Import reopens the bundle first. Accepted assertions remain in the local store;
rejected ones are not written. Re-importing the same file should not duplicate
assertions. The assertion is still a claim about evidence, not the evidence
itself.

## 4. Join an exact catalog

```text
ase join skill-gap --store .\work\assertions.db --catalog .\work\tasks.json --bundle .\share\bundle --local-map .\share\private-map.json --verdicts .\share\verdicts.json --json
```

The join is read-only and exact-catalog. It does not write the store, does not
widen the catalog, and does not convert an assertion into membership.

## 5. Sharing report

```text
Bundle: <path, digest or identity, generation>
Verified: <bundle checks>
Assertions: <count imported/joined, labels>
Privacy: <redactions applied, no upload, local map kept private>
Limits: <rejected assertions, stale evidence, unverified spans>
```

Never post raw bundle bytes to a chat or provider. If the user asks for a
summary instead, cite the bundle identity and verification result only.
