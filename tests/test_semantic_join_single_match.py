"""Explicit private single-match requests over real completed Project roots."""

from pathlib import Path

import pytest


from _pietto_project_join import (
    BASE,
)
from _pietto_project_check import _check


def test_default_authored_compilation_has_no_implicit_single_match(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # An authored `any(...)` asks for no single match: no PIE-S2337 warning.
    assert (
        _check(
            tmp_path,
            capsys,
            {
                "main.pietto": BASE + "query result:\n    from lhs\n    let r = rhs\n"
                "    where any(True for r in r)\n    select:\n        id = lhs.id\n"
            },
        )
        == []
    )
