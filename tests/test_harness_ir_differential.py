"""Portable consistency and actual interpreter-cell observations."""

from dataclasses import replace
from pathlib import Path
import json

import pytest

from pietto._project.project_query_block_ir import build_project_query_block_ir
from pietto._project.project_query_block_ir_verification import (
    verify_project_query_block_ir,
    build_project_query_block_ir_analysis_bundle,
)
from pietto._project.project_query_block_ir_inspection import (
    build_project_query_block_ir_inspection,
)
from pietto._project import project_query_block_ir_pure_boundary as pure
from _pietto_project_join import (
    _completed,
    _source,
)
from _pietto_ir_sources import distinct_source


def _document(tmp_path: Path, source: str):
    root = build_project_query_block_ir(_completed(tmp_path, source))
    verified = verify_project_query_block_ir(root)
    assert verified.verified, verified.issues
    return build_project_query_block_ir_inspection(
        build_project_query_block_ir_analysis_bundle(verified)
    ).document


def _field(record, key: str, value):
    return replace(
        record,
        fields=tuple(
            replace(field, value=value) if field.key == key else field
            for field in record.fields
        ),
    )


def test_distinct_order_proof_cannot_be_erased_from_portable_document(
    tmp_path: Path,
) -> None:
    source = (
        _source("True").replace("select:", "select distinct:")
        + "    order by:\n        lhs.id\n"
    )
    document = _document(tmp_path, source)
    records = tuple(
        _field(record, "order_proofs", pure.PROJECT_QUERY_BLOCK_IR_PURE_ABSENT)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.DISTINCT
        else record
        for record in document.records
    )
    outcome = pure.evaluate_project_query_block_ir_document(
        replace(document, records=records)
    )
    assert outcome.status is not pure.ProjectQueryBlockIRPureStatus.OK
    assert outcome.canonical_bytes is None


@pytest.mark.parametrize(
    "kind",
    (
        pure.ProjectQueryBlockIRRecordKind.CONDITION,
        pure.ProjectQueryBlockIRRecordKind.INPUT_CORRESPONDENCE,
    ),
)
def test_matching_evidence_cannot_be_silently_dropped(tmp_path: Path, kind) -> None:
    document = _document(tmp_path, _source("lhs.id == r.id"))
    outcome = pure.evaluate_project_query_block_ir_document(
        replace(
            document,
            records=tuple(
                record for record in document.records if record.kind is not kind
            ),
        )
    )
    assert outcome.status is not pure.ProjectQueryBlockIRPureStatus.OK
    assert outcome.canonical_bytes is None


@pytest.mark.parametrize(
    "member", ("scope", "references", "proof_root", "order_proof", "type_identity")
)
def test_new_portable_evidence_is_closed_and_linked(
    tmp_path: Path, member: str
) -> None:
    from _pietto_ir_flat_differential import SOURCE
    from pietto._project.project_completed_semantics import (
        with_project_single_match_requests,
    )
    from pietto._project.project_single_match import ProjectSingleMatchRequest

    completed = _completed(
        tmp_path, SOURCE.replace("on True", "on combined.id == r.id")
    )
    condition = completed.roots.join_conditions.entries[0]
    completed = with_project_single_match_requests(
        completed,
        (ProjectSingleMatchRequest(owner=condition.use.owner, use=condition.use),),
    )
    root = build_project_query_block_ir(completed)
    document = build_project_query_block_ir_inspection(
        build_project_query_block_ir_analysis_bundle(
            verify_project_query_block_ir(root)
        )
    ).document
    kinds = {
        "scope": pure.ProjectQueryBlockIRRecordKind.CONDITION,
        "references": pure.ProjectQueryBlockIRRecordKind.CONDITION,
        "proof_root": pure.ProjectQueryBlockIRRecordKind.PROOF,
        "order_proof": pure.ProjectQueryBlockIRRecordKind.ORDER_PROOF,
        "type_identity": pure.ProjectQueryBlockIRRecordKind.TYPE_EQUIVALENCE,
    }
    record = next(record for record in document.records if record.kind is kinds[member])
    if member == "scope":
        changed = _field(
            record,
            "scope",
            pure.project_query_block_ir_pure_enumeration("unrelated_scope"),
        )
    elif member == "references":
        changed = _field(record, "references", pure.PROJECT_QUERY_BLOCK_IR_PURE_ABSENT)
    elif member == "proof_root":
        changed = _field(
            record,
            "roots",
            pure.project_query_block_ir_pure_texts(('{"kind":"foreign_root"}',)),
        )
    elif member == "order_proof":
        changed = _field(record, "visible", pure.PROJECT_QUERY_BLOCK_IR_PURE_ABSENT)
    else:
        original = next(
            field.value.text for field in record.fields if field.key == "capability"
        )
        assert original is not None
        data = json.loads(original)
        data["selected"] = {}
        changed = _field(
            record,
            "capability",
            pure.project_query_block_ir_pure_text(json.dumps(data)),
        )
    outcome = pure.evaluate_project_query_block_ir_document(
        replace(
            document,
            records=tuple(
                changed if item is record else item for item in document.records
            ),
        )
    )
    assert outcome.status is not pure.ProjectQueryBlockIRPureStatus.OK
    assert outcome.canonical_bytes is None


@pytest.mark.parametrize(
    "component", ("kind", "owner", "field_position", "name", "final_kind")
)
def test_capability_locator_and_canonical_final_roles_are_bound(
    tmp_path: Path, component: str
) -> None:

    document = _document(tmp_path, distinct_source())
    if component == "final_kind":
        record = next(
            r
            for r in document.records
            if r.kind is pure.ProjectQueryBlockIRRecordKind.ROW_FIELD
            and next(
                f.value.enumeration for f in r.fields if f.key == "semantic_source_kind"
            )
            == "ProjectCompletedOutputField"
            and next(f.value.enumeration for f in r.fields if f.key == "final_kind")
            == "relation_output"
        )
        changed = _field(
            record,
            "final_kind",
            pure.project_query_block_ir_pure_enumeration("source_field"),
        )
    else:
        record = next(
            r
            for r in document.records
            if r.kind is pure.ProjectQueryBlockIRRecordKind.TYPE_EQUIVALENCE
        )
        encoded = next(f.value.text for f in record.fields if f.key == "capability")
        assert encoded is not None
        data = json.loads(encoded)
        if component == "owner":
            data["selected"]["owner"]["identity"]["declared_name"] = "rows"
        else:
            data["selected"][component] = {
                "kind": "shape_field",
                "field_position": 1,
                "name": "other",
            }[component]
        changed = _field(
            record,
            "capability",
            pure.project_query_block_ir_pure_text(json.dumps(data)),
        )
    result = pure.evaluate_project_query_block_ir_document(
        replace(
            document,
            records=tuple(changed if r is record else r for r in document.records),
        )
    )
    assert result.status is not pure.ProjectQueryBlockIRPureStatus.OK
    assert result.canonical_bytes is None


def _order_source(mode: str) -> str:
    if mode == "composed_fd":
        return (
            _source("True")
            .replace(
                "allow_any: Bool | None",
                "allow_any: Bool | None\n    by_id = unique(id)",
            )
            .replace("select:", "select distinct:")
            + "        right_id = r.id\n    order by:\n        r.key\n"
        )
    if mode == "strict_fd":
        return (
            distinct_source().replace(
                "value: Int | None",
                "value: Int\n    by_value = unique(value)",
            )
            + "    order by:\n        hidden\n"
        )
    return (
        distinct_source().replace("hidden: Float | None", "hidden: Int | None")
        + "        hidden\n    order by:\n        value\n        hidden\n"
    )


def _value(record, key):
    return next(field.value for field in record.fields if field.key == key)


@pytest.mark.parametrize(
    "mutation", ("missing", "empty", "swap", "variant", "property", "seed", "fd_step")
)
def test_order_binding_and_witness_corruptions_are_rejected(
    tmp_path: Path, mutation: str
) -> None:

    mode = (
        "visible"
        if mutation in {"missing", "empty", "swap", "variant"}
        else "strict_fd"
    )
    document = _document(tmp_path, _order_source(mode))
    proofs = tuple(
        r
        for r in document.records
        if r.kind is pure.ProjectQueryBlockIRRecordKind.ORDER_PROOF
    )
    proof = proofs[0]
    if mutation == "missing":
        records = tuple(r for r in document.records if r is not proof)
    else:
        if mutation == "empty":
            key, value = "targets", pure.PROJECT_QUERY_BLOCK_IR_PURE_ABSENT
        elif mutation == "swap":
            key, value = "targets", _value(proofs[1], "targets")
        elif mutation == "variant":
            key, value = (
                "mode",
                pure.project_query_block_ir_pure_enumeration("strict_fd"),
            )
        elif mutation == "property":
            key = "property"
            value = next(
                _value(r, "ref")
                for r in document.records
                if r.kind is pure.ProjectQueryBlockIRRecordKind.RELATIONAL_PROPERTY
                and _value(r, "ref") != _value(proof, "property")
            )
        elif mutation == "seed":
            key, value = "seed", _value(proof, "requested")
        else:
            key = "steps"
            data = json.loads(_value(proof, key).texts[0])
            data["fact"] = 10**6
            value = pure.project_query_block_ir_pure_texts((json.dumps(data),))
        altered = _field(proof, key, value)
        records = tuple(altered if r is proof else r for r in document.records)
    outcome = pure.evaluate_project_query_block_ir_document(
        replace(document, records=records)
    )
    assert outcome.status is not pure.ProjectQueryBlockIRPureStatus.OK
    assert outcome.canonical_bytes is None
