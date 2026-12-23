### Keep MySQL's INTERSECT and EXCEPT from failing by chance

At its default settings, a MySQL 8.4.12 statement with an INTERSECT or EXCEPT
can fail with error 1037 or lose its connection, by chance, once the set is
larger than 256 KiB and its texts have very different lengths: 48 of 6,117
statements did. Earlier releases of Pietto write such statements for `intersect`
and `except` relations.

Each MySQL statement with one, `distinct` or `all`, now tells the server to use
its older method, for that statement alone:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,hash_set_operations=off') */ ...
```

None of 6,120 statements failed that way. **The text of these statements changes**,
their rows do not. That covers the project output of `emit-sql`, `compile_query`,
bundles, the statements and guards of `mysql_rows`, and those that
`save_recoverable` and `recover` send. A statement without an INTERSECT or EXCEPT,
as one whose set holds a `Float`, keeps its text.

It takes about as long as before while MySQL's table for the set fits in
`tmp_table_size`, 16 MiB by default. Past that, narrow rows with few duplicates,
or with any number of them in an `ALL`, took 1.4 to 5.3 times as long (2.9 s in
place of 0.5 s for 400,000 rows of one `Int` on each side), and rows with a text
of 1,000 characters less time. A `tmp_table_size` that holds the table avoids
the cost
([the numbers](../language.md#mysql-set-memory)).

Put the same hint into a statement that reads a view made from such SQL, because
MySQL drops the hint from the view's own body.
