### Divide and average durations

A `Duration` divides by an `Int`, and `avg` takes one, on PostgreSQL and MySQL in files
and projects and in DuckDB and SQLite projects. A SQLite single file divides one, too:

```pietto
query response_times:
    from tickets
    group by team
    select:
        team
        usual = avg(answered - opened)
        per_message = sum(answered - opened) / sum(messages)
        half = max(answered - opened) / 2
```

- The result is a `Duration`: the whole microsecond nearest to the exact quotient, half a
  microsecond away from zero, the same on every target. No target's own `AVG` is used,
  which rounds earlier or computes in binary floating point, and each `/` in the SQL divides
  exact numbers, whose quotient is rounded once. The sum of an average
  may leave the range of a `Duration`: only its result has to fit, and always does.
- `avg` stands in groups, over windows with every frame, in `having` and inside a larger
  expression, takes a conditional such as `avg(d if paid else None)`, and is `None` for no
  values.
- A divisor of 0 fails the statement with PIE-R3003 and the new detail
  `duration_division_by_zero`; a `Duration` of `None` divided by 0 is `None`. Write
  `d / nullif(n, 0)` for a `None` in such a row. Where you run the SQL yourself,
  PostgreSQL, DuckDB and SQLite show `Pietto Duration division by zero`, and MySQL ends
  with error 1690 over a sum that begins with `1 + ~`.
- Each `/` rounds to a microsecond: `d / 6` rounds once and `d / 2 / 3` twice.

`check` refused each of the three before, with PIE-S2315: no difference of two times had a type.
Python's `td / n` rounds a half to the even microsecond, Pietto away from zero. The
suggestions of the PIE-B1003 details `aggregate_not_admitted` on DuckDB and SQLite, and
`window_not_admitted` and `expression_not_admitted` on SQLite, name the `Duration` now.
