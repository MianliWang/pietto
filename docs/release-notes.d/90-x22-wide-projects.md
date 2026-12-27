### Compiling wide sources and joins

`check --project` reuses the ordered fields of each shape when checking
types. A join looks up each field by position and checks its origin without
copying the preceding inputs for every column. `emit-sql --project` checks
each source's field ordinals in one pass. A duplicate ordinal still points
to the later field in the contract.

Checking sums over joined rows takes less work when several `let` values
add optional charges. Pietto compares branch conditions before looking up
the fields those branches read. It also skips looking up SELECT aliases
where they are out of scope.
