"""Real named chains, exact terminal scopes and independent public-byte checks."""

import json

import pytest

import _pietto_sql_emission as probe
from copy import copy
from dataclasses import replace
from pietto._project.project_sql_emission import (
    serialize_project_sql_emission,
)
from pietto._project.project_sql_emission_scopes import (
    verify_emission_layout,
)
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
)


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    cache = {}

    def build(target="postgres", case="M_named_chain", variant="table_bag"):
        key = target, case, variant
        if key not in cache:
            item = probe.fixture(*key)
            _, outcome = probe.compile_case(
                tmp_path_factory.mktemp("named-emission"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            cache[key] = item, outcome
        return cache[key]

    return build


@pytest.mark.parametrize(
    "mutation",
    (
        "forward_reference",
        "alias_capture",
        "immediate_terminal",
        "physical_provenance",
        "coordinated_requirements",
        "range",
        "premise",
    ),
)
def test_independent_named_public_consumer_rejects_mutations(built, mutation):
    _, outcome = built()
    document = json.loads(outcome)
    if mutation == "forward_reference":
        document["sql"] = document["sql"].replace('FROM "p0"', 'FROM "p1"')
    elif mutation == "alias_capture":
        document["sql"] = document["sql"].replace('"s1"', '"s0"')
    elif mutation == "immediate_terminal":
        interval = next(
            r
            for r in document["ranges"]
            if r["role"] == "column" and r["subject"]["kind"] == "result_port"
        )
        interval["subject"] = {"kind": "source_port", "position": 0}
    elif mutation == "physical_provenance":
        document["columns"][0]["correspondence"]["source_port"]["position"] = 0
    elif mutation == "coordinated_requirements":
        document["requirements"] = []
    elif mutation == "premise":
        next(r for r in document["requirements"] if r["kind"] == "cte_definition")[
            "premises"
        ] = []
    else:
        document["ranges"][0]["end"] = True
    with pytest.raises(ValueError):
        probe.decode_public(probe.encoded(document))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_statement_premise_in_source_description_is_consumed(built, target, tmp_path):
    item, _ = built(target)
    contract = json.loads(item["contract"])
    naming = contract["environment"].pop()
    assert naming["key"] == "identifier_case"
    contract["sources"][0]["premises"].append(naming)
    _, data = probe.compile_case(
        tmp_path, item["source"], probe.encoded(contract), item["policy"]
    )
    public = probe.decode_public(data)
    assert public["status"] == "VERIFIED"
    assert all(
        r["premises"] == [4]
        for r in public["requirements"]
        if r["denominator"] == "generated" and r["rule"] == "R03"
    )


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


def graft(value, **changes):
    changed = copy(value)
    for key, item in changes.items():
        object.__setattr__(changed, key, item)
    return changed


@pytest.fixture(scope="module")
def built_forge(tmp_path_factory):
    cache = {}

    def build(target="postgres", case="M_named_chain", variant="table_bag"):
        key = target, case, variant
        if key not in cache:
            item = probe.fixture(*key)
            checked, outcome = probe.build_case(
                tmp_path_factory.mktemp("named-emission"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            cache[key] = item, checked, outcome
        return cache[key]

    return build


@pytest.mark.parametrize(
    "mutation",
    (
        "missing_definition",
        "missing_terminal",
        "collapsed_use",
        "wrong_terminal",
        "foreign_port",
        "cycle",
    ),
)
def test_layout_corruptions_fail_against_original_inventory(built_forge, mutation):
    _, checked, outcome = built_forge()
    _, _, foreign_outcome = built_forge("mysql")
    artifact, foreign = outcome.artifact, foreign_outcome.artifact
    assert artifact is not None and foreign is not None
    layout = artifact.request.layout
    if mutation == "missing_definition":
        changed = replace(layout, definitions=layout.definitions[1:])
    elif mutation == "missing_terminal":
        changed = replace(
            layout,
            definitions=(
                layout.definitions[0],
                replace(
                    layout.definitions[1],
                    terminals=layout.definitions[1].terminals[:-1],
                ),
                *layout.definitions[2:],
            ),
        )
    elif mutation == "collapsed_use":
        changed = replace(layout, uses=layout.uses[:-1])
    else:
        use = layout.uses[-1]
        link = use.bindings[0]
        if mutation == "wrong_terminal":
            changed_use = replace(
                use,
                bindings=(
                    replace(link, terminal=layout.definitions[0].terminals[0]),
                    *use.bindings[1:],
                ),
            )
        elif mutation == "foreign_port":
            changed_use = replace(
                use,
                bindings=(
                    replace(
                        link,
                        input_port=foreign.request.layout.uses[-1]
                        .bindings[0]
                        .input_port,
                    ),
                    *use.bindings[1:],
                ),
            )
        else:
            changed_use = replace(use, producer=use.consumer)
        changed = replace(layout, uses=(*layout.uses[:-1], changed_use))
    assert not verify_emission_layout(changed, checked)


@pytest.mark.parametrize(
    "mutation",
    (
        "immediate_port",
        "representation",
        "reversed_ctes",
        "missing_cte",
        "capture",
        "bytes",
        "unicode_range",
        "requirements",
        "premise",
        "root",
        "contract",
    ),
)
def test_complete_artifact_rejects_coherent_and_local_grafts(built_forge, mutation):
    _, _, outcome = built_forge()
    artifact = outcome.artifact
    assert artifact is not None
    ast = artifact.ast
    changed = artifact
    if mutation in {"immediate_port", "representation"}:
        column = ast.columns[0]
        column = (
            replace(column, producer=ast.ctes[0].body.columns[0].producer)
            if mutation == "immediate_port"
            else replace(column, source_field=ast.columns[1].source_field)
        )
        changed = replace(
            artifact, ast=replace(ast, columns=(column, *ast.columns[1:]))
        )
    elif mutation == "reversed_ctes":
        changed = replace(artifact, ast=replace(ast, ctes=tuple(reversed(ast.ctes))))
    elif mutation == "missing_cte":
        changed = replace(
            artifact,
            ast=replace(ast, ctes=ast.ctes[1:]),
            generated_requirements=artifact.generated_requirements[8:],
        )
    elif mutation == "capture":
        changed = replace(
            artifact,
            ast=replace(
                ast, scan=replace(ast.scan, symbol=replace(ast.scan.symbol, name="p0"))
            ),
        )
    elif mutation == "bytes":
        changed = replace(
            artifact,
            rendered=replace(
                artifact.rendered,
                sql=artifact.rendered.sql.replace(b'FROM "p0"', b'FROM "p1"'),
            ),
        )
    elif mutation == "unicode_range":
        events = list(artifact.rendered.events)
        index = next(
            i
            for i, e in enumerate(events)
            if b"\xc3\xa9" in artifact.rendered.sql[e.start : e.end]
        )
        events[index] = replace(events[index], end=events[index].end - 1)
        changed = replace(
            artifact, rendered=replace(artifact.rendered, events=tuple(events))
        )
    elif mutation == "requirements":
        changed = replace(artifact, original_requirements=(), generated_requirements=())
    elif mutation == "premise":
        changed = replace(
            artifact,
            generated_requirements=(
                replace(artifact.generated_requirements[0], premises=()),
                *artifact.generated_requirements[1:],
            ),
        )
    elif mutation == "root":
        _, _, other = built_forge("mysql")
        assert other.artifact is not None
        changed = replace(artifact, request=other.artifact.request)
    else:
        changed = replace(
            artifact,
            request=graft(
                artifact.request,
                normalized_bytes=artifact.request.normalized_bytes.replace(
                    b'"pietto.emission-contract.v1"', b'"wrong"'
                ),
            ),
        )
    assert not verify_project_sql_emission(changed, artifact.request).verified
    rejected = probe.decode_public(
        serialize_project_sql_emission(replace(outcome, artifact=changed))
    )
    assert rejected["status"] == "BLOCKED" and rejected["artifact"] is None
    assert rejected["blockers"][0]["code"] == "PIE-B1008"


def test_named_inspection_never_calls_construction_or_rendering(
    built_forge, monkeypatch
):
    from pietto._project import project_sql_emission as emission
    from pietto._project import project_sql_emission_ast as ast
    from pietto._project import project_sql_emission_contract as contract
    from pietto._project import project_sql_emission_rendering as rendering
    from pietto._project import project_sql_emission_scopes as scopes

    _, checked, outcome = built_forge()
    artifact = outcome.artifact
    assert artifact is not None
    data = serialize_project_sql_emission(outcome)

    def forbidden(*args, **kwargs):
        raise AssertionError("construction during independent inspection")

    for module, name in (
        (emission, "build_sql_ast"),
        (emission, "build_requirements"),
        (emission, "render_sql"),
        (ast, "build_sql_ast"),
        (ast, "build_requirements"),
        (rendering, "render_sql"),
        (scopes, "build_emission_layout"),
        (contract, "build_emission_layout"),
        (contract, "_decimal_precision_scale_fact"),
        (contract, "prepare_project_sql_emission"),
    ):
        monkeypatch.setattr(module, name, forbidden)
    assert verify_emission_layout(artifact.request.layout, checked)
    assert verify_project_sql_emission(artifact, artifact.request).verified
    assert serialize_project_sql_emission(outcome) == data
    monkeypatch.setattr(emission, "serialize_project_sql_emission", forbidden)
    monkeypatch.setattr(emission, "verify_project_sql_emission", forbidden)
    assert probe.decode_public(data)["status"] == "VERIFIED"
