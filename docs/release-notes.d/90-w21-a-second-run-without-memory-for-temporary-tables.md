### A second run when MySQL has no memory left for temporary tables

While other sessions use up a MySQL server's memory for temporary tables, a statement that reads
a grouped, distinct or windowed relation twice fails with error 1146. Before, `execute()` gave
that failure to you, `PIE-R3003` `temporary_table_memory_limit_exceeded`, with the advice to try
again. Now `mysql_rows` does it by itself: if no batch was handed out yet, the attempt begins once more in a
new transaction, with all its checks, and with `big_tables` on for its own session, so that the temporary
tables are on disk.

```python
with execute(query, route="mysql_rows", access=access, premise=premise) as result:
    batches = list(result)
result.outcome.notes  # ("second_run_with_big_tables",), and () as a rule
```

- The rows are those of the moment of the second run. An attempt with one took one to four times as
  long as an attempt in memory. `limits.seconds` bounds both runs together.
  If a socket timeout reports the expiry before the timer wakes up, the
  attempt still ends with `DEADLINE`. An earlier read timeout remains a failure.
- There is one second run at most. If it fails so too, the error is the one of before and says
  `the second run with big_tables failed too`.
- `save` and `relay_live` do the same, and `inspect_job` shows the word in the new `notes` of a
  generation. `save_recoverable`, `recover` and `check()` keep to one run.
- `ExecutionLimits(second_run=False)` turns it off.

[A second run](../execution.md#mysql-second-run) has the rules.
