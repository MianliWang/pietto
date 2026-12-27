### Hover, go-to-definition and completion in every table and query

`pietto lsp` answered hover and go-to-definition only in relations without a
JOIN, a grouping or a window, and completed the words that the open file
already had. It now answers for every name that the analysis resolves, in every
clause: JOINs and their conditions, relationship calls, `any` and `in` over
relations, `group by`, `having`, windows, `qualify`, `order by`, set
operations, nested results, `def` and `let` bodies and `change` blocks, in a
single file and across the modules of a project.

- Hover shows the type of a column, an output, a `let` and a parameter, with
  `| None` where the value can be missing and `(nullability unknown)` where the
  check does not tell, the columns of a source, table,
  query, shape or row name, the signature of a `def` and the value of a
  constant. A built-in function shows its signatures and one sentence, those of
  the new [function table](../language.md#function-table).
- Go-to-definition leads to the place that introduced the name: the shape
  field, the output of the table or query that is read, the `let`, the
  parameter, or the declaration in another module.
- In a file that does not check, each word that you did not change keeps the
  answers of the last good analysis, at the place where it stands now, while
  what it is read through (its `from`, its row, the declarations behind it)
  stands unchanged.
- Completion offers first what the place can read, with its type: the columns
  of the relations that the query reads, its row names, `let` names and
  parameters, and in `having`, `qualify`, `order by` and `ensure` the outputs of
  its `select`; after `from`, `join` or `in` the relations in scope; after a dot
  the columns of that input alone; after `from "module" import` what the module
  exports. The keywords, built-in names and words of the file follow, as
  before, but after a dot or in an import. A comment and a string are offered
  nothing. The dot is a trigger character.

Some answers changed. A hover's text has the type after the name, `field id:
Int` where it was `field id`, and the columns after a relation's name. The hover of a
word covers that word, not a whole statement: a keyword such as `from` has
none, and the premises of a table or query stand at its name instead of on its
whole first line, as do a catalog snapshot's columns at the name of a source.
Go-to-definition of an output's alias leads to the alias. Each completion item
that the place can read has a `detail` and a `sortText`.

These features are alpha, and their page,
[LSP editor facts](../spec/lsp-editor-facts-v1.md#first-facts), states the exact
rules. Rename and signature help are not provided.
