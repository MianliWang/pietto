### Return the right rows on MySQL from a relation with an outer JOIN and another JOIN

MySQL 8.4.12 and 8.4.13 can repeat or lose rows, without an error, of a relation
whose SQL holds an outer JOIN, or a `not any` or `not in` filter, beside another
JOIN when an outer JOIN, a test or a `let` reads that relation. Here one of two
people, of a team other than 3, came twice:

```pietto
table scored:
    from teams
    let top = teams
    left join top on teams.id == 3
    inner join scores on teams.id == scores.id
    select id = teams.id, top_id = top.id

query result:
    from people
    let s = scored
    left join s on s.id == people.team
    select id = people.id, top_id = s.top_id
```

MySQL ran the JOINs of `scored` again for each person and kept a row of the run
before. In projects and single files such a relation now ends in
`LIMIT 18446744073709551615`, so MySQL computes it once. In a single file the
inputs before a `right join` or `full join` of the same relation can have this
shape too; they now come from a derived table `__pietto_chain`. The condition of
a test can have it as well, as in `any(... and not any(...) and any(...))`: its
`not any` is now written `NOT (EXISTS (...) = 1)`, of which MySQL makes no
antijoin. Other targets, and MySQL statements without the shape, keep their SQL.

In a single file with a relation named `__pietto_full`, the derived table of a
FULL JOIN now takes the next free name, `__pietto_full2`.

**A statement that reads such a relation more than twice is now refused on
MySQL**, or twice where the relation picks among tied rows or, in a project, its
SQL holds a parameter: PIE-B1003 with the new detail
`outer_join_chain_read_limit_exceeded` in a project, PIE-B1000 in a single file.
Each of two reads reads its own copy, and a FULL JOIN of a project reads each input
twice. Read the relation at most twice, declare it again under another name for
further reads, or emit the statement for PostgreSQL. Details:
[MySQL relations with an outer JOIN and another JOIN](../language.md#mysql-relations-with-an-outer-join-and-another-join).
