from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli_public
from _pietto_project_package import _TreePackage, _write_package_tree
import pietto.cli as cli


SOURCE = b"shape Row:\n    id: Int\n"


def test_explain_parser_enforces_file_xor_project_and_exact_formats(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = tmp_path / "input.pietto"
    source.write_text("shape Row:\n    id: Int\n", encoding="utf-8")
    assert cli.main(["explain"]) == 2
    missing = capsys.readouterr()
    assert missing.out == ""
    assert "the following arguments are required: path" in missing.err

    assert cli.main(["explain", str(source), "--project", str(tmp_path)]) == 2
    both = capsys.readouterr()
    assert both.out == ""
    assert "path and --project are mutually exclusive" in both.err

    assert cli.main(["explain", "--project", str(tmp_path), "--format", "yaml"]) == 2
    invalid = capsys.readouterr()
    assert invalid.out == ""
    assert "invalid choice" in invalid.err

    assert cli.main(["explain", "--help"]) == 0
    help_output = capsys.readouterr()
    assert "usage: pietto explain" in help_output.out
    assert "--project PROJECT" in help_output.out
    assert "--format {text,json,openlineage}" in help_output.out
    assert "--lineage" in help_output.out and "--uses SOURCE.FIELD" in help_output.out
    assert help_output.err == ""

    assert "--emission-contract FILE" in help_output.out

    # The lineage options need --lineage; --module and --emission-contract need --project.
    for argv, message in (
        (["--format", "openlineage"], "need --lineage"),
        (["--uses", "items.id"], "need --lineage"),
        (["--emission-contract", "contract.json"], "need --lineage"),
        (["--lineage", "--module", "a.pietto"], "--module needs --project"),
        (
            ["--lineage", "--emission-contract", "contract.json"],
            "--emission-contract needs --project",
        ),
        (
            ["--lineage", "--uses", "items.id", "--format", "openlineage"],
            "--uses and --format openlineage are mutually exclusive",
        ),
    ):
        assert cli.main(["explain", str(source), *argv]) == 2
        refused = capsys.readouterr()
        assert refused.out == ""
        assert refused.err.startswith("usage: pietto explain")
        assert message in refused.err

    assert cli.main(["explain", str(source)]) == 0
    file_mode = capsys.readouterr()
    assert file_mode.err == ""
    assert file_mode.out.startswith("Semantic Metadata Artifact v1\n")


_SCHEMA2_CONFIG = 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
_SCHEMA2_SOURCE = """\
enum Status:
    open
    closed
shape Order:
    id: Int
    customer_id: Int
    note: Text | None
    status: Status
    id_key = unique(id)
source orders: Order = postgres.table("orders")

query flat:
    from orders
    where id > 100 -- 50
    select:
        id
        note
        status

query grouped:
    let recent:
        from orders
        select:
            id
            note
        order by id
    from orders
    select:
        customer_id
        recent_orders = collect recent
"""


def _schema2_project(tmp_path: Path, source: str = _SCHEMA2_SOURCE) -> Path:
    root = tmp_path / "schema2"
    root.mkdir()
    (root / "pietto.toml").write_text(_SCHEMA2_CONFIG, encoding="utf-8")
    (root / "main.pietto").write_text(source, encoding="utf-8")
    return root


def _diagnostic_lines(document: dict[str, Any]) -> str:
    return "".join(
        f"{item['location']['path']}:{item['location']['line']}:"
        f"{item['location']['column']} {item['code']} {item['severity']}:"
        f" {item['message']}\n"
        for item in document["diagnostics"]
    )


def _error_lines(document: dict[str, Any]) -> str:
    return "".join(
        f"project error: {error['kind']}: {error['message']}"
        + ("" if error["path"] is None else f" (path: {error['path']})")
        + "\n"
        for error in document["cli_errors"]
    )


def test_project_default_and_explicit_text_are_identical(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _schema2_project(tmp_path)
    assert cli.main(["explain", "--project", str(root)]) == 0
    default = capsys.readouterr()
    assert default.out.startswith("main.pietto query flat\n")
    assert cli.main(["explain", "--project", str(root), "--format", "text"]) == 0
    assert capsys.readouterr() == default


def test_project_json_success_is_one_compact_document_line(
    tmp_path: Path,
    capsysbinary: pytest.CaptureFixture[bytes],
) -> None:
    root = _schema2_project(tmp_path)
    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 0
    captured = capsysbinary.readouterr()
    assert captured.err == b""
    assert captured.out.endswith(b"\n") and not captured.out.endswith(b"\n\n")
    assert captured.out.count(b"\n") == 1
    assert not captured.out.startswith(b"\xef\xbb\xbf")
    document = json.loads(captured.out)
    assert tuple(document) == ("cli_errors", "diagnostics", "format", "ok", "relations")
    assert (document["format"], document["ok"]) == (
        "pietto.project-relation-columns.v1",
        True,
    )


@pytest.mark.parametrize(
    "arguments",
    [
        ["--proj", "{root}", "--form", "json"],
        ["--p={root}", "--fo=json"],
    ],
)
def test_project_explain_accepts_argparse_abbreviations_with_json(
    arguments: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _schema2_project(tmp_path)

    assert cli.main(["explain", *(item.format(root=root) for item in arguments)]) == 0

    document = json.loads(capsys.readouterr().out)
    assert (document["format"], document["ok"]) == (
        "pietto.project-relation-columns.v1",
        True,
    )


def test_schema2_project_writes_relation_columns_in_json_and_text(
    tmp_path: Path,
    capsysbinary: pytest.CaptureFixture[bytes],
) -> None:
    root = _schema2_project(tmp_path)

    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 0
    json_output = capsysbinary.readouterr()
    assert json_output.err == b""
    document = json.loads(json_output.out)
    assert (document["format"], document["ok"]) == (
        "pietto.project-relation-columns.v1",
        True,
    )
    # Warnings are kept: `--` is two minus signs (PIE-P1009).
    assert [item["code"] for item in document["diagnostics"]] == ["PIE-P1009"]

    assert cli.main(["explain", "--project", str(root)]) == 0
    text_output = capsysbinary.readouterr()
    assert text_output.out == (
        b"main.pietto query flat\n"
        b"  id: Int kind=builtin nullability=non_null\n"
        b"  note: Text kind=builtin nullability=nullable\n"
        b"  status: Status kind=enum module=main.pietto nullability=non_null\n"
        b"main.pietto query grouped\n"
        b"  customer_id: Int kind=builtin nullability=non_null\n"
        b"  recent_orders: collection nullability=non_null\n"
        b"    id: Int kind=builtin nullability=non_null\n"
        b"    note: Text kind=builtin nullability=nullable\n"
    )
    assert text_output.err.decode() == _diagnostic_lines(document)


def test_a_None_output_has_an_unknown_type_beside_the_set_that_types_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = (
        "shape Row:\n    id: Int\n    name: Text\n\n"
        'source rows: Row = postgres.table("rows")\n\n'
        "query named:\n    from rows\n    select id, name\n\n"
        "query rest:\n    from rows\n    select id, name = None\n\n"
        "query both:\n    union all named, rest\n"
    )
    root = _schema2_project(tmp_path, source)
    assert cli.main(["explain", "--project", str(root)]) == 0
    assert capsys.readouterr().out.splitlines()[3:] == [
        "main.pietto query rest",
        "  id: Int kind=builtin nullability=non_null",
        "  name: None kind=unknown nullability=nullable",
        "main.pietto query both",
        "  id: Int kind=builtin nullability=non_null",
        "  name: Text kind=builtin nullability=nullable",
    ]


@pytest.mark.parametrize(
    ("case", "expected_exit"),
    (("parse", 1), ("source_read", 2)),
)
def test_schema2_failures_keep_stdout_empty_in_text_and_null_relations_in_json(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    case: str,
    expected_exit: int,
) -> None:
    root = _schema2_project(tmp_path)
    if case == "parse":
        (root / "main.pietto").write_text(_SCHEMA2_SOURCE + "query broken:\n    from\n")
    else:
        (root / "bad.pietto").write_bytes(b"shape Bad:\n    id: Int\n\xff\n")

    assert (
        cli.main(["explain", "--project", str(root), "--format", "json"])
        == expected_exit
    )
    json_output = capsys.readouterr()
    assert json_output.err == ""
    document = json.loads(json_output.out)
    assert (document["ok"], document["relations"]) == (False, None)

    assert cli.main(["explain", "--project", str(root)]) == expected_exit
    text = capsys.readouterr()
    assert text.out == ""
    assert text.err == _error_lines(document) + _diagnostic_lines(document)
    assert text.err


_JOINED = """shape Order:
    id: Int
    amount: Int
    pk = unique(id)

shape Line:
    id: Int
    order_id: Int

source orders: Order = postgres.table("app.orders")
source lines: Line = postgres.table("app.lines")

table wide:
    from lines
    inner join orders on orders.id == lines.order_id
    select amount = orders.amount

export table wide
"""


@pytest.mark.parametrize("view", [[], ["--lineage"]], ids=["columns", "lineage"])
@pytest.mark.parametrize(
    ("other", "main", "code", "places"),
    [
        (
            _JOINED,
            'from "other.pietto" import table wide\n\n'
            "query q:\n    from wide\n    select total = sum(amount)\n",
            "PIE-S2333",
            [("other.pietto", 15)],
        ),
        (
            "def one(x: Int) -> Int: return x\n",
            'from "other.pietto" import def one\n',
            "PIE-S2705",
            [("other.pietto", 1)],
        ),
        (
            "def one(x: Int) -> Int: return x\n",
            'from "missing.pietto" import def one\n',
            "PIE-S2701",
            [],
        ),
    ],
    ids=["repeated rows", "private", "no module"],
)
def test_a_refused_project_has_the_diagnostics_of_check_with_their_other_places(
    tmp_path: Path,
    other: str,
    main: str,
    code: str,
    places: list[tuple[str, int]],
    view: list[str],
) -> None:
    """The JOIN that repeats the rows of a sum, and the declaration behind an import."""
    root = cli_public.project(tmp_path, {"main.pietto": main, "other.pietto": other})
    project = ["--project", str(root), "--format", "json"]
    checked = cli_public.run("check", *project)
    explained = cli_public.run("explain", *view, *project)
    assert checked.code == explained.code == 1
    assert explained.json["diagnostics"] == checked.json["diagnostics"]
    [diagnostic] = explained.json["diagnostics"]
    related = [place["location"] for place in diagnostic["related_locations"]]
    assert diagnostic["code"] == code
    assert [(place["path"], place["line"]) for place in related] == places
    assert explained.json["relations"] is None


@pytest.mark.parametrize(
    ("case", "kind"),
    (
        ("missing_root", "project_root"),
        ("unknown_key", "config_schema"),
        ("schema_3", "config_schema"),
    ),
)
def test_a_project_that_check_refuses_before_its_sources_reports_check_errors(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    case: str,
    kind: str,
) -> None:
    # PC2.09: every explain --project writes relation columns, so a root that
    # check --project refuses before reading a source reports check's errors.
    root = _schema2_project(tmp_path)
    if case == "missing_root":
        root = tmp_path / "missing"
    elif case == "unknown_key":
        (root / "pietto.toml").write_text(_SCHEMA2_CONFIG + "unknown = 1\n")
    else:
        (root / "pietto.toml").write_text("schema_version = 3\n")

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 2
    checked = json.loads(capsys.readouterr().out)
    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 2
    document = json.loads(capsys.readouterr().out)
    assert document == {
        "cli_errors": checked["cli_errors"],
        "diagnostics": [],
        "format": "pietto.project-relation-columns.v1",
        "ok": False,
        "relations": None,
    }
    assert [error["kind"] for error in document["cli_errors"]] == [kind]

    assert cli.main(["explain", "--project", str(root)]) == 2
    assert capsys.readouterr() == ("", _error_lines(document))


def test_a_schema_1_project_is_refused_whole(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # PC2.09: explain --project lists explicit-module and package-root
    # projects; a schema version 1 project, which check --project still reads,
    # is refused without the diagnostics of its flat parse.
    root = _schema2_project(tmp_path, _SCHEMA2_SOURCE + "query broken:\n    from\n")
    (root / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    assert cli.main(["check", "--project", str(root)]) == 1
    capsys.readouterr()

    assert cli.main(["explain", "--project", str(root), "--format", "json"]) == 2
    document = json.loads(capsys.readouterr().out)
    assert document == {
        "cli_errors": [
            {
                "kind": "config_schema",
                "message": (
                    "explain --project reads a schema version 2 explicit-module"
                    " project or a schema version 4 package-root project. Use"
                    " check --project for this schema version 1 project, or set"
                    " schema_version = 2 and declare the names a file uses from"
                    " another file with import and export."
                ),
                "path": "pietto.toml",
            }
        ],
        "diagnostics": [],
        "format": "pietto.project-relation-columns.v1",
        "ok": False,
        "relations": None,
    }

    assert cli.main(["explain", "--project", str(root)]) == 2
    assert capsys.readouterr() == ("", _error_lines(document))


def test_a_package_root_that_check_compiles_gets_its_relation_columns(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # PC2.09: explain --project lists the tables and queries of a schema-4
    # root's own package modules, which check --project compiles.
    main = (
        b"shape Item:\n    id: Int\n"
        b'source items: Item = postgres.table("items")\n'
        b"query ids:\n    from items\n    select:\n        id\n"
    )
    _write_package_tree(
        tmp_path,
        _TreePackage("deps/model", "model", (("model.pietto", SOURCE),)),
        _TreePackage(".", "shop", (("main.pietto", main),), ("deps/model",)),
    )
    assert cli.main(["check", "--project", str(tmp_path)]) == 0
    capsys.readouterr()

    assert cli.main(["explain", "--project", str(tmp_path), "--format", "json"]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert json.loads(captured.out) == {
        "cli_errors": [],
        "diagnostics": [],
        "format": "pietto.project-relation-columns.v1",
        "ok": True,
        "relations": [
            {
                "columns": [
                    {
                        "name": "id",
                        "nullability": "non_null",
                        "type": {"kind": "builtin", "name": "Int"},
                    }
                ],
                "kind": "query",
                "module": "main.pietto",
                "name": "ids",
            }
        ],
    }
