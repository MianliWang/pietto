### A `Float` division fails on a zero divisor on MySQL too

`y / z` of `Float` values now fails its statement on MySQL where PostgreSQL's
fails: for a zero divisor, for which MySQL alone gives NULL, and for a quotient
of a non-zero value that rounds to zero, which MySQL alone gives as `0.0`.
MySQL SQL, in a project and in a single file, writes the quotient under a guard
whose first test raises error 1690 for the zero divisor and whose second does
for the rounded quotient ([`Float` division](../language.md#float-division)).
To get `None` instead, test the divisor:

```pietto
shape Sample:
    y: Float
    z: Float

source samples: Sample = mysql.table("samples")

query ratios:
    from samples
    select ratio = y / z if z != 0.0 else None
```

A single-file `Float` `/` that MySQL computes as a DECIMAL, such as
`amount * 1.0 / quantity`, keeps its digits. `Decimal` division is unchanged.
The guard writes its operands again, so single-file MySQL SQL with a
`Float` `/` is longer, and a long chain of quotients now passes the limit of
100,000 expression nodes and is refused with PIE-B1000: more than about 110 in
one relation, or 4 to 10 where each step reads the last value more than once,
as `round` and MySQL's own `NULLIF` do. MySQL merges relations, so a chain of
relations that each divide the last one's column once is refused after six to
eight of them, or after four where each step also calls `nullif` and three where
it rounds. Steps that divide twice leave fewer: four of `x / p / q` and two of
`round(x / p / q)`. Divide through `let` names in one relation instead.

MySQL projects now emit a `Float` `/` of two finite `DOUBLE` values wherever a
value may stand; they were BLOCKED with PIE-B1003 `float_division_not_admitted`.
That refusal remains for an operand that reads a header parameter, a bind-safe
`?` or another relation, since the guard writes each operand again, and for
quotients nested three deep. Its suggestion now gives the way that works: select
the operand as a column of an earlier query, or of a `let` block where it reads a
header parameter, and write that column in its place. In a SELECT item, a `where`
or another `let`, a `let` can name the operand too, unless it reads a relation by
`scalar`, `exists` or `in`. An `order by` key names the whole quotient in a `let`.

A `Float` operation that fails at run time is still `PIE-R3003`, and its
`detail` now names what failed on `postgres_rows`, `postgres_adbc`,
`mysql_rows` and `duckdb_arrow`: `float_division_by_zero`, `float_overflow` or
`float_underflow`. The servers' routes give no word where the statement holds
another operation that can raise the same error, such as an `Int` division on
PostgreSQL, and PostgreSQL gives an overflow and an underflow of a `*` or `/`
one SQLSTATE, so neither has a word there
([errors](../execution.md#errors)). On `duckdb_arrow` these words
replace `DUCKDB_FLOAT_OVERFLOW` and `DUCKDB_FLOAT_UNDERFLOW`, and the check's
own message for a zero divisor now shows the test above.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, a `Float` `/` | `a / b`, NULL for a zero divisor | a guarded quotient, error 1690 |
| `emit-sql --project`, MySQL, a `Float` `/` | BLOCKED PIE-B1003 | VERIFIED, the guarded quotient |
| `failure.detail` of `duckdb_arrow` | `DUCKDB_FLOAT_OVERFLOW`, `DUCKDB_FLOAT_UNDERFLOW` | `float_overflow`, `float_underflow` |
| `failure.detail` of the PostgreSQL and MySQL routes for a `Float` failure | `None` | a word, where only one failure is possible |
| Project JSON, the R05 evidence of a `Float` `*` | `overflow` | `overflow`, `underflow` |
| Project JSON, the R05 evidence of a PostgreSQL `Float` `/` and `%` | none for `%`, `overflow` for `/` | `division_by_zero` for `%`; `overflow`, `underflow`, `division_by_zero` for `/` |
