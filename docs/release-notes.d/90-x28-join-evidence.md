### Check join rewrites with stale estimates

The [join-order](../phases/phase-88/route.md#testing-overlap-and-stale-inputs)
and [filter propagation](../phases/phase-89/route.md#propagating-a-key-filter)
experiments found substantial gains on some indexed chains and slowdowns
when the assumed indexes were missing. The optimizer options and emitted
join order stay unchanged.
