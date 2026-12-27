### UUID fields in empty lists and ranges with a missing bound

In a DuckDB project, `uid in ()` is false and `uid not in ()` is true
even when the `UUID` field `uid` is NULL. SQLite projects still require a
nonempty list.

PostgreSQL and MySQL projects now accept a [UUID literal](../language.md#uuid-literals)
in the middle of a range with one missing bound. For example,
`None <= "00000000-0000-0000-0000-000000000001" <= uid` is false for the
nil UUID and NULL for every other value. The missing bound can also come
last. Both fixes remove a PIE-B1003 refusal.
