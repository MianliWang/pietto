"""Renderer ``exec-render-1``: one public execution session as process bytes (the conformance pack's exec cells).

    python -I tests/_pietto_harness_conformance_launch.py exec SCRIPT

SCRIPT is an ``exec.json`` in a placed input tree; every path in it is relative to that tree and is
passed on relative to the cell's cwd (an absolute path would put the run directory into the bytes).
It holds ``compile`` (the keyword arguments of ``pietto.execution.compile_query`` plus ``project`` and
an optional ``bundle``: true runs the query exported and loaded again, as ``export_bundle`` and
``load_bundle`` with its own records),
optional ``sqlite`` (files to build first: ``{PATH: [{"sql": TEXT, "rows": [[VALUE, ...], ...]}]}``,
each statement run once, or with ``executemany`` over ``rows``), optional ``make`` (what a file's bytes
cannot carry, made next: ``[["dir"|"fifo", PATH], ["symlink", PATH, TARGET], ["link", PATH, FILE]]``,
a hard link to a tree file), optional ``hold`` (a tree SQLite file whose exclusive lock a writer in
a child process holds through the calls), optional ``tables`` (PyArrow tables:
``{NAME: {"columns": [[NAME, TYPE(, NULLABLE)], ...], "rows": [ROW, ...]}}``, TYPE a
``pyarrow.type_for_alias`` alias or ``decimal128(P, S)``, a ROW ``[VALUE, ...]`` or a block
``{"range": [START, STOP(, STEP)], "row": [TEMPLATE, ...]}`` of one row per k in that range, a
TEMPLATE a value or ``{"k": [[OP(, ARG)], ...]}``, k through ``OPS`` in turn; or ``{"ipc": PATH}``,
an Arrow IPC file as written, for types and bytes the rows cannot spell) and ``calls``, each one
``execute`` call:
``route``, ``access`` (null, ``{"sqlite": PATH}`` (joined as text, so ``/``, ``/.`` and ``..`` stay),
``{"sqlite_raw": VALUE}`` (``SQLiteFileInput(VALUE)``), ``{"postgres_access": [ARG, ...]}`` (a
``PostgresAccess`` of those), ``{"duckdb": [[NAME, TABLE], ...]}`` for a tuple
(``duckdb_list`` for a list), ``{"duckdb1": [NAME, TABLE]}`` for one input, or any other value as is), ``premise`` (``{"postgres_premise": [SCHEMA, ...]}`` and
``{"mysql_premise": [...]}`` build the deployment premises), and optionally
``values`` (a list, passed as a tuple), ``parameters``, ``limits`` (``ExecutionLimits`` keywords, or null),
``isolation`` and ``read`` (``all``, the default, ``first`` or ``none``: batches read before the
handle is closed; ``cancel``: ``cancel()`` after the first batch, then read on; ``close``: closed
without being entered). A value ``{"$": KIND, "v": TEXT}`` is a ``decimal``, ``date``, ``datetime``,
``time``, ``uuid``, ``bytes`` (hex) or ``float`` (``nan``, ``inf``, ``-inf``, ``-0.0``).

stdout is frames ``NAME LEN\\nBYTES\\n`` (as api_driver.py): per call N ``call.N.handle`` (its repr),
``call.N.schema`` (the serialized Arrow schema), ``call.N.batch.K`` (an Arrow IPC stream of batch K;
each flat fixed-width column's null slots zeroed first, as Arrow leaves their bytes undefined;
a ``duckdb_arrow`` call runs on one thread, as rows without ``order by`` come in any order on more)
and ``call.N.batch.K.repr``, ``call.N.outcome`` (the Outcome fields as JSON), and ``*.error.*``
frames for a raised exception (type, text, code, detail, failure and outcome fields). Exit 0, or 3
when any exception was rendered. An attempt id is random (``uuid4().hex``): each one that has that
shape is written ``<attempt-N>`` padded to its 32 bytes, N in order of first sight, everywhere in
stdout; an id of any other shape stays as is, so it shows as a capture difference.

Saved results (``steps``, run after ``calls``): each step calls one public ``pietto.execution``
function or a method of an earlier result (``run_step``, ``resolve``), with ``query`` the compiled
query and ``bundle`` its exported bundle (pin, producer, compatibility). A failed step ends the
session unless it is marked ``refusal``. ``scratch`` names tree directories (workspaces, sinks)
removed before exit: their names, SQLite bytes and inode facts change with every run. A step value
``{"edit": VALUE, "ops": [[OP, ARG, ...], ...]}`` is VALUE passed through ``EDITS`` in turn (changed
payloads and trust records, a payload's content pin, a list, set, dict (from pairs), Path or subclass
instance). A step with ``"caught": NAME`` keeps its exception under NAME (a refusal's public attributes). A step
``{"probe": VALUE}`` writes ``step.N.probe``, VALUE's public behaviour (``probe``: repr, str, public names, copy,
pickle, hash, a new attribute). Without ``compile`` the steps run with no ``query``. ``surface``: a module
imported first, its exports written as ``surface.*`` frames (``surface``, ``described``). In this mode
every job identity (``KIND-`` and uuid4 hex) and bare uuid4 hex in stdout is written ``<id-N>``
padded to its 32 bytes, N in order of first sight, and a sink retention's ``retained_until`` second
``<wall>``. In every mode the cell's absolute cwd is
written ``{cwd}``. The pack holds no cell that needs a database server, so this renderer has no
engine access.
"""

from __future__ import annotations

import datetime
import decimal
import hashlib
from importlib import import_module
import inspect
import json
import operator
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
from typing import Any
import uuid

UUID4_HEX = re.compile(r"[0-9a-f]{12}4[0-9a-f]{3}[89ab][0-9a-f]{15}")
# A job identity (``KIND-`` and uuid4 hex, project_job_workspace.new_identity) or a bare attempt id.
IDENTITY = re.compile(
    rb"(?<![0-9A-Za-z_-])((?:[a-z]{2,4}-)?)([0-9a-f]{32})(?![0-9A-Za-z_])"
)
ADDRESS = re.compile(r"\bat 0x[0-9a-f]+")
# A reference sink's retention names a wall-clock second (project_job_sink.retention_descriptor: now + seconds).
WALL = re.compile(
    rb'"retained_until(\\?)":[0-9]+'
)  # also JSON-escaped, inside a probe's repr
OUTCOME_FIELDS = (
    "attempt",
    "route",
    "end",
    "source",
    "transaction",
    "delivery",
    "cleanup",
    "remote_source_use_end",
    "rows",
    "batches",
    "bytes",
    "deadline_expired",
    "cancel_requested",
    "cancel_sent",
    "cancel_observed",
    "primary",
    "cleanup_failures",
    "premise_compliance",
    "native_definition_lifetime_exclusion",
)
TARGETS = (
    "pandas",
    "polars",
    "numpy",
    "scipy",
    "matplotlib",
)  # pietto.interop's target libraries
# What a ``surface`` import may load that docs/interop.md and docs/execution.md speak of.
WATCH = (
    "adbc_driver_manager",
    "adbc_driver_postgresql",
    "duckdb",
    "matplotlib",
    "mysql.connector",
    "numpy",
    "pandas",
    "pietto.execution",
    "polars",
    "psycopg",
    "pyarrow",
    "scipy",
)
FAILURE_FIELDS = ("code", "category", "detail", "phase", "sqlstate", "cause")
# ``hold``: a writer in a child process takes the exclusive lock and keeps it until its stdin closes. In
# this process a native build's own SQLite would not see a stdlib sqlite3 lock (POSIX locks are per
# process; lead ruling R-W9-35).
HOLD = """import sqlite3, sys
held = sqlite3.connect(sys.argv[1], isolation_level=None)
held.execute("BEGIN EXCLUSIVE")
sys.stdout.write("held\\n")
sys.stdout.flush()
sys.stdin.read()
held.close()
"""
SCALARS = {
    "decimal": decimal.Decimal,
    "date": datetime.date.fromisoformat,
    "datetime": datetime.datetime.fromisoformat,
    "time": datetime.time.fromisoformat,
    "uuid": uuid.UUID,
    "bytes": bytes.fromhex,
    "float": float,
}
DECIMAL_TYPE = re.compile(r"decimal128\(([0-9]+), ?([0-9]+)\)")
# A generated row's operations on k (a table block's TEMPLATE): k % ARG, k + ARG (or text + ARG), k == ARG,
# ARG[k], float(k), ARG.format(k).
OPS = {
    "mod": operator.mod,
    "add": operator.add,
    "eq": operator.eq,
    "pick": lambda k, items: items[k],
    "float": float,
    "format": lambda k, text: text.format(k),
}
CONTENT_DOMAIN = (
    b"pietto.compiled-execution.content.v1\0"  # project_compiled_schema.content_pin
)
# A ``steps`` value ``{"edit": VALUE, "ops": [[OP, ARG, ...], ...]}`` (bundle trust and binding cells): text
# arguments are encoded when the value is bytes; ``subclass`` makes an instance of a new subclass of its type.
EDITS = {
    "replace": lambda v, old, new: v.replace(
        *(x.encode() if isinstance(v, bytes) else x for x in (old, new)), 1
    ),
    "append": lambda v, tail: v + (tail.encode() if isinstance(v, bytes) else tail),
    "slice": lambda v, start, stop: v[start:stop],
    "half": lambda v: v[: len(v) // 2],
    "times": operator.mul,
    "chr": chr,
    "upper": lambda v: v.upper(),
    "encode": lambda v: v.encode(),
    "decode": lambda v: v.decode(),
    "bytearray": bytearray,
    "memoryview": memoryview,
    "list": list,
    "set": set,
    "subclass": lambda v: type("Sub", (type(v),), {})(v),
    "pin": lambda v: hashlib.sha256(
        CONTENT_DOMAIN + len(v).to_bytes(8, "big") + v
    ).hexdigest(),
    "dict": dict,  # from pairs: keys a JSON object cannot hold
    "Path": Path,
}
EXTENSION = b"ARROW:extension:name"


def typed(value) -> Any:
    if isinstance(value, list):
        return [typed(item) for item in value]
    if isinstance(value, dict):
        if "$" in value:
            return SCALARS[value["$"]](value["v"])
        return {key: typed(item) for key, item in value.items()}
    return value


def plain(value, fields=None):
    """A JSON-able view of an Outcome, a Failure or a tuple of them, read by public attribute."""

    if isinstance(value, (tuple, list)):
        return [plain(item) for item in value]
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    names = fields or (OUTCOME_FIELDS if hasattr(value, "end") else FAILURE_FIELDS)
    return {
        "type": type(value).__name__,
        **{name: plain(getattr(value, name)) for name in names},
    }


class Session:
    def __init__(self) -> None:
        self.frames: list[tuple[str, bytes]] = []
        self.attempts: list[str] = []
        self.failed = False
        self.errors = 0
        self.identities = (
            False  # steps mode: every random identity in stdout is a token
        )

    def frame(self, name: str, data: bytes | str) -> None:
        self.frames.append(
            (name, data.encode("utf-8") if isinstance(data, str) else data)
        )

    def json(self, name: str, value) -> None:
        self.frame(name, json.dumps(value, ensure_ascii=False, sort_keys=True))

    def seen(self, attempt) -> None:
        if isinstance(attempt, str) and attempt not in self.attempts:
            self.attempts.append(attempt)

    def error(self, prefix: str, caught: BaseException) -> None:
        self.failed = True
        self.errors += 1
        self.frame(f"{prefix}.error.type", type(caught).__name__)
        self.frame(f"{prefix}.error.text", str(caught))
        for name in ("code", "detail"):
            value = getattr(caught, name, None)
            if isinstance(value, str):
                self.frame(f"{prefix}.error.{name}", value)
        for name in ("failure", "outcome"):
            value = getattr(caught, name, None)
            if value is not None:
                self.json(f"{prefix}.error.{name}", plain(value))
        self.seen(getattr(caught, "attempt", None))

    def write(self, out) -> None:
        tokens = {}
        for n, attempt in enumerate(self.attempts, 1):
            if UUID4_HEX.fullmatch(attempt):
                tokens[attempt.encode()] = f"<attempt-{n}>".ljust(32, "#").encode()
        cwd = os.getcwd().encode()
        numbers: dict[bytes, int] = {}

        def identity(match) -> bytes:
            if not UUID4_HEX.fullmatch(match.group(2).decode()):
                return match.group()
            number = numbers.setdefault(match.group(2), len(numbers) + 1)
            return match.group(1) + f"<id-{number}>".ljust(32, "#").encode()

        for name, data in self.frames:
            for attempt, token in tokens.items():
                data = data.replace(attempt, token)
            data = data.replace(cwd, b"{cwd}")
            if self.identities:
                data = WALL.sub(
                    rb'"retained_until\1":<wall>', IDENTITY.sub(identity, data)
                )
            out.write(
                name.encode("utf-8")
                + b" "
                + str(len(data)).encode()
                + b"\n"
                + data
                + b"\n"
            )


def generated(template):
    """A function of k: the TEMPLATE's value, or k through its operations."""

    if not (isinstance(template, dict) and set(template) == {"k"}):
        constant = typed(template)
        return lambda k: constant
    steps = [(OPS[op], args) for op, *args in template["k"]]

    def apply(k):
        for function, args in steps:
            k = function(k, *args)
        return k

    return apply


def ipc_table(pa, path: Path):
    """An IPC file's table; a column of an extension type this process has no class for is wrapped back
    into one of that name and metadata (the reader hands over its storage)."""

    table = pa.ipc.open_file(path).read_all()
    if not any(EXTENSION in (field.metadata or {}) for field in table.schema):
        return table
    columns = {}
    for field, column in zip(table.schema, table.columns):
        meta = field.metadata or {}
        if EXTENSION in meta:
            name, blob = (
                meta[EXTENSION].decode(),
                meta.get(b"ARROW:extension:metadata", b""),
            )

            class Extension(pa.ExtensionType):
                def __init__(self, storage=field.type) -> None:
                    super().__init__(storage, name)

                def __arrow_ext_serialize__(self) -> bytes:
                    return blob

                @classmethod
                def __arrow_ext_deserialize__(cls, storage_type, serialized):
                    return cls(storage_type)

            column = pa.ExtensionArray.from_storage(
                Extension(), column.combine_chunks()
            )
        columns[field.name] = column
    return pa.table(columns)


def arrow_table(pa, spec: dict, tree: Path):
    if set(spec) == {"ipc"}:
        return ipc_table(pa, tree / spec["ipc"])
    fields = []
    for column in spec["columns"]:
        name, alias, nullable = (*column, True)[:3]
        match = DECIMAL_TYPE.fullmatch(alias)  # pyright: ignore[reportCallIssue, reportArgumentType]
        kind = (
            pa.decimal128(int(match.group(1)), int(match.group(2)))
            if match
            else pa.type_for_alias(alias)
        )
        fields.append(pa.field(name, kind, nullable))
    values = [[] for _ in fields]
    for row in spec["rows"]:
        if isinstance(row, dict):
            for column, make in zip(values, map(generated, row["row"]), strict=True):
                column.extend(make(k) for k in range(*row["range"]))
        else:
            for column, item in zip(values, typed(row), strict=True):
                column.append(item)
    return pa.table(
        [pa.array(column, type=f.type) for column, f in zip(values, fields)],
        schema=pa.schema(fields),
    )


def access_of(spec, tree: Path, tables: dict):
    from pietto import execution

    if isinstance(spec, dict) and set(spec) == {"sqlite"}:
        return execution.SQLiteFileInput(os.path.join(tree, spec["sqlite"]))
    if isinstance(spec, dict) and set(spec) == {"sqlite_raw"}:
        return execution.SQLiteFileInput(typed(spec["sqlite_raw"]))
    if isinstance(spec, dict) and set(spec) == {"postgres_access"}:
        return execution.PostgresAccess(*spec["postgres_access"])
    if isinstance(spec, dict) and set(spec) in ({"duckdb"}, {"duckdb_list"}):
        ((form, inputs),) = spec.items()
        made = [
            execution.DuckDBArrowInput(name, tables[table]) for name, table in inputs
        ]
        return made if form == "duckdb_list" else tuple(made)
    if isinstance(spec, dict) and set(spec) == {"duckdb1"}:
        name, table = spec["duckdb1"]
        return execution.DuckDBArrowInput(name, tables[table])
    if isinstance(spec, dict) and set(spec) == {"postgres_premise"}:
        return execution.PostgresDeploymentPremise(
            schemas=tuple(spec["postgres_premise"])
        )
    if isinstance(spec, dict) and set(spec) == {"mysql_premise"}:
        return execution.MySQLDeploymentPremise(schemas=tuple(spec["mysql_premise"]))
    return typed(spec)


def zeroed_nulls(pa, array):
    """The array with each null slot's value bits zero. Arrow leaves them undefined, and DuckDB hands
    over whatever its vector held there (an address, an earlier value), so they differ run to run.
    shortcut: flat fixed-width columns only; nested children keep their bytes (no route seen with garbage there)."""

    kind = array.type
    if not array.null_count or not any(
        test(kind)
        for test in (
            pa.types.is_integer,
            pa.types.is_floating,
            pa.types.is_decimal,
            pa.types.is_temporal,
            pa.types.is_boolean,
        )
    ):
        return array
    validity, values = array.buffers()[:2]
    data = bytearray(values.to_pybytes())
    width = kind.bit_width
    for index, null in enumerate(array.is_null().to_pylist()):
        slot = array.offset + index
        if not null:
            continue
        if width == 1:
            data[slot // 8] &= ~(1 << slot % 8) & 0xFF
        else:
            data[slot * width // 8 : (slot + 1) * width // 8] = bytes(width // 8)
    return pa.Array.from_buffers(
        kind,
        len(array),
        [validity, pa.py_buffer(bytes(data))],
        array.null_count,
        array.offset,
    )


def ipc(pa, batch) -> bytes:
    batch = pa.RecordBatch.from_arrays(
        [zeroed_nulls(pa, column) for column in batch.columns], schema=batch.schema
    )
    sink = pa.BufferOutputStream()
    with pa.ipc.new_stream(sink, batch.schema) as writer:
        writer.write_batch(batch)
    return sink.getvalue().to_pybytes()


def run_call(
    session: Session, n: int, call: dict, query, tree: Path, tables: dict
) -> None:
    from pietto import execution

    prefix = f"call.{n}"
    keywords = {
        "route": call["route"],
        "access": access_of(call["access"], tree, tables),
        "premise": access_of(call["premise"], tree, tables),
    }
    if "values" in call:
        keywords["values"] = (
            None if call["values"] is None else tuple(typed(call["values"]))
        )
    if "parameters" in call:
        keywords["parameters"] = typed(call["parameters"])
    if "limits" in call:
        keywords["limits"] = (
            None
            if call["limits"] is None
            else execution.ExecutionLimits(**typed(call["limits"]))
        )
    if "isolation" in call:
        keywords["isolation"] = call["isolation"]
    if call["route"] == "duckdb_arrow":
        keywords["resources"] = execution.DuckDBArrowResources(threads=1)
    try:
        handle = execution.execute(query, **keywords)
    except Exception as caught:  # rendered, never swallowed silently
        session.error(prefix, caught)
        return
    session.seen(handle.attempt)
    session.frame(f"{prefix}.handle", repr(handle))
    pa = import_module("pyarrow")  # the execute-duckdb extra; untyped here

    try:
        session.frame(f"{prefix}.schema", pa.schema(handle).serialize().to_pybytes())
    except Exception as caught:
        session.error(f"{prefix}.schema", caught)
    read = call.get("read", "all")
    try:
        if read == "close":
            handle.close()
        else:
            run_read(session, prefix, call, handle, read, tree)
    except Exception as caught:
        session.error(prefix, caught)
    session.frame(f"{prefix}.closed", repr(handle))
    session.json(f"{prefix}.outcome", plain(handle.outcome))


def run_read(
    session: Session, prefix: str, call: dict, handle, read: str, tree: Path
) -> None:
    pa = import_module("pyarrow")  # the execute-duckdb extra; untyped here

    with handle as result:
        for k, batch in enumerate(result if read != "none" else ()):
            session.frame(f"{prefix}.batch.{k}.repr", repr(batch))
            data = pa.record_batch(batch)
            session.frame(f"{prefix}.batch.{k}", ipc(pa, data))
            adapters = list(
                enumerate(
                    item
                    for entry in call.get("interop", [])
                    for item in (
                        interop_sweep(data.num_columns)
                        if entry == {"sweep": True}
                        else [entry]
                    )
                )
            )
            run_interop(
                session,
                f"{prefix}.batch.{k}",
                [(j, a) for j, a in adapters if not a.get("closed")],
                batch,
                tree,
            )
            batch.close()
            run_interop(
                session,
                f"{prefix}.batch.{k}",
                [(j, a) for j, a in adapters if a.get("closed")],
                batch,
                tree,
            )
            if read == "first":
                break
            if read == "cancel" and not k:
                handle.cancel()


def interop_sweep(n: int) -> list[dict]:
    """``{"sweep": true}``: each adapter over every field ordinal of an ``n``-field batch, one past each
    end, and the shape bounds."""

    b, ax = {"@": "batch"}, {"ax": None}
    calls = [{"do": "to_pandas", "args": [b]}, {"do": "to_polars", "args": [b]}]
    calls += [{"do": "to_numpy", "args": [b, c]} for c in range(-1, n + 1)]
    calls += [
        {"do": "plot_line", "args": [b, c, 0], "kw": ax} for c in range(-1, n + 1)
    ]
    calls += [
        {"do": "plot_scatter", "args": [b, 3, c], "kw": ax} for c in range(-1, n + 1)
    ]
    calls += [
        {"do": "to_scipy_csr", "args": [b, c, 1, 2, {"tuple": [3, 4]}]}
        for c in range(-1, n + 1)
    ]
    calls += [
        {"do": "to_scipy_csr", "args": [b, 0, 1, c, {"tuple": [3, 4]}]}
        for c in range(n)
    ]
    calls += [
        {"do": "to_scipy_csr", "args": [b, 0, 1, 2, {"tuple": shape}]}
        for shape in ([0, 0], [4096, 4096], [4097, 4], [3, -1], [1, 1], [2, 3])
    ]
    return calls


def interop_arg(spec, batch):
    """An ``interop`` argument: ``{"@": "batch"}`` is the batch, ``{"tuple": [...]}`` a tuple, ``{"new":
    "object"}`` a fresh ``object()``; lists stay lists, other values as ``typed``."""

    if isinstance(spec, list):
        return [interop_arg(item, batch) for item in spec]
    if not isinstance(spec, dict) or "$" in spec:
        return typed(spec)
    if spec == {"@": "batch"}:
        return batch
    if set(spec) == {"tuple"}:
        return tuple(interop_arg(item, batch) for item in spec["tuple"])
    if spec == {"new": "object"}:
        return object()
    return {key: interop_arg(item, batch) for key, item in spec.items()}


def run_interop(
    session: Session, prefix: str, adapters: list[tuple[int, dict]], batch, tree: Path
) -> None:
    """A call's ``interop`` entries on one batch, each ``{"do": NAME, "args": [...], "kw": {...}}`` a
    ``pietto.interop`` function, run while the batch is open, or after it is closed with ``"closed":
    true`` (J is the entry's index in the call's list, ``{"sweep": true}`` expanded first); ``"path": [REL, ...]`` puts tree directories first on ``sys.path`` for that call only (a
    shadowing target package). Frames ``PREFIX.interop.J.repr`` (the result) or ``.error.*`` (``name``
    of a ModuleNotFoundError, the types of ``__cause__`` and ``__context__``), then ``.closed`` (the
    batch's ``closed``) and ``.modules`` (the target libraries then imported)."""

    import importlib

    from pietto import interop

    for j, adapter in adapters:
        name = f"{prefix}.interop.{j}"
        shadows = [str((tree / rel).resolve()) for rel in adapter.get("path", [])]
        sys.path[:0] = shadows
        importlib.invalidate_caches()
        sys.dont_write_bytecode = True  # a shadow's bytecode cache would be a file the cell writes, stamped with its mtime
        try:
            result = getattr(interop, adapter["do"])(
                *interop_arg(adapter.get("args", []), batch),
                **interop_arg(adapter.get("kw", {}), batch),
            )
        except Exception as caught:  # rendered, never swallowed silently
            session.error(name, caught)
            if isinstance(caught, ModuleNotFoundError) and isinstance(caught.name, str):
                session.frame(f"{name}.error.name", caught.name)
            for link in ("__cause__", "__context__"):
                if getattr(caught, link) is not None:
                    session.frame(
                        f"{name}.error.{link.strip('_')}",
                        type(getattr(caught, link)).__name__,
                    )
        else:
            # shortcut: a converted object is shown by its repr only; compare dtypes and values once a venv holds the targets.
            session.frame(f"{name}.repr", shown(result))
        finally:
            del sys.path[: len(shadows)]
            importlib.invalidate_caches()
            sys.dont_write_bytecode = False
        session.frame(f"{name}.closed", repr(batch.closed))
        session.frame(
            f"{name}.modules",
            " ".join(sorted({m.partition(".")[0] for m in sys.modules} & set(TARGETS))),
        )


def resolve(spec, tree: Path, names: dict, tables: dict):
    """A ``steps`` argument: ``{"@": "NAME.ATTR.0"}`` reads an earlier result (digits index), ``{"new":
    "operation"|"consumer"}`` allocates an identity, ``{"path": REL}`` is the absolute path of REL in the
    tree, ``{"limits": {...}}`` an ExecutionLimits, ``{"edit": ..., "ops": [...]}`` an edited value; access
    (``sqlite``, ``sqlite_raw``, ``postgres_access``) and premise as in ``calls``; every list is a tuple."""

    from pietto import execution

    if isinstance(spec, list):
        return tuple(resolve(item, tree, names, tables) for item in spec)
    if not isinstance(spec, dict) or "$" in spec:
        return typed(spec)
    if set(spec) == {"@"}:
        head, *path = spec["@"].split(".")
        found = names[head]
        for part in path:
            found = found[int(part)] if part.isdigit() else getattr(found, part)
        return found
    if set(spec) == {"new"}:
        return {
            "operation": execution.new_operation,
            "consumer": execution.new_consumer_identity,
        }[spec["new"]]()
    if set(spec) == {"path"}:
        return str((tree / spec["path"]).resolve())
    if set(spec) == {"limits"}:
        return execution.ExecutionLimits(**typed(spec["limits"]))
    if set(spec) == {"edit", "ops"}:
        found = resolve(spec["edit"], tree, names, tables)
        for op, *arguments in spec["ops"]:
            found = EDITS[op](found, *arguments)
        return found
    if len(spec) == 1 and next(iter(spec)) in (
        "postgres_premise",
        "mysql_premise",
        "sqlite",
        "sqlite_raw",
        "postgres_access",
        "duckdb",
        "duckdb_list",
        "duckdb1",
    ):
        return access_of(spec, tree, tables)
    return {key: resolve(item, tree, names, tables) for key, item in spec.items()}


def shown(value) -> str:
    """repr, with a default ``object at 0x...`` address written ``0x?`` (it changes with every run)."""

    return ADDRESS.sub("at 0x?", repr(value))


def signature(obj) -> str:
    try:
        return str(inspect.signature(obj))
    except (TypeError, ValueError) as caught:
        return f"{type(caught).__name__}: {caught}"


def member(cls: type, name: str) -> dict:
    """One public member of a class by kind: a routine (its signature and doc), a data descriptor
    (``attribute``, its doc), a nested class or a value (its repr)."""

    raw = inspect.getattr_static(cls, name)
    if isinstance(raw, type):
        return {"kind": "class", "qualname": raw.__qualname__}
    if isinstance(raw, (classmethod, staticmethod)) or inspect.isroutine(raw):
        bound = getattr(cls, name)
        return {
            "kind": type(raw).__name__
            if isinstance(raw, (classmethod, staticmethod))
            else "method",
            "doc": bound.__doc__,
            "signature": signature(bound),
        }
    if hasattr(type(raw), "__set__") or hasattr(type(raw), "__delete__"):
        return {"kind": "attribute", "doc": raw.__doc__}
    return {"kind": "value", "repr": shown(raw)}


def described(obj) -> dict:
    """The public facts of one exported name: a callable's type, module, qualified name, doc and
    signature; a class also its MRO, dataclass fields, ``__match_args__`` and each public member (``dir``
    names without a leading underscore); any other value its repr."""

    import dataclasses

    if not callable(obj):
        return {"type": type(obj).__name__, "repr": shown(obj)}
    facts = {
        "type": type(obj).__name__,
        "module": getattr(obj, "__module__", None),
        "qualname": getattr(obj, "__qualname__", None),
        "doc": obj.__doc__,
        "signature": signature(obj),
    }
    if isinstance(obj, type):
        facts["mro"] = [f"{c.__module__}.{c.__qualname__}" for c in obj.__mro__]
        facts["dataclass"] = (
            {
                "fields": [f.name for f in dataclasses.fields(obj)],
                "frozen": obj.__dataclass_params__.frozen,  # pyright: ignore[reportAttributeAccessIssue]
            }
            if dataclasses.is_dataclass(obj)
            else None
        )
        facts["match_args"] = (
            list(obj.__match_args__)  # pyright: ignore[reportAttributeAccessIssue]
            if hasattr(obj, "__match_args__")
            else None
        )
        facts["members"] = {
            name: member(obj, name) for name in dir(obj) if not name.startswith("_")
        }
    return facts


def surface(session: Session, name: str) -> None:
    """``surface.NAME.loaded`` (the WATCH modules its import loaded), ``surface.NAME`` (doc and
    ``__all__``) and ``surface.NAME.EXPORT`` (``described``) for each name in ``__all__``."""

    import importlib

    before = set(sys.modules)
    module = importlib.import_module(name)
    session.json(
        f"surface.{name}.loaded",
        [
            watched
            for watched in WATCH
            if watched in sys.modules and watched not in before
        ],
    )
    session.json(
        f"surface.{name}",
        {"doc": module.__doc__, "all": getattr(module, "__all__", None)},
    )
    for export in getattr(module, "__all__", ()):
        session.json(f"surface.{name}.{export}", described(getattr(module, export)))


def probe(value, text: bool = True) -> dict:
    """A value's public behaviour: qualified type, repr, str, format, public ``dir`` names, copy,
    deepcopy and a pickle round trip (the result's type, identity and equality, or the error), hash and
    setting a new attribute (accepted or the error). ``text`` false leaves out repr, str and format (a
    QueryBundle's show its producer identity, R-W9-26)."""

    import copy
    import pickle

    def refused(caught: BaseException) -> dict:
        return {
            "error": type(caught).__name__,
            "text": ADDRESS.sub("at 0x?", str(caught)),
        }

    facts = {
        "type": f"{type(value).__module__}.{type(value).__qualname__}",
        **(
            {
                "repr": shown(value),
                "str": ADDRESS.sub("at 0x?", str(value)),
                "format": ADDRESS.sub("at 0x?", format(value)),
            }
            if text
            else {}
        ),
        "public": [name for name in dir(value) if not name.startswith("_")],
    }
    for name, duplicate in (
        ("copy", copy.copy),
        ("deepcopy", copy.deepcopy),
        ("pickle", lambda v: pickle.loads(pickle.dumps(v))),
    ):
        try:
            other = duplicate(value)
            facts[name] = {
                "type": f"{type(other).__module__}.{type(other).__qualname__}",
                "same": other is value,
                "equal": bool(other == value),
            }
        except Exception as caught:
            facts[name] = refused(caught)
    try:
        hash(value)
        facts["hash"] = "hashable"
    except Exception as caught:
        facts["hash"] = refused(caught)
    try:
        setattr(value, "harness_probe", 1)
        facts["setattr"] = "accepted"
        delattr(value, "harness_probe")
    except Exception as caught:
        facts["setattr"] = refused(caught)
    return facts


def run_step(
    session: Session, n: int, step: dict, tree: Path, names: dict, tables: dict
) -> None:
    """One ``steps`` entry: ``do`` names a ``pietto.execution`` function or ``@NAME.METHOD`` of an
    earlier result, called with ``args`` and ``kw``; the result is kept as ``as``. Frames: ``step.N.repr``
    (only the type name with ``"show": "type"``: a VerifiedExport's repr holds a wall-clock acceptance time),
    a SavedBatch's ``step.N.batch`` (IPC, then the batch is closed) and, with ``drain``, every batch of
    the result read under ``with`` as ``step.N.batch.K.repr`` and ``step.N.batch.K``. With ``"ack": true``
    (on ``@READ.next``) the call repeats as ``step.N.K``, each SavedBatch acknowledged (``step.N.K.ack``)
    with a new operation, until it returns anything else or fails."""

    if "probe" in step:
        try:
            session.json(
                f"step.{n}.probe",
                probe(
                    resolve(step["probe"], tree, names, tables), step.get("text", True)
                ),
            )
        except Exception as caught:
            session.error(f"step.{n}", caught)
        return
    from pietto import execution

    pa = import_module("pyarrow")  # the execute-duckdb extra; untyped here

    def call(prefix: str):
        try:
            if step["do"].startswith("@"):
                owner, method = step["do"][1:].rsplit(".", 1)
                function = getattr(resolve({"@": owner}, tree, names, tables), method)
            else:
                function = getattr(execution, step["do"])
            result = function(
                *resolve(step.get("args", []), tree, names, tables),
                **resolve(step.get("kw", {}), tree, names, tables),  # pyright: ignore[reportCallIssue]
            )
        except Exception as caught:  # rendered, never swallowed silently
            session.error(prefix, caught)
            if "caught" in step:
                names[step["caught"]] = caught
            return None
        if "as" in step:
            names[step["as"]] = result
        session.frame(
            f"{prefix}.repr",
            type(result).__name__ if step.get("show") == "type" else shown(result),
        )
        try:
            if isinstance(getattr(result, "batch", None), execution.ResultBatch):
                session.frame(f"{prefix}.batch", ipc(pa, pa.record_batch(result.batch)))
                result.batch.close()
            if step.get("drain"):
                with result as source:
                    for k, batch in enumerate(source):
                        session.frame(f"{prefix}.batch.{k}.repr", shown(batch))
                        session.frame(
                            f"{prefix}.batch.{k}", ipc(pa, pa.record_batch(batch))
                        )
                        batch.close()
        except Exception as caught:
            session.error(prefix, caught)
        return result

    if not step.get("ack"):
        call(f"step.{n}")
        return
    reader = resolve({"@": step["do"][1:].rsplit(".", 1)[0]}, tree, names, tables)
    for k in range(10_000):
        result = call(f"step.{n}.{k}")
        if type(result) is not execution.SavedBatch:
            return
        try:
            session.frame(
                f"step.{n}.{k}.ack",
                shown(reader.ack(result, operation=execution.new_operation())),  # pyright: ignore[reportAttributeAccessIssue]
            )
        except Exception as caught:
            session.error(f"step.{n}.{k}.ack", caught)
            return
    raise AssertionError("a saved read that never ends")


def main(argv: list[str]) -> int:
    (script,) = argv
    tree = Path(script).parent
    spec = json.loads(Path(script).read_text(encoding="utf-8"))
    session = Session()
    session.identities = "steps" in spec
    if "surface" in spec:  # first: what the import loads is part of it
        surface(session, spec["surface"])
    for path, statements in spec.get("sqlite", {}).items():
        connection = sqlite3.connect(tree / path)
        for statement in statements:
            if "rows" in statement:
                connection.executemany(statement["sql"], typed(statement["rows"]))
            else:
                connection.execute(statement["sql"])
        connection.commit()
        connection.close()
    for kind, rel, *target in spec.get("make", []):
        path = tree / rel
        if kind == "dir":
            path.mkdir(parents=True)
        elif kind == "fifo":
            os.mkfifo(path)
        elif kind == "symlink":
            path.symlink_to(target[0])
        else:  # "link": another name of a tree file
            os.link(tree / target[0], path)
    held = None
    if "hold" in spec:
        held = subprocess.Popen(
            [sys.executable, "-I", "-c", HOLD, str(tree / spec["hold"])],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
        )
        if held.stdout.readline() != b"held\n":  # pyright: ignore[reportOptionalMemberAccess]
            raise AssertionError("the lock holder did not take the lock")
    tables = {}
    if spec.get("tables"):
        pa = import_module("pyarrow")  # the execute-duckdb extra; untyped here

        tables = {
            name: arrow_table(pa, table, tree) for name, table in spec["tables"].items()
        }
    from pietto import execution

    query = None
    if "compile" in spec:
        arguments = {
            key: value
            for key, value in spec["compile"].items()
            if key not in ("project", "bundle")
        }
        try:
            query = execution.compile_query(
                str(tree / spec["compile"]["project"]), **arguments
            )
            if spec["compile"].get("bundle"):
                exported = execution.export_bundle(query)
                query = execution.load_bundle(
                    exported.payload,
                    expected_pin=exported.pin,
                    accepted_producer=exported.producer,
                    accepted_compatibility=exported.compatibility,
                )
        except Exception as caught:
            session.error("compile", caught)
    if query is not None:
        for n, call in enumerate(spec.get("calls", [])):
            run_call(session, n, call, query, tree, tables)
    if "steps" in spec and (query is not None or "compile" not in spec):
        names = {} if query is None else {"query": query}
        try:
            names["bundle"] = execution.export_bundle(query)  # pyright: ignore[reportArgumentType]
        except Exception:  # a package root's query (or none) has no bundle: a step naming it fails with KeyError('bundle')
            pass
        for n, step in enumerate(spec["steps"]):
            errors = session.errors
            run_step(session, n, step, tree, names, tables)
            if session.errors > errors and not step.get("refusal"):
                break  # the later steps need this one's result
    if held is not None:
        held.stdin.close()  # pyright: ignore[reportOptionalMemberAccess]
        held.wait()
    for rel in spec.get(
        "scratch", []
    ):  # workspaces and sinks: random names and inode facts, never compared
        shutil.rmtree(tree / rel, ignore_errors=True)
    session.write(sys.stdout.buffer)
    return 3 if session.failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
