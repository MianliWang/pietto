### Join and sum exact decimals on DuckDB

DuckDB now accepts direct Decimal fields as equality keys in inner and left
joins when both sides have the same precision and scale. NULL keys never
match. Duplicate keys keep every matching pair.

With one source read and no joins, `sum(amount)` on a `Decimal(p, s)` field
returns a nullable `Decimal(38, s)`. An empty input or an all-NULL group
gives NULL. DuckDB can report overflow during accumulation even if the
final sum would fit. The route reports PIE-R3003 in the query phase.

The PIE-B1003 suggestions for unsupported joins and aggregates describe
these limits. See the [DuckDB Arrow route](../spec/duckdb-arrow-route-v1.md#admission).
