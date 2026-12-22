### Refuse a changed bundle that no source gives

Under a pin computed from its own bytes, `load_bundle` also loaded some
records that `compile_query` never writes, and stopped with a Rust panic on
a moved port. It now refuses these with `PIE-R1004`, and a saved job that
holds them with `PIE-R1009`:

| `detail` | What no source gives |
| --- | --- |
| `COMPILED_DECLARATION_NAME`, `COMPILED_MODULE_PATH` | a declaration's name, namespace or module path |
| `COMPILED_OUTPUT_NAME` | a result column name, or one name twice |
| `COMPILED_PARAMETER_HEADER` | a parameter name, or a header where none can be |
| `COMPILED_ORDER_KEY`, `COMPILED_DISTINCT_ORDER` | the ORDER BY of a query |
| `COMPILED_GENERATED_NAME` | a CTE, column, alias or window name |
| `COMPILED_LITERAL_SLOTS` | slots that the literal policy does not give |
| `COMPILED_VALUE_CLASS` | a port that another unit owns |

Two changes still load: two sibling lets that trade their alias names, and
an ORDER BY moved from one selected column to another. Every bundle that
`export_bundle` writes still loads.
