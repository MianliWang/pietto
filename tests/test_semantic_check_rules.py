"""`check NAME:` blocks (Q16a) as `pietto check` and `pietto check --project` check them:
the body is checked as a query body, the condition as a Bool over the body's rows or groups,
and a check's name, select and condition are refused where they stand."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any
import shutil

import pytest

import _pietto_cli_public as cli
from _pietto_project_package import _TreePackage, _write_package_tree
from pietto.cli import main
from pietto.compiler import compile_sql
from pietto.execution import CompileRejected, compile_query

REPO_ROOT = Path(__file__).resolve().parents[1]

MODEL = """shape Order:
    o_orderkey: Int
    o_total: Float | None

shape Line:
    l_orderkey: Int
    l_extendedprice: Float
    l_discount: Float
    l_returnflag: Text

source orders: Order = postgres.table("orders")

source lineitem: Line = postgres.table("lineitem")

relationship LineOrder(l: Line, o: Order):
    l.l_orderkey == o.o_orderkey
"""

CHECKS = """
check lines_have_orders:
    from lineitem
    ensure any(LineOrder(lineitem, o) for o in orders)

check one_row_per_order:
    from orders
    group by o_orderkey
    ensure count() == 1

check positive_net:
    from lineitem
    let net = l_extendedprice * (1 - l_discount)
    where l_returnflag != "R"
    ensure net > 0
"""

# Each a check refused where it stands, with (code, line, column) after MODEL's 16 lines.
INVALID = {
    # Each condition reads the value 1,100 times, and each read is a copy of it.
    "expansion": (
        "".join(
            f"\ncheck {name}:\n    from orders\n"
            f"    select v = coalesce({', '.join(['o_total'] * 1000)})\n"
            f"    ensure coalesce({', '.join(['v'] * 1100)}) > 0\n"
            for name in "cd"
        ),
        [("PIE-S2399", 21, 12), ("PIE-S2399", 26, 12)],
    ),
    "not_bool": (
        "\ncheck c:\n    from orders\n    ensure o_orderkey + 1\n",
        [("PIE-S2808", 20, 12)],
    ),
    "output_not_bool": (
        "\ncheck c:\n    from orders\n    select key = o_orderkey + 1\n    ensure key\n",
        [("PIE-S2808", 21, 12)],
    ),
    "grouped_not_bool": (
        "\ncheck c:\n    from orders\n    group by o_orderkey\n    ensure count()\n",
        [("PIE-S2808", 21, 12)],
    ),
    "unknown_name": (
        "\ncheck c:\n    from orders\n    ensure o_missing > 0\n",
        [("PIE-S2102", 20, 12)],
    ),
    "unknown_key": (
        "\ncheck c:\n    from orders\n    group by zone\n"
        "    ensure zone > 1 and count() > 1\n",
        [("PIE-S2102", 20, 14)],
    ),
    "unknown_keys": (
        "\ncheck c:\n    from orders\n    group by zone, o_orderkey, area\n"
        "    select zone, copies = count()\n    ensure zone > 1 and area > 1\n",
        [("PIE-S2102", 20, 14), ("PIE-S2102", 20, 32)],
    ),
    # The body's `where` adds a query to the analysis, which hides no error.
    "literal": (
        "\ncheck c:\n    from orders\n    where o_orderkey < 9223372036854775808\n"
        "    ensure o_orderkey > 0\n",
        [("PIE-S2364", 20, 24)],
    ),
    "misspelled_output": (
        "\ncheck c:\n    from orders\n    select key = o_orderky\n    ensure key > 0\n",
        [("PIE-S2102", 20, 18)],
    ),
    "group_scope": (
        "\ncheck c:\n    from orders\n    group by o_orderkey\n"
        "    select copies = count()\n    ensure o_total > 0\n",
        [("PIE-S2808", 22, 12)],
    ),
    "ambiguous_output": (
        "\ncheck c:\n    from lineitem\n    select l_discount = l_discount * 100.0\n"
        "    ensure l_discount < 1.0\n",
        [("PIE-S2102", 21, 12)],
    ),
    "larger_of_two_types": (
        "\ncheck c:\n    from lineitem\n    select n = l_orderkey, flag = l_returnflag\n"
        "    ensure max(n, flag) is not None\n",
        [("PIE-S2104", 21, 12)],
    ),
    "duplicate": (
        "\ncheck c:\n    from orders\n    ensure o_orderkey > 0\n"
        "\ncheck c:\n    from orders\n    ensure o_orderkey > 1\n",
        [("PIE-S2001", 22, 1)],
    ),
    "named_like_a_query": (
        "\nquery c:\n    from orders\n    select o_orderkey\n"
        "\ncheck c:\n    from orders\n    ensure o_orderkey > 0\n",
        [("PIE-S2001", 22, 1)],
    ),
    "read_by_a_query": (
        "\ncheck c:\n    from orders\n    ensure o_orderkey > 0\n"
        "\nquery q:\n    from c\n    select o_orderkey\n",
        [("PIE-S2301", 23, 5)],
    ),
}


NOT_BOOL = "\ncheck not_bool:\n    from orders\n    ensure o_orderkey + 1\n"

# Each a check whose condition reads an output named like a name of its body, which is checked
# as a query's body is, with NOT_BOOL after it, which is still checked: (code, line, column).
NAMED_LIKE_THE_BODY = {
    "row_let": (
        "\ncheck c:\n    from lineitem\n    let net = 1.0\n    select net = l_discount\n"
        "    ensure net > 0.0\n",
        [("PIE-S2329", 20, 5), ("PIE-S2808", 26, 12)],
    ),
    "alias_let": (
        "\ncheck c:\n    let o = orders\n    from lineitem\n"
        "    inner join o on lineitem.l_orderkey == o.o_orderkey\n"
        "    select o = l_discount\n    ensure o > 0.0\n",
        [("PIE-S2808", 27, 12)],
    ),
    "two_outputs": (
        "\ncheck c:\n    from lineitem\n    select:\n        a = l_discount\n"
        "        a = l_extendedprice\n    ensure a > 0.0\n",
        [("PIE-S2305", 22, 9), ("PIE-S2808", 27, 12)],
    ),
    "from_input": (
        "\ncheck c:\n    from lineitem\n    select lineitem = l_discount\n"
        "    ensure lineitem > 0.0\n",
        [("PIE-S2808", 25, 12)],
    ),
}


def _file(tmp_path: Path, text: str, capsys: pytest.CaptureFixture[str]) -> dict:
    path = tmp_path / "rules.pietto"
    path.write_text(text, encoding="utf-8")
    main(["check", str(path), "--format", "json"])
    return json.loads(capsys.readouterr().out)


def _project(root: Path, checks: str, capsys: pytest.CaptureFixture[str]) -> dict:
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    exports = "\nexport (source orders, source lineitem, relationship LineOrder)\n"
    (root / "model.pietto").write_text(MODEL + exports, encoding="utf-8")
    header = 'from "model.pietto" import (source orders, source lineitem, relationship LineOrder)\n'
    (root / "rules.pietto").write_text(header + checks, encoding="utf-8")
    main(["check", "--project", str(root), "--format", "json"])
    return json.loads(capsys.readouterr().out)


def _found(document: dict) -> list[tuple[str, int, int]]:
    return [
        (d["code"], d["location"]["line"], d["location"]["column"])
        for d in document["diagnostics"]
    ]


def _found_in(
    project: bool, tmp_path: Path, text: str, capsys: pytest.CaptureFixture[str]
) -> list[tuple[str, int, int]]:
    """The (code, line, column) of each diagnostic of `text` after MODEL, as a file or module."""
    if not project:
        return _found(_file(tmp_path, MODEL + text, capsys))
    # The project module has the one import line in place of MODEL's 16 lines.
    found = _found(_project(tmp_path, text, capsys))
    return [(code, line + 15, column) for code, line, column in found]


def test_a_file_with_check_blocks_checks(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    document = _file(tmp_path, MODEL + CHECKS, capsys)
    assert document["ok"] is True
    assert document["diagnostics"] == []


def test_a_project_module_with_check_blocks_checks(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    document = _project(tmp_path, CHECKS, capsys)
    assert document["ok"] is True, document["diagnostics"]
    assert document["diagnostics"] == []


@pytest.mark.parametrize("case", sorted(INVALID))
def test_a_check_is_refused_where_it_stands_in_a_file(
    case: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text, expected = INVALID[case]
    document = _file(tmp_path, MODEL + text, capsys)
    assert document["ok"] is False
    assert _found(document) == expected


@pytest.mark.parametrize(
    "case",
    [
        "not_bool",
        "output_not_bool",
        "grouped_not_bool",
        "duplicate",
        "group_scope",
        "ambiguous_output",
        "larger_of_two_types",
        "read_by_a_query",
        "unknown_key",
        "unknown_keys",
    ],
)
def test_a_check_is_refused_where_it_stands_in_a_project(
    case: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text, expected = INVALID[case]
    document = _project(tmp_path, text, capsys)
    assert document["ok"] is False
    # The project module has the one import line in place of MODEL's 16 lines.
    assert [
        (code, line + 15, column) for code, line, column in _found(document)
    ] == expected
    assert {d["location"]["path"] for d in document["diagnostics"]} == {"rules.pietto"}


def test_explain_reports_a_module_error_without_refusing_the_checks(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _project(tmp_path, INVALID["read_by_a_query"][0], capsys)
    explained = cli.run("explain", "--project", ".", "--format", "json", cwd=tmp_path)
    assert (explained.code, explained.codes) == (1, ["PIE-S2301"])


def test_the_ensure_message_names_the_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    document = _file(tmp_path, MODEL + INVALID["not_bool"][0], capsys)
    (diagnostic,) = document["diagnostics"]
    assert diagnostic["message"] == (
        "The ensure condition of check c must be Bool; a row violates the check where"
        " it is false or None"
    )
    assert diagnostic["severity"] == "error"


def test_a_check_reads_its_select_outputs_and_group_keys(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = """
check net_output:
    from lineitem
    select net = l_extendedprice * (1 - l_discount)
    ensure net > 0

check copies:
    from orders
    group by o_orderkey
    select copies = count()
    ensure copies == 1 and o_orderkey > 0

check guarded:
    from orders
    ensure o_total is None or o_total > 0
"""
    assert _file(tmp_path, MODEL + text, capsys)["diagnostics"] == []


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize(
    "body",
    [
        # The relation of the test has the field that the output reads, or one of the output's name.
        "select b = o_orderkey\n    ensure any(o.o_orderkey == b for o in orders)",
        "select b = o_total > 1.0\n    ensure any(o.o_total > 1.0 and b for o in orders)",
        "select o_total\n    ensure any(o.o_total == o_total for o in orders)",
        "group by o_orderkey\n    select o_total = count()\n"
        "    ensure any(o.o_orderkey == o_total for o in orders)",
        "inner join lineitem on LineOrder(lineitem, orders)\n"
        "    select b = LineOrder(lineitem, orders)\n"
        "    ensure any(b and l.l_orderkey == 1 for l in lineitem)",
        # What a `let` cannot hold.
        "select b = now()\n    ensure any(orders.o_orderkey == 1 and b is not None for orders in orders)",
        # The row has the relation's name, or the output's.
        "select b = any(LineOrder(l, orders) for l in lineitem)\n"
        "    ensure any(b and lineitem.l_orderkey == 1 for lineitem in lineitem)",
        "select b = o_orderkey + 1\n    ensure b > 1 and any(b.o_orderkey == 1 for b in orders)",
        "group by o_orderkey\n    ensure o_orderkey > 1 and "
        "any(o_orderkey.o_total is None for o_orderkey in orders)",
        # The name of an input is no value, so this is the field of the row.
        "let l_discount = orders\n"
        "    inner join l_discount on l_discount.o_orderkey == orders.o_orderkey\n"
        "    group by orders.o_orderkey\n    ensure any(l_discount > 0.5 for l in lineitem)",
    ],
)
def test_a_condition_reads_an_output_beside_any_row(
    project: bool, body: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = f"\ncheck c:\n    from orders\n    {body}\n"
    assert _found_in(project, tmp_path, text, capsys) == []


KEY_ROWS = "\nquery keys:\n    from lineitem\n    select l_orderkey\n"


def test_a_condition_reads_the_relation_behind_an_output_beside_a_row(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A `let` holds no `in` over a relation, so only its operand is read through one."""
    text = (
        KEY_ROWS + "\ncheck c:\n    from orders\n"
        "    select b = o_orderkey in keys\n"
        "    ensure any(b and orders.o_total is None for orders in orders)\n"
    )
    assert _found_in(True, tmp_path, text, capsys) == []


def test_a_collect_output_in_a_project_check_is_refused(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = "\ncheck c:\n    from orders\n    select lines = collect lineitem\n    ensure o_orderkey > 0\n"
    document = _project(tmp_path, text, capsys)
    assert ("PIE-S2808", 5, 12) in _found(document)


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize(
    "window", ["", ", rn = row_number() window(order by o_orderkey)"]
)
def test_a_condition_that_reads_a_collect_output_has_no_further_error(
    project: bool, window: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (
        f"\ncheck c:\n    from orders\n    select lines = collect lineitem{window}\n"
        f"    ensure lines is None{' and rn == 1' if window else ''}\n"
    )
    found = _found_in(project, tmp_path, text + NOT_BOOL, capsys)
    assert found == [("PIE-S2808", 20, 12), ("PIE-S2808", 25, 12)]


TWO_KEYS = """
check c:
    from orders
    let o = orders
    inner join o on o.o_orderkey == orders.o_orderkey
    group by {}
"""


@pytest.mark.parametrize("project", [False, True])
def test_a_key_of_several_grouping_sets_is_one_key(
    project: bool, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """However many sets list it, with or without the name of the input before it."""

    def found(text: str) -> list[tuple[str, int, int]]:
        return _found_in(project, tmp_path, text, capsys)

    ensure = (
        "ensure grouping(l_discount) or l_discount > 0.0 and lineitem.l_discount < 9.0"
    )
    sets = "grouping sets((l_returnflag), (l_discount), (l_returnflag, lineitem.l_discount))"
    text = f"\ncheck c:\n    from lineitem\n    group by {sets}\n"
    assert found(f"{text}    {ensure}\n") == []
    assert found(f"{text}    select lines = count()\n    {ensure}\n") == []
    joined = TWO_KEYS.format("grouping sets((o.o_total), (o.o_orderkey, o.o_total))")
    assert found(f"{joined}    ensure o_total > 0.0\n") == []
    lines = "    from lineitem\n    inner join orders on LineOrder(lineitem, orders)\n"
    for first, second in (("orders.o_total", "o_total"), ("o_total", "orders.o_total")):
        text = f"\ncheck c:\n{lines}    group by grouping sets(({first}), (l_discount, {second}))\n"
        text += "    select orders.o_total, lines = count()\n    ensure o_total > 0.0\n"
        assert found(text) == []


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize(
    "keys", ["orders.o_total, o.o_total", "o.o_total, orders.o_total"]
)
def test_the_last_name_of_two_group_keys_is_ambiguous(
    project: bool, keys: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Whatever the order of the keys. An output of that name can say which one is meant."""

    def found(rest: str) -> list[tuple[str, int, int]]:
        return _found_in(project, tmp_path, TWO_KEYS.format(keys) + rest, capsys)

    assert found("    ensure o_total > 0.0\n") == [("PIE-S2335", 23, 12)]
    assert found("    ensure max(o_total, 1.0) > 0.0\n") == [("PIE-S2335", 23, 16)]
    assert found("    ensure o.o_total > 0.0 and orders.o_total > 0.0\n") == []
    select = "    select {}, copies = count()\n    ensure o_total > 0.0\n"
    assert found(select.format("o.o_total")) == []
    assert found(select.format("o_total = o.o_total + 1.0")) == [("PIE-S2102", 24, 12)]


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize(
    ("body", "of_an_input", "of_the_row"),
    [
        (
            "let o = orders\n    inner join o on o.o_orderkey == orders.o_orderkey\n"
            "    group by orders.o_total, o.o_total",
            "write orders.o_total or o.o_total",
            "write orders.o_total or o.o_total, and give the row orders another name",
        ),
        (
            "group by o_total\n    select o_total = count()",
            "write orders.o_total, or give the output another name",
            "SELECT output; give the output another name",
        ),
        (
            "select o_total = o_orderkey + 1",
            "write orders.o_total, or give the output another name",
            "SELECT output; give the output another name",
        ),
    ],
)
def test_the_way_out_of_an_ambiguous_name_reads_no_row(
    project: bool,
    body: str,
    of_an_input: str,
    of_the_row: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """In the test of a row `orders` the name `orders.o_total` is a field of the row."""
    for row, way in (("l", of_an_input), ("orders", of_the_row)):
        text = f"""
check c:
    from orders
    {body}
    ensure any(o_total > 1 for {row} in lineitem)
"""
        if project:
            document = _project(tmp_path, text, capsys)
        else:
            document = _file(tmp_path, MODEL + text, capsys)
        (found,) = document["diagnostics"]
        assert found["location"]["column"] == 16
        assert found["message"].endswith(way)


def test_a_condition_reads_window_outputs_group_tests_and_none(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = """
check first_line_only:
    from lineitem
    select:
        rn = row_number() window(partition by l_orderkey order by l_discount)
    ensure rn == 1

check running:
    from lineitem
    select:
        total = sum(l_discount) window(partition by l_orderkey)
    ensure total < 10.0 and l_discount >= 0.0

check share:
    from lineitem
    select:
        share = l_discount - avg(l_discount * 2.0) window(partition by l_orderkey)
    ensure share < 10.0 and l_discount >= 0.0

check no_big_discount:
    from lineitem
    group by l_orderkey
    ensure not any(o.l_discount > 0.5 for o in group)

check unknown_rows:
    from lineitem
    ensure l_discount > 0.0 or None

check never:
    from lineitem
    ensure None
"""
    # No check reports a warning either.
    assert _file(tmp_path, MODEL + text, capsys)["diagnostics"] == []
    assert _project(tmp_path, text, capsys)["diagnostics"] == []


PAIRS = """
check beside_a_field:
    from lineitem
    ensure max(l_extendedprice, l_discount) < 10.0 or l_returnflag == "R"

check in_the_select:
    from lineitem
    select larger = max(l_extendedprice, l_discount)
    ensure larger < 10.0 or l_returnflag == "R"

check over_an_output:
    from lineitem
    group by l_orderkey
    select copies = count()
    ensure max(copies, 2) < 10

check over_a_key:
    from lineitem
    group by l_orderkey
    ensure min(l_orderkey, 2) > 0

check over_a_window:
    from lineitem
    select rn = row_number() window(partition by l_orderkey order by l_discount)
    ensure min(rn, 2) == 1

check over_a_number:
    from lineitem
    let least = 2
    group by l_orderkey
    ensure max(count(), least) < 10 and min(l_orderkey, least) > 0

check over_a_key_by_another_name:
    from lineitem
    inner join orders on orders.o_orderkey == lineitem.l_orderkey
    group by o_orderkey
    ensure max(count(), orders.o_orderkey) > 3

check over_a_key_of_a_join_and_a_number:
    from lineitem
    inner join orders on orders.o_orderkey == lineitem.l_orderkey
    let least = 2
    group by orders.o_orderkey
    ensure max(o_orderkey, least) > 3
"""


@pytest.mark.parametrize("project", [False, True])
def test_the_larger_of_two_values_makes_no_group(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], project: bool
) -> None:
    """`max(a, b)` and `min(a, b)` are the larger and the smaller of two values; with one argument
    they are aggregates. Over groups they read what an output reads, or the outputs themselves."""
    assert _found_in(project, tmp_path, PAIRS, capsys) == []
    both = PAIRS.replace(
        "group by l_orderkey\n    ensure max(count(), least)",
        "group by l_orderkey\n    select n = count()\n    ensure max(n, least)",
    )
    assert _found_in(project, tmp_path, both, capsys) == [("PIE-S2808", 48, 19)]
    alone = PAIRS.replace("max(l_extendedprice, l_discount)", "max(l_discount)")
    assert _found_in(project, tmp_path, alone, capsys) == [
        ("PIE-S2808", 20, 38),
        ("PIE-S2808", 25, 29),
    ]


def test_the_larger_of_a_measure_and_a_value_is_one_of_each_group(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Only an output reads a measure, and such a pair stands for one; a measure alone does not."""
    model = "\nmodel orders:\n    order_count = count()\n    total = sum(o_total)\n"
    text = f"""{model}
check whole:
    from orders
    ensure max(order_count, 2) < 10

check by_key:
    from orders
    group by o_orderkey
    ensure min(max(order_count, 2), sum(o_orderkey)) < 10 or o_orderkey == 1

check selected:
    from orders
    group by o_orderkey
    select n = max(order_count, 2), order_count
    ensure n < 10 and max(order_count, n) < 10
"""
    assert _file(tmp_path, MODEL + text, capsys)["diagnostics"] == []
    alone = text.replace(
        "max(order_count, 2) < 10\n\ncheck by", "order_count < 10\n\ncheck by"
    )
    assert [
        d["code"] for d in _file(tmp_path, MODEL + alone, capsys)["diagnostics"]
    ] == ["PIE-S2808"]


@pytest.mark.parametrize(
    "keys",
    [
        "orders.o_total, o.o_total",
        "grouping sets((orders.o_total), (orders.o_total, o.o_total))",
    ],
)
def test_an_ambiguous_group_key_names_each_key(
    keys: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = TWO_KEYS.format(keys) + "    ensure o_total > 0.0\n"
    (diagnostic,) = _file(tmp_path, MODEL + text, capsys)["diagnostics"]
    assert (
        diagnostic["message"]
        == "Ambiguous field: o_total; write orders.o_total or o.o_total"
    )


@pytest.mark.parametrize(
    ("keys", "listed"),
    [
        ("l_orderkey", "l_orderkey"),
        (
            "grouping sets((l_orderkey), (l_returnflag, lineitem.l_orderkey))",
            "lineitem.l_orderkey, l_returnflag",
        ),
    ],
)
def test_a_grouped_condition_names_what_its_groups_read(
    keys: str, listed: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = f"\ncheck c:\n    from lineitem\n    group by {keys}\n    ensure l_discount > 0.0\n"
    document = _file(tmp_path, MODEL + text, capsys)
    assert [(d["code"], d["message"]) for d in document["diagnostics"]] == [
        (
            "PIE-S2808",
            "The ensure condition of check c reads l_discount outside its groups: with group by"
            f" or an aggregate it reads only the group keys ({listed}), the select's outputs"
            " (none) and aggregates",
        )
    ]


@pytest.mark.parametrize("project", [False, True])
def test_beside_subtotals_over_a_path_a_condition_names_the_let_that_is_no_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], project: bool
) -> None:
    text = """
model lineitem:
    parent = orders on parent.o_orderkey == lineitem.l_orderkey

check c:
    from lineitem
    let u = coalesce(l_orderkey, 0)
    group by {}
    ensure max(u, 1) > 1
"""
    for keys in ("parent.o_total", "rollup(parent.o_total)", "rollup(l_orderkey)"):
        document = (_project if project else _file)(
            tmp_path,
            text.format(keys) if project else MODEL + text.format(keys),
            capsys,
        )
        assert [
            (d["code"], d["message"], d["suggestion"]) for d in document["diagnostics"]
        ] == [
            (
                "PIE-S2318",
                "Grouped projection is not a GROUP BY key: u; add u to `group by`",
                "add u to `group by`",
            )
        ], keys


def test_a_table_function_check_reports_an_unknown_field_where_it_stands(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = "\ncheck days:\n    from generate_series(1, 31, 1) as n\n    ensure n.missing > 0\n"
    document = _project(tmp_path, text, capsys)
    assert _found(document) == [("PIE-S2102", 5, 12)]


def test_a_check_that_selects_a_nested_relation_is_refused(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = """
query line_lists:
    let order_lines:
        capture orders
        from lineitem
        where lineitem.l_orderkey == orders.o_orderkey
        select l_orderkey, l_discount
        order by l_discount
    from orders
    select o_orderkey, lines = collect order_lines

check nested:
    from line_lists
    select listed = lines
    ensure o_orderkey > 0
"""
    document = _project(tmp_path, text, capsys)
    assert _found(document) == [("PIE-S2808", 15, 12)]
    assert (
        "selects nested relation field lines" in document["diagnostics"][0]["message"]
    )


def test_schema_one_checks_share_one_namespace(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "a.pietto").write_text(
        MODEL + "\ncheck c:\n    from orders\n    ensure o_orderkey > 0\n",
        encoding="utf-8",
    )
    (tmp_path / "b.pietto").write_text(
        "check c:\n    from orders\n    ensure o_orderkey < 1000\n", encoding="utf-8"
    )
    main(["check", "--project", str(tmp_path), "--format", "json"])
    document = json.loads(capsys.readouterr().out)
    assert [
        (d["location"]["path"], d["code"], d["message"])
        for d in document["diagnostics"]
    ] == [("b.pietto", "PIE-S2001", "Duplicate symbol name in check namespace: c")]


def test_text_check_project_reports_a_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _project(tmp_path, INVALID["not_bool"][0], capsys)
    assert main(["check", "--project", str(tmp_path)]) == 1
    assert "rules.pietto:5:12 PIE-S2808 error: The ensure condition of check c" in (
        capsys.readouterr().err
    )


@pytest.mark.parametrize("condition", ["v > 0.0", "v + 1.0"])
def test_a_dependency_package_checks_its_checks(tmp_path: Path, condition: str) -> None:
    model = (
        'shape Row:\n    id: Int\n    v: Float\n\nsource rows: Row = postgres.table("rows")\n'
        f"\ncheck positive:\n    from rows\n    ensure {condition}\n\nexport (source rows)\n"
    )
    main_module = (
        'from "package:example/geo/model.pietto" import (source rows)\n\n'
        "query q:\n    from rows\n    select id\n"
    )
    _write_package_tree(
        tmp_path,
        _TreePackage("deps/geo", "geo", assets=(("model.pietto", model.encode()),)),
        _TreePackage(
            ".",
            "root",
            assets=(("main.pietto", main_module.encode()),),
            dependencies=("deps/geo",),
        ),
    )
    checked = cli.run("check", "--project", ".", cwd=tmp_path)
    explained = cli.run("explain", "--project", ".", "--format", "json", cwd=tmp_path)
    if condition == "v > 0.0":
        assert (checked.code, explained.code) == (0, 0), checked.text
    else:
        assert (checked.code, explained.code) == (1, 1)
        assert b"deps/geo/model.pietto:9:12 PIE-S2808 error" in checked.err
        assert "PIE-S2808" in explained.codes


def _example_with_check(root: Path, condition: str) -> None:
    shutil.copytree(REPO_ROOT / "examples" / "projects" / "postgres", root)
    with (root / "main.pietto").open("a", encoding="utf-8") as module:
        module.write(
            "\nchange planned:\n    create table app.lines2: Line\n"
            f"\ncheck positive_qty:\n    from lines\n    ensure {condition}\n"
        )


_SELECTION = (
    "--module main.pietto --kind query --name order_totals --dialect postgres"
    " --emission-contract contract.json"
)
PROJECT_COMMANDS = {
    "emit-sql": f"emit-sql --project . {_SELECTION} --format json",
    "emit-sql --all": "emit-sql --project . --all --dialect postgres"
    " --emission-contract contract.json --format json",
    "explain": "explain --project . --format json",
    "explain --lineage": "explain --lineage --project . --format json",
    "explain --uses": "explain --lineage --project . --uses lines.qty",
    "capabilities": f"capabilities --project . {_SELECTION}",
    "export-dbt": "export-dbt --project . --emission-contract contract.json"
    " --prefix p --output dbt",
    "export-dbt --data-tests": "export-dbt --project ."
    " --emission-contract contract.json --prefix p --output dbt --data-tests",
    "export-dbt --lineage": "export-dbt --project . --emission-contract contract.json"
    " --prefix p --output dbt --lineage",
    "export-cube": "export-cube --project . --emission-contract contract.json",
    "export-cube --lineage": "export-cube --project . --emission-contract contract.json"
    " --lineage",
    "emit-change": "emit-change --project . --module main.pietto --name planned"
    " --dialect postgres",
}


@pytest.mark.parametrize("command", sorted(PROJECT_COMMANDS))
def test_every_project_command_refuses_an_invalid_check(
    tmp_path: Path, command: str
) -> None:
    valid, invalid = tmp_path / "valid", tmp_path / "invalid"
    _example_with_check(valid, "qty > 0")
    _example_with_check(invalid, "qty + 1")
    arguments = PROJECT_COMMANDS[command].split()
    assert cli.run(*arguments, cwd=valid).code == 0
    refused = cli.run(*arguments, cwd=invalid)
    assert refused.code == 1
    assert b"PIE-S2808" in refused.out + refused.err
    if command == "capabilities":
        assert refused.json["check"] == {"ok": False}
    if command.startswith("export-dbt"):
        assert not (invalid / "dbt").exists()


def test_the_compile_apis_refuse_an_invalid_check(tmp_path: Path) -> None:
    valid, invalid = tmp_path / "valid", tmp_path / "invalid"
    _example_with_check(valid, "qty > 0")
    _example_with_check(invalid, "qty + 1")
    selection: dict[str, Any] = {
        "module": "main.pietto",
        "kind": "query",
        "name": "order_totals",
        "dialect": "postgres",
        "emission_contract": "contract.json",
    }
    assert compile_sql(valid, **selection).status == "VERIFIED"
    refused = compile_sql(invalid, **selection)
    assert refused.status == "BLOCKED"
    assert b"PIE-S2808" in refused.document
    compile_query(valid, **selection)
    with pytest.raises(CompileRejected) as rejected:
        compile_query(invalid, **selection)
    assert rejected.value.status == "BLOCKED"
    assert b"PIE-S2808" in rejected.value.emission


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize("case", sorted(NAMED_LIKE_THE_BODY))
def test_an_output_named_like_a_name_of_its_body_leaves_every_check_checked(
    case: str, project: bool, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text, expected = NAMED_LIKE_THE_BODY[case]
    assert _found_in(project, tmp_path, text + NOT_BOOL, capsys) == expected


def _balanced(terms: list[str]) -> str:
    if len(terms) == 1:
        return terms[0]
    middle = len(terms) // 2
    return f"({_balanced(terms[:middle])} and {_balanced(terms[middle:])})"


def _large_checks() -> dict[str, str]:
    """Checks as large as the same query may be, each before NOT_BOOL or its like: 449 selected
    fields, a condition of 450 levels, and 452 outputs that a condition of 10 levels reads."""
    fields = "".join(f"    f{i}: Int\n" for i in range(449))
    selected = "".join(f"        f{i}\n" for i in range(449))
    outputs = "".join(f"        x{i} = o_orderkey + {i}\n" for i in range(452))
    reads = _balanced([f"x{i} > 0" for i in range(452)])
    return {
        "wide449": f'shape Wide:\n{fields}\nsource wide: Wide = postgres.table("wide")\n'
        f"\ncheck c:\n    from wide\n    select:\n{selected}    ensure f0 > 0\n"
        "\ncheck not_bool:\n    from wide\n    ensure f1 + 1\n",
        "deep449": MODEL
        + "\ncheck c:\n    from orders\n    ensure "
        + " + ".join(["o_orderkey"] * 449)
        + " > 0\n"
        + NOT_BOOL,
        "probe452": MODEL
        + f"\ncheck c:\n    from orders\n    select:\n{outputs}    ensure {reads}\n"
        + NOT_BOOL,
    }


def _checked_as(
    mode: str, tmp_path: Path, text: str, capsys: pytest.CaptureFixture[str]
) -> dict:
    """`text` checked as a file, or as the one module of a schema 1 or schema 2 project."""
    if mode == "file":
        return _file(tmp_path, text, capsys)
    (tmp_path / "pietto.toml").write_text(
        f'schema_version = {mode[-1]}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (tmp_path / "rules.pietto").write_text(text, encoding="utf-8")
    main(["check", "--project", str(tmp_path), "--format", "json"])
    return json.loads(capsys.readouterr().out)


_LAST_QUOTE = """
shape Quote:
    q_id: Int
    q_at: Timestamp
    q_price: Float
    one_a_time = unique(q_id, q_at)

source quotes: Quote = postgres.table("quotes")

check c:
    from quotes
    let p = quotes
    asof left join p on quotes.q_id == p.q_id and {}
{}    select:
        id = quotes.q_id
        before = p.q_price
    ensure before is None or before > 0.0
"""


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize(
    ("time", "where", "expected"),
    [
        ("quotes.q_at >= p.q_at", "", []),
        ("quotes.q_at >= p.q_at", "    where quotes.q_id > 1\n", []),
        ("quotes.q_at >= p.q_at >= p.q_at", "", [("PIE-S2336", 29, 66)]),
    ],
    ids=["asof", "where", "chain"],
)
def test_a_check_of_a_select_reads_the_time_test_of_an_asof_join(
    project: bool,
    time: str,
    where: str,
    expected: list[tuple[str, int, int]],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The query that reads what the condition reads copies the whole JOIN: no node of the
    copy is a second reading of an operand, as the middle one of a chain is."""
    text = _LAST_QUOTE.format(time, where)
    assert _found_in(project, tmp_path, text, capsys) == expected


@pytest.mark.parametrize("mode", ["file", "schema 1", "schema 2"])
@pytest.mark.parametrize("case", ["deep449", "probe452", "wide449"])
def test_a_large_check_is_checked_as_the_same_query_is(
    case: str, mode: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = _large_checks()[case]
    document = _checked_as(mode, tmp_path, text, capsys)
    # Only the last check, which is not Bool, is refused, at its last line.
    lines = len(text.splitlines())
    assert _found(document) == [("PIE-S2808", lines, 12)]


# A chain of terms that a query's WHERE may not hold: 451 levels with its comparison, and more
# in a schema 2 project. Its PIE-S2006 is over the whole file, which a check may start.
PAST_THE_LIMIT = pytest.mark.parametrize(
    ("mode", "terms"), [("file", 450), ("schema 1", 450), ("schema 2", 500)]
)
CHECK_FIRST = pytest.mark.parametrize("check_first", [False, True])


@CHECK_FIRST
@PAST_THE_LIMIT
def test_a_check_the_analysis_cannot_hold_refuses_every_check(
    mode: str,
    terms: int,
    check_first: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    chain = " + ".join(["o_orderkey"] * terms)
    checks = f"check c:\n    from orders\n    ensure {chain} > 0\n" + NOT_BOOL
    text = checks + "\n" + MODEL if check_first else MODEL + "\n" + checks
    line = text[: text.index("check c:")].count("\n")
    document = _checked_as(mode, tmp_path, text, capsys)
    unanalysed = (
        "could not be analysed as a check: PIE-S2006 Semantic analysis recursion limit"
        " exceeded while processing source."
    )
    assert [
        (d["code"], d["location"]["line"], d["message"])
        for d in document["diagnostics"]
    ] == [
        ("PIE-S2808", line + 3, f"Check c {unanalysed}"),
        ("PIE-S2808", line + 7, f"Check not_bool {unanalysed}"),
    ]


@CHECK_FIRST
@PAST_THE_LIMIT
def test_a_query_past_the_limit_is_reported_once_and_fails_beside_a_check(
    mode: str,
    terms: int,
    check_first: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    chain = " + ".join(["o_orderkey"] * terms)
    model = (
        f"{MODEL}\nquery q:\n    from orders\n    where {chain} > 0\n"
        "    select o_orderkey\n"
    )
    check = NOT_BOOL.lstrip()
    text = check + "\n" + model if check_first else model + "\n" + check
    document = _checked_as(mode, tmp_path, text, capsys)
    assert document["ok"] is False
    assert _found(document) == [("PIE-S2006", 1, 1)]


@pytest.mark.parametrize(("schema", "links"), [(1, 500), (2, 980)])
def test_a_project_past_the_limit_refuses_no_check_of_another_module(
    schema: int, links: int, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # With the check's queries another module nests deepest, and the limit names that one.
    exports, imports = "", ""
    if schema == 2:
        exports = "\nexport (source orders)\n"
        imports = 'from "a_model.pietto" import (source orders)\n'
    tables = "".join(
        f"table t{i}:\n    from {f't{i + 1}' if i < links else 'orders'}\n"
        "    select o_orderkey\n"
        for i in range(links + 1)
    )
    check = (
        "check c:\n    from orders\n    ensure o_orderkey + 1 > 0 or o_orderkey == 7\n"
    )
    for name, text in {
        "pietto.toml": f'schema_version = {schema}\n\n[sources]\ninclude = ["*.pietto"]\n',
        "a_model.pietto": MODEL + exports,
        "b_tables.pietto": imports + tables,
        "c_rules.pietto": imports + check,
    }.items():
        (tmp_path / name).write_text(text, encoding="utf-8")
    main(["check", "--project", str(tmp_path), "--format", "json"])
    assert _found(json.loads(capsys.readouterr().out)) == [("PIE-S2006", 1, 1)]


@pytest.mark.parametrize("mode", ["file", "schema 1", "schema 2"])
def test_a_check_warns_at_each_written_sum_test(
    mode: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (
        MODEL
        + """
check by_order:
    from orders
    group by o_orderkey
    ensure sum(o_total) is not None and coalesce(sum(o_orderkey), 13) > 0

check all_orders:
    from orders
    ensure sum(o_total) is None

check alternatives:
    from orders
    group by o_orderkey
    ensure max(o_total) is None or coalesce(sum(o_orderkey), +0) > 0
"""
    )
    document = _checked_as(mode, tmp_path, text, capsys)
    assert document["ok"] is True
    assert _found(document) == [
        ("PIE-S2403", 21, 12),
        ("PIE-S2403", 21, 41),
        ("PIE-S2403", 25, 12),
    ]
    for warning, expression, replacement in zip(
        document["diagnostics"],
        (
            "sum(o_total) is not None",
            "coalesce(sum(o_orderkey), 13)",
            "sum(o_total) is None",
        ),
        (
            "count(o_total) > 0",
            "sum(o_orderkey) if count(o_orderkey) > 0 else 13",
            "count(o_total) == 0",
        ),
        strict=True,
    ):
        assert warning["severity"] == "warning"
        assert f"`{replacement}`" in warning["message"]
        place = warning["location"]
        assert place["line"] == place["end_line"]
        line = text.splitlines()[place["line"] - 1]
        assert line[place["column"] - 1 : place["end_column"] - 1] == expression


def test_a_grouped_condition_names_what_the_check_wrote(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = """
check by_total:
    from orders
    group by o_total
    ensure o_total not in (1.0, 2.0)

check by_order:
    from lineitem
    group by l_orderkey
    ensure max(l_discount) not in (1.0,)
"""
    (diagnostic,) = _file(tmp_path, MODEL + text, capsys)["diagnostics"]
    assert (diagnostic["code"], diagnostic["location"]["line"]) == ("PIE-S2384", 21)
    assert diagnostic["message"].startswith(
        "`not in` is never True when `o_total` is None:"
    )
    assert "ensure " not in diagnostic["message"]


WINDOW = (
    "\ncheck c:\n    from lineitem\n    select:\n"
    "        rn = row_number() window(partition by l_orderkey order by l_discount)\n"
)
ANY_ORDER = "any(o.o_orderkey == l_orderkey for o in orders)"


@pytest.mark.parametrize("project", [False, True])
def test_a_row_that_a_left_join_did_not_match_is_checked(
    project: bool, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # No WHERE warning: the row is not dropped, and violates the check where it reads None,
    # also through an output that the condition reads.
    join = (
        "\ncheck c:\n    from lineitem\n"
        "    left join orders on lineitem.l_orderkey == orders.o_orderkey\n"
    )
    for text in [
        join + "    ensure orders.o_total > 0.0\n",
        join + "    select ok = orders.o_total > 0.0\n    ensure ok\n",
    ]:
        assert _found_in(project, tmp_path, text, capsys) == []


AS_OF = """
shape Price:
    item: Int
    at: Timestamp
    cents: Int
    price_key = unique(item, at)

source prices: Price = postgres.table("prices")

check c:
    from prices
    let old = prices
    asof left join old on prices.item == old.item and prices.at >= old.at
"""


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize(
    ("tail", "expected"),
    [
        ("    select paid = old.cents\n    ensure paid > 10\n", []),
        ("    where prices.cents > 0\n    ensure old.cents > 10\n", []),
        (
            "    select paid = old.cents\n    ensure old.cent > 10\n",
            [("PIE-S2102", 31, 12)],
        ),
    ],
)
def test_a_check_reads_an_output_beside_an_asof_join(
    project: bool,
    tail: str,
    expected: list[tuple[str, int, int]],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert _found_in(project, tmp_path, AS_OF + tail, capsys) == expected


PRICES = AS_OF[: AS_OF.index("check c:")] + "check c:\n    from prices\n"
BEFORE = "    select item, before = lag(cents) window(order by at)\n"


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize(
    ("body", "expected"),
    [
        # Prices of two items have one time: the rows of the check do not tell which is before.
        (BEFORE + "    ensure item == 1\n", [("PIE-S2389", 28, 27)]),
        (
            "    where cents > 0\n" + BEFORE + "    ensure item == 1\n",
            [("PIE-S2389", 29, 27)],
        ),
        ("    where item == 1\n" + BEFORE + "    ensure cents > 0\n", []),
        # The condition and the `where` are refused where they stand.
        (
            "    where item == 1\n" + BEFORE + "    ensure cents + 1\n",
            [("PIE-S2808", 30, 12)],
        ),
        (
            "    where item + 1\n"
            + BEFORE.replace("order by at", "order by item, at")
            + "    ensure cent > 0\n",
            [("PIE-S2202", 28, 11), ("PIE-S2102", 30, 12)],
        ),
        (
            "    where cents\n"
            + BEFORE.replace("order by at", "order by item, at")
            + "    ensure cents > 0\n",
            [("PIE-S2202", 28, 11)],
        ),
        (
            BEFORE.replace("order by at", "order by item, at") + "    ensure cents\n",
            [("PIE-S2808", 29, 12)],
        ),
    ],
)
def test_a_window_has_the_rows_that_violate_the_condition_too(
    project: bool,
    body: str,
    expected: list[tuple[str, int, int]],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A condition that does not read the window says nothing of the rows of the window."""
    assert _found_in(project, tmp_path, PRICES + body, capsys) == expected


@pytest.mark.parametrize("project", [False, True])
def test_a_condition_after_a_window_refuses_what_a_qualify_refuses(
    project: bool, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    refused = WINDOW + f"    ensure rn == 1 and {ANY_ORDER}\n"
    assert _found_in(project, tmp_path, refused, capsys) == [("PIE-S2808", 22, 24)]
    read = WINDOW + f"        has = {ANY_ORDER}\n    ensure rn == 1 and has\n"
    assert _found_in(project, tmp_path, read, capsys) == [("PIE-S2808", 22, 15)]
    # An output that computes with the window is such an output too.
    share = WINDOW.replace("rn = row_number()", "rn = 1 - row_number()")
    assert _found_in(project, tmp_path, share + "    ensure rn < 0\n", capsys) == []
    refused = share + f"    ensure rn < 0 and {ANY_ORDER}\n"
    assert _found_in(project, tmp_path, refused, capsys) == [("PIE-S2808", 22, 23)]
    copied = (
        WINDOW
        + "        twice = l_discount * 2.0\n    ensure rn == 1 and twice > 0.0\n"
    )
    assert _found_in(project, tmp_path, copied, capsys) == []
    # A let that the select outputs is read as the let, as a query's QUALIFY reads it.
    let = (
        "\ncheck c:\n    from lineitem\n    let twice = l_discount * 2.0\n    select:\n"
        "        rn = row_number() window(partition by l_orderkey order by l_discount)\n"
        "        twice\n    ensure rn == 1 and twice > 0.0\n"
    )
    assert _found_in(project, tmp_path, let, capsys) == []


def _after_the_window(what: str) -> str:
    return (
        "The ensure condition of check c reads window output rn, so it is tested after the"
        f" window, where {what} is not available; select the window in a query and check"
        " that query's rows"
    )


KEYS = "\nquery keys:\n    from orders\n    select o_orderkey\n"


@pytest.mark.parametrize(
    ("read", "column", "what"),
    [
        ("l_orderkey in keys", 24, "an `in` relation read"),
        ("exists keys", 24, "an `exists` relation read"),
        ("l_orderkey > scalar keys.o_orderkey", 37, "a `scalar` relation read"),
    ],
)
def test_a_relation_read_after_a_window_is_refused_as_a_check(
    read: str,
    column: int,
    what: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    text = KEYS + WINDOW + f"    ensure rn == 1 and {read}\n"
    document = _project(tmp_path, text, capsys)
    assert [
        (d["code"], d["location"]["line"], d["location"]["column"], d["message"])
        for d in document["diagnostics"]
    ] == [("PIE-S2808", 11, column, _after_the_window(what))]
    # Without the window the same read is a WHERE's.
    plain = KEYS + f"\ncheck c:\n    from lineitem\n    ensure {read}\n"
    assert _project(tmp_path, plain, capsys)["diagnostics"] == []


def test_a_list_read_after_a_window_is_refused_as_a_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    lists = """
query line_lists:
    let order_lines:
        capture orders
        from lineitem
        where lineitem.l_orderkey == orders.o_orderkey
        select l_orderkey, l_discount
        order by l_discount
    from orders
    select o_orderkey, lines = collect order_lines
"""
    test = "any(l.l_discount > 0.0 for l in line_lists.lines)"
    windowed = (
        "\ncheck c:\n    from line_lists\n"
        "    select rn = row_number() window(order by o_orderkey)\n"
        f"    ensure rn == 1 and {test}\n"
    )
    document = _project(tmp_path, lists + windowed, capsys)
    assert [(d["code"], d["message"]) for d in document["diagnostics"]] == [
        ("PIE-S2808", _after_the_window("nested relation field line_lists.lines"))
    ]
    plain = f"\ncheck c:\n    from line_lists\n    ensure {test}\n"
    assert _project(tmp_path, lists + plain, capsys)["diagnostics"] == []
    # Beside a window that the condition does not read, no query of the violating rows has it.
    beside = windowed.replace(f"rn == 1 and {test}", test)
    assert [
        (d["code"], d["location"]["line"], d["location"]["column"])
        for d in _project(tmp_path, lists + beside, capsys)["diagnostics"]
    ] == [("PIE-S2805", 16, 44)]


def test_a_schema_one_any_after_a_window_keeps_its_refusal(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "rules.pietto").write_text(
        MODEL + WINDOW + f"    ensure rn == 1 and {ANY_ORDER}\n", encoding="utf-8"
    )
    main(["check", "--project", str(tmp_path), "--format", "json"])
    document = json.loads(capsys.readouterr().out)
    assert [(d["code"], d["message"]) for d in document["diagnostics"]] == [
        (
            "PIE-S2334",
            "any(...): a schema_version = 1 project has no any(...) in the current syntax;"
            " set schema_version = 2 to check it.",
        )
    ]


def test_a_parse_warning_in_a_project_check_is_reported_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = "\ncheck c:\n    from orders\n    ensure o_orderkey > 100 -- 50\n"
    document = _project(tmp_path, text, capsys)
    assert document["ok"] is True
    assert _found(document) == [("PIE-P1009", 5, 29)]
    assert main(["check", "--project", str(tmp_path)]) == 0
    captured = capsys.readouterr()
    assert (captured.out + captured.err).count("PIE-P1009") == 1
