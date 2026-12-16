# Review recursive reachability

Use [`pietto-import replay-graph`](../../../tools/pietto-review/GRAPH.md)
to compare three readings of a [recursive report](../../references/legacy-query-review.md#recursive-input).
The separate Linux tool takes a finite list of anchors and directed edges.
Each step joins the current vertex to the source of an edge by SQL equality.
Vertices are nullable signed 64-bit integers. A NULL destination can produce
a row, but a NULL source cannot match it.

Choose the row identity explicitly. With `distinct`, expand a vertex once
and report its shortest distance. With `distinct_depth`, include depth in
the equality key. With `all`, keep each walk, including repeated anchors
and parallel edges. The latter two modes require a depth bound because
cycles can keep producing rows. Preserve every anchor or parent and edge
occurrence that contributes to a row through the bound.

Process rows in breadth-first order. At the bound, check whether one more
step would add a row under the selected rule. Keep that answer separate
from whether a row reached the bound. Reject the whole report if the input,
row or derivation budget is exceeded. Check row multiplicity and stopping
conditions against native recursive queries and verify the references
against the supplied graph. The command itself executes no SQL.

## Ordinary Pietto sources

Use a [recursive let](../../language.md#recursive-relation-lets) for
vertex reachability on a literal graph or a bounded walk. Preserve empty
inputs, NULL behavior and every repeated path for `all`. Reuse the
existing SQL verification rules. Compare labels and rows with independent
walks and native database recursion. Check zero depth, malformed steps,
name collisions, formatting and editor visibility. Reject unsupported
table recursion without inferring a depth.
