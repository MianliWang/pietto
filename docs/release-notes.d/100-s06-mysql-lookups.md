### MySQL project queries with a short asof page or nested `any`

For an [inner asof JOIN](../language.md#backward-asof-join) of two sources,
Pietto can now count the first orders with a matching price before computing
the latest price for each. This covers unfiltered field projections ordered
by integer fields that include a key of the earlier table, with integer
equality keys and a limit of 1 to 1,000. The final limit still counts rows,
including tied latest prices. Grouping prices can cost more on small inputs.
The [project SQL document](../spec/project-cli-json-v2.md#emit-sql-result)
adds ranges for the early order and limit.

The [nested `any` lookup](../language.md#mysql-tests-stored-together) now
recognizes both orders of the two `and` terms and both directions of each
integer equality. It keeps the authored order, membership set and statement
settings. This can avoid scanning a source for every outer row. An indexed
lookup can still be faster on some distributions.
