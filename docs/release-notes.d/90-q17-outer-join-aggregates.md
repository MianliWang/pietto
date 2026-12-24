### Aggregate over FULL and RIGHT JOINs in single files

A single file now proves that an aggregate over an outer JOIN reads each row
once by the same rule as a project. These aggregates were PIE-S2381 there and
now check and emit SQL. Inside a composition such as `coalesce(sum(x), 0)` they
were emitted before without this proof, and have it now:

- of the many side of a FULL JOIN:

  ```pietto
  query revenue_by_region:
      from orders
      full join customers on orders.customer_id == customers.id
      group by customers.region
      select:
          region = customers.region
          revenue = coalesce(sum(orders.amount), 0)
  ```

- of an expression over the many side of a LEFT or RIGHT JOIN, such as
  `sum(orders.amount * 2)` or `sum(-orders.amount)`;
- of the own side of a RIGHT JOIN, such as `sum(orders.amount)` after
  `from customers right join orders on orders.customer_id == customers.id`;
- where WHERE or a later JOIN drops the rows that the outer JOIN keeps
  without a match.

Projects accept two more forms, and single files with them:

- a JOIN whose `on` ties its input to two earlier ones, each through a key,
  as `sum(items.qty)` after `from items`, `cross join customers` and
  `inner join orders on items.order_id == orders.id and orders.customer_id == customers.id`;
  only single files accepted it before;
- the own side of a FULL JOIN, where the `on` of a later INNER or RIGHT JOIN
  equates a key of it with a key of its own input, as `sum(orders.amount)`
  after `from customers`,
  `full join orders on orders.customer_id == customers.id` and
  `inner join items on items.id == orders.id`.

An aggregate of the side that a JOIN repeats, or over an `on` that matches no
unique key, stays refused in both modes. The modes still differ where the
proof comes from something only one of them reads:

- only a single file takes as proof that an asof JOIN matches at most one row,
  or a relationship call in WHERE. It also accepts some aggregates of a query
  that gives one row after an outer JOIN, such as a LEFT JOIN whose input
  WHERE keeps None, as `where orders.id is None` does;
- only a project knows what a query it reads gives: a unique key that the
  query passes on from its own input, or one row.

A refusal names the JOINs and the remedies that this proof still misses, so
the text of PIE-S2381 can differ from before, and so can that of PIE-S2333
after a JOIN whose `on` relates two earlier inputs, after such a FULL JOIN, or
after a LEFT JOIN whose input WHERE keeps None. A single file does not name that
LEFT JOIN where it joins a source; a project can name it where its `on` reads no
earlier input, or where an aggregate or a GROUP BY key reads its None or a later
input whose `on` matches its unique key, directly or through other inputs. A refused
single-file aggregate over the own side of a FULL JOIN, for example, now names
the remedy that a project names,
`read no row that JOIN customers keeps without a match`. The SQL of programs
that Pietto accepted before does not change.
