"""The crate graph tool (G6) reports each broken layering, unsafe or crate-policy law
of a Rust workspace, and nothing for one that keeps them."""

from __future__ import annotations

import base64
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
from pathlib import Path
import tomllib
from typing import Any
import zipfile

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


@pytest.fixture
def supply() -> Any:
    spec = importlib.util.spec_from_file_location(
        "pietto_inventory", ROOT / "scripts/supply_chain.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_target_inventory_retains_both_parents_and_omits_build_tools(
    supply: Any, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    tree = f"""0|pietto-native v0.0.0 ({tmp_path}/source tree)
1|left v1
2|common v2
1|right v1
2|common v2 (*)
"""

    def cargo(*args: str) -> str:
        assert "normal,no-proc-macro" in args
        return tree

    monkeypatch.setattr(supply.notices, "cargo", cargo)
    target = supply.notices.TARGETS[0]
    edges = supply.notices.linked_graph(target)
    crates = {key: supply.component(*key, "cargo") for key in edges}
    crates["build-tool", "9"] = supply.component("build-tool", "9", "cargo")
    rendered = supply.wheel_inventory(
        "trial.whl", target, crates, edges, None, "0" * 64
    )
    assert str(tmp_path).encode() not in rendered and b"build-tool" not in rendered
    doc = json.loads(rendered)
    assert "hashes" not in doc["metadata"]["component"]
    links = {row["ref"]: row["dependsOn"] for row in doc["dependencies"]}
    assert links["cargo:left@1"] == links["cargo:right@1"] == ["cargo:common@2"]
    tree = tree.replace("1|left", "3|left")
    with pytest.raises(ValueError, match="depth"):
        supply.notices.linked_graph(target)


def test_registry_archive_must_match_its_lock_and_source(
    supply: Any, tmp_path: Path
) -> None:
    registry = tmp_path / "registry"
    archive = registry / "cache/index/sample-1.crate"
    archive.parent.mkdir(parents=True)
    archive.write_bytes(b"crate")
    package = {
        "name": "sample",
        "version": "1",
        "source": graph.CRATES_IO,
        "manifest_path": str(registry / "src/index/sample-1/Cargo.toml"),
    }
    locked = {"source": graph.CRATES_IO, "checksum": supply.sha(b"crate")}
    item = supply.rust_item(package, locked)
    assert item["hashes"] == [{"alg": "SHA-256", "content": locked["checksum"]}]
    with pytest.raises(supply.Refused, match="source"):
        supply.rust_item(package, locked | {"source": None})
    archive.write_bytes(b"other")
    with pytest.raises(supply.Refused, match="checksum"):
        supply.rust_item(package, locked)


def test_uv_inventory_follows_selected_extras_and_checks_its_file_set(
    supply: Any, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(supply, "ROOT", tmp_path)
    lock = tmp_path / "uv.lock"
    (tmp_path / "pyproject.toml").write_text('[project]\nname = "p"\n', "utf-8")
    project = {
        "name": "p",
        "version": "1",
        "dependencies": [],
        "optional-dependencies": {"read": ["a==1"]},
    }
    text = """[[package]]
name = "p"
version = "1"
source = { editable = "." }
[package.optional-dependencies]
read = [{name = "a"}]
[package.dev-dependencies]
dev = [{name = "a", extra = ["binary"]}]
"""
    # A checkout with no source constraint resolves Pillow from PyPI.
    for name in ("a", "pillow"):
        text += f"""
[[package]]
name = "{name}"
version = "1"
source = {{ registry = "https://pypi.org/simple" }}
wheels = [{{ url = "https://files.pythonhosted.org/packages/{name}.whl", hash = "sha256:{"0" * 64}" }}]
"""
        if name == "a":
            text += '[package.optional-dependencies]\nbinary = [{name = "pillow"}]\n'
    lock.write_text(text, "utf-8")
    data = supply.python_inventory(project, lock)
    doc = json.loads(data)
    uses = {
        c["name"]: p["value"]
        for c in doc["components"]
        for p in c["properties"]
        if p["name"] == "pietto:usage"
    }
    assert uses["a"] == "extra:read,tool:dev"
    assert uses["pillow"] == "tool:dev"
    (image,) = (c for c in doc["components"] if c["name"] == "pillow")
    assert image["bom-ref"] == "pypi:pillow@1"
    (ref,) = image["externalReferences"]
    assert ref["url"] == "https://files.pythonhosted.org/packages/pillow.whl"
    assert ref["hashes"] == [{"alg": "SHA-256", "content": "0" * 64}]
    out = tmp_path / "inventory"
    docs = {"python.cdx.json": data}
    supply.write_or_check(out, docs, False)
    supply.write_or_check(out, docs, True)
    with pytest.raises(FileExistsError):
        supply.write_or_check(out, docs, False)
    stray = out / "extra"
    stray.touch()
    with pytest.raises(supply.Refused, match="file set"):
        supply.write_or_check(out, docs, True)
    stray.unlink()
    (out / "python.cdx.json").write_bytes(data + b" ")
    with pytest.raises(supply.Refused, match="differs"):
        supply.write_or_check(out, docs, True)
    (out / "python.cdx.json").unlink()
    with pytest.raises(supply.Refused, match="file set"):
        supply.write_or_check(out, docs, True)
    for change in ("marker = \"sys_platform == 'linux'\"", 'extra = ["binary"]'):
        lock.write_text(
            text.replace('read = [{name = "a"}]', f'read = [{{name = "a", {change}}}]'),
            "utf-8",
        )
        with pytest.raises(supply.Refused, match="optional"):
            supply.python_inventory(project, lock)
    base, header, image_text = text.rpartition("[[package]]")
    for bad, message in (
        (image_text.replace("https://pypi.org/simple", "file:///private"), "registry"),
        (image_text.replace("files.pythonhosted.org", "example.org"), "artifact"),
        (image_text.replace("0" * 64, "bad"), "SHA-256"),
        (image_text.replace('"sha256:' + "0" * 64 + '"', "42"), "artifact"),
    ):
        lock.write_text(base + header + bad, "utf-8")
        with pytest.raises(supply.Refused, match=message):
            supply.python_inventory(project, lock)
    lock.write_text(text, "utf-8")
    (tmp_path / "pyproject.toml").write_bytes((ROOT / "pyproject.toml").read_bytes())
    with pytest.raises(supply.Refused, match="Pillow"):
        supply.python_inventory(project, lock)


def test_plot_dependency_inventory_checks_the_source_and_hash(
    supply: Any, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(supply, "ROOT", tmp_path)
    manifest = (ROOT / "pyproject.toml").read_text("utf-8")
    (tmp_path / "pyproject.toml").write_text(manifest, "utf-8")
    project = tomllib.loads(manifest)["project"]
    text = (ROOT / "uv.lock").read_text("utf-8")
    lock = tmp_path / "uv.lock"
    lock.write_text(text, "utf-8")
    doc = json.loads(supply.python_inventory(project, lock))
    (image,) = (c for c in doc["components"] if c["name"] == "pillow")
    (ref,) = image["externalReferences"]
    assert ref["url"].startswith("https://github.com/python-pillow/Pillow/archive/")
    digest = ref["hashes"][0]["content"]
    assert f"{ref['url']}#sha256={digest}" in manifest
    source = 'source = { url = "' + ref["url"] + '" }'
    archive_hash = f'"sha256:{digest}"'
    for wrong in (
        text.replace(ref["url"], "https://example.org/unapproved.tar.gz", 1),
        text.replace(ref["url"], "https://example.org/unapproved.tar.gz"),
        text.replace(digest, "0" * 64),
        text.replace(source, 'source = { registry = "https://pypi.org/simple" }'),
        text.replace(source, "source = []"),
        text.replace(f"sdist = {{ hash = {archive_hash} }}", "sdist = []"),
        text.replace(archive_hash, "42"),
    ):
        lock.write_text(wrong, "utf-8")
        with pytest.raises(supply.Refused, match="Pillow"):
            supply.python_inventory(project, lock)


def test_inventory_binds_the_wheels_even_if_the_sums_are_recomputed(
    supply: Any, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(supply, "ROOT", tmp_path)
    project = {"version": "1", "license-files": [], "requires-python": ">=3.13"}
    (tmp_path / "pyproject.toml").write_text(
        '[project]\nversion="1"\nlicense-files=[]\nrequires-python=">=3.13"\n', "utf-8"
    )
    (tmp_path / "README.md").write_bytes(b"about")
    dist = tmp_path / "dist"
    dist.mkdir()
    info = "pietto-1.dist-info/"
    for platform in supply.publisher.PLATFORMS:
        suffix = "pyd" if platform == "win_amd64" else "abi3.so"
        tag = f"cp313-abi3-{platform}"
        files = {
            f"pietto/_native.{suffix}": platform.encode(),
            "pietto/_native.marker": b"0" * 64,
            info
            + "METADATA": b"Metadata-Version: 2.4\nName: pietto\nVersion: 1\nRequires-Python: >=3.13\n\nabout\n",
            info + "entry_points.txt": b"",
            info + "WHEEL": f"Root-Is-Purelib: false\nTag: {tag}\n".encode(),
        }
        rows = []
        for name, data in files.items():
            digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest())
            rows.append(f"{name},sha256={digest.decode().rstrip('=')},{len(data)}")
        files[info + "RECORD"] = ("\n".join([*rows, info + "RECORD,,"]) + "\n").encode()
        with zipfile.ZipFile(dist / f"pietto-1-{tag}.whl", "w") as archive:
            for name, data in files.items():
                archive.writestr(name, data)

    def update_sums() -> None:
        data = {p.name: p.read_bytes() for p in dist.glob("*.whl")}
        (dist / "SHA256SUMS").write_bytes(supply.publisher.sums_of(data))

    update_sums()
    wheels = supply.wheel_inputs(dist, project, "cp313-abi3")
    # Signed candidates must use the approved commit even from an edited worktree.
    commit = "a" * 40

    def read_commit(root, flag, command, *args, binary=False):
        assert root == tmp_path and flag == "--no-replace-objects"
        if command == "ls-tree":
            assert args[-2:] == (commit, "src/pietto")
            return ""
        assert command == "show" and binary and args[0].startswith(commit + ":")
        path = args[0].split(":", 1)[1]
        return b"committed" if path == "README.md" else (root / path).read_bytes()

    with monkeypatch.context() as patch:
        patch.setattr(supply.publisher, "git", read_commit)
        with pytest.raises(supply.Refused, match="contents"):
            supply.wheel_inputs(dist, project, "cp313-abi3", commit=commit)
    # These deliberately tiny binary stand-ins satisfy the packaging checks.
    # Their bytes cannot prove the extension includes the release feature.
    target, platform = next(iter(supply.PLATFORMS.items()))
    wheel_name = f"pietto-1-cp313-abi3-{platform}.whl"
    native = ("pietto-native", "1")
    duck = ("duckdb", "2")
    crates = {k: supply.component(*k, "workspace") for k in [native, duck]}
    edges = {native: {duck}, duck: set()}

    def inventory(wheel: bytes | None) -> dict[str, Any]:
        return json.loads(
            supply.wheel_inventory(wheel_name, target, crates, edges, wheel, "0" * 64)
        )

    projected, observed = inventory(None), inventory(wheels[wheel_name])
    assert projected["dependencies"] == observed["dependencies"]
    root = observed["metadata"]["component"]
    assert root["bom-ref"] == f"projection:{target}" and "hashes" not in root
    props = {p["name"]: p["value"] for p in root["properties"]}
    assert props["pietto:expected_feature"] == supply.notices.FEATURES
    assert props["pietto:observed_marker"] == "0" * 64
    assert props["pietto:observed_wheel_sha256"] == supply.sha(wheels[wheel_name])
    assert props["pietto:observed_extension_sha256"] == supply.sha(platform.encode())

    one, two, *_ = sorted(wheels)
    (dist / one).write_bytes(wheels[two])
    with pytest.raises(supply.Refused, match="SHA256SUMS"):
        supply.wheel_inputs(dist, project, "cp313-abi3")
    update_sums()
    with pytest.raises(supply.Refused, match="contents"):
        supply.wheel_inputs(dist, project, "cp313-abi3")
    (dist / one).unlink()
    with pytest.raises(supply.Refused, match="directory"):
        supply.wheel_inputs(dist, project, "cp313-abi3")


def test_inventory_diff_keeps_versions_and_same_release_digests_separate(
    supply: Any,
) -> None:
    def state(version: str, digest: str) -> Any:
        crates = [
            supply.component("a", v, "cargo") for v in ("1", version, version + ".1")
        ]
        crates[0]["hashes"] = supply.hashes(digest)
        package = supply.component("lib", "4", "pypi", usage="tool:dev")
        package["externalReferences"] = [
            {
                "url": "https://files.pythonhosted.org/packages/lib.whl",
                "hashes": supply.hashes(digest),
            }
        ]
        items = {item["bom-ref"]: item for item in [*crates, package]}
        return items, {ref: set() for ref in items}

    old, new = "0" * 64, "1" * 64
    diff = supply.changes(state("2", old), state("3", new))
    assert diff["versions"] == {
        "cargo:a": {
            "removed": ["cargo:a@2", "cargo:a@2.1"],
            "added": ["cargo:a@3", "cargo:a@3.1"],
        }
    }
    assert diff["digests"] == {
        "cargo:a@1": {"sha256": [old, new]},
        "pypi:lib@4": {"https://files.pythonhosted.org/packages/lib.whl": [old, new]},
    }
    assert diff["usage"] == {"pypi:lib@4": ["tool:dev", "tool:dev"]}


def test_inventory_compare_separates_tools_from_target_projections(
    supply: Any,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    def lock(name: str, digest: bytes, nodes: list[Tree]) -> bytes:
        root = supply.lock_root(ROOT / name, digest)
        items = {item["bom-ref"]: item for item in nodes}
        return supply.document(root, items, {key: set() for key in items}, set(items))

    before, after = tmp_path / "before", tmp_path / "after"
    native = supply.component("pietto-native", "1", "workspace")
    linked = supply.component("linked", "1", "cargo")
    python = supply.component("pietto", "1", "workspace", usage="project")
    first = next(iter(supply.PLATFORMS))
    for directory, version in ((before, "1"), (after, "2")):
        digest = version.encode()
        build = supply.component("build", version, "cargo")
        tool = supply.component("tool", version, "cargo")
        docs = {
            "rust.cdx.json": lock("rust/Cargo.lock", digest, [native, linked, build]),
            "review.cdx.json": lock("tools/pietto-review/Cargo.lock", digest, [tool]),
            "python.cdx.json": lock("uv.lock", b"uv", [python]),
        }
        packages = {("pietto-native", "1"): native, ("linked", "1"): linked}
        for target, platform in supply.PLATFORMS.items():
            wheel = f"pietto-1-cp313-abi3-{platform}.whl"
            edges: dict[tuple[str, str], set[tuple[str, str]]] = {
                ("pietto-native", "1"): set()
            }
            if target == first and directory == after:
                edges["pietto-native", "1"].add(("linked", "1"))
                edges["linked", "1"] = set()
            docs[wheel + ".cdx.json"] = supply.wheel_inventory(
                wheel, target, packages, edges, None, supply.sha(digest)
            )
        supply.write_or_check(directory, docs, False)

    monkeypatch.setattr(
        supply.sys, "argv", ["supply_chain.py", "--compare", str(before), str(after)]
    )
    assert supply.main() == 0
    report = json.loads(capsys.readouterr().out)
    assert set(report["lock:tools/pietto-review/Cargo.lock"]["versions"]) == {
        "cargo:tool"
    }
    assert set(report["lock:rust/Cargo.lock"]["versions"]) == {"cargo:build"}
    assert report["lock:uv.lock"] == {}
    for target in supply.PLATFORMS:
        actual = report[f"projection:{target}"]
        if target == first:
            assert actual == {
                "added": ["cargo:linked@1"],
                "edges": {
                    "workspace:pietto-native@1": {
                        "added": ["cargo:linked@1"],
                        "removed": [],
                    }
                },
            }
        else:
            assert actual == {}
    reverse = supply.changes(
        supply.read_inventories(after)[f"projection:{first}"],
        supply.read_inventories(before)[f"projection:{first}"],
    )
    assert reverse["removed"] == ["cargo:linked@1"]
    supply.write_or_check(after, docs, True)
    (after / "rust.cdx.json").write_bytes((before / "rust.cdx.json").read_bytes())
    assert supply.main() == 1
    assert "differs" in capsys.readouterr().err
    (after / "review.cdx.json").unlink()
    assert supply.main() == 1
    assert "incomplete" in capsys.readouterr().err
