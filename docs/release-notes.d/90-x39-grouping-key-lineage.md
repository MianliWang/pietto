### Column lineage for a group key with several names

If a model defines `zone = city`, then
`group by grouping sets((city, area), (zone))` groups by `city` in both sets.
`pietto explain --lineage` and `pietto.compiler.lineage` now report that key
once under its first spelling. Previously they reported two keys, each in
one set. The correction also applies to queries that read the result and
to `--uses`. Separate inputs of a self-join keep their own keys.
