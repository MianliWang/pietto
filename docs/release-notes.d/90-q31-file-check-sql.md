### Emit the SQL of a file's data rules

`pietto emit-sql FILE --dialect DIALECT --kind check` writes SQL for every
[data rule](../language.md#the-sql-of-data-rules) of a single file on PostgreSQL,
MySQL and SQLite: each declared `check`, and each rule that a source with a
shape implies, `not_null`, `unique`, the `ensure` of a field's type, an enum's
labels and the shape's `check(...)` items. A rule has two read-only statements:
one counts its violations in one column, `violations`, which is 0 where the rule
holds, and one selects the violating rows. `--name NAME` selects one rule, such
as `orders.order_key` or `lines_have_orders`.

```bash
pietto emit-sql orders.pietto --dialect postgres --kind check --name orders.order_key
```

A condition that is false or None is a violation. Keys, enum labels and the
relationship of a `references` check compare Text by code point, whatever the
column's collation. Any other rule is a query of the target's single-file SQL and
has its limits: a rule that the target cannot state is PIE-B1000 at its
declaration, and the other rules keep their SQL. `--format json` returns the new
document `pietto.check-emission.v1`
([CLI JSON v1](../spec/cli-json-v1.md#check-emission-document)); a failure returns
the `emit-sql` result, whose artifacts then have the kinds `check` and
`check_rows`. Pietto runs none of these statements.

Without `--kind` the SQL and JSON of `emit-sql` are unchanged. Its help and usage
line list the new options `--kind {check}` and `--name NAME`, so `--name` in
single-file mode is now a usage error of its own, `--name needs --kind check`, in
place of `unrecognized arguments`.
