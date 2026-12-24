### Keep None and filters in MySQL membership tests

On MySQL, `VERIFIED` SQL could silently give wrong rows, also at default
settings:

- Over a `union distinct` relation holding a `None`, or one reading it,
  `x in r`, `x not in r`, an `any(...)` testing `is None` and a JOIN on
  `r.k == x or r.k is None` (also in `save_recoverable`) missed the None:
  MySQL looked it up in the set's key.
- An `any(...)` or `exists name` reading no field of the row it tests, also
  before a later JOIN or over a capturing let that reads none of its fields,
  made MySQL drop the filter of an `in` or `any(...)` beside it: 100 rows in
  place of 51.

Such a relation is now `SELECT DISTINCT` over a `UNION ALL`, up to twice as
slow where a JOIN or `in` reads a large set, and such a test is compared with
0, which MySQL evaluates once, in single files too. Other targets keep their
SQL.
