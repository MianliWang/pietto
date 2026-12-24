"""The fixed decoder's aggregate family: aggregate values and their realizations."""

from __future__ import annotations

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
from _pietto_sql_emission_document import _reference, MYSQL_SUM_GUARD
from _pietto_sql_emission_state import _State


class _Aggregates(_State):
    def totals(self, subject):
        """Whether an aggregate or a window writes its Float sum or avg in full."""
        return any(
            interval["role"] in {"total_zero", "total_guard_open"}
            and interval["subject"] == subject
            for interval, _ in self.lexical[self.cursor :]
        )

    def total_parse(self, subject, opening, argument, rest):
        """A Float sum or avg, its SQL restated here. `argument` and `rest` read what its first
        call holds and what follows, up to its end; each later call repeats both."""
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

    def aggregate_parse(self, block):
        """One aggregate occurrence: exact spelling, DISTINCT role and argument."""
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
        if self.peek() == "aggregate_guard_open":
            # S02: a MySQL SUM of an Int under its overflow guard, which reads
            # the argument three times.
            _need(self.family == "mysql", "guarded SUM family")
            self.take("syntax", *MYSQL_SUM_GUARD[0], subject)
            arg_start, range_start = self.cursor, len(self.expected_ranges)
            argument = self.row_parse(block)
            tokens = self.lexical[arg_start : self.cursor]
            ranges = self.expected_ranges[range_start:]
            for role, text in MYSQL_SUM_GUARD[1:-1]:
                self.take("syntax", role, text, subject)
                self.repeated_tokens(tokens, ranges)
            closed, _ = self.take("syntax", *MYSQL_SUM_GUARD[-1], subject)
            self.expected_ranges.append(("aggregate", subject, start, closed["end"]))
            return {
                "aggregate": subject,
                "spelling": "SUM(",
                "distinct": False,
                "argument": argument,
                "delimiter": None,
                "order_by": [],
                "result_cast": None,
                "argument_cast": None,
                "function": "sum",
                "extra_arguments": [],
            }
        if (
            self.family == "mysql"
            and self.peek() == "aggregate_zero_open"
            and self.cursor + 1 < len(self.lexical)
            and self.lexical[self.cursor + 1][0]["role"] == "aggregate_guard_open"
        ):
            # S03: COALESCE(the guarded SUM of CASE WHEN test THEN x END, 0),
            # which reads the test and the argument three times each.
            self.take("syntax", "aggregate_zero_open", "COALESCE(", subject)
            tests, arguments = [], []
            unseen, unsited = set(self.seen_expressions), set(self.seen_sites)
            for role, text in MYSQL_SUM_GUARD[:-1]:
                self.take("syntax", role, text, subject)
                self.take("syntax", "aggregate_filter_open", "CASE WHEN ", subject)
                # The test's expressions and literal sites are seen again at
                # each later read.
                self.seen_expressions.intersection_update(unseen)
                for site in set(self.seen_sites) - unsited:
                    del self.seen_sites[site]
                # A test literal stays a literal under BIND_SAFE (MC G7), an
                # aggregate argument's specialized position as in the product.
                held = self.specialized[0]
                self.specialized[0] = True
                tests.append(self.row_parse(block, repeated=bool(tests)))
                self.specialized[0] = held
                self.take("syntax", "aggregate_filter_then", " THEN ", subject)
                arguments.append(self.row_parse(block, repeated=bool(arguments)))
                self.take("syntax", "aggregate_filter_close", " END", subject)
            self.take("syntax", *MYSQL_SUM_GUARD[-1], subject)
            closed, _ = self.take("syntax", "aggregate_zero_close", ", 0)", subject)
            _need(
                all(
                    len({encoded(dict(item, duplicate=None)) for item in group}) == 1
                    for group in (tests, arguments)
                ),
                "guarded conditional sum operands",
            )
            self.expected_ranges.append(("aggregate", subject, start, closed["end"]))
            return {
                "aggregate": subject,
                "spelling": "SUM(",
                "distinct": False,
                "argument": arguments[0],
                "delimiter": tests[0],
                "order_by": [],
                "result_cast": None,
                "argument_cast": None,
                "function": "filtered_sum",
                "extra_arguments": [],
            }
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
        _, spelling = self.take("syntax", "aggregate_open", subject=subject)
        mysql_spread = (
            self.family == "mysql" and not root and spelling in MYSQL_SPREAD_FUNCTIONS
        )
        _need(spelling in AGGREGATE_SPELLINGS or mysql_spread, "aggregate spelling")
        # The only bare MySQL SUM is the direct, global Decimal aggregate.
        _need(
            self.family == "postgres" or spelling != "SUM(" or self.mysql_global_cell,
            "unguarded MySQL SUM",
        )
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
            # direction reversed, under its own role.
            _need(self.family == "postgres", "ARRAY_AGG family")
            argument = self.row_parse(block)
            self.take("syntax", "aggregate_order", " ORDER BY ", subject)
            roles = set()
            while True:
                value = self.row_parse(block)
                role, direction = (
                    self.peek(),
                    self.take("syntax", self.peek(), subject=subject)[1],
                )
                _need(
                    role
                    in {
                        "aggregate_order_direction",
                        "aggregate_order_reversed_direction",
                    }
                    and direction in {" ASC", " DESC"},
                    "ARRAY_AGG direction",
                )
                roles.add(role)
                reversed_ = role == "aggregate_order_reversed_direction"
                order_by.append((value, (direction == " DESC") is not reversed_))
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
                    value = self.row_parse(block)
                    _, direction = self.take(
                        "syntax", "aggregate_order_direction", subject=subject
                    )
                    _need(direction in {" ASC", " DESC"}, "string_agg direction")
                    order_by.append((value, direction == " DESC"))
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
                argument = self.row_parse(block)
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
                        extra_arguments.append(self.row_parse(block))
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
        if result_cast is not None:
            _need(
                self.family == "postgres"
                and spelling in {"SUM(", "VAR_SAMP(", "VAR_POP("}
                or self.family == "mysql"
                and spelling in {"MIN(", "MAX("},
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
        self.expected_ranges.append(("aggregate", subject, start, closed["end"]))
        return {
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
    ):
        """This result's own domain: a count is not its argument's value range."""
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
                and self.family == "postgres"
                or widened
            )
            and (not widened or result_cast == "SIGNED"),
            "sum result cast",
        )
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
            # S03: a MySQL conditional sum is a guarded SUM of a BIGINT or
            # (MC G7) an INT, uncast.
            guarded = self.family == "mysql" and not counted
            _need(
                (self.family == "postgres" or counted or guarded)
                and argument is not None
                and test is not None
                and test["tag"] == "Bool"
                and (counted or argument["tag"] == "Int")
                and (
                    not guarded
                    or argument["storage"]
                    in ({"kind": "my_bigint"}, {"kind": "my_int"})
                )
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
            # A total of a finite binary64 argument, uncast, NULL for an empty
            # input.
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
                "nullable": True,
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
            # S02, S03: the guarded SUM, the only MySQL SUM aggregate_parse
            # takes, over a BIGINT or INT (a source field, MC G1, a count or
            # a guarded SUM), whose BIGINT arithmetic raises 1690 outside
            # signed 64 bits, NULL for an empty input.
            assert argument is not None
            _need(
                argument["tag"] == "Int"
                and argument["storage"]
                in (
                    {"kind": "my_bigint"},
                    {"kind": "my_int"},
                    {"kind": "my_signed_int"},
                )
                and argument_cast is None
                and result_cast is None,
                "guarded SUM argument",
            )
            return {
                "tag": "Int",
                "storage": {"kind": "my_signed_int"},
                "nullable": True,
                "domain": {
                    "kind": "int_range",
                    "min": str(-(1 << 63)),
                    "max": str((1 << 63) - 1),
                },
                "proven_int_range": (-(1 << 63), (1 << 63) - 1),
            }
        if function == "sum":
            # Q1: an exact PostgreSQL sum narrowed to bigint by a checked CAST,
            # NULL for an empty input.
            if decimal_sum:
                assert argument is not None
                storage, domain = argument["storage"], argument["domain"]
                precision, scale = storage.get("precision"), storage.get("scale")
                mysql = self.family == "mysql"
                kind = "my_decimal" if mysql else "pg_numeric"
                if mysql:
                    # The public contract shows the carrier. The key declaration
                    # itself is checked on compilation and replay.
                    _need(
                        any(
                            field["representation"]["nullable"] is False
                            and field["representation"]["storage"]["kind"]
                            in {"my_bigint", "my_int", "my_smallint"}
                            for source in self.contract["sources"]
                            for field in source["fields"]
                        ),
                        "MySQL Decimal SUM key carrier",
                    )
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
                    and 1 <= precision <= (43 if mysql else 46)
                    and (
                        self.mysql_global_cell and not grouped and result_cast is None
                        if mysql
                        else result_cast
                        == f"pg_catalog.numeric({precision + 19}, {scale})"
                    ),
                    "SUM Decimal cast",
                )
                return {
                    "tag": "Decimal",
                    "storage": {
                        "kind": kind,
                        "precision": precision + (22 if mysql else 19),
                        "scale": scale,
                    },
                    "nullable": True,
                    "domain": {
                        "kind": "decimal",
                        "precision": precision + (22 if mysql else 19),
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
                "nullable": True,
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
                    for value, _ in order_by
                ),
                "ARRAY_AGG arguments",
            )
            return {
                key: value
                for key, value in argument.items()
                if key in {"tag", "storage", "domain", "proven_int_range"}
            } | {"nullable": argument["nullable"] is not False or not grouped}
        if function in {"median", "quantile"}:
            # The interpolated percentile of float8 images of an Int, NULL for
            # no value; a `quantile` fraction is a Float constant.
            _need(
                self.family == "postgres"
                and argument["tag"] == "Int"
                and argument_cast == "pg_catalog.float8"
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
        return result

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
        return {"aggregation": owner, **origin}
