### MySQL groups, deduplicates and partitions by a `Float` with one zero

MySQL 8.4.12 can keep `-0.0` and `0.0` apart in an internal temporary table:
beside a `VARCHAR(1000)` or wider key, and in a session that sets
`internal_tmp_mem_storage_engine` to `MEMORY`. A GROUP BY or DISTINCT over a
`Float` could then give two rows for one value.

MySQL SQL of both modes now writes such a key `x` as `x + 0e0`, which turns
`-0.0` into `0.0` and keeps every other value, and shows it as `ANY_VALUE(x)`,
the value of some row of the group. The key of a window partition is written
the same way, so that it does not depend on MySQL's temporary tables. A DISTINCT
with a `Float` column is the GROUP BY of its columns. ORDER BY keys get no
`+ 0e0`; a statement that groups by `x` orders by `ANY_VALUE(x)`. No other
target changes. Details: [MySQL's `Float` keys](../language.md#mysql-float-keys).

MySQL projects therefore emit every GROUP BY, `select distinct` and window
`partition by` and `order by` over a `Float` that PostgreSQL projects emit, a
`percent_rank` or `cume_dist` result and a `sum` or `avg` of a `Float`
included, but for a key that comes from a
`stddev`, `variance`, `pvariance` or `pstdev` result:

```pietto
query prices_by_region:
    from orders
    group by region, price
    select region, price, n = count()
```

The databases sum the squares of a deviation in their own ways, so such a key
could join two rows on one of them only. It is refused at the key, also where
the `Float` only tests the result, as `1.0 if v > 0.5 else 0.0` does, or is a
window result whose `partition by` or `order by` reads it. A `union distinct`,
`intersect` or `except` with such a column stays refused too. A
`select distinct` of that one column emits as before.

A `let` value of [`Float` arithmetic](../language.md#mysql-float-arithmetic-cell)
as a key (`let k = price * 2.0`, `group by k`) now stands beside any other keys,
where one or two needed one of three fixed key lists.

A single-file `select distinct` takes a `Float` column on MySQL too.

**The text of a MySQL query with such a key changes, and its rows can:** the
rows of `-0.0` and `0.0` that MySQL kept apart are one row now. MySQL can no
longer read the groups from an index on the column. In a measurement of
200,000 rows, a GROUP BY of an indexed `Float` took 54 ms in place of 24 ms,
and one without an index 64 ms in place of 63 ms.

In a single file, where two different `Float` keys of window partitions are the
same constant or computed alike behind outer JOINs, MySQL would take one key
for the other. A relation of such a key now ends with
`LIMIT 18446744073709551615`, as for two such GROUP BY keys, and so it can no
longer be read three times in one query
(PIE-B1000; [Relations of a file on MySQL](../language.md#relations-of-a-file-on-mysql)).
One key that several windows share needs no such line.

**This also repairs wrong rows in a single file on MySQL, for keys of every
type.** A later `where` may test a window key that is computed from a column
which an outer JOIN leaves without a row, such as `coalesce(score, 0)`. MySQL
could return other rows for it if the source wrote the key twice, for example
as two `let` values of one expression. The SQL now ends the relation below with
`LIMIT 18446744073709551615`, as it already did for a key written once.

The line now also ends these relations of a single file, for which MySQL could
return other rows:

- one with such a computed window or GROUP BY key, where the test of the key
  stands within an `any` or a `not any`, as in
  `where any(r.n == 1 for r in ranked)`;
- one behind an outer JOIN with a column that is a computed constant, such as
  `low = -1` or `low = 3 + 4`, where the relation of the JOIN computes a column
  from it, such as `coalesce(m.low, 0)`, and a condition of its reader tests that
  column;
- one behind an outer JOIN with a column that has a value for the row which the
  JOIN leaves out, such as a constant, where an `any` over the relation of the
  JOIN reads that column in a way that MySQL misreads.

Such a relation, too, can no longer be read three times in one query
(PIE-B1000). MySQL computes it as a whole, also in some queries of these shapes
that it answered right before.

### A project refuses an ambiguous name in a window over joined groups

In a project query with a JOIN and GROUP BY, a window may read a name that
is both an output and a field of the inputs, such as
`rank() window(order by cat)` with `cat = max(a.price)`, or with `cat = a.cat`
where both inputs have a `cat`. `check --project` accepted it and took the
output without a word; `emit-sql` then wrote SQL that reads the output, or
failed with PIE-B1008 `internal_lineage_mismatch`. The check now refuses the
name at the read, as it does in a single file and in a project query without a
JOIN: PIE-S2335 where several inputs have the field
(`Ambiguous field: cat; write a.cat or b.cat`), PIE-S2102 where one input has
it and the output has another value. A window still reads by its name an output
that is the one input's own field. In the other cases give the output a name
that no input field has, and read that in the window. The other errors of such a
window, such as an unknown field, are reported beside PIE-S2335, as in a single
file.

### An aggregate window over groups reads a key by its qualified name

`max(o.amount) window(order by n)` in a query from `o` that groups by `amount`
and selects `amount` and `n = count()` reads the key. A single file took it.
In a project `check` ended with a traceback; it now answers as for
`max(amount)`.

The qualified name of an output that is no key, such as `max(o.n)`, is now
PIE-S2102 (`Unknown field: o.n`) in both modes. In a single file `check`
accepted it and `emit-sql` ended with a traceback; in a project `check` ended
with one.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, GROUP BY or `partition by` a `Float` | `GROUP BY x`, `PARTITION BY x` | `GROUP BY x + 0e0`, `PARTITION BY x + 0e0`, the key shown as `ANY_VALUE(x)` |
| The same, `count_distinct(a, b)` with a `Float` | `COUNT(DISTINCT a, b)` | `COUNT(DISTINCT a + 0e0, b)` |
| The same, `select distinct` with a `Float` | PIE-S2334 | SQL with a GROUP BY |
| `emit-sql --project`, MySQL, a `Float` GROUP BY key outside a few one-source forms | BLOCKED PIE-B1003 `group_key_type_not_admitted` | VERIFIED |
| The same, `select distinct` of a `Float` beside other columns | BLOCKED PIE-B1003 `distinct_field_not_admitted` | VERIFIED |
| The same, a `Float` window key | BLOCKED PIE-B1002 `window_partition_key_not_admitted`, `window_order_key_not_admitted` | VERIFIED |
| The same, a GROUP BY, multi-column `select distinct` or window key that comes from a `stddev`, `variance`, `pvariance` or `pstdev` result | BLOCKED with the details of the three rows above | BLOCKED PIE-B1003 `variance_key_not_admitted` |
| `check --project`, a window over joined groups that reads a name of an output and of an input field with another value | accepted | PIE-S2102 or PIE-S2335 |
| `check --project`, an aggregate window over groups without a JOIN that reads a key as `o.amount` | traceback | accepted |
| `check` in both modes, such a window that reads `n = count()` as `o.n` | accepted in a single file, a traceback in a project | PIE-S2102 |
| Project JSON, the `ranges` of a MySQL `Float` key | none of these roles | the `syntax` roles `float_key_open`, `float_key_close`, `float_key_zero`, `distinct_group_by`, `distinct_separator` and `distinct_qualifier`, and the `identifier` roles `distinct_scope` and `distinct_column` |

`save_recoverable` and `recover` refuse the new forms, as every form that
opened after `0.1.11`. On MySQL a project still refuses a `Float` in
`count_distinct(a, b)` and a relation `order by` of a `percent_rank` or
`cume_dist` result.
