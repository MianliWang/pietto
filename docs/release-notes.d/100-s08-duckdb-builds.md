### Native builds and test data

The Linux DuckDB job builds the driver and execution tests together
so the two packages share a single set of dependencies. It retains
both unit suites, the pending and oracle tests and the existing Arrow
integration selection. The job starts a new build cache. CI now omits
duplicate hard links to Pietto binaries from the third-party cache. It
can also omit loose DuckDB C++ objects already packed in static libraries.
Release and Gate 2 builds do not use these caches.

Twenty Rust test recordings now use the existing zstd vector reader.
They occupy 867,563 bytes in a checkout, down from 15,530,606, with
identical decompressed contents. Four MySQL compilation cases share
their project, bundle and SQL and keep their own arguments and assertions.
