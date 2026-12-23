### A refused form is named by its clause, at its place

Where a PostgreSQL or MySQL project statement with a JOIN refuses a form of
expression, `emit-sql`, `compile_sql`, `compile_all_sql` and `compile_query`
give one PIE-B1003 blocker, at the first such form of the source, and its detail
word names the clause: `join_on_expression_not_admitted` for the `on` of a JOIN
and for a `where any(...)` before one. No current query is refused with it.

The whole `on` was reported before, as `match_condition_not_in_row_domain`,
beside blockers of the SELECT items and of the JOIN that only followed from it.

- An admitted form of the `on`, such as `lhs.key + 1 > 2`, was reported beside a
  refused form. It is not reported now, so the words of a refused operator in an
  `on`, `match_binary_operator_not_admitted` and
  `match_comparison_operator_not_admitted`, have no successor of their own.
- `join_where_predicate_not_admitted`, `where_predicate_not_admitted`,
  `joined_let_expression_not_admitted`, `let_expression_not_admitted` and
  `qualify_predicate_not_admitted` name a refused form in those clauses, and
  `group_test_not_admitted` also names one in a `having`. No current query is
  refused at these places: they take the forms, but for a `having`, where `check`
  refuses every form but a chain with a strict comparison, such as `1 < n < 3`
  (PIE-S2327).
- `aggregate_function_not_admitted` and `aggregate_result_not_admitted`, such as
  for `string_agg` on MySQL, are located at the aggregate call, no longer at the
  whole SELECT item.
- `join_shape_not_admitted`, `query_clause_not_admitted`,
  `set_operand_not_admitted` and `query_shape_not_admitted` had no location on
  PostgreSQL and MySQL. They are located at the JOIN, at the clause and at the
  declaration. They now say only that no single form is the cause.

This changes no SQL. The subject's
`reference` of such a blocker is the refused expression, no longer the JOIN.
