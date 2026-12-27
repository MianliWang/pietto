### MySQL contract drafts across servers with different case settings

If `mysql.table("Orders")` read `sales.orders` on a server that ignored
case, a case-sensitive snapshot or dump listing only `archive.Orders`
could silently change the table. `pietto contract draft --replace` now
reports `draft_relation_conflict` and leaves the contract intact. The
editor offers no update and `pietto package update` reports the conflict.

A change in ASCII letter case alone in the schema, table name or both
cannot establish a rename. To choose the other table, write
`mysql.table("archive.Orders")`, edit the old entry's `relation` or remove
the entry before drafting again.
