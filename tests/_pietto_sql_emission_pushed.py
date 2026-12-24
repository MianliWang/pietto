"""The equalities of a MySQL statement that MySQL 8.4.12 may misread, read off its SQL text alone.

MySQL pushes a condition into a relation that it stores: into each SELECT of a UNION, and below a
GROUP BY, DISTINCT or window on their keys. Where a SELECT there keeps an outer JOIN, an equality
of a column of its NULL-extended side with another column can cost the outer JOIN its own test.
Such an equality has the first of the two in a COALESCE."""

from __future__ import annotations

import re
from typing import Any

from _pietto_sql_emission import _need

TOKEN = re.compile(
    r"`(?:[^`]|``)*`|'(?:[^'\\]|\\.|'')*'|/\*.*?\*/|\w+|[(),.?]|[^\s\w`'(),.?]+", re.S
)
SETS = {"UNION", "INTERSECT", "EXCEPT"}
CLAUSES = {"SELECT", "FROM", "WHERE", "GROUP", "HAVING", "WINDOW", "ORDER", "LIMIT"}
JOINS = {"INNER", "LEFT", "RIGHT", "CROSS", "JOIN"}
AGGREGATES = re.compile(
    r"(COUNT|SUM|AVG|MIN|MAX|ANY_VALUE|JSON_ARRAYAGG|GROUP_CONCAT|(STD|VAR)\w*)$"
)


def _tree(sql):
    """The tokens of the text, each pair of parentheses a list of its own."""
    stack: list[list[Any]] = [[]]
    for token in TOKEN.findall(sql):
        if token.startswith("/*"):
            continue
        if token == "(":
            stack[-1].append([])
            stack.append(stack[-1][-1])
        elif token == ")":
            stack.pop()
        else:
            stack[-1].append(token)
    _need(len(stack) == 1, "balanced parentheses")
    return stack[0]


def _split(tokens, separators):
    parts: list[list[Any]] = [[]]
    for token in tokens:
        if isinstance(token, str) and token in separators:
            parts.append([])
        else:
            parts[-1].append(token)
    return parts


def _is_query(tokens):
    while tokens and isinstance(tokens[0], list):
        if tokens[1:2] and tokens[1] not in SETS | {"ORDER", "LIMIT"}:
            return False
        tokens = tokens[0]
    return bool(tokens) and tokens[0] in {"SELECT", "VALUES"}


def _nested(tokens):
    """The lists of a token list, outermost first."""
    for token in tokens:
        if isinstance(token, list):
            yield token
            yield from _nested(token)


class _Statement:
    """A place is a table's path of reads, the position in `stored` of a column that MySQL stores,
    and the outer JOINs that NULL-extend it."""

    def __init__(self, sql):
        self.relations: dict[Any, Any] = {}
        self.stored: list[list[Any]] = []
        self.reads = 0
        self.found: list[tuple[int | None, int | None]] = []
        tokens = _tree(sql)
        if tokens[0] == "WITH":
            at = 1
            while True:
                name, names, at = tokens[at], None, at + 1
                if isinstance(tokens[at], list):
                    names, at = _split(tokens[at], {","}), at + 1
                _need(tokens[at] == "AS", "a CTE body")
                self.relations[name] = self.query(tokens[at + 1], {}, names)
                at += 2
                if tokens[at] != ",":
                    break
                at += 1
            tokens = tokens[at:]
        self.query(tokens, {}, None)

    def query(self, tokens, outer, names):
        """A relation: the place of each column by its name."""
        parts = [
            part[1:] if part[:1] in (["ALL"], ["DISTINCT"]) else part
            for part in _split(tokens, SETS)
        ]
        if len(parts) == 1:
            part = parts[0]
            if part and isinstance(part[0], list) and _is_query(part[0]):
                found = self.query(part[0], outer, names)
                return self.whole(found) if len(part) > 1 else found
            return self.select(part, outer, names)
        read = [self.query(part, outer, None) for part in parts]
        labels = [name[0] for name in names] if names else list(read[0])
        if "LIMIT" in parts[-1]:
            return self.whole(labels)
        places = zip(*(item.values() for item in read), strict=True)
        return {
            label: self.store(selects)
            for label, selects in zip(labels, places, strict=True)
        }

    @staticmethod
    def whole(labels):
        """A relation that a LIMIT keeps as it is."""
        return {label: ((), None, frozenset()) for label in labels}

    def store(self, places):
        self.stored.append(list(places))
        return (), len(self.stored) - 1, frozenset()

    def select(self, tokens, outer, names):
        if tokens[0] == "VALUES":
            _need(names is not None, "VALUES without column names")
            return self.whole(name[0] for name in names)
        clauses: dict[str, list[Any]] = {}
        clause: list[Any] = []
        for token in tokens:
            if isinstance(token, str) and token in CLAUSES:
                _need(token not in clauses, "a clause once")
                clause = clauses[token] = []
            else:
                clause.append(token)
        items = clauses["SELECT"]
        distinct = items[:1] == ["DISTINCT"]
        scope: dict[Any, Any] = dict(outer)
        own: list[str] = []
        self.joins(clauses.get("FROM", []), scope, own)
        # A bare name is a column of the one input.
        scope[""] = scope[own[0]] if len(own) == 1 else None
        if "WHERE" in clauses:
            self.condition(clauses["WHERE"], scope, True)
        for word in ("GROUP", "HAVING", "ORDER"):
            self.condition(clauses.get(word, []), scope, None)
        windows = {
            part[0]: part[2]
            for part in _split(clauses.get("WINDOW", []), {","})
            if part
        }
        keys: set[Any] | None = None
        if "GROUP" in clauses:
            keys = {self.reference(key) for key in _split(clauses["GROUP"][1:], {","})}
        columns: dict[Any, Any] = {}
        subquery = False
        items = _split(items[distinct:], {","})
        for at, item in enumerate(items):
            label = (
                names[at][0]
                if names
                else at
                if isinstance(item[-1], list)
                else item[-1]
            )
            value = item[:-2] if item[-2:-1] == ["AS"] else item
            self.condition(value, scope, None)
            subquery |= any(_is_query(part) for part in _nested(value))
            for part in (value, *_nested(value)):
                for name, argument, after in zip(
                    part, part[1:], [*part[2:], None], strict=False
                ):
                    if name == "OVER":
                        keys = keys or set()
                        if isinstance(argument, str):
                            argument = windows[argument]
                        if argument[:1] == ["PARTITION"]:
                            partition: list[Any] = []
                            for token in argument[2:]:
                                if token in ("ORDER", "ROWS", "RANGE", "GROUPS"):
                                    break
                                partition.append(token)
                            keys |= {
                                self.reference(key) for key in _split(partition, {","})
                            }
                    elif (
                        isinstance(name, str)
                        and AGGREGATES.match(name)
                        and isinstance(argument, list)
                        and after != "OVER"
                    ):
                        keys = keys or set()
            columns[label] = self.reference(value)
        if "LIMIT" in clauses:
            return self.whole(columns)
        # MySQL merges no SELECT with a HAVING, `HAVING TRUE` among them.
        stored = distinct or keys is not None or subquery or "HAVING" in clauses
        for label, read in columns.items():
            place = self.place(read, scope) if keys is None or read in keys else None
            if place and read[0] not in ("", *own):
                # A LATERAL's column of an outer row is that row's to its reader.
                place = ((None, *place[0]), *place[1:])
            columns[label] = self.store([place]) if stored else place
        return columns

    def joins(self, tokens, scope, own):
        """Know each input in the scope, whose aliases are the scope's `own`."""
        at, kind = 0, None
        while at < len(tokens):
            lateral = tokens[at] == "LATERAL"
            at += lateral
            name, at = tokens[at], at + 1
            if tokens[at : at + 1] == ["."]:
                name, at = None, at + 2
            alias, at = name, at
            if tokens[at : at + 1] == ["AS"]:
                alias, at = tokens[at + 1], at + 2
            names = None
            if at < len(tokens) and isinstance(tokens[at], list):
                names, at = _split(tokens[at], {","}), at + 1
            if isinstance(name, list):
                relation = self.query(name, scope if lateral else {}, names)
            else:
                relation = self.relations.get(name)
            self.reads += 1
            scope[alias] = (relation, self.reads, set())
            on: list[Any] = []
            if tokens[at : at + 1] == ["ON"]:
                at += 1
                while at < len(tokens) and not (
                    isinstance(tokens[at], str) and tokens[at] in JOINS
                ):
                    on.append(tokens[at])
                    at += 1
                scope[""] = None
                self.condition(on, scope, True)
            if kind == "LEFT":
                scope[alias][2].add(("join", self.reads))
            for earlier in own if kind == "RIGHT" else ():
                scope[earlier][2].add(("join", self.reads))
            own.append(alias)
            if at < len(tokens):
                kind = tokens[at]
                _need(kind in JOINS, "a JOIN")
                at += 1 + (kind != "JOIN")

    def reference(self, value):
        """The alias and name of a bare column; MySQL drops a unary plus."""
        while True:
            if value[:1] == ["+"]:
                value = value[1:]
            elif len(value) == 1 and isinstance(value[0], list):
                value = value[0]
            else:
                break
        if not all(isinstance(t, str) and (t[0] == "`" or t == ".") for t in value):
            return None
        return (
            ("", *value)[-2:]
            if len(value) == 1
            else tuple(value[::2])
            if len(value) == 3
            else None
        )

    def place(self, read, scope):
        found = read and scope.get(read[0])
        if not found:
            return None
        columns, entry, extended = found
        place = ((), None, frozenset()) if columns is None else columns.get(read[1])
        if place is None:
            return None
        path, stored, joins = place
        if path[:1] == (None,):
            return path[1:], stored, joins
        joins = {(entry, *join) for join in joins} | extended
        return (entry, *path), stored, joins

    def condition(self, tokens, scope, holds):
        """Find each equality of two columns that a row must pass. `holds` is what the condition
        must be once each NOT is pushed in, and None where no row depends on it."""
        if (
            len(tokens) == 1
            and isinstance(tokens[0], list)
            and not _is_query(tokens[0])
        ):
            return self.condition(tokens[0], scope, holds)
        logical = {"AND", "OR"} & {t for t in tokens if isinstance(t, str)}
        if logical and "BETWEEN" not in tokens and "CASE" not in tokens:
            for part in _split(tokens, logical):
                self.condition(part, scope, holds)
            return None
        if tokens[:1] == ["NOT"]:
            return self.condition(
                tokens[1:], scope, None if holds is None else not holds
            )
        for word, equal in (
            (["="], True),
            (["<>"], False),
            (["NOT", "IN"], False),
            (["IN"], True),
        ):
            at = next(
                (i for i in range(len(tokens)) if tokens[i : i + len(word)] == word), 0
            )
            if at:
                sides = tokens[:at], tokens[at + len(word) :]
                self.equality(sides, scope, holds is equal)
                break
        for part in tokens:
            if isinstance(part, list):
                if _is_query(part):
                    self.query(part, scope, None)
                else:
                    self.condition(part, scope, None)
        return None

    def equality(self, sides, scope, tested):
        actual, reads = None, []
        for position, side in enumerate(sides):
            while len(side) == 1 and isinstance(side[0], list):
                side = side[0]
            if side[:1] == ["COALESCE"] and len(side) == 2:
                parts = _split(side[1], {","})
                if parts[1:] in ([], parts[:1]) and self.reference(parts[0]):
                    actual, side = position, parts[0]
            reads.append(self.place(self.reference(side), scope))
        expected = None
        if tested and None not in reads:
            expected = self.loses(*reads)
        if (expected, actual) != (None, None):
            self.found.append((expected, actual))

    def loses(self, one, other):
        """The position of the operand of the NULL-extended side."""
        pending, seen = [(one, other)], set()
        while pending:
            one, other = pending.pop()
            pair = one[1], other[1]
            if None in pair or one[0] != other[0] or pair in seen:
                continue
            seen.add(pair)
            for left, right in zip(*(self.stored[item] for item in pair), strict=True):
                if left is None or right is None:
                    continue
                if right[2] - left[2]:
                    return 1
                if left[2] - right[2]:
                    return 0
                pending.append((left, right))
        return None


def misread_equalities(sql):
    """Of each equality of two columns that MySQL may misread, or that has one in a COALESCE, the
    position of the operand that needs it and of the one that has it."""
    return _Statement(sql).found
