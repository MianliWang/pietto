from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path
from typing import cast

import pytest

import _pietto_cli_public as public
from _pietto_project_check import _check
import pietto.cli as cli
from pietto.parser_api import parse_source

_SOURCE_LIMIT = 1_048_576
_TOKEN_LIMIT = 200_000
_CHECK_KEYS = {
    "schema_version",
    "command",
    "ok",
    "path",
    "diagnostics",
    "cli_errors",
}


def test_parse_source_accepts_exact_utf8_byte_budget() -> None:
    source = "#" + "a" * (_SOURCE_LIMIT - 2) + "\n"

    assert parse_source(source).diagnostics == ()


def test_parse_source_rejects_utf8_bytes_over_budget() -> None:
    source = "#" + "雪" * (_SOURCE_LIMIT // 3 + 1)

    result = parse_source(source, path="oversized-unicode.pietto")
    assert len(source) < _SOURCE_LIMIT
    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-P1006"
    assert diagnostic.severity.value == "error"
    assert diagnostic.location.path == "oversized-unicode.pietto"
    assert (diagnostic.location.line, diagnostic.location.column) == (1, 1)


# A parse asks for a stack of 512 MiB, and a limit of the address space counts it whole. So
# the stack is smaller there, and most of the room is left for the heap. With less room than
# 512 MiB the parse runs on the stack of its caller.
@pytest.mark.skipif(sys.platform != "linux", reason="Linux enforces RLIMIT_AS")
@pytest.mark.parametrize(
    ("items", "terms", "room"),
    [
        *((2000, 0, room) for room in (64, 560, 1130, 1600)),
        # More than the 8 MiB of the caller's stack.
        *((1, 8000, room) for room in (560, 740, 1130)),
        # About 390 MiB of heap.
        (24000, 0, 780),
    ],
)
def test_a_large_source_parses_in_a_limited_address_space(
    items: int, terms: int, room: int
) -> None:
    call = f"""
item = "        x{{}} = a + b * 2" + " + a" * {terms} + "\\n"
items = "".join(item.format(n) for n in range({items}))
print(parse_source("query q:\\n    from r\\n    select:\\n" + items).diagnostics)
"""
    child = subprocess.run(
        [sys.executable, "-I", "-c", public.in_room(room, call)],
        capture_output=True,
        check=False,
        text=True,
    )
    assert (child.returncode, child.stdout, child.stderr) == (0, "()\n", "")


def test_token_budget_stops_at_first_excess_non_eof_token() -> None:
    result = parse_source(
        "+" * (_TOKEN_LIMIT + 1),
        path="too-many-tokens.pietto",
    )
    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-P1007"
    assert diagnostic.severity.value == "error"
    assert diagnostic.location.path == "too-many-tokens.pietto"
    assert (diagnostic.location.line, diagnostic.location.column) == (
        1,
        _TOKEN_LIMIT + 1,
    )


_BLANK_LINES = 1_000
_ROWS = 'shape R:\n    a: Int\nsource r: R = postgres.table("r")\n'
_QUERY = _ROWS + "query q:\n    from r\n"
_HEADER = (
    "This spelling is not accepted by the modern syntax. "
    "Delete the header line `pietto 1`; it has no effect."
)
_UNKNOWN_FOO = "Unexpected 'foo'; expected a declaration, end of file or end of line."


@pytest.mark.parametrize(
    ("before", "after", "expected"),
    [
        ("", "type A = Int\n", []),
        ("", "pietto 1\ntype A = Int\n", [("PIE-P1000", _BLANK_LINES + 1, 1, _HEADER)]),
        ("", "foo\n", [("PIE-P1000", _BLANK_LINES + 1, 1, _UNKNOWN_FOO)]),
        (
            _ROWS + "relationship rel(a: R, b: R):\n",
            "    a.a == b.a\n",
            [],
        ),
        (
            _QUERY + "    let x = r\n    inner join x on x.a == r.a\n",
            "    select a\n",
            [],
        ),
        (
            _QUERY,
            "    let w = window(partition by a order by a)\n    select a\n",
            [],
        ),
        (_ROWS + "table t:\n    from r\n", "    select a\n", []),
        (_QUERY + "    select a\n", "    order by a\n    limit 1\n", []),
        (
            _ROWS + "query q:\n    let l:\n        capture c\n",
            "        from r\n        select a\n    from l\n    select a\n",
            [],
        ),
    ],
    ids=[
        "script",
        "header",
        "error",
        "relationship",
        "join",
        "window",
        "table",
        "query",
        "let",
    ],
)
@pytest.mark.parametrize("line", ["\n", "# note\n"], ids=["blank", "comment"])
def test_blank_and_comment_lines_keep_parser_diagnostics(
    before: str,
    after: str,
    expected: list[tuple[str, int, int, str]],
    line: str,
) -> None:
    # The parser's work over these lines is bounded in pietto-syntax's tests/recovery.rs.
    result = parse_source(before + line * _BLANK_LINES + after)

    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == expected


def test_check_text_source_budget_is_diagnostic_without_traceback(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_oversized_source(tmp_path)

    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-P1006 error:" in captured.err
    assert "Traceback" not in captured.err


def test_check_json_source_budget_preserves_v1_schema(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_oversized_source(tmp_path)

    assert cli.main(["check", str(path), "--format=json"]) == 1

    result = _read_json_document(capsys)
    assert set(result) == _CHECK_KEYS
    assert result["schema_version"] == 1
    assert result["command"] == "check"
    assert result["ok"] is False
    assert result["cli_errors"] == []
    diagnostic = cast(list[dict[str, object]], result["diagnostics"])[0]
    assert diagnostic["code"] == "PIE-P1006"
    assert diagnostic["severity"] == "error"


def test_emit_sql_output_source_budget_preserves_existing_file(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write_oversized_source(tmp_path)
    output = tmp_path / "out.sql"
    output.write_bytes(b"original SQL\n")

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--output",
                str(output),
            ]
        )
        == 1
    )

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-P1006 error:" in captured.err
    assert output.read_bytes() == b"original SQL\n"


def _write_oversized_source(tmp_path: Path) -> Path:
    path = tmp_path / "oversized.pietto"
    path.write_bytes(b"#" + b"a" * _SOURCE_LIMIT)
    return path


def _read_json_document(
    capsys: pytest.CaptureFixture[str],
) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.endswith("\n")
    assert not captured.out.endswith("\n\n")
    assert "Traceback" not in captured.out
    return cast(dict[str, object], json.loads(captured.out))


def _nested_chains(levels: int) -> str:
    chain = "a"
    for _ in range(levels):
        chain = f"(1 if 0 < {chain} < 9 else 2)"
    return f"{_ROWS}query q:\n    from r\n    select v = {chain}\n"


def test_nested_comparison_chains_stop_before_their_copies_fill_the_memory() -> None:
    """A chain writes its inner operand twice, so 18 levels, 443 bytes, took 7 GB."""
    assert parse_source(_nested_chains(12)).diagnostics == ()
    [diagnostic] = parse_source(_nested_chains(16)).diagnostics
    assert (diagnostic.code, diagnostic.location.line) == ("PIE-P1000", 6)
    assert diagnostic.message == (
        "Nested comparison chains write their inner operands again as more than "
        "200000 expressions, the most in one file or project; compute an inner "
        "operand in an earlier table."
    )


def test_the_nested_chains_of_a_project_share_one_count(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Forty files of 13 levels, 20 KB, took 1.8 GB to check and aborted `emit-sql`. The
    chain of `e.pietto` holds no other chain and does not count."""
    files = {f"{name}.pietto": _nested_chains(13) for name in "abcd"}
    files |= {"e.pietto": _nested_chains(1), "f.pietto": _nested_chains(2)}
    found = _check(tmp_path, capsys, files)
    assert [(code, path, line) for code, path, line, _, _ in found] == [
        ("PIE-P1000", "d.pietto", 6),
        ("PIE-P1000", "f.pietto", 6),
    ]
    assert all("the most in one file or project" in item[4] for item in found)
