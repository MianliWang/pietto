### MySQL keeps exact numbers apart in a range with a missing bound

In a project, `where not (9007199254740993 <= n <= None)` now keeps a row
where `n` is the `Int` 9007199254740992. MySQL used to round the two numbers
to the same value and lose the row. The comparison with the lower bound
is false, so the range is false even though its upper bound is missing.

The same fix applies to a missing lower bound and to `Decimal` comparisons.
For two integers, a narrow column such as `TINYINT` on either side keeps
the shorter SQL with a bare `NULL`.
