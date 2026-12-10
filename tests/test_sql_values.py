"""Typed VALUES emission: exact dialect SQL, declared types and target refusal.

A VALUES body is one generated unit. Every cell, NULL included, is CAST to its
column's declared type and every column alias is written by the SQL itself, so
no name or type is left to the database. A statement that reads no physical
relation is refused on MySQL before any connection.
"""

from __future__ import annotations

from dataclasses import replace
import json
from pathlib import Path
from typing import Any, cast


import _pietto_sql_emission as probe
from pietto._project import project_sql_emission_values as valuing
from pietto._project.project_sql_emission import serialize_project_sql_emission
from pietto._project.project_sql_emission_verification import (
    verify_row_bytes,
    verify_row_query,
)


def _emit(tmp_path: Path, target: str, body: str, policy="preserve_literals"):
    item = probe.join_witness(target, body, policy=policy)
    checked, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    return outcome, json.loads(serialize_project_sql_emission(outcome))


LET_JOIN = (
    "query result:\n    let seed:\n"
    "        values(rid: Int, label: Text | None):\n"
    '            1, "a"\n            2, None\n'
    "    from lhs\n    let s = seed\n    inner join s on lhs.id == s.rid\n"
    "    select:\n        a = lhs.id\n        b = s.label\n"
)


def test_the_independent_checks_reject_a_changed_values_unit(tmp_path: Path) -> None:
    outcome, document = _emit(tmp_path, "postgres", LET_JOIN)
    assert document["status"] == "VERIFIED"
    artifact = cast(Any, outcome.artifact)
    query = artifact.ast
    (unit,) = (u for u in query.units if type(u) is valuing.ValuesBody)
    assert verify_row_query(artifact.request, query)
    assert verify_row_bytes(query, artifact.rendered)
    changed_rows = replace(unit, rows=((1, "a"), (3, None)))
    changed_type = replace(
        unit, columns=(replace(unit.columns[0], physical="pg_int4"), unit.columns[1])
    )
    for changed in (changed_rows, changed_type):
        units = tuple(changed if u is unit else u for u in query.units)
        swapped = replace(query, units=units)
        assert not verify_row_query(artifact.request, swapped)
    tampered = replace(
        artifact.rendered,
        sql=artifact.rendered.sql.replace(b"CAST(2 AS", b"CAST(3 AS"),
    )
    assert not verify_row_bytes(query, tampered)
