### A file checks JOIN repetition from the aggregated value

In a single file, an internal `order by` key or a `string_agg` delimiter
could hide a JOIN that repeated the aggregated value. The compiler now
follows the value alone through `let` bindings when applying the
[fan-out rule](../language.md#aggregates-and-grouping), as a project
already does. This can reject a previously accepted file with `PIE-S2381`.
The diagnostic still suggests how to aggregate in two steps.

| Aggregate | Over | `0.2.6` and earlier | Now | Project (unchanged) |
| --- | --- | --- | --- | --- |
| `string_agg(prod.name, ", ", order by lines.id)`, grouped by `lines.order_id` | `lines` joined to `prod` by its key | accepted | `PIE-S2381`: rows repeated by `JOIN prod`; match a unique key of `lines` in `on` | `PIE-S2333`, the same cause |
| `string_agg(prod.name, lines.sku, order by prod.id)`, grouped by `lines.order_id` | `lines` joined to `prod` by its key | accepted | `PIE-S2381` | `PIE-S2333` |
| `string_agg(orders.code, ", ", order by li.product_id)`, grouped by `orders.customer_id` | `orders` joined to its lines `li` | accepted, each code once per line (`A, A, B`) | `PIE-S2381`: rows repeated by `JOIN li`; match a unique key of `li` in `on` | `PIE-S2333`, the same cause |
| `string_agg("x", ",", order by orders.id)`, a value that reads no input | `orders` joined to `customers` by its key | accepted | `PIE-S2381` as for `sum(1)`: rows that a JOIN repeats; match a unique key of `orders` in `on` | `PIE-S2315` |
| `first(prod.name, order by lines.id)`, `last` alike, grouped by `lines.order_id` | `lines` joined to `prod` by its key | `PIE-S2334` | `PIE-S2381` alone, as `first(prod.name, order by prod.id)` already was | `PIE-S2333` and `PIE-S2334` |
| `first("x", order by lines.id)`, also `last` | `lines` joined to `prod` by its key | `PIE-S2315` | `PIE-S2315` and `PIE-S2381` | `PIE-S2315` |

Both modes continue to reject `first` and `last` over JOIN rows.
