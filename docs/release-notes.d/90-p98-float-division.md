### A `Float` division fails on a zero divisor on MySQL too

`y / z` of `Float` values now fails its statement on MySQL where PostgreSQL's
fails: for a zero divisor, for which MySQL alone gives NULL, and for a quotient
of a non-zero value that rounds to zero, which MySQL alone gives as `0.0`.
MySQL SQL, in a project and in a single file, writes the quotient under a guard
whose first test raises error 1690 for the rounded quotient and whose second does
for the zero divisor ([`Float` division](../language.md#float-division)).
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
MySQL reads the guard's operands several times and merges relations, so single-file
SQL of a chain of relations that each divide the last one's column is
[too large](../language.md#statements-too-large-for-the-server) after seven, or after
four where each step divides twice or rounds, and refused with PIE-B1000.

MySQL projects now emit a `Float` `/` of two finite `DOUBLE` values wherever a
value may stand; they were BLOCKED with PIE-B1003 `float_division_not_admitted`.
An operand that reads a header parameter, a bind-safe `?` or another relation other
than by `scalar r.field` stays refused, since the guard writes each operand again,
as the entry on `Float` arithmetic states. So does one whose
`scalar` reads an `intersect` or `except` without a `Float` through a relation that MySQL
merges, and one that is a `percent_rank` or `cume_dist` result.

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
