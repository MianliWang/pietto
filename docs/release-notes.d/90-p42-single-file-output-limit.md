### Limit the SQL that one file emits

Single-file `emit-sql` now stops when the SQL of all artifacts together
passes 64 MiB, the limit that a project batch already has. Relations that
each read the one before write SQL quadratic in their number: an 84 KB file
of 2,000 chained queries wrote 103 MB in 68 seconds.

| Entry | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect D`, text or JSON, with or without `--output` | every artifact, whatever its size | `PIE-B1000` at the relation that passes the limit, no artifact, no file written, exit 1 |

The writing stops at the value that passes the limit, so many files that repeat
a value with long SQL are refused before that SQL fills the memory. That holds
for the keys of a GROUP BY, for the UNION ALL of a MySQL FULL JOIN, which writes
the JOINs before it once more, and for the copies of a relation with an `asof`
JOIN that a MySQL statement reads more than once. All reads of a `Text` constant share one text until the
SQL is written; each read kept a copy before.

A file under the limit emits the same SQL as before. Split a larger file,
or compile it as a project and select its queries.
