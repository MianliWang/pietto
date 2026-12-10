from __future__ import annotations


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "relationship missing(left: User, right: User):\n",
        "relationship missing_name(: User, right: User):\n    True\n",
        "relationship missing_shape(left:, right: User):\n    True\n",
        "relationship missing_colon(left: User, right: User)\n    True\n",
        "relationship braces(left: User, right: User) {\n    True\n}\n",
    ],
)
def test_malformed_relationship_templates_use_existing_parser_failure(
    source: str,
) -> None:
    result = parse_source(source, path="malformed.pietto")
    assert result.diagnostics
    assert all(
        item.code in {"PIE-P1000", "PIE-P1005"}
        and item.severity.value == "error"
        and item.location.path == "malformed.pietto"
        for item in result.diagnostics
    )


def test_relationship_body_preserves_grouping_and_repeated_parameters() -> None:
    first = parse_source(
        "relationship match(a: Row, a: Row, b: Row):\n"
        "    a.id == b.id and (a.region == b.region or not b.active)\n"
    )
    second = parse_source(
        "relationship match(\n    a: Row, a: Row, b: Row,\n):\n"
        "    a.id == b.id and (a.region == b.region or not b.active)\n"
    )
    assert first.diagnostics == second.diagnostics == ()


def test_relationship_template_body_may_follow_its_header() -> None:

    one_line = parse_source(
        "relationship oc(o: Order, c: Customer): o.customer_id == c.id\n"
    )
    block = parse_source(
        "relationship oc(o: Order, c: Customer):\n    o.customer_id == c.id\n"
    )

    assert one_line.diagnostics == block.diagnostics == ()


def test_modern_relationship_metadata_requires_explicit_migration() -> None:
    result = parse_source("relationship r: a.id == b.id\n")
    assert "source-bound metadata" in (result.diagnostics[0].suggestion or "")
