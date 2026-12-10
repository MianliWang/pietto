from __future__ import annotations

from dataclasses import FrozenInstanceError

import pytest

from pietto.ast_nodes import Script
from pietto.parser_api import parse_source
from pietto.semantic import CheckMode, analyze


def test_semantic_result_and_model_are_frozen() -> None:
    result = analyze(_parse(""))

    with pytest.raises(FrozenInstanceError):
        result.model.mode = CheckMode.LOOSE  # type: ignore[misc]
    with pytest.raises(FrozenInstanceError):
        result.diagnostics = ()  # type: ignore[misc]


def _parse(source: str) -> Script:
    result = parse_source(source)
    assert result.diagnostics == ()
    assert result.ast is not None
    return result.ast
