### Column lineage

`pietto explain --lineage` reports the column lineage of every table and
query, in single files and in projects, JOINs included: for each output, the
source fields its value reads with how it reads them (`identity`, `rename`,
`computed`, `aggregate`, `window`, `conditional`, `literal`), its window
keys and the order of what it aggregates or collects; for each relation, the
reads that decide its rows (`join` with the relationship it calls, `filter`,
`group`, `having`, `qualify`, `distinct`, `order`, `limit_order`, `exists`,
`in`, `set_branch`); and the hops from a read to its source field: the lets
and relation lets it passes and the upstream table or query, imported module
or package it enters, with their coordinates and the output of that relation
it reads, whose own entry goes on with the path, so every hop is reachable.
Every authored read of a relation is listed once, in source order; a read
whose origin is no source field is an `unknown` target with a reason. The
lineage comes from `check` and reads the text as written, a project module
as a single file: it needs no dialect, no emission contract and no database,
and a query that a target refuses has it too. Its size grows with the
program, not with the number of paths through it.

- `--format json` prints the new document `pietto.lineage.v1`;
  `--format openlineage` prints the OpenLineage 1-2-0 column lineage facet
  of each relation; text is the default.
- `--project ROOT` reads a `schema_version = 2` project or a
  `schema_version = 4` package root, as `explain --project` does, and
  `--module M` chooses one module, a dependency's included.
- `--uses SOURCE.FIELD` lists every output and row role of the file, or of
  the whole project tree with its dependency packages, that reads one source
  field; a source that two modules declare is refused with both modules named.
- `pietto.compiler.lineage(path=None, *, project=None, module=None,
  uses=None)` returns the bytes of the JSON form.

The format, its text and OpenLineage forms and `pietto.compiler.lineage` are
alpha ([column lineage](../spec/lineage-v1.md)). `explain` without
`--lineage`, the Semantic Metadata Artifact v1 and the relation columns view
are unchanged, but for one sentence: single-file `explain` of a relation with
a JOIN (PIE-I1000) now says `use explain --lineage to see their column
lineage or emit-sql to see their SQL`, and `explain --help` and its usage
errors list the new options.
