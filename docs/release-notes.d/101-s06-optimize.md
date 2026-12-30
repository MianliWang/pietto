### PostgreSQL groups selected by a short list of keys

In files and projects [rule K](../language.md#computes-only-what-the-result-needs)
can copy a list of two to eight integer keys across an inner join before
grouping, avoiding a second read of the joined table. Selecting one or two
values of another declared unique integer field can restrict the groups by
the matching join keys even when those keys repeat. Both forms keep the
original join and filter. Compare with `--rewrite-rules off` when a few
keys account for most of the rows. The default SQL, source ranges and
generated proof records can change.
