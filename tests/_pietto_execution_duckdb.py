"""A compiled DuckDB B1 query and Arrow inputs for the `duckdb_arrow` route
(docs/spec/duckdb-arrow-route-v1.md). The project is `_pietto_sql_duckdb`'s
`orders` source, or with `joined` its three sources over the `orders` and
`customers` tables; tables are built from the caller's PyArrow module, so
this helper imports no PyArrow itself."""

from __future__ import annotations

import json
import struct
from collections.abc import Sequence
from pathlib import Path
from typing import Any

from _pietto_sql_duckdb import (
    FIELDS,
    HEADER,
    JOINED_HEADER,
    PROJECTION,
    TYPED_FIELDS,
    TYPED_HEADER,
    asof_joins,
    contract,
    fenced_ctes,
    filtered,
    joined_contract,
    source_entry,
    write,
)

from pietto import execution

ROWS = (
    (1, 5, "a", True, 1.5),
    (2, 10, None, False, -0.0),
    (3, 15, "c", True, 2.5),
    (4, -(2**63), "", False, -1.0),
    (5, 2**63 - 1, "é", True, 0.0),
)
COLUMNS = ("id", "amount", "note", "ok", "price")
# `customers` rows (id, name, rate): ids 5, 10 and 15 are amounts of ROWS.
CUSTOMERS = ((1, "p", 2.5), (5, "a", 0.5), (10, "x", None), (15, "c", -0.0))


def compiled(
    root: Path, body: str | None = None, *, typed: bool = False
) -> execution.CompiledQuery:
    """compile_query of `body` (the filtered `>=` query by default) over the
    tier 1 `orders` source, or over the TYPED_HEADER one."""
    body = filtered(">=") if body is None else body
    header, fields = (TYPED_HEADER, TYPED_FIELDS) if typed else (HEADER, FIELDS)
    write(root, body, contract(source_entry(fields=fields)), header)
    return checked(
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query" if body.startswith("query") else "table",
            name="result",
            dialect="duckdb",
            emission_contract="contract.json",
        )
    )


def checked(query: execution.CompiledQuery) -> execution.CompiledQuery:
    """`query`, its emission checked against the rules for multiple stages
    (`fenced_ctes`) when it is staged, and for asof JOINs (`asof_joins`)."""
    document = json.loads(query.emission)  # pyright: ignore[reportArgumentType]
    if document["sql"].startswith("WITH "):
        fenced_ctes(document)
    if " ASOF " in document["sql"]:
        asof_joins(document)
    return query


def projection(root: Path) -> execution.CompiledQuery:
    return compiled(root, PROJECTION)


def joined(
    root: Path,
    body: str,
    header: str = JOINED_HEADER,
    document: dict[str, Any] | None = None,
) -> execution.CompiledQuery:
    """compile_query of `body` over the three joined sources, or over
    `header`'s sources with the contract `document`."""
    write(root, body, joined_contract() if document is None else document, header)
    return checked(
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query" if body.startswith("query") else "table",
            name="result",
            dialect="duckdb",
            emission_contract="contract.json",
        )
    )


def customers(pa: Any, rows: tuple[tuple[Any, ...], ...] = CUSTOMERS) -> Any:
    """The `customers` table of `rows`."""
    types = (pa.int64(), pa.string(), pa.float64())
    return pa.table(
        {
            name: pa.array([row[k] for row in rows], type=types[k])
            for k, name in enumerate(("id", "name", "rate"))
        }
    )


def orders(pa: Any, rows: tuple[tuple[Any, ...], ...] = ROWS, **columns: Any) -> Any:
    """The `orders` table of `rows`, each named column replaced by an array."""
    types = (pa.int64(), pa.int64(), pa.string(), pa.bool_(), pa.float64())
    arrays = {
        name: pa.array([row[k] for row in rows], type=types[k])
        for k, name in enumerate(COLUMNS)
    }
    arrays.update(columns)
    return pa.table(arrays)


def events(pa: Any, rows: Sequence[tuple[Any, ...]], **columns: Any) -> Any:
    """The TYPED_HEADER table of `rows`, each named column replaced."""
    types = (
        pa.int64(),
        pa.date32(),
        pa.timestamp("us"),
        pa.decimal128(12, 2),
        pa.decimal128(38, 10),
    )
    names = tuple(name for name, _kind, _nullable in TYPED_FIELDS)
    arrays = {
        name: pa.array([row[k] for row in rows], type=types[k])
        for k, name in enumerate(names)
    }
    arrays.update(columns)
    return pa.table(arrays)


def restated(pa: Any, table: Any, rows: int, *changes: tuple[bytes, bytes]) -> Any:
    """`table` as PyArrow reads it from an IPC stream, which it does not validate:
    the one batch states `rows` rows, and each of `changes` replaced bytes."""
    stream = pa.BufferOutputStream()
    with pa.ipc.new_stream(stream, table.schema) as writer:
        writer.write_table(table)
    data = stream.getvalue().to_pybytes()
    messages = pa.ipc.MessageReader.open_stream(data)
    messages.read_next_message()  # The schema.
    batch = messages.read_next_message().metadata.to_pybytes()
    stated = batch.replace(struct.pack("<q", table.num_rows), struct.pack("<q", rows))
    for old, new in ((batch, stated), *changes):
        assert data.count(old) == 1 and len(old) == len(new)
        data = data.replace(old, new)
    return pa.ipc.open_stream(data).read_all()


def run(pa: Any, query: execution.CompiledQuery, table: Any, **arguments: Any) -> Any:
    """Every delivered row as a dict, and the handle, of one attempt."""
    arguments.setdefault("parameters", {"min_amount": 10} if query.parameters else None)
    handle = execution.execute(
        query,
        route="duckdb_arrow",
        access=execution.DuckDBArrowInput("orders", table),
        premise=None,
        **arguments,
    )
    with handle as result:
        rows = [row for batch in result for row in pa.record_batch(batch).to_pylist()]
    return rows, handle


def bag(rows: list[dict[str, Any]]) -> list[tuple[Any, ...]]:
    """A multiset of rows: B1 has no ordering."""
    return sorted((tuple(row.items()) for row in rows), key=repr)
