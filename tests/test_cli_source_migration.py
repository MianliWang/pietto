from __future__ import annotations

import json
import re
import sqlite3
from pathlib import Path

import pytest

from pietto import cli

from _pietto_project_package import _TreePackage, _write_package_tree


def test_migrate_outputs_complete_utf8_source_and_never_changes_input(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = (
        b'\xef\xbb\xbf# null true\r\nsource data is postgres.table("null true")\r\n'
    )
    path = tmp_path / "source.pietto"
    path.write_bytes(source)

    assert cli.main(["migrate", str(path)]) == 0

    captured = capsys.readouterr()
    assert captured.out.encode("utf-8") == source.replace(
        b"source data is", b"source data ="
    )
    assert captured.err == ""
    assert path.read_bytes() == source


def test_migrate_failure_emits_no_partial_source_and_leaves_input_unchanged(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = (
        'source data is postgres.table("data")\n'
        "relationship r:\n"
        "    endpoint first: data\n"
        "    endpoint second: other\n"
    )
    path = tmp_path / "manual.pietto"
    path.write_text(source, encoding="utf-8")

    assert cli.main(["migrate", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert f"{path}:2:1 PIE-P1011 error:" in captured.err
    assert "manual migration" in captured.err
    assert path.read_text(encoding="utf-8") == source


@pytest.mark.parametrize("kind", ["missing", "directory", "invalid_utf8"])
def test_migrate_file_errors_are_usage_failures_without_tracebacks(
    kind: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / kind
    if kind == "directory":
        path.mkdir()
    elif kind == "invalid_utf8":
        path.write_bytes(b"\xff")

    assert cli.main(["migrate", str(path)]) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert f"{path}: error:" in captured.err
    assert "Traceback" not in captured.err


def test_migrate_requires_input_and_has_no_in_place_flag(
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main(["migrate"]) == 2
    assert capsys.readouterr().out == ""
    assert cli.main(["migrate", "file.pietto", "--in-place"]) == 2
    assert "unrecognized arguments: --in-place" in capsys.readouterr().err


def test_migrate_has_no_json_mode(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "a.pietto"
    path.write_bytes(b"shape A:\r\n  id: Int   \r\n")

    assert cli.main(["migrate", str(path), "--format", "json"]) == 2

    assert capsys.readouterr().err.splitlines()[-1] == (
        "pietto: error: unrecognized arguments: --format json"
    )


def test_migrate_read_is_bounded_before_utf8_decoding(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "too_large.pietto"
    source = b"#" + b"a" * 1_048_575 + b"\xff"
    path.write_bytes(source)

    assert cli.main(["migrate", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-P1006" in captured.err
    assert path.read_bytes() == source


_SHOP = """shape Order:
    id: Int
    customer_id: Int
    total: Decimal(12, 2)
    fee: Decimal(12, 2) | None
    weight: Float | None
    order_key = unique(id)

shape Customer:
    id: Int
    customer_key = unique(id)

source orders: Order = postgres.table("app.orders")
source customers: Customer = postgres.table("app.customers")

"""
_LINES = _SHOP.count("\n")


_NOTE = (
    "pietto migrate: note: not every change up to 0.2.9 is found here; "
    "the release notes have them all\n"
)


def _since(
    capsys: pytest.CaptureFixture[str], *arguments: str, code: int = 0
) -> tuple[str, str]:
    assert cli.main(["migrate", "--since", "0.2.8", *arguments]) == code
    captured = capsys.readouterr()
    assert captured.err.startswith(_NOTE)
    return captured.out, captured.err.removeprefix(_NOTE)


_LINE = re.compile(
    r".*?:(\d+):(\d+)  (.+) is \w+ where it was \w+, over no rows or only None; to keep \w+: (.+)"
)


def _by_hand(source: str, listed: str) -> str:
    """The source with the text of each line of the list at its place, as a project's author
    writes it; the line of an outer place has the inner ones in it."""
    lines = source.split("\n")
    edits = []
    for line in listed.splitlines():
        found = _LINE.fullmatch(line)
        assert found is not None, line
        row, start = int(found[1]) - 1, int(found[2]) - 1
        assert lines[row].startswith(found[3], start)
        if not edits or (row, start) >= edits[-1][:2]:
            edits.append((row, start + len(found[3]), start, found[4]))
    for row, end, start, kept in reversed(edits):
        lines[row] = lines[row][:start] + kept + lines[row][end:]
    return "\n".join(lines)


def _kept(tmp_path: Path, capsys: pytest.CaptureFixture[str], query: str) -> str:
    """The query with the meaning of 0.2.8 kept; a second run finds nothing in it."""
    path = tmp_path / "shop.pietto"
    path.write_bytes((_SHOP + query).encode())
    source, listed = _since(capsys, str(path))
    assert _by_hand(_SHOP + query, listed) == source
    assert source.startswith(_SHOP)
    path.write_bytes(source.encode())
    assert _since(capsys, "--list", str(path)) == ("", "")
    return source.removeprefix(_SHOP)


@pytest.mark.parametrize(
    ("old", "kept"),
    [
        (
            "(sum(\n        fee # count settled charges only\n    ) is None)",
            "(count(\n        fee # count settled charges only\n    ) == 0)",
        ),
        (
            "((sum(fee)) # 按月\n        is not None)",
            "((count(fee)) # 按月\n        > 0)",
        ),
        (
            "(sum(fee) is # first test\n        not # include returns\n        None)",
            "(count(fee) > # first test\n        # include returns\n        0)",
        ),
        (
            "(sum # total\n        (fee) window(\n        partition by customer_id # key\n    ) is None)",
            "(count # total\n        (fee) window(\n        partition by customer_id # key\n    ) == 0)",
        ),
        (
            "(sum(fee if weight is not None else None) # sum is not None\n        is None)",
            "(count(fee if weight is not None else None) # sum is not None\n        == 0)",
        ),
    ],
)
@pytest.mark.parametrize("eol", ["\n", "\r\n"])
def test_migrate_since_keeps_comments_in_sum_tests(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], old: str, kept: str, eol: str
) -> None:
    path = tmp_path / "shop.pietto"

    def source(test: str) -> str:
        return (
            "\ufeff"
            + _SHOP
            + f"query q:\n    from orders\n    select x = {test} # result\n"
        ).replace("\n", eol)

    original = source(old).encode()
    path.write_bytes(original)
    migrated, listed = _since(capsys, str(path))
    assert path.read_bytes() == original
    assert migrated == source(kept)
    assert len(listed.splitlines()) == 1
    assert "#" not in listed
    assert _since(capsys, "--list", str(path)) == (listed, "")
    path.write_bytes(migrated.encode())
    assert _since(capsys, str(path)) == (migrated, "")


def test_migrate_since_keeps_a_sum_over_no_rows_none(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "shop.pietto"
    query = """query totals:  # it's all of them
    from orders
    group by customer_id
    select:
        customer_id
        exact = sum(total)
        s = sum(fee)  # the fees
        half = -sum(fee) * 2
        none = (sum(fee)) is None
        some = sum(fee) is not None
        five = coalesce(sum(fee), 5)
        twice = sum(
            fee  # one (fee
            * 2
        )
    having sum(fee) > 100 or not sum(fee) > 0
"""
    raw = b"\xef\xbb\xbf" + (_SHOP + query).replace("\n", "\r\n").encode()
    path.write_bytes(raw)

    source, listed = _since(capsys, str(path))

    kept = (
        query.replace("s = sum(fee) ", "s = sum(fee) if count(fee) > 0 else None ")
        .replace("-sum(fee)", "-(sum(fee) if count(fee) > 0 else None)")
        .replace("(sum(fee)) is None", "count(fee) == 0")
        .replace("sum(fee) is not None", "count(fee) > 0")
        .replace("sum(fee), 5", "sum(fee) if count(fee) > 0 else None, 5")
        .replace("\n        )\n", "\n        ) if count(fee * 2) > 0 else None\n")
        .replace("not sum(fee)", "not (sum(fee) if count(fee) > 0 else None)")
    )
    assert (
        source.encode()
        == b"\xef\xbb\xbf" + (_SHOP + kept).replace("\n", "\r\n").encode()
    )
    assert path.read_bytes() == raw
    was = "is 0 where it was None, over no rows or only None; to keep None:"
    kept = "sum(fee) if count(fee) > 0 else None"
    rows = "over no rows or only None; to keep"
    assert listed.splitlines() == [
        f"{path}:{_LINES + line}:{column}  {text}"
        for line, column, text in [
            (7, 13, f"sum(fee) {was} {kept}"),
            (8, 17, f"sum(fee) {was} ({kept})"),
            (
                9,
                16,
                f"(sum(fee)) is None is False where it was True, {rows} True: count(fee) == 0",
            ),
            (
                10,
                16,
                f"sum(fee) is not None is True where it was False, {rows} False: count(fee) > 0",
            ),
            (11, 25, f"sum(fee) {was} {kept}"),
            (
                12,
                17,
                f"sum(fee * 2) {was} sum(fee * 2) if count(fee * 2) > 0 else None",
            ),
            (16, 34, f"sum(fee) {was} ({kept})"),
        ]
    ]
    assert _since(capsys, "--list", str(path)) == (listed, "")

    path.write_bytes(source.encode())
    assert cli.main(["check", str(path)]) == 0
    capsys.readouterr()
    assert _since(capsys, "--list", str(path)) == ("", "")
    assert _since(capsys, str(path)) == (source, "")


@pytest.mark.parametrize(
    ("query", "kept"),
    [
        # Without `group by` there can be no row, whatever the value is.
        (
            "select s = sum(total)",
            "select s = sum(total) if count(total) > 0 else None",
        ),
        # A LEFT JOIN gives a customer without orders a row of None.
        (
            "from customers\n    left join orders on orders.customer_id == customers.id\n    group by customers.id\n    select customers.id, s = sum(orders.total)",
            "from customers\n    left join orders on orders.customer_id == customers.id\n    group by customers.id\n    select customers.id, s = sum(orders.total) if count(orders.total) > 0 else None",
        ),
        # A sum of sums: the outer one is None where every inner one is.
        (
            "group by customer_id\n    select customer_id, s = sum(sum(fee)) window(order by customer_id)",
            "group by customer_id\n    select customer_id, s = sum(sum(fee) if count(fee) > 0 else None) window(order by customer_id) if count(sum(fee) if count(fee) > 0 else None) window(order by customer_id) > 0 else None",
        ),
        (
            "group by customer_id\n    select customer_id, r = rank() window(order by sum(fee) desc)",
            "group by customer_id\n    select customer_id, r = rank() window(order by (sum(fee) if count(fee) > 0 else None) desc)",
        ),
        (
            "select id\n    qualify sum(fee) window(partition by customer_id) <= 0",
            "select id\n    qualify (sum(fee) window(partition by customer_id) if count(fee) window(partition by customer_id) > 0 else None) <= 0",
        ),
        # The guard is one of another value.
        (
            "select s = sum(fee) window(partition by customer_id) if count(fee) window() > 0 else None",
            "select s = (sum(fee) window(partition by customer_id) if count(fee) window(partition by customer_id) > 0 else None) if count(fee) window() > 0 else None",
        ),
        (
            "group by customer_id\n    select s = sum(fee)\n    having count(total) > 0",
            "group by customer_id\n    select s = sum(fee) if count(fee) > 0 else None\n    having count(total) > 0",
        ),
        (
            "select s = sum(fee * 2) if count(fee*3) > 0 else None",
            "select s = (sum(fee * 2) if count(fee * 2) > 0 else None) if count(fee*3) > 0 else None",
        ),
        (
            "select s = coalesce(sum(Float(fee)), Float(1)), t = nullif(sum(fee), +1)",
            "select s = coalesce(sum(Float(fee)) if count(Float(fee)) > 0 else None, Float(1)), t = nullif(sum(fee) if count(fee) > 0 else None, +1)",
        ),
        (
            "select v = coalesce(sum(id), sum(customer_id), 73)",
            "select v = coalesce(sum(id) if count(id) > 0 else None, sum(customer_id) if count(customer_id) > 0 else None, 73)",
        ),
        (
            "group by customer_id\n    select customer_id, s = sum(fee) if count(total) > 0 else None",
            "group by customer_id\n    select customer_id, s = (sum(fee) if count(fee) > 0 else None) if count(total) > 0 else None",
        ),
        (
            "group by customer_id\n    select customer_id, s = sum(fee) if count(fee) > 0 or count() > 3 else None",
            "group by customer_id\n    select customer_id, s = (sum(fee) if count(fee) > 0 else None) if count(fee) > 0 or count() > 3 else None",
        ),
        # 0 passes these tests and None does not.
        (
            "group by customer_id\n    select customer_id, n = count()\n    having sum(fee) > -1",
            "group by customer_id\n    select customer_id, n = count()\n    having (sum(fee) if count(fee) > 0 else None) > -1",
        ),
        (
            "group by customer_id\n    select customer_id, big = sum(fee) > 100",
            "group by customer_id\n    select customer_id, big = (sum(fee) if count(fee) > 0 else None) > 100",
        ),
        # Without its parentheses the text would take the rest of the line into its `else`.
        (
            "select a = sum(fee) * 2, b = sum(fee) - count(), c = 100 / nullif(sum(fee) + 6, 0)",
            "select a = (sum(fee) if count(fee) > 0 else None) * 2, b = (sum(fee) if count(fee) > 0 else None) - count(), c = 100 / nullif((sum(fee) if count(fee) > 0 else None) + 6, 0)",
        ),
        (
            "select a = sum(fee) if count() > 1 else 0, b = not sum(fee) is None",
            "select a = (sum(fee) if count(fee) > 0 else None) if count() > 1 else 0, b = not count(fee) == 0",
        ),
        # A window reads the sums of the other groups too, whatever is true of this one.
        (
            "group by customer_id\n    select customer_id, a = avg(sum(fee)) window() - sum(fee) if count(fee) > 0 else None",
            "group by customer_id\n    select customer_id, a = avg(sum(fee) if count(fee) > 0 else None) window() - sum(fee) if count(fee) > 0 else None",
        ),
        (
            "group by customer_id\n    select customer_id, r = rank() window(order by sum(fee) desc) if 0 < count(fee) else None",
            "group by customer_id\n    select customer_id, r = rank() window(order by (sum(fee) if count(fee) > 0 else None) desc) if 0 < count(fee) else None",
        ),
        (
            "group by customer_id\n    select customer_id, r = rank() window(partition by sum(fee) order by customer_id) if sum(fee) > 0 else None",
            "group by customer_id\n    select customer_id, r = rank() window(partition by (sum(fee) if count(fee) > 0 else None) order by customer_id) if sum(fee) > 0 else None",
        ),
        (
            "group by customer_id\n    select customer_id, l = lag(sum(fee)) window(order by customer_id) if sum(fee) is not None else None",
            "group by customer_id\n    select customer_id, l = lag(sum(fee) if count(fee) > 0 else None) window(order by customer_id) if count(fee) > 0 else None",
        ),
        (
            "group by customer_id\n    select customer_id, n = None if count(fee) == 0 else count(sum(fee)) window()",
            "group by customer_id\n    select customer_id, n = None if count(fee) == 0 else count(sum(fee) if count(fee) > 0 else None) window()",
        ),
        # A sum of sums from the query before: the text of the outer place holds the inner one.
        (
            "group by customer_id, id\n    select customer_id, s = sum(fee)\n\nquery r:\n    from q\n    group by customer_id\n    select customer_id, t = sum(sum(s)) window(order by customer_id rows between unbounded preceding and 1 preceding)",
            "group by customer_id, id\n    select customer_id, s = sum(fee) if count(fee) > 0 else None\n\nquery r:\n    from q\n    group by customer_id\n    select customer_id, t = sum(sum(s) if count(s) > 0 else None) window(order by customer_id rows between unbounded preceding and 1 preceding) if count(sum(s) if count(s) > 0 else None) window(order by customer_id rows between unbounded preceding and 1 preceding) > 0 else None",
        ),
    ],
)
def test_migrate_since_writes_each_sum_that_can_find_nothing(
    query: str, kept: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    head = "query q:\n    " + ("" if query.startswith("from") else "from orders\n    ")

    assert _kept(tmp_path, capsys, f"{head}{query}\n") == f"{head}{kept}\n"


@pytest.mark.parametrize(
    "query",
    [
        "group by customer_id\n    select customer_id, s = sum(total)",
        "select s = coalesce(sum(fee), 0), t = coalesce(sum(fee), 0.00), n = nullif(sum(fee), 0)",
        "select s = coalesce(sum(fee), +0), n = nullif(sum(fee), +0)",
        "select s = coalesce(sum(fee), +0, sum(total))",
        "group by customer_id\n    select s = sum(fee)\n    having count(fee) > 0",
        "group by customer_id\n    select s = sum(fee)\n    having sum(fee) > 100",
        "select s = coalesce(sum(Float(fee)), Float(0)), n = nullif(sum(weight), -Float(+0))",
        'select s = coalesce(sum(fee), Decimal(0, 12, 2)), n = nullif(sum(fee), Decimal("0.00"))',
        "select s = sum( fee * 2 ) if count(fee*2) > 0 else None",
        "select s = sum(fee * 2) if count(fee*2) > +0 else None",
        "select s = sum((fee)) if count(fee) > 0 else None",
        "select s = sum(fee) if count((fee)) > 0 else None",
        "select s = sum(fee * 2) window(partition by customer_id) if count(fee*2) window( partition by customer_id ) > 0 else None",
        "select s = sum(fee) if count(fee) > 0 else None",
        "select s = sum(fee) / sum(total) if sum(total) > 0 and 0 < sum(fee) else None",
        "select s = None if count(fee) == 0 else sum(fee)",
        "select s = sum(total) if count() > 0 else None",
        "group by customer_id\n    select customer_id, n = count()\n    having sum(fee) > 100 or 0 != sum(fee)",
        "select n = sum(1 for o in group if o.id > 3), s = sum(o.id for o in group if o.id > 3)",
        # No release before had subtotals, and theirs have always been 0.
        "group by rollup(customer_id, id)\n    select customer_id, id, s = sum(fee)",
        "select id, s = sum(total) window(partition by customer_id)",
        "select id, s = sum(total) window(order by id rows 3 preceding)",
        "select id, s = sum(total) window(order by id rows between current row and 2 following)",
        "select id, s = sum(total) window(order by id rows between 0 following and 2 following)",
        "select id, s = sum(total) window(order by id rows between 3 preceding and 0 preceding)",
        "let w = window(order by id rows between 0 following and 0 following)\n    select id, s = sum(total) window w",
        "let w = window(partition by customer_id order by id)\n    select id, s = sum(total) window w",
    ],
)
def test_migrate_since_lists_no_sum_whose_rows_stay(
    query: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query = f"query q:\n    from orders\n    {query}\n"

    assert _kept(tmp_path, capsys, query) == query


@pytest.mark.parametrize(
    "unit",
    ("microseconds", "milliseconds", "seconds", "minutes", "hours", "days", "weeks"),
)
def test_migrate_since_compares_a_duration_sum_with_its_own_zero(
    unit: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query = f"""table durations:
    from orders
    select d = seconds(id)

query q:
    from durations
    select a = coalesce(sum(d), {unit}(-0)), b = nullif(sum(d), {unit}(0.00))
"""
    assert _kept(tmp_path, capsys, query) == query
    changed = query.replace(f"{unit}(-0)", f"{unit}(1)")
    assert _kept(tmp_path, capsys, changed) == changed.replace(
        "sum(d)", "sum(d) if count(d) > 0 else None", 1
    )


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("sum(z) is None", [(1, 12), (2, 3)]),
        ("sum(z) <= 9", [(1, 12)]),
        ("sum(z) >= -9 and sum(z) <= 9", [(1, 12, 12)]),
    ],
)
def test_migrate_since_keeps_each_sum_in_the_violating_rows(
    condition: str,
    expected: list[tuple[int, ...]],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = f"""shape Sale:
    g: Int
    z: Int

source sales: Sale = sqlite.table("sales")

check q:
    from sales
    group by g
    ensure {condition}
"""
    path = tmp_path / "sales.pietto"
    path.write_bytes(source.encode())
    migrated, listed = _since(capsys, str(path))
    path.write_bytes(migrated.encode())
    options = [
        "--dialect",
        "sqlite",
        "--kind",
        "check",
        "--name",
        "q",
        "--format",
        "json",
    ]
    assert cli.main(["emit-sql", str(path), *options]) == 0
    (rule,) = json.loads(capsys.readouterr().out)["checks"]
    with sqlite3.connect(":memory:") as connection:
        connection.execute("CREATE TABLE sales (g INT, z INT)")
        connection.executemany(
            "INSERT INTO sales VALUES (?, ?)", [(1, 3), (1, 9), (2, 3)]
        )
        assert connection.execute(rule["sql"]).fetchall() == [(len(expected),)]
        assert sorted(connection.execute(rule["rows_sql"])) == expected
    assert (migrated, listed) == (source, "")


@pytest.mark.parametrize("schema", [None, 1, 2])
def test_migrate_since_checks_each_sum_against_its_own_group(
    schema: int | None, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    checks = """check by_customer:
    from orders
    group by customer_id
    ensure sum(id) <= 9 and sum(fee) is None

check all_orders:
    from orders
    ensure sum(id) is None
"""
    # A group always has an id. It can have no fee, and the whole table can be empty.
    kept = checks.replace("sum(fee) is None", "count(fee) == 0").replace(
        "sum(id) is None", "count(id) == 0"
    )
    if schema is None:
        assert _kept(tmp_path, capsys, checks) == kept
        return
    (tmp_path / "pietto.toml").write_text(
        f'schema_version = {schema}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (tmp_path / "shop.pietto").write_text(_SHOP + checks, encoding="utf-8")
    listed, errors = _since(capsys, "--list", "--project", str(tmp_path))
    assert errors == ""
    assert _by_hand(_SHOP + checks, listed) == _SHOP + kept


def test_migrate_since_respects_a_def_that_shadows_a_conversion(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query = (
        "def Float(n: Int) -> Int: return n + 1\n\n"
        "query q:\n    from orders\n    select s = coalesce(sum(id), Float(0))\n"
    )
    assert _kept(tmp_path, capsys, query) == query.replace(
        "sum(id)", "sum(id) if count(id) > 0 else None"
    )


@pytest.mark.parametrize("schema", [1, 2])
def test_migrate_since_uses_the_callable_namespace_of_the_project(
    schema: int, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "pietto.toml").write_text(
        f'schema_version = {schema}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (tmp_path / "query.pietto").write_text(
        _SHOP
        + "query q:\n    from orders\n    select s = coalesce(sum(weight), Float(0))\n",
        encoding="utf-8",
    )
    # Only explicit modules admit a def. Its name stays local to that module.
    if schema == 2:
        (tmp_path / "shadow.pietto").write_text(
            _SHOP
            + "def Float(n: Int) -> Int: return n + 1\n\n"
            + "query q:\n    from orders\n    select s = coalesce(sum(id), Float(0))\n",
            encoding="utf-8",
        )
    listed, errors = _since(capsys, "--list", "--project", str(tmp_path))
    assert errors == ""
    expected = (
        f"shadow.pietto:{_LINES + 5}:25  sum(id) is 0 where it was None, "
        "over no rows or only None; to keep None: sum(id) if count(id) > 0 else None\n"
    )
    assert listed == (expected if schema == 2 else "")


@pytest.mark.parametrize("layers", [100, 101])
def test_migrate_since_checks_the_last_rewrite_before_refusing_more(
    layers: int, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = 'shape Row:\n    g: Int\n    x: Int | None\n\nsource rows: Row = sqlite.table("rows")\n'
    for i in range(layers):
        source = f"q{i - 1}" if i else "rows"
        text += (
            f"\nquery q{i}:\n    from {source}\n    group by g\n"
            "    select g, x = sum(x)\n"
        )
    path = tmp_path / "nested.pietto"
    path.write_bytes(text.encode())
    if layers == 100:
        migrated, listed = _since(capsys, str(path))
        assert migrated == text.replace("sum(x)", "sum(x) if count(x) > 0 else None")
        assert _by_hand(text, listed) == migrated
        path.write_bytes(migrated.encode())
        assert _since(capsys, "--list", str(path)) == ("", "")
    else:
        migrated, listed = _since(capsys, str(path), code=1)
        assert migrated == ""
        assert "still has such places" in listed
        assert path.read_text(encoding="utf-8") == text


@pytest.mark.parametrize(
    ("lets", "window"),
    [
        ("", "window(order by id rows between 3 preceding and 1 preceding)"),
        ("", "window(order by id rows between 1 following and 2 following)"),
        ("", "window(order by id rows 3 preceding exclude current row)"),
        (
            "",
            "window(order by id rows between 0 preceding and 0 preceding exclude current row)",
        ),
        ("", "window(order by id groups between unbounded preceding and 1 preceding)"),
        (
            "let w = window(order by id rows between 3 preceding and 1 preceding)\n    ",
            "window w",
        ),
    ],
)
def test_migrate_since_knows_a_frame_without_its_own_row(
    lets: str, window: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    head = f"query q:\n    from orders\n    {lets}select id, s = sum(total) {window}"

    assert _kept(tmp_path, capsys, f"{head}\n") == (
        f"{head} if count(total) {window} > 0 else None\n"
    )


@pytest.mark.parametrize(
    "window", ["", " window(order by id rows 1 preceding exclude current row)"]
)
def test_migrate_since_counts_what_a_sum_takes(
    window: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    arguments = [
        "fee",
        "-fee",
        "fee * 2 - total",
        'total * Decimal("0.5", 3, 2)',
        "Float(fee)",
        "-Float(fee)",
        "Float(fee) * weight",
        "Float(id + 1) - weight * Float(1.5)",
        "Float(fee) if id > 3 else None",
        "weight if id > 3 else -Float(total)",
        "ratio",
        "ratio * weight",
        "half(fee)",
    ]
    query = f"def half(d: Decimal | None) -> Float | None: return Float(d)\n\nquery q:\n    from orders\n    let ratio = Float(fee)\n    select:\n        {'id' if window else 'n = count()'}\n"

    assert _kept(
        tmp_path,
        capsys,
        query
        + "".join(
            f"        v{index} = sum({argument}){window}\n"
            for index, argument in enumerate(arguments)
        ),
    ) == query + "".join(
        f"        v{index} = sum({argument}){window} if count({argument}){window} > 0 else None\n"
        for index, argument in enumerate(arguments)
    )


@pytest.mark.parametrize(
    "fallback",
    [
        "max(1 / sum(y)) window()",
        "min(1 / sum(y)) window()",
        "sum(1 / sum(y)) window()",
        "lag(1 / sum(y)) window(order by g)",
        "rank() window(order by 1 / sum(y))",
        "row_number() window(order by 1 / sum(y), g)",
        "count() window(partition by 1 / sum(y))",
        "coalesce(max(1 / sum(y)) window(), 71)",
    ],
)
def test_migrate_since_keeps_window_inputs_after_a_zero_fallback(
    fallback: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = f"""shape Sale:
    g: Int
    x: Int | None
    y: Int | None

source sales: Sale = sqlite.table("sales")

query q:
    from sales
    group by g
    select g, v = coalesce(sum(x), 0, sum(y), {fallback})
"""
    path = tmp_path / "sales.pietto"
    path.write_bytes(source.encode())
    migrated, listed = _since(capsys, str(path))
    # The plain sum is unreachable, but the window can run before coalesce.
    kept = fallback.replace("sum(y)", "(sum(y) if count(y) > 0 else None)")
    assert migrated == source.replace(fallback, kept)
    assert _by_hand(source, listed) == migrated
    assert _since(capsys, "--list", str(path)) == (listed, "")
    path.write_bytes(migrated.encode())
    assert _since(capsys, "--list", str(path)) == ("", "")
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 0
    sql = capsys.readouterr().out
    with sqlite3.connect(":memory:") as connection:
        connection.execute("CREATE TABLE sales (g INT, x INT, y INT)")
        connection.executemany(
            "INSERT INTO sales VALUES (?, ?, ?)", [(1, 13, None), (2, None, None)]
        )
        assert sorted(connection.execute(sql)) == [(1, 13), (2, 0)]


def test_migrate_since_keeps_the_rows_of_sqlite(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = """shape Order:
    id: Int
    grade: Int
    fee: Int | None

source orders: Order = sqlite.table("orders")

query q:
    from orders
    group by grade
    select:
        grade
        s = sum(fee)
        n = sum(fee) is None
        k = coalesce(sum(fee), 5)
        t = sum(fee if id > 1 else None) + 1
        g = sum(fee) if count(fee) > 0 else -1
        a = avg(sum(fee)) window() if count(fee) > 0 else None
    having sum(fee) <= 0 or sum(fee) > 2 or grade == 3
"""
    path = tmp_path / "q.pietto"
    rows = {}
    path.write_bytes(source.encode())
    kept, _ = _since(capsys, str(path))
    for name, text in [("old", source), ("kept", kept)]:
        path.write_bytes(text.encode())
        assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 0
        sql = capsys.readouterr().out
        with sqlite3.connect(":memory:") as connection:
            connection.execute("CREATE TABLE orders (id INT, grade INT, fee INT)")
            connection.executemany(
                "INSERT INTO orders VALUES (?, ?, ?)",
                [(1, 1, None), (2, 1, None), (1, 2, 3), (2, 2, 4), (3, 3, None)],
            )
            rows[name] = sorted(connection.execute(sql).fetchall())

    # What 0.2.8 gave, which the kept text gives still, and the zeros of the text as it was.
    assert rows["kept"] == [(2, 7, 0, 7, 5, 7, 7.0), (3, None, 1, 5, None, -1, None)]
    assert rows["old"] == [
        (1, 0, 0, 0, 1, -1, None),
        (2, 7, 0, 7, 5, 7, 7 / 3),
        (3, 0, 0, 0, 1, -1, None),
    ]


def test_migrate_since_lists_a_project_without_its_packages(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    lib = (
        _SHOP
        + "query fees:\n    from orders\n    select s = sum(fee)\n\nexport source orders\n"
    )
    main = "query q:\n    from orders\n    let gross = total\n    group by customer_id\n    select customer_id, s = sum(fee), t = sum(gross)\n"
    later = "query r:\n    from q\n    select u = sum(s)\n"
    use = (
        b'from "package:example/lib/main.pietto" import source orders\n\n'
        b"query again:\n    from orders\n    select t = sum(total)\n"
    )
    plain = tmp_path / "plain"
    plain.mkdir()
    (plain / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["**/*.pietto"]\n'
    )
    (plain / "b").mkdir()
    (plain / "b" / "main.pietto").write_text(_SHOP + main + "\n" + later)
    (plain / "a.pietto").write_text(_SHOP)

    listed, errors = _since(capsys, "--list", "--project", str(plain))

    was = "is 0 where it was None, over no rows or only None; to keep None:"
    assert errors == ""
    assert listed.splitlines() == [
        f"b/main.pietto:{_LINES + 5}:29  sum(fee) {was} sum(fee) if count(fee) > 0 else None",
        f"b/main.pietto:{_LINES + 9}:16  sum(s) {was} sum(s) if count(s) > 0 else None",
    ]

    tree = tmp_path / "tree"
    tree.mkdir()
    package = _TreePackage("lib", "lib", (("main.pietto", lib.encode()),))
    root = _TreePackage("app", "app", (("use.pietto", use),), ("lib",))
    _write_package_tree(tree, package, root)
    listed, errors = _since(capsys, "--list", "--project", str(tree))
    assert (listed, errors) == (
        f"app/use.pietto:5:16  sum(total) {was} sum(total) if count(total) > 0 else None\n",
        "",
    )

    (plain / "a.pietto").write_text("query q:\n    from nothing\n    select id\n")
    listed, errors = _since(capsys, "--list", "--project", str(plain), code=1)
    assert listed == ""
    assert "a.pietto:2:5 PIE-S2301 error:" in errors


def _listed_changes(path: Path, listed: str) -> list[tuple[int, str]]:
    changes = []
    prefix = f"{path}:"
    for entry in listed.splitlines():
        assert entry.startswith(prefix)
        location, change = entry.removeprefix(prefix).split("  ", 1)
        line, column = location.split(":")
        assert int(column) > 0
        changes.append((int(line), change))
    return changes


def test_migrate_since_lists_where_mysql_took_an_enum_by_its_letters(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """No text keeps the letters, so the file is printed as it is."""
    text = (
        "enum Mood: sad, ok, happy\n\n"
        "shape Person:\n    id: Int\n    mood: Mood\n    was: Mood | None\n\n"
        'source people: Person = mysql.table("app.people")\n\n'
        "query first:\n    from people\n"
        '    where mood > "sad" and mood == "ok" and "sad" <= was <= "ok"\n'
        "    select id, mood, v = coalesce(was, mood)\n    order by mood, id\n\n"
        "query second:\n    from first\n    select id, w = v\n    order by v, id\n\n"
        "query named:\n    from people\n    select id, m = mood\n\n"
        "query both:\n    union all named, named\n\n"
        "query third:\n    from both\n"
        "    select id, r = row_number() window(order by m, id)\n"
        "    order by r\n\n"
        "query fourth:\n    from people\n    select id\n"
        "    order by nullif(mood, was), id\n"
    )
    path = tmp_path / "people.pietto"
    path.write_bytes(text.encode())
    test = "goes by the order of the enum, where MySQL went by the letters"
    key = "sorts by the order of the enum, where MySQL sorted by the letters"
    source, listed = _since(capsys, str(path))
    assert source == text
    assert _listed_changes(path, listed) == [
        (12, f'mood > "sad" {test}'),
        (12, f'"sad" <= was <= "ok" {test}'),
        (19, f"v {key}"),
        (30, f"m {key}"),
        (36, f"nullif(mood, was) {key}"),
    ]
    assert _since(capsys, "--list", str(path)) == (listed, "")
    assert cli.main(["migrate", "--since", "0.2.9", "--list", str(path)]) == 0
    captured = capsys.readouterr()
    assert captured.out == captured.err == ""
    # PostgreSQL has always had this order.
    path.write_text(text.replace("mysql.table", "postgres.table"), encoding="utf-8")
    assert _since(capsys, "--list", str(path)) == ("", "")


def test_migrate_since_follows_an_enum_through_the_names_of_its_query(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (
        "enum Mood: sad, ok, happy\n\ntype Feeling = Mood\n\n"
        "shape Person:\n    id: Int\n    mood: Mood\n    was: Feeling | None\n"
        "    person_key = unique(id)\n\n"
        'source people: Person = mysql.table("app.people")\n\n'
        # `having` reads outputs.
        "query groups:\n    from people\n    group by mood\n    select mood, n = count()\n"
        '    having mood > "sad" and n > 1\n\n'
        # A field whose type is an alias.
        'query alias:\n    from people\n    where was > "sad" and "sad" <= was <= "ok"\n'
        "    select id, v = coalesce(was, mood)\n\n"
        # The value of a window, under another name in a later query.
        "query before:\n    from people\n"
        "    select id, p = lag(mood) window(order by id)\n\n"
        "query later:\n    from before\n    select id, q = p\n\n"
        "query sorted:\n    from later\n    select id, q\n    order by q, id\n\n"
        # A `v` that is the column itself, in a file that has another one.
        "query plain:\n    from people\n    select id, v = mood\n    order by v, id\n\n"
        # A computed `let` as the key of a window.
        "query ranked:\n    from people\n    let k = mood if id > 3 else None\n    let w = k\n"
        "    select id, r = rank() window(order by w)\n\n"
        "query joined:\n    from plain\n    inner join alias on alias.id == plain.id\n"
        "    select id = plain.id, a = plain.v, b = alias.v\n    order by a, b\n"
    )
    path = tmp_path / "people.pietto"
    path.write_bytes(text.encode())
    test = "goes by the order of the enum, where MySQL went by the letters"
    key = "sorts by the order of the enum, where MySQL sorted by the letters"
    listed = _since(capsys, "--list", str(path))[0]
    lines = text.split("\n")
    assert [
        (lines[line - 1].strip(), change)
        for line, change in _listed_changes(path, listed)
    ] == [
        ('having mood > "sad" and n > 1', f'mood > "sad" {test}'),
        ('where was > "sad" and "sad" <= was <= "ok"', f'was > "sad" {test}'),
        ('where was > "sad" and "sad" <= was <= "ok"', f'"sad" <= was <= "ok" {test}'),
        ("order by q, id", f"q {key}"),
        ("select id, r = rank() window(order by w)", f"w {key}"),
        ("order by a, b", f"b {key}"),
    ]


def test_migrate_enum_keys_use_the_input_of_each_window_and_relation(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "keys.pietto"
    path.write_text(
        """enum Mood: sad, ok, happy

shape Person:
    id: Int
    mood: Mood
    was: Mood | None

source people: Person = mysql.table("app.people")
source others: Person = postgres.table("app.others")

query first:
    from people
    select id, mood, v = coalesce(was, mood)

query second:
    from first
    select id, v = mood, r = rank() window(order by v)

query third:
    from first
    select id, mood = v, r = rank() window(order by mood)

query fourth:
    let y = first
    let x = y
    from x
    select id, v
    order by x.v, v

query fifth:
    from people
    let x = first
    inner join x on x.id == people.id
    select z = x.v, people.id
    order by x.v, z

query sixth:
    from others
    where mood > "sad"
    select id, k = coalesce(was, mood)
    order by k
""",
        encoding="utf-8",
    )
    listed = _since(capsys, "--list", str(path))[0]
    assert [s.split("  ", 1)[1].split()[0] for s in listed.splitlines()] == [
        "v",
        "x.v",
        "v",
        "x.v",
        "z",
    ]


def test_migrate_since_lists_where_mysql_took_a_uuid_by_its_letters(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """No text keeps the letters, so the file is printed as it is."""
    text = (
        'FIRST: Text = "00000000-0000-0000-0000-000000000001"\n\n'
        "shape Event:\n    id: UUID\n    was: UUID | None\n    day: Date\n    note: Text\n"
        "    parent: Parent | None\n\n"
        'source events: Event = mysql.table("app.events")\n\n'
        "query q:\n    from events\n"
        "    let w = FIRST\n"
        "    where id == FIRST or was != w or FIRST <= was <= FIRST\n"
        "    select:\n        id\n"
        "        listed = id in (FIRST, was) or same_value(was, FIRST)\n"
        '        others = id == was and id in (was, id) and day == "2026-02-28" and note == FIRST\n'
        "        below = id < FIRST\n"
        "        aliased = parent == FIRST\n"
        "type Parent = Key\ntype Key = UUID\n"
    )
    path = tmp_path / "events.pietto"
    path.write_bytes(text.encode())
    source, listed = _since(capsys, str(path))
    assert source == text
    change = "compares two UUIDs, where MySQL compared the bytes of one with the letters of the text"
    assert _listed_changes(path, listed) == [
        (15, f"id == FIRST {change}"),
        (15, f"was != w {change}"),
        (15, f"FIRST <= was <= FIRST {change}"),
        (18, f"id in (FIRST, was) {change}"),
        (18, f"same_value(was, FIRST) {change}"),
        (20, f"id < FIRST {change}"),
        (21, f"parent == FIRST {change}"),
    ]
    assert _since(capsys, "--list", str(path)) == (listed, "")
    assert cli.main(["migrate", "--since", "0.2.9", "--list", str(path)]) == 0
    captured = capsys.readouterr()
    assert captured.out == captured.err == ""
    # PostgreSQL has always read the text as a UUID.
    path.write_text(text.replace("mysql.table", "postgres.table"), encoding="utf-8")
    assert _since(capsys, "--list", str(path)) == ("", "")
    # Follow the query's inputs, including a local name for an earlier query.
    mixed = (
        text
        + """
source others: Event = postgres.table("app.others")

query pg:
    from others
    where id == FIRST
    select id

query indirect:
    let xs = pg
    from xs
    where same_value(id, FIRST)
    select id
"""
    )
    path.write_bytes(mixed.encode())
    assert _since(capsys, "--list", str(path)) == (listed, "")
    assert _since(capsys, str(path)) == (mixed, listed)


def test_migrate_since_lists_mysql_uuid_comparisons_in_having(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = """type Uid = UUID
enum Mood: sad, ok, happy
shape Event:
    id: UUID
    parent: Uid
    mood: Mood
    tag: Text
source events: Event = mysql.table("app.events")
query groups:
    from events
    group by id, parent, mood, tag
    select id, previous = parent, mood, tag, n = count()
    having:
        id == "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11"
        mood > "sad"
        "00000000-0000-0000-0000-000000000001" <= previous
        id != previous
        tag == "00000000-0000-0000-0000-000000000001"
"""
    path = tmp_path / "events.pietto"
    path.write_bytes(text.encode())
    source, listed = _since(capsys, str(path))
    assert source == text
    enum = "goes by the order of the enum, where MySQL went by the letters"
    uuid = "compares two UUIDs, where MySQL compared the bytes of one with the letters of the text"
    assert [line.removeprefix(f"{path}:") for line in listed.splitlines()] == [
        f'14:9  id == "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11" {uuid}',
        f'15:9  mood > "sad" {enum}',
        f'16:9  "00000000-0000-0000-0000-000000000001" <= previous {uuid}',
    ]
    assert _since(capsys, "--list", str(path)) == (listed, "")
    path.write_text(text.replace("mysql.table", "postgres.table"), encoding="utf-8")
    assert _since(capsys, "--list", str(path)) == ("", "")


def test_migrate_since_lists_each_authored_comparison_in_a_chain_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = """enum Mood: sad, ok, happy
FIRST: Text = "00000000-0000-0000-0000-000000000001"
shape Event:
    id: UUID
    was: UUID | None
    mood: Mood
    n: Int
source events: Event = mysql.table("app.events")
query q:
    from events
    where:
        "sad" <= mood < "happy"
        0 < (1 if mood > "sad" else 0) < 10
        was <= id < FIRST
        id < FIRST < was
        0 < (1 if id == FIRST else 0) < 10
        id < was < id
        0 < n < 10
    select mood = id, n = mood
query other:
    from events
    where:
        0 < (1 if mood > "sad" else 0) < 10
        mood > "sad" or mood > "sad"
    select id
"""
    path = tmp_path / "events.pietto"
    path.write_bytes(text.encode())
    source, listed = _since(capsys, str(path))
    assert source == text
    enum = "goes by the order of the enum, where MySQL went by the letters"
    uuid = "compares two UUIDs, where MySQL compared the bytes of one with the letters of the text"
    assert [line.removeprefix(f"{path}:") for line in listed.splitlines()] == [
        f'12:9  "sad" <= mood {enum}',
        f'12:18  mood < "happy" {enum}',
        f'13:19  mood > "sad" {enum}',
        f"14:16  id < FIRST {uuid}",
        f"15:9  id < FIRST {uuid}",
        f"15:14  FIRST < was {uuid}",
        f"16:19  id == FIRST {uuid}",
        f'23:19  mood > "sad" {enum}',
        f'24:9  mood > "sad" {enum}',
        f'24:25  mood > "sad" {enum}',
    ]
    assert _since(capsys, "--list", str(path)) == (listed, "")
    path.write_text(text.replace("mysql.table", "postgres.table"), encoding="utf-8")
    assert _since(capsys, "--list", str(path)) == ("", "")


def test_migrate_since_reads_only_a_source_that_checks(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    good, bad = tmp_path / "good.pietto", tmp_path / "bad.pietto"
    good.write_text(_SHOP + "query q:\n    from orders\n    select s = sum(fee)\n")
    bad.write_text(_SHOP + "query q:\n    from orders\n    select s = sum(nothing)\n")

    source, errors = _since(capsys, str(bad), code=1)
    assert source == ""
    assert f"{bad}:{_LINES + 3}:20 PIE-" in errors

    listed, errors = _since(
        capsys, "--list", str(tmp_path / "none.pietto"), str(bad), str(good), code=2
    )
    assert listed.startswith(f"{good}:{_LINES + 3}:16  sum(fee) is 0 where it was None")
    assert f"{bad}:{_LINES + 3}:20 PIE-" in errors
    assert f"{tmp_path / 'none.pietto'}: error:" in errors


def test_migrate_since_takes_the_changes_after_its_release(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "shop.pietto"
    path.write_text(_SHOP + "query q:\n    from orders\n    select s = sum(fee)\n")

    for release, lines, said in [
        ("0.2.7", 1, _NOTE),
        ("0.2.8", 1, _NOTE),
        ("0.2.9", 0, ""),
    ]:
        assert cli.main(["migrate", "--since", release, "--list", str(path)]) == 0
        captured = capsys.readouterr()
        assert (len(captured.out.splitlines()), captured.err) == (lines, said)


@pytest.mark.parametrize(
    ("arguments", "message"),
    [
        (["--list", "a"], "--list and --project need --since"),
        (["--project", "."], "--list and --project need --since"),
        (["a", "b"], "several paths need --since and --list"),
        (["--since", "0.2.8"], "the following arguments are required: path"),
        (["--since", "0.2.8", "a", "b"], "several paths need --since and --list"),
        (["--since", "0.2.8", "--project", "."], "--project needs --list"),
        (
            ["--since", "0.2.8", "--list", "--project", ".", "a"],
            "argument path: not allowed with argument --project",
        ),
        (
            ["--since", "0.2", "a"],
            "argument --since: expected a release such as 0.2.8",
        ),
        (
            ["--since", "0.2.+9", "a"],
            "argument --since: expected a release such as 0.2.8",
        ),
        (
            ["--since", "2.9.0", "a"],
            "argument --since: this Pietto knows no release after ",
        ),
        (
            ["--since", "0.2.8", "--since", "0.2.8", "a"],
            "argument --since: option given more than once",
        ),
    ],
)
def test_migrate_since_refuses_other_arguments(
    arguments: list[str], message: str, capsys: pytest.CaptureFixture[str]
) -> None:
    assert cli.main(["migrate", *arguments]) == 2
    captured = capsys.readouterr()
    assert captured.out == ""
    assert f"pietto migrate: error: {message}" in captured.err
