### Verify the distance calculation in project SQL

PostgreSQL and MySQL [emission documents](../spec/project-cli-json-v2.md)
for `recursive union distinct as distances` identify both reads of the
previous distance with `walk_distance`. The verifier checks that
`walk_increment` adds one per edge and `walk_bound` stops expansion at
the count of distinct endpoint pairs. These checks apply even if the
query selects only the distance.

Under [`bind-safe`](../execution.md#values), PostgreSQL and MySQL
now keep the compiler's walk depths and filters in SQL. This protects
both a zero-step walk and an empty graph from changes to `values`.
Check `query.slots` again if you pass values. You can still bind eligible
literals in the surrounding query.

The internal SQL plan document now accepts the `contextual_typed_null`
reason for a verified `None` whose type comes from its context. This
covers the hidden seed keys of a recursive walk and expressions such
as `None not in tag_ids` under both literal policies. The NULL stays
in SQL and takes no binding slot.
