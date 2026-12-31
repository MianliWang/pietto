from __future__ import annotations

import itertools
import json
import re
import time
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
    "    doc: Json\n"
    "    first: Json | None\n"
    'source t: T = mysql.table("t")\n'
)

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


BINARY = " COLLATE utf8mb4_0900_bin"


def _apart(text: str, number: int) -> str:
    """A Text literal of a statement whose texts MySQL could take for one another."""
    document = json.dumps([text, number], ensure_ascii=False)
    # A backslash is written as no SQL mode reads it otherwise.
    quoted = (
        f"_utf8mb4 X'{document.encode().hex()}'"
        if "\\" in document
        else f"'{document}'"
    )
    return f"JSON_VALUE({quoted}, _utf8mb4'$[0]' RETURNING CHAR({len(text)}))"


# `Text(id)` beside such literals. As a JSON number, a SUM beyond 64 bits lost digits, and 000042 of a
# ZEROFILL column, which may show 255 digits, was NULL.
DIGITS = "(JSON_VALUE(JSON_QUOTE(CONCAT(`id`)), _utf8mb4'$' RETURNING CHAR(255)))"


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
    binary = " COLLATE utf8mb4_0900_bin"
    assert sql.endswith(
        f"SELECT {MYSQL_HINT}\n    {mysql_lower('`y`')}{binary} = `y`{binary} AS `same`\n"
        f"FROM `q`\nWHERE {mysql_upper('`y`')}{binary} <> `y`{binary}"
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
        (
            'lower(nullif(lower(email), "x"))',
            f"LOWER(NULLIF({mysql_lower('`email`')}, 'x' COLLATE utf8mb4_0900_bin))",
        ),
        (
            'nullif(lower("A"), upper("b"))',
            "NULLIF(LOWER('A') COLLATE utf8mb4_0900_bin, "
            "UPPER('b') COLLATE utf8mb4_0900_bin)",
        ),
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
        # So does the COLLATE by which a NULLIF compares two texts of the row.
        (
            "lower(nullif(lower(email), unit))",
            mysql_lower(
                f"NULLIF({mysql_lower('`email`')} COLLATE utf8mb4_0900_bin, "
                "`unit` COLLATE utf8mb4_0900_bin)"
            ),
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
        ('"ab"', "email", "INSTR('ab'{0}, `email`)"),
        ('"a\\\\b"', "email", "INSTR(_utf8mb4 X'615c62'{0}, `email`)"),
        (
            'concat("a", lower("B"))',
            "upper(email)",
            f"INSTR(CONCAT('a', LOWER('B')){{0}}, {mysql_upper('`email`')})",
        ),
        (
            'replace("ab", email, "x")',
            "email",
            "INSTR(REPLACE('ab', `email`, 'x'){0}, `email`)",
        ),
        (
            'nullif("ab", email)',
            "email",
            "INSTR(NULLIF('ab'{0}, `email`){0}, `email`)",
        ),
        (
            '("ab" if id > 1 else None)',
            "email",
            "INSTR((CASE WHEN (`id` > 1) THEN 'ab' ELSE NULL END){0}, `email`)",
        ),
        (
            'concat("a", Text(id))',
            "email",
            "INSTR(CONCAT('a', (CAST(`id` AS CHAR))){0}, `email`)",
        ),
        (
            '"cab"',
            '("ab" if id > 1 else email)',
            "INSTR('cab'{0}, (CASE WHEN (`id` > 1) THEN 'ab' ELSE `email` END))",
        ),
        ("email", '"ab"', "INSTR(`email`{0}, 'ab')"),
        ('concat("a", email)', "unit", "INSTR(CONCAT('a', `email`){0}, `unit`)"),
        (
            'replace(email, "a", "b")',
            "unit",
            "INSTR(REPLACE(`email`, 'a', 'b'){0}, `unit`)",
        ),
        ('"ab"', '"b"', "INSTR('ab'{0}, 'b')"),
        # A NULL has no collation until it is a text (error 1253).
        ("None", '"b"', "INSTR(CAST(NULL AS CHAR CHARACTER SET utf8mb4){0}, 'b')"),
        (
            "(None if id > 1 else None)",
            "email",
            "INSTR(CAST((CASE WHEN (`id` > 1) THEN NULL ELSE NULL END) AS CHAR CHARACTER SET "
            "utf8mb4){0}, `email`)",
        ),
        ('"1,2"', "Text(id)", "INSTR('1,2'{0}, (CAST(`id` AS CHAR)))"),
    ],
)
def test_contains_searches_by_code_points(
    value: str, searched: str, expected: str, tmp_path: Path
) -> None:
    """MySQL's INSTR compares under its first argument's collation, whatever the second's
    is, so the COLLATE stands there."""
    expected = expected.format(" COLLATE utf8mb4_0900_bin")
    assert _selected(tmp_path, f"a = contains({value}, {searched})") == (
        f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    {expected} > 0 AS `a`\nFROM `t`"
    )


@pytest.mark.parametrize(
    ("first", "second", "apart"),
    [
        ("A", "a", True),
        ("paid", "PAID", True),
        ("a", "á", True),
        ("a", "a\u0301", True),
        ("a", "a ", True),
        ("ss", "ß", True),
        ("ae", "æ", True),
        ("aa", "å", True),
        ("fi", "ﬁ", True),
        ("1", "１", True),
        ("a", "a\u200b", True),
        ("a", "a\u0001", True),
        ("😀", "😁", True),
        ("J", "i", True),
        ("v", "U", True),
        # Hungarian and Lithuanian sort some letters as two.
        ("ccs", "cscs", True),
        ("cHa", "chha", True),
        # No collation holds these equal; past the first character that is not ASCII, Han or
        # Hangul, Pietto does not know.
        ("open", "été", True),
        ("paid", "open", False),
        ("a", "ab", False),
        ("ss", "s", False),
        (" a", "a", False),
        ("a-1", "a1", False),
        ("1", "01", False),
        ("已付款", "未付款", False),
        ("한국", "한", False),
    ],
)
def test_two_texts_that_a_collation_may_hold_equal_are_written_apart(
    first: str, second: str, apart: bool, tmp_path: Path
) -> None:
    """MySQL compares two literals under the connection's collation where it asks whether
    two bounds or two expressions are one, so `'A' <= a <= 'a'` became `a = 'A'`."""
    one, two = (
        [_apart(first, 1), _apart(second, 2)]
        if apart
        else [f"'{first}'", f"'{second}'"]
    )
    assert _where(tmp_path, f'"{first}" <= email <= "{second}"') == (
        f"SELECT {MYSQL_HINT}\n    `id` AS `id`\nFROM `t`\n"
        f"WHERE `email` BETWEEN {one}{BINARY} AND {two}{BINARY}"
    )


def test_a_text_beside_a_column_stays_plain_where_no_other_is_alike(
    tmp_path: Path,
) -> None:
    """MySQL converts a plain literal to any column's character set. A text that comes from no
    column is written apart as a whole: REPLACE refuses one that is joined from both writings
    (error 1270)."""
    a, b = _apart("A", 1), _apart("a", 2)
    assert _where(
        tmp_path,
        'email == "A" and not (email != "a") and unit == "DE" and '
        'concat(unit, "-", Text(id), "x" if id > 1 else "y") == "DE-1x"',
    ).endswith(
        f"WHERE (((`email` = {a}{BINARY}) AND (NOT (`email` <> {b}{BINARY}))) "
        f"AND (`unit` = 'DE'{BINARY})) AND (CONCAT(`unit`, '-', (CONCAT(`id`)), "
        f"(CASE WHEN (`id` > 1) THEN 'x' ELSE 'y' END)) = 'DE-1x'{BINARY})"
    )
    # A grouped column is one too.
    assert "    CONCAT(ANY_VALUE(`unit`), '-', (CONCAT(COUNT(*)))) AS `v`\n" in _sql(
        tmp_path,
        '    where email == "A" or email == "a"\n    group by:\n        unit\n'
        '    select:\n        unit\n        v = concat(unit, "-", Text(count()))\n',
    )
    k, one, two = (_apart(text, n) for n, text in enumerate(("k", "1", "a"), 1))
    assert _where(
        tmp_path,
        'replace(concat("k", Text(id)), "1", "a") == email or '
        'replace(concat("k", Text(id)), "1", "A") == email',
    ).endswith(
        f"WHERE (REPLACE(CONCAT({k}, {DIGITS}), {one}, {two}){BINARY} = `email`{BINARY}) "
        f"OR (REPLACE(CONCAT({k}, {DIGITS}), {one}, {_apart('A', 4)}){BINARY} "
        f"= `email`{BINARY})"
    )


@pytest.mark.parametrize(
    ("body", "apart"),
    [
        # Two literals that no collation holds equal, and texts whose COLLATE decides.
        ('where email == "paid" or unit == "open"', False),
        ('where ("low" if id < 3 else "Low") == "LOW"', False),
        ('where concat(email, "-", Text(id)) == "a-1"', False),
        ('where Text(id) == "５" or "Abc" like "a%" or starts_with("Abc", "a")', False),
        ('order by ("low" if id < 3 else "Low"), id', False),
        # MySQL compares neither of these with the other: constants of two columns or of a
        # list, tests of two kinds, and a constant beside a label or a default.
        ('where email == "paid" and unit == "Paid"', False),
        ('where email in ("paid", "Paid") and email == "paid"', False),
        ('where email == "a" and starts_with(email, "A")', False),
        ('where email == "paid" and ("Paid" if id > 3 else "Late") == email', False),
        ('where "a" <= email and email <= "A"', False),
        ('where len(coalesce(unit, "a")) < len(coalesce(email, "A"))', False),
        # A value of another type asks for no collation.
        ('where at >= "2024-01-31" and email == "paid"', False),
        ('where at == "2024-01-31" or "2024-01-01" <= ts < "2024-01-02"', False),
        # The bounds of one range, and two tests of one form.
        ('where "a" <= email <= "A"', True),
        ('where "a" <= concat("x", Text(id)) <= "A"', True),
        ('where email == "paid" and not (email != "Paid")', True),
        ('where contains(email, "a") or contains(email, "A")', True),
        # Any two equalities of one column.
        ('where email == "paid" or "Paid" == email', True),
        ('where same_value(email, "paid") or not ("Paid" != email)', True),
        ('where email in ("paid",) or same_value("Paid", email)', True),
        ('where "paid" <= email <= "paid" or email == "Paid"', True),
        ('where len(coalesce(unit, "a")) < len(coalesce(unit, "A"))', True),
        ('order by coalesce(unit, "a"), coalesce(unit, "A"), id', True),
    ],
)
def test_only_a_statement_with_two_such_expressions_writes_its_texts_apart(
    body: str, apart: bool, tmp_path: Path
) -> None:
    """MySQL compares the values of rows under the COLLATE that stands at each comparison and
    key. Every other statement keeps its text."""
    where, order = (body, "") if body.startswith("where") else ("", body)
    sql = _sql(
        tmp_path,
        (f"    {where}\n" if where else "")
        + "    select:\n        id\n        n = Text(id)\n        email\n"
        + (f"    {order}\n" if order else ""),
    )
    assert ("JSON_VALUE" in sql) is apart, sql
    assert ("CAST(`id` AS CHAR) AS `n`" in sql) is not apart, sql


def _windows(*calls: str) -> tuple[str, ...]:
    return tuple(f"{call} window(order by id, email)" for call in calls)


@pytest.mark.parametrize(
    ("outputs", "apart"),
    [
        # Two functions of a window are two expressions.
        (_windows('lag(email, 1, "none")', 'lead(email, 1, "None")'), False),
        (_windows('lag(email, 1, "none")', 'lag(email, 1, "None")'), True),
        # Texts that are only shown, whatever they hold: MySQL compares none of them.
        (('"Paid" if id > 3 else "Late"', '"paid"'), False),
        (('"payé" if id > 3 else "été"', 'coalesce(unit, "à")'), False),
        (('coalesce(unit, "a")', 'coalesce(email, "A")'), False),
        (('coalesce(unit, "a")', 'coalesce(unit, "A")'), True),
        (('1 if email == "a" else 0', '1 if email == "A" else 0'), True),
        (('1 if email < "a" else 0', '1 if not (email >= "A") else 0'), True),
        (('1 if email < "a" else 0', '1 if email > "A" else 0'), False),
        (('1 if email < "a" else 0', '1 if email != "A" else 0'), False),
        (('"a" if id > 1 else "k"', '"A" if id > 1 else "k"'), True),
        (('"a" if id > 1 else None', '"A" if id > 1 else None'), True),
        (('"a" if id > 1 else "k"', '"A" if id > 1 else "z"'), False),
        (('"a" if id > 1 else "k"', '"A" if id > 2 else "k"'), False),
        # Of two lists of literals each place decides; one may be read in part only.
        (('replace(email, "é", "x")', 'replace(email, "open", "X")'), True),
        (('replace(email, "é", "x")', 'replace(email, "open", "y")'), False),
        (('replace(email, "été", "x")', 'replace(email, "é", "x")'), True),
        (('concat(trim(concat(email, "a")), "x")', 'trim(concat(email, "A"))'), True),
    ],
)
def test_two_texts_at_one_place_of_two_equal_expressions_are_written_apart(
    outputs: tuple[str, str], apart: bool, tmp_path: Path
) -> None:
    """MySQL took `coalesce(unit, "a")` and `coalesce(unit, "A")` for one GROUP BY key, sort key
    or window."""
    sql = _selected(tmp_path, f"p = {outputs[0]}", f"q = {outputs[1]}")
    assert ("JSON_VALUE" in sql) is apart, sql


@pytest.mark.parametrize(
    ("one", "other", "apart"),
    [
        ("(id > 1 and id < 9) and id != 5", "id > 1 and (id < 9 and id != 5)", True),
        ("not (id > 1 and unit is None)", "id <= 1 or unit is not None", True),
        ("not (not (id in (1, 2)))", "id in (1, 2)", True),
        ("+id > 1", "id > 1", True),
        ("(id > 1 and id < 9) and id != 5", "id > 1 and (id < 9 and id != 6)", False),
        ("id > 1 and id < 9", "id > 1", False),
        ("-id > 1", "id > 1", False),
        # Numbers that are written in two ways, and times, whose values are not compared here.
        ("id > 1.5", "id > 1.50", True),
        ("id > 1.5", "id > 1.6", False),
        ('at >= "2024-01-05"', 'at >= "2024-01-05 00:00:00"', True),
        ('at in ("2024-01-05",)', 'same_value(at, "2024-1-5")', True),
        ("at >= DAY", 'at >= "2024-01-05"', True),
        ("ts >= DAY", 'ts >= "2024-01-05"', True),
        ('ts >= "2024-01-05 24:00:00"', 'ts >= "2024-01-06"', True),
        ('at >= "2024-01-05"', 'at > "2024-01-05"', False),
        ('"2024-01-05" <= at <= "2024-01-05"', 'at == "2024-01-05"', True),
        # Conversions that the SQL adds or leaves out.
        ("cost > ratio", "Float(cost) > ratio", True),
        ("id > ratio", "Float(id) > ratio", True),
        ("cost > id", "Decimal(cost, 10, 2) > id", True),
        ("round(cost) > 2", "round(cost, 0) > 2", True),
        ("cost / 3 > 2", "round(cost / 3, 12) > 2", True),
        ("cost / 2 > 1", "cost / Decimal(2, 19, 0) > 1", True),
        ("at >= DAY", 'date_trunc("day", at) >= DAY', True),
        ("at >= DAY", 'at >= date_trunc("day", DAY)', True),
        # A value that can fail is written with the test that protects it.
        ("ratio / id > 2", "(ratio / id if id != 0 else None) > 2", True),
        ("cost > ratio", "Float(paid) > ratio", False),
        ("at >= DAY", 'date_trunc("month", at) >= DAY', False),
    ],
)
def test_conditions_that_mysql_makes_one_are_one(
    one: str, other: str, apart: bool, tmp_path: Path
) -> None:
    """MySQL makes one list of nested ANDs, moves a NOT into the tests behind it, leaves out a
    unary plus and compares constants by their values, so it took these two keys for one."""
    run = cli_public.emit_sql(
        tmp_path,
        f'DAY: Date = "2024-01-05"\n\n{SHAPE}table q:\n    from t\n    select:\n'
        f'        p = "A" if {one} else email\n        q = "a" if {other} else email\n',
        "mysql",
    )
    assert run.code == 0, run.err
    assert (b"JSON_VALUE" in run.out) is apart, run.out


@pytest.mark.parametrize(
    ("one", "other", "apart"),
    [
        ("place == 1", "place <= 1", True),
        ("1 == place", "not (1 < place)", True),
        ("place == 2", "place <= 2", False),
        ("id == 1", "id <= 1", False),
    ],
)
def test_the_two_tests_for_the_first_row_of_a_ranking_are_one(
    one: str, other: str, apart: bool, tmp_path: Path
) -> None:
    """The SQL writes `place == 1` as `place <= 1`."""
    run = cli_public.emit_sql(
        tmp_path,
        f"{SHAPE}query q:\n    from t\n    select id, email, place = rank() window(order by cost)\n\n"
        f'table r:\n    from q\n    select:\n        p = "A" if {one} else email\n'
        f'        q = "a" if {other} else email\n',
        "mysql",
    )
    assert run.code == 0, run.err
    assert (b"JSON_VALUE" in run.out) is apart, run.out


def test_other_conditions_stay_two_after_a_query_that_reads_their_tests(
    tmp_path: Path,
) -> None:
    """The numbers of the first two tests had the sum of those of the other two."""
    flags = "".join(f"    f{number}: Bool\n" for number in range(4))
    run = cli_public.emit_sql(
        tmp_path,
        f'shape Order:\n    name: Text\n{flags}\nsource orders: Order = mysql.table("orders")\n\n'
        "query flags:\n    from orders\n    select f0, f1, f2, f3\n\n"
        "query q:\n    from orders\n    select:\n"
        '        p = "Paid" if f0 and f3 else name\n        q = "paid" if f1 and f2 else name\n',
        "mysql",
    )
    assert run.code == 0, run.err
    assert b"THEN 'Paid'" in run.out and b"JSON_VALUE" not in run.out, run.out


STATES = """enum State:
    active
    Active

shape Item:
    id: Int
    a: Text
    state: State
    key: UUID
    data: Bytes
    doc: Json

source items: Item = mysql.table("items")
source others: Item = mysql.table("others")
source raw = mysql.table("items")

"""


def _statement(directory: Path, body: str) -> str:
    """The last statement of a file over `STATES`."""
    run = cli_public.emit_sql(directory, STATES + body, "mysql", "--format", "json")
    assert run.code == 0, run.out
    return run.json["artifacts"][-1]["sql"]


@pytest.mark.parametrize(
    ("source", "column"),
    [
        ("from items", "state"),
        ("from items", "data"),
        ("from raw", "a"),
        # The two tests stand in two relations.
        (
            'from raw\n    where a == "active"\n    select id, a\n\nquery q:\n    from r',
            "a",
        ),
        (
            'from items\n    where state == "active"\n    select id, state\n\nquery q:\n    from r',
            "state",
        ),
    ],
)
def test_a_column_that_is_no_text_by_its_type_is_compared_as_one(
    source: str, column: str, tmp_path: Path
) -> None:
    first = "" if "where" in source else f'{column} == "active" and '
    sql = _statement(
        tmp_path,
        f"query {'r' if 'query' in source else 'q'}:\n    {source}\n"
        f'    where {first}({column} == "Active" or id > 9)\n    select id\n',
    )
    for number, text in enumerate(("active", "Active"), 1):
        assert f"`{column}` = {_apart(text, number)}{BINARY}" in sql, sql


@pytest.mark.parametrize(
    "test",
    [
        'doc == "{}"',
        'doc != "{}"',
        'doc in ("{}", "[]")',
        '"a" <= doc <= "b"',
        'same_value(doc, "{}")',
        'any(o.doc == "{}" for o in others)',
    ],
)
def test_a_text_beside_a_json_value_is_refused(test: str, tmp_path: Path) -> None:
    """MySQL took the text for that of a JSON string, so no object was equal to "{}"."""
    query = f"query q:\n    from items\n    where {test}\n    select id\n"
    run = cli_public.emit_sql(tmp_path, STATES + query, "mysql")
    assert run.code == 1 and b"PIE-B1000" in run.err, run.err
    assert b"MySQL compares a Json value with a quoted text as a JSON string" in run.err


def test_two_json_values_are_compared(tmp_path: Path) -> None:
    sql = _statement(
        tmp_path,
        "query q:\n    from items\n    let o = others\n    inner join o on o.id == items.id\n"
        "    where items.doc == o.doc\n    select items.id\n",
    )
    assert "`items`.`doc` = `o`.`doc`" in sql, sql


@pytest.mark.parametrize("column", ["data"])
def test_two_texts_beside_a_column_of_another_type_are_written_apart(
    column: str, tmp_path: Path
) -> None:
    """MySQL gave 2 groups for 3, and `data = 'A'` for the range."""
    one, two = (f"{_apart(text, n)}{BINARY}" for n, text in enumerate("Aa", 1))
    ranged = _statement(
        tmp_path,
        f'query q:\n    from items\n    where "A" <= {column} <= "a"\n    select id\n',
    )
    assert f"`{column}` BETWEEN {one} AND {two}" in ranged, ranged
    for test, sign in (("==", "="), ("<", "<")):
        grouped = _statement(
            tmp_path,
            f'query q:\n    from items\n    let p = 1 if {column} {test} "A" else 0\n'
            f'    let r = 1 if {column} {test} "a" else 0\n    group by p, r\n'
            "    select p, r, n = count()\n",
        )
        keys = grouped.split("GROUP BY")[1]
        for text in (one, two):
            assert f"(`{column}` {sign} {text})" in keys, grouped


def test_a_range_is_the_two_tests_that_the_sql_writes(tmp_path: Path) -> None:
    """The SQL has a BETWEEN for a range of a Text and a test for each bound of an `Any`."""
    for column, apart in (("code", True), ("email", False)):
        sql = _selected(
            tmp_path,
            f'p = 1 if {column} >= "A" and {column} <= "z" else 0',
            f'q = 1 if "a" <= {column} <= "z" else 0',
        )
        assert ("JSON_VALUE" in sql) is apart, sql


@pytest.mark.parametrize(
    ("relation", "one", "other"),
    [
        ("raw\n    where", "a", "state"),
        ("items\n    inner join others on", "items.data", "others.data"),
    ],
)
def test_a_constant_of_a_column_is_one_of_each_that_equals_it(
    relation: str, one: str, other: str, tmp_path: Path
) -> None:
    """An equality of two columns that are texts but not by their type has no COLLATE, so MySQL puts
    one of them for the other and reads an index for one of the two texts."""
    for equal, apart in ((f"{one} == {other}", True), (f"{one} is not None", False)):
        sql = _statement(
            tmp_path,
            f'query q:\n    from {relation} {equal} and ({one} == "A" or {other} == "a")\n'
            f"    select v = {one}\n",
        )
        assert ("JSON_VALUE" in sql) is apart, sql


def test_the_literals_of_many_expressions_are_compared_with_their_neighbours_alone(
    tmp_path: Path,
) -> None:
    """Each pair of 12,000 outputs that differ in their literals was compared: 7.7 seconds."""

    def seconds(outputs: int) -> float:
        items = [f'v{n} = replace(email, "v{n}", "w{n}")' for n in range(outputs)]
        start = time.process_time()
        _selected(tmp_path, *items)
        return time.process_time() - start

    # Windows counts this clock in steps of 1/64 s, so one run can read as 0.
    assert seconds(12000) < 24 * max(1 / 64, *(seconds(1000) for _ in range(3)))


def test_a_relation_that_two_statements_read_has_the_texts_of_each(
    tmp_path: Path,
) -> None:
    """The text of a CTE is kept from one statement of a file to the next."""
    run = cli_public.emit_sql(
        tmp_path,
        SHAPE
        + "query r:\n    from t\n    select:\n        id\n"
        + '        label = "low" if id < 3 else "High"\n'
        + '\nquery plain:\n    from r\n    where label == "low"\n    select id\n'
        + '\nquery apart:\n    from r\n    where label == "low" or label == "Low"\n    select id\n'
        + '\nquery again:\n    from r\n    where label == "High"\n    select id\n',
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    plain = "CASE WHEN (`id` < 3) THEN 'low' ELSE 'High' END AS `label`"
    apart = (
        f"CASE WHEN (`id` < 3) THEN {_apart('low', 1)} ELSE {_apart('High', 2)} END "
        "AS `label`"
    )
    assert {
        artifact["name"]: (plain in artifact["sql"], apart in artifact["sql"])
        for artifact in run.json["artifacts"]
    } == {
        "r": (True, False),
        "plain": (True, False),
        "apart": (False, True),
        "again": (True, False),
    }


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("nullif(-1.5, ratio) is None", "COALESCE(NULLIF((-1.5e0), `ratio`)) IS NULL"),
        (
            "same_value(ratio, nullif(Float(1.0) + Float(0.5), ratio))",
            "(`ratio` <=> COALESCE(NULLIF((1.0e0 + 0.5e0), `ratio`)))",
        ),
        (
            'nullif(len("ab"), count) is not None',
            "COALESCE(NULLIF(CHAR_LENGTH('ab'), `count`)) IS NOT NULL",
        ),
        ("nullif(-2, cost) is None", "(COALESCE(NULLIF((-2), `cost`)) + 0.0) IS NULL"),
        # So is an `any` that reads no column of the row.
        (
            "nullif(-1.5 if any(r.id == 3 for r in t) else 2.5, ratio) is None",
            "COALESCE(NULLIF((CASE WHEN EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE "
            "`_pietto_value_1`.`id` = 3) THEN (-1.5e0) ELSE 2.5e0 END), `ratio`)) IS NULL",
        ),
        # A literal, a value of the row and a value that is no number need no COALESCE.
        ("nullif(1.5, ratio) is None", "NULLIF(1.5e0, `ratio`) IS NULL"),
        ("nullif(ratio, -1.5) is None", "NULLIF(`ratio`, (-1.5e0)) IS NULL"),
        ("nullif(-count, age) is None", "NULLIF((-`count`), `age`) IS NULL"),
        (
            'nullif(lower("A"), email) is None',
            "NULLIF(LOWER('A') COLLATE utf8mb4_0900_bin, "
            "`email` COLLATE utf8mb4_0900_bin) IS NULL",
        ),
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
ROUND_HINT = "Invalid arguments for function round: write round(value) with a Decimal or Float value, or round(value, digits) with a Decimal value and digits an Int literal from -30 to 30"
DATE_TRUNC_HINT = (
    'Invalid arguments for function date_trunc: write date_trunc("month", value)'
    ' with a Date or Timestamp value; the unit is a quoted "year", "quarter",'
    ' "month", "week" or "day", or for a Timestamp also "hour", "minute" or "second"'
)


@pytest.mark.parametrize(
    ("expression", "message"),
    [
        pytest.param(
            "round(ratio, 2)",
            f"{ROUND_HINT}; write `round(ratio * 100.0) / 100.0` (not on SQLite), or "
            "declare the field a Decimal",
            id="float-with-scale",
        ),
        pytest.param(
            "round(id)",
            ROUND_HINT + "; `id` is an Int, which has nothing to round",
            id="int",
        ),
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
        "(`ratio` >= 0.0e0) AND (`ratio` <= 0.0e0)",
        "(ratio >= 0 AND ratio <= 0)",
    ),
    "0.0 == ratio": (
        "(0.0e0 >= `ratio`) AND (0.0e0 <= `ratio`)",
        "(0 >= ratio AND 0 <= ratio)",
    ),
    "ratio == -0.0": (
        "(`ratio` >= (-0.0e0)) AND (`ratio` <= (-0.0e0))",
        "(ratio >= (-0) AND ratio <= (-0))",
    ),
    "not (ratio != 0.0)": (
        "NOT ((`ratio` < 0.0e0) OR (`ratio` > 0.0e0))",
        "(NOT (ratio < 0 OR ratio > 0))",
    ),
    "ratio in (0.0,)": (
        "(`ratio` >= 0.0e0) AND (`ratio` <= 0.0e0)",
        "(ratio >= 0 AND ratio <= 0)",
    ),
    "not (ratio not in (0.0,))": (
        "NOT ((`ratio` < 0.0e0) OR (`ratio` > 0.0e0))",
        "(NOT (ratio < 0 OR ratio > 0))",
    ),
    "same_value(ratio, 0.0)": (
        "(`ratio` >= 0.0e0) AND (`ratio` <= 0.0e0)",
        "(ratio >= 0 AND ratio <= 0)",
    ),
    "0.0 <= ratio <= 0.0": (
        "(`ratio` >= 0.0e0) AND (`ratio` <= 0.0e0)",
        "(ratio >= 0 AND ratio <= 0)",
    ),
    # A constant that MySQL computes can be zero.
    "ratio == abs(0.0)": (
        "(`ratio` >= CAST(ABS(0.0) AS DOUBLE)) AND (`ratio` <= CAST(ABS(0.0) AS DOUBLE))",
        "(ratio >= CAST(ABS(CAST(0.0 AS DECIMAL(1,1))) AS DOUBLE) AND ratio <= CAST(ABS(CAST(0.0 AS DECIMAL(1,1))) AS DOUBLE))",
    ),
    # ... or NULL, and two NULLs are the same value.
    "same_value(ratio, nullif(0.0, 0.0))": (
        "((`ratio` + 0) <=> CAST((NULLIF(0.0, 0.0) + 0) AS DOUBLE))",
        "(ratio + 0e0 <=> CAST(NULLIF(CAST(0.0 AS DECIMAL(1,1)), CAST(0.0 AS DECIMAL(1,1))) AS DOUBLE) + 0e0)",
    ),
    "same_value(ratio, coalesce(None, nullif(1.5, 1.5)))": (
        "((`ratio` + 0) <=> CAST((COALESCE(NULL, NULLIF(1.5, 1.5)) + 0) AS DOUBLE))",
        "(ratio + 0e0 <=> CAST(COALESCE(NULL, NULLIF(CAST(1.5 AS DECIMAL(2,1)), CAST(1.5 AS DECIMAL(2,1)))) AS DOUBLE) + 0e0)",
    ),
    # Two bounds that differ here can be one value to MySQL: two computed constants, or two
    # columns of a relation that it merges.
    "coalesce(0.0, 1.5) <= ratio <= abs(0.0)": (
        "(`ratio` >= COALESCE(0.0e0, 1.5e0)) AND (`ratio` <= CAST(ABS(0.0) AS DOUBLE))",
        "(ratio >= COALESCE(0, 1.5) AND ratio <= CAST(ABS(CAST(0.0 AS DECIMAL(1,1))) AS DOUBLE))",
    ),
    "0.0 <= ratio <= rate": (
        "(`ratio` >= 0.0e0) AND (`ratio` <= `rate`)",
        "(ratio >= 0 AND ratio <= rate)",
    ),
    "coalesce(ratio, 0.0) <= 0.0 <= coalesce(rate, 9.5)": (
        "(0.0e0 >= COALESCE(`ratio`, 0.0e0)) AND (0.0e0 <= COALESCE(`rate`, 9.5e0))",
        "(0 >= COALESCE(ratio, 0) AND 0 <= COALESCE(rate, 9.5))",
    ),
    # A computed value stands once.
    "0.0 <= abs(ratio) <= 0.0": (
        "ABS(`ratio`) BETWEEN 0.0e0 AND (0.0e0 + 0)",
        "(ABS(ratio) BETWEEN 0 AND 0 + 0e0)",
    ),
    # MySQL drops the constant part of an OR, and with it what hides the equality.
    "ratio == 0.0 or (rate == 0.0 and 1 == 2)": (
        "((`ratio` >= 0.0e0) AND (`ratio` <= 0.0e0)) OR "
        "(((`rate` >= 0.0e0) AND (`rate` <= 0.0e0)) AND (1 = 2))",
        "((ratio >= 0 AND ratio <= 0) OR ((rate >= 0 AND rate <= 0) AND (1 = 2)))",
    ),
    # A computed value, which an index of the expression can hold.
    "coalesce(ratio, 1.5) == 0.0": (
        "(COALESCE(`ratio`, 1.5e0) + 0) = (0.0e0 + 0)",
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
        ("0 <= ratio <= 0.0", "`ratio` BETWEEN 0 AND (0.0 + 0)"),
        ("0 <= ratio <= 5", "`ratio` BETWEEN 0 AND 5"),
        # Two dates beside a 0 are compared as dates, and a bound of no type is not that 0.
        ("0 <= ratio <= rate", "`ratio` BETWEEN 0 AND `rate`"),
        ("rate <= ratio <= 0", "`ratio` BETWEEN `rate` AND 0"),
        ("ratio == 5", "`ratio` = 5"),
        # MySQL reads a text beside a Float as a number.
        (
            'ratio == "0"',
            "(`ratio` >= '0' COLLATE utf8mb4_0900_bin) AND (`ratio` <= '0' COLLATE utf8mb4_0900_bin)",
        ),
        (
            'ratio in ("-0.0",)',
            "(`ratio` >= '-0.0' COLLATE utf8mb4_0900_bin) AND (`ratio` <= '-0.0' COLLATE utf8mb4_0900_bin)",
        ),
        (
            '"0" <= ratio <= "0"',
            "(`ratio` >= '0' COLLATE utf8mb4_0900_bin) AND (`ratio` <= '0' COLLATE utf8mb4_0900_bin)",
        ),
        # Two texts are two values to MySQL, and a date between them no date beside each.
        (
            '"0" <= ratio <= "0.0"',
            "`ratio` BETWEEN '0' COLLATE utf8mb4_0900_bin AND '0.0' COLLATE utf8mb4_0900_bin",
        ),
        ('"0" <= ratio <= 0', "`ratio` BETWEEN '0' COLLATE utf8mb4_0900_bin AND 0"),
        (
            'rate <= "0" <= ratio',
            "'0' COLLATE utf8mb4_0900_bin BETWEEN `rate` AND `ratio`",
        ),
        # A computed value of such a column has no stated type either.
        (
            "coalesce(ratio, None) == 0",
            "(COALESCE(`ratio`, NULL) >= 0) AND (COALESCE(`ratio`, NULL) <= 0)",
        ),
        (
            'coalesce(ratio, None) == "0"',
            "(COALESCE(`ratio`, NULL) >= '0' COLLATE utf8mb4_0900_bin) AND (COALESCE(`ratio`, NULL) <= '0' COLLATE utf8mb4_0900_bin)",
        ),
        (
            '"0" <= coalesce(ratio, None) <= "0"',
            "(COALESCE(`ratio`, NULL) >= '0' COLLATE utf8mb4_0900_bin) AND (COALESCE(`ratio`, NULL) <= '0' COLLATE utf8mb4_0900_bin)",
        ),
        (
            'coalesce(ratio, "1") == "0"',
            "(COALESCE(`ratio`, '1') >= '0' COLLATE utf8mb4_0900_bin) AND (COALESCE(`ratio`, '1') <= '0' COLLATE utf8mb4_0900_bin)",
        ),
        # No Float compares with these.
        ('ratio == "a"', "`ratio` = 'a' COLLATE utf8mb4_0900_bin"),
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
        ("0.0 <= ratio <= zero", "`ratio` BETWEEN 0.0 AND (`zero` + 0)"),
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


def test_a_range_skips_its_failing_upper_only_after_a_false_lower(
    tmp_path: Path,
) -> None:
    sql = _selected(
        tmp_path,
        "guarded = not (1 <= age <= 100 / age)",
        "demanded = 0 <= age <= 100 / age",
        "low_error = 100 / age <= (age if age != 0 else None) <= 1",
        "ordinary = 1 <= age <= 100",
    )
    assert sql.count(" BETWEEN ") == 1
    assert sql.count(" DIV ") == 3


@pytest.mark.parametrize(
    ("condition", "cut"),
    [
        ("100 / age <= cost <= -0.001", "-0.001"),
        ("-0.009 <= cost <= 100 / age", "-0.009"),
    ],
)
def test_a_guarded_range_preserves_the_decimal_cut_on_each_side(
    tmp_path: Path, condition: str, cut: str
) -> None:
    shape = SHAPE.replace("cost: Decimal(10, 2)", "cost: Decimal(10, 2) | None")
    run = cli_public.emit_sql(
        tmp_path,
        shape + f"query q:\n    from t\n    where {condition}\n    select id\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    (artifact,) = run.json["artifacts"]
    assert f"CAST(({cut}) AS DECIMAL(3, 3))" in artifact["sql"]


@pytest.mark.parametrize("places", [30, 31])
def test_a_range_keeps_decimal_literals_beyond_the_comparison_cast(
    tmp_path: Path, places: int
) -> None:
    cut = "-0." + "0" * (places - 1) + "1"
    sql = _selected(tmp_path, f"v = {cut} <= cost <= 100 / age")
    assert cut in sql
    if places == 30:
        assert " AS DECIMAL(30, 30))" in sql
    else:
        assert " BETWEEN " in sql


def test_a_grouped_range_guards_the_rows_of_a_sum(tmp_path: Path) -> None:
    sql = _selected(tmp_path, "v = sum(age if 1 <= age <= 100 / age else None)")
    assert " BETWEEN " not in sql
    assert "1 <= `age` AND `age` <= " in sql
    assert sql.count(" DIV ") == 1


def test_between_ir_renders_inclusive_predicate(tmp_path: Path) -> None:
    assert _where(tmp_path, "18 <= age <= 65") == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`\nFROM `t`\nWHERE `age` BETWEEN 18 AND 65"
    )


_HALF = "2024-01-31 23:59:59.5"
_SMALL = "CAST((-0.001) AS DECIMAL(3, 3))"
_HALVED = "CAST((-0.5) AS DECIMAL(1, 1))"
_DOUBLE = "CAST((-0.001e0) AS DOUBLE)"
_BINARY = " COLLATE utf8mb4_0900_bin"


def _kind(value: str) -> str:
    """The name that MySQL gives the type of a value when it runs."""
    return f"JSON_TYPE(JSON_EXTRACT(JSON_ARRAY({value}), '$[0]'))"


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
        # The zero behind a NULLIF gives it a place, which the type of its first value has not.
        (
            "whole == nullif(whole, cost)",
            "`whole` = (NULLIF(`whole`, `cost`) + 0.0)"
            " AND `whole` <= (NULLIF(`whole`, `cost`) + 0.0)"
            " AND `whole` >= (NULLIF(`whole`, `cost`) + 0.0)",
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
        # Each pair of a chain has its own type, where a Float does not keep the exact ones apart.
        (
            "cost <= age <= ratio",
            "CAST(`age` AS DOUBLE) BETWEEN CAST(`cost` AS DOUBLE) AND `ratio`",
        ),
        (
            "cost * 0.00000000001 <= age <= ratio",
            "`age` >= (`cost` * 0.00000000001) AND CAST(`age` AS DOUBLE) <= `ratio`",
        ),
        (
            "ratio <= cost * 0.00000000001 <= age",
            "CAST((`cost` * 0.00000000001) AS DOUBLE) >= `ratio`"
            " AND (`cost` * 0.00000000001) <= `age`",
        ),
        (
            "cost <= paid <= ratio",
            "`paid` >= `cost` AND CAST(`paid` AS DOUBLE) <= `ratio`",
        ),
        (
            "cost <= cost <= ratio",
            "CAST(`cost` AS DOUBLE) BETWEEN CAST(`cost` AS DOUBLE) AND `ratio`",
        ),
        (
            "count <= age <= ratio",
            "`age` >= `count` AND CAST(`age` AS DOUBLE) <= `ratio`",
        ),
        ("5 <= age <= ratio", "CAST(`age` AS DOUBLE) BETWEEN 5.0e0 AND `ratio`"),
        (
            "9007199254740993 <= age <= ratio",
            "`age` >= 9007199254740993 AND CAST(`age` AS DOUBLE) <= `ratio`",
        ),
        (
            "ratio >= age >= cost",
            "(`ratio` >= CAST(`age` AS DOUBLE)) AND (`age` >= `cost`)",
        ),
        ("ratio == age * 0.5", "`ratio` = CAST((`age` * 0.5) AS DOUBLE)"),
        ("age == Float(1.5)", "CAST(`age` AS DOUBLE) = 1.5e0"),
        # Its fraction is past the digits of a DOUBLE.
        (
            "age == 9007199254740993.5",
            "`age` = 9007199254740993.5 AND `age` <= 9007199254740993.5"
            " AND `age` >= 9007199254740993.5",
        ),
        # A BIGINT UNSIGNED column is declared as a Decimal without places, and its key rounds a value
        # that has some.
        (
            "whole == paid",
            "`whole` = `paid` AND `whole` <= `paid` AND `whole` >= `paid`",
        ),
        (
            "whole in (2.5,)",
            "`whole` IN (2.5) AND `whole` <= 2.5 AND `whole` >= 2.5",
        ),
        (
            "whole == -0.5",
            f"`whole` = {_HALVED} AND `whole` <= {_HALVED} AND `whole` >= {_HALVED}",
        ),
        ("whole in (2.5, 3)", "`whole` IN (2.5, 3)"),
        ("cost == paid", "`cost` = `paid`"),
        # A field typed Any may store any of these. A lookup in the key of the other field could find
        # no row by it, so one side alone is a column.
        (
            "code == cost",
            "`code` = (`cost` + 0) AND COALESCE(`code` = `cost`)",
        ),
        (
            "ts == code",
            "CAST(`ts` AS DATETIME(6)) = `code` AND COALESCE(`ts` = `code`)",
        ),
        (
            "code == unit",
            f"COALESCE(`code`) = `unit`{_BINARY} AND COALESCE(`code` = `unit`{_BINARY})",
        ),
        (
            "code == mark",
            "COALESCE(`code`) = COALESCE(`mark`) AND COALESCE(`code` = `mark`)",
        ),
        (
            "code in (mark)",
            "COALESCE(`code`) IN (COALESCE(`mark`)) AND COALESCE(`code` IN (`mark`))",
        ),
        (
            "coalesce(code, mark) == age",
            "COALESCE(`code`, `mark`) = (`age` + 0)"
            " AND COALESCE(COALESCE(`code`, `mark`) = `age`)",
        ),
        # MySQL finds each row of the key by a constant.
        ("code == 1.5", "`code` = 1.5 AND COALESCE(`code` = 1.5)"),
        (
            "code == coalesce(None, 0.5)",
            "`code` = COALESCE(NULL, 0.5) AND COALESCE(`code` = COALESCE(NULL, 0.5))",
        ),
        (
            f'code == "{_HALF}"',
            f"`code` = '{_HALF}'{_BINARY} AND COALESCE(`code` = '{_HALF}'{_BINARY})",
        ),
        ("code != cost", "COALESCE(`code` <> `cost`)"),
        (
            "same_value(code, age)",
            "(`code` <=> (`age` + 0) AND COALESCE(`code` <=> `age`))",
        ),
        # BETWEEN reads a JSON value as a number, and the two comparisons do not.
        ("1 <= code <= 9", "`code` >= 1 AND `code` <= 9"),
        ("age <= code <= cost", "`code` >= `age` AND `code` <= `cost`"),
        # One between two equal bounds is `=`, which a key or a hash can answer.
        (
            "age <= code <= age",
            "`code` = (`age` + 0) AND COALESCE(`code` = `age`)",
        ),
        ("1.0 <= code <= 1.0", "`code` = 1.0"),
        # Two spellings of one binary64 can be two numbers, or two scales of a product.
        ("not (1.0 <= code <= 1.00)", "NOT (`code` >= 1.0 AND `code` <= 1.00)"),
        (
            "0.1 <= code <= 0.1000000000000000000001",
            "`code` >= 0.1 AND `code` <= 0.1000000000000000000001",
        ),
        (
            "cost * 1.0 <= code <= cost * 1.00",
            "`code` >= (`cost` * 1.0) AND `code` <= (`cost` * 1.00)",
        ),
        # Of these only the digits of the type differ, and of the next two only the written ones.
        (
            "Decimal(age, 10, 2) <= code <= Decimal(age, 12, 4)",
            "`code` >= JSON_VALUE(CAST(`age` + 0.0 AS JSON), _utf8mb4'$' RETURNING "
            "DECIMAL(10, 2) ERROR ON ERROR) AND `code` <= JSON_VALUE(CAST(`age` + 0.0 "
            "AS JSON), _utf8mb4'$' RETURNING DECIMAL(12, 4) ERROR ON ERROR)",
        ),
        (
            "9007199254740992.0 <= code <= 9007199254740993.0",
            "`code` >= 9007199254740992.0 AND `code` <= 9007199254740993.0",
        ),
        ("code <= age <= 9", "`age` >= `code` AND `age` <= 9"),
        ("first <= doc <= first", "`doc` >= `first` AND `doc` <= `first`"),
        (
            "not (first <= doc <= coalesce(first, doc))",
            "NOT (`doc` >= `first` AND `doc` <= COALESCE(`first`, `doc`))",
        ),
        # MySQL cuts a bare number to the places of the column, and so this one to 0.
        ("cost > -0.001", f"`cost` > {_SMALL}"),
        ("-0.001 >= cost", f"{_SMALL} >= `cost`"),
        ("whole <= -0.001", f"`whole` <= {_SMALL}"),
        ("code < -0.001", f"`code` < {_SMALL}"),
        ("not (cost * 2 < -0.001)", f"NOT ((`cost` * 2) < {_SMALL})"),
        ("coalesce(cost > -0.001, True)", f"COALESCE((`cost` > {_SMALL}), TRUE)"),
        ("cost > +(-0.001)", "`cost` > CAST((+(-0.001)) AS DECIMAL(3, 3))"),
        # A file may declare a DECIMAL column as Int or Float, and the SUM of a BIGINT is one.
        ("age > -0.5", f"`age` > {_HALVED}"),
        ("age != -0.5", f"`age` < {_HALVED} OR `age` > {_HALVED}"),
        ("ratio > -0.001", f"`ratio` > {_DOUBLE}"),
        ("cost > -1.4 + 1.399", f"`cost` > {_SMALL}"),
        # It passes the number of an equality on to the other tests of the column.
        ("cost == -0.001", f"`cost` = {_SMALL}"),
        ("cost in (-0.001,)", f"`cost` IN ({_SMALL})"),
        (
            "-0.001 <= cost <= -0.0010",
            f"`cost` >= {_SMALL} AND `cost` <= CAST((-0.0010) AS DECIMAL(4, 4))",
        ),
        # The key of a BIGINT has no lookup by a cast to DOUBLE.
        ("ratio == -0.001", f"`ratio` <= {_DOUBLE} AND `ratio` >= {_DOUBLE}"),
        (
            "not (ratio != -0.001)",
            f"NOT (`ratio` < {_DOUBLE} OR `ratio` > {_DOUBLE})",
        ),
        ("same_value(ratio, -0.001)", f"(COALESCE(`ratio`) <=> {_DOUBLE})"),
        # Of `<=>` it passes on the value of any constant to a column.
        ("same_value(cost, -0.001)", f"(COALESCE(`cost`) <=> {_SMALL})"),
        ("same_value(cost * 2, -0.001)", f"((`cost` * 2) <=> {_SMALL})"),
        ("code < ratio", "CAST(`code` AS DOUBLE) < `ratio`"),
        # MySQL puts a constant that `ratio` equals into every test of the query.
        (
            "(1 if age == ratio else 0) == 1",
            "(CASE WHEN (CAST(`age` AS DOUBLE) = `ratio`) THEN 1 ELSE 0 END) = 1",
        ),
        # In a semijoin a Decimal is a key where it is computed in place, too.
        (
            "any(r.age * 0.5 == t.ratio for r in t)",
            "EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE "
            "CAST((`_pietto_value_1`.`age` * 0.5) AS DOUBLE) = (`t`.`ratio` + 0))",
        ),
        # NOT makes an equality of these, so `!=` is cast wherever it stands in an `any`.
        (
            "any(not (r.age * 0.5 != t.ratio) for r in t)",
            "EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE NOT "
            "(CAST((`_pietto_value_1`.`age` * 0.5) AS DOUBLE) <> (`t`.`ratio` + 0)))",
        ),
        (
            "any(r.age * 0.5 != t.ratio for r in t)",
            "EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE "
            "CAST((`_pietto_value_1`.`age` * 0.5) AS DOUBLE) <> (`t`.`ratio` + 0))",
        ),
    ],
)
def test_two_types_are_compared_where_a_key_cannot_round_them(
    condition: str, expected: str, tmp_path: Path
) -> None:
    """MySQL looks a value up in the type of the key (1.5 as 2, half a second before midnight as
    the next day) and then drops the `=`, and it joins two numbers by a hash that clamps one, so
    rows that do not match came back. The second test keeps them out and leaves the key to the
    first. Beside an Any the lookup can miss rows too."""
    assert _where(tmp_path, condition).endswith(f"\nWHERE {expected}")


@pytest.mark.parametrize(
    ("low", "column", "high"),
    [
        ("-2.5", "age", "-2.500"),
        ("2.5", "whole", "+2.50"),
        ("2.5 * sign(1)", "whole", "2.50 * sign(1)"),
    ],
)
def test_mysql_keeps_both_spellings_of_a_fractional_bound(
    tmp_path: Path, low: str, column: str, high: str
) -> None:
    """An indexed integer BETWEEN two spellings of 2.5 could find 3."""
    sql = _where(tmp_path, f"{low} <= {column} <= {high}")
    assert f"WHERE `{column}` >= " in sql and f" AND `{column}` <= " in sql
    assert "2.50" in sql


@pytest.mark.parametrize(
    ("test", "option"),
    [
        ("whole not in (-1, 2.5)", "((-1) + 0.0)"),
        # fold_constants reads an Int expression inside an IN list as one literal.
        ("whole in (0 - 1, 2.0)", "((-1) + 0.0)"),
        ("whole in (age - 5, 3)", "((`age` - 5) + 0.0)"),
        ("age in (18446744073709551615, 2.5)", "(18446744073709551615 + 0.0)"),
        ("age not in (9223372036854775808, 2.5)", "(9223372036854775808 + 0.0)"),
        ("whole in (-1, age)", "((-1) + 0.0)"),
        ("age - 5 in (whole, 3)", "(`whole` + 0.0)"),
    ],
)
def test_mysql_mixed_integer_options_keep_the_sign(
    tmp_path: Path, test: str, option: str
) -> None:
    """MySQL found the largest BIGINT UNSIGNED for -1 and the other way round."""
    assert option in _where(tmp_path, test)


@pytest.mark.parametrize(
    ("join", "value"),
    [("inner", "COALESCE(`q`.`half`)"), ("left", "(`q`.`half` + 0)")],
)
def test_a_constant_that_a_table_computes_is_compared_beside_the_key_too(
    join: str, value: str, tmp_path: Path
) -> None:
    """2.5 met the rows with 3 of a BIGINT UNSIGNED column."""
    run = _emit(
        tmp_path,
        '    select:\n        id\n        half = len("ab") + 0.5\n\n'
        "table result:\n    from q\n    let o = t\n"
        f"    {join} join o on q.half == o.whole\n"
        "    select:\n        id = q.id\n",
    )

    assert run.code == 0, run.json
    condition = run.json["artifacts"][-1]["sql"].split(" ON ")[1]
    assert condition == (
        f"{value} = `o`.`whole` AND {value} <= `o`.`whole` AND {value} >= `o`.`whole`"
    )


@pytest.mark.parametrize(
    "place",
    [
        "    where {any} or t.id == 1\n    select:\n        id\n",
        "    where not ({any} and t.id == 1)\n    select:\n        id\n",
        "    select:\n        id\n        x = {any}\n",
        "    select:\n        id\n        x = 1 if {any} else 0\n",
        "    let hit = {any}\n    select:\n        id\n    order by hit, id\n",
    ],
    ids=["or", "not and", "output", "case", "order by"],
)
@pytest.mark.parametrize(
    ("test", "first", "miss"),
    [
        ("z.code == t.id", "{z}.`code` = `t`.`id`", ""),
        ("t.id * 0.5 == z.code", "(`t`.`id` * 0.5) = {z}.`code`", ""),
        ("same_value(z.code, t.id)", "{z}.`code` <=> `t`.`id`", ""),
        ("t.id <= z.code <= t.id", "{z}.`code` = `t`.`id`", ""),
        ("t.code <= z.unit <= t.code", f"{{z}}.`unit`{_BINARY} = `t`.`code`", ""),
        ("z.ts == t.code", "{z}.`ts` = `t`.`code`", ""),
        ("z.code == t.ts", "{z}.`code` = CAST(`t`.`ts` AS DATETIME(6))", ""),
        ("z.code == t.at", "{z}.`code` = CAST(`t`.`at` AS DATE)", ""),
        ("z.unit == t.code", f"{{z}}.`unit`{_BINARY} = `t`.`code`", ""),
        # A DOUBLE or a text can equal several numbers.
        (
            "z.id == t.code",
            "{z}.`id` = (`t`.`code` + 0)",
            "(`t`.`code` + 0) + 0.1 = (`t`.`code` + 0)",
        ),
        (
            "t.code == z.cost",
            "(`t`.`code` + 0) = {z}.`cost`",
            "(`t`.`code` + 0) + 0.001 = (`t`.`code` + 0)",
        ),
        # A text in the key of a DECIMAL, or a DATE in that of an INT.
        (
            "z.code == t.unit",
            f"{{z}}.`code` = `t`.`unit`{_BINARY}",
            f"(`t`.`unit`{_BINARY} IS NOT NULL AND {_kind('`t`.`unit`' + _BINARY)} <> "
            "(SELECT {kind} FROM `t` AS {z} WHERE {z}.`code` IS NOT NULL LIMIT 1))",
        ),
        (
            "z.code == t.mark",
            "{z}.`code` = `t`.`mark`",
            f"(`t`.`mark` IS NOT NULL AND {_kind('`t`.`mark`')} <> "
            "(SELECT {kind} FROM `t` AS {z} WHERE {z}.`code` IS NOT NULL LIMIT 1))",
        ),
        # Neither side is one of the rows outside.
        ("z.code == z.id", None, ""),
    ],
)
def test_an_any_that_runs_for_each_row_looks_its_rows_up(
    test: str, first: str | None, miss: str, place: str, tmp_path: Path
) -> None:
    """MySQL hashes no rows for such a test and reads all of them where it has no lookup: 20,000
    rows against 20,000 took 30 s. Where a lookup may miss one, a second subquery reads them all."""
    sql = _sql(tmp_path, place.format(any=f"any({test} for z in t)"))
    z = "`_pietto_value_1`"
    condition = sql[sql.index(" WHERE ", sql.index("EXISTS")) + 7 :]
    if first is None:
        assert f" AND COALESCE({z}.`code` = {z}.`id`)" in condition, sql
        assert sql.count("EXISTS (") == 1, sql
        return
    wanted = f"{first.format(z=z)} AND COALESCE("
    assert condition.startswith((wanted, f"({wanted}")), sql
    assert (sql.count("EXISTS (") == 2) == bool(miss), sql
    if miss:
        misses = miss.format(z=z, kind=_kind(f"{z}.`code`"))
        assert f") OR (({misses}) AND EXISTS (SELECT 1 FROM `t` AS {z} WHERE " in sql, (
            sql
        )


def test_a_group_by_an_any_looks_its_rows_up_as_its_output_does(tmp_path: Path) -> None:
    sql = _sql(
        tmp_path,
        "    let hit = any(z.code == t.id for z in t)\n    group by hit\n"
        "    select:\n        hit\n        n = count()\n",
    )
    key = sql[sql.index("GROUP BY\n    ") + 13 :].rstrip(";\n")
    assert "`code` = `t`.`id` AND COALESCE(" in key, sql
    assert f"MIN({key}) AS `hit`" in sql, sql


@pytest.mark.parametrize("place", ["{any} or id == 1", "(1 if {any} else 0) == 1"])
def test_each_any_inside_one_that_runs_for_each_row_looks_its_rows_up(
    place: str, tmp_path: Path
) -> None:
    """MySQL runs it for each row as well, also where it would make a semijoin of it elsewhere. A
    second subquery holds no other one, so that the SQL grows by one copy with each level."""
    copies = []
    for levels in range(1, 9):
        test, outside = "", "t"
        for level in reversed(range(levels)):
            outside = f"z{level - 1}" if level else "t"
            inside = f" and {test}" if test else ""
            test = f"any(z{level}.id == {outside}.code{inside} for z{level} in t)"
        sql = _where(tmp_path, place.format(any=test))
        assert sql.count("`.`id` = (`") == levels, sql
        copies.append(sql.count("EXISTS ("))
    assert copies == [level * (level + 3) // 2 for level in range(1, 9)]
    # A lookup by a whole number misses no row. As a semijoin MySQL could look z.id up by y.code.
    sql = [
        _where(
            tmp_path,
            f"any(z.id == t.id and any(y.{test} for y in t) for z in t) or id == 1",
        )
        for test in ("code == z.id", "age == z.id")
    ]
    assert [part.count("EXISTS (") for part in sql] == [2, 2], sql
    assert "AND (EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE" in sql[0], sql[0]
    assert "`_pietto_value_1`.`code` = `_pietto_value_2`.`id` AND COALESCE(" in sql[0]
    assert [part.count(") <> 0)") for part in sql] == [1, 0], sql


@pytest.mark.parametrize(
    ("tables", "copies"),
    [
        ("table low:\n    from t\n    where id > 1\n{select}", 2),
        (
            "table low:\n    from t\n{select}        rn = rank() window(order by id)\n",
            2,
        ),
        (
            "table base:\n    from t\n    select id\n"
            "table low:\n    from t\n    inner join base on base.id == t.id\n    select:\n"
            "        id = t.id\n        code = t.code\n",
            2,
        ),
        (
            "table low:\n    from t\n    where any(y.id == t.id for y in t)\n{select}",
            3,
        ),
        (
            "table base:\n    from t\n    where id > 1\n{select}"
            "table low:\n    from t\n    where any(y.id == t.id for y in base)\n{select}",
            3,
        ),
    ],
    ids=["filtered", "stored", "joined", "tested", "tested by a table"],
)
def test_an_any_over_a_table_looks_its_rows_up(
    tables: str, copies: int, tmp_path: Path
) -> None:
    """MySQL reads one that it merges by the index of its source, and one that it stores by a key
    of its own: 20,000 rows against 20,000 took 50 s without."""
    source = tables.format(select="    select:\n        id\n        code\n") + (
        "query q:\n    from t\n    select:\n        id\n"
        "        x = 1 if any(z.id == t.code for z in low) else 0\n"
    )
    run = cli_public.emit_sql(tmp_path, SHAPE + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    assert "`id` = (`t`.`code` + 0) AND COALESCE(" in sql, sql
    assert sql.count("EXISTS (") == copies, sql


def test_the_reads_of_tables_over_one_another_do_not_multiply(tmp_path: Path) -> None:
    """MySQL reads each table again for each read of the next one, which a second subquery adds."""
    source = "table s0:\n    from t\n    where id > 1\n    select id\n" + "".join(
        f"table s{step}:\n    from t\n    where any(y.id == t.id for y in s{step - 1})\n"
        "    select id\n"
        for step in range(1, 6)
    )
    lookups = []
    for step in range(6):
        query = (
            "query q:\n    from t\n    select:\n        id\n"
            f"        x = 1 if any(z.id == t.code for z in s{step}) else 0\n"
        )
        run = cli_public.emit_sql(
            tmp_path, SHAPE + source + query, "mysql", "--format", "json"
        )
        assert run.code == 0, run.out
        lookups.append("(`t`.`code` + 0) + 0.1" in run.json["artifacts"][-1]["sql"])
    assert lookups == [True, True, True, True, False, False]


def test_the_any_of_a_table_that_another_any_reads_looks_its_rows_up(
    tmp_path: Path,
) -> None:
    """MySQL merges the table into the other one, and runs both for each row. Where it reads the table
    once, it makes a semijoin of the test."""
    source = (
        "table low:\n    from t\n    where any(y.id == t.code for y in t)\n"
        "    select id\n"
        "query q:\n    from t\n    select:\n        id\n"
        "        x = 1 if any(z.id == t.id for z in low) else 0\n"
        "query once:\n    from t\n    where any(z.id == t.id for z in low)\n    select id\n"
    )
    run = cli_public.emit_sql(tmp_path, SHAPE + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    lookup = "`.`id` = (`t`.`code` + 0) AND COALESCE("
    assert [lookup in sql[name] for name in ("low", "q", "once")] == [
        False,
        True,
        False,
    ]


_INNER_LOOKUP = "`_pietto_value_1`.`id` = (`_pietto_value_2`.`code` + 0) AND COALESCE("


@pytest.mark.parametrize(
    ("condition", "lookup", "compared"),
    [
        # MySQL makes no semijoin of an EXISTS that holds a NOT EXISTS, nor an antijoin.
        ("any(z.id == t.id and not any({inner}) for z in t)", _INNER_LOOKUP, 2),
        ("not any(z.id == t.id and not any({inner}) for z in t)", _INNER_LOOKUP, 2),
        # The test of the outer one alone reads an Any.
        (
            "any(z.id == t.code and not any(y.id == z.id for y in t) for z in t)",
            "`_pietto_value_2`.`id` = (`t`.`code` + 0) AND COALESCE(",
            1,
        ),
        # It makes an antijoin of the outer one, and reads no two tables in it by a hash.
        ("not any(z.id == t.id and any({inner}) for z in t)", _INNER_LOOKUP, 0),
        ("any(z.id == t.id and any({inner}) for z in t)", None, 0),
        ("not any(z.id == t.code for z in t)", None, 0),
        ("any(z.id == t.id and not any(y.id == z.id for y in t) for z in t)", None, 0),
    ],
)
def test_an_any_that_mysql_makes_no_semijoin_of_looks_its_rows_up(
    condition: str, lookup: str | None, compared: int, tmp_path: Path
) -> None:
    """MySQL runs such an `any` again for each row in a plain `where` too: 20,000 rows took over 60 s
    without a lookup, and 0.1 s with one."""
    sql = _where(tmp_path, condition.format(inner="y.id == z.code for y in t"))
    if lookup is None:
        assert " + 0.1 = (" not in sql and "<> 0" not in sql, sql
    else:
        assert lookup in sql, sql
        assert sql.count("<> 0)") + sql.count(") OR (") >= compared, sql


@pytest.mark.parametrize(
    ("tested", "test", "lookups"),
    [
        ("where not any(y.id == t.code for y in t)", "any", 2),
        ("where not any(y.id == t.code for y in t)", "not any", 2),
        # A `not any` reads the two tables of this one for each row, and hashes neither.
        ("inner join p on p.id == t.id", "not any", 1),
        ("inner join p on p.id == t.id", "any", 0),
    ],
)
def test_an_any_over_a_table_that_mysql_merges_into_it_looks_its_rows_up(
    tested: str, test: str, lookups: int, tmp_path: Path
) -> None:
    source = (
        f"table open:\n    from t\n    {tested}\n    select:\n        id = t.id\n"
        "        code = t.code\n"
        f"query q:\n    from t\n    where {test}(z.id == t.code for z in open)\n    select id\n"
    )
    head = SHAPE + 'source p: T = mysql.table("p")\n'
    run = cli_public.emit_sql(tmp_path, head + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count("`.`id` = (`t`.`code` + 0) AND COALESCE(") == lookups, sql


_JOINED = "table act:\n    from t\n    inner join p on {on}\n    select:\n        id = t.id\n        code = t.code\n        other = p.id\n"
_BY_ANY = "p.id == t.code"


@pytest.mark.parametrize(
    ("on", "query", "stored"),
    [
        (_BY_ANY, "    left join act on act.id == t.id\n", True),
        (_BY_ANY, "    inner join act on act.id == t.id\n", True),
        (_BY_ANY, "    where not any(z.id == t.id for z in act)\n", True),
        (_BY_ANY, "    where any(z.id == t.id for z in act) or id == 1\n", True),
        # MySQL finds the row of p first, and that of t by the index of the Any.
        (_BY_ANY, "    left join act on act.other == t.id\n", False),
        # No other table stands beside it.
        (_BY_ANY, "", False),
        # A table of two that no index finds a row of.
        ("p.id == t.id", "    left join act on act.id == t.code\n", True),
        ("p.id == t.id", "    left join act on act.code == t.id\n", False),
        ("p.id == t.id", "    left join act on act.id == t.id\n", False),
        ("p.code == t.mark", "    inner join act on act.id == t.id\n", True),
    ],
)
def test_mysql_stores_a_join_by_an_any_that_no_index_serves(
    on: str, query: str, stored: bool, tmp_path: Path
) -> None:
    """Merged into the reader, MySQL would read all of p for each row: 20,000 rows took over 57 s."""
    head = SHAPE + 'source p: T = mysql.table("p")\n'
    source = _JOINED.format(on=on)
    source += (
        "query q:\n    from t\n" + query + "    select id = t.id\n"
        if query
        else "query q:\n    from act\n    where id == 5\n    select id\n"
    )
    run = cli_public.emit_sql(tmp_path, head + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    assert ("LIMIT 18446744073709551615" in sql) == stored, sql
    # MySQL hashes the rows that it stores, so it can make an antijoin.
    assert ("WHERE NOT EXISTS (" in sql) == ("not any" in query), sql


def test_a_not_any_over_a_join_that_mysql_stores_has_its_hash(tmp_path: Path) -> None:
    """It has one table then, which MySQL reads once: by lookups it would search the stored rows, and
    those of a Float by no key."""
    source = (
        _JOINED.format(on=_BY_ANY)
        + "query q:\n    from t\n    where not any(z.id == t.code for z in act)\n    select id\n"
    )
    head = SHAPE + 'source p: T = mysql.table("p")\n'
    run = cli_public.emit_sql(tmp_path, head + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    assert (
        "LIMIT 18446744073709551615" in sql
        and " + 0.1 = (" not in sql
        and "<> 0" not in sql
    ), sql


_LOW = "table low:\n    from t\n    where {}\n    select:\n        id\n        code\n"


@pytest.mark.parametrize(
    ("lower", "output", "on", "stored"),
    [
        ("", "next = t.id + 1", _BY_ANY, False),
        ("", "next = p.id", f"{_BY_ANY} and t.id * p.age > 5", False),
        # In a table that MySQL merges into this one, or in the test of an any(...) of either.
        ("age * 1000 > 5", "next = p.id", _BY_ANY, False),
        ("10 / id > 0", "next = p.id", _BY_ANY, False),
        ("abs(age) > 0", "next = p.id", _BY_ANY, False),
        ("matches(email, unit)", "next = p.id", _BY_ANY, False),
        ("date_trunc('week', at) == at", "next = p.id", _BY_ANY, False),
        (
            "any(y.id == t.id and y.age * 1000 > 5 for y in p)",
            "next = p.id",
            _BY_ANY,
            False,
        ),
        ("", "next = 1 if any(y.id == p.id - 1 for y in p) else 0", _BY_ANY, False),
        # No row fails these.
        ("age > 0", "next = 1 if t.id == 3 else p.id", _BY_ANY, True),
        ("any(y.id == t.id for y in p)", "next = coalesce(p.id, 7)", _BY_ANY, True),
    ],
)
def test_mysql_stores_no_join_that_can_fail_for_a_row_that_none_reads(
    lower: str, output: str, on: str, stored: bool, tmp_path: Path
) -> None:
    """The largest whole number plus 1 is error 1690, also in a row without a partner."""
    source = _JOINED.format(on=on) + f"        {output}\n"
    if lower:
        source = _LOW.format(lower) + re.sub(r"\bt\b", "low", source)
    head = SHAPE + 'source p: T = mysql.table("p")\n'

    def is_stored(reader: str) -> bool:
        text = head + source + "query q:\n" + reader + "    select id = t.id\n"
        run = cli_public.emit_sql(tmp_path, text, "mysql", "--format", "json")
        assert run.code == 0, run.out
        return "LIMIT 18446744073709551615" in run.json["artifacts"][-1]["sql"]

    joined = "    from t\n    left join act on act.id == t.id\n"
    assert is_stored(joined + "    where t.age > -5\n") == stored
    # As the first table too.
    first = "    from act\n    inner join t on act.id == t.id\n"
    assert is_stored(first) == stored
    # MySQL may run a test of the query for other rows, once the table is stored.
    assert not is_stored(joined + "    where t.age * 1000 > 5\n")


def test_an_any_with_tests_beside_or_stays_a_semijoin_in_one_that_runs_again(
    tmp_path: Path,
) -> None:
    """In a subquery of its own MySQL reads the whole table for them: 20,000 rows took over 8 s and
    not 0.3."""
    test = (
        "any(z.id == t.id and any(y.id == z.code or y.age == 3 for y in t) for z in t)"
    )
    sql = _selected(tmp_path, f"x = 1 if {test} else 0")
    assert "<> 0" not in sql and " + 0.1 = (" not in sql, sql
    assert _OWN_KEY.format("`_pietto_value_1`.`id`", "`_pietto_value_2`.`code`") in sql


_OWN_KEY = (
    "{0} >= ({1} + 0) - LEAST(ABS({1} + 0e0), 1e65) * 1e-15"
    " AND {0} <= ({1} + 0) + LEAST(ABS({1} + 0e0), 1e65) * 1e-15"
)


@pytest.mark.parametrize(
    ("test", "own"),
    [
        ("z.id == t.code", _OWN_KEY),
        ("z.cost <= t.code <= z.cost", _OWN_KEY),
        ("z.at == t.code", "{0} = COALESCE({1})"),
        ("t.code == z.seen", "{0} = COALESCE({1})"),
        ("same_value(z.id, t.code)", f"({_OWN_KEY} OR {{0}} <=> ({{1}} + 0))"),
        ("same_value(t.code, z.at)", "{0} <=> COALESCE({1})"),
        ("not (z.id != t.code)", _OWN_KEY),
        ("z.code == t.mark", None),
    ],
)
def test_a_test_of_an_any_beside_or_serves_the_index_of_the_other_field(
    test: str, own: str | None, tmp_path: Path
) -> None:
    """MySQL hashes no rows for a test beside `or`: 20,000 rows took 10 to 32 s by the key of the
    `Any` alone. Several whole numbers can equal one DOUBLE, so they lie between two bounds, whose
    margin is a DOUBLE: ABS of the least BIGINT is error 1690."""
    match = re.search(r"z\.(\w+)", test)
    assert match is not None
    column = f"`_pietto_value_1`.`{match[1]}`"
    wanted = own and f" AND {own.format(column, '`t`.`code`')} AND COALESCE("
    for condition in (
        "any({} or z.age == 3 for z in t)",
        "not any({} or z.age == 3 for z in t)",
    ):
        sql = _where(tmp_path, condition.format(test))
        assert (wanted in sql) if wanted else ("1e-15" not in sql), sql
    # Alone it has a hash, and in an output no index serves it.
    alone = _where(tmp_path, f"any({test} for z in t)")
    assert "1e-15" not in alone and "= COALESCE(`t`.`code`)" not in alone.replace(
        "COALESCE(`_pietto_value_1`.`code`) = COALESCE(`t`.`mark`)", ""
    ), alone
    assert "1e-15" not in _selected(tmp_path, "x = id == code or age == 3")


@pytest.mark.parametrize(
    ("key", "found", "miss"),
    [
        (
            "code",
            "`t`.`mark` = `__pietto_later`.`code`",
            "((`t`.`mark` + 0) = 0 AND (SELECT {kind} FROM `s` AS `__pietto_later` "
            "WHERE `__pietto_later`.`code` IS NOT NULL LIMIT 1) = JSON_TYPE('0.0'))",
        ),
        (
            "id",
            "(`t`.`mark` + 0) = `__pietto_later`.`id`",
            "(`t`.`mark` + 0) + 0.1 = (`t`.`mark` + 0)",
        ),
    ],
)
def test_the_search_of_an_asof_join_by_an_any_uses_the_index(
    key: str, found: str, miss: str, tmp_path: Path
) -> None:
    """It reads the key backwards, in which a DOUBLE has two zeros."""
    source = (
        f"shape S:\n    id: Int\n    code: Any\n    ts: Timestamp\n    s_key = unique({key}, ts)\n"
        'source s: S = mysql.table("s")\n'
        f"query q:\n    from t\n    asof left join s on t.mark == s.{key} and s.ts <= t.ts\n"
        "    select:\n        id = t.id\n        found = s.id\n"
    )
    run = cli_public.emit_sql(tmp_path, SHAPE + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    search = "(SELECT `__pietto_later`.`ts` FROM `s` AS `__pietto_later` WHERE "
    missed, _, lookup = sql.partition(" ELSE ")
    assert "CASE WHEN " in missed and search in missed, sql
    assert miss.format(kind=_kind("`__pietto_later`.`code`")) in missed, sql
    assert lookup.startswith(f"{search}({found} AND (("), sql


@pytest.mark.parametrize(
    "condition",
    [
        "any(z.code == t.id for z in t)",
        "not any(z.code == t.id for z in t)",
        "not (id == 1 or any(z.code == t.id for z in t))",
        "id == 1 and any(z.code == t.id for z in t)",
    ],
)
def test_an_any_that_mysql_joins_is_beside_no_column(
    condition: str, tmp_path: Path
) -> None:
    """A lookup in the key of the other field by an `Any` misses rows."""
    sql = _where(tmp_path, condition)
    assert "`_pietto_value_1`.`code` = (`t`.`id` + 0) AND COALESCE(" in sql, sql


_ANY_OF_LOW = "`t`.`code` = (`low`.`v` + 0)"


@pytest.mark.parametrize(
    ("table", "condition", "expected"),
    [
        # Its CASE reads no field but in a test for None, and MySQL stores the rows.
        (
            "id\n        v = 0.00 if deleted_at is None else 1.50\n"
            "        rn = rank() window(order by id)",
            "low.v > -0.001",
            f"`low`.`v` > {_SMALL}",
        ),
        (
            "id\n        v = 0.00\n    order by id\n    limit 9",
            "low.v > near.v",
            "`low`.`v` > COALESCE(`near`.`v`)",
        ),
        # A DECIMAL to MySQL.
        (
            "id\n        v = sum(age) window(partition by unit order by id)",
            "low.v > near.v and low.v <= -0.5",
            f"(`low`.`v` > COALESCE(`near`.`v`)) AND (`low`.`v` <= {_HALVED})",
        ),
        # A lookup by a number of one value misses the DATE of a column of any type.
        (
            "id\n        v = 20240101",
            "t.code == low.v",
            "`t`.`code` <= `low`.`v` AND `t`.`code` >= `low`.`v`"
            " AND COALESCE(`t`.`code` = `low`.`v`)",
        ),
        (
            "id\n        v = 20240101",
            "same_value(t.code, low.v)",
            "(COALESCE(`t`.`code` <=> `low`.`v`))",
        ),
        # One that has two values, or whose table MySQL stores, needs an equality that it can hash.
        (
            "id\n        v = 5 if deleted_at is None else 7",
            "t.code == low.v",
            f"{_ANY_OF_LOW} AND COALESCE(`t`.`code` = `low`.`v`)",
        ),
        (
            "id\n        v = 5\n        rn = rank() window(order by id)",
            "t.code == low.v",
            f"{_ANY_OF_LOW} AND COALESCE(`t`.`code` = `low`.`v`)",
        ),
        (
            "id\n        v = 5 if deleted_at is None else 7",
            "same_value(t.code, low.v)",
            "(`t`.`code` <=> (`low`.`v` + 0) AND COALESCE(`t`.`code` <=> `low`.`v`))",
        ),
        (
            "id\n        v = Float(0.5) if deleted_at is None else Float(3.0)",
            "t.ratio == low.v",
            "`t`.`ratio` <= COALESCE(`low`.`v`) AND `t`.`ratio` >= COALESCE(`low`.`v`)"
            " AND (`t`.`ratio` + 0) = COALESCE(`low`.`v`)",
        ),
        (
            "id\n        v = Float(0.5) if deleted_at is None else Float(3.0)",
            "not (t.ratio != low.v)",
            "NOT (`t`.`ratio` < COALESCE(`low`.`v`) OR `t`.`ratio` > COALESCE(`low`.`v`)"
            " OR (`t`.`ratio` + 0) <> COALESCE(`low`.`v`))",
        ),
        # Nor is a time that MySQL computes once a constant for the key.
        (
            "id\n        v = 1",
            "t.code == now()",
            "`t`.`code` = CAST(UTC_TIMESTAMP(6) AS DATETIME(6))"
            " AND COALESCE(`t`.`code` = UTC_TIMESTAMP(6))",
        ),
        (
            "id\n        v = 1",
            't.code == concat("5", "")',
            "COALESCE(`t`.`code`) = CONCAT('5', '') COLLATE utf8mb4_0900_bin"
            " AND COALESCE(`t`.`code` = CONCAT('5', '') COLLATE utf8mb4_0900_bin)",
        ),
    ],
    ids=[
        "case",
        "one value",
        "sum",
        "number",
        "same number",
        "two numbers",
        "stored number",
        "same of two",
        "two floats",
        "not two floats",
        "now",
        "text",
    ],
)
def test_a_column_that_mysql_may_store_is_beside_no_bare_constant(
    table: str, condition: str, expected: str, tmp_path: Path
) -> None:
    source = (
        f"table low:\n    from t\n    select:\n        {table}\n"
        "table near:\n    from t\n    select:\n        id\n        v = -0.001\n"
        "query q:\n    from t\n    inner join low on t.id == low.id\n"
        f"    inner join near on t.id == near.id\n    where {condition}\n    select id = t.id\n"
    )
    run = cli_public.emit_sql(tmp_path, SHAPE + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.endswith(f"\nWHERE {expected}"), sql


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        (
            "t.code == o.age",
            "`t`.`code` <= COALESCE(`o`.`age`) AND `t`.`code` >= COALESCE(`o`.`age`)"
            " AND (`t`.`code` + 0) = (`o`.`age` + 0) AND COALESCE(`t`.`code` = `o`.`age`)",
        ),
        # No zero is one of these.
        (
            "t.code == o.ts",
            "`t`.`code` = CAST(`o`.`ts` AS DATETIME(6)) AND COALESCE(`t`.`code` = `o`.`ts`)",
        ),
    ],
)
def test_an_any_of_a_statement_with_an_order_is_looked_up_by_no_number(
    condition: str, expected: str, tmp_path: Path
) -> None:
    """Where MySQL reads the key backwards, it finds one of the two zeros of a DOUBLE."""
    source = (
        'source o: T = mysql.table("o")\n'
        f"query q:\n    from t\n    inner join o on {condition}\n    select id = t.id\n"
    )
    sql = []
    for tail in ("", "    order by t.id\n"):
        run = cli_public.emit_sql(
            tmp_path, SHAPE + source + tail, "mysql", "--format", "json"
        )
        assert run.code == 0, run.out
        sql.append(run.json["artifacts"][-1]["sql"])
    assert f" ON {expected}\n" in sql[1], sql[1]
    assert "<=" not in sql[0], sql[0]


@pytest.mark.parametrize(
    ("condition", "same"),
    [
        ("not (t.code != o.age)", "t.code == o.age"),
        ("not (o.at != t.code)", "o.at == t.code"),
        (
            "not (o.mark != t.unit or t.id != o.id)",
            "o.mark == t.unit and not (t.id != o.id)",
        ),
        ("not (o.mark != t.unit and not (o.id == 3))", "o.mark == t.unit or o.id == 3"),
        # Two of any type, which the forms of `==` cannot compare where one is an ENUM, and types of
        # which MySQL hashes a `!=` under NOT.
        ("not (o.mark != t.code)", None),
        ("not (o.ratio != t.code)", None),
        ("not (o.id != t.id)", None),
    ],
)
@pytest.mark.parametrize("tail", ["", "    order by id\n"])
def test_an_any_that_is_not_unequal_is_equal(
    condition: str, same: str | None, tail: str, tmp_path: Path
) -> None:
    """By a `!=` of an Any MySQL finds no row and hashes none: 20,000 rows took 8 to over 20 s."""

    def written(test: str) -> str:
        source = (
            f"query q:\n    from t\n    where any({test} for o in t)\n    select id\n"
        )
        run = cli_public.emit_sql(
            tmp_path, SHAPE + source + tail, "mysql", "--format", "json"
        )
        assert run.code == 0, run.out
        return run.json["artifacts"][-1]["sql"]

    sql = written(condition)
    if same is None:
        assert "WHERE NOT (" in sql, sql
    else:
        assert sql == written(same)


def test_a_same_value_beside_or_in_an_order_serves_both_indexes(tmp_path: Path) -> None:
    """MySQL can read either table first: by the key of the number alone 20,000 rows took over 4 s."""
    source = (
        'source o: T = mysql.table("o")\n'
        "query q:\n    from t\n    inner join o on same_value(o.whole, t.code) or o.id == t.id\n"
        "    select id = t.id\n    order by t.id\n"
    )
    run = cli_public.emit_sql(tmp_path, SHAPE + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    own = f"({_OWN_KEY} OR {{0}} <=> ({{1}} + 0))".format("`o`.`whole`", "`t`.`code`")
    value = "COALESCE(`o`.`whole`)"
    bounds = (
        f"`t`.`code` <= {value} AND `t`.`code` >= {value} OR `t`.`code` <=> {value}"
    )
    assert (
        f" ON (({bounds}) AND (`o`.`whole` + 0) <=> (`t`.`code` + 0) AND {own} AND "
        in sql
    ), sql


def test_a_test_beside_an_outer_join_is_null_without_the_row(tmp_path: Path) -> None:
    """MySQL makes an inner JOIN of it only where it sees that, which a COALESCE hides."""
    source = (
        "table near:\n    from t\n    select:\n        id\n        v = -0.001\n"
        "query q:\n    from t\n    left join near on t.id == near.id\n"
        "    where t.cost > near.v and t.code == near.id\n    select id = t.id\n"
    )
    run = cli_public.emit_sql(tmp_path, SHAPE + source, "mysql", "--format", "json")
    assert run.code == 0, run.out
    where = run.json["artifacts"][-1]["sql"].partition("\nWHERE ")[2]
    assert "`t`.`cost` > (`near`.`v` + 0)" in where, where
    assert "((`t`.`code` = `near`.`id`) + 0)" in where, where
    assert "COALESCE(`near`.`v`)" not in where, where


_ONE_VALUE = (
    "table low:\n    from {source}\n    select:\n        id\n        cost\n"
    "        v = -0.001\n        one = 1.0 * 1\n"
)


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("{t}.cost > low.v", "{cost} > COALESCE({v})"),
        ("low.v >= {t}.cost", "COALESCE({v}) >= {cost}"),
        ("{t}.cost == low.v", None),
        ("same_value({t}.cost, low.v)", None),
        ("same_value({t}.cost, -0.01)", "COALESCE({cost}) <=> {near}"),
        ("same_value({t}.cost, 0.01)", "{cost} <=> {cent}"),
        # A value that a row has of its own is no such column, and a computed number has its digits. A
        # project hides both from an index, as the range stands beside the equality of the JOIN.
        ("{t}.cost > low.cost", "{ranged} > {other}"),
        ("{t}.cost * 2 > low.v", ") > COALESCE({v})"),
        # Beside a Float the two exact values of a chain have a test of their own.
        (
            "low.v <= {t}.cost * 1000000 <= Float({t}.id)",
            ") >= COALESCE({v})",
        ),
        (
            "Float({t}.id) <= {t}.cost * 1000000 <= low.v",
            ") <= COALESCE({v})",
        ),
        ("{t}.cost > -low.v", "{ranged} > (-{v})"),
    ],
)
@pytest.mark.parametrize("single", [True, False], ids=["single file", "project"])
def test_a_column_of_one_value_beside_a_decimal_keeps_its_digits(
    condition: str, expected: str | None, single: bool, tmp_path: Path
) -> None:
    """MySQL reads such a column as the number itself, which it cuts to the places of the other: a
    row with 0 is then above no -0.001."""
    source = "t" if single else "rows"
    test = condition.format(t=source)
    table = _ONE_VALUE.format(source=source)
    body = f"    from {source}\n    inner join low on {source}.id == low.id\n    where {test}\n    select id = {source}.id\n"
    if single:
        run = cli_public.emit_sql(
            tmp_path, f"{SHAPE}{table}query q:\n{body}", "mysql", "--format", "json"
        )
        assert run.code == 0, run.out
        sql = run.json["artifacts"][-1]["sql"]
        names = {
            **{"cost": "`t`.`cost`", "v": "`low`.`v`", "other": "`low`.`cost`"},
            **{"near": "CAST((-0.01) AS DECIMAL(2, 2))", "cent": "0.01"},
            "ranged": "`t`.`cost`",
        }
    else:
        fields = (("id", "Int", False), ("cost", "Decimal(9, 2)", True))
        _, data = probe.temporal_case(
            tmp_path, "mysql", body, entry=f"{table}query result:", fields=fields
        )
        document = emission_public.decode_public(data)
        assert document["status"] == "VERIFIED", document["blockers"]
        sql = document["sql"]
        cent = "CAST(0.01 AS DECIMAL(2,2))"
        names = {
            **{"cost": "`t0`.`c1`", "v": "`t0`.`c4`", "near": f"(-{cent})"},
            **{"ranged": "COALESCE(`t0`.`c1`)", "other": "COALESCE(`t0`.`c3`)"},
            "cent": cent,
        }
    if expected is None:
        # A project compares an equality of two digits in one type.
        assert ("COALESCE(`low`.`v`)" in sql) == single
    else:
        assert expected.format(**names) in sql, sql


def test_a_project_keeps_the_digits_of_one_value_beside_a_stored_one(
    tmp_path: Path,
) -> None:
    """MySQL stores the limited rows, whose 0.00 is a column of a DECIMAL then."""
    entry = (
        "table zero:\n    from rows\n    select:\n        id\n        z = 0.00\n"
        "    order by id\n    limit 9\n"
        "table low:\n    from rows\n    select:\n        id\n        v = -0.001\n"
        "query result:"
    )
    body = (
        "    from zero\n    inner join low on zero.id == low.id\n"
        "    where low.v < zero.z\n    select id = zero.id\n"
    )
    _, data = probe.temporal_case(tmp_path, "mysql", body, entry=entry)
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count("COALESCE(") == 1, document["sql"]


def test_a_float_of_one_value_beside_a_column_keeps_its_digits(tmp_path: Path) -> None:
    """The column that a file declares as Float may be a DECIMAL."""
    table = "table low:\n    from t\n    select:\n        id\n        v = Float(-0.001)\n        half = 0.5\n"
    tests = "t.ratio > low.v and t.ratio == low.v and t.cost > low.half"
    body = f"    from t\n    inner join low on t.id == low.id\n    where {tests}\n    select id = t.id\n"
    run = cli_public.emit_sql(
        tmp_path, f"{SHAPE}{table}query q:\n{body}", "mysql", "--format", "json"
    )
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    assert "`t`.`ratio` > COALESCE(`low`.`v`)" in sql, sql
    bounds = "`t`.`ratio` <= COALESCE(`low`.`v`) AND `t`.`ratio` >= COALESCE(`low`.`v`)"
    assert bounds in sql, sql
    # MySQL does not cut this one.
    assert "`t`.`cost` > `low`.`half`" in sql, sql


def test_a_number_near_zero_with_more_places_than_mysql_holds_is_refused(
    tmp_path: Path,
) -> None:
    """MySQL would read it as 0, and no CAST names 31 places."""
    run = _emit(tmp_path, f"    where cost > -0.{'0' * 30}1\n    select:\n        id\n")
    (refusal,) = run.json["diagnostics"]
    assert refusal["code"] == "PIE-B1000"
    assert (
        "MySQL holds at most 30 decimal places: a number of this comparison has 31"
        in refusal["message"]
    )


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
        ("age < 10000000000000000.0", "`age` < 10000000000000000.0"),
        ("ratio > -1", "`ratio` > (-1.0e0)"),
        ("nullif(ratio, 0.1) > ratio", "NULLIF(`ratio`, 0.1e0) > `ratio`"),
        ("nullif(age * 0.5, 0.00001) > age", "NULLIF((`age` * 0.5), 0.00001) > `age`"),
        # No type of `code` rounds these.
        ("code == -1", "`code` = (-1)"),
        ('code == "paid"', f"`code` = 'paid'{_BINARY}"),
        ('code == "2024-01-31"', f"`code` = '2024-01-31'{_BINARY}"),
        # A bare number is right in a longer list and between two bounds, and so is one that is not
        # cut to 0.
        ("age > -1.001", "`age` > (-1.001)"),
        ("cost > -1.001", "`cost` > (-1.001)"),
        ("cost > 0.001", "`cost` > 0.001"),
        ("cost in (-0.001, 2)", "`cost` IN ((-0.001), 2)"),
        ("-0.001 <= cost <= 2", "`cost` BETWEEN (-0.001) AND 2"),
        ("ratio > -1.001", "`ratio` > (-1.001e0)"),
        ("code < cost", "`code` < `cost`"),
        # MySQL reads a key for a test under AND, OR and NOT only.
        (
            "(1 if age == cost else 0) == 1",
            "(CASE WHEN (`age` = `cost`) THEN 1 ELSE 0 END) = 1",
        ),
        ("coalesce(at != ts, False)", "COALESCE((`at` <> `ts`), FALSE)"),
        ("(code == cost) == (age > 1)", "(`code` = `cost`) = (`age` > 1)"),
        ("coalesce(age > 1.5, False)", "COALESCE((`age` > 1.5), FALSE)"),
        # A semijoin stores its rows by no range and by no constant.
        *(
            (
                f"any({test} for r in t)",
                f"EXISTS (SELECT 1 FROM `t` AS `_pietto_value_1` WHERE {sql})",
            )
            for test, sql in (
                (
                    "r.age * 0.5 <= t.age",
                    "(`_pietto_value_1`.`age` * 0.5) <= `t`.`age`",
                ),
                (
                    "r.id == t.id and r.ratio == 0.5 + 0.5",
                    "(`_pietto_value_1`.`id` = `t`.`id`)"
                    " AND (`_pietto_value_1`.`ratio` = 1.0e0)",
                ),
            )
        ),
    ],
)
def test_a_pair_that_no_key_rounds_keeps_its_one_test(
    condition: str, expected: str, tmp_path: Path
) -> None:
    assert _where(tmp_path, condition).endswith(f"\nWHERE {expected}")


@pytest.mark.parametrize(
    ("test", "expected"),
    [
        ("age == 0.5", "`age` = CAST(0.5 AS DECIMAL(1, 1))"),
        ("age != -0.5", "`age` <> CAST((-0.5) AS DECIMAL(1, 1))"),
        ("cost >= 0.015", "`cost` >= CAST(0.015 AS DECIMAL(3, 3))"),
        ("cost in (0.015,)", "`cost` IN (CAST(0.015 AS DECIMAL(3, 3)))"),
        ("age == Float(0.5)", "CAST(`age` AS DOUBLE) = 0.5e0"),
    ],
)
def test_a_compared_comparison_keeps_its_null(
    test: str, expected: str, tmp_path: Path
) -> None:
    """MySQL answers a column beside a bare number that its type does not have before it runs, and
    in a semijoin the NULL of a NULL column was then FALSE: `any(...)` found a row for it."""
    assert _where(tmp_path, f"({test}) == (id > 1)").endswith(
        f"\nWHERE ({expected}) = (`id` > 1)"
    )
    assert _where(tmp_path, f"(id > 1) == (not {test})").endswith(
        f"= (NOT ({expected}))"
    )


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
        # Two texts beside each other have the type of the third value.
        (
            '"2024-01-31 12:00:00" <= "2024-01-31" <= at',
            "DATE '2024-01-31' BETWEEN DATE '2024-01-31' AND `at`",
        ),
        (
            'ts <= "2024-01-31 12:00:00" <= "2024-01-31T12:00"',
            f"{_NOON} BETWEEN `ts` AND {_NOON}",
        ),
        (
            '"2024-01-31" in ("2024-01-31 12:00:00", at)',
            "DATE '2024-01-31' IN (DATE '2024-01-31', `at`)",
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
            " AND (COALESCE(`code` <> '2024-01-31 00:00:00' COLLATE utf8mb4_0900_bin))",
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
            "(`at` = '2024-01-31') AND (`code` <> 'paid' COLLATE utf8mb4_0900_bin)",
        ),
        # No full date or time: the server reads it, or refuses it.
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


def test_a_text_beside_a_uuid_is_its_bytes(tmp_path: Path) -> None:
    """The column is a BINARY(16), and 0.2.9 compared its bytes with the letters of the text,
    which found no row. A `CHAR(36)` column is a `Text`."""
    key = "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11"
    last = "ffffffff-ffff-ffff-ffff-ffffffffffff"
    one, other = (f"UUID_TO_BIN('{text}', 0)" for text in (key, last))
    source = (
        "shape U:\n    id: UUID\n    code: Text\n"
        'source u: U = mysql.table("u")\n'
        "query q:\n    from u\n    where {}\n    select code\n"
    )
    for test, expected in (
        (f'id == "{key}"', f"`id` = {one}"),
        (f'"{key}" != id', f"{one} <> `id`"),
        (f'id < "{key}"', f"`id` < {one}"),
        (f'"{key}" <= id <= "{last}"', f"`id` BETWEEN {one} AND {other}"),
        (f'id in ("{key}", "{last}")', f"`id` IN ({one}, {other})"),
        (f'id not in ("{key}",)', f"`id` NOT IN ({one})"),
        (f'same_value(id, "{key}")', f"(`id` <=> {one})"),
        (
            f'id == "{key}" or code == "{key}"',
            f"(`id` = {one}) OR (`code` = '{key}'{BINARY})",
        ),
    ):
        run = cli_public.emit_sql(
            tmp_path, source.format(test), "mysql", "--format", "json"
        )
        assert run.code == 0, run.out
        (artifact,) = run.json["artifacts"]
        assert artifact["sql"].endswith(f"\nWHERE {expected}"), artifact["sql"]


@pytest.mark.parametrize(
    ("field", "text", "typed"),
    [
        (
            "id",
            "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11",
            "UUID_TO_BIN('0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11', 0)",
        ),
        ("day", "2024-01-31", "'2024-01-31'"),
        ("at", "2024-01-31 12:00:00", "'2024-01-31 12:00:00'"),
        ("rank", "mid", "2"),
    ],
)
def test_a_text_between_a_text_and_another_type_is_compared_with_each(
    tmp_path: Path, field: str, text: str, typed: str
) -> None:
    """One BETWEEN has one type for its three values: MySQL read the letters of `code` as 16
    bytes, as a time, or as the place of a label, and found other rows than PostgreSQL."""
    column = (
        "NULLIF(FIELD(CAST(`rank` AS CHAR CHARACTER SET utf8mb4) COLLATE"
        " utf8mb4_0900_bin, 'low', 'mid', 'high'), 0)"
        if field == "rank"
        else f"`{field}`"
    )
    source = (
        "enum Rank: low, mid, high\n"
        "shape U:\n    id: UUID\n    day: Date\n    at: Timestamp\n    rank: Rank\n"
        "    code: Text | None\n    blob: Bytes\n"
        'source u: U = mysql.table("u")\n'
        "query q:\n    from u\n    where {}\n    select code\n"
    )
    for test, expected in (
        (
            f'code <= "{text}" <= {field}',
            f"'{text}'{BINARY} >= `code` AND {typed} <= {column}",
        ),
        (
            f'{field} <= "{text}" <= code',
            f"{typed} >= {column} AND '{text}'{BINARY} <= `code`",
        ),
        # Text and Bytes both compare by their bytes.
        (
            'code <= "B" <= blob',
            f"'B'{BINARY} BETWEEN `code`{BINARY} AND `blob`",
        ),
    ):
        run = cli_public.emit_sql(
            tmp_path, source.format(test), "mysql", "--format", "json"
        )
        assert run.code == 0, run.out
        (artifact,) = run.json["artifacts"]
        assert artifact["sql"].endswith(f"\nWHERE {expected}"), artifact["sql"]


def test_a_text_beside_a_field_without_a_type_stays(tmp_path: Path) -> None:
    run = cli_public.emit_sql(
        tmp_path,
        'source t = mysql.table("t")\n'
        'query q:\n    from t\n    where day == "2024-01-31" and day == "2024-01-31 00:00:00"\n'
        "    select:\n        day\n",
        "mysql",
    )
    assert run.code == 0, run.out
    assert (
        "(`day` = '2024-01-31' COLLATE utf8mb4_0900_bin) AND (`day` = '2024-01-31 00:00:00' COLLATE utf8mb4_0900_bin)"
        in run.text
    )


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
            "\nWHERE `b`.`tenth` = `b`.`most`",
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
        # A Float literal is a DOUBLE.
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
        (
            "    where nullif(Float(b.tenth), b.ratio) == b.count\n    select:\n        id = b.id\n",
            "\nWHERE NULLIF((CAST(`b`.`tenth` AS DOUBLE)), `b`.`ratio`) = CAST(`b`.`count` AS DOUBLE)",
        ),
        (
            "    group by:\n        cost\n    select:\n        cost\n        whole = sum(share)\n"
            "    having whole > cost\n",
            " END) > CAST(MIN(`cost`) AS DOUBLE)",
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
        "float literal",
        "having",
        "nullif",
        "total",
        "qualify",
        "full",
    ],
)
def test_an_output_is_compared_as_the_type_that_it_has(
    body: str, expected: str, tmp_path: Path
) -> None:
    """What a table computes from exact numbers is a Decimal: read as a DOUBLE it equals a number
    that differs from it. A Float is a DOUBLE wherever it comes from."""
    run = cli_public.emit_sql(
        tmp_path,
        SHAPE.replace("    mark: Any\n", "    mark: Any\n    by_id = unique(id)\n")
        + "table a:\n    from t\n    select:\n        id\n        count\n        cost\n"
        + "        ratio\n        tenth = age * 0.1\n        most = 9007199254740992.0\n"
        + "        mixed = Float(age) * 0.1 if age > 1 else ratio\n"
        + "        share = Float(age) * 0.1\n        tiny = Float(0.1)\n"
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
    ("body", "double"),
    [
        (
            "    select:\n        count\n"
            "        v = min(tenth) window(partition by id)\n",
            False,
        ),
        (
            "    select:\n        count\n"
            "        v = lag(tenth, 1, 0.5) window(order by id)\n",
            False,
        ),
        (
            "    select:\n        count\n"
            "        v = lag(share, 1, 0.5) window(order by id)\n",
            True,
        ),
        (
            "    group by:\n        count\n    select:\n        count\n"
            "        v = max(tenth)\n",
            False,
        ),
        (
            "    group by:\n        count\n    select:\n        count\n"
            "        v = pvariance(share)\n",
            True,
        ),
        (
            "    select:\n        count\n        v = coalesce(share + None, share)\n",
            True,
        ),
    ],
    ids=["min window", "lag", "lag of a Float", "max", "spread", "None"],
)
def test_a_function_of_a_decimal_is_compared_as_one(
    body: str, double: bool, tmp_path: Path
) -> None:
    """A Decimal that was written as a DOUBLE lost rows beside an Int near 2^53."""
    run = cli_public.emit_sql(
        tmp_path,
        SHAPE.replace("    mark: Any\n", "    mark: Any\n    by_id = unique(id)\n")
        + "table a:\n    from t\n    select:\n        id\n        count\n        tenth = age * 0.1\n"
        + "        share = Float(age) * 0.1\n"
        + f"table b:\n    from a\n{body}"
        + "query q:\n    from b\n    where b.v <= b.count\n    select:\n        v = b.v\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    count = "CAST(`b`.`count` AS DOUBLE)" if double else "`b`.`count`"
    assert f"\nWHERE `b`.`v` <= {count}" in run.json["artifacts"][-1]["sql"]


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


@pytest.mark.parametrize("order", ["", "    order by id desc\n"])
@pytest.mark.parametrize(
    ("start", "test"),
    [
        ("{j}", "{a} == {value}"),
        ("{j}", "same_value({a}, {value})"),
        ("{j}", "{a} <= {value} <= {a}"),
        ("{a} * 0.5", "{a} == {value}"),
        ("{a} * 0.5", "{a} != {value}"),
        ("{a} * 0.5", "{a} in ({value})"),
    ],
)
def test_nested_tests_of_two_types_grow_by_the_step(
    start: str, test: str, order: str, tmp_path: Path
) -> None:
    """A test that nests an `any` within an `any` is written once, by which its SQL adds the same
    at each level and not three or four times what it had. A range of an `Any` with two bounds is not:
    no form of one copy compares a JSON value with each."""

    def condition(depth: int, prefix: str) -> str:
        names = {name: prefix + name for name in "aj"}
        value = start.format(**names)
        if depth:
            inner = condition(depth - 1, f"z{depth}.")
            value = f"({value} if any({inner} for z{depth} in r) else None)"
        return test.format(value=value, **names)

    sizes = [
        len(
            _any_sql(
                tmp_path,
                f"query q:\n    from r\n    where {condition(depth, '')}\n"
                f"    select id\n{order}",
            )
        )
        for depth in (3, 5, 7)
    ]
    assert sizes[2] - sizes[1] == sizes[1] - sizes[0]


@pytest.mark.parametrize("order", ["", "    order by id desc\n"])
@pytest.mark.parametrize(("low", "high"), [("1", "9"), ("a * 1.0", "a * 1.00")])
def test_a_range_of_a_nested_any_tests_each_bound(
    low: str, high: str, order: str, tmp_path: Path
) -> None:
    """MySQL's BETWEEN reads a JSON text, list or true as a number."""
    value = (
        "(j if any(z.a == r.a and any(y.id == z.id for y in u) for z in u) else None)"
    )
    sql = _any_sql(
        tmp_path,
        f"query q:\n    from r\n    where {low} <= {value} <= {high}\n"
        f"    select id\n{order}",
    )
    sql = re.sub(r"\(`a` (\* [0-9.]+)\)", r"a \1", sql)
    assert "BETWEEN" not in sql, sql
    assert f"ELSE NULL END) >= {low}" in sql, sql
    assert f"ELSE NULL END) <= {high}" in sql, sql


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
        ("count * -(1 - 3)", "`count` * (CAST(0 AS SIGNED) - (-2))"),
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
    # In the test, the output and the order key.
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
        ("ratio * 1.5", "`ratio` * 1.5e0"),
        ("2 * (ratio * 1.5)", "2.0e0 * (`ratio` * 1.5e0)"),
        (
            "ratio * 0.5",
            f"CASE WHEN (`ratio` * 0.5e0) = 0 AND `ratio` <> 0 AND 0.5e0 <> 0 {small} "
            "ELSE `ratio` * 0.5e0 END",
        ),
        (
            "Float(0.5) * Float(0.5)",
            f"CASE WHEN (0.5e0 * 0.5e0) = 0 AND 0.5e0 <> 0 AND 0.5e0 <> 0 {small} "
            "ELSE 0.5e0 * 0.5e0 END",
        ),
        (
            "Float(0.5) / Float(0.5)",
            f"CASE WHEN (0.5e0 * 1e0 / 0.5e0) = 0 AND 0.5e0 <> 0 {small} "
            f"WHEN 0.5e0 IS NOT NULL AND 0.5e0 = 0 {zero} ELSE 0.5e0 / 0.5e0 END",
        ),
        (
            "age * Float(1.0) / ratio",
            f"CASE WHEN ((`age` * 1.0e0) * 1e0 / `ratio`) = 0 AND (`age` * 1.0e0) <> 0 "
            f"{small} WHEN (`age` * 1.0e0) IS NOT NULL AND `ratio` = 0 {zero} "
            "ELSE (`age` * 1.0e0) / `ratio` END",
        ),
        ("-ratio + ratio - 0.5", "((-`ratio`) + `ratio`) - 0.5e0"),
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
            "THEN CAST(9223372036854775807 AS SIGNED) + CAST(8 AS SIGNED) END)"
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
    product = "`ratio` * 0.5e0"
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
        "Float(1.0) if {x} / ratio > 1.0 else 2.0",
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
    row_id = unique(id)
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
            "AND ((`r`.`y` + 0) = CAST((`b`.`j` + 0) AS DOUBLE))",
        ),
        (
            "same_value(r.j, b.y)",
            "(CAST((`r`.`j` + 0) AS DOUBLE) <=> (`b`.`y` + 0))",
        ),
        # A JSON column equals no Int where only its sum does, so the test of both stays.
        (
            "r.a == b.j",
            "`b`.`j` <= COALESCE(`r`.`a`) AND `b`.`j` >= COALESCE(`r`.`a`) AND "
            "(`r`.`a` + 0) = (`b`.`j` + 0) AND COALESCE(`r`.`a` = `b`.`j`)",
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
    for condition in ("z.y == r.j", "r.j <= z.y <= r.j"):
        assert tests(condition).startswith(
            "(`_pietto_value_1`.`y` + 0) = CAST((`r`.`j` + 0) AS DOUBLE))"
        )
    first = "(`_pietto_value_1`.`j` + 0)" if order else "`_pietto_value_1`.`j`"
    assert f"{first} = (`r`.`a` + 0) AND COALESCE(" in tests("z.j == r.a")


@pytest.mark.parametrize("order", ["", "    order by id desc\n"])
@pytest.mark.parametrize(
    ("condition", "tests"),
    [
        ("{y} <= {j} <= {a}", ["CAST({j} AS DOUBLE) >= ", "{j} <= {a}"]),
        ('{y} <= {j} <= "m"', ["CAST({j} AS DOUBLE) >= ", "{j} <= 'm'"]),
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
