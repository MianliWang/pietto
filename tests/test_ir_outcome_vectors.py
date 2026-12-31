"""Reviewed CLI outcomes for sources from the retired IR tests outside the corpus.

The vectors start from Pietto 0.2.3. They include accepted numeric min/max
row expressions, an Int literal beside a Decimal in a sum, PostgreSQL's
widening of narrow integer operands, the optimizer hint of every MySQL
statement, the form of a Float sum, avg, min and max, a conditional around an
aggregate, what a refused `count` takes, the operand that the test in a hint
stands for, the project warning of a window that no target emits, and a set
operation of a single file.
Each run specifies the arguments, exit code, stdout and stderr. Project runs
use the manifest below. The original test names record source provenance.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

from pietto import cli

VECTORS = Path(__file__).resolve().parent / "fixtures" / "ir" / "outcome_vectors.jsonl"
TOML = 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'


def _vectors() -> list[dict[str, Any]]:
    with VECTORS.open(encoding="utf-8") as handle:
        return [json.loads(line) for line in handle]


@pytest.mark.parametrize(
    "vector", [pytest.param(v, id=v["sha256"][:16]) for v in _vectors()]
)
def test_cli_outcomes_match_reviewed_vectors(
    vector: dict[str, Any],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    (tmp_path / "main.pietto").write_text(
        vector["source"], encoding="utf-8", newline=""
    )
    monkeypatch.chdir(tmp_path)
    for argv, code, out, err in vector["runs"]:
        if "--project" in argv:
            (tmp_path / "pietto.toml").write_text(TOML, encoding="utf-8")
        assert cli.main(list(argv)) == code, argv
        captured = capsys.readouterr()
        assert (captured.out, captured.err) == (out, err), argv
