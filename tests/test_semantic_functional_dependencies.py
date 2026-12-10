"""Value functional dependencies are internal to project analysis. Users see
them where an aggregate reads the rows of a JOIN: each earlier row is read once
only when the `on` equalities determine a key of the joined relation, so a
whole key, both fields of a composite key and no other field set admit the
aggregate, and PIE-S2333 refuses the rest."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_project_check import _check
from pietto._project import check as project_check
from pietto._project import project_row_keys as row_keys
from pietto._project import project_value_fds as value_fds
from pietto._project.model import (
    ProjectSemanticResult,
    build_empty_project_semantic_result,
)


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
    "for an input that only filters rows, or aggregate in a separate query first)",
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


def _semantic_project(
    root: Path,
    files: dict[str, str] | None = None,
) -> ProjectSemanticResult:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in (files or _project_files()).items():
        (root / relative).write_text(source, encoding="utf-8")
    parsed = project_check.check_project_parse_only(root)
    assert parsed.ok
    return build_empty_project_semantic_result(parsed)


def _facts(
    root: Path,
    files: dict[str, str] | None = None,
) -> tuple[row_keys.ProjectRowKeySet, value_fds.ProjectValueFDBasisSet]:
    keys = row_keys.build_project_row_keys(_semantic_project(root, files))
    return keys, value_fds.build_project_value_fds(keys)


def _basis(
    result: value_fds.ProjectValueFDBasisSet,
    source_name: str,
) -> value_fds.ProjectValueFDBasis:
    bucket = tuple(
        basis
        for basis in result.bases
        if basis.universe.scope.owner.identity.declared_name == source_name
    )
    assert len(bucket) == 1
    return bucket[0]


def _field_set(
    universe: value_fds.ProjectValueFDFieldUniverse,
    *names: str,
) -> value_fds.ProjectValueFDFieldSet:
    return value_fds.ProjectValueFDFieldSet(
        universe=universe,
        fields=tuple(field for field in universe.fields if field.name in names),
    )


def _fact(
    basis: value_fds.ProjectValueFDBasis,
    determinant_name: str,
) -> value_fds.ProjectValueFDFact:
    return next(
        fact
        for fact in basis.facts
        if tuple(field.name for field in fact.identity.determinants)
        == (determinant_name,)
    )


def _fragment(
    basis: value_fds.ProjectValueFDBasis,
    determinant_name: str,
    *dependent_names: str,
) -> value_fds.ProjectValueFDFact:
    source = _fact(basis, determinant_name)
    return value_fds.ProjectValueFDFact(
        identity=value_fds.ProjectValueFDIdentity(
            scope=basis.universe.scope,
            determinants=source.identity.determinants,
            dependents=tuple(
                field
                for field in basis.universe.fields
                if field.name in dependent_names
            ),
            strength=source.identity.strength,
            premise=source.premise.identity,
        ),
        premise=source.premise,
        origin=row_keys.ProjectConstraintEvidenceOrigin.DERIVED_THEOREM,
        trust=row_keys.ProjectConstraintEvidenceTrust.TRUSTED,
        enforcement=row_keys.ProjectConstraintEnforcementPosture.MODEL_CONTRACT,
    )


def test_compiled_indexes_are_universe_local_and_support_arbitrary_width(
    tmp_path: Path,
) -> None:
    _keys, result = _facts(tmp_path / "ordinary")
    left = _basis(result, "left_rows")
    right = _basis(result, "right_rows")
    left_a = _field_set(left.universe, "a")
    right_a = _field_set(right.universe, "a")

    assert left_a.mask == right_a.mask == 1
    assert left_a.universe is not right_a.universe
    assert left.index.positions[left.universe.fields[-1]] == 3
    assert tuple(rule.fact for rule in left.index.strict_rules) == left.facts[:2]
    assert tuple(rule.fact for rule in left.index.lax_rules) == left.facts[2:]
    assert left.index.strict_incidents[0] == (0,)
    assert left.index.strict_incidents[1] == (1,)
    with pytest.raises(ValueError, match="exact field universe"):
        value_fds.strictly_determines(left.index, left_a, right_a)

    field_lines = "".join(f"    f{position}: Int\n" for position in range(70))
    wide_files = {
        "wide.pietto": (
            "shape Wide:\n"
            + field_lines
            + "    wide_key = unique(f0)\n"
            + 'source wide_rows: Wide = postgres.table("wide")\n'
        )
    }
    _wide_keys, wide_result = _facts(tmp_path / "wide", wide_files)
    wide = _basis(wide_result, "wide_rows")
    rule = wide.index.strict_rules[0]
    closure = value_fds.strict_value_fd_closure(
        wide.index,
        _field_set(wide.universe, "f0"),
    )
    assert len(wide.universe.fields) == 70
    assert rule.lhs_mask == 1
    assert rule.rhs_mask.bit_count() == 69
    assert rule.rhs_mask & (1 << 69)
    assert closure.fields.mask.bit_count() == 70
    assert closure.fields.fields[-1].name == "f69"


def test_determination_is_epistemic_and_witness_ties_follow_direct_rule_order(
    tmp_path: Path,
) -> None:
    _keys, result = _facts(tmp_path)
    left = _basis(result, "left_rows")
    first = _fragment(left, "a", "c")
    second = _fragment(left, "a", "b", "c")
    index = value_fds._compile_project_value_fd_index(
        left.universe,
        (first, second),
    )
    seed = _field_set(left.universe, "a")

    proven = value_fds.strictly_determines(
        index,
        seed,
        _field_set(left.universe, "b", "c"),
    )
    not_proven = value_fds.strictly_determines(
        index,
        seed,
        _field_set(left.universe, "d"),
    )
    assert proven.status is value_fds.ProjectValueFDDeterminationStatus.PROVEN
    assert not_proven.status is (value_fds.ProjectValueFDDeterminationStatus.NOT_PROVEN)
    assert tuple(step.fact for step in proven.closure.witness) == (first, second)
    assert tuple(
        tuple(field.name for field in step.derived_fields)
        for step in proven.closure.witness
    ) == (("c",), ("b",))
    assert len(proven.closure.witness) == 2
    assert tuple(value_fds.ProjectValueFDDeterminationStatus) == (
        value_fds.ProjectValueFDDeterminationStatus.PROVEN,
        value_fds.ProjectValueFDDeterminationStatus.NOT_PROVEN,
    )

    b_first = _fragment(left, "b", "c")
    a_second = _fragment(left, "a", "c")
    distinct_lhs = value_fds._compile_project_value_fd_index(
        left.universe,
        (b_first, a_second),
    )
    distinct_lhs_result = value_fds.strict_value_fd_closure(
        distinct_lhs,
        _field_set(left.universe, "a", "b"),
    )
    assert tuple(step.fact for step in distinct_lhs_result.witness) == (b_first,)

    with pytest.raises(ValueError, match="replay the exact fixed point"):
        value_fds.ProjectStrictClosureResult(
            seed=seed,
            fields=_field_set(left.universe, "a", "b"),
            witness=(),
        )
