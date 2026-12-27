### Large JSON documents from project queries

When `pietto emit-sql --project` prints JSON for a single PostgreSQL or
MySQL table or query selected by name, it can now report success without
decoding the document a second time. It still verifies the artifact and
checks its size before writing to standard output.
