### False errors behind JOINs on MySQL

SQL of a single file for MySQL failed for rows that a filter removes, or for no row at all:

- `v is None` after a `full join` with a relation that computes `v`, as in `v = (2 if i / j > 1 else i)`,
  ended with error 1690 although no `j` was 0. So it did after a `left join` with a relation of
  groups that computes `v` from its keys. The SQL now tests such a column with `v <=> NULL`,
  including in the keys of a window over the groups.
- `where 100 / b > 5` over a relation with `group by r.b` or `window(partition by r.b)` and
  `inner join r on r.b == bare.b` ended with error 1690 for a 0 in `bare.b`, although the filter of
  `r` had kept every 0 out of `r.b`. MySQL could move even a plain `where r.b != 0` to
  `bare.b`. The division now stands in a CASE that tests the filter again. Where MySQL
  stores `r`, as for a `limit`, the CASE can also ask for its row before using `r.b`,
  even without a filter. This keeps a 0 of `bare.b` from standing in for a missing `r.b`
  after a LEFT JOIN.

A project keeps the second error in some of these forms:
[Some filters are not enough](../language.md#filtered-values) names them and the way out.
