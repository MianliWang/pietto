"""The CLI outcomes of the sources the retired IR tests compiled that no corpus cell runs.

Each line of ``fixtures/ir/outcome_vectors.jsonl`` is one source with the exit code, stdout and
stderr that Pietto 0.2.3 gave for ``check`` and ``emit-sql`` on it (and ``check --project``
over ``pietto.toml`` plus ``main.pietto`` when a project test compiled it), run from the
source's directory. ``nodes`` names the tests that compiled it before the Python
implementation left the tree.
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
def test_cli_outcomes_equal_the_reference_release(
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
