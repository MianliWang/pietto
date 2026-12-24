from __future__ import annotations

from pathlib import Path

import _pietto_cli_public as cli_public
import pytest

import pietto.sql as sql_api

HINT = "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */"
SOURCE = """shape User:
    id: Int
    age: Int | None
    name: Text

source users: User = mysql.table("app.users")

"""
COUNTS = """table counts:
    from users
    group by:
        age
    select:
        age
        n = count()

"""


def test_mysql_render_helpers_stay_out_of_the_public_sql_api() -> None:
    for name in (
        "quote_identifier",
        "quote_qualified_identifier",
        "render_literal",
    ):
        assert name not in sql_api.__all__


@pytest.mark.parametrize(
    ("before", "body", "ctes", "after"),
    [
        pytest.param("", "    from users\n    select id\n", 0, "\n", id="select"),
        pytest.param(
            "",
            "    from users\n    select distinct id\n",
            0,
            " DISTINCT\n",
            id="distinct",
        ),
        pytest.param(COUNTS, "    from counts\n    select n\n", 1, "\n", id="with"),
        pytest.param(
            COUNTS,
            "    from users\n    let c = counts\n    full join c on c.age == users.age\n"
            "    select:\n        id = users.id\n        n = c.n\n",
            1,
            "\n",
            id="full join",
        ),
        pytest.param(
            "",
            '    from users\n    where name == "SELECT /*+ */ ("\n    select id\n',
            0,
            "\n",
            id="text that looks like a hint",
        ),
    ],
)
def test_a_mysql_statement_pins_its_switches_after_its_own_select(
    tmp_path: Path, before: str, body: str, ctes: int, after: str
) -> None:
    """The hint stands once in each statement, before DISTINCT: MySQL reads none
    from the SELECT of a CTE or of a derived table, such as a FULL JOIN's arms.
    PostgreSQL's SQL has none."""

    source = f"{SOURCE}{before}query result:\n{body}"
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sqls = [item["sql"] for item in run.json["artifacts"]]
    assert [sql.count(HINT) for sql in sqls] == [1] * (ctes + 1)
    assert [sql.count("SET_VAR(") for sql in sqls] == [1] * (ctes + 1)
    head, tail = sqls[-1].split(HINT)
    assert tail.startswith(after)
    if ctes:
        assert head.startswith("WITH ") and head.endswith("\n)\nSELECT ")
    else:
        assert head == "SELECT "

    postgres = source.replace("mysql.table", "postgres.table")
    run = cli_public.emit_sql(tmp_path, postgres, "postgres", "--format", "json")
    assert run.code == 0 and "SET_VAR(" not in run.json["artifacts"][-1]["sql"]


@pytest.mark.parametrize(
    ("bound", "switch"),
    [
        ("<= v.age", ",index_merge_intersection=off"),
        (">= 2154.5", ",index_merge_intersection=off"),
        ("<= 1", ""),
    ],
    ids=["field", "literal that rounds to the greatest year", "literal"],
)
def test_a_mysql_file_intersects_no_indexes_beside_a_bound_that_can_be_an_equality(
    tmp_path: Path, bound: str, switch: str
) -> None:
    """MySQL puts the 0 of `v.age == 0` in the place of `v.age` elsewhere, reads
    `u.age <= 0` as `==` where 0 is the type's least value, and loses rows where it
    intersects the indexes of two such tests. Beside a YEAR it rounds 2154.5 to 2155,
    the greatest one."""

    source = f"""{SOURCE}query result:
    from users
    let v = users
    cross join v
    where v.age == 0 and any(
        u.name != users.name or (u.name == "a" and u.age {bound}) for u in users)
    select:
        id = users.id
"""
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    (statement,) = run.json["artifacts"]
    assert statement["sql"].count("SET_VAR(") == 1
    assert HINT.replace("firstmatch=on", f"firstmatch=on{switch}") in statement["sql"]
