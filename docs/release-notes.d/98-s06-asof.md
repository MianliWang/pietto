### Small pages of a backward inner asof JOIN

For a single-file PostgreSQL or MySQL query over two source tables, Pietto
can now select the first orders with a matching price before computing the
latest price per order. It uses the earliest time per key to count matches.
Orders with no price use no place on the page. The final JOIN and limit
retain the treatment of ties and NULLs. The optimization covers pages of
up to 1,000 rows ordered by integer fields of the earlier table, with
integer equality keys, field projections and at most a nonfailing filter
on that table. [Backward asof JOIN](../language.md#backward-asof-join) gives
the conditions and timings. No new syntax or refusal applies.
