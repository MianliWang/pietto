### Check whether one project query can emit SQL

The new [`pietto capabilities` command](../spec/capability-report-v1.md)
reports project checking and SQL emission separately for a query in a
schema-version-2 project. Pass the same module, query name, dialect
(`postgres` or `mysql`) and emission contract as for `emit-sql`. The JSON
report identifies an unsupported MySQL FULL JOIN and preserves the locations
of all blockers. Execution and result reading remain unknown. The main
help and command-choice errors now list `capabilities`.
