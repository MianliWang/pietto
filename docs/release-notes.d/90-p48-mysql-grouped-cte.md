### Read the other relations of a file correctly on MySQL

In a single file, a table or query that reads another relation of the file
defines it as a common table expression. MySQL 8.4 merges such a CTE into its
reader when it has no grouping, DISTINCT, LIMIT, windows or output with an
`any` that reads, or stands beside, a column of its row that is not a constant,
as no column of the derived table of a FULL JOIN is, and then misreads some of
its columns; it keeps the other CTEs and may misread one that a statement reads
more than once. `emit-sql --dialect
mysql` wrote SQL for these statements that MySQL refused or answered with other
rows than PostgreSQL:

| Shape | MySQL before |
| --- | --- |
| `having` on a computed column of the other relation that the query selects under another label, only inside an output or beside an aggregate, and `having` on one of two keys of one column name, also of tables | error 1054, `Unknown column ... in 'having clause'`, or the wrong groups without an error |
| An output with the name of a GROUP BY, ORDER BY or window key, a name that differs from it only in case, or a key of a table that the other relation reads under the same alias | the wrong groups, order or rows, or errors 1052 and 1055 |
| A constant, such as `seen = True` or `-1`, of a relation that an outer JOIN may leave without a row, compared by equality with a column, also by an `in` with one option, or read by an `any` | wrong rows without an error |
| A column of such a relation that has a value where its fields are `None`, such as `coalesce(v, 0)`, in a condition that MySQL would push into a grouped or windowed relation, a QUALIFY or a FULL JOIN | wrong rows without an error |
| Either kind in a computed GROUP BY or ORDER BY key or one of two keys that MySQL takes for one, by a `min` or `max` window, or, for a `Date` or `Timestamp`, in a comparison or another expression, but for `is None` and an aggregate or window function other than `min` and `max`; and either kind of a relation whose outputs with an `any` read no column of its row but constants, which MySQL merges too | wrong rows or a wrong order without an error |
| A computed `Float` constant of the other relation, such as `-1.5`, as the first value of a `nullif` that a test for `None` reads | wrong rows without an error |
| Groups, top rows or a range of a relation with grouping, a limit or windows that the statement reads more than once and compares by equality, also beside the key of a table that MySQL joins by its unique key, and `count_distinct` beside a window | the wrong groups or rows, error 1112, or a count of 0 |

```pietto
table loud:
    from users
    select id, name = upper(email)

query shouting:
    from loud
    group by name
    select who = name, n = count()
    having who == "A@B.C"
```

The SQL now reads such a `having` key as `MIN(key)`, for a `Text` key
`MIN(ANY_VALUE(key))`, which is the key, as every row of a group has the same
one: here ``HAVING MIN(ANY_VALUE(`name`)) = 'A@B.C'``. A key that an output
would hide is written with its relation's name, and a table of the query that
the other relation also reads becomes `__pietto_input`. A relation whose column
MySQL would compute for a row that an outer JOIN left out ends with `LIMIT
18446744073709551615`, which keeps every row and stops the merge, wherever a
reader reads that column in another way than the few that MySQL was seen to
read right, and so does the derived table of a QUALIFY or FULL JOIN into which
MySQL would push a condition on such a column. A grouping, order or range key
of a relation that MySQL hashes, and a GROUP BY beside `count_distinct` and a
window, get `COALESCE(key, key)`, which is the key but no index column. The
page lists each form and where it applies:
[Relations of a file on MySQL](../language.md#relations-of-a-file-on-mysql).

Some statements that MySQL already read right take these forms too, such as a
key written with its relation's name that MySQL would have found anyway, a
LIMIT for a row that no data leaves out, a computed key over such a column
beside no other key of its expression, a constant compared with a column by
`!=`, and two keys of one expression over two rows of one relation. A relation
keeps its SQL where a condition of it, or of a reader that MySQL merges it into,
removes the rows that the outer JOIN leaves out, but not for a read in the
relation itself or a test that MySQL would push into a grouped relation, and
where its column is `None` for such a row anyway, such as `lower(email)` or
`Text(age)`. MySQL computes a relation that ends with that LIMIT in full before
the query reads it, without the indexes of its tables, and can no longer skip
that work for a condition that it would prove false through the merge: filter a
large relation itself where the query needs few of its rows. Projects and the
other dialects are unchanged.
