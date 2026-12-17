### Type-check calls to the native extension

The Python wheel declares the native extension's call signatures, result
types and platform-specific exports. Type checkers can now flag misspelled
names and incorrect arguments at the boundary between Python and Rust.
Public Python calls and their results are unchanged.
