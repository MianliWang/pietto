### Wrong calls in `pietto check`

`pietto check` names a wrong call with the same code, text and place in a single file and in a
project, but where the diagnostics page says otherwise, and no longer ends in a panic at one:

- A project reports each error of every `order by` key. Before, `order by lower(id)`, `lower()`,
  `now(1)` or `sum(id)` passed `check --project`, and `emit-sql` said only
  `order_by_evidence_missing`; with a JOIN an aggregate there was the bare PIE-S2333, and the
  keys after the first wrong one were not checked. Now they are PIE-S2104, PIE-S2105, PIE-S2308
  and PIE-S2395, as in a file.
- `any(...)` inside a `max(a, b)` or `min(a, b)` in `order by` or `having` is PIE-S2334 in both
  modes, as without the `max`. Before, a file passed and a project ended in a panic.
- A JOIN beside an `any(...)` whose relationship gets a row of another shape is PIE-S2604 in a
  project. Before, that was a panic, or an unknown field beside it lost its hint.
- `coalesce()`, `nullif()`, `coalesce(None)` and `nullif(None)` are PIE-S2104 for their number of
  arguments. Before, a file passed them and `emit-sql` failed with PIE-B1000, and a project said
  only PIE-S2333. The same holds for the one argument of `string_agg(len(7), order by id)`.
- `select distinct` over groups, and a grouped query that reads a table with a JOIN, name each
  wrong call of their outputs. Before, a project dropped it.
- A window function such as `ntile` whose argument holds an `any(...)` is no longer an unknown
  function (PIE-S2103) in a project.
- An `any(...)` in the text, the separator or an `order by` key of a `string_agg` compiles in a
  project, as in a file. Before, `check --project` passed it, even with an unknown field in it,
  and `emit-sql` said only `expression_evidence_missing`.
- `max(a, b)` and `min(a, b)` of a call that holds an `any(...)` over a relationship, such as
  `max(abs(qty if any(Sold(sales, p) for p in prods) else 1), 1)`, compile in a project. Before,
  `check --project` passed them and `emit-sql` said `Target evidence is foreign or inconsistent`.

What `check` refuses now and passed before had no SQL, as `emit-sql` refused it, but for three
kinds. A file with a `let` that nothing reads, such as `let w = coalesce()`, had SQL. So had
`coalesce(x)` with its one argument over a source without a shape, for MySQL. And a wrong
`order by` key in one table or query of a project now stops the SQL of all of them, as every
other error in it does. The [diagnostics page](../spec/diagnostics.md#semantic-diagnostics)
lists where the two modes still name different mistakes.
