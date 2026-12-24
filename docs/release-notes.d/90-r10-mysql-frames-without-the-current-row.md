### Give an empty frame on MySQL over a relation of one constant row

On MySQL 8.4 a window whose frame leaves out the current row gave that row's own
value where the relation was one row that MySQL reads as a constant:

```pietto
query before:
    from readings
    where id == 3
    select:
        id
        earlier = sum(level) window(order by id rows between 1 preceding and 1 preceding)
```

With `id` the primary key, `earlier` was the row's own `level`; it must be None,
as on PostgreSQL. The same happened for `avg`, `min`, `max`, `first_value`,
`last_value` and `nth_value`, and a count was 1 instead of 0, for each `rows` or
`range` frame that ends before the current row or starts after it. One row by a
key that equals a constant, by an earlier `limit 1`, by an aggregate without
`group by` or by a JOIN on keys was enough.

MySQL SQL, single-file and project, now asks first whether a row lies on that
side: `CASE WHEN ROW_NUMBER() OVER w > 1 THEN SUM(level) OVER w END`, and
`LEAD(1) OVER w = 1` for a frame after the current row, with one window `w` for
both calls. A count has `ELSE 0`. Where a header parameter gives the offset, 0
holds the current row, and the SQL binds the parameter twice. Over a million
rows the test adds about a twentieth to a frame before the current row; one after
it takes 1.3 to 1.4 times as long over many partitions and 1.6 to 2.3 times over
one. Frames that hold the current row, other functions and the other databases
keep their SQL.

In project emission JSON such a window has the new `syntax` roles
`frame_row_open`, `frame_row_or`, `frame_row_call`, `frame_row_then` and
`frame_row_close`.
