from __future__ import annotations

import importlib
import os
from pathlib import Path
import subprocess
import sys
import types

import pietto


REPO_ROOT = Path(__file__).resolve().parents[1]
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
