"""Full eligible literal domains and independent binding correspondence."""

from dataclasses import replace
from datetime import date, datetime, timezone
from decimal import Decimal
from uuid import UUID
import json

import pytest

from pietto._project.project_completed_semantics import (
    ProjectConcreteCompletedSemanticResult,
)
from pietto._project.project_sql_plan import ProjectSQLPlan

from _pietto_execution_binding import bind, proof_artifact, template
from _pietto_sql_query_parameters import MYSQL_TYPED_OPEN, typed_case
import _pietto_results_product as product
import _pietto_sql_emission as probe
import _pietto_target_conformance_cases as conformance
import _pietto_target_conformance_observation as observation
from pietto._project.project_sql_emission import serialize_project_sql_emission
from pietto._project import project_execution_template as binding
from pietto._project import project_execution_binding_verification as checking
from pietto._project import project_sql_emission_parameters as parameters


@pytest.fixture(scope="module")
def predicate(tmp_path_factory):
    return template(tmp_path_factory.mktemp("s04-predicate"))


def test_reusable_immutable_a_b_a_and_failed_bind(predicate):
    t = predicate
    supplied = [[t.slots[0], 9007199254740993]]
    a = binding.bind_values(t, supplied)
    supplied[0][1] = -7
    supplied.clear()
    b = bind(t, -1)
    assert a.values == a.arguments == (9007199254740993,)
    assert b.values == b.arguments == (-1,)
    assert t.slots[0].original.site.position.literal.value == 1
    assert a.artifact is not b.artifact
    with pytest.raises(binding.BindingError, match="^BINDING_VALUE:0:Int$"):
        bind(t, True)
    for item in (a, b, a):
        checking.verify_binding(item)
    assert "9007199254740993" not in repr(a)


@pytest.mark.parametrize(
    "value", [True, None, 1.0, "1", 2**63, -(2**63) - 1, [], object()]
)
def test_strict_int_rejection(predicate, value):
    with pytest.raises(binding.BindingError, match="^BINDING_VALUE:0:Int$"):
        bind(predicate, value)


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


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "seed,values,bad",
    [
        ("True", (False, True), (0, 1, None, "false")),
        ("1.5", (0.0, -0.0, 1.25), (1, True, float("inf"), float("nan"), None)),
        ('"seed"', ("", "雪é😀  ? %s $1", "x" * 1024), (b"x", None, "\ud800")),
    ],
)
def test_complete_eligible_domains(tmp_path, target, seed, values, bad):
    source = product.source(target).replace("renamed = id", "renamed = " + seed)
    t = template(tmp_path, source, target=target)
    for value in values:
        b = bind(t, value)
        checking.verify_binding(b)
        assert checking.atom(b.arguments[0]) == checking.atom(
            int(value) if target == "mysql" and type(value) is bool else value
        )
        if type(value) is str:
            original = b.artifact.parameter_uses[0].original
            real = parameters.representation(
                parameters.build_value(
                    b.artifact.request.plan,
                    original.ref,
                    target,
                    parameters.occurrence_uses(b.artifact.parameter_uses),
                ),
                target,
            )
            assert real["domain"]["max_characters"] == len(value)
    for value in bad:
        with pytest.raises(
            binding.BindingError, match="^BINDING_VALUE:0:%s$" % t.slots[0].tag
        ):
            bind(t, value)
    if seed == '"seed"':
        if target == "postgres":
            with pytest.raises(binding.BindingError, match="^BINDING_VALUE:0:Text$"):
                bind(t, "x\0y")
        else:
            assert bind(t, "x\0y").arguments == ("x\0y",)


def test_equal_distinct_slots_and_repeated_native_use(tmp_path):
    source = product.source("postgres").replace(
        "    select:", "    where id > 1 and other > 1\n    select:"
    )
    t = template(tmp_path, source)
    assert len(t.slots) == 2 and t.slots[0] is not t.slots[1]
    accepted = bind(t, 2, 3)
    assert accepted.arguments == (2, 3)
    with pytest.raises(binding.BindingError, match="^BINDING_SLOTS$"):
        binding.bind_values(t, ((t.slots[1], 2), (t.slots[0], 3)))
    leaves = [u.original for u in accepted.artifact.parameter_uses]
    occurrences = tuple((leaf, "pg_int8") for leaf in (leaves[0], leaves[0], leaves[1]))
    pg = parameters.allocate_uses("postgres", occurrences, 3)
    my = parameters.allocate_uses(
        "mysql", tuple((leaf, "my_signed_int") for leaf, _ in occurrences), 3
    )
    assert tuple(u.server_index for u in pg) == (1, 1, 2)
    assert tuple(u.server_index for u in my) == (1, 2, 3)
    # Pure mapping witness, not an invented emitted SQL/native repetition.
    for uses, family, expected in ((pg, "postgres", (2, 3)), (my, "mysql", (2, 2, 3))):
        from types import SimpleNamespace

        image = SimpleNamespace(
            request=SimpleNamespace(plan=accepted.artifact.request.plan, family=family),
            parameter_uses=uses,
        )
        assert checking.native_arguments(image, accepted.values) == expected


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


def test_value_dependent_arithmetic_and_sign(tmp_path):
    """A sign of a bound literal that never fits signed 64 bits is refused;
    a bound sum that only may leave them binds under the checked rule."""
    import _pietto_sql_emission as emission

    source = product.source("postgres").replace("renamed = id", "renamed = id + 1")
    document = json.loads(product.emission_input("postgres", lower=0, upper=10))
    document["sources"][0]["fields"][0]["representation"]["storage"] = {
        "kind": "pg_int4"
    }
    document["environment"] += [
        {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"},
        {
            "key": "parameter_protocol",
            "scope": "statement",
            "value": "postgres_extended",
        },
    ]
    _, outcome = emission.build_case(
        tmp_path / "arithmetic", source, json.dumps(document), "bind_safe_literals"
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    t = binding.prepare_template(outcome.artifact)
    assert bind(t, 2).arguments == (2,)
    # Q2: `id + (2**63 - 1)` meets signed 64 bits, so PostgreSQL's checked
    # bigint `+` bounds it; the bound statement says so and keeps the SQL.
    checked = bind(t, 2**63 - 1)
    assert checked.arguments == (2**63 - 1,)
    assert checked.artifact.rendered.sql == t.artifact.rendered.sql
    assert [
        r.evidence for r in checked.artifact.generated_requirements if r.evidence
    ] == [("target_checked_signed64_narrowing",)]
    signed = template(
        tmp_path / "signed",
        product.source("postgres").replace("renamed = id", "renamed = -1"),
    )
    assert bind(signed, 9007199254740993).arguments == (9007199254740993,)
    with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
        bind(signed, -(2**63))


def test_parameterless_keeps_owned_original(tmp_path):
    t = template(tmp_path, product.source("postgres"))
    b = bind(t)
    assert b.artifact is t.artifact and b.values == b.arguments == ()


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "case,variant",
    [
        ("R_fixed_direct", "table_bind"),
        ("R_fixed_direct", "query_bind"),
        ("S_fixed_named", "named_bind"),
        ("S_fixed_named", "imported_bind"),
        ("T_row_direct", "query_bind"),
        ("U_row_named", "imported_bind"),
    ],
)
def test_existing_fixed_site_closure(tmp_path, target, case, variant):
    import _pietto_sql_emission as probe
    from pietto._project.project_sql_emission import serialize_project_sql_emission

    item = probe.fixture(target, case, variant)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED"
    assert outcome.artifact is not None
    before = serialize_project_sql_emission(outcome)
    t = binding.prepare_template(outcome.artifact)
    values = tuple(v.value for v in outcome.artifact.fixed_values)
    accepted = bind(t, *values)
    checking.verify_binding(accepted)
    assert len(accepted.artifact.parameter_uses) == len(outcome.artifact.parameter_uses)
    assert serialize_project_sql_emission(outcome) == before
    assert accepted.arguments == probe.decoded_arguments(probe.decode_public(before))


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


@pytest.mark.parametrize(
    "case,variant,role",
    [
        ("A_window_navigation", "offsets", "window_argument"),
        ("A_window_frame", "rows", "frame"),
    ],
)
def test_window_static_arguments_and_frames_do_not_become_slots(
    tmp_path, case, variant, role
):
    import json
    import _pietto_sql_emission as probe

    item = probe.fixture("postgres", case, variant)
    contract = json.loads(item["contract"])
    contract["environment"].append(
        dict(key="parameter_protocol", scope="statement", value="postgres_extended")
    )
    source = item["source"].replace("    select:", "    where id > 1\n    select:")
    checked, outcome = probe.build_case(
        tmp_path, source, json.dumps(contract), "bind_safe_literals"
    )
    assert outcome.status == "VERIFIED", outcome
    assert outcome.artifact is not None
    t = binding.prepare_template(outcome.artifact)
    assert all(s.original.site.position.role.value == "where" for s in t.slots)
    assert type(checked.plan) is ProjectSQLPlan
    assert any(s.position.role.value == role for s in checked.plan.literal_sites)
    accepted = bind(t, 2)
    checking.verify_binding(accepted)
    static = tuple(
        s
        for s in accepted.artifact.request.plan.literal_sites
        if s.position.role.value == role
    )
    assert static and all(
        s.disposition.value == "preserved_with_reason" for s in static
    )
    with pytest.raises(binding.BindingError, match="^BINDING_SLOTS$"):
        binding.bind_values(t, (*tuple((s, 2) for s in t.slots), (static[0], 2)))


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


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("variant", ["preserve", "bind", "let_bind"])
def test_a_parameter_binding_rederives_the_template_statement(
    tmp_path, target, variant
):
    t = _parameterized(tmp_path, target, variant)
    assert [(p.name, p.tag, p.nullable) for p in t.parameters] == [
        ("low", "Int", False),
        ("label", "Text", True),
    ]
    a = binding.bind_values(t, _literals(t), _named(t, 10, "x"))
    b = binding.bind_values(t, _literals(t), _named(t, -5, None))
    for item in (a, b, a):
        checking.verify_binding(item)
        # Every binding re-derives its facts; the statement bytes never change.
        assert item.artifact is not t.artifact
        assert item.artifact.rendered.sql == t.artifact.rendered.sql
    header = a.artifact.request.plan.parameters
    low = [u for u in a.artifact.parameter_uses if u.parameter is header[0]]
    if target == "postgres":
        # One `$n` per owner: every read of `low` reuses its first index.
        assert {u.server_index for u in low} == {1}
        assert len(a.arguments) == len(t.slots) + 2
    else:
        assert len(a.arguments) == len(a.artifact.parameter_uses) > len(t.slots) + 2
    assert a.arguments.count(10) == (len(low) if target == "mysql" else 1)
    assert None in b.arguments and "x" in a.arguments
    assert a.parameters == (10, "x") and b.parameters == (-5, None)


@pytest.mark.parametrize(
    ("values", "detail"),
    [
        ((True, "x"), "BINDING_PARAMETER:0:Int"),
        ((None, "x"), "BINDING_PARAMETER:0:Int"),
        ((2**63, "x"), "BINDING_PARAMETER:0:Int"),
        ((1, 1), "BINDING_PARAMETER:1:Text"),
        ((1, "\0"), "BINDING_PARAMETER:1:Text"),
        # `above = low + 1` defers its range check to every binding.
        ((2**63 - 1, "x"), "BINDING_INVALID"),
    ],
)
def test_a_parameter_value_is_checked_by_its_binding(tmp_path, values, detail):
    t = _parameterized(tmp_path, "postgres", "preserve")
    with pytest.raises(binding.BindingError, match="^%s$" % detail):
        binding.bind_values(t, (), _named(t, *values))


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


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("variant", sorted(probe.PARAMETER_POSITION_VARIANTS))
def test_each_position_witness_binds_to_its_decoded_arguments(
    tmp_path, target, variant
):
    """A result or post-aggregation witness binds through the product binder,
    which re-derives every obligation, and sends exactly the arguments the
    conformance runner decodes for it."""
    t, document = _witness(tmp_path, target, variant)
    values = probe.bindings("Q_query_parameters", variant)
    assert values is not None
    accepted = binding.bind_values(
        t, _literals(t), _named(t, *(values[p.name] for p in t.parameters))
    )
    checking.verify_binding(accepted)
    assert accepted.artifact.rendered.sql == t.artifact.rendered.sql
    assert accepted.arguments == probe.decoded_arguments(document, values)


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("variant", "values"),
    [
        # `id` proves over its whole int8 carrier: id * 2 and id + 1 leave it.
        ("grouped_null_high", {"low": 2, "high": None}),
        ("grouped_value_high", {"low": 1, "high": 1}),
        ("result_contains_a", {"low": -1, "label": "a"}),
        # `id * low` and `low + 1` both leave int8 here.
        ("result_null_label", {"low": 2**63 - 1, "label": None}),
    ],
)
def test_a_position_binding_outside_its_proven_range_is_refused(
    tmp_path, target, variant, values
):
    """MySQL refuses each binding. On PostgreSQL a bound range that meets
    signed 64 bits is the checked bigint operation (Q2), so only `low + 1`
    past the int8 top, a range wholly outside them, is refused."""
    t, _ = _witness(tmp_path, target, variant)
    named = _named(t, *(values[p.name] for p in t.parameters))
    if target == "postgres" and variant != "result_null_label":
        accepted = binding.bind_values(t, _literals(t), named)
        checking.verify_binding(accepted)
        assert ("target_checked_signed64_narrowing",) in [
            r.evidence for r in accepted.artifact.generated_requirements
        ]
        return
    with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
        binding.bind_values(t, _literals(t), named)


QUALIFY_ONLY = """query result(low: Int, label: Text | None):
    from rows
    where contains(text, label)
    select:
        id
        r = row_number() window(order by id)
    qualify:
        r <= low + 1
"""


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_the_qualify_obligation_alone_refuses_its_overflowing_binding(tmp_path, target):
    """QUALIFY `r <= low + 1` is this body's only Int obligation, so only the
    predicate-stage range refuses the int8 top."""
    item = probe.parameterized_fixture(target, QUALIFY_ONLY)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    t = binding.prepare_live_template(outcome.artifact)
    checking.verify_binding(binding.bind_values(t, (), _named(t, 2**63 - 2, None)))
    with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
        binding.bind_values(t, (), _named(t, 2**63 - 1, None))


# The S04r positions the conformance witnesses leave out, each compiled and
# bound through the product binder: the closed builtin value arguments, a
# DISTINCT ORDER key's constant leaf, MIN over a dependent LET and SATISFYING
# over a JOIN; then two cross-feature templates: a computed parameter key with
# a window and QUALIFY over the grouped output, and one parameter as a LET
# value, a window count and a QUALIFY operand under a LET ORDER key and LIMIT;
# and Int arithmetic with a typed NULL (D-12) in SELECT and a LET.
COMPILED_POSITIONS = {
    "builtins_distinct": (
        """query result(low: Int, label: Text | None):
    from rows
    where starts_with(label, text) or ends_with(label, text) or label is None
    select distinct:
        id
        b = upper(label)
        c = trim(label)
        d = coalesce(label, text)
        e = nullif(label, text)
        g = coalesce(low, id)
        h = sign(low)
        s = id + low
    order by:
        id + low
""",
        {"low": 0, "label": "x"},
    ),
    "let_min": (
        """query result(low: Int, high: Int | None):
    from rows
    let s = id + high
    let k = id * low
    group by:
        k
    select:
        k
        lo = min(s)
""",
        {"low": 1, "high": None},
    ),
    "joined_satisfying": (
        """query result(low: Int):
    from rows
    let r = rows
    inner join r on rows.id == r.id
    group by:
        rows.id
    select:
        k = rows.id
        n = count()
    having:
        n > low
""",
        {"low": 1},
    ),
    "grouped_window": (
        """query result(low: Int):
    from rows
    let k = id * low
    group by:
        k
    select:
        k
        n = count()
        r = row_number() window(order by n desc)
    qualify:
        r <= low
""",
        {"low": 0},
    ),
    "window_count_qualify": (
        """query result(step: Int, fill: Int | None):
    from rows
    let s = id * step
    select:
        id
        a = lag(id, step, fill) window(order by id)
    qualify:
        a > step
    order by:
        s desc
    limit 3
""",
        {"step": 1, "fill": None},
    ),
    "typed_null_arithmetic": (
        """query result(low: Int):
    from rows
    let y = id + None
    where id > low
    select:
        id
        plus = id + None
        times = None * 2
        negated = -(id + None)
        y
""",
        {"low": 0},
    ),
}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize("name", sorted(COMPILED_POSITIONS))
def test_every_result_position_compiles_and_binds(tmp_path, target, name):
    body, values = COMPILED_POSITIONS[name]
    item = probe.parameterized_fixture(target, body)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    t = binding.prepare_live_template(outcome.artifact)
    accepted = binding.bind_values(
        t, _literals(t), _named(t, *(values[p.name] for p in t.parameters))
    )
    checking.verify_binding(accepted)
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    assert accepted.arguments == probe.decoded_arguments(document, values)


WINDOW_COUNTS = """query result(k: Int, b: Int, p: Int):
    from rows
    select:
        id
        a = lag(id, k) window(order by id)
        n = ntile(b) window(order by id)
        t = nth_value(id, p) window(order by id rows between unbounded preceding and unbounded following)
"""
# (offset, bucket count, position) at each end of every target interval.
COUNT_LIMITS = {"postgres": 2**31 - 1, "mysql": 2**63 - 1}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_window_count_binds_only_inside_its_target_interval(tmp_path, target):
    item = probe.parameterized_fixture(target, WINDOW_COUNTS)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    t = binding.prepare_live_template(outcome.artifact)
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    top = COUNT_LIMITS[target]
    for values in ((0, 1, 1), (top, top, top)):
        accepted = binding.bind_values(t, (), _named(t, *values))
        checking.verify_binding(accepted)
        assert accepted.arguments == probe.decoded_arguments(
            document, dict(zip("kbp", values, strict=True))
        )
    for values in ((-1, 1, 1), (0, 0, 1), (0, 1, 0), (0, 1, -(2**63))):
        with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
            binding.bind_values(t, (), _named(t, *values))
    if target == "postgres":
        for values in ((top + 1, 1, 1), (0, top + 1, 1), (0, 1, top + 1)):
            with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
                binding.bind_values(t, (), _named(t, *values))
    with pytest.raises(binding.BindingError, match="^BINDING_PARAMETER:0:Int$"):
        binding.bind_values(t, (), _named(t, None, 1, 1))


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


def test_a_bigint_widened_narrow_template_binds_where_it_once_could_not(tmp_path):
    """Before PostgreSQL computed a narrow operation in bigint, the int4
    `-nullif(id, low)` kept an int4 carrier whose range no binding could
    narrow, so every bind failed; it is now proved statically and binds."""
    body = (
        "query result(low: Int):\n"
        "    from rows\n"
        "    select:\n"
        "        negated = -nullif(id, low)\n"
        "        summed = nullif(id, low) + id\n"
    )
    item = probe.parameterized_fixture("postgres", body)
    contract = json.loads(item["contract"])
    contract["sources"][0]["fields"][0]["representation"]["storage"] = {
        "kind": "pg_int4"
    }
    contract["sources"][0]["fields"][0]["representation"]["domain"] = {
        "kind": "int_range",
        "min": "0",
        "max": "5",
    }
    _, outcome = probe.build_case(
        tmp_path, item["source"], probe.encoded(contract).decode(), item["policy"]
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    document = json.loads(serialize_project_sql_emission(outcome))
    assert document["binding_obligations"] == []
    assert [c["representation"]["storage"] for c in document["columns"]] == [
        {"kind": "pg_int8"}
    ] * 2
    t = binding.prepare_live_template(outcome.artifact)
    for low in (0, 5, -(2**63)):
        accepted = binding.bind_values(t, _literals(t), _named(t, low))
        checking.verify_binding(accepted)
        assert accepted.artifact.rendered.sql == t.artifact.rendered.sql


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_bigint_binding_follows_the_checked_rule(tmp_path, target):
    """Q2: the template defers `id + low` and `low + 1` to each binding. On
    PostgreSQL a bound range that meets signed 64 bits is the target's
    checked bigint operation, whose evidence the bound statement carries; a
    range wholly outside them is refused. MySQL binds only a range that fits."""
    body = (
        "query result(low: Int):\n"
        "    from rows\n"
        "    select:\n"
        "        shifted = id + low\n"
        "        next = low + 1\n"
    )
    item = probe.parameterized_fixture(target, body)
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    document = json.loads(serialize_project_sql_emission(outcome))
    assert [o["kind"] for o in document["binding_obligations"]] == [
        "int_range_representable"
    ] * 2
    t = binding.prepare_live_template(outcome.artifact)

    def bound(low):
        accepted = binding.bind_values(t, _literals(t), _named(t, low))
        checking.verify_binding(accepted)
        assert accepted.artifact.rendered.sql == t.artifact.rendered.sql
        return [
            r.evidence for r in accepted.artifact.generated_requirements if r.evidence
        ]

    assert bound(0) == []
    if target == "mysql":
        with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
            binding.bind_values(t, _literals(t), _named(t, 5))
        return
    for low in (5, -(2**63), 2**63 - 2):
        assert bound(low) == [("target_checked_signed64_narrowing",)]
    with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
        binding.bind_values(t, _literals(t), _named(t, 2**63 - 1))


TYPED_WIRE = {
    "typed_timestamp": (
        [
            ("since", "Timestamp", False, None),
            ("day", "Date", False, None),
            ("floor", "Decimal", False, (9, 2)),
        ],
        ("1970-01-01 00:00:00.000000", "1970-01-01", "0"),
    ),
    "typed_uuid": (
        [("key", "UUID", False, None), ("unset", "UUID", True, None)],
        ("00112233-4455-6677-8899-aabbccddeeff", None),
    ),
}


@pytest.fixture(scope="module")
def typed_witnesses(tmp_path_factory):
    """Each typed PostgreSQL witness, built once: a binding never changes the
    template it binds."""
    return {
        variant: _witness(tmp_path_factory.mktemp(variant), "postgres", variant)
        for variant in TYPED_WIRE
    }


@pytest.mark.parametrize("variant", sorted(TYPED_WIRE))
def test_a_typed_witness_binds_to_its_canonical_text_arguments(
    typed_witnesses, variant
):
    """A Decimal, Date, Timestamp or UUID value travels as
    its canonical text, which its anchor casts, and a NULL as a typed NULL;
    the product binder and the conformance runner's own decoder agree."""
    t, document = typed_witnesses[variant]
    header, wire = TYPED_WIRE[variant]
    assert [(p.name, p.tag, p.nullable, p.decimal) for p in t.parameters] == header
    values = probe.bindings("Q_query_parameters", variant)
    assert values is not None
    accepted = binding.bind_values(
        t, _literals(t), _named(t, *(values[p.name] for p in t.parameters))
    )
    checking.verify_binding(accepted)
    assert accepted.artifact.rendered.sql == t.artifact.rendered.sql
    assert accepted.parameters == tuple(values.values())
    assert accepted.arguments == wire == probe.decoded_arguments(document, values)


@pytest.mark.parametrize(
    ("value", "text"),
    [
        (Decimal("9999999.99"), "9999999.99"),
        (Decimal("-9999999.99"), "-9999999.99"),
        (Decimal("12.50"), "12.5"),
        (Decimal("1E+2"), "100"),
        (Decimal("-0.00"), "0"),
        (Decimal("0.010"), "0.01"),
    ],
)
def test_a_decimal_value_binds_by_value_within_its_declared_carrier(
    typed_witnesses, value, text
):
    """A Decimal(9, 2) value binds when it is exactly a numeric(9, 2): its text
    has no exponent, trailing zero or negative zero, so equal values send one
    text whatever their scale."""
    t, _ = typed_witnesses["typed_timestamp"]
    values = {**_typed_values("typed_timestamp"), "floor": value}
    accepted = binding.bind_values(
        t, (), _named(t, *(values[p.name] for p in t.parameters))
    )
    assert accepted.arguments[-1] == text


def _typed_values(variant):
    values = probe.bindings("Q_query_parameters", variant)
    assert values is not None
    return dict(values)


@pytest.mark.parametrize(
    ("variant", "name", "value"),
    [
        ("typed_timestamp", "since", datetime(1970, 1, 1, tzinfo=timezone.utc)),
        ("typed_timestamp", "since", date(1970, 1, 1)),
        ("typed_timestamp", "since", datetime(999, 12, 31)),
        ("typed_timestamp", "since", datetime(9999, 12, 31, 23, 59, 59, 499_999 + 1)),
        ("typed_timestamp", "since", "1970-01-01 00:00:00"),
        ("typed_timestamp", "since", None),
        ("typed_timestamp", "day", datetime(1970, 1, 1)),
        ("typed_timestamp", "day", "1970-01-01"),
        ("typed_timestamp", "day", date(999, 12, 31)),
        ("typed_timestamp", "floor", Decimal("0.001")),
        ("typed_timestamp", "floor", Decimal("10000000")),
        ("typed_timestamp", "floor", Decimal("NaN")),
        ("typed_timestamp", "floor", Decimal("-Infinity")),
        ("typed_timestamp", "floor", 0),
        ("typed_timestamp", "floor", 0.5),
        ("typed_timestamp", "floor", "0"),
        ("typed_uuid", "key", "00112233-4455-6677-8899-aabbccddeeff"),
        ("typed_uuid", "key", UUID(int=1).bytes),
        ("typed_uuid", "key", None),
    ],
)
def test_a_typed_value_is_checked_by_its_binding(typed_witnesses, variant, name, value):
    """Exact Python types: decimal.Decimal (finite, exactly within the declared
    precision and scale), datetime.date (not a datetime) and a naive
    datetime.datetime in the civil interval from 1000-01-01, uuid.UUID; NULL
    only when declared nullable. Nothing is coerced or rounded."""
    t, _ = typed_witnesses[variant]
    values = {**_typed_values(variant), name: value}
    ordinal = [p.name for p in t.parameters].index(name)
    with pytest.raises(
        binding.BindingError,
        match=f"^BINDING_PARAMETER:{ordinal}:{t.parameters[ordinal].tag}$",
    ):
        binding.bind_values(t, (), _named(t, *(values[p.name] for p in t.parameters)))


@pytest.fixture(scope="module")
def mysql_typed(tmp_path_factory):
    """The MySQL S09 templates of the WHERE and mixed cell bodies, built once,
    each with its independently decoded public document."""
    result = {}
    for shape in ("where", "mixed"):
        _, outcome = typed_case(
            tmp_path_factory.mktemp(f"mysql-{shape}"), "mysql", MYSQL_TYPED_OPEN[shape]
        )
        assert outcome.status == "VERIFIED" and outcome.artifact is not None
        document = probe.decode_public(serialize_project_sql_emission(outcome))
        result[shape] = binding.prepare_live_template(outcome.artifact), document
    return result


@pytest.mark.parametrize(
    ("shape", "values", "wire"),
    (
        (
            "where",
            {
                "since": datetime(2026, 11, 8, 1, 2, 3, 1),
                "day": None,
                "floor": Decimal("12.30"),
            },
            ("2026-11-08 01:02:03.000001", None, "12.3"),
        ),
        (
            "mixed",
            {"low": 3, "day": None, "floor": Decimal("-0.010")},
            (3, None, "-0.01", "-0.01", None),
        ),
    ),
)
def test_a_mysql_typed_template_sends_one_native_argument_per_read(
    mysql_typed, shape, values, wire
):
    """S09: MySQL sends each Decimal, Date or Timestamp read as its canonical
    text, which its anchor casts, one argument per `?` in SQL order and a
    NULL once per read; the caller's typed values stay as given, and the
    conformance runner's own decoder and receipt records agree."""
    t, document = mysql_typed[shape]
    supplied = tuple(values[p.name] for p in t.parameters)
    accepted = binding.bind_values(t, (), _named(t, *supplied))
    checking.verify_binding(accepted)
    assert accepted.artifact.rendered.sql == t.artifact.rendered.sql
    assert accepted.parameters == supplied
    assert accepted.arguments == wire == probe.decoded_arguments(document, values)
    assert conformance.parameter_records(document, values) == [
        observation.scalar(item) for item in wire
    ]


@pytest.mark.parametrize(
    ("name", "value"),
    [
        ("since", datetime(1970, 1, 1, tzinfo=timezone.utc)),
        ("since", date(1970, 1, 1)),
        ("since", datetime(999, 12, 31)),
        ("since", datetime(9999, 12, 31, 23, 59, 59, 499_999 + 1)),
        ("since", "1970-01-01 00:00:00"),
        ("since", None),
        ("day", datetime(1970, 1, 1)),
        ("day", "1970-01-01"),
        ("day", date(999, 12, 31)),
        ("floor", Decimal("0.001")),
        ("floor", Decimal("10000000")),
        ("floor", Decimal("NaN")),
        ("floor", Decimal("-Infinity")),
        ("floor", 0),
        ("floor", "0"),
    ],
)
def test_a_mysql_typed_value_is_checked_by_its_binding(mysql_typed, name, value):
    """The MySQL template checks each value as PostgreSQL does, before any
    native argument exists: nothing is coerced, rounded or clamped."""
    t, _ = mysql_typed["where"]
    values = {
        "since": datetime(1970, 1, 1),
        "day": date(1970, 1, 1),
        "floor": Decimal("0"),
        name: value,
    }
    ordinal = [p.name for p in t.parameters].index(name)
    with pytest.raises(
        binding.BindingError,
        match=f"^BINDING_PARAMETER:{ordinal}:{t.parameters[ordinal].tag}$",
    ):
        binding.bind_values(t, (), _named(t, *(values[p.name] for p in t.parameters)))


# Phase77 R08: the slot of P-R08-1's `100 / b`, P-R08-3's `b / 2` and
# P-R08-6's narrow `i / 2` (its fourth) under bind-safe, with the values that
# break its law (a dividend below 0, a divisor below 2) and some that keep it.
_DIVISION_SLOTS = {
    "r08_literal_by_bigint": (0, (-5, -(2**63)), (0, 7)),
    "r08_bigint_by_literal": (0, (1, 0, -2), (2, 3)),
    "r08_literal_cells": (3, (1, 0, -2), (3,)),
}


@pytest.mark.parametrize("target", ("mysql", "postgres"))
@pytest.mark.parametrize("form", sorted(_DIVISION_SLOTS))
def test_a_mysql_division_slot_binds_only_inside_its_law(tmp_path, form, target):
    """A binding derives the R08 cells again and runs their law on the bound
    values, so on MySQL, through the live and the compiled template alike, a
    bound dividend below 0 or divisor below 2 is BINDING_INVALID and one the
    law keeps binds to the template's SQL; PostgreSQL binds every one."""
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled

    _, outcome = probe.division_world(
        tmp_path, target, probe.DIVISION_CELLS[form], "bind_safe_literals"
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    slot, broken, kept = _DIVISION_SLOTS[form]
    fixed = [value.value for value in outcome.artifact.fixed_values]

    def values(value):
        return (*fixed[:slot], value, *fixed[slot + 1 :])

    for t in (
        binding.prepare_live_template(outcome.artifact),
        binding.prepare_compiled_template(loaded),
    ):
        for value in broken if target == "mysql" else ():
            with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
                bind(t, *values(value))
        for value in kept + (broken if target == "postgres" else ()):
            bound = bind(t, *values(value))
            assert bound.arguments == values(value)
            assert bound.artifact.rendered.sql == t.artifact.rendered.sql


@pytest.mark.parametrize("target", ("mysql", "postgres"))
def test_a_float_literal_product_slot_pair_binds_only_inside_its_fold(tmp_path, target):
    """A binding folds the two bound Float literals of `1.5 * 2.0` again, so
    through the live and the compiled template alike, on both targets, two
    non-zero values whose product rounds to zero are BINDING_INVALID, as
    PostgreSQL's `*` fails them where MySQL's returns 0.0; a subnormal
    product or a zero factor binds to the template's SQL."""
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled

    _, outcome = probe.numeric_world(
        tmp_path,
        target,
        "query result:\n    from rows\n    select:\n        id\n        r = 1.5 * 2.0\n",
        "bind_safe_literals",
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    for t in (
        binding.prepare_live_template(outcome.artifact),
        binding.prepare_compiled_template(loaded),
    ):
        for pair in ((1e-195, 1e-195), (5e-324, 0.5), (-5e-324, 0.5)):
            with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
                bind(t, *pair)
        for pair in ((1e-160, 1e-160), (5e-324, 0.75), (0.0, 1e-195)):
            bound = bind(t, *pair)
            assert bound.arguments == pair
            assert bound.artifact.rendered.sql == t.artifact.rendered.sql


_FLOAT_FIXED = (
    "query m:\n    from rhs\n    where Float(id) == 2.0\n    group by:\n"
    "        key\n        id\n    select:\n        k = key\n        n = count()\n"
)
_FLOAT_READER = (
    "query p:\n    from rhs\n    group by:\n        key\n        id\n"
    "    select:\n        k = key\n        id\n        n = count()\n"
    "query m:\n    from p\n    where Float(id) == 2.0\n    select:\n        k\n"
    "        n\n"
)


@pytest.mark.parametrize("program", ("grouped_count", "reader_count", "grouped_plain"))
def test_a_float_slot_that_fixes_a_key_binds_only_below_2_53(tmp_path, program):
    """`Float(id) == 2.0`, in m's own WHERE or in that of m, a reader of p,
    fixes `id`, so lhs counts each row once over a JOIN onto m's key. From
    2**53 on two `Int` values cast to one double, and a binding derives the
    fix again from its value: through the live and the compiled template
    alike a bound value of that magnitude is BINDING_INVALID where the count
    reads the fix, and binds to the template's SQL where nothing does, as
    before. A smaller one binds. (MySQL blocks this `Float` cast.)"""
    from pietto._project.project_compiled_build import build_compiled
    from pietto._project.project_compiled_loading import load_compiled

    counted = program.endswith("_count")
    item = probe.join_witness(
        "postgres",
        (_FLOAT_READER if program == "reader_count" else _FLOAT_FIXED)
        + "query result:\n    from lhs\n    let g = m\n    left join g on g.k == lhs.id\n"
        + (
            "    group by lhs.id\n    select:\n        k = lhs.id\n"
            "        n = count(lhs.id)\n"
            if counted
            else "    select:\n        k = lhs.id\n        n = g.n\n"
        ),
        policy="bind_safe_literals",
    )
    _, outcome = probe.build_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    built = build_compiled(outcome.artifact)
    loaded = load_compiled(
        built.payload,
        expected_pin=built.pin,
        accepted_producer=built.producer,
        accepted_compatibility=built.compatibility,
    )
    for t in (
        binding.prepare_live_template(outcome.artifact),
        binding.prepare_compiled_template(loaded),
    ):
        assert [slot.tag for slot in t.slots] == ["Float"]
        for value in (2.0**53, -(2.0**53), 1e300):
            if counted:
                with pytest.raises(binding.BindingError, match="^BINDING_INVALID$"):
                    bind(t, value)
            else:
                assert bind(t, value).artifact.rendered.sql == t.artifact.rendered.sql
        for value in (2.0**53 - 1, -0.0, 0.5):
            bound = bind(t, value)
            assert bound.arguments == (value,)
            assert bound.artifact.rendered.sql == t.artifact.rendered.sql
