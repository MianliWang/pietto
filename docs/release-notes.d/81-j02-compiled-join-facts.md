### Compiled bundles rebuild JOIN facts as `check` derives them

The replay of a compiled bundle now derives each JOIN's keys, grain and
fan-out facts by the rule that `check` uses: live semantic analysis is the
only authority for them ([decision record](../decisions.md), PL.61). An
`on` that matches a key of a JOIN input, such as the GROUP BY keys of a
grouped query, proves in the replay that a row matches at most one row only
where `check` proves it, and a JOIN onto a grouped query's GROUP BY keys
proves an aggregate's fan-out in the replay as it does in `check`.

`compile_query` now compiles a query that joins a query grouped by keys
that cover a declared `unique(...)` key and then aggregates, such as
`result` below, on PostgreSQL and on MySQL, and `export_bundle` and
`load_bundle` accept its bundle; `0.2.2` refused it:

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query per_id:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query result:
    from lhs
    let g = per_id
    inner join g on g.id == lhs.key
    group by lhs.id
    select:
        k = lhs.id
        n = count(lhs.id)
        m = count(g.n)
```

Changed diagnostics (queries `0.2.2` refused; no other outcome changes):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1999 | `compile_query` of a query described above | `REQUEST_UNCLASSIFIED` | compiled |

No PIE code or detail name is added. What `check` reports and what
`emit-sql` writes, its SQL bytes included, are unchanged, and each query
whose bundle loaded and replayed still compiles, and its new bundle loads
and replays the same SQL.
