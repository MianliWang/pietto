### Local queries with typed rows and calendar fields

A project can run a verified table-free VALUES query on DuckDB with
`access=()` or on SQLite with a checked file. SQLite projects also gain
[date and timestamp fields](../spec/sqlite-project-v1.md#civil-dates-and-timestamps),
additional bounded integer calculations, window frames and ordered aggregates.
Use canonical text storage for the new calendar fields.

Both engines can read UUIDs, bind UUID parameters, compare UUIDs with
`==` or `!=` and test for NULL. Use 16 bytes in network order in Arrow
`fixed_size_binary[16]` inputs or SQLite BLOBs. Results use Arrow UUID.
