### Table and column names in contract drafts

`pietto contract draft --replace` and editor updates keep the PostgreSQL
schema and table separate even when either contains a dot. For example,
replacing an entry for `"a.b"."c"` used to switch it to `"a"."b.c"` if
both were present. Without an entry to tell
the two apart, the draft reports `draft_relation_conflict`. On PostgreSQL
and MySQL an existing entry also resolves a bare table name shared by
several schemas.

On SQLite only `REFERENCES p` implies the primary key of `p`.
`REFERENCES p("")` names a column that the shape leaves out. The draft
now reports `relationship_unproven` and omits that relationship for
both catalog snapshots and schema dumps.
