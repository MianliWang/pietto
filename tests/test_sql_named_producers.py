"""Real named chains, exact terminal scopes and independent public-byte checks."""

import json

import pytest

import _pietto_sql_emission as probe
from copy import copy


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


def graft(value, **changes):
    changed = copy(value)
    for key, item in changes.items():
        object.__setattr__(changed, key, item)
    return changed
