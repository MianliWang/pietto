### Inspect a legacy SQL migration before translating its queries

[Review effects](../../tools/pietto-review/EFFECTS.md) in script order.
The offline tool records DML and DDL, nested statements, locks and
transaction boundaries. It preserves unknown effects and discards a
partial list on parse failure. The tool never executes the script.
