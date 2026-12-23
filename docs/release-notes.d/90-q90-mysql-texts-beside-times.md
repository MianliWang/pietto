### Compare a `Date` or a `Timestamp` with texts on MySQL without lost rows

In a single file, a query for MySQL 8.4 could silently lose rows, or return
others than PostgreSQL does, where it compares a `Date` or a `Timestamp` with a
text:

| Query | What happened |
|---|---|
| two texts that spell one time in two ways: `coalesce(day, due) == "2024-02-01" and coalesce(day, due) == "2024-02-01 00:00:00"`, also with an equality between them, as in `day == "2024-02-01" and day == coalesce(at, seen) and coalesce(at, seen) == "2024-02-01 00:00:00"` | no row: MySQL compared the two texts |
| a text with a time beside a `Date`: `day == "2024-02-01 12:00:00"` | the time counted, where PostgreSQL reads the date alone |
| a text with an offset: `at == "2024-02-01 12:00:00+02:00"` | MySQL moved the time, where PostgreSQL drops the offset |

The new SQL writes such a text in the type beside it, as `DATE '2024-02-01'` or
`TIMESTAMP '2024-02-01 12:00:00.000000'`, with the value that PostgreSQL reads.
A query keeps its SQL where all its texts beside times are written in full and
alike, such as only `"2024-01-01"` and `"2024-02-01"`: those were right. Emit the
SQL of any other such query again, and check results that you took from the old
one. The same indexes serve the new SQL.

`"24:00:00"`, a second 60 and an offset such as `+02`, which MySQL refused with
error 1525, now work as in PostgreSQL. A text that is no full date or time, such
as `"Feb 1, 2024"` or `"2024-02-01 12:00:00 UTC"`, is written as before, and so
is one beside an `Any` field or a field of a source without a shape: declare the
field `Date` or `Timestamp`. The SQL of projects and of the other targets is
unchanged. Details:
[texts beside a `Date` or a `Timestamp`](../language.md#mysql-texts-beside-times).
