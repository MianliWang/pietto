from __future__ import annotations

from pathlib import Path

import pytest

import pietto.cli as cli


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


def test_the_errors_of_names_come_in_source_order(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The second `let` is found before the relation that the first one tests."""
    path = _write(
        tmp_path,
        "names.pietto",
        "shape S:\n    id: Int\n"
        'source s: S = postgres.table("s")\n'
        'source b: S = postgres.table("b1")\n'
        'source b: S = postgres.table("b2")\n'
        "query q:\n    from s\n    let some = any(True for x in b)\n"
        "    let z = 1\n    let z = 2\n    select id\n",
    )

    assert cli.main(["check", str(path)]) == 1

    lines = capsys.readouterr().err.splitlines()
    assert [line.split(" error: ")[1] for line in lines] == [
        "Ambiguous ANY input: b",
        "Duplicate query local name: z",
    ]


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


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path
