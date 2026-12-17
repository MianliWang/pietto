### Check explicit panic paths in the review tools

Clippy now rejects explicit `panic!`, `unwrap` and `expect` in production
code for the review library and its three commands. The SQL importer
appends candidate text directly and writes each input name while binding
it. Generated Pietto text and the review digest format are unchanged.
