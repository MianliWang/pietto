# What a three-query patch comparison establishes

The accepted versions stay [PostgreSQL 18.7 and MySQL
8.4.13](../spec/support-matrix-v1.md#targets-and-accepted-releases).
Keep the contract and connection checks. Six exact statements passed a
small comparison on 28 December 2026. This experiment grants no permission
to connect, relax a version check or run a wider family of queries.

## Finite candidate list

Use the PostgreSQL or MySQL [payment example](../payments/README.md)
with its unmodified two-column shape and contract. For each target, compile
three versions of one query over `payments` with these projections.

| Projection | Expected labels | Expected row for input `(i, v)` |
| --- | --- | --- |
| `customer_id, amount_cents` | `customer_id`, `amount_cents` | `(i, v)` |
| `amount_cents` | `amount_cents` | `(v,)` |
| `amount_cents, account = customer_id` | `amount_cents`, `account` | `(v, i)` |

The test admitted just the three exact SQL byte strings per dialect. It
constructed the expected text from the table above, independently of the
compiler. For PostgreSQL the first SQL string was

```sql
SELECT "s0"."customer_id" AS "customer_id", "s0"."amount_cents" AS "amount_cents" FROM "app"."payments" AS "s0"
```

For MySQL it was

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `s0`.`customer_id` AS `customer_id`, `s0`.`amount_cents` AS `amount_cents` FROM `app`.`payments` AS `s0`
```

For the other two, replace only the projection with the quoted
`s0`-qualified columns and explicit `AS` labels above. No normalization
or SQL prefix match was allowed. Adding a filter, a `DISTINCT`, an order
or a count produced different bytes and each was excluded before execution.
Separately, naming the old release in each of the six contracts returned
`PIE-B1003` with `target_release_mismatch` and no SQL.

## Evidence and reproduction

The development harness used the image digests of
[the current pins](../../tests/phase66_target_pins.json) and the same file at
`v0.2.7`. It checked the reported server version, used the test manager
to prepare one physical table `app.payments(customer_id BIGINT NOT NULL,
amount_cents BIGINT NULL)`, and used a separate SELECT-only identity to read
it. It compared the exact same SQL for the two versions within each family
outside Pietto execution. Each run owned one disposable server and cleaned
it up. The drivers were psycopg 3.3.10 and mysql-connector-python 26.10.0.

| Server | Image digest suffix | Statements × data sets | Rows compared | Differences |
| --- | --- | ---: | ---: | ---: |
| PostgreSQL 18.6 | `a3ed4ca303717521` | 3 × 5 | 12,402 | 0 |
| PostgreSQL 18.7 | `13b5f50ac48cf774` | 3 × 5 | 12,402 | 0 |
| MySQL 8.4.12 | `b6561bf5b41885be` | 3 × 5 | 12,402 | 0 |
| MySQL 8.4.13 (image 8.4.13.1) | `e4f50c326f1ff55c` | 3 × 5 | 12,402 | 0 |

For each load, start with an empty table. Generate these five input bags
independently, using Python integer arithmetic.

```python
edge = [-(2**63), 2**63 - 1, -1, 0, 1]
loads = [
    [],
    [(0, None)],
    [(1, 0)] * 3 + [(2, None)] * 2 + [(2, 0), (2, -1)],
    [(i, v) for i in edge for v in [*edge, None]],
    [(i % 79 - i % 7, None if i % 11 == 0 else i % 13 - 6) for i in range(4096)],
]
```

Check the labels in order. Check every value is an integer or `None`.
Compare `collections.Counter` of fetched tuples with the corresponding
projection of the input bag. There is no order promise. This caught no
discrepancies across 60 results and 49,608 rows.

## Why the runtime keeps the version gate

The two integer columns, base table, session settings and statement text
were controlled. In a deployment even a single relation name can denote a
view with joins or repeated reads. Views, policies, rewritten queries,
binds, other types, driver paths and optimizer settings fall outside this
test. The sample also says nothing about defects in a more complex plan.
Do not infer eligibility from a SQL spelling, a source pattern, user
statistics or a successful compile. A future proposal would need a
verified plan and object boundary, evidence for every admitted environment,
and the [release qualification process](../spec/compatibility-policy-v1.md#target-releases-and-pins).
