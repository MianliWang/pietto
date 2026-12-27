### Models in the editor

`pietto lsp` knows the [models](../language.md#models-paths-and-measures) of a file or project, whose names had no hover,
no definition and no completion.

- **Hover.** A path shows the relation that it leads to, how many rows it reaches and the key that says so; a dimension
  and a measure their type and definition; a model its relation, its keys and its members. Where a query reads a measure,
  the hover also says how the query computes it: whose rows it counts once, by which of the forms that `emit-sql`
  [names](../spec/project-cli-json-v2.md#measures), and whether the groups add up to the whole.
- **Go-to-definition** follows each step of `customer.nation.n_name`: the path in the model of `orders`, the path in the
  model of `customer`, the field in its shape.
- **Completion** offers the members of a relation with its columns, after `orders.`, after `orders.customer.` and by their
  bare names; a measure only in `select`, `having` and a model, and the paths after `for l in`. In a model, and behind a path to
  many rows, it offers what can be read there. The words `model` and `total` are in the fixed part of the list.
- **Quick fix.** Where a refused aggregate has a measure (PIE-S2381, PIE-S2333), `Read orders.order_total` writes it.

A file that does not check keeps these answers while the items of the model that they rest on stand.

`pietto package update` lists a `model` as changed also through what it names: its relation, the relations of its paths, a
function or another model. A query that reads a member of a changed model is listed through that model.
