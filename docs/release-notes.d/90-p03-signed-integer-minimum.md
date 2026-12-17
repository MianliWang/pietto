### Use the full signed Int range in project filters

PostgreSQL and MySQL projects can now emit and execute predicates such
as `where id >= -9223372036854775808`. SQL casts the signed value
directly even under `bind-safe`. It takes no slot. Use a named `Int`
parameter to vary the threshold. Ordinary `Int` slots can still bind
the minimum in both source and compiled queries.
The offline importer can recompile
PostgreSQL reports using this lower bound. Positive 2⁶³ and values below
the minimum remain out of range.

MySQL `save_recoverable` and `recover` still refuse newly supported
forms with `PIE-R1004` `PUBLIC_R2_UNQUALIFIED_FORM` before workspace or
database access, unless an earlier check already refused the query.
For a blocked expression such as `-9223372036854775808 / -1`, MySQL
now reports `PIE-B1003` for the operation instead of `PIE-B1002` for
the valid lower bound.
