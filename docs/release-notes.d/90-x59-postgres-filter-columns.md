### Keep operand filters before division through a PostgreSQL union

In a single file, a condition after a `union all` can divide two columns
after an operand has filtered out zero divisors. An intermediate query
that passes on an unused column, or an empty `in ()` or `not in ()` test
of it, no longer defeats the [guard](../language.md#filtered-values-on-postgresql).
The guard leaves the unused value unevaluated. A reader that needs it
still gets the original calculation, including any error.
