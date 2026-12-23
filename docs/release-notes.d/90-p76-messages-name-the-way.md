### Messages name the rule and the way past it

Diagnostics and blockers that named the place but not the fix now say what
the rule is and how to write the query instead. A way that a message names
keeps the rows the query wrote; a query that breaks a second rule gets that
rule's message next. Where no way exists today, the message or the page that it
names says so. Codes, severities, order and SQL are unchanged, but for the
blockers of a JOIN and the INNER JOIN below; the message, the JSON `suggestion`
(now set for most of them) and, for some blockers, the location change.

- PIE-S2315 states the rule of `sum` and `avg`: a field, or fields joined by
  `+`, `-` and `*`, with a number literal only in an `Int` or `Float` result,
  and names the ways past it that the argument, a `let` name read as its
  value, can take: for such algebra, fields alone, such as `sum(p - p * d)`
  for `sum(p * (1 - d))`, a `def` over the fields, or a staging query; for a
  conditional whose `else` is `None`, the staged column `v = x if test else
  None`; for another argument with a type, the staging query alone. An
  argument without a type gets the cause that PIE-S2105 gives outside an
  aggregate, such as a `/` that reads a `Decimal`, a `Decimal` beside a
  `Float` or the two types of a conditional's branches (`sum(p if flag else
  0)`), and the message says that no sum or average of it exists yet.
- PIE-S2314 names an alias with the type it stands for
  (`got Money (Decimal(15, 2))`, in single files and projects) and, for a
  `Float` or `Decimal` generator sum, the staged column
  `x if test else None`.
- PIE-S2105 names both types of a comparison, a conditional's branches and a
  `Decimal` beside a `Float` (beside a `Float` literal, the way past the
  missing Decimal literal; beside any other `Float`, that no form mixes them);
  arithmetic on a `Date` or `Timestamp` names the functions that read its
  parts, `add_months` and `months_between`, and says that no interval exists;
  `Float(x)` of a `Decimal` says that no conversion from `Decimal` exists,
  and a `Float(x)` or `Text(x)` refusal no longer suggests the form it
  refuses.
- PIE-S2103 and PIE-S2102 suggest the one function or visible field a
  misspelled name is close to (``Unknown field: c.c_mktsegmnt; did you mean
  `c.c_mktsegment`?``), in single files and projects; the functions are the
  builtins, the aggregates, the window functions and the `def`s that the
  call's file declares or imports, and a name that is one of them gets no
  guess. Neither does a name, in any letter case, of the SQL functions that
  Pietto lacks and that are near a Pietto name of another meaning, a closed
  list of each name of the four engines' catalogues that would otherwise get
  a guess of another meaning, and `dow`, `doy` and `eomonth`, which are in
  none of them (`bin`, `date_eq`, `date_ge`, `date_gt`,
  `date_in`, `date_le`, `date_lt`, `date_mi`, `date_ne`, `date_out`, `dow`,
  `doy`, `eomonth`, `in`, `int2le`, `int4le`, `int8le`, `ln`, `log`,
  `loread`, `ltrim`, `mad`, `map`, `pow`, `power`, `rand`, `row`, `rpad`,
  `rtrim`, `sem`, `to_number`, `wavg`); `cast`, `mid` and `btrim` name the
  Pietto spelling. PIE-S2103 also explains `epoch`, `date_diff` and the
  other time functions Pietto lacks, `SECOND(ts)` (write `second` in
  lowercase), and `Int(x)`. A window over a grouped query that partitions by a computed `let`
  that is one of its GROUP BY keys says to stage the key in an earlier query.
- PIE-S2318 says to group the field or, where `max` takes its type, to
  aggregate it, PIE-S2308 in a WHERE names
  `having`, PIE-S2319 and PIE-S2312 name a later query without `group by`,
  PIE-S2330 for `let year = year(day)` says that the name hides the function,
  PIE-S2343 names each operand's type with its Decimal precision and scale, and
  PIE-S2369 and PIE-S2803 name the relation to read or the one layer to collect.
- PIE-S2321 is no longer reported for an ORDER BY of an output whose aggregate
  PIE-S2315 refuses.
- PIE-S2333 names a `/` that reads a `Decimal` and a `None` output, which a
  project leaves without a type, over the rows of a JOIN too, and for the
  quotient the single file and, where it reads an aggregate, the earlier query
  that selects the aggregates. Its
  fan-out cause names only the JOINs that can repeat the rows the aggregate
  reads (an INNER or LEFT JOIN matched on a unique key of its own input no
  longer appears) and ends with the two-level route of PIE-S2381. A project's
  PIE-S2381 names the JOINs by the same rule.
- PIE-B1003 `comparison_type_pair_not_admitted` says that a header parameter of
  the field's type stands in for a literal beside a `Date` or `Decimal` field (on
  MySQL in a query that reads one source with no clause but `where`), and PIE-B1005
  `decimal_comparison_parameter_conflict` says that a project compares only
  Decimals of one precision and scale. Each names the single file for the rest.
- A call, list, chain, conditional or cast that a project statement with a JOIN
  refuses is one PIE-B1003 `join_shape_not_admitted_in_slice7` blocker at that
  form, without the `operator_not_implemented_in_slice6` and
  `scalar_projection_requires_later_slice` blockers that only followed from it.
  Its suggestion names the way for the place of the form: comparisons for a
  chain, a list or `same_value` that reads no relation; otherwise an earlier
  query or `let` block; and the single file for the types that a project takes in
  no such form. A `match_condition_not_in_row_domain` or
  `match_binary_operator_not_admitted` blocker names the way for the form in its
  JOIN `on`, and is no longer reported for an `on` without one.
- Each refusal of a FULL JOIN `on` says which equalities of fields the target
  takes, and names a key that is `None` where a test over one side fails and,
  for any other condition, a `union all`. For two types, which no project
  compares, it names the single file, and on PostgreSQL a header parameter in
  place of a literal.
- An INNER JOIN whose `on` tests a column that an earlier query computes by a
  comparison, `and`, `or`, `matches(...)` or a conditional of tests now emits
  in a project. It was PIE-B1002 `join_output_nullability_drift`.
- PIE-B1003 `scalar_meaning_requires_field_projection` is located at the FULL or
  CROSS JOIN, or the `where any(...)` or `not any(...)` filter before a JOIN,
  that it refuses, says that the statement reads a `Date`, `Timestamp` or `UUID`
  column through a JOIN, and names a way that the project emits: for
  `cross join x`, `inner join x on True`; for the filter, the `where` after the
  last JOIN, or an earlier query before a RIGHT or FULL JOIN, or a JOIN in a
  `let` block where it reads a header parameter; for a FULL JOIN, a `union all`.
- A new section of the project page writes these ways out, with an example of
  each: "Queries for what a project refuses".
- PIE-B1004 `decimal_aggregate_range_proof_missing` and
  `sum_int_aggregate_range_proof_missing` say which form a project emits, such as
  `sum(qty * 1)` and a conditional sum in three queries on MySQL, where the test
  may read a header parameter and the summed value may not. A message that names
  a single file says when that is no way: where the source uses a form that a
  single file refuses, such as an imported name, a header parameter or a set
  operation.
- PIE-R2002 `SQLITE_BUILD` says that the wheel's own SQLite is not the measured
  build, not that a driver or PyArrow is wrong.

The pages add the rule of `sum` and `avg` arguments, the MySQL
`div_precision_increment` of a Decimal `avg` or division (`mysql_rows` leaves
the server's value), the NULL-last order on MySQL, which a project query with a
JOIN admits calls and lists where, MySQL's header parameters of type `Date`,
`Decimal`, `Timestamp` and `UUID` only in a one-source query with no clause but
`where`, and PostgreSQL project SQL's `$n` order. The style guide no longer says
that MySQL emits no conditional sum and that a MySQL project emits no
conditional count and no `any` or `all` over a group.
