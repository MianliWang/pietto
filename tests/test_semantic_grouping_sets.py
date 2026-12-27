"""Subtotals (`rollup`, `cube`, `grouping sets`) and their flags `grouping` and `grouping_id`: how a
`schema_version = 1` project refuses them, and the names that a program keeps."""

from __future__ import annotations

from pathlib import Path

import pytest

from pietto.cli import main

SALES = """shape Sale:
    id: Int
    region: Text
    nation: Text | None
    amount: Int
    sale_key = unique(id)

source sales: Sale = postgres.table("sales")

"""
ONLY = (
    "available only in single files and EXPLICIT_MODULES projects (schema version 2)."
)
FORMS = f"Subtotals (`rollup`, `cube` and `grouping sets` in `group by`) are {ONLY}"
FLAGS = f"The flags of subtotals (`grouping` and `grouping_id`) are {ONLY}"


def _checked(
    mode: str, body: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> list[str]:
    """The lines `check` prints for the program, without the name of the file."""

    path = tmp_path / "main.pietto"
    path.write_text(SALES + body, encoding="utf-8")
    if mode != "file":
        version = 1 if mode == "flat" else 2
        config = f'schema_version = {version}\n\n[sources]\ninclude = ["*.pietto"]\n'
        (tmp_path / "pietto.toml").write_text(config, encoding="utf-8")
    status = main(
        ["check", str(path)]
        if mode == "file"
        else ["check", "--project", str(tmp_path)]
    )
    written = capsys.readouterr()
    lines = (written.out + written.err).splitlines()
    assert (status == 0) == any("OK: " in line for line in lines), lines
    return [] if status == 0 else [line.partition("main.pietto:")[2] for line in lines]


@pytest.mark.parametrize(
    "form",
    [
        "rollup(region, nation)",
        "cube(region)",
        "grouping sets((region, nation), (region), ())",
        "nation, rollup(region)",
    ],
)
def test_a_project_without_modules_refuses_a_form_at_its_place(
    form: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query = f"query q:\n    from sales\n    group by {form}\n    select n = count()\n"
    column = 14 + (len("nation, ") if form.startswith("nation") else 0)
    assert f"12:{column} PIE-S2319 error: {FORMS}" in _checked(
        "flat", query, tmp_path, capsys
    )
    assert _checked("project", query, tmp_path, capsys) == []


@pytest.mark.parametrize("call", ["grouping(region)", "grouping_id(region)"])
def test_a_project_without_modules_refuses_a_flag(
    call: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query = (
        "query q:\n    from sales\n    group by region\n"
        f"    select region, g = {call}, n = count()\n"
    )
    assert f"13:24 PIE-S2319 error: {FLAGS}" in _checked(
        "flat", query, tmp_path, capsys
    )
    # Without a set that lacks the key the flag is a constant.
    assert _checked("project", query, tmp_path, capsys) == []
    assert _checked("file", query, tmp_path, capsys) == []


@pytest.mark.parametrize("mode", ["file", "project"])
def test_a_check_takes_the_groups_of_several_sets(
    mode: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    rule = "check c:\n    from sales\n    group by rollup(region)\n    ensure count() > 0\n"
    assert _checked(mode, rule, tmp_path, capsys) == []


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize(
    ("call", "message"),
    [
        (
            "grouping(region, nation)",
            "PIE-S2104 error: Invalid arguments for function grouping: expected 1, got 2; write "
            "grouping_id(...) for the flags of several keys",
        ),
        (
            "grouping()",
            "PIE-S2104 error: Invalid arguments for function grouping: expected 1,",
        ),
        (
            "grouping_id()",
            "PIE-S2104 error: Invalid arguments for function grouping_id: expected at least 1,",
        ),
    ],
)
def test_a_flag_is_a_known_function_with_its_number_of_keys(
    mode: str,
    call: str,
    message: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    query = (
        "query q:\n    from sales\n    group by region, nation\n"
        f"    select region, g = {call}, n = count()\n"
    )
    found = _checked(mode, query, tmp_path, capsys)
    assert [line.startswith(f"13:24 {message}") for line in found] == [True]


@pytest.mark.parametrize("mode", ["file", "project"])
def test_an_unknown_key_of_a_flag_is_reported_alone(
    mode: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query = "query q:\n    from sales\n    select g = grouping_id(id, bogus)\n"
    found = _checked(mode, query, tmp_path, capsys)
    assert found == ["12:32 PIE-S2102 error: Unknown field: bogus"]


@pytest.mark.parametrize(
    ("key", "found"),
    [
        ("grouping(region)", "13:14 PIE-S2117"),
        ("id if grouping(region) else 0", "13:20 PIE-S2117"),
        ("grouping_id(region, nation)", "13:14 PIE-S2117"),
        ("grouping(region, nation)", "13:14 PIE-S2104"),
        ("grouping_id()", "13:14 PIE-S2104"),
        ("grouping(bogus)", "13:23 PIE-S2102"),
        ("grouping(lower(id))", "13:14 PIE-S2117"),
        ("sum(id) + grouping(region)", "13:24 PIE-S2117"),
    ],
)
def test_a_flag_in_an_ungrouped_order_by_is_refused_in_a_project_as_in_a_file(
    key: str, found: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query = f"query q:\n    from sales\n    select id, region\n    order by {key}, id\n"
    lines = _checked("project", query, tmp_path, capsys)
    assert lines == _checked("file", query, tmp_path, capsys)
    # An unknown name follows the refusal of the clause.
    assert len(lines) == 1 + ("PIE-S2102" in found)
    assert lines[-1].startswith(found)
    if "PIE-S2117" in found:
        assert "without a GROUP BY key" in lines[-1]


@pytest.mark.parametrize("mode", ["file", "project"])
def test_the_words_stay_names_of_a_program(
    mode: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    program = """grouping_id: Int = 3

def grouping(x: Text) -> Text: return lower(x)

def rollup(x: Int) -> Int: return x + 1

query cube:
    from sales
    let sets = nation
    where rollup(id) > grouping_id
    group by region, sets
    select rollup = grouping(region), sets, n = count()

query q:
    from cube
    group by rollup, sets
    select rollup, sets, n = sum(n)
"""
    assert _checked(mode, program, tmp_path, capsys) == []


def test_an_imported_def_takes_the_name_of_a_flag(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "text.pietto").write_text(
        "export def low\n\ndef low(x: Text) -> Text: return lower(x)\n",
        encoding="utf-8",
    )
    query = "query q:\n    from sales\n    select g = grouping(region)\n"
    (tmp_path / "main.pietto").write_text(
        'from "text.pietto" import def low as grouping\n\n' + SALES + query,
        encoding="utf-8",
    )
    config = 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
    (tmp_path / "pietto.toml").write_text(config, encoding="utf-8")
    assert main(["check", "--project", str(tmp_path)]) == 0, capsys.readouterr()
    # A file alone does not see the def, so the call is not the flag either.
    capsys.readouterr()
    assert main(["check", str(tmp_path / "main.pietto")]) == 1
    assert "PIE-S2103 error: Unknown function: grouping\n" in "".join(
        capsys.readouterr()
    )
    # Without the import the name is the flag's, as for any built-in function.
    [line] = _checked("project", query, tmp_path, capsys)
    assert line.startswith("12:16 PIE-S2117")
