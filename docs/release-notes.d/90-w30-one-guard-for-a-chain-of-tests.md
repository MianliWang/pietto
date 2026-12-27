### SQLite project SQL guards a chain of tests once

In `a or b or c`, where the later tests can fail, the SQL keeps a test from running for a
row that an earlier one decides. It now does so with one `CASE` for the whole chain.
Before, each test had a `CASE` of its own that repeated all tests before it: 20 tests of
`n * 3` took 8,087 bytes and 0.81 s for 200,000 rows, and take 2,984 bytes and 0.32 s.
The same holds for a chain of `and` in an output.

| | SQL of `a or b or c` |
| --- | --- |
| Before | `CASE WHEN (CASE WHEN a <> 0 THEN 1 ELSE a OR b END) <> 0 THEN 1 ELSE (a OR b) OR c END` |
| Now | `CASE WHEN a <> 0 THEN 1 WHEN b <> 0 THEN 1 ELSE (a OR b) OR c END` |

The rows and the errors stay the same.
