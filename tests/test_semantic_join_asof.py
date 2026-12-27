"""The backward asof JOIN: admitted forms and every refused variant.

An `asof left join` or `asof inner join` keeps, for each earlier row, the
latest joined row whose keys match and whose time is at or before the
earlier row's; a declared unique within the keys and the time proves at
most one. Each refused variant is one diagnostic with its hint.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

from _pietto_semantic_join_asof import (
    CANONICAL,
    JOIN_LINE,
    KEY,
    SHAPES,
    TIME,
    asof_query,
)
import _pietto_cli_public as cli_public
from _pietto_semantic_check import check

_OTHER = (
    "An asof `on` takes only field `==` keys and one time test; filter the "
    "joined rows with a view source, compute values in an earlier query."
)
_KIND = "ASOF JOIN is `asof left join` or `asof inner join`."
_FORWARD = (
    "asof finds the latest earlier-or-equal row only; the next later row is "
    "not available."
)
_STRICT = (
    "Write `>=`: a row at the same moment matches; excluding it is not "
    "available; for the previous row of one input use `lag(...)`."
)
_LEFT_EXTRA = (
    "An asof `on` takes one time test; to keep every orders row, test the "
    "chosen row in select instead: `x = price.<field> if {test} else None`."
)
_TYPES = "The time test needs two values of one type, Date, Timestamp or Instant; got {} and {}."
_TIE = "Several rows of price may be the latest for one orders row; Pietto does not pick one. "
_ONLY_ORDERS = "select order_id = orders.id"
_BOTH = "select order_id = orders.id, c = price.amount_cents"


def _diagnostics(source: str) -> list[tuple[int, str, str]]:
    return [
        (item.location.line, item.code, item.message)
        for item in check(source, "asof.pietto").diagnostics
    ]


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize(
    ("join", "let"),
    [
        (f"{KEY} and {TIME}", "let price = prices"),
        (f"{KEY} and orders.region == price.region and {TIME}", "let price = prices3"),
        (f"{KEY} and orders.ordered_on >= price.valid_on", "let price = prices_on"),
        (TIME.replace("price.", "rate."), "let rate = rates"),
    ],
    ids=["one_key", "two_keys", "date", "zero_keys"],
)
def test_admitted_asof_joins_check_clean(kind: str, join: str, let: str) -> None:
    binding = let.split()[1]
    source = asof_query(
        f"asof {kind} join {binding} on {join}",
        let=let,
        select=_ONLY_ORDERS,
    )
    assert _diagnostics(source) == []


_REFUSED = {
    "asof_right": ("asof right join price on {KEY} and {TIME}", "PIE-S2336", _KIND),
    "asof_full": ("asof full join price on {KEY} and {TIME}", "PIE-S2336", _KIND),
    "asof_cross": ("asof cross join price", "PIE-S2336", _KIND),
    "asof_semi": ("asof semi join price on {KEY} and {TIME}", "PIE-S2336", _KIND),
    "asof_anti": ("asof anti join price on {KEY} and {TIME}", "PIE-S2336", _KIND),
    "missing_on": (
        "asof left join price",
        "PIE-S2335",
        "JOIN price: write `on` with the keys, then one time test: "
        "`on orders.k == price.k and orders.t >= price.t`",
    ),
    "no_time": (
        "asof left join price on {KEY}",
        "PIE-S2336",
        "Add one time test last: `and orders.t >= price.t`.",
    ),
    "strict": (
        "asof left join price on {KEY} and orders.ordered_at > price.valid_from",
        "PIE-S2336",
        _STRICT,
    ),
    "strict_reversed": (
        "asof left join price on {KEY} and price.valid_from < orders.ordered_at",
        "PIE-S2336",
        _STRICT,
    ),
    "repeated_reversed_key": (
        "asof left join price on {KEY} and price.product_id == orders.product_id and {TIME}",
        "PIE-S2336",
        "Match each key once: remove the repeated "
        "`orders.product_id == price.product_id`.",
    ),
    "key_chained_to_time": (
        "asof left join price on {KEY} and orders.week_start == price.valid_from <= orders.ordered_at",
        "PIE-S2336",
        _OTHER,
    ),
    "reversed_time_first": (
        "asof left join price on price.valid_from <= orders.ordered_at and {KEY}",
        "PIE-S2336",
        "Write the keys first and the one time test last.",
    ),
    "forward_le": (
        "asof left join price on {KEY} and orders.ordered_at <= price.valid_from",
        "PIE-S2336",
        _FORWARD,
    ),
    "forward_lt": (
        "asof left join price on {KEY} and orders.ordered_at < price.valid_from",
        "PIE-S2336",
        _FORWARD,
    ),
    "forward_reversed_ge": (
        "asof left join price on {KEY} and price.valid_from >= orders.ordered_at",
        "PIE-S2336",
        _FORWARD,
    ),
    "forward_reversed_gt": (
        "asof left join price on {KEY} and price.valid_from > orders.ordered_at",
        "PIE-S2336",
        _FORWARD,
    ),
    "time_first": (
        "asof left join price on {TIME} and {KEY}",
        "PIE-S2336",
        "Write the keys first and the one time test last.",
    ),
    "key_twice": (
        "asof left join price on {KEY} and {KEY} and {TIME}",
        "PIE-S2336",
        "Match each key once: remove the repeated "
        "`orders.product_id == price.product_id`.",
    ),
    "second_time_inner": (
        "asof inner join price on {KEY} and {TIME} and "
        "price.valid_from >= orders.week_start",
        "PIE-S2336",
        "An asof `on` takes one time test; test the chosen row after the JOIN "
        "instead: `where price.valid_from >= orders.week_start`.",
    ),
    "second_time_left": (
        "asof left join price on {KEY} and {TIME} and "
        "price.valid_from >= orders.week_start",
        "PIE-S2336",
        _LEFT_EXTRA.format(test="price.valid_from >= orders.week_start"),
    ),
    "chain": (
        "asof left join price on {KEY} and "
        "orders.ordered_at >= price.valid_from >= orders.week_start",
        "PIE-S2336",
        _LEFT_EXTRA.format(test="price.valid_from >= orders.week_start"),
    ),
    "lower_before_inner": (
        "asof inner join price on {KEY} and orders.week_start <= price.valid_from "
        "and {TIME}",
        "PIE-S2336",
        "An asof `on` takes one time test; test the chosen row after the JOIN "
        "instead: `where orders.week_start <= price.valid_from`.",
    ),
    "lower_before_left": (
        "asof left join price on {KEY} and orders.week_start <= price.valid_from "
        "and {TIME}",
        "PIE-S2336",
        _LEFT_EXTRA.format(test="orders.week_start <= price.valid_from"),
    ),
    "chain_le_left": (
        "asof left join price on {KEY} and "
        "orders.week_start <= price.valid_from <= orders.ordered_at",
        "PIE-S2336",
        _LEFT_EXTRA.format(test="orders.week_start <= price.valid_from").replace(
            "test; ", "test; keep `orders.ordered_at >= price.valid_from` in `on`; "
        ),
    ),
    "chain_le_inner": (
        "asof inner join price on {KEY} and "
        "orders.week_start <= price.valid_from <= orders.ordered_at",
        "PIE-S2336",
        "An asof `on` takes one time test; keep `orders.ordered_at >= "
        "price.valid_from` in `on`; test the chosen row after the JOIN instead: "
        "`where orders.week_start <= price.valid_from`.",
    ),
    "chain_lt_le_left": (
        "asof left join price on {KEY} and "
        "orders.week_start < price.valid_from <= orders.ordered_at",
        "PIE-S2336",
        _LEFT_EXTRA.format(test="orders.week_start < price.valid_from").replace(
            "test; ", "test; keep `orders.ordered_at >= price.valid_from` in `on`; "
        ),
    ),
    "chain_lt_le_inner": (
        "asof inner join price on {KEY} and "
        "orders.week_start < price.valid_from <= orders.ordered_at",
        "PIE-S2336",
        "An asof `on` takes one time test; keep `orders.ordered_at >= "
        "price.valid_from` in `on`; test the chosen row after the JOIN instead: "
        "`where orders.week_start < price.valid_from`.",
    ),
    "arithmetic": (
        "asof inner join price on {KEY} and orders.amount >= price.amount_cents + 1",
        "PIE-S2336",
        "An asof `on` takes one time test; test the chosen row after the JOIN "
        "instead: `where orders.amount >= price.amount_cents + 1`.",
    ),
    "validity_range": (
        "asof left join price on {KEY} and {TIME} and "
        "orders.ordered_at < price.valid_to",
        "PIE-S2336",
        "For a validity range, use `left join price on` with both tests.",
    ),
    "or": ("asof left join price on {KEY} or {TIME}", "PIE-S2336", _OTHER),
    # A field compared with a value that reads no field is a filter.
    "joined_filter": (
        "asof inner join price on {KEY} and {TIME} and price.amount_cents > 0",
        "PIE-S2336",
        _OTHER,
    ),
    "earlier_filter": (
        "asof left join price on {KEY} and orders.amount >= 1 and {TIME}",
        "PIE-S2336",
        _OTHER,
    ),
    # Only arithmetic is time arithmetic; a call or sign computes a value.
    "computed_value": (
        "asof inner join price on {KEY} and {TIME} and "
        "orders.amount >= abs(price.amount_cents)",
        "PIE-S2336",
        _OTHER,
    ),
    "not_equal": (
        "asof left join price on orders.region != price.region and {TIME}",
        "PIE-S2336",
        _OTHER,
    ),
    "literal": (
        "asof left join price on price.amount_cents == 3 and {TIME}",
        "PIE-S2336",
        _OTHER,
    ),
    "same_input": (
        "asof left join price on orders.product_id == orders.amount and {TIME}",
        "PIE-S2336",
        _OTHER,
    ),
    "call": (
        "asof left join price on abs(orders.product_id) == price.product_id and {TIME}",
        "PIE-S2336",
        _OTHER,
    ),
    "relationship_call": (
        "asof left join price on order_price(orders, price) and {TIME}",
        "PIE-S2336",
        _OTHER,
    ),
    "in_list": (
        'asof left join price on {KEY} and price.region in ("a", "b") and {TIME}',
        "PIE-S2336",
        _OTHER,
    ),
    "is_none": (
        "asof left join price on price.region is None and {TIME}",
        "PIE-S2336",
        _OTHER,
    ),
    "bare": (
        "asof left join price on {KEY} and ordered_at >= price.valid_from",
        "PIE-S2336",
        "Qualify each field with its input.",
    ),
    "date_and_timestamp": (
        "asof left join price on {KEY} and orders.ordered_on >= price.valid_from",
        "PIE-S2336",
        _TYPES.format("Date", "Timestamp"),
    ),
    "int_time": (
        "asof left join price on {KEY} and orders.amount >= price.amount_cents",
        "PIE-S2336",
        _TYPES.format("Int", "Int"),
    ),
    "text_time": (
        "asof left join price on {KEY} and orders.region >= price.region",
        "PIE-S2336",
        _TYPES.format("Text", "Text"),
    ),
    "float_key": (
        "asof left join price on orders.score == price.score and {TIME}",
        "PIE-S2336",
        "An asof key cannot be Float.",
    ),
    # Precedence: a conjunct with its own error gets no form message.
    "cross_family": (
        "asof left join price on {KEY} and orders.region >= price.valid_from",
        "PIE-S2105",
        "Invalid operands for operator >=: expected comparable operands, got Text "
        "and Timestamp; compare two values of one type; in a JOIN `on`, match keys "
        "of one type",
    ),
    "unknown_earlier": (
        "asof left join price on orders.nope == price.product_id and {TIME}",
        "PIE-S2335",
        "JOIN ON reference is unknown: orders.nope",
    ),
    "unknown_joined": (
        "asof left join price on {KEY} and orders.ordered_at >= price.nope",
        "PIE-S2335",
        "JOIN ON reference is unknown: price.nope",
    ),
    "kind_before_form": (
        "asof right join price on {KEY} and orders.ordered_at > price.valid_from",
        "PIE-S2336",
        _KIND,
    ),
}


@pytest.mark.parametrize("name", sorted(_REFUSED))
def test_each_refused_asof_form_has_one_diagnostic_and_its_hint(name: str) -> None:
    join, code, message = _REFUSED[name]
    source = asof_query(
        join.format(KEY=KEY, TIME=TIME),
        select=_ONLY_ORDERS
        if "semi" in join or "anti" in join
        else ("select order_id = orders.id, c = price.amount_cents"),
    )
    found = _diagnostics(source)
    assert [(code, message)] == [(item[1], item[2]) for item in found]
    assert found[0][0] == JOIN_LINE


_UNIQUE = (
    (
        "let price = price_table",
        "asof JOIN joins only a source: one latest row is proved by the "
        "source shape's unique(...).",
    ),
    (
        "let price = prices_none",
        _TIE + "If the data has one row per product_id and valid_from, "
        "declare `price_key = unique(product_id, valid_from)` in shape PriceNone.",
    ),
    (
        "let price = prices_id",
        _TIE + "If the data has one row per product_id and valid_from, "
        "declare `price_key = unique(product_id, valid_from)` in shape PriceId.",
    ),
    (
        "let price = prices_two",
        _TIE + "PriceTwo.b_key = unique(product_id, region, valid_from) has "
        "region, which `on` does not match: add `orders.region == price.region`.",
    ),
    (
        "let price = prices3",
        _TIE + "Price3.p3_key = unique(product_id, region, valid_from) has "
        "region, which `on` does not match: add `orders.region == price.region`.",
    ),
    (
        "let price = prices_on",
        _TIE + "PriceOn.on_key = unique(product_id, valid_on) has valid_on, "
        "which `on` does not match: match price.valid_on in `on`.",
    ),
)
_UNIQUE_IDS = (
    "table",
    "no_unique",
    "unique_id",
    "surrogate_first",
    "unique_outside_on",
    "unique_unmatched",
)


@pytest.mark.parametrize(("let", "message"), _UNIQUE, ids=_UNIQUE_IDS)
def test_one_latest_row_needs_a_source_unique_within_keys_and_time(
    let: str, message: str
) -> None:
    source = asof_query(
        f"asof left join price on {KEY} and {TIME}", let=let, select=_ONLY_ORDERS
    )
    assert _diagnostics(source) == [(JOIN_LINE, "PIE-S2386", message)]


@pytest.mark.parametrize(
    ("on", "let", "shape", "declare"),
    [
        (
            f"{KEY} and {TIME}",
            "let price = prices_keyed",
            "PriceKeyed",
            "price_key_2 = unique(product_id, valid_from)",
        ),
        (
            f"{KEY} and orders.amount == price.product_id and {TIME}",
            "let price = prices_none",
            "PriceNone",
            "price_key = unique(product_id, valid_from)",
        ),
    ],
    ids=["name_taken", "field_twice"],
)
def test_the_unique_to_declare_is_one_the_shape_admits(
    tmp_path: Path, on: str, let: str, shape: str, declare: str
) -> None:
    """A name the shape does not declare, each field once: pasted into the
    shape, the declaration checks clean."""

    source = asof_query(f"asof left join price on {on}", let=let, select=_ONLY_ORDERS)
    message = (
        _TIE + "If the data has one row per product_id and valid_from, declare "
        f"`{declare}` in shape {shape}."
    )
    assert _diagnostics(source) == [(JOIN_LINE, "PIE-S2386", message)]
    assert _project_diagnostics(tmp_path / "p", source) == [("PIE-S2386", message)]
    pasted = source.replace(f"shape {shape}:\n", f"shape {shape}:\n    {declare}\n")
    assert _diagnostics(pasted) == []


@pytest.mark.parametrize(
    ("on", "test"),
    [
        ("orders.amount == price.score and {TIME}", "orders.amount == price.score"),
        (
            "orders.score == price.amount_cents and {TIME}",
            "orders.score == price.amount_cents",
        ),
        (
            "{KEY} and orders.amount >= price.amount_cents",
            "orders.amount >= price.amount_cents",
        ),
        ("price.score == orders.amount and {TIME}", "price.score == orders.amount"),
        (
            "{KEY} and price.amount_cents <= orders.amount",
            "price.amount_cents <= orders.amount",
        ),
    ],
    ids=[
        "float_joined_key",
        "float_earlier_key",
        "int_time",
        "reversed_float",
        "reversed_int_time",
    ],
)
def test_a_type_refusal_of_an_asof_test_is_at_the_whole_test(
    tmp_path: Path, on: str, test: str
) -> None:
    source = asof_query(
        "asof left join price on " + on.format(KEY=KEY, TIME=TIME), select=_ONLY_ORDERS
    )
    column = source.splitlines()[JOIN_LINE - 1].index(test) + 1
    expected = [("PIE-S2336", (JOIN_LINE, column, JOIN_LINE, column + len(test)))]
    assert [
        (
            item.code,
            (
                item.location.line,
                item.location.column,
                item.location.end_line,
                item.location.end_column,
            ),
        )
        for item in check(source).diagnostics
    ] == expected
    assert [
        (
            item["code"],
            (
                item["location"]["line"],
                item["location"]["column"],
                item["location"]["end_line"],
                item["location"]["end_column"],
            ),
        )
        for item in _project_found(tmp_path / "p", source)
    ] == expected


_DEFS = (
    "def at_or_before(t: Timestamp, v: Timestamp) -> Bool: return t >= v\n"
    "def back(v: Timestamp, t: Timestamp) -> Bool: return v <= t\n"
    "def same_key(a: Int, b: Int) -> Bool: return a == b\n"
    "def same(a: Int) -> Int: return a\n"
    "def within(lo: Timestamp, t: Timestamp, hi: Timestamp) -> Bool: "
    "return lo <= t <= hi\n"
    "def band(x: Int) -> Bool: return 1 <= x + 0 <= 3\n"
    "def holds(b: Bool | None) -> Bool | None: return b\n"
)


@pytest.mark.parametrize(
    "on",
    [
        "{KEY} and at_or_before(orders.ordered_at, price.valid_from)",
        "{KEY} and back(price.valid_from, orders.ordered_at)",
        "same_key(orders.product_id, price.product_id) and {TIME}",
        "same(orders.product_id) == price.product_id and {TIME}",
        "{KEY} and within(orders.ordered_at, price.valid_from, orders.ordered_at)",
        "{KEY} and {TIME} and band(price.amount_cents)",
        "holds({KEY}) and {TIME}",
        "{KEY} and {TIME} and holds(orders.week_start <= price.valid_from "
        "<= orders.ordered_at)",
    ],
    ids=[
        "time",
        "reversed_time",
        "key",
        "key_operand",
        "chain",
        "chain_of_body_values",
        "argument_key",
        "argument_chain",
    ],
)
def test_a_def_call_in_an_asof_on_is_no_test_of_its_form(
    tmp_path: Path, on: str
) -> None:
    """The fixed form is written in `on` itself; no rewrite of a def body."""

    source = _DEFS + asof_query(
        "asof left join price on " + on.format(KEY=KEY, TIME=TIME), select=_BOTH
    )
    line = JOIN_LINE + _DEFS.count("\n")
    assert _diagnostics(source) == [(line, "PIE-S2336", _OTHER)]
    assert _project_diagnostics(tmp_path / "p", source) == [("PIE-S2336", _OTHER)]


def test_one_asof_join_per_query_and_asof_stays_a_name() -> None:
    source = asof_query(
        f"asof left join price on {KEY} and {TIME}",
        after="    let p2 = prices\n    asof inner join p2 on orders.product_id "
        "== p2.product_id and orders.ordered_at >= p2.valid_from\n",
        select=_ONLY_ORDERS,
    )
    assert _diagnostics(source) == [
        (
            JOIN_LINE + 2,
            "PIE-S2336",
            "One asof JOIN per query: move the first into its own query and `from` it.",
        )
    ]
    named = asof_query("let asof = prices", select="select asof = orders.id")
    assert _diagnostics(named) == []


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_every_asof_refusal_is_an_error_in_every_check_mode(mode: str) -> None:
    source = asof_query(
        f"asof left join price on {KEY} and orders.ordered_at > price.valid_from"
    )
    found = check(source, "asof.pietto", "--check-mode", mode).diagnostics
    assert [(item.code, item.severity) for item in found] == [("PIE-S2336", "error")]


def _project_found(root: Path, source: str) -> list[dict[str, Any]]:
    """The JSON diagnostics of `check --project` of a one-file project."""
    root.mkdir()
    project = cli_public.project(root, {"main.pietto": source})
    result = cli_public.run("check", "--project", str(project), "--format", "json")
    return result.json["diagnostics"]


def _project_diagnostics(root: Path, source: str) -> list[tuple[str, str]]:
    return [(item["code"], item["message"]) for item in _project_found(root, source)]


def test_a_file_and_a_project_admit_the_asof_join_example(tmp_path: Path) -> None:
    assert _diagnostics(CANONICAL) == []
    assert _project_diagnostics(tmp_path / "p", CANONICAL) == []


@pytest.mark.parametrize(
    ("on", "let", "code"),
    [
        (
            f"{KEY} and price.region == orders.region and price.valid_from <= orders.ordered_at",
            "let price = prices3",
            None,
        ),
        (
            "price.product_id == orders.product_id and price.valid_on <= orders.ordered_on",
            "let price = prices_on",
            None,
        ),
        ("price.valid_from <= orders.ordered_at", "let price = rates", None),
        (
            "price.product_id == orders.product_id and price.valid_from <= orders.ordered_at",
            "let price = prices3",
            "PIE-S2386",
        ),
    ],
    ids=["mixed_keys", "date", "no_keys", "missing_region"],
)
def test_reversed_asof_still_needs_the_whole_unique(
    tmp_path: Path, on: str, let: str, code: str | None
) -> None:
    source = asof_query(f"asof left join price on {on}", let=let)
    expected = [code] if code else []
    assert [item[1] for item in _diagnostics(source)] == expected
    assert [
        item[0] for item in _project_diagnostics(tmp_path / "p", source)
    ] == expected


@pytest.mark.parametrize(
    "name",
    [
        *sorted(_REFUSED),
        *(f"unique_{item}" for item in _UNIQUE_IDS),
        "second_asof",
        "shadow_after",
    ],
)
def test_a_project_refuses_each_asof_form_as_a_single_file_does(
    tmp_path: Path, name: str
) -> None:
    if name.startswith("unique_"):
        let = _UNIQUE[_UNIQUE_IDS.index(name[7:])][0]
        source = asof_query(
            f"asof left join price on {KEY} and {TIME}", let=let, select=_ONLY_ORDERS
        )
    elif name == "shadow_after":
        # A later `let` that shadows a relation names no asof target.
        source = asof_query(
            f"asof left join price on {KEY} and {TIME}",
            after="    let c = price.amount_cents\n    let prices = c\n",
            select="select order_id = orders.id, x = prices",
        )
    elif name == "second_asof":
        source = asof_query(
            f"asof left join price on {KEY} and {TIME}",
            after="    let p2 = prices\n    asof inner join p2 on orders.product_id "
            "== p2.product_id and orders.ordered_at >= p2.valid_from\n",
            select=_ONLY_ORDERS,
        )
    else:
        join = _REFUSED[name][0].format(KEY=KEY, TIME=TIME)
        source = asof_query(
            join,
            select=_ONLY_ORDERS if "semi" in join or "anti" in join else _BOTH,
        )
    single = [(code, message) for _, code, message in _diagnostics(source)]
    assert single
    if name == "missing_on":
        # A project reports every JOIN without `on` as PIE-S2333.
        single = [("PIE-S2333", message) for _, message in single]
    assert _project_diagnostics(tmp_path / "p", source) == single


_ON = "{e}.product_id == price.product_id and {e}.ordered_at >= price.valid_from"
_LET_BLOCK = "    let price:\n        {capture}from prices\n{where}        select:\n"
_LET_BLOCK += "            product_id\n            valid_from\n"
_FLAT = "    from orders\n    let price = prices\n    asof left join price on "
_FLAT += _ON.format(e="orders") + "\n"
# Where existence normalization takes no any(...) in the JOIN's `on`.
_UNLOWERED = {
    "set_earlier": (
        "    let both:\n        union all orders, orders\n    from both\n"
        "    let price = prices\n    asof left join price on "
        + _ON.format(e="both")
        + "\n    select order_id = both.id\n"
    ),
    "values_earlier": (
        "    let seed:\n        values(id: Int, product_id: Int, ordered_at: "
        "Timestamp):\n            1, 2, None\n    from seed\n"
        "    let price = prices\n    asof left join price on "
        + _ON.format(e="seed")
        + "\n    select order_id = seed.id\n"
    ),
    "table_function": (
        "    from generate_series(1, 31, 1) as n\n    let rate = rates\n"
        "    asof left join rate on n.n >= rate.valid_from\n    select x = n.n\n"
    ),
    "table_function_joined": (
        "    from generate_series(1, 31, 1) as n\n"
        "    inner join orders on orders.id == n.n\n    let price = prices\n"
        "    asof left join price on "
        + _ON.format(e="orders")
        + "\n    select order_id = orders.id\n"
    ),
    "target_let_block": (
        _LET_BLOCK.format(capture="", where="")
        + "    from orders\n    asof left join price on "
        + _ON.format(e="orders")
        + "\n    select order_id = orders.id\n"
    ),
    "target_capture_let": (
        _LET_BLOCK.format(
            capture="capture orders\n        ",
            where="        where prices.product_id == orders.product_id\n",
        )
        + "    from orders\n    asof left join price on "
        + _ON.format(e="orders")
        + "\n    select order_id = orders.id\n"
    ),
    "in_let_body": (
        "    let inner_q:\n"
        + _FLAT.replace("    ", "        ")
        + "        select:\n            id = orders.id\n"
        "    from inner_q\n    select i = inner_q.id\n"
    ),
    "beside_a_let": (
        "    let other:\n        from prices\n        select:\n"
        "            product_id\n"
        + _FLAT
        + "    where orders.product_id in other\n    select order_id = orders.id\n"
    ),
}
_NOT_YET = (
    "PIE-S2336",
    "A project takes an asof JOIN only in a table or query without a `let NAME:` "
    "block whose FROM is not a table function: do the asof JOIN in one first, and "
    "read it with `from`.",
)
_SOURCE_ONLY = (
    "PIE-S2386",
    "asof JOIN joins only a source: one latest row is proved by the source "
    "shape's unique(...).",
)
_VALUES_TYPE = (
    "PIE-S2361",
    "VALUES column type must be Bool, Int, Float, Text or Decimal(precision, scale), optionally followed by "
    "'| None'.",
)
_CROSS = (
    "PIE-S2105",
    "Invalid operands for operator {}: expected comparable operands, got Int and "
    "Timestamp; compare two values of one type; in a JOIN `on`, match keys of one type",
)


@pytest.mark.parametrize(
    ("name", "strict", "expected"),
    [
        ("set_earlier", False, _NOT_YET),
        ("set_earlier", True, ("PIE-S2336", _STRICT)),
        ("values_earlier", False, _VALUES_TYPE),
        ("table_function", False, (_CROSS[0], _CROSS[1].format(">="))),
        ("table_function", True, (_CROSS[0], _CROSS[1].format(">"))),
        ("table_function_joined", False, _NOT_YET),
        ("table_function_joined", True, ("PIE-S2336", _STRICT)),
        ("target_let_block", False, _SOURCE_ONLY),
        ("target_let_block", True, ("PIE-S2336", _STRICT)),
        ("target_capture_let", False, _SOURCE_ONLY),
        ("target_capture_let", True, ("PIE-S2336", _STRICT)),
        ("in_let_body", False, _NOT_YET),
        ("in_let_body", True, ("PIE-S2336", _STRICT)),
        ("beside_a_let", False, _NOT_YET),
        ("beside_a_let", True, ("PIE-S2336", _STRICT)),
    ],
)
def test_a_project_lowers_an_asof_join_only_where_normalization_takes_its_any(
    tmp_path: Path, name: str, strict: bool, expected: tuple[str, str]
) -> None:
    """Elsewhere the JOIN stays as written: its own checks, then the refusal;
    no diagnostic of the internal any(...) reaches the author."""

    source = SHAPES.format(connector="postgres") + "\nquery q:\n" + _UNLOWERED[name]
    if strict:
        source = source.replace("ordered_at >= price", "ordered_at > price")
        source = source.replace("n.n >= rate", "n.n > rate")
    assert _project_diagnostics(tmp_path / "p", source) == [expected]


_PARENT = (
    "\nquery parent:\n    let all_prices:\n        from prices\n        select:\n"
    "            product_id\n            valid_from\n        order by product_id, valid_from\n"
    "    from orders\n    select:\n        id\n        product_id\n"
    "        ordered_at\n        nested = collect all_prices\n"
)
_FLAT_ONLY = ("PIE-S2336", "Do the asof JOIN in a query with only flat fields first.")


@pytest.mark.parametrize(
    ("query", "expected"),
    [
        (
            "    from parent\n    let o = unnest(parent.nested)\n    cross join o\n"
            "    let price = prices\n    asof left join price on "
            + _ON.format(e="parent")
            + "\n    select i = o.product_id\n",
            _FLAT_ONLY,
        ),
        (
            "    from parent\n    let price = prices\n    asof left join price on "
            + _ON.format(e="parent")
            + "\n    select i = parent.id\n",
            _FLAT_ONLY,
        ),
        (
            "    from orders\n    let price = parent\n    asof left join price on "
            + _ON.format(e="orders").replace("price.valid_from", "price.ordered_at")
            + "\n    select i = orders.id\n",
            _SOURCE_ONLY,
        ),
    ],
    ids=["beside_unnest", "earlier_nested", "nested_query_target"],
)
def test_a_project_refuses_an_asof_join_over_nested_fields_before_lowering(
    tmp_path: Path, query: str, expected: tuple[str, str]
) -> None:
    """No latest-row `any(...)` is made beside an unnest, and a query target
    is no source whatever its fields."""

    source = SHAPES.format(connector="postgres") + _PARENT + "\nquery q:\n" + query
    assert _project_diagnostics(tmp_path / "p", source) == [expected]


@pytest.mark.parametrize("name", ["target_capture_let", "target_let_block"])
def test_an_unlowered_project_asof_join_keeps_its_kind_refusal(
    tmp_path: Path, name: str
) -> None:
    """A capture-let target gives the asof kind text, not its own JOIN-kind
    refusal, whose hint offers `cross join`."""

    source = SHAPES.format(connector="postgres") + "\nquery q:\n" + _UNLOWERED[name]
    source = source.replace("asof left join", "asof right join")
    assert _project_diagnostics(tmp_path / "p", source) == [("PIE-S2336", _KIND)]


@pytest.mark.parametrize("name", ["beside_a_let", "in_let_body"])
def test_an_unlowered_project_asof_join_keeps_its_uniqueness_proof(
    tmp_path: Path, name: str
) -> None:
    source = SHAPES.format(connector="postgres") + "\nquery q:\n" + _UNLOWERED[name]
    source = source.replace("let price = prices\n", "let price = prices_none\n")
    message = _UNIQUE[_UNIQUE_IDS.index("no_unique")][1]
    assert _project_diagnostics(tmp_path / "p", source) == [("PIE-S2386", message)]


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize(
    "value",
    [
        "sum(orders.amount)",
        "count(orders.amount)",
        "avg(orders.amount)",
        "sum(orders.amount * 2)",
    ],
)
def test_a_project_admits_an_aggregate_of_earlier_fields_over_an_asof_join(
    tmp_path: Path, value: str, kind: str
) -> None:
    """The latest-row test keeps one joined row, so no earlier row repeats."""

    for group in ("    group by orders.product_id\n", ""):
        source = asof_query(
            f"asof {kind} join price on {KEY} and {TIME}",
            after=group,
            select=f"select n = {value}",
        )
        assert _diagnostics(source) == []
        assert _project_diagnostics(tmp_path / f"p{len(group)}", source) == []


def test_a_file_and_a_project_read_an_asof_join_as_one_row_of_a_full_join_too(
    tmp_path: Path,
) -> None:
    """The asof JOIN gives an order one row, so the FULL JOIN's key names one order."""
    source = """shape Order:
    id: Int
    product: Int
    at: Timestamp
    order_key = unique(id)

shape Price:
    product: Int
    since: Timestamp
    price_key = unique(product, since)

shape Line:
    id: Int
    parent: Int | None
    n: Int | None
    line_key = unique(id)

source orders: Order = postgres.table("shop.orders")

source prices: Price = postgres.table("shop.prices")

source lines: Line = postgres.table("shop.lines")

query parts:
    from orders
    let line = lines
    let part = lines
    asof left join prices on orders.product == prices.product and orders.at >= prices.since
    full join line on line.parent == orders.id
    inner join part on part.parent == line.id
    select n = sum(part.n)
"""
    assert _diagnostics(source) == []
    assert _project_diagnostics(tmp_path / "p", source) == []
    # Without the whole key each order can meet several prices.
    source = source.replace("asof left join", "left join")
    assert [code for _, code, _ in _diagnostics(source)] == ["PIE-S2381"]
    ((code, _),) = _project_diagnostics(tmp_path / "q", source)
    assert code == "PIE-S2333"


_ASOF_LINE = f"asof left join price on {KEY} and {TIME}"
_LATER = (
    "    let rate = rates\n    left join rate on rate.amount_cents == orders.amount\n"
)


@pytest.mark.parametrize(
    ("value", "after", "repeats"),
    [
        ("sum(price.amount_cents)", "", "price"),
        ("sum(orders.amount)", _LATER, "rate"),
    ],
    ids=["joined_field", "later_join"],
)
def test_a_project_still_refuses_an_aggregate_of_repeated_rows_beside_an_asof_join(
    tmp_path: Path, value: str, after: str, repeats: str
) -> None:
    """The proof covers the earlier fields through the asof JOIN only: one
    price serves many orders, and another JOIN needs its own key."""

    source = asof_query(
        _ASOF_LINE,
        after=after + "    group by orders.product_id\n",
        select=f"select p = orders.product_id, n = {value}",
    )
    assert [code for _, code, _ in _diagnostics(source)] == ["PIE-S2381"]
    ((code, message),) = _project_diagnostics(tmp_path / "p", source)
    assert code == "PIE-S2333"
    assert f"An aggregate may read rows repeated by JOIN {repeats};" in message


def test_a_project_admits_an_aggregate_when_the_asof_keys_match_a_unique_key(
    tmp_path: Path,
) -> None:
    """The ordinary JOIN proof: the asof `on` key matches `unique(id)`."""

    source = asof_query(
        "asof left join price on orders.id == price.id and "
        "orders.ordered_at >= price.valid_from",
        let="let price = prices_id",
        after="    group by orders.product_id\n",
        select="select p = orders.product_id, n = sum(orders.amount)",
    )
    assert _diagnostics(source) == []
    assert _project_diagnostics(tmp_path / "p", source) == []


@pytest.mark.parametrize(
    "lines",
    [
        "    let price = prices\n    asof left join price",
        "    let p = prices\n    let price = p\n    asof left join price",
        "    asof inner join prices",
    ],
    ids=["let", "let_chain", "direct"],
)
def test_a_project_lowers_an_asof_join_to_its_latest_row_test(
    tmp_path: Path, lines: str
) -> None:
    """A project admits the asof JOIN through a let, a let chain or directly;
    a refused form is not lowered and keeps its own refusal."""

    target = lines.rsplit(" ", 1)[1]
    source = SHAPES.format(connector="postgres") + (
        f"\nquery q:\n    from orders\n{lines} on orders.product_id == "
        f"{target}.product_id and orders.ordered_at >= {target}.valid_from\n"
        "    select order_id = orders.id\n"
    )
    assert _project_diagnostics(tmp_path / "admitted", source) == []
    assert _project_diagnostics(tmp_path / "strict", source.replace(">=", ">")) == [
        ("PIE-S2336", _STRICT)
    ]
