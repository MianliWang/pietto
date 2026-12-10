"""Admitted row scalars, ordered LET stages, TRUE-only filters and ON context."""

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
