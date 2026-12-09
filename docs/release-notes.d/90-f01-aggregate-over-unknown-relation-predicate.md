### An aggregate over a predicate of an unknown relation

An aggregate whose argument applies a scalar function to a predicate that
reads an unknown relation, such as
`count(lower(any(None for candidate in others)))` where `others` is not a
relation, is now reported as that relation's `PIE-S2301` by `check`,
`explain` and `emit-sql` of the project and by the compile API, as the
same predicate without the scalar function is. `0.2.4` stopped there:
`check --project` with an internal error, while `explain --project`,
`emit-sql --project` and the compile API refused the project as
unavailable.
