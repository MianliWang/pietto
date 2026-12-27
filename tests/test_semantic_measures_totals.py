"""What `total(...)` takes and where it may stand (Q15): each refusal at its place, in a file and
in a project, beside the nearest query that checks."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_sql_measures import schema, write_project
from _pietto_sql_totals import MODELS
from pietto.cli import main

MARK = "@"
BEFORE = schema("postgres") + MODELS + "query q:\n"
_BY_CUSTOMER = (
    "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
)

# name: (the query with MARK before the place of the refusal, its code, a part of its message, the
# nearest query that checks).
REFUSED: dict[str, tuple[str, str, str, str]] = {
    "a field": (
        _BY_CUSTOMER + "        x = total(@o_totalprice)\n",
        "PIE-S2908",
        "takes a measure, an aggregate or an expression of them",
        _BY_CUSTOMER + "        x = total(order_total)\n",
    ),
    "a key of the query": (
        _BY_CUSTOMER + "        x = total(order_total + @o_custkey)\n",
        "PIE-S2908",
        "takes a measure, an aggregate or an expression of them",
        _BY_CUSTOMER + "        x = total(order_total) + o_custkey\n",
    ),
    "a constant": (
        _BY_CUSTOMER + "        x = total(@2)\n",
        "PIE-S2908",
        "takes a measure, an aggregate or an expression of them",
        _BY_CUSTOMER + "        x = total(order_total * 2)\n",
    ),
    "a total of a total": (
        _BY_CUSTOMER + "        x = total(order_total / @total(order_total))\n",
        "PIE-S2908",
        "neither a window nor another total",
        _BY_CUSTOMER + "        x = total(order_total) / total(order_total)\n",
    ),
    "a measure that holds a total": (
        _BY_CUSTOMER + "        x = total(@order_share)\n",
        "PIE-S2908",
        "neither a window nor another total",
        _BY_CUSTOMER + "        x = order_share\n",
    ),
    "a key that the query does not group by": (
        _BY_CUSTOMER + "        x = total(order_total, by @o_orderpriority)\n",
        "PIE-S2908",
        "takes a GROUP BY key of the query",
        _BY_CUSTOMER + "        x = total(order_total, by o_custkey)\n",
    ),
    "a key of a query without group by": (
        "    from orders\n    select:\n        x = total(order_total, by @o_custkey)\n",
        "PIE-S2908",
        "takes a GROUP BY key of the query",
        "    from orders\n    select:\n        x = total(order_total)\n",
    ),
    "a name that nothing has": (
        "    from orders\n    group by @nope\n    select:\n        nope\n"
        "        x = total(order_total, by nope)\n",
        "PIE-S2102",
        "Unknown field: nope",
        _BY_CUSTOMER + "        x = total(order_total, by o_custkey)\n",
    ),
    "a measure that nothing has": (
        _BY_CUSTOMER + "        x = total(@nope)\n",
        "PIE-S2102",
        "Unknown field: nope",
        _BY_CUSTOMER + "        x = total(order_count)\n",
    ),
    "an unknown measure beside a valid total": (
        _BY_CUSTOMER + "        n = total(count())\n        x = total(@nope)\n",
        "PIE-S2102",
        "Unknown field: nope",
        _BY_CUSTOMER + "        n = total(count())\n        x = total(order_count)\n",
    ),
    "a total in an aggregate": (
        _BY_CUSTOMER + "        x = max(@total(order_total))\n",
        "PIE-S2311",
        "Nested aggregate total() is not supported",
        _BY_CUSTOMER
        + "        x = max(total(order_total)) window(order by o_custkey)\n",
    ),
    "a total in an any(...) of an aggregate": (
        _BY_CUSTOMER
        + "        x = sum(1 if any(n.n_nationkey == @total(order_count) for n in nation) else 0)\n",
        "PIE-S2311",
        "Nested aggregate total() is not supported",
        _BY_CUSTOMER
        + "        x = sum(1 if any(n.n_nationkey == orders.o_custkey for n in nation) else 0)\n",
    ),
    "a total in where": (
        _BY_CUSTOMER.replace(
            "    group by", "    where o_totalprice > @total(order_total)\n    group by"
        )
        + "        order_total\n",
        "PIE-S2308",
        "Aggregate total() is not allowed in where clause",
        _BY_CUSTOMER
        + "        order_total\n    having order_total > total(order_total) / 9\n",
    ),
    "a total in a let": (
        _BY_CUSTOMER.replace(
            "    group by", "    let t = @total(order_total)\n    group by"
        )
        + "        x = order_total / t\n",
        "PIE-S2308",
        "Aggregate total() is not allowed in let binding",
        _BY_CUSTOMER + "        x = order_total / total(order_total)\n",
    ),
    "a field beside a total of all rows": (
        "    from orders\n    select:\n        o_orderkey\n        x = @total(order_total)\n",
        "PIE-S2312",
        "without GROUP BY",
        "    from orders\n    group by o_orderkey\n    select:\n        o_orderkey\n"
        "        x = total(order_total)\n",
    ),
    "a total without a name": (
        _BY_CUSTOMER + "        order_total / @total(order_total)\n",
        "PIE-S2313",
        "requires an explicit alias",
        _BY_CUSTOMER + "        x = order_total / total(order_total)\n",
    ),
}


def _checked(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, query: str
) -> list[tuple[str, int, int, str]]:
    if mode == "file":
        path = tmp_path / "query.pietto"
        path.write_text(BEFORE + query, encoding="utf-8")
        main(["check", str(path), "--format", "json"])
    else:
        root = tmp_path / f"p{len(list(tmp_path.iterdir()))}"
        write_project(root, "postgres", {"main.pietto": BEFORE + query})
        main(["check", "--project", str(root), "--format", "json"])
    return [
        (d["code"], d["location"]["line"], d["location"]["column"], d["message"])
        for d in json.loads(capsys.readouterr().out)["diagnostics"]
        if d["severity"] == "error"
    ]


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("name", REFUSED)
def test_a_total_is_refused_where_its_fault_stands(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, mode: str
) -> None:
    query, code, text, accepted = REFUSED[name]
    assert _checked(tmp_path, capsys, mode, accepted) == []
    [(number, line)] = [
        (i, line) for i, line in enumerate(query.split("\n"), 1) if MARK in line
    ]
    [found] = _checked(tmp_path, capsys, mode, query.replace(MARK, ""))
    place = (BEFORE.count("\n") + number, line.index(MARK) + 1)
    assert found[:3] == (code, *place)
    assert text in found[3]
    assert "$" not in found[3]


@pytest.mark.parametrize(
    ("mode", "code"), [("file", "PIE-S2319"), ("project", "PIE-S2908")]
)
def test_a_total_of_an_output_in_an_any_of_a_window_is_refused(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, code: str
) -> None:
    query = (
        _BY_CUSTOMER + "        n = count()\n        r = rank() window("
        "order by (1 if any(c.n_nationkey == total(n) for c in nation) else 0))\n"
    )
    assert _checked(tmp_path, capsys, mode, query)[0][0] == code


@pytest.mark.parametrize("mode", ["file", "project"])
def test_a_def_named_total_keeps_its_meaning(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    """The builtin is no reserved name: a `def` that a module declares comes first."""

    query = (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        x = total(sum(o_totalprice))\n\n"
        "def total(x: Decimal | None) -> Decimal | None:\n    return x * 2\n"
    )
    assert _checked(tmp_path, capsys, mode, query) == []
    for key in ("o_custkey", "missing"):
        # The spelling belongs to the aggregate even when the key happens to exist.
        with_key = query.replace("o_totalprice))", f"o_totalprice), by {key})")
        [error] = _checked(tmp_path, capsys, mode, with_key)
        line = with_key.splitlines()[4]
        assert error[:3] == ("PIE-S2908", BEFORE.count("\n") + 5, line.index("by ") + 1)
        assert "no other call takes it" in error[3]


@pytest.mark.parametrize("mode", ["file", "project"])
def test_an_order_by_the_keys_is_whole_beside_totals(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    """Each group has one row of each total, also the group whose key is None."""

    query = (
        "    from orders\n    group by customer.nation.n_name, o_custkey\n    select:\n"
        "        customer.nation.n_name\n        o_custkey\n"
        "        part = order_total / total(order_total, by customer.nation.n_name)\n"
        "        place = row_number() window(order by n_name, o_custkey)\n"
        "    order by n_name, o_custkey\n    limit 3\n"
    )
    assert _checked(tmp_path, capsys, mode, query) == []


def test_an_invalid_average_beside_a_total_reports_the_authored_call(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    bad = _BY_CUSTOMER + "        x = round(avg(1.00) * total(max(o_totalprice)), 2)\n"
    [(code, _, _, message)] = _checked(tmp_path, capsys, "project", bad)
    assert code == "PIE-S2315"
    assert "Aggregate function avg" in message


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    ("test", "code"),
    [
        (
            "        r = rank() window(order by total(@o_orderkey, by o_custkey))\n",
            "PIE-S2102",
        ),
        (
            "        r = lag(total(@o_orderkey)) window(order by o_custkey)\n",
            "PIE-S2102",
        ),
        (
            "        r = rank() window(order by o_custkey)\n    qualify total(@o_orderkey) > 1 and r > 0\n",
            "PIE-S2102",
        ),
        ("    qualify rank() window(order by total(@o_orderkey)) == 1\n", "PIE-S2102"),
    ],
)
def test_a_total_resolves_a_name_where_it_was_written(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, test: str, code: str
) -> None:
    query = _BY_CUSTOMER + "        o_orderkey = sum(o_orderkey)\n" + test
    line = next(line for line in query.splitlines() if MARK in line)
    errors = _checked(tmp_path, capsys, mode, query.replace(MARK, ""))
    assert [e[:3] for e in errors] == [
        (code, (BEFORE + query).count("\n"), line.index(MARK) + 1)
    ]
    assert "Ambiguous field: o_orderkey" in errors[0][3]
    direct = query.replace("total(@o_orderkey", "total(sum(o_orderkey)")
    assert _checked(tmp_path, capsys, mode, direct) == []


@pytest.mark.parametrize("mode", ["file", "project"])
def test_totals_keep_independent_errors_on_both_sides_of_the_split(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    query = """    from orders
    where absent > 0
    select:
        n = total(count())
    qualify rank() window(order by n) + dense_rank() window(order by n) == 2
"""
    errors = _checked(tmp_path, capsys, mode, query)
    top = BEFORE.count("\n")
    assert [e[:3] for e in errors] == [
        ("PIE-S2102", top + 2, 11),
        ("PIE-S2103", top + 5, 13),
        ("PIE-S2103", top + 5, 41),
    ]


def test_an_aggregate_in_file_qualify_still_needs_groups_and_a_window(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    head = _BY_CUSTOMER + "        n = total(count())\n"
    test = "    qualify count() > 1\n"
    [error] = _checked(tmp_path, capsys, "file", head + test)
    assert error[:3] == ("PIE-S2308", (BEFORE + head + test).count("\n"), 13)
    assert "Aggregate count() is not allowed in qualify clause" in error[3]
    assert _checked(tmp_path, capsys, "file", head + "    qualify n > 1\n") == []
    window = "        r = rank() window(order by o_custkey)\n"
    assert _checked(tmp_path, capsys, "file", head + window + test) == []


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    ("extra", "code"),
    [
        ("        r = rank() window(order by n)\n", "PIE-S2312"),
        ("    having n > 0\n", "PIE-S2323"),
        ("    qualify rank() window(order by n) == 1\n", "PIE-S2103"),
    ],
)
def test_a_total_without_group_by_keeps_its_one_group_restrictions(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, extra: str, code: str
) -> None:
    for value in ("count()", "total(count())"):
        query = f"    from orders\n    select:\n        n = {value}\n{extra}"
        [error] = _checked(tmp_path, capsys, mode, query)
        assert error[0] == code


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    ("let", "window", "test"),
    [
        ("", "()", "total(count()) > 0"),
        (
            "    let w = window()\n    let v = window w\n",
            " v",
            "total(order_count) >= r",
        ),
        ("", "() + 1", "total(count()) > r and count() > 0"),
        ("", "(partition by o_custkey)", "0 < total(count())"),
    ],
)
def test_a_total_only_in_qualify_still_needs_groups_beside_a_window(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    mode: str,
    let: str,
    window: str,
    test: str,
) -> None:
    body = (
        f"    from orders\n{let}    select:\n        r = count() window{window}\n"
        f"    qualify {test}\n"
    )
    grouped = body.replace("    select:", "    group by o_custkey\n    select:")
    assert _checked(tmp_path, capsys, mode, grouped) == []
    last = (BEFORE + body).count("\n")
    expected = [("PIE-S2312", last - 1, 13)]
    if "partition" in window:
        expected = [("PIE-S2312", last, 13 + test.index("total("))]
    if "and count()" in test:
        expected.append(("PIE-S2308", last, 13))
    assert [e[:3] for e in _checked(tmp_path, capsys, mode, body)] == expected


@pytest.mark.parametrize("mode", ["file", "project"])
def test_a_computed_key_checks_the_source_of_its_fields(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    head = (
        "    from orders\n    let g = o_custkey + 1\n    group by g\n    select:\n"
        "        g\n        n = total(count())\n"
    )
    assert (
        _checked(tmp_path, capsys, mode, head + "    having orders.o_custkey + 1 > 2\n")
        == []
    )
    [error] = _checked(
        tmp_path, capsys, mode, head + "    having missing.o_custkey + 1 > 2\n"
    )
    assert error[0] == "PIE-S2102"
    assert "missing.o_custkey" in error[3]


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("swapped", [False, True])
def test_a_total_cannot_disambiguate_repeated_outputs(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, swapped: bool
) -> None:
    values = ["o_custkey", "count()"]
    if swapped:
        values.reverse()
    query = (
        _BY_CUSTOMER
        + "".join(f"        a = {v}\n" for v in values)
        + "        r = rank() window(order by total(a))\n"
    )
    [error] = _checked(tmp_path, capsys, mode, query)
    assert error[:3] == ("PIE-S2305", (BEFORE + query).count("\n") - 1, 9)


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("first", [False, True])
def test_total_ambiguities_do_not_hide_row_or_window_errors(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, first: bool
) -> None:
    x, y = "o_orderkey", "total(o_orderkey)"
    if first:
        x, y = y, x
    query = f"""    from orders
    where absent > 0
    group by o_custkey
    select:
        o_orderkey = sum(o_orderkey)
        r = rank() window(order by {x})
    qualify {y} > 1 and r > 0
"""
    errors = _checked(tmp_path, capsys, mode, query)
    locations = [
        (i, line.index(word) + 1)
        for i, line in enumerate((BEFORE + query).splitlines(), 1)
        for word in ["absent", "o_orderkey"]
        if word in line and line.lstrip().startswith(("where ", "r =", "qualify "))
    ]
    assert [e[:3] for e in errors] == [("PIE-S2102", *place) for place in locations]
    assert "Unknown field: absent" in errors[0][3]
    assert all("Ambiguous field: o_orderkey" in e[3] for e in errors[1:])


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("n", ["count()", "total(count())"])
@pytest.mark.parametrize(
    "use",
    [
        "    having ident(o_custkey) + 1 > 1\n",
        "        r = rank() window(order by ident(o_custkey) + 1)\n",
        "        r = rank() window(order by g)\n    qualify r > 0 and ident(o_custkey) + 1 > 1\n",
    ],
)
def test_writing_out_a_group_key_preserves_the_argument_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, n: str, use: str
) -> None:
    query = (
        "    from orders\n    let g = o_custkey + 1\n    group by g\n    select:\n"
        f"        g\n        n = {n}\n{use}\ndef ident(a: Text) -> Text:\n    return a\n"
    )
    at = (BEFORE + query).split("ident(", 1)[0]
    [error] = _checked(tmp_path, capsys, mode, query)
    assert error[:3] == (
        "PIE-S2395",
        at.count("\n") + 1,
        len(at.rsplit("\n", 1)[-1]) + 1,
    )
    assert _checked(tmp_path, capsys, mode, query.replace("Text", "Int")) == []


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("call", ["sum({})", "total(sum({}))"])
def test_equal_total_columns_still_check_each_inlined_argument(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, call: str
) -> None:
    query = (
        _BY_CUSTOMER
        + "        n = total(count())\n"
        + f"        a = {call.format('o_orderkey')}\n"
        + f"        b = {call.format('ident(o_orderkey)')}\n"
        + "\ndef ident(a: Text) -> Text:\n    return a\n"
    )
    [error] = _checked(tmp_path, capsys, mode, query)
    assert error[0] == "PIE-S2395"
    assert _checked(tmp_path, capsys, mode, query.replace("Text", "Int")) == []


@pytest.mark.parametrize("mode", ["file", "project"])
def test_a_bad_total_key_is_independent_of_its_value_and_input(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    query = """    from orders
    where absent > 0
    group by o_custkey
    select:
        o_orderkey = sum(o_orderkey)
        r = rank() window(order by total(o_orderkey, by o_orderpriority))
"""
    top = BEFORE.count("\n")
    line = query.splitlines()[-1]
    assert [error[:3] for error in _checked(tmp_path, capsys, mode, query)] == [
        ("PIE-S2102", top + 2, 11),
        ("PIE-S2102", top + 6, line.index("o_orderkey") + 1),
        ("PIE-S2908", top + 6, line.index("o_orderpriority") + 1),
    ]


@pytest.mark.parametrize("mode", ["file", "project"])
def test_only_outer_project_qualify_prefers_the_joined_output_in_a_total(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    head = """    from orders
    let d = orders
    cross join d
    group by orders.o_custkey
    select:
        orders.o_custkey
        o_orderkey = count()
"""
    outer = (
        head
        + "        r = rank() window(order by orders.o_custkey)\n"
        + "    qualify total(o_orderkey) > 1 and r > 0\n"
    )
    hidden = head + "    qualify rank() window(order by total(o_orderkey)) > 0\n"
    expected = [] if mode == "project" else ["PIE-S2335"]
    assert [e[0] for e in _checked(tmp_path, capsys, mode, outer)] == expected
    assert [e[0] for e in _checked(tmp_path, capsys, mode, hidden)] == ["PIE-S2335"]


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("clause", ["select", "having", "qualify", "window"])
def test_a_computed_key_cannot_swallow_a_model_path_ambiguity(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, clause: str
) -> None:
    read = "lines.o_orderkey + 1"
    use = {
        "select": f"        shown = {read}\n",
        "having": f"    having {read} > 1\n",
        "qualify": f"        r = rank() window(order by g)\n    qualify {read} > 1\n",
        "window": f"        r = rank() window(order by {read})\n",
    }[clause]
    query = (
        """    let lines = orders
    from lines
    let g = o_orderkey + 1
    group by g
    select:
        g
        z = total(count())
"""
        + use
    )
    [error] = _checked(tmp_path, capsys, mode, query)
    assert error[:3] == (
        "PIE-S2905",
        (BEFORE + query).count("\n"),
        use.splitlines()[-1].index(read) + 1,
    )
    assert _checked(tmp_path, capsys, mode, query.replace("lines", "src")) == []

    combined = query.replace(
        "    group by", "    where absent > 0\n    group by"
    ).replace("        z =", "        bad = sum(missing)\n        z =")
    errors = _checked(tmp_path, capsys, mode, combined)
    lines = (BEFORE + combined).splitlines()
    assert [e[:3] for e in errors] == [
        (code, i, line.index(name) + 1)
        for i, line in enumerate(lines, 1)
        for code, name in [
            ("PIE-S2102", "absent"),
            ("PIE-S2102", "missing"),
            ("PIE-S2905", read),
        ]
        if name in line
    ]


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    ("let", "window"),
    [
        ("", "(order by total(count()))"),
        ("    let w = window(order by total(count()))\n", " w"),
        ("    let w = window(order by total(order_count))\n", " w"),
        ("    let w = window(order by total(count()))\n    let v = window w\n", " v"),
    ],
)
def test_total_in_a_window_needs_groups_also_when_named(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, let: str, window: str
) -> None:
    body = f"    from orders\n{let}    select:\n        r = rank() window{window}\n"
    [error] = _checked(tmp_path, capsys, mode, body)
    assert error[0] == "PIE-S2312"
    grouped = body.replace("    select:", "    group by o_custkey\n    select:")
    assert _checked(tmp_path, capsys, mode, grouped) == []


@pytest.mark.parametrize("mode", ["file", "project"])
def test_an_unused_total_cannot_supply_a_missing_group_aggregate(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    body = """    from orders
    let w = window(order by total(count()))
    let v = window w
    group by o_custkey
    select:
        o_custkey
        r = count() window()
"""
    [error] = _checked(tmp_path, capsys, mode, body)
    assert error[:3] == ("PIE-S2320", BEFORE.count("\n") + 4, 5)
    assert _checked(tmp_path, capsys, mode, body.replace("window()", "window v")) == []


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    ("key", "code"),
    [
        ("total(order_count)", None),
        ("total(@2)", "PIE-S2908"),
        ("total(@o_orderkey)", "PIE-S2908"),
        ("@total(order_count, order_count)", "PIE-S2908"),
        ("total(sum(@missing))", "PIE-S2102"),
        ("total(@sum(o_orderpriority))", "PIE-S2314"),
        ("total(count(), by @o_orderkey)", "PIE-S2908"),
    ],
)
def test_an_unused_window_still_checks_its_total(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    mode: str,
    key: str,
    code: str | None,
) -> None:
    window = f"    let w = window(order by {key})\n"
    body = "    from orders\n" + window.replace(MARK, "") + "    select c = 1\n"
    expected = (
        [] if code is None else [(code, BEFORE.count("\n") + 2, window.index(MARK) + 1)]
    )
    assert [e[:3] for e in _checked(tmp_path, capsys, mode, body)] == expected


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    "key",
    [
        "total(bad(order_count))",
        "bad(total(order_count))",
        "total(bad(order_count + 1))",
    ],
)
def test_an_unused_window_checks_def_arguments_on_a_measure(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, key: str
) -> None:
    window = f"    let w = window(order by {key})\n"
    body = (
        "    from orders\n" + window + "    select c = 1\n"
        "\ndef bad(x: Text) -> Text:\n    return x\n"
    )
    [error] = _checked(tmp_path, capsys, mode, body)
    assert error[:3] == ("PIE-S2395", BEFORE.count("\n") + 2, window.index("bad(") + 1)
    assert _checked(tmp_path, capsys, mode, body.replace("Text", "Int")) == []


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    "clause",
    [
        "    having total(bad(a)) > 0\n",
        "        r = rank() window(order by total(bad(a)))\n",
        "        r = rank() window(order by o_custkey)\n    qualify total(bad(a)) > 0\n",
    ],
)
def test_a_total_checks_a_parameter_even_if_the_alias_has_checked_one(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, clause: str
) -> None:
    query = (
        _BY_CUSTOMER
        + "        a = good(count())\n"
        + clause
        + "\ndef good(v: Int) -> Int:\n    return v\n"
        + "\ndef bad(v: Text) -> Text:\n    return v\n"
    )
    [error] = _checked(tmp_path, capsys, mode, query)
    assert error[:3] == (
        "PIE-S2395",
        (BEFORE + query.split("bad(a)")[0]).count("\n") + 1,
        clause.splitlines()[-1].index("bad(a)") + 1,
    )
    assert _checked(tmp_path, capsys, mode, query.replace("Text", "Int")) == []


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("field", ["o_orderkey", "orders.o_orderkey"])
def test_a_hidden_window_does_not_hide_an_unavailable_qualify_field(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str, field: str
) -> None:
    query = f"""    from orders
    select:
        n = total(count())
    qualify rank() window(order by n) == 1 and {field} > 0
"""
    last = (BEFORE + query).count("\n")
    assert [e[:3] for e in _checked(tmp_path, capsys, mode, query)] == [
        ("PIE-S2103", last, 13),
        ("PIE-S2102", last, query.splitlines()[-1].index(field) + 1),
    ]


@pytest.mark.parametrize("mode", ["file", "project"])
def test_a_total_reports_the_mixed_projection_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    query = """    from orders
    select:
        o_orderkey
        n = total(count())
        r = rank() window(order by n)
"""
    [error] = _checked(tmp_path, capsys, mode, query)
    assert error[:3] == ("PIE-S2312", (BEFORE + query).count("\n") - 1, 13)
