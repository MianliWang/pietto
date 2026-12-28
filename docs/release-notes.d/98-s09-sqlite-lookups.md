### SQLite lookups in a single file

A query that reads a join and a group by two different integer fields
can bound the second lookup by the group's keys. A non-null unique
key can also avoid a one-row minimum or maximum, or narrow a count
to the group for one requested row. Some pages and counts keep both
keys in a different order. See [SQLite tables and queries](../language.md#sqlite-tables-queries-and-relation-lets)
for the conditions, including the effect of a false uniqueness declaration.
The SQL text can change. The syntax and refusal rules stay the same.
