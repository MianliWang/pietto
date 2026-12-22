### Refuse SQL past the limits of a MySQL statement

MySQL 8.4 takes at most 64 SELECTs inside one another (error 1473) and 127
windows in one SELECT (error 4086). Project SQL has a SELECT for every `let`
and `where`, so 64 `let` bindings gave SQL that MySQL refused, as did 64
chained tables in both modes. A single file also emitted 128 windows, which a
project already blocked.

MySQL writes a relation again for each read of it as well. A chain of 11
tables that each FULL JOIN the one before ended a server with 1 GB of memory.

`emit-sql` now refuses such a relation. A single file reports PIE-B1000. A
project reports PIE-B1007 with
`mysql_select_nesting_exceeds_target_resource_limit`, or with
`mysql_relation_copies_exceed_target_resource_limit` past 30,000 SELECTs with
their copies, a JOIN counting as ten.

SQL inside the limits is unchanged, and PostgreSQL has none of them.
