### A limit given by a parameter checks for ties

In a project, `order by placed` followed by `limit n` could keep different
orders on two runs with the same value of `n`. If the orders that tie can
change the result, Pietto now reports PIE-S2389 at `order by`, or at `limit`
if there is no order. End the order with a unique key, as in
`order by placed, id`. [Rows that tie in an order](../language.md#rows-that-tie-in-an-order)
explains when the ties are harmless.

PostgreSQL and MySQL projects also check ties when `bind-safe` gives two
copies of a literal separate slots. With `select x = amount * 3, y = amount * 3`
and a limit, use `order by x, y`. Ordering by `x` alone could pick different
values of `y` after binding. With `select distinct`, rank the distinct rows in
an outer query to keep ties at the cutoff.
