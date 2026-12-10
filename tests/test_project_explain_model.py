from __future__ import annotations

from pathlib import Path

import _pietto_project_explain_contract as slice1


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT / "docs/spec/phase58-slice2-project-explain-common-model-envelope-v1.md"
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def test_slice2_spec_headings_model_contract_and_retained_owners_are_exact() -> None:
    document = _read(SPEC)
    assert slice1._headings(document) == (
        "Answer And Authority",
        "Private Python Surface",
        "Artifact Identity",
        "Closed Vocabularies",
        "Immutable Model Shapes",
        "Logical Path Contract",
        "Location Contract",
        "Diagnostic Contract",
        "Type-safe Success And Failure Envelope",
        "Ordering And Multiplicity",
        "Privacy And Relocation",
        "Compatibility And Retained Ownership",
        "Non-goals",
        "Lifecycle And Slice 3 Handoff",
    )
    assert slice1._table_rows(slice1._section(document, "Immutable Model Shapes"))[
        1:
    ] == (
        ("`ProjectExplainLogicalPath`", "`kind`, `value`"),
        (
            "`ProjectExplainLocation`",
            "`path`, `line`, `column`, `end_line`, `end_column`",
        ),
        (
            "`ProjectExplainDiagnostic`",
            "`code`, `severity`, `message`, `location`, `suggestion`",
        ),
        (
            "`ProjectExplainEnvelope[PayloadT]`",
            "`format`, `ok`, `diagnostics`, `payload`",
        ),
    )
    retained = slice1._table_rows(
        slice1._section(document, "Compatibility And Retained Ownership")
    )[1:]
    assert tuple(row[0] for row in retained) == tuple(
        str(item) for item in range(3, 10)
    )
    assert "PHASE58_SLICE2_SELF_OWNED_OPEN = 0" in document


def test_slice3_handoff_remains_exact() -> None:
    document = _read(SPEC)
    for required in (
        "package coordinates/assets/direct dependencies",
        "`declared_by`",
        "`requested_by`",
        "requirement occurrences",
        "bounded why chain",
        "Slice 3 remains `UNSTARTED / NOT AUTHORIZED`",
    ):
        assert required in document
