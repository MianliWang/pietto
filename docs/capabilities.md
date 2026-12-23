# Capabilities by mode and target

Use this guide to see what **Pietto 0.2.7** can check and emit. For the
builds, interpreters and execution routes covered by tests, use the
[support matrix](spec/support-matrix-v1.md). The [language reference](language.md)
and each target's contract give the full rules. These tables describe
examples. Combining two supported forms can require additional evidence.

## Choose an entry point

| Task | Command | Scope |
| --- | --- | --- |
| Check Pietto source | `check FILE` or `check --project ROOT` | Checks the file or project before target SQL generation. |
| Generate query SQL for one file | `emit-sql FILE --dialect DIALECT` | [PostgreSQL and MySQL](#postgresql-and-mysql) or [SQLite](#sqlite-single-files). DuckDB requires a project. |
| Generate project SQL | [`emit-sql --project ROOT`](project-package.md#project-sql-emission) | All four targets with a matching emission contract. Use the [Python compile API](spec/python-compile-api-v1.md) for the same documents. |
| Check one query against a contract | [`capabilities --project ROOT`](spec/capability-report-v1.md) | All four targets in explicit-module projects (`schema_version = 2`). The 0.2.7 wheel supports PostgreSQL and MySQL for this command. |
| Review a change | [`emit-change`](spec/cli-json-v1.md#emit-change) | One named change in one file or project module. All four dialects, including DuckDB for a single file. |
| Run a project query | [`compile_query` and `execute`](execution.md) | PostgreSQL or MySQL connections, [DuckDB over Arrow](#duckdb-local-path), or [SQLite over a checked file](#sqlite-projects). |

Each physical source specifies its database family. A single file rejects
a different family's source at emission with PIE-B1000. A `duckdb.arrow`
source in a single file fails checking with PIE-S2306. Project emission
reports PIE-B1001 `source_family_mismatch` for a source of another
family. A contract for the wrong dialect gives `emission_contract_schema`.
For signed BIGINT, NUMERIC, precision, scale and overflow, see
[choosing numeric types](numeric-types.md).

### Compare the same file in two modes

The [example projects](../examples/README.md) each have a `main.pietto`.
The first two commands below take that module as a standalone file.
Use `--format json` to see the error codes and pass the listed
`--dialect` to each `emit-sql` command.
The project columns use the example's query and contract, first with
preserved literals, then with `--literal-policy bind-safe`. Each cell
starts with the exit code. These results apply to the named queries.

| Query | Dialect | `check FILE` | `emit-sql FILE` | `emit-sql --project` | Project with `bind-safe` |
| --- | --- | --- | --- | --- | --- |
| `order_totals` | `postgres` | 0 OK | 0 OK | 0 VERIFIED | 0 VERIFIED |
| `balances` | `mysql` | 0 OK | 0 OK | 0 VERIFIED | 0 VERIFIED |
| `wait_summary` | `duckdb` | 1 PIE-S2306 | 2 `unsupported_dialect` | 0 VERIFIED | 1 PIE-B1003 |
| `event_calendar` | `sqlite` | 0 OK | 1 PIE-B1000 | 0 VERIFIED | 1 PIE-B1003 |

The SQLite calendar query uses `date_of`, which needs project mode on
SQLite. DuckDB requires project mode for any query SQL. Both local targets
refuse `bind-safe` with `literal_policy_not_admitted`.
Use [declared query parameters](execution.md#parameters) for values
that change between runs. The PostgreSQL and MySQL examples have no
replaceable literals, so even with `bind-safe` their slot lists are empty.

### Check a query against its target

From the repository root, try the [MySQL example](../examples/projects/mysql/main.pietto).

```bash
pietto capabilities --project examples/projects/mysql --module main.pietto \
  --kind query --name balances --dialect mysql --emission-contract contract.json
```

The [JSON report](spec/capability-report-v1.md) gives `check.ok` and
`sql_emission.status` separately. The running balance checks and emits
VERIFIED SQL. To try a self-join, copy the example project and append this
query to its `main.pietto`. Point `--project` to the copy and use
`--name pairs`.

```text
query pairs:
    from entries
    let r = entries
    full join r on entries.seq == r.seq
    select:
        first_seq = entries.seq
        second_seq = r.seq
```

The equality join also emits VERIFIED SQL. Replace `==` with `<` and
`check.ok` stays true, but MySQL emission is BLOCKED with PIE-B1003
`full_join_not_admitted` (exit 1). The command uses preserved
literals and no rewrites. Execution and result reading remain `unknown`
even for a VERIFIED result. The report does not connect to the database.

### Changes and recursive relations

- A [change block](language.md#change-blocks) can create, alter or drop a
  table and insert, update or delete rows. Use `emit-change FILE --name NAME
  --dialect DIALECT` or replace FILE with `--project ROOT --module PATH`.
  The [report](spec/cli-json-v1.md#emit-change) includes literal values,
  external table names and review warnings. A successful report still has
  `catalog: not_read`, `binding: unknown` on each statement and
  `execution: not_run`. Check the actual schema and the rows a predicate
  can affect before using the SQL. No Pietto command applies a change.
  A checked file containing only changes has no query SQL to emit.
  `emit-sql` can exit 0 with empty text or an empty JSON `artifacts` list.
- A [check block](language.md#data-rules) declares a data rule in a single
  file or a project module. `check` and `check --project` check it in both
  modes, for every target, and every other command that checks the file or
  project refuses an invalid one as `check` does; no command emits its SQL or
  runs it, and a file whose only declarations are checks has no query SQL to
  emit.
- For a [literal graph](../examples/queries/reachable.pietto),
  `recursive union distinct` emits each reachable vertex once.
  `recursive union all limit N` preserves repeated paths and their depth.
  Use a PostgreSQL single file or an explicit-module project on any target.
  The compiler expands a literal graph into typed VALUES. The maximum
  depth for ALL is 256, with at most 1,000 expanded rows per graph.
- For [source-backed walks](language.md#recursive-relation-lets), use an
  explicit-module PostgreSQL, MySQL or DuckDB project with one anchor
  column and two edge columns. Only `union all limit N` with N from 0 to 8
  is admitted. The joins and UNION ALL bound the depth. The number of
  matching rows depends on the data. SQLite project emission blocks this
  form. General recursive functions are outside the language.

### Packages, rewrites and exports

| Task | Boundary |
| --- | --- |
| [Fetch pinned dependencies](project-package.md#fetching-dependencies) | `pietto fetch` places absent dependencies of a schema 4 package-root project from local streams or HTTPS. Only `--sources` consults manifest locations. HTTPS needs `--ca-file`. Review locations before use. Each dependency has a pin in its manifest. |
| [Rewrite eligible SQL](language.md#rewrite-rules) | PostgreSQL project emission only. The opt-in `--rewrite-rules v1` covers guarded NOT EXISTS reads and removal of redundant DISTINCT after proof. The default is `off`. |
| [Export Cube YAML](spec/cube-export-v1.md) | `export-cube` writes a PostgreSQL model to stdout. Map every source field in declaration order, even with `--kind source`. Use `--time-dimensions` for calendar grouping. |
| [Export dbt models](spec/dbt-export-v1.md) | `export-dbt` writes selected VERIFIED PostgreSQL tables and queries to a new package directory. Add `--model-checks` for dependencies and column tests. Run dbt separately. |
| [Draft and check contracts offline](spec/contract-snapshot-v1.md) | `pietto contract snapshot-query` prints a read-only catalog query that you run with your own client; `pietto contract draft` drafts an emission contract from its result, listing each promise for review, and `pietto contract check` reports drift. Pietto never connects. |
| [Review legacy SQL](../tools/pietto-review/README.md) | Separately built tools include [schema drafts](../tools/pietto-review/DRAFT.md), SQL migration and a local MCP server. The installed `pietto migrate` command takes Pietto source. |

### Reading the tables

- **yes** means that the example checks and emits SQL. A project with
  the required contract produces a VERIFIED artifact.
- **check CODE** means checking failed before emission.
- **refused CODE** means the single file checks but emission fails.
- **BLOCKED CODE** gives a project emission blocker after checking succeeds.

## PostgreSQL and MySQL

The project columns describe explicit-module projects. For the root
package and dependency boundaries see [package roots](#package-roots).
Target-specific spelling and result differences are listed in
[feature support by target](language.md#feature-support-by-target).

### Expressions and types

| Feature | Single file, PostgreSQL | Single file, MySQL | Project, PostgreSQL | Project, MySQL | Stated in |
| --- | --- | --- | --- | --- | --- |
| `where`, `let` values, `select`, `order by`, `limit` | yes | yes | yes | yes. Signed `Int` arithmetic, unary minus and `abs` may fail with SQLSTATE 22003 on overflow. An entirely out-of-range expression stays BLOCKED PIE-B1002 | [0.1.7](release-notes-archive.md#nested-results-and-project-emission-public-alpha-release-notes--017), [0.1.12](release-notes-archive.md#mysql-project-checked-int-arithmetic-and-sumint) |
| `matches(text, pattern)` | yes, `~` | yes, `REGEXP_LIKE` | yes, `~` | yes, `REGEXP_LIKE` | [Expressions](language.md#expressions) |
| Read a `Bytes` field, test for NULL, compare two byte fields with `==` or `!=` | yes | yes | yes, `pg_bytea` | yes, `my_blob` or bounded `my_varbinary` | [Storage](project-package.md#emission-contract-values) |
| Read a `Json` field or test for SQL NULL | yes | yes | yes, `pg_json` or `pg_jsonb` | yes, `my_json` | [Storage](project-package.md#emission-contract-values) |
| `Float` arithmetic and sign on a field (`price * 2.0`, `-price`) | yes | yes | yes | Bounded forms over DOUBLE fields, including some joins, counts, computed keys and parameters. Unsupported combinations can give PIE-B1003 `float_operand_not_admitted` or `sign_operand_type_mismatch`. | [Float arithmetic](language.md#mysql-float-arithmetic-cell), [additional MySQL forms](language.md#mysql-float-wider-cells) |
| `+`, `-`, `*` of two `Float` literals (`1.5 * 2.0`) | yes | yes | yes; a result outside binary64, or a product of two non-zero literals that rounds to zero, BLOCKED PIE-B1002 `float_result_out_of_range` | as PostgreSQL | [Float values](language.md#float-values), [0.2.2](release-notes-archive.md#a-float-literal-product-that-rounds-to-zero-is-refused) |

A simple one-source project can order by a selected `Int` field with a
sign or one operation, such as `order by -amount, id` or
`order by amount + 1, id`. A unique output name for that calculation
can be a whole key. See [Sources and relations](language.md#sources-and-relations).

### Aggregates and arithmetic

| Feature | Single file, PostgreSQL | Single file, MySQL | Project, PostgreSQL | Project, MySQL | Stated in |
| --- | --- | --- | --- | --- | --- |
| `group by`, `having`, `count`, `min`, `max`, `avg` | yes | yes, but an `avg` of a `Decimal` of more than 46 digits with `group by`, or of more than 61 without it, refused PIE-B1000, as MySQL may clamp it | yes | yes | [Aggregates](language.md#aggregates-and-grouping) |
| Scalar calls or arithmetic over direct aggregates (`coalesce(sum(qty), 0)` with nullable `Int` qty) | yes | yes | yes, with existing carrier proofs | yes, such as `coalesce(max(qty), 0)`, where MySQL admits each aggregate and scalar by itself; the example is BLOCKED PIE-B1004 `sum_range_proof_missing`, as its direct `sum` is | [0.1.11](release-notes-archive.md#scalars-around-aggregate-results) |
| A computed `let` GROUP BY key selected by the same binding beside `count()` | yes | yes | yes | yes | [0.1.11](release-notes-archive.md#computed-let-keys-in-single-file-grouping) |
| A `let` that renames a GROUP BY field, selected beside an aggregate (`let state = status`, `group by status`, `select state, n = count()`) | yes | yes | yes | yes, but BLOCKED with the cell's blocker beside the guarded `sum` of an `Int`, a `count` of E4B's cell or a `Float` key, where the field-spelled query emits | [Aggregates](language.md#aggregates-and-grouping) |
| Direct `sum(Decimal(p, s))` | yes | yes when `p <= 46`, else refused PIE-B1000, as MySQL may clamp the total | yes when `p + 19 <= 65`, with checked cast | sole whole-source sum with a single-field non-null `Int` unique key, `p <= 43`, `s <= 30`, result precision `p + 22` | [Summing money](numeric-types.md#summing-money) |
| `Decimal` arithmetic and sign with an `Int` or a `Decimal` of another scale (`money + id`, `money * 2`, `-money`) | yes | yes | yes, with a derived `numeric(p, s)` carrier | yes for direct fields, Int literals and eligible parameters. MySQL uses native widths up to 65 digits and 30 fractional digits (PIE-B1002 beyond them) | [Emission rules](project-package.md#emission-rules) |
| `Float % Float` | refused PIE-B1000 | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `float_remainder_not_admitted`, except over two `DOUBLE` fields as a whole SELECT item in the cell that [language](language.md) states | [0.1.11](release-notes-archive.md#project-expression-emission), [0.1.12](release-notes-archive.md#mysql-project-int--and-float-) |
| `Float /` (`ratio / 2.0`) | yes | yes | yes | yes for finite `DOUBLE` operands. An operand that reads a header parameter, a bind-safe `?` or another relation, and quotients nested three deep are BLOCKED PIE-B1003 until a `let` names them, or, for a `scalar`, `exists` or `in` read of a relation, a column of an earlier query, or, for the `on` of a JOIN, a table that the JOIN reads (a `let` block of the query for a header parameter). A `Float` `+`, `-` or `*` around or beside a quotient is BLOCKED PIE-B1003. Both targets fail on a zero divisor | [`Float` division](language.md#float-division) |
| `Int / Int`, `Int % Int` | yes | yes | yes | yes for signed values with established physical bounds. A `?` that can hide a NULL in an operand or a failure of a divisor is BLOCKED PIE-B1003 `binary_operator_not_admitted`, and an operand that reads a relation with a `limit`, or another that picks among tied rows, `relation_read_limit_exceeded`. In both modes both targets fail on a zero divisor under a non-NULL dividend | [`Int` division](language.md#int-division) |
| `sum` of an `Int` | yes, checked 64-bit result | yes, native SUM | yes, checked 64-bit result | Supports signed row expressions such as `sum(qty * 2)`. Each operation is checked. Direct fields require a guarded form. Others give PIE-B1004 `sum_range_proof_missing`. | [MySQL integer sums](language.md#mysql-project-sumint-forms), [aggregates](language.md#aggregates-and-grouping) |
| `sum(1 for o in group if t)` | yes | yes | yes | yes for a `Bool` predicate that reads a field | [0.1.10](release-notes-archive.md#aggregates-cross-module-reuse-and-editor-tools-public-alpha-release-notes--0110), [projects](release-notes-archive.md#conditional-count-and-sum-in-projects), [0.1.12](release-notes-archive.md#conditional-counts-and-tests-of-a-group-in-three-mysql-project-forms) |
| `sum(o.f for o in group if t)` | yes | refused PIE-B1000 | yes | A filtered integer sum needs a supported predicate and guarded SUM. Otherwise BLOCKED PIE-B1004 `sum_range_proof_missing`. | [MySQL conditional sums](language.md#mysql-project-sumint-forms) |
| `stddev`, `variance`, `pvariance`, `pstdev` of a `Float` | yes | yes | yes | yes for direct finite DOUBLE fields, including filtered and grouped queries | [Aggregates](language.md#aggregates-and-grouping) |
| `variance`, `pvariance`, `pstdev` of an `Int` | yes | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `variance_int_not_admitted` (`pvariance_`, `pstdev_` alike) | [0.1.10](release-notes-archive.md#variance-pvariance-and-pstdev-aggregates) |
| `stddev` of an `Int` | yes | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `stddev_int_not_admitted` | [0.1.11](release-notes-archive.md#known-limitations-of-0111) |
| `sum`, `avg` of a `Float`, also over a window | yes | yes | yes | yes; an argument with `Float` arithmetic where that arithmetic is admitted | [Float totals](language.md#float-totals): a total outside binary64 fails the statement |
| `count_distinct` of a `Float` | yes | yes | yes | yes for one finite DOUBLE field | [0.1.11](release-notes-archive.md#known-limitations-of-0111), [0.1.12](release-notes-archive.md#float-group-by-keys-in-mysql-projects) |
| `count_distinct(a, b, ...)` | yes | yes | yes | yes for direct signed `Int`, `Bool` and binary-collated NO PAD `Text` fields of `VARCHAR` or `CHAR` columns | [0.1.10](release-notes-archive.md#distinct-count-of-several-columns-count_distincta-b-), [0.1.12](release-notes-archive.md#distinct-counts-of-several-columns-in-eleven-mysql-project-forms) |
| `any(t for o in group)`, `all(t for o in group)` | yes | yes | yes | yes for a `Bool` predicate that reads a field | [0.1.10](release-notes-archive.md#the-test-of-a-group-any-and-all-over-group), [0.1.12](release-notes-archive.md#conditional-counts-and-tests-of-a-group-in-three-mysql-project-forms) |
| `first(x, order by k, id)`, `last(...)` | yes | refused PIE-B1000 | yes | yes for a nullable `Int` (BIGINT), `Float` (DOUBLE), `Text` (VARCHAR(32) or VARCHAR(64)) or `Decimal` (DECIMAL(65,30)) value in the forms that [Aggregates](language.md#aggregates-and-grouping) lists; otherwise BLOCKED PIE-B1003 `first_last_not_admitted` | [0.1.10](release-notes-archive.md#first-and-last-aggregates-arg_max-and-arg_min), [0.1.12](release-notes-archive.md#mysql-project-first-and-last) |
| `string_agg(name, ",", order by name)` | yes | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `aggregate_function_not_admitted` | [Aggregates](language.md#aggregates-and-grouping), [0.1.10](release-notes-archive.md#mysql-catch-up-in-projects) |
| `min`, `max` of a `Timestamp` or `Date` | yes | yes | yes | yes | [0.1.10](release-notes-archive.md#mysql-catch-up-in-projects) |

#### Ordered strings after a JOIN

In a project, `names = string_agg(o.name, ",", order by o.id)` needs a
Text value, a Text separator and an ordering key. A non-Text separator
or a bare `None` gives PIE-S2104. An unknown separator and an unknown
key each have their own location. SQL generation depends on the target.

| Project target | What the compiler can emit for an otherwise supported JOIN |
| --- | --- |
| PostgreSQL | Literal or Text expression as separator. Repeated ordering keys retain their directions. |
| MySQL | PIE-B1003. Pietto does not substitute a length-limited concatenation. |
| [SQLite](spec/sqlite-project-v1.md#admission) | A direct Text field, literal separator and supported direct ordering fields. |
| [DuckDB](spec/duckdb-arrow-route-v1.md#multiple-stages) | A literal separator on the multi-stage route. A direct one-stage JOIN aggregate gets PIE-B1003. |

Wrapping the aggregate in a scalar call has separate target checks. For
example, PostgreSQL can emit the aggregate but refuse `lower` around it
with PIE-B1004 if the compiler cannot establish a text result bound.

### Windows, joins and scalar calls

| Feature | Single file, PostgreSQL | Single file, MySQL | Project, PostgreSQL | Project, MySQL | Stated in |
| --- | --- | --- | --- | --- | --- |
| Ranking and navigation windows (`row_number`, `lag`) | yes | yes | yes | yes, including a `Bool` value, an `Int` that another relation computes, and a static `Text` default for `lag` or `lead` when both the `VARCHAR` or `CHAR` length and the default's UTF-8 byte count are at most 512 | [Windows](language.md#windows), [emission rules](project-package.md#emission-rules) |
| A `Float` window key (`partition by price`, `order by price`) | yes | yes | yes | BLOCKED PIE-B1002 `window_partition_key_not_admitted` (`window_order_key_not_admitted` for `order by`) | [0.1.11](release-notes-archive.md#float-arithmetic-and-float-keys-in-postgresql-projects) |
| `string_agg(..., order by` a `Float` `)` | yes | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `aggregate_function_not_admitted` | [0.1.11](release-notes-archive.md#float-arithmetic-and-float-keys-in-postgresql-projects) |
| A `Float` key of `group by` (`group by: price`) | yes | yes | yes | yes in the qualified one-source forms of [Float values](language.md#float-values), of one to three keys, and as a computed `let` key in [E4B's cells](language.md#mysql-float-wider-cells); every other form BLOCKED PIE-B1003 `group_key_type_not_admitted` | [0.1.12](release-notes-archive.md#float-group-by-keys-in-mysql-projects) |
| `group by` a `percent_rank` or `cume_dist` result of another table | yes | yes | yes | BLOCKED PIE-B1003 `group_key_type_not_admitted` | [0.1.11](release-notes-archive.md#float-arithmetic-and-float-keys-in-postgresql-projects) |
| Aggregate windows (`sum`, `count`, `avg`, `min`, `max`) | yes | yes, but `sum` of a `Decimal` of more than 46 digits and `avg` of one of more than 61 refused PIE-B1000 | Counts, numeric extrema, integer and float sums and averages, and a Decimal sum if `p + 19 <= 65`. A `count()` without a partition or order key stays BLOCKED PIE-B1004 `window_key_missing`. | Counts and extrema take admitted direct fields. A `Text`, `Bool` or `UUID` field can be counted. Integer sums check the signed 64-bit result. Integer averages convert inputs to DOUBLE. `Float` sums and averages are emitted. | [Windows](language.md#windows), [numeric types](numeric-types.md) |
| A `groups` frame | yes | yes without an offset, as the `RANGE` frame of its bounds; refused PIE-B1000 with one | yes | yes without an offset, as the `RANGE` frame of its bounds; BLOCKED PIE-B1003 `window_frame_groups_not_admitted` with one | [Windows](language.md#windows) |
| `first_value`, `last_value`, `nth_value` with `exclude ties` over a `rows` frame without the current row | refused PIE-B1000 where PostgreSQL 18.6 can misread it | refused PIE-B1000, as every `exclude` but `no others` | BLOCKED PIE-B1003 where PostgreSQL 18.6 can misread it, such as `window_first_value_exclude_ties_not_admitted` | BLOCKED PIE-B1003 `window_frame_exclusion_not_admitted` | [Windows](language.md#windows) |
| `qualify` | yes | yes | yes | yes | [0.1.6](release-notes-archive.md#corrections-and-mysql-parity-public-alpha-release-notes--016) |
| INNER, LEFT, RIGHT and CROSS JOIN | yes | yes | yes | yes | [0.1.5](release-notes-archive.md#modern-syntax-public-alpha-release-notes--015), [0.1.6](release-notes-archive.md#corrections-and-mysql-parity-public-alpha-release-notes--016) |
| FULL JOIN on `Int` keys, of two widths too | yes | yes, as a derived table; each branch reads a copy of a relation that MySQL stores, such as a grouped, DISTINCT or windowed one; a third read, or two of one that picks among tied rows, such as one with a `limit`, refused PIE-B1000 | yes | yes for direct cross-input equalities combined with `and`; each branch reads a copy of such a relation, a set or `values`; a third read, or two of an `intersect` or `except`, of one whose SQL holds a parameter or of one that picks among tied rows, BLOCKED PIE-B1003 `relation_read_limit_exceeded`, or `outer_relation_read_limit_exceeded` or `outer_join_chain_read_limit_exceeded` for a relation with only Pietto's LIMIT | [MySQL project FULL JOIN](language.md#mysql-project-full-join), [read twice](language.md#mysql-relations-that-a-statement-reads-twice) |
| FULL JOIN on a `Float` equality | refused PIE-B1000 | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `comparison_types_not_admitted` | [0.1.11](release-notes-archive.md#float-arithmetic-and-float-keys-in-postgresql-projects) |
| `==`, `!=` or `same_value` of two `Float` fields (`r = f1 == f2`, `inner join i on i.v == o.v`) | yes | yes | yes | yes in the qualified same-row, INNER and LEFT JOIN and `not any(...)` forms of [Float values](language.md#float-values), the JOIN forms also with the whole SELECT items of `Float` arithmetic of [E4B's cells](language.md#mysql-float-wider-cells), and `same_value` in the null-safe JOIN statements of [Expressions](language.md#expressions); another `same_value` in a JOIN `on` BLOCKED PIE-B1003 `join_on_expression_not_admitted`; every other form, `any(...)` and every other `not any(...)` included, BLOCKED PIE-B1003 `comparison_types_not_admitted` | [0.1.12](release-notes-archive.md#float-equality-of-two-row-reads-in-mysql-projects), [0.1.12](release-notes-archive.md#float-not-exists-in-mysql-projects), [0.2.1](release-notes-archive.md#mysql-float-in-a-null-safe-project-join-on) |
| `same_value` in a JOIN `on` | yes except FULL JOIN, refused PIE-B1000 | as PostgreSQL | yes for the supported null-safe comparisons, including Float. Otherwise BLOCKED PIE-B1003 `join_on_expression_not_admitted`. | Supported for eligible joins. FULL JOIN needs direct `==` instead. | [Expressions](language.md#expressions), [MySQL FULL JOIN](language.md#mysql-project-full-join) |
| `where any(...)`, `where not any(...)` | yes | yes | yes | yes | [0.1.5](release-notes-archive.md#modern-syntax-public-alpha-release-notes--015) |
| Aggregates over JOIN rows without fan-out | yes | yes | yes | yes within the [MySQL integer sum rules](language.md#mysql-project-sumint-forms) and the limits of the aggregate | [Aggregates](language.md#aggregates-and-grouping) |
| A conditional (also a `def` that inlines to one), `in`, chained comparison, cast or scalar call in a query with a JOIN (its `on`, WHERE, `let`, `qualify` or a SELECT item), in a query a JOIN reads, or in a query that reads JOIN rows, a group's test (`sum(1 for x in group if x.p in (1, 2))`) included | yes | yes | yes, but `same_value` in an `on` (the row above), and none in the `on` of a FULL JOIN | as PostgreSQL, subject to the MySQL operand and result rules | [0.1.11](release-notes-archive.md#scalar-forms-beside-a-join-in-postgresql-projects), [0.1.12](release-notes-archive.md#conditionals-beside-a-join-and-calls-in-aggregate-arguments-in-four-mysql-project-forms) |
| A scalar call in an aggregate argument over JOIN rows (`count(lower(r.label))`) | yes | yes | yes | yes, with the same target checks as an argument over a single source | [0.1.11](release-notes-archive.md#scalar-forms-beside-a-join-in-postgresql-projects), [0.1.12](release-notes-archive.md#conditionals-beside-a-join-and-calls-in-aggregate-arguments-in-four-mysql-project-forms) |
| A conditional, `max(a, b)`, `min(a, b)`, `coalesce` or `nullif` of `Date` values | yes | yes | yes | yes | [Expressions](language.md#expressions) |
| A `Date` or `Timestamp` beside a `Text` literal (`born >= "2024-03-01"`, a chain, `in`, `same_value`), or beside the other of the two; a `Date` in an `in` list or a relation read | yes | yes | yes, where the literal writes its value in full; otherwise BLOCKED PIE-B1003 `comparison_types_not_admitted`, `between_types_not_admitted` or `membership_types_not_admitted` | as PostgreSQL | [Expressions](language.md#date-and-timestamp-literals) |
| `lpad(s, width, fill)` | yes | yes; a result past the server's packet fails | yes; with a width that can leave 32 bits, a result above 268,435,454 characters fails with PIE-R3003 `lpad_result_limit_exceeded` | as a PostgreSQL project with a width proven in 32 bits; a result past the server's packet fails with PIE-R3003 `lpad_result_limit_exceeded` | [Expressions](language.md#expressions) |
| `now()`, `date_of(now())` | yes | yes | yes | yes in SELECT and WHERE, subject to the same checks on the surrounding expressions | [Expressions](language.md#expressions) |
| `add_months`, `date_trunc` | yes | yes | yes | yes for a `Date` with an integer month offset, or a static truncation unit with a `Date` or `Timestamp`. A shifted date outside 1000-01-01 to 9999-12-31 fails with PIE-R3003 `date_out_of_range`, in every column | [Expressions](language.md#expressions) |
| `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week`, `second`, `microsecond`, `months_between`, `add_months` of a `Timestamp`, `date_trunc` to a `quarter`, `week` or `second` | check only; refused PIE-B1000 | check only; refused PIE-B1000 | check only; BLOCKED PIE-B1003 `call_signature_not_admitted`, a unit `date_trunc_unit_not_admitted`, an ORDER BY key `order_expression_not_admitted` | as PostgreSQL | [Expressions](language.md#expressions) |
| `concat` | yes | yes | common bounded text profile | common profile, total width at most 16,777,216 | [Expressions](language.md#expressions) |
| `round(money, 1)` on a Decimal or `round(ratio)` on a Float | yes | yes | yes | yes for Decimal with optional static digits from -30 through 30, and for a Float field, literal or computed value rounded to an integer | [Expressions](language.md#expressions) |
| `Text(x)` of an `Int` | yes | yes | yes | yes | [Expressions](language.md#expressions) |
| `replace(s, a, b)`, each a column or a literal | yes | yes | common bounded text profile | common profile, `s` times `b` at most 16,777,216 characters, else BLOCKED PIE-B1002 `text_replace_result_out_of_range` | [Expressions](language.md#expressions) |
| `Float` `+`, `-`, `*`, `/`, `%` and a sign over a `percent_rank` or `cume_dist` result of another table | yes | yes | yes | BLOCKED PIE-B1003 | [Projects](project-package.md#emission-rules) |
| `asof left join`, `asof inner join` | yes | yes; in a relation with a FULL JOIN refused PIE-B1000, but yes in the seven qualified files of [Backward asof JOIN](language.md#backward-asof-join) | yes | yes | [0.1.9](release-notes-archive.md#equality-nullability-and-asof-join-public-alpha-release-notes--019), [0.1.10](release-notes-archive.md#asof-join-on-mysql), [0.1.12](release-notes-archive.md#an-asof-join-beside-a-full-join-in-seven-mysql-single-files) |

### Relations, parameters and modules

| Feature | Single file, PostgreSQL | Single file, MySQL | Project, PostgreSQL | Project, MySQL | Stated in |
| --- | --- | --- | --- | --- | --- |
| `def` functions | yes | yes | yes | yes | [Inline functions](language.md#inline-functions-def) |
| A relationship parameter that takes the rows of a table or query | yes | yes | yes | yes | [0.1.10](release-notes-archive.md#relationships-take-table-and-query-rows) |
| `from` another table or query of the file or project | yes | yes | yes | yes | [Single files and projects](language.md#single-files-and-projects) |
| `select distinct` | yes for direct `Int`, `Bool`, `Text`, `Float`, `Date`, `Timestamp`, `Decimal` or `UUID` fields of one typed source, visible ORDER keys only | as PostgreSQL except `Float` (check PIE-S2334) | yes | yes. A `Float` requires a single finite DOUBLE column, otherwise BLOCKED PIE-B1003 `distinct_field_not_admitted` | [Single files and projects](language.md#single-files-and-projects) |
| `union all` and the other set operations | check PIE-S2334 | check PIE-S2334 | yes | yes, except `intersect` and `except` over a `Text` of more than 16,383 characters, BLOCKED PIE-B1003 `set_text_width_limit_exceeded`, and any of them over such a `Text` beside one that MySQL stores as a `VARCHAR`, a `VARCHAR` or `CHAR` column or a computed `Text` of at most 16,383 characters, BLOCKED PIE-B1002 `set_column_storage_mismatch` | [Single files and projects](language.md#single-files-and-projects) |
| Relation blocks (`let name:`) | yes for a closed FROM or VALUES body | check PIE-S2345 with a MySQL source, refused PIE-S2345 with no source | yes | yes | [Relation blocks](language.md#typed-values-and-local-relations-in-a-single-file) |
| Query header parameters of type `Bool`, `Int`, `Float` or `Text` (`query q(cutoff: Int):`) | check PIE-S2346 | check PIE-S2346 | yes | yes | [0.1.3](release-notes-archive.md#phase70-public-alpha-release-notes--013) |
| Query header parameters of type `Decimal(p, s)`, `Date`, `Timestamp` or `UUID` (`query q(start: Timestamp):`) | check PIE-S2346 | check PIE-S2346 | yes | yes only in a query that reads one source with no clause but WHERE, for direct SELECT items and comparisons with a direct field in that WHERE. Decimal scale must fit 30. A query with a JOIN, `let`, GROUP BY, ORDER BY or LIMIT, and other positions, are blocked with PIE-B1003 `parameter_type_not_admitted` | [Query header parameters](language.md#query-header-parameters-in-explicit-module-projects) |
| Top-level constants (`cutoff: Date = "2024-01-31"`) and `--set` | yes | yes | yes, also exported and imported | as PostgreSQL | [Top-level constants](language.md#top-level-constants) |
| Typed `values(...)` | yes, including zero rows | refused PIE-S2347 with no source, check PIE-S2347 with a MySQL source | yes | yes, including a verified statement with only VALUES inputs | [Typed VALUES](language.md#typed-values-and-local-relations-in-a-single-file) |
| `generate_series` | check PIE-S2352 | check PIE-S2352 | yes | BLOCKED PIE-B1003 `table_function_not_admitted` | [0.1.3](release-notes-archive.md#phase70-public-alpha-release-notes--013) |
| Relation reads `x in name`, `exists name`, `scalar name.f` | check PIE-S2350, PIE-S2349, PIE-S2348 | as PostgreSQL | yes | yes, except a `Float` `x in name` or `x not in name` in a WHERE whose `name` is a let with `capture` lines BLOCKED PIE-B1003 `membership_types_not_admitted` | [0.1.3](release-notes-archive.md#phase70-public-alpha-release-notes--013), [0.1.12](release-notes-archive.md#mysql-float-membership-in-a-let-with-capture-lines) |
| A `Float` literal list whose value and an option both read rows (`ratio not in (ratio)`) | yes | yes | yes | BLOCKED PIE-B1003 `membership_types_not_admitted`; yes when the value reads no row or no option does (`ratio in (0.0, -0.0)`) | [0.1.11](release-notes-archive.md#mysql-float-literal-list-membership-over-two-row-reads) |
| Nested results (`collect`, `unnest`) | check PIE-S2801 | check PIE-S2801 | yes | BLOCKED PIE-B1003 `collect_not_admitted`, and so is a relation that unnests it | [0.1.7](release-notes-archive.md#nested-results-and-project-emission-public-alpha-release-notes--017) |
| Lists of one row (`len(c.xs)`, `sum(o.f for o in c.xs)`, `any(t for o in c.xs)`) | check PIE-S2345 and PIE-S2351 at the relation `let` and its `capture` that build the rows, PIE-S2801 at the `collect` the list comes from, and PIE-S2334 at each `sum` or `any` over it | as PostgreSQL | yes | BLOCKED PIE-B1003 `collect_not_admitted` | [0.1.10](release-notes-archive.md#lists-of-one-row-len-sum-and-any-postgresql-projects) |
| Module `import` and `export` | each statement PIE-S2708 WARNING; a read of an imported source or relation PIE-S2301 | as PostgreSQL | yes | yes | [0.1.6](release-notes-archive.md#corrections-and-mysql-parity-public-alpha-release-notes--016) |
| `import def` and `import relationship` | each statement PIE-S2708 WARNING; a call of an imported def PIE-S2103, a read of an imported source PIE-S2301 | as PostgreSQL | yes | yes | [0.1.10](release-notes-archive.md#importing-a-def-or-relationship-from-another-module) |
| `--rewrite-rules v1` (`rewrite_rules="v1"`) | no such option: an unrecognized argument | as PostgreSQL | alpha: rule set `v1` writes each `not in` that its R1 proves as guarded NOT EXISTS reads and each DISTINCT over input that its R3 proves already distinct as a plain SELECT, and keeps every other form of the default compile; the text output gains `rewrite_rules: v1` | BLOCKED PIE-B1003 `rewrite_rules_not_admitted`, as on DuckDB and SQLite | [Rewrite rules](language.md#rewrite-rules) |

### Package roots

A [schema 4 project](project-package.md#compiling-a-package-root-project)
checks every package and selects statements from the root. Use `explain`
for its relation columns and `fmt` for its modules. Root queries can use
`compile_query` and `execute`. Bundles, saved results, jobs, relay and R2
refuse the package-root entry with PIE-R1004 `package_root_query_not_admitted`.
The bundle of a DuckDB or SQLite query is refused first, with
`bundle_dialect_not_admitted`.

A [legacy schema 1 project](project-package.md#schema-compatibility)
refuses JOIN and `any(...)` with PIE-S2334. Project SQL emission needs
schema 2 or 4. Single-file `explain` refuses a JOIN relation with PIE-I1000.

## SQLite single files

Use `pietto emit-sql FILE --dialect sqlite` for
[SQLite SQL](language.md#sqlite-single-files) as text or CLI JSON v1.
Checking a single file takes no dialect. The source connector still
determines which forms can pass checking.

| Feature | Single file, SQLite | Stated in |
| --- | --- | --- |
| A `sqlite.table("name")` source that names one bare table | yes | [SQLite single files](language.md#sqlite-single-files) |
| A closed relation block or typed VALUES | check PIE-S2345 or PIE-S2347 with a SQLite source, refused PIE-S2345 or PIE-S2347 with no source | [Relation blocks](language.md#typed-values-and-local-relations-in-a-single-file) |
| A `sqlite.table` string with a dot, or an empty string | check PIE-S2306 at the string | [SQLite single files](language.md#sqlite-single-files) |
| `where`, `select`, `order by`, `limit` over `Int`, `Text`, `Bool` and `Float` fields, with fields, unsigned literals, `==`, `!=`, `<`, `<=`, `>` and `>=` between two values of one type, `and`, `or`, `not`, `is None` and `is not None` | yes; a `Bool` literal is `1` or `0`, and every ascending key ends with `NULLS LAST` and every descending key with `NULLS FIRST` | [SQLite single files](language.md#sqlite-single-files) |
| Direct `Bytes` reads, NULL tests and `==` or `!=` on two `Bytes` fields | yes, using `BLOB` columns | [SQLite single files](language.md#sqlite-single-files) |
| `select distinct` on direct fields, inclusive ranges and `in` or `not in` lists of one type | yes, also for nullable fields | [SQLite single files](language.md#sqlite-single-files) |
| `group by` fields, `count`, `count_distinct` of an `Int`, `Text`, `Bool` or `Float` field, `min` and `max` of an `Int` or `Float` field or of a `let` that renames one, and `avg` of an `Int` field | yes; that `avg` is `AVG(CAST(x AS REAL))`, whose last bits, or more when values cancel, may differ from PostgreSQL's and MySQL's; `max(w)` after `let w = qty` writes ``MAX(`orders`.`qty`)``, which is not in `0.2.2` | [SQLite single files](language.md#sqlite-single-files) |
| `having` over selected `group by` keys and aggregates | yes; HAVING writes each key and aggregate, never an output name | [SQLite single files](language.md#sqlite-single-files) |
| A `let` that renames a `group by` field, selected beside `count()` | yes; the SQL of the query with the field in its place; a SQLite project passes `check --project` and is BLOCKED PIE-B1003 `query_shape_not_admitted` | [Aggregates](language.md#aggregates-and-grouping) |
| `min`, `max` of a `Text` or `Bool` field | check PIE-S2314 | [Aggregates](language.md#aggregates-and-grouping) |
| `sum` of an `Int` or `Float`, `avg` of a `Float`, a filtered `sum`, and `+`, `-` and `*` in the argument of an aggregate | yes; the `sum` of an `Int` is exact, or `integer overflow` where the total leaves signed 64 bits, and a `Float` one fails past the finite range | [SQLite single files](language.md#sqlite-single-files) |
| `sign(n)`, `Text(n)` and `Float(n)` over `Int`, unary `+` and `-`, `abs` | yes | [SQLite single files](language.md#sqlite-single-files) |
| `+`, `-` and `*` of two `Int` values; `+`, `-`, `*` and `/` where at least one of the two is a `Float` | yes; a result outside signed 64 bits, a `Float` overflow or underflow and a `Float` division by zero fail the statement, as on PostgreSQL | [SQLite single files](language.md#sqlite-single-files) |
| `/` of two `Int` values, `%`, and arithmetic over an aggregate, such as `sum(a) * 2` | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| An `Int` literal above 9223372036854775807 | check PIE-S2364 | [Expressions](language.md#expressions) |
| A comparison of an `Int` with a `Float` | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| Conditionals, `coalesce`, `nullif`, `same_value` | yes for one value type | [SQLite single files](language.md#sqlite-single-files) |
| `concat`, `trim`, `contains`, `starts_with`, `replace`, `len`, `substr` | yes with a literal search string for `replace` and a literal input for `len` and `substr` | [SQLite single files](language.md#sqlite-single-files) |
| `lower` and `upper` | yes, ASCII letters only | [SQLite single files](language.md#sqlite-single-files) |
| `ends_with` with a literal suffix, group `any` and `all`, filtered count and ordered `string_agg` | yes | [SQLite single files](language.md#sqlite-single-files) |
| Other function calls, relation `any(...)` reads, a standalone `None` literal (such as `n = None` in `select`) | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| `== None`, `!= None` | check PIE-S2105 | [Expressions](language.md#expressions) |
| INNER, LEFT, RIGHT, FULL and CROSS JOINs of up to 64 `sqlite.table` sources | yes; an `on` holds the expressions of a `where`, and that of a FULL JOIN only equalities of `Int` fields | [SQLite single files](language.md#sqlite-single-files) |
| Aggregates outside the rows above | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| A table or query that reads another, alone or in a JOIN; an asof JOIN; windows and `qualify` | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| A read of a `Decimal`, `Date`, `Timestamp` or `UUID` field | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| Every table and query of a file that declares a top-level constant | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |

## SQLite projects

A [SQLite project](spec/sqlite-project-v1.md#admission) can emit more forms
than a single file. Use `emit-sql --project ROOT --dialect sqlite` with
a contract for SQLite 3.53.1. The [calendar example](../examples/projects/sqlite/main.pietto)
reads a canonical timestamp. The [refusal table](spec/sqlite-project-v1.md#compile-refusals)
lists blocker codes and their locations.

| Feature | Project rule |
| --- | --- |
| Inputs | Use `sqlite.table`, supported projections and filters along a single path, also from a JOIN of sources (a staged JOIN), or [typed VALUES](spec/sqlite-project-v1.md#literal-relations-and-projected-inputs). A statement with only literal inputs has an empty contract source list. A query that reads a query that groups, deduplicates, orders, limits or computes a column, and a JOIN to a computed relation, give PIE-B1003 `query_shape_not_admitted`. |
| Existence tests | [`any(...)` and `not any(...)`](spec/sqlite-project-v1.md#existence-tests) over a `sqlite.table` source, in `where` or the `select` of a relation without grouping, also over JOINs, over projections and filters along a single path and nested, write `EXISTS` and `NOT EXISTS`. An `any(...)` over a table or query, in a `let` or in an earlier table or query gives PIE-B1003 `query_shape_not_admitted`; a `where any(...)` before a later JOIN gives `join_condition_not_admitted`. |
| JOINs | INNER, LEFT, RIGHT, FULL and CROSS. For `on`, combine direct comparisons of matching `Int`, `Text`, `Bool`, `Float`, `Date` or `Timestamp` fields with `and` or `or`, written out or as a relationship call, whose body the SQL writes. Inequalities and `same_value` are supported. CROSS has no condition. ASOF is blocked. |
| Columns and parameters | Read `Int`, `Text`, `Bool`, `Float`, `Bytes`, `Date`, `Timestamp` and `UUID`. All except Bytes have parameter forms. Decimal and Json fields give PIE-B1003 `field_type_not_admitted`. |
| Constants | Top-level constants, `--set`, and constants exported and imported, wherever the literal or a parameter of the type is admitted ([Constants in projects](language.md#constants-in-projects)). |
| Calendar and UUID | Use [civil dates and timestamps](spec/sqlite-project-v1.md#civil-dates-and-timestamps) with six fractional digits on timestamps, without a time zone. Compare them with each other, with parameters or with a `Text` literal that spells one value, which the SQL writes in full width; group, order, partition and join by them, order `first` and `last` by them, and take their `min`, `max`, `count`, `first` and `last`. `add_months`, `date_trunc`, `months_between` and the calendar parts other than `year`, `month`, `day`, `hour` and `minute` give PIE-B1003 `expression_not_admitted`, an ORDER BY key `order_key_not_admitted`. [UUIDs](spec/sqlite-project-v1.md#uuid-byte-order) are 16-byte network-order BLOBs. Read, bind, test for NULL, or compare with `==` and `!=`. |
| Text and binary | Project text excludes NUL. Equality uses BINARY collation. Text columns can feed `len`, `substr` and `replace`. Patterns and bounded padding follow the [text rules](spec/sqlite-project-v1.md#text-patterns-and-padding). Case conversion is ASCII only. Bytes admit direct reads, NULL tests and field equality or inequality. |
| Integer arithmetic | Every intermediate result must fit signed 64 bits, including `order by -amount` after selecting `amount` or `order by fee` after selecting `fee = amount + 1`. Division and remainder require a nonzero divisor. Missing bounds can give PIE-B1004 `int_arithmetic_range_proof_missing`. |
| Float arithmetic | `+`, `-`, `*` and `/` of two `Float` values, parameters included, in `select` and `where`, where `Float(n)` converts an `Int`. An aggregate argument takes `+`, `-` and `*` of `Float` fields and `Float` literals, without a parameter or a conversion. The SQL [checks each result](spec/sqlite-project-v1.md#checked-float-results): a value past the finite range, an underflow or a zero divisor fails the statement, as on PostgreSQL. A `Float` `%` gives PIE-B1003 `expression_not_admitted`. |
| Grouping | Direct DISTINCT keys use Int, Text, Bool or Float, `group by` keys also Date and Timestamp. Supported forms include compound distinct counts, filtered counts, ordered aggregates and integer percentiles. Integer sums require a [proof for all partial sums](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums) or give PIE-B1004 `sum_range_proof_missing`. The `sum` and `avg` of a `Float` are [checked](spec/sqlite-project-v1.md#checked-float-results) when they run. |
| Windows | Use one source or a supported JOIN, with inline or named windows. Partition and order keys can be Date or Timestamp fields. Supported forms include ranking, navigation and aggregate windows. A moving `Int` sum needs a proved finite ROWS frame, and the `sum` and `avg` of a `Float` a frame from `unbounded preceding` to `current row` or `unbounded following`. [`qualify`](spec/sqlite-project-v1.md#filtering-a-selected-window) compares a selected integer window result with a literal or parameter. |

The alpha [`sqlite_file` route](execution.md#sqlite-file-route) opens a
checked file read-only even for a query with only VALUES. Physical inputs
must be STRICT tables. The route checks declared fields before filtering
and declared keys for joined aggregations. It checks the supporting keys
for sum bounds or a unique order for `first` and `last`. Only a project
query can use this route. See [build identity](spec/support-matrix-v1.md#targets-and-accepted-releases)
for the distinct SQLite builds in the tests and the wheel.

## DuckDB local path

Use an explicit-module or package-root project, a DuckDB 2.0.1 contract
and `emit-sql --project ROOT --dialect duckdb`. The
[wait-time example](../examples/projects/duckdb/main.pietto) reads an
Arrow table. The SQL names temporary tables such as
`temp.main."pietto_arrow_0"` that the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md)
builds from caller inputs. A single file rejects `duckdb.arrow` with
PIE-S2306 and cannot use `emit-sql --dialect duckdb`.

For [multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages),
preserve literals and omit header parameters. Each stage must meet the
type, shape and size limits. A source read twice has two relational
identities, even when the same Arrow table supplies both reads.

| Feature | Project, DuckDB | Stated in |
| --- | --- | --- |
| A direct projection of `Int`, `Text`, `Bool` and `Float` fields | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Top-level constants, `--set`, and constants exported and imported | yes, wherever the literal or a parameter of the type is admitted | [Constants in projects](language.md#constants-in-projects) |
| `where` comparisons of a field with a literal or a query parameter of the same type, `Int`, `Text`, `Bool` or `Float`, joined by `and`, `or` and `not`, and `is None` tests on fields | yes, including optional parameters | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| `select distinct` on admitted result columns | yes, with order keys restricted to selected values | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A comparison of same-type fields (`amount > id`), a bare `Bool` field (`where ok`), an inclusive range (`1 <= id <= ceiling`), `in` or `not in` with a list | yes, including empty lists and SQL NULL semantics | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A comparison of an `Int` with a `Float`, a calculation on two fields in the `where` of a simple query, such as `amount + id > 3`, or `where k is None` on an optional Int parameter | BLOCKED PIE-B1003 `filter_predicate_not_admitted`. The parameter case also gives `parameter_not_admitted`. | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| A `Text` literal that holds NUL | BLOCKED PIE-B1003 `text_literal_nul_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| A direct parameter projection (`x = k`) | yes for required and optional parameters of an admitted type | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A parameter of type `Decimal(39, 2)` | BLOCKED PIE-B1003 `parameter_not_admitted`. A filter or projection that uses it also reports its own blocker. | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `group by` source fields with `count()`, `count(field)`, `sum` of an `Int` field and `min` and `max` of an `Int` or `Float` field, or these aggregates without `group by` | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A `having` that compares selected outputs with literals and parameters, joined by `and` and `or` | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| `count_distinct` of one or more direct fields, with or without grouping | yes, ignoring every row where any argument is NULL | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| `avg` of a direct `Int` or `Float`, `sum` of a `Float`, and `variance`, `pvariance`, `stddev` or `pstdev` of a `Float` | yes, with a finite result check. `avg(Int)` converts each input to DOUBLE | [Floating aggregates](spec/duckdb-arrow-route-v1.md#floating-aggregates) |
| Decimal `avg` or integer variance and standard deviation | BLOCKED PIE-B1003 `aggregate_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `order by` source fields, or in a grouped query selected keys and aggregates, ascending or descending, and a static `limit` | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Reads, grouping, ordering, `count`, `min`, `max` and `where` comparisons on `Date`, `Timestamp` and `Decimal(p, s)` fields with `p` at most 38 | yes. Compare a field with a valid date or timestamp string, a number literal for a Decimal, or a required or optional parameter of the same type. Decimal parameters must match precision and scale. | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A `Date` literal that is no date (`day == "2024-02-30"`), a date beside a `Timestamp`, a number literal that needs more than 38 digits beside its `Decimal`, a `Decimal` parameter of another scale, or a `having` comparison of a `Date`, `Timestamp` or `Decimal` output | BLOCKED PIE-B1003 `filter_predicate_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `sum` of a direct `Decimal(p, s)` field with one source read and no JOINs, with or without grouping | yes, nullable `Decimal(38, s)`. Overflow during accumulation or in the result fails with PIE-R3003 | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| `sum` of a `Decimal` value that the `sum` computes, such as `sum(price * quantity)`, with one source read and no JOINs | yes, nullable `Decimal(38, s)` of the value's proved scale. A number literal inside the argument, as in `sum(price * (1 - discount))`, is refused at check with PIE-S2315 | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| `sum` of a `Decimal` over JOIN rows, or of a Decimal that a `let` or an earlier block computes (`let net = price - discount`, then `sum(net)`) | BLOCKED PIE-B1003 `aggregate_not_admitted`, at the call | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| A single-source `Int` calculation in a comparison or final key | `where amount + 1 > 3`, `order by -amount` after selecting `amount`, or `order by fee` after selecting `fee = amount + 1`. A direct key on two fields such as `order by amount + id` remains blocked. | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Projected `+`, `-`, `*` or signs with `Int` or `Float` operands | yes for supported operands. Integer overflow, a non-finite Float result, or a nonzero product rounded to zero can fail with PIE-R3003. | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| A `Float` `/` of two `Float` values | yes, written in stages. A zero divisor fails with PIE-R3003 `float_division_by_zero`, a quotient outside binary64 with `float_overflow` and a non-zero dividend whose quotient rounds to 0 with `float_underflow`, where PostgreSQL fails | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| `amount + 1` over the full signed range, `amount + k` with an Int parameter, or staged `amount + id + 1` | yes. If a static proof exceeds signed 64 bits the result uses the full signed domain. Execution checks intermediate overflow. | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| Integer division and remainder (`amount / quantity`, `amount % 2`) | yes. Division truncates toward zero. A zero divisor under a non-NULL dividend fails with PIE-R3003 `int_division_by_zero`, and so does dividing the minimum signed integer by −1, without a detail. | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| Decimal signs and exact addition, subtraction or multiplication of a Decimal with another Decimal or an `Int` | yes for a proved precision of at most 38 digits | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| A mixed integer and Float sum such as `amount + 1.5`, arithmetic over an aggregate (`count() + 1`) or a constant-only projection (`-1.5`) | BLOCKED PIE-B1003 `select_expression_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| Several `duckdb.arrow` sources joined by `inner`, `left`, `right` or `full join` on one or more `==` tests connected by `and`, each between direct fields of the same type, including matching `Decimal(p, s)` fields. A source can be read twice through a row-input alias (`let c = customers`, then `inner join c on c.id == customers.id`). Supply one `DuckDBArrowInput` per input key | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A scalar operation over direct fields or group keys, including `year(day)`, `date_trunc("minute", at)`, `len(note)`, `coalesce(note, "")`, `same_value(a, b)`, `a if flag else b`, integer conversions and `sign` | yes for the listed signatures. Boolean calls can also filter source rows | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| `cross join` and backward `asof inner join` or `asof left join` | yes, the asof JOINs also over an earlier table or query in [stages](spec/duckdb-arrow-route-v1.md#multiple-stages). DuckDB's `ASOF` picks the latest keys and time, and a JOIN back keeps all latest ties when the declared unique key is unchecked | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Direct `Bytes` and `Json` fields and NULL tests | yes. `Bytes` also admits `==` and `!=`. `Json` preserves the validated UTF-8 text | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| `matches(text, pattern)` | yes, with DuckDB's native `regexp_matches` | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| `like` and `not like` | yes, case-sensitive with `!` as the escape | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| Calendar shifts, statement time and rounding | `add_months`, which fails with PIE-R3003 `date_out_of_range` outside 1000-01-01 to 9999-12-31, UTC `now()`, `date_of(now())`, integer rounding of a Float and rounding of a Decimal | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week`, `second`, `microsecond`, `months_between`, `add_months` of a `Timestamp`, `date_trunc` to a `quarter`, `week` or `second` | check only; BLOCKED PIE-B1003 `select_expression_not_admitted`, in WHERE `filter_predicate_not_admitted`, an ORDER BY key `order_key_not_admitted`, in a JOIN `on` `query_shape_not_admitted`; the calendar calls that a SELECT item takes, such as `year`, have the last three details in those positions too, but a WHERE takes them in a statement of [multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages), such as one with a window or one that reads an earlier table or query | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| Ranking, navigation and aggregate windows with `qualify` | yes on the supported inputs, keys and frames | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Derived tables, local relations, uncorrelated subqueries and set operations | yes for supported stages. UNION, INTERSECT and EXCEPT keep ALL or DISTINCT. | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Nonempty typed VALUES | yes with or without a physical Arrow input. Use `access=()` for a verified statement with no physical input. | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Integer, `Float` and `Decimal` row arithmetic inside `sum`, `avg` (`Int` and `Float`), `count`, `min` or `max`, and integer arithmetic in a window key | yes in supported stages. Each intermediate operation must fit and is checked. | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| In a block of a staged statement (a JOIN stage, a read of another query, a `let`): `in` and `not in` lists, inclusive chains, `like`, nested scalar calls such as `coalesce(substr(note, 1, 2), "")`, a conditional with a `None` branch, `Date`, `Timestamp` and `Decimal` literals, and `Decimal` and `Float` `+`, `-` and `*` | yes, with the one-stage types, literal rules and checks | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| A refused node of a staged statement that one stage refuses too | BLOCKED with one blocker at the node itself, whose rule is that of the clause that holds it; a statement that the stage path does not take, such as one with a header parameter, one over a source with a `UUID`, `Bytes` or `Json` field or a single query that joins without a window, keeps the one-stage blockers ([Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) gives the conditions) | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `median(amount)` or `quantile(amount, 0.5)` | yes on a direct integer field. The result uses binary64 interpolation. | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Filtered counts and integer sums, group `any` and `all`, ordered `first`, `last` and `string_agg` | yes on the supported inputs | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| A JOIN on another condition (`orders.amount < customers.id`) or Decimal keys of different precision or scale | BLOCKED PIE-B1003 `query_shape_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| A `let` that renames a `group by` field, selected beside `count()`, or a key a `let` computes (`let y = year(day)`, then `group by y`) | yes, written in stages; in a statement of one query that also joins, BLOCKED PIE-B1003 `query_shape_not_admitted` | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| A `UUID` field or parameter in `where` or a row projection | yes for direct projections, NULL tests and `==` or `!=` with a UUID field | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A source field of type plain `Decimal` or `Decimal(p, s)` with `p` above 38 | BLOCKED PIE-B1003 `field_type_not_admitted`, beside the contract's own blocker for that field | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `--literal-policy bind-safe` | BLOCKED PIE-B1003 `literal_policy_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| A `postgres.table` or `mysql.table` source under `--dialect duckdb` | BLOCKED PIE-B1001 `source_family_mismatch`, beside PIE-B1006 `requirement_conflict` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `duckdb.arrow("")` or another argument that is not one non-empty string literal | check PIE-S2306 | [Sources and relations](language.md#sources-and-relations) |

Use the alpha [`duckdb_arrow` route](execution.md#duckdb-arrow-route) with
one `DuckDBArrowInput` per input key. UUIDs use Arrow `pa.binary(16)`
in network byte order or a `uuid.UUID` parameter. Results use `pa.uuid()`.
The route copies up to 1,048,576 rows per input and 256 MiB of named
columns across all inputs. It checks declared keys for joined aggregates
and the keys required by ordered aggregates. An overflowing signed integer
sum fails with PIE-R3003. Output limits apply by batch and can stop a
read with PIE-R3004. Bundles, saved results, relay, jobs and R2 exclude
this route.

## Platforms and qualification

The [support matrix](spec/support-matrix-v1.md) sets the supported
combinations. A native wheel for a platform establishes installability.
Check the relevant evidence before choosing an execution route.

| Question | Where to check |
| --- | --- |
| Which wheel can I install? | [Interpreters and platforms](spec/support-matrix-v1.md#interpreters-and-platforms). Use GIL-enabled CPython 3.13 or later. Linux x86-64 compiler and CLI coverage includes 3.13 and 3.14. Windows x86-64 is compile-only on 3.13. macOS arm64 and Linux aarch64 remain unverified. |
| Which engine can I target? | [Database releases and build identities](spec/support-matrix-v1.md#targets-and-accepted-releases). Project contracts name an exact target. |
| Can I execute or save results? | [Execution routes](spec/support-matrix-v1.md#execution-routes) and [features by target](spec/support-matrix-v1.md#features-by-target). Execution evidence is for Linux x86-64 on CPython 3.13.13. Saved results, jobs and recovery have additional restrictions. |
| How are keys checked? | [Declared-key verification](execution.md#declared-key-verification). PostgreSQL and MySQL use opt-in `verify_keys=True` for joined aggregations. DuckDB and SQLite have route-specific checks. |
| Can I use an extra or the editor? | [Interop pins](interop.md#installing), [editor support](editor-lsp.md) and [platform-specific restrictions](spec/support-matrix-v1.md#interpreters-and-platforms). The Python compile API has a [separate contract](spec/python-compile-api-v1.md). |
