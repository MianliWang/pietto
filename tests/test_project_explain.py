from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase58-completion-audit-phase59-handoff-v1.md"

_EXIT_CRITERIA = tuple("ABCDEFGHIJKLMNOPQRSTUVWX")

_LATER_OWNERS = {
    "Transitive local package graph": "Phase 59",
    "Cross-artifact attribution, complete provenance and lineage": "Phase 59",
    "Persistent/global graph IDs and transitive why chains": "Phase 59",
    "Advanced windows and window frames": "Phase 60",
    "Project IR and semantic composition": "Phase 61",
    "Relationship, JOIN, grain and fanout semantics": "Phase 62",
    "Multi-relation SQL, project emit-SQL and QUALIFY": "Phase 63",
    "Arrays, typmods, composites, coercion, temporal, Decimal and native mapping": (
        "Phase 64"
    ),
    "Advanced aggregation and grouping": "Phase 65",
    "Additional module and semantic-package asset kinds": "Phase 66",
    "Remote package transport and trust": "Phase 67",
    "Dependency solver, canonical lockfile and first Rust-kernel decision": (
        "Phase 68"
    ),
    "Backend/catalog expansion and extension lowering": "Phase 69",
    "Public schema/lineage expansion and v0.2 release-readiness decision": ("Phase 70"),
}


def _section(document: str, heading: str) -> str:
    marker = f"## {heading}\n"
    assert document.count(marker) == 1
    start = document.index(marker) + len(marker)
    end = document.find("\n## ", start)
    return document[start:] if end == -1 else document[start:end]


def _table(section: str) -> tuple[tuple[str, ...], ...]:
    return tuple(
        tuple(cell.strip() for cell in line.strip("|").split("|"))
        for line in section.splitlines()
        if line.startswith("| ") and not line.startswith("| ---")
    )[1:]


def test_exit_criteria_deferred_subjects_and_later_owners_are_closed() -> None:
    document = SPEC.read_text(encoding="utf-8")
    exit_rows = _table(_section(document, "Final Exit-criteria Ledger"))
    assert tuple(row[0] for row in exit_rows) == _EXIT_CRITERIA
    assert all(row[1] == "`PASS`" and row[2] for row in exit_rows)
    assert "passed criteria: 24" in document
    assert "total exit criteria: 24" in document
    assert "PHASE58_SELF_OWNED_OPEN = 0" in document

    deferred_rows = _table(_section(document, "Deferred-subject Ledger"))
    assert len({row[0] for row in deferred_rows}) == len(deferred_rows)
    transferred = {
        row[0]: row[2]
        for row in deferred_rows
        if row[1] == "`TRANSFERRED_TO_EXACT_LATER_OWNER`"
    }
    assert transferred == _LATER_OWNERS
    assert deferred_rows[-1][1] == "`INTENTIONALLY_OUT_OF_SCOPE`"
    assert not {
        "OPEN",
        "UNASSIGNED",
        "TBD",
        "UNKNOWN_OWNER",
    } & {row[1].strip("`") for row in deferred_rows}

    handoff = _section(document, "Phase 59 Handoff")
    assert "Phase 59: Local package graph, attribution, provenance, and lineage" in (
        handoff
    )
    assert "`docs/roadmap.md` / `Retained later ownership`" in handoff
    assert "`UNSTARTED / NOT AUTHORIZED`" in handoff
    assert "Phase 58 prerequisites still missing for Phase 59 planning: 0" in handoff
    assert "Phase 59 planning after successful Slice 17 natural CI: UNBLOCKED" in (
        handoff
    )
    assert handoff.count("`READY`") == 8
    readiness_rows = _table(_section(document, "Phase 60 Through 70 Readiness"))
    assert tuple(row[0] for row in readiness_rows) == tuple(
        str(phase) for phase in range(60, 71)
    )


def test_publication_boundaries_are_exact() -> None:
    document = SPEC.read_text(encoding="utf-8")
    release = " ".join(
        _section(document, "Release Rust And Publication Boundary").split()
    )
    assert "version remain `0.1.0`" in release
    assert "does not authorize a version bump, tag, GitHub Release" in release
    assert "Phase 70 owns" in release
    assert "Phase 68 owns the first Rust-kernel decision" in release
    for publication_fact in (
        "local tags: 0",
        "remote tags: 0",
        "GitHub Releases: []",
        "package publication: none",
        "commit signing: none",
        "attestation: none",
    ):
        assert publication_fact in release
    assert "0c539caa9e724ce00f265a5b010d084b37d3f1c6" in document
    assert "Fix fresh-cache installed-wheel differential assurance" in document
    lifecycle_section = _section(document, "Lifecycle And Frozen Publication Subject")
    assert "Complete Phase 58 project explain portability" in lifecycle_section
    assert "no status-only follow-up commit" in lifecycle_section
