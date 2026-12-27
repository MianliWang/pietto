### Compare a UUID with a written text

A project takes a written text beside a `UUID`, as it does beside a `Date`:

```pietto
query event:
    from events
    where id == "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11"
    select id, name
```

- This holds for `==`, `!=`, `<`, `<=`, `>`, `>=`, `in (...)`, `not in (...)`, a chain and `same_value`, on
  PostgreSQL, MySQL, DuckDB and SQLite. Projects refused it with PIE-B1003 `comparison_types_not_admitted`,
  and the way was a header parameter.
- The text is 32 hexadecimal digits as 8-4-4-4-12, in capitals or small letters. `check` refuses any other
  text, in files too: `"not-a-uuid" is no UUID; write 32 hexadecimal digits as 8-4-4-4-12`. PostgreSQL
  failed on such a text when the query ran. Of a long text the message quotes the first 45 characters.
- **MySQL files find the row now.** Their SQL compared the 16 bytes of the column with the letters of the text, so
  `==` found nothing and `!=` matched every non-null UUID. The SQL now uses `UUID_TO_BIN('...', 0)`.
  Declare a `CHAR(36)` column as `Text`. A file that declares it as `UUID` used to match the letters.
  MySQL now reports error 3854
  or finds no match if the bytes form valid UTF-8. `pietto migrate --since 0.2.8 --list FILE` names each place,
  including comparisons of group keys in `having`.
- **Files: two written texts beside one value have its type**, in an inclusive chain and in a list, for a `UUID`,
  a `Date`, a `Timestamp`, an enum and `Bytes`. In a chain, `check` tests both spellings even when the typed
  value comes first or last. PostgreSQL compared the two as texts, so
  `"AB000000-..." in ("ab000000-...", id)` was False where `id` is another one, and `"mid" <= "high" <= rank` found
  no row. The SQL is `COALESCE('high', "rank") BETWEEN 'mid' AND "rank"` now. MySQL did the same for a `Date` or
  a `Timestamp` where the statement writes its times in several ways.
- **MySQL files: a text between a `Text` and a value of another type**, as in `code <= "2024-01-31" <= day`, is
  compared with each in its own type, as on PostgreSQL. One `BETWEEN` read `code` as a time, or as 16 bytes, and
  found other rows.
- **DuckDB and SQLite projects** order, group and count by a `UUID`, in `order by`, `group by`, `distinct`,
  `count`, `count_distinct` and the keys of a window. The order is that of the 16 bytes, as on PostgreSQL and
  MySQL. They refused each of these.
