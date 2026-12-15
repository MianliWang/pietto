### Compose MySQL text expressions

Use `concat(code, "雪", code)` with a bounded text column. MySQL projects
cast the result to the sum of the character bounds in the shared text
profile. A NULL argument makes the result NULL. Pietto checks the width
against the server packet limit before execution.

You can also use `lpad(code, 6, "0")` inside a filter or a query with
joins, ordering or a limit. A longer code passes through unchanged. Use
a row `let` to name a calculated input before padding it. The width must
be proven between 0 and 256.
