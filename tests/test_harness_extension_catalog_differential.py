from __future__ import annotations

from dataclasses import fields, replace

import pytest

import _pietto_harness_extension_catalog_vectors as vectors
import _pietto_project_extension_inspection as slice11
from pietto._project.extension_catalog_inspection import (
    _extension_catalog_inspection_pure_document,
)
from pietto._project.extension_catalog_inspection_pure_boundary import (
    ExtensionCatalogInspectionPureOutcome,
    ExtensionCatalogInspectionPureStatus,
    ExtensionCatalogInspectionPureValue,
    evaluate_extension_catalog_inspection_document,
)
from pietto.semantic.extension_catalog_pure_boundary import (
    ExtensionCatalogPureDocument,
    ExtensionCatalogPureOutcome,
    ExtensionCatalogPureStatus,
    ExtensionCatalogPureValue,
    evaluate_extension_catalog_document,
    extension_catalog_pure_text,
)


def test_portable_carriers_and_outcome_invariants_are_exact() -> None:
    assert tuple(field.name for field in fields(ExtensionCatalogPureValue)) == (
        "tag",
        "text",
        "integer",
        "boolean",
        "enum_type",
        "enum_value",
        "items",
        "record_kind",
        "fields",
    )
    assert tuple(field.name for field in fields(ExtensionCatalogPureDocument)) == (
        "root",
    )
    assert tuple(field.name for field in fields(ExtensionCatalogPureOutcome)) == (
        "status",
        "canonical_bytes",
        "item_position",
        "field_position",
    )
    assert tuple(
        field.name for field in fields(ExtensionCatalogInspectionPureValue)
    ) == (
        "tag",
        "text",
        "integer",
        "boolean",
        "enum_type",
        "enum_value",
        "items",
    )
    assert tuple(
        field.name for field in fields(ExtensionCatalogInspectionPureOutcome)
    ) == (
        "status",
        "canonical_bytes",
        "item_position",
        "field_position",
    )
    with pytest.raises(ValueError):
        ExtensionCatalogPureOutcome(status=ExtensionCatalogPureStatus.OK)
    with pytest.raises(ValueError):
        ExtensionCatalogInspectionPureOutcome(
            status=ExtensionCatalogInspectionPureStatus.MISSING_ROOT,
            canonical_bytes=b"forged",
        )


def test_nested_catalog_schema_errors_are_bounded_not_exceptions() -> None:
    document = vectors._accepted_catalog_documents()[0][2]
    assert document.root is not None
    metadata = document.root.items[1]
    malformed_metadata = replace(
        metadata,
        fields=tuple(
            replace(field, value=extension_catalog_pure_text("not-a-reference"))
            if field.key == "catalog"
            else field
            for field in metadata.fields
        ),
    )
    malformed = replace(
        document,
        root=replace(
            document.root,
            items=(
                document.root.items[0],
                malformed_metadata,
                *document.root.items[2:],
            ),
        ),
    )
    outcome = evaluate_extension_catalog_document(malformed)
    assert outcome.status is ExtensionCatalogPureStatus.RECORD_SCHEMA_MISMATCH
    assert outcome.canonical_bytes is None


def test_semantic_operand_equal_to_node_label_has_no_hidden_grammar() -> None:
    key = slice11.CapabilityKey(
        slice11.CapabilityDomain.EXTENSION_SIGNATURE,
        subject="node-label operand",
        operation="exact signature",
        operands=("reference",),
        context="portable",
        dialect="postgresql",
        extension="pg_trgm",
    )
    requirements = slice11._requirements(key, name="node-label-operand")
    catalog = slice11.PG_TRGM_V16_POSTGRESQL18_CATALOG
    availability = slice11.slice6._availability(
        (slice11.ExtensionCatalogAvailabilityOwner.COMPILER, catalog, None),
    )
    selection = slice11.select_extension_catalog(
        availability,
        catalog.metadata.target,
    )
    context = slice11._context(
        requirements,
        (
            0,
            slice11._scalar_scope(
                "similarity",
                slice11._builtin("text"),
                slice11._builtin("text"),
            ),
            selection,
        ),
    )
    fact_set = slice11._inspection(context)
    outcome = evaluate_extension_catalog_inspection_document(
        _extension_catalog_inspection_pure_document(fact_set.inspection)
    )
    assert outcome.status is ExtensionCatalogInspectionPureStatus.OK
    assert outcome.canonical_bytes == fact_set.canonical_bytes
