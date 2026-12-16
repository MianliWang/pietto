# Compare a proposed cross-provider evaluation

Review one SQL statement and one intended evaluation site at a time.
Use [review-plan](../../../tools/pietto-review/PLAN.md) to bind observations
to the exact text, dialect, input occurrences and column references.
The source provider can differ for each input. Each proposed input must
reach the same named executor. Separate local evaluation from transfer
and require explicit transfer evidence even when the destination has
the same schema.

Keep the coordinated snapshot evidence separate from the epoch. Compare
logical versions across providers, provider and catalog identities,
column order, exact types, nullability, equality, ordering, numeric
precision and time zone. Ask for [reader evidence](../phase-96/route.md)
for both sides of each input. Incomplete or conflicting evidence stops
the comparison. There is no connection, shipment of data or cost model.
