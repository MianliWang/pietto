<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/MianliWang/pietto/fdd93dec6cb4ed1db44b774f0ac4c1ce40d1daaf/docs/assets/brand/pietto-horizontal-transparent-on-dark.svg">
  <img alt="Pietto" src="https://raw.githubusercontent.com/MianliWang/pietto/fdd93dec6cb4ed1db44b774f0ac4c1ce40d1daaf/docs/assets/brand/pietto-horizontal-transparent.svg" width="320">
</picture>

# Pietto

[![CI](https://github.com/MianliWang/pietto/actions/workflows/ci.yml/badge.svg)](https://github.com/MianliWang/pietto/actions/workflows/ci.yml)
![Python 3.13 and 3.14](https://img.shields.io/badge/Python-3.13%20%7C%203.14-3776AB?logo=python&logoColor=white)
![Package version 0.2.6](https://img.shields.io/badge/package-0.2.6-6f42c1)

Write typed queries with Python-style indentation and review the SQL before
you run it. Pietto checks field names, types and whether a join might count
the same row twice. The compiler works offline.

## Install

**Version 0.2.6, public alpha.** In a virtual environment with standard
CPython 3.13 or 3.14, install the native Rust wheel from
[PyPI](https://pypi.org/project/pietto/).

```bash
python -m pip install "pietto==0.2.6"
pietto --version
```

Check [platform support](https://github.com/MianliWang/pietto/blob/main/docs/spec/support-matrix-v1.md)
before installing. Upgrades can break compatibility. See the
[release notes](https://github.com/MianliWang/pietto/blob/main/docs/release-notes.md)
before updating.

## Quick start

**How many orders has each customer placed, and how much did they spend?**
Save this as `shop.pietto`. The amount is in cents.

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

The `left join` keeps customers without orders. Counting `orders.id` skips
the missing order. Summing an empty set of amounts gives SQL `NULL`.
[Try changing the join](https://github.com/MianliWang/pietto/blob/main/examples/README.md#which-customers-should-stay)
to see which customers a filter removes.

| Customer | Orders in cents | `order_count` | `total_amount` |
| --- | --- | ---: | ---: |
| 1 | 1200, 800 | 2 | 2000 |
| 2 | None | 0 | NULL |

`check` validates the query against the declarations. `emit-sql` checks
the selected dialect and prints SQL. Run it with your database tools.

## Next steps

- [Runnable examples](https://github.com/MianliWang/pietto/tree/main/examples) cover
  PostgreSQL, MySQL, DuckDB and SQLite. Each guide identifies which commands work with the
  published wheel.
- [Language guide](https://github.com/MianliWang/pietto/blob/main/docs/language.md)
  and [dialect support](https://github.com/MianliWang/pietto/blob/main/docs/capabilities.md)
  explain which queries each target accepts.
- [Project mode](https://github.com/MianliWang/pietto/blob/main/docs/project-package.md#project-sql-emission)
  connects declarations to physical columns through a contract. DuckDB
  requires a project.
- [Python execution](https://github.com/MianliWang/pietto/blob/main/docs/execution.md)
  and [data exchange](https://github.com/MianliWang/pietto/blob/main/docs/interop.md)
  use optional dependencies. For Arrow, pandas and NumPy together, install
  `pietto[arrow,interop-pandas,interop-numpy]==0.2.6`.
- [Build from source](https://github.com/MianliWang/pietto/blob/main/docs/development.md#install-from-a-checkout)
  to try changes on this branch.

## License

Pietto's code uses the [MIT License](https://github.com/MianliWang/pietto/blob/main/LICENSE).
See the [third-party notices](https://github.com/MianliWang/pietto/blob/main/THIRD_PARTY_NOTICES.md)
for bundled components. The Pietto logo is © Mianli Wang, all rights reserved.
Third-party material in the wheels and the source archive is listed
in [THIRD_PARTY_NOTICES.md](https://github.com/MianliWang/pietto/blob/main/THIRD_PARTY_NOTICES.md),
with the original license texts in
[LICENSES/](https://github.com/MianliWang/pietto/tree/main/LICENSES).
The Pietto logo artwork in `docs/assets/brand/` is © Mianli Wang, all rights
reserved, and is not covered by the MIT License that applies to the code.
