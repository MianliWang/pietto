### The keys that paths and measures rely on

A path of a model reaches one row, and a measure counts each row of its relation once, because the shapes declare the
keys that say so. The statements that test what a query relies on, and `pietto explain --lineage`, name such a key with the
word `measure`:

```bash
pietto emit-sql --project shop --module reports.pietto --kind check --name by_nation \
  --dialect postgres --emission-contract contract.json
```

- Every route proves these keys before the query runs, as it proves those of an aggregate over a JOIN: PostgreSQL and
  MySQL from the catalog, or from the data with `verify="data"`, DuckDB and SQLite from the data. PIE-R2007 names the table and
  the key that does not hold.
- A query whose measures need several SELECTs finds the rows of a measure again by a key. The `not_null` rules of the fields of
  that key stand beside the key, in a file and in the lineage too: with a None there the totals would leave the row out.
- A key that an aggregate of the query itself needs keeps the word `fan_out`, and one that both need has both. The
  words of one rule stand in one order, that of the [table](../language.md#the-rules-that-a-query-relies-on); before, in the order of their
  first use.
- `save_recoverable` and `recover` refuse a query whose measures need several SELECTs: PIE-R1004
  `measure_plan_not_admitted`. `save` takes it.
- `export_bundle` puts the modules that declare the models into the bundle, and the loaded query runs the same SQL.

[The rules that a query relies on](../language.md#the-rules-that-a-query-relies-on) lists the words.
