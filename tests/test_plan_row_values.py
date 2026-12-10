"""Contextual row planning through real completion, IR and runtime inspection."""

from pathlib import Path
from typing import Any, cast

import pytest

from pietto._project.project_query_block_ir import ProjectIRReusedEffectiveOutput
from _pietto_plan_selected import _roots


from dataclasses import replace
from types import MappingProxyType

from pietto._project import project_sql_plan_expressions as row
from pietto._project.project_sql_plan import (
    ProjectSQLPlan,
    ProjectSQLPlanUnavailable,
    build_project_sql_plan,
)
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from _pietto_plan_selected import _graft
from _pietto_plan_row import _source, ROW_BODY


def _product(path: Path, source: str):
    roots = _roots(path, source)
    assert roots[0].ok, roots[0].diagnostics
    plan = build_project_sql_plan(*roots)
    assert isinstance(plan, ProjectSQLPlan), getattr(plan, "blockers", ())
    verification = verify_project_sql_plan(plan, *roots)
    assert verification.verified, verification.issues
    return roots, plan, inspect_project_sql_plan(verification)


@pytest.fixture(scope="module")
def row_plans(tmp_path_factory: pytest.TempPathFactory):
    return tuple(
        _product(tmp_path_factory.mktemp("row-plan"), _source(ROW_BODY))
        for _ in range(2)
    )


@pytest.mark.parametrize(
    "section",
    (
        "expression_sites",
        "expressions",
        "operands",
        "stage_ports",
        "let_values",
        "filters",
    ),
)
@pytest.mark.parametrize("change", ("empty", "omit", "duplicate", "reverse", "foreign"))
def test_complete_row_inventory_mutations(row_plans, section: str, change: str) -> None:
    roots, plan, _ = row_plans[0]
    foreign = row_plans[1][1]
    values = getattr(plan, section)
    altered = {
        "empty": (),
        "omit": values[1:],
        "duplicate": (*values, values[0]),
        "reverse": tuple(reversed(values)) if len(values) > 1 else (*values, values[0]),
        "foreign": getattr(foreign, section),
    }[change]
    candidate = _graft(plan, **{section: altered})
    checked = verify_project_sql_plan(candidate, *roots)
    assert not checked.verified, (section, change)
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(
            _graft(verify_project_sql_plan(plan, *roots), plan=candidate)
        )


@pytest.mark.parametrize(
    "mutation",
    (
        "site_owner",
        "site_scope",
        "site_input",
        "site_evidence",
        "site_prefix",
        "site_role",
        "foreign_type",
        "other_expression",
        "operand_child",
        "operand_order",
        "reference_fact",
        "old_scope_capture",
        "raw_input_capture",
        "reference_symbol",
        "helper_source",
        "helper_key",
        "helper_type",
        "helper_kind",
        "block_predecessor",
        "block_exports",
        "duplicate_definition",
        "filter_retention",
        "filter_predicate",
        "helper_visible",
    ),
)
def test_context_and_field_level_corruptions(row_plans, mutation: str) -> None:
    roots, plan, _ = row_plans[0]
    foreign = row_plans[1][1]

    def changed(section, index, **fields):
        values = getattr(plan, section)
        return _graft(
            plan,
            **{
                section: (
                    *values[:index],
                    _graft(values[index], **fields),
                    *values[index + 1 :],
                )
            },
        )

    reference_index = next(
        i
        for i, e in enumerate(plan.expressions)
        if isinstance(e, row.ProjectSQLReference)
        and e.site.role is row.ProjectSQLExpressionRole.SELECT
    )
    reference = plan.expressions[reference_index]
    assert isinstance(reference, row.ProjectSQLReference)
    helper_index = next(
        i for i, p in enumerate(plan.stage_ports) if p.ref is plan.let_values[0].port
    )
    mutations = {
        "site_owner": lambda: changed(
            "expression_sites", 0, owner=foreign.scope.selected_owner
        ),
        "site_scope": lambda: changed("expression_sites", 0, block=plan.blocks[-1].ref),
        "site_input": lambda: changed(
            "expression_sites", 0, input_schema=foreign.expression_sites[0].input_schema
        ),
        "site_evidence": lambda: changed(
            "expression_sites", 0, evidence=foreign.expression_sites[0].evidence
        ),
        "site_prefix": lambda: changed(
            "expression_sites", 0, let_prefix=plan.expression_sites[2].let_prefix
        ),
        "site_role": lambda: changed(
            "expression_sites", 0, role=row.ProjectSQLExpressionRole.SELECT
        ),
        "foreign_type": lambda: changed(
            "expressions", 0, value_type=replace(plan.expressions[0].value_type)
        ),
        "other_expression": lambda: changed(
            "expressions", 0, expression=foreign.expressions[0].expression
        ),
        "operand_child": lambda: changed("operands", 0, child=plan.expressions[-1].ref),
        "operand_order": lambda: changed("operands", 0, position=1),
        "reference_fact": lambda: changed(
            "expressions",
            reference_index,
            reference=foreign.expressions[reference_index].reference,
        ),
        "old_scope_capture": lambda: changed(
            "expressions", reference_index, port=plan.let_values[1].port
        ),
        "raw_input_capture": lambda: changed(
            "expressions", reference_index, port=plan.input_ports[0].ref
        ),
        "reference_symbol": lambda: changed(
            "expressions", reference_index, symbol=plan.symbols[0]
        ),
        "helper_source": lambda: changed(
            "stage_ports", helper_index, source=plan.input_ports[0].ref
        ),
        "helper_key": lambda: changed(
            "stage_ports", helper_index, key=plan.let_values[1].site.occurrence
        ),
        "helper_type": lambda: changed(
            "stage_ports",
            helper_index,
            type_evidence=foreign.stage_ports[helper_index].type_evidence,
        ),
        "helper_kind": lambda: changed(
            "stage_ports", helper_index, kind=row.ProjectSQLStagePortKind.INPUT
        ),
        "block_predecessor": lambda: changed(
            "blocks", 2, predecessor=plan.input_uses[0].ref
        ),
        "block_exports": lambda: changed("blocks", 1, exports=plan.blocks[0].exports),
        "duplicate_definition": lambda: changed(
            "let_values", 1, expression=plan.let_values[0].expression
        ),
        "filter_retention": lambda: changed("filters", 0, retention_effects=()),
        "filter_predicate": lambda: changed(
            "filters", 0, predicate=plan.let_values[0].expression
        ),
        "helper_visible": lambda: _graft(
            plan, exports=(*plan.exports, plan.stage_ports[helper_index])
        ),
    }
    candidate = mutations[mutation]()
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation


def test_every_new_origin_and_demand_is_mandatory(row_plans) -> None:
    roots, plan, _ = row_plans[0]
    for section, prefix in (
        ("origins", len(plan.bindings.origins)),
        ("demands", len(plan.bindings.demands)),
    ):
        values = getattr(plan, section)
        for i in range(prefix, len(values)):
            omitted = _graft(plan, **{section: (*values[:i], *values[i + 1 :])})
            assert not verify_project_sql_plan(omitted, *roots).verified, (section, i)
            item = values[i]
            wrong = (
                _graft(item, role=plan.origins[0].role)
                if section == "origins"
                else _graft(item, subject=plan.sources[0].ref)
            )
            candidate = _graft(
                plan, **{section: (*values[:i], wrong, *values[i + 1 :])}
            )
            assert not verify_project_sql_plan(candidate, *roots).verified, (section, i)


def test_missing_or_foreign_contextual_evidence_cannot_remain_positive(
    row_plans,
) -> None:
    roots, plan, _ = row_plans[0]
    _, foreign, _ = row_plans[1]
    evidence = plan.projections[0].site.evidence
    for field, replacement in (
        ("expression_value_types", MappingProxyType({})),
        (
            "expression_value_types",
            foreign.projections[0].site.evidence.expression_value_types,
        ),
        ("input_schema", foreign.projections[0].site.evidence.input_schema),
        ("let_scope", foreign.projections[0].site.evidence.let_scope),
    ):
        original = getattr(evidence, field)
        object.__setattr__(evidence, field, replacement)
        try:
            assert isinstance(
                build_project_sql_plan(*roots), ProjectSQLPlanUnavailable
            ), field
            assert not verify_project_sql_plan(plan, *roots).verified, field
        finally:
            object.__setattr__(evidence, field, original)
    assert verify_project_sql_plan(plan, *roots).verified


def test_unknown_scalar_child_fails_closed() -> None:
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    with pytest.raises(ValueError, match="Unsupported scalar expression"):
        row.scalar_children(
            UnknownExpression(
                span=ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
            )
        )


def test_unknown_scalar_terminal_fails_closed() -> None:
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    unknown = UnknownExpression(
        span=ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    )
    with pytest.raises(ValueError, match="Unsupported scalar expression"):
        row.scalar_nodes(unknown, leaves=(unknown,))


def test_unknown_row_expression_fails_verification() -> None:
    from types import SimpleNamespace

    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownExpression(ast.Expression):
        pass

    span = ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    site = SimpleNamespace(
        ref=object(),
        references=(),
        evidence=None,
        occurrence=SimpleNamespace(expression=UnknownExpression(span=span)),
    )
    plan = SimpleNamespace(expressions=())
    assert verification._row_expressions(plan, ((site, ()),), {}, {}) is False


def test_exact_stage_queries_and_no_construction_in_readers(
    row_plans, monkeypatch: pytest.MonkeyPatch
) -> None:
    import pietto._project.project_sql_plan as planning
    import pietto._project.module_semantic_fact_preservation as facts
    import pietto._project.let_scope_facts as lets
    import pietto._project.project_completed_semantics as completed
    import pietto._project.project_query_block_ir as ir
    import pietto.semantic.expressions as semantic

    roots, plan, view = row_plans[0]
    foreign = row_plans[1][1]
    for symbol in view.stage_context(plan.blocks[-1].ref).symbols:
        with pytest.raises(ValueError, match="scope"):
            view.stage_context(plan.blocks[0].ref).lookup(symbol.ref)
    with pytest.raises(ValueError, match="belong"):
        view.expression(foreign.expressions[0].ref)
    with pytest.raises(ValueError, match="belong"):
        view.stage_context(foreign.blocks[0].ref)

    def forbidden(*args, **kwargs):
        raise AssertionError("semantic construction or allocation was invoked")

    for module, names in (
        (
            facts,
            (
                "_select_facts",
                "_where_fact",
                "_expression_reference_facts",
                "infer_row_expression",
            ),
        ),
        (
            lets,
            ("analyze_relation_let_bindings", "build_project_relation_let_scope_facts"),
        ),
        (
            completed,
            ("build_project_completed_semantic_result", "_completed_row_references"),
        ),
        (ir, ("build_project_query_block_ir",)),
        (semantic, ("infer_row_expression",)),
    ):
        for name in names:
            monkeypatch.setattr(module, name, forbidden)
    fresh = build_project_sql_plan(*roots)
    assert isinstance(fresh, ProjectSQLPlan)
    monkeypatch.setattr(planning, "build_project_sql_plan", forbidden)
    monkeypatch.setattr(planning, "build_project_sql_bindings", forbidden)
    monkeypatch.setattr(planning, "_blockers", forbidden)
    monkeypatch.setattr(row, "scalar_nodes", forbidden)
    monkeypatch.setattr(row, "scalar_children", forbidden)
    checked = verify_project_sql_plan(fresh, *roots)
    assert checked.verified, checked.issues
    assert inspect_project_sql_plan(checked).plan is fresh


@pytest.mark.parametrize(
    "mutation", ("let_type_disagreement", "missing_reference", "wrong_input_state")
)
def test_contextual_admission_rejects_inconsistent_retained_evidence(
    row_plans, mutation: str
) -> None:
    roots, plan, _ = row_plans[0]
    scope = plan.expression_sites[0].let_scope
    target, field, replacement = {
        "let_type_disagreement": (
            scope,
            "value_types",
            MappingProxyType(
                {**scope.value_types, "a": replace(scope.value_types["a"])}
            ),
        ),
        "missing_reference": (plan.projections[0].semantic, "references", ()),
        "wrong_input_state": (
            scope,
            "input_state",
            row_plans[1][1].expression_sites[0].let_scope.input_state,
        ),
    }[mutation]
    old = getattr(target, field)
    object.__setattr__(target, field, replacement)
    try:
        assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlanUnavailable)
        assert not verify_project_sql_plan(plan, *roots).verified
    finally:
        object.__setattr__(target, field, old)


def test_generated_blocks_partition_the_logical_operator_ledger(row_plans) -> None:
    roots, plan, view = row_plans[0]
    assert [
        [operator.kind.value for operator in block.operators] for block in view.blocks
    ] == [
        ["relation_input"],
        [],
        ["row_filter"],
        ["final_projection"],
    ]
    entry = view.blocks[0].selected
    assert isinstance(entry, ProjectIRReusedEffectiveOutput)
    original = entry.semantic_entry.fragment.logical_stage.operators
    actual = tuple(operator for block in view.blocks for operator in block.operators)
    assert len(actual) == len(original) and all(
        a is b for a, b in zip(actual, original, strict=True)
    )
    wrong = _graft(plan.blocks[1], operators=original)
    candidate = _graft(plan, blocks=(plan.blocks[0], wrong, *plan.blocks[2:]))
    assert not verify_project_sql_plan(candidate, *roots).verified


@pytest.mark.parametrize(
    ("role", "field"),
    (
        ("let", "container_ordinal"),
        ("let", "dependency_ordinal"),
        ("where", "container_ordinal"),
        ("where", "dependency_ordinal"),
        ("select", "container_ordinal"),
        ("select", "dependency_ordinal"),
        ("let", "binding_ordinal"),
        ("select", "selected_output_ordinal"),
    ),
)
def test_contextual_ordinals_require_ints_in_admission_and_verification(
    row_plans, role: str, field: str
) -> None:
    roots, plan, _ = row_plans[0]
    site = next(s for s in plan.expression_sites if s.role.value == role)
    if field == "binding_ordinal":
        target = site.evidence
    elif field == "selected_output_ordinal":
        target = plan.projections[0].semantic
    else:
        target = site.references[0]
    original = getattr(target, field)
    assert type(original) is int and original == 0
    verified = verify_project_sql_plan(plan, *roots)
    assert verified.verified
    object.__setattr__(target, field, False)
    try:
        assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlanUnavailable)
        assert not verify_project_sql_plan(plan, *roots).verified
        with pytest.raises(ValueError, match="VERIFIED"):
            inspect_project_sql_plan(verified)
    finally:
        object.__setattr__(target, field, original)
    assert verify_project_sql_plan(plan, *roots).verified


EXISTS_SOURCE = """shape Row:
    id: Int
    key: Int | None
source rows: Row = postgres.table("rows")
source tags: Row = postgres.table("tags")
query flagged:
    from tags
    select:
        id
query result:
    let picked:
        from tags
        where id > 0
        select:
            id
    from rows
    where exists picked and not exists flagged
    select:
        id
"""


@pytest.fixture
def exists_plan(tmp_path: Path):
    return _product(tmp_path, EXISTS_SOURCE)


def _block_reads(plan, uses):
    bindings = _graft(plan.bindings, expression_block_uses=uses)
    return _graft(plan, bindings=bindings, expression_block_uses=uses)


@pytest.mark.parametrize(
    "mutation",
    ("deleted", "inner_source", "forged_producer", "swapped_reads", "edge_swap"),
)
def test_expression_block_uses_cannot_be_dropped_forged_or_swapped(
    exists_plan, mutation: str
) -> None:
    roots, plan, view = exists_plan
    reads = plan.expression_block_uses
    assert [r.edge.use.target.definition.name for r in reads] == ["picked", "flagged"]
    assert [s.declaration.name for s in plan.sources] == ["rows", "tags"]
    exists = [e for e in plan.expressions if type(e) is row.ProjectSQLRelationExists]
    assert [e.use for e in exists] == [r.ref for r in reads]
    if mutation == "deleted":
        candidate = _block_reads(plan, ())
    elif mutation == "inner_source":
        kept = plan.sources[:1]
        bindings = _graft(plan.bindings, sources=kept)
        candidate = _graft(plan, bindings=bindings, sources=kept)
    elif mutation == "forged_producer":
        other = next(
            d.ref
            for d in plan.bindings.definitions
            if d.entry.owner.definition.name == "rows"
        )
        candidate = _block_reads(plan, (_graft(reads[0], producer=other), reads[1]))
    elif mutation == "swapped_reads":
        swapped = {
            id(exists[0]): _graft(exists[0], use=exists[1].use),
            id(exists[1]): _graft(exists[1], use=exists[0].use),
        }
        candidate = _graft(
            plan,
            expressions=tuple(swapped.get(id(e), e) for e in plan.expressions),
        )
    else:
        candidate = _block_reads(
            plan,
            (
                _graft(reads[0], edge=reads[1].edge),
                _graft(reads[1], edge=reads[0].edge),
            ),
        )
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation


SCALAR_SOURCE = """shape Row:
    id: Int
    key: Int | None
source rows: Row = postgres.table("rows")
source tags: Row = postgres.table("tags")
query result:
    let picked:
        from tags
        select:
            id
            key
    from rows
    where id == scalar picked.id
    select:
        id
        k = scalar tags.key
"""


@pytest.mark.parametrize("mutation", ("non_null", "other_type", "swapped_reads"))
def test_a_scalar_read_leaf_keeps_its_column_type_and_block_use(
    tmp_path: Path, mutation: str
) -> None:
    from pietto.semantic.model import EffectiveNullability, ValueType

    roots, plan, _ = _product(tmp_path, SCALAR_SOURCE)
    reads = plan.expression_block_uses
    scalars = [e for e in plan.expressions if type(e) is row.ProjectSQLRelationScalar]
    assert [e.use for e in scalars] == [r.ref for r in reads]
    assert [r.edge.column for r in reads] == [0, 1]
    assert [e.value_type.nullability for e in scalars] == [
        EffectiveNullability.NULLABLE
    ] * 2
    first = scalars[0]
    if mutation == "non_null":
        changed = {
            id(first): _graft(
                first,
                value_type=ValueType(
                    first.value_type.resolved_type, EffectiveNullability.NON_NULL
                ),
            )
        }
    elif mutation == "other_type":
        bool_type = next(
            e.value_type
            for e in plan.expressions
            if type(e) is row.ProjectSQLComparison
        )
        changed = {id(first): _graft(first, value_type=bool_type)}
    else:
        changed = {
            id(scalars[0]): _graft(scalars[0], use=scalars[1].use),
            id(scalars[1]): _graft(scalars[1], use=scalars[0].use),
        }
    candidate = _graft(
        plan, expressions=tuple(changed.get(id(e), e) for e in plan.expressions)
    )
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation


MEMBERSHIP_SOURCE = """shape Row:
    id: Int
    key: Int | None
source rows: Row = postgres.table("rows")
source tags: Row = postgres.table("tags")
query keys:
    from tags
    select:
        key
query result:
    let picked:
        from tags
        where id > 0
        select:
            id
    from rows
    where id in picked
    select:
        id
        f = key not in keys
"""


@pytest.mark.parametrize(
    "mutation", ("swapped_reads", "nullability", "left_value", "existence")
)
def test_membership_leaves_cannot_be_swapped_or_retyped(
    tmp_path: Path, mutation: str
) -> None:
    from pietto.semantic.model import EffectiveNullability, ValueType

    roots, plan, view = _product(tmp_path, MEMBERSHIP_SOURCE)
    reads = [e for e in plan.expressions if type(e) is row.ProjectSQLRelationMembership]
    assert [(e.expression.negated, e.use) for e in reads] == [
        (False, plan.expression_block_uses[0].ref),
        (True, plan.expression_block_uses[1].ref),
    ]
    first, second = reads
    if mutation == "swapped_reads":
        changed = {
            id(first): _graft(first, use=second.use),
            id(second): _graft(second, use=first.use),
        }
    elif mutation == "nullability":
        # A well-formed Bool type, but three-valued membership is never non-NULL.
        changed = {
            id(first): _graft(
                first,
                value_type=ValueType(
                    first.value_type.resolved_type, EffectiveNullability.NON_NULL
                ),
            )
        }
    elif mutation == "left_value":
        changed = {id(first): _graft(first, value=second.value)}
    else:
        changed = {
            id(first): row.ProjectSQLRelationExists(
                ref=first.ref,
                site=first.site,
                value_type=first.value_type,
                expression=cast(Any, first.expression),
                use=first.use,
            )
        }
    candidate = _graft(
        plan,
        expressions=tuple(changed.get(id(e), e) for e in plan.expressions),
    )
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation
    assert verify_project_sql_plan(plan, *roots).verified


CAPTURE_SOURCE = """shape Row:
    id: Int
    key: Int | None
source rows: Row = postgres.table("rows")
source tags: Row = postgres.table("tags")
query result:
    let matched:
        capture r
        capture rows
        from tags
        where tags.key == r.key and tags.id == rows.id
        select:
            id
    from rows
    let r = tags
    left join r on rows.id == r.id
    where exists matched
    select:
        id = rows.id
"""


@pytest.mark.parametrize(
    "mutation",
    (
        "deleted",
        "swapped_ports",
        "other_field_position",
        "other_capture",
        "forged_block",
    ),
)
def test_capture_records_and_captured_reads_cannot_be_forged(
    tmp_path: Path, mutation: str
) -> None:
    roots, plan, _view = _product(tmp_path, CAPTURE_SOURCE)
    right, left = plan.captures
    assert (right.use.clause.name, left.use.clause.name) == ("r", "rows")
    reads = [e for e in plan.expressions if type(e) is row.ProjectSQLCapturedField]
    assert [(e.expression.capture, e.position) for e in reads] == [
        ("r", 3),
        ("rows", 0),
    ]
    if mutation == "deleted":
        candidate = _graft(plan, captures=(left,))
    elif mutation == "swapped_ports":
        candidate = _graft(
            plan,
            captures=(_graft(right, ports=left.ports), _graft(left, ports=right.ports)),
        )
    elif mutation == "other_field_position":
        forged = _graft(reads[0], position=2)
        candidate = _graft(
            plan,
            expressions=tuple(forged if e is reads[0] else e for e in plan.expressions),
        )
    elif mutation == "other_capture":
        forged = _graft(reads[1], capture=right.ref)
        candidate = _graft(
            plan,
            expressions=tuple(forged if e is reads[1] else e for e in plan.expressions),
        )
    else:
        other = next(b.ref for b in plan.blocks if b.ref is not right.block)
        candidate = _graft(plan, captures=(_graft(right, block=other), left))
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation


# Phase70 S14: a scalar read in SELECT and a NOT IN read in WHERE of two
# capturing lets; each capture record names its own read, block and ports.
SCALAR_IN_CAPTURE_SOURCE = """shape Row:
    id: Int
    key: Int | None
source rows: Row = postgres.table("rows")
source tags: Row = postgres.table("tags")
query result:
    let matched:
        capture rows
        from tags
        where tags.key == rows.key
        select:
            id
            key
    let other:
        capture rows
        from tags
        where tags.id == rows.id
        select:
            id
    from rows
    where rows.id not in other
    select:
        id = rows.id
        k = scalar matched.key
"""


@pytest.mark.parametrize(
    "mutation", ("swapped_reads", "swapped_blocks", "swapped_ports")
)
def test_scalar_and_in_capture_records_cannot_be_swapped(
    tmp_path: Path, mutation: str
) -> None:
    roots, plan, _view = _product(tmp_path, SCALAR_IN_CAPTURE_SOURCE)
    scalar, membership = plan.captures
    expressions = {e.ref: e for e in plan.expressions}
    assert type(expressions[scalar.read]) is row.ProjectSQLRelationScalar
    assert type(expressions[membership.read]) is row.ProjectSQLRelationMembership
    assert scalar.block is not membership.block
    swaps = {
        "swapped_reads": ("read", membership.read, scalar.read),
        "swapped_blocks": ("block", membership.block, scalar.block),
        "swapped_ports": ("ports", membership.ports, scalar.ports),
    }
    name, first, second = swaps[mutation]
    candidate = _graft(
        plan,
        captures=(
            _graft(scalar, **{name: first}),
            _graft(membership, **{name: second}),
        ),
    )
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation
    assert verify_project_sql_plan(plan, *roots).verified


# Owner decision 2026-10-15 (D70.05): the let read by `scalar` ends in ORDER BY
# and LIMIT. Its result boundaries belong to that let's own definition, its
# capture record is unchanged, and a valid-looking graft of either is refused.
ORDERED_CAPTURE_SOURCE = SCALAR_IN_CAPTURE_SOURCE.replace(
    "            key\n    let other:",
    "            key\n        order by:\n            id desc\n        limit 1\n"
    "    let other:",
)


@pytest.mark.parametrize("mutation", ("limit_value", "limit_bound", "other_let"))
def test_an_ordered_capturing_let_keeps_its_result_bounds_in_the_plan(
    tmp_path: Path, mutation: str
) -> None:
    roots, plan, _view = _product(tmp_path, ORDERED_CAPTURE_SOURCE)
    scalar, membership = plan.captures
    expressions = {e.ref: e for e in plan.expressions}
    assert type(expressions[scalar.read]) is row.ProjectSQLRelationScalar
    assert [
        b.kind.value for b in plan.result_boundaries if b.definition is scalar.inner
    ] == ["relation_ordering", "limit"]
    assert not [b for b in plan.result_boundaries if b.definition is membership.inner]
    (limit,) = plan.result_limits
    assert limit.value == 1
    if mutation == "other_let":
        # The ORDER BY and LIMIT moved to the other capturing let.
        candidate = _graft(
            plan,
            result_boundaries=tuple(
                _graft(b, definition=membership.inner) for b in plan.result_boundaries
            ),
        )
    else:
        changed = {
            "limit_value": {"value": 2},
            "limit_bound": {"row_count_upper_bound": 2},
        }
        candidate = _graft(plan, result_limits=(_graft(limit, **changed[mutation]),))
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation
    assert verify_project_sql_plan(plan, *roots).verified


# Phase70 S12: the JOIN's right input reads the let LATERAL; each capture record
# names that input and the JOIN's own left input ports.
LATERAL_SOURCE = CAPTURE_SOURCE.replace(
    "    where exists matched\n",
    "    let m = matched\n    cross join m\n",
)


@pytest.mark.parametrize(
    "mutation",
    (
        "deleted",
        "swapped_ports",
        "left_input_read",
        "other_join",
        "right_input_ports",
    ),
)
def test_lateral_capture_records_cannot_be_forged(
    tmp_path: Path, mutation: str
) -> None:
    roots, plan, _view = _product(tmp_path, LATERAL_SOURCE)
    right, left = plan.captures
    assert (right.use.clause.name, left.use.clause.name) == ("r", "rows")
    lateral, first = plan.joins[1], plan.joins[0]
    inputs = {i.ref: i for i in plan.join_inputs}
    assert right.read is left.read is lateral.inputs[1]
    assert right.block is left.block is lateral.ref
    assert set(right.ports) | set(left.ports) == set(inputs[lateral.inputs[0]].ports)
    if mutation == "deleted":
        candidate = _graft(plan, captures=(left,))
    elif mutation == "swapped_ports":
        candidate = _graft(
            plan,
            captures=(_graft(right, ports=left.ports), _graft(left, ports=right.ports)),
        )
    elif mutation == "left_input_read":
        candidate = _graft(plan, captures=(_graft(right, read=lateral.inputs[0]), left))
    elif mutation == "other_join":
        candidate = _graft(plan, captures=(_graft(right, block=first.ref), left))
    else:
        candidate = _graft(
            plan,
            captures=(_graft(right, ports=inputs[lateral.inputs[1]].ports[:2]), left),
        )
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation
