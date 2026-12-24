### Refuse MySQL sums and averages of `Decimal` values that MySQL clamps

MySQL keeps a `DECIMAL` that it stores in at most 65 digits and clamps a
larger one without an error: the running total of a grouped `SUM` or
`AVG`, a window `SUM`, a `SUM` that a CTE, a derived table or a UNION ALL
holds, and an `AVG`, which has 4 more decimal places than its values. On
MySQL 8.4.12 a grouped `sum` of a `Decimal(60, 0)` field gave a wrong total,
as did a sum of a column that another table computes from one, such as
`coalesce(b, a)`, and a window average of a `Decimal(62, 2)`. A MySQL single
file now refuses with PIE-B1000 a `sum` whose argument has more than 46
digits, with or without `group by` and over a window, and a grouped `avg`
of one, since fewer than 2^63 values of at most 46 digits always sum within
65. It refuses an `avg` without `group by` and a window `avg` of one with
more than 61 digits, since only those keep the average within 65 digits,
and a statement that reads a relation with such a sum or average. The
argument has the digits that a `Decimal(p, s)` field declares, also through
a type alias, 19 for an `Int`, a count and an `Int` `/`, those that MySQL
gives `+`, `-`, `*`, `coalesce`, a conditional, `abs`, `nullif`, `round`,
`lag`, `lead`, `first_value`, `last_value` and `nth_value`, those of the
narrower side for `%`, and for a column of another relation those of the
expression that writes it. A computed `Decimal` counts no more than the digits
of its type, at most 38 unless a wider field gives more, since its SQL fails
for a value past it, unless the value itself reads a `sum` of `Int` values:
`sum(price * (1 - discount) * (1 + tax))` over `Decimal(15, 2)` fields is emitted. A sum or average of a value of any other
kind is refused too. A bare `Decimal` declares no digits and adds none, so a sum or
average of a value that reads one, such as `coalesce(plain, a)`, keeps its
SQL unless the rest of the value already passes these limits, as it does
for a `Decimal(60, 0)` field `a`; MySQL can still clamp the SQL it keeps
where the digits or the decimal places of the bare field's column make the
value pass them. The limits hold for MySQL's default
`div_precision_increment` of 4: a session with a larger one can still get a
clamped average, and the [language
page](../language.md#aggregates-and-grouping) says which setting is safe.
These refusals come after every other refusal of a relation and say that no
MySQL form exists yet.

For `Decimal` sums and averages PostgreSQL, SQLite and project SQL are
unchanged.
