from __future__ import annotations


import pytest

from pietto.parser_api import parse_source


IDENTITY_CASES = (
    ("rank", (), "rank"),
    ("analytics.rank", ("analytics",), "rank"),
    ("Org.Analytics.Rank", ("Org", "Analytics"), "Rank"),
    ("Window", (), "Window"),
    ("WINDOW", (), "WINDOW"),
    ("vendor.Unrelated", ("vendor",), "Unrelated"),
)
CANONICAL_CASES = (
    ("empty_window", "", 0, ()),
    ("order_only", "order by observed_at", 0, (None,)),
    ("partition_only", "partition by account_id", 1, ()),
    ("combined", "partition by account_id order by observed_at desc", 1, ("desc",)),
    ("multiple_partition", "partition by account_id, region", 2, ()),
    ("multiple_order", "order by observed_at, sequence_id asc", 0, (None, "asc")),
    (
        "blank_lines",
        "\n\n    partition by account_id\n\n    order by observed_at\n",
        1,
        (None,),
    ),
    ("ascending", "order by observed_at asc", 0, ("asc",)),
    ("descending", "order by observed_at desc", 0, ("desc",)),
)
CALL_ARGUMENT_CASES = (
    ("row_number()", ()),
    ("lag(value, 1)", ("value", 1)),
    ("lead(value, 2, fallback,)", ("value", 2, "fallback")),
)
CANDIDATE_IDENTITY_CASES = (
    "row_number",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
    "custom",
)
QUALIFIED_IDENTITY_CASES = (
    ("analytics.rank", ("analytics",), "rank"),
    ("Org.Analytics.Rank", ("Org", "Analytics"), "Rank"),
    ("vendor.extension.lead", ("vendor", "extension"), "lead"),
)
SPAN_CASES = (
    (
        "order_only",
        "order by observed_at",
        (4, 14, 4, 55),
        (4, 14, 4, 26),
        (4, 27, 4, 55),
    ),
    (
        "partition_only",
        "partition by region",
        (4, 14, 4, 54),
        (4, 14, 4, 26),
        (4, 27, 4, 54),
    ),
    (
        "combined",
        "partition by account_id order by observed_at desc",
        (4, 14, 4, 84),
        (4, 14, 4, 26),
        (4, 27, 4, 84),
    ),
)
DIRECTION_CASES = (
    ("observed_at", None, (4, 43, 4, 54)),
    ("observed_at asc", "asc", (4, 43, 4, 58)),
    ("observed_at desc", "desc", (4, 43, 4, 59)),
)
MALFORMED_CASES = (
    ("empty_partition", "partition by", None, None),
    ("empty_order", "order by", None, None),
    ("duplicate_partition", "partition by account_id partition by region", None, None),
    ("duplicate_order", "order by observed_at order by sequence_id", None, None),
    ("reversed", "order by observed_at partition by account_id", None, None),
    ("unknown_clause", "cluster by account_id", None, None),
    ("nulls_first", "order by observed_at nulls first", None, None),
    ("malformed_order", "order by observed_at +", None, None),
    ("malformed_partition", "partition by account_id +", None, None),
)
SEMANTIC_IDENTITY_CASES = (
    ("rank", "Unknown function: rank"),
    ("analytics.rank", "Unknown function: analytics.rank"),
    ("Org.Analytics.Rank", "Unknown function: Org.Analytics.Rank"),
)


def _window_query(
    body: str,
    *,
    projection: str = "rn = row_number()",
    before: tuple[str, ...] = (),
    after: tuple[str, ...] = (),
) -> str:
    return (
        "query ranked:\n"
        "    from rows\n"
        "    select:\n"
        + "".join(f"        {item}\n" for item in before)
        + f"        {projection} window({body})\n"
        + "".join(f"        {item}\n" for item in after)
    )


def test_window_order_integer_literal_bypasses_final_order_ordinal_rejection() -> None:
    final_order = parse_source(
        "query ranked:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "    order by:\n"
        "        1\n"
    )
    assert len(final_order.diagnostics) == 1
    assert final_order.diagnostics[0].message == (
        "Ordinal ORDER BY expressions are not supported."
    )


@pytest.mark.parametrize(
    ("name", "body", "old", "new"),
    MALFORMED_CASES,
    ids=[case[0] for case in MALFORMED_CASES],
)
def test_slice2_malformed_and_deferred_window_syntax_remains_rejected(
    name: str,
    body: str,
    old: str | None,
    new: str | None,
) -> None:
    source = _window_query(body)
    if old is not None and new is not None:
        source = source.replace(old, new, 1)
    result = parse_source(source, path=f"malformed-{name}.pietto")
    assert result.diagnostics
    assert all(
        diagnostic.code in {"PIE-P1000", "PIE-P1005"}
        and diagnostic.severity.value == "error"
        for diagnostic in result.diagnostics
    )


# Phase 53 Slice 13 reader migration.
