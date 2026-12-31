"""The fixed decoder's scalar family: values, operators, conditions, calls, literals and reads inside values."""

from __future__ import annotations

import math
import re
from datetime import datetime
from decimal import Decimal
from typing import Any

from _pietto_sql_emission import (
    _need,
    encoded,
    FINITE_FLOAT,
    HIDDEN_COMPARISONS,
    FLOAT_FAILURES,
    I64_MAX,
    I64_MIN,
    TARGET_CHECKED,
)
from _pietto_sql_emission_document import (
    _field_compatibility,
    _keys,
    _ordinal,
    _text_token,
    MYSQL_FLOAT_GUARDS,
    MYSQL_ZERO_DIVISOR,
)
from _pietto_sql_emission_fractions import HALF_AWAY, can_be_none
from _pietto_sql_emission_parameters import _fixed_payload, _fixed_physical
from _pietto_sql_emission_state import _State
from _pietto_sql_mysql_plans import stores_tests

CIVIL_CLOSES = {
    "postgres": {
        " AS pg_catalog.date)": "Date",
        " AS pg_catalog.timestamp)": "Timestamp",
        " AS pg_catalog.uuid)": "UUID",
    },
    "mysql": {" AS DATE)": "Date", " AS DATETIME(6))": "Timestamp", ", 0)": "UUID"},
}


def civil_text(tag, text):
    """Whether `text` is the one spelling of a Date or a Timestamp literal, or one of a
    UUID, whose letters have any case."""
    if tag == "UUID":
        return (
            re.fullmatch(
                "-".join(f"[0-9A-Fa-f]{{{n}}}" for n in (8, 4, 4, 4, 12)), text
            )
            is not None
        )
    pattern = r"\d{4}-\d\d-\d\d" + (
        r" ([01]\d|2[0-3]):\d\d:\d\d(\.\d{1,6})?" if tag == "Timestamp" else ""
    )
    if re.fullmatch(pattern, text, re.ASCII) is None or text < "1000":
        return False
    try:
        value = datetime.fromisoformat(text)
    except ValueError:
        return False
    # A MySQL DATETIME(6) of the last half second would round out of range.
    return value <= datetime(9999, 12, 31, 23, 59, 59, 499999)


# The rounding modes of a Decimal `round`.
ROUNDINGS = {
    HALF_AWAY,
    "half_even",
    "toward_zero",
    "away_from_zero",
    "floor",
    "ceiling",
}

# A MySQL Int negation of anything but a literal: `-x` of a constant below zero is a DECIMAL.
_ZERO_MINUS = "(CAST(0 AS SIGNED) - "
# The largest bound of a computed text; a larger one stops here.
_WIDEST = 2**127 - 1


# The collations of PostgreSQL that sort Text by its code points.
CODE_POINT_COLLATIONS = {"C", "POSIX", "ucs_basic", "pg_c_utf8"}


def _digits(digits):
    """The (precision,scale) that the type of an exact literal has in SQL."""
    return "" if digits is None else f"({digits['precision']},{digits['scale']})"


def _decimal_cast(expression, value):
    return {
        "kind": "cast",
        "expression": expression,
        "operator": "to_decimal",
        "operands": [value],
    }


def _fixed(parsed):
    """Whether one parsed value reads no column and no parameter."""
    values = parsed.get("operands")
    return parsed["kind"] == "constant" or bool(values) and all(map(_fixed, values))


def _cast_digits(cast):
    """The (precision, scale) that one CAST to a Decimal type names."""
    found = re.fullmatch(
        r" AS (?:JSON\), _utf8mb4'\$' RETURNING )?(?:pg_catalog\.numeric|DECIMAL)"
        r"\((\d+), ?(\d+)\)(?: ERROR ON ERROR)?\)",
        cast,
        re.ASCII,
    )
    _need(found is not None, "Decimal cast spelling")
    assert found is not None
    return int(found[1]), int(found[2])


def _unguarded(node):
    """A read operand without the guards of its own operations."""
    if type(node) is dict:
        return {
            k: _unguarded(v) for k, v in node.items() if k not in {"guarded", "decimal"}
        }
    return [_unguarded(item) for item in node] if type(node) is list else node


def _holds(node, test):
    """Whether a parsed value or one of its operands passes `test`."""
    return test(node) or any(_holds(item, test) for item in node.get("operands", ()))


def _reads_slot(node):
    """Whether a parsed constant is a `?`, which the server binds."""
    return node["kind"] == "constant" and node["value"].get("slot") is not None


def null_result(node, nulls, *, mysql_tag=None):
    """Whether the known NULL operands make this expression NULL."""
    kind = node["kind"]
    if kind in {"sign", "arithmetic", "comparison", "not", "cast"}:
        null = any(nulls)
    elif kind == "logical":
        null = all(nulls)
    elif kind == "between":
        null = nulls[0]
    elif kind == "membership":
        null = node.get("constant") is None and nulls[0]
    elif kind == "conditional":
        # MySQL takes one of a Date or a Timestamp for a value that is never NULL.
        plain = {"Int", "Float", "Decimal", "Text", "Bool"}
        null = (mysql_tag is None or mysql_tag in plain) and nulls[0] and nulls[2]
    elif kind == "scalar_call" and node["name"] == "nullif":
        null = nulls[0]
    else:
        null = (
            kind == "scalar_call"
            and node["name"] not in {"coalesce", "same_value", "now"}
            and any(nulls)
        )
    return null


def _null_tests(node):
    """The parts of an operand without a `?` that are all present exactly where it is:
    itself, or the operands of its signs and arithmetic."""
    if not _holds(node, _reads_slot):
        return [node]
    if node["kind"] in {"sign", "arithmetic"}:
        return [test for item in node["operands"] for test in _null_tests(item)]
    _need(node["kind"] == "constant", "a `?` that hides a NULL")
    return []


def _unchecked_divisor(node, operator):
    """Whether a parsed divisor is a literal in the SQL that needs no guard: not 0,
    nor, for `DIV`, 1."""
    return (
        node["kind"] == "constant"
        and not _reads_slot(node)
        and type(node["value"]["value"]) is int
        and node["value"]["value"] not in ({0, 1} if operator == " DIV " else {0})
    )


# The letters whose pair is longer in UTF-8, each before its pair: MySQL's functions cut a
# text there, so its SQL replaces them first. A text without them is copied (CAST), because
# the functions write over the text that they read.
MYSQL_CASE_PAIRS = {
    "lower": "ȺⱥȾⱦ",
    "upper": "ȿⱾɀⱿɐⱯɑⱭɒⱰɜꞫɡꞬɥꞍɦꞪɪꞮɫⱢɬꞭɱⱮɽⱤʇꞱʝꞲʞꞰ",
}
MYSQL_CASE_OPENINGS = {
    "LOWER(REPLACE(REPLACE(": "lower",
    "UPPER(" + "REPLACE(" * 17: "upper",
    "CASE WHEN CHAR_LENGTH(UPPER(": "upper",
    "IF(CHAR_LENGTH(UPPER(": "upper",
    "LOWER(CAST(": "lower",
    "UPPER(CAST(": "upper",
}
MYSQL_CASE_COPIED = " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin)"


def _read_once(node):
    """A read operand without its repetition marks and its operations' guards."""
    if type(node) is dict:
        marks = {"duplicate", "guarded"}
        return {k: _read_once(v) for k, v in node.items() if k not in marks}
    return [_read_once(item) for item in node] if type(node) is list else node


# What COALESCE writes for a NULL key of a `same_value` that PostgreSQL joins by `=`.
NULL_STAND_INS = {
    **dict.fromkeys(("Int", "Float", "Decimal", "Duration"), "0"),
    "Bool": "FALSE",
    **dict.fromkeys(("Text", "Bytes"), "''"),
    **dict.fromkeys(("Date", "Timestamp"), "'1970-01-01'"),
    "UUID": "'00000000-0000-0000-0000-000000000000'",
}


def reads_column(node):
    """Whether a value is one column, below any unary plus, which MySQL leaves out."""
    while node["kind"] == "sign" and node["operator"] == "+":
        node = node["operands"][0]
    return node["kind"] in {"reference", "capture"}


RELATION_READS = {"exists", "scalar", "relation_membership"}


def _whole(value):
    """The number of a literal that the SQL writes, where an Int and a Float both hold it."""
    number = value["value"]
    written = value.get("slot", 0) is None and value["tag"] in {"Int", "Float"}
    return number if written and abs(number) <= 2**53 else "value"


class _Scalars(_State):
    def expression_ref(self, positional, allow_seen=False):
        """The expression a token declares.

        The projection grammar numbers expressions in exactly rendering order, so
        it predicts the next position and the token must confirm it. A stage body
        renders its values in stage order, which is not that counter, so there the
        token declares its own expression and the walk records which ones it saw.
        """
        _need(self.cursor < len(self.lexical))
        subject = self.lexical[self.cursor][0]["subject"]
        if positional:
            _need(subject == self.ref("expression", self.expression_count))
            return subject
        _need(subject["kind"] == "expression" and _ordinal(subject["position"]))
        _need(
            allow_seen
            or self.having_context[0] is not None
            or self.captured_let[0] is not None
            or subject["position"] not in self.seen_expressions
        )
        return subject

    def sign_of(self, opening, tag, literal=False):
        """The operator of a sign whose opening is the one its operand calls for."""
        zero_minus = self.family == "mysql" and tag == "Int" and not literal
        _need(opening in {"(+", _ZERO_MINUS if zero_minus else "(-"}, "sign opening")
        return "+" if opening == "(+" else "-"

    def scalar(self, projection, positional=True, repeated=False):
        signs, requirements = [], []
        start_ref = None
        while self.peek() == "unary_open":
            original = self.expression_ref(positional, repeated)
            interval, text = self.take("syntax", "unary_open", subject=original)
            _need(text in {"(+", "(-", _ZERO_MINUS})
            sign = "-" if text == _ZERO_MINUS else text[1]
            _need(self.unary_evidence[original["position"]]["operator"] == sign)
            signs.append((original, text, interval["start"]))
            self.scalar_ids.add(original["position"])
            self.seen_expressions.add(original["position"])
            start_ref = start_ref or original
            self.expression_count += positional
        original = self.expression_ref(positional, repeated)
        opened, opening = self.take("syntax", "anchor_open", subject=original)
        _need(opening in {"CAST(", "UUID_TO_BIN("}, "anchor opening")
        self.scalar_ids.add(original["position"])
        self.seen_expressions.add(original["position"])
        start_ref = start_ref or original
        self.expression_count += positional
        _need(self.cursor < len(self.lexical))
        interval, token = self.lexical[self.cursor]
        cursor_kind, tag = interval["kind"], interval["role"]
        _need(tag in {"Bool", "Int", "Float", "Text", "Decimal"})
        _need(interval["subject"]["kind"] == "literal_site")
        site = interval["subject"]
        _need(
            self.source_within(original, projection)
            and self.cause(site) == self.cause(original)
        )
        if site["position"] in self.seen_sites:
            _need(
                (
                    repeated
                    or self.having_context[0] is not None
                    or self.captured_let[0] is not None
                )
                and self.seen_sites[site["position"]] == original
            )
        else:
            self.seen_sites[site["position"]] = original
        self.take(cursor_kind, tag, token, site)
        physical, digits = _fixed_physical(self.family, tag), None
        if cursor_kind == "parameter":
            _need(self.bound and self.used < len(self.uses))
            use = self.uses[self.used]
            _keys(use, ("use", "slot", "server_index", "physical_type", "range"))
            _keys(use["range"], ("start", "end"))
            _need(type(use["use"]) is int and use["use"] == self.used)
            _need(_ordinal(use["slot"]) and use["slot"] < len(self.fixed))
            _need(type(use["server_index"]) is int and use["server_index"] > 0)
            _need(use["physical_type"] == physical)
            _need(use["range"] == {"start": interval["start"], "end": interval["end"]})
            _need(all(type(use["range"][k]) is int for k in ("start", "end")))
            value = self.fixed[use["slot"]]
            _need(value["site"] == site and value["tag"] == tag)
            _need(
                token
                == (
                    "$" + str(use["server_index"]) if self.family == "postgres" else "?"
                )
            )
            slot = use["slot"]
            if tag == "Decimal":
                payload, digits = Decimal(value["value"]), value["parameters"]
            else:
                payload = _fixed_payload(tag, value["value"])
            self.used_slots.add(slot)
            self.used += 1
        else:
            # Which literals of a bind-safe query stay in the text, the source says: one that is
            # read twice, or that a `let` or a computed number gives, has no slot. The plan's
            # verifier judges it; here HAVING's canonical copies are noted.
            _need(cursor_kind == "literal")
            if self.bound and not (
                self.specialized[0] or self.call_argument_depth[0] or tag == "Decimal"
            ):
                self.shared_having_literal(site, projection)
            slot = None
            evidence = self.literal_evidence[original["position"]]
            _need(evidence["tag"] == tag)
            if evidence["value"] is None:
                _need(token == "NULL" and not signs and not opened)
                requirements.append(("literal", original, tag))
                self.scalar_nodes += not repeated
                return {
                    "tag": tag,
                    "value": None,
                    "expression": start_ref,
                    "leaf": original,
                    "site": site,
                    "slot": slot,
                    "requirements": requirements,
                    "duplicate": repeated,
                }
            if tag == "Bool":
                _need(token in {"TRUE", "FALSE"})
                payload = token == "TRUE"
            elif tag in {"Int", "Decimal"}:
                payload = _fixed_payload(tag, token)
            elif tag == "Float":
                if self.family == "postgres":
                    _need(token.startswith("'") and token.endswith("'"))
                    spelling = token[1:-1]
                else:
                    _need("e" in token)
                    spelling = token[:-2] if token.endswith("e0") else token
                payload = float(spelling)
                _need(math.isfinite(payload) and repr(payload) == spelling)
            else:
                payload = _text_token(token, self.family)
            expected = _fixed_payload(tag, evidence["value"])
            _need(type(payload) is type(expected))
            if isinstance(payload, float):
                _need(type(expected) is float)
                assert isinstance(expected, float)
                _need(payload.hex() == expected.hex())
            else:
                _need(payload == expected)
            if tag == "Decimal":
                whole, _, places = token.partition(".")
                digits = {
                    "precision": len(whole.lstrip("0") + places),
                    "scale": len(places),
                }
                payload = Decimal(token)
        if tag == "Text":
            _need(type(payload) is str)
            assert isinstance(payload, str)
            _need(self.family != "postgres" or "\0" not in payload)
        # A Decimal slot that a test reads holds any number that both targets do.
        compared = slot is not None and digits == {"precision": 65, "scale": 30}
        close = (
            " AS "
            + {
                "pg_bool": "pg_catalog.bool",
                "pg_int8": "pg_catalog.int8",
                "pg_numeric": f"pg_catalog.numeric{_digits(None if compared else digits)}",
                "pg_float8": "pg_catalog.float8",
                "pg_text": "pg_catalog.text",
                "my_signed_bool": "SIGNED",
                "my_signed_int": "SIGNED",
                "my_decimal": f"DECIMAL{_digits(digits)}",
                "my_double": "DOUBLE",
                "my_utf8mb4_text": "CHAR CHARACTER SET utf8mb4",
            }[physical]
            + ")"
        )
        plain = tag == "Text" and self.lexical[self.cursor][1] == close
        if tag == "Text" and not plain:
            close += (
                ' COLLATE "C"'
                if self.family == "postgres"
                else " COLLATE utf8mb4_0900_bin"
            )
        # A Text literal that a test compares as the Date, Timestamp or UUID it spells
        # is cast to that type; `row_resolve` admits it only there.
        ahead = self.lexical[self.cursor][1] if self.cursor < len(self.lexical) else ""
        civil = CIVIL_CLOSES[self.family].get(ahead) if tag == "Text" else None
        if civil is not None:
            _need(not signs and civil_text(civil, payload), "civil literal spelling")
            close = ahead
        # MySQL reads the text of a UUID by a call.
        called = self.family == "mysql" and civil == "UUID"
        _need((opening == "UUID_TO_BIN(") is called, "anchor opening")
        closed, _ = self.take("syntax", "anchor_close", close, original)
        self.expected_ranges.append(
            ("anchor", original, opened["start"], closed["end"])
        )
        for index, (sign_ref, opening, start) in enumerate(reversed(signs)):
            _need(tag in {"Int", "Decimal", "Float"})
            sign = self.sign_of(opening, tag, literal=index == 0)
            _need(type(payload) in {int, Decimal, float})
            assert isinstance(payload, (int, Decimal, float))
            _need(self.within(self.cause(original), self.cause(sign_ref)))
            if isinstance(payload, Decimal):
                payload = payload.copy_negate() if sign == "-" else payload
            else:
                payload = -payload if sign == "-" else +payload
            _need(
                -(1 << 63) <= payload < 1 << 63
                if tag == "Int"
                else math.isfinite(payload)
            )
            closed, _ = self.take("syntax", "unary_close", ")", sign_ref)
            self.expected_ranges.append(("unary", sign_ref, start, closed["end"]))
        requirements.extend(("unary", sign_ref, tag) for sign_ref, _, _ in signs)
        requirements.extend(
            (("type_anchor", original, tag), (cursor_kind, original, tag))
        )
        self.scalar_nodes += (3 + len(signs)) * (not repeated)
        return {
            "tag": tag,
            "civil": civil,
            "plain": plain,
            "digits": digits,
            "compared": compared,
            "value": payload,
            "expression": start_ref,
            "leaf": original,
            "site": site,
            "slot": slot,
            "requirements": requirements,
            "duplicate": repeated,
        }

    def source_type(self, field):
        # The same field law the field-only route applies, before deriving output.
        return _field_compatibility(field["representation"], self.family)

    def value_representation(self, value):
        tag, payload = value["tag"], value["value"]
        if tag == "Decimal":
            return {
                "storage": {
                    "kind": _fixed_physical(self.family, tag),
                    **value["digits"],
                },
                "nullable": False,
                "domain": {"kind": "decimal", **value["digits"]},
            }
        if tag == "Bool":
            domain = {"kind": "bool01"}
        elif tag == "Int":
            domain = {"kind": "int_range", "min": str(payload), "max": str(payload)}
        elif tag == "Float":
            domain = {"kind": "finite_float", "format": "binary64"}
        else:
            domain = {
                "kind": "text",
                "max_characters": len(payload),
                "encoding": "UTF8" if self.family == "postgres" else "utf8mb4",
                "collation": "C" if self.family == "postgres" else "utf8mb4_0900_bin",
                "padding": "NO PAD",
            }
        return {
            "storage": {"kind": _fixed_physical(self.family, tag)},
            "nullable": False,
            "domain": domain,
        }

    def civil_operands(self, node, operands):
        """A Text literal of a test beside a Date, a Timestamp or a UUID is cast to that
        type exactly when it spells a value of it; no other literal is."""
        texts = [
            item["value"]
            for item in operands
            if (item.get("value") or {}).get("tag") == "Text"
            and item["value"]["value"] is not None
        ]
        # An index lookup on a MySQL DATE rounds a DATETIME, so SQL casts a Date
        # that a test compares with a Timestamp.
        stamped = self.family == "mysql" and "Timestamp" in {o["tag"] for o in operands}
        for parsed, item in zip(node["operands"], operands, strict=True):
            _need(
                parsed.get("stamped", False) == (stamped and item["tag"] == "Date"),
                "Date beside a Timestamp",
            )
        test = node["kind"] in {"comparison", "between", "membership"} or (
            node["kind"] == "scalar_call" and node["name"] == "same_value"
        )
        beside = next(
            (
                item["tag"]
                for item in operands
                if item["tag"] in {"Date", "Timestamp", "UUID"}
                and not any(item.get("value") is text for text in texts)
            ),
            None,
        )
        for text in texts:
            wanted = test and beside is not None and civil_text(beside, text["value"])
            _need(text["civil"] == (beside if wanted else None), "civil literal type")

    def float_operands(self, node, operands):
        """A Decimal or an Int that a test compares with a Float, and an Int that
        arithmetic takes beside one, is cast to that Float exactly there."""
        test = node["kind"] in {"comparison", "between"} or (
            node["kind"] == "scalar_call" and node["name"] == "same_value"
        )
        exact = {"Decimal", "Int"} if test else set()
        if node["kind"] == "arithmetic":
            exact = {"Int"}
        mixed = "Float" in {item["tag"] for item in operands}
        if node["kind"] == "between":
            split = self.two_tests(node, operands)
            _need(node.get("split") == split, "a range of two tests")
            mixed = mixed and split is None
        for position, parsed in enumerate(node["operands"]):
            item = operands[position]
            floated = mixed and item["tag"] in exact
            _need(parsed.get("floated", False) == floated, "number beside a Float")
            if floated:
                self.decimal_digits(item)
                kept = {k: v for k, v in item.items() if k != "proven_int_range"}
                operands[position] = {**kept, **self.float_carrier()}

    def two_tests(self, node, operands):
        """Which of the two tests of a chain reads its exact value as a Float. None for one
        BETWEEN: no bound is exact beside a Float, or Floats keep the two exact numbers apart,
        which need at most 15 digits together, or one has 15 and the other is whole."""

        def digits(item):
            slot = (item.get("value") or {}).get("slot") is not None
            return (
                (19, 0) if item["tag"] == "Int" and slot else self.decimal_digits(item)
            )

        value, *bounds = operands
        floats = [item["tag"] == "Float" for item in bounds]
        exact = [
            digits(item)
            for item in operands
            if item["tag"] in {"Int", "Decimal"} and not item.get("null")
        ]
        rounded = False
        if len(exact) == 2:
            whole = max(precision - scale for precision, scale in exact)
            pairs = (exact, exact[::-1])
            rounded = whole + max(scale for _, scale in exact) > 15 and all(
                scale or other > 15 for (_, scale), (other, _) in pairs
            )

        # A whole number strictly inside ±2**53 cannot tie another whole
        # number. The range of one binding says nothing about the next.
        def narrow(item):
            proof = item.get("proven_int_range")
            return (
                item["tag"] == "Int"
                and proof is not None
                and not item.get("varies")
                and -(2**53) < proof[0] <= proof[1] < 2**53
            )

        whole_pair = all(scale == 0 for _, scale in exact)
        for bound, item in zip(node["operands"][1:], bounds, strict=True):
            signed = (
                self.family == "mysql"
                and rounded
                and bound["kind"] == "constant"
                and bool(item.get("null"))
                and not (whole_pair and any(map(narrow, operands)))
            )
            _need(bound.get("signed_null", False) == signed, "range NULL cast")
        return floats if rounded and value["tag"] != "Float" and any(floats) else None

    def float_carrier(self):
        kind = "pg_float8" if self.family == "postgres" else "my_double"
        return {
            "tag": "Float",
            "storage": {"kind": kind},
            "domain": {"kind": "finite_float", "format": "binary64"},
        }

    def civil_carrier(self, tag):
        if tag == "UUID":
            kind = "pg_uuid" if self.family == "postgres" else "my_uuid_bytes"
            domain = {"kind": "uuid", "encoding": "standard_bytes"}
            return {"storage": {"kind": kind}, "domain": domain}
        kind = {
            "postgres": {"Date": "pg_date", "Timestamp": "pg_timestamp"},
            "mysql": {"Date": "my_date", "Timestamp": "my_datetime"},
        }[self.family][tag]
        fraction = {"fractional_seconds": 6} if tag == "Timestamp" else {}
        return {"storage": {"kind": kind, **fraction}, "domain": {"kind": tag.lower()}}

    def row_node_premises(self, tag, operand_tags, kind):
        keys = {"operator_environment"}
        if tag == "Text" or "Text" in operand_tags:
            keys.add("client_encoding")
        if kind == "parameter":
            keys.add("parameter_protocol")
        return [i for i in self.statements if self.premises[i]["key"] in keys]

    def row_bool(self, nullable):
        return {
            "tag": "Bool",
            "storage": {
                "kind": "pg_bool" if self.family == "postgres" else "my_signed_bool"
            },
            "nullable": nullable,
            "domain": {"kind": "bool01"},
        }

    def row_interval(self, value):
        _need(
            value["tag"] == "Int"
            and type(value.get("proven_int_range")) is tuple
            and len(value["proven_int_range"]) == 2
            and all(type(bound) is int for bound in value["proven_int_range"])
            and value["proven_int_range"][0] <= value["proven_int_range"][1],
            "integer range proof",
        )
        return value["proven_int_range"]

    def mysql_signed_operand(self, value):
        kind = value["storage"].get("kind")
        if kind not in {"my_smallint", "my_int", "my_bigint", "my_signed_int"}:
            return False
        lo, hi = self.row_interval(value)
        half = 1 << (self.INT_BITS[kind] - 1)
        return (
            value["storage"] == {"kind": kind}
            and value["domain"].get("kind") == "int_range"
            and -half <= lo <= hi < half
        )

    def row_int(self, operands, low, high, nullable, widened=False, operation=False):
        if self.family == "mysql":
            _need(not widened, "MySQL computes no bigint widening")
            storage = {"kind": "my_signed_int"}
        else:
            widths = [self.INT_BITS.get(o["storage"]["kind"]) for o in operands]
            _need(all(w is not None for w in widths), "integer operand storage")
            narrow = max(w for w in widths if w is not None)
            if widened:
                # A narrow operation whose exact range leaves its own type is
                # computed in bigint; a redundant widening is not admitted.
                _need(
                    narrow < 64
                    and not (
                        -(1 << (narrow - 1)) <= low <= high <= (1 << (narrow - 1)) - 1
                    ),
                    "int8 widening",
                )
                narrow = 64
            storage = {"kind": {16: "pg_int2", 32: "pg_int4", 64: "pg_int8"}[narrow]}
        bits = self.INT_BITS[storage["kind"]]
        checked = False
        if (
            operation
            and (
                storage == {"kind": "pg_int8"}
                or storage == {"kind": "my_signed_int"}
                and all(self.mysql_signed_operand(o) for o in operands)
            )
            and not (I64_MIN <= low <= high <= I64_MAX)
            and low <= I64_MAX
            and high >= I64_MIN
        ):
            # Both servers' signed arithmetic refuses a value outside
            # signed 64 bits, so the result keeps the part of its exact range
            # inside them and publishes the target-checked evidence.
            low, high, checked = max(low, I64_MIN), min(high, I64_MAX), True
        _need(
            -(1 << (bits - 1)) <= low <= high <= (1 << (bits - 1)) - 1,
            "integer result outside its physical range",
        )
        result = {
            "tag": "Int",
            "storage": storage,
            "nullable": nullable,
            "domain": {"kind": "int_range", "min": str(low), "max": str(high)},
            "proven_int_range": (low, high),
        }
        if checked:
            result["checked"] = True
        return result

    def widened_operand(self, block, port_kind, original):
        """One first operand, widened to the target's signed integer type."""
        if self.peek() != "int8_widen_open":
            operand, cast = self.float_operand(
                original, lambda: self.row_parse(block, port_kind)
            )
            _need(
                cast is None or self.family == "mysql" and cast == " AS SIGNED)",
                "operand cast",
            )
            return operand, cast is not None
        opened, _ = self.take("syntax", "int8_widen_open", "CAST(", original)
        operand = self.row_parse(block, port_kind)
        suffix = " AS pg_catalog.int8)"
        closed, _ = self.take("syntax", "int8_widen_close", suffix, original)
        self.expected_ranges.append(
            ("int8_widen", original, opened["start"], closed["end"])
        )
        return operand, True

    def float_operand(self, original, operand):
        """One operand, and the close of its CAST but for that of a number to a Float,
        which marks the operand."""
        value, cast = self.equality_side(original, operand)
        floated = (
            " AS pg_catalog.float8)" if self.family == "postgres" else " AS DOUBLE)"
        )
        if cast == floated:
            return {**value, "floated": True}, None
        return value, cast

    def tested_operand(self, block, port_kind, original):
        """One operand of a test, and the close of its CAST but for that of a number to a
        Float and the DATETIME(6) of a MySQL Date, which mark the operand."""
        operand, cast = self.float_operand(
            original, lambda: self.coalesced_operand(block, port_kind, original)
        )
        if self.family == "mysql" and cast == " AS DATETIME(6))":
            return {**operand, "stamped": True}, None
        return operand, cast

    def equality_side(self, original, side):
        """One side of an equality, and the close of its CAST to the comparison's type."""
        if (
            self.peek() != "cast_open"
            or self.lexical[self.cursor][0]["subject"] != original
        ):
            return side(), None
        opened, _ = self.take("syntax", "cast_open", "CAST(", original)
        value = side()
        closed, cast = self.take("syntax", "cast_close", subject=original)
        self.expected_ranges.append(("cast", original, opened["start"], closed["end"]))
        return value, cast

    @staticmethod
    def one_size(whole, other):
        """Whether other whole digits of a MySQL DECIMAL fill as many bytes: four for nine
        digits, and one more for each two of the rest."""
        size = [digits // 9 * 4 + (digits % 9 + 1) // 2 for digits in (whole, other)]
        return whole != other and size[0] == size[1]

    def equality_casts(self, sides, casts, constants=()):
        """MySQL compares exact numbers in a hash join in DECIMAL(most digits, most places),
        whose largest value stands for a larger one, and rounds a Decimal to an integer key.
        So it reads the sides with fewer places in a type that holds all, or in 65 digits,
        whose largest value a narrower other side does not have. A lookup in an index of
        fewer whole digits in as many bytes does the same, so it reads that side in the
        type too. A constant needs none, but an index on an Int rounds one that has decimal
        places and drops the test, so an Int is read in a type that holds it too."""
        whole = any(
            item["tag"] == "Int" and not item.get("null") and at not in constants
            for at, item in enumerate(sides)
        )
        exact = [
            (at, *self.decimal_digits(item))
            for at, item in enumerate(sides)
            if not item.get("null")
            and item["tag"] in {"Decimal", "Int"}
            and (
                at not in constants
                or whole
                and item["tag"] == "Decimal"
                and self.decimal_digits(item)[1] > 0
            )
        ]
        expected: list[str | None] = [None] * len(casts)
        tags = [sides[at]["tag"] for at, *_ in exact]
        if self.family == "mysql" and len(exact) > 1 and "Decimal" in tags:
            most = max(scale for _, _, scale in exact)
            whole = max(precision - scale for _, precision, scale in exact)
            narrow = any(
                max(p, q) - max(r, s) < max(p - r, q - s)
                or "Int" not in (sides[at]["tag"], sides[other]["tag"])
                and self.one_size(p - r, q - s)
                for at, p, r in exact
                for other, q, s in exact
            )
            if narrow or (most > 0 and "Int" in tags):
                _need(
                    most <= 30
                    and (
                        whole + most <= 65 or (65, most) not in [x[1:] for x in exact]
                    ),
                    "Decimal equality digits",
                )
                held = min(whole + most, 65)
                for at, precision, scale in exact:
                    if at not in constants and (
                        scale < most
                        or sides[at]["tag"] == "Decimal"
                        and self.one_size(precision - scale, held - most)
                    ):
                        expected[at] = f" AS DECIMAL({held},{most}))"
        _need(casts == expected, "equality CAST")

    def decimal_parse(self, block, port_kind, original):
        """One Decimal operation under its conversion: a CAST, or the JSON_VALUE of
        MySQL, which fails where a value does not fit."""
        opened, _ = self.lexical[self.cursor]
        guarded = self.peek() == "decimal_guard_open"
        if guarded:
            self.take("syntax", "decimal_guard_open", "JSON_VALUE(CAST(", original)
        else:
            self.take("syntax", "decimal_cast_open", "CAST(", original)
        written, _ = self.lexical[self.cursor]
        if self.peek() == "decimal_recipe_text" and written["subject"] == original:
            node = self.recipe_parse(block, port_kind, original)
            read = written["start"], self.lexical[self.cursor - 1][0]["end"]
            self.expected_ranges.append(("decimal_recipe", original, *read))
        else:
            node, read = self.typed_parse(block, port_kind)
        if node.get("expression") != original:
            # A `Decimal(...)`, whose own range is that of its value.
            self.expected_ranges.append(("cast", original, *read))
            self.seen_expressions.add(original["position"])
            node = _decimal_cast(original, node)
        role = "decimal_guard_close" if guarded else "decimal_cast_close"
        closed, cast = self.take("syntax", role, subject=original)
        self.expected_ranges.append(
            ("decimal", original, opened["start"], closed["end"])
        )
        return {**node, "decimal_cast": (guarded, cast)}

    def first_rank(self, node, operands):
        """Whether MySQL's test is `rank <= 1` or `1 >= rank`, which `rank == 1` is too.

        A `=` stays where a JOIN reads the ranked relation by an index on both."""

        def first(rank, one):
            origin = (rank.get("read") or {}).get("origin") or {}
            literal = one.get("value") or one.get("literal") or {}
            return (
                origin.get("role") == "window_result"
                and origin["function"] in {"row_number", "rank", "dense_rank"}
                and one["tag"] == "Int"
                and literal.get("value") == 1
                and literal.get("slot") is None
            )

        left, right = operands
        if self.family != "mysql" or not (first(left, right) or first(right, left)):
            return False
        return node["operator"] == (" <= " if first(left, right) else " >= ")

    def coalesced_operand(self, block, port_kind, original):
        """A value, or the column of an equality in a COALESCE of its own
        (`misread_equalities`), or a column of one value (`single_side`), or one of a
        comparison that MySQL answers from no index (`hidden_key`)."""
        if self.peek() == "lookup_key_open":
            return self.hidden_key(original, lambda: self.row_parse(block, port_kind))
        role = (self.peek() or "").removesuffix("_open")
        if role not in {"equality_coalesce", "constant_coalesce"}:
            return self.row_parse(block, port_kind)
        opened, _ = self.take("syntax", f"{role}_open", "COALESCE(", original)
        operand = self.row_parse(block, port_kind)
        closed, _ = self.take("syntax", f"{role}_close", ")", original)
        self.expected_ranges.append((role, original, opened["start"], closed["end"]))
        if role == "constant_coalesce":
            return {**operand, "single": True}
        self.equality_coalesces += 1
        return operand

    def hidden_key(self, subject, read):
        """A key, which stands in a COALESCE where MySQL is to answer it from no index. That is
        the value of the key, so where it stands is a choice between two right texts, and
        nothing here says which is faster."""
        if self.peek() != "lookup_key_open":
            return read()
        _need(self.family == "mysql", "a hidden key")
        self.take("syntax", "lookup_key_open", "COALESCE(", subject)
        key = read()
        self.take("syntax", "lookup_key_close", ")", subject)
        return {**key, "hidden": True}

    def hidden_alike(self, values, operator=None):
        """A range can hide its left column, a correlated equality its outer Int."""
        columns = [
            value
            for value in values
            if value.get("kind", "reference") in {"reference", "capture"}
        ]
        _need(
            (
                len({column.get("hidden", False) for column in columns}) < 2
                or operator in {" < ", " <= ", " > ", " >= "}
                and columns[0].get("hidden")
                or operator == " = "
                and self.any_frames
                and all(
                    column["kind"] == "reference"
                    and column.get("hidden", False)
                    == (column["frame"] is not self.any_frames[-1])
                    and column["terminal"]["kind"]
                    == ("join_port" if column.get("hidden") else "source_port")
                    for column in columns
                )
            )
            and not any(v.get("hidden") for v in values if v not in columns),
            "a comparison hides each of its columns or none except a range or outer JOIN key",
        )
        if (
            operator == " = "
            and len(columns) == 2
            and len({column.get("hidden", False) for column in columns}) == 2
        ):
            self.outer_keys.append(int(columns[1].get("hidden", False)))

    def single_side(self, node, operands):
        """Keep the two sides of a test of Decimals for `single_columns`: MySQL cuts the digits of a
        column of one value beside a DECIMAL column, but not of its COALESCE."""

        def side(value, realized):
            bare = value
            while bare["kind"] == "sign" and bare["operator"] == "+":
                (bare,) = bare["operands"]
            reads, pending = [], [value]
            while pending:
                part = pending.pop()
                if part["kind"] == "reference":
                    reads.append((part["alias"], part["name"]))
                pending.extend(part.get("operands") or ())
            near = self.decimal_digits(realized)[1] > 0
            literal = value["kind"] == "constant"
            if literal and value["value"]["slot"] is None:
                near = near and -1 < value["value"]["value"] < 0
            return bare["kind"] == "reference", near, literal, reads, "single" in value

        pairs = [*zip(node["operands"], operands, strict=True)]
        if node.get("split"):
            # One of the two tests compares exact numbers.
            del pairs[1 + node["split"].index(True)]
        if (
            self.family == "mysql"
            and (node["kind"] != "between" or node.get("split"))
            and len(pairs) == 2
            and not any(node["casts"])
            and all(
                item["tag"] == "Decimal" and not item.get("null") for _, item in pairs
            )
        ):
            sides = [side(*pair) for pair in pairs]
            self.decimal_tests.append((sides, node["kind"] == "scalar_call"))
        else:
            _need(
                not any("single" in item for item in node["operands"]),
                "a column of one value in a COALESCE",
            )

    def null_cast_operand(
        self, block, port_kind, original, tag: str | list[str] = "Int"
    ):
        """One typed NULL operand of Int arithmetic or of `abs`, CAST to the target's
        carrier, or the first of MySQL's NULLIF, CAST to the one that ``tag`` lists."""
        if self.peek() != "null_cast_open":
            return None, False
        opened, _ = self.take("syntax", "null_cast_open", "CAST(", original)
        operand = self.row_parse(block, port_kind)
        _need(
            operand["kind"] == "constant" and operand["value"]["value"] is None,
            "typed NULL cast operand",
        )
        closes = {
            ("postgres", "Int"): " AS pg_catalog.int8)",
            ("mysql", "Int"): " AS SIGNED)",
            ("postgres", "Decimal"): " AS pg_catalog.numeric)",
            ("mysql", "Decimal"): " AS DECIMAL)",
            ("mysql", "Float"): " AS DOUBLE)",
            ("mysql", "Text"): " AS CHAR CHARACTER SET utf8mb4) COLLATE"
            " utf8mb4_0900_bin",
        }
        if isinstance(tag, list):
            written = self.lexical[self.cursor][1]
            tag += [
                t for (f, t), sql in closes.items() if (f, sql) == ("mysql", written)
            ]
            _need(len(tag) == 1, "typed NULL cast")
            tag = tag[0]
        close = closes[self.family, tag]
        closed, _ = self.take("syntax", "null_cast_close", close, original)
        self.expected_ranges.append(
            ("null_cast", original, opened["start"], closed["end"])
        )
        return operand, True

    def right_operand(self, block, port_kind, original):
        """One second operand: whether it is a typed NULL, and whether MySQL divides by
        it as a DECIMAL, by which `DIV 1` does not fail the smallest Int."""
        operand, null = self.null_cast_operand(block, port_kind, original)
        if null:
            return operand, True, False

        def divisor():
            nonlocal null
            operand, null = self.null_cast_operand(block, port_kind, original)
            return operand if null else self.row_parse(block, port_kind)

        operand, cast = self.float_operand(original, divisor)
        _need(
            cast is None or self.family == "mysql" and cast == " AS DECIMAL(19, 0))",
            "operand cast",
        )
        return operand, null, cast is not None

    def rereader(self):
        """A reader of values that the SQL writes again, which count once."""
        null_positions = [*self.null_expression_positions]
        unseen = set(self.seen_expressions), dict(self.seen_sites)
        self.null_expression_positions = iter(null_positions)

        def again(parse):
            held = (
                self.seen_expressions,
                self.seen_sites,
                self.scalar_nodes,
                self.null_expression_positions,
            )
            self.seen_expressions, self.seen_sites = set(unseen[0]), dict(unseen[1])
            self.null_expression_positions = iter(null_positions)
            result = parse()
            (
                self.seen_expressions,
                self.seen_sites,
                self.scalar_nodes,
                self.null_expression_positions,
            ) = held
            return result

        return again

    def compared_pair(self, original, role, read):
        """Two values with their CASTs, each read by `read` with its side, the operator
        between them, their form and whether each ends in the binary COLLATE. MySQL may answer an equality of a Float from an index by the bytes of the key, so it stands
        there as one of these forms, which ``zero_form`` checks: as `zeros` (``a + 0e0 = b +
        0e0``), as `bounds` (``a >= b AND a <= b``), as both (`join`) or `listed`
        (``a IN (b, NULL)``)."""
        reread = self.rereader()

        def written_again(token, zeroed=False):
            for side in (0, 1):
                again = reread(lambda: read(side))
                _need(
                    again == values[side] and self.canonical_zero(original) == zeroed,
                    "a Float equality of one pair",
                )
                if side == 0:
                    self.take("syntax", role, token, original)

        values = [read(0)]
        collated = [self.collate(original)]
        zeroed = self.canonical_zero(original)
        _, token = self.take("syntax", role, subject=original)
        values.append(read(1))
        collated.append(self.collate(original))
        self.hidden_alike([value for value, _ in values], token)
        columns = [
            value
            for value, _ in values
            if value.get("kind", "reference") in {"reference", "capture"}
        ]
        if self.family == "mysql" and len(columns) == 2 and role != "equality_operator":
            places = [self.node_expression(value)["position"] for value, _ in values]
            if places[0] > places[1]:
                # The second column of the author, which a value of the relation reads, stands
                # first in the relation of an `in`.
                values.reverse()
                collated.reverse()
                self.turned.append(original)
        _need(self.canonical_zero(original) == zeroed, "canonical zero of each value")
        if token in {" = ", " <> "} and self.peek() == "float_comparison_bound":
            # Two columns, each once in a COALESCE, which `twice_equal` reads in the text.
            joined = " AND " if token == " = " else " OR "
            self.take("syntax", "float_comparison_bound", joined, original)
            written_again(token)
            self.equality_coalesces -= 2
            self.twice.append(original)
            return values, token, None, collated
        if zeroed:
            return values, token, "zeros", collated
        if self.peek() == "float_comparison_null":
            self.take("syntax", "float_comparison_null", ", NULL)", original)
            _need(token in {" IN (", " NOT IN ("}, "listed Float")
            # The column stands first, whichever side of the test it is.
            values.sort(key=lambda item: self.node_expression(item[0])["position"])
            token = " = " if token == " IN (" else " <> "
            return values, token, "listed", collated
        if self.peek() != "float_comparison_bound":
            return values, token, None, collated
        _need(token in {" >= ", " < "}, "bounds of a Float")
        joined, second, token = {
            " >= ": (" AND ", " <= ", " = "),
            " < ": (" OR ", " > ", " <> "),
        }[token]
        self.take("syntax", "float_comparison_bound", joined, original)
        written_again(second)
        if self.peek() != "float_comparison_bound":
            return values, token, "bounds", collated
        self.take("syntax", "float_comparison_bound", joined, original)
        written_again(token, True)
        return values, token, "join", collated

    def zero_kind(self, node):
        """What a side of a Float equality is to MySQL's lookup of a zero."""
        if node["kind"] in {"reference", "capture"}:
            return "field"
        if _holds(
            node, lambda item: item["kind"] in {"reference", "capture"} | RELATION_READS
        ):
            return "row"
        # The literal of a `?` is only its default.
        if _holds(node, _reads_slot):
            return "slot"
        if node["kind"] != "constant":
            return "constant"
        value = node["value"]["value"]
        return "nonzero" if value is None or value else "zero"

    def reads_in_order(self):
        """Whether MySQL may read an index of the statement in the order of its key."""
        return any(word in self.sql for word in (b"ORDER BY", b"MIN(", b"MAX("))

    def zero_form(self, node, tag):
        """The form that the place of a Float equality of MySQL calls for: its own where the
        statement reads no index in order, where a row is not kept for its answer alone, and
        where no zero is compared."""
        values = node["operands"]
        operator = node.get("operator") or node.get("name")
        if node["kind"] == "membership":
            operator = " <> " if node["negated"] else " = "
        one = node["kind"] != "membership" or len(values) == 2
        kinds = [self.zero_kind(item) for item in values]
        if node["kind"] == "between":
            operator = " = "
        rows, pair = {"field", "row"}, sorted(kinds)
        if (
            self.family != "mysql"
            or tag != "Float"
            or not one
            or not self.reads_in_order()
            or node["kept"] != {" = ": 1, "same_value": 1, " <> ": -1}.get(operator)
            or "nonzero" in kinds
        ):
            expected = None
        elif node["kind"] == "between":
            # A range is an equality where its two bounds are one value to MySQL.
            value, *bounds = kinds
            if "slot" in bounds or not (value in rows or {*bounds} <= rows):
                expected = None
            else:
                # A paired range already compares its two bounds separately.
                if value in {"row", "slot"}:
                    expected = "upper"
                else:
                    expected = None if node.get("paired") else "bounds"
        elif not rows & {*kinds}:
            expected = None
        elif kinds == ["field"] * 2 and operator == " = ":
            expected = "join"
        elif pair == ["field", "zero"]:
            expected = "bounds"
        elif operator == "same_value":
            # Two NULLs are the same value: a computed one may be NULL.
            expected = "zeros"
        elif pair == ["constant", "field"]:
            expected = "bounds"
        elif pair == ["field", "slot"]:
            expected = "listed"
        else:
            expected = "zeros"
        if expected == "zeros" and node["kind"] == "membership":
            return "equality"
        return expected

    def guarded_division(self, block, port_kind, original, start):
        """MySQL's Int `/` or `%`, whose zero divisor fails unless the dividend is NULL:
        a CASE that tests both operands, or, as a `?` stands once, a COALESCE of the
        value and the failure, which tests what makes an operand NULL."""
        _need(self.family == "mysql" and not self.in_guard_test, "guarded Int division")
        # Beside an outer JOIN the failure stands in a factor of 1, or the parts stand again.
        outer = self.leaves_out
        fails = f" IS NOT NULL THEN {MYSQL_ZERO_DIVISOR}"
        reread = self.rereader()

        def read(side):
            if side:
                return self.right_operand(block, port_kind, original)
            operand, null = self.null_cast_operand(block, port_kind, original)
            widened = False
            if not null:
                operand, widened = self.widened_operand(block, port_kind, original)
            return operand, null, widened

        def again(parse, test=True):
            """A read of what the guard's result reads too, which counts there."""
            self.in_guard_test = test
            result = reread(parse)
            self.in_guard_test = False
            return result

        tests, arms = [], []
        bound = self.peek() == "division_guard_coalesce"
        if bound:
            opening = "(COALESCE((" if outer else "COALESCE(("
            self.take("syntax", "division_guard_coalesce", opening, original)
        else:
            opening = "(IF(" if outer else "CASE WHEN "
            self.take("syntax", "division_guard_open", opening, original)
            tests.append((1, again(lambda: read(1), False)))
            self.take("syntax", "division_guard_zero", " = 0 AND ", original)
            tests.append((0, again(lambda: read(0))))
            if outer:
                factor = f" IS NOT NULL, {MYSQL_ZERO_DIVISOR}, 1) * ("
                self.take("syntax", "division_guard_then", factor, original)
            elif self.peek() == "division_guard_when":
                self.take("syntax", "division_guard_when", f"{fails} WHEN ", original)
                arms.append((1, again(lambda: read(1), False)))
                self.take("syntax", "division_guard_one", " = 1 THEN ", original)
                arms.append((0, again(lambda: read(0), False)))
                self.take("syntax", "division_guard_else", " ELSE (", original)
            else:
                self.take("syntax", "division_guard_then", f"{fails} ELSE (", original)
        left, left_cast, widened = read(0)
        _, token = self.take("syntax", "arithmetic_operator", subject=original)
        _need(token in {" DIV ", " % "}, "guarded Int operator")
        # The test for zero holds the guards of the divisor, and the result reads it bare.
        self.in_guard_test = not bound
        right, right_cast, decimal = read(1)
        self.in_guard_test = False
        operands = [left, right if bound else tests[0][1][0]]
        if bound:
            parts = [part for operand in operands for part in _null_tests(operand)]

            def reads_part(part):
                _need(
                    encoded(_unguarded(again(lambda: self.row_parse(block, port_kind))))
                    == encoded(_unguarded(part)),
                    "guarded Int operands",
                )

            role, text = "division_guard_present", "), CASE WHEN "
            for part in parts:
                self.take("syntax", role, text, original)
                reads_part(part)
                role, text = "division_guard_and", " IS NOT NULL AND "
            role, text = (
                ("division_guard_raise", f"{fails} END)")
                if parts
                else ("division_guard_fail", f"), {MYSQL_ZERO_DIVISOR})")
            )
            if outer and parts:
                self.take("syntax", role, text, original)
                for part in parts:
                    self.take("syntax", "division_guard_minus", " - (", original)
                    reads_part(part)
                    self.take("syntax", "division_guard_differs", " <> ", original)
                    reads_part(part)
                    self.take("syntax", "division_guard_differs", ")", original)
                role, text = "division_guard_close", ")"
            elif outer:
                text += ")"
        else:
            role, text = "division_guard_close", "))" if outer else ") END"
        closed, _ = self.take("syntax", role, text, original)
        _need(bound == any(_holds(item, _reads_slot) for item in operands))
        # A third copy of a guard, or of a relation that MySQL stores, costs too much.
        guarded = any(
            _holds(
                item,
                lambda node: (
                    node.get("guarded") is True or node["kind"] in RELATION_READS
                ),
            )
            for item in operands
        )
        divides = token == " DIV "
        _need(
            not _unchecked_divisor(right, token)
            and bool(arms) == (divides and not bound and not guarded and not outer)
            and decimal == (divides and not arms),
            "guarded Int form",
        )
        _need(
            all(
                encoded(_unguarded([*item]))
                == encoded(_unguarded([operand, null, cast]))
                for side, item in (*tests, *arms)
                for operand, null, cast in [
                    (right, right_cast, False) if side else (left, left_cast, widened)
                ]
            ),
            "guarded Int operands",
        )
        self.expected_ranges.append(("binary", original, start, closed["end"]))
        return {
            "kind": "arithmetic",
            "expression": original,
            "operator": token,
            "operands": operands,
            "widened": widened,
            "null_casts": [left_cast, right_cast],
            "casts": [None, None],
            "guarded": True,
        }

    def constant_ahead(self):
        index = self.cursor
        while (
            index < len(self.lexical) and self.lexical[index][0]["role"] == "unary_open"
        ):
            index += 1
        return (
            index < len(self.lexical)
            and self.lexical[index][0]["role"] == "anchor_open"
        )

    def inline_read(self, producer):
        """A let with capture lines read inline: its parsed final body and its
        obligations, which follow the read's own (Phase70 S10, S14)."""
        projection_frame = None
        if not self.capture_frames:
            reads, projection_frame = self.projection_inline_frame()
            _need(bool(reads), "a correlated read outside its row")
            assert projection_frame is not None
            self.inline_owners.append(self.next_row_definition())
            self.capture_frames.append(projection_frame)
        self.take("syntax", "inline_open", "(", producer)
        # The conditions of a subquery are in no JOIN of the block that reads it.
        held = self.condition_cte[0], self.outer_on[0]
        self.condition_cte[0], self.outer_on[0] = None, False
        mark, outer_block = len(self.row_generated), self.row_block[0]
        self.inline_depth[0] += 1
        body = (
            self.result_select(producer, False, None, inline=True)
            if producer["kind"] == "result_boundary"
            else self.row_select(producer, False, None, inline=True)
        )
        self.inline_depth[0] -= 1
        self.row_block[0] = outer_block
        self.condition_cte[0], self.outer_on[0] = held
        inline = self.row_generated[mark:]
        del self.row_generated[mark:]
        self.take("syntax", "inline_close", ")", producer)
        if projection_frame is not None:
            _need(self.capture_frames.pop() is projection_frame)
        return body, inline

    def canonical_zero(self, original):
        """Whether ``x + 0e0`` stands here for x, a Float that MySQL compares."""
        zeroed = self.peek() == "float_comparison_zero"
        if zeroed:
            self.take("syntax", "float_comparison_zero", " + 0e0", original)
        return zeroed

    def reads_row(self, node):
        """Whether a parsed value reads a row, or another relation."""
        return node["kind"] in {
            "reference",
            "capture",
            "exists",
            "scalar",
            "relation_membership",
        } or any(self.reads_row(item) for item in node.get("operands", ()))

    def float_equality(self, node, tag):
        """Check the form of a test that MySQL may answer by a zero of a Float: ``zero_form``'s,
        but where a value is looked up in a table that MySQL fills for the statement. This is
        recorded, for ``canonical_zeros`` decides it once every relation is known."""
        form, ordered = node["zeros"], self.zero_form(node, tag)
        # A range is an equality of the value that it tests, where its bounds are one value.
        operands, band = node["operands"], node["kind"] == "between"
        rows = [self.reads_row(item) for item in operands]
        if (
            self.family == "mysql"
            and tag == "Float"
            and node.get("operator", " = ") in {" = ", " <> "}
            and any(rows)
        ):
            self.float_equalities.append(
                (
                    self.expression_starts[node["expression"]["position"]],
                    form,
                    ordered,
                    not band and rows[0] and any(rows[1:]),
                    any(self.reads_relation(item) for item in operands),
                    band and any(rows[1:]),
                )
            )
        else:
            _need(form == ordered, "the form of a Float equality")

    def reads_relation(self, node):
        return node["kind"] in {"exists", "scalar", "relation_membership"} or any(
            self.reads_relation(item) for item in node.get("operands", ())
        )

    def test_inline_read(self, producer, test):
        """``inline_read`` of an existence or membership test. MySQL stores the rows of a
        let that it does not merge, for each tested row where the let reads that row."""
        start = self.cursor
        source_body, inline = self.inline_read(producer)
        roles = {interval["role"] for interval, _ in self.lexical[start : self.cursor]}
        body, stored = source_body, False
        while body is not None:
            stored |= body["stored"] is not None
            scan = body["scan"]
            body = scan["body"] if scan["kind"] in {"result", "stage"} else None
        if stored and "capture_scope" in roles:
            self.stored_tests.append(test)
        return source_body, inline

    def node_expression(self, node):
        return (
            node.get("expression")
            if node["kind"] != "constant"
            else node["value"]["expression"]
        )

    def typed_parse(self, block, port_kind, repeated=False):
        """One value and its range, with each `Decimal(...)` over it that writes no
        SQL of its own, as the value has its type."""
        start = self.lexical[self.cursor][0]["start"]
        node = (
            self.shared_tests(block, port_kind)
            if not repeated and self.shares_tests()
            else self._row_parse(block, port_kind, repeated=repeated)
        )
        end = self.lexical[self.cursor - 1][0]["end"]
        for subject in self.bare_casts.get((start, end), ()):
            self.expected_ranges.append(("cast", subject, start, end))
            self.seen_expressions.add(subject["position"])
            node = _decimal_cast(subject, node)
        return node, (start, end)

    def row_parse(self, block, port_kind="stage_port", repeated=False):
        start = self.cursor
        # Whether a row is kept where the value is true (1) or false (-1), or neither alone.
        kept, role = self.kept, self.peek()
        self.kept = {"binary_open": kept, "not_open": -kept}.get(role, 0)
        node, _ = self.typed_parse(block, port_kind, repeated=repeated)
        self.kept = kept
        if "zeros" in node:
            node["kept"] = kept
        expression = node.get("expression")
        if expression is None and node["kind"] == "constant":
            expression = node["value"]["expression"]
        # An `and` beside an `or` stands in a branch of it too.
        if expression is not None and "shared" not in node:
            # A guard's later reads of an operand stand without the guards that
            # its first read holds. An ON can name a value that its `let` has too.
            places = [self.in_guard_test, self.guard_repeats, self.captured_let[0]]
            key = encoded([expression, *places])
            current = (encoded(block), start, self.cursor)
            previous = self.parsed_occurrences.setdefault(key, current)
            if previous != current:
                _need(
                    previous[0] == current[0]
                    and previous[2] - previous[1] == self.cursor - start,
                    "shared expression scope",
                )
                _need(
                    all(
                        (left["kind"], left["role"], left["subject"], left_text)
                        == (right["kind"], right["role"], right["subject"], right_text)
                        for (left, left_text), (right, right_text) in zip(
                            self.lexical[previous[1] : previous[2]],
                            self.lexical[start : self.cursor],
                            strict=True,
                        )
                    ),
                    "shared expression structure",
                )
        return node

    def semijoins(self, node, negated=False):
        """The tests of a subquery that are conjuncts of a condition, each NOT pushed in,
        and whether each holds whenever the condition does: MySQL makes a semijoin of
        such a test and an antijoin of the others, with wrong rows inside an outer
        JOIN."""
        if node["kind"] in {"exists", "relation_membership"}:
            return [(node["expression"], node.get("negated", False) == negated)]
        if node["kind"] == "not":
            return self.semijoins(node["operands"][0], not negated)
        if node["kind"] == "logical" and node["operator"] == (
            " OR " if negated else " AND "
        ):
            return [
                test
                for item in node["operands"]
                for test in self.semijoins(item, negated)
            ]
        return []

    def member_lookup(self, node, start, compared):
        """An inner EXISTS over a stored CTE filtered by a membership set."""
        if (
            self.family != "mysql"
            or len(self.any_frames) != 1
            or node["kind"] != "logical"
            or node["operator"] != " AND "
        ):
            return False
        key, lookup = node["operands"]
        if key["kind"] == "exists":
            key, lookup = lookup, key
        read = lookup.get("correlated")
        if lookup["kind"] != "exists" or not read or read["scan"] is not None:
            return False
        outer = self.any_frames[0]
        for test, own, parent in (
            (key, outer["alias"], None),
            (read["predicate"], f"e{lookup['use']['position']}", outer),
        ):
            if test["kind"] != "comparison" or test["operator"] != " = ":
                return False
            left, right = test["operands"]
            if left["kind"] != "reference" or right["kind"] != "reference":
                return False
            if left["frame"] is parent:
                left, right = right, left
            if (
                not left["frame"]
                or left["frame"]["alias"] != own
                or right["frame"] is not parent
            ):
                return False
        names = [
            text
            for token, text in self.lexical[start : self.cursor]
            if token["role"] == "exists_reference"
        ]
        if len(names) != 1 or "every_row" not in self.row_ctes[names[0]]:
            return False
        # Follow only the stages of this lookup, not a set in an unrelated CTE.
        for _, name, cells, *_ in reversed(self.cte_copies):
            if names == [name]:
                if any(token["role"] == "member_set_open" for token, _ in cells):
                    _need(
                        compared == [lookup["expression"]],
                        "only the nested lookup compares with zero",
                    )
                    return True
                names = [
                    text
                    for token, text in cells
                    if token["role"] in {"stage_reference", "cte_reference"}
                ]
        return False

    def condition_parse(self, block, port_kind="stage_port", place="once"):
        """The condition of an ON or a WHERE that MySQL runs `once`, of a `test`, or of an
        ON or a WHERE in SQL that MySQL may `rerun` for each outer row."""
        start, begin = self.cursor, len(self.compared_tests)
        kept, self.kept = self.kept, 1
        node = self.row_parse(block, port_kind)
        self.kept = kept
        test = place == "test"
        compared = self.compared_tests[begin:]
        if test and compared and self.member_lookup(node, start, compared):
            # The CTE's required LIMIT is settled before this last comparison.
            compared = []
        self.conditions.append(
            (
                self.semijoins(node),
                compared,
                None if test else self.condition_cte[0],
                not test and self.outer_on[0],
                place,
            )
        )
        del self.compared_tests[begin:]
        return node

    def _row_parse(self, block, port_kind="stage_port", repeated=False):
        """Parse one admitted value; a matching scope reads pre-match JOIN ports."""
        role, start = self.peek(), self.lexical[self.cursor][0]["start"]
        if role is not None and self.lexical[self.cursor][0]["kind"] == "literal":
            token, text = self.take("literal", role)
            _need(text == "NULL", "contextual NULL spelling")
            position = next(self.null_expression_positions)
            evidence = self.literal_evidence[position]
            _need(evidence["value"] is None)
            expression = self.ref("expression", position)
            self.seen_expressions.add(position)
            self.scalar_nodes += 1
            return {
                "kind": "constant",
                "value": {
                    "tag": evidence["tag"],
                    "value": None,
                    "expression": expression,
                    "leaf": expression,
                    "site": token["subject"],
                    "slot": None,
                    "requirements": [("literal", expression, evidence["tag"])],
                },
            }
        if role == "decimal_recipe_text":
            # An average that its column carries as a sum and a count.
            _, text = self.take("syntax", "decimal_recipe_text")
            node = self._row_parse(block, port_kind, repeated)
            for index in range(2):
                _, part = self.take(
                    "syntax", "decimal_recipe_text", subject=node["expression"]
                )
                text += f"\0{node['expression']['position']}\0{part}"
                if index == 0:
                    second = self._row_parse(block, port_kind, True)
                    _need({**second, "duplicate": repeated} == node, "average read")
            end = self.lexical[self.cursor - 1][0]["end"]
            self.expected_ranges.append(
                ("decimal_recipe", node["expression"], start, end)
            )
            return {**node, "recipe": text}
        if role == "capture_scope":
            # A captured field: the reading body's own row, named by its alias.
            for test in self.open_tests:
                test["reads_row"] = True
            capture = self.lexical[self.cursor][0]["subject"]
            _need(capture["kind"] == "capture", "captured reference record")
            _, alias = self.take("identifier", "capture_scope", subject=capture)
            original = self.expression_ref(False, repeated)
            self.take("syntax", "capture_qualifier", ".", original)
            self.seen_expressions.add(original["position"])
            token, name = self.take("identifier", "capture_column")
            self.expected_ranges.append(("capture", original, start, token["end"]))
            return {
                "kind": "capture",
                "expression": original,
                "capture": capture,
                "name": name,
                "terminal": token["subject"],
                "alias": alias,
                "duplicate": repeated,
            }
        if role == "value_scope":
            port = self.lexical[self.cursor][0]["subject"]
            _, alias = self.take("identifier", "value_scope", subject=port)
            # S6: inside an `any` read, its own alias names the read's row.
            at = next(
                (
                    i
                    for i in reversed(range(len(self.any_frames)))
                    if self.any_frames[i]["alias"] == alias
                ),
                None,
            )
            frame = None if at is None else self.any_frames[at]
            # Inside a capturing let only a captured field reads the row of a test.
            for test in self.open_tests:
                if test["inline"] == self.inline_depth[0] and (
                    at is None or at < test["frames"]
                ):
                    test["reads_row"] = True
            _need(
                port["kind"] == (port_kind if frame is None else frame["port_kind"]),
                "reference port kind",
            )
            original = self.expression_ref(False, repeated)
            self.take("syntax", "value_qualifier", ".", original)
            self.seen_expressions.add(original["position"])
            token, name = self.take("identifier", "value_column")
            self.expected_ranges.append(("reference", original, start, token["end"]))
            if port_kind == "stage_port" and frame is None:
                self.row_stage_ports.add(encoded(port).decode())
            return {
                "kind": "reference",
                "expression": original,
                "port": port,
                "name": name,
                "terminal": token["subject"],
                "alias": alias,
                "duplicate": repeated,
                "frame": frame,
            }
        if role == "anchor_open" or (role == "unary_open" and self.constant_ahead()):
            return {
                "kind": "constant",
                "value": self.scalar(block, positional=False, repeated=repeated),
                "duplicate": repeated,
            }
        original = self.expression_ref(False)
        if role in {"decimal_cast_open", "decimal_guard_open"}:
            return self.decimal_parse(block, port_kind, original)
        self.seen_expressions.add(original["position"])
        self.expression_starts[original["position"]] = start
        if role == "int_product_open":
            _need(self.family == "mysql", "minimum signed product family")
            self.take("syntax", role, "(CAST(", original)
            lhs = self.row_parse(block, port_kind, repeated)
            self.take(
                "syntax", "arithmetic_operator", " AS DECIMAL(65, 0)) * ", original
            )
            rhs = self.row_parse(block, port_kind, repeated)
            closed, _ = self.take("syntax", "int_product_close", " DIV 1)", original)
            self.expected_ranges.append(("binary", original, start, closed["end"]))
            return {
                "kind": "arithmetic",
                "expression": original,
                "operator": " * ",
                "operands": [lhs, rhs],
                "int_product": True,
                "null_casts": [False, False],
            }
        if role in MYSQL_FLOAT_GUARDS:
            # MC.05: a MySQL Float `*` under its underflow guard, or a `/` under
            # its zero-divisor and underflow guard, which reads its operands x
            # and y again and again, x first; their expressions and literal
            # sites are seen again at each round. Only the first round, which
            # the guard computes first, holds the operands' own guards.
            forms, sides, guarded_operator = MYSQL_FLOAT_GUARDS[role]
            guard = forms[self.leaves_out]
            _need(self.family == "mysql", "guarded Float operation family")
            _need(not self.guard_repeats, "guarded Float operation read again")
            unseen, unsited = set(self.seen_expressions), set(self.seen_sites)
            reads: list[Any] = []
            closed, _ = self.take("syntax", *guard[0], original)
            for side, (guard_role, text) in zip(sides, guard[1:], strict=True):
                if side == 0:
                    self.seen_expressions.intersection_update(unseen)
                    for site in set(self.seen_sites) - unsited:
                        del self.seen_sites[site]
                self.guard_repeats = len(reads) > 1
                read, cast = self.float_operand(
                    original,
                    lambda: self.row_parse(
                        block, port_kind, repeated=self.guard_repeats
                    ),
                )
                _need(cast is None, "guarded Float operand cast")
                reads.append(read)
                self.guard_repeats = False
                closed, _ = self.take("syntax", guard_role, text, original)

            _need(
                all(
                    encoded(_read_once(item)) == encoded(_read_once(reads[side]))
                    for side, item in zip(sides, reads, strict=True)
                ),
                "guarded Float operands",
            )
            self.expected_ranges.append(("binary", original, start, closed["end"]))
            return {
                "kind": "arithmetic",
                "expression": original,
                "operator": guarded_operator,
                "operands": reads[:2],
                "widened": False,
                "null_casts": [False, False],
                "casts": [None, None],
                "guarded": True,
            }
        if role in {"division_guard_open", "division_guard_coalesce"}:
            return self.guarded_division(block, port_kind, original, start)
        if role == "unary_open":
            _, text = self.take("syntax", "unary_open", subject=original)
            _need(text in {"(+", "(-", _ZERO_MINUS}, "unary operator")
            operand, widened = self.widened_operand(block, port_kind, original)
            closed, _ = self.take("syntax", "unary_close", ")", original)
            self.expected_ranges.append(("unary", original, start, closed["end"]))
            return {
                "kind": "sign",
                "expression": original,
                "operator": "-" if text == _ZERO_MINUS else text[1],
                "opening": text,
                "operands": [operand],
                "widened": widened,
            }
        if role == "is_null_open":
            self.take("syntax", "is_null_open", "(", original)
            operand = self.row_parse(block, port_kind)
            _, text = self.take("syntax", "is_null_test", subject=original)
            _need(text in {" IS NULL", " IS NOT NULL"}, "null test spelling")
            closed, _ = self.take("syntax", "is_null_close", ")", original)
            self.expected_ranges.append(("is_null", original, start, closed["end"]))
            return {
                "kind": "null_test",
                "expression": original,
                "operator": "is not null" if "NOT" in text else "is null",
                "operands": [operand],
            }
        if role == "not_open":
            self.take("syntax", "not_open", "(NOT ", original)
            operand = self.row_parse(block, port_kind)
            closed, _ = self.take("syntax", "not_close", ")", original)
            self.expected_ranges.append(("not", original, start, closed["end"]))
            return {"kind": "not", "expression": original, "operands": [operand]}
        if role == "between_open":
            _, opening = self.take("syntax", "between_open", subject=original)
            paired = opening == "(("
            _need(opening == "(" or self.family == "mysql" and paired, "range opening")

            def bound(signed=True):
                if self.family == "mysql" and signed:
                    operand, _ = self.null_cast_operand(block, port_kind, original)
                    if operand is not None:
                        return {**operand, "signed_null": True}, None
                return self.tested_operand(block, port_kind, original)

            def middle():
                reread = self.rereader()
                value, cast = self.tested_operand(block, port_kind, original)
                return reread, value, cast, [self.canonical_zero(original)]

            if paired:
                low, low_cast = bound()
                low_zero = self.canonical_zero(original)
                _, text = self.take("syntax", "between_operator", " <= ", original)
                reread, value, value_cast, zeros = middle()
                _need(low_zero == zeros[0], "range lower zero")
            else:
                reread, value, value_cast, zeros = middle()
                _, text = self.take("syntax", "between_operator", subject=original)
                low, low_cast = bound(text == " BETWEEN ")
            if paired or text == " >= ":
                if paired:
                    self.take("syntax", "between_separator", ") AND (", original)
                else:
                    self.take("syntax", "float_comparison_bound", " AND ", original)
                again = reread(lambda: self.tested_operand(block, port_kind, original))
                if paired:
                    _need(
                        zeros[0] == self.canonical_zero(original),
                        "range canonical zero",
                    )
                marks = [
                    {key for key in ("floated", "single") if item.pop(key, False)}
                    for item in (value, again[0])
                ]
                floated = ["floated" in mark for mark in marks]
                _need(
                    again == (value, value_cast) and (paired or not any(zeros)),
                    "a range of one value",
                )
                self.take("syntax", "between_operator", " <= ", original)
                high, high_cast = bound(paired)
                zero_form = "bounds"
                if paired:
                    high_zero = self.canonical_zero(original)
                    _need(not zeros[0] or high_zero, "range upper zero")
                    zero_form = "zeros" if zeros[0] else "upper" if high_zero else None
                closed, _ = self.take(
                    "syntax", "between_close", "))" if paired else ")", original
                )
                self.expected_ranges.append(("between", original, start, closed["end"]))
                split = floated[0] != floated[1]
                if paired and not split:
                    self.hidden_alike([value, low, high])
                # The two reads of a range of two tests are an exact one and its Float.
                kept = marks[floated.index(False)] if split else marks[0]
                again = marks[floated.index(True)] if split else marks[1]
                _need(again == ({"floated"} if split else kept), "a range read twice")
                return {
                    "kind": "between",
                    "expression": original,
                    **({"split": floated} if split else {"zeros": zero_form}),
                    **({"paired": True} if paired else {}),
                    "operands": [value | dict.fromkeys(kept, True), low, high],
                    "casts": [value_cast, low_cast, high_cast],
                }
            # PostgreSQL's lower bound is a b_expr: no COLLATE outside parentheses.
            collated = self.lexical[self.cursor - 1][1].endswith(' COLLATE "C"')
            _need(
                text == (" BETWEEN (" if collated else " BETWEEN "),
                "between lower bound",
            )
            zeros.append(self.canonical_zero(original))
            separator = ") AND " if collated else " AND "
            self.take("syntax", "between_separator", separator, original)
            high, high_cast = bound()
            zeros.append(self.canonical_zero(original))
            # The sum of the upper bound alone keeps MySQL from taking the two for one value.
            _need(zeros in ([zeros[0]] * 3, [False, False, True]), "range zeros")
            self.hidden_alike([value, low, high])
            closed, _ = self.take("syntax", "between_close", ")", original)
            self.expected_ranges.append(("between", original, start, closed["end"]))
            return {
                "kind": "between",
                "expression": original,
                "zeros": "zeros" if zeros[0] else "upper" if zeros[2] else None,
                "operands": [value, low, high],
                "casts": [value_cast, low_cast, high_cast],
            }
        if role == "conditional_open":
            self.take("syntax", "conditional_open", "(CASE WHEN ", original)
            predicate = self.row_parse(block, port_kind)
            self.take("syntax", "conditional_then", " THEN ", original)
            then_value = self.row_parse(block, port_kind)
            self.take("syntax", "conditional_else", " ELSE ", original)
            else_value = self.row_parse(block, port_kind)
            closed, _ = self.take("syntax", "conditional_close", " END)", original)
            self.expected_ranges.append(("conditional", original, start, closed["end"]))
            return {
                "kind": "conditional",
                "expression": original,
                "operands": [then_value, predicate, else_value],
            }
        if role == "membership_constant":
            _, token = self.take("syntax", "membership_constant", subject=original)
            _need(token in {"TRUE", "FALSE"}, "membership constant spelling")
            hidden = self.membership_constant_refs.get(original["position"])
            _need(hidden is not None, "empty membership hidden operand")
            assert hidden is not None
            self.seen_expressions.add(hidden["position"])
            self.expected_ranges.append(
                ("membership", original, start, self.lexical[self.cursor - 1][0]["end"])
            )
            return {
                "kind": "membership",
                "expression": original,
                "constant": token == "TRUE",
                "hidden_reference": hidden,
                "operands": [],
            }
        if role == "membership_open":
            self.take("syntax", "membership_open", "(", original)
            pair, spelled, zeros, _ = self.compared_pair(
                original,
                "membership_operator",
                lambda side: (
                    self.equality_side(
                        original,
                        lambda: self.coalesced_operand(block, port_kind, original),
                    )
                    if side
                    else self.tested_operand(block, port_kind, original)
                ),
            )
            token = spelled
            if spelled in {" = ", " <> "}:
                # `in` of one option, written as the equality that it is.
                _need(
                    zeros is not None or original in self.twice, "membership spelling"
                )
                token = " NOT IN (" if spelled == " <> " else " IN ("
                zeros = "equality" if zeros == "zeros" else zeros
            _need(token in {" IN (", " NOT IN ("}, "membership spelling")
            while self.peek() == "membership_separator":
                _need(token == spelled, "membership spelling")
                self.take("syntax", "membership_separator", ", ", original)
                pair.append(
                    self.equality_side(
                        original,
                        lambda: self.coalesced_operand(block, port_kind, original),
                    )
                )
                _need(
                    self.canonical_zero(original) == (zeros == "zeros"),
                    "canonical zero of each value",
                )
            operands, casts = map(list, zip(*pair, strict=True))
            self.hidden_alike(operands)
            closing = "))" if token == spelled else ")"
            closed, _ = self.take("syntax", "membership_close", closing, original)
            self.expected_ranges.append(("membership", original, start, closed["end"]))
            return {
                "kind": "membership",
                "expression": original,
                "constant": None,
                "negated": token == " NOT IN (",
                "operands": operands,
                "zeros": zeros,
                "casts": casts,
            }
        if role == "cast_open":
            _, opening = self.take("syntax", "cast_open", subject=original)
            operand = self.row_parse(block, port_kind)
            _, token = self.take("syntax", "cast_close", subject=original)
            to_text, to_float = (
                (
                    ("(CAST(", ' AS pg_catalog.text) COLLATE "C")'),
                    ("CAST(", " AS pg_catalog.float8)"),
                )
                if self.family == "postgres"
                else (
                    (
                        "CAST(",
                        " AS CHAR(20) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin",
                    ),
                    ("CAST(", " AS DOUBLE)"),
                )
            )
            text_cast = (opening, token) == to_text
            _need(text_cast or (opening, token) == to_float, "cast spelling")
            self.expected_ranges.append(
                ("cast", original, start, self.lexical[self.cursor - 1][0]["end"])
            )
            return {
                "kind": "cast",
                "expression": original,
                "operator": "int_to_text" if text_cast else "to_float",
                "operands": [operand],
            }
        if role == "scalar_call_open":
            _, opening = self.take("syntax", "scalar_call_open", subject=original)
            self.call_argument_depth[0] += 1
            widened, restated, nulls = False, False, list[str]()
            casts = None
            ordinary = {
                "postgres": {
                    "lower(": "lower",
                    "upper(": "upper",
                    "trim(": "trim",
                    "length(": "len",
                    "replace(": "replace",
                    "abs(": "abs",
                    "NULLIF(": "nullif",
                    "COALESCE(": "coalesce",
                },
                "mysql": {
                    "LOWER(": "lower",
                    "UPPER(": "upper",
                    "TRIM(": "trim",
                    "CHAR_LENGTH(": "len",
                    "REPLACE(": "replace",
                    "ABS(": "abs",
                    "NULLIF(": "nullif",
                    "COALESCE(": "coalesce",
                },
            }[self.family]
            stand_ins = None
            coalesced, zeros = False, None
            if opening == "ROUND(" and self.family == "mysql":
                operands = [self.row_parse(block, port_kind)]
                if self.peek() == "scalar_call_separator":
                    self.take("syntax", "scalar_call_separator", ", ", original)
                    operands.append(self.row_parse(block, port_kind))
                name, close = "round", ")"
            elif opening == "round(" and self.family == "postgres":
                operands = [self.row_parse(block, port_kind)]
                if self.peek() == "scalar_call_separator":
                    self.take("syntax", "scalar_call_separator", ", CAST(", original)
                    operands.append(self.row_parse(block, port_kind))
                    self.take(
                        "syntax",
                        "scalar_call_close",
                        " AS pg_catalog.int4))",
                        original,
                    )
                    close = None
                else:
                    close = ")"
                name = "round"
            elif (self.family, opening) in {
                ("postgres", "(CASE WHEN abs(("),
                ("mysql", "(CASE WHEN ABS("),
            }:
                operands = [self.row_parse(block, port_kind)]
                separators = (
                    (
                        ") - trunc(",
                        ") ) >= 0.5 THEN trunc(",
                        " ) + (CASE WHEN ",
                        " < 0 THEN -1.0 ELSE 1.0 END) ELSE trunc(",
                    )
                    if self.family == "postgres"
                    else (
                        " - TRUNCATE(",
                        ", 0)) >= 0.5 THEN TRUNCATE(",
                        ", 0) + CASE WHEN ",
                        " < 0 THEN -1.0 ELSE 1.0 END ELSE TRUNCATE(",
                    )
                )
                # MySQL's first copy alone holds the guards of its Float operations.
                outer = self.guard_repeats
                self.guard_repeats = outer or self.family == "mysql"
                for separator in separators:
                    self.take("syntax", "scalar_call_separator", separator, original)
                    repeated = self.row_parse(block, port_kind, repeated=True)
                    _need(
                        repeated["kind"] == operands[0]["kind"]
                        and self.node_expression(repeated)
                        == self.node_expression(operands[0]),
                        "Float round repeated operand",
                    )
                self.guard_repeats = outer
                name = "round"
                close = " ) END)" if self.family == "postgres" else ", 0) END)"
            elif opening in MYSQL_CASE_OPENINGS and self.family == "mysql":
                name = MYSQL_CASE_OPENINGS[opening]
                function, pairs = name.upper(), MYSQL_CASE_PAIRS[name]
                replaced = "".join(
                    f", _utf8mb4 X'{letter.encode().hex()}'"
                    f", _utf8mb4 X'{pair.encode().hex()}')"
                    for letter, pair in zip(pairs[::2], pairs[1::2], strict=True)
                )
                operands = [self.row_parse(block, port_kind)]
                close = replaced + ")"
                if opening.endswith("(CAST("):
                    close = MYSQL_CASE_COPIED
                elif "CHAR_LENGTH" in opening:
                    _need(opening.startswith("IF(") == self.leaves_out, "letter case")
                    then, other, end = (
                        (", ", ", ", ")")
                        if self.leaves_out
                        else (" THEN ", " ELSE ", " END")
                    )
                    for separator in (
                        ")) < CHAR_LENGTH(",
                        f"){then}{function}(" + "REPLACE(" * (len(pairs) // 2),
                        f"{replaced}){other}{function}(CAST(",
                    ):
                        self.take(
                            "syntax", "scalar_call_separator", separator, original
                        )
                        repeated = self.row_parse(block, port_kind, repeated=True)
                        _need(
                            repeated["kind"] == operands[0]["kind"]
                            and self.node_expression(repeated)
                            == self.node_expression(operands[0]),
                            "letter case repeated operand",
                        )
                    close = MYSQL_CASE_COPIED + end
            elif (
                opening in {"CAST(date_trunc(", "date_trunc("}
                and self.family == "postgres"
            ):
                unit = self.row_parse(block, port_kind)
                date = opening == "CAST(date_trunc("
                self.take(
                    "syntax",
                    "scalar_call_separator",
                    ", CAST(" if date else ", ",
                    original,
                )
                temporal = self.row_parse(block, port_kind)
                operands, name = [unit, temporal], "date_trunc"
                if date:
                    self.take(
                        "syntax",
                        "scalar_call_close",
                        " AS timestamp))",
                        original,
                    )
                    close = " AS date)"
                else:
                    close = ")"
            elif opening in {"substring(", "SUBSTRING("}:
                _need(
                    opening
                    == ("substring(" if self.family == "postgres" else "SUBSTRING(")
                )
                operands = [self.row_parse(block, port_kind)]
                self.take(
                    "syntax",
                    "scalar_call_separator",
                    " FROM " if self.family == "postgres" else ", ",
                    original,
                )
                if self.family == "postgres":
                    self.take(
                        "syntax", "scalar_call_index_cast_open", "CAST(", original
                    )
                operands.append(self.row_parse(block, port_kind))
                if self.family == "postgres":
                    self.take(
                        "syntax",
                        "scalar_call_index_cast_close",
                        " AS pg_catalog.int4)",
                        original,
                    )
                self.take(
                    "syntax",
                    "scalar_call_separator",
                    " FOR " if self.family == "postgres" else ", ",
                    original,
                )
                if self.family == "postgres":
                    self.take(
                        "syntax", "scalar_call_index_cast_open", "CAST(", original
                    )
                operands.append(self.row_parse(block, port_kind))
                if self.family == "postgres":
                    self.take(
                        "syntax",
                        "scalar_call_index_cast_close",
                        " AS pg_catalog.int4)",
                        original,
                    )
                name, close = "substr", ")"
            elif opening == "(statement_timestamp() AT TIME ZONE 'UTC'":
                # `now()` without operands, on PostgreSQL ...
                _need(self.family == "postgres", "now family")
                operands, name, close = [], "now", ")"
            elif opening == "UTC_TIMESTAMP(6":
                # ... and in a MySQL project's cells.
                _need(self.family == "mysql", "now family")
                operands, name, close = [], "now", ")"
            elif opening == "((" or opening == "(COALESCE(" and self.family == "mysql":
                # `same_value` between the inputs of a PostgreSQL JOIN, by `=`, which
                # alone hashes and merges, and on MySQL of two columns beside a `=` of
                # such columns: each operand twice.
                coalesced = opening != "(("
                _need(coalesced or self.family == "postgres", "null-safe key family")
                operands, copies, casts = [], [], []
                for separator in (
                    (") <=> ", " AND ")
                    if coalesced
                    else (" IS NULL) = (", " IS NULL) AND COALESCE(")
                ):
                    token, ranges = self.cursor, len(self.expected_ranges)
                    copied, cast = self.tested_operand(block, port_kind, original)
                    operands.append(copied)
                    casts.append(cast)
                    copies.append(
                        (
                            self.lexical[token : self.cursor],
                            self.expected_ranges[ranges:],
                        )
                    )
                    self.take("syntax", "scalar_call_separator", separator, original)
                self.repeated_tokens(*copies[0])
                _, first = self.take(
                    "syntax", "scalar_call_separator", subject=original
                )
                self.repeated_tokens(*copies[1])
                close = self.lexical[self.cursor][1]
                if coalesced:
                    _need(
                        (first, close) == (" <=> COALESCE(", "))"), "null-safe copies"
                    )
                else:
                    stand_ins = [first, close]
                name = "same_value"
            elif opening == "(" and self.family == "mysql":
                pair, token, zeros, _ = self.compared_pair(
                    original,
                    "scalar_call_separator",
                    lambda _: self.tested_operand(block, port_kind, original),
                )
                operands, casts = map(list, zip(*pair, strict=True))
                written = self.document["sql"].encode()
                written = written[
                    start : self.lexical[self.cursor][0]["start"]
                ].decode()
                restated = token == " = " and zeros is None
                if restated:
                    one, other = written[1:].split(" = ")
                    self.restated.append((one, other))
                else:
                    _need(
                        token == (" = " if zeros == "bounds" else " <=> "),
                        "same_value spelling",
                    )
                name, close = "same_value", ")"
            elif opening == "(":
                # PostgreSQL concat, same_value and matches differ at the separator.
                first, cast = self.tested_operand(block, port_kind, original)
                operands, casts = [first], [cast]
                if (
                    self.cursor < len(self.lexical)
                    and self.lexical[self.cursor][1] == " || "
                ):
                    while self.peek() == "scalar_call_separator":
                        self.take("syntax", "scalar_call_separator", " || ", original)
                        operands.append(self.row_parse(block, port_kind))
                    _need(len(operands) >= 2, "concat arity")
                    name, close = "concat", ")"
                elif (
                    self.cursor < len(self.lexical)
                    and self.lexical[self.cursor][1] == " ~ "
                ):
                    self.take("syntax", "scalar_call_separator", " ~ ", original)
                    operands.append(self.row_parse(block, port_kind))
                    name, close = "matches", ")"
                else:
                    self.take(
                        "syntax",
                        "scalar_call_separator",
                        " IS NOT DISTINCT FROM ",
                        original,
                    )
                    second, cast = self.tested_operand(block, port_kind, original)
                    operands.append(second)
                    casts.append(cast)
                    name, close = "same_value", ")"
            elif opening == "REGEXP_LIKE(" and self.family == "mysql":
                first = self.row_parse(block, port_kind)
                self.take("syntax", "scalar_call_separator", ", ", original)
                operands = [first, self.row_parse(block, port_kind)]
                name, close = "matches", ", 'c')"
            elif opening in {"(strpos(", "(INSTR("}:
                _need(
                    opening == ("(strpos(" if self.family == "postgres" else "(INSTR(")
                )
                first = self.row_parse(block, port_kind)
                self.take("syntax", "scalar_call_separator", ", ", original)
                second = self.row_parse(block, port_kind)
                operands = [first, second]
                name, close = "contains", ") > 0)"
            elif opening in {"(left(", "(right(", "(LEFT(", "(RIGHT("}:
                name = {
                    "(left(": "starts_with",
                    "(LEFT(": "starts_with",
                    "(right(": "ends_with",
                    "(RIGHT(": "ends_with",
                }.get(opening)
                _need(
                    name is not None
                    and opening
                    == (
                        {"starts_with": "(left(", "ends_with": "(right("}[name]
                        if self.family == "postgres"
                        else {"starts_with": "(LEFT(", "ends_with": "(RIGHT("}[name]
                    )
                )
                left = self.row_parse(block, port_kind)
                self.take("syntax", "scalar_call_separator", ", ", original)
                self.take(
                    "syntax",
                    "scalar_call_nested_open",
                    "length(" if self.family == "postgres" else "CHAR_LENGTH(",
                    original,
                )
                right = self.row_parse(block, port_kind)
                self.take("syntax", "scalar_call_nested_close", ")", original)
                self.take("syntax", "scalar_call_operator", " ) = ", original)
                repeated_operand = self.row_parse(block, port_kind, repeated=True)
                _need(
                    right["kind"] == repeated_operand["kind"]
                    and (
                        right["expression"] == repeated_operand["expression"]
                        if right["kind"] == "reference"
                        else right["value"]["expression"]
                        == repeated_operand["value"]["expression"]
                        if right["kind"] == "constant"
                        else False
                    ),
                    "starts/ends repeated operand",
                )
                operands, close = [left, right], ")"
            elif opening == "CAST(CAST(NULLIF(" and self.family == "mysql":
                first, widened = self.widened_operand(block, port_kind, original)
                _need(not widened, "int8 widening")
                self.take("syntax", "scalar_call_separator", ", ", original)
                operands = [first, self.row_parse(block, port_kind)]
                name = "nullif"
                _, close = self.lexical[self.cursor]
                _need(
                    close in {") AS CHAR) AS DATETIME(6))", ") AS CHAR) AS DATE)"},
                    "nullif text cast",
                )
            elif opening in {"CAST(CONCAT(", "CAST(REPLACE("}:
                # MySQL: the bound that this cast writes is judged with the value.
                operands = [self.row_parse(block, port_kind)]
                while self.peek() == "scalar_call_separator":
                    self.take("syntax", "scalar_call_separator", ", ", original)
                    operands.append(self.row_parse(block, port_kind))
                name = opening[5:-1].lower()
                _, close = self.lexical[self.cursor]
            elif opening == "CAST(" and self.family == "postgres":
                operands, name, close = (
                    [self.row_parse(block, port_kind)],
                    "date_of",
                    " AS date)",
                )
            elif opening.startswith("CAST("):
                names = {
                    "CAST(length(": "len",
                    "CAST(CHAR_LENGTH(": "len",
                    "CAST(sign(": "sign",
                    "CAST(SIGN(": "sign",
                    "CAST(date_part('year', ": "year",
                    "CAST(date_part('month', ": "month",
                    "CAST(date_part('day', ": "day",
                    "CAST(date_part('hour', ": "hour",
                    "CAST(date_part('minute', ": "minute",
                    "CAST(YEAR(": "year",
                    "CAST(MONTH(": "month",
                    "CAST(DAY(": "day",
                    "CAST(HOUR(": "hour",
                    "CAST(MINUTE(": "minute",
                }
                name = names.get(opening)
                _need(name is not None, "scalar cast spelling")
                assert name is not None
                expected = (
                    "CAST(length("
                    if self.family == "postgres" and name == "len"
                    else "CAST(CHAR_LENGTH("
                    if name == "len"
                    else "CAST(date_part('" + name + "', "
                    if self.family == "postgres"
                    and name in {"year", "month", "day", "hour", "minute"}
                    else "CAST(sign("
                    if self.family == "postgres"
                    else "CAST(" + ("SIGN" if name == "sign" else name.upper()) + "("
                )
                _need(opening == expected, "scalar cast spelling")
                operands = [self.row_parse(block, port_kind)]
                close = (
                    ") AS pg_catalog.int8)"
                    if self.family == "postgres"
                    else ") AS SIGNED)"
                )
            else:
                if opening == "DATE(" and self.family == "mysql":
                    operands, name, close = (
                        [self.row_parse(block, port_kind)],
                        "date_of",
                        ")",
                    )
                else:
                    name = ordinary.get(opening)
                    _need(name is not None, "closed scalar call spelling")
                    first, null = None, False
                    if name == "abs" or name == "nullif" and self.family == "mysql":
                        first, null = self.null_cast_operand(
                            block,
                            port_kind,
                            original,
                            nulls if name == "nullif" else "Decimal",
                        )
                    if not null:
                        first, widened = self.widened_operand(
                            block, port_kind, original
                        )
                        # A database takes the abs of a bare NULL for a binary64.
                        _need(
                            name != "abs"
                            or first["kind"] != "constant"
                            or first["value"]["value"] is not None,
                            "typed NULL cast",
                        )
                    _need(not widened or name == "abs", "int8 widening")
                    operands = [first]
                    while self.peek() == "scalar_call_separator":
                        self.take("syntax", "scalar_call_separator", ", ", original)
                        operands.append(self.row_parse(block, port_kind))
                    close = ")"
            if close is not None:
                self.take("syntax", "scalar_call_close", close, original)
            elif self.peek() == "scalar_call_close":
                _need(False, "starts/ends close role")
            end = self.lexical[self.cursor - 1][0]["end"]
            self.expected_ranges.append(("scalar_call", original, start, end))
            self.call_argument_depth[0] -= 1
            return {
                "kind": "scalar_call",
                "expression": original,
                "name": name,
                "operands": operands,
                "casts": casts,
                "widened": name == "abs" and widened,
                "null_cast": nulls[0] if nulls else None,
                "stand_ins": stand_ins,
                "coalesced": coalesced,
                "restated": restated,
                "text_cast": close
                if opening in {"CAST(CAST(NULLIF(", "CAST(CONCAT(", "CAST(REPLACE("}
                else None,
                **({"zeros": zeros} if name == "same_value" else {}),
            }
        if role == "exists_open":
            # An existence read of one complete named producer terminal; a
            # physical source target is not part of this grammar.
            _, opening = self.take("syntax", "exists_open", subject=original)
            compared = opening == "(EXISTS ("
            _need(compared or opening == "EXISTS (", "existence read spelling")
            test = {
                "frames": len(self.any_frames),
                "inline": self.inline_depth[0],
                "reads_row": False,
            }
            self.open_tests.append(test)
            self.take("syntax", "exists_select", "SELECT ", original)
            self.take("literal", "exists_sentinel", "1", original)
            self.take("syntax", "exists_from", " FROM ", original)
            producer = self.lexical[self.cursor][0]["subject"]
            inline = scan = name = copied = None
            if self.peek() == "inline_open":
                # Phase70 S10: a let with capture lines is the derived relation
                # of its own read; its obligations follow the read's own.
                source_body, inline = self.test_inline_read(producer, original)
            elif self.peek() == "exists_namespace":
                # S6: an `any` over a source scans that source again, under
                # its own alias; only a correlated read (below) may.
                item, index = self.bind_scan(producer)
                self.take(
                    "identifier",
                    "exists_namespace",
                    item["relation"]["namespace"],
                    producer,
                )
                self.take("syntax", "exists_qualifier", ".", producer)
                self.take(
                    "identifier", "exists_relation", item["relation"]["name"], producer
                )
                _need(self.cause(producer)["path"] == item["selector"]["module"])
                scan = {"description": item, "index": index}
                source_body = None
            else:
                name, copied = self.read_cte("exists_reference", producer)
                source_body = self.row_ctes.get(name)
            _need(
                scan is not None
                or source_body is not None
                and source_body["block"] == producer
                and source_body["projection"],
                "an existence read must read a complete definition terminal",
            )
            use = self.lexical[self.cursor][0]["subject"]
            _need(use["kind"] == "expression_block_use", "existence read use")
            self.take("syntax", "exists_alias", " AS ", use)
            _, alias = self.take("identifier", "exists_scope", subject=use)
            if source_body is not None and inline is None:
                self.copy_columns(name, copied)
            _need(alias == f"e{use['position']}", "existence read alias")
            correlated = None
            if self.peek() == "exists_where":
                # S6: `any(P for x in X)` keeps the rows of X for which P is
                # TRUE; P reads that row by the read's alias and the outer row.
                _need(inline is None, "a capture read has no correlated predicate")
                self.take("syntax", "exists_where", " WHERE ", original)
                if scan is not None:
                    columns = [
                        {
                            "name": field["column"],
                            "terminal": self.source_port(producer, field),
                            "realization": self.row_field_realization(field),
                        }
                        for field in scan["description"]["fields"]
                    ]
                else:
                    assert source_body is not None
                    columns = source_body["outgoing"]
                self.any_frames.append(
                    {
                        "alias": alias,
                        "columns": columns,
                        "port_kind": "source_port" if scan else "result_port",
                    }
                )
                predicate = self.condition_parse(block, port_kind, "test")
                self.any_frames.pop()
                correlated = {"scan": scan, "predicate": predicate}
            _need(
                scan is None or correlated is not None,
                "a source read by an existence value is correlated",
            )
            closing = ") <> 0)" if compared else ")"
            closed, _ = self.take("syntax", "exists_close", closing, original)
            if compared:
                self.compared_tests.append(original)
            self.open_tests.pop()
            if not test["reads_row"]:
                self.rowless_tests.append(original)
            self.expected_ranges.append(("exists", original, start, closed["end"]))
            return {
                "kind": "exists",
                "expression": original,
                "use": use,
                "inline": inline,
                "correlated": correlated,
            }
        if role == "scalar_open":
            # A scalar read of one output of one complete named producer
            # terminal; a physical source target is not part of this grammar.
            self.take("syntax", "scalar_open", "(", original)
            self.take("syntax", "scalar_select", "SELECT ", original)
            use = self.lexical[self.cursor][0]["subject"]
            _need(use["kind"] == "expression_block_use", "scalar read use")
            _, alias = self.take("identifier", "scalar_scope", subject=use)
            _need(alias == f"e{use['position']}", "scalar read alias")
            self.take("syntax", "scalar_column_qualifier", ".", original)
            _, column = self.take("identifier", "scalar_column", subject=original)
            self.take("syntax", "scalar_from", " FROM ", original)
            producer = self.lexical[self.cursor][0]["subject"]
            inline = name = copied = None
            if self.peek() == "inline_open":
                # Phase70 S14: a let with capture lines read by `scalar` is
                # the derived relation of its own read, like an EXISTS read.
                source_body, inline = self.inline_read(producer)
            else:
                name, copied = self.read_cte("scalar_reference", producer)
                source_body = self.row_ctes.get(name)
            _need(
                source_body is not None
                and source_body["block"] == producer
                and source_body["projection"],
                "a scalar read must read a complete definition terminal",
            )
            assert source_body is not None
            names = [item["name"] for item in source_body["outgoing"]]
            _need(names.count(column) == 1, "scalar read column")
            self.take("syntax", "scalar_alias", " AS ", use)
            _, again = self.take("identifier", "scalar_scope", subject=use)
            _need(again == alias, "scalar read alias")
            if inline is None:
                self.copy_columns(name, copied)
            closed, _ = self.take("syntax", "scalar_close", ")", original)
            self.expected_ranges.append(("scalar", original, start, closed["end"]))
            return {
                "kind": "scalar",
                "expression": original,
                "use": use,
                "read": source_body["outgoing"][names.index(column)],
                "inline": inline,
            }
        if role == "in_open":
            # Phase70 S09: a three-valued membership in the one column of one
            # complete named producer terminal; a source target is not part of
            # this independent grammar.
            _, opening = self.take("syntax", "in_open", subject=original)
            compared = opening == "(("
            _need(compared or opening == "(", "membership read opening")
            test = {
                "frames": len(self.any_frames),
                "inline": self.inline_depth[0],
                "reads_row": False,
            }
            self.open_tests.append(test)
            operand, operand_cast = self.equality_side(
                original, lambda: self.coalesced_operand(block, port_kind, original)
            )
            collated = [self.collate(original)]
            zeros = [self.canonical_zero(original)]
            _, token = self.take("syntax", "in_operator", subject=original)
            _need(token in {" IN (", " NOT IN ("}, "membership read spelling")
            self.take("syntax", "in_select", "SELECT ", original)

            def read_column():
                use = self.lexical[self.cursor][0]["subject"]
                _need(use["kind"] == "expression_block_use", "membership read use")
                _, scope = self.take("identifier", "in_column_scope", subject=use)
                _need(scope == f"e{use['position']}", "membership read alias")
                self.take("syntax", "in_column_qualifier", ".", use)
                return use, scope, *self.take("identifier", "in_column")

            (use, scope, column_token, column), column_cast = self.equality_side(
                original, read_column
            )
            collated.append(self.collate(original))
            zeros.append(self.canonical_zero(original))
            self.take("syntax", "in_from", " FROM ", original)
            producer = self.lexical[self.cursor][0]["subject"]
            inline = name = copied = None
            if self.peek() == "member_set_open":
                _need(
                    self.family == "mysql" and stores_tests(self.sql.decode()),
                    "a membership set requires the MySQL materialization switch",
                )
                _, opened = self.take("syntax", "member_set_open", subject=producer)
                _, name = self.take("identifier", "in_reference", subject=producer)
                _, closed = self.take("syntax", "member_set_close", subject=producer)
                _need(
                    (opened, closed)
                    in {
                        ("(SELECT DISTINCT * FROM ", ")"),
                        ("(SELECT * FROM ", " GROUP BY 1 HAVING COUNT(*) > 0)"),
                    },
                    "a membership set holds each value once",
                )
                source_body = self.row_ctes.get(name)
                _need(
                    source_body is not None
                    and len(source_body["outgoing"]) == 1
                    and source_body["outgoing"][0]["realization"]["tag"] == "Int",
                    "a membership set holds one integer column",
                )
                copied = False
            elif self.peek() == "inline_open":
                # Phase70 S14: a let with capture lines read by `in`.
                source_body, inline = self.test_inline_read(producer, original)
            else:
                name, copied = self.read_cte("in_reference", producer)
                source_body = self.row_ctes.get(name)
            _need(
                source_body is not None
                and source_body["block"] == producer
                and source_body["projection"]
                and len(source_body["outgoing"]) == 1
                and column == source_body["outgoing"][0]["name"]
                and column_token["subject"] == source_body["outgoing"][0]["terminal"],
                "a membership read compares with the one column of a complete "
                "definition terminal",
            )
            assert source_body is not None
            self.open_tests.pop()
            self.take("syntax", "in_alias", " AS ", use)
            _, alias = self.take("identifier", "in_scope", subject=use)
            _need(alias == scope, "membership read scope")
            if inline is None:
                self.copy_columns(name, copied)
            closing = ")) <> 0)" if compared else "))"
            closed, _ = self.take("syntax", "in_close", closing, original)
            if compared:
                self.compared_tests.append(original)
            if not test["reads_row"]:
                self.rowless_tests.append(original)
            self.expected_ranges.append(
                ("relation_membership", original, start, closed["end"])
            )
            return {
                "kind": "relation_membership",
                "expression": original,
                "negated": token == " NOT IN (",
                "operands": [operand],
                "zeros": zeros,
                "casts": [operand_cast, column_cast],
                "column": source_body["outgoing"][0]["realization"],
                "collated": collated,
                "inline": inline,
            }
        _need(role in {"binary_open", "comparison_open"}, "row expression node")
        self.take("syntax", role, "(", original)
        widened = left_cast = right_cast = decimal = False
        zeros, casts, collated = None, [None, None], [False]
        if role == "comparison_open":
            operator_role = "comparison_operator"
            pair, token, zeros, collated = self.compared_pair(
                original,
                operator_role,
                lambda _: self.tested_operand(block, port_kind, original),
            )
            (left, right), casts = map(list, zip(*pair, strict=True))
        else:
            left, left_cast = self.null_cast_operand(block, port_kind, original)
            if not left_cast:
                left, widened = self.widened_operand(block, port_kind, original)
            operator_role = self.peek()
            _, token = self.take("syntax", operator_role, subject=original)
            right, right_cast, decimal = self.right_operand(block, port_kind, original)
        if operator_role == "comparison_operator" and token in {" LIKE ", " NOT LIKE "}:
            self.take("syntax", "comparison_escape", " ESCAPE '!'", original)
        closing = "binary_close" if role == "binary_open" else "comparison_close"
        closed, _ = self.take("syntax", closing, ")", original)
        if operator_role == "arithmetic_operator":
            _need(
                role == "binary_open"
                and (
                    token in self.ARITHMETIC_TOKENS
                    # MySQL's integer division, bare in the test of a guard or by a
                    # literal.
                    or self.family == "mysql"
                    and token == " DIV "
                    and decimal is not _unchecked_divisor(right, token)
                    and (self.in_guard_test or not decimal)
                ),
                "operator",
            )
            kind, enclosure = "arithmetic", "binary"
        elif operator_role == "logical_operator":
            _need(role == "binary_open" and token in self.LOGICAL_TOKENS, "operator")
            kind, enclosure = "logical", "binary"
        else:
            _need(role == "comparison_open" and operator_role == "comparison_operator")
            if token in {" LIKE ", " NOT LIKE "}:
                pass
            else:
                _need(token in self.COMPARISON_TOKENS, "operator")
            kind, enclosure = "comparison", "comparison"
        _need(kind == "comparison" or not any(collated), "operand collation")
        _need(not decimal or token == " DIV ", "decimal divisor")
        _need(not widened or kind == "arithmetic", "int8 widening")
        _need(not widened or self.family != "mysql" or token == " % ", "remainder cast")
        _need(kind == "arithmetic" or not (left_cast or right_cast), "typed NULL cast")
        self.expected_ranges.append((enclosure, original, start, closed["end"]))
        return {
            "kind": kind,
            "expression": original,
            "operator": token,
            "operands": [left, right],
            **({"collated": collated} if kind == "comparison" else {}),
            "widened": widened,
            "null_casts": [left_cast, right_cast],
            **({"zeros": zeros} if kind == "comparison" else {}),
            "casts": casts,
        }

    def parsed_terminals(self, node):
        """The terminal of every stage read in one parsed value, in preorder."""
        if node["kind"] == "reference":
            return [node["terminal"]]
        return [
            terminal
            for operand in node.get("operands", ())
            for terminal in self.parsed_terminals(operand)
        ]

    def decimal_digits(self, item):
        """The (precision, scale) of one exact number: a Decimal's own, the written
        digits of an Int literal, and 19 for every other Int, a constant's included."""
        if item.get("null"):
            return 0, 0
        if item["tag"] == "Decimal":
            domain = item["domain"]
            digits = {key: domain.get(key) for key in ("precision", "scale")}
            kind = "pg_numeric" if self.family == "postgres" else "my_decimal"
            _need(
                all(type(value) is int for value in digits.values())
                and domain == {"kind": "decimal", **digits}
                and item["storage"] == {"kind": kind, **digits},
                "Decimal carrier",
            )
            return digits["precision"], digits["scale"]
        _need(item["tag"] == "Int", "exact number")
        literal = item.get("value")
        if literal is None or literal["value"] in self.declared_ints:
            return 19, 0
        return len(str(abs(literal["value"]))), 0

    def mysql_words(self, operator, operands):
        """The words of nine digits that MySQL computes in: a source column has its
        declared integer digits in a product and no more words than its value needs
        in a sum; any other value has whole words, one more where a sum could carry."""
        factors, summed, places = 0, 0, []
        for item in operands:
            precision, scale = self.decimal_digits(item)
            read = item.get("read")
            places.append(scale)
            decimal = item["tag"] == "Decimal"
            whole = -(-(precision - scale + decimal) // 9)
            if decimal and read and read["field"] is not None:
                factors += precision - scale
            else:
                factors += 9 * whole
                summed = max(summed, whole)
        if operator == " * ":
            return -(-factors // 9) + sum(-(-scale // 9) for scale in places)
        return summed - (-max(places) // 9)

    def plain_texts(self, node, operands):
        """PostgreSQL writes no COLLATE after a Text literal of a comparison whose
        other values give the collation: any one for an equality, and for an order
        one that sorts by code points.
        """
        operator = node.get("operator")
        equality = node["kind"] == "membership" or operator in {" = ", " <> "}
        order = node["kind"] == "between" or operator in {" < ", " <= ", " > ", " >= "}
        pairs = list(zip(node.get("operands", ()), operands, strict=False))
        beside = [
            item["tag"] == "Text" and item["domain"]["collation"]
            for child, item in pairs
            if child["kind"] != "constant"
        ]
        given = equality or order and set(beside) <= CODE_POINT_COLLATIONS
        plain = self.family == "postgres" and given and beside and all(beside)
        for child, item in pairs:
            literal = item.get("value") if child["kind"] == "constant" else None
            if literal and literal["tag"] == "Text" and literal["value"] is not None:
                _need(
                    literal["civil"] or literal.get("plain", False) == bool(plain),
                    "text literal collation",
                )

    def decimal_conversion(self, node, result, operands):
        """The conversion of one resolved operation, which fails where a value may
        not fit its type. Arithmetic that other arithmetic reads is exact without
        one and has it only for that failure. PostgreSQL computes every other one
        exactly too: without its conversion it is `untyped`, and so is what hands
        it on; no result of the statement is.
        """
        handed = any(item.get("untyped") for item in operands)
        if handed and result["tag"] == "Decimal":
            result["untyped"] = node.get("decimal_cast") is None
        else:
            _need(
                not handed or result["tag"] in {"Bool", "Int", "Float"},
                "a value that shows an operand without its type",
            )
        cast = node.get("decimal_cast")
        checked = result.get("checked_decimal")
        if node.get("unwritten"):
            return
        same = result.pop("decimal_same", False)
        bare = node["kind"] == "arithmetic" and node.get("inner")
        bare = bare and not (checked or node.get("recipe"))
        if checked is None or bare or same:
            _need(cast is None, "repeated Decimal conversion")
            return
        if cast is None and not checked and node["kind"] != "cast":
            _need(self.family == "postgres", "Decimal conversion")
            result["untyped"] = True
            return
        precision, scale = self.decimal_digits(result)
        if self.family == "postgres":
            close = f" AS pg_catalog.numeric({precision}, {scale}))"
        elif checked:
            returning = f"RETURNING DECIMAL({precision},{scale}) ERROR ON ERROR"
            close = f" AS JSON), _utf8mb4'$' {returning})"
        else:
            close = f" AS DECIMAL({precision},{scale}))"
        guarded = self.family == "mysql" and checked
        _need(cast == (guarded, close), "Decimal conversion")

    def left_out_column(self, column):
        """What a column is in a row that an outer JOIN leaves out, without and with the
        LIMITs that store a relation: "null", another "value", or None where MySQL can fail
        to compute it. Only a value that MySQL computes where it is read is no "null"."""
        if not column.get("value", False):
            return ("null", "null")
        # A relation read has no entry of its own.
        plain, limited = column.get("left_out") or (None, None)
        return (plain, "null" if column.get("limited", False) else limited)

    def raises_column(self, column):
        """Whether MySQL computes a column where it is read by SQL with a failure of Pietto's."""
        return column.get("value", False) and column.get("raises", False)

    def never_none_operation(self, node, operands):
        """`never_none` of an operation over its resolved operands."""
        found = [item.get("never_none", item["nullable"] is False) for item in operands]
        name = node["name"] if node["kind"] == "scalar_call" else node["kind"]
        if name in {"null_test", "same_value", "now"}:
            return True
        if name == "coalesce":
            return any(found)
        if name == "conditional":
            return found[0] and found[2]
        return name != "nullif" and all(found)

    @staticmethod
    def known_number(node, parts, nulls):
        """What an operation gives for the numbers among its parts, None for any other."""
        numbers = [part for part in parts if type(part) in {int, float}]
        if node["kind"] == "scalar_call" and node["name"] == "coalesce":
            first = next(
                (part for part, null in zip(parts, nulls, strict=True) if not null),
                None,
            )
            return first if type(first) in {int, float} else None
        if len(numbers) != len(parts):
            return None
        match node["kind"], node.get("operator"), numbers:
            case "sign", "-", [number]:
                return -number
            case "sign", "+", [number]:
                return number
            case "arithmetic", " + ", [left, right]:
                return left + right
            case "arithmetic", " - ", [left, right]:
                return left - right
            # A product of fractions could be too small for a Float.
            case "arithmetic", " * ", [left, right] if left % 1 == right % 1 == 0:
                return left * right
        return None

    def left_out(self, node, result, operands, limits):
        """`left_out_column` of an operation over its resolved operands: a number where a
        literal or `coalesce` gives one, and no `+`, `-` or `*` of such can fail."""
        parts = [item.get("left_out", (None, None))[limits] for item in operands]
        if None in parts:
            return None
        nulls = [part == "null" for part in parts]
        null = null_result(node, nulls, mysql_tag=result["tag"])
        if null:
            return "null"
        number = None
        if result["tag"] in {"Int", "Float"}:
            number = self.known_number(node, parts, nulls)
        if number is not None and abs(number) <= 2**53:
            return number
        # The least Int has no quotient by -1, which a literal divisor leaves unguarded.
        least = node.get("operator") == " DIV " and all(
            low <= bound <= high
            for bound, (low, high) in zip(
                (I64_MIN, -1), map(self.row_interval, operands), strict=True
            )
        )
        fails = (
            least
            or node.get("guarded") is True
            or result.get("checked")
            or result.get("checked_binary64")
            or result.get("checked_decimal")
        )
        return None if fails else "value"

    def row_resolve(
        self,
        node,
        incoming,
        alias,
        owner,
        scopes=None,
        context=None,
        operand=False,
    ):
        """Realize one parsed value against its own immediate columns.

        `scopes` names the per-alias pre-match inputs of one JOIN; without it the
        value reads this stage body's single immediate scan. `operand`: the value
        is an operand, whose node checks it when it is a civil literal.
        """
        if node["kind"] == "constant":
            value = node["value"]
            if value["value"] is None:
                if not node.get("duplicate"):
                    for kind, subject, tag in value["requirements"]:
                        self.row_generated.append(
                            (
                                kind,
                                subject,
                                "R04",
                                self.row_node_premises(tag, (), kind),
                                "checked",
                            )
                        )
                        self.row_rules[subject["position"]] = "R04"
                return {
                    "tag": value["tag"],
                    "storage": None,
                    "nullable": True,
                    "domain": None,
                    "null": True,
                    "root": value["expression"],
                    "value": value,
                    "left_out": ("value", "value"),
                }
            civil = value["civil"]
            realization = (
                {"tag": value["tag"], **self.value_representation(value)}
                if civil is None
                else {"tag": civil, "nullable": False, **self.civil_carrier(civil)}
            )
            _need(civil is None or operand, "civil literal outside a test")
            _need(
                not value.get("plain") or operand, "text literal without its collation"
            )
            if value["tag"] == "Int":
                _need(type(value["value"]) is int, "Int literal proof")
                realization["proven_int_range"] = (value["value"], value["value"])
                if _reads_slot(node):
                    realization["varies"] = True
            if not node.get("duplicate"):
                for kind, subject, tag in value["requirements"]:
                    self.row_generated.append(
                        (
                            kind,
                            subject,
                            "R04",
                            self.row_node_premises(tag, (), kind),
                            "checked",
                        )
                    )
                    self.row_rules[subject["position"]] = "R04"
            return {
                **realization,
                "root": value["expression"],
                "value": value,
                "left_out": (_whole(value),) * 2,
            }
        if node["kind"] == "reference" and node.get("frame") is not None:
            # S6: one column of the row an enclosing `any` read scans.
            matches = [
                c
                for c in node["frame"]["columns"]
                if c["name"] == node["name"] and c["terminal"] == node["terminal"]
            ]
            _need(
                len(matches) == 1 and node["port"] == node["terminal"],
                "an existence predicate reads one column of its own row",
            )
            read = matches[0]
            _need(self.source_within(node["expression"], owner))
            if not node.get("duplicate"):
                self.row_generated.append(
                    (
                        "reference",
                        node["expression"],
                        "R05",
                        self.row_node_premises(
                            read["realization"]["tag"], (), "reference"
                        ),
                        (
                            "reference",
                            self.row_block[0] if context is None else context,
                            node["expression"],
                        ),
                    )
                )
            self.row_rules[node["expression"]["position"]] = "R01"
            return {
                **read["realization"],
                "root": node["expression"],
                "read": read,
                "untyped": read.get("untyped", False),
                "strict": read["realization"]["nullable"] is not True,
                "proof": read["realization"]["nullable"] is False,
            }
        if node["kind"] == "reference":
            if scopes is None:
                _need(node["alias"] == alias, "stage reference scope")
                visible = incoming
            else:
                item = scopes.get(node["alias"])
                _need(
                    item is not None,
                    "a matching reference must read one of this JOIN's own inputs",
                )
                assert item is not None
                visible = item["columns"]
            matches = [
                c
                for c in visible
                if c["name"] == node["name"] and c["terminal"] == node["terminal"]
            ]
            _need(len(matches) == 1, "reference outside the immediate stage scope")
            read = matches[0]
            key = encoded(node["port"]).decode()
            _need(
                self.row_port_reads.setdefault(key, read) is read,
                "stage port binding drift",
            )
            _need(self.source_within(node["expression"], owner))
            if not node.get("duplicate"):
                self.row_generated.append(
                    (
                        "reference",
                        node["expression"],
                        "R05",
                        self.row_node_premises(
                            read["realization"]["tag"], (), "reference"
                        ),
                        (
                            "reference",
                            self.row_block[0] if context is None else context,
                            node["expression"],
                        ),
                    )
                )
            self.row_rules[node["expression"]["position"]] = "R01"
            return {
                **self.averaged_read(node, read["realization"]),
                "root": node["expression"],
                "read": read,
                "untyped": read.get("untyped", False),
                "literal": read.get("literal"),
                "derived": read.get("derived"),
                "strict": read.get("strict", False)
                or read["realization"]["nullable"] is not True,
                "proof": read.get("proof", False)
                or read["realization"]["nullable"] is False,
                "left_out": self.left_out_column(read),
                "raises": self.raises_column(read),
                "never_none": self.never_none(read),
            }
        if node["kind"] == "capture":
            _need(bool(self.capture_frames), "a captured field outside its reading row")
            frame = self.capture_frames[-1]
            _need(node["alias"] == frame["alias"], "captured reference scope")
            matches = [
                c
                for c in frame["incoming"]
                if c["name"] == node["name"] and c["terminal"] == node["terminal"]
            ]
            _need(len(matches) == 1, "captured reference outside its reading row")
            read = matches[0]
            _need(self.source_within(node["expression"], owner))
            if not node.get("duplicate"):
                # Like an existence read, the public subject is its own record.
                self.row_generated.append(
                    (
                        "capture",
                        ("opaque", "capture"),
                        "R11",
                        self.row_node_premises(
                            read["realization"]["tag"], (), "capture"
                        ),
                        None,
                    )
                )
            self.row_rules[node["expression"]["position"]] = "R01"
            # The row around is there, and a computed value of it can fail.
            field = (
                read.get("field") is not None
                and read.get("source_port") is not None
                and read.get("literal") is None
                and read.get("origin") is None
            )
            return {
                **read["realization"],
                "root": node["expression"],
                "strict": read["realization"]["nullable"] is not True,
                "left_out": ("value" if field else None,) * 2,
            }
        original = node["expression"]
        if node["kind"] == "exists":
            # Existence is never NULL; the read keeps its own block use.
            _need(self.source_within(original, owner))
            self.row_generated.append(
                (
                    "exists",
                    ("opaque", "exists"),
                    "R11",
                    self.row_node_premises("Bool", (), "exists"),
                    None,
                )
            )
            self.row_generated.extend(node.get("inline") or ())
            correlated = node.get("correlated")
            if correlated is not None:
                scan = correlated["scan"]
                if scan is not None:
                    index = scan["index"]
                    self.row_generated.append(
                        ("qualified_scan", None, "R01", ("scan", index), None)
                    )
                    self.row_generated.extend(
                        (
                            "source_representation",
                            None,
                            "R02",
                            ("field", index, field["ordinal"]),
                            None,
                        )
                        for field in scan["description"]["fields"]
                    )
                predicate = self.row_resolve(
                    correlated["predicate"], incoming, alias, owner, scopes, context
                )
                _need(
                    predicate["tag"] == "Bool"
                    and predicate["domain"]["kind"] == "bool01",
                    "an existence predicate is a Boolean value",
                )
            self.row_rules[original["position"]] = "R11"
            return {
                **self.row_bool(False),
                "root": original,
                "operands": [],
                "kind": "exists",
                "strict": True,
            }
        if node["kind"] == "scalar":
            # The read column's own carrier, NULL when its producer has no row.
            _need(self.source_within(original, owner))
            realization = {**node["read"]["realization"], "nullable": True}
            self.row_generated.append(
                (
                    "scalar",
                    ("opaque", "scalar"),
                    "R11",
                    self.row_node_premises(realization["tag"], (), "scalar"),
                    None,
                )
            )
            self.row_generated.extend(node.get("inline") or ())
            self.row_rules[original["position"]] = "R11"
            return {
                **realization,
                "root": original,
                "operands": [],
                "kind": "scalar",
                "strict": False,
                "untyped": node["read"].get("untyped", False),
            }
        if node["kind"] == "relation_membership":
            # Three-valued membership is nullable; the read precedes its operand.
            _need(self.source_within(original, owner))
            slot = len(self.row_generated)
            self.row_generated.append(None)
            # An inline let's obligations follow the read's, before its value's.
            self.row_generated.extend(node.get("inline") or ())
            left = self.row_resolve(
                node["operands"][0], incoming, alias, owner, scopes, context
            )
            column = node["column"]
            constant = node["operands"][0]["kind"] in {"constant", "parameter"}
            self.text_equality([None if constant else left, column], node["collated"])

            def text_carrier(item):
                # The family's one admitted Text profile at any width its
                # storage holds: the widths of the two sides may differ.
                domain, storage = item["domain"], item["storage"]
                width = domain.get("max_characters")
                return (
                    set(domain)
                    == {"kind", "max_characters", "encoding", "collation", "padding"}
                    and domain["kind"] == "text"
                    and type(width) is int
                    and 0 <= width
                    and (self.family == "postgres" or width <= 16383)
                    and (domain["encoding"], domain["collation"], domain["padding"])
                    == (
                        ("UTF8", "C", "NO PAD")
                        if self.family == "postgres"
                        else ("utf8mb4", "utf8mb4_0900_bin", "NO PAD")
                    )
                    and (
                        storage == {"kind": "pg_text"}
                        if self.family == "postgres"
                        else storage == {"kind": "my_utf8mb4_text"}
                        or storage.get("kind") == "my_varchar"
                        and type(storage.get("length")) is int
                        and width <= storage["length"] <= 16383
                    )
                )

            # The product's carrier rule (`_membership_carrier_matches`): one
            # tag; Int ranges, Bool 0/1 values, one Text profile, or one
            # identical carrier otherwise.
            self.equality_casts((left, column), node["casts"])
            _need(
                left["tag"] == column["tag"]
                and (
                    left.get("null")
                    or left["tag"] == "Decimal"
                    and all(map(self.decimal_digits, (left, column)))
                    or left["tag"] == "Int"
                    and left["storage"]["kind"] in self.INT_BITS
                    and column["storage"]["kind"] in self.INT_BITS
                    and left["domain"]["kind"]
                    == column["domain"]["kind"]
                    == "int_range"
                    or left["tag"] == "Bool"
                    and left["domain"] == column["domain"] == {"kind": "bool01"}
                    or left["tag"] == "Text"
                    and text_carrier(left)
                    and text_carrier(column)
                    or left["tag"] != "Text"
                    and left["storage"] == column["storage"]
                    and left["domain"] == column["domain"]
                ),
                "membership read carrier",
            )
            if reads_column(node["operands"][0]) and left["nullable"]:
                self.equated.add(left["tag"])
            zeroed = self.family == "mysql" and left["tag"] == "Float"
            _need(node["zeros"] == [zeroed] * 2, "membership read canonical zeros")
            self.row_generated[slot] = (
                "relation_membership",
                ("opaque", "relation_membership"),
                "R11",
                self.row_node_premises(
                    "Bool", (left["tag"], column["tag"]), "relation_membership"
                ),
                None,
            )
            self.row_rules[original["position"]] = "R11"
            return {
                **self.row_bool(True),
                "root": original,
                "operands": [left["root"]],
                "kind": "relation_membership",
                "strict": False,
            }
        kind = "arithmetic" if node["kind"] == "sign" else node["kind"]
        rule = "R06" if kind in {"logical", "not"} else "R05"
        # One requirement per node in exact rendering order: the node, then the
        # nodes of each operand, so the slot is reserved before descending.
        slot = len(self.row_generated)
        self.row_generated.append(None)
        order = (
            (1, 0, 2) if node["kind"] == "conditional" else range(len(node["operands"]))
        )
        resolved_operands = {}
        if (
            self.having_context[0] is not None
            and not node.get("unwritten")
            and self.within(self.cause(original), self.cause(self.having_context[0][0]))
        ):
            # An argument that a rounded quotient takes with it has no token.
            authored = [
                reference
                for child in node["operands"]
                if (reference := self.node_expression(child)) is None
                or (reference["kind"], reference["position"]) in self.provenance
            ]
            siblings = tuple(
                self.cause(reference)
                for reference in authored
                if reference is not None
                and self.within(
                    self.cause(reference), self.cause(self.having_context[0][0])
                )
            )
            for position, reference in enumerate(authored):
                if reference is not None and not self.within(
                    self.cause(reference), self.cause(self.having_context[0][0])
                ):
                    self.having_uses.append(
                        (
                            reference,
                            self.having_context[0],
                            original,
                            position,
                            siblings,
                        )
                    )
        for position in order:
            joined = bool(node.get("recipe") or node.get("unwritten"))
            node["operands"][position].update(
                inner=node["kind"] == "arithmetic" and not joined, taken=joined
            )
            resolved_operands[position] = self.row_resolve(
                node["operands"][position],
                incoming,
                alias,
                owner,
                scopes,
                context,
                operand=True,
            )
        operands = [
            resolved_operands[position] for position in range(len(node["operands"]))
        ]
        self.civil_operands(node, operands)
        self.float_operands(node, operands)
        tags = tuple(item["tag"] for item in operands)
        if "zeros" in node:
            self.float_equality(node, "Float" if "Float" in tags else tags[0])
        # Upstream NULL evidence is preserved, never strengthened here: an operator
        # result is not independently derivable, so it stays None and only a claim
        # of NON_NULL over a nullable operand is rejected later.
        strict = all(o.get("strict", o["nullable"] is False) for o in operands)
        nullable = None
        carrier = next((item for item in operands if not item.get("null")), None)

        def compatible(left, right):
            if left["tag"] == right["tag"] == "Int" and not (
                left.get("null") or right.get("null")
            ):
                return (
                    left["storage"]["kind"] in self.INT_BITS
                    and right["storage"]["kind"] in self.INT_BITS
                    and left["domain"]["kind"] == right["domain"]["kind"] == "int_range"
                    and left.get("proven_int_range") is not None
                    and right.get("proven_int_range") is not None
                )
            return left["tag"] == right["tag"] and (
                left.get("null")
                or right.get("null")
                or (
                    left["storage"] == right["storage"]
                    and left["domain"] == right["domain"]
                )
            )

        def exact_numbers(values):
            """Decimals and Ints compare by their values, whatever their digits."""
            concrete = [item for item in values if not item.get("null")]
            return any(item["tag"] == "Decimal" for item in concrete) and all(
                item["tag"] == "Int"
                and self.row_interval(item)
                or item["tag"] == "Decimal"
                and self.decimal_digits(item)
                for item in concrete
            )

        def civil_pair(left, right):
            return {left["tag"], right["tag"]} == {"Date", "Timestamp"} and all(
                {key: item[key] for key in ("storage", "domain")}
                == self.civil_carrier(item["tag"])
                for item in (left, right)
            )

        def membership_matches(first, value):
            if value.get("null"):
                return value["tag"] == first["tag"]
            if value["tag"] != first["tag"]:
                return False
            if first["tag"] == "Int":
                return (
                    first["storage"]["kind"] in self.INT_BITS
                    and value["storage"]["kind"] in self.INT_BITS
                    and first["domain"]["kind"]
                    == value["domain"]["kind"]
                    == "int_range"
                )
            if first["tag"] == "Text":
                try:
                    text_carrier_result((first, value))
                except ValueError:
                    return False
                return True
            if first["tag"] == "Bool":
                return first["domain"] == value["domain"] == {"kind": "bool01"} and (
                    first["storage"] == value["storage"] == {"kind": "pg_bool"}
                    or self.family == "mysql"
                    and first["storage"]
                    in ({"kind": "my_bool01"}, {"kind": "my_signed_bool"})
                    and value["storage"]
                    in ({"kind": "my_bool01"}, {"kind": "my_signed_bool"})
                )
            if value["storage"] != first["storage"]:
                return False
            if first["tag"] == "Float":
                return (
                    first["domain"]
                    == value["domain"]
                    == {"kind": "finite_float", "format": "binary64"}
                )
            return first["domain"] == value["domain"]

        def text_result(value, maximum=None):
            _need(value["tag"] == "Text" and not value.get("null"), "Text operand")
            domain = dict(value["domain"])
            storage = dict(value["storage"])
            source_maximum = domain.get("max_characters")
            _need(
                type(source_maximum) is int and source_maximum >= 0, "Text source bound"
            )
            if maximum is not None:
                _need(type(maximum) is int and maximum >= 0, "Text result bound")
            if self.family == "postgres":
                _need(storage == {"kind": "pg_text"}, "Text storage")
            else:
                _need(
                    storage == {"kind": "my_utf8mb4_text"}
                    or (
                        storage.get("kind") == "my_varchar"
                        and type(storage.get("length")) is int
                        and source_maximum <= storage["length"] <= 16383
                    ),
                    "Text storage",
                )
            if maximum is not None:
                domain["max_characters"] = maximum
            if self.family == "mysql":
                width = domain["max_characters"]
                _need(width <= 16_777_216, "Text result bound")
                storage = (
                    {"kind": "my_varchar", "length": width}
                    if width <= 16383
                    else {"kind": "my_utf8mb4_text"}
                )
            return {
                "tag": "Text",
                "storage": storage,
                "nullable": nullable,
                "domain": domain,
            }

        def grown_text_cast(bound):
            # MySQL types a CONCAT, and a REPLACE that can grow, too short: only
            # those cast their value to its bound.
            _need(
                node.get("text_cast")
                == (
                    f") AS CHAR({bound}) CHARACTER SET utf8mb4)"
                    " COLLATE utf8mb4_0900_bin"
                    if self.family == "mysql" and bound is not None
                    else None
                ),
                "grown text cast",
            )

        def text_carrier_result(values, maximum=None):
            concrete = [item for item in values if not item.get("null")]
            _need(
                bool(concrete) and all(item["tag"] == "Text" for item in concrete),
                "Text carrier",
            )
            profile = tuple(
                concrete[0]["domain"].get(key)
                for key in ("encoding", "collation", "padding")
            )
            widths = []
            for item in concrete:
                domain, storage = item["domain"], item["storage"]
                width = domain.get("max_characters")
                _need(
                    domain.get("kind") == "text"
                    and type(width) is int
                    and width >= 0
                    and tuple(
                        domain.get(key) for key in ("encoding", "collation", "padding")
                    )
                    == profile,
                    "Text carrier domain",
                )
                if self.family == "postgres":
                    _need(storage == {"kind": "pg_text"}, "Text carrier storage")
                else:
                    _need(
                        storage == {"kind": "my_utf8mb4_text"}
                        or (
                            storage.get("kind") == "my_varchar"
                            and type(storage.get("length")) is int
                            and width <= storage["length"] <= 16383
                        ),
                        "Text carrier storage",
                    )
                widths.append(width)
            return text_result(concrete[0], max(widths) if maximum is None else maximum)

        def int_carrier_result(values):
            concrete = [item for item in values if not item.get("null")]
            _need(
                bool(concrete) and all(item["tag"] == "Int" for item in concrete),
                "Int carrier",
            )
            bounds = [self.row_interval(item) for item in concrete]
            return self.row_int(
                concrete,
                min(low for low, _ in bounds),
                max(high for _, high in bounds),
                nullable,
            )

        def bool_carrier_result(values):
            concrete = [item for item in values if not item.get("null")]
            _need(
                bool(concrete)
                and all(
                    item["tag"] == "Bool" and item["domain"] == {"kind": "bool01"}
                    for item in concrete
                ),
                "Bool carrier",
            )
            if self.family == "postgres":
                _need(
                    all(item["storage"] == {"kind": "pg_bool"} for item in concrete),
                    "Bool carrier storage",
                )
            else:
                _need(
                    all(
                        item["storage"]
                        in ({"kind": "my_bool01"}, {"kind": "my_signed_bool"})
                        for item in concrete
                    ),
                    "Bool carrier storage",
                )
            return self.row_bool(nullable)

        def decimal_branches(values):
            digits = [self.decimal_digits(item) for item in values]
            result = self.decimal_result(
                max(precision - scale for precision, scale in digits),
                max(scale for _, scale in digits),
                digits,
                nullable,
            )
            own = (result["domain"]["precision"], result["domain"]["scale"])
            # A value of exactly this type needs no conversion, and no other does.
            result["decimal_same"] = all(
                item.get("null")
                or item["tag"] == "Decimal"
                and self.decimal_digits(item) == own
                for item in values
            )
            return result

        def static_literal(value):
            literal = value.get("value") or value.get("literal")
            return None if literal is None else literal.get("value")

        def fraction_written(fraction, places, mode=HALF_AWAY):
            """One rounded fraction: its type, and its SQL where it is written."""
            result, places = self.fraction_result(fraction, places, mode, nullable)
            if node.get("unwritten"):
                result["fraction"] = fraction
            else:
                text = self.fraction_text(fraction, places, mode)
                _need(node.get("recipe") == text, "Decimal fraction SQL")
            result["checked_division"] = self.zero_divisor(fraction)
            return result

        def columns(first, second):
            """The types of two operands that are columns."""
            read = all(reads_column(node["operands"][i]) for i in (first, second))
            return {operands[i]["tag"] for i in (first, second)} if read else set()

        def equate(first, second):
            if operands[first]["nullable"] or operands[second]["nullable"]:
                self.equated |= columns(first, second)

        def comparison_pair(left, right, operator):
            if left["tag"] == "Bytes":
                _need(
                    operator in {" = ", " <> "} and right["tag"] == "Bytes",
                    "binary equality pair",
                )
            elif left["tag"] == "UUID":
                # Q3: a UUID orders by its unsigned big-endian bytes: the
                # PostgreSQL uuid order and the MySQL BINARY(16) order.
                _need(
                    operator in self.COMPARISON_TOKENS and compatible(left, right),
                    "uuid comparison pair",
                )
            elif left["tag"] in {"Timestamp", "Date"}:
                # One temporal carrier orders by its exact instant or day, a Date
                # beside a Timestamp by the midnight that begins it.
                _need(
                    operator in self.COMPARISON_TOKENS
                    and (compatible(left, right) or civil_pair(left, right)),
                    "temporal comparison pair",
                )
            elif exact_numbers((left, right)):
                _need(operator in self.COMPARISON_TOKENS, "decimal comparison pair")
            else:
                _need(
                    left["tag"] in self.COMPARABLE and left["tag"] == right["tag"],
                    "comparison type pair",
                )
            if left["tag"] == "Text":
                _need(
                    all(
                        left["domain"].get(k) == right["domain"].get(k) is not None
                        for k in ("encoding", "collation", "padding")
                    ),
                    "text comparison domain",
                )

        def scalar_result(name):
            if name == "now":
                # The statement's UTC start, never NULL.
                _need(
                    self.family in {"postgres", "mysql"} and not operands, "now carrier"
                )
                return {
                    "tag": "Timestamp",
                    "storage": {
                        "kind": "pg_timestamp"
                        if self.family == "postgres"
                        else "my_datetime",
                        "fractional_seconds": 6,
                    },
                    "nullable": False,
                    "domain": {"kind": "timestamp"},
                }
            if name == "round":
                _need(self.family in {"postgres", "mysql"}, "round family")
                value = operands[0]
                if value["tag"] == "Float":
                    kind = "pg_float8" if self.family == "postgres" else "my_double"
                    _need(
                        len(operands) == 1
                        and value["storage"] == {"kind": kind}
                        and value["domain"]
                        == {"kind": "finite_float", "format": "binary64"},
                        "Float round carrier",
                    )
                    return {
                        "tag": "Float",
                        "storage": {"kind": kind},
                        "nullable": nullable,
                        "domain": {"kind": "finite_float", "format": "binary64"},
                    }
                _need(value["tag"] == "Decimal", "Decimal round operand")
                if node.get("recipe"):
                    scale = 0 if len(operands) == 1 else static_literal(operands[1])
                    mode = (
                        HALF_AWAY if len(operands) < 3 else static_literal(operands[2])
                    )
                    _need(
                        len(operands) <= 3
                        and type(scale) is int
                        and -30 <= scale <= 30
                        and mode in ROUNDINGS,
                        "Decimal round arguments",
                    )
                    assert type(mode) is str
                    return fraction_written(
                        self.fraction_of(node, operands), scale, mode
                    )
                precision, places = self.decimal_digits(value)
                scale = 0 if len(operands) == 1 else static_literal(operands[1])
                _need(
                    len(operands) == 1
                    or (
                        operands[1]["tag"] == "Int"
                        and type(scale) is int
                        and -30 <= scale <= 30
                    ),
                    "Decimal round scale",
                )
                assert type(scale) is int
                # A dropped place can carry into one more integer digit.
                whole = precision - places + (scale < places)
                return self.decimal_result(
                    whole, max(scale, 0), [(precision, places)], nullable
                )
            if name == "date_trunc":
                _need(
                    self.family == "postgres" and len(operands) == 2,
                    "date_trunc family",
                )
                unit, temporal = operands
                value = static_literal(unit)
                _need(
                    unit["tag"] == "Text" and type(value) is str,
                    "date_trunc unit literal",
                )
                if temporal["tag"] == "Date":
                    _need(
                        value in {"year", "month", "day"}
                        and temporal["storage"] == {"kind": "pg_date"}
                        and temporal["domain"] == {"kind": "date"},
                        "date_trunc Date carrier",
                    )
                    return {
                        "tag": "Date",
                        "storage": {"kind": "pg_date"},
                        "nullable": nullable,
                        "domain": {"kind": "date"},
                    }
                _need(
                    value in {"year", "month", "day", "hour", "minute"}
                    and temporal["tag"] == "Timestamp"
                    and temporal["storage"]
                    == {"kind": "pg_timestamp", "fractional_seconds": 6}
                    and temporal["domain"] == {"kind": "timestamp"},
                    "date_trunc Timestamp carrier",
                )
                return {
                    "tag": "Timestamp",
                    "storage": {"kind": "pg_timestamp", "fractional_seconds": 6},
                    "nullable": nullable,
                    "domain": {"kind": "timestamp"},
                }
            if name in {"lower", "upper", "trim"} and len(operands) == 1:
                return text_result(operands[0])
            if (
                name == "len"
                and len(operands) == 1
                and operands[0]["tag"] == "Text"
                and not operands[0].get("null")
            ):
                maximum = operands[0]["domain"].get("max_characters")
                _need(type(maximum) is int and maximum >= 0, "Text length bound")
                return {
                    "tag": "Int",
                    "storage": {
                        "kind": "pg_int8" if self.family == "postgres" else "my_bigint"
                    },
                    "nullable": nullable,
                    "domain": {"kind": "int_range", "min": "0", "max": str(maximum)},
                    "proven_int_range": (-(1 << 63), (1 << 63) - 1),
                }
            if name == "substr" and len(operands) == 3:
                text, start, count = operands
                _need(
                    text["tag"] == "Text"
                    and count["tag"] == "Int"
                    and not text.get("null")
                    and not count.get("null"),
                    "substring operands",
                )
                start_bounds = self.row_interval(start)
                _, high = self.row_interval(count)
                _need(high >= 0, "substring count")
                if self.family == "postgres":
                    _need(
                        all(
                            -(1 << 31) <= bound <= (1 << 31) - 1
                            for bound in (*start_bounds, *self.row_interval(count))
                        ),
                        "substring index physical range",
                    )
                return text_result(text, min(text["domain"]["max_characters"], high))
            if name == "replace" and len(operands) == 3:
                text, needle, replacement = operands
                _need(
                    text["tag"] == "Text"
                    and not text.get("null")
                    and all(
                        item.get("null") or item["tag"] == "Text"
                        for item in (needle, replacement)
                    ),
                    "replace operands",
                )
                width = text["domain"]["max_characters"]
                bound = min(
                    width * max(1, replacement["domain"]["max_characters"]), _WIDEST
                )
                grown_text_cast(bound if bound > width else None)
                return text_carrier_result((text, needle, replacement), bound)
            if name == "concat" and len(operands) >= 2:
                _need(
                    all(item["tag"] == "Text" for item in operands), "concat operands"
                )
                bound = sum(
                    item["domain"]["max_characters"]
                    for item in operands
                    if not item.get("null")
                )
                bound = min(bound, _WIDEST)
                grown_text_cast(bound)
                return text_carrier_result(operands, bound)
            if name == "same_value":
                # NULL-safe equality of two values `==` compares: never NULL.
                _need(len(operands) == 2, "same_value arity")
                comparison_pair(operands[0], operands[1], " = ")
                if node["stand_ins"] is not None:
                    first, last = (NULL_STAND_INS[item["tag"]] for item in operands)
                    _need(
                        node["stand_ins"] == [f", {first}) = COALESCE(", f", {last}))"],
                        "null-safe key constants",
                    )
                # MySQL has no column to look up by where both operands take the zero, and no `<=>`
                # where the SQL has the equality of the two.
                if node["zeros"] is None and not node["restated"]:
                    self.same_values.append((columns(0, 1), node["coalesced"]))
                return self.row_bool(False)
            if (
                name in {"contains", "starts_with", "ends_with", "matches"}
                and len(operands) == 2
            ):
                _need(
                    operands[0]["tag"] == operands[1]["tag"] == "Text",
                    "Text predicate operands",
                )
                text_carrier_result(operands)
                return self.row_bool("unknown" if name == "matches" else nullable)
            # MySQL types a NULLIF of DATETIMEs or DATEs as VARCHAR: only that
            # call, and every such call, casts its text back to its type.
            _need(
                node.get("text_cast")
                == (
                    {
                        "Timestamp": ") AS CHAR) AS DATETIME(6))",
                        "Date": ") AS CHAR) AS DATE)",
                    }.get(carrier["tag"])
                    if name == "nullif"
                    and self.family == "mysql"
                    and carrier is not None
                    else None
                ),
                "nullif text cast",
            )
            # MySQL types a NULLIF as its first value, which a bare NULL is none of.
            _need(
                node.get("null_cast")
                == (
                    {"Bool": "Int"}.get(carrier["tag"], carrier["tag"])
                    if name == "nullif"
                    and self.family == "mysql"
                    and operands[0].get("null")
                    and carrier is not None
                    and carrier["tag"] in {"Bool", "Int", "Decimal", "Float", "Text"}
                    else None
                ),
                "nullif NULL cast",
            )
            if name in {"coalesce", "nullif"}:
                _need(
                    (name == "coalesce" and len(operands) >= 2)
                    or (name == "nullif" and len(operands) == 2),
                    "coalesce/nullif arity",
                )
                if exact_numbers(operands):
                    return decimal_branches(operands)
                if carrier is not None and carrier["tag"] == "Text":
                    _need(
                        all(
                            item.get("null") or item["tag"] == "Text"
                            for item in operands
                        ),
                        "coalesce/nullif Text operands",
                    )
                    return text_carrier_result(
                        operands,
                        None
                        if name == "coalesce"
                        else operands[0]["domain"].get("max_characters"),
                    )
                if carrier is not None and carrier["tag"] == "Int":
                    _need(
                        all(
                            item.get("null") or item["tag"] == "Int"
                            for item in operands
                        ),
                        "coalesce/nullif Int operands",
                    )
                    if name == "nullif":
                        _need(not operands[0].get("null"), "nullif Int lhs")
                        int_carrier_result(operands)
                        proof = operands[0].get("proven_int_range")
                        _need(proof is not None, "nullif Int proof")
                        return {
                            "tag": "Int",
                            "storage": operands[0]["storage"],
                            "nullable": nullable,
                            "domain": operands[0]["domain"],
                            "proven_int_range": proof,
                        }
                    return int_carrier_result(operands)
                if carrier is not None and carrier["tag"] == "Bool":
                    _need(
                        all(
                            item.get("null") or item["tag"] == "Bool"
                            for item in operands
                        ),
                        "coalesce/nullif Bool operands",
                    )
                    if name == "nullif":
                        _need(not operands[0].get("null"), "nullif Bool lhs")
                        bool_carrier_result(operands)
                        return {
                            "tag": "Bool",
                            "storage": operands[0]["storage"],
                            "nullable": nullable,
                            "domain": operands[0]["domain"],
                        }
                    return bool_carrier_result(operands)
                _need(
                    carrier is not None
                    and all(compatible(carrier, item) for item in operands),
                    "coalesce/nullif operands",
                )
                assert carrier is not None
                return {
                    "tag": carrier["tag"],
                    "storage": carrier["storage"],
                    "nullable": nullable,
                    "domain": carrier["domain"],
                }
            if name == "abs" and len(operands) == 1:
                _need(
                    operands[0]["tag"] in {"Int", "Float", "Decimal"}
                    or operands[0].get("null"),
                    "abs operand",
                )
                if operands[0].get("null"):
                    return operands[0]
                if operands[0]["tag"] == "Int":
                    low, high = self.row_interval(operands[0])
                    return self.row_int(
                        [operands[0]],
                        max(low, -high, 0),
                        max(-low, high),
                        nullable,
                        node.get("widened", False),
                        operation=True,
                    )
                return {
                    "tag": operands[0]["tag"],
                    "storage": operands[0]["storage"],
                    "nullable": nullable,
                    "domain": operands[0]["domain"],
                }
            if name == "sign" and len(operands) == 1:
                _need(operands[0]["tag"] in {"Int", "Decimal"}, "sign operand")
                return {
                    "tag": "Int",
                    "storage": {
                        "kind": "pg_int8"
                        if self.family == "postgres"
                        else "my_signed_int"
                    },
                    "nullable": nullable,
                    "domain": {"kind": "int_range", "min": "-1", "max": "1"},
                    "proven_int_range": (-1, 1),
                }
            if name == "date_of" and len(operands) == 1:
                value = operands[0]
                _need(
                    value["tag"] == "Timestamp"
                    and (
                        value.get("null")
                        or (
                            value["storage"]
                            == {
                                "kind": "pg_timestamp"
                                if self.family == "postgres"
                                else "my_datetime",
                                "fractional_seconds": 6,
                            }
                            and value["domain"] == {"kind": "timestamp"}
                        )
                    ),
                    "civil timestamp carrier",
                )
                return {
                    "tag": "Date",
                    "storage": {
                        "kind": "pg_date" if self.family == "postgres" else "my_date"
                    },
                    "nullable": nullable,
                    "domain": {"kind": "date"},
                }
            if (
                name in {"year", "month", "day", "hour", "minute"}
                and len(operands) == 1
            ):
                value = operands[0]
                _need(
                    (
                        value["tag"] == "Timestamp"
                        and value["storage"]
                        == {
                            "kind": "pg_timestamp"
                            if self.family == "postgres"
                            else "my_datetime",
                            "fractional_seconds": 6,
                        }
                        and value["domain"] == {"kind": "timestamp"}
                    )
                    or (
                        name in {"year", "month", "day"}
                        and value["tag"] == "Date"
                        and value["storage"]
                        == {
                            "kind": "pg_date"
                            if self.family == "postgres"
                            else "my_date"
                        }
                        and value["domain"] == {"kind": "date"}
                    ),
                    "civil timestamp carrier",
                )
                low, high = {
                    "year": (1000, 9999),
                    "month": (1, 12),
                    "day": (1, 31),
                    "hour": (0, 23),
                    "minute": (0, 59),
                }[name]
                return {
                    "tag": "Int",
                    "storage": {
                        "kind": "pg_int8"
                        if self.family == "postgres"
                        else "my_signed_int"
                    },
                    "nullable": nullable,
                    "domain": {"kind": "int_range", "min": str(low), "max": str(high)},
                    "proven_int_range": (low, high),
                }
            _need(False, "closed scalar call realization")
            raise AssertionError

        if node["kind"] == "sign":
            self.sign_of(node["opening"], operands[0]["tag"])
            if operands[0]["tag"] == "Decimal":
                _need(self.family in {"postgres", "mysql"}, "Decimal sign target")
                result = {
                    "tag": "Decimal",
                    "storage": operands[0]["storage"],
                    "domain": operands[0]["domain"],
                    "nullable": nullable,
                }
            elif operands[0]["tag"] == "Float":
                source = operands[0].get("float_value")
                if source is None and "value" in operands[0]:
                    source = operands[0]["value"]["value"]
                result = {
                    "tag": "Float",
                    "storage": {
                        "kind": "pg_float8"
                        if self.family == "postgres"
                        else "my_double"
                    },
                    "nullable": nullable,
                    "domain": {"kind": "finite_float", "format": "binary64"},
                }
                if source is None:
                    # E4: a float8 or DOUBLE sign over a finite value flips or
                    # keeps its sign bit exactly.
                    _need(
                        operands[0]["storage"]
                        == {
                            "kind": "pg_float8"
                            if self.family == "postgres"
                            else "my_double"
                        }
                        and (
                            operands[0]["domain"] == FINITE_FLOAT
                            # A window distribution, from 0 to 1.
                            or self.family == "postgres"
                            and operands[0]["domain"] == {"kind": "float64"}
                        ),
                        "finite Float literal/sign",
                    )
                else:
                    _need(
                        type(source) is float and math.isfinite(source),
                        "finite Float literal/sign",
                    )
                    assert type(source) is float
                    result["float_value"] = (
                        -source if node["operator"] == "-" else source
                    )
            else:
                low, high = self.row_interval(operands[0])
                if node["operator"] == "-":
                    low, high = -high, -low
                result = self.row_int(
                    [operands[0], operands[0]],
                    low,
                    high,
                    nullable,
                    node.get("widened", False),
                    operation=True,
                )
        elif node["kind"] == "arithmetic":
            if node.get("int_product"):
                (lo, hi), (first, last) = (
                    (I64_MIN, I64_MAX)
                    if item["tag"] == "Int" and item.get("varies")
                    else self.row_interval(item)
                    for item in operands
                )
                _need(
                    any(
                        lo <= factor <= hi and first <= I64_MIN // factor <= last
                        for exponent in range(1, 63)
                        for factor in (1 << exponent, -(1 << exponent))
                    ),
                    "minimum signed product operands",
                )
            if any(item["tag"] == "Decimal" for item in operands) and all(
                item["tag"] in {"Decimal", "Int"} for item in operands
            ):
                _need(not any(item.get("null") for item in operands), "Decimal NULL")
                _need(
                    self.family == "postgres"
                    or node.get("unwritten")
                    or node["operator"] in {" / ", " % "}
                    or self.mysql_words(node["operator"], operands) <= 9,
                    "Decimal words",
                )
                digits = [self.decimal_digits(item) for item in operands]
                (left, left_scale), (right, right_scale) = digits
                if node["operator"] == " / ":
                    result = fraction_written((("quotient", *operands), []), None)
                elif node["operator"] == " % ":
                    result = self.remainder(node, operands, nullable)
                elif node["operator"] == " * ":
                    result = self.decimal_result(
                        left - left_scale + right - right_scale,
                        left_scale + right_scale,
                        digits,
                        nullable,
                    )
                else:
                    _need(node["operator"] in {" + ", " - "}, "Decimal operator")
                    result = self.decimal_result(
                        max(left - left_scale, right - right_scale) + 1,
                        max(left_scale, right_scale),
                        digits,
                        nullable,
                    )
            elif all(item["tag"] == "Float" for item in operands):
                values = []
                for item in operands:
                    value = item.get("float_value")
                    if value is None and "value" in item:
                        value = item["value"]["value"]
                    values.append(value)
                result = {
                    "tag": "Float",
                    "storage": {
                        "kind": "pg_float8"
                        if self.family == "postgres"
                        else "my_double"
                    },
                    "nullable": nullable,
                    "domain": {"kind": "finite_float", "format": "binary64"},
                }
                if self.family == "mysql" and node["operator"] == " % ":
                    # S15: a cell over two DOUBLE fields, MySQL's `fmod`; the
                    # readers under test derive the rest of the cell.
                    _need(
                        all(
                            item["storage"] == {"kind": "my_double"}
                            and item["domain"] == FINITE_FLOAT
                            for item in operands
                        ),
                        "MySQL Float remainder operands",
                    )
                elif None in values or node["operator"] == " / ":
                    # E4: no literal fold proves the result finite; PostgreSQL's
                    # checked float8 operator refuses an infinity (22003), and
                    # so does MySQL's DOUBLE operator. A MySQL `*` or `/` stands
                    # only under its guard.
                    _need(
                        self.family == "postgres"
                        or node["operator"] in {" + ", " - "}
                        or node.get("guarded") is True,
                        "unguarded MySQL Float product or quotient",
                    )
                    _need(
                        all(
                            item["storage"]
                            == {
                                "kind": "pg_float8"
                                if self.family == "postgres"
                                else "my_double"
                            }
                            and (
                                item["domain"] == FINITE_FLOAT
                                # A window distribution, from 0 to 1.
                                or self.family == "postgres"
                                and item["domain"] == {"kind": "float64"}
                            )
                            for item in operands
                        ),
                        "finite Float literal operands",
                    )
                    result["checked_binary64"] = FLOAT_FAILURES[node["operator"]]
                else:
                    _need(
                        all(type(v) is float and math.isfinite(v) for v in values),
                        "finite Float literal operands",
                    )
                    value = {
                        " + ": values[0] + values[1],
                        " - ": values[0] - values[1],
                        " * ": values[0] * values[1],
                    }[node["operator"]]
                    # No float_value: the emitter folds only direct literals and
                    # their signs, so an operation over this result is checked.
                    # Finite, and no product of two non-zero values that rounds
                    # to zero: PostgreSQL's float8 `*` fails it (22003 underflow).
                    _need(
                        math.isfinite(value)
                        and (
                            node["operator"] != " * " or value != 0.0 or 0.0 in values
                        ),
                        "finite Float result",
                    )
            elif self.family == "mysql" and node["operator"] in {" DIV ", " % "}:
                _need(
                    nullable is not False
                    and all(
                        item.get("null") or self.mysql_signed_operand(item)
                        for item in operands
                    )
                    and node["null_casts"]
                    == [bool(item.get("null")) for item in operands]
                    and node["widened"]
                    == (
                        node["operator"] == " % "
                        and all(
                            not item.get("null")
                            and item["storage"]["kind"]
                            in ("my_smallint", "my_signed_int")
                            for item in operands
                        )
                    ),
                    "MySQL Int division operands",
                )
                _need(
                    node.get("guarded", False)
                    is not _unchecked_divisor(node["operands"][1], node["operator"]),
                    "unguarded MySQL Int division",
                )
                result = {
                    "tag": "Int",
                    "storage": {"kind": "my_bigint"},
                    "nullable": nullable,
                    "domain": {
                        "kind": "int_range",
                        "min": str(I64_MIN),
                        "max": str(I64_MAX),
                    },
                    "proven_int_range": (I64_MIN, I64_MAX),
                }
            elif node["operator"] in {" / ", " % "}:
                _need(
                    self.family == "postgres"
                    and all(
                        item.get("null")
                        or item["tag"] == "Int"
                        and item["storage"]["kind"] in self.INT_BITS
                        for item in operands
                    )
                    and node["null_casts"]
                    == [bool(item.get("null")) for item in operands],
                    "PostgreSQL integer division operands",
                )
                result = self.row_int(
                    ({"storage": {"kind": "pg_int8"}},),
                    I64_MIN,
                    I64_MAX,
                    nullable,
                )
            elif [bool(item.get("null")) for item in operands].count(True) == 1:
                # D-12: a typed NULL operand nulls every row; it is CAST to the
                # target's Int carrier, which types the result, which claims
                # the single value 0, as no row has one.
                _need(
                    node["null_casts"] == [bool(item.get("null")) for item in operands],
                    "typed NULL cast",
                )
                (other,) = (item for item in operands if not item.get("null"))
                result = self.row_int(
                    (other, {"storage": {"kind": "pg_int8"}}), 0, 0, nullable
                )
            else:
                (low_l, high_l), (low_r, high_r) = (
                    self.row_interval(o) for o in operands
                )
                if node["operator"] == " + ":
                    low, high = low_l + low_r, high_l + high_r
                elif node["operator"] == " - ":
                    low, high = low_l - high_r, high_l - low_r
                else:
                    products = [a * b for a in (low_l, high_l) for b in (low_r, high_r)]
                    low, high = min(products), max(products)
                result = self.row_int(
                    operands,
                    low,
                    high,
                    nullable,
                    node.get("widened", False),
                    operation=True,
                )
        elif node["kind"] == "logical":
            _need(
                all(
                    o["tag"] == "Bool" and o["domain"]["kind"] == "bool01"
                    for o in operands
                ),
                "logical operand domain",
            )
            result = self.row_bool(nullable)
        elif node["kind"] == "null_test":
            result = self.row_bool(False)
        elif node["kind"] == "not":
            _need(
                operands[0]["tag"] == "Bool"
                and operands[0]["domain"] == {"kind": "bool01"},
                "not operand",
            )
            result = self.row_bool(nullable)
        elif node["kind"] == "between":
            # A window distribution result (float64) compares with finite bounds.
            float_chain = all(
                item["tag"] == "Float"
                and item["storage"] == operands[0]["storage"]
                and item["domain"] in (FINITE_FLOAT, {"kind": "float64"})
                for item in operands
            )
            # Text bounds agree as the operands of a comparison do, whatever their length.
            text_chain = all(
                item["tag"] == "Text"
                and all(
                    item["domain"].get(k) == operands[0]["domain"].get(k) is not None
                    for k in ("encoding", "collation", "padding")
                )
                for item in operands
                if not item.get("null")
            )
            _need(
                (
                    float_chain
                    or text_chain
                    or all(
                        compatible(operands[0], item) or civil_pair(operands[0], item)
                        for item in operands[1:]
                    )
                    or exact_numbers(operands)
                    or node.get("split")
                    or all(
                        compatible(operands[0], item) or civil_pair(operands[0], item)
                        for item in operands[1:]
                    )
                )
                and (
                    operands[0]["tag"] in self.COMPARABLE
                    or operands[0]["tag"] == "UUID"
                ),
                "between type pair",
            )
            result = self.row_bool(nullable)
        elif node["kind"] == "conditional":
            _need(
                operands[1]["tag"] == "Bool"
                and operands[1]["domain"] == {"kind": "bool01"},
                "conditional predicate",
            )
            if exact_numbers((operands[0], operands[2])):
                result = decimal_branches((operands[0], operands[2]))
            elif carrier is not None and carrier["tag"] == "Text":
                _need(
                    all(
                        item.get("null") or item["tag"] == "Text"
                        for item in (operands[0], operands[2])
                    ),
                    "conditional Text branches",
                )
                result = text_carrier_result((operands[0], operands[2]))
            elif carrier is not None and carrier["tag"] == "Int":
                _need(
                    all(
                        item.get("null") or item["tag"] == "Int"
                        for item in (operands[0], operands[2])
                    ),
                    "conditional Int branches",
                )
                result = int_carrier_result((operands[0], operands[2]))
            elif carrier is not None and carrier["tag"] == "Bool":
                _need(
                    all(
                        item.get("null") or item["tag"] == "Bool"
                        for item in (operands[0], operands[2])
                    ),
                    "conditional Bool branches",
                )
                result = bool_carrier_result((operands[0], operands[2]))
            else:
                _need(
                    compatible(operands[0], operands[2]) and carrier is not None,
                    "conditional branches",
                )
                assert carrier is not None
                result = {
                    "tag": carrier["tag"],
                    "storage": carrier["storage"],
                    "nullable": nullable,
                    "domain": carrier["domain"],
                }
        elif node["kind"] == "membership":
            if node.get("constant") is not None:
                result = self.row_bool(False)
            else:
                first = next((item for item in operands if not item.get("null")), None)
                _need(
                    first is not None
                    and first["tag"] in {*self.COMPARABLE, "UUID"}
                    and (
                        exact_numbers(operands)
                        or all(membership_matches(first, item) for item in operands[1:])
                    ),
                    "membership type pair",
                )
                result = self.row_bool(nullable)
                for i in range(1, len(operands)):
                    equate(0, i)
        elif node["kind"] == "cast":
            tag = operands[0]["tag"]
            _need(
                not operands[0].get("null")
                and (
                    tag == "Int"
                    or tag == "Decimal"
                    and node["operator"] != "int_to_text"
                ),
                "cast operand",
            )
            if tag == "Int":
                self.row_interval(operands[0])
            if node["operator"] == "to_decimal":
                source, places = self.decimal_digits(operands[0])
                cast = node.get("decimal_cast")
                if cast is None:
                    _need(tag == "Decimal", "cast of an Int without its SQL")
                    digits = (source, places)
                else:
                    digits = _cast_digits(cast[1])
                    _need(
                        (tag, source, places) != ("Decimal", *digits), "needless cast"
                    )
                precision, scale = digits
                _need(places <= scale, "cast that drops decimal places")
                result = {
                    **self.decimal_result(precision - scale, scale, [digits], nullable),
                    "checked_decimal": source - places > precision - scale,
                    "decimal_same": cast is None,
                }
            elif node["operator"] == "int_to_text":
                mysql = self.family == "mysql"
                result = {
                    "tag": "Text",
                    "storage": {"kind": "my_varchar", "length": 20}
                    if mysql
                    else {"kind": "pg_text"},
                    "nullable": nullable,
                    "domain": {
                        "kind": "text",
                        "max_characters": 20,
                        "encoding": "utf8mb4" if mysql else "UTF8",
                        "collation": "utf8mb4_0900_bin" if mysql else "C",
                        "padding": "NO PAD",
                    },
                }
            else:
                _need(node["operator"] == "to_float", "cast operation")
                self.decimal_digits(operands[0])
                result = {**self.float_carrier(), "nullable": nullable}
        elif node["kind"] == "scalar_call":
            result = scalar_result(node["name"])
        else:
            comparison_pair(operands[0], operands[1], node["operator"])
            if (
                node["operator"] == " = "
                and sum(side.get("hidden", False) for side in node["operands"]) == 1
                and all(side["kind"] == "reference" for side in node["operands"])
            ):
                _need(
                    all(operand["tag"] == "Int" for operand in operands),
                    "only the outer Int of a correlated equality is hidden",
                )
            self.text_equality(
                [
                    None if side["kind"] in {"constant", "parameter"} else operand
                    for side, operand in zip(node["operands"], operands, strict=True)
                ]
                if node["operator"] in {" = ", " <> "}
                else [None],
                node["collated"],
            )
            result = self.row_bool(nullable)
            if node["operator"] in {" = ", " <> "}:
                equate(0, 1)
        if node.get("casts") is not None:
            equality = (node["kind"] == "between" and not node.get("split")) or (
                node["kind"] != "arithmetic"
                and len(operands) == 2
                and node.get("operator")
                not in {" < ", " <= ", " > ", " >= ", " LIKE ", " NOT LIKE "}
            )
            constants = [
                at
                for at, item in enumerate(node["operands"])
                if _fixed(item) or not equality
            ]
            self.equality_casts(operands, node["casts"], constants)
            self.single_side(node, operands)
            _need(
                not any(item.get("hidden") for item in node["operands"])
                or all(item["tag"] in HIDDEN_COMPARISONS for item in operands),
                "a hidden key",
            )
        if node.get("unwritten") and "fraction" not in result:
            result["fraction"] = self.fraction_of(node, operands)
        self.decimal_conversion(node, result, operands)
        self.plain_texts(node, operands)
        _need(node.get("unwritten") or self.source_within(original, owner))
        spelling = (
            {"callable": node["name"], "namespace": "callable"}
            if node["kind"] == "scalar_call"
            else {"operator": "between"}
            if node["kind"] == "between"
            else None
            if node["kind"] in {"conditional", "membership", "cast", "not"}
            else node["operator"]
            if node["kind"] in {"sign", "null_test"}
            else self.ROW_OPERATORS[node["operator"]]
        )
        ranked = node["kind"] == "comparison" and self.first_rank(node, operands)
        generated_subject = (
            ("opaque", node["kind"])
            if node["kind"] in {"scalar_call", "conditional", "not", "cast", "between"}
            else original
        )
        evidence = (
            spelling
            if type(spelling) is dict or spelling is None
            else ("either", [[{"operator": name}] for name in ("==", spelling)])
            if ranked
            else {"operator": spelling}
        )
        if result.get("checked"):
            evidence = [evidence, {"overflow": TARGET_CHECKED}]
        elif result.get("checked_binary64"):
            evidence = [evidence, *result["checked_binary64"]]
        elif result.get("checked_decimal") or result.get("checked_division"):
            evidence = [] if evidence is None else [evidence]
            if result.get("checked_decimal"):
                evidence.append({"overflow": "target_checked_decimal_overflow"})
            if result.get("checked_division"):
                evidence.append({"overflow": "target_checked_decimal_division"})
        for item in operands:
            read = item.get("value") or {}
            if read.get("slot") is not None and read["tag"] == "Decimal":
                test = node["kind"] in {"comparison", "between", "membership"}
                _need(read["compared"] == test, "Decimal slot type")
        self.row_generated[slot] = (
            kind,
            generated_subject,
            rule,
            self.row_node_premises(result["tag"], tags, kind),
            evidence,
        )
        if node["kind"] == "membership" and node.get("constant") is not None:
            hidden = node["hidden_reference"]
            _need(hidden is not None, "empty membership hidden operand")
            self.row_generated.append(
                (
                    "reference",
                    hidden,
                    "R05",
                    self.row_node_premises("Bool", (), "reference"),
                    (
                        "reference",
                        self.row_block[0] if context is None else context,
                        hidden,
                    ),
                )
            )
        # A field sign is a generated arithmetic requirement, but its retained
        # demand is still the R04 literal/unary family, like any authored sign.
        self.row_rules[original["position"]] = (
            "R04" if node["kind"] in {"sign", "scalar_call", "not"} else rule
        )
        result_strict = strict and node["kind"] != "null_test"
        if node["kind"] == "conditional":
            result_strict = all(
                item["nullable"] is False for item in (operands[0], operands[2])
            )
        elif node["kind"] == "membership" and node.get("constant") is not None:
            result_strict = True
        elif node["kind"] == "scalar_call" and node["name"] == "coalesce":
            result_strict = any(item["nullable"] is False for item in operands)
        elif node["kind"] == "scalar_call" and node["name"] == "nullif":
            result_strict = False
        elif node["kind"] == "scalar_call" and node["name"] == "same_value":
            result_strict = True
        # A `/` or `%` is never None only by a number other than 0 that the query
        # writes in that place.
        divides = node["kind"] == "arithmetic" and node["operator"].strip() in {
            "/",
            "//",
            "DIV",
            "%",
        }
        written = operands[1].get("value") if divides else None
        by_number = not divides or bool(written and written.get("value"))
        # The semantic NON_NULL proof a carried computed value may claim mirrors
        # the let value's own typing, not physical strictness.
        proofs = [item.get("proof", item["nullable"] is False) for item in operands]
        if node["kind"] == "conditional":
            result_proof = proofs[0] and proofs[2]
        elif node["kind"] == "null_test" or (
            node["kind"] == "membership" and not proofs
        ):
            result_proof = True
        elif node["kind"] == "scalar_call" and node["name"] == "coalesce":
            result_proof = any(proofs)
        elif node["kind"] == "scalar_call" and node["name"] == "nullif":
            result_proof = False
        elif node["kind"] == "scalar_call" and node["name"] == "same_value":
            result_proof = True
        else:
            result_proof = all(proofs) and by_number
        # The nullability the semantic rules give this operation, which the
        # emitter keeps but publishes only on a final column; a SET operand
        # that is no final column reads it (set_realization). An operator joins
        # its operands', as a conditional and a membership do their values'; a
        # call follows pure's _operation_nullable. None: an operand's own is not
        # known.
        states = [
            item.get("derived") if item["nullable"] is None else item["nullable"]
            for item in operands
        ]
        if node["kind"] == "conditional":
            states = [states[0], states[2]]
        # Division has the full Int range and a sum, difference or product
        # with a typed NULL has no value, regardless of a slot in the other arm.
        if (
            result["tag"] == "Int"
            and not divides
            and not (node["kind"] == "arithmetic" and any(node["null_casts"]))
            and any(item.get("varies") for item in operands)
        ):
            result["varies"] = True
        decisive = node["kind"] != "scalar_call" or node["name"] != "coalesce"
        if result.get("nullable") is not None:
            derived = result["nullable"]
        elif node["kind"] in {"sign", "not", "cast"}:
            derived = states[0]
        elif node["kind"] == "scalar_call" and node["name"] == "same_value":
            derived = False
        elif node["kind"] == "scalar_call" and node["name"] == "nullif":
            derived = True if states[0] is False else states[0]
        else:
            derived = (
                decisive
                if decisive in states
                else None
                if None in states
                else "unknown"
                if "unknown" in states
                else not decisive
            )
            if derived is False and not by_number:
                derived = True
        return {
            **result,
            "root": original,
            "operands": [item["root"] for item in operands],
            "kind": kind,
            "strict": result_strict,
            "proof": result_proof,
            "derived": derived,
            "certain": node["kind"] in {"arithmetic", "sign"}
            and node["operator"].strip() in {"+", "-", "*"}
            and not any(map(can_be_none, operands)),
            "left_out": tuple(
                self.left_out(node, result, operands, limits) for limits in (0, 1)
            ),
            "raises": node.get("guarded") is True
            or bool(result.get("checked_decimal"))
            or any(item.get("raises", False) for item in operands),
            "never_none": self.never_none_operation(node, operands),
        }
