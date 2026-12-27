### Read MySQL's unsigned integers, small integers and `YEAR`

A MySQL project reads each integer type as an `Int`: `TINYINT`, `MEDIUMINT`, `UNSIGNED` and `ZEROFILL` columns of every
width, and `YEAR`. `pietto contract draft` writes them, and the arithmetic is that of an `Int`:

```pietto
# id BIGINT UNSIGNED, qty INT UNSIGNED, made YEAR
query low:
    from stock
    where qty - 6 < 0 and made >= 2020
    select id, missing = 6 - qty, made
```

Before, the contract had no storage for such a column, so a draft left it out, and by hand MySQL ended
`qty - 6` with error 1690 below 0 and read `made = 24` as the year 2024. Now the SQL computes with
`CAST(qty AS SIGNED)`, and gives the rows of a PostgreSQL `bigint`. Where MySQL compares the same values the
column stands as it is, so `where id == 7`, a JOIN, an `order by` and a `max` use its index.

A `BIGINT UNSIGNED` can hold values that no `Int` has. A statement that computes with one fails with
`int_overflow`, and one that returns it with `result_value_out_of_range`; no value wraps. A row with such a value
that a `where` leaves out fails nothing, also where MySQL tests a later condition first.

A new shape now also has a field for a `TINYINT` that is not `TINYINT(1)`, as an `Int`. For a source that has
an entry already, `pietto contract draft --replace NAME` writes it again.
A MySQL single file does not know the type of a column: write a contract for such a table.
[Emission rules](../project-package.md#mysql-integers) lists what the SQL does with each type.
