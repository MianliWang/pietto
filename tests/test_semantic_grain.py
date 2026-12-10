"""Intrinsic grain is internal to project analysis. Users see it through
`check --project`: grouped, GLOBAL and plain queries check beside a source of
an unknown type and a query grouped by a missing field, and the closure over
grain factors writes the PIE-S2333 cause that `test_semantic_join_fanout`
reads."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_project_check import _check


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase62-slice6-factorized-intrinsic-grain-basis-dependencies-optional-factors-global-grain-v1.md"
)
SPEC_HEADINGS = (
    "Answer And Exact Owner",
    "Starting Authority",
    "Frozen Reader And Changed-path Closure",
    "Grain States And Origin Boundaries",
    "Source-domain Identity And Witness",
    "Grouped And GLOBAL Authority",
    "GrainBasis And Domain Factors",
    "Typed Grain-dependency Kernel",
    "Optional-factor Readiness",
    "Phase-61 Local-grain Separation",
    "Completeness And Non-concrete Isolation",
    "Compatibility And Production Delta",
    "Focused Assurance",
    "Slice 7 Handoff",
    "Review And Repair Accounting",
    "Gate Lifecycle And Publication",
)


def _source() -> str:
    return """shape Row:
    id: Int
    category: Text | None
    amount: Int | None
    id_key = unique(id)
source rows_one: Row = postgres.table("rows_one")
source rows_two: Row = postgres.table("rows_two")
shape NoKey:
    plain: Int | None
source unkeyed_rows: NoKey = postgres.table("unkeyed")
shape Broken:
    broken: MissingType
source broken_rows: Broken = postgres.table("broken")
query grouped_one:
    from rows_one
    group by:
        category
    select:
        category
        total = sum(amount)
query grouped_two:
    from rows_one
    group by:
        category
    select:
        category
        total = sum(amount)
query global_total:
    from rows_one
    select:
        total = sum(amount)
query plain_projection:
    from rows_one
    select:
        id
query filtered_limited:
    from rows_one
    where id > 0
    select:
        id
    order by:
        id
    limit 1
query broken_group:
    from rows_one
    group by:
        missing
    select:
        missing
"""


_EXPECTED = [
    ("PIE-S2002", "main.pietto", 12, 13, "Unknown type: MissingType"),
    ("PIE-S2102", "main.pietto", 47, 9, "Unknown field: missing"),
]


def test_unknown_sources_and_group_keys_leave_the_other_queries_checked(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert _check(tmp_path, capsys, {"main.pietto": _source()}) == _EXPECTED


def test_contract_locks_grain_origins_dependencies_non_goals_and_handoff() -> None:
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
        "d33a3e81d3405b95879becf6bcccebb433ea298f",
        "e4ab46583b1dc9f6aa2649f67bd073d99f1e027d",
        "33488399817",
        "A3/M5/D0",
        "intrinsic grain != visible key fields != Value FD != row uniqueness != cardinality",
        "UNKNOWN != GLOBAL",
        "CONFLICT != UNKNOWN",
        "absence of visible key != unknown intrinsic grain",
        "GLOBAL grain != empty candidate key != max-one-row != LIMIT 1",
        "FieldSet -> FieldSet != GrainFactorSet -> GrainFactorSet",
        "factor bit position != grain-factor identity",
        "intrinsic grain-domain factor != future factor-use occurrence",
        "existing LOCAL_GRAIN_EVIDENCE != intrinsic GrainBasis",
        "Phase 62 Slice 7 — Existing-Operator Key/FD/Grain Transfer And Grain Comparison",
        "Add Phase 62 intrinsic grain foundation",
        "PASS — PHASE62_SLICE6_FACTORIZED_INTRINSIC_GRAIN_BASIS_DEPENDENCIES_OPTIONAL_FACTORS_GLOBAL_GRAIN_END_TO_END",
    ):
        assert evidence in normalized
