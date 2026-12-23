### Compile a project from its sources in memory

The compiler can now build a `schema_version = 2` project from module texts
in memory, with no directory, configuration or file. A test compiles both
ways every multi-module fixture that emits: a statement and its facts
depend only on the query's own module, the modules its imports reach, the
parts of the emission contract it reads, the target and the literal policy.
When a project emits a statement, another module, a comment or the layout
does not change that statement, though each can still decide whether the
project emits it. `export_bundle` and `load_bundle` compile a bundle's modules
with it; no other command or Python function does, and no output changes.
