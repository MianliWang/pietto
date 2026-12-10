"""Normal-source result boundaries and independent supplied-evidence corruption."""

from dataclasses import replace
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
    _graft,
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


def test_unknown_result_ready_definition_fails_closed():
    from types import SimpleNamespace

    from pietto import ast_nodes as ast

    class UnknownDefinition(ast.Node):
        pass

    span = ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    entry = SimpleNamespace(
        owner=SimpleNamespace(definition=UnknownDefinition(span=span))
    )
    with pytest.raises(ValueError, match="Unknown result definition"):
        result.unready_site(entry, {})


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


@pytest.mark.parametrize(
    "section",
    [
        "result_boundaries",
        "result_ports",
        "distincts",
        "quotient_fields",
        "orders",
        "order_items",
        "order_expressions",
        "order_uses",
        "hidden_order_requirements",
        "result_limits",
        "result_exports",
    ],
)
@pytest.mark.parametrize("change", ["empty", "duplicate", "foreign", "reverse"])
def test_complete_result_inventories_cannot_verify_vacuously(
    rich_plans, section, change
):
    roots, plan, _ = rich_plans[0]
    foreign = rich_plans[1][1]
    values = getattr(plan, section)
    changed = {
        "empty": (),
        "duplicate": (*values, values[0]),
        "foreign": getattr(foreign, section),
        "reverse": tuple(reversed(values)) if len(values) > 1 else (*values, values[0]),
    }[change]
    checked = verify_project_sql_plan(_graft(plan, **{section: changed}), *roots)
    assert not checked.verified
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(checked)


@pytest.mark.parametrize(
    "mutation",
    [
        "hidden_quotient",
        "equivalence",
        "canonical",
        "removed_proof",
        "foreign_proof",
        "order_scope",
        "pending_as_value",
        "pending_as_port",
        "limit_value",
        "limit_bound",
        "bool_bound",
        "bool_ordinal",
        "wrong_predecessor",
        "wrong_operator",
        "input_graft",
        "result_export",
        "origin",
        "demand",
    ],
)
def test_result_field_grafts_fail_closed(rich_plans, mutation):
    roots, plan, _ = rich_plans[0]
    other = rich_plans[1][1]
    field, pending, item, limit = (
        plan.quotient_fields[0],
        plan.hidden_order_requirements[0],
        plan.order_items[1],
        plan.result_limits[0],
    )
    section, position, value = {
        "hidden_quotient": (
            "quotient_fields",
            0,
            _graft(field, input=plan.stage_ports[1].ref),
        ),
        "equivalence": (
            "quotient_fields",
            0,
            _graft(field, equivalence=other.quotient_fields[0].equivalence),
        ),
        "canonical": ("quotient_fields", 0, _graft(field, canonical=plan.exports[1])),
        "removed_proof": ("order_items", 1, _graft(item, determination=None)),
        "foreign_proof": (
            "order_items",
            1,
            _graft(item, determination=other.order_items[1].determination),
        ),
        "order_scope": (
            "order_uses",
            0,
            _graft(plan.order_uses[0], scope=plan.blocks[0].ref),
        ),
        "pending_as_value": ("order_items", 1, _graft(item, value=item.expression)),
        "pending_as_port": (
            "order_uses",
            2,
            _graft(
                plan.order_uses[2], ports=(plan.result_ports[0].ref,), requirement=None
            ),
        ),
        "limit_value": ("result_limits", 0, _graft(limit, value=2)),
        "limit_bound": ("result_limits", 0, _graft(limit, row_count_upper_bound=2)),
        "bool_bound": ("result_limits", 0, _graft(limit, row_count_upper_bound=True)),
        "bool_ordinal": ("order_items", 1, _graft(item, position=True)),
        "wrong_predecessor": (
            "result_boundaries",
            2,
            _graft(
                plan.result_boundaries[2], predecessor=plan.result_boundaries[0].ref
            ),
        ),
        "wrong_operator": (
            "result_boundaries",
            0,
            _graft(
                plan.result_boundaries[0], operator=plan.result_boundaries[1].operator
            ),
        ),
        "input_graft": (
            "hidden_order_requirements",
            0,
            _graft(
                pending, input_images=other.hidden_order_requirements[0].input_images
            ),
        ),
        "result_export": (
            "result_exports",
            0,
            _graft(plan.result_exports[0], port=plan.result_ports[0].ref),
        ),
        "origin": (
            "origins",
            len(plan.origins) - 1,
            _graft(plan.origins[-1], antecedents=()),
        ),
        "demand": (
            "demands",
            len(plan.demands) - 1,
            _graft(plan.demands[-1], witness=other.result_exports[-1]),
        ),
    }[mutation]
    values = list(getattr(plan, section))
    values[position] = value
    candidate = _graft(plan, **{section: tuple(values)})
    assert not verify_project_sql_plan(candidate, *roots).verified
    checked = verify_project_sql_plan(plan, *roots)
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(_graft(checked, plan=candidate))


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


def test_missing_preparation_and_derived_copy_are_not_authority(
    rich_plans, monkeypatch
):
    roots, plan, _ = rich_plans[0]
    order = plan.orders[0].source
    derived = replace(order)
    assert derived.inputs is None and order.inputs is not None
    with monkeypatch.context() as patch:
        patch.setattr(type(order), "__setattr__", object.__setattr__)
        patch.setattr(order, "inputs", None)
        assert not verify_project_sql_plan(plan, *roots).verified
        assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlanUnavailable)


def test_no_downstream_resolution_equivalence_or_fd_reconstruction(
    rich_plans, monkeypatch
):
    from pietto._project import project_final_outputs as final
    from pietto._project import project_completed_semantics as completed
    from pietto._project import project_ir_relational_properties as fd
    from pietto._project import module_semantic_fact_preservation as references
    from pietto._project import row_expression_type_facts as types
    from pietto._project import project_row_equivalence as equivalence
    from pietto._project import project_sql_plan as planner
    from pietto.semantic import expressions

    roots, original, _ = rich_plans[0]

    def forbidden(*args, **kwargs):
        raise AssertionError("downstream reconstruction is forbidden")

    for module, names in [
        (
            final,
            [
                "_distinct_ordering",
                "_validate_distinct_order_proofs",
                "_prepare_relation_order_inputs",
                "_no_join_relation_ordering",
                "_analyze_no_join_scalar",
                "strictly_determines_output",
                "infer_row_expression",
            ],
        ),
        (completed, ["_completed_order_facts", "_completed_row_references"]),
        (
            references,
            [
                "_expression_reference_facts",
                "_order_expression_reference_facts",
                "_expression_reference_candidates",
            ],
        ),
        (types, ["build_project_row_expression_value_types"]),
        (fd, ["strictly_determines_output", "strict_output_fd_closure"]),
        (expressions, ["infer_row_expression"]),
    ]:
        for name in names:
            monkeypatch.setattr(module, name, forbidden)
    monkeypatch.setattr(equivalence.ProjectRowEquivalence, "__post_init__", forbidden)
    monkeypatch.setattr(
        equivalence.ProjectRowEquivalenceField, "__post_init__", forbidden
    )
    rebuilt = build_project_sql_plan(*roots)
    assert isinstance(rebuilt, ProjectSQLPlan)
    monkeypatch.setattr(result, "build", forbidden)
    monkeypatch.setattr(planner, "build_project_sql_plan", forbidden)
    monkeypatch.setattr(planner, "build_project_sql_bindings", forbidden)
    for plan in (original, rebuilt):
        checked = verify_project_sql_plan(plan, *roots)
        assert checked.verified, checked.issues
        assert inspect_project_sql_plan(checked).hidden_order_requirements


def test_ordinary_order_preparation_keeps_multiplicity_and_original_types(
    tmp_path, monkeypatch
):
    from pietto._project import project_final_outputs as final

    observed = []
    original = final._order_expression_reference_facts

    def collect(**kwargs):
        references = original(**kwargs)
        observed.append((kwargs["item"].expression, references))
        return references

    monkeypatch.setattr(final, "_order_expression_reference_facts", collect)
    roots, plan, _ = _product(
        tmp_path,
        _source(
            "    select:\n        value\n    order by:\n        value + value\n        hidden\n"
        ),
    )
    order = plan.orders[0].source
    assert len(observed) == len(order.items) == 2
    assert order.inputs is not None and [len(uses) for uses in order.inputs] == [2, 1]
    for item, uses, (expression, references) in zip(
        order.items, order.inputs, observed, strict=True
    ):
        assert item.expression is expression
        assert isinstance(item.source, result.ProjectNoJoinScalarExpression)
        assert item.value_type is item.source.value_types[item.expression]
        assert all(
            use.resolution is reference
            and use.value_type is item.source.value_types[use.expression]
            for use, reference in zip(uses, references, strict=True)
        )
    assert roots[0].roots.order_facts[-1].ordering is order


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


@pytest.mark.parametrize("order", ("total", "total desc"))
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_reused_composition_order_binds_its_exact_visible_result_port(
    tmp_path, order, policy
):
    from pietto._project import project_sql_plan_literals as literals
    from _pietto_sql_emission import aggregate_fixture

    fixture_source = aggregate_fixture("postgres", "X_aggregate_global", "bag")[
        "source"
    ]
    assert isinstance(fixture_source, str)
    header = fixture_source.split("query result:", 1)[0]
    source = (
        header
        + """query result:
    from agg
    where rid > 0
    group by key
    select:
        total = coalesce(sum(value), 0)
        raw = sum(value)
    having total > 0 and total < 10
"""
        + f"    order by {order}\n"
    )
    roots = _roots(tmp_path, source)
    selected_policy = literals.ProjectSQLLiteralPolicy(policy)
    plan = build_project_sql_plan(*roots, literal_policy=selected_policy)
    assert isinstance(plan, ProjectSQLPlan)
    assert verify_project_sql_plan(
        plan, *roots, literal_policy=selected_policy
    ).verified
    (use,) = plan.order_uses
    assert use.requirement is None and len(use.ports) == 1
    ports = {port.ref: port for port in plan.result_ports}
    incoming = ports[use.ports[0]]
    canonical = next(port for port in plan.exports if port.identity.name == "total")
    assert incoming.role is result.ProjectSQLResultPortRole.INPUT
    assert incoming.boundary is use.scope
    assert incoming.canonical is canonical
    projected = ports[incoming.source]
    assert projected.role is result.ProjectSQLResultPortRole.PROJECTION
    assert projected.canonical is canonical
    assert projected.source is next(
        projection.ref
        for projection in plan.projections
        if projection.export is canonical.ref
    )
    wrong_target = next(
        port.ref
        for port in plan.result_ports
        if port.boundary is use.scope
        and port.role is result.ProjectSQLResultPortRole.INPUT
        and port.canonical is not canonical
    )
    for bad_ports in ((), (projected.ref,), (wrong_target,)):
        forged = _graft(plan, order_uses=(_graft(use, ports=bad_ports),))
        assert not verify_project_sql_plan(
            forged, *roots, literal_policy=selected_policy
        ).verified
