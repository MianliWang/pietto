"""Real JOIN planning, contextual tails and exact obligation/proof retention."""

from pathlib import Path
from dataclasses import replace

import pytest

from pietto.ast_nodes import AuthoredJoinKind
from pietto._project import project_sql_plan_expressions as row
from pietto._project import project_sql_plan_joins as joining
from pietto._project.project_sql_plan import (
    ProjectSQLPlan,
    ProjectSQLPlanUnavailable,
    build_project_sql_plan,
)
from pietto._project.project_sql_plan_verification import verify_project_sql_plan
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from pietto._project.project_single_match import (
    ProjectSingleMatchState,
)
from _pietto_plan_selected import _graft
from _pietto_plan_joins import (
    _path_requests,
    _path_source,
    _product,
    _requests,
    _roots,
    _source,
)


TAIL = """    let first = lhs.id + 1
    let second = first + r.id
    where lhs.allow_any and second > 0
    select:
        computed = second + first
        repeated = second
        again = second
        constant = 1
"""


@pytest.fixture(scope="module")
def join_plans(tmp_path_factory: pytest.TempPathFactory):
    source = _source("left", tail=TAIL).replace(
        "    let first =",
        "    let last = rhs\n    full join last on r.id == last.id\n    let first =",
    )
    return tuple(
        _product(tmp_path_factory.mktemp("joined-plan"), source, _requests)
        for _ in range(2)
    )


@pytest.fixture(scope="module")
def proof_plans(tmp_path_factory: pytest.TempPathFactory):
    return tuple(
        _product(
            tmp_path_factory.mktemp("path-proof-plan"),
            _path_source(all_unique=True),
            _path_requests,
        )
        for _ in range(2)
    )


@pytest.mark.parametrize(
    "section",
    (
        "joins",
        "join_inputs",
        "join_ports",
        "join_tails",
        "single_matches",
        "single_match_proofs",
    ),
)
@pytest.mark.parametrize("change", ("empty", "omit", "duplicate", "reverse", "foreign"))
def test_every_join_inventory_is_complete(
    join_plans, proof_plans, section: str, change: str
):
    products = proof_plans if section == "single_match_proofs" else join_plans
    roots, plan, _ = products[0]
    foreign = products[1][1]
    values = getattr(plan, section)
    assert values
    altered = {
        "empty": (),
        "omit": values[1:],
        "duplicate": (*values, values[0]),
        "reverse": tuple(reversed(values)) if len(values) > 1 else (*values, values[0]),
        "foreign": getattr(foreign, section),
    }[change]
    candidate = _graft(plan, **{section: altered})
    assert not verify_project_sql_plan(candidate, *roots).verified, (section, change)
    checked = verify_project_sql_plan(plan, *roots)
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(_graft(checked, plan=candidate))


@pytest.mark.parametrize(
    "mutation",
    (
        "external_missing",
        "external_internal",
        "internal_missing",
        "internal_external",
        "wrong_input_source",
        "input_order",
        "input_bool",
        "join_kind",
        "join_rows",
        "join_source",
        "join_properties",
        "output_source",
        "output_field",
        "output_nulling",
        "output_old_nulling",
        "match_field",
        "match_post_image",
        "match_symbol",
        "match_scope",
        "site_evidence",
        "tail_field",
        "tail_port",
        "tail_join",
        "tail_source",
        "helper_visible",
        "request",
        "assessment",
        "warning",
        "enforcement",
        "obligation_pair",
        "obligation_boundary",
    ),
)
def test_exact_join_fields_and_scope_corruption(join_plans, mutation: str):
    roots, plan, _ = join_plans[0]
    foreign = join_plans[1][1]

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

    match_index = next(
        i
        for i, value in enumerate(plan.expressions)
        if isinstance(value, row.ProjectSQLMatchReference)
    )
    ref = plan.expressions[match_index]
    output_index = next(
        i
        for i, port in enumerate(plan.join_ports)
        if port.block is plan.joins[1].ref
        and port.kind is joining.ProjectSQLJoinPortKind.OUTPUT
        and len(port.nulling) == 2
    )
    post = plan.join_ports[output_index]
    post_symbol = next(symbol for symbol in plan.symbols if symbol.subject is post.ref)
    mutations = {
        "external_missing": lambda: changed("join_inputs", 0, producer=None),
        "external_internal": lambda: changed(
            "join_inputs", 0, producer=None, predecessor=plan.joins[0].ref
        ),
        "internal_missing": lambda: changed("join_inputs", 2, predecessor=None),
        "internal_external": lambda: changed(
            "join_inputs", 2, predecessor=None, producer=plan.join_inputs[0].producer
        ),
        "wrong_input_source": lambda: changed(
            "join_inputs", 0, source=foreign.join_inputs[0].source
        ),
        "input_order": lambda: changed(
            "joins", 0, inputs=tuple(reversed(plan.joins[0].inputs))
        ),
        "input_bool": lambda: changed("join_inputs", 0, ordinal=False),
        "join_kind": lambda: changed("joins", 0, kind=AuthoredJoinKind.INNER),
        "join_rows": lambda: changed(
            "joins", 0, rows=joining.ProjectSQLJoinRows.LEFT_EXISTS
        ),
        "join_source": lambda: changed("joins", 0, source=foreign.joins[0].source),
        "join_properties": lambda: changed(
            "joins", 0, properties=foreign.joins[0].properties
        ),
        "output_source": lambda: changed(
            "join_ports", output_index, source=plan.join_ports[0].ref
        ),
        "output_field": lambda: changed(
            "join_ports", output_index, field=replace(post.field)
        ),
        "output_nulling": lambda: changed("join_ports", output_index, nulling=()),
        "output_old_nulling": lambda: changed(
            "join_ports", output_index, nulling=post.original.nulling_joins
        ),
        "match_field": lambda: changed(
            "join_ports", 0, field=foreign.join_ports[0].field
        ),
        "match_post_image": lambda: changed(
            "expressions", match_index, port=post.ref, symbol=post_symbol
        ),
        "match_symbol": lambda: changed(
            "expressions", match_index, symbol=foreign.expressions[match_index].symbol
        ),
        "match_scope": lambda: changed(
            "expressions", match_index, site=plan.expression_sites[-1]
        ),
        "site_evidence": lambda: changed(
            "expression_sites", 0, evidence=foreign.expression_sites[0].evidence
        ),
        "tail_field": lambda: changed(
            "join_tails", 0, fields=tuple(reversed(plan.join_tails[0].fields))
        ),
        "tail_port": lambda: changed("join_tails", 0, ports=plan.joins[0].outputs),
        "tail_join": lambda: changed("join_tails", 0, join=plan.joins[0].ref),
        "tail_source": lambda: changed(
            "join_tails", 0, source=foreign.join_tails[0].source
        ),
        "helper_visible": lambda: _graft(plan, exports=(*plan.exports, post)),
        "request": lambda: changed(
            "single_matches", 0, request=foreign.single_matches[0].request
        ),
        "assessment": lambda: changed(
            "single_matches", 0, assessment=foreign.single_matches[0].assessment
        ),
        "warning": lambda: changed(
            "single_matches", 0, diagnostic=foreign.single_matches[0].diagnostic
        ),
        "enforcement": lambda: changed(
            "single_matches", 0, downstream_enforcement_required=False
        ),
        "obligation_pair": lambda: changed(
            "single_matches",
            0,
            input_pairs=(tuple(reversed(plan.single_matches[0].input_pairs[0])),),
        ),
        "obligation_boundary": lambda: changed(
            "single_matches", 0, joins=(plan.joins[1].ref,)
        ),
    }
    assert ref.site.role is row.ProjectSQLExpressionRole.MATCH
    assert not verify_project_sql_plan(mutations[mutation](), *roots).verified, mutation


@pytest.mark.parametrize(
    "mutation",
    (
        "proof_source",
        "proof_parent",
        "proof_children",
        "proof_boundary",
        "proof_obligation",
        "proof_producer",
        "proof_key",
        "proof_equality",
        "condition",
    ),
)
def test_direct_proof_images_are_not_replaceable(proof_plans, mutation: str):
    roots, plan, _ = proof_plans[0]
    foreign = proof_plans[1][1]
    first = plan.single_match_proofs[0]
    second = plan.single_match_proofs[1]
    assert first.parent is None and first.children == first.producers == ()
    assert len(first.source.source.roots) == 4
    if mutation == "condition":
        candidate = _graft(
            plan,
            joins=(
                _graft(plan.joins[0], source=foreign.joins[0].source),
                *plan.joins[1:],
            ),
        )
    else:
        fields = {
            "proof_source": {"source": foreign.single_match_proofs[0].source},
            "proof_parent": {"parent": first.ref},
            "proof_children": {"children": (second.ref,)},
            "proof_boundary": {"joins": (plan.joins[1].ref,)},
            "proof_obligation": {"obligation": plan.single_matches[1].ref},
            "proof_producer": {"producers": (plan.bindings.definitions[0].ref,)},
            "proof_key": {
                "source": _graft(
                    first.source,
                    source=_graft(
                        first.source.source,
                        roots=(
                            *first.source.source.roots[:2],
                            *first.source.source.roots[3:],
                        ),
                    ),
                )
            },
            "proof_equality": {
                "source": _graft(
                    first.source,
                    source=_graft(
                        first.source.source, roots=first.source.source.roots[:3]
                    ),
                )
            },
        }[mutation]
        candidate = _graft(
            plan,
            single_match_proofs=(
                _graft(first, **fields),
                *plan.single_match_proofs[1:],
            ),
        )
    assert not verify_project_sql_plan(candidate, *roots).verified, mutation


@pytest.mark.parametrize("reuse_identity", (False, True))
def test_repeated_requests_and_unrelated_warning_scopes(
    tmp_path: Path, reuse_identity: bool
):
    source = _source("left", "True")
    source += "query unused:" + _source("inner", "True").split("query result:", 1)[1]

    def requests(completed):
        first, second = _requests(completed)
        return first, first if reuse_identity else replace(first), second

    roots, _, view = _product(tmp_path, source, requests)
    assert len(roots[0].diagnostics) == (2 if reuse_identity else 3)
    assert len(view.single_matches) == 2
    a, b = view.single_matches
    assert (a.request is b.request) is reuse_identity
    assert (a.assessment is b.assessment) is reuse_identity
    assert a.diagnostic is roots[0].single_matches.entries[0].diagnostic
    assert b.diagnostic is roots[0].single_matches.entries[1].diagnostic
    assert (a.diagnostic is b.diagnostic) is reuse_identity
    assert all(
        o.assessment.state is ProjectSingleMatchState.LEGAL_UNPROVED
        and o.downstream_enforcement_required
        for o in view.single_matches
    )


@pytest.mark.parametrize("invalid", ("cross", "unit", "owner"))
def test_invalid_single_match_blocks_the_project(tmp_path: Path, invalid: str):
    source = _source("cross" if invalid == "cross" else "inner", "True")

    def requests(completed):
        request = _requests(completed)[0]
        if invalid == "unit":
            return (replace(request, unit="distinct_values"),)
        if invalid == "owner":
            return (replace(request, owner=completed.effective_outputs.owners[0]),)
        return (request,)

    roots = _roots(tmp_path, source, requests)
    assert not roots[0].ok and any(d.code == "PIE-S2338" for d in roots[0].diagnostics)
    assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlanUnavailable)


def test_every_join_origin_and_demand_is_mandatory(proof_plans):
    roots, plan, _ = proof_plans[0]
    for section in ("origins", "demands"):
        values = getattr(plan, section)
        indexes = [
            i
            for i, value in enumerate(values)
            if isinstance(value, joining.ProjectSQLJoinDemand)
            or isinstance(
                getattr(value, "evidence", None),
                joining.ProjectSQLJoinWitness.__value__,
            )
        ]
        assert indexes
        for index in indexes:
            omitted = _graft(plan, **{section: (*values[:index], *values[index + 1 :])})
            assert not verify_project_sql_plan(omitted, *roots).verified, (
                section,
                index,
            )
            value = values[index]
            altered = (
                _graft(value, kind=joining.ProjectSQLJoinDemandKind.MATCH_INPUT)
                if section == "demands"
                and value.kind is not joining.ProjectSQLJoinDemandKind.MATCH_INPUT
                else _graft(value, subject=plan.sources[0].ref)
            )
            candidate = _graft(
                plan, **{section: (*values[:index], altered, *values[index + 1 :])}
            )
            assert not verify_project_sql_plan(candidate, *roots).verified


def test_no_semantic_or_proof_reconstruction_and_no_verifier_allocation(
    proof_plans, monkeypatch: pytest.MonkeyPatch
):
    from pietto._project import project_scalar_namespaces as namespaces
    from pietto._project import project_single_match as proof
    from pietto._project import project_join_conditions as conditions
    from pietto._project import project_query_block_ir as ir
    from pietto._project import project_sql_plan as planning

    roots, plan, _ = proof_plans[0]

    def forbidden(*args, **kwargs):
        raise AssertionError("Planning/verification cannot reconstruct authority")

    for module, names in (
        (
            namespaces,
            (
                "infer_row_expression",
                "resolve_project_joined_namespace_reference",
                "build_project_joined_let_namespaces",
                "analyze_project_joined_namespace_expression",
            ),
        ),
        (proof, ("_single_boundary_proofs", "_right_proofs")),
        (
            conditions,
            ("build_project_join_conditions", "rebuild_project_join_condition"),
        ),
        (ir, ("build_project_query_block_ir",)),
    ):
        for name in names:
            monkeypatch.setattr(module, name, forbidden)
    fresh = build_project_sql_plan(*roots)
    assert isinstance(fresh, ProjectSQLPlan)
    for name in ("build_project_sql_plan", "build_project_sql_bindings", "_blockers"):
        monkeypatch.setattr(planning, name, forbidden)
    for cls in (
        joining.ProjectSQLJoin,
        joining.ProjectSQLJoinInput,
        joining.ProjectSQLJoinPort,
        joining.ProjectSQLSingleMatchProof,
        row.ProjectSQLMatchReference,
    ):
        monkeypatch.setattr(cls, "__init__", forbidden)
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified, checked.issues
    view = inspect_project_sql_plan(checked)
    assert view.plan is plan and view.obligations_for_join(plan.joins[0].ref)


@pytest.mark.parametrize(
    "mutation",
    (
        "let_ordinal",
        "prefix_ordinal",
        "on_ordinal",
        "match_field_ordinal",
        "select_ordinal",
    ),
)
def test_bool_ordinals_cannot_replace_join_context_metadata(join_plans, mutation: str):
    roots, plan, _ = join_plans[0]
    let = plan.let_values[0].site.evidence
    on = plan.joins[0].source.condition.references[0]
    targets = {
        "let_ordinal": (let.occurrence, "source_ordinal"),
        "prefix_ordinal": (let.namespace, "binding_ordinal"),
        "on_ordinal": (on, "position"),
        "match_field_ordinal": (on.environment.fields[0], "position"),
        "select_ordinal": (plan.projections[0].semantic, "selected_output_ordinal"),
    }
    target, field = targets[mutation]
    original = getattr(target, field)
    assert type(original) is int and original == 0
    checked = verify_project_sql_plan(plan, *roots)
    assert checked.verified
    object.__setattr__(target, field, False)
    try:
        assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlanUnavailable)
        assert not verify_project_sql_plan(plan, *roots).verified
        with pytest.raises(ValueError, match="VERIFIED"):
            inspect_project_sql_plan(checked)
    finally:
        object.__setattr__(target, field, original)


@pytest.mark.parametrize("mutation", ("stage", "prefix", "reference_environment"))
def test_joined_post_namespace_must_be_its_actual_context(join_plans, mutation: str):
    from pietto._project.project_scalar_namespaces import ProjectScalarNamespaceStage

    roots, plan, _ = join_plans[0]
    site = plan.filters[0].site
    if mutation == "reference_environment":
        target = site.references[0].reference
        field = "environment"
        replacement = (
            join_plans[1][1].filters[0].site.references[0].reference.environment
        )
    else:
        target = site.namespace
        field = "stage" if mutation == "stage" else "let_values"
        replacement = (
            ProjectScalarNamespaceStage.POST_JOIN_INPUT if mutation == "stage" else ()
        )
    original = getattr(target, field)
    object.__setattr__(target, field, replacement)
    try:
        assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlanUnavailable)
        assert not verify_project_sql_plan(plan, *roots).verified
    finally:
        object.__setattr__(target, field, original)


@pytest.mark.parametrize("mutation", ("state", "candidates", "ready"))
def test_matching_authority_status_and_candidates_remain_coherent(
    join_plans, mutation: str
):
    from pietto._project.project_join_conditions import ProjectJoinReferenceState

    roots, plan, _ = join_plans[0]
    condition = plan.joins[0].source.condition
    reference = condition.references[0]
    target, field, replacement = {
        "state": (reference, "state", ProjectJoinReferenceState.UNKNOWN),
        "candidates": (reference, "candidates", ()),
        "ready": (condition, "ready", False),
    }[mutation]
    original = getattr(target, field)
    object.__setattr__(target, field, replacement)
    try:
        assert isinstance(build_project_sql_plan(*roots), ProjectSQLPlanUnavailable)
        assert not verify_project_sql_plan(plan, *roots).verified
    finally:
        object.__setattr__(target, field, original)
