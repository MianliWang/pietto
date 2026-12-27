### Ask a model for its measures with a JSON document

`emit-sql --project ROOT --request FILE` and `pietto.compiler.compile_request` write the SQL of a
[request](../spec/request-v1.md), a document that names a [model](../language.md#models-paths-and-measures),
its dimensions and measures, and the conditions, with no query in the project and no service:

```json
{"format": "pietto.request.v1", "module": "models/sales.pietto", "model": "lineitem",
 "dimensions": ["order.customer.c_mktsegment"], "measures": ["revenue"],
 "where": ["year(order.o_orderdate) == 1995"], "order_by": ["revenue desc"]}
```

- The SQL is that of the same query in a module, on all four targets, with the same options, checks and refusals.
- Each item is one item of the language. An error stands at its line and column in the document, and
  what is no request is the CLI error `request_input`, exit 2.
- `--request -` reads standard input; in Python `request` is a path or the bytes. A request without measures
  gives each combination of the dimensions once, and one without dimensions gives one row.
- The usage text of project `emit-sql` and the epilog of `emit-sql --help` name `--request`. It is alpha.
