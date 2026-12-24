### Pin the optimizer switches that a MySQL query's rows depend on

MySQL 8.4.12 gives wrong rows, with no error, for some of Pietto's SQL when the
session or the server has turned one of two optimizer switches off. With
`derived_merge=off` a statement that reads a relation twice lost rows (56,431
instead of 76,286 on one large set); with `firstmatch=off` a `NOT EXISTS`
condition kept wrong ones.

Every MySQL query now sets both, MySQL's defaults, for itself alone:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ ...
```

That covers `emit-sql` in projects and single files, `compile_sql`,
`compile_all_sql`, `compile_query`, bundles, and the statements, guards and key
checks of `mysql_rows`; a key check keeps its `MAX_EXECUTION_TIME` in the same
hint. **The text of every MySQL query changes**, its rows at a default session
do not. Where another entry of this release says that a MySQL statement keeps
its SQL or its bytes, it means apart from this hint. A bundle or saved
job of a MySQL query from an earlier build does not load under this one, as for
any new build; compile the query again. The hint needs no privilege and changes
no plan at a default session: 1,063 measured statements took 1.00 to 1.03 times
as long in the median and 1.84 times at most. In some statements the hint also turns
off a switch that does change the plan: `hash_set_operations` in one with an
INTERSECT or EXCEPT ([what it costs](../language.md#mysql-set-memory)), and
`index_merge_intersection` in one that MySQL may plan again for each row
([which these are](../language.md#mysql-index-intersections)).

MySQL discards the hint, without a warning, from the body of a view that it
stores. Where a session turns one of the two switches off, write the same hint
in the statement that reads a view made from Pietto's SQL.

The offline [review tools](../../tools/pietto-review/README.md) accept the hint
that Pietto writes into a MySQL query, byte for byte, and still refuse any other.

In project JSON the hint is one more `syntax` range, of role `statement_hint`,
right after the statement's own `SELECT`. Details:
[MySQL's optimizer switches](../language.md#mysqls-optimizer-switches).
