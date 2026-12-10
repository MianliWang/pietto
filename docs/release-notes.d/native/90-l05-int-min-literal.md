### The most negative Int literal

`emit-sql` and `explain` of a single file in the native build now give the
pure build's output for the Int literal `-9223372036854775808`, alone or
inside an expression, where they stopped with a Rust panic and exit code
101.
