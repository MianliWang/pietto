### A file's fan-out check no longer counts an internal `order by` key

A single file now starts the fan-out rule of an aggregate over JOIN rows
(`PIE-S2381`) from the inputs that the aggregate's arguments read, as
[the rule](../language.md#aggregates-and-grouping) says and as a project
does: the inputs that only an internal `order by` key reads, as in
`string_agg(prod.name, ", ", order by lines.id)`, no longer count. File
programs that compiled since `0.1.6` in this shape now get `PIE-S2381`,
whose hint gives the two-level query; its text, location and order are
unchanged, and so is every project, which already refused these queries.
Until the first stable release no release owes compatibility with an
earlier one (PL.150), and `0.2.6` and earlier accept these programs.

| Aggregate | Over | `0.2.6` and earlier | Now | Project (unchanged) |
| --- | --- | --- | --- | --- |
| `string_agg(prod.name, ", ", order by lines.id)`, grouped by `lines.order_id` | `lines` joined to `prod` by its key | accepted | `PIE-S2381`: rows repeated by `JOIN prod`; match a unique key of `lines` in `on` | `PIE-S2333`, the same cause |
| `string_agg(orders.code, ", ", order by li.product_id)`, grouped by `orders.customer_id` | `orders` joined to its lines `li` | accepted, each code once per line (`A, A, B`) | `PIE-S2381`: rows repeated by `JOIN li`; match a unique key of `li` in `on` | `PIE-S2333`, the same cause |
| `string_agg("x", ",", order by orders.id)`, a value that reads no input | `orders` joined to `customers` by its key | accepted | `PIE-S2381` as for `sum(1)`: rows that a JOIN repeats; match a unique key of `orders` in `on` | `PIE-S2315` |
| `first(prod.name, order by lines.id)`, `last` alike, grouped by `lines.order_id` | `lines` joined to `prod` by its key | `PIE-S2334` | `PIE-S2381` alone, as `first(prod.name, order by prod.id)` already was | `PIE-S2333` and `PIE-S2334` |

`first` and `last` over JOIN rows stay refused in both modes; a file reports
a call that its fan-out rule refuses with that error alone, so where the
key read the input that closed the rule and the value does not, the file's
`PIE-S2334` becomes `PIE-S2381`.
