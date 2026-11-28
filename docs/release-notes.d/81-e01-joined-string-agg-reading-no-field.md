### `string_agg` over JOIN rows of a value that reads no field

In an EXPLICIT_MODULES project, `check --project` no longer ends with a
traceback (`ValueError: Aggregate argument requires exact namespace
typing.`, exit code 1) when the value of a `string_agg` over JOIN rows reads
no field of the JOIN's inputs, such as `string_agg(lower(None), ",", order by
orders.id)`, `string_agg("x", ",", order by orders.id)` or `string_agg(v,
",", order by orders.id)` after `let v = upper("x")`. It reports PIE-S2315
(`Aggregate function string_agg requires a direct field argument; expression
arguments are not supported yet`) at the call, as it reports
`count(lower(None))` and `sum(1)` over JOIN rows, and `emit-sql --project`
reports that diagnostic (`BLOCKED`) where it was `INPUT_REJECTED` with
`Project planning roots are unavailable.`

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2315 | a project's `string_agg` over JOIN rows whose value reads no field | `ValueError` from `check --project` | PIE-S2315 at the call |

A `string_agg` value that reads a field, such as `lower(c.name)`, a value
that reads no field without a JOIN, a single file and `min` or `max` of a
`let` name that reads no field are unchanged. No PIE code or detail is
added.
