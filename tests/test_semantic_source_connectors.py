from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli

SHAPE = "shape UserRow:\n    id: UUID\n    email: Text\n"
# `source users: UserRow = ` puts every connector call at line 4, column 25.
CALL_COLUMN = 25
LEGACY_FLAT = 'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n'


@pytest.mark.parametrize(
    ("connector", "codes"),
    [
        ('postgres.table("public.users")', ()),
        ('mysql.table("app.users")', ()),
        ('postgres.table("")', ("PIE-S2306",)),
        ('postgres.table("   ")', ()),
        ('mysql.table("   ")', ("PIE-S2306",)),
        ('postgres.table(trim("users"))', ("PIE-S2306",)),
        ("postgres.table(123)", ("PIE-S2306",)),
        ('mysql.table("")', ("PIE-S2306",)),
        ('unknown.table("rows")', ("PIE-S2306",)),
        ("postgres.table()", ("PIE-S2306",)),
        ('postgres.table("users", "extra")', ("PIE-S2306",)),
        ("mysql.table()", ("PIE-S2306",)),
        ('mysql.table("users", "extra")', ("PIE-S2306",)),
        ('mysql.table(trim("users"))', ("PIE-S2306",)),
        ('mysql.Table("users")', ("PIE-S2306",)),
        ("42", ("PIE-S2306",)),
        ("postgres.table(missing)", ("PIE-S2102",)),
        ("mysql.table(missing)", ("PIE-S2102",)),
        ("unknown.table(missing)", ("PIE-S2102",)),
    ],
)
def test_completed_source_rules_preserve_single_file_diagnostics(
    tmp_path: Path, connector: str, codes: tuple[str, ...]
) -> None:
    text = SHAPE + f"source users: UserRow = {connector}\n"
    expected = _facts(_diagnostics(tmp_path, text))
    assert tuple(code for code, *_ in expected) == codes
    # The single-file table-string rule does not apply to projects.
    single_file_only = {
        'postgres.table("")',
        'postgres.table(trim("users"))',
        'mysql.table("   ")',
    }
    run = _project_run(tmp_path, text)
    project_expected = [] if connector in single_file_only else expected
    assert _facts(run.json["diagnostics"]) == project_expected
    assert run.json["ok"] is (not project_expected)
    assert all(d["severity"] == "error" for d in run.json["diagnostics"])


DUCKDB_ARGUMENTS = "Invalid source connector arguments for duckdb.arrow"
SQLITE_ARGUMENTS = "Invalid source connector arguments for sqlite.table"


@pytest.mark.parametrize(
    ("connector", "project_message"),
    [
        ('duckdb.arrow("orders")', None),
        ('duckdb.arrow(" Orders ")', None),
        ("duckdb.arrow()", DUCKDB_ARGUMENTS),
        ('duckdb.arrow("")', DUCKDB_ARGUMENTS),
        ("duckdb.arrow(1)", DUCKDB_ARGUMENTS),
        ('duckdb.arrow("orders", "extra")', DUCKDB_ARGUMENTS),
        ('duckdb.arrow(concat("a", "b"))', DUCKDB_ARGUMENTS),
        ('duckdb.Arrow("orders")', "Unknown source connector: duckdb.Arrow"),
        ('sqlite.table("orders")', None),
        ('sqlite.table(" Orders ")', None),
        ('sqlite.table("main.orders")', None),
        ("sqlite.table()", SQLITE_ARGUMENTS),
        ('sqlite.table("")', SQLITE_ARGUMENTS),
        ("sqlite.table(1)", SQLITE_ARGUMENTS),
        ('sqlite.table("orders", "extra")', SQLITE_ARGUMENTS),
        ('sqlite.table(concat("a", "b"))', SQLITE_ARGUMENTS),
        ('sqlite.Table("orders")', "Unknown source connector: sqlite.Table"),
    ],
)
def test_explicit_module_projects_check_duckdb_arrow_and_sqlite_table(
    tmp_path: Path, connector: str, project_message: str | None
) -> None:
    """AD78.03, PL.47: an explicit-module project knows both connectors, each
    taking one non-empty string literal; it takes the table from the emission
    contract, so a dotted `sqlite.table` string checks there."""
    text = SHAPE + f"source users: UserRow = {connector}\n"
    call = (4, CALL_COLUMN, CALL_COLUMN + len(connector))

    def located(diagnostics: list[dict[str, Any]]) -> list[tuple[str, str]]:
        # Each refusal is on the call, as for mysql.table.
        assert all(
            (
                d["location"]["line"],
                d["location"]["column"],
                d["location"]["end_column"],
            )
            == call
            for d in diagnostics
        )
        return [(d["code"], d["message"]) for d in diagnostics]

    run = _project_run(tmp_path, text)
    assert located(run.json["diagnostics"]) == (
        [] if project_message is None else [("PIE-S2306", project_message)]
    )
    assert run.json["ok"] is (project_message is None)
    # A LEGACY_FLAT project keeps the connector unknown, and so does a single
    # file, except `sqlite.table`, whose single-file rules are tested below.
    name = connector.split("(")[0]
    unknown = [("PIE-S2306", f"Unknown source connector: {name}")]
    found = [_project_run(tmp_path / "flat", text, LEGACY_FLAT).json["diagnostics"]]
    if name != "sqlite.table":
        found.append(_diagnostics(tmp_path, text))
    for diagnostics in found:
        assert located(diagnostics) == unknown


@pytest.mark.parametrize("argument", ["missing", "None", "a.b"])
def test_project_connectors_follow_the_mysql_table_rule_for_untyped_arguments(
    tmp_path: Path, argument: str
) -> None:
    def messages(connector: str) -> list[tuple[str, str]]:
        text = SHAPE + f"source users: UserRow = {connector}({argument})\n"
        run = _project_run(tmp_path / connector, text)
        return [(d["code"], d["message"]) for d in run.json["diagnostics"]]

    mysql = messages("mysql.table")
    assert messages("duckdb.arrow") == mysql
    assert messages("sqlite.table") == mysql
    if argument == "missing":
        assert mysql == [("PIE-S2102", "Unknown field: missing")]


def test_a_single_file_connector_stays_unknown_in_a_legacy_flat_project(
    tmp_path: Path,
) -> None:
    """D78.01, PL.47: `sqlite.table`, which a single file and an
    explicit-module project know, stays unknown in a LEGACY_FLAT project,
    whose connector set is its own."""
    text = SHAPE + 'source users: UserRow = sqlite.table("users")\n'

    assert _diagnostics(tmp_path, text) == []
    assert [
        (d["code"], d["message"])
        for d in _project_run(tmp_path, text, LEGACY_FLAT).json["diagnostics"]
    ] == [("PIE-S2306", "Unknown source connector: sqlite.table")]


def test_project_connector_diagnostics_follow_module_order(tmp_path: Path) -> None:
    files = {
        "a.pietto": SHAPE
        + 'source users: UserRow = mysql.table("")\nexport source users\n',
        "b.pietto": 'from "a.pietto" import source users as Public\n'
        "export source Public\n",
        "c.pietto": 'from "a.pietto" import source users as Again\n'
        + SHAPE
        + "source users: UserRow = postgres.table(missing)\n"
        + 'source second: UserRow = mysql.table("")\n',
        "main.pietto": 'from "b.pietto" import source Public as Imported\n',
    }
    root = cli.project(tmp_path, files)
    run = cli.run("check", "--project", root, "--format", "json")

    assert not run.json["ok"]
    assert [
        (d["code"], d["location"]["path"])
        for d in run.json["diagnostics"]
        if d["severity"] == "error"
    ] == [
        ("PIE-S2306", "a.pietto"),
        ("PIE-S2102", "c.pietto"),
        ("PIE-S2306", "c.pietto"),
    ]


def test_completed_preserves_prior_diagnostics(tmp_path: Path) -> None:
    run = _project_run(
        tmp_path,
        SHAPE
        + 'source users: UserRow = mysql.table("")\n'
        + "query broken:\n    from absent\n    select:\n        id\n",
    )
    diagnostics = run.json["diagnostics"]

    assert not run.json["ok"]
    assert len(diagnostics) > 1
    assert all(d["severity"] == "error" for d in diagnostics)
    assert diagnostics[-1]["code"] == "PIE-S2306"
    assert "PIE-S2306" not in [d["code"] for d in diagnostics[:-1]]


@pytest.mark.parametrize(
    "connector", ['postgres.table("public.users")', 'mysql.table("app.users")']
)
def test_table_connector_with_a_text_argument_passes(
    tmp_path: Path, connector: str
) -> None:
    assert (
        _diagnostics(tmp_path, SHAPE + f"source users: UserRow = {connector}\n") == []
    )


@pytest.mark.parametrize("connector_name", ["postgres.table", "mysql.table"])
@pytest.mark.parametrize("table_name", ["a.b.c", ".users", "app.", "a..b", "."])
def test_malformed_dotted_table_name_reports_pie_s2306_at_argument(
    tmp_path: Path, connector_name: str, table_name: str
) -> None:
    text = SHAPE + f'source users: UserRow = {connector_name}("{table_name}")\n'

    diagnostics = _diagnostics(tmp_path, text)

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        (
            "PIE-S2306",
            "error",
            f"Invalid source connector arguments for {connector_name}: "
            "expected <table> or <schema>.<table>",
        )
    ]
    assert diagnostics[0]["location"] == _argument_location(
        connector_name, f'"{table_name}"'
    )


@pytest.mark.parametrize(
    ("table_name", "refused"),
    [
        ("\U0001f600.users", True),
        ("app.users ", True),
        ("   ", True),
        ("app/users", True),
        ("app.a\\\\b", True),
        ("app.daily users", False),
        ("app.\uffff", False),
        # MySQL emission keeps its own PIE-B1000 for more than 64 characters,
        # also when another part of the same string would fail check.
        ("app." + "\U0001f600" * 65, False),
        ("x" * 65 + ".a/b", False),
    ],
)
def test_mysql_table_part_project_emission_refuses_reports_pie_s2306_at_string(
    tmp_path: Path, table_name: str, refused: bool
) -> None:
    text = SHAPE + 'source users: UserRow = {}("' + table_name + '")\n'

    diagnostics = _diagnostics(tmp_path, text.format("mysql.table"))

    assert _diagnostics(tmp_path, text.format("postgres.table")) == []
    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == (
        [
            (
                "PIE-S2306",
                "error",
                "Invalid source connector arguments for mysql.table: a table "
                "or database name must not end with a space or hold /, \\ or "
                "a character outside the Basic Multilingual Plane",
            )
        ]
        if refused
        else []
    )
    assert [d["location"] for d in diagnostics] == [
        _argument_location("mysql.table", f'"{table_name}"')
    ] * refused


def test_mysql_table_part_refusal_stops_postgres_emission_of_the_file(
    tmp_path: Path,
) -> None:
    # check knows no dialect: the file reads only postgres.table, yet an
    # unread mysql.table source with a refused part stops its emission.
    path = tmp_path / "mixed.pietto"
    path.write_text(
        SHAPE
        + 'source users: UserRow = postgres.table("app.users")\n'
        + 'source others: UserRow = mysql.table("app/users")\n'
        + "\ntable q:\n    from users\n    select:\n        email = email\n",
        encoding="utf-8",
    )

    run = cli.run("emit-sql", path, "--dialect", "postgres")
    assert run.code == 1
    assert run.out == b""
    assert run.err.decode() == (
        f"{path}:5:38 PIE-S2306 error: Invalid source connector arguments for "
        "mysql.table: a table or database name must not end with a space or "
        "hold /, \\ or a character outside the Basic Multilingual Plane\n"
    )


def test_project_mode_does_not_apply_the_single_file_table_name_rule(
    tmp_path: Path,
) -> None:
    text = (
        SHAPE
        + 'source users: UserRow = postgres.table("opaque.locator.not.sql")\n'
        + 'source others: UserRow = mysql.table(".others")\n'
    )
    run = _project_run(tmp_path, text)

    assert [d["code"] for d in _diagnostics(tmp_path, text)] == [
        "PIE-S2306",
        "PIE-S2306",
    ]
    assert run.json["ok"] and run.json["diagnostics"] == []


@pytest.mark.parametrize(
    ("connector", "name"),
    [
        ("postgres.table()", "postgres.table"),
        ('postgres.table("public.users", "extra")', "postgres.table"),
        ("postgres.table(123)", "postgres.table"),
        ("mysql.table()", "mysql.table"),
        ('mysql.table("users", "extra")', "mysql.table"),
        ("mysql.table(123)", "mysql.table"),
        ('mysql.table(trim("users"))', "mysql.table"),
        ('mysql.table("")', "mysql.table"),
    ],
)
def test_invalid_table_arguments_report_pie_s2306(
    tmp_path: Path, connector: str, name: str
) -> None:
    diagnostics = _diagnostics(
        tmp_path, SHAPE + f"source users: UserRow = {connector}\n"
    )

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        ("PIE-S2306", "error", f"Invalid source connector arguments for {name}")
    ]


@pytest.mark.parametrize(
    ("connector", "message"),
    [
        ('oracle.table("users")', "Unknown source connector: oracle.table"),
        ('mysql.Table("users")', "Unknown source connector: mysql.Table"),
        ("42", "Invalid source connector expression"),
    ],
    ids=["unknown", "exact-name", "non-call"],
)
def test_unknown_or_non_call_source_connector_reports_pie_s2306(
    tmp_path: Path, connector: str, message: str
) -> None:
    diagnostics = _diagnostics(
        tmp_path, SHAPE + f"source users: UserRow = {connector}\n"
    )

    assert [(d["code"], d["message"]) for d in diagnostics] == [("PIE-S2306", message)]


@pytest.mark.parametrize(
    ("argument", "message", "at_argument"),
    [
        ('"users"', None, False),
        ('"   "', None, False),
        ('"main.users"', f"{SQLITE_ARGUMENTS}: expected <table>", True),
        ('"a.b.c"', f"{SQLITE_ARGUMENTS}: expected <table>", True),
        ('""', f"{SQLITE_ARGUMENTS}: expected <table>", True),
        ("", SQLITE_ARGUMENTS, False),
        ('"users", "extra"', SQLITE_ARGUMENTS, False),
        ("1", SQLITE_ARGUMENTS, False),
        (
            "main.users",
            f'{SQLITE_ARGUMENTS}: expected a string literal "<table>"',
            True,
        ),
        ("None", f'{SQLITE_ARGUMENTS}: expected a string literal "<table>"', True),
        (
            'concat("a", "b")',
            f'{SQLITE_ARGUMENTS}: expected a string literal "<table>"',
            True,
        ),
    ],
)
def test_sqlite_table_names_one_bare_table_in_a_single_file(
    tmp_path: Path, argument: str, message: str | None, at_argument: bool
) -> None:
    """D78.01: a single file's `sqlite.table` names one bare table."""
    connector = f"sqlite.table({argument})"
    diagnostics = _diagnostics(
        tmp_path, SHAPE + f"source users: UserRow = {connector}\n"
    )

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == (
        [] if message is None else [("PIE-S2306", "error", message)]
    )
    expected = (
        _argument_location("sqlite.table", argument)
        if at_argument
        else _call_location(connector)
    )
    assert all(d["location"] == expected for d in diagnostics)


@pytest.mark.parametrize("connector_name", ["postgres.table", "mysql.table"])
@pytest.mark.parametrize(
    "argument",
    ["public.users", "a.b.c", "None", 'lower("USERS")', 'coalesce(None, "users")'],
)
def test_single_file_argument_that_is_not_a_string_literal_reports_s2306(
    tmp_path: Path, connector_name: str, argument: str
) -> None:
    text = SHAPE + f"source users: UserRow = {connector_name}({argument})\n"

    diagnostics = _diagnostics(tmp_path, text)

    if connector_name == "mysql.table" and argument.startswith(("lower", "coalesce")):
        # A Text expression keeps its existing whole-call mysql.table refusal.
        assert [(d["code"], d["location"]["column"]) for d in diagnostics] == [
            ("PIE-S2306", CALL_COLUMN)
        ]
        return
    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        (
            "PIE-S2306",
            "error",
            f"Invalid source connector arguments for {connector_name}: "
            'expected a string literal "<table>" or "<schema>.<table>"',
        )
    ]
    assert diagnostics[0]["location"] == _argument_location(connector_name, argument)
    # Project mode takes the physical relation from its emission contract.
    assert _project_run(tmp_path, text).json["diagnostics"] == []


@pytest.mark.parametrize("connector_name", ["postgres.table", "mysql.table"])
def test_unknown_argument_suppresses_connector_cascade(
    tmp_path: Path, connector_name: str
) -> None:
    text = SHAPE + f"source users: UserRow = {connector_name}(missing)\n"

    assert [d["code"] for d in _diagnostics(tmp_path, text)] == ["PIE-S2102"]


@pytest.mark.parametrize(
    ("connector", "message"),
    [
        ("k(x.y)", "Unknown source connector: k"),
        ("kafka.topic(x.y)", "Unknown source connector: kafka.topic"),
        ("kafka.topic(lower(x.y))", "Unknown source connector: kafka.topic"),
        ("kafka.topic(users.id)", "Unknown source connector: kafka.topic"),
        ("kafka.topic(None)", "Unknown source connector: kafka.topic"),
        (
            'postgres.table(x.y, "a")',
            "Invalid source connector arguments for postgres.table",
        ),
        ('mysql.table(x.y, "a")', "Invalid source connector arguments for mysql.table"),
        (
            "postgres.table(None, 1)",
            "Invalid source connector arguments for postgres.table",
        ),
    ],
)
def test_argument_of_unknown_type_without_an_error_keeps_the_call_error(
    tmp_path: Path, connector: str, message: str
) -> None:
    diagnostics = _diagnostics(
        tmp_path, SHAPE + f"source users: UserRow = {connector}\n"
    )

    assert [
        (d["code"], d["severity"], d["message"], d["location"]) for d in diagnostics
    ] == [("PIE-S2306", "error", message, _call_location(connector))]


def test_unknown_connector_with_a_dotted_argument_fails_unshaped_check(
    tmp_path: Path,
) -> None:
    diagnostics = _diagnostics(tmp_path, "source r = k(x.y)\n")

    assert [
        (
            d["code"],
            d["severity"],
            d["message"],
            d["location"]["line"],
            d["location"]["column"],
            d["location"]["end_column"],
        )
        for d in diagnostics
    ] == [
        (
            "PIE-S2303",
            "warning",
            "Source r has no bound shape; row schema is unknown",
            1,
            1,
            18,
        ),
        ("PIE-S2306", "error", "Unknown source connector: k", 1, 12, 18),
    ]


@pytest.mark.parametrize(
    ("mode", "expected"),
    [
        ("loose", []),
        ("checked", [("PIE-S2303", "warning")]),
        ("strict", [("PIE-S2303", "error")]),
    ],
)
def test_untyped_source_mode_policy_is_unchanged(
    tmp_path: Path, mode: str, expected: list[tuple[str, str]]
) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        'source users = postgres.table("public.users")\n',
        "--check-mode",
        mode,
    )

    assert [(d["code"], d["severity"]) for d in diagnostics] == expected


@pytest.mark.parametrize("connector_name", ["postgres.table", "mysql.table"])
def test_typed_source_schema_still_comes_from_declared_shape(
    tmp_path: Path, connector_name: str
) -> None:
    text = SHAPE + f'source users: UserRow = {connector_name}("public.users")\n'
    run = cli.run(
        "explain", cli.source(tmp_path, text).name, "--format", "json", cwd=tmp_path
    )

    assert run.code == 0
    (users,) = run.json["metadata"]["sources"]
    # Each field keeps the location of its declaration in the shape.
    assert [
        (field["name"], field["location"]["line"], field["location"]["column"])
        for field in users["schema"]["fields"]
    ] == [("id", 2, 5), ("email", 3, 5)]


def test_connector_diagnostic_uses_connector_expression_span(tmp_path: Path) -> None:
    text = SHAPE + "source users: UserRow = mysql.table(123)\n"
    name = cli.source(tmp_path, text, "source-connectors.pietto").name
    run = cli.run("check", name, "--format", "json", cwd=tmp_path)

    diagnostic = run.json["diagnostics"][0]
    assert diagnostic["code"] == "PIE-S2306"
    assert diagnostic["location"] == {
        **_call_location("mysql.table(123)"),
        "path": "source-connectors.pietto",
    }


def _diagnostics(tmp_path: Path, text: str, *options: str) -> list[dict[str, Any]]:
    return cli.check(tmp_path, text, *options).json["diagnostics"]


def _project_run(
    directory: Path, text: str, config: str = cli.PROJECT_CONFIG
) -> cli.Run:
    root = cli.project(directory, {"main.pietto": text}, config)
    return cli.run("check", "--project", root, "--format", "json")


def _facts(diagnostics: list[dict[str, Any]]) -> list[tuple[str, str, dict]]:
    return [(d["code"], d["message"], d["location"]) for d in diagnostics]


def _call_location(connector: str) -> dict[str, Any]:
    return {
        "path": "main.pietto",
        "line": 4,
        "column": CALL_COLUMN,
        "end_line": 4,
        "end_column": CALL_COLUMN + len(connector),
    }


def _argument_location(connector_name: str, argument: str) -> dict[str, Any]:
    column = CALL_COLUMN + len(connector_name) + 1
    return {
        "path": "main.pietto",
        "line": 4,
        "column": column,
        "end_line": 4,
        "end_column": column + len(argument),
    }


def test_completed_source_scan_rejects_missing_module_script(tmp_path: Path) -> None:
    from pietto._project.project_completed_semantics import (
        build_project_completed_semantic_result,
    )
    from _pietto_project_join import (
        _completed,
    )

    completed = _completed(
        tmp_path, SHAPE + 'source users: UserRow = postgres.table("users")\n'
    )
    module = completed.semantic_result.modules[0]
    parsed = module.parsed_input
    # Deliberately corrupt one retained root; restore it before the test exits.
    object.__setattr__(module, "parsed_input", None)
    try:
        with pytest.raises(ValueError, match="every module script"):
            build_project_completed_semantic_result(completed.semantic_result)
    finally:
        object.__setattr__(module, "parsed_input", parsed)
