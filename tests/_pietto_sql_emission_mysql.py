"""The fixed decoder's MySQL relation forms: extended CTEs and relations read twice."""

from __future__ import annotations

from bisect import bisect_right
from operator import itemgetter
from typing import Any

from _pietto_sql_emission import _need, encoded, MYSQL_TIED_WINDOWS
from _pietto_sql_emission_state import _State


# The parentheses around the operands of a set: each SELECT gives rows of the one body.
_OPERANDS = {"set_operand_open", "set_union_open", "set_fold_open"}
# A column that a JOIN shows without a value where it leaves out the row.
_MISSING = "kept_missing_column"
# The columns that a value or an output reads.
_READS = {
    "value_column",
    "capture_column",
    "carry_column",
    "join_column",
    "result_column",
    "result_carry_column",
    "window_result_column",
}
# The failures that Pietto writes: a BIGINT sum outside its type, and a JSON value outside one.
_FAILURES = (
    "CAST(9223372036854775807 AS SIGNED) +",
    "922337203685477580",
    "ERROR ON ERROR",
)


def _conjuncts(tokens):
    """The parts of a condition that AND joins, by its tokens."""
    if tokens and tokens[0][0]["role"] == "binary_open":
        depth = 0
        for at, (interval, text) in enumerate(tokens):
            if interval["kind"] == "syntax":
                depth += text.count("(") - text.count(")")
            if (depth, interval["role"], text) == (1, "logical_operator", " AND "):
                return _conjuncts(tokens[1:at]) + _conjuncts(tokens[at + 1 : -1])
    return [tokens]


def _meaning(tokens):
    """What a condition reads and does: a copy has no guard in its quotients, which only repeats
    their operands, and no CASE around them."""
    return frozenset(
        (interval["role"], text, encoded(interval["subject"]))
        for interval, text in tokens
        if not interval["role"].startswith("kept_")
        and (interval["kind"] != "syntax" or interval["role"].endswith("_operator"))
    )


class _Mysql(_State):
    def selects_read(self):
        """Each SELECT of the statement: its place in the text, its body (a CTE by its name, or a
        derived table), what each of its aliases reads (a body, or None for a table), and the
        aliases whose row its JOIN can leave out. With them, for each token, the innermost one,
        by the position of its SELECT, and the parentheses around."""
        tokens = self.lexical
        found, within, names, full = {}, [], {}, set()
        parens: list[Any] = [None]
        stack: list[Any] = []
        closed = None
        for at, (interval, text) in enumerate(tokens):
            role = interval["role"]
            if role == "cte_name":
                names[encoded(interval["subject"])] = text
            if interval["kind"] == "syntax":
                for char in text:
                    if char == "(":
                        if role in {"cte_body_open", "copy_open"}:
                            parens.append(names[encoded(interval["subject"])])
                        elif role in _OPERANDS:
                            parens.append(parens[-1])
                        else:
                            parens.append(at)
                    elif char == ")":
                        closed = parens.pop()
                while stack and stack[-1]["level"] > len(parens):
                    stack.pop()["end"] = at
                if "SELECT" in text:
                    if stack and stack[-1]["level"] == len(parens):
                        stack.pop()["end"] = at
                    stack.append(
                        {
                            "start": at,
                            "end": len(tokens),
                            "level": len(parens),
                            "body": parens[-1],
                            "around": stack[-1]["start"] if stack else None,
                            "reads": {},
                            "extended": set(),
                            "kind": None,
                        }
                    )
                    found[at] = stack[-1]
            within.append((stack[-1]["start"] if stack else None, len(parens)))
            if not stack:
                continue
            top = stack[-1]
            if role == "join_kind":
                top["kind"] = text.split()[0]
                if top["kind"] == "RIGHT":
                    top["extended"] |= set(top["reads"])
            elif role == "full_union":
                full.add(top["body"])
            elif (
                interval["kind"] == "identifier"
                and tokens[at - 1][1].endswith(" AS ")
                and (role.endswith("_scope") or role == "set_derived_alias")
            ):
                before, last = tokens[at - 2]
                top["reads"][text] = (
                    closed
                    if tokens[at - 1][1].startswith(")") or last.endswith(")")
                    else last
                    if before["role"].endswith("_reference")
                    else None
                )
                if top["kind"] == "LEFT":
                    top["extended"].add(text)
        for select in found.values():
            if select["body"] in full:
                select["kind"], select["extended"] = "FULL", set(select["reads"])
        return found, within

    def outputs_of(self, selects, within):
        """The SELECT items of each SELECT, each as its tokens and its label."""
        tokens, found = self.lexical, {}
        for start, select in selects.items():
            items, item = [], []
            for at in range(start + 1, select["end"]):
                (interval, text), role = tokens[at], tokens[at][0]["role"]
                if within[at] == (start, select["level"]):
                    if role in {"kept_item", "ordinal_separator"} or (
                        interval["kind"] == "syntax" and text.startswith(" FROM ")
                    ):
                        break
                    if role in {"separator", "alias"}:
                        if role == "separator" and item:
                            items.append((item, item[-1]))
                            item = []
                        continue
                item.append(at)
            found[start] = [*items, *([(item, item[-1])] if item else [])]
        return found

    def without_guards(self):
        """The tokens and ranges of the statement without what makes MySQL compute a value only
        for the rows that its relation keeps: a guard around the value, and the last columns of
        a CTE or a derived table for the guards of its readers. Each test of these holds for every
        row of its body, as a conjunct of the body's own condition or a `kept` of what the body
        reads, or as the columns that a JOIN shows without a row there. As a key of groups or
        partitions, a `kept` is one more that is the same in each row. The second value of a guard
        beside an outer JOIN, and a `bare` column, read and do what the first or the output does,
        but without the failures of Pietto and without a value of which MySQL would warn."""
        tokens = self.lexical
        roles = [interval["role"] for interval, _ in tokens]
        selects, within = self.selects_read()
        self.leaves_out = any(
            role == "full_union"
            or role == "join_kind"
            and any(kind in tokens[at][1] for kind in ("LEFT JOIN", "RIGHT JOIN"))
            for at, role in enumerate(roles)
        )

        for at, (interval, text) in enumerate(tokens):
            select = selects.get(within[at][0])
            if (
                select is not None
                and interval["kind"] == "syntax"
                and text in {" ON ", " WHERE "}
                and within[at][1] == select["level"]
            ):
                select.setdefault(text, at)

        def read(at, alias):
            """What an alias reads, and whether the row there can be one left out: the ON of the
            JOIN reads the row before that."""
            place = within[at][0]
            while place is not None and alias not in selects[place]["reads"]:
                place = selects[place]["around"]
            _need(place is not None, "an alias of a kept column")
            select = selects[place]
            in_on = select.get(" ON ", at) < at < select.get(" WHERE ", len(tokens))
            return select["reads"][alias], not in_on and alias in select["extended"]

        used, headed, declared = set(), set(), {}
        bodies: dict[Any, list[Any]] = {}
        outputs = self.outputs_of(selects, within) if "kept_item" in roles else {}
        for start, select in selects.items():
            bodies.setdefault(select["body"], []).append(start)

        def output(body, name):
            """The output of a body, by its SELECT, that one of its `bare` columns repeats."""
            position = int(name.removeprefix("bare")) - 1
            return [outputs[start][position] for start in bodies[body]]

        # A `bare` column under the name of the output that it repeats.
        plain = list(tokens)
        for at, (interval, text) in enumerate(tokens):
            if (
                text.startswith("bare")
                and interval["kind"] == "identifier"
                and roles[at] in _READS
            ):
                below, _ = read(at, tokens[at - 2][1])
                used.add((below, text))
                shown = output(below, text)[0][1]
                plain[at] = (interval, tokens[shown][1])

        def computes(places):
            """What some tokens read and do, but for a relation read in them or a placeholder,
            which a guard's second value has as NULL. An operation of that value adds its operands,
            each times zero."""
            return frozenset(
                (role, "" if role == "arithmetic_operator" else text, subject)
                for at in places
                if within[at][0] == within[places[0]][0]
                for role, text, subject in _meaning([plain[at]])
                if plain[at][0]["kind"] != "parameter"
            )

        def fails(places):
            """Whether the tokens hold a failure of Pietto's or of MySQL's, or a value past its
            type, of which MySQL would warn: an operation that is not computed with zeros."""
            text = "".join(tokens[at][1] for at in places)

            def count(*token):
                return sum((roles[at], tokens[at][1]) == token for at in places)

            return (
                any(mark in text for mark in _FAILURES)
                or " LPAD(" in text
                or any(mark in text for mark in (" DIV ", " / ", " % "))
                or count("arithmetic_operator", " * 0 + ")
                != count("binary_close", " * 0)")
                or count("unary_open", "(CAST(0 AS SIGNED) - ")
                != count("unary_close", " * 0)")
                or text.count(" MONTH)") != text.count(" * 0 MONTH)")
                or any(
                    roles[at] == "decimal_cast_close"
                    and not tokens[at][1].startswith(" * 0 AS ")
                    for at in places
                )
            )

        def conditions(select, kinds):
            """What the conjuncts of the WHERE or of the ONs of a SELECT mean."""
            own: list[Any] = []
            kind = None
            for at in range(select["start"], select["end"]):
                interval, text = plain[at]
                if interval["kind"] == "syntax" and within[at] == (
                    select["start"],
                    select["level"],
                ):
                    if text in {" WHERE ", " ON "}:
                        kind = text
                    if (
                        text in {" WHERE ", " ON "}
                        or roles[at] == "condition_separator"
                    ):
                        own.append((kind, []))
                        continue
                    if text.startswith((" LIMIT ", " GROUP BY ", " WHERE NULLIF(")):
                        break
                    if roles[at] == "join_kind":
                        kind = None
                # The operators of a guard's second value repeat those of the first.
                if kind is not None and text != " * 0 + ":
                    own[-1][1].append((interval, text))
            return {
                _meaning(part)
                for kind, item in own
                if kind in kinds
                for part in _conjuncts(item)
            }

        gone: set[int] = set()
        guards: list[Any] = []
        keyed: dict[Any, set[str]] = {}
        asked: dict[Any, set[str]] = {}
        bare, cte = [], None
        for at, role in enumerate(roles):
            if role == "cte_name":
                cte = tokens[at][1]
            if role == "kept_else" and tokens[at][1] == ", ":
                guards[-1].append(at)
            if role == "kept_close":
                start, then, *other = guards.pop()
                form = "".join(tokens[place][1] for place in (start, then, *other, at))
                _need(
                    form == ("IF(, , )" if self.leaves_out else "CASE WHEN  THEN  END"),
                    "the form of a guard",
                )
                value = range(then + 1, other[0] if other else at)
                tested, read_by_value = (
                    {tokens[p][1] for p in places if roles[p].endswith("_scope")}
                    for places in (range(start, then), value)
                )
                _need(tested <= read_by_value, "a guard tests what its value reads")
                if other:
                    second = range(other[0] + 1, at)
                    _need(
                        computes([p for p in value if p not in gone])
                        == computes(second)
                        and not fails(second),
                        "the value of a row that is not kept",
                    )
                    gone |= set(range(other[0], at))
                gone.add(at)
            if role == "kept_key":
                scope, dot, name = tokens[at + 1 : at + 4]
                _need(
                    roles[at + 1 : at + 4]
                    == ["kept_scope", "kept_qualifier", "kept_column"]
                    and (tokens[at][1], dot[1]) == (", ", "."),
                    "a kept key",
                )
                below, extended = read(at, scope[1])
                _need(not extended, "a kept key of each row")
                used.add((below, name[1]))
                keyed.setdefault(within[at][0], set()).add(name[1])
                gone |= set(range(at, at + 4))
            if role not in {"kept_open", "kept_item"}:
                continue
            if roles[at + 1] == "kept_column":
                headed.add((cte, tokens[at + 1][1]))
                gone |= {at, at + 1}
                continue
            end = at + roles[at:].index(
                "kept_then" if role == "kept_open" else "kept_alias"
            )
            select = selects[within[at][0]]
            if role == "kept_item":
                _need(roles[end + 1] == "kept_column", "a column for guards")
                name = tokens[end + 1][1]
                declared.setdefault(select["start"], []).append(name)
                if name.startswith("bare"):
                    bare.append((select["start"], name, range(at + 1, end)))
                    gone |= set(range(at, end + 2))
                    continue
            else:
                guards.append([at, end])
            is_true = (roles[end - 1], tokens[end - 1][1]) == ("kept_true", " IS TRUE")
            tests: list[Any] = [[]]
            for token in plain[at + 1 : end - is_true]:
                if token[0]["role"] == "kept_and":
                    _need(
                        token[1] in {" AND ", " IS TRUE AND "}, "the AND of two tests"
                    )
                    tests.append([])
                else:
                    tests[-1].append(token)
            # A row of an outer JOIN can fail its ON, but for an input that is left out then.
            every = (
                {" WHERE ", " ON "}
                if select["kind"] in {"INNER", "CROSS"}
                else {" WHERE "}
            )
            meanings = conditions(select, every)
            for test in tests:
                parts = [token[0]["role"] for token in test]
                if parts[0] == "kept_missing":
                    # `(m.c IS NULL AND m.d IS NULL OR m.kept)`, or a conjunct of the ON of `m`
                    alias = test[1][1]
                    columns = [text for item, text in test if item["role"] == _MISSING]
                    texts = [text for _, text in test]
                    missing = [f"{alias}.{name}" for name in columns]
                    count = 4 * len(columns) + 1
                    _need(
                        "".join(texts[:count])
                        == f"({' IS NULL AND '.join(missing)} IS NULL OR "
                        and parts.count("kept_missing") == len(columns) + 2
                        and texts[-1] == ")",
                        "a row left out",
                    )
                    # Those that the JOIN shows, but for one with a value for such a row.
                    shown: dict[bool, set[Any]] = {False: set(), True: set()}
                    for place in range(select["start"], select["end"]):
                        if roles[place] == "join_column":
                            filled = roles[place - 3] == "null_extension_then"
                            name = (tokens[place - 2][1], tokens[place][1])
                            shown[filled].add(name)
                    below, extended = read(at, alias)
                    _need(
                        extended
                        and {(alias, name) for name in columns}
                        <= shown[False] - shown[True],
                        "a column of a row left out",
                    )
                    if parts[count] == "kept_scope":
                        _need(texts[count : count + 2] == [alias, "."], "a kept column")
                        self.beside_kept.append((cte, below, columns))
                        used.add((below, texts[count + 2]))
                        continue
                    own = test[count:-1]
                    scopes = {
                        text for item, text in own if item["role"].endswith("_scope")
                    }
                    _need(
                        select["kind"] in {"LEFT", "RIGHT"}
                        and scopes == {alias}
                        and _meaning(own) in conditions(select, {" ON "}),
                        "a test that a joined row passes",
                    )
                elif parts[0] == "kept_scope":
                    _need(len(test) == 3, "a kept column")
                    below, extended = read(at, test[0][1])
                    _need(not extended, "a kept column of each row")
                    used.add((below, test[2][1]))
                    if role == "kept_item":
                        asked.setdefault(select["start"], set()).add(test[2][1])
                elif parts[0] == "kept_all":
                    _need(
                        role == "kept_item" and test[0][1] == "TRUE",
                        "a test that is true",
                    )
                else:
                    _need(_meaning(test) in meanings, "a test that a body's rows pass")
                    # Any number but 0 passes as a Bool.
                    _need(
                        role == "kept_open"
                        or len(tests) > 1
                        or is_true != test[0][1].startswith("("),
                        "a kept column of one value",
                    )
            gone |= set(range(at, end + 1 + (role == "kept_item")))
        for start, name, places in bare:
            (repeated, label), *_ = output(selects[start]["body"], name)
            for item, end in output(selects[start]["body"], name):
                if within[end][0] == start:
                    repeated, label = item, end
            _need(
                self.leaves_out
                and not fails(places)
                and computes(places)
                == computes([p for p in repeated if p != label and p not in gone]),
                "a column without failures",
            )
        _need(
            not guards
            and all(
                at in gone
                for at, role in enumerate(roles)
                if role.startswith("kept_") and role != "kept_apart"
            ),
            "the guards of kept rows",
        )
        told = {
            start: {name for body, name in used if body == select["body"]}
            for start, select in selects.items()
        }
        _need(
            {start: set(names) for start, names in declared.items()}
            == {start: names for start, names in told.items() if names}
            and all(len(names) == len(set(names)) for names in declared.values())
            and used
            <= {(selects[at]["body"], name) for at in told for name in told[at]}
            and headed == {item for item in used if isinstance(item[0], str)},
            "each column for guards is declared and read",
        )
        groups = {within[at][0] for at, role in enumerate(roles) if role == "group_by"}
        _need(
            all(keyed.get(start) == asked.get(start) for start in groups)
            and all(names == asked.get(start) for start, names in keyed.items()),
            "a kept column of groups is a key",
        )
        starts = {tokens[at][0]["start"] for at in gone}
        return (
            [token for at, token in enumerate(tokens) if at not in gone],
            [item for item in self.enclosures if item["start"] not in starts],
        )

    def extended_ctes(self):
        """The CTEs whose rows an outer JOIN NULL-extends once MySQL has merged each
        CTE that it can: one without UNION ALL, grouping, window, DISTINCT or LIMIT."""
        units: dict[str, dict[str, Any]] = {}
        # What stands before the first CTE, as in a statement without one, is no CTE.
        unit: dict[str, Any] = {
            "kind": None,
            "whole": set(),
            "side": 0,
            "reads": ([], []),
        }
        copy, previous = None, None
        for interval, text in self.lexical:
            role, before, previous = interval["role"], previous, interval["role"]
            # A copy reads its CTE as the name would; its own tokens are that CTE's.
            if copy is not None:
                copy = (
                    None
                    if (role, interval["subject"]) == ("copy_close", copy)
                    else copy
                )
                continue
            if role == "copy_open":
                copy = interval["subject"]
                if unit["side"] is not None and not str(before).startswith(
                    ("exists", "in", "scalar")
                ):
                    name = next(c[1] for c in self.cte_copies if c[0] == copy)
                    unit["reads"][unit["side"] > 0].append(name)
                continue
            if role == "cte_name":
                unit = units[text] = {"kind": None, "whole": set(), "side": 0}
                unit["reads"] = ([], [])
            elif role == "with_body":
                break
            elif role == "join_kind" and unit["kind"] != "FULL":
                unit["kind"], unit["side"] = text.split()[0], 1
            elif role == "membership_open" and text.startswith(" WHERE"):
                unit["side"] = None
            elif role in {"lateral_open", "lateral_close"}:
                unit["side"] = 2 if role == "lateral_open" else 1
            elif role.endswith("_reference") and unit["side"] is not None:
                if not role.startswith(("exists", "in", "scalar")):
                    unit["reads"][unit["side"] > 0].append(text)
            elif role == "full_union":
                unit["kind"] = "FULL"
                unit["whole"].add(0)
            elif role in {
                "group_by",
                "distinct",
                "distinct_group_by",
                "limit",
            } or role.startswith(("aggregate_", "window_", "set_", "values")):
                unit["whole"].add(unit["side"])
        pending = []
        for unit in units.values():
            # A LATERAL body that stays a table of its own hides what it reads.
            right = [] if 2 in unit["whole"] else unit["reads"][1]
            unit["reads"] = (unit["reads"][0], right)
            if unit["kind"] in {"RIGHT", "FULL"}:
                pending += unit["reads"][0]
            if unit["kind"] in {"LEFT", "FULL"}:
                pending += right
        found = set()
        while pending:
            name = pending.pop()
            if name not in found and not units[name]["whole"] - {2}:
                found.add(name)
                pending += [*units[name]["reads"][0], *units[name]["reads"][1]]
        return found

    def rule_compared(self, tests, nullable, place):
        """The tests of a condition that compare with 0, so that MySQL joins them not: all
        of them inside an outer JOIN; but in a test, a semijoin that reads no row and any
        test over rows that MySQL stores for each tested row; and an antijoin beside
        another semijoin in SQL that MySQL may run once per outer row."""
        if self.family != "mysql":
            return []
        alone = [
            test
            for test, semijoin in tests
            if place != "test"
            and (semijoin and test in self.rowless_tests or test in self.stored_tests)
        ]
        beside = place != "once" and any(
            semijoin and test not in alone for test, semijoin in tests
        )
        return [
            test
            for test, semijoin in tests
            if nullable or test in alone or not semijoin and beside
        ]

    def rerun_ctes(self):
        """The CTEs that MySQL would run once per row of an outer JOIN, a test or a let that
        reads them while their SQL holds an outer JOIN and another JOIN, semijoins among
        them, or an antijoin and a JOIN, once MySQL has merged each CTE that it can and
        that keeps no LIMIT: MySQL 8.4.12 and 8.4.13 return wrong rows there. In the order of the
        WITH list; the JOINs of one that is found run once, so they count in no later
        one."""

        def key(subject):
            return subject["kind"], subject["position"]

        def block(at):
            new = {"reads": ([], []), "tests": [], "kind": None, "whole": False}
            return blocks.setdefault(at, new)

        blocks: dict[Any, dict[str, Any]] = {}
        stack: list[Any] = [None]
        copy = None
        for interval, text in self.lexical:
            role = interval["role"]
            if copy is not None:
                copy = (
                    None
                    if (role, interval["subject"]) == ("copy_close", copy)
                    else copy
                )
                continue
            top = block(stack[-1])
            if role in {"cte_name", "with_body"}:
                stack = [text if role == "cte_name" else None]
            elif role in {"exists_open", "in_open", "membership_open", "lateral_open"}:
                at = key(interval["subject"])
                if at not in top["tests"]:
                    top["tests"].append(at)
                stack.append(at)
            elif role in {
                "exists_close",
                "in_close",
                "membership_close",
                "lateral_close",
            }:
                stack.pop()
            elif role == "join_kind" and top["kind"] != "FULL":
                top["kind"] = text.split()[0]
            elif role == "full_union":
                top["kind"], top["whole"] = "FULL", True
            elif role == "copy_open" or role.endswith("_reference"):
                if role == "copy_open":
                    copy = interval["subject"]
                    text = next(c[1] for c in self.cte_copies if c[0] == copy)
                top["reads"][top["kind"] is not None].append(text)
            elif role in {"group_by", "distinct", "limit"} or (
                role.startswith(("aggregate_", "window_", "set_", "values"))
            ):
                top["whole"] = True
            elif role == "every_row":
                # That of a CTE needs a reason (below).
                top["whole"] |= isinstance(stack[-1], tuple)
        # The tests that MySQL joins, each with whether it makes a semijoin of it or an
        # antijoin. JOINs count as outer ones, all but the antijoins, and antijoins.
        joined = {
            key(test): semijoin
            for tests, compared, *_ in self.conditions
            for test, semijoin in tests
            if test not in compared
        }

        def total(*parts):
            return tuple(sum(kind) for kind in zip(*parts, strict=True))

        def misruns(outer, other, anti):
            return (outer and other > 1) or (anti and other)

        def level(at):
            """A block with those of its semijoins, which MySQL runs as one, and the
            antijoins in them, whose SQL is the build input of each."""
            parts, anti = [at], []
            for test in blocks[at]["tests"]:
                if test in joined and joined[test]:
                    for known, more in zip((parts, anti), level(test), strict=True):
                        known += more
                elif test in joined:
                    anti.append(test)
            return parts, anti

        reruns: dict[str, list[tuple[int, int, int]]] = {}
        rowless = {key(test) for test in self.rowless_tests}
        pending = [
            (at, 0) for at in blocks if isinstance(at, tuple) and at not in rowless
        ]
        for at, built in pending:
            parts, anti = level(at)
            pending += [(test, 1) for test in anti]
            for name in (name for p in parts for name in sum(blocks[p]["reads"], [])):
                reruns.setdefault(name, []).append(
                    (0, len(parts) - 1 + built, len(anti))
                )
        for item in blocks.values():
            left, right = item["reads"]
            for name in left if item["kind"] in {"RIGHT", "FULL"} else []:
                reruns.setdefault(name, []).append((0, 0, 0))
            for name in right if item["kind"] in {"LEFT", "FULL"} else []:
                reruns.setdefault(name, []).append((0, 0, 0))
        counts, found = {}, []

        def joins(at):
            """The JOINs of a block's merged SQL."""
            item = blocks[at]
            if item["whole"]:
                return 0, 0, 0
            outer = int(item["kind"] in {"LEFT", "RIGHT"})
            parts: list[tuple[int, ...]] = [(outer, int(item["kind"] is not None), 0)]
            parts += [counts[name] for name in sum(item["reads"], [])]
            for test in item["tests"]:
                if test[0] == "join_input":
                    parts.append(joins(test))
                elif test in joined and joined[test]:
                    parts += [(0, 1, 0), joins(test)]
                elif test in joined:
                    built = bool(misruns(*total((0, 1, 0), joins(test))))
                    parts.append((0, int(built), 1))
            return total(*parts)

        for name in self.row_ctes:
            # A LIMIT that another cause asks for has left its `every_row` at None.
            blocks[name]["whole"] |= self.row_ctes[name].get("every_row", "") is None
            counts[name] = joins(name)
            if any(counts[name]) and any(
                misruns(*total(counts[name], beside)) for beside in reruns.get(name, ())
            ):
                found.append(name)
                counts[name] = 0, 0, 0
        return found

    def kept_relations(self):
        """Each reason for a CTE to end in a LIMIT that keeps every row or in HAVING TRUE,
        then the reads of the CTEs that MySQL stores. With NULL in the column that a guard
        asks, a row that is not kept reads as one that a LEFT or RIGHT JOIN leaves out."""
        filtered = self.merged_filters() if self.beside_kept else ()
        for reader, name, columns in self.beside_kept:
            body = self.row_ctes.get(reader, {})
            is_full = body.get("join") and body.get("stored")
            _need(
                is_full
                or name not in filtered
                or any(
                    c["name"] in columns and self.tells(c)
                    for c in self.row_ctes[name]["outgoing"]
                ),
                "a kept column beside one that has a value in each row",
            )
        for name in self.untold_ctes():
            if "every_row" in self.row_ctes[name]:
                self.row_ctes[name]["every_row"] = None
        for name in self.rerun_ctes():
            _need(
                self.row_ctes[name].get("every_row"),
                "a relation whose JOINs MySQL would run again keeps every row",
            )
            self.row_ctes[name]["every_row"] = None
        ctes, kept, tied = self.row_ctes.items(), set(), self.tied_ctes()
        while True:
            stored = {name for name, body in ctes if body.get("every_row", "") is None}
            apart = self.laterals_apart(stored)
            limited = {name for name in tied if self.row_ctes[name].get("every_row")}
            limited -= {name for name, limit in apart.items() if limit}
            if not limited:
                break
            kept |= limited
            for name in limited:
                self.row_ctes[name]["every_row"] = None
        for name, limit in apart.items():
            end = "every_row" if limit else "kept_apart"
            _need(
                self.row_ctes[name].get(end),
                "a relation with a JOIN stays apart from a LATERAL table",
            )
            self.row_ctes[name][end] = None
        _need(self.reads_hold(apart, kept, tied), "a stored relation read twice")

    def repeated_tokens(self, tokens, ranges, *, right_join=None, join=" RIGHT JOIN "):
        """Check one repeated SQL fragment and all nested byte ranges."""
        bounds = {}
        for old, token in tokens:
            if old["role"] == "join_kind" and old["subject"] == right_join:
                token = join
            new, _ = self.take(old["kind"], old["role"], token, old["subject"])
            _need(new["origins"] == old["origins"])
            bounds[old["start"]] = new["start"]
            bounds[old["end"]] = new["end"]
        for role, subject, start, end in ranges:
            self.expected_ranges.append((role, subject, bounds[start], bounds[end]))

    def canonical_zeros(self):
        """Check that each MySQL Float equality writes ``x + 0e0`` for its operands just where
        MySQL can look one of them up in a table that it fills for the statement, as a MEMORY one
        tells -0.0 from 0.0: over rows that come from a relation that MySQL stores, at once or
        through relations that it merges; in a relation read, a semi or anti JOIN or a LATERAL
        body where it reads another row than that relation's, or two; and where it compares two
        row reads, one of another relation. A range, which can be one of one value, counts as an
        equality with a constant; with a row in a bound, for stored rows alone. Elsewhere it
        has the form of ``zero_form``."""
        # The CTEs, and the open relation reads and LATERAL bodies by their place, that read a
        # stored relation; the alias whose rows a read or a semi JOIN tests; and each read of a
        # field or a relation, a field by its alias.
        kept: set[Any] = set()
        own: dict[Any, str] = {}
        fields: list[tuple[int, str | None]] = []
        places: list[tuple[Any, tuple[Any, ...], bool]] = []
        body: tuple[Any, ...] = (None,)
        test, copy, previous = False, None, None
        for interval, text in self.lexical:
            role, before, previous = interval["role"], previous, interval["role"]
            # The tokens of a copy are checked against those of the relation it copies.
            if copy is not None:
                if (role, interval["subject"]) == ("copy_close", copy):
                    copy = None
                continue
            read = None
            if role in {"cte_name", "with_body"}:
                body, test = (text if role == "cte_name" else None,), False
            elif role in {"exists_open", "inline_open", "lateral_open"}:
                # A body in stages reads each as a derived table.
                if role == "lateral_open" or before == "from":
                    kept.add(body[-1])
                body += (interval["start"],)
            elif role in {"exists_close", "inline_close", "lateral_close"}:
                body = body[:-1]
            elif role == "membership_open" and text.startswith(" WHERE"):
                test = True  # to the end of its SELECT
            elif role == "exists_scope" or role == "join_scope" and test:
                own.setdefault(body, text)
            elif role == "copy_open":
                copy = interval["subject"]
                read = next(c[1] for c in self.cte_copies if c[0] == copy)
                role = str(before)
            elif role.endswith("_reference") and text in self.row_ctes:
                read = text
            elif role == "window_open" and len(body) == 1:
                kept.add((body[0], "windowed"))
            places.append((interval["start"], body, test))
            if role in {"value_scope", "capture_scope", "in_open", "scalar_open"} | {
                "exists_open",
                "not_in_match_open",
            }:
                field = text if role == "value_scope" else None
                fields.append((interval["start"], field))
            if read is None or role.startswith(("in", "scalar")):
                continue
            table = self.row_ctes[read]
            if (
                "every_row" in table
                or "kept_apart" in table
                or table.get("stored") is not None
                or read in kept
                or (read, "windowed") in kept
            ):
                kept.add(body[-1])
        ends = {start: end for _, _, start, end in self.expected_ranges}
        for start, form, ordered, pair, reads, band in self.float_equalities:
            end = ends[start]
            _, body, test = places[bisect_right(places, start, key=itemgetter(0)) - 1]
            tested = test or bool(body[1:])
            # A body reads the row outside by its captures alone.
            alias = own.get(body)
            read = {field for at, field in fields if start <= at < end}
            outside = None in read or alias is not None and read != {alias}
            if band and kept.isdisjoint(body[:-1]):
                outside = False
            if body[-1] in kept or tested and (pair or outside) or pair and reads:
                ordered = "zeros"
            _need(form == ordered, "canonical Float zeros")

    def merged_filters(self):
        """The CTEs that MySQL merges with a filter of their own or of one below. It tests what
        it pushes into a CTE that it stores after the filters there."""
        filtered, body, stored = set(), None, False
        for interval, text in self.lexical:
            role = interval["role"]
            if role in {"cte_name", "with_body"}:
                body = text if role == "cte_name" else None
                table = self.row_ctes.get(body, {})
                stored = table.get("stored") is not None and not table.get("join")
            elif stored or body is None:
                continue
            elif (
                text == " WHERE "
                or role == "join_kind"
                and text.split()[0] in {"INNER", "CROSS"}
                or text in filtered
                and role.endswith("_reference")
            ):
                filtered.add(body)
        return filtered

    def untold_ctes(self):
        """The CTEs behind a LEFT or RIGHT JOIN no column of which tells a row that a filter removes
        from one that the JOIN leaves out, in a statement with SQL that can fail. Whether a
        value above the JOIN needs that is the compiler's to find: the LIMIT leaves no guard."""
        failures = (*_FAILURES, " LPAD(", " MONTH)")
        if not any(mark in self.document["sql"] for mark in failures):
            return []
        filtered = self.merged_filters()
        return [name for name in filtered if self.row_ctes[name].get("untold")]

    def tied_ctes(self):
        """The CTEs whose own SQL picks among tied rows: an authored LIMIT, a window over the
        order of tied rows or a ROWS frame."""
        found, body = set(), None
        for interval, text in self.lexical:
            role = interval["role"]
            if role in {"cte_name", "with_body"}:
                body = text if role == "cte_name" else None
            elif body is not None and (
                role == "limit"
                or role == "window_open"
                and text in MYSQL_TIED_WINDOWS
                or role == "window_frame_unit"
                and text.startswith("ROWS")
            ):
                found.add(body)
        return found

    def reads_hold(self, apart, kept, tied):
        """Whether each CTE that MySQL stores in one temporary table with more than one row is
        read as MySQL 8.4.12, which can lose rows of a second read once that table leaves
        memory, reads it right.

        Each merged CTE stands in its readers: a read through it counts once for each read
        of it, and a copy of a CTE's SQL is a read where it stands. A CTE that is read more
        than once is read by name, each time in a SELECT of all its rows. MySQL's own
        INTERSECT and EXCEPT are read once. Copies stand for one that stays ``apart`` from
        a LATERAL table, for up to 61 reads, as MySQL computes each read of a relation that
        it merges, but not where it picks among ``tied`` rows, which could be others, or
        holds a parameter, which they would repeat. A CTE that MySQL would merge and that
        picks among tied rows itself is ``kept`` whole by a LIMIT for a second read, as
        MySQL would compute it again. The document does not hold the ``unique`` keys of a
        source, by which its rows may have no ties, so such a CTE may stand without that
        LIMIT here; the verifier of the compiler reads the keys."""

        def stored(name):
            body = self.row_ctes[name]
            whole = "every_row" in body or "kept_apart" in body
            return True if whole and name not in kept - once else body.get("stored")

        reads = {name: [] for name in [*self.row_ctes, None]}
        named, shared, copied, parameters = set(), set(), set(), set()
        once: set[str] = set()
        body, role = None, None
        for interval, text in self.lexical:
            before, role = role, interval["role"]
            if role == "cte_name":
                body = text
            elif role == "with_body":
                body = None
            elif role == "copy_open":
                name = next(
                    c[1] for c in self.cte_copies if c[0] == interval["subject"]
                )
                reads[body].append(name)
                copied.add(name)
            elif (
                interval["kind"] == "identifier"
                and role.endswith("_reference")
                and text in self.row_ctes
            ):
                reads[body].append(text)
                (shared if before == "shared_open" else named).add(text)
            elif interval["kind"] == "parameter" and body is not None:
                parameters.add(body)
        times = dict.fromkeys(self.row_ctes, 0)
        for reader in [None, *reversed(self.row_ctes)]:
            if reader in kept and times[reader] > 1 and stored(reader) is None:
                once.add(reader)
            each = (
                1
                if reader is None
                else 0
                if reader in copied
                else min(times[reader], 1)
                if stored(reader) is not None
                else times[reader]
            )
            for read in reads[reader]:
                times[read] = min(times[read] + each, 62)

        def held(name):
            if stored(name) is not True or times[name] < 2:
                return name not in copied | shared
            body = self.row_ctes[name]
            if body.get("set") and not body.get("union"):
                return False
            copies = (
                name in apart and times[name] <= 61 and name not in tied | parameters
            )
            return (name in copied, name in shared) == (copies, not copies)

        return (
            once == kept
            and not named & (copied | shared)
            and all(held(name) for name in self.row_ctes)
        )
