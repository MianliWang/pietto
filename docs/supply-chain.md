# Offline dependency inventories

Use `scripts/supply_chain.py` to review a dependency update or compare four
wheel files with an inventory saved from a trusted build. It writes seven
CycloneDX 1.6 JSON documents to a **new directory**. These are local review
files. The [release procedure](development.md) and published files stay
unchanged.

## Generate and verify

Run from a trusted source checkout with Python 3.13, the project Rust toolchain
and a Cargo registry cache populated for **both** workspaces and all targets.
The tool runs Cargo with `--locked --offline`. It requires no Python extras,
builds no crates and never imports code from a wheel.

For a source review, generate the target graphs before building wheels.

```bash
python3 -I -B scripts/supply_chain.py --out source-inventory
python3 -I -B scripts/supply_chain.py --check source-inventory
```

To include wheel hashes, use the matching release checkout. Point `--dist-dir`
at a directory containing exactly the four native wheels and their
`SHA256SUMS`. Keep the output outside that directory.

```bash
python3 -I -B scripts/supply_chain.py --dist-dir dist --out wheel-inventory
python3 -I -B scripts/supply_chain.py --dist-dir dist --check wheel-inventory
```

`--check` recomputes every document and compares the complete file set and
each byte. A changed, extra or missing file fails the check. A missing
archive, unexpected dependency source, inconsistent wheel set or mismatched
packaged Python files also fails. Save the original inventory separately from the inputs
you plan to verify.

## Compare two revisions

Generate and verify a directory for each checkout with the same tool.
Then compare those two saved sets without running Cargo or reading wheels.

```bash
python3 -I -B scripts/supply_chain.py --compare before-inventory after-inventory
```

The command writes JSON to stdout and leaves both directories untouched.
Exit 0 means the comparison succeeded, including when differences exist.
Exit 1 means an input was refused. Use the original seven files in each
directory. A missing target or a projection inconsistent with the Rust lock
fails the comparison. Run `--check` separately to establish agreement with
the source checkout.

Read each `lock:` and `projection:` entry separately. An empty object means
no reported changes in that scope. For example, updating a development
crate can change `lock:rust/Cargo.lock` while all four projections stay
empty. Changes to `lock:tools/pietto-review/Cargo.lock` concern the standalone
tools. For Python, `usage` distinguishes `tool:` groups from `extra:` groups.

- `added` and `removed` list component identities. `versions` groups replacements
  by source and name after retaining unchanged versions. If multiple versions
  change, the report lists both sets without guessing a pairing.
- `edges` shows changed direct dependencies of retained identities.
- `digests` compares hashes under the same identity, including individual
  Python artifact URLs, vendor inputs and any recorded wheel observations.
  Digest and usage pairs are ordered before, after. A null entry means the
  corresponding input was absent.

## Read the inventory

Each document has a root in `metadata.component`. Follow `dependencies` by
`bom-ref` to see direct edges. The output uses stable identifiers and omits
local paths and timestamps.

| File | What it covers |
| --- | --- |
| `rust.cdx.json` | Main Cargo lock and resolved graph across targets, including development and build dependencies. |
| `review.cdx.json` | Separate Cargo lock and graph of the [standalone review tools](../tools/pietto-review/README.md). |
| `python.cdx.json` | `uv.lock` across environment markers. The base package has no required Python dependencies. `pietto:usage` names each optional extra or development group that reaches a component, including transitive dependencies. |
| `<wheel>.whl.cdx.json` | One graph per release target, rooted at `pietto-native`. Uses the same Cargo feature, targets and normal edges without procedural macros as [the licence generator](../scripts/gen_native_notices.py). |

Lock inventories include manifest and lock digests. The tool checks cached
crates.io archive hashes against Cargo locks. It records the patched DuckDB
source tree digest, patch digest and upstream archive pin separately. For
Python it checks the optional pins against `pyproject.toml` and records the
PyPI URLs and hashes from the lock. In a checkout with the
[temporary Pillow constraint](development.md#install-from-a-checkout), the
inventory records the GitHub archive instead. The constraint and locked
package must agree on its URL and SHA-256. Checkouts without the constraint
still require PyPI for Pillow. These records describe available distributions
across platforms. They do not verify downloaded Python packages or installed
files.

Every target graph starts at a **projection**. The `pietto:expected_wheel`
and `pietto:expected_feature` properties describe the release configuration.
With `--dist-dir` the tool checks the wheel set, sums, platform tags, metadata,
entry points, packaged Python files, licences and `RECORD` using the release
checks. It records `pietto:observed_wheel_sha256`,
`pietto:observed_extension_sha256` and `pietto:observed_marker` separately.
Those fields identify the input bytes. They add no edges to the graph.

See also the [distribution measurements](../tools/distribution/README.md)
and the [signed handoff rehearsal](../tools/publishing/README.md).

## Limits of the evidence

Both a full build and a smaller extension built without DuckDB can pass the
packaging checks. Only the release build evidence and independent rebuilds
can connect a particular binary to the expected build. The marker is read
from the wheel and checked for format only.
The inventory does not inspect linker output, enumerate bundled C/C++
components, scan system libraries or check vulnerability advisories. It does
not authenticate the archive cache's unpacked files or the local checkout.
Keep the vendored source check, independent wheel rebuilds and publication
checks in the [native validation process](development.md#native-validation).
Anyone able to replace both the inputs and the reference inventory can
recompute matching hashes.
