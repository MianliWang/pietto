### SQLite lookups by group

A single-file SQLite query that joins on a partition key and keeps the
first row of each partition can use one `MIN` or `MAX` per group. For
example, SQLite can read the quantity of the sale with the highest ID
per customer without numbering all sales. The
[lookup rules](../language.md#sqlite-tables-queries-and-relation-lets)
require a unique, non-null integer sort key. Both inputs must start
from the same declared table. The window stays when other ranks are
needed or a check might fail. The SQL still reads the sort key even
when the query returns only the customer and quantity.

For a left join that always returns each left row once, SQLite can
skip building groups that only the join condition reads. The emitted
SQL keeps the column references for access checks.
