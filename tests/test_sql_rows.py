"""Admitted row scalars, ordered LET stages, TRUE-only filters and ON context."""

from copy import copy

import pytest

import _pietto_sql_emission as probe

# The only truth tables this file uses. Never Python `and`/`or` or truthiness.
AND = {
    ("T", "T"): "T",
    ("T", "F"): "F",
    ("T", "N"): "N",
    ("F", "T"): "F",
    ("F", "F"): "F",
    ("F", "N"): "F",
    ("N", "T"): "N",
    ("N", "F"): "F",
    ("N", "N"): "N",
}
OR = {
    ("T", "T"): "T",
    ("T", "F"): "T",
    ("T", "N"): "T",
    ("F", "T"): "T",
    ("F", "F"): "F",
    ("F", "N"): "N",
    ("N", "T"): "T",
    ("N", "F"): "N",
    ("N", "N"): "N",
}


def graft(value, **changes):
    result = copy(value)
    for name, changed in changes.items():
        object.__setattr__(result, name, changed)
    return result


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    cache = {}

    def build(target="postgres", case="T_row_direct", variant="table_preserve"):
        key = target, case, variant
        if key not in cache:
            item = probe.fixture(*key)
            checked, outcome = probe.build_case(
                tmp_path_factory.mktemp("row-emission"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            cache[key] = item, checked, outcome
        return cache[key]

    return build


# --------------------------------------------------------------------------
# Three-valued Bool and TRUE-only filtering
# --------------------------------------------------------------------------


def test_nine_pair_truth_tables_are_explicit_and_complete():
    assert set(AND) == set(OR)
    assert len(AND) == 9
    assert sorted(AND.values()) == sorted(["T", "F", "N", "F", "F", "F", "N", "F", "N"])
    assert sorted(OR.values()) == sorted(["T", "T", "T", "T", "F", "N", "T", "N", "N"])
    # The published manifest oracle must be exactly these tables.
    import _pietto_target_conformance_cases as cases

    short = {"true": "T", "false": "F", "null": "N"}
    assert {
        (short[left], short[right]): short[value]
        for (left, right), value in cases.AND_TABLE.items()
    } == AND
    assert {
        (short[left], short[right]): short[value]
        for (left, right), value in cases.OR_TABLE.items()
    } == OR
