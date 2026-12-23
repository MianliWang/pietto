### Column lineage: physical columns, and a check of every project statement

`pietto explain --lineage --project ROOT --emission-contract FILE` names the
physical column of each source field, `{namespace, relation, column}`, as
the emission contract maps it. The contract may be of any target; the command
reads and binds it as emission does, with the same errors, and emits nothing; of
a contract whose `target` cannot be read it reports the errors of `format` and
`target` alone.

- Every leaf of `pietto.lineage.v1`, `uses` included, has the new member
  `physical`: the column, or `null` without a contract or for a field that
  the contract leaves out.
- The text form writes `source.field [namespace.relation.column]`, and the
  OpenLineage form names the input field by its physical column, in the
  namespace of the contract's target family.
- `pietto.compiler.lineage` takes the same file as `emission_contract=None`.
- A premise `row_domain_matches` or `read_only_object` scoped to an expression
  that the statement does not have now also reports, in emission too, that its
  key takes no such scope, as the keys of a statement did.

Project emission now compares each statement's plan with its column lineage
after every other check: the source fields that the plan's own record gives
for each output must be those that the lineage names. A difference is a defect
in Pietto and is BLOCKED with `PIE-B1008` `internal_lineage_mismatch`, on
PostgreSQL, MySQL, DuckDB and SQLite alike. No statement of the conformance
corpus or of the emission tests is refused by it
([column lineage](../spec/lineage-v1.md#check-in-project-emission)).

`check` now refuses a window over the groups of a JOIN that reads a bare name which
is both an output and a field of the inputs, in a project as in a single file:
PIE-S2335 where several inputs have the field, and PIE-S2102 where one has it and the
output is not that field. `0.2.7` read the output in a project. Give the output
another name:

```pietto
query ranked:
    from customers
    left join orders on orders.customer_id == customers.id
    group by customers.id
    select:
        customer = customers.id
        orders_made = count(orders.id)
        place = rank() window(order by orders_made desc)
```
