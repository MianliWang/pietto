### Test the facts that a query relies on

Pietto takes from a shape that a field without `| None` holds no NULL and that a
`unique(...)` key has no duplicates. `emit-sql --kind check --name` now also takes a
table or query, and writes the statements of
[the rules that its SQL relies on](../language.md#the-rules-that-a-query-relies-on):
the fields that it reads, and the keys by which Pietto admitted an aggregate over a
JOIN, a `first` or `last`, a collected list as a `group by` key or in a `select
distinct`, an `asof` JOIN or a sum. It works for a file and for a
project, on every target that the query has.

```bash
pietto emit-sql shop.pietto --dialect postgres --kind check --name region_totals
```

Each first statement counts the violations: where every count is 0, the data holds each
of these facts. In `pietto.check-emission.v1` the `owner.kind` is then `table` or
`query`, and the member `roles` of a check says what the rule is for: `read`,
`fan_out`, `ordered_value`, `collect_order`, `asof` or `sum_bound`. It stays empty for a rule selected by
its own name ([CLI JSON v1](../spec/cli-json-v1.md#check-emission-document)).
`compile_sql(...)` and `compile_all_sql(...)` with `kind="check"` select in the same way.

The usage error for a name that selects nothing now ends in `the file has no data rule,
table or query of this name`, and a project's lists its checks, tables and queries.
Without `--kind check` the SQL and documents are unchanged.
