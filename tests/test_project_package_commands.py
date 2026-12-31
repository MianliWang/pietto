"""`pietto package pack`, `repin` and `update` through the CLI (T11 to T13): the stream and
pin of a package directory equal those of the page's framing; repin writes the new pins of
the named packages into every declarer up to the root's own pin and nothing else; update
leaves the tree that the new version vendored by hand makes and reports what the version
changes; and each refusal prints its text, exits 2 and leaves the tree as it was."""

from __future__ import annotations

import _thread
from collections.abc import Callable
import contextlib
import hashlib
import io
import itertools
import json
import os
from pathlib import Path
import random
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
import tomllib
from typing import Any

import pytest

import _pietto_project_contract as catalog_inputs
import _pietto_project_package_compilation as packages
from _pietto_project_package import _stream, _TreePackage, _write_package_tree

GEO = "deps/model/deps/geo"
MODEL = "deps/model"
MANIFEST = "pietto-package.toml"
POINT = b"shape Point:\n    x: Int\n"


def _tree(root: Path) -> dict[str, str]:
    """root -> model -> geo, each with one shape; every package's pin."""
    return _write_package_tree(
        root,
        _TreePackage(GEO, "geo", (("geo.pietto", POINT),)),
        _TreePackage(MODEL, "model", (("model.pietto", POINT),), (GEO,)),
        _TreePackage(".", "shop", (("shop.pietto", POINT),), (MODEL,)),
    )


def _pack(directory: Path) -> bytes:
    """The stream, framed as the page describes, without the command."""
    manifest = (directory / MANIFEST).read_bytes()
    assets = tomllib.loads(manifest.decode("utf-8"))["assets"]
    return _stream(
        manifest,
        tuple(
            (asset["path"], (directory / asset["path"]).read_bytes())
            for asset in assets
        ),
    )


def _pin(directory: Path) -> str:
    return hashlib.sha256(_pack(directory)).hexdigest()


def _files(root: Path) -> dict[str, bytes]:
    return {
        path.relative_to(root).as_posix(): path.read_bytes()
        for path in root.rglob("*")
        if path.is_file()
    }


def _repin(root: Path, *arguments: str) -> tuple[int, str, str]:
    return packages.run(["package", "repin", "--project", str(root), *arguments])


def _refused(kind: str, text: str, command: str = "repin") -> str:
    return f"pietto package {command}: error: {kind}: {text}\n"


def _unpinned(files: dict[str, bytes]) -> dict[str, bytes]:
    """``files`` with every 64-digit hex value blanked."""
    return {
        name: re.sub(rb"[0-9a-f]{64}", b"PIN", data) for name, data in files.items()
    }


def test_pack_writes_the_stream_and_prints_the_pin(tmp_path: Path) -> None:
    pins = _tree(tmp_path / "shop")
    for number, (path, pin) in enumerate(pins.items()):
        output = tmp_path / f"{number}.stream"
        directory = tmp_path / "shop" / path
        code, out, err = packages.run(
            ["package", "pack", str(directory), "--output", str(output)]
        )
        assert (code, out, err) == (0, f"{pin}\n", "")
        assert output.read_bytes() == _pack(directory)


def test_pack_of_random_packages_equals_the_framing_of_the_page(tmp_path: Path) -> None:
    draw = random.Random(11)
    for number in range(40):
        directory = tmp_path / f"p{number}"
        newline = draw.choice(["\n", "\r\n"])
        names = [
            f"{draw.choice(['', 'sub/', 'ünï/'])}m{index}.pietto"
            for index in range(draw.randint(1, 5))
        ]
        lines = [
            "schema_version = 1 # é",
            'namespace = "ns"',
            "name = 'n'",
            'version = "1.0.0"',
        ]
        for name in names:
            lines += ["[[assets]]", 'kind = "module_source"', f'path = "{name}"', ""]
            target = directory / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(
                "# ü\n" * draw.randint(0, 9), encoding="utf-8", newline=""
            )
        (directory / MANIFEST).write_bytes(newline.join(lines).encode())
        output = tmp_path / f"{number}.stream"
        code, out, err = packages.run(
            ["package", "pack", str(directory), "--output", str(output)]
        )
        assert (code, err) == (0, ""), number
        assert output.read_bytes() == _pack(directory)
        assert out == f"{_pin(directory)}\n"


def test_a_refused_pack_writes_nothing(tmp_path: Path) -> None:
    _tree(tmp_path / "shop")
    geo = tmp_path / "shop" / GEO
    taken = tmp_path / "taken"
    taken.write_bytes(b"mine")
    before = _files(tmp_path)

    def pack(directory: Path, output: Path) -> tuple[int, str, str]:
        return packages.run(
            ["package", "pack", str(directory), "--output", str(output)]
        )

    def text(words: str) -> tuple[int, str, str]:
        return (2, "", _refused("package_input", words, "pack"))

    new = tmp_path / "new.stream"
    assert pack(geo, taken) == text(f"{taken} exists; name a new file.")
    inside = geo / "geo.stream"
    assert pack(geo, inside) == text(
        f"{inside} is inside the package directory; name a file outside it."
    )
    nowhere = tmp_path / "none" / "geo.stream"
    assert pack(geo, nowhere) == text(f"{nowhere} is in no existing directory.")
    missing = tmp_path / "missing"
    assert pack(missing, new) == text(f"{missing} is not a readable directory.")
    assert pack(tmp_path, new) == (
        2,
        "",
        "project error: config_read: Package manifest file does not exist or is not"
        " accessible. (path: pietto-package.toml)\n",
    )
    (geo / "geo.pietto").write_bytes(b"\xff")
    assert pack(geo, new) == (
        2,
        "",
        "project error: source_read: Package module source must be valid UTF-8."
        " (path: geo.pietto)\n",
    )
    (geo / "geo.pietto").write_bytes(POINT)
    manifests = [
        (geo, 'version = "1.0.0"', 'version = "1.0"'),
        (tmp_path / "shop" / MODEL, 'sha256 = "', 'sha256 = "z'),
    ]
    for directory, old, new_text in manifests:
        kept = (directory / MANIFEST).read_bytes()
        _replace(directory / MANIFEST, old, new_text)
        code, out, err = pack(directory, new)
        assert (code, out) == (2, "") and err.startswith("project error: config_schema")
        (directory / MANIFEST).write_bytes(kept)
    assert _files(tmp_path) == before


def _wide(directory: Path, modules: int, module: bytes) -> None:
    assets = tuple((f"m{number}.pietto", module) for number in range(modules))
    _write_package_tree(directory, _TreePackage(".", "wide", assets))


def test_pack_refuses_a_stream_that_fetch_would_refuse(tmp_path: Path) -> None:
    wide, output = tmp_path / "wide", tmp_path / "new"
    _wide(wide, 68, b"# " + b"x" * 1_000_000 + b"\n")
    assert packages.run(["package", "pack", str(wide), "--output", str(output)]) == (
        2,
        "",
        _refused(
            "package_input",
            f"The stream of {wide} exceeds the stream size limit.",
            "pack",
        ),
    )
    assert not output.exists()


@pytest.mark.skipif(sys.platform == "win32", reason="resource limits")
def test_a_pack_that_cannot_write_the_whole_stream_leaves_no_file(
    tmp_path: Path,
) -> None:
    import resource

    wide, output = tmp_path / "wide", tmp_path / "new"
    _wide(wide, 1, b"# " + b"x" * 200_000 + b"\n")
    soft, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
    resource.setrlimit(resource.RLIMIT_FSIZE, (100_000, hard))
    try:
        ended = packages.run(["package", "pack", str(wide), "--output", str(output)])
    finally:
        resource.setrlimit(resource.RLIMIT_FSIZE, (soft, hard))
    text = f"{output} could not be written."
    assert ended == (2, "", _refused("package_input", text, "pack"))
    assert not output.exists()


@pytest.mark.skipif(sys.platform == "win32", reason="symbolic links")
def test_pack_follows_no_link(tmp_path: Path) -> None:
    _tree(tmp_path / "shop")
    geo = tmp_path / "shop" / GEO
    dangling = tmp_path / "dangling"
    dangling.symlink_to(tmp_path / "elsewhere")
    code, out, err = packages.run(
        ["package", "pack", str(geo), "--output", str(dangling)]
    )
    assert (code, out) == (2, "")
    assert err == _refused(
        "package_input", f"{dangling} exists; name a new file.", "pack"
    )
    assert not (tmp_path / "elsewhere").exists()
    (geo / "geo.pietto").unlink()
    (geo / "geo.pietto").symlink_to(tmp_path / "shop" / "shop.pietto")
    code, out, err = packages.run(
        ["package", "pack", str(geo), "--output", str(tmp_path / "new")]
    )
    assert (code, out) == (2, "")
    assert err == (
        "project error: source_read: Package asset path must not be a symbolic link."
        " (path: geo.pietto)\n"
    )
    assert not (tmp_path / "new").exists()


def test_a_packed_stream_is_one_that_fetch_places(tmp_path: Path) -> None:
    if sys.platform == "win32":
        pytest.skip("fetch is refused on Windows")
    root = tmp_path / "shop"
    _tree(root)
    before = _files(root)
    streams = tmp_path / "streams"
    streams.mkdir()
    for path in (GEO, MODEL):
        output = tmp_path / "one.stream"
        _, pin, _ = packages.run(
            ["package", "pack", str(root / path), "--output", str(output)]
        )
        output.rename(streams / pin.strip())
    for name in sorted(before, reverse=True):
        if name.startswith("deps/"):
            (root / name).unlink()
    for path in (GEO, "deps/model/deps", MODEL, "deps"):
        (root / path).rmdir()
    code, _, err = packages.run(
        ["fetch", "--project", str(root), "--from", str(streams)]
    )
    assert (code, err) == (0, "")
    assert _files(root) == before


@pytest.mark.parametrize("root_pin", [True, False], ids=["root-pin", "no-root-pin"])
def test_repin_after_a_leaf_edit_rewrites_pins_only(
    tmp_path: Path, root_pin: bool
) -> None:
    old = _tree(tmp_path)
    if not root_pin:
        config = tmp_path / "pietto.toml"
        config.write_text(re.sub(r"sha256 = .*\n", "", config.read_text()))
    (tmp_path / GEO / "geo.pietto").write_bytes(POINT + b"    y: Int\n")
    before = _files(tmp_path)
    assert packages.check(tmp_path)[0] == 2

    code, out, err = _repin(tmp_path, "example/geo")

    assert (code, err) == (0, "")
    new = {path: _pin(tmp_path / path) for path in old}
    lines = [
        f"repinned example/geo@1.0.0 at {GEO} {old[GEO]} -> {new[GEO]}\n",
        f"repinned example/model@1.0.0 at {MODEL} {old[MODEL]} -> {new[MODEL]}\n",
        f"repinned example/shop@1.0.0 at . {old['.']} -> {new['.']}\n",
    ]
    assert out == "".join(lines if root_pin else lines[:2])
    after = _files(tmp_path)
    assert _unpinned(after) == _unpinned(before)
    changed = {name for name in before if before[name] != after[name]}
    assert changed == {f"{MODEL}/{MANIFEST}", MANIFEST} | (
        {"pietto.toml"} if root_pin else set()
    )
    assert packages.check(tmp_path)[0] == 0
    # A second run has nothing to write.
    assert _repin(tmp_path, "example/geo") == (
        0,
        f"unchanged example/geo@1.0.0 at {GEO} {new[GEO]}\n",
        "",
    )
    assert _files(tmp_path) == after


def test_repin_reports_as_json(tmp_path: Path) -> None:
    old = _tree(tmp_path)
    (tmp_path / "shop.pietto").write_bytes(POINT + b"    y: Int\n")
    code, out, err = _repin(tmp_path, "--format", "json", "example/geo", "example/shop")
    assert (code, err) == (0, "")

    def package(name: str, path: str) -> dict[str, object]:
        return {
            "namespace": "example",
            "name": name,
            "version": "1.0.0",
            "path": path,
            "old_pins": [old[path]],
            "new_pin": _pin(tmp_path / path),
        }

    assert json.loads(out) == {
        "format": "pietto.package-update.v1",
        "command": "repin",
        "packages": [package("geo", GEO), package("shop", ".")],
    }


def test_repin_pins_no_change_that_the_command_line_does_not_name(
    tmp_path: Path,
) -> None:
    _tree(tmp_path)
    (tmp_path / GEO / "geo.pietto").write_bytes(POINT + b"    y: Int\n")
    (tmp_path / MODEL / "model.pietto").write_bytes(POINT + b"    z: Int\n")
    before = _files(tmp_path)
    for named, unseen in [("geo", "model"), ("model", "geo"), ("shop", "geo")]:
        assert _repin(tmp_path, f"example/{named}") == (
            2,
            "",
            _refused(
                "package_manifest",
                f"example/{unseen}@1.0.0 has changes that its pin does not cover;"
                " name it to re-pin it.",
            ),
        )
        assert _files(tmp_path) == before
    code, _, err = _repin(tmp_path, "example/model", "example/geo")
    assert (code, err) == (0, "")
    assert packages.check(tmp_path)[0] == 0


def test_repin_joins_the_pins_that_the_declarers_of_a_shared_package_hold(
    tmp_path: Path,
) -> None:
    pins = _write_package_tree(
        tmp_path,
        _TreePackage("deps/geo", "geo", (("geo.pietto", POINT),)),
        _TreePackage("deps/a", "a", (("a.pietto", POINT),), ("deps/geo",)),
        _TreePackage("deps/b", "b", (("b.pietto", POINT),), ("deps/geo",)),
        _TreePackage(
            ".", "shop", (("shop.pietto", POINT),), ("deps/a", "deps/b", "deps/geo")
        ),
        stale=(".", "deps/geo"),
    )
    code, out, err = _repin(tmp_path, "example/geo")
    assert (code, err) == (0, "")
    old = f"{pins['deps/geo']}, {'0' * 64}"
    assert out.splitlines()[0] == (
        f"repinned example/geo@1.0.0 at deps/geo {old} -> {pins['deps/geo']}"
    )
    assert len(out.splitlines()) == 2  # the root's own pin, whose manifest changed
    assert packages.check(tmp_path)[0] == 0


def test_a_new_entry_starts_with_any_pin(tmp_path: Path) -> None:
    """Zeros in one declarer beside the right pin of another, and beside it in the same
    manifest: what is named gets the pin, and who has it already has no changes."""
    pins = _write_package_tree(
        tmp_path,
        _TreePackage("deps/geo", "geo", (("geo.pietto", POINT),)),
        _TreePackage(MODEL, "model", (("model.pietto", POINT),), ("deps/geo",)),
        _TreePackage(".", "shop", (("shop.pietto", POINT),), (MODEL,)),
    )
    manifest = tmp_path / MODEL / MANIFEST
    entry = manifest.read_text()
    entry = entry[entry.index("[[dependencies]]") :]
    with manifest.open("a") as declarer:
        declarer.write("\n" + entry.replace(pins["deps/geo"], "0" * 64))
    before = _files(tmp_path)
    assert packages.check(tmp_path)[0] == 2
    assert _repin(tmp_path, "example/model") == (
        2,
        "",
        _refused(
            "package_manifest",
            "example/geo@1.0.0 does not match every pin that the project has for it;"
            " name it to re-pin it.",
        ),
    )
    assert _repin(tmp_path, "example/geo") == (
        2,
        "",
        _refused(
            "package_manifest",
            "example/model@1.0.0 has changes that its pin does not cover;"
            " name it to re-pin it.",
        ),
    )
    assert _files(tmp_path) == before
    code, out, err = _repin(tmp_path, "example/geo", "example/model")
    assert (code, err) == (0, "")
    pin = pins["deps/geo"]
    old = f"{pin}, {'0' * 64}"
    assert out.startswith(f"repinned example/geo@1.0.0 at deps/geo {old} -> {pin}\n")
    assert "0" * 64 not in manifest.read_text()
    assert packages.check(tmp_path)[0] == 0


def test_a_name_that_two_packages_spell_is_named_as_such(tmp_path: Path) -> None:
    _write_package_tree(
        tmp_path,
        _TreePackage("deps/a", "b/c", (("a.pietto", POINT),)),
        _TreePackage("deps/b", "c", (("b.pietto", POINT),), namespace="example/b"),
        _TreePackage(".", "shop", (("shop.pietto", POINT),), ("deps/a", "deps/b")),
    )
    before = _files(tmp_path)
    assert packages.check(tmp_path)[0] == 0
    assert _repin(tmp_path, "example/b/c") == (
        2,
        "",
        _refused(
            "package_selection",
            "example/b/c names 2 packages of this project; write their versions and pins"
            " by hand, as pietto package pack prints them.",
        ),
    )
    assert _files(tmp_path) == before


def _literal_pin(root: Path) -> None:
    manifest = root / MODEL / MANIFEST
    manifest.write_text(
        re.sub(r'sha256 = "(.*)"', r"sha256 = '\1'", manifest.read_text())
    )


@pytest.mark.parametrize(
    ("named", "edit", "kind", "text"),
    [
        ("geo", None, "package_input", "geo is not NS/NAME."),
        ("/geo", None, "package_input", "/geo is not NS/NAME."),
        ("example/", None, "package_input", "example/ is not NS/NAME."),
        (
            "example/none",
            None,
            "package_selection",
            "example/none is no package of this project.",
        ),
        (
            "example/shop",
            lambda root: (root / "pietto.toml").write_text(
                re.sub(r"sha256 = .*\n", "", (root / "pietto.toml").read_text())
            ),
            "package_selection",
            "example/shop is the root package, and pietto.toml holds no sha256 for it.",
        ),
        (
            "example/geo example/model",
            _literal_pin,
            "package_manifest",
            f"dependencies[0] of {MODEL}/{MANIFEST} cannot be rewritten in place;"
            ' write version and sha256 as key = "value" lines.',
        ),
    ],
    ids=[
        "no-slash",
        "no-namespace",
        "no-name",
        "undeclared",
        "unpinned-root",
        "literal-string",
    ],
)
def test_a_refused_repin_prints_its_text_and_writes_nothing(
    tmp_path: Path,
    named: str,
    edit: Callable[[Path], object] | None,
    kind: str,
    text: str,
) -> None:
    _tree(tmp_path)
    if edit is not None:
        edit(tmp_path)
        (tmp_path / GEO / "geo.pietto").write_bytes(b"\n" + POINT)
    before = _files(tmp_path)
    assert _repin(tmp_path, *named.split()) == (2, "", _refused(kind, text))
    assert _files(tmp_path) == before


def test_a_project_without_a_root_package_has_no_pins(tmp_path: Path) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
    )
    assert _repin(tmp_path, "example/geo") == (
        2,
        "",
        _refused(
            "package_selection", "The project names no root package, so it has no pins."
        ),
    )
    _tree(tmp_path / "shop")
    config = tmp_path / "shop/pietto.toml"
    text = config.read_text().replace("schema_version = 4", "schema_version = 3")
    config.write_text(text.removesuffix("\n[capability_environment]\n"))
    assert _repin(tmp_path / "shop", "example/geo") == (
        2,
        "",
        _refused(
            "package_selection",
            "pietto.toml is of schema_version 3; pietto package reads the project once"
            " it is converted to schema_version 4.",
        ),
    )


def test_a_tree_that_does_not_check_keeps_every_byte(tmp_path: Path) -> None:
    _tree(tmp_path)
    (tmp_path / GEO / "geo.pietto").write_bytes(b"shape Point:\n    x: Missing\n")
    before = _files(tmp_path)
    code, out, err = _repin(tmp_path, "example/geo")
    assert (code, out) == (2, "")
    first, *rest = err.splitlines(keepends=True)
    assert first == _refused(
        "package_check",
        "The project does not check with the new pins; the old ones go back.",
    )
    assert rest and all(line.startswith(f"{GEO}/geo.pietto:2:") for line in rest)
    assert _files(tmp_path) == before
    assert not list(tmp_path.rglob("*.tmp"))


@pytest.mark.skipif(
    sys.platform == "win32" or os.geteuid() == 0, reason="permission bits"
)
def test_a_file_that_cannot_be_written_restores_the_others(tmp_path: Path) -> None:
    _tree(tmp_path)
    (tmp_path / GEO / "geo.pietto").write_bytes(b"\n" + POINT)
    (tmp_path / "pietto.toml").chmod(0o444)
    before = _files(tmp_path)
    assert _repin(tmp_path, "example/geo") == (
        2,
        "",
        _refused(
            "package_manifest",
            "pietto.toml: file is read-only; the file was not changed",
        ),
    )
    assert _files(tmp_path) == before


def _shapes() -> list[tuple[tuple[int, ...], ...]]:
    """Every acyclic declaration of packages 0 to 2 under a root 3, in every order of each
    declarer's entries, where the root reaches each package."""
    found = []
    choices = [
        [
            order
            for size in range(declarer + 1)
            for order in itertools.permutations(range(declarer), size)
        ]
        for declarer in range(4)
    ]
    for shape in itertools.product(*choices):
        reached = set(shape[3])
        for package in (2, 1):
            if package in reached:
                reached |= set(shape[package])
        if reached == {0, 1, 2}:
            found.append(shape)
    return found


def test_repin_of_every_small_tree_checks_and_changes_pins_only(tmp_path: Path) -> None:
    shapes = _shapes()
    assert len(shapes) == 93
    for number, shape in enumerate(shapes):
        root = tmp_path / str(number)
        paths = ["deps/p0", "deps/p1", "deps/p2", "."]
        _write_package_tree(
            root,
            *(
                _TreePackage(
                    path,
                    f"p{index}",
                    ((f"m{index}.pietto", POINT),),
                    tuple(paths[target] for target in shape[index]),
                )
                for index, path in enumerate(paths)
            ),
        )
        (root / "deps/p0/m0.pietto").write_bytes(POINT + b"    y: Int\n")
        before = _files(root)
        code, _, err = _repin(root, "example/p0")
        assert (code, err) == (0, ""), shape
        assert packages.check(root)[0] == 0, shape
        assert _unpinned(_files(root)) == _unpinned(before), shape


PAIR = POINT + b"    y: Int\n"
UNIX = pytest.mark.skipif(sys.platform == "win32", reason="update writes on POSIX only")


def _versions(
    root: Path, geo: str, module: bytes = POINT, *, model: str = "1.0.0"
) -> dict[str, str]:
    """`_tree` with geo at version ``geo``, holding ``module``; every package's pin."""
    return _write_package_tree(
        root,
        _TreePackage(GEO, "geo", (("geo.pietto", module),), version=geo),
        _TreePackage(MODEL, "model", (("model.pietto", POINT),), (GEO,), version=model),
        _TreePackage(".", "shop", (("shop.pietto", POINT),), (MODEL,)),
    )


def _publish(directory: Path, streams: Path) -> str:
    """Put the stream of ``directory`` into ``streams``, named by its pin."""
    streams.mkdir(exist_ok=True)
    data = _pack(directory)
    pin = hashlib.sha256(data).hexdigest()
    (streams / pin).write_bytes(data)
    return pin


def _update(root: Path, streams: Path, *arguments: str) -> tuple[int, str, str]:
    return packages.run(
        ["package", "update", "--project", str(root), "--from", str(streams)]
        + list(arguments)
    )


def _paths(root: Path) -> set[str]:
    return {path.relative_to(root).as_posix() for path in root.rglob("*")}


def _replace(path: Path, old: str, new: str) -> None:
    text = path.read_text()
    assert text.count(old) == 1
    path.write_text(text.replace(old, new))


@UNIX
def test_update_leaves_the_tree_that_the_new_version_vendored_by_hand_makes(
    tmp_path: Path,
) -> None:
    root, expected, streams = (tmp_path / name for name in ("shop", "by-hand", "s"))
    old = _versions(root, "1.0.0")
    new = _versions(expected, "1.1.0", PAIR)
    _publish(root / GEO, streams)
    _publish(expected / GEO, streams)
    # A location named twice, or a stream in two locations, is one stream.
    twice = ["--from", str(streams), "example/geo", "--version", "1.1.0"]
    assert _update(root, streams, *twice) == (
        0,
        f"updated example/geo@1.0.0 -> 1.1.0 at {GEO} {old[GEO]} -> {new[GEO]}\n"
        f"repinned example/model@1.0.0 at {MODEL} {old[MODEL]} -> {new[MODEL]}\n"
        f"repinned example/shop@1.0.0 at . {old['.']} -> {new['.']}\n",
        "",
    )
    assert _files(root) == _files(expected) and _paths(root) == _paths(expected)
    assert packages.check(root)[0] == 0
    # Back again: the version is the user's choice.
    back = _update(root, streams, "example/geo", "--version", "1.0.0")
    assert (back[0], back[2]) == (0, "")
    _versions(expected, "1.0.0")
    assert _files(root) == _files(expected)


@UNIX
def test_update_reports_as_json(tmp_path: Path) -> None:
    root, expected, streams = (tmp_path / name for name in ("shop", "by-hand", "s"))
    old = _versions(root, "1.0.0")
    new = _versions(expected, "1.1.0", PAIR)
    pin = _publish(expected / GEO, streams)
    arguments = ["example/geo", "--version", "1.1.0", "--pin", pin, "--format", "json"]
    code, out, err = _update(root, streams, *arguments)
    assert (code, err) == (0, "")
    assert json.loads(out) == {
        "format": "pietto.package-update.v1",
        "command": "update",
        "updated": {
            "namespace": "example",
            "name": "geo",
            "path": GEO,
            "old_version": "1.0.0",
            "new_version": "1.1.0",
            "old_pin": old[GEO],
            "new_pin": new[GEO],
        },
        "placed": [],
        "packages": [
            {
                "namespace": "example",
                "name": name,
                "version": "1.0.0",
                "path": path,
                "old_pins": [old[path]],
                "new_pin": new[path],
            }
            for name, path in (("model", MODEL), ("shop", "."))
        ],
        "undeclared": [],
        # `Point` is not exported, and no source has it.
        "compared": "project",
        "exports": [],
        "contracts": [],
        "readers": [],
    }


GEO_OLD = b"""type Money = Decimal(12, 2)

shape Country:
    id: Int
    name: Text
    area: Money | None
    code: Text | None

source countries: Country = sqlite.table("country")

table sized:
    from countries
    where area is not None
    select:
        id
        name

query listed:
    from sized
    select:
        id
        name

query codes:
    from countries
    select:
        id
        code

query kept:
    from countries
    select:
        id

export (
    shape Country,
    source countries,
    query listed,
    query codes,
    query kept,
)
"""
GEO_NEW = b"""# A comment, and blank lines, change nothing.
type Money = Decimal(14, 2)

shape Country:
    id: Int
    name: Text

    population: Int | None
    area: Money | None

source countries: Country = sqlite.table("country")

table sized:
    from countries
    where area is not None and population > 0
    select:
        id
        name

query listed:
    from sized
    select:
        id
        name

query small:
    from countries
    select:
        id
        population

query kept:
    from countries

    # Here neither.
    select:
        id

export (
    shape Country,
    source countries,
    query listed,
    query small,
    query kept,
)
"""
READER = b"""from "package:example/geo/geo.pietto" import (
    shape Country,
    source countries,
)

source archive: Country = sqlite.table("archive")

table report:
    from countries
    where area > 2
    select:
        id
        size = area

table old_areas:
    from archive
    select:
        id
        area
"""


def _sqlite_columns(*columns: tuple[str, str, int]) -> list[dict[str, object]]:
    return [
        {
            "ordinal": ordinal,
            "name": name,
            "type": kind,
            "not_null": not_null,
            "primary_key_position": 0,
            "hidden": 0,
        }
        for ordinal, (name, kind, not_null) in enumerate(columns, 1)
    ]


CATALOG: dict[str, object] = {
    "format": "pietto.catalog-snapshot.v1",
    "dialect": "sqlite",
    "server": {"version": "3.53.2", "encoding": "UTF-8"},
    "relations": [
        {
            "namespace": "main",
            "name": "country",
            "kind": "table",
            "strict": 1,
            "without_rowid": 0,
            "columns": _sqlite_columns(
                ("id", "INTEGER", 1),
                ("name", "TEXT", 1),
                ("area", "TEXT", 0),
                ("population", "INTEGER", 0),
            ),
            "indexes": [],
            "foreign_keys": [],
        }
    ],
}


def _geo_tree(root: Path, version: str, geo: bytes, shop: bytes = READER) -> None:
    """The root `shop`, which reads geo; its `pietto.toml` names a snapshot."""
    _write_package_tree(
        root,
        _TreePackage("deps/geo", "geo", (("geo.pietto", geo),), version=version),
        _TreePackage(".", "shop", (("shop.pietto", shop),), ("deps/geo",)),
    )
    with (root / "pietto.toml").open("a") as config:
        config.write(
            '[contract.sqlite]\nemission_contract = "contract.json"\n'
            'snapshot = "catalog.json"\n'
        )
    (root / "catalog.json").write_text(json.dumps(CATALOG))


def _compared(root: Path, streams: Path, version: str) -> tuple[dict[str, Any], str]:
    code, out, err = _update(
        root, streams, "example/geo", "--version", version, "--format", "json"
    )
    assert (code, err) == (0, ""), err
    return json.loads(out), out


def _type(text: str, nullability: str) -> dict[str, str]:
    return {"type": text, "nullability": nullability}


GEO_FIELDS = [
    {
        "change": "added",
        "name": "population",
        "ordinal": 2,
        "old": None,
        "new": _type("Int", "nullable"),
        "through": [],
    },
    {
        "change": "retyped",
        "name": "area",
        "ordinal": 3,
        "old": _type("Decimal(12, 2)", "nullable"),
        "new": _type("Decimal(14, 2)", "nullable"),
        "through": [],
    },
    {
        "change": "removed",
        "name": "code",
        "ordinal": None,
        "old": _type("Text", "nullable"),
        "new": None,
        "through": [],
    },
]


@UNIX
def test_update_reports_what_the_new_version_changes(tmp_path: Path) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    _geo_tree(root, "1.0.0", GEO_OLD)
    _geo_tree(other, "1.1.0", GEO_NEW)
    _publish(root / "deps/geo", streams)
    _publish(other / "deps/geo", streams)
    report, _ = _compared(root, streams, "1.1.0")
    module = "deps/geo/geo.pietto"
    assert report["compared"] == "project"
    assert report["exports"] == [
        {
            "change": change,
            "module": module,
            "kind": kind,
            "name": name,
            "fields": fields,
            "through": through,
        }
        for change, kind, name, fields, through in (
            ("changed", "shape", "Country", GEO_FIELDS, []),
            ("changed", "source", "countries", GEO_FIELDS, []),
            (
                "changed",
                "query",
                "listed",
                [],
                [{"module": module, "kind": "table", "name": "sized"}],
            ),
            ("added", "query", "small", [], []),
            ("removed", "query", "codes", [], []),
        )
    ]
    # Every source of the changed shape, in the root too; each entry is the draft command's.
    contract = {
        "change": "changed",
        "family": "sqlite",
        "fields": GEO_FIELDS,
        "snapshot": "catalog.json",
        "error": None,
    }
    code, out, _ = packages.run(
        ["contract", "draft", "--project", str(root), "--dialect", "sqlite"]
        + ["--from", str(root / "catalog.json"), "--emission-contract", "contract.json"]
    )
    draft = json.loads(out)
    assert code == 0
    entries = {
        entry["selector"]["name"]: entry for entry in draft["contract"]["sources"]
    }
    assert set(entries) == {"countries"}
    assert [field["name"] for field in entries["countries"]["fields"]] == [
        "id",
        "name",
        "population",
        "area",
    ]
    assert sorted(report["contracts"], key=lambda item: item["source"]) == [
        contract
        | {
            "module": path,
            "source": source,
            "old_relation": relation,
            "new_relation": relation,
            "entry": entries.get(source),
            "review": [
                item
                for item in draft["review"]
                if item["source"] == {"module": path, "name": source}
            ],
        }
        for path, source, relation in (
            ("shop.pietto", "archive", "archive"),
            (module, "countries", "country"),
        )
    ]
    missing = [item for item in report["contracts"] if item["source"] == "archive"]
    assert missing[0]["review"][0]["detail"] == "source_relation_missing"
    # What `explain --lineage --uses` lists, of the new tree but for the removed field.
    read = {
        (item["uses"]["source"], item["uses"]["field"]): item
        for item in report["readers"]
    }
    assert {name: item["change"] for name, item in read.items()} == {
        ("countries", "population"): "added",
        ("countries", "area"): "retyped",
        ("countries", "code"): "removed",
        ("archive", "population"): "added",
        ("archive", "area"): "retyped",
        ("archive", "code"): "removed",
    }
    for project, version in ((root, "1.1.0"), (other, "1.0.0")):
        if project is other:
            _geo_tree(other, version, GEO_OLD)
        for (source, field), item in read.items():
            if (item["change"] == "removed") != (project is other):
                continue
            code, out, _ = packages.run(
                ["explain", "--lineage", "--project", str(project)]
                + ["--uses", f"{source}.{field}", "--format", "json"]
            )
            expected = json.loads(out)
            assert code == 0
            assert item["uses"] == expected["uses"]
            assert item["readers"] == expected["readers"]
    names = [
        (reader["name"], reader["output"])
        for reader in read["countries", "area"]["readers"]
    ]
    assert ("report", "size") in names and ("report", None) in names
    assert [r["name"] for r in read["countries", "code"]["readers"]] == ["codes"]

    # The same bytes again change nothing, and neither do other line ends, more comments and a
    # call on several lines.
    respelled = GEO_NEW.replace(b'table("country")', b'table(\n    "country"\n)')
    respelled = respelled.replace(b"\n\n", b"\n\n# More.\n\n").replace(b"\n", b"\r\n")
    _geo_tree(other, "1.2.0", respelled)
    _publish(other / "deps/geo", streams)
    for version in ("1.1.0", "1.2.0"):
        report, _ = _compared(root, streams, version)
        assert (report["compared"], report["exports"]) == ("project", [])
        assert report["contracts"] == report["readers"] == []


@UNIX
@pytest.mark.parametrize(
    ("dialect", "schema", "name"),
    [("postgres", "public", "region"), ("mysql", "tpch", "Region")],
)
def test_an_update_reports_a_conflict_instead_of_drafting_a_namesake(
    tmp_path: Path, dialect: str, schema: str, name: str
) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    module = f"""shape Region:
    r_regionkey: Int

source region: Region = {dialect}.table("{name}")

export source region
""".encode()
    _versions(root, "1.0.0", module)
    _versions(other, "1.1.0", module.replace(b": Int", b": Int | None"))
    _publish(other / GEO, streams)
    with (root / "pietto.toml").open("a") as config:
        config.write(
            f'[contract.{dialect}]\nemission_contract = "contract.json"\n'
            'snapshot = "catalog.json"\n'
        )

    def original(document: dict) -> None:
        if dialect == "mysql":
            document["server"]["lower_case_table_names"] = 1

    snapshot = catalog_inputs.write_snapshot(root, dialect, original)
    run = catalog_inputs.draft(root, dialect, "--from", snapshot, "--write")
    assert run.code == 0, run.text
    path = root / "contract.json"
    before = path.read_bytes()

    def moved(document: dict) -> None:
        table = catalog_inputs.relation(document, schema, "region")
        table.update(namespace="archive", name=name)

    catalog_inputs.write_snapshot(root, dialect, moved)
    report, _ = _compared(root, streams, "1.1.0")
    [change] = report["contracts"]
    assert change["entry"] is None and change["review"] == []
    assert change["error"]["kind"] == "draft_relation_conflict"
    assert path.read_bytes() == before


@UNIX
@pytest.mark.parametrize("key", ["id", "population"])
def test_the_drafted_entry_of_an_update_keeps_the_column_of_each_field(
    tmp_path: Path, key: str
) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    _geo_tree(root, "1.0.0", GEO_OLD)
    _geo_tree(other, "1.1.0", GEO_NEW)
    _publish(root / "deps/geo", streams)
    _publish(other / "deps/geo", streams)
    catalog = json.dumps(CATALOG)
    (root / "catalog.json").write_text(catalog.replace("population", "code"))
    command = ["contract", "draft", "--project", str(root), "--dialect", "sqlite"]
    command += ["--from", str(root / "catalog.json"), "--write"]
    command += ["--emission-contract", "contract.json"]
    assert packages.run(command)[0] == 0
    # The field `name` reads a column that a draft by name does not find, beside another entry.
    contract = json.loads((root / "contract.json").read_text())
    [entry] = contract["sources"]
    entry["fields"][0]["column"] = key
    entry["fields"][1]["column"] = "Country Name"
    kept = json.loads(json.dumps(entry))
    kept["selector"].update(module="shop.pietto", name="archive")
    contract["sources"] = [kept, entry]
    (root / "contract.json").write_text(json.dumps(contract))
    (root / "catalog.json").write_text(
        catalog.replace('"name": "name"', '"name": "Country Name"')
    )
    report, _ = _compared(root, streams, "1.1.0")
    [found] = [item for item in report["contracts"] if item["source"] == "countries"]
    assert found["entry"]["selector"] == entry["selector"]
    # The new field `population` does not take the column that `id` reads.
    new = [] if key == "population" else [("population", "population")]
    assert [(f["name"], f["column"]) for f in found["entry"]["fields"]] == [
        *(("id", key), ("name", "Country Name"), *new, ("area", "area")),
    ]
    missing = [i for i in found["review"] if i["detail"] == "source_column_missing"]
    assert [i["field"] for i in missing] == ([] if new else ["population"])
    # A contract that does not read says nothing of the columns: no draft, as for the command.
    (root / "contract.json").write_text("{")
    report, _ = _compared(root, streams, "1.0.0")
    errors = [item["error"]["kind"] for item in report["contracts"]]
    assert errors == ["emission_contract_schema"] * 2
    assert all(item["entry"] is None for item in report["contracts"])


@UNIX
@pytest.mark.parametrize("column", ["retired_id", "population"])
def test_an_update_respects_the_old_claims_on_a_column(
    tmp_path: Path, column: str
) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    _geo_tree(root, "1.0.0", GEO_OLD)
    _geo_tree(other, "1.1.0", GEO_NEW)
    _publish(other / "deps/geo", streams)
    command = ["contract", "draft", "--project", str(root), "--dialect", "sqlite"]
    command += ["--from", str(root / "catalog.json"), "--write"]
    command += ["--emission-contract", "contract.json"]
    assert packages.run(command)[0] == 0
    path = root / "contract.json"
    document = json.loads(path.read_text())
    [entry] = document["sources"]
    key = entry["fields"][0]
    key["column"] = column
    if column == "population":
        # The upgrade removes code, which shared a column with id.
        entry["fields"].append({**key, "name": "code", "ordinal": 3})
    else:
        del entry["relation"]
    path.write_text(json.dumps(document))
    report, _ = _compared(root, streams, "1.1.0")
    [found] = [item for item in report["contracts"] if item["source"] == "countries"]
    fields = {f["name"]: f["column"] for f in found["entry"]["fields"]}
    assert fields.get("id") == ("id" if column == "population" else None)
    assert fields["population"] == "population"
    missing = [
        i["field"] for i in found["review"] if i["detail"] == "source_column_missing"
    ]
    assert missing == ([] if column == "population" else ["id"])


@UNIX
def test_update_says_in_text_what_the_new_version_changes(tmp_path: Path) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    _geo_tree(root, "1.0.0", GEO_OLD)
    _geo_tree(other, "1.1.0", GEO_NEW)
    _publish(other / "deps/geo", streams)
    # A snapshot is read through no link, as the editor reads it.
    (root / "catalog.json").rename(tmp_path / "catalog.json")
    (root / "catalog.json").symlink_to(tmp_path / "catalog.json")
    code, out, err = _update(root, streams, "example/geo", "--version", "1.1.0")
    fields = (
        "added population Int | None; "
        "retyped area Decimal(12, 2) | None -> Decimal(14, 2) | None; removed code"
    )
    undrafted = (
        "  not drafted from catalog.json: snapshot_format_mismatch: "
        "The file could not be opened."
    )
    assert (code, err) == (0, "")
    lines = out.splitlines()
    assert [line.split()[0] for line in lines[:2]] == ["updated", "repinned"]
    assert lines[2:] == [
        f"changed export shape Country in deps/geo/geo.pietto: {fields}",
        f"changed export source countries in deps/geo/geo.pietto: {fields}",
        "changed export query listed in deps/geo/geo.pietto, through table sized in "
        "deps/geo/geo.pietto",
        "added export query small in deps/geo/geo.pietto",
        "removed export query codes in deps/geo/geo.pietto",
        "sqlite contract entry of source countries in deps/geo/geo.pietto to change: "
        f"{fields}",
        undrafted,
        f"sqlite contract entry of source archive in shop.pietto to change: {fields}",
        undrafted,
        "added field deps/geo/geo.pietto/countries.population",
        "  read by deps/geo/geo.pietto table sized filter 15:32",
        "  read by deps/geo/geo.pietto query listed filter 21:5",
        "  read by deps/geo/geo.pietto query small.population identity 30:9",
        "retyped field deps/geo/geo.pietto/countries.area",
        "  read by deps/geo/geo.pietto table sized filter 15:11",
        "  read by deps/geo/geo.pietto query listed filter 21:5",
        "  read by shop.pietto table report filter 10:11",
        "  read by shop.pietto table report.size rename 13:16",
        "removed field deps/geo/geo.pietto/countries.code",
        "  read by deps/geo/geo.pietto query codes.code identity 28:9",
        "added field shop.pietto/archive.population",
        "retyped field shop.pietto/archive.area",
        "  read by shop.pietto table old_areas.area identity 19:9",
        "removed field shop.pietto/archive.code",
    ]


@UNIX
def test_a_project_written_for_the_new_version_still_gets_a_report(
    tmp_path: Path,
) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    # The reader takes the new field first, so the project does not check before.
    ahead = READER.replace(b"size = area", b"size = population")
    _geo_tree(root, "1.0.0", GEO_OLD, ahead)
    _geo_tree(other, "1.1.0", GEO_NEW, ahead)
    _publish(other / "deps/geo", streams)
    assert packages.check(root)[0] == 1
    report, _ = _compared(root, streams, "1.1.0")
    assert report["compared"] == "package"
    assert [item["name"] for item in report["exports"]] == [
        "Country",
        "countries",
        "listed",
        "small",
        "codes",
    ]
    # The root's source has the package's shape, whose old fields are known.
    assert {item["source"]: item["fields"] for item in report["contracts"]} == {
        "archive": GEO_FIELDS,
        "countries": GEO_FIELDS,
    }
    assert [
        (reader["name"], reader["output"])
        for item in report["readers"]
        if (item["uses"]["source"], item["uses"]["field"])
        == ("countries", "population")
        for reader in item["readers"]
        if reader["module"] == "shop.pietto"
    ] == [("report", "size")]

    # A shape of the root's own takes types of the package: they had their old text.
    old, new = (
        geo
        + b"\ntype Sum = Money ensure self >= 0\nenum Level: low, high\nFLOOR: Int = 1\n"
        b"type Tally = Int ensure self > 1\n"
        b"export type Money, type Sum, enum Level, constant FLOOR, type Tally\n"
        for geo in (GEO_OLD, GEO_NEW)
    )
    new = new.replace(b"low, high", b"low, top").replace(b"self >= 0", b"self > 0")
    new = new.replace(b"FLOOR: Int = 1", b"FLOOR: Int = 2")
    own = b"""
from "package:example/geo/geo.pietto" import (
    type Money,
    type Sum,
    enum Level,
    constant FLOOR,
    type Tally,
)

type Local = Money
type Same = Tally ensure self > 5
type Floored = Int ensure self >= FLOOR

shape Own:
    id: Int
    local: Local | None
    total: Sum
    level: Level
    floored: Floored
    same: Same

source own: Own = sqlite.table("own")
"""
    imports, rest = own.split(b"\n\n", 1)
    for shop, scope in ((ahead, "package"), (READER, "project")):
        shop = imports.lstrip() + b"\n" + shop + b"\n" + rest
        _geo_tree(root, "1.0.0", old, shop)
        _geo_tree(other, "1.1.0", new, shop)
        shutil.rmtree(streams)
        _publish(other / "deps/geo", streams)
        report, _ = _compared(root, streams, "1.1.0")
        assert report["compared"] == scope
        [entry] = [item for item in report["contracts"] if item["source"] == "own"]
        assert [
            (field["name"], field["old"]["type"], field["new"]["type"])
            for field in entry["fields"]
        ] == [
            ("local", "Decimal(12, 2)", "Decimal(14, 2)"),
            ("total", "Decimal(12, 2)", "Decimal(14, 2)"),
        ]
        assert [
            (item["uses"]["field"], [through["name"] for through in item["through"]])
            for item in report["readers"]
            if item["uses"]["source"] == "own"
        ] == [
            ("local", []),
            ("total", []),
            ("level", ["Level"]),
            ("floored", ["FLOOR"]),
        ]

    # A package that does not check alone is compared with nothing.
    broken = GEO_OLD.replace(b"        code\n", b"        gone\n")
    _geo_tree(root, "1.0.0", broken, ahead)
    code, out, err = _update(root, streams, "example/geo", "--version", "1.1.0")
    assert (code, err) == (0, "")
    assert out.splitlines()[2:] == [
        "not compared: neither the project nor example/geo checked before the update"
    ]
    _geo_tree(root, "1.0.0", broken, ahead)
    report, _ = _compared(root, streams, "1.1.0")
    assert [
        report[name] for name in ("compared", "exports", "contracts", "readers")
    ] == [None] * 4


@UNIX
@pytest.mark.parametrize("scope", ["project", "package"])
def test_what_the_new_version_keeps_in_another_module_is_followed(
    tmp_path: Path, scope: str
) -> None:
    source = b'\nsource r: Row = postgres.table("a.r")\n\n'
    export = b"export type Money, shape Row%s\n"
    types = b"""enum Level: low, high
FLOOR: Int = 1
type Money = Decimal(12, 2)
type Rank = Int ensure self >= FLOOR

shape Row:
    id: Int ensure value >= FLOOR
    x: Money
    level: Level
    rank: Rank
    row_key = unique(id)

"""
    imported = b'from "inner.pietto" import type Money, shape Row\n'
    shop = b"""from "package:example/geo/geo.pietto" import type Money, source r, shape Row

shape Local:
    id: Int
    m: Money

source local: Local = postgres.table("b.l")
source archive: Row = postgres.table("b.a")

query q:
    from r
    select:
        x
"""
    if scope == "package":
        shop += b"        late\n"
    changed = types.replace(b"(12, 2)", b"(14, 2)").replace(
        b"rank: Rank\n", b"rank: Rank\n    late: Int\n"
    )
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))

    def update(inner: bytes) -> dict[str, Any]:
        for tree, version, assets in (
            (root, "1.0.0", (("geo.pietto", types + source + export % b", source r"),)),
            (
                other,
                "1.1.0",
                (
                    ("geo.pietto", imported + source + export % b", source r"),
                    ("inner.pietto", inner + export % b""),
                ),
            ),
        ):
            shutil.rmtree(tree, ignore_errors=True)
            _write_package_tree(
                tree,
                _TreePackage("deps/geo", "geo", assets, version=version),
                _TreePackage(".", "shop", (("shop.pietto", shop),), ("deps/geo",)),
            )
        shutil.rmtree(streams, ignore_errors=True)
        _publish(other / "deps/geo", streams)
        report, _ = _compared(root, streams, "1.1.0")
        assert report["compared"] == scope
        return report

    report = update(changed)
    assert {
        item["source"]: [
            f"{field['change']} {field['name']}" for field in item["fields"]
        ]
        for item in report["contracts"]
    } == {
        "r": ["retyped x", "added late"],
        "archive": ["retyped x", "added late"],
        "local": ["retyped m"],
    }
    assert {item["uses"]["source"] for item in report["readers"]} == {
        "r",
        "archive",
        "local",
    }
    if scope == "project":
        # The same declarations in another module change nothing: two exports are new.
        report = update(types)
        assert report["contracts"] == report["readers"] == []
        assert [(item["change"], item["kind"]) for item in report["exports"]] == [
            ("added", "type"),
            ("added", "shape"),
        ]
        for old, new, through, retyped in (
            (b"value >= FLOOR", b"value > FLOOR", ["Row"], []),
            (b"Int = 1", b"Int = 2", ["FLOOR"], [("rank", ["FLOOR"])]),
            (b"low, high", b"low, top", [], [("level", ["Level"])]),
        ):
            report = update(types.replace(old, new))
            (found,) = (item for item in report["exports"] if item["kind"] == "source")
            assert [item["name"] for item in found["through"]] == through
            assert [
                (field["name"], [item["name"] for item in field["through"]])
                for field in found["fields"]
            ] == retyped


@UNIX
@pytest.mark.parametrize(
    ("old", "new", "contracts", "changed"),
    [
        # Another table: the fields stay.
        (
            'source r: Row = postgres.table("a.r")',
            'source r: Row = postgres.table("b.r")',
            [("changed", "postgres", "a.r", "b.r", [])],
            [
                ("changed", "source", "r", []),
                ("changed", "query", "q", ["source r"]),
                ("changed", "model", "r", ["source r"]),
            ],
        ),
        # Another database: out of one contract and into the other.
        (
            'source r: Row = postgres.table("a.r")',
            'source r: Row = mysql.table("a.r")',
            [
                ("removed", "postgres", "a.r", None, []),
                ("added", "mysql", None, "a.r", ["added x 0", "added y 1"]),
            ],
            [
                ("changed", "source", "r", []),
                ("changed", "query", "q", ["source r"]),
                ("changed", "model", "r", ["source r"]),
            ],
        ),
        # Another order: the ordinals of an entry change, and no type.
        (
            "    x: Int\n    y: Size",
            "    y: Size\n    x: Int",
            [("changed", "postgres", "a.r", "a.r", ["moved y 0", "moved x 1"])],
            [("changed", "shape", "Row", [])],
        ),
        # A type that is not exported: the shape's own text is the same.
        (
            "type Size = Int",
            "type Size = Float",
            [("changed", "postgres", "a.r", "a.r", ["retyped y 1"])],
            [
                ("changed", "shape", "Row", []),
                ("changed", "source", "r", []),
                ("changed", "query", "q", []),
            ],
        ),
        # Another shape: the query names fields of both, and only the source.
        (
            "source r: Row",
            "source r: Twin",
            [("changed", "postgres", "a.r", "a.r", ["moved y 0", "moved x 1"])],
            [
                ("changed", "source", "r", []),
                ("changed", "query", "q", ["source r"]),
                ("changed", "model", "r", ["source r"]),
            ],
        ),
        # A check of the shape, which holds for each row of its readers; a function that the
        # query reaches through another.
        (
            "check(x > 0)",
            "check(x > 1)",
            [],
            [
                ("changed", "shape", "Row", []),
                ("changed", "source", "r", ["shape Row"]),
                ("changed", "query", "q", ["shape Row"]),
                ("changed", "model", "r", ["shape Row"]),
            ],
        ),
        (
            "return x * 2",
            "return x * 3",
            [],
            [("changed", "query", "q", ["def twice"])],
        ),
        # A model by its own text, and above by the relation of its name.
        ("large = x > 10", "large = x > 20", [], [("changed", "model", "r", [])]),
    ],
)
def test_update_reports_what_changes_an_export_and_an_entry(
    tmp_path: Path,
    old: str,
    new: str,
    contracts: list[tuple[str, str, str | None, str | None, list[str]]],
    changed: list[tuple[str, str, str, list[str]]],
) -> None:
    module = """type Size = Int

shape Row:
    x: Int
    y: Size
    positive = check(x > 0)

shape Twin:
    y: Size
    x: Int

source r: Row = postgres.table("a.r")

model r:
    large = x > 10

def twice(x: Int) -> Int:
    return x * 2

def more(x: Int) -> Int:
    return twice(x) + 1

query q:
    from r
    select:
        z = more(x)
        y

export shape Row, source r, query q, model r
"""
    assert module.count(old) == 1
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    _geo_tree(root, "1.0.0", module.encode(), POINT)
    _geo_tree(other, "1.1.0", module.replace(old, new).encode(), POINT)
    _publish(other / "deps/geo", streams)
    report, _ = _compared(root, streams, "1.1.0")
    assert [
        (
            item["change"],
            item["family"],
            item["old_relation"],
            item["new_relation"],
            [f"{f['change']} {f['name']} {f['ordinal']}" for f in item["fields"]],
        )
        for item in report["contracts"]
    ] == contracts
    assert [
        (
            item["change"],
            item["kind"],
            item["name"],
            [f"{through['kind']} {through['name']}" for through in item["through"]],
        )
        for item in report["exports"]
    ] == changed


@UNIX
@pytest.mark.parametrize(
    ("old", "new", "changed"),
    [
        (
            "return x * 2",
            "return x * 3",
            {"model r": ["def twice"], "query q": ["def twice"]},
        ),
        (
            "total = sum(double)",
            "total = max(double)",
            {"model r": [], "query q": ["model r"]},
        ),
        (
            'other: Row = postgres.table("a.other")',
            'other: Row = postgres.table("b.other")',
            {"model r": ["source other"], "query q": ["source other"]},
        ),
    ],
    ids=["function", "member", "path"],
)
def test_update_follows_the_names_of_a_model(
    tmp_path: Path, old: str, new: str, changed: dict[str, list[str]]
) -> None:
    module = """shape Row:
    x: Int
    y: Int
    row_key = unique(x)

source r: Row = postgres.table("a.r")
source other: Row = postgres.table("a.other")

def twice(x: Int) -> Int:
    return x * 2

model r:
    double = twice(y)
    total = sum(double)
    next = other on next.x == r.y

query q:
    from r
    group by next.y
    select:
        next.y
        total

export query q, model r
"""
    assert module.count(old) == 1
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    _geo_tree(root, "1.0.0", module.encode(), POINT)
    _geo_tree(other, "1.1.0", module.replace(old, new).encode(), POINT)
    _publish(other / "deps/geo", streams)
    report, _ = _compared(root, streams, "1.1.0")
    assert {
        f"{item['kind']} {item['name']}": sorted(
            f"{through['kind']} {through['name']}" for through in item["through"]
        )
        for item in report["exports"]
        if item["change"] == "changed"
    } == changed


@UNIX
@pytest.mark.parametrize(
    ("rate", "changed"), [("2", {"sized": ["RATE"], "rows": ["RATE"]}), ("1", {})]
)
def test_update_follows_a_table_that_a_member_leads_to_first(
    tmp_path: Path, rate: str, changed: dict[str, list[str]]
) -> None:
    """The project's module comes before those of the package and names the member alone."""
    geo = """RATE: Int = 1

shape Row:
    id: Int
    area: Int
    row_key = unique(id)

source rows: Row = postgres.table("a.rows")

table sized:
    from rows
    select:
        id
        size = area * RATE

model rows:
    other = sized on rows.id == other.id
    found = other.size

export table sized, model rows
"""
    shop = b"""from "package:example/geo/geo.pietto" import model rows

query report:
    from rows
    select found
"""
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    for tree, version, value in ((root, "1.0.0", "1"), (other, "1.1.0", rate)):
        text = geo.replace("RATE: Int = 1", f"RATE: Int = {value}").encode()
        _write_package_tree(
            tree,
            _TreePackage("deps/geo", "geo", (("geo.pietto", text),), version=version),
            _TreePackage(".", "shop", (("analytics.pietto", shop),), ("deps/geo",)),
        )
    _publish(other / "deps/geo", streams)
    report, _ = _compared(root, streams, "1.1.0")
    assert {
        item["name"]: [through["name"] for through in item["through"]]
        for item in report["exports"]
    } == changed


@UNIX
def test_an_export_changes_when_a_name_in_it_means_another_declaration(
    tmp_path: Path,
) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    helper = b"def scaled(x: Int) -> Int:\n    return x * %d\n\nexport def scaled\n"
    main = """from "%s.pietto" import def scaled

shape Row:
    x: Int

source r: Row = postgres.table("a.r")

query q:
    from r
    select:
        x = scaled(x)

export query q
"""
    for tree, version, used in ((root, "1.0.0", "one"), (other, "1.1.0", "two")):
        assets = (
            ("main.pietto", (main % used).encode()),
            ("one.pietto", helper % 1),
            ("two.pietto", helper % 2),
        )
        _write_package_tree(
            tree,
            _TreePackage("deps/geo", "geo", assets, version=version),
            _TreePackage(".", "shop", (("shop.pietto", POINT),), ("deps/geo",)),
        )
    _publish(other / "deps/geo", streams)
    report, _ = _compared(root, streams, "1.1.0")
    assert [
        (item["change"], item["name"], [d["module"] for d in item["through"]])
        for item in report["exports"]
    ] == [("changed", "q", ["deps/geo/one.pietto", "deps/geo/two.pietto"])]


RULES = """from "labels.pietto" import (
    enum Status,
    enum Kind,
)

ADULT: Int = 18
LEAST: Int = 1

type Years = Int
type Age = Years ensure self >= ADULT

shape Order:
    id: Int
    status: Status
    kind: Kind | None
    age: Age
    total: Int ensure value > 0
    id_key = unique(id)
    positive = check(id >= LEAST)

source orders: Order = postgres.table("orders")

table shown:
    from orders
    where kind == "web"
    select:
        id
        status
        age

query latest:
    from shown
    select:
        state = status
        older = age + 1

query ids:
    from orders
    select:
        id

table others:
    from orders
    inner join shown on orders.id == shown.id
    let since = shown.age
    group by since
    select:
        since
        most = max(orders.age)

query both:
    union all others, others

export source orders, table shown, query latest, query ids, query both
"""
LABELS = (
    "enum Status: open, paid\nenum Kind: web, shop\nexport enum Status, enum Kind\n"
)


@UNIX
@pytest.mark.parametrize(
    ("asset", "old", "new", "fields", "through"),
    [
        # Another label of an enum: the fields of that type, and the columns that show one.
        ("labels", "open, paid", "open, settled", {"status": ["enum Status"]}, []),
        ("labels", "web, shop", "web, shop, fair", {"kind": ["enum Kind"]}, []),
        # The same labels on lines of their own, and the same `ensure` on a line below.
        (
            "labels",
            "enum Status: open, paid",
            "enum Status:\n    open\n    paid",
            {},
            [],
        ),
        (
            "geo",
            "type Age = Years ensure self >= ADULT",
            "type Age = Years:\n    ensure self >= ADULT",
            {},
            [],
        ),
        # Another enum of the same name and labels.
        (
            "geo",
            'from "labels.pietto" import (\n    enum Status,\n    enum Kind,\n)',
            'from "labels.pietto" import enum Kind\nfrom "more.pietto" import enum Status',
            {"status": ["enum Status", "enum Status"]},
            [],
        ),
        # The `ensure` of an alias, and a constant that it uses.
        ("geo", "self >= ADULT", "self > ADULT", {"age": ["type Age"]}, []),
        ("geo", "ADULT: Int = 18", "ADULT: Int = 21", {"age": ["constant ADULT"]}, []),
        # The alias below has no `ensure`: it is only a name.
        ("geo", "type Age = Years", "type Age = Int", {}, []),
        # The rules of the shape hold for each row of its readers.
        ("geo", "    id_key = unique(id)\n", "", {}, ["shape Order"]),
        ("geo", "id >= LEAST", "id > LEAST", {}, ["shape Order"]),
        ("geo", "value > 0", "value > 1", {}, ["shape Order"]),
        # The same `ensure` of another field.
        (
            "geo",
            "    age: Age\n    total: Int ensure value > 0\n",
            "    age: Age ensure value > 0\n    total: Int\n",
            {},
            ["shape Order"],
        ),
        ("geo", "LEAST: Int = 1", "LEAST: Int = 2", {}, ["constant LEAST"]),
        # Their order says nothing, and an index and an annotation are no rules.
        (
            "geo",
            "    id_key = unique(id)\n    positive = check(id >= LEAST)\n",
            "    positive = check(id >= LEAST)\n    by = index(id)\n    id_key = unique(id)\n",
            {},
            [],
        ),
    ],
)
def test_update_reports_enums_and_rules_behind_an_exported_source(
    tmp_path: Path,
    asset: str,
    old: str,
    new: str,
    fields: dict[str, list[str]],
    through: list[str],
) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    texts = {"geo": RULES, "labels": LABELS, "more": LABELS}
    assert texts[asset].count(old) == 1
    for tree, version in ((root, "1.0.0"), (other, "1.1.0")):
        if tree is other:
            texts[asset] = texts[asset].replace(old, new)
        assets = tuple(
            (f"{name}.pietto", text.encode()) for name, text in texts.items()
        )
        _write_package_tree(
            tree,
            _TreePackage("deps/geo", "geo", assets, version=version),
            _TreePackage(".", "shop", (("shop.pietto", POINT),), ("deps/geo",)),
        )
    _publish(other / "deps/geo", streams)
    report, _ = _compared(root, streams, "1.1.0")

    def names(declared: list[dict[str, str]]) -> list[str]:
        return [f"{item['kind']} {item['name']}" for item in declared]

    def changed(columns: dict[str, str]) -> dict[str, list[str]]:
        return {
            column: fields[field]
            for column, field in columns.items()
            if field in fields
        }

    # A computed column has the type of its value, and `shown` only tests `kind`.
    columns = {
        "orders": {"status": "status", "kind": "kind", "age": "age"},
        "shown": {"status": "status", "age": "age"},
        "latest": {"state": "status"},
        "both": {"since": "age"},
        "ids": {},
    }
    expected = {name: (changed(of), through) for name, of in columns.items()}
    # The enums are exports too, of their own modules.
    exports = [item for item in report["exports"] if item["kind"] != "enum"]
    assert fields or through or report["exports"] == []
    assert {
        item["name"]: (
            {field["name"]: names(field["through"]) for field in item["fields"]},
            names(item["through"]),
        )
        for item in exports
    } == {name: found for name, found in expected.items() if found != ({}, [])}
    retyped = [field for item in exports for field in item["fields"]]
    assert all(field["change"] == "retyped" for field in retyped)
    assert all(field["old"] == field["new"] for field in retyped)
    # No contract describes labels or rules.
    assert report["contracts"] == []
    assert {
        item["uses"]["field"]: (item["change"], names(item["through"]))
        for item in report["readers"]
    } == {name: ("retyped", through) for name, through in fields.items()}
    readers = {
        (r["name"], r["output"]) for i in report["readers"] for r in i["readers"]
    }
    assert readers >= {
        reader
        for field, reader in {
            "status": ("latest", "state"),
            "age": ("latest", "older"),
            "kind": ("shown", None),
        }.items()
        if field in fields
    }


@UNIX
def test_update_says_what_a_type_that_is_written_the_same_means(tmp_path: Path) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    module = """enum Status: open, paid
type Sum = Decimal(10, 2) ensure self >= 0

shape Order:
    id: Int
    status: Status
    area: Decimal(10, 2)
    total: Sum
    id_key = unique(id)

source orders: Order = sqlite.table("orders")

query lists:
    let all_orders:
        from orders
        select:
            id
            area
            total
        order by id
    from orders
    select:
        id
        nested = collect all_orders

export source orders, query lists
"""
    # The changed field also moves, which is all that its contract entry needs.
    status, area = "    status: Status\n", "    area: Decimal(10, 2)\n"
    changed = module.replace(status + area, area[:-1] + " | None\n" + status)
    changed = changed.replace("open, paid", "open, settled")
    # And then only the `ensure` of a field that the list holds, which is no type of the list.
    later = changed.replace("self >= 0", "self > 0")
    _geo_tree(root, "1.0.0", module.encode(), POINT)
    for version, text in (("1.1.0", changed), ("1.2.0", later)):
        _geo_tree(other, version, text.encode(), POINT)
        _publish(other / "deps/geo", streams)
    code, out, err = _update(root, streams, "example/geo", "--version", "1.1.0")
    assert (code, err) == (0, "")
    path = "deps/geo/geo.pietto"
    enum = f"through enum Status in {path}"
    element = "list of (id: Int, area: Decimal(10, 2){}, total: Decimal(10, 2))"
    lines = [line for line in out.splitlines()[2:] if not line.startswith("  ")]
    assert lines == [
        f"changed export source orders in {path}: retyped area Decimal(10, 2) -> "
        f"Decimal(10, 2) | None; retyped status Status {enum}",
        f"changed export query lists in {path}: retyped nested {element.format('')} -> "
        + element.format(" | None"),
        f"sqlite contract entry of source orders in {path} to change: retyped area "
        "Decimal(10, 2) -> Decimal(10, 2) | None; moved 1 field",
        f"retyped field {path}/orders.area",
        f"retyped field {path}/orders.status {enum}",
    ]
    code, out, err = _update(root, streams, "example/geo", "--version", "1.2.0")
    assert (code, err) == (0, "")
    alias = f"through type Sum in {path}"
    lines = [line for line in out.splitlines()[2:] if not line.startswith("  ")]
    assert lines == [
        f"changed export source orders in {path}: retyped total Decimal(10, 2) {alias}",
        f"retyped field {path}/orders.total {alias}",
    ]


@UNIX
def test_the_contract_of_an_updated_package_is_renewed_as_the_page_says(
    tmp_path: Path,
) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    module = GEO_OLD.replace(
        b"table sized",
        b"""shape Gone:
    id: Int

source gone: Gone = sqlite.table("country")

table sized""",
    )
    _geo_tree(root, "1.0.0", module, POINT)
    _geo_tree(other, "1.1.0", GEO_NEW, POINT)
    _publish(other / "deps/geo", streams)
    command = ["contract", "draft", "--project", str(root), "--dialect", "sqlite"]
    command += ["--from", str(root / "catalog.json"), "--write"]
    command += ["--emission-contract", "contract.json"]
    # The old database, whose table has the column `code`.
    catalog = json.dumps(CATALOG)
    old = json.loads(catalog.replace("population", "code").replace("INTEGER", "TEXT"))
    old["relations"][0]["columns"][0]["type"] = "INTEGER"
    (root / "catalog.json").write_text(json.dumps(old))
    assert packages.run(command)[0] == 0
    (root / "catalog.json").write_text(catalog)
    code, out, _ = _update(root, streams, "example/geo", "--version", "1.1.0")
    path = "deps/geo/geo.pietto"
    assert code == 0
    assert (
        f"sqlite contract entry of source gone in {path} to remove" in out.splitlines()
    )
    assert f"sqlite contract entry of source countries in {path} to change: " in out
    # Nothing reads the contract while it has the entry of a source that is gone.
    code, out, _ = packages.run([*command, "--replace", "countries"])
    assert code == 2 and "emission_selector" in out
    contract = json.loads((root / "contract.json").read_text())
    contract["sources"] = [
        entry for entry in contract["sources"] if entry["selector"]["name"] != "gone"
    ]
    (root / "contract.json").write_text(json.dumps(contract))
    assert packages.run([*command, "--replace", "countries"])[0] == 0
    [entry] = json.loads((root / "contract.json").read_text())["sources"]
    assert [field["name"] for field in entry["fields"]] == [
        "id",
        "name",
        "population",
        "area",
    ]


@UNIX
def test_the_report_of_a_deep_package_takes_the_time_of_its_checks(
    tmp_path: Path,
) -> None:
    """Every table reads five others and is exported; one constant changes that each reaches."""
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))

    def tables(least: int, unused: int) -> bytes:
        text = f"""LEAST: Int = {least}
unused: Int = {unused}

shape Row:
    id: Int

source t0: Row = sqlite.table("country")

table t1:
    from t0
    where id > LEAST
    select:
        id
"""
        for n in range(2, 700):
            first, *others = [f"t{at}" for at in range(max(1, n - 5), n)]
            text += f"\ntable t{n}:\n    from {first}\n"
            for name in others:
                text += f"    inner join {name} on {first}.id == {name}.id\n"
            text += f"    select:\n        id = {first}.id\n"
        items = "".join(f"    table t{n},\n" for n in range(1, 700))
        return f"{text}\nexport (\n    constant unused,\n{items})\n".encode()

    _geo_tree(root, "1.0.0", tables(1, 1), POINT)
    for version, least, unused in (("1.1.0", 1, 2), ("1.2.0", 2, 2)):
        _geo_tree(other, version, tables(least, unused), POINT)
        _publish(other / "deps/geo", streams)
        start = time.process_time()
        assert packages.check(other)[0] == 0
        checked = time.process_time() - start
        start = time.process_time()
        report, _ = _compared(root, streams, version)
        assert time.process_time() - start < 12 * checked
        through = {
            item["name"]: [declared["name"] for declared in item["through"]]
            for item in report["exports"]
        }
        if version == "1.1.0":
            assert through == {"unused": []}
        else:
            # The nearest: `t1` has the same text and names the constant.
            assert through == {f"t{n}": ["LEAST"] for n in range(1, 700)}


@UNIX
def test_a_version_that_breaks_its_reader_is_taken_back(tmp_path: Path) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    reader = b'from "package:example/geo/geo.pietto" import (\n    shape Point,\n)\n'
    _versions(root, "1.0.0", POINT + b"\nexport shape Point\n")
    (root / MODEL / "model.pietto").write_bytes(reader)
    assert _repin(root, "example/model")[0] == 0
    _versions(other, "2.0.0", b"shape Moved:\n    x: Int\n")
    _publish(other / GEO, streams)
    before, paths = _files(root), _paths(root)
    code, out, err = _update(root, streams, "example/geo", "--version", "2.0.0")
    assert (code, out) == (2, "")
    assert err.startswith(
        "pietto package update: error: package_check: The project does not check with "
        "example/geo@2.0.0; the old version goes back.\n"
    )
    assert f"{MODEL}/model.pietto" in err
    assert _files(root) == before and _paths(root) == paths

    # The page's way to change the reader with it: edit it, write the pins, update.
    old, edited = _pin(root / MODEL), reader.replace(b"Point", b"Moved")
    _versions(other, "2.0.0", b"shape Moved:\n    x: Int\n\nexport shape Moved\n")
    _publish(other / GEO, streams)
    (root / MODEL / "model.pietto").write_bytes(edited)
    _replace(root / MANIFEST, old, _pin(root / MODEL))
    _replace(
        root / "pietto.toml",
        tomllib.loads(before["pietto.toml"].decode())["package"]["sha256"],
        _pin(root),
    )
    assert packages.check(root)[0] == 1
    arguments = ["example/geo", "--version", "2.0.0", "--pin", _pin(other / GEO)]
    code, _, err = _update(root, streams, *arguments)
    assert (code, err) == (0, "")
    assert (root / MODEL / "model.pietto").read_bytes() == edited
    assert packages.check(root)[0] == 0


def _package(
    path: str, *inside: str, version: str = "1.0.0", module: bytes = POINT
) -> _TreePackage:
    """The package at ``path``, named after its directory, that declares ``inside``."""
    name = "shop" if path == "." else path.rsplit("/", 1)[-1]
    return _TreePackage(
        path, name, ((f"{name}.pietto", module),), inside, version=version
    )


def _declare(root: Path, name: str, pin: str, path: str) -> None:
    """Declare ``name`` in the root manifest too, and write the root's new pin."""
    old = _pin(root)
    with (root / MANIFEST).open("a", encoding="utf-8", newline="\n") as manifest:
        manifest.write(
            f'\n[[dependencies]]\nnamespace = "example"\nname = "{name}"\n'
            f'version = "1.0.0"\nsha256 = "{pin}"\npath = "{path}"\n'
        )
    _replace(root / "pietto.toml", old, _pin(root))


def _fetch(root: Path, streams: Path) -> tuple[int, str]:
    code, _, err = packages.run(
        ["fetch", "--project", str(root), "--from", str(streams)]
    )
    return code, err


def _fetched(root: Path) -> dict[str, bytes]:
    """What `pietto fetch` makes of a copy of ``root`` that has the root package alone."""
    copy, streams = root.parent / "fresh", root.parent / "all"
    copy.mkdir()
    for path in root.iterdir():
        if path.is_file():
            shutil.copy(path, copy)
    for manifest in root.rglob(MANIFEST):
        _publish(manifest.parent, streams)
    assert _fetch(copy, streams) == (0, "")
    return _files(copy)


@UNIX
@pytest.mark.parametrize(
    ("mount", "unit"),
    [
        (MODEL, f"{MODEL}/deps/unit"),
        (GEO, f"{GEO}/deps/unit"),
        (GEO, f"{GEO}/unit"),
        (GEO, f"{MODEL}/deps/unit"),
        (GEO, "deps/unit"),
        ("libs/geo", "deps/unit"),
    ],
)
def test_update_places_the_packages_that_the_new_version_declares(
    tmp_path: Path, mount: str, unit: str
) -> None:
    """Also what such a package declares, from any of the locations; a second run and the way
    back find them in the project."""
    root, expected, streams = (tmp_path / part for part in ("shop", "by-hand", "s"))
    name = mount.rsplit("/", 1)[-1]
    geo = GEO if mount == MODEL else mount
    base, size = f"{unit}/deps/base", f"{MODEL}/size"

    def write(root: Path, new: bool) -> dict[str, str]:
        def package(path: str, *inside: str) -> _TreePackage:
            if not new or path != mount:
                return _package(path, *inside)
            # The inner one first: an outer directory is still made before it, and fetch
            # goes around the inner one in a fresh copy, on Linux.
            return _package(path, *inside, base, unit, version="1.1.0")

        coming = [_package(size), _package(base, size), _package(unit, base, size)]
        return _write_package_tree(
            root,
            *(coming if new else []),
            package(geo),
            package(MODEL, geo),
            _package(".", MODEL),
        )

    old, new = write(root, False), write(expected, True)
    old_pin = _publish(root / mount, streams)
    for path in (unit, mount, size):
        _publish(expected / path, streams)
    _publish(expected / base, tmp_path / "more")
    update = [f"example/{name}", "--from", str(tmp_path / "more"), "--version"]
    code, out, err = _update(root, streams, *update, "1.1.0")
    assert (code, err) == (0, "")
    placed = sorted((unit, base, size))
    lines = [
        f"updated example/{name}@1.0.0 -> 1.1.0 at {mount} {old[mount]} -> {new[mount]}",
        *(
            f"placed example/{path.rsplit('/', 1)[-1]}@1.0.0 at {path} {new[path]}"
            for path in placed
        ),
    ]
    assert out.splitlines()[:4] == lines
    assert all(line.startswith("repinned ") for line in out.splitlines()[4:])
    assert _files(root) == _files(expected) and _paths(root) == _paths(expected)
    assert packages.check(root)[0] == 0
    # Fetch never placed a package in libs for this root.
    if sys.platform == "linux" and mount != "libs/geo":
        assert _fetched(root) == _files(root)

    # Back: they stay, and nothing declares them. Then again, with nothing to place.
    code, out, err = _update(root, streams, *update, "1.0.0")
    assert (code, err) == (0, "") and "placed" not in out
    assert out.count("\nundeclared ") == 3
    more = ["1.1.0", "--format", "json"]
    code, out, err = _update(root, streams, *update, *more)
    assert (code, err, json.loads(out)["placed"]) == (0, "", [])
    assert _files(root) == _files(expected)
    # And again, with one of them gone.
    assert _update(root, streams, *update, "1.0.0", "--pin", old_pin)[0] == 0
    shutil.rmtree(root / size)
    code, out, err = _update(root, streams, *update, *more)
    assert (code, err) == (0, "")
    package = {"namespace": "example", "name": "size", "version": "1.0.0"}
    assert json.loads(out)["placed"] == [{**package, "path": size, "pin": new[size]}]
    assert _files(root) == _files(expected)


@UNIX
def test_a_new_dependency_that_cannot_be_placed_changes_nothing(tmp_path: Path) -> None:
    root, expected, streams = (tmp_path / part for part in ("shop", "by-hand", "s"))
    unit, base, held = f"{GEO}/deps/unit", f"{MODEL}/deps/base", "deps/held"

    def write(root: Path, new: bool, version: str = "1.0.0") -> dict[str, str]:
        coming = [_package(base, held), _package(unit, base, held)]
        inside = (unit, base) if new else ()
        return _write_package_tree(
            root,
            _package(held, version=version),
            *(coming if new else []),
            _package(GEO, *inside, version="1.1.0" if new else "1.0.0"),
            _package(".", GEO, held),
        )

    write(root, False)
    pins = write(expected, True)
    before = _files(root)
    _publish(expected / GEO, streams)
    update = ["example/geo", "--version", "1.1.0", "--pin", pins[GEO]]

    def refused(kind: str, text: str) -> None:
        refusal = (2, "", _refused(kind, text, "update"))
        assert _update(root, streams, *update) == refusal
        assert _files(root) == before

    # Every stream that is missing, before anything is written.
    missing = [
        f"example/{path.rsplit('/', 1)[-1]}@1.0.0, which example/geo@1.1.0 declares at {path} "
        f"with sha256 {pins[path]}"
        for path in (unit, base)
    ]
    text = "No --from location holds the pinned stream of "
    refused("fetch_location", f"{text}{', or of '.join(missing)}.")
    # Another stream under the pin's name.
    _publish(expected / unit, streams)
    (streams / pins[base]).write_bytes(_pack(expected / unit))
    text = f"The stream of example/base@1.0.0 at {streams} does not match its pin."
    refused("fetch_content", text)
    _publish(expected / base, streams)
    # Something else where the package belongs; the package itself is taken as it is.
    (root / base).mkdir()
    (root / base / "NOTES").write_text("mine")
    before = _files(root)
    text = (
        f"example/geo@1.1.0 declares example/base@1.0.0 at {base}, where something else is; "
        "move that out of the project first."
    )
    refused("package_selection", text)
    shutil.rmtree(root / base)
    shutil.copytree(expected / base, root / base)
    code, out, err = _update(root, streams, *update)
    assert (code, err) == (0, "")
    assert f"placed example/unit@1.0.0 at {unit}" in out and "example/base" not in out
    assert _files(root) == _files(expected)

    # A package that comes along and needs another version of one that the project has.
    shutil.rmtree(root)
    write(root, False)
    before = _files(root)
    pins = write(tmp_path / "later", True, "2.0.0")
    for path in (GEO, unit, base):
        _publish(tmp_path / "later" / path, streams)
    update[-1] = pins[GEO]
    text = (
        f"example/unit@1.0.0 declares example/held@2.0.0 at {held}, where the project holds "
        "example/held@1.0.0; update example/held first."
    )
    refused("package_selection", text)


@UNIX
def test_the_placed_packages_go_when_the_project_does_not_check(tmp_path: Path) -> None:
    """A folder that was there stays, and so does everything after a Ctrl-C."""
    root, expected, streams = (tmp_path / part for part in ("shop", "by-hand", "s"))
    unit, far = f"{GEO}/deps/unit", f"{MODEL}/deps/new/far"
    many = tuple((f"m{number}.pietto", POINT) for number in range(2000))
    reads = 'from "package:example/geo/geo.pietto" import (\n    shape Point,\n)\n'

    def write(root: Path, version: str, point: bytes) -> dict[str, str]:
        coming = [_TreePackage(far, "far", many), _package(unit, far)]
        return _write_package_tree(
            root,
            *(coming if version != "1.0.0" else []),
            _package(
                GEO,
                *((unit,) if version != "1.0.0" else ()),
                version=version,
                module=point,
            ),
            _package(".", GEO, module=reads.encode()),
        )

    exported = POINT + b"\nexport shape Point\n"
    write(root, "1.0.0", exported)
    pins = {}
    for version, point in (("1.1.0", exported), ("1.2.0", POINT)):
        shutil.rmtree(expected, ignore_errors=True)
        pins[version] = write(expected, version, point)[GEO]
        for path in (GEO, unit, far):
            _publish(expected / path, streams)
    before, paths = _files(root), _paths(root)
    code, out, err = _update(root, streams, "example/geo", "--version", "1.2.0")
    assert (code, out) == (2, "")
    text = (
        "The project does not check with example/geo@1.2.0; the old version goes back."
    )
    assert err.startswith(_refused("package_check", text, "update"))
    assert (_files(root), _paths(root)) == (before, paths)

    def interrupt() -> None:
        while not (root / far / MANIFEST).exists():
            time.sleep(0.0005)
        _thread.interrupt_main()

    thread = threading.Thread(target=interrupt, daemon=True)
    thread.start()
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        with pytest.raises(KeyboardInterrupt):
            packages.cli.main(
                ["package", "update", "--project", str(root), "example/geo"]
                + ["--version", "1.1.0", "--from", str(streams)]
            )
    thread.join()
    assert (out.getvalue(), err.getvalue()) == ("", "")
    assert (_files(root), _paths(root)) == (before, paths)
    code, _, err = _update(root, streams, "example/geo", "--version", "1.1.0")
    assert (code, err) == (0, "") and packages.check(root)[0] == 0


@UNIX
@pytest.mark.parametrize(
    ("mount", "unit"),
    [
        (GEO, "vendor/unit"),
        (GEO, "unit"),
        (GEO, ".vendor/unit"),
        ("libs/geo", "libs/unit"),
    ],
)
def test_a_new_dependency_outside_the_root_dependency_is_taken_the_way_its_refusal_says(
    tmp_path: Path, mount: str, unit: str
) -> None:
    root, expected, streams = (tmp_path / part for part in ("shop", "by-hand", "s"))

    def write(root: Path, new: bool) -> dict[str, str]:
        geo = (unit,) if new else ()
        return _write_package_tree(
            root,
            *([_package(unit)] if new else []),
            _package(mount, *geo, version="1.1.0" if new else "1.0.0"),
            _package(MODEL, mount),
            _package(".", MODEL, *geo),
        )

    write(root, False)
    new = write(expected, True)
    for path in (unit, mount):
        _publish(expected / path, streams)
    (root / mount / "NOTES").write_text("mine")
    before = _files(root)
    update = ["example/geo", "--version", "1.1.0"]
    text = f"{mount}/NOTES is no file of example/geo@1.0.0, whose directory update removes; move it out first."
    refusal = (2, "", _refused("package_manifest", text, "update"))
    assert _update(root, streams, *update) == refusal
    (root / mount / "NOTES").unlink()
    del before[f"{mount}/NOTES"]
    text = (
        f"example/geo@1.1.0 declares example/unit@1.0.0 at {unit}, outside deps, the "
        "directory of the dependency the project declares. Declare "
        f"example/unit@1.0.0 at {unit} with sha256 {new[unit]} in {MANIFEST} too, and "
        "write the new pin of that manifest into pietto.toml if it holds one. Then run "
        "pietto fetch --from with the streams, and update again."
    )
    refusal = (2, "", _refused("fetch_destination", text, "update"))
    assert _update(root, streams, *update) == refusal
    assert _files(root) == before

    # The way that the text gives, in its order. The entry stays, for fetch in a fresh copy.
    _declare(root, "unit", new[unit], unit)
    assert _fetch(root, streams) == (0, "")
    code, _, err = _update(root, streams, *update)
    assert (code, err) == (0, "")
    assert packages.check(root)[0] == 0
    assert _files(root) == _files(expected) and _paths(root) == _paths(expected)
    if mount == GEO:
        assert _fetched(root) == _files(root)


@UNIX
@pytest.mark.parametrize("case", ["held", "below", "undeclared", "before"])
def test_a_package_that_stands_outside_the_root_dependency_needs_an_entry_too(
    tmp_path: Path, case: str
) -> None:
    """The new version leads to a package that stands where fetch does not place it for this
    dependency. A project whose old version did so already is updated as before."""
    root, streams = tmp_path / "shop", tmp_path / "s"
    geo, unit, base, tools = "deps/geo", "vendor/unit", "vendor/base", "vendor/tools"

    def write(root: Path, new: bool) -> dict[str, str]:
        below = (base,) if case == "below" else ()
        beside = {"held": (tools,), "below": (unit,)}.get(case, ())
        return _write_package_tree(
            root,
            _package(base),
            _package(unit, *below),
            _package(tools, unit),
            _package(
                geo,
                *((unit,) if new or case == "before" else ()),
                version="1.1.0" if new else "1.0.0",
            ),
            _package(".", geo, *beside),
        )

    pins = write(root, False)
    write(tmp_path / "by-hand", True)
    _publish(tmp_path / "by-hand" / geo, streams)
    before = _files(root)
    update = ["example/geo", "--version", "1.1.0"]
    code, out, err = _update(root, streams, *update)
    if case == "before":
        assert (code, err) == (0, "")
        return
    place, by = (base, "unit@1.0.0") if case == "below" else (unit, "geo@1.1.0")
    name = place.rsplit("/", 1)[-1]
    text = (
        f"example/{by} declares example/{name}@1.0.0 at {place}, outside deps, the directory of "
        f"the dependency the project declares. Declare example/{name}@1.0.0 at {place} "
        f"with sha256 {pins[place]} in {MANIFEST} too, and write the new pin of that manifest "
        "into pietto.toml if it holds one. Then run pietto fetch --from with the streams, and "
        "update again."
    )
    assert (code, out, err) == (2, "", _refused("fetch_destination", text, "update"))
    assert _files(root) == before
    _declare(root, name, pins[place], place)
    assert _fetch(root, streams) == (0, "")
    code, _, err = _update(root, streams, *update)
    assert (code, err) == (0, "")
    assert _fetched(root).items() <= _files(root).items()


@UNIX
@pytest.mark.parametrize("case", ["folder", "moved", "other"])
def test_a_new_dependency_whose_place_the_old_version_holds(
    tmp_path: Path, case: str
) -> None:
    """Files of the old version make room, and a package that it has elsewhere stays there. In
    the place of another package the long way is left: the version and pins by hand, the old
    directory moved out, fetch."""
    root, expected, streams = (tmp_path / part for part in ("shop", "by-hand", "s"))
    geo, unit = "deps/geo", "deps/geo/unit"
    old = {"folder": [], "moved": ["deps/old/unit"], "other": ["deps/geo/unit"]}[case]
    held = [_package(path, version="1.0.0") for path in old]
    if case == "other":
        held = [_TreePackage(unit, "past", (("past.pietto", POINT),))]
    first = _TreePackage(
        geo,
        "geo",
        (("unit/geo.pietto" if case == "folder" else "geo.pietto", POINT),),
        tuple(old),
    )
    pins = _write_package_tree(root, *held, first, _package(".", geo))
    new = _write_package_tree(
        expected,
        _package(unit),
        _package(geo, unit, version="1.1.0"),
        _package(".", geo),
    )
    for path in (unit, geo):
        _publish(expected / path, streams)
    before = _files(root)
    code, out, err = _update(root, streams, "example/geo", "--version", "1.1.0")
    left = {f"deps/old/unit/{file}" for file in (MANIFEST, "unit.pietto")}
    left = left if case == "moved" else set()
    if case != "other":
        assert (code, err) == (0, "")
        assert f"\nplaced example/unit@1.0.0 at {unit} {new[unit]}\n" in out
        files = _files(root)
        assert left <= set(files)
        assert {k: v for k, v in files.items() if k not in left} == _files(expected)
        assert packages.check(root)[0] == 0
        return
    text = (
        f"example/geo@1.1.0 declares example/unit@1.0.0 at {unit}, where the old version has "
        "example/past@1.0.0. To take example/geo@1.1.0, write its version and sha256 "
        f"{new[geo]} into each manifest that declares example/geo and the new pins into those "
        f"above it, move {geo} out of the project, then run pietto fetch --from with the "
        "streams."
    )
    assert (code, out) == (2, "")
    assert err == _refused("package_selection", text, "update")
    assert _files(root) == before

    entry = 'name = "geo"\nversion = "1.0.0"\n'
    _replace(root / MANIFEST, entry, entry.replace("1.0.0", "1.1.0"))
    _replace(root / MANIFEST, pins[geo], new[geo])
    _replace(root / "pietto.toml", pins["."], _pin(root))
    (root / geo).rename(tmp_path / "out")
    assert _fetch(root, streams) == (0, "")
    assert _files(root) == _files(expected)
    assert packages.check(root)[0] == 0


@UNIX
def test_a_version_that_needs_another_version_of_a_held_package(tmp_path: Path) -> None:
    """Update the inner package first; when neither checks without the other, the long
    way takes both."""
    geo, unit = "deps/geo", "deps/unit"
    reads = 'from "package:example/unit/unit.pietto" import (\n    shape {},\n)\n'
    point = POINT + b"\nexport shape Point\n"
    moved = b"shape Moved:\n    x: Int\n\nexport shape Moved\n"
    old, new = reads.format("Point").encode(), reads.format("Moved").encode()

    def write(root: Path, inner: tuple[str, bytes], outer: tuple[str, bytes]):
        return _write_package_tree(
            root,
            _package(unit, version=inner[0], module=inner[1]),
            _package(geo, unit, version=outer[0], module=outer[1]),
            _package(".", geo),
        )

    for number, module in enumerate((point + b"\n" + moved, moved)):
        root, expected, streams = (tmp_path / f"{number}{part}" for part in "abs")
        pins = write(root, ("1.0.0", point), ("1.0.0", old))
        want = write(expected, ("2.0.0", module), ("2.0.0", new))
        for path in (unit, geo):
            _publish(expected / path, streams)
        before = _files(root)
        text = (
            f"example/geo@2.0.0 declares example/unit@2.0.0 at {unit}, where the "
            "project holds example/unit@1.0.0; update example/unit first."
        )
        refusal = (2, "", _refused("package_selection", text, "update"))
        outer = ["example/geo", "--version", "2.0.0"]
        assert _update(root, streams, *outer) == refusal
        assert _files(root) == before
        code, _, err = _update(root, streams, "example/unit", "--version", "2.0.0")
        if module is not moved:
            assert (code, err) == (0, "")
            code, _, err = _update(root, streams, *outer)
            assert (code, err) == (0, "")
        else:
            assert code == 2 and "package_check" in err and _files(root) == before
            entry = 'name = "geo"\nversion = "1.0.0"\n'
            _replace(root / MANIFEST, entry, entry.replace("1.0.0", "2.0.0"))
            _replace(root / MANIFEST, pins[geo], want[geo])
            _replace(root / "pietto.toml", pins["."], _pin(root))
            (root / geo).rename(tmp_path / "geo")
            (root / unit).rename(tmp_path / "unit")
            assert _fetch(root, streams) == (0, "")
        assert _files(root) == _files(expected)
        assert packages.check(root)[0] == 0


@UNIX
def test_a_package_that_nothing_declares_any_more_moves_along(tmp_path: Path) -> None:
    root, streams = tmp_path / "shop", tmp_path / "s"

    def write(root: Path, version: str, *inside: str) -> dict[str, str]:
        return _write_package_tree(
            root,
            *map(_package, inside),
            _package(MODEL, *inside, version=version),
            _package(".", MODEL),
        )

    write(root, "1.0.0", GEO)
    start = _files(root)
    _publish(root / MODEL, streams)
    trees = {"1.0.0": start}
    for version, inside in (("2.0.0", ()), ("3.0.0", ()), ("4.0.0", (GEO,))):
        write(tmp_path / version, version, *inside)
        _publish(tmp_path / version / MODEL, streams)
        trees[version] = _files(tmp_path / version)
    model = ["example/model", "--version"]
    left = {name: data for name, data in start.items() if name.startswith(GEO)}
    code, out, err = _update(root, streams, *model, "2.0.0")
    assert (code, err) == (0, "")
    assert out.endswith(f"\nundeclared example/geo@1.0.0 at {GEO}\n")
    # Each later version is taken, the way back too, and geo stays as it was.
    for version in ("1.0.0", "2.0.0", "3.0.0", "4.0.0"):
        code, out, err = _update(root, streams, *model, version)
        assert (code, err) == (0, "")
        assert ("undeclared" in out) == (version == "2.0.0")
        assert _files(root) == {**left, **trees[version]}
        assert packages.check(root)[0] == 0
    code, out, err = _update(root, streams, *model, "3.0.0", "--format", "json")
    assert (code, err) == (0, "")
    assert json.loads(out)["undeclared"] == [
        {"namespace": "example", "name": "geo", "version": "1.0.0", "path": GEO}
    ]
    # Moved out by hand: the empty folder goes with the next version.
    shutil.rmtree(root / GEO)
    assert _update(root, streams, *model, "2.0.0")[0] == 0
    assert _files(root) == trees["2.0.0"]
    assert not (root / GEO).parent.exists()


@UNIX
def test_update_and_repin_print_the_warnings_of_the_check(tmp_path: Path) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    query = b"""\
from "package:example/model/model.pietto" import (
    source customers,
    source orders,
    def big,
)

query spenders:
    from customers
    let o = orders
    left join o on o.customer_id == customers.id
    where big(o.amount)
    select:
        id = customers.id
"""

    def write(root: Path, version: str, test: str) -> None:
        module = f"""\
shape Customer:
    id: Int

shape Order:
    customer_id: Int
    amount: Int

source customers: Customer = postgres.table("public.customers")
source orders: Order = postgres.table("public.orders")

def big(amount: Int | None) -> Bool | None:
    return {test}

export source customers
export source orders
export def big
"""
        _write_package_tree(
            root,
            _package(MODEL, version=version, module=module.encode()),
            _package(".", MODEL, module=query),
        )

    write(root, "1.0.0", "coalesce(amount, 200) > 100")
    write(other, "1.1.0", "amount > 100")
    _publish(other / MODEL, streams)
    text = ["check", "--project", str(root)]
    assert packages.run(text)[2] == ""
    update = ["example/model", "--version", "1.1.0"]
    code, out, err = _update(root, streams, *update)
    assert (code, err) == (0, packages.run(text)[2])
    assert "PIE-S2383 warning: " in err and out.startswith("updated example/model@")
    code, out, again = _update(root, streams, *update, "--format", "json")
    assert (code, again) == (0, err) and json.loads(out)["command"] == "update"
    code, out, again = _repin(root, "example/model")
    assert (code, again) == (0, err) and out.startswith("unchanged example/model@")


@UNIX
def test_a_signal_after_the_update_stands_leaves_its_report(tmp_path: Path) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    modules = tuple((f"m{number}.pietto", POINT) for number in range(3000))
    for tree, version in ((root, "1.0.0"), (other, "1.1.0")):
        geo = _TreePackage("deps/geo", "geo", modules, version=version)
        _write_package_tree(tree, geo, _package(".", "deps/geo"))
    _publish(other / "deps/geo", streams)
    old = root / "deps/geo.pietto-old"

    def interrupt() -> None:
        # The manifest is the first file that goes, after the run's last look at signals.
        while not old.exists():
            time.sleep(0.0005)
        while (old / MANIFEST).exists():
            time.sleep(0.0005)
        _thread.interrupt_main()

    out, err = io.StringIO(), io.StringIO()
    thread = threading.Thread(target=interrupt, daemon=True)
    thread.start()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        with pytest.raises(KeyboardInterrupt):
            packages.cli.main(
                ["package", "update", "--project", str(root), "example/geo"]
                + ["--version", "1.1.0", "--from", str(streams)]
            )
    thread.join()
    assert out.getvalue().startswith("updated example/geo@1.0.0 -> 1.1.0 at deps/geo ")
    assert err.getvalue() == ""
    assert _files(root) == _files(other) and not old.exists()


@UNIX
def test_a_signal_during_the_report_ends_it(tmp_path: Path) -> None:
    """Ctrl-C while the report waits for its reader: nothing is printed twice."""
    import fcntl
    import termios

    def module(*fields: str) -> bytes:
        shapes = range(1500)
        lines = "".join(f"    {field}: Int\n" for field in fields)
        text = "\n".join(f"shape Country{n}:\n{lines}" for n in shapes)
        return (
            text + "\n" + "".join(f"export shape Country{n}\n" for n in shapes)
        ).encode()

    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    for tree, version, fields in ((root, "1.0.0", "x"), (other, "1.1.0", "xy")):
        geo = (("geo.pietto", module(*fields)),)
        _write_package_tree(
            tree,
            _TreePackage("deps/geo", "geo", geo, version=version),
            _package(".", "deps/geo"),
        )
    _publish(other / "deps/geo", streams)
    shutil.copytree(root, tmp_path / "again")
    arguments = ["example/geo", "--version", "1.1.0"]
    _, whole, _ = _update(tmp_path / "again", streams, *arguments)
    assert len(whole) > 1 << 16
    program = "from pietto.cli import main\nraise SystemExit(main())"
    command = ["package", "update", "--project", str(root), "--from", str(streams)]
    with subprocess.Popen(
        [sys.executable, "-c", program, *command, *arguments],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    ) as process:
        assert process.stdout is not None
        waiting = bytearray(4)
        while process.poll() is None and not int.from_bytes(waiting, sys.byteorder):
            time.sleep(0.01)
            fcntl.ioctl(process.stdout, termios.FIONREAD, waiting)
        # The pipe is full now, or a moment later.
        time.sleep(0.5)
        process.send_signal(signal.SIGINT)
        out, err = process.communicate()
    assert process.returncode in (-signal.SIGINT, 128 + signal.SIGINT)
    assert b"KeyboardInterrupt" in err
    assert whole.encode().startswith(out)
    assert _files(root) == _files(other)


@UNIX
@pytest.mark.parametrize(
    ("arguments", "kind", "text"),
    [
        (
            ["example/geo", "--version", "9.0.0"],
            "package_selection",
            "No --from location holds a stream of example/geo@9.0.0.",
        ),
        (
            ["example/geo", "--version", "1.1.0", "--pin", "0" * 64],
            "package_selection",
            "No --from location holds the stream of example/geo@1.1.0 that --pin names.",
        ),
        (
            ["example/geo", "--version", "1.1.0", "--pin", "MODEL"],
            "package_selection",
            "The stream that --pin names is example/model@1.0.0, not example/geo@1.1.0.",
        ),
        (
            ["example/none", "--version", "1.1.0"],
            "package_selection",
            "example/none is no package of this project.",
        ),
        (
            ["geo", "--version", "1.1.0"],
            "package_input",
            "geo is not NS/NAME.",
        ),
        (
            ["example/geo", "--version", "1.1"],
            "package_input",
            "--version must be a strict SemVer 2.0.0 version.",
        ),
        (
            ["example/geo", "--version", "1.1.0", "--pin", "A" * 64],
            "package_input",
            "--pin must be exactly 64 lowercase hexadecimal characters.",
        ),
    ],
)
def test_a_refused_update_prints_its_text_and_writes_nothing(
    tmp_path: Path, arguments: list[str], kind: str, text: str
) -> None:
    root, other, streams = (tmp_path / name for name in ("shop", "other", "s"))
    _versions(root, "1.0.0")
    _versions(other, "1.1.0", PAIR)
    _publish(other / GEO, streams)
    pin = _publish(other / MODEL, streams)
    arguments = [pin if text == "MODEL" else text for text in arguments]
    before = _files(root)
    assert _update(root, streams, *arguments) == (2, "", _refused(kind, text, "update"))
    assert _files(root) == before


@UNIX
def test_update_in_every_small_tree_equals_the_tree_written_by_hand(
    tmp_path: Path,
) -> None:
    paths = ["deps/p0", "deps/p1", "deps/p2", "."]

    def write(root: Path, shape: tuple[tuple[int, ...], ...], new: bool) -> None:
        _write_package_tree(
            root,
            *(
                _TreePackage(
                    path,
                    f"p{index}",
                    ((f"m{index}.pietto", PAIR if new and index == 0 else POINT),),
                    tuple(paths[target] for target in shape[index]),
                    version="1.1.0" if new and index == 0 else "1.0.0",
                )
                for index, path in enumerate(paths)
            ),
        )

    for number, shape in enumerate(_shapes()):
        root, expected = tmp_path / f"{number}", tmp_path / f"{number}-by-hand"
        write(root, shape, new=False)
        write(expected, shape, new=True)
        streams = tmp_path / f"{number}-s"
        _publish(expected / "deps/p0", streams)
        code, _, err = _update(root, streams, "example/p0", "--version", "1.1.0")
        assert (code, err) == (0, ""), shape
        assert _files(root) == _files(expected), shape
        assert _paths(root) == _paths(expected), shape


@pytest.mark.skipif(sys.platform != "win32", reason="the Windows refusal")
def test_update_is_refused_on_windows_before_anything_is_read(tmp_path: Path) -> None:
    missing = tmp_path / "missing"
    assert _update(missing, missing, "example/geo", "--version", "1.1.0") == (
        2,
        "",
        "pietto package update: error: fetch_destination: pietto package update is "
        "unavailable on Windows; place each package directory by hand.\n",
    )


def test_the_group_is_a_command_with_three_subcommands() -> None:
    code, out, err = packages.run(["package"])
    assert (code, out) == (2, "")
    assert err.endswith(
        "pietto package: error: the following arguments are required: {pack,repin,update}\n"
    )
    code, out, _ = packages.run(["--help"])
    assert code == 0 and "emit-change,contract,package,import}" in "".join(out.split())
