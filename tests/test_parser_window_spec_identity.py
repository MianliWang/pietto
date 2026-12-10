from __future__ import annotations


import pytest

from pietto.parser_api import parse_source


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
