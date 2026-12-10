### DuckDB without the duckdb package

`pietto[execute-duckdb]` now installs `pyarrow==26.0.1` alone: the
`duckdb_arrow` route runs the DuckDB `2.0.1` engine built into the wheel,
so the extra no longer installs `duckdb` and the route neither checks nor
imports a `duckdb` or `_duckdb` module. An environment without the package
runs the route, and an installed one of another release, `2.0.0` from
`0.2.2` included, or a shadowing copy changes nothing: `0.2.3` refused them
with `PIE-R2001` `EXECUTION_DEPENDENCY_MISSING` or `PIE-R2002`
`EXECUTION_DRIVER_VERSION`. The engine must still report `v2.0.1` and its
source id (`PIE-R2002` `DUCKDB_DRIVER_PROFILE`). `THIRD_PARTY_NOTICES.md` no
longer lists the `duckdb` package; the engine's own notices stay under
"Native wheels".
