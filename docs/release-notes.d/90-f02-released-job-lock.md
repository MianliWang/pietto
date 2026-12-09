### A job lock that the process released is free

This is a correctness repair: as the
[compatibility policy](../spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top.

In `0.2.4` a saved-result or job call that claims one of a job's locks
right after the same process released it, such as a `save` to the
workspace that an earlier `save` has just returned from, could be refused
as busy when another thread of the process opened a SQLite file at that
moment: the check that refuses a SQLite file that another descriptor of
the process holds open
([one SQLite per file](../execution.md#sqlite-file-route)) kept the
released lock's file open for a few microseconds. A claim now waits for
such a check in flight, so the lock is free, as in `0.2.3`. A lock that
is still held is refused as before.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1009 | a claim of a job lock that the calling process has just released, while another of its threads opens a SQLite file | at times `PUBLISHER_BUSY`, `RUNTIME_BUSY` or `LEASE_BUSY` | claims the lock |
