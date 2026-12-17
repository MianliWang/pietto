### Check intermediate Int overflow in single files

Single-file `check` and `emit-sql` now reject `-(-9223372036854775808)` with
PIE-S2364. An extra outer minus cannot undo that intermediate overflow.
Previously, some databases could return a wider decimal value or hide the
overflow. The check also follows constants, `--set` overrides, scalar `let`
bindings and inlined `def` calls. The minimum itself and
`+(-9223372036854775808)` remain valid.
