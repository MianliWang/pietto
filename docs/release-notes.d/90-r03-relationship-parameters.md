### Grouped relationship parameters

You can now write `relationship same(a, b: Order): a.id == b.id`. The
roles bind in the same order as in `same(a: Order, b: Order)`. Both
forms keep their spelling through `fmt` and editor formatting.

Each group requires a shape. Duplicate parameters still give PIE-S2604.
Extra copies of shared shape names above 1,048,576 UTF-8 bytes per source
give PIE-P1000. See [relationship predicates](../language.md#named-inputs-and-reusable-relationship-predicates).
