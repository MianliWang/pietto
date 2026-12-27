### Computed values that are known never to be None

`check` knows when the value of an operator can be None, in every place. Before, it knew this only
in the body of a `def`, and called `qty + 1` or `qty > 1` anywhere else a value "of unknown
nullability", which no function takes whose parameter has no `| None`.

```pietto
def half(x: Float) -> Float: return x / 2.0

def both(a: Bool, b: Bool) -> Bool: return a and b

query packs:
    from lines
    select:
        id
        h = half(Float(qty))
        big = both(qty > 1, qty % 7 != 0)
```

- `+`, `-`, `*`, a sign, `not`, `and`, `or`, comparisons, chains such as `1 <= qty <= 5` and
  calls of a `def` are never None where nothing that they read can be None. Where something can,
  as in `fee + 1` with `fee: Int | None`, the value may be None.
- `x / 2` and `x % 7` are never None where `x` is not: the right side is a number other than 0 that the
  query writes there. By a field, by 0 or by the name of a constant or a `let`, `/` and `%` may
  be None. `nullif` may be None, and `matches` stays unknown.
- This holds through a `let` and from one query to the next, so `flag(big)` over
  `big = qty > 1` of an earlier query is taken too.
- A list may hold such values: with `amount = price * 2` in the relation `let`, `collect` takes the field.
  Before, it was PIE-S2803, "the type or nullability of field amount is not known".

What else can differ from 0.2.8:

- `explain`, the columns of `emit-sql` and `describe` and hovers say that such a value is never None or
  may be None, where they said that its nullability is unknown. The Arrow schema of a result has
  `nullable=False` for a computed column that is never None, and `export-dbt --data-tests` tests it with
  `not_null`.
- The SQL can be shorter: `order by qty * 2 desc` is written without `NULLS LAST` on PostgreSQL
  and `order by qty * 2` without `qty * 2 IS NULL` on MySQL, as for a field without `| None`, so an
  index over the expression can serve it. The rows are the same.
- PIE-S2384, the warning for a `not in` that is never True for None, also sees a computed column of
  an earlier query that may be None, such as `r = a / b`.
- PIE-S2402 ends with `except through nullif, matches, and / or % by anything but a written number
  other than 0`, and always says to add `| None` to the result type.
