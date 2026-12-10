"""Whole-plan conformance witnesses retained at their first failing boundary."""

from copy import copy
from dataclasses import replace

import pytest

from _pietto_plan_differential import (
    construction,
    assessment,
    _field,
    _record,
    _change,
)
from pietto.ast_nodes import BinaryExpr, LiteralExpr
from pietto._project.project_sql_plan import ProjectSQLPlan
from pietto._project import project_sql_plan_literals as literals
from pietto._project import project_sql_plan_portable as portable
from pietto._project import project_sql_plan_portable_schema as schema
from pietto._project import project_sql_plan_pure_boundary as pure
from pietto._project import project_sql_plan_requirements as reports


LITERAL_ANCESTRY_SOURCE = """shape Row:
    id: Int
source rows: Row = postgres.table("rows")
query result:
    from rows
    select:
        value = id + 1
"""


@pytest.mark.parametrize("retain_leaf", (False, True), ids=("all-contexts", "ancestor"))
def test_literal_ancestry_cannot_disagree_with_retained_report_links(
    tmp_path, retain_leaf
):
    verified = construction(
        tmp_path / "project",
        LITERAL_ANCESTRY_SOURCE,
        literals.ProjectSQLLiteralPolicy.BIND_SAFE_LITERALS,
    )
    plan = verified.plan
    assert isinstance(plan, ProjectSQLPlan)
    assert verified.completed.ok and verified.verified
    assert len(plan.literal_slots) == len(plan.bind_uses) == 1
    (demand,) = tuple(
        d for d in plan.demands if type(d) is literals.ProjectSQLLiteralDemand
    )
    ancestor, leaf = demand.contexts
    assert type(ancestor.expression) is BinaryExpr
    assert ancestor.expression.operator == "+"
    assert ancestor.expression.right is leaf.expression
    assert type(leaf.expression) is LiteralExpr
    assert type(leaf.expression.value) is int and leaf.expression.value == 1
    assert demand.use.slot.site.position.literal is leaf.expression

    product = portable.build_project_sql_plan_portable(verified)
    assert portable.verify_project_sql_plan_portable(product, verified).verified
    original = pure.parse_project_sql_plan_document(product.canonical_bytes)
    assert original.status is pure.Status.OK
    assert original.document == product.document
    assert original.canonical_bytes == product.canonical_bytes
    report = product.context.report.report
    assert len(report.links) == 2
    assert tuple(link.kind.value for link in report.links) == (
        "literal_ancestor_context",
        "literal_ancestor_context",
    )
    assert all(link.source.demand is demand for link in report.links)
    assert tuple(link.target.demand for link in report.links) == (ancestor, leaf)

    (ref,) = tuple(ref for ref, value in product.bindings if value is demand)
    (record,) = tuple(r for r in product.document.records if r.ref == ref)
    assert record.kind == "project_sql_literal_demand"
    (field,) = tuple(f for f in record.fields if f.name == "contexts")
    assert field.value.tag is schema.Tag.SEQUENCE
    assert isinstance(field.value.data, tuple) and len(field.value.data) == 2
    expected_refs = tuple(
        schema.Value(schema.Tag.REF, ref)
        for context in (ancestor, leaf)
        for ref, value in product.bindings
        if value is context
    )
    assert field.value.data == expected_refs
    changed = replace(
        record,
        fields=tuple(
            replace(
                f,
                value=schema.Value(
                    schema.Tag.SEQUENCE, field.value.data[1:] if retain_leaf else ()
                ),
            )
            if f is field
            else f
            for f in record.fields
        ),
    )
    document = replace(
        product.document,
        records=tuple(changed if r is record else r for r in product.document.records),
    )
    assert changed != record and changed.ref == record.ref
    assert all(
        new is old if old is not record else new is changed
        for old, new in zip(product.document.records, document.records, strict=True)
    )
    # The expression, ancestry, demand and both report links remain declared.
    # This is an internal contradiction, independent of source authentication.
    outcome = pure.evaluate_project_sql_plan_document(document)
    graft = copy(product)
    object.__setattr__(graft, "document", document)
    assert not portable._corresponds(graft)
    assert portable.verify_project_sql_plan_portable(graft, verified).issues == (
        portable.RuntimeIssue.CORRESPONDENCE,
    )
    assert outcome.status is pure.Status.INVALID_RELATION, (
        "Literal context removal retained its authoritative report links, "
        f"but pure checking returned {outcome.status.value}."
    )
    assert outcome.canonical_bytes is None


def _relation_product(
    path, source, policy=literals.ProjectSQLLiteralPolicy.BIND_SAFE_LITERALS
):
    verified = construction(path, source, policy)
    supplied = assessment(verified)
    report = reports.build_project_sql_requirement_report(verified)
    checked = reports.verify_project_sql_requirement_report(report, verified)
    assert checked.verified
    product = portable.build_project_sql_plan_portable(
        verified, report=checked, assessment=supplied
    )
    assert report is not supplied.assessment.report
    assert portable.verify_project_sql_plan_portable(
        product, verified, assessment=supplied
    ).verified
    return verified, product


@pytest.fixture(scope="module")
def nested_literals(tmp_path_factory):
    source = LITERAL_ANCESTRY_SOURCE.replace(
        "value = id + 1",
        "first = (id + 1) * (2 + 3)\n        second = (id + 1) * (2 + 3)",
    )
    verified, product = _relation_product(
        tmp_path_factory.mktemp("nested") / "project", source
    )
    plan = verified.plan
    assert isinstance(plan, ProjectSQLPlan)
    demands = tuple(
        d for d in plan.demands if type(d) is literals.ProjectSQLLiteralDemand
    )
    assert len(demands) == len(plan.literal_slots) == len(plan.bind_uses) == 6
    assert [d.value.value for d in demands] == [1, 2, 3, 1, 2, 3]
    assert all(len(d.contexts) == 3 for d in demands)
    assert demands[0].contexts[0].site is not demands[3].contexts[0].site
    return verified, product, demands


def _reject_changed(product, record, name, replacement):
    assert _field(record, name) != replacement
    document = _change(product.document, record, name, replacement)
    changed = tuple(r for r in document.records if r.ref == record.ref)
    assert len(changed) == 1 and _field(changed[0], name) == replacement
    outcome = pure.evaluate_project_sql_plan_document(document)
    assert outcome.status is pure.Status.INVALID_RELATION
    assert outcome.canonical_bytes is None


@pytest.mark.parametrize(
    "mutation", ("empty", "missing_leaf", "reverse", "duplicate", "foreign_context")
)
def test_contexts_are_complete_ordered_and_local(nested_literals, mutation):
    _, product, demands = nested_literals
    record = _record(product, demands[0])
    contexts = _field(record, "contexts").data
    assert isinstance(contexts, tuple) and len(contexts) == 3
    foreign = _field(_record(product, demands[3]), "contexts").data
    assert isinstance(foreign, tuple) and len(foreign) == 3
    replacement = {
        "empty": (),
        "missing_leaf": contexts[:-1],
        "reverse": tuple(reversed(contexts)),
        "duplicate": (contexts[0], contexts[0], contexts[2]),
        "foreign_context": (foreign[0], *contexts[1:]),
    }[mutation]
    _reject_changed(
        product, record, "contexts", schema.Value(schema.Tag.SEQUENCE, replacement)
    )


@pytest.mark.parametrize(
    "mutation",
    (
        "empty",
        "shortened",
        "reversed",
        "wrong_operand",
        "negative_operand",
        "foreign_parent",
        "malformed_step",
    ),
)
def test_ancestry_connects_its_actual_context_root_to_the_bound_leaf(
    nested_literals, mutation
):
    _, product, demands = nested_literals
    record = _record(product, demands[0].use.slot.site.position)
    ancestry = _field(record, "ancestry").data
    assert isinstance(ancestry, tuple) and len(ancestry) == 2
    first = ancestry[0].data
    assert isinstance(first, tuple) and len(first) == 2
    assert first[1] == schema.Value(schema.Tag.INTEGER, "0")
    foreign = _field(
        _record(product, demands[3].use.slot.site.position), "ancestry"
    ).data
    assert isinstance(foreign, tuple)
    replacement = {
        "empty": (),
        "shortened": ancestry[1:],
        "reversed": tuple(reversed(ancestry)),
        "wrong_operand": (
            schema.Value(
                schema.Tag.SEQUENCE, (first[0], schema.Value(schema.Tag.INTEGER, "1"))
            ),
            ancestry[1],
        ),
        "negative_operand": (
            schema.Value(
                schema.Tag.SEQUENCE, (first[0], schema.Value(schema.Tag.INTEGER, "-1"))
            ),
            ancestry[1],
        ),
        "foreign_parent": (foreign[0], ancestry[1]),
        "malformed_step": (schema.Value(schema.Tag.SEQUENCE, first[:1]), ancestry[1]),
    }[mutation]
    _reject_changed(
        product, record, "ancestry", schema.Value(schema.Tag.SEQUENCE, replacement)
    )


@pytest.mark.parametrize("report_number", (0, 1))
@pytest.mark.parametrize(
    "mutation",
    (
        "missing",
        "duplicate",
        "reverse",
        "wrong_position",
        "swapped_target",
        "foreign_target",
        "foreign_source",
        "wrong_kind",
    ),
)
def test_literal_links_use_each_reports_own_ordered_entries(
    nested_literals, report_number, mutation
):
    _, product, demands = nested_literals
    supplied = product.context.assessment
    assert supplied is not None
    report_pair = (product.context.report.report, supplied.assessment.report)
    report, other = report_pair[report_number], report_pair[1 - report_number]
    assert set(map(id, report.entries)).isdisjoint(map(id, other.entries))
    assert tuple(e.demand for e in report.entries) == tuple(
        e.demand for e in other.entries
    )
    links = tuple(link for link in report.links if link.source.demand is demands[0])
    assert len(links) == 3
    assert tuple(link.target.demand for link in links) == demands[0].contexts
    record = _record(product, report)
    values = _field(record, "links").data
    assert isinstance(values, tuple) and len(values) == 18
    if mutation in ("missing", "duplicate", "reverse"):
        replacement = {
            "missing": values[1:],
            "duplicate": (values[0], *values),
            "reverse": tuple(reversed(values)),
        }[mutation]
        _reject_changed(
            product, record, "links", schema.Value(schema.Tag.SEQUENCE, replacement)
        )
        return
    record = _record(product, links[0])
    (foreign_target,) = tuple(
        e for e in other.entries if e.demand is demands[0].contexts[0]
    )
    (foreign_source,) = tuple(e for e in other.entries if e.demand is demands[0])
    name, replacement = {
        "wrong_position": ("position", schema.Value(schema.Tag.INTEGER, "1")),
        "swapped_target": (
            "target",
            schema.Value(schema.Tag.REF, _record(product, links[1].target).ref),
        ),
        "foreign_target": (
            "target",
            schema.Value(schema.Tag.REF, _record(product, foreign_target).ref),
        ),
        "foreign_source": (
            "source",
            schema.Value(schema.Tag.REF, _record(product, foreign_source).ref),
        ),
        "wrong_kind": (
            "kind",
            schema.Value(schema.Tag.ENUM, "single_match_root_proof"),
        ),
    }[mutation]
    _reject_changed(product, record, name, replacement)


def test_removing_contexts_and_all_their_links_still_contradicts_ancestry(tmp_path):
    verified = construction(
        tmp_path / "project",
        LITERAL_ANCESTRY_SOURCE,
        literals.ProjectSQLLiteralPolicy.BIND_SAFE_LITERALS,
    )
    product = portable.build_project_sql_plan_portable(verified)
    (demand,) = tuple(
        d
        for d in product.context.report.report.entries
        if d.family is reports.ProjectSQLDemandFamily.LITERAL
    )
    original = demand.demand
    assert isinstance(original, literals.ProjectSQLLiteralDemand)
    assert (
        len(original.contexts) == 2
        and len(original.use.slot.site.position.ancestry) == 1
    )
    empty = schema.Value(schema.Tag.SEQUENCE, ())
    document = _change(product.document, _record(product, original), "contexts", empty)
    document = _change(
        document, _record(product, product.context.report.report), "links", empty
    )
    document = replace(
        document,
        records=tuple(
            r for r in document.records if r.kind != "project_sql_demand_link"
        ),
    )
    outcome = pure.evaluate_project_sql_plan_document(document)
    assert (
        outcome.status is pure.Status.INVALID_RELATION
        and outcome.canonical_bytes is None
    )


def test_pure_literal_repair_never_calls_runtime_helpers_or_encoding(
    nested_literals, monkeypatch
):
    _, product, _ = nested_literals

    def forbidden(*args, **kwargs):
        pytest.fail("Pure checking called a runtime producer or verifier")

    for module, name in (
        (literals, "demand_contexts"),
        (reports, "build_project_sql_requirement_report"),
        (reports, "verify_project_sql_requirement_report"),
        (portable, "_encode_context"),
        (portable, "verify_project_sql_plan_portable"),
    ):
        monkeypatch.setattr(module, name, forbidden)
    outcome = pure.parse_project_sql_plan_document(product.canonical_bytes)
    assert (
        outcome.status is pure.Status.OK
        and outcome.canonical_bytes == product.canonical_bytes
    )


def test_literal_link_positions_include_both_direct_root_proof_links(tmp_path):
    from _pietto_plan_joins import _roots, _path_source, _path_requests
    from pietto._project.project_sql_plan import build_project_sql_plan
    from pietto._project.project_sql_plan_joins import ProjectSQLJoinDemand
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    source = _path_source(all_unique=True)
    assert source.endswith("        id = lhs.id\n")
    roots = _roots(tmp_path, source + "        flag = 1\n", _path_requests)
    policy = literals.ProjectSQLLiteralPolicy.BIND_SAFE_LITERALS
    plan = build_project_sql_plan(*roots, literal_policy=policy)
    assert isinstance(plan, ProjectSQLPlan)
    verified = verify_project_sql_plan(plan, *roots, literal_policy=policy)
    assert verified.verified
    product = portable.build_project_sql_plan_portable(verified)
    report = product.context.report.report
    kinds = tuple(link.kind.value for link in report.links)
    assert set(kinds) == {"literal_ancestor_context", "single_match_root_proof"}
    root_links = tuple(
        link for link in report.links if link.kind.value == "single_match_root_proof"
    )
    assert len(root_links) == len(plan.single_matches) == 2
    assert all(
        isinstance(link.source.demand, ProjectSQLJoinDemand) for link in root_links
    )
    for obligation in plan.single_matches:
        (proof,) = tuple(
            proof
            for proof in plan.single_match_proofs
            if proof.obligation is obligation.ref
        )
        assert proof.parent is None and proof.children == ()
        assert proof.source.source is obligation.assessment.proofs[0]
        assert proof.source.source.kind.value == "matched_key"
        (root_link,) = tuple(
            link
            for link in root_links
            if isinstance(link.source.demand, ProjectSQLJoinDemand)
            and link.source.demand.witness is obligation
        )
        assert isinstance(root_link.target.demand, ProjectSQLJoinDemand)
        assert root_link.target.demand.witness is proof
    (link,) = tuple(
        link for link in report.links if link.kind.value == "literal_ancestor_context"
    )
    assert link.position == len(report.links) - 1 and link.position > 0
    assert (
        pure.evaluate_project_sql_plan_document(product.document).status
        is pure.Status.OK
    )
    _reject_changed(
        product,
        _record(product, link),
        "position",
        schema.Value(schema.Tag.INTEGER, "0"),
    )


@pytest.mark.parametrize(
    ("kind", "policy"),
    (
        ("semi", literals.ProjectSQLLiteralPolicy.BIND_SAFE_LITERALS),
        ("anti", literals.ProjectSQLLiteralPolicy.PRESERVE_LITERALS),
    ),
)
def test_a_prefix_any_join_document_keeps_its_right_membership_and_rows(
    tmp_path, kind, policy
):
    """A JOIN-prefix `[not] any` plans one hidden SEMI/ANTI JOIN (the corpus's
    `semi`/`anti` JOIN before S6): a document whose right input lost its match
    ports, or whose JOIN keeps the other kind's rows, is refused."""
    from _pietto_plan_differential import join_source

    negation = "not " if kind == "anti" else ""
    source = join_source("inner").replace(
        "    inner join r on True\n",
        f"    where {negation}any(True for r in r)\n"
        "    let later = rhs\n    inner join later on True\n",
    )
    verified = construction(tmp_path / "project", source, policy, requests="direct")
    plan = verified.plan
    assert isinstance(plan, ProjectSQLPlan)
    assert [join.kind.value for join in plan.joins] == [kind, "inner"]
    join = plan.joins[0]
    (right,) = tuple(
        i for i in plan.join_inputs if i.join is join.ref and i.ordinal == 1
    )
    assert len(right.ports) == len(join.outputs) == 3
    rows = {"semi": "left_exists", "anti": "left_not_exists"}
    other = rows["anti" if kind == "semi" else "semi"]
    assert join.rows.value == rows[kind]
    product = portable.build_project_sql_plan_portable(verified)
    assert portable.verify_project_sql_plan_portable(product, verified).verified
    for record, field, value in (
        (right, "ports", schema.Value(schema.Tag.SEQUENCE, ())),
        (join, "rows", schema.Value(schema.Tag.ENUM, other)),
    ):
        changed = _change(product.document, _record(product, record), field, value)
        outcome = pure.evaluate_project_sql_plan_document(changed)
        assert outcome.status is pure.Status.INVALID_RELATION, field
        assert outcome.canonical_bytes is None


ORDERING_PAIR = """shape Row:
    id: Int
    other: Int | None
source rows: Row = postgres.table("rows")
table first:
    from rows
    select:
        id
        other
    order by:
        id desc
        other
    limit 1
table second:
    from rows
    select:
        id
        other
    order by:
        other asc
        id desc
    limit 1
query result:
    from first
    let r = second
    cross join r
    select:
        first_id = first.id
        second_id = r.id
"""


def _provided_at(plan, name, kind):
    from pietto._project.project_ir_properties import (
        ProjectIRPropertyStage,
        ProjectIRProvidedRelationOrdering,
    )

    (definition,) = tuple(
        d for d in plan.bindings.definitions if d.entry.owner.definition.name == name
    )
    (boundary,) = tuple(
        b
        for b in plan.result_boundaries
        if b.definition is definition.ref and b.kind.value == kind
    )
    assert isinstance(boundary.properties, ProjectIRPropertyStage)
    (provided,) = tuple(
        p
        for p in boundary.properties.provided
        if type(p) is ProjectIRProvidedRelationOrdering
        and p.output.occurrence.producer is boundary.operator.node
    )
    return boundary, provided


@pytest.fixture(scope="module")
def ordering_pair(tmp_path_factory):
    verified = construction(
        tmp_path_factory.mktemp("ordering-pair") / "project",
        ORDERING_PAIR,
        literals.ProjectSQLLiteralPolicy.PRESERVE_LITERALS,
    )
    plan = verified.plan
    assert isinstance(plan, ProjectSQLPlan)
    first, first_order = _provided_at(plan, "first", "relation_ordering")
    first_limit, limited_order = _provided_at(plan, "first", "limit")
    second, second_order = _provided_at(plan, "second", "relation_ordering")
    assert (
        first.properties is first_limit.properties
        and first.properties is not second.properties
    )
    assert (
        first_order is not limited_order
        and first_order.output is not limited_order.output
    )
    assert first_order.items is limited_order.items
    assert tuple(item.direction for item in first_order.items) == ("desc", None)
    assert tuple(item.direction for item in second_order.items) == ("asc", "desc")
    product = portable.build_project_sql_plan_portable(verified)
    assert portable.verify_project_sql_plan_portable(product, verified).verified
    return (
        verified,
        product,
        first,
        first_order,
        first_limit,
        limited_order,
        second,
        second_order,
    )


@pytest.mark.parametrize(
    "mutation",
    (
        "missing_items",
        "duplicate_items",
        "reversed_items",
        "foreign_items",
        "foreign_output",
        "same_owner_output",
        "foreign_evidence",
    ),
)
def test_provided_ordering_fields_preserve_exact_output_evidence_and_items(
    ordering_pair, mutation
):
    _, product, _, first, _, limited, _, second = ordering_pair
    record = _record(product, first)
    items = _field(record, "items").data
    assert isinstance(items, tuple) and len(items) == 2
    field, replacement = {
        "missing_items": ("items", schema.Value(schema.Tag.SEQUENCE, ())),
        "duplicate_items": (
            "items",
            schema.Value(schema.Tag.SEQUENCE, (items[0], items[0])),
        ),
        "reversed_items": (
            "items",
            schema.Value(schema.Tag.SEQUENCE, tuple(reversed(items))),
        ),
        "foreign_items": ("items", _field(_record(product, second), "items")),
        "foreign_output": (
            "output",
            schema.Value(schema.Tag.REF, _record(product, second.output).ref),
        ),
        "same_owner_output": (
            "output",
            schema.Value(schema.Tag.REF, _record(product, limited.output).ref),
        ),
        "foreign_evidence": (
            "evidence",
            schema.Value(schema.Tag.REF, _record(product, second.evidence).ref),
        ),
    }[mutation]
    _reject_changed(product, record, field, replacement)


def test_provided_ordering_requires_its_authored_clause_and_property_inventory(
    ordering_pair,
):
    verified, product, first_boundary, first, _, _, second_boundary, second = (
        ordering_pair
    )
    plan = verified.plan
    assert isinstance(plan, ProjectSQLPlan)
    (first_order,) = tuple(o for o in plan.orders if o.boundary is first_boundary.ref)
    (second_order,) = tuple(o for o in plan.orders if o.boundary is second_boundary.ref)
    assert first_order.source.owner is first.evidence.owner
    _reject_changed(
        product,
        _record(product, first_order.source),
        "clause",
        schema.Value(schema.Tag.REF, _record(product, second_order.source.clause).ref),
    )
    first_stage = _record(product, first_boundary.properties)
    second_stage = _record(product, second_boundary.properties)
    first_items = _field(first_stage, "provided").data
    second_items = _field(second_stage, "provided").data
    assert isinstance(first_items, tuple) and isinstance(second_items, tuple)
    first_ref = schema.Value(schema.Tag.REF, _record(product, first).ref)
    second_ref = schema.Value(schema.Tag.REF, _record(product, second).ref)
    assert first_items.count(first_ref) == second_items.count(second_ref) == 1
    document = _change(
        product.document,
        first_stage,
        "provided",
        schema.Value(
            schema.Tag.SEQUENCE,
            tuple(second_ref if v == first_ref else v for v in first_items),
        ),
    )
    document = _change(
        document,
        second_stage,
        "provided",
        schema.Value(
            schema.Tag.SEQUENCE,
            tuple(first_ref if v == second_ref else v for v in second_items),
        ),
    )
    assert len(document.records) == len(product.document.records)
    outcome = pure.evaluate_project_sql_plan_document(document)
    assert (
        outcome.status is pure.Status.INVALID_RELATION
        and outcome.canonical_bytes is None
    )


@pytest.mark.parametrize("field", ("output", "evidence", "items"))
def test_provided_ordering_schema_rejects_missing_and_wrong_kind_fields(
    ordering_pair, field
):
    _, product, _, first, _, _, _, _ = ordering_pair
    record = _record(product, first)
    missing = replace(record, fields=tuple(f for f in record.fields if f.name != field))
    document = replace(
        product.document,
        records=tuple(missing if r is record else r for r in product.document.records),
    )
    outcome = pure.evaluate_project_sql_plan_document(document)
    assert (
        outcome.status is pure.Status.INVALID_FIELD and outcome.canonical_bytes is None
    )
    # A valid record of a different domain is not an output, evidence or item.
    wrong = schema.Value(schema.Tag.REF, _record(product, first).ref)
    if field == "items":
        wrong = schema.Value(schema.Tag.SEQUENCE, (wrong,))
    document = _change(product.document, record, field, wrong)
    outcome = pure.evaluate_project_sql_plan_document(document)
    assert outcome.status is pure.Status.INVALID_REF and outcome.canonical_bytes is None
    assert outcome.record_position == product.document.records.index(record)
    assert outcome.field_position == ("output", "evidence", "items").index(field)


@pytest.mark.parametrize("member", ("carrier", "output", "evidence", "item"))
def test_provided_ordering_same_looking_runtime_grafts_are_not_document_authenticity(
    ordering_pair, member, monkeypatch
):
    verified, product, _, first, _, _, _, _ = ordering_pair
    original = {
        "carrier": first,
        "output": first.output,
        "evidence": first.evidence,
        "item": first.items[0],
    }[member]
    foreign = copy(original)
    assert foreign is not original and portable._fields(foreign) == portable._fields(
        original
    )
    graft = copy(product)
    object.__setattr__(
        graft,
        "bindings",
        tuple(
            (ref, foreign if value is original else value)
            for ref, value in product.bindings
        ),
    )
    assert (
        pure.evaluate_project_sql_plan_document(graft.document).status is pure.Status.OK
    )
    monkeypatch.setattr(
        portable,
        "_encode_context",
        lambda *_: pytest.fail("Correspondence called encoder"),
    )
    assert not portable._corresponds(graft)
    assert portable.verify_project_sql_plan_portable(graft, verified).issues == (
        portable.RuntimeIssue.CORRESPONDENCE,
    )


def test_provided_ordering_pure_check_has_no_runtime_dependency(
    ordering_pair, monkeypatch
):
    from pietto._project.project_ir_properties import ProjectIRProvidedRelationOrdering
    from pietto._project import project_ir_construction

    _, product, _, _, _, _, _, _ = ordering_pair

    def forbidden(*args, **kwargs):
        pytest.fail("Pure ORDER check called runtime construction/correspondence")

    monkeypatch.setattr(ProjectIRProvidedRelationOrdering, "__post_init__", forbidden)
    monkeypatch.setattr(project_ir_construction, "_row_properties", forbidden)
    monkeypatch.setattr(portable, "_encode_context", forbidden)
    monkeypatch.setattr(portable, "_corresponds", forbidden)
    outcome = pure.parse_project_sql_plan_document(product.canonical_bytes)
    assert (
        outcome.status is pure.Status.OK
        and outcome.canonical_bytes == product.canonical_bytes
    )
