from __future__ import annotations

import json
from pathlib import Path

import pytest

import pietto.cli as cli


def _configured_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in sources.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
    return root


def _module_source(name: str, imports: tuple[tuple[str, str], ...] = ()) -> str:
    source = f"shape {name}:\n    id: Int\nexport (\n    shape {name})\n"
    return source + "".join(
        f'from "{target}" import (\n    shape {target_name})\n'
        for target, target_name in imports
    )


@pytest.mark.parametrize(
    ("twice", "exported", "position"),
    (
        ('source sa: A = postgres.table("sa2")\n', "source sa", (9, 12)),
        ("shape A:\n    id: Int\n", "shape A", (9, 11)),
        (
            "query q:\n    from sb\n    select:\n        id\n"
            "query q:\n    from sb\n    select:\n        id\n",
            "query q",
            (17, 11),
        ),
    ),
    ids=("source", "shape", "query"),
)
def test_an_ambiguous_export_in_an_import_cycle_reports_both_errors(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    twice: str,
    exported: str,
    position: tuple[int, int],
) -> None:
    """A module of an import cycle that exports a name it declares twice gets
    PIE-S2703 and PIE-S2704, as each one alone does. Before, the
    inspection of the cycle-blocked module refused its own export issue and
    `check --project` and `emit-sql --project` crashed with a ValueError."""

    root = _configured_project(
        tmp_path,
        {
            "a.pietto": (
                'from "b.pietto" import (\n'
                "    source sb)\n"
                "shape A:\n"
                "    id: Int\n"
                'source sa: A = postgres.table("sa")\n'
                + twice
                + "export (\n    shape A,\n    source sa"
                + (
                    ")\n"
                    if exported in {"source sa", "shape A"}
                    else f",\n    {exported})\n"
                )
            ),
            "b.pietto": (
                'from "a.pietto" import (\n'
                "    source sa)\n"
                "shape B:\n"
                "    id: Int\n"
                'source sb: B = postgres.table("sb")\n'
                "export (\n"
                "    source sb)\n"
            ),
        },
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    document = json.loads(capsys.readouterr().out)
    assert [
        (
            item["code"],
            item["message"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in document["diagnostics"]
    ] == [
        (
            "PIE-S2703",
            "Module import cycle detected: a.pietto -> b.pietto -> a.pietto",
            "b.pietto",
            1,
            6,
        ),
        (
            "PIE-S2704",
            f"Ambiguous local export declaration: {exported}",
            "a.pietto",
            *position,
        ),
    ]


_BEHIND_THE_CYCLE = """\
shape S:
    id: Int
source s: S = postgres.table("s")
enum E:
    A
type T = Int
def f(x: Int) -> Bool:
    return x > 0
relationship R(a: S, b: S): a.id == b.id
query q:
    from s
    select:
        id
table t:
    from s
    select:
        id
"""


@pytest.mark.parametrize(
    "name",
    (
        "shape S",
        "source s",
        "enum E",
        "type T",
        "def f",
        "relationship R",
        "query q",
        "table t",
    ),
)
def test_a_declaration_behind_an_import_cycle_imports_through_a_facade(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """a imports, through b, what c re-exports from d, and c is in an import
    cycle. Only the cycle joins a to d, so a was checked before d and the
    command crashed with a ValueError. Now the cycle is the only diagnostic."""

    root = _configured_project(
        tmp_path,
        {
            "a.pietto": f'from "b.pietto" import {name}\n',
            "b.pietto": f'from "c.pietto" import {name}\nexport ({name})\n',
            "c.pietto": (
                'from "x.pietto" import shape X\n'
                f'from "d.pietto" import {name}\nexport ({name})\n'
            ),
            "d.pietto": f"{_BEHIND_THE_CYCLE}export ({name})\n",
            "x.pietto": (
                f'from "c.pietto" import {name}\n'
                "shape X:\n    id: Int\nexport (shape X)\n"
            ),
        },
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    document = json.loads(capsys.readouterr().out)
    assert [item["message"] for item in document["diagnostics"]] == [
        "Module import cycle detected: c.pietto -> x.pietto -> c.pietto"
    ]


_UNKNOWN_NOPE = ("PIE-S2102", "Unknown field: nope", "c.pietto", 3)


@pytest.mark.parametrize(
    ("table", "expected"),
    (
        (
            "0 < nope < 3",
            [
                (*_UNKNOWN_NOPE, 39),
                (
                    "PIE-S2306",
                    "Invalid source connector arguments for postgres.table",
                    "c.pietto",
                    3,
                    20,
                ),
            ],
        ),
        ("nope", [(*_UNKNOWN_NOPE, 35)]),
    ),
    ids=("chain", "no_chain"),
)
def test_an_import_cycle_check_reports_an_equal_diagnostic_once(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    table: str,
    expected: list[tuple[str, str, str, int, int]],
) -> None:
    """An import cycle stops a check before the relations, but each module's
    source connectors are still checked. An error in a comparison chain's
    inner operand there, read once per comparison, is reported once, as the
    project JSON v2 contract states for an explicit-module check; before,
    twice."""

    root = _configured_project(
        tmp_path,
        {
            "a.pietto": _module_source("A", (("b.pietto", "B"),)),
            "b.pietto": _module_source("B", (("a.pietto", "A"),)),
            "c.pietto": (
                f"shape Row:\n    id: Int\nsource rows: Row = postgres.table({table})\n"
            ),
        },
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    document = json.loads(capsys.readouterr().out)
    cycle = document["diagnostics"][0]
    assert cycle["code"] == "PIE-S2703"
    assert [
        (
            item["code"],
            item["message"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in document["diagnostics"][1:]
    ] == expected
    assert cli.main(["check", "--project", str(root)]) == 1
    assert capsys.readouterr().err.count("PIE-S2102") == 1


def test_an_import_the_target_only_imports_points_at_that_import(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _configured_project(
        tmp_path,
        {
            "a.pietto": "shape Row:\n    id: Int\nshape Hidden:\n    id: Int\n"
            'source rows: Row = postgres.table("rows")\n'
            "export (\n    shape Row,\n    source rows)\n",
            # b imports Row and rows; it exports only rows, and re-exports a
            # private shape.
            "b.pietto": 'from "a.pietto" import (shape Row, source rows, shape Hidden)\n'
            "export (\n    source rows,\n    shape Hidden)\n",
            "c.pietto": 'from "b.pietto" import (\n'
            "    shape Row,\n    shape rows,\n    shape Hidden)\n",
        },
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]

    def at(line: int, column: int) -> list[dict[str, object]]:
        return [
            {
                "message": None,
                "location": {
                    "path": "b.pietto",
                    "line": line,
                    "column": column,
                    "end_line": line,
                    "end_column": column + {31: 3, 43: 4, 55: 6}[column],
                },
            }
        ]

    # Each points at b's import of the name, not "Unknown imported
    # declaration": b imports Row but does not export it, re-exports rows,
    # whose kind c gets wrong, and re-exports Hidden, whose import fails.
    assert [
        (
            item["code"],
            item["message"],
            item["location"]["path"],
            item["related_locations"],
        )
        for item in diagnostics
    ] == [
        (
            "PIE-S2705",
            'Imported declaration is private or not exported: shape Hidden from "a.pietto"',
            "b.pietto",
            [
                {
                    "message": None,
                    "location": {
                        "path": "a.pietto",
                        "line": 3,
                        "column": 1,
                        "end_line": 4,
                        "end_column": 12,
                    },
                }
            ],
        ),
        (
            "PIE-S2705",
            'Imported declaration is private or not exported: shape Row from "b.pietto"',
            "c.pietto",
            at(1, 31),
        ),
        (
            "PIE-S2705",
            'Imported declaration has another kind: shape rows from "b.pietto" is a'
            " source; write source rows",
            "c.pietto",
            at(1, 43),
        ),
        (
            "PIE-S2705",
            'Imported declaration is unavailable: shape Hidden from "b.pietto",'
            " whose own import of Hidden fails",
            "c.pietto",
            at(1, 55),
        ),
    ]


def test_suggested_import_paths_keep_non_ascii_characters_to_copy(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # Pietto strings have no \\u escape: a suggested path written as one
    # would not parse.
    root = tmp_path / "project"
    (root / "模型").mkdir(parents=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["模型/*.pietto"]\n',
        encoding="utf-8",
    )
    (root / "模型/a.pietto").write_text(
        "shape A:\n    id: Int\nexport (\n    shape A)\n", encoding="utf-8"
    )
    (root / "模型/b.pietto").write_text(
        'from "a.pietto" import (\n    shape A)\n', encoding="utf-8"
    )
    (root / "模型/c.pietto").write_text("shape C:\n    a: A\n", encoding="utf-8")
    (root / "模型/d.pietto").write_text(
        'from "模型/A.pietto" import (\n    shape A)\n', encoding="utf-8"
    )
    assert cli.main(["check", "--project", str(root)]) == 1
    # The target is echoed as written, as the suggestion is.
    assert capsys.readouterr().err.splitlines() == [
        '模型/b.pietto:1:6 PIE-S2701 error: Unresolved module import target: "a.pietto";'
        ' did you mean "模型/a.pietto"? An import path is the project-root-relative'
        " path of a selected source, with / separators",
        "模型/d.pietto:1:6 PIE-S2701 error: Unresolved module import target:"
        ' "模型/A.pietto"; did you mean "模型/a.pietto"? An import path is the'
        " project-root-relative path of a selected source, with / separators",
        "模型/c.pietto:2:8 PIE-S2002 error: Unknown type: A; A is a shape exported by"
        ' 模型/a.pietto: import it with from "模型/a.pietto" import (shape A)',
    ]
    (root / "模型/d.pietto").unlink()
    for module in ("b", "c"):
        source = (root / f"模型/{module}.pietto").read_text(encoding="utf-8")
        (root / f"模型/{module}.pietto").write_text(
            'from "模型/a.pietto" import (shape A)\n'
            + source.removeprefix('from "a.pietto" import (\n    shape A)\n'),
            encoding="utf-8",
        )
    assert cli.main(["check", "--project", str(root)]) == 0
    capsys.readouterr()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["数据/*.pietto"]\n',
        encoding="utf-8",
    )
    assert cli.main(["check", "--project", str(root)]) == 2
    assert 'include ["数据/*.pietto"], exclude []' in capsys.readouterr().err
