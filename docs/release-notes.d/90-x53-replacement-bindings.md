### Contract drafts keep the original table when only a namesake remains

If `postgres.table("orders")` reads `sales.orders` and a new snapshot
lists only `archive.orders`, `pietto contract draft --replace orders` now
reports `draft_relation_conflict`. Even repeated writes leave the contract
untouched. This also applies to MySQL and to PostgreSQL names such as
`"a.b"."c"` and `"a"."b.c"` that give the same connector string.
The editor offers no update and `pietto package update` reports the
conflict for that source.

To switch tables, change the connector to name the new table explicitly,
edit the old entry's `relation` or remove that entry before drafting again.
If no table matches the connector, the draft still omits the entry and
reports `source_relation_missing`.
