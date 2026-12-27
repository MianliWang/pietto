### `duckdb_arrow` takes larger inputs, runs on four threads and lets the caller choose

`execute(route="duckdb_arrow")` admitted 256 MiB of captured columns, gave
DuckDB 1 GiB of memory and ran on one thread, with no way to change any of
them. The defaults are now 1 GiB, 2 GiB and four threads, and
`resources=DuckDBArrowResources(input_bytes=..., memory_bytes=..., threads=...)`
sets them for one attempt, up to 16 GiB, 32 GiB and 16
([resources](../spec/duckdb-arrow-route-v1.md#resources)).
`outcome.resources` holds what the attempt used.

- A request above a ceiling is refused with PIE-R1002
  `resources_out_of_range`, never lowered to it. `resources` on another route
  is PIE-R1002 `resources_not_admitted`, and a value of another type
  `resources_mismatch`.
- A statement that needs more than its memory limit still fails with PIE-R3003
  and now has the detail `memory_limit_exceeded`. Its text, as that of
  `capture_limit_exceeded`, names the argument that raises the limit.
- **What no order decides now changes from run to run**: the order of rows
  without `order by` and of rows that tie on every sort key. Pietto never
  promised it. The rows that a `limit` keeps and the values of a window do not
  change, as [an order whose ties could change them](../language.md#rows-that-tie-in-an-order)
  is refused. End the order with a unique field, or pass
  `DuckDBArrowResources(threads=1)` for the same rows in the same order.
- A statement with an `avg`, or a `Float` `sum`, variance or standard
  deviation, runs on one thread unless you set `threads`, so its last bits stay
  the same in every run.

On DuckDB a `Float` zero that stands for equal rows is always `0.0`: a group
key, a `select distinct` value, a `min` or `max`, and a row of a set operation
other than `union all`. It was `-0.0` or `0.0` by the row that DuckDB took. The
SQL of these statements writes `+ 0e0` after the value; emit it again. Values
that compare equal stay equal, and a plain projection keeps its sign.

`failure.cause` names DuckDB's own class, such as `InvalidInputException` or
`InterruptException`, also for an error or a cancellation while a batch is
read, where it was `OSError`. The detail words do not change. The first read
of a statement runs when the result is opened, so an error in its first rows is
raised there.
