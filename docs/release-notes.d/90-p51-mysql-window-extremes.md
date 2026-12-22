### Find `min` and `max` of a MySQL window ordered by the same value

On MySQL 8.4, `min(x)` or `max(x)` over a `rows` frame of a window whose first
`order by` key is `x` could be NULL although the frame held values. MySQL takes
such an extreme from one edge of the frame, and a NULL stood there, or no row:

```pietto
query lowest:
    from readings
    select:
        id
        least = min(level) window(order by level rows unbounded preceding)
```

The same happened under a second name from another table or query, and for
equal expressions.

MySQL SQL, single-file and project, now writes `MIN(COALESCE(x))` and
`MAX(COALESCE(x))` over every `rows` frame of a window with an `order by`, its
own or inherited. Value and type stay the same. Without MySQL's shortcut, a
large partition ordered by `x` takes as long as one ordered by another key.
Other frames, the default one included, other functions and the other dialects
keep their SQL.
