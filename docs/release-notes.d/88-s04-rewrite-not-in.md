### Rule set `v1`: `not in` as guarded NOT EXISTS reads (alpha)

With `--rewrite-rules v1` (or `rewrite_rules="v1"`), a PostgreSQL 18.6
project emission writes each `x not in r` that rule R1 proves as three
NOT EXISTS reads of the same relation, `(NOT EXISTS (SELECT 1 FROM <block>
AS e<n> WHERE e<n>.<column> = x) AND NOT EXISTS (SELECT 1 FROM <block> AS
e<n> WHERE e<n>.<column> IS NULL) AND (x IS NOT NULL OR NOT EXISTS (SELECT 1
FROM <block> AS e<n>)))`, in place of `(x NOT IN (SELECT ...))`. WHERE keeps
the same rows ([rewrite rules](../language.md#rewrite-rules), R1's law). Both
rules first check evaluation safety across the entire statement.
A remainder in an upstream projection, a row let or another WHERE test
can otherwise introduce a division by zero. When the check cannot prove
safety, the statement keeps its original SQL. R1 then proves a test that
is the WHERE's condition or one of its `and` conjuncts,
whose `x` is a field read or a literal written inline (no placeholder), and
whose `r` is a source or a chain of single-input projections with only row
lets and filters. All their expressions must be field reads or inline literals
because the NULL guard can run before the outer scan. Every other test
keeps the default compile's form. A rewritten
statement's JSON document differs from the default's only in its `sql` and
`ranges`, whose new roles are `not_in_match_open`, `not_in_match_equal`,
`not_in_null_open`, `not_in_null_close`, `not_in_empty_open`, `not_in_close`,
`not_in_from`, `not_in_where` and `not_in_sentinel`; a statement that the
default compile does not verify, or whose rewritten SQL would pass a
contract limit, keeps its default document. `off`, the default, changes no
byte.
