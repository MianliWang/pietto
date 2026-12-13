### Project emission builds its source lookups and reads every module once per call

Each time project emission built or verified an owner's source map, seven times per owner, it
indexed the whole project's attribution (declarations, imports, facades, references and their
provenance) and read every module's syntax tree again, so in
`pietto emit-sql --project ROOT --all` (and the Python compile API's `compile_all_sql`) the
indexing and the reading grew with the square of the project. Both now happen once per call:
the attribution lookups are built with the project's attribution facts, every module is read
once, and the call's owners share them. The owner's decision PL.161 (9) allows this reuse of
the modules' reading inside one call only, so it ends with the call and is never kept across
calls. On Linux x86-64 with pietto-cli-core's standalone `pietto` binary,
`emit-sql --project ROOT --all` over 240 queries in eight modules takes 1.2 s instead of 3.1 s
in 0.2.6 and 7.3 s in 0.2.5, and over 480 queries in sixteen modules 3.4 s instead of 11.3 s
and 41 s; the installed command adds about 35 ms per command. A batch still grows faster than
linearly with the project: each owner's plan and source maps still read records of the whole
project. Every output is byte-identical.
