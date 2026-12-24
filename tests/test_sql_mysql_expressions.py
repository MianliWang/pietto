from __future__ import annotations

import itertools
import json
import re
from pathlib import Path
from typing import Any

import pytest

from _pietto_sql_emission_document import MYSQL_HINT
from _pietto_sql_mysql_case import mysql_lower, mysql_upper
import _pietto_cli_public as cli_public
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
import pietto.sql as sql_api

SHAPE = (
    "shape T:\n"
    "    email: Text\n"
    "    age: Int\n"
    "    id: Int\n"
    "    count: Int\n"
    "    ratio: Float\n"
    "    deleted_at: Timestamp | None\n"
    "    at: Date\n"
    "    ts: Timestamp\n"
    "    unit: Text\n"
    "    cost: Decimal(10, 2)\n"
    "    paid: Decimal(20, 4)\n"
    "    whole: Decimal(12, 0)\n"
    "    seen: Timestamp\n"
    "    code: Any\n"
    "    mark: Any\n"
    'source t: T = mysql.table("t")\n'
)

_SPREADS = ("stddev", "variance", "pvariance", "pstdev")

# Every letter whose upper-case pair is longer in UTF-8 under MySQL's 0900 collations.
UPPER_CUTS = "ȿɀɐɑɒɜɡɥɦɪɫɬɱɽʇʝʞ"


def _emit(directory: Path, body: str) -> cli_public.Run:
    return cli_public.emit_sql(
        directory, SHAPE + "table q:\n    from t\n" + body, "mysql", "--format", "json"
    )


def _sql(directory: Path, body: str) -> str:
    run = _emit(directory, body)
    assert run.code == 0, run.out
    (artifact,) = run.json["artifacts"]
    return artifact["sql"]


def _selected(directory: Path, *items: str) -> str:
    return _sql(directory, "    select:\n" + "".join(f"        {i}\n" for i in items))


def _where(directory: Path, condition: str) -> str:
    return _sql(directory, f"    where {condition}\n    select:\n        id\n")


def test_approved_function_mappings_are_uppercase_and_recursive(
    tmp_path: Path,
) -> None:
    assert _selected(tmp_path, "a = lower(trim(email))", "b = len(email)") == (
        f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    {mysql_lower('TRIM(`email`)')} AS `a`,\n"
        "    CHAR_LENGTH(`email`) AS `b`\nFROM `t`"
    )


def test_lower_and_upper_return_the_whole_text(tmp_path: Path) -> None:
    """MySQL's functions cut a text at a letter whose pair is longer in UTF-8, so
    `LOWER('ȺBC')` is `ⱥ`. Where the server cut, the SQL asks it again with room."""
    assert _selected(tmp_path, "a = lower(email)", "b = upper(email)") == (
        f"SELECT {MYSQL_HINT}\n"
        "    CASE WHEN CHAR_LENGTH(LOWER(`email`)) < CHAR_LENGTH(`email`) THEN COALESCE("
        "LOWER(REPLACE(REPLACE(`email`,"
        " X'c8ba', RIGHT(LOWER(LPAD(LPAD(LEFT(`email`, 0), 1, X'c8ba'), 2, X'c4b0')), 1)),"
        " X'c8be', RIGHT(LOWER(LPAD(LPAD(LEFT(`email`, 0), 1, X'c8be'), 2, X'c4b0')), 1))),"
        " ELT(UUID_TO_BIN(_utf8mb4 'Pietto: lower() of a text too long for max_allowed_packet'),"
        " `email`)) ELSE LOWER(REVERSE(REVERSE(`email`))) END AS `a`,\n"
        "    CASE WHEN CHAR_LENGTH(UPPER(`email`)) < CHAR_LENGTH(`email`) THEN COALESCE("
        "RIGHT(UPPER(LPAD(`email`, CHAR_LENGTH(`email`) * 2, X'c4b1')), CHAR_LENGTH(`email`)),"
        " ELT(UUID_TO_BIN(_utf8mb4 'Pietto: upper() of a text too long for max_allowed_packet'),"
        " `email`)) ELSE UPPER(REVERSE(REVERSE(`email`))) END AS `b`\n"
        "FROM `t`"
    )


def test_upper_and_lower_write_over_a_copy_of_a_computed_column(tmp_path: Path) -> None:
    """MySQL's functions write over the text that they read, and all reads of a column
    that MySQL merged share it: `UPPER(y) = y` was true for every `y`."""
    run = _emit(
        tmp_path,
        "    select:\n        y = trim(email)\n\n"
        "table result:\n    from q\n    where upper(y) != y\n"
        "    select:\n        same = lower(y) == y\n",
    )

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.endswith(
        f"SELECT {MYSQL_HINT}\n    {mysql_lower('`y`')} = `y` AS `same`\nFROM `q`\n"
        f"WHERE {mysql_upper('`y`')} <> `y`"
    )
    # Only a test of the length, whose other half reads the text anew, reads it itself.
    for function in ("LOWER", "UPPER"):
        assert sql.count(f"{function}(`y`)") == sql.count(
            f"CASE WHEN CHAR_LENGTH({function}(`y`)) < CHAR_LENGTH(`y`)"
        )
        assert f"ELSE {function}(REVERSE(REVERSE(`y`))) END" in sql


@pytest.mark.parametrize(
    ("expression", "expected"),
    [
        # These texts hold no letter that the function cuts at.
        ('lower("ɐB")', "LOWER('ɐB')"),
        ('upper("ȺB")', "UPPER('ȺB')"),
        ("lower(Text(id))", "LOWER((CAST(`id` AS CHAR)))"),
        (
            'upper(concat("a", Text(id)) if id > 1 else None)',
            "UPPER((CASE WHEN (`id` > 1) THEN CONCAT('a', (CAST(`id` AS CHAR))) ELSE NULL END))",
        ),
        ("lower(trim(lower(email)))", f"LOWER(TRIM({mysql_lower('`email`')}))"),
        (
            'lower(lpad(lower(email), 9, "x"))',
            "LOWER(CASE WHEN CHAR_LENGTH({0}) >= 9 THEN {0} ELSE "
            "LPAD({0}, 9, 'x') END)".format(mysql_lower("`email`")),
        ),
        ('nullif(lower("A"), upper("b"))', "NULLIF(LOWER('A'), UPPER('b'))"),
        # These may.
        ('lower("ȾB")', mysql_lower("'ȾB'")),
        *[(f'upper("{letter}")', mysql_upper(f"'{letter}'")) for letter in UPPER_CUTS],
        ("upper(lower(email))", mysql_upper(mysql_lower("`email`"))),
        ('lower(coalesce("A", email))', mysql_lower("COALESCE('A', `email`)")),
        (
            'lower(concat("Ⱥ", Text(id)))',
            mysql_lower("CONCAT('Ⱥ', (CAST(`id` AS CHAR)))"),
        ),
        (
            'lower("a" if id > 1 else email)',
            mysql_lower("(CASE WHEN (`id` > 1) THEN 'a' ELSE `email` END)"),
        ),
        ("lower(substr(email, 1, 2))", mysql_lower("SUBSTRING(`email`, 1, 2)")),
        # A text beside the lower one may bring a collation whose function changes more letters.
        (
            "lower(concat(lower(email), lower(unit)))",
            mysql_lower(f"CONCAT({mysql_lower('`email`')}, {mysql_lower('`unit`')})"),
        ),
        (
            "upper(coalesce(upper(email), Text(id)))",
            mysql_upper(f"COALESCE({mysql_upper('`email`')}, (CAST(`id` AS CHAR)))"),
        ),
        (
            "lower(lower(email) if id > 1 else lower(unit))",
            mysql_lower(
                f"(CASE WHEN (`id` > 1) THEN {mysql_lower('`email`')} "
                f"ELSE {mysql_lower('`unit`')} END)"
            ),
        ),
    ],
)
def test_lower_and_upper_stay_bare_where_no_text_can_be_cut(
    expression: str, expected: str, tmp_path: Path
) -> None:
    assert _selected(tmp_path, f"a = {expression}") == (
        f"SELECT {MYSQL_HINT}\n    {expected} AS `a`\nFROM `t`"
    )


@pytest.mark.parametrize(
    ("value", "searched", "expected"),
    [
        ('"ab"', "email", "INSTR(REPLACE(COALESCE('#', `email`), '#', 'ab'), `email`)"),
        (
            '"a\\\\b"',
            "email",
            "INSTR(REPLACE(COALESCE('#', `email`), '#', _utf8mb4 X'615c62'), `email`)",
        ),
        (
            'concat("a", lower("B"))',
            "upper(email)",
            f"INSTR(REPLACE(COALESCE('#', {mysql_upper('`email`')}), '#', "
            f"CONCAT('a', LOWER('B'))), {mysql_upper('`email`')})",
        ),
        # REPLACE and NULLIF have their first argument's collation.
        (
            'replace("ab", email, "x")',
            "email",
            "INSTR(REPLACE(COALESCE('#', `email`), '#', "
            "REPLACE('ab', `email`, 'x')), `email`)",
        ),
        (
            'nullif("ab", email)',
            "email",
            "INSTR(REPLACE(COALESCE('#', `email`), '#', "
            "NULLIF('ab', `email`)), `email`)",
        ),
        (
            '("ab" if id > 1 else None)',
            "email",
            "INSTR(REPLACE(COALESCE('#', `email`), '#', "
            "(CASE WHEN (`id` > 1) THEN 'ab' ELSE NULL END)), `email`)",
        ),
        (
            'concat("a", Text(id))',
            "email",
            "INSTR(REPLACE(COALESCE('#', `email`), '#', "
            "CONCAT('a', (CAST(`id` AS CHAR)))), `email`)",
        ),
        # One arm with a column gives the whole text its collation.
        (
            '"cab"',
            '("ab" if id > 1 else email)',
            "INSTR(REPLACE(COALESCE('#', (CASE WHEN (`id` > 1) THEN 'ab' ELSE `email`"
            " END)), '#', 'cab'), (CASE WHEN (`id` > 1) THEN 'ab' ELSE `email` END))",
        ),
        ("email", '"ab"', "INSTR(`email`, 'ab')"),
        ('concat("a", email)', "unit", "INSTR(CONCAT('a', `email`), `unit`)"),
        (
            'replace(email, "a", "b")',
            "unit",
            "INSTR(REPLACE(`email`, 'a', 'b'), `unit`)",
        ),
        ('"ab"', '"b"', "INSTR('ab', 'b')"),
        ('"1,2"', "Text(id)", "INSTR('1,2', (CAST(`id` AS CHAR)))"),
    ],
)
def test_contains_searches_a_literal_under_the_collation_of_the_column(
    value: str, searched: str, expected: str, tmp_path: Path
) -> None:
    """MySQL's INSTR compares under its first argument's collation, which for a literal is
    not the column's, and REPLACE's result keeps its first argument's. Only a text
    without a column beside a column needs the longer form."""
    assert _selected(tmp_path, f"a = contains({value}, {searched})") == (
        f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    {expected} > 0 AS `a`\nFROM `t`"
    )


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("nullif(-1.5, ratio) is None", "COALESCE(NULLIF((-1.5), `ratio`)) IS NULL"),
        (
            "same_value(ratio, nullif(1.0 + 0.5, ratio))",
            "(`ratio` <=> COALESCE(NULLIF((1.0 + 0.5), `ratio`)))",
        ),
        (
            'nullif(len("ab"), count) is not None',
            "COALESCE(NULLIF(CHAR_LENGTH('ab'), `count`)) IS NOT NULL",
        ),
        # So is an `any` that reads no column of the row.
        (
            "nullif(-1.5 if any(r.id == 3 for r in t) else 2.5, ratio) is None",
            "COALESCE(NULLIF((CASE WHEN EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE "
            "`_pietto_value_1`.`id` = 3) THEN (-1.5) ELSE 2.5 END), `ratio`)) IS NULL",
        ),
        # A literal, a value of the row and a value that is no number need no COALESCE.
        ("nullif(1.5, ratio) is None", "NULLIF(1.5, `ratio`) IS NULL"),
        ("nullif(ratio, -1.5) is None", "NULLIF(`ratio`, (-1.5)) IS NULL"),
        ("nullif(-count, age) is None", "NULLIF((-`count`), `age`) IS NULL"),
        ('nullif(lower("A"), email) is None', "NULLIF(LOWER('A'), `email`) IS NULL"),
    ],
)
def test_a_nullif_of_a_computed_constant_number_is_read_through_coalesce(
    condition: str, expected: str, tmp_path: Path
) -> None:
    """MySQL computes a constant once, and IS NULL of a NULLIF that compares it with a
    number of another MySQL type then takes it for NULL in every row."""
    sql = _where(tmp_path, condition)
    assert (
        sql
        == f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`\nFROM `t`\nWHERE {expected}"
    )


# The checker refuses each shape before any backend sees it; the backend's own
# messages for hand-built IR are pietto-sql's handbuilt oracle records.
ROUND_HINT = (
    "Invalid arguments for function round: write round(value) with a Decimal or"
    " Float value, or round(value, digits) with a Decimal value and digits an Int"
    " literal from -30 to 30"
)
DATE_TRUNC_HINT = (
    'Invalid arguments for function date_trunc: write date_trunc("month", value)'
    ' with a Date or Timestamp value; the unit is a quoted "year", "quarter",'
    ' "month", "week" or "day", or for a Timestamp also "hour", "minute" or "second"'
)


@pytest.mark.parametrize(
    ("expression", "message"),
    [
        pytest.param("round(ratio, 2)", ROUND_HINT, id="float-with-scale"),
        pytest.param("round(id)", ROUND_HINT, id="int"),
        pytest.param(
            "date_trunc()",
            "Invalid arguments for function date_trunc: expected 2, got 0",
            id="date-trunc-arity",
        ),
        pytest.param(
            'date_trunc("hour", at)', DATE_TRUNC_HINT, id="date-trunc-hour-of-a-date"
        ),
        pytest.param('date_trunc("weeks", ts)', DATE_TRUNC_HINT, id="date-trunc-weeks"),
        pytest.param(
            "date_trunc(unit, ts)", DATE_TRUNC_HINT, id="date-trunc-unit-field"
        ),
    ],
)
def test_mysql_refuses_unproven_function_shapes(
    expression: str, message: str, tmp_path: Path
) -> None:
    run = _emit(tmp_path, f"    select:\n        a = {expression}\n")

    assert run.code == 1
    assert run.json["artifacts"] == []
    assert [(d["code"], d["message"]) for d in run.json["diagnostics"]] == [
        ("PIE-S2104", message)
    ]


def test_q1_int_to_float_cast_uses_explicit_double(tmp_path: Path) -> None:
    assert _selected(tmp_path, "a = Float(id)") == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    CAST(`id` AS DOUBLE) AS `a`\nFROM `t`"
    )


@pytest.mark.parametrize(
    ("operator", "expected"),
    [
        ("==", "`count` = 1"),
        ("!=", "`count` <> 1"),
        ("<", "`count` < 1"),
        ("<=", "`count` <= 1"),
        (">", "`count` > 1"),
        (">=", "`count` >= 1"),
    ],
)
def test_comparison_ir_maps_approved_operators(
    operator: str, expected: str, tmp_path: Path
) -> None:
    assert _where(tmp_path, f"count {operator} 1").endswith(f"\nWHERE {expected}")


FLOAT_FIELDS = (("id", "Int", False), ("ratio", "Float", True), ("rate", "Float", True))
DOUBLE = {
    "storage": {"kind": "my_double"},
    "nullable": True,
    "domain": {"kind": "finite_float", "format": "binary64"},
}
# A condition of a Float; how MySQL's SQL of a single file writes it beside an ORDER BY, a MIN or
# a MAX, and how that of a project does, `0` for a zero and None where it stays as it is.
ZERO_TESTS = {
    "ratio == 0.0": (
        "(`ratio` >= 0.0) AND (`ratio` <= 0.0)",
        "(ratio >= 0 AND ratio <= 0)",
    ),
    "0.0 == ratio": (
        "(0.0 >= `ratio`) AND (0.0 <= `ratio`)",
        "(0 >= ratio AND 0 <= ratio)",
    ),
    "ratio == -0.0": (
        "(`ratio` >= (-0.0)) AND (`ratio` <= (-0.0))",
        "(ratio >= (-0) AND ratio <= (-0))",
    ),
    "not (ratio != 0.0)": (
        "NOT ((`ratio` < 0.0) OR (`ratio` > 0.0))",
        "(NOT (ratio < 0 OR ratio > 0))",
    ),
    "ratio in (0.0,)": (
        "(`ratio` >= 0.0) AND (`ratio` <= 0.0)",
        "(ratio >= 0 AND ratio <= 0)",
    ),
    "not (ratio not in (0.0,))": (
        "NOT ((`ratio` < 0.0) OR (`ratio` > 0.0))",
        "(NOT (ratio < 0 OR ratio > 0))",
    ),
    "same_value(ratio, 0.0)": (
        "(`ratio` >= 0.0) AND (`ratio` <= 0.0)",
        "(ratio >= 0 AND ratio <= 0)",
    ),
    "0.0 <= ratio <= 0.0": (
        "(`ratio` >= 0.0) AND (`ratio` <= 0.0)",
        "(ratio >= 0 AND ratio <= 0)",
    ),
    # A constant that MySQL computes can be zero.
    "ratio == abs(0.0)": (
        "(`ratio` >= ABS(0.0)) AND (`ratio` <= ABS(0.0))",
        "(ratio >= ABS(0) AND ratio <= ABS(0))",
    ),
    # ... or NULL, and two NULLs are the same value.
    "same_value(ratio, nullif(0.0, 0.0))": (
        "((`ratio` + 0.0) <=> (NULLIF(0.0, 0.0) + 0.0))",
        "(ratio + 0e0 <=> NULLIF(0, 0) + 0e0)",
    ),
    "same_value(ratio, coalesce(None, nullif(1.5, 1.5)))": (
        "((`ratio` + 0.0) <=> (COALESCE(NULL, NULLIF(1.5, 1.5)) + 0.0))",
        "(ratio + 0e0 <=> COALESCE(NULL, NULLIF(1.5, 1.5)) + 0e0)",
    ),
    # Two bounds that differ here can be one value to MySQL: two computed constants, or two
    # columns of a relation that it merges.
    "coalesce(0.0, 1.5) <= ratio <= abs(0.0)": (
        "(`ratio` >= COALESCE(0.0, 1.5)) AND (`ratio` <= ABS(0.0))",
        "(ratio >= COALESCE(0, 1.5) AND ratio <= ABS(0))",
    ),
    "0.0 <= ratio <= rate": (
        "(`ratio` >= 0.0) AND (`ratio` <= `rate`)",
        "(ratio >= 0 AND ratio <= rate)",
    ),
    "coalesce(ratio, 0.0) <= 0.0 <= coalesce(rate, 9.5)": (
        "(0.0 >= COALESCE(`ratio`, 0.0)) AND (0.0 <= COALESCE(`rate`, 9.5))",
        "(0 >= COALESCE(ratio, 0) AND 0 <= COALESCE(rate, 9.5))",
    ),
    # A computed value stands once.
    "0.0 <= abs(ratio) <= 0.0": (
        "ABS(`ratio`) BETWEEN 0.0 AND (0.0 + 0.0)",
        "(ABS(ratio) BETWEEN 0 AND 0 + 0e0)",
    ),
    # MySQL drops the constant part of an OR, and with it what hides the equality.
    "ratio == 0.0 or (rate == 0.0 and 1 == 2)": (
        "((`ratio` >= 0.0) AND (`ratio` <= 0.0)) OR "
        "(((`rate` >= 0.0) AND (`rate` <= 0.0)) AND (1 = 2))",
        "((ratio >= 0 AND ratio <= 0) OR ((rate >= 0 AND rate <= 0) AND (1 = 2)))",
    ),
    # A computed value, which an index of the expression can hold.
    "coalesce(ratio, 1.5) == 0.0": (
        "(COALESCE(`ratio`, 1.5) + 0.0) = (0.0 + 0.0)",
        "(COALESCE(ratio, 1.5) + 0e0 = 0 + 0e0)",
    ),
    # No zero is compared, no index answers it, or MySQL computes the test.
    "ratio == 5.0": None,
    "ratio in (0.0, 5.0)": None,
    "0.0 <= ratio <= 5.0": None,
    "rate <= ratio <= 5.0": None,
    "ratio <= 5.0 <= ratio": None,
    "ratio <= 0.0": None,
    "ratio != 0.0": None,
    "not (ratio == 0.0)": None,
    "not (0.0 <= ratio <= 0.0)": None,
    "(ratio == 0.0) == True": None,
    "coalesce(ratio == 0.0, False)": None,
    "ratio == 0.0 if id == 1 else rate == 0.0": None,
    "nullif(ratio, 0.0) is None": None,
    "id == 0": None,
}
# How a statement reads the rows, and whether MySQL can read an index in order for it.
_ORDERED = {
    "    select id\n": False,
    "    select n = count()\n": False,
    "    select distinct id\n": False,
    "    select id\n    order by id desc\n    limit 5\n": True,
    "    select id\n    order by id\n": True,
    "    select high = max(id)\n": True,
    "    select low = min(rate)\n": True,
}


def _float_conditions(directory: Path, condition: str, single: bool) -> list[str]:
    """The WHERE of each statement of `_ORDERED` with `condition`."""
    found = []
    for index, tail in enumerate(_ORDERED):
        body = f"    where {condition}\n{tail}"
        if single:
            shape = "".join(
                f"    {name}: {kind}{' | None' if nullable else ''}\n"
                for name, kind, nullable in FLOAT_FIELDS
            )
            run = cli_public.emit_sql(
                directory,
                f'shape T:\n{shape}source t: T = mysql.table("t")\n'
                f"table q:\n    from t\n{body}",
                "mysql",
                "--format",
                "json",
            )
            assert run.code == 0, run.out
            sql = " ".join(run.json["artifacts"][0]["sql"].split())
            sql = sql.split(" WHERE ", 1)[1]
            sql = sql.split(" ORDER BY ")[0].split(" GROUP BY ")[0]
        else:
            _, data = probe.temporal_case(
                directory / str(index),
                "mysql",
                "    from rows\n" + body,
                fields=FLOAT_FIELDS,
                representations={"ratio": DOUBLE, "rate": DOUBLE},
            )
            document = emission_public.decode_public(data)
            assert document["status"] == "VERIFIED", document
            sql = document["sql"].split(" WHERE ", 1)[1]
            # Up to the `)` of the CTE.
            depth = itertools.accumulate((c == "(") - (c == ")") for c in sql)
            sql = sql[: next(i for i, held in enumerate(depth) if held < 0)]
            for held, text in (
                ("`s0`.`ratio`", "ratio"),
                ("`s0`.`rate`", "rate"),
                ("`s0`.`id`", "id"),
                ("CAST(0.0e0 AS DOUBLE)", "0"),
            ):
                sql = sql.replace(held, text)
            sql = re.sub(
                r"CAST\((\d(?:\.\d)?)(?:e0)? AS (?:DOUBLE|SIGNED)\)", r"\1", sql
            )
        found.append(sql.removesuffix("\n"))
    return found


@pytest.mark.parametrize("single", [True, False], ids=["single file", "project"])
@pytest.mark.parametrize("condition", ZERO_TESTS)
def test_a_float_is_tested_for_zero_by_value_where_an_index_is_read_in_order(
    tmp_path: Path, condition: str, single: bool
) -> None:
    """MySQL looks a zero up by its bits for an ORDER BY, a MIN or a MAX, and then loses the
    rows of the other zero. A range compares the values."""
    forms = ZERO_TESTS[condition]
    found = _float_conditions(tmp_path, condition, single)
    ordered = {
        sql for sql, order in zip(found, _ORDERED.values(), strict=True) if order
    }
    (plain,) = {*found} - ordered if forms else {*found}
    if forms is None:
        assert ordered == {plain}
    else:
        assert ordered == {forms[0] if single else forms[1]}
        assert " >= " not in plain and " + 0" not in plain and " < " not in plain


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("ratio == 0", "(`ratio` >= 0) AND (`ratio` <= 0)"),
        ("ratio == 0.0", "(`ratio` >= 0.0) AND (`ratio` <= 0.0)"),
        # One BETWEEN compares all three in one type, which two tests may not. One bound written
        # twice makes an equality.
        ("0 <= ratio <= 0", "(`ratio` >= 0) AND (`ratio` <= 0)"),
        ("0 <= ratio <= 0.0", "`ratio` BETWEEN 0 AND (0.0 + 0.0)"),
        ("0 <= ratio <= 5", "`ratio` BETWEEN 0 AND 5"),
        # Two dates beside a 0 are compared as dates, and a bound of no type is not that 0.
        ("0 <= ratio <= rate", "`ratio` BETWEEN 0 AND `rate`"),
        ("rate <= ratio <= 0", "`ratio` BETWEEN `rate` AND 0"),
        ("ratio == 5", "`ratio` = 5"),
        # MySQL reads a text beside a Float as a number.
        ('ratio == "0"', "(`ratio` >= '0') AND (`ratio` <= '0')"),
        ('ratio in ("-0.0",)', "(`ratio` >= '-0.0') AND (`ratio` <= '-0.0')"),
        ('"0" <= ratio <= "0"', "(`ratio` >= '0') AND (`ratio` <= '0')"),
        # Two texts are two values to MySQL, and a date between them no date beside each.
        ('"0" <= ratio <= "0.0"', "`ratio` BETWEEN '0' AND '0.0'"),
        ('"0" <= ratio <= 0', "`ratio` BETWEEN '0' AND 0"),
        ('rate <= "0" <= ratio', "'0' BETWEEN `rate` AND `ratio`"),
        # A computed value of such a column has no stated type either.
        (
            "coalesce(ratio, None) == 0",
            "(COALESCE(`ratio`, NULL) >= 0) AND (COALESCE(`ratio`, NULL) <= 0)",
        ),
        (
            'coalesce(ratio, None) == "0"',
            "(COALESCE(`ratio`, NULL) >= '0') AND (COALESCE(`ratio`, NULL) <= '0')",
        ),
        (
            '"0" <= coalesce(ratio, None) <= "0"',
            "(COALESCE(`ratio`, NULL) >= '0') AND (COALESCE(`ratio`, NULL) <= '0')",
        ),
        (
            'coalesce(ratio, "1") == "0"',
            "(COALESCE(`ratio`, '1') >= '0') AND (COALESCE(`ratio`, '1') <= '0')",
        ),
        # No Float compares with these.
        ('ratio == "a"', "`ratio` = 'a'"),
        ("ratio == False", "`ratio` = FALSE"),
        ("ratio == rate", "`ratio` = `rate`"),
    ],
)
def test_a_column_of_no_stated_type_is_tested_for_zero_as_a_float_is(
    tmp_path: Path, condition: str, expected: str
) -> None:
    run = cli_public.emit_sql(
        tmp_path,
        'source t = mysql.table("t")\n'
        f"table q:\n    from t\n    where {condition}\n    select id\n    order by id desc\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    assert f"\nWHERE {expected}\nORDER BY" in run.json["artifacts"][0]["sql"]


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("ratio == zero", "(`ratio` >= `zero`) AND (`ratio` <= `zero`)"),
        ("ratio in (zero,)", "(`ratio` >= `zero`) AND (`ratio` <= `zero`)"),
        (
            "not (ratio != zero)",
            "NOT ((`ratio` < `zero`) OR (`ratio` > `zero`))",
        ),
        (
            "same_value(ratio, zero)",
            "((`ratio` >= `zero`) AND (`ratio` <= `zero`)) OR "
            "((`ratio` IS NULL) AND (`zero` IS NULL))",
        ),
        ("zero <= ratio <= zero", "(`ratio` >= `zero`) AND (`ratio` <= `zero`)"),
        ("0.0 <= ratio <= zero", "`ratio` BETWEEN 0.0 AND (`zero` + 0.0)"),
        ("ratio == word", "`ratio` = `word`"),
        ("word <= ratio <= word", "`ratio` BETWEEN `word` AND `word`"),
        ("ratio == ratio2", "`ratio` = `ratio2`"),
    ],
)
@pytest.mark.parametrize("zero", ["0.0", "0", "abs(0.0)", "1 - 1"])
def test_a_constant_of_a_relation_over_a_source_without_a_shape_can_be_zero(
    tmp_path: Path, condition: str, expected: str, zero: str
) -> None:
    """MySQL merges the relations and finds the constant, of which the file states a type only
    where it writes it."""
    run = cli_public.emit_sql(
        tmp_path,
        'source t = mysql.table("t")\n'
        "table below:\n    from t\n    select:\n        id\n        ratio\n"
        f'        ratio2 = ratio\n        zero = {zero}\n        word = "a"\n'
        "table middle:\n    from below\n    select:\n        id\n        ratio\n"
        "        ratio2\n        zero\n        word\n"
        f"query q:\n    from middle\n    where {condition}\n    select id\n"
        "    order by id desc\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    (sql,) = (a["sql"] for a in run.json["artifacts"] if a["name"] == "q")
    assert f"\nWHERE {expected}\nORDER BY" in sql


@pytest.mark.parametrize(
    ("negated", "expected"),
    [
        (False, "`deleted_at` IS NULL"),
        (True, "`deleted_at` IS NOT NULL"),
    ],
)
def test_is_null_ir_renders_both_forms(
    negated: bool, expected: str, tmp_path: Path
) -> None:
    test = "is not None" if negated else "is None"
    assert _where(tmp_path, f"deleted_at {test}").endswith(f"\nWHERE {expected}")


def test_between_ir_renders_inclusive_predicate(tmp_path: Path) -> None:
    assert _where(tmp_path, "18 <= age <= 65") == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`\nFROM `t`\nWHERE `age` BETWEEN 18 AND 65"
    )


_HALF = "2024-01-31 23:59:59.5"


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        # A key rounds the wider number, and a hash key clamps the longer one.
        ("age == cost", "`age` = `cost` AND `age` <= `cost` AND `age` >= `cost`"),
        ("cost == age", "`cost` = `age` AND `cost` <= `age` AND `cost` >= `age`"),
        (
            "cost == whole",
            "`cost` = `whole` AND `cost` <= `whole` AND `cost` >= `whole`",
        ),
        (
            "cost * 2 == paid",
            "(`cost` * 2) = `paid` AND (`cost` * 2) <= `paid` AND (`cost` * 2) >= `paid`",
        ),
        ("age == 1.5", "`age` = 1.5 AND `age` <= 1.5 AND `age` >= 1.5"),
        ("age == -1.5", "`age` = (-1.5) AND `age` <= (-1.5) AND `age` >= (-1.5)"),
        ("age in (cost)", "`age` IN (`cost`) AND `age` <= `cost` AND `age` >= `cost`"),
        ("not (age != cost)", "NOT (`age` < `cost` OR `age` > `cost`)"),
        ("not (age not in (cost))", "NOT (`age` < `cost` OR `age` > `cost`)"),
        (
            "cost <= age <= cost",
            "`age` BETWEEN `cost` AND `cost` AND `age` <= `cost` AND `age` >= `cost`",
        ),
        (
            "same_value(age, cost)",
            "(`age` <=> `cost` AND COALESCE(`age` <= `cost` AND `age` >= `cost`, TRUE))",
        ),
        # MySQL puts the constant that a time equals into bounds, but not into a cast.
        ("at == ts", "`at` = `ts` AND CAST(`at` AS DATETIME(6)) = `ts`"),
        # The columns of two Timestamps may have different digits.
        (
            "ts == seen",
            "`ts` = `seen` AND CAST(`ts` AS DATETIME(6)) = CAST(`seen` AS DATETIME(6))",
        ),
        (
            f'ts == "{_HALF}"',
            f"`ts` = '{_HALF}' AND CAST(`ts` AS DATETIME(6)) = '{_HALF}'",
        ),
        ("not (at != ts)", "NOT (CAST(`at` AS DATETIME(6)) <> `ts`)"),
        # Beside a Float every test goes wrong, and MySQL may read no index of the other side.
        ("age == ratio", "CAST(`age` AS DOUBLE) = `ratio`"),
        ("ratio < cost", "`ratio` < CAST(`cost` AS DOUBLE)"),
        ("same_value(age, ratio)", "(CAST(`age` AS DOUBLE) <=> `ratio`)"),
        (
            "age <= ratio <= cost",
            "`ratio` BETWEEN CAST(`age` AS DOUBLE) AND CAST(`cost` AS DOUBLE)",
        ),
        (
            "cost <= age <= ratio",
            "`age` >= `cost` AND CAST(`age` AS DOUBLE) <= `ratio`",
        ),
        # `1e+16` is a DOUBLE in MySQL.
        ("age < 10000000000000000.0", "`age` < 10000000000000000"),
        # A field typed Any may store any of these, so its second test needs no type.
        ("code == cost", "`code` = `cost` AND COALESCE(`code` = `cost`)"),
        ("ts == code", "`ts` = `code` AND COALESCE(`ts` = `code`)"),
        ("code == mark", "`code` = `mark` AND COALESCE(`code` = `mark`)"),
        ("code == 1.5", "`code` = 1.5 AND COALESCE(`code` = 1.5)"),
        (f'code == "{_HALF}"', f"`code` = '{_HALF}' AND COALESCE(`code` = '{_HALF}')"),
        ("code != cost", "COALESCE(`code` <> `cost`)"),
        (
            "same_value(code, age)",
            "(`code` <=> `age` AND COALESCE(`code` <=> `age`))",
        ),
        ("code < ratio", "CAST(`code` AS DOUBLE) < `ratio`"),
        # MySQL puts a constant that `ratio` equals into every test of the query.
        (
            "(1 if age == ratio else 0) == 1",
            "(CASE WHEN (CAST(`age` AS DOUBLE) = `ratio`) THEN 1 ELSE 0 END) = 1",
        ),
        # In a semijoin a DECIMAL Float is a key where it is computed in place, too.
        (
            "any(r.age * 0.5 == t.ratio for r in t)",
            "EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE "
            "CAST((`_pietto_value_1`.`age` * 0.5) AS DOUBLE) = (`t`.`ratio` + 0.0))",
        ),
        (
            "any(r.id == 1 and t.ratio in (r.age * 0.5,) for r in t)",
            "EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE (`_pietto_value_1`.`id` = 1)"
            " AND ((`t`.`ratio` + 0.0) IN (CAST((`_pietto_value_1`.`age` * 0.5) AS DOUBLE))))",
        ),
        # NOT makes an equality of these, so `!=` is cast wherever it stands in an `any`.
        (
            "any(not (r.age * 0.5 != t.ratio) for r in t)",
            "EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE NOT "
            "(CAST((`_pietto_value_1`.`age` * 0.5) AS DOUBLE) <> (`t`.`ratio` + 0.0)))",
        ),
        (
            "any(not (t.ratio not in (r.age * 0.5,)) for r in t)",
            "EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE NOT "
            "((`t`.`ratio` + 0.0) NOT IN (CAST((`_pietto_value_1`.`age` * 0.5) AS DOUBLE))))",
        ),
        (
            "any(r.age * 0.5 != t.ratio for r in t)",
            "EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE "
            "CAST((`_pietto_value_1`.`age` * 0.5) AS DOUBLE) <> (`t`.`ratio` + 0.0))",
        ),
    ],
)
def test_two_types_are_compared_where_a_key_cannot_round_them(
    condition: str, expected: str, tmp_path: Path
) -> None:
    """MySQL looks a value up in the type of the key (1.5 as 2, half a second before midnight as
    the next day) and then drops the `=`, and it joins two numbers by a hash that clamps one, so
    rows that do not match came back. The second test keeps them out and leaves the key to the
    first."""
    assert _where(tmp_path, condition).endswith(f"\nWHERE {expected}")


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("age == count", "`age` = `count`"),
        # One hash key holds both: 16 digits before the point and 4 after it.
        ("cost == paid", "`cost` = `paid`"),
        ("cost == 1.234", "`cost` = 1.234"),
        ("age == 2.0", "`age` = 2.0"),
        ("cost == 1", "`cost` = 1"),
        ("ts == ts", "`ts` = `ts`"),
        ('ts == "2024-01-31 23:59:59"', "`ts` = '2024-01-31 23:59:59'"),
        ('at == "2024-01-31"', "`at` = '2024-01-31'"),
        # MySQL keeps every test but `=` beside the key that it looks up.
        ("age < cost", "`age` < `cost`"),
        ("at >= ts", "`at` >= `ts`"),
        ("at <= ts <= deleted_at", "`ts` BETWEEN `at` AND `deleted_at`"),
        ("at == date_of(ts)", "`at` = DATE(`ts`)"),
        ("1.5 <= age <= 2.5", "`age` BETWEEN 1.5 AND 2.5"),
        ("age in (cost, 2)", "`age` IN (`cost`, 2)"),
        ("same_value(at, ts)", "(`at` <=> `ts`)"),
        ("cost == -1", "`cost` = (-1)"),
        ("cost != -1", "`cost` <> (-1)"),
        ("cost in (-1,)", "`cost` IN ((-1))"),
        ("same_value(cost, -1)", "(`cost` <=> (-1))"),
        ("ratio > -1", "`ratio` > (-1)"),
        ("ratio == age * 0.5", "`ratio` = (`age` * 0.5)"),
        ("nullif(ratio, 0.1) > ratio", "NULLIF(`ratio`, 0.1) > `ratio`"),
        ("nullif(age * 0.5, 0.00001) > age", "NULLIF((`age` * 0.5), 1e-05) > `age`"),
        # No type of `code` rounds these.
        ("code == -1", "`code` = (-1)"),
        ('code == "paid"', "`code` = 'paid'"),
        ('code == "2024-01-31"', "`code` = '2024-01-31'"),
        ("code == unit", "`code` = `unit`"),
        ("code < cost", "`code` < `cost`"),
        # MySQL reads a key for a test under AND, OR and NOT only.
        (
            "(1 if age == cost else 0) == 1",
            "(CASE WHEN (`age` = `cost`) THEN 1 ELSE 0 END) = 1",
        ),
        ("coalesce(at != ts, False)", "COALESCE((`at` <> `ts`), FALSE)"),
        ("(code == cost) == (age > 1)", "(`code` = `cost`) = (`age` > 1)"),
        # A semijoin stores its rows by no range, by no constant and by no test in a value.
        *(
            (
                f"any({test} for r in t)",
                f"EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE {sql})",
            )
            for test, sql in (
                (
                    "r.age * 0.5 <= t.ratio",
                    "(`_pietto_value_1`.`age` * 0.5) <= `t`.`ratio`",
                ),
                (
                    "r.id == t.id and r.ratio == 0.5 + 0.5",
                    "(`_pietto_value_1`.`id` = `t`.`id`)"
                    " AND (`_pietto_value_1`.`ratio` = (0.5 + 0.5))",
                ),
                (
                    "(1 if r.age * 0.5 == t.ratio else 0) == 1",
                    "(CASE WHEN ((`_pietto_value_1`.`age` * 0.5) = (`t`.`ratio` + 0.0)) "
                    "THEN 1 ELSE 0 END) = 1",
                ),
            )
        ),
    ],
)
def test_a_pair_that_no_key_rounds_keeps_its_one_test(
    condition: str, expected: str, tmp_path: Path
) -> None:
    assert _where(tmp_path, condition).endswith(f"\nWHERE {expected}")


_NOON = "TIMESTAMP '2024-01-31 12:00:00.000000'"


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        # Two texts for one time are two texts to MySQL, and beside a Date it keeps the time.
        (
            'at == "2024-01-31" and at == "2024-01-31 00:00:00"',
            "(`at` = DATE '2024-01-31') AND (`at` = DATE '2024-01-31')",
        ),
        ('at == "2024-01-31 12:00:00"', "`at` = DATE '2024-01-31'"),
        ('"2024-01-31T12:00" >= at', "DATE '2024-01-31' >= `at`"),
        ('at != "2024-1-31"', "`at` <> DATE '2024-01-31'"),
        ('same_value(at, " 2024-01-31 ")', "(`at` <=> DATE '2024-01-31')"),
        ('at == "2024-01-31 24:00:00"', "`at` = DATE '2024-01-31'"),
        (
            'at in ("2024-01-31", "2024-02-01 12:00:00")',
            "`at` IN (DATE '2024-01-31', DATE '2024-02-01')",
        ),
        (
            '"2024-01-31" <= ts <= "2024-02-01 00:00:00"',
            "`ts` BETWEEN TIMESTAMP '2024-01-31 00:00:00.000000'"
            " AND TIMESTAMP '2024-02-01 00:00:00.000000'",
        ),
        # One text, two types: each bound reads its own.
        (
            'at <= "2024-01-31 12:00:00" <= ts',
            f"DATE '2024-01-31' >= `at` AND {_NOON} <= `ts`",
        ),
        (
            'at == "2024-01-31" and ts == "2024-01-31 12:00:00"',
            f"(`at` = DATE '2024-01-31') AND (`ts` = {_NOON})",
        ),
        # PostgreSQL drops an offset, which MySQL would add.
        ('ts > "2024-01-31 12:00:00+02:00"', f"`ts` > {_NOON}"),
        ('ts > "2024-01-31T12:00:00Z"', f"`ts` > {_NOON}"),
        ('ts > "2024-01-31 12:00:00 -0530"', f"`ts` > {_NOON}"),
        # It rounds a half to the even digit and carries into the next day.
        ('ts > "2024-01-31 12:00:00.0000005"', f"`ts` > {_NOON}"),
        (
            'ts > "2024-02-29 23:59:59.9999999"',
            "`ts` > TIMESTAMP '2024-03-01 00:00:00.000000'",
        ),
        (
            'ts > "2024-12-31 24:00:00"',
            "`ts` > TIMESTAMP '2025-01-01 00:00:00.000000'",
        ),
        # The other text has no type to take, and stays.
        (
            'at == "2024-01-31" and code != "2024-01-31 00:00:00"',
            "(`at` = DATE '2024-01-31')"
            " AND (COALESCE(`code` <> '2024-01-31 00:00:00'))",
        ),
        (
            'at == "2024-01-31" and at != "2024/01/30"',
            "(`at` = DATE '2024-01-31') AND (`at` <> '2024/01/30')",
        ),
    ],
)
def test_a_text_beside_a_time_is_the_value_that_postgresql_reads(
    condition: str, expected: str, tmp_path: Path
) -> None:
    """MySQL 8.4 found no row for `coalesce(d, e) = '2024-01-31' AND coalesce(d, e) =
    '2024-01-31 00:00:00'`, since it compared the two texts, nor for a date beside a time."""
    assert _where(tmp_path, condition).endswith(f"\nWHERE {expected}")


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        (
            '"2024-01-31" <= at and ts < "2024-02-01"',
            "('2024-01-31' <= `at`) AND (`ts` < '2024-02-01')",
        ),
        (
            'ts in ("2024-01-31 12:00:00", "2024-02-01 12:00:00")',
            "`ts` IN ('2024-01-31 12:00:00', '2024-02-01 12:00:00')",
        ),
        ('at <= "2024-01-31" <= ts', "'2024-01-31' BETWEEN `at` AND `ts`"),
        (
            'at == "2024-01-31" and code != "paid"',
            "(`at` = '2024-01-31') AND (`code` <> 'paid')",
        ),
        # No full date or time: the server reads it, or refuses it.
        ('at == "2024-02-30"', "`at` = '2024-02-30'"),
        ('ts == "2024-01-31 12:00:00 UTC"', "`ts` = '2024-01-31 12:00:00 UTC'"),
        ('ts == "2024-01-31 24:00:01"', "`ts` = '2024-01-31 24:00:01'"),
        ('ts == "2024-01-31 12"', "`ts` = '2024-01-31 12'"),
        ('ts < "9999-12-31 24:00:00"', "`ts` < '9999-12-31 24:00:00'"),
        ('ts > "2024-01-31 12:00:00+16:00"', "`ts` > '2024-01-31 12:00:00+16:00'"),
        ('ts > "20240131 120000"', "`ts` > '20240131 120000'"),
    ],
)
def test_texts_that_write_times_in_full_and_alike_keep_their_bytes(
    condition: str, expected: str, tmp_path: Path
) -> None:
    assert _where(tmp_path, condition).endswith(f"\nWHERE {expected}")


def test_a_text_beside_a_field_without_a_type_stays(tmp_path: Path) -> None:
    run = cli_public.emit_sql(
        tmp_path,
        'source t = mysql.table("t")\n'
        'query q:\n    from t\n    where day == "2024-01-31" and day == "2024-01-31 00:00:00"\n'
        "    select:\n        day\n",
        "mysql",
    )
    assert run.code == 0, run.out
    assert "(`day` = '2024-01-31') AND (`day` = '2024-01-31 00:00:00')" in run.text


def test_the_texts_of_a_whole_statement_are_written_alike(tmp_path: Path) -> None:
    """MySQL merges the relations of a statement, so a text in one meets those of another."""
    run = cli_public.emit_sql(
        tmp_path,
        "shape T:\n    day: Date | None\n    at: Timestamp | None\n"
        'source t: T = mysql.table("t")\n'
        'table noon:\n    from t\n    where at == "2024-01-31 12:00:00"\n'
        "    select:\n        day\n"
        'query both:\n    from noon\n    where day == "2024-01-31"\n'
        "    select:\n        day\n"
        "query first:\n    from t\n    inner join noon on noon.day == t.day\n"
        '    where any(x.at == "2024-01-31" for x in t)\n'
        "    select:\n        day = t.day\n"
        'query one:\n    from t\n    where day == "2024-01-31"\n'
        "    select:\n        day\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    noon = "`at` = '2024-01-31 12:00:00'"
    assert noon in sql["noon"]
    assert "`day` = '2024-01-31'" in sql["one"]
    assert f"`at` = {_NOON}" in sql["both"]
    assert "`day` = DATE '2024-01-31'" in sql["both"]
    assert f"`at` = {_NOON}" in sql["first"]
    assert "`at` = TIMESTAMP '2024-01-31 00:00:00.000000'" in sql["first"]


def test_an_output_keeps_the_declared_digits_of_its_column(tmp_path: Path) -> None:
    """The digits decide whether two Decimals need the second test; a computed one has those of
    its one type, to which the relation converts it."""
    run = cli_public.emit_sql(
        tmp_path,
        SHAPE
        + "table a:\n    from t\n    select:\n        id\n        c = cost\n        d = cost * 2\n"
        + "table b:\n    from a\n    select:\n        id\n        c\n        d\n"
        + "query q:\n    from b\n    let u = t\n    inner join u on b.c == u.paid and b.d == u.paid\n"
        + "    select:\n        id = b.id\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    assert "CAST(`cost` * 2 AS DECIMAL(11, 2)) AS `d`" in sql
    assert sql.endswith("ON (`b`.`c` = `u`.`paid`) AND (`b`.`d` = `u`.`paid`)")


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    where b.tenth == b.cost\n    select:\n        id = b.id\n",
            "\nWHERE `b`.`tenth` = `b`.`cost` AND `b`.`tenth` <= `b`.`cost` AND `b`.`tenth` >= `b`.`cost`",
        ),
        (
            "    where b.count > b.most\n    select:\n        id = b.id\n",
            "\nWHERE `b`.`count` > `b`.`most`",
        ),
        (
            "    where b.tenth == b.most\n    select:\n        id = b.id\n",
            "\nWHERE `b`.`tenth` = `b`.`most` AND `b`.`tenth` <= `b`.`most` AND `b`.`tenth` >= `b`.`most`",
        ),
        # PostgreSQL compares a numeric with a double precision as two of the latter.
        (
            "    where b.tenth == b.ratio\n    select:\n        id = b.id\n",
            "\nWHERE CAST(`b`.`tenth` AS DOUBLE) = `b`.`ratio`",
        ),
        (
            "    where b.mixed == b.count\n    select:\n        id = b.id\n",
            "\nWHERE `b`.`mixed` = CAST(`b`.`count` AS DOUBLE)",
        ),
        # MySQL reads the exponent of `1e-05` as a DOUBLE.
        (
            "    where b.share > b.count and b.tiny < b.cost\n    select:\n        id = b.id\n",
            "\nWHERE (`b`.`share` > CAST(`b`.`count` AS DOUBLE))"
            " AND (`b`.`tiny` < CAST(`b`.`cost` AS DOUBLE))",
        ),
        (
            "    group by:\n        cost\n    select:\n        cost\n        top = max(tenth)\n"
            "    having top > cost and top == cost\n",
            "\nHAVING\n    (MAX(`tenth`) > `cost`) AND (MAX(`tenth`) = `cost` AND MAX(`tenth`) <= `cost`"
            " AND MAX(`tenth`) >= `cost`)",
        ),
        # PostgreSQL gives a nullif the type that it compares in; MySQL adds up DOUBLEs.
        (
            "    where nullif(b.tenth, b.ratio) == b.count\n    select:\n        id = b.id\n",
            "\nWHERE NULLIF(CAST(`b`.`tenth` AS DOUBLE), `b`.`ratio`) = CAST(`b`.`count` AS DOUBLE)",
        ),
        (
            "    group by:\n        cost\n    select:\n        cost\n        whole = sum(tenth)\n"
            "    having whole > cost\n",
            " END) > CAST(`cost` AS DOUBLE)",
        ),
        (
            "    select:\n        low = b.tenth\n        place = row_number() window(order by b.id)\n"
            "    qualify place > 0 and b.tenth > b.count and low > b.count\n",
            "(`__pietto_qualify_0` > `__pietto_qualify_1`)) AND (`low` > `__pietto_qualify_1`)",
        ),
        (
            "    let c = t\n    full join c on b.id == c.id\n    where b.tenth > c.age\n"
            "    select:\n        id = b.id\n",
            "\nWHERE `__pietto_full`.`__pietto_full_1` > `__pietto_full`.`__pietto_full_2`",
        ),
    ],
    ids=[
        "exact",
        "literal",
        "two",
        "double",
        "mixed",
        "exponent",
        "having",
        "nullif",
        "total",
        "qualify",
        "full",
    ],
)
def test_a_float_output_is_compared_as_the_number_that_mysql_computes(
    body: str, expected: str, tmp_path: Path
) -> None:
    """A Float field is a DOUBLE. A Float that a table computes from exact numbers is a DECIMAL,
    as it is `numeric` in PostgreSQL: read as a DOUBLE it equals a number that differs from it."""
    run = cli_public.emit_sql(
        tmp_path,
        SHAPE
        + "table a:\n    from t\n    select:\n        id\n        count\n        cost\n"
        + "        ratio\n        tenth = age * 0.1\n        most = 9007199254740992.0\n"
        + "        mixed = age * 0.1 if age > 1 else ratio\n"
        + "        share = age * 0.00001\n        tiny = 0.00001\n"
        + "table b:\n    from a\n    select:\n"
        + "".join(
            f"        {name}\n"
            for name in (
                *("id", "count", "cost", "ratio", "tenth", "most", "mixed"),
                *("share", "tiny"),
            )
        )
        + "query q:\n    from b\n"
        + body,
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    assert expected in run.json["artifacts"][-1]["sql"]


@pytest.mark.parametrize(
    ("value", "double"),
    [
        *((f"{name}(half)", False) for name in ("min", "max")),
        *((f"{name}(half)", True) for name in ("sum", "avg", *_SPREADS)),
        ("min(half) window(partition by age)", False),
        ("first_value(half) window(order by id)", False),
        ("nth_value(half, 2) window(order by id)", False),
        ("lag(half) window(order by id)", False),
        ("lag(half, 1, 0.5) window(order by id)", False),
        ("lead(half, 1, None) window(order by id)", False),
        # MySQL gives a lag or lead the type of both its values.
        ("lag(half, 1, 0.00001) window(order by id)", True),
        ("lead(half, 1, 10000000000000000.0) window(order by id)", True),
        ("lag(half, 1, ratio) window(order by id)", True),
        ("lag(ratio, 1, half) window(order by id)", True),
        # Arithmetic on a NULL is a DOUBLE, and so is a NULL that Pietto casts to one.
        ("half + None", True),
        ("-(None - half)", True),
        ("half * (age + None)", True),
        ("coalesce(half, age + None)", True),
        ("half if age > 1 else age + None", True),
        ("half if age > 1 else None", False),
        ("coalesce(half, None, half)", False),
        # A nullif has the type of its first value, and a constant stays as it is written.
        ("nullif(half, ratio)", True),
        ("nullif(0.5, ratio)", False),
        ("nullif(0.5 + 0.5, ratio)", False),
        ("nullif(0.00001, ratio)", True),
        # Such a constant beside a DOUBLE is one to PostgreSQL, so a column is cast beside it.
        ("nullif(half, nullif(0.5, ratio))", True),
        ("nullif(half, abs(coalesce(nullif(0.5, ratio), 1.5)))", True),
        ("nullif(0.5, nullif(0.5, ratio))", False),
        ("nullif(half, nullif(0.5, 1.5))", False),
    ],
)
def test_a_float_column_is_read_as_the_type_that_mysql_gives_it(
    value: str, double: bool, tmp_path: Path
) -> None:
    """An Int beside a DOUBLE column needs its cast: MySQL finds another row by a rounded key
    without it. Beside a DECIMAL column the cast would round the Int."""
    grouped = value.endswith("(half)")
    groups = "    group by:\n        count\n" if grouped else ""
    run = cli_public.emit_sql(
        tmp_path,
        SHAPE
        + "table a:\n    from t\n    select:\n        id\n        age\n        count\n"
        + "        ratio\n        half = age * 0.5\n"
        + f"table b:\n    from a\n{groups}    select:\n        count\n        k = {value}\n"
        + "table c:\n    from b\n    select:\n        count\n        k\n"
        + "query q:\n    from c\n    where k >= count\n    select:\n        count\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    beside = "CAST(`count` AS DOUBLE)" if double else "`count`"
    assert run.json["artifacts"][-1]["sql"].endswith(f"\nWHERE `k` >= {beside}")


@pytest.mark.parametrize("beside", ["cost", "ratio", "code"])
def test_a_chain_of_conditionals_over_two_types_grows_by_the_step(
    beside: str, tmp_path: Path
) -> None:
    """Each step reads the value of the last one once, so a second test there would multiply it."""
    sizes = []
    for steps in (4, 8, 12):
        lets = "".join(
            f"    let a{step} = 1 if a{step - 1} == {beside} else 2\n"
            for step in range(1, steps + 1)
        )
        sizes.append(
            len(
                _sql(
                    tmp_path,
                    f"    let a0 = age\n{lets}    select:\n        a = a{steps}\n",
                )
            )
        )
    assert sizes[2] - sizes[1] == sizes[1] - sizes[0]


@pytest.mark.parametrize(("operator", "expected"), [("+", "+1"), ("-", "-1")])
def test_unary_ir_renders_approved_operators(
    operator: str, expected: str, tmp_path: Path
) -> None:
    assert _selected(tmp_path, f"a = {operator}1") == (
        f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    {expected} AS `a`\nFROM `t`"
    )


@pytest.mark.parametrize(
    ("expression", "expected"),
    [
        ("-(-2)", "CAST(0 AS SIGNED) - (-2)"),
        ("-(-(-2))", "CAST(0 AS SIGNED) - (CAST(0 AS SIGNED) - (-2))"),
        ("count * -(1 - 3)", "`count` * (CAST(0 AS SIGNED) - (1 - 3))"),
        ("-abs(-2)", "CAST(0 AS SIGNED) - ABS((-2))"),
        # MySQL folds the null test of a NOT NULL column, and with it the CASE.
        (
            "-(1 if id is None else -2)",
            "CAST(0 AS SIGNED) - (CASE WHEN (`id` IS NULL) THEN 1 ELSE (-2) END)",
        ),
        # Never such a constant. `0 - x` of an UNSIGNED column would fail.
        ("-(2 if id > 0 else -2)", "-(CASE WHEN (`id` > 0) THEN 2 ELSE (-2) END)"),
        ("-count", "-`count`"),
        ("-(-count)", "-(-`count`)"),
        ("-(count - 2)", "-(`count` - 2)"),
        ("-(-1.5)", "-(-1.5)"),
    ],
)
def test_the_negation_of_a_possible_constant_stays_a_bigint(
    expression: str, expected: str, tmp_path: Path
) -> None:
    """MySQL types `-x` of a constant below zero as a DECIMAL, which passes the end of a
    signed 64-bit Int without an error."""
    assert _selected(tmp_path, f"a = {expression}") == (
        f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    {expected} AS `a`\nFROM `t`"
    )


def test_the_negation_of_a_constant_of_another_table_stays_a_bigint(
    tmp_path: Path,
) -> None:
    """MySQL merges the CTE that writes the constant, wherever the file writes it."""
    source = SHAPE + (
        "query q:\n    from middle\n"
        "    where any(o.age == middle.age and -o.low > 0 for o in middle)\n"
        "    select:\n        a = -low\n        b = -age\n    order by -low * age\n"
        "table middle:\n    from first\n    select:\n        low\n        age\n"
        "table first:\n    from t\n    select:\n        low = -2\n        age\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    (sql,) = (a["sql"] for a in run.json["artifacts"] if a["name"] == "q")
    assert sql.count("CAST(0 AS SIGNED) - ") == 3
    assert "-`age` AS `b`" in sql


@pytest.mark.parametrize(
    ("expression", "expected"),
    [
        ("1 + 2", "1 + 2"),
        ("1 - 2", "1 - 2"),
        ("1 * 2", "1 * 2"),
        # `/` of two Int values is integer division (PIE-S2106 warns at check).
        ("1 / 2", "1 DIV 2"),
        ("1 % 2", "1 % 2"),
        ("True and False", "TRUE AND FALSE"),
        ("True or False", "TRUE OR FALSE"),
    ],
)
def test_binary_ir_renders_approved_operators(
    expression: str, expected: str, tmp_path: Path
) -> None:
    assert _selected(tmp_path, f"a = {expression}") == (
        f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    {expected} AS `a`\nFROM `t`"
    )


def test_a_float_product_or_quotient_fails_where_postgresql_does(
    tmp_path: Path,
) -> None:
    # MySQL gives 0 for a DOUBLE product or quotient that rounds to it, and NULL
    # for a zero divisor. A product with a number of 1 or more cannot round to 0.
    # A column may be a DECIMAL, whose quotient keeps the digits that MySQL
    # computes: `* 1e0` tests the quotient in DOUBLE.
    zero = "THEN CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED)"
    small = "THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED)"
    for expression, expected in (
        (
            "ratio * ratio",
            f"CASE WHEN (`ratio` * `ratio`) = 0 AND `ratio` <> 0 AND `ratio` <> 0 "
            f"{small} ELSE `ratio` * `ratio` END",
        ),
        (
            "ratio / ratio",
            f"CASE WHEN (`ratio` * 1e0 / `ratio`) = 0 AND `ratio` <> 0 {small} "
            f"WHEN `ratio` IS NOT NULL AND `ratio` = 0 {zero} "
            "ELSE `ratio` / `ratio` END",
        ),
        ("ratio * 1.5", "`ratio` * 1.5"),
        ("2 * (ratio * 1.5)", "2 * (`ratio` * 1.5)"),
        (
            "ratio * 0.5",
            f"CASE WHEN (`ratio` * 0.5) = 0 AND `ratio` <> 0 AND 0.5 <> 0 {small} "
            "ELSE `ratio` * 0.5 END",
        ),
        ("0.5 * 0.5", "0.5 * 0.5"),
        (
            "0.5 / 0.5",
            f"CASE WHEN (0.5 * 1e0 / 0.5) = 0 AND 0.5 <> 0 {small} "
            f"WHEN 0.5 IS NOT NULL AND 0.5 = 0 {zero} ELSE 0.5 / 0.5 END",
        ),
        (
            "age * 1.0 / ratio",
            f"CASE WHEN ((`age` * 1.0) * 1e0 / `ratio`) = 0 AND (`age` * 1.0) <> 0 "
            f"{small} WHEN (`age` * 1.0) IS NOT NULL AND `ratio` = 0 {zero} "
            "ELSE (`age` * 1.0) / `ratio` END",
        ),
        ("-ratio + ratio - 0.5", "((-`ratio`) + `ratio`) - 0.5"),
    ):
        selected = _selected(tmp_path, f"a = {expression}")
        assert selected.endswith(f"\n    {expected} AS `a`\nFROM `t`"), selected


INT_ZERO = "THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)"


@pytest.mark.parametrize(
    ("expression", "expected"),
    [
        ("age % 2", "`age` % 2"),
        ("-7 / -3", "(-7) DIV (-3)"),
        (
            "age % age",
            "CASE WHEN `age` = 0 AND `age` IS NOT NULL {zero} ELSE `age` % `age` END",
        ),
        # The DECIMAL divisor keeps MIN / 1 and lets MIN / -1 fail (error 1690).
        (
            "age / 1",
            "CASE WHEN 1 = 0 AND `age` IS NOT NULL {zero} ELSE `age` DIV CAST(1 AS DECIMAL(65, 0)) END",
        ),
    ],
)
def test_an_int_division_fails_a_zero_divisor_as_postgresql_does(
    tmp_path: Path, expression: str, expected: str
) -> None:
    # MySQL's `DIV` and `%` give NULL for a zero divisor; a literal is not one.
    selected = _selected(tmp_path, f"a = {expression}")
    assert selected.endswith(f"\n    {expected.format(zero=INT_ZERO)} AS `a`\nFROM `t`")


def test_the_test_for_zero_holds_the_guards_of_the_divisor(tmp_path: Path) -> None:
    # MySQL does not read a DECIMAL divisor of a NULL dividend, and PostgreSQL does.
    inner = (
        f"(CASE WHEN `age` = 0 AND `age` IS NOT NULL {INT_ZERO} ELSE `age` % `age` END)"
    )
    assert _selected(tmp_path, "a = age / (age % age)").endswith(
        f"\n    CASE WHEN {inner} = 0 AND `age` IS NOT NULL {INT_ZERO}"
        " ELSE `age` DIV CAST((`age` % `age`) AS DECIMAL(65, 0)) END AS `a`\nFROM `t`"
    )


@pytest.mark.parametrize(
    ("width", "shown", "checked"),
    [("5", "5", False), ("256", "256", False), ("-3", "(-3)", False)]
    + [("257", "257", True), ("id", "`id`", True), ("id + 1", "(`id` + 1)", True)],
)
def test_lpad_fails_where_the_packet_makes_it_null(
    tmp_path: Path, width: str, shown: str, checked: bool
) -> None:
    # LPAD() is NULL past max_allowed_packet, whose least value holds 256
    # characters: only a literal width up to there needs no check.
    pad = f"LPAD(`email`, {shown}, '0')"
    if checked:
        pad = (
            f"COALESCE({pad}, CASE WHEN `email` IS NOT NULL AND {shown} IS NOT NULL "
            "THEN CAST(9223372036854775807 AS SIGNED) + CAST(6 AS SIGNED) END)"
        )
    assert (
        f"CASE WHEN CHAR_LENGTH(`email`) >= {shown} THEN `email` ELSE {pad} END AS `a`"
        in _selected(tmp_path, f'a = lpad(email, {width}, "0")')
    )


def test_a_chain_of_int_quotients_grows_by_one_guard_a_step(tmp_path: Path) -> None:
    chains = [
        _selected(tmp_path, "a = age" + " / age" * length) for length in range(1, 7)
    ]
    assert [sql.count("CASE WHEN") for sql in chains] == [1, 2, 3, 4, 5, 6]
    assert "AND (`age` DIV CAST(`age` AS DECIMAL(65, 0))) IS NOT NULL THEN" in chains[1]


@pytest.mark.parametrize("operator", ("*", "/"))
def test_a_chain_of_float_operations_grows_by_one_guard_a_step(
    operator: str, tmp_path: Path
) -> None:
    # A guard computes its operation first, where an inner operation has its own
    # guard; the operands that it repeats stand bare.
    chains = [
        _selected(tmp_path, "a = ratio" + f" {operator} ratio" * length)
        for length in range(1, 7)
    ]
    assert [sql.count("CASE WHEN") for sql in chains] == [1, 2, 3, 4, 5, 6]
    tested = "* 1e0 /" if operator == "/" else operator
    assert (
        f"END) {tested} `ratio`) = 0 AND (`ratio` {operator} `ratio`) <> 0"
        in (chains[1])
    )


@pytest.mark.parametrize(
    ("value", "guards", "bare"),
    (
        ("round({0})", 1, 4),
        ("min({0}, 2.5)", 1, 1),
        ("min({0}, ratio)", 1, 1),
        ("max(ratio, {0})", 2, 2),
        ("{0} if ratio < {0} else 1.0", 1, 1),
        ("1.0 if ratio > {0} else {0}", 2, 0),
        ("{0} if {0} is not None else 1.0", 2, 0),
        ("{0} if ratio > 1.0 else {0}", 2, 0),
    ),
)
def test_a_copy_of_a_float_operation_stands_bare_once_it_is_computed(
    value: str, guards: int, bare: int, tmp_path: Path
) -> None:
    # The copy that is computed first raises. MySQL may not compute the second value
    # of a comparison whose first is NULL, nor one that it knows is not NULL.
    selected = _selected(tmp_path, f"a = {value.format('(ratio * 0.5)')}")
    product = "`ratio` * 0.5"
    assert selected.count(f"CASE WHEN ({product}) = 0") == guards, selected
    assert selected.count(product) == 2 * guards + bare, selected


@pytest.mark.parametrize(
    "step",
    [
        "{x} / ratio",
        "{x} / ratio if ratio != 0.0 else None",
        "coalesce({x} / ratio, 1.0)",
        "-({x} / ratio)",
        "abs({x} / ratio)",
        "nullif({x} / ratio, 2.0)",
        "2.0 / coalesce({x}, 1.0)",
        "1.0 if {x} / ratio > 1.0 else 2.0",
    ],
)
def test_a_chain_of_float_quotients_grows_by_one_guard_a_step(
    tmp_path: Path, step: str
) -> None:
    # The tests of a guard read an inner quotient bare; only its last arm guards it.
    guards = []
    for length in range(1, 10):
        lets = "".join(
            f"    let r{n} = {step.format(x=f'r{n - 1}' if n > 1 else 'ratio')}\n"
            for n in range(1, length + 1)
        )
        sql = _sql(tmp_path, f"{lets}    select:\n        a = r{length}\n")
        guards.append(sql.count("+ CAST(4 AS SIGNED)"))
    assert guards == list(range(1, 10))


def test_add_months_fails_where_mysql_gives_null(tmp_path: Path) -> None:
    # MySQL gives NULL after 9999-12-31 and a date before 1000-01-01. The guard
    # reads its date once: 40 nested ones would read it 3**40 times otherwise.
    def shifted(date: str) -> str:
        last = (
            "DATE_SUB(DATE '9999-12-31', INTERVAL LEAST(GREATEST(1, 0), 108000) MONTH)"
        )
        before = (
            "DATE_SUB(DATE '0999-12-31', INTERVAL GREATEST(LEAST(1, 0), -108000) MONTH)"
        )
        return (
            f"DATE_ADD(DATE_SUB({before}, INTERVAL 9223372036854775801 + "
            f"(DATEDIFF({before}, DATE_ADD({last}, INTERVAL 9223372036854775801 + "
            f"(DATEDIFF({date}, {last}) + 6) - 9223372036854775807 DAY)) + 7) - "
            "9223372036854775807 - 1 DAY), INTERVAL 1 MONTH)"
        )

    nested = "`at`"
    for _ in range(40):
        nested = shifted(nested)
    many = "add_months(" * 40 + "at" + ", 1)" * 40
    assert (
        _selected(tmp_path, "a = add_months(at, 1)", f"b = {many}")
        == "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
        f"    {shifted('`at`')} AS `a`,\n    {nested} AS `b`\nFROM `t`"
    )


def test_mysql_expression_renderer_stays_out_of_the_public_sql_api() -> None:
    assert "render_mysql_expression" not in sql_api.__all__


def _over_columns(directory: Path, body: str, **storage: Any) -> str:
    """The project SQL of ``body`` over a Text column of ``storage``."""
    _, data = probe.temporal_case(
        directory,
        "mysql",
        "    from rows\n" + body,
        fields=(("id", "Int", False), ("code", "Text", False)),
        representations={"code": probe.text_column(**storage)},
    )
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document
    return document["sql"]


@pytest.mark.parametrize(
    ("body", "plain", "guarded"),
    [
        # An index range over a CHAR column ends at a bound without its trailing spaces.
        ('    where code < "ab "\n    select id\n', "(`s0`.`code` <", 1),
        ('    where "a" <= code <= "ab "\n    select id\n', "(`s0`.`code` BETWEEN", 1),
        # An index over a prefix of the column ends the bound earlier, at any of its spaces, and
        # an `ab c` stands there as `ab`, before `ab` and a tab.
        ('    where code < "ab c"\n    select id\n', "(`s0`.`code` <", 1),
        ('    where code >= "ab\\t"\n    select id\n', "(`s0`.`code` >=", 1),
        ('    where code < "ab"\n    select id\n', "(`s0`.`code` <", 0),
        ('    where code == "ab "\n    select id\n', "(`s0`.`code` =", 0),
        # A MIN or MAX without GROUP BY is the row that a lookup of `ab` finds.
        ('    where code == "ab "\n    select low = min(id)\n', "MIN(`t1`.`c0`)", 1),
        ("    select low = min(id)\n", "MIN(`s0`.`id`)", 0),
    ],
)
def test_a_char_column_gives_no_answer_out_of_its_index(
    body: str, plain: str, guarded: int, tmp_path: Path
) -> None:
    varchar = _over_columns(tmp_path / "varchar", body, kind="my_varchar", length=8)
    text = _over_columns(tmp_path / "text", body, kind="my_text", length=65535)
    char = _over_columns(tmp_path / "char", body, kind="my_char", length=8)
    assert text == varchar
    assert varchar.count(plain) == 1
    assert char.count(plain) == 1 - guarded
    if guarded:
        read = plain.strip("(").split(" ")[0].removeprefix("MIN(").removesuffix(")")
        cast = f"CAST({read} AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
        wrapped = f"COALESCE({read})" if "MIN" in plain else cast
        assert char == varchar.replace(plain, plain.replace(read, wrapped))
    else:
        assert char == varchar


@pytest.mark.parametrize(
    ("condition", "value"),
    [
        # `created + 0.0` of a DATETIME is 20240101000000, `flag + 0.0` of an ENUM its ordinal.
        ("created == {}", "20240101"),
        ("created in ({},)", "20240101"),
        ("not (created != {})", "20240101"),
        ("same_value(created, {})", "20240101"),
        ("same_value(coalesce(created, None), {})", "20240101"),
        ("{0} <= created <= {0}", "20240101"),
        ("flag == {}", '"0"'),
        ("flag in ({},)", '"0"'),
        ("same_value(flag, {})", '"0"'),
        ("{0} <= flag <= {0}", '"0"'),
        ("{0} <= coalesce(flag, None) <= {0}", '"0"'),
    ],
)
def test_no_sum_reads_a_column_that_can_be_a_date_or_an_enum(
    tmp_path: Path, condition: str, value: str
) -> None:
    """The value of a relation below is a number, or a text that reads as one, and says nothing
    of the column beside it, which a source without a shape leaves open."""
    run = cli_public.emit_sql(
        tmp_path,
        'source t = mysql.table("t")\n'
        "table below:\n    from t\n    select:\n        id\n        created\n        flag\n"
        f"        k = {value}\n"
        f"query q:\n    from below\n    where {condition.format('k')}\n    select id\n"
        "    order by id desc\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    (sql,) = (a["sql"] for a in run.json["artifacts"] if a["name"] == "q")
    where = sql.split("\nWHERE ")[-1].split("\nORDER BY")[0]
    assert "+" not in where and "`k`" in where
    # Nor is one looked up in an index by its bits, for it can be a Float too.
    assert not re.search(r" (=|<=>|<>|IN|BETWEEN) ", where), where


_ANY_SHAPE = """
shape Row:
    id: Int
    a: Int
    y: Float | None
    j: Any | None
source r: Row = mysql.table("r")
source u: Row = mysql.table("u")
"""


def _any_sql(directory: Path, body: str) -> str:
    """The SQL of the last relation of ``body``, over two sources with an ``Any`` column."""
    run = cli_public.emit_sql(directory, _ANY_SHAPE + body, "mysql", "--format", "json")
    assert run.code == 0, run.out
    return run.json["artifacts"][-1]["sql"]


@pytest.mark.parametrize(
    ("start", "test"),
    [
        # A value that is always None, and a column that can be a date.
        ("nullif(None, None)", "same_value({y}, {value})"),
        ("nullif(None, None)", "{y} == {value}"),
        ("nullif(None, None)", "not ({y} != {value})"),
        ("nullif(None, None)", "{y} == 0.0 and {value} == 0"),
        ("{j}", "same_value({y}, {value})"),
        ("{j}", "{y} == {value}"),
        ("{j}", "{a} == {value}"),
        ("{j}", "same_value({value}, 0)"),
        ("{j}", "0 <= {value} <= 0"),
        ("{j}", "{y} <= {value} <= {y}"),
    ],
)
def test_nested_tests_for_zero_grow_by_the_step(
    start: str, test: str, tmp_path: Path
) -> None:
    """Each `any` stands once in the SQL, for a second copy would hold every test in it again."""

    def names(prefix: str) -> dict[str, str]:
        return {name: prefix + name for name in "ayj"}

    def condition(depth: int, prefix: str) -> str:
        value = start.format(**names(prefix))
        if depth:
            inner = condition(depth - 1, f"z{depth}.")
            value = f"({value} if any({inner} for z{depth} in r) else None)"
        return test.format(value=value, **names(prefix))

    sizes = [
        len(
            _any_sql(
                tmp_path,
                f"query q:\n    from r\n    where {condition(depth, '')}\n"
                "    select id\n    order by id desc\n",
            )
        )
        for depth in (3, 5, 7)
    ]
    assert sizes[2] - sizes[1] == sizes[1] - sizes[0]


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        # The SQL reads an `Any` beside a DOUBLE as one.
        (
            "r.y == b.j",
            "((`r`.`y` >= CAST(`b`.`j` AS DOUBLE)) AND (`r`.`y` <= CAST(`b`.`j` AS DOUBLE))) "
            "AND ((`r`.`y` + 0.0) = CAST((`b`.`j` + 0.0) AS DOUBLE))",
        ),
        (
            "same_value(r.j, b.y)",
            "(CAST((`r`.`j` + 0.0) AS DOUBLE) <=> (`b`.`y` + 0.0))",
        ),
        # A JSON column equals no Int where only its sum does, so the range stays.
        (
            "r.a == b.j",
            "((`r`.`a` >= `b`.`j`) AND (`r`.`a` <= `b`.`j`)) AND ((`r`.`a` + 0.0) = "
            "(`b`.`j` + 0.0) AND COALESCE((`r`.`a` + 0.0) = (`b`.`j` + 0.0)))",
        ),
        # A DATETIME equals 20240101, and its sum is 20240101000000.
        ("r.j == b.day", "(`r`.`j` >= `b`.`day`) AND (`r`.`j` <= `b`.`day`)"),
    ],
)
def test_an_ordered_join_over_an_any_column_keeps_an_equality_for_its_hash(
    condition: str, expected: str, tmp_path: Path
) -> None:
    sql = _any_sql(
        tmp_path,
        "table b:\n    from u\n    select:\n        id\n        y\n        j\n"
        "        day = 20240101\n"
        f"query q:\n    from r\n    inner join b on {condition}\n"
        "    select first = r.id\n    order by first desc\n",
    )
    assert f" ON {expected}\nORDER BY" in sql


@pytest.mark.parametrize("order", ["", "    order by id desc\n"])
def test_an_any_that_compares_an_any_column_keeps_an_equality_for_its_hash(
    tmp_path: Path, order: str
) -> None:
    def tests(condition: str) -> str:
        body = f"query q:\n    from r\n    where any({condition} for z in u)\n    select id\n"
        return _any_sql(tmp_path, body + order).split("WHERE ", 2)[2]

    # MySQL can look the DOUBLE of the row outside up in a table that finds it by its bits.
    assert tests("z.y == r.j").startswith(
        "(`_pietto_value_1`.`y` + 0.0) = CAST((`r`.`j` + 0.0) AS DOUBLE))"
    )
    assert (" + 0.0) = (" in tests("z.j == r.a")) == bool(order)


@pytest.mark.parametrize("order", ["", "    order by id desc\n"])
@pytest.mark.parametrize(
    ("condition", "tests"),
    [
        ("{y} <= {j} <= {a}", ["CAST({j} AS DOUBLE) >= ", "{j} <= {a}"]),
        ('{y} <= {j} <= "m"', ["CAST({j} AS DOUBLE) >= ", "{j} <= 'm'"]),
        ("5 <= {j} <= {y}", ["{j} >= 5", "CAST({j} AS DOUBLE) <= "]),
        ("{y} <= {a} <= {j}", ["CAST({a} AS DOUBLE) >= ", "{a} <= {j}"]),
        (
            "{y} <= coalesce({j}, None) <= {day}",
            ["CAST(COALESCE({j}, NULL) AS DOUBLE) >= ", "COALESCE({j}, NULL) <= {day}"],
        ),
    ],
)
def test_a_range_of_a_float_and_another_type_reads_the_bare_any_column_beside_the_other(
    condition: str, tests: list[str], order: str, tmp_path: Path
) -> None:
    """The sum of a text, a date or a JSON value is another value than the one it compares."""
    stored = (
        "table b:\n    from u\n    select:\n        id\n        a\n        y\n        j\n"
        "        day = 20240101\n    order by id\n    limit 9\n"
    )
    columns = ("y", "j", "a", "day")
    for prefix, quoted, where in (
        ("", "`{}`", "    from b\n    where {}\n"),
        ("z.", "`_pietto_value_1`.`{}`", "    from r\n    where any({} for z in b)\n"),
    ):
        test = condition.format(**{name: prefix + name for name in columns})
        sql = _any_sql(
            tmp_path, f"{stored}query q:\n{where.format(test)}    select id\n{order}"
        ).rsplit("WHERE ", 1)[1]
        for part in tests:
            assert part.format(**{n: quoted.format(n) for n in columns}) in sql, sql


@pytest.mark.parametrize("source", ["r", "bare"])
def test_a_test_with_one_any_keeps_its_range(source: str, tmp_path: Path) -> None:
    """MySQL reads the range from an index, and a COALESCE of the test from none."""
    sql = _any_sql(
        tmp_path,
        'source bare = mysql.table("r")\n'
        f"query q:\n    from {source}\n"
        "    where j == (5 if any(z.a == 1 for z in u) else 0)\n"
        "    select id\n    order by id desc\n",
    )
    assert "(`j` >= (CASE " in sql and "(`j` <= (CASE " in sql
    assert "COALESCE" not in sql
