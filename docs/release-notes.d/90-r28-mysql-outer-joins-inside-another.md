### Keep every condition of an outer JOIN that stands inside another one on MySQL

MySQL 8.4.12 and 8.4.13 could join rows that a LEFT or RIGHT JOIN does not match,
without an error and with their default settings, where the `on` compares one column of
the joined table with two columns of the rows before it, and another JOIN then compares
one of these two. This query asks for the audits of each approver, with the badge of
those who approved a request of their own, and MySQL returned the author's badge for the
other requests too:

```pietto
query result:
    from requests
    left join badges on badges.owner == requests.author and badges.owner == requests.approver
    right join audits on audits.person == requests.approver
    select audit = audits.id, request = requests.id, badge = badges.id
```

Released versions wrote such SQL, in projects and single files. The column of the later
JOIN is now written `COALESCE(person) = approver`, in a single file with the column twice.
MySQL then keeps both conditions of the LEFT JOIN, and its indexes still serve both JOINs.
In project JSON the `ranges` roles `equality_coalesce`, `equality_coalesce_open` and
`equality_coalesce_close` name it.

The same could happen beside another outer JOIN: after `inner join people on people.id ==
requests.author` and the LEFT JOIN above, a further `left join absences on absences.person ==
requests.author and absences.person == badges.deputy` made MySQL compare `approver` with
`deputy` in place of `owner`. That column, too, is now written as a COALESCE. A computed
value could be read with such a wrong column as well, in an INNER JOIN and a `where` too:
`badges.total == badges.level + badges.owner` beside `badges.owner == requests.author` and
that further JOIN could be tested as `level + deputy`. Beside a LEFT JOIN that compares one
column of such a value with a primary key, rows without a match there could be lost, and beside a
`not any(...)` it could be misread in a query without any outer JOIN.

It could also happen in a table or query with `group by`, DISTINCT, a window or a set
operation, or below a FULL JOIN, where only its reader compares the two columns: MySQL
takes the `where author == approver` of a query over such groups into the table that makes
them, and there compared `approver` with `deputy` too.

**Emit such statements for MySQL again**: those with a LEFT or RIGHT JOIN whose `on`
holds equalities that make two columns of the rows before it equal, such as the two
above, or that joins a `table` or `query` of the program after an INNER JOIN on the same
column. The JOIN stands before a RIGHT or FULL JOIN, or in a table or query that another
one reads by a LEFT, RIGHT or FULL JOIN, by `not any(...)` or `not in`, or by a `let`
that captures a row in a LEFT JOIN; and an equality there compares one of the same
columns. So are those where the `on` of another outer JOIN, or a `not any(...)`,
compares a further column of the joined table with one of the same columns; and those with
an equality, in any `on` or `where`, of a value of two columns or more with anything but a
constant, where the `on` of an outer JOIN, or a `not any(...)`, compares a column that is equal to
one of them, or compares one of them and a further column with the same column of the joined
table. The conditions of a query that reads a table with
groups, windows, DISTINCT, a set operation or a FULL JOIN count as conditions of that table.
A statement in which a later condition
[removes the missing rows](../language.md#conditions-that-remove-the-missing-rows-of-a-mysql-join)
of that JOIN keeps its SQL: a comparison, a range, a list, an `is not None` or the test of a
text, of a column or of a sum, difference, `abs`, `len` or `year` of it, and an `or` whose
parts all test columns of one source. SQL that you do not emit again keeps the defect, and an index does not always prevent it. Run and
save such queries again where a result matters. Other targets and other MySQL statements
keep their SQL.

Pietto cannot tell a MySQL view from a table. Over a view that holds such a JOIN, write
the later condition with a value: `coalesce(audits.person, audits.person) == ...`. MySQL takes
no such `on` in a FULL JOIN: give the column that value in a `table` and join this one.

When a MySQL project query exceeds a statement limit, Pietto can retry without
moving or copying filters. It now avoids this second pass when the first pass
proved that neither change took place. The limits and diagnostics stay the same.

Details: [MySQL outer JOINs inside another outer JOIN](../language.md#mysql-outer-joins-inside-another-outer-join)
and [beside another one](../language.md#mysql-outer-joins-beside-another-outer-join).
