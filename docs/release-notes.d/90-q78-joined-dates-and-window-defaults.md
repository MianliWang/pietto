### Dates through every JOIN, and window defaults over computed columns

A project query may read a `Date` through a CROSS JOIN, a PostgreSQL FULL JOIN
and a `where any(...)` or `not any(...)` filter before a JOIN, whatever other
fields its sources have:

```pietto
query later_days:
    from visits
    let c = customers
    cross join c
    where c.joined_on > visits.day
    select visit = visits.id, customer = c.id
```

This was refused (PIE-B1003 `field_meaning_not_admitted`) as soon as one of
the shapes had a `Timestamp` or `UUID` field, even one that nothing read, and
compiled without such a field. The refusal now follows from what the query
reads: only a `Timestamp` or `UUID` that it reads through a JOIN is refused
beside a CROSS JOIN or such a filter, as before. A `let` with `capture` lines
counts the fields that it names, no longer every field of the captured input. The
hint no longer names `Date` or captured inputs.

`lag` and `lead` take a default, and offset 0, over a computed column of an
earlier table, as in `lag(v, 1, 0)` where `v = amount + 1`, in single files and
projects on PostgreSQL and MySQL and in DuckDB projects. The check refused them
with PIE-S2104 `value type must be concrete`, although only whether the column
can be null was unknown, not its type. The result's nullability is unknown too,
and `explain` and the columns of `emit-sql` say so, as they do for `v`; the
columns of `emit-sql` for a DuckDB project say true or false for both. Every
later query reads the result like any computed column.

A project query that selects a collected list in a relation `let` whose body has
a JOIN ended the compiler with a panic. It is PIE-S2805 at the field, with the
way: select the list in the table or query itself. A `group by` of such a list in
a relation `let` ended in a panic too, and is PIE-S2805 at the key.

A project query ended the compiler with a panic where the argument of an aggregate
window broke a rule of its own expression, as `max(amount == None)` beside a JOIN
does. It reports what a single file reports, here PIE-S2315.

The SQL of queries that compiled before is unchanged.
