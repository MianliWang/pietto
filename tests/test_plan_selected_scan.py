"""Real selected scan/projection planning and exact-root corruption controls."""

from pathlib import Path
from dataclasses import replace

import pytest


from pietto._project.project_query_block_ir_verification import (
    build_project_query_block_ir_analysis_bundle,
    verify_project_query_block_ir,
)
from _pietto_plan_selected import _graft, _roots, _source
from pietto._project.project_sql_plan import (
    ProjectSQLPlan,
    ProjectSQLPlanUnavailable,
    ProjectSQLPlanRefKind,
    ProjectSQLOriginRole,
    ProjectSQLExportRepresentationDemand,
    build_project_sql_plan,
    build_project_sql_bindings,
    ProjectSQLBindings,
)
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from pietto._project.project_sql_plan_portable import (
    build_project_sql_plan_portable,
    verify_project_sql_plan_portable,
)


@pytest.fixture(scope="module")
def plans(tmp_path_factory: pytest.TempPathFactory):
    roots = tuple(
        _roots(tmp_path_factory.mktemp("sql-plan"), _source()) for _ in range(2)
    )
    results = tuple(build_project_sql_plan(*r) for r in roots)
    assert all(isinstance(p, ProjectSQLPlan) for p in results)
    return roots, results


@pytest.mark.parametrize(
    "section",
    (
        "sources",
        "blocks",
        "input_uses",
        "source_ports",
        "input_ports",
        "exports",
        "projections",
        "origins",
        "demands",
    ),
)
@pytest.mark.parametrize("change", ("omit", "duplicate", "foreign", "reverse"))
def test_complete_inventory_mutations(plans, section: str, change: str) -> None:
    roots, (plan, foreign) = plans
    original = getattr(plan, section)
    changed = {
        "omit": original[1:],
        "duplicate": (*original, original[0]),
        "foreign": getattr(foreign, section),
        "reverse": tuple(reversed(original))
        if len(original) > 1
        else (*original, original[0]),
    }[change]
    candidate = _graft(plan, **{section: changed})
    checked = verify_project_sql_plan(candidate, *roots[0])
    assert not checked.verified, (section, change)
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(checked)


@pytest.mark.parametrize(
    "mutation",
    (
        "source_declaration",
        "source_connector",
        "source_module",
        "selected_entry",
        "foreign_edge",
        "missing_producer",
        "cycle",
        "wrong_port_owner",
        "source_as_final",
        "foreign_final_identity",
        "equal_final_identity",
        "source_field",
        "projection_evidence",
        "projection_source",
        "projection_input",
        "projection_export",
        "origin_role",
        "origin_cause",
        "origin_evidence",
        "origin_subject",
        "origin_antecedent",
        "demand_subject",
        "demand_type",
        "demand_nullability",
        "demand_origin",
        "demand_source",
        "ref_scope",
        "ref_kind",
        "ref_bool_position",
    ),
)
def test_coherent_looking_field_level_grafts(plans, mutation: str) -> None:
    roots, (plan, foreign) = plans
    sources, blocks, uses = plan.sources, plan.blocks, plan.input_uses
    exports, projections, origins, demands = (
        plan.exports,
        plan.projections,
        plan.origins,
        plan.demands,
    )
    assert isinstance(demands[1], ProjectSQLExportRepresentationDemand)
    assert isinstance(demands[2], ProjectSQLExportRepresentationDemand)
    changes = {
        "source_declaration": (
            "sources",
            (_graft(sources[0], declaration=foreign.sources[0].declaration),),
        ),
        "source_connector": (
            "sources",
            (_graft(sources[0], connector=foreign.sources[0].connector),),
        ),
        "source_module": (
            "sources",
            (_graft(sources[0], module=foreign.sources[0].module),),
        ),
        "selected_entry": (
            "blocks",
            (_graft(blocks[0], selected=foreign.blocks[0].selected),),
        ),
        "foreign_edge": (
            "input_uses",
            (_graft(uses[0], edge=foreign.input_uses[0].edge),),
        ),
        "missing_producer": ("input_uses", (_graft(uses[0], producer=None),)),
        "cycle": ("input_uses", (_graft(uses[0], producer=blocks[0].ref),)),
        "wrong_port_owner": (
            "exports",
            (_graft(exports[0], owner=sources[0].ref), exports[1]),
        ),
        "source_as_final": (
            "exports",
            (_graft(exports[0], identity=plan.source_ports[1].identity), exports[1]),
        ),
        "foreign_final_identity": (
            "exports",
            (_graft(exports[0], identity=foreign.exports[0].identity), exports[1]),
        ),
        "equal_final_identity": (
            "exports",
            (_graft(exports[0], identity=replace(exports[0].identity)), exports[1]),
        ),
        "source_field": (
            "exports",
            (_graft(exports[0], field=plan.source_ports[1].field), exports[1]),
        ),
        "projection_evidence": (
            "projections",
            (
                _graft(projections[0], semantic=foreign.projections[0].semantic),
                projections[1],
            ),
        ),
        "projection_source": (
            "projections",
            (
                _graft(projections[0], source_port=plan.source_ports[0].ref),
                projections[1],
            ),
        ),
        "projection_input": (
            "projections",
            (
                _graft(projections[0], input_port=plan.input_ports[0].ref),
                projections[1],
            ),
        ),
        "projection_export": (
            "projections",
            (_graft(projections[0], export=exports[1].ref), projections[1]),
        ),
        "origin_role": (
            "origins",
            (_graft(origins[0], role=ProjectSQLOriginRole.EXPORT), *origins[1:]),
        ),
        "origin_cause": (
            "origins",
            (_graft(origins[0], cause=foreign.origins[0].cause), *origins[1:]),
        ),
        "origin_evidence": (
            "origins",
            (_graft(origins[0], evidence=foreign.origins[0].evidence), *origins[1:]),
        ),
        "origin_subject": (
            "origins",
            (_graft(origins[0], subject=sources[0].ref), *origins[1:]),
        ),
        "origin_antecedent": (
            "origins",
            (*origins[:2], _graft(origins[2], antecedents=()), *origins[3:]),
        ),
        "demand_subject": (
            "demands",
            (demands[0], _graft(demands[1], subject=exports[1].ref), *demands[2:]),
        ),
        "demand_type": (
            "demands",
            (
                demands[0],
                _graft(demands[1], logical_type=replace(demands[1].logical_type)),
                *demands[2:],
            ),
        ),
        "demand_nullability": (
            "demands",
            (
                demands[0],
                _graft(demands[1], nullability=demands[2].nullability),
                *demands[2:],
            ),
        ),
        "demand_origin": (
            "demands",
            (_graft(demands[0], origin=origins[0].ref), *demands[1:]),
        ),
        "demand_source": (
            "demands",
            (_graft(demands[0], source=foreign.sources[0]), *demands[1:]),
        ),
        "ref_scope": (
            "exports",
            (
                _graft(exports[0], ref=_graft(exports[0].ref, scope=foreign.scope)),
                exports[1],
            ),
        ),
        "ref_kind": (
            "exports",
            (
                _graft(
                    exports[0],
                    ref=_graft(exports[0].ref, kind=ProjectSQLPlanRefKind.INPUT_PORT),
                ),
                exports[1],
            ),
        ),
        "ref_bool_position": (
            "exports",
            (
                _graft(exports[0], ref=_graft(exports[0].ref, position=False)),
                exports[1],
            ),
        ),
    }
    section, value = changes[mutation]
    checked = verify_project_sql_plan(_graft(plan, **{section: value}), *roots[0])
    assert not checked.verified, mutation
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(checked)


def test_root_and_selection_are_explicit_and_never_name_resolved(plans) -> None:
    roots, (plan, foreign) = plans
    completed, bundle, owner = roots[0]
    c2, b2, o2 = roots[1]
    for args in (
        (completed, b2, owner),
        (completed, bundle, o2),
        (completed, bundle, replace(owner)),
        (completed, bundle, bundle.root.owners[0]),
    ):
        with pytest.raises((TypeError, ValueError)):
            build_project_sql_plan(*args)
        assert not verify_project_sql_plan(plan, *args).verified
    # Only these calls deliberately violate the selected-owner argument type.
    with pytest.raises(ValueError, match="foreign or absent"):
        build_project_sql_plan(completed, bundle, "result")  # pyright: ignore[reportArgumentType]
    malformed = verify_project_sql_plan(plan, completed, bundle, "result")  # pyright: ignore[reportArgumentType]
    assert not malformed.verified
    assert not verify_project_sql_plan(plan, c2, b2, o2).verified
    fresh_bundle = build_project_query_block_ir_analysis_bundle(
        verify_project_query_block_ir(bundle.root)
    )
    assert not verify_project_sql_plan(plan, completed, fresh_bundle, owner).verified
    with pytest.raises(TypeError, match="closed"):
        ProjectSQLPlan()
    with pytest.raises(ValueError, match="actual blockers"):
        ProjectSQLPlanUnavailable(
            completed=completed, analysis_bundle=bundle, selected_owner=owner
        )
    view = inspect_project_sql_plan(verify_project_sql_plan(plan, *roots[0]))
    with pytest.raises(ValueError, match="belong"):
        view.projections_for_input(foreign.input_ports[0].ref)


def test_concrete_looking_terminal_cannot_bypass_supported_shape(
    plans, tmp_path: Path
) -> None:
    _, (plan, _) = plans
    roots = _roots(
        tmp_path,
        _source().replace("label = name", "label = trim(name)"),
    )
    assert roots[0].ok, roots[0].diagnostics
    terminal = build_project_sql_plan(*roots)
    assert isinstance(terminal, ProjectSQLPlan)
    assert verify_project_sql_plan(terminal, *roots).verified
    bindings = build_project_sql_bindings(*roots)
    assert isinstance(bindings, ProjectSQLBindings)
    forged = _graft(plan, scope=bindings.scope, bindings=bindings)
    checked = verify_project_sql_plan(forged, *roots)
    assert [i.value for i in checked.issues] == ["structure"]


def test_verifier_and_inspection_never_call_construction(
    plans, monkeypatch: pytest.MonkeyPatch
) -> None:
    import pietto._project.project_sql_plan as planning
    import pietto._project.project_completed_semantics as semantics
    import pietto._project.project_query_block_ir as ir

    roots, (plan, _) = plans

    def forbidden(*args, **kwargs):
        raise AssertionError("construction must not run in a verifier or view")

    monkeypatch.setattr(planning, "build_project_sql_plan", forbidden)
    monkeypatch.setattr(planning, "_blockers", forbidden)
    monkeypatch.setattr(semantics, "build_project_completed_semantic_result", forbidden)
    monkeypatch.setattr(ir, "build_project_query_block_ir", forbidden)
    checked = verify_project_sql_plan(plan, *roots[0])
    assert checked.verified
    assert inspect_project_sql_plan(checked).plan is plan


def test_inspection_rejects_a_grafted_positive_verification(plans) -> None:
    roots, (plan, foreign) = plans
    checked = verify_project_sql_plan(plan, *roots[0])
    assert checked.verified
    for candidate in (_graft(plan, demands=()), _graft(plan, sources=foreign.sources)):
        forged = _graft(checked, plan=candidate)
        with pytest.raises(ValueError, match="VERIFIED"):
            inspect_project_sql_plan(forged)


def test_completed_semantic_authority_cannot_be_replaced_inside_verified_roots(
    plans,
) -> None:
    roots, (plan, _) = plans
    completed, bundle, owner = roots[0]
    semantic = completed.semantic_result
    object.__setattr__(completed, "semantic_result", roots[1][0].semantic_result)
    try:
        with pytest.raises(ValueError, match="continuous"):
            build_project_sql_plan(completed, bundle, owner)
        assert not verify_project_sql_plan(plan, completed, bundle, owner).verified
    finally:
        object.__setattr__(completed, "semantic_result", semantic)


@pytest.mark.parametrize(
    "damage",
    ("call_order", "missing_argument", "foreign_expansion", "cyclic_expansion"),
)
def test_predicate_plan_observation_refuses_call_and_binding_damage(
    tmp_path: Path, damage: str
) -> None:
    from pietto._project import project_sql_plan as sql
    from pietto._project import project_sql_plan_portable_schema as schema
    from pietto._project import project_sql_plan_pure_boundary as pure

    from _pietto_plan_joins import _roots as _join_roots, _requests

    roots = _join_roots(
        tmp_path,
        """shape Row:
    id: Int
    row_key = unique(id)
source lhs: Row = postgres.table("lhs")
source rhs: Row = postgres.table("rhs")
relationship Same(a: Row, b: Row):
    a.id == b.id and b.id > 0
query result:
    from lhs
    inner join rhs on Same(lhs, rhs) and Same(lhs, rhs)
    where Same(lhs, rhs) or not Same(lhs, rhs)
    select:
        matched = Same(lhs, rhs)
        id = lhs.id
""",
        requests=_requests,
    )
    assert roots[0].ok, roots[0].diagnostics
    plan = build_project_sql_plan(*roots)
    assert isinstance(plan, ProjectSQLPlan), plan
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified, checked.issues
    records = tuple(
        record
        for site in plan.expression_sites
        if (record := sql.predicate_expression(site)) is not None
    )
    calls = tuple(call for record in records for call in record.calls)
    assert [call.ordinal for call in calls] == list(range(5))
    assert plan.relationship_matches == ()
    assert all(
        any(value.expression is call.expanded for value in plan.expressions)
        for call in calls
    )
    product = build_project_sql_plan_portable(checked)
    assert verify_project_sql_plan_portable(product, checked).verified
    document = product.document
    modern_joins = tuple(
        record for record in document.records if record.kind == "named_join_clause"
    )
    assert len(modern_joins) == 1
    assert (
        next(
            field.value.tag
            for field in modern_joins[0].fields
            if field.name == "source_binding_name"
        )
        is schema.Tag.ABSENT
    )
    position = next(
        i
        for i, record in enumerate(document.records)
        if record.kind == "relationship_call_info"
    )
    original = document.records[position]
    other = next(
        record
        for i, record in enumerate(document.records)
        if record.kind == "relationship_call_info" and i != position
    )
    if damage == "cyclic_expansion":
        expansion = next(
            field.value for field in original.fields if field.name == "expanded"
        )
        position = next(
            i
            for i, record in enumerate(document.records)
            if record.ref == expansion.data
        )
        original = document.records[position]
        assert original.kind == "binary_expr"
        key, replacement = "left", expansion
    else:
        key = {
            "call_order": "ordinal",
            "missing_argument": "arguments",
            "foreign_expansion": "expanded",
        }[damage]
        replacement = (
            next(field.value for field in other.fields if field.name == "ordinal")
            if damage == "call_order"
            else schema.Value(schema.Tag.SEQUENCE, ())
            if damage == "missing_argument"
            else next(field.value for field in other.fields if field.name == "expanded")
        )
    changed = replace(
        original,
        fields=tuple(
            replace(field, value=replacement) if field.name == key else field
            for field in original.fields
        ),
    )
    damaged = replace(
        document,
        records=(
            *document.records[:position],
            changed,
            *document.records[position + 1 :],
        ),
    )
    assert pure.evaluate_project_sql_plan_document(damaged).status is not pure.Status.OK


@pytest.mark.parametrize(
    ("owner_kind", "ordered"),
    (("query", False), ("table", True)),
    ids=("query", "ordered_table"),
)
def test_scalar_any_plan_keeps_nested_input_occurrences_and_rejects_grafts(
    tmp_path: Path,
    owner_kind: str,
    ordered: bool,
) -> None:
    from pietto._project import project_sql_plan_expressions as scalar
    from pietto._project import project_sql_plan_portable_schema as schema
    from pietto._project import project_sql_plan_pure_boundary as pure
    from _pietto_plan_joins import _roots as _join_roots

    ordered_tail = (
        "        id = rows.id\n    order by:\n        id\n" if ordered else ""
    )
    roots = _join_roots(
        tmp_path,
        f"""shape Row:
    id: Int
source rows: Row = postgres.table("rows")
{owner_kind} result:
    from rows
    where rows.id > 0 or any(other.id == rows.id for other in rows)
    select:
        accepted = any(any(inner.id == outer.id and inner.id == rows.id for inner in rows) for outer in rows)
{ordered_tail}""",
    )
    assert roots[0].ok, roots[0].diagnostics
    plan = build_project_sql_plan(*roots)
    assert isinstance(plan, ProjectSQLPlan), plan
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified, checked.issues
    assert bool(plan.orders) is ordered
    values = tuple(
        value for value in plan.expressions if isinstance(value, scalar.ProjectSQLAny)
    )
    assert len(values) == 3
    assert len({id(value.use) for value in values}) == 3
    nested = values[-1]
    reads = tuple(
        value
        for value in plan.expressions
        if isinstance(value, scalar.ProjectSQLAnyReference)
        and value.site is nested.site
    )
    assert any(value.use is values[-2].use for value in reads)
    assert any(value.port is not None for value in reads)
    product = build_project_sql_plan_portable(checked)
    assert verify_project_sql_plan_portable(product, checked).verified
    document = product.document
    position = next(
        i
        for i, record in enumerate(document.records)
        if record.kind == "project_sql_any_reference"
        and any(
            field.name == "use" and field.value.tag is schema.Tag.REF
            for field in record.fields
        )
    )
    original = document.records[position]
    replacement = next(
        field.value
        for record in document.records
        if record.kind == "project_sql_any"
        for field in record.fields
        if field.name == "use"
        and field.value != next(f.value for f in original.fields if f.name == "use")
    )
    changed = replace(
        original,
        fields=tuple(
            replace(field, value=replacement) if field.name == "use" else field
            for field in original.fields
        ),
    )
    damaged = replace(
        document,
        records=(
            *document.records[:position],
            changed,
            *document.records[position + 1 :],
        ),
    )
    assert pure.evaluate_project_sql_plan_document(damaged).status is not pure.Status.OK

    # An equal reference payload is still a different FROM occurrence. The
    # symbol alone must not authorize an outer capture from that forged ref.
    by_ref = {record.ref: record for record in document.records}

    def binding(record):
        ref = next(
            field.value.data for field in record.fields if field.name == "binding"
        )
        assert isinstance(ref, schema.Ref)
        return ref

    field_record = next(
        record
        for record in document.records
        if record.kind == "project_any_field"
        and by_ref[binding(record)].kind == "project_resolved_module_relation_reference"
    )
    binding_ref = binding(field_record)
    binding_record = by_ref[binding_ref]
    forged_ref = schema.Ref(
        binding_ref.domain,
        max(
            record.ref.position
            for record in document.records
            if record.ref.domain == binding_ref.domain
        )
        + 1,
    )
    forged_binding = replace(binding_record, ref=forged_ref)
    forged_field = replace(
        field_record,
        fields=tuple(
            replace(field, value=schema.Value(schema.Tag.REF, forged_ref))
            if field.name == "binding"
            else field
            for field in field_record.fields
        ),
    )
    damaged_capture = replace(
        document,
        records=tuple(
            forged_field if record is field_record else record
            for record in document.records
        )
        + (forged_binding,),
    )
    assert (
        pure.evaluate_project_sql_plan_document(damaged_capture).status
        is not pure.Status.OK
    )
