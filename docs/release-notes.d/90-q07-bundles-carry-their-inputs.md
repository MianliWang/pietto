### A query bundle carries what the compiler read, and a load compiles it

`export_bundle` wrote the compiled query, and `load_bundle` checked it. Under a
pin computed from changed bytes, a load could so accept a query that the
accepted project does not contain, such as `where qty > 30` for `where qty >
3`. A bundle now has the format `pietto.compiled-execution.v3` and holds the
inputs of the compile: the text of the query's module and of every module it
imports, in canonical form and without comments, the emission contract as far as
the query reads it, the query's name, the dialect and the literal policy.
`load_bundle` computes the producer from these bytes, compares it with
`accepted_producer`, and only then compiles them. A changed bundle has another
producer and is refused, whether its source compiles or not. One query has one
bundle: bytes that say the same in another layout, or hold a module that the
query's module does not import, are refused under any records.

What this changes for you:

- **A bundle is source.** It shows the definitions of all modules that the
  query's module imports, also those the query does not read. Give it only to
  those who may read these modules.
- **Bundles are smaller.** Those of the documentation's example are about 2 KB.
- **A load takes about as long as a compile**, and an export up to about twice
  as long, because it writes each module in canonical form, loads its own bytes
  and compares the SQL, the slots with their values and the parameters with the
  query's own. Keep a loaded query to run it more than once.
- **Fewer changes give a new bundle.** Comments, formatting and modules outside
  the imports of the query's module no longer change its bytes, pin or producer.
- **Export again.** Bundles and saved jobs of an earlier release are not read.
  They were refused before too, because the installed code changed.

The refusals of `load_bundle` have new `detail` words, and two of them another
`code`. A changed query under a pin computed from its bytes is always
`PIE-R1008` now; some changes were `PIE-R1004` or `PIE-R1999` before. The pin is
compared before the bytes are read, so bytes with a closing bracket that has no
opening one, or with brackets more than 32 deep, are `PIE-R1007` under a pin that
does not name them, where they were `PIE-R1008`. A saved job whose stored bundle
fails such a check keeps `PIE-R1009`, now with the same word:

| `code` | New `detail` | Old `detail` |
| --- | --- | --- |
| `PIE-R1005` | `accepted_compatibility_mismatch` | `PUBLIC_BUNDLE_CODE_IDENTITY` |
| `PIE-R1002` | `bundle_size_out_of_range` | `PUBLIC_BUNDLE_SIZE` |
| `PIE-R1007` | `bundle_pin_mismatch` | `COMPILED_CONTENT_PIN` |
| `PIE-R1008` | `bundle_format_mismatch` | the `COMPILED_*` words for bytes that are not a bundle, such as `COMPILED_JSON` |
| `PIE-R1008` | `bundle_compatibility_mismatch` | `COMPILED_COMPATIBILITY` |
| `PIE-R1008` | `bundle_producer_mismatch` | `COMPILED_COMPATIBILITY`, and the other `COMPILED_*` words for a changed query |
| `PIE-R1008` | `bundle_inputs_failed` | none |

The message of `PIE-R1008` names these reasons. It also names the reason of
`recover`, which refuses with this code a pin, producer or compatibility that is
not the one of the query's bundle.

`export_bundle` and the calls that save a job refuse with `PIE-R1004`
`bundle_inputs_unrepresentable` a query with a module of more than 1 MiB in
canonical form, inputs of more than 32 MiB, or an emission document that is over
its limit (16 MiB, or the contract's `artifact_bytes`) in canonical form only.
`PIE-R1004` `internal_bundle_mismatch` says that the bytes do not give the same query
again: this is a defect in Pietto, please report it. `PUBLIC_BUNDLE_UNSUPPORTED`
is gone, because no bundle can hold a guard program or a refinement.

A query whose SQL or emission document is over its byte limit, or whose SQL has
more nodes, columns or parameters than the contract's `resource_limits` allow,
is refused with `PIE-B1007` when it is compiled, too. For some MySQL queries,
such as a sum of `Float` fields, and for a JOIN on `same_value` on PostgreSQL as
well, the refusal named a form that Pietto does not emit, such as `PIE-B1003`
`join_on_expression_not_admitted`.
