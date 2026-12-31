# Compare snapshot, transport and access evidence

Use `pietto-import review-plan FILE DIALECT [PLAN]` before moving a report
or changing its reader. The first invocation builds a questionnaire from
the SQL. The second compares two sets of supplied observations, one for
the original evaluation and one for the proposed evaluation. Run a
separate comparison for each reader and cut. Use `postgres`, `mysql`,
`duckdb` or `sqlite`. The tool runs offline. It reads no catalogs, tests
no grants, moves no rows and issues no authorization.

## Try a report

[Build the binary](README.md#build-and-test). Use a private directory.
The plan contains table names, roles and policy details. Never put access
tokens, connection strings or credentials in it.

```sh
tool=tools/pietto-review/target/debug/pietto-import
work=$(mktemp -d)
printf '%s\n' 'SELECT units FROM shop.ledger' > "$work/report.sql"
"$tool" review-plan "$work/report.sql" postgres > "$work/plan.json"
"$tool" review-plan "$work/report.sql" postgres "$work/plan.json"
```

The empty answers produce `hold`. Keep the generated identifiers,
ordinals, references and occurrences unchanged. For a synthetic example
set `common_snapshot` to `cut42` and `executor` to `local`. Put this
object in both `source` and `proposed` for the one input.

```json
{
  "provider":"local", "catalog":"shop_db", "binding":"invoker_ledger_v2",
  "epoch":"42", "snapshot":"cut42",
  "role":"east_reader", "tenant":"east", "view_authority":"caller",
  "policy_version":"ledger_v3", "row_filter":"own_tenant", "grant":"allow",
  "equality":"binary", "order":"binary", "precision":"exact", "time_zone":"UTC",
  "columns":[
    {"name":"units", "type":"int64", "nullable":true, "mask":"none", "grant":"allow"}
  ]
}
```

Rerun the second command. The result is `manual_review`. Now change
`proposed.view_authority` to `owner`. The result is `hold` and the input
identifies the changed field. In the [PostgreSQL example](../../docs/references/legacy-query-review.md#visibility)
this switch changes the reader's total from 12 to 32.

## Collect evidence

- Keep one entry per occurrence in source order, including aliases in a
  self-join. Give repeated occurrences of one relation consistent facts.
  The two sides describe the same logical asset, including its catalog
  and exact binding through any views. A renamed asset needs separate review.
- `executor` names the proposed provider. A different source provider
  produces a `transfer` step and requires explicit `transfer: "allow"`
  on that occurrence. Describe every transferred column in physical order,
  with exact type, nullability, mask and grant. Include predicate and join
  columns, even those absent from the projection. At most 256 distinct
  column names per list. Check unreported columns with the asset owner.
- `epoch` is a common logical version. `snapshot` names independent
  evidence for the coordinated cut across all providers and must match
  `common_snapshot`. A pair of equal local timestamps alone is insufficient.
  Record equality, order, numeric precision and time zone at each site.
  See the [mixed snapshot example](../../docs/references/legacy-query-review.md#different-providers).
- Use `base`, `caller` or `owner` for view authority. Verify the whole
  view, filter and masking path and the effective grants. For a grant or
  transfer use `allow` or `deny`. Leave missing evidence as `null` or
  `"unknown"`. The nullable flag accepts a JSON boolean or null. Use
  nonblank strings of up to 256 bytes for other identifiers. Rerun the
  review after any grant, tenant, policy or deployment change.

## Interpret the result

An input error exits 2. The 1 MiB plan must have unique keys and match
the exact SQL digest, dialect and occurrence list. Use the same
[SQL file limits](EFFECTS.md#when-review-stops) as the effect review.
An output report exits 0 even when the result is `hold`. Inspect both the
top-level holds and the per-input issues. Indices start at zero.

The reference check recognizes a single SELECT over two-part lowercase
table names, ordinary aliases, explicit JOIN ON, direct columns, literals,
binary expressions and NULL tests. It checks ON conditions, the filter
and projections, preserving repeated references. For SQLite it can
also bind qualified grouping keys, aliased integer aggregates and
projected sort keys as described in the
[synthetic report limits](FEDERATION.md#execution-limits). Unsupported forms such
as subqueries, CTEs, wildcard projections, locks and set operations
remain on hold. In SQLite a bare `TRUE` or `FALSE` can read a column of
that name. In MySQL an unqualified `UTC_DATE`, `UTC_TIME` or
`UTC_TIMESTAMP` reads the clock even if a column has the same name.
MySQL can read a double-quoted value as a column under `ANSI_QUOTES`.
Ambiguous separators also need review. For example DuckDB can read a
trailing U+2028 as part of the column name.
The comparison reports `unresolved_query` for these cases. A DuckDB
text with a carriage return within a `--` comment stops the command with
[`sql_conditional_comment`](EFFECTS.md#when-review-stops). Examine
[other effects](EFFECTS.md) separately.

`manual_review` means the supplied facts passed these comparisons.
A parser cannot establish binding or full lineage. The tool cannot tell
whether the supplied observations are accurate, current or complete.
Check the original and proposed query independently using matching
authorized snapshots. No score or digest from this command permits a
transfer, new grant, policy rewrite, query execution or consumer change.

For a record of the proposed reads, transfers and final evaluation,
[bind the review to a snapshot file and recheck the resulting plan](FEDERATION.md).
Keep the completed questionnaire for that step.
