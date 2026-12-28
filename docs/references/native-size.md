# Native code size on Linux x86-64

## What grew

Two rebuilds used the same pinned manylinux image and Rust 1.100.0,
each with its own release recipe and a final link map. Their wheel hashes
matched the [0.2.7](../releases/0.2.7.md) and [0.2.9](../releases/0.2.9.md)
records. The respective versions of maturin were 1.16.0 and 1.17.0.
Both source and dependencies changed between releases.

Attribute each nonempty input range within the output ELF `.text` to
its linker input. Count gaps separately as alignment. The input object
owns the bytes even when its code includes functions from other crates.
This measurement cannot separate monomorphization, inlining and new
functionality. A source line count cannot do that either.

| Linker input | 0.2.7 bytes | 0.2.9 bytes | Increase |
| --- | ---: | ---: | ---: |
| `pietto-emit` | 5,292,032 | 12,409,869 | 7,117,837 |
| `pietto-semantic` | 2,962,106 | 8,121,750 | 5,159,644 |
| `pietto-sql` | 543,403 | 4,603,436 | 4,060,033 |
| `pietto-import` | 0 | 4,240,370 | 4,240,370 |
| `pietto-contract` | 0 | 1,795,000 | 1,795,000 |
| `sqlparser` | 0 | 4,502,576 | 4,502,576 |
| Bundled DuckDB | 43,075,307 | 43,080,561 | 5,254 |
| All of `.text`, including other inputs and alignment | 89,071,817 | 127,018,457 | 37,946,640 |

The first three account for 43.05% of the increase and the next three
for 27.77%. Those shares describe uncompressed machine code growth. The
compressed wheel grew from 44,126,678 to 63,102,230 bytes.

## Comparing release profiles

Use the [release recipe](../../tools/native/release/build-manylinux.sh)
with the same input tree (`d07a45f0b0`), timestamp, dependencies and image.
Change only the six package profiles in [Cargo.toml](../../rust/Cargo.toml).
Compare the wheel length, unpack `pietto/_native.abi3.so` and read its
`.text` size with `readelf -SW`. All sizes below are in bytes.

| Package settings | Wheel | Native extension | `.text` |
| --- | ---: | ---: | ---: |
| Original settings on `d07a45f0b0` | 63,102,232 | 160,609,096 | 127,018,457 |
| Size optimization on all six | 58,063,029 | 149,858,376 | 114,461,225 |
| Four codegen units, size optimization on import, contract and sqlparser | 60,371,609 | 153,555,496 | 120,954,697 |
| One codegen unit, size optimization on import, contract and sqlparser | 59,405,812 | 149,583,944 | 118,503,625 |

The control wheel is two bytes larger than the published `0.2.9` wheel.
Only `METADATA` (links in the README) and its `RECORD` entry differ in
content. The native extensions match byte for byte.

The last row is the selected profile. It saves 3,696,420 compressed
bytes (5.86%). The three compilation packages retain Cargo's normal
release speed setting. Size optimization on all six gave a smaller wheel
but increased median compilation times by 3.1% to 11.5% across the
sample below. Fewer codegen units can lengthen builds and increase
peak compiler memory. Measure those separately on each CI platform.

These are controlled development comparisons. The current checkout
also contains new code. Use its actual build for any distribution size
claim. There is no change to the dependency set, feature set, ABI,
exception handling, arithmetic, symbol stripping or wheel targets.

## Checks

The following measurements used Python 3.13.13 on Linux x86-64. They
describe warm files on one host. Times include no database work.

* Install the original wheel and each build in separate environments.
  Assemble the four [model projects](../models.md#run-the-five-reports)
  in shared temporary paths. Compare the complete document bytes and
  status for each of the three example requests and a request naming
  an absent measure, with and without `ProjectSession`. The documents
  matched. Interleave builds and modes with three warmups and 21 timed
  calls for the nation and shipping-mode requests. Across the 16 cells
  the ratios of candidate to baseline medians ranged from 0.950 to
  0.968 for the selected profile. Both modes used a running interpreter.
* Separately interleave 35 timed CLI invocations after three warmups per
  command. A scan of 120 PostgreSQL SELECT files took 45.77 ms against
  46.07 ms, a two-source PostgreSQL catalog draft took 39.71 ms against
  41.45 ms and `contract snapshot-query` took 35.48 ms against 36.02 ms.
  These medians include process startup. Each command returned identical
  bytes and status. These small differences do not establish a general
  speed improvement.
* The development Rust CLI fell from 71,229,984 to 60,269,232 bytes.
  Its 46 comparisons with the installed release, including four expected
  refusals, matched on stdout, stderr, exit status and generated file
  contents. These comparisons covered the four dialects, models, LSP,
  contract queries and SQL import.
