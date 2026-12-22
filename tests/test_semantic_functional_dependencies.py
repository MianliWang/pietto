"""Value functional dependencies are internal to project analysis. Users see
them where an aggregate reads the rows of a JOIN: each earlier row is read once
only when the `on` equalities determine a key of the joined relation, so a
whole key, both fields of a composite key and no other field set admit the
aggregate, and PIE-S2333 refuses the rest."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_project_check import _check


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase62-slice5-strict-lax-value-fd-basis-compact-indexes-targeted-closure-v1.md"
)
SPEC_HEADINGS = (
    "Answer And Exact Owner",
    "Starting Authority",
    "Frozen Reader And Changed-path Closure",
    "Strict And Lax Value-FD Semantics",
    "Direct Candidate-key Derivation",
    "Exact FD Identity And Provenance",
    "Exact Field Universes",
    "Compact Compiled Indexes",
    "Targeted Strict Closure",
    "Lax Query Boundary",
    "Determination Results And Proof Witnesses",
    "Completeness Ordering And Isolation",
    "Compatibility And Production Delta",
    "Focused Assurance",
    "Slice 6 Handoff",
    "Review And Repair Accounting",
    "Gate Lifecycle And Publication",
)


def _project_files() -> dict[str, str]:
    return {
        "a.pietto": (
            "shape Row:\n"
            "    a: Int\n"
            "    b: Int\n"
            "    c: Int | None\n"
            "    d: Int\n"
            "    a_key = unique(a)\n"
            "    a_key_again = unique(a)\n"
            "    b_key = unique(b)\n"
            "    c_key = unique(c)\n"
            'source left_rows: Row = postgres.table("left_rows")\n'
            'source right_rows: Row = postgres.table("right_rows")\n'
            "shape Singleton:\n"
            "    only: Int\n"
            "    only_key = unique(only)\n"
            'source singleton_rows: Singleton = postgres.table("singleton")\n'
            "shape Unkeyed:\n"
            "    plain: Int\n"
            'source unkeyed_rows: Unkeyed = postgres.table("unkeyed")\n'
            "shape Composite:\n"
            "    x: Int\n"
            "    y: Int\n"
            "    z: Int\n"
            "    xy_key = unique(x, y)\n"
            'source composite_rows: Composite = postgres.table("composite")\n'
            "shape Broken:\n"
            "    broken: MissingType\n"
            "    broken_key = unique(broken)\n"
            'source broken_rows: Broken = postgres.table("broken")\n'
            "table projected_rows:\n"
            "    from left_rows\n"
            "    select:\n"
            "        a\n"
            "        b\n"
        ),
    }


_ON = {
    "strict_key": ("right_rows", "left_rows.b == r.a"),
    "other_strict_key": ("right_rows", "left_rows.a == r.b"),
    "nullable_key": ("right_rows", "left_rows.c == r.c"),
    "no_key": ("right_rows", "left_rows.a == r.d"),
    "composite_part": ("composite_rows", "left_rows.a == r.x"),
    "composite_whole": ("composite_rows", "left_rows.a == r.x and left_rows.b == r.y"),
    "unkeyed": ("unkeyed_rows", "left_rows.a == r.plain"),
}


def _joined(case: str) -> dict[str, str]:
    right, on = _ON[case]
    return {
        "a.pietto": _project_files()["a.pietto"]
        + f"query q:\n    from left_rows\n    let r = {right}\n    inner join r on {on}\n"
        "    group by left_rows.d\n    select:\n        d = left_rows.d\n"
        "        n = count(left_rows.a)\n"
    }


_BROKEN = ("PIE-S2002", "a.pietto", 26, 13, "Unknown type: MissingType")
_REPEATED = (
    "PIE-S2333",
    "a.pietto",
    34,
    1,
    "Project relation semantic completion is unavailable: q (an aggregate may "
    "read rows repeated by JOIN r; match a unique key of r in `on`, use `any(...)` "
    "for an input that only filters rows, or aggregate in a separate query first; two-level route: group a first query by a unique key of each input the aggregate reads and by every other field that query selects, select an aggregate such as `count()` in it too, then aggregate in a second query that reads `from` it)",
)
_EXPECTED = {
    case: [_BROKEN, _REPEATED]
    if case in ("no_key", "composite_part", "unkeyed")
    else [_BROKEN]
    for case in _ON
}


@pytest.mark.parametrize("case", tuple(_ON))
def test_an_aggregate_reads_each_earlier_row_once_only_through_a_whole_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], case: str
) -> None:
    assert _check(tmp_path, capsys, _joined(case)) == _EXPECTED[case]


def test_contract_locks_fd_semantics_indexes_closure_non_goals_and_handoff() -> None:
    document = SPEC.read_text(encoding="utf-8")
    assert (
        tuple(
            line.removeprefix("## ")
            for line in document.splitlines()
            if line.startswith("## ")
        )
        == SPEC_HEADINGS
    )
    normalized = " ".join(document.split())
    for evidence in (
        "b38247f6d115e1cbcf24b47b4d60322fa68e0fa4",
        "11f0b216e4a7273bd2fef6f8a8357443ecb6923e",
        "33477493108",
        "A3/M6/D0",
        "strict FD != lax FD",
        "lax FD is not generally transitive",
        "K -> (U - K)",
        "origin = DERIVED_THEOREM trust = TRUSTED enforcement = MODEL_CONTRACT",
        "bit position != semantic identity",
        "STRICT closure only",
        "indexed worklist",
        "NOT_PROVEN != DISPROVEN",
        "proof witness != semantic identity",
        "Slice-4 candidate frontier remains authoritative",
        "PHASE33_WHOLE_SOURCE_SUBSTRING_READER_CONFUSES_INTERNAL_IDENTIFIER_SUBSTRING_WITH_FORBIDDEN_PROJECT_COMPILATION_CAPABILITY",
        "Slice 5 repair batches used cumulatively: 2",
        "maximum cumulative validator accounting: 2/2",
        "Value FD kernel != GrainDependency kernel",
        "Phase 62 Slice 6 — Factorized Intrinsic Grain Basis, Grain Dependencies, Optional Factors, And GLOBAL Grain",
        "Add Phase 62 value functional dependencies",
        "PASS — PHASE62_SLICE5_STRICT_LAX_VALUE_FD_BASIS_COMPACT_INDEXES_TARGETED_CLOSURE_END_TO_END",
    ):
        assert evidence in normalized
