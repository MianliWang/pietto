"""The crate graph tool (G6) reports each broken layering, unsafe or crate-policy law
of a Rust workspace, and nothing for one that keeps them."""

from __future__ import annotations

from datetime import datetime, timezone
import importlib.util
import json
from pathlib import Path
from typing import Any

import pytest

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location(
    "pietto_crate_graph_under_test", ROOT / "scripts/crate_graph.py"
)
assert spec is not None and spec.loader is not None
graph: Any = importlib.util.module_from_spec(spec)
spec.loader.exec_module(graph)

NOW = datetime(2026, 12, 1, tzinfo=timezone.utc)
OLD = "2026-11-01T00:00:00Z"
WORKSPACE = """[workspace]
members = ["crates/*"]

[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
"""
DENIED = """[lints.rust]
unsafe_code = "deny"

[lints.clippy]
all = { level = "deny", priority = -1 }
undocumented_unsafe_blocks = "deny"
"""
# cargo's index cache layout: names of 1-2 letters, of 3, and of 4 or more.
CACHE = {
    "cc": "2/cc",
    "syn": "3/s/syn",
    "pyo3": "py/o3/pyo3",
    "pyo3-ffi": "py/o3/pyo3-ffi",
    "tiny-keccak": "ti/ny/tiny-keccak",
    "duckdb": "du/ck/duckdb",
    "other": "ot/he/other",
}
EXTERNAL = {
    "cc": "MIT OR Apache-2.0",
    "syn": "MIT OR Apache-2.0",
    "pyo3": "MIT OR Apache-2.0",
    "pyo3-ffi": "MIT OR Apache-2.0",
    "tiny-keccak": "CC0-1.0",
}
Tree = dict[str, Any]


def _dep(name: str, kind: str | None = None, req: str = "=1.0.0") -> dict[str, Any]:
    if name.startswith(("pietto-", "pyvalue")):
        return {"name": name, "source": None, "req": "*", "kind": kind, "path": "-"}
    return {"name": name, "source": graph.CRATES_IO, "req": req, "kind": kind}


def _member(
    tree: Tree, name: str, deps: list[str], unsafe: str = "forbid"
) -> dict[str, Any]:
    crate = tree["rust"] / "crates" / name
    (crate / "src").mkdir(parents=True)
    lints = DENIED if unsafe == "deny" else "[lints]\nworkspace = true\n"
    (crate / "Cargo.toml").write_text(f'[package]\nname = "{name}"\n\n{lints}', "utf-8")
    forbid = (
        graph.SOCKET_FORBID + "\n"
        if graph.ROLES.get(name) in ("base", "compile")
        else ""
    )
    (crate / "src/lib.rs").write_text(f"#![{unsafe}(unsafe_code)]\n{forbid}", "utf-8")
    package = {
        "name": name,
        "version": "0.0.0",
        "id": f"path+file://{crate}#0.0.0",
        "manifest_path": str(crate / "Cargo.toml"),
        "license": None,
        "targets": [{"kind": ["lib"], "src_path": str(crate / "src/lib.rs")}],
        "dependencies": [_dep(d) for d in deps],
    }
    tree["metadata"]["packages"].append(package)
    tree["metadata"]["workspace_members"].append(package["id"])
    tree["lock"].append({"name": name, "version": "0.0.0"})
    return package


def _index(tree: Tree, name: str, pubtime: str) -> None:
    path = (
        tree["home"]
        / "registry/index/index.crates.io-1949cf8c6b5b557f/.cache"
        / CACHE[name]
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    entry = json.dumps(
        {"name": name, "vers": "1.0.0", "cksum": "00", "pubtime": pubtime}
    )
    path.write_bytes(
        b"\x03\x02\x00\x00\x00etag\0"
        + b"0.9.0\0{}\0"
        + b"1.0.0\0"
        + entry.encode()
        + b"\0"
    )


@pytest.fixture
def tree(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Tree:
    monkeypatch.setattr(graph, "COMPILE_REACH", {"cc", "syn"})
    tree: Tree = {
        "rust": tmp_path / "rust",
        "home": tmp_path / "cargo",
        "lock": [],
        "metadata": {"workspace_members": [], "packages": []},
    }
    tree["rust"].mkdir()
    (tree["rust"] / "Cargo.toml").write_text(WORKSPACE, "utf-8")
    _member(tree, "pyvalue", ["syn"])
    _member(tree, "pietto-semantic", ["pyvalue", "cc"])
    _member(tree, "pietto-exec", ["pietto-semantic", "tiny-keccak"])
    _member(tree, "pietto-adbc", [], "deny")
    _member(tree, "pietto-native", ["pietto-exec", "pietto-adbc", "pyo3"])
    for name, licence in EXTERNAL.items():
        tree["lock"].append(
            {
                "name": name,
                "version": "1.0.0",
                "source": graph.CRATES_IO,
                "checksum": "00",
            }
        )
        tree["metadata"]["packages"].append(
            {"name": name, "version": "1.0.0", "id": name, "license": licence}
        )
        _index(tree, name, OLD)
    return tree


def _check(tree: Tree, compiled: set[tuple[str, str]] | None = None) -> list[str]:
    lock = ["version = 4"] + [
        "[[package]]\n" + "".join(f'{k} = "{v}"\n' for k, v in p.items())
        for p in tree["lock"]
    ]
    (tree["rust"] / "Cargo.lock").write_text("\n\n".join(lock), "utf-8")
    packages = tree["metadata"]["packages"]
    ids = {p["name"]: p["id"] for p in packages}
    tree["metadata"]["resolve"] = {
        "nodes": [
            {
                "id": p["id"],
                "features": p.get("features", []),
                "deps": [
                    {"pkg": ids[d["name"]], "dep_kinds": [{"kind": d["kind"]}]}
                    for d in p.get("dependencies", ())
                    if d["name"] in ids
                ],
            }
            for p in packages
        ]
    }
    return graph.violations(
        tree["rust"], tree["metadata"], compiled or set(), tree["home"], NOW
    )


def _get(rows: list[dict[str, Any]], name: str) -> dict[str, Any]:
    return next(row for row in rows if row["name"] == name)


def test_a_workspace_within_its_laws_has_no_violation(tree: Tree) -> None:
    assert _check(tree) == []


def test_a_member_depends_on_its_own_role_or_below_and_only_the_shell_on_pyo3(
    tree: Tree,
) -> None:
    packages = tree["metadata"]["packages"]
    _get(packages, "pyvalue")["dependencies"].append(_dep("pietto-semantic"))
    _get(packages, "pietto-semantic")["dependencies"] += [
        _dep("pietto-exec"),
        _dep("pietto-exec", "dev"),
    ]
    _get(packages, "pietto-exec")["dependencies"] += [
        _dep("pietto-native", "build"),
        _dep("pyo3"),
    ]
    _get(packages, "pietto-adbc")["dependencies"].append(_dep("pyo3", "dev"))
    # PyO3's other crates count, and so does a third-party crate that wraps them.
    _get(packages, "pietto-semantic")["dependencies"].append(_dep("pyo3-ffi", "build"))
    _get(packages, "syn")["dependencies"] = [_dep("pyo3")]
    _member(tree, "pietto-stray", ["pyvalue"])
    assert _check(tree) == [
        "pietto-exec: depends on pyo3 (only pietto-native may)",
        "pietto-exec: runtime crate depends on shell crate pietto-native",
        "pietto-semantic: compile crate depends on runtime crate pietto-exec",
        "pietto-semantic: compile crate reaches pyo3-ffi, not in COMPILE_REACH",
        "pietto-semantic: depends on pyo3-ffi (only pietto-native may)",
        "pietto-stray: has no role in ROLES",
        "pyvalue: base crate depends on compile crate pietto-semantic",
        "pyvalue: base crate reaches pyo3, not in COMPILE_REACH",
        "pyvalue: depends on pyo3 (only pietto-native may)",
    ]


def test_only_the_unsafe_crates_deny_unsafe_code_and_none_allows_it_wholesale(
    tree: Tree,
) -> None:
    crates = tree["rust"] / "crates"
    (tree["rust"] / "Cargo.toml").write_text(
        WORKSPACE.replace('"forbid"', '"deny"'), "utf-8"
    )
    (crates / "pyvalue/Cargo.toml").write_text('[package]\nname = "pyvalue"\n', "utf-8")
    (crates / "pietto-semantic/src/lib.rs").write_text(
        "#![deny(unsafe_code)]\n" + graph.SOCKET_FORBID, "utf-8"
    )
    (crates / "pietto-adbc/Cargo.toml").write_text(
        DENIED.replace('undocumented_unsafe_blocks = "deny"\n', ""), "utf-8"
    )
    (crates / "pietto-adbc/src/lib.rs").write_text(
        "//! The manifest alone denies it.\n", "utf-8"
    )
    (crates / "pietto-adbc/src/ffi.rs").write_text(
        "#![cfg_attr(unix, allow(dead_code, unsafe_code))]\n", "utf-8"
    )
    (crates / "pietto-adbc/src/driver.rs").write_text(
        "#[cfg_attr(unix, allow(unsafe_code))]\n"
        "// Keep the exception on the actual FFI site.\n"
        "#[cfg(unix)]\npub(crate) mod unix;\n",
        "utf-8",
    )
    (crates / "pietto-adbc/src/inline.rs").write_text(
        "#[warn(unsafe_code)] mod ffi {}\n", "utf-8"
    )
    (crates / "pietto-adbc/src/site.rs").write_text(
        "#[allow(unsafe_code)]\n/* site */ fn f() {}\n/* other */ mod separate;\n",
        "utf-8",
    )
    assert _check(tree) == [
        "pietto-adbc: [lints] are not the workspace's with unsafe_code and undocumented_unsafe_blocks denied",
        "pietto-adbc: driver.rs allows unsafe_code on a module",
        "pietto-adbc: ffi.rs allows unsafe_code in an inner attribute",
        "pietto-adbc: inline.rs allows unsafe_code on a module",
        "pietto-adbc: root lib.rs lacks #![deny(unsafe_code)]",
        "pietto-semantic: root lib.rs lacks #![forbid(unsafe_code)]",
        "pyvalue: does not inherit the workspace lints",
        'workspace: [workspace.lints.rust] unsafe_code is not "forbid"',
    ]


def test_every_locked_crate_is_exact_checksummed_licensed_and_old_enough(
    tree: Tree,
) -> None:
    _get(tree["metadata"]["packages"], "pietto-exec")["dependencies"] += [
        _dep("indexmap", "dev", "2.0"),
        _dep("cc", "build", "^1.0.0"),
    ]
    _get(tree["lock"], "syn")["source"] = "git+https://example.invalid/syn#0"
    del _get(tree["lock"], "cc")["checksum"]
    _get(tree["metadata"]["packages"], "pyo3")["license"] = "MIT AND LGPL-2.1-only"
    _index(tree, "cc", "2026-11-17T00:00:01Z")
    (
        tree["home"]
        / "registry/index/index.crates.io-1949cf8c6b5b557f/.cache"
        / CACHE["pyo3"]
    ).unlink()
    assert _check(tree, {("tiny-keccak", "1.0.0")}) == [
        "cc 1.0.0: has no checksum in Cargo.lock",
        "cc 1.0.0: published 2026-11-17T00:00:01Z, under 14 days before now",
        "pietto-exec: requirement cc ^1.0.0 is not exact",
        "pietto-exec: requirement indexmap 2.0 is not exact",
        "pyo3 1.0.0: licence 'MIT AND LGPL-2.1-only' is not allowed",
        "pyo3 1.0.0: no publication time in cargo's index cache",
        "syn 1.0.0: comes from git+https://example.invalid/syn#0, not crates.io",
        "tiny-keccak 1.0.0: licence 'CC0-1.0' is not allowed",
    ]
    _index(tree, "cc", "2026-11-17T00:00:00Z")
    assert not [line for line in _check(tree) if line.startswith("cc 1.0.0: published")]


@pytest.mark.parametrize(
    "licence",
    [
        "GPL-3.0-or-later WITH GCC-exception-3.1",
        "Apache-2.0 WITH GCC-exception-3.1",
    ],
)
def test_a_toolchain_runtime_licence_is_refused_for_a_crate(
    tree: Tree, licence: str
) -> None:
    # SW-26 admits GCC-exception-3.1 for the Linux wheels' GCC runtime only.
    _get(tree["metadata"]["packages"], "cc")["license"] = licence
    assert _check(tree) == [f"cc 1.0.0: licence {licence!r} is not allowed"]


def test_a_path_package_outside_the_workspace_is_a_vendored_crate_with_its_patch(
    tree: Tree,
) -> None:
    rust = tree["rust"]
    for name in ("duckdb", "other"):
        tree["lock"].append({"name": name, "version": "1.0.0"})
        tree["metadata"]["packages"].append(
            {
                "name": name,
                "version": "1.0.0",
                "id": name,
                "license": "MIT",
                "manifest_path": str(rust / "vendor" / name / "Cargo.toml"),
            }
        )
        _index(tree, name, OLD)
    assert _check(tree) == [
        "duckdb 1.0.0: vendored without vendor/patches/duckdb-1.0.0-*.patch",
        "other 1.0.0: a path package that is neither a member nor VENDORED at vendor/other",
    ]
    (rust / "vendor/patches").mkdir(parents=True)
    (rust / "vendor/patches/duckdb-1.0.0-pending.patch").write_text("", "utf-8")
    assert _check(tree) == [
        "other 1.0.0: a path package that is neither a member nor VENDORED at vendor/other"
    ]


@pytest.mark.parametrize(
    ("expression", "allowed"),
    [
        ("MIT", True),
        ("MIT/Apache-2.0", True),
        ("(MIT OR Apache-2.0) AND Unicode-3.0", True),
        ("Apache-2.0 AND ISC", True),
        ("Apache-2.0 WITH LLVM-exception", True),
        ("MIT OR Apache-2.0 OR LGPL-2.1-or-later", True),
        ("Zlib OR Apache-2.0 OR MIT", True),
        ("Unlicense", False),
        ("Apache-2.0 WITH Classpath-exception-2.0", False),
        ("CC0-1.0", False),
        ("", False),
        ("(MIT", False),
        ("MIT OR", False),
    ],
)
def test_a_licence_expression_is_allowed_when_one_choice_needs_only_allowed_licences(
    expression: str, allowed: bool
) -> None:
    assert graph.satisfiable(expression, graph.LICENCES) is allowed


def test_the_release_graph_enables_no_forge_feature_and_holds_no_dev_only_crate() -> (
    None
):
    clean = (
        "pietto-native v0.2.3 (/w/rust/crates/pietto-native)\n"
        'pietto-native feature "duckdb"\n'
        'arrow-array feature "ffi"\n'
    )
    assert graph.release_violations(clean) == []
    assert graph.release_violations(
        clean
        + 'pietto-emit feature "forge-hooks"\n'
        + 'pietto-emit feature "forge-hooks" (*)\n'
        + "ruzstd v0.9.1\n"
        + 'ruzstd feature "std"\n'
    ) == [
        "release graph: holds the dev-only ruzstd (l5vecslim)",
        "release graph: pietto-emit enables the test-only forge-hooks",
    ]


def test_compile_crates_reach_only_allowlisted_crates_and_no_socket_feature(
    tree: Tree,
) -> None:
    packages = tree["metadata"]["packages"]
    # Through a third-party crate it counts; a dev-dependency does not.
    _get(packages, "syn")["dependencies"] = [_dep("tiny-keccak")]
    _get(packages, "pietto-semantic")["dependencies"].append(_dep("pyo3", "dev"))
    packages.append(
        {
            "name": "rustix",
            "version": "1.0.0",
            "id": "rustix",
            "features": ["fs", "net"],
        }
    )
    assert _check(tree) == [
        "pyvalue: base crate reaches tiny-keccak, not in COMPILE_REACH",
        "rustix: enables its net feature",
    ]


def test_every_compile_target_root_forbids_allowing_the_socket_bans(tree: Tree) -> None:
    crates = tree["rust"] / "crates"
    (crates / "pyvalue/src/lib.rs").write_text("#![forbid(unsafe_code)]\n", "utf-8")
    semantic = _get(tree["metadata"]["packages"], "pietto-semantic")
    for stem, text in (
        ("main", "#![forbid(unsafe_code)]\n"),
        ("ok", graph.SOCKET_FORBID),
    ):
        (crates / f"pietto-semantic/tests/{stem}.rs").parent.mkdir(exist_ok=True)
        (crates / f"pietto-semantic/tests/{stem}.rs").write_text(text, "utf-8")
        semantic["targets"].append(
            {
                "kind": ["test"],
                "src_path": str(crates / f"pietto-semantic/tests/{stem}.rs"),
            }
        )
    # A runtime crate's root need not say it.
    (crates / "pietto-exec/src/lib.rs").write_text("#![forbid(unsafe_code)]\n", "utf-8")
    assert _check(tree) == [
        f"pietto-semantic: root main.rs lacks {graph.SOCKET_FORBID}",
        f"pyvalue: root lib.rs lacks {graph.SOCKET_FORBID}",
    ]


def test_only_the_shell_reaches_pietto_fetch_whose_edges_are_pinned(
    tree: Tree, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(graph, "FETCH_DEPENDENCIES", {"pyvalue", "pietto-semantic"})
    _member(tree, "pietto-fetch", ["pyvalue", "pietto-semantic", "tiny-keccak"])
    packages = tree["metadata"]["packages"]
    _get(packages, "pietto-native")["dependencies"].append(_dep("pietto-fetch"))
    crates = tree["rust"] / "crates"
    (crates / "pietto-native/src/fetch.rs").write_text(
        "use pietto_fetch::run;\n", "utf-8"
    )
    assert _check(tree) == []
    _member(tree, "pietto-drivers", ["pyvalue"])
    _get(packages, "pietto-fetch")["dependencies"].append(_dep("pietto-drivers"))
    _get(packages, "pietto-exec")["dependencies"] += [
        _dep("pietto-fetch"),
        _dep("pietto-fetch", "dev"),
    ]
    (crates / "pietto-fetch/src/tls.rs").write_text("// dangerous()\n", "utf-8")
    (crates / "pietto-native/src/lib.rs").write_text(
        "#![forbid(unsafe_code)]\nuse pietto_fetch::run;\n", "utf-8"
    )
    assert _check(tree) == [
        "pietto-exec: depends on pietto-fetch (only pietto-native may)",
        "pietto-fetch: depends on members ['pietto-drivers', 'pietto-semantic', 'pyvalue'], "
        "not exactly ['pietto-semantic', 'pyvalue']",
        "pietto-fetch: tls.rs says dangerous",
        "pietto-native: lib.rs names pietto_fetch",
    ]
