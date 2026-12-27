from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_semantic_public import Checked, checked, output_types
from pietto import cli

SOURCE_PREFIX = (
    "shape Order:\n"
    "    price: Decimal\n"
    "    amount: Int\n"
    "    score: Float\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    "expression_source",
    [
        "price + price",
        "price - price",
    ],
)
def test_decimal_add_subtract_computed_projection_schema_is_locked(
    expression_source: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {expression_source}\n"
    )

    assert result.diagnostics == ()
    assert output_types(result.source) == {"value": ("Decimal", "non_null")}


def test_decimal_arithmetic_inside_decimal_comparison_shape_is_locked() -> None:
    result = checked(
        SOURCE_PREFIX + "table filtered:\n"
        "    from orders\n"
        "    where price - price == price - price\n"
        "    select:\n"
        "        price\n"
    )

    # The where clause's Decimal arithmetic and Bool comparison are accepted.
    assert result.diagnostics == ()
    assert output_types(result.source) == {"price": ("Decimal", "non_null")}


_DECIMAL_FLOAT = (
    "a Decimal does not mix with a Float in `+`, `-` or `*`, here {} and {}"
)


@pytest.mark.parametrize(
    ("expression_source", "operator", "rule", "way"),
    [
        (
            "score + price",
            "+",
            _DECIMAL_FLOAT.format("Float", "Decimal"),
            "write score + Float(price)",
        ),
        (
            "price + score",
            "+",
            _DECIMAL_FLOAT.format("Decimal", "Float"),
            "write Float(price) + score",
        ),
        # `--price` would have the warning PIE-P1009.
        (
            "-(-price) * score",
            "*",
            _DECIMAL_FLOAT.format("Decimal", "Float"),
            "write Float(-(-price)) * score",
        ),
    ],
)
def test_invalid_decimal_arithmetic_forms_reuse_s2105(
    expression_source: str,
    operator: str,
    rule: str,
    way: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {expression_source}\n"
    )

    # A Decimal is a number: the message names its rule and the way, the suggestion.
    assert [(d.code, d.message, d.suggestion) for d in result.diagnostics] == [
        ("PIE-S2105", f"Invalid operands for operator {operator}: {rule}; {way}", way)
    ]


def test_decimal_sign_rewrite_named_by_s2105_is_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        "        negated = 0 - price\n"
        "        plain = price\n"
    )

    assert result.diagnostics == ()
    assert output_types(result.source) == {
        "negated": ("Decimal", "non_null"),
        "plain": ("Decimal", "non_null"),
    }


def test_decimal_rule_reaches_json_suggestion_in_file_and_project(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(
        "type Money = Decimal(12, 2)\n"
        "shape Order:\n    money: Money\n    score: Float\n"
        'source orders: Order = postgres.table("orders")\n'
        "table projected:\n    from orders\n    select:\n"
        "        doubled = money * 2\n        mixed = score - money\n"
        "        negated = -money\n        kept = +money\n",
        encoding="utf-8",
    )
    rules = [("-", 10, _DECIMAL_FLOAT.format("Float", "Decimal"))]

    for argv in (
        ["check", str(tmp_path / "main.pietto")],
        ["check", "--project", str(tmp_path)],
    ):
        assert cli.main([*argv, "--format", "json"]) == 1
        diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
        # The alias expands to Decimal, and the JSON suggestion carries the way.
        assert [
            (d["code"], d["location"]["line"], d["message"], d["suggestion"])
            for d in diagnostics
        ] == [
            (
                "PIE-S2105",
                line,
                f"Invalid operands for operator {op}: {rule}; "
                f"write score {op} Float(money)",
                f"write score {op} Float(money)",
            )
            for op, line, rule in rules
        ]


def test_unknown_decimal_operand_suppresses_s2105_cascade() -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        "        value = missing + price\n"
    )

    assert _errors(result) == [("PIE-S2102", "Unknown field: missing")]
    assert "PIE-S2105" not in [diagnostic.code for diagnostic in result.diagnostics]


DECLARED = SOURCE_PREFIX.replace("Decimal", "Decimal(12, 2)")


@pytest.mark.parametrize(
    "value",
    [
        "price / price",
        "price / amount",
        "amount / price",
        "price % price",
        "price % amount",
        "round(price / price, 2)",
        'round(price, 1, "half_even")',
    ],
)
def test_decimal_division_and_remainder_are_decimals(value: str) -> None:
    result = checked(
        DECLARED + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {value}\n"
    )

    assert result.diagnostics == ()
    assert output_types(result.source)["value"][0] == "Decimal"


def test_a_decimal_does_not_divide_by_a_float() -> None:
    for value in ("price / score", "score / price", "price % score"):
        result = checked(
            DECLARED + "table projected:\n"
            "    from orders\n"
            "    select:\n"
            f"        value = {value}\n"
        )
        assert [code for code, _ in _errors(result)] == ["PIE-S2105"], value


@pytest.mark.parametrize(
    ("value", "words"),
    [
        (
            'round(price, 2, "nearest")',
            (
                "half_away_from_zero",
                "half_even",
                "toward_zero",
                "away_from_zero",
                "floor",
                "ceiling",
            ),
        ),
        ('round(price, 2, "half_up")', ("half_away_from_zero",)),
        ("round(price, 2, status)", ("half_away_from_zero",)),
        ('round(score, 2, "floor")', ()),
    ],
)
def test_a_rounding_mode_is_one_of_six_static_names(
    value: str, words: tuple[str, ...]
) -> None:
    result = checked(
        DECLARED + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {value}\n"
    )

    found = [item for item in result.diagnostics if item.code == "PIE-S2104"]
    assert len(found) == 1
    text = f"{found[0].message} {found[0].suggestion}"
    assert "expected 1 or 2" not in text
    for word in words:
        assert word in text


@pytest.mark.parametrize(
    ("lets", "value", "message"),
    [
        (
            "    let q = price / price\n",
            "round(q, 2)",
            "`q` holds a quotient or an average that is rounded already, at 12 decimal "
            "places, so this `round` rounds it twice; round once where it is computed, "
            "such as `q = round(a / b, 2)`",
        ),
        (
            "    let q = price / price\n    let n = 2\n",
            "round(q, n)",
            "`q` holds a quotient or an average that is rounded already, at 12 decimal "
            "places, so this `round` rounds it twice; round once where it is computed, "
            "such as `q = round(a / b, 2)`",
        ),
        (
            "",
            "round(price / price + price / amount, 2)",
            "this value holds a quotient or an average that is rounded before `round` "
            "reads it, so it is rounded twice; round one quotient, such as "
            "`round(100 * part / whole, 2)`",
        ),
        # One quotient, which only the name in it rounds a second time.
        *(
            (
                "    let share = price / 3\n",
                value,
                "`share` holds a quotient or an average that is rounded already, at 12 "
                "decimal places, so this `round` rounds it twice; divide once, by reading "
                "what `share` is computed from, such as `round(a / (b * c), 1)`",
            )
            for value in (
                "round(100 * share / amount, 1)",
                "round(price / 7 + share, 1)",
                "round(price / coalesce(share, 1), 1)",
            )
        ),
        # The window is a column of the query below, whose name the source does not have.
        (
            "",
            "round(avg(price) window(partition by amount), 2)",
            "this value holds a quotient or an average that is rounded before `round` "
            "reads it, so it is rounded twice; round one quotient, such as "
            "`round(100 * part / whole, 2)`",
        ),
        *(
            (
                "    let k = 2.0 / 3\n",
                value,
                "this value holds a quotient or an average that is rounded before "
                "`round` reads it, so it is rounded twice; round one quotient, such as "
                "`round(100 * part / whole, 2)`",
            )
            for value in (
                "round(price / 3 + 1.0 / 3, 2)",
                "round(k * price / 7, 2)",
                "round(coalesce(price, k), 2)",
                "round(price if amount > 1 else k, 2)",
            )
        ),
    ],
)
def test_a_second_rounding_of_a_quotient_is_a_warning(
    lets: str, value: str, message: str
) -> None:
    result = checked(
        DECLARED + "table projected:\n"
        f"    from orders\n{lets}"
        "    select:\n"
        f"        value = {value}\n"
    )

    assert [
        (item.code, item.severity, item.message) for item in result.diagnostics
    ] == [("PIE-S2115", "warning", message)]


def test_only_a_decimal_quotient_of_aliased_measures_rounds_twice() -> None:
    result = checked(
        DECLARED
        + """model orders:
    n = count()
    n2 = n
    highest = max(price)
    p = highest

query q:
    from orders
    group by status
    select:
        once = round(max(price) / 12 * (total(n2) / n2), 2)
        twice = round(max(price) / 12 * (total(p) / p), 2)
"""
    )
    assert [
        (item.code, item.located.line)
        for item in result.diagnostics
        if item.severity == "error" or item.code == "PIE-S2115"
    ] == [("PIE-S2115", len(result.source.splitlines()))]


_BARE = (
    "`{}` of a `Decimal` that declares no digits can differ between targets; declare "
    "`Decimal(p, s)` to get one answer on every target"
)


# The present value of eight yearly payments of 1.0 at 5 percent.
_ANNUITY = " + ".join("1.0" + " / 1.05" * year for year in range(1, 9))


def test_a_constant_quotient_that_round_reads_once_is_no_second_rounding() -> None:
    result = checked(
        DECLARED + "table projected:\n    from orders\n    let k = 2.0 / 3\n"
        "    let doubled = k * 2\n    select:\n"
        "        a = round(k * price, 2)\n        b = round(doubled * price, 2)\n"
        '        c = round(k, 6, "floor")\n'
        "        d = round(price / 3 + 1.0 / 2, 6)\n"
        "        e = round(price * (1.0 / 3 + 2.0 / 7), 2)\n"
        f"        f = round(price * ({_ANNUITY}), 2)\n"
        "        g = round(price * (1 / (3.141592653589793 / 180)), 2)\n"
        "        h = round(price * (180 / 3.141592653589793 * 60), 2)\n"
        "        i = round(-price * price * (180 / 3.141592653589793), 2)\n"
    )

    assert result.diagnostics == ()


def test_a_wide_constant_quotient_beside_another_value_is_rounded_first() -> None:
    """The type of 180 / 3.141592653589793 counts 18 digits before the point. It divides a
    product, and what a `sum` adds up is taken as it is."""
    result = checked(
        DECLARED + "table projected:\n    from orders\n"
        "    let degree = 180 / 3.141592653589793\n    group by price\n    select:\n"
        "        price\n        a = round(sum(amount) * price * degree, 2)\n"
        "        b = round(sum(price * degree), 2)\n"
        "        c = round(avg(price) * degree, 2)\n"
        "        d = round(price / 3 * degree, 2)\n"
        "        e = round(price * degree + 1, 2)\n"
        "        f = round(price * (1.0 / 2.718281828459045 / 0.3048), 2)\n"
        "        g = round(round(price / 3 * degree, 20) * price, 2)\n"
    )

    assert [item.code for item in result.diagnostics] == ["PIE-S2115"] * 5
    lines = [item.location.line for item in result.diagnostics if item.location]
    assert [line - lines[0] for line in lines] == [0, 1, 2, 3, 4]


def test_a_wide_constant_quotient_in_a_def_divides_what_a_call_passes() -> None:
    """The body is a product, so neither its `round` nor a call with a product has a warning."""
    result = checked(
        "def degrees(x: Decimal(24, 12) | None) -> Decimal | None:\n"
        "    return round(x * (180 / 3.141592653589793), 2)\n\n"
        + DECLARED
        + "table projected:\n    from orders\n    select:\n"
        "        a = degrees(price)\n        b = degrees(price / 3)\n"
    )

    assert result.diagnostics == ()


def test_a_def_body_rounds_its_constants_as_a_call_does() -> None:
    """One exact quotient beside a parameter is rounded once, and a wide one beside a sum first."""
    result = checked(
        "def shifted(x: Decimal(12, 2) | None) -> Decimal | None:\n"
        "    return round(x * (180 / 3.141592653589793) + 1, 2)\n\n"
        "def discounted(x: Decimal(12, 2) | None) -> Decimal | None:\n"
        "    return round(x * (1.0 / 1.05 / 1.05), 2)\n\n"
        + DECLARED
        + "table projected:\n    from orders\n    select:\n"
        "        a = shifted(price)\n        b = discounted(price)\n"
    )

    assert [
        (item.code, item.location.line) for item in result.diagnostics if item.location
    ] == [("PIE-S2115", 2)]


def test_a_long_fraction_that_a_round_does_not_read_is_no_second_rounding() -> None:
    """A condition only compares it, and a `round` within the value that keeps fewer places than
    it reads has its own warning."""
    result = checked(
        DECLARED + "table projected:\n    from orders\n"
        f"    let k = 1.0{' / 1.05' * 23}\n    select:\n"
        "        a = round(price * 0.5 if price > k else price, 2)\n"
        "        b = round(price * 0.5 if price + k > 1 else price, 2)\n"
        "        c = round(round(price * k, 4) * price, 2)\n"
        "        d = round(price * k if price > 1 else price, 2)\n"
        "        e = round(round(price * k, 20), 2)\n"
        "        f = round(coalesce(round(price * k, 14), 0.5) * price, 2)\n"
        "        g = round(round(price * k, 13), 20)\n"
    )

    assert [item.code for item in result.diagnostics] == ["PIE-S2115"] * 5
    lines = [item.location.line for item in result.diagnostics if item.location]
    assert [line - lines[0] for line in lines] == [0, 1, 2, 3, 4]


def test_a_constant_fraction_too_long_for_round_is_a_second_rounding() -> None:
    divisors = (1009, 1013, 1019, 1021, 1031, 1033, 1039, 1049, 1051, 1061, 1063, 1069)
    share = " + ".join(f"1.0 / {divisor}" for divisor in divisors * 2)
    share += " + " + " + ".join(f"1.0 / {divisor + 2000}" for divisor in divisors)
    result = checked(
        DECLARED + "table projected:\n    from orders\n    select:\n"
        f"        a = round(price * ({share}), 2)\n"
        f"        b = round(price / 3 * ({share}), 2)\n"
        f"        c = price * ({share})\n"
    )

    assert [item.code for item in result.diagnostics] == ["PIE-S2115", "PIE-S2115"]


@pytest.mark.parametrize(
    ("value", "operations"),
    [
        ("price", ()),
        ("price + price * 2 - 1", ()),
        ("price % 2", ()),
        ("coalesce(price, 0)", ()),
        ("sum(price)", ()),
        ("max(price)", ()),
        ("price / price", ("/",)),
        ("1 / price + 1", ("/",)),
        ("price / amount * 2", ("/",)),
        ("coalesce(-(amount / price), 0)", ("/",)),
        ("price / amount if amount > 1 else 0", ("/",)),
        ("sum(price) / count()", ("/",)),
        ("max(price / amount, price)", ("/",)),
        ("avg(price)", ("avg",)),
        ("avg(price) / 2", ("/", "avg")),
        ("half(price)", ("/",)),
    ],
)
@pytest.mark.parametrize("form", ["{}", "round({}, 2)"])
def test_each_quotient_and_average_of_a_bare_decimal_is_reported(
    value: str, operations: tuple[str, ...], form: str
) -> None:
    """`round(x, n)` needs no digits of its value; the quotient in it is the target's own, and
    one inside a call or a conditional or beside another one is rounded before it."""
    result = checked(
        SOURCE_PREFIX
        + "def half(value: Decimal) -> Decimal | None:\n    return value / 2\n"
        + f"table projected:\n    from orders\n    select value = {form.format(value)}\n"
    )

    twice = form != "{}" and value.startswith(
        ("coalesce(-", "price / amount if", "max(price /", "avg(price) /")
    )
    reported = sorted(
        (item.code, item.severity, item.message) for item in result.diagnostics
    )
    assert reported[: len(operations)] == [
        ("PIE-S2114", "warning", _BARE.format(name)) for name in operations
    ]
    assert [code for code, *_ in reported[len(operations) :]] == ["PIE-S2115"] * twice
    assert output_types(result.source)["value"][0] == "Decimal"


def test_a_quotient_of_a_bare_decimal_is_reported_where_it_is_written() -> None:
    """Once for a `let` and a column, whatever reads them, and never for declared digits."""
    result = checked(
        SOURCE_PREFIX.replace(
            "    amount: Int\n", "    amount: Int\n    exact: Decimal(12, 2)\n"
        )
        + """def half(value: Decimal | None) -> Decimal | None:
    return value / 2
table shares:
    from orders
    let q = price / amount
    select:
        share = q
        twice = round(q, 2) + round(q, 3)
        known = exact / amount
        halved = half(exact)
table read:
    from shares
    select:
        value = round(share, 2)
        third = half(share)
"""
    )

    lines = result.source.splitlines()
    assert [
        (item.code, lines[item.location.line - 1].strip())
        for item in result.diagnostics
        if item.location
    ] == [
        ("PIE-S2114", "let q = price / amount"),
        ("PIE-S2115", "twice = round(q, 2) + round(q, 3)"),
        ("PIE-S2115", "twice = round(q, 2) + round(q, 3)"),
        ("PIE-S2115", "value = round(share, 2)"),
        ("PIE-S2114", "third = half(share)"),
    ]


def test_a_rounding_mode_over_a_bare_decimal_needs_its_digits() -> None:
    values = ("price", "price / amount", "avg(price)")
    for value in values:
        result = checked(
            SOURCE_PREFIX + "table projected:\n    from orders\n"
            f'    select value = round({value}, 2, "floor")\n'
        )

        assert _errors(result) == [
            (
                "PIE-S2104",
                "Invalid arguments for function round: a bare Decimal has no digits to "
                "round exactly; declare its field as Decimal(p, s)",
            )
        ]


@pytest.mark.parametrize(
    "body",
    [
        "    select value = round(fine * fine / price, 2)\n",
        "    let p = fine * fine\n    select value = round(p / price, 2)\n",
        "    let p = fine * fine\n    select value = round(coalesce(p, 0), 2)\n",
        "    select value = round(avg(fine * fine), 2)\n",
    ],
)
def test_a_refused_decimal_scale_is_the_only_error(body: str) -> None:
    """A value that is refused for its decimal places is no bare Decimal."""
    source = DECLARED.replace(
        "    amount: Int\n", "    amount: Int\n    fine: Decimal(38, 35)\n"
    )
    result = checked(f"{source}table projected:\n    from orders\n{body}")

    assert [code for code, _ in _errors(result)] == ["PIE-S2116"]


@pytest.mark.parametrize(
    ("call", "scale", "places", "at", "ways"),
    [
        ("median(fine)", 38, 39, None, ["Float", "round"]),
        ("quantile(fine, 0.95)", 37, 39, "0.95", ["fewer", "Float", "round"]),
        ("quantile(fine, 0.95)", 38, 40, "0.95", ["Float", "round"]),
        (f"quantile(fine, 0.{'1' * 39})", 2, 41, "0.1", ["fewer", "Float"]),
    ],
)
def test_a_quantile_of_too_many_decimal_places_names_the_ways_that_help(
    call: str, scale: int, places: int, at: str | None, ways: list[str]
) -> None:
    """At the fraction: no operand of it can be rounded in the call, and a rounded value helps
    only where the places of the fraction alone fit."""
    line = f"    select value = {call}"
    source = DECLARED.replace(
        "    amount: Int\n", f"    amount: Int\n    fine: Decimal(38, {scale})\n"
    )
    result = checked(f"{source}table projected:\n    from orders\n{line}\n")
    [error] = result.diagnostics
    texts = {
        "fewer": "write fewer digits in q",
        "Float": "convert the argument with Float(...)",
        "round": "select round(x, n) with fewer decimal places in an earlier query",
    }
    *first, last = [texts[way] for way in ways]
    way = f"{', '.join(first)}, or {last}" if first else last
    assert (error.code, error.message, error.suggestion) == (
        "PIE-S2116",
        f"Invalid Decimal scale: the exact result needs {places} decimal places; at most 38: {way}",
        way,
    )
    assert error.located.column == line.index(at or call) + 1
    taken = {
        "Float": call.replace("fine", "Float(fine)"),
        "round": call.replace("fine", "r"),
    }
    if at:
        taken["fewer"] = "quantile(fine, 0.9)"
    for name, way in taken.items():
        body = (
            f"table earlier:\n    from orders\n    select r = round(fine, 0)\n"
            f"table projected:\n    from {'earlier' if name == 'round' else 'orders'}\n"
            f"    select value = {way}\n"
        )
        assert (not _errors(checked(source + body))) is (name in ways), name


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "value = count_distinct(len(status))",
            (
                "PIE-S2315",
                "Aggregate function count_distinct requires a direct field "
                "argument; expression arguments are not supported yet",
            ),
        ),
        (
            "value = sum(avg(price))",
            ("PIE-S2311", "Nested aggregate avg() is not supported"),
        ),
        (
            "value = sum(price) if any(o.price > 0 for o in orders) else 1",
            (
                "PIE-S2310",
                "An output that computes over sum() cannot hold `any(...)` over a relation; select the sum() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
    ],
)
def test_aggregate_expression_boundaries_remain_deferred(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


def test_having_takes_an_aggregate_of_an_expression() -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(price)\n"
        "    having:\n"
        "        sum(price + price) > 1000\n"
    )

    assert _errors(result) == []


def _errors(result: Checked) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


@pytest.mark.parametrize(
    ("expression", "expected"),
    [
        ("0.5", "Decimal"),
        ("price * 0.0001", "Decimal"),
        ("amount * 0.5", "Decimal"),
        ("score * 0.5", "Float"),
        ("score + 1", "Float"),
        ("score * (1 - 0.05)", "Float"),
        ("(score - 32) * (5.0 / 9)", "Float"),
        ("round(score * (2.0 / 3))", "Float"),
        ("round(1.0 / 3 * score)", "Float"),
        ("round(score + 1.0 / 2)", "Float"),
        ("round(score * (1 - 1.0 / 3))", "Float"),
        ("round(score / (2.0 / 3))", "Float"),
        ("score if amount > 0 else 0", "Float"),
        ("price if amount > 0 else 0.0", "Decimal"),
        ("coalesce(score, 0)", "Float"),
        ("coalesce(price, 0.0)", "Decimal"),
        ("max(score, 0)", "Float"),
        ("Float(price)", "Float"),
        ("Float(price) * score", "Float"),
        ("Float(amount) * 0.5 + score", "Float"),
        ("Decimal(amount)", "Decimal"),
        ('Decimal("0.0001")', "Decimal"),
        ("price > score", "Bool"),
        ("price in (1.5, 2)", "Bool"),
        ("score in (0.1, 1)", "Bool"),
        ("0.1 + 0.2 == 0.3", "Bool"),
        ("sign(-0.5)", "Int"),
    ],
)
def test_a_number_literal_takes_the_type_beside_it(
    expression: str, expected: str
) -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n    from orders\n    select:\n"
        f"        value = {expression}\n"
    )

    assert result.diagnostics == ()
    assert output_types(result.source)["value"][0] == expected


def test_a_single_file_warns_of_a_conversion_of_a_field_without_digits() -> None:
    # Whether a value fits `Decimal(12, 4)` is known only where the digits of the
    # field are: a bare `Decimal` states none.
    result = checked(
        SOURCE_PREFIX + "table projected:\n    from orders\n    select:\n"
        "        value = Decimal(price, 12, 4)\n"
    )

    assert [(item.code, item.severity) for item in result.diagnostics] == [
        ("PIE-S2385", "warning")
    ]
    assert output_types(result.source)["value"][0] == "Decimal"


@pytest.mark.parametrize(
    ("expression", "code", "way"),
    [
        ("amount * 0.5 + score", "PIE-S2105", "Float(amount) * 0.5 + score"),
        ("price * score", "PIE-S2105", "Float(price) * score"),
        ("coalesce(price, score)", "PIE-S2105", "Float(price)"),
        ("score * Decimal(0.5)", "PIE-S2105", "0.5"),
        ("Decimal(score)", "PIE-S2105", "Float"),
        ('Decimal("1e-4")', "PIE-S2104", 'Decimal("0.0001")'),
        ('Decimal("--1")', "PIE-S2104", 'a number such as "0.0001"'),
        ('Decimal("--1.5") + amount', "PIE-S2104", 'a number such as "0.0001"'),
        ("Decimal(status)", "PIE-S2104", "Text"),
        ("Decimal(0.125, 12, 2)", "PIE-S2104", "Decimal(round(0.125, 2), 12, 2)"),
        ("Decimal(price, 66, 2)", "PIE-S2104", "65"),
        ("price * " + "1" * 66, "PIE-S2364", "at most 65 digits"),
    ],
)
def test_a_decimal_that_a_form_cannot_take_names_the_way(
    expression: str, code: str, way: str
) -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n    from orders\n    select:\n"
        f"        value = {expression}\n"
    )

    assert [item.code for item in result.diagnostics] == [code]
    assert way in result.diagnostics[0].message


def test_a_constant_beside_a_float_is_no_name_of_the_example() -> None:
    result = checked(
        "k: Decimal = 0.5\n" + SOURCE_PREFIX + "table projected:\n    from orders\n"
        "    select:\n        value = k * score\n"
    )

    ((code, message),) = _errors(result)
    assert code == "PIE-S2105"
    assert message.endswith("convert the Decimal with Float(...)")


@pytest.mark.parametrize(
    "value", ["5.0 / n", "1.0 / 3 * n", "1 - 5.0 / n", "-(m / 7.5)"]
)
def test_an_int_name_in_a_calculation_beside_a_float_is_the_one_to_convert(
    value: str,
) -> None:
    source = (
        "n: Int = 9\n" + SOURCE_PREFIX + "table projected:\n    from orders\n"
        "    let m = 9\n    select:\n        value = score * ({})\n"
    )

    ((code, message),) = _errors(checked(source.format(value)))
    assert code == "PIE-S2105"
    assert message.endswith(
        "make the Int name in it a Float, as in n: Float = 9 or 5.0 / Float(n)"
    )
    converted = value.replace("n", "Float(n)").replace("m", "Float(m)")
    assert _errors(checked(source.format(converted))) == []
    declared = source.replace("n: Int = 9", "n: Float = 9").replace("m = 9", "m = 9.0")
    assert _errors(checked(declared.format(value))) == []


@pytest.mark.parametrize(
    "value", ["n * 0.1", "n / 2 * 0.5", "n % 2 * 0.5", "5.0 / (n / 2)", "n % 2.5 / 7.5"]
)
def test_a_calculation_that_a_float_name_would_change_is_converted_whole(
    value: str,
) -> None:
    """9 / 2 of two Ints is 4, and `n: Float = 9` would make it 4.5."""
    source = (
        "n: Int = 9\n" + SOURCE_PREFIX + "table projected:\n    from orders\n"
        "    select:\n        value = score * {}\n"
    )

    ((code, message),) = _errors(checked(source.format(f"({value})")))
    assert code == "PIE-S2105"
    assert message.endswith("convert the Decimal with Float(...)")
    assert _errors(checked(source.format(f"Float({value})"))) == []


def test_a_def_argument_with_too_many_places_is_named_as_the_call_writes_it() -> None:
    body = (
        "k: Decimal(6, 5) = 0.05\n"
        + DECLARED
        + "def fee(p: Decimal, r: Decimal(5, 4)) "
        "-> Decimal: return p * r\n\n"
        "table projected:\n    from orders\n    select:\n        value = fee({})\n"
    )
    found = [
        _errors(checked(body.format(arguments)))
        for arguments in ("price, k", "price, price * 0.0001")
    ]

    subject = "Invalid argument for def fee at position 2 (r): it has {} decimal places and the parameter 4; "
    assert found == [
        [
            (
                "PIE-S2395",
                subject.format(5) + "round it to 4 decimal places with round(...)",
            )
        ],
        [("PIE-S2395", subject.format(6) + "write round(price * 0.0001, 4)")],
    ]


def test_a_local_def_named_decimal_is_called() -> None:
    result = checked(
        SOURCE_PREFIX + "def Decimal(x: Int) -> Int: return x + 1\n\n"
        "table projected:\n    from orders\n    select:\n"
        "        value = Decimal(amount)\n"
    )

    assert result.diagnostics == ()
    assert output_types(result.source)["value"][0] == "Int"
