### Recompile a selected query after a private edit

Python's `compile_sql` with a `ProjectSession` and the equivalent
`emit-sql --session` command can reuse semantic analysis, IR and a verified
plan across edits outside the selected module and its imports. In a
schema-2 project, this can include renaming a field in a private query
that only projects input fields. The compiler still checks the changed
module, reads every selected file and reports each current source digest
and size. It also avoids binding the same imports twice when checking a
project with models. SQL, diagnostics and document formats are unchanged.
