"""Top-level constants in EXPLICIT_MODULES projects.

A constant is declared, read and set as in a single file, and a module exports and imports it
as it does a def: each read is the literal that the declaring module writes, so every single
file is unchanged as a project of one module."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_project_check import _check, _check_packages, _package
from _pietto_project_constants import table
from _pietto_semantic_constants import CONSTANTS, QUERY, SHAPE
import pietto.cli as cli

A = (
    "export constant low, constant cut\n"
    "export (source t, def over)\n"
    + table("postgres")
    + "low: Int = 3\n"
    + 'cut: Date = "2024-01-31"\n'
    + "hidden: Int = 9\n"
    + "def over(x: Int | None) -> Bool | None: return x > hidden\n"
)
IMPORT = 'from "a.pietto" import source t, constant low'


def _query(condition: str, name: str = "q") -> str:
    return (
        f"query {name}:\n    from t\n    where {condition}\n    select:\n        id\n"
    )


@pytest.mark.parametrize(
    "files",
    [
        {"b.pietto": f"{IMPORT}\n" + _query("n > low")},
        {
            "b.pietto": f"{IMPORT} as floor_, constant cut as since\n"
            + _query("n > floor_ and d >= since")
        },
        {
            "b.pietto": 'from "a.pietto" import (\n    source t,\n    constant low as l,\n)\n'
            "top: Int = 9\n" + _query("n > l and n < top")
        },
        # A re-export of a re-export, renamed on the way.
        {
            "m.pietto": 'from "a.pietto" import constant low as bottom\nexport constant bottom\n',
            "n.pietto": 'from "m.pietto" import constant bottom\nexport (constant bottom)\n',
            "b.pietto": 'from "a.pietto" import source t\n'
            'from "n.pietto" import constant bottom\n' + _query("n > bottom"),
        },
        # An imported def reads a private constant of its module, and a local def reads an
        # imported one.
        {
            "b.pietto": f"{IMPORT}, def over\n"
            "def above(x: Int | None) -> Bool | None: return x > low\n"
            + _query("over(n) and above(id)")
        },
        # `constant` stays a plain name everywhere else.
        {"b.pietto": f"{IMPORT} as constant\n" + _query("n > constant")},
        {
            "c.pietto": "export constant constant\nconstant: Int = 1\n",
            "b.pietto": 'from "a.pietto" import source t\n'
            'from "c.pietto" import constant constant\n' + _query("n > constant"),
        },
        # Columns of a module of which only the constant is imported are not in reach.
        {
            "b.pietto": 'from "a.pietto" import constant low\nf: Int = 3\n'
            'shape Z:\n    zid: Int\nsource z: Z = postgres.table("app.z")\n'
            "query q:\n    from z\n    where zid > f and zid > low\n    select:\n        zid\n"
        },
    ],
    ids=[
        "name",
        "alias",
        "block",
        "re_export",
        "in_defs",
        "alias_constant",
        "named_constant",
        "own_column_name",
    ],
)
def test_an_imported_constant_is_read_by_the_name_its_import_binds(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], files: dict[str, str]
) -> None:
    assert _check(tmp_path, capsys, {"a.pietto": A, **files}) == []


# Each refusal of a use, at its import or export item or its declaration, and alone: the reads
# of a constant without a value add nothing.
@pytest.mark.parametrize(
    ("files", "expected"),
    [
        (
            {
                "b.pietto": 'from "a.pietto" import constant hidden, source t\n'
                + _query("n > hidden and missing > 1")
            },
            (
                "PIE-S2705",
                "b.pietto",
                1,
                33,
                "Imported declaration is private or not exported: constant hidden from "
                '"a.pietto"',
            ),
        ),
        (
            {
                "b.pietto": 'from "a.pietto" import source t, def low\n'
                + _query("n > 1")
            },
            (
                "PIE-S2705",
                "b.pietto",
                1,
                38,
                'Imported declaration has another kind: def low from "a.pietto" is a constant; '
                "write constant low",
            ),
        ),
        (
            {"b.pietto": f"{IMPORT}\nlow: Int = 4\n" + _query("n > low")},
            (
                "PIE-S2706",
                "b.pietto",
                1,
                43,
                "Import binding collides with a local declaration: low; import constant low as "
                "<name>",
            ),
        ),
        (
            {
                "b.pietto": f'{IMPORT}\nfrom "a.pietto" import constant cut as low\n'
                + _query("n > low")
            },
            (
                "PIE-S2706",
                "b.pietto",
                1,
                43,
                "Import binding name is ambiguous: low; import constant low as <name>",
            ),
        ),
        (
            {"b.pietto": "export constant nope\n"},
            (
                "PIE-S2704",
                "b.pietto",
                1,
                17,
                "Unknown export binding: constant nope",
            ),
        ),
        # An invalid value is an error of its declaration only.
        (
            {
                "c.pietto": 'export constant bad\nbad: Int = "x"\n',
                "b.pietto": 'from "a.pietto" import source t\n'
                'from "c.pietto" import constant bad\n'
                + _query("n > bad and missing > 1"),
            },
            (
                "PIE-S2391",
                "c.pietto",
                2,
                12,
                "Constant `bad` takes one `Int` literal: an integer such as `10` or `-10`, from "
                "-9223372036854775808 to 9223372036854775807.",
            ),
        ),
        (
            {
                "c.pietto": 'export constant one\nfrom "b.pietto" import constant two\n'
                "one: Int = 1\n",
                "b.pietto": "export constant two\ntwo: Int = 2\n"
                'from "a.pietto" import source t\nfrom "c.pietto" import constant one\n'
                + _query("n > one"),
            },
            (
                "PIE-S2703",
                "c.pietto",
                2,
                6,
                "Module import cycle detected: b.pietto -> c.pietto -> b.pietto",
            ),
        ),
        # A read never means a constant that its module does not import.
        (
            {"b.pietto": 'from "a.pietto" import source t\n' + _query("n > low")},
            ("PIE-S2102", "b.pietto", 4, 15, "Unknown field: low"),
        ),
        # A name has one meaning: no constant is named like a column in reach, though the
        # module writes no such column itself.
        (
            {"b.pietto": f"{IMPORT} as n\n" + _query("id > 1")},
            (
                "PIE-S2391",
                "b.pietto",
                1,
                34,
                "Constant `n` is also a column that the import of `t` may bring into this module; "
                "give the constant a name of its own.",
            ),
        ),
        (
            {
                "m.pietto": 'from "a.pietto" import source t\nexport query r\n'
                "query r:\n    from t\n    select:\n        id\n        width = n\n",
                "b.pietto": 'from "m.pietto" import query r\nwidth: Int = 3\n'
                "query q:\n    from r\n    where id > width\n    select:\n        id\n",
            },
            (
                "PIE-S2391",
                "b.pietto",
                2,
                1,
                "Constant `width` is also a column that the import of `r` may bring into this "
                "module; give the constant a name of its own.",
            ),
        ),
        (
            {
                "b.pietto": f"{IMPORT}\n"
                + _query("n > low").replace("query q:", "query q(low: Int):")
            },
            (
                "PIE-S2391",
                "b.pietto",
                1,
                34,
                "Constant `low` is also declared as another name in this file; give the constant "
                "a name of its own.",
            ),
        ),
    ],
    ids=[
        "private",
        "kind",
        "collision",
        "ambiguous",
        "unknown_export",
        "invalid_value",
        "cycle",
        "not_imported",
        "imported_column",
        "imported_output",
        "header_parameter",
    ],
)
def test_a_constant_that_a_module_cannot_bind_is_refused_once(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    files: dict[str, str],
    expected: tuple[str, str, int, int, str],
) -> None:
    assert _check(tmp_path, capsys, {"a.pietto": A, **files}) == [expected]


# Each way in which `r` of another module has a column `k`.
KEYED = 'shape K:\n    id: Int\n    k: Int\nsource {}: K = postgres.table("app.k")\n'
LET = "from t\n{0}let k = n + 1\n{0}select:\n{0}    id\n{0}    k\n"
BRINGS = {
    "alias": "query r:\n    from t\n    select:\n        k = n\n",
    "let": "query r:\n    " + LET.format("    "),
    "group_let": "query r:\n    from t\n    let k = n + 1\n    group by k\n    select:\n"
    "        k\n        c = count()\n",
    "table_function": "query r:\n    from generate_series(1, 31, 1) as k\n    select:\n"
    "        k\n",
    "values": "query r:\n    values(k: Int):\n        1\n",
    "field": KEYED.format("r"),
    "dotted": KEYED.format("x") + "query r:\n    from x\n    select:\n        x.k\n",
    "set": "query p:\n    "
    + LET.format("    ")
    + "query r:\n    union all:\n        from p\n        from p\n",
    "set_of_lets": "query r:\n    let p:\n        "
    + LET.format("        ")
    + "    union all:\n        from p\n        from p\n",
}


@pytest.mark.parametrize(
    "module", ["a.pietto", "m.pietto"], ids=["direct", "re_export"]
)
@pytest.mark.parametrize("way", BRINGS)
def test_a_constant_never_hides_a_column_that_an_import_brings(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], way: str, module: str
) -> None:
    item = "source r" if way == "field" else "query r"
    read = "query q:\n    from r\n    where k > 2\n    select:\n        y = k * 2\n"
    for name, constant, column in (
        ("none", "", None),
        ("declared", "k: Int = 3\n", 1),
        ("imported", 'from "c.pietto" import constant k\n', 24),
    ):
        (tmp_path / name).mkdir()
        files = {
            "a.pietto": f"export {item}\n" + table("postgres") + BRINGS[way],
            "m.pietto": f'from "a.pietto" import {item}\nexport {item}\n',
            "c.pietto": "export constant k\nk: Int = 3\n",
            "b.pietto": f'from "{module}" import {item}\n{constant}{read}',
        }
        refused = (
            "PIE-S2391",
            "b.pietto",
            2,
            column,
            "Constant `k` is also a column that the import of `r` may bring into this module; "
            "give the constant a name of its own.",
        )
        found = _check(tmp_path / name, capsys, files)
        assert found == ([] if column is None else [refused]), name


COLLECTS = (
    "query r:\n    let rows:\n        from t\n        select:\n            k = n\n"
    "        order by id\n    from t\n    select:\n        id\n        kept = collect rows\n"
)
UNNEST = (
    "query q:\n    from r\n    let o = unnest(r.kept)\n    cross join o\n    where k > 2\n"
    "    select:\n        id\n"
)


@pytest.mark.parametrize(
    ("files", "column"),
    [
        # A shape that the module of the source imports.
        (
            {
                "a.pietto": "export shape K\nshape K:\n    k: Int\n",
                "m.pietto": 'from "a.pietto" import shape K\nexport source r\n'
                'source r: K = postgres.table("app.k")\n',
                "b.pietto": 'from "m.pietto" import source r\nk: Int = 3\n'
                "query q:\n    from r\n    where k > 2\n    select:\n        y = 1\n",
            },
            "k",
        ),
        # The rows that a relation collects, also handed on by another relation.
        (
            {
                "a.pietto": "export query r\n" + table("postgres") + COLLECTS,
                "b.pietto": 'from "a.pietto" import query r\nk: Int = 3\n' + UNNEST,
            },
            "k",
        ),
        (
            {
                "a.pietto": "export query r\n" + table("postgres") + COLLECTS,
                "m.pietto": 'from "a.pietto" import query r as p\nexport query r\n'
                "query r:\n    from p\n    select:\n        id\n        kept = p.kept\n",
                "b.pietto": 'from "m.pietto" import query r\nk: Int = 3\n' + UNNEST,
            },
            "k",
        ),
        # Handed on by a relation that joins it under another name.
        (
            {
                "a.pietto": "export query s\n"
                + table("postgres")
                + COLLECTS
                + "query s:\n    let p = r\n    from t\n    left join p on t.id == p.id\n"
                "    select:\n        id = t.id\n        kept = p.kept\n",
                "b.pietto": 'from "a.pietto" import query s as r\nk: Int = 3\n'
                + UNNEST,
            },
            "k",
        ),
        # Names that `r` keeps to itself: a field that it reads, an output of its let and of a
        # private query. A set operation has the names of its first operand alone.
        (
            {
                "a.pietto": "export (query r, query both)\n"
                + table("postgres")
                + "query r:\n    let part:\n        from t\n        select:\n            inner_id = id\n"
                "    from part\n    where inner_id > 1\n    select:\n        id = inner_id\n"
                "query report:\n    from t\n    select:\n        total = id\n"
                "query both:\n    union all:\n        from r\n        from report\n",
                "b.pietto": 'from "a.pietto" import query r, query both\n'
                "n: Int = 1\ninner_id: Int = 2\ntotal: Int = 3\n"
                "query q:\n    from r\n    where id in (n, inner_id, total)\n    select:\n"
                "        id\n",
            },
            None,
        ),
    ],
    ids=[
        "shape_of_a_third_module",
        "collected",
        "collected_and_handed_on",
        "collected_and_joined",
        "private",
    ],
)
def test_the_columns_of_an_import_are_those_that_a_read_can_reach(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    files: dict[str, str],
    column: str | None,
) -> None:
    found = _check(tmp_path, capsys, files)
    assert [(code, path, line) for code, path, line, _, _ in found] == (
        [("PIE-S2391", "b.pietto", 2)] if column else []
    )
    assert all("the import of `r`" in message for *_, message in found)


@pytest.mark.parametrize(
    ("item", "code"),
    [
        ("source t", "PIE-S2391"),
        ("query r", "PIE-S2391"),
        ("table w", "PIE-S2391"),
        ("shape T", "PIE-S2391"),
        ("type Amount", "PIE-S2391"),
        ("enum Color", "PIE-S2391"),
        # These share the constants' namespace: the import item itself is refused.
        ("def over", "PIE-S2706"),
        ("relationship R", "PIE-S2706"),
    ],
)
def test_a_constant_never_has_the_name_of_an_import(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], item: str, code: str
) -> None:
    rows = "    from t\n    select:\n        id\n"
    module = (
        "export (source t, query r, table w, shape T, type Amount, enum Color, def over, "
        "relationship R)\n"
        + table("postgres")
        + f"query r:\n{rows}table w:\n{rows}type Amount = Int\nenum Color:\n    red\n"
        "def over(x: Int) -> Bool: return x > 1\nrelationship R(x: T, y: T): x.id == y.id\n"
    )
    for local, name in (("", item.split()[1]), (" as other", "other")):
        where = tmp_path / f"p{len(local)}"
        where.mkdir()
        files = {
            "a.pietto": module,
            "b.pietto": f'from "a.pietto" import {item}{local}\n{name}: Int = 3\n',
        }
        ((found, *_, message),) = _check(where, capsys, files)
        assert (found, name in message) == (code, True)


def test_a_constant_crosses_packages_and_only_the_projects_own_is_set(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    rates = _package(
        "packages/rates",
        "rates",
        {"rates.pietto": "export constant low\nlow: Int = 3\n"},
    )
    root = _package(
        ".",
        "root",
        {
            "main.pietto": 'from "package:example/rates/rates.pietto" import constant low\n'
            "top: Int = 9\n" + table("postgres") + _query("n > low and n < top")
        },
        ("packages/rates",),
    )
    assert _check_packages(tmp_path, capsys, rates, root) == []

    project = str(tmp_path / "project")
    assert cli.main(["check", "--project", project, "--set", "top=10"]) == 0
    capsys.readouterr()
    assert cli.main(["check", "--project", project, "--set", "low=4"]) == 2
    assert capsys.readouterr().err == (
        "project error: usage: --set low: constant low is declared by "
        "packages/rates/rates.pietto, a module of a dependency package; only the project's own "
        "constants can be set\n"
    )


ONE_MODULE = SHAPE.format(dialect="postgres") + CONSTANTS + QUERY


@pytest.mark.parametrize(
    ("old", "new", "code"),
    [
        ("", "", None),
        ("lo: Float = -1.5", 'lo: Float = "2"', "PIE-S2391"),
        ("lo: Float = -1.5", "lo: Float = 2", None),
        ("lo: Float", "extra: Decimal(3, 2) = 1.005\n\nlo: Float", "PIE-S2391"),
        ("lo: Float", "extra: Decimal(5, 4) = 0.05\n\nlo: Float", None),
        ("lo: Float = -1.5", "lo: Float = -1.5\n\nlo: Float = 2.0", "PIE-S2001"),
        ("lo: Float", "amount: Float", "PIE-S2391"),
        ("day <= cutoff", "day <= flag", "PIE-S2105"),
        ("order by id", "order by limit_n", "PIE-S2391"),
        ('.table("events")', ".table(label)", "PIE-S2391"),
        ('= "2024-01-31"', "= now()", "PIE-S2387"),
        ("limit limit_n", "limit lo", "PIE-S2307"),
        (
            QUERY,
            QUERY + "\n\nquery v:\n    values(a: Int):\n        limit_n\n",
            "PIE-S2363",
        ),
    ],
    ids=[
        "accepted",
        "value",
        "whole_float",
        "digits",
        "decimal",
        "repeated",
        "field_name",
        "type",
        "key",
        "connector",
        "now",
        "limit",
        "values_cell",
    ],
)
def test_a_single_file_is_the_same_program_as_a_project_of_one_module(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    old: str,
    new: str,
    code: str | None,
) -> None:
    source = ONE_MODULE.replace(old, new) if old else ONE_MODULE
    path = tmp_path / "events.pietto"
    path.write_text(source, encoding="utf-8")
    cli.main(["check", str(path), "--format", "json"])
    alone = [
        (
            item["code"],
            "events.pietto",
            item["location"]["line"],
            item["location"]["column"],
            item["message"],
        )
        for item in json.loads(capsys.readouterr().out)["diagnostics"]
    ]

    assert _check(tmp_path, capsys, {"events.pietto": source}) == alone
    assert {item[0] for item in alone} == ({code} if code else set())
