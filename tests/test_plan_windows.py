"""Original selected-window binding retention through completion and Query Block IR."""

from collections.abc import Mapping
from dataclasses import fields, is_dataclass, replace
import inspect
from pathlib import Path
from typing import Any

import pytest

from pietto._project.window_semantics import (
    WindowDependencyOccurrence,
    WindowDependencyRole,
    WindowResultProjectFact,
    retained_window_computation_input,
    deduplicate_window_dependency_edges,
)
from pietto.semantic.window_input_analysis import WindowInputScope
from _pietto_plan_selected import _roots
from _pietto_plan_windows import (
    SOURCES,
    _family_source,
    _planned,
)


def _reachable(*roots: object) -> dict[int, Any]:
    pending = list(roots)
    seen: dict[int, Any] = {}
    while pending:
        value = pending.pop()
        if id(value) in seen:
            continue
        seen[id(value)] = value
        if is_dataclass(value) and not isinstance(value, type):
            pending.extend(getattr(value, member.name) for member in fields(value))
        elif isinstance(value, Mapping):
            pending.extend(value.keys())
            pending.extend(value.values())
        elif isinstance(value, (tuple, list, set, frozenset)):
            pending.extend(value)
    return seen


def test_unknown_window_order_expression_fails_closed(tmp_path: Path, monkeypatch):
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownExpression(ast.Expression):
        pass

    _, plan, _, _ = _planned(tmp_path, SOURCES["ordinary_selected"])
    order = plan.windows[0].effective.spec.order_by[0]
    with monkeypatch.context() as patch:
        patch.setattr(type(order), "__setattr__", object.__setattr__)
        patch.setattr(
            order, "expression", UnknownExpression(span=order.expression.span)
        )
        assert not verification._window_structure(plan)


@pytest.mark.parametrize("case", tuple(SOURCES))
def test_normal_translation_retains_every_original_resolution(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, case: str
) -> None:
    original = WindowInputScope.resolve
    observed: list[tuple[Any, Any, Any]] = []

    def observe(scope, expression, **kwargs):
        binding = original(scope, expression, **kwargs)
        frame = inspect.currentframe()
        assert frame is not None and frame.f_back is not None
        if frame.f_back.f_code.co_name == "_window_input_dependency":
            observed.append((scope, expression, binding))
        return binding

    monkeypatch.setattr(WindowInputScope, "resolve", observe)
    completed, bundle, _ = _roots(tmp_path, SOURCES[case])
    assert completed.ok, completed.diagnostics
    reachable = _reachable(completed, bundle)
    uses = [
        value
        for value in reachable.values()
        if type(value) is WindowDependencyOccurrence
    ]
    assert observed and uses
    for scope, expression, binding in observed:
        assert binding is not None
        assert reachable[id(scope)] is scope and reachable[id(binding)] is binding
        matches = [
            use
            for use in uses
            if use.computation is not None
            and use.computation.scope is scope
            and use.expression is expression
            and use.binding is binding
        ]
        assert len(matches) == 1
        computation = matches[0].computation
        assert computation is not None
        assert computation.project_schema is not None
        assert len(computation.project_targets) == len(scope.bindings)
        assert any(binding is candidate for candidate in scope.bindings)
        target = computation.project_targets[
            next(
                i for i, candidate in enumerate(scope.bindings) if candidate is binding
            )
        ]
        if case == "grouped_satisfying_window":
            assert target is computation.definition.select_items[0]
        elif matches[0].role is WindowDependencyRole.WINDOW_ARGUMENT:
            assert computation.definition.let_clause is not None
            assert target is computation.definition.let_clause.bindings[0]
        else:
            assert target is computation.project_schema.fields["id"]
    assert len(observed) == sum(use.binding is not None for use in uses)
    for use in uses:
        assert use.computation is not None
        assert use.expression is not None
        if use.role is WindowDependencyRole.RELATION_INPUT:
            assert use.binding is None
            assert (
                use.expression is use.computation.analysis.semantic_fact.expression.call
            )
        # Additional private context must not change historical summary behavior.
        summary = replace(use)
        assert summary.computation is summary.expression is summary.binding is None
        assert (
            summary == use and hash(summary) == hash(use) and repr(summary) == repr(use)
        )
        assert deduplicate_window_dependency_edges(
            (summary, use)
        ) == deduplicate_window_dependency_edges((use,))


@pytest.mark.parametrize(
    "change", ("partial", "nonmember", "wrong_member", "expression", "role", "bool")
)
def test_retained_dependency_constructor_rejects_corruption(
    tmp_path: Path, change: str
) -> None:
    roots = _roots(tmp_path, SOURCES["ordinary_selected"])
    use = next(
        value
        for value in _reachable(*roots).values()
        if type(value) is WindowDependencyOccurrence and value.binding is not None
    )
    assert use.binding is not None and use.expression is not None
    assert use.computation is not None
    context, expression, binding = use.computation, use.expression, use.binding
    changes: dict[str, Any] = {}
    if change == "partial":
        construction = (context,)
    else:
        if change == "nonmember":
            binding = replace(binding)
        elif change == "wrong_member":
            binding = context.scope.bindings[1]
        elif change == "expression":
            expression = replace(expression)
        elif change == "role":
            changes["role"] = WindowDependencyRole.WINDOW_PARTITION
        else:
            changes["global_ordinal"] = True
        construction = (context, expression, binding)
    with pytest.raises((ValueError, TypeError)):
        replace(use, _construction=construction, **changes)


@pytest.mark.parametrize(
    "change", ("owner", "analysis", "item", "partial", "lost", "reordered")
)
def test_retained_fact_context_cannot_cross_computations(
    tmp_path: Path, change: str
) -> None:
    roots = _roots(tmp_path, SOURCES["ordinary_selected"])
    fact = next(
        value
        for value in _reachable(*roots).values()
        if type(value) is WindowResultProjectFact
    )
    context = fact.dependency_occurrences[0].computation
    assert context is not None
    assert retained_window_computation_input(fact) is context
    if change in {"lost", "reordered", "item"}:
        with pytest.raises((ValueError, TypeError)):
            if change == "lost":
                replace(fact, dependency_occurrences=fact.dependency_occurrences[:-1])
            elif change == "reordered":
                replace(
                    fact,
                    dependency_occurrences=tuple(reversed(fact.dependency_occurrences)),
                )
            else:
                replace(context, item=replace(context.item))
        return
    changed = (
        None
        if change == "partial"
        else replace(context, definition=replace(context.definition))
        if change == "owner"
        else replace(context, analysis=replace(context.analysis))
    )
    occurrences = tuple(
        replace(
            use,
            _construction=None
            if changed is None
            else (changed, use.expression, use.binding),
        )
        if i == 0 or change != "partial"
        else use
        for i, use in enumerate(fact.dependency_occurrences)
    )
    candidate = replace(fact, dependency_occurrences=occurrences)
    assert retained_window_computation_input(candidate) is None
    assert retained_window_computation_input(fact) is context


HIDDEN_SOURCES = {
    "hidden_bare": """shape Row:
    id: Int
    other: Int
source rows: Row = postgres.table("rows")
query result:
    from rows
    select:
        constant = 1
    qualify:
        row_number() window(order by id) <= 3
""",
    "hidden_qualified": """shape Row:
    id: Int
    other: Int
source rows: Row = postgres.table("rows")
query result:
    from rows
    select:
        constant = 1
    qualify:
        row_number() window(order by rows.id) <= 3
""",
    "hidden_navigation": """shape Row:
    id: Int
    other: Int
source rows: Row = postgres.table("rows")
query result:
    from rows
    select:
        constant = 1
    qualify:
        lag(rows.id, 1, rows.other) window(partition by rows.other order by rows.id) > 0
""",
}


@pytest.mark.parametrize("case", tuple(HIDDEN_SOURCES))
def test_hidden_preparation_retains_new_lookups_and_project_targets(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, case: str
) -> None:
    from pietto._project.project_final_outputs import (
        ProjectNoJoinHiddenWindowComputation,
    )

    original = WindowInputScope.resolve
    observed: list[tuple[Any, Any, Any]] = []

    def observe(scope, expression, **kwargs):
        binding = original(scope, expression, **kwargs)
        frame = inspect.currentframe()
        assert frame is not None and frame.f_back is not None
        caller = frame.f_back
        if caller.f_code.co_name == "prepare_inputs" and caller.f_globals[
            "__name__"
        ].endswith("project_final_outputs"):
            observed.append((scope, expression, binding))
        return binding

    monkeypatch.setattr(WindowInputScope, "resolve", observe)
    roots = _roots(tmp_path, HIDDEN_SOURCES[case])
    assert roots[0].ok, roots[0].diagnostics
    hidden = [
        v
        for v in _reachable(*roots).values()
        if type(v) is ProjectNoJoinHiddenWindowComputation
    ]
    assert len(hidden) == 1
    computation = hidden[0]
    assert computation.input_context is not None and computation.input_uses is not None
    uses = computation.input_uses
    field_uses = [
        use for use in uses if use.role is not WindowDependencyRole.RELATION_INPUT
    ]
    assert len(field_uses) == len(observed) == (4 if case == "hidden_navigation" else 1)
    for use, (scope, expression, binding) in zip(field_uses, observed, strict=True):
        assert use.context is computation.input_context
        assert (
            scope is computation.scope
            and use.expression is expression
            and use.binding is binding
        )
        assert binding is not None
        assert (
            use.target
            is computation.input_context.input_schema.fields[binding.target_name]
        )
        assert any(binding is member for member in scope.bindings)
        assert use.hidden is computation.expression
    assert tuple(use.global_ordinal for use in uses) == tuple(range(len(uses)))
    if case == "hidden_navigation":
        assert tuple(use.role for use in uses) == (
            WindowDependencyRole.WINDOW_ARGUMENT,
            WindowDependencyRole.WINDOW_DEFAULT,
            WindowDependencyRole.WINDOW_PARTITION,
            WindowDependencyRole.WINDOW_ORDER,
        )
    else:
        assert (
            uses[0].role is WindowDependencyRole.RELATION_INPUT
            and uses[0].binding is None
        )
    assert replace(computation).input_context is None
    assert replace(computation).input_uses is None


@pytest.fixture(scope="module")
def window_plans(tmp_path_factory: pytest.TempPathFactory):
    source = (
        SOURCES["selected_and_hidden"]
        .replace(
            "w = row_number() window(order by id)",
            "w = lag(value, 1, id) window declared",
        )
        .replace(
            "    select:",
            "    let declared = window(order by id)\n    select:",
        )
    )
    return tuple(
        _planned(tmp_path_factory.mktemp("window-plan"), source) for _ in range(2)
    )


@pytest.mark.parametrize(
    "inventory",
    (
        "windows",
        "window_uses",
        "window_arguments",
        "window_policies",
        "window_projections",
    ),
)
@pytest.mark.parametrize("change", ("empty", "duplicate", "reverse", "foreign"))
def test_window_inventories_cannot_disappear_or_change_identity(
    window_plans, inventory: str, change: str
) -> None:
    from _pietto_plan_selected import (
        _graft,
    )
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan
    from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan

    (roots, plan, checked, _), (_, foreign, _, _) = window_plans
    original = getattr(plan, inventory)
    assert original
    changed = (
        ()
        if change == "empty"
        else (*original, original[0])
        if change == "duplicate"
        else getattr(foreign, inventory)
        if change == "foreign"
        else tuple(reversed(original))
        if len(original) > 1
        else (*original, original[0])
    )
    candidate = _graft(plan, **{inventory: changed})
    verified = verify_project_sql_plan(candidate, *roots)
    assert not verified.verified
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(_graft(checked, plan=candidate))


@pytest.mark.parametrize(
    "field",
    (
        "position",
        "source",
        "context",
        "inputs",
        "result",
        "value_type",
        "selected",
        "policy",
    ),
)
def test_computation_fields_require_original_context(window_plans, field: str) -> None:
    from _pietto_plan_selected import (
        _graft,
    )
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    (roots, plan, _, _), (_, foreign, _, _) = window_plans
    value = plan.windows[0]
    replacements = {
        "position": True,
        "source": foreign.windows[0].source,
        "context": foreign.windows[0].context,
        "inputs": (),
        "result": plan.windows[1].result,
        "value_type": replace(value.value_type),
        "selected": None,
        "policy": plan.windows[1].policy,
    }
    changed = _graft(value, **{field: replacements[field]})
    assert not verify_project_sql_plan(
        _graft(plan, windows=(changed, *plan.windows[1:])), *roots
    ).verified


@pytest.mark.parametrize(
    "field",
    (
        "position",
        "role_position",
        "role",
        "expression",
        "input",
        "binding",
        "value_type",
    ),
)
def test_window_use_fields_and_bindings_are_exact(window_plans, field: str) -> None:
    from _pietto_plan_selected import (
        _graft,
    )
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    (roots, plan, _, _), (_, foreign, _, _) = window_plans
    use = next(use for use in plan.window_uses if use.binding is not None)
    changes = {
        "position": True,
        "role_position": True,
        "role": WindowDependencyRole.WINDOW_DEFAULT,
        "expression": replace(use.expression),
        "input": plan.windows[0].result,
        "binding": foreign.window_uses[0].binding,
        "value_type": None,
    }
    candidate = _graft(
        plan,
        window_uses=tuple(
            _graft(use, **{field: changes[field]}) if value is use else value
            for value in plan.window_uses
        ),
    )
    assert not verify_project_sql_plan(candidate, *roots).verified


@pytest.mark.parametrize(
    "field",
    (
        "specification",
        "modifiers",
        "namespace",
        "ir_operator",
        "ir_policy",
        "ir_effect",
        "navigation",
    ),
)
def test_window_policy_grafts_are_rejected(window_plans, field: str) -> None:
    from _pietto_plan_selected import (
        _graft,
    )
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    (roots, plan, _, _), (_, foreign, _, _) = window_plans
    policy = plan.window_policies[0]
    changed = getattr(foreign.window_policies[0], field)
    assert changed is not getattr(policy, field)
    candidate = _graft(
        plan,
        window_policies=(_graft(policy, **{field: changed}), *plan.window_policies[1:]),
    )
    assert not verify_project_sql_plan(candidate, *roots).verified


@pytest.mark.parametrize(
    "change",
    (
        "window_demands",
        "window_origins",
        "hidden_export",
        "filter_loss",
        "argument_role",
        "projection",
    ),
)
def test_window_requirements_and_stage_crossings_are_mandatory(
    window_plans, change: str
) -> None:
    from _pietto_plan_selected import (
        _graft,
    )
    from pietto._project import project_sql_plan_windows as windows
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    (roots, plan, _, _), _ = window_plans
    if change == "window_demands":
        candidate = _graft(
            plan,
            demands=tuple(
                demand
                for demand in plan.demands
                if not isinstance(demand, windows.ProjectSQLWindowDemand)
            ),
        )
    elif change == "window_origins":
        candidate = _graft(
            plan,
            origins=tuple(
                origin
                for origin in plan.origins
                if not origin.role.value.startswith("window")
            ),
        )
    elif change == "hidden_export":
        final = plan.blocks[-1]
        candidate = _graft(
            plan,
            blocks=(
                *plan.blocks[:-1],
                _graft(final, exports=(*final.exports, plan.windows[1].result)),
            ),
        )
    elif change == "filter_loss":
        candidate = _graft(plan, filters=())
    elif change == "argument_role":
        argument = plan.window_arguments[1]
        candidate = _graft(
            plan,
            window_arguments=tuple(
                _graft(argument, role=windows.ProjectSQLWindowArgumentRole.DEFAULT)
                if value is argument
                else value
                for value in plan.window_arguments
            ),
        )
    else:
        projection = plan.window_projections[0]
        candidate = _graft(
            plan, window_projections=(_graft(projection, input=plan.windows[1].result),)
        )
    assert not verify_project_sql_plan(candidate, *roots).verified


@pytest.mark.parametrize(
    "body,lookups,prepared",
    (
        (
            "row_number(1) window(order by id) <= 3",
            0,
            False,
        ),
        (
            "row_number() window(order by missing) <= 3",
            1,
            True,
        ),
        (
            "row_number() window(partition by id + 1 order by id) <= 3",
            1,
            True,
        ),
    ),
)
def test_hidden_early_rejection_and_unresolved_attempts_preserve_kernel_outcome(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    body: str,
    lookups: int,
    prepared: bool,
) -> None:
    from pietto._project import project_final_outputs as final_outputs

    prefix = HIDDEN_SOURCES["hidden_bare"].split("    qualify:")[0]
    source = prefix + "    qualify:\n        " + body + "\n"
    original_resolve = WindowInputScope.resolve
    calls = []

    def observe(scope, expression, **kwargs):
        frame = inspect.currentframe()
        assert frame is not None and frame.f_back is not None
        binding = original_resolve(scope, expression, **kwargs)
        if frame.f_back.f_code.co_name == "prepare_inputs":
            calls.append((scope, expression, binding))
        return binding

    monkeypatch.setattr(WindowInputScope, "resolve", observe)
    roots = _roots(tmp_path / "prepared", source)
    assert not roots[0].ok
    attempts = [
        value
        for value in _reachable(*roots).values()
        if isinstance(value, final_outputs.ProjectNoJoinHiddenWindowComputation)
    ]
    assert len(attempts) == 1 and len(calls) == lookups
    assert (attempts[0].input_uses is not None) is prepared
    original_analyze = final_outputs.analyze_window_computation

    def without_preparation(**kwargs):
        kwargs.pop("prepare_inputs", None)
        return original_analyze(**kwargs)

    monkeypatch.setattr(
        final_outputs, "analyze_window_computation", without_preparation
    )
    baseline = _roots(tmp_path / "original-kernel", source)
    assert baseline[0].ok is roots[0].ok
    assert baseline[0].diagnostics == roots[0].diagnostics


@pytest.mark.parametrize("case", ("selected_and_hidden", "grouped_satisfying_window"))
def test_plan_verification_and_inspection_do_not_rebuild_semantics(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, case: str
) -> None:
    from pietto._project import project_sql_plan as planning
    from pietto._project import project_sql_plan_windows as windows
    from pietto._project import project_sql_plan_expressions as row
    from pietto._project import project_final_outputs as final_outputs
    from pietto._project import module_semantic_fact_preservation as preservation
    from pietto.semantic import (
        window_analysis,
        window_input_analysis,
        window_semantics,
        expressions,
    )
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan
    from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan

    roots = _roots(tmp_path, SOURCES[case])

    def forbidden(*args, **kwargs):
        raise AssertionError(
            "Downstream window work must consume original retained products"
        )

    monkeypatch.setattr(WindowInputScope, "resolve", forbidden)
    for module, names in (
        (
            final_outputs,
            (
                "_hidden_no_join_window",
                "analyze_window_computation",
                "build_window_input_scope",
                "_window_project_targets",
            ),
        ),
        (
            preservation,
            (
                "_window_project_targets",
                "analyze_window_expression",
                "build_window_input_scope",
            ),
        ),
        (window_analysis, ("analyze_window_expression", "analyze_window_computation")),
        (window_input_analysis, ("build_window_input_scope",)),
        (expressions, ("infer_row_expression",)),
        (
            window_semantics,
            (
                "resolve_named_window_namespace",
                "compose_named_window_use",
                "resolve_composed_named_window_use",
            ),
        ),
    ):
        for name in names:
            if hasattr(module, name):
                monkeypatch.setattr(module, name, forbidden)
    plan = planning.build_project_sql_plan(*roots)
    assert isinstance(plan, planning.ProjectSQLPlan)
    monkeypatch.setattr(planning, "build_project_sql_plan", forbidden)
    monkeypatch.setattr(planning, "build_project_sql_bindings", forbidden)
    monkeypatch.setattr(row, "scalar_nodes", forbidden)
    monkeypatch.setattr(row, "scalar_children", forbidden)
    for cls in (
        windows.ProjectSQLWindow,
        windows.ProjectSQLWindowUse,
        windows.ProjectSQLWindowArgument,
        windows.ProjectSQLWindowPolicy,
        windows.ProjectSQLWindowProjection,
        windows.ProjectSQLWindowReference,
    ):
        monkeypatch.setattr(cls, "__init__", forbidden)
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified, checked.issues
    assert inspect_project_sql_plan(checked).windows is plan.windows


@pytest.mark.parametrize(
    "mutation",
    (
        "missing",
        "partial",
        "wrong_target",
        "foreign_scope",
        "lost_use",
        "bool",
        "derived",
    ),
)
def test_old_verified_ir_does_not_certify_new_hidden_binding_ledger(
    tmp_path: Path, mutation: str
) -> None:
    from _pietto_plan_selected import (
        _graft,
    )
    from pietto._project import project_sql_plan as planning
    from pietto._project import project_sql_plan_windows as windows
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan
    from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan

    roots, plan, checked, _ = _planned(tmp_path, HIDDEN_SOURCES["hidden_navigation"])
    source = plan.windows[0].source
    assert isinstance(source, windows.ProjectNoJoinHiddenWindowComputation)
    original_uses, original_context = source.input_uses, source.input_context
    assert original_uses and original_context is not None
    changed = (
        None
        if mutation == "missing"
        else ()
        if mutation == "partial"
        else original_uses[:-1]
        if mutation == "lost_use"
        else original_uses
    )
    if mutation == "wrong_target":
        changed = (
            _graft(original_uses[0], target=original_context.targets[1]),
            *original_uses[1:],
        )
    elif mutation == "bool":
        changed = (_graft(original_uses[0], global_ordinal=True), *original_uses[1:])
    context = (
        _graft(original_context, scope=replace(original_context.scope))
        if mutation == "foreign_scope"
        else None
        if mutation == "derived"
        else original_context
    )
    try:
        object.__setattr__(source, "input_uses", changed)
        object.__setattr__(source, "input_context", context)
        assert roots[1].verification.verified
        assert isinstance(
            planning.build_project_sql_plan(*roots), planning.ProjectSQLPlanUnavailable
        )
        assert not verify_project_sql_plan(plan, *roots).verified
        with pytest.raises(ValueError, match="VERIFIED"):
            inspect_project_sql_plan(checked)
    finally:
        object.__setattr__(source, "input_uses", original_uses)
        object.__setattr__(source, "input_context", original_context)
    assert verify_project_sql_plan(plan, *roots).verified


@pytest.mark.parametrize("field", ("argument_position", "bucket_count"))
def test_structural_window_ordinals_and_counts_do_not_accept_bool(
    tmp_path: Path, field: str
) -> None:
    from _pietto_plan_selected import (
        _graft,
    )
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    roots, plan, _, _ = _planned(
        tmp_path, _family_source("ntile(1)", None, False, "query", "postgres")
    )
    if field == "argument_position":
        candidate = _graft(
            plan, window_arguments=(_graft(plan.window_arguments[0], position=False),)
        )
    else:
        candidate = _graft(
            plan, window_policies=(_graft(plan.window_policies[0], bucket_count=True),)
        )
    assert not verify_project_sql_plan(candidate, *roots).verified


@pytest.mark.parametrize("case", tuple(HIDDEN_SOURCES))
def test_new_hidden_preparation_preserves_original_positive_kernel_result(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, case: str
) -> None:
    from pietto._project import project_final_outputs as final_outputs
    from pietto._project.project_sql_plan import (
        ProjectSQLPlanUnavailable,
        build_project_sql_plan,
    )

    roots = _roots(tmp_path / "prepared", HIDDEN_SOURCES[case])
    prepared = next(
        value
        for value in _reachable(*roots).values()
        if isinstance(value, final_outputs.ProjectNoJoinHiddenWindowComputation)
    )
    original = final_outputs.analyze_window_computation

    def without_preparation(**kwargs):
        kwargs.pop("prepare_inputs", None)
        return original(**kwargs)

    monkeypatch.setattr(
        final_outputs, "analyze_window_computation", without_preparation
    )
    old_roots = _roots(tmp_path / "kernel-only", HIDDEN_SOURCES[case])
    old = next(
        value
        for value in _reachable(*old_roots).values()
        if isinstance(value, final_outputs.ProjectNoJoinHiddenWindowComputation)
    )
    assert old_roots[0].ok and roots[0].ok
    assert old_roots[0].diagnostics == roots[0].diagnostics
    assert old.analysis == prepared.analysis
    assert old.value_types == prepared.value_types
    assert old.input_uses is None and prepared.input_uses is not None
    assert isinstance(build_project_sql_plan(*old_roots), ProjectSQLPlanUnavailable)


@pytest.mark.parametrize(
    "change",
    ("qualify_status", "qualify_aggregate", "input_schema", "dependency_result_role"),
)
def test_reviewed_window_and_qualify_authority_closure(
    tmp_path: Path, change: str
) -> None:
    from pietto._project import project_sql_plan as planning
    from pietto._project import project_sql_plan_windows as windows
    from pietto._project.model import ProjectRowResultRole
    from pietto._project.module_semantic_fact_preservation import (
        ProjectModuleCandidateBucketStatus,
    )
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan
    from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan

    roots, plan, checked, view = _planned(
        tmp_path / "primary", SOURCES["grouped_satisfying_window"]
    )
    if change == "qualify_status":
        target, field, changed = (
            view.qualify_sites[0].references[0],
            "status",
            ProjectModuleCandidateBucketStatus.AMBIGUOUS,
        )
    elif change == "qualify_aggregate":
        _, _, _, foreign = _planned(
            tmp_path / "foreign", SOURCES["grouped_satisfying_window"]
        )
        target, field, changed = (
            view.qualify_sites[0],
            "aggregate",
            foreign.qualify_sites[0].aggregate,
        )
    elif change == "input_schema":
        context = plan.windows[0].context
        assert (
            isinstance(context, windows.WindowComputationInput)
            and context.project_schema is not None
        )
        target, field, changed = (
            context,
            "project_schema",
            replace(context.project_schema),
        )
    else:
        target, field, changed = (
            plan.window_uses[-1].source,
            "target_result_role",
            ProjectRowResultRole.GROUP_KEY,
        )
    previous = getattr(target, field)
    try:
        object.__setattr__(target, field, changed)
        assert not verify_project_sql_plan(plan, *roots).verified
        with pytest.raises(ValueError, match="VERIFIED"):
            inspect_project_sql_plan(checked)
        if change != "qualify_aggregate":
            assert isinstance(
                planning.build_project_sql_plan(*roots),
                planning.ProjectSQLPlanUnavailable,
            )
    finally:
        object.__setattr__(target, field, previous)
    assert verify_project_sql_plan(plan, *roots).verified
