"""Full eligible literal domains and independent binding correspondence."""

from dataclasses import replace

import pytest

from pietto._project.project_completed_semantics import (
    ProjectConcreteCompletedSemanticResult,
)

from _pietto_execution_binding import bind, proof_artifact, template
import _pietto_results_product as product
import _pietto_sql_emission as probe
from pietto._project.project_sql_emission import serialize_project_sql_emission
from pietto._project import project_execution_template as binding
from pietto._project import project_execution_binding_verification as checking


@pytest.fixture(scope="module")
def predicate(tmp_path_factory):
    return template(tmp_path_factory.mktemp("s04-predicate"))


def test_exact_inventory(predicate, tmp_path):
    other = template(tmp_path / "foreign")
    slot = predicate.slots[0]
    for pairs in (
        (),
        ((slot, 2), (slot, 2)),
        ((other.slots[0], 2),),
        ((replace(slot), 2),),
        {slot: 2},
    ):
        with pytest.raises(binding.BindingError, match="^BINDING_SLOTS$"):
            binding.bind_values(predicate, pairs)


def test_coordinated_values_arguments_and_old_artifact(predicate):
    a, b = bind(predicate, 2), bind(predicate, 3)
    for damaged, code in (
        (replace(a, values=(3,), arguments=(3,)), "LITERAL"),
        (replace(a, artifact=b.artifact), "LITERAL"),
        (replace(a, arguments=()), "STATE"),
        (replace(a, arguments=(True,)), "STATE"),
        (replace(a, template=replace(predicate)), "STATE"),
    ):
        with pytest.raises(binding.BindingError, match="^BINDING_%s$" % code):
            checking.verify_binding(damaged)
    # Even copying a superficially matching state does not change syntax evidence.
    damaged = replace(a, values=(3,), arguments=(3,))
    damaged = replace(damaged, _state=checking.binding_state(damaged))
    with pytest.raises(binding.BindingError, match="^BINDING_LITERAL$"):
        checking.verify_binding(damaged)


def test_signed_zero_is_not_python_equality(tmp_path):
    t = template(
        tmp_path, product.source("postgres").replace("renamed = id", "renamed = 1.0")
    )
    positive, negative = bind(t, 0.0), bind(t, -0.0)
    assert positive.arguments == negative.arguments
    assert checking.binding_state(positive) != checking.binding_state(negative)
    damaged = replace(positive, values=(-0.0,), arguments=(-0.0,))
    damaged = replace(damaged, _state=checking.binding_state(damaged))
    with pytest.raises(binding.BindingError, match="^BINDING_LITERAL$"):
        checking.verify_binding(damaged)


def test_structural_limit_and_original_context_are_not_slots(tmp_path):
    source = (
        product.source("postgres").replace(
            "    select:", "    where id > 1\n    select:"
        )
        + "    order by:\n        id desc\n    limit 2\n"
    )
    t = template(tmp_path, source)
    assert len(t.slots) == 1 and t.slots[0].original.site.position.role.value == "where"
    accepted = bind(t, 7)
    assert b" LIMIT 2" in accepted.artifact.rendered.sql
    assert b" ORDER BY " in accepted.artifact.rendered.sql
    with pytest.raises(binding.BindingError, match="^BINDING_SLOTS$"):
        binding.bind_values(t, ((t.slots[0], 7), ("limit", 3)))
    sites = t.artifact.request.plan.literal_sites
    limit = next(s.position.literal for s in sites if s.position.role.value == "limit")
    # The original graph is never mutated by production. This adversarial test
    # substitutes a structural value and restores its own fixture afterwards.
    original = limit.value
    assert type(original) is int
    try:
        object.__setattr__(limit, "value", original + 1)
        with pytest.raises(binding.BindingError, match="^BINDING_ARTIFACT$"):
            checking.verify_binding(accepted)
    finally:
        object.__setattr__(limit, "value", original)
    checking.verify_binding(accepted)
    with pytest.raises(binding.BindingError, match="^BINDING_INVENTORY$"):
        checking.verify_template(replace(t, artifact=accepted.artifact))


def test_native_use_order_count_and_anchors_are_verified(tmp_path):
    source = product.source("postgres").replace(
        "    select:", "    where id > 1 and other > 2\n    select:"
    )
    accepted = bind(template(tmp_path, source), 3, 4)
    uses = accepted.artifact.parameter_uses
    for wrong in (
        uses[::-1],
        uses[:1],
        (replace(uses[0], server_index=2), uses[1]),
        (replace(uses[0], physical_type="pg_text"), uses[1]),
    ):
        with pytest.raises(binding.BindingError, match="^BINDING_ARTIFACT$"):
            checking.verify_binding(
                replace(
                    accepted, artifact=replace(accepted.artifact, parameter_uses=wrong)
                )
            )


def test_proofs_rederived_and_unfulfilled_guard_refuses(tmp_path):
    outcome = proof_artifact(tmp_path / "proved")
    assert outcome.status == "VERIFIED", outcome
    assert outcome.artifact is not None
    t = binding.prepare_template(outcome.artifact)
    accepted = bind(t, 2)
    before = outcome.artifact.request.verification.completed
    after = accepted.artifact.request.verification.completed
    assert len(after.single_match_requests) == 1
    assert (
        after.single_matches.entries[0].proofs[0]
        is not before.single_matches.entries[0].proofs[0]
    )
    assert (
        after.single_matches.entries[0].proofs[0].kind
        == before.single_matches.entries[0].proofs[0].kind
    )
    rejected = proof_artifact(tmp_path / "unproved", proved=False)
    assert rejected.artifact is None
    assert any(
        b.detail == "original_enforcement_not_fulfilled" for b in rejected.blockers
    )
    with pytest.raises(binding.BindingError, match="^BINDING_ARTIFACT$"):
        binding.prepare_template(rejected.artifact)


@pytest.mark.parametrize("all_unique", [False, True])
def test_two_join_request_correspondence(tmp_path, all_unique):
    from _pietto_plan_joins import _roots, _path_source, _path_requests
    from pietto._project.model import build_empty_project_semantic_result
    from pietto._project.project_completed_semantics import (
        build_project_completed_semantic_result,
    )
    from pietto._project.project_single_match import ProjectSingleMatchScope

    original, _, _ = _roots(
        tmp_path, _path_source(all_unique=all_unique), _path_requests
    )
    # A non-unique second target keeps its own unfulfilled direct request.
    attribution = original.semantic_result.module_attribution_facts
    assert attribution is not None
    parsed = attribution._authority.parse_result
    image, nodes = binding._syntax_image(parsed, {})
    fresh = build_project_completed_semantic_result(
        build_empty_project_semantic_result(image)
    )
    assert type(fresh) is ProjectConcreteCompletedSemanticResult
    mapped = binding._requests(original, fresh, nodes)
    checking._obligations(original, mapped, nodes)
    assert tuple(r.scope for r in mapped.single_match_requests) == (
        ProjectSingleMatchScope.DIRECT_BINARY,
        ProjectSingleMatchScope.DIRECT_BINARY,
    )
    assert tuple(a.state for a in mapped.single_matches.entries) == tuple(
        a.state for a in original.single_matches.entries
    )
    first, second = mapped.single_match_requests
    assert first.use is not second.use and first.use.clause is not second.use.clause
    for before, after in zip(
        original.single_match_requests, mapped.single_match_requests, strict=True
    ):
        assert after.use.clause is nodes[id(before.use.clause)]
    from pietto._project.project_completed_semantics import (
        with_project_single_match_requests,
    )

    swapped = with_project_single_match_requests(
        fresh, tuple(reversed(mapped.single_match_requests))
    )
    with pytest.raises(binding.BindingError, match="^BINDING_OBLIGATIONS$"):
        checking._obligations(original, swapped, nodes)


def test_repeated_request_object_retains_alias_and_cardinality(tmp_path):
    from pietto._project.project_completed_semantics import (
        with_project_single_match_requests,
        build_project_completed_semantic_result,
    )
    from pietto._project.model import build_empty_project_semantic_result

    outcome = proof_artifact(tmp_path)
    assert outcome.artifact is not None
    original = outcome.artifact.request.verification.completed
    (request,) = original.single_match_requests
    original = with_project_single_match_requests(original, (request, request))
    attribution = original.semantic_result.module_attribution_facts
    assert attribution is not None
    parsed = attribution._authority.parse_result
    image, nodes = binding._syntax_image(parsed, {})
    fresh = build_project_completed_semantic_result(
        build_empty_project_semantic_result(image)
    )
    assert type(fresh) is ProjectConcreteCompletedSemanticResult
    mapped = binding._requests(original, fresh, nodes)
    assert len(mapped.single_match_requests) == 2
    assert mapped.single_match_requests[0] is mapped.single_match_requests[1]
    checking._obligations(original, mapped, nodes)
    split = with_project_single_match_requests(
        fresh,
        (mapped.single_match_requests[0], replace(mapped.single_match_requests[1])),
    )
    with pytest.raises(binding.BindingError, match="^BINDING_OBLIGATION_ALIAS$"):
        checking._obligations(original, split, nodes)


def test_unselected_retained_request_is_not_dropped(tmp_path):
    outcome = proof_artifact(tmp_path, retained=True)
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    t = binding.prepare_template(outcome.artifact)
    accepted = bind(t, 2)
    before = t.artifact.request.verification.completed
    after = accepted.artifact.request.verification.completed
    assert len(before.single_match_requests) == len(after.single_match_requests) == 2
    assert tuple(r.owner.definition.name for r in after.single_match_requests) == (
        "result",
        "unused",
    )
    checking.verify_binding(accepted)


def _witness(directory, target, variant):
    """The published v2 conformance query: its compiled template and its
    independently decoded public document."""
    item = probe.fixture(target, "Q_query_parameters", variant)
    _, outcome = probe.build_case(
        directory, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    return binding.prepare_live_template(outcome.artifact), document


def _parameterized(directory, target, variant):
    """The compiled template of the published v2 conformance query."""
    return _witness(directory, target, variant)[0]


def _named(t, *values):
    return tuple(zip(t.parameters, values, strict=True))


def _literals(t):
    return tuple((s, s.original.site.position.literal.value) for s in t.slots)


def test_the_header_is_bound_completely_by_its_own_parameters(tmp_path):
    t = _parameterized(tmp_path, "postgres", "preserve")
    other = _parameterized(tmp_path / "other", "postgres", "preserve")
    low, label = t.parameters
    for named in (
        None,
        (),
        ((low, 1),),
        ((label, "x"), (low, 1)),
        ((low, 1), (label, "x"), (label, "x")),
        ((other.parameters[0], 1), (label, "x")),
        ((replace(low), 1), (label, "x")),
        {low: 1, label: "x"},
    ):
        with pytest.raises(binding.BindingError, match="^BINDING_PARAMETERS$"):
            binding.bind_values(t, (), named)


def test_an_unregistered_binding_obligation_kind_never_binds(tmp_path, monkeypatch):
    t = _parameterized(tmp_path, "postgres", "preserve")
    accepted = binding.bind_values(t, (), _named(t, 1, "x"))
    monkeypatch.setattr(checking, "BINDING_CHECKS", {})
    # The binder reports any refusal of its own result as an invalid binding.
    with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
        binding.bind_values(t, (), _named(t, 1, "x"))
    with pytest.raises(binding.BindingError, match="^BINDING_OBLIGATION_KIND$"):
        checking.verify_binding(accepted)


def test_a_forged_parameter_binding_is_refused(tmp_path):
    t = _parameterized(tmp_path, "postgres", "preserve")
    accepted = binding.bind_values(t, (), _named(t, 1, "x"))
    other = binding.bind_values(t, (), _named(t, 2, "x"))
    for forged in (
        replace(accepted, parameters=(2, "x")),
        replace(accepted, arguments=other.arguments),
        replace(accepted, artifact=other.artifact),
        replace(accepted, artifact=t.artifact),
    ):
        with pytest.raises(binding.BindingError):
            checking.verify_binding(forged)
    # A verified statement of another template never stands in for this one.
    bound = _parameterized(tmp_path / "bound", "postgres", "bind")
    foreign = binding.bind_values(bound, _literals(bound), _named(bound, 1, "x"))
    with pytest.raises(binding.BindingError, match="^BINDING_TEMPLATE_BYTES$"):
        checking.verify_binding(replace(accepted, artifact=foreign.artifact))


WINDOW_COUNTS = """query result(k: Int, b: Int, p: Int):
    from rows
    select:
        id
        a = lag(id, k) window(order by id)
        n = ntile(b) window(order by id)
        t = nth_value(id, p) window(order by id rows between unbounded preceding and unbounded following)
"""


def test_a_window_count_check_reads_the_one_interval_table(tmp_path, monkeypatch):
    """verify_binding re-checks every bound count against the shared table and
    never binds a count whose obligation kind it does not know."""
    from pietto._project import project_sql_emission_windows as windowing

    item = probe.parameterized_fixture("postgres", WINDOW_COUNTS)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    t = binding.prepare_live_template(outcome.artifact)
    accepted = binding.bind_values(t, (), _named(t, 5, 5, 5))
    checking.verify_binding(accepted)
    narrowed = dict(windowing.STRUCTURAL_COUNT_INTERVAL)
    narrowed["postgres", "bucket"] = (1, 4)
    monkeypatch.setattr(windowing, "STRUCTURAL_COUNT_INTERVAL", narrowed)
    with pytest.raises(binding.BindingError, match="^BINDING_OBLIGATION$"):
        checking.verify_binding(accepted)
    monkeypatch.undo()
    checks = dict(checking.BINDING_CHECKS)
    del checks["structural_count_interval"]
    monkeypatch.setattr(checking, "BINDING_CHECKS", checks)
    with pytest.raises(binding.BindingError, match="^BINDING_OBLIGATION_KIND$"):
        checking.verify_binding(accepted)
