### Count every row of a DuckDB RANGE frame that ends before the current row

DuckDB 2.0.1 computes the end of a `range between unbounded preceding and n
preceding` frame from memory that it never wrote. In a DuckDB project such a
window, as in `sum(sold) window(order by month range between unbounded
preceding and 1 preceding)`, could leave rows of its frame out, and its value
depended on the memory allocator: under jemalloc our test query was wrong in
each of 10 runs, under glibc we saw no wrong answer.

DuckDB SQL now writes this window in the opposite order, from `n FOLLOWING`
to `UNBOUNDED FOLLOWING`, with `first_value` and `last_value` exchanged.
`nth_value` keeps its order and starts at `18446744073709551615 PRECEDING`,
which is slower over a large partition.

Other frames, functions and targets keep their SQL, and rows that tie on the
key keep no promised order. Emit the SQL of such a window again.
