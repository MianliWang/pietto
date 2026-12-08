### Nesting limits in the native build

The native build bounds how deeply an expression may nest with limits of
its own, so that deep nesting is refused rather than overflowing the
stack. They follow the limits that Python's recursion set in `0.2.3` on
CPython 3.13.13, where `pietto.execution.compile_query` also moves them
with the caller's Python frames and `sys.getrecursionlimit()`, and the
native build refuses as `0.2.3` does, but earlier in these cases:

- a joined query's `on` that chains a comparison and Boolean fields with
  `and`, as `on rows.id == r.id and rows.flag and rows.flag`: one level
  earlier;
- in a project with `schema_version = 1`, a `let` value chained with `+`
  that only `select` reads, in `pietto lsp`: one level earlier;
- `compile_query` after `sys.setrecursionlimit` raises the limit past
  1000 plus the caller's frames: the limits that 1000 sets;
- a nest that a closing token ends, such as parentheses, `abs(abs(…))`,
  `coalesce(…, 1)`, `id + (id + (…))` or `id in (id in (…))`: 6 to 20
  levels earlier than a `0.2.3` process that parses it for the first
  time, and earlier still than one that has parsed such nests before;
- a chain of unary operators before `any(…)` or before an aggregate's
  arguments after `order by`, in some positions, such as a type argument
  or a select item, as `- - … any(id for c in rows)`: one level
  earlier.
