### Convert an existing report with `pietto import` (alpha)

[`pietto import`](../import.md) reads SQL that you already have, on every
platform. It connects to nothing and runs no SQL. Before, only the separate Linux
review tools could do this.

- `pietto import scan DIR --dialect postgres` lists the SQL files of a directory
  and says where each one stops parsing. It prints no SQL text.
- `pietto import convert report.sql --dialect postgres --database warehouse
  --emission-contract contract.json --name report --output converted` converts one
  SELECT statement into a new project on the same target, in a directory that does
  not exist or is empty. The project passes `check` and its SQL is VERIFIED;
  nothing compares its rows with those of the original. On macOS, and on a file
  system without unnamed files such as NFS, the directory cannot be written.
- The entries that `pietto contract draft --module main.pietto` writes need no change. The
  contract may hold only the tables that the statement reads, which the draft's
  `--queries report.sql` selects. A fault of the contract is an input error that names
  the source and the field, or the premise.
- A refusal names the file, line, column and construct, with a `PIE-M` code, a
  detail word and a hint. The review tool answered with one word, such as
  `sql_unsupported`.
- `pietto import compare-contracts BEFORE AFTER [KEYS]` is the comparison that the
  review tools had.

[The page](../import.md#see-what-converts) lists the forms that it converts.

The commands `postgres`, `mysql`, `duckdb`, `sqlite` and `compare-contracts` of the
review tools are gone, and so is `--assume-unique`: a MySQL total such as `SUM(price)`
converts without a declared key.

Where `pietto export-dbt` cannot write its directory, its message says so and no
longer proposes stdout, which the command does not have.
