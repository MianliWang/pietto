"""Closed native metadata/carrier checks and general product control regressions."""

from copy import deepcopy

import pytest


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
