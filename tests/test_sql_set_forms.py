"""Six SET forms: positional types, operand-local boundaries, sharing and membership.

Every artifact below is produced by the installed emission path from an ordinary
authored project, mostly the very fixtures the target manifest submits. A verdict
is taken from the published status, the emitted bytes and the public document,
never from a production builder deciding that its own output is correct.
"""

from dataclasses import replace
import tempfile
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_emission as probe
from pietto._project import project_sql_emission_sets as setting
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
    verify_row_bytes,
    verify_row_query,
)

TARGETS = ("postgres", "mysql")
Q = {"postgres": '"', "mysql": "`"}


def emit(target, case, variant):
    item = probe.fixture(target, case, variant)
    with tempfile.TemporaryDirectory() as directory:
        _, outcome = probe.build_case(
            Path(directory) / "case", item["source"], item["contract"], item["policy"]
        )
    return outcome


def emit_source(target, body, *, policy="preserve_literals"):
    item = probe.parameterized_fixture(target, body, policy, protocol=False)
    with tempfile.TemporaryDirectory() as directory:
        _, outcome = probe.build_case(
            Path(directory) / "case", item["source"], item["contract"], item["policy"]
        )
    return outcome


def artifact_of(outcome) -> Any:
    assert outcome.artifact is not None
    return outcome.artifact


def set_units(outcome) -> list[Any]:
    query = artifact_of(outcome).ast
    return [u for u in query.units if type(u) is setting.SetBody]


def final_statement(sql: str) -> str:
    """The final returning query: the text after the last CTE definition.

    Each CTE is `name (cols) AS (body)`; only a CTE header spells ` AS (`, so the
    balanced body after it ends either at `, ` (another CTE) or at the single
    gap before the final statement.
    """
    if not sql.startswith("WITH "):
        return sql
    position = 0
    while True:
        opening = sql.index(" AS (", position) + 4
        depth, closing = 0, opening
        for index in range(opening, len(sql)):
            if sql[index] == "(":
                depth += 1
            elif sql[index] == ")":
                depth -= 1
                if depth == 0:
                    closing = index
                    break
        if sql[closing + 1 : closing + 3] == ", ":
            position = closing + 1
            continue
        return sql[closing + 2 :]


def test_the_verifier_refuses_a_mysql_float_intersect_on_its_own(monkeypatch):
    """With the builder's carrier test made to accept either family's Float, a
    MySQL Float INTERSECT unit reaches the verifier, whose own set-column twin
    refuses it."""
    strict = setting.rows.float_carrier
    monkeypatch.setattr(
        setting.rows,
        "float_carrier",
        lambda realization, family=None, **options: strict(realization, **options),
    )
    outcome = emit_source(
        "mysql",
        "table a:\n    from rows\n    select:\n        r = ratio\n"
        "query result:\n    intersect distinct:\n        from a\n        from a\n",
    )
    assert outcome.status == "BLOCKED" and outcome.artifact is None
    assert [(b.code, b.detail) for b in outcome.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]


@pytest.mark.parametrize("target", TARGETS)
def test_a_right_operand_substitution_is_rejected(target):
    """The `any` read bound to an operand's producer instead of the SET terminal
    is a terminal drift."""
    outcome = emit(target, "S_set_membership", "semi_except")
    artifact = artifact_of(outcome)
    query = artifact.ast
    (unit,) = [u for u in query.units if type(u) is setting.SetBody]
    (read,) = probe.block_reads(query)
    operand = unit.operands[0]
    assert read.target.producer is unit
    original = read.target.producer
    try:
        object.__setattr__(read.target, "producer", operand.producer)
        assert not verify_row_query(artifact.request, query)
    finally:
        object.__setattr__(read.target, "producer", original)
    assert verify_row_query(artifact.request, query)


@pytest.mark.parametrize(
    "mutation",
    [
        "kind_changed",
        "quantifier_changed",
        "operands_reordered",
        "operand_dropped",
        "operand_duplicated",
        "column_positions_swapped",
        "right_operand_replaced_by_source",
        "realization_nullable_strengthened",
        "realization_tag_changed",
        "terminal_substituted",
        "final_flag_flipped",
    ],
)
def test_plan_ast_corruptions_are_rejected_independently(mutation):
    """Every mutation contradicts the retained plan; the verifier catches it."""
    outcome = emit("postgres", "S_set_positions", "two_column_except_all")
    artifact = artifact_of(outcome)
    request, query = artifact.request, artifact.ast
    units = list(query.units)
    (unit,) = [u for u in units if type(u) is setting.SetBody]
    first, second = unit.operands
    from pietto.ast_nodes import SetOperationKind, SetOperationQuantifier

    if mutation == "kind_changed":
        changed = replace(unit, kind=SetOperationKind.INTERSECT)
    elif mutation == "quantifier_changed":
        changed = replace(unit, quantifier=SetOperationQuantifier.DISTINCT)
    elif mutation == "operands_reordered":
        changed = replace(
            unit,
            operands=(replace(second, position=0), replace(first, position=1)),
        )
    elif mutation == "operand_dropped":
        changed = replace(unit, operands=(first,))
    elif mutation == "operand_duplicated":
        changed = replace(unit, operands=(first, second, second))
    elif mutation == "column_positions_swapped":
        a, b = unit.columns
        changed = replace(unit, columns=(replace(b, ordinal=0), replace(a, ordinal=1)))
    elif mutation == "right_operand_replaced_by_source":
        other = emit("postgres", "S_set_forms", "union_all")
        source_operand = [o for o in set_units(other)[0].operands if o.source is None][
            0
        ]
        changed = replace(
            unit, operands=(first, replace(second, columns=source_operand.columns))
        )
    elif mutation == "realization_nullable_strengthened":
        a, b = unit.columns
        changed = replace(
            unit,
            columns=(replace(a, realization=replace(a.realization, nullable=False)), b),
        )
    elif mutation == "realization_tag_changed":
        a, b = unit.columns
        changed = replace(
            unit, columns=(a, replace(b, realization=replace(b.realization, tag="Int")))
        )
    elif mutation == "terminal_substituted":
        a, b = unit.columns
        changed = replace(unit, columns=(replace(a, output=b.output), b))
    else:
        assert mutation == "final_flag_flipped"
        changed = replace(unit, final=False)
    units[units.index(unit)] = changed
    grafted = replace(query, units=tuple(units))
    assert not verify_row_query(request, grafted)
    checked = verify_project_sql_emission(replace(artifact, ast=grafted), request)
    assert not checked.verified and "plan_ast_correspondence" in checked.issues


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "mutation",
    [
        "operator_swapped",
        "quantifier_dropped",
        "parenthesis_removed",
        "operand_alias_swapped",
        "fold_flattened",
    ],
)
def test_rendered_byte_corruptions_are_rejected(target, mutation):
    """The byte verifier re-derives every SET token; substrings prove nothing."""
    outcome = emit(target, "S_set_nesting", "left_fold_except")
    artifact = artifact_of(outcome)
    rendered = artifact.rendered
    sql = rendered.sql.decode()
    q = Q[target]
    if mutation == "operator_swapped":
        corrupted = sql.replace(" EXCEPT DISTINCT ", " INTERSECT DISTINCT ", 1)
    elif mutation == "quantifier_dropped":
        corrupted = sql.replace(" EXCEPT DISTINCT ", " EXCEPT          ", 1)
    elif mutation == "parenthesis_removed":
        corrupted = sql.replace("((SELECT ", "( SELECT ", 1)
    elif mutation == "operand_alias_swapped":
        corrupted = sql.replace(f"{q}o0{q}", f"{q}o9{q}")
    else:
        assert mutation == "fold_flattened"
        final = final_statement(sql)
        flattened = (
            final[1:].replace(")) EXCEPT DISTINCT (", ") EXCEPT DISTINCT (", 1) + " "
        )
        corrupted = sql.replace(final, flattened, 1)
    assert corrupted != sql
    changed = replace(rendered, sql=corrupted.encode("utf-8"))
    assert not verify_row_bytes(artifact.ast, changed)
    checked = verify_project_sql_emission(
        replace(artifact, rendered=changed), artifact.request
    )
    assert not checked.verified and "sql_bytes_or_ranges" in checked.issues
