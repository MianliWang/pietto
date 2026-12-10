"""Phase 54 Slice 15 Rust-ready pure boundaries and differential vectors."""

from __future__ import annotations

import ast
import contextlib
import io
from dataclasses import replace
import json
from pathlib import Path

import pytest

import _pietto_differential_harness as harness
import _pietto_differential_vectors as vectors
import pietto.cli as cli
import pietto._project.check as project_check
import pietto._project.module_inspection as inspection_module
import pietto._project.module_pure_boundary as pure_boundary
from pietto._project.json_v2 import project_check_result_to_json_dict
from pietto._project.model import (
    ProjectSemanticResult,
    build_empty_project_semantic_result,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
VECTORS_REL = "tests/_pietto_differential_vectors.py"


_SHAPE_PREFIX = (
    "shape Row:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    category: Text | None\n"
    'source rows: Row = postgres.table("rows")\n'
)


def _configured_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["**/*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in sources.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
    return root


def _semantic_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> ProjectSemanticResult:
    parse_result = project_check.check_project_parse_only(
        _configured_project(root, sources, schema_version=schema_version)
    )
    assert parse_result.ok
    return build_empty_project_semantic_result(parse_result)


def _inspection(
    semantic: ProjectSemanticResult,
) -> inspection_module.ProjectModuleInspectionFactSet:
    facts = semantic.module_inspection_facts
    assert facts is not None
    return facts


def _facade_sources() -> dict[str, str]:
    return {
        "base.pietto": (_SHAPE_PREFIX + "export shape Row, source rows\n"),
        "main.pietto": (
            'from "base.pietto" import (\n'
            "    shape Row,\n"
            "    source rows as r,\n"
            ")\n"
            "query result:\n    from r\n    select:\n        id\n        amount\n"
        ),
    }


def _read(relative: str) -> str:
    return (REPO_ROOT / relative).read_text(encoding="utf-8")


def test_forged_payload_and_grafted_projection_remain_rejected(
    tmp_path: Path,
) -> None:
    """A forged payload or projection is refused by exact object identity."""

    semantic = _semantic_project(tmp_path, _facade_sources())
    facts = _inspection(semantic)
    forged = bytes(bytearray(facts.canonical_bytes))
    assert forged == facts.canonical_bytes
    assert forged is not facts.canonical_bytes
    with pytest.raises(ValueError, match="exact derived canonical bytes"):
        inspection_module.ProjectModuleInspectionFactSet(
            inspection=facts.inspection,
            canonical_bytes=forged,
            authority=facts.authority,
        )
    other = _inspection(_semantic_project(tmp_path / "other", _facade_sources()))
    with pytest.raises(ValueError, match="exact derived projection"):
        inspection_module.ProjectModuleInspectionFactSet(
            inspection=other.inspection,
            canonical_bytes=facts.canonical_bytes,
            authority=facts.authority,
        )


def test_portable_value_carriers_reject_non_primitive_payloads() -> None:
    """Carrier construction admits exact primitive payloads only."""

    with pytest.raises(TypeError, match="exact tag"):
        pure_boundary.ProjectPureValue(tag="s")  # pyright: ignore[reportArgumentType]
    with pytest.raises(TypeError, match="must be text"):
        pure_boundary.pure_text(1)  # pyright: ignore[reportArgumentType]
    with pytest.raises(TypeError, match="must be an integer"):
        pure_boundary.pure_integer(True)
    with pytest.raises(TypeError, match="must be a boolean"):
        pure_boundary.pure_boolean(1)  # pyright: ignore[reportArgumentType]
    with pytest.raises(TypeError, match="must be text"):
        pure_boundary.pure_enumeration(
            inspection_module.ProjectInspectionBinding.LOCAL_DECLARATION  # pyright: ignore[reportArgumentType]
        )
    with pytest.raises(TypeError, match="exact portable value"):
        pure_boundary.ProjectPureField(key="k", value="v")  # pyright: ignore[reportArgumentType]
    with pytest.raises(TypeError, match="exact portable fields"):
        pure_boundary.ProjectPureRecord(kind="module", fields=("x",))  # pyright: ignore[reportArgumentType]
    with pytest.raises(TypeError, match="exact portable records"):
        pure_boundary.ProjectPureDocument(records=("x",))  # pyright: ignore[reportArgumentType]


def test_portable_outcome_atomicity_is_enforced() -> None:
    """An outcome's status, payload, and coordinates stay one atomic tuple."""

    with pytest.raises(ValueError, match="carries its payload"):
        pure_boundary.ProjectPureOutcome(status=pure_boundary.ProjectPureStatus.OK)
    with pytest.raises(ValueError, match="carries no coordinate"):
        pure_boundary.ProjectPureOutcome(
            status=pure_boundary.ProjectPureStatus.OK,
            canonical_bytes=b"x\n",
            record_position=0,
        )
    with pytest.raises(ValueError, match="carries no payload"):
        pure_boundary.ProjectPureOutcome(
            status=pure_boundary.ProjectPureStatus.EMPTY_DOCUMENT,
            canonical_bytes=b"x\n",
        )
    with pytest.raises(ValueError, match="requires its record coordinate"):
        pure_boundary.ProjectPureOutcome(
            status=pure_boundary.ProjectPureStatus.FIELD_KEY_MISMATCH,
            field_position=1,
        )


def test_invalid_documents_never_raise_from_the_portable_boundary() -> None:
    """A well-typed but invalid document always returns a normalized rejection."""

    documents = [vector.document for vector in vectors.differential_vectors()]
    documents.append(pure_boundary.ProjectPureDocument())
    documents.append(
        pure_boundary.ProjectPureDocument(
            records=(pure_boundary.ProjectPureRecord(kind="unknown"),)
        )
    )
    for document in documents:
        outcome = pure_boundary.evaluate_pure_document(document)
        assert type(outcome) is pure_boundary.ProjectPureOutcome
        assert type(outcome.status) is pure_boundary.ProjectPureStatus
    # A value a rule looks up in a collected ledger is the shape most likely to
    # escape as an exception rather than a rejection, so every text field of
    # every accepted document is replaced by one that appears nowhere.
    foreign = "foreign.pietto"
    swept = 0
    for _purpose, document in vectors._accepted_document_map().values():
        for position, record in enumerate(document.records):
            for index, field in enumerate(record.fields):
                if field.value.tag is not pure_boundary.ProjectPureTag.TEXT:
                    continue
                fields = list(record.fields)
                fields[index] = replace(field, value=pure_boundary.pure_text(foreign))
                records = list(document.records)
                records[position] = replace(record, fields=tuple(fields))
                mutated = replace(document, records=tuple(records))
                outcome = pure_boundary.evaluate_pure_document(mutated)
                assert type(outcome.status) is pure_boundary.ProjectPureStatus
                swept += 1
    assert swept == 838


def test_vector_expected_outputs_are_stored_literals() -> None:
    """Expected payloads are reviewed byte literals, not derived at run time."""

    tree = ast.parse(_read(VECTORS_REL))
    stored: ast.Dict | None = None
    for node in tree.body:
        if isinstance(node, ast.AnnAssign) and isinstance(node.target, ast.Name):
            if node.target.id == "_EXPECTED_CANONICAL_BYTES_LITERAL":
                assert isinstance(node.value, ast.Dict)
                stored = node.value
    assert stored is not None
    assert stored.keys
    for key, value in zip(stored.keys, stored.values, strict=True):
        assert isinstance(key, ast.Constant)
        assert isinstance(key.value, str)
        assert isinstance(value, ast.Constant)
        assert isinstance(value.value, bytes)
    accepted = tuple(
        vector
        for vector in vectors.differential_vectors()
        if vector.expected_status is pure_boundary.ProjectPureStatus.OK
    )
    assert len(stored.keys) == len(accepted)
    with pytest.raises(TypeError):
        vectors.EXPECTED_CANONICAL_BYTES["forged"] = b"x\n"  # pyright: ignore[reportIndexIssue]


def test_vector_expected_outputs_are_not_silently_regenerated() -> None:
    """A disagreeing stored expectation is reported, never repaired."""

    corpus = list(vectors.differential_vectors())
    target = next(
        index
        for index, vector in enumerate(corpus)
        if vector.expected_status is pure_boundary.ProjectPureStatus.OK
    )
    original = corpus[target]
    assert original.expected_bytes is not None
    corpus[target] = replace(original, expected_bytes=original.expected_bytes + b"x\n")
    report = harness.run_corpus(tuple(corpus))
    assert len(report.failed) == 1
    assert report.failed[0].vector_id == original.vector_id
    assert report.failed[0].detail == "canonical_bytes"
    proposals = harness.propose_expected_updates(tuple(corpus))
    assert len(proposals) == 1
    assert original.vector_id in proposals[0]

    # A rejection whose coordinates disagree is a real authoring disagreement,
    # so the authoring path must propose for it too.
    shifted = list(vectors.differential_vectors())
    index = next(
        position
        for position, vector in enumerate(shifted)
        if vector.expected_record_position is not None
    )
    moved = shifted[index]
    moved_position = moved.expected_record_position
    assert moved_position is not None
    shifted[index] = replace(moved, expected_record_position=moved_position + 5)
    report = harness.run_corpus(tuple(shifted))
    assert [result.detail for result in report.failed] == ["record_position"]
    coordinate_proposals = harness.propose_expected_updates(tuple(shifted))
    assert len(coordinate_proposals) == 1
    assert moved.vector_id in coordinate_proposals[0]
    assert harness.run_corpus(vectors.differential_vectors()).failed == ()


def test_harness_fails_closed_on_malformed_vectors() -> None:
    """A malformed vector is refused rather than silently skipped."""

    valid = vectors.differential_vectors()[0]
    bad_format = replace(valid, vector_format="pietto.differential-vectors.v0")
    assert harness.validate_vector(bad_format)
    with pytest.raises(harness.DifferentialVectorError, match="malformed"):
        harness.validate_corpus((bad_format,))
    accepted = next(
        vector
        for vector in vectors.differential_vectors()
        if vector.expected_status is pure_boundary.ProjectPureStatus.OK
    )
    with pytest.raises(harness.DifferentialVectorError, match="malformed"):
        harness.validate_corpus((replace(accepted, expected_bytes=None),))
    with pytest.raises(harness.DifferentialVectorError, match="malformed"):
        harness.validate_corpus((replace(accepted, expected_record_position=1),))
    rejected = next(
        vector
        for vector in vectors.differential_vectors()
        if vector.expected_status is not pure_boundary.ProjectPureStatus.OK
    )
    with pytest.raises(harness.DifferentialVectorError, match="malformed"):
        harness.validate_corpus((replace(rejected, expected_bytes=b"x\n"),))
    with pytest.raises(harness.DifferentialVectorError, match="must not be empty"):
        harness.validate_corpus(())
    with pytest.raises(harness.DifferentialVectorError, match="must be a tuple"):
        harness.validate_corpus([valid])  # pyright: ignore[reportArgumentType]
    with pytest.raises(harness.DifferentialVectorError, match="not text"):
        harness.validate_corpus(
            (replace(valid, vector_id=7),)  # pyright: ignore[reportArgumentType]
        )
    coordinate_free = {
        pure_boundary.ProjectPureStatus.EMPTY_DOCUMENT,
        pure_boundary.ProjectPureStatus.MISSING_HEADER_RECORD,
    }
    coordinated = next(
        vector
        for vector in vectors.differential_vectors()
        if vector.expected_status not in coordinate_free
        and vector.expected_status is not pure_boundary.ProjectPureStatus.OK
    )
    with pytest.raises(
        harness.DifferentialVectorError, match="requires a record coordinate"
    ):
        harness.validate_corpus(
            (
                replace(
                    coordinated,
                    expected_record_position=None,
                    expected_field_position=None,
                ),
            )
        )


def test_harness_fails_closed_on_duplicate_vector_identities() -> None:
    """Two vectors may never share one private identifier."""

    corpus = vectors.differential_vectors()
    with pytest.raises(harness.DifferentialVectorError, match="duplicate"):
        harness.validate_corpus((corpus[0], corpus[1], corpus[0]))
    with pytest.raises(harness.DifferentialVectorError, match="duplicate"):
        harness.run_corpus((corpus[0], corpus[0]))
    # The accepted half is declared as ordered triples rather than a mapping, so
    # a repeated identifier reaches the fail-closed check instead of being
    # folded away before the harness can ever see it.
    accepted = vectors._accepted_documents()
    assert type(accepted) is tuple
    identifiers = tuple(vector_id for vector_id, _purpose, _document in accepted)
    assert len(set(identifiers)) == len(identifiers)


def test_document_validation_visits_each_record_exactly_once(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The validator performs exactly one pass over the record stream."""

    original = pure_boundary._validate_fields
    calls: list[int] = []

    def _counted(
        record: pure_boundary.ProjectPureRecord,
        specification: pure_boundary._PureKindSpec,
        record_position: int,
    ) -> pure_boundary.ProjectPureOutcome | None:
        calls.append(1)
        return original(record, specification, record_position)

    monkeypatch.setattr(pure_boundary, "_validate_fields", _counted)
    for vector in vectors.differential_vectors():
        if vector.expected_status is not pure_boundary.ProjectPureStatus.OK:
            continue
        calls.clear()
        outcome = pure_boundary.evaluate_pure_document(vector.document)
        assert outcome.status is pure_boundary.ProjectPureStatus.OK
        assert len(calls) == len(vector.document.records)


def test_document_validation_derives_scope_keys_once_per_kind(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Scope key sets are derived from the immutable schema once per kind.

    Rederiving them for every validated scope made the n^3 private readiness
    records of an n-module import cycle cost minutes before PIE-S2703."""

    for kind in pure_boundary.PURE_RECORD_SCHEMA:
        assert pure_boundary._SUBSET_KEYS[kind] == pure_boundary._subset_keys(kind)
        assert pure_boundary._COLLECTED_KEYS[kind] == (
            pure_boundary._collected_keys(kind)
        )

    def _rederived(kind: str) -> tuple[()]:
        raise AssertionError(f"Scope keys rederived for {kind}.")

    monkeypatch.setattr(pure_boundary, "_subset_keys", _rederived)
    monkeypatch.setattr(pure_boundary, "_collected_keys", _rederived)
    for vector in vectors.differential_vectors():
        if vector.expected_status is not pure_boundary.ProjectPureStatus.OK:
            continue
        outcome = pure_boundary.evaluate_pure_document(vector.document)
        assert outcome.status is pure_boundary.ProjectPureStatus.OK


def test_end_to_end_root_integrity_fails_closed_before_the_portable_boundary(
    tmp_path: Path,
) -> None:
    """Foreign, value-equal, and mixed roots fail before any portable step."""

    semantic = _semantic_project(tmp_path / "one", _facade_sources())
    foreign = _semantic_project(tmp_path / "two", _facade_sources())
    facts = _inspection(semantic)
    authority = facts.authority
    for field_name in (
        "modules",
        "catalogs",
        "exports",
        "bindings",
        "graph",
        "type_source_resolutions",
        "relation_resolutions",
        "attribution",
        "semantic",
        "package_identity",
    ):
        foreign_root = getattr(_inspection(foreign).authority, field_name)
        with pytest.raises((TypeError, ValueError)):
            inspection_module._build_project_module_inspection_fact_set(
                **{
                    **{
                        name: getattr(authority, name)
                        for name in (
                            "modules",
                            "catalogs",
                            "exports",
                            "bindings",
                            "graph",
                            "type_source_resolutions",
                            "relation_resolutions",
                            "attribution",
                            "semantic",
                            "package_identity",
                        )
                    },
                    field_name: foreign_root,
                }
            )
    with pytest.raises((TypeError, ValueError)):
        inspection_module._build_project_module_inspection_fact_set(
            modules=tuple(reversed(authority.modules)),
            catalogs=authority.catalogs,
            exports=authority.exports,
            bindings=authority.bindings,
            graph=authority.graph,
            type_source_resolutions=authority.type_source_resolutions,
            relation_resolutions=authority.relation_resolutions,
            attribution=authority.attribution,
            semantic=authority.semantic,
            package_identity=authority.package_identity,
        )


def test_all_or_none_sidecar_boundary_and_schema_v1_remain_exact(
    tmp_path: Path,
) -> None:
    """Eleven sidecars stay all-or-none and schema v1 keeps no sidecar."""

    semantic = _semantic_project(tmp_path / "v2", _facade_sources())
    sidecars = (
        semantic.module_catalogs,
        semantic.module_exports,
        semantic.module_bindings,
        semantic.module_graph,
        semantic.module_diagnostic_facts,
        semantic.module_type_source_resolutions,
        semantic.module_relation_resolutions,
        semantic.module_semantic_facts,
        semantic.module_attribution_facts,
        semantic.module_package_identity_facts,
        semantic.module_inspection_facts,
    )
    assert len(sidecars) == 11
    assert all(sidecar is not None for sidecar in sidecars)
    assert semantic.model is None
    with pytest.raises(ValueError):
        replace(semantic, module_inspection_facts=None)

    legacy = _semantic_project(
        tmp_path / "v1", {"main.pietto": _SHAPE_PREFIX}, schema_version=1
    )
    assert legacy.module_inspection_facts is None
    assert legacy.module_package_identity_facts is None
    legacy_json = json.dumps(
        project_check_result_to_json_dict(
            project_check.check_project_parse_only(
                _configured_project(
                    tmp_path / "v1_json",
                    {"main.pietto": _SHAPE_PREFIX},
                    schema_version=1,
                )
            )
        ),
        sort_keys=True,
    )
    for forbidden in ("inspection", "canonical_bytes", "pure", "vector"):
        assert forbidden not in legacy_json


def test_no_public_api_cli_json_package_ir_sql_rust_or_build_expansion_occurs(
    tmp_path: Path,
) -> None:
    """No public surface carries the private pure boundary or its vectors."""

    root = _configured_project(tmp_path, _facade_sources())
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        assert cli.main(["check", "--project", str(root), "--format", "json"]) == 0
    encoded = stdout.getvalue()
    assert json.loads(encoded)["ok"] is True
    for forbidden in (
        "pure_boundary",
        "canonical_bytes",
        "differential",
        "vector",
        "module-inspection",
    ):
        assert forbidden not in encoded
