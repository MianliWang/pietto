"""The fixed decoder's aggregate family: aggregate values and their realizations."""

from __future__ import annotations

import re

from _pietto_sql_emission import (
    _need,
    AGGREGATE_SPELLINGS,
    COUNT_MAX,
    COUNT_STORAGE,
    encoded,
    FLOAT_STORAGE,
    MYSQL_SPREAD_FUNCTIONS,
    SPREAD_FUNCTIONS,
    TARGET_CHECKED_BINARY64,
)
from _pietto_sql_emission_document import _reference
from _pietto_sql_emission_state import _State

MYSQL_INT_STORAGE = [
    {"kind": kind} for kind in ("my_bigint", "my_int", "my_smallint", "my_signed_int")
]


class _Aggregates(_State):
    def totals(self, subject):
        """Whether an aggregate or a window writes its Float sum or avg in full."""
        return any(
            interval["role"] in {"total_zero", "total_guard_open"}
            and interval["subject"] == subject
            for interval, _ in self.lexical[self.cursor :]
        )

    def total_calls(self, subject, opening, argument, rest):
        """What reads one call of a total, and what its first call holds: `argument` and `rest`
        read that and what follows, up to its end. Each later call repeats both."""
        held = []

        def fragment(read):
            at, ranges = self.cursor, len(self.expected_ranges)
            value = read()
            return value, self.lexical[at : self.cursor], self.expected_ranges[ranges:]

        def call(spelling, half=False):
            self.take("syntax", opening, spelling, subject)
            if not held:
                held.extend([fragment(argument), fragment(rest)])
                return
            self.repeated_tokens(*held[0][1:])
            if half:
                self.take("syntax", "total_guard_half", " * 0.5e0", subject)
            self.repeated_tokens(*held[1][1:])

        return held, call

    def decimal_total_parse(self, subject, opening, argument, rest):
        """A MySQL Decimal total that may not fit its type: MySQL's CAST gives the nearest
        number that fits, and JSON_VALUE raises."""
        self.take("syntax", "decimal_guard_open", "JSON_VALUE(CAST(", subject)
        self.take("syntax", opening, "SUM(", subject)
        held = argument(), rest()
        _, close = self.take("syntax", "decimal_guard_close", subject=subject)
        digits = re.fullmatch(
            r" AS JSON\), _utf8mb4'\$' RETURNING (DECIMAL\([1-9][0-9]*,(0|[1-9][0-9]*)\))"
            r" ERROR ON ERROR\)",
            close,
        )
        assert digits is not None, "Decimal total cast"
        return *held, digits[1]

    def total_parse(self, subject, opening, argument, rest):
        """A Float sum or avg, its SQL restated here, by `total_calls`."""
        held, call = self.total_calls(subject, opening, argument, rest)

        def syntax(role, text):
            self.take("syntax", role, text, subject)

        if self.family == "mysql":
            syntax("total_guard_open", "CASE WHEN ABS(")
            call("SUM(")
            syntax("total_guard_small", ") < 1e300 THEN ")
            call("SUM(")
            syntax("total_guard_else", " + 0e0 ELSE ")
            call("SUM(", half=True)
            syntax("total_guard_close", " * 2e0 END")
            mean = self.peek() == "mean_divide"
        else:
            mean = self.peek() == "mean_open"
            if mean:
                syntax("mean_open", "(")
            call("SUM(")
            syntax("total_zero", " + 0.0")
            if mean:
                syntax("mean_close", ")")
        if mean:
            syntax("mean_divide", " / ")
            call("COUNT(")
        return "avg" if mean else "sum", held[0][0], held[1][0]

    def float_failures(self, function):
        """The evidence of each way a Float total can fail its statement: PostgreSQL's `/`
        fails too when a mean that is not zero rounds to zero."""
        evidence = [{"overflow": TARGET_CHECKED_BINARY64}]
        if self.family == "postgres" and function == "avg":
            evidence.append({"underflow": "target_checked_binary64_underflow"})
        return evidence

    def decimal_failures(self, argument):
        """The evidence of a Decimal total whose type may hold less than its values."""
        if argument["domain"]["precision"] < 20:
            return None
        return [{"overflow": "target_checked_decimal_overflow"}]

    def zero_parse(self, role, subject, read):
        """What `read` gives, a sum under the COALESCE that gives 0 where it adds nothing up."""
        start = self.lexical[self.cursor][0]["start"]
        self.take("syntax", f"{role}_zero_open", "COALESCE(", subject)
        floating = self.totals(subject)
        node = read()
        mysql = self.family == "mysql"
        _need(mysql or floating, "the zero of a sum inside its cast")
        zero = (", 0e0)" if mysql else ", 0.0)") if floating else ", 0)"
        closed, _ = self.take("syntax", f"{role}_zero_close", zero, subject)
        kind = self.expected_ranges.pop()[0]
        self.expected_ranges.append((kind, subject, start, closed["end"]))
        return {**node, "or_zero": True}

    def aggregate_parse(self, block):
        """One aggregate occurrence, whose sum can give 0 where it adds nothing up."""
        subject = self.lexical[self.cursor][0]["subject"]
        roles = [item["role"] for item, _ in self.lexical[self.cursor :][:4]]
        if roles[0] != "aggregate_zero_open" or "aggregate_filter_open" in roles:
            return self.aggregate_calls_parse(block)
        return self.zero_parse(
            "aggregate", subject, lambda: self.aggregate_calls_parse(block)
        )

    def aggregate_calls_parse(self, block):
        """The calls of one aggregate: exact spelling, DISTINCT role and argument."""
        start = self.lexical[self.cursor][0]["start"]
        subject = self.lexical[self.cursor][0]["subject"]
        _need(subject["kind"] == "aggregate", "aggregate occurrence kind")
        if self.totals(subject):
            function, argument, _ = self.total_parse(
                subject,
                "aggregate_open",
                lambda: self.row_parse(block),
                lambda: self.take("syntax", "aggregate_close", ")", subject),
            )
            end = self.lexical[self.cursor - 1][0]["end"]
            self.expected_ranges.append(("aggregate", subject, start, end))
            return {
                "aggregate": subject,
                "spelling": "SUM(",
                "total": True,
                "distinct": False,
                "argument": argument,
                "delimiter": None,
                "order_by": [],
                "result_cast": None,
                "argument_cast": None,
                "function": function,
                "extra_arguments": [],
            }
        if self.peek() in {"decimal_recipe_text", "aggregate_parts_open"}:
            text, argument, _ = self.mean_parse(
                subject,
                "aggregate_open",
                lambda: self.row_parse(block),
                lambda: self.take("syntax", "aggregate_close", ")", subject),
            )
            end = self.lexical[self.cursor - 1][0]["end"]
            self.expected_ranges.append(("aggregate", subject, start, end))
            return {
                "aggregate": subject,
                "spelling": "SUM(",
                "mean": text,
                "distinct": False,
                "argument": argument,
                "delimiter": None,
                "order_by": [],
                "result_cast": None,
                "argument_cast": None,
                "function": "avg",
                "extra_arguments": [],
            }
        if self.peek() == "decimal_guard_open":
            _need(self.family == "mysql", "Decimal total family")
            argument, _, result_cast = self.decimal_total_parse(
                subject,
                "aggregate_open",
                lambda: self.row_parse(block),
                lambda: self.take("syntax", "aggregate_close", ")", subject),
            )
            end = self.lexical[self.cursor - 1][0]["end"]
            self.expected_ranges.append(("aggregate", subject, start, end))
            return {
                "aggregate": subject,
                "spelling": "SUM(",
                "native_mysql_sum": True,
                "guarded": True,
                "distinct": False,
                "argument": argument,
                "delimiter": None,
                "order_by": [],
                "result_cast": result_cast,
                "argument_cast": None,
                "function": "sum",
                "extra_arguments": [],
            }
        if "aggregate_quantile" in (
            self.peek(),
            self.peek() == "aggregate_result_cast_open"
            and self.lexical[self.cursor + 1][0]["role"],
        ):
            return self.between(block, subject)
        # A test of a group is (COUNT(CASE ...) > 0) or = 0.
        tested = self.peek() == "aggregate_test_open"
        if tested:
            self.take("syntax", "aggregate_test_open", "(", subject)
        # A PostgreSQL conditional sum is COALESCE(CAST(SUM(CASE ...)), 0).
        zero = self.peek() == "aggregate_zero_open"
        if zero:
            self.take("syntax", "aggregate_zero_open", "COALESCE(", subject)
        root = self.peek() == "aggregate_root_open"
        if root:
            self.take("syntax", "aggregate_root_open", "SQRT(", subject)
        element = self.peek() == "aggregate_element_open"
        if element:
            self.take("syntax", "aggregate_element_open", "(", subject)
        result_cast = None
        if self.peek() == "aggregate_result_cast_open":
            self.take("syntax", "aggregate_result_cast_open", "CAST(", subject)
            result_cast = "pending"
        or_zero = result_cast is not None and self.peek() == "aggregate_zero_open"
        if or_zero:
            _need(self.family == "postgres", "the zero of a sum around its cast")
            self.take("syntax", "aggregate_zero_open", "COALESCE(", subject)
        # MySQL counts the NULL of an argument that it computes once: LEAST(COUNT(x),
        # COUNT(DISTINCT x)) is 0 there (`miscounted`). LEAST(COUNT(x), 1) stands where each
        # row has the same arguments.
        before = []
        least = self.peek() == "aggregate_least_open"
        if least:
            _need(self.family == "mysql", "a LEAST of counts")
            self.take("syntax", "aggregate_least_open", "LEAST(", subject)
            while (
                self.peek() == "aggregate_open"
                and self.lexical[self.cursor + 1][0]["role"] != "aggregate_distinct"
            ):
                self.take("syntax", "aggregate_open", "COUNT(", subject)
                at, ranges = self.cursor, len(self.expected_ranges)
                value = self.row_parse(block)
                before.append(
                    (
                        value,
                        self.lexical[at : self.cursor],
                        self.expected_ranges[ranges:],
                    )
                )
                self.take("syntax", "aggregate_least_separator", "), ", subject)
            if self.peek() == "aggregate_least_close":
                self.take("syntax", "aggregate_least_close", "1)", subject)
                argument, *extras = (value for value, _, _ in before)
                end = self.lexical[self.cursor - 1][0]["end"]
                self.expected_ranges.append(("aggregate", subject, start, end))
                return {
                    "aggregate": subject,
                    "spelling": "COUNT(",
                    "distinct": True,
                    "argument": argument,
                    "delimiter": None,
                    "order_by": [],
                    "result_cast": None,
                    "argument_cast": None,
                    "function": "count_distinct_tuple" if extras else "count_distinct",
                    "extra_arguments": extras,
                }

        texts: list[str] = []

        def distinct_argument():
            """An argument, whose tokens a COUNT before may have."""
            start, value = self.cursor, None
            if before:
                held, tokens, ranges = before[0]
                here = self.lexical[self.cursor : self.cursor + len(tokens)]
                if [text for _, text in here] == [text for _, text in tokens]:
                    del before[0]
                    self.repeated_tokens(tokens, ranges)
                    value = held
            if value is None:
                value = self.row_parse(block)
            texts.append("".join(text for _, text in self.lexical[start : self.cursor]))
            return value

        _, spelling = self.take("syntax", "aggregate_open", subject=subject)
        mysql_spread = (
            self.family == "mysql" and not root and spelling in MYSQL_SPREAD_FUNCTIONS
        )
        _need(spelling in AGGREGATE_SPELLINGS or mysql_spread, "aggregate spelling")
        if self.family == "mysql" and spelling == "SUM(" and result_cast is None:
            # S02: a SUM of an Int; S03: COALESCE(one of CASE WHEN test THEN x END, 0).
            _need(not (tested or root or element), "MySQL SUM shape")
            test = None
            if zero:
                self.take("syntax", "aggregate_filter_open", "CASE WHEN ", subject)
                # A test literal stays a literal under BIND_SAFE (MC G7), an
                # aggregate argument's specialized position as in the product.
                held = self.specialized[0]
                self.specialized[0] = True
                test = self.row_parse(block)
                self.specialized[0] = held
                self.take("syntax", "aggregate_filter_then", " THEN ", subject)
            argument = self.row_parse(block)
            if zero:
                self.take("syntax", "aggregate_filter_close", " END", subject)
            _need(self.peek() == "aggregate_guard_close", "unguarded MySQL SUM")
            closed, _ = self.take("syntax", "aggregate_guard_close", ") DIV 1", subject)
            if zero:
                closed, _ = self.take("syntax", "aggregate_zero_close", ", 0)", subject)
            self.expected_ranges.append(("aggregate", subject, start, closed["end"]))
            return {
                "aggregate": subject,
                "spelling": "SUM(",
                "distinct": False,
                "argument": argument,
                "delimiter": test,
                "order_by": [],
                "result_cast": None,
                "argument_cast": None,
                "function": "filtered_sum" if zero else "sum",
                "extra_arguments": [],
            }
        # Only a PostgreSQL variance is CAST(VAR_SAMP(x) AS float8) or
        # VAR_POP, and only a deviation is under SQRT; a MySQL one is uncast.
        spread = self.family == "postgres" and (spelling, root) in SPREAD_FUNCTIONS
        _need(
            (not root or spread)
            and (not spread or result_cast is not None)
            and (not mysql_spread or result_cast is None),
            "variance square root",
        )
        if spread:
            result_cast = "pg_catalog.float8"
        distinct, argument, delimiter, order_by = False, None, None, []
        argument_cast, extra_arguments = None, []
        function = (
            MYSQL_SPREAD_FUNCTIONS[spelling]
            if mysql_spread
            else SPREAD_FUNCTIONS.get((spelling, root), AGGREGATE_SPELLINGS[spelling])
        )
        _need(element is (spelling == "ARRAY_AGG("), "ARRAY_AGG element")
        if element:
            # (ARRAY_AGG(x ORDER BY k ...))[1]; `last` writes each authored
            # direction and place of None reversed, the direction under its own role.
            _need(self.family == "postgres", "ARRAY_AGG family")
            argument = self.row_parse(block)
            self.take("syntax", "aggregate_order", " ORDER BY ", subject)
            roles = set()
            while True:
                value = self.row_parse(block)
                role = self.peek()
                _need(
                    role
                    in {
                        "aggregate_order_direction",
                        "aggregate_order_reversed_direction",
                    },
                    "ARRAY_AGG direction",
                )
                order_by.append(self.order_key(lambda: value, role, subject))
                roles.add(role)
                if self.peek() != "aggregate_order_separator":
                    break
                self.take("syntax", "aggregate_order_separator", ", ", subject)
            _need(len(roles) == 1, "one direction role per ARRAY_AGG")
            if roles == {"aggregate_order_reversed_direction"}:
                function = "last"
        elif self.peek() == "aggregate_filter_open":
            # COUNT(CASE WHEN test THEN 1 END), or SUM(CASE WHEN test THEN
            # CAST(x AS pg_catalog.int8) END) under its checked CAST: the test
            # of a sum in the delimiter slot.
            counted = spelling == "COUNT("
            _need(
                (self.family == "postgres" or self.family == "mysql" and counted)
                and spelling in {"COUNT(", "SUM("}
                and zero is not counted
                and (result_cast is None) is counted,
                "conditional aggregate shape",
            )
            _need(not tested or counted and not zero, "group test shape")
            self.take("syntax", "aggregate_filter_open", "CASE WHEN ", subject)
            test = self.row_parse(block)
            self.take("syntax", "aggregate_filter_then", " THEN ", subject)
            if tested and self.peek() == "aggregate_filter_else":
                self.take("syntax", "aggregate_filter_else", "NULL ELSE 1", subject)
                argument, function = test, "group_all"
            elif counted:
                self.take("syntax", "aggregate_filter_one", "1", subject)
                argument = test
                function = "group_any" if tested else "filtered_count"
            else:
                self.take("syntax", "aggregate_argument_cast_open", "CAST(", subject)
                argument = self.row_parse(block)
                self.take(
                    "syntax",
                    "aggregate_argument_cast_close",
                    " AS pg_catalog.int8)",
                    subject,
                )
                argument_cast, delimiter = "pg_catalog.int8", test
                function = "filtered_sum"
            self.take("syntax", "aggregate_filter_close", " END", subject)
        elif spelling == "PERCENTILE_CONT(":
            # PERCENTILE_CONT(fraction) WITHIN GROUP (ORDER BY CAST(x AS float8)).
            _need(self.family == "postgres", "PERCENTILE_CONT family")
            if self.peek() == "aggregate_fraction":
                self.take("syntax", "aggregate_fraction", "0.5", subject)
                function = "median"
            else:
                # An aggregate argument literal stays a literal under
                # BIND_SAFE, a specialized position as in the product.
                held = self.specialized[0]
                self.specialized[0] = True
                delimiter = self.row_parse(block)
                self.specialized[0] = held
            self.take(
                "syntax", "aggregate_within", ") WITHIN GROUP (ORDER BY ", subject
            )
            self.take("syntax", "aggregate_argument_cast_open", "CAST(", subject)
            argument = self.row_parse(block)
            _, token = self.take(
                "syntax", "aggregate_argument_cast_close", subject=subject
            )
            _need(token == " AS pg_catalog.float8)", "PERCENTILE_CONT order cast")
            argument_cast = "pg_catalog.float8"
        elif self.peek() == "aggregate_row_count":
            self.take("syntax", "aggregate_row_count", "*", subject)
            _need(spelling == "COUNT(", "only a row count has no argument")
        else:
            if self.peek() == "aggregate_distinct":
                self.take("syntax", "aggregate_distinct", "DISTINCT ", subject)
                distinct = True
                _need(spelling == "COUNT(", "only count_distinct spells DISTINCT")
            if self.peek() == "aggregate_tuple_open":
                # PostgreSQL COUNT(DISTINCT CASE WHEN a IS NOT NULL AND b IS NOT
                # NULL THEN ROW(a, b) END): each field read twice, in order.
                _need(
                    self.family == "postgres" and distinct, "count_distinct_tuple form"
                )
                self.take("syntax", "aggregate_tuple_open", "CASE WHEN ", subject)
                members = [self.row_parse(block)]
                while self.peek() == "aggregate_tuple_and":
                    self.take(
                        "syntax", "aggregate_tuple_and", " IS NOT NULL AND ", subject
                    )
                    members.append(self.row_parse(block))
                self.take(
                    "syntax", "aggregate_tuple_then", " IS NOT NULL THEN ROW(", subject
                )
                for position, member in enumerate(members):
                    if position:
                        self.take("syntax", "aggregate_separator", ", ", subject)
                    again = self.row_parse(block, repeated=True)
                    _need(
                        member["kind"] == again["kind"] == "reference"
                        and member["expression"] == again["expression"],
                        "count_distinct_tuple field read again",
                    )
                self.take("syntax", "aggregate_tuple_close", ") END", subject)
                _need(len(members) > 1, "count_distinct_tuple fields")
                function = "count_distinct_tuple"
                argument, *extra_arguments = members
            elif spelling == "string_agg(":
                _need(self.family == "postgres", "string_agg family")
                argument = self.row_parse(block)
                self.take("syntax", "aggregate_separator", ", ", subject)
                delimiter = self.row_parse(block)
                self.take("syntax", "aggregate_order", " ORDER BY ", subject)
                while True:
                    order_by.append(
                        self.order_key(
                            lambda: self.row_parse(block),
                            "aggregate_order_direction",
                            subject,
                        )
                    )
                    if self.peek() != "aggregate_order_separator":
                        break
                    self.take("syntax", "aggregate_order_separator", ", ", subject)
            elif self.peek() == "aggregate_evaluate_open":
                # PL.82: a MySQL COUNT(CASE WHEN TRUE THEN x END) of a Float
                # `+`, `-`, `*` or sign, which MySQL computes on every row.
                _need(
                    self.family == "mysql" and spelling == "COUNT(" and not distinct,
                    "counted operation form",
                )
                self.take(
                    "syntax", "aggregate_evaluate_open", "CASE WHEN TRUE THEN ", subject
                )
                # An aggregate argument literal stays a literal under
                # BIND_SAFE, a specialized position as in the product.
                held = self.specialized[0]
                self.specialized[0] = True
                argument = self.row_parse(block)
                self.specialized[0] = held
                _need(argument["kind"] in {"arithmetic", "sign"}, "counted operation")
                self.take("syntax", "aggregate_evaluate_close", " END", subject)
            else:
                has_argument_cast = self.peek() == "aggregate_argument_cast_open"
                if has_argument_cast:
                    self.take(
                        "syntax", "aggregate_argument_cast_open", "CAST(", subject
                    )
                # MySQL reads the rows for this aggregate, not an index.
                coalesced = self.peek() == "aggregate_argument_coalesce_open"
                if coalesced:
                    _need(
                        self.family == "mysql"
                        and (distinct or spelling in {"MIN(", "MAX("}),
                        "aggregate argument coalesce",
                    )
                    self.take(
                        "syntax",
                        "aggregate_argument_coalesce_open",
                        "COALESCE(",
                        subject,
                    )
                argument = distinct_argument()
                if coalesced:
                    self.take(
                        "syntax", "aggregate_argument_coalesce_close", ")", subject
                    )
                if (
                    self.family == "mysql"
                    and distinct
                    and self.peek() == "aggregate_separator"
                ):
                    _need(not has_argument_cast, "native distinct field")
                    function = "count_distinct_tuple"
                    while self.peek() == "aggregate_separator":
                        self.take("syntax", "aggregate_separator", ", ", subject)
                        extra_arguments.append(distinct_argument())
                if (
                    not has_argument_cast
                    and self.peek() == "aggregate_argument_cast_close"
                ):
                    _need(False, "aggregate argument cast close")
                if has_argument_cast:
                    _, token = self.take(
                        "syntax", "aggregate_argument_cast_close", subject=subject
                    )
                    _need(
                        token.startswith(" AS ") and token.endswith(")"),
                        "aggregate argument cast",
                    )
                    argument_cast = token[4:-1]
        closed, _ = self.take("syntax", "aggregate_close", ")", subject)
        if or_zero:
            self.take("syntax", "aggregate_zero_close", ", 0)", subject)
        if result_cast is not None:
            _need(
                self.family == "postgres"
                and spelling in {"SUM(", "VAR_SAMP(", "VAR_POP("}
                or self.family == "mysql"
                and spelling in {"MIN(", "MAX(", "SUM("},
                "sum result cast",
            )
            closed, token = self.take(
                "syntax", "aggregate_result_cast_close", subject=subject
            )
            _need(token.startswith(" AS ") and token.endswith(")"), "sum result cast")
            actual_cast = token[4:-1]
            _need(
                result_cast == "pending" or actual_cast == result_cast,
                "sum result cast",
            )
            result_cast = actual_cast
        if root:
            closed, _ = self.take("syntax", "aggregate_root_close", ")", subject)
        _need(not zero or function == "filtered_sum", "conditional sum zero")
        if zero:
            closed, _ = self.take("syntax", "aggregate_zero_close", ", 0)", subject)
        _need(tested is (function in {"group_any", "group_all"}), "group test")
        if tested:
            closed, _ = self.take(
                "syntax",
                "aggregate_test_close",
                " > 0)" if function == "group_any" else " = 0)",
                subject,
            )
        if element:
            closed, _ = self.take("syntax", "aggregate_element_close", ")[1]", subject)
        _need(not before, "a COUNT before of an argument")
        if least:
            self.take("syntax", "aggregate_least_close", ")", subject)
        one_zero = self.one_zero(subject)
        end = self.lexical[self.cursor - 1][0]["end"]
        self.expected_ranges.append(("aggregate", subject, start, end))
        return {
            "one_zero": one_zero,
            "or_zero": or_zero,
            "aggregate": subject,
            "spelling": spelling,
            "native_mysql_sum": self.family == "mysql" and spelling == "SUM(",
            "distinct": distinct,
            "argument": argument,
            "delimiter": delimiter,
            "order_by": order_by,
            "result_cast": result_cast,
            "argument_cast": argument_cast if argument is not None else None,
            "function": function
            if function == "count_distinct_tuple"
            else "count_distinct"
            if distinct
            else function,
            "extra_arguments": extra_arguments,
            "texts": texts,
        }

    def between(self, block, subject):
        """PostgreSQL's quantile of a Decimal or a Float: the two values around the position
        ``q * (count - 1)`` and what is between them, a Decimal in the CAST of its digits."""
        _need(self.family == "postgres", "quantile family")
        start = self.lexical[self.cursor][0]["start"]
        exact = self.peek() == "aggregate_result_cast_open"
        if exact:
            self.take("syntax", "aggregate_result_cast_open", "CAST(", subject)
        place = "([q] * (COUNT([x]) - 1))"

        def at(end):
            return (
                "(ARRAY_AGG(+[x] ORDER BY +[x]) FILTER (WHERE [x] IS NOT NULL))"
                f"[CAST({end}({place}) AS pg_catalog.int4) + 1]"
            )

        low, high = at("floor"), at("ceil")
        part = f"({place} - floor({place}))"
        # Where the fraction is 0 or 1, each position is one of a value.
        whole = exact and self.lexical[self.cursor][1] == "(ARRAY_AGG(+"
        text = (
            low
            if whole
            else f"({low} + ({high} - {low}) * {part})"
            if exact
            else f"(GREATEST({low}, LEAST({high}, {low} * (1 - {part}) + {high} * {part}))"
            " + 0e0)"
        )
        values, fractions = [], []
        median, closed = False, {}

        first = {}

        def read(piece, reads):
            """A text of an operand: a later one reads the first one's expressions and literals again."""
            expressions, sites = first.get(piece, (set(), set()))
            self.seen_expressions -= expressions
            for site in sites:
                del self.seen_sites[site]
            unseen, unsited = set(self.seen_expressions), set(self.seen_sites)
            reads.append(self.row_parse(block, repeated=bool(reads)))
            first[piece] = (
                self.seen_expressions - unseen,
                set(self.seen_sites) - unsited,
            )

        for piece in re.split(r"(\[[qx]\])", text):
            if piece == "[x]":
                read(piece, values)
            elif piece == "[q]" and self.peek() == "aggregate_fraction":
                median = True
                half = "0.5" if exact else "CAST('0.5' AS pg_catalog.float8)"
                self.take("syntax", "aggregate_fraction", half, subject)
            elif piece == "[q]":
                # An aggregate argument literal stays a literal under BIND_SAFE.
                held = self.specialized[0]
                self.specialized[0] = True
                read(piece, fractions)
                self.specialized[0] = held
            else:
                closed, _ = self.take("syntax", "aggregate_quantile", piece, subject)
        cast = None
        if exact:
            closed, cast = self.take(
                "syntax", "aggregate_result_cast_close", subject=subject
            )
            cast = cast.removeprefix(" AS ").removesuffix(")")
        # Each later text of an operand is a duplicate of its first.
        texts = [
            {
                repr(item).replace("'duplicate': True", "'duplicate': False")
                for item in group
            }
            for group in (values, fractions)
        ]
        _need(
            [len(group) for group in texts] == [1, 0 if median else 1],
            "quantile operands",
        )
        if exact and not median:
            digits = fractions[0]["value"]["digits"]
            _need(whole == (digits["scale"] == 0), "whole quantile fraction")
        self.expected_ranges.append(("aggregate", subject, start, closed["end"]))
        return {
            "aggregate": subject,
            "spelling": "ARRAY_AGG(",
            "native_mysql_sum": False,
            "distinct": False,
            "argument": values[0],
            "delimiter": None if median else fractions[0],
            "order_by": [],
            "result_cast": cast,
            "argument_cast": None,
            "function": "median" if median else "quantile",
            "extra_arguments": [],
        }

    def aggregate_realization(
        self,
        function,
        argument,
        argument_cast,
        delimiter=None,
        order_by=(),
        result_cast=None,
        grouped=True,
        mean=None,
        guarded=False,
        or_zero=False,
        never=False,
    ):
        """This result's own domain: a count is not its argument's value range. `grouped`: each
        group, or each frame of a window, has a row; `never`: the argument is never None."""
        _need(
            or_zero is (function == "sum" and not (grouped and never)),
            "a sum that can find nothing to add is 0 there",
        )
        floating = argument is not None and argument["tag"] == "Float"
        decimal_sum = argument is not None and argument["tag"] == "Decimal"
        # MySQL returns a MIN or MAX of a SMALLINT or INT over a view or a
        # merged stage as BIGINT and emission cannot tell a view from a table,
        # so every such extreme is cast to SIGNED (PL.67, PL.73).
        widened = (
            self.family == "mysql"
            and function in {"min", "max"}
            and argument is not None
            and argument["tag"] == "Int"
            and argument["storage"] in ({"kind": "my_smallint"}, {"kind": "my_int"})
        )
        _need(
            (result_cast is not None)
            is (
                function in set(SPREAD_FUNCTIONS.values())
                and self.family == "postgres"
                or function in {"sum", "filtered_sum"}
                and not floating
                and (self.family == "postgres" or function == "sum" and decimal_sum)
                or function in {"median", "quantile"}
                and decimal_sum
                or widened
            )
            and (not widened or result_cast == "SIGNED"),
            "sum result cast",
        )
        if mean is not None:
            _need(argument_cast is None and argument is not None, "average argument")
            return self.average(argument, mean)
        if function in {"group_any", "group_all"}:
            # A count of a Bool test compared with 0: a computed Bool, never NULL.
            _need(
                argument is not None
                and argument["tag"] == "Bool"
                and argument_cast is None
                and delimiter is None
                and not order_by,
                "group test arguments",
            )
            return self.row_bool(False)
        if function in {"filtered_count", "filtered_sum"}:
            # Never NULL: a count bounded by the count premise, a sum by its
            # checked bigint CAST, 0 when no row's test is True.
            counted = function == "filtered_count"
            test = argument if counted else delimiter
            # S03: a MySQL conditional sum is a guarded SUM of an Int, uncast.
            guarded = self.family == "mysql" and not counted
            _need(
                (self.family == "postgres" or counted or guarded)
                and argument is not None
                and test is not None
                and test["tag"] == "Bool"
                and (counted or argument["tag"] == "Int")
                and (not guarded or argument["storage"] in MYSQL_INT_STORAGE)
                and argument_cast == (None if counted or guarded else "pg_catalog.int8")
                and not order_by,
                "conditional aggregate arguments",
            )
            low = 0 if counted else -(1 << 63)
            return {
                "tag": "Int",
                "storage": {
                    "kind": "my_signed_int" if guarded else COUNT_STORAGE[self.family]
                },
                "nullable": False,
                "domain": {
                    "kind": "int_range",
                    "min": str(low),
                    "max": str((1 << 63) - 1),
                },
                "proven_int_range": (low, (1 << 63) - 1),
            }
        if function in {"sum", "avg"} and floating:
            # A total of a finite binary64 argument, uncast.
            assert argument is not None
            storage = {"kind": FLOAT_STORAGE[self.family]}
            _need(
                argument_cast is None
                and argument["storage"] == storage
                and argument["domain"]
                == {"kind": "finite_float", "format": "binary64"},
                "float sum or avg casts",
            )
            return {
                "tag": "Float",
                "storage": storage,
                "nullable": function != "sum",
                "domain": {"kind": "finite_float", "format": "binary64"},
            }
        if function in set(SPREAD_FUNCTIONS.values()):
            # The variance or deviation of an Int or a finite binary64 Float,
            # NULL below two values (sample) or for none (population); on
            # MySQL of an uncast, finite DOUBLE.
            _need(
                argument is not None
                and argument_cast is None
                and (
                    self.family == "postgres"
                    and argument["tag"] in {"Int", "Float"}
                    and result_cast == "pg_catalog.float8"
                    or self.family == "mysql"
                    and argument["tag"] == "Float"
                    and argument["storage"] == {"kind": "my_double"}
                    and argument["domain"]
                    == {"kind": "finite_float", "format": "binary64"}
                    and result_cast is None
                ),
                "stddev casts",
            )
            return {
                "tag": "Float",
                "storage": {
                    "kind": "pg_float8" if self.family == "postgres" else "my_double"
                },
                "nullable": True,
                "domain": {"kind": "finite_float", "format": "binary64"},
            }
        if function == "sum" and self.family == "mysql" and not decimal_sum:
            # S02, S03: the guarded SUM of an Int, whose BIGINT arithmetic
            # raises 1690 outside signed 64 bits.
            assert argument is not None
            _need(
                argument["tag"] == "Int"
                and argument["storage"] in MYSQL_INT_STORAGE
                and argument_cast is None
                and result_cast is None,
                "guarded SUM argument",
            )
            return {
                "tag": "Int",
                "storage": {"kind": "my_signed_int"},
                "nullable": False,
                "domain": {
                    "kind": "int_range",
                    "min": str(-(1 << 63)),
                    "max": str((1 << 63) - 1),
                },
                "proven_int_range": (-(1 << 63), (1 << 63) - 1),
            }
        if function == "sum":
            # Q1: an exact PostgreSQL sum narrowed to bigint by a checked CAST.
            if decimal_sum:
                assert argument is not None
                storage, domain = argument["storage"], argument["domain"]
                precision, scale = storage.get("precision"), storage.get("scale")
                mysql = self.family == "mysql"
                kind = "my_decimal" if mysql else "pg_numeric"
                _need(
                    argument_cast is None
                    and storage
                    == {"kind": kind, "precision": precision, "scale": scale}
                    and domain
                    == {"kind": "decimal", "precision": precision, "scale": scale}
                    and type(precision) is int
                    and type(scale) is int
                    and 0 <= scale <= precision
                    and (not mysql or scale <= 30)
                    and 1 <= precision <= (46 if mysql else 65),
                    "SUM Decimal argument",
                )
                # 19 digits more than the values, but no more than 38 or theirs.
                digits = min(precision + 19, max(38, precision))
                _need(
                    result_cast
                    == (
                        f"DECIMAL({digits},{scale})"
                        if mysql
                        else f"pg_catalog.numeric({digits}, {scale})"
                    )
                    and guarded == (mysql and digits < precision + 19),
                    "SUM Decimal cast",
                )
                return {
                    "tag": "Decimal",
                    "storage": {
                        "kind": kind,
                        "precision": digits,
                        "scale": scale,
                    },
                    "nullable": False,
                    "domain": {
                        "kind": "decimal",
                        "precision": digits,
                        "scale": scale,
                    },
                }
            _need(
                self.family == "postgres"
                and argument is not None
                and argument["tag"] == "Int"
                and argument_cast == result_cast == "pg_catalog.int8",
                "SUM bigint casts",
            )
            return {
                "tag": "Int",
                "storage": {"kind": "pg_int8"},
                "nullable": False,
                "domain": {
                    "kind": "int_range",
                    "min": str(-(1 << 63)),
                    "max": str((1 << 63) - 1),
                },
                "proven_int_range": (-(1 << 63), (1 << 63) - 1),
            }
        if function in {"count", "count_distinct", "count_distinct_tuple"}:
            _need(argument_cast is None, "count has no aggregate argument cast")
            return {
                "tag": "Int",
                "storage": {"kind": COUNT_STORAGE[self.family]},
                "nullable": False,
                "domain": {"kind": "int_range", "min": "0", "max": str(COUNT_MAX)},
                "proven_int_range": (0, COUNT_MAX),
            }
        _need(argument is not None, "an aggregate value needs its own argument")
        assert argument is not None
        if function in {"first", "last"}:
            # One row's value as it is, NULL where it is or for an empty input;
            # each key orders like a relation ORDER BY key.
            _need(
                self.family == "postgres"
                and argument_cast is None
                and delimiter is None
                and bool(order_by)
                and all(
                    value["tag"]
                    in {"Int", "Bool", "Text", "Decimal", "Timestamp"}
                    | {"Date", "Float", "UUID"}
                    for value in order_by
                ),
                "ARRAY_AGG arguments",
            )
            return {
                key: value
                for key, value in argument.items()
                if key in {"tag", "storage", "domain", "proven_int_range"}
            } | {"nullable": argument["nullable"] is not False or not grouped}
        if function in {"median", "quantile"}:
            # The interpolated percentile of float8 images of an Int, or between
            # two values of a Decimal or a Float, NULL for no value.
            if decimal_sum:
                return self.exact_quantile(argument, delimiter, result_cast)
            _need(
                self.family == "postgres"
                and argument["tag"] in {"Int", "Float"}
                and argument_cast
                == ("pg_catalog.float8" if argument["tag"] == "Int" else None)
                and (delimiter is None) is (function == "median")
                and (delimiter is None or delimiter["tag"] == "Float")
                and not order_by,
                "PERCENTILE_CONT arguments",
            )
            return {
                "tag": "Float",
                "storage": {"kind": "pg_float8"},
                "nullable": True,
                "domain": {"kind": "finite_float", "format": "binary64"},
            }
        if function == "string_agg":
            _need(
                self.family == "postgres"
                and argument_cast is None
                and delimiter is not None
                and argument["tag"] == delimiter["tag"] == "Text"
                and bool(order_by),
                "string_agg arguments",
            )
            return {
                "tag": "Text",
                "storage": {"kind": "pg_text"},
                "nullable": True,
                "domain": {
                    "kind": "text",
                    "max_characters": None,
                    "encoding": "UTF8",
                    "collation": "C",
                    "padding": "NO PAD",
                },
            }
        if function == "avg":
            _need(argument["tag"] == "Int", "AVG accepts the reviewed Int carrier")
            _need(
                argument_cast
                == ("pg_catalog.float8" if self.family == "postgres" else "DOUBLE"),
                "AVG input cast",
            )
            return {
                "tag": "Float",
                "storage": {
                    "kind": "pg_float8" if self.family == "postgres" else "my_double"
                },
                "nullable": True,
                "domain": {"kind": "finite_float", "format": "binary64"},
            }
        _need(argument_cast is None, "non-AVG aggregate argument cast")
        # An empty or all-null input has no extreme value, so the result is
        # nullable even over a non-null source column.
        result = {
            "tag": argument["tag"],
            "storage": {"kind": "my_signed_int"} if widened else argument["storage"],
            "nullable": True,
            "domain": argument["domain"],
        }
        if argument["tag"] == "Int" and "proven_int_range" in argument:
            result["proven_int_range"] = argument["proven_int_range"]
            if argument.get("varies"):
                result["varies"] = True
        return result

    def exact_quantile(self, argument, delimiter, cast):
        """A Decimal with the decimal places of the fraction more, one for a median."""
        precision, scale = (argument["domain"][key] for key in ("precision", "scale"))
        _need(
            argument["storage"]
            == {"kind": "pg_numeric", "precision": precision, "scale": scale}
            and (delimiter is None or delimiter["tag"] == "Decimal"),
            "Decimal quantile arguments",
        )
        places = 1 if delimiter is None else delimiter["domain"]["scale"]
        digits = {
            "precision": min(precision + places, max(38, precision)),
            "scale": scale + places,
        }
        _need(
            cast == "pg_catalog.numeric({precision}, {scale})".format(**digits),
            "Decimal quantile cast",
        )
        return {
            "tag": "Decimal",
            "storage": {"kind": "pg_numeric", **digits},
            "nullable": True,
            "domain": {"kind": "decimal", **digits},
            "checked_decimal": digits["precision"] < precision + places,
        }

    def aggregate_origin(self, published, origin):
        """One aggregate provenance, rebuilt from bytes with one declared owner.

        Everything but the aggregation's own reference is re-derived here; that
        one reference is read under an exact kind and must stay the single owner
        of this decoded stage, so a GLOBAL body cannot claim a second one.
        """
        declared = published["correspondence"].get("aggregate_origin") or published[
            "correspondence"
        ].get("aggregate_transport")
        _need(type(declared) is dict, "an aggregate output declares its origin")
        owner = declared.get("aggregation")
        _reference(owner)
        _need(owner["kind"] == "aggregation", "aggregation reference kind")
        key = encoded(origin["stage"]).decode()
        _need(
            self.row_aggregations.setdefault(key, owner) == owner,
            "one decoded aggregation stage has one owner",
        )
        inputs = origin["inputs"]
        if self.columns_left_out and not origin["arguments"]:
            # A count of rows reads the whole row, whose unread columns are left out.
            whole = declared["inputs"]
            _need(type(whole) is list, "aggregate inputs")
            for item in whole:
                _reference(item)
            _need(
                [item for item in whole if item in inputs] == inputs,
                "a count of rows reads the whole row",
            )
            inputs = whole
        return {"aggregation": owner, **origin, "inputs": inputs}
