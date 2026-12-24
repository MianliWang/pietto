### Search and replace text alike on MySQL and SQLite

In a single file, MySQL compared `contains("ab", name)`, a literal text
first, under the connection's collation: one that ignores case found `"A"` in
it over a case-sensitive column. The SQL now follows the column, as every other
comparison does, and fails like them for a literal that its character set
cannot hold.

On SQLite `replace(name, "", alias)` kept the text where `alias` is None. It is
now None, as elsewhere. A project refuses an `alias` that holds another such
`replace` (PIE-B1003).

A window beside only composed aggregates or group tests, such as
`sum(amount) / count()` or `any(... for o in group)`, could fail a file's
`emit-sql` with PIE-I1000 and a project with PIE-S2333 or no diagnostic. It now
works as beside `count()`, and beside a quotient of a Decimal aggregate, which
has no SQL, only that query is refused (PIE-B1000). Such an `any` over a local
relation of a file, which gave PIE-S2345, works too. `check` now refuses such a
quotient beside a plain field without `group by` (PIE-S2312), as it does the
aggregate itself.

`check --project` no longer ends in an internal error for a JOIN over a relation
that computes with two aggregates, such as `max(n) - min(n)`.

Some calls write an operand more than once, so nested ones, such as `lpad` or
a MySQL `starts_with`, could fill the memory while a file's SQL was written.
One expression now stops at the 64 MiB that a whole file can have (PIE-B1000).

Every other statement keeps its SQL.
