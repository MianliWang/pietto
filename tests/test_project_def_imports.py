"""Cross-module `def` imports and exports in EXPLICIT_MODULES projects.

A def is bound by the same exports and imports as every other declaration,
before any call is inlined; its body and signature are
checked once, in the module that declares it, and a call inlines there as a
call of a local def does. In a package-root project the same holds across
packages: a `package:NAMESPACE/NAME/PATH` target names a module of a direct
dependency, and no other spelling, package or candidate is ever taken.
"""

from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli_public
import _pietto_project_contract as contract
from _pietto_project_check import _check, _check_packages, _package
from _pietto_project_package import _TreePackage
import pietto.cli as cli

SOURCE = (
    "shape Row:\n"
    "    id: Int\n"
    "    amount: Int\n"
    'source rows: Row = postgres.table("rows")\n'
)
DEFS = (
    "export def pos, source rows\n" + SOURCE + "def pos(x: Int) -> Bool:\n"
    "    return x > 0\n"
    "def helper(x: Int) -> Int:\n"
    "    return x + 1\n"
)


def _query(condition: str) -> str:
    return f"query q:\n    from rows\n    where {condition}\n    select:\n        id\n"


@pytest.mark.parametrize(
    "files",
    (
        {
            "b.pietto": 'from "a.pietto" import def pos, source rows\n'
            + _query("pos(amount)")
        },
        {
            "b.pietto": 'from "a.pietto" import (\n    def pos as p,\n    source rows,\n)\n'
            + _query("p(amount)")
        },
        # A re-export of a re-export, renamed on the way.
        {
            "m.pietto": 'from "a.pietto" import def pos as positive\nexport def positive\n',
            "n.pietto": 'from "m.pietto" import def positive\nexport (def positive)\n',
            "b.pietto": 'from "a.pietto" import source rows\n'
            'from "n.pietto" import def positive\n' + _query("positive(amount)"),
        },
        # A def that calls a private helper of its module, and a local def
        # that calls an imported one.
        {
            "a.pietto": DEFS.replace("return x > 0", "return helper(x) > 1"),
            "b.pietto": 'from "a.pietto" import def pos, source rows\n'
            "def neg(x: Int) -> Bool:\n    return not pos(x)\n" + _query("neg(amount)"),
        },
        # The importer's alias of the same name never types the signature.
        {
            "a.pietto": DEFS.replace(
                "def pos(x: Int)", "type Amount = Int\ndef pos(x: Amount)"
            ),
            "b.pietto": 'from "a.pietto" import def pos, source rows\n'
            "type Amount = Text\n" + _query("pos(amount)"),
        },
    ),
)
def test_an_imported_def_is_called_by_the_name_its_import_binds(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], files: dict[str, str]
) -> None:
    assert _check(tmp_path, capsys, {"a.pietto": DEFS, **files}) == []


def test_each_failed_def_import_is_reported_at_its_item_and_none_wins(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    importer = (
        'from "a.pietto" import (\n'
        "    def helper,\n"
        "    def pos,\n"
        "    def pos as concat,\n"
        "    def pos as Float,\n"
        "    def pos as round,\n"
        "    def pos as rel,\n"
        "    source rows,\n"
        ")\n"
        "constraint pos(x: Int) -> Bool:\n    return x > 2\n"
        "relationship rel(a: Row, b: Row): a.id == b.id\n" + _query("missing > 0")
        # A def import error stops the check before semantic analysis, as a
        # def error does: the unknown field is not reported.
    )
    collision = "Import binding collides with a local declaration"
    assert _check(tmp_path, capsys, {"a.pietto": DEFS, "b.pietto": importer}) == [
        (
            "PIE-S2705",
            "b.pietto",
            2,
            9,
            'Imported declaration is private or not exported: def helper from "a.pietto"',
        ),
        ("PIE-S2706", "b.pietto", 3, 9, f"{collision}: pos; import def pos as <name>"),
        # A module's relationship is a local declaration of the binder too.
        ("PIE-S2706", "b.pietto", 7, 16, f"{collision}: rel; import def pos as <name>"),
        *(
            (
                "PIE-S2398",
                "b.pietto",
                line,
                5,
                f"Import binding {name} has the name of a built-in function; a def "
                "cannot shadow one",
            )
            for line, name in ((4, "concat"), (5, "Float"), (6, "round"))
        ),
    ]


def test_two_imports_of_one_local_name_are_ambiguous(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    other = "export def pos\ndef pos(x: Int) -> Bool:\n    return x > 1\n"
    importer = (
        'from "a.pietto" import def pos, source rows\n'
        'from "c.pietto" import def pos\n' + _query("pos(amount)")
    )
    assert _check(
        tmp_path, capsys, {"a.pietto": DEFS, "c.pietto": other, "b.pietto": importer}
    ) == [
        (
            "PIE-S2706",
            "b.pietto",
            1,
            28,
            "Import binding name is ambiguous: pos; import def pos as <name>",
        )
    ]


@pytest.mark.parametrize(
    ("items", "column"), (("source rows, def rows", 31), ("def rows, source rows", 28))
)
def test_an_ambiguous_name_hints_the_def_import_whatever_comes_first(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], items: str, column: int
) -> None:
    exporter = (
        DEFS.replace("export def pos,", "export def rows, def pos,")
        + "def rows(x: Int) -> Bool:\n    return x > 5\n"
    )
    importer = f'from "a.pietto" import {items}\n' + _query("rows(amount)")
    assert _check(tmp_path, capsys, {"a.pietto": exporter, "b.pietto": importer}) == [
        (
            "PIE-S2706",
            "b.pietto",
            1,
            column,
            "Import binding name is ambiguous: rows; import def rows as <name>",
        )
    ]


@pytest.mark.parametrize("declared", (True, False))
def test_a_module_exports_its_own_def_beside_an_imported_source_of_its_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], declared: bool
) -> None:
    middle = 'from "a.pietto" import source rows\nexport def rows, source rows\n'
    if declared:
        middle += "def rows(x: Int) -> Bool:\n    return x > 1\n"
    importer = 'from "m.pietto" import def rows as r, source rows\n' + _query(
        "r(amount)"
    )
    assert _check(
        tmp_path, capsys, {"a.pietto": DEFS, "m.pietto": middle, "b.pietto": importer}
    ) == (
        []
        if declared
        else [
            (
                "PIE-S2704",
                "m.pietto",
                2,
                12,
                "Invalid imported export candidate: def rows; rows is a source",
            )
        ]
    )


def test_an_unknown_export_of_a_def_is_refused_at_the_export(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    exporter = DEFS.replace("export def pos,", "export def pos, def nope,")
    importer = 'from "a.pietto" import def pos, source rows\n' + _query("pos(amount)")
    assert _check(tmp_path, capsys, {"a.pietto": exporter, "b.pietto": importer}) == [
        ("PIE-S2704", "a.pietto", 1, 21, "Unknown export binding: def nope")
    ]


@pytest.mark.parametrize(
    ("call", "hint"),
    (
        (
            "pos(amount)",
            'pos is a def exported by a.pietto: import it with from "a.pietto" '
            "import def pos",
        ),
        (
            "helper(amount) > 1",
            "helper is a def declared but not exported by a.pietto: export it "
            'there with export def helper, then import it with from "a.pietto" '
            "import def helper",
        ),
        # A qualified call is told to call the imported name.
        (
            "a.pos(amount)",
            'pos is a def exported by a.pietto: import it with from "a.pietto" '
            "import def pos, then call pos(...)",
        ),
    ),
)
def test_an_unknown_function_says_how_to_import_the_def_of_another_module(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], call: str, hint: str
) -> None:
    importer = 'from "a.pietto" import source rows\n' + _query(call)
    name = call.partition("(")[0]
    assert _check(tmp_path, capsys, {"a.pietto": DEFS, "b.pietto": importer}) == [
        ("PIE-S2103", "b.pietto", 4, 11, f"Unknown function: {name}; {hint}")
    ]


@pytest.mark.parametrize(
    ("imports", "call", "hint"),
    (
        # An imported def is a near name of the importer's call.
        ('from "a.pietto" import def pos, source rows\n', "poz(amount)", "pos"),
        # A def of a module that the call's module does not import is none: the
        # call could not name it.
        ('from "a.pietto" import source rows\n', "poz(amount)", None),
        # An imported def as near as a builtin leaves no one guess.
        ('from "a.pietto" import def lowx, source rows\n', 'lowe(note) == "x"', None),
        ('from "a.pietto" import source rows\n', 'lowe(note) == "x"', "lower"),
    ),
)
def test_a_near_name_counts_the_defs_the_calls_module_declares_or_imports(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    imports: str,
    call: str,
    hint: str | None,
) -> None:
    defs = (
        DEFS.replace("export def pos,", "export def pos, def lowx,").replace(
            "    amount: Int\n", "    amount: Int\n    note: Text\n"
        )
        + "def lowx(s: Text) -> Text:\n    return trim(s)\n"
    )
    name = call.partition("(")[0]
    message = f"Unknown function: {name}" + (
        f"; did you mean `{hint}`?" if hint else ""
    )
    assert _check(
        tmp_path, capsys, {"a.pietto": defs, "b.pietto": imports + _query(call)}
    ) == [("PIE-S2103", "b.pietto", 4, 11, message)]


def test_call_errors_are_at_the_call_and_def_errors_at_the_def_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    importer = 'from "a.pietto" import def pos as p, source rows\n'
    assert _check(
        tmp_path,
        capsys,
        {"a.pietto": DEFS, "b.pietto": importer + _query("p(amount, id)")},
    ) == [
        (
            "PIE-S2395",
            "b.pietto",
            4,
            11,
            "Invalid arguments for def p: expected 1, got 2",
        )
    ]
    (tmp_path / "project").rename(tmp_path / "count")
    assert _check(
        tmp_path, capsys, {"a.pietto": DEFS, "b.pietto": importer + _query('p("x")')}
    ) == [
        (
            "PIE-S2395",
            "b.pietto",
            4,
            11,
            "Invalid argument for def p at position 1 (x): expected Int, got Text",
        )
    ]
    # A def with an error of its own is reported once, at the def; its
    # importers are not inlined and add nothing.
    (tmp_path / "project").rename(tmp_path / "type")
    assert _check(
        tmp_path,
        capsys,
        {
            "a.pietto": DEFS.replace("return x > 0", "return x + True"),
            "b.pietto": importer + _query("p(amount)"),
            "c.pietto": importer + _query("p(id)").replace("query q", "query r"),
        },
    ) == [
        (
            "PIE-S2105",
            "a.pietto",
            7,
            12,
            "Invalid operands for operator +: expected numeric operands",
        )
    ]


@pytest.mark.parametrize(
    ("broken", "through"), (("bad", False), ("pos", False), ("bad", True))
)
def test_a_def_error_in_one_module_hides_none_of_its_importers_own(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], broken: str, through: bool
) -> None:
    # The imported def or another def of its module fails; the importer's own
    # def errors are still reported, while a call of the failed def, and a
    # def that calls it, add nothing.
    declaring = (
        DEFS + "def bad(x: Int) -> Int:\n    return x + True\n"
        if broken == "bad"
        else DEFS.replace("return x > 0", "return x + True")
    )
    head = 'from "a.pietto" import def pos, source rows\n'
    files = {"a.pietto": declaring}
    if through:
        files["m.pietto"] = 'from "a.pietto" import def pos\nexport def pos\n'
        head = 'from "m.pietto" import def pos\nfrom "a.pietto" import source rows\n'
    files["b.pietto"] = (
        head
        + "def twice(x: Int) -> Bool:\n    return pos(x) and pos(x + 1)\n"
        + "def neg(x: Int) -> Bool:\n    return x - True\n"
        + _query("pos(amount) and twice(id) and neg(amount) and pos(1, 2)")
    )
    assert _check(tmp_path, capsys, files) == [
        (
            "PIE-S2105",
            "a.pietto",
            11 if broken == "bad" else 7,
            12,
            "Invalid operands for operator +: expected numeric operands",
        ),
        (
            "PIE-S2105",
            "b.pietto",
            head.count("\n") + 4,
            12,
            "Invalid operands for operator -: expected numeric operands",
        ),
    ]


def _balanced(leaves: int) -> str:
    return (
        "x" if leaves == 1 else f"({_balanced(leaves // 2)} + {_balanced(leaves // 2)})"
    )


@pytest.mark.parametrize("imported", (True, False))
def test_an_expansion_over_the_size_bound_is_refused_at_the_call(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], imported: bool
) -> None:
    big = f"def big(x: Int) -> Int:\n    return {_balanced(64)}\n"
    head = 'from "a.pietto" import source rows\nfrom "s.pietto" import def big\n'
    files = (
        {"s.pietto": "export def big\n" + big, "b.pietto": head}
        if imported
        else {"b.pietto": head.splitlines(keepends=True)[0] + big}
    )
    files["b.pietto"] += _query(f"big({' + '.join(['amount'] * 9)}) > 0")
    line = 5 if imported else 6
    assert _check(tmp_path, capsys, {"a.pietto": DEFS, **files}) == [
        (
            "PIE-S2399",
            "b.pietto",
            line,
            11,
            "The expansion of def big has 1151 expression nodes nested 15 deep; an "
            "expansion, with its arguments, has at most 1000 nodes nested at most "
            "64 deep",
        )
    ]


def test_the_expansions_of_a_project_are_counted_together(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Each module is far below the limit and each call within its own 1000 nodes."""
    big = f"def big(x: Int) -> Int:\n    return {_balanced(256)}\n"
    items = "".join(f"        v{i} = big(amount) + big(amount)\n" for i in range(495))
    head = 'from "a.pietto" import source rows\n' + big
    query = f"query q:\n    from rows\n    select:\n{items}"
    files = {"a.pietto": DEFS, "b.pietto": head + query, "c.pietto": head + query}
    assert _check(tmp_path, capsys, files) == [
        (
            "PIE-S2399",
            "c.pietto",
            492,
            16,
            "With the expansion of def big, the def, max and min calls and the check "
            "conditions of this input add more than 1000000 expression nodes, the most "
            "that one file or project may add",
        )
    ]


def test_a_def_imported_along_an_import_cycle_is_blocked(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # The cycle is reported; neither call is inlined, and neither adds an
    # unknown function or argument error.
    declaring = DEFS.replace(
        "export def pos, source rows",
        'export def pos, source rows\nfrom "b.pietto" import def neg',
    )
    importer = (
        'from "a.pietto" import def pos, source rows\n'
        "export def neg\n"
        "def neg(x: Int) -> Bool:\n    return pos(0 - x)\n" + _query("neg(amount)")
    )
    assert _check(tmp_path, capsys, {"a.pietto": declaring, "b.pietto": importer}) == [
        (
            "PIE-S2703",
            "b.pietto",
            1,
            6,
            "Module import cycle detected: a.pietto -> b.pietto -> a.pietto",
        )
    ]


LABEL = (
    "export def label, shape Row, source lhs, source rhs\n"
    "shape Row:\n"
    "    id: Int\n"
    "    name: Text\n"
    "    row_key = unique(id)\n"
    'source lhs: Row = postgres.table("lhs")\n'
    'source rhs: Row = postgres.table("rhs")\n'
    "def label(x: Text) -> Text:\n"
    '    return concat(x, "!")\n'
)
LABEL_IMPORT = 'from "a.pietto" import def label, shape Row, source lhs, source rhs\n'
CONCAT_DEF = "def concat(x: Text) -> Text:\n    return lower(x)\n"
CONCAT_CONSTRAINT = 'constraint concat(x: Text) -> Bool:\n    return x == ""\n'
LABEL_QUERY = "query q:\n    from lhs\n    where {}\n    select:\n        id\n"


@pytest.mark.parametrize(
    "files",
    (
        {
            "b.pietto": LABEL_IMPORT
            + CONCAT_DEF
            + LABEL_QUERY.format("label(name) == concat(name)")
        },
        {
            "b.pietto": LABEL_IMPORT
            + CONCAT_CONSTRAINT
            + LABEL_QUERY.format('label(name) == "a!"')
        },
        {
            "b.pietto": LABEL_IMPORT
            + "derive concat(x: Text) -> Text:\n    return lower(x)\n"
            + LABEL_QUERY.format('label(name) == "a!"')
        },
        {
            "b.pietto": LABEL_IMPORT
            + "relationship concat(a: Row, b: Row): a.id == b.id\n"
            + LABEL_QUERY.format('label(name) == "a!"')
        },
        # A local def that calls the imported one, and a relationship whose
        # body calls it, expanded at the join.
        {
            "b.pietto": LABEL_IMPORT
            + CONCAT_DEF
            + "def shout(x: Text) -> Text:\n    return label(concat(x))\n"
            + LABEL_QUERY.format('shout(name) == "a!"')
        },
        {
            "b.pietto": LABEL_IMPORT
            + CONCAT_DEF
            + "relationship Same(a: Row, b: Row):\n"
            "    a.id == b.id and label(a.name) == b.name\n"
            "query q:\n    from lhs\n    inner join rhs on Same(lhs, rhs)\n"
            "    select:\n        id = lhs.id\n"
        },
        # Re-exported by a module that declares its own `concat` too.
        {
            "m.pietto": 'from "a.pietto" import def label as tag\nexport def tag\n'
            + CONCAT_DEF,
            "b.pietto": 'from "a.pietto" import source lhs\n'
            'from "m.pietto" import def tag\n'
            + CONCAT_CONSTRAINT
            + LABEL_QUERY.format('tag(name) == "a!"'),
        },
    ),
)
def test_an_imported_def_keeps_the_builtin_concat_its_module_bound(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], files: dict[str, str]
) -> None:
    # The body is bound once, in a.pietto: an importer's own callable
    # `concat` does not take its `concat` call.
    assert _check(tmp_path, capsys, {"a.pietto": LABEL, **files}) == []


@pytest.mark.parametrize(
    ("declared", "condition", "expected"),
    (
        (
            CONCAT_CONSTRAINT,
            'label(name) == "a!" and concat(name, name) == "x"',
            (
                "PIE-S2103",
                35,
                "Unknown function: concat; concat is a constraint, which cannot be "
                "called; write a `def` instead",
            ),
        ),
        (
            CONCAT_DEF,
            'label(name) + name == "a!"',
            (
                "PIE-S2105",
                11,
                "Invalid operands for operator +: expected numeric operands; string "
                "concatenation is not supported yet",
            ),
        ),
    ),
)
def test_the_importer_text_keeps_its_own_concat(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    declared: str,
    condition: str,
    expected: tuple[str, int, str],
) -> None:
    code, column, message = expected
    importer = LABEL_IMPORT + declared + LABEL_QUERY.format(condition)
    assert _check(tmp_path, capsys, {"a.pietto": LABEL, "b.pietto": importer}) == [
        (code, "b.pietto", 6, column, message)
    ]


@pytest.mark.parametrize("stopped", (False, True))
def test_a_local_def_never_collides_with_an_import_of_another_kind(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], stopped: bool
) -> None:
    # Also when an error elsewhere stops the check before semantic analysis.
    importer = (
        'from "a.pietto" import source rows, def pos\n'
        "def rows(x: Int) -> Bool:\n    return x > 1\n"
        + _query("rows(amount) and pos(id)")
    )
    files = {"a.pietto": DEFS, "b.pietto": importer}
    if stopped:
        files["c.pietto"] = "def bad(x: Int) -> Int:\n    return x + True\n"
    assert _check(tmp_path, capsys, files) == (
        [
            (
                "PIE-S2105",
                "c.pietto",
                2,
                12,
                "Invalid operands for operator +: expected numeric operands",
            )
        ]
        if stopped
        else []
    )


MODEL = "deps/model"
MODEL_TARGET = "package:example/model/a.pietto"
CROSS_IMPORT = f'from "{MODEL_TARGET}" import def pos, source rows\n'


def _root(files: dict[str, str], *dependencies: str) -> _TreePackage:
    return _package(".", "app", files, dependencies or (MODEL,))


@pytest.mark.parametrize(
    "packages",
    (
        (
            _package(MODEL, "model", {"a.pietto": DEFS}),
            _root({"b.pietto": CROSS_IMPORT + _query("pos(amount)")}),
        ),
        # Two edges to one package are one candidate.
        (
            _package(MODEL, "model", {"a.pietto": DEFS}),
            _root({"b.pietto": CROSS_IMPORT + _query("pos(amount)")}, MODEL, MODEL),
        ),
        # A re-export through a middle package, renamed on the way.
        (
            _package(MODEL, "model", {"a.pietto": DEFS}),
            _package(
                "deps/mid",
                "mid",
                {
                    "m.pietto": f'from "{MODEL_TARGET}" import def pos as positive, '
                    "source rows\nexport def positive, source rows\n"
                },
                (MODEL,),
            ),
            _root(
                {
                    "b.pietto": 'from "package:example/mid/m.pietto" import def positive, '
                    "source rows\n" + _query("positive(amount)")
                },
                "deps/mid",
            ),
        ),
        # Each package's `shop.pietto` keeps its own def: the root's takes Text.
        (
            _package(MODEL, "model", {"shop.pietto": DEFS}),
            _root(
                {
                    "shop.pietto": 'export def pos\ndef pos(x: Text) -> Bool:\n    return x == "a"\n',
                    "b.pietto": 'from "shop.pietto" import def pos as text_pos\n'
                    'from "package:example/model/shop.pietto" import def pos, source rows\n'
                    + _query('pos(amount) and text_pos("a")'),
                }
            ),
        ),
    ),
    ids=("direct", "duplicate-edges", "re-export", "two-shops"),
)
def test_a_def_crosses_packages_by_its_package_target(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    packages: tuple[_TreePackage, ...],
) -> None:
    assert _check_packages(tmp_path, capsys, *packages) == []


def test_every_kind_crosses_packages(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # The relationship's own owner crosses the eighth kind.
    model = (
        "export type Amount, enum Tier, shape Row, source rows, table big, "
        "query small, def pos\n"
        "type Amount = Int\nenum Tier: gold, silver\n"
        "shape Row:\n    id: Int\n    amount: Amount\n    tier: Tier\n"
        'source rows: Row = postgres.table("rows")\n'
        "def pos(x: Int) -> Bool:\n    return x > 0\n"
        "table big:\n    from rows\n    where amount > 10\n    select:\n        id\n"
        "query small:\n    from rows\n    where amount < 10\n    select:\n        id\n"
    )
    importer = (
        f'from "{MODEL_TARGET}" import type Amount, enum Tier, shape Row, '
        "source rows, table big, query small, def pos\n"
        "shape Mine:\n    id: Int\n    amount: Amount\n    tier: Tier\n"
        'source mine: Mine = postgres.table("mine")\n'
        'source theirs: Row = postgres.table("theirs")\n'
        + _query("pos(amount)")
        + "query from_big:\n    from big\n    select:\n        id\n"
        "query from_small:\n    from small\n    select:\n        id\n"
        "query mine_rows:\n    from mine\n    select:\n        id\n        tier\n"
        "query their_rows:\n    from theirs\n    select:\n        id\n"
    )
    assert (
        _check_packages(
            tmp_path,
            capsys,
            _package(MODEL, "model", {"a.pietto": model}),
            _root({"b.pietto": importer}),
        )
        == []
    )


def test_two_dependencies_exporting_one_name_are_ambiguous(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # The schema-2 case above across two package edges: no winner.
    other = "export def pos\ndef pos(x: Int) -> Bool:\n    return x > 1\n"
    importer = (
        CROSS_IMPORT
        + 'from "package:example/other/c.pietto" import def pos\n'
        + _query("pos(amount)")
    )
    assert _check_packages(
        tmp_path,
        capsys,
        _package(MODEL, "model", {"a.pietto": DEFS}),
        _package("deps/other", "other", {"c.pietto": other}),
        _root({"b.pietto": importer}, MODEL, "deps/other"),
    ) == [
        (
            "PIE-S2706",
            "b.pietto",
            1,
            28 + len(MODEL_TARGET) - len("a.pietto"),
            "Import binding name is ambiguous: pos; import def pos as <name>",
        )
    ]


def test_each_failed_cross_package_def_import_is_reported_at_its_item_and_none_wins(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # The schema-2 case above across a package edge: each row is that case's,
    # its message naming the package target.
    importer = (
        f'from "{MODEL_TARGET}" import (\n'
        "    def helper,\n"
        "    def pos,\n"
        "    def pos as concat,\n"
        "    def pos as Float,\n"
        "    def pos as round,\n"
        "    def pos as rel,\n"
        "    source rows,\n"
        ")\n"
        "constraint pos(x: Int) -> Bool:\n    return x > 2\n"
        "relationship rel(a: Row, b: Row): a.id == b.id\n" + _query("missing > 0")
    )
    collision = "Import binding collides with a local declaration"
    assert _check_packages(
        tmp_path,
        capsys,
        _package(MODEL, "model", {"a.pietto": DEFS}),
        _root({"b.pietto": importer}),
    ) == [
        (
            "PIE-S2705",
            "b.pietto",
            2,
            9,
            "Imported declaration is private or not exported: def helper from "
            f'"{MODEL_TARGET}"',
        ),
        ("PIE-S2706", "b.pietto", 3, 9, f"{collision}: pos; import def pos as <name>"),
        ("PIE-S2706", "b.pietto", 7, 16, f"{collision}: rel; import def pos as <name>"),
        *(
            (
                "PIE-S2398",
                "b.pietto",
                line,
                5,
                f"Import binding {name} has the name of a built-in function; a def "
                "cannot shadow one",
            )
            for line, name in ((4, "concat"), (5, "Float"), (6, "round"))
        ),
    ]


_SPELLING = (
    "An import path is the path of a module in the importing package, or "
    "package:NAMESPACE/NAME/PATH for a module of a direct dependency, with / "
    "separators"
)


@pytest.mark.parametrize(
    ("target", "suggestion"),
    (
        # A dependency of a dependency, the importer's own package and a
        # project-relative path name no module, although each file exists.
        (MODEL_TARGET, None),
        ("package:example/app/b.pietto", None),
        ("deps/mid/m.pietto", None),
        ("package:example/mid/b.pietto", None),
        # No part is normalized, case-folded or completed.
        ("package:", None),
        ("package:/", None),
        ("package:example/mid", None),
        ("package:example/mid/", None),
        ("package:/example/mid/m.pietto", None),
        ("package:example/mid/M.pietto", "package:example/mid/m.pietto"),
        ("package:Example/mid/m.pietto", "package:example/mid/m.pietto"),
        ("package:example/mid/m", "package:example/mid/m.pietto"),
        ("package:example/mid/./m.pietto", "package:example/mid/m.pietto"),
        ("package:example/mid/../mid/m.pietto", "package:example/mid/m.pietto"),
        ("package:example\\mid\\m.pietto", "package:example/mid/m.pietto"),
        ("package:example/mid/m.pietto/", "package:example/mid/m.pietto"),
        ("package:example//mid/m.pietto", "package:example/mid/m.pietto"),
        ("m.pietto", "package:example/mid/m.pietto"),
        ("./m.pietto", "package:example/mid/m.pietto"),
    ),
)
def test_a_package_target_names_a_module_of_a_direct_dependency_only(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    suggestion: str | None,
) -> None:
    # The root declares mid twice; mid depends on model and re-exports its def.
    written = target.replace("\\", "\\\\")
    message = f'Unresolved module import target: "{written}"'
    if suggestion is not None:
        message += f'; did you mean "{suggestion}"? {_SPELLING}'
    assert _check_packages(
        tmp_path,
        capsys,
        _package(MODEL, "model", {"a.pietto": DEFS}),
        _package(
            "deps/mid",
            "mid",
            {"m.pietto": CROSS_IMPORT + "export def pos, source rows\n"},
            (MODEL,),
        ),
        _root(
            {
                "b.pietto": f'from "{written}" import def pos, source rows\n'
                + _query("pos(amount)")
            },
            "deps/mid",
            "deps/mid",
        ),
    ) == [("PIE-S2701", "b.pietto", 1, 6, message)]


def test_a_package_target_two_dependencies_spell_binds_neither(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # namespace a/b, name c and namespace a, name b/c both spell package:a/b/c/.
    target = "package:a/b/c/x.pietto"
    assert _check_packages(
        tmp_path,
        capsys,
        _package("deps/one", "c", {"x.pietto": DEFS}, namespace="a/b"),
        _package("deps/two", "b/c", {"x.pietto": DEFS}, namespace="a"),
        _root(
            {
                "b.pietto": f'from "{target}" import def pos, source rows\n'
                + _query("pos(amount)")
            },
            "deps/one",
            "deps/two",
        ),
    ) == [
        (
            "PIE-S2701",
            "b.pietto",
            1,
            6,
            f'Unresolved module import target: "{target}"; more than one direct '
            "dependency has that module: namespace='a/b', name='c', "
            "version='1.0.0' and namespace='a', name='b/c', version='1.0.0'",
        )
    ]


def test_a_def_imported_from_a_cycle_inside_a_package_is_blocked(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # Package edges cannot form a cycle, so a module cycle lies inside one
    # package; it is named by project-relative paths.
    first = (
        DEFS.replace(
            "export def pos, source rows", "export def pos, source rows, shape Row"
        )
        + 'from "c2.pietto" import shape Other\n'
    )
    second = (
        'from "c1.pietto" import shape Row\nexport shape Other\n'
        "shape Other:\n    id: Int\n"
    )
    assert _check_packages(
        tmp_path,
        capsys,
        _package(MODEL, "model", {"c1.pietto": first, "c2.pietto": second}),
        _root(
            {
                "b.pietto": 'from "package:example/model/c1.pietto" import def pos, '
                "source rows\n" + _query("pos(amount)")
            }
        ),
    ) == [
        (
            "PIE-S2703",
            "deps/model/c2.pietto",
            1,
            6,
            "Module import cycle detected: deps/model/c1.pietto -> "
            "deps/model/c2.pietto -> deps/model/c1.pietto",
        )
    ]


def test_a_def_error_in_a_dependency_fails_the_root_once_at_the_def(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert _check_packages(
        tmp_path,
        capsys,
        _package(
            MODEL,
            "model",
            {"a.pietto": DEFS.replace("return x > 0", "return x + True")},
        ),
        _root({"b.pietto": CROSS_IMPORT + _query("pos(amount)")}),
    ) == [
        (
            "PIE-S2105",
            "deps/model/a.pietto",
            7,
            12,
            "Invalid operands for operator +: expected numeric operands",
        )
    ]


@pytest.mark.parametrize(
    "text",
    (
        CROSS_IMPORT,
        f'from "{MODEL_TARGET}" import (\n    def pos,\n    source rows,\n)\n',
    ),
)
def test_fmt_keeps_a_package_target_as_written(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], text: str
) -> None:
    formatted = text + "\n" + _query("pos(amount)")
    path = tmp_path / "b.pietto"
    # Bytes, not text: Windows' text mode would write CRLF, which fmt keeps.
    path.write_bytes((text + _query("pos(amount)")).encode())
    assert cli.main(["fmt", str(path)]) == 0
    assert capsys.readouterr().out == formatted
    path.write_bytes(formatted.encode())
    assert cli.main(["fmt", "--check", str(path)]) == 0


@pytest.mark.parametrize("name", ("def pos", "source region"))
def test_an_unknown_import_names_the_near_export_of_its_kind(
    tmp_path: Path, name: str
) -> None:
    """The name that the hint gives imports, and the query of the import emits."""
    importer = (
        'from "main.pietto" import def pos, source region\n'
        "query q:\n    from region\n    where pos(r_regionkey)\n    select r_name\n"
    )
    root = contract.project(tmp_path, "postgres")
    main = (root / "main.pietto").read_text(encoding="utf-8")
    (root / "main.pietto").write_text(
        f"export def pos, source region, source nation\n{main}"
        "def pos(x: Int) -> Bool:\n    return x > 0\n",
        encoding="utf-8",
    )
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    assert contract.draft(root, "postgres", "--from", snapshot, "--write").code == 0

    def emit(text: str) -> dict:
        (root / "b.pietto").write_text(text, encoding="utf-8")
        return cli_public.run(
            *("emit-sql", "--project", root, "--module", "b.pietto", "--kind", "query"),
            *("--name", "q", "--dialect", "postgres", "--format", "json"),
            *("--emission-contract", "contract.json"),
        ).json

    refused = emit(importer.replace(name, f"{name}z", 1))["diagnostics"][0]
    assert (refused["code"], refused["message"]) == (
        "PIE-S2705",
        f'Unknown imported declaration: {name}z from "main.pietto"; '
        f"did you mean `{name.split()[1]}`?",
    )
    assert emit(importer)["status"] == "VERIFIED"
