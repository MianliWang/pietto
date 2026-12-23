### Keep MySQL's connection over an `in` list within an `any` of a grouped query

A single-file query that groups by an `any`, or whose `min` or `max` reads one
through a `let`, can hold an `in` list over a column of its own row:

```pietto
query q:
    from orders
    let late = any(
        orders.region in (1, 2) and visit.day > orders.day for visit in visits
    )
    group by late
    select late, n = count()

query worst:
    from orders
    let late = 1 if any(
        orders.region in (1, 2) and visit.day > orders.day for visit in visits
    ) else 0
    group by kind
    select kind, worst = max(late)
```

With an index on `visits.day`, MySQL 8.4.12 and 8.4.13.1 can lose its connection
over the SQL that earlier releases of Pietto write for the second query, at
default settings and with a few rows. At default settings MySQL refuses their
SQL for the first query with error 1055; without `ONLY_FULL_GROUP_BY` in its
`sql_mode`, or for some such keys beside the primary key, it can lose the
connection there too. MySQL SQL now writes the column so that MySQL reads it as a
value:

```sql
EXISTS (SELECT 1 FROM `visits` AS ... WHERE (COALESCE(`orders`.`region`, `orders`.`region`) IN (1, 2)) AND ...)
```

**The text of these statements changes**, their rows do not: the test is the
same one, and MySQL finds no row by it in either form. If you keep the SQL of
such a query, with the `any` in a key or in a `min` or `max`, emit it again: the
old text can still lose the connection.

The change covers `in` and `not in` with two or more options, wherever they
stand in the `any`, and MySQL SQL of single files alone. A list of one option, a
list over a column of the relation that the `any` reads, a list over a `Float`
column whose SQL already adds `0.0` to it, an `any` in a `where` or an `on`,
every `any` of a query without `group by`, and the SQL of projects, which
compute the key or the value in a relation of its own, keep their text.
([the form](../language.md#relations-of-a-file-on-mysql))
