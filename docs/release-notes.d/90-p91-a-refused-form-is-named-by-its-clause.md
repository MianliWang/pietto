### A refused form is named by its clause, at its place

A PostgreSQL or MySQL project statement with a JOIN takes a scalar call, an
`in` list, a chained comparison, a conditional or a cast in some clauses only.
Where it refuses one, `emit-sql`, `compile_sql`, `compile_all_sql` and
`compile_query` give one PIE-B1003 blocker, at the first such form of the
source, and its detail word names the clause:

| The form stands in | Detail word |
| --- | --- |
| the `on` of a JOIN, or a `where any(...)` before one | `join_on_expression_not_admitted` |
| the `where` of a query with a JOIN | `join_where_predicate_not_admitted` |
| a `let` of a query with a JOIN | `joined_let_expression_not_admitted` |
| a `qualify` | `qualify_predicate_not_admitted` |
| an aggregate over the rows of a JOIN | `aggregate_argument_not_admitted` |

For example, `where lhs.id in (1, 2)` after a `left join` was
`scalar_projection_requires_later_slice` at each SELECT item, plain fields
included, and `join_shape_not_admitted_in_slice7` without a location. It is now
`join_where_predicate_not_admitted` at the list, and nothing else.

- A refused form in an `on` was also reported for the whole `on`, and an
  admitted form of the `on`, such as `lhs.key + 1 > 2`, was reported beside a
  form that another clause refuses. Neither is reported now, so the words of a
  refused operator in an `on`, `match_binary_operator_not_admitted` and
  `match_comparison_operator_not_admitted`, have no successor of their own.
- `where_predicate_not_admitted` and `let_expression_not_admitted` name the same
  for a query without a JOIN, and `group_test_not_admitted` also names a
  `having`. No current query is refused at these three places: a query without a
  JOIN takes the forms, and a `having` takes a chained comparison, while `check`
  refuses the other forms there (PIE-S2327).
- `aggregate_function_not_admitted` and `aggregate_result_not_admitted`, such as
  for `string_agg` on MySQL, are located at the aggregate call, no longer at the
  whole SELECT item.
- `join_shape_not_admitted`, `query_clause_not_admitted`,
  `set_operand_not_admitted` and `query_shape_not_admitted` had no location on
  PostgreSQL and MySQL. They are located at the JOIN, at the clause and at the
  declaration. They now say only that no single form is the cause.

No query is newly admitted or refused, and the SQL is unchanged. The subject's
`reference` of such a blocker is the refused expression, no longer the JOIN.
