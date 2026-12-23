### Refuse SQL past the limits of a MySQL statement

MySQL 8.4 takes at most 64 SELECTs inside one another (error 1473) and 127
windows in one SELECT (error 4086). Project SQL has a SELECT for every `let`
and `where`, so 64 `let` bindings gave SQL that MySQL refused, as did 64
chained tables in both modes. A single file also emitted 128 windows, which a
project already blocked.

MySQL writes a relation again for each read of it as well, so each table of a
chain that FULL JOINs the one before multiplies the SELECTs of the statement.

`emit-sql` now refuses such a relation. A single file reports PIE-B1000. A
project reports PIE-B1007 with
`select_nesting_limit_exceeded`, or with
`relation_copy_limit_exceeded` past 30,000 SELECTs with
their copies, a JOIN counting as ten.

SQL inside the limits is unchanged, and PostgreSQL has none of them.
