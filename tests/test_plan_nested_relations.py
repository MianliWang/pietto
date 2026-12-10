"""CollectV1 and UnnestV1 in the SQL plan: records, closure, demands and
independent checks."""

from __future__ import annotations

from copy import copy
from dataclasses import replace

import pytest

from pietto._project import project_sql_plan as sql
from pietto._project import project_sql_plan_nested as nested
from pietto._project.model import ProjectResolvedTypeKind, ProjectRowFieldNullability
from pietto._project.project_sql_plan_verification import (
    ProjectSQLPlanVerificationIssue as Issue,
    verify_project_sql_plan,
)
from pietto.ast_nodes import CollectRelationExpr

from _pietto_plan_nested import (
    imported_sources,
    imported_unnest_sources,
    nested_plan,
    nested_roots,
    sources,
)

pytestmark = pytest.mark.ci_workload("general-runtime")

R = sql.ProjectSQLOriginRole


def _graft(value, **changes):
    changed = copy(value)
    for name, item in changes.items():
        object.__setattr__(changed, name, item)
    return changed


def _files(shape):
    if shape == "imported":
        return imported_sources()
    return imported_unnest_sources() if shape == "unnest_imported" else sources(shape)


def _plan(tmp_path, shape):
    files = _files(shape)
    plan = nested_plan(tmp_path / shape, files).plan
    assert type(plan) is sql.ProjectSQLPlan
    return plan


def _definition(plan, ref):
    (value,) = (d for d in plan.bindings.definitions if d.ref is ref)
    return value


def _nested_port(port):
    return (
        port.field.evidence.resolved_type.kind
        is ProjectResolvedTypeKind.NESTED_RELATION
    )


def test_a_joined_read_completes_each_capture_once_in_line_order(tmp_path):
    roots = nested_roots(tmp_path / "p", sources("joined_capture"))
    plan = sql.build_project_sql_plan(*roots)
    assert type(plan) is sql.ProjectSQLPlan and _check(roots, plan).verified
    (value,) = plan.collects
    first, second = value.captures
    for captures in (
        (first,),
        (second, first),
        (first, first),
        (*value.captures, first),
    ):
        changed = _graft(plan, collects=(_graft(value, captures=captures),))
        assert _check(roots, changed).issues == (Issue.STRUCTURE,), captures


def _check(roots, plan):
    return verify_project_sql_plan(plan, *roots)


def test_every_supplied_collect_record_is_checked_independently(tmp_path):
    roots = nested_roots(tmp_path / "parallel", sources("parallel"))
    plan = sql.build_project_sql_plan(*roots)
    assert type(plan) is sql.ProjectSQLPlan and _check(roots, plan).verified
    first, second = plan.collects
    foreign = _plan(tmp_path, "closed").collects[0]
    other = _definition(plan, second.producer)
    (scalar,) = (p for p in plan.exports if not _nested_port(p))
    collects = {
        "deleted": (first,),
        "duplicated": (first, first, second),
        "swapped": (second, first),
        "foreign": (foreign, second),
        "other-children": (
            _graft(first, children=tuple(p.ref for p in other.exports)),
            second,
        ),
        "truncated-children": (_graft(second, children=second.children[:1]), first),
        "swapped-children": (
            first,
            _graft(second, children=second.children[::-1]),
        ),
        "scalar-export": (_graft(first, export=scalar.ref), second),
        "other-use": (_graft(first, use=second.use), second),
        "other-fact": (_graft(first, fact=second.fact), second),
    }
    for name, values in collects.items():
        checked = _check(roots, _graft(plan, collects=values))
        assert checked.issues == (Issue.STRUCTURE,), name


def test_a_rebuilt_producer_field_is_its_element_by_identity_and_type(tmp_path):
    roots = nested_roots(tmp_path / "p", sources("distinct_producer"))
    plan = sql.build_project_sql_plan(*roots)
    assert type(plan) is sql.ProjectSQLPlan and _check(roots, plan).verified
    (value,) = plan.collects
    assert value.fact.nested_type is not None
    (element,) = value.fact.nested_type.element_fields
    (export,) = (p for p in plan.all_exports if p.ref is value.export)
    forged = (
        ("identity", replace(element.identity, name="other")),
        (
            "field",
            replace(element.field, nullability=ProjectRowFieldNullability.NULLABLE),
        ),
        (
            "field",
            replace(element.field, resolved_type=export.field.evidence.resolved_type),
        ),
    )
    for name, item in forged:
        original = getattr(element, name)
        object.__setattr__(element, name, item)
        try:
            assert _check(roots, plan).issues == (Issue.STRUCTURE,), name
        finally:
            object.__setattr__(element, name, original)
    assert _check(roots, plan).verified


def test_a_collect_reading_an_exists_block_use_is_refused(tmp_path):
    files = sources("closed")
    files["main.pietto"] = files["main.pietto"].replace(
        "    from rows\n    select:\n        id\n        nested",
        "    from rows\n    where exists children\n    select:\n        id\n        nested",
    )
    roots = nested_roots(tmp_path / "p", files)
    plan = sql.build_project_sql_plan(*roots)
    assert type(plan) is sql.ProjectSQLPlan and _check(roots, plan).verified
    (value,) = plan.collects
    (exists,) = (
        u
        for u in plan.expression_block_uses
        if type(u.expression) is not CollectRelationExpr
    )
    checked = _check(roots, _graft(plan, collects=(_graft(value, use=exists.ref),)))
    assert checked.issues == (Issue.STRUCTURE,)


def test_captures_projections_demands_and_origins_are_exclusive(tmp_path):
    roots = nested_roots(tmp_path / "top_k", sources("top_k"))
    plan = sql.build_project_sql_plan(*roots)
    assert type(plan) is sql.ProjectSQLPlan and _check(roots, plan).verified
    (value,) = plan.collects
    (capture,) = plan.captures
    for collect in (_graft(value, captures=()), _graft(value, captures=(value.ref,))):
        checked = _check(roots, _graft(plan, collects=(collect,)))
        assert checked.issues == (Issue.STRUCTURE,)
    # A capture completed by anything but its Collect read is refused.
    checked = _check(
        roots, _graft(plan, captures=(_graft(capture, read=plan.expressions[0].ref),))
    )
    assert not checked.verified

    # A ProjectSQLProjection of the nested export is refused.
    (projection,) = (
        p for p in plan.projections if any(p.export is e.ref for e in plan.exports)
    )
    extra = _graft(projection, export=value.export)
    checked = _check(roots, _graft(plan, projections=(*plan.projections, extra)))
    assert not checked.verified

    demands = list(plan.demands)
    positions = [
        i for i, d in enumerate(demands) if type(d) is nested.ProjectSQLCollectionDemand
    ]
    swapped = list(demands)
    swapped[positions[0]], swapped[positions[1]] = (
        swapped[positions[1]],
        swapped[positions[0]],
    )
    deleted = [d for i, d in enumerate(demands) if i != positions[2]]
    for changed in (swapped, deleted):
        checked = _check(roots, _graft(plan, demands=tuple(changed)))
        assert checked.issues == (Issue.DEMANDS,)

    origins = list(plan.origins)
    (position,) = (i for i, o in enumerate(origins) if o.subject is value.ref)
    origins[position] = _graft(origins[position], role=R.PROJECTION)
    checked = _check(roots, _graft(plan, origins=tuple(origins)))
    assert checked.issues == (Issue.ORIGINS,)


def test_an_export_representation_of_a_nested_port_is_refused(tmp_path):
    roots = nested_roots(tmp_path / "p", sources("closed"))
    plan = sql.build_project_sql_plan(*roots)
    assert type(plan) is sql.ProjectSQLPlan
    (value,) = plan.collects
    bindings = plan.bindings
    (port,) = (p for p in bindings.all_exports if p.ref is value.export)
    template = next(
        d
        for d in bindings.demands
        if type(d) is sql.ProjectSQLExportRepresentationDemand
    )
    extra = _graft(
        template,
        subject=port.ref,
        field=port.field,
        logical_type=port.field.evidence.resolved_type,
        nullability=port.field.effective_nullability,
    )
    changed = _graft(bindings, demands=(*bindings.demands, extra))
    checked = _check(roots, _graft(plan, bindings=changed))
    assert checked.issues and not checked.verified


def test_the_producer_order_is_the_one_its_own_boundary_owns(tmp_path):
    roots = nested_roots(tmp_path / "p", sources("parallel"))
    plan = sql.build_project_sql_plan(*roots)
    assert type(plan) is sql.ProjectSQLPlan
    first, second = plan.orders
    checked = _check(roots, _graft(plan, orders=(second, first)))
    assert not checked.verified
    checked = _check(roots, _graft(plan, orders=(first,)))
    assert not checked.verified


# --- UnnestV1 (S06-U, U1-U6) ---

# Each shape's Unnest JOINs, in JOIN order: (kind, its JOIN's position in its
# body, the source binding's position).


def _by_ref(values):
    return {value.ref: value for value in values}


def _unnest_check(tmp_path, shape):
    roots = nested_roots(tmp_path / shape, sources(shape))
    plan = sql.build_project_sql_plan(*roots)
    assert type(plan) is sql.ProjectSQLPlan and _check(roots, plan).verified
    return roots, plan


def test_every_supplied_unnest_record_is_checked_independently(tmp_path):
    roots, plan = _unnest_check(tmp_path, "unnest_two_bodies")
    first, second = plan.unnests
    foreign = _plan(tmp_path, "unnest_cross").unnests[0]
    ports = _by_ref(plan.join_ports)
    (join,) = (j for j in plan.joins if j.ref is first.join)
    left = next(i for i in plan.join_inputs if i.ref is join.inputs[0])
    scalar = next(p for p in left.ports if p is not first.source)
    (other_collect,) = plan.collects
    changed = {
        "deleted": (first,),
        "duplicated": (first, first, second),
        "swapped": (second, first),
        "foreign": (foreign, second),
        "other-join": (_graft(first, join=second.join), second),
        "other-input": (_graft(first, input=join.inputs[0]), second),
        "other-definition": (_graft(first, definition=second.definition), second),
        "scalar-source": (_graft(first, source=scalar), second),
        "other-collect": (_graft(first, collect=first.ref), second),
        "truncated-outputs": (_graft(first, outputs=first.outputs[:1]), second),
        "swapped-outputs": (_graft(first, outputs=first.outputs[::-1]), second),
        "left-outputs": (
            _graft(first, outputs=join.outputs[: len(first.outputs)]),
            second,
        ),
        "other-semantic": (_graft(first, semantic=second.semantic), second),
    }
    assert ports[scalar].field.evidence.name == "id"
    assert other_collect.ref is first.collect is second.collect
    for name, values in changed.items():
        checked = _check(roots, _graft(plan, unnests=values))
        assert checked.issues == (Issue.STRUCTURE,), name


def test_an_inner_unnest_narrows_only_the_elements_its_on_proves(tmp_path):
    roots, plan = _unnest_check(tmp_path, "unnest_inner_nullable")
    (value,) = plan.unnests
    (join,) = (j for j in plan.joins if j.ref is value.join)
    ports = _by_ref(plan.join_ports)
    assert value.semantic.nested_type is not None
    (_, other) = value.semantic.nested_type.element_fields
    assert other.field.nullability is ProjectRowFieldNullability.NULLABLE
    assert ports[value.outputs[1]].field.effective_nullability is (
        ProjectRowFieldNullability.NON_NULL
    )
    # Without the `on` proof the narrowed element is no longer its own.
    condition = join.source.source.condition
    proofs = condition.null_rejections
    assert proofs
    object.__setattr__(condition, "null_rejections", ())
    try:
        assert _check(roots, plan).issues == (Issue.STRUCTURE,)
    finally:
        object.__setattr__(condition, "null_rejections", proofs)
    assert _check(roots, plan).verified


def test_an_unnest_demand_or_origin_out_of_place_is_refused(tmp_path):
    roots, plan = _unnest_check(tmp_path, "unnest_cross")
    (value,) = plan.unnests

    demands = list(plan.demands)
    positions = [
        i
        for i, d in enumerate(demands)
        if type(d) is nested.ProjectSQLCollectionDemand and d.witness is value
    ]
    swapped = list(demands)
    swapped[positions[0]], swapped[positions[1]] = (
        swapped[positions[1]],
        swapped[positions[0]],
    )
    deleted = [d for i, d in enumerate(demands) if i != positions[1]]
    for changed in (swapped, deleted):
        checked = _check(roots, _graft(plan, demands=tuple(changed)))
        assert checked.issues == (Issue.DEMANDS,)

    origins = list(plan.origins)
    (position,) = (i for i, o in enumerate(origins) if o.subject is value.ref)
    for role in (R.JOIN, R.COLLECT):
        changed = list(origins)
        changed[position] = _graft(origins[position], role=role)
        checked = _check(roots, _graft(plan, origins=tuple(changed)))
        assert checked.issues == (Issue.ORIGINS,), role


def test_an_unnest_read_by_another_input_use_is_refused(tmp_path):
    roots, plan = _unnest_check(tmp_path, "unnest_cross")
    (value,) = plan.unnests
    (join,) = (j for j in plan.joins if j.ref is value.join)
    right = next(i for i in plan.join_inputs if i.ref is value.input)
    # The JOIN's own binding is the only input use of an Unnest's rows.
    changed = _graft(right, binding_use=None)
    inputs = tuple(changed if i is right else i for i in plan.join_inputs)
    checked = _check(roots, _graft(plan, join_inputs=inputs))
    assert not checked.verified
    assert join.inputs[1] is right.ref
