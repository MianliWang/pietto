### A bare `Decimal` in a single file, with a warning where targets differ

A field that is only a `Decimal`, without `(p, s)`, declares no digits. A single
file keeps the database's own operators for it, and two of them do not agree: `/`
and `avg` give other decimal places on PostgreSQL than on MySQL. `check`,
`emit-sql` and the editor now warn at each of them:

```text
PIE-S2114 warning: `avg` of a `Decimal` that declares no digits can differ between targets; declare `Decimal(p, s)` to get one answer on every target
```

A `round` around one such quotient or average, but for an average over a window or in a
`having` or `qualify`, gives the exact value rounded once on PostgreSQL, as it does for
declared digits:

```pietto
source items: Item = postgres.table("items")

query prices:
    from items
    select:
        id
        share = round(100 * price / total, 2)
```

| Surface | Before | Now |
| --- | --- | --- |
| `check`, a `/` or an `avg` of a bare `Decimal` in a single file | no diagnostic | the warning PIE-S2114 |
| `emit-sql FILE --dialect postgres`, `round(avg(price), 2)` of a bare `Decimal` | `round(AVG("price"), 2)`, which rounds PostgreSQL's cut average | `round(div((SUM("price") * 1000), COUNT("price")) * 0.001, 2)`, the exact average rounded once |
| `emit-sql FILE --dialect postgres`, `round(price / total, 2)` of bare `Decimal` fields | `round(("price" / "total"), 2)` | `round(div(("price" * 1000), "total") * 0.001, 2)` |

MySQL writes its own `ROUND`, `/` and `AVG` as before. A rounding mode needs the
digits, so `round(price, 2, "floor")` of a bare `Decimal` is PIE-S2104.

### Digits and number repairs in the editor

`pietto lsp` shows how each `Decimal` result is held, at a built-in call and at `+`,
`-`, `*`, `/` and `%`: its digits, whether a value can need more of them, and where
and how a quotient is rounded. On `avg(price)` of a `Decimal(12, 2)`:

```text
here: Decimal(22, 12) | None
rounded here, half away from zero
```

In a project, a field that is only `Decimal` takes its digits from the contract, so an
operation on it shows the rounding alone.

A refused number whose repair needs no decision has a quick fix:
`Float(qty) * 0.5 + f` for `qty * 0.5 + f`, `Decimal(5, 2)` for a declared type that
a constant does not fit, `0.0001` for `1e-4`, and more, listed on the
[editor page](../editor-lsp.md#quick-fixes). `pietto check` names the same repair in the
message, and its JSON in `suggestion`, which was `null` for some of them. The
warning PIE-S2106 for `/` of two `Int` values now names `Decimal(x) / y`, which SQLite
single files do not take, beside `Float(x) / y`; it has a quick fix for each and no
`suggestion`.
The editor features are alpha.
