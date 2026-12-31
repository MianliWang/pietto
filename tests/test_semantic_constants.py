"""Single-file top-level constants: declaration checks, typed reads and
`--set` values."""

from __future__ import annotations

import math
import sqlite3
from contextlib import closing

import pytest

from _pietto_semantic_constants import CONSTANTS, FIRST, QUERY, SHAPE
from _pietto_semantic_public import check, relation, run, sql


def _errors(source: str) -> list[tuple[str, int, int, str]]:
    diagnostics = check(SHAPE.format(dialect="postgres") + source)
    assert {item.severity for item in diagnostics} <= {"error"}
    return [
        (
            item.code,
            item.located.line - FIRST + 1,
            item.located.column,
            item.message,
        )
        for item in diagnostics
    ]


@pytest.mark.parametrize(
    ("mode", "endpoint", "name"),
    [
        ("distinct", "events.id", "edge_key"),
        ("distinct", "(events.id, events.note)", "edge_key_2"),
        ("distinct as distances", "events.id", "start"),
        ("all limit 2 as distances", "events.id", "depth"),
    ],
)
def test_only_authored_or_visible_walk_outputs_reserve_names(
    mode: str, endpoint: str, name: str
) -> None:
    source = f"""{name}: Int = 44
query q:
    let walk:
        recursive union {mode}:
            anchor {endpoint}
            step {endpoint}, {endpoint}
    from walk
    select bonus = {name}
"""
    assert _errors(source) == []
    assert [error[0] for error in _errors(source.replace("bonus", name))] == [
        "PIE-S2391"
    ]


def test_a_date_or_timestamp_read_is_typed_as_declared() -> None:
    source = SHAPE.format(dialect="postgres") + CONSTANTS + QUERY
    types = {
        item["name"]: item["type"]["canonical_name"]
        for item in relation(source, "q")["projections"]
    }
    (text,) = sql(source).values()

    assert (types["as_of"], types["stamped"], types["same_day"]) == (
        "Date",
        "Timestamp",
        "Bool",
    )
    # Each read is the one civil date or timestamp literal declared.
    assert "DATE '2024-01-31' AS \"as_of\"" in text
    assert "TIMESTAMP '2024-01-31 08:30:00.250000' AS \"stamped\"" in text


@pytest.mark.parametrize(
    ("setting", "message"),
    [
        (("missing", "1"), "--set missing: no top-level constant missing is declared"),
        (
            ("flag", "yes"),
            "--set flag: constant flag has type Bool; write True or False",
        ),
        (
            ("limit_n", "1.0"),
            "--set limit_n: constant limit_n has type Int; write an integer such as "
            "10 or -10, from -9223372036854775808 to 9223372036854775807",
        ),
        (
            ("lo", "x"),
            "--set lo: constant lo has type Float; write a number such as 1.5, -1.5 or 2",
        ),
        (
            ("cutoff", "2024-02-30"),
            "--set cutoff: constant cutoff has type Date; write YYYY-MM-DD from "
            "1000-01-01 to 9999-12-31",
        ),
        (
            ("stamp", "2024-02-29T00:00:00"),
            "--set stamp: constant stamp has type Timestamp; write YYYY-MM-DD "
            "HH:MM:SS, with up to six fractional digits, from 1000-01-01 00:00:00 "
            "to 9999-12-31 23:59:59.499999",
        ),
        (
            ("label", "\udcff"),
            "--set label: constant label has type Text; write UTF-8 text",
        ),
    ],
    ids=["undeclared", "bool", "int", "float", "date", "timestamp", "text"],
)
def test_a_set_value_is_one_literal_of_a_declared_constant(
    setting: tuple[str, str], message: str
) -> None:
    assert _set(setting) == (2, [message])


@pytest.mark.parametrize(
    ("value", "accepted"),
    [
        ("0999-12-31", False),
        ("1000-01-01", True),
        ("9999-12-31", True),
        ("2024-1-31", False),
        ("20240131", False),
    ],
)
def test_a_date_constant_is_one_civil_date(value: str, accepted: bool) -> None:
    errors = _errors(
        f'd: Date = "{value}"\n\nquery q:\n    from events\n    select:\n        id\n'
    )
    assert (errors == []) is accepted


@pytest.mark.parametrize(
    ("value", "accepted"),
    [
        ("9999-12-31 23:59:59.499999", True),
        ("9999-12-31 23:59:59.5", False),
        ("1000-01-01 00:00:00", True),
        ("2024-01-31", False),
        ("2024-01-31 08:30", False),
        ("2024-01-31 08:30:00.1234567", False),
    ],
)
def test_a_timestamp_constant_is_one_civil_timestamp(
    value: str, accepted: bool
) -> None:
    errors = _errors(
        f't: Timestamp = "{value}"\n\nquery q:\n    from events\n    select:\n        id\n'
    )
    assert (errors == []) is accepted


@pytest.mark.parametrize(
    ("value", "accepted"),
    [
        ("9223372036854775807", True),
        ("-9223372036854775808", True),
        ("9223372036854775808", False),
        ("-9223372036854775809", False),
        ("True", False),
    ],
)
def test_an_int_constant_or_set_value_is_signed_64_bit(
    value: str, accepted: bool
) -> None:
    errors = _errors(
        f"n: Int = {value}\n\nquery q:\n    from events\n    select:\n"
        "        id\n        v = n\n"
    )
    assert [code for code, *_ in errors] == ([] if accepted else ["PIE-S2391"])
    code, messages = _set(("limit_n", value))
    if accepted:
        # The value is set; a negative `limit` is then the query's own error.
        assert (code in (0, 1), messages) == (True, [])
    else:
        assert code == 2
        assert messages[0].startswith("--set limit_n: constant limit_n")


def _set(setting: tuple[str, str]) -> tuple[int, list[str]]:
    """``check --set NAME=VALUE`` of the constants file: exit code and usage errors."""
    code, document = run(
        "check",
        SHAPE.format(dialect="postgres") + CONSTANTS + QUERY,
        "--set",
        "=".join(setting),
    )
    return code, [error["message"] for error in document["cli_errors"]]


TYPE_ERROR = (
    "A constant is `Bool`, `Int`, `Float`, `Decimal`, `Text`, `Date` or "
    "`Timestamp`, without `| None`."
)


def test_declarations_that_are_not_one_literal_of_a_constant_type() -> None:
    source = (
        "a: UUID = 1\n\n"
        "b: Int | None = 1\n\n"
        'c: Date = date("2024-01-01")\n\n'
        "d: Float = Float(1)\n\n"
        "e: Float = True\n\n"
        "f: Bool = None\n\n"
        "g: Int = 1 + 2\n\n"
        'h: Text = "x"\n\n'
        'h: Text = "y"\n\n'
        "query q:\n    from events\n    select:\n        id\n"
    )

    assert _errors(source) == [
        ("PIE-S2391", 1, 4, TYPE_ERROR),
        ("PIE-S2391", 3, 4, TYPE_ERROR),
        (
            "PIE-S2391",
            5,
            11,
            'Constant `c` takes one `Date` literal: a Text literal `"YYYY-MM-DD"` '
            "from 1000-01-01 to 9999-12-31.",
        ),
        (
            "PIE-S2391",
            7,
            12,
            "Constant `d` takes one `Float` literal: a number such as "
            "`1.5`, `-1.5` or `2`.",
        ),
        (
            "PIE-S2391",
            9,
            12,
            "Constant `e` takes one `Float` literal: a number such as "
            "`1.5`, `-1.5` or `2`.",
        ),
        (
            "PIE-S2391",
            11,
            11,
            "Constant `f` takes one `Bool` literal: `True` or `False`.",
        ),
        (
            "PIE-S2391",
            13,
            10,
            "Constant `g` takes one `Int` literal: an integer such as `10` or `-10`, "
            "from -9223372036854775808 to 9223372036854775807.",
        ),
        ("PIE-S2001", 17, 1, "Duplicate symbol name in constant namespace: h"),
    ]


def test_a_constant_name_has_one_meaning_and_reads_only_as_a_value() -> None:
    source = (
        "id: Int = 1\n\n"
        "n: Int = 2\n\n"
        "query q:\n    from events\n    group by n\n    select:\n        n\n"
        "        c = count()\n    order by c, n\n"
    )
    taken = (
        "Constant `id` is also declared as another name in this file; give the "
        "constant a name of its own."
    )
    key = "is no GROUP BY or ORDER BY key; a key reads a field or an output."

    assert _errors(source) == [
        ("PIE-S2391", 1, 1, taken),
        ("PIE-S2391", 7, 14, f"Constant `n` {key}"),
        (
            "PIE-S2391",
            9,
            9,
            "A SELECT item that reads only constant `n` needs its own name, such "
            "as `value = n`.",
        ),
        ("PIE-S2391", 11, 17, f"Constant `n` {key}"),
    ]
    # A def parameter, a let and a window are other names too.
    for other in (
        "def f(n: Int) -> Int: return n\n\n",
        "query r:\n    from events\n    let n = id\n    select:\n        m = n\n\n",
    ):
        assert _errors("n: Int = 2\n\n" + other)[0][3] == taken.replace("id", "n")
    # Its export names the constant and declares nothing.
    exported = check("export constant n\n\nn: Int = 2\n")
    assert [item.code for item in exported] == ["PIE-S2708"]


def test_a_constant_is_no_builtin_call_name_and_no_source_connector_argument() -> None:
    source = (
        'lower: Text = "x"\n\n'
        "Float: Float = 1.0\n\n"
        'table_name: Text = "events"\n\n'
        "source others: Event = postgres.table(table_name)\n\n"
        "query q:\n    from events\n    select:\n        v = lower(note)\n"
    )
    builtin = (
        "has the name of a built-in function; give the constant a name of its own."
    )

    assert _errors(source) == [
        ("PIE-S2391", 1, 1, f"Constant `lower` {builtin}"),
        ("PIE-S2391", 3, 1, f"Constant `Float` {builtin}"),
        (
            "PIE-S2391",
            7,
            39,
            "Constant `table_name` is no source connector argument; a source names "
            "what it reads with a literal written there.",
        ),
    ]


def test_a_constant_value_is_never_now_and_never_named_like_a_new_builtin() -> None:
    """`now()` as a constant's value is the generic `now()` refusal, reported
    before the constant rules; `median`, `quantile`, `now` and `days` are
    built-in names that no constant takes."""

    assert _errors(
        "t: Timestamp = now()\n\nquery q:\n    from events\n    select:\n        id\n"
    ) == [
        (
            "PIE-S2387",
            1,
            16,
            "`now()` is available only in a SELECT item or a WHERE comparison",
        )
    ]
    builtin = (
        "has the name of a built-in function; give the constant a name of its own."
    )
    assert _errors(
        "median: Int = 1\n\nquantile: Int = 2\n\nnow: Int = 3\n\ndays: Int = 30\n\n"
        "query q:\n    from events\n    select:\n        id\n"
    ) == [
        ("PIE-S2391", 1, 1, f"Constant `median` {builtin}"),
        ("PIE-S2391", 3, 1, f"Constant `quantile` {builtin}"),
        ("PIE-S2391", 5, 1, f"Constant `now` {builtin}"),
        ("PIE-S2391", 7, 1, f"Constant `days` {builtin}"),
    ]


PRICED = (
    "shape Item:\n    id: Int\n    price: Decimal(12, 2)\n    f: Float\n\n"
    'source items: Item = postgres.table("items")\n\n'
)


def _value(constant: str, expression: str, *settings: str) -> str:
    flags = [word for item in settings for word in ("--set", item)]
    query = f"query q:\n    from items\n    select x = {expression}\n"
    (text,) = sql(PRICED + constant + "\n\n" + query, "postgres", *flags).values()
    return text


def test_a_decimal_constant_is_its_exact_digits_in_its_declared_type() -> None:
    expected = 'CAST("price" * 0.0001 AS pg_catalog.numeric({}, {})) AS "x"'
    # The declared type, or the type of the digits, gives the digits of the product.
    declared = _value("rate: Decimal(5, 4) = 0.0001", "price * rate")
    assert expected.format(17, 6) in declared
    assert expected.format(16, 6) in _value("rate: Decimal = 0.0001", "price * rate")
    assert expected.format(16, 6) in _value(
        'rate: Decimal = Decimal("0.0001")', "price * rate"
    )
    changed = _value("rate: Decimal(5, 4) = 0.5", "price * rate", "rate=0.0001")
    assert changed == declared


@pytest.mark.parametrize("digits", ["66, 0", "5, 6", "0, 0"])
def test_a_decimal_constant_with_other_digits_names_their_limits(digits: str) -> None:
    (error,) = check(PRICED + f"rate: Decimal({digits}) = 1\n")

    assert (error.code, error.message) == (
        "PIE-S2391",
        "A constant's `Decimal(p, s)` has a p from 1 to 65 and an s from 0 to p.",
    )


@pytest.mark.parametrize(
    ("declared", "way"),
    [
        (
            "Decimal(5, 4) = 0.00015",
            "needs 5 decimal places; declare Decimal(6, 5)",
        ),
        ("Decimal(5, 4) = 12.5", "needs 2 integer digits; declare Decimal(6, 4)"),
    ],
)
def test_a_decimal_constant_that_does_not_fit_names_the_type_that_does(
    declared: str, way: str
) -> None:
    (error,) = check(PRICED + f"rate: {declared}\n")

    assert error.code == "PIE-S2391" and way in error.message


def test_a_float_constant_takes_an_int_literal_and_keeps_its_sign_of_zero() -> None:
    written = _value("rate: Float = 1.0", "f * rate")
    assert _value("rate: Float = 1", "f * rate") == written
    assert _value("rate: Float = 2.5", "f * rate", "rate=1") == written
    negative = _value("rate: Float = -0.0", "f * rate")
    assert _value("rate: Float = -0", "f * rate") == negative != written
    assert _value("rate: Float = 2.5", "f * rate", "rate=-0") == negative


@pytest.mark.parametrize("name", ["lag", "lead"])
def test_a_negative_zero_is_the_default_of_a_window_as_written(name: str) -> None:
    """A Float has a negative zero, and a Decimal has none."""

    def written(field: str, default: str) -> str:
        source = PRICED.replace("id: Int", "row_key = unique(id)\n    id: Int")
        call = f"{name}({field}, 1, {default}) window(order by id)"
        (text,) = sql(
            f"{source}query q:\n    from items\n    select x = {call}\n"
        ).values()
        return text

    negative = written("f", "-0.0")
    assert "'-0.0'" in negative
    assert negative.replace("-0.0", "0.0") == written("f", "0.0")
    assert written("price", "-0.0") == written("price", "0.0")


@pytest.mark.parametrize(("default", "sign"), [("-0.0", -1), ("0.0", 1)])
def test_sqlite_gives_the_negative_zero_of_a_window(default: str, sign: int) -> None:
    """There a minus in front of 0.0 is still 0.0."""
    (text,) = sql(
        "shape Item:\n    row_key = unique(id)\n    id: Int\n    f: Float\n\n"
        'source items: Item = sqlite.table("items")\n\nquery q:\n    from items\n'
        f"    select x = lag(f, 1, {default}) window(order by id)\n",
        "sqlite",
    ).values()
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE items (id INTEGER, f REAL)")
        database.execute("INSERT INTO items VALUES (1, 2.5)")
        ((value,),) = database.execute(text).fetchall()
    assert (value, math.copysign(1, value)) == (0, sign)
