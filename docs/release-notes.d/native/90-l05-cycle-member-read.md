### A read of a relation cycle member

When a table or query reads a member of a relation cycle, such as a
relation `let` that reads itself, with an `in` or `scalar` read in its
WHERE, `check`, `explain` and `emit-sql` of the project in the native
build report the cycle's PIE-S2302, and a `scalar` read's PIE-S2348 as for
a read of any failing relation. The pure build stopped there with an
internal ValueError (`explain` and `emit-sql` refused the project), and the
native build with a Rust panic and exit code 101.
