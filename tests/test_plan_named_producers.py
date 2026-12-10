"""Real named graphs, use-local bindings and distinct whole-plan verification."""

from pathlib import Path

import pytest

from pietto._project.project_sql_plan import ProjectSQLPlan, build_project_sql_plan
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from _pietto_plan_selected import (
    _roots,
    _source,
)
from _pietto_plan_named import _binding_product, _chain, _repeated_sets


@pytest.fixture(scope="module")
def bound_graphs(tmp_path_factory: pytest.TempPathFactory):
    roots = tuple(
        _roots(tmp_path_factory.mktemp("named-graph"), _chain()) for _ in range(2)
    )
    pairs = tuple(_binding_product(r) for r in roots)
    return roots, pairs


@pytest.mark.parametrize(
    "section",
    (
        "definitions",
        "sources",
        "input_uses",
        "source_ports",
        "input_ports",
        "all_exports",
        "boundaries",
        "symbols",
        "origins",
        "demands",
    ),
)
@pytest.mark.parametrize("change", ("omit", "extra", "reorder", "foreign"))
def test_binding_inventories_are_complete_and_root_exact(
    bound_graphs, section: str, change: str
) -> None:
    from pietto._project.project_sql_plan_verification import (
        verify_project_sql_bindings,
    )
    from pietto._project.project_sql_plan_inspection import inspect_project_sql_bindings
    from _pietto_plan_selected import (
        _graft,
    )

    roots, ((bindings, _), (foreign, _)) = bound_graphs
    original = getattr(bindings, section)
    changed = {
        "omit": original[1:],
        "extra": (*original, original[0]),
        "reorder": tuple(reversed(original))
        if len(original) > 1
        else (*original, original[0]),
        "foreign": getattr(foreign, section),
    }[change]
    result = verify_project_sql_bindings(
        _graft(bindings, **{section: changed}), *roots[0]
    )
    assert not result.verified, (section, change)
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_bindings(result)


@pytest.mark.parametrize(
    "mutation",
    (
        "definition_entry",
        "definition_duplicate",
        "definition_exports",
        "immediate_producer",
        "use_edge",
        "use_binding",
        "alias_graft",
        "import_origin",
        "input_image",
        "field_identity",
        "port_scope",
        "symbol_capture",
        "symbol_collision",
        "symbol_role",
        "symbol_label",
        "boundary_reason",
        "cycle",
        "intermediate_demand",
        "intermediate_origin",
    ),
)
def test_field_level_named_binding_mutations(bound_graphs, mutation: str) -> None:
    from dataclasses import replace
    from pietto._project.project_sql_plan import (
        ProjectSQLBoundaryReason,
        ProjectSQLSymbolNamespace,
        ProjectSQLOriginRole,
    )
    from pietto._project.project_sql_plan_verification import (
        verify_project_sql_bindings,
    )
    from _pietto_plan_selected import (
        _graft,
    )

    roots, ((bindings, _), (foreign, _)) = bound_graphs
    d, u, s = bindings.definitions, bindings.input_uses, bindings.symbols
    last = u[-1]
    port = last.ports[0]
    last_symbol = next(x for x in s if x.subject is port.ref)

    def replace_symbol(value):
        return tuple(value if x is last_symbol else x for x in s)

    updates = {
        "definition_entry": (
            "definitions",
            (_graft(d[0], entry=foreign.definitions[0].entry), *d[1:]),
        ),
        "definition_duplicate": ("definitions", (d[0], d[0], *d[2:])),
        "definition_exports": (
            "definitions",
            (d[0], _graft(d[1], exports=d[1].exports[1:]), *d[2:]),
        ),
        "immediate_producer": (
            "input_uses",
            (*u[:-1], _graft(last, producer=d[0].ref)),
        ),
        "use_edge": (
            "input_uses",
            (*u[:-1], _graft(last, edge=foreign.input_uses[-1].edge)),
        ),
        "use_binding": (
            "input_uses",
            (*u[:-1], _graft(last, binding=foreign.input_uses[-1].binding)),
        ),
        "alias_graft": (
            "input_uses",
            (*u[:-1], _graft(last, binding=_graft(last.binding, local_name="first"))),
        ),
        "import_origin": (
            "input_uses",
            (*u[:-1], _graft(last, origin_path=replace(last.origin_path))),
        ),
        "input_image": (
            "input_uses",
            (
                *u[:-1],
                _graft(
                    last,
                    ports=(
                        _graft(port, producer_port=d[0].exports[0].ref),
                        *last.ports[1:],
                    ),
                ),
            ),
        ),
        "field_identity": (
            "input_uses",
            (
                *u[:-1],
                _graft(
                    last,
                    ports=(
                        _graft(port, identity=d[0].exports[0].identity),
                        *last.ports[1:],
                    ),
                ),
            ),
        ),
        "port_scope": (
            "input_uses",
            (
                *u[:-1],
                _graft(last, ports=(_graft(port, owner=u[0].ref), *last.ports[1:])),
            ),
        ),
        "symbol_capture": (
            "symbols",
            replace_symbol(_graft(last_symbol, scope=d[0].ref)),
        ),
        "symbol_collision": (
            "symbols",
            replace_symbol(
                _graft(
                    last_symbol,
                    position=next(
                        x.position
                        for x in s
                        if x.scope is last_symbol.scope
                        and x.namespace is last_symbol.namespace
                        and x is not last_symbol
                    ),
                )
            ),
        ),
        "symbol_role": (
            "symbols",
            replace_symbol(
                _graft(last_symbol, namespace=ProjectSQLSymbolNamespace.RELATION_USE)
            ),
        ),
        "symbol_label": ("symbols", replace_symbol(_graft(last_symbol, label="wrong"))),
        "boundary_reason": (
            "boundaries",
            (
                bindings.boundaries[0],
                _graft(
                    bindings.boundaries[1], reason=ProjectSQLBoundaryReason.SOURCE_INPUT
                ),
                *bindings.boundaries[2:],
            ),
        ),
        "cycle": ("input_uses", (*u[:-1], _graft(last, producer=last.consumer))),
        "intermediate_demand": (
            "demands",
            (bindings.demands[0], *bindings.demands[2:]),
        ),
        "intermediate_origin": (
            "origins",
            tuple(
                o
                for o in bindings.origins
                if not (
                    o.subject is d[1].exports[0].ref
                    and o.role is ProjectSQLOriginRole.STAGE_EXPORT
                )
            ),
        ),
    }
    name, value = updates[mutation]
    result = verify_project_sql_bindings(_graft(bindings, **{name: value}), *roots[0])
    assert not result.verified, mutation


def test_full_plan_preserves_selected_exports_and_rejects_internal_omissions(
    tmp_path: Path,
) -> None:
    from _pietto_plan_selected import (
        _graft,
    )

    roots = _roots(tmp_path, _chain())
    plan = build_project_sql_plan(*roots)
    assert isinstance(plan, ProjectSQLPlan)
    for bad in (
        _graft(plan, exports=plan.bindings.definitions[1].exports),
        _graft(plan, all_exports=plan.exports),
        _graft(plan, blocks=plan.blocks[1:]),
        _graft(plan, projections=plan.projections[1:]),
        _graft(plan, demands=plan.demands[-2:]),
    ):
        assert not verify_project_sql_plan(bad, *roots).verified
    uses = {u.ref: u for u in plan.input_uses}
    definitions = {d.ref: d for d in plan.bindings.definitions}
    ports = {p.ref: p for p in plan.input_ports}
    for projection in plan.projections:
        assert projection.input_use is not None
        use = uses[projection.input_use]
        producer = definitions[use.producer]
        assert projection.input_port is not None
        port = ports[projection.input_port]
        assert any(
            projection.source_port is p.ref and port.field is p.field
            for p in producer.exports
        )
        assert projection.symbol is not None
        assert projection.symbol.scope is use.consumer
        expression = next(e for e in plan.expressions if e.ref is projection.expression)
        from pietto._project.project_sql_plan_expressions import ProjectSQLReference

        assert isinstance(expression, ProjectSQLReference)
        assert expression.symbol.scope is projection.block
    assert plan.exports is plan.bindings.definitions[-1].exports


def test_binding_verifier_and_context_do_not_call_allocators(
    bound_graphs, monkeypatch: pytest.MonkeyPatch
) -> None:
    import pietto._project.project_sql_plan as planning
    from pietto._project.project_sql_plan_verification import (
        verify_project_sql_bindings,
    )
    from pietto._project.project_sql_plan_inspection import inspect_project_sql_bindings

    roots, ((bindings, _), _) = bound_graphs

    def forbidden(*args, **kwargs):
        raise AssertionError("verification must not allocate expected bindings")

    monkeypatch.setattr(planning, "build_project_sql_bindings", forbidden)
    monkeypatch.setattr(planning, "build_project_sql_plan", forbidden)
    result = verify_project_sql_bindings(bindings, *roots[0])
    assert result.verified
    view = inspect_project_sql_bindings(result)
    for symbol in view.symbols:
        assert view.context(symbol.scope).lookup(symbol.ref).ref is symbol.subject


def test_binding_verification_is_invalidated_by_grafts(bound_graphs) -> None:
    from pietto._project.project_sql_plan_verification import (
        verify_project_sql_bindings,
    )
    from pietto._project.project_sql_plan_inspection import inspect_project_sql_bindings
    from _pietto_plan_selected import (
        _graft,
    )

    roots, ((bindings, _), (foreign, _)) = bound_graphs
    assert not verify_project_sql_bindings(bindings, *roots[1]).verified
    checked = verify_project_sql_bindings(bindings, *roots[0])
    for bad in (
        _graft(bindings, demands=()),
        _graft(bindings, definitions=foreign.definitions),
    ):
        with pytest.raises(ValueError, match="VERIFIED"):
            inspect_project_sql_bindings(_graft(checked, bindings=bad))


def test_import_provenance_and_defining_source_cannot_be_grafted(
    tmp_path: Path,
) -> None:
    from pietto._project.project_sql_plan_verification import (
        verify_project_sql_bindings,
    )
    from _pietto_plan_selected import (
        _graft,
    )

    (tmp_path / "a.pietto").write_text(
        _source().split("query result:")[0] + "export source rows\n"
    )
    roots = _roots(
        tmp_path,
        'from "a.pietto" import (source rows as local)\nquery result:\n    from local\n    select:\n        id\n',
    )
    assert roots[0].ok
    bindings, _ = _binding_product(roots)
    use = bindings.input_uses[0]
    assert use.origin_path.hops and use.binding.imported_binding is not None
    missing_path = _graft(bindings, input_uses=(_graft(use, origin_path=None),))
    missing_import = _graft(
        bindings,
        input_uses=(_graft(use, binding=_graft(use.binding, imported_binding=None)),),
    )
    wrong_module = _graft(
        bindings,
        sources=(
            _graft(
                bindings.sources[0],
                module=roots[0].semantic_result.modules[roots[2].module_position],
            ),
        ),
    )
    for bad in (missing_path, missing_import, wrong_module):
        assert not verify_project_sql_bindings(bad, *roots).verified


@pytest.mark.parametrize("graft", ("historical_consumer", "active_properties"))
def test_binding_admission_rejects_incoherent_current_input_evidence(
    tmp_path: Path, graft: str
) -> None:
    from pietto._project.project_sql_plan import build_project_sql_bindings
    from pietto._project.project_query_block_ir import (
        ProjectIRCompletedQueryBlockOutput,
    )
    from _pietto_plan_selected import (
        _graft,
    )

    roots = _roots(
        tmp_path, _chain() if graft == "historical_consumer" else _repeated_sets(1)
    )
    assert roots[0].ok
    root = roots[1].root
    if graft == "historical_consumer":
        owner = root.base_plan
        attribute = "cross_relation_edges"
        original = owner.cross_relation_edges
        edge = original[0]
        replacement = (_graft(edge, consumer=_graft(edge.consumer)), *original[1:])
    else:
        owner = root.entries[-1]
        assert isinstance(owner, ProjectIRCompletedQueryBlockOutput)
        attribute = "relation_input"
        original = owner.relation_input
        assert original is not None
        replacement = _graft(original, producer=_graft(original.producer))
    object.__setattr__(owner, attribute, replacement)
    try:
        with pytest.raises(ValueError, match="exact|active"):
            build_project_sql_bindings(*roots)
    finally:
        object.__setattr__(owner, attribute, original)
