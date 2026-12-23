"""S01's driver, scalar encoder, helper loader and child pump; importing never opens a DB."""

from __future__ import annotations

from collections import Counter
from datetime import datetime, timezone
from decimal import Decimal
import hashlib
import importlib.metadata
import importlib.util
import json
import os
from pathlib import Path
import selectors
import struct
import subprocess
import sys
import time
from uuid import UUID

ROOT = Path(__file__).resolve().parents[1]
HELPERS = {
    "_pietto_execution_cases",
    "_pietto_target_conformance_resources",
    "_pietto_target_conformance_observation",
    "_pietto_mysql_native_prepared",
    "_pietto_sql_emission",
    "_pietto_target_conformance_cases",
    "_pietto_results_product",
    "_pietto_results_nested",
    "_pietto_results_nested_interop",
    "_pietto_sql_emission_aggregates",
    "_pietto_sql_emission_collect",
    "_pietto_sql_emission_decoder",
    "_pietto_sql_emission_document",
    "_pietto_sql_emission_joins",
    "_pietto_sql_emission_mysql",
    "_pietto_sql_emission_parameters",
    "_pietto_sql_emission_public",
    "_pietto_sql_emission_requirements",
    "_pietto_sql_emission_results",
    "_pietto_sql_emission_scalars",
    "_pietto_sql_emission_select",
    "_pietto_sql_emission_sets",
    "_pietto_sql_emission_stages",
    "_pietto_sql_emission_state",
    "_pietto_sql_emission_values",
    "_pietto_sql_emission_windows",
}


def helper(name):
    if name not in HELPERS:
        raise ValueError("unregistered helper")
    dependencies = {
        "_pietto_mysql_native_prepared": ("_pietto_target_conformance_resources",),
        "_pietto_target_conformance_observation": (
            "_pietto_target_conformance_resources",
        ),
        "_pietto_target_conformance_cases": (
            "_pietto_sql_emission",
            "_pietto_mysql_native_prepared",
            "_pietto_sql_emission_parameters",
            "_pietto_sql_emission_public",
        ),
        "_pietto_sql_emission_aggregates": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_collect": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_decoder": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_aggregates",
            "_pietto_sql_emission_collect",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_joins",
            "_pietto_sql_emission_mysql",
            "_pietto_sql_emission_parameters",
            "_pietto_sql_emission_requirements",
            "_pietto_sql_emission_results",
            "_pietto_sql_emission_scalars",
            "_pietto_sql_emission_select",
            "_pietto_sql_emission_sets",
            "_pietto_sql_emission_stages",
            "_pietto_sql_emission_values",
            "_pietto_sql_emission_windows",
        ),
        "_pietto_sql_emission_document": ("_pietto_sql_emission",),
        "_pietto_sql_emission_joins": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_mysql": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_parameters": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
        ),
        "_pietto_sql_emission_public": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_decoder",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_parameters",
            "_pietto_sql_emission_requirements",
            "_pietto_sql_emission_select",
        ),
        "_pietto_sql_emission_requirements": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
        ),
        "_pietto_sql_emission_results": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_scalars": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_parameters",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_select": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_sets": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_stages": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_values": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_parameters",
            "_pietto_sql_emission_state",
        ),
        "_pietto_sql_emission_windows": (
            "_pietto_sql_emission",
            "_pietto_sql_emission_document",
            "_pietto_sql_emission_state",
        ),
    }
    for dependency in dependencies.get(name, ()):
        helper(dependency)
    path = ROOT / "tests" / (name + ".py")
    if name not in sys.modules:
        spec = importlib.util.spec_from_file_location(name, path)
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        spec.loader.exec_module(module)
    module = sys.modules[name]
    if Path(module.__file__).resolve() != path.resolve():
        raise ValueError("foreign helper")
    return module


def scalar(value):
    if value is None:
        return {"kind": "null"}
    if type(value) is bool:
        return {"kind": "bool", "value": value}
    if type(value) is int:
        return {"kind": "int", "value": str(value)}
    if type(value) is float:
        return {"kind": "float", "bits": struct.pack(">d", value).hex()}
    if type(value) is str:
        return {"kind": "text", "value": value}
    if type(value) is bytes:
        return {"kind": "bytes", "value": value.hex()}
    if isinstance(value, Decimal):
        sign, digits, exponent = value.as_tuple()
        coefficient = int("".join(map(str, digits))) * (-1 if sign else 1)
        return {"kind": "decimal", "coefficient": str(coefficient), "scale": -exponent}
    if isinstance(value, datetime):
        return {"kind": "datetime", "value": value.isoformat(timespec="microseconds")}
    if isinstance(value, UUID):
        return {"kind": "uuid", "value": value.hex}
    raise TypeError("unregistered scalar carrier: " + type(value).__name__)


def runtime_identity():
    cases = helper("_pietto_execution_cases")
    result = {
        "python": sys.version,
        "executable": sys.executable,
        "versions": {},
        "origins": {},
        "libraries": {},
        "modules": {},
    }
    for name in cases.PINS:
        dist = importlib.metadata.distribution(name)
        result["versions"][name] = dist.version
        result["origins"][name] = str(dist.locate_file(""))
        for file in dist.files or ():
            path = Path(str(dist.locate_file(file))).resolve()
            if ".so" in path.name and path.is_file():
                result["libraries"][str(path)] = hashlib.sha256(
                    path.read_bytes()
                ).hexdigest()
    for module, distribution in (
        ("psycopg", "psycopg"),
        ("mysql.connector", "mysql-connector-python"),
        ("adbc_driver_manager", "adbc-driver-manager"),
        ("adbc_driver_postgresql", "adbc-driver-postgresql"),
        ("pyarrow", "pyarrow"),
    ):
        result["modules"][module] = str(
            Path(
                str(
                    importlib.metadata.distribution(distribution).locate_file(
                        module.replace(".", "/") + "/__init__.py"
                    )
                )
            ).resolve()
        )
    return result


def verify_submission(observed, sql, parameters, route):
    if observed["sql"] != sql or observed["parameters"] != parameters:
        raise ValueError("statement/value correspondence")
    method = "cmd_stmt_execute" if route == "mysql_rows" else "execute"
    submits = [c for c in observed["api_calls"] if c["method"] == method]
    if route == "mysql_rows":
        wrappers = [c for c in observed["api_calls"] if c["method"] == "execute"]
        if (
            len(wrappers) != 1
            or wrappers[0]["values"] != parameters
            or wrappers[0]["sql"] is not None
        ):
            raise ValueError("native helper argument correspondence")
    if len(submits) != 1 or submits[0]["values"] != parameters:
        raise ValueError("native submitted values")
    preparations = [
        c for c in observed["api_calls"] if c["method"] == "cmd_stmt_prepare"
    ]
    if route == "mysql_rows":
        if len(preparations) != 1 or preparations[0]["sql"] != sql:
            raise ValueError("native submitted SQL")
    elif submits[0]["sql"] != sql:
        raise ValueError("submitted SQL")


def failure(exc, password):
    return {
        "type": type(exc).__name__,
        "sqlstate": getattr(exc, "sqlstate", None),
        "vendor_code": getattr(exc, "errno", None),
        "message": str(exc).replace(password, "<redacted>")[:4096],
    }


class Driver:
    """One explicit experiment connection, with observations at actual API calls."""

    def __init__(self, config):
        self.config = config
        self.route = config["route"]
        self.target = config["target"]
        self.active = None
        self.controls = []
        self.connect()

    def connect(self):
        c = self.config
        user = c.get("user", "pietto_query")
        if type(user) is not str or user not in ("pietto_query", "pietto_subset"):
            raise ValueError("closed experimental query role")
        if self.route == "postgres_adbc":
            import adbc_driver_postgresql.dbapi as api

            uri = (
                f"postgresql://{user}:{c['password']}@127.0.0.1:{c['port']}/phase66"
                "?sslmode=disable&gssencmode=disable&passfile=/dev/null&connect_timeout=10"
                "&options=-c%20statement_timeout%3D10000%20-c%20client_encoding%3DUTF8"
                "%20-c%20search_path%3Dpublic%20-c%20timezone%3DUTC"
            )
            self.connection = api.connect(uri, autocommit=True)
        elif self.route == "postgres_rows":
            import psycopg

            self.connection = psycopg.connect(
                host="127.0.0.1",
                port=c["port"],
                dbname="phase66",
                user=user,
                password=c["password"],
                autocommit=True,
                connect_timeout=10,
                sslmode="disable",
                gssencmode="disable",
                passfile="/dev/null",
                cursor_factory=psycopg.RawCursor,
                options="-c statement_timeout=10000 -c client_encoding=UTF8 -c search_path=public -c timezone=UTC",
            )
        else:
            import mysql.connector

            self.connection = mysql.connector.connect(
                host="127.0.0.1",
                port=c["port"],
                database="phase66",
                user=user,
                password=c["password"],
                connection_timeout=10,
                read_timeout=20,
                write_timeout=10,
                use_pure=True,
                autocommit=True,
                charset="utf8mb4",
                collation="utf8mb4_0900_bin",
                ssl_ca=c["ca"],
                ssl_verify_cert=True,
                ssl_verify_identity=False,
                tls_versions=["TLSv1.2", "TLSv1.3"],
                get_warnings=False,
                raise_on_warnings=False,
                consume_results=False,
            )

    def control(self, sql):
        options = (
            {"adbc_stmt_kwargs": {"adbc.postgresql.use_copy": False}}
            if self.route == "postgres_adbc"
            else {}
        )
        with self.connection.cursor(**options) as cursor:
            cursor.execute(sql)
        self.controls.append({"sql": sql, "returned": True})

    def query(self, sql, parameters=(), *, use_copy=True, early=False):
        record = {
            "sql": sql,
            "parameters": [scalar(x) for x in parameters],
            "api_calls": [],
            "actual": [],
            "raw_actual": [],
            "metadata": [],
            "pulls": [],
            "source_terminal": "not_observed",
            "statement_cleanup": "not_started",
            "stage": "execute",
            "started_at": datetime.now(timezone.utc).isoformat(),
            "options": {"use_copy": use_copy, "batch_size_hint_bytes": 1}
            if self.route == "postgres_adbc"
            else {},
        }
        tick = time.monotonic()
        cursor = None
        previous = sys.getprofile()

        def observe(frame, event, result):
            if previous:
                previous(frame, event, result)
            if event != "call":
                return
            local, name = frame.f_locals, frame.f_code.co_name
            owner = local.get("self")
            if owner is cursor and name in ("execute", "_bind"):
                values = local.get("params", local.get("parameters", ()))
                if hasattr(values, "num_columns"):
                    values = tuple(
                        values.column(i)[0].as_py() for i in range(values.num_columns)
                    )
                record["api_calls"].append(
                    {
                        "method": name,
                        "sql": local.get("query", local.get("operation")),
                        "values": [scalar(v) for v in (values or ())],
                    }
                )
            elif owner is self.connection and name in (
                "cmd_stmt_prepare",
                "cmd_stmt_execute",
            ):
                record["api_calls"].append(
                    {
                        "method": name,
                        "sql": local["statement"].decode()
                        if name == "cmd_stmt_prepare"
                        else None,
                        "values": [scalar(v) for v in local.get("data", ())],
                        "statement_id": local.get("statement_id"),
                    }
                )

        native_rows = []
        try:
            if self.route == "mysql_rows":
                cursor = helper("_pietto_mysql_native_prepared").NativeStatement(
                    self.connection
                )
                self.active = cursor
                sys.setprofile(observe)
                cursor.prepare(sql)
                cursor.execute(tuple(parameters))
                record["metadata"] = cursor.record["result_metadata"]
                record["execute_returned_before_pull"] = True
                record["rowcount_observed"] = getattr(cursor, "rowcount", None)
                record["pgresult_rows_observed"] = getattr(
                    getattr(cursor, "pgresult", None), "ntuples", None
                )
                record["stage"] = "fetch"
                while True:
                    batch, terminal = self.connection.get_rows(
                        count=1, binary=True, columns=cursor.columns, read_timeout=20
                    )
                    record["pulls"].append(len(batch))
                    record["raw_actual"].extend(
                        [[scalar(v) for v in row] for row in batch]
                    )
                    decoded = [
                        tuple(
                            v.decode("utf-8")
                            if type(v) is bytes and column[8] != 63
                            else v
                            for v, column in zip(row, cursor.columns, strict=True)
                        )
                        for row in batch
                    ]
                    native_rows.extend(decoded)
                    if terminal is not None:
                        cursor.record["terminal"] = {
                            "kind": "rowset_eof",
                            "packet": terminal,
                        }
                        record["source_terminal"] = "native_rowset_eof"
                        break
                    if early:
                        break
                record["native"] = cursor.record
            else:
                options = (
                    {
                        "adbc_stmt_kwargs": {
                            "adbc.postgresql.use_copy": use_copy,
                            "adbc.postgresql.batch_size_hint_bytes": 1,
                        }
                    }
                    if self.route == "postgres_adbc"
                    else {}
                )
                cursor = self.connection.cursor(**options)
                self.active = cursor
                sys.setprofile(observe)
                if self.route == "postgres_adbc" and parameters:
                    import pyarrow as pa

                    types = (
                        [pa.int64(), pa.string(), pa.string(), pa.int32()]
                        if sql
                        == helper("_pietto_execution_cases").PARAMETER_SQL["postgres"]
                        else [
                            {
                                bool: pa.bool_(),
                                int: pa.int64(),
                                float: pa.float64(),
                                str: pa.string(),
                            }[type(v)]
                            for v in parameters
                        ]
                    )
                    bound = pa.record_batch(
                        [
                            pa.array([v], type=t)
                            for v, t in zip(parameters, types, strict=True)
                        ],
                        names=["p" + str(i + 1) for i in range(len(parameters))],
                    )
                    cursor.execute(sql, bound)
                elif self.route == "postgres_rows":
                    cursor.execute(sql, tuple(parameters), prepare=True)
                else:
                    cursor.execute(sql)
                record["metadata"] = [list(column) for column in cursor.description]
                if self.route == "postgres_adbc":
                    for column in record["metadata"]:
                        # ADBC reports Arrow DataType objects, not DB-API integer codes.
                        column[1] = str(column[1])
                record["execute_returned_before_pull"] = True
                record["rowcount_observed"] = getattr(cursor, "rowcount", None)
                record["pgresult_rows_observed"] = getattr(
                    getattr(cursor, "pgresult", None), "ntuples", None
                )
                record["stage"] = "fetch"
                if self.route == "postgres_adbc":
                    reader = cursor.fetch_record_batch()
                    record["arrow_schema"] = [
                        {
                            "ordinal": i,
                            "name": f.name,
                            "type": str(f.type),
                            "nullable": f.nullable,
                            "metadata": {
                                k.hex(): v.hex() for k, v in (f.metadata or {}).items()
                            },
                        }
                        for i, f in enumerate(reader.schema)
                    ]
                    try:
                        while True:
                            try:
                                batch = reader.read_next_batch()
                            except StopIteration:
                                record["source_terminal"] = "arrow_StopIteration"
                                break
                            record["pulls"].append(batch.num_rows)
                            native_rows.extend(
                                tuple(
                                    batch.column(i)[j].as_py()
                                    for i in range(batch.num_columns)
                                )
                                for j in range(batch.num_rows)
                            )
                            if early:
                                break
                    finally:
                        reader.close()
                else:
                    while True:
                        batch = cursor.fetchmany(1)
                        record["pulls"].append(len(batch))
                        if not batch:
                            record["source_terminal"] = "empty_fetchmany"
                            break
                        native_rows.extend(batch)
                        if early:
                            break
            record["stage"] = "returned"
        except Exception as exc:
            record["error"] = failure(exc, self.config["password"])
        finally:
            sys.setprofile(previous)
            record["actual"] = [[scalar(v) for v in row] for row in native_rows]
            if cursor is not None:
                try:
                    cursor.close()
                    record["statement_cleanup"] = "close_returned"
                except Exception as exc:
                    record["statement_cleanup"] = "failed"
                    record["cleanup_error"] = failure(exc, self.config["password"])
            record["elapsed_seconds"] = time.monotonic() - tick
        if len(native_rows) > 16 or len(json.dumps(record).encode()) > 1024 * 1024:
            raise ValueError("observation budget exceeded")
        return record, native_rows

    def close(self):
        self.connection.close()


def check_values(record, case, route):
    expected = helper("_pietto_execution_cases").expected_rows(case, route)

    def bag(rows):
        return Counter(json.dumps(x, sort_keys=True) for x in rows)

    return bag(record["actual"]) == bag(expected)


def _send_control(child, message):
    data = json.dumps(message).encode("utf-8") + b"\n"
    if len(data) > 4096:
        raise ValueError("control reply limit exceeded")
    if child.stdin.write(data) != len(data):
        raise RuntimeError("incomplete control reply")


def _pump_child(child, dispatch, *, initial=None, seconds=180):
    """S01 JSON-line control channel: one owner, explicit bytes, bounded reap."""
    if not 0 < seconds <= 180:
        raise ValueError("control deadline outside existing bound")
    assert child.stdout and child.stderr
    selector = selectors.DefaultSelector()
    pending, stderr = bytearray(), bytearray()
    total, terminal = 0, False
    deadline = time.monotonic() + seconds
    primary = None
    try:
        for stream in (child.stdout, child.stderr):
            os.set_blocking(stream.fileno(), False)
            selector.register(stream, selectors.EVENT_READ)
        if initial is not None:
            _send_control(child, initial)
        while selector.get_map():
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("registered child control timeout")
            for key, _ in selector.select(min(0.2, remaining)):
                try:
                    data = os.read(key.fd, 65536)
                except BlockingIOError:
                    continue
                if not data:
                    selector.unregister(key.fileobj)
                    if key.fileobj is child.stdout:
                        if pending:
                            raise RuntimeError("incomplete control frame at EOF")
                        if not terminal:
                            raise RuntimeError("registered child missing terminal")
                    continue
                if key.fileobj is child.stderr:
                    if len(stderr) + len(data) > 4096:
                        raise RuntimeError("child stderr limit exceeded")
                    stderr.extend(data)
                    continue
                total += len(data)
                if total > 32 * 1024 * 1024:
                    raise RuntimeError("child control stream limit exceeded")
                pending.extend(data)
                # Consume every complete frame from this read before any select.
                while b"\n" in pending:
                    frame, _, pending = pending.partition(b"\n")
                    if len(frame) > 16 * 1024 * 1024:
                        raise RuntimeError("child control frame limit exceeded")
                    if terminal:
                        raise RuntimeError("control message after terminal")
                    message = json.loads(frame.decode("utf-8"))
                    if (
                        type(message) is not dict
                        or type(message.get("event")) is not str
                    ):
                        raise ValueError("invalid child control message")
                    dispatch(message)
                    terminal = message["event"] == "result"
                if len(pending) > 16 * 1024 * 1024:
                    raise RuntimeError("child control frame limit exceeded")
        # Both pipes have been drained; exit is still a separate required fact.
        child.wait(timeout=min(10, max(0.001, deadline - time.monotonic())))
        if child.returncode:
            raise RuntimeError("registered child failed")
        return bytes(stderr)
    except BaseException as error:
        primary = error
        error.add_note("captured child stderr bytes: " + str(len(stderr)))
        raise
    finally:
        selector.close()
        try:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=5)
        except BaseException as cleanup:
            if primary is None:
                raise
            primary.add_note("owned child reap failure: " + type(cleanup).__name__)
