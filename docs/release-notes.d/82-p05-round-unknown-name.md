### `round` of a name that is no field reports that name's error alone

`round` of a value whose type is unknown because it reads a name that is
no field, directly or in an aggregate, or because it is a `let` name whose
binding has an error of its own, outside an aggregate's argument, now
reports that error alone, in single files, projects of schema version 1
and 2 and `pietto lsp`, without the bare PIE-S2104 `Invalid arguments for
function round` at the call. For example, `select cut = round(nosuch, 2)`
over a row without `nosuch` reported PIE-S2104 `Invalid arguments for
function round` at `round`, then PIE-S2102 `Unknown field: nosuch` at
`nosuch`; it now reports the PIE-S2102 alone.

- Unchanged: a value of unknown type without an error of its own, such as
  a field of a source without a shape, `None` or a `let` bound to `None`,
  keeps `Invalid arguments for function round`, which is the only refusal
  there. So does a value with another error of its own, such as
  `round(lower(1), 2)`; a `let` with an error in an aggregate's argument,
  such as `sum(round(bad, 2))`, also with a `window`; and, in a schema
  version 2 project, an aggregate of a `let` with an error, such as
  `round(sum(bad), 2)`, or a `scalar` read of no column, such as
  `round(scalar t.nosuch, 2)`. No program that checked before is refused
  now, and the other diagnostics keep their text and order.

Changed diagnostics (programs refused before):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2104 | `round(nosuch, 2)`, `round(nosuch)`, `round(nosuch + 1, 2)` or `round(values.nosuch, 2)`, also in `where` | the bare PIE-S2104 at the call beside PIE-S2102 | PIE-S2102 alone |
| PIE-S2104 | `round(sum(nosuch), 2)` or `round(avg(nosuch))`, with or without GROUP BY | the bare PIE-S2104 at the call beside PIE-S2102 | PIE-S2102 alone |
| PIE-S2104 | `round(bad, 2)` after `let bad = nosuch + 1`, outside an aggregate's argument | the bare PIE-S2104 at the call beside the `let`'s error | the `let`'s error alone |

No diagnostic code is added and no JSON shape changes.
