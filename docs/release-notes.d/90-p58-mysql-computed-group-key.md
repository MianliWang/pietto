### Compute over a computed group key on MySQL

A single file can group by a computed `let` and compute further over it:

```pietto
query steps:
    from orders
    let step = amount / 10
    group by step
    select start = step * 10, n = count()
    having start > 0
    order by start
```

`emit-sql --dialect mysql` wrote SQL for this that MySQL 8.4 refused, with
error 1055 for the output and 1054 for the `having`, because MySQL knows a
computed key only as a whole output. It refused a key with `any(...)` there
too.

The SQL now reads the key with `MIN` in these places. Every row of a group has
the same key, so this is the key, with its type. Other whole outputs, and keys
that read only other keys, keep their SQL, but in a `having` that MySQL would
misread otherwise. Projects and the other dialects are unchanged.
