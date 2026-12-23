### Projects emit four more window forms that single files had

| Window | Before | Now |
| --- | --- | --- |
| `count(x)` of a `Text` or `Bool` field, PostgreSQL and MySQL projects | BLOCKED PIE-B1003 `count_argument_type_not_admitted` | `COUNT(x) OVER (...)`, the number of values that are not None |
| A `groups` frame without an offset, MySQL projects | BLOCKED PIE-B1003 `window_frame_groups_not_admitted` | the `RANGE` frame of the same bounds, which holds the same rows |
| `lag`, `lead`, `first_value`, `last_value` and `nth_value` of a `Bool`, MySQL projects | BLOCKED PIE-B1002 `window_bool_result_not_admitted` | emitted, with the storage `my_signed_bool` |
| The same of an `Int` that another table or query computes, MySQL projects | BLOCKED PIE-B1002 `window_int_argument_not_admitted` | emitted, with the storage `my_signed_int` |

```pietto
query order_history:
    from orders
    select:
        id
        notes_so_far = count(note) window(order by id)
        paid_before = lag(paid) window(partition by customer_id order by id)
        same_day = sum(quantity) window(order by day groups current row)
    order by id
```

MySQL still refuses a `groups` frame with an offset such as `1 preceding`,
under the same detail with a new hint, and every `exclude` but `no others`. A
`groups` frame with such an `exclude` now names the exclusion,
`window_frame_exclusion_not_admitted`. On MySQL,
`save_recoverable` and `recover` refuse the new forms, as every form that
opened after `0.1.11`. Details: [Windows](../language.md#windows).
