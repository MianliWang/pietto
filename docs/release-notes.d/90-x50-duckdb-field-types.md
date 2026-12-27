### DuckDB type spellings across catalog inputs

`pietto contract draft`, `pietto import convert` and `pietto import dbt`
now recognize equivalent DuckDB declarations such as `UUID` and `"uuid"`,
or `INTEGER` and `"int4"`. Neither type has an Arrow storage in Pietto.
With `contract draft --queries`, these spellings now give the same
relationship proposal when a local column shares an outer table's name.

The draft also distinguishes a scalar `DECIMAL(9,2)` from a list such as
`NUMERIC(9,2)[]` or a fixed array such as `DECIMAL(9,2)[2]`. It leaves
both collections out of the shape even when a snapshot lists their
elements' precision and scale.
