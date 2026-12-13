### Either field can come first in an asof JOIN

In a single file or a project, you can write
`asof left join price on price.product_id == orders.product_id and price.valid_from <= orders.ordered_at`.
The key and time tests can each be swapped independently. An `asof inner join`
allows the same forms. The time test still comes last and includes an exact
match. A repeated key in either order still gives PIE-S2336.
