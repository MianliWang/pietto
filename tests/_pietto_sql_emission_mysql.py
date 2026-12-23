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

    def repeated_tokens(self, tokens, ranges, *, right_join=None):
        """Check one repeated SQL fragment and all nested byte ranges."""
        bounds = {}
        for old, token in tokens:
            if old["role"] == "join_kind" and old["subject"] == right_join:
                token = " RIGHT JOIN "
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
