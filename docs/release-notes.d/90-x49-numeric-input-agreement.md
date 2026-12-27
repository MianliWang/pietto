### PostgreSQL numeric declarations across inputs

`pietto contract draft` and `pietto import` now report `draft_input_mismatch`
when two `--from` inputs disagree on a PostgreSQL numeric column's precision
or scale, even when neither fits a Pietto `Decimal`. For example, `numeric`
and `numeric(5,-2)` conflict in either order. Equivalent declarations such as
`decimal(5,-2)` and `numeric(5,-2)` still agree.

For a table with an enforced dbt contract, `pietto import dbt` now checks
the snapshot's type identity and modifier before treating `numeric` as
unconstrained. This keeps the converted query from bypassing the rounding
that occurs when dbt inserts the rows.
