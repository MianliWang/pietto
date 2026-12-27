"""Phase66 pre-Slice16 completion corrective closure: G1 and G3 repairs, G2-G6 evidence.

G1: one named window declaration no longer collapses distinct use-local
specifications. G3 (R15-INT-OFFSET-V1): every finite frame offset is a signed64
count or distance, and every RANGE threshold an exact signed64 value. G2, G4, G5
and G6 close promised witnesses without changing product semantics. Expected
values below are derived by hand or from the fixture rows, never from the
emitter under test.
"""

from __future__ import annotations

from collections import Counter
import json
from pathlib import Path
import re
import tempfile
from typing import Any

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import _pietto_target_conformance_cases as cases
from _pietto_sql_emission_document import mysql_hint

TARGETS = ("postgres", "mysql")


@pytest.mark.parametrize("part", ["namespace", "name", "column"])
def test_mysql_physical_identifiers_reject_trailing_ascii_whitespace(tmp_path, part):
    case = probe.native_fixture("mysql", "preserve")
    contract = json.loads(case["contract"])
    source = contract["sources"][0]
    owner = source["fields"][0] if part == "column" else source["relation"]
    owner[part] = "daily\tdata\xa0"
    _, data = probe.compile_case(tmp_path, case["source"], probe.encoded(contract))
    assert emission_public.decode_public(data)["status"] == "VERIFIED"

    owner[part] += "\v"
    _, data = probe.compile_case(tmp_path, case["source"], probe.encoded(contract))
    refused = json.loads(data)
    assert refused["status"] == "BLOCKED"
    [blocker] = refused["blockers"]
    kind = "column" if part == "column" else "source"
    assert blocker["subject"]["detail"] == f"{kind}_identifier_unrepresentable"


def test_mysql_materialized_narrow_remainders_keep_a_bigint_result(tmp_path):
    source, contract = probe.mysql_analytics("narrow_remainder")
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    result = emission_public.decode_public(data)
    assert result["status"] == "VERIFIED"
    assert result["sql"].count(" AS SIGNED) % ") == 3
    assert all(
        c["representation"]["storage"] == {"kind": "my_bigint"}
        for c in result["columns"]
    )
    # Equal-length substitution changes only the first physical cast.
    result["sql"] = result["sql"].replace(" AS SIGNED)", " AS DOUBLE)", 1)
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(result))


@pytest.mark.parametrize("default", ["雪" * 22, "😺" * 128, "a" * 513])
def test_mysql_text_navigation_checks_physical_and_logical_widths(tmp_path, default):
    source, contract = probe.mysql_analytics("navigation")
    source = source.replace("雪" * 22, default)
    _, data = probe.compile_case(tmp_path, source, probe.encoded(contract))
    result = json.loads(data)
    if len(default.encode()) > 512:
        assert result["status"] == "BLOCKED"
        assert (
            result["blockers"][0]["subject"]["detail"] == "window_default_not_admitted"
        )
        return
    assert result["status"] == "VERIFIED"
    prev = result["columns"][1]["representation"]
    assert prev["storage"] == {"kind": "my_varchar", "length": len(default.encode())}
    assert prev["domain"]["max_characters"] == max(len(default), 64)


@pytest.mark.parametrize(
    ("call", "literal", "reader", "shown"),
    (
        ("lag(None, 1, 3)", "nullif(3, 3)", "lag(v, 1, 3)", "w"),
        ("lead(3, 1, None)", "3", "lead(v, 1, None)", "w"),
        ("first_value(3)", "3", "first_value(v)", "w"),
        ("nth_value(3, 2)", "3", "nth_value(v, 2)", "w"),
        ('lag("x", 1, "none")', '"x"', "lag(v, 1)", 'coalesce(w, "none")'),
    ),
)
@pytest.mark.parametrize("target", TARGETS)
def test_a_literal_window_value_is_refused_with_a_way_that_works(
    tmp_path, target, call, literal, reader, shown
):
    def emitted(where, text):
        item = probe.parameterized_fixture(target, text)
        return json.loads(
            probe.compile_case(where, item["source"], item["contract"].encode())[1]
        )

    window = "window(order by id)"
    select = "    select:\n        id\n        w = "
    refused = emitted(
        tmp_path / "direct", f"query result:\n    from rows\n{select}{call} {window}\n"
    )
    (blocker,) = refused["blockers"]
    assert blocker["code"] == "PIE-B1003"
    assert blocker["subject"]["detail"] == "window_value_not_admitted"
    assert "select nullif(3, 3) for a None" in blocker["suggestion"]
    earlier = (
        f"table named:\n    from rows\n    select id, v = {literal}\n\n"
        f"table read:\n    from named\n{select}{reader} {window}\n\n"
        f"query result:\n    from read\n    select id, w = {shown}\n"
    )
    assert emitted(tmp_path / "earlier", earlier)["status"] == "VERIFIED"


@pytest.mark.parametrize(
    ("case", "variant", "derived", "nullable"),
    [
        ("S_set_domains", "nullable_intersect", 1, 2),
        ("S_set_domains", "nullable_except", 1, 2),
        # S_set_boundaries/except_read_twice: MySQL refuses an EXCEPT read twice.
        ("S_set_boundaries", "one_row_left_join", 1, 2),
        ("S_set_nesting", "right_nested_except", 1, 4),
        ("S_set_nesting", "left_fold_except", 0, 3),
        ("S_set_domains", "big_int_except_all", 0, 0),
        ("S_set_boundaries", "outer_consumer", 0, 0),
    ],
)
def test_mysql_set_readers_see_no_removed_row_and_no_null_as_zero(
    tmp_path, case, variant, derived, nullable
):
    """MySQL keeps the rows that an INTERSECT or EXCEPT removed in its table, where only
    a full scan skips them, and stores a NULL as 0 or '' where another operand's column
    is non-null. So a CTE copies its set, and every operand's column is nullable."""
    forms = {}
    for target in ("postgres", "mysql"):
        item = probe.fixture(target, case, variant)
        _, data = probe.compile_case(
            tmp_path / target, item["source"], item["contract"], item["policy"]
        )
        result = emission_public.decode_public(data)
        sql = result["sql"]
        forms[target] = (
            len(re.findall(r"\) AS `u\d` LIMIT 18446744073709551615\)", sql)),
            sql.count("IF(TRUE, "),
        )
    assert forms == {"postgres": (0, 0), "mysql": (derived, nullable)}
    for before, after in (
        ("IF(TRUE, ", "IF(NULL, "),
        (") AS `u", ") AS `x"),
        (" LIMIT 18446744073709551615)", " LIMIT 18446744073709551614)"),
    ):
        if before in sql:
            changed = probe.encoded({**result, "sql": sql.replace(before, after, 1)})
            with pytest.raises(ValueError):
                emission_public.decode_public(changed)


_SETS = """table a:
    from lhs
    select:
        k = {0}
table b:
    from rhs
    select:
        k = {1}
table s:
    {2}
query result:
    from lhs
    where lhs.key in s
    select:
        a = lhs.id
"""


def _without(document, role, text):
    """The document with each token of ``role`` spelled ``text`` taken out."""
    sql = document["sql"].encode()
    for token in sorted(document["ranges"], key=lambda item: -item["start"]):
        if token["role"] == role and sql[token["start"] : token["end"]] == text:
            end, cut = token["end"], token["end"] - token["start"]
            sql = sql[: token["start"]] + sql[end:]
            document["ranges"].remove(token)
            for item in document["ranges"]:
                item.update(
                    {k: item[k] - cut for k in ("start", "end") if item[k] >= end}
                )
    return {**document, "sql": sql.decode()}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("columns", "form", "numbers", "unions", "distinct"),
    [
        (("key", "key"), "intersect all a, b", 2, 0, 0),
        (("key", "id"), "intersect all a, b, a", 3, 0, 0),
        (("key", "key"), "except all a, b", 2, 0, 0),
        (("key", "key"), "except all a, b, b", 2, 1, 0),
        (("key", "key"), "union distinct a, b", 0, 1, 1),
        (("id", "key"), "union distinct a, b, a", 0, 2, 1),
        (("id", "id"), "union distinct a, b", 0, 1, 1),
        (("key", "key"), "except distinct a, b", 0, 0, 0),
    ],
)
def test_mysql_sets_number_their_copies_and_keep_none(
    tmp_path, target, columns, form, numbers, unions, distinct
):
    """MySQL's hash table for sets loses copies of a row in an INTERSECT ALL or EXCEPT ALL
    that outgrows its buffer, and a view loses the hint that turns the table off, so each
    operand numbers the copies and DISTINCT compares the numbered rows; what
    the operands of EXCEPT take away adds up, so one number runs through all of them.
    In the table of a UNION DISTINCT a key lookup finds no NULL and a semijoin takes rows
    for one, so such a CTE is SELECT DISTINCT over a UNION ALL."""
    item = probe.join_witness(target, _SETS.format(*columns, form))
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = emission_public.decode_public(data)
    sql = document["sql"]
    found = (
        sql.count("ROW_NUMBER() OVER (PARTITION BY "),
        sql.count(" UNION ALL "),
        sql.count("SELECT DISTINCT `u"),
    )
    if target == "postgres":
        assert found == (0, 0, 0) and form.split(" ", 2)[1].upper() in sql
        return
    assert found == (numbers, unions, distinct)
    assert " INTERSECT ALL " not in sql and " EXCEPT ALL " not in sql
    assert (" UNION DISTINCT " in sql) == (form.startswith("union") and not distinct)
    if numbers:
        changed = sql.replace("ROW_NUMBER() OVER", "DENSE_RANK() OVER", 1)
        with pytest.raises(ValueError):
            emission_public.decode_public(probe.encoded({**document, "sql": changed}))
    if distinct:
        with pytest.raises(ValueError, match="SET derived table"):
            emission_public.decode_public(
                probe.encoded(_without(document, "distinct", b"DISTINCT "))
            )


_KEPT = (
    "query f:\n    from rows\n    where flag and 7 / id != 2 and id != 0\n"
    "    select id, w = 9 / id\n"
    "query g:\n    from f\n    let r = w\n    where id != 0\n    select id, v = r\n"
    "query result:\n    from g\n    where v > 5\n    select id\n"
)
_LEFT_OUT = (
    "query f:\n    from rows\n    where flag\n    select id, w = coalesce(id, 0)\n"
    "query g:\n    from rows\n    left join f on f.id == rows.id\n"
    "    select rows.id, v = 7 / coalesce(f.id, 1), f.w\n"
    "query result:\n    from g\n    where v > 5\n    select id, w\n"
)
_OUTER_ON = (
    "query f:\n    from rows\n    select id, w = id\n"
    "query g:\n    from rows\n    left join f on f.id == rows.id and f.id != 0\n"
    "    select rows.id, v = 7 / f.id, f.w\n"
    "query result:\n    from g\n    where v > 5\n    select id, w\n"
)
_OWN_ON = (
    "query f:\n    from rows\n    where flag\n    select id\n"
    "query result:\n    from rows\n"
    "    left join f on f.id == rows.id and 7 / f.id > 0\n    select rows.id, i = f.id\n"
)
_OUTER_BARE = "(CAST(7 AS SIGNED) * 0 + `t0`.`c5` * 0)) AS `c1`"
_MINUS = _OUTER_ON.replace("v = 7 / f.id", "v = -(7 / f.id)")
_TWIN = (
    "query f:\n    from rows\n    select id, w = 7 / id\n"
    "query g:\n    from rows\n    left join f on f.id == rows.id and f.id != 0\n"
    "    select rows.id, v = f.w\n"
    "query result:\n    from g\n    where v > 5\n    select id\n"
)


@pytest.mark.parametrize(
    ("body", "before", "after", "why"),
    [
        # A test that the relation does not have, in `kept` and in a CASE.
        (
            _KEPT,
            "<> CAST(0 AS SIGNED)) AS `kept`",
            ">= CAST(0 AS SIGNED)) AS `kept`",
            "a test",
        ),
        (_KEPT, "CASE WHEN (`t3`.`c0` <> ", "CASE WHEN (`t3`.`c0` >= ", "a test"),
        (_KEPT, " IS TRUE AND ", " IS NULL AND ", "the AND of two tests"),
        # The reader of the hint finds the column by its label first.
        (_KEPT, " AS `kept` FROM ", " AS `keep` FROM ", "statement hint"),
        # A row left out has NULL in `c0`, but in `c1` what MySQL computes for it.
        (
            _LEFT_OUT,
            "(`m1`.`c0` IS NULL OR ",
            "(`m1`.`c0` <=> 123 OR ",
            "a row left out",
        ),
        # The hint depends on an OR beside a test for NULL.
        (
            _LEFT_OUT,
            "(`m1`.`c0` IS NULL OR ",
            "(`m1`.`c0` IS NULL AND",
            "statement hint",
        ),
        (
            _LEFT_OUT,
            "(`m1`.`c0` IS NULL OR ",
            "(`m1`.`c1` IS NULL OR ",
            "a column of a row",
        ),
        (
            _LEFT_OUT,
            "(`m1`.`c0` IS NULL OR ",
            "(`m1`.`c9` IS NULL OR ",
            "a column of a row",
        ),
        (_LEFT_OUT, " IS TRUE AS `kept`", " IS NULL AS `kept`", "of one value"),
        # The ON of a LEFT JOIN reads a row before the JOIN can leave it out.
        (_OWN_ON, "AND (IF(`m1`.`kept`, ", "AND (IF(`m1`.`keep`, ", "is declared"),
        # What the ON of the JOIN does not test of the row, and a row of its other input.
        (_OUTER_ON, " OR (`m1`.`c0` <> ", " OR (`m1`.`c0` >= ", "a joined row passes"),
        (
            _OUTER_ON,
            "(`m1`.`c0` IS NULL OR ",
            "(`m0`.`c0` IS NULL OR ",
            "a row left out",
        ),
        # The second value of a guard is the first without the failures of Pietto.
        (
            _OUTER_ON,
            _OUTER_BARE,
            _OUTER_BARE.replace("7", "8"),
            "the value of a row that is not kept",
        ),
        (_OUTER_ON, ", 1) * (CAST(7", ", 0) * (CAST(7", "."),
        (_MINUS, " * 0) * 0)) AS", " * 0)    )) AS", "a row that is not kept"),
        # A `bare` column is the output that it stands for, without its failures.
        (
            _TWIN,
            "`m1`.`bare2`)",
            "`m1`.`bare1`)",
            "the value of a row that is not kept",
        ),
        (
            _TWIN,
            " * 0 + `s0`.`order.id` * 0) AS `bare2`",
            "  DIV  `s0`.`order.id` * 0) AS `bare2`",
            "a column without failures",
        ),
        (
            _TWIN,
            " * 0 + `s0`.`order.id` * 0) AS `bare2`",
            " * 0 + `s0`.`order.id` * 1) AS `bare2`",
            "a column without failures",
        ),
    ],
)
def test_mysql_kept_rows_are_those_of_the_relation(tmp_path, body, before, after, why):
    """A CASE computes a value only for the rows that its relation keeps, which each
    CTE tells by its column `kept`. The replay takes only a test that every row of the
    body passes: any other would turn a row's value into NULL."""
    item = probe.parameterized_fixture("mysql", body, protocol=False)
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    assert before in sql, sql
    changed = {**document, "sql": sql.replace(before, after, 1)}
    with pytest.raises(ValueError, match=why):
        emission_public.decode_public(probe.encoded(changed))


_FINAL = """table a:
    from lhs
    select:
        K = id
        k = key
table b:
    from rhs
    select:
        K = id
        k = key
query result:
    {}
"""


@pytest.mark.parametrize("form", ["intersect all a, b", "except all a, b, b"])
def test_mysql_final_numbered_sets_name_their_columns_by_position(tmp_path, form):
    """A derived table of MySQL takes labels that differ only in case for one name, so
    a final numbered set names its columns by position there and labels them outside."""
    item = probe.join_witness("mysql", _FINAL.format(form))
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = emission_public.decode_public(data)
    assert [column["label"] for column in document["columns"]] == ["K", "k"]
    assert (
        f"SELECT {mysql_hint(sets=True)} `u2`.`c0` AS `K`, `u2`.`c1` AS `k` FROM ((SELECT "
        in document["sql"]
    )
    assert " AS `K`, " not in document["sql"].split(" FROM ((SELECT ", 1)[1]


_FLOAT_SET = """table a:
    from rows
    select r = ratio, k = id
table b:
    from rows
    where id > 1
    select r = ratio, k = id
table s:
    {}
query result:
    from s
    select r, k
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("form", "tags", "numbers", "having"),
    [
        ("union distinct a, b", [], 0, ""),
        ("union distinct a, b, a", [], 0, ""),
        ("intersect distinct a, b", [1, 2], 0, " HAVING MIN(s) = 1 AND MAX(s) = 2"),
        (
            "intersect all a, b, a",
            [1, 2, 3],
            3,
            " HAVING MIN(s) = 1 AND MAX(s = 2) = 1 AND MAX(s) = 3",
        ),
        ("except distinct a, b, a", [1, 2, 2], 0, " HAVING MAX(s) = 1"),
        ("except all a, b", [1, 2], 2, " HAVING MAX(s) = 1"),
        ("except all a, b, a", [1, 2], 2, " HAVING MAX(s) = 1"),
    ],
)
def test_mysql_sets_of_float_rows_are_groups_of_all_their_rows(
    tmp_path, target, form, tags, numbers, having
):
    """MySQL keeps -0.0 and 0.0 apart in the table of a set operation. So a set with a
    Float column groups the rows of a UNION ALL by `x + 0e0`, one key for both zeros, and
    shows 0.0 for either; tags say which operands have the row, and ALL numbers the
    copies. The rows a set removes stay in no table, so no LIMIT keeps them. PostgreSQL
    adds the zero to its operands."""
    item = probe.parameterized_fixture(target, _FLOAT_SET.format(form), protocol=False)
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = emission_public.decode_public(data)
    sql = document["sql"]
    if target == "postgres":
        assert form.split(" ", 2)[1].upper() in sql and "GROUP BY" not in sql
        operands = len(form.split(","))
        assert (
            len(re.findall(r'"c0" \+ 0e0 AS "\w+", "\w+"\."c1" AS ', sql)) == operands
        )
        changed = {**document, "sql": sql.replace(" + 0e0", "      ", 1)}
        with pytest.raises(ValueError):
            emission_public.decode_public(probe.encoded(changed))
        return
    assert [int(n) for n in re.findall(r", (\d+) AS `s` FROM ", sql)] == tags
    assert sql.count("ROW_NUMBER() OVER (PARTITION BY ") == numbers
    assert sql.count("`c0` + 0e0, ") == numbers + 1
    number = ", `u3`.`n`" if numbers else ""
    test = re.sub(r"\bs\b", "`u3`.`s`", having)
    assert f") AS `u3` GROUP BY `u3`.`c0` + 0e0, `u3`.`c1`{number}{test})" in sql
    shown = "ANY_VALUE(`u3`.`c0`) + 0e0 AS `c0`, `u3`.`c1` AS `c1`"
    assert f"(SELECT {shown} FROM (" in sql
    assert not re.search(r"INTERSECT|EXCEPT|UNION DISTINCT|LIMIT|IF\(TRUE", sql)
    changes = [(" + 0e0", "      "), ("ANY_VALUE(`u3`", "      MIN(`u3`")]
    changes += [(", 2 AS `s`", ", 1 AS `s`"), (" HAVING ", " WHERE  ")] if tags else []
    for before, after in changes:
        assert before in sql
        changed = {**document, "sql": sql.replace(before, after, 1)}
        with pytest.raises(ValueError):
            emission_public.decode_public(probe.encoded(changed))


def test_mysql_set_without_a_float_keeps_its_own_operation(tmp_path):
    item = probe.parameterized_fixture(
        "mysql",
        _FLOAT_SET.format("intersect distinct a, b").replace("r = ratio", "r = id > 1"),
        protocol=False,
    )
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    sql = emission_public.decode_public(data)["sql"]
    assert " INTERSECT DISTINCT " in sql and "GROUP BY" not in sql


_HINT = b"/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ "


def _hinted(document, text, at=None):
    """The document with ``text`` for its hint, no token for no text; or, once its hint is
    gone, with ``text`` as one right after the token ``at``."""
    old = at or next(r for r in document["ranges"] if r["role"] == "statement_hint")
    start, end = (at["end"] if at else old["start"]), old["end"]
    sql, ranges = document["sql"].encode(), []
    for item in document["ranges"]:
        if at or item is not old:
            moved = {
                k: item[k] + len(text) - (end - start)
                for k in ("start", "end")
                if item[k] > start or item[k] == start and k == "start"
            }
            ranges.append({**item, **moved})
        if item is old and text:
            token = {"role": "statement_hint", "start": start, "end": start + len(text)}
            ranges.append({**item, **token})
    sql = sql[:start] + text + sql[end:]
    return {**document, "sql": sql.decode(), "ranges": ranges}


@pytest.mark.parametrize(
    ("relation", "body"),
    [
        ("", "    from rows\n    select a = id\n"),
        ("", "    from rows\n    where id > 1\n    select a = id\n"),
        (
            "table kept:\n    from rows\n    select id\n",
            "    from kept\n    select a = id\n",
        ),
        (
            "table kept:\n    from rows\n    select distinct id\n",
            "    from kept\n    select a = id\n",
        ),
    ],
    ids=["select", "row", "named select", "named row"],
)
def test_a_mysql_statement_pins_its_optimizer_switches_once(relation, body):
    """MySQL's rows are right only with two optimizer switches on, so each statement
    sets them for itself, after its own SELECT: MySQL reads no hint of a CTE's."""
    source = f"{relation}query result:\n{body}"
    postgres = _build(_item("postgres", source))
    assert postgres["status"] == "VERIFIED" and "/*+" not in postgres["sql"]
    document = _build(_item("mysql", source))
    assert document["status"] == "VERIFIED"
    assert document["sql"].count("SET_VAR(") == 1
    before = document["sql"].split(_HINT.decode())[0]
    named = before != "SELECT "
    assert not named or before.endswith(") SELECT ")

    def refused(changed):
        with pytest.raises(ValueError):
            emission_public.decode_public(probe.encoded(changed))

    assert probe.encoded(_hinted(document, _HINT)) == probe.encoded(document)
    emission_public.decode_public(probe.encoded(document))
    for text in (
        b"",
        _HINT.replace(b"=on'", b"=on,hash_set_operations=off'"),
        _HINT.replace(b",firstmatch=on", b""),
        _HINT.replace(b"derived_merge=on", b"derived_merge=off"),
        _HINT.replace(b"firstmatch=on", b"firstmatch=on,semijoin=on"),
        _HINT.replace(b"/*+", b"/* "),
        _HINT.replace(b"*/ ", b"*/"),
        _HINT * 2,
    ):
        refused(_hinted(document, text))
    if named:
        bare = _hinted(document, b"")
        first = next(r for r in bare["ranges"] if r["role"] == "select")
        refused(_hinted(bare, _HINT, first))


_SIDES = """table a:
    from rows
    select k = id
table b:
    from rows
    where id > 1
    select k = id
"""
_SET = "table s:\n    except distinct a, b\n"


@pytest.mark.parametrize(
    ("body", "windows", "sets"),
    [
        ("query result:\n    intersect distinct a, b\n", False, True),
        ("query result:\n    intersect all a, b\n", False, True),
        ("query result:\n    except distinct a, b, a\n", False, True),
        ("query result:\n    except all a, b, a\n", False, True),
        (_SET + "query result:\n    from s\n    select k\n", False, True),
        (_SET + "query result:\n    union all a, s\n", False, True),
        (
            _SET + "table n:\n    union distinct s, a\n"
            "query result:\n    from n\n    select k\n",
            False,
            True,
        ),
        (
            _SET + "query result:\n    from rows\n    where rows.id not in s\n"
            "    select k = rows.id\n",
            False,
            True,
        ),
        (
            _SET + "query result:\n    from rows\n    left join s on s.k == rows.id\n"
            "    select:\n        i = rows.id\n        k = s.k\n",
            False,
            True,
        ),
        (
            _SET + "query result:\n    let c:\n        capture rows\n        from s\n"
            "        where s.k == rows.id\n        select k\n    from rows\n"
            "    where exists c\n    select k = rows.id\n",
            False,
            True,
        ),
        (
            _SET + "query result:\n    from rows\n    where rows.id in s\n"
            "    select k = sum(rows.ratio) window(order by rows.id)\n",
            True,
            True,
        ),
        ("query result:\n    union distinct a, b\n", False, False),
        (
            "table s:\n    union all a, b\nquery result:\n    from s\n    select k\n",
            False,
            False,
        ),
        (
            "table c:\n    from rows\n    select r = ratio\n"
            "query result:\n    except all c, c\n",
            False,
            False,
        ),
    ],
    ids=[
        "intersect distinct",
        "intersect all",
        "except distinct",
        "except all",
        "relation",
        "below union all",
        "below union distinct",
        "not in",
        "left join",
        "capture",
        "window sum",
        "union distinct",
        "union all",
        "groups of floats",
    ],
)
def test_a_mysql_statement_with_an_intersect_or_except_hashes_no_set(
    body, windows, sets
):
    """MySQL can fail by chance in the hash table of an INTERSECT or EXCEPT, so each
    statement that holds one, wherever it stands, turns the switch off; no other does."""
    document = _build(_item("mysql", _SIDES + body))
    assert document["status"] == "VERIFIED"
    sql, own = document["sql"], mysql_hint(windows=windows, sets=sets)
    assert bool(re.search(r"\) (INTERSECT|EXCEPT) DISTINCT \(", sql)) is sets
    assert sql.count("/*+") == sql.count(f"SELECT {own} ") == 1
    emission_public.decode_public(probe.encoded(document))
    other = mysql_hint(windows=windows, sets=not sets)
    hashed = mysql_hint(windows=windows, sets=True).replace("=off", "=on")
    for hint in (other, hashed):
        changed = _hinted(document, f"{hint} ".encode())
        with pytest.raises(ValueError):
            emission_public.decode_public(probe.encoded(changed))


_PAIR = """query result:
    from rows
    let r = rows
    {}
    select k = rows.id
"""
_JOINED = """table j:
    from rows
    let r = rows
    inner join r on r.id == rows.id
    select:
        k = rows.id
        w = rows.text
        o = r.id
query result:
    from j
    where {}
    select k
"""


@pytest.mark.parametrize(
    ("body", "again"),
    [
        (_PAIR.format("inner join r on r.id == rows.id or r.text == rows.text"), True),
        (_PAIR.format('left join r on r.id in (rows.id, 7) and r.text == "a"'), True),
        (
            _PAIR.format(
                "inner join r on not (r.id == rows.id and r.text == rows.text)"
            ),
            True,
        ),
        (
            _PAIR.format(
                'left join r on r.text == "a" and r.flag == rows.flag and r.id > rows.id'
            ),
            True,
        ),
        (
            _PAIR.format(
                "inner join r on r.text == rows.text and r.id >= rows.id and r.id <= 7"
            ),
            True,
        ),
        (
            _PAIR.format('left join r on r.text == "a" and r.id == rows.id and r.flag'),
            True,
        ),
        # MySQL turns a `not` inwards, to `is None` and `==`.
        (
            _PAIR.format(
                "left join r on not (r.flag is not None) and r.id == 7 and r.id > rows.id"
            ),
            True,
        ),
        (
            _PAIR.format(
                'inner join r on not (r.flag or r.text != "a") and r.id > rows.id'
            ),
            True,
        ),
        (
            "table held:\n    from rows\n    select:\n        key = id\n        text\n"
            "query result:\n    let c:\n        capture rows\n        from held\n"
            '        where held.text == "a" and held.key > rows.id\n        select key\n'
            "    from rows\n    select:\n        k = id\n        f = id in c\n",
            True,
        ),
        # And it folds a bound at the last value of a type to `==`, which only a literal
        # of another value tells not to be one.
        (
            _PAIR.format(
                'inner join r on r.text != rows.text or (r.text == "a" and r.id <= 0)'
            ),
            True,
        ),
        (
            _PAIR.format(
                "inner join r on r.text != rows.text"
                ' or (r.text == "a" and r.id <= len(""))'
            ),
            True,
        ),
        (
            "table low:\n    from rows\n    select:\n        id\n        text\n"
            "        zero = 0\n"
            + _PAIR.replace("let r = rows", "let r = low").format(
                "inner join r on r.text != rows.text"
                ' or (r.text == "a" and r.id <= r.zero)'
            ),
            True,
        ),
        (
            _PAIR.format(
                "let v = rows\n    cross join v\n    inner join r on r.text != rows.text"
                ' or (r.text == "a" and r.id <= v.id)\n    where v.id == 0'
            ),
            True,
        ),
        (_JOINED.format('w == "a" and k > 2'), True),
        (
            "query result:\n    from rows\n"
            "    where any(r.id == rows.id or r.text == rows.text for r in rows)\n"
            "    select k = id\n",
            True,
        ),
        (_PAIR.format('inner join r on r.id == rows.id and r.text == "a"'), False),
        (_PAIR.format("inner join r on r.id == rows.id and r.id > 3"), False),
        (
            _PAIR.format(
                'left join r on r.flag is not None and r.text == "a" and r.id > rows.id'
            ),
            False,
        ),
        (
            _PAIR.format(
                'inner join r on r.text != rows.text or (r.text == "a" and r.id <= 1)'
            ),
            False,
        ),
        (_PAIR.format("inner join r on r.id >= rows.id"), False),
        (_JOINED.format('w == "a" and o > 2'), False),
        (
            "query result:\n    from rows\n"
            '    where (id == 1 or text == "a") and id > 3\n    select k = id\n',
            False,
        ),
    ],
    ids=[
        "or",
        "list",
        "not and",
        "bound",
        "two bounds",
        "bool",
        "not is not None",
        "not or",
        "in, selected",
        "last value",
        "last value of a function",
        "last value below",
        "last value by an equality",
        "relation",
        "any",
        "equalities",
        "one equality",
        "is not None",
        "next to the last value",
        "one bound",
        "relation, two tables",
        "one table",
    ],
)
def test_a_mysql_statement_that_may_plan_a_table_again_intersects_no_indexes(
    body, again
):
    """MySQL loses rows where it plans a table again for each row and intersects two of
    its indexes, so a statement for which it may do that turns the switch off; no other
    does."""
    document = _build(_item("mysql", body))
    assert document["status"] == "VERIFIED"
    sql, own = document["sql"], mysql_hint(again=again)
    assert sql.count("/*+") == sql.count(f"SELECT {own} ") == 1
    emission_public.decode_public(probe.encoded(document))
    changed = _hinted(document, f"{mysql_hint(again=not again)} ".encode())
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(changed))


_STORED = {
    "grouped": "    group by:\n        id\n    select:\n        id\n        n = count()\n",
    "distinct": "    select distinct id, n = 1\n",
    "limited": "    select id, n = id\n    order by id\n    limit 5\n",
    "merged": "    where id > 1\n    select id, n = id\n",
}


def _joined(relation: str, joins: list[str], rest: str = "") -> str:
    """A query over `g` and one more read of `g` for each JOIN, by these kinds."""
    lets = "".join(f"    let g{at} = g\n" for at in range(len(joins)))
    on = "".join(
        f"    {kind} join g{at} on g.id == g{at}.id\n" for at, kind in enumerate(joins)
    )
    return (
        f"table g:\n    from rows\n{_STORED[relation]}"
        f"query result:\n{lets}    from g\n{on}{rest}    select k = g.id\n"
    )


_INNER = ["inner"] * 9
_TOP = (
    "    let top:\n        capture g\n        from rows\n        where rows.id < g.id\n"
    "        select v = rows.id\n        order by v\n        limit 1\n"
)
_NEST = (
    "    select id = g.id\nquery result:\n    from rows\n    left join nest on"
    " nest.id == rows.id\n    select k = rows.id\n"
)


@pytest.mark.parametrize(
    ("body", "many"),
    [
        (_joined("grouped", _INNER), 7),
        (_joined("grouped", _INNER[1:]), 0),
        (_joined("grouped", [*_INNER, "inner"]), 6),
        (_joined("grouped", ["inner"] * 13), 5),
        (_joined("grouped", ["inner"] * 19), 4),
        (_joined("distinct", _INNER), 7),
        (_joined("limited", _INNER), 7),
        (_joined("merged", _INNER), 0),
        (_joined("grouped", ["left"] * 12), 0),
        (_joined("grouped", [*_INNER[1:], "left"]), 7),
        (_joined("grouped", [*_INNER[2:], "left", "left"]), 0),
        (
            _joined("grouped", _INNER).replace("query result", "table nest", 1)[
                : -len("    select k = g.id\n")
            ]
            + _NEST,
            6,
        ),
        (_joined("grouped", _INNER, "    where g.id in (1, 2)\n"), 7),
        (
            _joined("grouped", _INNER, "    where any(x.id == g.n for x in rows)\n"),
            0,
        ),
        (
            _joined("grouped", _INNER, "    where g.id not in some\n").replace(
                "query result",
                "table some:\n    from rows\n    select id\nquery result",
            ),
            0,
        ),
        (
            _joined("grouped", _INNER, "    left join top on True\n")
            .replace("query result:\n", "query result:\n" + _TOP)
            .replace("select k = g.id", "select k = g.id, v = top.v"),
            0,
        ),
    ],
    ids=[
        *("ten", "nine", "eleven", "fourteen", "twenty"),
        *("distinct", "limited", "merged", "left"),
        *("nine and a left one", "eight and two left", "a nest of ten", "in a list"),
        *("any", "not in", "lateral"),
    ],
)
def test_a_mysql_statement_that_joins_many_stored_relations_is_planned_in_time(
    body, many
):
    """MySQL tries each order of the relations that it stores: ten took it more than 20
    seconds. A statement with nine and one relation more has it try fewer, the more it
    joins, but not beside an `any`, an `in` or a LATERAL table, where that has given wrong
    rows; no other does. A source can be a view with such a test, which MySQL merges, so
    the statement then makes no semijoin of it and no hash JOIN that can keep a row
    from a previous run of the test."""
    document = _build(_item("mysql", body))
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    again = "index_merge_intersection=off" in sql
    assert sql.count(mysql_hint(again=again, many=many)) == 1, sql
    emission_public.decode_public(probe.encoded(document))
    if many:
        # A test in a source view can run a hash JOIN again for every row.
        unsafe = mysql_hint(again=again, many=many).replace(
            ",block_nested_loop=off", ""
        )
        changed = _hinted(document, f"{unsafe} ".encode())
        with pytest.raises(ValueError):
            emission_public.decode_public(probe.encoded(changed))
    for other in {0, 4, 7} - {many}:
        hint = mysql_hint(again=again, many=other)
        changed = _hinted(document, f"{hint} ".encode())
        with pytest.raises(ValueError):
            emission_public.decode_public(probe.encoded(changed))
    postgres = _build(_item("postgres", body))
    assert postgres["status"] == "VERIFIED" and "SET_VAR" not in postgres["sql"]


@pytest.mark.parametrize(
    ("test", "batched"),
    [
        ("r.id == rows.id or r.id is None", True),
        ("r.id == rows.id or (r.id is None and rows.id is None)", True),
        ("not (r.id != rows.id and r.id is not None)", True),
        ("r.id == rows.id and (r.text == rows.text or r.text is None)", True),
        ("r.id == rows.id or r.id == 7", False),
        ("r.id == rows.id and r.text is None", False),
        ("r.id == rows.id or r.text is not None", False),
    ],
)
@pytest.mark.parametrize("place", ["on", "any"])
def test_a_mysql_statement_looks_no_none_up_in_batches(place, test, batched):
    """With `batched_key_access` MySQL looks the None of `rows.id` up in an index of a column that
    its table declares NOT NULL, whatever the program says of it, and finds a row."""
    body = {
        "on": _PAIR.format(f"left join r on ({test}) and r.id > 3"),
        "any": "query result:\n    from rows\n"
        f"    where not any(({test}) and r.id > 3 for r in rows)\n    select k = id\n",
    }[place]
    document = _build(_item("mysql", body))
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    assert sql.count(",batched_key_access=off')") == batched
    emission_public.decode_public(probe.encoded(document))
    own = sql[sql.index("/*+") : sql.index("*/") + 2]
    turn = (
        (",batched_key_access=off", "")
        if batched
        else ("')", ",batched_key_access=off')")
    )
    changed = _hinted(document, f"{own.replace(*turn)} ".encode())
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(changed))


_FIRST = "not any(x.id < rows.id for x in rows)"
_SECOND = "not any(y.id > rows.id + 3 for y in rows)"
_OWN = "not any(y.id > z.id + 3 for y in rows)"
_OWN_KEY = "not any(y.id > z.id for y in rows)"
_TWICE = "not any(x.id == z.id and {} for x in rows)"


@pytest.mark.parametrize(
    ("tests", "stored"),
    [
        (f"{_FIRST} and {_SECOND}", True),
        (f"{_FIRST} and {_OWN}", True),
        (f"{_FIRST} and z.id + z.id == 1", True),
        (f"{_OWN_KEY} and z.id + z.id == 1", True),
        (f"{_OWN_KEY} and not any(x.id < z.id for x in rows)", False),
        (f"any(w.id > z.id and {_FIRST} for w in rows) and z.id > 3", False),
        (f"{_FIRST} and z.id < 1", False),
        (_TWICE.format("x.id + rows.id == x.id"), True),
        (_TWICE.format("(rows.id == x.id or x.id > 3)"), True),
        (_TWICE.format("x.id == x.id + rows.id"), True),
        (_TWICE.format("rows.id == x.id"), False),
    ],
    ids=[
        *("two", "one", "beside an expression", "a tied one beside an expression"),
        *("tied ones", "at two depths", "beside another comparison"),
        *("a value of two rows first", "in an or", "the column first", "two keys"),
    ],
)
@pytest.mark.parametrize("place", ["where", "select"])
def test_a_mysql_statement_reads_no_stored_test_for_another(place, tests, stored):
    """MySQL stores a test under the constant 1 and may read that column for another 1 of the
    query. It is NULL where a NOT EXISTS holds. Where it stores one under a column it may lose
    another comparison of this column. A statement for which MySQL may do that turns the
    switch off; no other does."""
    test = f"any(z.id == rows.id and {tests} for z in rows)"
    body = {
        "where": f"query result:\n    from rows\n    where {test}\n    select id\n",
        "select": f"query result:\n    from rows\n    select id, v = 1 if {test} else 0\n",
    }[place]
    document = _build(_item("mysql", body))
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    [own] = {mysql_hint(again=again, stored=stored) for again in (False, True)} & {
        sql[sql.index("/*+") : sql.index("*/") + 2]
    }
    emission_public.decode_public(probe.encoded(document))
    turn = (",materialization=off", "") if stored else ("')", ",materialization=off')")
    changed = _hinted(document, f"{own.replace(*turn)} ".encode())
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(changed))


I64_MAX = (1 << 63) - 1
BOUNDARY_WIDE = ("PIE-B1002", "window_range_boundary_out_of_range")
# A frame offset that is not a nonnegative Int literal up to signed64 fails the
# project check (PIE-S2104), so emission stops before planning it.
CHECK_FAILED = [("PIE-S2104", "error")]


def _build(item: dict[str, Any]) -> dict:
    """The public emission document (`pietto.compiler.compile_sql`)."""
    with tempfile.TemporaryDirectory() as directory:
        return json.loads(
            probe.compile_case(
                Path(directory) / "case",
                item["source"],
                item["contract"],
                item["policy"],
            )[1]
        )


def _item(target: str, body: str, *, key=None, policy="preserve_literals") -> dict:
    """The published rows source, optionally with its `id` representation replaced."""
    item = probe.parameterized_fixture(target, body, policy, protocol=False)
    if key is not None:
        contract = json.loads(item["contract"])
        contract["sources"][0]["fields"][0]["representation"] = key
        item["contract"] = probe.encoded(contract).decode()
    return item


def _int_key(target: str, low: int, high: int, *, width: int = 64) -> dict:
    kind = {
        ("postgres", 16): "pg_int2",
        ("postgres", 64): "pg_int8",
        ("mysql", 16): "my_smallint",
        ("mysql", 64): "my_bigint",
    }[target, width]
    return {
        "storage": {"kind": kind},
        "nullable": False,
        "domain": {"kind": "int_range", "min": str(low), "max": str(high)},
    }


def _window(call: str, frame: str = "", order: str = "id") -> str:
    specification = f"order by {order} {frame}" if frame else f"order by {order}"
    return (
        "\n".join(
            [
                "query result:",
                "    from rows",
                "    select:",
                "        record_id = id",
                f"        w = {call} window({specification})",
            ]
        )
        + "\n"
    )


def _refusal(document: dict) -> list[tuple[str, str]]:
    """The blockers, or the check's diagnostics when emission stopped before planning."""
    blockers = document.get("blockers") or ()
    return [(item["code"], item["subject"]["detail"]) for item in blockers] or [
        (item["code"], item["severity"]) for item in document["diagnostics"]
    ]


def _sql(document: dict) -> str:
    assert document["status"] == "VERIFIED", _refusal(document)
    return document["sql"]


# -- G1: named declaration identity versus use-local specification -----------

NAMED_PLAIN_FIRST = """query result:
    from rows
    let base = window(order by id)
    select:
        id
        a = rank() window base
        c = row_number() window base(partition by flag)
        d = dense_rank() window base
        e = first_value(id) window base(rows between 1 preceding and current row)
"""
INLINE_PLAIN_FIRST = """query result:
    from rows
    select:
        id
        a = rank() window(order by id)
        c = row_number() window(partition by flag order by id)
        d = dense_rank() window(order by id)
        e = first_value(id) window(order by id rows between 1 preceding and current row)
"""


def _reorder(body: str) -> str:
    """The same uses with the extended one authored first."""
    plain = "        a = rank() window base\n"
    assert body.count(plain) == 1
    moved = body.replace(plain, "")
    assert moved.endswith(" window base(rows between 1 preceding and current row)\n")
    return moved + plain


def _over(sql: str) -> dict[str, str]:
    """Each generated column's resolved OVER text, through WINDOW definitions
    (and a MySQL rank's SIGNED cast)."""
    definitions = dict(re.findall(r'["`](w\d+)["`] AS \(([^()]*)\)', sql))
    resolved = {}
    for symbol, inline, column in re.findall(
        r'OVER (?:["`](w\d+)["`]|\(([^()]*)\))(?: AS SIGNED\))? AS ["`](c\d+)["`]',
        sql,
    ):
        resolved[column] = definitions[symbol] if symbol else inline
    return resolved


def _column_by_label(sql: str) -> dict[str, str]:
    pairs = re.findall(r'["`]t\d+["`]\.["`](c\d+)["`] AS ["`]([a-z])["`]', sql)
    return {label: column for column, label in pairs}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("position", ("selected", "named", "qualify", "aggregate"))
def test_row_window_keys_equal_explicit_let_staging(target, position):
    """Ordering by the same key twice must preserve both occurrences."""

    def sql(explicit):
        body = (
            "def shifted(n: Int) -> Int | None: return n + 1\n"
            "query result:\n    from rows\n"
        )
        group, order = "not flag", "shifted(id)"
        if explicit:
            body += f"    let g = {group}\n    let k = {order}\n    let j = {order}\n"
            group, order, again = "g", "k", "j"
        else:
            again = order
        spec = f"window(partition by {group} order by {order} desc, id, {again})"
        if position == "named":
            body += f"    let spec = {spec}\n"
            spec = "window spec"
        body += "    select:\n        record_id = id\n"
        if position == "qualify":
            body += f"    qualify row_number() {spec} <= 2\n"
        else:
            call = "count(id)" if position == "aggregate" else "row_number()"
            body += f"        w = {call} {spec}\n"
        result = _build(_item(target, body, key=_int_key(target, -100, 100, width=16)))
        return _sql(result)

    assert sql(False) == sql(True)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("extended_first", (False, True))
def test_each_named_use_keeps_its_own_complete_window(target, extended_first):
    """Named output windows equal an independent inline control, in both orders."""
    # Columns are matched by label, so one inline control serves both orders.
    named = _reorder(NAMED_PLAIN_FIRST) if extended_first else NAMED_PLAIN_FIRST
    named_sql = _sql(_build(_item(target, named)))
    inline_sql = _sql(_build(_item(target, INLINE_PLAIN_FIRST)))
    named_over, inline_over = _over(named_sql), _over(inline_sql)
    named_columns, inline_columns = (
        _column_by_label(named_sql),
        _column_by_label(inline_sql),
    )
    assert set(named_columns) == set(inline_columns) == {"a", "c", "d", "e"}
    for label in ("a", "c", "d", "e"):
        assert named_over[named_columns[label]] == inline_over[inline_columns[label]], (
            label
        )
    assert "PARTITION BY" in named_over[named_columns["c"]]
    assert "PARTITION BY" not in named_over[named_columns["a"]]
    assert "ROWS BETWEEN 1 PRECEDING" in named_over[named_columns["e"]]
    # Three distinct complete specifications, one shared by the two plain uses.
    definitions = re.findall(r'["`](w\d+)["`] AS \(', named_sql)
    assert definitions == ["w0", "w1", "w2"]
    references = re.findall(r'OVER ["`](w\d+)["`]', named_sql)
    assert sorted(Counter(references).values()) == [1, 1, 2]


def _names(sql: str) -> dict[str, str]:
    """The window that each of the result's columns reads: its name, or else its text."""
    read = re.findall(
        r'OVER (?:["`](w\d+)["`]|\(([^()]*)\))(?: AS SIGNED\))? AS ["`](c\d+)["`]', sql
    )
    windows = {column: name or text for name, text, column in read}
    labels = _column_by_label(sql).items()
    return {label: windows[c] for label, c in labels if c in windows}


SHARED_WINDOWS = """query result:
    from rows
    let named = window(order by id desc)
    select:
        id
        a = row_number() window named
        b = rank() window(order by id)
        c = lag(id) window(order by id)
        d = ntile(4) window(partition by flag order by id)
        e = min(id) window(order by id rows 2 preceding)
        f = max(id) window(order by id rows 2 preceding)
        g = avg(money) window(order by id)
        h = count(id) window(order by id)
"""


@pytest.mark.parametrize("target", TARGETS)
def test_mysql_calls_over_an_equal_window_read_one_name(tmp_path, target):
    """MySQL computes each OVER clause apart, also two of one text; PostgreSQL computes such
    a window once. The generated names follow the authored one, and a window that one call
    reads stays where it is."""
    item = _item(target, SHARED_WINDOWS)
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    sql = _sql(emission_public.decode_public(data))
    scope = "`s0`." if target == "mysql" else '"s0".'
    names = _names(sql)
    text = names["d"]
    assert text.startswith(f"PARTITION BY {scope}") and names["a"] == "w0"
    by_id = text.split(" ORDER BY ")[1]
    near = f"ORDER BY {by_id} ROWS BETWEEN 2 PRECEDING AND CURRENT ROW"
    if target == "postgres":
        wanted = [f"ORDER BY {by_id}"] * 2 + [near] * 2
        assert [names[label] for label in "bcef"] == wanted
        assert "w1" not in sql
        return
    assert [names[label] for label in "bcefh"] == ["w1", "w1", "w2", "w2", "w3"]
    assert f"`w1` AS (ORDER BY {by_id}), `w2` AS ({near})" in sql
    # The sum and the count of an exact average read the name too.
    assert sql.count("OVER `w3`") == 3


def test_a_mysql_project_counts_its_windows_and_not_their_calls(tmp_path):
    """MySQL takes 127 windows in one SELECT, and calls that share a window read one."""

    def emit(calls: list[str], *names: str) -> dict[str, Any]:
        columns = "".join(f"        c{n} = {call}\n" for n, call in enumerate(calls))
        lets = "".join(f"    let {name} = window(order by id desc)\n" for name in names)
        item = _item(
            "mysql", f"query result:\n    from rows\n{lets}    select:\n{columns}"
        )
        _, data = probe.compile_case(
            tmp_path, item["source"], item["contract"], item["policy"]
        )
        return json.loads(data)

    frames = [f"max(id) window(order by id rows {n} preceding)" for n in range(128)]
    named, written = "rank() window named", "rank() window(order by id)"
    for calls in ([named] * 128, [written] * 128, frames[:127] + frames[:1]):
        assert emit(calls, "named")["status"] == "VERIFIED"
    # Equal windows with different names stay apart.
    names = [f"w{n}" for n in range(128)]
    apart = [f"rank() window {name}" for name in names]
    for past in (emit(frames), emit(apart, *names)):
        (blocker,) = past["blockers"]
        assert (past["status"], blocker["code"]) == ("BLOCKED", "PIE-B1005")
        assert blocker["subject"]["detail"] == "window_count_limit_exceeded"
        assert "at most 127 windows in one SELECT" in blocker["suggestion"]
        assert "calls that name one window read one" in blocker["suggestion"]


FRAME_EDGES = """query result:
    from rows
    let named = window(order by id {frame})
    select:
        id
        a = first_value(id) window {read}
        b = last_value(id) window {read}
        c = first_value(money) window {read}
        d = nth_value(id, 1) window {read}
        e = first_value(flag) window {read}
"""


@pytest.mark.parametrize("named", (True, False))
@pytest.mark.parametrize(
    ("frame", "apart"),
    (
        ("rows between current row and unbounded following", True),
        ("rows between 0 preceding and 2 following", True),
        ("rows between 0 following and 2 following", True),
        ("rows between 1 preceding and 2 following", False),
        ("range between current row and unbounded following", False),
    ),
)
def test_mysql_first_value_reads_no_name_with_last_value_from_the_current_row(
    tmp_path, frame, apart, named
):
    """Where both read one name over a ROWS frame that starts at the current row, MySQL
    8.4.12 gives the frame's last row as its first one. The replay refuses that name."""
    read = "named" if named else f"(order by id {frame})"
    item = _item("mysql", FRAME_EDGES.format(frame=frame, read=read))
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = emission_public.decode_public(data)
    sql = _sql(document)
    names = _names(sql)
    assert names == dict.fromkeys("abcde", "w0") | (
        dict.fromkeys("ace", "w1") if apart else {}
    )
    definitions = dict(re.findall(r"`(w\d)` AS \(([^()]*)\)", sql))
    assert set(definitions) == set(names.values())
    assert len(set(definitions.values())) == 1
    if apart:
        changed = sql.replace(" OVER `w1`", " OVER `w0`", 1)
        with pytest.raises(ValueError, match="FIRST_VALUE reads a window"):
            emission_public.decode_public(probe.encoded({**document, "sql": changed}))


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "frame,refusal",
    (
        ("rows between 0 preceding and current row", None),
        ("rows between 1 preceding and current row", None),
        (f"rows between {I64_MAX} preceding and current row", None),
        (f"rows between {I64_MAX + 1} preceding and current row", CHECK_FAILED),
        (f"rows between {10**30} preceding and current row", CHECK_FAILED),
        ("rows between 2 preceding and 3 following", None),
        (f"rows between 2 preceding and {I64_MAX + 1} following", CHECK_FAILED),
        ("rows between -1 preceding and current row", CHECK_FAILED),
        ("rows between id preceding and current row", CHECK_FAILED),
        ("range between 1 preceding and current row", None),
        (f"range between {I64_MAX} preceding and current row", BOUNDARY_WIDE),
        (f"range between {I64_MAX + 1} preceding and current row", CHECK_FAILED),
        ("range between 0 preceding and 0 following", None),
    ),
)
def test_finite_offsets_over_the_published_key(target, frame, refusal):
    key = (
        _int_key(target, 0, 10, width=16)
        if frame.startswith("range ") and refusal is None
        else None
    )
    outcome = _build(_item(target, _window("first_value(id)", frame), key=key))
    if refusal is None:
        assert outcome["status"] == "VERIFIED", _refusal(outcome)
    else:
        assert outcome["status"] == "BLOCKED" and outcome["artifact"] is None
        assert _refusal(outcome) == (refusal if refusal is CHECK_FAILED else [refusal])


@pytest.mark.parametrize("target", TARGETS)
def test_a_let_name_offset_passes_check_but_lacks_offset_evidence(target):
    body = _window("first_value(id)", "rows between o preceding and current row")
    outcome = _build(
        _item(target, body.replace("    select:", "    let o = 2\n    select:"))
    )
    assert outcome["status"] == "BLOCKED" and outcome["artifact"] is None
    assert _refusal(outcome) == [("PIE-B1004", "window_frame_offset_missing")]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "call,frame",
    (
        (
            "last_value(id)",
            "range between 100000000000000000000 preceding and current row",
        ),
        (
            "last_value(id)",
            "range between 9223372036854775807 preceding and current row",
        ),
        (
            "last_value(id)",
            "range between 18446744073709551616 following and unbounded following",
        ),
        (
            "first_value(id)",
            "rows between 100000000000000000000 preceding and current row",
        ),
        (
            "first_value(id)",
            "rows between 9223372036854775808 preceding and current row",
        ),
    ),
)
def test_the_five_reported_huge_offsets_are_no_longer_verified(target, call, frame):
    outcome = _build(_item(target, _window(call, frame)))
    assert outcome["status"] == "BLOCKED" and outcome["artifact"] is None
    if frame.startswith("range between 9223"):
        assert _refusal(outcome) == [BOUNDARY_WIDE]
    else:
        assert _refusal(outcome) == CHECK_FAILED


@pytest.mark.parametrize("target", TARGETS)
def test_counts_never_depend_on_the_order_key_storage(target):
    narrow = _int_key(target, 0, 10, width=16)
    for frame in (
        "rows between 40000 preceding and current row",
        f"rows between {I64_MAX} preceding and current row",
        "range between 40000 preceding and current row",
    ):
        outcome = _build(_item(target, _window("first_value(id)", frame), key=narrow))
        assert outcome["status"] == "VERIFIED", (frame, _refusal(outcome))


def test_groups_share_the_count_domain_only_where_admitted():
    frame = "groups between {} preceding and current row"
    admitted = _build(
        _item("postgres", _window("first_value(id)", frame.format(I64_MAX)))
    )
    assert admitted["status"] == "VERIFIED", _refusal(admitted)
    too_wide = _build(
        _item("postgres", _window("first_value(id)", frame.format(I64_MAX + 1)))
    )
    assert _refusal(too_wide) == CHECK_FAILED
    for offset in (1, I64_MAX):
        mysql = _build(_item("mysql", _window("first_value(id)", frame.format(offset))))
        assert _refusal(mysql) == [("PIE-B1003", "window_frame_groups_not_admitted")]


@pytest.mark.parametrize("key", ("value", "value nulls first", "value desc"))
def test_mysql_refuses_a_range_offset_over_a_key_that_may_be_none(key):
    """Such a frame takes one key, and MySQL places None by a second one."""
    body = (
        "query result:\n    from agg\n    select:\n"
        f"        s = sum(rid) window(order by {key} range 1 preceding)\n"
    )
    contract = probe.aggregate_fixture("mysql", "X_aggregate_grouped", "hidden")
    source = probe.AGGREGATE_HEADER.format(target="mysql") + body
    for nullable, refused in ((True, True), (False, False)):
        written = source
        if not nullable:
            written = source.replace(key, key.replace("value", "rid"))
        outcome = _build(contract | {"source": written})
        blocked = ("PIE-B1003", "range_frame_nullable_key_not_admitted")
        assert (blocked in _refusal(outcome)) == refused, _refusal(outcome)


@pytest.mark.parametrize(
    "bounds",
    (
        "unbounded preceding and current row",
        "current row and current row",
        "current row and unbounded following",
        "unbounded preceding and unbounded following",
    ),
)
@pytest.mark.parametrize("call", ("first_value(id)", "sum(money)", "count(text)"))
def test_mysql_writes_a_groups_frame_without_an_offset_as_range(call, bounds):
    window = _window(call, f"groups between {bounds}", order="flag, id")
    written = {t: _build(_item(t, window)) for t in TARGETS}
    ranged = _build(_item("mysql", window.replace("groups between", "range between")))
    assert all(_decodes(outcome) is None for outcome in written.values())
    # Both units take whole groups of peers, so MySQL's statements are one text.
    assert _sql(written["mysql"]) == _sql(ranged)
    assert f" RANGE BETWEEN {bounds.upper()})" in _sql(written["mysql"])
    assert f" GROUPS BETWEEN {bounds.upper()})" in _sql(written["postgres"])
    forged = {**written["mysql"]}
    forged["sql"] = forged["sql"].replace(" RANGE ", " ROWS  ", 1)
    assert _decodes(forged) is not None


@pytest.mark.parametrize(
    "call",
    (
        "first_value(id)",
        "max(money)",
        "count(text)",
        "count()",
        "sum(money)",
        "avg(money)",
    ),
)
@pytest.mark.parametrize(
    "frame,test",
    (
        ("rows between 2 preceding and 1 preceding", "ROW_NUMBER() OVER `w0` > 1"),
        (
            "range between unbounded preceding and 1 preceding",
            "ROW_NUMBER() OVER `w0` > 1",
        ),
        ("rows between 1 following and unbounded following", "LEAD(1) OVER `w0` = 1"),
        ("range between 1 following and 1 following", "LEAD(1) OVER `w0` = 1"),
        ("rows between 2 preceding and 0 preceding", None),
        ("range between 0 following and 1 following", None),
        ("rows between 1 preceding and 1 following", None),
    ),
)
def test_mysql_asks_for_a_row_beside_this_one_where_the_frame_leaves_it_out(
    call, frame, test
):
    """Over a relation of one constant row MySQL 8.4 takes that row for such a frame."""
    key = {t: _int_key(t, 0, 10, width=16) for t in TARGETS}
    written = {
        t: _build(_item(t, _window(call, frame), key=key[t]))
        for t in ("postgres", "mysql")
    }
    assert all(_decodes(outcome) is None for outcome in written.values())
    sql = _sql(written["mysql"])
    assert "CASE" not in _sql(written["postgres"])
    # An exact average reads its window twice, and an exact total has a cast around it.
    mean = call.startswith("avg")
    if test is None:
        assert "CASE" not in sql and ("WINDOW" in sql) == mean
        return
    cast = r" AS DECIMAL\(\d+,\d+\)\)" if call.startswith("sum") else ""
    cast = r", 12\) AS DECIMAL\(\d+,12\)\)" if mean else cast
    none = " ELSE 0" if call.startswith("count") else ""
    zero = r", 0\)" if call.startswith("sum") else ""
    assert re.search(
        rf"CASE WHEN {re.escape(test)} THEN \S+\(.*\) OVER `w0`{cast}{none} END{zero} AS `c\d+`",
        sql,
    )
    assert sql.count("OVER `w0`") == 2 + mean and sql.count(" WINDOW `w0` AS (") == 1
    # The other side's test, and a count or a sum without its zero, are other statements.
    other = test.replace("> 1", "= 1") if "ROW" in test else test.replace("= 1", "> 1")
    bare = sql.replace("COALESCE(CASE", "CASE").replace(" END, 0)", " END")
    assert (bare != sql) == call.startswith("sum")
    for forged_sql in (sql.replace(test, other), sql.replace(" ELSE 0", ""), bare):
        if forged_sql != sql:
            assert _decodes({**written["mysql"], "sql": forged_sql}) is not None


@pytest.mark.parametrize(
    "bounds", ["2 preceding and 0 preceding", "0 following and 2 following"]
)
def test_a_zero_offset_keeps_the_current_row_unless_excluded(bounds):
    frame = f"rows between {bounds}"
    for exclusion, needs_zero in (
        ("exclude ties", False),
        ("exclude current row", True),
    ):
        window = _window("sum(money)", f"{frame} {exclusion}")
        document = _build(_item("postgres", window))
        sql = _sql(document)
        assert ("COALESCE(" in sql) == needs_zero
        assert _decodes(document) is None
        if not needs_zero:
            # At the partition edge the changed frame can be empty.
            changed = sql.replace("0 PRECEDING", "1 PRECEDING").replace(
                "0 FOLLOWING", "1 FOLLOWING"
            )
            assert _decodes({**document, "sql": changed}) is not None


def test_mysql_refuses_a_groups_frame_with_an_exclusion_by_its_exclusion():
    window = _window("first_value(id)", "groups current row exclude {}")
    assert _build(_item("mysql", window.format("no others")))["status"] == "VERIFIED"
    for excluded in ("current row", "group", "ties"):
        assert _refusal(_build(_item("mysql", window.format(excluded)))) == [
            ("PIE-B1003", "window_frame_exclusion_not_admitted")
        ]


@pytest.mark.parametrize(
    "call,frame,misread",
    (
        ("first_value(id)", "1 following and 2 following", True),
        ("first_value(id)", "2 following and 2 following", True),
        ("first_value(id)", "1 following and 1 following", False),
        ("first_value(id)", "2 following and 1 following", False),
        ("first_value(id)", "0 following and unbounded following", False),
        ("first_value(id)", "unbounded preceding and 1 preceding", False),
        ("nth_value(id, 2)", "1 following and 2 following", True),
        ("nth_value(id, 3)", "1 following and 2 following", False),
        ("nth_value(id, 3)", f"1 following and {I64_MAX} following", True),
        ("nth_value(id, n)", "1 following and 2 following", True),
        ("nth_value(id, n)", "1 following and 1 following", False),
        ("last_value(id)", f"{I64_MAX} preceding and 1 preceding", True),
        ("last_value(id)", "2 preceding and 2 preceding", False),
        ("last_value(id)", "unbounded preceding and 0 preceding", False),
        ("last_value(id)", "1 following and unbounded following", False),
        ("min(id)", "1 following and unbounded following", False),
    ),
)
def test_postgres_refuses_the_exclude_ties_frames_it_misreads(call, frame, misread):
    """`test_sql_window_value_navigation.py` holds the measured set; a project
    refuses by the same law, also through a named window and for a position
    that only the execution knows."""
    function = call.partition("(")[0]
    ties = f"rows between {frame} exclude ties"

    def build(frame, named=False):
        body = _window(call, frame).replace("result:", "result(n: Int):")
        if named:
            over = f"window(order by id {frame})"
            body = body.replace(over, "window w").replace(
                "    select:", f"    let w = {over}\n    select:"
            )
        return _build(probe.parameterized_fixture("postgres", body))

    for outcome in (build(ties), build(ties, named=True)):
        if not misread:
            assert " EXCLUDE TIES" in _sql(outcome)
            continue
        assert outcome["status"] == "BLOCKED" and outcome["artifact"] is None
        assert _refusal(outcome) == [
            (
                "PIE-B1003",
                f"window_{function}_exclude_ties_not_admitted",
            )
        ]
        assert outcome["blockers"][0]["suggestion"] == (
            f"PostgreSQL misreads {function} with EXCLUDE TIES over a ROWS frame that "
            "leaves out the current row. Write `exclude group`, which keeps the same rows "
            "over such a frame."
        )
    assert " EXCLUDE GROUP" in _sql(build(ties.replace("ties", "group")))


# -- G1 + G4 target witness ------------------------------------------------------


def _agg_rows() -> list[tuple[Any, ...]]:
    return sorted(cases.AGGREGATE_TABLE_ROWS["phase66 agg é"], key=lambda row: row[6])


def _lag(values, *, ignore_nulls: bool):
    result, seen = [], []
    for value in values:
        if ignore_nulls:
            result.append(seen[-1] if seen else None)
            if value is not None:
                seen.append(value)
        else:
            result.append(seen[-1] if seen else None)
            seen.append(value)
    return result


def _first_of_two(values, *, ignore_nulls: bool):
    result = []
    for index in range(len(values)):
        frame = values[max(0, index - 1) : index + 1]
        if ignore_nulls:
            frame = [value for value in frame if value is not None]
        result.append(frame[0] if frame else None)
    return result


def test_the_use_local_oracle_is_derived_from_the_fixture_rows():
    """Hand semantics over the fixed relation: RESPECT NULLS is the oracle."""
    ordered = _agg_rows()
    values = [row[1] for row in ordered]

    def cell(value):
        return (
            {"kind": "null"} if value is None else {"kind": "int", "value": str(value)}
        )

    respected = [
        [cell(row[6]), cell(previous), cell(earliest)]
        for row, previous, earliest in zip(
            ordered,
            _lag(values, ignore_nulls=False),
            _first_of_two(values, ignore_nulls=False),
            strict=True,
        )
    ]
    expected = cases.WINDOW_EXPECTATIONS[
        cases.window_key("A_window_named", "use_local")
    ]
    assert respected == expected
    assert _lag(values, ignore_nulls=True) != _lag(values, ignore_nulls=False)
    assert _first_of_two(values, ignore_nulls=True) != _first_of_two(
        values, ignore_nulls=False
    )
    # A first-use collapse would give `earliest` the plain use's default frame,
    # whose first value is the first row's.
    assert [row[2] for row in expected] != [cell(values[0])] * len(values)


# -- G2: restricted PostgreSQL FULL ---------------------------------------------


def test_the_null_key_full_oracle_is_derived_from_the_fixture_rows():
    left = [row[1] for row in cases.AGGREGATE_TABLE_ROWS["phase66 set left é"]]
    right = [row[0] for row in _agg_rows() if row[6] > 11]
    assert (left, right) == ([1, 2, None], [2, None, 3])
    matched = [(a, b) for a in left for b in right if a is not None and a == b]
    unmatched_left = [
        (a, None) for a in left if not any(a is not None and a == b for b in right)
    ]
    unmatched_right = [
        (None, b) for b in right if not any(b is not None and a == b for a in left)
    ]

    def cell(value):
        return (
            {"kind": "null"} if value is None else {"kind": "int", "value": str(value)}
        )

    derived = Counter(
        json.dumps([cell(a), cell(b)])
        for a, b in matched + unmatched_left + unmatched_right
    )
    assert derived == Counter(json.dumps(row) for row in cases.join_rows("null_keys"))
    assert derived[json.dumps([cell(None), cell(None)])] == 2


FULL = """query result:
    from lhs
    let r = rhs
    full join r on {}
    select:
        a = lhs.id
        b = r.id
"""


@pytest.mark.parametrize(
    "predicate,detail",
    (
        ("False", "full_join_condition_not_admitted"),
        ("lhs.key < r.key", "full_join_condition_not_admitted"),
        ("lhs.key != r.key", "full_join_condition_not_admitted"),
        ("lhs.key == r.key and r.id > 7", "full_join_condition_not_admitted"),
        ("lhs.key == r.key or lhs.id == r.id", "full_join_condition_not_admitted"),
        (
            "lhs.key == r.key and lhs.id == lhs.key",
            "full_join_equality_not_admitted",
        ),
        ("lhs.key + 0 == r.key", "full_join_operand_not_admitted"),
    ),
)
def test_postgres_full_boundaries_are_exact_non_support(predicate, detail):
    item = probe.join_witness("postgres", FULL.format(predicate))
    assert _refusal(_build(item)) == [("PIE-B1003", detail)]
    mysql = _build(probe.join_witness("mysql", FULL.format(predicate)))
    assert _refusal(mysql) == [("PIE-B1003", "full_join_not_admitted")]


@pytest.mark.parametrize(
    "predicate",
    [
        "r.key == lhs.key and lhs.id == r.id",
        "lhs.key == r.key and r.id == lhs.id",
    ],
)
def test_mysql_full_orphans_test_the_resolved_left_scope(predicate):
    result = _build(probe.join_witness("mysql", FULL.format(predicate)))
    assert result["status"] == "VERIFIED", result
    left, right = result["sql"].split(" UNION ALL ")
    assert " LEFT JOIN " in left and " RIGHT JOIN " in right
    assert left.split(" ON ")[1] == right.split(" ON ")[1].split(" WHERE ")[0]
    key = re.search(r" WHERE (`[^`]+`\.`[^`]+`) IS NULL", right)
    assert key and key.group(1).startswith("`m0`.")
    assert key.group(1) in left.split(" ON ")[1].split(" AND ")[0]
    assert _decodes(result) is None
    # Keep every byte range in place. The anti arm must preserve the
    # right input and test the earlier input's key.
    for old, changed in (
        (" RIGHT JOIN ", " INNER JOIN "),
        (" WHERE `m0`.", " WHERE `m1`."),
        (" IS NULL", " IS TRUE"),
    ):
        assert len(old) == len(changed) and result["sql"].count(old) == 1
        altered = dict(result, sql=result["sql"].replace(old, changed))
        assert _decodes(altered) is not None


@pytest.mark.parametrize("variant", ["full_blob", "full_varbinary"])
def test_mysql_full_reads_each_bound_input_once_and_preserves_types(variant):
    from _pietto_execution_rows_public import documents

    files, contract, policy = documents("mysql", variant)
    item = dict(source=files["main.pietto"], contract=contract, policy=policy)
    result = _build(item)
    sql = _sql(result)
    assert _decodes(result) is None
    inputs, arms = sql.split(" LEFT JOIN ")
    assert inputs.count("?") == 4 and "?" not in arms
    assert arms.count(" UNION ALL ") == arms.count(" RIGHT JOIN ") == 1
    assert [v["value"] for v in result["fixed_values"]] == ["0", "5", "1", "6"]
    assert [(p["slot"], p["server_index"]) for p in result["parameter_uses"]] == [
        (i, i + 1) for i in range(4)
    ]
    assert [c["logical_type"]["name"] for c in result["columns"]] == [
        "Int",
        "Bytes",
        "Json",
        "UUID",
    ] * 2
    assert all(c["nullable"] is True for c in result["columns"])
    # A JSON document can be carried through either arm but cannot be a key.
    key = "ident" if variant == "full_blob" else "raw"
    invalid = item["source"].replace(f"b.{key} == a.{key}", "b.doc == a.doc")
    assert _refusal(_build(dict(item, source=invalid))) == [
        ("PIE-B1003", "comparison_types_not_admitted")
    ]


# -- G7 / P / B: window value result representation -----------------------------
#
# Expected widths are the reviewed rules written out by hand: PostgreSQL keeps
# the value's type except that an anycompatible lag/lead integer default joins
# with its own literal type (int4, int8 beyond signed32); MySQL's is INT below
# ten display characters (SMALLINT 6, INT 11, BIGINT 20, a d-digit default
# d + 1) and BIGINT from ten. A non-null default encloses the interval.

WIDTHS_HEADER = (
    "shape Wide:\n    rid: Int\n    s: Int | None\n    i: Int | None\n"
    "    b: Int | None\n"
    "    rid_key = unique(rid)\n"
    'source rows: Wide = {target}.table("widths.locator.not.sql")\n'
)
WIDTH_KINDS = {
    ("postgres", 16): "pg_int2",
    ("postgres", 32): "pg_int4",
    ("postgres", 64): "pg_int8",
    ("mysql", 16): "my_smallint",
    ("mysql", 32): "my_int",
    ("mysql", 64): "my_bigint",
}
# name, width, nullable, declared interval
WIDTH_FIELDS = (
    ("rid", 64, False, (1, 5)),
    ("s", 16, True, (3, 7)),
    ("i", 32, True, (10, 20)),
    ("b", 64, True, (-9, 9)),
)
ROWS1 = "rows between 1 preceding and current row"
I32_MAX = (1 << 31) - 1


def _widths_item(target: str, body: str) -> dict:
    contract = json.loads(
        probe.aggregate_fixture(target, "X_aggregate_global", "bag")["contract"]
    )
    contract["sources"] = [
        probe._declared_source(
            target,
            "rows",
            "phase66 widths",
            [
                {
                    "name": name,
                    "column": name,
                    "representation": {
                        "storage": {"kind": WIDTH_KINDS[target, width]},
                        "nullable": nullable,
                        "domain": {
                            "kind": "int_range",
                            "min": str(low),
                            "max": str(high),
                        },
                    },
                }
                for name, width, nullable, (low, high) in WIDTH_FIELDS
            ],
        )
    ]
    return {
        "source": WIDTHS_HEADER.format(target=target) + body,
        "contract": probe.encoded(contract).decode(),
        "policy": "preserve_literals",
    }


def _windows_body(calls) -> str:
    lines = ["query result:", "    from rows", "    select:", "        record_id = rid"]
    for label, call, frame in calls:
        specification = f"order by rid {frame}" if frame else "order by rid"
        lines.append(f"        {label} = {call} window({specification})")
    return "\n".join(lines) + "\n"


# label, call, frame, (PostgreSQL storage, MySQL storage), enclosed interval
MATRIX = (
    *(
        (
            f"{prefix}{name}",
            call.format(name),
            frame,
            {"s": ("pg_int2", "my_int"), "i": ("pg_int4", "my_bigint")}.get(
                name, ("pg_int8", "my_bigint")
            ),
            dict((n, r) for n, _, _, r in WIDTH_FIELDS)[name],
        )
        for name in ("s", "i", "b")
        for prefix, call, frame in (
            ("f", "first_value({})", ROWS1),
            ("l", "last_value({})", ROWS1),
            ("n", "nth_value({}, 2)", ROWS1),
            ("g", "lag({})", ""),
            ("d", "lead({})", ""),
        )
    ),
    ("s_null", "lag(s, 1, None)", "", ("pg_int2", "my_int"), (3, 7)),
    ("s_zero", "lag(s, 1, 0)", "", ("pg_int4", "my_int"), (0, 7)),
    ("s_six", "lead(s, 1, 100000)", "", ("pg_int4", "my_int"), (3, 100000)),
    ("s_eight", "lag(s, 1, 99999999)", "", ("pg_int4", "my_int"), (3, 99999999)),
    ("s_nine", "lag(s, 1, 999999999)", "", ("pg_int4", "my_bigint"), (3, 999999999)),
    ("s_ten", "lag(s, 1, 1000000000)", "", ("pg_int4", "my_bigint"), (3, 10**9)),
    ("s_big", "lag(s, 1, 10000000000)", "", ("pg_int8", "my_bigint"), (3, 10**10)),
    ("i_zero", "lag(i, 1, 0)", "", ("pg_int4", "my_bigint"), (0, 20)),
    ("i_max", "lag(i, 1, 2147483647)", "", ("pg_int4", "my_bigint"), (10, I32_MAX)),
    ("i_over", "lead(i, 1, 2147483648)", "", ("pg_int8", "my_bigint"), (10, 1 << 31)),
    ("b_zero", "lag(b, 1, 0)", "", ("pg_int8", "my_bigint"), (-9, 9)),
)


def _representations(outcome: dict) -> dict[str, dict]:
    document = emission_public.decode_public(probe.encoded(outcome))
    return {c["label"]: c["representation"] for c in document["columns"]}


def _int_representation(kind: str, low: int, high: int, nullable=True) -> dict:
    return {
        "storage": {"kind": kind},
        "nullable": nullable,
        "domain": {"kind": "int_range", "min": str(low), "max": str(high)},
    }


# Over the non-null rid, a NULL default is itself returned while an integer
# default never is, so only the first result may be NULL.
NULLABILITY = (
    ("r_null", "lag(rid, 1, None)", True),
    ("r_zero", "lag(rid, 1, 0)", False),
)


@pytest.mark.parametrize("target", TARGETS)
def test_the_value_window_width_matrix_is_each_target_reviewed_rule(target):
    calls = [(a, b, c) for a, b, c, *_ in MATRIX]
    calls += [(label, call, "") for label, call, _ in NULLABILITY]
    outcome = _build(_widths_item(target, _windows_body(calls)))
    published = _representations(outcome)
    side = TARGETS.index(target)
    for label, _call, _frame, kinds, (low, high) in MATRIX:
        assert published[label] == _int_representation(kinds[side], low, high), label
    wide = WIDTH_KINDS[target, 64]
    assert published["record_id"]["storage"] == {"kind": wide}
    assert published["r_null"] == _int_representation(wide, 1, 5, nullable=True)
    assert published["r_zero"] == _int_representation(wide, 0, 5, nullable=False)


CARRIED = """table first:
    from rows
    select:
        record_id = rid
        v = lag(s) window(order by rid)
query result:
    from first
    select:
        record_id
        v
"""
TWO_STAGE = """table first:
    from rows
    select:
        record_id = rid
        v = first_value(s) window(order by rid)
query result:
    from first
    select:
        record_id
        w = first_value(v) window(order by record_id)
"""
# A carry repeats no computation; a second window re-evaluates the carried
# result, which MySQL materialized as INT (display 11), so it becomes BIGINT.
PROPAGATION = {
    ("postgres", "carried"): ("v", "pg_int2"),
    ("mysql", "carried"): ("v", "my_int"),
    ("postgres", "two_stage"): ("w", "pg_int2"),
    ("mysql", "two_stage"): ("w", "my_bigint"),
}


def _decodes(document: dict) -> str | None:
    try:
        emission_public.decode_public(probe.encoded(document))
    except ValueError as error:
        return str(error)
    return None


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", ("carried", "two_stage"))
def test_carried_and_rewindowed_results_decode_in_every_consumer(target, shape):
    outcome = _build(_widths_item(target, CARRIED if shape == "carried" else TWO_STAGE))
    label, kind = PROPAGATION[target, shape]
    assert _representations(outcome)[label] == _int_representation(kind, 3, 7)
    document = outcome
    assert _decodes(document) is None
    column = document["columns"][1]
    stale = {"pg_int2": "pg_int4", "my_int": "my_smallint", "my_bigint": "my_int"}
    wrong_width = json.loads(json.dumps(document))
    wrong_width["columns"][1]["representation"]["storage"] = {"kind": stale[kind]}
    forged = [wrong_width]
    if shape == "carried":
        transport = column["correspondence"]["window_transport"]
        assert transport["function"] == "lag"
        wrong_producer = json.loads(json.dumps(document))
        wrong_producer["columns"][1]["correspondence"]["window_transport"][
            "function"
        ] = "lead"
        missing = json.loads(json.dumps(document))
        del missing["columns"][1]["correspondence"]["window_transport"]
        forged += [wrong_producer, missing]
    else:
        # The outer window's projection numbers after the named body's own.
        projection = column["correspondence"]["projection"]
        assert projection["kind"] == "window_projection"
        assert projection["position"] == 1
        wrong_port = json.loads(json.dumps(document))
        wrong_port["columns"][1]["correspondence"]["projection"]["position"] = 0
        forged.append(wrong_port)
    for item in forged:
        assert _decodes(item) is not None


# -- C3 and B1: MySQL carriers without a reviewed representation ------------------

# Generated carriers reach a later window only through a named table stage,
# whose MySQL CTE may be merged into an expression with its own display length.
COMPUTED = """table t:
    from rows
    select:
        record_id = rid
        bumped = rid + 1
query result:
    from t
    select:
        record_id
        w = first_value(bumped) window(order by record_id)
"""
LITERAL = """table t:
    from rows
    select:
        record_id = rid
        one = 1
query result:
    from t
    select:
        record_id
        w = lag(one) window(order by record_id)
"""
GROUPED = """table g:
    from rows
    group by:
        rid
    select:
        rid
        m = max(s)
query result:
    from g
    select:
        record_id = rid
        w = first_value(m) window(order by rid)
"""


@pytest.mark.parametrize("target", TARGETS)
def test_an_arithmetic_window_value_meets_its_carrier_rules(target):
    # Checked addition reaches the window on both targets.
    computed = _build(_widths_item(target, COMPUTED))
    if target == "postgres":
        assert '("s0"."rid" + CAST(1 AS pg_catalog.int8)) AS "c1"' in _sql(
            computed
        ) and 'FIRST_VALUE("s1"."c1") OVER (' in _sql(computed)
        assert [
            evidence["overflow"]
            for r in computed["requirements"]
            if r["denominator"] == "generated"
            for evidence in r["evidence"]
            if "overflow" in evidence
        ] == ["target_checked_signed64_narrowing"]
    narrow = _build(_widths_item(target, COMPUTED.replace("rid + 1", "s + 1")))
    # MySQL types the value of a computed Int as it likes: the result stays one.
    assert _representations(narrow)["w"] == _int_representation(
        "pg_int8" if target == "postgres" else "my_signed_int", -32767, 32768
    )
    if target == "mysql":
        return
    assert _sql(narrow) == (
        'WITH "p0" AS (SELECT "s0"."rid" AS "c0", '
        '("s0"."s" + CAST(1 AS pg_catalog.int8)) AS "c1" '
        'FROM "public"."phase66 widths" AS "s0"), '
        '"p1" AS (SELECT "s1"."c0" AS "c0", '
        'FIRST_VALUE("s1"."c1") OVER (ORDER BY "s1"."c0" ASC '
        'RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS "c2" '
        'FROM "p0" AS "s1") '
        'SELECT "t2"."c0" AS "record_id", "t2"."c2" AS "w" FROM "p1" AS "t2"'
    )


def test_a_mysql_window_over_a_computed_int_keeps_its_default_and_storage():
    calls = COMPUTED.replace("first_value(bumped)", "lag(bumped, 1, {})").replace(
        "rid + 1", "coalesce(s, 0)"
    )
    wide = _build(_widths_item("mysql", calls.format(3000000000)))
    published = _representations(wide)["w"]
    assert published["storage"] == {"kind": "my_signed_int"}
    assert published["domain"]["max"] == "3000000000" and not published["nullable"]
    # A second window reads the first one's result in the same storage.
    twice = _build(
        _widths_item(
            "mysql",
            COMPUTED.replace("query result:", "table second:")
            + "query result:\n    from second\n    select:\n        record_id\n"
            "        z = last_value(w) window(order by record_id)\n",
        )
    )
    assert _representations(twice)["z"]["storage"] == {"kind": "my_signed_int"}
    forged = json.loads(json.dumps(twice))
    forged["columns"][1]["representation"]["storage"] = {"kind": "my_bigint"}
    assert _decodes(forged) is not None


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "call", ("lag(bumped, 1, 0)", "lag(bumped, 0)", "lead(bumped, 2, 7)")
)
def test_a_window_default_meets_a_computed_int(target, call):
    """The type of a computed column is known where its nullability is not."""
    body = COMPUTED.replace("first_value(bumped)", call)
    for value, nullable in (
        ("rid + 1", False),
        ("-s", True),
        ("abs(s) * 2", True),
    ):
        item = _widths_item(target, body.replace("rid + 1", value))
        outcome = _build(item)
        assert outcome["status"] == "VERIFIED", (value, _refusal(outcome))
        assert _representations(outcome)["w"]["nullable"] == nullable, value
        assert probe.file_emits(item["source"], target), value


_WINDOWED = """table w:
    from base
    select:
        id
        z = {call} window(order by id)
"""
_FROM_W = "table result:\n    from w\n"
_BESIDE_W = "table result:\n    from rows\n    {} join w on w.id == rows.id\n"
_SEEN_W = """table result:
    let seen:
        capture w
        from rows
        where rows.id == w.id and w.z is not None
        select id = rows.id
"""
# Each place that reads the window result `z`, and the nullability it publishes there.
WINDOW_RESULT_READS = {
    "select": (_WINDOWED + _FROM_W + "    select id, z\n", False),
    "distinct": (_WINDOWED + _FROM_W + "    select distinct z\n", False),
    "group key": (
        _WINDOWED + _FROM_W + "    group by z\n    select z, n = count()\n",
        False,
    ),
    "set operation": (
        _WINDOWED
        + "table read:\n    from w\n    select id, z\n"
        + "table other:\n    from rows\n    select id, z = {value}\n"
        + "table result:\n    union all read, other\n",
        False,
    ),
    "unread beside a JOIN": (
        _WINDOWED + _BESIDE_W.format("inner") + "    select id = rows.id\n",
        None,
    ),
    "read beside a JOIN": (
        _WINDOWED + _BESIDE_W.format("inner") + "    select z = w.z\n",
        False,
    ),
    "null-extended": (
        _WINDOWED + _BESIDE_W.format("left") + "    select z = w.z\n",
        True,
    ),
    "captured": (
        _WINDOWED + _SEEN_W + "    from w\n    where exists seen\n    select w.id\n",
        None,
    ),
    "captured beside a JOIN": (
        _WINDOWED
        + _SEEN_W
        + "    from rows\n    inner join w on w.id == rows.id\n"
        + "    where exists seen\n    select rows.id\n",
        None,
    ),
    "qualify": (
        _WINDOWED.replace("table w:", "table result:") + "    qualify z is not None\n",
        False,
    ),
    "hidden qualify": (
        "table result:\n    from base\n    select id\n"
        "    qualify {call} window(order by id) is not None\n",
        None,
    ),
    "of a relation with qualify": (
        _WINDOWED + "    qualify z is not None\n" + _FROM_W + "    select id, z\n",
        False,
    ),
    "of a relation with a JOIN": (
        "table w:\n    from base\n    inner join rows on rows.id == base.id\n"
        "    select:\n        id = base.id\n"
        "        z = {joined} window(order by base.id)\n"
        + _FROM_W
        + "    group by z\n    select z, n = count()\n",
        False,
    ),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("read", sorted(WINDOW_RESULT_READS))
def test_a_window_over_a_computed_column_has_its_nullability(tmp_path, target, read):
    """`lag(v, 0)` and `lag(v, 1, 0)` over a computed column may be null only where the
    column is: every place that reads the result agrees."""
    body, nullable = WINDOW_RESULT_READS[read]
    for case, (value, call) in {
        "int": ("key + 1", "lag(v, 1, 0)"),
        "int, itself": ("key + 1", "lead(v, 0)"),
        "float": ("Float(key) / 2.0", "lag(v, 0)"),
        "decimal": ("price * 2", "lag(v, 0)"),
        "bool": ("key > 1", "lag(v, 0)"),
    }.items():
        if target == "mysql" and case == "float" and "group by" in body:
            continue  # MySQL groups by no computed Float.
        if case == "decimal" and read in ("distinct", "set operation"):
            continue  # These compare no Decimal without a declared precision.
        _, document = probe.temporal_case(
            tmp_path / case.replace(", ", "-"),
            target,
            f"    from rows\n    select id, v = {value}\n"
            + body.format(value=value, call=call, joined=call.replace("v", "base.v")),
            fields=(
                ("id", "Int", False),
                ("key", "Int", False),
                ("price", "Decimal(9, 2)", False),
            ),
            entry="table base:",
        )
        outcome = json.loads(document)
        assert outcome["status"] == "VERIFIED", (case, _refusal(outcome))
        published = _representations(outcome)
        assert ("z" in published) is (nullable is not None)
        if nullable is not None:
            assert published["z"]["nullable"] == nullable, case


BOOL_CALLS = (
    ("first_value(flag)", ROWS1),
    ("last_value(flag)", ROWS1),
    ("nth_value(flag, 2)", ROWS1),
    ("lag(flag)", ""),
    ("lead(flag, 1, None)", ""),
)
CARRIED_BOOL = """table first:
    from rows
    select:
        record_id = id
        kept = flag
query result:
    from first
    select:
        record_id
        w = first_value(kept) window(order by record_id)
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("call,frame", BOOL_CALLS)
def test_a_bool_window_value_is_a_computed_bool(target, call, frame):
    outcome = _build(_item(target, _window(call, frame)))
    assert _representations(outcome)["w"] == {
        "storage": {"kind": "pg_bool" if target == "postgres" else "my_signed_bool"},
        "nullable": True,
        "domain": {"kind": "bool01"},
    }
    if target == "mysql":
        # MySQL sends an INT or a BIGINT, never the field's TINYINT(1).
        forged = json.loads(json.dumps(outcome))
        forged["columns"][1]["representation"]["storage"] = {"kind": "my_bool01"}
        assert _decodes(forged) is not None


@pytest.mark.parametrize("target", TARGETS)
def test_a_bool_window_value_follows_its_logical_type_and_takes_no_default(target):
    carried = _representations(_build(_item(target, CARRIED_BOOL)))["w"]
    assert (
        carried
        == _representations(_build(_item(target, _window("first_value(flag)"))))["w"]
    )
    refused = _build(_item(target, _window("lag(flag, 1, False)")))
    assert _refusal(refused) == [("PIE-B1003", "window_default_not_admitted")]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("field", ("text", "flag"))
def test_a_window_counts_the_values_of_a_text_or_bool(target, field):
    outcome = _build(_item(target, _window(f"count({field})", ROWS1)))
    assert "COUNT(" in _sql(outcome) and "COUNT(*)" not in _sql(outcome)
    assert _representations(outcome)["w"] == _int_representation(
        "pg_int8" if target == "postgres" else "my_bigint", 0, I64_MAX, False
    )


# -- current generation and the corrective contract ----------------------------


def test_the_corrective_generation_is_complete_and_status_partitioned():
    expected = tuple(
        (case, variant)
        for case, variants in probe.VARIANTS.items()
        for variant in variants
    )
    assert expected
    assert set(probe.VARIANTS) <= set(cases.CASE_IDS)
    for target in TARGETS:
        inputs = probe.generation_inputs(target)
        assert tuple((item["id"], item["variant"]) for item in inputs) == expected
        statuses = Counter(
            probe.expected_status(item["id"], item["variant"], target)
            for item in inputs
        )
        assert set(statuses) == {"VERIFIED", "INPUT_REJECTED", "BLOCKED"}
        assert all(statuses[status] > 0 for status in statuses)


# Post-publication residuals: real sources and independent image/owner corruptions.
MIXED = TWO_STAGE.replace(
    "        w = first_value(v)", "        v\n        w = first_value(v)"
)
THREE_OWNERS = (
    MIXED.replace("query result:", "table second:")
    + """query result:
    from second
    select:
        record_id
        v
        w
        z = first_value(w) window(order by record_id)
"""
)


def _residual_carrier_item(target: str, body: str, *, bound=False) -> dict:
    item = _widths_item(target, body)
    if bound:
        contract = json.loads(item["contract"])
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        )
        item = {
            **item,
            "contract": probe.encoded(contract).decode(),
            "policy": "bind_safe_literals",
        }
    return item


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("bound", (False, True))
@pytest.mark.parametrize("literal", ("1", "-1", "999999999"))
def test_anchored_literal_metadata_is_not_the_uncast_decimal_length(
    target, bound, literal
):
    body = LITERAL.replace("one = 1", f"one = {literal}")
    outcome = _build(_residual_carrier_item(target, body, bound=bound))
    number = int(literal)
    assert _representations(outcome)["w"] == _int_representation(
        "pg_int8" if target == "postgres" else "my_bigint", number, number
    )


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "function", ("min(s)", "max(s)", "count()", "count_distinct(s)")
)
def test_materialized_aggregate_carrier_uses_its_result_field(target, function):
    body = GROUPED.replace("max(s)", function)
    outcome = _build(_widths_item(target, body))
    counting = function.startswith("count")
    # A MySQL grouped min or max of the SMALLINT `s` is cast to SIGNED, a
    # my_signed_int (PL.73), so the window value over it is a
    # my_bigint, as over a count; it keeps the field's own range 3..7. A
    # PostgreSQL one stays an uncast int2.
    kind = (
        ("pg_int8" if counting else "pg_int2") if target == "postgres" else "my_bigint"
    )
    assert _representations(outcome)["w"] == _int_representation(
        kind, *((0, I64_MAX) if counting else (3, 7))
    )
    if not counting:
        extreme = f"CAST({function[:3].upper()}("
        sql = outcome["sql"]
        assert (extreme in sql) is (target == "mysql")


@pytest.mark.parametrize("target", TARGETS)
def test_every_window_demand_is_kept_across_definitions(target):
    document = _build(_widths_item(target, THREE_OWNERS))
    assert _decodes(document) is None
    for kind in (
        "window",
        "window_policy",
        "window_argument",
        "window_projection",
        "window_use",
    ):
        forged = json.loads(json.dumps(document))
        originals = [
            r for r in forged["requirements"] if r["denominator"] == "original"
        ]
        removed = next(
            r
            for r in originals
            if r["kind"] == "window" and r["subject"]["kind"] == kind
        )
        forged["requirements"].remove(removed)
        for ordinal, item in enumerate(
            r for r in forged["requirements"] if r["denominator"] == "original"
        ):
            item["ordinal"] = ordinal
        assert _decodes(forged) is not None, kind


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("body", (MIXED, THREE_OWNERS))
def test_mixed_window_definitions_keep_their_own_origins_and_ports(target, body):
    document = _build(_widths_item(target, body))
    assert document["status"] == "VERIFIED", _refusal(document)
    assert _decodes(document) is None
    origins = [
        c["correspondence"].get("window_origin")
        or c["correspondence"].get("window_transport")
        for c in document["columns"][1:]
    ]
    assert len({o["definition"]["position"] for o in origins}) == len(origins)
    for mutation in ("owner", "port", "width", "policy", "arguments", "uses"):
        forged = json.loads(json.dumps(document))
        origin = forged["columns"][-1]["correspondence"]["window_origin"]
        if mutation == "owner":
            origin["definition"] = origins[0]["definition"]
        elif mutation == "port":
            origin["inputs"][0] = origins[0]["inputs"][0]
        elif mutation in {"policy", "arguments", "uses"}:
            origin[mutation] = origins[0][mutation]
        else:
            forged["columns"][-1]["representation"]["storage"] = {
                "kind": "pg_int4" if target == "postgres" else "my_int"
            }
        assert _decodes(forged) is not None, mutation


WINDOW = {"window": object()}


_INT = {"postgres": "pg_catalog.int8", "mysql": "SIGNED"}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("selection", "key", "computed"),
    [
        (
            "rid, i",
            "-i",
            ("(-CAST(s0.i AS pg_catalog.int8))", "(CAST(0 AS {int}) - s0.i)"),
        ),
        ("rid, i", "i * 2", ("(s0.i * CAST(2 AS {int}))",) * 2),
        ("rid", "i + 1", ("(s0.i + CAST(1 AS {int}))",) * 2),
        ("rid, i", "i + rid", ("(s0.i + s0.rid)",) * 2),
        (
            "rid, i",
            "i + 1 + 2",
            ("((s0.i + CAST(1 AS {int})) + CAST(2 AS {int}))",) * 2,
        ),
        ("rid", "coalesce(i, 0)", ("COALESCE(s0.i, CAST(0 AS {int}))",) * 2),
        ("rid", "i > 1", ("(s0.i > CAST(1 AS {int}))",) * 2),
        # An `any(...)` output beside the key once unwound the compiler.
        (
            "rid, seen = any(r.rid == rows.rid for r in rows)",
            "-i",
            ("(-CAST(s0.i AS pg_catalog.int8))", "(CAST(0 AS {int}) - s0.i)"),
        ),
    ],
)
def test_computed_order_key_is_a_column_that_no_output_shows(
    target, selection, key, computed
):
    body = f"query result:\n    from rows\n    select {selection}\n    order by {key} desc, rid\n"
    document = _build(_widths_item(target, body))
    sql = _sql(document).replace('"', "").replace("`", "")
    labels = [part.split(" = ")[0] for part in selection.split(", ")]
    assert [column["label"] for column in document["columns"]] == labels
    hidden = len(labels)
    text = computed[target == "mysql"].format(int=_INT[target])
    assert f", {text} AS c{hidden}, s0.rid AS c{hidden + 1} FROM " in sql
    # `i` may be None; MySQL sorts None last under DESC by itself.
    last = " NULLS LAST" if target == "postgres" and "coalesce" not in key else ""
    assert sql.endswith(f" ORDER BY t0.c{hidden} DESC{last}, t0.c{hidden + 1} ASC")
    if "any(" not in selection:
        emission_public.decode_public(probe.encoded(document))


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("binding", "selection", "key"),
    [
        ("", "rid, fee = i + 1", "fee"),
        # The key that repeats a SELECT item reads its column.
        ("", "rid, fee = i + 1", "i + 1"),
        ("", "rid, fee = i", "fee"),
        ("    let cost = i + 1\n", "rid, fee = cost + 1", "fee"),
        ("    let cost = i + 1\n", "rid, fee = cost", "fee"),
        (
            "",
            "rid, fee = i + 1, seen = any(r.rid == rows.rid for r in rows)",
            "i + 1",
        ),
    ],
)
def test_order_key_reads_the_selected_column(target, binding, selection, key):
    body = (
        f"query result:\n    from rows\n{binding}"
        f"    select {selection}\n    order by {key} desc\n"
    )
    sql = _sql(_build(_widths_item(target, body))).replace('"', "").replace("`", "")
    last = " NULLS LAST" if target == "postgres" else ""
    assert sql.endswith(f" ORDER BY t0.c1 DESC{last}")


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("bound", "value"),
    [
        ("", "i in big"),
        ("", "i not in big"),
        ("", "exists big"),
        ("        order by rid\n        limit 1\n", "scalar big.i"),
    ],
    ids=("in", "not-in", "exists", "scalar"),
)
def test_an_output_that_reads_a_relation_is_an_order_key(target, bound, value):
    body = (
        "query result:\n    let big:\n        from rows\n        where i > 1\n"
        f"        select i\n{bound}    from rows\n    select rid, v = {value}\n"
        "    order by v desc, rid\n"
    )
    sql = _sql(_build(_widths_item(target, body))).replace('"', "").replace("`", "")
    last = " NULLS LAST" if target == "postgres" and "exists" not in value else ""
    assert re.search(rf" ORDER BY (t\d)\.c1 DESC{last}, \1\.c2 ASC$", sql)


@pytest.mark.parametrize("target", TARGETS)
def test_qualify_by_an_output_name_reads_its_field(target):
    named, plain = (
        _sql(
            _build(
                _widths_item(
                    target,
                    "query result:\n    from rows\n    select:\n        rid\n"
                    "        fee = i\n        n = row_number() window(order by rid)\n"
                    f"    qualify n > 1 and {read} <= 3\n",
                )
            )
        )
        for read in ("fee", "i")
    )
    assert named == plain


@pytest.mark.parametrize("target", TARGETS)
def test_projected_order_name_reuses_the_selected_literal_slot(target):
    body = "query result:\n    from rows\n    select fee = id + 1\n    order by fee\n"
    document = _build(probe.parameterized_fixture(target, body, "bind_safe_literals"))
    sql = _sql(document)
    assert len(document["fixed_values"]) == len(document["parameter_uses"]) == 1
    assert sql.count("$1" if target == "postgres" else "?") == 1
    assert sql.split(" ORDER BY ")[1].endswith(" ASC")
    emission_public.decode_public(probe.encoded(document))


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("selection", "key", "code"),
    [
        # The name is an input field and the output of another value.
        ("rid, i = -i", "i", "PIE-S2102"),
        # Only a whole key names an output.
        ("rid, fee = i + 1", "-fee", "PIE-S2102"),
        ("rid", "missing + 1", "PIE-S2102"),
        ("rid", "any(r.rid == rows.rid for r in rows)", "PIE-S2334"),
    ],
)
def test_computed_order_refuses_missing_or_ambiguous_reads(
    target, selection, key, code
):
    body = f"query result:\n    from rows\n    select {selection}\n    order by {key}\n"
    document = _build(_widths_item(target, body))
    assert "sql" not in document and _refusal(document)[0][0] == code


SEEN = "seen = any(r.rid == rows.rid for r in rows)"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(("binding", "key"), [("", "i"), ("    let k = -i\n", "k")])
def test_plain_or_let_bound_order_beside_an_any_projection_emits(target, binding, key):
    body = (
        f"query result:\n    from rows\n{binding}"
        f"    select rid, i, {SEEN}\n    order by {key}, rid\n"
    )
    document = _build(_widths_item(target, body))
    assert [column["label"] for column in document["columns"]] == ["rid", "i", "seen"]
    assert _sql(document).count(" ORDER BY ") == 1


@pytest.mark.parametrize("target", TARGETS)
def test_structural_order_literal_does_not_claim_a_where_slot(target):
    body = (
        "query result:\n    from rows\n    where id > 5\n"
        "    select id\n    order by id + 1\n"
    )
    document = _build(probe.parameterized_fixture(target, body, "bind_safe_literals"))
    sql = _sql(document)
    assert len(document["fixed_values"]) == len(document["parameter_uses"]) == 1
    # The key's own literal stays in the text of its column.
    assert "CAST(1 AS " in sql.split(" WHERE ")[1]
    assert sql.count("$1" if target == "postgres" else "?") == 1
    emission_public.decode_public(probe.encoded(document))


FIRST_RANK = """table ranked:
    from rows
    select:
        id
        flag
        place = {call} window(partition by flag order by id)

query result:
    from ranked
    {join}where {test}
    select id = ranked.id, flag = ranked.flag
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("call", "join", "test", "alone"),
    (
        ("row_number()", "", "ranked.place == 1", "<= 1"),
        ("rank()", "", "1 == ranked.place", "1 >="),
        ("dense_rank()", "", "ranked.flag and ranked.place == 1", "<= 1"),
        ("row_number()", "", "ranked.place == 2", None),
        ("row_number()", "", "ranked.place != 1", None),
        ("ntile(4)", "", "ranked.place == 1", None),
        # A JOIN may read the ranked rows by an index on the place, which `=` alone uses.
        (
            "row_number()",
            "inner join rows on rows.id == ranked.id\n    ",
            "ranked.place == 1",
            None,
        ),
    ),
)
def test_mysql_tests_a_first_rank_as_a_bound(tmp_path, target, call, join, test, alone):
    """`place = 1` over rows that a statement stores makes MySQL build an index on them
    first, for one reading of them. No rank is below 1."""
    item = _item(target, FIRST_RANK.format(call=call, join=join, test=test))
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    sql = _sql(emission_public.decode_public(data)).replace("CAST(1 AS SIGNED)", "1")
    bounds = re.findall(r"<= 1\b|\b1 >=", sql)
    assert bounds == ([alone] if alone and target == "mysql" else [])


FIRSTS = """table ranked:
    from rows
    select:
        id
        flag
        place = row_number() window(partition by flag order by id)

table firsts:
    from ranked
    where place == 1
    select id, flag

"""
JOINED = """    from rows
    inner join {0} on {0}.id == rows.id
    select id = rows.id, {1}
"""


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    ("body", "alone"),
    (
        # A set runs each operand apart, and stores its rows for a JOIN.
        ("query result:\n    union all firsts, kept\n", True),
        (
            "table both:\n    union all firsts, kept\n\nquery result:\n"
            + JOINED.format("both", "flag = both.flag"),
            True,
        ),
        # MySQL reads the relation of a scalar once, before the rows beside it.
        (
            "table size:\n    from rows\n    select n = count()\n\nquery result:\n"
            "    from firsts\n    select id, n = scalar size.n\n",
            True,
        ),
        (
            "table size:\n    from firsts\n    select n = count()\n\nquery result:\n"
            "    from rows\n    select id, n = scalar size.n\n",
            True,
        ),
        # MySQL groups the first rows apart from the JOIN that reads the groups.
        (
            "table sizes:\n    from firsts\n    group by id\n    select id, n = count()\n\n"
            "query result:\n" + JOINED.format("sizes", "n = sizes.n"),
            True,
        ),
        ("query result:\n" + JOINED.format("firsts", "flag = firsts.flag"), False),
        # MySQL reads the first rows again for each row that a let captures, also for a limit.
        (
            "query result:\n    let first:\n        capture rows\n        from firsts\n"
            "        where firsts.id == rows.id\n        select low = id\n        order by id\n"
            "        limit 1\n    from rows\n    cross join first\n"
            "    select id = rows.id, low = first.low\n",
            False,
        ),
        (
            "query result:\n    let first:\n        from firsts\n        select low = id\n"
            "        order by id\n        limit 1\n    from rows\n    cross join first\n"
            "    select id = rows.id, low = first.low\n",
            True,
        ),
        # One relation has one text for its two readers.
        (
            "table more:\n" + JOINED.format("firsts", "flag = firsts.flag") + "\n"
            "query result:\n    union all firsts, more\n",
            False,
        ),
        # An `any` is a semijoin.
        (
            "query result:\n    from rows\n"
            "    where any(f.id == rows.id for f in firsts)\n    select id\n",
            False,
        ),
    ),
    ids=(
        "union",
        "union in a join",
        "beside a scalar",
        "in a scalar",
        "groups in a join",
        "in a join",
        "in a limited let that captures",
        "in a limited let",
        "in a union and a join",
        "in an any",
    ),
)
def test_mysql_keeps_the_index_of_a_first_rank_for_a_join_alone(
    tmp_path, target, body, alone
):
    kept = "table kept:\n    from rows\n    select id, flag\n\n"
    item = _item(target, FIRSTS + (kept if "kept" in body else "") + body)
    _, data = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    sql = _sql(emission_public.decode_public(data)).replace("CAST(1 AS SIGNED)", "1")
    assert re.findall(r"(<?=) 1\b", sql) == (
        [] if target != "mysql" else ["<="] if alone else ["="]
    )
