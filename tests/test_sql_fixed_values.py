"""Original leaf/sign values, independent bytes/public maps and narrow scope."""

from copy import deepcopy
import json

import pytest

import _pietto_sql_emission as probe
from copy import copy
from dataclasses import replace
from pietto._project import project_sql_emission_parameters as parameters
from pietto._project.project_sql_emission import (
    serialize_project_sql_emission,
)
from pietto._project.project_sql_emission_ast import SQLLiteralColumn
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
)


# Field-only counterparts of the fixed documents: the same field obligations
# without a literal anywhere in the public grammar.
FIELD_ONLY = (
    ("P_native_identifiers", "preserve"),
    ("P_native_identifiers", "bind"),
    ("P_native_identifiers", "named_preserve"),
    ("G_emission_table_bag", "bag"),
    ("N_imported_chain", "bag"),
)
MIXED = (
    ("R_fixed_direct", "query_preserve"),
    ("R_fixed_direct", "query_bind"),
    ("S_fixed_named", "named_preserve"),
    ("S_fixed_named", "imported_bind"),
)
# Approved-contract incompatibility per physical source storage; no production
# type resolver decides whether an independent consumer accepts a document.
INCOMPATIBLE_DOMAIN = {
    "pg_int8": {"kind": "finite_float", "format": "binary64"},
    "my_bigint": {"kind": "finite_float", "format": "binary64"},
    "pg_bool": {"kind": "int_range", "min": "0", "max": "2"},
    "my_bool01": {"kind": "int_range", "min": "0", "max": "2"},
    "pg_text": {"kind": "bool01"},
    "my_varchar": {"kind": "bool01"},
    "pg_numeric": {"kind": "int_range", "min": "0", "max": "9"},
    "my_decimal": {"kind": "int_range", "min": "0", "max": "9"},
    "pg_float8": {"kind": "int_range", "min": "0", "max": "1"},
    "my_double": {"kind": "int_range", "min": "0", "max": "1"},
}


@pytest.fixture(scope="module")
def products(tmp_path_factory):
    result = {}
    selected = [
        (case, variant)
        for case in ("R_fixed_direct", "S_fixed_named")
        for variant in probe.VARIANTS[case]
    ]
    for target in ("postgres", "mysql"):
        for case, variant in [*selected, *FIELD_ONLY]:
            item = probe.fixture(target, case, variant)
            _, outcome = probe.compile_case(
                tmp_path_factory.mktemp("fixed"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            result[target, case, variant] = outcome
    return result


def public(products, target, case, variant):
    return json.loads(products[target, case, variant])


def retained_fields(document):
    """The selected scan closure keeps every field, projected or not."""
    return document["request"]["contract"]["sources"][0]["fields"]


def field_outputs(document):
    """Output ordinals per source field ordinal; a literal column owns no field."""
    result = {}
    for index, column in enumerate(document["columns"]):
        ordinal = column["correspondence"].get("field")
        if ordinal is not None:
            result.setdefault(ordinal, []).append(index)
    return result


def corrupted(document, ordinal, how, domain):
    document = deepcopy(document)
    if how != "output":
        retained_fields(document)[ordinal]["representation"]["domain"] = deepcopy(
            domain
        )
    if how != "source":
        for index in field_outputs(document).get(ordinal, ()):
            document["columns"][index]["representation"]["domain"] = deepcopy(domain)
    return document


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("case,variant", [*FIELD_ONLY, *MIXED])
@pytest.mark.parametrize("how", ("source", "output", "coordinated"))
def test_an_added_literal_never_weakens_an_existing_field(
    products, target, case, variant, how
):
    document = public(products, target, case, variant)
    assert probe.decode_public(probe.encoded(document))["status"] == "VERIFIED"
    outputs, fields = field_outputs(document), retained_fields(document)
    reached = 0
    for ordinal, field in enumerate(fields):
        if how != "source" and ordinal not in outputs:
            continue  # An omitted field owns no output column to corrupt.
        domain = INCOMPATIBLE_DOMAIN[field["representation"]["storage"]["kind"]]
        with pytest.raises(ValueError):
            probe.decode_public(
                probe.encoded(corrupted(document, ordinal, how, domain))
            )
        reached += 1
    assert reached == (len(fields) if how == "source" else len(outputs))
    assert bool(set(range(len(fields))) - set(outputs)) == (case[0] in "PRS")


BOTH_GRAMMARS = (
    ("P_native_identifiers", "preserve"),
    ("G_emission_table_bag", "bag"),
    ("N_imported_chain", "bag"),
    ("R_fixed_direct", "query_preserve"),
    ("S_fixed_named", "imported_bind"),
)


def restate(document, key, value):
    """Environment premises are echoed twice; a public document states them once."""
    for block in (
        document["request"]["contract"]["environment"],
        document["target"]["environment"],
    ):
        for premise in block:
            if premise["key"] == key:
                premise["value"] = value


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("case,variant", BOTH_GRAMMARS)
@pytest.mark.parametrize(
    "change",
    (
        "row_domain_false",
        "read_only_false",
        "operator_environment",
        "client_encoding",
        "scan_requirement",
    ),
)
def test_both_public_grammars_require_the_scan_premises(
    products, target, case, variant, change
):
    document = public(products, target, case, variant)
    premises = document["request"]["contract"]["sources"][0]["premises"]
    if change in {"row_domain_false", "read_only_false"}:
        key = (
            "row_domain_matches" if change == "row_domain_false" else "read_only_object"
        )
        next(p for p in premises if p["key"] == key)["value"] = False
    elif change == "operator_environment":
        restate(document, "operator_environment", "extensions_allowed")
    elif change == "client_encoding":
        restate(document, "client_encoding", "LATIN1")
    else:
        scan = next(
            r
            for r in document["requirements"]
            if r["denominator"] == "generated" and r["kind"] == "qualified_scan"
        )
        scan["premises"] = []
    with pytest.raises(ValueError):
        probe.decode_public(probe.encoded(document))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("case,variant", BOTH_GRAMMARS)
@pytest.mark.parametrize("kind", ("source_representation", "field_projection"))
def test_requirement_premise_domain_is_pinned_in_both_grammars(
    products, target, case, variant, kind
):
    document = public(products, target, case, variant)
    requirement = next(
        r
        for r in document["requirements"]
        if r["denominator"] == "generated" and r["kind"] == kind
    )
    assert requirement["premises"]
    requirement["premises"] = []
    with pytest.raises(ValueError):
        probe.decode_public(probe.encoded(document))


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


@pytest.fixture(scope="module")
def products_forge(tmp_path_factory):
    result = {}
    selected = [
        (case, variant)
        for case in ("R_fixed_direct", "S_fixed_named")
        for variant in probe.VARIANTS[case]
    ]
    for target in ("postgres", "mysql"):
        for case, variant in [*selected, *FIELD_ONLY]:
            item = probe.fixture(target, case, variant)
            checked, outcome = probe.build_case(
                tmp_path_factory.mktemp("fixed"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            result[target, case, variant] = checked, outcome
    return result


def test_runtime_origin_and_equal_slot_identity(products_forge):
    _, outcome = products_forge["postgres", "R_fixed_direct", "query_bind"]
    artifact = outcome.artifact
    assert artifact is not None
    columns = artifact.ast.columns
    first = columns[2]
    assert type(first) is SQLLiteralColumn and first.value is not None
    changed = replace(first, origin=replace(first.origin, export=columns[3].export))
    corrupt = replace(
        artifact,
        ast=replace(artifact.ast, columns=(*columns[:2], changed, *columns[3:])),
    )
    assert not verify_project_sql_emission(corrupt, artifact.request).verified
    value = parameters.value_nodes(first.value)[-1]
    assert type(value) is parameters.SQLParameter
    foreign = copy(value.fixed)
    bad = replace(first.value, operand=replace(value, fixed=foreign))
    changed = replace(first, value=bad, origin=replace(first.origin, value=bad))
    corrupt = replace(
        artifact,
        ast=replace(artifact.ast, columns=(*columns[:2], changed, *columns[3:])),
    )
    assert not verify_project_sql_emission(corrupt, artifact.request).verified


def test_verifiers_and_serializer_do_not_build_values_or_sql(
    products_forge, monkeypatch
):
    _, outcome = products_forge["mysql", "S_fixed_named", "imported_bind"]

    def forbidden(*args, **kwargs):
        raise AssertionError("builder called by verifier")

    for name in ("build_value", "allocate_uses", "literal_token", "anchor_suffix"):
        monkeypatch.setattr(parameters, name, forbidden)
    artifact = outcome.artifact
    assert artifact is not None
    assert verify_project_sql_emission(artifact, artifact.request).verified
    probe.decode_public(serialize_project_sql_emission(outcome))
