from __future__ import annotations

import json
from pathlib import Path

import pietto.cli as cli

from _pietto_semantic_public import Checked, checked

TEMPORAL_CANDIDATES = ("DateTime", "Time", "Interval")


def test_datetime_is_not_silently_treated_as_timestamp() -> None:
    result = checked(_source("DateTime", "value"))

    # Both declarations stay unknown types; none is read as Timestamp.
    assert _errors(result) == [
        ("PIE-S2002", "Unknown type: DateTime", 2),
        ("PIE-S2002", "Unknown type: DateTime", 3),
    ]


def test_candidate_field_declarations_emit_pie_s2002() -> None:
    for type_name in TEMPORAL_CANDIDATES:
        result = checked(_source(type_name, "value"))

        assert _errors(result) == [
            ("PIE-S2002", f"Unknown type: {type_name}", 2),
            ("PIE-S2002", f"Unknown type: {type_name}", 3),
        ]


def test_candidate_usage_surfaces_remain_semantic_fail_closed() -> None:
    cases = (
        "value",
        "v = value",
        "same = value == other",
        "before = value < other",
        "c = count(value)",
        "c = count_distinct(value)",
        "c = min(value)",
        "c = max(value)",
        "c = sum(value)",
        "c = avg(value)",
    )

    for type_name in TEMPORAL_CANDIDATES:
        for projection in cases:
            result = checked(_source(type_name, projection))

            assert "PIE-S2002" in _error_codes(result)


def test_order_group_and_satisfying_surfaces_remain_semantic_fail_closed() -> None:
    for type_name in TEMPORAL_CANDIDATES:
        for source in (
            _source_with_order_by(type_name),
            _source_with_group_by(type_name),
            _source_with_satisfying(type_name),
        ):
            result = checked(source)

            assert "PIE-S2002" in _error_codes(result)


def test_cli_json_paths_stop_before_temporal_output_expansion(
    tmp_path: Path,
    capsys,
) -> None:
    for command in ("check", "emit-sql", "explain"):
        path = tmp_path / f"{command}-datetime.pietto"
        path.write_text(_source("DateTime", "value"), encoding="utf-8")

        if command == "check":
            argv = ["check", str(path), "--format", "json"]
        elif command == "emit-sql":
            argv = [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        else:
            argv = ["explain", str(path), "--format", "json"]

        assert cli.main(argv) == 1
        output = capsys.readouterr().out
        document = json.loads(output)
        serialized = json.dumps(document, sort_keys=True)

        assert "PIE-S2002" in serialized
        assert "DateTime" in serialized
        assert '"artifacts": []' in serialized or command != "emit-sql"
        for forbidden in (
            "timezone",
            "time_zone",
            "timestamp_precision",
            "duration",
            "interval_units",
            "temporal_native",
            "native_temporal",
        ):
            assert forbidden not in serialized.lower(), forbidden


def _source(type_name: str, projection: str) -> str:
    return (
        "shape TemporalBoundary:\n"
        f"    value: {type_name}\n"
        f"    other: {type_name} | None\n"
        "    amount: Int\n"
        'source events: TemporalBoundary = postgres.table("events")\n'
        "table projected:\n"
        "    from events\n"
        "    select:\n"
        f"        {projection}\n"
    )


def _source_with_order_by(type_name: str) -> str:
    return (
        "shape TemporalBoundary:\n"
        f"    value: {type_name}\n"
        'source events: TemporalBoundary = postgres.table("events")\n'
        "table projected:\n"
        "    from events\n"
        "    select:\n"
        "        value\n"
        "    order by:\n"
        "        value\n"
    )


def _source_with_group_by(type_name: str) -> str:
    return (
        "shape TemporalBoundary:\n"
        f"    value: {type_name}\n"
        'source events: TemporalBoundary = postgres.table("events")\n'
        "table projected:\n"
        "    from events\n"
        "    group by:\n"
        "        value\n"
        "    select:\n"
        "        value\n"
        "        c = count()\n"
    )


def _source_with_satisfying(type_name: str) -> str:
    return (
        "shape TemporalBoundary:\n"
        f"    value: {type_name}\n"
        'source events: TemporalBoundary = postgres.table("events")\n'
        "table projected:\n"
        "    from events\n"
        "    group by:\n"
        "        value\n"
        "    select:\n"
        "        value\n"
        "        c = count()\n"
        "    having:\n"
        "        value == value\n"
    )


def _errors(result: Checked) -> list[tuple[str, str, int]]:
    return [
        (diagnostic.code, diagnostic.message, diagnostic.location.line)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _error_codes(result: Checked) -> list[str]:
    return [
        diagnostic.code
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]
