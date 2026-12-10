from __future__ import annotations

import ast
import importlib
import os
from pathlib import Path
import subprocess
import sys
import types

import pietto


REPO_ROOT = Path(__file__).resolve().parents[1]
VECTOR_REL = "tests/_pietto_harness_package_vectors.py"
# The Python modules that ship around the extension (R-L5-2's glue list).
GLUE = (
    "pietto",
    "pietto.cli",
    "pietto.compiler",
    "pietto.parser_api",
    "pietto.sql",
    "pietto.interop",
    "pietto.execution",
)
_IMPORT_AUDIT = """
import importlib, sys
events = []
spawn = ("socket.", "subprocess.", "os.system", "os.exec", "os.posix_spawn", "os.spawn", "os.fork")
sys.addaudithook(lambda event, args: events.append(event) if event.startswith(spawn) else None)
for name in %r:
    importlib.import_module(name)
print(events)
"""


def test_the_package_exports_no_project_or_package_internals() -> None:
    for name in GLUE:
        importlib.import_module(name)
    exported = {
        name
        for name, value in vars(pietto).items()
        if not name.startswith("__") and not isinstance(value, types.ModuleType)
    }
    assert exported == set()
    assert not hasattr(importlib.import_module("pietto.sql"), "ProjectModuleExport")


def test_importing_the_package_opens_no_socket_and_starts_no_process(
    tmp_path: Path,
) -> None:
    environment = dict(os.environ)
    environment["PYTHONPATH"] = str(Path(pietto.__file__).resolve().parents[1])
    completed = subprocess.run(
        [sys.executable, "-c", _IMPORT_AUDIT % (GLUE,)],
        cwd=tmp_path,
        env=environment,
        capture_output=True,
        text=True,
        check=True,
    )
    assert completed.stdout == "[]\n"


def test_expected_accepted_bytes_are_frozen_literals() -> None:
    source = (REPO_ROOT / VECTOR_REL).read_text(encoding="utf-8")
    assert "evaluate_package_document" not in source
    tree = ast.parse(source)
    assignment = next(
        node
        for node in tree.body
        if isinstance(node, ast.AnnAssign)
        and isinstance(node.target, ast.Name)
        and node.target.id == "_EXPECTED_CANONICAL_BYTES_LITERAL"
    )
    assert isinstance(assignment.value, ast.Dict)
    assert len(assignment.value.keys) == 14
    assert all(isinstance(key, ast.Constant) for key in assignment.value.keys)
    assert all(isinstance(value, ast.Constant) for value in assignment.value.values)
