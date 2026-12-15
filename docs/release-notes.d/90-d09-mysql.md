### MySQL projects keep unmatched rows and check integer frame sums

A [FULL JOIN](language.md#mysql-project-full-join) on supported field
equalities keeps duplicates and unmatched rows from both sides.
Integer window `sum` checks the signed 64-bit limits and `avg` converts
each input to DOUBLE. Both return NULL for an empty frame. Direct
finite DOUBLE fields support `stddev`, `variance`, `pvariance` and
`pstdev`. Overflow can fail the statement. Conformance rows RG-R-27
and RG-R-28 record the newly verified forms.

### MySQL projects can run typed VALUES without a physical table

SQL generation, query export and execution accept a verified VALUES
statement with no physical input. Deployment, session, parameter and
result checks still apply. Recovery still refuses VALUES with
`PIE-R1004`. Conformance rows RG-R-29 and RG-R-33 cover the table-free form
and the compile request. RG-R-30 records the remaining Float equality
refusals after the source blocker is removed.
