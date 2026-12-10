"""Phase67 result fixtures: sources, contracts and case manifests. The installed
product run they fed retired with the private modules (lane l5ci)."""

from __future__ import annotations

import hashlib
import importlib
import importlib.metadata
import importlib.util
import json
from pathlib import Path
import sys
from typing import TYPE_CHECKING, Any, cast

if TYPE_CHECKING:
    pass


def _helper(name):
    path = Path(__file__).with_name(name + ".py").resolve()
    if name not in sys.modules:
        spec = importlib.util.spec_from_file_location(name, path)
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        spec.loader.exec_module(module)
    filename = sys.modules[name].__file__
    if filename is None or Path(filename).resolve() != path:
        raise ValueError("foreign integration helper")
    return cast(Any, sys.modules[name])


def _whole():
    return _helper("_pietto_results_conformance")


def _nested():
    return _helper("_pietto_results_nested")


def _nested_interop():
    return _helper("_pietto_results_nested_interop")


def _nested_ipc():
    return _helper("_pietto_results_nested_ipc")


FORMAT = "pietto.result-product.v1"
BIG = 9007199254740993
LOW, HIGH = -(2**63), 2**63 - 1
PRODUCTS = (
    "project_result_contract",
    "project_result_binding",
    "project_arrow_result",
    "project_result_contract_pure_boundary",
    "project_result_contract_portable",
    "project_scalar_meaning",
    "project_result_reader",
    "project_arrow_interop",
    "project_result_ingress",
    "project_result_ipc",
)
CASES = (
    "postgres",
    "mysql",
    "neutral_reuse",
    "foreign_root",
    "ordered_fields",
    "empty",
    "all_null",
    "null_bool_arity",
    "producer_mismatch",
    "coordinated_mutation",
    "owned",
    "limits",
    "batch_corruption",
    "no_reconstruction",
    "contract_documents",
    "contract_substitutions",
    "contract_identity",
    "contract_independence",
    "contract_pure",
    "contract_limits",
    "contract_malformed",
    "contract_order_substitution",
    "contract_live_grafts",
    "integer_widths",
    "integer_adaptation",
    "scalar_mixed",
    "scalar_refusals",
    "scalar_batches",
    "scalar_identity",
    "scalar_codec",
    "text_values",
    "text_binding",
    "text_requests",
    "text_empty_null",
    "text_resources",
    "text_supplied",
    "text_value_substitution",
    "text_codec",
    "decimal_values",
    "decimal_bindings",
    "decimal_requests",
    "decimal_context",
    "decimal_empty_null",
    "decimal_resources",
    "decimal_supplied",
    "decimal_substitution",
    "decimal_codec",
    "meaning_premise",
    "timestamp_values",
    "timestamp_policy",
    "uuid_values",
    "uuid_policy",
    "temporal_empty_mixed",
    "temporal_resources",
    "temporal_correspondence",
    "temporal_codec",
    "finite_mixed_values",
    "finite_empty",
    "finite_all_null",
    "carrier_labels",
    "carrier_label_refusals",
    "finite_resources",
    "finite_correspondence",
    "finite_codec",
    "reader_values",
    "reader_empty_null",
    "reader_extent",
    "reader_terminal",
    "reader_lifecycle",
    "reader_limits",
    "reader_rechunk",
    "reader_identity",
    "reader_correspondence",
    "reader_incremental",
    "ownership_copy",
    "ownership_borrow",
    "ownership_transfer",
    "c_schema_array",
    "c_schema_requests",
    "c_stream_values",
    "c_stream_terminal",
    "c_protocol_lifetime",
    "cpu_protocol_resources",
    "interop_correspondence",
    "ingress_rows",
    "ingress_batch",
    "ingress_reader",
    "ingress_parity",
    "ingress_refusals",
    "ingress_ownership",
    "ingress_resources",
    "ingress_independence",
    "ipc_roundtrip",
    "ipc_boundary_truncation",
    "ipc_mid_message_truncation",
    "ipc_completion",
    "ipc_metadata",
    "ipc_corruption",
    "ipc_limits",
    "ipc_lifecycle",
    "ipc_uuid_representation",
    "ipc_correspondence",
)

CASES += (
    _whole().GROUPS + _nested().GROUPS + _nested_interop().GROUPS + _nested_ipc().GROUPS
)


def source(target):
    return f"""shape Row:
    id: Int
    other: Int | None
source rows: Row = {target}.table("opaque.result.fixture")
table result:
    from rows
    select:
        renamed = id
        other
"""


def emission_input(target, *, lower=LOW, upper=HIGH):
    storage = "pg_int8" if target == "postgres" else "my_bigint"
    return json.dumps(
        {
            "format": "pietto.emission-contract.v1",
            "target": {
                "family": target,
                "release": "18.6" if target == "postgres" else "8.4.12",
            },
            "sources": [
                {
                    "scan": "relation_rows",
                    "selector": {
                        "module": "main.pietto",
                        "kind": "source",
                        "name": "rows",
                    },
                    "relation": {
                        "namespace": "public" if target == "postgres" else "phase66",
                        "name": "rows",
                    },
                    "fields": [
                        {
                            "ordinal": i,
                            "name": name,
                            "column": name,
                            "representation": {
                                "storage": {"kind": storage},
                                "nullable": bool(i),
                                "domain": {
                                    "kind": "int_range",
                                    "min": str(lower),
                                    "max": str(upper),
                                },
                            },
                        }
                        for i, name in enumerate(("id", "other"))
                    ],
                    "premises": [
                        {"key": key, "scope": "source", "value": True}
                        for key in ("row_domain_matches", "read_only_object")
                    ],
                }
            ],
            "environment": [
                {
                    "key": "client_encoding",
                    "scope": "statement",
                    "value": "UTF8" if target == "postgres" else "utf8mb4",
                },
                {
                    "key": "operator_environment",
                    "scope": "statement",
                    "value": "builtin_only",
                },
            ],
        }
    ).encode()


def build_neutral(directory, sources):
    from pietto._project.check import check_project_parse_only
    from pietto._project.model import build_empty_project_semantic_result
    from pietto._project.project_completed_semantics import (
        build_project_completed_semantic_result,
        ProjectConcreteCompletedSemanticResult,
    )
    from pietto._project.project_query_block_ir import build_project_query_block_ir
    from pietto._project.project_query_block_ir_verification import (
        verify_project_query_block_ir,
        build_project_query_block_ir_analysis_bundle,
    )
    from pietto._project.project_sql_plan import build_project_sql_plan
    from pietto._project.project_sql_plan_verification import verify_project_sql_plan

    directory.mkdir()
    (directory / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    for name, text in sources.items():
        (directory / name).write_text(text, encoding="utf-8")
    parsed = check_project_parse_only(directory)
    assert parsed.ok
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(parsed)
    )
    assert isinstance(completed, ProjectConcreteCompletedSemanticResult)
    ir = build_project_query_block_ir(completed)
    bundle = build_project_query_block_ir_analysis_bundle(
        verify_project_query_block_ir(ir)
    )
    (owner,) = tuple(o for o in ir.owners if o.definition.name == "result")
    plan = build_project_sql_plan(completed, bundle, owner)
    checked = verify_project_sql_plan(plan, completed, bundle, owner)
    assert checked.verified
    return checked


def build_source(directory, target):
    from pietto._project.project_sql_emission import emit_project_sql

    checked = build_neutral(directory, {"main.pietto": source(target)})
    outcome = emit_project_sql(checked, emission_input(target))
    assert outcome.status == "VERIFIED" and outcome.artifact is not None
    return checked, outcome.artifact


def observations(target, *, lower=LOW, upper=HIGH):
    from pietto._project.project_result_binding import ProducerObservation

    return tuple(
        ProducerObservation(
            i,
            name,
            target,
            "pg_int8" if target == "postgres" else "my_bigint",
            lower,
            upper,
        )
        for i, name in enumerate(("renamed", "other"))
    )


def refused(action):
    from pietto._project.project_result_contract import ResultError

    try:
        action()
    except ResultError as exc:
        return exc.category
    raise AssertionError("negative witness unexpectedly accepted")


def width_storage(target, bits):
    return {
        "postgres": {16: "pg_int2", 32: "pg_int4", 64: "pg_int8"},
        "mysql": {16: "my_smallint", 32: "my_int", 64: "my_bigint"},
    }[target][bits]


# S05 fixtures and oracles remain inert when imported in the Arrow-free core.
TEXT_LABELS = ("renamed", "maybe_text", "number", "flag", "ratio")
TEXT_VALUES = (
    "",
    "a",
    "A",
    "中",
    "😀",
    "é",
    "e\u0301",
    "x",
    "x ",
    " \t",
    "repeat",
    "repeat",
    "abcdef中😀",
)
TEXT_HEX = (
    "",
    "61",
    "41",
    "e4b8ad",
    "f09f9880",
    "c3a9",
    "65cc81",
    "78",
    "7820",
    "2009",
    "726570656174",
    "726570656174",
    "616263646566e4b8adf09f9880",
)
TEXT_LENGTHS = (0, 1, 1, 1, 1, 1, 2, 1, 2, 2, 6, 6, 8)


def text_expected(
    bits, *, mixed=True, state="values", all_nullable=False
) -> dict[str, Any]:
    # Literals are independent expectations, never derived from a product constructor.
    count = 5 if mixed else 2
    size = 13 if state == "values" else 0 if state == "empty" else 2
    columns = [
        list(TEXT_VALUES),
        [None if i % 2 == 0 else v for i, v in enumerate(TEXT_VALUES)],
        [7] * 13,
        [True] * 13,
        ["8000000000000000"] * 13,
    ][:count]
    utf8 = [list(TEXT_HEX), [None if i % 2 == 0 else v for i, v in enumerate(TEXT_HEX)]]
    lengths = [
        list(TEXT_LENGTHS),
        [None if i % 2 == 0 else v for i, v in enumerate(TEXT_LENGTHS)],
    ]
    if state != "values":
        columns = [[None] * size for _ in range(count)]
        utf8 = [[None] * size for _ in range(2)]
        lengths = [[None] * size for _ in range(2)]
    return dict(
        types=["string" if bits == 32 else "large_string"] * 2
        + (["int16", "bool", "double"] if mixed else []),
        labels=list(TEXT_LABELS[:count]),
        nullable=[bool(all_nullable or i == 1) for i in range(count)],
        columns=columns,
        utf8=utf8,
        codepoints=lengths,
    )


def text_value_oracle(snapshot, bits):
    if not _exact(snapshot, text_expected(bits)):
        raise ValueError("Text exact sequence/NULL/UTF8 correspondence")


def decimal_literal(coefficient, scale, *, trailing=0, negative_zero=False):
    from decimal import Decimal

    digits = tuple(int(c) for c in str(abs(coefficient))) + (0,) * trailing
    return Decimal((int(coefficient < 0 or negative_zero), digits, -scale - trailing))


TEMPORAL_NAMES = (
    "stamp",
    "optional_stamp",
    "identifier",
    "optional_identifier",
    "number",
    "flag",
    "ratio",
    "label",
    "amount",
)
TEMPORAL_LABELS = (
    "occurred_at",
    "maybe_time",
    "key_value",
    "maybe_key",
    "number",
    "flag",
    "ratio",
    "label",
    "amount",
)


def temporal_source(target, *, mixed=False, all_nullable=False, projection=None):
    kinds = (
        "Timestamp",
        "Timestamp",
        "UUID",
        "UUID",
        "Int",
        "Bool",
        "Float",
        "Text",
        "Decimal(39, 4)",
    )[: 9 if mixed else 4]
    text = "shape Row:\n" + "".join(
        f"    {name}: {kind}{' | None' if all_nullable or i in (1, 3, 7) else ''}\n"
        for i, (name, kind) in enumerate(
            zip(TEMPORAL_NAMES[: len(kinds)], kinds, strict=True)
        )
    )
    projection = tuple(range(len(kinds))) if projection is None else projection
    labels = (
        TEMPORAL_LABELS
        if projection == tuple(range(len(kinds)))
        else tuple(f"selected_{i}" for i in range(len(projection)))
    )
    return (
        text
        + f'source rows: Row = {target}.table("opaque.result.fixture")\ntable result:\n    from rows\n    select:\n'
        + "".join(
            f"        {labels[i]} = {TEMPORAL_NAMES[position]}\n"
            for i, position in enumerate(projection)
        )
    )


def temporal_input(target, *, mixed=False, all_nullable=False):
    doc = json.loads(emission_input(target))
    descriptions = [
        (
            dict(
                kind="pg_timestamp" if target == "postgres" else "my_datetime",
                fractional_seconds=6,
            ),
            dict(kind="timestamp"),
        ),
        (
            dict(
                kind="pg_timestamp" if target == "postgres" else "my_datetime",
                fractional_seconds=6,
            ),
            dict(kind="timestamp"),
        ),
        (
            dict(kind="pg_uuid" if target == "postgres" else "my_uuid_bytes"),
            dict(kind="uuid", encoding="standard_bytes"),
        ),
        (
            dict(kind="pg_uuid" if target == "postgres" else "my_uuid_bytes"),
            dict(kind="uuid", encoding="standard_bytes"),
        ),
    ]
    if mixed:
        descriptions += [
            (
                dict(kind=width_storage(target, 32)),
                dict(kind="int_range", min="-100", max="100"),
            ),
            (
                dict(kind="pg_bool" if target == "postgres" else "my_bool01"),
                dict(kind="bool01"),
            ),
            (
                dict(kind="pg_float8" if target == "postgres" else "my_double"),
                dict(kind="finite_float", format="binary64"),
            ),
            (
                dict(kind="pg_text")
                if target == "postgres"
                else dict(kind="my_varchar", length=8),
                dict(
                    kind="text",
                    max_characters=8,
                    encoding="UTF8" if target == "postgres" else "utf8mb4",
                    collation="C" if target == "postgres" else "utf8mb4_0900_bin",
                    padding="NO PAD",
                ),
            ),
            (
                dict(
                    kind="pg_numeric" if target == "postgres" else "my_decimal",
                    precision=39,
                    scale=4,
                ),
                dict(kind="decimal", precision=39, scale=4),
            ),
        ]
    doc["sources"][0]["fields"] = [
        dict(
            ordinal=i,
            name=TEMPORAL_NAMES[i],
            column=TEMPORAL_NAMES[i],
            representation=dict(
                storage=storage,
                domain=domain,
                nullable=bool(all_nullable or i in (1, 3, 7)),
            ),
        )
        for i, (storage, domain) in enumerate(descriptions)
    ]
    return json.dumps(doc).encode()


# Independent calendar/byte corpus; coefficients/ticks are literal expectations.
TIME_COMPONENTS = (
    (1000, 1, 1, 0, 0, 0, 0),
    (1969, 12, 31, 23, 59, 59, 999999),
    (1970, 1, 1, 0, 0, 0, 0),
    (1970, 1, 1, 0, 0, 0, 1),
    (2000, 2, 29, 12, 34, 56, 123456),
    (2024, 2, 29, 23, 59, 59, 999999),
    (9000, 1, 1, 0, 0, 0, 1),
    (9999, 12, 31, 23, 59, 59, 499999),
    (1970, 1, 1, 0, 0, 0, 0),
    (1970, 1, 1, 0, 0, 0, 0),
)
UUID_HEX = (
    "00112233445566778899aabbccddeeff",
    "00000000000000000000000000000000",
    "ffffffffffffffffffffffffffffffff",
    "0123456789abcdeffedcba9876543210",
    "00110022003300440055006600770088",
    "00112233445566778899aabbccddeeff",
    "ffffffffffffffffffffffffffffffff",
    "00000000000000000000000000000000",
    "00112233445566778899aabbccddeeff",
    "00112233445566778899aabbccddeeff",
)
TEMPORAL_NULLS = (0, 3, 5, 8, 9)
TEMPORAL_DECIMAL = 123456789012345678901234567890123456789


def temporal_rows(target, *, mixed=False):
    from datetime import datetime
    from uuid import UUID

    result = []
    for i, (components, identifier) in enumerate(
        zip(TIME_COMPONENTS, UUID_HEX, strict=True)
    ):
        stamp = datetime(*components)
        data = bytes.fromhex(identifier)
        value = UUID(bytes=data) if target == "postgres" else data
        row = [
            stamp,
            None if i in TEMPORAL_NULLS else stamp,
            value,
            None if i in TEMPORAL_NULLS else value,
        ]
        if mixed:
            row += [
                7,
                True if target == "postgres" else 1,
                -0.0,
                None if i in TEMPORAL_NULLS else "é",
                decimal_literal(TEMPORAL_DECIMAL, 4),
            ]
        result.append(row)
    return result


# S08 fixtures use legal sources; these constants are independent of the mapper.
FINITE_NAMES = (
    "small",
    "medium",
    "large",
    "flag",
    "ratio",
    "text",
    "wide_text",
    "amount",
    "wide_amount",
    "stamp",
    "identifier",
    "binary_identifier",
    "other",
)
FINITE_LABELS = tuple("selected_" + name for name in FINITE_NAMES)
FINITE_TYPES = (
    "int16",
    "int32",
    "int64",
    "bool",
    "double",
    "string",
    "large_string",
    "decimal128(9, 2)",
    "decimal256(65, 30)",
    "timestamp[us]",
    "extension<arrow.uuid>",
    "fixed_size_binary[16]",
    "int16",
)


def finite_expected(
    *, state="values", labels=True, all_nullable=False, wide=False
) -> dict[str, Any]:
    first = [
        1,
        222,
        BIG,
        False,
        "8000000000000000",
        "",
        "c3a9",
        "1234",
        "9876543210987654321098765432109876543210",
        -1,
        "00112233445566778899aabbccddeeff",
        "ffeeddccbbaa99887766554433221100",
        -7,
    ]
    second = [
        0,
        0,
        -BIG,
        True,
        "0000000000000000",
        "65cc81",
        "f09f9880",
        "0",
        "0",
        951827696123456,
        "00000000000000000000000000000000",
        "ffffffffffffffffffffffffffffffff",
        9,
    ]
    rows = [
        first,
        second,
        [None if i % 2 else v for i, v in enumerate(first)],
        list(first),
    ]
    if state == "empty":
        rows = []
    elif state == "null":
        rows = [[None] * 13 for _ in range(2)]
    elif state == "one":
        rows = rows[:1]
    elif state == "first_null":
        rows = [[None] * 13, *rows]
    types: list[str] = list(FINITE_TYPES)
    if wide:
        types[5], types[7] = "large_string", "decimal256(9, 2)"
    return dict(
        fields=[
            dict(
                ordinal=i,
                label="repeated" if labels and i in (0, 5, 12) else label,
                type=types[i],
                nullable=bool(all_nullable or i % 2),
                metadata=None,
            )
            for i, label in enumerate(FINITE_LABELS)
        ],
        rows=rows,
        valid=[[v is not None for v in row] for row in rows],
        schema_metadata=None,
    )


READER_GROUPS = (
    "reader_values",
    "reader_empty_null",
    "reader_extent",
    "reader_terminal",
    "reader_lifecycle",
    "reader_limits",
    "reader_rechunk",
    "reader_identity",
    "reader_correspondence",
    "reader_incremental",
)


def reader_expected(usages, *, state="COMPLETE", pulls=None) -> dict[str, Any]:
    rows = charge = 0
    descriptors = []
    for i, (count, logical, retained) in enumerate(usages):
        descriptors.append([i, rows, count, logical, retained])
        rows += count
        charge += max(logical, retained)
    return dict(
        state=state,
        rows=rows,
        batches=len(usages),
        charge=charge,
        pulls=len(usages) + 1 if pulls is None else pulls,
        descriptors=descriptors if state == "COMPLETE" else [],
        complete=state == "COMPLETE",
    )


# Independent physical allowances: S08 original four-row mixed has A=630/R=528;
# its slices retain R=528. These are fixture arithmetic, not product receipts.
READER_LAYOUTS = {
    "whole": ((4, 630, 528),),
    "uneven": ((1, 175, 528), (2, 330, 528), (1, 175, 528)),
    "empty_interleaved": (
        (0, 12, 12),
        (1, 175, 528),
        (0, 12, 12),
        (2, 330, 528),
        (1, 175, 528),
        (0, 12, 12),
    ),
}


def protocol_expected(**kwargs) -> dict[str, Any]:
    expected = finite_expected(**kwargs)
    expected["fields"][10]["metadata"] = {}
    return expected


def interop_stream_expected(
    usages,
    rows,
    *,
    failure=None,
    early=False,
    counts=None,
    input_state=None,
    borrow=False,
) -> dict[str, Any]:
    sizes = [u[0] for u in usages]
    counts = sizes if counts is None else counts
    state = input_state or (
        "FAILED" if failure else "CLOSED_INCOMPLETE" if early else "COMPLETE"
    )
    before_input = "OPEN" if early else state
    return dict(
        before=[
            "FAILED" if failure else "EXPORTED" if early else "EXHAUSTED",
            before_input,
        ],
        after=[
            "FAILED" if failure else "CLOSED_INCOMPLETE" if early else "CLOSED",
            state,
        ],
        after_foreign=before_input,
        source_complete=state == "COMPLETE",
        charge=sum(max(logical, retained) for _, logical, retained in usages),
        descriptors=[
            [n, logical, retained, logical, retained, 0 if borrow else retained * 2]
            for n, logical, retained in usages
        ],
        chunks=sizes,
        rows=rows,
        error=failure,
        foreign_error="ArrowInvalid" if failure else None,
        source_rows=sum(u[0] for u in usages),
        competing="READER_CLAIMED",
        closes=1,
        reads=len(counts)
        if early
        or failure == "LIMIT"
        or (failure == "READER_EXTENT" and len(counts) > len(usages))
        else len(counts) + 1,
    )


INGRESS_GROUPS = (
    "ingress_rows",
    "ingress_batch",
    "ingress_reader",
    "ingress_parity",
    "ingress_refusals",
    "ingress_ownership",
    "ingress_resources",
    "ingress_independence",
)
INGRESS_USAGES = {
    "values": (630, 528),
    "empty": (12, 12),
    "null": (321, 274),
    "first_null": (778, 659),
}


def ingress_stream_expected(usages, rows, *, route="raw", nullable=False, **kwargs):
    expected = interop_stream_expected(usages, rows, **kwargs)
    snapshots = []
    start = 0
    for count in expected["chunks"]:
        value = protocol_expected(all_nullable=nullable)
        value["rows"] = rows[start : start + count]
        value["valid"] = [[v is not None for v in row] for row in value["rows"]]
        snapshots.append(value)
        start += count
    expected.update(
        route=route,
        pre_read=0,
        provider_calls=int(route == "protocol"),
        snapshots=snapshots,
    )
    return expected


def ipc_envelope(payload, extent, batches=1, contract_digest=bytes(32)):
    """Independent test framing; no product writer/decoder supplies these fields."""
    import struct

    return (
        struct.pack(
            ">12sQQQ32s32s",
            b"PIETTO-IPC1\0",
            extent,
            batches,
            len(payload),
            contract_digest,
            hashlib.sha256(payload).digest(),
        )
        + payload
    )


def _exact(left, right):
    return json.dumps(left, sort_keys=True, allow_nan=False) == json.dumps(
        right, sort_keys=True, allow_nan=False
    )
