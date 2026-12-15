### MySQL projects can truncate dates, shift months and reuse the statement clock

`date_trunc("month", d)` keeps a `Date`. Truncating a `Timestamp` also
supports hours and minutes and returns `DATETIME(6)`. Calls can nest.
`add_months(d, n)` uses MySQL's end-of-month rule, so January 31 moves
to February 29 in a leap year. `now()` and `date_of(now())` use the same
UTC statement time in SELECT expressions and WHERE predicates.

`lag` and `lead` accept static text defaults on a `VARCHAR` using
`utf8mb4_0900_bin` with NO PAD. The column's length and the literal's
UTF-8 byte length must each be at most 512. A larger result can change
the wire type when the query reads it from a derived table.
