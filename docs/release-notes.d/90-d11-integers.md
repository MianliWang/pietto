### More integer calculations and window results

MySQL and DuckDB can emit more project arithmetic on signed 64-bit values.
Some previously blocked expressions now fail at execution if an actual
operand causes overflow. Aggregate inputs must preserve intermediate checks.
Very deep MySQL integer expressions that previously stopped at the range
check (`PIE-B1002`) can now reach the existing recursion limit (`PIE-S2006`).
DuckDB also accepts integer medians and the 0.5 quantile.
PostgreSQL and MySQL support more numeric inputs to window aggregates.

MySQL projects now support single-column DISTINCT and `count_distinct`
on a finite DOUBLE. Both treat `-0.0` and `0.0` as one value. A composite
DISTINCT key containing a Float remains unsupported.

MySQL recoverable execution keeps its existing eligibility rules.
Repeated column references such as `n + n` remain valid. When loading
a MySQL bundle, Pietto rejects a single read record reused in place of
two independent operands.
