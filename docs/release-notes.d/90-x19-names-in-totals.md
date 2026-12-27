### Group keys and names in totals

A query can select a `let` key directly beside a model share. A `let` named `parent` leaves
`parent.share` available, and a computed group key can be written out in `having` or `qualify`
as in a query without a total. Windows and `qualify` check a name inside `total(...)` for
ambiguity. Without `group by`, even a total read only in `qualify` makes a single group.
Pietto reports PIE-S2312 beside a selected window and PIE-S2308 for a separate
aggregate call in that predicate. A total in an unused named window leaves the
query's rows and grouping unchanged. A window key can read a total of a model
measure under the same rules as a total of an explicit aggregate. Pietto checks
`def` argument types when it expands a measure, even in an unused window.

For a MySQL single file, Pietto reports PIE-B1000 if one SELECT would join more than 61 tables.
The groups and each distinct set of total keys count toward that limit.
