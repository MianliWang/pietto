### Reuse unchanged modules across edits

For schema-2 projects, the language server and `pietto-cache --session`
now reuse parsed syntax for unchanged modules. In Python pass a
[`ProjectSession`](../spec/python-compile-api-v1.md#incremental-parsing)
in place of the project path to `compile_sql`, `compile_all_sql`,
`compile_request`, `execution.compile_query` or `execution.compile_checks`.
This optional path type is alpha. The existing function signatures, JSON,
diagnostics and parser limits stay the same.

Each request reads its inputs anew and checks the entire project, so editing
an export can change a diagnostic in an untouched importer. The cache holds
source text and syntax in memory for the session. Package trees continue
through full verification. There are no new refusals.
