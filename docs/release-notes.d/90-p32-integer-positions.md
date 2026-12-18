### Sort by a checked integer calculation

Simple one-source project queries can sort by one checked integer
operation on a selected field or by the name of that selected calculation.
DuckDB also accepts these calculations in a single integer comparison.
SQLite still needs a signed 64-bit range proof for each operation.
PostgreSQL and MySQL bundles retain the calculation and direction.
A literal used only for ordering adds no bind slot. Recoverable saves
and recovery reject these computed order coordinates before workspace access.
