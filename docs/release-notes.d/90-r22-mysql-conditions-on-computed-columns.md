### A condition on a sum still makes an inner JOIN of a MySQL LEFT JOIN

A MySQL project writes a computed column of the side of an outer JOIN that can
have no row as ``IF(`m1`.`c0` IS NULL, NULL, `m1`.`c1`)`` where the column could
otherwise keep a value there
([Keep computed columns None](../language.md#mysql-project-values-behind-an-outer-join)).
Behind a LEFT or RIGHT JOIN, a column that is None wherever the fields that it reads
are has the SQL of `0.2.7`, since MySQL computes None for it there:

```pietto
query margins:
    from items
    select order_id, margin = price - cost

query all_orders:
    from orders
    left join margins on margins.order_id == orders.id
    select orders.id, margin = margins.margin

query good:
    from all_orders
    where margin > 5
    select id, margin
```

MySQL then sees that `margin > 5` drops the orders without an item, plans an
inner JOIN and can start from the smaller table. A condition on a column with the
`IF`, such as `coalesce(price, 0)`, keeps the outer JOIN and can take much
longer; the language page lists both kinds.
