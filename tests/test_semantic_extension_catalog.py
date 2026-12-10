from __future__ import annotations

import ast
from pathlib import Path

import pietto


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase57-completion-audit-phase58-handoff-v1.md"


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
