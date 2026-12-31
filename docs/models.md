# Count each order once alongside its lines

## Try models in 15 minutes

Three orders are worth 100, 50 and 50. A report by shipping method
shows 100 for AIR, 150 for RAIL and 50 without a method. Can you add
those rows to get the total? Use the same measure in three requests to
find out. Start in the [repository root](../examples/README.md#get-the-files)
with the [0.2.10 wheel](../README.md#install).
All commands below compile or inspect local files. You need no database.

### 1. Find the row that owns the amount (5 minutes)

```bash
pietto describe --project examples/models --model orders
```

Find `order_total` and its grain, `orders by order_key(o_orderkey)`.
The model sums each order's price once per group. Follow the paths in the
output. An order can have at most one `customer` and many `lines`.
That difference matters when a line supplies the group name.

### 2. Inspect what you can add (5 minutes)

Compare [by nation](../examples/models/request.json) with
[by shipping method](../examples/models/request_by_mode.json).
The second request names the line's shipping method `mode`.
Run this Python from the repository root. The wheel includes the compiler.

```python
import json
from pathlib import Path

from pietto.compiler import compile_request

project = Path("examples/models")
for name in ("request.json", "request_by_mode.json", "request_total.json"):
    result = compile_request(
        project, request=project / name,
        dialect="postgres", emission_contract="contract.json",
    )
    report = json.loads(result.document)
    if result.status != "VERIFIED":
        raise SystemExit(report)
    for item in report["measures"]["rollups"]:
        print(name, item["output"], item["rollup"], item["reason"])
```

| Request | Output | `rollup` | `reason` |
| --- | --- | --- | --- |
| By nation | `orders` | `sum` | `disjoint` |
| By nation | `order_total` | `sum` | `disjoint` |
| By nation | `line_quantity` | `sum` | `disjoint` |
| By shipping method | `order_total` | `recompute` | `overlap` |
| By shipping method | `line_quantity` | `sum` | `disjoint` |
| Total | `order_total` | `sum` | `disjoint` |

In the [sample rows](#check-the-numbers), order 1 has two AIR lines and
one RAIL line. Its 100 appears once in AIR and once in RAIL. The groups
overlap for the order amount. Each line still belongs to just one group.
Read `rollup` for **each output of this request**. An average or a share
says `recompute` even where the groups share no row.

### 3. Ask for the total (5 minutes)

The [third request](../examples/models/request_total.json) omits dimensions.
Read its SQL between the lines `sql:` and `end sql`, and `outputs` in the line
`measures:`. Without `--format text` the report is one long line of JSON.

```bash
pietto emit-sql --project examples/models --request examples/models/request_total.json \
    --dialect postgres --emission-contract contract.json --format text
```

The compiled query would return **200.00** on the sample rows. Adding
the shipping groups would give 300.00. The CLI returns a compilation
report. To compare SQL for all four targets, [run the five reports](#run-the-five-reports).

## Write the model

How much did customers in each nation order, and how many units shipped?
One order for 100.00 has three lines. Joining first and adding the order
price on each line would give 300.00. Two *different* orders can also cost
the same, so adding just the distinct prices loses money.

Give the price to the order and the quantity to the line. A **measure**
names a calculation and the relation whose rows it counts. Each row of
that relation contributes once per group. In this excerpt from
[the model](../examples/models/models.pietto), the two sums have different
grains.

```text
model orders:
    customer = customer on OrderCustomer(orders, customer)
    lines = lineitem on LineOrder(lines, orders)
    order_month = date_trunc("month", o_orderdate)
    order_count = count()
    order_total = sum(o_totalprice)
```

The model of `lineitem` defines `line_quantity = sum(l_quantity)`.
Read that measure through `lines`. Here is the first of the
[five queries](../examples/models/main.pietto).

```text
query m03:
    from orders
    let n_name = customer.nation.n_name
    group by n_name
    select:
        n_name
        orders = order_count
        order_total
        line_quantity = lines.line_quantity
    order by n_name
```

Start at `orders` to keep orders without lines. The path to a customer
and then a nation also keeps an order when a match is missing. Its nation
is then `None`. The name `order_month` is a **dimension**, a value of
one order that you can use as a group key.

Importing `model orders` brings the relation with it. Do not import
`source orders` alongside it. The paths already identify their targets.
Keep the predicates in the [types module](../examples/models/types.pietto)
when more than one model uses them.

## Run the five reports

From the checkout root with Pietto installed, run the project as supplied
for PostgreSQL. Read `customer` and `lines` in the catalog first. The
[declared keys](../examples/models/types.pietto) prove at most one customer
per order. The line key includes a line number, so an order number alone
can match many lines.

```bash
pietto describe --project examples/models --model orders
pietto emit-sql --project examples/models --module main.pietto \
    --kind query --name m03 --dialect postgres --emission-contract contract.json \
    --format text
```

For all four targets, keep the types, models and queries unchanged. The loop
selects a source module and its matching contract in a fresh directory.
It prints the directory so you can inspect the JSON there. These commands
check and compile offline. They need no running database.

```bash
(
    set -eu
    work=$(mktemp -d)
    echo "$work"
    for target in postgres mysql duckdb sqlite; do
        project="$work/$target"
        mkdir "$project"
        cp examples/models/{pietto.toml,types.pietto,models.pietto,main.pietto} "$project/"
        binding=examples/models
        if [ "$target" != postgres ]; then binding="$binding/$target"; fi
        cp "$binding/binding.pietto" "$binding/contract.json" "$project/"
        pietto check --project "$project"
        for name in m03 by_ship_mode air_orders shares m09; do
            pietto emit-sql --project "$project" --module main.pietto \
                --kind query --name "$name" --dialect "$target" \
                --emission-contract contract.json > "$project/$name.json"
        done
        pietto emit-sql --project "$project" --request examples/models/request.json \
            --dialect "$target" --emission-contract contract.json > "$project/request.json"
    done
)
```

The [request](../examples/models/request.json) asks for the same columns
as `m03` without declaring a query. Compare `sql` in the two documents.
The [owner](spec/request-v1.md#the-result) of the request identifies the
request file and model. Use [`compile_request`](spec/request-v1.md#python)
for the same operation from Python.

## Check the numbers

These rows use the column order of [the shapes](../examples/models/types.pietto).
The example uses a subset of the TPC-H tables. For the source layout, see
the contracts for [PostgreSQL](../examples/models/contract.json),
[MySQL](../examples/models/mysql/contract.json),
[DuckDB Arrow](../examples/models/duckdb/contract.json) and
[SQLite](../examples/models/sqlite/contract.json). Values below are logical
decimals. SQLite stores the inputs as integer hundredths, so 10.00 is 1000.

| Relation | Rows |
| --- | --- |
| nation | `(1, FRANCE)` |
| customer | `(10, 1, AUTO)` |
| orders | `(1, 10, 100.00, 1995-01-05, 1-URGENT)` · `(2, 10, 50.00, 1995-02-06, 5-LOW)` · `(3, 77, 50.00, 1995-02-07, 5-LOW)` |
| lineitem | `(1, 1, 1, 10.00, 0.10, AIR)` · `(1, 2, 2, 20.00, 0, RAIL)` · `(1, 3, 4, 10.00, 0, AIR)` · `(2, 1, 3, 30.00, 0.05, RAIL)` |

For `m03`, orders 1 and 2 give two orders in France, 150.00 in order
prices and 10 units. Order 3 has neither a customer nor a line. It gives
the `None` group one order, 50.00 and **zero** units. Over no matching
rows, sums and counts give zero. An average gives `None`.

### Can I add the groups?

In `by_ship_mode`, order 1 has two AIR lines and one RAIL line. It counts
once under AIR and once under RAIL.

| mode | order_total | line_quantity |
| --- | ---: | ---: |
| AIR | 100.00 | 5 |
| RAIL | 150.00 | 5 |
| None | 50.00 | 0 |

The quantities add up to 10. The prices add up to 300.00 across modes,
but the orders cost 200.00. In [`measures.outputs`](spec/project-cli-json-v2.md#measures),
look for `additive: false` and `overlap_keys: ["mode"]` on `order_total`.
The `distinct_keys` branch uses the order key to count an order once
*within* a mode.

For a model request, use `measures.rollups` to decide what to do with
the **whole output**. In this example `line_quantity` has `rollup: "sum"`.
Use every group once, including the one with no mode. For `order_total`,
`rollup: "recompute"` and `reason: "overlap"` tell you to request the
amount with no dimensions. A page of results may leave out groups.

Even disjoint groups can lose precision. If one group contains
`1e16` and `1`, their `Float` sum can round to `1e16`. Adding the
second group's `-1e16` then gives zero. A `Float` sum with no overlap
has `reason: "precision"`. Request it again at the desired grain.

In `shares`, the measure `order_share = order_total / total(order_total)`
uses the orders themselves for the denominator. It gives France 0.75 and
the missing nation 0.25. A [total](language.md#totals-and-shares) uses
the rows left by `where`, before `having` removes any groups.

Even with one country per order, adding ratios is unsafe.
`order_share` has `reason: "ratio"`. Its `components` mark the group
amount as the numerator and the global total as the denominator.
The same rule applies to `avg_order = order_total / order_count`,
whose two components are both group values. Ask for the ratio again
at the grain you need.

Keep the division in the model if the total can be zero. The
[measure](language.md#quotients-of-measures) gives `None` then. Writing
the same division directly in the query would fail on zero.

### Which rows pass the filter?

- `air_orders` asks which orders have an AIR line.
  `where any(l.l_shipmode == "AIR" for l in lines)` keeps order 1.
  Its quantity is **7**, including the two units sent by rail.
  A bare `where lines.l_shipmode == "AIR"` is ambiguous about which
  line to test and fails with `PIE-S2906`.
- To restrict the lines being added, start from `lineitem`. In `m09`
  the paths go back through the order to its customer and nation.
  For France in 1995, segment AUTO has discounted revenue of 39.00
  in January and 28.50 in February. Order 3 contributes no line.

## If you use Malloy, Cube or dbt

- **Malloy.** Start with the grain of the measure. Put the calculation on
  the relation that owns those rows. To follow a join, name a path with
  `on`. Pietto derives “one” or “many” from keys. A relationship supplies
  a predicate and never selects a path. Inspect the
  [catalog](spec/semantic-catalog-v1.md) or follow a member with
  [go to definition](editor-lsp.md). Use
  [lineage](spec/lineage-v1.md#measures) to trace a report back to the
  columns and keys it uses.
- **Cube.** Choose the starting relation first. In the
  [PostgreSQL export](spec/cube-export-v1.md#models), use
  `orders_view.order_total`, `orders_view.lines_l_shipmode` and
  `orders_view.lines_line_quantity` for `by_ship_mode`. The view fixes
  the path. Filtering the line cube to AIR also filters its quantity,
  unlike the existence test in `air_orders`. Look in
  `meta.pietto.omitted` for a missing member and the reason.
- **dbt and MetricFlow.** A [semantic model](spec/dbt-export-v1.md#semantic-models)
  describes rows. A dbt SQL model supplies them. In the PostgreSQL export,
  `orders` has a date to aggregate by, so `order_total` can become a
  metric. The line model has no time dimension, so its measures stay out.
  A quotient like `avg_order` can lose precision in MetricFlow and also
  stays out. Check `config.meta.pietto.omitted`. When exporting a path as
  a foreign entity, the exporter needs a single equality to the target's
  one-column primary key.

### Export one report at its original grain

Use Pietto 0.2.10 with the same project and model declarations as above.

To export a member directly, name its module, model and member. These
two examples give each order's share of all orders and the endpoints of
each order's line matches.

```sh
pietto export-cube --project examples/models --emission-contract contract.json \
    --module models.pietto --name orders --fixed-member order_share
pietto export-dbt --project examples/models --emission-contract contract.json \
    --module models.pietto --name orders --fixed-member lines \
    --prefix shop --output lines_dbt --data-tests
```

The same selectors work with either exporter. The ordinary semantic
models still list members that cannot be used as reusable metrics or
joins. The fixed report computes their rows in PostgreSQL.

| `--name` | `--fixed-member` | What one report row represents |
| --- | --- | --- |
| `customer` | `nation` | A customer and its nation key, null if absent |
| `orders` | `lines` | An order and both line key fields, with `matched_rows` zero when there is no line |
| `orders` | `order_month` | An order key and the first day of its month |
| `orders` | `avg_order` or `order_share` | The chosen calculation grouped by order key |
| `lineitem` | `line_key` | One distinct pair of order key and line number |
| `lineitem` | `line_quantity` or `revenue` | The chosen calculation at that same two-field grain |

Read [the generated request](spec/request-v1.md#generate-a-report-for-one-member)
in the report metadata. Each run selects one member. To compute the
average for a larger group or change the share denominator, use the
explicit report below. Adding order averages does not give a group average.

For a [SQLite Cube report](spec/cube-export-v1.md#sqlite-reports), copy
the SQLite binding and contract beside the same model declarations.

```bash
project=$(mktemp -d)
cp examples/models/{pietto.toml,types.pietto,models.pietto} "$project/"
cp examples/models/sqlite/{binding.pietto,contract.json} "$project/"
pietto export-cube --project "$project" --dialect sqlite --emission-contract contract.json \
    --module models.pietto --name orders --fixed-member order_month --lineage
```

Select both `orders_report.o_orderkey` and `orders_report.order_month`.
In the [sample rows](#check-the-numbers), orders 2 and 3 both give
`1995-02-01`. If you select only the month, Cube can combine them.
The exporter uses strings for all SQLite report columns, retaining
integer digits and the exact decimal and date text.

When a semantic layer omits a member, compile the calculation in Pietto
and publish its rows. These examples use the PostgreSQL binding from
the repository root. Choose a new output directory for each dbt package,
and another `--prefix` for each further one in the same dbt project.

```sh
pietto export-dbt --project examples/models --emission-contract contract.json \
    --prefix shop --output orders_dbt --model-checks --data-tests --lineage \
    --request examples/models/request_orders_report.json
pietto export-cube --project examples/models --emission-contract contract.json \
    --lineage --request examples/models/request_orders_report.json
```

The [orders request](../examples/models/request_orders_report.json) groups
by `customer.nation.n_name` and `lines.l_shipmode`. In dbt, query
`shop_orders_report`. In Cube, select all five dimensions of
`orders_report`, including `nation` and `mode`. Each row has
`avg_order`, `order_share` and the corresponding line quantity. The share
uses the total of **all orders** in the request, including orders without
lines. With the sample rows above, the AIR share is 100/200, and the RAIL
share is 150/200. Adding those shares counts order 1 twice.

For the [line request](../examples/models/request_lineitem_report.json),
use the same commands with `request_lineitem_report.json` and a fresh dbt
output directory. Read `shop_lineitem_report` or `lineitem_report` at the
two-column grain `l_orderkey`, `l_linenumber`. This keeps both fields of
`line_key`, the quantity and the exact revenue. With `--data-tests`, the
dbt package includes a source test of the composite key.

The [dbt SQL model](spec/dbt-export-v1.md#fixed-reports) retains the
verified decimal types. The [Cube report](spec/cube-export-v1.md#fixed-reports)
exposes decimals and big integers as text to preserve all digits. Both
carry the request's branch and overlap information. To change the grain
or the denominator, edit the request and export it again. Filtering a
report afterwards only selects among its existing rows.

## When a report is refused

- A [plain aggregate](language.md#aggregates-beside-a-model) reads query
  rows. In `by_ship_mode`, replacing the measure with
  `sum(o_totalprice)` could charge order 1 twice for AIR. Even `count()`
  could mean orders or lines. The project refuses the repetition
  (`PIE-S2333`). Read `order_total` or `order_count` instead. The
  [editor](editor-lsp.md#quick-fixes) can offer a replacement when it
  finds one matching measure.
- Without a key to distinguish orders, Pietto cannot tell two orders
  with the same price apart (`PIE-S2907`). Declare a non-null key only
  if it holds for every source with that shape. The
  [execution routes](execution.md#premise-verification) require evidence for
  that key by default. With `verify="data"` they can also check the rows.
  With `verify="trust"` you take responsibility for the key. A duplicate
  customer key can then double the totals for France. A VERIFIED document
  alone proves nothing about the data.
- A [plan with several parts](language.md#measures-of-several-relations-in-one-query)
  needs each part to compile. For example, MySQL can read an `intersect`
  or `except` without a `Float` only once. A second read can block the plan. Use the
  [target limits](spec/support-matrix-v1.md#features-by-target) and the
  blocker on the failing read. For a plan with several parts or
  a total, use `save`. [Recovery](execution.md#known-limitations) refuses it
  because no recovery token has been qualified for the joined groups.

Models, the catalog, requests and the two exports are
[alpha](spec/compatibility-policy-v1.md#alpha-surfaces).
