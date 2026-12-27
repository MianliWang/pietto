### Run a project's data rules

`pietto.execution.compile_checks()` compiles the
[data rules of a project](../language.md#data-rules-of-a-project), and `check()` counts
the violations of each of them on `postgres_rows`, `postgres_adbc`, `mysql_rows`,
`duckdb_arrow` and `sqlite_file`:

```python
checks = compile_checks("shop", dialect="postgres", emission_contract="contract.json")
report = check(checks, route="postgres_rows", access=access, premise=premise)
if report.status != "PASSED":
    for result in report.results:
        print(result.module, result.name, result.status, result.violations)
```

All rules run in one attempt over one read-only snapshot, and the
[report](../execution.md#data-checks) gives the `status` and the `violations` of each.
With `samples=N` a `FAILED` rule also gives at most N of its violating rows; without it
only counts leave the database. A rule that relies on a declared key, not-null field or,
on `duckdb_arrow` and `sqlite_file`, domain that the data breaks, or whose own statement
fails, is `UNPROVEN` and has the `failure` that says why; the other rules are counted as
usual. An attempt that ends early raises
`AttemptFailed`, whose `failure` has the new fields `rule` and `rule_kind`. The calls are
alpha.

New detail words: `checks_missing` (`PIE-R1001`), `checks_type_mismatch` and
`samples_out_of_range` (`PIE-R1002`), and `statement_warning_found` (`PIE-R3003`), a MySQL
statement that gave a warning.

### A PostgreSQL table that is reloaded during an attempt is not read as empty

`execute()`, the saved results and `relay_live()` on `postgres_rows` and `postgres_adbc`
qualified their sources and then ran the statement on one snapshot. When another session
truncated and filled a table again in between, or rewrote or replaced it, the snapshot
saw the table as empty and the result had none of its rows. An attempt now takes the lock
of a `SELECT` on each relation that it reads before it takes its snapshot, so such a
session [waits](../execution.md#locks) until the attempt ends. A role with `SELECT` on
some columns of a table only cannot lock it first: its attempt ends with `PIE-R2007` and
the new detail word `source_relation_conflict` where a relation was reloaded while it
opened.
