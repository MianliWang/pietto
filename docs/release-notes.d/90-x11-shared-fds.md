### Project checks defer functional dependencies on keyed JOINs

A projection over a chain of keyed JOINs can now share the inputs to each
step's functional dependencies within one analysis. When a proof needs
those dependencies, Pietto maps them to that step's own fields in the
original order. Reading a later step no longer builds an index at each
earlier step. Compiled replay still verifies the complete facts and
indexes, and requests for all proofs still incur their full cost.

JOINs and their proofs no longer keep each other alive after a check or
editor analysis finishes. This applies even when no index was requested.
