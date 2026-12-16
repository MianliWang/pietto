# Finite event replay results

The [event replay](route.md) and [graph review](../phase-92/route.md)
use the same standalone Linux tool. [Unit tests](../../../tools/pietto-review/src/bin/pietto-import/stream.rs)
compare 198 cases with an independent calculation. It finds the original
interval by membership, cuts the trace at the first watermark that closes
the window, then counts unique adds after removing retracted IDs. Cases
include times before the epoch and watermarks immediately before, at and
after closure.

A separate local comparison drove the command with 250 seeded traces
containing 16,153 records across four keys. Recomputing each window from
its own input prefix gave the same pending and settled counts and active
ID order. The decision records preserved every input and ordinal. Two
further runs accepted 4,096 unique adds and 4,096 repeated watermarks
respectively. A duplicate JSON field produced exit 2 and no result.

In the [worked example](../../../tools/pietto-review/STREAM.md#try-a-late-correction),
the watermark at 10 allows a correction for the first window. At 12 that
window settles with only `b`. A subsequent retraction cannot remove it.
The next window still contains `c` and remains pending.

## Handoff

Keep [MCP review](../phase-98/route.md) limited to checking and compilation.
The trace cannot establish source completeness or delivery guarantees.
A continuous query would need separate decisions on watermark coordination,
retention, cancellation, durable recovery and downstream corrections.
