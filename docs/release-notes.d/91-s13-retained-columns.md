### When a retained column is evaluated

The [language guide](../language.md#columns-that-nothing-reads) corrects
the example of an unread integer division under `--literal-policy bind-safe`.
The SQL keeps the parameter slot. PostgreSQL and MySQL can skip the division
when only another column is selected. The generated SQL is unchanged.
