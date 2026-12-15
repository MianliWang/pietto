### Keep project work counters in test builds

The compiler no longer counts copied syntax nodes, hashed ledger tuples
or plan entries read during ordinary project analysis. The Rust tests
still measure how this work grows with the number of queries.
