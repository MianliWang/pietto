### Order by a constant group key

In a single file, a group key can be a constant, such as `let k = 2` with
`group by k, region`. After `select a = k, n = count(), region`, an
`order by a` wrote `ORDER BY 2`, which PostgreSQL and MySQL read as the second
column: the rows came in the order of `n`, and a `limit` kept the wrong ones,
without an error. The statement failed when the number named no column and, on
PostgreSQL, for a negative number, a text, a `Float` or a `Bool`.

`order by` now writes the constant as `group by` does, `COALESCE(2, 2)`, which
sorts nothing. So does `x in ()`, a bare `FALSE`, in either clause, which
PostgreSQL refused. Where a server read the constant right, the SQL changes too
and gives the same rows. A constant output that is no group key stays
PIE-S2380.
