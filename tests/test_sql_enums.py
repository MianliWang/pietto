"""The values of an `enum` in SQL: one order on PostgreSQL and MySQL, in files and projects, and the
contract that a project needs for them."""

from __future__ import annotations

import json
from pathlib import Path
import re
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_sql_duckdb as duckdb
import _pietto_sql_enums as enums
import _pietto_sql_sqlite as sqlite

SERVERS = ("postgres", "mysql")
CAST = "CAST({} AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
PLACE = "NULLIF(FIELD({}, 'sad', 'ok', 'happy'), 0)"


def _short(sql: str) -> str:
    """The SQL without the names of its relations, `x~` for the text of the label `x`."""
    sql = re.sub(r'(["`])[a-z]\d+\1\.(?=["`])', "", sql)
    sql = re.sub(r'(["`])(\w+)\1', r"\2", sql)
    sql = re.sub(
        r"CAST\((?:_binary)?('?\w+'?) AS CHAR CHARACTER SET utf8mb4\) COLLATE utf8mb4_0900_bin",
        r"\1~",
        sql,
    )
    return re.sub(r"CAST\((\w+) AS pg_catalog\.text\)", r"\1~", sql)


def _details(document: dict[str, Any]) -> list[tuple[str, str]]:
    return [(b["code"], b["subject"]["detail"]) for b in document["blockers"]]


ABOVE = '    from people\n    where mood > "sad"\n    select id, mood\n    order by mood desc, id\n'


def test_a_test_and_a_sort_go_by_the_declaration(tmp_path: Path) -> None:
    postgres = _short(enums.sql(tmp_path / "pg", "postgres", f"query result:\n{ABOVE}"))
    assert "WHERE (mood > CAST('sad' AS app.mood))" in postgres
    assert postgres.endswith("c1~ AS mood FROM p1 AS t0 ORDER BY c2 DESC, c3 ASC")
    assert postgres.count("pg_catalog.text") == 0
    mysql = _short(enums.sql(tmp_path / "my", "mysql", f"query result:\n{ABOVE}"))
    assert "WHERE (NULLIF(mood + 0, 0) > 1)" in mysql
    assert mysql.endswith("c1~ AS mood FROM p1 AS t0 ORDER BY c2 DESC, c3 ASC")
    # In a file the column may be a VARCHAR as well.
    file = _short(enums.file_sql(tmp_path, "mysql", f"query result:\n{ABOVE}"))
    place = PLACE.format("mood~")
    assert f"WHERE {place} > 1 ORDER BY {place} DESC, id ASC" in file


def test_mysql_compares_a_label_in_each_enum_order(tmp_path: Path) -> None:
    """For (z, a) the first comparison succeeds and the second fails."""
    source = (
        "enum First: z, a\nenum Second: a, z, b\ntype Top = Second\n"
        "shape Job:\n    lo: First\n    hi: Top\n"
        'source jobs: Job = mysql.table("app.jobs")\n'
        'query result:\n    from jobs\n    where lo <= "z" <= hi\n    select lo, hi\n'
    )
    run = cli.emit_sql(tmp_path, source, "mysql")
    assert run.code == 0, run
    assert (
        "WHERE 1 >= NULLIF(FIELD(lo~, 'z', 'a'), 0) "
        "AND 2 <= NULLIF(FIELD(hi~, 'a', 'z', 'b'), 0)"
    ) in _short(run.text)
    # Only the second declaration contains b.
    assert cli.check(tmp_path, source.replace('"z"', '"b"')).codes == ["PIE-S2105"]


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
def test_mysql_keeps_null_bounds_in_an_enum_range(tmp_path: Path, policy: str) -> None:
    query = (
        "query result:\n    from people\n"
        '    select lo = None <= was <= "ok", hi = "ok" <= mood <= None\n'
    )
    root = enums.write(tmp_path, "mysql", query)
    document = enums.emitted(root, "mysql", literal_policy=policy)
    assert document["status"] == "VERIFIED", document.get("blockers")
    sql = _short(document["sql"])
    label = "2" if policy == "preserve" else PLACE.format(CAST.format("?"))
    assert f"NULLIF(was + 0, 0) BETWEEN NULL AND {label}" in sql
    assert f"NULLIF(mood + 0, 0) BETWEEN {label} AND NULL" in sql
    assert [column["nullable"] for column in document["columns"]] == [True, True]
    assert (
        sql.count("?")
        == len(document["parameter_uses"])
        == (0 if policy == "preserve" else 2)
    )


# What MySQL makes a text of, and the test of it in the next query.
COMPUTED = {
    "coalesce": "    from people\n    select id, v = coalesce(was, mood)\n",
    "conditional": "    from people\n    select id, v = mood if id > 3 else was\n",
    "lag": "    from people\n    select id, v = lag(mood) window(order by id)\n",
    "last_value": "    from people\n    select id, v = last_value(mood) window(order by id)\n",
}
READER = '\nquery result:\n    from first\n    where v < "happy"\n    select id, v\n    order by v, id\n'


@pytest.mark.parametrize("form", COMPUTED)
def test_mysql_finds_the_place_of_a_computed_label(tmp_path: Path, form: str) -> None:
    """`v + 0` is 0 for each label of a text, and an ORDER BY of one goes by its letters."""
    query = f"query first:\n{COMPUTED[form]}{READER}"
    project = _short(enums.sql(tmp_path / "p", "mysql", query))
    assert f"WHERE ({PLACE.format('c1')} < 3)" in project or re.search(
        r"WHERE \(NULLIF\(FIELD\(c\d, 'sad', 'ok', 'happy'\), 0\) < 3\)", project
    )
    assert re.search(
        r"ORDER BY ((NULLIF\(FIELD\(c\d, 'sad', 'ok', 'happy'\), 0\)) IS NULL, )?"
        r"NULLIF\(FIELD\(c\d, 'sad', 'ok', 'happy'\), 0\) ASC",
        project,
    )
    file = _short(enums.file_sql(tmp_path, "mysql", query))
    place = PLACE.format("v~")
    assert f"WHERE {place} < 3" in file and f"{place} ASC, id ASC" in file
    assert "FIELD" not in enums.sql(tmp_path / "q", "postgres", query)


@pytest.mark.parametrize(
    "first",
    [
        "    from people\n    select distinct v = mood\n",
        "    from people\n    group by mood\n    select v = mood, n = count()\n",
        "    from people\n    select v = mood\n    order by id\n    limit 5\n",
        "    from people\n    left join notes on notes.nid == people.id\n    select v = notes.felt\n",
    ],
)
def test_mysql_compares_the_numbers_of_an_enum_that_relations_hand_on(
    tmp_path: Path, first: str
) -> None:
    query = f'query first:\n{first}\nquery result:\n    from first\n    where v > "sad"\n    select v\n    order by v\n'
    sql = _short(enums.sql(tmp_path, "mysql", query))
    assert re.search(r"WHERE \(NULLIF\(c\d \+ 0, 0\) > 1\)", sql)
    assert "FIELD" not in sql


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize(
    ("condition", "counted"),
    [
        ("id % 2 == 1", True),
        ("id > 1", False),
        # An ENUM holds each label, so that a list or an `or` of them gives exact ranges.
        ('mood in ("sad", "happy")', False),
        ('mood == "sad" or mood == "happy"', False),
        ('mood == "sad" or mood > "ok"', True),
        ('mood in ("sad", "happy") and mood != "sad"', True),
    ],
)
def test_mysql_reads_the_rows_for_the_distinct_labels_of_a_query(
    tmp_path: Path, policy: str, condition: str, counted: bool
) -> None:
    """It could read them from one key of each label in an index, and test the condition on it alone."""
    query = f"query result:\n    from people\n    where {condition}\n    select distinct mood\n"
    root = enums.write(tmp_path, "mysql", query)
    document = enums.emitted(root, "mysql", literal_policy=policy)
    assert document["status"] == "VERIFIED", document.get("blockers")
    sql = _short(document["sql"])
    assert re.search(r" GROUP BY c\d( HAVING COUNT\(\*\) > 0)?$", sql), sql
    assert sql.endswith(" HAVING COUNT(*) > 0") == counted


# What a query of groups computes of its keys, which a file and a project take alike.
GROUPED = {
    "coalesce": "x = coalesce(was, mood)",
    "conditional": "x = mood if count() > 1 else was",
    "nullif": "x = nullif(mood, was)",
    "rank": "x = rank() window(order by coalesce(was, mood) desc, mood)",
}


@pytest.mark.parametrize("form", GROUPED)
@pytest.mark.parametrize("target", SERVERS)
def test_a_query_of_groups_computes_an_enum_of_its_keys(
    tmp_path: Path, target: str, form: str
) -> None:
    query = (
        "query result:\n    from people\n    group by mood, was\n    select:\n"
        f"        mood\n        n = count()\n        {GROUPED[form]}\n"
    )
    assert "GROUP BY" in enums.file_sql(tmp_path, target, query)
    document = enums.emitted(enums.write(tmp_path, target, query), target)
    assert document["status"] == "VERIFIED", document
    # Each label is a text.
    kinds = [column["logical_type"]["name"] for column in document["columns"]]
    assert kinds == ["Text", "Int", "Int" if form == "rank" else "Text"]


@pytest.mark.parametrize("collation", ["en_US.utf8", "C"])
def test_postgres_sorts_a_distinct_of_a_label_and_a_text(
    tmp_path: Path, collation: str
) -> None:
    """A label makes the DISTINCT a GROUP BY, whose key of another collation has one COLLATE."""
    text = {
        "storage": {"kind": "pg_text"},
        "nullable": False,
        "domain": {
            "kind": "text",
            "max_characters": 20,
            "encoding": "UTF8",
            "collation": collation,
            "padding": "NO PAD",
        },
    }
    document = enums.contract("postgres")
    names = json.loads(json.dumps(document["sources"][0]))
    names["selector"]["name"] = names["relation"]["name"] = "names"
    names["fields"][0] |= {"name": "name", "column": "name", "representation": text}
    document["sources"].append(names)
    query = (
        "shape Name:\n    name: Text\n    mood: Mood\n    was: Mood | None\n\n"
        'source names: Name = postgres.table("app.names")\n\n'
        "query result:\n    from names\n    select distinct name, mood\n    order by name\n"
    )
    root = enums.write(tmp_path, "postgres", query, document=document)
    result = enums.emitted(root, "postgres")
    assert result["status"] == "VERIFIED", result
    mark = "" if collation == "C" else " COLLATE C"
    sql = _short(result["sql"])
    assert sql.endswith(f"GROUP BY c0{mark}, c1 ORDER BY c0{mark} ASC"), sql


@pytest.mark.parametrize("target", SERVERS)
def test_an_output_is_described_as_the_text_that_it_shows(
    tmp_path: Path, target: str
) -> None:
    text = "pg_text" if target == "postgres" else "my_utf8mb4_text"
    plain = "query result:\n    from people\n    select id, was\n"
    for name, query in {"plain": plain, "staged": plain + "    order by id\n"}.items():
        document = enums.emitted(enums.write(tmp_path / name, target, query), target)
        column = document["columns"][1]
        assert column["logical_type"] == {
            "kind": "builtin",
            "name": "Text",
            "parameters": None,
        }
        shown = column["representation"]
        assert (shown["storage"], shown["nullable"]) == ({"kind": text}, True)
        assert shown["domain"]["labels"] == list(enums.LABELS)


def test_the_exports_of_postgresql_write_an_enum_as_its_label(tmp_path: Path) -> None:
    root = enums.write(
        tmp_path,
        "postgres",
        "query result:\n    from people\n    select id, mood\n    order by mood, id\n",
    )
    options = ("--project", root, "--emission-contract", "contract.json")
    cube = cli.run("export-cube", *options)
    assert cube.code == 0, cube.text
    # A cube over the table reads the label, and one over the query has it.
    for name in ("mood", "was", "felt"):
        dimension = (
            f"      - name: '{name}'\n        sql: 'CAST({{CUBE}}.\"{name}\" AS pg_catalog.text)'\n"
            "        type: 'string'\n"
        )
        assert cube.text.count(dimension) == 1
    assert cube.text.count("sql: '{CUBE}.\"mood\"'\n        type: 'string'") == 1
    out = tmp_path / "dbt"
    made = cli.run("export-dbt", *options, "--prefix", "p", "--output", out)
    assert made.code == 0, made.text
    models = "".join(path.read_text() for path in sorted(out.rglob("*.yml")))
    assert models.count('data_type: "text"') == 1
    # Labels in another order are no enum of the module.
    document = enums.contract("postgres", ("ok", "sad", "happy"))
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    assert (
        "incompatible with its declaration"
        in cli.run("export-cube", *options).err.decode()
    )


@pytest.mark.parametrize("target", SERVERS)
def test_a_rule_of_a_project_finds_a_value_that_is_no_label(
    tmp_path: Path, target: str
) -> None:
    root = enums.write(
        tmp_path, target, "query result:\n    from people\n    select id\n"
    )
    run = cli.run(
        *("emit-sql", "--project", root, "--all", "--kind", "check"),
        *("--dialect", target, "--emission-contract", "contract.json"),
    )
    assert run.code == 0, run.text
    checks = [c for i in run.json["items"] for c in i["document"]["checks"]]
    (rule,) = [c for c in checks if c["name"] == "people.was.enum.Mood"]
    assert (rule["kind"], rule["fields"]) == ("enum", ["was"])
    label = {
        "postgres": 'CAST("s"."was" AS pg_catalog.text){}',
        "mysql": "CAST(`s`.`was` AS CHAR CHARACTER SET utf8mb4){}",
    }[target]
    binary = ' COLLATE "C"' if target == "postgres" else " COLLATE utf8mb4_0900_bin"
    where = (
        f"WHERE {label.format('')} IS NOT NULL AND ({label.format(binary)} "
        "NOT IN ('sad', 'ok', 'happy'))"
    )
    assert rule["sql"].endswith(where) and where in rule["rows_sql"]


@pytest.mark.parametrize("target", SERVERS)
def test_a_union_all_shows_labels_and_sorts_them_by_the_declaration(
    tmp_path: Path, target: str
) -> None:
    query = (
        "query a:\n    from people\n    select v = mood\n\n"
        "query b:\n    from notes\n    select v = felt\n\n"
        "query both:\n    union all a, b\n\n"
        "query result:\n    from both\n    select v\n    order by v desc\n"
    )
    sql = _short(enums.sql(tmp_path, target, query))
    if target == "postgres":
        assert "FIELD" not in sql and sql.count("c0~ AS v") == 1
    else:
        # Each operand is a text before the set.
        assert len(re.findall(r"SELECT c0~ AS c0 FROM p\d AS o\d", sql)) == 2
        assert re.search(
            r"ORDER BY NULLIF\(FIELD\(c\d, 'sad', 'ok', 'happy'\), 0\) DESC", sql
        )
    alone = enums.sql(
        tmp_path / "set",
        target,
        query.partition("query result")[0].replace("query both", "query result"),
    )
    text = "pg_catalog.text" if target == "postgres" else "CHAR CHARACTER SET utf8mb4"
    assert alone.count(text) == 2


def test_mysql_makes_a_text_of_a_key_that_a_rollup_totals(tmp_path: Path) -> None:
    """The labels of the subtotals are no ENUM, whose number `+ 0` would be."""
    query = (
        "query result:\n    from people\n    group by rollup(mood)\n"
        '    select mood, n = count()\n    having mood > "sad"\n    order by mood\n'
    )
    sql = _short(enums.sql(tmp_path, "mysql", query))
    assert "SELECT mood~ AS c0, COUNT(*) AS c1 FROM app.people AS s0" in sql
    assert "GROUP BY mood~ WITH ROLLUP" in sql
    assert f"WHERE ({PLACE.format('c0~')} > 1)" in sql
    assert f"{PLACE.format('c2~')} ASC" in sql and "+ 0" not in sql


@pytest.mark.parametrize(
    ("test", "written"),
    [
        # An index of the ENUM serves these: the column has no cast.
        ('mood == "ok"', "(mood = 'ok'~)"),
        ('"ok" != mood', "('ok'~ <> mood)"),
        ('was in ("ok", "sad")', "(was IN ('ok'~, 'sad'~))"),
        ("was is None", "(was IS NULL)"),
        # Two columns can have two collations, of which neither tells `ok` from `OK`.
        ("mood == was", "(mood~ = was~)"),
        ('"ok" in (mood, was)', "('ok'~ IN (mood~, was~))"),
        ("same_value(mood, was)", "(mood~ <=> was~)"),
    ],
)
def test_mysql_compares_labels_by_their_characters(
    tmp_path: Path, test: str, written: str
) -> None:
    query = f"query result:\n    from people\n    where {test}\n    select id\n"
    assert f"WHERE {written}" in _short(enums.sql(tmp_path, "mysql", query))


def test_two_keys_of_a_window_are_the_column_itself(tmp_path: Path) -> None:
    query = (
        "query result:\n    from people\n"
        "    select id, r = rank() window(partition by was order by mood desc)\n"
    )
    for target in SERVERS:
        sql = _short(enums.sql(tmp_path / target, target, query))
        assert "OVER (PARTITION BY was ORDER BY mood DESC)" in sql


@pytest.mark.parametrize(
    ("labels", "way"),
    [
        (
            ("sad", "happy", "ok"),
            "The contract gives mood the labels sad, ok, happy, and enum Mood has sad, "
            "happy, ok: write the enum in the order of the database.",
        ),
        (
            ("sad", "ok"),
            "The contract gives mood the labels sad, ok, happy, and enum Mood has sad, "
            "ok: write the enum in the order of the database.",
        ),
        (
            ("sad", "ok", "happy", *(f"m{n}" for n in range(9))),
            "The contract gives mood the labels ... (3 labels), and enum Mood has ... m0 ... "
            "(label 4 of 12): write the enum in the order of the database.",
        ),
    ],
)
@pytest.mark.parametrize("target", SERVERS)
def test_the_labels_of_the_contract_are_those_of_the_enum(
    tmp_path: Path, target: str, labels: tuple[str, ...], way: str
) -> None:
    root = enums.write(
        tmp_path,
        target,
        "query result:\n    from people\n    select mood\n",
        labels=labels,
    )
    document = enums.emitted(root, target)
    # As for its other values, a contract is judged for each field of a source.
    assert _details(document) == [("PIE-B1001", "enum_labels_mismatch")] * 2
    first, second = document["blockers"]
    assert first["suggestion"] == way
    assert second["suggestion"] == way.replace(" mood ", " was ")
    assert [b["location"]["line"] for b in (first, second)] == [5, 6]


@pytest.mark.parametrize(
    ("target", "field", "change", "detail"),
    [
        ("postgres", "storage", {"kind": "pg_text"}, "contract_storage_mismatch"),
        (
            "mysql",
            "storage",
            {"kind": "my_varchar", "length": 9},
            "contract_storage_mismatch",
        ),
    ],
)
def test_an_enum_has_one_storage(
    tmp_path: Path, target: str, field: str, change: dict[str, Any], detail: str
) -> None:
    document = enums.contract(target)
    document["sources"][0]["fields"][1]["representation"][field] = change
    query = "query result:\n    from people\n    select mood\n"
    root = enums.write(tmp_path, target, query, document=document)
    assert _details(enums.emitted(root, target)) == [("PIE-B1002", detail)]


@pytest.mark.parametrize("wrong", ([], ["ok", "ok"], ["ok", 1], "ok"))
def test_a_contract_lists_each_label_once(tmp_path: Path, wrong: Any) -> None:
    document = enums.contract("mysql")
    document["sources"][0]["fields"][1]["representation"]["domain"]["labels"] = wrong
    query = "query result:\n    from people\n    select mood\n"
    root = enums.write(tmp_path, "mysql", query, document=document)
    errors = enums.emitted(root, "mysql")["cli_errors"]
    assert [error["path"] for error in errors] == [
        "sources/0/fields/1/representation/domain"
    ]


def test_two_types_of_postgresql_are_not_compared(tmp_path: Path) -> None:
    """The server has no `=` between two enum types, though their labels are the same."""
    document = enums.contract("postgres")
    document["sources"][1]["fields"][1]["representation"]["storage"]["name"] = "feeling"
    query = (
        "query result:\n    from people\n    inner join notes on notes.felt == people.mood\n"
        "    select id = people.id\n"
    )
    root = enums.write(tmp_path, "postgres", query, document=document)
    published = enums.emitted(root, "postgres")
    assert published["status"] == "BLOCKED"
    assert {code for code, _ in _details(published)} == {"PIE-B1003"}


@pytest.mark.parametrize("target", ("duckdb", "sqlite"))
def test_two_targets_have_no_storage_for_an_enum(tmp_path: Path, target: str) -> None:
    module: Any = duckdb if target == "duckdb" else sqlite
    fields = {
        name: tuple((f, "Int" if k == "Int" else "Text", n) for f, k, n in table)
        for name, table in enums.TABLES.items()
    }
    document = module.contract(
        *(module.source_entry(name, table) for name, table in fields.items())
    )
    read = enums.write(
        tmp_path / "read",
        target,
        "query result:\n    from people\n    select mood\n",
        document=document,
    )
    published = enums.emitted(read, target)
    assert _details(published)[0] == ("PIE-B1003", "enum_storage_not_admitted")
    assert published["blockers"][0]["suggestion"].endswith(
        "project has no storage for an enum: declare the field as Text and test its labels with a check."
    )
    # DuckDB takes each field of a table that a statement reads.
    status = "BLOCKED" if target == "duckdb" else "VERIFIED"
    unread = enums.write(
        tmp_path / "unread",
        target,
        "query result:\n    from people\n    select id\n",
        document=document,
    )
    assert enums.emitted(unread, target)["status"] == status
