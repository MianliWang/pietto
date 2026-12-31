"""The fixed decoder's window family."""

from __future__ import annotations

from itertools import takewhile
import re
from typing import Any, cast

from _pietto_sql_emission import (
    _need,
    COUNT_MAX,
    COUNT_STORAGE,
    encoded,
    I64_MAX,
    never_none,
    SIGNED_BITS,
    WINDOW_DISTRIBUTION_FUNCTIONS,
    WINDOW_FRAME_UNITS,
    WINDOW_NUMERIC_AGGREGATES,
    WINDOW_RANK_FUNCTIONS,
    WINDOW_SPELLINGS,
)
from _pietto_sql_emission_document import _keys, _reference
from _pietto_sql_emission_state import _State


_WINDOW_PARTS = {
    "window_frame_offset_domain",
    "window_range_arithmetic",
    "window_partition_comparison",
    "window_order_comparison",
}
FRAME_GUARDS = {
    "ROW_NUMBER()": ("before", " > 1 THEN "),
    "LEAD(1)": ("after", " = 1 THEN "),
}


def _row_bound(text):
    """How far from its row a frame ends; None at the end of the partition."""
    number, _, side = text.partition(" ")
    if number == "UNBOUNDED":
        return None
    return (
        0 if number == "CURRENT" else int(number) * (-1 if side == "PRECEDING" else 1)
    )


def extreme_forms(name, nullable, key, frame):
    """What MySQL's SQL holds for the MIN or MAX, `name`, of `x`: `x` itself, the call over its own
    window, with COALESCE or without, that over the whole partition, and FIRST_VALUE and
    LAST_VALUE. `key` has the direction and the place of None where `x` is the window's first
    key. The value at the edge of the frame is the extreme, and behind None that of the
    partition; MySQL reads it once, where it would read the frame again for each row."""
    rows = frame is not None and frame["unit"] == "rows"
    bounds = ("UNBOUNDED PRECEDING", "CURRENT ROW")
    if frame is not None:
        bounds = (frame["start"], frame["end"])
    start, end = map(_row_bound, bounds)
    empty = (start or 0) > 0 or (end or 0) < 0
    coalesced = rows and (nullable or empty or start == 0)
    call = [f"{name}(COALESCE(x))" if coalesced else f"{name}(x)"]
    whole = f"{name}(x) whole"
    if key is None or start is None and end in (None, 0):
        return call
    if empty and 0 in (start, end):  # it holds no row
        return call
    descending, none_first = key
    if not coalesced and not (nullable and none_first == descending):
        return call
    first = (name == "MIN") != descending
    ends = {True: (start, "FIRST_VALUE(x)"), False: (end, "LAST_VALUE(x)")}

    def edge(side):
        bound, value = ends[side]
        if bound == 0:
            return "x"
        return None if bound is None and not empty else value

    def when(test, then):
        return ["CASE WHEN COALESCE(", test, ") IS NOT NULL THEN ", then, " END"]

    near, far = edge(first), edge(not first)
    if near == "x" and (not nullable or first != none_first or far == "x"):
        return when(whole, "x")
    if not nullable or first != none_first:
        return [near or whole]
    if ends[first][0] is None:
        return when(far, whole)
    if start is not None and end is not None and end - start < 24:
        return call
    return ["COALESCE(", near, ", ", *(when(far, whole) if far else [whole]), ")"]


class _Windows(_State):
    def window_order_key(self, subject):
        """One column that an OVER body sorts by."""
        _, alias = self.take("identifier", "window_order_scope")
        self.take("syntax", "window_order_qualifier", ".", subject)
        token, name = self.take("identifier", "window_order_column")
        return {"alias": alias, "name": name, "terminal": token["subject"]}

    def window_specification_parse(self, subject):
        """One OVER body: partitions, orders and an optional exact frame."""
        partitions, orders = [], []
        if self.peek() == "window_partition":
            self.take("syntax", "window_partition", "PARTITION BY ", subject)
            while True:
                _, alias = self.take("identifier", "window_partition_scope")
                self.take("syntax", "window_partition_qualifier", ".", subject)
                token, name = self.take("identifier", "window_partition_column")
                zero = self.peek() == "float_key_zero"
                if zero:
                    self.take("syntax", "float_key_zero", " + 0e0", subject)
                partitions.append(
                    {
                        "alias": alias,
                        "name": name,
                        "terminal": token["subject"],
                        "zero": zero,
                    }
                )
                if self.peek() != "window_partition_separator":
                    break
                self.take("syntax", "window_partition_separator", ", ", subject)
        if self.peek() == "window_spec_separator":
            self.take("syntax", "window_spec_separator", " ", subject)
        if self.peek() == "window_order":
            self.take("syntax", "window_order", "ORDER BY ", subject)
            while True:
                key, direction, written = self.order_key(
                    lambda: self.window_order_key(subject),
                    "window_order_direction",
                    subject,
                )
                orders.append(key | {"direction": direction, "written": written})
                if self.peek() != "window_order_separator":
                    break
                self.take("syntax", "window_order_separator", ", ", subject)
        frame = None
        if self.peek() == "window_frame_separator":
            self.take("syntax", "window_frame_separator", " ", subject)
        if self.peek() == "window_frame_unit":
            _, unit = self.take("syntax", "window_frame_unit", subject=subject)
            _need(unit in WINDOW_FRAME_UNITS, "window frame unit")
            _, start_bound = self.take("syntax", "window_frame_start", subject=subject)
            self.take("syntax", "window_frame_and", " AND ", subject)
            _, end_bound = self.take("syntax", "window_frame_end", subject=subject)
            exclusion = None
            if self.peek() == "window_frame_exclusion":
                _, exclusion = self.take(
                    "syntax", "window_frame_exclusion", subject=subject
                )
                _need(
                    exclusion
                    in {" EXCLUDE CURRENT ROW", " EXCLUDE GROUP", " EXCLUDE TIES"},
                    "window frame exclusion",
                )
            frame = {
                "unit": unit.split(" ")[0].lower(),
                "start": start_bound,
                "end": end_bound,
                "exclusion": exclusion,
            }
        return {"partitions": partitions, "orders": orders, "frame": frame}

    def window_parse(self, block):
        """One window occurrence, whose sum can give 0 where it adds nothing up."""
        subject = self.lexical[self.cursor][0]["subject"]
        if self.peek() != "window_zero_open":
            return self.guarded_window_parse()
        return self.zero_parse("window", subject, self.guarded_window_parse)

    def guarded_window_parse(self):
        """One window occurrence: MySQL's guard of a frame without the current row, its spelling,
        arguments and OVER specification."""
        start = self.lexical[self.cursor][0]["start"]
        subject = self.lexical[self.cursor][0]["subject"]
        _need(subject["kind"] == "window", "window occurrence kind")
        guard = guarded = None
        if self.peek() == "frame_row_open":
            self.take("syntax", "frame_row_open", "CASE WHEN ", subject)
            _, call = self.take("syntax", "frame_row_call", subject=subject)
            _need(call in FRAME_GUARDS, "frame guard")
            guard, then = FRAME_GUARDS[call]
            guarded = self.window_reference_parse(subject)
            self.take("syntax", "frame_row_then", then, subject)
        node = self.window_calls_parse(subject)
        if guard is not None:
            _need(node["specification"] == guarded, "one window under a frame guard")
            empty = " ELSE 0 END" if node["spelling"] == "COUNT(" else " END"
            self.take("syntax", "frame_row_close", empty, subject)
        end = self.lexical[self.cursor - 1][0]["end"]
        self.expected_ranges.append(("window", subject, start, end))
        return {"window": subject, "guard": guard, **node}

    def frame_guard(self, function, frame):
        """The guard that a frame needs: MySQL takes the only row of a constant relation for one
        in a frame that leaves it out."""
        if self.family != "mysql" or frame is None:
            return None
        if function not in WINDOW_NUMERIC_AGGREGATES | {
            "first_value",
            "last_value",
            "nth_value",
        }:
            return None
        if re.fullmatch(r"[1-9][0-9]* PRECEDING", frame["end"]):
            return "before"
        return (
            "after" if re.fullmatch(r"[1-9][0-9]* FOLLOWING", frame["start"]) else None
        )

    def window_extreme(self, subject):
        """The function of a window that is a MIN or MAX on MySQL, whose SQL can have calls of
        other functions: as its calls say it, or else its published origin."""
        if self.family != "mysql":
            return None
        spelled = {
            text
            for token, text in self.lexical[self.cursor :]
            if token["role"] == "window_open" and token["subject"] == subject
        }
        for name in ("MIN", "MAX"):
            if f"{name}(" in spelled:
                return name
        for column in self.document["columns"]:
            origin = column["correspondence"].get("window_origin") or {}
            if origin.get("window") == subject and origin["function"] in {"min", "max"}:
                return origin["function"].upper()
        return None

    def window_extreme_parse(self, name, subject):
        """The parts of a MIN or MAX on MySQL, as `extreme_forms` writes them."""
        cast = self.peek() == "window_result_cast_open"
        if cast:
            self.take("syntax", "window_result_cast_open", "CAST(", subject)
        parts, reads, own, wholes = [], [], [], []
        while self.peek() in {
            "window_extreme_text",
            "window_open",
            "window_argument_scope",
        }:
            if self.peek() == "window_extreme_text":
                _, text = self.take("syntax", "window_extreme_text", subject=subject)
                parts.append(text)
                continue
            call, coalesced = None, False
            if self.peek() == "window_open":
                _, call = self.take("syntax", "window_open", subject=subject)
                _need(
                    call in {f"{name}(", "FIRST_VALUE(", "LAST_VALUE("},
                    "a call of an extreme",
                )
                arguments, coalesced = self.window_arguments_parse(subject)
                _need(arguments is not None and len(arguments) == 1, "one argument")
                assert arguments is not None
                read = arguments[0]
            else:
                _, alias = self.take("identifier", "window_argument_scope")
                self.take("syntax", "window_argument_qualifier", ".", subject)
                _, column = self.take("identifier", "window_argument_column")
                read = {"kind": "port", "alias": alias, "name": column, "cast": None}
            reads.append(read)
            if call is None:
                parts.append("x")
                continue
            over = self.window_over_parse(subject)
            value = "COALESCE(x)" if coalesced else "x"
            specification = self.window_defined(over)
            ordered = bool(specification["orders"])
            # A call without an order has the whole partition for a frame, as an authored
            # window without one does, where it stands alone.
            alone = not parts and self.peek() != "window_extreme_text"
            whole = not ordered and specification["frame"] is None
            parts.append(f"{call}{value}){' whole' if whole else ''}")
            (wholes if whole else own).append(over)
            _need(ordered or whole or alone, "a call over a frame without an order")
        _need(
            bool(reads) and all(read == reads[0] for read in reads),
            "one value of an extreme",
        )
        _need(all(over == own[0] for over in own), "one window of an extreme")
        result_cast = None
        if cast:
            _, token = self.take("syntax", "window_result_cast_close", subject=subject)
            _need(token == " AS SIGNED)", "window result cast")
            result_cast = "SIGNED"
        return {
            "one_zero": self.one_zero(subject),
            "spelling": f"{name}(",
            "result_cast": result_cast,
            "arguments": reads[:1],
            "coalesced": False,
            "extreme": parts,
            "whole": wholes,
            "specification": (own or wholes)[0],
        }

    def hidden_window(self):
        """The keys and the offsets of a window that the SQL does not hold, as the
        requirements of the document at this place count them."""
        generated = [
            item["kind"]
            for item in self.document["requirements"]
            if item["denominator"] == "generated"
        ]
        seen = sum(item[0] == "window_computation" for item in self.row_generated)
        places = [i for i, kind in enumerate(generated) if kind == "window_computation"]
        _need(seen < len(places), "a window without its requirement")
        parts = generated[places[seen] + 2 :]
        kinds = list(takewhile(lambda kind: kind in _WINDOW_PARTS, parts))
        keys = kinds.count("window_order_comparison")
        offsets = [None] * kinds.count("window_frame_offset_domain")
        return {"orders": [None] * keys, "offsets": offsets}

    def authored_keys(self, node, specification):
        """The window of a MIN or MAX without the key that its SQL adds. Over a frame up to the
        peers of a row, or to the end of the partition, MySQL reads ROWS UNBOUNDED PRECEDING, the
        peers by the value, the extreme one first."""
        orders = specification["orders"]
        if len(orders) == len(self.hidden_window()["orders"]):
            return specification
        frame, last = specification["frame"], orders[-1]
        _need(
            (frame["unit"], frame["start"], frame["end"])
            == ("rows", "UNBOUNDED PRECEDING", "CURRENT ROW")
            and last["name"] == node["arguments"][0]["name"]
            and all(key["name"] != last["name"] for key in orders[:-1])
            and last["direction"] == ("desc" if node["spelling"] == "MAX(" else "asc")
            and last["written"] in (None, "last"),
            "a running extreme sorts the peers by its value",
        )
        return specification | {"orders": orders[:-1]}

    def extreme_check(self, node, specification, window_input, many):
        """The form of a MIN or MAX on MySQL is the one that its window asks for, or beside
        `many` windows a call over it alone."""
        name = node["spelling"][:-1]
        parts = node["extreme"]
        orders = specification["orders"]
        if orders[:1] == [None]:
            whole = f"{name}(x) whole"
            _need(
                whole in parts and not any("VALUE(" in p for p in parts), "an extreme"
            )
            return
        if not orders:
            _need(parts in ([f"{name}(x) whole"], [f"{name}(x)"]), "an extreme")
            return
        (read,) = node["arguments"]
        first = orders[0]
        key = None
        if first["name"] == read["name"]:
            descending = first["direction"] == "desc"
            placed = first["written"] is not None
            key = (descending, descending if placed else not descending)
        nullable = not never_none(window_input(read))
        frame = specification["frame"]
        forms = [extreme_forms(name, nullable, key, frame)]
        # The query's own WHERE can test that the value is there.
        if nullable and re.search(r" IS NOT NULL\)", self.sql.decode()):
            forms.append(extreme_forms(name, False, key, frame))
        if many:
            forms.append(extreme_forms(name, nullable, None, frame))
        _need(parts in forms, "a MySQL extreme is read once, or through COALESCE")

    def window_defined(self, over):
        """The specification of an OVER clause, that of its name in the WINDOW clause ahead."""
        if "reference" not in over:
            return over
        at = next(
            i
            for i, (token, text) in enumerate(self.lexical)
            if i > self.cursor
            and token["role"] == "window_definition"
            and text == over["reference"]
        )
        roles = []
        for token, text in self.lexical[at + 1 :]:
            if token["role"] in {"window_clause_separator", "window_spec_close"}:
                break
            roles.append(token["role"])
        return {
            "orders": [role for role in roles if role == "window_order_column"],
            "frame": True if "window_frame_unit" in roles else None,
        }

    def window_calls_parse(self, subject):
        """The calls of one window occurrence."""
        extreme = self.window_extreme(subject)
        if extreme:
            return self.window_extreme_parse(extreme, subject)
        if self.totals(subject):
            function, (arguments, coalesced), specification = self.total_parse(
                subject,
                "window_open",
                lambda: self.window_arguments_parse(subject),
                lambda: self.window_over_parse(subject),
            )
            return {
                "spelling": f"{function.upper()}(",
                "total": True,
                "result_cast": None,
                "arguments": arguments,
                "coalesced": coalesced,
                "specification": specification,
            }
        if self.peek() == "decimal_recipe_text":
            text, (arguments, coalesced), specification = self.mean_parse(
                subject,
                "window_open",
                lambda: self.window_arguments_parse(subject),
                lambda: self.window_over_parse(subject),
            )
            return {
                "spelling": "AVG(",
                "mean": text,
                "result_cast": None,
                "arguments": arguments,
                "coalesced": coalesced,
                "specification": specification,
            }
        if self.peek() == "decimal_guard_open":
            _need(self.family == "mysql", "Decimal total family")
            (arguments, coalesced), specification, cast = self.decimal_total_parse(
                subject,
                "window_open",
                lambda: self.window_arguments_parse(subject),
                lambda: self.window_over_parse(subject),
            )
            return {
                "spelling": "SUM(",
                "guarded": True,
                "result_cast": cast,
                "arguments": arguments,
                "coalesced": coalesced,
                "specification": specification,
            }
        cast = self.peek() == "window_result_cast_open"
        if cast:
            self.take("syntax", "window_result_cast_open", "CAST(", subject)
        or_zero = cast and self.peek() == "window_zero_open"
        if or_zero:
            _need(self.family == "postgres", "the zero of a sum around its cast")
            self.take("syntax", "window_zero_open", "COALESCE(", subject)
        _, spelling = self.take("syntax", "window_open", subject=subject)
        _need(spelling in WINDOW_SPELLINGS, "window spelling")
        function = WINDOW_SPELLINGS[spelling]
        arguments, coalesced = self.window_arguments_parse(subject)
        _need(arguments is not None or function == "count", "a count of rows")
        specification = self.window_over_parse(subject)
        if or_zero:
            self.take("syntax", "window_zero_close", ", 0)", subject)
        result_cast = None
        if cast:
            _, token = self.take("syntax", "window_result_cast_close", subject=subject)
            _need(
                token.startswith(" AS ") and token.endswith(")"), "window result cast"
            )
            result_cast = token[4:-1]
        if function not in WINDOW_NUMERIC_AGGREGATES:
            signed = self.family == "mysql" and function in WINDOW_RANK_FUNCTIONS
            _need(result_cast == ("SIGNED" if signed else None), "window result cast")
        one_zero = self.one_zero(subject)
        return {
            "one_zero": one_zero,
            "or_zero": or_zero,
            "spelling": spelling,
            "result_cast": result_cast,
            "rows": arguments is None,
            "arguments": arguments or [],
            "coalesced": coalesced,
            "specification": specification,
        }

    def window_arguments_parse(self, subject):
        """The arguments of one window call, None for the rows of a `count()`, and whether one is
        under COALESCE."""
        if self.peek() == "window_row_count":
            self.take("syntax", "window_row_count", "*", subject)
            return None, False
        arguments = []
        coalesced = False
        while self.peek() not in {"window_close", None}:
            if self.peek() == "window_argument_separator":
                self.take("syntax", "window_argument_separator", ", ", subject)
            argument_cast = self.peek() == "window_argument_cast_open"
            if argument_cast:
                self.take("syntax", "window_argument_cast_open", "CAST(", subject)
            if self.peek() == "window_argument_coalesce_open":
                self.take(
                    "syntax", "window_argument_coalesce_open", "COALESCE(", subject
                )
                coalesced = True
            if self.peek() == "window_argument_scope":
                _, alias = self.take("identifier", "window_argument_scope")
                self.take("syntax", "window_argument_qualifier", ".", subject)
                token, name = self.take("identifier", "window_argument_column")
                read = {"kind": "port", "alias": alias, "name": name, "cast": None}
                arguments.append(read)
                if coalesced:
                    self.take("syntax", "window_argument_coalesce_close", ")", subject)
                if argument_cast:
                    _, token = self.take(
                        "syntax", "window_argument_cast_close", subject=subject
                    )
                    _need(
                        token.startswith(" AS ") and token.endswith(")"),
                        "window argument cast",
                    )
                    read["cast"] = token[4:-1]
            else:
                _, literal = self.take(
                    "literal", "window_argument_literal", subject=subject
                )
                arguments.append({"kind": "literal", "value": literal})
        return arguments, coalesced

    def window_over_parse(self, subject):
        """The end of one window call and its OVER specification."""
        self.take("syntax", "window_close", ")", subject)
        return self.window_reference_parse(subject)

    def window_reference_parse(self, subject):
        """One OVER clause: a window's name or its specification."""
        self.take("syntax", "window_over", " OVER ", subject)
        if self.peek() == "window_reference":
            _, symbol = self.take("identifier", "window_reference")
            return {"reference": symbol}
        inner = self.lexical[self.cursor][0]["start"]
        self.take("syntax", "window_spec_open", "(", subject)
        specification = self.window_specification_parse(subject)
        closed, _ = self.take("syntax", "window_spec_close", ")", subject)
        self.expected_ranges.append(
            ("window_specification", subject, inner, closed["end"])
        )
        return specification | {"text": self.sql[inner : closed["end"]]}

    def window_clause_parse(self):
        """The generated WINDOW clause, definition by definition."""
        if self.peek() != "window_clause":
            return []
        stage, _ = self.take("syntax", "window_clause", " WINDOW ")
        definitions = []
        while True:
            token, symbol = self.take("identifier", "window_definition")
            subject = token["subject"]
            self.take("syntax", "window_definition_as", " AS ", subject)
            start = self.lexical[self.cursor][0]["start"]
            self.take("syntax", "window_spec_open", "(", subject)
            specification = self.window_specification_parse(subject)
            closed, _ = self.take("syntax", "window_spec_close", ")", subject)
            self.expected_ranges.append(
                ("window_specification", subject, start, closed["end"])
            )
            text = self.sql[start : closed["end"]]
            definitions.append(
                {
                    "symbol": symbol,
                    "specification": specification | {"text": text},
                    # Declared for the calls that read it, not by the author.
                    "shared": subject["kind"] == "window",
                }
            )
            if self.peek() != "window_clause_separator":
                break
            self.take("syntax", "window_clause_separator", ", ", stage["subject"])
        # An authored window that no call names goes, and the others keep their names.
        numbers = [int(item["symbol"].removeprefix("w")) for item in definitions]
        gaps = [b - a - 1 for a, b in zip([-1, *numbers], numbers)]
        _need(
            [item["symbol"] for item in definitions] == [f"w{n}" for n in numbers]
            and all(
                gap == 0
                or gap > 0
                and (self.windows_left_out or self.family == "mysql")
                for gap in gaps
            ),
            "generated window symbols",
        )
        return definitions

    def ties_open(self, block):
        """The outputs of the SELECT around a stage: a `FIRST_VALUE` or a column of the stage."""
        self.take("syntax", "checked_select", "SELECT ", block)
        outputs = []
        while True:
            if outputs:
                self.take("syntax", "separator", ", ")
            window = None
            if self.peek() == "window_open":
                token, _ = self.take("syntax", "window_open", "FIRST_VALUE(")
                window = token["subject"]
            _, alias = self.take("identifier", "checked_scope")
            self.take("syntax", "checked_qualifier", ".")
            _, column = self.take("identifier", "checked_column")
            over = None if window is None else self.window_over_parse(window)
            token, _ = self.take("syntax", "alias", " AS ")
            _, label = self.take("identifier", "label", None, token["subject"])
            _need(column == label, "a column around a stage keeps its name")
            outputs.append(
                {"alias": alias, "label": label, "export": token["subject"]}
                | {"window": window, "over": over}
            )
            if self.peek() != "separator":
                break
        self.take("syntax", "checked_from", " FROM (", block)
        return {"outputs": outputs}

    def ties_items(self, windows_seen):
        """The last columns of a stage for the SELECT around it, each a key or a numbering."""
        items = {}
        while self.peek() == "window_tie_item":
            token, _ = self.take("syntax", "window_tie_item", ", ")
            subject = token["subject"]
            if self.peek() == "window_open":
                _, call = self.take("syntax", "window_open", subject=subject)
                _need(call in {"RANK(", "ROW_NUMBER("}, "a numbering of rows")
                over = self.window_over_parse(subject)
                item = {"spelling": call, "specification": over, "guard": None}
                windows_seen.append(item)
            else:
                self.take("identifier", "window_partition_scope")
                self.take("syntax", "window_partition_qualifier", ".", subject)
                _, name = self.take("identifier", "window_partition_column")
                item = {"key": name}
            self.take("syntax", "window_tie_alias", " AS ", subject)
            _, label = self.take("identifier", "window_tie_column", None, subject)
            items[label] = item
        return items

    def ties_close(self, block, around):
        """The end of the SELECT around a stage. Each of its windows begins with the last of the rows
        that tie, by the numberings of the one window that the extremes read in the stage."""
        self.take("syntax", "checked_alias", ") AS ", block)
        self.take("identifier", "checked_input", around["alias"], block)
        parsed, items = around["parsed"], around["items"]
        _need(
            [(item["label"], item["export"]) for item in parsed]
            == [(item["label"], item["export"]) for item in around["outputs"]]
            and all(item["alias"] == around["alias"] for item in around["outputs"]),
            "the SELECT around a stage shows its columns",
        )
        keys = {label: item["key"] for label, item in items.items() if "key" in item}
        keys |= {
            item["label"]: item["node"]["name"]
            for item in parsed
            if item["node"]["kind"] == "carry"
        }
        read = {}
        separator = ("window_clause", " WINDOW ")
        while self.peek() == separator[0]:
            self.take("syntax", *separator)
            separator = ("window_clause_separator", ", ")
            token, name = self.take("identifier", "window_definition")
            subject = token["subject"]
            self.take("syntax", "window_definition_as", " AS ", subject)
            self.take("syntax", "window_spec_open", "(", subject)
            ties = self.window_specification_parse(subject)
            self.take("syntax", "window_spec_close", ")", subject)
            _need(name == f"ties{len(read)}", "a window around a stage")
            *partitions, rank = ties["partitions"]
            (row,) = ties["orders"]
            numbered = [items[key["name"]] for key in (rank, row)]
            shared = numbered[0]["specification"].get("reference")
            within = around["declared"][shared]
            running = {"unit": "rows", "start": "UNBOUNDED PRECEDING"}
            running |= {"end": "CURRENT ROW", "exclusion": None}
            _need(
                [item["spelling"] for item in numbered] == ["RANK(", "ROW_NUMBER("]
                and numbered[0]["specification"] == numbered[1]["specification"]
                and within["frame"] == ties["frame"] == running
                and row["direction"] == "desc"
                and [(keys[key["name"]], key["zero"]) for key in partitions]
                == [(key["name"], key["zero"]) for key in within["partitions"]],
                "the last of the rows that tie",
            )
            read[name] = (shared, {key["name"] for key in within["orders"]})
        for item, shown in zip(parsed, around["outputs"], strict=True):
            node = item["node"]
            own = node["specification"].get("reference") if "extreme" in node else None
            tied = [
                name
                for name, (shared, orders) in read.items()
                if own == shared and node["arguments"][0]["name"] not in orders
            ]
            over = shown["over"]
            _need(
                tied == ([] if over is None else [over.get("reference")]),
                "a value of the last of the rows that tie",
            )

    def shared_windows_check(self, calls, definitions):
        """MySQL computes each OVER clause apart that repeats a window's text: two calls that
        write one text read a generated name for it, and no such name stands for one call. Over
        a ROWS frame that starts at the current row, a FIRST_VALUE that reads one name with a
        LAST_VALUE gives the frame's last row, so those two are apart."""

        uses = [
            (over, functions, times or bool(node["guard"]))
            for node in calls
            for over, functions, times in self.window_uses(node)
        ]

        def of(reference):
            return [use for use in uses if use[0].get("reference") == reference]

        windows = [
            (item["specification"], item["shared"], of(item["symbol"]))
            for item in definitions
        ] + [(use[0], None, [use]) for use in of(None)]
        written: dict[str, list[set[str]]] = {}
        for specification, shared, readers in windows:
            functions = {name for _, names, _ in readers for name in names}
            frame = specification["frame"] or {"unit": None}
            edges = (
                {"first_value", "last_value"}
                if frame["unit"] == "rows"
                and frame["start"] in {"CURRENT ROW", "0 PRECEDING", "0 FOLLOWING"}
                else set()
            )
            _need(
                not edges or not edges <= functions,
                "FIRST_VALUE reads a window with LAST_VALUE",
            )
            _need(
                not shared or len(readers) > 1 or readers[0][2],
                "a generated window that one call reads",
            )
            if shared is not False:
                same = written.setdefault(specification["text"], [])
                same.append(functions & edges)
                _need(
                    len(same) == 1
                    or sorted(map(sorted, same)) == [["first_value"], ["last_value"]],
                    "a window text written twice",
                )

    @staticmethod
    def window_uses(node):
        """Each window that a value reads, with the functions that read it and whether several
        of its calls do."""
        if "extreme" not in node:
            several = node.get("total", False) or "mean" in node
            names = {WINDOW_SPELLINGS[node["spelling"]]}
            return [(node["specification"], names, several)]
        own = [
            part.partition("(")[0].lower()
            for part in node["extreme"]
            if "(" in part and part != "COALESCE(" and not part.endswith(" whole")
        ]
        found = [
            (over, {"whole"}, len(node["whole"]) > 1) for over in node["whole"][:1]
        ]
        if own or node["guard"] is not None:
            found.append((node["specification"], set(own), len(own) > 1))
        return found

    @staticmethod
    def widest(states):
        """The nullability of a value that may be any of these; None: not known here."""
        found = list(states)
        return next(s for s in (True, None, "unknown", False) if s in found)

    def window_realization(self, function, value, literal, missing, deciding):
        """This window result's own domain, derived here and not read back.

        A ranking or bucket result is the target's own signed64; a distribution
        result is its own double; a navigation or frame-sensitive result carries
        its value argument and gains only the possibility of NULL.
        """
        if function in WINDOW_RANK_FUNCTIONS:
            # A bucket result is the width the target itself returns: PostgreSQL's
            # ntile sends int4 where its ranking functions send int8.
            bucket = function == "ntile" and self.family == "postgres"
            storage = "pg_int4" if bucket else COUNT_STORAGE[self.family]
            bound = (1 << 31) - 1 if bucket else COUNT_MAX
            return {
                "tag": "Int",
                "storage": {"kind": storage},
                "nullable": False,
                "domain": {"kind": "int_range", "min": "0", "max": str(bound)},
                "proven_int_range": (0, bound),
            }
        if function in WINDOW_DISTRIBUTION_FUNCTIONS:
            return {
                "tag": "Float",
                "storage": {
                    "kind": "pg_float8" if self.family == "postgres" else "my_double"
                },
                "nullable": False,
                "domain": {"kind": "float64"},
            }
        _need(value is not None, "a window value result needs its own argument")
        assert value is not None
        tag = value["realization"]["tag"]
        storage, domain = (
            value["realization"]["storage"],
            value["realization"]["domain"],
        )
        if self.family == "mysql" and tag == "Bool":
            # MySQL returns the value as an integer, as it returns a computed Bool.
            storage = {"kind": "my_signed_bool"}
        proof = None
        if tag == "Int":
            storage, domain, proof = self.window_integer(value, literal)
        # A navigation offset or a frame position may address no row at all, so
        # this result gains NULL over a non-null source column unless the
        # occurrence names its own default for that missing row. That of a
        # computed value is open here, and so is that of its result.
        result = {
            "tag": tag,
            "storage": storage,
            "nullable": missing
            or self.widest(item["realization"]["nullable"] for item in deciding),
            "domain": domain,
        }
        if proof is not None:
            result["proven_int_range"] = proof
            if value["realization"].get("varies"):
                result["varies"] = True
        return result

    def window_integer(self, value, literal):
        """One Int value-window result's width and interval, re-derived here.

        PostgreSQL's anycompatible lag/lead default joins the width through its
        own literal type (int4, int8 beyond signed32). MySQL's result is INT
        below ten display characters of a source column or earlier window result
        (6, 11, 20 by field class) or of a d-digit default literal (d + 1), and
        BIGINT from ten. The value of a computed Int stays a computed Int, whose
        type MySQL picks. Grouped results read materialized fields; literal
        carriers retain their checked SIGNED anchor (display 21). A non-null
        default widens the interval to its least enclosure, never further.
        """
        carrier = value["realization"]
        kind = carrier["storage"]["kind"]
        domain_low = int(carrier["domain"]["min"])
        domain_high = int(carrier["domain"]["max"])
        low, high = self.row_interval(carrier)
        number = None
        if literal is not None and literal != "NULL":
            _need(
                re.fullmatch(r"0|[1-9][0-9]*", literal) is not None
                and int(literal) <= I64_MAX,
                "an integer window default stays a signed64 literal",
            )
            number = int(literal)
            low, high = min(low, number), max(high, number)
            domain_low, domain_high = min(domain_low, number), max(domain_high, number)
        if self.family == "postgres":
            _need(kind in {"pg_int2", "pg_int4", "pg_int8"}, "PostgreSQL window width")
            bits = SIGNED_BITS[kind]
            if number is not None:
                bits = max(bits, 32 if number < 1 << 31 else 64)
            result = {16: "pg_int2", 32: "pg_int4", 64: "pg_int8"}[bits]
        else:
            origin, computed = value.get("origin"), False
            fields = {"my_smallint": 6, "my_int": 11, "my_bigint": 20}
            if origin is not None and origin["role"] in {
                "aggregate_result",
                "group_key",
            }:
                display = {**fields, "my_signed_int": 20}.get(kind)
            elif value.get("literal") is not None:
                # row_parse already checked the emitted SIGNED anchor, including
                # its literal/native parameter and every unary sign.
                display = 21 if kind == "my_signed_int" else None
            else:
                window = origin is not None and origin["role"] == "window_result"
                reviewed = origin is None or value["field"] is None and window
                display = (
                    {**fields, "my_signed_int": 20}.get(kind) if reviewed else None
                )
                # Neither a field, a group nor a literal: the read relation computes
                # it, or a window reads such a value.
                computed = value["field"] is None and (
                    not window or kind == "my_signed_int"
                )
                _need(computed or kind != "my_signed_int", "no field is computed")
            _need(display is not None, "a MySQL window value reads a reviewed carrier")
            assert display is not None
            if number is not None:
                display = max(display, len(str(number)) + 1)
            result = "my_int" if display < 10 else "my_bigint"
            if computed:
                result = "my_signed_int"
        bits = SIGNED_BITS[result]
        _need(
            -(1 << (bits - 1)) <= low and high <= (1 << (bits - 1)) - 1,
            "a window value interval stays inside its storage",
        )
        return (
            {"kind": result},
            {"kind": "int_range", "min": str(domain_low), "max": str(domain_high)},
            (low, high),
        )

    def window_origin(self, published, origin):
        """One window provenance, rebuilt from bytes with declared plan identities.

        The occurrence, its stage, its input BAG and its own result are all
        re-derived here. The plan identities it retains - one owning definition,
        one policy per occurrence, its arguments and its uses - are read under
        exact kinds and must stay unique and agree with the emitted arity, so no
        two occurrences can claim one policy, one argument or one use.
        """
        declared = published["correspondence"].get("window_origin") or published[
            "correspondence"
        ].get("window_transport")
        _need(type(declared) is dict, "a window output declares its origin")
        _keys(
            declared,
            (
                "role",
                "function",
                "selected",
                "window",
                "stage",
                "definition",
                "policy",
                "arguments",
                "uses",
                "inputs",
                "result",
            ),
        )
        definition = declared["definition"]
        _reference(definition)
        _need(definition["kind"] == "definition", "window definition kind")
        _need(
            definition == origin["definition"],
            "a window belongs to its decoded definition",
        )
        policy = declared["policy"]
        _reference(policy)
        _need(
            policy == self.ref("window_policy", origin["window"]["position"]),
            "window policy belongs to its occurrence",
        )
        key = encoded(origin["window"]).decode()
        arity, components = self.row_window_shape[key]
        inputs = cast(list[Any], declared["inputs"])
        kept = origin["inputs"]
        _need(
            type(inputs) is list
            and max(kept, default=-1) < len(inputs)
            and all(inputs[place] == port for place, port in kept.items())
            and (self.columns_left_out or len(kept) == len(inputs)),
            "a window reads its whole established row shape",
        )
        for item in inputs:
            _reference(item)
            _need(item["kind"] == "stage_port", "window input port kind")
        _need(
            encoded(origin["result"]) not in {encoded(item) for item in inputs},
            "a window result is never its own input",
        )
        arguments = cast(list[Any], declared["arguments"])
        uses = cast(list[Any], declared["uses"])
        _need(
            type(arguments) is list
            and len(arguments) == arity
            and self.window_parts(arguments, self.row_window_arguments[key]),
            "window argument denominator",
        )
        _need(
            type(uses) is list
            and len(uses) == components
            and self.window_parts(uses, self.row_window_uses[key]),
            "window use denominator",
        )
        for item in arguments:
            _reference(item)
            _need(item["kind"] == "window_argument", "window argument kind")
        for item in uses:
            _reference(item)
            _need(item["kind"] == "window_use", "window use kind")
        return {
            "definition": definition,
            "policy": policy,
            "arguments": arguments,
            "uses": uses,
            **origin,
            "inputs": inputs,
        }

    def window_parts(self, declared, counted):
        """Whether these are the parts of a window, after those of windows left out."""
        gap = declared[0]["position"] - counted[0]["position"] if counted else 0
        return declared == [
            self.ref(item["kind"], item["position"] + gap) for item in counted
        ] and (gap == 0 or gap > 0 and self.windows_left_out)
