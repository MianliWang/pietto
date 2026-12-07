"""Pin a test that observes Python's implementation of a routed entry to Python.

Fault injection, spies and patches below `pietto._dispatch` reach only Python's
code. On a native install such a test pins every key the build claims to Python
(`_dispatch._PYTHON_ONLY`), so its assertion still observes the code it patches;
on a pure install nothing changes.
"""

from __future__ import annotations

from importlib import import_module

from _pytest.fixtures import FixtureFunctionDefinition
import pytest

from pietto import _dispatch


def python_route(monkeypatch: pytest.MonkeyPatch) -> None:
    """Run every claimed route key on Python for the rest of the test."""
    native = _dispatch._native()
    if native is None:
        return
    monkeypatch.setattr(_dispatch, "_PYTHON_ONLY", native[1])
    # A claimed api.execution names the extension's classes; Python's route makes
    # Python's objects, so the public names are Python's classes meanwhile.
    from pietto import execution

    owners = {**execution._COMPILER_OWNERS, **execution._SAVED_RESULT_OWNERS}
    for name in getattr(execution, "_NATIVE_CLASSES", ()):
        python = getattr(import_module(f"pietto.execution.{owners[name]}"), name)
        monkeypatch.setitem(vars(execution), name, python)


def on_python(build, *arguments, **keywords):
    """`build(...)` with every claimed route key on Python: what a test pinned
    to Python's route takes from a fixture or helper (a module fixture's twin
    passes the fixture: its function runs)."""
    if isinstance(build, FixtureFunctionDefinition):
        # pytest keeps the fixture's function as `__wrapped__`
        # (functools.update_wrapper) but does not declare the attribute.
        build = getattr(build, "__wrapped__")
    with pytest.MonkeyPatch.context() as patch:
        python_route(patch)
        return build(*arguments, **keywords)
