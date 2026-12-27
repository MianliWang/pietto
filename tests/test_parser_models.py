"""`model NAME:` blocks (Q15) and the `by` keys of a call: what the parser accepts and refuses,
and `pietto fmt`."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_semantic_models import MODELS
from pietto.cli import main
from pietto.parser_api import parse_source


def _refusals(source: str) -> list[tuple[str, int, int]]:
    return [
        (d.code, d.location.line, d.location.column)
        for d in parse_source(source).diagnostics
    ]


def test_models_parse_and_are_already_formatted(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = MODELS + "\nexport model customer, model orders, model lineitem\n"
    assert _refusals(source) == []
    path = tmp_path / "models.pietto"
    path.write_text(source, encoding="utf-8")
    assert main(["fmt", "--check", str(path)]) == 0, capsys.readouterr()


def test_fmt_writes_one_item_per_line(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "models.pietto"
    path.write_text(
        "model  t :\n  p=u   on  f( t,p )\n  s = m/total( m ,by a,b )\n",
        encoding="utf-8",
    )
    assert main(["fmt", "--write", str(path)]) == 0, capsys.readouterr()
    assert path.read_text(encoding="utf-8") == (
        "model t:\n    p = u on f(t, p)\n    s = m / total(m, by a, b)\n"
    )


@pytest.mark.parametrize(
    "source",
    [
        "model: Int = 3\n",
        "shape S:\n    model: Int\n",
        'from "a.pietto" import source model as m, source t as model\n',
        "query q:\n    from model\n    select:\n        model = f(model, by, by - 1, by (x))\n",
    ],
)
def test_model_and_by_stay_names(source: str) -> None:
    assert _refusals(source) == []


def test_a_second_by_is_refused_where_it_stands() -> None:
    source = "query q:\n    from t\n    select:\n        x = total(m, by a, by b)\n"
    assert _refusals(source) == [("PIE-P1000", 4, 28)]


@pytest.mark.parametrize(
    "source",
    ["model orders:\n", "model orders\n", "model orders:\n    x: Int = 1\n"],
)
def test_a_block_that_is_not_complete_is_refused(source: str) -> None:
    assert {code for code, _, _ in _refusals(source)} == {"PIE-P1000"}
