### `compile_query` takes a `None` default of `lag` and `lead`

`compile_query` refused some valid queries that hold a `None` beside a typed
value with `PIE-R1004` and an `internal_*` word, although `check` and
`emit-sql` took them. It now takes them, and their SQL is unchanged.

| Query | Refused with |
| --- | --- |
| `lag(x, k, None)` or `lead(x, k, None)`, of any type, on PostgreSQL and MySQL. It means the same as `lag(x, k)`, which worked. | `internal_compiled_null_context` |
| `/` or `%` of an `Int` and `None`, such as `n / None`, on PostgreSQL | `internal_compiled_operator_type` |

On SQLite, project `emit-sql` and `compile_query` refused
`lpad(None, width, fill)` with `PIE-B1008` (`internal_plan_ast_correspondence`),
which reads as a defect of Pietto. They now write its SQL, whose result is
`None`, as they do for `lower(None)`.

**Compatibility.** No query is newly refused and no emitted SQL changes. A
program that matches the replaced code or words needs the new ones.
