"""MySQL's small and unsigned integers and `YEAR` in project SQL: a value is a BIGINT where the
query computes with it, and the column itself where an index can serve it."""

from __future__ import annotations

import json
from pathlib import Path
import re
from typing import Any

import pytest

import _pietto_sql_emission as probe

RANGES = {
    "my_tinyint": (-128, 127),
    "my_mediumint": (-8388608, 8388607),
    "my_utinyint": (0, 255),
    "my_usmallint": (0, 65535),
    "my_umediumint": (0, 16777215),
    "my_uint": (0, 4294967295),
    "my_ubigint": (0, 9223372036854775807),
    "my_year": (0, 2155),
    "my_bigint": (-9223372036854775808, 9223372036854775807),
}
STORAGES = {
    "id": "my_ubigint",
    "owner": "my_ubigint",
    "qty": "my_uint",
    "stars": "my_tinyint",
    "made": "my_year",
    "sold": "my_year",
    "total": "my_bigint",
}
FIELDS = (
    *((name, "Int", name != "id") for name in STORAGES),
    ("price", "Decimal(9, 2)", True),
    ("rate", "Float", True),
)
CAST = {"id": "-(-`{}`)", "owner": "-(-`{}`)"}


def _representation(kind: str, nullable: bool, **domain: str) -> dict[str, Any]:
    least, most = RANGES[kind]
    whole = {"kind": "int_range", "min": str(least), "max": str(most)}
    return {
        "storage": {"kind": kind},
        "nullable": nullable,
        "domain": whole | domain,
    }


def _document(
    directory: Path,
    query: str,
    *,
    entry: str = "query result:",
    policy: str = "preserve_literals",
    target: str = "mysql",
    representations: dict[str, Any] | None = None,
) -> dict[str, Any]:
    protocol = {"key": "parameter_protocol", "scope": "statement"}
    protocol["value"] = "mysql_prepared" if target == "mysql" else "postgres_extended"
    stored = {
        name: _representation(kind, name != "id") for name, kind in STORAGES.items()
    }
    _, data = probe.temporal_case(
        directory,
        target,
        query,
        policy,
        fields=FIELDS,
        entry=entry,
        environment=[protocol],
        representations=stored | (representations or {}),
    )
    return json.loads(data)


def _sql(directory: Path, query: str, **project: Any) -> str:
    """The verified SQL without its hint, `CAST(n AS SIGNED)` of a number as n."""
    document = _document(directory, query, **project)
    assert document["status"] == "VERIFIED", document.get("blockers")
    sql = re.sub(r"/\*\+.*?\*/ ", "", document["sql"])
    return re.sub(r"CAST\((\d+|\?) AS SIGNED\)", r"\1", sql)


def _condition(sql: str, opened: str) -> str:
    """What follows `opened`, without the names of the relations."""
    found = re.split(r"\) SELECT|`p1`", sql.partition(opened)[2])[0]
    return re.sub(r"`\w+`\.(?=`)", "", found)


def _written(test: str) -> str:
    """A test as this file writes it: `[c]` is a column under its cast."""
    test = re.sub(
        r"\[(\w+)\]",
        lambda m: CAST.get(m[1], "CAST(`{}` AS SIGNED)").format(m[1]),
        test,
    )
    return re.sub(
        rf"(?<!`)\b({'|'.join(dict(STORAGES))}|price|rate)\b(?!`)", r"`\1`", test
    )


TESTS = {
    # MySQL compares two integers by their values, whatever their types are.
    "owner == 7": "(owner = 7)",
    "7 > qty": "(7 > qty)",
    "qty == -1": "(qty = (-1))",
    "qty in (5, 5000000000)": "(qty IN (5, 5000000000))",
    "owner in (5, 7)": "(owner IN (5, 7))",
    "0 <= stars <= 300": "(stars BETWEEN 0 AND 300)",
    "total == owner": "(total = owner)",
    "qty != stars": "(qty <> stars)",
    "owner is None": "(owner IS NULL)",
    # A computed value is a BIGINT.
    "qty - 6 < 0": "(([qty] - 6) < 0)",
    "owner == -qty": "(owner = (0 - [qty]))",
    "total > owner - 1": "(total > ([owner] - 1))",
    # It turns a number beside a YEAR into a year: 24 into 2024, 1900 into 0.
    "made == 2024": "(made = 2024)",
    "made in (1901, 2155)": "(made IN (1901, 2155))",
    "made == sold": "(made = sold)",
    "made == 24": "([made] = 24)",
    "made > 1900": "([made] > 1900)",
    "made in (2024, 24)": "([made] IN (2024, 24))",
    "made < total": "([made] < total)",
    "made is not None": "(made IS NOT NULL)",
    # An IN of several options compares the 64 bits of its columns: 2^64 - 1 is -1 there.
    "owner in (5, total)": "([owner] IN (5, total))",
    "total in (owner, 5)": "(total IN ([owner], 5))",
    "owner in (total,)": "(owner IN (total))",
    "qty in (5, total)": "(qty IN (5, total))",
    # Another type than an integer.
    "owner > 1.5": "([owner] > CAST(1.5 AS DECIMAL(2,1)))",
    "qty < rate": "(CAST([qty] AS DOUBLE) < rate)",
}


@pytest.mark.parametrize("size", [1280, 1300])
@pytest.mark.parametrize("chain", ["o <= n <= None", "None <= o <= n"])
def test_missing_bound_on_tinyints_fits_the_artifact_limit(
    tmp_path: Path, size: int, chain: str
) -> None:
    columns = ", ".join(f"v{i} = {chain}" for i in range(size))
    _, data = probe.temporal_case(
        tmp_path,
        "mysql",
        f"    from rows\n    select {columns}\n",
        entry="query result:",
        fields=[("id", "Int", False), ("n", "Int", True), ("o", "Int", True)],
        representations={
            name: _representation("my_tinyint", True) for name in ("n", "o")
        },
    )
    doc = json.loads(data)
    assert doc["status"] == "VERIFIED", doc.get("blockers")
    assert doc["sql"].count(" BETWEEN ") == size
    assert "CAST(NULL AS SIGNED)" not in doc["sql"]


@pytest.mark.parametrize("operator", ["union", "intersect", "except"])
@pytest.mark.parametrize("quantifier", ["all", "distinct"])
def test_missing_bound_after_a_set_keeps_one_template(
    tmp_path: Path, operator: str, quantifier: str
) -> None:
    # All operands contribute to the range, even for a row from the first.
    statements = []
    for value in (1, 9007199254740993):
        entry = f"""table first:
    from rows
    select stars, total

table second:
    from rows
    select stars = stars + {value}, total

table common:
    {operator} {quantifier} first, second

query result:"""
        doc = _document(
            tmp_path / str(value),
            "    from common\n    select z = not (stars <= total <= None)\n",
            entry=entry,
            policy="bind_safe_literals",
        )
        assert doc["status"] == "VERIFIED", doc.get("blockers")
        assert doc["sql"].count("?") == 1
        statements.append(doc["sql"])
    assert statements[0] == statements[1]
    assert "AND CAST(NULL AS SIGNED)" in statements[0]


def test_missing_bound_uses_storage_even_beside_a_wide_integer(tmp_path: Path) -> None:
    sql = _sql(
        tmp_path,
        """    from rows
    select:
        low = None <= qty <= total
        high = owner <= stars <= None
        wide = owner <= total <= None
""",
        representations={"total": _representation("my_bigint", True, min="0", max="1")},
    )
    assert "BETWEEN NULL AND" in sql
    assert sql.count("AND NULL)") == 1
    # A small declared domain does not narrow the storage of a BIGINT.
    assert sql.count("AND CAST(NULL AS SIGNED)") == 1


@pytest.mark.parametrize("test", TESTS)
def test_a_test_reads_the_column_itself_beside_integers(
    tmp_path: Path, test: str
) -> None:
    query = f"    from rows\n    where {test}\n    select id\n"
    sql = _sql(tmp_path / "p", query)
    assert _condition(sql, "WHERE ") == _written(TESTS[test])


@pytest.mark.parametrize(
    ("test", "written"),
    [("owner == p", "(owner = ?)"), ("made == p", "([made] = ?)")],
)
def test_a_parameter_is_any_integer(tmp_path: Path, test: str, written: str) -> None:
    query = f"    from rows\n    where {test}\n    select id\n"
    sql = _sql(tmp_path / "p", query, entry="query result(p: Int):")
    assert _condition(sql, "WHERE ").replace("  ", " ") == _written(written)


def test_a_year_that_is_bound_can_be_another_number(tmp_path: Path) -> None:
    query = "    from rows\n    where made == 2024 and owner == 7\n    select id\n"
    sql = _sql(tmp_path / "p", query, policy="bind_safe_literals")
    assert _condition(sql, "WHERE ") == _written("(([made] = ?) AND (owner = ?))")


VALUES = {
    "owner - 6": "([owner] - 6)",
    "-stars": "(0 - [stars])",
    "coalesce(made, 0)": "COALESCE([made], 0)",
    "qty if made == 24 else total": (
        "(CASE WHEN ([made] = 24) THEN [qty] ELSE total END)"
    ),
}


@pytest.mark.parametrize("value", VALUES)
def test_a_value_is_a_signed_bigint(tmp_path: Path, value: str) -> None:
    sql = _sql(tmp_path / "p", f"    from rows\n    select id, x = {value}\n")
    shown = re.sub(r"`\w+`\.(?=`)", "", sql)
    assert f"SELECT `id` AS `id`, {_written(VALUES[value])} AS `x`" in shown


CLAUSES = {
    "outputs": (
        "    select id, owner, made\n",
        ["`s0`.`id` AS `id`", "`s0`.`owner` AS `owner`", "`s0`.`made` AS `made`"],
    ),
    "groups": (
        "    group by made\n    select made, hi = max(owner)\n",
        ["GROUP BY `s0`.`made`", "-(-MAX(`s0`.`owner`))"],
    ),
    "totals": (
        "    select n = count(owner), t = sum(qty)\n",
        ["COUNT(`s0`.`owner`)", "SUM(CAST(`s0`.`qty` AS SIGNED))"],
    ),
    "order": (
        "    where owner is not None\n    select id, qty\n    order by qty desc nulls last, id\n    limit 3\n",
        ["`s0`.`qty` AS", "DESC"],
    ),
    "windows": (
        "    select:\n        id\n"
        "        r = rank() window(partition by made order by id)\n"
        "        p = lag(qty) window(order by id)\n",
        [
            "OVER (PARTITION BY `s0`.`made` ORDER BY `s0`.`id` ASC)",
            "LAG(CAST(`s0`.`qty` AS SIGNED))",
        ],
    ),
    "distinct count": (
        "    select k = count_distinct(qty)\n",
        ["COUNT(DISTINCT `s0`.`qty`)"],
    ),
    # MySQL computes the bounds of the frame in the type of the key.
    "range frame": (
        "    select:\n        id\n"
        "        t = sum(total) window(order by id range between 5 preceding and current row)\n",
        ["ORDER BY -(-`s0`.`id`) ASC RANGE BETWEEN"],
    ),
    "join": (
        "    let o = rows\n    left join o on o.owner == rows.total and o.made == rows.made\n"
        "    select id = rows.id, x = o.owner - 6\n",
        [
            "(`m1`.`owner` = `m0`.`total`)",
            "(`m1`.`made` = `m0`.`made`)",
            "(-(-`t0`.`c10`) - 6)",
        ],
    ),
}


@pytest.mark.parametrize("clause", CLAUSES)
def test_a_relation_hands_the_column_on(tmp_path: Path, clause: str) -> None:
    query, parts = CLAUSES[clause]
    sql = _sql(tmp_path / "p", f"    from rows\n{query}")
    for part in parts:
        assert part in sql
    if clause in ("outputs", "order"):
        assert "CAST(" not in sql and "-(-" not in sql


@pytest.mark.parametrize("operation", ("union all", "union distinct"))
def test_a_set_and_a_later_query_compute_in_bigint(
    tmp_path: Path, operation: str
) -> None:
    """MySQL would give the set the type DECIMAL(20, 0)."""
    entry = (
        "table a:\n    from rows\n    select v = owner\n\n"
        "table b:\n    from rows\n    select v = total\n\n"
        f"table s:\n    {operation}:\n        from a\n        from b\n\nquery result:"
    )
    sql = _sql(
        tmp_path / "p", "    from s\n    where v - 6 < 0\n    select v\n", entry=entry
    )
    assert re.search(r"SELECT -\(-`o0`\.`c0`\) AS `c0`", sql)
    assert "(`s4`.`c0` - 6)" in sql or re.search(r"\(`\w+`\.`c0` - 6\)", sql)


def test_a_later_query_casts_the_column_that_it_gets(tmp_path: Path) -> None:
    entry = "table d:\n    from rows\n    select distinct qty\n\nquery result:"
    query = "    from d\n    where qty > 3\n    select qty, x = qty - 6\n"
    sql = _sql(tmp_path / "p", query, entry=entry)
    assert re.search(r"\(`\w+`\.`c0` > 3\)", sql)
    assert re.search(r"\(CAST\(`\w+`\.`c0` AS SIGNED\) - 6\) AS `x`", sql)


def test_membership_in_a_relation_compares_the_columns(tmp_path: Path) -> None:
    entry = "table s:\n    from rows\n    where owner is not None\n    select owner\n\nquery result:"
    query = "    from rows\n    where total in s and qty in s and made in s\n    select id\n"
    sql = re.sub(r"`\w+`\.(?=`)", "", _sql(tmp_path / "p", query, entry=entry))
    for value in ("`total`", "`qty`", "CAST(`made` AS SIGNED)"):
        assert f"({value} IN (SELECT `c0` FROM " in sql


@pytest.mark.parametrize(
    ("on", "written"),
    [
        # MySQL takes the column that stands first for the other one, and a CAST for none.
        (
            "r.total == rows.qty and same_value(rows.qty, r.total)"
            " and r.stars == rows.qty + 0",
            "((`qty` = `total`) AND (COALESCE(CAST(`qty` AS SIGNED)) <=> `total`"
            " AND CAST(`qty` AS SIGNED) <=> COALESCE(`total`)))",
        ),
        # Written twice, each column is as bare as in the equality itself.
        (
            "r.id == rows.owner and r.total == rows.owner + 0"
            " and rows.total == r.id + 0",
            "(COALESCE(`id`) = `owner` AND `id` = COALESCE(`owner`))",
        ),
    ],
)
def test_the_relation_of_a_not_in_names_the_column_of_a_value_first(
    tmp_path: Path, on: str, written: str
) -> None:
    entry = (
        f"table s:\n    from rows\n    let r = rows\n    inner join r on {on}\n"
        "    select v = rows.id\n\nquery result:"
    )
    query = "    from rows\n    where id not in s\n    select id\n"
    sql = _sql(tmp_path / "p", query, entry=entry)
    assert written in re.sub(r"`\w+`\.(?=`)", "", sql)


KNOWN = (
    "table known:\n    from rows\n    where total < 9\n"
    "    select id, owner, total, price, rate, x = owner % 16\n\n"
)
OTHER = "    from rows\n    {} join known on {}\n    select rows.id\n"
KEPT = "CASE WHEN {} THEN {} END"


@pytest.mark.parametrize(
    ("query", "guarded"),
    [
        # A value has the guard around it, as a quotient has.
        (
            "    from known\n    where x == 5\n    select id\n",
            KEPT.format("kept", "(-(-c1) % 16)"),
        ),
        (
            "    from known\n    where owner - 6 < 0\n    select id\n",
            "(" + KEPT.format("kept", "(-(-c1) - 6)") + " < 0)",
        ),
        # A test and a JOIN have it around the column, so an index serves the other side.
        (
            "    from known\n    where owner > 1.5\n    select id\n",
            "(" + KEPT.format("kept", "-(-c1)") + " > CAST(1.5 AS DECIMAL(2,1)))",
        ),
        (
            "    from known\n    where total in (owner, 5)\n    select id\n",
            "(c2 IN (" + KEPT.format("kept", "-(-c1)") + ", 5))",
        ),
        (
            OTHER.format("inner", "known.owner == rows.price"),
            "(CAST(" + KEPT.format("kept", "-(-c1)") + " AS DECIMAL(21,2)) = price)",
        ),
        # MySQL tests a condition on a set in each of its operands.
        (
            "    let both:\n        union all:\n            from known\n"
            "            from known\n    from both\n    where owner == 5\n    select id\n",
            "(SELECT -(-c0) AS c0, " + KEPT.format("kept", "-(-c1)") + " AS c1",
        ),
        # A test of the ON filters as the relation's own `where` does.
        (
            "    let o = rows\n    from rows\n"
            "    inner join o on o.total < 9 and o.owner == rows.rate\n"
            "    select rows.id\n",
            "(CAST(" + KEPT.format("(total < 9)", "-(-owner)") + " AS DOUBLE) = rate)",
        ),
        # So does a test of the column itself, which reads it without the check.
        (
            "    let o = rows\n    from rows\n"
            "    inner join o on o.owner < 9 and o.owner == rows.rate\n"
            "    select rows.id\n",
            "(CAST(" + KEPT.format("(owner < 9)", "-(-owner)") + " AS DOUBLE) = rate)",
        ),
        (
            OTHER.format("inner", "same_value(known.owner, rows.total)"),
            "(" + KEPT.format("kept", "-(-c1)") + " <=> total)",
        ),
        # MySQL joins a LEFT JOIN as an inner one through an IF, whose second value fails for no row.
        (
            OTHER.format("left", "known.id == rows.id").replace(
                "    select", "    where known.owner > 1.5\n    select"
            ),
            "(IF(kept, -(-c10), CAST(c10 AS SIGNED)) > CAST(1.5 AS DECIMAL(2,1)))",
        ),
    ],
)
def test_a_filter_stands_before_the_check_of_an_unsigned_bigint(
    tmp_path: Path, query: str, guarded: str
) -> None:
    """MySQL merges `known` and tests the reader's condition first, so `-(-x)` failed for a value
    above the largest Int that `where total < 9` removes."""
    sql = _sql(tmp_path / "p", query, entry=f"{KNOWN}query result:")
    assert guarded in re.sub(r"`\w+`\.(?=`)", "", sql).replace("`", "")


@pytest.mark.parametrize(
    "test", ["owner == 7", "owner in (5, 7)", "owner is None", "total < 7"]
)
def test_a_column_that_stands_for_itself_has_no_guard(
    tmp_path: Path, test: str
) -> None:
    query = f"    from known\n    where {test}\n    select id\n"
    sql = _sql(tmp_path / "p", query, entry=f"{KNOWN}query result:")
    assert "kept" not in sql and "CASE" not in sql


@pytest.mark.parametrize(
    ("target", "field", "representation"),
    [
        ("mysql", "stars", _representation("my_tinyint", True, max="128")),
        ("mysql", "qty", _representation("my_uint", True, min="-1")),
        ("mysql", "made", _representation("my_year", True, max="2156")),
        ("postgres", "qty", _representation("my_uint", True)),
    ],
)
def test_a_contract_states_no_more_than_the_type_holds(
    tmp_path: Path, target: str, field: str, representation: dict[str, Any]
) -> None:
    own: dict[str, Any] = {}
    if target == "postgres":
        own = {
            name: _representation("my_bigint", name != "id")
            | {"storage": {"kind": "pg_int8"}}
            for name in STORAGES
        }
    query = f"    from rows\n    select {field}\n"
    given = own | {field: representation}
    found = _document(tmp_path / "p", query, target=target, representations=given)
    details = {blocker["subject"]["detail"] for blocker in found["blockers"]}
    assert details == {"contract_storage_mismatch"}
