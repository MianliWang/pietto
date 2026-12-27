### Rows and counts that MySQL SQL got wrong

Three faults of MySQL 8.4, at its default settings, gave wrong rows without an error. SQL
that an earlier version emitted for MySQL has them; emit it again, run the new SQL in its
place, and check results that you took from the old one. PostgreSQL, SQLite and DuckDB
SQL was right.

| What the program does | What was wrong |
|---|---|
| A single file compares a `Decimal` field by `<`, `<=`, `>` or `>=` with a number below zero that is above the smallest step of the column, such as `price > -0.001` with two places, or `price > -0.5` with none. So does a file or a project that compares it with a column that has such a number in every row, as `floor = -0.001` in a table or a header parameter that a table selects, and a file where it stands beside another field that the query sets equal to the number, where an `Any`, `Int` or `Float` field is a DECIMAL column, or where the field is a `sum` of an `Int` that another table computes, as in `total > -0.5` | The rows with 0: `>` and `>=` left them out, `<` and `<=` took them |
| A single file compares an `Any` field by `==`, `in` with one option or `same_value` with a field of another type, and one of the two columns has an index, or MySQL makes one for a table that it stores | Rows that match were missing: a DATE beside an `Int`, also beside `day = 20240101` in every row of a table, a TEXT or a BINARY beside a `Decimal`, a DECIMAL beside a `Text`, a DOUBLE beside a whole number beyond 9007199254740992. A JOIN lost them, and `not any(...)` kept rows that it had to drop |
| A single file tests an `Any` field that stores JSON with a chain, such as `1 <= code <= 9` | Rows with a JSON text or list, which `code >= 1 and code <= 9` leaves out |
| A file or a project counts by `count_distinct` a value that is None in every row because of an `any(...)` that reads no field of the row, such as `late = 1 if any(o.id == 3 for o in orders) else None`, because of a test of `now()`, or because a header parameter has no value | The count was 1 and not 0; for `count_distinct(late, day)` it was the number of different days |

The new SQL writes such a number as `CAST((-0.001) AS DECIMAL(3, 3))`, such a column as
`COALESCE(floor)` and such a count as `LEAST(COUNT(x), COUNT(DISTINCT x))`. An index of a
`Decimal` field serves as before, but in `same_value(price, -0.001)`, which is now written
`COALESCE(price) <=> ..` and uses none. A number between -1 and 0 with more than 30 decimal
places, more than MySQL holds, is now refused there with PIE-B1000.

A comparison of an `Any` field with another field has the length of the ``a = b AND
COALESCE(a = b)`` of `0.2.8`, but its first test names one column alone: ``a = (b + 0)``
beside an `Int` or a `Decimal`, ``a = CAST(b AS DATE)`` beside a `Date`, and
``COALESCE(a) = b`` beside a `Text`, `Bytes` or `UUID`. So MySQL uses an index of the
`Any` beside a number, a date or a time, an index of the other field beside a text, and
none where both fields are `Any`: over 100,000 rows a lookup of one value by the other
index takes 20 ms and not 1. A JOIN of two tables takes the time of `0.2.8`. A statement
that reads four or more by such tests, or three by a test of two `Any` fields or of a
`Float`, can take over 10 s for 20,000 rows each, where MySQL first pairs all rows of
two tables that no test ties. Two `Any` fields, or an `Any` and a `Text`, compared
beside `or` take 10 s in an `any(...)` and 30 in a JOIN, where `0.2.8` took 0.2. In a
statement with an `order by`, a `min` or a `max` an `Any` beside a number has two bounds
before the test, by which a JOIN with an `Any` that stores a DATE tests every pair of
rows: 20,000 rows beside 20,000 took more than 10 s. Declare the type of the field in
the shape of its source, and the comparison uses each index again.

An `any(...)` in an output, a key of `order by`, a conditional or beside `or`, or one
that holds a `not any(...)`, which MySQL runs again for each row, each `any(...)` inside
such a one or inside a `not any(...)`, and the search of an `asof` JOIN by an `Any`
still look their rows up by an index, over a source as over a table of the program. A
test of an `Any` and a number, a date or a time by `==` or `same_value` beside `or` uses
the indexes of both fields, and `not (a != b)` of these is written as `a == b`. A table
that JOINs two others by an `Any` and is read by another JOIN or an `any(...)` ends in
`LIMIT 18446744073709551615` where an index of the other field would have to find its
rows: MySQL computes it once for the statement, 0.14 s for 20,000 rows as in `0.2.8`,
and also where the query needs one of its rows, which took 0.3 ms and takes 50. The same
holds for a table with a JOIN that a `left join` compares with an `Any`. A statement
that holds a value or a test which can fail, such as `u.n * 1000`, has no such table,
but in the `select` of the query itself: MySQL would compute it for rows that the query
does not read. There 20,000 rows can take over 10 s. Beside any test of an `Any` MySQL
may now compute such a value for a row that the query does not need, and fail with error
1690 where `0.2.8` gave rows, and the other way round: put the condition into the test,
`(u.n * 1000 > 5 if -1000000 < u.n < 1000000 else False)`, or declare the types. This
holds for a value of a `select` beside `order by` and `limit` too, such as `x = 10 / w`
with `limit 3`: write `10 / w if w != 0 else None`, or take the `limit` in one table and
divide in the query that reads it. The SQL
has a second subquery for the rows that a lookup may miss, which runs where the two
fields store values of two kinds, such as an `Any` that stores a DATE beside one that
stores an integer. It reads the whole other table for each row: 20,000 rows beside
20,000 took 36 s. One case has no such lookup: an `any(...)` over the last of a long
chain of tables, each of which tests its rows by an `any(...)` over the one before,
where `0.2.8` took 0.1 s and the new SQL takes 50. Declare the types of both fields
there. MySQL reads a TEMPORARY table once in a statement, so where a source names one,
such a test now fails with error 1137 until both types are declared. The lookup trusts
the places that a shape declares: a DECIMAL(20,5) column declared `Int` can miss a row
beside a DOUBLE of 15 or more digits.

A test that holds an `any(...)` within another `any(...)` is now written once, so that a
program of many such levels that PIE-B1000 refused for the size of its SQL can emit. The
other way round, a chain over an `Any` such as `1 <= code <= 9` writes its value twice, so
that 14 chains inside one another are refused for that size.

The JSON of a project's emission has six new roles, `aggregate_least_open`,
`aggregate_least_separator`, `aggregate_least_close`, `constant_coalesce`,
`constant_coalesce_open` and `constant_coalesce_close`. Details:
[comparisons of two types on MySQL](../language.md#mysql-comparisons-of-two-types) and
[aggregates](../language.md#aggregates-and-grouping).
