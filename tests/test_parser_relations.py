from __future__ import annotations

from pathlib import Path

import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "body",
    [
        "    select:\n        id\n",
        "    from input_relation\n",
        "    from input_relation\n    select:\n",
        "    from input_relation\n    select:\n        alias =\n",
    ],
)
def test_table_and_query_malformed_body_diagnostics_are_consistent(
    body: str,
) -> None:
    path = Path("examples/relations/malformed.pietto")
    table_result = parse_source(f"table broken:\n{body}", path=path)
    query_result = parse_source(f"query broken:\n{body}", path=path)
    assert table_result.diagnostics == query_result.diagnostics
    assert table_result.diagnostics
    assert all(
        diagnostic.code == "PIE-P1000"
        and diagnostic.severity.value == "error"
        and diagnostic.location.path == str(path)
        for diagnostic in table_result.diagnostics
    )


@pytest.mark.parametrize("kind", ["table", "query"])
@pytest.mark.parametrize(
    "clause",
    [
        "    join accounts on row.account_id == accounts.id\n",
        "    having count(id) > 1\n",
        "    order by id\n",
        "    window recent\n",
        "    expect:\n        id is not null\n",
        "    union other_relation\n",
    ],
)
def test_relations_reject_not_yet_supported_clauses(
    kind: str,
    clause: str,
) -> None:
    result = parse_source(
        f"{kind} projected:\n    from input_relation\n{clause}    select:\n        id\n"
    )

    assert any(diagnostic.code == "PIE-P1000" for diagnostic in result.diagnostics)


@pytest.mark.parametrize(
    "source",
    [
        (
            "query q:\n    let a:\n        let b:\n            from r\n"
            "            select:\n                id\n        from b\n"
            "        select:\n            id\n    from a\n    select:\n        id\n"
        ),
        (
            "query q:\n    from d:\n        from r\n        select:\n"
            "            id\n    select:\n        id\n"
        ),
        (
            "query q:\n    query a:\n        from r\n        select:\n"
            "            id\n    from a\n    select:\n        id\n"
        ),
        "query q:\n    capture r\n    from r\n    select:\n        id\n",
        (
            "query q:\n    let a:\n        from r\n        capture r\n"
            "        select:\n            id\n    from a\n    select:\n        id\n"
        ),
        (
            "query q:\n    let a:\n        capture a, b\n        from r\n"
            "        select:\n            id\n    from a\n    select:\n        id\n"
        ),
        (
            "query q:\n    from r\n    let a:\n        from r\n"
            "        select:\n            id\n    select:\n        id\n"
        ),
    ],
    ids=[
        "nested_let",
        "inline_from_block",
        "local_query_declaration",
        "capture_in_top_level_body",
        "capture_after_let_from",
        "capture_list",
        "let_relation_after_from",
    ],
)
def test_unapproved_relation_block_spellings_are_syntax_errors(source: str) -> None:
    result = parse_source(source)

    assert any(item.code == "PIE-P1000" for item in result.diagnostics)


@pytest.mark.parametrize("kind", ["table", "query"])
def test_typed_values_body_has_rows_or_a_zero_row_header(kind: str) -> None:
    for source in (
        "query q:\n    values():\n        1\n",
        "query q:\n    values:\n        1\n",
        "query q:\n    values(id: Int):\n",
        "query q:\n    values(id: Int):\n        1,\n",
    ):
        result = parse_source(source)
        assert any(item.code == "PIE-P1000" for item in result.diagnostics)


def test_table_function_from_keeps_its_call_and_binding_apart() -> None:
    # A call needs its binding, and only FROM reads one: a JOIN reads a let.
    for body, at, message in (
        (
            "    from generate_series(1)\n",
            (2, 28),
            "Unexpected end of line; expected 'as'.",
        ),
        (
            "    from rows\n"
            "    inner join generate_series(1, 3, 1) as n on n == rows.id\n",
            (3, 31),
            "Unexpected '('.",
        ),
    ):
        refused = parse_source(f"query q:\n{body}    select:\n        n\n")
        assert [
            (d.code, (d.location.line, d.location.column), d.message)
            for d in refused.diagnostics
        ] == [("PIE-P1000", at, message)]


APPROVED_FORMS = {
    "parameters_and_lets": (
        "query orders_since(cutoff: Int, label: Text | None,):\n"
        "    let recent:\n"
        "        from orders\n"
        "        where order_day >= cutoff\n"
        "        select:\n"
        "            id\n"
        "    from orders\n"
        "    where id in recent\n"
        "    select:\n"
        "        id\n"
        '        note = coalesce(label, "none")\n'
    ),
    "flat_lets": (
        "query vip_report:\n"
        "    let vip:\n"
        "        from customers\n"
        '        where tier == "gold"\n'
        "        select:\n"
        "            id\n"
        "    let big_vip_orders:\n"
        "        from orders\n"
        "        where customer_id in vip and total > 1000\n"
        "        select:\n"
        "            id\n"
        "    from big_vip_orders\n"
        "    select:\n"
        "        id\n"
    ),
    "derived_table_let": (
        "query frequent_customers:\n"
        "    let counts:\n"
        "        from orders\n"
        "        group by:\n"
        "            customer_id\n"
        "        select:\n"
        "            customer_id\n"
        "            n = count()\n"
        "    from counts\n"
        "    where n > 10\n"
        "    select:\n"
        "        customer_id\n"
    ),
    "values_and_union": (
        "query seed:\n"
        "    values(id: Int, label: Text | None,):\n"
        '        1, "new"\n'
        "        2, None\n"
        "\n"
        "query empty_seed:\n"
        "    values(id: Int, label: Text | None)\n"
        "\n"
        "query all_codes:\n"
        "    let local_seed:\n"
        "        values(id: Int):\n"
        "            3\n"
        "    let codes:\n"
        "        union all:\n"
        "            from local_seed\n"
        "            from seed\n"
        "    from codes\n"
        "    select:\n"
        "        id\n"
    ),
    "table_function": (
        "query days:\n    from generate_series(1, 31, 1) as n\n    select:\n        n\n"
    ),
    "capture_exists_lateral": (
        "query customers_with_recent_orders:\n"
        "    let recent:\n"
        "        capture customers\n"
        "        from orders\n"
        "        where orders.customer_id == customers.id\n"
        "        select:\n"
        "            id\n"
        "    from customers\n"
        "    where exists recent\n"
        "    select:\n"
        "        id\n"
        "\n"
        "query latest_order:\n"
        "    let latest:\n"
        "        capture customers\n"
        "        from orders\n"
        "        where orders.customer_id == customers.id\n"
        "        select:\n"
        "            id\n"
        "        order by:\n"
        "            id desc\n"
        "        limit 1\n"
        "    from customers\n"
        "    let l = latest\n"
        "    left join l on True\n"
        "    select:\n"
        "        last_order = l.id\n"
    ),
    "python_style_layout": (
        "query paid_regions:\n"
        "    from orders\n"
        "    let contact = lower(trim(email))\n"
        "    let doubled = amount * 2\n"
        "    where:\n"
        '        status == "paid"\n'
        "        (region == 'EU'\n"
        "            or region == 'NA')\n"
        "    group by region, contact\n"
        "    select:\n"
        "        region, contact\n"
        "        n = count(), total = sum(\n"
        "            doubled)\n"
        "    having n >= 10\n"
        "    order by n desc, region\n"
    ),
    "self_correlation_renamed_by_let": (
        "query largest_orders:\n"
        "    let customer_orders:\n"
        "        from orders\n"
        "        select:\n"
        "            customer_id\n"
        "            total\n"
        "    let customer_top:\n"
        "        capture orders\n"
        "        from customer_orders\n"
        "        where customer_orders.customer_id == orders.customer_id\n"
        "        select:\n"
        "            top = max(total)\n"
        "    from orders\n"
        "    where total == scalar customer_top.top\n"
        "    select:\n"
        "        id\n"
    ),
}


# Python-style layout: header-line suites, comma lists, condition blocks and
# implicit line joining build the long form's AST; only spans differ.
def _query(body: str) -> str:
    return "query q:\n    from orders\n" + body


LAYOUT_EQUIVALENT_FORMS = {
    "select_header_line": (
        _query("    select id, customer_id, total = sum(amount)\n"),
        _query(
            "    select:\n"
            "        id\n"
            "        customer_id\n"
            "        total = sum(amount)\n"
        ),
    ),
    "select_comma_block_lines": (
        _query(
            "    select distinct:\n"
            "        id, customer_id\n"
            "        label = lower(trim(name)), n = f(a, b)\n"
        ),
        _query(
            "    select distinct:\n"
            "        id\n"
            "        customer_id\n"
            "        label = lower(trim(name))\n"
            "        n = f(a, b)\n"
        ),
    ),
    "list_clauses_on_header_lines": (
        _query(
            "    let contact = lower(trim(email))\n"
            "    let doubled = amount * 2\n"
            "    group by region, c.name\n"
            "    select region\n"
            "    order by region desc, total\n"
            "    limit 20\n"
        ),
        _query(
            "\n"
            "    let contact = lower(trim(email))\n"
            "    let doubled = amount * 2\n"
            "    group by:\n"
            "        region\n"
            "        c.name\n"
            "    select:\n"
            "        region\n"
            "    order by:\n"
            "        region desc\n"
            "        total\n"
            "    limit 20\n"
        ),
    ),
    "where_condition_block": (
        _query(
            "    where:\n"
            '        status == "paid"\n'
            '        "2026-01-01" <= ordered_at <= "2026-12-31"\n'
            "\n"
            "        # each line is one operand\n"
            '        email like "%@%" and coupon_code is None\n'
            '        region in ("EU", "NA")\n'
            "    select id\n"
        ),
        _query(
            '    where (status == "paid") and ("2026-01-01" <= ordered_at <= "2026-12-31") and (email like "%@%" and coupon_code is None) and (region in ("EU", "NA"))\n'
            "    select id\n"
        ),
    ),
    "single_line_where_block": (
        _query("    where:\n        a or b\n    select id\n"),
        _query("    where a or b\n    select id\n"),
    ),
    "satisfying_header_line_and_block": (
        _query(
            "    group by region\n"
            "    select region, n = count()\n"
            "    having:\n"
            "        n >= 10\n"
            "        not (n > 99 or n < 0)\n"
        ),
        _query(
            "    group by region\n"
            "    select region, n = count()\n"
            "    having (n >= 10) and (not (n > 99 or n < 0))\n"
        ),
    ),
    "joined_lines_inside_parentheses": (
        _query(
            "    where (region == 'EU'\n"
            "  # any indentation, comments and blank lines\n"
            "\n"
            "                and amount > f(1,\n"
            "    2))\n"
            "    select id, x = coalesce(\n"
            "        name,\n"
            "        'none',\n"
            "    )\n"
        ),
        _query(
            "    where (region == 'EU' and amount > f(1, 2))\n"
            "    select id, x = coalesce(name, 'none',)\n"
        ),
    ),
}


@pytest.mark.parametrize(
    "case", sorted(LAYOUT_EQUIVALENT_FORMS), ids=sorted(LAYOUT_EQUIVALENT_FORMS)
)
def test_python_style_layouts_build_the_long_form_ast(case: str) -> None:
    short, long = LAYOUT_EQUIVALENT_FORMS[case]
    short_result = parse_source(short)
    long_result = parse_source(long)
    assert short_result.diagnostics == long_result.diagnostics == ()


LAYOUT_REJECTIONS = {
    "trailing_comma": (
        _query("    select id\n    order by a, b,\n"),
        "A trailing comma does not continue a list on the next line; remove the comma.",
        4,
        18,
    ),
    "header_line_then_block": (
        _query("    select id\n        name\n"),
        "This clause already has its content on the header line after ':'; "
        "an indented block cannot follow it.",
        4,
        9,
    ),
    "condition_header_line_then_block": (
        _query("    where a\n        b\n    select id\n"),
        "A `where` condition ends with its line; write one condition per line "
        "in a `where:` block, or continue a condition inside parentheses.",
        4,
        9,
    ),
    "where_line_then_block": (
        _query("    where a\n        and b\n    select id\n"),
        "A `where` condition ends with its line; write one condition per line "
        "in a `where:` block, or continue a condition inside parentheses.",
        4,
        9,
    ),
    "window_item_on_header_line": (
        _query(
            "    let w = window(\n        order by id)\n    select n = row_number() window w\n"
        ),
        "A window item must be on its own line in a `select:` block.",
        5,
        12,
    ),
    "window_item_after_other_items": (
        _query(
            "    select:\n"
            "        id, n = row_number() window(\n"
            "            order by id)\n"
        ),
        "Unexpected 'window'; expected ',' or end of line. A window call is a "
        "whole `select:` item on a line of its own.",
        4,
        30,
    ),
    "condition_line_starts_with_and": (
        _query("    where:\n        a\n        and b\n    select id\n"),
        "A condition line cannot start with `and` or `or`; the lines of a "
        "condition block are joined with `and`, and parentheses continue one "
        "condition across lines.",
        5,
        9,
    ),
    "condition_line_starts_with_or": (
        _query("    group by a\n    select a\n    having:\n        or a\n"),
        "A condition line cannot start with `and` or `or`; the lines of a "
        "condition block are joined with `and`, and parentheses continue one "
        "condition across lines.",
        6,
        9,
    ),
    "ordinal_group_by": (
        _query("    group by region, 1\n    select region\n"),
        "Ordinal GROUP BY expressions are not supported.",
        3,
        22,
    ),
}


@pytest.mark.parametrize(
    "case", sorted(LAYOUT_REJECTIONS), ids=sorted(LAYOUT_REJECTIONS)
)
def test_python_style_layout_mistakes_have_targeted_messages(case: str) -> None:
    source, message, line, column = LAYOUT_REJECTIONS[case]
    result = parse_source(source, path="layout.pietto")
    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [("PIE-P1000", message, line, column)]


@pytest.mark.parametrize(
    ("body", "line", "column", "message"),
    (
        ("    where:\n    select id\n", 4, 5, "Expected an indented block after ':'."),
        ("    select a = b = c\n", 3, 18, "Unexpected '='."),
        ("    select:\n", 3, 12, "Expected an indented block after ':'."),
        ("    select id\n    order by a,, b\n", 4, 16, "Unexpected ','."),
        (
            "    select id\n    order by ,\n",
            4,
            14,
            "Unexpected ','. A clause lists its items on its header line, or in "
            "an indented block after ':'.",
        ),
    ),
)
def test_malformed_python_style_layouts_stay_syntax_errors(
    body: str, line: int, column: int, message: str
) -> None:
    result = parse_source(_query(body))
    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", line, column, message)]
