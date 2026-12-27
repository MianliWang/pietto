"""The random programs for rules K, C and W, their compilations and the comparison.

The campaign of tests/_pietto_harness_needed_rows.py runs only explicitly, under
``engine-slot``, against an owned container of one engine. These tests open no
database: the programs compile with and without the rules, the default changes
some of each kind and refuses none, and the comparison tells its outcomes apart.
"""

from __future__ import annotations

from collections import Counter
from pathlib import Path
import random

import pytest

import _pietto_harness_needed_rows as needed

pytestmark = pytest.mark.ci_workload("general-runtime")

SEEDS = range(140, 280)


def test_a_seed_gives_one_program_and_one_database() -> None:
    for program in needed.PROGRAMS.values():
        assert program(7) == program(7) != program(8)
    drawn = [needed.rows(random.Random(3), unique) for unique in (False, True)]
    assert len(drawn[1]["p"]) == len({row[0] for row in drawn[1]["p"]})
    assert drawn[0]["f"] == drawn[1]["f"]


@pytest.mark.parametrize(
    ("dialect", "rule"), [("postgres", "k"), ("mysql", "k"), ("mysql", "w")]
)
def test_the_default_changes_some_programs_and_refuses_none(
    tmp_path: Path, dialect: str, rule: str
) -> None:
    seen: Counter[str] = Counter()
    for seed in SEEDS:
        for mode in ("file", "project"):
            found = needed.texts(tmp_path, seed, dialect, mode, rule)
            if found is not None:
                name = "C" if rule == "k" and seed % 4 == 3 else rule.upper()
                seen[f"{mode} {name} changed {found['off'] != found['v2']}"] += 1
    # The premises hold in some programs and fail in others.
    for mode in ("file", "project"):
        for name, least in (("K", 5), ("C", 2)) if rule == "k" else (("W", 5),):
            assert seen[f"{mode} {name} changed True"] >= least, seen
            assert seen[f"{mode} {name} changed False"] >= least, seen


def test_the_outcomes_of_a_comparison() -> None:
    assert needed.verdict(["a"], ["a"]) == "same"
    assert needed.verdict(["a"], []) == "OTHER ROWS"
    assert needed.verdict(["a"], ["failed: E"]) == "FAILS NOW"
    assert needed.verdict(["failed: E"], ["a"]) == "answers now"
    assert needed.verdict(["failed: E"], []) == "answers now"
    assert needed.verdict(["failed: E"], ["failed: F"]) == "same"
