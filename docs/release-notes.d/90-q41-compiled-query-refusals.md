### `compile_query` takes queries that it refused as internal errors

`compile_query` checks the records that it builds against the query. For these
valid queries the check was wrong: `check` and `emit-sql` took them, and
`compile_query` answered `PIE-R1004` with an `internal_*` word. Their SQL is
unchanged.

| Query | Refused with |
| --- | --- |
| A JOIN of any kind with a `group by` of several names, one of them a key of an input, such as `group by counted.n, counted.id` over a relation grouped by `id`, on PostgreSQL and MySQL | `internal_compiled_property_key_fd_derivation` |
| A table function with the name of its query, such as `from generate_series(1, 9, 2) as q` in `query q`, on PostgreSQL | `internal_compiled_declaration` |
| A read of a table whose body expands a `collect` field with `unnest`, on PostgreSQL | `internal_compiled_unnest_join` |
| An aggregate over about 60 JOINs in one query | `internal_compiled_aggregate_dependency_expansion` |
| 12 or more JOINs in one query, none of them on a unique key, of rows with two such keys | `internal_compiled_property_expansion` |

### A `let` captures a computed column that an INNER JOIN tests

A query may join a relation by a column that the relation computes and capture
the same relation in a `let` that reads the column:

```pietto
table moved:
    from rhs
    select id, next = key + 1

query result:
    let near:
        capture moved
        from lhs
        where lhs.key == moved.next
        select lhs.id
    from lhs
    inner join moved on moved.next == lhs.id
    where exists near
    select lhs.id
```

`emit-sql`, `compile_sql` and `compile_query` refused it on PostgreSQL and
MySQL with `PIE-B1002`. The JOIN shows that `moved.next` is not None in its
rows, and the `let` reads the column with the type that `moved` gives it, which
does not say so. The two are now read together, and the query compiles.

### Other wrong refusals of the execution API

- The `mysql_rows` route measured the name of a schema, table or column in
  bytes. It now takes what MySQL and `emit-sql` take, 64 characters, so a query
  of a column named by 64 times `é` runs. It ended with `PIE-R2007`
  (`internal_source_identifier`). PostgreSQL's limit is 63 bytes, as before.
- `save_recoverable` and `recover` refuse an aggregate over a window, such as
  `count() window(order by id)`, with `refinement_sql_not_admitted`, the word
  for SQL that R2 does not read. They gave
  `internal_refinement_window_function`, which reads as a defect of Pietto.

**Compatibility.** No query is newly refused, and no diagnostic code or stored
format changes.
