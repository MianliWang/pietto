### Smaller source and test inputs

Large Rust test vectors use the existing compressed fixture format.
The test readers restore the original bytes before comparing outputs.
Identity-based Rust values share the same pointer equality and hashing
implementation. Neither the test data nor the decoder adds a wheel dependency.
