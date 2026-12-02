# Lessons Learned

## [2026-11-20] Corpus denominator drifts during live measurement

**Symptom:** Two index runs minutes apart on the same roots produced different event counts (1,821,081 then 1,821,124) and byte totals; `docs/INITIALIZATION.md` still quotes 3,533 files / 6.171 GB while the live OMP root held 3,873 files / 6,896,241,246 bytes.

**Root cause:** The OMP session corpus is append-only and actively growing; file count and byte size sampled before a run are not the denominator of the resulting index.

**Fix / workaround:** Record corpus file count, byte total, event count and index run timestamp from the same snapshot used for each gate measurement; quote the exact event pool in benchmark evidence. Never reuse a size sampled earlier in the session as the gate denominator.

**Watch out for:** Any before/after performance comparison or published gate against this corpus — a changed denominator can look like a regression or improvement that is only new data.


## [2026-11-20] Borrowed &str fields silently drop escaped JSON prose

**Symptom:** an OMP user line containing `\u00e9` produced zero prose projections even though the same line re-serialized without escapes produced two. Search found assistant text but not the user's two blocks on that line.

**Root cause:** serde_json can deserialize into `&'a str` only when it can borrow from the source bytes. An escaped JSON string needs allocation, so deserializing a struct field typed `Option<&str>` fails; the projection function treated that as "no blocks" and returned an empty vector.

**Fix / workaround:** type projected text and tool names as owned `Option<String>` and borrow with `as_deref()` only for hashing/normalization. Re-derivation from raw uses `serde_json::Value` (owned), so it already handled escapes. Watch for empty projection counts on lines with Unicode escapes or `\"`.

**Watch out for:** lines with Unicode escapes, escaped quotes or unusual tool names; verify projection counts with a small fixture before trusting corpus statistics.

## [2026-11-20] FTS5 auxiliary functions reject a table alias

**Symptom:** `SELECT bm25(f) FROM fts_prose f ...` failed with `no such column: f` even though `f MATCH ?` also appeared in the query.

**Root cause:** SQLite FTS5 auxiliary functions take the virtual table name, not a FROM alias.

**Fix / workaround:** do not alias the FTS table in search SQL; use `bm25(fts_prose)`, `fts_prose MATCH ?` and `JOIN ... ON b.rowid = fts_prose.rowid`. Verify FTS behavior with a tiny fixture before benchmarking a full corpus.

**Watch out for:** any search SQL that aliases an FTS5 virtual table; test the exact query on a fixture before benchmarking or publishing results.

## [2026-11-29] Release README kept pre-publication wording after publication

**Symptom:** After `v0.10.0` was published with its tag and assets, the product README still said they were "not published yet", pointed readers to `v0.9.0` as the latest release, and the plan still marked Sprint 14 as not started while T11/T12 evidence showed packaging and publication were complete.

**Root cause:** Pre-release wording written for a candidate snapshot was treated as durable product text, and no documentation sync was tied to the later publication evidence; status claims about mutable external state (tag/assets/latest) were copied into multiple docs instead of pointing to the release page and verified evidence.

**Fix / workaround:** Use version-matched release links and a statement that the release page is authoritative, so README instructions stay true before and after publication. Update plan/sprint statuses from the T11 review PASS and T12 publish summary, and never describe the next patch snapshot as published until its own release evidence exists.

**Watch out for:** Any release candidate prepared before cutover: do not leave "not live yet", "latest published", or unchecked task statuses in product docs, and do not let a later version bump silently inherit the previous version's publication claim.

## [2026-12-02] Batch report digest changes on float reparse

**Symptom:** `analytics reopen` rejected a freshly written complete or partial batch report with `digest mismatch`; the same report could be reopened when its metrics did not contain a parser-sensitive float.

**Root cause:** The batch digest is computed from compact `serde_json::Value` serialization, then reopen parses the report back into `Value` and serializes it again. With `serde_json`'s default float parser, some decimal `f64` representations do not round-trip to the same value, changing the bytes covered by the digest.

**Fix / workaround:** Enable `serde_json`'s `float_roundtrip` feature for the CLI so parsing reproduces serializer-emitted `f64` values. Keep the digest check unchanged; it still rejects tampered reports.

**Watch out for:** Reopen tests with only simple decimal floats can miss this failure. Use a synthetic aggregate such as `1.5777777777770001`, and check complete and partial reports plus tampering.

## [2026-12-02] Tree fixture unit test counts one extra row

**Symptom:** `test_oracle_children_keep_the_fixture_cost_shape` fails with 15 rows instead of 16.

**Root cause:** The fixture has one header, one user message, eleven priced turns, one zero-cost turn and one missing-cost turn; the test expected an extra row and shifted the last three indices.

**Fix / workaround:** Assert 15 rows and inspect `child-11`, zero cost and missing cost at indices 12, 13 and 14 respectively; leave the fixture and its cost oracle unchanged.

**Watch out for:** Counting fixture metadata as an additional message when changing or validating synthetic tree fixtures.
