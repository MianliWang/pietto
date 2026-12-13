### Project emission builds its source lookups once per call

Each time project emission built or verified an owner's source map, seven times per owner, it
indexed the whole project's attribution (declarations, imports, facades, references and their
provenance) again, so in `pietto emit-sql --project ROOT --all` (and the Python compile API's
`compile_all_sql`) the indexing grew with the square of the project. The attribution lookups are
now built once per call, with the project's attribution facts, and every owner shares them. On
Linux x86-64 with pietto-cli-core's standalone `pietto` binary, `emit-sql --project ROOT --all`
over 240 queries in eight modules takes 3.0 s instead of 3.1 s in 0.2.6; the installed command
adds about 35 ms per command. A batch still grows faster than linearly with the project: each
owner's source maps still read every module. Every output is byte-identical.
