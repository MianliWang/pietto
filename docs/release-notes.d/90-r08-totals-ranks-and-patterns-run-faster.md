### MySQL computes a checked total once

MySQL fails where a total does not fit its type, because Pietto tests it. That
test read the `SUM` up to eight times, and MySQL computed it each time. It now
reads the total once, with a conversion that fails itself. For a `Decimal` total
of 20 digits or more, in a single file or a project:

```sql
JSON_VALUE(CAST(SUM(`amount`) AS JSON), _utf8mb4'$' RETURNING DECIMAL(38, 4) ERROR ON ERROR)
```

For an `Int` total of a project, `SUM(x) DIV 1`. The same totals fail as before, with
error 1690 (SQLSTATE 22003), and every other row is the same: the two forms gave
the same rows and failures in 30 server settings. The text of the error names
`json_value` or a `BIGINT` where it named a sum before. Inside a statement of your
own that writes, such as `INSERT ... SELECT` or `CREATE TABLE ... AS`, an `Int`
total outside 64 bits still fails and stores nothing, but in MySQL's strict mode as
error 1292 (SQLSTATE 22007). The path of a conversion names its character set, so
that it also works after `SET NAMES binary`.

A single file with seven totals over 600,000 rows took 1.8 seconds in place of
3.0, a project 2.1 in place of 2.9, and most other statements with such totals
0.6 to 0.9 times as long. The divisor of a quotient, a `Float` total and the
`Int` totals of a window over whole partitions keep their tests.

**Compatibility.** The SQL of these MySQL statements changes; emit it again. In a
project's SQL document, the `Int` total has the range roles `aggregate_open` and
`aggregate_guard_close`, and `aggregate_guard_open`, `aggregate_guard_high` and
`aggregate_guard_low` are gone. A checked `Decimal` total has the roles
`decimal_guard_open` and `decimal_guard_close`.

### MySQL reads the first row of each group without an index

MySQL SQL now writes `place == 1` of a `row_number`, `rank` or `dense_rank` as
`place <= 1`. No rank is below 1, so the rows are the same. For `= 1`, MySQL first
built an index over every row of the ranked relation: the newest event of each user
took 2.6 seconds in place of 4.2, and a set, a `scalar` or groups over such rows 0.5
to 0.7 times as long. The test stays `= 1` in a JOIN or a relation that a JOIN reads, in a
`let` that captures the row and beside a test of another relation, where MySQL can join
by that index. What follows a `full join` counts as a relation of its own, because MySQL
stores the joined rows first.

### DuckDB searches a plain `like` pattern the fast way

The DuckDB routes wrote `ESCAPE '!'` after every `like`, which kept DuckDB from
its fast search and from filtering before a JOIN. A literal pattern without `!`
now has no such clause:

```sql
WHERE ("c2" LIKE '%green%')
```

A JOIN of six tables with such a filter took 0.44 seconds in place of 2.5. A pattern
with a `!`, or from a parameter, keeps the clause. PostgreSQL and MySQL lose nothing
by it, and their SQL stays as it is.
