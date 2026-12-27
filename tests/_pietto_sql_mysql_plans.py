"""Which MySQL statements may plan the read of a table again for each row before it, which
may store two tests of a subquery beside each other, keep the duplicates of one, or plan
too many of them at once, and which join so many stored relations that MySQL plans them
for seconds.

`plans_again`, `stores_tests`, `keeps_doubles`, `joins_no_tests` and `joins_many` in `pietto-sql`
answer this for the renderers and verifiers. These read the text by themselves, so that the replay
can tell a wrong answer.
"""

from __future__ import annotations

from collections import Counter, defaultdict
from functools import cache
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
# What stands before the NULL of a test, which is no constant.
_TESTED = {"IS", "NOT"}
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
    null: bool = False


_UNKNOWN = _Column(frozenset({_EVERY}))


class _Tests:
    """The points of each table, those with a test that is no equality, those with a test
    against another table, those with an OR and those with a test for NULL."""

    def __init__(self) -> None:
        self.points: Counter[int] = Counter()
        self.uneven: set[int] = set()
        self.crossed: set[int] = set()
        self.either: set[int] = set()
        self.none: set[int] = set()


def _join(one: _Column, other: _Column) -> _Column:
    return _Column(
        one.tables | other.tables, one.test or other.test, one.null or other.null
    )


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
                        total = any(
                            self.kinds[i] == "call" and words[i].upper() in _AGGREGATES
                            for i in self.outside_queries(first, alias)
                        )
                        kept |= total or any(
                            words[i] == "OVER" or self.is_query(i)
                            for i in range(first, alias)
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

    def outside_queries(self, first: int, end: int):
        """Yield item words outside subqueries, including each opening parenthesis."""
        at = first
        while at < end:
            yield at
            at += 1
            # Inspect the next unchecked word only when another result is needed.
            while first < at < end:
                if self.is_query(first):
                    at = max(at, self.ends[first])
                first += 1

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
        sign = (-1) ** sum(self.words[i] == "-" for i in words)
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
        self,
        at: int,
        end: int,
        negated: int = 0,
        condition: bool = False,
        nested: bool = False,
    ) -> _Column:
        words, begin = self.words, at
        whole, points, test, uneven = _Column(), 0, False, False
        either = none = False
        # An IN over a query filters that query wherever it stands.
        filtering = self.filtering
        while at < end:
            word, after = words[at], at + 1
            under = at < negated
            if word == "OVER" and words[after] != "(":
                # The name of a window, whose clause reads its columns.
                after += 1
            elif self.kinds[at] == "name":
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
                    at + 1, after - 1, negated, self.kinds[at - 1] != "call", True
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
                either |= word == "OR" or under
            elif word in {"=", "<=>"} or word == "<>" and at == self.asked:
                # `EXISTS (...) <> 0` tests no column but as `= 1` does.
                points, test, uneven = points + 2, True, uneven or under
                none |= word == "<=>"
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
                none |= null or under
            elif word == "NULLIF" or word == "NULL" and words[at - 1] not in _TESTED:
                whole = whole._replace(null=True)
            elif word == "IN" and self.is_query(after):
                points, test = points + 2, True
            elif (
                word in {"IN", "LIKE"}
                or word == "BETWEEN"
                and words[at - 1] not in {"ROWS", "RANGE"}
            ):
                points, test, uneven = points + 2, True, True
            at = after
        if whole.null and not whole.tables and not nested:
            # A relation can give the constant to a test of any table.
            for tests in self.tests:
                tests.none.add(_EVERY)
        for tests in self.tests[not filtering :]:
            for table in {_EVERY} if _EVERY in whole.tables else whole.tables:
                tests.points[table] += points
            if uneven:
                tests.uneven |= whole.tables
            if test and (len(whole.tables) > 1 or _EVERY in whole.tables):
                tests.crossed |= whole.tables
            if either:
                tests.either |= whole.tables
            if none or whole.null:
                tests.none |= whole.tables
        return whole._replace(test=whole.test or test, null=whole.null and nested)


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


def joins_many(sql: str) -> int:
    """The search depth for the largest SELECT that, with what MySQL merges into it,
    joins nine relations that MySQL stores, without one that alone is the empty side of
    an outer JOIN, and one relation more; 0 without such a SELECT. Never beside an
    EXISTS, an IN over a query or a LATERAL table."""
    found = _Statement(sql)
    words, widest = found.words, 0
    if {"EXISTS", "LATERAL"} & {*words} or any(
        word == "IN" and found.is_query(at + 1) for at, word in enumerate(words[:-3])
    ):
        return 0
    relations: dict[str, tuple[int, int]] = {}

    def brought(at: int, end: int) -> tuple[int, int]:
        """What the query brings into the JOINs of its reader: how many relations that
        MySQL stores, and how many in all."""
        nonlocal widest
        if words[at] == "WITH":
            at += 2 if words[at + 1] == "RECURSIVE" else 1
            while True:
                name, body = words[at], found.cut(at, end, "AS") + 1
                relations[name] = brought(body + 1, found.after(body) - 1)
                at = found.after(body)
                if words[at] != ",":
                    break
                at += 1
        first = found.cut(at, end, *_SETS)
        if first < end:
            brought(at, first)
            brought(first + 1 + (words[first + 1] in {"ALL", "DISTINCT"}), end)
            return 1, 1
        if found.is_query(at):
            inner = brought(at + 1, found.after(at) - 1)
            return inner if found.after(at) == end else (1, 1)
        source = found.cut(at, end, "FROM")
        last = found.cut(source, end, *_WHOLE - _SETS, "WHERE", "WINDOW", "ORDER")
        joined, every, side, i = 0, 0, "", source + 1
        while i < last:
            if words[i] == "ON":
                i = found.cut(i + 1, last, *_JOINS, ")")
                continue
            if found.kinds[i] != "name" and not found.is_query(i):
                side = words[i] if words[i] in {"LEFT", "RIGHT", "FULL"} else side
                i += 1
                continue
            if found.is_query(i):
                one, size = brought(i + 1, found.after(i) - 1)
            elif words[i + 1] == ".":
                one, size, i = 0, 1, i + 2
            else:
                one, size = relations.get(words[i], (0, 1))
            i = found.after(i)
            i += 2 if words[i] == "AS" else 0
            if side in {"RIGHT", "FULL"} and joined == 1:
                joined = 0
            joined += 0 if side in {"LEFT", "FULL"} and one == 1 else one
            every, side = every + size, ""
        widest = max(widest, every if joined >= 9 else 0)
        for i in (*range(at, source), *range(last, end)):
            if found.is_query(i):
                brought(i + 1, found.after(i) - 1)
        stored = found.cut(at, end, *_WHOLE) < end or any(
            words[i] == "OVER"
            or found.is_query(i)
            or found.kinds[i] == "call"
            and words[i].upper() in _AGGREGATES
            for i in range(at, source)
        )
        return (1, 1) if stored else (joined, every)

    brought(0, len(words) - 3)
    depths = {10: 7, 11: 6, 12: 5, 13: 5, 14: 5}
    return depths.get(widest, 4 if widest > 14 else 0)


def looks_none_up(sql: str) -> bool:
    """Whether MySQL may look a NULL up in an index of a column that has none: some table has
    a test against another one, a test for NULL and an OR."""
    found = _Statement(sql)
    tests = found.tests[found.deep]
    return any(
        all(
            not {table, _EVERY}.isdisjoint(tables)
            for tables in (tests.crossed, tests.none, tests.either)
        )
        for table in range(found.tables + 1)
    )


_PARTS = {"WHERE", "ON", "AND", "OR", "GROUP", "HAVING", "ORDER", "LIMIT"}
_FILTERS = {"FROM": True} | dict.fromkeys(
    ("SELECT", "GROUP", "HAVING", "WINDOW", "ORDER", "LIMIT"), False
)
_ENDS = {"JOIN", "WHERE", "GROUP", "HAVING", "ORDER", "LIMIT"}
_WHOLE = {"GROUP", "HAVING", "LIMIT", "DISTINCT", *_SETS}
_COMPARISONS = {"=", "<>", "<", "<=", ">", ">="}
_CONSTANT = -2


class _Held(NamedTuple):
    """The tests of a query, whether its conditions compare with a constant, whether a test
    stands anywhere in it, and whether one of its conditions is not `plain`."""

    tests: tuple[tuple[bool, bool], ...] = ()
    literal: bool = False
    holds: bool = False
    other: bool = False


def stores_tests(sql: str) -> bool:
    """Whether MySQL may store a test and then read it wrongly: a test stands within a
    subquery, and not every condition of the subqueries is `plain`. Or a query has an EXISTS
    that MySQL stores under a constant, and something else that it then reads from there: a
    second test beside a loose one, which reads a row around the query or has a condition
    on the query's own row alone, or something that is `=` or `<>` a constant beside a
    loose one or one that reads no row around it."""
    found = _Statement(sql)
    words, kinds, ends = found.words, found.kinds, found.ends
    ends[-1] = len(words) - 2
    opens = {end - 1: at for at, end in ends.items() if at >= 0}
    # The queries that hold each word, the statement (-1) first, and the tables of each, with
    # the query that a name stands for.
    around: list[list[int]] = []
    tables: dict[int, dict[str, int | None]] = defaultdict(dict)
    # The words of each FROM and WHERE, where MySQL stores tests.
    filters: set[int] = set()
    filtering: dict[int, bool] = {}
    bodies: dict[str, int] = {}
    for at, word in enumerate(words[:-3]):
        holds = [query for query in around[-1] if at < ends[query] - 1] if at else [-1]
        if at and found.is_query(at - 1):
            holds.append(at - 1)
            if words[at - 2] == "AS":
                # The names of its columns can stand before the AS.
                bodies[words[opens.get(at - 3, at - 2) - 1]] = at - 1
        around.append(holds)
        own = holds[-1]
        if word in _FILTERS:
            filtering[own] = _FILTERS[word]
        if filtering.get(own):
            filters.add(at)
            named = None if words[at - 1] == "." else bodies.get(word)
            if words[at + 1] == "AS" and kinds[at + 2] == "name":
                tables[own][words[at + 2]] = opens.get(at, named)
            elif kinds[at] == "name" and words[at + 1] != ".":
                # A table or a CTE without another name.
                if words[at - 1 - 2 * (words[at - 1] == ".")] in {"FROM", "JOIN"}:
                    tables[own][word] = named
    queries = [at for at in ends if at >= 0 and found.is_query(at)]

    def is_column(at: int) -> bool:
        return (
            kinds[at] == "name"
            and words[at + 1] == "."
            and words[at - 1] not in {".", "FROM", "JOIN"}
        )

    def owner(at: int) -> int:
        """The query whose table the column at `at` is of."""
        owners = (own for own in reversed(around[at]) if words[at] in tables[own])
        return next(owners, -1)

    @cache
    def passes(query: int | None, column: str) -> bool:
        """Whether this column of a table or a query holds one of a table as it is."""
        if query is None:
            return True
        at, end = query + 2, ends[query] - 1
        if found.cut(at, end, *_SETS) < end:
            return False
        end = found.cut(at, end, "FROM")
        if words[at] == "*" and end == at + 1:
            reads = [*tables[query].values()]
            return len(reads) == 1 and passes(reads[0], column)
        at += words[at] in {"DISTINCT", "SQL_BIG_RESULT"}
        while at < end:
            stop = found.cut(at, end, ",")
            if words[stop - 1] == column:
                return is_stored(at, stop - 2)
            at = stop + 1
        return False

    def is_stored(at: int, end: int) -> bool:
        """Whether these words are a column of a table, also one that queries pass on. It has
        no name before it where its query reads one table or relation."""
        if at + 1 == end and kinds[at] == "name":
            reads = [*tables[around[at][-1]].values()]
            return len(reads) == 1 and passes(reads[0], words[at])
        return (
            at + 3 == end
            and is_column(at)
            and passes(tables[owner(at)].get(words[at]), words[at + 2])
        )

    def literal(at: int) -> int:
        """The end of the literal at `at`, or of a CAST of one there, or 0."""
        cast = words[at] == "CAST"
        value = at + 2 * cast
        if kinds[value] == "word" and kinds[value + 1] in {"value", "text"}:
            value += 1  # `X'61'` and `_binary'a'`
        if kinds[value] in {"value", "text"} or words[value] in {"TRUE", "FALSE"}:
            return ends[at + 1] if cast else value + 1
        return 0

    def equals_constant(at: int) -> bool:
        """Also IN a list, or a CAST of a literal, with a sign or in parentheses, or a column
        that can hold one as a relation computes it; a NOT makes a `<>` a `=`."""
        if words[at] == "IN":
            return not found.is_query(at + 1)
        before, after = at - 1, at + 1 + 2 * is_column(at)
        if kinds[at] != "name" or is_stored(at, after):
            after = literal(at)
        if not after:
            return False
        while before > 0 and words[before] in {"(", "-", "+"}:
            before -= 1
        while words[after] == ")" and after < ends[around[at][-1]] - 1:
            after += 1
        return not {"=", "<>"}.isdisjoint({words[before], words[after]})

    def side(at: int, end: int) -> int | None:
        """The query whose row has the column that these words are, or a constant."""
        if is_stored(at, end):
            return owner(at) if at + 3 == end else around[at][-1]
        while words[at] in {"(", "-", "+"} and not found.is_query(at):
            at += 1
        at = literal(at) or end + 1
        while at < end and words[at] == ")":
            at += 1
        return _CONSTANT if at + 2 * (words[at] == "COLLATE") == end else None

    def plain(at: int, end: int) -> bool:
        """Whether each of these conditions, joined by AND alone, is a test, or compares a
        column of a table of its own query with one of a query around it or a constant."""
        ranges = [(at, end)]
        while ranges:
            at, end = ranges.pop()
            stop = found.cut(at, end, "AND")
            if stop < end:
                ranges.append((stop + 1, end))
            mark = found.cut(at, stop, *_COMPARISONS)
            query = opens.get(stop - 1, -1)
            if query == at and not found.is_query(at):
                ranges.append((at + 1, stop - 1))
            elif mark < stop:
                sides = {side(at, mark), side(mark + 1, stop)}
                if len(sides) < 2 or around[at][-1] not in sides or None in sides:
                    return False
            else:
                test = query - 1 - (words[query - 2] == "NOT")
                test -= 3 * (words[query - 1] == "IN")
                if not found.is_query(query) or test != at:
                    return False
        return True

    def compares_columns(query: int) -> bool:
        """Whether an IN over this query compares a column with a column."""
        end = query - 1 - (words[query - 2] == "NOT")
        return (
            is_stored(end - 3, end)
            and kinds[end - 4] != "operator"
            and is_stored(
                query + 2, found.cut(query + 2, ends[query] - 1, "AS", "FROM")
            )
        )

    # The queries that have a condition which is not `plain`, such as that of an IN.
    others: set[int] = {
        query
        for query in queries
        if words[query - 1] == "IN" and not compares_columns(query)
    }
    # The end of the last disjunction of each query, and the words that split its conditions.
    whole: dict[int, int] = {}
    splits: set[int] = set()
    for at, word in enumerate(words[:-3]):
        own = around[at][-1]
        if word in _PARTS and at >= whole.get(own, 0):
            splits.add(at)
        if word in {"WHERE", "ON"} and at in filters:
            stop = found.cut(at + 1, ends[own] - 1, *_ENDS, *_JOINS, ")")
            if not plain(at + 1, stop):
                others.add(own)
        if at < whole.get(own, 0):
            continue
        if word == "(" and not found.is_query(at):
            if found.cut(at + 1, ends[at] - 1, "OR") < ends[at] - 1:
                whole[own] = ends[at]
        elif word in {"WHERE", "ON"}:
            end = found.cut(at + 1, ends[own] - 1, *_ENDS)
            if found.cut(at + 1, end, "OR") < end:
                whole[own] = end

    def merges(query: int) -> bool:
        return found.cut(query + 1, ends[query] - 1, *_WHOLE) == ends[query] - 1

    @cache
    def holds_of(query: int) -> _Held:
        """What a query holds, with what MySQL merges into it."""
        tests: list[tuple[bool, bool]] = []
        constant, holds, other = False, False, query in others
        for at in range(query + 1, ends[query] - 1):
            merged = None
            if around[at][-1] != query:
                if around[at - 1][-1] != query or not found.is_query(at - 1):
                    continue
                kind, after = words[at - 2], ends[at - 1]
                if kind in {"EXISTS", "IN"}:
                    holds = True
                    after += kind == "IN"
                    if at - 1 in filters and words[after] not in {"=", "<>"}:
                        tests.append(judge(at - 1, query))
                        constant |= holds_of(at - 1).literal
                elif kind in {"FROM", "JOIN", "LATERAL"}:
                    merged = at - 1
            elif words[at - 1] in {"FROM", "JOIN", "("} and words[at + 1] != ".":
                merged = bodies.get(words[at])
                merged = None if merged in around[at] else merged
            constant |= at in filters and equals_constant(at)
            if merged is not None and merges(merged):
                inner = holds_of(merged)
                tests.extend(inner.tests)
                constant |= inner.literal
                holds |= inner.holds
                other |= inner.other
        return _Held(tuple(tests), constant, holds, other)

    def reader(query: int) -> int:
        """The query that MySQL may merge a derived table into, or the query itself."""
        while words[query - 1] in {"FROM", "JOIN", "LATERAL"} and query > 0:
            query = around[query][-1]
        return query

    def judge(query: int, holder: int) -> tuple[bool, bool]:
        """Whether a test is a loose EXISTS or one that reads no row around it, and which."""
        # The queries whose columns each condition reads.
        parts: list[set[int]] = [set()]
        for at in range(query + 1, ends[query]):
            if at in splits and query in (
                around[at][-1],
                reader(around[at][-1]),
            ):
                parts.append(set())
            elif is_column(at):
                own = owner(at)
                parts[-1].add(own if own <= query else reader(own))
        exists = words[query - 1] == "EXISTS"
        loose = any(
            min(part, default=query) < holder or holder in part and query not in part
            for part in parts
        )
        # MySQL reads one that names no row around it again only within a subquery.
        alone = holder >= 0 and holder not in bodies.values()
        alone &= not any(min(part, default=query) < query for part in parts)
        return exists and (loose or alone), exists and loose

    def within(query: int) -> bool:
        """Whether a query is a subquery, or a derived table of one or an operand there."""
        while query >= 0 and (
            words[query - 1] in {"FROM", "JOIN"}
            or not _SETS.isdisjoint({*words[query - 2 : query], words[ends[query]]})
        ):
            query = around[query][-1]
        return query >= 0 and query not in bodies.values()

    inside = [holds_of(query) for query in queries if within(query)]
    return (
        any(inner.holds for inner in inside)
        and any(
            holds_of(query).other
            or words[query - 1] in {"EXISTS", "IN"}
            and not merges(query)
            for query in queries
            if within(query)
        )
        or any(
            len(tests) > 1
            and any(loose for _, loose in tests)
            or constant
            and any(free for free, _ in tests)
            for tests, constant, *_ in map(holds_of, [-1, *queries])
        )
    )


class _Joined(NamedTuple):
    """The tables of a query, its positive tests, the tables of these and those of its
    negative tests, and the tables of positive and of negative tests at any depth."""

    tables: int = 0
    tests: int = 0
    positive: int = 0
    negative: int = 0
    semijoined: int = 0
    antijoined: int = 0


# What stands before a condition, and what ends one.
_BEFORE = {"WHERE", "ON", "AND", "OR", "NOT", "WHEN"}
_AFTER = ("AND", "OR", "THEN", ")", "JOIN", "WHERE", "GROUP", "LIMIT")


def keeps_doubles(sql: str) -> bool:
    """Whether MySQL may lose rows or return them twice where it removes the duplicates of
    a join that answers an EXISTS or an IN: beside negative tests of two or more tables, or
    where such tests read two or more tables themselves in a subquery, beside a negative
    test, or two of them in a query that joins another table."""
    return _joins(sql)[0]


def joins_no_tests(sql: str) -> bool:
    """Whether MySQL is to answer each test by itself: one of `keeps_doubles` joins more than ten
    tables at once, more than three of them those of EXISTS and IN at any depth, where
    those of NOT EXISTS and NOT IN count half, or the output of a grouped
    query has a test that holds a further one and a condition without a column."""
    doubles, crowded, constant = _joins(sql)
    return constant or doubles and crowded


@cache
def _joins(sql: str) -> tuple[bool, bool, bool]:
    """Whether a query is one of `keeps_doubles`, whether one joins too many tables, and
    whether a test in a grouped output has a condition without a column."""
    found = _Statement(sql)
    words, kinds, ends = found.words, found.kinds, found.ends
    opens = {end - 1: at for at, end in ends.items()}
    queries = {at for at in ends if found.is_query(at)}
    bodies = {
        words[opens.get(at - 2, at - 1) - 1]: at
        for at in queries
        if words[at - 1] == "AS"
    }

    def own(query: int):
        """The words of a query without those of the queries in it."""
        at, end = query + 1, len(words) - 3 if query < 0 else ends[query] - 1
        while at < end:
            yield at
            at = ends[at] if at in queries else at + 1

    @cache
    def read(query: int) -> _Joined:
        """What a query adds to the one that reads it."""
        whole = found.cut(query + 1, ends[query] - 1, *_WHOLE) == ends[query] - 1
        return joined(query) if whole else _Joined(1)

    @cache
    def joined(query: int) -> _Joined:
        parts, filtering = [_Joined()], False
        for at in own(query):
            filtering = _FILTERS.get(words[at], filtering)
            name = at + 2 * (words[at + 1] == ".")
            named = words[name + 1] == "AS" and kinds[name + 2] == "name"
            if words[at - 1] in {"FROM", "JOIN", "LATERAL"} or (
                words[at - 1] == "(" and kinds[at] == "name" and named
            ):
                if at in queries:
                    parts.append(read(at))
                elif kinds[at] == "name":
                    table = name > at or words[at] not in bodies
                    parts.append(_Joined(1) if table else read(bodies[words[at]]))
            elif at in queries and filtering and words[at - 1] in {"EXISTS", "IN"}:
                if words[ends[at] + (words[at - 1] == "IN")] in {"=", "<>"}:
                    continue
                inner = joined(at)
                count = inner.tables + inner.positive
                negative = words[at - 2] == "NOT"
                deep, anti = inner.semijoined, inner.antijoined
                parts.append(
                    _Joined(0, 0, 0, count, deep, anti + inner.tables)
                    if negative
                    else _Joined(0, 1, count, 0, deep + inner.tables, anti)
                )
        return _Joined(*map(sum, zip(*parts, strict=True)))

    def within(query: int) -> bool:
        """Whether a query is a subquery, or a derived table of one or an operand there."""
        while query >= 0 and (
            words[query - 1] in {"FROM", "JOIN"}
            or not _SETS.isdisjoint({*words[query - 2 : query], words[ends[query]]})
        ):
            query = max((at for at in queries if at < query < ends[at]), default=-1)
        return query >= 0 and query not in bodies.values()

    def is_constant(query: int) -> bool:
        """Whether a query holds a test, and a condition without a column."""
        end = ends[query] - 1
        conditions = (
            at
            for at in range(query + 1, end)
            if words[at - len(_opened(words, at)) - 1] in _BEFORE
        )
        return any(
            at in queries and words[at - 1] in {"EXISTS", "IN"}
            for at in range(query + 1, end)
        ) and any(
            "name" not in kinds[at : found.cut(at, end, *_AFTER)] for at in conditions
        )

    def shows_constant(query: int) -> bool:
        """Whether an output of a grouped query has such a test."""
        filtering, tests, grouped = False, [], False
        for at in own(query):
            filtering = _FILTERS.get(words[at], filtering)
            grouped |= words[at] == "GROUP"
            if at in queries and not filtering and words[at - 1] in {"EXISTS", "IN"}:
                tests.append(at)
        return grouped and any(map(is_constant, tests))

    doubles = crowded = constant = False
    for query in (-1, *queries):
        tables, tests, positive, negative, semijoined, antijoined = joined(query)
        doubles |= bool(tests and negative > 1 or positive > 1 and negative)
        many = tests > 1 and tables > 1 or within(query)
        doubles |= positive > 1 and many
        crowded |= semijoined > 3 and 2 * (tables + semijoined) + antijoined > 20
        constant |= shows_constant(query)
    return doubles, crowded, constant


def _opened(words: list[str], at: int) -> list[str]:
    """The parentheses that open right before a word."""
    first = at
    while words[first - 1] == "(":
        first -= 1
    return words[first:at]
