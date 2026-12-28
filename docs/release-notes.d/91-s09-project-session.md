### Recompile a project in one process

Python's `pietto.compiler.ProjectSession` can reuse unchanged modules,
whole-project semantic analysis, IR and a bounded set of verified plans.
When a batch selects more than eight tables and queries, later items can
still use cached plans without displacing the first eight on every pass.
Each call reopens inputs and verifies package manifests and dependency
pins. Editing a module invalidates the project analysis and plans.

With `pietto emit-sql --project ROOT --format json --session`, keep the
arguments fixed and write one `compile` line per request. Each response
is a complete JSON document, including a blocked or rejected compilation.
Ordinary invocations and plain Python paths retain no session state.
