### SQLite sorts the groups of a sorted query as the last query says

On SQLite, a query that groups the rows of a sorted table or query by the keys of that
sort, and orders its groups by them the other way or with `None` in the other place, as
`group by id` with `order by id desc` over `order by id limit 5`, returns them in its own
order: the SQL writes ``ORDER BY +`s0`.`c0` DESC NULLS LAST``, since SQLite 3.53.1 would
else keep the order below and, with a `limit`, return other groups.

So it is over a `union distinct`, an `intersect` or an `except`, without an `order by` of
its own: SQLite sorts the rows that such an operation compares, ascending by each column.
