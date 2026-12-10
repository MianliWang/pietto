"""Complete typed requirement reports through real plans and hostile witnesses."""

from dataclasses import replace, FrozenInstanceError
from types import MappingProxyType
import sys
import traceback

import pytest

from pietto._project import project_sql_plan as sql
from pietto._project import project_sql_plan_expressions as row
from pietto._project import project_sql_plan_joins as joins
from pietto._project import project_sql_plan_literals as literals
from pietto._project import project_sql_plan_requirements as report
from pietto._project.project_sql_plan_verification import (
    verify_project_sql_plan,
)
from pietto._project.project_single_match import (
    ProjectSingleMatchState,
)
from _pietto_plan_selected import (
    _graft,
)
from _pietto_plan_reports import F, P, _reported
from _pietto_plan_joins import (
    _roots,
    _requests,
    _source as join_source,
)

pytest_plugins = ("_pietto_plan_reports",)


def test_unknown_binding_definition_fails_closed(tmp_path, monkeypatch):
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownDefinition(ast.Node):
        pass

    roots = _roots(tmp_path, join_source())
    bindings = sql.build_project_sql_bindings(*roots)
    assert isinstance(bindings, sql.ProjectSQLBindings)
    inventory = verification._root_inventory(bindings.scope)
    owner = bindings.definitions[0].entry.owner
    with monkeypatch.context() as patch:
        patch.setattr(type(owner), "__setattr__", object.__setattr__)
        patch.setattr(
            owner, "definition", UnknownDefinition(span=owner.definition.span)
        )
        assert not verification._binding_structure(bindings, *inventory)


def test_unknown_blocker_definition_has_typed_ir_stage(tmp_path, monkeypatch):
    from pietto import ast_nodes as ast

    class UnknownDefinition(ast.Node):
        pass

    roots = _roots(tmp_path, join_source())
    entry = sql._closure(roots[1], roots[2])[0]
    owner = entry.owner
    with monkeypatch.context() as patch:
        patch.setattr(type(owner), "__setattr__", object.__setattr__)
        patch.setattr(
            owner, "definition", UnknownDefinition(span=owner.definition.span)
        )
        blockers = sql._blockers(*roots)
    assert any(
        blocker.kind is sql.ProjectSQLPlanBlockerKind.IR_STAGE for blocker in blockers
    )


def test_unknown_bound_definition_makes_plan_unavailable(tmp_path, monkeypatch):
    from pietto import ast_nodes as ast

    class UnknownDefinition(ast.Node):
        pass

    roots = _roots(tmp_path, join_source())
    owner = sql._closure(roots[1], roots[2])[0].owner
    with monkeypatch.context() as patch:
        patch.setattr(type(owner), "__setattr__", object.__setattr__)
        patch.setattr(
            owner, "definition", UnknownDefinition(span=owner.definition.span)
        )
        patch.setattr(sql, "_require_roots", lambda *args: None)
        assert isinstance(
            sql.build_project_sql_plan(*roots), sql.ProjectSQLPlanUnavailable
        )


def test_unknown_dependency_definition_makes_bindings_unavailable(
    tmp_path, monkeypatch
):
    from pietto import ast_nodes as ast

    class UnknownDefinition(ast.Node):
        pass

    roots = _roots(tmp_path, join_source())
    owner = next(
        entry.owner
        for entry in sql._closure(roots[1], roots[2])
        if entry.owner is not roots[2]
    )
    with monkeypatch.context() as patch:
        patch.setattr(type(owner), "__setattr__", object.__setattr__)
        patch.setattr(
            owner, "definition", UnknownDefinition(span=owner.definition.span)
        )
        assert isinstance(
            sql.build_project_sql_bindings(*roots), sql.ProjectSQLPlanUnavailable
        )


def test_unknown_source_connector_callee_fails_binding_verification(
    tmp_path, monkeypatch
):
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_plan_verification as verification

    class UnknownExpression(ast.Expression):
        pass

    roots = _roots(tmp_path, join_source())
    bindings = sql.build_project_sql_bindings(*roots)
    assert isinstance(bindings, sql.ProjectSQLBindings)
    inventory = verification._root_inventory(bindings.scope)
    assert verification._binding_structure(bindings, *inventory)
    connector = bindings.sources[0].connector
    with monkeypatch.context() as patch:
        patch.setattr(type(connector), "__setattr__", object.__setattr__)
        patch.setattr(
            connector, "callee", UnknownExpression(span=connector.callee.span)
        )
        assert verification._binding_structure(bindings, *inventory) is False


@pytest.mark.parametrize("reuse_identity", (False, True))
def test_repeated_original_requests_and_unrelated_project_warnings(
    tmp_path, reuse_identity
):
    source = join_source("left", "True")
    source += (
        "query unused:" + join_source("inner", "True").split("query result:", 1)[1]
    )

    def requests(completed):
        first, second = _requests(completed)
        return first, first if reuse_identity else replace(first), second

    roots, plan, _, value, _, view = _reported(
        _roots(tmp_path, source, requests), P.PRESERVE_LITERALS
    )
    assert len(value.single_matches) == 2 and value.diagnostics is roots[0].diagnostics
    a, b = value.single_matches
    assert (a.original.request is b.original.request) is reuse_identity
    assert a.entry is not b.entry and (a.diagnostic is b.diagnostic) is reuse_identity
    expected = (a.entry, b.entry) if reuse_identity else (a.entry,)
    assert view.for_requirement(a.original.request) == expected
    assert len(roots[0].single_matches.entries) == 3
    with pytest.raises(ValueError):
        view.for_requirement(roots[0].single_matches.entries[-1].request)
    assert plan.diagnostics is value.diagnostics


def _changed(values, original, replacement):
    return tuple(replacement if value is original else value for value in values)


def _reject(product, candidate, issue=None):
    _, _, source, _, checked, _ = product
    result = report.verify_project_sql_requirement_report(candidate, source)
    assert not result.verified
    if issue is not None:
        assert result.issues == (issue,)
    with pytest.raises(ValueError, match="VERIFIED"):
        report.inspect_project_sql_requirement_report(_graft(checked, report=candidate))


@pytest.mark.parametrize(
    "change",
    (
        "empty",
        "missing",
        "duplicate",
        "extra",
        "reverse",
        "foreign",
        "family",
        "mutable",
        "adjusted_count",
    ),
)
def test_exact_flat_inventory_cannot_be_replaced_by_totals(corpus, change):
    product = corpus["aggregate", P.BIND_SAFE_LITERALS]
    value = product[3]
    entries = value.entries
    cases = {
        "empty": (),
        "missing": entries[:-1],
        "duplicate": (entries[0], *entries[:-1]),
        "extra": (*entries, entries[0]),
        "reverse": tuple(reversed(entries)),
        "foreign": corpus["row", P.BIND_SAFE_LITERALS][3].entries,
        "family": tuple(e for e in entries if e.family is not F.AGGREGATE),
        "mutable": list(entries),
        "adjusted_count": (),
    }
    candidate = _graft(value, entries=cases[change])
    if change == "adjusted_count":
        candidate = _graft(
            candidate, summary=_graft(value.summary, demand_count=0, families=())
        )
    _reject(product, candidate, report.ProjectSQLRequirementIssue.ENTRIES)


@pytest.mark.parametrize(
    "change",
    (
        "position_bool",
        "ref",
        "demand",
        "subject",
        "family",
        "subkind",
        "origin",
        "definition",
        "stage",
        "input_use",
        "type_context",
    ),
)
def test_entry_scope_and_evidence_are_exact_not_equal_looking(corpus, change):
    product = corpus["row", P.BIND_SAFE_LITERALS]
    value = product[3]
    entry = next(
        e
        for e in value.entries
        if e.family is F.EXPRESSION and e.subkind is row.ProjectSQLExpressionRole.SELECT
    )
    other = next(
        e
        for e in value.entries
        if e is not entry and e.family is entry.family and e.subkind is entry.subkind
    )
    scope = entry.scope
    changes = {
        "position_bool": {"position": True},
        "ref": {"ref": other.ref},
        "demand": {"demand": other.demand},
        "subject": {"subject": other.subject},
        "family": {"family": F.LITERAL},
        "subkind": {"subkind": "select"},
        "origin": {"origin": other.origin},
        "definition": {"scope": _graft(scope, definition=product[1].sources[0].ref)},
        "stage": {"scope": _graft(scope, stages=(entry.ref,))},
        "input_use": {"scope": _graft(scope, input_uses=())},
        "type_context": {
            "demand": _graft(entry.demand, value_type=replace(entry.demand.value_type))
        },
    }
    bad = _graft(entry, **changes[change])
    _reject(
        product,
        _graft(value, entries=_changed(value.entries, entry, bad)),
        report.ProjectSQLRequirementIssue.ENTRIES,
    )


@pytest.mark.parametrize("case", ("path", "literal_tags"))
@pytest.mark.parametrize(
    "change",
    ("empty", "missing", "duplicate", "reverse", "kind", "source", "target", "ordinal"),
)
def test_bidirectional_related_demand_edges(corpus, case, change):
    product = corpus[case, P.BIND_SAFE_LITERALS]
    value = product[3]
    links = value.links
    mutations = {
        "empty": (),
        "missing": links[:-1],
        "duplicate": (links[0], *links[:-1]),
        "reverse": tuple(reversed(links)),
        "kind": (_graft(links[0], kind="single_match_root_proof"), *links[1:]),
        "source": (_graft(links[0], source=links[0].target), *links[1:]),
        "target": (_graft(links[0], target=links[0].source), *links[1:]),
        "ordinal": (_graft(links[0], position=False), *links[1:]),
    }
    _reject(
        product,
        _graft(value, links=mutations[change]),
        report.ProjectSQLRequirementIssue.LINKS,
    )


@pytest.mark.parametrize(
    "change",
    ("empty", "request", "state", "enforcement", "diagnostic", "proofs", "reverse"),
)
def test_original_obligations_proof_links_and_warnings_cannot_be_laundered(
    corpus, change
):
    product = corpus["partial_path", P.BIND_SAFE_LITERALS]
    value = product[3]
    index = next(
        i
        for i, r in enumerate(value.single_matches)
        if r.state is ProjectSingleMatchState.LEGAL_UNPROVED
    )
    original = value.single_matches[index]
    altered = {
        "request": _graft(
            original,
            original=_graft(
                original.original, request=value.single_matches[0].original.request
            ),
        ),
        "state": _graft(original, state=ProjectSingleMatchState.PROVED),
        "enforcement": _graft(original, enforcement_required=False),
        "diagnostic": _graft(original, diagnostic=replace(original.diagnostic)),
        "proofs": _graft(original, proof_entries=value.single_matches[0].proof_entries),
    }
    values = (
        ()
        if change == "empty"
        else tuple(reversed(value.single_matches))
        if change == "reverse"
        else _changed(value.single_matches, original, altered[change])
    )
    _reject(
        product,
        _graft(value, single_matches=values),
        report.ProjectSQLRequirementIssue.OBLIGATIONS,
    )


@pytest.mark.parametrize(
    "section,change",
    (
        ("hidden_realizations", "empty"),
        ("hidden_realizations", "available"),
        ("hidden_realizations", "entry"),
        ("aggregate_evidence", "empty"),
        ("aggregate_evidence", "foreign"),
        ("aggregate_evidence", "verdict"),
    ),
)
def test_realization_and_risk_categories_preserve_exact_typed_evidence(
    corpus, section, change
):
    product = corpus[
        "hidden_order" if section == "hidden_realizations" else "aggregate",
        P.BIND_SAFE_LITERALS,
    ]
    value = product[3]
    records = getattr(value, section)
    if change == "empty":
        changed = ()
    elif change == "available":
        changed = (_graft(records[0], posture="ordinary_available_value"),)
    elif change == "entry":
        changed = (_graft(records[0], entry=value.entries[0]),)
    elif change == "foreign":
        changed = (_graft(records[0], original=records[1].original), *records[1:])
    else:
        changed = (_graft(records[0], kind="enforcement_required"), *records[1:])
    _reject(product, _graft(value, **{section: changed}))


@pytest.mark.parametrize(
    "index", tuple(report.ProjectSQLRequirementIndexes.__dataclass_fields__)
)
@pytest.mark.parametrize("change", ("missing", "mutable", "wrong_member"))
def test_indexes_are_complete_immutable_exact_views(corpus, index, change):
    product = corpus["path", P.BIND_SAFE_LITERALS]
    value = product[3]
    original = getattr(value.indexes, index)
    assert original
    changed = {} if change == "missing" else dict(original)
    if change == "wrong_member":
        key = next(key for key, members in changed.items() if members)
        changed[key] = () if index != "by_ref" else value.entries[-1]
    replacement = changed if change == "mutable" else MappingProxyType(changed)
    _reject(
        product,
        _graft(value, indexes=_graft(value.indexes, **{index: replacement})),
        report.ProjectSQLRequirementIssue.INDEXES,
    )


@pytest.mark.parametrize(
    "change",
    (
        "count",
        "bool_count",
        "family",
        "family_members",
        "target",
        "proof",
        "enforcement",
        "pending",
        "risks",
    ),
)
def test_summary_is_inspectable_membership_not_an_adjustable_success_count(
    corpus, change
):
    case = (
        "hidden_order"
        if change == "pending"
        else "aggregate"
        if change == "risks"
        else "partial_path"
    )
    product = corpus[case, P.BIND_SAFE_LITERALS]
    value = product[3]
    summary = value.summary
    changes = {
        "count": {"demand_count": 0},
        "bool_count": {"demand_count": True},
        "family": {"families": ()},
        "family_members": {
            "families": (_graft(summary.families[0], entries=()), *summary.families[1:])
        },
        "target": {"target": "supported"},
        "proof": {"original_proved": ()},
        "enforcement": {"enforcement_required": ()},
        "pending": {"pending_realizations": ()},
        "risks": {"aggregate_evidence": ()},
    }
    _reject(
        product,
        _graft(value, summary=_graft(summary, **changes[change])),
        report.ProjectSQLRequirementIssue.SUMMARY,
    )


@pytest.mark.parametrize(
    "field",
    (
        "source_verification",
        "plan",
        "completed",
        "analysis_bundle",
        "selected_owner",
        "literal_policy",
        "envelope",
        "diagnostics",
        "input_uses",
    ),
)
def test_report_roots_and_captured_literal_request_are_exact(corpus, field):
    product = corpus["literal_tags", P.BIND_SAFE_LITERALS]
    value = product[3]
    foreign = corpus["row", P.PRESERVE_LITERALS][3]
    replacement = getattr(foreign, field)
    if field == "diagnostics":
        replacement = corpus["join", P.PRESERVE_LITERALS][3].diagnostics
    assert replacement is not getattr(value, field)
    _reject(
        product,
        _graft(value, **{field: replacement}),
        report.ProjectSQLRequirementIssue.ROOTS,
    )


def test_same_content_envelope_replacement_requires_a_new_report(corpus):
    roots, plan, source, value, checked, _ = corpus[
        "literal_tags", P.BIND_SAFE_LITERALS
    ]
    envelope = replace(plan.fixed_envelope)
    new_plan = _graft(plan, fixed_envelope=envelope)
    stale = _graft(source, plan=new_plan)
    with pytest.raises(ValueError):
        report.build_project_sql_requirement_report(stale)
    assert not report.verify_project_sql_requirement_report(value, stale).verified
    fresh = verify_project_sql_plan(
        new_plan, *roots, literal_policy=P.BIND_SAFE_LITERALS
    )
    assert fresh.verified
    assert not report.verify_project_sql_requirement_report(value, fresh).verified
    new = report.build_project_sql_requirement_report(fresh)
    assert report.verify_project_sql_requirement_report(new, fresh).verified
    with pytest.raises(ValueError):
        report.inspect_project_sql_requirement_report(
            _graft(checked, source_verification=fresh)
        )


def test_layer1_rejects_missing_demands_and_literal_constituents(corpus):
    _, plan, source, _, _, _ = corpus["literal_tags", P.BIND_SAFE_LITERALS]
    demand = next(
        d for d in plan.demands if type(d) is literals.ProjectSQLLiteralDemand
    )
    for bad in (
        _graft(plan, demands=()),
        _graft(
            plan,
            demands=_changed(
                plan.demands,
                demand,
                _graft(demand, requirements=demand.requirements[:-1]),
            ),
        ),
        _graft(
            plan, demands=_changed(plan.demands, demand, _graft(demand, contexts=()))
        ),
    ):
        stale = _graft(source, plan=bad)
        with pytest.raises(ValueError):
            report.build_project_sql_requirement_report(stale)


def test_owned_refs_empty_queries_and_immutable_products(corpus):
    _, plan, _, value, _, view = corpus["row", P.BIND_SAFE_LITERALS]
    foreign = corpus["literal_tags", P.BIND_SAFE_LITERALS][1]
    for query, ref in (
        (view.entry, plan.exports[0].ref),
        (view.for_subject, value.entries[0].ref),
        (view.for_definition, plan.blocks[0].ref),
        (view.for_stage, plan.sources[0].ref),
        (view.for_input_use, plan.exports[0].ref),
        (view.for_subject, foreign.source_ports[0].ref),
        (view.related, plan.exports[0].ref),
    ):
        with pytest.raises(ValueError):
            query(ref)
    with pytest.raises(ValueError):
        view.for_family("source_realization")
    with pytest.raises(ValueError):
        view.for_requirement(replace(value.entries[0].demand.source))
    for name in report.ProjectSQLRequirementIndexes.__dataclass_fields__:
        index = getattr(value.indexes, name)
        with pytest.raises(TypeError):
            index[None] = ()
    for original in (value, *value.entries, *value.links, value.summary, value.indexes):
        with pytest.raises((FrozenInstanceError, AttributeError, TypeError)):
            setattr(original, "position", 0)


def test_no_downstream_construction_classification_or_provider_access(
    corpus, monkeypatch
):
    products = [
        corpus[name, P.BIND_SAFE_LITERALS]
        for name in (
            "literal_tags",
            "aggregate",
            "path",
            "hidden_order",
            "set_membership",
        )
    ]

    def forbidden(*args, **kwargs):
        pytest.fail("Report crossed a producer/provider boundary")

    names = (
        "infer_row_expression",
        "build_project_sql_target_assessment",
        "prepare_project_sql_target_request",
        "canonical_capability_provider_inputs",
        "resolve_named_window_namespace",
        "build_project_completed_semantic_result",
        "build_project_query_block_ir",
        "build_project_sql_plan",
        "build_project_sql_bindings",
        "lookup_capability",
        "analyze_window_expression",
        "resolve_project_joined_namespace_reference",
    )
    for name, module in tuple(sys.modules.items()):
        if name.startswith("pietto.") and module is not None:
            for member in names:
                if hasattr(module, member):
                    monkeypatch.setattr(module, member, forbidden)
    for member in ("build", "classify"):
        monkeypatch.setattr(literals, member, forbidden)
    for _, _, source, _, _, _ in products:
        rebuilt = report.build_project_sql_requirement_report(source)
        assert report.verify_project_sql_requirement_report(rebuilt, source).verified
    for member in ("build_project_sql_requirement_report", "classify", "build_summary"):
        monkeypatch.setattr(report, member, forbidden)
    for _, _, source, value, checked, _ in products:
        assert report.verify_project_sql_requirement_report(value, source).verified
        assert (
            report.inspect_project_sql_requirement_report(checked).entries
            is value.entries
        )


def test_plan_verification_does_not_require_a_report(corpus, monkeypatch):
    roots, plan, _, _, _, _ = corpus["row", P.BIND_SAFE_LITERALS]

    def forbidden(*args, **kwargs):
        pytest.fail("Plan verification depends on its optional report")

    for name in (
        "build_project_sql_requirement_report",
        "verify_project_sql_requirement_report",
        "classify",
        "context_index",
        "index_members",
        "build_summary",
    ):
        monkeypatch.setattr(report, name, forbidden)
    assert verify_project_sql_plan(
        plan, *roots, literal_policy=P.BIND_SAFE_LITERALS
    ).verified


def test_uninitialized_report_verification_has_a_controlled_rejection():
    missing = object.__new__(report.ProjectSQLRequirementVerification)
    with pytest.raises(ValueError, match="VERIFIED"):
        report.inspect_project_sql_requirement_report(missing)


@pytest.mark.parametrize("failure", (KeyError, ValueError))
def test_report_errors_do_not_dump_source_payloads(corpus, monkeypatch, failure):
    source = corpus["literal_tags", P.BIND_SAFE_LITERALS][2]
    marker = "private-authored-payload-marker"

    def fail(*args, **kwargs):
        raise failure(marker)

    monkeypatch.setattr(report, "_build_report", fail)
    with pytest.raises(ValueError) as raised:
        report.build_project_sql_requirement_report(source)
    assert marker not in "".join(traceback.format_exception(raised.value))


def test_unhandled_report_taxonomy_is_closed(corpus):
    with pytest.raises(ValueError, match="variant"):
        report.classify(object(), {})
    plan = corpus["join", P.BIND_SAFE_LITERALS][1]
    demand = next(d for d in plan.demands if type(d) is joins.ProjectSQLJoinDemand)
    nodes, _, _ = report.context_index(plan)
    with pytest.raises(ValueError, match="subkind"):
        report.classify(_graft(demand, kind="join_rows"), nodes)
