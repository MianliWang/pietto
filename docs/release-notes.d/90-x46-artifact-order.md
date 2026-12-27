### Merging catalog snapshots and dbt files

`pietto contract draft`, `pietto import convert` and `pietto import dbt`
now accept two snapshots that list the same `server` settings in a
different order. A changed value still gives `draft_input_mismatch`.

When both dbt files precede a conflicting `--from` file, the draft now
names the dbt pair first in `draft_input_mismatch`. This also applies to
`pietto import dbt` when the pair is supplied through `--from`.
