# Upgrading to 0.2.7

Start with the [0.2.7 checklist](#moving-from-026-to-027). If you use
`0.2.2` through `0.2.5`, also review the items below it marked with
versions newer than yours. Alpha releases can break compatibility.
Check the [support matrix](spec/support-matrix-v1.md) for your platform,
target and execution route.

Use `pietto --version` in the shell. To identify the package installed for
a specific Python interpreter, use its package metadata. Pietto 0.2.7
has no `pietto.__version__` attribute.

```sh
python -c "from importlib.metadata import version; print(version('pietto'))"
```

The [release notes](release-notes.md) and
[archive](release-notes-archive.md) give the full history.

## Moving from 0.2.6 to 0.2.7

- Keep the original environment for old bundles and saved jobs. In a new
  environment, install `pietto==0.2.7` with the [extras](interop.md#installing)
  you use. Check the pandas and Polars pins, restart the editor server and
  recompile from source.
- Check each project and emit its SQL for each target. Review
  [integer arithmetic and Decimal result widths](numeric-types.md),
  especially near overflow and for all-NULL groups. Update snapshots
  for independent sort-key errors, [left join warnings](../examples/README.md#which-customers-should-stay)
  and suggestions to use a grouped alias.
- If a package changes, verify its source and update the
  [dependency pins](project-package.md#laying-out-a-package-root-project)
  up to the root. Pietto projects have no separate dependency lock file.
- Verify declared unique keys before relying on them. The PostgreSQL
  and MySQL execution routes offer `verify_keys=True` for qualifying
  joins with aggregates. The default remains off.
- Keep `change` out of read-only workflows. Inspect one block at a time
  with `emit-change`. The [migration tools](../tools/pietto-review/README.md)
  have their own build and require fresh approval for revised proposals.

## Install and platforms

- **CPython 3.13 or later (`0.2.4`).** `0.2.4` dropped CPython 3.12, on
  which an installer may silently keep or pick `0.2.3`. Pin the version, as
  in `python -m pip install "pietto==0.2.7"`, so that an install on an interpreter or
  platform without a `0.2.7` wheel fails instead
  ([installing a release](project-package.md#installing-a-release)).
- **Four native wheels and no sdist (`0.2.4`).** The wheels are for Linux
  x86-64 and aarch64 with glibc 2.28 or later, macOS arm64 11.0 or later
  and Windows x86-64. Free-threaded CPython, other Python implementations,
  musl, glibc before 2.28, macOS before 11.0, macOS x86-64 and Windows
  arm64 may get `0.2.3` or nothing. PyPI provides no source distribution
  for these native releases
  ([native wheels](release-notes.md#native-wheels-for-four-platforms-and-no-sdist)).
- **What is verified (`0.2.3`, `0.2.4`).** The compiler and CLI are
  qualified with CPython 3.13 and 3.14 on Linux x86-64; `0.2.4` dropped
  the CPython 3.12 cells. Linux aarch64 and macOS arm64 install and are not
  verified. Windows x86-64 is compile-only with CPython 3.13, as since
  `0.2.3`. [Both PostgreSQL routes](release-notes.md#the-postgresql-routes-refuse-on-windows-before-connecting)
  refuse on Windows before connecting. See the [platform table](spec/support-matrix-v1.md#interpreters-and-platforms)
  for all routes.
- **Extras (`0.2.4`).** The extras keep their names. Each `execute-*`
  extra pins PyArrow, and `execute-postgres-adbc` also
  `adbc-driver-postgresql`, since the wheel carries the PostgreSQL, MySQL
  and DuckDB clients and the ADBC driver manager; this replaces `0.2.3`'s
  pins of `psycopg[binary]`, `mysql-connector-python`, `duckdb` and
  `adbc-driver-manager`. As before, `arrow` pins PyArrow and each
  `interop-*` extra only its own library, so install an `interop-*` extra
  beside `arrow` ([Python interoperability](interop.md#installing)). Install
  each extra you use again with the new version, for example
  `python -m pip install "pietto[execute-postgres]==0.2.7"`. `antlr4-python3-runtime`,
  `psycopg`, `psycopg-binary`, `mysql-connector-python` and `duckdb` stay
  installed after an in-place upgrade. Check other packages before
  removing them.

## Python code

- **Removed names (`0.2.4`).** `parse_source(...).ast`, `pietto.semantic`,
  `pietto.ir`, `pietto.sql.emit_postgres_sql`, `pietto.generated` and
  `pietto.indentation` are gone and raise `ModuleNotFoundError`,
  `ImportError` or `AttributeError`; `0.2.3`'s documentation had marked
  them deprecated. Compile with `pietto emit-sql FILE --dialect postgres`
  or, for a project, `pietto.compiler.compile_sql(...)`, and read
  `parse_source(source).diagnostics` for diagnostics alone
  ([the removed names](release-notes.md#the-python-implementation-is-retired)).
- **The VS Code extension's sync script (`0.2.4`).** Its tool contract
  holds only in `0.2.3`
  ([the sync script](editor-lsp.md#the-sync-scripts-tool-contract-023-only));
  the wheel carries the alpha
  [vocabulary file](editor-lsp.md#the-vocabulary-file-alpha) instead.
- **Result classes (`0.2.4`).** `ResultBatch`, `ResultHandle`, `SavedRead`
  and `VerifiedExport` are classes of the extension module, with the same
  names, signatures and data; a `VerifiedExport` behaves differently as a
  Python object
  ([known differences](release-notes.md#known-differences-from-023)).

## Bundles, saved jobs and processes

- **Never migrated (every release).** `load_bundle` refuses a bundle made
  by an earlier release with PIE-R1005, and every call but `inspect_job`
  refuses such a saved job with PIE-R1009 `JOB_COMPATIBILITY`. Restart every
  process that imported Pietto once the new release is installed.
  Recompiling, reading saved results and running again stay apart:
  recompile from source to make new records, read retained bundles and
  saved jobs in an exact environment of the release that made them, and
  run again as a new database execution
  ([installing a release](project-package.md#installing-a-release),
  [bundles and saved jobs](spec/compatibility-policy-v1.md#bundles-and-saved-jobs)).
- **Job locks (`0.2.5`).** In `0.2.4`, opening a SQLite file in another
  thread could make a just-released lock appear busy. A new claim now
  waits for that check to finish. Keep handling PIE-R1009 for a lock
  another caller still holds ([job lock repair](release-notes.md#a-job-lock-that-the-process-released-is-free)).

## Source, SQL and projects

- **`pietto fmt` (`0.2.3`).** `fmt` normalizes the spaces inside a line, so
  where `pietto fmt --check` runs, run `pietto fmt --write`, or
  `pietto fmt --write --project ROOT`, once; the program does not change.
- **Joined aggregates (`0.2.3`).** Check and emit again: an aggregate over
  a JOIN that could count a row twice is refused, with PIE-S2333 in a
  project and PIE-S2381 in a single file
  ([grouped queries](release-notes.md#a-grouped-query-is-keyed-by-its-group-by-items)),
  and so is an aggregate over the `Float` side of an `on` that compares a
  `Float` with an `Int` or `Decimal` key
  ([the `Float` key repair](release-notes.md#a-float--an-int-or-decimal-key-no-longer-matches-the-key)).
- **MySQL SQL (`0.2.3`).** Compare the MySQL SQL you keep: single-file
  `Timestamp` values are `DATETIME(6)`, `nullif` of `Timestamp` values,
  and of `Date` values in single files, keeps its type, single-file `year`
  is a signed `BIGINT`, and a project `count` of a `Float` operation
  computes its argument. Under a tight `resource_limits.sql_bytes`, such a
  project query that verified before can be BLOCKED
  ([against 0.2.2](release-notes.md#breaking-changes-and-repairs-against-022)).
- **DuckDB contracts (`0.2.3`).** A DuckDB emission contract names release
  `2.0.1`; one that names `2.0.0` is BLOCKED with PIE-B1003
  `target_release_not_reviewed`.
- **`min` and `max` of a `let` in a `schema_version = 1` project
  (`0.2.3`).** They are typed as aggregates, as in a single file, so a
  projection without an aggregate beside one, as `z = amount` beside
  `m = max(w)`, is PIE-S2312.
- **`explain --project` (`0.2.5`).** It writes
  `pietto.project-relation-columns.v1` for every project
  ([project relation columns](spec/project-relation-columns-v1.md)).
  `pietto.project-explain.v1`, the evaluation of `[capability_environment]`,
  whose structure alone is still checked, and the pg_trgm and pgvector
  catalogs are gone; to pin a package, compute its digest with the
  [digest script](project-package.md#laying-out-a-package-root-project).
- **Package-root projects (`0.2.5`).** `check --project` checks a
  `schema_version = 4` root with its whole package tree, which `0.2.4`'s
  `explain --project` parsed without checking, so run it once. A root may
  leave out its own `[package] sha256`; one that keeps it needs a new pin
  after `fmt --project --write` changes a module, and every
  `[[dependencies]]` pin stays mandatory
  ([an optional root package pin](release-notes.md#an-optional-root-package-pin)).
- **Window count literals in a project (`0.2.6`).** A project refuses an
  `ntile` count, a `lag` or `lead` offset or an `nth_value` position
  written as an `Int` literal above 9223372036854775807 with PIE-S2104, as
  a single file does, and the error blocks every table and query of the
  project; write the literal within the signed 64-bit range
  ([window count literals](release-notes.md#window-count-literals-beyond-signed-64-bits-in-a-project)).

## Execution

- **Native clients (`0.2.4`).** The [implementation notes](release-notes.md#the-python-implementation-is-retired)
  restate three contracts. Pietto supplies CLI usage text for supported
  Python versions, checks server certificates with its own TLS clients
  and uses the wheel's SQLite for files, the job store and reference sinks.
  The restatement itself requires no changes. Check the repairs below.
- **`mysql_rows` certificates (`0.2.4`).** `mysql_rows` trusts only the
  caller's `ca_file`, no longer the system's CA store as well, and refuses
  a server certificate that names the host only in its common name
  ([`mysql_rows`](release-notes.md#mysql_rows-trusts-only-the-callers-ca-file)).
- **SQLite (`0.2.4`).** `sqlite_file` and the job store run and check the
  wheel's own SQLite, so on Linux x86-64 the interpreter's SQLite no longer
  matters, and a SQLite file that the calling process itself holds open is
  refused.

## Scripts that compare outputs

- **Expected outputs (`0.2.3` to `0.2.6`).** Update the expected
  diagnostics, JSON and SQL of scripts that compare them exactly. `0.2.3`
  gave some refused programs other codes, details or locations, MySQL
  reader refusals PIE-R2007 or PIE-R3004, and LF line ends on Windows CLI
  stdout; after a syntax error, `0.2.4` can report other diagnostics with
  the same codes; `0.2.5` rewords several refusals
  ([against 0.2.4](release-notes.md#breaking-changes-and-repairs-against-024));
  and `0.2.6` rewords the import hints of PIE-S2103 and PIE-S2705 and the
  error of an `--all` selection that matches no owner
  ([against 0.2.5](release-notes.md#breaking-changes-and-repairs-against-025)).
  A release's notes list the differences known when it is made, and a
  later release's notes list one found afterwards. `0.2.6`'s notes add
  three ([the PostgreSQL routes on Windows](release-notes.md#the-postgresql-routes-refuse-on-windows-before-connecting),
  [the `pietto lsp` traceback](release-notes.md#pietto-lsp-writes-no-traceback-after-an-internal-error),
  [documentation corrections](release-notes.md#documentation-corrections)):
  since `0.2.4`, `postgres_adbc` on Windows refuses with PIE-R2003
  where `0.2.3` gave PIE-R3999, and `pietto lsp` writes no traceback after
  an internal error; and `0.2.5` dropped more refusals of
  `explain --project` with the evaluation of `[capability_environment]`
  than its notes name.
- **Known differences (`0.2.3`, `0.2.4`).** Beyond the items above,
  `0.2.4` lists the inputs and behaviours that differ from `0.2.3`, among
  them nesting limits, the ADBC driver's `RECORD` check, a DuckDB error
  after the first chunk, which comes before any batch, and when
  `pietto lsp` answers
  ([known differences from 0.2.3](release-notes.md#known-differences-from-023)),
  and `0.2.3` states three nesting bounds
  ([upgrading from 0.2.2](release-notes.md#upgrading-from-022)).

## Staying on an older release

`pip install "pietto==0.2.6"`, `"pietto==0.2.5"`, `"pietto==0.2.4"`, `"pietto==0.2.3"` or
`"pietto==0.2.2"`, with an extra as in
`pip install "pietto[execute-postgres]==0.2.5"`, keeps that release's
behaviour; `0.2.3` is the last release for CPython 3.12. Each release's own
lists: `0.2.7`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-026)
and [upgrading steps](release-notes.md#upgrading-from-026), `0.2.6`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-025)
and [upgrading steps](release-notes.md#upgrading-from-025), `0.2.5`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-024)
and [upgrading steps](release-notes.md#upgrading-from-024), `0.2.4`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-023)
and [upgrading steps](release-notes.md#upgrading-from-023), and `0.2.3`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-022)
and [upgrading steps](release-notes.md#upgrading-from-022).
