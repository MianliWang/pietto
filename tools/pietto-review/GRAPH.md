# Review recursive reachability

Use `pietto-import replay-graph FILE` to check what a recursive query
counts. The experimental Linux command walks a finite directed graph
from a local JSON file. It runs no SQL and opens no database. It supports
one step, following an edge whose source equals the current vertex.
[General recursive queries](../../docs/references/legacy-query-review.md#recursive-input)
still need separate review.

## Try two paths to the same vertex

From the root of the checkout, run this example. Both 2 and 3 lead to
4. The last edge takes the walk back to 1.

```sh
work=$(mktemp -d)
cat > "$work/graph.json" <<'JSON'
{
  "mode": "distinct",
  "anchors": [1],
  "edges": [[1,2], [1,3], [2,4], [3,4], [4,1]],
  "max_depth": 3
}
JSON
cargo run --quiet --locked --manifest-path tools/pietto-review/Cargo.toml \
    --bin pietto-import -- replay-graph "$work/graph.json"
```

Change only `mode` to see how the row definition affects termination.
Depth zero holds the anchors.

| Mode | Recursive result | Vertices in report order | `at_bound` | `termination` |
| --- | --- | --- | --- | --- |
| `distinct` | `UNION` over the vertex | 1, 2, 3, 4 | false | `fixed_point` |
| `distinct_depth` | `UNION` over vertex and depth | 1, 2, 3, 4, 1 | true | `depth_bound` |
| `all` | `UNION ALL` with one row per walk | 1, 2, 3, 4, 4, 1, 1 | true | `depth_bound` |

In `distinct`, depth records the shortest distance from any anchor.
A vertex expands just once, even if several paths reach it. Omitting
`max_depth` explores all reachable vertices in this mode. A supplied
bound limits the distance. The other two modes require an explicit
bound because each round around a cycle produces new rows.

## Read the report

`at_bound` means at least one returned row has depth equal to the given
bound. `termination` is `depth_bound` only when one more step would
admit a new row under the chosen equality rule. Otherwise the walk
reached a `fixed_point`. For example, set the bound to 2 in `distinct`
above. Vertex 4 reaches the bound, and its only destination is already
present. Both `at_bound: true` and `fixed_point` apply.

The report lists `rows` in breadth-first order, following input array
order within each expansion. SQL result order needs its own ordering
clause. The entry for vertex 4 in the original example is

```json
{"vertex":4,"depth":2,"via":[{"parent":1,"edge":2},{"parent":2,"edge":3}]}
```

Each `via` entry identifies an input `anchor`, or a `parent` in `rows`
and an input `edge`. All three indexes start at zero. `derivations`
counts these entries, including duplicate attempts through the bound.
The lookahead beyond the bound adds no entries. The example has six
derivations for four rows. A back edge appears in the earlier row's
`via` list, so following these references can lead around a cycle.

## Input and limits

- Supply the fields shown above in a regular UTF-8 JSON file up to 1 MiB.
  Each vertex is a signed 64-bit integer or `null`. Each edge is a
  two-element array in source, destination order.
- Empty `anchors` returns no rows. A single `null` anchor returns one
  row. SQL equality never matches a null source, even to a null vertex.
  An edge with a null destination can yield a terminal null row.
  Both `UNION` modes collapse duplicates including equal null positions.
  In `all`, repeat anchors and parallel edges multiply the rows.
- Supply `max_depth` as an integer from 0 to 256 when present. The
  command accepts up to 4,096 anchors and 4,096 edges. It rejects
  more than 8,192 result rows or 32,768 derivations with `graph_budget`.
- Invalid fields, duplicate JSON keys, missing required bounds and
  exceeded budgets reject the entire report. Exit 2 writes a JSON error
  to stderr and no result to stdout. The report includes vertex values.
  Protect it like the input. A fixed point applies only to the supplied
  rows and step. It cannot establish termination of arbitrary SQL.
