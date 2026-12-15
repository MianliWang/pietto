### Decimal parameter declarations use the source type limits

`Decimal(p, s)` parameters accept up to 65 total digits with scale
from zero through the precision. Invalid declarations retain `PIE-S2353`
with the revised bound. SQL generation checks the selected target even
when a parameter goes unread. PostgreSQL project fields, parameters and
results may use all 65 fractional digits. DuckDB supports up to 38 total
digits. Result verification also rejects wider DuckDB decimal128 metadata,
even at scale zero. MySQL still limits scale to 30 and reports an unsupported
parameter at emission with `PIE-B1003`. An execution binding must fit
exactly. See [numeric types](numeric-types.md#choosing-a-precision-and-scale).

Conformance row RG-R-32 records the `PIE-S2353` message change for
invalid declarations in project checks and explanations.
