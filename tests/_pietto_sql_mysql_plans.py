"""Which MySQL statements may plan the read of a table again for each row before it.

`plans_again` in `pietto-sql` answers this for the renderers and verifiers. This one
reads the text by itself, so that the replay can tell a wrong answer.
"""

from __future__ import annotations

from collections import Counter
import re
from typing import NamedTuple

_TOKEN = re.compile(
    r"/\*.*?\*/|\s+"
    r"|(?P<name>`(?:``|[^`])*`)"
    r"|(?P<text>'(?:''|\\.|[^'\\])*')"
    r"|(?P<value>[0-9$?][0-9A-Za-z.]*)"
    r"|(?P<call>[A-Za-z_][A-Za-z0-9_.]*(?=\())"
    r"|(?P<word>[A-Za-z_][A-Za-z0-9_.]*)"
    r"|(?P<mark>[(),.])"
    r"|(?P<operator>[^\s\w'`\"(),.]+)",
    re.S,
)
_SETS = {"UNION", "INTERSECT", "EXCEPT"}
_JOINS = {"JOIN", "INNER", "LEFT", "RIGHT", "FULL", "CROSS"}
_AGGREGATES = {
    *("ANY_VALUE", "ARRAY_AGG", "AVG", "COUNT", "MAX", "MIN", "PERCENTILE_CONT"),
    *("STDDEV_POP", "STDDEV_SAMP", "STRING_AGG", "SUM", "VAR_POP", "VAR_SAMP"),
}


# The least and the greatest values of MySQL's integer types and YEAR.
_LEAST = {0, *(-(1 << bits) for bits in (7, 15, 23, 31, 63))}
_GREATEST = {
    2155,
    *((1 << bits) - 1 for bits in (7, 8, 15, 16, 23, 24, 31, 32, 63, 64)),
}

# Each table of a statement has a number from 1 on.
_EVERY = 0


class _Column(NamedTuple):
    tables: frozenset[int] = frozenset()
    test: bool = False


_UNKNOWN = _Column(frozenset({_EVERY}))


class _Tests:
    """The points of each table, those with a test that is no equality, and those with a
    test against another table."""

    def __init__(self) -> None:
        self.points: Counter[int] = Counter()
        self.uneven: set[int] = set()
        self.crossed: set[int] = set()


def _join(one: _Column, other: _Column) -> _Column:
    return _Column(one.tables | other.tables, one.test or other.test)


class _Statement:
    def __init__(self, sql: str):
        found = [item for item in _TOKEN.finditer(sql) if item.lastgroup]
        self.words = [item[0] for item in found] + [""] * 3
        self.kinds = [item.lastgroup for item in found] + [None] * 3
        self.ends: dict[int, int] = {}
        opened, cases = [], []
        for at, word in enumerate(self.words):
            if word == "(":
                opened.append(at)
            elif word == ")":
                self.ends[opened.pop()] = at + 1
            elif word == "CASE":
                cases.append(at)
            elif word == "END":
                self.ends[cases.pop()] = at + 1
        self.tables = 0
        self.read: frozenset[int] = frozenset()
        # The tests of the filters, and all: a filter may read a column that holds one.
        self.tests = [_Tests(), _Tests()]
        self.filtering = self.deep = False
        # What follows the last EXISTS or IN over a query, with its parentheses.
        self.asked = 0
        self.relations: dict[str, dict[str, _Column]] = {}
        self.scope: list[tuple[str, frozenset[int] | dict[str, _Column]]] = []
        self.query(0, len(found))

    def table(self) -> frozenset[int]:
        self.tables += 1
        return frozenset({self.tables} if self.tables <= 126 else {127, 128})

    def after(self, at: int) -> int:
        return self.ends[at] if self.words[at] == "(" else at + 1

    def level(self, at: int, end: int):
        while at < end:
            yield at
            at = self.after(at)

    def cut(self, at: int, end: int, *words: str) -> int:
        return next((i for i in self.level(at, end) if self.words[i] in words), end)

    def is_query(self, at: int) -> bool:
        first = self.words[at + 1]
        if self.words[at] != "(":
            return False
        if first == "(":
            after = self.after(at + 1)
            return self.is_query(at + 1) and (
                after == self.after(at) - 1 or self.words[after] in _SETS
            )
        return first in {"SELECT", "WITH", "VALUES"}

    def kept(self, columns: dict[str, _Column]) -> dict[str, _Column]:
        """A relation that MySQL keeps is a table, also where a column reads none."""
        own = self.table()
        return {
            name: column if column.tables else column._replace(tables=own)
            for name, column in columns.items()
        }

    def query(self, at: int, end: int) -> dict[str, _Column]:
        words = self.words
        if words[at] == "WITH":
            at += 2 if words[at + 1] == "RECURSIVE" else 1
            while True:
                name, body = words[at], self.cut(at, end, "AS") + 1
                columns = self.query(body + 1, self.after(body) - 1)
                at = self.after(body)
                later = Counter(
                    words[i + 1]
                    for i in range(at, len(words) - 2)
                    if words[i] in {"FROM", "JOIN"} and words[i + 2] != "."
                )
                if later[name] > 1:
                    columns = {
                        key: column._replace(tables=_UNKNOWN.tables)
                        if column.tables
                        else column
                        for key, column in columns.items()
                    }
                self.relations[name] = columns
                if words[at] != ",":
                    break
                at += 1
        whole = None
        while True:
            if self.is_query(at):
                part, at = self.query(at + 1, self.after(at) - 1), self.after(at)
            else:
                stop = self.cut(at, end, *_SETS)
                part, at = self.select(at, stop), stop
            if whole is None:
                whole = part
            else:
                pairs = zip(whole.items(), part.values(), strict=False)
                whole = {key: _join(one, other) for (key, one), other in pairs}
            if at >= end:
                return whole
            whole = self.kept(whole)
            if words[at] not in _SETS:
                return whole
            at += 2 if words[at + 1] in {"ALL", "DISTINCT"} else 1

    def select(self, at: int, end: int) -> dict[str, _Column]:
        words = self.words
        filtering, self.filtering = self.filtering, False
        start = at + (2 if words[at + 1] == "DISTINCT" else 1)
        outer = len(self.scope)
        clauses = [("ITEMS", start)]
        for i in self.level(start, end):
            by = words[i + 1] == "BY"
            if (
                words[i] in {"WHERE", "HAVING", "WINDOW", "LIMIT"}
                or words[i] in {"GROUP", "ORDER"}
                and by
                or words[i] == "FROM"
                and words[i + 1] != "FIRST"
                and words[i - 1] != "DISTINCT"
            ):
                clauses.append((words[i], i + 1 + by))
        stops = [
            start - 1 - (name in {"GROUP", "ORDER"}) for name, start in clauses[1:]
        ]
        parts = [(*clause, stop) for clause, stop in zip(clauses, [*stops, end])]
        for name, first, stop in parts:
            if name == "FROM":
                self.inputs(first, stop)
        items: dict[str, _Column] = {}
        kept = start > at + 1 or bool({name for name, *_ in parts} & {"GROUP", "LIMIT"})
        for name, first, stop in parts:
            if name == "ITEMS" and words[first:stop] == ["*"]:
                # All rows of a relation that MySQL keeps: a table of its own.
                relation = self.scope[-1][1]
                assert isinstance(relation, dict)
                items = {key: _Column(test=it.test) for key, it in relation.items()}
            elif name in {"ITEMS", "ORDER"}:
                while first < stop:
                    comma = self.cut(first, stop, ",")
                    alias = self.cut(first, comma, "AS")
                    column = self.expression(first, alias)
                    if name == "ITEMS":
                        level = range(first, alias)
                        total = any(
                            self.kinds[i] == "call" and words[i].upper() in _AGGREGATES
                            for i in level
                            if not self.within(i, first)
                        )
                        kept |= total or any(
                            words[i] == "OVER" or self.is_query(i) for i in level
                        )
                        items[words[comma - 1]] = _Column() if total else column
                    first = comma + 1
            elif name in {"WHERE", "HAVING"}:
                self.filter(first, stop)
            elif name in {"GROUP", "WINDOW"}:
                self.expression(first, stop)
        del self.scope[outer:]
        self.filtering = filtering
        return self.kept(items) if kept else items

    def within(self, at: int, first: int) -> bool:
        """Whether a subquery that starts at `first` or later holds the word."""
        return any(self.is_query(i) and self.ends[i] > at for i in range(first, at))

    def nullable(self, at: int) -> None:
        """A constant of the nullable side of an outer join is one in that side's rows."""
        name, relation = self.scope[at]
        if isinstance(relation, dict):
            tables = frozenset[int]().union(*(it.tables for it in relation.values()))
            self.scope[at] = (
                name,
                {
                    key: it
                    if it.tables
                    else it._replace(tables=tables or _UNKNOWN.tables)
                    for key, it in relation.items()
                },
            )

    def inputs(self, at: int, end: int) -> None:
        words, first, side = self.words, len(self.scope), ""
        while at < end:
            if self.kinds[at] == "name":
                if words[at + 1] == ".":
                    at += 2
                    relation = self.table()
                else:
                    relation = self.relations.get(words[at]) or self.table()
            elif self.is_query(at):
                relation = self.query(at + 1, self.after(at) - 1)
            elif words[at] == "ON":
                stop = self.cut(at + 1, end, *_JOINS, ")")
                self.filter(at + 1, stop)
                at = stop
                continue
            else:
                # A refinement writes a JOIN in parentheses.
                if words[at] in {"LEFT", "RIGHT", "FULL"}:
                    side = words[at]
                listed = self.kinds[at - 1] in {"name", "call"}
                at = self.after(at) if listed else at + 1
                continue
            name, at = words[at], self.after(at)
            if words[at] == "AS":
                name, at = words[at + 1], at + 2
            if side in {"RIGHT", "FULL"}:
                for before in range(first, len(self.scope)):
                    self.nullable(before)
            self.scope.append((name, relation))
            if side in {"LEFT", "FULL"}:
                self.nullable(-1)
            side = ""

    def column(self, at: int) -> _Column:
        words, qualified = self.words, self.words[at + 1] == "."
        for name, relation in reversed(self.scope):
            if qualified and name == words[at]:
                if isinstance(relation, dict):
                    return relation.get(words[at + 2], _UNKNOWN)
                return _Column(relation)
            if not qualified and isinstance(relation, dict) and words[at] in relation:
                return relation[words[at]]
        if not qualified and len(self.scope) == 1:
            relation = self.scope[0][1]
            if not isinstance(relation, dict):
                return _Column(relation)
        return _UNKNOWN

    def last_value(self, at: int, end: int, values: set[int]) -> bool:
        """Whether the words can be one of the values, where MySQL folds a bound to an
        `=`. All can but a literal of another value."""
        words = []
        while at < end:
            words.append(at)
            at = self.cut(at, end, ")") if self.words[at] == "AS" else at + 1
        literals = [self.words[i] for i in words if self.kinds[i] in {"text", "value"}]
        if len(literals) != 1 or any(
            self.kinds[i] == "name"
            or self.kinds[i] == "call"
            and self.words[i] != "CAST"
            or self.words[i] == ","
            or self.kinds[i] == "operator"
            and self.words[i] != "-"
            for i in words
        ):
            return True
        number, point, _ = literals[0].removesuffix("e0").partition(".")
        sign = -1 if "-" in (self.words[i] for i in words) else 1
        if number.isdigit():
            value = int(number) * sign
            # MySQL rounds 2154.5 to 2155 beside a YEAR.
            return value in values or point == "." and value == 2154 and 2155 in values
        return not number.startswith("'")

    def filter(self, at: int, end: int) -> None:
        filtering, self.filtering = self.filtering, True
        self.expression(at, end, condition=True)
        self.filtering = filtering

    def expression(
        self, at: int, end: int, negated: int = 0, condition: bool = False
    ) -> _Column:
        words, begin = self.words, at
        whole, points, test, uneven = _Column(), 0, False, False
        # An IN over a query filters that query wherever it stands.
        filtering = self.filtering
        while at < end:
            word, after = words[at], at + 1
            under = at < negated
            if self.kinds[at] == "name":
                column = self.column(at)
                self.read |= column.tables
                self.deep |= column.test and self.filtering
                uneven |= column.test and under
                whole = _join(whole, column)
                after += 2 * (words[after] == ".")
                # A Bool by itself is `<> 0`, and under a NOT `= 0`.
                if not column.test and (after == end or words[after] in {"AND", "OR"}):
                    if at > begin and words[at - 1] == "NOT":
                        points, test = points + 2, True
                    elif (at == begin or words[at - 1] in {"AND", "OR"}) and (
                        condition or at > begin or after < end
                    ):
                        points += 2 * under
                        test = uneven = True
            elif self.is_query(at):
                before, tables, self.read = self.read, self.tables, frozenset()
                columns = [*self.query(after, self.after(at) - 1).values()]
                # What it reads of the tables around it, and what an IN compares.
                around = {i for i in self.read if i <= tables and i != _EVERY}
                if _EVERY in self.read:
                    around = set(range(1, tables + 1))
                if words[at - 1] == "IN" and columns:
                    around |= columns[0].tables
                    filtering = True
                    self.deep |= columns[0].test
                    whole = _join(whole, columns[0])
                whole = _join(whole, _Column(frozenset(around)))
                self.read |= before
                after = self.after(at)
                if words[at - 1] in {"EXISTS", "IN"}:
                    self.asked = after
            elif word == "(":
                after = self.after(at)
                inside = self.expression(
                    at + 1, after - 1, negated, self.kinds[at - 1] != "call"
                )
                whole = _join(whole, inside)
                if self.asked == after - 1:
                    self.asked = after
            elif word == "NOT":
                uneven |= under
                operand = self.ends.get(after, after + 1)
                if words[after + 1] == ".":
                    operand += 2
                elif self.kinds[after] == "call":
                    operand = self.after(after + 1)
                negated = max(negated, operand)
            elif word in {"OR", "AND"}:
                uneven |= word == "OR" or under
                test |= word == "OR" or under
            elif word in {"=", "<=>"} or word == "<>" and at == self.asked:
                # `EXISTS (...) <> 0` tests no column but as `= 1` does.
                points, test, uneven = points + 2, True, uneven or under
            elif word == "<>":
                points += 2 * under
                test, uneven = True, uneven or not under
            elif word in {"<", "<=", ">", ">="}:
                points, test, uneven = points + 1, True, True
                if under or word in {"<=", ">="}:
                    left, right = _GREATEST, _LEAST
                    if word in {"<", ">="}:
                        left, right = right, left
                    points += self.last_value(begin, at, left) and self.last_value(
                        after, end, right
                    )
            elif word == "IS":
                # IS NOT NULL is IS NULL under a NOT.
                null = words[after] == "NULL"
                points += 2 * (null or under)
                test, uneven = True, uneven or under or not null
            elif word == "IN" and self.is_query(after):
                points, test = points + 2, True
            elif (
                word in {"IN", "LIKE"}
                or word == "BETWEEN"
                and words[at - 1] not in {"ROWS", "RANGE"}
            ):
                points, test, uneven = points + 2, True, True
            at = after
        for tests in self.tests[not filtering :]:
            for table in {_EVERY} if _EVERY in whole.tables else whole.tables:
                tests.points[table] += points
            if uneven:
                tests.uneven |= whole.tables
            if test and (len(whole.tables) > 1 or _EVERY in whole.tables):
                tests.crossed |= whole.tables
        return whole._replace(test=whole.test or test)


def plans_again(sql: str) -> bool:
    """Whether some table has two tests that can be one value, a test against another
    table and a test that is no equality."""
    found = _Statement(sql)
    tests = found.tests[found.deep]
    return any(
        tests.points[table] + (tests.points[_EVERY] if table else 0) >= 4
        and not {table, _EVERY}.isdisjoint(tests.uneven)
        and not {table, _EVERY}.isdisjoint(tests.crossed)
        for table in range(found.tables + 1)
    )
