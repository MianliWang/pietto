from __future__ import annotations

from unittest.mock import ANY
from pathlib import Path

import pytest

from _pietto_cli_public import check


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase60-slice3-frame-validation-function-policy-v1.md"


_SIGNED64_MAX = 9223372036854775807


def _checked_window(
    directory: Path, call: str, *, frame: str = "", lets: str = ""
) -> list[str]:
    """`pietto check` diagnostics of one selected window call: code and message."""

    return [
        f"{code} {message}"
        for code, _, message, _, _ in _window_diagnostics(
            directory, call, frame=frame, lets=lets
        )
    ]


def _window_diagnostics(
    directory: Path, call: str, *, frame: str = "", lets: str = ""
) -> list[tuple[str, str, str, int, int]]:
    """`pietto check --format json` diagnostics of one selected window call:
    code, severity, message, line and column."""

    source = (
        "shape Row:\n    id: Int\n    value: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n"
        + (
            "\n"
            + "".join(f"    let {binding.strip()}\n" for binding in lets.splitlines())
            if lets
            else ""
        )
        + f"    select:\n        result = {call} window(\n"
        "            order by\n                id"
        + (f"\n            {frame}" if frame else "")
        + ")\n"
    )
    return [
        (
            item["code"],
            item["severity"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in check(directory, source).json["diagnostics"]
    ]


def _located_window_diagnostics(
    directory: Path, call: str, *, frame: str = "", lets: str = ""
) -> list[tuple[str, str, int, int]]:
    """Code, message, line and column of each `_window_diagnostics` diagnostic."""

    return [
        (code, message, line, column)
        for code, _, message, line, column in _window_diagnostics(
            directory, call, frame=frame, lets=lets
        )
    ]


@pytest.mark.parametrize("unit", ("rows", "groups", "range"))
@pytest.mark.parametrize(
    ("offset", "lets", "accepted"),
    (
        ("0", "", True),
        (str(_SIGNED64_MAX), "", True),
        ("n", "n = 2", True),
        ("n", f"n = {_SIGNED64_MAX}", True),
        ('"x"', "", False),
        ("-1", "", False),
        ("1.5", "", False),
        ("None", "", False),
        ("id", "", False),
        ("(1 + 1)", "", False),
        (str(_SIGNED64_MAX + 1), "", False),
        ("n", "n = -1", False),
        ("n", "n = 1 + 1", False),
    ),
)
def test_single_file_check_judges_frame_offsets_after_let_inlining(
    tmp_path: Path,
    unit: str,
    offset: str,
    lets: str,
    accepted: bool,
) -> None:
    # Before: check passed a bad offset that only emission refused, and a
    # let-bound `n = 2` offset was refused although emission inlines it; a
    # RANGE offset was not checked at all.
    diagnostics = _window_diagnostics(
        tmp_path,
        "first_value(value)",
        frame=f"{unit} between {offset} preceding and current row",
        lets=lets,
    )

    warning = (
        "Single-file SQL emission is unavailable because this RANGE window "
        "frame has an offset; this warning does not change check's exit "
        "status, but emit-sql will refuse this relation."
    )
    location_line = 10 if lets else 8
    message = (
        "Invalid window frame for function first_value: "
        f"{unit.upper()} offsets must be nonnegative integer literals up to "
        f"{_SIGNED64_MAX}"
    )
    expected: list[tuple[object, ...]] = (
        [("PIE-S2385", "warning", warning, location_line, 18)]
        if accepted and unit == "range"
        else []
        if accepted
        else [("PIE-S2104", "error", message, location_line, 18)]
    )
    assert diagnostics == expected


@pytest.mark.parametrize(
    ("lets", "offset", "expected"),
    (
        ("a = a + 1", "a", [("PIE-S2330", "Let binding cannot reference itself: a")]),
        (
            "a = b\n        b = a",
            "a",
            [("PIE-S2330", "Let binding cannot reference a later binding: b")],
        ),
        (
            'k = "x" + 1',
            "k",
            [
                (
                    "PIE-S2105",
                    ANY,
                )
            ],
        ),
        ("k = zz", "k", [("PIE-S2102", "Unknown field: zz")]),
        ("j = zz\n        k = j + 1", "k", [("PIE-S2102", "Unknown field: zz")]),
    ),
)
def test_frame_offset_reading_a_let_with_its_own_error_reports_only_that_error(
    tmp_path: Path,
    lets: str,
    offset: str,
    expected: list[tuple[str, str]],
) -> None:
    # Before: each case also reported PIE-S2104 at the window call.
    diagnostics = _located_window_diagnostics(
        tmp_path,
        "first_value(value)",
        frame=f"rows between {offset} preceding and current row",
        lets=lets,
    )

    assert diagnostics == [(code, message, 8, 13) for code, message in expected]


def test_field_frame_offset_named_like_a_refused_let_is_still_refused(
    tmp_path: Path,
) -> None:
    # Before: the refused `value` let hid the PIE-S2104 of the `value` field.
    diagnostics = _located_window_diagnostics(
        tmp_path,
        "first_value(value)",
        frame="rows between value preceding and current row",
        lets="value = 1",
    )

    assert diagnostics == [
        ("PIE-S2329", "Let binding cannot shadow input field: value", 8, 5),
        (
            "PIE-S2104",
            "Invalid window frame for function first_value: ROWS offsets must be "
            f"nonnegative integer literals up to {_SIGNED64_MAX}",
            10,
            18,
        ),
    ]


@pytest.mark.parametrize(
    "call",
    ("ntile({n})", "lag(value, {n})", "lead(value, {n})", "nth_value(value, {n})"),
)
def test_window_count_literal_above_signed64_is_refused_at_check(
    tmp_path: Path, call: str
) -> None:
    name = call.split("(", 1)[0]

    # PostgreSQL takes a 32-bit count; check warns of it (PIE-S2385).
    assert _checked_window(tmp_path, call.format(n=_SIGNED64_MAX)) == [
        "PIE-S2385 Single-file SQL emission is unavailable because this "
        f"{name} integer argument is outside PostgreSQL's 32-bit integer range; "
        "this warning does not change check's exit status, but emit-sql will "
        "refuse this relation."
    ]
    assert _checked_window(tmp_path, call.format(n=_SIGNED64_MAX + 1)) == [
        f"PIE-S2104 Invalid arguments for function {name}: integer literal must "
        f"not exceed {_SIGNED64_MAX}"
    ]


def test_spec_freezes_scope_reader_closure_lifecycle_and_subject() -> None:
    document = " ".join(SPEC.read_text(encoding="utf-8").split())
    for evidence in (
        "Authored -> Resolved -> Validated",
        "STRUCTURALLY_INVALID",
        "GUARANTEED_NONEMPTY",
        "POSSIBLY_EMPTY",
        "ALWAYS_EMPTY",
        "WindowFunctionIdentity",
        "no source-name switch",
        "Existing aggregate-before-window behavior remains valid",
        "A2/M8/D0",
        "Slice 4 is neither implemented nor authorized",
        "Add Phase 60 frame validation and policy",
    ):
        assert evidence in document
