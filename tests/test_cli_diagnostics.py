from __future__ import annotations

from pathlib import Path

import pytest

import pietto.cli as cli
from pietto.errors import Diagnostic, Severity, SourceLocation


def test_parser_diagnostic_uses_stable_plain_text_format(
    capsys: pytest.CaptureFixture[str],
) -> None:
    diagnostic = _diagnostic(
        code="PIE-P1000",
        severity=Severity.ERROR,
        message="unexpected token",
        path="parser.pietto",
        line=3,
        column=7,
    )

    cli._render_diagnostics((diagnostic,), fallback_path=Path("fallback.pietto"))

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == "parser.pietto:3:7 PIE-P1000 error: unexpected token\n"


def test_semantic_diagnostic_uses_stable_plain_text_format(
    capsys: pytest.CaptureFixture[str],
) -> None:
    diagnostic = _diagnostic(
        code="PIE-S2002",
        severity=Severity.ERROR,
        message="Unknown type: Missing",
        path="semantic.pietto",
        line=5,
        column=12,
    )

    cli._render_diagnostics((diagnostic,), fallback_path=Path("fallback.pietto"))

    captured = capsys.readouterr()
    assert captured.out == ""
    assert (
        captured.err == "semantic.pietto:5:12 PIE-S2002 error: Unknown type: Missing\n"
    )


def test_diagnostic_without_path_uses_checked_file_path(
    capsys: pytest.CaptureFixture[str],
) -> None:
    diagnostic = _diagnostic(
        code="PIE-S2005",
        severity=Severity.WARNING,
        message="Implicit nullability",
        path=None,
        line=2,
        column=9,
    )

    cli._render_diagnostics((diagnostic,), fallback_path=Path("checked.pietto"))

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == (
        "checked.pietto:2:9 PIE-S2005 warning: Implicit nullability\n"
    )


def test_multiple_diagnostics_preserve_input_order(
    capsys: pytest.CaptureFixture[str],
) -> None:
    diagnostics = (
        _diagnostic(
            code="PIE-S2005",
            severity=Severity.WARNING,
            message="first",
            path="ordered.pietto",
            line=8,
            column=4,
        ),
        _diagnostic(
            code="PIE-S2002",
            severity=Severity.ERROR,
            message="second",
            path="ordered.pietto",
            line=2,
            column=1,
        ),
        _diagnostic(
            code="PIE-S2501",
            severity=Severity.ERROR,
            message="third",
            path="ordered.pietto",
            line=5,
            column=3,
        ),
    )

    cli._render_diagnostics(diagnostics, fallback_path=Path("fallback.pietto"))

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err.splitlines() == [
        "ordered.pietto:8:4 PIE-S2005 warning: first",
        "ordered.pietto:2:1 PIE-S2002 error: second",
        "ordered.pietto:5:3 PIE-S2501 error: third",
    ]


def test_warning_only_check_writes_diagnostic_to_stderr_and_succeeds(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "warning.pietto",
        'shape User:\n    email: Text\nsource raw = postgres.table("raw")\n',
    )

    assert cli.main(["check", str(path)]) == 0

    captured = capsys.readouterr()
    assert captured.out == f"OK: {path}\n"
    assert captured.err.startswith(f"{path}:3:1 PIE-S2303 warning:")


def test_multiple_check_diagnostics_remain_ordered_and_off_stdout(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "multiple.pietto",
        "shape User:\n    first: MissingOne\n    second: MissingTwo\n",
    )

    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    lines = captured.err.splitlines()
    assert [line.split()[1] for line in lines] == ["PIE-S2002", "PIE-S2002"]
    assert "Unknown type: MissingOne" in lines[0]
    assert "Unknown type: MissingTwo" in lines[1]


def test_a_single_file_reports_its_diagnostics_stage_by_stage(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    shape = 'shape S:\n    id: Int\n    paid: Bool\nsource s: S = postgres.table("s")\n'
    checked = _write(
        tmp_path,
        "checked.pietto",
        shape + "query q:\n    from s\n    select missing\n"
        "query r:\n    from s\n    where id > 1 -- 2\n    select id\n",
    )
    emitted = _write(
        tmp_path,
        "emitted.pietto",
        shape + "query q:\n    from s\n    group by id\n"
        "    select:\n        id\n        n = count(paid)\n",
    )

    def reported() -> list[tuple[str, int]]:
        lines = capsys.readouterr().err.splitlines()
        fields = [line.split() for line in lines]
        return [(code, int(where.rsplit(":", 2)[1])) for where, code, *_ in fields]

    # A parser warning comes before a semantic error on an earlier line, and
    # a semantic warning before a backend error on an earlier line.
    assert cli.main(["check", str(checked)]) == 1
    assert reported() == [("PIE-P1009", 10), ("PIE-S2102", 7)]
    assert cli.main(["emit-sql", "--dialect", "mysql", str(emitted)]) == 1
    assert reported() == [("PIE-S2388", 10), ("PIE-B1000", 5)]


def test_check_text_states_the_fix_of_a_retired_spelling_on_one_line(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "retired.pietto",
        "shape Flags:\n"
        "    id: Int\n"
        "    email: Text | None\n"
        'source flags: Flags = postgres.table("flags")\n'
        "query no_email:\n"
        "    from flags\n"
        "    where email is null\n"
        "    select id\n",
    )

    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == (
        f"{path}:7:20 PIE-P1000 error: This spelling is not accepted by the modern "
        "syntax. Write 'is None' or 'is not None'.\n"
    )


@pytest.mark.parametrize(
    ("operator", "suggestion"),
    [
        ("==", "Write 'is None'."),
        ("!=", "Write 'is not None'."),
    ],
)
def test_check_text_states_the_specific_null_equality_fix_on_one_line(
    operator: str,
    suggestion: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "retired_equality.pietto",
        "type T = Bool ensure value " + operator + " null\n",
    )

    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == (
        f"{path}:1:31 PIE-P1000 error: This spelling is not accepted by the modern "
        f"syntax. {suggestion}\n"
    )


def test_valid_check_keeps_stderr_empty(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "valid.pietto",
        "shape User:\n    email: Text\n",
    )

    assert cli.main(["check", str(path)]) == 0

    captured = capsys.readouterr()
    assert captured.out == f"OK: {path}\n"
    assert captured.err == ""


def test_usage_and_file_errors_keep_exit_code_two(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main(["check"]) == 2
    assert "the following arguments are required: path" in capsys.readouterr().err

    missing = tmp_path / "missing.pietto"
    assert cli.main(["check", str(missing)]) == 2
    captured = capsys.readouterr()
    assert captured.out == ""
    assert str(missing) in captured.err


def _diagnostic(
    *,
    code: str,
    severity: Severity,
    message: str,
    path: str | None,
    line: int,
    column: int,
) -> Diagnostic:
    return Diagnostic(
        code=code,
        severity=severity,
        message=message,
        location=SourceLocation(
            path=path,
            line=line,
            column=column,
        ),
    )


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path
