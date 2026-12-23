"""The fixed decoder's MySQL relation forms: extended CTEs and relations read twice."""

from __future__ import annotations

from typing import Any

from _pietto_sql_emission import _need, MYSQL_TIED_WINDOWS
from _pietto_sql_emission_state import _State


class _Mysql(_State):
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
            elif role in {"group_by", "distinct", "limit"} or role.startswith(
                ("aggregate_", "window_", "set_", "values")
            ):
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
        """The tests of a condition that compare with 1, so that MySQL joins them not: all
        of them inside an outer JOIN; a semijoin that reads no row, but in a test; and an
        antijoin beside another semijoin in SQL that MySQL may run once per outer row."""
        if self.family != "mysql":
            return []
        alone = [
            test
            for test, semijoin in tests
            if semijoin and place != "test" and test in self.rowless_tests
        ]
        beside = place != "once" and any(
            semijoin and test not in alone for test, semijoin in tests
        )
        return [
            test
            for test, semijoin in tests
            if nullable or (test in alone if semijoin else beside)
        ]

    def rerun_ctes(self):
        """The CTEs that MySQL would run once per row of an outer JOIN, a test or a let that
        reads them while their SQL holds an outer JOIN and another JOIN, semijoins among
        them, or an antijoin and a JOIN, once MySQL has merged each CTE that it can and
        that keeps no LIMIT: MySQL 8.4.12 returns wrong rows there. In the order of the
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

    def stored_read_twice(self):
        """Whether the statement reads a CTE that MySQL stores in one temporary table with
        more than one row more than once, once each merged CTE stands in its readers, but
        through two copies of its SQL: a read through a merged CTE counts once for each read
        of it, and a copy is a read where it stands. A copied CTE is a UNION, a set read as
        groups or holds no parameter, and nothing reads it by name. MySQL 8.4.12 loses
        rows of a second read of such a table once it leaves memory; it computes each copy
        apart."""

        def stored(name):
            body = self.row_ctes[name]
            return True if "every_row" in body else body.get("stored")

        reads = {name: [] for name in [*self.row_ctes, None]}
        named, copied, parameters, tied = set(), set(), set(), set()
        body = None
        for interval, text in self.lexical:
            role = interval["role"]
            # An authored LIMIT, a window over the order of tied rows or a ROWS frame.
            if body is not None and (
                role == "limit"
                or role == "window_open"
                and text in MYSQL_TIED_WINDOWS
                or role == "window_frame_unit"
                and text.startswith("ROWS")
            ):
                tied.add(body)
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
                named.add(text)
            elif interval["kind"] == "parameter" and body is not None:
                parameters.add(body)
        times = dict.fromkeys(self.row_ctes, 0)
        for reader in [None, *reversed(self.row_ctes)]:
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
                times[read] = min(times[read] + each, 3)

        def reach(name):
            seen, pending = {name}, [name]
            while pending:
                for read in reads[pending.pop()]:
                    if read not in seen:
                        seen.add(read)
                        pending.append(read)
            return seen

        def held(name):
            if name not in copied:
                return stored(name) is not True or times[name] <= 1
            body = self.row_ctes[name]
            # What a copy reads is computed again for each copy: none may pick among tied rows.
            return (
                stored(name) is True
                and times[name] == 2
                and not reach(name) & tied
                and (body.get("union") if body.get("set") else name not in parameters)
            )

        return bool(named & copied) or not all(held(name) for name in self.row_ctes)
