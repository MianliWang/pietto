### Measures of several relations in DuckDB projects

- A DuckDB project emits and runs a query that reads [measures of several
  relations](../language.md#measures-of-several-relations-in-one-query), as the total of orders beside the quantity of
  their lines by nation, in every form that PostgreSQL takes, unless the query holds what DuckDB takes in no query.
  No repeated row changes a measure. The key that tells the rows of a relation apart can be a `UUID`.
- `execute(route="duckdb_arrow")` first checks the declared keys that the plan relies on, also where the measures only
  count: a customer that stands twice in the input is `PIE-R2007` `source_key_duplicate` and no wrong count.
- `count_distinct(a, b)` of several fields is taken in a statement of [several
  stages](../spec/duckdb-arrow-route-v1.md#multiple-stages) too, where it was PIE-B1003 `aggregate_not_admitted`. The SQL of every
  other query without a model is what it was.
