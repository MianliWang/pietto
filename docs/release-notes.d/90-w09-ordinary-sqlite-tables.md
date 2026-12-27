### Read ordinary SQLite tables

`sqlite_file` reads a table that is not `STRICT`. Before, it refused every such table with
PIE-R2007 `source_object_mismatch`:

```sql
CREATE TABLE orders (
    id INTEGER PRIMARY KEY, n INT, code VARCHAR(10), at DATETIME, ok BOOLEAN, weight DOUBLE
);
```

- The declared type says which fields a column can have, by SQLite's rule of type
  affinity: `BIGINT` an `Int`, `VARCHAR(10)` a `Text`, `DOUBLE` a `Float`, `DATETIME` a
  `Timestamp`, `DATE` a `Date` and `BOOLEAN` a `Bool`. The
  [table](../spec/sqlite-project-v1.md#emission-contract-values) has them all.
  `pietto contract draft` and `contract check` go by the same table.
- Such a table can keep any value in any column. Before the statement runs, the route checks
  every value of the fields that it reads. If two rows of an `INT` column hold a text, the
  attempt ends with PIE-R2007 `source_value_out_of_range` and names the column,
  `count=2`, `found_type="text"` and `expected_type="integer"`.
- A `PRIMARY KEY` that is not `INTEGER PRIMARY KEY` can hold NULL there; for a field without
  `| None` that is `source_null_found` with the number of rows.
- A column declared `DECIMAL(10,2)` or `NUMERIC` is no `Decimal` field: SQLite keeps `10.10`
  in it as the REAL 10.1. Keep amounts in a `TEXT`, `INTEGER` or `REAL` column.
- A `Timestamp` is still the text `2024-01-01 10:00:00.000000`, with all six decimals. SQLite's
  own `CURRENT_TIMESTAMP` writes none, and such a value is refused.

The SQL of a project changes where a LEFT, RIGHT, FULL or CROSS JOIN or an `any(...)` compares a
`Date`, a `Timestamp` or an `Instant` of two inputs. Without the change SQLite finds no row by an
index there if one of the columns is a `DATE` or a `DATETIME`, and reads the whole second input
for each row of the first:

| Clause | Before | Now |
|---|---|---|
| `left join stops on stops.day == trips.day` | `` ON `s1`.`day` COLLATE BINARY = `s0`.`day` `` | `` ON `s1`.`day` COLLATE BINARY = (+`s0`.`day`) `` |
| `where any(s.day == trips.day for s in stops)` | `` WHERE `s1`.`day` COLLATE BINARY = `s0`.`day` `` | `` WHERE (`s1`.`day` COLLATE BINARY = `s0`.`day`) AND (`s1`.`day` COLLATE BINARY = (+`s0`.`day`)) `` |

The rows are the same, and a table with `TEXT` columns still finds them by its indexes. An INNER
JOIN of two columns of tables keeps its SQL.

In an outer join, `same_value(trips.day, stops.day) and trips.day == stops.day`
can make SQLite visit every pair of missing dates even though `==` excludes
them all. When the two tests compare the same date or time columns, the SQL
keeps both tests and leaves the index lookup to `==`. This also works with
the tests in the opposite order.

Virtual tables, generated columns and indexes over an expression or with a `WHERE` stay
refused.

A [data check](../execution.md#data-checks) of a SQLite project counts the values of another
type: each field of a source has the rule `SOURCE.FIELD.domain`.
