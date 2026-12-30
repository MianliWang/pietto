# Upgrading to 0.2.10

Start with the [0.2.10 checklist](#moving-from-029-to-0210). If you are
skipping releases, also read the checklists for each version you skipped,
including [0.2.9](#moving-from-028-to-029), [0.2.8](#moving-from-027-to-028)
and [0.2.7](#moving-from-026-to-027). From `0.2.2` through `0.2.5`, also
review the items below marked with versions newer than yours.
Alpha releases can break compatibility.
Check the [support matrix](spec/support-matrix-v1.md) for your platform,
target and execution route.

Use `pietto --version` in the shell. To identify the package installed for
a specific Python interpreter, use its package metadata. Pietto 0.2.10
has no `pietto.__version__` attribute.

```sh
python -c "from importlib.metadata import version; print(version('pietto'))"
```

The [release notes](release-notes.md) and
[archive](release-notes-archive.md) give the full history.

## Moving from 0.2.9 to 0.2.10

Keep the original environment for [bundles and saved jobs](#bundles-saved-jobs-and-processes).
Test the candidate in a fresh environment. After [publication](status.md),
pin `pietto==0.2.10` with the [extras](execution.md#install) you use.
Restart clients, check `pietto --version` and compile again from source.

### Review the SQL and its inputs

- For PostgreSQL and MySQL projects using `bind-safe`, match your values
  to the new [`query.slots`](execution.md#values). The compiler now keeps
  the depths and filters it generates for recursive walks in SQL. You can
  still bind eligible literals in the surrounding query.
- Compare rows and plans for grouped PostgreSQL queries, MySQL membership
  tests, short [ASOF pages](language.md#backward-asof-join) and SQLite
  lookups. Check declared keys against your data. SQL text, byte ranges
  and proof records can change. If you supply [MySQL statistics](spec/index-advice-v1.md),
  compare the plan with and without the snapshot.
- When [importing grouped reports](import.md#choose-which-rows-survive-a-tie),
  choose which rows to keep when a limit splits a tie. If the review
  flags `quotient_places`, [compare exact results](import.md#compare-the-numbers)
  for averages and division.

### Check clients that read compiler output

- In files, `explain` can now describe [joins](spec/semantic-metadata-artifact-v1.md#joined-relations),
  local tables and recursive walks where it used to return `PIE-I1000`.
  Check readers of `metadata.locals` and `metadata.walks`. For invalid
  source, `PIE-P1000` messages and locations can change.
- Model requests can include [`measures.rollups`](spec/project-cli-json-v2.md#adding-groups-in-a-model-request).
  Recompute totals when groups overlap. Keep the original grain of a
  [fixed report](models.md#export-one-report-at-its-original-grain) in dbt or Cube.
- For the separate [Linux MCP server](../tools/pietto-review/MCP.md#try-the-protocol),
  handle `-32602` for missing modern request metadata and `-32600` for a
  legacy tool call before initialization completes. Both used to give `-32002`.

## Moving from 0.2.8 to 0.2.9

Keep the original environment for saved work. In a fresh one, install
`pietto==0.2.9` with the [extras](execution.md#install) you use. For example,
`python -m pip install "pietto[execute-duckdb]==0.2.9"` selects PyArrow
27.0.0. Keeping 26.0.1 with the new execution routes gives `PIE-R2002`.
Restart clients and recompile every query from source.

### Check which answers change

Run `pietto check` first. Then use the [migration command](language.md#keeping-an-older-meaning)
on files or projects that pass. Use a fresh output path for the last command.

```sh
pietto migrate --since 0.2.8 --list totals.pietto
pietto migrate --since 0.2.8 --list --project shop
pietto migrate --since 0.2.8 totals.pietto > totals.new
```

The last command prints a copy that guards affected sums. Review the diff.
Change project modules by hand and check each pinned package separately.
The list covers only sums and certain MySQL enum and UUID expressions.
Even with an empty list, check the following cases against expected rows.

| In 0.2.9 | What to review |
| --- | --- |
| [A sum with no values](language.md#a-sum-over-no-rows) is zero | For no rows or only `None`, use `sum(x) if count(x) > 0 else None` to keep the old answer. Guard a divisor that can now be zero. A missing row on the right of a left join can still give `None`. |
| [Decimal literals](language.md#number-literals) are exact | Check output types, rounding and ratios. Write `Float(0.5)` when the value must be binary, including in SQLite files that lack decimal storage. |
| [`None` sorts last](language.md#the-place-of-none-in-an-order) in both directions | Check pages, windows and ordered aggregates. Use `nulls first` where missing values should come first. If [ties can change a result](language.md#rows-that-tie-in-an-order), add a key that resolves them. |
| Text comparisons use bytes | Check case, accents and trailing spaces. Review the [column collation](project-package.md#text-collation) in PostgreSQL and MySQL contracts and the indexes used by [MySQL lookups](language.md#mysql-text-lookups). |
| MySQL files compare UUIDs by value and order enums by declaration | Review listed expressions by hand. Also inspect enum sort keys stored as `VARCHAR`. Migration can miss a bare column. |

### Check execution and saved work

- Replace `verify_keys` on the PostgreSQL and MySQL deployment premises.
  The default `verify="catalog"` checks the contract and may refuse a
  missing column, a changed type or an unproved key with `PIE-R2007`.
  Review [premise verification](execution.md#premise-verification) before
  choosing `"data"` or `"trust"`.
- Re-emit SQL before comparing plans. [Rule set v2](language.md#rewrite-rules)
  is the default on PostgreSQL and MySQL. Use `--rewrite-rules off` to
  compare forms. Recheck declared keys before running generated SQL
  yourself, especially on SQLite pages that rely on uniqueness.
- Review the [DuckDB Arrow resource limits](spec/duckdb-arrow-route-v1.md#resources)
  if several queries share a host. The defaults allow 1 GiB of captured
  columns, 2 GiB of engine memory and up to four threads.
- Keep `pietto==0.2.8` to work with its [bundles and jobs](#bundles-saved-jobs-and-processes).
  New workspaces use format v8. A v7 workspace still opens in 0.2.9,
  but older clients refuse v8. Check the new `failure` field on save and
  relay replies and review any matching on diagnostic text.

## Moving from 0.2.7 to 0.2.8

Compile every query again, also one whose rows looked right: most changes
below repair MySQL answers that were wrong without an error.

### Servers, contracts and what 0.2.7 stored

Pietto 0.2.8 accepts PostgreSQL `18.7` and MySQL `8.4.13` (image `8.4.13.1`),
not `18.6` and `8.4.12`. Take [these steps](release-notes.md#accept-postgresql-187-and-mysql-8413-in-place-of-186-and-8412)
in order:

1. Finish with 0.2.7 the jobs that wait for `recover`; it refuses the new
   servers. Keep that environment to read what it saved.
2. Update the servers, also one that only runs SQL from an earlier Pietto.
   The old ones lose rows by themselves.
3. Write `"release": "18.7"` or `"8.4.13"` in each emission contract. An old
   one is BLOCKED with PIE-B1003 `target_release_mismatch`. Give a PostgreSQL
   `varchar` or `char(n)` column [its own storage](release-notes.md#name-varchar-charn-and-mysql-text-columns-in-an-emission-contract),
   `pg_varchar` or `pg_char`: declared `pg_text`, a `char(n)` column is refused at
   run time (PIE-R2007), and on `postgres_adbc` a `varchar` one too (PIE-R3005).
4. Compile each query, and export each bundle, again. `load_bundle` refuses a
   0.2.7 bundle with PIE-R1005, and calls on its saved jobs, other than
   `inspect_job`, give PIE-R1009 `job_code_mismatch`. A bundle now
   [holds the source](release-notes.md#a-query-bundle-carries-what-the-compiler-read-and-a-load-compiles-it)
   of every module that the query's module imports: check who may read it.
5. On `mysql_rows`, a save of 0.2.7 that ended `FAILED` can still
   [read as complete](release-notes.md#a-save-on-mysql-whose-last-batch-is-refused-is-no-longer-a-complete-capture).
   Use it only if the save ended `COMPLETED`. Save again also a completed
   result of a MySQL query that the tables below name, and what
   [`save_recoverable` or `recover`](release-notes.md#save-the-rows-that-execute-returns-with-save_recoverable)
   saved from MySQL for an `intersect all`, an `except all`, an `any` over a table with
   an outer JOIN, or a grouped or `distinct` table behind one: their rows can be wrong.

6. Unset `OPENSSL_ia32cap` and `OPENSSL_armcap`: with either one set, even to an empty
   value, `import pietto` fails. The first TLS message of a connection is
   [1.2 KB larger](release-notes.md#tls-through-aws-lc-with-a-post-quantum-key-exchange),
   which an old firewall or proxy can refuse.

### Results that change

Each line was run with both versions on one MySQL 8.4.13 server. In this
table PostgreSQL's rows change only where the line says so.

| Program (fields as declared in the notes) | Rows with 0.2.7 | Rows with 0.2.8 |
| --- | --- | --- |
| `Decimal(12, 0)` 25000000000 `==` `Decimal(12, 2)` 9999999999.99 in a [JOIN of a file](release-notes.md#a-computed-decimal-has-one-type-on-every-database) | the pair matches | no row |
| `coalesce(day, due) == "2024-02-01"` and the same with `"2024-02-01 00:00:00"` in [a file](release-notes.md#compare-a-date-or-a-timestamp-with-texts-on-mysql-without-lost-rows) | no row | ids 1, 2 |
| `where people.mentor == tickets.person` after [a `full join`](release-notes.md#keep-the-condition-of-an-outer-join-on-mysql-when-a-reader-compares-its-columns) | 3 rows | 1 row |
| A `left join` to a table that itself has [a `left join` and an `inner join`](release-notes.md#return-the-right-rows-on-mysql-from-a-relation-with-an-outer-join-and-another-join) | person 2 twice | each person once |
| `where k.found is None` after a `left join` to [a table with `found = 1`](release-notes.md#keep-computed-columns-none-where-an-outer-join-finds-no-row-on-mysql) | no row | id 2 |
| `region not in r`, `r` a [`union distinct`](release-notes.md#keep-none-and-filters-in-mysql-membership-tests) that holds None | id 2 | no row |
| `min(level) window(order by level rows unbounded preceding)` over [None, 5, 7](release-notes.md#find-min-and-max-of-a-mysql-window-ordered-by-the-same-value) | None, None, None | None, 5, 5 |
| `sum(level)` over [`rows between 1 preceding and 1 preceding`](release-notes.md#give-an-empty-frame-on-mysql-over-a-relation-of-one-constant-row) of one row by its key | 30 | None |
| `max(id)`, `count()` with `where discount == 0.0`, [an index and -0.0](release-notes.md#find-both-zeros-of-a-float-where-mysql-reads-an-index-in-order) | None, 0 | 39, 39 |
| `right join t on r.b2 == 1 and r.b5 == 2 and r.id > t.id` with [indexes on `b2` and `b5`](release-notes.md#keep-mysql-from-losing-rows-of-a-join-between-two-indexes) | 543 rows | 62,641 rows |
| `max(price)` by `item`, `where coalesce(price <= 5, False)`, with [an index on `(item, price)`](release-notes.md#keep-each-group-of-a-mysql-query-where-an-index-serves-it) | 4 groups | 10 groups |
| `row_number` over tied rows in [a table that a query reads twice](release-notes.md#read-a-relation-more-than-once-on-mysql-without-losing-rows) | a row has two numbers | one number |
| `nullif(-1.5, ratio) is None` in [a file](release-notes.md#read-nullif-of-a-computed-constant-in-mysql-single-files) | ids 1, 2 | id 2 |
| `contains("ab", name)` for `"A"` and `"b"` in [a file](release-notes.md#search-and-replace-text-alike-on-mysql-and-sqlite) | both | `"b"` |
| `lower("ȺBC")` | `ⱥ` | [`ⱥbc`](release-notes.md#mysql-lower-and-upper-return-the-whole-text) |
| `group by k, region`, `order by k, region`, `limit 1` with [constant `k`](release-notes.md#order-by-a-constant-group-key), also PostgreSQL | region `b` | region `a` |
| `round(1.25, 4)` | `1.25` | [`1.2500`](release-notes.md#a-computed-decimal-has-one-type-on-every-database) |

These statements now fail, on MySQL where nothing else is said, instead of giving a value:

| Program | 0.2.7 | 0.2.8 |
| --- | --- | --- |
| [`amount / quantity`](release-notes.md#an-int-division-fails-on-a-zero-divisor-on-mysql-too), and with [`Float`](release-notes.md#a-float-division-fails-on-a-zero-divisor-on-mysql-too), by 0 | None | error 1690; write `amount / nullif(quantity, 0)` |
| [`sum(level)`](release-notes.md#float-totals-on-mysql-one-zero-and-averages-without-a-sum-of-squares) of 1.7e308 twice | 0.0 | error 1690 |
| [`add_months(due, 1)`](release-notes.md#add_months-fails-where-its-result-is-no-pietto-date) for 9999-12-15 | None; PostgreSQL gave 10000-01-15 | an error on both |
| A computed `Decimal`, and in a file a `sum`, that [needs more than 38 digits](release-notes.md#a-computed-decimal-has-one-type-on-every-database), as a `sum` of `Decimal(38, 2)` past 10^36, or on PostgreSQL 10000000000 `*` 10000000000 of two `Decimal(38, 10)`: **on PostgreSQL too**, there also in projects | the right value | numeric overflow on PostgreSQL, error 1690 on MySQL; `round` an operand first |
| [`lpad(code, width, "0")`](release-notes.md#mysql-lpad-takes-any-text-and-width) of more than 16,777,216 characters | None | an error |
| `amount * -(-2)` [past `Int`](release-notes.md#fail-on-overflow-after-a-double-negation-on-mysql) | the row | error 1690 |

To leave such rows out, [filter them](release-notes.md#a-where-keeps-a-mysql-row-from-failing-the-statement)
in the table that divides or before it: `where quantity != 0` is enough, also where a
later query tests the quotient. On MySQL a filter that reads another relation (`any`, `in`),
a parameter or another table's column [is not](language.md#filtered-values): write the
`nullif` there. MySQL can also compute, and fail for, a column that no later query reads. A `Decimal` `/` by 0 still gives None on MySQL, and fails on
PostgreSQL. DuckDB has the same date limit.

On PostgreSQL `Float` [totals](release-notes.md#float-totals-on-mysql-one-zero-and-averages-without-a-sum-of-squares) change in a
single file over a column of another type: a `sum` over `real` is added in
double precision (1.0000000149011612 for ten times 0.1, was 1.0000001), and one
over `bigint` shows `4294967298.0`. A `sum` of only -0.0 is 0.0, and an `avg` that
rounds to zero fails.

More MySQL answers change with [two compared types](release-notes.md#compare-two-types-on-mysql-without-wrong-rows),
[`intersect` and `except`](release-notes.md#return-the-right-rows-of-intersect-and-except-on-mysql),
[`any` in an outer JOIN](release-notes.md#keep-the-rows-of-an-outer-join-with-an-existence-test-on-mysql),
[a top-k `let` or an asof JOIN](release-notes.md#return-the-right-rows-on-mysql-from-a-join-beside-a-joined-top-k-let-or-an-asof-join),
[`limit` after such a JOIN](release-notes.md#return-every-row-of-order-by-and-limit-after-a-mysql-join-that-drops-rows),
[parameters of a relation read twice](release-notes.md#bind-each-value-of-a-relation-read-more-than-once-on-mysql-where-it-belongs),
[other relations of a file](release-notes.md#read-the-other-relations-of-a-file-correctly-on-mysql),
[`Float` keys](release-notes.md#mysql-groups-deduplicates-and-partitions-by-a-float-with-one-zero),
[`Float` equality](release-notes.md#compare-two-float-columns-anywhere-on-mysql) and
[products near zero](release-notes.md#float-arithmetic-at-every-position-on-mysql),
[`Float` columns of exact numbers](release-notes.md#read-every-computed-float-column-as-the-type-that-mysql-gives-it),
[`Decimal` totals past 65 digits](release-notes.md#refuse-mysql-sums-and-averages-of-decimal-values-that-mysql-clamps),
[a `let` with an `in` in its `select`](release-notes.md#read-the-first-rows-for-each-outer-row-on-mysql), also on PostgreSQL,
and [`replace` by a longer text](release-notes.md#projects-take-more-date-text-rounding-and-window-distribution-forms).
On DuckDB [one `range` frame](release-notes.md#count-every-row-of-a-duckdb-range-frame-that-ends-before-the-current-row) does.

### Programs refused now

| Program | Write instead |
| --- | --- |
| [`coalesce(sum(orders.amount), 0)`](release-notes.md#refuse-an-aggregate-inside-a-composition-that-a-join-may-repeat) in a file whose JOIN may repeat orders (it gave 40 for 30): PIE-S2381 | Aggregate in a table of its own, then join it. |
| MySQL file: a [`sum`, or an `avg` with `group by`, over more than 46 digits](release-notes.md#refuse-mysql-sums-and-averages-of-decimal-values-that-mysql-clamps), as of a `Decimal(60, 0)` field: PIE-B1000 | Declare no more digits than the values have, such as `Decimal(38, 0)`. |
| MySQL project: an [`intersect` or `except` read twice](release-notes.md#read-a-relation-more-than-once-on-mysql-without-losing-rows) by a query, whose rows hold no `Float`: by two JOINs, as an input of a `full join`, or as an operand of an `Int` `/` or `%`: PIE-B1003 `relation_read_limit_exceeded` | Read it once in `table w:` with `from common` and `select distinct id, key`, and read `w`. |
| MySQL, [`save_recoverable` and `recover`](release-notes.md#save-the-rows-that-execute-returns-with-save_recoverable): an `intersect all` or `except all` of four or more inputs (some with three), and a query that reads a relation with a `limit`, a `row_number` or a similar window, or a parameter [twice](release-notes.md#read-a-relation-more-than-once-on-mysql-without-losing-rows): PIE-R1004 | `save`. |
| PostgreSQL: `same_value` in a JOIN `on` over a [`Text` field whose column is `uuid` or an enum](release-notes.md#a-join-on-same_value-everywhere-that--stands) in a file: the server fails | Declare the field with its column's type, or cast the column in a view. |
| A `def` named [`second`, `microsecond`, `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week` or `months_between`](release-notes.md#check-calendar-parts-months_between-and-more-date_trunc-units): PIE-S2398 | Another name; these are built-in functions now. |
| `Decimal` [`*` with more than 38 decimal places](release-notes.md#a-computed-decimal-has-one-type-on-every-database), as `amount * price * rate` of two `Decimal(38, 18)` and a `Decimal(20, 10)`: PIE-S2116. On MySQL also a product of two wide ones, as of two `Decimal(38, 10)` or two totals: PIE-B1000 | `round(amount * price, 15) * rate`; on MySQL declare no more digits than the values have, such as `Decimal(24, 10)`. |
| MySQL project, bind-safe: [`%` of a conditional that can be None](release-notes.md#an-int-division-fails-on-a-zero-divisor-on-mysql-too), as `(a if a > 5 else None) % 2`: PIE-B1003 `binary_operator_not_admitted` | `let p = (a if a > 5 else None)`, then `p % 2`. |
| PostgreSQL: [`exclude ties`](release-notes.md#refuse-the-exclude-ties-frames-that-postgresql-misreads) with `first_value`, `last_value` or `nth_value` over a `rows` frame that leaves out the current row | `exclude group`, which keeps the same rows there. |
| Project, a query with a JOIN and `group by`: a window that reads [a name that an output and an input field share](release-notes.md#a-project-refuses-an-ambiguous-name-in-a-window-over-joined-groups), as `rank() window(order by cat)` with `cat = max(a.price)`; an `order by` of several keys that names such an output: PIE-S2102 or PIE-S2335 | Give the output a name of its own. |
| Project: [`first` or `last`](release-notes.md#first-and-last-need-a-proven-order-over-every-project-input) over a table that has a JOIN, or that reads `values`, a set, a table function or a graph walk, with any `order by`: PIE-S2104 | In a table: `n = row_number() window(partition by k order by id)`; read it with `where n == 1`. |
| SQL [larger than the server can plan](release-notes.md#refuse-sql-that-grows-past-what-the-server-can-plan), [64 nested SELECTs or a long chain of divisions on MySQL](release-notes.md#refuse-sql-past-the-limits-of-a-mysql-statement), [64 MiB from one file](release-notes.md#limit-the-sql-that-one-file-emits), or [a million expressions](release-notes.md#test-the-limits-of-a-statement-before-its-text-is-written) from `def`, `max` and `min` calls | Fewer chained `let` bindings and tables. |
| Change blocks: [`pg_` names](release-notes.md#refuse-change-statements-that-reach-postgresqls-own-tables) and [hidden characters](release-notes.md#refuse-hidden-characters-in-change-text) | `app.pg_notes`; visible text. |

### SQL text, words and speed

- **MySQL SQL.** Every query starts with [`SET_VAR(optimizer_switch=...)`](release-notes.md#pin-the-optimizer-switches-that-a-mysql-querys-rows-depend-on):
  keep the comment, also in a statement that reads a view made from this SQL. Exact results are converted
  to their [`Decimal` type](release-notes.md#a-computed-decimal-has-one-type-on-every-database), on PostgreSQL too.
- **PostgreSQL and DuckDB SQL.** [`Float` averages](release-notes.md#float-totals-on-mysql-one-zero-and-averages-without-a-sum-of-squares),
  [text ranges](release-notes.md#emit-a-text-range-that-postgresql-accepts) and
  [DuckDB stages](release-notes.md#duckdb-stages-are-fenced-only-where-a-computation-is-shared) have new text. SQLite SQL
  of accepted programs is the same. `emit-change` writes a
  [collation or a `CHECK`](release-notes.md#create-change-tables-whose-text-and-bool-columns-hold-piettos-values) for text and `Bool` columns.
- **Detail words.** Scripts that compare `subject.detail` of
  [project SQL](release-notes.md#one-scheme-for-the-detail-words-of-project-sql-emission) or `failure.detail` of
  [execution](release-notes.md#run-time-detail-words-follow-one-scheme) need the new words, and
  [messages](release-notes.md#messages-name-the-rule-and-the-way-past-it) changed. Most codes stay; some of `load_bundle` and of a refused `Decimal`, `lpad` or window value do not.
- **Slower on MySQL.** Most queries take as long as before. These can take longer, over rows by the hundred thousand unless the line says more:

  | Query | Time against 0.2.7 |
  | --- | --- |
  | Reads a stored relation [twice or more](release-notes.md#read-a-relation-more-than-once-on-mysql-without-losing-rows) | 1 to 3 times; where the reads could pick different tied rows, 0.9 s for 0.5 ms: end the `order by` with a unique key |
  | A JOIN or `any` on [more than equalities](release-notes.md#keep-mysql-from-losing-rows-of-a-join-between-two-indexes) | 1 to 1.55 times, up to 40 without an index on both columns together |
  | `min`, `max`, `distinct` or `count_distinct` by group, under a condition [other than plain comparisons](release-notes.md#keep-each-group-of-a-mysql-query-where-an-index-serves-it) | 0.2 to 0.3 s for 1 ms over 1,000,000 rows in 10 groups |
  | Tests a quotient of columns of [both tables of a JOIN](release-notes.md#a-where-keeps-a-mysql-row-from-failing-the-statement) | 2.3 to 6.3 times |
  | A JOIN beside [a top-k `let` or an asof JOIN](release-notes.md#return-the-right-rows-on-mysql-from-a-join-beside-a-joined-top-k-let-or-an-asof-join) | 0.8 to 2.6 times; the first rows of an asof JOIN from an index 0.5 s for 8 ms |
  | [`intersect` and `except`](release-notes.md#keep-mysqls-intersect-and-except-from-failing-by-chance) past `tmp_table_size` | 1.4 to 5.3 times; a [`where` on one](release-notes.md#return-the-right-rows-of-intersect-and-except-on-mysql) 0.5 to 1.8 s for 1 ms |
  | Tests an indexed `Float`: [`x == 0.0`, or `x == wanted` of a header parameter](release-notes.md#find-both-zeros-of-a-float-where-mysql-reads-an-index-in-order), [`x in r`, or an `any` that compares two](release-notes.md#compare-two-float-columns-anywhere-on-mysql); groups by one | about 0.1 s for 1 ms where many rows hold the value or the table is large; the groups 2.2 times |
  | Divides each row [by a field](release-notes.md#an-int-division-fails-on-a-zero-divisor-on-mysql-too) or [a `Float`](release-notes.md#a-float-division-fails-on-a-zero-divisor-on-mysql-too); [`add_months`](release-notes.md#add_months-fails-where-its-result-is-no-pietto-date) | up to 2.3 times; `add_months` 6 times, 2 s for 0.4 s over 1,000,000 rows |
  | A window over a [frame after the current row](release-notes.md#give-an-empty-frame-on-mysql-over-a-relation-of-one-constant-row) | 1.3 to 2.3 times |
  | [`max(x)` or `min(x)` over a `rows` frame of a window ordered by `x`](release-notes.md#find-min-and-max-of-a-mysql-window-ordered-by-the-same-value) | 13 times for a frame of 100 rows; from the current row to the end 5.8 s for 11 ms over 10,000 rows, growing with their square: write `order by x desc rows unbounded preceding` |
  | A `full join` whose [`where` compares columns of both tables](release-notes.md#keep-the-condition-of-an-outer-join-on-mysql-when-a-reader-compares-its-columns) | 3.4 s for 25 ms where the `on` matches many rows; write `inner join`, which gives the same rows |
  | Project: tests a value such as [`price * (100 - coalesce(off, 0))`](release-notes.md#a-condition-on-a-sum-still-makes-an-inner-join-of-a-mysql-left-join) of the table that a `left join` adds | 10 times and more; write `inner join` there, which gives the same rows |
  | Project: [`add_months`](release-notes.md#a-condition-on-a-sum-still-makes-an-inner-join-of-a-mysql-left-join) of a value that a LEFT or RIGHT JOIN adds from a relation with a filter and no field that is never None | 1.6 s for 0.05 s over 2,000 and 20,000 rows: select the key of that relation as well |
  | [`lower` and `upper`](release-notes.md#mysql-lower-and-upper-return-the-whole-text) | up to 5 times; an index on `(LOWER(email))` is not used |
  | [`save_recoverable`](release-notes.md#save-the-rows-that-execute-returns-with-save_recoverable) of an `intersect all` or `except all` | 19 to 31 s for less than 1 s with some hundred equal rows, past the 10 s limit: use `save` |

- **Other times.** The PostgreSQL routes run a [very large statement without JIT](release-notes.md#run-large-postgresql-statements-without-jit):
  one that failed after 200 s takes 3, and one over 40,000,000 rows 12.2 s for 5.0. Loading a bundle takes
  [as long as a compile](release-notes.md#a-query-bundle-carries-what-the-compiler-read-and-a-load-compiles-it).
- **Accepted now.** More [Decimal arithmetic](release-notes.md#a-computed-decimal-has-one-type-on-every-database),
  [constants](release-notes.md#top-level-constants-in-projects), [parameters](release-notes.md#header-parameters-stand-wherever-a-literal-can),
  [`varchar` and `char` columns](release-notes.md#name-varchar-charn-and-mysql-text-columns-in-an-emission-contract),
  [forms beside JOINs](release-notes.md#scalar-forms-wherever-a-join-query-has-a-condition) and
  [SQLite forms](release-notes.md#joins-arithmetic-and-sums-in-sqlite-single-files). New commands:
  [`explain --lineage`](release-notes.md#column-lineage) and [`contract`](release-notes.md#draft-and-check-emission-contracts-offline);
  new block: [`check`](release-notes.md#declare-data-rules-with-check-blocks); new extra: [`analytics`](release-notes.md#install-the-python-analysis-libraries-together).

## Moving from 0.2.6 to 0.2.7

- Keep the original environment for old bundles and saved jobs. In a new
  environment, install `pietto==0.2.7` with the [extras](interop.md#installing)
  you use. Check the pandas and Polars pins, restart the editor server and
  recompile from source.
- Check each project and emit its SQL for each target. Review
  [integer arithmetic and Decimal result widths](numeric-types.md),
  especially near overflow and for all-NULL groups. Update snapshots
  for independent sort-key errors, [left join warnings](../examples/README.md#which-customers-should-stay)
  and suggestions to use a grouped alias.
- If a package changes, verify its source and update the
  [dependency pins](project-package.md#laying-out-a-package-root-project)
  up to the root. Pietto projects have no separate dependency lock file.
- Verify declared unique keys before relying on them. The PostgreSQL
  and MySQL execution routes offer `verify_keys=True` for qualifying
  joins with aggregates. The default remains off.
- Keep `change` out of read-only workflows. Inspect one block at a time
  with `emit-change`. The [migration tools](../tools/pietto-review/README.md)
  have their own build and require fresh approval for revised proposals.

## Install and platforms

- **CPython 3.13 or later (`0.2.4`).** `0.2.4` dropped CPython 3.12, on
  which an installer may silently keep or pick `0.2.3`. Pin the version, as
  in `python -m pip install "pietto==0.2.10"`, so that an install on an interpreter or
  platform without a `0.2.10` wheel fails instead
  ([installing a release](project-package.md#installing-a-release)).
- **Four native wheels and no sdist (`0.2.4`).** The wheels are for Linux
  x86-64 and aarch64 with glibc 2.28 or later, macOS arm64 11.0 or later
  and Windows x86-64. Free-threaded CPython, other Python implementations,
  musl, glibc before 2.28, macOS before 11.0, macOS x86-64 and Windows
  arm64 may get `0.2.3` or nothing. PyPI provides no source distribution
  for these native releases
  ([native wheels](release-notes.md#native-wheels-for-four-platforms-and-no-sdist)).
- **What is verified (`0.2.3`, `0.2.4`).** The compiler and CLI are
  qualified with CPython 3.13 and 3.14 on Linux x86-64; `0.2.4` dropped
  the CPython 3.12 cells. Linux aarch64 and macOS arm64 install and are not
  verified. Windows x86-64 is compile-only with CPython 3.13, as since
  `0.2.3`. [Both PostgreSQL routes](release-notes.md#the-postgresql-routes-refuse-on-windows-before-connecting)
  refuse on Windows before connecting. See the [platform table](spec/support-matrix-v1.md#interpreters-and-platforms)
  for all routes.
- **Extras (`0.2.4`).** The extras keep their names. Each `execute-*`
  extra pins PyArrow, and `execute-postgres-adbc` also
  `adbc-driver-postgresql`, since the wheel carries the PostgreSQL, MySQL
  and DuckDB clients and the ADBC driver manager; this replaces `0.2.3`'s
  pins of `psycopg[binary]`, `mysql-connector-python`, `duckdb` and
  `adbc-driver-manager`. As before, `arrow` pins PyArrow and each
  `interop-*` extra only its own library, so install an `interop-*` extra
  beside `arrow` ([Python interoperability](interop.md#installing)). Install
  each extra you use again with the new version, for example
  `python -m pip install "pietto[execute-postgres]==0.2.10"`. `antlr4-python3-runtime`,
  `psycopg`, `psycopg-binary`, `mysql-connector-python` and `duckdb` stay
  installed after an in-place upgrade. Check other packages before
  removing them.

## Python code

- **Removed names (`0.2.4`).** `parse_source(...).ast`, `pietto.semantic`,
  `pietto.ir`, `pietto.sql.emit_postgres_sql`, `pietto.generated` and
  `pietto.indentation` are gone and raise `ModuleNotFoundError`,
  `ImportError` or `AttributeError`; `0.2.3`'s documentation had marked
  them deprecated. Compile with `pietto emit-sql FILE --dialect postgres`
  or, for a project, `pietto.compiler.compile_sql(...)`, and read
  `parse_source(source).diagnostics` for diagnostics alone
  ([the removed names](release-notes.md#the-python-implementation-is-retired)).
- **The VS Code extension's sync script (`0.2.4`).** Its tool contract
  holds only in `0.2.3`
  ([the sync script](editor-lsp.md#the-sync-scripts-tool-contract-023-only));
  the wheel carries the alpha
  [vocabulary file](editor-lsp.md#the-vocabulary-file-alpha) instead.
- **Result classes (`0.2.4`).** `ResultBatch`, `ResultHandle`, `SavedRead`
  and `VerifiedExport` are classes of the extension module, with the same
  names, signatures and data; a `VerifiedExport` behaves differently as a
  Python object
  ([known differences](release-notes.md#known-differences-from-023)).

## Bundles, saved jobs and processes

- **Never migrated (every release).** `load_bundle` refuses a bundle made
  by an earlier release with PIE-R1005, and every call but `inspect_job`
  refuses such a saved job with PIE-R1009 `job_code_mismatch`. Restart every
  process that imported Pietto once the new release is installed.
  Recompiling, reading saved results and running again stay apart:
  recompile from source to make new records, read retained bundles and
  saved jobs in an exact environment of the release that made them, and
  run again as a new database execution
  ([installing a release](project-package.md#installing-a-release),
  [bundles and saved jobs](spec/compatibility-policy-v1.md#bundles-and-saved-jobs)).
- **Job locks (`0.2.5`).** In `0.2.4`, opening a SQLite file in another
  thread could make a just-released lock appear busy. A new claim now
  waits for that check to finish. Keep handling PIE-R1009 for a lock
  another caller still holds ([job lock repair](release-notes.md#a-job-lock-that-the-process-released-is-free)).

## Source, SQL and projects

- **`pietto fmt` (`0.2.3`).** `fmt` normalizes the spaces inside a line, so
  where `pietto fmt --check` runs, run `pietto fmt --write`, or
  `pietto fmt --write --project ROOT`, once; the program does not change.
- **Joined aggregates (`0.2.3`).** Check and emit again: an aggregate over
  a JOIN that could count a row twice is refused, with PIE-S2333 in a
  project and PIE-S2381 in a single file
  ([grouped queries](release-notes.md#a-grouped-query-is-keyed-by-its-group-by-items)),
  and so is an aggregate over the `Float` side of an `on` that compares a
  `Float` with an `Int` or `Decimal` key
  ([the `Float` key repair](release-notes.md#a-float--an-int-or-decimal-key-no-longer-matches-the-key)).
- **MySQL SQL (`0.2.3`).** Compare the MySQL SQL you keep: single-file
  `Timestamp` values are `DATETIME(6)`, `nullif` of `Timestamp` values,
  and of `Date` values in single files, keeps its type, single-file `year`
  is a signed `BIGINT`, and a project `count` of a `Float` operation
  computes its argument. Under a tight `resource_limits.sql_bytes`, such a
  project query that verified before can be BLOCKED
  ([against 0.2.2](release-notes.md#breaking-changes-and-repairs-against-022)).
- **Premises of the server routes (`0.2.9`).** Replace `verify_keys` on
  `PostgresDeploymentPremise` and `MySQLDeploymentPremise`: `verify_keys=False`
  is `verify="trust"`, and `verify_keys=True` is `verify="data"`, which also
  checks the fields that are never `None`. The new default, `verify="catalog"`,
  refuses an attempt whose query relies on a NOT NULL or a unique key that the
  database's catalog does not prove ([Premise
  verification](execution.md#premise-verification)).
- **Workspaces (`0.2.9`).** `create_workspace` now creates a workspace of
  format v8, which keeps [why a run
  failed](execution.md#why-a-saved-or-relayed-run-failed). An earlier Pietto
  refuses it with `PIE-R1009`, so let each environment use workspaces of its
  own. A v7 workspace still opens.
- **Exact numbers (`0.2.9`).** A number with a dot is an exact `Decimal`:
  `0.5` was a `Float`. A result of such numbers, `Int` and `Decimal` values
  reaches Python as `decimal.Decimal`. Beside a `Float` its value is the same as
  before. So is that of a quotient such as `5.0 / 9`, except in a MySQL file, which
  cut it to about nine decimal places and now reads the nearest binary value; a
  `Float` compared with such a quotient there can change sides. Where a query needs the
  binary value itself, write `Float(0.5)`: in a SQLite single file, which has no
  `Decimal`, and for a saved result whose column must stay a `Float` ([Number
  literals](language.md#number-literals)).
- **The place of `None` in an order (`0.2.9`).** `None` sorts last in both
  directions on every target. Review each ascending `order by` for MySQL and each
  descending one for the other targets whose key may be `None`, in relations,
  windows and `string_agg`, above all beside a `limit` or a `row_number()`; write
  `nulls first` after the key to keep the old rows
  ([The place of `None` in an order](language.md#the-place-of-none-in-an-order)).
- **Rows that tie in an order (`0.2.9`).** A `limit`, a `row_number`,
  `ntile`, `lag`, `lead`, `first_value`, `last_value` or `nth_value` window, an
  aggregate over a `rows` frame, a `string_agg` and a `collect` are refused where
  the rows that tie in their order could change the result, with PIE-S2389,
  PIE-S2104 or PIE-S2804. Check each project; each message names the fields that
  end the order. The rows of a query that you change this way are among those that
  it could return before
  ([Rows that tie in an order](language.md#rows-that-tie-in-an-order)).
- **DuckDB contracts (`0.2.3`).** A DuckDB emission contract names release
  `2.0.1`; one that names `2.0.0` is BLOCKED with PIE-B1003
  `target_release_mismatch`.
- **`min` and `max` of a `let` in a `schema_version = 1` project
  (`0.2.3`).** They are typed as aggregates, as in a single file, so a
  projection without an aggregate beside one, as `z = amount` beside
  `m = max(w)`, is PIE-S2312.
- **`explain --project` (`0.2.5`).** It writes
  `pietto.project-relation-columns.v1` for every project
  ([project relation columns](spec/project-relation-columns-v1.md)).
  `pietto.project-explain.v1`, the evaluation of `[capability_environment]`,
  whose structure alone is still checked, and the pg_trgm and pgvector
  catalogs are gone; to pin a package, use
  [`pietto package pack`](project-package.md#laying-out-a-package-root-project).
- **Package-root projects (`0.2.5`).** `check --project` checks a
  `schema_version = 4` root with its whole package tree, which `0.2.4`'s
  `explain --project` parsed without checking, so run it once. A root may
  leave out its own `[package] sha256`; one that keeps it needs a new pin
  after `fmt --project --write` changes a module, and every
  `[[dependencies]]` pin stays mandatory
  ([an optional root package pin](release-notes.md#an-optional-root-package-pin)).
- **Window count literals in a project (`0.2.6`).** A project refuses an
  `ntile` count, a `lag` or `lead` offset or an `nth_value` position
  written as an `Int` literal above 9223372036854775807 with PIE-S2104, as
  a single file does, and the error blocks every table and query of the
  project; write the literal within the signed 64-bit range
  ([window count literals](release-notes.md#window-count-literals-beyond-signed-64-bits-in-a-project)).

## Execution

- **Native clients (`0.2.4`).** The [implementation notes](release-notes.md#the-python-implementation-is-retired)
  restate three contracts. Pietto supplies CLI usage text for supported
  Python versions, checks server certificates with its own TLS clients
  and uses the wheel's SQLite for files, the job store and reference sinks.
  The restatement itself requires no changes. Check the repairs below.
- **`mysql_rows` certificates (`0.2.4`).** `mysql_rows` trusts only the
  caller's `ca_file`, no longer the system's CA store as well, and refuses
  a server certificate that names the host only in its common name
  ([`mysql_rows`](release-notes.md#mysql_rows-trusts-only-the-callers-ca-file)).
- **SQLite (`0.2.4`).** `sqlite_file` and the job store run and check the
  wheel's own SQLite, so on Linux x86-64 the interpreter's SQLite no longer
  matters, and a SQLite file that the calling process itself holds open is
  refused.

## Scripts that compare outputs

- **Expected outputs (`0.2.3` to `0.2.6`).** Update the expected
  diagnostics, JSON and SQL of scripts that compare them exactly. `0.2.3`
  gave some refused programs other codes, details or locations, MySQL
  reader refusals PIE-R2007 or PIE-R3004, and LF line ends on Windows CLI
  stdout; after a syntax error, `0.2.4` can report other diagnostics with
  the same codes; `0.2.5` rewords several refusals
  ([against 0.2.4](release-notes.md#breaking-changes-and-repairs-against-024));
  and `0.2.6` rewords the import hints of PIE-S2103 and PIE-S2705 and the
  error of an `--all` selection that matches no owner
  ([against 0.2.5](release-notes.md#breaking-changes-and-repairs-against-025)).
  A release's notes list the differences known when it is made, and a
  later release's notes list one found afterwards. `0.2.6`'s notes add
  three ([the PostgreSQL routes on Windows](release-notes.md#the-postgresql-routes-refuse-on-windows-before-connecting),
  [the `pietto lsp` traceback](release-notes.md#pietto-lsp-writes-no-traceback-after-an-internal-error),
  [documentation corrections](release-notes.md#documentation-corrections)):
  since `0.2.4`, `postgres_adbc` on Windows refuses with PIE-R2003
  where `0.2.3` gave PIE-R3999, and `pietto lsp` writes no traceback after
  an internal error; and `0.2.5` dropped more refusals of
  `explain --project` with the evaluation of `[capability_environment]`
  than its notes name.
- **Known differences (`0.2.3`, `0.2.4`).** Beyond the items above,
  `0.2.4` lists the inputs and behaviours that differ from `0.2.3`, among
  them nesting limits, the ADBC driver's `RECORD` check, a DuckDB error
  after the first chunk, which comes before any batch, and when
  `pietto lsp` answers
  ([known differences from 0.2.3](release-notes.md#known-differences-from-023)),
  and `0.2.3` states three nesting bounds
  ([upgrading from 0.2.2](release-notes.md#upgrading-from-022)).

## Staying on an older release

`pip install "pietto==0.2.9"`, `"pietto==0.2.8"`, `"pietto==0.2.7"`, `"pietto==0.2.6"`, `"pietto==0.2.5"`, `"pietto==0.2.4"`, `"pietto==0.2.3"` or
`"pietto==0.2.2"`, with an extra as in
`pip install "pietto[execute-postgres]==0.2.5"`, keeps that release's
behaviour. `0.2.3` is the last release for CPython 3.12.

See the checklists for [0.2.9](#moving-from-028-to-029) and
[0.2.8](#moving-from-027-to-028), `0.2.7`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-026)
and [upgrading steps](release-notes.md#upgrading-from-026), `0.2.6`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-025)
and [upgrading steps](release-notes.md#upgrading-from-025), `0.2.5`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-024)
and [upgrading steps](release-notes.md#upgrading-from-024), `0.2.4`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-023)
and [upgrading steps](release-notes.md#upgrading-from-023), and `0.2.3`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-022)
and [upgrading steps](release-notes.md#upgrading-from-022).
