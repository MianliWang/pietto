### A failed job coordinator ends its attempt instead of waiting forever

`save`, `save_recoverable`, `recover` and `relay_live` run their attempt
through the workspace's private coordinator, whose control lane admits the
attempt and stops it at its deadline (`limits.seconds`, or the `seconds` of
`recover`). When that lane failed, nothing admitted or stopped the attempt
and the call waited forever, past its deadline. Now a failed control lane
ends each attempt that it has not started with the terminal `REFUSED`,
stops one that runs as closing the coordinator does (`STOPPED`), and refuses
any later attempt of that coordinator, so the call returns: with that
terminal in its reply, or, when the lane failed before the call submitted
its attempt, with `PIE-R1009` and the detail `RUNTIME_CLOSED`. A `REFUSED`
attempt that the lane was admitting has the settlement `UNKNOWN`, since its
admission may be recorded; a later coordinator settles it.

One way the lane could fail was its first open of the workspace.
Each SQLite connection to `store.sqlite` keeps the files `store.sqlite-wal`
and `store.sqlite-shm`, and SQLite removes them when the last connection
closes. An open of the workspace lists its files and then checks each one,
so when another connection's last close removed a `-wal` or `-shm` file
between the two, the open refused with `WORKSPACE_OBJECT`. Opening a
workspace, and opening a reference sink with its `sink.sqlite-wal` and
`sink.sqlite-shm`, now passes over such a file that is gone, or being
removed, when it is checked. Every other file, and a `-wal` or `-shm` file
that is there, is checked as before.

- Fixed: a public call on a workspace (or on a reference sink) that another
  thread or process closed at the same moment could fail with `PIE-R1009`
  and the detail `WORKSPACE_OBJECT` (or `SINK_OBJECT`); it now proceeds.
- Fixed: `save`, `save_recoverable`, `recover` and `relay_live` could hang
  when the coordinator's control lane failed, for this or any other reason;
  they now return as above.
- Unchanged: no diagnostic code, terminal name or JSON shape is added; an
  attempt that the coordinator admits and runs ends as before.
