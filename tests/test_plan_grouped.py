"""Real aggregate boundaries and exact determinant/output evidence."""

from pathlib import Path

import pytest

from pietto._project import project_query_block_ir as ir
from pietto._project.project_query_block_ir_verification import (
    verify_project_query_block_ir,
)
from pietto._project.project_joined_aggregation import ProjectJoinedAggregationMode
from _pietto_project_join import (
    _completed,
)
from _pietto_plan_selected import _graft
from _pietto_plan_selected import _roots
from pietto._project.project_sql_plan import build_project_sql_plan, ProjectSQLPlan
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from pietto._project import project_sql_plan_aggregation as aggregation
from pietto._project.project_sql_plan_expressions import ProjectSQLStagePortKind
from pietto.ast_nodes import QueryDef
from _pietto_plan_aggregate import _group_source, _joined_aggregates, _ordinary


def _plan_product(path: Path, source: str):
    roots = _roots(path, source)
    assert roots[0].ok, roots[0].diagnostics
    plan = build_project_sql_plan(*roots)
    assert isinstance(plan, ProjectSQLPlan), tuple(b.kind for b in plan.blockers)
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified, checked.issues
    return roots, plan, inspect_project_sql_plan(checked)


def _ir_product(path: Path, source: str):
    completed = _completed(path, source)
    assert completed.ok, completed.diagnostics
    root = ir.build_project_query_block_ir(completed)
    checked = verify_project_query_block_ir(root)
    assert checked.verified, checked.issues
    entry = next(e for e in root.entries if e.owner.definition.name == "result")
    assert isinstance(entry, ir.ProjectIRCompletedQueryBlockOutput)
    return completed, root, entry


@pytest.mark.parametrize(
    "mutation", ("missing", "duplicate", "foreign", "global", "origin")
)
def test_ir_group_context_and_origin_cannot_be_replaced(tmp_path: Path, mutation):
    _, root, entry = _ir_product(
        tmp_path / "local", _group_source(keys=("lhs.id", "r.id"))
    )
    (context,) = entry.aggregate_contexts
    if mutation == "missing":
        object.__setattr__(context, "group_keys", context.group_keys[:1])
    elif mutation == "duplicate":
        object.__setattr__(context, "group_keys", (context.group_keys[0],) * 2)
    elif mutation == "foreign":
        _, _, other = _ir_product(
            tmp_path / "foreign", _group_source(keys=("lhs.id", "r.id"))
        )
        object.__setattr__(
            context, "group_keys", other.aggregate_contexts[0].group_keys
        )
    elif mutation == "global":
        object.__setattr__(context, "mode", ProjectJoinedAggregationMode.GLOBAL)
    else:
        object.__setattr__(root.grain_origins, "origins", ())
    assert not verify_project_query_block_ir(root).verified


@pytest.mark.parametrize("positions", ((), (0,), (1,)))
def test_ir_partial_projection_rejects_forged_visible_key(tmp_path: Path, positions):
    _, root, entry = _ir_product(
        tmp_path / "partial",
        _group_source(keys=("lhs.id", "r.id"), visible=(("left_id", "lhs.id"),)),
    )
    _, _, complete = _ir_product(
        tmp_path / "complete",
        _group_source(
            keys=("lhs.id", "r.id"),
            visible=(("left_id", "lhs.id"), ("right_id", "r.id")),
        ),
    )
    context = entry.aggregate_contexts[0]
    properties = next(
        p.relational
        for p in entry.row_properties
        if p.output.occurrence.producer is context.operator.node
    )
    template = complete.active_properties.relational.keys[0]
    origin = next(
        o
        for o in root.grain_origins.origins
        if isinstance(o, ir.ProjectIRQueryBlockGrainOrigin) and o.context is context
    )
    forged = _graft(
        template,
        output=properties.output,
        determinants=tuple(properties.value_classes[i] for i in positions),
        supports=(context, origin),
    )
    object.__setattr__(properties, "keys", (forged,))
    assert not verify_project_query_block_ir(root).verified


@pytest.fixture(scope="module")
def aggregation_plans(tmp_path_factory):
    return tuple(
        _plan_product(tmp_path_factory.mktemp("aggregate-plan"), _joined_aggregates())
        for _ in range(2)
    )


@pytest.mark.parametrize(
    "inventory",
    (
        "aggregations",
        "group_keys",
        "aggregates",
        "aggregate_projections",
        "aggregate_risks",
        "origins",
        "demands",
    ),
)
@pytest.mark.parametrize("mutation", ("empty", "duplicate", "foreign"))
def test_aggregate_inventories_are_complete(aggregation_plans, inventory, mutation):
    roots, plan, _ = aggregation_plans[0]
    other = aggregation_plans[1][1]
    values = getattr(plan, inventory)
    changed = (
        ()
        if mutation == "empty"
        else (*values, values[0])
        if mutation == "duplicate"
        else getattr(other, inventory)
    )
    assert not verify_project_sql_plan(
        _graft(plan, **{inventory: changed}), *roots
    ).verified


@pytest.mark.parametrize(
    "inventory,field,replacement",
    (
        ("aggregations", "mode", "global"),
        ("aggregations", "keys", "empty"),
        ("aggregations", "results", "empty"),
        ("aggregations", "empty_input", "global_empty"),
        ("group_keys", "position", "bool"),
        ("group_keys", "source", "foreign"),
        ("group_keys", "input", "result"),
        ("group_keys", "result", "input"),
        ("aggregates", "position", "bool"),
        ("aggregates", "source", "foreign"),
        ("aggregates", "arguments", "empty"),
        ("aggregates", "result", "foreign"),
        ("aggregate_projections", "source", "foreign"),
        ("aggregate_projections", "input", "raw"),
        ("aggregate_projections", "export", "foreign"),
        ("aggregate_risks", "source", "foreign"),
        ("aggregate_risks", "aggregation", "foreign"),
    ),
)
def test_aggregate_witness_fields_are_bound(
    aggregation_plans, inventory, field, replacement
):
    roots, plan, _ = aggregation_plans[0]
    other = aggregation_plans[1][1]
    index = 1 if inventory == "aggregates" else 0
    values = getattr(plan, inventory)
    target = values[index]
    changed = {
        "empty": (),
        "bool": True,
        "global": ProjectJoinedAggregationMode.GLOBAL,
        "global_empty": aggregation.ProjectSQLAggregateEmptyInput.ONE_GLOBAL_ROW,
        "foreign": getattr(getattr(other, inventory)[index], field),
        "raw": plan.input_ports[0].ref,
        "input": getattr(target, "input", None),
        "result": getattr(target, "result", None),
    }[replacement]
    mutated = _graft(target, **{field: changed})
    candidate = _graft(
        plan, **{inventory: (*values[:index], mutated, *values[index + 1 :])}
    )
    assert not verify_project_sql_plan(candidate, *roots).verified


@pytest.mark.parametrize(
    "what",
    (
        "predicate_reference",
        "predicate_type",
        "argument_type",
        "site_scope",
        "result_scope",
    ),
)
def test_aggregate_expression_uses_cannot_capture_foreign_values(
    aggregation_plans, what
):
    roots, plan, view = aggregation_plans[0]
    other = aggregation_plans[1][1]
    site = next(
        s
        for s in plan.expression_sites
        if s.role.value
        == ("aggregate_argument" if what == "argument_type" else "satisfying")
    )
    value = next(e for e in plan.expressions if e.site is site and hasattr(e, "port"))
    foreign = next(
        e for e in other.expressions if e.site.role is site.role and hasattr(e, "port")
    )
    if what == "site_scope":
        changed = _graft(site, block=plan.blocks[0].ref)
        candidate = _graft(
            plan,
            expression_sites=tuple(
                changed if s is site else s for s in plan.expression_sites
            ),
        )
    else:
        changes = (
            {"reference": foreign.reference}
            if what == "predicate_reference"
            else {"port": plan.stage_ports[0].ref}
            if what == "result_scope"
            else {"value_type": _graft(foreign.value_type)}
        )
        changed = _graft(value, **changes)
        candidate = _graft(
            plan,
            expressions=tuple(changed if e is value else e for e in plan.expressions),
        )
    assert not verify_project_sql_plan(candidate, *roots).verified
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(_graft(view.verification, plan=candidate))


def test_plan_computed_let_determinant_reads_only_its_own_let_port(tmp_path: Path):
    roots, plan, view = _plan_product(
        tmp_path,
        _ordinary("""    let computed = id + 1
    let other = id + 2
    group by:
        computed
    select:
        computed
        total = count()
        top = max(other)
"""),
    )
    definition = roots[2].definition
    assert isinstance(definition, QueryDef) and definition.let_clause is not None
    computed, other = definition.let_clause.bindings
    (stage,) = view.aggregations
    (key,) = view.group_keys
    source = key.source
    assert type(source) is aggregation.ProjectComputedGroupKeyFact
    assert stage.authority.keys == (source,) and source.binding is computed
    ports = {port.ref: port for port in plan.stage_ports}
    assert ports[key.input].key is computed
    assert ports[key.result].type_evidence is source.value_type
    assert [b.kind.value for b in plan.blocks] == [
        "let",
        "let",
        "aggregate",
        "projection",
    ]
    assert tuple(p.identity.name for p in view.exports) == ("computed", "total", "top")
    foreign = next(
        port
        for port in plan.stage_ports
        if port.block is ports[key.input].block
        and port.kind is ProjectSQLStagePortKind.INPUT
        and port.key is other
    )
    forged = _graft(key, input=foreign.ref)
    assert not verify_project_sql_plan(
        _graft(plan, group_keys=(forged,)), *roots
    ).verified


def _joined_let(source: str, lets: str) -> str:
    return source.replace("    group by:\n", f"{lets}    group by:\n")


def test_plan_joined_computed_determinant_reads_only_its_own_let_port(
    tmp_path: Path,
):
    """S05j: a determinant computed from both JOIN sides reads its LET port."""
    roots, plan, view = _plan_product(
        tmp_path,
        _joined_let(
            _group_source(visible=(("b", "later"),), keys=("later",)),
            "    let later = lhs.id > r.key\n",
        ),
    )
    (stage,) = view.aggregations
    (key,) = view.group_keys
    source = key.source
    assert type(source) is aggregation.ProjectJoinedComputedGroupKeyOccurrence
    assert stage.authority.keys == (source,)
    assert len({id(read.introduction_use) for read in source.field_dependencies}) == 2
    ports = {port.ref: port for port in plan.stage_ports}
    assert ports[key.input].key is source.let_value.occurrence
    assert ports[key.result].type_evidence is source.value_type
    assert tuple(p.identity.name for p in view.exports) == ("b", "total")
    foreign = next(
        port
        for port in plan.stage_ports
        if port.block is ports[key.input].block
        and port.kind is ProjectSQLStagePortKind.INPUT
        and port.key is not source.let_value.occurrence
    )
    forged = _graft(key, input=foreign.ref)
    assert not verify_project_sql_plan(
        _graft(plan, group_keys=(forged,)), *roots
    ).verified


@pytest.mark.parametrize("joined", (False, True))
def test_semantic_group_ordinal_is_not_bool(tmp_path: Path, joined):
    source = (
        _group_source()
        if joined
        else _ordinary(
            "    group by:\n        id\n    select:\n        total = count()\n"
        )
    )
    roots, plan, view = _plan_product(tmp_path, source)
    target = view.group_keys[0].source if joined else view.group_keys[0].reference
    field = "source_ordinal" if joined else "container_ordinal"
    previous = getattr(target, field)
    object.__setattr__(target, field, False)
    try:
        assert not verify_project_sql_plan(plan, *roots).verified
    finally:
        object.__setattr__(target, field, previous)


@pytest.mark.parametrize("joined", (False, True))
def test_satisfying_target_requires_original_output_object(tmp_path: Path, joined):
    body = "    group by:\n        id\n    select:\n        total = sum(value)\n    having:\n        total > 0\n"
    source = _joined_aggregates() if joined else _ordinary(body)
    roots, plan, view = _plan_product(tmp_path / "local", source)
    _, _, other = _plan_product(tmp_path / "foreign", source)
    reference = view.satisfying_uses(view.aggregations[0].ref)[0].reference
    foreign = other.satisfying_uses(other.aggregations[0].ref)[0].reference
    field = "output" if joined else "target_field"
    previous = getattr(reference, field)
    if joined:
        assert isinstance(reference, aggregation.ProjectJoinedSatisfyingOutputReference)
        assert isinstance(foreign, aggregation.ProjectJoinedSatisfyingOutputReference)
        replacement = _graft(foreign.output, item=reference.output.item)
    else:
        assert isinstance(reference, aggregation.ProjectRelationClauseDependencyFact)
        assert isinstance(foreign, aggregation.ProjectRelationClauseDependencyFact)
        replacement = foreign.target_field
    object.__setattr__(reference, field, replacement)
    try:
        assert not verify_project_sql_plan(plan, *roots).verified
    finally:
        object.__setattr__(reference, field, previous)


def test_planning_and_verification_do_not_rebuild_semantics(
    aggregation_plans, monkeypatch
):
    from pietto._project import (
        aggregate_grouped_schema,
        aggregate_grouped_clause_facts,
        project_joined_aggregation,
        project_scalar_namespaces,
    )
    from pietto.semantic import aggregates
    from pietto._project import project_sql_plan_expressions as row

    roots, plan, _ = aggregation_plans[0]

    def forbidden(*args, **kwargs):
        raise AssertionError("Planning or verification rebuilt semantic authority")

    for module, names in (
        (
            aggregate_grouped_schema,
            (
                "semantic_projection_aggregate_result_value_type",
                "build_project_aggregate_grouped_schema_finalization",
            ),
        ),
        (
            aggregate_grouped_clause_facts,
            (
                "check_satisfying_clauses",
                "build_project_aggregate_grouped_clause_readiness",
            ),
        ),
        (
            project_joined_aggregation,
            (
                "_aggregate_attempt",
                "_build_group_protections",
                "_build_grain_linkages",
                "_build_pair_linkages",
                "_require_stage_evidence",
            ),
        ),
        (project_scalar_namespaces, ("resolve_project_joined_namespace_reference",)),
        (aggregates, ("semantic_projection_aggregate_result_value_type",)),
    ):
        for name in names:
            monkeypatch.setattr(module, name, forbidden)
    assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlan)
    for cls in (
        aggregation.ProjectSQLAggregation,
        aggregation.ProjectSQLAggregate,
        aggregation.ProjectSQLGroupKey,
        aggregation.ProjectSQLAggregateProjection,
        aggregation.ProjectSQLAggregateRisk,
    ):
        monkeypatch.setattr(cls, "__init__", forbidden)
    monkeypatch.setattr(row, "scalar_nodes", forbidden)
    monkeypatch.setattr(row, "scalar_children", forbidden)
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified, checked.issues
    assert inspect_project_sql_plan(checked).aggregations is plan.aggregations


@pytest.mark.parametrize(
    "mutation", ("extra_backward", "missing_forward", "foreign_factor", "invented_fd")
)
def test_grouped_grain_and_fd_claims_need_original_premises(tmp_path: Path, mutation):
    from pietto._project.project_grain import ProjectGrainDependencyFact
    from pietto._project.project_ir_relational_properties import ProjectIROutputValueFD
    from pietto._project.project_row_keys import ProjectRowUniquenessStrength

    _, root, entry = _ir_product(
        tmp_path,
        _group_source(keys=("lhs.key",), visible=(("key", "lhs.key"),)).replace(
            "        total = count()\n",
            "        total = count()\n        again = count()\n",
        ),
    )
    context = entry.aggregate_contexts[0]
    properties = next(
        p.relational
        for p in entry.row_properties
        if p.output.occurrence.producer is context.operator.node
    )
    if mutation == "extra_backward":
        extra = ProjectGrainDependencyFact(
            determinants=properties.grain.active,
            dependents=entry.source_properties.grain.active,
        )
        object.__setattr__(
            properties.grain, "dependencies", (*properties.grain.dependencies, extra)
        )
    elif mutation == "missing_forward":
        object.__setattr__(properties.grain, "dependencies", ())
    elif mutation == "foreign_factor":
        object.__setattr__(
            properties.grain, "active", entry.source_properties.grain.active
        )
    else:
        invented = ProjectIROutputValueFD(
            output=properties.output,
            determinants=(properties.value_classes[1],),
            dependents=(properties.value_classes[2],),
            strength=ProjectRowUniquenessStrength.STRICT,
            supports=(context,),
        )
        object.__setattr__(properties, "fds", (*properties.fds, invented))
    assert not verify_project_query_block_ir(root).verified


@pytest.mark.parametrize(
    "role", ("group_key", "aggregate", "aggregate_projection", "aggregate_risk")
)
def test_aggregate_origin_roles_and_demand_sites_are_mandatory(aggregation_plans, role):
    from pietto._project.project_sql_plan import ProjectSQLOriginRole

    roots, plan, _ = aggregation_plans[0]
    index = next(
        i for i, origin in enumerate(plan.origins) if origin.role.value == role
    )
    origin = plan.origins[index]
    changed = _graft(origin, role=ProjectSQLOriginRole.EXPRESSION)
    candidate = _graft(
        plan, origins=(*plan.origins[:index], changed, *plan.origins[index + 1 :])
    )
    assert not verify_project_sql_plan(candidate, *roots).verified
    demand_index = next(
        i for i, demand in enumerate(plan.demands) if demand.subject is origin.subject
    )
    assert not verify_project_sql_plan(
        _graft(
            plan,
            demands=(*plan.demands[:demand_index], *plan.demands[demand_index + 1 :]),
        ),
        *roots,
    ).verified


def test_unknown_aggregate_group_key_fails_closed(tmp_path: Path, monkeypatch):
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownExpression(ast.Expression):
        pass

    _, plan, _ = _plan_product(tmp_path, _group_source())
    original = next(
        value
        for definition in plan.bindings.definitions
        if (value := aggregation.authority(plan.scope.completed, definition.entry))
        is not None
        and value.keys
    )
    key = original.keys[0].item
    with monkeypatch.context() as patch:
        patch.setattr(type(key), "__setattr__", object.__setattr__)
        patch.setattr(key, "key", UnknownExpression(span=key.key.span))
        assert not verification._aggregate_structure(plan)


def test_plan_grouped_composition_reads_hidden_key_and_all_aggregates(tmp_path):
    _, plan, view = _plan_product(
        tmp_path,
        _ordinary("""    group by:
        id
    select:
        label = id + 1
        total = coalesce(sum(value), 0) + id
        direct = count()
        fixed = 7
"""),
    )
    assert len(view.group_keys) == 1
    assert len(view.aggregates) == 2
    assert len(plan.projections) == 3
    assert len(plan.aggregate_projections) == 1
    refs = tuple(
        value
        for value in plan.expressions
        if isinstance(value, aggregation.ProjectSQLResultReference)
    )
    assert len(refs) == 3

    from dataclasses import replace

    for output in view.aggregations[0].authority.outputs:
        fact = aggregation.composition_fact(output)
        if fact is not None and not fact.leaves:
            with pytest.raises(ValueError, match="Global aggregate composition"):
                replace(fact, grouped=False)
