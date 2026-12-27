### Failures of a run name the table, the column and the types

A `PIE-R1002` or `PIE-R2007` about one source of a query gave one text for
several mistakes, and the exception did not say where. It now names the place on
all four routes, in its text and in the fields of `failure`:

```text
PIE-R1002 INPUT_INVALID: the column has another Arrow type than the contract's
storage: cast the column, or correct the contract
(detail=source_column_type_mismatch, relation="arrow"."orders", field="total",
found_type="string", expected_type="int64")
```

- `duckdb_arrow` answered `source_schema_mismatch` for every difference between
  the tables and the contract. A missing input is `source_relation_missing`, a
  missing column `source_column_missing` and a column of another type
  `source_column_type_mismatch`; the old word stays for an extra or repeated input
  and a repeated column. `sqlite_file` makes the same three out of
  `source_object_mismatch` and `source_columns_mismatch`.
- A NULL in a column that the contract calls non-null, a value outside a domain and
  a repeated key name their table and column, or the columns of the key, on
  `duckdb_arrow` and `sqlite_file` too, as the server routes did.
- `Failure` has two new fields, `found_type` and `expected_type`. They are `None`
  except for a column of another type, and a saved job does not keep them. It
  names the relation alone where the contract does not state the column.
- The text of `file_size_limit_exceeded` names the limit of 128 MiB. A path of
  `sqlite_file` that names no database file is answered with that, no longer with the
  authentication rules of PostgreSQL and MySQL (`file_type_mismatch`,
  `file_open_conflict` and `engine_call_failed:<code>` with `PIE-R2004`).
- A PostgreSQL relation with a column whose type or collation the routes do not
  read names the column. For a nondeterministic collation the text says that no
  contract can name one, and what to change.
- No text holds a value of a row, a path or a driver's message, and `repr(failure)`
  is as it was.

### A contract that does not fit has one answer on every target

- A field whose `storage`, `domain` or `nullable` is not that of its shape is
  refused by that blocker alone. PostgreSQL and MySQL projects set an
  `internal_*` blocker, called a defect of Pietto, before it. Every target now
  says what to set, and that `pietto contract draft --replace NAME` writes the
  entry again.
- An `internal_*` blocker no longer stands beside another one. Where it is the
  only one, it is a defect to report.
- A missing `--emission-contract`, in every command that needs one, a missing file
  and a contract of another target name the two commands that write a contract from a
  database, `pietto contract snapshot-query` and `pietto contract draft`, for the
  target that the command names. The target is compared
  first, so a contract of another target no longer gives `Invalid emission contract
  structure` or a list of storage kinds, also in `export-dbt` and `export-cube`.
  With `emit-sql --all` it is one `failure` of the batch, without items, in place of
  one failure for each item, and `export-cube --kind source` calls it
  `emission_contract_schema`, not `cube_input`. The exit codes are the same.
- `pietto contract draft --module PATH` writes the first file of a project. It
  refused a project without a `.pietto` file with `project_glob`. `--write` creates
  the missing directories of the files that it writes.

### Refusals name the way that works

- Spellings of SQL get the Pietto form after `Unexpected ...`, or that there is
  none: `--`, `/*` and `//` comments, `limit 5 offset 5`, `x::text`, `extract(year
  from d)`, `ilike`, `similar to`, `regexp` and `s[1:3]`. The functions `cast`,
  `floor`, `ceil`, `trunc` and `regexp_like`, and types such as `varchar` or
  `bigint`, get it too, and `substr(s, 0, n)` says that the first character is at 1.
- A misspelled imported name (PIE-S2705) names the near export of its kind.

### A refused aggregate over a JOIN is shown at the aggregate

In a project, PIE-S2333 for an aggregate that may read repeated rows stood at the
first line of the query, behind `Project relation semantic completion is
unavailable: NAME`. It now stands at the first aggregate concerned and starts with
the cause, as PIE-S2381 of a single file does. So do a selected `None` without a
type, at that item, and a source without a shape. The bare text stays where no
cause is known.
