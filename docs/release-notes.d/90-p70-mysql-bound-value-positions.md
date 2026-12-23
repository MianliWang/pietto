### Bind each value of a relation read more than once on MySQL where it belongs

In a MySQL project, `VERIFIED` SQL could return wrong rows, with any data and
no error, when a relation with several bound values (header parameters, or
literals under `bind-safe`) was read more than once, also through a relation
that reads it. MySQL parses each later read of such a CTE again. In a
condition that it pushes into a relation behind it (`distinct`, `group by`, a
set, a window), it finds each `?` of that copy by its byte offset from the
CTE's `(`, so it could bind an earlier value in its place.

The compiler now writes the fewest spaces before such a `?` that move it past
the offset of every earlier value, in `emit-sql`, `compile_query`, bundles,
`execute` and the statements of `save_recoverable` and `recover`. A moved `?`
has one more `syntax` range, of role `value_space`. Every other MySQL statement
keeps its bytes apart from the
[optimizer hint](../language.md#mysqls-optimizer-switches) that every MySQL
query now has, and PostgreSQL, DuckDB and SQLite statements never change.
