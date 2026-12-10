from __future__ import annotations

import ast
from collections import Counter
import hashlib
import inspect
from pathlib import Path

import _pietto_project_capability as capability_helpers
import _pietto_project_extension_differential as differential
import pietto
import pietto._project.capability_pure_boundary as capability_pure
import pietto._project.extension_catalog_inspection as inspection_runtime
import pietto._project.extension_catalog_inspection_pure_boundary as inspection_pure
import pietto.semantic.extension_catalog as catalog_runtime
import pietto.semantic.extension_catalog_pure_boundary as catalog_pure
import _pietto_project_extension_inspection as slice11
from pietto._project.capability_inspection import (
    CapabilityInspectionFormat,
)
from pietto._project.extension_catalog_inspection import (
    ExtensionCatalogInspectionFormat,
)
from pietto.semantic.extension_catalog_pg_trgm import (
    PG_TRGM_V16_POSTGRESQL18_CATALOG,
)
from pietto.semantic.extension_catalog_pgvector import (
    PGVECTOR_V086_POSTGRESQL18_CATALOG,
)


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase57-completion-audit-phase58-handoff-v1.md"

EXPECTED_PHASE57_CORPUS_DIGEST = (
    "2cad48b2f2a1e8d55ae4b685408ffcf909fd01abe233068a5c5643d486976244"
)
EXPECTED_PHASE56_CORPUS_DIGEST = (
    "8453c3babda888b105f37f667f5fadf3a12aa68ca9a561bda98e5f6b6604a69e"
)
EXPECTED_INSPECTION = (
    540042,
    "7710033bd7b1b939bee3f3da1f4d354b7d53db385a36e61f538bc4aacf8fb4ce",
)


def test_phase57_modules_are_private_static_nonexecuting_and_not_public() -> None:
    # The extension catalogs and their selection, provider and inspection
    # carriers stay private: the public package names none of them.
    for name in (
        "ExtensionCatalogReference",
        "ConstructedExtensionCatalog",
        "PGVECTOR_V086_POSTGRESQL18_CATALOG",
        "PG_TRGM_V16_POSTGRESQL18_CATALOG",
        "ExtensionSignatureRequirementSelector",
        "DeclaredExtensionCatalogAvailability",
        "ExtensionSignatureProviderAuthority",
        "ExtensionCatalogInspection",
        "ExtensionCatalogPureDocument",
        "ExtensionCatalogInspectionPureDocument",
    ):
        assert not hasattr(pietto, name)


def test_inspection_pure_boundaries_and_both_corpora_are_zero_delta() -> None:
    fact_set = slice11._inspection(slice11._production_context())
    assert fact_set.inspection.format is (
        ExtensionCatalogInspectionFormat.EXTENSION_CATALOG_INSPECTION_V1
    )
    assert (
        len(fact_set.canonical_bytes),
        hashlib.sha256(fact_set.canonical_bytes).hexdigest(),
    ) == EXPECTED_INSPECTION

    for catalog in (
        PGVECTOR_V086_POSTGRESQL18_CATALOG,
        PG_TRGM_V16_POSTGRESQL18_CATALOG,
    ):
        outcome = catalog_pure.evaluate_extension_catalog_document(
            catalog_runtime._extension_catalog_pure_document(
                catalog.metadata,
                catalog.entries,
                catalog.exact_entry_groups,
                catalog.completeness_claims,
                catalog.completeness_groups,
            )
        )
        assert outcome.status is catalog_pure.ExtensionCatalogPureStatus.OK
        assert outcome.canonical_bytes == catalog.canonical_bytes
    inspection_outcome = inspection_pure.evaluate_extension_catalog_inspection_document(
        inspection_runtime._extension_catalog_inspection_pure_document(
            fact_set.inspection
        )
    )
    assert inspection_outcome.status is (
        inspection_pure.ExtensionCatalogInspectionPureStatus.OK
    )
    assert inspection_outcome.canonical_bytes == fact_set.canonical_bytes

    phase57_rows = differential._run_corpus()
    assert len(phase57_rows) == 47
    assert all(matched for *_coordinates, matched in phase57_rows)
    assert differential._corpus_digest() == EXPECTED_PHASE57_CORPUS_DIGEST
    phase57_corpus = differential.vectors.differential_vectors()
    assert Counter(vector.boundary.value for vector in phase57_corpus) == {
        "catalog": 19,
        "inspection": 28,
    }
    assert Counter(
        vector.expected_status.value == "ok" for vector in phase57_corpus
    ) == {True: 14, False: 33}
    assert {
        vector.expected_status
        for vector in phase57_corpus
        if vector.boundary.value == "catalog"
    } == set(catalog_pure.ExtensionCatalogPureStatus)
    assert {
        vector.expected_status
        for vector in phase57_corpus
        if vector.boundary.value == "inspection"
    } == set(inspection_pure.ExtensionCatalogInspectionPureStatus)
    assert differential._SUPPORTED_INTERPRETERS == ((3, 12), (3, 13), (3, 14))
    assert differential._SEEDS == (None, "0", "1", "4294967295")
    harness = inspect.getsource(differential._build_witness_matrix)
    for required in (
        "_available_supported_interpreters",
        "slice12-relocated-one",
        "slice12-relocated-two",
        "combined:python3.12:seed1:relocated-one",
        "combined:python3.13:seed4294967295:relocated-two",
        "combined:python3.14:seed4294967295:relocated-two",
    ):
        assert required in harness

    phase56_corpus = capability_helpers.vectors.differential_vectors()
    accepted = tuple(
        vector
        for vector in phase56_corpus
        if vector.expected_status is capability_pure.CapabilityPureStatus.OK
    )
    assert (
        len(phase56_corpus),
        len(accepted),
        len(phase56_corpus) - len(accepted),
    ) == (
        125,
        16,
        109,
    )
    assert capability_helpers._corpus_digest() == EXPECTED_PHASE56_CORPUS_DIGEST
    assert CapabilityInspectionFormat.CAPABILITY_INSPECTION_V1.value == (
        "pietto.capability-inspection.v1"
    )


def test_phase58_handoff_is_private_eligible_unstarted_and_non_circular() -> None:
    document = SPEC.read_text(encoding="utf-8")
    for state in (
        "Phase 58: ELIGIBLE",
        "Phase 58: UNSTARTED",
        "Phase 58: NOT AUTHORIZED BY SLICE 13",
    ):
        assert state in document
    assert "No Phase 58 schema or production file is created here" in document
    tree = ast.parse(Path(__file__).read_text(encoding="utf-8"), filename=__file__)
    assert "_corpus_digest" not in {
        node.name for node in ast.walk(tree) if isinstance(node, ast.FunctionDef)
    }


def test_candidate_version_future_owner_and_history_are_exact() -> None:
    document = SPEC.read_text(encoding="utf-8")
    assert "Phase 57 Completion Audit And Phase 58 Handoff v1" in document
    assert "Release-aware PostgreSQL core builtin signature catalog" in document
    assert "generated/multi-source extension catalog assembly" in document
    for retained in (
        "32667331766",
        "77ce1c6967956f35cee33704330b99d2cd0a4dd3",
        "38b7e53c4478e82482d5a788335d8db34d673ccf",
    ):
        assert retained in document
