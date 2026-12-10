"""Closed native metadata/carrier checks and general product control regressions."""

from copy import deepcopy
from dataclasses import replace
from types import SimpleNamespace

import pytest

from _pietto_execution_rows_cases import seven_artifact, seven_rows, build
from pietto._project.project_result_output import prepare_output
from pietto._project.project_execution_reader import (
    bind_native_output,
    decode_native_rows,
)
from pietto._project.project_result_contract import ResultError
from pietto._project import project_execution as execution
from pietto._project import project_execution_postgres as pg
import _pietto_execution_postgres as old


def adbc_metadata():
    names = (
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
    types = (
        "timestamp[us]",
        "timestamp[us]",
        "extension<arrow.uuid>",
        "extension<arrow.uuid>",
        "int32",
        "bool",
        "double",
        "string",
        "extension<arrow.opaque[storage_type=string, type_name=numeric, vendor_name=PostgreSQL]>",
    )
    typnames = (
        "timestamp",
        "timestamp",
        "uuid",
        "uuid",
        "int4",
        "bool",
        "float8",
        "text",
        "numeric",
    )
    return [
        dict(
            ordinal=i,
            name=n,
            type=t,
            nullable=True,
            # The pinned driver names every column's type; numeric alone also
            # keeps its deprecated ADBC:postgresql:typname.
            metadata={b"POSTGRESQL:type".hex(): pg.encode().hex()}
            | (
                {b"ADBC:postgresql:typname".hex(): b"numeric".hex()}
                if pg == "numeric"
                else {}
            ),
        )
        for i, (n, t, pg) in enumerate(zip(names, types, typnames, strict=True))
    ]


def test_qualified_adbc_carriers_and_coordinated_damage(tmp_path):
    output = prepare_output(seven_artifact(tmp_path / "compiled", "postgres"))
    meta = adbc_metadata()
    original = list(seven_rows("postgres")[0])
    raw = list(original)
    raw[8] = str(original[8])
    _, values = decode_native_rows(output, "postgres_adbc", meta, (raw,))
    assert values == (tuple(original),)
    for index, value in (
        (2, b"short"),
        (2, original[2].bytes),
        (2, "00112233445566778899aabbccddeeff"),
        (8, "NaN"),
        (8, "1e100"),
        (8, "1.00001"),
        (6, float("inf")),
        (4, True),
    ):
        damaged = list(raw)
        damaged[index] = value
        with pytest.raises(ResultError):
            decode_native_rows(output, "postgres_adbc", meta, (raw, damaged))
    for index, member, value in (
        (2, "type", "binary"),
        (
            2,
            "type",
            "extension<arrow.opaque[storage_type=binary, type_name=uuid, vendor_name=PostgreSQL]>",
        ),
        (2, "metadata", {}),
        (2, "metadata", {b"ADBC:postgresql:typname".hex(): b"uuid".hex()}),
        (8, "metadata", {b"ADBC:postgresql:typname".hex(): b"numeric".hex()}),
        (8, "type", "string"),
        (4, "type", "int64"),
        (0, "type", "timestamp[us, tz=UTC]"),
        (1, "ordinal", 0),
    ):
        damaged = deepcopy(meta)
        damaged[index][member] = value
        with pytest.raises(ResultError):
            bind_native_output(output, "postgres_adbc", damaged)
    with pytest.raises(ResultError):
        bind_native_output(output, "mysql_rows", meta)
    wrong = replace(
        output.contract.scalar_meaning.entries[2].law, byte_order="little_endian"
    )
    entry = output.contract.scalar_meaning.entries[2]
    object.__setattr__(entry, "law", wrong)
    with pytest.raises(ValueError):
        bind_native_output(output, "postgres_adbc", meta)


@pytest.mark.parametrize("control", ("cancel", "deadline"))
@pytest.mark.parametrize("close_fails", (False, True))
def test_computed_general_request_and_control_after_payload(
    tmp_path, monkeypatch, control, close_fails
):
    artifact = build(tmp_path, "postgres", "T_row_direct", "query_bind").artifact
    output = prepare_output(artifact)
    access = execution.PostgresAccess(
        "127.0.0.1", 5432, "test", "pietto_query", "private", "disable"
    )
    request = execution.prepare_execution(artifact, access, output=output)
    assert execution.execution_arguments(request)
    connection = old.Connection()
    old.install(monkeypatch, connection)
    stream = pg.PostgresExecution(request)

    class Payload:
        rows = batches = bytes = 0
        nested = False

        def __init__(self, *args):
            pass

        def accept(self, rows):
            if control == "cancel":
                stream.cancel()
            else:
                assert stream._started is not None
                stream._started -= request.limits.seconds + 1
            return SimpleNamespace(close=close)

    def close():
        closed.append(True)
        if close_fails:
            raise OSError("injected payload cleanup")

    closed = []
    monkeypatch.setattr(pg, "ExecutionPayloads", Payload)
    expected_error = execution.ExecutionError if control == "cancel" else TimeoutError
    with pytest.raises(expected_error):
        with stream:
            next(stream)
    assert closed == [True]
    assert stream.outcome.delivery == "FAILED"
    assert (
        stream.outcome.primary is not None
        and stream.outcome.primary.kind == expected_error.__name__
    )
    assert bool(stream.outcome.cleanup_failures) is close_fails
    assert connection.closed and stream.control_joined


@pytest.mark.parametrize("route", ("postgres_adbc", "mysql_rows"))
def test_data_only_transport_checks_calls_and_raw_values(route):
    from _pietto_execution_rows_probe import check_transport

    uuid = {"kind": "uuid", "value": "00112233445566778899aabbccddeeff"}
    row = [{"kind": "int", "value": "1"}, uuid]
    # The pinned ADBC driver reads uuid as arrow.uuid; MySQL BINARY(16) stays bytes.
    native = [row[0], uuid if route == "postgres_adbc" else dict(uuid, kind="bytes")]
    record = dict(
        rows=[row],
        transaction="COMMIT_ACK",
        cleanup="CLOSED",
        raw=dict(
            sql="synthetic",
            parameters=[],
            actual=[native],
            raw_actual=[native],
            metadata=[
                ["n", 8, None, None, None, None, 0, 0, 63],
                ["u", 254, None, None, None, None, 0, 0, 63],
            ],
            api_calls=[dict(method="execute", sql="synthetic", values=[])],
            native=dict(close_send="complete_no_ack", unread_final=False),
            source_terminal="arrow_StopIteration"
            if route == "postgres_adbc"
            else "native_rowset_eof",
            statement_cleanup="close_returned",
        ),
        native_calls=[
            dict(method="cmd_stmt_prepare", event="call", sql="synthetic"),
            dict(method="cmd_stmt_execute", event="call", arguments=[], statement_id=1),
            dict(method="get_rows", event="return", rows=[native], eof={}),
            dict(method="cmd_stmt_close", event="return", statement_id=1),
        ],
    )
    import json

    record = json.loads(json.dumps(record))  # Native records cross this boundary.
    check_transport(record, route, "synthetic", [])
    for kind in ("call", "raw", "terminal", "fetch"):
        damaged = deepcopy(record)
        if kind == "raw":
            damaged["raw"]["actual"][0][0]["value"] = "2"
        elif kind == "terminal":
            damaged["transaction"] = "UNKNOWN"
        elif route == "mysql_rows":
            if kind == "call":
                damaged["native_calls"][0]["sql"] = "foreign"
            else:
                damaged["native_calls"][2]["rows"] = []
        else:
            damaged["raw"]["api_calls"][0]["sql"] = "foreign"
        with pytest.raises(ValueError):
            check_transport(damaged, route, "synthetic", [])
