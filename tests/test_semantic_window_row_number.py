"""ROW_NUMBER windows as `pietto check` and `pietto explain` report them.

The window analyzer's facts (identity, stage, occurrence, project dependency
edges) are public only as explain's relation input and projections (name,
type, nullability, location, order) and the project relation column view.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

from _pietto_cli_public import Run, check, project, run

UNKNOWN_FUNCTION = "PIE-S2103"


def _program(
    *,
    kind: str = "query",
    call: str = "row_number()",
    order: tuple[str, ...] = ("observed_at",),
    partition: tuple[str, ...] = (),
    direction: str | None = None,
    upstream: bool = False,
    before: tuple[str, ...] = (),
    after: tuple[str, ...] = (),
    clause: str = "",
    where: bool = False,
    final_order: bool = False,
    limit: bool = False,
) -> str:
    prefix = (
        "shape Row:\n"
        "    id: Int\n"
        "    observed_at: Timestamp\n"
        "    label: Text\n"
        "    observed_at_key = unique(observed_at)\n"
        'source rows: Row = postgres.table("rows")\n'
    )
    input_name = "rows"
    if upstream:
        prefix += (
            "table intermediate:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        observed_at\n"
            "        label\n"
        )
        input_name = "intermediate"
    lines = [f"{kind} ranked:", f"    from {input_name}"]
    if clause == "let":
        lines.append("    let local_id = id")
    if where:
        lines.append("    where id > 0")
    if clause == "group":
        lines.append("    group by id")
    lines.append("    select:")
    lines.extend(f"        {value}" for value in before)
    lines.append(f"        rn = {call} window(")
    if partition:
        lines.append("            partition by")
        lines.extend(
            ",\n".join(f"                {value}" for value in partition).splitlines()
        )
    if order:
        lines.append("            order by")
        suffix = f" {direction}" if direction is not None else ""
        lines.extend(
            ",\n".join(
                f"                {value}{suffix}" for value in order
            ).splitlines()
        )
    lines[-1] += ")"
    lines.extend(f"        {value}" for value in after)
    if clause == "having":
        lines.append("    having id")
    if final_order:
        lines.extend(("    order by:", "        observed_at"))
    if limit:
        lines.append("    limit 10")
    return prefix + "\n".join(lines) + "\n"


def _diagnostics(result: Run) -> list[tuple[str, str, int, int]]:
    assert result.code == 1
    return [
        (
            item["code"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in result.json["diagnostics"]
    ]


def _ranked(directory: Path) -> dict[str, Any]:
    """The `ranked` relation of `pietto explain main.pietto --format json`."""
    explained = run("explain", "main.pietto", "--format", "json", cwd=directory)
    assert explained.code == 0
    (relation,) = (
        item
        for item in explained.json["metadata"]["relations"]
        if item["name"] == "ranked"
    )
    return relation


def _projections(directory: Path) -> list[tuple[str, str, str, tuple[int, ...]]]:
    return [
        (
            item["name"],
            item["type"]["name"],
            item["type"]["nullability"],
            tuple(
                item["location"][key]
                for key in ("line", "column", "end_line", "end_column")
            ),
        )
        for item in _ranked(directory)["projections"]
    ]


def _accepted(
    directory: Path, text: str
) -> list[tuple[str, str, str, tuple[int, ...]]]:
    result = check(directory, text)
    assert (result.code, result.json["diagnostics"]) == (0, [])
    return _projections(directory)


@pytest.mark.parametrize(
    ("call", "outcome"),
    (
        ("row_number()", "Int"),
        ("Row_Number()", (UNKNOWN_FUNCTION, "Unknown function: Row_Number")),
        ("ROW_NUMBER()", (UNKNOWN_FUNCTION, "Unknown function: ROW_NUMBER")),
        (
            "analytics.row_number()",
            (UNKNOWN_FUNCTION, "Unknown function: analytics.row_number"),
        ),
        ("rank()", "Int"),
        ("dense_rank()", "Int"),
        ("percent_rank()", "Float"),
        ("cume_dist()", "Float"),
        ("ntile(4)", "Int"),
        (
            "lag()",
            (
                "PIE-S2104",
                "Invalid arguments for function lag: expected 1 through 3, got 0",
            ),
        ),
        (
            "lead()",
            (
                "PIE-S2104",
                "Invalid arguments for function lead: expected 1 through 3, got 0",
            ),
        ),
        ("custom()", (UNKNOWN_FUNCTION, "Unknown function: custom")),
    ),
)
def test_exact_row_number_identity_legality_and_case_policy_are_exact(
    tmp_path: Path, call: str, outcome: str | tuple[str, str]
) -> None:
    source = _program(call=call)
    if isinstance(outcome, str):
        assert _accepted(tmp_path, source) == [
            ("rn", outcome, "non_null", (10, 9, 12, 29))
        ]
    else:
        assert _diagnostics(check(tmp_path, source)) == [(*outcome, 10, 14)]


@pytest.mark.parametrize(
    ("kind", "qualified", "upstream"),
    (
        ("query", False, False),
        ("query", True, False),
        ("table", False, False),
        ("table", True, False),
        ("query", False, True),
        ("query", True, True),
        ("table", False, True),
    ),
)
def test_window_result_is_int_non_null_in_explain_and_project_columns(
    tmp_path: Path, kind: str, qualified: bool, upstream: bool
) -> None:
    input_name = "intermediate" if upstream else "rows"
    order = f"{input_name}.observed_at" if qualified else "observed_at"
    source = _program(kind=kind, order=(order,), upstream=upstream)
    first = 16 if upstream else 10
    assert _accepted(tmp_path, source) == [
        ("rn", "Int", "non_null", (first, 9, first + 2, 29 + len(order) - 11))
    ]
    relation = _ranked(tmp_path)
    assert (relation["kind"], relation["input"]) == (
        kind,
        {"name": input_name, "kind": "table" if upstream else "source"},
    )
    root = project(tmp_path, {"main.pietto": source})
    columns = run("explain", "--project", root, "--format", "json")
    assert columns.code == 0
    assert [
        (item["kind"], item["columns"])
        for item in columns.json["relations"]
        if item["name"] == "ranked"
    ] == [
        (
            kind,
            [
                {
                    "name": "rn",
                    "nullability": "non_null",
                    "type": {"kind": "builtin", "name": "Int"},
                }
            ],
        )
    ]


@pytest.mark.parametrize(
    ("ordinary", "first"),
    (
        ("id", ("id", "Int", "non_null", (10, 9, 10, 11))),
        ("renamed = id", ("renamed", "Int", "non_null", (10, 9, 10, 21))),
        ("literal = 1", ("literal", "Int", "non_null", (10, 9, 10, 20))),
        ("text = label", ("text", "Text", "non_null", (10, 9, 10, 21))),
        ("sum_id = id + 1", ("sum_id", "Int", "non_null", (10, 9, 10, 24))),
        ("lowered = lower(label)", ("lowered", "Text", "non_null", (10, 9, 10, 31))),
    ),
)
def test_one_window_coexists_with_current_legal_non_window_outputs(
    tmp_path: Path, ordinary: str, first: tuple[str, str, str, tuple[int, ...]]
) -> None:
    assert _accepted(tmp_path, _program(before=(ordinary,))) == [
        first,
        ("rn", "Int", "non_null", (11, 9, 13, 29)),
    ]


@pytest.mark.parametrize("ordinary_count", range(4))
def test_window_occurrence_identity_uses_source_relation_ordinal_and_span(
    tmp_path: Path, ordinary_count: int
) -> None:
    before = tuple(
        "id" if index == 0 else f"id_{index} = id" for index in range(ordinary_count)
    )
    projections = _accepted(tmp_path, _program(before=before))
    assert [item[0] for item in projections] == [
        "id" if index == 0 else f"id_{index}" for index in range(ordinary_count)
    ] + ["rn"]
    line = 10 + ordinary_count
    assert projections[-1] == ("rn", "Int", "non_null", (line, 9, line + 2, 29))
    assert _ranked(tmp_path)["location"]["path"] == "main.pietto"


@pytest.mark.parametrize(
    "arguments", ("id", "id, observed_at", "id, observed_at, label")
)
def test_wrong_row_number_arity_uses_pie_s2104(tmp_path: Path, arguments: str) -> None:
    result = check(tmp_path, _program(call=f"row_number({arguments})"))
    count = len(arguments.split(", "))
    assert _diagnostics(result) == [
        (
            "PIE-S2104",
            f"Invalid arguments for function row_number: expected 0, got {count}",
            10,
            14,
        )
    ]


@pytest.mark.parametrize(
    "partition", (("id",), ("id", "label"), ("rows.id",), ("id + 1",))
)
def test_field_and_computed_partition_shapes(
    tmp_path: Path, partition: tuple[str, ...]
) -> None:
    source = _program(partition=partition)
    assert [item[0] for item in _accepted(tmp_path, source)] == ["rn"]


@pytest.mark.parametrize(
    ("order", "direction"),
    (
        ((), None),
        (("observed_at", "id"), None),
        (("observed_at", "id", "label"), None),
        (("observed_at",), "asc"),
        (("observed_at",), "desc"),
        (("rows.observed_at",), "asc"),
        (("id + 1",), "asc"),
        (("lower(label)",), "desc"),
    ),
)
def test_local_order_cardinality_and_direction_remain_unsupported(
    tmp_path: Path, order: tuple[str, ...], direction: str | None
) -> None:
    source = _program(
        order=order, partition=("id",) if not order else (), direction=direction
    )
    if order:
        assert [item[0] for item in _accepted(tmp_path, source)] == ["rn"]
    else:
        assert _diagnostics(check(tmp_path, source)) == [
            (
                UNKNOWN_FUNCTION,
                "Unsupported window computation for function row_number: "
                "requires at least one window order field",
                10,
                14,
            )
        ]


@pytest.mark.parametrize(
    ("order", "diagnostic"),
    (
        (
            "1",
            (
                UNKNOWN_FUNCTION,
                "Unsupported window computation for function row_number: "
                "window order expression must be a direct field",
                10,
                14,
            ),
        ),
        ("missing", ("PIE-S2102", "Unknown field: missing", 12, 17)),
        (
            "other.observed_at",
            ("PIE-S2102", "Unknown field: other.observed_at", 12, 17),
        ),
        ("rows.missing", ("PIE-S2102", "Unknown field: rows.missing", 12, 17)),
        (
            "rows.extra.observed_at",
            ("PIE-S2102", "Unknown field: rows.extra.observed_at", 12, 17),
        ),
        ("rn", ("PIE-S2102", "Unknown field: rn", 12, 17)),
    ),
)
def test_constant_unknown_and_invalid_qualified_order_fields_fail_closed(
    tmp_path: Path, order: str, diagnostic: tuple[str, str, int, int]
) -> None:
    assert _diagnostics(check(tmp_path, _program(order=(order,)))) == [diagnostic]


@pytest.mark.parametrize(
    ("key", "code", "text"),
    (
        ("missing + 1", "PIE-S2102", "Unknown field: missing"),
        ("unknown_fn(id)", "PIE-S2103", "Unknown function: unknown_fn"),
        (
            "same(label)",
            "PIE-S2395",
            "Invalid argument for def same at position 1 (n): expected Int, got Text",
        ),
        (
            "shifted(label)",
            "PIE-S2395",
            "Invalid argument for def shifted at position 1 (n): expected Int, got Text",
        ),
    ),
)
def test_inline_window_key_errors_report_the_authored_operand(
    tmp_path: Path, key: str, code: str, text: str
) -> None:
    program = (
        "def same(n: Int) -> Int: return n\n"
        "def shifted(n: Int) -> Int | None: return n + 1\n" + _program(order=(key,))
    )
    root = project(tmp_path, {"main.pietto": program})
    single = check(tmp_path, program)
    explicit = run("check", "--project", str(root), "--format", "json")
    assert _diagnostics(single) == _diagnostics(explicit) == [(code, text, 14, 17)]


def test_bad_named_and_selected_keys_preserve_source_order(tmp_path: Path) -> None:
    program = """shape Row:
    id: Int
source rows: Row = postgres.table("app.rows")
query q:
    from rows
    let w = window(order by missing + 1)
    let z = unknown + 1
    select:
        n = rank() window w
        r = row_number() window(order by other + 1)
"""
    root = project(tmp_path, {"main.pietto": program})
    single = check(tmp_path, program)
    explicit = run("check", "--project", str(root), "--format", "json")
    assert (
        _diagnostics(single)
        == _diagnostics(explicit)
        == [
            ("PIE-S2102", "Unknown field: missing", 6, 29),
            ("PIE-S2102", "Unknown field: unknown", 7, 13),
            ("PIE-S2102", "Unknown field: other", 10, 42),
        ]
    )


@pytest.mark.parametrize("kind", ("table", "query"))
def test_original_source_qualifier_does_not_cross_immediate_upstream(
    tmp_path: Path, kind: str
) -> None:
    result = check(
        tmp_path, _program(kind=kind, upstream=True, order=("rows.observed_at",))
    )
    assert _diagnostics(result) == [
        ("PIE-S2102", "Unknown field: rows.observed_at", 18, 17)
    ]


MIXED_AGGREGATE = (
    "PIE-S2312",
    "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
    13,
    27,
)


@pytest.mark.parametrize(
    ("clause", "after", "diagnostics"),
    (
        (
            "group",
            (),
            [
                (
                    "PIE-S2320",
                    "Grouped output without an aggregate is not supported yet",
                    9,
                    5,
                )
            ],
        ),
        ("", ("aggregate_value = count()",), [MIXED_AGGREGATE]),
        ("", ("aggregate_value = sum(id)",), [MIXED_AGGREGATE]),
        ("having", (), [("PIE-S2323", "`having` requires GROUP BY", 13, 5)]),
        ("let", (), []),
    ),
)
def test_group_aggregate_satisfying_and_let_relations_remain_unsupported(
    tmp_path: Path,
    clause: str,
    after: tuple[str, ...],
    diagnostics: list[tuple[str, str, int, int]],
) -> None:
    source = _program(clause=clause, after=after)
    if diagnostics:
        assert _diagnostics(check(tmp_path, source)) == diagnostics
    else:
        assert _accepted(tmp_path, source) == [
            ("rn", "Int", "non_null", (11, 9, 13, 29))
        ]


def test_multiple_windows_in_one_select_are_separate_occurrences(
    tmp_path: Path,
) -> None:
    source = _program(after=("rn_0 = row_number() window(order by observed_at)",))
    assert _accepted(tmp_path, source) == [
        ("rn", "Int", "non_null", (10, 9, 12, 29)),
        ("rn_0", "Int", "non_null", (13, 9, 13, 57)),
    ]


@pytest.mark.parametrize(
    ("where", "final_order", "limit"),
    (
        (True, False, False),
        (False, True, False),
        (False, False, True),
        (True, True, False),
        (True, True, True),
    ),
)
def test_where_final_order_and_limit_can_coexist_without_window_alias_use(
    tmp_path: Path, where: bool, final_order: bool, limit: bool
) -> None:
    source = _program(where=where, final_order=final_order, limit=limit)
    if limit and not final_order:
        # Two runs may keep other rows.
        refused = _diagnostics(check(tmp_path, source))
        assert [item[0] for item in refused] == ["PIE-S2389"]
        return
    line = 11 if where else 10
    assert _accepted(tmp_path, source) == [
        ("rn", "Int", "non_null", (line, 9, line + 2, 29))
    ]
