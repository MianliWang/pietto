"""G6: the Rust workspace keeps its crate graph and the crate policy (r19 G6, PL.120 (11)).

    python3 -I scripts/crate_graph.py RUST_DIR [--now 2026-12-04T00:00:00Z]

RUST_DIR holds the workspace's Cargo.toml and Cargo.lock. Run `cargo fetch --locked` first:
the script runs cargo metadata and cargo tree with --locked --offline and reads each locked
crate's publication time from cargo's index cache.

Crate graph (normal and build dependencies; dev-dependencies are exempt):
  1. every member has a role in ROLES;
  2. base crates depend only on base crates, compile crates on base and compile, runtime
     crates on base, compile and runtime; no member depends on the shell, pietto-native;
  3. only pietto-native depends on pyo3: no other member reaches a PyO3 crate (pyo3 or
     pyo3-*), directly or through third-party crates;
  4. the workspace forbids unsafe_code; every member inherits the workspace lints and every
     library or binary root says #![forbid(unsafe_code)], except that an UNSAFE crate may
     instead deny it: then its [lints] are the workspace's with unsafe_code and
     undocumented_unsafe_blocks denied, its roots say #![deny(unsafe_code)], and no inner
     attribute or module declaration in its sources allows unsafe_code.
Crate policy:
  5. every registry requirement of a member is exact (=x.y.z);
  6. every locked package is a member, comes from crates.io with a checksum, or is a VENDORED
     crate at vendor/<name> with its reviewed patch vendor/patches/<name>-<version>-*.patch;
  7. every other locked package's licence is satisfiable from LICENCES; CC0-1.0 also counts
     when no TARGETS build compiles the package;
  8. every other locked package was published at least 14 days before --now (default: now).
Release graph (what the wheel builds: pietto-native's normal and build edges with every feature,
on every target):
  9. it enables no forge-* feature (test-only seams) and holds no DEV_ONLY crate.
No-network guard (Phase84: only pietto-fetch, a runtime crate, holds network code):
 10. base and compile crates reach, by normal and build edges through third-party crates, only
     the third-party crates in COMPILE_REACH, and no locked rustix enables its net feature;
 11. every target root of a base or compile crate, test targets included, says SOCKET_FORBID,
     so clippy refuses any later allow of the socket bans in rust/clippy.toml; pietto-fetch's
     sources never say "dangerous" (no TLS verification bypass); in pietto-native only
     src/fetch.rs names pietto_fetch;
 12. pietto-native is the only member that depends on pietto-fetch, and pietto-fetch depends on
     exactly the members in FETCH_DEPENDENCIES, so it reaches no driver's TLS configuration.
Toolchain runtimes (SW-26): the GCC runtime parts that gcc-toolset links into the Linux wheels
(GPL-3.0-or-later WITH GCC-exception-3.1) and the Windows wheel's static MSVC runtime (Microsoft's
distributable code) are admitted as toolchain runtimes only, never as a crate's licence, so rule 7
refuses a crate under them; tools/native/release/check_wheel.py checks each wheel carries their
notices. macOS's libc++ (Apache-2.0 WITH LLVM-exception) is within the list already.
Prints one line per violation, sorted; exits 1 when there is any.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
from typing import Any

ROLES = {
    **dict.fromkeys(
        (
            "pyvalue",
            "pietto-observe",
            "pietto-diag",
            "pietto-toml",
            "pietto-ast",
            "pietto-syntax",
            "pietto-argparse",
        ),
        "base",
    ),
    **dict.fromkeys(
        (
            "pietto-semantic",
            "pietto-ir",
            "pietto-sql",
            "pietto-cli-text",
            "pietto-metadata",
            "pietto-project-base",
            "pietto-winfs",
            "pietto-project-core",
            "pietto-package",
            "pietto-capability",
            "pietto-project",
            "pietto-qbir",
            "pietto-plan",
            "pietto-emit",
            "pietto-contract",
            "pietto-import",
            "pietto-lsp",
            "pietto-cli-core",
        ),
        "compile",
    ),
    **dict.fromkeys(
        (
            "pietto-compiled",
            "pietto-results",
            "pietto-adbc",
            "pietto-drivers",
            "pietto-exec",
            "pietto-jobs",
            "pietto-execution",
            "pietto-interop",
            "pietto-fetch",
        ),
        "runtime",
    ),
    "pietto-native": "shell",
}
ALLOWED = {
    "base": {"base"},
    "compile": {"base", "compile"},
    "runtime": {"base", "compile", "runtime"},
    "shell": {"base", "compile", "runtime"},
}
# The crates that deny unsafe_code instead of forbidding it, each by its lead ruling.
UNSAFE = {
    "pietto-native": "R-W9-27",
    "pietto-winfs": "R-W9-31",
    "pietto-adbc": "R-W9-40",
}
VENDORED = {"duckdb": "R-W9-51"}
# Third-party crates admitted as dev-dependencies only, each by its lead ruling.
DEV_ONLY = {"ruzstd": "l5vecslim"}
LICENCES = {
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Zlib",
}
# PL.125 (3): an exception that only adds permissions leaves the licence it modifies.
# GCC-exception-3.1 stays out: SW-26 admits it for the GCC toolchain runtime, not for crates.
LICENCE_EXCEPTIONS = {"LLVM-exception"}
TARGETS = (
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
)
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
MIN_AGE = timedelta(days=14)
ROOT_KINDS = {"lib", "rlib", "cdylib", "dylib", "staticlib", "proc-macro", "bin"}
EXACT = re.compile(r"=\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.+-]+)?")
# Enforce site-local exceptions in normal Rust source. This source check
# complements rustc's lint and cannot inspect macro expansions.
UNSAFE_OVERRIDE = r"\[[^\]]*\b(?:allow|expect|warn)\s*\([^)]*\bunsafe_code\b[^\]]*\]"
INNER_ALLOW = re.compile(r"#!\s*" + UNSAFE_OVERRIDE)
MODULE_ALLOW = re.compile(
    r"^\s*#\s*"
    + UNSAFE_OVERRIDE
    + r"(?:\s|//[^\n]*|/\*[\s\S]*?\*/|#\s*\[[^\]]*\])*+"
    + r"(?:pub(?:\s*\([^)]*\))?\s+)?mod\b",
    re.MULTILINE,
)
# Rule 10: the third-party crates that base and compile crates reach (all features, all targets;
# Phase84 S2). A crate added here is reviewed for sockets first.
COMPILE_REACH = {
    "bitflags",
    "block-buffer",
    "cfg-if",
    "cmov",
    "const-oid",
    "cpufeatures",
    "crypto-common",
    "ctutils",
    "digest",
    "equivalent",
    "errno",
    "getrandom",
    "hashbrown",
    "hybrid-array",
    "indexmap",
    "libc",
    "linux-raw-sys",
    "log",
    "r-efi",
    "rustix",
    "sha2",
    "sqlparser",
    "tinyvec",
    "typenum",
    "unicode-normalization",
    "wasip2",
    "windows-link",
    "windows-sys",
    "wit-bindgen",
}
SOCKET_FORBID = "#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]"
FETCH_DEPENDENCIES = {
    "pietto-cli-core",
    "pietto-package",
    "pietto-project-base",
    "pietto-project-core",
    "pyvalue",
}


def satisfiable(expression: str, allowed: set[str]) -> bool:
    """True when some choice in the SPDX expression needs only allowed licences."""
    tokens = re.findall(r"\(|\)|[A-Za-z0-9.+-]+", expression.replace("/", " OR "))
    position = 0

    def take() -> str:
        nonlocal position
        position += 1
        return tokens[position - 1] if position <= len(tokens) else ""

    def peek() -> str:
        return tokens[position] if position < len(tokens) else ""

    def atom() -> bool:
        token = take()
        if token == "(":
            value = disjunction()
            return take() == ")" and value
        value = token in allowed
        if peek() == "WITH":
            take()
            value = take() in LICENCE_EXCEPTIONS and value
        return value

    def conjunction() -> bool:
        value = atom()
        while peek() == "AND":
            take()
            value = atom() and value
        return value

    def disjunction() -> bool:
        value = conjunction()
        while peek() == "OR":
            take()
            value = conjunction() or value
        return value

    return disjunction() and position == len(tokens)


def published(cargo_home: Path, name: str, version: str) -> datetime | None:
    """The version's publication time in cargo's sparse index cache, if it is there."""
    key = name.lower()
    if len(key) < 3:
        relative = f"{len(key)}/{key}"
    elif len(key) == 3:
        relative = f"3/{key[0]}/{key}"
    else:
        relative = f"{key[:2]}/{key[2:4]}/{key}"
    for cache in sorted((cargo_home / "registry/index").glob("*/.cache")):
        if (cache / relative).is_file():
            for chunk in (cache / relative).read_bytes().split(b"\0"):
                if chunk.startswith(b"{"):
                    entry = json.loads(chunk)
                    if entry.get("vers") == version and "pubtime" in entry:
                        return datetime.fromisoformat(entry["pubtime"])
    return None


def third_party_reached(
    start: str,
    nodes: dict[str, list[dict[str, Any]]],
    names: dict[str, str],
    members: set[str],
) -> set[str]:
    """The third-party crates that the package `start` reaches by normal and build edges,
    through third-party crates only: each other member is checked as itself."""
    reached, seen, pending = set(), {start}, [start]
    while pending:
        for dep in nodes.get(pending.pop(), ()):
            kinds = {kind["kind"] for kind in dep["dep_kinds"]}
            if dep["pkg"] in seen or kinds <= {"dev"} or dep["pkg"] in members:
                continue
            seen.add(dep["pkg"])
            reached.add(names[dep["pkg"]])
            pending.append(dep["pkg"])
    return reached


def violations(
    rust: Path,
    metadata: dict[str, Any],
    compiled: set[tuple[str, str]],
    cargo_home: Path,
    now: datetime,
) -> list[str]:
    found = []
    lints = (
        tomllib.loads((rust / "Cargo.toml").read_text("utf-8"))
        .get("workspace", {})
        .get("lints", {})
    )
    if lints.get("rust", {}).get("unsafe_code") != "forbid":
        found.append('workspace: [workspace.lints.rust] unsafe_code is not "forbid"')
    denied = {
        **lints,
        "rust": {**lints.get("rust", {}), "unsafe_code": "deny"},
        "clippy": {**lints.get("clippy", {}), "undocumented_unsafe_blocks": "deny"},
    }
    ids = set(metadata["workspace_members"])
    members = {p["name"]: p for p in metadata["packages"] if p["id"] in ids}
    nodes = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}
    names = {p["id"]: p["name"] for p in metadata["packages"]}
    for name, package in sorted(members.items()):
        role = ROLES.get(name)
        if role is None:
            found.append(f"{name}: has no role in ROLES")
        manifest = tomllib.loads(Path(package["manifest_path"]).read_text("utf-8"))
        expected = "#![forbid(unsafe_code)]"
        if (
            manifest.get("lints", {}).get("workspace") is not True
            and name not in UNSAFE
        ):
            found.append(f"{name}: does not inherit the workspace lints")
        elif manifest.get("lints", {}).get("workspace") is not True:
            expected = "#![deny(unsafe_code)]"
            if manifest.get("lints") != denied:
                found.append(
                    f"{name}: [lints] are not the workspace's with unsafe_code and "
                    "undocumented_unsafe_blocks denied"
                )
            for source in sorted(Path(package["manifest_path"]).parent.rglob("*.rs")):
                text = source.read_text("utf-8")
                if MODULE_ALLOW.search(text):
                    found.append(
                        f"{name}: {source.name} allows unsafe_code on a module"
                    )
                if INNER_ALLOW.search(text):
                    found.append(
                        f"{name}: {source.name} allows unsafe_code in an inner attribute"
                    )
        reached = third_party_reached(package["id"], nodes, names, ids)
        if name != "pietto-native":
            for crate in reached:
                if crate == "pyo3" or crate.startswith("pyo3-"):
                    found.append(f"{name}: depends on {crate} (only pietto-native may)")
        if role in ("base", "compile"):
            for crate in reached - COMPILE_REACH:
                found.append(
                    f"{name}: {role} crate reaches {crate}, not in COMPILE_REACH"
                )
        for target in package["targets"]:
            root = Path(target["src_path"])
            text = root.read_text("utf-8")
            if ROOT_KINDS & set(target["kind"]) and expected not in text:
                found.append(f"{name}: root {root.name} lacks {expected}")
            if role in ("base", "compile") and SOCKET_FORBID not in text:
                found.append(f"{name}: root {root.name} lacks {SOCKET_FORBID}")
        crate_dir = Path(package["manifest_path"]).parent
        if name == "pietto-fetch":
            for source in sorted(crate_dir.rglob("*.rs")):
                if "dangerous" in source.read_text("utf-8"):
                    found.append(f"{name}: {source.name} says dangerous")
        if name == "pietto-native":
            for source in sorted(crate_dir.rglob("*.rs")):
                if source != crate_dir / "src/fetch.rs" and "pietto_fetch" in (
                    source.read_text("utf-8")
                ):
                    found.append(f"{name}: {source.name} names pietto_fetch")
        for dep in package["dependencies"]:
            if dep["source"] is not None and not EXACT.fullmatch(dep["req"]):
                found.append(
                    f"{name}: requirement {dep['name']} {dep['req']} is not exact"
                )
            if dep["kind"] == "dev":
                continue
            other = ROLES.get(dep["name"])
            if role and other and dep["name"] in members and other not in ALLOWED[role]:
                found.append(
                    f"{name}: {role} crate depends on {other} crate {dep['name']}"
                )
            if dep["name"] == "pietto-fetch" and name != "pietto-native":
                found.append(
                    f"{name}: depends on pietto-fetch (only pietto-native may)"
                )
        if name == "pietto-fetch":
            depends = {
                dep["name"]
                for dep in package["dependencies"]
                if dep["kind"] != "dev" and dep["name"] in members
            }
            if depends != FETCH_DEPENDENCIES:
                found.append(
                    f"{name}: depends on members {sorted(depends)}, "
                    f"not exactly {sorted(FETCH_DEPENDENCIES)}"
                )
    for node in metadata["resolve"]["nodes"]:
        if names[node["id"]] == "rustix" and "net" in node.get("features", ()):
            found.append("rustix: enables its net feature")
    packages = {(p["name"], p["version"]): p for p in metadata["packages"]}
    lock = tomllib.loads((rust / "Cargo.lock").read_text("utf-8"))
    for locked in lock.get("package", []):
        name, version, source = locked["name"], locked["version"], locked.get("source")
        label = f"{name} {version}"
        if source is None and name in members:
            continue
        if source is None:
            where = Path(
                packages.get((name, version), {}).get("manifest_path", "")
            ).parent
            if name not in VENDORED or where != rust / "vendor" / name:
                found.append(
                    f"{label}: a path package that is neither a member nor VENDORED at vendor/{name}"
                )
            elif not sorted(
                (rust / "vendor/patches").glob(f"{name}-{version}-*.patch")
            ):
                found.append(
                    f"{label}: vendored without vendor/patches/{name}-{version}-*.patch"
                )
        elif source != CRATES_IO:
            found.append(f"{label}: comes from {source}, not crates.io")
        elif not locked.get("checksum"):
            found.append(f"{label}: has no checksum in Cargo.lock")
        licence = packages.get((name, version), {}).get("license") or ""
        if not (
            satisfiable(licence, LICENCES)
            or (
                (name, version) not in compiled
                and satisfiable(licence, LICENCES | {"CC0-1.0"})
            )
        ):
            found.append(f"{label}: licence {licence!r} is not allowed")
        when = published(cargo_home, name, version)
        if when is None:
            found.append(f"{label}: no publication time in cargo's index cache")
        elif when + MIN_AGE > now:
            found.append(
                f"{label}: published {when:%Y-%m-%dT%H:%M:%SZ}, under 14 days before now"
            )
    return sorted(set(found))


def release_violations(tree: str) -> list[str]:
    """Rule 9 over `cargo tree --edges normal,build,features --format {p}` lines of the shell."""
    found = []
    for line in tree.splitlines():
        name, _, rest = line.partition(" ")
        if rest.startswith('feature "forge-'):
            found.append(
                f"release graph: {name} enables the test-only {rest.split('"')[1]}"
            )
        elif name in DEV_ONLY:
            found.append(f"release graph: holds the dev-only {name} ({DEV_ONLY[name]})")
    return sorted(set(found))


def cargo(rust: Path, *args: str) -> str:
    return subprocess.run(
        ["cargo", *args, "--locked", "--offline"],
        cwd=rust,
        stdout=subprocess.PIPE,
        text=True,
        check=True,
    ).stdout


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description="Check the crate graph and the crate policy."
    )
    parser.add_argument("rust", type=Path)
    parser.add_argument(
        "--now",
        type=lambda text: datetime.fromisoformat(text).astimezone(timezone.utc),
        default=datetime.now(timezone.utc),
    )
    args = parser.parse_args(argv)
    rust = args.rust.resolve()
    metadata = json.loads(
        cargo(rust, "metadata", "--format-version", "1", "--all-features")
    )
    compiled = set()
    for target in TARGETS:
        tree = cargo(
            rust,
            "tree",
            "--workspace",
            "--all-features",
            "--target",
            target,
            "--edges",
            "normal,build,dev",
            "--prefix",
            "none",
            "--format",
            "{p}",
        )
        # Each line reads "NAME vVERSION", then " (PATH)" or " (*)" for some.
        compiled |= {
            (line.split()[0], line.split()[1].removeprefix("v"))
            for line in tree.splitlines()
            if line
        }
    cargo_home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    release = cargo(
        rust,
        "tree",
        "--package",
        "pietto-native",
        "--all-features",
        "--target",
        "all",
        "--edges",
        "normal,build,features",
        "--prefix",
        "none",
        "--format",
        "{p}",
    )
    found = sorted(
        violations(rust, metadata, compiled, cargo_home, args.now)
        + release_violations(release)
    )
    for line in found:
        print(line)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
