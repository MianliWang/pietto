<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/MianliWang/pietto/fdd93dec6cb4ed1db44b774f0ac4c1ce40d1daaf/docs/assets/brand/pietto-horizontal-transparent-on-dark.svg">
  <img alt="Pietto" src="https://raw.githubusercontent.com/MianliWang/pietto/fdd93dec6cb4ed1db44b774f0ac4c1ce40d1daaf/docs/assets/brand/pietto-horizontal-transparent.svg" width="320">
</picture>

# Pietto

[![CI](https://github.com/MianliWang/pietto/actions/workflows/ci.yml/badge.svg)](https://github.com/MianliWang/pietto/actions/workflows/ci.yml)
![Python 3.13 and 3.14](https://img.shields.io/badge/Python-3.13%20%7C%203.14-3776AB?logo=python&logoColor=white)
![Package version 0.2.10](https://img.shields.io/badge/package-0.2.10-6f42c1)

Write typed queries with Python-style indentation. Pietto checks names,
types and joins that can inflate totals, then emits SQL for PostgreSQL,
MySQL, DuckDB or SQLite. Pietto also compiles
[read-only warehouse SQL](https://github.com/MianliWang/pietto/blob/v0.2.10/docs/spec/warehouse-sql-v1.md)
for Snowflake, BigQuery, Trino and Redshift offline. No live warehouse
service has been verified.

## Install

**Version 0.2.10, public alpha.** When [PyPI](https://pypi.org/project/pietto/)
lists the wheel for your platform, install it in a standard CPython
3.13 or 3.14 virtual environment.

```bash
python -m pip install "pietto==0.2.10"
pietto --version
```

Native Rust wheels cover Linux x86-64 and arm64 (glibc 2.28+), macOS 11+
arm64 and Windows x86-64. The wheels include DuckDB and SQLite.
This release has no PyPI source distribution.

Without the pin, pip may select 0.2.3 on unsupported systems, including
CPython 3.12 and free-threaded builds such as 3.14t. Windows support covers
compilation on 3.13 only. The arm64 wheels are unverified.
Check [platform support](https://github.com/MianliWang/pietto/blob/v0.2.10/docs/spec/support-matrix-v1.md#interpreters-and-platforms)
and [upgrade steps](https://github.com/MianliWang/pietto/blob/v0.2.10/docs/upgrading.md).

## Quick start

**How many orders and how much spending per customer?**
Save this as `shop.pietto`. Amounts are in cents.

```pietto
shape Customer:
    id: Int
    customer_key = unique(id)

shape Order:
    id: Int
    customer_id: Int
    amount: Int

source customers: Customer = postgres.table("shop.customers")

source orders: Order = postgres.table("shop.orders")

query customer_totals:
    from customers
    left join orders on orders.customer_id == customers.id
    group by customers.id
    select:
        customer_id = customers.id
        order_count = count(orders.id)
        total_amount = sum(orders.amount)
```

```bash
pietto check shop.pietto
pietto emit-sql shop.pietto --dialect postgres
```

`check` validates the query. `emit-sql` prints SQL. Both work offline.
For MySQL, write `mysql.table(...)` in both sources and pass
`--dialect mysql`. For SQLite, name each table alone, as in
`sqlite.table("customers")`, and pass `--dialect sqlite`. DuckDB needs a
[project](https://github.com/MianliWang/pietto/blob/v0.2.10/examples/README.md#duckdb).

The `left join` keeps customers without orders. `count(orders.id)` skips
NULLs. With no amounts to sum, the total is 0.

| Customer | Orders in cents | `order_count` | `total_amount` |
| --- | --- | ---: | ---: |
| 1 | 1200, 800 | 2 | 2000 |
| 2 | None | 0 | 0 |

[Try two mistakes](https://github.com/MianliWang/pietto/blob/v0.2.10/examples/README.md#which-customers-should-stay)
that drop customers or double-count credit.

## Next steps

- [Try models in 15 minutes](https://github.com/MianliWang/pietto/blob/v0.2.10/docs/models.md#try-models-in-15-minutes).
  See why orders worth 200 can add up to 300 across shipping methods.
  Compare three requests offline, then compile the correct total.
- [Run examples](https://github.com/MianliWang/pietto/tree/v0.2.10/examples) for all four targets,
  including finite recursion and `emit-change` for reviewing DDL and DML.
  Pietto never applies those changes.
- [Browse the guides](https://github.com/MianliWang/pietto/blob/v0.2.10/docs/README.md)
  for project contracts, dialect differences and Python execution. For Arrow,
  pandas and NumPy together, install
  `pietto[arrow,interop-pandas,interop-numpy]==0.2.10`.
  See [all five analysis libraries](https://github.com/MianliWang/pietto/blob/v0.2.10/docs/interop.md#installing)
  for the combined installation.
- [Release notes](https://github.com/MianliWang/pietto/blob/v0.2.10/docs/release-notes.md)
  cover incremental compilation, fixed reports, graph walks and offline
  warehouse SQL. Recheck parameter slots for recursive queries before
  supplying values.
- [Review tools and MCP server](https://github.com/MianliWang/pietto/tree/v0.2.10/tools/pietto-review)
  are Linux experiments built separately from source. The installed
  `pietto import` command can convert supported SQL without those tools.
- [Migrate a SQL Server report](https://github.com/MianliWang/pietto/blob/v0.2.10/examples/import/tsql/README.md)
  walks through a T-SQL inventory, read-only conversion and a duplicate
  row that changes the total. The example works offline.

## License

Pietto's own code uses the [MIT License](https://github.com/MianliWang/pietto/blob/v0.2.10/LICENSE).
The wheels also hold two database clients that follow psycopg
(LGPL-3.0-only) and MySQL Connector/Python (GPL-2.0-only with the Universal
FOSS Exception), so their `license` field names these too. 0.2.11 is to
replace both clients.
Third-party material in the wheels and the source archive is listed
in [THIRD_PARTY_NOTICES.md](https://github.com/MianliWang/pietto/blob/v0.2.10/THIRD_PARTY_NOTICES.md),
with the original license texts in
[LICENSES/](https://github.com/MianliWang/pietto/tree/v0.2.10/LICENSES).
The Pietto logo artwork in `docs/assets/brand/` is © Mianli Wang, all rights
reserved, and is not covered by the MIT License that applies to the code.
