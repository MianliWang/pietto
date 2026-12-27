"""The equalities of a MySQL statement that MySQL 8.4.12 may misread, read off its SQL text alone.

MySQL pushes a condition into a relation that it stores: into each SELECT of a UNION, and below a
GROUP BY, DISTINCT or window on their keys. Where a SELECT there keeps an outer JOIN, an equality
of a column of its NULL-extended side with another column can cost the outer JOIN its own test.
Such an equality has the first of the two in a COALESCE. Any other that MySQL pushes there counts
with the conditions of that SELECT, and can make it misread an outer JOIN as below.

Where a LEFT or RIGHT JOIN stands on the NULL-extended side of another, in an antijoin or in a
LATERAL table that MySQL merges, an equality there with a column from outside is misread too, if
MySQL takes its other column for one with two of the side that the inner JOIN keeps, or with one
that an OR of the inner ON compares. Each equality there with a column from outside then has that
column in a COALESCE, unless a later comparison or `IS NOT NULL` removes the missing rows of the
JOIN around: a relation that is read once then keeps its SQL, and one that is read more often has
a later equality that crosses that JOIN in a COALESCE too."""

from __future__ import annotations

import collections
import re
from typing import Any

from _pietto_sql_emission import _need

TOKEN = re.compile(
    r"`(?:[^`]|``)*`|'(?:[^'\\]|\\.|'')*'|/\*.*?\*/|\w+|[(),.?]|[^\s\w`'(),.?]+", re.S
)
GUARD = re.compile(r"`(kept|bare)\d*`")
# An equality of two columns that MySQL is to take for none: `COALESCE(a) = b AND a = COALESCE(b)`.
TWICE_EQUAL = re.compile(
    r"\(COALESCE\((`[^`]+`\.`[^`]+`)\) (=|<>) (`[^`]+`\.`[^`]+`) (?:AND|OR)"
    r" \1 \2 COALESCE\(\3\)\)"
)
EQUAL = re.compile(r"\((`[^`]+`\.`[^`]+`) (=|<>) (`[^`]+`\.`[^`]+`)\)")
SETS = {"UNION", "INTERSECT", "EXCEPT"}
COMPARISONS = ("=", "<>", "<", "<=", ">", ">=")
# The words of a value that is NULL where one of its columns is.
STRICT = {"+", "-", "*", ".", ",", "?", "X", "ABS", "AS", "CAST", "CHAR", "CHARACTER"}
STRICT |= {
    "CHAR_LENGTH",
    "COLLATE",
    "DATE",
    "DAY",
    "DECIMAL",
    "DIV",
    "DOUBLE",
    "FALSE",
    "INSTR",
}
STRICT |= {"LEFT(", "MONTH", "REGEXP_LIKE", "RIGHT(", "SET", "SIGNED", "TRIM", "TRUE"}
STRICT |= {"YEAR", "_binary", "_utf8mb4", "utf8mb4", "utf8mb4_0900_bin"}
CLAUSES = {"SELECT", "FROM", "WHERE", "GROUP", "HAVING", "WINDOW", "ORDER", "LIMIT"}
JOINS = {"INNER", "LEFT", "RIGHT", "CROSS", "JOIN"}
AGGREGATES = re.compile(
    r"(COUNT|SUM|AVG|MIN|MAX|ANY_VALUE|JSON_ARRAYAGG|GROUP_CONCAT|(STD|VAR)\w*)$"
)


class _Join:
    """A LEFT or RIGHT JOIN, or an antijoin: its key; the equalities of its ON, `own` of them, with
    those that MySQL moves there from a JOIN around, each side with whether the JOIN keeps it;
    whether the side that it extends holds an outer JOIN; the JOINs around; the places of the
    columns that are not NULL where its ON is true; whether the statement reads its relation more
    than once; and the equalities of its ON that have a computed side, as `_Nested.computed`. An
    antijoin has no key."""

    def __init__(
        self,
        join,
        on,
        own,
        nest=False,
        within=(),
        present=(),
        shared=False,
        computed=(),
        hashes=False,
    ):
        self.join, self.on, self.own, self.nest = join, [*on], own, nest
        self.within, self.present, self.shared = [*within], present, shared
        self.computed, self.hashes = [*computed], hashes

    def copy(self, of=lambda join: join, place=lambda place: place, once=True):
        return _Join(
            self.join and of(self.join),
            [(f, [(place(p), k) for p, k in sides], h) for f, sides, h in self.on],
            self.own,
            self.nest,
            map(of, self.within),
            _Present(map(place, self.present), map(place, self.present.maybe)),
            self.shared or not once,
            [[[(place(p), k) for p, k in side] for side in e] for e in self.computed],
            self.hashes,
        )

    def required(self):
        return _pairs(self.on)

    def twice(self):
        """The columns that its ON makes equal to two columns of the side that it keeps."""
        kept = {p[3] for _, sides, h in self.on if h < 2 for p, keeps in sides if keeps}
        classes = [_equal({column}, self.required()) for column in kept]
        lost = {c for one in classes if len(one & kept) > 1 for c in one}
        for equality in self.computed:
            for side in equality:
                # MySQL finds no column of one side in the place of one that a value of two reads.
                if len({place[3] for place, _ in side}) > 1:
                    for place, keeps in side:
                        one = _equal({place[3]}, self.required())
                        lost |= one if keeps and one <= kept | {place[3]} else set()
        return lost


def _told(computed, of):
    """These equalities, each column told `of` what it was."""
    return [[[(p, of(k)) for p, k in side] for side in sides] for sides in computed]


def _pairs(items):
    """The columns of each equality of these that a row passes."""
    return [{one[3], other[3]} for _, ((one, _), (other, _)), h in items if h < 2]


class _Nested:
    """The LEFT and RIGHT JOINs and the antijoins of a SELECT that a merge brings along, and the
    equalities that its rows pass, each side with whether it is of a captured row. Of each JOIN for
    whose sake equalities are coalesced `around` knows these, and whether the statement reads it
    more than once. `computed` has the other equalities that its rows pass, those that are not of
    two columns to MySQL: the columns of each side. `either` has the same two of the conditions that
    are ones of this SELECT only where MySQL joins a test, or finds that a sum is not NULL. `merged`
    says that a relation is among the inputs that MySQL merges."""

    def __init__(
        self,
        joins=(),
        rows=(),
        around=(),
        computed=(),
        merged=False,
        either=((), ()),
    ):
        self.joins, self.rows, self.around = [*joins], [*rows], [*around]
        self.computed, self.merged = [*computed], merged
        self.either = [*either[0]], [*either[1]]

    def through(self, entry, once):
        """These where a SELECT reads their relation as `entry`, the statement `once`."""

        def place(item):
            path, stored, extended, column = item
            extended = frozenset((entry, *join) for join in extended)
            return (entry, *path), stored, extended, (entry, *column)

        def sides(items):
            return [(p if captured else place(p), captured) for p, captured in items]

        def rows(items):
            return [(found, sides(both), holds) for found, both, holds in items]

        def computed(items):
            return [[*map(sides, equality)] for equality in items]

        return _Nested(
            (j.copy(lambda join: (entry, *join), place, once) for j in self.joins),
            rows(self.rows),
            (
                ((entry, *join), lost, shared or not once)
                for join, lost, shared in self.around
            ),
            computed(self.computed),
            True,
            (rows(self.either[0]), computed(self.either[1])),
        )

    def copy(self):
        return _Nested(
            (j.copy() for j in self.joins),
            self.rows,
            self.around,
            self.computed,
            self.merged,
            self.either,
        )

    def passes(self, on, present, apply=True):
        """Know the equalities of a condition that each row passes, and the places of the columns
        that are not NULL there. `apply` is False where another SELECT has the same text."""
        present, inner = _Present(present, present.maybe), []
        while at := [
            j for j in self.joins if any(j.join in place[2] for place in present)
        ]:
            # MySQL makes it an inner one, and its ON can do so with others in turn.
            self.joins.remove(at[0])
            present += at[0].present
            present.maybe += at[0].present.maybe
            inner.append(at[0].join)
            self.rows += [
                (f, [(p, False) for p, _ in sides], h)
                for f, sides, h in at[0].on
                if h < 2
            ]
            self.computed += _told(at[0].computed, lambda _: False)
        for join in self.joins:
            join.within = [key for key in join.within if key not in inner]
        if any(join.join in place[2] for place in present.maybe for join in self.joins):
            # MySQL can know that a sum of these is not NULL, and count the JOIN as an inner one.
            both = self.copy()
            both.passes([], _Present(present.maybe), False)
            rows, computed = map(len, self.either)
            self.either[0].extend(both.rows[len(self.rows) :] + both.either[0][rows:])
            self.either[1].extend(
                both.computed[len(self.computed) :] + both.either[1][computed:]
            )
        around, self.around, removed = self.around, [], []
        for join, lost, shared in around:
            removes = any(join in place[2] for place in present)
            if shared or not removes:
                self.around.append((join, lost, shared))
            for found, sides, holds in on if shared and apply else ():
                one, other = (join in place[2] for place, _ in sides)
                if holds < 2 and one != other:
                    _ask(found, int(one))
            removed += lost if removes and not shared else ()
        held = [id(found) for _, lost, _ in self.around for found in lost]
        for found in removed if apply else ():
            if id(found) not in held:
                found[0] = None

    def filter(self, on, present):
        """Know a WHERE; its equalities have the side of a captured row marked."""
        self.rows += [item for item in on if item[2] < 2]
        self.computed += on.computed
        self.passes(on, present)

    def join(self, join, other, on, joined, present, full=False):
        """Know the JOIN with `other` by its ON, and whether it keeps the input that it joins:
        None for an inner one; `full` where it is one of the two SELECTs of a FULL JOIN."""
        if joined is not False:
            self.passes(on, present, not full)
        if joined is not True:
            other.passes(on, present, not full)
        self.around += other.around
        if joined is not None:
            lost = (self if joined else other).lose(on, joined, present)
            if lost:
                self.around.append((join, lost, False))
        self.know(join, other, on, joined, present)

    def know(self, join, other, on, joined, present):
        """Take in the JOINs and equalities of a JOIN with `other`."""
        rows, computed = other.rows, other.computed
        either, values = other.either
        if joined is not False:

            def inside(items):
                return [(f, [(p, False) for p, _ in sides], h) for f, sides, h in items]

            rows, either = inside(rows), inside(either)
            computed, values = (_told(of, lambda _: False) for of in (computed, values))
        same = [(f, [(p, False) for p, _ in sides], h) for f, sides, h in on if h < 2]
        side = self if joined else other
        nest = side.merged or any(j.join for j in side.joins)
        self.merged |= other.merged
        if joined is None:
            self.rows += [*same, *rows]
            self.computed += [*_told(on.computed, lambda _: False), *computed]
            self.either[0].extend(either)
            self.either[1].extend(values)
            self.joins += other.joins
            return
        for inner in (self if joined else other).joins:
            inner.on += same
            if join:
                inner.within.append(join)
        lost = self.rows + self.either[0] if joined else rows + either
        moved = [(f, sides, 0) for f, sides, _ in lost]
        tested = self.computed + self.either[1] if joined else computed + values
        tested += _told(on.computed, lambda of: of == joined)
        if joined:
            self.rows, self.computed = [*rows], [*computed]
            self.either = [*either], [*values]
        own = [(f, [(p, of == joined) for p, of in sides], h) for f, sides, h in on]
        hashes = on.hashes
        on = moved + own
        own = _Join(join, on, len(on), nest, (), present, False, tested, hashes)
        self.joins += [*other.joins, own]

    def tests(self, tests):
        """Know the semijoins and antijoins of a condition that each row passes: of each its
        relation, with the equalities and the columns of its own condition."""
        for semijoin, (other, _, _) in tests:
            if semijoin:
                self.joins += other.joins
                self.merged |= other.merged
        for semijoin, (other, on, present) in tests:
            if semijoin:
                # A session can keep MySQL from joining it: a JOIN that it makes inner is both.
                inner = self.copy()
                inner.passes(on, present, False)
                inner.know(None, other, on, None, present)
                rows, computed = map(len, self.either)
                self.either[0].extend(
                    inner.rows[len(self.rows) :] + inner.either[0][rows:]
                )
                self.either[1].extend(
                    inner.computed[len(self.computed) :] + inner.either[1][computed:]
                )
            else:
                other.passes(on, present)
                self.know(None, other, on, False, present)

    def pushed(self, items):
        """Know the conditions of a reader that MySQL pushes into this SELECT, which it stores."""
        rows, computed = known = self.either
        items = [
            (f, [[(p, False) for p in side] for side in s], h) for f, s, h in items
        ]
        self.either = (
            rows + [(f, [side[0] for side in s], h) for f, s, h in items if f],
            computed + [sides for found, sides, _ in items if not found],
        )
        self.beside()
        self.either = known

    def beside(self):
        """Of a whole SELECT, note the operand to coalesce where a hash join would test a column of the ON of a JOIN by
        another one than the ON compares, since another condition makes that one equal too: where the
        ON makes two columns equal that the JOIN keeps, or where a condition beside the JOIN or
        around it adds one and a merged relation or an outer JOIN stands in the JOIN or around it."""
        rows, computed = self.either
        known = -1
        # A COALESCE makes a computed value of an equality.
        while known != len(self.around):
            known = len(self.around)
            self.replaced(self.rows)
            self.mixed(self.rows, self.computed)
            if rows or computed:
                self.replaced(self.rows + rows)
                self.mixed(self.rows + rows, self.computed + computed)
            if known != len(self.around):
                self.reopened()

    def reopened(self):
        """`lose` again for each JOIN around others, once a COALESCE has taken a column of the
        joined side from an ON inside."""
        for join in self.joins:
            inside = [
                j.copy() for j in self.joins if join.join and join.join in j.within
            ]
            given = {id(found) for found, _, _ in join.on}
            for inner in inside:
                inner.on = [item for item in inner.on if id(item[0]) not in given]
            held = {id(found) for _, lost, _ in self.around for found in lost}
            on = [i for i in join.on[: join.own] if id(i[0]) not in held]
            lost = _Nested(inside, (), self.around).lose(on, True, join.present)
            if lost:
                self.around.append((join.join, lost, join.shared))

    def replaced(self, rows):
        """`beside` for a condition of a JOIN whose columns are all of the side that it keeps,
        where the rows of the SELECT pass these equalities."""
        for join in self.joins:
            if not join.join:
                continue
            held = {id(found) for _, lost, _ in self.around for found in lost}
            others = [(o.shared, i) for o in self.joins if o is not join for i in o.on]
            others = [(shared, i) for shared, i in others if id(i[0]) not in held]
            around = [i for j in self.joins if j.join in join.within for i in j.on]
            passed = _pairs(i for i in rows if id(i[0]) not in held)
            level = passed + _pairs(i for i in around if id(i[0]) not in held)
            mine = [i for i in join.on[: join.own] if id(i[0]) not in held]
            pairs = _pairs(mine)
            kept = {
                p[3] for _, sides, h in mine if h < 2 for p, keeps in sides if keeps
            }
            choices = [i for i in mine if i[2] == 2]
            sides = {join.join, *join.within}
            needed: dict[int, int] = {}
            values = [
                [[side] for side in sides]
                for found, sides, h in join.on[: join.own]
                if h < 2 and id(found) in held
            ]
            tested = {
                column
                for equality in [*join.computed, *values]
                for column in _tested(equality, pairs, kept)
            }
            for column in kept | tested:
                one = _equal({column}, pairs)
                linked = _equal(one, pairs + level)
                if (
                    len(one & kept) > 1
                    or column in tested
                    or linked != one
                    and (join.nest or join.within)
                ):
                    # An equality in an OR of the ON counts where no other of this class has a column
                    # of the joined table.
                    alone = choices if column in tested or one <= kept else []
                    every = alone + [i for _, i in others]
                    # One of the rows removes the missing rows of the JOIN if it has a column of it.
                    columns = [{p[3] for p, _ in places} for _, places, _ in every]
                    further = _equal(linked, columns + pairs + passed)
                    # Beside such an equality a condition can add a column of the joined table that
                    # the ON has in another class.
                    twice = len(one & kept) > 1 or column in tested
                    further -= one if twice else linked
                    for at, (found, places, _) in enumerate(every):
                        for position, (place, _) in enumerate(places):
                            there = at < len(alone) or sides & place[2]
                            if there and place[3] in further:
                                before = needed.get(id(found), position)
                                needed[id(found)] = min(before, position)
            for shared, (found, _, _) in [(False, i) for i in choices] + others:
                if id(found) in needed and id(found) not in held:
                    _ask(found, needed[id(found)])
                    held.add(id(found))
                    self.around.append((join.join, [found], shared or join.shared))

    def mixed(self, rows, computed):
        """Of a whole SELECT, note the operand to coalesce where an equality has a value of two
        columns: a hash join would compute it with another one that an ON beside makes equal."""
        scopes = [(j, j.computed, j.on[: j.own], j.within) for j in self.joins]
        for join, tested, own, within in [*scopes, (None, computed, [], [])]:
            # Beside a constant MySQL reads no column of another table for one of the value.
            for side in [
                side for equality in tested if all(equality) for side in equality
            ]:
                columns = {place[3]: None for place, _ in side}
                for column in columns if len(columns) > 1 else ():
                    self.apart(rows, join, own, within, column, side)

    def apart(self, rows, join, own, within, column, side):
        """Coalesce the column of the side that a JOIN keeps in each equality of its ON with a column
        that is equal to this one of a value."""
        held = {id(found) for _, lost, _ in self.around for found in lost}
        around = [i for j in self.joins if j.join in within for i in j.on]
        beside = [j for j in self.joins if j is not join and j.join not in within]
        # Two columns that a JOIN extends are equal, or both NULL.
        every = [(j, i) for j in beside for i in j.on[: j.own]]
        same = [i for _, i in every if i[2] < 2 and not any(k for _, k in i[1])]
        level = [*own, *rows, *around, *same]
        level = [i for i in level if id(i[0]) not in held]
        others = [(join, i) for i in own if i[2] == 2]
        others += [(j, i) for j, i in every if not any(i is s for s in same)]
        others = [(j, i) for j, i in others if id(i[0]) not in held]
        places = [place for _, sides, h in level if h < 2 for place, _ in sides]
        places += [place for place, _ in side]
        one = _equal({column}, _pairs(level))
        read = one | {place[3] for place, _ in side}
        if len({place[0] for place in places if place[3] in read}) < 2:
            # Its table has the value.
            return
        every = [*level, *(i for _, i in others)]
        uses = collections.Counter(at[3] for _, pair, _ in every for at, _ in pair)
        for j, (found, sides, holds) in others:
            first, second = (place[3] in one for place, _ in sides)
            if first != second and id(found) not in held:
                keeps = [keeps for _, keeps in sides]
                if holds < 2 and keeps[0] != keeps[1]:
                    # MySQL reads the joined table after that of this very column.
                    kept, joined = (sides[keeps.index(k)][0][3] for k in (True, False))
                    if kept == column and uses[joined] == 1:
                        continue
                _ask(found, int(second) if keeps[0] == keeps[1] else keeps.index(True))
                held.add(id(found))
                shared = j.shared or bool(join and join.shared)
                self.around.append(((join or j).join or (), [found], shared))

    def lose(self, on, joined, present):
        """The equalities to coalesce of a JOIN around these with the equalities `on`, which keeps
        the input that it joins if `joined`; note the operand of each. `present` as in `passes`."""
        inner = self.copy()
        inner.passes(on, present, False)
        held = {id(found) for _, lost, _ in self.around for found in lost}
        for join in inner.joins:
            join.on = [item for item in join.on if id(item[0]) not in held]
        around = [
            (found, [(place, of == joined) for place, of in sides], holds)
            for found, sides, holds in on
            if holds < 2
        ]
        around += inner.rows + inner.either[0]
        inside = [
            {p[3] for p, _ in s} for _, s, _ in around if not any(o for _, o in s)
        ]
        crossing = [(f, s) for f, s, _ in around if s[0][1] != s[1][1]]
        for join in inner.joins:
            if not join.join:
                continue
            pairs, lost = join.required(), join.twice()
            for _, sides, holds in join.on:
                one, other = (place[3] for place, _ in sides)
                if holds == 2 and join.hashes and other not in _equal({one}, pairs):
                    lost |= {one, other}
            lost = _equal(lost, [*pairs, *inside])
            if any(not o and p[3] in lost for _, sides in crossing for p, o in sides):
                for found, (_, (_, second)) in crossing:
                    _ask(found, int(second))
                return [found for found, _ in crossing]
        return []


def _ask(found, position):
    """Have the operand in a COALESCE, unless another SELECT with the same ON asked for one."""
    if found[0] is None:
        found[0] = position


def _tested(equality, pairs, kept):
    """The columns of a side of an equality with a computed one that a hash join would test by
    others: MySQL writes each column as the one that the JOIN keeps, if the ON makes it equal to
    such a one, and then looks for columns of the joined side for a value that has none left."""
    sides = []
    for side in equality:
        read = {
            place[3]: keeps or bool(_equal({place[3]}, pairs) & kept)
            for place, keeps in side
        }
        sides.append((read, set(read.values())))
    (one, left), (other, right) = sides
    if left and right:
        side = other if left == {True} else one if right == {True} else {}
        return {column for column, keeps in side.items() if keeps}
    return set()


def _equal(columns, pairs):
    """These columns and those that the pairs make equal to one of them."""
    columns, size = set(columns), 0
    while size != len(columns):
        size = len(columns)
        for pair in pairs:
            if columns & pair:
                columns |= pair
    return columns


class _Present(list[Any]):
    """The places of the columns that are not NULL where a condition is true; and in `maybe` those
    of the computed values that are not, by which MySQL may know the same."""

    def __init__(self, places=(), maybe=()):
        super().__init__(places)
        self.maybe = [*maybe]

    def choice(self, other):
        """Those where this condition holds or another one: of the tables tested in both."""
        known = {place[0] for place in other}
        maybe = known | {place[0] for place in other.maybe}
        rest = [place for place in self if place[0] not in known] + self.maybe
        return _Present(
            (place for place in self if place[0] in known),
            (place for place in rest if place[0] in maybe),
        )

    def perhaps(self):
        return _Present((), [*self, *self.maybe])


class _Relation(dict[Any, Any]):
    """The place of each column by its name, those that a computed one reads, and what a merge
    brings along."""

    nested: Any = None

    def __init__(self, items=()):
        super().__init__(items)
        self.reads: dict[Any, Any] = {}


class _Equalities(list[Any]):
    """The equalities of two columns in a condition: the operands to coalesce, the place and the
    input of each side, and whether each row passes it: 0 if so, 1 unless a part of an OR without a
    column is true, 2 in another OR. For the condition itself those count only beside one that MySQL
    can hash by, which `hashes` says."""

    hashes = False

    def __init__(self, items=()):
        super().__init__(items)
        self.tests: list[Any] = []
        self.computed: list[Any] = []
        self.same: dict[Any, Any] = {}
        self.arms = 0
        self.first: dict[Any, int] = {}
        self.shared: set[Any] = set()

    def lookup(self, arm, key, values):
        for place, _ in values:
            if self.first.setdefault((key[3], place[3]), arm) != arm:
                self.shared.update((key[3], place[3]))

    def of(self, own):
        """These, each side with whether it is of an input among `own`."""
        items = _Equalities()
        for found, sides, holds in self:
            # An equality in only one branch cannot substitute a column of the
            # lookup key or its value in an index lookup shared by both branches.
            if holds == 2:
                for at, (place, _) in enumerate(sides):
                    if place[3] in self.shared:
                        found[0] = at
                        break
                if found[0] is not None:
                    continue
            items.append((found, [(p, name in own) for p, name in sides], holds))
        items.hashes = self.hashes
        items.computed = _told(self.computed, lambda name: name in own)
        return items


def _tree(sql):
    """The tokens of the text, each pair of parentheses a list of its own."""
    stack: list[list[Any]] = [[]]
    for token in TOKEN.findall(sql):
        if token.startswith("/*"):
            continue
        if token == "(":
            if stack[-1][-1:] in (["LEFT"], ["RIGHT"]):
                # The function of a text, no JOIN.
                stack[-1][-1] += "("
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


def _compared(tokens):
    """The two sides of a comparison that is NULL where one of them is."""
    at = next((i for i, t in enumerate(tokens) if t in COMPARISONS), 0)
    return [tokens[:at], tokens[at + 1 :]] if at else None


def _column(value):
    """The column of a value that only its type changes: a CAST, a COLLATE or a sum with zero."""
    while len(value) == 1 and isinstance(value[0], list):
        value = value[0]
    if value[:1] == ["CAST"] and len(value) == 2 and "AS" in value[1]:
        return _column(value[1][: value[1].index("AS")])
    if value[-2:-1] == ["COLLATE"] or value[-2:] == ["+", "0e0"]:
        return _column(value[:-2])
    return value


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
    the outer JOINs that NULL-extend it, and the column's own path."""

    def __init__(self, sql, single, apart: Any = frozenset(), both=False):
        self.single, self.apart, self.both = single, apart, both
        # The operands to coalesce of the equalities of the same two columns in one condition.
        self.same: list[Any] = []
        self.relations: dict[Any, Any] = {}
        # Of each column of a relation that MySQL stores the position of each SELECT in `selects`,
        # its place there, and those that a computed one reads, none for an aggregate.
        self.stored: list[list[Any]] = []
        # The outer JOINs of each SELECT, and the conditions that MySQL pushes there of each reader.
        self.selects: list[tuple[Any, list[Any]]] = []
        # The equalities of the two SELECTs of each FULL JOIN.
        self.pairs: list[Any] = []
        self.reads = 0
        self.found: list[tuple[list[int | None], bool]] = []
        tokens = _tree(sql)
        self.lists = [tokens, *_nested(tokens)]
        self.bodies: dict[Any, Any] = {}
        # The outer JOINs and the condition of the last SELECT.
        self.tested: Any = None
        if tokens[0] == "WITH":
            at = 1
            while True:
                name, names, at = tokens[at], None, at + 1
                if isinstance(tokens[at], list):
                    names, at = _split(tokens[at], {","}), at + 1
                _need(tokens[at] == "AS", "a CTE body")
                self.bodies[name] = tokens[at + 1]
                self.relations[name] = self.query(tokens[at + 1], {}, names)
                at += 2
                if tokens[at] != ",":
                    break
                at += 1
            tokens = tokens[at:]
        self.query(tokens, {}, None)
        for nested, readers in self.selects:
            every = [item for items in readers for item in items]
            for items in [*readers, every] if len(readers) > 1 else readers:
                nested.pushed(items)
        self.pair()

    def once(self, relation):
        """Whether the statement reads a relation once: a derived table, or a CTE by its name or by
        a copy of its SQL."""
        if isinstance(relation, list):
            return self.lists.count(relation) == 1
        reads = 0
        for at, tokens in enumerate(self.lists):
            found = sum(
                token == relation and before in ("FROM", "JOIN")
                for before, token in zip(tokens, tokens[1:], strict=False)
            )
            # What a copy reads counts with the first one.
            reads += found if found and self.lists.index(tokens) == at else 0
        return reads + self.lists.count(self.bodies.get(relation)) == 2

    def query(self, tokens, outer, names, anti=None, full=False):
        """A relation: the place of each column by its name. `anti` holds the equality and the place
        of the value of a NOT IN, if any, where this is the relation of an antijoin, and `full` says
        that it is a SELECT of a FULL JOIN."""
        parts = [
            part[1:] if part[:1] in (["ALL"], ["DISTINCT"]) else part
            for part in _split(tokens, SETS)
        ]
        if len(parts) == 1:
            part = parts[0]
            if part and isinstance(part[0], list) and _is_query(part[0]):
                found = self.query(part[0], outer, names, anti)
                return self.whole(found) if len(part) > 1 else found
            return self.select(part, outer, names, anti, full)
        kinds = [
            [t for t in part if isinstance(t, str) and t in JOINS - {"JOIN"}][-1:]
            for part in parts
        ]
        full = kinds == [["LEFT"], ["RIGHT"]]
        read, ends = [], [len(self.found)]
        for part in parts:
            read.append(self.query(part, outer, None, None, full))
            ends.append(len(self.found))
        if full and ends[2] - ends[1] == ends[1] - ends[0]:
            # The two SELECTs of a FULL JOIN have one ON.
            self.pairs += zip(
                self.found[ends[0] : ends[1]], self.found[ends[1] :], strict=True
            )
            self.pair()
        labels = [name[0] for name in names] if names else list(read[0])
        if "LIMIT" in parts[-1]:
            return self.whole(labels)
        shown = [
            [
                (at, place, item.reads.get(label, []))
                for at in [self.know(item.nested or _Nested())]
                for label, place in item.items()
            ]
            for item in read
        ]
        return _Relation(
            (label, self.store(selects))
            for label, selects in zip(labels, zip(*shown, strict=True), strict=True)
        )

    def pair(self):
        """Have the two SELECTs of each FULL JOIN one ON."""
        for (one, _), (other, _) in self.pairs:
            needed = [item[0] for item in (one, other) if item[0] is not None]
            one[0] = other[0] = needed[0] if needed else None

    @staticmethod
    def whole(labels):
        """A relation that a LIMIT keeps as it is."""
        return _Relation((label, ((), None, frozenset(), (label,))) for label in labels)

    def store(self, selects):
        self.stored.append(list(selects))
        return (), len(self.stored) - 1, frozenset(), (len(self.stored),)

    def know(self, nested):
        self.selects.append((nested, []))
        return len(self.selects) - 1

    def push(self, reader):
        """Know the conditions that the rows of a SELECT pass: MySQL pushes each that reads columns
        of one stored relation alone, and none of a row outside, into its SELECTs, and from there
        into what they read."""
        held = {id(found) for _, lost, _ in reader.around for found in lost}
        pending = [
            (found, [[place] for place, _ in sides], holds)
            for found, sides, holds in reader.rows + reader.either[0]
            if id(found) not in held and not any(outside for _, outside in sides)
        ] + [
            (None, [[place for place, _ in side] for side in sides], 0)
            for sides in reader.computed + reader.either[1]
            if not any(outside for side in sides for _, outside in side)
        ]
        pushed: dict[int, list[Any]] = {}
        seen = set()
        while pending:
            found, sides, holds = pending.pop()
            reads = [[(place[0], place[1]) for place in side] for side in sides]
            tables = {table for side in reads for table, _ in side}
            columns = [column for side in reads for _, column in side]
            key = found is None, *(tuple(side) for side in reads)
            if len(tables) != 1 or None in columns or key in seen:
                continue
            seen.add(key)
            for at, (select, *_) in enumerate(self.stored[columns[0]]):
                shown = [[self.stored[of][at][1:] for _, of in side] for side in reads]
                every = [item for side in shown for item in side]
                item = (
                    found if all(place for place, _ in every) else None,
                    [
                        [p for place, of in side for p in ([place] if place else of)]
                        for side in shown
                    ],
                    holds,
                )
                pushed.setdefault(select, []).append(item)
                pending.append(item)
        for select, items in pushed.items():
            self.selects[select][1].append(items)

    def select(self, tokens, outer, names, anti=None, full=False):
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
        nested = self.joins(clauses.get("FROM", []), scope, own, outer, full)
        # A bare name is a column of the one input.
        scope[""] = scope[own[0]] if len(own) == 1 else None
        inside: Any = _Equalities()
        present = _Present()
        whole, where = nested.copy(), nested if anti is None else nested.copy()
        if "WHERE" in clauses:
            required = _Equalities()
            self.condition(clauses["WHERE"], scope, True, required)
            present = self.present(clauses["WHERE"], scope, True)
            inside = required.of(("", *own))
            captured = _Equalities(
                (f, [(p, not of) for p, of in s], h) for f, s, h in inside
            )
            captured.computed = _told(inside.computed, lambda of: not of)
            captured.hashes = inside.hashes
            where.filter(captured, present)
            where.tests(required.tests)
        where.beside()
        self.push(where)
        tested = whole, inside, _Present(present, present.maybe)
        if anti is not None:
            item = self.place(self.reference(clauses["SELECT"]), scope)
            if anti and None not in (item, *anti):
                inside = [*inside]
                inside.append((anti[0], [(anti[1], False), (item, True)], 0))
                present = _Present((*present, anti[1], item), present.maybe)
            nested.lose(inside, False, present)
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
        columns = _Relation()
        subquery = False
        items = _split(items[distinct:], {","})
        if items == [["*"]]:
            items = [[own[0], ".", label] for label in scope[own[0]][0]]
        for at, item in enumerate(items):
            label = (
                names[at][0]
                if names
                else at
                # A part of a UNION repeats a bare NULL.
                if isinstance(item[-1], list) or item[-1] in columns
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
            columns.reads[label] = self.values(value, scope)
        self.tested = tested
        if "LIMIT" in clauses:
            return self.whole(columns)
        # MySQL merges no SELECT with a HAVING, `HAVING TRUE` among them.
        grouped = distinct or keys is not None or "HAVING" in clauses
        select = self.know(nested) if grouped or subquery else None
        for label, read in columns.items():
            place = self.place(read, scope) if keys is None or read in keys else None
            if place and read[0] not in ("", *own):
                # A LATERAL's column of an outer row is that row's to its reader.
                place = ((None, *place[0]), *place[1:])
            columns[label] = place
            columns.reads[label] = [
                p if name in ("", *own) else ((None, *p[0]), *p[1:])
                for p, name in columns.reads[label]
            ]
            if grouped or subquery:
                reads = columns.reads[label] if keys is None else []
                columns[label] = self.store([(select, place, reads)])
                if place and not grouped:
                    # MySQL may merge a SELECT with a subquery among its columns.
                    columns[label] = (*columns[label][:3], place[3])
        if not grouped:
            columns.nested = nested
        return columns

    def joins(self, tokens, scope, own, outer, full):
        """Know each input in the scope, whose aliases are the scope's `own`; the outer JOINs that
        MySQL may still NULL-extend by another. The last JOIN may be one of a FULL JOIN's."""
        at, kind, nested = 0, None, _Nested()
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
                relation = self.query(name, scope if lateral else outer, names)
            else:
                relation = self.relations.get(name)
            self.reads += 1
            entry = self.reads
            scope[alias] = (relation, entry, set())
            on: list[Any] = []
            present = _Present()
            required = _Equalities()
            if tokens[at : at + 1] == ["ON"]:
                at += 1
                while at < len(tokens) and not (
                    isinstance(tokens[at], str) and tokens[at] in JOINS
                ):
                    on.append(tokens[at])
                    at += 1
                scope[""] = None
                self.condition(on, scope, True, required)
                present = self.present(on, scope, True)
            join = ("join", entry)
            equal = required.of((alias,))
            joined = getattr(relation, "nested", None)
            joined = (
                joined.through(entry, joined.joins and self.once(name))
                if joined
                else _Nested()
            )
            one_of_two = full and at == len(tokens)
            if one_of_two:
                # Pietto asks for both SELECTs at once, and has one of the two in a COALESCE.
                held = {
                    place[3]
                    for f, s, _ in equal
                    if f[1] is not None
                    for place, _ in (s if self.both else [s[f[1]]])
                }
                known = [place for place in present if place[3] not in held]
                present = _Present(known, present.maybe)
            if kind == "LEFT":
                scope[alias][2].add(join)
            for earlier in own if kind == "RIGHT" else ():
                scope[earlier][2].add(join)
            kept = {"LEFT": False, "RIGHT": True}.get(kind or "")
            if kind:
                nested.join(join, joined, equal, kept, present, one_of_two)
                nested.tests(required.tests)
            else:
                nested = joined
            own.append(alias)
            if at < len(tokens):
                kind = tokens[at]
                _need(kind in JOINS, "a JOIN")
                at += 1 + (kind != "JOIN")
        return nested

    def held(self, value):
        """The column that Pietto has in a COALESCE of its own."""
        if value[:1] == ["COALESCE"] and len(value) == 2:
            parts = _split(value[1], {","})
            if parts[1:] in ([], parts[:1]) and self.reference(parts[0]):
                return parts[0]
        return None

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
        place = (
            ((), None, frozenset(), (read[1],))
            if columns is None
            else columns.get(read[1])
        )
        return place and self.through(place, entry, extended)

    @staticmethod
    def through(place, entry, extended):
        """A place of a relation where a SELECT reads it as `entry`."""
        path, stored, joins, column = place
        if path[:1] == (None,):
            return path[1:], stored, joins, column
        joins = {(entry, *join) for join in joins} | extended
        return (entry, *path), stored, joins, (entry, *column)

    def values(self, tokens, scope):
        """The places of the columns that a value reads, itself or by a relation that computes it,
        each with the alias of its input."""
        found: list[Any] = []
        for read in self.columns(tokens):
            columns, *entry = scope.get(read[0]) or (None,)
            if place := self.place(read, scope):
                found.append((place, read[0]))
            elif columns:
                places = columns.reads.get(read[1], ())
                found += [(self.through(p, *entry), read[0]) for p in places]
        return found

    def columns(self, tokens):
        """The alias and name of each column that a value reads, but for those of a guard, which
        have one value in all rows of their relation."""
        at = 0
        while at < len(tokens) and not _is_query(tokens):
            token, at = tokens[at], at + 1
            if isinstance(token, list):
                yield from self.columns(token)
            elif token[0] == "`":
                read = "", token
                if tokens[at : at + 1] == ["."]:
                    read, at = (token, tokens[at + 1]), at + 2
                if not GUARD.fullmatch(read[1]):
                    yield read

    def condition(self, tokens, scope, holds, required=None, held=0, arm=0):
        """Find each equality of two columns that a row must pass. `holds` is what the condition
        must be once each NOT is pushed in, and None where no row depends on it. `required` takes
        those of a WHERE or an ON, each with its places and with `held`, whether a row passes it."""
        if (
            len(tokens) == 1
            and isinstance(tokens[0], list)
            and not _is_query(tokens[0])
        ):
            return self.condition(tokens[0], scope, holds, required, held, arm)
        logical = {"AND", "OR"} & {t for t in tokens if isinstance(t, str)}
        if logical and "BETWEEN" not in tokens and "CASE" not in tokens:
            parts = _split(tokens, logical)
            reads = [self.reads_column(part) for part in parts]
            for at, part in enumerate(parts):
                within = held
                if held < 2 and logical != {"AND" if holds else "OR"}:
                    # MySQL drops the constant parts of an OR.
                    within = 1 + any(reads[:at] + reads[at + 1 :])
                branch = arm
                if required is not None and logical != {"AND" if holds else "OR"}:
                    required.arms += 1
                    branch = required.arms
                self.condition(part, scope, holds, required, within, branch)
            return None
        if tokens[:1] == ["NOT"]:
            holds = None if holds is None else not holds
            return self.condition(tokens[1:], scope, holds, required, held, arm)
        if held == 2 and holds and required is not None and "<=>" in tokens:
            left, right = _split(tokens, {"<=>"})
            for key, value in ((left, right), (right, left)):
                column = self.place(self.reference(self.held(key) or key), scope)
                if column and not self.reference(value) and not self.held(value):
                    required.lookup(arm, column, self.values(value, scope))
        # MySQL joins a test that each row passes.
        joins = required is not None and held == 0
        anti, semijoin, value = None, None, None
        if joins and tokens[:1] == ["EXISTS"]:
            anti, semijoin = None if holds else (), holds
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
                if _is_query(sides[1]):
                    found, (value,) = self.equality(sides[:1], scope, False, None, 0)
                    anti = (found, value) if joins and holds is (not equal) else None
                    semijoin = holds is equal if joins else None
                    break
                anti = semijoin = None
                self.equality(sides, scope, holds is equal, required, held, arm)
                break
        for part in tokens:
            if isinstance(part, list):
                if _is_query(part):
                    self.tested = None
                    self.query(part, scope, None, anti)
                    if required is not None and semijoin is not None and self.tested:
                        other, on, present = self.tested
                        if semijoin and value:
                            present.append(value)
                        required.tests.append((semijoin, (other, on, present)))
                else:
                    self.condition(part, scope, None)
        return None

    def present(self, tokens, scope, holds, choice=False):
        """The places of the columns that are not NULL in a row for which the condition is `holds`:
        those that a comparison, a range, a list, an `IS NOT NULL` or the test of a text or a Bool
        tests; of an OR those whose table each part tests. `choice` says that it stands in one."""
        if len(tokens) == 1 and isinstance(tokens[0], list):
            return self.present(tokens[0], scope, holds, choice)
        if tokens[:1] == ["NOT"]:
            return self.present(tokens[1:], scope, not holds, choice)
        if "CASE" in tokens or "SELECT" in tokens:
            return _Present()
        logical = {"AND", "OR"} & {t for t in tokens if isinstance(t, str)}
        if logical and "BETWEEN" not in tokens:
            parts = _split(tokens, logical)
            sides = [_compared(part) for part in parts]
            if sides[0] and all(side == sides[0] for side in sides):
                # One comparison of two types: `a < b OR a > b`, or `a = b AND a <= b AND a >= b`.
                return self.present(parts[0], scope, holds, choice)
            if logical != {"AND" if holds else "OR"}:
                reads = [part for part in parts if self.reads_column(part)]
                found = [self.present(part, scope, holds, True) for part in reads]
                either = found[0] if found else _Present()
                for part in found[1:]:
                    either = either.choice(part)
                # MySQL drops a constant part that is false.
                return either if len(reads) == len(parts) else either.perhaps()
            found = [self.present(part, scope, holds, choice) for part in parts]
            return _Present(
                (place for places in found for place in places),
                (place for places in found for place in places.maybe),
            )
        equal = False
        if "IS" in tokens:
            tested = tokens[-2:] == (["NOT", "NULL"] if holds else ["IS", "NULL"])
            sides = [tokens[: tokens.index("IS")]] if tested else []
        elif "IN" in tokens or "BETWEEN" in tokens:
            at = tokens.index("IN" if "IN" in tokens else "BETWEEN")
            negated = tokens[at - 1] == "NOT"
            sides = [tokens[: at - negated]]
            if _is_query(tokens[-1]):
                sides = []
            elif "IN" in tokens and "," not in tokens[-1] and negated != holds:
                sides.append(tokens[-1])
                equal = True
        elif "LIKE" in tokens:
            at = tokens.index("LIKE")
            sides = [tokens[: at - (tokens[at - 1] == "NOT")]]
        else:
            alone = self.reference(tokens) or tokens[0] == "REGEXP_LIKE"
            sides = _compared(tokens) or ([tokens] if alone else [])
            equal = ("=" if holds else "<>") in tokens
            if len(sides) > 1 and all(side[:1] == ["COALESCE"] for side in sides):
                sides = [_split(side[1], {","})[0] for side in sides]
        columns = [self.reference(_column(self.held(side) or side)) for side in sides]
        # A COALESCE can have a value where one of its columns is NULL.
        sides = [side for side in sides if side[:1] != ["COALESCE"]]
        present = _Present()
        for side in sides:
            tested = present if self.strict(side, scope) else present.maybe
            tested += [place for place, _ in self.values(side, scope)]
        named = len(columns) == 2 and all(columns)
        return present.perhaps() if equal and choice and named else present

    def strict(self, value, scope):
        """Whether MySQL knows a value to be NULL where one of its columns is."""
        words = [t for part in (value, *_nested(value)) for t in part if t[0] != "`"]
        known = all(
            word in STRICT or word[0] == "'" or word[0].isdigit()
            for word in words
            if isinstance(word, str)
        )
        return known and all(self.place(read, scope) for read in self.columns(value))

    @staticmethod
    def reads_column(tokens):
        """Whether a condition reads a column or a relation."""
        return any(
            isinstance(token, str) and (token[0] == "`" or token == "SELECT")
            for part in (tokens, *_nested(tokens))
            for token in part
        )

    def equality(self, sides, scope, tested, required, held, arm=0):
        """The operands to coalesce of an equality, and the places of its sides."""
        actual, reads, names, single, hidden = None, [], [], False, 0
        for position, side in enumerate(sides):
            while len(side) == 1 and isinstance(side[0], list):
                side = side[0]
            if column := self.held(side):
                actual, side, hidden = position, column, hidden + 1
                read = self.reference(column) or ()
                single = tuple(name.strip("`") for name in read) in self.single
            read = self.reference(side)
            names.append(read and read[0])
            reads.append(self.place(read, scope))
        found: list[int | None] = [None, actual]
        if tested and required is not None and held < 2:
            required.hashes |= all(map(self.reads_column, sides))
        apart = hidden < 2 and len(self.found) in self.apart
        # A key can be hidden from an index beside a computed value too.
        if hidden < 2 and not (hidden and None in names):
            self.found.append((found, single))
        if tested and None not in reads and not apart:
            # Both columns can be hidden from an index, for another reason. Pietto asks for the
            # others before it hides any.
            found[0] = self.loses(*reads) if hidden < 2 else None
            if required is not None and found[0] is None:
                columns = tuple(place[3] for place in reads)
                if columns not in required.same:
                    self.same.append(required.same.setdefault(columns, []))
                required.same[columns].append(found)
                sides = list(zip(reads, names, strict=True))
                required.append((found, sides, held))
                return found, reads
        if tested and required is not None:
            if held < 2:
                required.computed.append([self.values(side, scope) for side in sides])
            else:
                for at, key in enumerate(reads):
                    if key and reads[1 - at] is None:
                        required.lookup(arm, key, self.values(sides[1 - at], scope))
        return found, reads

    def loses(self, one, other):
        """The position of the operand of the NULL-extended side."""
        pending, seen = [(one, other)], set()
        while pending:
            one, other = pending.pop()
            pair = one[1], other[1]
            if None in pair or one[0] != other[0] or pair in seen:
                continue
            seen.add(pair)
            for (_, left, _), (_, right, _) in zip(
                *(self.stored[item] for item in pair), strict=True
            ):
                if left is None or right is None:
                    continue
                if right[2] - left[2]:
                    return 1
                if left[2] - right[2]:
                    return 0
                pending.append((left, right))
        return None


def one_equality(sql):
    """`sql` with one text for each form of an equality of two columns."""
    sql = TWICE_EQUAL.sub(r"(\1 \2 \3)", sql)
    return EQUAL.sub(
        lambda pair: f"({min(pair[1], pair[3])} {pair[2]} {max(pair[1], pair[3])})", sql
    )


def misread_equalities(sql, single=frozenset()):
    """Of each equality of two columns that MySQL may misread, or that has one in a COALESCE, the
    position of the operand that needs it and of the one that has it; `single` as
    `single_columns`."""
    found = _misread(sql, single, False)
    if any(need != have for need, have in found):
        # Pietto may have weighed the other column of an ON of a FULL JOIN too.
        other = _misread(sql, single, True)
        return other if all(need == have for need, have in other) else found
    return found


def _misread(sql, single, both):
    apart: set[int] = set()
    while True:
        statement = _Statement(sql, single, apart, both)
        for equalities in statement.same:
            # A test of each branch of an OR stands beside it too, and is one with them.
            needed = [found[0] for found in equalities if found[0] is not None]
            for found in equalities if needed else ():
                if found[0] is None and found[1] == needed[0]:
                    found[0] = needed[0]
        # One that has a COALESCE for another reason is no equality of two columns to MySQL.
        further = {
            position
            for position, ((needed, held), _) in enumerate(statement.found)
            if held is not None and needed is None
        } - apart
        if not further:
            break
        apart |= further
    return [
        (needed, held)
        for (needed, held), constant in statement.found
        # A column of one value has a COALESCE for another reason.
        if (needed, held) != (None, None) and not (constant and needed is None)
    ]
