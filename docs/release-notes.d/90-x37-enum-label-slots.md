### Enum labels in bind-safe queries

PostgreSQL and MySQL queries now check the [value of a slot](../execution.md#values)
for an enum label before connecting, including after loading a bundle.
With `enum Mood: sad, ok, happy`, replacing `"ok"` in `mood < "ok"` with
`"OK"` now gives PIE-R1004 `slot_value_out_of_range`. Previously PostgreSQL
could reject the cast and MySQL could return NULL for the comparison.
