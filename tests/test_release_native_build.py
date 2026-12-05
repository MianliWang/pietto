"""The native build entry as the installed artifact chooses it (r19 2.2, PL.109 (3)).

Each test observes the installed implementation: the pure install's dispatch
answers python and claims no key, and a native install's extension is the file
its RECORD lists, claims no key at L1, refuses a second owner and keeps fd 2
clean after a panic. On either install, an extension that is recorded or present
but cannot load refuses the dispatch and the code identity: nothing falls back.
"""

from __future__ import annotations

import csv
from importlib.machinery import EXTENSION_SUFFIXES
from importlib.metadata import distribution
from importlib.util import find_spec
import os
from pathlib import Path
import shutil
import subprocess
import sys

from pietto import _dispatch

PACKAGE = Path(_dispatch.__file__).resolve().parent
CHILD = """import sys
sys.path.insert(0, sys.argv[1])
from pietto import _dispatch
from pietto._project.project_compiled_loading import semantic_build_identity
for call in (
    _dispatch.implementation,
    lambda: _dispatch.claimed("api.cli"),
    semantic_build_identity,
):
    try:
        print("answered", call())
    except _dispatch.NativeRefusal as error:
        print("refused", error)
"""


def _answers(site: Path) -> list[str]:
    """What a fresh process importing Pietto from `site` answers, by call."""
    done = subprocess.run(
        [sys.executable, "-I", "-B", "-c", CHILD, str(site)],
        capture_output=True,
        text=True,
        check=True,
    )
    assert done.stderr == ""
    return done.stdout.splitlines()


def _copy(tmp_path: Path, *recorded: str) -> Path:
    """A site directory holding a copy of the running Pietto's code, without any
    native file, and a pietto RECORD listing its .py files and `recorded`."""
    site = tmp_path / "site"
    shutil.copytree(
        PACKAGE,
        site / "pietto",
        ignore=shutil.ignore_patterns("__pycache__", "_native.*"),
    )
    info = site / "pietto-0.0.0.dist-info"
    info.mkdir()
    (info / "METADATA").write_text(
        "Metadata-Version: 2.4\nName: pietto\nVersion: 0.0.0\n", encoding="utf-8"
    )
    rows = sorted(p.relative_to(site).as_posix() for p in site.rglob("*.py"))
    rows += [f"pietto/{name}" for name in recorded]
    (info / "RECORD").write_text("".join(f"{row},,\n" for row in rows), "utf-8")
    return site


def test_the_installed_artifact_names_its_implementation_and_claims_no_key():
    record = distribution("pietto").read_text("RECORD") or ""
    native = sorted(
        row[0]
        for row in csv.reader(record.splitlines())
        if row and row[0].startswith("pietto/_native.")
    )
    assert not _dispatch.claimed("api.cli")
    if _dispatch.implementation() == "python":
        assert native == [] and find_spec("pietto._native") is None
        return
    build = _dispatch._native()
    assert build is not None
    extension, routes = build
    file = extension.__file__
    assert file is not None
    # The loaded extension and the implementation marker are the RECORD's files.
    assert Path(file).resolve().parent == PACKAGE
    assert native == sorted(("pietto/_native.marker", "pietto/" + Path(file).name))
    assert routes == frozenset() and extension.routes() == []


def test_an_extension_that_cannot_load_refuses_and_nothing_falls_back(tmp_path):
    extension = "_native" + EXTENSION_SUFFIXES[0]
    # The copy itself answers as a pure install.
    site = _copy(tmp_path / "clean")
    assert _answers(site)[:2] == ["answered python", "answered False"]
    refused = ["refused PIETTO_NATIVE_IMPORT"] * 3
    # A recorded extension that is no loadable module.
    site = _copy(tmp_path / "recorded", extension)
    (site / "pietto" / extension).write_bytes(b"not native")
    assert _answers(site) == refused
    # Only the marker recorded, no extension at all.
    site = _copy(tmp_path / "marker", "_native.marker")
    (site / "pietto/_native.marker").write_text("0" * 64, encoding="ascii")
    assert _answers(site) == refused
    # An extension present but not recorded.
    site = _copy(tmp_path / "present")
    (site / "pietto" / extension).write_bytes(b"not native")
    assert _answers(site) == refused


def test_an_extension_with_a_second_owner_refuses(tmp_path):
    if _dispatch.implementation() == "python":
        assert _dispatch._native() is None
        return
    build = _dispatch._native()
    assert build is not None and build[0].__file__ is not None
    extension = Path(build[0].__file__).name
    site = tmp_path / "site"
    shutil.copytree(
        PACKAGE, site / "pietto", ignore=shutil.ignore_patterns("__pycache__")
    )
    (info,) = PACKAGE.parent.glob("pietto-*.dist-info")
    shutil.copytree(info, site / info.name)
    assert _answers(site)[:2] == ["answered native", "answered False"]
    other = site / "pietto-9.9.9.dist-info"
    other.mkdir()
    (other / "METADATA").write_text(
        "Metadata-Version: 2.4\nName: pietto\nVersion: 9.9.9\n", encoding="utf-8"
    )
    (other / "RECORD").write_text(f"pietto/{extension},,\n", encoding="utf-8")
    assert _answers(site) == ["refused PIETTO_NATIVE_OWNER"] * 3


PANIC = """import threading
from pietto import _dispatch
native = _dispatch._native()[0]
def panic():
    try:
        native._panic_witness()
    except BaseException as error:
        print(type(error).__name__, error, flush=True)
panic()
thread = threading.Thread(target=panic)
thread.start()
thread.join()
"""


def test_a_panic_in_the_extension_leaves_fd_2_clean():
    if _dispatch.implementation() == "python":
        assert _dispatch._native() is None
        return
    for backtrace in ("0", "full"):
        done = subprocess.run(
            [sys.executable, "-I", "-B", "-c", PANIC],
            capture_output=True,
            env={**os.environ, "RUST_BACKTRACE": backtrace},
            check=True,
        )
        assert done.stderr == b""
        assert (
            done.stdout.decode().splitlines()
            == ["PanicException pietto-native panic witness"] * 2
        )
