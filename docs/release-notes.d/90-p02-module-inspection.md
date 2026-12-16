### Reduce temporary allocations during project checks

Project checking and editor diagnostics now build field sequences only
for module inspection records that need a distinct subtree comparison.
The checks still distinguish paths through different intermediate fields
and reject repeated paths. Canonical inspection bytes and the order of
diagnostics are unchanged.
