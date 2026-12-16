# Phase91 first project emission review

The [first slice](route.md) starts at `07d02bbd8042794b06bbc578e8e38b6887ac2173`.
S01 removes two copies. The other measurements below assess where reuse
would need stronger evidence.

## Publication and output

On a local Rust release build, a synthetic PostgreSQL project with
128 sources and 96 queries produced a 12,223,345-byte manifest and
12,212,708 bytes of artifacts. In four paired runs with alternating order,
median peak resident memory fell from 81,268 to 70,238 KiB. Every file
matched its previous bytes and the corresponding manifest entry.
The 64 MiB batch limit still applies to the returned bytes.

For each of the [four project examples](../../../examples/projects),
18 observations compared the complete output of the installed baseline
and the original and modified Rust emitters. They covered single and
batch commands, missing inputs, a semantic error, duplicated modules,
shifted source positions, malformed contracts and recovery.
The [CLI tests](../../../tests/test_cli_project_emit_sql.py) now check
the request contract and target environment in the same loop that
compares every batch item with its standalone document. This adds no
project setup or compiler call. The publication test retains its own
fresh directory to exercise creation and refusal of an existing output.

## Replaying stale answers

An isolated 18-step edit sequence started with the
[PostgreSQL example](../../../examples/projects/postgres). Each step
compiled the selected query and the whole project afresh. For each key
below, a simulation kept the first selected document for that key. A
hit was wrong if any returned byte would have differed.

| Simulated key | Wrong hits / all hits |
| --- | ---: |
| Query name | 11 / 16 |
| Selected module's bytes | 10 / 15 |
| Module, kind, name and selected module's bytes | 8 / 13 |
| Module, kind, name and all module paths and bytes | 6 / 11 |
| Previous row plus configuration, target, options, contract path, size and modification time | 2 / 7 |

A copy of `main.pietto` in another module had the same query name and
source text. Only the original had a source mapping. The batch kept both
outcomes, one verified and one blocked. A leading newline changed the
public documents while leaving the SQL identical. Changing the physical
column from `qty` to `pcs` changed SQL despite preserving the contract's
size and modification time. Replacing the first brace with a bracket
under the same conditions caused rejection. Restoring the inputs restored
the original bytes. The hit counts describe this sequence only.

## Isolated parse experiment

A separate build reused only the successful JSON parse and canonical
bytes of the same opened contract within one call. It still bound and
verified every owner. The table gives median milliseconds for 32 simple
queries over 128 declared sources, with eight timed samples per build
after warmup. The same four-target output comparisons passed.

| Target | Original | S01 | S01 with experimental reuse |
| --- | ---: | ---: | ---: |
| PostgreSQL | 619.9 | 592.7 | 537.2 |
| MySQL | 495.1 | 476.7 | 435.1 |

Small, unpadded one-source contracts showed little gain. Adding 256 KiB
of whitespace to one source's contract made parsing material again.
The medians for S01 and experimental reuse were 65.5 and 52.7 ms on
PostgreSQL and 55.0 and 45.2 ms on MySQL. In a separate run of the
96-query publication case the experiment kept the document live longer
and used 850 KiB more peak memory than S01. The experiment stays outside
the compiler.

## Handoff

Keep the current fresh-call contract for later phases. Any proposal to
retain analysis between calls still needs an explicit lifetime, ownership
and invalidation design, including package and source identity, with
independent comparisons to fresh analysis. S01 introduces no cache,
session or incremental Project IR.
