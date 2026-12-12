### Project preparation no longer copies the syntax tree or searches the plan per node

Preparing a project (`pietto check --project`, `pietto emit-sql --project` and the Python
compile API) no longer copies the whole syntax tree for each relation whose select list or
`where` clause it types, nor for each expression it types alone: a copy now shares the tree
until it adds a node. It also searched the whole project plan for each plan node's row output,
operator and input when it derived relational properties, and the validation of each module's
canonical inspection document rebuilt the set of a scope's recorded names for each record and
each deferred reference it checked; both now build what they look up once. On Linux x86-64
with pietto-cli-core's standalone `pietto` binary, `check --project` of one module with 960
small queries takes 0.29 s instead of 2.6 s in 0.2.5, and of one module with 480 queries, 160
of them grouped, 0.19 s instead of 1.7 s; the installed command adds about 35 ms per command.
Every output is byte-identical.
