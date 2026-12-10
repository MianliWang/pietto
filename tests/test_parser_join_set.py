"""Phase-64 syntax retention, negative admission and existing boundary laws."""

from __future__ import annotations

import pytest
from pathlib import Path
import json

import _pietto_cli_public as cli_public
import pietto.cli as cli

from pietto.parser_api import parse_source


BASE = """shape Row:
    id: Int
source lhs: Row = postgres.table("lhs")
source rhs: Row = postgres.table("rhs")
relationship link(l: Row, r: Row):
    l.id == r.id
"""


def _join(
    kind: str = "inner", predicate: str | None = None, *, owner: str = "query"
) -> str:
    condition = (
        ""
        if kind == "cross" and predicate is None
        else f" on {predicate or 'lhs.id == r.id'}"
    )
    return (
        BASE + f"{owner} result:\n"
        "    from lhs\n"
        "    let r = rhs\n"
        f"    {kind} join r{condition}\n"
        "    select:\n"
        "        id = lhs.id\n"
    )


@pytest.mark.parametrize(("kind", "negation"), (("semi", ""), ("anti", "not ")))
def test_semi_and_anti_joins_are_retired_for_any_filters(
    kind: str, negation: str
) -> None:
    result = parse_source(_join(kind), path="joins.pietto")

    assert [
        (item.code, item.location.line, item.location.column, item.suggestion)
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            10,
            5,
            f"Write 'where {negation}any(predicate for r in r)' instead of "
            f"'{kind} join r on predicate'.",
        )
    ]


_AS_REVIEW = "; relationship traversal requires an explicit migration review."


@pytest.mark.parametrize(
    "tail",
    ("\n", ":\n        from lhs\n        on lhs.id == r.id\n", ": on lhs.id == r.id\n"),
)
@pytest.mark.parametrize(
    ("kind", "column", "suggestion"),
    (
        (
            "semi",
            19,
            "Write 'where any(predicate for r in rhs)' instead of "
            "'semi join rhs as r'" + _AS_REVIEW,
        ),
        (
            "anti",
            19,
            "Write 'where not any(predicate for r in rhs)' instead of "
            "'anti join rhs as r'" + _AS_REVIEW,
        ),
        (
            "inner",
            20,
            "Name the input with 'let alias = relation', then write "
            "'inner join alias on predicate'" + _AS_REVIEW,
        ),
        (
            "left",
            19,
            "Name the input with 'let alias = relation', then write "
            "'left join alias on predicate'" + _AS_REVIEW,
        ),
        (
            "right",
            20,
            "Name the input with 'let alias = relation', then write "
            "'right join alias on predicate'" + _AS_REVIEW,
        ),
        (
            "full",
            19,
            "Name the input with 'let alias = relation', then write "
            "'full join alias on predicate'" + _AS_REVIEW,
        ),
        (
            "cross",
            20,
            "Name the input with 'let alias = relation', then write "
            "'cross join alias'" + _AS_REVIEW,
        ),
    ),
)
def test_old_join_bindings_are_refused_at_as_with_their_rewrite(
    kind: str, column: int, suggestion: str, tail: str
) -> None:
    source = (
        BASE + "query result:\n    from lhs\n"
        f"    {kind} join rhs as r{tail}"
        "    select:\n        id = lhs.id\n"
    )
    result = parse_source(source, path="joins.pietto")

    assert [
        (
            item.code,
            item.location.line,
            item.location.column,
            item.message,
            item.suggestion,
        )
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            9,
            column,
            "This spelling is not accepted by the modern syntax. " + suggestion,
            suggestion,
        )
    ]


NEW_SOURCES = (
    _join("inner", "False"),
    _join("left", "link(lhs, r) and False"),
    _join("full"),
    _join("cross"),
    BASE + "query combined:\n    union all:\n        from lhs\n        from rhs\n",
    BASE + "table combined:\n    except:\n        from lhs\n        from lhs\n",
)


def test_scalar_multiline_continuation_is_joined_like_where() -> None:
    on = parse_source(_join("inner", "(lhs.id == r.id\n            and True)"))
    where = parse_source(
        BASE
        + "query q:\n    from lhs\n    where (id == id\n        and True)\n    select:\n        id\n"
    )
    assert on.diagnostics == where.diagnostics == ()


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize("mode", ("loose", "checked", "strict"))
@pytest.mark.parametrize("source", NEW_SOURCES)
def test_public_join_emission_and_set_refusal_follow_dialect_support(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    mode: str,
    source: str,
) -> None:
    path = tmp_path / "main.pietto"
    path.write_text(source.replace("postgres.table", f"{dialect}.table"))
    for command in (
        ["check", str(path), "--format", "json"],
        ["emit-sql", str(path), "--dialect", dialect, "--format", "json"],
    ):
        refused = source in NEW_SOURCES[4:]
        assert cli.main([*command, "--check-mode", mode]) == int(refused)
        captured = capsys.readouterr()
        assert not captured.err
        document = json.loads(captured.out)
        assert document["ok"] is not refused
        if refused:
            assert any(
                d["code"] == "PIE-S2334" and d["severity"] == "error"
                for d in document["diagnostics"]
            )
            assert not document.get("artifacts", [])
        else:
            assert not document["diagnostics"]
            if command[0] == "emit-sql":
                assert len(document["artifacts"]) == 1


def test_contextual_words_do_not_blanket_reject_ordinary_programs(
    tmp_path: Path,
) -> None:
    source = """shape Row:
    distinct: Int
source union: Row = postgres.table("rows")
query except:
    from union
    select:
        distinct
"""
    root = cli_public.project(tmp_path, {"main.pietto": source})
    run = cli_public.run("check", "--project", root, "--format", "json")
    assert (run.code, run.err, run.json["ok"], run.json["diagnostics"]) == (
        0,
        b"",
        True,
        [],
    )


def test_package_root_keeps_its_pre_language_selection_boundary(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "pietto.toml").write_text(
        '''schema_version = 3
[package]
path = "pkg"
namespace = "test"
name = "example"
version = "1.0.0"
sha256 = "'''
        + "a" * 64
        + """"
"""
    )
    (tmp_path / "main.pietto").write_text(NEW_SOURCES[4])
    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 2
    captured = capsys.readouterr()
    assert not captured.err
    document = json.loads(captured.out)
    assert not document["ok"] and document["inputs"] == []
    assert any(
        "package-root project is read by explain --project" in error["message"]
        for error in document["cli_errors"]
    )


@pytest.mark.parametrize("kind", ("inner", "left"))
def test_parenthesized_on_layouts_preserve_the_same_ast(kind: str) -> None:
    short = parse_source(_join(kind, "lhs.id == r.id and r.id > 0"))
    long = parse_source(_join(kind, "(lhs.id == r.id\n        and r.id > 0)"))
    assert short.diagnostics == long.diagnostics == ()


# Blank lines may follow a one-line set body, as they follow a block body.


@pytest.mark.parametrize(
    "predicate",
    [
        "True",
        "any(True)",
        "any(True for x in rows) or any(False for y in rows)",
        "not (any(True for x in rows) and any(False for y in rows))",
        "any(True for x in rows) == True",
    ],
)
def test_modern_inter_join_where_refuses_nonconjunctive_generator_filters(
    predicate: str,
) -> None:
    parsed = parse_source(
        "query q:\n    from orders\n"
        f"    where {predicate}\n"
        "    cross join customers\n    select orders.id\n"
    )
    assert len(parsed.diagnostics) == 1
    assert "only conjunctions" in parsed.diagnostics[0].message
    assert parsed.diagnostics[0].location.line == 3


@pytest.mark.parametrize(
    "expression",
    [
        "any(True for x in rows for y in rows)",
        "any(True for x in rows if x.id > 0 if x.id < 9)",
        "any(True for x in rows, False)",
        "other(True for x in rows, False)",
    ],
)
def test_modern_any_generator_refuses_extra_generator_forms(expression: str) -> None:
    # One `if` and another callee parse; semantic analysis refuses them.
    parsed = parse_source(
        f"query q:\n    from orders\n    where {expression}\n    select orders.id\n"
    )
    assert parsed.diagnostics
