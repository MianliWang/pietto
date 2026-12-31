# Offline index advice and MySQL statistics

## Status

These opt-in options are alpha and need Pietto `0.2.10`. Their input,
output and cutoffs may change within `0.2.x` with release notes. The
compiler never inspects a database, installs an index or executes a
query. The database operator decides whether an index is worthwhile after
checking an actual plan, cardinalities, write overhead and available space.

## Try the example

Use the [MySQL project](../../examples/index-advice/main.pietto) from the
[repository root](../../examples/README.md#get-the-files). No connection settings are needed.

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
  Fields that the whole filter compares with one value by `==` come first,
  since an index holds the rows of one value in the order of its next keys.
  The value can be a literal, a constant, a header parameter or a calculation
  from these. The fields can be Int, Decimal or Date fields, `pg_text` and
  `pg_varchar` Text, and `my_varchar` Text under `utf8mb4_0900_bin`, each beside
  a value of its type, or a Decimal beside an Int. The keys leave out a field
  that the SQL reads in a `CAST` or under another `COLLATE`, such as a `YEAR`
  beside a parameter, and every other filter. Where many rows have the value,
  the keys without its field can be [faster](#keys-behind-an-equality-filter),
  so time the page for a rare value and for a frequent one. MySQL refuses an
  index of more than 3,072 bytes, four for each character that a column
  declares, such as one of a `VARCHAR(768)` and an `id`. PostgreSQL refuses an
  entry of more than 2,704 bytes after compression.
* `text_lookup` describes a direct MySQL inner equality of two distinct
  base relations on `my_varchar` Text with `utf8mb4`, `NO PAD` and
  `utf8mb4_0900_ai_ci` on both sides. It names the right index and
  includes `left` and `right` physical triples (`namespace`, `relation`,
  `column`) and `collation`. Compare values under the columns' native
  collation when estimating fan-out. A prefix index is insufficient
  evidence of a full leading key. The default SQL compares by bytes and
  cannot look this index up. Only the form that `--statistics` selects can.
  It needs a left filter, no header parameter, `--literal-policy preserve`
  and `--rewrite-rules v2`. InnoDB keys hold 3,072 bytes, so MySQL refuses
  this index on a column longer than `VARCHAR(768)`.

`plan` is `baseline`, `exact_with_lookup` or
[`asof_full_window`](#choosing-the-asof-window). The text lookup adds a
native column equality as a necessary condition alongside the verified binary
equality. For these direct inputs, identical non-null code points compare
equal in the common native collation. Folding case or accents may admit
more pairs to the native test. The original binary comparison still
rejects every extra pair. A NULL cannot satisfy the inner equality.
Neither input is deduplicated. The verifier independently checks the
operator, operands, scopes, physical bindings and rendered bytes. Existing
statement safeguards can therefore appear in the new rendering too.

`reason` identifies the decision. For advice alone expect `ordered_limit`,
`no_statistics`, `no_left_filter` or `unsupported_statement`. At an eligible
text join a snapshot with another digest, name or shape gives
`snapshot_mismatch`, and so does an asof snapshot with another digest at an
asof page. Elsewhere the reason stays that of advice alone. Unusable estimates
give `no_leading_index`, `small_or_empty`, `broad_filter`, `repeated_keys` or
`many_candidates`. A winning alternative gives `selective_lookup`. If only
the alternative exceeds a limit, the compiler keeps the original SQL and
reports `statement_limit`. The limits cover both the SQL and the complete
document, including requested advice and the final newline. If even the
original with that advice is too large, emission is blocked with
`PIE-B1007`. The compiler never drops a requested report to make it fit.
`candidate_pairs_upper_bound` is an integer when the estimates match an
eligible text lookup and `null` otherwise. It can exceed 64 bits. Use an
arbitrary-precision JSON reader for exact display.

## Snapshot format

The caller provides one UTF-8 JSON object of at most 16,384 bytes.
Choose one of two shapes. The [text lookup example](../../examples/index-advice/statistics.json)
uses the members below. An [asof snapshot](#choosing-the-asof-window)
shares only `format` and `statement_sha256` with it. Extra, duplicate,
missing and ill-typed members are rejected, including duplicates written
with Unicode escapes.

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

## Choosing the asof window

For a MySQL project with a short page of [matching orders](../language.md#backward-asof-join),
the default SQL first reads the prices of each product that has an order, to find which
orders have a match. With few orders, many prices and no index for this read, it is one
more scan of all prices, which can outweigh the savings.
Run `--index-advice` on the original query and use its digest with the
counts of **all** orders and prices, before the join or limit.

```python
import json

statistics = json.dumps({
    "format": "pietto.statistics.v1",
    "statement_sha256": report["statement_sha256"],
    "asof": {"earlier_rows": 5, "joined_rows": 100000, "indexed": False},
})
```

Here `report` is the original document's `index_advice` object. Pass the string
as `statistics` to `compile_sql` or as the inline value of `--statistics`.
Both counts are integers in `[0, 2^63 - 1]`. Set `indexed` to true when a
usable index on the joined table starts with the equality keys followed by
the time. A declared unique key alone gives no evidence of an index.

The compiler first checks the usual conditions for taking matching orders
before the window, including the unique order. With a matching snapshot and
no such index, it chooses `asof_full_window` with reason `small_asof_input`
for 1 to 1,000 earlier rows and at least 1,000 joined rows when the joined
table has at least ten times as many rows as the earlier table. The full
window skips the initial grouping. Both plans join back every latest price
and apply the final limit to result rows. Other matching estimates keep
`baseline` with reason `asof_page`. Neither plan proposes an index for this join.

On MySQL 8.4.13 without that index, the median of three timed runs for
`limit 20` fell from 183 ms to 143 ms for ten orders and 100,000 prices,
and from 71 ms to 63 ms for 1,000 orders and 20,000 prices. With a million
orders and 100,000 prices, the default SQL took 1.3 s and the full window
took 7.3 s.

We alternated the statements after one warmup each on 240 random cases
with one to 100,000 orders, 1,000 to 300,000 prices, repeated keys,
missing matches, stale table statistics and runs with and without a price
index. The cutoffs selected the full window in 101 cases. It had the lower
median in 99 of them, took 0.81 times as long as the default SQL at the
middle and at most 1.06 times. With an index the default SQL reads only the
prices of those products. In the 51 cases within the other cutoffs that had
one the full window took 0.71 to 0.96 times as long and saved at most 37 ms,
so `indexed: true` keeps the default. A larger input can still benefit. With
100,000 prices and no price index, the full window was slightly faster for
10,000 orders and took twice as long for 100,000.
Check the plans on your own data if the distribution or indexes change.

## Choosing the text lookup

Give counts for the entire `where` following one eligible inner join.
A filter can compare a left Int field with an Int literal without a sign
using `==`, `<`, `<=`, `>` or `>=`, in either order. A snapshot can also cover a
chained integer range such as `1 <= buyers.id <= 300`, or two integer
field-to-literal comparisons joined by `and`. For these two additional forms,
advice alone still returns the statement digest with `unsupported_statement` and
no candidate. If you change the example filter, refresh the digest and
counts before supplying the snapshot.

Decimal comparisons, right fields, disjunctions and `having` cannot
establish this selectivity. The rule excludes header parameters, other
join or result stages, windows, lateral reads and a program already
changed by the v2 rewrite. It never changes join order in the SQL.

Count buckets **under the native collation**. Let `L` and `R` be the
non-null counts on the filtered left and the whole right. Let `dL` and
`dR` be their respective distinct counts and `F = right.max_frequency`.
The v1 report keeps `candidate_pairs_upper_bound = L × F`. To cost the
lookup the compiler uses a tighter bound from the same snapshot.

```text
d = min(dL, dR)
pairs = (L - dL) × F + min(d × F, R - dR + d)
```

Together the first probes for distinct left keys touch at most `d`
right buckets. Each holds at most `F` rows and at least one
row must remain in each of the other `dR - d` buckets. Every repeated
left key could still hit the largest bucket. For example, with 300
distinct probes, a single bucket of three rows and all other right keys
unique, the report gives 900. At most 302 pairs satisfy the native
equality.
These bounds hold if the snapshot describes the data. Neither enters
the proof of SQL equivalence.

A usable full right index, at least 5,000 right rows and a positive
bound are required. Two checks protect against MySQL scanning the right
index first and probing the left instead.

* `left.selected <= dR`. Count even selected rows with a NULL key.
  At an average of `right.rows / dR` rows per probe, more than `dR`
  probes would cost more than a full scan under this estimate.
* `left.rows <= 2 × dR`. The snapshot gives no index information for
  the left filter. MySQL may estimate many more probes than the actual
  filtered count, especially when the join key is the only left index.
  The [access path comparisons](#stress-tests-and-limits) cover this case.

Given those conditions, compare the cost of the probes with a scan of
the right table.

```text
budget = floor(right.rows / 2)
work = left.selected + 8 × L + pairs
```

Choose the lookup when `work <= budget`. Each selected row costs one unit,
a non-null key adds eight for the index probe, and each possible native
pair adds one for the exact check. With equally sized tables and unique
non-null keys, this admits at most 5% of the rows. Three probes can be
cheap even when they cover the whole left table.

These are measured cutoffs, expressed in integer units. Without the index,
expect `no_leading_index`. A small right table or a zero pair bound
gives `small_or_empty`. Either failed check against `dR`, or probes alone
using the whole budget, gives `broad_filter`. If candidate comparisons
exceed the remaining budget, expect `repeated_keys` for repeated left
keys or `many_candidates` otherwise.
Stale or inaccurate counts can select a slower equivalent statement.
Recheck plans after changes to data, indexes or target environment.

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

### Keys behind an equality filter

For `where tenant == 1` with `order by amount, id` and `limit 20`, load
300,000 rows with random amounts and change how many of them have the
tenant. Medians of nine runs on MySQL 8.4.13:

| Rows of the tenant | No index | `(amount, id)` | `(tenant, amount, id)` |
| --- | ---: | ---: | ---: |
| 10 | 63.4 ms | 605 ms | 0.19 ms |
| 0.1 % | 61.4 ms | 34.5 ms | 0.40 ms |
| 1 % | 62.0 ms | 3.42 ms | 0.70 ms |
| 10 % | 64.8 ms | 0.49 ms | 6.92 ms |
| 50 % | 72.7 ms | 0.27 ms | 6.93 ms |

With a text of 150 characters in each row the last two took 0.5 ms with the
tenant first. So `keys` has the field of the equality first: 7 ms at most
here, where the ORDER BY alone took up to ten times as long as no index.

Of 146 random pages over 300,000 rows with one or two such equalities, all
used the proposed index on MySQL without a sort. The median fell from
6.5 ms to 0.55 ms. On PostgreSQL 18.7, 158 of 160 used it over 200,000 rows,
16 of these with a short sort, and the median fell from 12.2 ms to 0.25 ms.
Every page kept its rows.

### Text joins

For the text join, start with 30,000 rows per side, `id` starting at 1,
and the same unique `k0` through `k29999` labels on each side. Use
`VARCHAR(40)` under the stated collation. Filter with `buyers.id <= n`.
Compare retrieved pairs, including multiplicity, with a Python exact
match. Time a separate count query using the same filter. Alternate the
baseline with the lookup, including when only deliberately inaccurate
counts would select it. The table shows the median of three medians,
each with two warmups and twelve timed calls. This first measurement
used the earlier 1% cutoffs on left selectivity and candidate pairs.

| Case | Baseline | With native equality | Earlier choice with accurate counts |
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
The 301-row case missed the earlier cutoff by one row. Across 22
cases, including mixed Unicode, NULLs, skew, repeated keys and empty input,
the baseline, caller estimates and deliberately misleading estimates gave
66 pair lists (422,646 pairs in total) and 66 matching counts. The
compiler received only the snapshot in the two opt-in runs.

### Checking the lookup costs

On MySQL 8.4.13, 763 paired measurements informed the cutoffs. Some
reused distributions or varied one index while holding the snapshot
fixed. They covered up to 110,000 rows per table, different left and
right sizes, NULLs, uniform and skewed repetitions, absent indexes,
folded matches and disjoint keys. An initial 370 used two or three
alternating passes of five or seven timed count calls per form after
two warmups. The 22 replays below used three passes of twelve, the
other 371 used three passes of seven. Compare the median of the
per-pass medians before rounding.

A miss means the baseline took more than 1.25 times as long as a lookup
that was skipped. A large loss means the selected lookup took more than
1.25 times as long as the baseline. Each alternative below changes one
part of the rule on the same measurements.

| Cost rule | Lookups | Misses | Slower lookups | Large losses |
| --- | ---: | ---: | ---: | ---: |
| Skip the check on `left.rows` | 485 | 65 | 52 | 19 |
| Allow `left.rows <= 3 × dR` | 355 | 139 | 10 | 1 |
| Require `left.rows <= dR` | 161 | 298 | 2 | 0 |
| Use the reported `L × F` for the pair bound | 289 | 188 | 4 | 0 |
| Add four units for each non-null probe | 343 | 157 | 14 | 3 |
| Add twelve units for each non-null probe | 271 | 178 | 1 | 0 |
| Require at least 10,000 right rows | 291 | 176 | 1 | 0 |
| Remove the minimum right table size | 320 | 162 | 5 | 0 |
| Current rule | 317 | 164 | 4 | 0 |

Of the 317 chosen lookups, 263 beat the baseline by the same margin.
Four were slower by up to 17%. For all 317, `EXPLAIN` showed a right
`ref` lookup on the label index for the query returning ID pairs.
Times here and below refer to the separate count query. Both statements
run with all their existing MySQL safeguards. Depending on the filter,
the lookup form can also require
[`index_merge_intersection=off`](../language.md#mysql-index-intersections).
The timings compare the complete statements.

To separate the cost change from the additional kinds of filter, consider
the 291 simple comparisons. The original 1% rule selected 32 lookups,
missed 139 opportunities and incurred one large loss. The current rule
selected 138, missed 55 and incurred no large loss. The other 472
measurements used integer ranges or conjunctions that the original
rule skipped. Here the current rule selected 179 and missed 109.

An intermediate trial required a right index, at least 10,000 right rows,
a positive bound, selected rows up to 3% of left or 1% of right rows,
at least 95% distinct non-null right keys and the tighter pair bound
up to 3% of right rows. Applied to the same eligible sites, that trial
picked 180 lookups, missed 274 and incurred six large losses. On one
subset of 115 cases it missed 37 opportunities. The current rule missed
15 and selected 75 lookups there, all faster on these timings.

The 22 replays used the original data and both SQL forms. The new rule
picked ten lookups. All ten were faster and nine took less than half
the baseline time. Five were new selections, including the four missed
opportunities above the 1.25 threshold. The fifth selected 1,500 left
rows and took 2.661 ms against 3.099 ms for the baseline.

For the folded bucket, set the first left label to `a` and the first
three right labels to `A`, `á` and `a`. For repeated left probes set the
first 300 left labels to `k1` and keep the original unique right labels.
For the small left table use `a`, `b` and `c` against the folded bucket
and 49,997 unrelated unique right labels.

| Case | Baseline | With native equality | Current choice |
| --- | ---: | ---: | --- |
| No label index, 300 left rows | 2.877 ms | 3.748 ms | Baseline |
| Indexed, 301 left rows | 2.852 ms | 1.271 ms | Lookup |
| One folded right bucket of three, 300 distinct left probes | 2.878 ms | 1.274 ms | Lookup |
| 300 copies of one left key, unique right keys | 2.967 ms | 1.156 ms | Lookup |
| All 3 left rows, 50,000 right rows | 4.557 ms | 0.842 ms | Lookup |
| Indexed, 3,000 left rows | 3.395 ms | 4.452 ms | Baseline |
| 96,000 folded candidates with no exact match | 0.869 ms | 7.425 ms | Baseline |

### Stress tests and limits

Several comparisons in the 763 measurements illustrate why counting
candidate pairs alone is insufficient.

* In one of 191 cases with varying filter offsets and table sizes,
  65 distinct non-null labels and 23,935 NULLs on the right gave only
  two candidate pairs for 376 selected left rows. Yet the lookup plan
  scanned the right index first. The count took 4.369 ms against
  3.053 ms for the baseline.
* In 20 more cases the 25,000-row right table had between 1 and 110
  distinct non-null keys repeated 30 to 9,700 times. A trial using the
  probe and pair costs with a penalty for different table sizes, but
  neither check against `dR`, chose 17 lookups. Ten scanned the right
  table first and incurred large losses. The worst took 27.598 ms against
  4.646 ms. The current rule skipped all 20, missing seven faster lookups.
* From 103 cases we repeated 33 with the same data, SQL and snapshots,
  leaving only a label index on the left. Without the check on
  `left.rows`, all 33 qualified and 18 incurred large losses. With
  30,700 left rows filtered to 439 and 27,800 right rows in buckets
  of up to 22, the lookup with the left primary key took 3.172 ms
  against 6.828 ms. Dropping that key reversed the plan and the lookup
  took 97.485 ms against 15.544 ms. The current rule kept the baseline
  in both cases. It selected seven lookups in the 33 repeats, all faster.

For 24 cases we varied the overlap of the keys while holding the
snapshot and SQL identical within each group of three. For example,
use 31,100 left rows and 27,225 right rows. Give every right key 25
copies and filter to 1,089 distinct left keys. With disjoint keys, a
lookup took 3.652 ms against 6.145 ms for the baseline. If all the keys
matched only after case folding, it took 9.551 ms against 4.418 ms.
With exact matches it took 11.403 ms against 7.600 ms. The rule kept
the baseline for all three. The snapshot cannot reveal overlap.

### Checking other table sizes and indexes

After choosing the cutoffs we measured 94 further cases on 22 new
combinations of left and right sizes. These formed 46 groups with
the same statements, data and counts within each group. Each compared
an index on the left label alone against that index plus the primary
key on the filter column. Two groups also had a run with no left index.
They included repeated and folded keys, many NULLs and very different
table sizes. We used three alternating passes of seven count timings
per statement after two warmups.

All 26 selected lookups had lower median times and 17 beat the baseline
by the 1.25 margin. The rule missed 43 opportunities in this stress test.
Allowing `left.rows <= 3 × dR` would have missed 16 but incurred two
large losses. Removing the check on `left.rows` would have picked 90
lookups, including nine large losses, the worst by a factor of 5.73.

Each of those nine had a faster counterpart with identical input to the
compiler. For instance, with 24,000 left rows filtered to 44 and 9,600
unique right keys, the lookup took 2.152 ms against 3.694 ms with both
left indexes. With the label index alone the lookup took 35.108 ms
against 10.682 ms. The same snapshot cannot select the lookup in one
case and avoid it in the other.
