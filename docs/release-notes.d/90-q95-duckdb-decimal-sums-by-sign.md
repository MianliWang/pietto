### DuckDB projects sum wide `Decimal` values by sign, near the speed of `sum`

Where the digits, the bounds and the input limit do not show that a running
total fits DuckDB's 128 bits, a project's `sum` and `avg` of a `Decimal` add the
values above zero and those below zero apart. In measurements the two totals
took about 1.3 times as long as DuckDB's own `sum`. Only a window with a moving
frame or an `exclude` adds two halves of each value instead, in 2.1 to 2.7 times
([Decimal sums](../spec/duckdb-arrow-route-v1.md#decimal-sums)).

A group or a frame whose positive or whose negative values alone have a sum of
more than 38 digits now fails with PIE-R3003 `decimal_overflow`, also where the
total of both signs would fit. It fails in every order of the rows, where
DuckDB's own `sum` fails only in some.

`+`, `-` and `*` of `Decimal` values are written without casts where DuckDB gives
the result its type by itself. Values and types stay as they were, and a value
past its digits still fails the statement.

Every `Decimal` overflow of DuckDB now has the detail `decimal_overflow`. One
that DuckDB found while it added up equal values had none before.
