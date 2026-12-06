"""Pin a test that observes Python's implementation of a routed entry to Python.

Fault injection, spies and patches below `pietto._dispatch` reach only Python's
code. On a native install such a test pins every key the build claims to Python
(`_dispatch._PYTHON_ONLY`), so its assertion still observes the code it patches;
on a pure install nothing changes.
"""

from __future__ import annotations

import pytest

from pietto import _dispatch


def python_route(monkeypatch: pytest.MonkeyPatch) -> None:
    """Run every claimed route key on Python for the rest of the test."""
    native = _dispatch._native()
    if native is not None:
        monkeypatch.setattr(_dispatch, "_PYTHON_ONLY", native[1])
