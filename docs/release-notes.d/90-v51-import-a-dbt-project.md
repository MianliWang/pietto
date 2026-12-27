### `pietto import dbt` converts a dbt project (alpha)

[`pietto import dbt shop --dialect postgres --output shop-pietto`](../import.md#convert-a-dbt-project)
reads `target/manifest.json` and `target/catalog.json` of dbt Core 1.12.8, which
`dbt docs generate` writes, and gives a Pietto project with an emission contract. It
runs no dbt and connects to nothing.

- Each model becomes a query in a module of its own, in dbt's folder, and `ref()` and
  `source()` become imports, so the graph stays. The SQL of each query is VERIFIED
  before anything is written; nothing compares its rows with those of dbt.
- `not_null` and `unique` become the types and keys of the sources, also from a model
  that passes on every row of one table. Elsewhere they, `relationships` and `accepted_values`
  become `check` blocks. A test that becomes nothing is listed with its reason.
- Incremental models, snapshots, models whose rows a hook of any model may change and
  tables whose enforced dbt contract may round or cut a value are refused with
  `PIE-M1005`, and a model with a part that Pietto cannot convert is refused at its
  place. The command exits with 1 and writes the other models, which read the tables
  that dbt still builds.
- `--from` names a catalog snapshot or a schema dump, whose keys, `NOT NULL` and
  collations dbt's catalog does not have. A MySQL project needs it for its text columns.

`pietto import convert` gains with it: `SELECT *` over a CTE or a derived table, a CTE or
an alias with the name of a Pietto keyword, such as `source`, the functions `lower`,
`upper` and `trim`, and casts of a timestamp to its date, of a text to `text`, and on PostgreSQL
of a number to a decimal type that leaves no place out.

`pietto contract draft` drafts columns with the name of a keyword, such as `type`, `source` or
`order`, where it refused the whole module, and the `relationships` tests of dbt sources, which it
did not read. It refuses a dbt catalog that lists a relation under another name than the
manifest, such as the catalog of another target, with `draft_input_mismatch`.

The review tools no longer convert a dbt model or list SQL files: their commands
`dbt-postgres` and `scan` are gone.
