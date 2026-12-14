### Rewrite rule R3: a DISTINCT over distinct input (alpha)

Rule set `v1` of `--rewrite-rules` (and `rewrite_rules="v1"` of `compile_sql`
and `compile_all_sql`) gains its rule R3
([rewrite rules](../language.md#rewrite-rules)). On PostgreSQL 18.6
project emission, after the statement passes the evaluation safety check,
a `select distinct` whose input already carries a key over
the fields it compares, unique in every database state with NULLs equal, is
written as a plain `SELECT`: the keys of a GROUP BY, the row of a
`select distinct` below, the empty key of a `limit 0` or `limit 1` input, and
their images through the operators that keep them. A key that rests on an
authored `unique(...)`, one whose origin the compiler cannot trace, one that
the selection drops and the DISTINCT's own key never serve; such a DISTINCT
keeps its form, as does one over a GLOBAL aggregate, whose row carries no key
yet, and one over a GROUP BY whose input's declared key survives the grouping.
A fallible projection such as `1 % v` also keeps the original statement.
Removing DISTINCT could otherwise let LIMIT skip the division by zero.
The rewritten statement's JSON document differs from the default compile's
only in its `sql` and that SQL's `ranges`; a statement that the default
compile blocks keeps the default's document. With `off`, the default, nothing
changes.
