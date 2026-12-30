### Integer expressions and ranking in offline warehouse SQL

Single files and projects targeting Snowflake, BigQuery, Trino and
Redshift now compile conditional integer totals, an integer column
with a constant `coalesce` fallback, integer addition, subtraction and
multiplication with proved ranges, and ordered `row_number`, `rank`
and `dense_rank` projections. The compiler still refuses ambiguous
row numbering. Redshift `rank` requires a proved input size within
signed 32-bit range. See the [examples and limits](../spec/warehouse-sql-v1.md).
Run `python -I scripts/verify_warehouse_sql.py` with the checkout's wheel
to compare the file and project outputs on local synthetic data. These
targets remain offline and compile-only.
