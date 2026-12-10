"""Normal-source SET body, terminal-port and positional membership verification."""

from pathlib import Path

import pytest

from pietto._project.project_sql_plan import (
    ProjectSQLPlan,
    build_project_sql_plan,
)
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from pietto._project import project_sql_plan_sets as sets
from pietto._project import project_sql_plan_results as results
from _pietto_plan_selected import (
    _roots,
    _graft,
)
from _pietto_ir_sources import set_source as _source


def _product(path: Path, source: str):
    roots = _roots(path, source)
    assert roots[0].ok, roots[0].diagnostics
    plan = build_project_sql_plan(*roots)
    assert isinstance(plan, ProjectSQLPlan), getattr(plan, "blockers", ())
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified, checked.issues
    return roots, plan, inspect_project_sql_plan(checked)


def test_unknown_set_binding_definition_fails_closed(tmp_path: Path, monkeypatch):
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownDefinition(ast.Node):
        pass

    source = _source("union", "all", replay=False).replace(
        "table combined:", "table result:"
    )
    _, plan, _ = _product(tmp_path, source)
    owner = plan.bindings.definitions[0].entry.owner
    with monkeypatch.context() as patch:
        patch.setattr(type(owner), "__setattr__", object.__setattr__)
        patch.setattr(
            owner, "definition", UnknownDefinition(span=owner.definition.span)
        )
        assert not verification._set_structure(plan)


@pytest.fixture(scope="module")
def set_plans(tmp_path_factory):
    source = (
        _source(replay=False)
        .replace("    id: Int", "    id: Int\n    name: Text | None")
        .replace(
            "    other: Int | None",
            "    other: Int | None\n    label: Text",
        )
    )
    source = (
        source.split("table combined:")[0]
        + """table limited:
    from lhs
    select distinct:
        id
        name
    order by:
        id
    limit 1
table difference:
    except distinct limited, rhs, rhs
query result:
    union all difference, limited
"""
    )
    return tuple(
        _product(tmp_path_factory.mktemp("set-plan"), source) for _ in range(2)
    )


@pytest.mark.parametrize(
    "section",
    [
        "set_bodies",
        "set_operands",
        "set_inputs",
        "set_columns",
        "result_ports",
        "result_exports",
    ],
)
@pytest.mark.parametrize("change", ["empty", "duplicate", "reverse", "foreign"])
def test_complete_set_and_terminal_inventories_are_mandatory(
    set_plans, section, change
):
    roots, plan, _ = set_plans[0]
    foreign = set_plans[1][1]
    values = getattr(plan, section)
    changed = {
        "empty": (),
        "duplicate": (*values, values[0]),
        "reverse": tuple(reversed(values)),
        "foreign": getattr(foreign, section),
    }[change]
    checked = verify_project_sql_plan(_graft(plan, **{section: changed}), *roots)
    assert not checked.verified
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(checked)


@pytest.mark.parametrize(
    "mutation",
    [
        "body_owner",
        "kind",
        "quantifier",
        "law",
        "equivalence_flag",
        "uniqueness_flag",
        "fold",
        "property",
        "row_domain",
        "operand_source",
        "operand_use",
        "producer",
        "bool_operand",
        "input_position",
        "input_terminal",
        "input_type",
        "column_source",
        "column_inputs",
        "right_membership",
        "first_identity",
        "value_sources",
        "missing_origin",
        "missing_demand",
    ],
)
def test_field_level_set_grafts_fail_closed(set_plans, mutation):
    from pietto.ast_nodes import SetOperationKind, SetOperationQuantifier
    from pietto._project.project_set_operations import ProjectSetMultiplicityLaw

    roots, plan, _ = set_plans[0]
    foreign = set_plans[1][1]
    body, operand, image, column = (
        plan.set_bodies[0],
        plan.set_operands[0],
        plan.set_inputs[0],
        plan.set_columns[0],
    )
    section, index, value = {
        "body_owner": (
            "set_bodies",
            0,
            _graft(body, definition=plan.bindings.definitions[0].ref),
        ),
        "kind": ("set_bodies", 0, _graft(body, kind=SetOperationKind.UNION)),
        "quantifier": (
            "set_bodies",
            0,
            _graft(body, quantifier=SetOperationQuantifier.ALL),
        ),
        "law": (
            "set_bodies",
            0,
            _graft(body, multiplicity=ProjectSetMultiplicityLaw.UNION_ALL),
        ),
        "equivalence_flag": ("set_bodies", 0, _graft(body, requires_equivalence=1)),
        "uniqueness_flag": ("set_bodies", 0, _graft(body, full_row_unique=False)),
        "fold": ("set_bodies", 0, _graft(body, fold="right")),
        "property": (
            "set_bodies",
            0,
            _graft(body, properties=foreign.set_bodies[0].properties),
        ),
        "row_domain": (
            "set_bodies",
            0,
            _graft(body, row_domain=foreign.set_bodies[0].row_domain),
        ),
        "operand_source": (
            "set_operands",
            0,
            _graft(operand, source=plan.set_operands[1].source),
        ),
        "operand_use": (
            "set_operands",
            0,
            _graft(operand, use=plan.set_operands[1].use),
        ),
        "producer": (
            "set_operands",
            0,
            _graft(operand, producer=plan.set_operands[1].producer),
        ),
        "bool_operand": ("set_operands", 0, _graft(operand, position=False)),
        "input_position": ("set_inputs", 0, _graft(image, position=False)),
        "input_terminal": (
            "set_inputs",
            0,
            _graft(image, terminal=plan.result_ports[0]),
        ),
        "input_type": (
            "set_inputs",
            0,
            _graft(image, evidence=foreign.set_inputs[0].evidence),
        ),
        "column_source": (
            "set_columns",
            0,
            _graft(column, source=plan.set_columns[1].source),
        ),
        "column_inputs": (
            "set_columns",
            0,
            _graft(column, inputs=tuple(reversed(column.inputs))),
        ),
        "right_membership": (
            "set_columns",
            0,
            _graft(column, inputs=column.inputs[:1]),
        ),
        "first_identity": (
            "result_exports",
            2,
            _graft(plan.result_exports[2], canonical=plan.set_operands[0].use.ports[0]),
        ),
        "value_sources": ("set_columns", 0, _graft(column, value_inputs=column.inputs)),
        "missing_origin": (
            "origins",
            len(plan.origins) - 1,
            _graft(plan.origins[-1], antecedents=()),
        ),
        "missing_demand": (
            "demands",
            len(plan.demands) - 1,
            _graft(plan.demands[-1], witness=foreign.set_columns[-1]),
        ),
    }[mutation]
    values = list(getattr(plan, section))
    values[index] = value
    candidate = _graft(plan, **{section: tuple(values)})
    assert not verify_project_sql_plan(candidate, *roots).verified
    stale = _graft(verify_project_sql_plan(plan, *roots), plan=candidate)
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(stale)


def test_missing_all_set_demands_and_foreign_lookup_are_rejected(set_plans):
    roots, plan, view = set_plans[0]
    other = set_plans[1][1]
    candidate = _graft(
        plan,
        demands=tuple(
            d for d in plan.demands if not isinstance(d, sets.ProjectSQLSetDemand)
        ),
    )
    assert not verify_project_sql_plan(candidate, *roots).verified
    with pytest.raises(ValueError, match="belong"):
        view.set_body(other.set_bodies[0].ref)
    with pytest.raises(ValueError, match="belong"):
        view.fields_for_set_operand(other.set_operands[0].ref)


def test_no_downstream_semantic_set_type_or_plan_construction(set_plans, monkeypatch):
    from pietto._project import project_set_operations as semantic_sets
    from pietto._project import project_final_outputs as final
    from pietto._project import project_row_equivalence as equality
    from pietto._project import project_ir_relational_properties as properties
    from pietto._project import project_sql_plan as planner
    from pietto._project import project_query_block_ir as ir
    from pietto.semantic import expressions

    roots, original, _ = set_plans[0]

    def forbidden(*args, **kwargs):
        raise AssertionError("downstream construction is forbidden")

    for cls in (
        semantic_sets.ProjectSetInputScope,
        semantic_sets.ProjectSetOperandUse,
        semantic_sets.ProjectSetColumn,
        semantic_sets.ProjectSetOperation,
        final.ProjectCompletedSetOutput,
        final.ProjectCompletedSetOutputField,
        equality.ProjectRowEquivalenceField,
        equality.ProjectRowEquivalenceInput,
    ):
        monkeypatch.setattr(cls, "__post_init__", forbidden)
    monkeypatch.setattr(final.ProjectEffectiveJoinInputAuthority, "validate", forbidden)
    monkeypatch.setattr(
        final.ProjectEffectiveJoinInputAuthority, "field_parts", forbidden
    )
    for module, name in [
        (final, "build_project_effective_output_completion"),
        (ir, "build_project_query_block_ir"),
        (expressions, "infer_row_expression"),
        (properties, "strictly_determines_output"),
    ]:
        monkeypatch.setattr(module, name, forbidden)
    built = build_project_sql_plan(*roots)
    assert isinstance(built, ProjectSQLPlan)
    for module, name in [
        (planner, "build_project_sql_plan"),
        (planner, "build_project_sql_bindings"),
        (sets, "build_body"),
        (results, "build"),
    ]:
        monkeypatch.setattr(module, name, forbidden)
    for cls in (
        sets.ProjectSQLSetBody,
        sets.ProjectSQLSetOperand,
        sets.ProjectSQLSetInput,
        sets.ProjectSQLSetColumn,
        results.ProjectSQLResultPort,
        results.ProjectSQLResultExport,
    ):
        monkeypatch.setattr(cls, "__init__", forbidden)
    for plan in (original, built):
        checked = verify_project_sql_plan(plan, *roots)
        assert checked.verified, checked.issues
        assert inspect_project_sql_plan(checked).set_bodies


@pytest.mark.parametrize(
    "coordinate", ["operand", "slot", "dependency", "column", "output", "type_input"]
)
def test_original_set_ordinals_are_strict_integers(set_plans, monkeypatch, coordinate):
    roots, plan, _ = set_plans[0]
    operand = plan.set_operands[0]
    target, member = {
        "operand": (operand.source.source.resolution.reference, "operand_ordinal"),
        "slot": (operand.source.use.slot, "input_ordinal"),
        "dependency": (operand.source.source.dependency, "dependency_ordinal"),
        "column": (plan.set_columns[0].source, "position"),
        "output": (plan.set_columns[0].semantic, "output_position"),
        "type_input": (plan.set_inputs[0].evidence.selected, "field_position"),
    }[coordinate]
    with monkeypatch.context() as patch:
        patch.setattr(type(target), "__setattr__", object.__setattr__)
        assert getattr(target, member) == 0
        patch.setattr(target, member, False)
        assert not verify_project_sql_plan(plan, *roots).verified


def test_original_type_parent_null_and_scope_grafts_are_invalid(set_plans, monkeypatch):
    from pietto._project.model import ProjectRowFieldNullability

    roots, plan, _ = set_plans[0]
    other = set_plans[1][1]
    evidence = plan.set_inputs[0].evidence
    column = plan.set_columns[0].source
    scope = plan.set_bodies[0].operation.scope
    for target, member, changed in [
        (evidence, "parents", (other.set_inputs[0].evidence,)),
        (column, "nullability", ProjectRowFieldNullability.NULLABLE),
        (scope, "available", tuple(reversed(scope.available))),
    ]:
        with monkeypatch.context() as patch:
            patch.setattr(type(target), "__setattr__", object.__setattr__)
            patch.setattr(target, member, changed)
            assert not verify_project_sql_plan(plan, *roots).verified
