"""The fixed decoder's window family."""

from __future__ import annotations

import re
from typing import Any, cast

from _pietto_sql_emission import (
    _need,
    COUNT_MAX,
    COUNT_STORAGE,
    encoded,
    I64_MAX,
    SIGNED_BITS,
    WINDOW_DISTRIBUTION_FUNCTIONS,
    WINDOW_FRAME_UNITS,
    WINDOW_NUMERIC_AGGREGATES,
    WINDOW_RANK_FUNCTIONS,
    WINDOW_SPELLINGS,
)
from _pietto_sql_emission_document import _keys, _reference
from _pietto_sql_emission_state import _State


FRAME_GUARDS = {
    "ROW_NUMBER()": ("before", " > 1 THEN "),
    "LEAD(1)": ("after", " = 1 THEN "),
}


class _Windows(_State):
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
                _, alias = self.take("identifier", "window_order_scope")
                self.take("syntax", "window_order_qualifier", ".", subject)
                token, name = self.take("identifier", "window_order_column")
                _, direction = self.take(
                    "syntax", "window_order_direction", subject=subject
                )
                _need(direction in {" ASC", " DESC"}, "window order direction")
                orders.append(
                    {
                        "alias": alias,
                        "name": name,
                        "terminal": token["subject"],
                        "direction": direction.strip().lower(),
                    }
                )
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

    def window_calls_parse(self, subject):
        """The calls of one window occurrence."""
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
        cast = self.peek() == "window_result_cast_open"
        if cast:
            self.take("syntax", "window_result_cast_open", "CAST(", subject)
        _, spelling = self.take("syntax", "window_open", subject=subject)
        _need(spelling in WINDOW_SPELLINGS, "window spelling")
        function = WINDOW_SPELLINGS[spelling]
        arguments, coalesced = self.window_arguments_parse(subject)
        specification = self.window_over_parse(subject)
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
        return {
            "spelling": spelling,
            "result_cast": result_cast,
            "arguments": arguments,
            "coalesced": coalesced,
            "specification": specification,
        }

    def window_arguments_parse(self, subject):
        """The arguments of one window call, and whether one is under COALESCE."""
        arguments = []
        coalesced = False
        while self.peek() not in {"window_close", None}:
            if self.peek() == "window_argument_separator":
                self.take("syntax", "window_argument_separator", ", ", subject)
            if self.peek() == "window_argument_coalesce_open":
                self.take(
                    "syntax", "window_argument_coalesce_open", "COALESCE(", subject
                )
                coalesced = True
            if self.peek() == "window_argument_scope":
                _, alias = self.take("identifier", "window_argument_scope")
                self.take("syntax", "window_argument_qualifier", ".", subject)
                token, name = self.take("identifier", "window_argument_column")
                arguments.append({"kind": "port", "alias": alias, "name": name})
                if coalesced:
                    self.take("syntax", "window_argument_coalesce_close", ")", subject)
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
        return specification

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
            definitions.append({"symbol": symbol, "specification": specification})
            if self.peek() != "window_clause_separator":
                break
            self.take("syntax", "window_clause_separator", ", ", stage["subject"])
        _need(
            [item["symbol"] for item in definitions]
            == [f"w{index}" for index in range(len(definitions))],
            "generated window symbols",
        )
        return definitions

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
        arity, components, width = self.row_window_shape[key]
        inputs = cast(list[Any], declared["inputs"])
        _need(
            type(inputs) is list
            and len(inputs) == width
            and inputs == origin["inputs"],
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
            and arguments == self.row_window_arguments[key],
            "window argument denominator",
        )
        _need(
            type(uses) is list
            and len(uses) == components
            and uses == self.row_window_uses[key],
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
            "inputs": inputs,
            **origin,
        }
