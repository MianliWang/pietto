from __future__ import annotations

from itertools import product
from pathlib import Path

import _pietto_cli_public as cli_public
from pietto.parser_api import parse_source


PREFIX = "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n"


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
        f"        result = {call} window(order by category {frame})\n"
        for name, (call, frame) in frames.items()
    )
    source += (
        "query named:\n    from rows\n"
        "    let w = window(order by category rows between 1 following and"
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
            value = f"{value} OVER {window}"
            assert lines[-1] == "FROM `rows`"
        assert lines[1] == f"    {value} AS `result`", (call, pair)
    assert guarded == 30 * len(calls)
