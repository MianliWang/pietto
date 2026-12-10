"""Phase65 portable input, correspondence and actual process-family contracts."""

from __future__ import annotations

import json
from dataclasses import replace
from copy import copy

import pytest

from pietto._project import project_sql_plan_portable_schema as schema
from pietto._project import project_sql_plan_pure_boundary as pure
from pietto._project import project_sql_plan_portable as portable
from _pietto_plan_differential import (
    construction,
    CORPUS,
    assessment,
)


def test_supplied_catalog_remains_an_unmapped_residual(tmp_path):
    import _pietto_project_extension_provider as ext
    from _pietto_plan_profiles import REAL_FACTS, _database, _profile
    from pietto.semantic.extension_catalog import (
        ExtensionCatalogLookupScope,
        ExtensionCatalogEntryFamily,
        PostgreSQLCallableIdentity,
    )
    from pietto._project import project_sql_plan_target_assessment as target

    requested = ext._target(
        database_release="18", extension_release="extension-release-9"
    )
    selection = ext._selection(ext._catalog(target=requested))
    scope = ExtensionCatalogLookupScope(
        ExtensionCatalogEntryFamily.SCALAR_FUNCTION,
        PostgreSQLCallableIdentity("missing", (ext.slice5._builtin(),)),
    )
    catalog = ext._context(
        ext._requirements(ext._key("missing")), (0, scope, selection)
    )
    request = target.prepare_project_sql_target_request(
        _database(), base=_profile(_database(), REAL_FACTS), catalog_context=catalog
    )
    verified = construction(tmp_path / "source", CORPUS[0][1], CORPUS[0][2])
    value = target.build_project_sql_target_assessment(verified, request)
    supplied = target.verify_project_sql_target_assessment(value, verified, request)
    product = portable.build_project_sql_plan_portable(verified, assessment=supplied)
    view = pure.Inspection(
        pure.parse_project_sql_plan_document(product.canonical_bytes)
    )
    assert view.for_kind("target_catalog_residual")
    record = view.for_kind("project_sql_target_request")[0]
    missing = _change(
        product.document,
        record,
        "catalog_residuals",
        schema.Value(schema.Tag.SEQUENCE, ()),
    )
    assert pure.evaluate_project_sql_plan_document(missing).status is not pure.Status.OK


def test_field_roles_cycles_numeric_tags_and_foreign_bindings_reject(tmp_path):
    verified = construction(tmp_path / "source", CORPUS[1][1], CORPUS[1][2])
    product = portable.build_project_sql_plan_portable(verified)
    view = pure.Inspection(
        pure.parse_project_sql_plan_document(product.canonical_bytes)
    )
    input_use = view.for_kind("project_sql_input_use")[0]
    consumer = next(f.value for f in input_use.fields if f.name == "consumer")
    generated = next(
        r
        for r in view.for_kind("project_sql_source_map_entry")
        if next(f.value.data for f in r.fields if f.name == "nature")
        == "generated_structure"
    )
    fixed = next(
        r
        for r in view.for_kind("project_sql_fixed_literal_value")
        if next(f.value.data for f in r.fields if f.name == "tag") == "Int"
    )
    plan = view.for_kind("project_sql_plan")[0]
    for record, field, replacement in (
        (input_use, "producer", consumer),
        (generated, "nature", schema.Value(schema.Tag.ENUM, "syntax_correspondence")),
        (fixed, "value", schema.Value(schema.Tag.BOOLEAN, True)),
        (plan, "demands", schema.Value(schema.Tag.SEQUENCE, ())),
    ):
        outcome = pure.evaluate_project_sql_plan_document(
            _change(product.document, record, field, replacement)
        )
        assert outcome.status is not pure.Status.OK and outcome.canonical_bytes is None
    records = product.document.records
    for mutation in (
        records[1:],
        (*records, records[-1]),
        (records[0], records[2], records[1], *records[3:]),
    ):
        assert (
            pure.evaluate_project_sql_plan_document(
                replace(product.document, records=mutation)
            ).status
            is not pure.Status.OK
        )
    graft = copy(product)
    object.__setattr__(graft, "bindings", tuple(reversed(product.bindings)))
    assert not portable.verify_project_sql_plan_portable(graft, verified).verified
    foreign = construction(tmp_path / "foreign", CORPUS[1][1], CORPUS[1][2])
    assert not portable.verify_project_sql_plan_portable(product, foreign).verified


def test_raw_refs_and_typed_document_resources_are_bounded(tmp_path):
    verified = construction(tmp_path / "source", CORPUS[0][1], CORPUS[0][2])
    product = portable.build_project_sql_plan_portable(verified)
    data = json.loads(product.canonical_bytes)
    data["records"][0]["ref"][1] = True
    assert pure.decode_project_sql_plan_mapping(data).status is pure.Status.INVALID_REF
    raw = product.canonical_bytes.replace(
        b'"ref":["observation",0]', b'"ref":["observation",-0]', 1
    )
    assert raw != product.canonical_bytes
    assert pure.parse_project_sql_plan_document(raw).status is pure.Status.INVALID_VALUE
    oversized = replace(
        product.document,
        records=(product.document.records[0],) * (schema.MAX_RECORDS + 1),
    )
    assert (
        pure.evaluate_project_sql_plan_document(oversized).status
        is pure.Status.RESOURCE_LIMIT
    )
    with pytest.raises(ValueError, match="checked document"):
        pure.Inspection(pure.Outcome(pure.Status.INVALID_DOCUMENT))


@pytest.mark.parametrize(
    "mode", ("none", "positive", "negative", "conflict", "mismatch", "blocked")
)
def test_explicit_raw_target_evidence_and_applicability(tmp_path, mode, monkeypatch):
    from _pietto_plan_profiles import REAL_FACTS, _database, _profile
    from pietto._project import project_sql_plan_target_assessment as target
    from pietto.semantic import capability_providers
    from pietto.semantic.capability_facts import CapabilitySupport

    verified = construction(tmp_path / "source", CORPUS[0][1], CORPUS[0][2])
    database = _database()
    negative = replace(REAL_FACTS[0], support=CapabilitySupport.EXPLICITLY_UNSUPPORTED)
    facts = (
        (negative,)
        if mode == "negative"
        else (*REAL_FACTS, negative)
        if mode == "conflict"
        else REAL_FACTS
    )
    base = _profile(_database(release="17") if mode == "mismatch" else database, facts)
    overlays = (
        (_profile(_database("mysql", "8.4"), name="wrong", base=base),)
        if mode == "blocked"
        else ()
    )
    request = (
        target.prepare_project_sql_target_request()
        if mode == "none"
        else target.prepare_project_sql_target_request(
            database, base=base, overlays=overlays
        )
    )
    value = target.build_project_sql_target_assessment(verified, request)
    supplied = target.verify_project_sql_target_assessment(value, verified, request)
    monkeypatch.setattr(
        capability_providers,
        "canonical_capability_provider_inputs",
        lambda *_: pytest.fail("Portable path reacquired a provider"),
    )
    product = portable.build_project_sql_plan_portable(verified, assessment=supplied)
    assert portable.verify_project_sql_plan_portable(
        product, verified, assessment=supplied
    ).verified
    view = pure.Inspection(
        pure.parse_project_sql_plan_document(product.canonical_bytes)
    )
    summary = view.for_kind("project_sql_target_summary")[0]
    false_support = _change(
        product.document,
        summary,
        "posture",
        schema.Value(schema.Tag.ENUM, "complete_requirements_satisfied"),
    )
    assert (
        pure.evaluate_project_sql_plan_document(false_support).status
        is not pure.Status.OK
    )


def test_runtime_accessors_and_original_products_survive_disabled_encoding(
    tmp_path, monkeypatch
):
    from pietto._project.project_sql_plan_inspection import inspect_project_sql_plan
    from pietto._project import project_sql_plan_target_assessment as target

    verified = construction(tmp_path / "source", CORPUS[0][1], CORPUS[0][2])
    view = inspect_project_sql_plan(verified)
    requirements, source_map = view.requirements(), view.source_map()
    supplied = assessment(verified)
    assessed = target.inspect_project_sql_target_assessment(supplied)
    for product in (
        view.portable(),
        requirements.portable(),
        source_map.portable(),
        assessed.portable(),
    ):
        assert (
            pure.parse_project_sql_plan_document(product.canonical_bytes).status
            is pure.Status.OK
        )
    combined = portable.build_project_sql_plan_portable(
        verified,
        report=requirements.verification,
        source_map=source_map.verification,
        assessment=supplied,
    )
    assert portable.verify_project_sql_plan_portable(
        combined, verified, assessment=supplied
    ).verified
    monkeypatch.setattr(
        portable,
        "_encode_context",
        lambda *_: pytest.fail("Old product called encoder"),
    )
    assert view.requirements().entries and view.source_map().source_map.entries
    assert (
        requirements.entries
        and source_map.source_map.links
        and assessed.assessment.demands
    )
    assert portable.verify_project_sql_plan_portable(
        combined, verified, assessment=supplied
    ).verified
    stale = copy(verified)
    object.__setattr__(stale, "envelope", copy(verified.envelope))
    with pytest.raises(portable.TransportError):
        portable.build_project_sql_plan_portable(stale)


def _change(document, record, name, value):
    changed = replace(
        record,
        fields=tuple(
            replace(f, value=value) if f.name == name else f for f in record.fields
        ),
    )
    return replace(
        document,
        records=tuple(changed if r.ref == record.ref else r for r in document.records),
    )


def test_minimal_normal_source_vertical_and_mandatory_terminal(tmp_path, monkeypatch):
    verified = construction(tmp_path / "source", CORPUS[0][1], CORPUS[0][2])
    product = portable.build_project_sql_plan_portable(verified)
    decoded = pure.parse_project_sql_plan_document(product.canonical_bytes)
    assert decoded.status is pure.Status.OK
    assert decoded.document == product.document
    assert decoded.canonical_bytes == product.canonical_bytes
    view = pure.Inspection(decoded)
    plan = view.for_kind("project_sql_plan")[0]
    fields = {f.name: f.value for f in plan.fields}
    assert fields["literal_policy"] == schema.Value(
        schema.Tag.ENUM, "preserve_literals"
    )
    exports = fields["exports"].data
    assert type(exports) is tuple and len(exports) == 1
    export_ref = exports[0].data
    assert type(export_ref) is schema.Ref
    export = view.record(export_ref)
    assert export.kind == "project_sql_port"
    assert view.for_kind("project_sql_result_export")
    broken = _change(
        product.document, plan, "result_exports", schema.Value(schema.Tag.SEQUENCE, ())
    )
    rejection = pure.evaluate_project_sql_plan_document(broken)
    assert rejection.status is pure.Status.INVALID_RELATION
    assert rejection.canonical_bytes is None
    monkeypatch.setattr(
        portable, "_encode_context", lambda *_: pytest.fail("Verifier called encoder")
    )
    assert portable.verify_project_sql_plan_portable(product, verified).verified


LET_ORDER = """shape Row:
    id: Int
    key: Int | None
source lhs: Row = postgres.table("lhs")
query result:
    let o:
        from lhs
        select:
            id
            key
        order by:
            id desc
    from o
    select:
        id
"""
OCCURRENCE_KINDS = (
    "project_declaration_occurrence",
    "project_declaration_occurrence_identity",
)


def test_a_relation_let_keeps_an_identity_apart_from_its_declaration(tmp_path):
    from _pietto_plan_windows import _planned

    _, _, verified, _ = _planned(tmp_path, LET_ORDER)
    product = portable.build_project_sql_plan_portable(verified)
    assert portable.verify_project_sql_plan_portable(product, verified).verified
    originals = dict(product.bindings)
    blocks = {}
    for record in product.document.records:
        if record.kind in OCCURRENCE_KINDS:
            content = tuple(f.value for f in record.fields if f.name != "definition")
            blocks.setdefault((record.kind, content), set()).add(
                getattr(originals[record.ref], "let_position")
            )
    # The let `o` and its declaration `result` share both positions; every
    # encoded occurrence and identity still names exactly one of the two.
    assert all(len(positions) == 1 for positions in blocks.values())
    assert set().union(*blocks.values()) == {None, 0}
    absent = schema.Value(schema.Tag.ABSENT, None)
    for kind in OCCURRENCE_KINDS:
        merged = replace(
            product.document,
            records=tuple(
                replace(
                    r,
                    fields=tuple(
                        replace(f, value=absent) if f.name == "let_position" else f
                        for f in r.fields
                    ),
                )
                if r.kind == kind
                else r
                for r in product.document.records
            ),
        )
        assert (
            pure.evaluate_project_sql_plan_document(merged).status
            is pure.Status.INVALID_RELATION
        )
        graft = copy(product)
        object.__setattr__(graft, "document", merged)
        assert not portable._corresponds(graft)
        assert portable.verify_project_sql_plan_portable(graft, verified).issues == (
            portable.RuntimeIssue.CORRESPONDENCE,
        )


def test_coherent_document_is_not_runtime_authentication(tmp_path):
    verified = construction(tmp_path / "source", CORPUS[0][1], CORPUS[0][2])
    product = portable.build_project_sql_plan_portable(verified)
    symbol = next(r for r in product.document.records if r.kind == "project_sql_symbol")
    different = _change(
        product.document,
        symbol,
        "label",
        schema.Value(schema.Tag.TEXT, "different_authored_label"),
    )
    outcome = pure.evaluate_project_sql_plan_document(different)
    assert outcome.status is pure.Status.OK
    graft = copy(product)
    object.__setattr__(graft, "document", different)
    object.__setattr__(graft, "canonical_bytes", outcome.canonical_bytes)
    assert portable.verify_project_sql_plan_portable(graft, verified).issues == (
        portable.RuntimeIssue.CORRESPONDENCE,
    )


def test_bound_literals_preserve_typed_values_and_complete_uses(tmp_path):
    verified = construction(tmp_path / "source", CORPUS[1][1], CORPUS[1][2])
    product = portable.build_project_sql_plan_portable(verified)
    assert portable.verify_project_sql_plan_portable(product, verified).verified
    view = pure.Inspection(
        pure.parse_project_sql_plan_document(product.canonical_bytes)
    )
    values = [
        next(f.value for f in r.fields if f.name == "value")
        for r in view.for_kind("project_sql_fixed_literal_value")
    ]
    assert schema.Value(schema.Tag.BOOLEAN, True) in values
    assert schema.Value(schema.Tag.FLOAT, (1.25).hex()) in values
    assert schema.Value(schema.Tag.FLOAT, (0.0).hex()) in values
    assert (
        schema.Value(schema.Tag.TEXT, "https://example.invalid/0x/source/😀") in values
    )
    assert any(
        v.tag is schema.Tag.INTEGER and type(v.data) is str and len(v.data) > 50
        for v in values
    )
    assert view.for_kind("project_sql_unary")
    plan = view.for_kind("project_sql_plan")[0]
    for field in ("literal_slots", "bind_uses"):
        outcome = pure.evaluate_project_sql_plan_document(
            _change(
                product.document, plan, field, schema.Value(schema.Tag.SEQUENCE, ())
            )
        )
        assert outcome.status is not pure.Status.OK and outcome.canonical_bytes is None
    envelope = view.for_kind("project_sql_fixed_envelope")[0]
    assert (
        pure.evaluate_project_sql_plan_document(
            _change(
                product.document,
                envelope,
                "values",
                schema.Value(schema.Tag.SEQUENCE, ()),
            )
        ).status
        is not pure.Status.OK
    )


@pytest.mark.parametrize("case", (2, 4))
def test_set_decimal_and_both_order_proofs(tmp_path, case):
    verified = construction(tmp_path / "source", CORPUS[case][1], CORPUS[case][2])
    product = portable.build_project_sql_plan_portable(verified)
    assert portable.verify_project_sql_plan_portable(product, verified).verified
    outcome = pure.parse_project_sql_plan_document(product.canonical_bytes)
    assert (
        outcome.status is pure.Status.OK
        and outcome.canonical_bytes == product.canonical_bytes
    )
    view = pure.Inspection(outcome)
    empty = schema.Value(schema.Tag.SEQUENCE, ())
    if case == 2:
        bodies = view.for_kind("project_sql_set_body")
        assert [
            next(f.value.data for f in r.fields if f.name == "kind") for r in bodies
        ] == ["union", "except"]
        assert view.for_kind("decimal_precision_scale")
        parented = next(
            r
            for r in view.for_kind("project_row_equivalence_field")
            if next(f.value.data for f in r.fields if f.name == "parents")
        )
        mutations = [(bodies[-1], "operands", empty), (parented, "parents", empty)]
        for column in view.for_kind("project_sql_set_column"):
            mutations.append((column, "inputs", empty))
    else:
        hidden = view.for_kind("project_sql_hidden_order_requirement")[0]
        closure = view.for_kind("project_ir_output_strict_closure")[0]
        assert view.for_kind("project_ir_output_fd_proof_step")
        mutations = [
            (hidden, "proof", schema.Value(schema.Tag.ABSENT, None)),
            (closure, "witness", empty),
        ]
    for record, field, value in mutations:
        rejected = pure.evaluate_project_sql_plan_document(
            _change(product.document, record, field, value)
        )
        assert (
            rejected.status is not pure.Status.OK and rejected.canonical_bytes is None
        )


def test_group_window_qualify_and_explicit_target_vertical(tmp_path):
    verified = construction(tmp_path / "source", CORPUS[3][1], CORPUS[3][2])
    supplied = assessment(verified)
    product = portable.build_project_sql_plan_portable(verified, assessment=supplied)
    assert portable.verify_project_sql_plan_portable(
        product, verified, assessment=supplied
    ).verified
    assert not portable.verify_project_sql_plan_portable(product, verified).verified
    view = pure.Inspection(
        pure.parse_project_sql_plan_document(product.canonical_bytes)
    )
    assert view.for_kind("project_sql_aggregation")
    assert view.for_kind("project_sql_window")
    assert view.for_kind("project_sql_qualify_site")
    assert view.for_kind("project_sql_target_aspect")
    empty = schema.Value(schema.Tag.SEQUENCE, ())
    for kind, field in (
        ("project_sql_plan", "windows"),
        ("project_sql_target_assessment", "demands"),
        ("project_sql_target_demand", "aspects"),
        ("project_sql_target_summary", "pending_realizations"),
    ):
        record = view.for_kind(kind)[0]
        rejected = pure.evaluate_project_sql_plan_document(
            _change(product.document, record, field, empty)
        )
        assert (
            rejected.status is not pure.Status.OK and rejected.canonical_bytes is None
        )


@pytest.mark.parametrize(
    "raw",
    [
        b'{"format":"x","format":"x"}',
        b'{"outer":{"value":1,"value":1}}',
        b'{"outer":[{"value":true,"value":false}]}',
    ],
)
def test_raw_duplicate_object_keys_reject_at_every_depth(raw):
    outcome = pure.parse_project_sql_plan_document(raw)
    assert outcome.status is pure.Status.DUPLICATE_KEY
    assert outcome.canonical_bytes is None and outcome.document is None


@pytest.mark.parametrize(
    "raw,status",
    [
        (b"\xff", pure.Status.INVALID_UTF8),
        (b"{} {}", pure.Status.INVALID_JSON),
        (b'{"x":NaN}', pure.Status.INVALID_VALUE),
        (b'{"x":Infinity}', pure.Status.INVALID_VALUE),
        (b'{"x":-Infinity}', pure.Status.INVALID_VALUE),
        (b'{"x":1e99999}', pure.Status.INVALID_VALUE),
        (b'{"format":', pure.Status.INVALID_JSON),
        (b"[" * 65 + b"]" * 65, pure.Status.RESOURCE_LIMIT),
    ],
)
def test_raw_boundary_has_closed_rejections_without_bytes(raw, status):
    outcome = pure.parse_project_sql_plan_document(raw)
    assert outcome.status is status
    assert outcome.canonical_bytes is None


def test_raw_resource_limit_precedes_json_conversion():
    outcome = pure.parse_project_sql_plan_document(b" " * (schema.MAX_BYTES + 1))
    assert outcome.status is pure.Status.RESOURCE_LIMIT
    assert outcome.canonical_bytes is None


@pytest.mark.parametrize("text", ["+1", "01", "-0", "1.0", "١", " 1", "1e3"])
def test_integer_lexical_transport_is_exact(text):
    with pytest.raises(pure._Reject):
        pure._integer(text)


def test_numeric_transport_preserves_large_int_and_signed_zero():
    value = "9" * schema.MAX_DIGITS
    assert str(pure._integer(value)) == value
    assert pure._float("-0x0.0p+0").hex() == "-0x0.0p+0"
    assert pure._float("0x0.0p+0").hex() == "0x0.0p+0"
    for text in ("NaN", "inf", "-inf", "0x1p+999999", "1.0"):
        with pytest.raises(pure._Reject):
            pure._float(text)


@pytest.mark.parametrize("joined", (False, True))
def test_aggregate_composition_preserves_real_leaf_facts_in_portable_plan(
    tmp_path, joined
):
    from _pietto_plan_aggregate import _ordinary, _group_source
    from _pietto_plan_selected import _roots
    from pietto._project.project_sql_plan import build_project_sql_plan
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    source = (
        _group_source(
            visible=(("combined", "coalesce(sum(r.key) + sum(r.key), 0) + lhs.id"),)
        )
        .replace("total = count()", "row_count = count()")
        .replace(
            "    key: Int | None\n", "    key: Int | None\n    row_key = unique(id)\n"
        )
        if joined
        else _ordinary(
            "    select:\n        total = coalesce(sum(value) + sum(value), 0)\n"
        )
    )
    roots = _roots(tmp_path, source)
    plan = build_project_sql_plan(*roots)
    verified = verify_project_sql_plan(plan, *roots)
    assert verified.verified
    product = portable.build_project_sql_plan_portable(verified)
    assert portable.verify_project_sql_plan_portable(product, verified).verified
    decoded = pure.parse_project_sql_plan_document(product.canonical_bytes)
    assert decoded.status is pure.Status.OK
    view = pure.Inspection(decoded)
    assert len(view.for_kind("project_aggregate_leaf_fact")) == 2
    assert len(view.for_kind("project_aggregate_composition_result_fact")) == 1
    composition = view.for_kind("project_aggregate_composition_result_fact")[0]
    leaves = next(field.value for field in composition.fields if field.name == "leaves")
    assert isinstance(leaves.data, tuple)
    for changed in (leaves.data[:1], tuple(reversed(leaves.data))):
        forged = _change(
            product.document,
            composition,
            "leaves",
            schema.Value(schema.Tag.SEQUENCE, changed),
        )
        assert (
            pure.evaluate_project_sql_plan_document(forged).status is not pure.Status.OK
        )

    if joined:
        output = view.for_kind("project_joined_composition_output_occurrence")[0]
        forged = _change(
            product.document,
            output,
            "composition_group_keys",
            schema.Value(schema.Tag.MAPPING, ()),
        )
        assert (
            pure.evaluate_project_sql_plan_document(forged).status is not pure.Status.OK
        )


def test_grouped_zero_leaf_composition_cannot_be_reclassified_global(tmp_path):
    from _pietto_plan_aggregate import _ordinary
    from _pietto_plan_selected import _roots
    from pietto._project.project_sql_plan import build_project_sql_plan
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    roots = _roots(
        tmp_path,
        _ordinary(
            "    group by:\n        id\n    select:\n        fixed = 7\n        count_rows = count()\n"
        ),
    )
    verified = verify_project_sql_plan(build_project_sql_plan(*roots), *roots)
    assert verified.verified
    product = portable.build_project_sql_plan_portable(verified)
    decoded = pure.parse_project_sql_plan_document(product.canonical_bytes)
    assert decoded.status is pure.Status.OK
    composition = pure.Inspection(decoded).for_kind(
        "project_aggregate_composition_result_fact"
    )[0]
    forged = _change(
        product.document,
        composition,
        "grouped",
        schema.Value(schema.Tag.BOOLEAN, False),
    )
    assert pure.evaluate_project_sql_plan_document(forged).status is not pure.Status.OK
