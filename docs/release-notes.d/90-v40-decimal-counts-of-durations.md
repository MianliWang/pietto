### Write a duration with decimal places

`microseconds(n)` to `weeks(n)` take a number with decimal places, in single files and
projects:

```pietto
query late_steps:
    from steps
    where stopped - started > hours(1.5)
    select:
        id
        due = started + minutes(7.5)
```

- The number is exact: `seconds(1.5)` is 1,500,000 microseconds on every target that emits
  a `Duration`, and its SQL is that of `microseconds(1500000)`. `days(2.0)` is `days(2)`, by
  which a `Date` moves too.
- It may be a calculation of numbers, a `let` of one or a `Decimal` constant, such as
  `GRACE: Decimal(3, 1) = 1.5`, which `--set GRACE=2.5` changes.
- `seconds(0.0000001)` is PIE-S2104, since a `Duration` holds whole microseconds: Pietto does not
  round it, as Python does. A `Decimal` or `Float` column is no count (PIE-S2104), and the
  message says that only a number that the query writes may have decimal places.
