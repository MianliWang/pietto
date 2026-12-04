"""Closed data for compiled programs; decoding never grants execution authority."""

from __future__ import annotations

from dataclasses import dataclass, field
import hashlib
from itertools import accumulate
import json
import math
import re
from typing import Any

__all__: tuple[str, ...] = ()

FORMAT = "pietto.compiled-execution.v1"
# A root with header parameters (an unbound template) is tagged v2; a v1
# reader refuses the tag (COMPILED_FORMAT) and a tag that disagrees with the
# records is not canonical.
PARAMETERIZED_FORMAT = "pietto.compiled-execution.v2"
# schema, semantic, occurrence, profile; 2/2: declaration records carry ``let``;
# 3/3: typed ``values`` relation records (Phase70 S06; one bump per batch);
# 4/4: expression_block_use records (Phase70 S08); 5/5: capture and
# table_function records (Phase70 batch 4); 6/6: Collect reads, collection
# logicals, unnest (Phase71 S09); 7/7: the one Phase73 bump, for aggregate
# window values, median/quantile and conditional count/sum aggregate values,
# typed parameter records and the now() scalar call.
# 8/8: the one Phase76 bump, for binary division/remainder and retained
# Text window defaults. Later Phase76 record changes use these marks.
VERSIONS = (8, 1, 8, 1)
MEMBERS = ("structure", "parameters", "targets", "obligations", "outputs")
MAX_BYTES = 32 * 1024 * 1024
MAX_VALUES = 1 << 20
MAX_RECORDS = 1 << 17
MAX_EDGES = 1 << 19
MAX_DEPTH = 32
MAX_EXPRESSION_DEPTH = 256
MAX_FIELDS = 512
MAX_TEXT_BYTES = 1024 * 1024
CONTENT_DOMAIN = b"pietto.compiled-execution.content.v1\0"

# Each production has one fixed field order. References are typed addresses,
# not names, Python class paths, constructor arguments or persisted handles.
FIELDS = {
    "entry": ("declaration", "terminal", "exports", "requests", "retained"),
    "target": ("family", "release", "contract", "profile"),
    "premise": ("position", "key", "scope", "value"),
    "expression_context": (
        "owner",
        "kind",
        "position",
        "block_kind",
        "block_position",
        "fields",
    ),
    "policy": ("literal_policy", "guarded", "refinement", "sources"),
    # ``let`` is null for a module declaration and the source position of one
    # relation let inside the declaration at ``position`` otherwise.
    "declaration": (
        "module",
        "module_position",
        "position",
        "namespace",
        "kind",
        "label",
        "let",
    ),
    "source": ("declaration", "namespace", "name", "fields", "family"),
    "source_unique": (
        "source",
        "shape",
        "position",
        "fields",
        "null_policy",
        "origin",
        "trust",
        "enforcement",
    ),
    "field": (
        "source",
        "ordinal",
        "label",
        "column",
        "logical",
        "physical",
        "decimal",
        "meaning",
    ),
    "use": ("consumer", "producer", "ordinal", "ports"),
    # ExpressionBlockUseV1: one expression occurrence of ``consumer`` reads the
    # whole ``producer`` through ``operation``; never a ``use`` and never an
    # input slot. ``column`` is the read output ordinal (null for an existence
    # read). Records follow the statement's block use order, and record ``n``
    # renders the relation alias ``e<n>``.
    "expression_block_use": ("operation", "consumer", "producer", "column"),
    # CaptureV1: capture line ``ordinal`` of the let an expression block use
    # ``read`` executes inline reads the current row of that read's consumer;
    # ``ports`` are the consumer input's producer ports of the captured fields.
    # A captured field is a ``read`` (role "capture") of one of those ports
    # through the consumer's own use; aliases and columns are derived.
    "capture_use": ("read", "ordinal", "ports"),
    "port": ("owner", "ordinal", "label", "source", "logical"),
    "literal": ("tag", "value", "site"),
    "null_literal": ("site",),
    "read": ("port", "use", "role"),
    "operation": ("operator", "operands", "logical", "site"),
    "site": ("owner", "role", "ordinal", "ancestry", "disposition", "reason"),
    "slot": ("site", "literal", "tag"),
    # `slot` names the occurrence owner: a bind-safe slot or a parameter read.
    "native_use": ("slot", "ordinal", "index", "physical"),
    # ``decimal`` is null, or (precision, scale) of a Decimal(p, s) parameter.
    "parameter": ("declaration", "ordinal", "label", "tag", "nullable", "decimal"),
    "parameter_read": ("parameter",),
    "scan": ("owner", "use", "source", "outputs"),
    "row": (
        "owner",
        "use",
        "input",
        "stage",
        "values",
        "predicate",
        "outputs",
        "layout",
    ),
    "join": (
        "owner",
        "ordinal",
        "kind",
        "law",
        "source_positions",
        "inputs",
        "equalities",
        "predicate",
        "outputs",
        "layout",
    ),
    "join_value": ("owner", "input", "logical"),
    "join_equality": ("owner", "left", "right"),
    "any_filter": ("join", "location", "context", "context_location", "prefix"),
    "any_value": ("read", "location", "context", "context_location", "prefix"),
    # Only actual modern row-predicate calls carry these records. The scalar
    # expansion remains the executable expression, never an implicit equality.
    "predicate_call": (
        "owner",
        "role",
        "site",
        "ordinal",
        "template",
        "location",
        "root",
        "expression",
        "arguments",
        "equalities",
    ),
    "predicate_argument": (
        "call",
        "ordinal",
        "parameter",
        "shape",
        "binding",
        "use",
        "ports",
    ),
    "aggregate": (
        "owner",
        "use",
        "input",
        "mode",
        "risk_law",
        "keys",
        "values",
        "outputs",
        "layout",
    ),
    "aggregate_value": ("function", "arguments", "order_by", "logical"),
    "aggregate_order": ("value", "direction"),
    "window": ("owner", "use", "input", "definitions", "values", "outputs", "layout"),
    "window_spec": ("partition", "ordering", "frame", "named"),
    "window_definition": ("ordinal", "label", "specification"),
    "window_value": (
        "function",
        "arguments",
        "specification",
        "inputs",
        "selected",
        "logical",
    ),
    "result": (
        "owner",
        "input",
        "projection",
        "distinct",
        "ordering",
        "limit",
        "limit_literal",
        "outputs",
        "layout",
    ),
    "set": ("owner", "kind", "quantifier", "operands", "outputs", "layout"),
    "set_value": ("owner", "inputs", "logical"),
    # A zero-input typed VALUES relation: ``fields`` describe its declared
    # columns (``field.source`` is this record), ``rows`` hold the fixed cells
    # inline as scalars or null, in source order.
    "values": ("owner", "fields", "rows", "outputs", "layout"),
    # A zero-input table-function input: ``function`` is its closed identity,
    # ``arguments`` its three fixed Int scalars; its one field is its binding.
    "table_function": ("owner", "function", "arguments", "fields", "outputs", "layout"),
    # Reserved and refused until Phase71 S13 (COMPILED_UNNEST_UNAVAILABLE): the
    # Unnest occurrence ``position`` of the declaration ``owner`` expands the
    # nested ``source`` port of its JOIN's left input into ``fields`` (field
    # records in child order) and ``outputs``. It is no relation yet.
    "unnest": ("owner", "position", "source", "fields", "outputs", "layout"),
    "request": ("owner", "use", "scope", "unit", "path", "hop", "pairs"),
    "match_use": ("owner", "position", "boundaries", "path"),
    "match_path": ("steps",),
    "match_step": (
        "ordinal",
        "module",
        "module_position",
        "position",
        "source",
        "target",
    ),
    "provider": (
        "source",
        "provider",
        "version",
        "revision",
        "registry",
        "definition",
        "tokens",
        "role",
        "guarantee",
    ),
    "requirement_origin": (
        "subject",
        "role",
        "provenance",
        "owner",
        "location",
        "antecedents",
    ),
    "requirement": (
        "family",
        "subkind",
        "subject",
        "definition",
        "stages",
        "uses",
        "origin",
        "anchors",
    ),
    "requirement_link": ("kind", "source", "target"),
    "output": ("ordinal", "label", "port", "logical", "meaning"),
}


class CompiledError(ValueError):
    """A value-free category; no bundle or parameter content enters diagnostics."""


@dataclass(frozen=True, slots=True)
class Address:
    kind: str
    position: int


@dataclass(frozen=True, slots=True)
class Scalar:
    tag: str
    value: bool | int | float | str = field(repr=False)


@dataclass(frozen=True, slots=True)
class Record:
    address: Address
    values: tuple = field(repr=False)

    def get(self, name: str):
        return self.values[FIELDS[self.address.kind].index(name)]


@dataclass(frozen=True, slots=True)
class Description:
    compatibility: tuple
    producer: str
    query: Address
    members: tuple[tuple[str, tuple[Record, ...]], ...] = field(repr=False)

    @property
    def records(self) -> tuple[Record, ...]:
        return tuple(record for _, records in self.members for record in records)


def scalar_wire(value: Scalar) -> list:
    from pietto._project.project_sql_emission_parameters import value_valid

    if type(value) is not Scalar or not value_valid(value.tag, value.value, "mysql"):
        raise CompiledError("COMPILED_SCALAR")
    payload = value.value
    if value.tag == "Int":
        payload = str(payload)
    elif value.tag == "Float":
        payload = float(payload).hex()
    return [value.tag, payload]


def scalar_read(value: object) -> Scalar:
    if type(value) is not list or len(value) != 2 or type(value[0]) is not str:
        raise CompiledError("COMPILED_SCALAR")
    tag, payload = value
    try:
        if tag == "Int":
            if type(payload) is not str or len(payload) > 20:
                raise CompiledError("COMPILED_SCALAR")
            parsed: Any = int(payload)
            if str(parsed) != payload:
                raise CompiledError("COMPILED_SCALAR")
        elif tag == "Float":
            if type(payload) is not str or len(payload) > 32:
                raise CompiledError("COMPILED_SCALAR")
            parsed = float.fromhex(payload)
            if not math.isfinite(parsed) or parsed.hex() != payload:
                raise CompiledError("COMPILED_SCALAR")
        else:
            parsed = payload
        result = Scalar(tag, parsed)
        if scalar_wire(result) != value:
            raise CompiledError("COMPILED_SCALAR")
        return result
    except (ValueError, TypeError, OverflowError):
        raise CompiledError("COMPILED_SCALAR") from None


def address_read(value: object) -> Address:
    if (
        type(value) is not list
        or len(value) != 2
        or type(value[0]) is not str
        or value[0] not in FIELDS
        or type(value[1]) is not int
        or not 0 <= value[1] < MAX_RECORDS
    ):
        raise CompiledError("COMPILED_ADDRESS")
    return Address(value[0], value[1])


def _wire(value):
    if type(value) is Address:
        return {"ref": [value.kind, value.position]}
    if type(value) is Scalar:
        return {"scalar": scalar_wire(value)}
    if type(value) is tuple:
        return [_wire(item) for item in value]
    if type(value) in (type(None), bool, int, str):
        return value
    raise CompiledError("COMPILED_VALUE")


def _read(value):
    if type(value) is dict:
        if tuple(value) == ("ref",):
            return address_read(value["ref"])
        if tuple(value) == ("scalar",):
            return scalar_read(value["scalar"])
        raise CompiledError("COMPILED_VALUE")
    if type(value) is list:
        return tuple(_read(item) for item in value)
    if type(value) in (type(None), bool, int, str):
        return value
    raise CompiledError("COMPILED_VALUE")


def encode(description: Description) -> bytes:
    if type(description) is not Description:
        raise CompiledError("COMPILED_DESCRIPTION")
    parameterized = any(
        record.address.kind == "parameter" for record in description.records
    )
    document = {
        "format": PARAMETERIZED_FORMAT if parameterized else FORMAT,
        "compatibility": _wire(description.compatibility),
        "producer": description.producer,
        "query": [description.query.kind, description.query.position],
        "members": [
            [
                name,
                [
                    [r.address.kind, r.address.position, _wire(r.values)]
                    for r in records
                ],
            ]
            for name, records in description.members
        ],
    }
    try:
        return json.dumps(
            document, ensure_ascii=False, separators=(",", ":"), allow_nan=False
        ).encode("utf-8")
    except (ValueError, TypeError, UnicodeError, RecursionError):
        raise CompiledError("COMPILED_ENCODING") from None


def _pairs(items):
    result = {}
    for key, value in items:
        if key in result:
            raise CompiledError("COMPILED_DUPLICATE_KEY")
        result[key] = value
    return result


def _integer(text):
    if len(text) > 20:
        raise CompiledError("COMPILED_INTEGER")
    value = int(text)
    if not -(1 << 63) <= value < (1 << 63):
        raise CompiledError("COMPILED_INTEGER")
    return value


def _no_float(_text):
    raise CompiledError("COMPILED_NUMBER")


# Quoted spans exactly as _bounded_scan reads them: a backslash escapes any next
# byte and an unterminated tail stays quoted.
_QUOTED = re.compile(rb'"[^"\\]*+(?:\\.[^"\\]*+)*+(?:"|\\?\Z)', re.DOTALL)
_SQUARE = bytes.maketrans(b"{}", b"[]")
_NOT_BRACKET = bytes(b for b in range(256) if b not in b"[]{}")
_NESTING_STEPS = bytes.maketrans(b"[{]}", b"\x01\x01\xff\xff")
_FAST_BYTES = 1 << 20  # bounds the accept-only path's transient memory


def nests_within(raw: bytes, bound: int) -> bool:
    """Whether no array or object of JSON bytes nests deeper than `bound`,
    counting brackets outside quoted spans without recursion. That is the
    exact depth of bytes json reads, and json nests no deeper in bytes it
    refuses, so a reader that refuses deeper bytes before json decodes them
    decides them by its bound and not by the interpreter's recursion limit."""

    # Bytes with no more opening brackets than the bound cannot nest deeper.
    if raw.count(b"[") + raw.count(b"{") <= bound:
        return True
    steps = _QUOTED.sub(b"", raw).translate(_NESTING_STEPS, _NOT_BRACKET)
    return max(accumulate(memoryview(steps).cast("b")), default=0) <= bound


def _shallow(raw: bytes) -> bool:
    """Accept-only: unquoted brackets balanced and at most MAX_DEPTH deep."""
    nest = _QUOTED.sub(b"", raw).translate(_SQUARE, _NOT_BRACKET)
    for _ in range(MAX_DEPTH):
        if not nest:
            return True
        nest = nest.replace(b"[]", b"")
    return not nest


def _bounded(raw: bytes) -> None:
    if type(raw) is not bytes or not 0 < len(raw) <= MAX_BYTES:
        raise CompiledError("COMPILED_BYTE_LIMIT")
    if len(raw) <= _FAST_BYTES and _shallow(raw):
        return
    _bounded_scan(raw)


def _bounded_scan(raw: bytes) -> None:
    # Check syntactic depth before the standard decoder can recurse. Quoted
    # brackets and escaped quotes never change structural depth.
    depth, quoted, escaped = 0, False, False
    for byte in raw:
        if quoted:
            if escaped:
                escaped = False
            elif byte == 92:
                escaped = True
            elif byte == 34:
                quoted = False
        elif byte == 34:
            quoted = True
        elif byte in (91, 123):
            depth += 1
            if depth > MAX_DEPTH:
                raise CompiledError("COMPILED_DEPTH_LIMIT")
        elif byte in (93, 125):
            depth -= 1
            if depth < 0:
                raise CompiledError("COMPILED_JSON")


def json_value(raw: bytes):
    """The same finite JSON boundary for the envelope and embedded contracts."""
    _bounded(raw)
    try:
        value = json.loads(
            raw.decode("utf-8"),
            object_pairs_hook=_pairs,
            parse_int=_integer,
            parse_float=_no_float,
            parse_constant=_no_float,
        )
        pending, count = [value], 0
        while pending:
            item = pending.pop()
            count += 1
            if count > MAX_VALUES:
                raise CompiledError("COMPILED_VALUE_LIMIT")
            if type(item) is str and len(item.encode("utf-8")) > MAX_TEXT_BYTES:
                raise CompiledError("COMPILED_TEXT_LIMIT")
            if type(item) is dict:
                pending.extend(item.keys())
                pending.extend(item.values())
            elif type(item) is list:
                pending.extend(item)
        return value
    except CompiledError:
        raise
    except (ValueError, TypeError, UnicodeError, RecursionError):
        raise CompiledError("COMPILED_JSON") from None


def decode(raw: bytes) -> Description:
    try:
        value = json_value(raw)
        if type(value) is not dict or tuple(value) != (
            "format",
            "compatibility",
            "producer",
            "query",
            "members",
        ):
            raise CompiledError("COMPILED_HEADER")
        if value["format"] not in (FORMAT, PARAMETERIZED_FORMAT):
            raise CompiledError("COMPILED_FORMAT")
        if type(value["producer"]) is not str or not value["producer"]:
            raise CompiledError("COMPILED_PRODUCER")
        members = value["members"]
        if type(members) is not list or len(members) != len(MEMBERS):
            raise CompiledError("COMPILED_MEMBERS")
        decoded, records = [], 0
        for expected, member in zip(MEMBERS, members, strict=True):
            if (
                type(member) is not list
                or len(member) != 2
                or member[0] != expected
                or type(member[1]) is not list
            ):
                raise CompiledError("COMPILED_MEMBERS")
            group = []
            for record in member[1]:
                records += 1
                if records > MAX_RECORDS:
                    raise CompiledError("COMPILED_RECORD_LIMIT")
                if type(record) is not list or len(record) != 3:
                    raise CompiledError("COMPILED_RECORD")
                address = address_read(record[:2])
                fields = _read(record[2])
                if type(fields) is not tuple or len(fields) != len(
                    FIELDS[address.kind]
                ):
                    raise CompiledError("COMPILED_FIELDS")
                group.append(Record(address, fields))
            decoded.append((expected, tuple(group)))
        compatibility = _read(value["compatibility"])
        if type(compatibility) is not tuple:
            raise CompiledError("COMPILED_COMPATIBILITY")
        result = Description(
            compatibility,
            value["producer"],
            address_read(value["query"]),
            tuple(decoded),
        )
        if encode(result) != raw:
            raise CompiledError("COMPILED_CANONICAL")
        return result
    except CompiledError:
        raise
    except (ValueError, TypeError, KeyError, IndexError, UnicodeError, RecursionError):
        raise CompiledError("COMPILED_JSON") from None


def content_pin(raw: bytes) -> str:
    _bounded(raw)
    return hashlib.sha256(
        CONTENT_DOMAIN + len(raw).to_bytes(8, "big") + raw
    ).hexdigest()


def declaration_values(owner) -> tuple:
    """The exact ``declaration`` record values of one live relation owner."""

    return (
        owner.identity.module_path,
        owner.module_position,
        owner.declaration_position,
        owner.identity.namespace.value,
        owner.identity.declaration_kind.value,
        owner.identity.declared_name,
        owner.let_position,
    )


_SCALAR_CONTAINERS = frozenset(
    {"operation", "aggregate_value", "window_value", "join_value", "set_value"}
)


def executed_operations(records, relation):
    """Operations reachable from one relation's own values, never across uses."""
    found, seen = set(), set()
    pending = list(records[relation].values)
    while pending:
        value = pending.pop()
        if type(value) is tuple:
            pending.extend(value)
            continue
        if (
            type(value) is not Address
            or value in seen
            or value.kind not in _SCALAR_CONTAINERS
        ):
            continue
        seen.add(value)
        if value.kind == "operation":
            found.add(value)
        pending.extend(records[value].values)
    return found


# Operators of an expression block use. A membership read's one operand is
# its left value; the others have no operand of their own.
BLOCK_READ_OPERATORS = (
    ("exists", "exists"),
    ("scalar", "scalar"),
    ("relation_membership", "in"),
    ("relation_membership", "not_in"),
)
# A Collect reads a let's whole ordered result unit as one collection value; it
# has no scalar value or column, so it is no BLOCK_READ_OPERATORS member and
# each of their readers decides about it on its own.
COLLECT_OPERATOR = ("collect", "collect")
# `now()` reads the statement clock and has no operand.
NOW_OPERATOR = ("scalar_call", "now")


def scalar_read_port(records, operation):
    """The producer output a scalar read operation reads through its block use.

    It is the producer's port whose ordinal is the block use's ``column``; an
    existence read, a missing use or a missing port has none.
    """
    uses = tuple(
        r
        for r in records.values()
        if r.address.kind == "expression_block_use" and r.get("operation") == operation
    )
    if len(uses) != 1 or records[operation].get("operator") != ("scalar", "scalar"):
        return None
    producer, column = uses[0].get("producer"), uses[0].get("column")
    ports = tuple(
        r.address
        for r in records.values()
        if r.address.kind == "port"
        and r.get("owner") == producer
        and r.get("ordinal") == column
    )
    return ports[0] if len(ports) == 1 and type(column) is int else None


def unit_position(record):
    """A unit's layout position; an inline let's units have none."""
    layout = record.get("layout")
    if type(layout) is not tuple or len(layout) != 5:
        raise CompiledError("COMPILED_LAYOUT")
    return layout[-1]


def reads_inline_limit(records, unit):
    """Whether a unit reads an inline (capturing) let's unit with a `limit`,
    itself or through the units it uses or reads as a block: such a `limit`
    may pick other tied rows in each read that MySQL merges a CTE into."""
    pending, seen = [unit], set()
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        seen.add(current)
        record = records[current]
        if (
            current.kind == "result"
            and record.get("limit") is not None
            and unit_position(record) is None
        ):
            return True
        pending.extend(
            r.get("producer")
            for r in records.values()
            if r.address.kind in ("use", "expression_block_use")
            and r.get("consumer") == current
        )
    return False


def inline_units(records, block_use):
    """The inline let units one capturing read renders, outermost first: an
    expression block use, or the use of a JOIN's right input read LATERAL."""
    chain, current = [], records[block_use].get("producer")
    while "layout" in FIELDS[current.kind] and unit_position(records[current]) is None:
        producers = tuple(
            r.get("producer")
            for r in records.values()
            if r.address.kind == "use" and r.get("consumer") == current
        )
        if current in chain or len(producers) != 1:
            raise CompiledError("COMPILED_INLINE_CHAIN")
        chain.append(current)
        current = producers[0]
    return tuple(chain)


def row_bindings(records, use):
    """The row bindings of one use's ports, each in port order.

    A JOIN producer's output port belongs to the JOIN input it reads, through
    the earlier JOINs of the same declaration; a row or window stage of the
    reading declaration carries the port it reads into that port's binding
    (the first port carrying each field) and computes a value of no binding;
    any other producer's row is one binding.
    """
    if use.kind == "expression_block_use":
        producer = records[use].get("producer")
        ports = []
        for address, record in records.items():
            if address.kind != "port":
                continue
            if type(record) is not Record or record.address != address:
                raise CompiledError("COMPILED_ROW_BINDING_PORT")
            if record.get("owner") == producer:
                ports.append(address)
        return (tuple(ports),)
    owner = records[records[use].get("consumer")].get("owner")
    groups: dict[Any, dict[Address, Address]] = {}
    for port in records[use].get("ports"):
        binding, chain = _carried(records, owner, port)
        if chain:
            groups.setdefault(binding, {}).setdefault(chain[-1].address, port)
    return tuple(tuple(ports.values()) for ports in groups.values())


def _carried(records, owner, port):
    """One port's row binding and the ports that carry it from that binding's
    input, the port first; no ports for a value a stage computes."""
    binding, chain, seen = None, [records[port]], set()
    while chain[-1].address not in seen:
        current = chain[-1]
        seen.add(current.address)
        unit = records[current.get("owner")]
        if unit.address.kind in ("row", "window") and unit.get("owner") == owner:
            if current.get("source").kind != "read":
                return None, []
            chain.append(records[records[current.get("source")].get("port")])
            continue
        if unit.address.kind != "join":
            break
        value = records[current.get("source")]
        if value.address.kind != "join_value":
            raise CompiledError("COMPILED_CAPTURE_BINDING")
        read = records[value.get("input")]
        binding = read.get("use")
        chain.append(records[read.get("port")])
        producer = records[binding].get("producer")
        if producer.kind != "join" or records[producer].get("owner") != unit.get(
            "owner"
        ):
            break
    return binding, chain


def captured_logical(records, read):
    """A captured field read's type: its port's, nullable when any port that
    carries the field from its binding's input is. An outer JOIN may
    null-extend the binding; neither a JOIN ON nor a WHERE narrows it."""
    use = records[records[read].get("use")]
    owner = records[use.get("consumer")].get("owner")
    _, chain = _carried(records, owner, records[read].get("port"))
    tag, nullability = records[records[read].get("port")].get("logical")
    if any(p.get("logical")[1] == "nullable" for p in chain):
        nullability = "nullable"
    return tag, nullability


def captured_reads(records):
    """Each captured field read with the capturing read and record it names.

    A captured read lies in the inline units of one capturing read; its record
    is the one of that read whose ports, one row binding, hold its port (None
    when no single record does). A read found twice is listed twice.
    """
    described: dict[Address, list[Record]] = {}
    for record in records.values():
        if record.address.kind == "capture_use":
            described.setdefault(record.get("read"), []).append(record)
    found: dict[Address, list[tuple[Address, Any]]] = {}
    for block, captures in described.items():
        for unit in inline_units(records, block):
            for value in unit_captured_reads(records, unit):
                port = records[value].get("port")
                owners = tuple(c.address for c in captures if port in c.get("ports"))
                found.setdefault(value, []).append(
                    (block, owners[0] if len(owners) == 1 else None)
                )
    return {read: tuple(pairs) for read, pairs in found.items()}


def unit_captured_reads(records, unit):
    """The captured field reads in one unit's own values, where its own
    alias is in scope; a read found twice is listed twice."""
    found, seen, pending = [], set(), list(records[unit].values)
    while pending:
        value = pending.pop()
        if type(value) is tuple:
            pending.extend(value)
            continue
        if type(value) is not Address or value in seen:
            continue
        seen.add(value)
        if value.kind in _SCALAR_CONTAINERS:
            pending.extend(records[value].values)
        elif value.kind == "read" and records[value].get("role") == "capture":
            found.append(value)
    return tuple(found)


def collection_source(records, port):
    """The Collect operation carried by a port, or no such closed lineage."""
    seen = set()
    while port not in seen:
        seen.add(port)
        record = records.get(port)
        if record is None:
            return None
        kind = record.address.kind
        if kind == "operation" and record.get("operator") == COLLECT_OPERATOR:
            return record
        if kind == "port":
            port = record.get("source")
        elif kind == "read":
            port = record.get("port")
        elif kind == "join_value":
            port = record.get("input")
        else:
            return None
    return None


def unnest_child_ports(records, record):
    collect = collection_source(records, record.get("source"))
    if collect is None:
        raise CompiledError("COMPILED_UNNEST_COLLECT")
    uses = tuple(
        r
        for r in records.values()
        if r.address.kind == "expression_block_use"
        and r.get("operation") == collect.address
    )
    if len(uses) != 1:
        raise CompiledError("COMPILED_UNNEST_COLLECT")
    return tuple(
        r.address
        for r in records.values()
        if r.address.kind == "port" and r.get("owner") == uses[0].get("producer")
    )


def unnest_field_source(records, record):
    """An Unnest field forwards one exact collected child occurrence."""
    owner = records[record.get("source")]
    if owner.address.kind != "unnest":
        return None
    children = unnest_child_ports(records, owner)
    ordinal = record.get("ordinal")
    if type(ordinal) is not int or not 0 <= ordinal < len(children):
        raise CompiledError("COMPILED_UNNEST_FIELD")
    return children[ordinal]


def selected_relations(records, entry):
    """Current execution closure; retained request roots are checked separately.

    A relation reaches its ``use`` producers and the producer of every
    expression block use whose operation it actually executes.
    """
    incoming, reads = {}, {}
    for record in records.values():
        if record.address.kind == "use":
            producer = record.get("producer")
            # S13's private Unnest has no relation/CTE identity.  Its exact
            # collection dependency is the paired left JOIN input, so the
            # right-use marker must not enter the relation closure as a node.
            if type(producer) is not Address or producer.kind != "unnest":
                incoming.setdefault(record.get("consumer"), []).append(producer)
        elif record.address.kind == "expression_block_use":
            reads.setdefault(record.get("consumer"), []).append(record)
    reached, pending = set(), [entry.get("terminal")]
    while pending:
        address = pending.pop()
        if address in reached:
            continue
        reached.add(address)
        pending.extend(incoming.get(address, ()))
        local = reads.get(address)
        if local:
            executed = executed_operations(records, address)
            pending.extend(
                read.get("producer")
                for read in local
                if read.get("operation") in executed
            )
    return frozenset(reached)


def selected_records(records, entry):
    """Follow the actual selected relation/scalar inputs, never a supplied set.

    A scalar read has no operand; it reaches the producer port its block use
    names, which no record value of a source scanned by no stage references.
    """
    reached = set()
    pending = list(selected_relations(records, entry))
    while pending:
        value = pending.pop()
        if type(value) is tuple:
            pending.extend(value)
        elif type(value) is Address and value not in reached:
            reached.add(value)
            pending.extend(records[value].values)
            if value.kind == "operation" and records[value].get("operator") == (
                "scalar",
                "scalar",
            ):
                pending.append(scalar_read_port(records, value))
    return frozenset(reached)


def predicate_calls(records, owner):
    """All actual row-predicate calls of one executable unit, in site order."""
    calls, position = [], 0
    while Address("predicate_call", position) in records:
        record = records[Address("predicate_call", position)]
        if record.get("owner") == owner.address:
            calls.append(record)
        position += 1
    return tuple(calls)


def positive_equalities(records, root):
    """Positive AND equality operations with two exact row reads, in order."""
    result, pending, seen = [], [root], set()
    while pending:
        address = pending.pop()
        if address in seen:
            continue
        seen.add(address)
        if address is None or address.kind != "operation":
            continue
        record = records[address]
        if record.get("operator") == ("binary", "and"):
            pending.extend(reversed(record.get("operands")))
        elif record.get("operator") == ("comparison", "==") and all(
            child.kind == "read" for child in record.get("operands")
        ):
            result.append(record)
    return tuple(result)


def _compiled_int_literal(records, values, address):
    """An `Int` literal's value, a negative one (a unary minus) too."""
    record = records[address]
    if address.kind == "literal" and record.get("tag") == "Int":
        return values[address]
    if address.kind == "operation" and record.get("operator") == ("unary", "-"):
        value = _compiled_int_literal(records, values, record.get("operands")[0])
        return None if value is None else -value
    return None


def compiled_equality(records, address):
    """The operands of a compiled `a == b`, or of the `a != b` of
    `not (a != b)` (`_equality`), or None."""
    record = records[address]
    operator, operands = record.get("operator"), record.get("operands")
    if operator == ("comparison", "=="):
        return operands
    if operator == ("not", "not") and operands[0].kind == "operation":
        inner = records[operands[0]]
        if inner.get("operator") == ("comparison", "!="):
            return inner.get("operands")
    return None


def compiled_fixing_literal(records, values, tag, address):
    """`_fixing_literal` of compiled records: `x == address` holds for one
    value of `x`, of type `tag` or ("Float") the `Float` image of an `Int`,
    at most. ``values`` maps each literal to its value, a binding's where
    the literal is a slot."""
    if tag == "Int":
        return _compiled_int_literal(records, values, address) is not None
    while address.kind == "operation" and records[address].get("operator") == (
        "unary",
        "-",
    ):
        address = records[address].get("operands")[0]
    value = records[address].get("value") if address.kind == "literal" else None
    if value is None or tag not in ("Text", "Float"):
        return False
    if tag == "Text":
        return value.tag == "Text"
    return value.tag in ("Int", "Float") and abs(values[address]) < 2**53


def compiled_group_key_links(records, aggregate, values):
    """`group_key_links` of a compiled grouped aggregate without JOIN, read
    from its records: for each key, the port of the aggregate's input whose
    value it is a one-to-one image of (None when no port is), the first key
    that WHERE or HAVING makes it equal to and whether they fix its value,
    or the keys its value reads fix it. ``values`` maps each literal to its
    value, a binding's where the literal is a slot."""

    owner = aggregate.get("owner")

    def local(address):
        # A port of this query's own stages or aggregate: a chain stops at
        # its input, whose field is the key's source, as live reads it.
        relation = records[records[address].get("owner")]
        return (
            relation.address.kind in ("row", "aggregate")
            and relation.get("owner") == owner
        )

    def origin(address):
        # The value a plain read chain stands for: a port or an operation.
        while True:
            if address.kind == "read" and records[address].get("role") == "value":
                address = records[address].get("port")
            elif (
                address.kind == "port"
                and local(address)
                and records[address].get("source").kind == "read"
            ):
                address = records[address].get("source")
            else:
                return address

    def computed(address):
        # The value a port of this query's own `let` computes, or None.
        source = records[address].get("source") if address.kind == "port" else None
        if (
            source is not None
            and source.kind in ("operation", "literal", "null_literal")
            and local(address)
        ):
            return source
        return None

    def image(address):
        # The origin a closed `Int` form maps one to one (`_injective_int_operand`).
        address = origin(address)
        address = computed(address) or address
        if address.kind != "operation":
            return address
        record = records[address]
        operator, operands = record.get("operator"), record.get("operands")
        if record.get("logical")[0] != "Int":
            return None
        if operator == ("unary", "-"):
            return image(operands[0])
        if operator in (("binary", "+"), ("binary", "-"), ("binary", "*")):
            for value, constant in (operands, operands[::-1]):
                literal = _compiled_int_literal(records, values, constant)
                if literal is not None and (operator[1] != "*" or literal != 0):
                    return image(value)
        return None

    keys = tuple(records[read].get("port") for read in aggregate.get("keys"))
    origins = tuple(origin(port) for port in keys)
    ports = tuple(
        record.address
        for record in records.values()
        if record.address.kind == "port"
        and record.get("owner") == aggregate.get("input")
    )
    sources = []
    for port in keys:
        target = image(port)
        matches = tuple(item for item in ports if origin(item) == target)
        sources.append(matches[0] if target is not None and matches else None)
    address, predicates = aggregate.get("input"), []
    while address.kind == "row" and records[address].get("owner") == owner:
        if records[address].get("stage") == "where":
            predicates.append(records[address].get("predicate"))
        address = records[address].get("input")
    predicates.extend(
        record.get("predicate")
        for record in records.values()
        if record.address.kind == "row"
        and record.get("stage") == "satisfying"
        and record.get("input") == aggregate.address
    )

    def index(address):
        found = tuple(i for i, item in enumerate(origins) if item == origin(address))
        return found[0] if len(found) == 1 else None

    def is_int(position):
        return records[keys[position]].get("logical")[0] == "Int"

    parent, fixed = list(range(len(keys))), [False] * len(keys)

    def root(position):
        while parent[position] != position:
            position = parent[position]
        return position

    pending = list(reversed(predicates))
    while pending:
        address = pending.pop()
        if address is None or address.kind != "operation":
            continue
        record = records[address]
        operator, operands = record.get("operator"), record.get("operands")
        if (equality := compiled_equality(records, address)) is not None:
            operator, operands = ("comparison", "=="), equality
        if operator == ("binary", "and"):
            pending.extend(reversed(operands))
        elif operator == ("null_test", "is_null"):
            found = index(operands[0])
            if found is not None:
                fixed[found] = True
        elif operator == ("comparison", "=="):
            left, right = (index(item) for item in operands)
            if left is not None and right is not None:
                if is_int(left) and is_int(right):
                    low, high = sorted((root(left), root(right)))
                    parent[high] = low
                continue
            for found, side, other in (
                (left, operands[0], operands[1]),
                (right, operands[1], operands[0]),
            ):
                tag = None if found is None else records[keys[found]].get("logical")[0]
                # A `Float` key is no such key: `f == 0.0` keeps 0.0 and -0.0.
                tag = tag if tag in ("Int", "Text") else None
                if side.kind == "operation" and records[side].get("operator") == (
                    "cast",
                    "int_to_float",
                ):
                    found = index(records[side].get("operands")[0])
                    tag = "Float" if found is not None and is_int(found) else None
                if found is not None and compiled_fixing_literal(
                    records, values, tag, other
                ):
                    fixed[found] = True
    equal = tuple(root(i) for i in range(len(keys)))
    plain = {
        item
        for position, item in enumerate(origins)
        if item.kind == "port" and computed(item) is None and is_int(position)
    }

    def reads_plain(address, seen):
        address = origin(address)
        address = computed(address) or address
        if address in plain or address.kind in ("literal", "null_literal"):
            return True
        if address.kind != "operation" or address in seen:
            return False
        operands, pending = [], list(records[address].get("operands"))
        while pending:
            item = pending.pop()
            if type(item) is tuple:
                pending.extend(item)
            else:
                operands.append(item)
        return all(reads_plain(item, seen | {address}) for item in operands)

    for position, item in enumerate(origins):
        if (
            computed(item) is not None
            and sources[position] is None
            and equal.count(equal[position]) == 1
            and reads_plain(item, frozenset())
        ):
            fixed[position] = True
    constant = tuple(
        any(fixed[j] for j in range(len(keys)) if equal[j] == equal[i])
        for i in range(len(keys))
    )
    return tuple(sources), equal, constant


def compiled_where_fixed_ports(records, row, facts):
    """`where_fixed_fields` of a compiled row: for the WHERE of a body
    without JOIN, the ports of the row's input that a top-level `and`
    conjunct fixes, to one value (True) or only to NULL (False), under the
    literal values of `facts`, a binding's where a literal is a slot."""
    # A capturing let's rows render inline, without a layout position: its
    # WHERE runs once per outer row and fixes nothing (`where_fixed_fields`).
    if (
        row.address.kind != "row"
        or row.get("stage") != "where"
        or unit_position(row) is None
    ):
        return {}
    # A JOIN body's WHERE reads the JOIN, past the body's own `let` rows.
    address = row.get("input")
    while address.kind == "row" and records[address].get("owner") == row.get("owner"):
        address = records[address].get("input")
    if address.kind == "join":
        return {}
    values = {f.address: f.value for f in facts}

    def port(address):
        # The input port a plain read reads, or None.
        if address.kind != "read" or records[address].get("role") != "value":
            return None
        target = records[address].get("port")
        return target if records[target].get("owner") == row.get("input") else None

    def tag(address):
        return None if address is None else records[address].get("logical")[0]

    fixed, pending = {}, [row.get("predicate")]
    while pending:
        address = pending.pop()
        if address is None or address.kind != "operation":
            continue
        record = records[address]
        operator, operands = record.get("operator"), record.get("operands")
        if operator == ("binary", "and"):
            pending.extend(reversed(operands))
        elif operator == ("null_test", "is_null"):
            found = port(operands[0])
            if found is not None:
                fixed.setdefault(found, False)
        elif (equality := compiled_equality(records, address)) is not None:
            for side, other in (equality, equality[::-1]):
                found = port(side)
                kind = tag(found) if tag(found) in ("Int", "Text") else None
                if side.kind == "operation" and records[side].get("operator") == (
                    "cast",
                    "int_to_float",
                ):
                    found = port(records[side].get("operands")[0])
                    kind = "Float" if tag(found) == "Int" else None
                if found is not None and compiled_fixing_literal(
                    records, values, kind, other
                ):
                    fixed[found] = True
    return fixed


def predicate_equalities(records, owner):
    """A JOIN's positive ON equalities in normalized ON order, once per occurrence,
    written by hand or in a mandatory call's body, that keep a key's
    distinctions (`keeps_key_distinctions`, PL.134)."""
    from pietto.semantic.join_fanout import keeps_key_distinctions

    if owner.address.kind != "join":
        return ()
    return tuple(
        equality
        for equality in positive_equalities(records, owner.get("predicate"))
        if keeps_key_distinctions(
            *(
                records[records[read].get("port")].get("logical")[0]
                for read in equality.get("operands")
            )
        )
    )


def predicate_identity(node):
    """Source declaration or call coordinates; identity, never a proof alone."""
    span = node.span
    return (
        span.path,
        span.line,
        span.column,
        span.end_line,
        span.end_column,
        getattr(node, "name", None),
    )


def any_context(node):
    from pietto import ast_nodes as ast

    kinds = {
        ast.JoinOnClause: "on",
        ast.WhereClause: "where",
        ast.SelectItem: "select",
        ast.LetBinding: "let",
        ast.QueryLetDeclaration: "let",
        ast.AnyExpr: "any",
    }
    kind = kinds.get(type(node))
    if kind is None:
        raise CompiledError("COMPILED_ANY_CONTEXT")
    return kind


def predicate_binding_position(records, use, ports):
    """Authored row occurrence ordinal, retaining gaps left by SEMI/ANTI."""
    if use.kind == "expression_block_use":
        return 0
    consumer = records[records[use].get("consumer")]
    binding, _ = _carried(records, consumer.get("owner"), ports[0])
    origin = records[binding if binding is not None else use]
    unit = records[origin.get("consumer")]
    return (
        unit.get("ordinal") + 1
        if (unit.address.kind == "join" and origin.get("ordinal") == 1)
        else 0
    )
