### Measures of several relations in one query on MySQL

MySQL answers these queries as PostgreSQL does, in files and in projects.

- The groups of the parts meet as Pietto compares values: None is one group, `-0.0` and `0.0` are one, and `a` and `A` are
  two, whatever the collation of the column.
- An input that MySQL stores, such as a table with `group by` or `limit`, is computed once for all parts.
- In a project, a model over an `intersect` or `except` whose rows hold no `Float` gives its measures in one part only: MySQL
  loses rows of such a set that a statement reads twice. The measure that needs a second part is PIE-B1003
  `measure_plan_not_admitted`; give the model to a table that reads the set with `select distinct`.
