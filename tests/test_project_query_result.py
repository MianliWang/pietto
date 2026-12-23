from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path
from typing import cast

import pytest

import _pietto_semantic_public as single_file
from _pietto_semantic_relationship_rows import MODULES, ROWS
from _pietto_sql_emission import SINGLE_FILE

import pietto.cli as cli


SPEC = (
    Path(__file__).resolve().parents[1]
    / "docs/spec/phase63-slice13-completed-project-semantic-result-public-check-boundaries-v1.md"
)
PROJECT_JSON_KEYS = (
    "schema_version",
    "command",
    "mode",
    "ok",
    "project",
    "inputs",
    "diagnostics",
    "cli_errors",
    "result",
)
FALLBACK_FAILURE_SOURCE = """query bad:
    from missing
    select:
        id
query downstream:
    from bad
    select:
        id
"""


def _project(root: Path, source: str, *, schema_version: int = 2) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (root / "main.pietto").write_text(source, encoding="utf-8")
    return root


def test_explicit_project_cli_renders_completed_failure_in_text_and_json(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(tmp_path / "cli-failure", FALLBACK_FAILURE_SOURCE)

    assert cli.main(["check", "--project", str(root)]) == 1
    text = capsys.readouterr()
    assert text.out == ""
    assert text.err == "main.pietto:2:5 PIE-S2301 error: Unknown relation: missing\n"

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    document = _read_json(capsys)
    assert tuple(document) == PROJECT_JSON_KEYS
    assert document["ok"] is False
    diagnostics = cast(list[dict[str, object]], document["diagnostics"])
    assert tuple(item["code"] for item in diagnostics) == ("PIE-S2301",)
    assert document["result"] == {
        "check": {
            "files_total": 1,
            "files_ok": 0,
            "files_with_errors": 1,
        }
    }


def test_explicit_project_cli_shares_the_comparison_family_check(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(
        tmp_path / "cli-comparison",
        "shape Row:\n"
        "    id: Int\n"
        'source rows: Row = postgres.table("app.rows")\n'
        "query result:\n"
        "    from rows\n"
        '    where id == "x"\n'
        "    select:\n"
        "        id\n",
    )

    assert cli.main(["check", "--project", str(root)]) == 1
    text = capsys.readouterr()
    assert text.out == ""
    assert text.err == (
        "main.pietto:6:11 PIE-S2105 error: Invalid operands for operator ==: "
        "expected comparable operands, got Int and Text; compare a number with a "
        "number, such as an unquoted literal\n"
    )


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            '    where name like "a!"\n    select:\n        id\n',
            "main.pietto:7:11 PIE-S2105 error: Invalid operands for operator like: "
            "expected a pattern that does not end in the escape character ! "
            "(write !! for a literal !)\n",
        ),
        (
            '\n    let p = "a!"\n    where name like p\n    select:\n        id\n',
            "main.pietto:9:11 PIE-S2105 error: Invalid operands for operator like: "
            "expected a pattern that does not end in the escape character ! "
            "(write !! for a literal !)\n",
        ),
        (
            '\n    let p = "a!"\n    select:\n        id\n        m = name like p\n',
            "main.pietto:11:13 PIE-S2105 error: Invalid operands for operator like: "
            "expected a pattern that does not end in the escape character ! "
            "(write !! for a literal !)\n",
        ),
        (
            "\n"
            '    let p = "a!"\n'
            "    let m = name like p\n"
            "    where m\n"
            "    select:\n"
            "        id\n",
            "main.pietto:9:13 PIE-S2105 error: Invalid operands for operator like: "
            "expected a pattern that does not end in the escape character ! "
            "(write !! for a literal !)\n",
        ),
        (
            "    select:\n        id\n        c = Float(None)\n",
            "main.pietto:9:13 PIE-S2105 error: Invalid cast from null to Float: "
            "only Int-to-Float conversion is supported\n",
        ),
    ],
    ids=(
        "like-literal",
        "like-let-where",
        "like-let-select",
        "like-let-binding",
        "cast-null",
    ),
)
def test_explicit_project_check_refuses_like_escape_and_null_cast(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected: str,
) -> None:
    root = _project(
        tmp_path / "q1",
        "shape Row:\n"
        "    id: Int\n"
        "    name: Text\n"
        'source rows: Row = postgres.table("app.rows")\n'
        "query result:\n"
        "    from rows\n" + body,
    )

    # Before: like "a!" through a let and cast(null) passed or gave PIE-S2333.
    assert cli.main(["check", "--project", str(root)]) == 1
    text = capsys.readouterr()
    assert text.out == ""
    assert text.err == expected


_LIKE_PATTERN = (
    "PIE-S2105 error: Invalid operands for operator like: expected a pattern "
    "that does not end in the escape character ! (write !! for a literal !)\n"
)
_UNAVAILABLE = (
    "main.pietto:5:1 PIE-S2333 error: Project relation semantic completion is "
    "unavailable: result; a None output has no type in a project: select a typed "
    "value that may be None instead, such as `x if test else None` with a typed "
    "`x`, or a field of a typed VALUES let\n"
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "\n    let n = None\n    select:\n        id\n        f = n\n",
            _UNAVAILABLE,
        ),
        (
            "\n    let n = None\n    select:\n        id\n        n\n",
            _UNAVAILABLE,
        ),
        (
            '\n    let m = name like "a!"\n    select:\n        id\n        mm = m\n',
            "main.pietto:8:13 " + _LIKE_PATTERN,
        ),
        (
            "\n"
            '    let p = "a!"\n'
            "    let m = name like p\n"
            "    select:\n"
            "        id\n"
            "        mm = m\n",
            "main.pietto:9:13 " + _LIKE_PATTERN,
        ),
        (
            "\n"
            "    let n = None\n"
            "    let c = Float(n)\n"
            "    select:\n"
            "        id\n"
            "        cc = c\n",
            "main.pietto:9:13 PIE-S2105 error: Invalid cast from null to Float: "
            "only Int-to-Float conversion is supported\n",
        ),
        (
            "\n"
            '    let p = "a!"\n'
            "    let n = None\n"
            "    select:\n"
            "        id\n"
            "        m = name like p\n",
            "main.pietto:12:13 " + _LIKE_PATTERN,
        ),
        (
            "\n"
            "    let n = None\n"
            "    let n = 1\n"
            "    select:\n"
            "        id\n"
            "        a = n\n",
            "main.pietto:9:5 PIE-S2604 error: Duplicate query local name: n\n",
        ),
        (
            "\n    let f = zz\n    select:\n        id\n        g = f\n",
            "main.pietto:8:13 PIE-S2102 error: Unknown field: zz\n",
        ),
        (
            "\n    let n = 1\n    let n = 2\n    select:\n        id\n        f = n\n",
            "main.pietto:9:5 PIE-S2604 error: Duplicate query local name: n\n",
        ),
        (
            "\n"
            "    let n = None\n"
            "    select:\n"
            "        id\n"
            "        f = n\n"
            "        g = zz\n"
            "        h = rows.n\n",
            "main.pietto:12:13 PIE-S2102 error: Unknown field: zz\n"
            "main.pietto:13:13 PIE-S2102 error: Unknown field: rows.n\n",
        ),
    ],
    ids=(
        "unknown-type-aliased",
        "unknown-type-unaliased",
        "own-error",
        "own-error-through-let",
        "null-cast-through-let",
        "like-pattern-let-beside-untyped-let",
        "duplicate-untyped-let",
        "unknown-name-in-let",
        "duplicate-let",
        "other-names-stay-unknown",
    ),
)
def test_explicit_project_select_read_of_an_untyped_let_is_not_an_unknown_field(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected: str,
) -> None:
    root = _project(
        tmp_path / "q1",
        "shape Row:\n"
        "    id: Int\n"
        "    name: Text\n"
        'source rows: Row = postgres.table("app.rows")\n'
        "query result:\n"
        "    from rows\n" + body,
    )

    # Before: each read of the let was also PIE-S2102 "Unknown field".
    assert cli.main(["check", "--project", str(root)]) == 1
    text = capsys.readouterr()
    assert text.out == ""
    assert text.err == expected


def test_explicit_project_select_test_of_an_untyped_let_completes(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # `n is None` over `let n = None` is a Bool, as in a single file, so its
    # relation completes; project SQL refuses the untyped NULL it reads.
    root = _project(
        tmp_path / "q1",
        "shape Row:\n"
        "    id: Int\n"
        "    name: Text\n"
        'source rows: Row = postgres.table("app.rows")\n'
        "query result:\n"
        "    from rows\n"
        "\n    let n = None\n    select:\n        id\n        f = n is None\n",
    )

    assert cli.main(["check", "--project", str(root)]) == 0
    assert capsys.readouterr().err == (
        "main.pietto:11:13 PIE-S2385 warning: Project SQL emission is "
        "unavailable because `f` reads an untyped all-None value; this warning "
        "does not change check's exit status, but emit-sql will refuse this "
        "relation.\n"
    )


def test_explicit_project_order_keys_follow_the_name_rule_after_select(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(
        tmp_path / "order-names",
        "shape AccountRow:\n    id: Int\n    name: Text\n"
        "    account_key = unique(id)\n"
        "shape EventRow:\n    id: Int\n    account_id: Int\n"
        "    kind: Text\n"
        'source accounts: AccountRow = postgres.table("accounts")\n'
        'source events: EventRow = postgres.table("events")\n'
        "query renamed:\n    from events\n    select id, label = lower(kind)\n"
        "    order by label\n"
        "query shadowed:\n    from events\n    select id, kind = lower(kind)\n"
        "    order by kind\n"
        "query joined_output:\n    from events\n"
        "    inner join accounts on events.account_id == accounts.id\n"
        "    select id = events.id, who = accounts.name\n    order by who\n"
        "query joined_shadow:\n    from events\n"
        "    inner join accounts on events.account_id == accounts.id\n"
        "    select id = events.id, kind = lower(events.kind)\n    order by kind\n"
        "query joined_let:\n    from events\n"
        "    inner join accounts on events.account_id == accounts.id\n"
        "    let who = accounts.name\n    select id = events.id, who\n"
        "    order by who\n",
    )
    ambiguous = (
        "PIE-S2102 error: Ambiguous field: kind is both the input field "
        "events.kind and a SELECT output; write events.kind, or give the output "
        "another name\n"
    )

    # Before: both `kind` keys silently sorted by the input field, and `who`
    # after a JOIN said an ORDER BY key cannot name a SELECT output. A key that
    # names only an output passes without JOIN inputs; project SQL does not yet
    # order by one.
    assert cli.main(["check", "--project", str(root)]) == 1
    text = capsys.readouterr()
    assert text.out == ""
    assert text.err == (
        f"main.pietto:18:14 {ambiguous}"
        "main.pietto:23:14 PIE-S2102 error: Unknown field: who; a project relation "
        "with JOIN inputs cannot order by a SELECT output yet (compute it in an "
        "earlier query, or in a `let` block where it reads a header parameter, and order "
        "by it in a query that reads that one with `from`)\n"
        f"main.pietto:28:14 {ambiguous}"
    )


_SPEC_JOIN = "    let p = oth\n\n    inner join p on src.id == p.ref\n"
_UNSUPPORTED_WINDOW = "PIE-S2103 error: Unsupported window computation for function"


def test_explicit_project_window_specification_read_of_a_computed_let(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A PARTITION BY or ORDER BY name of a scalar `let` binding whose value is
    computed from input fields reads that value without JOIN inputs, selected
    (`plain`) and in QUALIFY (`hidden`); with JOIN inputs and grouped it is
    refused as that value written in its place is, at the window call; a
    binding that names a field stays a field (`alias`)."""

    root = _project(
        tmp_path / "windows",
        """shape S:
    id: Int
    t: Text | None
    u: Text
    s_key = unique(id)
shape O:
    oid: Int
    ref: Int | None
    label: Text | None
    o_key = unique(oid)
source src: S = postgres.table("app.src")
source oth: O = postgres.table("app.oth")
table plain:
    from src

    let k = lower(t)
    select:
        id
        r = first_value(u) window(
            order by
                k)
table joined:
    from src
"""
        + _SPEC_JOIN
        + """
    let k = lower(p.label)
    select:
        id = src.id
        r = first_value(src.u) window(
            partition by
                k
            order by
                src.id)
table alias:
    from src
"""
        + _SPEC_JOIN
        + """
    let k = p.label
    select:
        id = src.id
        r = first_value(src.u) window(
            order by
                k)
query grouped:
    from src

    let k = lower(t)
    group by:
        k
    select:
        k
        n = count()
        r = rank() window(
            order by
                k)
query hidden:
    from src

    let k = lower(t)
    select:
        id
    qualify:
        row_number() window(
            order by
                k
        ) <= 3
query hidden_joined:
    from src
"""
        + _SPEC_JOIN
        + """
    let k = lower(src.t)
    select:
        id = src.id
    qualify:
        row_number() window(
            order by
                k
        ) <= 3
query inline:
    from src
    select:
        id
        r = row_number() window(order by lower(t))
query inline_hidden:
    from src
    select:
        id
    qualify row_number() window(order by lower(t)) <= 3
""",
    )

    # The inline row keys are valid in SELECT and QUALIFY.
    assert cli.main(["check", "--project", str(root)]) == 1
    text = capsys.readouterr()
    assert text.out == ""
    order = "window order expression must be a direct field"
    assert text.err == (
        f"main.pietto:31:13 {_UNSUPPORTED_WINDOW} first_value: window partition "
        "expression must be a direct field\n"
        f"main.pietto:57:13 {_UNSUPPORTED_WINDOW} rank: {order}\n"
        f"main.pietto:81:9 {_UNSUPPORTED_WINDOW} row_number: {order}\n"
    )


_NEVER_TRUE = "comparison with null is never true"


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    where age == None\n    select:\n        id\n",
            f"main.pietto:7:11 PIE-S2105 error: Invalid operands for operator ==: "
            f"{_NEVER_TRUE}; write `is None` instead\n",
        ),
        (
            "    where None != age\n    select:\n        id\n",
            f"main.pietto:7:11 PIE-S2105 error: Invalid operands for operator !=: "
            f"{_NEVER_TRUE}; write `is not None` instead\n",
        ),
        (
            "    select:\n        id\n        f = age >= None\n",
            f"main.pietto:9:13 PIE-S2105 error: Invalid operands for operator >=: "
            f"{_NEVER_TRUE}\n",
        ),
        (
            "\n"
            "    let nothing = None\n"
            "    let f = age < nothing\n"
            "    where f\n"
            "    select:\n"
            "        id\n",
            f"main.pietto:9:13 PIE-S2105 error: Invalid operands for operator <: "
            f"{_NEVER_TRUE}\n",
        ),
        (
            "    where None <= age <= None\n    select:\n        id\n",
            f"main.pietto:7:11 PIE-S2105 error: Invalid operands for operator between: "
            f"{_NEVER_TRUE}\n",
        ),
        (
            "    where age not in (None)\n    select:\n        id\n",
            f"main.pietto:7:11 PIE-S2105 error: Invalid operands for operator not in: "
            f"{_NEVER_TRUE}; write `is not None` instead\n",
        ),
    ],
    ids=("where-eq", "where-ne", "select", "let", "between", "not-in"),
)
def test_explicit_project_check_refuses_comparison_with_null(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected: str,
) -> None:
    root = _project(
        tmp_path / "null-comparison",
        "shape Row:\n"
        "    id: Int\n"
        "    age: Int | None\n"
        'source rows: Row = postgres.table("app.rows")\n'
        "query result:\n"
        "    from rows\n" + body,
    )

    # Before: each passed check, or the SELECT one gave PIE-S2333.
    assert cli.main(["check", "--project", str(root)]) == 1
    text = capsys.readouterr()
    assert text.out == ""
    assert text.err == expected


def test_project_and_single_file_checks_agree_on_alias_comparison_operands(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(
        tmp_path / "alias-comparison",
        "type Age = Int\n"
        "type Years = Age\n"
        "type Tag = Text\n"
        "shape Row:\n"
        "    id: Int\n"
        "    age: Age\n"
        "    years: Years\n"
        "    tag: Tag\n"
        'source rows: Row = postgres.table("app.rows")\n'
        "query by_where:\n"
        "    from rows\n"
        '    where years == "x"\n'
        "    select:\n"
        "        id\n"
        "query by_select:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        '        flag = age == "x"\n'
        "query by_let:\n"
        "    from rows\n"
        "\n"
        "    let bad = tag > 5\n"
        "    where bad\n"
        "    select:\n"
        "        id\n"
        "query same_family:\n"
        "    from rows\n"
        '    where years >= age and tag == "x"\n'
        "    select:\n"
        "        id\n",
    )

    def facts(document: dict[str, object]) -> list[tuple[object, ...]]:
        diagnostics = cast(list[dict[str, object]], document["diagnostics"])
        return [
            (
                item["code"],
                item["severity"],
                item["message"],
                cast(dict[str, object], item["location"])["line"],
                cast(dict[str, object], item["location"])["column"],
            )
            for item in diagnostics
        ]

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    project = facts(_read_json(capsys))
    assert cli.main(["check", str(root / "main.pietto"), "--format", "json"]) == 1
    single_file = facts(_read_json(capsys))
    message = "Invalid operands for operator {}: expected comparable operands, got {}"
    number = "Int and Text; compare a number with a number, such as an unquoted literal"
    text = "Text and Int; compare a Text with a Text, such as a quoted literal"
    expected = [
        ("PIE-S2105", "error", message.format("==", number), 12, 11),
        ("PIE-S2105", "error", message.format("==", number), 19, 16),
        ("PIE-S2105", "error", message.format(">", text), 23, 15),
    ]
    assert project == expected
    assert single_file == expected


_NO_GROUP = "`having` requires GROUP BY"
_COUNT_IN_SATISFYING = (
    "Aggregate count() is not allowed in having clause; "
    "use it only as a direct aliased select projection; `having` reads it by the name its select item gives it in a query with `group by`, such as `having total > 0` after `total = count(x)`"
)


def _public_facts(items: object) -> list[tuple[object, ...]]:
    return [
        (
            item["code"],
            item["severity"],
            item["message"],
            cast(dict[str, object], item["location"])["line"],
            cast(dict[str, object], item["location"])["column"],
        )
        for item in cast(list[dict[str, object]], items)
    ]


_CHAIN_HEAD = (
    "shape Item:\n"
    "    id: Int\n"
    'source a: Item = postgres.table("a")\n'
    'source b: Item = postgres.table("b")\n'
    "def dbl(v: Int) -> Int | None: return v + v\n"
    "query q:\n"
    "    from a\n"
)
_CROSS = "    cross join b\n"
_SELECT_A = "    select:\n        id = a.id\n"
_QUALIFY = _SELECT_A + "    qualify:\n        "
CHAIN_CHECKS = {
    # A1-F1: each inner operand is its own occurrence in every reader.
    "join_select": (_CROSS + "    select x = 0 < a.id < 10\n", []),
    "join_where": (_CROSS + "    where 0 < a.id < b.id\n" + _SELECT_A, []),
    "join_on": ("    inner join b on a.id < b.id < 10\n" + _SELECT_A, []),
    "qualify": (_QUALIFY + "0 < row_number() window(order by a.id) < 3\n", []),
    "join_qualify": (
        _CROSS + _QUALIFY + "0 < row_number() window(order by a.id) < 3\n",
        [],
    ),
    "any_operand": (
        _CROSS + "    select x = False == any(z.id > a.id for z in b) == True\n",
        [],
    ),
    "def_call_operand": ("    select x = 0 < dbl(id) < 10\n", []),
    # An error in an inner operand is reported once, before analysis too.
    "unknown_operand": (
        _CROSS + "    select x = 0 < a.id < nope < 10\n",
        [("PIE-S2102", "error", "Unknown field: nope", 9, 27)],
    ),
    "def_call_check": (
        "    select x = 0 < dbl(1, 2) < 10\n",
        [
            (
                "PIE-S2395",
                "error",
                "Invalid arguments for def dbl: expected 1, got 2",
                8,
                20,
            )
        ],
    ),
    "any_check": (
        _QUALIFY + "False == any(z.id > 0 for z in b) == True\n",
        [("PIE-S2334", "error", "ANY is not supported in this context", 11, 18)],
    ),
}


@pytest.mark.parametrize(("body", "expected"), CHAIN_CHECKS.values(), ids=CHAIN_CHECKS)
def test_project_and_single_file_checks_agree_on_comparison_chains(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected: list[tuple[object, ...]],
) -> None:
    root = _project(tmp_path / "chain", _CHAIN_HEAD + body)

    # Before, the project check raised for the JOIN select, WHERE and unknown
    # operand, both QUALIFY chains and the any operand (the single-file check
    # too for that one), and both checks reported the def and ANY errors twice.
    code = 1 if expected else 0
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == code
    assert _public_facts(_read_json(capsys)["diagnostics"]) == expected
    assert cli.main(["check", str(root / "main.pietto"), "--format", "json"]) == code
    assert _public_facts(_read_json(capsys)["diagnostics"]) == expected


_ROW = 'shape Row:\n    id: Int\nsource rows: Row = postgres.table("rows")\n'
_ARITY = "Invalid arguments for constructor Float: expected 1, got 2"
CHAIN_ONCE_IN_TEXT_ORDER = {
    "relationship_before_a_chain": (
        _ROW
        + "relationship Broken(row: Row):\n    0 < Float(1, 2) < 10\n"
        + "query q:\n    from rows\n    select ok = 0 < id < 10\n",
        5,
        9,
    ),
    "query_before_a_relationship_chain": (
        "relationship First(row: Row):\n    row.id > 0\n"
        + _ROW
        + "query q:\n    from rows\n    select ok = 0 < Float(1, 2) < 10\n"
        + "relationship Later(row: Row):\n    0 < row.id < 10\n",
        8,
        21,
    ),
}


@pytest.mark.parametrize("schema_version", (1, 2))
@pytest.mark.parametrize(
    ("source", "line", "column"),
    CHAIN_ONCE_IN_TEXT_ORDER.values(),
    ids=CHAIN_ONCE_IN_TEXT_ORDER,
)
def test_a_chain_operand_error_beside_a_relationship_is_reported_once(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    source: str,
    line: int,
    column: int,
    schema_version: int,
) -> None:
    """A project of either schema version, as a single file, reports an
    error in a chain operand once also when a declaration of another kind
    after it holds a chain; it reported it twice."""
    root = _project(tmp_path / "chain", source, schema_version=schema_version)
    expected = [("PIE-S2104", "error", _ARITY, line, column)]
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    assert _public_facts(_read_json(capsys)["diagnostics"]) == expected
    assert cli.main(["check", str(root / "main.pietto"), "--format", "json"]) == 1
    assert _public_facts(_read_json(capsys)["diagnostics"]) == expected


def test_a_chain_operand_error_is_reported_once_in_each_module(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Each module places the repeated text of its own declarations in text
    order, and two modules that repeat the same text each report its error."""
    root = _project(
        tmp_path / "modules",
        'from "models.pietto" import (\n    shape Row,\n    source rows,\n)\n'
        "relationship Small(row: Row):\n    0 < Float(1, 2) < 10\n"
        "query r:\n    from rows\n    select ok = 0 < id < 10\n",
    )
    (root / "models.pietto").write_text(
        "export (\n    shape Row,\n    source rows,\n)\n"
        + _ROW
        + "relationship Broken(row: Row):\n    0 < Float(1, 2) < 10\n"
        + "query q:\n    from rows\n    select ok = 0 < id < 10\n",
        encoding="utf-8",
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    diagnostics = cast(
        list[dict[str, dict[str, object]]], _read_json(capsys)["diagnostics"]
    )
    assert [
        (item["location"]["path"], item["location"]["line"], item["code"])
        for item in diagnostics
    ] == [("main.pietto", 6, "PIE-S2104"), ("models.pietto", 9, "PIE-S2104")]


def test_project_and_single_file_checks_refuse_frame_offsets_alike(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # Both checks reject invalid ROWS, GROUPS and RANGE offsets in selected,
    # JOIN and QUALIFY windows; before, the project passed ROWS and GROUPS.
    # A well-typed RANGE offset also gives the single-file emission warning.
    root = _project(
        tmp_path / "frame-offsets",
        "shape Order:\n"
        "    id: Int\n"
        "    customer_id: Int\n"
        "    amount: Int | None\n"
        "shape Customer:\n"
        "    id: Int\n"
        "    name: Text\n"
        'source orders: Order = postgres.table("orders")\n'
        'source customers: Customer = postgres.table("customers")\n'
        "relationship order_customer(order: Order, customer: Customer):\n"
        "    order.customer_id == customer.id\n"
        "query named:\n"
        "    from orders\n"
        "\n"
        "    let k = 2\n"
        "    select:\n"
        "        id\n"
        "        a = last_value(amount) window(\n"
        "            order by id\n"
        "            range nonexistent preceding)\n"
        "        b = last_value(amount) window(\n"
        "            order by id\n"
        '            range "abc" preceding)\n'
        "        c = last_value(amount) window(\n"
        "            order by id\n"
        "            range between k preceding and 2 following)\n"
        "query joined:\n"
        "    from orders\n"
        "    let customer = customers\n"
        "    inner join customer on order_customer(orders, customer)\n"
        "    select:\n"
        "        order_id = orders.id\n"
        "        d = last_value(orders.amount) window(\n"
        "            order by orders.id\n"
        "            range -1 preceding)\n"
        "        e = last_value(orders.amount) window(\n"
        "            order by orders.id\n"
        '            rows between "x" preceding and current row)\n'
        "        f = last_value(orders.amount) window(\n"
        "            order by orders.id\n"
        "            groups between -1 preceding and current row)\n"
        "query joined_qualified:\n"
        "    from orders\n"
        "    let customer = customers\n"
        "    inner join customer on order_customer(orders, customer)\n"
        "    select:\n"
        "        order_id = orders.id\n"
        "    qualify:\n"
        "        last_value(orders.amount) window(\n"
        "            order by orders.id\n"
        "            rows between 1.5 preceding and current row) > 0\n"
        "query qualified:\n"
        "    from orders\n"
        "    select:\n"
        "        id\n"
        "        rn = row_number() window(\n"
        "            order by id)\n"
        "    qualify:\n"
        "        coalesce(last_value(amount) window(\n"
        "            order by id\n"
        "            range 1.5 preceding)\n"
        "        , 0) > rn\n",
    )

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    project = _public_facts(_read_json(capsys)["diagnostics"])
    assert cli.main(["check", str(root / "main.pietto"), "--format", "json"]) == 1
    single_file = _public_facts(_read_json(capsys)["diagnostics"])
    refusals = [
        (
            "PIE-S2104",
            "error",
            f"Invalid window frame for function last_value: {unit} offsets must "
            "be nonnegative integer literals up to 9223372036854775807",
            line,
            column,
        )
        for unit, line, column in (
            ("RANGE", 18, 13),
            ("RANGE", 21, 13),
            ("RANGE", 33, 13),
            ("ROWS", 36, 13),
            ("GROUPS", 39, 13),
            ("ROWS", 49, 9),
            ("RANGE", 59, 18),
        )
    ]
    assert single_file == [
        *refusals[:2],
        (
            "PIE-S2385",
            "warning",
            "Single-file SQL emission is unavailable because this RANGE window "
            "frame has an offset; this warning does not change check's exit "
            "status, but emit-sql will refuse this relation.",
            24,
            13,
        ),
        *refusals[2:],
    ]
    assert project == refusals


def test_project_and_single_file_checks_refuse_decimal_quotient_uses_alike(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # Before: a single file passed every query, and the project passed
    # `where a / 2` and gave a bare PIE-S2333 for the SELECT uses. A quotient
    # with a Decimal operand has no type yet but is a number, so a use that
    # takes no number is refused alike, and a use beside numbers passes.
    root = _project(
        tmp_path / "decimal-quotient",
        "shape Row:\n"
        "    id: Int\n"
        "    a: Decimal(10, 2)\n"
        'source rows: Row = postgres.table("app.rows")\n'
        "query by_where:\n"
        "    from rows\n"
        "    where a / 2\n"
        "    select:\n"
        "        id\n"
        "query by_let:\n"
        "    from rows\n"
        "\n"
        "    let q = a / 2 + 1\n"
        "    where q\n"
        "    select:\n"
        "        id\n"
        "query by_select:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        '        p = a / 2 - "x"\n'
        "        l = lower(a / 2)\n"
        '        c = a / 2 == "x"\n'
        '        i = a / 2 in ("x", "y")\n'
        '        o = coalesce("x", a / 2)\n'
        '        z = coalesce("x", a / 2, None)\n'
        "query accepted:\n"
        "    from rows\n"
        "    where a / 2 > 1 and (a / 2) % 2.5 > 0\n"
        "    select:\n"
        "        id\n",
    )

    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    project = _public_facts(_read_json(capsys)["diagnostics"])
    assert cli.main(["check", str(root / "main.pietto"), "--format", "json"]) == 1
    single_file = _public_facts(_read_json(capsys)["diagnostics"])
    where = "Expected Bool expression in where clause"
    operands = "Invalid operands for operator {}: expected {} operands"
    expected = [
        ("PIE-S2202", "error", where, 7, 11),
        ("PIE-S2202", "error", where, 14, 11),
        ("PIE-S2105", "error", operands.format("-", "numeric"), 21, 13),
        (
            "PIE-S2104",
            "error",
            "Invalid argument type for function lower at position 1: "
            "expected Text, got numeric",
            22,
            13,
        ),
        ("PIE-S2105", "error", operands.format("==", "comparable"), 23, 13),
        (
            "PIE-S2105",
            "error",
            operands.format("in", "same canonical membership"),
            24,
            13,
        ),
        *(
            (
                "PIE-S2104",
                "error",
                "Invalid argument types for function coalesce: expected same "
                "canonical type",
                line,
                13,
            )
            for line in (25, 26)
        ),
    ]
    assert project == expected
    assert single_file == expected


def test_project_refuses_satisfying_without_group_by_in_every_no_join_body(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(
        tmp_path / "no-group-satisfying-bodies",
        "shape Row:\n"
        "    id: Int\n"
        "    key: Int | None\n"
        'source rows: Row = postgres.table("rows")\n'
        'source others: Row = postgres.table("others")\n'
        "query both:\n"
        "    union all:\n"
        "        from rows\n"
        "        from others\n"
        "query set_reader:\n"
        "    from both\n"
        "    select:\n"
        "        a = both.id\n"
        "    having:\n"
        "        a > 0\n"
        "query seed:\n"
        "    values(id: Int):\n"
        "        1\n"
        "query values_reader:\n"
        "    from seed\n"
        "    select:\n"
        "        a = seed.id\n"
        "    having:\n"
        "        count() > 0\n"
        "query joined:\n"
        "    from rows\n"
        "    let o = others\n"
        "\n"
        "    inner join o on rows.id == o.id\n"
        "    select:\n"
        "        a = rows.id\n"
        "query joined_reader:\n"
        "    from joined\n"
        "    select:\n"
        "        a = joined.a\n"
        "    having:\n"
        "        a > 0\n"
        "query let_body:\n"
        "    let w1:\n"
        "        from rows\n"
        "        select:\n"
        "            a = rows.id\n"
        "        having:\n"
        "            a > 0\n"
        "    from w1\n"
        "    select:\n"
        "        a\n"
        "query let_reader:\n"
        "    let w2:\n"
        "        from rows\n"
        "        select:\n"
        "            id\n"
        "    from w2\n"
        "    select:\n"
        "        a = w2.id\n"
        "    having:\n"
        "        a > 0\n"
        "query distinct_rows:\n"
        "    from rows\n"
        "    select distinct:\n"
        "        a = rows.id\n"
        "    having:\n"
        "        a > 0\n"
        "query ordered:\n"
        "    from rows\n"
        "    select:\n"
        "        a = rows.id\n"
        "    having:\n"
        "        a > 0\n"
        "    order by:\n"
        "        a asc\n"
        "    limit 3\n"
        "query downstream:\n"
        "    from ordered\n"
        "    select:\n"
        "        a\n",
    )
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    document = _read_json(capsys)
    assert document["ok"] is False
    assert _public_facts(document["diagnostics"]) == [
        ("PIE-S2323", "error", _NO_GROUP, 14, 5),
        ("PIE-S2308", "error", _COUNT_IN_SATISFYING, 24, 9),
        ("PIE-S2323", "error", _NO_GROUP, 36, 5),
        # A reader of a relation that fails (let_body of w1, downstream of
        # ordered) follows its error and reports nothing of its own.
        ("PIE-S2323", "error", _NO_GROUP, 43, 9),
        ("PIE-S2323", "error", _NO_GROUP, 56, 5),
        ("PIE-S2323", "error", _NO_GROUP, 62, 5),
        ("PIE-S2323", "error", _NO_GROUP, 68, 5),
    ]


def test_satisfying_without_group_by_beside_parameters_and_table_functions(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Header parameters and generate_series inputs reach the same refusal."""
    root = _project(
        tmp_path / "no-group-satisfying-phase70",
        "shape Row:\n"
        "    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query param_plain(low: Int):\n"
        "    from rows\n"
        "    where id > low\n"
        "    select:\n"
        "        a = rows.id\n"
        "    having:\n"
        "        a > low\n"
        "query param_count(low: Int):\n"
        "    from rows\n"
        "    select:\n"
        "        a = rows.id\n"
        "    having:\n"
        "        count() > low\n"
        "query param_let(low: Int):\n"
        "    let w:\n"
        "        from rows\n"
        "        where id > low\n"
        "        select:\n"
        "            a = rows.id\n"
        "        having:\n"
        "            a > low\n"
        "    from w\n"
        "    select:\n"
        "        a\n"
        "query series_plain:\n"
        "    from generate_series(1, 5, 1) as n\n"
        "    select:\n"
        "        a = n\n"
        "    having:\n"
        "        a > 0\n"
        "query series_count:\n"
        "    from generate_series(1, 5, 1) as n\n"
        "    select:\n"
        "        a = n\n"
        "    having:\n"
        "        count() > 0\n"
        "query series_let:\n"
        "    let s:\n"
        "        from generate_series(1, 5, 1) as n\n"
        "        select:\n"
        "            a = n\n"
        "        having:\n"
        "            a > 0\n"
        "    from s\n"
        "    select:\n"
        "        a\n",
    )
    (root / "contract.json").write_text("{}", encoding="utf-8")
    # param_let and series_let follow the error of their let.
    expected = [
        ("PIE-S2323", "error", _NO_GROUP, 9, 5),
        ("PIE-S2308", "error", _COUNT_IN_SATISFYING, 16, 9),
        ("PIE-S2323", "error", _NO_GROUP, 23, 9),
        ("PIE-S2323", "error", _NO_GROUP, 32, 5),
        ("PIE-S2308", "error", _COUNT_IN_SATISFYING, 39, 9),
        ("PIE-S2323", "error", _NO_GROUP, 45, 9),
    ]
    assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    assert _public_facts(_read_json(capsys)["diagnostics"]) == expected
    for name in ("param_plain", "series_plain"):
        emit = ["emit-sql", "--project", str(root), "--module", "main.pietto"]
        emit += ["--kind", "query", "--name", name, "--dialect", "postgres"]
        emit += ["--emission-contract", "contract.json", "--format", "json"]
        assert cli.main(emit) == 1
        emitted = _read_json(capsys)
        assert (emitted["status"], emitted["artifact"]) == ("BLOCKED", None)
        assert _public_facts(emitted["diagnostics"]) == expected


def test_spec_records_exact_contract_and_frozen_closure() -> None:
    text = SPEC.read_text(encoding="utf-8")
    for phrase in (
        "ProjectConcreteCompletedSemanticResult",
        "ProjectNonConcreteCompletedSemanticResult",
        "ProjectPhase62VerificationResult",
        "ProjectEffectiveOutputCompletion",
        "PIE-S2333",
        "Project JSON v2",
        "EXPLICIT_MODULES",
        "LEGACY_FLAT",
        "PACKAGE_ROOT",
        "A3/M7/D0",
        "A3/M14/D0",
        "7/10",
        "mechanical expansion",
        "closed typed visitor",
        "174 -> 175",
        "417 -> 418",
        "Slice 14",
    ):
        assert phrase in text


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.endswith("\n")
    return cast(dict[str, object], json.loads(captured.out))


def _project_diagnostics(
    tmp_path: Path, source: str
) -> list[tuple[str, str, int, int]]:
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        cli.main(
            ["check", "--project", str(_project(tmp_path, source)), "--format", "json"]
        )
    return [
        (
            item["code"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in json.loads(out.getvalue())["diagnostics"]
    ]


def test_readers_follow_a_producer_that_reports_only_its_fallback(
    tmp_path: Path,
) -> None:
    # A producer that fails with its own PIE-S2333 is a reported failure too:
    # neither its JOIN reader nor that reader's reader adds a fallback.
    source = (
        "shape Row:\n    id: Int\n"
        'source items: Row = postgres.table("items")\n'
        "query b:\n    from items\n    select:\n        bid = id\n"
        "        bad = abs(id + (-None))\n"
        "query q:\n    from items\n    let o = b\n"
        "    inner join o on items.id == o.bid\n    select:\n        id = items.id\n"
        "query r:\n    from q\n    select:\n        id\n"
    )
    assert _project_diagnostics(tmp_path, source) == [
        ("PIE-S2333", "Project relation semantic completion is unavailable: b", 4, 1)
    ]


def test_a_long_chain_of_failed_relations_reports_its_root_error(
    tmp_path: Path,
) -> None:
    # Each relation reads the one declared after it, and the last one has an
    # unknown field: whether a relation follows a reported failure is decided
    # without recursion, so the chain is longer than the recursion limit
    # allows (before: PIE-S2006 in place of the error).
    depth = 520
    source = (
        "shape Row:\n    id: Int\n"
        'source items: Row = postgres.table("items")\n'
        + "".join(
            f"table t{index}:\n    from t{index - 1}\n    select:\n        id\n"
            for index in range(depth - 1, 0, -1)
        )
        + "table t0:\n    from items\n    select:\n        id\n        v = nosuch\n"
    )
    diagnostics = _project_diagnostics(tmp_path, source)
    assert [(code, message) for code, message, _, _ in diagnostics] == [
        ("PIE-S2102", "Unknown field: nosuch")
    ]


@pytest.mark.parametrize("name", tuple(ROWS))
def test_table_and_query_row_arguments_check_as_in_a_single_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    source, expected = ROWS[name]
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (tmp_path / "main.pietto").write_text(source, encoding="utf-8")
    assert cli.main(["check", "--project", str(tmp_path)]) == (1 if expected else 0)
    lines = capsys.readouterr().err.splitlines()
    if name == "shape_unique":
        # A project refuses the repeated rows at the relation, as it does
        # for the same `on` written out.
        assert lines == [
            "main.pietto:31:1 PIE-S2333 error: Project relation semantic "
            "completion is unavailable: result (an aggregate may read rows "
            "repeated by JOIN s; two-level route: group a first query by a unique key of each input the aggregate reads and by every other field that query selects, select an aggregate such as `count()` in it too, then aggregate in a second query that reads `from` it)"
        ]
    else:
        assert lines == [
            f"main.pietto:{line}:{column} {code} error: {message}"
            for code, message, line, column in expected
        ]


@pytest.mark.parametrize("name", tuple(MODULES))
def test_table_and_query_rows_bind_across_modules(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """An imported query's row and a local query's row over an imported
    source bind by their columns; an enum of another module with the same
    name is another type, named with its module."""
    files, expected = MODULES[name]
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for path, source in files.items():
        (tmp_path / path).write_text(source, encoding="utf-8")
    assert cli.main(["check", "--project", str(tmp_path)]) == (1 if expected else 0)
    assert capsys.readouterr().err.splitlines() == [
        f"main.pietto:{line}:{column} {code} error: {message}"
        for code, message, line, column in expected
    ]


def test_a_project_names_a_decimal_quotient_that_leaves_its_relation_untyped(
    tmp_path: Path,
) -> None:
    """The way that the message names emits the target's own division as a single file:
    the same source, or the quotient of aggregates written in a later query."""
    head = (
        "shape Row:\n"
        "    id: Int\n"
        "    a: Decimal(10, 2)\n"
        "    b: Decimal(10, 2)\n"
        'source rows: Row = postgres.table("app.rows")\n'
    )
    fields = "query ratio:\n    from rows\n    select id, r = a / b\n"
    grouped = "    from rows\n    group by id\n    select id, "
    quotient = f"query ratio:\n{grouped}r = sum(a) / sum(b)\n"
    staged = (
        f"query sums:\n{grouped}s = sum(a), t = sum(b)\n"
        "query ratio:\n    from sums\n    select id, r = s / t\n"
    )
    # Over JOIN rows a field is read through its input or by its name alone.
    joined = (
        "query other:\n    from rows\n    select other_id = id, c = b\n"
        "query ratio:\n    from rows\n    let o = other\n"
        "    left join o on rows.id == o.other_id\n    select id = rows.id, r = {}\n"
    )
    through, alone = joined.format("rows.a / o.c"), joined.format("a / c")
    step = (
        "select the aggregates in one query, divide them in another that reads it, and "
    )
    for number, (source, first, way, division) in enumerate(
        (
            (fields, "", fields, '"a" / "b"'),
            (quotient, step, staged, '"s" / "t"'),
            (through, "", through, '"rows"."a" / "o"."c"'),
            (alone, "", alone, '"rows"."a" / "o"."c"'),
        )
    ):
        root = _project(tmp_path / f"decimal-division{number}", head + source)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
        assert [
            (d["code"], d["message"]) for d in json.loads(out.getvalue())["diagnostics"]
        ] == [
            (
                "PIE-S2333",
                "Project relation semantic completion is unavailable: ratio; a `/` that "
                "reads a Decimal has no result type in a project; for the target's own "
                f"division, {first}{SINGLE_FILE}",
            )
        ]
        assert division in single_file.sql(head + way)["ratio"]
    # A single file refuses the quotient of two aggregates in one item too.
    assert single_file.run("emit-sql", head + quotient, "--dialect", "postgres")[0] == 1


@pytest.mark.parametrize(
    ("value", "other"),
    (
        ("c", "`v`, Decimal(12, 2)"),
        (
            "c + 1",
            "`v`, a computed Decimal, whose digits a set operation does not read",
        ),
    ),
)
def test_a_set_operand_type_refusal_names_both_types(
    tmp_path: Path, value: str, other: str
) -> None:
    root = _project(
        tmp_path / "set-decimals",
        "shape Row:\n"
        "    id: Int\n"
        "    a: Decimal(10, 2)\n"
        "    c: Decimal(12, 2)\n"
        'source rows: Row = postgres.table("app.rows")\n'
        "query left:\n    from rows\n    select id, v = a\n"
        f"query right:\n    from rows\n    select id, v = {value}\n"
        "query both:\n    union all left, right\n",
    )
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        assert cli.main(["check", "--project", str(root), "--format", "json"]) == 1
    assert [
        (d["code"], d["message"]) for d in json.loads(out.getvalue())["diagnostics"]
    ] == [
        (
            "PIE-S2343",
            "Set operand 2, field 2 requires exact compatible types and validated "
            "identical Decimal precision/scale; operand 1 has `v`, Decimal(10, 2), "
            f"and this one {other}.",
        )
    ]
