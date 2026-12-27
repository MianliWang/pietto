### PostgreSQL and MySQL project SQL names a column once and shows its text

A CTE of project SQL no longer repeats the names of its columns in a list after its
own name: each stands once, as the label in the CTE's SELECT. A plain `Text` literal,
or the date beside a `Date`, stands between quotes as it was written, in place of octal
or hexadecimal escapes. Before and now, on PostgreSQL and MySQL
(the `COLLATE "C"` goes by another change, "PostgreSQL SQL converts a value only where that
changes something"):

```sql
WITH "p0" ("c0", "c1") AS (SELECT ... WHERE ("s0"."mode" = CAST(E'\115\101\111\114' AS pg_catalog.text) COLLATE "C"))
WITH "p0" AS (SELECT ... WHERE ("s0"."mode" = CAST('MAIL' AS pg_catalog.text)))

WITH `p0` (`c0`, `c1`) AS (SELECT ... WHERE (`s0`.`mode` = CAST(X'4d41494c' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin))
WITH `p0` AS (SELECT ... WHERE (`s0`.`mode` = CAST(_binary'MAIL' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin))
```

**The SQL text of nearly every project statement with a CTE or a text changes; its rows,
types and collations do not.** A tool that compares or pins that text, or a dbt or cube
export under review, sees the new text once.

A text is plain when all its characters are ASCII letters, digits, spaces or one of
`_-.,/+()&#=`. Every other text is escaped as a whole, as before, so that no quote,
backslash, brace, percent sign, colon, question mark, dollar sign, semicolon, backtick or
control character of it reaches a driver, a shell or a template. On MySQL a plain text
with a letter in it has the introducer `_binary`, so that a connection whose collation
ignores case does not take `'MAIL'` and `'mail'` of one statement for one text. The CTE of rows of
`values` and that of a table function keep their list, because their columns have no
label. [The JSON page](../spec/project-cli-json-v2.md#cte-columns) gives the exact forms.

`pietto export-cube` therefore exports a PostgreSQL query with plain texts, which it
refused for the backslash of their escapes:

```pietto
query shipped_by_mail:
    from lineitem
    where mode in ("MAIL", "SHIP")
    group by mode
    select mode, lines = count()
```

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, PostgreSQL and MySQL, a CTE | `"p0" ("c0", "c1") AS (SELECT` | `"p0" AS (SELECT`; a list only before `VALUES` and a table function |
| The same, a plain `Text` literal | `E'\115\101\111\114'`, `X'4d41494c'` | `'MAIL'`, on MySQL `_binary'MAIL'` |
| Project JSON, the `ranges` of a CTE | `cte_columns_open`, `terminal_column` and `cte_body_open` (`) AS (`) | `cte_body_open` (` AS (`); with a list, as before |
| `pietto export-cube`, a query with plain texts | refused: its SQL holds a backslash | exported |
