### Relations that read the one before them twice no longer double the compile time

When a relation read another one twice by JOIN, and the next relation read that
one twice, each further level doubled the time and the memory of the compiler, on
every target. The same happened, by JOIN and not by level, for JOINs that match
no unique key of rows that have two, such as a surrogate and a natural key: with
three keys each JOIN tripled them. No program now doubles by either.

No SQL, JSON or lineage changes, and there is no new limit on the levels or on
the JOINs.

On one machine:

| Program | Command | Before | Now |
| --- | --- | --- | --- |
| 14 levels of JOINs | `emit-sql --project` | 12.7 s, 296 MiB | 0.15 s, 70 MiB |
| 14 levels of JOINs | `compile_query` | 16.2 s, 296 MiB | 1.0 s, 146 MiB |
| 14 levels of GROUP BY over a JOIN | `check --project` | 11.8 s, 558 MiB | 0.1 s, 50 MiB |
| 14 levels of GROUP BY over a JOIN | the editor, to its first diagnostics | 4.2 s, 171 MiB | 0.2 s, 51 MiB |
| 14 levels of GROUP BY over a JOIN | `emit-sql --project` | 21.8 s, 600 MiB | 0.2 s, 75 MiB |
| 14 levels of GROUP BY over a JOIN | `compile_query` | 33.0 s, 932 MiB | 1.0 s, 147 MiB |
| 14 JOINs on no key, rows with two keys | `check --project` | 84 s, 87 MiB | 0.2 s, 55 MiB |
| 10 JOINs on no key, then 25 on a key, rows with two keys | `emit-sql --project` | 77 s, 3,106 MiB | 4.2 s, 306 MiB |
| 40 JOINs of one query, each on a key | `compile_query` | 30 s, 371 MiB | 5.5 s, 351 MiB |

The 25 JOINs cost about the same with RIGHT or FULL JOINs, and whether the keys may
be None or not. `explain --lineage` with a contract, `capabilities`, `export-dbt` and
`export-cube` gain in the same way. `check`, `emit-sql` and `compile_query` now
take time in proportion to the levels. The JOINs of one query still cost more
than that: twice as many take three to four times as long, in `emit-sql` and in
`compile_query`, because the plan lists for each JOIN every column of the ones
before it. A deep program can still meet the existing limits of a target, such
as the number of copies of a relation on MySQL.
