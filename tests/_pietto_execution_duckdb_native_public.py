"""The Phase79 DuckDB native qualification's cells through public entries only.

The frozen producer `_pietto_execution_duckdb_native_probe.py` instruments the
Python route `pietto.execution._duckdb` (its driver, connection, threads,
clock and owner). An installed native wheel runs `duckdb_arrow` in its
extension, so those instruments see nothing there. This producer runs the same
cells and sub-cases with `pietto.execution`'s public names and PyArrow alone,
each process a fresh `-I -B` interpreter of the installed prefix, C12 in a new
network namespace with empty HOME, TMPDIR and working directory. The frozen
checker's own matchers judge every public fact against the frozen oracle
with the preregistered Decimal cases below. A fact or sub-case unique to the
Python route is listed in PYTHON_ONLY with the public fact proposed in its place and is never
judged here; X1 and X2 are two such proposals, run on a slow public JOIN.

    run --out NEW [--cell C]...   facts.jsonl, expected.json, identity.json
    judge RUN [RUN]               the public verdict of each run; with two
                                  runs also the differential of their facts
"""

from __future__ import annotations

import argparse
import functools
import gc
import importlib
import importlib.metadata
import json
import os
import platform
import socket
import subprocess
import sys
import threading
import time
from collections import Counter
from datetime import date
from decimal import Decimal
from pathlib import Path
from typing import Any

TESTS = Path(__file__).resolve().parent
if str(TESTS) not in sys.path:
    sys.path.append(str(TESTS))

import _pietto_execution_duckdb_native_cases as cases  # noqa: E402

CHECKER = "_pietto_execution_duckdb_native_check"
ORACLE = "_pietto_execution_duckdb_native_oracle"
RUN = (
    "import importlib, sys; sys.path.insert(0, sys.argv[1]); "
    "importlib.import_module(sys.argv[2]).write_expected(sys.argv[3])"
)
UNIT = "U2"
UNIT_SECONDS = 60 * 60
# Facts only the Python route has, each with the public fact proposed for it.
PYTHON_ONLY_KEYS = {
    "calls": "J2's record of the Python driver's connect/register/unregister/"
    "close calls; public: O (end, transaction, cleanup), `recorded` and C12's "
    "unchanged HOME/TMPDIR/cwd",
    "modules": "the `duckdb`/`_duckdb` Python modules loaded; public: the "
    "installed distribution's RECORD (the engine is in the extension)",
    "captured": "the patched `capture`'s calls; public: X3, a prefix whose "
    "pyarrow is another version, refused before capture",
    "hook_errors": "errors of J2's hooks; no public counterpart (no hooks)",
    "E": "loaded extensions read on the route's connection; public: C12's "
    "network namespace and unchanged directories",
    "settings": "duckdb_settings() read on the route's connection; public: "
    "none (a Rust test of the session settings reads them back)",
    "K": "catalog read-back on the route's connection; public: none (Rust test)",
    "capture_names": "the owner's private capture; public: `rows` after the "
    "caller mutates its buffer (C09's caller_ids_after and rows)",
    "capture_rows": "as capture_names",
    "c0_data_size": "as capture_names",
    "ranges": "as capture_names",
    "capture_c2": "the owner's private capture's third column; public: rows",
    "connects": "J2's connect calls; public: `attempts` (two attempt ids)",
    "connections": "as connects",
    "routes": "the private job store's ROUTES; public: C15's refusals",
}
PYTHON_ONLY_SUBS = {
    ("C02c", "a"): "patched PYARROW pin; public: X3 (another pyarrow installed)",
    ("C02c", "b"): "as C02c a",
    ("C02c", "c"): "patched owner_versions; public: X3",
    ("C02c", "d"): "patched _owned import; public: X3",
    ("C03", "a"): "patched DRIVER pin; public: none, the engine is the "
    "extension's (its version is the wheel's identity record)",
    ("C03", "b"): "as C03 a",
    ("C03", "d"): "patched owner_versions; as C03 a",
    ("C04",): "patched ENGINE version; as C03 a",
    ("C10", "ii"): "the owner's SQL replaced to read a caller frame's table; "
    "public: none (the extension has no Python replacement scan)",
    ("C11", "L5"): "a cancel while the owner's replaced SQL runs; public: X1",
    ("C11", "L6"): "the 0.5 s limit over the owner's replaced SQL; public: X2",
    ("C11", "L7"): "the route's clock patched; public: X2",
    ("C11", "L8"): "the owner's checkpoint patched; public: X1 and C25's "
    "cancel after the last batch",
    ("C11", "L9a"): "patched SETTINGS; public: none (Rust test)",
    ("C11", "L9b"): "patched READ_BACK; public: none (Rust test)",
    ("C11", "L9c"): "the driver's register raising; public: none",
    ("C11", "L10"): "the owner's connection breaking at close; public: none",
    ("C11", "L11a"): "the owner's SQL replaced by an overflow; public: C24's "
    "checked arithmetic cells",
    ("C11", "L11b"): "the owner's SQL replaced by a relabel; public: none",
    ("C11", "L13"): "the owner's SQL replaced to exhaust memory; public: none",
    ("C15", "job_store"): "the private job store's ROUTES; public: C15's "
    "save/recover/relay refusals",
    ("C25", "reader close fails"): "the owner's reader breaking at close; public: none",
    ("C25", "deadline after the last batch"): "the route's clock patched; public: X2",
    ("C28", "memory margin"): "patched SETTINGS and the owner's replaced SQL; "
    "public: none",
}
# Facts that are timings, addresses or ids, never compared between runs.
NOISE = {"raised_at", "elapsed", "rss_base_kib", "capture_peak_kib", "run_peak_kib"}
SLOW_ROWS = 300_000
SLOW_BODY = (
    "table result:\n    from orders\n    let o2 = orders\n"
    "    inner join o2 on orders.amount == o2.amount\n    group by orders.amount\n"
    "    select:\n        amount = orders.amount\n        n = count()\n"
)


def python_only(cell: str, sub: str) -> str | None:
    return PYTHON_ONLY_SUBS.get((cell, sub)) or PYTHON_ONLY_SUBS.get((cell,))


def _env(home: Path, tmp: Path) -> dict[str, str]:
    return {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": str(home),
        "TMPDIR": str(tmp),
        "LANG": "C.UTF-8",
        "PYTHONDONTWRITEBYTECODE": "1",
        "PYTHONNOUSERSITE": "1",
    }


def _emit(out: Path, cell: str, sub: str, facts: dict) -> None:
    with out.open("a", encoding="utf-8") as records:
        record = {"unit": UNIT, "cell": cell, "sub": sub, "facts": facts}
        records.write(json.dumps(record, default=repr) + "\n")


def _modules(*roots: str) -> list[str]:
    return sorted(name for name in sys.modules if name.partition(".")[0] in roots)


# The cells, as the frozen producer's but through public names.


class Context:
    def __init__(self, work: Path) -> None:
        from pietto import execution

        self.execution = execution
        self.work = work / f"w{os.getpid()}"
        self.work.mkdir(parents=True)
        self._queries: dict[Any, Any] = {}
        self._tables: dict[Any, Any] = {}
        self._made = 0

    def cached(self, key: Any, build: Any) -> Any:
        if key not in self._tables:
            self._tables[key] = build()
        return self._tables[key]

    @property
    def pa(self) -> Any:
        return importlib.import_module("pyarrow")

    def query(self, project: str, body: str, namespace: Any = None) -> Any:
        key = (project, body, json.dumps(namespace))
        if key not in self._queries:
            self._made += 1
            root = cases.write_project(
                self.work / f"q{self._made}", project, body, namespace
            )
            self._queries[key] = self.execution.compile_query(
                root,
                module="main.pietto",
                kind="query" if body.startswith("query") else "table",
                name="result",
                dialect="duckdb",
                emission_contract="contract.json",
            )
        return self._queries[key]

    def handle(self, query: Any, table: Any, **arguments: Any) -> Any:
        arguments.setdefault(
            "parameters", {"min_amount": 10} if query.parameters else None
        )
        access = arguments.pop("access", None)
        return self.execution.execute(
            query,
            route="duckdb_arrow",
            access=self.execution.DuckDBArrowInput("orders", table)
            if access is None
            else access,
            premise=None,
            **arguments,
        )


def _raised(error: BaseException) -> dict[str, Any]:
    fact: dict[str, Any] = {"class": type(error).__name__}
    for name in ("code", "detail"):
        if hasattr(error, name):
            fact[name] = getattr(error, name)
    failure = getattr(error, "failure", None)
    if failure is not None:
        fact.update(phase=failure.phase, sqlstate=failure.sqlstate, cause=failure.cause)
    return fact


def _failure(failure: Any) -> Any:
    if failure is None:
        return None
    return [
        failure.code,
        failure.detail,
        failure.phase,
        failure.sqlstate,
        failure.cause,
    ]


def _outcome(handle: Any) -> list[Any]:
    o = handle.outcome
    return [
        o.end,
        o.transaction,
        o.cleanup,
        o.cancel_requested,
        o.cancel_sent,
        o.cancel_observed,
        o.deadline_expired,
        o.batches,
    ]


def _recorded(handle: Any) -> dict[str, Any]:
    o = handle.outcome
    return {
        "attempt": o.attempt,
        "source": o.source,
        "delivery": o.delivery,
        "rows": o.rows,
        "bytes": o.bytes,
        "primary": _failure(o.primary),
        "cleanup_failures": [_failure(f) for f in o.cleanup_failures],
    }


def _schema(schema: Any) -> list[list[Any]]:
    return [[field.name, str(field.type), field.nullable] for field in schema]


def _attempt(
    ctx: Context, handle: Any, schema: bool = False, digest: bool = False
) -> dict[str, Any]:
    pa = ctx.pa
    facts: dict[str, Any] = {}
    if schema:
        facts["schema"] = _schema(pa.schema(handle))
    rows: list[Any] = []
    sizes: list[int] = []
    schemas: list[Any] = []
    raised = None
    try:
        with handle as result:
            for batch in result:
                record = pa.record_batch(batch)
                sizes.append(record.num_rows)
                if _schema(record.schema) not in schemas:
                    schemas.append(_schema(record.schema))
                rows += [cases.encode_row(row.values()) for row in record.to_pylist()]
    except ctx.execution.AttemptFailed as error:
        facts["raised_at"] = time.monotonic()
        raised = _raised(error)
    facts.update(
        raised=raised,
        O=_outcome(handle),
        rows=cases.digest(rows) if digest else rows,
        batch_sizes=sizes,
        batch_schemas=schemas,
        recorded=_recorded(handle),
    )
    return facts


def _execute(ctx: Context, query: Any, table: Any, **arguments: Any) -> tuple[Any, Any]:
    try:
        return ctx.handle(query, table, **arguments), None
    except BaseException as error:
        return None, _raised(error)


def _refusal(call: Any) -> Any:
    try:
        value = call()
    except BaseException as error:
        return _raised(error)
    getattr(value, "close", lambda: None)()
    return None


def c01(ctx: Context, sub: str) -> dict:
    query = ctx.query("P0", cases.P_BODY)
    access = ctx.execution.DuckDBArrowInput("orders", object())
    raised = _refusal(
        lambda: ctx.execution.execute(
            query, route="duckdb_arrow", access=access, premise=None
        )
    )
    return {"raised": raised, "modules": _modules("duckdb", "_duckdb", "pyarrow")}


def c02a(ctx: Context, sub: str) -> dict:
    root = cases.write_project(ctx.work / "c02a", "P0", cases.q_body(">="))
    child = Path(os.environ["PIETTO_C02A_CHILD"])
    result = subprocess.run(
        [sys.executable, "-I", "-B", str(child), "[]", str(root)],
        capture_output=True,
        text=True,
        cwd=ctx.work,
        timeout=300,
    )
    try:
        printed = json.loads(result.stdout)
    except ValueError:
        printed = {}
    return {
        "rc": result.returncode,
        "seen": printed.get("seen"),
        "loaded": printed.get("loaded"),
        "paths": {
            "argv1": [],
            "path": printed.get("path"),
            "pietto": printed.get("pietto"),
            "tree": str(TESTS.parent),
            "lane": str(TESTS.parent),
            "prefix": sys.prefix,
        },
        "stderr": result.stderr[-2000:],
    }


def c02b(ctx: Context, sub: str) -> dict:
    x = ctx.execution
    query = ctx.query("P0", cases.q_body(">="))
    table = cases.table(ctx.pa, cases.T1)
    short = table.drop_columns(["ok"])
    limits = x.ExecutionLimits
    ok = {
        "route": "duckdb_arrow",
        "access": x.DuckDBArrowInput("orders", table),
        "premise": None,
        "parameters": {"min_amount": 1},
    }
    changes = [
        {"access": x.DuckDBArrowInput("Orders", table)},
        {"access": x.DuckDBArrowInput("orders ", table)},
        {"isolation": "serializable"},
        {"isolation": 1},
        {"limits": limits(batch_rows=0)},
        {"limits": limits(seconds=float("nan"))},
        {"access": x.DuckDBArrowInput("orders", short)},
        {"access": x.DuckDBArrowInput("other", table), "isolation": "serializable"},
        {"isolation": "x", "limits": limits(batch_rows=0)},
        {"limits": limits(batch_rows=0), "access": x.DuckDBArrowInput("orders", short)},
    ]
    seen: list[Any] = []
    for change in changes:
        raised = _refusal(lambda change=change: x.execute(query, **{**ok, **change}))
        seen.append(
            None
            if raised is None
            else [raised["class"], raised.get("code"), raised.get("detail")]
        )
    handle = x.execute(query, **ok)
    end = handle.outcome.end
    handle.close()
    return {"seen": seen, "end": end, "modules": _modules("duckdb", "_duckdb")}


def c03(ctx: Context, sub: str) -> dict:
    """Only (c): a `_duckdb.py` that marks and raises sits first on sys.path."""
    facts = _attempt(
        ctx, ctx.handle(ctx.query("P0", cases.P_BODY), cases.table(ctx.pa, cases.T5))
    )
    facts["modules"] = _modules("duckdb", "_duckdb")
    facts["marker"] = Path(os.environ["PIETTO_SHADOW_MARKER"]).exists()
    return facts


def c05(ctx: Context, sub: str) -> dict:
    pa = ctx.pa
    query = ctx.query("P0", cases.q_body(">="))
    sizes: dict[str, Any] = {}
    target = None
    if sub in ("a", "b", "g"):
        table = cases.table(
            pa, [(1, 5, None, True, 0.0)] * (cases.MAX_ROWS + (sub != "a"))
        )
        if sub == "g":
            table = table.drop_columns(["ok"])
    else:
        target = cases.MAX_BYTES + (sub in ("d", "f"))
        table = ctx.cached(target, lambda: cases.sized(pa, target))
        sizes["five_nbytes"] = table.nbytes
        if sub == "e":
            table = table.append_column("extra", pa.array([True] * cases.MAX_ROWS))
        if sub == "f":
            ids = pa.array(list(range(cases.MAX_ROWS)), pa.int64())
            table = table.append_column("id", ids)
    sizes.update(rows=table.num_rows, nbytes=table.nbytes, columns=table.column_names)
    if target is not None and (
        sizes["five_nbytes"] != target
        or (sub == "e" and table.nbytes <= cases.MAX_BYTES)
    ):
        return {"fixture_miss": sizes}
    handle, raised = _execute(ctx, query, table, parameters={"min_amount": 1})
    facts: dict[str, Any] = {"raised": raised}
    if handle is not None:
        facts["end"] = handle.outcome.end
        handle.close()
    facts.update(modules=_modules("duckdb", "_duckdb"), sizes=sizes)
    return facts


def c06(ctx: Context, sub: str) -> dict:
    query = ctx.query("P2" if sub.startswith("P2:") else "P0", cases.q_body(">="))
    handle, raised = _execute(
        ctx, query, cases.forged(ctx.pa, sub), parameters={"min_amount": 1}
    )
    if handle is not None:
        handle.close()
    return {"raised": raised, "modules": _modules("duckdb", "_duckdb")}


def c07(ctx: Context, sub: str) -> dict:
    if sub == "P":
        query, arguments = ctx.query("P0", cases.P_BODY), {}
    else:
        query = ctx.query("P0", cases.q_body("=="))
        arguments = {"parameters": {"min_amount": 10}}
    handle = ctx.handle(query, cases.table(ctx.pa, cases.T5), **arguments)
    return _attempt(ctx, handle, schema=True)


def c08(ctx: Context, sub: str) -> dict:
    operator, value, order = sub.split(" ")
    rows = (*cases.T5, cases.ROW6)
    if order == "reversed":
        rows = rows[::-1]
    query = ctx.query("P1", cases.q_body(operator))
    handle = ctx.handle(
        query, cases.table(ctx.pa, rows), parameters={"min_amount": int(value)}
    )
    return _attempt(ctx, handle, schema=True)


def c09(ctx: Context, sub: str) -> dict:
    """The caller changes its id buffer after execute(): the rows keep the
    values of the call."""
    pa = ctx.pa
    memory = bytearray((7).to_bytes(8, "little") * 4)
    ids = pa.Array.from_buffers(pa.int64(), 4, [None, pa.py_buffer(memory)])
    table = cases.table(pa, ((0, 5, "a", True, 1.0),) * 4, id=ids)
    table = table.append_column("extra", pa.array([1, 2, 3, 4])).slice(1, 2)
    handle = ctx.handle(
        ctx.query("P0", cases.q_body(">=")), table, parameters={"min_amount": 1}
    )
    memory[8:16] = (9).to_bytes(8, "little")
    facts: dict[str, Any] = {"caller_ids_after": table.column(0).to_pylist()}
    facts.update(_attempt(ctx, handle, schema=True))
    return facts


def c10(ctx: Context, sub: str) -> dict:
    """Only (i)'s attempt; its read-backs are the route's own."""
    query, t5 = ctx.query("P0", cases.P_BODY), cases.table(ctx.pa, cases.T5)
    return _attempt(ctx, ctx.handle(query, t5), schema=True)


def c11(ctx: Context, sub: str) -> dict:
    x = ctx.execution
    query, t5 = ctx.query("P0", cases.P_BODY), cases.table(ctx.pa, cases.T5)
    if sub == "L1":
        handle = ctx.handle(query, t5)
        handle.close()
        return {"raised": None, "O": _outcome(handle)}
    if sub == "L2":
        handle = ctx.handle(query, t5)
        with handle:
            pass
        again = _refusal(handle.__enter__)
        return {"raised": None, "O": _outcome(handle), "second_enter": again}
    if sub == "L3":
        mine = LookupError("the consumer's own error")
        raised: Any = None
        handle = ctx.handle(query, t5)
        try:
            with handle as result:
                next(iter(result))
                raise mine
        except LookupError as error:
            raised = {"class": type(error).__name__, "same": error is mine}
        except BaseException as error:
            raised = _raised(error)
        primary = handle.outcome.primary
        return {
            "raised": raised,
            "O": _outcome(handle),
            "primary": None if primary is None else [primary.code, primary.phase],
        }
    if sub == "L4":
        handle = ctx.handle(query, t5)
        handle.cancel()
        return _attempt(ctx, handle)
    # L12
    return _attempt(ctx, ctx.handle(query, t5, limits=x.ExecutionLimits(max_rows=4)))


def c13(ctx: Context, sub: str) -> dict:
    table = cases.table(ctx.pa, cases.T5 * 2)
    return _attempt(ctx, ctx.handle(ctx.query("P0", cases.P_BODY), table), schema=True)


def c14(ctx: Context, sub: str) -> dict:
    pa = ctx.pa
    arguments: dict[str, Any] = {}
    if sub == "c":
        whole = cases.table(pa, cases.TN * 500)
        table = pa.concat_tables(
            [whole.slice(0, 2000), whole.slice(2000, 2000), whole.slice(4000)]
        )
    else:
        table = cases.table(pa, cases.TN)
    if sub == "b":
        query = ctx.query("P0", cases.q_body("!=", ("id", "note")))
        arguments["parameters"] = {"min_amount": 1}
    else:
        query = ctx.query("P0", cases.P_BODY)
    facts = _attempt(ctx, ctx.handle(query, table, **arguments), schema=True)
    facts["chunks"] = table.column(0).num_chunks
    return facts


def c15(ctx: Context, sub: str) -> dict:
    x = ctx.execution
    query = ctx.query("P0", cases.q_body(">="))
    if " " in sub:
        form, sub = sub.split(" ", 1)
        spec = cases.B2_FORMS[form]
        query = ctx.query(spec["project"], cases.body(spec))
    if sub == "bundle":
        bundle = x.export_bundle(query)
        loaded = x.load_bundle(
            bundle.payload,
            expected_pin=bundle.pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
        )
        again = x.export_bundle(loaded) == bundle
        return {"bundle": [loaded.origin, loaded.emission is None, again]}
    absent, sink = ctx.work / "absent", ctx.work / "sink"
    workspace = x.WorkspaceRef(str(absent), "ws-" + "0" * 32)
    common = {
        "route": "duckdb_arrow",
        "operation": x.new_operation(),
        "access": x.DuckDBArrowInput("orders", object()),
        "premise": None,
        "limits": x.ExecutionLimits(),
    }
    calls = {
        "save": lambda: x.save(workspace, query, **common),
        "save_recoverable": lambda: x.save_recoverable(
            workspace, query, source_requirements=(), **common
        ),
        "recover": lambda: x.recover(
            workspace,
            job="j",
            generation="g",
            checkpoint=None,
            query=query,
            source_requirements=(),
            expected_pin="0" * 64,
            accepted_producer="x",
            accepted_compatibility="x",
            purpose="p",
            seconds=1,
            **common,
        ),
        "relay_live": lambda: x.relay_live(
            workspace,
            query,
            sink_root=str(sink),
            expected_sink_identity="x",
            sink_namespace="x",
            sink_epoch=1,
            sink_retention="x",
            sink_budget_bytes=1,
            **common,
        ),
    }
    raised = _refusal(calls[sub])
    return {"raised": raised, "exists_after": [absent.exists(), sink.exists()]}


def c16(ctx: Context, sub: str) -> dict:
    query = ctx.query("P0", cases.P_BODY)
    first = ctx.handle(query, cases.table(ctx.pa, cases.T5))
    one = _attempt(ctx, first)
    again = _refusal(first.__enter__)
    second = ctx.handle(query, cases.table(ctx.pa, cases.T5))
    two = _attempt(ctx, second)
    return {
        "rows1": one["rows"],
        "rows2": two["rows"],
        "raised": [one["raised"], two["raised"]],
        "attempts": len({first.outcome.attempt, second.outcome.attempt}),
        "second_enter": again,
    }


def _compiled(ctx: Context, spec: dict) -> tuple[Any, Any]:
    try:
        return ctx.query(spec["project"], cases.body(spec), spec["namespace"]), None
    except ctx.execution.CompileRejected as error:
        document = json.loads(error.emission)
        return None, {
            "compile": error.status,
            "blockers": [
                [
                    b.get("code"),
                    b.get("reason"),
                    (b.get("subject") or {}).get("detail"),
                    b.get("location"),
                    b.get("related"),
                    b.get("suggestion"),
                ]
                for b in document.get("blockers") or []
            ],
        }


def _inputs(ctx: Context, spec: dict, order: str) -> Any:
    made = []
    for key, name in spec["inputs"].items():
        shape = cases.T2_TABLES[name][0]
        table = cases.shaped(ctx.pa, shape, cases.t2_rows(name, order))
        made.append(ctx.execution.DuckDBArrowInput(key, table))
    if len(made) == 1:
        return made[0]
    return tuple(made[::-1] if spec["swap"] else made)


def b2(cell: str, ctx: Context, sub: str) -> dict:
    spec = (cases.B2 if cell in cases.B2 else cases.T2)[cell][sub]
    query, refused = _compiled(ctx, spec)
    if refused is not None:
        return refused
    arguments: dict[str, Any] = {"parameters": spec["values"]}
    if spec["limits"]:
        arguments["limits"] = ctx.execution.ExecutionLimits(**spec["limits"])
    order = sub.rsplit(" ", 1)[-1]
    if spec["inputs"] is not None:
        arguments["access"] = _inputs(ctx, spec, order)
        table = None
    elif spec["table"] == "CAPACITY":
        table = ctx.cached("capacity", lambda: cases.capacity(ctx.pa))
    else:
        table = cases.table(ctx.pa, cases.rows_of(spec["table"], order))
    handle, raised = _execute(ctx, query, table, **arguments)
    if handle is None:
        return {"raised": raised}
    began = time.monotonic()
    facts = _attempt(ctx, handle, schema=True, digest=spec["digest"])
    facts["elapsed"] = time.monotonic() - began
    return facts


def c25(ctx: Context, sub: str) -> dict:
    x, pa = ctx.execution, ctx.pa
    query, t5 = ctx.query("P0", cases.P_BODY), cases.table(pa, cases.T5)
    if sub == "sum in a later chunk":
        query = ctx.query("P0", cases.body(cases.LATER))
        return _attempt(
            ctx, ctx.handle(query, cases.table(pa, cases.later_rows())), schema=True
        )
    limits = {
        "bytes at the limit": {"max_bytes": cases.T5_CHARGE},
        "bytes one below": {"max_bytes": cases.T5_CHARGE - 1},
        "batch bytes one below": {"batch_bytes": cases.T5_CHARGE - 1},
        "bytes in many batches": {},
        "rows cut": {"batch_rows": 2, "max_rows": 4},
        "bytes cut after two batches": {"batch_rows": 2, "max_bytes": cases.BYTES_CUT},
    }
    if sub in limits:
        many = sub == "bytes in many batches"
        table = cases.table(pa, cases.TN * 500) if many else t5
        handle = ctx.handle(query, table, limits=x.ExecutionLimits(**limits[sub]))
        facts = _attempt(ctx, handle, schema=True)
        facts["bytes"] = handle.outcome.bytes
        return facts
    # close or cancel after the last batch, before the reader's end.
    rows: list[Any] = []
    raised = None
    handle = ctx.handle(query, t5)
    try:
        with handle as result:
            steps = iter(result)
            record = pa.record_batch(next(steps))
            rows += [cases.encode_row(r.values()) for r in record.to_pylist()]
            if sub == "cancel after the last batch":
                handle.cancel()
                next(steps)
    except x.AttemptFailed as error:
        raised = _raised(error)
    return {
        "raised": raised,
        "O": _outcome(handle),
        "rows": rows,
        "recorded": _recorded(handle),
    }


def _admission(ctx: Context, query: Any, access: Any, sizes: dict) -> dict:
    handle, raised = _execute(ctx, query, None, access=access, parameters=None)
    facts: dict[str, Any] = {"raised": raised}
    if handle is not None:
        facts["end"] = handle.outcome.end
        handle.close()
    facts.update(modules=_modules("duckdb", "_duckdb"), sizes=sizes)
    return facts


def c27(ctx: Context, sub: str) -> dict:
    pa, x = ctx.pa, ctx.execution
    kind, name = sub.split(":", 1)
    Input = x.DuckDBArrowInput

    def made(key: str, rows: Any = None) -> Any:
        shape, fixed = cases.T2_TABLES[key]
        return cases.shaped(pa, shape, fixed if rows is None else rows)

    if kind == "typed" or name == "one in a tuple":
        query = ctx.query("PT", cases.body(cases.C23["read forward"]))
        if kind == "typed":
            return _admission(
                ctx, query, Input("orders", cases.forged_typed(pa, name)), {}
            )
        return _admission(ctx, query, (Input("orders", made("TT")),), {})
    spec = cases.C26[
        {
            "shared input once": "shared input forward",
            "self join once": "self join forward",
        }.get(name, "inner forward")
    ]
    query = ctx.query("PJ", cases.body(spec))
    orders, customers = Input("orders", made("JO")), Input("customers", made("JC"))
    sizes: dict[str, Any] = {}
    access: Any
    if kind == "names":
        access = {
            "list": [orders, customers],
            "repeated": (orders, orders, customers),
            "missing": (orders,),
            "extra": (orders, customers, Input("rates", made("JR"))),
            "case": (orders, Input("Customers", customers.table)),
        }[name]
    elif kind == "rows":
        many = cases.MAX_ROWS + (name == "one input beyond")
        if name == "one input beyond":
            access = (orders, Input("customers", cases.wide_customers(pa, many, 1)))
        else:
            rows = [(k, 5, None, True, 0.0) for k in range(many)]
            access = (
                Input("orders", made("JO", rows)),
                Input("customers", cases.wide_customers(pa, many, 1)),
            )
        sizes = {key.name: key.table.num_rows for key in access}
    elif name == "over all inputs":
        table = ctx.cached(cases.MAX_BYTES, lambda: cases.sized(pa, cases.MAX_BYTES))
        sizes = {"orders": table.nbytes}
        if table.nbytes != cases.MAX_BYTES:
            return {"fixture_miss": sizes}
        access = (Input("orders", table), customers)
    elif name == "self join once":
        table = cases.wide_orders(pa, cases.MAX_ROWS, cases.SHARED_NAME_BYTES)
        sizes = {"orders": table.nbytes}
        if not cases.MAX_BYTES < 2 * table.nbytes < 2 * cases.MAX_BYTES:
            return {"fixture_miss": sizes}
        access = Input("orders", table)
    else:
        table = cases.wide_customers(pa, cases.MAX_ROWS, cases.SHARED_NAME_BYTES)
        sizes = {"customers": table.nbytes, "orders": orders.table.nbytes}
        if (
            not cases.MAX_BYTES
            < 2 * table.nbytes
            < 2 * (cases.MAX_BYTES - orders.table.nbytes)
        ):
            return {"fixture_miss": sizes}
        access = (orders, Input("customers", table))
    return _admission(ctx, query, access, sizes)


def _peak_reset() -> int | None:
    try:
        Path("/proc/self/clear_refs").write_text("5", encoding="ascii")
    except OSError:
        return None
    return _status("VmRSS")


def _status(name: str) -> int | None:
    for line in Path("/proc/self/status").read_text(encoding="ascii").splitlines():
        if line.startswith(name + ":"):
            return int(line.split()[1])
    return None


def _counted(ctx: Context, handle: Any) -> dict[str, Any]:
    pa = ctx.pa
    facts: dict[str, Any] = {"schema": _schema(pa.schema(handle))}
    sizes: list[int] = []
    schemas: list[Any] = []
    seen, ordered, raised = 0, True, None
    try:
        with handle as result:
            for batch in result:
                record = pa.record_batch(batch)
                sizes.append(record.num_rows)
                if _schema(record.schema) not in schemas:
                    schemas.append(_schema(record.schema))
                for value in record.column(0).to_pylist():
                    ordered = ordered and value == cases.MAX_ROWS - 1 - seen
                    seen += 1
    except ctx.execution.AttemptFailed as error:
        raised = _raised(error)
    facts.update(
        raised=raised,
        O=_outcome(handle),
        rows_seen=[seen, ordered],
        batch_sizes=sizes,
        batch_schemas=schemas,
        recorded=_recorded(handle),
    )
    return facts


def c28(ctx: Context, sub: str) -> dict:
    pa, x = ctx.pa, ctx.execution
    spec = cases.PEAK[sub]
    query = ctx.query("PJ", cases.body(spec))
    if sub == "sorted read":
        access = x.DuckDBArrowInput("accounts", cases.peak_table(pa, "accounts"))
    else:
        big = "accounts" if sub == "int key" else "handles"
        orders = cases.shaped(pa, "Order", cases.T2_TABLES["JO"][1])
        access = (
            x.DuckDBArrowInput("orders", orders),
            x.DuckDBArrowInput(big, cases.peak_table(pa, big)),
        )
    gc.collect()
    peaks: dict[str, Any] = {}
    base = _peak_reset()
    handle = ctx.handle(query, None, access=access, parameters=None)
    high = _status("VmHWM")
    peaks["capture_peak_kib"] = None if base is None or high is None else high - base
    gc.collect()
    base = _peak_reset()
    facts = (
        _counted(ctx, handle)
        if sub == "sorted read"
        else _attempt(ctx, handle, schema=True)
    )
    high = _status("VmHWM")
    peaks["run_peak_kib"] = None if base is None or high is None else high - base
    facts.update(peaks, rss_base_kib=base)
    return facts


def _slow(ctx: Context, **arguments: Any) -> Any:
    """A JOIN of SLOW_ROWS rows with itself on one shared amount, counted:
    about 9e10 pairs before its one row."""
    pa = ctx.pa
    table = ctx.cached(
        "slow",
        lambda: cases.shaped(
            pa, "Order", [(k, 5, None, True, 0.0) for k in range(SLOW_ROWS)]
        ),
    )
    query = ctx.query("PJ", SLOW_BODY)
    access = ctx.execution.DuckDBArrowInput("orders", table)
    return ctx.handle(query, None, access=access, parameters=None, **arguments)


def x1(ctx: Context, sub: str) -> dict:
    """C11 L5's public form: cancel() from another thread one second after
    the attempt is entered (entering runs the statement to its first batch)."""
    handle = _slow(ctx)
    canceller = threading.Timer(1.0, handle.cancel)
    began = time.monotonic()
    canceller.start()
    raised = None
    try:
        with handle as result:
            for _batch in result:
                pass
    except ctx.execution.AttemptFailed as error:
        raised = _raised(error)
    ended = time.monotonic()
    canceller.join(60)
    return {
        "raised": raised,
        "O": _outcome(handle),
        "within": ended - began < 10.0,
        "elapsed": ended - began,
        "threads": threading.active_count(),
    }


def x2(ctx: Context, sub: str) -> dict:
    """C11 L6's public form: the statement under ExecutionLimits(seconds=0.5)."""
    handle = _slow(ctx, limits=ctx.execution.ExecutionLimits(seconds=0.5))
    began = time.monotonic()
    facts = _attempt(ctx, handle)
    ended = time.monotonic()
    facts.update(within=ended - began < 10.0, elapsed=ended - began)
    return facts


CELLS: dict[str, Any] = {
    "C01": c01,
    "C02a": c02a,
    "C02b": c02b,
    "C03": c03,
    "C05": c05,
    "C06": c06,
    "C07": c07,
    "C08": c08,
    "C09": c09,
    "C10": c10,
    "C11": c11,
    "C13": c13,
    "C14": c14,
    "C15": c15,
    "C16": c16,
    **{cell: functools.partial(b2, cell) for cell in (*cases.B2, *cases.T2)},
    "C25": c25,
    "C27": c27,
    "C28": c28,
    "X1": x1,
    "X2": x2,
}
EXTRA = {"X1": ("cancel while running",), "X2": ("deadline while running",)}


def processes() -> list[tuple[str, tuple[str, ...], bool]]:
    """The frozen unit's processes without the Python-only sub-cases, then
    X1 and X2 each in its own interpreter."""
    listed = []
    for cell, subs, shadowed in cases.processes(UNIT):
        kept = tuple(sub for sub in subs if python_only(cell, sub) is None)
        if kept:
            listed.append((cell, kept, shadowed))
    return listed + [(cell, subs, False) for cell, subs in EXTRA.items()]


def _facts(cell: Any, ctx: Context, sub: str) -> dict:
    try:
        return cell(ctx, sub)
    except BaseException as error:
        return {"producer_error": [type(error).__name__, str(error)[-500:]]}


def _listing(dirs: dict[str, Path]) -> dict[str, list[str]]:
    return {
        name: sorted(str(path.relative_to(directory)) for path in directory.rglob("*"))
        for name, directory in dirs.items()
    }


def cell_main(args: argparse.Namespace) -> int:
    sys.path[:0] = json.loads(args.path)
    ctx = Context(Path(args.work))
    out = Path(args.out)
    subs = json.loads(args.subs)
    if args.cell != "C12":
        for sub in subs:
            _emit(out, args.cell, sub, _facts(CELLS[args.cell], ctx, sub))
        return 0
    dirs = {name: Path(path) for name, path in json.loads(args.dirs).items()}
    before = _listing(dirs)
    for sub in subs:
        if sub != "ns":
            cell, inner = sub.split("/", 1)
            _emit(out, "C12", sub, _facts(CELLS[cell], ctx, inner))
    link = subprocess.run(["ip", "-o", "link"], capture_output=True, text=True)
    facts = {
        "interfaces": [name for _index, name in socket.if_nameindex()],
        "netns": [os.readlink("/proc/self/ns/net"), args.host_netns],
        "before": before,
        "after": _listing(dirs),
        "ip_link": [link.returncode, link.stdout],
    }
    _emit(out, "C12", "ns", facts)
    return 0


def _identity() -> dict[str, Any]:
    def dist(name: str) -> Any:
        try:
            found = importlib.metadata.distribution(name)
        except importlib.metadata.PackageNotFoundError:
            return None
        wheel = found.read_text("WHEEL") or ""
        return {
            "version": found.version,
            "tags": [
                line[5:] for line in wheel.splitlines() if line.startswith("Tag: ")
            ],
        }

    import pietto

    return {
        "python": [platform.python_implementation(), platform.python_version()],
        "prefix": sys.prefix,
        "pietto_file": pietto.__file__,
        **{name: dist(name) for name in ("pietto", "duckdb", "pyarrow")},
    }


def decimal_cases(expected: dict) -> None:
    """v11. Keep the historical oracle intact and replace only the named facts."""
    complete = importlib.import_module(ORACLE).complete
    # TT.cost, in cents: the extremes cancel, NULL is ignored, 12+13-1+12+0=36. Its 12
    # digits give a total of 12 + 19 (v19).
    expected["cells"]["C23"]["sum decimal forward"] = complete(
        {"$bag": [[["Decimal", "0.36"]]]}, [["total", "decimal128(31, 2)", False]], 1
    )
    joins = expected["cells"]["C26"]
    # Only visits.n=1 matches a stay (1.00). The two NULLs do not match.
    joins["decimal key forward"] = complete(
        {"$bag": [[["Int", "1"]]]}, [["a", "int64", False]], 1
    )


def current_cases(expected: dict) -> None:
    """Apply the current integer, RIGHT JOIN, field, stage and capture rules."""
    # v21 updates U2 without mutating the historical oracle's shared identity.
    identity = expected["identity"]
    expected["identity"] = {
        **identity,
        "pyarrow": {**identity["pyarrow"], "version": "27.0.0"},
    }
    decimal_cases(expected)
    read_fields(expected)
    cells = expected["cells"]
    blocker = cells["C23"]["field beyond 38 digits forward"]["blockers"][0]
    blocker[-1] = blocker[-1].replace(
        "Date and Timestamp fields",
        "Date, Timestamp, Instant, UUID, Bytes and Json fields",
    )
    # TA.a is nullable with symmetric bounds of ±2**62.
    rows = [
        [["Int", str(identifier)], None if a is None else ["Int", str(-a)]]
        for identifier, a, *_ in cases.T2_TABLES["TA"][1]
    ]
    oracle = importlib.import_module(ORACLE)
    # An aggregate stands inside arithmetic.
    notes = Counter(note for _id, _amount, note, *_ in cases.TB)
    cells["C22"]["A1"] = oracle.complete(
        {"$bag": [cases.encode_row((note, n, n + 1)) for note, n in notes.items()]},
        [["note", "string", True], ["n", "int64", False], ["more", "int64", False]],
        1,
    )
    # A3's nested integer expression compiles. Its frozen input TB has
    # NULLs in amount, ok and price, all required by project P0.
    cells["C22"]["A3"] = {"raised": oracle.rejected("PIE-R1002", "source_null_found")}
    # These limits cut an order in which rows can tie: PIE-S2389 of the check,
    # so no emission blocker.
    for sub in (
        "tie boundary forward",
        "tie boundary reversed",
        "no order limit forward",
    ):
        cells["C19"][sub] = {"compile": "BLOCKED", "blockers": []}
    # A2, A4 and B1 read header parameters beside a nested expression. They
    # compile, and their frozen calls bind no value.
    for sub in ("A2", "A4", "B1"):
        cells["C22"][sub] = {
            "raised": oracle.rejected("PIE-R1006", "parameter_names_mismatch")
        }
    cells["C24"]["int sign forward"] = oracle.complete(
        {"$bag": rows}, [["id", "int64", False], ["t", "int64", True]], 1
    )
    # TA.a starts at 2**62. The expression a + a exceeds BIGINT on row 1.
    cells["C24"]["range forward"] = {
        "raised": oracle.failed("PIE-R3003", None, "query", "OutOfRangeException"),
        "O": oracle.outcome("FAILED", "UNKNOWN"),
        "rows": [],
        "schema": [["id", "int64", False], ["t", "int64", True]],
    }
    # TA.r is non-null and k = 1. Every sum fits despite k's declared range.
    cells["C24"]["int param forward"] = oracle.complete(
        {
            "$bag": [
                cases.encode_row((identifier, r + 1))
                for identifier, _, _, r, *_ in cases.T2_TABLES["TA"][1]
            ]
        },
        [["id", "int64", False], ["t", "int64", False]],
        1,
    )
    # JO.amount matches JC.id at 5 (twice), 10 and 15. Customers 1
    # and 20 have no orders. Preserve every unmatched customer.
    joined = [
        cases.encode_row((identifier, name))
        for identifier, name in (
            (None, "p"),
            (1, "a"),
            (5, "a"),
            (2, "x"),
            (3, "c"),
            (None, "a"),
        )
    ]
    right = oracle.complete(
        {"$bag": joined}, [["id", "int64", True], ["name", "string", False]], 1
    )
    right["O"] = oracle._joined_outcome(
        cases.C26["right join forward"], right["O"], 1, len(joined)
    )
    cells["C26"]["right join forward"] = right
    # `customers.id == m` with m = 5 leaves only customer 5's matches.
    joined = [
        cases.encode_row(row)
        for row in ((1, "a"), (5, "a"), (None, "p"), (None, "x"), (None, "c"))
    ]
    cells["C26"]["right join parameter forward"] = right | {
        "rows": {"$bag": [*joined, cases.encode_row((None, "a"))]}
    }
    # The JOIN takes any test: only the NUL refuses it.
    del cells["C26"]["right join nul forward"]["blockers"][0]
    # Statements in stages compute these forms. TT's rows 2 and 7 are on or
    # after 2024-01-01 with big above 0.5.
    cells["C22"]["T1"] = oracle.complete(
        {
            "$bag": [
                cases.encode_row((i, day, i + i + 1))
                for i, day, _at, _cost, big in cases.T2_TABLES["TT"][1]
                if day is not None and day >= date(2024, 1, 1) and big > Decimal("0.5")
            ]
        },
        [
            ["id", "int64", False],
            ["day", "date32[day]", True],
            ["more", "int64", False],
        ],
        1,
    )
    # TA's row 1 has a + b = 2**63 - 1, so a + b + 1 leaves signed 64 bits.
    cells["C22"]["T2"] = {
        "raised": oracle.failed("PIE-R3003", None, "query", "ConversionException"),
        "O": oracle.outcome("FAILED", "UNKNOWN"),
        "rows": [],
        "schema": [
            ["id", "int64", False],
            ["s", "int64", True],
            ["f", "double", True],
            ["more", "int64", True],
        ],
    }
    # JO.amount matches JC.id at 5 (twice), 10 and 15, and only customer 5 has
    # a rate above 0.
    cells["C22"]["T3"] = oracle.complete(
        {
            "$bag": [
                cases.encode_row((i, "a", i + amount + 1))
                for i, amount, *_ in cases.T2_TABLES["JO"][1]
                if amount == 5
            ]
        },
        # The JOIN proves `orders.amount`, and with it the sum.
        [["id", "int64", False], ["name", "string", False], ["more", "int64", False]],
        1,
    )
    # No sum x + y of TA is infinite: inf - inf never arises.
    cells["C24"]["inf minus inf forward"] = oracle.complete(
        {
            "$bag": [
                cases.encode_row((i, None if None in (x, y) else (x + y) - (x + y)))
                for i, _a, _b, _r, x, y in cases.T2_TABLES["TA"][1]
            ]
        },
        [["id", "int64", False], ["t", "double", True]],
        1,
    )
    # TA's row 2 divides -0.0 by 0.0, where PostgreSQL's float8 division fails.
    cells["C24"]["division forward"] = {
        "raised": oracle.failed(
            "PIE-R3003",
            "float_division_by_zero",
            "query",
            "InvalidInputException",
        ),
        "O": oracle.outcome("FAILED", "UNKNOWN"),
        "rows": [],
        "schema": [["id", "int64", False], ["t", "double", True]],
    }
    # An Int beside a Decimal literal is an exact Decimal.
    cells["C24"]["mixed forward"] = oracle.complete(
        {
            "$bag": [
                cases.encode_row((i, None if a is None else a + Decimal("1.5")))
                for i, a, *_ in cases.T2_TABLES["TA"][1]
            ]
        },
        [["id", "int64", False], ["t", "decimal128(21, 1)", True]],
        1,
    )
    # The route fills DuckDB's buffer before the first batch and keeps the
    # engine's class.
    for sub in ("overflow later forward", "overflow after batches forward"):
        cells["C24"][sub] = cells["C24"]["overflow + forward"] | {
            "schema": cells["C24"][sub]["later"]["schema"]
        }


def read_fields(expected: dict) -> None:
    """The capture holds and checks only what a statement reads, without a
    limit of rows, and the attempt checks the keys that it relies on. P0's filter
    reads id, amount and price; C27's JOIN neither orders.note nor
    customers.rate."""
    oracle = importlib.import_module(ORACLE)
    cells = expected["cells"]
    cells["C02b"][""]["seen"][6] = None  # the input without `ok`
    admitted = {"raised": None, "calls": [], "modules": []}
    unread = [sub for sub in cells["C06"] if sub.startswith("note:")]
    cells["C06"].update({sub: admitted for sub in unread})
    admitted = {**admitted, "end": "NOT_STARTED"}
    cells["C05"].update({sub: admitted for sub in ("b", "d", "g")})
    for sub in ("rows:one input beyond", "bytes:over all inputs"):
        cells["C27"][sub] = admitted
    # `total` relies on the key of customers, and a repeated one ends the attempt.
    cells["C26"]["key repeated forward"] = {
        "raised": oracle.failed(
            "PIE-R2007", "source_key_duplicate", "source", "ExecutionError"
        ),
        "O": oracle.outcome("FAILED", "NOT_STARTED"),
        "rows": [],
        "schema": cells["C26"]["grouped forward"]["schema"],
    }
    # count() counts the joined rows themselves and relies on no key.
    for name in ("key zeros", "self join key repeated", "key shared input"):
        spec = cases.C26[f"{name} forward"]
        rows, _overflowed = oracle._evaluated(
            spec, oracle._joined_rows(spec, "forward")
        )
        done = oracle._t2_completed(spec, rows)
        done["O"] = oracle._joined_outcome(spec, done["O"], done["O"][7], len(rows))
        cells["C26"][f"{name} forward"] = done


def write_expected(path: str) -> None:
    expected = importlib.import_module(ORACLE).expected()
    current_cases(expected)
    Path(path).write_text(json.dumps(expected, indent=1) + "\n", encoding="utf-8")


def run_main(args: argparse.Namespace) -> int:
    out = Path(args.out).resolve()
    out.mkdir(parents=True)
    for name in ("home", "tmp", "work", "shadow"):
        (out / name).mkdir()
    env = _env(out / "home", out / "tmp")
    marker = out / "shadow-marker"
    (out / "shadow" / "_duckdb.py").write_text(
        f"open({str(marker)!r}, 'w').close()\nraise RuntimeError('the shadow ran')\n",
        encoding="utf-8",
    )
    env.update(PIETTO_SHADOW_MARKER=str(marker), PIETTO_C02A_CHILD=args.child)
    began = time.monotonic()
    records = out / "facts.jsonl"
    records.touch()
    log = (out / "children.jsonl").open("a", encoding="utf-8")

    def child(step: str, command: list[str], **kwargs: Any) -> None:
        left = began + UNIT_SECONDS - time.monotonic()
        try:
            result = subprocess.run(
                command, capture_output=True, text=True, timeout=max(left, 1), **kwargs
            )
            entry = [result.returncode, result.stdout[-4000:], result.stderr[-4000:]]
        except subprocess.TimeoutExpired:
            entry = ["timeout", "", ""]
        log.write(json.dumps({"step": step, "result": entry}) + "\n")
        log.flush()

    me = [sys.executable, "-I", "-B", str(Path(__file__).resolve())]
    child(
        "oracle",
        [
            sys.executable,
            "-I",
            "-B",
            "-c",
            RUN,
            str(TESTS),
            Path(__file__).stem,
            str(out / "expected.json"),
        ],
        env=env,
    )
    (out / "identity.json").write_text(json.dumps(_identity(), indent=1) + "\n")
    wanted = set(args.cell or ())
    for cell, subs, shadowed in processes():
        if wanted and cell not in wanted:
            continue
        path = [str(out / "shadow")] if shadowed else []
        command = [*me, "cell", "--cell", cell, "--subs", json.dumps(list(subs))]
        command += ["--path", json.dumps(path), "--out", str(records)]
        command += ["--work", str(out / "work")]
        child(f"{cell} {','.join(subs)}", command, env=env, cwd=out / "work")
    if not wanted or "C12" in wanted:
        dirs = {name: out / "c12" / name for name in ("home", "tmp", "cwd")}
        for directory in dirs.values():
            directory.mkdir(parents=True)
        subs = [
            sub
            for sub in cases.CELLS["C12"]
            if sub == "ns" or python_only(*sub.split("/", 1)) is None
        ]
        unshare = ["unshare", "--user", "--map-root-user", "--net"]
        command = [*unshare, *me, "cell", "--cell", "C12", "--subs", json.dumps(subs)]
        command += ["--path", "[]", "--out", str(records), "--work", str(out / "work")]
        command += ["--host-netns", os.readlink("/proc/self/ns/net")]
        command += ["--dirs", json.dumps({k: str(v) for k, v in dirs.items()})]
        c12_env = {**env, "HOME": str(dirs["home"]), "TMPDIR": str(dirs["tmp"])}
        child("C12", command, env=c12_env, cwd=dirs["cwd"])
    log.close()
    return 0


# The judge: the frozen checker's matchers over the public facts.


def _public(want: dict) -> dict:
    return {key: value for key, value in want.items() if key not in PYTHON_ONLY_KEYS}


def _judge_one(
    check: Any, want: dict, got: Any, identity: dict
) -> tuple[str, list[str]]:
    """(PASS | FAIL | VOID, the keys that failed or are missing)."""
    if not isinstance(got, dict) or "producer_error" in got:
        return "FAIL", ["producer_error"]
    if "fixture_miss" in got:
        return "VOID", ["fixture_miss"]
    if "either" in want:
        ok = any(
            check._holds(_public(alternative), got, UNIT, identity)
            for alternative in want["either"]
        )
        return ("PASS", []) if ok else ("FAIL", ["either"])
    if "later" in want:
        return ("PASS", []) if check._later(want["later"], got) else ("FAIL", ["later"])
    if "setup" in want:
        return "FAIL", ["setup"]
    bad = [
        key
        for key, value in _public(want).items()
        if key not in got
        or not check._matches(key, value, got[key], UNIT, identity, got)
    ]
    return ("FAIL" if bad else "PASS"), bad


def _records(run: Path) -> dict[tuple[str, str], Any]:
    found: dict[tuple[str, str], Any] = {}
    for line in (run / "facts.jsonl").read_text(encoding="utf-8").splitlines():
        record = json.loads(line)
        key = (record["cell"], record["sub"])
        found[key] = "DUPLICATE" if key in found else record["facts"]
    return found


def _comparable(facts: Any) -> Any:
    if not isinstance(facts, dict):
        return facts
    kept = {key: value for key, value in facts.items() if key not in NOISE}
    if isinstance(kept.get("recorded"), dict):
        kept["recorded"] = {k: v for k, v in kept["recorded"].items() if k != "attempt"}
    if kept.get("paths"):
        kept["paths"] = {k: v for k, v in kept["paths"].items() if k == "argv1"}
    kept.pop("stderr", None)
    kept.pop("modules", None)
    kept.pop("netns", None)
    kept.pop("threads", None)
    return kept


def judge_main(args: argparse.Namespace) -> int:
    check = importlib.import_module(CHECKER)
    runs = [Path(run).resolve() for run in args.runs]
    expected = json.loads((runs[0] / "expected.json").read_text(encoding="utf-8"))
    declared = [(cell, sub) for cell, subs in expected["cells"].items() for sub in subs]
    result: dict[str, Any] = {"runs": [str(run) for run in runs], "units": []}
    for run in runs:
        if (run / "expected.json").read_bytes() != (
            runs[0] / "expected.json"
        ).read_bytes():
            raise SystemExit("the runs' oracles differ")
        got = _records(run)
        prefix = json.loads((run / "identity.json").read_text())["prefix"]
        identity = {"python": {"prefix": prefix}, "unit_root": prefix}
        rows: dict[str, Any] = {}
        counts = {"PASS": 0, "FAIL": 0, "VOID": 0, "PYTHON_ONLY": 0, "MISSING": 0}
        for cell, sub in declared:
            name = f"{cell} {sub}"
            reason = python_only(
                *(sub.split("/", 1) if cell == "C12" and "/" in sub else (cell, sub))
            )
            if reason is not None:
                counts["PYTHON_ONLY"] += 1
                continue
            if (cell, sub) not in got:
                counts["MISSING"] += 1
                rows[name] = ["MISSING", []]
                continue
            want, facts = expected["cells"][cell][sub], got[(cell, sub)]
            verdict, keys = _judge_one(check, want, facts, identity)
            counts[verdict] += 1
            if verdict != "PASS":
                rows[name] = [verdict, keys]
        python_only_judged = {
            key: sum(
                1
                for cell, sub in declared
                if (cell, sub) in got and key in expected["cells"][cell][sub]
            )
            for key in PYTHON_ONLY_KEYS
        }
        extra = {
            f"{cell} {sub}": got.get((cell, sub))
            for cell, subs in EXTRA.items()
            for sub in subs
        }
        result["units"].append(
            {
                "run": str(run),
                "identity": json.loads((run / "identity.json").read_text()),
                "declared": len(declared),
                "counts": counts,
                "not_pass": rows,
                "python_only_keys_skipped": python_only_judged,
                "extra": extra,
            }
        )
    if len(runs) == 2:
        a, b = _records(runs[0]), _records(runs[1])
        differ = sorted(
            f"{cell} {sub}"
            for cell, sub in sorted(set(a) | set(b))
            if _comparable(a.get((cell, sub))) != _comparable(b.get((cell, sub)))
        )
        result["differential"] = {"compared": len(set(a) | set(b)), "differ": differ}
    print(json.dumps(result, indent=1, default=repr))
    failed = any(u["counts"]["FAIL"] or u["counts"]["MISSING"] for u in result["units"])
    return 1 if failed or (len(runs) == 2 and result["differential"]["differ"]) else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    run = sub.add_parser("run")
    run.add_argument("--out", required=True)
    run.add_argument("--child", required=True, help="the frozen C02a child")
    run.add_argument("--cell", action="append")
    cell = sub.add_parser("cell")
    for name in ("cell", "subs", "path", "out", "work", "host-netns", "dirs"):
        cell.add_argument(f"--{name}")
    judge = sub.add_parser("judge")
    judge.add_argument("runs", nargs="+")
    args = parser.parse_args(argv)
    command = {"run": run_main, "cell": cell_main, "judge": judge_main}
    return command[args.command](args)


if __name__ == "__main__":
    sys.exit(main())
