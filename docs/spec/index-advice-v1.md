# Offline index advice and MySQL statistics

## Status

These opt-in options are alpha on the development branch. They need a
wheel built from this checkout. Their input, output and cutoffs may change
within `0.2.x` with release notes. The compiler never inspects a database,
installs an index or executes a query. The database operator decides
whether an index is worthwhile after checking an actual plan, cardinalities,
write overhead and available space.

## Try the example

Use the [MySQL project](../../examples/index-advice/main.pietto) from the
repository root. No connection settings are needed.

```sh
pietto emit-sql --project examples/index-advice --module main.pietto \
    --kind query --name first_events --dialect mysql \
    --emission-contract contract.json --index-advice
```

`price` is an output label. The index belongs on `app.events` and uses
the physical column `amount_cents`. Read `index_advice.candidates[0].keys`
in order.

```sql
(`amount_cents` IS NULL) ASC, `amount_cents` ASC, `id` ASC
```

The first term places missing amounts last. A plain index on
`(amount_cents, id)` can miss that order. Read `applies_when` and
`counterexample` before testing the proposed keys. No DDL is emitted.

Try the join in the same project. First leave out the snapshot to see
the default SQL and the statement digest. Then provide the
[synthetic counts](../../examples/index-advice/statistics.json).

```sh
pietto emit-sql --project examples/index-advice --module main.pietto \
    --kind query --name matches --dialect mysql \
    --emission-contract contract.json --index-advice \
    --statistics "$(cat examples/index-advice/statistics.json)"
```

The shell reads the file. The option takes inline JSON. The example
reports `plan: exact_with_lookup` and a bound of 300 candidate pairs.
With `"indexed": false` it retains the baseline. The
[Python interface](python-compile-api-v1.md#entry-points) returns the
same document bytes including the final newline.

```python
import json
from pathlib import Path
from pietto.compiler import compile_sql

root = Path("examples/index-advice")
result = compile_sql(
    root, module="main.pietto", kind="query", name="matches",
    dialect="mysql", emission_contract="contract.json", index_advice=True,
    statistics=(root / "statistics.json").read_text(encoding="utf-8"),
)
if result.status == "VERIFIED":
    print(json.loads(result.document)["index_advice"])
```

## Where the options apply

* Select a single project `query` or `table` by module and name.
  `--index-advice` requires JSON and PostgreSQL or MySQL. The usual
  `--output` rules and complete artifact byte limit apply. Advice alone
  leaves the SQL unchanged.
* `--statistics` requires MySQL, `--literal-policy preserve` and
  `--rewrite-rules v2`. Both are the defaults. Statistics alone add no
  top-level member. The two options are independent.
* Neither option applies to `--all`, `--request`, checks, single files,
  execution, saved results or MCP. No snapshot is retained across calls.
  A command error can report `usage`. Incompatible named options and
  malformed snapshots give `INPUT_REJECTED` with `index_advice` or
  `statistics_input` in `cli_errors`. A refused emission never has
  candidates. A well-formed snapshot without an eligible site, matching
  identity or useful estimates leaves the default statement in place.
* The existing release, representation, source, limit and correctness
  checks still apply. A snapshot cannot establish a key, prove that a
  column has no NULLs, authorize another target or bypass the SQL verifier.

## Advice document

Only a verified result with `--index-advice` has an `index_advice` member.
Its `format` is `pietto.index-advice.v1`. `statement_sha256` is the
lowercase SHA-256 of the UTF-8 `sql` string **without statistics** for
these exact compiler inputs. It excludes the JSON encoding and final
document newline. Use it to identify a statement, including its filter
literals. It says nothing about the age or accuracy of the data.

`candidates` is a list. An empty list means no supported candidate.
Queries with subqueries in a filter or a projected expression get no
candidate, even when the outer query alone would qualify.
Each entry has `kind`, physical `namespace` and `relation`, ordered
dialect-quoted `keys`, `applies_when` and `counterexample`. Treat the
names and expressions as data for human review. They come from the
project's contract.

* `ordered_limit` covers a direct, single-source ordered LIMIT with plain
  Int, Decimal or Date fields, no grouping, DISTINCT, join, lateral input
  or window. It follows aliases back to the source and respects the
  generated NULL ordering, including a filter that rules out NULL.
  Computed keys, repeated keys and incomplete matches get no partial list.
* `text_lookup` describes a direct MySQL inner equality of two distinct
  base relations on `my_varchar` Text with `utf8mb4`, `NO PAD` and
  `utf8mb4_0900_ai_ci` on both sides. It names the right index and
  includes `left` and `right` physical triples (`namespace`, `relation`,
  `column`) and `collation`. Compare values under the columns' native
  collation when estimating fan-out. A prefix index is insufficient
  evidence of a full leading key.

`plan` is `baseline` or `exact_with_lookup`. The latter adds a native
column equality as a necessary condition alongside the verified binary
equality. For these direct inputs, identical non-null code points compare
equal in the common native collation. Folding case or accents may admit
more pairs to the native test. The original binary comparison still
rejects every extra pair. A NULL cannot satisfy the inner equality.
Neither input is deduplicated. The verifier independently checks the
operator, operands, scopes, physical bindings and rendered bytes. Existing
statement safeguards can therefore appear in the new rendering too.

`reason` identifies the decision. For advice alone expect `ordered_limit`,
`no_statistics`, `no_left_filter` or `unsupported_statement`. A different
digest or name gives `snapshot_mismatch`. Unusable estimates give
`no_leading_index`, `small_or_empty`, `broad_filter`, `repeated_keys` or
`many_candidates`. A winning alternative gives `selective_lookup`. If only
the alternative exceeds a limit, the compiler keeps the original SQL and
reports `statement_limit`. The limits cover both the SQL and the complete
document, including requested advice and the final newline. If even the
original with that advice is too large, emission is blocked with
`PIE-B1007`. The compiler never drops a requested report to make it fit.
`candidate_pairs_upper_bound` is an integer when the estimates match the
eligible site and `null` otherwise. It can exceed 64 bits. Use an
arbitrary-precision JSON reader for exact display.

## Snapshot format

The caller provides one UTF-8 JSON object of at most 16,384 bytes.
The [example](../../examples/index-advice/statistics.json) shows all
required members. Extra, duplicate, missing and ill-typed members are
rejected, including duplicates written with Unicode escapes.

| Member | Meaning |
| --- | --- |
| `format` | `pietto.statistics.v1` |
| `statement_sha256` | The 64 lowercase hexadecimal characters from ordinary advice |
| `collation` | `utf8mb4_0900_ai_ci` |
| `left` and `right` | Each has `namespace`, `relation`, `column` and the three counts `rows`, `nulls`, `distinct` |
| `left.selected` | Left rows remaining after the filter, including rows with a NULL join key |
| `right.indexed` | Boolean stating whether a usable index starts with the full right key in the stated collation |
| `right.max_frequency` | Largest non-null bucket under the native collation, zero for no non-null values |

Names are nonempty strings of at most 64 characters without NUL, matched
exactly. Counts are integers in `[0, 2^63 - 1]`. `rows` counts the whole
table. On the left, count `nulls` and `distinct` **after** the filter. On
the right, count them on the complete table. `distinct` excludes NULL.
For each population the non-null count bounds the distinct count and the
two are zero together. For `n` non-null rows and `d > 0` distinct keys,
the largest bucket must be between `ceil(n / d)` and `n - d + 1` inclusive.
No sample values, SQL text, credentials or storage identifiers are inputs.

The cost rule considers one ordinary inner join followed by a `where`
that compares a left Int field with an Int literal. A Decimal comparison
or a `having` filter cannot establish this selectivity. The rule excludes
header parameters, other join or result stages, windows, lateral reads
and a program already changed by the v2 rewrite. It never changes join order.
With `L = left.selected - left.nulls` and `R = right.rows - right.nulls`,
the pair estimate is bounded by `L × right.max_frequency` if the snapshot
describes the data. The lookup needs **all** these conditions.

1. The full right key is indexed, the right table has at least 10,000 rows
   and the bound is positive.
2. The filter selects at most one row or at most 1% of the left table.
3. At least half the selected non-null left keys and 95% of non-null right
   keys are distinct, measured as distinct count divided by non-null count.
4. The candidate bound is at most 1% of right rows.

The compiler uses integer comparisons throughout. These conservative
cutoffs can miss a faster lookup. Stale or inaccurate counts can select
a slower equivalent statement. Recheck plans after changes to the data,
indexes or target environment.

## Measurements

Development observations on Linux x86-64 using PostgreSQL 18.7 and MySQL
8.4.13 (image 8.4.13.1). Times include the local driver. They are examples,
not latency promises.

For the payment sort, load 65,000 rows with unique customer IDs `i`
starting at 1. Set the amount to NULL for multiples of 7 and otherwise
`(173 * i) % 1223 - 611`. Select the first ten by amount, breaking ties
by ascending ID. Test both directions, with NULL first and last, with
only the primary key, a plain ascending two-column index, then the
suggested key list. After each change refresh table statistics. Check
every result against an independent sort. All 408 executions agreed and
all eight matching plans used the proposed index. Medians below exclude
two warmups from 17 executions per cell.

| Case | Primary key only | Plain index | Matching keys |
| --- | ---: | ---: | ---: |
| PostgreSQL descending, NULL last | 3.880 ms | 3.844 ms | 0.176 ms |
| PostgreSQL ascending, NULL first | 3.959 ms | 3.831 ms | 0.145 ms |
| MySQL ascending, NULL last | 5.731 ms | 5.516 ms | 0.879 ms |
| MySQL descending, NULL first | 6.120 ms | 5.967 ms | 0.835 ms |

For the text join, start with 30,000 rows per side, `id` starting at 1,
and the same unique `k0` through `k29999` labels on each side. Use
`VARCHAR(40)` under the stated collation. Filter with `buyers.id <= n`.
Compare retrieved pairs, including multiplicity, with a Python exact
match. Time a separate count query using the same filter. Alternate the
baseline with the lookup, including when only deliberately inaccurate
counts would select it. The table shows the median of three medians,
each with two warmups and twelve timed calls.

| Case | Baseline | With native equality | Selected with accurate counts |
| --- | ---: | ---: | --- |
| No label index, 1 left row | 5.932 ms | 8.339 ms | Baseline |
| Indexed, 1 left row | 5.741 ms | 1.233 ms | Lookup |
| Indexed, 300 left rows | 5.781 ms | 2.118 ms | Lookup |
| Indexed, 301 left rows | 7.076 ms | 2.517 ms | Baseline |
| Indexed, 3,000 left rows | 7.361 ms | 10.210 ms | Baseline |
| Indexed, 30,000 left rows | 27.301 ms | 67.632 ms | Baseline |
| 240 copies of `a` against 400 of `A` or `á` | 1.521 ms | 9.780 ms | Baseline |

The last case has 96,000 folded candidates and zero exact matches.
At 300 rows the plan changed from a hash join to an indexed `ref` lookup.
The 301-row case shows the cost of the conservative cutoff. Across 22
cases, including mixed Unicode, NULLs, skew, repeated keys and empty input,
the baseline, caller estimates and deliberately misleading estimates gave
66 pair lists (422,646 pairs in total) and 66 matching counts. The
compiler received only the snapshot in the two opt-in runs.
