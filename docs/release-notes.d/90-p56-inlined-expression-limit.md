### Refuse SQL that grows past what the server can plan

PostgreSQL and MySQL write the computed columns of a `let`, table or query
into each read of them, so a value that each step of a chain reads twice
doubles at each step. PostgreSQL also copies the value that `a <= v <= b`
tests, and that of `v in (a, b)` where `a` or `b` reads a column, MySQL the
first argument of `nullif`. 20 lets of `1 if 0 <= v <= 10 else 2` ended a
PostgreSQL 18.6 server with 1 GB of memory.

`emit-sql` now counts these copies, a filter once for each operand of a set
operation that it goes into, and a filter on the nullable side `t` of an
outer join below the join. The count leaves only some forms above the join;
on PostgreSQL `t.v is None` under nothing but `and` and `or`,
`coalesce(t.v, x)` with a later argument other than `None`, `a if c else b`
where each condition is one test or comparison of columns of `t` and
unsigned number or text literals, and `or` with `t.v is None`. Past 100,000
expression nodes in one expression or SELECT it refuses the relation:
PIE-B1000 in a single file, PIE-B1007
`merged_expression_limit_exceeded` in a project.

A statement below the limit can still take PostgreSQL minutes and gigabytes to compile
with JIT, which is on by default. The PostgreSQL routes turn it off for such a statement; the
[language page](../language.md#statements-too-large-for-the-server) says when to do so
yourself.

Other SQL and the `let` limit of `check` (PIE-S2328) are unchanged.
