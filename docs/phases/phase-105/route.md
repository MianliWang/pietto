# From a legacy report to a reviewable project

The [trial decision](../../decisions.md#reviewing-legacy-reports-and-compiler-reuse-december-16-2026)
starts with one compiled dbt-postgres report and its plain SQL counterpart.
The owner separately approved more complex plain PostgreSQL reports and
single-input projections on MySQL, DuckDB and SQLite. Measure progress
per complete report on its original target. A syntax tree gives no assurance
about names, types, versions, database acceptance or business intent.

1. [Inventory](../../../tools/pietto-review/IMPORT.md#read-an-inventory)
   the original bytes offline, preserving file identities and exclusions.
   Use one explicit dialect at a time and a pinned parser outside the wheel.
2. Review the manifest graph, selected model, compiled query, template,
   database and source contract. Refuse unsupported behavior instead of
   guessing how an old engine or project macro behaved.
3. Convert the supported SELECT body, check the new project and emit SQL
   with the existing compiler. Publish only into a new directory outside
   the inputs. Keep original evidence and a way to detect manual edits.
4. [Compare](../../references/legacy-query-review.md#compare-behavior)
   before considering any switch. Validate output names, types, NULLs,
   duplicates, boundaries and effects of changed data separately. Recheck
   source and target versions and privileges. Preserve the existing
   consumer and rollback path.

## Review the input shape

For plain PostgreSQL, bind each physical table occurrence to exactly one
declared source. Keep aliases, self-join occurrences, join order, filter
placement and output labels visible. A [left join to a filtered CTE](../../../tools/pietto-review/IMPORT.md#check-which-rows-survive-a-join)
must retain an unmatched row. Convert closed nonrecursive CTEs to local
relations in declaration order. Reject a change in aggregate result type
or requested NULL ordering. Check the whole candidate through the ordinary
project compiler before accepting any combination.

For MySQL, DuckDB and SQLite, require a single direct projection against
the specified database, Arrow registration or SQLite main schema.
On each target, preserve the placement and grouping of integer filters
and NULL tests. Review CTE uses and sorting through the source outline.
Keep the dbt route limited to one PostgreSQL view, one literal source
call and one physical input without `WITH`. The [conversion limits](../../../tools/pietto-review/IMPORT.md#check-the-limits)
list versions and supported forms. Expansion of plain SQL grants no
permission to infer additional dbt dependencies.

Run comparisons only on synthetic fixtures in an isolated database.
Keep inventory, generation, comparison and any later deployment separate.
SQLGlot remains a development comparator. The trial needs no database
library or second runtime parser in Pietto.

## Before moving a report

Start with the [snapshot comparison](../../../tools/pietto-review/IMPORT.md#compare-two-contracts)
when both contracts exist. Supply the keys readers actually rely on.
Check source identity and column position before interpreting a missing
field as a rename. This first Phase104 step cannot verify database
contents, user tests or downstream compatibility.

For generated PostgreSQL reports, compare [projection positions, CTE
labels, integer result widths and NULL placement](../../../tools/pietto-review/IMPORT.md#check-the-limits).
A syntactically valid ordinal can still name an aggregate in a grouping
list. Track repeated SQL separately from distinct examples in the
[comparison](completion-audit.md#generated-reports).
