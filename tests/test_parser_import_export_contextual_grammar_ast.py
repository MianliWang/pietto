from __future__ import annotations

import json
from pathlib import Path

import pytest

import pietto
import pietto.cli as cli
from pietto.parser_api import parse_source


BASE_PROGRAM = (
    "shape Row:\n"
    "    id: Int\n"
    'source rows: Row = postgres.table("public.rows")\n'
    "query selected:\n"
    "    from rows\n"
    "    select:\n"
    "        id\n"
)
MODULE_SUFFIX = (
    'from "models/shared.pietto" import (\n'
    "    shape SharedRow as ImportedRow,\n"
    "    query shared_query)\n"
    "\n"
    "export (\n"
    "    shape Row,\n"
    "    query selected)\n"
)
# Only an EXPLICIT_MODULES project reads module statements: a single file
# warns at each one (PIE-S2708).
NEGATIVE_DIAGNOSTICS = {
    "invalid-import-0.pietto": (("PIE-P1000", 1, 18, None, None),),
    "invalid-import-1.pietto": (("PIE-P1000", 1, 6, None, None),),
    "invalid-import-2.pietto": (("PIE-P1000", 2, 5, None, None),),
    "invalid-import-3.pietto": (("PIE-P1000", 2, 13, None, None),),
    "invalid-import-4.pietto": (("PIE-P1000", 2, 18, None, None),),
    "invalid-import-5.pietto": (("PIE-P1000", 2, 25, None, None),),
    "invalid-import-6.pietto": (("PIE-P1000", 2, 5, None, None),),
    "invalid-import-7.pietto": (
        ("PIE-P1005", 1, 24, None, None),
        ("PIE-P1005", 1, 33, None, None),
    ),
    "invalid-import-8.pietto": (("PIE-P1000", 2, 9, None, None),),
    "invalid-import-9.pietto": (("PIE-P1000", 1, 6, None, None),),
    "invalid-import-10.pietto": (("PIE-P1000", 2, 5, None, None),),
    "invalid-export-0.pietto": (("PIE-P1000", 1, 8, None, None),),
    "invalid-export-1.pietto": (("PIE-P1000", 2, 12, None, None),),
    "invalid-export-2.pietto": (("PIE-P1000", 2, 5, None, None),),
    "invalid-export-3.pietto": (("PIE-P1000", 2, 13, None, None),),
    "invalid-export-4.pietto": (("PIE-P1000", 1, 8, None, None),),
    "invalid-export-5.pietto": (("PIE-P1000", 2, 5, None, None),),
    "invalid-export-6.pietto": (
        ("PIE-P1005", 1, 8, None, None),
        ("PIE-P1005", 1, 17, None, None),
    ),
    "invalid-export-7.pietto": (("PIE-P1000", 2, 9, None, None),),
    "invalid-export-8.pietto": (("PIE-P1000", 2, 5, None, None),),
    "empty-module-0.pietto": (("PIE-P1000", 2, 1, None, None),),
    "empty-module-1.pietto": (("PIE-P1000", 3, 1, None, None),),
    "empty-module-2.pietto": (("PIE-P1000", 2, 1, None, None),),
    "empty-module-3.pietto": (("PIE-P1000", 3, 1, None, None),),
    "nested-module-0.pietto": (("PIE-P1000", 2, 10, None, None),),
    "nested-module-1.pietto": (("PIE-P1000", 3, 5, None, None),),
    "nested-module-2.pietto": (("PIE-P1000", 3, 5, None, None),),
    "nested-module-3.pietto": (("PIE-P1000", 3, 5, None, None),),
    "module-tab.pietto": (("PIE-P1004", 2, 1, None, None),),
    "retired-module-indent-0.pietto": (("PIE-P1003", 3, 3, None, None),),
    "retired-module-indent-1.pietto": (("PIE-P1000", 3, 9, None, None),),
}


def _assert_parse_failure(source: str, *, path: str) -> None:
    result = parse_source(source, path=path)
    assert all(
        diagnostic.severity.value == "error" for diagnostic in result.diagnostics
    )
    assert all(diagnostic.location.path == path for diagnostic in result.diagnostics)
    assert (
        tuple(
            (
                diagnostic.code,
                diagnostic.location.line,
                diagnostic.location.column,
                diagnostic.location.end_line,
                diagnostic.location.end_column,
            )
            for diagnostic in result.diagnostics
        )
        == NEGATIVE_DIAGNOSTICS[path]
    )


def _write_project(root: Path, *, schema_version: int) -> Path:
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (root / "main.pietto").write_text(BASE_PROGRAM + MODULE_SUFFIX, encoding="utf-8")
    return root


def test_existing_parser_ast_corpus_representatives_remain_accepted_and_unchanged() -> (
    None
):
    corpus = (
        "type Age = Int ensure 0 <= self <= 130\n",
        "enum Status:\n    active\n    archived\n",
        "shape Row:\n    id: Int\n    name: Text | None\n",
        ("relationship edge(left: Row, right: Row):\n    left.id == right.id\n"),
        BASE_PROGRAM,
    )
    for source in corpus:
        assert parse_source(source, path="corpus.pietto").diagnostics == ()


def test_import_export_top_level_statements_do_not_change_public_cli_json_or_metadata_shape(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "module.pietto"
    path.write_text(BASE_PROGRAM + MODULE_SUFFIX, encoding="utf-8")
    assert cli.main(["check", str(path), "--format", "json"]) == 0
    document = json.loads(capsys.readouterr().out)
    assert [
        (item["code"], item["severity"], item["location"]["line"])
        for item in document["diagnostics"]
    ] == [("PIE-S2708", "warning", 8), ("PIE-S2708", "warning", 12)]
    assert tuple(document) == (
        "schema_version",
        "command",
        "ok",
        "path",
        "diagnostics",
        "cli_errors",
    )
    assert "module" not in document
    assert "imports" not in document
    assert "exports" not in document

    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    metadata_document = json.loads(capsys.readouterr().out)
    assert tuple(metadata_document) == (
        "artifact",
        "schema_version",
        "command",
        "ok",
        "path",
        "diagnostics",
        "metadata",
    )
    serialized_metadata = json.dumps(metadata_document, sort_keys=True)
    assert '"module":' not in serialized_metadata
    assert '"imports":' not in serialized_metadata
    assert '"exports":' not in serialized_metadata


def test_schema_v1_project_check_refuses_each_module_statement(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _write_project(tmp_path / "legacy", schema_version=1)
    assert cli.main(["check", "--project", str(root)]) == 1
    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == (
        "main.pietto:8:1 PIE-S2708 error: Module import is read only in a "
        "schema_version = 2 project: set schema_version = 2 in pietto.toml\n"
        "main.pietto:12:1 PIE-S2708 error: Module export is read only in a "
        "schema_version = 2 project: set schema_version = 2 in pietto.toml\n"
    )


def test_module_semantic_carriers_remain_private_top_level_api() -> None:
    for name in (
        "ImportItem",
        "ImportStatement",
        "ExportItem",
        "ExportStatement",
        "ModuleDeclarationKind",
        "ProjectModuleGraph",
        "ProjectModuleDiagnosticFact",
    ):
        assert not hasattr(pietto, name)


def test_invalid_import_forms_fail_with_existing_parser_diagnostics_and_spans() -> None:
    cases = (
        'import "x.pietto"\n',
        "from target import type T\n",
        'from "x.pietto" import (\n    *)\n',
        'from "x.pietto" import (\n    type pkg.Value)\n',
        'from "x.pietto" import (\n    type Value as)\n',
        'from "x.pietto" import (\n    type Value as Local extra)\n',
        'from "x.pietto" import (\n    constraint C)\n',
        'from "x.pietto" import { type T }\n',
        'from "x.pietto" import (\n    def *)\n',
        "from package remote import type T\n",
        'from "x.pietto" import (\n    derive D)\n',
    )
    for index, source in enumerate(cases):
        _assert_parse_failure(source, path=f"invalid-import-{index}.pietto")


def test_invalid_export_forms_fail_with_existing_parser_diagnostics_and_spans() -> None:
    cases = (
        'export "x.pietto" type T\n',
        "export (\n    type T as Local)\n",
        "export (\n    *)\n",
        "export (\n    type pkg.Value)\n",
        "export from type T\n",
        "export (\n    constraint C)\n",
        "export { type T }\n",
        "export (\n    def *)\n",
        "export (\n    derive D)\n",
    )
    for index, source in enumerate(cases):
        _assert_parse_failure(source, path=f"invalid-export-{index}.pietto")


def test_import_and_export_require_nonempty_lists() -> None:
    cases = (
        'from "x.pietto" import (\n)\n',
        'from "x.pietto" import (\n\n)\n',
        "export (\n)\n",
        "export (\n\n)\n",
    )
    for index, source in enumerate(cases):
        _assert_parse_failure(source, path=f"empty-module-{index}.pietto")


def test_import_and_export_are_rejected_outside_top_level() -> None:
    cases = (
        'shape Row:\n    from "x.pietto" import type T\n',
        "query q:\n    from rows\n    export query q\n",
        (
            "relationship edge(left: Row, right: Row):\n"
            "    left.id == right.id\n"
            '    from "x.pietto" import type T\n'
        ),
        'from "x.pietto" import (\n    type T,\n    export type T\n)\n',
    )
    for index, source in enumerate(cases):
        _assert_parse_failure(source, path=f"nested-module-{index}.pietto")


def test_retired_module_blocks_with_malformed_indentation_remain_refused() -> None:
    cases = (
        "export:\n    type T\n  query q\n",
        'import "x.pietto":\n    type T\n        query q\n',
    )
    for index, source in enumerate(cases):
        _assert_parse_failure(source, path=f"retired-module-indent-{index}.pietto")


@pytest.mark.parametrize(
    ("source", "line", "column", "suggestion"),
    [
        (
            'import "x.pietto":\n    type T\n',
            1,
            1,
            'Write from "path" import kind Name, retaining each explicit declaration kind.',
        ),
        (
            "export:\n    type T\n",
            1,
            7,
            "Write 'export kind Name' or a parenthesized list with explicit kinds.",
        ),
    ],
)
def test_retired_module_blocks_have_precise_modern_spelling_refusals(
    source: str, line: int, column: int, suggestion: str
) -> None:
    result = parse_source(source, path="retired-module.pietto")
    (diagnostic,) = result.diagnostics
    assert diagnostic.code == "PIE-P1000"
    assert diagnostic.severity.value == "error"
    assert diagnostic.message == (
        "This spelling is not accepted by the modern syntax. " + suggestion
    )
    assert diagnostic.suggestion == suggestion
    assert diagnostic.location.path == "retired-module.pietto"
    assert (diagnostic.location.line, diagnostic.location.column) == (line, column)
    assert (diagnostic.location.end_line, diagnostic.location.end_column) == (
        None,
        None,
    )


@pytest.mark.parametrize(
    ("source", "column", "message"),
    (
        (
            'from "a.pietto" import def *\n',
            28,
            "Unexpected '*'; expected a name. Name each item.",
        ),
        (
            "export (def *)\n",
            13,
            "Unexpected '*'; expected a name. Name each item.",
        ),
        (
            "export constraint valid\n",
            8,
            "Unexpected 'constraint'. Constraint and derive stay in their module.",
        ),
        (
            'from "a.pietto" import derive normalized\n',
            24,
            "Unexpected 'derive'. Constraint and derive stay in their module.",
        ),
        (
            "export (pos)\n",
            9,
            "Missing 'type', 'enum', 'shape', 'source', 'table', 'query', 'def', "
            "'relationship', 'constant' or 'model' before 'pos'.",
        ),
    ),
)
def test_a_wildcard_or_constraint_or_derive_item_is_refused_with_a_hint(
    source: str, column: int, message: str
) -> None:
    result = parse_source(source, path="m.pietto")
    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", 1, column, message)]


def test_constant_is_an_item_kind_and_stays_a_name_everywhere_else() -> None:
    source = (
        'from "m.pietto" import constant constant, constant low as constant\n'
        'from "m.pietto" import (\n    constant step,\n    shape constant as Row,\n)\n'
        "export constant constant, query constant\n"
        "constant: Int = 3\n"
        "shape Item:\n    constant: Int\n"
        'source items: Item = postgres.table("items")\n'
        "query constant:\n    from items\n    let constant = constant + 1\n"
        "    select:\n        constant\n        other = constant\n"
    )
    assert parse_source(source, path="m.pietto").diagnostics == ()
