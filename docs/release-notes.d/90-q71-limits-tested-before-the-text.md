### Test the limits of a statement before its text is written

A short file could make the compiler use gigabytes of memory, or abort,
before it reached the refusal that a limit promises. On SQLite some accepted
statements failed at `Connection.execute`. Each limit is now tested before
the text or the copy that passes it is made, and its message names it.

| Case | Before | Now |
| --- | --- | --- |
| 500 columns that each read a checked chain of 320 operations, SQLite | abort above 4 GiB | `PIE-B1000` with 196 MiB |
| 100 columns of 12 nested `lpad`, PostgreSQL | abort above 4 GiB | `PIE-B1000` with 177 MiB |
| a `def` with 200 long numbers called 1,500 times, `emit-sql` | 2.8 GB | the same SQL with 441 MiB |
| a `def` with 200 long texts called 1,500 times in a project, `emit-sql` | 4.4 GB and no answer in 4 minutes | `PIE-B1007` `generated_structure_limit_exceeded` in 11 seconds with 254 MiB |
| a `def` with a text of 900 KB called 3,000 times in a PostgreSQL or MySQL project, `emit-sql` | 5 to 8 GB | `PIE-B1007` with 240 to 277 MiB |
| the same in a DuckDB project | abort above 4 GiB | `PIE-B1007` with 244 MiB |
| a table of a DuckDB project with 1,500 such calls, of which the query reads one | 1.5 GB | the same SQL with 232 MiB |
| a `def` of 511 nodes called 6,000 times (131 KB), `check` and `emit-sql` | abort above 4 GiB | `PIE-S2399` with 962 MiB |
| a comparison chain in a conditional in another one, 18 levels (443 bytes) | 7 GB | `PIE-P1000` with 380 MiB |
| 40 files of a project that each nest 13 such levels (20 KB), `check` and `emit-sql` | 1.8 GB, and abort above 4 GiB | `PIE-P1000` with 267 to 289 MiB |
| a `check` block whose condition reads an output of 900 values 20,000 times (63 KB) | abort above 7 GB | `PIE-S2399` with 97 MiB |
| SQLite, ranges, guards or key tests past what its parser holds open | SQL that SQLite refuses with `Recursion limit` | `PIE-B1000`, which names the 2,500 places |
| SQLite, a long `where` with JOIN conditions or key tests in a `having` | SQL that SQLite refuses with `Expression tree is too large` | `PIE-B1000`, in a project `PIE-B1007` `generated_structure_limit_exceeded` |
| `export-queries` past the 16 MiB document limit, with a null-safe JOIN, `Float` arithmetic or a `Float` group key on MySQL | a defect in Pietto | `PIE-B1007` `artifact_byte_limit_exceeded` |
| `export-queries` of a query whose module holds many short comments | refused, as the formatted text passes 1 MiB | exported |
| `lag(1)` and the other value windows over a literal, PostgreSQL and MySQL projects | `PIE-B1001` `window_value_outside_pre_window_input` | `PIE-B1003` `window_value_not_admitted` |
| `mysql_rows` with `max_rows=1` and a result of one row | `PIE-R3004` | the row |
| `mysql_rows` closed after the one batch that held every row | `FAILED` without a primary error | `STOPPED_EARLY` |

`window_value_not_admitted` is a new detail word: give the window a field, or
select the literal under a name in an earlier table or query and read that
column.

A SQLite project statement whose `where` nests 981 to 1,000 levels together
with the JOIN conditions and key tests that SQLite adds to it ran before and
is refused now, as the count keeps 20 levels free for the nodes that SQLite
adds. A project statement whose plan holds more than 131,072 expressions is
refused before its contract is read, four times the 32,768 nodes that a
target allows.

Two limits are new. The expansions of one file or project add at most
1,000,000 expression nodes to it: those of `def`, `max(a, b)` and `min(a, b)`
calls and of the outputs that the conditions of `check` blocks read. Between
one and two million, some files compiled before with 1.2 to 3.9 GB of memory
and are refused now (`PIE-S2399`). A chain such as
`0 < (1 if 0 < n < 9 else 2) < 9` writes its inner operand twice; the chains inside
the copy of another chain write at most 200,000 expressions again in one file or
project; 14 levels in one value, or 13 levels in
each of three values, stay inside. Past it the file, and each later one of the
project that nests chains, is refused (`PIE-P1000`). A chain that holds no other
chain does not count. A `let` that holds a repeated call once, or an earlier
table for an inner chain or for the outputs that a condition reads,
keeps a program inside. Every other statement inside the limits keeps its SQL.
