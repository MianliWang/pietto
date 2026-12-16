# Recursive graph review results

The [graph replay](route.md) and [event replay](../phase-97/route.md)
share one offline tool delivery. [Graph tests](../../../tools/pietto-review/src/bin/pietto-import/graph.rs)
cover converging paths, cycles, NULLs, malformed inputs and budget
exhaustion, including duplicate work that produces few distinct rows.

On PostgreSQL 18.6 we compared 480 reports over 30 synthetic graphs with
960 native recursive queries. Each graph used all three modes at depths
0, 1, 2, 3 and 5, plus unbounded vertex reachability. Each comparison
used the same anchors and edges in a read-only repeatable-read transaction.
We compared multisets of vertex and depth. For bounded runs, the second
query extended the bound by one. For unbounded runs, we checked the
reachable set and independently obtained minimum depths using a bound
larger than the edge count.

All 1,631 result rows agreed. A separate check reconstructed the 1,900
anchor and edge references from the inputs and returned parent rows.
There were 267 fixed points and 213 reports where a further step would
add rows. In 51 of the fixed points a row reached the specified depth.
Treating every such row as evidence of truncation would misclassify
those reports. The test container and network were removed.

## Language checks

Seven synthetic graphs tested [recursive lets](../../language.md#recursive-relation-lets)
against native recursive SQL and an independent reference. PostgreSQL,
MySQL and DuckDB each ran 42 comparisons including source walks bounded
at 0, 1, 3 and 8. SQLite ran 14 literal comparisons. The 140 comparisons
agreed on output labels and row multiplicities across 3,982 rows. The
compiler emits ordinary VALUES or bounded joins and UNION ALL. It cannot
infer a complete depth for distinct reachability over a physical table.

## Handoff

Keep the [rewrite proofs](../phase-93/route.md) confined to their stated
premises. This comparison covers one integer graph step. General recursive
Pietto relations still need evidence for arbitrary anchor and step types,
nullability convergence, equality and termination on each target.
Existing module and local binding cycle rules stay in force.
