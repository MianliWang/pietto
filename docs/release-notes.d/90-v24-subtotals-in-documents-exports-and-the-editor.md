### Subtotals in lineage, exports and the editor

- When a query's own GROUP BY expands to multiple grouping sets, the JSON of `emit-sql` for a file
  or project includes [`grouping_sets`](../spec/project-cli-json-v2.md#grouping-sets). It lists the
  keys, the keys of each set, and which outputs are keys or flags. `pietto capabilities` repeats it.
  A single set, even one written with `grouping sets`, leaves the document unchanged.
- `pietto explain --lineage` says of each GROUP BY key of such a query
  [in which sets it groups the rows and which total it](../spec/lineage-v1.md#row-roles).
- `pietto export-dbt` and `pietto export-cube` write the sets and flags into the model's `meta`.
  The description explains that each input row contributes once to each set at grouping time.
  HAVING, QUALIFY, DISTINCT and LIMIT can remove result rows.
- The editor offers a [quick fix](../editor-lsp.md#quick-fixes) for PIE-S2393 that selects a flag
  such as `all_nation = grouping(nation)` beside the key. The warning stands alone with `distinct`
  (the flag could split identical rows), with `limit`, in a set operand or when the proposed
  name might conflict with another binding or exceed a target's identifier limit.
