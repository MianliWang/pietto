# From a legacy report to a reviewable project

The [trial decision](../../decisions.md#reviewing-legacy-reports-and-compiler-reuse-december-16-2026)
chooses one compiled dbt-postgres report and its plain SQL counterpart.
Measure progress per complete report. A syntax tree gives no assurance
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

Run comparisons only on synthetic fixtures in an isolated database.
Keep inventory, generation, comparison and any later deployment separate.
SQLGlot remains a development comparator. The trial needs no database
library or second runtime parser in Pietto.
