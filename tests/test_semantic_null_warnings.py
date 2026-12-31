"""PIE-S2383 and PIE-S2384: warnings at tests that SQL's None
handling turns against a Python reading, and the null-tolerant or never-None
tests that stay silent."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_cli_public import project, run
from _pietto_semantic_expressions import (
    Diagnostic,
    diagnostics,
    project_diagnostics,
)
from _pietto_semantic_joins import left_join_warning

_SHAPES = """shape Order:
    id: Int
    customer_id: Int
    status: Text
    note: Text | None
    amount: Int
    order_key = unique(id)

shape Customer:
    id: Int
    status: Text | None
    region_id: Int | None
    credit: Int | None
    customer_key = unique(id)

shape Region:
    id: Int
    name: Text
    owner_id: Int
    region_key = unique(id)

source orders: Order = postgres.table("shop.orders")
source customers: Customer = postgres.table("shop.customers")
source regions: Region = postgres.table("shop.regions")

relationship CustomerRegion(customer: Customer, region: Region):
    customer.region_id == region.id

def is_open(s: Text | None) -> Bool | None:
    return s not in ("closed", "banned")
"""


def _not_in(*names: str) -> str:
    which = " or ".join(f"`{name}`" for name in names)
    keep = " or ".join(f"{name} is None" for name in names)
    drop = " and ".join(f"{name} is not None" for name in names)
    return (
        f"`not in` is never True when {which} is None: SQL compares None as "
        "unknown, unlike Python, where `None not in (...)` is True; write "
        f"`... or {keep}` to accept None, or `{drop} and ...` to reject it"
    )


def _query(name: str, body: str) -> str:
    return f"query {name}:\n{body}"


_LEFT_O = (
    "    from customers\n"
    "    let o = orders\n"
    "    left join o on o.customer_id == customers.id\n"
)


def _located(source: str, diagnostics: tuple[Diagnostic, ...]) -> list[tuple]:
    """Each diagnostic as its code, the source text it spans and its message."""

    lines = source.splitlines()
    found = []
    for item in diagnostics:
        location = item.location
        assert location.end_line == location.line
        assert location.line is not None and location.column is not None
        assert location.end_column is not None
        text = lines[location.line - 1][location.column - 1 : location.end_column - 1]
        found.append((item.code, item.severity, text, item.message))
    return found


def _check(body: str, mode: str | None = None) -> list[tuple]:
    """The diagnostics of a file of `body`; a project of it gives them too, in source order."""
    source = _SHAPES + body
    options = () if mode is None else ("--check-mode", mode)
    found = diagnostics(source, *options)
    assert project_diagnostics(source) == tuple(
        sorted(found, key=lambda item: item.location[:2])
    )
    return _located(source, found)


@pytest.mark.parametrize("mode", [None, "loose", "checked", "strict"])
def test_a_where_test_on_the_null_extended_side_warns_in_every_check_mode(
    mode: str | None,
) -> None:
    body = _query(
        "paid",
        _LEFT_O
        + '    where o.status == "paid"\n    select customer_id = customers.id\n',
    )

    assert _check(body, mode) == [
        ("PIE-S2383", "warning", 'o.status == "paid"', left_join_warning("o.status"))
    ]


def test_each_left_join_target_is_reported_once_at_its_first_rejecting_test() -> None:
    body = _query(
        "tests",
        "    from customers\n"
        "    let r = regions\n"
        "    left join r on CustomerRegion(customers, r)\n"
        "    let o = orders\n"
        "    left join o on o.customer_id == customers.id\n"
        "    where customers.id > 3 and r.name == o.status and -o.amount * 2 > 1 "
        "and 1 <= r.id <= 9 and 1 < o.amount < 9 and o.id in (1, 2)\n"
        "    select customer_id = customers.id\n",
    )

    assert _check(body) == [
        ("PIE-S2383", "warning", "r.name == o.status", left_join_warning("r.name")),
        ("PIE-S2383", "warning", "r.name == o.status", left_join_warning("o.status")),
    ]


def test_a_self_join_warns_for_the_input_that_a_test_reads() -> None:
    joined = (
        "    from orders\n"
        "    let other = orders\n"
        "    left join other on other.id == orders.customer_id\n"
        "    where {}.amount > 0\n"
        "    select id = orders.id\n"
    )

    assert _check(_query("kept", joined.format("orders"))) == []
    assert _check(_query("dropped", joined.format("other"))) == [
        (
            "PIE-S2383",
            "warning",
            "other.amount > 0",
            left_join_warning("other.amount"),
        )
    ]


def test_an_any_filter_beside_the_test_does_not_silence_it() -> None:
    body = _query(
        "both",
        _LEFT_O + "    where any(x.customer_id == o.customer_id for x in orders) and "
        "o.amount > 1\n    select customer_id = customers.id\n",
    )

    assert _check(body) == [
        ("PIE-S2383", "warning", "o.amount > 1", left_join_warning("o.amount"))
    ]


def test_project_left_join_warnings_match_the_file_in_source_order(
    tmp_path: Path,
) -> None:
    source = (
        _SHAPES
        + _query(
            "z_first",
            _LEFT_O
            + "    where customers.id > 3 and -o.amount * 2 > 1 and o.id < 5\n"
            + "    select customer_id = customers.id\n",
        )
        + _query(
            "a_second",
            "    from customers\n"
            "    left join orders on orders.customer_id == customers.id\n"
            "    where orders.id in (1, 2)\n"
            "    select customer_id = customers.id\n",
        )
        + _query(
            "relationship_filter",
            "    from customers\n"
            "    let r = regions\n"
            "    left join r on True\n"
            "    where CustomerRegion(customers, r)\n"
            "    select customer_id = customers.id\n",
        )
    )
    root = project(tmp_path, {"main.pietto": source})
    single = run("check", "main.pietto", "--format", "json", cwd=root)
    assert single.codes == ["PIE-S2383"] * 3
    expected = [dict(d, related_locations=[]) for d in single.json["diagnostics"]]
    assert [d["message"] for d in expected] == [
        left_join_warning("o.amount"),
        left_join_warning("orders.id"),
        left_join_warning("r.id"),
    ]
    for command in ("check", "explain"):
        result = run(command, "--project", root, "--format", "json")
        assert result.code == 0 and result.json["ok"] and not result.err
        assert result.json["diagnostics"] == expected
    checked = run("check", "--project", root)
    assert checked.code == 0 and checked.err.count(b"PIE-S2383") == 3


def test_project_left_join_warning_requires_a_rejecting_where(
    tmp_path: Path,
) -> None:
    source = (
        _SHAPES
        + "".join(
            _query(name, head + "    select customer_id = customers.id\n")
            for name, head in (
                ("is_missing", _LEFT_O + "    where o.id is None\n"),
                ("present", _LEFT_O + "    where o.id is not None\n"),
                ("via_let", _LEFT_O + "    let v = o.amount\n    where v > 1\n"),
                ("either", _LEFT_O + "    where o.id > 0 or o.id is None\n"),
                ("fallback", _LEFT_O + "    where coalesce(o.amount, 0) > 1\n"),
                ("constant", _LEFT_O + "    where o.amount not in ()\n"),
                ("in_on", _LEFT_O.rstrip() + " and o.id > 0\n"),
                (
                    "matched",
                    _LEFT_O.replace("left join", "inner join") + "    where o.id > 0\n",
                ),
            )
        )
        + _query(
            "left_of_self_join",
            "    from orders\n"
            "    let other = orders\n"
            "    left join other on orders.id == other.id\n"
            "    where orders.amount > 0\n"
            "    select id = orders.id\n",
        )
    )
    root = project(tmp_path, {"main.pietto": source})
    result = run("check", "--project", root, "--format", "json")
    assert (result.code, result.codes) == (0, [])


def test_project_left_join_warning_skips_the_erroneous_test(tmp_path: Path) -> None:
    broken = _SHAPES + _query(
        "broken",
        _LEFT_O + "    where o.note == None\n    select id = customers.id\n",
    )
    good = (
        _SHAPES
        + _query("warn", _LEFT_O + "    where o.id > 0\n    select id = customers.id\n")
        + _query("untyped", "    from customers\n    select f = None + None\n")
    )
    root = project(tmp_path, {"main.pietto": broken, "good.pietto": good})
    result = run("check", "--project", root, "--format", "json")
    assert result.code == 1
    assert [(d["code"], d["location"]["path"]) for d in result.json["diagnostics"]] == [
        ("PIE-S2383", "good.pietto"),
        ("PIE-S2385", "good.pietto"),
        ("PIE-S2105", "main.pietto"),
    ]


@pytest.mark.parametrize(
    "where",
    [
        "o.id is None",
        'o.status == "paid" or o.id is None',
        'coalesce(o.status, "none") != "cancelled"',
        "customers.id > 3",
        "not any(x.customer_id == o.customer_id for x in orders)",
        "is_open(o.note) or o.note is None",
    ],
)
def test_a_null_tolerant_or_preserved_side_where_test_is_silent(where: str) -> None:
    body = _query(
        "kept", _LEFT_O + f"    where {where}\n    select customer_id = customers.id\n"
    )

    assert _check(body) == []


def test_tests_outside_where_and_after_inner_joins_are_silent() -> None:
    body = (
        _query(
            "inner_target",
            "    from customers\n"
            "    let o = orders\n"
            "    inner join o on o.customer_id == customers.id\n"
            '    where o.status == "paid"\n'
            "    select customer_id = customers.id\n",
        )
        + _query(
            "test_in_on",
            "    from customers\n"
            "    let o = orders\n"
            '    left join o on o.customer_id == customers.id and o.status == "paid"\n'
            "    select customer_id = customers.id\n",
        )
        + _query(
            "later_inner_match",
            "    from customers\n"
            "    let r = regions\n"
            "    left join r on CustomerRegion(customers, r)\n"
            "    let o = orders\n"
            "    inner join o on o.customer_id == r.owner_id\n"
            '    where r.name == "north"\n'
            "    select customer_id = customers.id\n",
        )
    )

    assert _check(body) == []


def test_not_in_over_a_value_declared_none_able_warns_in_each_clause() -> None:
    body = (
        _query(
            "where_field",
            '    from customers\n    where status not in ("closed", "banned")\n'
            "    select id\n",
        )
        + _query(
            "select_let_and_arithmetic",
            "    from customers\n"
            "    let s = status\n"
            "    where region_id + 1 not in (3, 4)\n"
            "    select:\n"
            "        id\n"
            '        open = s not in ("closed",)\n'
            "        low = region_id - credit not in (1,)\n",
        )
        + _query(
            "inside_any",
            "    from customers\n"
            "    where any(o.customer_id == customers.id and "
            'o.note not in ("x",) for o in orders)\n'
            "    select id\n",
        )
        + _query(
            "in_on",
            "    from customers\n"
            "    let o = orders\n"
            '    left join o on o.customer_id == customers.id and o.note not in ("x",)\n'
            "    select customer_id = customers.id\n",
        )
        + _query(
            "def_call",
            "    from customers\n    where is_open(status)\n    select id\n",
        )
    )

    assert _check(body) == [
        (
            "PIE-S2384",
            "warning",
            'status not in ("closed", "banned")',
            _not_in("status"),
        ),
        (
            "PIE-S2384",
            "warning",
            "region_id + 1 not in (3, 4)",
            _not_in("region_id"),
        ),
        ("PIE-S2384", "warning", 's not in ("closed",)', _not_in("s")),
        (
            "PIE-S2384",
            "warning",
            "region_id - credit not in (1,)",
            _not_in("region_id", "credit"),
        ),
        ("PIE-S2384", "warning", 'o.note not in ("x",)', _not_in("o.note")),
        ("PIE-S2384", "warning", 'o.note not in ("x",)', _not_in("o.note")),
        ("PIE-S2384", "warning", "is_open(status)", _not_in("status")),
    ]


def test_a_not_in_where_test_on_the_null_extended_side_gets_both_warnings() -> None:
    body = _query(
        "both",
        _LEFT_O
        + '    where o.note not in ("x",)\n    select customer_id = customers.id\n',
    )

    assert _check(body) == [
        ("PIE-S2383", "warning", 'o.note not in ("x",)', left_join_warning("o.note")),
        ("PIE-S2384", "warning", 'o.note not in ("x",)', _not_in("o.note")),
    ]


@pytest.mark.parametrize(
    ("where", "expected"),
    [
        ('status not in ("closed",) or status is None', []),
        ('status is not None and status not in ("closed",)', []),
        ('customers.status not in ("closed",) or status is None', []),
        ('coalesce(status, "") not in ("closed",)', []),
        ('lower(status) not in ("closed",)', []),
        ('status in ("open",)', []),
        ("id not in (1, 2)", []),
        (
            'status not in ("closed", None)',
            [
                (
                    "PIE-S2107",
                    "warning",
                    'status not in ("closed", None)',
                    "A `None` option makes `not in` never true: SQL tests "
                    "`x != None`, which is never true; write "
                    '`x != "a" and x is not None`',
                )
            ],
        ),
    ],
)
def test_a_not_in_that_says_what_none_does_or_cannot_meet_none_has_no_nullable_warning(
    where: str, expected: list[tuple]
) -> None:
    body = _query("kept", f"    from customers\n    where {where}\n    select id\n")

    assert _check(body) == expected


@pytest.mark.parametrize("pair", ["max(credit, 2)", "min(2, credit)"])
def test_a_larger_of_two_values_beside_a_not_in_says_nothing_of_none(pair: str) -> None:
    """No author wrote the test of None in the conditional that such a call means."""
    test = "credit not in (3, 5)"
    body = _query(
        "pair", f"    from customers\n    where {test} and {pair} > 1\n    select id\n"
    )

    assert _check(body) == [("PIE-S2384", "warning", test, _not_in("credit"))]


@pytest.mark.parametrize(
    ("body", "pair", "warned"),
    [
        ("select x = id, y = credit", "max(x, y)", True),
        ("select x = id + 1, y = credit + 1", "min(x, y)", True),
        # The author's own tests count, of the output and of the field behind it.
        ("select x = id, y = credit", "(max(x, 2) if y is not None else 0)", False),
        ("where credit is not None\n    select y = credit + 1", "max(y, id)", False),
    ],
)
def test_a_larger_of_two_outputs_in_a_check_says_nothing_of_none(
    body: str, pair: str, warned: bool
) -> None:
    """The condition has the value of each output, which stands in the `select`."""
    test = "y not in (3, 5)"
    check = f"check pair:\n    from customers\n    {body}\n    ensure {test} and {pair} > 1\n"

    found = [("PIE-S2384", "warning", test, _not_in("credit"))]
    assert _check(check) == (found if warned else [])


def test_a_where_is_not_none_conjunct_silences_not_in_in_every_clause() -> None:
    body = (
        _query(
            "select_item",
            "    from customers\n"
            "    where status is not None\n"
            '    select open = status not in ("closed",)\n',
        )
        + _query(
            "order_key",
            "    from customers\n"
            "    where region_id is not None and id > 1\n"
            "    select id\n"
            "    order by region_id not in (1,)\n",
        )
        + _query(
            "join_select",
            "    from customers\n"
            "    let o = orders\n"
            "    inner join o on o.customer_id == customers.id\n"
            "    where customers.region_id is not None\n"
            "    select flag = customers.region_id not in (1,)\n",
        )
        + _query(
            "let_guard",
            "    from customers\n"
            "    let ok = status is not None\n"
            '    where ok and status not in ("closed",)\n'
            "    select id\n",
        )
        + _query(
            "let_alias",
            "    from customers\n"
            "    let s = status\n"
            '    where s is not None and s not in ("closed",)\n'
            '    select open = status not in ("closed",)\n',
        )
    )

    assert _check(body) == []


@pytest.mark.parametrize(
    "where",
    ["status is not None or id > 1", "status is None", "region_id is not None"],
)
def test_a_where_that_keeps_none_rows_does_not_silence_not_in_elsewhere(
    where: str,
) -> None:
    body = _query(
        "kept",
        f'    from customers\n    where {where}\n    select open = status not in ("closed",)\n',
    )

    assert _check(body) == [
        ("PIE-S2384", "warning", 'status not in ("closed",)', _not_in("status"))
    ]


def test_a_test_that_already_has_an_error_gets_no_null_warning() -> None:
    body = _query(
        "broken",
        _LEFT_O + "    where o.note == None\n    select customer_id = customers.id\n",
    )

    assert [item[:3] for item in _check(body)] == [
        ("PIE-S2105", "error", "o.note == None")
    ]


def test_not_in_over_a_field_only_a_join_fills_with_none_is_silent() -> None:
    body = _query(
        "matched_status",
        _LEFT_O
        + "    select:\n"
        + "        customer_id = customers.id\n"
        + '        open = o.status not in ("closed",)\n',
    )

    assert _check(body) == []


def test_not_in_over_a_field_of_unknown_nullability_is_silent() -> None:
    source = (
        'source raw = postgres.table("raw")\n'
        "query q:\n"
        "    from raw\n"
        '    where status not in ("closed",)\n'
        "    select id\n"
    )
    codes = {item.code for item in diagnostics(source)}

    assert not codes & {"PIE-S2383", "PIE-S2384"}


@pytest.mark.parametrize(
    "body",
    [
        _query(
            "constant",
            "    from customers\n"
            "    where credit not in ()\n"
            "    select:\n"
            "        id\n"
            "        kept = credit not in ()\n"
            "        dropped = credit in ()\n",
        ),
        _query(
            "constant_after_left_join",
            _LEFT_O
            + "    where o.amount not in () and customers.credit not in ()\n"
            + "    select customer_id = customers.id\n",
        ),
        _query(
            "nothing_after_left_join",
            _LEFT_O
            + "    where o.amount in ()\n    select customer_id = customers.id\n",
        ),
    ],
)
def test_an_empty_in_list_is_a_constant_and_gets_no_null_warning(body: str) -> None:
    # `not in ()` is True and `in ()` False whatever the value is, so the
    # value's None never decides the test.
    assert _check(body) == []


def test_a_where_test_of_an_asof_left_join_target_names_the_asof_remedies(
    tmp_path: Path,
) -> None:
    from _pietto_semantic_join_asof import KEY, TIME, asof_query

    source = asof_query(
        f"asof left join price on {KEY} and {TIME}",
        after="    where price.amount_cents > 3\n",
    )
    root = project(tmp_path, {"main.pietto": source})
    checked = run("check", "--project", root, "--format", "json")
    assert (checked.code, checked.codes) == (0, ["PIE-S2383"])
    assert project_diagnostics(source) == diagnostics(source)
    assert [
        (item.code, item.severity, item.message) for item in diagnostics(source)
    ] == [
        (
            "PIE-S2383",
            "warning",
            "`price.amount_cents` is None where `asof left join price` finds no "
            "match, so this WHERE test is never True on those rows and drops "
            "them, as `asof inner join price` would; to keep them, write "
            "`x = price.amount_cents if <test> else None` in select, or write "
            "`asof inner join price` if only matched rows are wanted",
        )
    ]
