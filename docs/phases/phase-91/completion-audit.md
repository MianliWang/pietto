# Phase91 project emission review

The [first two slices](route.md) start from `07d02bbd8042794b06bbc578e8e38b6887ac2173`.
S01 removes two copies. S02 shares a successful JSON parse within one call.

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

## S02 contract parsing

A separate build reused only the successful JSON parse and canonical
bytes of the same opened contract within one call. It still bound and
verified every owner. The table gives median milliseconds for 32 simple
queries over 128 declared sources, with eight timed samples per build
after warmup. The same four-target output comparisons passed.

| Target | Original | S01 | S02 trial |
| --- | ---: | ---: | ---: |
| PostgreSQL | 619.9 | 592.7 | 537.2 |
| MySQL | 495.1 | 476.7 | 435.1 |

Small, unpadded one-source contracts showed little gain. Adding 256 KiB
of whitespace to one source's contract made parsing material again.
The medians for S01 and the S02 trial were 65.5 and 52.7 ms on
PostgreSQL and 55.0 and 45.2 ms on MySQL. In a separate run of the
96-query publication case the experiment kept the document live longer
and used 850 KiB more peak memory than S01.

The [work tests](../../../rust/crates/pietto-emit/tests/work_growth.rs)
keep one scope alive while reopening the same file. A successful parse
serves the second owner. Reopening the file parses it anew. A duplicate
JSON key fails independently for both owners. An empty object parses
once but still fails the contract checks. The existing
[route audit](../../../rust/crates/pietto-exec/tests/forge_l5fp_plan2/test_project_verification_scope.rs)
checks that the shared results are limited to the project membership walk
and this JSON parse. For PostgreSQL and MySQL one additional batch over the
existing owner-selection fixture compares both documents with standalone
emission. The two modules have identical source text, but only one has
a source mapping. Its result is verified and the other's is blocked.

## S03 · Repeating a batch

The [standalone tool](../../../tools/pietto-review/CACHE.md) repeats
analysis before consulting the last successful batch. In seven local
release-build measurements per mode, we alternated the order of fresh
processes, hits in a warm session and disk hits in new processes.
The synthetic PostgreSQL projects used a common shape, one source per
physical table and a direct column query per owner. The times include
reading stdout. Every response matched the fresh document byte for byte.

| Sources | Queries | Full, median ms | Session, median ms | Disk, median ms |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 5.13 | 1.28 | 21.18 |
| 16 | 32 | 113.06 | 7.70 | 29.98 |
| 128 | 32 | 542.96 | 21.88 | 48.57 |
| 128 | 96 | 1,635.63 | 36.45 | 69.67 |

For 96 queries the first write took 1,712 ms and occupied 12,223,431
bytes. Disk hits ranged from 68 to 75 ms. A separate run measured peaks
of 70,272 KiB for a full call, 70,580 KiB when creating the store and
44,396 KiB on a disk hit. A single small query cost more with disk reuse.
The first write on that case took 33 ms. Use the ordinary CLI for
one-off work. These local observations give no latency guarantee.

[Cache tests](../../../tools/pietto-review/tests/cache.rs) use the same
example inputs and compare against CLI batches. Distinct processes are
needed for persistence, a live session for edits and a held lock for
contention. Additional local comparisons covered 18 edit and recovery
steps with full and filtered batches, 96 seeded edits across two projects
and 60 competing requests sharing a directory. No stale result appeared.
A 550-query batch exceeded the 64 MiB output limit and returned the same
rejection without initializing a store. Four package projects bypassed
reuse across repeated calls, manifest drift and restoration.

## Handoff

Keep existing commands stateless. Revisit package reuse only with a
complete manifest and lock binding. Revisit new targets, automatic reuse
or incremental Project IR with their own correctness and cost evidence.
