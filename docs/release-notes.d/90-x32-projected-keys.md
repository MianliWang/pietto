### Ordering by nullable and conditional keys

Suppose a source declares `unique(org, seq)` and `org` cannot be `None`.
A table selects `org, picked = seq if cost > 0 else None, tag`.
A query that reads the table with `where picked is not None` can now use
`order by org, picked` with `limit 3` to select `tag`, even if the table
also selects a different unique key. Pietto previously reported PIE-S2389.

The test also rules out a missing `seq`, even if the table selects
`seq` too, or repeats the conditional under another name. Either name
of the conditional can be used in both the test and the order. The
same reasoning applies through nested conditions or a second table
that selects `picked` under another condition with `else None`.
Testing `seq` alone still lets rows with the same `org` and a missing
`picked` tie.

With eight conditional names for each field and no other key, Pietto can
now use all 64 pairs even when it has already proved one of them.
Keeping `seq` beside `picked` also leaves room for a different key in
a later projection.

Suppose `idx` and `tid` are each unique and a table selects `idx`,
`hot = idx if tag < 0 else None` and `token = tid if tag > 0 else None`.
After a cross join with a table keyed by `rid`, the order `token, rid`
can identify a row where both fields are present, whether or not the
join also selects `idx`. Pietto used to suggest filtering out rows
with a missing `idx`, which could change the result. The same fix applies
to `tid` itself. A test on one key field can be in the joined table
and a test on the other in the query that reads it.

Both inputs can use their second nullable key. For example, a cross
join of two copies of the source can select both copies of `idx` and
name the two `tid` fields `left_tid` and `right_tid`. Where both of
those fields are present, `order by left_tid, right_tid` identifies
each pair even when either copy of `idx` is missing.

Suppose the right input of a `left join` declares `unique(area, token)`
and requires `area`. After `where token is not None`, the right input
must be present, so its `area` is present too. The two fields can now
identify that input in an order without an extra filter, even after
renaming them. The same reasoning applies to the left input of a
`right join` and to each input separately in a `full join`. It does
not make an optional `area` or a conditional output mandatory.

If the join or a later table selects only `tag = area if cost > 0 else None`
in place of `area`, then `where tag is not None and token is not None`
allows `tag, token` to identify that input. Testing `token` alone still
allows a tie on a missing `tag`. When another table joins the pair to a
third input, the order can use a complete key from each of the three.
Pietto previously suggested filtering on unrelated nullable keys in
these cases, which could remove valid rows.

When there are too many alternatives to prove an order, PIE-S2389
no longer suggests filtering on a nullable backup key just because
the ordered fields determine its value. The backup key can be missing
on a row the query should keep.

Suppose `id` is required and unique. A table groups by
`grouping sets((id, amount), (amount))` and selects both fields.
In a query reading that table, `where id is not None` leaves only
the detail groups. The query can now use `order by id` with `limit 1`
to select `amount`. If `id` can be missing, select
`sub = grouping(id)` too and use `where not sub and id is not None`.
If there is also an `(id)` set, both tests still leave two sets.
Selecting `level = grouping_id(id, amount)` and filtering with
`where level == 0 and id is not None` keeps just the complete keys
in the detail set. The tests can also be in successive tables
that pass the keys and flags along under new names. Reversing a
flag changes which groups it selects, even if its name stays the same.

With just `(id, amount)` and `(amount)`, a second table can group
by `id, amount, sub`, where `sub = grouping(id)` in the first table.
A later `where not sub` still rules out the subtotals. If the second
table uses both grouping sets again, first exclude the old subtotals.
Select a new `sub = grouping(id)` and test it in the reader. With
a required, unique `id`, either example now allows `order by id`
with `limit 1` to select `amount`.

Direct copies of a detail key keep the same identity. After selecting
`spare = id, token = id`, a table can test `spare is not None` and
pass only `token` on for ordering. On detail rows of a left join,
a non-null value from the right also establishes that its required
key fields are present. This inference cannot rule out subtotals.

If a table selects `token = id if n == 1 else None` in place of the
detail key `id`, a later query can use `order by token` after ruling
out subtotals and testing `token is not None`. Every remaining token
equals its original `id`. If the next table selects `u = token, v = token`,
a reader can test `u is not None` and pass only `v` on for ordering.
This also works when a table selects the same conditional twice.
An outer join match or a test on a different conditional of `id`
still allows missing tokens to tie.

An `inner join` on `hot == rid` supplies the non-null test itself.
In a `union all`, `hot` can still identify a row where it is present
if every other branch selects `None` in that column. Projects now check
every branch for this proof, including when a later branch supplies a
plain unique field in that position.
