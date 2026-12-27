from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace


import pytest

from _pietto_cli_public import check, run


SPEC_H3 = (
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
)
IDENTITIES = SPEC_H3

# These exact literal manifests are populated before the single write formatter.
# Formatting-neutral final identities are populated after the single formatter.


def _call(function_name: str, bucket_count: int = 4) -> str:
    return (
        f"ntile({bucket_count})" if function_name == "ntile" else f"{function_name}()"
    )


def _program(
    *,
    kind: str = "query",
    call: str = "rank()",
    partition: tuple[str, ...] = (),
    order: tuple[str, ...] = ("observed_at",),
    direction: str | None = None,
    upstream: bool = False,
    alias: str = "ranking_value",
    before: tuple[str, ...] = (),
    after: tuple[str, ...] = (),
    where: bool = False,
    final_order: str | None = None,
    limit: bool = False,
) -> str:
    prefix = (
        "shape Row:\n"
        "    id: Int\n"
        "    observed_at: Timestamp\n"
        "    label: Text | None\n"
        "    nullable_id: Int | None\n"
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
            "        nullable_id\n"
        )
        input_name = "intermediate"
    lines = [f"{kind} ranked:", f"    from {input_name}"]
    if where:
        lines.append("    where id > 0")
    lines.append("    select:")
    lines.extend(f"        {value}" for value in before)
    lines.append(f"        {alias} = {call} window(")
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
    if final_order is not None:
        lines.extend(("    order by:", f"        {final_order}"))
    if limit:
        lines.append("    limit 10")
    return prefix + "\n".join(lines) + "\n"


def _checked(directory: Path, source: str) -> list[SimpleNamespace]:
    """`pietto check --format json` diagnostics: code, message and location
    (exit 1 with diagnostics, 0 without)."""
    result = check(directory, source)
    diagnostics = result.json["diagnostics"]
    assert result.code == (1 if diagnostics else 0)
    return [
        SimpleNamespace(
            code=item["code"],
            message=item["message"],
            location=SimpleNamespace(**item["location"]),
        )
        for item in diagnostics
    ]


def _checked_unsupported(directory: Path, source: str, *, code: str) -> SimpleNamespace:
    """The one `pietto check` diagnostic of `source`, which has `code`."""
    (diagnostic,) = _checked(directory, source)
    assert diagnostic.code == code
    return diagnostic


def _location(diagnostic: SimpleNamespace) -> tuple[int, int, int, int]:
    location = diagnostic.location
    return (location.line, location.column, location.end_line, location.end_column)


def _value_location(source: str, value: str) -> tuple[int, int, int, int]:
    """Where `_program` wrote a partition or order value: one per line."""
    (line,) = (
        number
        for number, text in enumerate(source.splitlines(), 1)
        if text.startswith(" " * 16) and text.strip().rstrip(",)") == value
    )
    return (line, 17, line, 17 + len(value))


@pytest.mark.parametrize("case", range(18))
def test_partition_qualifier_visibility_stops_at_the_immediate_input(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    invalid = ("rows.id", "wrong.id", "intermediate.nested.id")[case // 6]
    source = _program(call=_call(function_name), partition=(invalid,), upstream=True)
    diagnostic = _checked_unsupported(tmp_path, source, code="PIE-S2102")
    assert diagnostic.message == f"Unknown field: {invalid}"
    assert _location(diagnostic) == _value_location(source, invalid)


@pytest.mark.parametrize("case", range(24))
def test_selected_let_aggregate_and_window_result_partition_names_fail_closed(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    unavailable_name = (
        "selected_alias",
        "local_value",
        "aggregate_value",
        "prior_window_value",
    )[case // 6]
    diagnostic = _checked_unsupported(
        tmp_path,
        _program(call=_call(function_name), partition=(unavailable_name,)),
        code="PIE-S2102",
    )
    assert diagnostic.message == f"Unknown field: {unavailable_name}"


@pytest.mark.parametrize("case", range(12))
def test_unknown_partition_fields_use_pie_s2102_without_cascade(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    unknown = "missing" if case < 6 else "rows.missing"
    source = _program(call=_call(function_name), partition=(unknown,))
    diagnostic = _checked_unsupported(tmp_path, source, code="PIE-S2102")
    assert diagnostic.message == f"Unknown field: {unknown}"
    assert _location(diagnostic) == _value_location(source, unknown)


@pytest.mark.parametrize("case", range(12))
def test_multi_key_partition_diagnostics_stop_at_first_source_error(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    partition = (
        ("missing_first", "missing_second"),
        ("id", "missing_second", "missing_third"),
    )[case // 6]
    diagnostic = _checked_unsupported(
        tmp_path,
        _program(call=_call(function_name), partition=partition),
        code="PIE-S2102",
    )
    expected = partition[0] if case < 6 else partition[1]
    assert diagnostic.message == f"Unknown field: {expected}"


@pytest.mark.parametrize("case", range(12))
def test_partition_diagnostics_precede_local_order_diagnostics(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    order = "missing_order" if case < 6 else "id + 1"
    diagnostic = _checked_unsupported(
        tmp_path,
        _program(
            call=_call(function_name),
            partition=("missing_partition",),
            order=(order,),
        ),
        code="PIE-S2102",
    )
    assert diagnostic.message == "Unknown field: missing_partition"


@pytest.mark.parametrize("case", range(18))
def test_zero_partition_identity_arity_and_ntile_diagnostic_order_is_unchanged(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    scenario = case // 6
    if scenario == 0:
        call = "ntile()" if function_name == "ntile" else f"{function_name}(id)"
        expected = "PIE-S2104"
    elif scenario == 1:
        call = f"wrong_{function_name}()"
        expected = "PIE-S2103"
    else:
        call = "ntile(0)" if function_name == "ntile" else f"{function_name}(1)"
        expected = "PIE-S2104"
    assert [item.code for item in _checked(tmp_path, _program(call=call))] == [expected]


@pytest.mark.parametrize("case", range(18))
def test_zero_multiple_and_directed_local_order_shapes_remain_unsupported(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    scenario = case // 6
    order = ((), ("observed_at", "id"), ("observed_at",))[scenario]
    direction = "asc" if scenario == 2 else None
    source = _program(
        call=_call(function_name),
        partition=("id",),
        order=order,
        direction=direction,
    )
    codes = [item.code for item in _checked(tmp_path, source)]
    assert codes == (["PIE-S2103"] if scenario == 0 else [])


@pytest.mark.parametrize("case", range(18))
def test_unknown_computed_and_invalid_qualified_local_order_fields_preserve_diagnostics(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    order = ("missing", "wrong.observed_at", "id + 1")[case // 6]
    expected = [] if case // 6 == 2 else ["PIE-S2102"]
    source = _program(call=_call(function_name), partition=("id",), order=(order,))
    assert [item.code for item in _checked(tmp_path, source)] == expected


@pytest.mark.parametrize("case", range(12))
def test_partitioned_windows_coexist_with_ordinary_where_final_order_and_limit(
    tmp_path: Path, case: int
) -> None:
    function_name = IDENTITIES[case % 6]
    full = case >= 6
    source = _program(
        call=_call(function_name),
        partition=("id", "label"),
        before=("id",),
        after=("label",),
        where=True,
        final_order="observed_at" if full else None,
        limit=full,
    )
    assert _checked(tmp_path, source) == []
    explained = run("explain", "main.pietto", "--format", "json", cwd=tmp_path)
    assert [
        [item["name"] for item in relation["projections"]]
        for relation in explained.json["metadata"]["relations"]
        if relation["name"] == "ranked"
    ] == [["id", "ranking_value", "label"]]


# Phase 53 Slice 13 reader migration.
