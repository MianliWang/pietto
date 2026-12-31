"""Where MySQL and PostgreSQL SQL writes the binary COLLATE for Text."""

from __future__ import annotations

import json
import re
from pathlib import Path
from time import process_time
from typing import Any

import pytest

import _pietto_cli_public as cli_public
from _pietto_sql_mysql_case import mysql_lower
from pietto.execution import compile_query

SHAPE = (
    "shape Item:\n    id: Int\n    a: Text\n    b: Text | None\n    c: Text\n"
    "    item_key = unique(id)\n"
)
BINARY = {
    "mysql": " COLLATE utf8mb4_0900_bin",
    "postgres": ' COLLATE "C"',
}
# One collation for each of the fields a, b and c.
DECLARED = {
    ("mysql", "binary"): ("utf8mb4_0900_bin",) * 3,
    ("mysql", "one"): ("utf8mb4_0900_ai_ci",) * 3,
    ("mysql", "two"): ("utf8mb4_0900_ai_ci", "utf8mb4_general_ci", "utf8mb4_0900_bin"),
    ("postgres", "binary"): ("C",) * 3,
    ("postgres", "posix"): ("POSIX",) * 3,
    ("postgres", "one"): ("en_US.utf8",) * 3,
    ("postgres", "two"): ("en_US.utf8", "en-US-x-icu", "C"),
}


def _source(family: str) -> str:
    return SHAPE + "".join(
        f'source {name}: Item = {family}.table("app.{name}")\n'
        for name in ("items", "others")
    )


def _short(sql: str) -> str:
    """One line, without quotes and hints, each binary COLLATE as `~`."""
    sql = " ".join(re.sub(r"/\*\+.*?\*/", "", sql).split())
    for text in BINARY.values():
        sql = sql.replace(text, "~")
    return re.sub(r'[`"]', "", sql).replace("app.", "").removesuffix(";")


def _file(directory: Path, body: str) -> str:
    text = _source("mysql") + "table result:\n" + body
    run = cli_public.emit_sql(directory, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    (artifact,) = run.json["artifacts"]
    return _short(artifact["sql"])


def _contract(family: str, collations: tuple[str, ...]) -> dict[str, Any]:
    postgres = family == "postgres"

    def text(collation: str, nullable: bool = False) -> dict[str, Any]:
        return {
            "storage": {"kind": "pg_text"}
            if postgres
            else {"kind": "my_varchar", "length": 64},
            "nullable": nullable,
            "domain": {
                "kind": "text",
                "max_characters": 64,
                "encoding": "UTF8" if postgres else "utf8mb4",
                "collation": collation,
                "padding": "NO PAD",
            },
        }

    fields = {
        "id": {
            "storage": {"kind": "pg_int8" if postgres else "my_bigint"},
            "nullable": False,
            "domain": {"kind": "int_range", "min": "0", "max": "100"},
        },
        "a": text(collations[0]),
        "b": text(collations[1], True),
        "c": text(collations[2]),
    }
    return {
        "format": "pietto.emission-contract.v1",
        "target": {"family": family, "release": "18.7" if postgres else "8.4.13"},
        "sources": [
            {
                "selector": {"module": "main.pietto", "kind": "source", "name": source},
                "relation": {"namespace": "app", "name": source},
                "scan": "relation_rows",
                "fields": [
                    {
                        "ordinal": ordinal,
                        "name": name,
                        "column": name,
                        "representation": value,
                    }
                    for ordinal, (name, value) in enumerate(fields.items())
                ],
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
            for source in ("items", "others")
        ],
        "environment": [
            {"key": key, "scope": "statement", "value": value}
            for key, value in (
                ("client_encoding", "UTF8" if postgres else "utf8mb4"),
                ("operator_environment", "builtin_only"),
                (
                    "identifier_case",
                    "quoted_exact" if postgres else "lower_case_table_names=0",
                ),
            )
        ],
    }


def _emitted(directory: Path, family: str, kind: str) -> dict[str, Any]:
    run = cli_public.run(
        *("emit-sql", "--project", str(directory), "--module", "main.pietto"),
        *("--kind", kind, "--name", "result", "--dialect", family),
        *("--emission-contract", "contract.json", "--format", "json"),
    )
    assert run.code == 0, run.out[:2000]
    assert run.json["status"] == "VERIFIED"
    return run.json


def _compiled(directory: Path, family: str, kind: str) -> None:
    """Compile what `_emitted` emits for a run, whose records their own verifier reads."""
    compile_query(
        directory,
        module="main.pietto",
        kind=kind,
        name="result",
        dialect=family,
        emission_contract="contract.json",
    )


def _project(
    directory: Path, family: str, declared: str, text: str, kind: str = "table"
) -> str:
    """The SQL of `result`, whose module after the sources is `text`."""
    (directory / "pietto.toml").write_text(cli_public.PROJECT_CONFIG)
    (directory / "main.pietto").write_text(_source(family) + text, encoding="utf-8")
    contract = _contract(family, DECLARED[family, declared])
    if "query result(" in text:
        protocol = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}[family]
        contract["environment"].append(
            {"key": "parameter_protocol", "scope": "statement", "value": protocol}
        )
    (directory / "contract.json").write_text(json.dumps(contract))
    return _short(_emitted(directory, family, kind)["sql"])


def _refused(
    directory: Path, family: str, contract: dict[str, Any], text: str, kind: str
) -> list[tuple[str, str, str]]:
    """The code, detail and hint of each blocker of `result`."""
    (directory / "pietto.toml").write_text(cli_public.PROJECT_CONFIG)
    (directory / "main.pietto").write_text(_source(family) + text, encoding="utf-8")
    (directory / "contract.json").write_text(json.dumps(contract))
    run = cli_public.run(
        *("emit-sql", "--project", str(directory), "--module", "main.pietto"),
        *("--kind", kind, "--name", "result", "--dialect", family),
        *("--emission-contract", "contract.json", "--format", "json"),
    )
    assert (run.code, run.json["status"]) == (1, "BLOCKED")
    return [
        (item["code"], item["subject"]["detail"], item["suggestion"])
        for item in run.json["blockers"]
    ]


def _where(condition: str) -> str:
    return f"    from items\n    where {condition}\n    select id\n"


@pytest.mark.parametrize(
    ("body", "written"),
    [
        (_where("a == c"), "WHERE a~ = c~"),
        (_where("a != c"), "WHERE a~ <> c~"),
        (_where("a < c"), "WHERE a~ < c~"),
        (_where('a == "x"'), "WHERE a = 'x'~"),
        (_where('"x" != a'), "WHERE 'x'~ <> a"),
        (_where('a >= "x"'), "WHERE a >= 'x'~"),
        (_where('"f" <= a <= "m"'), "WHERE a BETWEEN 'f'~ AND 'm'~"),
        (_where('c <= a <= "m"'), "WHERE a~ BETWEEN c~ AND 'm'~"),
        (_where('a in ("x", "y")'), "WHERE a IN ('x'~, 'y'~)"),
        (_where('a like "x%"'), "WHERE a LIKE 'x%'~ ESCAPE '!'"),
        (_where('contains(a, "x")'), "WHERE INSTR(a~, 'x') > 0"),
        (
            _where('starts_with(a, "x")'),
            "WHERE LEFT(a, CHAR_LENGTH('x')) = 'x'~",
        ),
        (_where("ends_with(a, c)"), "WHERE RIGHT(a, CHAR_LENGTH(c))~ = c~"),
        (_where("lower(a) == c"), f"WHERE {mysql_lower('a')}~ = c~"),
        ("    from items\n    select id, s = same_value(a, b)\n", "(a~ <=> b~) AS s"),
        ("    from items\n    select id, s = nullif(a, c)\n", "NULLIF(a~, c~) AS s"),
        # A value that is only shown keeps the column's collation.
        ("    from items\n    select s = concat(a, c)\n", "SELECT CONCAT(a, c) AS s"),
        (
            "    from items\n    let other = others\n"
            "    inner join other on items.a == other.c\n    select x = items.id\n",
            "ON items.a~ = other.c~",
        ),
    ],
)
def test_a_mysql_file_compares_text_by_its_bytes(
    tmp_path: Path, body: str, written: str
) -> None:
    assert written in _file(tmp_path, body)


_PARTS = """table parts:
    from others
    inner join more on more.id == others.id
    select:
        id = others.id
        a = more.a
        c = others.c
"""
_KINDS = """table kinds:
    from others
    group by a
    select a, id = max(id)
"""
_OTHERS = 'source more: Item = mysql.table("app.more")\n'


def _by(one: str, other: str, test: str = "=") -> str:
    """An equality of two columns: one test by the bytes, and one for the index of each."""
    return (
        f"{one}~ {test} {other}~ AND {one} {test} UNHEX(HEX({other})) "
        f"AND {other} {test} UNHEX(HEX({one}))"
    )


_KIND = "_pietto_value_1.a"


@pytest.mark.parametrize(
    ("tables", "body", "written"),
    [
        (
            "",
            "    from items\n    inner join others on others.a == items.a\n    select x = items.id\n",
            [f"ON {_by('others.a', 'items.a')}"],
        ),
        (
            "",
            "    from items\n    inner join others on others.a == items.a\n"
            "    inner join more on more.a == others.a\n    select x = items.id\n",
            [
                f"ON {_by('others.a', 'items.a')} INNER",
                f"ON {_by('more.a', 'others.a')}",
            ],
        ),
        (
            "",
            "    from items\n    left join others on others.a == items.a and others.id > items.id\n"
            "    select x = others.id\n",
            [f"ON ({_by('others.a', 'items.a')}) AND (others.id > items.id)"],
        ),
        (
            "",
            "    from items\n    inner join others on same_value(others.a, items.a)\n    select x = items.id\n",
            [f"ON ({_by('others.a', 'items.a', '<=>')})"],
        ),
        (
            "",
            "    from items\n    inner join others on others.a == items.a or others.id == items.id\n"
            "    select x = items.id\n",
            [f"ON ({_by('others.a', 'items.a')}) OR (others.id = items.id)"],
        ),
        # An index serves no value that is computed, and a subquery stands once.
        (
            "",
            "    from items\n    inner join others on others.a == concat(items.a, items.c)\n"
            "    select x = items.id\n",
            [
                "ON others.a~ = CONCAT(items.a, items.c)~ "
                "AND others.a = UNHEX(HEX(CONCAT(items.a, items.c)))"
            ],
        ),
        (
            "",
            "    from items\n    inner join others on others.a == "
            "(items.a if any(z.id == items.id for z in more) else items.c)\n    select x = items.id\n",
            ["ON others.a~ = (CASE WHEN EXISTS", " ELSE items.c END)~"],
        ),
        # No index of another collation has the order of the bytes.
        (
            "",
            "    from items\n    inner join others on others.a in (items.a, items.c)\n    select x = items.id\n",
            ["ON others.a IN (items.a~, items.c~)"],
        ),
        (
            "",
            "    from items\n    inner join others on items.a <= others.a <= items.c\n    select x = items.id\n",
            ["ON others.a BETWEEN items.a~ AND items.c~"],
        ),
        (
            "",
            "    from items\n    inner join others on others.a != items.a and others.id == items.id\n"
            "    select x = items.id\n",
            ["ON (others.a~ <> items.a~) AND"],
        ),
        # A text of two columns can mix two collations, which MySQL compares under neither.
        (
            "table either:\n    from others\n    select id, a = coalesce(a, c)\n",
            "    from items\n    inner join either on either.a == items.a\n    select x = items.id\n",
            ["ON either.a~ = items.a~ AND items.a = UNHEX(HEX(either.a))"],
        ),
        (
            "table either:\n    from others\n    select id, a = coalesce(a, c)\n    order by id\n    limit 9\n",
            "    from items\n    inner join either on either.a == items.a\n    select x = lower(items.a)\n",
            ["ON either.a~ = items.a~ AND items.a = UNHEX(HEX(either.a))"],
        ),
        # A relation that MySQL merges gives its column as it is, but where only an `any` whose rows
        # MySQL stores with a key of one collation compares it.
        (
            _PARTS,
            "    from items\n    left join parts on parts.a == items.a\n    select x = items.id\n",
            ["more.a AS a", f"ON {_by('parts.a', 'items.a')}"],
        ),
        (
            _PARTS,
            _where("any(z.a == items.a for z in parts)"),
            ["more.a~ AS a", f"WHERE {_KIND} = items.a~)"],
        ),
        (
            "",
            _where("any(z.a == items.a for z in others)")
            .replace("where", "inner join more on more.id == items.id\n    where")
            .replace("select id", "select x = items.id"),
            [f"WHERE {_KIND}~ = items.a~)"],
        ),
        (
            "",
            "    from items\n    where any(z.a == items.a for z in others)\n"
            "    inner join more on more.id == items.id\n    select x = items.id\n",
            ["WHERE _pietto_any_1.a~ = items.a~)"],
        ),
        (
            _PARTS,
            _where('any(z.a == items.a and z.a == "x" for z in parts)'),
            ["more.a AS a", f"WHERE ({_KIND}~ = items.a~) AND ({_KIND} = 'x'~)"],
        ),
        (
            _PARTS,
            _where("any(z.a == items.a and z.id != items.id for z in parts)"),
            ["more.a AS a", f"WHERE ({_by(_KIND, 'items.a')}) AND"],
        ),
        (
            _PARTS,
            "    from items\n    select x = 1 if any(z.a == items.a for z in parts) else 0\n",
            ["more.a AS a", f"WHERE {_by(_KIND, 'items.a')})"],
        ),
        # A relation that MySQL stores gives its text with the COLLATE.
        (
            _KINDS,
            "    from kinds\n    let two = kinds\n    inner join two on two.a == kinds.a and two.id == kinds.id\n"
            "    select x = two.id\n",
            [
                "ANY_VALUE(a)~ AS a",
                f"ON ({_by('two.a', 'kinds.a')}) AND (two.id = kinds.id)",
            ],
        ),
        (
            _KINDS
            + "table late:\n    from kinds\n    where id > 3\n    select id, a\n",
            "    from items\n    left join late on late.a == items.a and late.id == items.id\n"
            "    select x = late.id\n",
            [
                "ANY_VALUE(a)~ AS a",
                "a~ AS a FROM kinds",
                "ON (late.a = items.a AND late.a = UNHEX(HEX(items.a)) ",
            ],
        ),
        (
            _KINDS
            + "table late:\n    from kinds\n    where id > 3\n    select id, a\n",
            "    from late\n    let two = late\n    inner join two on two.a == late.a and two.id == late.id\n"
            "    select x = two.id\n",
            [
                "ANY_VALUE(a)~ AS a",
                " a AS a FROM",
                "ON (two.a = late.a AND two.a = UNHEX(HEX(late.a)) ",
            ],
        ),
    ],
)
def test_a_mysql_file_leaves_a_text_the_index_that_finds_its_rows(
    tmp_path: Path, tables: str, body: str, written: list[str]
) -> None:
    """Each comparison is one by the bytes, and MySQL still finds the rows by a key."""
    text = _source("mysql") + _OTHERS + tables + "query result:\n" + body
    run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = _short(run.json["artifacts"][-1]["sql"])
    assert [text for text in written if text not in sql] == [], sql
    # But for a test that stands once, no side is left without its second test.
    assert ("UNHEX" in sql) == any("UNHEX" in text for text in written), sql


def test_each_query_of_a_mysql_file_reads_a_relation_as_its_own_comparisons_need(
    tmp_path: Path,
) -> None:
    """The first statement joins by the text, so the relation gives the column. The second stores
    the rows of an `any`, and needs the COLLATE there."""
    text = (
        _source("mysql")
        + _OTHERS
        + _PARTS
        + "query one:\n    from items\n    left join parts on parts.a == items.a\n"
        "    select x = items.id\nquery two:\n"
        + _where("any(z.a == items.a for z in parts)")
    )
    run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    one, two = (_short(artifact["sql"]) for artifact in run.json["artifacts"][-2:])
    assert "more.a AS a" in one and f"ON {_by('parts.a', 'items.a')}" in one
    assert "more.a~ AS a" in two and f"WHERE {_KIND} = items.a~)" in two
    assert "UNHEX" not in two


def test_mysql_checks_the_key_of_an_any_once_per_condition(tmp_path: Path) -> None:
    """A let can double the number of predicates in each successive line."""

    def seconds(depth: int) -> float:
        lets = "    let p0 = items.id > 0\n" + "".join(
            f"    let p{i + 1} = p{i} and p{i}\n" for i in range(depth)
        )
        body = (
            f"    from items\n{lets}"
            f"    where any(z.a == items.a and p{depth} for z in others)\n"
            "    select a\n"
        )
        start = process_time()
        sql = _file(tmp_path, body)
        used = process_time() - start
        assert sql.count("id > 0") == 2**depth
        return used

    # Eight times as many predicates. Allow for the 1/64 s clock on Windows.
    assert seconds(12) < 24 * max(1 / 64, *(seconds(9) for _ in range(3)))


@pytest.mark.parametrize("negative", ["", "not "])
@pytest.mark.parametrize(
    "bounds",
    ["z.a > items.a and z.a < items.c", "items.a <= z.a and items.c > z.a"],
)
def test_mysql_text_range_keeps_exact_bounds_beside_the_index_lookup(
    tmp_path: Path, negative: str, bounds: str
) -> None:
    """CHAR can index '  !' as '' under a two-character prefix and 'a ' as 'a'."""
    sql = _file(tmp_path, _where(f"{negative}any({bounds} for z in others)"))
    assert f"{_KIND} >= REGEXP_SUBSTR(LEFT(items.a, 255), '^[^[:cntrl:] ]*')~" in sql
    assert f"{_KIND} <= REPLACE(items.c, ' ', '!')~" in sql
    for test in bounds.split(" and "):
        exact = test.replace("z.a", _KIND + "~").replace("items.a", "items.a~")
        exact = exact.replace("items.c", "items.c~")
        assert exact in sql
        assert sql.index(exact) < sql.index("REGEXP_SUBSTR")


def test_mysql_range_lookup_stays_in_its_branch(tmp_path: Path) -> None:
    """A pair outside the range can still match the other key."""
    predicate = "(z.a > items.a and z.a <= items.c) or z.id == items.id"
    sql = _file(tmp_path, _where(f"any({predicate} for z in others)"))
    first, other = sql.split(" OR ", 1)
    assert f"{_KIND}~ <= items.c~" in first
    assert "REGEXP_SUBSTR" in first and "REPLACE" in first
    assert ".id = items.id" in other


@pytest.mark.parametrize("computed", [True, False])
@pytest.mark.parametrize(
    ("predicate", "operator"),
    [("pair.a == last.a", "="), ("same_value(pair.a, last.a)", "<=>")],
)
def test_mysql_derived_column_keeps_the_origin_of_its_text(
    tmp_path: Path, computed: bool, predicate: str, operator: str
) -> None:
    """COALESCE can have two collations. Wrapping it before a RIGHT JOIN cannot resolve them."""
    value = "coalesce(items.b, others.b)" if computed else "items.b"
    text = (
        _source("mysql") + _OTHERS + 'source last: Item = mysql.table("app.last")\n'
        "table pair:\n    from items\n    left join others on items.id == others.id\n"
        f"    select id = items.id, a = {value}\n"
        "query result:\n    from pair\n    left join more on pair.id == more.id\n"
        f"    right join last on {predicate}\n    select x = pair.id, y = last.id\n"
    )
    run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = _short(run.json["artifacts"][-1]["sql"])
    port = re.search(r"pair\.a AS (\w+)", sql)
    assert port, sql
    name = port[1]
    assert f"{name}~ {operator} last.a~" in sql
    assert f"last.a {operator} UNHEX(HEX(" in sql
    assert (f"{name} {operator} UNHEX(HEX(last.a))" in sql) is not computed


@pytest.mark.parametrize("letters", ["lower", "upper"])
@pytest.mark.parametrize(
    "value", ["items.c", "late.renamed", "coalesce(late.renamed, items.c)"]
)
def test_mysql_case_mapping_preserves_unrelated_group_keys(
    tmp_path: Path, letters: str, value: str
) -> None:
    """A different output of the same grouped table can still serve a two-part lookup."""
    text = (
        _source("mysql") + "table kinds:\n    from others\n    group by a, c\n"
        "    select a, c, id = max(id)\n"
        "table late:\n    from kinds\n    where id > 3\n    select a, id, renamed = c\n"
        "query result:\n    from items\n"
        "    left join late on late.a == items.a and late.id == items.id\n"
        f"    select id = late.id, mapped = {letters}({value})\n"
    )
    run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = _short(run.json["artifacts"][-1]["sql"])
    assert "ANY_VALUE(a)~ AS a" in sql and "a~ AS a" in sql
    assert "ON (late.a = items.a AND" in sql and "AND (late.id = items.id)" in sql
    assert "ANY_VALUE(c) AS c" in sql and "c AS renamed" in sql


@pytest.mark.parametrize("letters", ["lower", "upper"])
def test_mysql_self_join_uses_the_original_collation_for_lookup_only(
    tmp_path: Path, letters: str
) -> None:
    text = (
        _source("mysql")
        + _KINDS
        + "table late:\n    from kinds\n    where id > 3\n    select id, a\n"
        "query result:\n    from late\n    let two = late\n"
        "    inner join two on two.a == late.a and two.id == late.id\n"
        f"    select id = late.id, mapped = {letters}(late.a)\n"
    )
    run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = _short(run.json["artifacts"][-1]["sql"])
    assert "ANY_VALUE(a) AS a" in sql
    assert "late AS ( SELECT id AS id, a AS a FROM " in sql
    assert "WHERE id > 3" in sql
    assert "ON (two.a~ = late.a~ AND two.a = late.a) AND (two.id = late.id)" in sql


@pytest.mark.parametrize("letters", ["lower", "upper"])
def test_a_mysql_file_maps_letters_by_the_collation_of_the_column(
    tmp_path: Path, letters: str
) -> None:
    """Only the statement that maps this text's letters needs its original collation."""
    late = "table late:\n    from kinds\n    where id > 3\n    select id, a\n"
    joined = "    from items\n    left join late on late.a == items.a\n    select x = "
    text = (
        _source("mysql")
        + _OTHERS
        + _KINDS
        + late
        + f"query one:\n{joined}{letters}(late.a)\nquery two:\n{joined}late.id\n"
    )
    run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    one, two = (_short(artifact["sql"]) for artifact in run.json["artifacts"][-2:])
    assert "ANY_VALUE(a) AS a" in one and " a AS a FROM kinds" in one
    assert f"ON {_by('late.a', 'items.a')}" in one
    assert "ANY_VALUE(a)~ AS a" in two and "a~ AS a FROM kinds" in two


@pytest.mark.parametrize(
    ("body", "written"),
    [
        ("    from items\n    select id, a\n    order by a desc, id\n", ["a~ DESC"]),
        (
            # Inside an expression MySQL reads a name as a column of the FROM table
            # before the output of that name, so an outer SELECT holds the order.
            "    from items\n    select:\n        id\n"
            '        z = lag(c, 1, "x") window(order by id)\n    order by z, id\n',
            ["SELECT id, z FROM ( SELECT", "FROM items ) AS", "ORDER BY z~ ASC"],
        ),
        (
            "    from items\n    group by a\n    select a, n = count()\n    order by a\n",
            [
                "SELECT ANY_VALUE(a) AS a",
                "GROUP BY a~",
                "ORDER BY ANY_VALUE(items.a)~ ASC",
            ],
        ),
        (
            "    from items\n    select distinct a\n",
            ["ANY_VALUE(a) AS a", "GROUP BY a~"],
        ),
        ("    from items\n    select n = count_distinct(a)\n", ["COUNT(DISTINCT a~)"]),
        (
            "    from items\n    select n = count_distinct(a, id)\n",
            ["COUNT(DISTINCT a~, id)"],
        ),
        (
            "    from items\n    select:\n        id\n"
            "        r = row_number() window(partition by a order by c, id)\n",
            ["PARTITION BY a~ ORDER BY c~ ASC, id ASC"],
        ),
    ],
)
def test_a_mysql_file_orders_and_groups_text_by_its_bytes(
    tmp_path: Path, body: str, written: list[str]
) -> None:
    sql = _file(tmp_path, body)
    assert [text for text in written if text not in sql] == []


_LABELS = """enum Mark: open, Open

shape Item:
    id: Int
    s: Mark
    t: Mark | None
    item_key = unique(id)

source items: Item = mysql.table("app.items")
source others: Item = mysql.table("app.others")

table result:
"""
# The order of the labels, whatever the column is.
_PLACE = "NULLIF(FIELD(CAST(s AS CHAR CHARACTER SET utf8mb4)~, 'open', 'Open'), 0)"


@pytest.mark.parametrize(
    ("body", "written"),
    [
        (_where("s == t"), "WHERE s~ = t~"),
        (_where('s == "open"'), "WHERE s = 'open'~"),
        (_where("same_value(s, t)"), "WHERE (s~ <=> t~)"),
        ("    from items\n    select x = nullif(t, s)\n", "NULLIF(t~, s~)"),
        (
            "    from items\n    inner join others on items.s == others.s\n"
            "    select x = items.id\n",
            "ON items.s~ = others.s~",
        ),
        (
            _where("any(o.s == items.s for o in others)"),
            "WHERE _pietto_value_1.s~ = items.s~)",
        ),
        (
            "    from items\n    select:\n        id\n"
            "        r = row_number() window(partition by s order by s, id)\n",
            f"(PARTITION BY s~ ORDER BY {_PLACE} ASC, id ASC)",
        ),
        # The plain key is what the outputs, the sort and the HAVING read.
        (
            "    from items\n    group by s\n    select s, n = count()\n"
            '    having s == "open"\n    order by s\n',
            "SELECT s AS s, COUNT(*) AS n FROM items GROUP BY s~, s HAVING s = 'open'~ "
            f"ORDER BY {_PLACE} ASC",
        ),
    ],
)
def test_a_mysql_file_tells_enum_labels_apart_by_their_bytes(
    tmp_path: Path, body: str, written: str
) -> None:
    run = cli_public.emit_sql(tmp_path, _LABELS + body, "mysql", "--format", "json")
    assert run.code == 0, run.out
    (artifact,) = run.json["artifacts"]
    assert written in _short(artifact["sql"])


def test_a_mysql_files_asof_join_compares_a_text_key_by_its_bytes(
    tmp_path: Path,
) -> None:
    text = """shape Price:
    code: Text
    day: Date
    price_key = unique(code, day)

source prices: Price = mysql.table("app.prices")

table result:
    from prices
    let p = prices
    asof left join p on prices.code == p.code and prices.day >= p.day
    select code = prices.code
"""
    run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    (artifact,) = run.json["artifacts"]
    sql = _short(artifact["sql"])
    assert "prices.code~ AS k1" in sql and "SELECT NULL, NULL, p.code~, p.day" in sql
    assert "SELECT prices.code~ AS __pietto_reach_1" in sql
    assert "GROUP BY prices.code~ )" in sql
    assert f"ON ({_by('p.code', '__pietto_reach.__pietto_reach_1')}) AND" in sql
    assert sql.endswith(
        f"ON (({_by('__pietto_asof.__pietto_asof_0', 'p.code')}) AND (__pietto_asof.k1 = p.code)) "
        "AND (p.day = __pietto_asof.latest_t)"
    )


def test_a_mysql_file_reads_a_literal_beside_a_date_as_a_date(tmp_path: Path) -> None:
    text = """shape Event:
    id: Int
    day: Date
    at: Timestamp

source events: Event = mysql.table("app.events")

table result:
    from events
    where:
        day >= "2024-03-01"
        day in ("2024-03-01", "2024-03-02")
        "2024-03-01 00:00:00" <= at <= "2024-03-02 00:00:00"
        same_value(day, "2024-03-01")
    select id
"""
    run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert run.code == 0, run.out
    (artifact,) = run.json["artifacts"]
    assert "day >= DATE '2024-03-01'" in artifact["sql"].replace("`", "")
    assert "COLLATE" not in artifact["sql"]


_JOIN = (
    "    from items\n    let other = others\n"
    "    inner join other on items.a == other.{0}\n    select x = items.id\n"
)
_IN = (
    "    let xs:\n        from others\n        select:\n            c\n"
    "    from items\n    where a in xs\n    select id\n"
)
# `groups`, whose rows MySQL stores, beside itself or a table.
_COUNTED = (
    "    let groups:\n        from others\n        group by a, c\n"
    "        select x = a, n = count()\n"
    "    from {}\n    inner join other on {}\n    select y = other.n\n"
)
_ORDER = "    from items\n    select id, a\n    order by a, id\n"
_LAG = (
    "    from items\n    select:\n        id\n"
    '        z = lag(a, 1, "x") window(order by id)\n    order by z, id\n'
)
_MAYBE = (
    "    from items\n    select id, x = None if id > 1 else a\n    order by x, id\n"
)
_VALUE = "    from items\n    select id, x = {}\n    order by x, id\n"
_JOINED = "    from items\n    select x = string_agg(a, {}, order by id)\n"
_COUNT = "    from items\n    select n = count_distinct(a)\n"
_GROUP = "    from items\n    group by a\n    select a, n = count()\n"
_WINDOW = (
    "    from items\n    select:\n        id\n"
    "        r = row_number() window(partition by a order by c, id)\n"
)
_DISTINCT = "    from items\n    select distinct a\n"


@pytest.mark.parametrize(
    ("family", "declared", "body", "written"),
    [
        # Equality: MySQL under another rule than the binary one; PostgreSQL only between two
        # rules, which it refuses to choose from (42P22), as deterministic rules agree on
        # equality.
        ("mysql", "binary", _where("a == c"), "(s0.a = s0.c)"),
        ("mysql", "one", _where("a == c"), "(s0.a~ = s0.c~)"),
        ("mysql", "two", _where("a == b"), "(s0.a~ = s0.b~)"),
        ("mysql", "two", _where("a == c"), "(s0.a~ = s0.c)"),
        ("postgres", "binary", _where("a == c"), "(s0.a = s0.c)"),
        ("postgres", "one", _where("a == c"), "(s0.a = s0.c)"),
        ("postgres", "two", _where("a == b"), "(s0.a~ = s0.b~)"),
        ("mysql", "binary", _JOIN.format("a"), "ON (m0.a = m1.a)"),
        ("mysql", "one", _JOIN.format("a"), "ON (m0.a~ = m1.a~)"),
        ("postgres", "one", _JOIN.format("a"), "ON (m0.a = m1.a)"),
        ("postgres", "two", _JOIN.format("b"), "ON (m0.a~ = m1.b~)"),
        ("mysql", "binary", _IN, "(s1.a IN (SELECT e0.c0 FROM p0 AS e0))"),
        ("mysql", "one", _IN, "(s1.a~ IN (SELECT e0.c0~ FROM p0 AS e0))"),
        ("postgres", "one", _IN, "(s1.a IN (SELECT e0.c0 FROM p0 AS e0))"),
        # MySQL puts no column under a COLLATE into the key of a relation that it stores, so a
        # text that the binary rule compares already has none.
        *(
            ("mysql", declared, _COUNTED.format(source, condition), written)
            for source, condition, binary, own in (
                (
                    "groups\n    let other = groups",
                    "groups.x == other.x and groups.n == other.n",
                    "ON ((m0.c0 = m1.c0) AND (m0.c1 = m1.c1))",
                    "ON ((m0.c0 = m1.c0) AND (m0.c1 = m1.c1))",
                ),
                (
                    "items\n    let other = groups",
                    "items.a == other.x and items.id == other.n",
                    "ON ((m0.a = m1.c0) AND (m0.id = m1.c1))",
                    "ON ((m0.a~ = m1.c0) AND (m0.id = m1.c1))",
                ),
                (
                    "items\n    let other = groups",
                    "same_value(items.a, other.x)",
                    "ON (m0.a <=> m1.c0)",
                    "ON (m0.a~ <=> m1.c0)",
                ),
            )
            for declared, written in (("binary", binary), ("one", own))
        ),
        (
            "mysql",
            "binary",
            _where("any(o.a == items.a for o in others)"),
            "(e0.a = s0.a)",
        ),
        (
            "mysql",
            "one",
            _where("any(o.a == items.a for o in others)"),
            "(e0.a~ = s0.a~)",
        ),
        # A computed text has the rule that its own SQL gives it.
        ("mysql", "binary", _where('concat(a, "x") == c'), "~ = s0.c)"),
        ("mysql", "one", _where('concat(a, "x") == c'), "~ = s0.c~)"),
        ("mysql", "binary", _where("trim(a) == c"), "(TRIM(s0.a) = s0.c)"),
        ("mysql", "one", _where("trim(a) == c"), "(TRIM(s0.a)~ = s0.c~)"),
        ("mysql", "binary", _where("contains(a, c)"), "INSTR(s0.a, s0.c)"),
        ("mysql", "one", _where("contains(a, c)"), "INSTR(s0.a~, s0.c~)"),
        # Order: a declared binary rule keeps the index order.
        ("mysql", "binary", _where("a < c"), "(s0.a < s0.c)"),
        ("mysql", "one", _where("a < c"), "(s0.a~ < s0.c~)"),
        ("mysql", "two", _where("a < c"), "(s0.a~ < s0.c)"),
        ("postgres", "binary", _where("a < c"), "(s0.a < s0.c)"),
        ("postgres", "one", _where("a < c"), "(s0.a~ < s0.c~)"),
        # PostgreSQL uses an index only under its own collation, so a constant takes the column's
        # where that gives the same answer.
        *(
            (
                "postgres",
                declared,
                _where(test),
                written.replace("%", "AS pg_catalog.text)"),
            )
            for test, declared, written in (
                ('a == "x"', "one", "(s0.a = CAST('x' %)"),
                ('"x" != a', "one", "(CAST('x' % <> s0.a)"),
                ('a in ("x", "y")', "one", "(s0.a IN (CAST('x' %, CAST('y' %))"),
                (
                    'a not in ("x", "y")',
                    "one",
                    "(s0.a NOT IN (CAST('x' %, CAST('y' %))",
                ),
                ('a in (c, "x")', "two", "(s0.a~ IN (s0.c, CAST('x' %))"),
                ('lower(a) == "x"', "one", "(lower(s0.a) = CAST('x' %)"),
                ('coalesce(b, "z") == "x"', "one", "CAST('z' %~) = CAST('x' %)"),
                ('a < "x"', "one", "(s0.a < CAST('x' %~)"),
                ('a < "x"', "binary", "(s0.a < CAST('x' %)"),
                ('"x" <= a <= "y"', "one", "BETWEEN (CAST('x' %~) AND CAST('y' %~)"),
                ('"x" <= a <= "y"', "binary", "BETWEEN CAST('x' % AND CAST('y' %)"),
                ('same_value(a, "x")', "one", "s0.a IS NOT DISTINCT FROM CAST('x' %~"),
            )
        ),
        ("mysql", "binary", _ORDER, "ORDER BY t0.c2 ASC, t0.c3 ASC"),
        ("mysql", "one", _ORDER, "ORDER BY t0.c2~ ASC, t0.c3 ASC"),
        ("postgres", "binary", _ORDER, "ORDER BY t0.c2 ASC, t0.c3 ASC"),
        ("postgres", "one", _ORDER, "ORDER BY t0.c2~ ASC, t0.c3 ASC"),
        # A default without a COLLATE leaves the column's collation to the result.
        ("mysql", "one", _LAG, "ORDER BY t0.c2~ ASC, t0.c3 ASC"),
        ("postgres", "one", _LAG, "ORDER BY t0.c2~ ASC, t0.c3 ASC"),
        ("postgres", "binary", _LAG, "ORDER BY t0.c2 ASC, t0.c3 ASC"),
        # MySQL's INSTR searches by the collation of its first argument.
        ("mysql", "one", _where('contains(a, "x")'), "INSTR(s0.a~, CAST("),
        ("mysql", "binary", _where('contains(a, "x")'), "INSTR(s0.a, CAST("),
        ("postgres", "one", _where('contains(a, "x")'), "strpos(s0.a, CAST("),
        ("postgres", "two", _where("contains(a, c)"), "strpos(s0.a~, s0.c)"),
        # MySQL's NULLIF, REPLACE and LPAD have the collation of their first argument.
        ("mysql", "one", _VALUE.format('nullif(a, "x")'), "NULLIF(s0.a~, CAST("),
        ("mysql", "binary", _VALUE.format('nullif(a, "x")'), "NULLIF(s0.a, CAST("),
        ("mysql", "one", _VALUE.format('replace(a, "x", "y")'), "REPLACE(s0.a~, CAST("),
        (
            "mysql",
            "one",
            _VALUE.format('lpad(a, 5, "0")'),
            "THEN s0.a~ ELSE LPAD(s0.a, CAST(",
        ),
        (
            "mysql",
            "one",
            _VALUE.format('lpad(trim(a), 5, "0")'),
            "THEN TRIM(s0.a)~ ELSE LPAD(TRIM(s0.a), CAST(",
        ),
        (
            "mysql",
            "one",
            _VALUE.format('lpad(lpad(a, 3, "-"), 5, "0")'),
            "FROM (SELECT CASE WHEN CHAR_LENGTH(s0.a) >= CAST(3 AS SIGNED) THEN s0.a~ ",
        ),
        # A None beside a value leaves the value's collation to the result.
        ("mysql", "one", _MAYBE, "t0.c1~ ASC, t0.c2 ASC"),
        ("postgres", "one", _MAYBE, "ORDER BY t0.c1~ ASC, t0.c2 ASC"),
        # PostgreSQL can plan each of these as the column alone, and sorts by its collation then.
        *(
            ("postgres", declared, _VALUE.format(value), written)
            for value, mark, plain in (
                ('a if id > 1 else "z"', "THEN s0.a~ ELSE", "THEN s0.a ELSE"),
                ('"z" if id > 1 else a', "~ ELSE s0.a~ END", "~ ELSE s0.a END"),
                ('nullif(a, "z")', "NULLIF(s0.a~, CAST(", "NULLIF(s0.a, CAST("),
                ('coalesce(b, "z")', "COALESCE(s0.b~, CAST(", "COALESCE(s0.b, CAST("),
            )
            for declared, written in (("one", mark), ("binary", plain))
        ),
        # Where each branch has the column's collation, the key takes the COLLATE.
        ("postgres", "one", _VALUE.format("a if id > 1 else c"), "THEN s0.a ELSE s0.c"),
        ("postgres", "one", _VALUE.format("a if id > 1 else c"), "BY t0.c1~ ASC"),
        ("postgres", "one", _VALUE.format("nullif(a, c)"), "NULLIF(s0.a, s0.c)"),
        # The collation of a string_agg follows both arguments, unless one has a COLLATE.
        (
            "postgres",
            "one",
            _JOINED.format("c"),
            "string_agg(s0.a~, s0.c~ ORDER BY s0.id",
        ),
        (
            "postgres",
            "two",
            _JOINED.format("c"),
            "string_agg(s0.a~, s0.c ORDER BY s0.id",
        ),
        ("postgres", "binary", _JOINED.format("c"), "string_agg(s0.a, s0.c ORDER BY"),
        ("postgres", "one", _JOINED.format('","'), "string_agg(s0.a, CAST("),
        # Keys.
        ("mysql", "binary", _COUNT, "COUNT(DISTINCT s0.a)"),
        ("mysql", "one", _COUNT, "COUNT(DISTINCT s0.a~)"),
        ("postgres", "one", _COUNT, "COUNT(DISTINCT s0.a~)"),
        ("mysql", "binary", _GROUP, "SELECT s0.a AS c0, COUNT(*) AS c1 FROM"),
        ("mysql", "one", _GROUP, "SELECT ANY_VALUE(s0.a)~ AS c0, COUNT(*) AS c1 FROM"),
        ("mysql", "one", _GROUP, "GROUP BY s0.a~"),
        ("postgres", "binary", _GROUP, "GROUP BY s0.a)"),
        ("postgres", "one", _GROUP, "GROUP BY s0.a~"),
        ("mysql", "one", _WINDOW, "PARTITION BY s0.a~ ORDER BY s0.c~ ASC, s0.id ASC"),
        (
            "postgres",
            "one",
            _WINDOW,
            "PARTITION BY s0.a~ ORDER BY s0.c~ ASC, s0.id ASC",
        ),
        ("mysql", "binary", _WINDOW, "PARTITION BY s0.a ORDER BY s0.c ASC"),
        ("mysql", "one", _DISTINCT, "GROUP BY t0.c0~"),
        ("postgres", "one", _DISTINCT, "SELECT DISTINCT t0.c0~ AS a"),
        ("postgres", "binary", _DISTINCT, "SELECT DISTINCT t0.c0 AS a"),
    ],
)
def test_a_project_writes_collate_by_the_declared_collation(
    tmp_path: Path, family: str, declared: str, body: str, written: str
) -> None:
    assert written in _project(tmp_path, family, declared, "table result:\n" + body)


@pytest.mark.parametrize(
    ("test", "written"),
    [
        ("a <= p <= q", "($1 BETWEEN s0.a AND $2~)"),
        ("q <= p <= c", "($1 BETWEEN ($2~) AND s0.c)"),
        ('a <= "x" <= "y"', "('x' BETWEEN s0.a AND 'y'~)"),
        ('"w" <= p <= a', "($1 BETWEEN ('w'~) AND s0.a)"),
        # The value stands beside a column in both comparisons, or is one.
        ("a <= p <= c", "($1 BETWEEN s0.a AND s0.c)"),
        ("p <= a <= q", "(s0.a BETWEEN $1 AND $2)"),
    ],
)
def test_postgres_compares_each_bound_of_a_range_with_its_value_alone(
    tmp_path: Path, test: str, written: str
) -> None:
    """Without a COLLATE two constants would sort by the collation of the database. One on the value
    too would shut out an index over the bound that is a column."""
    names = ", ".join(f"{name}: Text" for name in "pq" if f"{name} " in f"{test} ")
    head = f"query result({names}):" if names else "query result:"
    text = f"{head}\n    from items\n    where {test}\n    select id\n"
    sql = _project(tmp_path, "postgres", "binary", text, "query")
    assert written in re.sub(r"CAST\((\S+) AS pg_catalog\.text\)", r"\1", sql)


@pytest.mark.parametrize(
    ("family", "operation", "declared", "sides"),
    [
        ("mysql", "union distinct", "one", ["~", "~"]),
        ("mysql", "except distinct", "binary", ["", ""]),
        ("mysql", "union all", "one", ["", ""]),
        ("mysql", "union all", "two", ["~", ""]),
        ("postgres", "intersect distinct", "one", ["~", "~"]),
        ("postgres", "union all", "one", ["", ""]),
        ("postgres", "union all", "two", ["~", ""]),
    ],
)
def test_a_set_operation_compares_text_by_its_bytes(
    tmp_path: Path, family: str, operation: str, declared: str, sides: list[str]
) -> None:
    text = "".join(
        f"query {name}:\n    from {source}\n    select s = {field}\n"
        for name, source, field in (("one", "items", "a"), ("two", "others", "c"))
    )
    text += f"table result:\n    {operation}:\n        from one\n        from two\n"
    sql = _project(tmp_path, family, declared, text)
    assert re.findall(r"SELECT o\d\.c0(~?) AS s", sql) == sides


@pytest.mark.parametrize(
    ("declared", "side", "column"),
    [("posix", "", "~"), ("binary", "", ""), ("one", "~", "")],
)
@pytest.mark.parametrize("operation", ["union distinct", "intersect distinct"])
def test_a_column_of_a_set_has_the_collation_that_its_sql_gives_it(
    tmp_path: Path, operation: str, declared: str, side: str, column: str
) -> None:
    """`t` has the binary one from `Text(id)`. PostgreSQL compares no two columns that have two
    (42P22)."""
    text = "".join(
        f"query {name}:\n    from {source}\n    select s = a, t = {value}\n"
        for name, source, value in (
            ("one", "items", "c"),
            ("two", "others", "Text(id)"),
        )
    )
    text += f"query both:\n    {operation}:\n        from one\n        from two\n"
    text += "query result:\n    from both\n    where s == t\n    select s\n"
    sql = _project(tmp_path, "postgres", declared, text, "query")
    assert re.findall(r"SELECT o\d\.c0(~?) AS c0", sql) == [side] * 2
    assert f"s4.c0{column} = s4.c1)" in sql


_NESTED = """query nested:
    let recent:
        capture items
        from others
        where others.id == items.id
        select:
            id
            c
        order by id
    from items
    select:
        id
        rs = collect recent

query flat:
    from nested
    let o = unnest(nested.rs)
    cross join o
    select:
        id = nested.id
        z = o.c

query result:
"""


@pytest.mark.parametrize(
    ("body", "role", "written"),
    [
        (
            "    from flat\n    select z\n    order by z\n",
            "order",
            "ORDER BY t1.c1~ ASC",
        ),
        (
            "    from flat\n    group by z\n    select z, n = count()\n",
            "group",
            "GROUP BY s4.c1~",
        ),
        (
            '    from flat\n    where z < "m"\n    select z\n',
            "compare",
            "(s4.c1 < CAST(",
        ),
        (
            '    from nested\n    select n = any(o.c < "m" for o in nested.rs)\n',
            "compare",
            "(l.c1 < CAST(",
        ),
    ],
)
def test_a_text_out_of_a_list_has_the_collation_of_its_column(
    tmp_path: Path, body: str, role: str, written: str
) -> None:
    sql = _project(tmp_path, "postgres", "one", _NESTED + body, "query")
    assert written in sql
    checks = _emitted(tmp_path, "postgres", "check")["checks"]
    collations = [check for check in checks if check["kind"] == "collation"]
    names = [(check["name"], check["roles"]) for check in collations]
    assert names == [("others.c.collation", [role])]
    _compiled(tmp_path, "postgres", "query")


_ONE = "query one:\n    from items\n"
_READ = "\nquery result:\n    from one\n    select x = {f}(a)\n"
_SHOW = "query result:\n    from items\n    select x = {f}(%s)\n"
_HEAD = "query result(p: Text, n: Int):\n"
_NAMED = " COLLATE pg_catalog.en_US.utf8)~)"
_BOTH = (
    "query left:\n    from items\n    select a\n\nquery right:\n    from items\n"
    "    select a = c\n\nquery one:\n    %s:\n        from left\n        from right\n"
) + _READ


@pytest.mark.parametrize(
    ("declared", "text", "read"),
    [
        # The SQL of these values has the collation of the column still.
        ("one", _SHOW % "a", None),
        ("one", _SHOW % "coalesce(b, a)", None),
        ("one", _SHOW % "nullif(a, c)", None),
        ("one", _BOTH % "union all", None),
        (
            "one",
            _ONE + "    select a = lag(a) window(order by id)\n" + _READ,
            None,
        ),
        # A key, a set operation or a literal beside it gives the value the binary one.
        ("one", _ONE + "    select distinct a\n" + _READ, "s1.c0"),
        ("one", _ONE + "    group by a\n    select a, n = count()\n" + _READ, "s1.c0"),
        ("one", _ONE + "    select distinct a = lower(a)\n" + _READ, "s1.c0"),
        ("one", _BOTH % "union distinct", "s4.c0"),
        ("two", _BOTH % "intersect distinct", "s4.c0"),
        ("two", _BOTH % "except distinct", "s4.c0"),
        ("two", _SHOW % "nullif(a, c)", "NULLIF(s0.a~, s0.c)"),
        # A text of VALUES has no column, as a literal.
        (
            "one",
            "query left:\n    from items\n    select a\n\nquery right:\n    values(a: Text):\n"
            '        "Z"\n\nquery one:\n    union all:\n        from left\n        from right\n'
            + _READ,
            "s3.c0",
        ),
        (
            "one",
            _SHOW % 'coalesce(b, "z")',
            "COALESCE(s0.b~, CAST('z' AS pg_catalog.text)~)",
        ),
        # The text that `replace` searches for gives no letter.
        (
            "two",
            _SHOW % 'replace(a, c, "x")',
            "replace(s0.a~, s0.c, CAST('x' AS pg_catalog.text)~)",
        ),
        (
            "one",
            _ONE
            + "    select distinct a\n    order by a\n    limit 1\n\nquery result:\n"
            "    from items\n    select x = {f}(scalar one.a)\n",
            "(SELECT e0.c0 FROM p1 AS e0)",
        ),
        # Under a binary one only ASCII letters change, with its name or without.
        ("binary", _ONE + "    select distinct a\n" + _READ, None),
        ("binary", _BOTH % "except distinct", None),
    ],
)
def test_postgres_letters_follow_the_column_that_a_text_comes_from(
    tmp_path: Path, declared: str, text: str, read: str | None
) -> None:
    for function in ("lower", "upper"):
        module = text.format(f=function)
        sql = _project(tmp_path, "postgres", declared, module, "query")
        named = rf"\({function}\((.*) COLLATE pg_catalog\.en_US\.utf8\)~\) AS x "
        found = re.search(named, sql)
        assert (found and found[1]) == read, sql
        _compiled(tmp_path, "postgres", "query")


@pytest.mark.parametrize(
    ("family", "text", "written"),
    [
        (family, _HEAD + _VALUE.format("substr(a, 1, n)"), "t0.c1~ ASC, t0.c2 ASC")
        for family in ("mysql", "postgres")
    ]
    + [
        ("postgres", _HEAD + _VALUE.format(f"lower({value})"), _NAMED)
        for value in ("concat(a, p)", 'replace(a, "x", p)', "lpad(a, 5, p)")
    ]
    + [
        (
            "postgres",
            _HEAD
            + "    let one:\n        from items\n        select:\n            id\n"
            "            a = lag(a, 1, p) window(order by id)\n"
            "    from one\n    select x = lower(a)\n",
            "(lower(s1.c1 COLLATE pg_catalog.en_US.utf8)~)",
        )
    ],
)
def test_a_text_as_wide_as_a_parameter_says_keeps_the_collation_of_its_column(
    tmp_path: Path, family: str, text: str, written: str
) -> None:
    assert written in _project(tmp_path, family, "one", text, "query")
    _compiled(tmp_path, family, "query")


@pytest.mark.parametrize(
    "text",
    [
        _SHOW % "coalesce(b, a)",
        _SHOW % "concat(a, c)",
        _SHOW % "a if id > 1 else c",
        _SHOW % 'replace(a, "x", c)',
        _BOTH % "union all",
        _BOTH % "union distinct",
    ],
)
def test_postgres_refuses_the_letters_of_a_text_of_two_collations(
    tmp_path: Path, text: str
) -> None:
    contract = _contract("postgres", DECLARED["postgres", "two"])
    for function in ("lower", "upper"):
        module = text.format(f=function)
        ((code, detail, hint),) = _refused(
            tmp_path, "postgres", contract, module, "query"
        )
        assert (code, detail) == ("PIE-B1005", "text_case_collation_conflict")
        assert "`coalesce(lower(a), lower(b))`" in hint
    way = "query result:\n    from items\n    select x = coalesce(lower(b), lower(a))\n"
    sql = _project(tmp_path, "postgres", "two", way, "query")
    assert "COALESCE(lower(s0.b)~, lower(s0.a)~)" in sql


@pytest.mark.parametrize(
    "text", [_SHOW % "a", _ONE + "    select distinct a\n" + _READ]
)
def test_a_mysql_project_maps_letters_under_the_binary_collation(
    tmp_path: Path, text: str
) -> None:
    for function, reads in (("lower", 1), ("upper", 4)):
        module = text.format(f=function)
        for declared, written in (("one", "~"), ("binary", "")):
            sql = _project(tmp_path, "mysql", declared, module, "query")
            value = sql[sql.rindex("SELECT ") :]
            # A key of a DISTINCT has the binary collation where its statement shows it.
            column, mark = (
                (r"s\d\.c0", "") if "distinct" in text else (r"s\d\.a", written)
            )
            assert len(re.findall(column, value)) == reads
            assert len(re.findall(rf"{column}{mark}(?!~)", value)) == reads


@pytest.mark.parametrize(
    ("family", "collation", "most"),
    [
        # `ß` is `SS` there, and `ΐ` has three characters.
        ("postgres", "en-US-x-icu", 192),
        ("postgres", "unicode", 192),
        ("postgres", "pg_unicode_fast", 192),
        # The database's own can be one of these.
        ("postgres", "default", 192),
        ("postgres", "en_US.utf8", 64),
        ("postgres", "pg_c_utf8", 64),
        ("postgres", "C", 64),
        ("mysql", "utf8mb4_0900_ai_ci", 64),
    ],
)
def test_a_text_with_other_letters_has_room_for_those_of_its_collation(
    tmp_path: Path, family: str, collation: str, most: int
) -> None:
    (tmp_path / "pietto.toml").write_text(cli_public.PROJECT_CONFIG)
    (tmp_path / "main.pietto").write_text(
        _source(family) + "query result:\n    from items\n    select:\n"
        '        low = lower(a)\n        up = concat(upper(a), "!")\n'
        "        part = substr(upper(a), 1, 70)\n        n = len(upper(a))\n        a\n",
        encoding="utf-8",
    )
    contract = _contract(family, (collation,) * 3)
    (tmp_path / "contract.json").write_text(json.dumps(contract))
    domains = [
        column["representation"]["domain"]
        for column in _emitted(tmp_path, family, "query")["columns"]
    ]
    widths = [domain.get("max_characters") for domain in domains]
    assert widths == [most, most + 1, min(most, 70), None, 64]
    assert int(domains[3]["max"]) == most
    _compiled(tmp_path, family, "query")


@pytest.mark.parametrize(
    ("family", "declared", "written"),
    [
        ("mysql", "one", "REGEXP_LIKE(s0.a~, s0.b~, 'c')"),
        ("mysql", "binary", "REGEXP_LIKE(s0.a, s0.b, 'c')"),
        ("postgres", "one", "(s0.a~ ~ s0.b~)"),
        ("postgres", "two", "(s0.a~ ~ s0.b~)"),
        ("postgres", "binary", "(s0.a ~ s0.b)"),
    ],
)
def test_matches_searches_under_the_binary_collation(
    tmp_path: Path, family: str, declared: str, written: str
) -> None:
    body = "table result:\n" + _where("matches(a, b)")
    assert written in _project(tmp_path, family, declared, body)


@pytest.mark.parametrize(
    "call",
    [
        "lower(a)",
        "upper(a)",
        'matches(a, "x")',
        "count(lower(a))",
        "count_distinct(lower(trim(a)))",
    ],
)
@pytest.mark.parametrize("family", ["mysql", "postgres"])
def test_a_call_that_reads_letters_relies_on_the_declared_collation(
    tmp_path: Path, family: str, call: str
) -> None:
    _project(
        tmp_path,
        family,
        "one",
        f"table result:\n    from items\n    select x = {call}\n",
    )
    checks = _emitted(tmp_path, family, "check")["checks"]
    collations = [check for check in checks if check["kind"] == "collation"]
    names = [(check["name"], check["roles"]) for check in collations]
    roles = ["compare", "group"] if "distinct" in call else ["compare"]
    assert names == [("items.a.collation", roles)]
    _compiled(tmp_path, family, "table")


@pytest.mark.parametrize(
    "declared",
    ["UTF8MB4_0900_AI_CI", "utf8mb4_0900_AI_ci", "utf8mb4_0900_ai_ci ", "latin1_bin"],
)
def test_a_mysql_contract_names_a_collation_as_the_catalog_spells_it(
    tmp_path: Path, declared: str
) -> None:
    contract = _contract("mysql", (declared,) * 3)
    text = "table result:\n    from items\n    select id\n"
    blockers = _refused(tmp_path, "mysql", contract, text, "table")
    assert {item[:2] for item in blockers} == {
        ("PIE-B1002", "contract_storage_mismatch")
    }
    assert "as the catalog spells it, such as utf8mb4_0900_ai_ci" in blockers[0][2]


@pytest.mark.parametrize(
    ("family", "declared"),
    [
        ("mysql", "utf8mb4_0900_ai_ci\n"),
        ("postgres", ""),
        ("postgres", "en_US\x00utf8"),
        ("postgres", "en_US\nutf8"),
        ("postgres", "en_US\x85utf8"),
    ],
)
def test_a_contract_with_a_name_that_no_collation_has_is_no_contract(
    tmp_path: Path, family: str, declared: str
) -> None:
    contract = _contract(family, (declared,) * 3)
    (tmp_path / "pietto.toml").write_text(cli_public.PROJECT_CONFIG)
    text = _source(family) + "table result:\n    from items\n    select id\n"
    (tmp_path / "main.pietto").write_text(text)
    (tmp_path / "contract.json").write_text(json.dumps(contract))
    run = cli_public.run(
        *("emit-sql", "--project", str(tmp_path), "--module", "main.pietto"),
        *("--kind", "table", "--name", "result", "--dialect", family),
        *("--emission-contract", "contract.json", "--format", "json"),
    )
    assert (run.code, run.json["status"]) == (2, "INPUT_REJECTED")
    assert {error["kind"] for error in run.json["cli_errors"]} == {
        "emission_contract_schema"
    }


@pytest.mark.parametrize(
    ("condition", "extreme", "count"),
    [
        ('a == "x"', True, True),
        ('"x" == a', True, True),
        ('a == "x" and id > 3', True, True),
        ('not a != "x"', True, True),
        ('a in ("x",)', True, True),
        ('same_value(a, "x")', True, True),
        ('"x" <= a <= "x"', True, True),
        # MySQL reads the rows for a MIN or MAX without groups.
        ('a in ("x", "y")', False, True),
        # It finds no keys by these.
        ('a != "x"', False, False),
        ('a not in ("x",)', False, False),
        ('a < "x"', False, False),
        ('"a" <= a <= "x"', False, False),
        ("a is not None", False, False),
        ("id == 3", False, False),
    ],
)
def test_mysql_takes_no_extreme_or_count_from_the_keys_of_another_collation(
    tmp_path: Path, condition: str, extreme: bool, count: bool
) -> None:
    """MySQL finds the keys of `a = 'x' COLLATE utf8mb4_0900_bin` by the collation of the column, which
    can hold 'X' for equal: it gave the greatest id of a row with 'X', and lost ids."""
    text = f"table result:\n    from items\n    where {condition}\n    select "
    for family, declared in (
        ("mysql", "one"),
        ("mysql", "binary"),
        ("postgres", "one"),
    ):
        folds = (family, declared) == ("mysql", "one")
        sql = _project(tmp_path, family, declared, f"{text}m = max(id), n = count()\n")
        assert ("MAX(COALESCE(" in sql) == (folds and extreme), sql
        # Groups whose count nobody reads.
        groups = (
            f"{text.replace('result', 'groups').replace('select ', 'group by id')}\n"
            "    select id, n = count()\ntable result:\n    from groups\n    select id\n"
        )
        sql = _project(tmp_path, family, declared, groups)
        assert (" HAVING COUNT(*) > 0" in sql) == (folds and count), sql
        sql = _project(tmp_path, family, declared, f"{text}n = count_distinct(id)\n")
        assert ("COUNT(DISTINCT COALESCE(" in sql) == (folds and count), sql


@pytest.mark.parametrize(
    ("rest", "coalesced"),
    [
        # MySQL first leaves out a side of an OR that is false for each row, as a test for None over a
        # NOT NULL column.
        ('    where a is None or a == "x"\n', True),
        ('    where a == "x" or not (id is not None)\n', True),
        ('    where not (id is not None and a != "x")\n', True),
        ('    where a == "x" or id > 3 and any(o.id < 0 for o in others)\n', True),
        ('    where a != "x" or a in ("x", "y")\n', False),
        # It writes the constant of one table into the test of the other, which then links none.
        (
            '    inner join others on others.id >= items.id and items.a == "x"\n'
            "    where same_value(items.id, 3)\n",
            True,
        ),
        (
            '    inner join others on others.id >= items.id and items.a == "x"'
            " and (same_value(others.id, 3) or items.b is None)\n",
            True,
        ),
        # Behind a JOIN the column is none of a table, and a LEFT JOIN keeps the rows that fail its test.
        (
            "    inner join others on others.id >= items.id\n"
            '    where items.a == "x" and same_value(items.id, 3)\n',
            False,
        ),
        (
            '    left join others on others.id >= items.id and items.a == "x"\n'
            "    where same_value(items.id, 3)\n",
            False,
        ),
    ],
)
def test_a_mysql_project_reads_an_extreme_from_the_rows_beside_an_equal_text(
    tmp_path: Path, rest: str, coalesced: bool
) -> None:
    """MySQL looked `max(id)` up where nothing but the equality was left, and gave the id of a row
    with 'X'."""
    body = f"table result:\n    from items\n{rest}    select high = max(items.id)\n"
    sql = _project(tmp_path, "mysql", "one", body)
    assert ("MAX(COALESCE(" in sql) == coalesced, sql
    sql = _project(tmp_path, "mysql", "binary", body)
    assert "MAX(COALESCE(" not in sql


def _plain_constants(sql: str) -> str:
    """The SQL with each written text in quotes, of a file or of a project."""
    sql = re.sub(
        r"JSON_VALUE\('\[(\w+), \d+\]', _utf8mb4'\$\[0\]' RETURNING CHAR\(\d+\)\)",
        r"'\1'",
        sql,
    )
    return re.sub(r"CAST\(_binary('\w+') AS CHAR CHARACTER SET utf8mb4\)", r"\1", sql)


@pytest.mark.parametrize(
    ("condition", "file", "project"),
    [
        (
            '(id < 5 and a == "x" or id == 7) and a == "X"',
            "(a = 'x'~ AND COALESCE(a = 'x'~))",
            "(s0.a IN ('x'~, NULL))",
        ),
        (
            '(id < 5 and "x" == a or id == 7) and "X" == a',
            "('x'~ = a AND COALESCE('x'~ = a))",
            "(s0.a IN ('x'~, NULL))",
        ),
        (
            '(id < 5 and a in ("x",) or id == 7) and a == "X"',
            "(a IN ('x'~) AND COALESCE(a IN ('x'~)))",
            "(s0.a IN ('x'~, NULL))",
        ),
        (
            '(id < 5 and same_value(a, "x") or id == 7) and a == "X"',
            "(a <=> 'x'~ AND COALESCE(a <=> 'x'~))",
            "(s0.a IN ('x'~, NULL))",
        ),
        (
            '(id < 5 and "x" <= a <= "x" or id == 7) and a == "X"',
            "(a BETWEEN 'x'~ AND 'x'~ AND COALESCE(a BETWEEN 'x'~ AND 'x'~))",
            "(s0.a >= 'x'~ AND s0.a <= 'x'~)",
        ),
        (
            'not ((id > 4 or a != "x") and id != 7) and a == "X"',
            "(COALESCE(a <> 'x'~))",
            "(s0.a NOT IN ('x'~, NULL))",
        ),
        (
            '(id < 5 and trim(a) == "x" or id == 7) and trim(a) == "X"',
            "(TRIM(a) = 'x'~ AND COALESCE(TRIM(a) = 'x'~))",
            "(TRIM(s0.a) IN ('x'~, NULL))",
        ),
    ],
)
def test_mysql_compares_no_two_constants_by_the_collation_of_a_column(
    tmp_path: Path, condition: str, file: str, project: str
) -> None:
    """MySQL puts the 'X' of the last test in the place of `a` in the first one, whose own constant has
    lost its COLLATE there: 'X' = 'x' was TRUE, and the condition kept rows with 'X'."""
    in_file = _plain_constants(_file(tmp_path, _where(condition)))
    assert file in in_file
    # The test that an index serves stays as it is.
    assert in_file.endswith(
        ("AND (a = 'X'~)", "AND ('X'~ = a)", "AND (TRIM(a) = 'X'~)")
    )
    table = "table result:\n" + _where(condition)
    sql = _plain_constants(_project(tmp_path, "mysql", "one", table))
    assert project in sql
    assert re.search(r"AND \((s0\.a|TRIM\(s0\.a\)) = 'X'~\)|AND \('X'~ = s0\.a\)", sql)
    # Under the binary collation the two constants differ.
    assert ", NULL)" not in _project(tmp_path, "mysql", "binary", table)


@pytest.mark.parametrize(
    "condition",
    [
        # No collation holds the two texts equal.
        '(id < 5 and a == "x" or id == 7) and a == "y"',
        # Beside it in one AND, or alone in an OR, a constant keeps its COLLATE.
        'a == "x" and a == "X"',
        '(a == "x" or a == "X") and id < 5',
        # MySQL puts no constant into a list, and an order takes the COLLATE of its own constant.
        '(id < 5 and a in ("x", "y") or id == 7) and a == "X"',
        '(id < 5 and a < "x" or id == 7) and a == "X"',
    ],
)
def test_mysql_keeps_an_equality_that_compares_the_column(
    tmp_path: Path, condition: str
) -> None:
    assert "COALESCE(" not in _file(tmp_path, _where(condition))
    table = "table result:\n" + _where(condition)
    assert ", NULL)" not in _project(tmp_path, "mysql", "one", table)


def test_mysql_writes_an_output_with_two_alike_texts_once(tmp_path: Path) -> None:
    """MySQL puts a constant into a condition alone."""
    outputs = (
        "    from items\n"
        '    select small = a == "x" or id == 7 and a == "X", big = not (a == "X")\n'
    )
    assert "COALESCE(" not in _file(tmp_path, outputs)
    sql = _project(tmp_path, "mysql", "one", "table result:\n" + outputs)
    assert ", NULL)" not in sql


@pytest.mark.parametrize("on", ["more.gone == some.gone", "more.id == some.id"])
def test_mysql_takes_no_extreme_beside_a_join_that_it_can_know(
    tmp_path: Path, on: str
) -> None:
    """MySQL knows `b IS NULL` where the database declares b NOT NULL, and a column that a view of the
    database fills with a constant. It then looked the MAX up by the text in the first table."""
    text = (
        'table some:\n    from items\n    where a == "x"\n    select id, gone = b is None\n'
        "table more:\n    from others\n    select id, gone = b is None\n"
        f"table result:\n    from some\n    inner join more on {on}\n"
        "    select high = max(some.id)\n"
    )
    for declared, folds in (("one", True), ("binary", False)):
        sql = _project(tmp_path, "mysql", declared, text)
        assert ("MAX(COALESCE(" in sql) == folds, sql
