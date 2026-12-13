### The `--rewrite-rules` option (alpha)

`emit-sql --project`, in both forms, takes `--rewrite-rules {off,v1}`, and
`compile_sql` and `compile_all_sql` take the keyword `rewrite_rules`, `"off"`
or `"v1"` ([rewrite rules](../language.md#rewrite-rules)). `off`, the
default, keeps every byte of the default compile. A rule set asks for the
compiler's rewrites on PostgreSQL 18.6 project emission only, and rule set
`v1` lists no rule yet: a PostgreSQL emission with `v1` gives the default
compile's JSON document, and its VERIFIED text output gains only the line
`rewrite_rules: v1` after its `literal_policy:` line. No JSON document gains
a member. The option, its keyword and values and its text line are alpha.

With a value other than `off`, a MySQL, DuckDB or SQLite emission is BLOCKED
with PIE-B1003 `rewrite_rules_not_admitted_on_target` at the statement,
beside its other blockers: on DuckDB and SQLite as rule 3a of their rule
tables, after `literal_policy_not_admitted_on_target`, and on MySQL after the
contract's `inconsistent_declared_scope` blockers and
`target_release_not_reviewed` and before every other blocker of the default's
document, alone for a statement that the default verifies. Its suggestion is,
on MySQL, `MySQL emission takes --rewrite-rules off only; rewrite rules are
reviewed for PostgreSQL 18.6`, and the same with `DuckDB` or `SQLite`. A value
outside `off` and `v1` is a `usage` error (exit 2), which `compile_sql` and
`compile_all_sql` return as its document; a single file, `check` and
`explain` report the option as an unrecognized argument, and
`compile_query`, `execute()`, bundles, jobs and relay take no such argument.

The help and usage texts that list the option change: `emit-sql --help`, the
project `--help` of both forms and the usage text of a text-format usage
error, fifteen corpus cells registered under PL.150 (2) (`RG-P88A-01` to
`RG-P88A-15`), and the signatures of `compile_sql` and `compile_all_sql`.
