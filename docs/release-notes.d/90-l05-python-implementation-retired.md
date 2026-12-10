### The Python implementation is retired

`0.2.4` switches Pietto to its native build. Every install now runs the
compiler, the CLI, `pietto lsp`, execution and the checks of
`pietto.interop` in the extension module `pietto._native`, and the Python
implementation that `0.2.3` shipped has left the package. `0.2.3` is the
regression oracle, not a contract
([before the first stable release](../spec/compatibility-policy-v1.md#before-the-first-stable-release)):
for every program, project, request and file, `0.2.4` gives the bytes that
`0.2.3` gives on CPython 3.13.13 on Linux x86-64, its stdout and stderr,
exit codes, JSON, SQL, diagnostic texts and written files, but for the
[known differences from 0.2.3](#known-differences-from-023) and the version
that `pietto --version` and `pietto lsp`'s `serverInfo` print. The
conformance corpus in `tests/conformance/` checks this against `0.2.3`'s
stored outcomes (on every change of Pietto, CI compares a fixed subset
of 399 of its 75,382 cells on CPython 3.13.13 on Linux x86-64: 366 of
the CLI's commands and `pietto.compiler`, 3 bundle exports, 8 of
`pietto lsp` and 22 execution sessions; Linux aarch64 then runs the
same 399 cells against that run's Linux x86-64 outcomes, and macOS arm64
the same 399 and Windows x86-64 the 369 that are neither `pietto lsp`
cells nor execution sessions against `0.2.3` on the same runner, macOS's
execution sessions against the Linux x86-64 outcomes; aarch64 and macOS
refuse the two `sqlite_file` sessions by design with PIE-R2002
`SQLITE_BUILD`, as the comparison expects).

The switch retires the Python names that only the Python implementation
gave a meaning (PL.109 (7)); `0.2.3`'s documentation marked them
deprecated:

- the `.ast` of the result of `pietto.parser_api.parse_source(source)` and
  the AST objects behind it; `parse_source(source).diagnostics` stays;
- `pietto.semantic`, `pietto.ir` and their exports, among them `analyze`,
  `build_ir` and `ScriptIR`, and `pietto.sql.emit_postgres_sql`, which
  took that IR: compile with `pietto emit-sql` or
  [`pietto.compiler`](../spec/python-compile-api-v1.md) instead;
  `pietto.sql`'s `SqlArtifact`, `SqlArtifactKind` and `SqlResult` stay;
- `pietto.generated` and `pietto.indentation`, and with them the tool
  contract that `0.2.3` kept for the VS Code extension's sync script. The package
  carries the [vocabulary file](../editor-lsp.md#the-vocabulary-file-alpha)
  `pietto/vocabulary.json` for the extension instead, an alpha surface
  whose name and format may change in any release;
- every other module of the Python implementation, none of them public:
  341 files and 371,767 lines are deleted from `src/pietto`, the
  generated parser moves to `tools/parser_oracle/` for development only,
  and 23 small Python modules stay, which call the extension.

The [compatibility policy](../spec/compatibility-policy-v1.md#python-surface-and-module-boundary)
lists the Python names that stay public. `antlr4-python3-runtime` leaves
the install: the core package depends on no other distribution.

`pietto.execution`'s `ResultBatch`, `ResultHandle`, `SavedRead` and
`VerifiedExport` are now classes of the extension module. They keep their
names, documentation, signatures and data; how a `VerifiedExport` object
behaves as a Python object differs, as the known differences state.

Three contract sentences written in the Python implementation's terms are
restated without changing what they promise:

- the command line's usage messages are the text of the running
  interpreter's `argparse` as Pietto has read it, for CPython 3.13.12 to
  3.13.18 and 3.14.0 to 3.14.10; a later micro version
  prints the text of the newest one read in its minor version, and CPython
  3.15 or later that of 3.14.10
  ([Python compile API](../spec/python-compile-api-v1.md#equality-law));
- `postgres_rows` checks a server's certificate with Pietto's own TLS
  client, no longer with libpq, and `mysql_rows` no longer with OpenSSL
  ([TLS](../spec/support-matrix-v1.md#tls));
- `sqlite_file`, the job store and reference sinks run the SQLite that the
  wheel carries, no longer the standard library's `sqlite3`
  ([SQLite file route](../execution.md#sqlite-file-route)).

`0.2.4` also requires CPython 3.13 or later: on CPython 3.12 an installer
keeps `0.2.3` ([CPython 3.13 or later](#cpython-313-or-later)).

The releases after `0.2.4` stay `0.2.x` until the work of Phases 84 to 89
has shipped. They follow the compatibility policy's rules on repairs and
how they are listed, although no release before the first stable one owes
compatibility, and the breaking items planned after the switch, such as
Nullability v2, wait for `0.3.0`
([the releases after `0.2.4`](../spec/compatibility-policy-v1.md#the-releases-after-024)).
