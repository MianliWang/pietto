### `union`, `intersect` and `except` in one file

A single file takes the set operations of a project, on PostgreSQL, MySQL and
SQLite: `union`, `intersect` and `except`, each with `all` or `distinct`, over
sources, tables, queries, local relations and other sets. The subtotals of three
groups are one query now:

```pietto
query by_nation:
    from sales
    group by region, nation
    select region, nation, revenue = sum(amount)

query by_region:
    from sales
    group by region
    select region, nation = None, revenue = sum(amount)

query report:
    union all by_nation, by_region
```

Before, each of these files was refused with PIE-S2334. Columns meet by their
place and have the first operand's names. A column has the type that a
conditional over the operands' values would have: an `Int` beside a `Decimal` and
`Decimal` values of other places widen without a loss, and a column that is only
`None` in one operand takes the type of the others. Where `Float(...)` or
`Text(...)` would make two types one, the message of PIE-S2343 says so. See
[Set operations in a single file](../language.md#set-operations-in-a-single-file).

- **SQLite** has no `INTERSECT ALL` and no `EXCEPT ALL`: Pietto numbers the copies
  of each row and compares the numbered rows. One set takes at most 500 operands
  there. An output that is only `None`, such as `nation = None`, compiles for
  SQLite in every file now, with or without a set; 0.2.8 refused it (PIE-B1000).
  Another query cannot use that column there yet, and `check` warns only of one
  whose SQL does (PIE-S2385).
- **MySQL** gets its own `UNION ALL`, and its own `UNION DISTINCT` where no other
  query reads the set and no column is a `Float`. Every other set is groups of a
  `UNION ALL`: 8.4's own INTERSECT and EXCEPT can lose copies or read a `None` as 0,
  and rows of a UNION DISTINCT that it has stored on disk can be missing below an
  `any(...)`. The groups take a `Text` of any length, and take longer. On 400,000
  integers a side they took 2.5 to 3.2 s, where 8.4's own INTERSECT and EXCEPT took
  0.8 s with the hash table of the default settings and 2.6 s without it, as a
  project writes them. Over few values or long texts they took 2 to 5 times as long
  as with the hash table, and `except all` over 1,000 values 8 times (3.2 s). One
  `intersect` takes at most 128 operands there, and a column over a `Decimal`
  without digits is refused: MySQL could cut its values without an error.
- An `intersect all` or `except all` on MySQL sorts the rows of each operand, and
  fails with error 1038 where one row's texts take more than about a fifteenth of
  `sort_buffer_size`, 17 KB at the default. Raise the variable for such rows.
- An enum column of a set sorts by its labels on MySQL, as one of a
  conditional does, and by its declaration on PostgreSQL.

**Compatibility.** No SQL of a file that compiled before changes. A set without
`all` or `distinct`, or with one operand, was PIE-S2334 in a file and is PIE-S2341
there now, as in a project. `explain FILE` without `--lineage` and projects with
`schema_version = 1` still refuse sets.
