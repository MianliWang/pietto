### Export PostgreSQL projects to Cube

The alpha command `pietto export-cube --project ROOT --emission-contract FILE`
writes a YAML model to standard output. It maps sources to physical tables,
keeps VERIFIED SQL for tables and queries, and exposes fields as dimensions.
Map every source field in declaration order, even with `--kind source`.
A refusal leaves standard output empty. See [Cube export](spec/cube-export-v1.md)
for selectors, reserved names, text literal restrictions and an example
that adds a measure in a separate file.
