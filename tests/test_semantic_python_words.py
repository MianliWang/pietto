"""The words of Python that Pietto says in another way: each message names a way that works.

A case writes a word of Python, and its way is what the message must name, with the person's own
names in it. The way then compiles as a project for the four targets; a target that does not take
it is the one that the message leaves out.
"""

from __future__ import annotations

from contextlib import closing
from pathlib import Path
import re
import sqlite3
from typing import NamedTuple

import pytest

import _pietto_cli_public as cli
import _pietto_sql_check_project as project
from _pietto_semantic_public import Diagnostic, check, diagnostics_of, sql

# No field is named `id`: a way that orders rows names the unique key that the shape has.
FIELDS = {
    "nr": "Int",
    "usr": "Int",
    "grp": "Text",
    "kind": "Text",
    "ts": "Timestamp",
    "day": "Date",
    "m": "Int",
    "n": "Int?",
    "f": "Float?",
    "d": "Decimal?",
    "b": "Bool?",
    "t": "Text?",
}
CONNECTORS = {
    "postgres": 'postgres.table("app.ev")',
    "mysql": 'mysql.table("app.ev")',
    "duckdb": 'duckdb.arrow("ev")',
    "sqlite": 'sqlite.table("ev")',
}
NAMES = {
    "postgres": "PostgreSQL",
    "mysql": "MySQL",
    "duckdb": "DuckDB",
    "sqlite": "SQLite",
}
TABLE = (
    Path(__file__).parents[1]
    / "rust"
    / "crates"
    / "pietto-diag"
    / "src"
    / "python_words.rs"
)

SELECT = "query q:\n    from ev\n    select:\n        nr\n        v = {}\n"
WHERE = "query q:\n    from ev\n    where {}\n    select nr\n"
GROUP = "query q:\n    from ev\n    group by grp\n    select:\n        grp\n        v = {}\n"
MEMBER = GROUP.format("sum(1 for o in group if {} > 1)")
FILE = "{}"
JOINED = "query q:\n    from ev\n    let b = ev\n    inner join b on ev.nr == b.nr\n"
KEYS = "    ev_nr = unique(nr)\n    ev_ts = unique(usr, ts)\n"


class Case(NamedTuple):
    words: str
    clause: str
    written: str
    # What the message names, and the clause that takes it; a program where it is no expression.
    way: str
    takes: str | None = None
    program: str | None = None


ORDERED = "query q:\n    from ev\n    select nr\n    {}\n"
LET = "query q:\n    from ev\n    {}\n    where {} > 5\n    select nr\n"
FUNCTION = "{}\n\nquery q:\n    from ev\n    select:\n        nr\n        v = {}\n"
MODE = (
    "query q:\n    from ev\n    group by kind\n    select:\n        kind\n"
    "        n = count()\n    order by n desc, kind\n    limit 1\n"
)
DAY = (
    'concat(Text(year({0})), "-", lpad(Text(month({0})), 2, "0"), "-", '
    'lpad(Text(day({0})), 2, "0"))'
)
MONTH = 'concat(Text(year({0})), "-", lpad(Text(month({0})), 2, "0"))'

CASES = [
    # Text.
    Case("strip", SELECT, "t.strip()", "trim(t)"),
    Case("strip", SELECT, "strip(t)", "trim(t)"),
    Case("strip", SELECT, 't.strip("0")', "trim(t)"),
    Case("lstrip", SELECT, 't.lstrip("0")', "trim(t)"),
    Case("rstrip", SELECT, "rstrip(t)", "trim(t)"),
    Case("casefold", SELECT, "t.casefold()", "lower(t)"),
    Case("casefold", SELECT, "t.str.casefold()", "lower(t)"),
    Case(
        "capitalize",
        SELECT,
        "t.capitalize()",
        "concat(upper(substr(t, 1, 1)), lower(substr(t, 2, 1000000)))",
    ),
    Case("title", SELECT, "t.title()", "upper(t)"),
    Case("swapcase", SELECT, "t.swapcase()", "lower(t)"),
    Case("center", SELECT, "t.center(9)", 'lpad(t, 9, " ")'),
    Case("center", SELECT, 't.center(9, "*")', 'lpad(t, 9, "*")'),
    Case("ljust", SELECT, "t.ljust(5)", 'lpad(t, 5, " ")'),
    Case("reversed", SELECT, "reversed(t)", "order by nr desc", ORDERED),
    Case("[::-1]", SELECT, "t[::-1]", "order by nr desc", ORDERED),
    Case("expandtabs", SELECT, "t.expandtabs()", 'replace(t, "\\t", "    ")'),
    Case(
        "removeprefix",
        SELECT,
        't.removeprefix("a-")',
        'substr(t, 3, 1000000) if starts_with(t, "a-") else t',
    ),
    Case(
        "removeprefix",
        SELECT,
        't.removeprefix("order-")',
        'substr(t, 7, 1000000) if starts_with(t, "order-") else t',
    ),
    *(
        Case(
            "removeprefix",
            SELECT,
            f't.removeprefix("{prefix}")',
            f'substr(t, {start}, 1000000) if starts_with(t, "{prefix}") else t',
        )
        for prefix, start in (("é", 2), ("中文", 3), ("aß", 3))
    ),
    Case("startswith", SELECT, 't.startswith("a")', 'starts_with(t, "a")'),
    Case(
        "startswith tuple",
        SELECT,
        't.startswith(("a", "b", "c"))',
        'starts_with(t, "a") or starts_with(t, "b") or starts_with(t, "c")',
    ),
    Case("endswith", SELECT, 't.endswith("org")', 'ends_with(t, "org")'),
    Case(
        "startswith tuple",
        SELECT,
        't.endswith(("a", "b"))',
        'ends_with(t, "a") or ends_with(t, "b")',
    ),
    Case("zfill", SELECT, "t.zfill(5)", 'lpad(t, 5, "0")'),
    Case("pad to field", SELECT, "t.zfill(m)", 'lpad(t, m, "0")'),
    Case("pad to field", SELECT, 't.rjust(m, "*")', 'lpad(t, m, "*")'),
    Case("pad to field", SELECT, "t.rjust(m, grp)", "lpad(t, m, ...)", None, ""),
    Case("rjust", SELECT, 't.rjust(t, "*")', 'lpad(t, ..., "*")', None, ""),
    Case("rjust", SELECT, "t.rjust(5, 123)", "lpad(t, 5, ...)", None, ""),
    Case("rjust", SELECT, 't.rjust(5, "é")', 'lpad(t, 5, "é")'),
    Case("count", SELECT, "t.count(grp)", 'replace(t, ..., "")', None, ""),
    Case("strip", SELECT, "strip(upper(t))", "trim(...)", None, ""),
    Case("isdigit", SELECT, "t.isdigit()", 'matches(t, "^[0-9]+$")'),
    Case("isalnum", SELECT, "isalnum(t)", 'matches(t, "^[A-Za-z0-9]+$")'),
    Case("isalpha", SELECT, "t.isalpha()", 'matches(t, "^[A-Za-z]+$")'),
    Case("count", SELECT, 't.count("-")', 'len(t) - len(replace(t, "-", ""))'),
    # The way counts one character, so a longer text is not in it.
    Case("count", SELECT, 't.count("ab")', 'replace(t, ..., "")', None, ""),
    Case(
        "count pattern",
        SELECT,
        't.str.count("a.")',
        'len(t) - len(replace(t, "a", ""))',
    ),
    Case("str.contains", SELECT, 't.str.contains("a|b")', 'matches(t, "a|b")'),
    Case("contains", SELECT, 't.str.contains("ab")', 'contains(t, "ab")'),
    # A module and a type stand before a function, not before a value.
    Case("abs", SELECT, "np.abs(n)", "abs(n)"),
    Case("abs", SELECT, "pd.Series.abs(n)", "abs(n)"),
    Case("lower", SELECT, "np.char.lower(t)", "lower(t)"),
    Case("lower", SELECT, "str.lower(t)", "lower(t)"),
    Case("casefold", SELECT, "str.casefold(t)", "lower(t)"),
    Case("sum", GROUP, "pl.sum(n)", "sum(n)"),
    Case("median", GROUP, "statistics.median(f)", "median(f)"),
    Case("round", SELECT, "np.round(d, 2)", "round(d, 2)"),
    Case("matches", SELECT, 't.matches("^a")', 'matches(t, "^a")'),
    Case("date_trunc", SELECT, 'ts.date_trunc("day")', 'date_trunc("day", ts)'),
    Case("translate", SELECT, 't.translate({97: "x"})', 'replace(t, "a", "x")'),
    Case("join list", SELECT, '",".join([grp, kind])', 'concat(grp, ",", kind)'),
    Case("join", GROUP, '",".join(kind)', 'string_agg(kind, ",", order by nr)'),
    Case("re.search", SELECT, 're.search("^[a-z]+$", t)', 'matches(t, "^[a-z]+$")'),
    Case("re.match", SELECT, 're.match("[a-z]+", t)', 'matches(t, "^([a-z]+)")'),
    Case(
        "re.fullmatch", SELECT, 're.fullmatch("[a-z]+", t)', 'matches(t, "^([a-z]+)$")'
    ),
    Case("regexp_like", SELECT, 'regexp_like(t, "a")', 'matches(t, "a")'),
    Case("regexp_matches", SELECT, 'regexp_matches(t, "a")', 'matches(t, "a")'),
    Case('r""', SELECT, 'matches(t, r"^a")', "without `r`", None, ""),
    Case('f""', SELECT, 'f"{grp}: {m}"', 'concat(x, ": ", y)', None, ""),
    Case('f""', SELECT, '"{}-{}".format(grp, m)', 'concat(x, ": ", y)', None, ""),
    Case('b""', SELECT, 'b"a"', '"', None, ""),
    Case('"""', SELECT, '"""a"""', '"', None, ""),
    Case('"" ""', SELECT, '"a" "b"', '"ab"'),
    Case('"" ""', SELECT, "'a' 'b'", '"ab"'),
    Case("doubled quote", SELECT, "'it''s'", '"it\'s"'),
    Case("doubled quote", SELECT, "''''", '"\'"'),
    Case("doubled quote", SELECT, "'''s'", '"\'s"'),
    Case("doubled quote", SELECT, "'say \"hi\"''s'", '"say \\"hi\\"\'s"'),
    Case("doubled quote", SELECT, '"a""b""c"', r'"a\"b\"c"'),
    Case("* text", SELECT, "grp * 3", "concat(grp, grp, grp)"),
    Case("* text", SELECT, "2 * grp", "concat(grp, grp)"),
    Case("* text often", SELECT, "grp * m", "concat(grp, grp)"),
    # Numbers and conversions.
    Case("bool", SELECT, "bool(n)", "n != 0"),
    Case("bool", SELECT, "bool(t)", 't != ""'),
    Case("float", SELECT, "float(n)", "Float(n)"),
    Case("float", SELECT, "float(b)", "Float(1 if b else 0)"),
    Case("int", SELECT, "int(d)", 'round(d, 0, "toward_zero")'),
    Case("int", SELECT, "int(b)", "1 if b else 0"),
    Case("str", SELECT, "str(m)", "Text(m)"),
    Case("str", SELECT, "str(b)", '"True" if b else "False"'),
    Case("str", SELECT, "str(day)", DAY.format("day")),
    Case("str", SELECT, "str(ts)", MONTH.format("ts")),
    Case("str", SELECT, "Text(day)", DAY.format("day")),
    Case("str", SELECT, "str(d)", "Text(n)"),
    Case("str", SELECT, "Text(f)", "Text(n)"),
    Case("isoformat", SELECT, "day.isoformat()", DAY.format("day")),
    Case("cast", SELECT, "cast(m as text)", "Text(n)"),
    Case("cast", SELECT, "cast(ts as date)", "date_of(ts)"),
    Case("cast", SELECT, "CAST(m AS TEXT)", "Text(n)"),
    Case("cast", SELECT, "Try_Cast(m as text)", "Text(n)"),
    Case("astype", SELECT, "m.astype(float)", "Float(m)"),
    Case("astype", SELECT, "d.astype(float)", "Float(d)"),
    Case("pow product", SELECT, "pow(f, 2)", "f * f"),
    Case("pow product", SELECT, "math.pow(n, 3)", "n * n * n"),
    Case("pow", SELECT, "pow(f, 0.5)", "f * f"),
    Case("math.pow", SELECT, "math.pow(f, n)", "f * f"),
    Case("** product", SELECT, "n ** 2", "n * n"),
    Case("** product", SELECT, "n ** 3", "n * n * n"),
    Case("**", SELECT, "f ** 0.5", "f * f"),
    Case("**", SELECT, "n ** -1", "n * n"),
    Case("//", SELECT, "n // 2", "(n - (n % 2 + 2) % 2) / 2"),
    Case("//", SELECT, "n // m", "(n - (n % m + m) % m) / m"),
    Case("//", WHERE, "-n // 2 == 1", "(x - (x % y + y) % y) / y", None, ""),
    Case("&", SELECT, "m & 1", "m % 2"),
    Case("&", WHERE, "m - n & 1 == 1", "`x % 2`", None, ""),
    Case("&", WHERE, "(m > 1) & (n > 1)", "and", None, WHERE.format("m > 1 and n > 1")),
    Case("|", WHERE, "(m > 1) | (n > 1)", "or", None, WHERE.format("m > 1 or n > 1")),
    Case("~", WHERE, "~b", "not", None, WHERE.format("not b")),
    # SQL writes its keyword before a parenthesis too, where it reads as a call.
    Case("not", WHERE, "NOT (b)", "not", None, WHERE.format("not (b)")),
    # PostgreSQL's match by a pattern stands between two values.
    Case("~ pattern", WHERE, 't ~ "^a"', 'matches(t, "^a")'),
    Case("~ pattern", WHERE, 'lower(t) ~ "^a"', 'matches(..., "^a")', None, ""),
    Case("~ pattern", WHERE, 't ~* "^a"', "matches(t, ...)", None, ""),
    Case("!~ pattern", WHERE, 't !~ "^a"', 'not matches(t, "^a")'),
    Case("~~ pattern", WHERE, 't ~~ "a%"', 't like "a%"'),
    Case("!~~ pattern", WHERE, 't !~~ "a%"', 't not like "a%"'),
    Case("^", SELECT, "m ^ 1", "^", None, ""),
    Case("<<", SELECT, "m << 2", "m * 4"),
    Case("<<", SELECT, "m + n << 2", "`x * 4`", None, ""),
    Case(">>", SELECT, "m >> 3", "m / 8"),
    Case(">>", SELECT, "m >> 2 + 1", "m / ...", None, ""),
    Case("divmod", SELECT, "divmod(m, 3)", "m % 3"),
    Case("comb", SELECT, "comb(m, 2)", "m * (m - 1) / 2"),
    Case("gcd", SELECT, "gcd(m, 6)", "", None, ""),
    Case("isclose", SELECT, "isclose(f, 0.1)", "abs(f - 0.1) <= 0.000000001"),
    Case("is_integer", SELECT, "f.is_integer()", "f == round(f)"),
    Case("is_integer", SELECT, "m.is_integer()", "m"),
    Case("is_integer", SELECT, "d.is_integer()", "d == round(d)"),
    Case(
        "floor",
        SELECT,
        "math.floor(f)",
        "round(x) if round(x) <= x else round(x) - 1.0",
        None,
        SELECT.format("round(f) if round(f) <= f else round(f) - 1.0"),
    ),
    Case(
        "floor",
        SELECT,
        "math.floor(d)",
        'round(x, 0, "floor")',
        None,
        SELECT.format('round(d, 0, "floor")'),
    ),
    Case(
        "ceil",
        SELECT,
        "math.ceil(f)",
        "round(x) if round(x) >= x else round(x) + 1.0",
        None,
        SELECT.format("round(f) if round(f) >= f else round(f) + 1.0"),
    ),
    Case("quantize", SELECT, 'd.quantize(Decimal("0.1"))', 'round(d, 1, "half_even")'),
    Case("round digits", SELECT, "round(f, 2)", "round(f * 100.0) / 100.0"),
    Case("round digits", SELECT, "f.round(2)", "round(f * 100.0) / 100.0"),
    Case("round digits", SELECT, "np.round(f, 1)", "round(f * 10.0) / 10.0"),
    Case("round digits", SELECT, "f.round(0)", "round(f)"),
    Case("round whole", SELECT, "round(m)", "m"),
    Case("round whole", SELECT, "m.round(2)", "m"),
    Case("round Int", SELECT, "m.round(n)", "round(Decimal(m) / ...", None, ""),
    Case(
        "round Int",
        SELECT,
        "round(n, -1)",
        'round(Decimal(n) / 10, 0, "half_even") * 10',
    ),
    Case("sign Float", SELECT, "sign(f)", "1 if f > 0.0 else -1 if f < 0.0 else 0"),
    Case("sign Float", SELECT, "np.sign(f)", "1 if f > 0.0 else -1 if f < 0.0 else 0"),
    Case("replace count", SELECT, 'replace(t, "a", "x", 1)', 'replace(t, "a", "x")'),
    Case("replace count", SELECT, 't.replace("a", "x", 1)', 'replace(t, "a", "x")'),
    Case("clip", SELECT, "clip(n, -5, 5)", "min(max(n, -5), 5)"),
    Case("clip upper", SELECT, "n.clip(None, m)", "min(n, m)"),
    Case(
        "clip",
        SELECT,
        "n.clip(-9223372036854775808, None)",
        "max(n, -9223372036854775808)",
    ),
    Case("clip upper", SELECT, "f.clip(None, 5)", "min(f, 5)"),
    Case("diff", SELECT, "day.diff(0)", "day - lag(day, 0) window(order by nr)"),
    Case("diff", SELECT, "ts.diff(-0)", "ts - lag(ts, 0) window(order by nr)"),
    Case("diff", SELECT, "m.diff(+0)", "m - lag(m, 0) window(order by nr)"),
    Case(
        "pct_change",
        SELECT,
        "n.pct_change(0)",
        "Float(n) / lag(n, 0) window(order by nr) - 1.0",
    ),
    Case("shift", SELECT, "t.shift(0)", "lag(t, 0) window(order by nr)"),
    Case("clip", SELECT, "n.clip(2)", "max(n, 2)"),
    Case("clip upper", SELECT, "n.clip(None, 5)", "min(n, 5)"),
    Case("clip upper", SELECT, "np.clip(n, None, 5)", "min(n, 5)"),
    Case("clip", SELECT, "n.clip(-2, None)", "max(n, -2)"),
    Case("clip", SELECT, "numpy.clip(n, 2, None)", "max(n, 2)"),
    Case("clip", SELECT, "n.clip()", "min(max(n, 0), 5)"),
    # `max` and `min` compare two values of a member too.
    Case("clip", MEMBER, "o.m.clip(0, 5)", "min(max(o.m, 0), 5)"),
    Case("clip", MEMBER, "clip(o.f, 2)", "max(o.f, 2)"),
    Case("clip", MEMBER, "o.n.clip()", "min(max(o.n, 0), 5)"),
    Case("clip upper", MEMBER, "o.d.clip(None, 5)", "min(o.d, 5)"),
    Case(
        "greatest",
        MEMBER,
        "greatest(0, o.m)",
        "max(a, b)",
        None,
        MEMBER.format("max(0, o.m)"),
    ),
    Case(
        "least",
        MEMBER,
        "least(o.f, 5)",
        "min(a, b)",
        None,
        MEMBER.format("min(o.f, 5)"),
    ),
    # None and choices.
    Case("fillna", SELECT, "n.fillna(0)", "coalesce(n, 0)"),
    Case("fillna", SELECT, "f.fillna(0)", "coalesce(f, 0)"),
    Case("fillna", SELECT, "day.fillna(0)", "coalesce(day, ...)", None, ""),
    Case("isnull", SELECT, "isnull(n, 0)", "coalesce(n, 0)"),
    Case("ifnull", SELECT, "ifnull(n, 0)", "coalesce(n, 0)"),
    Case("nvl", SELECT, "nvl(day, 0)", "coalesce(day, ...)", None, ""),
    Case("isnull", SELECT, "isnull(n)", "n is None"),
    Case("isna", SELECT, "t.isna()", "t is None"),
    Case("isna", SELECT, "pd.isna(t)", "t is None"),
    Case("notna", SELECT, "t.notna()", "t is not None"),
    Case("np.where", SELECT, "np.where(m > 5, 1, 0)", "1 if m > 5 else 0"),
    Case("iif", SELECT, "iif(b, m, usr)", "m if b else usr"),
    # The count is no test, so it is not in the way.
    Case("iif", SELECT, "iif(n, m, usr)", "m if ... else usr", None, ""),
    Case(
        "when",
        SELECT,
        "when(m > 5).then(1).otherwise(0)",
        "1 if x > 5 else 0",
        None,
        "",
    ),
    Case("if without else", SELECT, '"big" if m > 5', '"big" if m > 5 else None'),
    Case(
        "if without else",
        SELECT,
        "1 if coalesce(2 if b else 3, 1) > 1",
        "1 if coalesce(2 if b else 3, 1) > 1 else None",
    ),
    Case(
        "cut",
        SELECT,
        "cut(m, [0, 3, 7])",
        '"low" if m <= 3 else "mid" if m <= 7 else "high"',
    ),
    Case(
        "dict",
        SELECT,
        '{"A": 1, "B": 2}[grp]',
        '1 if grp == "A" else 2 if grp == "B" else None',
    ),
    Case(
        "dict",
        SELECT,
        '[{"nr": nr}]',
        '1 if x == "A" else 2 if x == "B" else 0',
        None,
        "",
    ),
    Case("dict", SELECT, '{"A": 1}.get(grp, 0)', '1 if grp == "A" else 0'),
    Case("or", SELECT, 't or "none"', 'coalesce(t, "none")'),
    Case("or", SELECT, 't or "none"', 'coalesce(nullif(t, ""), "none")'),
    Case("or", SELECT, "n or 7", "coalesce(nullif(n, 0), 7)"),
    Case("or", SELECT, "d or 0", "coalesce(d, 0)"),
    Case("or", SELECT, "d or 0", "coalesce(nullif(d, 0), 0)"),
    Case("or", SELECT, "n or f", "coalesce(Float(n), f)"),
    Case("or", SELECT, "f or d", "coalesce(f, Float(d))"),
    Case("or", SELECT, "d or n", "coalesce(d, n)"),
    Case("or", SELECT, "day or day", "coalesce(day, day)"),
    Case("or", SELECT, "n or m + 1", "coalesce(n, ...)", None, ""),
    Case("second value", WHERE, 'kind == "a" or "b" or "c"', 'kind in ("a", "b")'),
    Case("second value", WHERE, "2 or m == 1", "m in (2, 1)"),
    Case("not second value", WHERE, 'kind != "a" and "b"', 'kind not in ("a", "b")'),
    Case("condition", WHERE, "n", "n != 0"),
    Case("condition", WHERE, "t", 't != ""'),
    Case("condition", WHERE, "not day", "day is not None"),
    Case("condition", WHERE, "n and m > 1", "n != 0"),
    Case("condition", SELECT, "1 if t else 0", 't != ""', WHERE),
    Case("is True", WHERE, "b is True", "coalesce(b, False)"),
    Case("is False", WHERE, "b is False", "not coalesce(b, True)"),
    Case("is not True", WHERE, "b is not True", "not coalesce(b, False)"),
    Case("is not False", WHERE, "b is not False", "coalesce(b, True)"),
    # SQL's `IS TRUE` of a number; no other type is true or false.
    Case("is True", WHERE, "n is true", "coalesce(n, 0) != 0"),
    Case("is False", WHERE, "ev.m is FALSE", "coalesce(ev.m, 1) == 0"),
    Case("is not True", WHERE, "f is not True", "coalesce(f, 0) == 0"),
    Case("is not False", WHERE, "d is not false", "coalesce(d, 1) != 0"),
    Case("is True", WHERE, "t is true", "t == ...", None, ""),
    # The file declares the type of a joined field, and of the row of an `any(...)`.
    Case(
        "is True",
        JOINED + "    where {}\n    select nr = ev.nr\n",
        "ev.n is TRUE",
        "coalesce(ev.n, 0) != 0",
    ),
    Case(
        "is False",
        WHERE.format("any(o.nr == ev.nr and {} for o in ev)"),
        "o.m is false",
        "coalesce(o.m, 1) == 0",
    ),
    Case("is not False", WHERE, "day is not False", "day == ...", None, ""),
    Case("is value", WHERE, "m is 0", "m == 0"),
    # `is` and `in` read a whole sum.
    Case("is True", WHERE, "m + n is true", "coalesce(m + n, 0) != 0"),
    Case("is False", WHERE, "len(t) - m is False", "coalesce(x, 1) == 0", None, ""),
    # A product and a number behind a sign are numbers too.
    Case("is True", WHERE, "+m is true", "coalesce(m, 0) != 0"),
    *(
        Case("is True", WHERE, f"{number} is true", "coalesce(x, 0) != 0", None, "")
        for number in ("-m", "m * ev.n", "1 + m / 2", "m % -2")
    ),
    Case("is value", WHERE, "2 - ev.m + n is 5", "2 - ev.m + n == 5"),
    Case("range", WHERE, "n - 1 in range(1, 5)", "1 <= n - 1 < 5"),
    Case("range", WHERE, "-n in range(3)", "0 <= x < 3", None, ""),
    Case("in list", WHERE, 'kind in ["view", "buy"]', 'kind in ("view", "buy")'),
    Case("in list", WHERE, 'kind in {"view", "buy"}', 'kind in ("view", "buy")'),
    Case("in list", WHERE, 'kind in {"view"}', 'kind in ("view",)'),
    Case("in list", WHERE, "m + n in [1, 2]", "m + n in (1, 2)"),
    Case("not in list", WHERE, "m not in [1, -2]", "m not in (1, -2)"),
    Case("in list", WHERE, 'kind.isin(("view", "buy"))', 'kind in ("view", "buy")'),
    Case("in list", WHERE, 'kind.isin(("view",))', 'kind in ("view",)'),
    Case("isin", WHERE, "kind.isin(grp)", 'kind in ("a", "b")'),
    Case("in list", WHERE, "m.isin({1, 2})", "m in (1, 2)"),
    Case(
        "in list",
        WHERE,
        'kind in {\n        "a",\n        "b"\n    }',
        'kind in ("a", "b")',
    ),
    Case("in list", WHERE, "m in [n + 1, 2]", "m in (...)", None, ""),
    Case("in text", WHERE, '"a" in t', 'contains(t, "a")'),
    Case("not in text", WHERE, '"a" not in t', 'not contains(t, "a")'),
    Case("range", WHERE, "n in range(1, 8)", "1 <= n < 8"),
    Case("range", WHERE, "n in range(8)", "0 <= n < 8"),
    Case("between", WHERE, "m.between(2, 5)", "2 <= m <= 5"),
    # Groups.
    Case("fmean", GROUP, "fmean(m)", "avg(m)"),
    Case("count_if", GROUP, "count_if(b)", "sum(1 if b else 0)"),
    Case("countif", GROUP, "countif(m > 5)", "sum(1 if m > 5 else 0)"),
    Case("count_if", GROUP, "count_if(m)", "sum(1 if ... else 0)", None, ""),
    Case(
        "count_if for",
        GROUP,
        "count_if(1 for o in group if o.b)",
        "sum(1 for o in group if",
        None,
        "",
    ),
    Case("count_if for", GROUP, "ev.count_if(b)", "sum(1 for o in group if", None, ""),
    Case("sum_if", GROUP, "sum_if(m, kind == grp)", "sum(m if kind == grp else 0)"),
    Case("sumif", GROUP, "sumif(m, b)", "sum(m if b else 0)"),
    Case("mean", GROUP, "b.mean()", "avg(1 if b else 0)"),
    *(
        Case(word, GROUP, written, way)
        for word, written, way in (
            ("stdev", "stdev(f)", "stddev(f)"),
            ("statistics.stdev", "statistics.stdev(m)", "stddev(Float(m))"),
            ("statistics.variance", "statistics.variance(d)", "variance(Float(d))"),
            ("var_pop", "var_pop(m)", "pvariance(Float(m))"),
            ("stddev_pop", "stddev_pop(f)", "pstdev(f)"),
            ("std", "m.std()", "stddev(Float(m))"),
            ("stdev", "stdev(m)", "stddev(Float(m))"),
            ("std", "f.std()", "stddev(f)"),
            ("std", "np.std(m)", "pstdev(Float(m))"),
            ("var", "m.var()", "variance(Float(m))"),
            ("var", "m.var()", "pvariance(Float(m))"),
            ("stddev", "STDDEV(f)", "stddev(f)"),
            ("stddev", "m.stddev()", "stddev(Float(m))"),
            ("variance", "VARIANCE(m)", "pvariance(Float(m))"),
            ("pvariance", "PVARIANCE(f)", "pvariance(f)"),
            ("pstdev", "PSTDEV(f)", "pstdev(f)"),
        )
    ),
    *(
        Case(word, GROUP, written, way, None, GROUP.format(proof))
        for word, written, way, proof in (
            (
                "any_value",
                "any_value(kind)",
                "first(kind, order by nr)",
                "first(kind, order by nr)",
            ),
            (
                "idxmax",
                "m.idxmax()",
                "first(x, order by m desc, nr)",
                "first(kind, order by m desc, nr)",
            ),
            (
                "argmin",
                "argmin(kind, m)",
                "first(kind, order by m, nr)",
                "first(kind, order by m, nr)",
            ),
            (
                "argmax",
                "np.argmax(m, 0)",
                "first(x, order by m desc, nr)",
                "first(kind, order by m desc, nr)",
            ),
            (
                "nunique",
                "m.nunique()",
                "count_distinct(a, b)",
                "count_distinct(m, usr)",
            ),
            ("set", "set(kind)", "count_distinct(a, b)", "count_distinct(m, usr)"),
            ("percentile", "percentile(f, 0.5)", "quantile(x, q)", "quantile(f, 0.5)"),
        )
    ),
    Case("nth", GROUP, "nth(kind)", "first(kind, order by nr)"),
    Case("head", GROUP, "head(kind)", "first(kind, order by nr)"),
    Case("max_by", GROUP, "max_by(kind, m)", "first(kind, order by m desc, nr)"),
    Case("min_by", GROUP, "min_by(kind, m)", "first(kind, order by m, nr)"),
    Case("nlargest", SELECT, "nlargest(m, 1)", "order by ... desc, nr", None, ""),
    Case("counter", GROUP, "Counter(kind)", "count()"),
    Case("size", GROUP, "size()", "count()"),
    Case("count", GROUP, "n.count()", "count(n)"),
    Case("len group", GROUP, "len(group)", "count()"),
    Case("list", SELECT, "sum([m, usr])", "m + usr"),
    Case("sum start", GROUP, "sum(n, 0)", "sum(n)"),
    Case("max default=", GROUP, "max(m, default=0)", "coalesce(max(m), 0)"),
    Case("min default=", GROUP, "min(m, default=-1)", "coalesce(min(m), -1)"),
    Case("max key=", GROUP, "max(kind, key=m)", "first(kind, order by m desc, nr)"),
    Case("min key=", GROUP, "min(kind, key=m)", "first(kind, order by m, nr)"),
    # Python's key is a function of the value; `first` orders by a field.
    Case(
        "max key=call",
        GROUP,
        "max(t, key=len)",
        "row_number() window(order by len(t) desc, nr)",
        SELECT,
    ),
    Case(
        "max key=call",
        GROUP,
        "max(t, key=str.lower)",
        "row_number() window(order by ... desc, nr)",
        None,
        # This expression compiles, but can order Unicode text differently from Python.
        SELECT.format("row_number() window(order by lower(t) desc, nr)"),
    ),
    Case(
        "min key=call",
        GROUP,
        "min(t, key=lambda o: o)",
        "row_number() window(order by ..., nr)",
        None,
        "",
    ),
    Case("max Text", GROUP, "max(t)", "first(t, order by t desc, nr)"),
    Case("max Text", GROUP, "t.max()", "first(t, order by t desc, nr)"),
    Case("min Text", GROUP, "min(t)", "first(t, order by t, nr)"),
    Case("avg Bool", GROUP, "avg(b)", "avg(1 if b else 0)"),
    Case("mode", GROUP, "mode(kind)", "order by n desc, kind", None, MODE),
    Case(
        "nlargest",
        GROUP,
        "nlargest(3, m)",
        "row_number() window(order by m desc, nr)",
        SELECT,
    ),
    Case("nlargest", SELECT, "n.nlargest(3)", "order by n desc, nr", ORDERED),
    Case(
        "nlargest",
        SELECT,
        'ev.nlargest(3, "m")',
        "row_number() window(order by m desc, nr)",
    ),
    Case("corr", GROUP, "corr(m, usr)", "sum(m * usr)"),
    Case(
        "group_concat",
        GROUP,
        "group_concat(kind)",
        'string_agg(kind, ",", order by nr)',
    ),
    Case("first", GROUP, "m.first()", "first(m, order by nr)"),
    Case("last", GROUP, "m.last()", "last(m, order by nr)"),
    # Rows in an order.
    Case("rank", SELECT, "m.rank()", "rank() window(order by m)"),
    Case("enumerate", SELECT, "enumerate(m)", "row_number() window(order by nr)"),
    Case("cumsum", SELECT, "m.cumsum()", "sum(m) window(order by nr)"),
    Case("diff", SELECT, "m.diff()", "m - lag(m, 1) window(order by nr)"),
    Case("diff", SELECT, "n.diff(7)", "n - lag(n, 7) window(order by nr)"),
    Case("diff", SELECT, "n.diff(-1)", "n - lead(n, 1) window(order by nr)"),
    Case(
        "pct_change",
        SELECT,
        "pct_change(m)",
        "Float(m) / lag(m, 1) window(order by nr) - 1.0",
    ),
    Case(
        "pct_change",
        SELECT,
        "f.pct_change(12)",
        "f / lag(f, 12) window(order by nr) - 1",
    ),
    *(
        Case(
            method,
            SELECT,
            f"n.{method}({count})",
            f"{left}lag(n, 0) window(order by nr){right}",
        )
        for count in ("0", "-0")
        for method, left, right in (
            ("shift", "", ""),
            ("diff", "n - ", ""),
            ("pct_change", "Float(n) / ", " - 1.0"),
        )
    ),
    Case("shift", SELECT, "m.shift(2)", "lag(m, 2) window(order by nr)"),
    Case("shift", SELECT, "m.shift(-1)", "lead(m, 1) window(order by nr)"),
    Case("shift", SELECT, "m.shift(n)", "lag(m, ...)", None, ""),
    Case("ffill", SELECT, "n.ffill()", "lag(n) window(order by nr)"),
    Case(
        "rolling mean",
        SELECT,
        "m.rolling(3).mean()",
        "avg(m) window(order by nr rows between 2 preceding and current row)",
    ),
    Case(
        "rolling",
        SELECT,
        "m.rolling(7).max()",
        "max(m) window(order by nr rows between 6 preceding and current row)",
    ),
    Case(
        "rolling",
        SELECT,
        "m.rolling(3).count()",
        "count(m) window(order by nr rows between 2 preceding and current row)",
    ),
    Case(
        "rolling",
        SELECT,
        "f.rolling(3)",
        "sum(f) window(order by nr rows between 2 preceding and current row)",
    ),
    Case("rolling", SELECT, "m.rolling(n).max()", "between ... preceding", None, ""),
    Case(
        "rolling sum",
        SELECT,
        "m.rolling(3).sum()",
        "sum(m) window(order by nr rows between 2 preceding and current row)",
    ),
    Case(
        "rolling other",
        SELECT,
        "m.rolling(3).std()",
        "max(m) window(order by nr rows between 2 preceding and current row)",
    ),
    Case("over", SELECT, "sum(m).over(grp)", "sum(m) window(partition by grp)"),
    Case("qcut", SELECT, "qcut(m, 4)", "ntile(4) window(order by m, nr)"),
    Case("quantiles", SELECT, "quantiles(m, n=4)", "ntile(4) window(order by m, nr)"),
    # Times.
    Case(
        "tz_localize",
        SELECT,
        'ts.tz_localize("Europe/Paris")',
        'instant(ts, "Europe/Paris")',
    ),
    Case("utcnow", SELECT, "utcnow()", "now()"),
    Case("datetime.now", SELECT, "datetime.datetime.now()", "now()"),
    Case("now", SELECT, "NOW()", "now()"),
    Case("today", SELECT, "date.today()", "date_of(now())"),
    Case(
        "Instant calendar",
        SELECT,
        "i.date()",
        'local(i, "UTC")',
        None,
        SELECT.format('local(instant(ts, "UTC"), "UTC")'),
    ),
    Case("date", SELECT, "ts.date()", "date_of(ts)"),
    Case("date", SELECT, "date(2024, 1, 1)", 'day >= "2024-01-01"', WHERE),
    Case("date", SELECT, "date(t)", 'day >= "2024-01-01"', WHERE),
    Case(
        "datetime", SELECT, "datetime(2024, 1, 1)", 'ts >= "2024-01-01 00:00:00"', WHERE
    ),
    Case("combine", SELECT, "datetime.combine(day, ts)", "date_of(ts)"),
    Case("time", SELECT, "ts.time()", "hour(ts) * 60 + minute(ts)"),
    Case("strftime", SELECT, 'ts.strftime("%Y-%m")', MONTH.format("ts")),
    Case("strftime", SELECT, 'strftime(ts, "%Y-%m")', 'date_trunc("month", ts)'),
    # SQLite writes the format first.
    Case("strftime", SELECT, 'strftime("%Y-%m", ts)', MONTH.format("ts")),
    Case("strftime", SELECT, 'strftime("%Y-%m", ts, "utc")', MONTH.format("ts")),
    Case(
        "strftime",
        SELECT,
        'strftime("%Y", "now")',
        'date_trunc("month", ...)',
        None,
        "",
    ),
    Case("strftime name", SELECT, 'day.strftime("%B")', "month(day)"),
    Case("strftime name", SELECT, 'strftime("%B", day)', "month(day)"),
    Case("day_name", SELECT, "day.day_name()", "weekday(day)"),
    Case("weekday", SELECT, "day.weekday()", "weekday(day)"),
    Case("isoweekday", SELECT, "day.isoweekday()", "weekday(day) + 1"),
    Case("isocalendar", SELECT, "day.isocalendar().week", "iso_week(day)"),
    Case("isocalendar", SELECT, "day.isocalendar()", "iso_year(day)"),
    Case(
        "last_day",
        SELECT,
        "last_day(day)",
        'add_months(date_trunc("month", day), 1) - days(1)',
    ),
    Case(
        "monthrange",
        SELECT,
        "calendar.monthrange(m, usr)",
        'add_months(date_trunc("month", day), 1) - days(1)',
    ),
    Case("floor", SELECT, 'ts.dt.floor("h")', 'date_trunc("hour", ts)'),
    Case("trunc", SELECT, "trunc(d, 1)", 'round(d, 1, "toward_zero")'),
    Case("truncate", SELECT, "truncate(d, -1)", 'round(d, -1, "toward_zero")'),
    Case("trunc", SELECT, "trunc(d, m)", 'round(d, ..., "toward_zero")', None, ""),
    Case("calendar part", SELECT, "ts.year", "year(ts)"),
    Case("calendar part", WHERE, "ts.dt.month == 2", "month(ts)", SELECT),
    Case("replace day=", SELECT, "day.replace(day=1)", 'date_trunc("month", day)'),
    Case("replace month=", SELECT, "day.replace(month=1)", 'date_trunc("year", day)'),
    Case("replace hour=", SELECT, "ts.replace(hour=0)", 'date_trunc("day", ts)'),
    Case("replace minute=", SELECT, "ts.replace(minute=0)", 'date_trunc("hour", ts)'),
    Case(
        "replace month=",
        SELECT,
        "ts.replace(day=1, month=1, hour=0)",
        'date_trunc("year", ts)',
    ),
    Case("replace part=", SELECT, "day.replace(day=15)", 'date_trunc("month", day)'),
    *(
        Case("relativedelta months=", SELECT, written, way)
        for written, way in (
            ("day + relativedelta(months=1)", "add_months(day, 1)"),
            ("day + relativedelta(months=-1)", "add_months(day, -1)"),
            ("day - relativedelta(months=-1)", "add_months(day, 1)"),
            ("day - relativedelta(months=m)", "add_months(day, -m)"),
            ("day + relativedelta(years=1, months=2)", "add_months(day, 14)"),
        )
    ),
    *(
        Case("relativedelta years=", SELECT, written, way)
        for written, way in (
            ("day - relativedelta(years=2)", "add_months(day, -24)"),
            ("day - relativedelta(years=m)", "add_months(day, -12 * m)"),
        )
    ),
    *(
        Case("relativedelta=", SELECT, written, way)
        for written, way in (
            (
                "day + relativedelta(months=1, days=2)",
                "add_months(day, 1) + days(2)",
            ),
            (
                "day - relativedelta(months=1, days=2)",
                "add_months(day, -1) - days(2)",
            ),
        )
    ),
    *(
        Case(f"{word}=", SELECT, f"{field} + {word}({unit}=3)", f"{unit}(3)", field)
        for word in ("timedelta", "relativedelta")
        for unit, field in (
            ("days", "day"),
            ("weeks", "day"),
            ("hours", "ts"),
            ("minutes", "ts"),
            ("seconds", "ts"),
        )
    ),
    Case("timedelta=", SELECT, "day + timedelta(weeks=1, days=2)", "days(9)", "day"),
    Case(
        "relativedelta=",
        SELECT,
        "day - relativedelta(days=2, weeks=-1)",
        "days(-5)",
        None,
        SELECT.format("day - days(-5)"),
    ),
    Case(
        "relativedelta=",
        SELECT,
        "day - relativedelta(weeks=1, months=1, days=2)",
        "add_months(day, -1) - days(9)",
    ),
    Case("timedelta=", SELECT, "ts + timedelta(days=1.5)", "days(1.5)", "ts"),
    Case("timedelta=", SELECT, "ts - timedelta(days=-7)", "days(-7)", "ts"),
    Case("timedelta=", SELECT, "ts - timedelta(days=m)", "days(m)", "ts"),
    Case(
        "timedelta=",
        SELECT,
        "ts - datetime.timedelta(hours=1, minutes=30)",
        "(hours(1) + minutes(30))",
        None,
        SELECT.format("ts - (hours(1) + minutes(30))"),
    ),
    # Names, functions and statements.
    Case("name=", SELECT, "round(d, digits=1)", "round(d, 1)"),
    Case("def(*)", FILE, "def f(*args) -> Int:\n    return 1\n", "", None, ""),
    Case(
        "type[]",
        FILE,
        "def f(x: list[Text]) -> Int:\n    return 1\n",
        "Int | None",
        None,
        "",
    ),
    Case("def[]", FILE, "def g[T](x: Int) -> Int:\n    return x\n", "def", None, ""),
    Case(
        "lambda",
        SELECT,
        "lambda y: y + 1",
        "def next(x: Int) -> Int: return x + 1",
        None,
        FUNCTION.format("def next(x: Int) -> Int: return x + 1", "next(m)"),
    ),
    Case(
        ":=",
        WHERE,
        "(big := m + 1) > 5",
        "let big = m + 1",
        None,
        LET.format("let big = m + 1", "big"),
    ),
    Case(
        "name =",
        FILE,
        "query q:\n    from ev\n    big = m > 100\n    select nr\n",
        "let big = m + 1",
        None,
        LET.format("let big = m + 1", "big"),
    ),
    Case(
        "from x[]",
        FILE,
        "query q:\n    from ev[:3]\n    select nr\n",
        "limit 3",
        ORDERED,
    ),
    Case(
        "merge_asof on=",
        FILE,
        'query q:\n    from merge_asof(a, b, on="ts")\n    select nr\n',
        "asof left join b on a.usr == b.usr and a.ts >= b.ts",
        None,
        "query a:\n    from ev\n    select:\n        nr\n        usr\n        ts\n\n"
        "query q:\n    from a\n    let b = ev\n"
        "    asof left join b on a.usr == b.usr and a.ts >= b.ts\n"
        "    select:\n        nr = a.nr\n        v = b.m\n",
    ),
    Case(
        "class",
        FILE,
        "class Order:\n    x: Int\n",
        "shape Order:",
        None,
        "shape Order:\n    x: Int\n\n" + SELECT.format("m"),
    ),
    Case(
        "@",
        FILE,
        "@dataclass\nclass Order:\n    x: Int\n",
        "enum Order:",
        None,
        "enum Order:\n    open\n    paid\n\n" + SELECT.format("m"),
    ),
    Case(
        "for",
        FILE,
        "for o in orders:\n    print(o)\n",
        "sum(x)",
        None,
        GROUP.format("sum(m)"),
    ),
    Case("while", FILE, "while x > 3:\n    x = x + 1\n", "group by", None, ""),
    Case("+=", FILE, "total += 1\n", "lag(x)", None, ""),
    Case("try", FILE, "try:\n    x = 1\n", "n / m if m != 0 else None", SELECT),
    Case("raise", FILE, "raise ValueError\n", "n / m if m != 0 else None", SELECT),
    Case(
        "assert",
        FILE,
        "assert x > 0\n",
        "check",
        None,
        "check positive:\n    from ev\n    ensure m >= 0\n\n" + SELECT.format("m"),
    ),
    Case(
        "if",
        FILE,
        'def f(x: Int) -> Text:\n    if x > 3:\n        return "big"\n    return "small"\n',
        '"big" if x > 3 else "small"',
        None,
        FUNCTION.format(
            'def f(x: Int) -> Text:\n    return "big" if x > 3 else "small"', "f(m)"
        ),
    ),
    Case(
        "match",
        FILE,
        "def f(x: Int) -> Text:\n    match x:\n        case 1:\n            return x\n",
        '"big" if x > 3 else "small"',
        None,
        "",
    ),
    Case(
        "def =",
        FILE,
        "def f(x: Int) -> Int:\n    y = x + 1\n    return y\n",
        "return",
        None,
        FUNCTION.format("def f(x: Int) -> Int:\n    return x + 1", "f(m)"),
    ),
    Case(
        "import",
        FILE,
        "import math\n",
        'from "file.pietto" import (source name)',
        None,
        "",
    ),
    Case("print", SELECT, "print(nr)", "select", None, ""),
]


def header(target: str) -> str:
    """The shape and the source `ev` of the programs, which `ev` reads twice in an asof JOIN."""
    fields = "".join(
        f"    {name}: {kind.replace('Decimal', 'Decimal(6, 2)').replace('?', ' | None')}\n"
        for name, kind in FIELDS.items()
    )
    return f"shape Ev:\n{fields}{KEYS}\nsource ev: Ev = {CONNECTORS[target]}\n\n"


def written(case: Case) -> str:
    source = header("postgres")
    if case.words == "Instant calendar":
        source = source.replace("shape Ev:\n", "shape Ev:\n    i: Instant\n")
    return source + case.clause.format(case.written)


def program(case: Case) -> str:
    """The program that proves the way of `case`; empty where the way is no whole expression."""
    if case.program is not None:
        return case.program
    if case.takes in ("day", "ts"):
        return SELECT.format(f"{case.takes} + {case.way}")
    if case.way == "Text(n)":
        return SELECT.format(case.way)
    clause = case.takes or case.clause
    if clause is ORDERED and case.way.startswith("limit"):
        return ORDERED.format(f"order by nr\n    {case.way}")
    return clause.format(case.way)


def first_error(source: str) -> Diagnostic:
    errors = [item for item in check(source) if item.severity == "error"]
    assert errors, source
    return errors[0]


def emit(tmp_path: Path, target: str, body: str) -> cli.Run:
    """The project must check even where a target refuses its SQL."""
    document = project.contract(
        target, project.source(target, "main.pietto", "ev", FIELDS)
    )
    for field in document["sources"][0]["fields"]:
        field["column"] = field["name"]
    root = project.write(
        tmp_path / target, {"main.pietto": header(target) + body}, document
    )
    checked = cli.run("check", "--project", str(root), "--format", "json")
    assert checked.code == 0, checked.text
    run = cli.run(
        "emit-sql",
        "--project",
        str(root),
        *("--module", "main.pietto", "--kind", "query", "--name", "q"),
        *(
            "--dialect",
            target,
            "--emission-contract",
            "contract.json",
            "--format",
            "json",
        ),
    )
    return run


def refused(tmp_path: Path, target: str, body: str) -> bool:
    return emit(tmp_path, target, body).code != 0


@pytest.mark.parametrize("prefix", ["é", "中文"])
def test_the_prefix_ends_after_its_characters(tmp_path: Path, prefix: str) -> None:
    written = f't.removeprefix("{prefix}")'
    error = first_error(header("sqlite") + SELECT.format(written))
    assert error.suggestion is not None
    way = error.suggestion.split("`")[1]
    run = emit(tmp_path, "sqlite", SELECT.format(way))
    assert run.code == 0, run.text
    values = ["éclair", "中文ab", prefix, "", None]
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("create table ev(nr integer, t text)")
        db.executemany("insert into ev values (?, ?)", enumerate(values))
        rows = sorted(db.execute(run.json["sql"]))
    assert rows == [
        (i, value.removeprefix(prefix) if value is not None else None)
        for i, value in enumerate(values)
    ]


def case_id(case: Case) -> str:
    return f"{case.words}: {case.written.strip().splitlines()[0]}"


@pytest.mark.parametrize("project_mode", [False, True])
@pytest.mark.parametrize(
    "written",
    ["b.m.shift(2)", "b.m.diff(2)", "b.m.pct_change(2)", "ev.m.cumsum()"],
)
def test_an_input_key_does_not_break_ties_after_a_join(
    tmp_path: Path, project_mode: bool, written: str
) -> None:
    join = JOINED.replace("ev.nr == b.nr", "ev.grp == b.grp")
    body = (
        join
        + f"    select:\n        l = ev.nr\n        r = b.nr\n        v = {written}\n"
    )
    errors = (
        in_project(tmp_path, body) if project_mode else check(header("postgres") + body)
    )
    assert errors[0].code == "PIE-S2103"
    assert "window(order by ...)" in errors[0].message
    assert OPEN in errors[0].message
    assert errors[0].suggestion is None


@pytest.mark.parametrize("project_mode", [False, True])
def test_a_projection_cannot_restore_a_key_lost_in_a_join(
    tmp_path: Path, project_mode: bool
) -> None:
    join = JOINED.replace("query q", "query p").replace(
        "ev.nr == b.nr", "ev.grp == b.grp"
    )
    body = (
        join
        + "    select:\n        nr = ev.nr\n        m = b.m\n\n"
        + SELECT.replace("from ev", "from p").format("m.shift(2)")
    )
    errors = (
        in_project(tmp_path, body) if project_mode else check(header("postgres") + body)
    )
    assert errors[0].code == "PIE-S2103"
    assert "lag(m, 2) window(order by ...)" in errors[0].message
    assert errors[0].suggestion is None


@pytest.mark.parametrize("project_mode", [False, True])
@pytest.mark.parametrize(
    "written",
    [
        "max(t, key=str.strip)",
        "min(t, key=ord)",
        "max(t, key=hash)",
        "min(t, key=str.casefold)",
        "max(t, key=missing)",
        "max(t, key=other.m)",
        "min(t, key=abs)",
    ],
)
def test_an_order_cannot_use_a_callable_as_a_field(
    tmp_path: Path, project_mode: bool, written: str
) -> None:
    body = GROUP.format(written)
    errors = (
        in_project(tmp_path, body) if project_mode else check(header("postgres") + body)
    )
    assert errors[0].code == "PIE-P1000"
    assert "row_number() window(order by ..." in errors[0].message
    assert "first(" not in errors[0].message
    if "casefold" in written:
        assert "`str.casefold` turns `ß` into `ss`" in errors[0].message
    else:
        assert "supply an expression for the key" in errors[0].message
    assert errors[0].suggestion is None


@pytest.mark.parametrize("case", CASES, ids=case_id)
def test_a_message_names_the_way_of_a_python_word(case: Case) -> None:
    error = first_error(written(case))

    assert case.way in error.message
    # A way that leaves something open is no suggestion.
    if "..." in case.way:
        assert error.suggestion is None
    else:
        assert error.suggestion is not None, error.message
        assert error.message.rstrip(".").endswith(error.suggestion.rstrip("."))
        assert case.way in error.suggestion


@pytest.mark.parametrize("case", [case for case in CASES if program(case)], ids=case_id)
def test_the_way_compiles_on_each_target_that_the_message_does_not_leave_out(
    tmp_path: Path, case: Case
) -> None:
    text = first_error(written(case)).message
    # Two ways may stand in one message; "(not on X)" follows the one that X does not take.
    after = text[text.index(case.way) + len(case.way) :]
    left_out = re.match(r"[^`]*`?[^`]*\(not on ([\w, ]+?)(?:, which [^)]*)?\)", after)

    found = {
        target for target in project.TARGETS if refused(tmp_path, target, program(case))
    }

    assert {NAMES[target] for target in found} == (
        set(re.split(", | and ", left_out[1])) if left_out else set()
    ), text


def words_of_the_table() -> set[str]:
    """Each word of the table in the compiler; its lists of types are no words."""
    text = (
        TABLE.read_text(encoding="utf-8")
        .split("pub const WORDS", 1)[1]
        .split("\n];", 1)[0]
    )
    lists = re.findall(r"&\[((?:\s*\"(?:[^\"\\]|\\.)*\",?)+)\s*\]", text)
    words = {
        word.replace('\\"', '"')
        for each in lists
        for word in re.findall(r"\"((?:[^\"\\]|\\.)*)\"", each)
    }
    return words - {"", "Text", "Float", "Decimal", "Bool", "Int", "Date", "Timestamp"}


def test_every_call_of_the_table_names_its_way() -> None:
    cased = {case.words for case in CASES}
    # A word with a space or a sign is no call, so it needs a case.
    assert {
        word for word in words_of_the_table() - cased if not word.isidentifier()
    } <= {
        "np.where",
        "re.findall",
        "re.split",
        "re.sub",
        "date.today",
        "datetime.utcnow",
        "statistics.pstdev",
        "statistics.pvariance",
    }
    # One row holds the siblings of a word with a case.
    calls = {
        word for word in words_of_the_table() - cased if re.fullmatch(r"[\w.]+", word)
    }
    # Pietto's own names are words in capitals only.
    own = {
        "collect",
        "concat",
        "second",
        "now",
        "variance",
        "stddev",
        "pvariance",
        "pstdev",
    }
    own |= {"unnest", "list"}
    silent = []
    for word in sorted(
        calls - own - {"rolling", "while", "except", "finally", "elif", "else"}
    ):
        error = first_error(header("postgres") + SELECT.format(f"{word}(m)"))
        if error.code != "PIE-S2103" or error.suggestion is None:
            silent.append((word, error.message))

    assert silent == []


@pytest.mark.parametrize(
    ("written", "way"),
    [
        ("grp.lower()", "write `lower(grp)`"),
        ('grp.str.replace("a", "x")', 'write `replace(grp, "a", "x")`'),
        ("ev.grp.upper()", "write `upper(ev.grp)`"),
        ("m.stddev()", "write `stddev(Float(m))` (not on SQLite)"),
    ],
)
def test_a_method_is_written_as_the_function(written: str, way: str) -> None:
    error = first_error(header("postgres") + SELECT.format(written))

    assert error.suggestion == way
    assert error.message.endswith(f"; {way}")


@pytest.mark.parametrize(
    ("written", "way"),
    [
        ('t.startswith("b", 1)', 'write `starts_with(t, "b")`; it leaves out `1`'),
        (
            't.endswith("b", 0, m + 1)',
            'write `ends_with(t, "b")`; it leaves out the other arguments',
        ),
        ('t.count("a", 0, 3)', "; it leaves out `0` and `3`"),
        ("t.lower(1)", "write `lower(t)`; it leaves out `1`"),
        ("n.max(0)", "write `max(n)`; it leaves out `0`"),
        ("datetime.now(t)", "; it leaves out `t`"),
        ("t.size()", "; it leaves out `t`"),
        ('t.startswith(("a", "b"), 1)', "; it leaves out `1`"),
        ('t.endswith(("a", "b"), 0, m)', "; it leaves out `0` and `m`"),
        ("f.round(2, 3)", "; it leaves out `3`"),
        ("n.diff(1, 0)", "; it leaves out `0`"),
        ("str(m, 3)", "write `Text(m)`; it leaves out `3`"),
        ("f.round(12)", "write `round(f)` (not on SQLite); it leaves out `12`"),
        (
            'max(m, key=n, default="x")',
            '(not on MySQL); it leaves out `default="x"`',
        ),
    ],
)
def test_a_way_says_what_it_leaves_out(written: str, way: str) -> None:
    error = first_error(header("postgres") + GROUP.format(written))

    assert error.suggestion is not None
    assert error.suggestion.rstrip(".").endswith(way)


@pytest.mark.parametrize(
    ("written", "way"),
    [
        ("grp.replace(kind, upper(kind))", "write `replace(grp, kind, ...)`"),
        ("grp.substr(2)", "write `substr(grp, 2, ...)`"),
        ("t.startswith(upper(grp))", "write `starts_with(t, ...)`"),
        ("np.clip(None, 1, 5)", "write `min(max(..., 1), 5)`"),
    ],
)
def test_a_way_with_a_gap_is_in_the_message_alone(written: str, way: str) -> None:
    error = first_error(header("postgres") + SELECT.format(written))

    assert error.message.endswith(f"; {way}")
    assert error.suggestion is None


@pytest.mark.parametrize(
    ("written", "note"),
    [
        ("float(b)", "None counts as False"),
        ("int(b)", "None counts as False"),
        ("str(b)", "None counts as False"),
        ("sign(f)", "0 for None"),
        ("n ** -1", "no function for this power"),
        ("f ** 0.5", "no function for this power"),
        ("2 ** n", "no function for this power"),
        ("pow(n, 3, 7)", "no function for a modular power"),
    ],
)
def test_a_way_explains_the_difference_in_value(written: str, note: str) -> None:
    error = first_error(header("postgres") + SELECT.format(written))
    assert note in error.message


@pytest.mark.parametrize("method", ["weekday", "date", "isoweekday", "time"])
def test_an_instant_needs_a_zone_for_calendar_methods(method: str) -> None:
    source = header("postgres").replace("ts: Timestamp", "ts: Instant")
    error = first_error(source + SELECT.format(f"ts.{method}()"))
    assert 'choose a zone first, such as `local(ts, "UTC")`' in error.message


OPEN = "the order has to end in a unique key"


@pytest.mark.parametrize(
    ("keys", "nullable", "written", "way"),
    [
        (KEYS, "", "m.cumsum()", "sum(m) window(order by nr)"),
        ("    ev_ts = unique(usr, ts)\n", "", "m.cumsum()", "window(order by usr, ts)"),
        (
            "    ev_ts = unique(usr, ts)\n",
            "",
            "reversed(m)",
            "order by usr desc, ts desc",
        ),
        # Rows with None in a unique key may tie.
        (KEYS, "nr", "m.cumsum()", "window(order by usr, ts)"),
        ("", "", "m.cumsum()", None),
        ("    ev_nr = unique(nr)\n", "nr", "m.cumsum()", None),
        # The parser reads the key where the file declares the source and its shape.
        (KEYS, "", "m.rolling(3).sum()", "window(order by nr rows"),
        (KEYS, "nr", "m.rolling(3).sum()", "window(order by usr, ts rows"),
        ("", "", "m.rolling(3).sum()", None),
    ],
)
def test_an_order_ends_in_a_unique_key_that_the_shape_has(
    keys: str, nullable: str, written: str, way: str | None
) -> None:
    source = header("postgres").replace(KEYS, keys)
    if nullable:
        source = source.replace(
            f"    {nullable}: Int\n", f"    {nullable}: Int | None\n"
        )

    error = first_error(source + SELECT.format(written))

    if way is None:
        assert "order by ..." in error.message
        assert error.message.rstrip(".").endswith(OPEN)
        assert error.suggestion is None
    else:
        assert error.suggestion is not None
        assert way in error.suggestion


@pytest.mark.parametrize("project_mode", [False, True])
def test_first_is_named_with_a_key_over_the_rows_of_a_source_only(
    tmp_path: Path, project_mode: bool
) -> None:
    """`first` reads one source: a query has no key that it could end in, and a JOIN no `first`."""
    group = "    group by {0}\n    select:\n        {0}\n        v = max({1})\n"
    read = "query p:\n    from ev\n    select:\n        nr\n        grp\n        t\n\n"
    found = []
    for number, body in enumerate(
        [
            "query q:\n    from ev\n" + group.format("grp", "t"),
            read + "query q:\n    from p\n" + group.format("grp", "t"),
            JOINED + group.format("b.grp", "b.t"),
        ]
    ):
        errors = (
            in_project(tmp_path / str(number), body)
            if project_mode
            else check(header("postgres") + body)
        )
        found.append([(item.code, item.suggestion) for item in errors])
        assert ("order by t desc, ...)" in errors[0].message) == (number == 1)

    way = "write `first(t, order by t desc, nr)` (not on MySQL)"
    assert found == [[("PIE-S2314", way)], [("PIE-S2314", None)], [("PIE-S2314", None)]]


@pytest.mark.parametrize(
    ("test", "way"),
    [
        ('type ~ "^a"', 'matches(type, "^a")'),
        ('ev.when !~ "^a"', 'not matches(ev.when, "^a")'),
        ('source ~~ "a%"', 'source like "a%"'),
        # An alias is read as its type, and an enum is neither true nor false.
        ("total is True", "coalesce(total, 0) != 0"),
        ("flag is true", "coalesce(flag, False)"),
        ("state is True", "state == ..."),
        ('state.startswith(("a", "b"))', 'starts_with(..., "a")'),
        ('label.startswith("a")', 'starts_with(label, "a")'),
        ("total.clip(0, 5) > 1", "min(max(total, 0), 5)"),
        # The fields behind one that is named `shape` belong to the same shape.
        ("nr is True", "coalesce(nr, 0) != 0"),
    ],
)
def test_a_message_knows_the_names_and_types_of_the_file(test: str, way: str) -> None:
    source = (
        "type Pence = Cents\ntype Cents = Int\ntype Flag = Bool\n"
        "type Label = Name\ntype Name = Text\n\n"
        "enum State: open, closed\n\nshape Ev:\n    shape: Text\n    type: Text\n"
        "    source: Text\n    when: Text\n    nr: Int\n    total: Pence | None\n"
        "    flag: Flag | None\n    state: State\n    label: Label | None\n\n"
        f"source ev: Ev = {CONNECTORS['postgres']}\n\n"
    )

    error = first_error(source + WHERE.format(test))

    assert f"`{way}" in error.message
    if "..." not in way:
        fixed = test.replace("total.clip(0, 5)", way) if "clip" in test else way
        assert check(source + WHERE.format(fixed)) == ()


@pytest.mark.parametrize(
    "place",
    [
        "shape Other:\n    n: Int | None\n    ok = check({})\n",
        "model ev:\n    many = sum(1 if {} else 0)\n",
    ],
)
def test_a_message_reads_the_fields_of_its_own_declaration(place: str) -> None:
    """The last `from` before it belongs to a query whose rows have another field of the name."""
    before = (
        header("postgres") + "shape Flag:\n    n: Bool | None\n\n"
        f"source flags: Flag = {CONNECTORS['postgres']}\n\n"
        "query seen:\n    from flags\n    select n\n\n"
    )
    way = "coalesce(n, 0) != 0"

    error = first_error(before + place.format("n is True"))

    assert f"write `{way}`" in error.message
    assert check(before + place.format(way)) == ()


def test_a_message_knows_the_fields_behind_a_parenthesis_in_column_0() -> None:
    """Such a line, which `pietto fmt` keeps, begins no declaration."""
    query = "query q:\n    from ev\n    where any(\n        o.b for o in ev\n) and {}\n    select nr\n"
    way = 'starts_with(t, "a") or starts_with(t, "b")'

    error = first_error(header("postgres") + query.format('t.startswith(("a", "b"))'))

    assert error.message.endswith(f"Write `{way}`.")
    assert check(header("postgres") + query.format(f"({way})")) == ()


def test_a_message_names_no_type_of_an_alias_that_has_none() -> None:
    source = (
        "type Price = Cents\ntype Cents = Price\n\n"
        "shape Ev:\n    nr: Int\n    price: Price | None\n\n"
        f"source ev: Ev = {CONNECTORS['postgres']}\n\n"
    )

    cycle, error = check(source + SELECT.format("price.sum()"))

    assert cycle.code == "PIE-S2003"
    assert error.message == "Unknown function: price.sum; write `sum(price)`"


@pytest.mark.parametrize("name", ["time", "date", "np", "str"])
def test_a_let_with_the_name_of_a_module_is_a_value(name: str) -> None:
    body = SELECT.format(f"{name}.strip()").replace(
        "select:", f"let {name} = lower(t)\n    select:"
    )

    error = first_error(header("postgres") + body)

    assert error.message == (
        f"Unknown function: {name}.strip; write `trim({name})`, which takes the spaces from both ends"
    )


@pytest.mark.parametrize("start", ["0", "0.0", "5", "None"])
def test_only_a_zero_start_is_the_sum_itself(start: str) -> None:
    error = first_error(header("postgres") + GROUP.format(f"sum(n, {start})"))

    assert error.code == "PIE-S2309"
    if start in ("0", "0.0"):
        assert error.suggestion == "a total that starts at 0 is `sum(n)`"
    else:
        assert error.suggestion is None


def test_a_function_in_capitals_is_written_in_lowercase() -> None:
    """The way of a method is none for the function of its name."""
    for word in ("COUNT", "FIRST", "SUM"):
        error = first_error(header("postgres") + GROUP.format(f"{word}(m)"))
        assert error.message == (
            f"Unknown function: {word}; write `{word.lower()}(...)` in lowercase"
        )


def test_a_function_of_the_program_hides_the_word() -> None:
    declared = "def strip(x: Text) -> Text:\n    return trim(x)\n\n"

    assert check(header("postgres") + declared + SELECT.format("strip(grp)")) == ()
    error = first_error(header("postgres") + declared + SELECT.format("grp.strip()"))
    assert error.message == "Unknown function: grp.strip; write `strip(grp)`"


def test_a_function_of_another_module_hides_the_word(tmp_path: Path) -> None:
    root = project.write(
        tmp_path / "project",
        {
            "text.pietto": (
                "def strip(x: Text) -> Text:\n    return trim(x)\n\nexport (def strip)\n"
            ),
            "main.pietto": header("postgres") + SELECT.format("strip(grp)"),
        },
        {},
    )

    (error,) = diagnostics_of(
        cli.run("check", "--project", str(root), "--format", "json").json
    )
    assert "import it with from " in error.message
    assert "trim" not in error.message


def in_project(tmp_path: Path, body: str) -> tuple[Diagnostic, ...]:
    """What the check of the project of `body` says."""
    source = header("postgres") + body
    tmp_path.mkdir(exist_ok=True)
    root = project.write(tmp_path / "project", {"main.pietto": source}, {})
    run = cli.run("check", "--project", str(root), "--format", "json")
    return diagnostics_of(run.json)


@pytest.mark.parametrize(
    ("test", "way"),
    [
        ('"a" in t', 'contains(t, "a")'),
        ('"a" not in t', 'not contains(t, "a")'),
    ],
)
def test_a_project_names_contains_for_a_part_of_a_text(
    tmp_path: Path, test: str, way: str
) -> None:
    (error,) = in_project(tmp_path, WHERE.format(test))

    assert (error.code, error.message) == (
        "PIE-S2301",
        f"Unknown relation: t; `in` tests a list or a query: write `{way}` for a part of a "
        "text",
    )


@pytest.mark.parametrize(
    ("body", "messages"),
    [
        (SELECT.format("ts.year"), ["ts.year; write `year(ts)`"]),
        (SELECT.format("ev.ts.dt.year"), ["ev.ts.dt.year; write `year(ev.ts)`"]),
        (
            "query q:\n    from ev\n    group by ts.year\n    select:\n        n = count()\n",
            ["ts.year; write `year(ts)`"],
        ),
        *(
            (JOINED + clause, ["b.ts.year; write `year(b.ts)`"])
            for clause in (
                "    let y = b.ts.year\n    select:\n        x = ev.nr\n        y\n",
                "    select:\n        x = rank() window(order by b.ts.year)\n",
                "    where b.ts.year == 2026\n    select:\n        x = ev.nr\n",
                "    select:\n        x = b.ts.year\n",
                "    select:\n        x = max(b.ts.year)\n",
                "    select:\n        x = ev.nr\n    order by b.ts.year\n",
            )
        ),
        (
            GROUP.format("count()") + "    having len(group) > 1\n",
            ["group; the number of rows of a group is `count()`"],
        ),
        (
            JOINED
            + "    group by b.grp\n    select:\n        b.grp\n        n = len(group)\n",
            ["group; the number of rows of a group is `count()`"],
        ),
    ],
)
def test_a_read_of_no_field_names_its_way_once_in_both_modes(
    tmp_path: Path, body: str, messages: list[str]
) -> None:
    for found in (check(header("postgres") + body), in_project(tmp_path, body)):
        assert [(item.code, item.message) for item in found] == [
            ("PIE-S2102", f"Unknown field: {message}") for message in messages
        ]


@pytest.mark.parametrize("written", ['kind or "view"', 'day or "2026-01-01"', "0 or b"])
def test_no_way_stands_where_no_value_is_a_default(written: str) -> None:
    """`coalesce` takes values of one type, and an enum and a Date have no literal there."""
    enum = "enum Kind:\n    view\n    buy\n\n"
    source = (enum + header("postgres")).replace("kind: Text", "kind: Kind | None")

    error = first_error(source + SELECT.format(written))

    assert (error.message, error.suggestion) == (
        "Invalid operands for operator or: expected Bool operands",
        None,
    )


def test_the_braces_of_a_set_over_several_lines_are_one_error() -> None:
    body = WHERE.format('kind in {\n        "a",\n        "b"\n    }')

    (error,) = check(header("postgres") + body)

    assert (error.code, error.message) == (
        "PIE-P1005",
        'Unexpected \'{\'. Write the values in parentheses, `kind in ("a", "b")`.',
    )


@pytest.mark.parametrize(
    ("test", "reason"),
    [
        ('day == "2026-02-30"', '"2026-02-30" is no day: February 2026 has 28 days'),
        ('"2024-02-30" < day', '"2024-02-30" is no day: February 2024 has 29 days'),
        ('ts >= "2026-06-31"', '"2026-06-31" is no day: June 2026 has 30 days'),
        (
            'ts >= "2026-02-29 10:00:00"',
            '"2026-02-29" is no day: February 2026 has 28 days',
        ),
        (
            'day == "2026-13-01"',
            '"2026-13-01" is no day: a year has the months 1 to 12',
        ),
        ('day == "2026-04-00"', '"2026-04-00" is no day: April 2026 has 30 days'),
        ('day in ("2026-02-01", "2026-02-30")', "February 2026 has 28 days"),
        ('"2026-02-01" <= day < "2026-02-30"', "February 2026 has 28 days"),
    ],
)
def test_a_written_day_that_does_not_exist_is_an_error_in_both_modes(
    tmp_path: Path, test: str, reason: str
) -> None:
    source = header("postgres") + WHERE.format(test)
    root = project.write(tmp_path / "project", {"main.pietto": source}, {})
    in_project = cli.run("check", "--project", str(root), "--format", "json").json

    for (error,) in (check(source), diagnostics_of(in_project)):
        assert error.code == "PIE-S2105"
        assert error.message.startswith("Invalid operands for operator ")
        assert error.message.endswith(reason)


@pytest.mark.parametrize(
    "test",
    [
        'day == "2024-02-29"',
        'ts >= "2026-02-28 00:00:00"',
        # No day of the calendar is read in a Text or an unfinished date.
        't == "2026-02-30"',
        'day >= "2026-2-3"',
    ],
)
def test_other_written_texts_stay_as_they_were(test: str) -> None:
    assert check(header("postgres") + WHERE.format(test)) == ()


@pytest.mark.parametrize(
    ("body", "code", "message"),
    [
        (
            "query q {\n    from ev\n    select nr\n}\n",
            "PIE-P1005",
            "Braces are not supported as Pietto block delimiters.",
        ),
        *(
            (
                WHERE.format(test),
                "PIE-P1000",
                "Compare with `==`; `=` only names a select output, a let binding or a type "
                "argument.",
            )
            for test in ("m = 1", "NOT (m = 1)")
        ),
        (
            "query q:\n    from ev\n    -- a note\n    select nr\n",
            "PIE-P1000",
            "Comments start with `#`.",
        ),
        *(
            (
                SELECT.format(text),
                "PIE-P1000",
                'A text stands on one line between `"`; a comment starts with `#`.',
            )
            for text in ("'''a'''", "''''''", '"""a "b" c"""')
        ),
    ],
)
def test_other_habits_keep_their_messages(body: str, code: str, message: str) -> None:
    error = first_error(header("postgres") + body)

    assert error.code == code
    assert error.message.endswith(message)


# What SQL's habits write, and the program that was meant.
HABITS = [
    (SELECT, "1 if m > 1 AND b else 0", "1 if m > 1 and b else 0"),
    (
        SELECT,
        '1 if kind = "a" OR m = 2 ELSE 0',
        '1 if kind == "a" or m == 2 else 0',
    ),
    (SELECT, "1 if n IS NOT NULL else 0", "1 if n is not None else 0"),
    (
        SELECT,
        '1 if m NOT IN (1, 2) AND (kind = "a") else 0',
        '1 if m not in (1, 2) and (kind == "a") else 0',
    ),
    (
        SELECT,
        "1 if any(u.nr = ev.nr for u IN us) else 0",
        "1 if any(u.nr == ev.nr for u in us) else 0",
    ),
    (
        SELECT,
        "rank() WINDOW(PARTITION BY kind ORDER BY nr DESC)",
        "rank() window(partition by kind order by nr desc)",
    ),
    (GROUP, 'sum(1 if kind = "a" else 0)', 'sum(1 if kind == "a" else 0)'),
    (
        GROUP,
        "sum(o.m FOR o IN group IF o.m = 1)",
        "sum(o.m for o in group if o.m == 1)",
    ),
    (
        WHERE,
        "any(u.nr = ev.nr AND u.n IS NULL FOR u IN us)",
        "any(u.nr == ev.nr and u.n is None for u in us)",
    ),
    (
        WHERE,
        "any((u.nr = ev.nr) AND (u.m = 1 OR u.b) for u IN us)",
        "any((u.nr == ev.nr) and (u.m == 1 or u.b) for u in us)",
    ),
    (WHERE, '(kind = "a")', '(kind == "a")'),
    (WHERE, "(m =< 5 OR m => 9) AND b", "(m <= 5 or m >= 9) and b"),
    # The parentheses of a `check` hold a test, too.
    *(
        (
            FILE,
            f"shape S:\n    m: Int\n    c = check({habit})\n",
            f"shape S:\n    m: Int\n    c = check({meant})\n",
        )
        for habit, meant in (("m => 1", "m >= 1"), ("m = 1", "m == 1"))
    ),
    (
        FILE,
        "change c:\n    ALTER TABLE ev RENAME COLUMN m TO k\n",
        "change c:\n    alter table ev rename column m to k\n",
    ),
]


@pytest.mark.parametrize(("clause", "habit", "meant"), HABITS)
def test_each_hint_written_where_it_stands_leads_to_the_program_that_was_meant(
    clause: str, habit: str, meant: str
) -> None:
    head = header("postgres") + 'source us: Ev = postgres.table("app.us")\n\n'
    source = head + clause.format(habit)
    for _ in range(10):
        errors = [item for item in check(source) if item.severity == "error"]
        if not errors:
            break
        lines = source.split("\n")
        place, message = errors[0].located, errors[0].message
        line = lines[place.line - 1]
        # The message names the word at fault, which can stand behind the place.
        named = re.search(r"'(.+?)'", message)
        assert named, message
        start = line.index(named[1], place.column - 1)
        # A word takes the place of the same letters, `None` that of `NULL`, `<=` that of `=<`.
        word = re.search(r"[Ww]rite `([^`]+)`\.$", message)
        assert word or "Compare with `==`" in message, message
        right, end = (word[1], start + len(word[1])) if word else ("==", start + 1)
        lines[place.line - 1] = line[:start] + right + line[end:]
        source = "\n".join(lines)

    assert source == head + clause.format(meant)


def test_a_doubled_quote_is_a_quote_in_the_text() -> None:
    suggestion = first_error(header("postgres") + SELECT.format("'it''s'")).suggestion
    assert suggestion is not None
    way = suggestion[suggestion.index("write `") + len("write `") : -len("`.")]

    assert "'it''s'" in sql(header("postgres") + SELECT.format(way))["q"]
    # A change takes the same spelling.
    change = f"change c:\n    insert into ev:\n        kind = {way}\n"
    assert check(header("postgres") + change) == ()


def test_the_way_of_a_python_import_is_an_import(tmp_path: Path) -> None:
    (way,) = re.findall(r"`(from [^`]+)`", first_error("import names\n").message)
    named = header("postgres").replace("source ev:", "source name:")
    named += "export source name\n"
    query = "\n\nquery q:\n    from name\n    select nr\n"
    root = cli.project(tmp_path, {"file.pietto": named, "main.pietto": way + query})

    assert cli.run("check", "--project", str(root), "--format", "json").codes == []
    # An item without its kind is none.
    unnamed = first_error(way.replace("source ", "") + query)
    assert unnamed.message.startswith("Missing 'type', 'enum', 'shape', 'source', ")


@pytest.mark.parametrize(
    ("written", "omitted"),
    [
        ("n.nlargest(2)", "`2`"),
        ('n.nlargest(6, "last")', '`6` and `"last"`'),
        ('ev.nlargest(3, "m", "all")', '`3` and `"all"`'),
        ("heapq.nlargest(0, n)", "`0`"),
        ("n.rolling(3, 2)", "`2`"),
        ("n.rolling(3, 2).sum(1)", "`2` and `1`"),
        ("n.rolling(3).mean(1)", "`1`"),
        ("n.rolling(3).min(1)", "`1`"),
        ("n.rolling(3).max(1)", "`1`"),
        ("n.rolling(3).count(1)", "`1`"),
        ("n.rolling(3).sum(None)", "`None`"),
        ("n.rolling(3).std(ddof=1)", "`ddof=1`"),
        ("np.argmax(m, 0)", "`0`"),
        ("argmin(kind, m, 1)", "`1`"),
        ("np.std(n, 0)", "`0`"),
        ("n.nunique(True)", "`True`"),
        ('quantiles(m, n=4, method="exclusive")', '`method="exclusive"`'),
        ("qcut(m, labels=False, q=4)", "`labels=False`"),
        ('",".join(kind, 3)', "`3`"),
        ('",".join([grp, kind], 3)', "`3`"),
        ("day.isocalendar(1).week", "`1`"),
        ("sum([m, usr], 1)", "`1`"),
        ("m.isin([1, 2], 3)", "`3`"),
    ],
)
def test_advice_names_unused_arguments(written: str, omitted: str) -> None:
    error = first_error(header("postgres") + SELECT.format(written))
    assert error.suggestion is not None, error.message
    assert error.suggestion.rstrip(".").endswith(f"; it leaves out {omitted}")


@pytest.mark.parametrize("function", ["max", "min"])
@pytest.mark.parametrize("options", ['key=len, default="x"', 'default="x", key=len'])
def test_key_and_default_in_either_order(function: str, options: str) -> None:
    error = first_error(header("postgres") + GROUP.format(f"{function}(t, {options})"))
    assert error.suggestion is not None, error.message
    assert "row_number() window(order by len(t)" in error.suggestion
    assert error.suggestion.rstrip(".").endswith('; it leaves out `default="x"`')


@pytest.mark.parametrize("width", ["m", "5"])
def test_zfill_warns_that_a_sign_would_move(width: str) -> None:
    error = first_error(header("postgres") + SELECT.format(f"t.zfill({width})"))
    assert error.suggestion is not None
    assert "for a text without a sign" in error.suggestion


@pytest.mark.parametrize(
    "written", ["n.clip(None)", "n.clip(None, None)", "np.clip(n, None, None)"]
)
def test_clip_needs_at_least_one_bound(written: str) -> None:
    error = first_error(header("postgres") + SELECT.format(written))
    assert "neither bound is set" in error.message
    assert error.suggestion is None


@pytest.mark.parametrize(
    "written",
    [
        "grp.stddev()",
        "t.variance()",
        "t.pstdev()",
        "grp.pvariance()",
        "np.std(t)",
        "statistics.stdev(grp)",
        "b.var()",
        "day.stddev_pop()",
        "t.sum()",
        "b.min()",
        "day.avg()",
        "sum_if(day, b)",
    ],
)
def test_a_method_cannot_aggregate_a_known_wrong_type(written: str) -> None:
    error = first_error(header("postgres") + GROUP.format(written))
    assert error.code == "PIE-S2103"
    assert "cannot aggregate a value of type" in error.message
    assert error.suggestion is None


@pytest.mark.parametrize(
    "written",
    [
        "day + timedelta(days=1, hours=2)",
        "day - relativedelta(months=2, seconds=1)",
        "day + timedelta(weeks=9223372036854775807, days=2)",
        "day + timedelta(weeks=2000000, days=2)",
        "day - relativedelta(months=-9223372036854775808)",
        "ts + timedelta(seconds=0.0000001)",
        "ts + timedelta(hours=d)",
        "m + timedelta(weeks=2, days=1)",
        "day + timedelta(weeks=1, days=t)",
        "missing + timedelta(weeks=1, days=2)",
    ],
)
def test_a_duration_needs_a_matching_time_and_units(written: str) -> None:
    error = first_error(header("postgres") + SELECT.format(written))
    assert "a Date moves by whole days or months" in error.message
    assert error.suggestion is None


@pytest.mark.parametrize(
    "written",
    [
        "t.zfill(2147483648)",
        "t.rjust(2147483648)",
        "t.ljust(2147483648)",
        "t.center(2147483648)",
        "n.shift(9223372036854775808)",
        "n.diff(-9223372036854775808)",
        "m.pct_change(9223372036854775808)",
    ],
)
def test_no_target_can_use_an_oversize_argument(written: str) -> None:
    error = first_error(header("postgres") + SELECT.format(written))
    assert "..." in error.message
    assert error.suggestion is None


@pytest.mark.parametrize(
    ("written", "way", "excluded"),
    [
        ("n.shift(2147483648)", "lag(n, 2147483648) window(order by nr)", "postgres"),
        (
            "n.diff(-2147483648)",
            "n - lead(n, 2147483648) window(order by nr)",
            "postgres",
        ),
        (
            "n.pct_change(2147483648)",
            "Float(n) / lag(n, 2147483648) window(order by nr) - 1.0",
            "postgres",
        ),
        ("t.zfill(257)", 'lpad(t, 257, "0")', "sqlite"),
        ('t.rjust(2147483647, "*")', 'lpad(t, 2147483647, "*")', "sqlite"),
    ],
)
def test_a_target_with_a_smaller_limit_is_named(
    tmp_path: Path, written: str, way: str, excluded: str
) -> None:
    error = first_error(header("postgres") + SELECT.format(written))
    assert error.suggestion is not None
    assert way in error.suggestion
    assert f"(not on {NAMES[excluded]})" in error.suggestion
    assert {t for t in project.TARGETS if refused(tmp_path, t, SELECT.format(way))} == {
        excluded
    }


@pytest.mark.parametrize(
    ("written", "way"),
    [
        ('t.startswith("...")', 'starts_with(t, "...")'),
        ('t.endswith("x...y")', 'ends_with(t, "x...y")'),
        ('ev.t.startswith("...")', 'starts_with(ev.t, "...")'),
        ('t.replace("...", "a")', 'replace(t, "...", "a")'),
        ('t.startswith(("...", "x"))', 'starts_with(t, "...") or starts_with(t, "x")'),
        ('"..." in t', 'contains(t, "...")'),
    ],
)
def test_dots_in_a_literal_are_no_gap(tmp_path: Path, written: str, way: str) -> None:
    body = SELECT.format(written)
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert error.suggestion is not None, error.message
        assert way in error.suggestion
    for target in project.TARGETS:
        assert not refused(tmp_path, target, SELECT.format(way))


@pytest.mark.parametrize(
    ("written", "reason"),
    [
        ("m.clip(None, n)", "pandas keeps the value"),
        ("m.clip(n, None)", "pandas keeps the value"),
        ("m.clip(n)", "pandas keeps the value"),
        ("clip(m, n, 5)", "pandas keeps the value"),
        ("numpy.clip(m, 1, n)", "pandas keeps the value"),
        ("np.clip(m, None, f)", "same comparable type"),
        ("f.clip(m, None)", "same comparable type"),
        ("n.clip(None, 9223372036854775808)", "range of Int"),
        ("m.clip(-9223372036854775809, None)", "range of Int"),
        ("b.diff(0)", "subtract"),
        ("diff(t, -0)", "subtract"),
        ("t.diff()", "subtract"),
        ("b.pct_change(+0)", "divide"),
        ("pct_change(day, 0)", "divide"),
        ("ts.pct_change(-1)", "divide"),
        ('m.startswith("...")', "Text"),
        ('n.str.endswith("...")', "Text"),
        ('startswith(m, "...")', "Text"),
        ("endswith(t, n)", "Text"),
        ('b.str.contains("...")', "Text"),
        ('regexp_matches(m, "...")', "Text"),
        ("regexp_matches(m)", "Text"),
        ('wrong.t.startswith("...")', "Text"),
        ('re.search("...", n)', "Text"),
        ('re.match("...", n)', "Text"),
        ('re.fullmatch("...", n)', "Text"),
        ("wrong.m.clip(None, 5)", "min(..., 5)"),
        ("wrong.m.diff(0)", "lag(..., 0)"),
        ('day.removeprefix("...")', "Text"),
        ('t.replace("...", n)', "Text"),
        ('n.replace("...", "a")', "Text"),
        ('n.startswith(("...", "a"))', "starts_with(...,"),
        ('t.endswith(("...", n))', "ends_with(t, ...)"),
    ],
)
def test_an_unusable_operand_keeps_the_way_out_of_suggestions(
    tmp_path: Path, written: str, reason: str
) -> None:
    body = SELECT.format(written)
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert reason in error.message
        assert error.suggestion is None


@pytest.mark.parametrize(
    ("value", "call", "reason"),
    [
        ("lower(t)", "z.stddev()", "type Text"),
        ("upper(t)", "z.variance()", "type Text"),
        ("trim(t)", "statistics.stdev(z)", "type Text"),
        ("len(t)", "z.stddev()", "numeric field"),
        ("len(t)", "np.var(z)", "numeric field"),
        ("Float(len(t))", "z.pstdev()", "numeric field"),
        ("abs(m)", "z.pvariance()", "numeric field"),
        ("f", "z.variance()", "numeric field"),
        ("len(t)", "z.sum()", "numeric field"),
        ("abs(m)", "z.avg()", "numeric field"),
        ("round(d, 2)", "z.mean()", "numeric field"),
    ],
)
def test_aggregate_advice_checks_the_expression_under_a_let(
    tmp_path: Path, value: str, call: str, reason: str
) -> None:
    body = GROUP.replace("    group by", f"    let z = {value}\n    group by").format(
        call
    )
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert error.code == "PIE-S2103"
        assert reason in error.message
        assert error.suggestion is None


@pytest.mark.parametrize(
    ("call", "way"),
    [
        ("max_by(z, nr)", "first(..., order by nr desc, nr)"),
        ("arg_min(nr, z)", "first(nr, order by ..., nr)"),
        ("any_value(z)", "first(..., order by nr)"),
        ("z.last()", "last(..., order by nr)"),
        ("max(z)", "first(..., order by ... desc, nr)"),
        ("z.min()", "first(..., order by ..., nr)"),
    ],
)
def test_first_and_last_read_no_computed_let(
    tmp_path: Path, call: str, way: str
) -> None:
    clause = GROUP.replace("    group by", "    let z = {}\n    group by")
    # `max` and `min` take a number themselves.
    field = "grp" if call in ("max(z)", "z.min()") else "m"
    computed = "lower(grp)" if field == "grp" else "m * 2"
    for value, named in [(computed, way), (field, way.replace("...", "z"))]:
        body = clause.format(value, call)
        for error in (
            first_error(header("postgres") + body),
            in_project(tmp_path, body)[0],
        ):
            assert f"`{named}` (not on MySQL)" in error.message
            assert (error.suggestion is None) == ("..." in named)
    # A `let` of a field reads as that field.
    assert check(header("postgres") + clause.format(field, named)) == ()
    wrong = check(header("postgres") + clause.format(computed, named))
    assert wrong[0].code in ("PIE-S2104", "PIE-S2315")


@pytest.mark.parametrize("project_mode", [False, True])
@pytest.mark.parametrize(
    ("call", "why", "order"),
    [
        ("max_by(b.m, b.nr)", "", "b.nr desc, ..."),
        ("arg_min(b.m)", "", "b.m, ..."),
        ("b.kind.max()", "", "b.kind desc, ..."),
        ("any_value(b.m)", "Pietto never picks an arbitrary row; ", "..."),
        ("b.m.first()", "the rows of a group have no order: ", "..."),
        ("b.m.last()", "the rows of a group have no order: ", "..."),
    ],
)
def test_the_rows_of_a_join_are_numbered_in_place_of_first_and_last(
    tmp_path: Path, project_mode: bool, call: str, why: str, order: str
) -> None:
    """`first` and `last` over JOIN rows are PIE-S2334, whose way this is."""
    group = (
        JOINED + "    group by ev.grp\n    select:\n        ev.grp\n        v = {}\n"
    )
    body = group.format(call)
    errors = (
        in_project(tmp_path, body) if project_mode else check(header("postgres") + body)
    )

    ends = "the reverse of an order" if "last" in call else "an order"
    assert errors[0].message.endswith(
        f"; {why}select `rn = row_number() window(partition by ... order by {order})` with the "
        f"group keys and {ends} that ends in fields that together are unique in each group, "
        "then keep the rows with `rn == 1` in another query that reads this one with `from`"
    )
    assert errors[0].suggestion is None
    numbered = JOINED + (
        "    select:\n        ev.grp\n        b.m\n"
        "        rn = row_number() window(partition by ev.grp order by b.nr desc)\n\n"
        "query first_rows:\n    from q\n    where rn == 1\n    select grp, m\n"
    )
    assert check(header("postgres") + numbered) == ()


def test_a_key_over_the_rows_of_a_join_names_no_first() -> None:
    body = JOINED + (
        "    group by ev.grp\n    select:\n        ev.grp\n        v = max(ev.kind, key=ev.m)\n"
    )

    error = first_error(header("postgres") + body)

    assert "`row_number() window(order by ... desc, ...)`" in error.message
    assert "first(" not in error.message and error.suggestion is None


@pytest.mark.parametrize(
    ("having", "way"),
    [
        ("mean(m) > 1", "write `avg(m)`"),
        (
            'ev.grp.startswith("a")',
            'for Text values write `starts_with(ev.grp, "a")`',
        ),
        ('ev.grp.contains("a")', 'for Text values write `contains(ev.grp, "a")`'),
    ],
)
def test_a_clause_that_knows_no_type_still_names_the_way(having: str, way: str) -> None:
    """A `having` reads the groups, whose row holds no type of `m` and no `ev.grp`."""
    source = header("postgres") + GROUP.format("count()") + "    having {}\n"

    error = first_error(source.format(having))

    assert error.message.endswith(f"; {way}")
    assert (error.suggestion is None) == way.startswith("for ")
    written = having.replace(having.partition(" > ")[0], way.split("`")[1])
    assert check(source.format(written)) == ()


@pytest.mark.parametrize(
    ("value", "way"),
    [("Float(m)", "stddev(z)"), ("m + 1", "stddev(Float(z))")],
)
def test_a_statistic_accepts_the_numeric_form_of_a_let(
    tmp_path: Path, value: str, way: str
) -> None:
    clause = GROUP.replace("    group by", f"    let z = {value}\n    group by")
    body = clause.format("z.stddev()")
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert error.suggestion == f"write `{way}` (not on SQLite)"
    assert check(header("postgres") + clause.format(way)) == ()
    for target in project.TARGETS:
        assert refused(tmp_path, target, clause.format(way)) == (target == "sqlite")


@pytest.mark.parametrize(
    ("call", "key", "order"),
    [
        ("max(t, key={})", "len", "len(t) desc"),
        ("min(m, key={})", "abs", "abs(m)"),
    ],
)
def test_a_key_function_can_share_its_name_with_a_field(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, call: str, key: str, order: str
) -> None:
    monkeypatch.setitem(FIELDS, key, "Int")
    body = GROUP.format(call.format(key))
    way = f"row_number() window(order by {order}, nr)"
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert error.code == "PIE-P1000"
        assert error.suggestion is not None and way in error.suggestion
        assert "first(" not in error.message
    for target in project.TARGETS:
        assert not refused(tmp_path, target, SELECT.format(way))

    qualified = GROUP.format(call.format(f"ev.{key}"))
    error = first_error(header("postgres") + qualified)
    assert error.suggestion is not None
    assert f"order by ev.{key}" in error.suggestion
    assert (
        check(header("postgres") + GROUP.format(error.suggestion.split("`")[1])) == ()
    )


@pytest.mark.parametrize("key", ["ord", "hash", "abs", "str.lower", "str.upper"])
@pytest.mark.parametrize("function", ["min", "max"])
def test_no_order_for_an_unsupported_key_function(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, key: str, function: str
) -> None:
    if "." not in key:
        monkeypatch.setitem(FIELDS, key, "Int")
    body = GROUP.format(f"{function}(t, key={key})")
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert error.code == "PIE-P1000"
        assert "row_number() window(order by ..." in error.message
        assert error.suggestion is None
        if key.startswith("str."):
            assert "Unicode" in error.message


@pytest.mark.parametrize(
    ("written", "omitted"),
    [
        ("n.rolling(4).sum().shift(5)", ("`shift(5)`",)),
        ("n.rolling(4).sum().shift(-1)", ("`shift(-1)`",)),
        ("n.rolling(3).sum(1).round(2)", ("`1`", "`round(2)`")),
        (
            "m.rolling(3, 2).mean(1).fillna(0).round(3)",
            ("`2`", "`1`", "`fillna(0)`", "`round(3)`"),
        ),
        ("n.rolling(4).max().shift(periods=5)", ("`shift(periods=5)`",)),
        ('",".join([grp, kind]).strip()', ("`strip()`",)),
    ],
)
def test_a_way_names_the_methods_after_the_call_it_uses(
    tmp_path: Path, written: str, omitted: tuple[str, ...]
) -> None:
    body = SELECT.format(written)
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert error.suggestion is not None, error.message
        assert "it leaves out" in error.suggestion
        for part in omitted:
            assert part in error.suggestion


def test_an_unfinished_rolling_chain_has_no_suggestion(tmp_path: Path) -> None:
    body = SELECT.format("n.rolling(4).sum().shift")
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert "the rest of the call" in error.message
        assert error.suggestion is None


@pytest.mark.parametrize(
    ("items", "excluded"),
    [
        ('"a", "b"', {"duckdb"}),
        ("'...', 'b'", {"duckdb"}),
        ('"a", grp', set()),
        ('kind, "b"', set()),
    ],
)
def test_duckdb_needs_a_field_in_a_joined_list(
    tmp_path: Path, items: str, excluded: set[str]
) -> None:
    body = SELECT.format(f'"...".join([{items}])')
    left, right = items.split(", ")
    way = f'concat({left}, "...", {right})'
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert error.suggestion is not None and way in error.suggestion
        assert ("(not on DuckDB)" in error.suggestion) == bool(excluded)
    assert {
        t for t in project.TARGETS if refused(tmp_path, t, SELECT.format(way))
    } == excluded


@pytest.mark.parametrize("items", ['"x"', "grp", '"a", m', "kind, 1"])
def test_join_needs_two_text_values_for_concat(items: str) -> None:
    error = first_error(header("postgres") + SELECT.format(f'"...".join([{items}])'))
    assert "concat(...)" in error.message
    assert error.suggestion is None


@pytest.mark.parametrize(
    ("clause", "written", "way"),
    [
        (SELECT, "m.shift(2)", "lag(m, 2) window(order by nr)"),
        (SELECT, "n.cumsum()", "sum(n) window(order by nr)"),
        (GROUP, "max(t)", "first(t, order by t desc, nr)"),
        (
            GROUP.replace("v = {}", 'n = count()\n    having {} == "b"'),
            "min(t)",
            "first(t, order by t, nr)",
        ),
    ],
)
def test_an_order_keeps_its_key_before_a_large_unrelated_query(
    tmp_path: Path, clause: str, written: str, way: str
) -> None:
    extra = "\nquery extra:\n    from ev\n    select:\n" + "".join(
        f"        a{i} = m + {i}\n" for i in range(1050)
    )
    body = clause.format(written) + extra
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert error.suggestion is not None, error.message
        assert f"`{way}`" in error.suggestion
    fixed = clause.format(way) + extra
    for found in (
        check(header("postgres") + fixed),
        in_project(tmp_path / "fixed", fixed),
    ):
        assert not [item for item in found if item.severity == "error"]


def test_an_order_reads_the_key_of_a_wide_shape() -> None:
    fields = "".join(f"    extra{i}: Int\n" for i in range(2100))
    source = header("postgres").replace(KEYS, fields + KEYS)
    error = first_error(source + SELECT.format("m.shift(2)"))
    assert error.suggestion is not None, error.message
    assert "`lag(m, 2) window(order by nr)`" in error.suggestion


@pytest.mark.parametrize("operator", ["in", "not in"])
@pytest.mark.parametrize("field", ["n", "b", "missing"])
def test_a_text_membership_way_needs_a_text_field(
    tmp_path: Path, operator: str, field: str
) -> None:
    body = WHERE.format(f'"..." {operator} {field}')
    for error in (
        first_error(header("postgres") + body),
        in_project(tmp_path, body)[0],
    ):
        assert 'contains(..., "...")' in error.message
        assert "Text" in error.message
        assert error.suggestion is None


@pytest.mark.parametrize("where", [True, False])
def test_a_text_test_in_a_join_needs_one_visible_field(where: bool) -> None:
    other = 'shape Other:\n    usr: Int\n    tag: Text\n\nsource users: Other = postgres.table("users")\n\n'
    join = "query q:\n    from ev\n    left join users on ev.usr == users.usr"
    body = join + ("\n    where " if where else " and ") + "{}\n    select nr = ev.nr\n"
    for name in ("t", "tag"):
        source = header("postgres") + other
        error = first_error(source + body.format(f'"..." in {name}'))
        way = f'contains({name}, "...")'
        assert error.code == "PIE-S2350"
        assert error.suggestion is not None and way in error.suggestion
        assert check(source + body.format(way)) == ()
    ambiguous = header("postgres") + other.replace("tag: Text", "t: Text")
    for name in ("t", "n", "missing"):
        error = first_error(ambiguous + body.format(f'"..." in {name}'))
        assert error.code == "PIE-S2350"
        assert error.suggestion is None


@pytest.mark.parametrize(
    ("written", "omitted"),
    [
        ("(n.rolling(3).sum()).shift(5)", ("shift(5)",)),
        ("((n.rolling(3).sum())).shift(-1)", ("shift(-1)",)),
        (
            "((ev.n.rolling(3).max()).shift(periods=2)).round(4)",
            ("shift(periods=2)", "round(4)"),
        ),
        ("(n.rolling(3).min()).abs()", ("abs()",)),
        ("(n.rolling(3).count()).shift(0)", ("shift(0)",)),
        ("(m.rolling(3).mean()).fillna(0)", ("fillna(0)",)),
        ('(",".join([grp, kind])).strip()', ("strip()",)),
        ('(",".join(kind)).upper()', ("upper()",)),
        ("(sum(m).over(grp)).round(2)", ("round(2)",)),
        ("(n.rolling(3).sum())", ()),
        ("abs(n.rolling(3).sum()).shift(5)", ()),
        ("(n.rolling(3).sum()).shift", None),
        ("(n.rolling(3).sum()).shift(", None),
        ("(n.rolling(3).sum()).shift(2).round", None),
        ("(n.rolling(3).sum()).shift(periods=)", None),
        ("(n.rolling(3).sum()).shift([2))", None),
        ("n.rolling(3).sum().shift(,)", None),
        ("n.rolling(3).sum()).shift(1)", None),
        ("n.rolling(3).sum.shift(5)", None),
        ("n.rolling(3).sum", None),
    ],
)
def test_a_grouped_call_names_only_its_own_trailing_methods(
    tmp_path: Path, written: str, omitted: tuple[str, ...] | None
) -> None:
    body = SELECT.format(written)
    source = header("postgres") + body
    line = source.splitlines()[-1]
    dot = (
        line.index(").") + 2
        if "rolling" in written or ".over" in written
        else line.index(".") + 1
    )
    for error in (first_error(source), in_project(tmp_path, body)[0]):
        if written.endswith("("):
            # An unmatched opening parenthesis stops the lexer before the method diagnostic.
            assert error.code == "PIE-P1008"
            assert (error.located.line, error.located.column) == (
                source.count("\n"),
                len(line),
            )
            assert error.suggestion is None
            continue
        assert error.code == "PIE-P1000"
        assert (error.located.line, error.located.column) == (source.count("\n"), dot)
        if omitted is None:
            assert "the rest of the call is incomplete" in error.message
            assert error.suggestion is None
        elif omitted:
            assert error.suggestion is not None
            assert "it leaves out `" + "` and `".join(omitted) + "`" in error.suggestion
        else:
            assert error.suggestion is not None and "sum(n) window(" in error.suggestion
            assert "leaves out" not in error.suggestion


@pytest.mark.parametrize(
    "clause",
    [
        WHERE,
        WHERE.replace("where {}", "where n between {} and 9"),
        "query q:\n    from ev\n    select {}\n",
        "query q:\n    from ev\n    select distinct {}\n",
    ],
)
def test_a_clause_does_not_own_the_parentheses_of_a_chain(
    tmp_path: Path, clause: str
) -> None:
    body = clause.format("(n.rolling(3).sum()).shift(5)")
    source = header("postgres") + body
    for error in (first_error(source), in_project(tmp_path, body)[0]):
        assert error.code == "PIE-P1000"
        assert "it leaves out `shift(5)`" in error.message


def call_errors(
    tmp_path: Path, body: str, written: str
) -> tuple[Diagnostic, Diagnostic]:
    source = header("postgres") + body
    before = source[: source.index(written)]
    errors = first_error(source), in_project(tmp_path, body)[0]
    for error in errors:
        assert error.code == "PIE-S2103"
        assert (error.located.line, error.located.column) == (
            before.count("\n") + 1,
            len(before.rsplit("\n", 1)[-1]) + 1,
        )
    return errors


@pytest.mark.parametrize(
    ("join", "written", "way"),
    [
        ("inner", "np.clip(b.m, None, ev.a)", None),
        ("inner", "numpy.clip(ev.a, b.d, None)", None),
        ("inner", "clip(ev.d, b.a, b.a)", None),
        ("inner", "b.m.fillna(ev.a)", None),
        ("inner", "np.clip(b.m, None, ev.m)", "min(b.m, ev.m)"),
        ("left", "b.m.clip(ev.m, None)", "max(b.m, ev.m)"),
        ("left", "ev.m.clip(None, b.m)", None),
        ("right", "b.m.clip(None, ev.m)", None),
        ("full", "np.clip(b.m, ev.m, None)", None),
        ("inner", 'b.t.startswith("...")', 'starts_with(b.t, "...")'),
        ("inner", "b.t.str.endswith(ev.kind)", "ends_with(b.t, ev.kind)"),
        ("inner", "b.m.str.endswith(ev.kind)", None),
        ("inner", 't.startswith("...")', None),
    ],
)
def test_a_joined_operand_uses_its_binding_and_nullability(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    join: str,
    written: str,
    way: str | None,
) -> None:
    monkeypatch.setitem(FIELDS, "a", "Float")
    clause = (
        JOINED.replace("inner", join)
        + "    select:\n        x = ev.nr\n        v = {}\n"
    )
    for error in call_errors(tmp_path, clause.format(written), written):
        if way is None:
            assert error.suggestion is None
        else:
            assert error.suggestion is not None and f"`{way}`" in error.suggestion
    if way is not None:
        assert check(header("postgres") + clause.format(way)) == ()
        for target in project.TARGETS:
            assert not refused(tmp_path, target, clause.format(way))


@pytest.mark.parametrize(
    ("key", "written", "way"),
    [
        ("ev.grp", 'b.t.replace("a", "b", 1)', 'replace(b.t, "a", "b")'),
        ("b.t", 'b.t.str.endswith("a")', 'ends_with(b.t, "a")'),
        ("ev.grp", 'ev.grp.startswith("a")', 'starts_with(ev.grp, "a")'),
        ("b.m", "b.m.clip(None, 0)", "min(b.m, 0)"),
        ("b.t", 't.startswith("a")', None),
        ("b.t", 'missing.t.startswith("a")', None),
        ("b.m", 'b.m.startswith("a")', None),
    ],
)
def test_grouped_join_reports_each_method_once_with_its_binding(
    tmp_path: Path, key: str, written: str, way: str | None
) -> None:
    clause = (
        JOINED
        + f"    group by {key}\n    select:\n        {key}\n"
        + "        v = {}\n        w = {}\n        total = count()\n"
    )
    body = clause.format(written, written)
    source = header("postgres") + body
    for errors in check(source), in_project(tmp_path, body):
        assert [error.code for error in errors] == ["PIE-S2103", "PIE-S2103"]
        for error, alias in zip(errors, ("v", "w"), strict=True):
            before = source[: source.index(f"{alias} = {written}")] + f"{alias} = "
            assert (error.located.line, error.located.column) == (
                before.count("\n") + 1,
                len(before.rsplit("\n", 1)[-1]) + 1,
            )
            if way is None:
                assert error.suggestion is None
            else:
                assert error.suggestion is not None and f"`{way}`" in error.suggestion
    if way is not None and "replace" not in written:
        corrected = clause.format(way, way)
        assert check(header("postgres") + corrected) == ()
        assert in_project(tmp_path / "fixed", corrected) == ()


@pytest.mark.parametrize("field", ["tag", "str.tag", "str.tag.str"])
def test_a_joined_method_reads_a_unique_text_field(tmp_path: Path, field: str) -> None:
    clause = (
        'shape Other:\n    usr: Int\n    tag: Text\n\nsource str: Other = postgres.table("users")\n\n'
        "query q:\n    from ev\n    left join str on ev.usr == str.usr\n    where {}\n    select nr = ev.nr\n"
    )
    written = f'{field}.endswith("...")'
    way = f'ends_with({field.removesuffix(".str")}, "...")'
    for error in call_errors(tmp_path, clause.format(written), written):
        assert error.suggestion is not None and f"`{way}`" in error.suggestion
    assert check(header("postgres") + clause.format(way)) == ()
    assert in_project(tmp_path / "fixed", clause.format(way)) == ()


@pytest.mark.parametrize(
    "written",
    [
        "z.diff(+0)",
        "z.shift(+0)",
        "pct_change(z, +0)",
        "shift(z, -1)",
        "z.ffill()",
        "z.cumsum()",
    ],
)
def test_a_constant_let_is_no_window_input(tmp_path: Path, written: str) -> None:
    clause = SELECT.replace("    select:", "    let x = 7\n    let z = x\n    select:")
    for error in call_errors(tmp_path, clause.format(written), written):
        assert "from the row" in error.message
        assert error.suggestion is None


@pytest.mark.parametrize(
    ("value", "written", "way"),
    [
        ("m + 1", "z.diff(+0)", "z - lag(z, 0) window(order by nr)"),
        ("len(t)", "shift(z, -1)", "lead(z, 1) window(order by nr)"),
        ("n", "accumulate(z)", "sum(z) window(order by nr)"),
    ],
)
def test_a_window_can_use_a_let_computed_from_the_row(
    tmp_path: Path, value: str, written: str, way: str
) -> None:
    clause = SELECT.replace("    select:", f"    let z = {value}\n    select:")
    for error in call_errors(tmp_path, clause.format(written), written):
        assert error.suggestion is not None and f"`{way}`" in error.suggestion
    assert check(header("postgres") + clause.format(way)) == ()
    for target in project.TARGETS:
        assert not refused(tmp_path, target, clause.format(way))


@pytest.mark.parametrize(
    "written",
    ["t.cumsum()", "b.cumsum()", "day.cumsum()", "accumulate(t)", "z.cumsum()"],
)
def test_a_running_total_needs_a_summable_window_input(
    tmp_path: Path, written: str
) -> None:
    clause = SELECT.replace("    select:", "    let z = lower(t)\n    select:")
    extra = "\nquery extra:\n    from ev\n    select:\n" + "".join(
        f"        a{i} = m + {i}\n" for i in range(1281)
    )
    for error in call_errors(tmp_path, clause.format(written) + extra, written):
        assert "running sum" in error.message
        assert error.suggestion is None


@pytest.mark.parametrize("kind", ["UUID", "Bytes"])
@pytest.mark.parametrize(
    ("written", "call"),
    [
        ("u.shift(+0)", "lag(u, 0)"),
        ("shift(u, +1)", "lag(u, 1)"),
        ("u.shift(-1)", "lead(u, 1)"),
    ],
)
def test_shift_names_the_targets_that_refuse_the_value(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, kind: str, written: str, call: str
) -> None:
    monkeypatch.setitem(FIELDS, "u", kind)
    way = f"{call} window(order by nr)"
    for error in call_errors(tmp_path, SELECT.format(written), written):
        assert error.suggestion is not None and f"`{way}`" in error.suggestion
        assert "not on DuckDB or SQLite" in error.suggestion
    assert check(header("postgres") + SELECT.format(way)) == ()
    for target in project.TARGETS:
        assert refused(tmp_path, target, SELECT.format(way)) == (
            target in {"duckdb", "sqlite"}
        )


@pytest.mark.parametrize(
    "key", ["len", "abs", "score", "lower", "upper", "strip", "casefold", "isalpha"]
)
def test_str_as_a_source_can_qualify_an_order_field(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, key: str
) -> None:
    monkeypatch.setitem(FIELDS, key, "Int")
    clause = GROUP.replace("from ev", "from str")
    source = header("postgres").replace("source ev:", "source str:")
    body = clause.format(f"max(t, key=str.{key})")
    root = project.write(tmp_path / "project", {"main.pietto": source + body}, {})
    run = cli.run("check", "--project", str(root), "--format", "json")
    for error in (first_error(source + body), diagnostics_of(run.json)[0]):
        assert error.code == "PIE-P1000"
        assert (error.located.line, error.located.column) == (
            (source + body).count("\n"),
            body.splitlines()[-1].index("key=") + 4,
        )
        if key in {"lower", "upper", "strip", "casefold", "isalpha"}:
            assert error.suggestion is None
        else:
            way = f"first(t, order by str.{key} desc, nr)"
            assert error.suggestion is not None and f"`{way}`" in error.suggestion
            assert check(source + clause.format(way)) == ()


@pytest.mark.parametrize(
    "written",
    [
        "shift(-1, +1)",
        "shift(None, +1)",
        "missing.shift(+0)",
        "shift(wrong.m, -1)",
        "accumulate(1)",
    ],
)
def test_a_window_value_must_fit_its_function(tmp_path: Path, written: str) -> None:
    for error in call_errors(tmp_path, SELECT.format(written), written):
        assert error.suggestion is None


def test_shift_of_a_literal_names_the_project_target(tmp_path: Path) -> None:
    written = "shift(1, +1)"
    way = "lag(1, 1) window(order by nr)"
    for error in call_errors(tmp_path, SELECT.format(written), written):
        assert error.suggestion is not None and f"`{way}`" in error.suggestion
        assert "in projects only on DuckDB" in error.suggestion
    for target in project.TARGETS:
        assert refused(tmp_path, target, SELECT.format(way)) == (target != "duckdb")
