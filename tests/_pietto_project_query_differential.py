from __future__ import annotations

from copy import copy
from dataclasses import replace

import pytest

import _pietto_project_query_block as slice14
from pietto._project import project_query_block_ir_inspection as inspection
from pietto._project import project_query_block_ir_pure_boundary as pure
from pietto._project.project_query_block_ir_verification import (
    ProjectIRQueryBlockAnalysisBundle,
    build_project_query_block_ir_analysis_bundle,
    verify_project_query_block_ir,
)


def _unsafe[Value](value: Value, **changes: object) -> Value:
    copied = copy(value)
    for name, replacement in changes.items():
        object.__setattr__(copied, name, replacement)
    return copied


@pytest.fixture(scope="module")
def bundle(
    tmp_path_factory: pytest.TempPathFactory,
) -> ProjectIRQueryBlockAnalysisBundle:
    built = slice14._build(tmp_path_factory.mktemp("p63s15"))
    verification = verify_project_query_block_ir(built.snapshot)
    return build_project_query_block_ir_analysis_bundle(verification)


@pytest.fixture(scope="module")
def foreign_bundle(
    tmp_path_factory: pytest.TempPathFactory,
) -> ProjectIRQueryBlockAnalysisBundle:
    built = slice14._build(tmp_path_factory.mktemp("p63s15-foreign"))
    verification = verify_project_query_block_ir(built.snapshot)
    return build_project_query_block_ir_analysis_bundle(verification)


@pytest.fixture(scope="module")
def product(
    bundle: ProjectIRQueryBlockAnalysisBundle,
) -> inspection.ProjectIRQueryBlockInspectionProduct:
    return inspection.build_project_query_block_ir_inspection(bundle)


@pytest.fixture(scope="module")
def observed(
    product: inspection.ProjectIRQueryBlockInspectionProduct,
) -> inspection.ProjectIRQueryBlockInspection:
    return product.inspection


def _entry(
    observed: inspection.ProjectIRQueryBlockInspection,
    name: str,
):
    matches = tuple(
        entry
        for entry in observed.entries
        if entry.owner.identity.declared_name == name
    )
    assert len(matches) == 1
    return matches[0]


def _same_objects(actual: tuple[object, ...], expected: tuple[object, ...]) -> bool:
    return len(actual) == len(expected) and all(
        item is retained for item, retained in zip(actual, expected, strict=True)
    )


def _record_position(
    document: pure.ProjectQueryBlockIRPureDocument,
    kind: pure.ProjectQueryBlockIRRecordKind,
) -> int:
    return next(
        position
        for position, record in enumerate(document.records)
        if record.kind is kind
    )


def _field_position(
    record: pure.ProjectQueryBlockIRPureRecord,
    key: str,
) -> int:
    return next(
        position for position, field in enumerate(record.fields) if field.key == key
    )


def _replace_record(
    document: pure.ProjectQueryBlockIRPureDocument,
    position: int,
    record: pure.ProjectQueryBlockIRPureRecord,
) -> pure.ProjectQueryBlockIRPureDocument:
    return replace(
        document,
        records=(
            *document.records[:position],
            record,
            *document.records[position + 1 :],
        ),
    )


def _replace_field(
    document: pure.ProjectQueryBlockIRPureDocument,
    record_position: int,
    key: str,
    value: pure.ProjectQueryBlockIRPureValue,
) -> pure.ProjectQueryBlockIRPureDocument:
    record = document.records[record_position]
    position = _field_position(record, key)
    replacement = replace(
        record,
        fields=(
            *record.fields[:position],
            replace(record.fields[position], value=value),
            *record.fields[position + 1 :],
        ),
    )
    return _replace_record(document, record_position, replacement)
