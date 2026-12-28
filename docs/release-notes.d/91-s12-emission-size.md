### Smaller SQL emission code

The SQLite emitter shares one stable sort across its plan lists. It uses
the existing traversal that visits each definition once and keeps the
original order of entries within a definition. SQLite parameter validation
checks first uses in rendering order without storing a second list.
The renderer reuses the join order and column origins computed for each
SELECT. MySQL replay now shares one check for single-use operations.
It counts repeated references in the same record as separate uses.
The compiler checks fixed storage and domain fields directly, including
their types and the absence of extra fields.
These changes preserve the SQL, diagnostics and accepted inputs.

On Linux x86-64 with Rust 1.100.0, the combined `.text*` sections of the
unlinked `pietto-emit` and `pietto-semantic` release libraries went from
19,398,212 to 18,735,641 bytes in an isolated comparison. Linking and
compression determine the final wheel size.
