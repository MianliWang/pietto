### Saved, recovered and relayed runs say why they failed

- `SaveReply` and `RelayReply` have a new last field, `failure`: the `Failure`
  that `execute()` gives for the same cause, with its code, detail word, SQLSTATE
  and, for a declared fact, the relation and the field or key, or the result column
  of a refused value. It is `None` where
  nothing failed. Before, such a reply said only `FAILED`.
- A run that finds no room in the workspace is refused at once, with `terminal`
  `REFUSED` and the cause in `failure`. Before, it waited until its `seconds` ended.
- A relay into a sink that is full ends `FAILED` with `PIE-R1002`
  (`sink_budget_limit_exceeded`). Before, it waited until its `seconds` ended.
- A relay into a sink that another process writes into waits `sink_busy_seconds` once, then
  replies with `PIE-R1002` (`sink_in_use_conflict`) in `failure` and a `cleanup` handle.
  Before, each row of the batch waited that long, and a long batch reached the deadline.
  A sink's own error no longer blames the workspace. The
  `close()` of its handle no longer ends such a relay with another error: it tries
  once more, and is refused while the sink still refuses the row.
- A recoverable run fails with the words of `execute()`: `PIE-R3004` with
  `resource_limit_exceeded` past `max_rows` or `max_bytes` and with
  `batch_limit_exceeded` past `batch_bytes`.
- A recoverable run on `mysql_rows` whose query has a form that recovery does not
  read fails with `PIE-R1004`, as the preparation on PostgreSQL does.
- `save_recoverable` with a `job` runs. Before, each such run ended `FAILED`.
- A statement on `postgres_rows` or `postgres_adbc` that the attempt's `seconds` ended
  is always `PIE-R3001`. Before, it was sometimes `PIE-R3002`, the code of the 10
  second statement limit.
- Five causes with `PIE-R1009` have detail words of their own: a `recover` whose
  source changed since the save (`recovery_source_mismatch`), a workspace that
  is full (`workspace_budget_limit_exceeded`, before `internal_workspace_budget`) or
  holds as many records as it can (`workspace_record_limit_exceeded`, before
  `internal_store_limit` or `internal_runtime_unit_bound`), a full disk of a workspace
  or sink (`local_disk_limit_exceeded`, before `internal_store_full`,
  `internal_workspace_space` or `internal_sink_space`), and a
  `budget_bytes` of `create_workspace` outside its bounds
  (`workspace_budget_out_of_range`, before `internal_workspace_budget` too). A
  `budget_bytes` of `create_reference_sink` outside them is `PIE-R1002`
  (`sink_budget_out_of_range`).
- A saved, recovered or relayed result of more than 256 batches, 65,536 rows with the
  default `batch_rows`, fails with `saved_batch_limit_exceeded`: start again with a
  larger `batch_rows`. A generation with 1,024 attempts has
  `saved_attempt_limit_exceeded`. Before, the reply said only `FAILED`.
- The workspace keeps the failure with the end of the attempt. The same call with
  the same `operation` gives it again, also in a later process.
- `create_workspace` creates a workspace of format v8. `open_workspace` still
  opens v7, where the reply of a run has its `failure` but a later process has
  `None`.
- An earlier Pietto refuses a v8 workspace with `PIE-R1009`.
