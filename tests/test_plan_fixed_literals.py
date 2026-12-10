"""Fixed original values through real roots, actual consumers and hostile envelopes."""

from dataclasses import FrozenInstanceError, replace
import sys

import pytest

from pietto.semantic.model import TypeKind, ValueTypeKind
from pietto._project import project_sql_plan as planner
from pietto._project import project_sql_plan_expressions as row
from pietto._project import project_sql_plan_literals as literal
from pietto._project import project_sql_plan_verification as verification
from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
from _pietto_plan_literals import BODY
from _pietto_plan_selected import (
    _roots,
    _graft,
)
from _pietto_plan_row import _source
from _pietto_project_join import (
    _source as _join_source,
)


P = literal.ProjectSQLLiteralPolicy
R = literal.ProjectSQLLiteralRole
Why = literal.ProjectSQLLiteralReason


def _product(path, source, policy=P.BIND_SAFE_LITERALS):
    roots = _roots(path, source)
    assert roots[0].ok, roots[0].diagnostics
    plan = planner.build_project_sql_plan(*roots, literal_policy=policy)
    assert isinstance(plan, planner.ProjectSQLPlan), getattr(plan, "blockers", ())
    checked = verification.verify_project_sql_plan(plan, *roots, literal_policy=policy)
    assert checked.verified, checked.issues
    return roots, plan, checked, inspect_project_sql_plan(checked)


@pytest.fixture(scope="module")
def products(tmp_path_factory):
    joined = _join_source('True and 1 == 1 and 1.0 > 0.0 and "x" == "x"').replace(
        "    select:\n        id = lhs.id\n", BODY
    )
    return tuple(
        _product(tmp_path_factory.mktemp("literals"), source)
        for source in (_source(BODY), joined)
    )


def _tuple_replaced(values, old, new):
    return tuple(new if value is old else value for value in values)


def _rejected(roots, plan, candidate):
    assert not verification.verify_fixed_literal_envelope(
        candidate, candidate.fixed_envelope, literal_policy=P.BIND_SAFE_LITERALS
    )
    checked = verification.verify_project_sql_plan(
        candidate, *roots, literal_policy=P.BIND_SAFE_LITERALS
    )
    assert not checked.verified
    stale = _graft(
        verification.verify_project_sql_plan(
            plan, *roots, literal_policy=P.BIND_SAFE_LITERALS
        ),
        plan=candidate,
    )
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(stale)


@pytest.mark.parametrize("collection", ("literal_sites", "literal_slots", "bind_uses"))
@pytest.mark.parametrize(
    "corruption", ("empty", "missing", "extra", "duplicate", "reordered", "mutable")
)
def test_complete_ordered_schema_and_use_inventories(products, collection, corruption):
    roots, plan, _, _ = products[0]
    values = getattr(plan, collection)
    changed = {
        "empty": (),
        "missing": values[:-1],
        "extra": (*values, values[0]),
        "duplicate": (values[0], *values[:-1]),
        "reordered": tuple(reversed(values)),
        "mutable": list(values),
    }[corruption]
    _rejected(roots, plan, _graft(plan, **{collection: changed}))


@pytest.mark.parametrize(
    "field",
    (
        "definition",
        "owner",
        "context",
        "context_ref",
        "literal",
        "value_type",
        "evidence",
        "expression",
        "role",
        "ancestry",
    ),
)
def test_context_role_type_and_source_identity_are_not_payload_equality(
    products, field
):
    roots, plan, _, _ = products[0]
    site = plan.literal_slots[0].site
    other = plan.literal_slots[1].site
    replacement = getattr(other.position, field)
    if replacement is getattr(site.position, field):
        replacement = None
    if field == "role":
        replacement = R.ORDER
    if field == "ancestry":
        replacement = ((site.position.literal, True),)
    bad = _graft(site, position=_graft(site.position, **{field: replacement}))
    _rejected(
        roots,
        plan,
        _graft(plan, literal_sites=_tuple_replaced(plan.literal_sites, site, bad)),
    )


@pytest.mark.parametrize(
    "change", ("span", "reason", "disposition", "ordinal", "structural")
)
def test_literal_correspondence_and_positive_eligibility(products, change):
    roots, plan, _, _ = products[0]
    site = (
        plan.literal_sites[0] if change == "structural" else plan.literal_slots[0].site
    )
    changes = {
        "span": {"span": None},
        "reason": {"reason": Why.TYPE_UNAVAILABLE},
        "disposition": {
            "disposition": literal.ProjectSQLLiteralDisposition.PRESERVED_WITH_REASON
        },
        "ordinal": {"ref": _graft(site.ref, position=True)},
        "structural": {
            "reason": None,
            "disposition": literal.ProjectSQLLiteralDisposition.BOUND,
        },
    }[change]
    bad = _graft(site, **changes)
    _rejected(
        roots,
        plan,
        _graft(plan, literal_sites=_tuple_replaced(plan.literal_sites, site, bad)),
    )


@pytest.mark.parametrize(
    "corruption",
    (
        "empty",
        "extra",
        "duplicate",
        "reordered",
        "mutable",
        "wrong_tag",
        "changed_value",
        "foreign_slot",
        "policy",
        "scope",
    ),
)
def test_fixed_envelope_independently_rejects_malformed_or_rebound_values(
    products, corruption
):
    roots, plan, _, _ = products[0]
    envelope = plan.fixed_envelope
    values = envelope.values
    wrong = _graft(values[0], value=22)
    changes = {
        "empty": {"values": ()},
        "extra": {"values": (*values, values[0])},
        "duplicate": {"values": (values[0], *values[:-1])},
        "reordered": {"values": tuple(reversed(values))},
        "mutable": {"values": list(values)},
        "wrong_tag": {
            "values": (
                _graft(values[0], tag=literal.ProjectSQLLiteralTag.BOOL),
                *values[1:],
            )
        },
        "changed_value": {"values": (wrong, *values[1:])},
        "foreign_slot": {"slots": products[1][1].literal_slots},
        "policy": {"policy": P.PRESERVE_LITERALS},
        "scope": {"scope": products[1][1].scope},
    }[corruption]
    _rejected(roots, plan, _graft(plan, fixed_envelope=_graft(envelope, **changes)))


@pytest.mark.parametrize(
    "tag,value",
    (
        ("Int", True),
        ("Int", 1.0),
        ("Float", 1),
        ("Bool", 1),
        ("Text", b"text"),
        ("Float", float("inf")),
        ("Float", float("nan")),
    ),
)
def test_exact_numeric_tags_and_finite_float(products, tag, value):
    _, plan, _, _ = products[0]
    original = next(v for v in plan.fixed_envelope.values if v.tag.value == tag)
    bad = _graft(original, value=value)
    envelope = _graft(
        plan.fixed_envelope,
        values=_tuple_replaced(plan.fixed_envelope.values, original, bad),
    )
    assert not verification.verify_fixed_literal_envelope(
        plan, envelope, literal_policy=P.BIND_SAFE_LITERALS
    )


def test_signed_zero_payload_corruption_does_not_fold_unary_minus(products):
    roots, plan, _, _ = products[0]
    original = next(
        v
        for v in plan.fixed_envelope.values
        if v.tag is literal.ProjectSQLLiteralTag.FLOAT
        and v.value == 0.0
        and v.slot.site.position.role is R.SELECT
    )
    assert type(original.value) is float and original.value.hex() == "0x0.0p+0"
    bad = _graft(original, value=-0.0)
    envelope = _graft(
        plan.fixed_envelope,
        values=_tuple_replaced(plan.fixed_envelope.values, original, bad),
    )
    _rejected(roots, plan, _graft(plan, fixed_envelope=envelope))


def test_policy_and_envelope_identity_invalidate_old_verification(products):
    roots, plan, checked, _ = products[0]
    assert not verification.verify_project_sql_plan(plan, *roots).verified
    copied = replace(plan.fixed_envelope)
    assert verification.verify_fixed_literal_envelope(
        plan, copied, literal_policy=P.BIND_SAFE_LITERALS
    )
    assert not verification.verify_project_sql_plan(
        plan, *roots, literal_policy=P.BIND_SAFE_LITERALS, envelope=copied
    ).verified
    for stale in (
        _graft(checked, literal_policy=P.PRESERVE_LITERALS),
        _graft(checked, envelope=copied),
        _graft(checked, plan=_graft(plan, fixed_envelope=copied)),
    ):
        with pytest.raises(ValueError, match="VERIFIED"):
            inspect_project_sql_plan(stale)
    changed = _graft(plan, fixed_envelope=copied)
    # Identical content requires fresh verification and matching origin witnesses.
    fresh = verification.verify_project_sql_plan(
        changed, *roots, literal_policy=P.BIND_SAFE_LITERALS
    )
    assert fresh.verified
    assert inspect_project_sql_plan(fresh).fixed_envelope is copied


def test_no_literal_fallback_or_missing_representation_requirements(products):
    roots, plan, checked, _ = products[0]
    original = next(
        e for e in plan.expressions if type(e) is row.ProjectSQLBoundLiteral
    )
    restored = row.ProjectSQLLiteral(
        ref=original.ref,
        site=original.site,
        expression=original.expression,
        value_type=original.value_type,
    )
    _rejected(
        roots,
        plan,
        _graft(plan, expressions=_tuple_replaced(plan.expressions, original, restored)),
    )
    for changes in (
        {
            "demands": tuple(
                d
                for d in plan.demands
                if not isinstance(d, literal.ProjectSQLLiteralDemand)
            )
        },
        {"demands": (*plan.demands[:-1], _graft(plan.demands[-1], contexts=()))},
        {"demands": (*plan.demands[:-1], _graft(plan.demands[-1], requirements=()))},
        {"origins": plan.origins[:-1]},
    ):
        bad = _graft(plan, **changes)
        assert not verification.verify_project_sql_plan(
            bad, *roots, literal_policy=P.BIND_SAFE_LITERALS
        ).verified
        with pytest.raises(ValueError, match="VERIFIED"):
            inspect_project_sql_plan(_graft(checked, plan=bad))


def test_unknown_extraction_evidence_preserves_without_forging_plan_evidence(products):
    _, plan, _, _ = products[0]
    position = plan.literal_slots[0].site.position
    assert (
        literal.classify(_graft(position, value_type=None), P.BIND_SAFE_LITERALS)
        is Why.TYPE_UNAVAILABLE
    )
    assert (
        literal.classify(_graft(position, role=R.UNKNOWN), P.BIND_SAFE_LITERALS)
        is Why.UNKNOWN_CONTEXT
    )
    value_type = position.value_type
    assert value_type is not None
    for changed in (
        replace(value_type, kind=ValueTypeKind.UNKNOWN),
        replace(
            value_type,
            resolved_type=replace(value_type.resolved_type, kind=TypeKind.TYPE_ALIAS),
        ),
    ):
        expected = (
            Why.TYPE_UNAVAILABLE
            if changed.kind is ValueTypeKind.UNKNOWN
            else Why.NON_BUILTIN
        )
        assert (
            literal.classify(_graft(position, value_type=changed), P.BIND_SAFE_LITERALS)
            is expected
        )
    # These are extraction-adapter controls using real retained positions, not
    # claims that deleting mandatory scalar facts produces a valid whole plan.
    assert verification.verify_fixed_literal_envelope(
        plan, plan.fixed_envelope, literal_policy=P.BIND_SAFE_LITERALS
    )


@pytest.mark.parametrize("alias", (False, True))
def test_consumed_type_arguments_are_structural_source_positions(tmp_path, alias):
    source = _source("    select:\n        key\n").replace(
        "key: Int | None",
        "key: Money | None" if alias else "key: Decimal(12, 2) | None",
    )
    if alias:
        source = "type Money = Decimal(12, 2)\n" + source
    source = "shape Unused:\n    other: Decimal(18, 4)\n" + source
    _, plan, _, _ = _product(tmp_path, source)
    sites = [s for s in plan.literal_sites if s.position.role is R.TYPE]
    assert [s.position.literal.value for s in sites] == [12, 2]
    assert all(
        s.reason is Why.SPECIALIZED
        and s.position.expression is None
        and s.position.value_type is None
        for s in sites
    )
    assert all(
        s.position.owner.definition.name == ("Money" if alias else "Row") for s in sites
    )
    assert plan.literal_slots == ()
    bad = _graft(
        plan, literal_sites=tuple(s for s in plan.literal_sites if s not in sites)
    )
    assert not verification.verify_fixed_literal_envelope(
        bad, bad.fixed_envelope, literal_policy=P.BIND_SAFE_LITERALS
    )


def test_all_literal_inventories_cannot_be_erased_together(products):
    roots, plan, _, _ = products[0]
    witnesses = (
        literal.ProjectSQLLiteralSite,
        literal.ProjectSQLLiteralSlot,
        literal.ProjectSQLFixedLiteralValue,
        literal.ProjectSQLBindUse,
    )
    bad = _graft(
        plan,
        literal_sites=(),
        literal_slots=(),
        bind_uses=(),
        fixed_envelope=_graft(plan.fixed_envelope, slots=(), values=()),
        demands=tuple(
            d
            for d in plan.demands
            if not isinstance(d, literal.ProjectSQLLiteralDemand)
        ),
        origins=tuple(o for o in plan.origins if not isinstance(o.evidence, witnesses)),
    )
    _rejected(roots, plan, bad)


def test_standalone_envelope_requires_exact_binding_scope(products):
    _, plan, _, _ = products[0]
    bad = _graft(plan, bindings=_graft(plan.bindings, scope=products[1][1].scope))
    assert not verification.verify_fixed_literal_envelope(
        bad, bad.fixed_envelope, literal_policy=P.BIND_SAFE_LITERALS
    )


def test_missing_envelope_and_uninitialized_plan_are_normalized_rejections(products):
    roots, _, checked, _ = products[0]
    bad = object.__new__(planner.ProjectSQLPlan)
    assert not verification.verify_project_sql_plan(
        bad, *roots, literal_policy=P.BIND_SAFE_LITERALS
    ).verified
    with pytest.raises(ValueError, match="VERIFIED"):
        inspect_project_sql_plan(_graft(checked, plan=bad))


@pytest.mark.parametrize(
    "what",
    (
        "slot_type",
        "slot_tag",
        "slot_site",
        "slot_scope",
        "use_slot",
        "use_expression",
        "use_role",
    ),
)
def test_exact_slot_and_actual_use_associations(products, what):
    roots, plan, _, _ = products[0]
    slot, use = plan.literal_slots[0], plan.bind_uses[0]
    slots = {
        "slot_type": _graft(slot, value_type=replace(slot.value_type)),
        "slot_tag": _graft(slot, tag=literal.ProjectSQLLiteralTag.TEXT),
        "slot_site": _graft(slot, site=plan.literal_slots[1].site),
        "slot_scope": _graft(slot, ref=_graft(slot.ref, scope=products[1][1].scope)),
    }
    uses = {
        "use_slot": _graft(use, slot=plan.literal_slots[1]),
        "use_expression": _graft(use, expression=plan.bind_uses[1].expression),
        "use_role": _graft(
            use, ref=_graft(use.ref, kind=planner.ProjectSQLPlanRefKind.EXPRESSION)
        ),
    }
    bad = (
        _graft(plan, literal_slots=(slots[what], *plan.literal_slots[1:]))
        if what in slots
        else _graft(plan, bind_uses=(uses[what], *plan.bind_uses[1:]))
    )
    _rejected(roots, plan, bad)


@pytest.mark.parametrize("payload", ([1], {"value": 1}, (1,), "1"))
def test_payload_shapes_are_closed_primitives(products, payload):
    roots, plan, _, _ = products[0]
    values = plan.fixed_envelope.values
    bad = _graft(
        plan,
        fixed_envelope=_graft(
            plan.fixed_envelope, values=(_graft(values[0], value=payload), *values[1:])
        ),
    )
    _rejected(roots, plan, bad)


def test_exact_refs_and_immutable_source_bearing_inspection(products):
    _, plan, _, view = products[0]
    foreign = products[1][1]
    for ref in (
        plan.literal_sites[0].ref,
        foreign.literal_slots[0].ref,
        plan.exports[0].ref,
    ):
        with pytest.raises(ValueError):
            view.fixed_value(ref)
    with pytest.raises(ValueError):
        view.literal_site(plan.literal_slots[0].ref)
    with pytest.raises(ValueError):
        view.literal_value(plan.literal_slots[0].ref)
    with pytest.raises(ValueError):
        view.literal_value(
            next(e.ref for e in plan.expressions if isinstance(e, row.ProjectSQLUnary))
        )
    for value in (
        plan.fixed_envelope,
        *plan.literal_sites,
        *plan.literal_slots,
        *plan.bind_uses,
        *plan.fixed_envelope.values,
    ):
        with pytest.raises((FrozenInstanceError, AttributeError, TypeError)):
            setattr(value, "ref", None)


def test_verification_and_inspection_never_allocate_classify_or_infer(
    products, monkeypatch
):
    roots, plan, checked, _ = products[0]

    def forbidden(*args, **kwargs):
        pytest.fail("Verification called a producer or eligibility classifier")

    names = (
        "infer_row_expression",
        "resolve_named_window_namespace",
        "analyze_window_expression",
        "build_project_sql_plan",
        "build_project_sql_bindings",
        "build_project_query_block_ir",
        "build_project_completed_semantic_result",
    )
    for name, module in tuple(sys.modules.items()):
        if name.startswith("pietto.") and module is not None:
            for member in names:
                if hasattr(module, member):
                    monkeypatch.setattr(module, member, forbidden)
    for module, member in (
        (literal, "classify"),
        (literal, "build"),
        (row, "scalar_nodes"),
        (row, "scalar_children"),
    ):
        monkeypatch.setattr(module, member, forbidden)
    assert verification.verify_fixed_literal_envelope(
        plan, plan.fixed_envelope, literal_policy=P.BIND_SAFE_LITERALS
    )
    assert verification.verify_project_sql_plan(
        plan, *roots, literal_policy=P.BIND_SAFE_LITERALS
    ).verified
    assert inspect_project_sql_plan(checked).literal_slots is plan.literal_slots


def test_unknown_literal_traversal_fails_closed() -> None:
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    with pytest.raises(ValueError, match="Unsupported literal expression"):
        tuple(
            literal.literal_nodes(
                UnknownExpression(
                    span=ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
                )
            )
        )


def test_unknown_literal_ancestry_fails_before_policy_exit() -> None:
    from pietto import ast_nodes as ast
    from types import SimpleNamespace
    from typing import Any, cast

    class UnknownExpression(ast.Expression):
        pass

    span = ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    position = SimpleNamespace(ancestry=((UnknownExpression(span=span), 0),))
    with pytest.raises(ValueError, match="Unsupported literal expression context"):
        literal.classify(cast(Any, position), P.PRESERVE_LITERALS)


def test_unknown_literal_schema_ancestry_fails_closed(products) -> None:
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    _, plan, _, _ = products[0]
    assert verification._literal_schema(plan, P.BIND_SAFE_LITERALS)
    site = plan.literal_slots[0].site
    unknown = UnknownExpression(span=site.position.literal.span)
    bad = _graft(site, position=_graft(site.position, ancestry=((unknown, 0),)))
    candidate = _graft(
        plan, literal_sites=_tuple_replaced(plan.literal_sites, site, bad)
    )
    assert verification._literal_schema(candidate, P.BIND_SAFE_LITERALS) is False
