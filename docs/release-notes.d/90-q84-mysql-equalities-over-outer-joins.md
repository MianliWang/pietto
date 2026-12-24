### Keep the condition of an outer JOIN on MySQL when a reader compares its columns

MySQL 8.4.12 could return rows that an outer JOIN does not hold, without an error,
where a later condition compares a column of the side whose row may be missing with a
column from outside that side by equality, and MySQL stores the rows between the two,
as it does for a FULL JOIN, `union`, `group by`, `select distinct`, windows, and an
`intersect` or `except` with a Float column. This query asks for the tickets of each
team's lead, once for each member whom the lead mentors, and MySQL returned the
tickets of every mentor:

```pietto
query result:
    from teams
    inner join people on teams.id == people.team
    full join tickets on teams.lead == tickets.person
    where people.mentor == tickets.person
    select team = teams.id, ticket = tickets.id
```

Released versions wrote such SQL too, in projects and single files, and default
settings of MySQL suffice for the wrong rows. Such an equality is now written
`mentor = COALESCE(person)`, in a single file with the column twice, which MySQL
moves into the relation as before without losing the JOIN's condition. In project
JSON the additive `ranges` roles `equality_coalesce`, `equality_coalesce_open` and
`equality_coalesce_close` name it. The statements of `save_recoverable` and `recover`
on `mysql_rows` have the same form where they need it.

**Emit such statements for MySQL again**: those with a LEFT, RIGHT or FULL JOIN whose
rows a later WHERE, ON, HAVING, QUALIFY or `any(...)` compares across the two sides
by `==` or `in`, or by `!=` or `not in` under a `not`. In a query over a FULL JOIN
that includes its own WHERE. SQL that you do not emit again keeps the defect, and an
index does not always prevent it. **Save such results again** if `save_recoverable`
or `recover` wrote them: over text columns of 250 or more characters, or of about
126 where the JOIN compares two of them, these could be wrong also where `execute`
was right. Other targets, and other MySQL statements, keep their SQL.

Pietto cannot tell a MySQL view from a table and does not write the form for two
columns of one source. Over a view that holds such a JOIN, such as one made from
Pietto's SQL, write it in the query: `mentor == coalesce(person, person)`.

Details: [MySQL equalities over the rows of an outer JOIN](../language.md#mysql-equalities-over-the-rows-of-an-outer-join).
