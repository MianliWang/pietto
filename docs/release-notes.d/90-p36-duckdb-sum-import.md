### Import DuckDB sums with an explicit result width

DuckDB returns `HUGEINT` for `SUM` of a `BIGINT` column, so the offline
importer still refuses that bare form on an Arrow int64 column. It now
accepts two forms whose result Pietto reproduces exactly.

| Original | Contract storage | Pietto result |
| --- | --- | --- |
| `CAST(SUM(amount) AS BIGINT) AS total` | `arrow_int64` | nullable `Int`. A total beyond signed 64 bits fails the statement. |
| `SUM(amount) AS total` | `arrow_decimal128` | nullable `Decimal(38, s)` for one source without joins. |

Over a decimal column the importer also accepts the labeled guard
`CASE WHEN MAX(amount) IS NULL THEN NULL ELSE COALESCE(SUM(amount), 0) END`
as the same sum. A sum is not accepted as an `ORDER BY` position.
`TRY_CAST`, `::BIGINT`, other target types and `SUM(DISTINCT ...)` stay
refused. The [import guide](../../tools/pietto-review/IMPORT.md#duckdb-sums)
shows how to keep a total beyond signed 64 bits with a `Decimal(19, 0)`
field.
