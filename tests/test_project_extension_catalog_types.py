from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase57-extension-catalog-structured-type-physical-identity-v1.md"
)
EXPECTED_RETAINED_ROUTE = (
    (
        "4",
        "Five typed catalog entry families, complex-signature metadata, and exact-matchability contracts",
    ),
    (
        "5",
        "Deterministic catalog construction, ordering/conflicts, scoped completeness, canonical bytes, and content SHA-256",
    ),
    (
        "6",
        "Compiler/project catalog declaration and availability, exact PostgreSQL-release × extension-release selection",
    ),
    (
        "7",
        "Structured EXTENSION_SIGNATURE requirement selector authority",
    ),
    (
        "8",
        "EXTENSION_SIGNATURE provider integration using typed selectors, target-scoped catalog lookup, exact checking propagation, and matrix compatibility",
    ),
    ("9", "First concrete production catalog: pgvector"),
    (
        "10",
        "Second concrete production catalog: pg_trgm, plus ltree lightweight representability probe and PostGIS representability/stress audit without full-support claims",
    ),
    (
        "11",
        "Separate private extension-catalog inspection/canonical representation and Phase 58/59 provenance readiness",
    ),
    (
        "12",
        "Extension-catalog pure boundary, differential vectors, Python 3.12/3.13, hash-seed, relocation, and E2E hardening",
    ),
    ("13", "Completion audit and Phase 58 handoff"),
)


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _section(document: str, heading: str) -> str:
    marker = f"## {heading}\n"
    assert document.count(marker) == 1
    start = document.index(marker) + len(marker)
    end = document.find("\n## ", start)
    return document[start:] if end == -1 else document[start:end]


def _table_rows(section: str) -> tuple[tuple[str, ...], ...]:
    return tuple(
        tuple(cell.strip() for cell in line.strip("|").split("|"))
        for line in section.splitlines()
        if line.startswith("| ") and not line.startswith("| ---")
    )


def test_spec_retained_route_and_deferred_shapes_are_exact() -> None:
    spec = _read(SPEC)
    domains = _section(spec, "Structured Type-reference Domains")
    assert all(
        f"{position}. `{name}`" in domains
        for position, name in enumerate(
            ("PIETTO_LOGICAL", "POSTGRES_BUILTIN", "EXTENSION_NATIVE"),
            start=1,
        )
    )
    assert "`LogicalTypeIdentity`" in domains
    assert _table_rows(_section(spec, "Retained Slice Ownership"))[1:] == (
        EXPECTED_RETAINED_ROUTE
    )
    deferred = " ".join(_section(spec, "Evidence-driven Deferrals").split())
    for term in ("arrays", "modifiers", "compound/composite"):
        assert term in deferred
    boundaries = " ".join(_section(spec, "Exact Non-scope").split())
    for term in (
        "entry families",
        "return/result declarations",
        "matchability",
        "coercion",
        "catalog construction",
        "provider routing",
        "installation",
        "lowering",
        "public output",
    ):
        assert term in boundaries
