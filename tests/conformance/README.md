# Conformance data

`tests/test_harness_conformance.py` and `tests/_pietto_harness_conformance_ab.py`
read the files here.

- `corpus.tar.xz`: the database-free corpus of the reference release, Pietto
  `0.2.3` (commit `6e2883f3`, tree `fa4d1882`), captured from the PyPI wheel
  `pietto-0.2.3-py3-none-any.whl`, SHA-256
  `5c2da5bfd50b3164414a39a789ebc3f6853bf15558187a8f11da9e07c3ff6ac2`, on
  CPython 3.13.13 on linux-x86_64: the CLI's commands and `pietto.compiler`
  (73,061 cells), `pietto lsp` (1,099 transcripts and 131 from the LSP
  tests) and the in-process execution sessions of `pietto.execution` and
  `pietto.interop` (939 cells, none needing a database server, run in an
  install with the execution extras and none of `pietto.interop`'s target
  libraries), and 181 cells whose file names or arguments are not UTF-8
  (env `E0-linux`, run on Linux only, since macOS and Windows file systems
  cannot store such a name), 75,382 cells in all once 29 cells are left out
  whose inputs are not portable (a reserved device name, names differing only
  by case, characters Windows forbids). Each cell was captured twice, in reverse order and under
  another hash seed, with byte-identical results. The pack is binary so that
  Git keeps the inputs' line endings. Its member layout is in
  `tests/_pietto_harness_conformance_corpus.py`. An install is compared
  with these outcomes only on that interpreter and platform, since some of
  them are the interpreter's (`argparse`'s messages among them); elsewhere
  that comparison skips. An exec cell runs only in an install with the
  `execute-duckdb` extra. The version the install prints (`pietto
  --version`, the LSP `serverInfo`) is compared as `0.2.3`'s, a masked
  difference that only a `MASKED` row naming `producer.version` passes. The capabilities that the LSP
  `initialize` answer advertises since `0.2.3` are taken out for the comparison, a
  masked difference named `initialize.capabilities`.
- `masks.jsonl`: for each of the 580 cells that print a query bundle, the digest
  of the reference release's stdout with its four `bundle.*` frames empty. The
  release's bundles have another format, so no install prints the same frames;
  the exit code, the stderr and the live and the loaded query's frames are still
  compared. Taken from runs of the same `0.2.3` wheel whose outcomes were the
  stored ones. It replaces the pack's own `golden/masks.jsonl`.
- `register.toml`: the differences that may pass, written and approved by
  the lead alone; the harness never writes it. Each row pins the match set of
  its selectors, so a row whose match set moves, or that matches a cell that
  no longer differs, fails; a row with no cells names its reproducer
  instead, a test node or a script in the tree, which the loader checks.
  A glob matches each of the four `::` segments separately, with case
  preserved. The comparator narrows candidates by the literal prefix of
  the input segment and reuses hits only for the same ordered cell IDs
  and selectors. Each comparison still checks the pins of every row,
  including quarantined rows.
  `tests/_pietto_harness_conformance_shows.py` says what the cells of each row
  show, and a cell that shows something else fails too
  ([development](../../docs/development.md#native-validation)).
- `sum-outcomes.json` binds the three sum rows to the expected process
  outcome of each input. A non-null field elsewhere in a result, a
  different default in SQL, or a failed read after a valid schema can
  all match a row's text pattern. The comparator also checks the exit,
  both streams and file changes with the pack's
  `pietto-conformance-outcome-1` digest.

  To review these outcomes, first reproduce the anchor bytes. Derive
  `explain` with the reference implementation's aggregate and window
  sum types set to non-null, including all dependent fields. Keep its
  other types and warnings. For SQL, give a possibly empty sum a typed
  zero and omit null ordering on sum keys. Retain the separate integer,
  date and percentile changes in the overlapping rows. For execution,
  use the original tables and calls. Make the sum field required, replace
  missing sums by zero, evaluate group filters again and account for the
  resulting batch sizes. Retain the existing errors and file effects.
  Verify those predictions against the release build. Never regenerate
  this reference from the build under test.
