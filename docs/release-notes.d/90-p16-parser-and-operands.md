### Keep typed literals and check expression operands

The Rust parser preserves the typed values of integer and floating-point
literals through AST construction. The rule stack now reports unbalanced
exits through the parser's error path. MySQL expression rendering checks
operand shapes before use. Join analysis builds the final result directly
after resolving its inputs. These changes preserve SQL and diagnostics for
supported queries.
