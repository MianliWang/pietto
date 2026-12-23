### Update serde in the Rust tests and the review tools

The Rust tests and the review tools in `tools/pietto-review` now build with
serde 1.0.230 in place of 1.0.229, which crates.io has withdrawn. The native
wheels do not contain serde.
