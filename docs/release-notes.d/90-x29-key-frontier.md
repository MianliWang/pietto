### Compiling joins with many candidate keys

When a join produces many candidate keys of the same size, Pietto can
now avoid comparing every pair. If the join also produces keys with one
extra field, Pietto checks only the shorter group for subsets. It keeps
the same keys in the same order.

The independent query-block verifier also avoids pairwise comparisons
when all distinct keys have the same size and strength. When existing
dependencies already cover a key, Pietto can avoid building a list of
every other field for that key.
