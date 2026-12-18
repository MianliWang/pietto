# Measure the cost of bundling DuckDB

The developer experiment compares Linux x86-64 wheels from one checkout.
The control uses Pietto's packaged features. The other build disables the
Rust `duckdb` feature in an isolated archive. It keeps the version, metadata,
licenses, extras and entry points so the difference is measurable. Both files
have the **same name**. Keep them in separate directories. Never publish the
experimental wheel or put it in an installer cache or a shared wheelhouse.

## Measurements

At `85a716e82` the experimental wheel was **52.8% smaller**. Nearly all the
difference came from the compiled extension. The cost includes everything
pulled in by the feature, including its effects on linking and compression.

| Linux x86-64, CPython 3.13.13 | Bundled | Without DuckDB |
| --- | ---: | ---: |
| Wheel in bytes | 44,116,405 | 20,830,019 |
| Compressed native member in bytes | 43,806,068 | 20,519,689 |
| Unpacked wheel members in bytes | 115,884,317 | 53,658,548 |
| Offline pip install median in ms | 539.3 | 362.7 |
| Minimum to maximum in ms | 534.9–573.3 | 357.6–385.6 |

Each build had six installs with alternating order on one WSL2 machine
using pip 26.0.1. The timer covers pip startup, resolution and installation
from local files into fresh environments, with bytecode compilation and
pip caching off. It excludes environment creation, downloads, extras and
the probes. The filesystem cache was warm. The range describes these runs
only. Neither the timing nor the size ratio predicts other platforms.

Both builds used Rust 1.100.0, maturin 1.16.0, the same pinned manylinux
image below, the same release profile and the commit timestamp. The control
was the existing Gate 2 artifact. The experimental build used cached tools
and registry sources with networking disabled, six build jobs and
`--locked --offline`. Both passed the manylinux check. This comparison
does not measure build time or qualify a release. The same base and replay
checks passed on CPython 3.14.5 without the extra. On CPython 3.12.13,
offline pip refused each local file as an unsupported wheel.

For context, the four **released** 0.2.7 wheels had these sizes after
checking their SHA256SUMS. They predate the control at the same version.

| Released platform tag | Wheel in bytes | Compressed native member in bytes |
| --- | ---: | ---: |
| `manylinux_2_28_x86_64` | 44,126,678 | 43,818,873 |
| `manylinux_2_28_aarch64` | 40,574,170 | 40,266,369 |
| `macosx_11_0_arm64` | 37,171,324 | 36,863,525 |
| `win_amd64` | 36,730,058 | 36,422,273 |

## Repeat the comparison

Use trusted inputs only. The probes run the installed native code and the
checkout's [consumer sample](../../tests/_pietto_release_consumer.py). Run
from a Linux x86-64 checkout with Git, Docker and GIL-enabled CPython 3.13
with `venv` and `ensurepip`. Set `PYARROW_WHEEL` to the matching local wheel
from [the lock](../../uv.lock). The offline installer uses only the named
files. Omit `--pyarrow-wheel` to run just the base and replay probes.

Build both wheels with the pinned [manylinux recipe](../native/release/build-manylinux.sh).
That recipe downloads its pinned tools and Cargo inputs. An existing control
from the same commit and recipe can be reused.

```bash
set -euo pipefail
commit=85a716e82b2a51397d2602ca64cc6380725e8fa7
work=$(mktemp -d)
image=quay.io/pypa/manylinux_2_28_x86_64@sha256:d086f64cddcace250ef0f0073583c51b8298159303290a730c9f59bd91edfd2c
export SOURCE_DATE_EPOCH=$(git show -s --format=%ct "$commit")
for variant in full small; do
    mkdir -p "$work/$variant/src" "$work/$variant/out"
    git archive "$commit" | tar -x -C "$work/$variant/src"
done
python3.13 -I - "$work/small/src/pyproject.toml" <<'PY'
import sys, tomllib
from pathlib import Path
path = Path(sys.argv[1])
text = path.read_text()
before = tomllib.loads(text)
assert before["tool"]["maturin"]["features"] == ["duckdb"]
before["tool"]["maturin"]["features"] = []
changed = text.replace('features = ["duckdb"]', 'features = []')
assert tomllib.loads(changed) == before
path.write_text(changed)
PY
for variant in full small; do
    docker run --rm --cpus=6 -e CARGO_BUILD_JOBS=6 -e SOURCE_DATE_EPOCH \
        -e HOST_UID="$(id -u)" -v "$work/$variant/src:/io:ro" \
        -v "$work/$variant/out:/out" "$image" bash /io/tools/native/release/build-manylinux.sh
done
python3.13 -I tools/distribution/compare.py --source "$work/full/src" \
    --full "$work/full/out/"*.whl --without-duckdb "$work/small/out/"*.whl \
    --pyarrow-wheel "$PYARROW_WHEEL" --rounds 6 > "$work/results.json"
```

The comparison emits JSON with archive and member sizes, digests, per-run
install times, installed distributions, emission document digests and route
outcomes. It checks that the two wheel contents match except for the native
extension, its implementation marker and RECORD. Pass `--released-dir DIR`
to additionally measure four previously authenticated Pietto wheels by
reading the archives. The comparison never installs the latter.

## What changes

The [native build](../../rust/crates/pietto-native/build.rs) includes features
in the code identity. PostgreSQL and MySQL query bundles round-trip within
each build. Loading either bundle in the opposite build, with all three
original caller records, yields `PIE-R1005`. Switching builds requires
recompilation even for these two dialects.

Both bare installations contain only Pietto and the environment's pip.
The consumer sample checks CLI diagnostics, Python compilation and refusal
before a PostgreSQL connection. For the [four project examples](../../examples/projects/),
the CLI JSON matches `compile_sql` byte for byte, including DuckDB SQL.
PostgreSQL and MySQL capability reports match across builds too. These
checks do not execute against PostgreSQL or MySQL.

Without PyArrow, both builds refuse a table-free DuckDB query with
`PIE-R2001` and detail `ARROW_DEPENDENCY_MISSING`. Selecting
`[execute-duckdb]` brings in only PyArrow. With that extra installed,
both read an isolated SQLite STRICT table and return 2024-02-29 and hour 23.
The control reads Arrow waits of 2, NULL, 3, 8 and 12, returning count 4
and median 5.5. The experimental build refuses with `PIE-R2001` and
`EXECUTION_DEPENDENCY_MISSING`. An extra cannot restore a native feature.

Keep the bundled engine in the four public wheels. A separate engine
distribution would require an explicit interface and identity policy,
an installation and upgrade path, and new evidence for Arrow ownership,
cancellation, dependency checks and replay. This experiment leaves the
[support matrix](../../docs/spec/support-matrix-v1.md) unchanged.

## How small is the compiler CLI alone?

For a job that checks source and writes SQL, try the existing Rust binary
in a checkout. This development build needs no Python environment to run.

```bash
cargo build --locked --release --manifest-path rust/Cargo.toml --bin pietto
rust/target/release/pietto check --project examples/projects/postgres
rust/target/release/pietto emit-sql --project examples/projects/postgres \
    --module main.pietto --kind query --name order_totals \
    --dialect postgres --emission-contract contract.json --format json
```

With `CARGO_TARGET_DIR` set, use its `release/pietto`. The binary has no
Python API or query execution drivers. It can still emit DuckDB SQL.
The [supported installation](../../README.md#install) remains the native
wheel. A local Linux build gives no portability guarantee on other hosts.

At `9f366cbc0` on Linux x86-64, Rust 1.100 built a stripped 30,364,304-byte
executable. Gzip level 6 reduced it to 11,519,156 bytes. The complete
manylinux wheel for that commit occupied 44,067,540 bytes with 115,797,500
bytes of uncompressed members. The formats, build environments and
available features differ. The earlier two-wheel experiment isolates
the cost of DuckDB more closely.

The CLI and the installed wheel agreed on exit status, stdout and stderr
for 383 pairs of local check and emission commands, including refusals
across all four targets. Median elapsed time in milliseconds for a fresh
process on the same WSL2 host was as follows.

| Invocation | Rust binary | Wheel entry point on CPython 3.13.13 |
| --- | ---: | ---: |
| `--help` | 1.3 | 36.3 |
| PostgreSQL project check with JSON output | 4.5 | 40.0 |
| PostgreSQL emission above | 10.8 | 49.1 |

Two warm-up pairs preceded 30 measured pairs per case. Order alternated
and both streams were captured. The timings include launch and shutdown
on a warm filesystem during development. They do not measure a persistent
Python process, database time or a production deployment.
