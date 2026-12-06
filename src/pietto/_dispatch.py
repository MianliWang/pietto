"""Which implementation runs a route key: the installed artifact decides (r19 2.2).

A native wheel records `pietto/_native.*` in its RECORD and the extension carries
the build-time route table. A claimed key runs native, `api.lsp` only for a stdin
that reads descriptor 0 (PL.144 (9)). A recorded or present extension that fails
to import, or that is not the recorded file, refuses every call; nothing falls
back to Python and no environment variable selects anything.
"""

import csv
from functools import cache
from importlib import import_module
from importlib.metadata import distributions
from importlib.util import find_spec
from pathlib import Path

from pietto._project.project_compiled_loading import owner_versions

__all__: tuple[str, ...] = ()

# Private A/B hook: only the conformance harness sets it, in a native process.
_PYTHON_ONLY: frozenset = frozenset()
# Activity witness: a list while a test records (key, implementation) per call.
_TRACE: list | None = None


class NativeRefusal(RuntimeError):
    """This is a native install whose extension cannot be used."""


def _recorded() -> bool:
    package = Path(__file__).resolve().parent
    for dist in distributions(name="pietto"):
        # Not `dist.files`: it skips missing files, and a missing extension must count.
        for row in csv.reader((dist.read_text("RECORD") or "").splitlines()):
            path = Path(str(dist.locate_file(row[0]))) if row else None
            if (
                path
                and path.name.startswith("_native.")
                and path.parent.resolve() == package
            ):
                return True
    return False


@cache
def _native():
    recorded = _recorded()
    if not recorded and find_spec("pietto._native") is None:
        return None
    try:
        native = import_module("pietto._native")
    except ImportError as error:
        raise NativeRefusal("PIETTO_NATIVE_IMPORT") from error
    if recorded and len(owner_versions("pietto", native)) != 1:
        raise NativeRefusal("PIETTO_NATIVE_OWNER")
    return native, frozenset(native.routes())


def implementation() -> str:
    return "python" if _native() is None else "native"


def claimed(key: str) -> bool:
    """Whether `key` runs native in this process."""
    native = _native()
    hit = native is not None and key in native[1] and key not in _PYTHON_ONLY
    if _TRACE is not None:
        _TRACE.append((key, "native" if hit else "python"))
    return hit


def native():
    """The extension module; call it only for a key that `claimed` returned true for."""
    build = _native()
    assert build is not None
    return build[0]


def witness_failures() -> list:
    """Recorded calls of keys this build claims that still ran Python."""
    native = _native()
    routes = native[1] if native else frozenset()
    return [key for key, ran in _TRACE or () if ran == "python" and key in routes]
