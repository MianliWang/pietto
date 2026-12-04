### The support matrix

A new page, the [support matrix](../spec/support-matrix-v1.md), states for
each platform, interpreter, target and surface whether Pietto supports it:
qualified, compile-only, alpha, not verified or unsupported, with the
receipt that each claim rests on and the release that carries it. It lists
the accepted target releases, PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1
and the SQLite 3.53.1 build, the pins and receipts of each execution route,
the TLS profiles of the PostgreSQL and MySQL routes, and each refused
form with its code or detail and the page that documents it. It is the
authority for support claims; the [capability page](../capabilities.md)
stays a hand-kept snapshot, of which the `check`, refused and BLOCKED cells
that the matrix relies on hold as they stand at `0.2.3`. The page changes no
behaviour, code, detail or output.
