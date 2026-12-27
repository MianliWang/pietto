### Lists of any length on PostgreSQL

A `collect` holds any number of rows. Before, `execute(..., route="postgres_rows")` counted
the rows of each table first and refused a table of more than 64 rows, a list from a table of
more than 16 and a `Text` of more than 256 bytes. Now it counts nothing before the statement and
bounds what arrives:

- One row with its lists holds at most `batch_bytes`, 1 MiB by default and 8 MiB at most, and
  the lists of one attempt 1,048,576 elements. Past either the attempt fails with `PIE-R3004`
  `collection_limit_exceeded` before the row is read, and the message holds the numbers.
- A batch ends before the row that would take it past `batch_bytes`, so batches can have fewer
  rows than `batch_rows`.
- A query that reads a list behind `any`, `in` or `scalar`, such as
  `any(o.k == k and o.n > 1 for o in counted)` over a query with `n = len(orders.items)`,
  runs. It was always refused.
- The rows are read while the server sends them. The statement has the time left of
  `seconds`, not at most 10 seconds, and an error that the server meets late comes after the
  batches that were complete by then. The deadline and `cancel()` end the statement and its
  session at the server while your code works with a batch too, and the server ends the
  statement of a program that is gone within about a second.
- PostgreSQL's own limit of 1 GB for a value (SQLSTATE 54000, or XX000 for the text of a list)
  has the `detail` `collection_limit_exceeded` where the statement makes a list, with
  `PIE-R3003`.

[Bounded Collect and Unnest](../execution.md#bounded-collect-and-unnest) has the rules.

### Ctrl-C while a PostgreSQL query runs

Ctrl-C ends a call of a `postgres_rows` handle that waits for the server at once, cancels the
statement there and closes the attempt. The outcome has `PIE-R3008`, and `KeyboardInterrupt` leaves
the call. Before, a connection with TLS, the default, waited for the end of the statement, and one
without it left the statement running at the server for up to 10 seconds. In the first moments of
an attempt Ctrl-C was lost, and the call failed with `PIE-R3999`. A signal whose handler raises
nothing no longer ends an attempt without TLS.
[When a deadline or a cancel ends an attempt](../execution.md#when-a-deadline-or-a-cancel-ends-an-attempt)
has the rules.

`PIE-R3002` says that another session can have canceled the statement: that has the same code as
the 10 second limit, and its text named the limit alone.
