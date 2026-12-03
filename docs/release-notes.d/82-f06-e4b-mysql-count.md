### MySQL project `count` of a `Float` operation computes its argument

- Breaking: MySQL project SQL now writes the argument of each `count`
  of a `Float` operation in [E4B's cells](../language.md#mysql-float-wider-cells)
  as `CASE WHEN TRUE THEN e END`, so the `count(-x)` of a nullable `Float`
  field that `0.2.2` emitted as ``COUNT((-`s0`.`x`))`` is now
  ``COUNT(CASE WHEN TRUE THEN (-`s0`.`x`) END)``. Its count is the same.
  The owner authorized this change of the public SQL as an item of its own
  (Phase82 M1-4, 2026-12-03).
- MySQL may count a row without computing an argument that it types
  non-nullable, as over the `DOUBLE NOT NULL` column of a `Float` field or
  one that a `Float | None` declaration describes, which the contract
  allows, where PostgreSQL computes the argument and fails the statement
  with SQLSTATE 22003 if it leaves binary64. MySQL types the `CASE`
  nullable and so computes the argument on every row it counts, whatever
  the column's nullability, and fails the same statements with error 1690
  (SQLSTATE 22003).
- MySQL project emission therefore opens the `count`s that `0.2.2`
  refused for that reason (PL.82) and their neighbours (owner, 2026-12-03):
  a `count` of any operation of E4B's cells, that is a `+`, `-` or `*` of a
  `DOUBLE` field and a `Float` literal or of two such fields, the `-` of
  such a field, or one level of nesting of these (`(x * 2.0) + 1.0`,
  `-(x * 2.0)`, `x * (w + 1.0)`), whether its value is nullable or not,
  ungrouped or beside GROUP BY keys that are fields (`n = count(x * 2.0)`,
  `n = count(-y)`, `group by g`, `n = count(x * w)`), alone or beside
  other such `count`s (`n = count(x * 2.0)`, `m = count(w + 1.0)`), and
  such a `count` under a WHERE that is one comparison, or its `not`, of a
  `Float` literal with an operation of a field and a literal or the `-` of
  a field (`where x * 2.0 > 1.0`, `n = count(x - w)`). Each `*` keeps E4's
  underflow guard inside the `CASE`, and the WHERE filters in its own CTE
  below the count. These programs were BLOCKED with PIE-B1003
  `float_literal_operands_required` (`unary_sign_requires_int_operand` at
  a sign) and now emit; PostgreSQL emitted them before and its SQL is
  unchanged. Under `bind_safe_literals` a literal inside the `count` stays
  inline, as on PostgreSQL, since an aggregate argument is a specialized
  position, so such a `count` with no WHERE emits the same SQL under both
  policies; a WHERE literal becomes a bind-safe `?`, which no E4B cell
  holds, so a `count` under a WHERE stays refused there.
- A native run of 49 such statements, 31 of them the neighbours, on
  PostgreSQL 18.6 and MySQL 8.4.12 over E4B's chain C table, created once
  with its nullable-declared `DOUBLE` columns `NOT NULL` and once nullable
  and holding NULLs, its non-null ones `NOT NULL` in both, on 16 seeds of
  finite, overflowing and underflowing arguments, inner and outer
  operations, and overflows on rows a WHERE keeps or drops, gave each
  database's result equal to a float8 oracle in all 784 cells, both
  failing with 22003 in the same 191; the same MySQL SQL without the
  `CASE` returned a count in 140 cells where PostgreSQL failed.
- Kept refused, with the blockers they have without this note: a `count`
  under any other WHERE, such as one over two fields (`where x + w > 0.0`)
  or a field (`where id > 1`), beside an aggregate other than such a
  `count` (`count()`, `max(y)`) or a `let`,
  ordered, under HAVING, of a `let` name, a `count_distinct` and a
  composition. R2 `save_recoverable` and `recover` refuse the new forms
  with PIE-R1004 (`detail` `PUBLIC_R2_UNQUALIFIED_FORM`), as every E4B
  form.

Compatibility: these outputs of `emit-sql --project` with a MySQL target
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `count(-x)` of a nullable `Float` field in E4B's cell | `COUNT((-x))` | `COUNT(CASE WHEN TRUE THEN (-x) END)` |
| Status | a `count` above of a `+`, `-` or `*`, of a nesting or of a non-null value, or under such a WHERE | BLOCKED PIE-B1003 `float_literal_operands_required` (`unary_sign_requires_int_operand` at a sign) | VERIFIED, its argument under the `CASE` |
| JSON | the emission's `syntax` roles around such an argument | none | `aggregate_evaluate_open` (`CASE WHEN TRUE THEN `) and `aggregate_evaluate_close` (` END`) ([project JSON v2](../spec/project-cli-json-v2.md)) |

No diagnostic code is added and no other JSON shape changes.
