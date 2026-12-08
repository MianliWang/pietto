### The command line in the native build

A native install now reads the command line in Rust: every `pietto`
command and `pietto.compiler` parse their arguments with the native
build's own port of `argparse`, which gives the values that the running
interpreter's `argparse` gives and writes its usage, help and error
texts at the terminal's width. On a CPython release outside those whose
`argparse` it was read from, 3.13.12 to 3.13.18 and 3.14.0 to 3.14.10,
those texts may differ from that release's own.
