from __future__ import annotations

from dataclasses import replace
from typing import cast

import pytest

from pietto._project import project_query_block_ir_inspection as inspection
from pietto._project import project_query_block_ir_pure_boundary as pure
from pietto._project.project_query_block_ir import (
    ProjectIRCompletedQueryBlockOutput,
)
from pietto._project.project_query_block_ir_verification import (
    ProjectIRQueryBlockAnalysisBundle,
    ProjectIRQueryBlockVerificationIssue,
    ProjectIRQueryBlockVerificationIssueKind,
    ProjectIRQueryBlockVerificationStatus,
)


from _pietto_project_query_differential import (
    _unsafe,
    bundle as bundle,
    foreign_bundle as foreign_bundle,
    product as product,
    observed as observed,
    _entry,
    _record_position,
    _field_position,
    _replace_record,
    _replace_field,
)


def test_gate_a_private_verified_only_admission_and_exact_root_chain(
    bundle: ProjectIRQueryBlockAnalysisBundle,
    observed: inspection.ProjectIRQueryBlockInspection,
) -> None:
    root = bundle.root
    assert inspection.__all__ == ()
    assert observed.analysis_bundle is bundle
    assert observed.verification is bundle.verification
    assert observed.root is root
    assert observed.completed is root.completed
    assert observed.project_completion is root.completed.completion
    assert observed.effective_output_completion is root.completed.effective_outputs
    assert observed.phase62_verification is root.completed.verification
    assert observed.phase62_root is root.completed.verification.root
    assert observed.join_stage is observed.phase62_root.join_regions
    assert observed.base_plan is observed.phase62_root.evaluation.project_plan
    assert observed.owners is root.owners
    assert observed.dependencies is root.dependencies
    assert observed.schedule is root.schedule
    assert observed.entries is root.entries
    assert observed.combined_reverse_uses is bundle.combined_reverse_uses
    assert observed.combined_topological_order is bundle.combined_topological_order
    assert observed.combined_reachability is bundle.combined_reachability

    with pytest.raises(TypeError, match="analysis bundle"):
        inspection.build_project_query_block_ir_inspection(root)  # type: ignore[arg-type]
    with pytest.raises(TypeError, match="analysis bundle"):
        inspection.build_project_query_block_ir_inspection(  # type: ignore[arg-type]
            bundle.verification  # pyright: ignore[reportArgumentType]
        )

    invalid = _unsafe(
        bundle.verification,
        status=ProjectIRQueryBlockVerificationStatus.INVALID,
        issues=(
            ProjectIRQueryBlockVerificationIssue(
                kind=ProjectIRQueryBlockVerificationIssueKind.ROOT_CONTINUITY
            ),
        ),
    )
    with pytest.raises(ValueError, match="VERIFIED"):
        inspection.build_project_query_block_ir_inspection(
            _unsafe(bundle, verification=invalid)
        )


def test_gate_a_foreign_grafts_trailing_members_and_reordering_fail_closed(
    observed: inspection.ProjectIRQueryBlockInspection,
    foreign_bundle: ProjectIRQueryBlockAnalysisBundle,
) -> None:
    foreign = inspection.build_project_query_block_ir_inspection(
        foreign_bundle
    ).inspection
    local_completed = cast(
        ProjectIRCompletedQueryBlockOutput,
        _entry(observed, "left_selected_hidden"),
    )
    foreign_completed = cast(
        ProjectIRCompletedQueryBlockOutput,
        _entry(foreign, "left_selected_hidden"),
    )
    with pytest.raises(ValueError, match="VERIFIED analysis bundle"):
        replace(observed, analysis_bundle=foreign_bundle)
    with pytest.raises(ValueError, match="active_outputs"):
        replace(
            observed,
            active_outputs=(
                foreign_completed.active_output,
                *observed.active_outputs[1:],
            ),
        )
    with pytest.raises(ValueError, match="entries"):
        replace(
            observed,
            entries=(foreign_completed, *observed.entries[1:]),
        )
    with pytest.raises(ValueError, match="combined_outputs"):
        replace(
            observed,
            combined_outputs=(*observed.combined_outputs, foreign.combined_outputs[-1]),
        )
    with pytest.raises(ValueError, match="entries"):
        replace(observed, entries=tuple(reversed(observed.entries)))
    assert local_completed.active_output is not foreign_completed.active_output
    with pytest.raises(ValueError, match="snapshot scope"):
        inspection.query_project_query_block_outputs(
            observed, foreign_completed.active_output.occurrence.ref
        )
    foreign_grouped = tuple(
        origin.factor for origin in foreign.grain_origins if origin.factor is not None
    )
    if foreign_grouped:
        with pytest.raises(ValueError, match="snapshot scope"):
            inspection.query_project_query_block_grain_factors(
                observed, foreign_grouped[0]
            )


def test_gate_b_total_evaluator_rejects_all_adversarial_document_mutations(
    product: inspection.ProjectIRQueryBlockInspectionProduct,
) -> None:
    document = product.document
    mutations: list[
        tuple[
            str,
            pure.ProjectQueryBlockIRPureDocument | object,
            pure.ProjectQueryBlockIRPureStatus,
        ]
    ] = []
    mutations.append(
        (
            "non_document",
            object(),
            pure.ProjectQueryBlockIRPureStatus.INVALID_DOCUMENT,
        )
    )
    mutations.append(
        (
            "unknown_format",
            replace(document, format_marker="untrusted\nformat"),
            pure.ProjectQueryBlockIRPureStatus.UNKNOWN_FORMAT,
        )
    )
    dependency_position = _record_position(
        document, pure.ProjectQueryBlockIRRecordKind.DEPENDENCY
    )
    node_position = _record_position(document, pure.ProjectQueryBlockIRRecordKind.NODE)
    mutations.append(
        (
            "section_order",
            replace(
                document,
                records=(
                    *document.records[:dependency_position],
                    document.records[node_position],
                    *document.records[dependency_position + 1 : node_position],
                    document.records[dependency_position],
                    *document.records[node_position + 1 :],
                ),
            ),
            pure.ProjectQueryBlockIRPureStatus.INVALID_SECTION_ORDER,
        )
    )
    use_position = _record_position(document, pure.ProjectQueryBlockIRRecordKind.USE)
    mutations.append(
        (
            "dangling_ref",
            _replace_field(
                document,
                use_position,
                "output",
                pure.project_query_block_ir_pure_ref(
                    pure.ProjectQueryBlockIRPortableRef(
                        domain=pure.ProjectQueryBlockIRPortableRefDomain.OUTPUT_VALUE,
                        position=10**6,
                    )
                ),
            ),
            pure.ProjectQueryBlockIRPureStatus.DANGLING_REF,
        )
    )
    mutations.append(
        (
            "wrong_ref_domain",
            _replace_field(
                document,
                use_position,
                "output",
                pure.project_query_block_ir_pure_ref(
                    pure.ProjectQueryBlockIRPortableRef(
                        domain=pure.ProjectQueryBlockIRPortableRefDomain.PLAN_NODE,
                        position=0,
                    )
                ),
            ),
            pure.ProjectQueryBlockIRPureStatus.INVALID_REF,
        )
    )
    owner_positions = tuple(
        position
        for position, record in enumerate(document.records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.OWNER_ENTRY
        and record.fields[_field_position(record, "variant")].value.enumeration
        != "terminal"
    )
    first_owner = document.records[owner_positions[0]]
    mutations.append(
        (
            "duplicate_active_mapping",
            _replace_field(
                _replace_field(
                    document,
                    owner_positions[1],
                    "active_output",
                    first_owner.fields[
                        _field_position(first_owner, "active_output")
                    ].value,
                ),
                owner_positions[1],
                "active_property",
                first_owner.fields[
                    _field_position(first_owner, "active_property")
                ].value,
            ),
            pure.ProjectQueryBlockIRPureStatus.INVALID_ACTIVE_MAPPING,
        )
    )
    terminal_position = next(
        position
        for position, record in enumerate(document.records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.OWNER_ENTRY
        and record.fields[_field_position(record, "variant")].value.enumeration
        == "terminal"
    )
    mutations.append(
        (
            "terminal_active_output",
            _replace_field(
                document,
                terminal_position,
                "active_output",
                first_owner.fields[_field_position(first_owner, "active_output")].value,
            ),
            pure.ProjectQueryBlockIRPureStatus.INVALID_TERMINAL,
        )
    )
    operator_position = _record_position(
        document, pure.ProjectQueryBlockIRRecordKind.OPERATOR
    )
    operator = document.records[operator_position]
    wrong_node = next(
        record.fields[0].value
        for record in document.records
        if record.kind is pure.ProjectQueryBlockIRRecordKind.NODE
        and record.fields[0].value.ref
        != operator.fields[_field_position(operator, "node")].value.ref
        and record.fields[_field_position(record, "stage")].value.enumeration
        == "phase63"
    )
    mutations.append(
        (
            "operator_wrong_node",
            _replace_field(document, operator_position, "node", wrong_node),
            pure.ProjectQueryBlockIRPureStatus.INVALID_OPERATOR,
        )
    )
    mixed_owner = next(
        record.fields[0].value.ref
        for record in document.records
        if record.kind is pure.ProjectQueryBlockIRRecordKind.OWNER_ENTRY
        and record.fields[_field_position(record, "declared_name")].value.text
        == "mixed"
    )
    mixed_row_filter_position = next(
        position
        for position, record in enumerate(document.records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.OPERATOR
        and record.fields[_field_position(record, "owner")].value.ref == mixed_owner
        and record.fields[_field_position(record, "kind")].value.enumeration
        == "row_filter"
    )
    mutations.append(
        (
            "qualify_misplaced",
            _replace_field(
                document,
                mixed_row_filter_position,
                "kind",
                pure.project_query_block_ir_pure_enumeration("qualify"),
            ),
            pure.ProjectQueryBlockIRPureStatus.INVALID_OPERATOR,
        )
    )
    hidden_position = _record_position(
        document, pure.ProjectQueryBlockIRRecordKind.WINDOW_HIDDEN
    )
    hidden = document.records[hidden_position]
    fake_hidden = replace(
        hidden,
        fields=(
            *hidden.fields,
            pure.ProjectQueryBlockIRPureField(
                key="output",
                value=first_owner.fields[
                    _field_position(first_owner, "active_output")
                ].value,
            ),
        ),
    )
    mutations.append(
        (
            "hidden_fake_output",
            _replace_record(document, hidden_position, fake_hidden),
            pure.ProjectQueryBlockIRPureStatus.INVALID_FIELD,
        )
    )
    grouped_origin_position = next(
        position
        for position, record in enumerate(document.records)
        if record.kind is pure.ProjectQueryBlockIRRecordKind.GRAIN_ORIGIN
        and record.fields[_field_position(record, "kind")].value.enumeration
        == "grouped_result"
    )
    origin = document.records[grouped_origin_position]
    foreign_factor = next(
        record.fields[0].value.ref
        for record in document.records
        if record.kind is pure.ProjectQueryBlockIRRecordKind.GRAIN_FACTOR
        and record.fields[_field_position(record, "operator")].value.ref
        != origin.fields[_field_position(origin, "operator")].value.ref
    )
    mutations.append(
        (
            "invalid_grain_factor",
            _replace_field(
                document,
                grouped_origin_position,
                "factors",
                pure.project_query_block_ir_pure_refs((cast(object, foreign_factor),)),  # type: ignore[arg-type]
            ),
            pure.ProjectQueryBlockIRPureStatus.INVALID_GRAIN,
        )
    )
    reachability_position = _record_position(
        document, pure.ProjectQueryBlockIRRecordKind.ANALYSIS_REACHABILITY
    )
    reachability = document.records[reachability_position]
    other_node = next(
        record.fields[0].value
        for record in document.records
        if record.kind is pure.ProjectQueryBlockIRRecordKind.NODE
        and record.fields[0].value.ref
        != reachability.fields[_field_position(reachability, "source")].value.ref
    )
    mutations.append(
        (
            "invalid_analysis_ref",
            _replace_field(document, reachability_position, "source", other_node),
            pure.ProjectQueryBlockIRPureStatus.INVALID_ANALYSIS,
        )
    )

    for label, mutated, expected in mutations:
        result = pure.evaluate_project_query_block_ir_document(mutated)
        assert result.status is expected, label
        assert result.canonical_bytes is None, label
        assert type(result.record_position) is int, label
        assert type(result.field_position) is int, label
        assert not hasattr(result, "message"), label
