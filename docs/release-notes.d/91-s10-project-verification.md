### Project compilation and verification

The compiler now shares the declarations behind project report values and
checks query-block issues in declaration order without building a separate
list of positions. It extends one list of completed outputs in dependency
order. Each JOIN retains the producers visible at its own position.
Expression checks borrow diagnostics and follow `let` aliases without
copying their names. SQL plan verification borrows the references it
checks for each demand. Report order, diagnostics and emitted SQL stay
the same.
