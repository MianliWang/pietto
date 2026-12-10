"""Bounded table-function emission: exact PostgreSQL SQL and MySQL refusal.

A `generate_series` input is one generated CTE read by its body. Its call is
alone in that CTE's FROM, written schema-qualified with each fixed argument CAST
to `pg_catalog.int8`, so the one admitted overload is fixed by the SQL itself
and its binding is its alias and only column. The plan, emission and byte
verifiers re-derive the function identity, the three values and the row bound
from the authored call. MySQL has no such function in this phase.
"""

from __future__ import annotations

from dataclasses import replace
import json
from pathlib import Path
from typing import Any, cast

import pytest

import _pietto_sql_emission as probe
from pietto._project import project_sql_emission_values as valuing
from pietto._project import project_sql_plan_values as valuesplan
from pietto._project.project_sql_emission import serialize_project_sql_emission
from pietto._project.project_sql_emission_verification import (
    verify_row_bytes,
    verify_row_query,
)

PG_LHS = '"public"."phase66 lhs é"'


def _series(start: int, stop: int, step: int) -> str:
    return (
        "pg_catalog.generate_series("
        f"CAST({start} AS pg_catalog.int8), CAST({stop} AS pg_catalog.int8), "
        f'CAST({step} AS pg_catalog.int8)) AS "n"("n")'
    )


def _emit(tmp_path: Path, target: str, body: str, policy="preserve_literals"):
    item = probe.join_witness(target, body, policy=policy)
    checked, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    return checked, outcome, json.loads(serialize_project_sql_emission(outcome))


WHERE = (
    "query result:\n    from generate_series(1, 10, 2) as n\n    where n > 3\n"
    "    select:\n        m = n.n\n"
)
# The series on either side of a JOIN with a physical source.
LET_JOIN = (
    "query result:\n    let s:\n        from generate_series(1, 2, 1) as n\n"
    "        select:\n            n\n    from lhs\n    let t = s\n"
    "    inner join t on lhs.id == t.n\n    select:\n        a = lhs.id\n"
    "        b = t.n\n"
)
EXPECTED = {
    "top": (
        f'WITH "p0" ("c0") AS (SELECT "n"."n" FROM {_series(1, 3, 1)}) '
        'SELECT "s0"."c0" AS "n" FROM "p0" AS "s0"'
    ),
    "where": (
        f'WITH "p0" ("c0") AS (SELECT "n"."n" FROM {_series(1, 10, 2)}), '
        '"p1" ("c0") AS (SELECT "s0"."c0" AS "c0" FROM "p0" AS "s0" '
        'WHERE ("s0"."c0" > CAST(3 AS pg_catalog.int8))) '
        'SELECT "t1"."c0" AS "m" FROM "p1" AS "t1"'
    ),
    "let_descending": (
        f'WITH "p0" ("c0") AS (SELECT "n"."n" FROM {_series(3, 1, -1)}), '
        '"p1" ("c0") AS (SELECT "s0"."c0" AS "c0" FROM "p0" AS "s0") '
        'SELECT "s1"."c0" AS "n" FROM "p1" AS "s1"'
    ),
    "let_join": (
        f'WITH "p0" ("c0") AS (SELECT "n"."n" FROM {_series(1, 2, 1)}), '
        '"p1" ("c0") AS (SELECT "s0"."c0" AS "c0" FROM "p0" AS "s0"), '
        '"p2" ("c0", "c1", "c2") AS (SELECT "m0"."order.id" AS "c0", '
        '"m0"."key value" AS "c1", "m1"."c0" AS "c2" '
        f'FROM {PG_LHS} AS "m0" INNER JOIN "p1" AS "m1" '
        'ON ("m0"."order.id" = "m1"."c0")) '
        'SELECT "t0"."c0" AS "a", "t0"."c2" AS "b" FROM "p2" AS "t0"'
    ),
    "left_join": (
        f'WITH "p0" ("c0") AS (SELECT "n"."n" FROM {_series(1, 2, 1)}), '
        '"p1" ("c0", "c1", "c2") AS (SELECT "m0"."c0" AS "c0", '
        '"m1"."order.id" AS "c1", "m1"."key value" AS "c2" '
        f'FROM "p0" AS "m0" INNER JOIN {PG_LHS} AS "m1" '
        'ON ("m0"."c0" = "m1"."order.id")) '
        'SELECT "t0"."c0" AS "a", "t0"."c1" AS "b" FROM "p1" AS "t0"'
    ),
}


def _verified_plan(tmp_path: Path, monkeypatch, change=None):
    """Build and verify the WHERE witness, optionally through a forging builder."""
    if change is not None:
        original = valuesplan.build_body

        def forged(definition, ref, port):
            body, columns, outputs = original(definition, ref, port)
            return replace(body, **change(body)), columns, outputs

        monkeypatch.setattr(valuesplan, "build_body", forged)
    checked, _, _ = _emit(tmp_path, "postgres", WHERE)
    return checked


@pytest.mark.parametrize(
    "change",
    (
        # A different, equally valid series: its own arguments and row count.
        lambda body: {"arguments": (1, 12, 2), "row_count": 6},
        lambda body: {"arguments": (10, 1, -2), "row_count": 5},
        # The right values with an off-by-one bound or another overload.
        lambda body: {"row_count": body.row_count + 1},
        lambda body: {
            "function": body.function.replace("int8", "int4"),
        },
        lambda body: {"function": None, "arguments": (), "row_count": None},
    ),
)
def test_the_plan_verifier_rederives_the_call(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, change
) -> None:
    # The unforged witness verifies in test_a_series_emits_exact_qualified_postgres_sql.
    assert not _verified_plan(tmp_path, monkeypatch, change).verified


_BUILD_UNIT = valuing.build_values_unit


def _blockers(document: dict) -> list[tuple[str, dict, Any]]:
    return [
        (b["code"], b["subject"], b["location"]) for b in document.get("blockers", ())
    ]


def _forged_unit(tmp_path: Path, monkeypatch, body: str, change) -> dict:
    """Emit `body` with each zero-input unit the builder makes passed through
    `change`, so the changed unit is the one rendered, required and verified."""

    def forged(*arguments, **keywords):
        unit, problem = _BUILD_UNIT(*arguments, **keywords)
        return (None if unit is None else replace(unit, **change(unit))), problem

    monkeypatch.setattr(valuing, "build_values_unit", forged)
    _, _, document = _emit(tmp_path, "postgres", body)
    return document


CORRESPONDENCE = [
    (
        "PIE-B1008",
        {
            "detail": "plan_ast_correspondence",
            "reference": {"kind": "selected_plan", "position": 0},
        },
        None,
    )
]


def test_the_emission_verifier_rejects_a_series_unit_the_builder_changed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Each change is rendered and required consistently, so only the unit's
    independent re-derivation from the plan and the authored call refuses it;
    the unchanged control through the same builder verifies."""
    control = _forged_unit(tmp_path / "control", monkeypatch, LET_JOIN, lambda u: {})
    assert (control["status"], control["sql"]) == ("VERIFIED", EXPECTED["let_join"])
    for position, change in enumerate(
        (
            # Another valid series, a different start, another overload, alias
            # or column type, and no function at all.
            lambda u: {"arguments": (1, 3, 1)},
            lambda u: {"arguments": (2, 1, 1)},
            lambda u: {"function": u.function.replace("int8", "int4")},
            lambda u: {"scope": replace(u.scope, name="m")},
            lambda u: {"function": None, "arguments": ()},
            lambda u: {"columns": (replace(u.columns[0], physical="pg_int4"),)},
        )
    ):
        document = _forged_unit(tmp_path / str(position), monkeypatch, LET_JOIN, change)
        assert (document["status"], _blockers(document)) == (
            "BLOCKED",
            CORRESPONDENCE,
        ), position


LET_VALUES = (
    "query result:\n    let seed:\n        values(id: Int):\n"
    "            7\n            8\n            9\n    from seed\n    select:\n"
    "        id\n"
)


def test_a_values_unit_cannot_pass_as_a_series(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """One non-null Int column of three rows has a series' node count, so only
    the VALUES unit's own function fields tell the two apart."""
    control = _forged_unit(tmp_path / "control", monkeypatch, LET_VALUES, lambda u: {})
    assert control["status"] == "VERIFIED"
    assert "generate_series" not in control["sql"] and "VALUES" in control["sql"]
    for position, change in enumerate(
        (
            lambda u: {"function": valuing.SERIES_IDENTITY, "arguments": (1, 1000, 1)},
            lambda u: {"function": valuing.SERIES_IDENTITY},
            lambda u: {"arguments": (7, 9, 1)},
        )
    ):
        document = _forged_unit(
            tmp_path / str(position), monkeypatch, LET_VALUES, change
        )
        assert (document["status"], _blockers(document)) == (
            "BLOCKED",
            CORRESPONDENCE,
        ), position


def test_the_byte_verifier_rederives_every_series_token(tmp_path: Path) -> None:
    _, outcome, document = _emit(tmp_path, "postgres", LET_JOIN)
    assert document["status"] == "VERIFIED"
    artifact = cast(Any, outcome.artifact)
    query = artifact.ast
    assert verify_row_query(artifact.request, query)
    assert verify_row_bytes(query, artifact.rendered)
    for old, new in (
        (b"CAST(2 AS", b"CAST(3 AS"),
        (b"pg_catalog.generate_series", b"generate_series"),
        (b'CAST(1 AS pg_catalog.int8)) AS "n"', b'CAST(1 AS pg_catalog.int4)) AS "n"'),
        (b'AS "n"("n")', b'AS "n"("m")'),
    ):
        tampered = replace(
            artifact.rendered, sql=artifact.rendered.sql.replace(old, new, 1)
        )
        assert tampered.sql != artifact.rendered.sql
        assert not verify_row_bytes(query, tampered)
