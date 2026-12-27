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
    41,
    13,
    "An aggregate may "
    "read rows repeated by JOIN r; match a unique key of r in `on`, use `any(...)` "
    "for an input that only filters rows, or aggregate in a separate query first; two-level route: group a first query by a unique key of each input the aggregate reads and by every other field that query selects, select an aggregate such as `count()` in it too, then aggregate in a second query that reads `from` it; to add a value once for each joined row instead, select `lines = count()` in that first query and sum the value times `lines`",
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


_KEYED = (
    "shape Row:\n    id: Int\n    code: Int\n    b: Int\n    v: Int\n"
    "    surrogate = unique(id)\n    natural = unique(code)\n"
    + "".join(f'source t{n}: Row = postgres.table("t{n}")\n' for n in range(4))
    + "table one:\n    from t1\n    where t1.id == 1\n    select:\n        v\n"
)
_NATURAL = (
    "table j:\n    from t0\n    inner join t1 on t0.b == t1.id\n"
    "    inner join t2 on t0.v == t2.v\n"
    "    select:\n        k = t0.code\n        x = t1.v\n        z = t2.id\n"
)
_ONE_ROW = (
    "table j:\n    from t0\n    cross join one\n"
    "    select:\n        k = t0.id\n        x = one.v\n        z = t0.b\n"
)
# Seven JOINs on no key give 256 keys, the eighth reads `t1` through a field that
# `j` drops, and the last ends every key.
_MANY = (
    "table j:\n    from t0\n"
    + "".join(f"    let m{n} = t0\n" for n in range(8))
    + "".join(f"    inner join m{n} on t0.v == m{n}.v\n" for n in range(7))
    + "    inner join t1 on m0.b == t1.id\n    inner join m7 on t0.v == m7.v\n"
    "    select:\n        k = t0.code\n        x = t1.v\n        z = m7.id\n"
    + "".join(f"        k{n} = m{n}.code\n" for n in range(7))
)


# A unique key says nothing of rows with a None; the key of a GROUP BY holds for None too.
_GROUPED = (
    "shape Loose:\n    b: Int\n    v: Int | None\n"
    'source loose: Loose = postgres.table("loose")\n'
    "table g:\n    from loose\n    group by loose.v\n"
    "    select:\n        v = loose.v\n        n = sum(loose.b)\n"
    "table j:\n    from g\n    inner join t2 on g.n == t2.v\n"
    "    select:\n        k = g.v\n        x = g.n\n        z = t2.id\n"
)


# A relation without the field in between still knows what a key leads to: the
# natural key to the row, the row to `t1`. So does a LEFT JOIN that adds a None
# to a one-row relation.
@pytest.mark.parametrize(
    ("relation", "read", "names"),
    [
        (_NATURAL, "from j\n    inner join t3 on j.z == t3.id", "k"),
        (
            _NATURAL.replace("inner join t1", "left join t1"),
            "from j\n    inner join t3 on j.z == t3.id",
            "k",
        ),
        (_ONE_ROW, "from t3\n    left join j on t3.b == j.k", "k"),
        (_ONE_ROW, "from t3\n    left join j on t3.id == j.k", "k"),
        (
            _MANY,
            "from j\n    inner join t3 on j.z == t3.id",
            "k k0 k1 k2 k3 k4 k5 k6",
        ),
        (_GROUPED, "from j\n    inner join t3 on j.z == t3.v", "k"),
    ],
    ids=(
        "natural",
        "natural_left",
        "one_row",
        "one_row_by_key",
        "many_keys",
        "group_key_may_be_none",
    ),
)
def test_a_key_determines_what_it_led_to_through_a_dropped_field(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    relation: str,
    read: str,
    names: str,
) -> None:
    select = "".join(f"        {name} = j.{name}\n" for name in names.split())
    query = f"query q:\n    {read}\n    select distinct:\n{select}    order by j."
    text = _KEYED + relation + query
    assert _check(tmp_path, capsys, {"a.pietto": text + "x\n"}) == []
    if relation is not _ONE_ROW:
        (tmp_path / "other").mkdir()
        found = _check(tmp_path / "other", capsys, {"a.pietto": text + "z\n"})
        assert [item[0] for item in found] == ["PIE-S2340"]


# Six JOINs on no key give 128 keys of fields that may be None. The `on` of `q` shows
# that no code is None, so the key of all codes holds. The other keys lead it to every
# field, but only for rows without a None: it must state its own dependency.
@pytest.mark.parametrize("shown", (7, 6))
def test_a_key_that_is_never_none_does_not_rely_on_keys_that_may_be(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], shown: int
) -> None:
    rows = ["t0", *(f"m{n}" for n in range(6))]
    text = (
        _KEYED.replace("id: Int\n    code: Int", "id: Int | None\n    code: Int | None")
        + "table j:\n    from t0\n"
        + "".join(f"    let {row} = t0\n" for row in rows[1:])
        + "".join(f"    inner join {row} on t0.b == {row}.b\n" for row in rows[1:])
        + "    select:\n        x = t0.v\n        z = t0.b\n"
        + "".join(
            f"        k{n} = {row}.code\n        i{n} = {row}.id\n"
            for n, row in enumerate(rows)
        )
        + "query q:\n    from j\n    inner join t1 on j.z == t1.id"
        + "".join(f" and j.k{n} == t1.b" for n in range(shown))
        + "\n    select distinct:\n"
        + "".join(f"        k{n} = j.k{n}\n" for n in range(7))
        + "    order by j.x\n"
    )
    found = _check(tmp_path, capsys, {"a.pietto": text})
    assert [item[0] for item in found] == ([] if shown == 7 else ["PIE-S2340"])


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
