### Project emission checks the project's query-block analysis once per call

Emitting project SQL re-derived the whole project's combined query-block topology and
reachability to check them before each plan, inspection and emission step of each owner, so in
`pietto emit-sql --project ROOT --all` (and the Python compile API's `compile_all_sql`) that
check grew faster than the square of the project. The check now runs once for these exact
objects inside one call, as the other call-scoped verifications do: once for one owner's
emission, and once for a whole batch, whose owners each keep their own verification scope
otherwise. On Linux x86-64 with pietto-cli-core's standalone `pietto` binary,
`emit-sql --project ROOT --all` over 240 queries in eight modules takes 3.2 s instead of 7.2 s
in 0.2.5; the installed command adds about 35 ms per command. A batch still grows faster than
linearly with the project: each owner's source maps still read every module. Every output is
byte-identical.
