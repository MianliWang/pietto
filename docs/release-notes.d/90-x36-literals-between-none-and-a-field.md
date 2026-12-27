### A literal between a field and a missing bound

PostgreSQL and MySQL projects now accept an [enum label](../language.md#enum-order)
or a [date or timestamp](../language.md#date-and-timestamp-literals) written
between a field and `None`. Either bound can be missing. These ranges used
to stop with PIE-B1003.

With `enum Stage: zeta, ok`, `None <= "ok" <= stage` is false for `zeta`
and NULL for `ok` or NULL. For a `Date` field, `day <= "2024-01-31" <= None`
is false for a later day and NULL otherwise.
