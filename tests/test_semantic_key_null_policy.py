"""UNIQUE declarations and their NULL policy through the public CLI.

Row keys, strength and the candidate-key frontier have no public surface; their
assertions live in `rust/crates/pietto-project/tests/row_keys.rs`.
"""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path

import pietto.cli as cli
from _pietto_semantic_expressions import diagnostics
from dataclasses import replace
from pietto._project import check as project_check
from pietto._project import project_row_keys as row_keys
from pietto._project.model import ProjectSemanticResult
from pietto._project.model import build_empty_project_semantic_result
from pietto.ast_nodes import SourceDef
import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = (
    REPO_ROOT
    / "docs/spec/phase62-slice4-unique-null-policy-evidence-trust-strict-lax-row-uniqueness-candidate-keys-v1.md"
)

SPEC_HEADINGS = (
    "Answer And Exact Owner",
    "Starting Authority",
    "Frozen Reader And Changed-path Closure",
    "Existing UNIQUE Admission Authority",
    "Declaration Application And Evidence Identity",
    "Shape To Source Authority Chain",
    "Pietto UNIQUE NULL Policy",
    "Strict And Lax Row Uniqueness",
    "Evidence Origin Trust And Enforcement",
    "Exact Row-output Scope And Determinants",
    "Non-concrete Subjects",
    "Candidate-key Facts And Frontier",
    "No FD Or Later-owner Inference",
    "Compatibility And Production Delta",
    "Focused Assurance",
    "Slice 5 Handoff",
    "Review And Repair Accounting",
    "Gate Lifecycle And Publication",
)


def _project_files() -> dict[str, str]:
    return {
        "a.pietto": (
            'from "b.pietto" import shape RemoteRow as ImportedRow\n'
            "shape UserRow:\n"
            "    id: Int\n"
            "    tenant_id: Int | None\n"
            "    bare_id: Int\n"
            "    alt_id: Int\n"
            "    id_key = unique(id)\n"
            "    id_key_again = unique(id)\n"
            "    alt_key = unique(alt_id)\n"
            "    tenant_key = unique(tenant_id)\n"
            "    tenant_id_key = unique(tenant_id, id)\n"
            "    strict_composite = unique(alt_id, id)\n"
            "    bare_key = unique(bare_id)\n"
            "    missing_key = unique(missing)\n"
            "    repeated_key = unique(id, id)\n"
            "    collision = unique(id)\n"
            "    collision = index(id)\n"
            'source users_one: UserRow = postgres.table("users_one")\n'
            'source users_two: UserRow = postgres.table("users_two")\n'
            'source imported_rows: ImportedRow = postgres.table("imported")\n'
            'source missing_rows: MissingShape = postgres.table("missing")\n'
            "shape BrokenRow:\n"
            "    broken_id: MissingType\n"
            "    broken_key = unique(broken_id)\n"
            'source broken_rows: BrokenRow = postgres.table("broken")\n'
            "shape AmbiguousRow:\n"
            "    id: Int\n"
            "shape AmbiguousRow:\n"
            "    id: Int\n"
            'source ambiguous_rows: AmbiguousRow = postgres.table("ambiguous")\n'
            "table projected_users:\n"
            "    from users_one\n"
            "    select:\n"
            "        id\n"
            "        tenant_id\n"
        ),
        "b.pietto": (
            "shape RemoteRow:\n"
            "    remote_id: Int\n"
            "    remote_key = unique(remote_id)\n"
            "export shape RemoteRow\n"
        ),
    }


def _check_project(root: Path) -> dict:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in _project_files().items():
        (root / relative).write_text(source, encoding="utf-8")
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        cli.main(["check", "--project", str(root), "--format", "json"])
    return json.loads(stdout.getvalue())


def test_current_unique_syntax_remains_unchanged() -> None:
    assert (
        diagnostics(
            "shape User:\n"
            "    user_id: Int\n"
            "    tenant_id: Int | None\n"
            "    user_id_key = unique(user_id)\n"
            "    tenant_user_key = unique(tenant_id, user_id)\n"
        )
        == ()
    )


def test_invalid_unique_and_unavailable_sources_fail_closed(tmp_path: Path) -> None:
    document = _check_project(tmp_path)
    assert document["ok"] is False
    assert [
        (
            item["code"],
            item["severity"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in document["diagnostics"]
    ] == [
        ("PIE-S2303", "error", "a.pietto", 21, 1),
        ("PIE-S2002", "error", "a.pietto", 23, 16),
        ("PIE-S2001", "error", "a.pietto", 28, 1),
        ("PIE-S2502", "error", "a.pietto", 14, 5),
        ("PIE-S2503", "error", "a.pietto", 15, 5),
        ("PIE-S2501", "error", "a.pietto", 17, 5),
    ]
    assert [item["message"] for item in document["diagnostics"]][3:] == [
        "Unknown target field in shape UserRow: missing",
        "Duplicate target field in unique repeated_key: id",
        "Duplicate shape item name in shape UserRow: collision",
    ]


def test_contract_locks_null_trust_strength_frontier_non_goals_and_handoff() -> None:
    document = SPEC.read_text(encoding="utf-8")
    assert (
        tuple(
            line.removeprefix("## ")
            for line in document.splitlines()
            if line.startswith("## ")
        )
        == SPEC_HEADINGS
    )
    normalized = " ".join(document.split())
    for evidence in (
        "933a13ea6ecb5e2701f7360fc5220ed3884ace18",
        "2fb40f3c3b64ef68ecc00156621f94b02cd3db21",
        "33469961091",
        "A3/M6/D0",
        "Shape UNIQUE declaration != row-uniqueness evidence occurrence != derived candidate-key fact",
        "NULLS_DISTINCT",
        "NULLS_NOT_DISTINCT",
        "NULLS_DISTINCT + all determinant fields NON_NULL -> STRICT",
        "NULLS_DISTINCT + any determinant NULLABLE/UNKNOWN -> LAX",
        "origin = AUTHORED_CONTRACT trust = TRUSTED enforcement = MODEL_CONTRACT",
        "candidate-key set = antichain, not winner",
        "Slice-4 key frontier = uniqueness-based frontier only",
        "row-key authority != FD authority",
        "Phase 62 Slice 5 — Strict/Lax Value-FD Basis, Compact Indexes, And Targeted Closure",
        "Add Phase 62 row uniqueness and candidate keys",
        "PASS — PHASE62_SLICE4_UNIQUE_NULL_POLICY_EVIDENCE_TRUST_STRICT_LAX_ROW_UNIQUENESS_CANDIDATE_KEYS_END_TO_END",
    ):
        assert evidence in normalized


def _semantic_project(root: Path) -> ProjectSemanticResult:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in _project_files().items():
        (root / relative).write_text(source, encoding="utf-8")
    parsed = project_check.check_project_parse_only(root)
    assert parsed.ok
    return build_empty_project_semantic_result(parsed)


def _row_keys(root: Path) -> row_keys.ProjectRowKeySet:
    return row_keys.build_project_row_keys(_semantic_project(root))


def _evidence(
    result: row_keys.ProjectRowKeySet,
    source_name: str,
    unique_name: str,
) -> tuple[row_keys.ProjectRowUniquenessEvidence, ...]:
    return tuple(
        evidence
        for evidence in result.evidence
        if evidence.source_shape_resolution.reference.source.name == source_name
        and evidence.declaration.unique.name == unique_name
    )


def _source_name(subject: row_keys.ProjectRowUniquenessSubject) -> str:
    if type(subject) is row_keys.ProjectRowUniquenessEvidence:
        return subject.source_shape_resolution.reference.source.name
    if type(subject) is row_keys.ProjectNonConcreteRowUniquenessSubject:
        definition = subject.source.definition
        assert type(definition) is SourceDef
        return definition.name
    raise AssertionError("Unhandled row uniqueness subject type.")


def test_set_rejects_detached_resolution_and_support_authority(tmp_path: Path) -> None:
    result = _row_keys(tmp_path)
    evidence = _evidence(result, "users_one", "id_key")[0]
    detached_resolution = replace(evidence.source_shape_resolution)
    detached_evidence = replace(
        evidence,
        source_shape_resolution=detached_resolution,
    )
    with pytest.raises(ValueError, match="Project root authority"):
        replace(
            result,
            subjects=tuple(
                detached_evidence if subject is evidence else subject
                for subject in result.subjects
            ),
        )


def test_non_concrete_terminals_reject_mixed_state_and_payload(tmp_path: Path) -> None:
    result = _row_keys(tmp_path)
    missing = next(
        subject
        for subject in result.non_concrete
        if _source_name(subject) == "missing_rows"
    )
    with pytest.raises(ValueError, match="resolution roots"):
        replace(missing, state=row_keys.ProjectRowKeyConstructionState.BLOCKED)
    duplicated_issue = replace(
        missing,
        resolution_issues=(
            missing.resolution_issues[0],
            missing.resolution_issues[0],
        ),
    )
    with pytest.raises(ValueError, match="complete exact issue roots"):
        replace(
            result,
            subjects=tuple(
                duplicated_issue if subject is missing else subject
                for subject in result.subjects
            ),
        )

    invalid = next(
        subject
        for subject in result.non_concrete
        if subject.declaration is not None
        and subject.declaration.unique.name == "missing_key"
        and _source_name(subject) == "users_one"
    )
    semantic = _evidence(result, "users_one", "id_key")[0].source_semantic
    with pytest.raises(ValueError, match="exact diagnostics"):
        replace(invalid, source_semantic=semantic)

    broken = next(
        subject
        for subject in result.non_concrete
        if _source_name(subject) == "broken_rows"
    )
    with pytest.raises(ValueError, match="construction state"):
        replace(broken, state=row_keys.ProjectRowKeyConstructionState.BLOCKED)
