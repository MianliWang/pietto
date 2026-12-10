"""Real-source emission, independent public consumption and corruption witnesses."""

from copy import copy
from dataclasses import replace
import json

import pytest

import _pietto_sql_emission as probe
from pietto._project.project_sql_emission import (
    EmissionOutcome,
    emit_project_sql,
    serialize_project_sql_emission,
)
from pietto._project.project_sql_emission_contract import (
    Blocker,
    prepare_project_sql_emission,
)
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
)


def graft(value, **changes):
    result = copy(value)
    for name, changed in changes.items():
        object.__setattr__(result, name, changed)
    return result


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    result = {}
    for target in ("postgres", "mysql"):
        for case in ("G_emission_table_bag", "H_emission_query_bag"):
            item = probe.fixture(target, case)
            checked, outcome = probe.build_case(
                tmp_path_factory.mktemp("emission"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            result[target, case] = (item, checked, outcome)
    return result


@pytest.mark.parametrize(
    "mutation",
    (
        "sql",
        "range",
        "label",
        "source_port",
        "input_port",
        "export",
        "projection_order",
        "original_requirement",
        "generated_requirement",
        "both_requirements",
        "parameter",
    ),
)
def test_independent_correspondence_corruptions(built, mutation):
    _, _, outcome = built["postgres", "G_emission_table_bag"]
    artifact = outcome.artifact
    assert artifact is not None
    ast, rendered = artifact.ast, artifact.rendered
    if mutation == "sql":
        changed = replace(
            artifact,
            rendered=replace(rendered, sql=rendered.sql.replace(b"FROM", b"JOIN")),
        )
    elif mutation == "range":
        changed = replace(
            artifact,
            rendered=replace(
                rendered,
                events=(replace(rendered.events[0], end=True), *rendered.events[1:]),
            ),
        )
    elif mutation in {"label", "source_port", "input_port", "export"}:
        value = "altered" if mutation == "label" else getattr(ast.columns[1], mutation)
        changed = replace(
            artifact,
            ast=replace(
                ast,
                columns=(
                    replace(ast.columns[0], **{mutation: value}),
                    *ast.columns[1:],
                ),
            ),
        )
    elif mutation == "projection_order":
        changed = replace(
            artifact, ast=replace(ast, columns=tuple(reversed(ast.columns)))
        )
    elif mutation == "original_requirement":
        changed = replace(
            artifact, original_requirements=artifact.original_requirements[1:]
        )
    elif mutation == "generated_requirement":
        changed = replace(
            artifact, generated_requirements=artifact.generated_requirements[1:]
        )
    elif mutation == "both_requirements":
        changed = replace(artifact, original_requirements=(), generated_requirements=())
    else:
        changed = replace(artifact, fixed_values=(1,))
    assert not verify_project_sql_emission(changed, artifact.request).verified
    public = probe.decode_public(
        serialize_project_sql_emission(replace(outcome, artifact=changed))
    )
    assert (
        public["status"] == "BLOCKED" and public["blockers"][0]["code"] == "PIE-B1008"
    )


def test_contract_target_root_invalidation(built):
    item, checked, outcome = built["postgres", "G_emission_table_bag"]
    artifact = outcome.artifact
    assert artifact is not None
    document = json.loads(item["contract"])
    document["environment"].append(
        {"key": "session_time_zone", "scope": "statement", "value": "UTC"}
    )
    new_request = prepare_project_sql_emission(checked, probe.encoded(document))
    assert not verify_project_sql_emission(artifact, new_request).verified
    foreign = built["postgres", "H_emission_query_bag"][1]
    assert (
        emit_project_sql(
            graft(checked, completed=foreign.completed), item["contract"].encode()
        ).status
        == "INPUT_REJECTED"
    )


def test_old_artifact_rejects_coherent_sidecar_and_sql_change(built):
    _, _, outcome = built["postgres", "G_emission_table_bag"]
    artifact = outcome.artifact
    assert artifact is not None
    original = artifact.ast.scan.realization
    changed = graft(original, name="changed")
    request = graft(artifact.request, sources=(changed,))
    assert not verify_project_sql_emission(artifact, request).verified


def test_a_blocked_document_lists_each_blocker_once_at_its_first_position():
    """Producers that refuse the same subject at the same place for the same
    reason, such as the WHERE and a SELECT item of one JOIN query that both
    test a shape field for null, publish one blocker. Before, the document
    repeated it."""
    repeated = ("PIE-B1003", "expression_evidence_unavailable")
    other = Blocker("PIE-B1001", "source_mapping_missing")
    outcome = EmissionOutcome(
        "BLOCKED",
        (),
        blockers=(Blocker(*repeated), other, Blocker(*repeated), other),
    )
    document = probe.decode_public(serialize_project_sql_emission(outcome))
    assert [(b["code"], b["subject"]["detail"]) for b in document["blockers"]] == [
        repeated,
        ("PIE-B1001", "source_mapping_missing"),
    ]
    assert "check --project" in document["blockers"][0]["suggestion"]
    assert "selector" in document["blockers"][1]["suggestion"]
    for invalid in (None, "", "   ", 7):
        damaged = json.loads(json.dumps(document))
        if invalid is None:
            del damaged["blockers"][0]["suggestion"]
        else:
            damaged["blockers"][0]["suggestion"] = invalid
        with pytest.raises(ValueError):
            probe.decode_public(probe.encoded(damaged))


def test_malformed_root_is_handled_without_traceback(built):
    item, checked, _ = built["postgres", "G_emission_table_bag"]
    result = emit_project_sql(graft(checked, completed=None), item["contract"].encode())
    assert (
        probe.decode_public(serialize_project_sql_emission(result))["status"]
        == "INPUT_REJECTED"
    )


def test_json_escaping_preserves_sql_byte_ranges_and_decoder_independence(
    built, monkeypatch
):
    import pietto._project.project_sql_emission as emission

    _, _, outcome = built["postgres", "G_emission_table_bag"]
    public = serialize_project_sql_emission(outcome)
    escaped = json.dumps(json.loads(public), ensure_ascii=True).encode()

    def forbidden(*args, **kwargs):
        raise AssertionError("production called by data-only decoder")

    monkeypatch.setattr(emission, "serialize_project_sql_emission", forbidden)
    monkeypatch.setattr(emission, "verify_project_sql_emission", forbidden)
    decoded = probe.decode_public(escaped)
    assert decoded == json.loads(public)
    assert decoded["sql"].encode() == outcome.artifact.rendered.sql
