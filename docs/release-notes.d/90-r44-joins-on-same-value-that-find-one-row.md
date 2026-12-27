### A JOIN on `same_value` can find one row at most

`same_value(a, b)` is True for two `None`. A grouped table has one row for each value of
its keys, `None` included, so a JOIN of two grouped tables on `same_value` finds one row
at most, also for the group of `None`. Pietto did not read this. It now takes such a JOIN
as it takes one on `==`:

```pietto
shape Sale:
    id: Int
    region: Text | None
    amount: Int
    sale_key = unique(id)

source sales: Sale = postgres.table("sales")

source returns: Sale = postgres.table("returns")

table sold:
    from sales
    group by region
    select region, total = sum(amount)

table returned:
    from returns
    group by region
    select region, total = sum(amount)

table balance:
    from sold
    left join returned on same_value(sold.region, returned.region)
    select region = sold.region, sold = sold.total, returned = returned.total

query first_regions:
    from balance
    select region, sold, returned
    order by region
    limit 10

query totals:
    from balance
    select sold = sum(sold), returned = sum(returned)
```

- **An order may end there.** `first_regions` is admitted: each region is one row, so no
  rows tie on `order by region`. A single file accepted this `limit` in `0.2.8` too, and the
  [check of tied rows](90-q39-orders-without-ties.md) keeps it. The same
  holds for `row_number` and the other windows whose ties count, and for
  `where same_value(a, b)`, which lets either field stand for the other in an order, also
  in the `let` with `capture` that a `collect` reads.
- **An aggregate after the JOIN is admitted**, in the query that has the JOIN or in one that
  reads it, where each stored row that it reads is there once.
  [The notes of 0.2.8](../release-notes.md#a-join-on-same_value-everywhere-that--stands)
  said that `sum(...)` after a JOIN on `same_value` stays refused (PIE-S2381 in a file,
  PIE-S2333 in a project), whatever the key. It is refused now only where the JOIN
  compares no whole key of the next two points.
- **Which keys count.** The keys of a `group by`, the columns of a `select distinct` or
  of a set operation without `all`, the partition keys of the rows with `n == 1` of a
  `row_number()`, a column of `values` without a repeated value, and a `unique(...)` whose
  fields are never `None`. A `unique(...)` field that can be `None` does not count beside
  another value that can be `None`, as many rows may have `None` there: write `==` for it, or
  read a table that tests `k is not None`.
- **Beside a value that is never `None`** `same_value` finds one row at most where `==` does:
  `same_value(tag.code, 7)`, a parameter without `| None`, a sum, a difference or a product
  of `Int` and `Decimal` ones, which `==` takes there too now, or a field that each row before
  the JOIN has, as in `left join tags on same_value(items.id, tags.item_id)`. The same holds
  for such a test in a `where`, and `qualify same_value(n, 1)` keeps one row for each
  partition of a `row_number()` as `qualify n == 1` does.
  [When `same_value` finds one row](../language.md#one-row-of-same-value) has the rule.
- **Declared keys are checked.** A `unique(...)` that such a proof uses is a rule that the
  query relies on, as for `==`: `emit-sql --kind check --name`, `explain --lineage` and the
  editor list it, and `execute()` tests it.

Nothing that was accepted is refused, and no SQL changes.
