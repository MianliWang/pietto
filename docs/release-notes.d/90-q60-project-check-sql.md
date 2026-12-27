### Emit the SQL of a project's data rules

`pietto emit-sql --project ROOT --kind check` writes the two read-only statements
of a [data rule of a project](../language.md#data-rules-of-a-project), its count of
violations and its violating rows, on PostgreSQL, MySQL, DuckDB and SQLite:

```bash
pietto emit-sql --project shop --module orders.pietto --kind check \
    --name orders.order_key --dialect postgres --emission-contract contract.json
pietto emit-sql --project shop --all --kind check \
    --dialect postgres --emission-contract contract.json
```

The rules are those of a single file, and one more: `SOURCE.FIELD.domain` finds the
values that the storage holds and the field's emission contract excludes, such as
an integer outside its `int_range`, a `NaN` or a date that MySQL stored under
`ALLOW_INVALID_DATES`. Not-null, key, domain and coverage rules have fixed
statements, which Pietto reads back before it writes them. They rely on nothing
the contract says of the rows, so they need no `row_domain_matches` premise and
test whether a source may promise it. Any other rule is a query of the project and
has the [limits of its target](../language.md#data-rules-of-a-project). A rule that
the target cannot state is BLOCKED, a key or a domain with the new detail
`check_condition_not_admitted`, and the other rules keep their SQL. A key of type
`Json` is such a rule, and on DuckDB the domain of a `Json` field.

**`emit-sql --project ROOT --all` without `--kind` now also emits each `check` that
the project declares**, after its tables and queries; a project without a `check`
block gets the same bytes as before. The document of a rule is
[`pietto.check-emission.v1`](../spec/cli-json-v1.md#check-emission-document), as a
file's, with the mode `project`, its `status` and the sources that each statement
reads. `compile_sql(...)` and `compile_all_sql(...)` take `kind="check"`. The help
and usage texts list `--kind {table,query,check}`. Pietto runs none of the
statements.
