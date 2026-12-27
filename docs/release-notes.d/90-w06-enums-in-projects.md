### Read an enum in a project

A project reads a column of a PostgreSQL enum type or a MySQL `ENUM`, on every PostgreSQL and MySQL route.
Before, no query that read one compiled (`field_storage_not_admitted`), and no contract could describe it:

```pietto
enum Mood: sad, ok, happy

shape Person:
    id: Int
    mood: Mood

source people: Person = postgres.table("app.people")

query content:
    from people
    where mood > "sad"
    select id, mood
    order by mood desc, id
```

- **One order.** Labels compare and sort as the `enum` declares them, on both databases, in projects
  and in files: `happy` stands above `sad`. The same holds for a value that a query computes, such as
  `coalesce(was, mood)`, `lag(mood)` or a column of a `union all`, for windows and for `None`, which `<` never
  keeps. See [The order of an enum](../language.md#enum-order).
- **The contract** has the storages `pg_enum` and `my_enum` and the
  [domain `enum`](../project-package.md#enum-storages) with the labels in the order of the database.
  `pietto contract draft` writes them from a catalog snapshot or a schema dump, and drafts the `enum` of a new
  module. A column with a label that no `enum` can declare, such as `in progress`, is left out, and the review item
  says how to read it as a `Text`. A PostgreSQL snapshot that an earlier release's query made has no labels: take a new
  one. A module whose labels differ is BLOCKED with `PIE-B1001` `enum_labels_mismatch`; a
  database whose labels differ is refused before the query, with `PIE-R2007`
  `source_enum_labels_mismatch`, also under `verify="trust"`.
- **Data rules.** `SOURCE.FIELD.enum` has SQL in a project and finds the `''` that MySQL stores for a
  text that is no label.
- **Exports and imports.** `pietto export-dbt` and `pietto export-cube` write an enum as a text column and a `string`
  dimension. `pietto import convert` takes an enum column as an output, a group and a sort key, and declares its `enum` in
  a new project; on MySQL it refuses an `ENUM` in a computed value and in a `UNION`, which MySQL sorts by letters.
- **Refused columns.** MySQL groups and indexes can merge labels that the column's collation takes
  for one, such as `'ok'` and `'OK'` or even `'Ccs'` and `'CsCs'` under `utf8mb4_hu_0900_as_cs`.
  The contract tools and the route refuse such columns. The MySQL snapshot now includes
  [`enum_duplicate`](../spec/contract-snapshot-v1.md#the-snapshot). Take a new snapshot if a dump or
  an earlier snapshot cannot establish whether the labels differ. The route checks again on each read.
  PostgreSQL
  routes also check for casts and default operator classes that can change how SQL reads an enum.
  This check happens before the query, even if `pietto contract check` passed. See
  [enum storages](../project-package.md#enum-storages).
- On DuckDB and SQLite a field of an `enum` that a query reads is BLOCKED with `enum_storage_not_admitted`,
  where it was `field_type_not_admitted`: declare it as `Text` and test its labels with a `check`.

**MySQL files change their answer.** `emit-sql FILE --dialect mysql` compared enums with `<`, `<=`, `>`,
`>=` and `a <= x <= b` by their letters, so `mood > "sad"` found nothing among `sad`, `ok` and `happy`, and it
sorted computed enums and columns of a `union all` by letters too. Now they go by the
declaration, as on PostgreSQL. A file may also sort by an enum key of several `grouping sets`, which it refused.

`pietto migrate --since 0.2.8 --list FILE` lists the comparisons and computed sort keys. **Check bare
columns too.** A file cannot tell whether a column holds the labels in a `VARCHAR`. If it does,
`order by mood, id limit 1` can now pick `sad` where it picked `happy`, even with an empty list.
For this order MySQL may still scan a covering index on `(mood, id)`, but it must sort by the
label's place in the declaration and cannot stop at the first index entry. A project reading the
`ENUM` directly can use index order.
