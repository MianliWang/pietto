### Composing row predicates

A `relationship` can now call a visible `relationship` with its own
shape-typed row parameters. Single files, explicit modules and package
projects accept these calls, including same-module forward references.
Imported predicates retain their defining scope. Row bindings and JOIN
proofs follow the expanded expression in its original clause.

PIE-S2604 reports invalid row arguments, shape mismatches, cycles and
excessive expansion. Existing scalar calls, diagnostic codes and command
output formats are unchanged.
