from __future__ import annotations

import json
import re
from itertools import permutations, product
from pathlib import Path

import _pietto_cli_public as cli_public
import _pietto_sql_check_project as projects
import _pietto_sql_decimal_sums as decimal_sums
import pytest
from _pietto_sql_emission_document import without_alias_digest
from pietto.compiler import compile_all_sql, compile_sql
from pietto.parser_api import parse_source


PREFIX = "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n    row_key = unique(id)\n"


def _source(
    call: str,
    *,
    frame: str | None = None,
    connector: str = "postgres.table",
    declarations: str = "",
) -> str:
    frame_source = "" if frame is None else f" {frame}"
    return (
        PREFIX + f'source rows: Row = {connector}("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n"
        f"        result = {call} window(order by id{frame_source})\n"
        f"{declarations}"
    )


def test_reverse_modifier_order_is_parser_negative_and_keywords_are_contextual() -> (
    None
):
    invalid = parse_source(
        _source("nth_value(value, 2) respect nulls from first"),
        path="slice9.pietto",
    )
    assert any(item.severity == "error" for item in invalid.diagnostics)
    contextual = parse_source(
        "shape Keywords:\n"
        "    first: Int\n"
        "    last: Int\n"
        "    respect: Int\n"
        "    ignore: Int\n"
        "    nulls: Int\n",
        path="slice9.pietto",
    )
    assert contextual.diagnostics == ()


# Of every ROWS frame with offsets 0 to 3 and EXCLUDE TIES, those over which
# PostgreSQL 18.6 gave a wrong value or failed with XX000, measured against the
# standard's frame rules over every way to tie up to six rows.
_AFTER = (
    "1 following and 2 following",
    "1 following and 3 following",
    "1 following and unbounded following",
    "2 following and 2 following",
    "2 following and 3 following",
    "2 following and unbounded following",
    "3 following and 3 following",
    "3 following and unbounded following",
)
_MISREAD = {
    "first_value(value)": _AFTER,
    "nth_value(value, 1)": _AFTER,
    "nth_value(value, 2)": (*_AFTER[:3], *_AFTER[4:6], _AFTER[7]),
    "nth_value(value, 3)": (*_AFTER[1:3], _AFTER[5], _AFTER[7]),
    "last_value(value)": (
        "unbounded preceding and 1 preceding",
        "unbounded preceding and 2 preceding",
        "unbounded preceding and 3 preceding",
        "2 preceding and 1 preceding",
        "3 preceding and 1 preceding",
        "3 preceding and 2 preceding",
    ),
}


def _bounds() -> list[str]:
    """Every pair of frame bounds with an offset up to 3."""
    before = [f"{n} preceding" for n in range(4)]
    after = [f"{n} following" for n in range(4)]
    starts = ["unbounded preceding", *before, "current row", *after]
    ends = [*before, "current row", *after, "unbounded following"]
    rank = {"preceding": 0, "row": 1, "following": 2}
    pairs = [
        f"{start} and {end}"
        for start, end in product(starts, ends)
        if rank[start.split()[-1]] <= rank[end.split()[-1]]
    ]
    assert len(pairs) == 76
    return pairs


def test_postgres_refuses_exactly_the_exclude_ties_frames_it_misreads(
    tmp_path: Path,
) -> None:
    pairs = _bounds()
    frames = {
        f"q{n}": (call, f"rows between {pair} exclude ties")
        for n, (call, pair) in enumerate(product((*_MISREAD, "min(value)"), pairs))
    }
    expected = {
        name
        for name, (call, frame) in frames.items()
        if frame.split("between ")[1].split(" exclude")[0] in _MISREAD.get(call, ())
    }
    # The other exclusions and units are read right over the same bounds.
    for call, misread in _MISREAD.items():
        for frame in (
            f"rows between {misread[0]} exclude group",
            f"rows between {misread[0]} exclude current row",
            f"rows between {misread[0]}",
            f"groups between {misread[0]} exclude ties",
        ):
            frames[f"q{len(frames)}"] = (call, frame)
    source = _source("id", frame="").split("query result:")[0] + "".join(
        f"query {name}:\n    from rows\n    select:\n"
        f"        result = {call} window(order by category, id {frame})\n"
        for name, (call, frame) in frames.items()
    )
    source += (
        "query named:\n    from rows\n"
        "    let w = window(order by category, id rows between 1 following and"
        " unbounded following exclude ties)\n"
        "    select:\n        result = first_value(value) window w\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "postgres", "--format", "json")
    refused = {
        item["message"].split("RelationIR: ")[1].split(".")[0]: item
        for item in run.json["diagnostics"]
    }
    assert set(refused) == expected | {"named"}
    assert {item["code"] for item in refused.values()} == {"PIE-B1000"}
    assert refused["named"]["message"] == (
        "PostgreSQL SQL emission is not implemented for RelationIR: named. "
        "PostgreSQL misreads first_value with EXCLUDE TIES over a ROWS frame that "
        "leaves out the current row; write `exclude group`, which keeps the same rows "
        "over such a frame"
    )
    assert {item["name"] for item in run.json["artifacts"]} == set(frames) - expected


_ROWS = PREFIX + 'source rows: Row = {}.table("rows")\n'
_SHARED = """query result:
    from rows
    let __pietto_window = window(partition by category)
    let base = window(order by id)
    select:
        id
        whole = count() window __pietto_window
        place = rank() window(order by id desc)
        before = lag(value) window(order by id desc)
        near = min(value) window base(rows 2 preceding)
        far = max(value) window base(rows 2 preceding)
        alone = ntile(4) window(partition by category order by id)
    qualify dense_rank() window(order by id desc) <= 3
"""


def test_mysql_calls_over_an_equal_window_read_one_name(tmp_path: Path) -> None:
    # MySQL computes each OVER clause apart, also two of one text, where PostgreSQL computes
    # such a window once. A window that one call reads stays where it is.
    run = cli_public.emit_sql(tmp_path, _ROWS.format("mysql") + _SHARED, "mysql")

    assert (run.code, run.err) == (0, b"")
    inner = run.text.partition("FROM (\n")[2].partition("\n) AS ")[0]
    assert inner == (
        "SELECT\n"
        "    `id` AS `id`,\n"
        "    COUNT(*) OVER `__pietto_window` AS `whole`,\n"
        "    CAST(RANK() OVER `__pietto_window2` AS SIGNED) AS `place`,\n"
        "    LAG(`value`) OVER `__pietto_window2` AS `before`,\n"
        "    MIN(COALESCE(`value`)) OVER `__pietto_window3` AS `near`,\n"
        "    MAX(COALESCE(`value`)) OVER `__pietto_window3` AS `far`,\n"
        "    CAST(NTILE(4) OVER (PARTITION BY `category` COLLATE utf8mb4_0900_bin"
        " ORDER BY `id` ASC) AS SIGNED) AS `alone`,\n"
        "    CAST(DENSE_RANK() OVER `__pietto_window2` AS SIGNED)"
        " AS `__pietto_qualify_0`\n"
        "FROM `rows`\n"
        "WINDOW\n"
        "    `__pietto_window` AS (PARTITION BY `category` COLLATE utf8mb4_0900_bin),\n"
        "    `base` AS (ORDER BY `id` ASC),\n"
        "    `__pietto_window2` AS (ORDER BY `id` DESC),\n"
        "    `__pietto_window3` AS (`base` ROWS 2 PRECEDING)"
    )

    other = cli_public.emit_sql(
        tmp_path, _ROWS.format("postgres") + _SHARED, "postgres"
    )
    assert (other.code, other.err) == (0, b"")
    assert "__pietto_window2" not in other.text


_EDGES = """query result:
    from rows
    let base = window(order by id {frame})
    select:
        low = first_value(value) window {read}
        high = last_value(value) window {read}
        first_id = first_value(id) window {read}
        total = sum(value) window {read}
"""


@pytest.mark.parametrize("read", ["base", "(order by id {frame})"])
@pytest.mark.parametrize(
    ("frame", "sql"),
    [
        (
            "rows between current row and unbounded following",
            "ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING",
        ),
        (
            "rows between 0 preceding and 2 following",
            "ROWS BETWEEN 0 PRECEDING AND 2 FOLLOWING",
        ),
        (
            "rows between 0 following and 2 following",
            "ROWS BETWEEN 0 FOLLOWING AND 2 FOLLOWING",
        ),
        (
            "rows between 1 preceding and 2 following",
            "ROWS BETWEEN 1 PRECEDING AND 2 FOLLOWING",
        ),
        (
            "range between current row and unbounded following",
            "RANGE BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING",
        ),
    ],
)
def test_mysql_first_value_reads_no_name_with_last_value_from_the_current_row(
    tmp_path: Path, read: str, frame: str, sql: str
) -> None:
    # Where both read one name over a ROWS frame that starts at the current row, MySQL 8.4.12
    # gives the frame's last row as its first one, over an authored window too.
    text = _ROWS.format("mysql") + _EDGES.format(
        frame=frame, read=read.format(frame=frame)
    )

    run = cli_public.emit_sql(tmp_path, text, "mysql")

    assert (run.code, run.err) == (0, b"")
    apart = sql.startswith("ROWS") and "1 PRECEDING" not in sql
    authored = read == "base"
    shared = "base" if authored else "__pietto_window"
    names = {name: shared for name in ("low", "high", "first_id", "total")}
    if apart:
        # The windows are numbered as their first calls come.
        first, rest = (
            ("__pietto_window", "base")
            if authored
            else ("__pietto_window", "__pietto_window2")
        )
        names = {"low": first, "high": rest, "first_id": first, "total": rest}
    found = dict(
        (name, window)
        for window, name in re.findall(r"OVER `(\w+)`(?:, 0\))? AS `(\w+)`", run.text)
    )
    assert found == names
    clause = run.text.partition("WINDOW\n")[2]
    declared = dict(re.findall(r"`(\w+)` AS \((.*)\)", clause))
    assert declared == dict.fromkeys(names.values(), f"ORDER BY `id` ASC {sql}")


_CALLS = ("sum(x)", "avg(x)", "min(x)", "max(x)", "count(x)", "count()") + (
    "first_value(x)",
    "last_value(x)",
    "nth_value(x, 2)",
)


@pytest.mark.parametrize(
    ("mode", "unit"), (("file", "rows"), ("project", "rows"), ("project", "range"))
)
@pytest.mark.parametrize(
    ("frame", "test"),
    (
        ("3 preceding and 1 preceding", ("ROW_NUMBER()", "> 1")),
        ("unbounded preceding and 12 preceding", ("ROW_NUMBER()", "> 1")),
        ("1 following and 3 following", ("LEAD(1)", "= 1")),
        ("12 following and unbounded following", ("LEAD(1)", "= 1")),
        ("3 preceding and 0 preceding", None),
        ("0 following and unbounded following", None),
        ("1 preceding and 1 following", None),
        ("unbounded preceding and current row", None),
    ),
)
def test_mysql_tests_a_frame_that_leaves_out_the_current_row(
    tmp_path: Path, frame: str, test: tuple[str, str] | None, mode: str, unit: str
) -> None:
    """Where MySQL 8.4 knows that a window has one row, it computes these
    functions over that row, even if the frame leaves it out."""
    body = (
        "query q:\n    from numbers\n"
        f"    let near = window(order by k {unit} between {frame})\n    select:\n"
        + "".join(f"        v{i} = {c} window near\n" for i, c in enumerate(_CALLS))
        + "        place = row_number() window(order by k)\n"
    )
    for target in ("mysql", "postgres"):
        root = tmp_path / target
        decimal_sums.write_numbers(root, target, 12, 2, body)
        source = root / "main.pietto"
        keyed = source.read_text(encoding="utf-8").replace(
            "\nsource", "\n    number_key = unique(k)\nsource"
        )
        if mode == "file":
            run = cli_public.emit_sql(tmp_path, keyed, target)
            assert run.code == 0, run.err
            sql = run.text
        else:
            source.write_text(keyed, encoding="utf-8")
            if unit == "range":  # its offsets need a key of 32 bits or fewer
                contract = json.loads((root / "contract.json").read_text("utf-8"))
                key = contract["sources"][0]["fields"][0]["representation"]
                kind = {"mysql": "my_int", "postgres": "pg_int4"}[target]
                key["storage"] = {"kind": kind}
                key["domain"] |= {"min": str(-(2**31)), "max": str(2**31 - 1)}
                (root / "contract.json").write_text(json.dumps(contract), "utf-8")
            emission = compile_sql(
                root,
                module="main.pietto",
                kind="query",
                name="q",
                dialect=target,
                emission_contract="contract.json",
            )
            document = json.loads(emission.document)
            assert document["status"] == "VERIFIED", document
            sql = document["sql"]
        tests = re.findall(
            r"CASE WHEN (ROW_NUMBER\(\)|LEAD\(1\)) OVER `\w+` ([>=] \d+) THEN ",
            sql,
        )
        tested = target == "mysql" and test is not None
        assert tests == [test] * (len(_CALLS) if tested else 0), sql
        assert sql.count(" ELSE 0 END") == 2 * tested, sql
        if tested:  # one window for every test and value
            assert sql.count(f" {unit.upper()} BETWEEN ") == 1


def test_mysql_asks_for_a_row_beside_this_one_for_exactly_the_frames_without_it(
    tmp_path: Path,
) -> None:
    """Over a relation of one constant row MySQL 8.4 takes that row for each of them."""
    calls = {
        "count()": "COUNT(*)",
        "count(value)": "COUNT(`value`)",
        "sum(value)": "SUM(`value`)",
        "min(value)": "MIN(COALESCE(`value`))",
        "first_value(value)": "FIRST_VALUE(`value`)",
        "last_value(value)": "LAST_VALUE(`value`)",
        "nth_value(value, 2)": "NTH_VALUE(`value`, 2)",
    }
    frames = {f"q{n}": pair for n, pair in enumerate(product(calls, _bounds()))}
    source = _source("id", connector="mysql.table").split("query result:")[0] + "".join(
        f"query {name}:\n    from rows\n    select:\n"
        f"        result = {call} window(order by id rows between {pair})\n"
        for name, (call, pair) in frames.items()
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    written = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    assert set(written) == set(frames)
    away = {f"{n} {side}" for n in (1, 2, 3) for side in ("preceding", "following")}
    rows_from_here = ("current row", "0 preceding", "0 following")
    guarded = 0
    for name, (call, pair) in frames.items():
        start, end = pair.split(" and ")
        window = f"(ORDER BY `id` ASC ROWS BETWEEN {pair.upper()})"
        value, test = calls[call], ""
        if end in away and end.endswith("preceding"):
            test = "ROW_NUMBER() OVER `__pietto_window` > 1"
        elif start in away and start.endswith("following"):
            test = "LEAD(1) OVER `__pietto_window` = 1"
        lines = written[name].splitlines()
        if test:
            guarded += 1
            none = " ELSE 0" if call.startswith("count") else ""
            value = f"CASE WHEN {test} THEN {value} OVER `__pietto_window`{none} END"
            assert lines[-1] == f"    `__pietto_window` AS {window}"
        else:
            rest = start in rows_from_here and end == "unbounded following"
            if rest and call == "min(value)":  # the other way around, up to the row
                window = "(ORDER BY `id` DESC ROWS UNBOUNDED PRECEDING)"
            value = f"{value} OVER {window}"
            assert lines[-1] == "FROM `rows`"
        if call == "sum(value)":
            value = f"COALESCE({value}, 0)"
        assert lines[1] == f"    {value} AS `result`", (call, pair)
    assert guarded == 30 * len(calls)


_OWN_KEY = (
    "from rows\n    select:\n        a = {call} window(partition by p {window})\n"
)
_LAST = "LAST_VALUE(x) OVER w"
_FIRST = "FIRST_VALUE(x) OVER w"
# (call, window, SQL): `w` is the window itself and `p` that of the whole partition.
_EXTREMES = [
    (
        "max(f)",
        "order by f groups between current row and current row",
        "CASE WHEN COALESCE(MAX(f) OVER p) IS NOT NULL THEN f END + 0",
    ),
    (
        "min(x)",
        "order by x desc nulls first, id rows between current row and 9 following",
        _LAST,
    ),
    (
        "max(x)",
        "order by x, id rows between 1 preceding and unbounded following",
        f"CASE WHEN COALESCE({_FIRST}) IS NOT NULL THEN MAX(x) OVER p END",
    ),
    (
        "min(x)",
        "order by x, id rows between 1 preceding and unbounded following",
        _FIRST,
    ),
    ("min(x)", "order by x, id rows 40 preceding", _FIRST),
    (
        "max(x)",
        "order by x, id rows 40 preceding",
        f"COALESCE(x, CASE WHEN COALESCE({_FIRST}) IS NOT NULL THEN MAX(x) OVER p END)",
    ),
    (
        "max(x)",
        "order by x, id rows between unbounded preceding and 2 following",
        f"COALESCE({_LAST}, MAX(x) OVER p)",
    ),
    (
        "min(x)",
        "order by x desc, id rows between 30 preceding and 30 following",
        f"COALESCE({_LAST}, CASE WHEN COALESCE({_FIRST}) IS NOT NULL THEN MIN(x) OVER p END)",
    ),
    (
        "min(y)",
        "order by y, id rows between 2 following and 5 following",
        f"CASE WHEN LEAD(1) OVER w = 1 THEN {_FIRST.replace('x', 'y')} END",
    ),
    (
        "max(y)",
        "order by y, id rows between 0 preceding and 3 following",
        "LAST_VALUE(y) OVER w",
    ),
    # No row lies at an end of a frame that begins or ends at the current row and does not hold it.
    (
        "min(y)",
        "order by y, id rows between 0 preceding and 2 preceding",
        "CASE WHEN ROW_NUMBER() OVER w > 1 THEN MIN(COALESCE(y)) OVER w END",
    ),
    # MySQL's own shortcut, and frames that it reads once or whose rows are few.
    ("max(y)", "order by y, id rows 40 preceding", "MAX(y) OVER w"),
    ("max(y)", "order by id rows 40 preceding", "MAX(y) OVER w"),
    ("max(x)", "order by x, id rows unbounded preceding", "MAX(COALESCE(x)) OVER w"),
    ("max(x)", "order by x, id rows 3 preceding", "MAX(COALESCE(x)) OVER w"),
    # Another key, which MySQL may know as the value under another name.
    ("max(x)", "order by id rows 40 preceding", "MAX(COALESCE(x)) OVER w"),
    (
        "min(y)",
        "order by id rows between current row and 40 following",
        "MIN(COALESCE(y)) OVER w",
    ),
]
_OWN_KEY_FIELDS = {"id": "Int", "p": "Int", "x": "Int?", "y": "Int", "f": "Float?"}


def _mysql_queries(
    root: Path, mode: str, bodies: dict[str, str], tables: str = ""
) -> dict[str, str]:
    """MySQL's SQL of each query over `rows` in a file or in a project."""
    fields = "".join(
        f"    {name}: {kind.replace('?', ' | None')}\n"
        for name, kind in _OWN_KEY_FIELDS.items()
    )
    text = (
        f"shape Row:\n{fields}    row_key = unique(id)\n\n"
        'source rows: Row = mysql.table("app.rows")\n\n'
    ) + tables
    text += "\n".join(f"query {name}:\n    {body}" for name, body in bodies.items())
    if mode == "file":
        run = cli_public.emit_sql(root, text, "mysql", "--format", "json")
        assert run.code == 0, run.json
        return {item["name"]: item["sql"] for item in run.json["artifacts"]}
    source = projects.source("mysql", "main.pietto", "rows", _OWN_KEY_FIELDS)
    projects.write(root, {"main.pietto": text}, projects.contract("mysql", source))
    batch = json.loads(
        compile_all_sql(
            root, kind="query", dialect="mysql", emission_contract="contract.json"
        ).document
    )
    assert batch["status"] == "VERIFIED", batch
    return {item["owner"]["name"]: item["document"]["sql"] for item in batch["items"]}


def _window_values(sql: str) -> tuple[list[str], list[str]]:
    """The windowed values of a statement, `w` for a window with an order and `p` for one
    without, and the names that it defines."""
    text = re.sub(r"`[st]\d`\.", "", " ".join(sql.split()))
    text = text.replace(" COLLATE utf8mb4_0900_bin", "").replace(" + 0e0", " + 0")
    named = dict(
        re.findall(r"`(\w+)` AS (\((?:(?:PARTITION|ORDER) BY [^()]*)?\))", text)
    )
    for name, window in named.items():
        text = text.replace(f"OVER `{name}`", f"OVER {window}")
    values = next(
        part.split(" FROM ")[0].split("*/ ")[-1]
        for part in text.split("SELECT ")
        if " OVER " in part
    )
    values = re.sub(r"OVER \(([^()]*)\)", _short, values).replace("`", "")
    held = r"\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)"
    item = rf"(?:^|, )((?:[^,()]|{held})+) AS \w+"
    return [v for v in re.findall(item, values) if " OVER " in v], list(named)


def _short(window: re.Match[str]) -> str:
    return "OVER w" if "ORDER BY" in window[1] else "OVER p"


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_reads_the_extreme_of_its_windows_first_key_once(
    tmp_path: Path, mode: str
) -> None:
    """MySQL reads every row of the frame for each row where a NULL test stands before the key
    or COALESCE hides it. The value at an edge of the frame, and the extreme of the partition
    behind the rows that hold None, are read once."""
    bodies = {
        f"q{n}": _OWN_KEY.format(call=call, window=window)
        for n, (call, window, _) in enumerate(_EXTREMES)
    }
    written = _mysql_queries(tmp_path, mode, bodies)
    found = {name: _window_values(sql)[0] for name, sql in written.items()}
    assert found == {f"q{n}": [sql] for n, (_, _, sql) in enumerate(_EXTREMES)}


# (call, window, the keys of MySQL's window over ROWS UNBOUNDED PRECEDING)
_RUNNING = [
    ("max(x)", "order by x", "x IS NULL, x ASC"),
    ("min(x)", "order by x desc nulls first, id", "x IS NULL DESC, x DESC, id ASC"),
    ("max(y)", "order by y range unbounded preceding", "y ASC"),
    # Rows that tie stand by the value, the extreme one first, so each has it.
    ("max(x)", "order by y", "y ASC, x DESC"),
    ("min(x)", "order by p, y", "p ASC, y ASC, x IS NULL, x ASC"),
    # One call relies on no key by which no rows tie.
    ("max(x)", "order by id", "id ASC, x DESC"),
    ("min(y)", "order by x groups unbounded preceding", "x IS NULL, x ASC, y ASC"),
    ("max(f)", "order by y", "y ASC, f DESC"),
    # From the current row to the end: the other way around.
    (
        "max(x)",
        "order by y range between current row and unbounded following",
        "y DESC, x DESC",
    ),
    (
        "min(x)",
        "order by x, id rows between current row and unbounded following",
        "x IS NULL DESC, x DESC, id DESC",
    ),
    (
        "max(x)",
        "order by x nulls first range between current row and unbounded following",
        "x DESC",
    ),
    (
        "max(x)",
        "order by id rows between current row and unbounded following",
        "id DESC",
    ),
]


@pytest.mark.parametrize("call", ("max(x)", "min(y)", "sum(x)"))
@pytest.mark.parametrize("left_out", ("current row", "group", "ties"))
def test_mysql_refuses_a_running_frame_that_leaves_out_rows(
    tmp_path: Path, call: str, left_out: str
) -> None:
    """MySQL has no EXCLUDE, and the window over ROWS that holds a running extreme has none."""
    window = "order by y range between unbounded preceding and current row"
    fields = "".join(f"    {name}: Int\n" for name in ("id", "p", "x", "y"))
    text = (
        f"shape Row:\n{fields}    row_key = unique(id)\n\n"
        'source rows: Row = mysql.table("app.rows")\n\nquery q:\n    '
    )
    kept = _OWN_KEY.format(call=call, window=window)
    run = cli_public.emit_sql(tmp_path, text + kept, "mysql")
    assert run.code == 0, run
    kept = _OWN_KEY.format(call=call, window=f"{window} exclude {left_out}")
    run = cli_public.emit_sql(tmp_path, text + kept, "mysql", "--format", "json")
    assert (run.code, run.codes) == (1, ["PIE-B1000"])
    assert "EXCLUDE" in run.json["diagnostics"][0]["message"]


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_reads_a_running_extreme_over_rows(tmp_path: Path, mode: str) -> None:
    """MySQL reads the whole frame again for each row over another frame, and buffers it for
    its shortcut. Up to the peers of the row it holds what the first of them has where they
    stand by the value."""
    bodies = {
        f"q{n}": _OWN_KEY.format(call=call, window=window)
        for n, (call, window, _) in enumerate(_RUNNING)
    }
    written = _mysql_queries(tmp_path, mode, bodies)
    frame = {
        "file": "ROWS UNBOUNDED PRECEDING",
        "project": "ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW",
    }[mode]
    for n, (call, _, keys) in enumerate(_RUNNING):
        text = written[f"q{n}"].replace("`s0`.", "").replace("`", "")
        name, value = call[:3].upper(), call[4:5]
        value = value if value == "y" else f"COALESCE({value})"
        window = f"(PARTITION BY p ORDER BY {keys} {frame})"
        assert f"{name}({value}) OVER {window}" in text, call


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_extremes_of_one_partition_share_its_window(
    tmp_path: Path, mode: str
) -> None:
    after = "order by x, id rows between current row and 40 following"
    wide = "order by x, id rows between 40 preceding and unbounded following"
    bodies = {
        "shared": "from rows\n    select:\n"
        "        low = min(x) window(partition by p order by x)\n"
        "        high = max(x) window(partition by p order by x)\n",
        "whole": "from rows\n    select:\n"
        f"        high = max(x) window(partition by p {wide})\n"
        f"        low = min(x) window(partition by p {wide.replace('x,', 'x desc,')})\n",
        # A window of the partition alone is the same one.
        "partition": "from rows\n    select:\n"
        f"        high = max(x) window(partition by p {wide})\n"
        "        most = max(id) window(partition by p)\n"
        "        total = count() window(partition by p range between unbounded preceding "
        "and unbounded following)\n",
        # A LAST_VALUE over ROWS from the current row makes a FIRST_VALUE of its name wrong.
        "apart": f"from rows\n    let w = window({after})\n    select:\n"
        "        high = max(x) window w\n        first = first_value(id) window w\n",
        # The test makes `x` a value that is never None.
        "tested": "from rows\n    where x is not None\n    select:\n"
        "        high = max(x) window(order by x)\n",
    }
    written = _mysql_queries(tmp_path, mode, bodies)
    values, names = _window_values(written["shared"])
    assert values == ["MIN(COALESCE(x)) OVER w", "MAX(COALESCE(x)) OVER w"]
    assert len(names) == 1
    values, names = _window_values(written["whole"])
    assert values == [
        f"CASE WHEN COALESCE({_FIRST}) IS NOT NULL THEN {name}(x) OVER p END"
        for name in ("MAX", "MIN")
    ]
    assert len(names) == 1
    values, names = _window_values(written["partition"])
    assert [value.count(" OVER p") for value in values] == [1, 1, 1]
    assert len(names) == 1
    assert re.search(r"MAX\((?:`t1`\.)?`(?:x|c2)`\) OVER \(ORDER BY", written["tested"])
    last = re.findall(r"LAST_VALUE\([^)]*\) OVER (`\w+`|\()", written["apart"])
    first = re.findall(r"FIRST_VALUE\([^)]*\) OVER (`\w+`|\()", written["apart"])
    assert len(last) == len(first) == 1 and last != first


def _plain_sql(sql: str) -> str:
    """A statement of either mode in one spelling."""
    text = re.sub(r"`(?:s|t)\d+`\.", "", " ".join(sql.split()))
    text = text.replace(
        "BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW", "UNBOUNDED PRECEDING"
    )
    return text.replace("0e0", "0").replace("`", "")


_LAST_OF_TIES = re.compile(
    r"\w+ AS \(PARTITION BY ((?:\w+(?: \+ 0| COLLATE \w+)?, )*)(\w+) ORDER BY (\w+) DESC "
    r"ROWS UNBOUNDED PRECEDING\)"
)


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_extremes_of_one_window_read_the_last_of_the_rows_that_tie(
    tmp_path: Path, mode: str
) -> None:
    """One call sorts the rows that tie by its value. More of them share the window: a derived
    table has their values up to each row, and the SELECT around it takes those of the last of the
    rows that tie, whether a key says that there are none or not."""

    def body(
        calls: str, order: str = "partition by p, f order by y", more: str = ""
    ) -> str:
        outputs = "".join(
            f"        v{n} = {call} window w\n"
            for n, call in enumerate(calls.split(", "))
        )
        return f"from rows\n    let w = window({order})\n{more}    select:\n{outputs}"

    pair = "min(x), max(x)"
    bodies = {
        "one": (body("max(x), max(x), sum(y)"), 0, 0),
        # Rows that tie have one value of a key.
        "keys": (body("min(y), max(y)"), 0, 0),
        "pair": (body(pair), 1, 2),
        "beside a key": (body("max(x), max(y)"), 1, 1),
        "total": (body(pair + ", sum(id), rank()"), 1, 2),
        "unique": (body(pair + ", max(f)", "order by y, id"), 1, 3),
        "many": (
            body(", ".join(f"{f}({x})" for f in ("min", "max") for x in "xyf")),
            1,
            4,
        ),
        "back": (
            body(pair, "order by y range between current row and unbounded following"),
            1,
            2,
        ),
        "computed": (body(pair + ", max(z)", more="    let z = x + 1\n"), 1, 3),
        "two": (
            body(pair)
            + "        low = min(id) window(order by p)\n"
            + "        high = max(id) window(order by p)\n",
            2,
            4,
        ),
    }
    written = _mysql_queries(
        tmp_path, mode, {f"q{n}": b[0] for n, b in enumerate(bodies.values())}
    )
    for (name, (_, windows, calls)), sql in zip(
        bodies.items(), written.values(), strict=True
    ):
        text = _plain_sql(sql)
        last = _LAST_OF_TIES.findall(text)
        assert (len(last), text.count("FIRST_VALUE(")) == (windows, calls), (name, text)
        assert "GREATEST(" not in text and "LEAST(" not in text
        for _, rank, row in last:
            place = r"(?:CAST\()?{}\(\) OVER (\w+)(?: AS SIGNED\))? AS {}\b"
            ranked = re.search(place.format("RANK", rank), text)
            numbered = re.search(place.format("ROW_NUMBER", row), text)
            # One pass has the numbers and the values: another sort could turn the rows that tie.
            assert ranked and numbered and ranked[1] == numbered[1], (name, text)
            values = re.findall(rf"(?:MIN|MAX)\(\S+ OVER {ranked[1]}\b", text)
            assert len(values) >= 2, (name, text)
    # MySQL takes a condition of a reader on `p` below both SELECTs by the output that has it.
    shown = "    select:\n        p\n"
    handed = body(pair, "partition by p order by y").replace("    select:\n", shown)
    (root := tmp_path / "handed").mkdir()
    text = _plain_sql(_mysql_queries(root, mode, {"q": handed})["q"])
    assert not re.search(" AS (?:tie_key0|__pietto_ties_2)", text), text
    # One call in each SELECT for a value, and the two numbers.
    assert _plain_sql(written["q6"]).count(" OVER ") == 6 + 2 + 4
    keys = _LAST_OF_TIES.findall(_plain_sql(written["q2"]))[0][0]
    assert re.fullmatch(r"\w+, \w+ \+ 0, ", keys), keys


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_extremes_find_the_last_of_the_rows_that_tie_in_any_relation(
    tmp_path: Path, mode: str
) -> None:
    """Over a table, a JOIN or groups, under a QUALIFY and under an order with a LIMIT, which stay
    outside."""
    pair = (
        "        low = min({0}) window(order by {1})\n"
        "        high = max({0}) window(order by {1})\n"
    )
    bodies = {
        "over_table": "from shown\n    select:\n"
        + pair.format("x", "y, id")
        + "        most = max(z) window(order by y, id)\n\n"
        "table shown:\n    from rows\n    select id, x, y, z = x + 1\n",
        "join": "from rows\n    let others = rows\n"
        "    inner join others on others.id == rows.x\n    select:\n"
        + pair.format("others.x", "rows.y"),
        "groups": "from rows\n    group by p, y\n    select:\n        p\n        y\n"
        + pair.format("sum(x)", "y"),
        "qualify": "from rows\n    select:\n        id\n"
        + pair.format("x", "y")
        + "    qualify max(x) window(order by y) > 1\n",
        "order": "from rows\n    select:\n        id\n"
        + pair.format("x", "y")
        + "    order by high nulls last, id\n    limit 5\n",
    }
    written = _mysql_queries(tmp_path, mode, bodies)
    for name in bodies:
        text = _plain_sql(written[name])
        assert len(_LAST_OF_TIES.findall(text)) == 1, (name, text)
        around = text.index("FIRST_VALUE(")
        inside = text.index(" OVER ", text.index(" FROM (", around))
        tail = text[inside:]
        if name == "qualify":
            assert "FIRST_VALUE(" not in tail and re.search(r" WHERE \S+ > ", tail)
        if name == "order":
            assert tail.endswith("LIMIT 5") and tail.count("LIMIT") == 1


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_extremes_read_their_own_windows_where_these_would_be_many_more(
    tmp_path: Path, mode: str
) -> None:
    """MySQL stores the rows for each window of a SELECT, and takes 127. The forms for `min` and `max`
    make them four at most, or not more than the query names: `sorts` counts those with an order."""
    orders = [
        ", ".join(keys)
        for count in (1, 2, 3, 4)
        for keys in permutations(("p", "x", "y", "f"), count)
    ]
    ties = [f"order by {order}" for order in orders]
    edges = [f"order by x, id rows {n} preceding" for n in range(30, 157)]
    both = ("min(id)", "max(id)", "sum(id)")
    bodies = {
        "pairs": (ties, both[:2], 128, True),
        "pair and total": (ties[:2], both, 6, True),
        "two totals": (ties[:2], both[1:], 4, True),
        "three totals": (ties[:3], both[1:], 3, False),
        "three pairs and totals": (ties[:3], both, 3, False),
        "totals": (ties, both[1:], 64, False),
        "edges": (edges, ("max(x)",), 127, False),
    }
    for name, (windows, calls, sorts, formed) in bodies.items():
        body = "from rows\n    select:\n" + "".join(
            f"        v{n}_{at} = {call} window({window})\n"
            for n, window in enumerate(windows)
            for at, call in enumerate(calls)
        )
        (root := tmp_path / name).mkdir()
        text = _plain_sql(_mysql_queries(root, mode, {"q": body})["q"])
        assert text.count("ORDER BY") == sorts, name
        assert ("ROWS UNBOUNDED" in text) == formed, name


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_extremes_below_a_long_chain_keep_the_windows_of_a_short_one(
    tmp_path: Path, mode: str
) -> None:
    """These calls take five windows with a SELECT around them, so they keep the four of the query,
    also in a statement so deep that it could be one without such SELECTs. There they would take
    four too, since the values are the keys of the other windows."""
    body = (
        "    let tied = window(order by y)\n    let up = window(order by y, id)\n"
        "    let down = window(order by y, id desc)\n    let other = window(order by p)\n"
        "    select:\n        low = min(id) window tied\n        high = max(id) window tied\n"
        "        by_id = max(y) window up\n        back = max(y) window down\n"
        "        present = count(x) window tied\n        beside = count(x) window other\n"
    )
    found = []
    for depth in (1, 40):
        tables = "".join(
            f"table t{n}:\n    from {'rows' if n == 0 else f't{n - 1}'}\n"
            "    select id, p, x, y\n\n"
            for n in range(depth)
        )
        (root := tmp_path / str(depth)).mkdir()
        query = f"from t{depth - 1}\n{body}"
        text = _plain_sql(_mysql_queries(root, mode, {"q": query}, tables)["q"])
        found.append((text.count("RANK()"), text.count("ORDER BY")))
    assert found[0] == found[1] and found[0][0] == 0


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_extremes_of_a_long_chain_nest_no_more_selects(
    tmp_path: Path, mode: str
) -> None:
    """MySQL takes 64 SELECTs inside one another. The SELECT around several calls of one window is one
    more for each relation, so a chain that passes the limit with it is written without any, up to
    the longest that MySQL takes without windows."""
    most, longest = {"file": (31, 63), "project": (21, 31)}[mode]
    for length, formed in ((most, True), (most + 1, False), (longest, False)):
        tables = "".join(
            f"table t{n}:\n    from {'rows' if n == 0 else f't{n - 1}'}\n    select:\n"
            "        id\n        p\n        y\n"
            "        x = min(x) window(partition by p order by y)\n"
            "        f = max(f) window(partition by p order by y)\n\n"
            for n in range(length)
        )
        (root := tmp_path / str(length)).mkdir()
        query = f"from t{length - 1}\n    select id, x, f\n"
        text = _mysql_queries(root, mode, {"q": query}, tables)["q"]
        assert text.count("RANK()") == (length if formed else 0)
        assert text.count("MIN(") == length


def test_mysql_extremes_of_a_long_chain_with_asof_joins_nest_no_more_selects(
    tmp_path: Path,
) -> None:
    """An asof JOIN has forms that nest less, and the statement without the SELECTs around the calls
    chooses among them anew."""
    tables = (
        "shape Reading:\n    p: Int\n    day: Date\n    x: Int\n"
        "    reading_key = unique(p, day)\n\n"
        'source readings: Reading = mysql.table("app.readings")\n\n'
    )
    before = "readings"
    for n in range(45):
        tables += f"table t{n}:\n    from {before}\n"
        if n % 9 == 0:
            tables += (
                f"    let o{n} = readings\n    asof left join o{n}"
                f" on o{n}.p == {before}.p and o{n}.day <= {before}.day\n"
            )
        window = f"window(partition by {before}.p order by {before}.day)"
        tables += (
            f"    select:\n        p = {before}.p\n        day = {before}.day\n"
            f"        x = min({before}.x) {window}\n"
            f"        most = max({before}.x) {window}\n\n"
        )
        before = f"t{n}"
    body = "from t44\n    select p, day, x, most\n"
    text = _mysql_queries(tmp_path, "file", {"q": body}, tables)["q"]
    assert "RANK()" not in text and text.count("MIN(") >= 45


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_min_beside_max_reads_no_shortcut_over_rows_from_the_current_row(
    tmp_path: Path, mode: str
) -> None:
    """MySQL takes both from one edge of such a frame where they read one window."""
    frame = "order by y, id rows between current row and 50 following"
    body = (
        f"from rows\n    select:\n        low = min(y) window({frame})\n"
        f"        high = max(y) window({frame})\n"
    )
    written = _mysql_queries(tmp_path, mode, {"q": body})
    assert _window_values(written["q"])[0] == [
        "CASE WHEN COALESCE(MIN(y) OVER p) IS NOT NULL THEN y END",
        "LAST_VALUE(y) OVER w",
    ]


@pytest.mark.parametrize("mode", ("file", "project"))
def test_mysql_takes_no_output_for_the_key_that_a_running_extreme_adds(
    tmp_path: Path, mode: str
) -> None:
    """MySQL looks the key of a window up among the outputs first: `x`, which the SQL adds,
    is `y` there unless the relation has a name of its own."""
    body = (
        "from rows\n    select:\n        x = y\n"
        "        high = max(x) window(order by p)\n"
    )
    sql = without_alias_digest(_mysql_queries(tmp_path, mode, {"q": body})["q"])
    keys = re.search(r"ORDER BY (.*?) ASC, (.*?) DESC ROWS", sql)
    assert keys is not None
    if mode == "file":
        assert "`y` AS `x`" in sql.replace("`__pietto_input1`.", "")
        assert keys[2] == "`__pietto_input1`.`x`"
    else:
        # The stage shows its columns by names that no field of the source has.
        assert re.fullmatch(r"`\w+`\.`x`", keys[2])
        assert re.search(r"`\w+`\.`y` AS `c\d+`", sql)
