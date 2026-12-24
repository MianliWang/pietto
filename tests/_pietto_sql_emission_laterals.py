"""The fixed decoder's rule of the relations that MySQL must not merge beside a LATERAL
table, read from the statement's SQL."""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Any

from _pietto_sql_emission_state import _State

_SUBQUERIES = {"exists", "in", "membership", "scalar"}


@dataclass
class _Part:
    """The columns that a SELECT item, an ON or a WHERE reads outside its subqueries, as alias
    and name, and the subqueries, each with the token of the read that opens it."""

    refs: list[tuple[str, str]] = field(default_factory=list)
    subqueries: list[tuple[Any, _Block]] = field(default_factory=list)
    label: str | None = None


@dataclass
class _Table:
    """The name of a CTE, a derived table, or None for a table of the database."""

    what: Any = None
    join: str | None = None
    lateral: bool = False
    on: _Part = field(default_factory=_Part)


@dataclass
class _Block:
    """One SELECT."""

    outer: _Block | None
    opening: Any = None
    items: list[_Part] = field(default_factory=list)
    tables: dict[str, _Table] = field(default_factory=dict)
    where: _Part = field(default_factory=_Part)
    whole: bool = False  # MySQL merges it into no reader.
    ordered: bool = False

    def openings(self):
        return {self.opening} | (self.outer.openings() if self.outer else set())

    def derived(self):
        whats = [table.what for table in self.tables.values()]
        return [what for what in whats if isinstance(what, _Block)]

    def is_whole(self):
        return self.whole or any(block.is_whole() for block in self.derived())

    def all_subqueries(self):
        """Those of its expressions and of its derived tables, each before those in it."""
        for block in self.derived():
            yield from block.all_subqueries()
        ons = [table.on for table in self.tables.values()]
        for part in [*self.items, *ons, self.where]:
            for opening, block in part.subqueries:
                yield opening, block
                yield from block.all_subqueries()


@dataclass
class _Select:
    """A SELECT as MySQL plans it, once it has merged each earlier one that it can."""

    reads: list[int] = field(default_factory=list)
    refills: bool = False
    joins: bool = False
    outer: bool = False
    tested: set[int] = field(default_factory=set)
    merges: bool = False


def _parse(tokens, at, outer):
    """The arms of a UNION ALL from the SELECT at ``at``, and where they end."""
    arms = []
    while True:
        block, at = _select(tokens, at, outer)
        arms.append(block)
        if tokens[at][1] != "UNION":
            return arms, at
        at += 2


def _select(tokens, at, outer):
    block, depth, table = _Block(outer), 0, None
    part = _Part()
    block.items.append(part)
    at += 1
    while True:
        kind, text, opening = tokens[at]
        following = tokens[at + 1][1] if at + 1 < len(tokens) else None
        if kind == "mark":
            block.whole = True
        elif kind == "name" and table is not None:
            if tokens[at - 1][1] == "AS":
                block.tables[text], table, part = table, None, table.on
            elif following == ".":
                at += 2
            else:
                table.what = text
        elif kind == "name" and following == ".":
            part.refs.append((text, tokens[at + 2][1]))
            at += 2
        elif kind == "name":
            part.label = text
        elif text == "(" and following == "SELECT":
            arms, at = _parse(tokens, at + 1, block)
            if len(arms) > 1:
                arms[0].whole = True
            if table is not None:
                table.what = arms[0]
            else:
                # A subquery that no token of its own opens is a part of a value.
                arms[0].opening = None if opening in block.openings() else opening
                part.subqueries.append((arms[0].opening, arms[0]))
        elif text == "(":
            depth += 1
        elif text == ")" and depth:
            depth -= 1
        elif kind == "word" and not depth:
            if text in {")", "UNION", "INTERSECT", "EXCEPT", ""}:
                return block, at
            if text == "," and part in block.items:
                part = _Part()
                block.items.append(part)
            elif text == "FROM":
                table = _Table()
            elif text in {"LEFT", "RIGHT", "INNER", "CROSS"} and following == "JOIN":
                table = _Table(join=text)
            elif text == "LATERAL":
                assert table is not None
                table.lateral = True
            elif text == "WHERE":
                part = block.where
            elif text in {"GROUP", "HAVING", "ORDER", "LIMIT", "WINDOW"}:
                block.ordered |= text == "ORDER"
                part = _Part()
        at += 1


def _separated(selects, kept):
    """The SELECTs to keep apart, those of ``kept`` among them, each with whether by the LIMIT;
    or None and the one to keep apart first where a condition makes inner JOINs of outer ones
    beside a LATERAL table: the last of them that the table is filled for, or else the table
    before the first."""
    found = dict(kept)
    holders: dict[int, int] = {}
    # Of each SELECT: whether its merged SQL reads a LATERAL table and whether it JOINs
    # another, and its outer JOINs.
    merged: list[tuple[bool, bool, set[int]]] = []
    for index, select in enumerate(selects):
        for outer in select.tested & set(holders):
            found[holders[outer]] = True
        refills, joins = select.refills, select.joins
        outers = {index} if select.outer else set()
        for read in select.reads:
            refilled, joined_in, outer_in = merged[read]
            dropped = outer_in & select.tested
            if (select.refills and joined_in) or (refilled and select.joins):
                found[read] = bool(dropped)
                holders.update(dict.fromkeys(outer_in, read))
                merged[read] = False, False, set()
                continue
            if dropped and (select.refills or refilled):
                before = {
                    outer
                    for outer in dropped
                    if select.refills
                    or any(s.refills and outer in m[2] for s, m in zip(selects, merged))
                }
                tables = [r for o in dropped for r in selects[o].reads if merged[r][0]]
                if tables and not before:
                    return None, {min(tables): False}
                return None, {max(before or dropped): True}
            refills |= refilled
            joins |= joined_in or bool(dropped)
            outers |= outer_in - select.tested
        if index in kept:
            holders.update(dict.fromkeys(outers, index))
        whole = index in kept or not select.merges
        merged.append((False, False, set()) if whole else (refills, joins, outers))
    return found, {}


class _Laterals(_State):
    def lexed(self):
        """The bodies of the CTEs and of the statement (None), each as names, the words and
        signs of the syntax, and marks where MySQL keeps a SELECT whole; a copy, or a
        SELECT of all its rows, is its CTE's name. Each word has the opening token of the
        innermost read of a relation around it."""
        bodies: dict[Any, list[tuple[str, str, Any]]] = {None: []}
        openings: list[tuple[str, str, int] | None] = [None]
        name, laterals, copy = None, 0, None
        for interval, text in self.lexical:
            role, subject = interval["role"], interval["subject"]
            family, _, side = role.rpartition("_")
            if copy is not None:
                copy = None if (role, subject) == ("copy_close", copy) else copy
            elif role in {"cte_name", "with_body"}:
                name = text if role == "cte_name" else None
                # The statement's own body stands last, after those that it reads.
                bodies.pop(name, None)
                bodies[name] = []
            elif (
                role.startswith(("cte_", "terminal_", "shared_"))
                and role != "cte_reference"
                or role == "with"
            ):
                pass
            elif role == "copy_open":
                copy = subject
                cte = next(c[1] for c in self.cte_copies if c[0] == copy)
                bodies[name].append(("name", cte, None))
            else:
                laterals += {"lateral_open": 1, "lateral_close": -1}.get(role, 0)
                if side == "open" and family in _SUBQUERIES:
                    openings.append((family, subject["kind"], subject["position"]))
                if (
                    role in {"group_by", "distinct", "limit"}
                    or role.startswith(("aggregate_", "window_"))
                    or role == "every_row"
                    and laterals
                ):
                    bodies[name].append(("mark", "", None))
                if interval["kind"] == "identifier":
                    bodies[name].append(("name", text, None))
                elif interval["kind"] == "syntax":
                    text = re.sub(r"/\*.*?\*/", " ", text)
                    words = re.findall(r"'(?:[^']|'')*'|\w+|[^\s\w]", text)
                    bodies[name] += [("word", word, openings[-1]) for word in words]
                if side == "close" and family in _SUBQUERIES:
                    openings.pop()
        return bodies

    def laterals_apart(self, stored):
        """The CTEs that MySQL must not merge beside a LATERAL table that it does not merge,
        each with whether it ends in the LIMIT that keeps every row, else in HAVING TRUE.
        MySQL 8.4.12 joins the rows of such a table to other rows where a hash JOIN above it
        goes to disk, so a SELECT with one reads one other table: no JOIN but an outer JOIN
        or an antijoin stands beside it once MySQL has merged each CTE that it can, but the
        ``stored``. A condition on a column that an outer JOIN fills with NULL makes an inner
        JOIN of it: the earlier of the two is kept apart from the other, the one with the
        outer JOIN by the LIMIT."""
        joined = {
            (test["kind"], test["position"])
            for tests, compared, *_ in self.conditions
            for test, semijoin in tests
            if semijoin and test not in compared
        }
        selects: list[_Select] = []
        at: dict[Any, int] = {}
        columns: dict[str, list[set[int]]] = {}

        def published(what, name):
            if isinstance(what, str):
                known = columns.get(what)
                return known[int(name[1:])] if known else set()
            if what is None or what.is_whole():
                return set()
            found = [item for item in what.items if item.label == name]
            return filled(found[0].refs, what) if found else set()

        def filled(refs, block, own=False):
            """The outer JOINs that may fill these columns with NULL; ``own`` leaves out those
            that a derived table reads of a SELECT around it."""
            found = set()
            for alias, name in refs:
                scope = block
                while scope is not None and alias not in scope.tables:
                    scope = None if own else scope.outer
                if scope is not None:
                    found |= published(scope.tables[alias].what, name)
            return found

        def tests(part, select):
            for opening, block in part.subqueries:
                if opening is not None and opening[1:] in joined:
                    select.joins = True
                    test(opening, block, select)

        def test(opening, block, select):
            relation(block, select)
            if opening is not None and opening[0] == "in":
                select.tested |= filled(block.items[0].refs, block)

        def relation(what, select, own=False):
            if isinstance(what, str):
                select.reads += [at[what]] if what in at else []
            elif what is not None:
                for table in what.tables.values():
                    relation(table.what, select, own)
                select.tested |= filled(what.where.refs, what, own)
                tests(what.where, select)

        def planned(block):
            select, before = _Select(), set()
            for alias, table in block.tables.items():
                inner = table.join in {None, "INNER", "CROSS"}
                extended = {alias} if table.join == "LEFT" else before
                refs = [r for r in table.on.refs if inner or r[0] in extended]
                select.tested |= filled(refs, block)
                if inner:
                    tests(table.on, select)
                if table.lateral and table.what.is_whole():
                    selects.append(_Select())
                    relation(table.what, selects[-1])
                    select.refills = True
                else:
                    relation(table.what, select, own=not inner)
                    select.joins |= inner and table.join is not None
                    select.outer |= not inner
                before = before | {alias}
            select.tested |= filled(block.where.refs, block)
            tests(block.where, select)
            return select

        kinds = {
            text: interval["subject"]["kind"]
            for interval, text in self.lexical
            if interval["role"] == "cte_name"
        }
        ordered = set()
        for name, tokens in self.lexed().items():
            if kinds.get(name) in {"set_body", "values_body"}:
                continue
            arms, _ = _parse([*tokens, ("word", "", None)], 0, None)
            for block in arms:
                for opening, subquery in block.all_subqueries():
                    select = _Select()
                    test(opening, subquery, select)
                    selects.append(select)
                select = planned(block)
                select.merges = (
                    len(arms) == 1
                    and not block.whole
                    and not any(
                        table.what.is_whole()
                        for table in block.tables.values()
                        if isinstance(table.what, _Block) and not table.lateral
                    )
                    and name not in stored
                )
                own = len(selects)
                if select.merges and name is not None:
                    *left, last = block.tables
                    extended = {"LEFT": [last], "RIGHT": left}
                    fills = extended.get(str(block.tables[last].join), [])
                    columns[name] = [
                        filled(item.refs, block)
                        | {own for alias, _ in item.refs if alias in fills}
                        for item in block.items
                    ]
                if block.ordered:
                    ordered.add(name)
                at[name] = own
                selects.append(select)

        found = None
        kept: dict[int, bool] = {}
        while found is None:
            found, more = _separated(selects, kept)
            kept |= more
        names = {index: name for name, index in at.items()}
        return {
            names[index]: limit or names[index] in ordered
            for index, limit in found.items()
        }
