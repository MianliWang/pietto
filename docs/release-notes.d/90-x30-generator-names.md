### Field names in `any` before a JOIN

For `where any(x.id for x in rows)` before a JOIN, PIE-S2202 now suggests
`x.id != 0` when `id` is an Int. The message and JSON suggestion use the
name written in the query, also for `not any`. A single file now identifies
the `any` test when it rejects a non-Bool value or an aggregate there.
Project diagnostics for unknown and ambiguous fields (PIE-S2335 and
PIE-S2102) use the written names even when a window splits the query.

In a nested `any`, a row hides an outer row of the same name even if it
lacks the field being read. A later JOIN no longer makes a bare field of
the hidden row visible. A field that only one other visible row has still
reads that row.

The same rule applies to a direct read such as `any(floor > 0 for customers
in orders)` before a JOIN. If `orders` has no `floor`, the test can read
that field from another visible input. If only the hidden `customers` row
has it, both checks report PIE-S2335. A bare field shared by the generator
and the same-named input still raises the existing ambiguity error.

Checking a model now reports a diagnostic when a generator reads a
dimension as a list or a group generator contains another generator over
a path such as `for l in o.lines`. Previously, the checker could stop
with an internal error before reporting the invalid source.
