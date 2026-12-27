### Two queries that had no answer

- **A `let` that reads itself behind a sign, in `order by`.** `let w = -w` with
  `order by w` is an error, but `check` and `emit-sql` ran on without an end, and the
  language server showed nothing for the file. All three now report PIE-S2330, ``Let
  binding cannot reference itself``.
- **`string_agg` ordered by a header parameter.** In a project for PostgreSQL,
  `string_agg(name, ",", order by p, id)` and `order by qty * p, id` ended in the
  internal error PIE-B1008. They now emit SQL.
