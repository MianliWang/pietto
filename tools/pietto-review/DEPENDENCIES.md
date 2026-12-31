# Dependencies of the Linux review tools

[Tools and build instructions](README.md) · [Repository notices](../../THIRD_PARTY_NOTICES.md)

This workspace builds local binaries from a checkout. Installing the Python
wheel does not install these programs. The parser and converter that they use are
the crate `pietto-import` of the compiler's workspace, which is in the wheel.

## Reproduce the inventory

Run these commands from the repository root with its pinned Rust toolchain.
Cargo may download locked crates the first time. Add `--offline` after the
cache is populated.

```sh
cargo tree --manifest-path tools/pietto-review/Cargo.toml --locked
cargo metadata --manifest-path tools/pietto-review/Cargo.toml --locked --format-version 1 |
  python3 -c 'import json, sys
for p in sorted(json.load(sys.stdin)["packages"], key=lambda p: (p["name"], p["version"])):
    if p["source"]:
        print(p["name"], p["version"], p["license"] or p["license_file"], p["manifest_path"])'
```

[Cargo.toml](Cargo.toml) specifies the direct dependencies and the local
compiler crates. [Cargo.lock](Cargo.lock) pins the complete resolution,
including packages for other targets. Use the reported manifest directories
to inspect the actual license and notice files for a particular build.

| Direct registry dependencies | Use |
| --- | --- |
| `sqlparser` (only the `std` feature) | Parse selected SQL offline. The importer checks the supported subset separately. The version is the one that `pietto-import` and `pietto-contract` pin. |
| `serde`, `serde_json` | Read and write structured evidence. |
| `sha2`, `hmac`, `getrandom` | Content digests, message authentication and randomness. |
| `rustix` | Filesystem and process operations on Linux. |
| `rusqlite` | Read approved synthetic snapshots in memory for `run-federation`. The lock selects the same bundled SQLite 3.53.2 as the compiler workspace. The `serialize`, `hooks` and `limits` features allow read-only deserialization and bounded work. |

The wheel's [native inventory](../../LICENSES/Rust-crates.txt) follows a
different build graph. When changing the review lock, compare the metadata
above and inspect new upstream terms and notices before distributing a
derived artifact. The workspace currently ships as source only.

## Apache DataFusion sqlparser-rs

The importer builds against `sqlparser` 0.64.0 under the
[Apache License 2.0](../../LICENSES/Apache-2.0.txt). The crate includes
`LICENSE.TXT` and the following `NOTICE.TXT`.

```text
Apache DataFusion sqlparser-rs
Copyright 2024-2026 The Apache Software Foundation

This product includes software developed at
The Apache Software Foundation (http://www.apache.org/).
```
