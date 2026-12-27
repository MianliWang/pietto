from __future__ import annotations

from pathlib import Path
from typing import Any


import pytest

from _pietto_cli_public import check, run


def _program(
    *,
    kind: str = "query",
    call: str = "rank()",
    order: tuple[str, ...] = ("observed_at",),
    partition: tuple[str, ...] = (),
    direction: str | None = None,
    upstream: bool = False,
    before: tuple[str, ...] = (),
    after: tuple[str, ...] = (),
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
    if where:
        lines.append("    where id > 0")
    lines.append("    select:")
    lines.extend(f"        {value}" for value in before)
    lines.append(f"        ranking_value = {call} window(")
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
    if final_order:
        lines.extend(("    order by:", "        observed_at"))
    if limit:
        lines.append("    limit 10")
    return prefix + "\n".join(lines) + "\n"


def _checked(directory: Path, source: str) -> list[tuple[Any, ...]]:
    """`pietto check --format json`: code, message, line, column, end line and
    end column of each diagnostic (exit 1 with diagnostics, 0 without)."""
    result = check(directory, source)
    diagnostics = result.json["diagnostics"]
    assert result.code == (1 if diagnostics else 0)
    return [
        (
            item["code"],
            item["message"],
            *(
                item["location"][key]
                for key in ("line", "column", "end_line", "end_column")
            ),
        )
        for item in diagnostics
    ]


def _codes(directory: Path, source: str) -> list[str]:
    return [item[0] for item in _checked(directory, source)]


def _call_diagnostic(code: str, message: str, call: str) -> tuple[Any, ...]:
    """A diagnostic on the window call of the `ranking_value` line."""
    return (code, message, 10, 25, 10, 25 + len(call))


def _distribution_call(function_name: str, bucket_count: int = 4) -> str:
    if function_name == "ntile":
        return f"ntile({bucket_count})"
    return f"{function_name}()"


@pytest.mark.parametrize("case", (*range(9), 14))
def test_exact_distribution_identity_legality_case_namespace_and_later_functions(
    tmp_path: Path, case: int
) -> None:
    calls = {
        0: "percent_rank()",
        1: "cume_dist()",
        2: "ntile(4)",
        3: "Percent_rank()",
        4: "CUME_DIST()",
        5: "NTILE(4)",
        6: "pkg.percent_rank()",
        7: "pkg.cume_dist()",
        8: "pkg.ntile(4)",
        14: "percent_rank_extra()",
    }
    codes = _codes(tmp_path, _program(call=calls[case]))
    assert codes == ([] if case < 3 else ["PIE-S2103"])


@pytest.mark.parametrize("case", range(3))
def test_ntile_positive_integer_literal_is_accepted(tmp_path: Path, case: int) -> None:
    arguments = ("1", "4", "32")
    assert _codes(tmp_path, _program(call=f"ntile({arguments[case]})")) == []


@pytest.mark.parametrize("case", range(8))
def test_wrong_distribution_arity_uses_pie_s2104(tmp_path: Path, case: int) -> None:
    calls = (
        "percent_rank(id)",
        "percent_rank(1, 2)",
        "cume_dist(id)",
        "cume_dist(1, 2)",
        "ntile()",
        "ntile(1, 2)",
        "ntile(1, 2, 3)",
        "percent_rank(1, 2, 3)",
    )
    expected_name = calls[case].split("(", 1)[0]
    expected_count = calls[case].count(",") + (0 if calls[case].endswith("()") else 1)
    expected_arity = 1 if expected_name == "ntile" else 0
    message = (
        f"Invalid arguments for function {expected_name}: expected "
        f"{expected_arity}, got {expected_count}"
    )
    assert _checked(tmp_path, _program(call=calls[case])) == [
        _call_diagnostic("PIE-S2104", message, calls[case])
    ]


@pytest.mark.parametrize("case", range(12))
def test_invalid_ntile_argument_uses_pie_s2104(tmp_path: Path, case: int) -> None:
    arguments = (
        "0",
        "-1",
        "-9",
        "1.0",
        '"4"',
        "True",
        "False",
        "None",
        "id",
        "rows.id",
        "id + 1",
        "lower(label)",
    )
    call = f"ntile({arguments[case]})"
    message = (
        "Invalid arguments for function ntile: expected one positive integer literal"
    )
    assert _checked(tmp_path, _program(call=call)) == [
        _call_diagnostic("PIE-S2104", message, call)
    ]


@pytest.mark.parametrize("case", range(12))
def test_distribution_field_and_computed_partition_shapes(
    tmp_path: Path, case: int
) -> None:
    function_name = ("percent_rank", "cume_dist", "ntile")[case % 3]
    partitions = (
        ("id",),
        ("rows.id",),
        ("id + 1",),
        ("id", "label"),
    )
    source = _program(
        call=_distribution_call(function_name), partition=partitions[case // 3]
    )
    assert _codes(tmp_path, source) == []


@pytest.mark.parametrize("case", (*range(12), *range(15, 18)))
def test_distribution_order_cardinality_and_direction_remain_unsupported(
    tmp_path: Path, case: int
) -> None:
    function_name = ("percent_rank", "cume_dist", "ntile")[case % 3]
    scenario = case // 3
    order, direction = {
        0: ((), None),
        1: (("observed_at", "id"), None),
        2: (("observed_at",), "asc"),
        3: (("observed_at",), "desc"),
        5: (("1",), None),
    }[scenario]
    source = _program(
        call=_distribution_call(function_name),
        order=order,
        partition=("id",) if not order else (),
        direction=direction,
    )
    assert _codes(tmp_path, source) == ([] if scenario in {1, 2, 3} else ["PIE-S2103"])


@pytest.mark.parametrize("case", (0, 1, 2, *range(6, 18)))
def test_distribution_computed_order_fields_need_known_inputs(
    tmp_path: Path, case: int
) -> None:
    function_name = ("percent_rank", "cume_dist", "ntile")[case % 3]
    scenario = case // 3
    order = {
        0: "id + 1",
        2: "rows.missing",
        3: "wrong.observed_at",
        4: "rows.nested.observed_at",
        5: "lower(label)",
    }[scenario]
    expected = [] if scenario in {0, 5} else ["PIE-S2102"]
    source = _program(call=_distribution_call(function_name), order=(order,))
    assert _codes(tmp_path, source) == expected


@pytest.mark.parametrize("case", range(6))
def test_distribution_original_source_qualifier_does_not_cross_upstream(
    tmp_path: Path, case: int
) -> None:
    function_name = ("percent_rank", "cume_dist", "ntile")[case % 3]
    kind = "table" if case >= 3 else "query"
    source = _program(
        kind=kind,
        call=_distribution_call(function_name),
        upstream=True,
        order=("rows.observed_at",),
    )
    assert _codes(tmp_path, source) == ["PIE-S2102"]


@pytest.mark.parametrize("case", range(12))
def test_distribution_where_final_order_and_limit_coexist_without_alias_visibility(
    tmp_path: Path, case: int
) -> None:
    function_name = ("percent_rank", "cume_dist", "ntile")[case % 3]
    scenario = case // 3
    combinations = (
        (True, False, False),
        (False, True, False),
        (False, False, True),
        (True, True, True),
    )
    where, final_order, limit = combinations[scenario]
    source = _program(
        call=_distribution_call(function_name),
        where=where,
        final_order=final_order,
        limit=limit,
    )
    if limit and not final_order:
        # Two runs may keep other rows.
        assert _codes(tmp_path, source) == ["PIE-S2389"]
        return
    assert _codes(tmp_path, source) == []
    explained = run("explain", "main.pietto", "--format", "json", cwd=tmp_path)
    assert [
        [item["name"] for item in relation["projections"]]
        for relation in explained.json["metadata"]["relations"]
        if relation["name"] == "ranked"
    ] == [["ranking_value"]]


@pytest.mark.parametrize("case", (4, 4, 7, 7, 9, 12, 14, 14))
def test_distribution_diagnostic_code_message_location_and_order_are_exact(
    tmp_path: Path, case: int
) -> None:
    function_name = ("percent_rank", "cume_dist", "ntile")[case % 3]
    scenario = case // 3
    if scenario == 1:
        source = _program(call=f"{function_name}(1)")
        expected_code = "PIE-S2104"
        location_kind = "call"
    elif scenario == 2:
        source = _program(
            call=_distribution_call(function_name),
            order=("missing",),
        )
        expected_code = "PIE-S2102"
        location_kind = "order"
    else:
        source = _program(call=f"X{_distribution_call(function_name)}")
        expected_code = "PIE-S2103"
        location_kind = "call"
    ((code, _, *location),) = _checked(tmp_path, source)
    assert code == expected_code
    call = source.splitlines()[9].split(" = ", 1)[1].split(" window(", 1)[0]
    assert location == (
        [12, 17, 12, 24] if location_kind == "order" else [10, 25, 10, 25 + len(call)]
    )
