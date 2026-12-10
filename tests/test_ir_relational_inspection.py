"""Real semantic products retained in one independently verified combined IR."""

from dataclasses import replace
from pathlib import Path

import pytest

from pietto._project.project_join_conditions import ProjectJoinConditionKeyMatch
from pietto._project.project_query_block_ir import (
    ProjectIRCompletedQueryBlockOutput,
    ProjectIRQueryBlockTerminal,
    build_project_query_block_ir,
)
from pietto._project.project_query_block_ir_inspection import (
    build_project_query_block_ir_inspection,
)
from pietto._project import project_query_block_ir_pure_boundary as pure
from pietto._project.project_query_block_ir_pure_boundary import (
    ProjectQueryBlockIRPureStatus,
    ProjectQueryBlockIRPureValue,
    evaluate_project_query_block_ir_document,
)
from pietto._project.project_query_block_ir_verification import (
    build_project_query_block_ir_analysis_bundle,
    verify_project_query_block_ir,
)
from _pietto_project_join import (
    _completed,
    _source,
)


@pytest.mark.parametrize("both_unique", (False, True))
def test_explicit_join_requirements_keep_distinct_composed_boundaries(
    tmp_path: Path, both_unique: bool
) -> None:
    from pietto._project.project_completed_semantics import (
        with_project_single_match_requests,
    )
    from pietto._project.project_single_match import (
        ProjectSingleMatchScope,
        ProjectSingleMatchState,
    )
    from _pietto_plan_joins import _path_source, _path_requests

    original = _completed(tmp_path, _path_source(all_unique=both_unique))
    requests = _path_requests(original)
    assert len(requests) == 2
    assert all(
        request.scope is ProjectSingleMatchScope.DIRECT_BINARY for request in requests
    )
    completed = with_project_single_match_requests(original, requests)
    assert completed.ok, completed.diagnostics
    assessments = completed.single_matches.entries
    assert [
        [proof.kind.value for proof in assessment.proofs] for assessment in assessments
    ] == [
        ["matched_key"],
        ["matched_key"] if both_unique else [],
    ]
    assert [
        assessment.downstream_enforcement_required for assessment in assessments
    ] == [False, not both_unique]
    snapshot = build_project_query_block_ir(completed)
    entry = next(
        entry for entry in snapshot.entries if entry.owner.definition.name == "result"
    )
    assert (
        isinstance(entry, ProjectIRCompletedQueryBlockOutput)
        and entry.join_prefix is not None
    )
    first, second = entry.join_prefix.joins
    assert second.input_uses[0].output is first.output.occurrence
    assert first.input_uses[0].output is second.input_uses[1].output
    assert first.input_uses[0] is not second.input_uses[1]
    assert len(snapshot.requirements) == 2
    for request, assessment, retained, boundary in zip(
        requests, assessments, snapshot.requirements, (first, second), strict=True
    ):
        assert assessment.request is request and retained.assessment is assessment
        assert retained.owner_entry is entry and retained.boundaries == (boundary,)
        assert retained.input_pairs == (
            (boundary.input_uses[0], boundary.input_uses[1]),
        )
        assert assessment.condition is not None
        for image, proof in zip(retained.proofs, assessment.proofs, strict=True):
            assert image.source is proof and proof.kind.value == "matched_key"
            condition, match, key, *equalities = proof.roots
            assert type(match) is ProjectJoinConditionKeyMatch
            assert condition is assessment.condition and match.condition is condition
            assert match.binding is request.use.target_binding and match.key is key
            assert tuple(equalities) == match.equalities
    assert assessments[0].state is ProjectSingleMatchState.PROVED
    assert assessments[1].state is (
        ProjectSingleMatchState.PROVED
        if both_unique
        else ProjectSingleMatchState.LEGAL_UNPROVED
    )
    assert [d.code for d in completed.diagnostics] == (
        [] if both_unique else ["PIE-S2337"]
    )
    verification = verify_project_query_block_ir(snapshot)
    assert verification.verified, verification.issues
    product = build_project_query_block_ir_inspection(
        build_project_query_block_ir_analysis_bundle(verification)
    )
    assert (
        b"direct_binary" in product.canonical_bytes
        and b"matched_key" in product.canonical_bytes
    )
    left, right = assessments[0].input_pairs[0]
    for wrong_pairs in (((right, left),), assessments[1].input_pairs):
        forged = replace(requests[0], input_pairs=wrong_pairs)
        rejected = with_project_single_match_requests(original, (forged,))
        assert (
            rejected.single_matches.entries[0].state is ProjectSingleMatchState.INVALID
        )
        assert [d.code for d in rejected.diagnostics] == ["PIE-S2338"]


def test_invalid_request_blocks_owner_and_all_set_membership_dependencies(
    tmp_path: Path,
) -> None:
    from dataclasses import replace
    from pietto._project.project_completed_semantics import (
        with_project_single_match_requests,
    )
    from _pietto_project_single_match import (
        _request,
    )

    source = _source("True").replace("query result:", "table invalid_owner:")
    source += "table blocked:\n    union all invalid_owner, invalid_owner\nquery valid:\n    from lhs\n    select:\n        id\n"
    original = _completed(tmp_path, source)
    request = replace(_request(original), input_pairs=())
    completed = with_project_single_match_requests(original, (request,))
    assert not completed.ok
    snapshot = build_project_query_block_ir(completed)
    entries = {entry.owner.definition.name: entry for entry in snapshot.entries}
    bad, blocked = entries["invalid_owner"], entries["blocked"]
    assert isinstance(bad, ProjectIRQueryBlockTerminal) and isinstance(
        blocked, ProjectIRQueryBlockTerminal
    )
    assert bad.reason.value == "invalid_single_match"
    assert blocked.blocker == (bad, bad)
    assert bad.starting_allocation is bad.ending_allocation
    assert blocked.starting_allocation is blocked.ending_allocation
    assert not isinstance(entries["valid"], ProjectIRQueryBlockTerminal)
    verification = verify_project_query_block_ir(snapshot)
    assert verification.verified, verification.issues
    product = build_project_query_block_ir_inspection(
        build_project_query_block_ir_analysis_bundle(verification)
    )
    assert b"PIE-S2338" in product.canonical_bytes


def test_predicate_inspection_retains_all_calls_keys_and_located_equalities(
    tmp_path: Path,
) -> None:
    completed = _completed(
        tmp_path,
        """shape Row:
    id: Int
    row_key = unique(id)
source lhs: Row = postgres.table("lhs")
source rhs: Row = postgres.table("rhs")
relationship Same(a: Row, b: Row):
    a.id == b.id and b.id > 0
query result:
    from lhs
    inner join rhs on Same(lhs, rhs) and Same(lhs, rhs)
    where Same(lhs, rhs) or not Same(lhs, rhs)
    select:
        matched = Same(lhs, rhs)
        id = lhs.id
""",
    )
    assert completed.ok, completed.diagnostics
    from pietto._project.project_completed_semantics import (
        with_project_single_match_requests,
    )
    from pietto._project.project_single_match import ProjectSingleMatchRequest

    condition = completed.roots.join_conditions.entries[0]
    request = ProjectSingleMatchRequest(owner=condition.use.owner, use=condition.use)
    completed = with_project_single_match_requests(completed, (request, request))
    assert all(
        [proof.kind.value for proof in assessment.proofs] == ["matched_key"]
        for assessment in completed.single_matches.entries
    )
    snapshot = build_project_query_block_ir(completed)
    checked = verify_project_query_block_ir(snapshot)
    assert checked.verified, checked.issues
    product = build_project_query_block_ir_inspection(
        build_project_query_block_ir_analysis_bundle(checked)
    )
    observed = product.inspection
    canonical = completed.roots.join_conditions.predicate_expressions
    expected = tuple(call for record in canonical for call in record.calls)
    assert len(expected) == 5
    assert len(observed.predicate_calls) == len(expected)
    assert all(
        actual is original
        for actual, original in zip(observed.predicate_calls, expected, strict=True)
    )
    assert [call.ordinal for call in observed.predicate_calls] == list(range(5))
    assert [proof.conjunct_position for proof in observed.predicate_equalities] == [
        0,
        2,
    ]
    assert [proof.calls for proof in observed.predicate_equalities] == [
        (expected[0],),
        (expected[1],),
    ]
    assert [
        proof.binding.identity.binding_position
        for proof in observed.predicate_key_matches
    ] == [0, 1]
    assert all(
        proof.minimum.value == "zero_allowed"
        for proof in observed.predicate_key_matches
    )
    assert [len(call.mandatory_equalities) for call in expected] == [1, 1, 0, 0, 0]
    records = product.document.records
    position = next(
        i
        for i, record in enumerate(records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.PREDICATE_EXPRESSION
    )
    original = records[position]
    changed = replace(
        original,
        fields=tuple(
            replace(
                field,
                value=pure.project_query_block_ir_pure_refs(
                    tuple(reversed(field.value.refs))
                ),
            )
            if field.key == "calls"
            else field
            for field in original.fields
        ),
    )
    damaged = replace(
        product.document,
        records=(*records[:position], changed, *records[position + 1 :]),
    )
    assert (
        evaluate_project_query_block_ir_document(damaged).status
        is not ProjectQueryBlockIRPureStatus.OK
    )


def test_scalar_any_inspection_keeps_nested_bindings_and_rejects_missing_field(
    tmp_path: Path,
) -> None:
    completed = _completed(
        tmp_path,
        """shape Row:
    id: Int
source orders: Row = postgres.table("orders")
source customers: Row = postgres.table("customers")
query result:
    from orders
    where orders.id > 0 or any(any(other.id == buyer.id for other in customers) and buyer.id == orders.id for buyer in customers)
    select id = orders.id
""",
    )
    assert completed.ok, completed.diagnostics
    snapshot = build_project_query_block_ir(completed)
    verified = verify_project_query_block_ir(snapshot)
    assert verified.verified, verified.issues
    product = build_project_query_block_ir_inspection(
        build_project_query_block_ir_analysis_bundle(verified)
    )
    inspection = product.inspection
    outer, inner = inspection.scalar_existence_values
    assert outer.nested == (inner,)
    assert outer.input.binding.origin is inspection.scalar_existence_uses[0]
    assert inner.input.binding.origin is inspection.scalar_existence_uses[1]
    assert len(outer.references) == len(inner.references) == 2
    target = inner.references[1].target
    assert target is not None
    assert target.binding is outer.input.binding
    assert (
        evaluate_project_query_block_ir_document(product.document).status
        is ProjectQueryBlockIRPureStatus.OK
    )
    records = list(product.document.records)
    position = next(
        i
        for i, record in enumerate(records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.SCALAR_ANY_FIELD
    )
    damaged = replace(
        product.document, records=(*records[:position], *records[position + 1 :])
    )
    assert (
        evaluate_project_query_block_ir_document(damaged).status
        is not ProjectQueryBlockIRPureStatus.OK
    )
    uses = [
        record
        for record in records
        if record.kind is pure.ProjectQueryBlockIRRecordKind.SCALAR_ANY_USE
    ]
    outer_use, inner_use = (pure._ref(record, "ref") for record in uses)
    inner_record = next(
        record
        for record in records
        if record.kind is pure.ProjectQueryBlockIRRecordKind.SCALAR_ANY_VALUE
        and pure._ref(record, "use") == inner_use
    )
    inner_references = pure._refs(inner_record, "references")
    candidate_position = next(
        i
        for i, record in enumerate(records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.SCALAR_ANY_CANDIDATE
        and pure._field(record, "local").tag is pure.ProjectQueryBlockIRPureTag.REF
        and pure._ref(record, "local") == outer_use
        and pure._text(record, "name") == "buyer"
        and pure._ref(record, "reference") in inner_references
    )
    candidate = records[candidate_position]
    changed = replace(
        candidate,
        fields=tuple(
            replace(field, value=pure.project_query_block_ir_pure_ref(inner_use))
            if field.key == "local"
            else field
            for field in candidate.fields
        ),
    )
    graft = replace(
        product.document,
        records=(
            *records[:candidate_position],
            changed,
            *records[candidate_position + 1 :],
        ),
    )
    assert (
        evaluate_project_query_block_ir_document(graft).status
        is not ProjectQueryBlockIRPureStatus.OK
    )


@pytest.mark.parametrize("captured", ("orders", "regions"))
def test_scalar_any_outer_capture_cannot_be_retargeted(
    tmp_path: Path, captured: str
) -> None:
    completed = _completed(
        tmp_path,
        """shape Row:
    id: Int
source orders: Row = postgres.table("orders")
source customers: Row = postgres.table("customers")
source regions: Row = postgres.table("regions")
query result:
    from orders
    inner join regions on orders.id == regions.id
    where any(buyer.id == orders.id and buyer.id == regions.id for buyer in customers)
    select id = orders.id
""",
    )
    assert completed.ok, completed.diagnostics
    verified = verify_project_query_block_ir(build_project_query_block_ir(completed))
    assert verified.verified, verified.issues
    document = build_project_query_block_ir_inspection(
        build_project_query_block_ir_analysis_bundle(verified)
    ).document
    assert (
        evaluate_project_query_block_ir_document(document).status
        is ProjectQueryBlockIRPureStatus.OK
    )
    owners = {
        pure._text(record, "declared_name"): pure._ref(record, "ref")
        for record in document.records
        if record.kind is pure.ProjectQueryBlockIRRecordKind.OWNER_ENTRY
    }
    records = document.records
    (position,) = (
        i
        for i, record in enumerate(records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.SCALAR_ANY_CANDIDATE
        and pure._text(record, "name") == captured
    )
    candidate = records[position]
    assert pure._ref(candidate, "target") == owners[captured]
    changed = replace(
        candidate,
        fields=tuple(
            replace(
                field, value=pure.project_query_block_ir_pure_ref(owners["customers"])
            )
            if field.key == "target"
            else field
            for field in candidate.fields
        ),
    )
    damaged = replace(
        document, records=(*records[:position], changed, *records[position + 1 :])
    )
    assert evaluate_project_query_block_ir_document(
        damaged
    ) == pure.ProjectQueryBlockIRPureOutcome(
        status=ProjectQueryBlockIRPureStatus.INVALID_DOCUMENT,
        record_position=0,
        field_position=0,
    )


@pytest.mark.parametrize("captured", ("orders", "regions", "buyer"))
def test_scalar_any_capture_is_bound_to_its_verified_input_fields(
    tmp_path: Path, captured: str
) -> None:
    completed = _completed(
        tmp_path,
        """shape Row:
    id: Int
    code: Text | None
    rank: Int
source orders: Row = postgres.table("orders")
source customers: Row = postgres.table("customers")
source regions: Row = postgres.table("regions")
query result:
    from orders
    inner join regions on orders.id == regions.id
    where any(buyer.id == orders.id and buyer.id == regions.id for buyer in customers)
    select id = orders.id
""",
    )
    assert completed.ok, completed.diagnostics
    verified = verify_project_query_block_ir(build_project_query_block_ir(completed))
    assert verified.verified, verified.issues
    document = build_project_query_block_ir_inspection(
        build_project_query_block_ir_analysis_bundle(verified)
    ).document
    records = document.records
    owners = {
        pure._text(record, "declared_name"): pure._ref(record, "ref")
        for record in records
        if record.kind is pure.ProjectQueryBlockIRRecordKind.OWNER_ENTRY
    }
    position = next(
        i
        for i, record in enumerate(records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.SCALAR_ANY_CANDIDATE
        and pure._text(record, "name") == captured
    )
    candidate = records[position]
    assert pure._field(candidate, "input_names").texts == ("id", "code", "rank")
    assert pure._enumeration(candidate, "nullability") == "non_null"
    customers = pure.project_query_block_ir_pure_ref(owners["customers"])
    damages: dict[str, tuple[tuple[int, str, ProjectQueryBlockIRPureValue], ...]] = {
        "nullability": (
            (
                position,
                "nullability",
                pure.project_query_block_ir_pure_enumeration("nullable"),
            ),
        ),
        "extra name": (
            (
                position,
                "input_names",
                pure.project_query_block_ir_pure_texts(("id", "code", "rank", "x")),
            ),
        ),
        "rotated names": (
            (
                position,
                "input_names",
                pure.project_query_block_ir_pure_texts(("id", "rank", "code")),
            ),
        ),
    }
    if captured != "buyer":
        assert pure._ref(candidate, "target") == owners[captured]
        (dependency,) = (
            i
            for i, record in enumerate(records)
            if record.kind is pure.ProjectQueryBlockIRRecordKind.DEPENDENCY
            and pure._ref(record, "consumer") == owners["result"]
            and pure._integer(record, "ordinal") == pure._integer(candidate, "position")
        )
        assert pure._ref(records[dependency], "target") == owners[captured]
        damages["dependency"] = ((dependency, "target", customers),)
        damages["target and dependency"] = (
            (position, "target", customers),
            (dependency, "target", customers),
        )
    for name, changes in damages.items():
        damaged = list(records)
        for at, key, value in changes:
            damaged[at] = replace(
                damaged[at],
                fields=tuple(
                    replace(field, value=value) if field.key == key else field
                    for field in damaged[at].fields
                ),
            )
        assert evaluate_project_query_block_ir_document(
            replace(document, records=tuple(damaged))
        ) == pure.ProjectQueryBlockIRPureOutcome(
            status=ProjectQueryBlockIRPureStatus.INVALID_DOCUMENT,
            record_position=0,
            field_position=0,
        ), name
