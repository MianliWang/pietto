### Review more PostgreSQL and DuckDB reports

The offline importer recognizes additional integer aggregates in PostgreSQL
and a bounded set of DuckDB joins, grouped counts and ordinal clauses.
For a PostgreSQL report that compares a column with a positional parameter,
supply the original binding types with `--parameter-types`. Only proven
`int8` bindings qualify. Review the recompiled SQL and parameter order before
using a candidate.
