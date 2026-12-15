### DuckDB projects can combine analytical queries

Use ranking, navigation and aggregate windows, derived tables, local
relations and set operations over Arrow inputs. Ordered frames retain
their bounds. UNION, INTERSECT and EXCEPT retain the requested ALL or
DISTINCT semantics. A nonempty typed VALUES relation can accompany an
Arrow source. Scalar subqueries return NULL for no rows and fail on a
second row. The [route specification](spec/duckdb-arrow-route-v1.md#admission)
lists the supported combinations, aggregates, types and remaining limits.

DuckDB also supports case-sensitive `like` and `not like`, UTC statement
time, calendar month shifts and rounding with ties away from zero. The
hints on refused relation and JOIN shapes now name the relevant limits.
