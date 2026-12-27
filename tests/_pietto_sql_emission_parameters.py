"""Fixed values, parameters and the parameterized documents."""

from __future__ import annotations

from datetime import date, datetime
from decimal import Decimal
import math
import re
from typing import cast
from uuid import UUID

from _pietto_sql_emission import _need, MYSQL_SPREAD_FUNCTIONS
from _pietto_sql_emission_document import (
    _keys,
    _ordinal,
    _public_premises,
    _records,
    _reference,
    _statement_premises,
)


_DECIMAL = r"-?(0|[1-9][0-9]*)(\.[0-9]+)?"


def _fixed_payload(tag, value):
    if value is None:
        _need(
            tag
            in {"Bool", "Int", "Decimal", "Float", "Text", "Date", "Timestamp", "UUID"}
        )
        return None
    if tag == "Bool":
        _need(type(value) is bool)
        return value
    if tag == "Int":
        if type(value) is int:
            _need(-(1 << 63) <= value < 1 << 63)
            return value
        _need(
            type(value) is str and re.fullmatch(r"-?(0|[1-9][0-9]*)", value) is not None
        )
        result = int(value)
        _need(str(result) == value and -(1 << 63) <= result < 1 << 63)
        return result
    if tag == "Decimal":
        # The digits of an exact literal as it is written, which are its type: 0 or 1 where a
        # `quantile` writes a whole fraction.
        _need(
            type(value) is str
            and re.fullmatch(r"(0|[1-9][0-9]*)\.[0-9]+|[01]", value) is not None
        )
        return value
    if tag == "Float":
        _need(type(value) is str)
        try:
            result = float.fromhex(value)
        except OverflowError as error:
            raise ValueError("nonfinite binary64 payload") from error
        _need(math.isfinite(result) and result.hex() == value)
        return result
    _need(tag == "Text" and type(value) is str)
    value.encode("utf-8")
    return value


def _fixed_value(value, position):
    """One fixed value as data: a Decimal's type holds it exactly."""
    decimal = value.get("tag") == "Decimal"
    keys = ("slot", "reference", "site", "tag", "value")
    _keys(value, (*keys, "parameters") if decimal else keys)
    _need(type(value["slot"]) is int and value["slot"] == position)
    _reference(value["reference"])
    _reference(value["site"])
    _need(
        value["reference"] == {"kind": "literal_slot", "position": position}
        and value["site"]["kind"] == "literal_site"
    )
    if decimal:
        digits = value["parameters"]
        _keys(digits, ("precision", "scale"))
        precision, scale = digits["precision"], digits["scale"]
        _need(type(precision) is int and type(scale) is int)
        _need(0 <= scale <= precision <= 65)
        text = value["value"]
        _need(type(text) is str and re.fullmatch(_DECIMAL, text) is not None)
        whole, _, places = text.removeprefix("-").partition(".")
        _need(len(places) <= scale and len(whole.lstrip("0")) <= precision - scale)
    else:
        _fixed_payload(value["tag"], value["value"])


def _fixed_physical(family, tag):
    return {
        "postgres": {
            "Bool": "pg_bool",
            "Int": "pg_int8",
            "Decimal": "pg_numeric",
            "Float": "pg_float8",
            "Text": "pg_text",
        },
        "mysql": {
            "Bool": "my_signed_bool",
            "Int": "my_signed_int",
            "Decimal": "my_decimal",
            "Float": "my_double",
            "Text": "my_utf8mb4_text",
        },
    }[family][tag]


def parameter_text(tag, value):
    """The wire text of one Decimal, Date, Timestamp or UUID header value
    (None: not a value of ``tag``): plain decimal digits without trailing
    zeros (``0`` for any zero), ISO date and timestamp (space, six fractional
    digits) in the civil interval from 1000-01-01, canonical lower-case UUID."""
    if tag == "Decimal" and type(value) is Decimal and value.is_finite():
        text = format(value, "f")
        if "." in text:
            text = text.rstrip("0").rstrip(".")
        return "0" if text in ("0", "-0") else text
    if tag == "Date" and type(value) is date and value >= date(1000, 1, 1):
        return value.isoformat()
    if (
        tag == "Timestamp"
        and type(value) is datetime
        and value.tzinfo is None
        and datetime(1000, 1, 1) <= value <= datetime(9999, 12, 31, 23, 59, 59, 499999)
    ):
        return value.isoformat(" ", "microseconds")
    if tag == "UUID" and type(value) is UUID:
        return str(value)
    return None


def _binding_value(family, tag, value):
    """One caller binding of a v2 header parameter, exactly as the driver sends it."""
    if tag in PARAMETER_PHYSICAL[family]:
        return parameter_text(tag, value) is not None
    if tag == "Bool":
        return type(value) is bool
    if tag == "Int":
        return type(value) is int and -(1 << 63) <= value < 1 << 63
    if tag == "Float":
        return type(value) is float and math.isfinite(value)
    if tag != "Text" or type(value) is not str:
        return False
    try:
        value.encode("utf-8")
    except UnicodeError:
        return False
    # PostgreSQL text cannot hold NUL; MySQL text can.
    return family == "mysql" or "\0" not in value


def decoded_arguments(document, bindings=None):
    """Ordered native values only from the independently decoded public map.

    A v2 template names its header parameters but carries no value for them;
    ``bindings`` gives one by parameter name, exactly the caller's values."""
    result, assigned, owner_indices = [], {}, {}
    family = document["target"]["family"]
    header = document.get("parameters", [])
    _need(
        (bindings is None) == (not header)
        and (bindings is None or set(bindings) == {p["name"] for p in header})
    )
    # Every declared parameter is bound, whether or not the statement reads it.
    for parameter in header:
        assert bindings is not None
        value = bindings[parameter["name"]]
        _need(
            parameter["nullable"]
            if value is None
            else _binding_value(family, parameter["tag"], value),
            "binding outside its parameter",
        )
    for use in document["parameter_uses"]:
        owner = use.get("owner", {"kind": "slot", "slot": use.get("slot")})
        if owner["kind"] == "slot":
            key = ("slot", owner["slot"])
            value = document["fixed_values"][owner["slot"]]
            tag = value["tag"]
            decoded = value["value"]
            if tag != "Decimal":
                decoded = _fixed_payload(tag, decoded)
        else:
            _need(owner["kind"] == "parameter" and bindings is not None)
            assert bindings is not None
            key = ("parameter", owner["parameter"])
            parameter = header[owner["parameter"]]
            tag, decoded = parameter["tag"], bindings[parameter["name"]]
            if tag in PARAMETER_PHYSICAL[family] and decoded is not None:
                # The anchor casts the value's canonical text.
                decoded = parameter_text(tag, decoded)
        if family == "mysql" and tag == "Bool" and decoded is not None:
            _need(type(decoded) is bool, "MySQL Bool fixed payload")
            assert type(decoded) is bool
            decoded = int(decoded)
        index = use["server_index"]
        if family == "postgres" and key in owner_indices:
            _need(index == owner_indices[key])
        if index in assigned:
            _need(
                family == "postgres" and assigned[index] == (key, use["physical_type"])
            )
        else:
            _need(type(index) is int and index == len(result) + 1)
            assigned[index] = key, use["physical_type"]
            result.append(decoded)
            owner_indices[key] = index
    return tuple(result)


PARAMETERIZED_FORMAT = "pietto.sql-emission.v2"
# Header parameter carriers beyond the fixed-value tags, by family.
PARAMETER_PHYSICAL = {
    "postgres": {
        "Decimal": "pg_numeric",
        "Date": "pg_date",
        "Timestamp": "pg_timestamp",
        "UUID": "pg_uuid",
    },
    "mysql": {
        "Decimal": "my_decimal",
        "Date": "my_date",
        "Timestamp": "my_datetime",
        "UUID": "my_uuid_bytes",
    },
}
BINDING_OBLIGATION_KINDS = frozenset({"int_range_representable", "text_result_width"})
# A window offset, bucket count or position (S04w), a frame offset or a LIMIT: its
# subject is the window argument, the window policy or the limit that the parameter
# fills, and MySQL renders it as a bare placeholder.
COUNT_OBLIGATION = "structural_count_interval"


def _decode_parameterized_public(document, limits):
    """The v2 template as data: its header, owner-named native occurrences and
    deferred binding checks. Every placeholder is one lexical ``parameter``
    interval; a read keeps its typed anchor and one R04 requirement."""
    family = document["target"]["family"]
    sql = document["sql"].encode("utf-8")
    premises = _public_premises(document["request"]["contract"])
    statements = _statement_premises(premises, family)
    if _records(document["parameter_uses"]):
        # Only a rendered placeholder needs the protocol; an all-unread header
        # renders none (as v1 needs it only for a fixed value).
        protocols = [
            premises[i]["value"]
            for i in statements
            if premises[i]["key"] == "parameter_protocol"
        ]
        _need(
            bool(protocols)
            and all(
                v == ("postgres_extended" if family == "postgres" else "mysql_prepared")
                for v in protocols
            )
        )
    lexical, anchors, offset = [], {}, 0
    for interval in _records(document["ranges"]):
        _keys(interval, ("start", "end", "kind", "role", "subject", "origins"))
        _reference(interval["subject"])
        _need(type(interval["start"]) is int and type(interval["end"]) is int)
        _need(0 <= interval["start"] < interval["end"] <= len(sql))
        if interval["kind"] == "expression_range":
            if interval["role"] == "anchor":
                key = (interval["subject"]["kind"], interval["subject"]["position"])
                anchors.setdefault(key, []).append((interval["start"], interval["end"]))
            continue
        _need(interval["kind"] in {"identifier", "syntax", "literal", "parameter"})
        _need(interval["start"] == offset)
        offset = interval["end"]
        lexical.append(interval)
    _need(offset == len(sql))
    fixed = document["fixed_values"]
    for i, value in enumerate(_records(fixed)):
        _fixed_value(value, i)
    _need(not fixed or document["request"]["literal_policy"] == "bind_safe_literals")
    header = _records(document["parameters"])
    _need(bool(header))
    # Phase77 S05: the MySQL statistic's cell declares no header parameter, so
    # no template that has one, read or not, spells a MySQL statistic.
    _need(
        family != "mysql"
        or not any(
            interval["role"] == "aggregate_open"
            and sql[interval["start"] : interval["end"]].decode()
            in MYSQL_SPREAD_FUNCTIONS
            for interval in lexical
        ),
        "mysql statistic header parameter",
    )
    names, reads = set(), {}
    for j, parameter in enumerate(header):
        _keys(parameter, ("parameter", "name", "tag", "nullable", "reads"))
        _need(
            parameter["parameter"] == j
            and type(parameter["name"]) is str
            and bool(parameter["name"])
            and parameter["name"] not in names
            and parameter["tag"]
            in {"Bool", "Int", "Float", "Text", *PARAMETER_PHYSICAL[family]}
            and type(parameter["nullable"]) is bool
        )
        names.add(parameter["name"])
        # A declared parameter may be unread; its `reads` list is then empty.
        for read in _records(parameter["reads"]):
            _reference(read)
            key = (read["kind"], read["position"])
            _need(
                read["kind"]
                in {"expression", "window_argument", "window_policy", "result_limit"}
            )
            # A frame may read a parameter at each of its two ends.
            _need(key not in reads or read["kind"] == "window_policy")
            reads.setdefault(key, []).append(j)
    counts = {}
    for obligation in _records(document["binding_obligations"]):
        if type(obligation) is dict and obligation.get("kind") == COUNT_OBLIGATION:
            _reference(obligation.get("subject"))
            subject = (obligation["subject"]["kind"], obligation["subject"]["position"])
            counts.setdefault(subject, []).extend(obligation["parameters"])
    # Every read of a count is checked once.
    _need(
        all(
            key in reads and sorted(checked) == sorted(reads[key])
            for key, checked in counts.items()
        )
        and all(
            key in counts
            for key in reads
            if key[0] in {"window_policy", "result_limit"}
        )
    )
    placeholders = [i for i in lexical if i["kind"] == "parameter"]
    uses = _records(document["parameter_uses"])
    _need(len(uses) == len(placeholders) and len(uses) <= limits["parameters"])
    first, unseen = {}, {key: list(read) for key, read in reads.items()}
    # MySQL's test of a frame without the current row reads the offset before the frame does.
    tested = {i["end"] for i in lexical if i["role"] == "frame_row_open"}
    for i, (use, interval) in enumerate(zip(uses, placeholders, strict=True)):
        _keys(use, ("use", "owner", "server_index", "physical_type", "range"))
        _keys(use["range"], ("start", "end"))
        _need(
            use["use"] == i
            and use["range"] == {"start": interval["start"], "end": interval["end"]}
        )
        owner, subject = use["owner"], interval["subject"]
        if owner.get("kind") == "slot":
            _keys(owner, ("kind", "slot"))
            _need(_ordinal(owner["slot"]) and owner["slot"] < len(fixed))
            key, tag = ("slot", owner["slot"]), fixed[owner["slot"]]["tag"]
            _need(subject == fixed[owner["slot"]]["site"])
        else:
            _keys(owner, ("kind", "parameter"))
            _need(owner["kind"] == "parameter" and _ordinal(owner["parameter"]))
            _need(owner["parameter"] < len(header))
            key, tag = (
                ("parameter", owner["parameter"]),
                header[owner["parameter"]]["tag"],
            )
            read = (subject["kind"], subject["position"])
            # A call that writes an argument again binds each read in it again.
            again = interval["start"] in tested or (
                subject["kind"] == "expression" and unseen.get(read) == []
            )
            _need(owner["parameter"] in (reads if again else unseen).get(read, ()))
            if not again:
                unseen[read].remove(owner["parameter"])
            # The placeholder sits inside the read's own typed anchor; only a
            # MySQL count is a bare placeholder.
            if family == "mysql" and read in counts:
                _need(read not in anchors and tag == "Int")
            else:
                _need(
                    any(
                        start < interval["start"] and interval["end"] < end
                        for start, end in anchors.get(read, ())
                    )
                )
        _need(
            interval["role"] == tag
            and use["physical_type"]
            == (
                PARAMETER_PHYSICAL[family][tag]
                if tag in PARAMETER_PHYSICAL[family]
                else _fixed_physical(family, tag)
            )
        )
        index = first.setdefault(key, len(first) + 1) if family == "postgres" else i + 1
        _need(use["server_index"] == index)
        token = sql[interval["start"] : interval["end"]].decode()
        _need(token == ("$" + str(index) if family == "postgres" else "?"))
    _need(not any(unseen.values()))
    described = {}
    for requirement in _records(document["requirements"]):
        if requirement.get("kind") != "query_parameter":
            continue
        _need(
            requirement["denominator"] == "generated"
            and requirement["rule"] == "R04"
            and requirement["disposition"] == "checked_rule"
        )
        subject = requirement["subject"]
        _reference(subject)
        key = (subject["kind"], subject["position"])
        _need(key in reads and key not in described)
        evidence = requirement["evidence"]
        _need(all(set(item) == {"parameter"} for item in evidence))
        _need(sorted(item["parameter"] for item in evidence) == sorted(reads[key]))
        described[key] = True
    _need(set(described) == set(reads))
    for k, obligation in enumerate(_records(document["binding_obligations"])):
        _keys(obligation, ("obligation", "kind", "subject", "parameters"))
        _reference(obligation["subject"])
        _need(type(obligation["parameters"]) is list)
        depends = cast(list[int], obligation["parameters"])
        subject = (obligation["subject"]["kind"], obligation["subject"]["position"])
        _need(
            obligation["obligation"] == k
            and (
                obligation["kind"] in BINDING_OBLIGATION_KINDS
                and subject[0] == "expression"
                # A count checks the one Int parameter that gives it.
                or obligation["kind"] == COUNT_OBLIGATION
                and len(depends) == 1
                and depends[0] in reads.get(subject, ())
                and header[depends[0]]["tag"] == "Int"
                and header[depends[0]]["nullable"] is False
            )
            and bool(depends)
            and all(_ordinal(j) and j < len(header) for j in depends)
            and depends == sorted(set(depends))
        )
    for ordinal, column in enumerate(_records(document["columns"])):
        _keys(
            column,
            (
                "ordinal",
                "label",
                "logical_type",
                "nullable",
                "representation",
                "correspondence",
            ),
        )
        _need(
            column["ordinal"] == ordinal
            and type(column["label"]) is str
            and bool(column["label"])
        )
