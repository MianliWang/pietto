### SQLite paging and integer bounds

On a [SQLite project page](../spec/sqlite-project-v1.md#sql), a sort key
that cannot be null can omit `NULLS FIRST` or `NULLS LAST`. A short page
of one table can use a key the statement already requires when every omitted
sort column is still selected. The full order stays when a different scan
could skip a failing check.

Grouping by bounded integer or Boolean columns can now prove that a reader's
integer sum fits. In both single files and projects, when the dividend is
always smaller in magnitude than the divisor, its remainder preserves the
dividend's range. This can eliminate a redundant division check. SQL text
and byte ranges can change. The syntax, results, source checks and refusal
rules stay the same.
