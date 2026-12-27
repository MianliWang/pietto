"""The arguments of a MySQL COUNT(DISTINCT ..) that MySQL 8.4 computes once for all rows but only
after it has begun to group them, read off the SQL text alone: a value that holds a subquery, a
placeholder or the time of the statement and no column of a row, but in a null test, which MySQL folds
for a NOT NULL one. MySQL counts one that is NULL, so a COUNT of its own stands before it in a LEAST,
as one does for each argument that binds a value."""

from __future__ import annotations

from typing import Any

from _pietto_sql_emission_pushed import (
    AGGREGATES,
    CLAUSES,
    SETS,
    _is_query,
    _nested,
    _split,
    _tree,
)


class _Statement:
    """A relation gives each column that has one value in all rows, with whether that is late."""

    def __init__(self, sql, never_null):
        self.never_null = never_null
        self.relations: dict[Any, dict[Any, bool]] = {}
        self.single: set[tuple[str, str]] = set()
        self.wrong: list[Any] = []
        tokens = _tree(sql)
        if tokens[0] == "WITH":
            at = 1
            while True:
                name, names, at = tokens[at], None, at + 1
                if tokens[at] != "AS":
                    names, at = _split(tokens[at], {","}), at + 1
                self.relations[name] = self.query(tokens[at + 1], {}, names)
                at += 2
                if tokens[at] != ",":
                    break
                at += 1
            tokens = tokens[at:]
        self.query(tokens, {}, None)

    def query(self, tokens, outer, names):
        parts = [
            part[1:] if part[:1] in (["ALL"], ["DISTINCT"]) else part
            for part in _split(tokens, SETS)
        ]
        found = [
            self.query(part[0], outer, names)
            if part and isinstance(part[0], list) and _is_query(part[0])
            else self.select(part, outer, names)
            for part in parts
        ]
        return found[0] if len(found) == 1 else {}

    def select(self, tokens, outer, names):
        if tokens[:1] != ["SELECT"]:
            return {}
        clauses: dict[str, list[Any]] = {}
        clause: list[Any] = []
        for token in tokens:
            if isinstance(token, str) and token in CLAUSES:
                clause = clauses[token] = []
            else:
                clause.append(token)
        scope = {**outer, **self.inputs(clauses.get("FROM", []), outer)}
        self.single |= {
            (str(alias).strip("`"), str(name).strip("`"))
            for alias, relation in scope.items()
            for name in relation
        }
        for clause in clauses.values():
            self.counts(clause, scope)
        items = _split(clauses["SELECT"], {","})
        if items == [["*"]]:
            (relation,) = self.inputs(clauses["FROM"], outer).values()
            return relation
        columns = {}
        for at, item in enumerate(items):
            value = item[:-2] if item[-2:-1] == ["AS"] else item
            late = None if "GROUP" in clauses else self.late(value, scope)
            if late is not None:
                columns[names[at][0] if names else str(item[-1])] = late
        return columns

    def inputs(self, tokens, outer):
        found, at = {}, 0
        while at < len(tokens):
            name, at = tokens[at], at + 1
            if not isinstance(name, list) and name[0] != "`":
                continue
            alias = name
            if tokens[at : at + 1] == ["AS"]:
                alias, at = tokens[at + 1], at + 2
            elif isinstance(name, list) or tokens[at : at + 1] == ["."]:
                continue
            names = None
            if tokens[at : at + 1] and isinstance(tokens[at], list):
                names = _split(tokens[at], {","})
            found[alias] = (
                self.query(name, outer, names)
                if isinstance(name, list)
                else {}
                if tokens[at - 4 : at - 3] == ["."]
                else self.relations.get(name, {})
            )
        return found

    def late(self, value, scope, inside=False):
        """Whether the one value in all rows is late; None where a row has its own."""
        if value[-2:] == ["IS", "NULL"] or value[-3:] == ["IS", "NOT", "NULL"]:
            return bool(self.late(value[: value.index("IS")], scope, True))
        late = _is_query(value) or "?" in value or "UTC_TIMESTAMP" in value
        for at, token in enumerate(value):
            after = value[at + 1] if at + 1 < len(value) else None
            if isinstance(token, list):
                read = self.late(token, scope, True)
            elif after == "." and token in scope:
                read = scope[token].get(value[at + 2])
            elif token == "OVER" or (
                not inside and AGGREGATES.match(token) and isinstance(after, list)
            ):
                read = None
            else:
                continue
            if read is None:
                return None
            late |= read
        return late

    def counts(self, tokens, scope, least=False):
        for at, token in enumerate(tokens):
            if isinstance(token, list):
                if _is_query(token):
                    self.query(token, scope, None)
                else:
                    self.counts(token, scope, tokens[at - 1 : at] == ["LEAST"])
            elif token == "COUNT" and tokens[at + 1][:1] == ["DISTINCT"]:
                arguments = [
                    argument[:-2] if argument[-2:-1] == ["COLLATE"] else argument
                    for argument in _split(tokens[at + 1][1:], {","})
                ]
                # A COALESCE of one value keeps MySQL from an index and changes no value.
                arguments = [
                    argument[1]
                    if argument[:1] == ["COALESCE"] and "," not in argument[1]
                    else argument
                    for argument in arguments
                ]
                bound = any(
                    "?" in part
                    for argument in arguments
                    for part in (argument, *_nested(argument))
                )
                needed = [
                    argument
                    for argument in arguments
                    if bound
                    or self.late(argument, scope)
                    and _text(argument) not in self.never_null
                ]
                before = _split(tokens[:at], {","})[:-1] if least else []
                if [["COUNT", argument] for argument in needed] != before:
                    self.wrong.append((needed, before))


def _text(tokens):
    return "".join(
        f"({_text(token)})" if isinstance(token, list) else token.replace(" ", "")
        for token in tokens
    )


def single_columns(sql):
    """The alias and the name of each column that has one value in all rows of its relation."""
    return frozenset(_Statement(sql, ()).single)


def single_position(sides, same, single):
    """Which side of a test of two Decimals stands in a COALESCE, None where neither does: such a
    column beside a value that is no literal, and for `<=>` a column beside any value of that kind;
    `sides` as `single_side` keeps them."""
    for at in (0, 1):
        value = 1 - at if same else at
        _, near, _, reads, _ = sides[value]
        once = near and all(read in single for read in reads)
        if once and sides[at][0] and not sides[1 - value][2]:
            return at
    return None


def miscounted(sql, never_null):
    """The arguments that need a COUNT before their COUNT(DISTINCT ..), with the COUNTs before it,
    where the two differ; `never_null` has the texts of arguments that are never NULL."""
    return _Statement(sql, {text.replace(" ", "") for text in never_null}).wrong
