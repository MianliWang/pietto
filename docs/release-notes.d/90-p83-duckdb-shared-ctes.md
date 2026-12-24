### DuckDB stages are fenced only where a computation is shared

A DuckDB statement with more than one block wrote every stage as
`WITH "x" AS MATERIALIZED (...)`. DuckDB then stored each fenced JOIN stage
whole and joined the stages in their written order: in TPC-H query 8 at
scale 1, six JOIN stages each stored all 6,001,215 `lineitem` rows before the
`where` removed most of them, and the statement held 2.6 GiB of buffers
(21 MiB without the fences). A stage is now `AS MATERIALIZED` only when
later stages read it two or more times, when it computes `row_number()`, since
DuckDB otherwise joins the kept rows to a second read of the table, when it
is a JOIN stage that reads a stage of the first kind, which keeps its written
join order, or when a `where` reads a value of it that would hold more than 100
columns with the stages below it written out; DuckDB inlines the others. Each stage also selects only the
columns that a later stage reads,
or its first column when none is read. A stage with `select distinct`, a set
operation other than `union all` and a VALUES source keep all their columns,
as does a stage with an `order by` key that names an output which its own
`select` computes: with `group by` any output but a field, a single aggregate
or a window, such as `k = len(note)` or `k = count() + 1`, else `k = -amount`,
`k = amount + 1` or `k = amount` of an `Int` field.

The SQL of staged DuckDB statements changes, and its node count and size
fall. Rows and diagnostics do not change, but for three cases. The limits on
nodes, SQL bytes and artifact bytes apply to the statement as written, so a
staged statement that was just over one of them can now emit. A staged
statement that ran out of the route's 1 GiB of memory (PIE-R3003
`OutOfMemoryException`) or of its `seconds` (PIE-R3001) can now return its
rows, since DuckDB no longer stores each JOIN stage whole. And a
statement that failed with PIE-R3003 only on a check of a value that no
result row needs can now return its rows: for example a value of a stage
that the next stage only counts, or of a row that a later `where` or
`limit` removes. Such failures depend on DuckDB's plan
([Arithmetic](../spec/duckdb-arrow-route-v1.md#arithmetic)). In our 37
comparison programs 239 of 262 fences go, and at TPC-H scale 1, under the
route's session settings, no staged statement needs more than 1 GiB of
memory: three needed 2 GiB or more before. Emit the SQL of such a
statement again.
