"""Normal-source result boundaries and independent supplied-evidence corruption."""

from pathlib import Path

import pytest

from pietto._project import project_sql_plan_results as result
from pietto.ast_nodes import TableDef, QueryDef
from pietto._project.project_sql_plan import (
    ProjectSQLPlan,
    ProjectSQLPlanUnavailable,
    build_project_sql_plan,
)
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from _pietto_plan_selected import (
    _roots,
)
from _pietto_project_join import (
    _source as _join_source,
)
from _pietto_plan_results import _source


def _product(path: Path, source: str):
    roots = _roots(path, source)
    assert roots[0].ok, roots[0].diagnostics
    plan = build_project_sql_plan(*roots)
    assert isinstance(plan, ProjectSQLPlan), getattr(plan, "blockers", ())
    verification = verify_project_sql_plan(plan, *roots)
    assert verification.verified, verification.issues
    return roots, plan, inspect_project_sql_plan(verification)


def test_unknown_result_build_definition_fails_closed(tmp_path: Path, monkeypatch):
    from pietto import ast_nodes as ast

    class UnknownDefinition(ast.Node):
        pass

    _, plan, _ = _product(tmp_path, _source())
    owner = plan.bindings.definitions[0].entry.owner
    with monkeypatch.context() as patch:
        patch.setattr(type(owner), "__setattr__", object.__setattr__)
        patch.setattr(
            owner, "definition", UnknownDefinition(span=owner.definition.span)
        )
        with pytest.raises(ValueError, match="Unknown result definition"):
            result.build(plan, lambda kind: object())


def _ordered_limited_result(tmp_path: Path):
    body = "    select:\n        value\n    order by:\n        hidden\n    limit 1\n"
    _, plan, _ = _product(tmp_path, _source(body))
    entry = next(
        definition.entry
        for definition in plan.bindings.definitions
        if isinstance(definition.entry.owner.definition, (TableDef, QueryDef))
    )
    return plan, entry


def test_unknown_result_ready_order_expression_fails_closed(
    tmp_path: Path, monkeypatch
):
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    plan, entry = _ordered_limited_result(tmp_path)
    indexed = result.order_index(plan.scope.completed)
    assert result.unready_site(entry, indexed) is None
    ordering = result.ordering(entry, indexed)
    assert ordering is not None
    item = ordering.items[0]
    with monkeypatch.context() as patch:
        patch.setattr(type(item), "__setattr__", object.__setattr__)
        patch.setattr(item, "expression", UnknownExpression(span=item.expression.span))
        with pytest.raises(ValueError, match="Unknown result order expression"):
            result.unready_site(entry, indexed)


def test_unknown_result_limit_expression_fails_closed(tmp_path: Path, monkeypatch):
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    plan, entry = _ordered_limited_result(tmp_path)
    authored = entry.owner.definition
    assert isinstance(authored, (TableDef, QueryDef))
    clause = authored.limit_clause
    assert clause is not None
    with monkeypatch.context() as patch:
        patch.setattr(type(clause), "__setattr__", object.__setattr__)
        patch.setattr(
            clause, "expression", UnknownExpression(span=clause.expression.span)
        )
        with pytest.raises(ValueError, match="Unknown result limit expression"):
            result.build(plan, lambda kind: object())


def test_unknown_result_structure_order_expression_fails_closed(
    tmp_path: Path, monkeypatch
):
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownExpression(ast.Expression):
        pass

    plan, entry = _ordered_limited_result(tmp_path)
    assert verification._result_structure(plan)
    authored = entry.owner.definition
    assert isinstance(authored, (TableDef, QueryDef))
    assert authored.order_by_clause is not None
    item = authored.order_by_clause.items[0]
    with monkeypatch.context() as patch:
        patch.setattr(type(item), "__setattr__", object.__setattr__)
        patch.setattr(item, "expression", UnknownExpression(span=item.expression.span))
        assert verification._result_structure(plan) is False


def test_unknown_result_structure_definition_fails_closed(tmp_path: Path, monkeypatch):
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownDefinition(ast.Node):
        pass

    _, plan, _ = _product(tmp_path, _source())
    owner = plan.bindings.definitions[0].entry.owner
    with monkeypatch.context() as patch:
        patch.setattr(type(owner), "__setattr__", object.__setattr__)
        patch.setattr(
            owner, "definition", UnknownDefinition(span=owner.definition.span)
        )
        assert not verification._result_structure(plan)


@pytest.fixture(scope="module")
def rich_plans(tmp_path_factory):
    source = _source("""    select distinct:
        value
        w = row_number() window(order by value)
    qualify:
        row_number() window(order by value) <= 2
    order by:
        value + value
        hidden desc
        value asc
    limit 1
""").replace("value: Int | None", "value: Int\n    by_value = unique(value)")
    return tuple(
        _product(tmp_path_factory.mktemp("result-scope"), source) for _ in range(2)
    )


def test_original_proof_premise_and_type_parent_are_checked(rich_plans, monkeypatch):
    from pietto._project.project_row_keys import ProjectRowUniquenessStrength

    roots, plan, _ = rich_plans[0]
    pending = plan.hidden_order_requirements[0]
    assert pending.proof.closure.witness
    fact = pending.proof.closure.witness[0].fact
    with monkeypatch.context() as patch:
        patch.setattr(type(fact), "__setattr__", object.__setattr__)
        patch.setattr(fact, "strength", ProjectRowUniquenessStrength.LAX)
        assert not verify_project_sql_plan(plan, *roots).verified
    evidence = plan.quotient_fields[0].equivalence
    with monkeypatch.context() as patch:
        patch.setattr(type(evidence), "__setattr__", object.__setattr__)
        patch.setattr(
            evidence, "parents", (rich_plans[1][1].quotient_fields[0].equivalence,)
        )
        assert not verify_project_sql_plan(plan, *roots).verified
    assert verify_project_sql_plan(plan, *roots).verified


def test_empty_order_occurrence_ledgers_block_construction(rich_plans, monkeypatch):
    roots, plan, _ = rich_plans[0]
    order = plan.orders[0].source
    with monkeypatch.context() as patch:
        patch.setattr(type(order), "__setattr__", object.__setattr__)
        patch.setattr(order, "inputs", tuple(() for _ in order.items))
        assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlanUnavailable)
        assert not verify_project_sql_plan(plan, *roots).verified


def test_lax_fd_cannot_be_laundered_into_the_original_strict_derivation(
    tmp_path, monkeypatch
):
    from pietto._project.project_row_keys import ProjectRowUniquenessStrength

    source = (
        _source(
            "    select distinct:\n        value\n        lax\n    order by:\n        hidden\n"
        )
        .replace("value: Int | None", "value: Int\n    by_value = unique(value)")
        .replace(
            "    hidden:",
            "    lax: Int | None\n    by_lax = unique(lax)\n    hidden:",
        )
    )
    roots, plan, _ = _product(tmp_path, source)
    pending = plan.hidden_order_requirements[0]
    index = pending.proof.seed.index
    assert index.lax_rules and pending.proof.closure.witness
    lax = index.lax_rules[0].fact
    step = pending.proof.closure.witness[0]
    with monkeypatch.context() as patch:
        patch.setattr(type(lax), "__setattr__", object.__setattr__)
        patch.setattr(type(step), "__setattr__", object.__setattr__)
        patch.setattr(lax, "strength", ProjectRowUniquenessStrength.STRICT)
        patch.setattr(step, "fact", lax)
        assert not verify_project_sql_plan(plan, *roots).verified


def test_joined_order_cannot_capture_a_foreign_equal_position(tmp_path, monkeypatch):
    source = _join_source("True") + "    order by:\n        lhs.id\n"
    roots, plan, _ = _product(tmp_path / "own", source)
    _, other, _ = _product(tmp_path / "other", source)
    use, foreign = plan.order_uses[0].source, other.order_uses[0].source
    resolution = use.resolution
    with monkeypatch.context() as patch:
        patch.setattr(type(resolution), "__setattr__", object.__setattr__)
        patch.setattr(type(use), "__setattr__", object.__setattr__)
        patch.setattr(resolution, "target", foreign.target)
        patch.setattr(use, "target", foreign.target)
        patch.setattr(use, "determination_target", foreign.determination_target)
        assert not verify_project_sql_plan(plan, *roots).verified


@pytest.mark.parametrize(
    "coordinate",
    [
        "scalar_target",
        "canonical_identity",
        "active_field",
        "selected_field",
        "fd_field",
        "fd_index",
    ],
)
def test_bool_never_replaces_an_original_result_coordinate(
    tmp_path, coordinate, monkeypatch
):
    if coordinate == "scalar_target":
        source = (
            _join_source("True").replace(
                "        id = lhs.id\n", "        constant = 1\n"
            )
            + "    order by:\n        lhs.id\n"
        )
    else:
        source = _source(
            "    select distinct:\n        value\n    order by:\n        hidden\n"
        ).replace("value: Int | None", "value: Int\n    by_value = unique(value)")
    roots, plan, _ = _product(tmp_path, source)
    if coordinate == "scalar_target":
        target, attribute = plan.order_uses[0].source.target, "position"
    elif coordinate == "canonical_identity":
        target, attribute = plan.exports[0].identity, "field_position"
    elif coordinate == "active_field":
        target, attribute = plan.exports[0].field, "field_position"
    elif coordinate == "selected_field":
        target, attribute = (
            plan.distincts[0].source.fields[0],
            "selected_output_ordinal",
        )
    elif coordinate == "fd_field":
        target, attribute = (
            plan.hidden_order_requirements[0].properties.fields[0],
            "field_position",
        )
    else:
        target, attribute = (
            plan.hidden_order_requirements[0].proof.seed.index,
            "positions",
        )
    with monkeypatch.context() as patch:
        patch.setattr(type(target), "__setattr__", object.__setattr__)
        if coordinate == "fd_index":
            index = plan.hidden_order_requirements[0].proof.seed.index
            altered = dict(index.positions)
            altered[index.universe[0]] = False
        else:
            assert getattr(target, attribute) == 0
            altered = False
        patch.setattr(target, attribute, altered)
        assert not verify_project_sql_plan(plan, *roots).verified
