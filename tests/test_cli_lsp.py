"""`pietto lsp`: lifecycle, protocol errors, single-file and project
diagnostics, overlays, overlapping roots, versions, stale results and
cancellation, through an in-test JSON-RPC client."""

from __future__ import annotations

import contextlib
import io
import json
import os
import queue
import re
import sqlite3
import subprocess
import sys
import threading
from collections.abc import Iterator
from pathlib import Path, PurePosixPath
from typing import Any, cast

import pytest

import _pietto_cli_public as public
import _pietto_project_contract as contract
import _pietto_sql_check_project as checks
import _pietto_sql_instants as instants
import _pietto_sql_measure_plans as plans
import _pietto_sql_measures as measures
from _pietto_project_package import _TreePackage, _write_package_tree
from pietto import cli
from pietto.compiler import compile_all_sql

DEADLINE = 30
PROGRAM = "import sys; from pietto.cli import main; sys.exit(main(sys.argv[1:]))"
SINGLE = """shape User:
    id: UUID
    email: Text | None

source users: User = postgres.table("public.users")

table active_users:
    from users
    where email == "x" and nope_u is None
    select:
        id
"""
INIT = {"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}}
SHUTDOWN = {"jsonrpc": "2.0", "id": 99, "method": "shutdown"}
EXIT = {"jsonrpc": "2.0", "method": "exit"}

type Message = dict[str, Any]


def frame(message: object) -> bytes:
    body = json.dumps(message).encode("utf-8")
    return b"Content-Length: %d\r\n\r\n%b" % (len(body), body)


def frames(data: bytes) -> list[Message]:
    """Every message on a server's stdout; any stray byte fails."""

    messages: list[Message] = []
    while data:
        header, separator, rest = data.partition(b"\r\n\r\n")
        assert separator and header.startswith(b"Content-Length: "), data[:80]
        length = int(header[len(b"Content-Length: ") :])
        assert len(rest) >= length
        messages.append(json.loads(rest[:length]))
        data = rest[length:]
    return messages


def init(
    *roots: Path,
    related: bool = False,
    plaintext_hover: bool = False,
    hierarchical_symbols: bool = False,
) -> Message:
    params: Message = {
        "initializationOptions": {"projectRoots": [str(r) for r in roots]}
    }
    if related:
        params["capabilities"] = {
            "textDocument": {"publishDiagnostics": {"relatedInformation": True}}
        }
    if plaintext_hover or hierarchical_symbols:
        capabilities = cast(dict[str, object], params.setdefault("capabilities", {}))
        text_document = cast(
            dict[str, object], capabilities.setdefault("textDocument", {})
        )
        if plaintext_hover:
            text_document["hover"] = {"contentFormat": ["plaintext"]}
        if hierarchical_symbols:
            text_document["documentSymbol"] = {
                "hierarchicalDocumentSymbolSupport": True
            }
    return {"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": params}


def notify(method: str, **params: object) -> Message:
    return {"jsonrpc": "2.0", "method": method, "params": params}


def opened(uri: str, text: str, version: int = 1) -> Message:
    document = {"uri": uri, "languageId": "pietto", "version": version, "text": text}
    return notify("textDocument/didOpen", textDocument=document)


def changed(uri: str, text: str, version: int, *, ranged: bool = False) -> Message:
    change: Message = {"text": text}
    if ranged:
        zero = {"line": 0, "character": 0}
        change["range"] = {"start": zero, "end": zero}
    return notify(
        "textDocument/didChange",
        textDocument={"uri": uri, "version": version},
        contentChanges=[change],
    )


def closed(uri: str) -> Message:
    return notify("textDocument/didClose", textDocument={"uri": uri})


def publishes(messages: list[Message], uri: str | None = None) -> list[Message]:
    return [
        message["params"]
        for message in messages
        if message.get("method") == "textDocument/publishDiagnostics"
        and (uri is None or message["params"]["uri"] == uri)
    ]


def response(messages: list[Message], request_id: int) -> Message:
    return next(item for item in messages if item.get("id") == request_id)


def run_process(data: bytes, *arguments: str) -> tuple[int, list[Message], bytes]:
    result = subprocess.run(
        [sys.executable, "-c", PROGRAM, "lsp", *arguments],
        input=data,
        capture_output=True,
        timeout=DEADLINE,
        check=False,
    )
    return result.returncode, frames(result.stdout), result.stderr


def cli_json(*arguments: str) -> Message:
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        cli.main([*arguments, "--format", "json"])
    return json.loads(out.getvalue())


def test_formatting_over_a_process() -> None:
    uri = "untitled:Untitled-1"
    text = (
        "shape A:\r\n  id: Int  # \xe9\U0001d11e\r\n"
        "relationship same(a,b:A): a.id==b.id\r\n"
    )
    code, messages, stderr = run_process(
        frame(INIT)
        + frame(notify("initialized"))
        + frame(opened(uri, text))
        + frame(formatting(1, uri))
        + frame(closed(uri))
        + frame(SHUTDOWN)
        + frame(EXIT),
        "--stdio",
    )
    assert (code, stderr) == (0, b"")
    # The only notifications are the buffer's diagnostics, which the reader
    # thread's timing may place before or after an answer.
    assert all(
        message["method"] == "textDocument/publishDiagnostics"
        and message["params"]["uri"] == uri
        for message in messages
        if "method" in message
    )
    assert [message for message in messages if "method" not in message] == [
        response(messages, 0),
        {
            "jsonrpc": "2.0",
            "id": 1,
            "result": [
                {
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": 3, "character": 0},
                    },
                    "newText": (
                        "shape A:\r\n    id: Int  # \xe9\U0001d11e\r\n\r\n"
                        "relationship same(a, b: A): a.id == b.id\r\n"
                    ),
                }
            ],
        },
        {"jsonrpc": "2.0", "id": 99, "result": None},
    ]


def test_main_serves_a_stdin_its_caller_replaced(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """`main(["lsp"])` in process reads the descriptor of the stdin its
    caller set, whichever it is, as a process reads descriptor 0: a session,
    an end of input before shutdown, a refused header and a read that fails;
    a stdin with no descriptor raises before anything is served. Each case
    ends at its reader's last read, so no read outlives its stream."""
    session = frame(INIT) + frame(notify("initialized")) + frame(SHUTDOWN)
    refused = "pietto lsp: invalid message header; stopping\n"
    data = tmp_path / "stdin"
    for written, mode, code, ids, stderr in (
        (session, "rb", 0, [0, 99], ""),
        (frame(INIT), "rb", 1, [0], ""),
        (b"Content-Length: x\r\n\r\n{}", "rb", 1, [], refused),
        (session, "ab", 1, [], refused),  # os.read of a write-only descriptor
    ):
        data.write_bytes(written)
        out = io.BytesIO()
        with data.open(mode) as stream:
            monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(stream))
            monkeypatch.setattr(sys, "stdout", io.TextIOWrapper(out))
            assert cli.main(["lsp"]) == code
            sys.stdout.flush()
        assert [message.get("id") for message in frames(out.getvalue())] == ids
        assert capsys.readouterr().err == stderr
    monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(io.BytesIO(session)))
    with pytest.raises(io.UnsupportedOperation):
        cli.main(["lsp"])


def test_main_raises_what_its_caller_stdout_raises(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Only an OSError or a ValueError from the stdout a caller set closes
    the output. Another Exception is an error inside Pietto: it is reported,
    and the error answer's own write raises it from `main`. A BaseException
    that is no Exception passes every handler."""

    class Stop(BaseException):
        pass

    class Raising(io.RawIOBase):
        name = "raising"

        def __init__(self, error: BaseException) -> None:
            self.error = error

        def writable(self) -> bool:
            return True

        def write(self, data: object) -> int:
            raise self.error

    data = tmp_path / "stdin"
    data.write_bytes(frame(INIT))
    for error, stderr in (
        (RuntimeError("no"), "pietto lsp: internal error; continuing\n"),
        (Stop("no"), ""),
    ):
        with data.open("rb") as stream:
            monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(stream))
            monkeypatch.setattr(sys, "stdout", io.TextIOWrapper(Raising(error)))
            with pytest.raises(type(error), match="^no$"):
                cli.main(["lsp"])
        err = capsys.readouterr().err
        assert err.startswith(stderr) and (err == "") == (stderr == "")


@pytest.mark.parametrize("fields", (1, 400))
def test_a_closed_output_ends_the_session_with_status_1(fields: int) -> None:
    """Of whatever size the frame is that the output refuses: a small one stays in the
    buffer of standard output, a large one does not."""
    process = subprocess.Popen(
        [sys.executable, "-c", PROGRAM, "lsp"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    text = "shape X:\n" + "".join(f"    f{n}: Nope{n}\n" for n in range(fields))
    with process:
        assert process.stdin and process.stdout and process.stderr
        process.stdin.write(frame(INIT))
        process.stdin.flush()
        assert process.stdout.readline().startswith(b"Content-Length: ")
        process.stdout.close()
        process.stdin.write(frame(opened("untitled:Untitled-1", text)))
        process.stdin.flush()
        # The input stays open: only the output ends the session.
        assert (process.wait(DEADLINE), process.stderr.read()) == (1, b"")


@pytest.mark.skipif(not os.path.exists("/dev/full"), reason="needs /dev/full")
def test_an_output_that_fails_otherwise_ends_the_session_with_its_reason() -> None:
    with open("/dev/full", "wb") as full:
        done = subprocess.run(
            [sys.executable, "-c", PROGRAM, "lsp"],
            input=frame(INIT),
            stdout=full,
            stderr=subprocess.PIPE,
            timeout=DEADLINE,
        )
    assert (done.returncode, done.stderr) == (
        2,
        b"pietto: error: standard output could not be written: "
        b"No space left on device (errno 28)\n",
    )


@pytest.mark.skipif(sys.platform == "win32", reason="needs sh")
@pytest.mark.parametrize(("closing", "name"), (("<&-", b"input"), (">&-", b"output")))
def test_a_session_without_a_standard_stream_ends_with_status_1(
    closing: str, name: bytes
) -> None:
    done = subprocess.run(
        [
            "sh",
            "-c",
            f'exec "$@" {closing}',
            "sh",
            sys.executable,
            "-c",
            PROGRAM,
            "lsp",
        ],
        input=frame(INIT) + frame(SHUTDOWN) + frame(EXIT),
        capture_output=True,
        timeout=DEADLINE,
        check=False,
    )
    notice = b"pietto: error: standard " + name + b" is closed\n"
    assert (done.returncode, done.stdout, done.stderr) == (1, b"", notice)


def test_main_returns_1_after_its_callers_stdout_refused_a_frame(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    class Refusing(io.RawIOBase):
        refuses = True

        def writable(self) -> bool:
            return True

        def write(self, data: Any) -> int:
            if self.refuses:
                raise BrokenPipeError
            return len(data)

    raw = Refusing()
    data = tmp_path / "stdin"
    data.write_bytes(frame(INIT) + frame(SHUTDOWN) + frame(EXIT))
    # The reader of the first session can outlive it, so the second has an input of its own.
    with data.open("rb") as stream, data.open("rb") as again:
        monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(stream))
        out = io.TextIOWrapper(io.BufferedWriter(raw))
        monkeypatch.setattr(sys, "stdout", out)
        assert cli.main(["lsp"]) == 1
        # The refused frame stays the caller's; an output that takes it serves a session.
        raw.refuses = False
        out.flush()
        monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(again))
        assert cli.main(["lsp"]) == 0


@pytest.mark.skipif(sys.platform != "linux", reason="Linux enforces RLIMIT_AS")
def test_a_deep_document_ends_no_session_in_a_limited_address_space(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The server then has a smaller stack, but not just the 2 MiB of its own thread."""
    monkeypatch.setitem(globals(), "PROGRAM", public.in_room(800))
    source = "shape Row:\n    id: Int\n\n"
    source += 'source rows: Row = postgres.table("app.rows")\n\n'
    source += "query q:\n    from rows\n    where {}\n    select:\n        id\n"
    deep = source.format(" or ".join(f"id == {n}" for n in range(3000)))
    session = Editing(tmp_path)
    assert session.edit("q.pietto", deep) == ["PIE-S2006"]
    assert session.edit("q.pietto", source.format("id == 1")) == []
    assert session.finish() == 0


def formatting(request_id: int, uri: object, **options: object) -> Message:
    return {
        "jsonrpc": "2.0",
        "id": request_id,
        "method": "textDocument/formatting",
        "params": {
            "textDocument": {"uri": uri},
            "options": options or {"tabSize": 4, "insertSpaces": True},
        },
    }


class ProcessClient:
    """A `pietto lsp` process whose stdout a reader thread parses frame by
    frame, so every wait has a deadline and any stray byte fails."""

    def __init__(self) -> None:
        self.process = subprocess.Popen(
            [sys.executable, "-c", PROGRAM, "lsp"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        self.messages: queue.Queue[Message | str | None] = queue.Queue()
        self.received: list[Message] = []
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self) -> None:
        stream = self.process.stdout
        assert stream is not None
        while header := stream.readline():
            if (
                not header.startswith(b"Content-Length: ")
                or stream.readline() != b"\r\n"
            ):
                self.messages.put(f"stray output: {header!r}")
                break
            self.messages.put(json.loads(stream.read(int(header[16:]))))
        self.messages.put(None)

    def receive(self) -> Message | None:
        message = self.messages.get(timeout=DEADLINE)
        assert not isinstance(message, str), message
        if message is not None:
            self.received.append(message)
        return message

    def send(self, *messages: object) -> None:
        assert self.process.stdin is not None
        self.process.stdin.write(b"".join(frame(m) for m in messages))
        self.process.stdin.flush()

    def finish(self) -> int:
        self.send(SHUTDOWN, EXIT)
        assert self.process.stdin is not None
        self.process.stdin.close()
        while self.receive() is not None:
            pass
        assert self.process.stderr is not None
        # The server hides a defect behind a poorer answer and says so only here.
        assert b"internal error" not in self.process.stderr.read()
        return self.process.wait(timeout=DEADLINE)


ROOT_MAIN = (
    'from "package:example/model/model.pietto" import (\n    source users,\n)\n\n'
    "query ids:\n    from users\n    select:\n        id\n"
)


def package_root(root: Path, main: str = ROOT_MAIN, *, shared: bool = False) -> None:
    """A schema-4 root whose module imports its dependency's, pinned as
    `_write_package_tree` pins them; ``shared``, a second dependency declares
    the model too, so the two share it (Phase85)."""
    root.mkdir()
    middle = _TreePackage("deps/mid", "mid", dependencies=("deps/model",))
    _write_package_tree(
        root,
        _TreePackage(
            "deps/model",
            "model",
            (
                (
                    "model.pietto",
                    b"shape User:\n    id: UUID\n    email: Text | None\n"
                    b"    deleted_at: Timestamp | None\n\n"
                    b'source users: User = postgres.table("public.users")\n\n'
                    b"export (\n    shape User,\n    source users,\n)\n",
                ),
            ),
        ),
        *((middle,) if shared else ()),
        _TreePackage(
            ".",
            "shop",
            (("main.pietto", main.encode()),),
            ("deps/model", *(("deps/mid",) if shared else ())),
        ),
    )


@pytest.mark.parametrize("shared", [False, True], ids=["one-edge", "shared"])
def test_a_package_root_is_checked_as_its_package_tree_by_the_server(
    tmp_path: Path, shared: bool
) -> None:
    # The server checks a schema-4 root as check --project does, as its package
    # tree: an unsaved buffer of a root module shows what that module reports
    # once saved, and nothing is published at pietto.toml.
    root, saved = tmp_path / "shop", tmp_path / "saved"
    unsaved = ROOT_MAIN.replace("        id\n", "        nope\n")
    package_root(root, shared=shared)
    package_root(saved, unsaved, shared=shared)
    assert cli.main(["check", "--project", str(root)]) == 0
    expected = cli_json("check", "--project", str(saved))["diagnostics"]
    assert expected
    uri = (root / "main.pietto").as_uri()
    client = ProcessClient()
    client.send(init(root), notify("initialized"), opened(uri, unsaved))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    assert client.finish() == 0
    assert publishes(client.received, (root / "pietto.toml").as_uri()) == []
    shown = publishes(client.received, uri)[-1]
    assert shown["version"] == 1
    assert [
        (item["code"], item["range"]["start"]) for item in shown["diagnostics"]
    ] == [
        (
            item["code"],
            {
                "line": item["location"]["line"] - 1,
                "character": item["location"]["column"] - 1,
            },
        )
        for item in expected
    ]


@pytest.mark.parametrize("case", ["dependency", "root", "unpinned-root"])
def test_a_saved_package_module_is_checked_against_its_pin_by_the_server(
    tmp_path: Path, case: str
) -> None:
    # A module rewritten on disk under an open root: on the next change the
    # server shows what check --project shows. A dependency module, or a root
    # module under a root pin, refuses the whole tree at its package's
    # manifest, where the root then selects nothing (its open module is
    # checked as a file of its own); without a root pin the saved root module
    # is checked. The server never writes a pin.
    root = tmp_path / "shop"
    package_root(root)
    config = root / "pietto.toml"
    if case == "unpinned-root":
        lines = config.read_bytes().splitlines(keepends=True)
        config.write_bytes(b"".join(x for x in lines if not x.startswith(b"sha256 = ")))
    written = config.read_bytes()
    uri = (root / "main.pietto").as_uri()
    client = ProcessClient()
    client.send(init(root), notify("initialized"), opened(uri, ROOT_MAIN))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    module = "deps/model/model.pietto" if case == "dependency" else "main.pietto"
    (root / module).write_bytes((root / module).read_bytes() + b"\n")
    client.send(changed(uri, (root / "main.pietto").read_text(encoding="utf-8"), 2))
    while not any(p.get("version") == 2 for p in publishes(client.received, uri)):
        assert client.receive() is not None
    assert client.finish() == 0
    assert config.read_bytes() == written
    shown = {p["uri"]: p["diagnostics"] for p in publishes(client.received)}
    errors = cli_json("check", "--project", str(root))["cli_errors"]
    if case == "unpinned-root":
        assert (errors, shown) == ([], {uri: []})
        return
    [error] = errors
    assert ("(found " in error["message"]) == (case == "root")
    assert set(shown) == {(root / error["path"]).as_uri(), uri}
    assert shown[(root / error["path"]).as_uri()] == [
        {
            "range": {
                "start": {"line": 0, "character": 0},
                "end": {"line": 0, "character": 0},
            },
            "severity": 1,
            "source": "pietto",
            "message": f"project error: {error['kind']}: {error['message']}",
        }
    ]


def test_a_schema_3_package_root_is_still_refused_by_the_server(
    tmp_path: Path,
) -> None:
    # Schema 3 keeps check --project's config_schema refusal, at pietto.toml.
    root = tmp_path / "shop"
    package_root(root)
    config = root / "pietto.toml"
    config.write_bytes(
        config.read_bytes()
        .replace(b"schema_version = 4", b"schema_version = 3")
        .replace(b"\n\n[capability_environment]\n", b"\n")
    )
    toml_uri = config.as_uri()
    client = ProcessClient()
    client.send(init(root), notify("initialized"))
    while not publishes(client.received, toml_uri):
        assert client.receive() is not None
    assert client.finish() == 0
    message = (
        "check --project reads schema_version 1, 2 or 4 projects and emit-sql"
        " --project schema_version 2 or 4 ones; this schema_version 3"
        " package-root project is read by check --project, emit-sql --project"
        " and explain --project once converted to schema_version 4."
    )
    assert cli_json("check", "--project", str(root))["cli_errors"] == [
        {"kind": "config_schema", "message": message, "path": "pietto.toml"}
    ]
    assert publishes(client.received, toml_uri) == [
        {
            "uri": toml_uri,
            "diagnostics": [
                {
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": 0, "character": 0},
                    },
                    "severity": 1,
                    "source": "pietto",
                    "message": f"project error: config_schema: {message}",
                }
            ],
        }
    ]


SELECTS_ALL = 'schema_version = 2\n\n[sources]\ninclude = ["**/*.pietto"]\n'
ROWS = 'shape R:\n    id: Int\nsource r: R = postgres.table("r")\nexport source r\n'
READS_ROWS = 'from "{}.pietto" import (source r)\ntable t:\n    from r\n    select:\n        id\n'


@pytest.mark.parametrize("schema", [2, 1])
@pytest.mark.parametrize(
    "case", ["dangling link", "second name", "directory", "unreadable directory"]
)
def test_a_name_that_a_root_cannot_use_hides_no_error_of_another_module(
    tmp_path: Path, case: str, schema: int
) -> None:
    (tmp_path / "pietto.toml").write_text(SELECTS_ALL.replace("2", str(schema), 1))
    (tmp_path / "rows.pietto").write_text(ROWS)
    (tmp_path / "closed.pietto").write_text("shape S:\n    id: Nope\n")
    (tmp_path / "open.pietto").write_text("")
    (tmp_path / "reader.pietto").write_text("")
    name = "x.pietto"
    if case == "dangling link":
        (tmp_path / name).symlink_to(tmp_path / "gone")
    elif case == "second name":
        os.link(tmp_path / "rows.pietto", tmp_path / name)
    elif case == "directory":
        (tmp_path / name).mkdir()
    elif sys.platform == "win32" or os.geteuid() == 0:
        pytest.skip("this user reads every directory")
    else:
        name = "volume"
        (tmp_path / name).mkdir(mode=0)
    [error] = cli_json("check", "--project", str(tmp_path))["cli_errors"]
    client = Editing(tmp_path, tmp_path)
    try:
        assert client.edit("open.pietto", "table t: from\n") == ["PIE-P1000"]
        # A module without an error stays clean, also beside the name.
        assert client.edit("open.pietto", "shape Open:\n    id: Int\n") == []
        reader = client.edit("reader.pietto", READS_ROWS.format("x"))
    finally:
        assert client.finish() == 0
        if name == "volume":
            (tmp_path / name).chmod(0o700)
    shown = {
        item["uri"].rpartition("/")[2]: [
            found.get("code") or found["message"] for found in item["diagnostics"]
        ]
        for item in publishes(client.received)
    }
    assert error["path"] == name
    assert shown[name] == [f"project error: {error['kind']}: {error['message']}"]
    if schema == 1:  # the root selects no module, and an open one is checked alone
        assert "closed.pietto" not in shown and reader == ["PIE-S2708", "PIE-S2301"]
    else:
        assert shown["closed.pietto"] == ["PIE-S2002"]
        assert shown["reader.pietto"] == (
            ["PIE-S2701"]
            if name == "volume"
            else ["Not checked: this module imports x.pietto, which has errors."]
        )


@pytest.mark.parametrize("change", ["deleted", "renamed", "excluded", "broken"])
def test_an_open_module_that_its_root_leaves_is_checked_alone(
    tmp_path: Path, change: str
) -> None:
    config = tmp_path / "pietto.toml"
    config.write_text(SELECTS_ALL)
    (tmp_path / "rows.pietto").write_text(ROWS)
    text = READS_ROWS.format("rows")
    (tmp_path / "reader.pietto").write_text(text)
    client = Editing(tmp_path, tmp_path)
    assert client.edit("reader.pietto", text) == []
    assert client.edit("rows.pietto", ROWS + "# read again\n") == []
    uri = (tmp_path / "reader.pietto").as_uri()
    # Its root still selects it: no other analysis of it.
    assert all(item["diagnostics"] == [] for item in publishes(client.received, uri))
    if change == "deleted":
        (tmp_path / "reader.pietto").unlink()
    elif change == "renamed":
        (tmp_path / "reader.pietto").rename(tmp_path / "moved.pietto")
    elif change == "excluded":
        config.write_text(SELECTS_ALL + 'exclude = ["reader.pietto"]\n')
    else:
        config.write_text("[sources\n")
    client.edit("rows.pietto", ROWS)
    client.request("hover", "reader.pietto", position={"line": 0, "character": 0})
    assert client.finish() == 0
    last = publishes(client.received, uri)[-1]
    assert [item["code"] for item in last["diagnostics"]] == ["PIE-S2708", "PIE-S2301"]
    assert last["version"] == 1


@pytest.mark.parametrize("conflict", ["two project roots", "two URIs"])
def test_a_document_without_an_error_is_told_of_a_new_conflict(
    tmp_path: Path, conflict: str
) -> None:
    outer, inner = tmp_path / "outer", tmp_path / "outer" / "inner"
    inner.mkdir(parents=True)
    text = "shape {}:\n    id: Int\n"
    for path in (outer / "main", inner / "rows", inner / "other"):
        path.with_suffix(".pietto").write_text(text.format(path.name.title()))
    (inner / "pietto.toml").write_text(SELECTS_ALL.replace("**/*", "other"))
    uri = (inner / "rows.pietto").as_uri()
    sent = [opened(uri, text.format("Rows"))]
    if conflict == "two URIs":  # the outer root does not select the document
        (outer / "pietto.toml").write_text(SELECTS_ALL.replace("**/*", "*"))
        roots, edited = [outer, inner], outer / "main.pietto"
        other = uri.replace("/inner/", "/inner/./")
        sent.append(opened(other, text.format("Rows")))
    else:  # it does, and the inner root is configured by a link beside it
        (outer / "pietto.toml").write_text(SELECTS_ALL)
        (tmp_path / "link").symlink_to(inner, target_is_directory=True)
        roots, edited = [outer, tmp_path / "link"], tmp_path / "link" / "other.pietto"
    client = Editing(edited.parent, *roots)
    client.send(*sent, opened(edited.as_uri(), edited.read_text()))
    assert client.receive() is not None
    start = {"line": 0, "character": 0}
    client.request("hover", edited.name, position=start)
    assert all(item["diagnostics"] == [] for item in publishes(client.received, uri))
    # Only the root of the edited document has an event.
    (inner / "pietto.toml").write_text(SELECTS_ALL)
    client.send(changed(edited.as_uri(), edited.read_text() + "# again\n", 2))
    client.request("hover", edited.name, position=start)
    assert client.finish() == 0
    for document in sent:
        uri = document["params"]["textDocument"]["uri"]
        [shown] = publishes(client.received, uri)[-1]["diagnostics"]
        assert conflict in shown["message"]


def test_a_refusal_carries_the_version_of_its_document(tmp_path: Path) -> None:
    uri = (tmp_path / "typing.pietto").as_uri()
    unversioned = changed(uri, "", 0, ranged=True)
    del unversioned["params"]["textDocument"]["version"]
    client = ProcessClient()
    client.send(init(), notify("initialized"), opened(uri, "", 11), unversioned)
    while not any(item["diagnostics"] for item in publishes(client.received, uri)):
        assert client.receive() is not None
    assert client.finish() == 0
    [refusal] = [
        item for item in publishes(client.received, uri) if item["diagnostics"]
    ]
    assert refusal["version"] == 11
    assert "whole-document" in refusal["diagnostics"][0]["message"]


@pytest.mark.parametrize(
    ("version", "between", "last"),
    [(2, [], 2), (1, [], 1), (2, ["open"] * 99, 2), (2, ["open"] * 100, 1)]
    + [(2, ["close"], 1)],
)
def test_a_change_that_overtakes_the_open_of_its_document(
    tmp_path: Path, version: int, between: list[str], last: int
) -> None:
    # A newer change counts if the open is one of the next 100 document events.
    uri, other = ((tmp_path / f"{n}.pietto").as_uri() for n in ("typing", "other"))
    client = ProcessClient()
    client.send(init(), notify("initialized"), changed(uri, SINGLE, version))
    for event in between:
        client.send(opened(other, "") if event == "open" else closed(uri))
    client.send(opened(uri, "", 1))
    while not any(p.get("version") == last for p in publishes(client.received, uri)):
        assert client.receive() is not None
    assert client.finish() == 0
    params = publishes(client.received, uri)[-1]
    assert (params["version"], params["diagnostics"] != []) == (last, last == 2)


def test_an_edit_of_100_files_that_overtakes_their_opens_counts_in_each(
    tmp_path: Path,
) -> None:
    uris = [(tmp_path / f"{n}.pietto").as_uri() for n in range(100)]
    client = ProcessClient()
    client.send(init(), notify("initialized"))
    client.send(*(changed(uri, SINGLE, 2) for uri in uris))
    client.send(*(opened(uri, "", 1) for uri in uris))
    for uri in uris:
        while not any(p["version"] == 2 for p in publishes(client.received, uri)):
            assert client.receive() is not None, uri
    assert client.finish() == 0


def test_incremental_sync_applies_a_batch_to_successive_utf16_snapshots(
    tmp_path: Path,
) -> None:
    uri, control = ((tmp_path / f"{name}.pietto").as_uri() for name in ("edit", "full"))
    client = ProcessClient()
    start = init()
    start["params"]["initializationOptions"]["incrementalSync"] = True
    client.send(start, notify("initialized"))

    def edit(
        first: tuple[int, int], last: tuple[int, int], text: str, length: int
    ) -> Message:
        return {
            "range": {
                "start": {"line": first[0], "character": first[1]},
                "end": {"line": last[0], "character": last[1]},
            },
            "rangeLength": length,
            "text": text,
        }

    def change(version: int, *parts: Message) -> Message:
        return notify(
            "textDocument/didChange",
            textDocument={"uri": uri, "version": version},
            contentChanges=list(parts),
        )

    def published(name: str, version: int) -> list[Message]:
        while not any(
            p.get("version") == version for p in publishes(client.received, name)
        ):
            assert client.receive() is not None
        return publishes(client.received, name)[-1]["diagnostics"]

    # An early edit needs the opening text. Include a BOM, a surrogate pair and both CRLF and CR.
    source = '\ufeff"🍏"\r\nreplace\r' + SINGLE
    client.send(
        change(1, edit((0, 2), (0, 4), "abc", 2)),
        change(2, edit((0, 2), (0, 5), "a", 3), edit((0, 1), (2, 0), "", 13)),
        opened(uri, source, 0),
        opened(control, "\ufeff" + SINGLE),
    )
    shown = published(uri, 2)
    assert shown == published(control, 1) and shown
    assert (
        response(client.received, 0)["result"]["capabilities"]["textDocumentSync"][
            "change"
        ]
        == 2
    )
    line = SINGLE.splitlines()[8]
    col = line.index("nope_u")
    client.send(
        change(1, {"text": "ignored"}),
        change(3, edit((8, col), (8, col + 6), "email", 6)),
    )
    assert published(uri, 3) == []
    for bad in [
        edit((0, 1), (0, 2), "", 1),  # inside a UTF-16 pair
        edit((0, 0), (0, 2), "", 1),  # wrong rangeLength
        {"text": "", "rangeLength": -1},
        {"text": "", "rangeLength": 2},  # length without a range
        edit((0, 2), (0, 0), "", 0),
        edit((1, 0), (1, 0), "", 0),
        edit((0, 0), (0, 2), "\ud800", 2),
    ]:
        client.send(change(4, {"text": "🍏"}, bad))
        [refusal] = published(uri, 4)
        assert "could not apply" in refusal["message"]
        client.send(changed(uri, "", 5), opened(uri, "", 6))
        assert published(uri, 6) == []
        assert not any(p.get("version") == 5 for p in publishes(client.received, uri))
        client.send(opened(uri, "", 3))
        client.received.clear()
    assert client.finish() == 0


def test_versions_increase_and_the_last_publish_is_the_last_version(
    tmp_path: Path,
) -> None:
    def text(version: int) -> str:
        return SINGLE.replace("nope_u", "nope_" * version)

    uri = (tmp_path / "typing.pietto").as_uri()
    client = ProcessClient()
    client.send(init(), notify("initialized"), opened(uri, text(1), 1))
    client.send(*(changed(uri, text(v), v) for v in range(2, 21)))
    # Whatever the timing, the server publishes version 20 last.
    while not any(p.get("version") == 20 for p in publishes(client.received, uri)):
        assert client.receive() is not None
    assert client.finish() == 0
    sets = publishes(client.received, uri)
    versions = [p["version"] for p in sets]
    assert versions == sorted(set(versions)) and versions[-1] == 20
    for params in sets:
        file = tmp_path / f"v{params['version']}.pietto"
        file.write_text(text(params["version"]), encoding="utf-8")
        assert params["diagnostics"] == [
            {
                # ASCII without a BOM: a UTF-16 position is the 1-based place less one.
                "range": {
                    "start": {"line": at["line"] - 1, "character": at["column"] - 1},
                    "end": {
                        "line": at["end_line"] - 1,
                        "character": at["end_column"] - 1,
                    },
                },
                "severity": 1 if item["severity"] == "error" else 2,
                "code": item["code"],
                "source": "pietto",
                "message": item["message"]
                + (
                    ""
                    if item["suggestion"] is None
                    or item["suggestion"] in item["message"]
                    else "\n" + item["suggestion"]
                ),
            }
            for item in cli_json("check", str(file))["diagnostics"]
            for at in [item["location"]]
        ]


def test_single_file_relation_symbols_and_from_targets(tmp_path: Path) -> None:
    text = """table seed:
    values(id: Int)
query result:
    let kept:
        from seed
        select id
    from kept
    select id
"""
    uri = (tmp_path / "main.pietto").as_uri()
    document = {"uri": uri}

    def at(method: str, line: int, character: int) -> Message:
        return notify(
            f"textDocument/{method}",
            textDocument=document,
            position={"line": line, "character": character},
        )

    client = ProcessClient()
    client.send(init(), notify("initialized"), opened(uri, text))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    client.send(
        notify("textDocument/documentSymbol", textDocument=document) | {"id": 1},
        notify("workspace/symbol", query="") | {"id": 2},
        at("definition", 4, 13) | {"id": 3},  # from seed
        at("definition", 6, 9) | {"id": 4},  # from kept
        at("hover", 6, 9) | {"id": 5},
        at("definition", 1, 4) | {"id": 6},  # values
        at("hover", 1, 4) | {"id": 7},
        at("hover", 4, 8) | {"id": 8},  # the word `from`
    )
    assert client.finish() == 0
    assert publishes(client.received, uri)[-1]["diagnostics"] == []
    for request_id in (1, 2):
        symbols = response(client.received, request_id)["result"]
        assert sorted(item["name"] for item in symbols) == ["result", "seed"]
    target = response(client.received, 3)["result"]
    assert target["uri"] == uri
    assert target["range"]["start"] == {"line": 0, "character": 0}
    target = response(client.received, 4)["result"]["range"]
    assert target["start"] == {"line": 3, "character": 4}
    assert response(client.received, 5)["result"]["contents"]["value"] == (
        "let kept\n  id: Int"
    )
    for request_id in (6, 7, 8):
        assert response(client.received, request_id)["result"] is None


def test_single_file_set_operations_have_columns_and_operands(tmp_path: Path) -> None:
    """A set shows the columns of its first operand, with the types of all, and None
    where the operation can give one."""
    text = """table one:
    values(id: Int, v: Decimal(4, 1))
table two:
    from one
    select key = id, v = None
query every:
    let both:
        union all one, two
    from both
    select id, v
table shared:
    intersect all one, two
table less:
    except distinct two, one
query last:
    from every
    let s = shared
    let r = less
    cross join s
    cross join r
    select id = every.id
"""
    uri = (tmp_path / "main.pietto").as_uri()
    document = {"uri": uri}

    def at(method: str, line: int, character: int) -> Message:
        return notify(
            f"textDocument/{method}",
            textDocument=document,
            position={"line": line, "character": character},
        )

    client = ProcessClient()
    client.send(init(), notify("initialized"), opened(uri, text))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    client.send(
        at("definition", 7, 23) | {"id": 1},  # union all one, two
        at("hover", 8, 10) | {"id": 2},  # from both
        at("hover", 16, 13) | {"id": 3},  # let s = shared
        at("hover", 17, 13) | {"id": 4},  # let r = less
    )
    assert client.finish() == 0
    assert publishes(client.received, uri)[-1]["diagnostics"] == []
    target = response(client.received, 1)["result"]
    assert (target["uri"], target["range"]["start"]["line"]) == (uri, 2)
    shown = [
        response(client.received, request_id)["result"]["contents"]["value"]
        for request_id in (2, 3, 4)
    ]
    assert shown == [
        "let both\n  id: Int\n  v: Decimal(4, 1) | None",
        "table shared\n  id: Int\n  v: Decimal(4, 1)",
        "table less\n  key: Int\n  v: Decimal(4, 1) | None",
    ]


def test_calendar_calls_check_in_the_editor_and_complete(tmp_path: Path) -> None:
    """The editor checks the calendar calls as `check` does: the parts,
    `months_between` and `add_months` of a Timestamp pass, a Date beside a
    Timestamp is PIE-S2104 at the call; completion offers each new name."""
    text = """shape Event:
    at: Timestamp
    on: Date

source events: Event = postgres.table("events")

query result:
    from events
    select:
        q = quarter(on)
        w = weekday(at)
        n = months_between(at, at)
        later = add_months(at, 1)
        cut = date_trunc("week", at)
"""
    uri = (tmp_path / "main.pietto").as_uri()
    client = ProcessClient()
    client.send(init(), notify("initialized"), opened(uri, text))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    client.send(changed(uri, text.replace("(at, at)", "(on, at)"), 2))
    while len(publishes(client.received, uri)) < 2:
        assert client.receive() is not None
    client.send(
        notify(
            "textDocument/completion",
            textDocument={"uri": uri},
            position={"line": 0, "character": 0},
        )
        | {"id": 1}
    )
    assert client.finish() == 0
    first, second = (item["diagnostics"] for item in publishes(client.received, uri))
    assert first == []
    assert [
        (item["code"], item["range"], item["message"], item.get("data"))
        for item in second
    ] == [
        (
            "PIE-S2104",
            {
                "start": {"line": 11, "character": 12},
                "end": {"line": 11, "character": 34},
            },
            "Invalid arguments for function months_between: expected two Dates or two "
            "Timestamps, got Date and Timestamp; date_of(ts) gives a Timestamp's Date",
            None,
        )
    ]
    functions = {
        item["label"]
        for item in response(client.received, 1)["result"]
        if item["kind"] == 3
    }
    assert functions >= {
        "second",
        "microsecond",
        "quarter",
        "weekday",
        "day_of_year",
        "iso_year",
        "iso_week",
        "months_between",
    }


CHECKED = """shape Order:
    o_orderkey: Int

source orders: Order = postgres.table("orders")

check positive:
    from orders
    ensure o_orderkey > 0
"""


def test_a_package_root_shows_the_warnings_of_its_check(tmp_path: Path) -> None:
    root = tmp_path / "shop"
    text = ROOT_MAIN.replace(
        "    select:\n        id\n",
        '    where email not in ("open",)\n'
        "    select:\n        id\n        half = len(email) / 2\n",
    )
    package_root(root, text)
    uri = (root / "main.pietto").as_uri()
    client = ProcessClient()
    client.send(init(root), notify("initialized"), opened(uri, text))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    assert client.finish() == 0
    (shown,) = publishes(client.received, uri)
    checked = cli_json("check", "--project", str(root))
    assert checked["ok"]
    assert (
        [(item["code"], item["message"]) for item in shown["diagnostics"]]
        == [(item["code"], item["message"]) for item in checked["diagnostics"]]
        != []
    )
    assert [item["code"] for item in shown["diagnostics"]] == ["PIE-S2384", "PIE-S2106"]


def test_a_round_elsewhere_in_a_project_changes_no_hover(tmp_path: Path) -> None:
    """The warnings of a `round` read decimal places that the check itself does not find."""
    text = (
        "shape Item:\n    a: Decimal(10, 2)\n    b: Decimal(12, 4)\n\n"
        'source items: Item = postgres.table("items")\n\n'
        "query plain:\n    from items\n    let q = a / b\n    select:\n        q\n"
    )
    rounded = (
        text + "\nquery r:\n    from items\n    select:\n        e = round(a / b, 2)\n"
    )
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    uri = path.as_uri()
    hover = notify(
        "textDocument/hover",
        textDocument={"uri": uri},
        position={"line": 8, "character": 8},
    )
    client = ProcessClient()
    client.send(init(tmp_path), notify("initialized"), opened(uri, text))
    for version in (1, 2):
        while len(publishes(client.received, uri)) < version:
            assert client.receive() is not None
        client.send({"id": version, **hover})
        while not any(m.get("id") == version for m in client.received):
            assert client.receive() is not None
        if version == 1:
            client.send(changed(uri, rounded, 2))
    assert client.finish() == 0
    before, after = (
        response(client.received, version)["result"]["contents"]["value"]
        for version in (1, 2)
    )
    assert before == after
    assert before.startswith("let q: Decimal")


@pytest.mark.parametrize("project", [False, True])
def test_check_blocks_are_document_symbols(tmp_path: Path, project: bool) -> None:
    roots = [tmp_path] if project else []
    if project:
        (tmp_path / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
        )
    path = tmp_path / "main.pietto"
    path.write_text(CHECKED, encoding="utf-8")
    uri = path.as_uri()
    client = ProcessClient()
    client.send(
        init(*roots, hierarchical_symbols=True),
        notify("initialized"),
        opened(uri, CHECKED),
    )
    while not publishes(client.received, uri):
        assert client.receive() is not None
    client.send(
        notify("textDocument/documentSymbol", textDocument={"uri": uri}) | {"id": 1}
    )
    assert client.finish() == 0
    assert publishes(client.received, uri)[-1]["diagnostics"] == []
    symbols = response(client.received, 1)["result"]
    assert [(item["name"], item["kind"], item["detail"]) for item in symbols] == [
        ("Order", 5, "shape Order"),
        ("orders", 13, "source orders"),
        ("positive", 5, "check positive"),
    ]
    assert symbols[-1]["range"] == {
        "start": {"line": 5, "character": 0},
        "end": {"line": 7, "character": 25},
    }


def test_project_constants_and_models_are_outlined_and_read_across_modules(
    tmp_path: Path,
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "limits.pietto").write_text(
        "export constant least\nleast: Int = 1\n", encoding="utf-8"
    )
    text = (
        'from "limits.pietto" import constant least as low\n'
        "shape Order:\n    id: Int\n    note: Text\n\n"
        'source orders: Order = postgres.table("orders")\n\n'
        "most: Int = 9\n\n"
        "query q:\n    from orders\n    where id > low and id < most\n"
        "    select:\n        id\n\n"
        "model orders:\n    near = id < 9\n    n = count()\n"
    )
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    uri = path.as_uri()
    client = ProcessClient()
    client.send(
        init(tmp_path, hierarchical_symbols=True),
        notify("initialized"),
        opened(uri, text),
    )
    while not publishes(client.received, uri):
        assert client.receive() is not None
    client.send(
        notify("textDocument/documentSymbol", textDocument={"uri": uri}) | {"id": 1},
        changed(uri, text.replace("id > low", "note == low"), 2),
    )
    while publishes(client.received, uri)[-1]["version"] != 2:
        assert client.receive() is not None
    first, *_, last = publishes(client.received, uri)
    assert first["diagnostics"] == []
    symbols = response(client.received, 1)["result"]
    assert [(item["name"], item["kind"], item["detail"]) for item in symbols] == [
        ("Order", 5, "shape Order"),
        ("orders", 13, "source orders"),
        ("most", 14, "constant most"),
        ("q", 5, "query q"),
        ("orders", 5, "model orders"),
    ]
    # The read is an Int, as the constant of the other module is.
    assert [item["code"] for item in last["diagnostics"]] == ["PIE-S2105"]
    # The open importer stays at version 2. Changing just the dependency
    # and closing its overlay must both refresh the importer's facts.
    limits = (tmp_path / "limits.pietto").as_uri()
    overlay = 'export constant least\nleast: Text = "a"\n'
    for event, errors in [
        (opened(limits, overlay), []),
        (closed(limits), last["diagnostics"]),
    ]:
        count = len(publishes(client.received, uri))
        client.send(event)
        while len(publishes(client.received, uri)) == count:
            assert client.receive() is not None
        current = publishes(client.received, uri)[-1]
        assert current["version"] == 2
        assert current["diagnostics"] == errors
    assert client.finish() == 0


def _published(tmp_path: Path, text: str, schema: int | None) -> list[dict[str, Any]]:
    """The diagnostics the server publishes last for `text`, opened as a file or as the one
    module of a project of that schema version."""
    roots = [] if schema is None else [tmp_path]
    if schema is not None:
        (tmp_path / "pietto.toml").write_text(
            f'schema_version = {schema}\n[sources]\ninclude = ["*.pietto"]\n',
            encoding="utf-8",
        )
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    uri = path.as_uri()
    client = ProcessClient()
    client.send(init(*roots), notify("initialized"), opened(uri, text))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    assert client.finish() == 0
    return publishes(client.received, uri)[-1]["diagnostics"]


@pytest.mark.parametrize("schema", [None, 1, 2])
def test_an_invalid_check_block_is_published(
    tmp_path: Path, schema: int | None
) -> None:
    text = CHECKED.replace("ensure o_orderkey > 0", "ensure o_orderkey + 1")
    (diagnostic,) = _published(tmp_path, text, schema)
    assert diagnostic["code"] == "PIE-S2808"
    assert diagnostic["range"]["start"] == {"line": 7, "character": 11}


def test_a_check_that_calls_an_imported_relationship_has_no_error(
    tmp_path: Path,
) -> None:
    (tmp_path / "base.pietto").write_text(
        "export source orders, relationship Placed\n"
        "shape Order:\n    id: Int\n    paid: Bool\n"
        'source orders: Order = postgres.table("orders")\n'
        "relationship Placed(o: Order): o.paid\n",
        encoding="utf-8",
    )
    text = (
        'from "base.pietto" import source orders, relationship Placed\n'
        "check placed:\n    from orders\n    where Placed(orders)\n    ensure id > 0\n"
    )
    assert _published(tmp_path, text, 2) == []


@pytest.mark.parametrize("schema", [1, 2])
def test_a_module_error_refuses_no_check_beside_it(tmp_path: Path, schema: int) -> None:
    text = CHECKED + "\nquery q:\n    from positive\n    select o_orderkey\n"
    (diagnostic,) = _published(tmp_path, text, schema)
    assert diagnostic["code"] == "PIE-S2301"
    assert diagnostic["range"]["start"] == {"line": 10, "character": 4}


def _large_check(case: str) -> str:
    """A check as large as the same query may be, before a check that is not Bool."""
    if case == "wide449":
        fields = "".join(f"    f{i}: Int\n" for i in range(449))
        selected = "".join(f"        f{i}\n" for i in range(449))
        return (
            f'shape Wide:\n{fields}\nsource wide: Wide = postgres.table("wide")\n'
            f"\ncheck c:\n    from wide\n    select:\n{selected}    ensure f0 > 0\n"
            "\ncheck not_bool:\n    from wide\n    ensure f1 + 1\n"
        )
    chain = " + ".join(["o_orderkey"] * 449)
    return (
        CHECKED
        + f"\ncheck c:\n    from orders\n    ensure {chain} > 0\n"
        + "\ncheck not_bool:\n    from orders\n    ensure o_orderkey + 1\n"
    )


@pytest.mark.parametrize("schema", [None, 2])
@pytest.mark.parametrize("case", ["deep449", "wide449"])
def test_a_large_check_leaves_every_check_checked(
    tmp_path: Path, case: str, schema: int | None
) -> None:
    text = _large_check(case)
    (diagnostic,) = _published(tmp_path, text, schema)
    assert diagnostic["code"] == "PIE-S2808"
    last = len(text.splitlines()) - 1
    assert diagnostic["range"]["start"] == {"line": last, "character": 11}


@pytest.mark.parametrize("check_first", [False, True])
@pytest.mark.parametrize("schema", [None, 1])
def test_checks_that_the_analysis_cannot_hold_are_published(
    tmp_path: Path, schema: int | None, check_first: bool
) -> None:
    # One level more than a query's WHERE may have.
    text = _large_check("deep449").replace("ensure ", "ensure o_orderkey + ")
    if check_first:
        at = text.index("check positive")
        text = text[at:] + "\n" + text[:at]
    found = _published(tmp_path, text, schema)
    assert [item["code"] for item in found] == ["PIE-S2808"] * 3
    assert all("could not be analysed" in item["message"] for item in found)


@pytest.mark.parametrize(
    ("physical", "project"),
    [(None, True), ("all limit 1", True), ("distinct", True), ("distinct", False)],
)
def test_recursive_let_names_its_binding_and_the_fields_it_reads(
    tmp_path: Path, physical: str | None, project: bool
) -> None:
    text = """query q:
    let __walk:
        recursive union distinct:
            anchor
            step
    from __walk
    select vertex
"""
    if physical:
        text = f"""shape Edge:
    src: Int
    dst: Int
source edges: Edge = postgres.table("app.edges")
query q:
    let __walk:
        recursive union {physical}:
            anchor edges.src
            step edges.src, edges.dst
    from __walk
    select vertex
"""
    if project:
        (tmp_path / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
        )
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    uri = path.as_uri()
    client = ProcessClient()
    client.send(
        init(tmp_path) if project else init(), notify("initialized"), opened(uri, text)
    )
    while not publishes(client.received, uri):
        assert client.receive() is not None
    lines = text.splitlines()
    requests = [
        ("anchor", "hover"),
        ("step", "hover"),
        ("from __walk", "hover"),
    ]
    if physical:
        requests.extend([("dst", "hover"), ("dst", "definition")])
    requests.append(("select vertex", "definition"))
    for request_id, (word, method) in enumerate(requests, 3):
        line = max(i for i, content in enumerate(lines) if word in content)
        position = lines[line].index(word) + len(word) - 1
        client.send(
            {
                "id": request_id,
                **notify(
                    f"textDocument/{method}",
                    textDocument={"uri": uri},
                    position={"line": line, "character": position},
                ),
            }
        )
        while not any(m.get("id") == request_id for m in client.received):
            assert client.receive() is not None
    assert client.finish() == 0
    assert publishes(client.received, uri)[0]["diagnostics"] == []
    assert response(client.received, 3)["result"] is None
    assert response(client.received, 4)["result"] is None
    walk = response(client.received, 5)["result"]["contents"]["value"]
    assert walk.splitlines()[0] == "let __walk"
    assert walk.splitlines()[1].startswith("  vertex: Int")
    if physical:
        shown = response(client.received, 6)["result"]["contents"]["value"]
        assert shown == "field dst: Int"
        target = response(client.received, 7)["result"]["range"]["start"]
        assert target == {"line": 2, "character": 4}
    # No clause writes the column: it comes with the `let`.
    walk = [line.startswith("    let __walk") for line in lines].index(True)
    target = response(client.received, 8 if physical else 6)["result"]["range"]
    assert target["start"] == {"line": walk, "character": 4}


def test_project_independent_order_error_tracks_the_edited_key(tmp_path: Path) -> None:
    text = """shape R:
    id: Int
source rows: R = postgres.table("rows")
query q:
    from rows
    select label = "😀", y = bad + 1
    order by missing
"""
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    uri = path.as_uri()
    client = ProcessClient()
    client.send(init(tmp_path), notify("initialized"), opened(uri, text))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    client.send(changed(uri, text.replace("missing", "y"), 2))
    while not any(p.get("version") == 2 for p in publishes(client.received, uri)):
        assert client.receive() is not None
    assert client.finish() == 0
    first, last = publishes(client.received, uri)
    assert first["diagnostics"] == [
        {
            "severity": 1,
            "code": "PIE-S2102",
            "source": "pietto",
            "message": f"Unknown field: {word}",
            "range": {
                "start": {"line": line, "character": start},
                "end": {"line": line, "character": start + len(word)},
            },
        }
        for line, start, word in [(5, 29, "bad"), (6, 13, "missing")]
    ]
    assert last["diagnostics"] == first["diagnostics"][:1]


def test_project_left_join_warning_tracks_the_edited_alias(tmp_path: Path) -> None:
    root = tmp_path / "shop"
    package_root(root)
    uri = (root / "main.pietto").as_uri()
    prefix = '    where users.email == "😀" and '
    predicate = 'other.email == "open"'
    text = ROOT_MAIN.replace(
        "    select:\n        id\n",
        "    let other = users\n"
        "    left join other on users.id == other.id\n"
        f'{prefix}{predicate} and other.email != "blocked"\n'
        "    select id = users.id\n",
    )
    client = ProcessClient()
    client.send(init(root), notify("initialized"), opened(uri, text))
    while not publishes(client.received, uri):
        assert client.receive() is not None
    client.send(changed(uri, ROOT_MAIN, 2))
    while not any(p.get("version") == 2 for p in publishes(client.received, uri)):
        assert client.receive() is not None
    assert client.finish() == 0
    first, last = publishes(client.received, uri)
    assert first["version"] == 1 and last["diagnostics"] == []
    (warning,) = first["diagnostics"]
    assert (warning["code"], warning["severity"]) == ("PIE-S2383", 2)
    assert "`other.email`" in warning["message"]
    line = text[: text.index(prefix)].count("\n")
    start = len(prefix.encode("utf-16-le")) // 2
    assert warning["range"] == {
        "start": {"line": line, "character": start},
        "end": {"line": line, "character": start + len(predicate)},
    }


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize("duplicate", [False, True])
def test_grouped_alias_suggestions_need_one_matching_output(
    tmp_path: Path, project: bool, duplicate: bool
) -> None:
    extra = ", second = sum(amount)" if duplicate else ""
    text = f"""shape Order:
    customer_id: Int
    amount: Int
source orders: Order = postgres.table("orders")
query q:
    from orders
    group by customer_id
    select customer_id, revenue = sum(orders.amount){extra}
    order by sum(amount) desc, count()
"""
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    uri = path.as_uri()
    if project:
        (tmp_path / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n',
            encoding="utf-8",
        )
    arguments = ("--project", str(tmp_path)) if project else (str(path),)
    original = cli_json("check", *arguments)["diagnostics"]
    errors = io.StringIO()
    with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(io.StringIO()):
        cli.main(["check", *arguments])
    client = ProcessClient()
    client.send(
        init(tmp_path) if project else init(), notify("initialized"), opened(uri, text)
    )
    while not any(item.get("version") == 1 for item in publishes(client.received, uri)):
        assert client.receive() is not None
    assert client.finish() == 0
    diagnostics = publishes(client.received, uri)[-1]["diagnostics"]
    assert [item["code"] for item in diagnostics] == [item["code"] for item in original]
    assert {item["code"] for item in diagnostics} == {"PIE-S2321"}
    hint = "Use the selected output `revenue` here."
    assert errors.getvalue().count(hint) == (0 if duplicate else 1)
    for item, before in zip(diagnostics, original, strict=True):
        line = before["location"]["line"]
        start = before["location"]["column"] - 1
        matched = text.splitlines()[line - 1][start:].startswith("sum(")
        expected = hint if matched and not duplicate else None
        assert before["suggestion"] == expected
        assert item["message"] == before["message"] + ("\n" + hint if expected else "")
        assert item["range"]["start"] == {"line": line - 1, "character": start}


EDITS_FILES = {
    "textDocument": {
        "codeAction": {"codeActionLiteralSupport": {"codeActionKind": {}}},
        "publishDiagnostics": {"relatedInformation": True},
    },
    "workspace": {
        "workspaceEdit": {"documentChanges": True, "resourceOperations": ["create"]}
    },
}


def contract_config(dialect: str, contract_file: str = "contract.json") -> str:
    return (
        f"{public.PROJECT_CONFIG}\n[contract.{dialect}]\n"
        f'emission_contract = "{contract_file}"\nsnapshot = "catalog.json"\n'
    )


def contract_root(tmp_path: Path, dialect: str) -> Path:
    """The two-source project, with its snapshot and no contract file yet."""
    root = contract.project(tmp_path, dialect)
    contract.write_snapshot(root, dialect)
    (root / "pietto.toml").write_text(contract_config(dialect), encoding="utf-8")
    return root


class ContractSession(ProcessClient):
    """A session on one module of `root` that asks at a line of its text."""

    def __init__(
        self,
        root: Path,
        capabilities: Message = EDITS_FILES,
        module: str = "main.pietto",
    ) -> None:
        super().__init__()
        self.path = root / module
        self.uri, self.version, self.asked = self.path.as_uri(), 1, 10
        self.text = self.path.read_text(encoding="utf-8")
        message = init(root)
        message["params"]["capabilities"] = capabilities
        self.send(message, notify("initialized"), opened(self.uri, self.text))

    def edit(self, text: str) -> None:
        self.text, self.version = text, self.version + 1
        self.send(changed(self.uri, text, self.version))

    def ask(self, method: str, **params: object) -> Message:
        self.asked += 1
        request = notify(method, textDocument={"uri": self.uri}, **params)
        self.send({"id": self.asked, **request})
        while not any(m.get("id") == self.asked for m in self.received):
            message = self.receive()
            assert message is not None
            if message.get("method") == "client/registerCapability":
                self.register(message)
        return response(self.received, self.asked)

    def register(self, message: Message) -> None:
        """Only a client that takes registrations gets one."""
        raise AssertionError(message)

    def actions(self, line: str, *, to: str | None = None, **context: object) -> Any:
        """The code actions from the start of `line` to the start of `to`."""
        lines = self.text.splitlines()
        span = [{"line": lines.index(at), "character": 0} for at in (line, to or line)]
        return self.ask(
            "textDocument/codeAction",
            range={"start": span[0], "end": span[1]},
            context={"diagnostics": [], **context},
        )["result"]

    def hover(self, line: str, character: int) -> Any:
        position = {"line": self.text.splitlines().index(line), "character": character}
        result = self.ask("textDocument/hover", position=position)["result"]
        return result and result["contents"]["value"]


def test_hover_names_durations_and_instants(tmp_path: Path) -> None:
    """In a query that reads them: the types, a field, a let, a call and an output."""
    instants.project(
        tmp_path,
        "postgres",
        "    from rows\n    let idle = bt - at\n    where idle > minutes(5)\n    select:\n"
        '        next = at + idle\n        shown = local(at, "UTC")\n',
    )
    client = ContractSession(tmp_path)
    shown = {
        ("    at: Instant", "at"): "field at: Instant",
        ("    at: Instant", "Instant"): "builtin Instant",
        ("    let idle = bt - at", "idle"): "let idle: Duration | None",
        ("    where idle > minutes(5)", "minutes"): "minutes(n: Int) -> Duration\n",
        ("        next = at + idle", "next"): (
            "output next: Instant | None\nreads: rows.at, rows.bt"
        ),
        ('        shown = local(at, "UTC")', "local"): (
            "local(x: Instant, zone: Text) -> Timestamp\n"
        ),
        ("query result:", "result"): (
            "query result\n  next: Instant | None\n  shown: Timestamp"
        ),
    }
    for (line, word), text in shown.items():
        value = client.hover(line, line.index(word))
        assert value is not None and value.startswith(text), (line, word, value)


def apply_edit(edit: Message, root: Path) -> bytes:
    """Apply a one-file `WorkspaceEdit` as an editor does; the file's new bytes."""
    path = root / "contract.json"
    if "documentChanges" in edit:
        create, change = edit["documentChanges"]
        assert create == {"kind": "create", "uri": path.as_uri()}
        assert change["textDocument"] == {"uri": path.as_uri(), "version": None}
        assert not path.exists()
        edits, old = change["edits"], ""
    else:
        assert list(edit) == ["changes"] and list(edit["changes"]) == [path.as_uri()]
        edits, old = edit["changes"][path.as_uri()], path.read_text(encoding="utf-8")
    [one] = edits
    lines = old.split("\n")
    end = {"line": len(lines) - 1, "character": len(lines[-1])}
    assert one["range"] == {"start": {"line": 0, "character": 0}, "end": end}
    path.write_bytes(one["newText"].encode("utf-8"))
    return path.read_bytes()


def source_line(name: str, dialect: str) -> str:
    connector = contract.CONNECTORS[dialect].format(name)
    return f"source {name}: {name.capitalize()} = {connector}"


def test_an_editor_names_a_column_without_a_type_so(tmp_path: Path) -> None:
    root = contract_root(tmp_path, "sqlite")

    def untyped(document: dict[str, Any]) -> None:
        columns = contract.relation(document, "main", "region")["columns"]
        next(c for c in columns if c["name"] == "r_comment")["type"] = ""

    contract.write_snapshot(root, "sqlite", untyped)
    client = ContractSession(root)
    shown = client.hover(source_line("region", "sqlite"), 7)
    assert "\n  r_comment: no declared type, not null\n" in shown
    assert client.finish() == 0


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_an_editor_drafts_each_contract_entry_and_shows_the_snapshots_columns(
    tmp_path: Path, dialect: str
) -> None:
    root = contract_root(tmp_path, dialect)
    region, nation = (source_line(name, dialect) for name in ("region", "nation"))
    client = ContractSession(root)
    # Hover on the declaration and on a use show the fields of the shape and the relation the
    # connector names.
    declared = client.hover(region, 7)
    assert client.hover("    from region", 9) == declared
    assert client.hover(region, 2) is None
    fields = ["source region", "  r_regionkey: Int", "  r_name: Text"]
    assert declared.splitlines()[:3] == fields
    lines = declared.splitlines()
    lines = lines[next(i for i, at in enumerate(lines) if at.startswith("table ")) :]
    assert lines[0].endswith(".region in catalog.json")
    columns = contract.relation(
        contract.snapshot(dialect),
        {"postgres": "public", "mysql": "tpch"}.get(dialect, "main"),
        "region",
    )["columns"]
    assert lines[1:] == [
        *(
            f"  {item['name']}: {item['type']}, not null"
            for item in sorted(columns, key=lambda item: item["ordinal"])
        ),
        "  primary key (r_regionkey)",
    ]
    assert client.hover("    r_name: Text", 13) == "builtin Text"

    # The first entry creates the file; the second one joins it. The file is the one that the
    # command writes for both, and `contract check` passes it after each.
    [action] = client.actions(region)
    assert (action["title"], action["kind"]) == (
        "Draft the contract entry from catalog.json",
        "quickfix",
    )
    apply_edit(action["edit"], root)
    assert contract.check(root, root / "catalog.json").code == 0
    assert client.actions(region) == []
    [action] = client.actions(nation)
    written = apply_edit(action["edit"], root)
    assert contract.check(root, root / "catalog.json").code == 0
    assert client.actions(nation) == []
    assert client.finish() == 0

    (root / "contract.json").unlink()
    run = contract.draft(root, dialect, "--from", root / "catalog.json", "--write")
    assert run.code == 0 and (root / "contract.json").read_bytes() == written


def drafted_contract(tmp_path: Path) -> tuple[Path, Message]:
    root = contract_root(tmp_path, "postgres")
    run = contract.draft(root, "postgres", "--from", root / "catalog.json", "--write")
    return root, run.json["contract"]


def test_an_editor_does_not_replace_a_table_with_a_namesake(tmp_path: Path) -> None:
    root, document = drafted_contract(tmp_path)

    def moved(snapshot: Message) -> None:
        contract.relation(snapshot, "public", "region")["namespace"] = "archive"

    contract.write_snapshot(root, "postgres", moved)
    client = ContractSession(root)
    line = source_line("region", "postgres")
    assert "table archive.region in catalog.json" in client.hover(line, 7)
    assert client.actions(line) == []
    document["sources"].pop(0)
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    [action] = client.actions(line)
    [_, fresh] = json.loads(apply_edit(action["edit"], root))["sources"]
    assert fresh["relation"] == {"namespace": "archive", "name": "region"}
    assert client.finish() == 0


def test_an_editor_keeps_a_mysql_entry_after_a_case_only_edit(tmp_path: Path) -> None:
    root = contract_root(tmp_path, "mysql")
    run = contract.draft(root, "mysql", "--from", root / "catalog.json", "--write")
    assert run.code == 0, run.text

    def moved(snapshot: Message) -> None:
        table = contract.relation(snapshot, "tpch", "region")
        table.update(namespace="TPCH", name="Region")
        snapshot["relations"].append({**table, "namespace": "archive"})

    contract.write_snapshot(root, "mysql", moved)
    client = ContractSession(root)
    original = source_line("region", "mysql")
    line = original.replace("tpch.region", "TPCH.Region")
    client.edit(client.text.replace(original, line))
    assert "table TPCH.Region in catalog.json" in client.hover(line, 7)
    assert client.actions(line) == []

    chosen = line.replace("TPCH.Region", "archive.Region")
    client.edit(client.text.replace(line, chosen))
    [action] = client.actions(chosen)
    [fresh, _] = json.loads(apply_edit(action["edit"], root))["sources"]
    assert fresh["relation"] == {"namespace": "archive", "name": "Region"}
    assert client.finish() == 0


def test_an_editor_resolves_a_dotted_schema_only_with_evidence(tmp_path: Path) -> None:
    root = contract_root(tmp_path, "postgres")
    original = source_line("region", "postgres")
    line = original.replace('"region"', '"a.b.region"')
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8").replace(original, line), encoding="utf-8"
    )
    path = root / "catalog.json"
    snapshot = contract.snapshot("postgres")
    table = contract.relation(snapshot, "public", "region")
    table["namespace"] = "a.b"
    snapshot["relations"] = [table, {**table, "namespace": "a", "name": "b.region"}]
    path.write_text(json.dumps(snapshot), encoding="utf-8")
    client = ContractSession(root)
    assert "in catalog.json" not in client.hover(line, 7)
    assert client.actions(line) == []

    rival = snapshot["relations"].pop()
    path.write_text(json.dumps(snapshot), encoding="utf-8")
    assert "table a.b.region in catalog.json" in client.hover(line, 7)
    [action] = client.actions(line)
    [entry] = json.loads(apply_edit(action["edit"], root))["sources"]
    assert entry["relation"] == {"namespace": "a.b", "name": "region"}

    snapshot["relations"].append(rival)
    path.write_text(json.dumps(snapshot), encoding="utf-8")
    client.edit(client.text.replace("r_comment: Text\n", "r_comment: Text | None\n", 1))
    [update] = client.actions(line)
    [new] = json.loads(apply_edit(update["edit"], root))["sources"]
    assert new["relation"] == entry["relation"]
    assert new["fields"][2]["representation"]["nullable"]
    assert client.finish() == 0


def test_an_editor_updates_an_entry_that_the_shape_or_the_snapshot_outgrew(
    tmp_path: Path,
) -> None:
    root, both = drafted_contract(tmp_path)
    region, nation = (source_line(name, "postgres") for name in ("region", "nation"))
    main = root / "main.pietto"
    full = main.read_text(encoding="utf-8")
    # A contract of a shape without `r_name`, whose field then joins it in an unsaved buffer: the
    # entry's ordinals no longer fit, so the whole contract reads only without that entry.
    main.write_text(
        full.replace("    r_name: Text\n", "").replace("        r_name\n", ""),
        encoding="utf-8",
    )
    contract_file = root / "contract.json"
    contract_file.unlink()
    snapshot = root / "catalog.json"
    assert contract.draft(root, "postgres", "--from", snapshot, "--write").code == 0
    client = ContractSession(root)
    assert client.actions(region) == []
    client.edit(full)
    assert client.actions(nation) == []
    [action] = client.actions(region)
    assert action["title"] == "Update the contract entry"
    assert json.loads(apply_edit(action["edit"], root)) == both
    main.write_text(full, encoding="utf-8")
    assert contract.check(root, snapshot).code == 0

    # The snapshot moves under the contract.
    def drift(document: Message) -> None:
        columns = contract.relation(document, "public", "nation")["columns"]
        columns[2].update(type="integer", type_oid=23, type_name="int4")

    contract.write_snapshot(root, "postgres", drift)
    assert contract.check(root, snapshot).code == 1
    assert client.actions(region) == []
    [action] = client.actions(nation)
    assert action["title"] == "Update the contract entry"
    apply_edit(action["edit"], root)
    assert contract.check(root, snapshot).code == 0
    assert client.finish() == 0


def test_an_editor_drafts_the_contract_entry_of_a_dependencys_source(
    tmp_path: Path,
) -> None:
    # A package root's contract covers the sources of every package: the entry names the
    # dependency's module, and a use in the root module shows the same columns.
    root = tmp_path / "shop"
    package_root(root)
    with (root / "pietto.toml").open("a", encoding="utf-8") as config:
        config.write(contract_config("postgres").removeprefix(public.PROJECT_CONFIG))

    def users(document: Message) -> None:
        edge = contract.relation(document, "extra", "edge")
        columns = {item["name"]: item for item in edge["columns"]}
        named = {"id": "u", "email": "t", "deleted_at": "ts6"}
        edge.update(
            namespace="public",
            name="users",
            constraints=[],
            unique_indexes=[],
            columns=[
                {**columns[old], "ordinal": ordinal, "name": new}
                for ordinal, (new, old) in enumerate(named.items(), 1)
            ],
        )

    contract.write_snapshot(root, "postgres", users)
    module = "deps/model/model.pietto"
    source = 'source users: User = postgres.table("public.users")'
    client = ContractSession(root, module=module)
    [action] = client.actions(source)
    # The snapshot does not prove `id` not null, which the shape says.
    assert action["title"] == (
        "Draft the contract entry from catalog.json; contract check then finds "
        "source_null_unproven"
    )
    shown = client.hover(source, 7)
    assert shown.splitlines() == [
        "source users",
        "  id: UUID",
        "  email: Text | None",
        "  deleted_at: Timestamp | None",
        "table public.users in catalog.json",
        "  id: uuid, nullable",
        "  email: text, not null",
        "  deleted_at: timestamp(6) without time zone, nullable",
    ]
    [entry] = json.loads(apply_edit(action["edit"], root))["sources"]
    assert entry["selector"] == {"module": module, "kind": "source", "name": "users"}
    assert client.finish() == 0
    run = contract.check(root, root / "catalog.json", "--format", "json")
    assert contract.details(run.json["findings"]) == [
        ("source_null_unproven", "users", "id")
    ]
    client = ContractSession(root)
    assert client.hover("    from users", 9) == shown
    assert client.finish() == 0


def test_an_editor_names_what_no_contract_entry_can_repair(tmp_path: Path) -> None:
    root = contract_root(tmp_path, "postgres")
    region = source_line("region", "postgres")

    def drift(document: Message) -> None:
        relation = contract.relation(document, "public", "region")
        relation["columns"][1].update(
            collation="folded", collation_namespace="app", collation_names=[]
        )
        relation["constraints"] = []

    contract.write_snapshot(root, "postgres", drift)
    client = ContractSession(root)
    [action] = client.actions(region)
    assert action["title"] == (
        "Draft the contract entry from catalog.json; contract check then finds "
        "source_collation_mismatch, source_key_unproven"
    )
    apply_edit(action["edit"], root)
    run = contract.check(root, root / "catalog.json", "--format", "json")
    assert contract.details(run.json["findings"]) == [
        ("source_collation_mismatch", "region", "r_name"),
        ("source_key_unproven", "region", None),
    ]
    # The findings are the ones a new draft has, so none is offered.
    assert client.actions(region) == []
    assert client.finish() == 0


@pytest.mark.parametrize("missing", ["relation", "namespace", "name", "retired"])
def test_an_editor_does_not_move_a_field_after_an_incomplete_mapping(
    tmp_path: Path, missing: str
) -> None:
    root, document = drafted_contract(tmp_path)
    region = document["sources"][0]
    region["fields"][1]["column"] = "r_comment"
    if missing == "retired":
        main = root / "main.pietto"
        text = main.read_text(encoding="utf-8").replace("    r_comment: Text\n", "")
        main.write_text(text, encoding="utf-8")
    elif missing == "relation":
        del region["relation"]
    else:
        del region["relation"][missing]
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    client = ContractSession(root)
    assert client.actions(source_line("region", "postgres")) == []
    assert client.finish() == 0


@pytest.mark.parametrize(
    ("dialect", "part", "invalid", "valid"),
    [
        ("postgres", "namespace", "public\0", "public"),
        ("mysql", "name", "old.table", "old"),
        *(
            ("mysql", part, "old" + suffix, valid)
            for part, valid in (("name", "old\ttable"), ("namespace", "old\xa0"))
            for suffix in "\t\n\v\f\r "
        ),
        ("sqlite", "name", "SQLITE_old", "old"),
        ("duckdb", "namespace", "main", "arrow"),
    ],
)
@pytest.mark.parametrize("column", ["gone", "r_comment"])
def test_an_editor_needs_a_valid_old_table_to_move_a_field(
    tmp_path: Path, dialect: str, part: str, invalid: str, valid: str, column: str
) -> None:
    root = contract_root(tmp_path, dialect)
    snapshot = root / "catalog.json"
    document = contract.draft(root, dialect, "--from", snapshot, "--write").json[
        "contract"
    ]
    region = document["sources"][0]
    region["fields"][1]["column"] = column
    region["relation"]["name"] = "old"
    region["relation"][part] = invalid
    path = root / "contract.json"
    path.write_text(json.dumps(document), encoding="utf-8")
    line = source_line("region", dialect)
    client = ContractSession(root)
    assert client.actions(line) == []
    region["relation"][part] = valid
    path.write_text(json.dumps(document), encoding="utf-8")
    [action] = client.actions(line)
    apply_edit(action["edit"], root)
    assert client.finish() == 0
    assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize("dialect", ["duckdb", "sqlite"])
def test_an_editor_can_repair_a_duplicate_mapping_on_a_new_table(
    tmp_path: Path, dialect: str
) -> None:
    root = contract_root(tmp_path, dialect)
    snapshot = root / "catalog.json"
    run = contract.draft(root, dialect, "--from", snapshot, "--write")
    document = run.json["contract"]
    region = document["sources"][0]
    region["fields"][1]["column"] = "r_comment"
    path = root / "contract.json"
    path.write_text(json.dumps(document), encoding="utf-8")
    line = source_line("region", dialect)
    client = ContractSession(root)
    assert client.actions(line) == []
    region["relation"]["name"] = "old_region"
    path.write_text(json.dumps(document), encoding="utf-8")
    [action] = client.actions(line)
    assert action["title"] == "Update the contract entry"
    [entry, _] = json.loads(apply_edit(action["edit"], root))["sources"]
    assert [f["column"] for f in entry["fields"]] == [
        "r_regionkey",
        "r_name",
        "r_comment",
    ]
    assert client.finish() == 0
    assert contract.check(root, snapshot).code == 0


def test_an_editor_never_undoes_a_column_that_an_entry_chose(tmp_path: Path) -> None:
    root, document = drafted_contract(tmp_path)
    contract_file = root / "contract.json"
    region = source_line("region", "postgres")
    _, name, comment = document["sources"][0]["fields"]
    name["column"], comment["column"] = "r_comment", "r_name"
    contract_file.write_text(json.dumps(document), encoding="utf-8")
    snapshot = root / "catalog.json"
    assert contract.check(root, snapshot).code == 0

    def drift(document: Message) -> None:
        columns = contract.relation(document, "public", "region")["columns"]
        columns[0].update(type="integer", type_oid=23, type_name="int4")

    contract.write_snapshot(root, "postgres", drift)
    assert contract.check(root, snapshot).code == 1
    client = ContractSession(root)
    [action] = client.actions(region)
    assert action["title"] == "Update the contract entry"
    [updated, _] = json.loads(apply_edit(action["edit"], root))["sources"]
    assert [f["column"] for f in updated["fields"]] == [
        *("r_regionkey", "r_comment", "r_name"),
    ]
    assert contract.check(root, snapshot).code == 0
    assert client.finish() == 0


@pytest.mark.parametrize(
    ("columns", "more"),
    [
        # One column for two fields, and two columns for one field. Each entry is of a contract
        # that does not read, and the editor does not say which of the two is meant.
        (("r_comment", "r_comment"), None),
        (("r_name", "r_comment"), "r_comment"),
    ],
)
def test_an_editor_settles_no_entry_that_contradicts_itself(
    tmp_path: Path, columns: tuple[str, str], more: str | None
) -> None:
    root, document = drafted_contract(tmp_path)
    [region, _] = document["sources"]
    for field, column in zip(region["fields"][1:], columns):
        field["column"] = column
    if more:
        key, name, _ = region["fields"]
        document["sources"].append(
            {**region, "fields": [key, {**name, "column": more}]}
        )
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    assert contract.check(root, root / "catalog.json").code == 2
    client = ContractSession(root)
    assert client.actions(source_line("region", "postgres")) == []
    assert client.finish() == 0


@pytest.mark.parametrize(
    ("fields", "columns", "left"),
    [
        # `field` was the first of two such columns, and the other one is left.
        (("field", "r_comment"), ("数学", "r_comment"), ("语文", "r_comment")),
        # A column with the field's own name in place of the one that was chosen.
        (("r_name", "r_comment"), ("Name", "r_comment"), ("r_name", "r_comment")),
    ],
)
def test_an_editor_moves_no_field_to_another_column(
    tmp_path: Path, fields: tuple[str, str], columns: tuple[str, str], left: tuple
) -> None:
    root, document = drafted_contract(tmp_path)
    region = source_line("region", "postgres")
    main = root / "main.pietto"
    text = main.read_text(encoding="utf-8")
    for old, new in zip(("r_name", "r_comment"), fields):
        text = text.replace(old, new)
    main.write_text(text, encoding="utf-8")
    entry = document["sources"][0]["fields"]
    for field, name, column in zip(entry[1:], fields, columns):
        field.update(name=name, column=column)
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")

    def drift(document: Message) -> None:
        relation = contract.relation(document, "public", "region")
        key, column, _ = relation["columns"]
        texts = [
            {**column, "ordinal": n, "name": name} for n, name in enumerate(left, 2)
        ]
        relation["columns"] = [key, *texts]

    contract.write_snapshot(root, "postgres", drift)
    run = contract.check(root, root / "catalog.json")
    assert (run.code, f"has no column {columns[0]}" in run.text) == (1, True)
    client = ContractSession(root)
    assert client.actions(region) == []
    assert client.finish() == 0


@pytest.mark.parametrize(
    ("config", "shown"),
    [
        (public.PROJECT_CONFIG, False),
        (contract_config("postgres").replace('snapshot = "catalog.json"\n', ""), False),
        (contract_config("postgres").replace("catalog", "absent"), False),
        (contract_config("mysql"), False),
        (contract_config("postgres", "linked/contract.json"), True),
        (contract_config("postgres", "main.pietto/contract.json"), True),
    ],
    ids=["none", "no-snapshot", "absent", "another-family", "linked", "in-a-file"],
)
def test_an_editor_offers_no_contract_entry_without_its_files(
    tmp_path: Path, config: str, shown: bool
) -> None:
    root = contract_root(tmp_path, "postgres")
    (tmp_path / "outside").mkdir()
    (root / "linked").symlink_to(tmp_path / "outside")
    (root / "pietto.toml").write_text(config, encoding="utf-8")
    client = ContractSession(root)
    region = source_line("region", "postgres")
    assert client.actions(region) == []
    # The snapshot alone shows its columns; without it the hovers are the ones of a project
    # without `[contract]`.
    used, declared = client.hover("    from region", 9), client.hover(region, 7)
    assert used == declared and used.startswith("source region\n  r_regionkey: Int\n")
    assert ("public.region in catalog.json" in used) == shown
    assert client.finish() == 0


def test_an_editor_offers_a_contract_entry_only_where_it_applies(
    tmp_path: Path,
) -> None:
    root = contract_root(tmp_path, "postgres")
    region, nation = (source_line(name, "postgres") for name in ("region", "nation"))
    client = ContractSession(root)
    assert len(client.actions(region, only=["quickfix"])) == 1
    assert client.actions(region, only=["source.organizeImports"]) == []
    assert client.actions("shape Region:") == []
    assert client.actions(region, to=nation) == []  # two sources
    for range_ in ({}, {"start": {"line": 0, "character": 0}}):
        refused = client.ask("textDocument/codeAction", range=range_)
        assert refused["error"]["code"] == -32602
    # A module with an error has no facts.
    client.edit(client.text.replace("        r_name\n", "        nope\n"))
    assert client.actions(region) == []
    client.edit(client.text.replace("        nope\n", "        r_name\n"))
    # The open buffer of the contract is what the edit replaces, also where it does not read.
    path = root / "contract.json"
    client.send(opened(path.as_uri(), "{}"))
    assert client.actions(region) == []
    client.send(closed(path.as_uri()))
    [action] = client.actions(region)
    apply_edit(action["edit"], root)
    text = path.read_text(encoding="utf-8")
    # A buffer that the server does not know to the letter gets no edit: after a refused change,
    # and with an unpaired surrogate, which only the second of these names has.
    client.send(opened(path.as_uri(), text))
    assert len(client.actions(nation)) == 1
    client.send(changed(path.as_uri(), "", 2, ranged=True))
    assert client.actions(nation) == []
    client.send(closed(path.as_uri()))
    document = json.loads(text)
    for name, offered in (("gone", 1), ("gone\ud800", 0)):
        document["sources"][1:] = [{"selector": {"name": name}}]
        buffer = json.dumps(document, ensure_ascii=False)
        client.send(opened(path.as_uri(), buffer))
        assert len(client.actions(nation)) == offered
        client.send(closed(path.as_uri()))
    client.send(opened(path.as_uri(), text + "\n\n"))
    [action] = client.actions(nation)
    [edit] = action["edit"]["changes"][path.as_uri()]
    assert edit["range"]["end"] == {"line": text.count("\n") + 2, "character": 0}
    client.send(closed(path.as_uri()))
    # A member outside the entries that does not read leaves nothing to keep.
    path.write_text(text.replace('"environment"', '"enviroment"'), encoding="utf-8")
    assert client.actions(nation) == []
    # The contract and the snapshot are no Pietto source.
    for name in ("contract.json", "catalog.json"):
        uri = (root / name).as_uri()
        client.send(opened(uri, (root / name).read_text(encoding="utf-8")))
        assert client.actions(nation) == []
        assert publishes(client.received, uri) == []
    assert client.finish() == 0


@pytest.mark.parametrize("missing", ["textDocument", "workspace"])
def test_a_client_gets_only_the_contract_edits_it_can_apply(
    tmp_path: Path, missing: str
) -> None:
    root = contract_root(tmp_path, "postgres")
    capabilities = {k: v for k, v in EDITS_FILES.items() if k != missing}
    client = ContractSession(root, capabilities)
    region, nation = (source_line(name, "postgres") for name in ("region", "nation"))
    assert client.actions(region) == []
    # Nor does the text of a new document that the client has open and did not save.
    uri = (root / "contract.json").as_uri()
    client.send(opened(uri, ""))
    actions = client.actions(region)
    assert [list(action["edit"]) for action in actions] == (
        [["changes"]] if missing == "workspace" else []
    )
    client.send(closed(uri))
    full = ContractSession(root)
    [action] = full.actions(region)
    apply_edit(action["edit"], root)
    assert full.finish() == 0
    # An edit of a file that exists needs no file operation.
    assert len(client.actions(nation)) == (missing == "workspace")
    assert client.finish() == 0


LINEAGE = {
    "a_model.pietto": """shape Order:
    id: Int
    amount: Decimal
    state: Text

shape Flag:
    order_id: Int

source orders: Order = postgres.table("orders")
source returns: Order = postgres.table("returns")
source flags: Flag = postgres.table("flags")

export (source orders, source returns, source flags)
""",
    "b_clean.pietto": """from "a_model.pietto" import (source orders, source returns)

export (table clean, table paid)

table clean:
    from orders
    let twice = amount * 2
    where amount > 0
    select:
        id
        net = amount
        gross = twice + amount
        kind = "sale"

table paid:
    from returns
    where state == "paid"
    select id
""",
    "c_report.pietto": """from "a_model.pietto" import (source orders, source flags)
from "b_clean.pietto" import (table clean, table paid)

query totals:
    let big:
        from clean
        where gross > 10
        select id, sized = gross
    from big
    where id in paid
    group by id
    select:
        id
        total = sum(sized)

query late:
    from orders
    where state == "late" and id in flags
    select state

query shipped:
    from clean
    select id
""",
}


def spot(text: str, line: str, word: str) -> Message:
    """The start of ``word`` in the one line of ``text`` that holds ``line``."""

    ((number, found),) = [
        (number, item) for number, item in enumerate(text.splitlines()) if line in item
    ]
    return {
        "line": number,
        "character": len(found[: found.index(word)].encode("utf-16-le")) // 2,
    }


def answers(roots: list[Path], sent: list[Message], asked: list[Message]) -> list[Any]:
    """The result, or the error, of each request of ``asked`` in one session."""

    client = ProcessClient()
    client.send(init(*roots), notify("initialized"), *sent)
    client.send(*(item | {"id": number} for number, item in enumerate(asked, 1)))
    while sum("id" in item for item in client.received) <= len(asked):
        assert client.receive() is not None
    assert client.finish() == 0
    replies = [response(client.received, number) for number in range(1, len(asked) + 1)]
    return [item["result"] if "result" in item else item["error"] for item in replies]


def hover(uri: str, position: Message) -> Message:
    return notify("textDocument/hover", textDocument={"uri": uri}, position=position)


def references(uri: str, position: Message, **context: object) -> Message:
    return notify(
        "textDocument/references",
        textDocument={"uri": uri},
        position=position,
        context=context or {"includeDeclaration": False},
    )


def uses(base: Path, field: str, *arguments: str) -> list[Message]:
    """The places that ``explain --lineage --uses`` lists, each once, as LSP locations."""

    found = cli_json(
        "explain", "--lineage", *arguments, "--format", "json", "--uses", field
    )
    places: dict[str, Message] = {}
    for reader in found["readers"]:
        at = reader["location"]
        place = {
            "uri": (base / at["path"] if reader["module"] else base).as_uri(),
            "range": {
                "start": {"line": at["line"] - 1, "character": at["column"] - 1},
                "end": {"line": at["end_line"] - 1, "character": at["end_column"] - 1},
            },
        }
        places[json.dumps(place)] = place
    return list(places.values())


def lineage_project(root: Path) -> None:
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    for name, text in LINEAGE.items():
        (root / name).write_text(text, encoding="utf-8")


JOINED_HEAD = (
    "shape Order:\n"
    "    id: Int\n"
    "    item: Int\n"
    "    order_key = unique(id)\n\n"
    "shape Item:\n"
    "    id: Int\n"
    "    kind: Text\n"
    "    item_key = unique(id)\n\n"
    'source orders: Order = postgres.table("orders")\n\n'
    'source items: Item = postgres.table("items")\n\n'
)


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize(
    "join,missing",
    (("inner", ""), ("left", "i"), ("right", "orders"), ("full", "i, orders")),
)
def test_a_joined_group_key_shows_that_it_can_be_none(
    tmp_path: Path, mode: str, join: str, missing: str
) -> None:
    text = JOINED_HEAD + (
        "query kinds:\n"
        "    from orders\n"
        "    let i = items\n"
        f"    {join} join i on i.id == orders.item\n"
        "    let sort = i.kind\n"
        "    group by sort, orders.id\n"
        "    select:\n"
        "        sort\n"
        "        orders.id\n"
        "        n = count()\n"
        "query one_kind:\n"
        "    from orders\n"
        "    let i = items\n"
        f"    {join} join i on i.id == orders.item\n"
        "    group by i.kind\n"
        "    select:\n"
        "        what = i.kind\n"
        "        n = count()\n"
    )
    if mode == "project":
        (tmp_path / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n',
            encoding="utf-8",
        )
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    places = [
        ("group by sort", "sort"),
        ("group by sort", "id"),
        ("        orders.id", "id"),
        ("group by i.kind", "kind"),
        ("what = i.kind", "kind"),
    ]
    found = answers(
        [tmp_path] if mode == "project" else [],
        [] if mode == "project" else [opened(path.as_uri(), text)],
        [hover(path.as_uri(), spot(text, line, word)) for line, word in places],
    )
    kind = "Text | None" if "i" in missing.split(", ") else "Text"
    key = "Int | None" if "orders" in missing else "Int"
    assert [item["contents"]["value"].partition("\n")[0] for item in found] == [
        f"let sort: {kind}",
        f"field id: {key}",
        f"field id: {key}",
        f"field kind: {kind}",
        f"field kind: {kind}",
    ]


def test_a_group_key_of_unknown_type_shows_its_name_alone(tmp_path: Path) -> None:
    text = (
        'source raw = postgres.table("raw")\n\n'
        "table kinds:\n"
        "    from raw\n"
        "    let sort = kind\n"
        "    group by sort, raw.place\n"
        "    select:\n"
        "        sort\n"
        "        raw.place\n"
        "        n = count()\n\n"
        "query sizes:\n"
        "    from kinds\n"
        "    group by place, n\n"
        "    select:\n"
        "        place\n"
        "        size = n\n"
        "        m = count()\n"
    )
    uri = (tmp_path / "main.pietto").as_uri()
    places = [
        ("group by sort", "sort"),
        ("group by sort", "place"),
        ("group by place", "place"),
        ("group by place", "n"),
    ]
    found = answers(
        [],
        [opened(uri, text)],
        [hover(uri, spot(text, line, word)) for line, word in places],
    )
    assert [item["contents"]["value"].partition("\n")[0] for item in found] == [
        "let sort",
        "field place",
        "field place",
        "field n: Int",
    ]


def test_a_project_shows_the_source_fields_of_outputs_and_their_readers(
    tmp_path: Path,
) -> None:
    lineage_project(tmp_path)

    def at(module: str, line: str, word: str) -> tuple[str, Message]:
        return (tmp_path / module).as_uri(), spot(LINEAGE[module], line, word)

    model, clean, report = LINEAGE
    orders = "a_model.pietto/orders"
    hovers = [
        (at(clean, "net =", "net"), f"output net: Decimal\nreads: {orders}.amount"),
        (
            at(clean, "gross =", "gross"),
            f"output gross: Decimal\nreads: {orders}.amount",
        ),
        (
            at(clean, "    select id", "id"),
            "field id: Int\nreads: a_model.pietto/returns.id",
        ),
        (
            at(report, "total =", "total"),
            f"output total: Decimal\nreads: {orders}.amount",
        ),
        # A `let` relation's output is none of the query's.
        (at(report, "sized =", "sized"), "output sized: Decimal"),
        (at(clean, "net =", "amount"), "field amount: Decimal"),
        (at(clean, "kind =", "kind"), "output kind: Text"),
    ]
    named = [
        (at(clean, "net =", "amount"), ["orders.amount"]),
        (at(clean, "let twice", "amount"), ["orders.amount"]),
        (at(clean, "where state", "state"), ["returns.state"]),
        # `id in flags` reads the one field of `flags`; `id` in it reads its own.
        (at(report, "in flags", "flags"), ["flags.order_id"]),
        (at(report, "in flags", "id in"), ["orders.id"]),
        # A shape's field is that field of each source of the shape.
        (at(model, "    state", "state"), ["orders.state", "returns.state"]),
        (at(model, "    amount", "Decimal"), ["orders.amount", "returns.amount"]),
        # A read of an upstream output, an output's name and a keyword name no source field.
        (at(report, "total =", "sized"), []),
        (at(clean, "net =", "net"), []),
        (at(clean, "    from orders", "from"), []),
    ]
    found = answers(
        [tmp_path],
        [],
        [hover(*place) for place, _ in hovers]
        + [references(*place) for place, _ in named]
        + [references(*at(model, "    state", "state"), includeDeclaration=True)],
    )
    shown = [item and item["contents"]["value"] for item in found[: len(hovers)]]
    assert shown == [value for _, value in hovers]
    project = ("--project", str(tmp_path))

    def order(place: Message) -> tuple[str, int, int]:
        start = place["range"]["start"]
        return place["uri"], start["line"], start["character"]

    expected = [
        sorted(
            (at for field in fields for at in uses(tmp_path, field, *project)),
            key=order,
        )
        for _, fields in named
    ]
    assert found[len(hovers) : -1] == expected
    assert [len(places) for places in expected] == [7, 7, 2, 1, 6, 4, 7, 0, 0, 0]
    declaration = {
        "uri": (tmp_path / model).as_uri(),
        "range": {
            "start": {"line": 3, "character": 4},
            "end": {"line": 3, "character": 15},
        },
    }
    assert found[-1] == [declaration, *expected[5]]


def test_the_reads_of_an_imported_model_stand_in_its_module(tmp_path: Path) -> None:
    model = """shape Order:
    id: Int
    buyer_id: Int
    total: Int
    order_key = unique(id)

shape Buyer:
    id: Int
    region: Text
    buyer_key = unique(id)

source orders: Order = postgres.table("orders")

source buyers: Buyer = postgres.table("buyers")

model orders:
    buyer = buyers on buyer.id == buyer_id
    amount = sum(total)
    big = total > 100

query sums:
    from orders
    select orders.amount

export (model orders, source orders)
"""
    # The first reader is a module before the model's, and shorter than the model's text.
    reader = """from "model.pietto" import model orders

query flags:
    from orders
    select big = orders.big, raw = orders.total, region = orders.buyer.region
"""
    texts = {
        "pietto.toml": 'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n',
        "a_reader.pietto": reader,
        "model.pietto": model,
        "z_reader.pietto": reader.replace("query flags", "query again"),
    }
    for name, text in texts.items():
        (tmp_path / name).write_text(text)
    uri = (tmp_path / "model.pietto").as_uri()
    project = ("--project", str(tmp_path), "--module", "model.pietto")
    fields = {
        "    total": ["orders.total"],
        "    buyer_id: Int": ["orders.buyer_id"],
        "    region": ["buyers.region"],
        "    buyer_key": [],
    }
    found = answers(
        [tmp_path],
        [],
        [
            references(uri, spot(model, line, line.strip().split(":")[0]))
            for line in fields
        ],
    )
    expected = []
    for names in fields.values():
        places = [place for name in names for place in uses(tmp_path, name, *project)]
        places.sort(key=lambda at: (at["uri"], *at["range"]["start"].values()))
        expected.append(places)
    assert found == expected
    assert [[Path(place["uri"]).name for place in places] for places in expected] == [
        ["a_reader.pietto", "model.pietto", "model.pietto", "z_reader.pietto"],
        ["model.pietto"],
        ["a_reader.pietto", "z_reader.pietto"],
        [],
    ]


def test_a_module_with_an_error_has_no_lineage_and_no_reader_of_it_has(
    tmp_path: Path,
) -> None:
    lineage_project(tmp_path)
    _, clean, report = LINEAGE
    uri, broken = (
        (tmp_path / clean).as_uri(),
        LINEAGE[clean].replace("state ==", "nope =="),
    )
    reader = (tmp_path / report).as_uri()
    state = spot(LINEAGE[report], "    select state", "state")
    found = answers(
        [tmp_path],
        [opened(uri, broken)],
        [
            hover(reader, spot(LINEAGE[report], "total =", "total")),
            hover(reader, state),
            references(reader, state),
            references(uri, spot(LINEAGE[clean], "net =", "amount")),
        ],
    )
    assert found[0] is None
    assert found[1]["contents"]["value"].endswith("reads: a_model.pietto/orders.state")
    assert [item["uri"] for item in found[2]] == [reader, reader]
    assert found[3] == []


@pytest.mark.parametrize("rule", ["amount > 0", "amount + 1"])
def test_a_check_block_leaves_its_project_analysed(tmp_path: Path, rule: str) -> None:
    lineage_project(tmp_path)
    model, clean, report = LINEAGE
    checked = f"{LINEAGE[model]}\ncheck positive:\n    from orders\n    ensure {rule}\n"
    broken = LINEAGE[report].replace("select state", "select nope")
    (tmp_path / model).write_text(checked, encoding="utf-8")
    (tmp_path / report).write_text(broken, encoding="utf-8")
    uris = {name: (tmp_path / name).as_uri() for name in LINEAGE}
    session = ContractSession(tmp_path, {}, clean)
    amount = spot(LINEAGE[clean], "net =", "amount")
    readers = session.ask(
        "textDocument/references",
        position=amount,
        context={"includeDeclaration": True},
    )["result"]
    origin = session.ask("textDocument/definition", position=amount)["result"]
    net = session.hover("        net = amount", 8)
    assert session.finish() == 0
    published = {
        name: [
            (item["code"], item["message"])
            for item in publishes(session.received, uri)[-1]["diagnostics"]
        ]
        for name, uri in uris.items()
        if publishes(session.received, uri)
    }
    invalid = rule == "amount + 1"
    assert net == "output net: Decimal\nreads: a_model.pietto/orders.amount"
    assert {item["uri"] for item in readers} == (
        {uris[clean]} if invalid else {uris[model], uris[clean]}
    )
    assert (origin is None) == invalid
    assert published[clean] == []
    assert published[report] == [("PIE-S2102", "Unknown field: nope")]
    assert [code for code, _ in published.get(model, [])] == ["PIE-S2808"] * invalid


def test_a_single_file_shows_the_source_fields_of_outputs_and_their_readers(
    tmp_path: Path,
) -> None:
    text = """shape Order:
    id: Int
    amount: Int
    note: Text

source orders: Order = postgres.table("orders")

table kept:
    from orders
    where id > 1
    select:
        id
        size = amount + id
        found = "😀" == note

query result:
    from kept
    where size > 1
    select total = sum(size)
"""
    path = tmp_path / "main.pietto"
    path.write_text(text, encoding="utf-8")
    uri = path.as_uri()
    hovers = [
        (spot(text, "        id", "id"), "field id: Int\nreads: orders.id"),
        (
            spot(text, "size =", "size"),
            "output size: Int\nreads: orders.amount, orders.id",
        ),
        (
            spot(text, "total =", "total"),
            "output total: Int\nreads: orders.amount, orders.id",
        ),
        (spot(text, "total =", "size"), "field size: Int"),
    ]
    test = spot(text, "where id > 1", "id")
    named = [
        (spot(text, "size =", "amount"), "orders.amount"),
        (test, "orders.id"),
        (spot(text, "    id: Int", "Int"), "orders.id"),
    ]
    found = answers(
        [],
        [opened(uri, text)],
        [hover(uri, place) for place, _ in hovers]
        + [references(uri, place) for place, _ in named]
        + [
            references(uri, spot(text, "found =", "note")),
            references(uri, test, includeDeclaration=1),
            notify("textDocument/references", textDocument={"uri": uri}, position=test),
        ],
    )
    shown = [item and item["contents"]["value"] for item in found[: len(hovers)]]
    assert shown == [value for _, value in hovers]
    del found[: len(hovers)]
    note, *refused = found[len(named) :]
    assert found[: len(named)] == [uses(path, field, str(path)) for _, field in named]
    # The columns are UTF-16 code units.
    note_end = spot(text, "found =", "note")
    note_end["character"] += 4
    assert note == [
        {
            "uri": uri,
            "range": {
                "start": spot(text, "found =", "note"),
                "end": note_end,
            },
        }
    ]
    assert refused == [{"code": -32602, "message": "Invalid params"}] * 2


# Queries over the models whose text does not read the key of the orders: it tells whether a joined
# order is there, and a plan of several SELECTs finds the orders again by it.
UNREAD = {
    "joined": """    from customer
    let o = orders
    left join o on OrderCustomer(o, customer)
    group by c_mktsegment
    select:
        c_mktsegment
        o.order_count
""",
    "merged": plans.PAIRS["peers"][0],
}


@pytest.mark.parametrize("name", UNREAD)
@pytest.mark.parametrize("project", [False, True])
def test_the_name_of_a_query_over_models_shows_the_rules_of_fields_it_does_not_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], project: bool, name: str
) -> None:
    text = f"{measures.schema('postgres')}{plans.MODELS}query q:\n{UNREAD[name]}"
    measures.write_project(tmp_path, "postgres", {"main.pietto": text})
    path = tmp_path / "main.pietto"
    options = ["--project", str(tmp_path)] if project else [str(path)]
    assert cli.main(["explain", "--lineage", *options]) == 0
    lines = capsys.readouterr().out.splitlines()
    (premises,) = (line.strip() for line in lines if line.startswith("  premises: "))
    assert "orders.o_orderkey.not_null (read)" in premises
    (shown,) = answers(
        [tmp_path] if project else [],
        [] if project else [opened(path.as_uri(), text)],
        [hover(path.as_uri(), spot(text, "query q:", "q:"))],
    )
    assert shown["contents"]["value"].splitlines()[-1] == premises


@pytest.mark.parametrize("project", [False, True])
def test_the_name_of_a_table_or_query_shows_the_rules_it_relies_on(
    tmp_path: Path, project: bool
) -> None:
    """What `explain --lineage` prints as the relation's premises, but for the empty list."""
    path, options, sent = tmp_path / "main.pietto", [], []
    if project:
        checks.relied(tmp_path, "postgres")
        text = path.read_text(encoding="utf-8")
        text = text.replace("query plain:", "query plain(low: Int):").replace(
            "    select id, amount\n", "    where id > low\n    select id, amount\n"
        )
        path.write_text(text, encoding="utf-8")
        options, place = ["--project", str(tmp_path)], "data.pietto/"
    else:
        text = checks.relied_file('postgres.table("{}")')
        path.write_text(text, encoding="utf-8")
        options, place = [str(path)], ""
        sent = [opened(path.as_uri(), text)]
    printed = io.StringIO()
    with contextlib.redirect_stdout(printed):
        assert cli.main(["explain", "--lineage", *options]) == 0
    premises = [
        line.strip()
        for line in printed.getvalue().splitlines()
        if line.startswith("  premises: ")
    ]
    headers = [
        line for line in text.splitlines() if line.startswith(("query ", "table "))
    ]
    uri = path.as_uri()
    shown = answers(
        [tmp_path] if project else [],
        sent,
        [hover(uri, spot(text, line, line.split()[1][:3])) for line in headers],
    )
    named = [line.partition("(")[0].rstrip(":") for line in headers]
    values = [item["contents"]["value"].splitlines() for item in shown]
    assert [lines[0] for lines in values] == named
    assert [
        lines[-1] if lines[-1].startswith("premises: ") else "premises: none"
        for lines in values
    ] == premises
    averages = headers.index("table averages:")
    assert values[averages][-1] == (
        f"premises: {place}customers.id.not_null (read); "
        f"{place}customers.customer_key (fan_out); "
        f"{place}orders.customer_id.not_null (read)"
    )
    start = spot(text, "table averages:", "averages")
    assert shown[averages]["range"] == {
        "start": start,
        "end": start | {"character": len("table averages")},
    }
    if project:
        found = answers(
            [tmp_path],
            [],
            [
                hover(uri, spot(text, "query plain(", "Int")),
                hover(uri, spot(text, "    group by customer_id", "group")),
            ],
        )
        assert [item and item["contents"]["value"] for item in found] == [
            "builtin Int",
            None,
        ]


class Editing(ProcessClient):
    """A session over the files of ``root``: each edit waits for its diagnostics."""

    def __init__(
        self, root: Path, *roots: Path, capabilities: Message | None = None
    ) -> None:
        super().__init__()
        self.root = root
        self.texts: dict[str, str] = {}
        self.version = 0
        message = init(*roots)
        message["params"]["capabilities"] = (
            EDITS_FILES if capabilities is None else capabilities
        )
        self.send(message, notify("initialized"))

    def edit(self, name: str, text: str) -> list[str]:
        """Open or change ``name``; the codes of its diagnostics."""

        uri = (self.root / name).as_uri()
        self.version += 1
        change = changed if name in self.texts else opened
        self.texts[name] = text
        self.send(change(uri, text, self.version))
        while not any(
            item["version"] == self.version for item in publishes(self.received, uri)
        ):
            assert self.receive() is not None
        return [
            item.get("code")
            for item in publishes(self.received, uri)[-1]["diagnostics"]
        ]

    def ask(self, method: str, name: str, position: Message) -> Any:
        return self.request(method, name, position=position)

    def request(self, method: str, name: str, **params: object) -> Any:
        self.version += 1
        request = notify(
            f"textDocument/{method}",
            textDocument={"uri": (self.root / name).as_uri()},
            **params,
        )
        self.send(request | {"id": self.version})
        while self.received[-1].get("id") != self.version:
            assert self.receive() is not None
        return self.received[-1]["result"]

    def repairs(self, name: str) -> dict[str, str]:
        """The text of ``name`` after each quick fix of its diagnostics, by the title."""

        uri, lines = (self.root / name).as_uri(), self.texts[name].split("\n")
        shown = publishes(self.received, uri)[-1]["diagnostics"]
        ends = {"line": len(lines) - 1, "character": len(lines[-1])}
        everywhere = {"start": {"line": 0, "character": 0}, "end": ends}
        found = {}
        for action in self.request("codeAction", name, range=everywhere, context={}):
            assert action["kind"] == "quickfix"
            assert [item in shown for item in action["diagnostics"]] == [True]
            [[changed_uri, edits]] = action["edit"]["changes"].items()
            assert changed_uri == uri
            starts = [0]
            for line in lines:
                starts.append(starts[-1] + len(line) + 1)
            places = [
                [starts[at["line"]] + at["character"] for at in edit["range"].values()]
                for edit in edits
            ]
            text, before = self.texts[name], None
            # Each edit is one of the text as it was: from the last to the first.
            for (start, end), edit in sorted(
                zip(places, edits, strict=True), key=lambda item: item[0], reverse=True
            ):
                assert before is None or end <= before
                text, before = text[:start] + edit["newText"] + text[end:], start
            assert action["title"] not in found
            found[action["title"]] = text
        return found

    def names(self, name: str, position: Message) -> tuple[str | None, str | None]:
        """The hover at a place, and the file and line that its definition starts with."""

        found = self.ask("hover", name, position)
        shown = found and found["contents"]["value"]
        target = self.ask("definition", name, position)
        if target is None:
            return shown, None
        module = Path(target["uri"]).name
        at = target["range"]["start"]
        line = self.texts[module].split("\n")[at["line"]]
        return shown, f"{module}: {line[at['character'] :]}"

    def offers(self, name: str, before: str) -> list[tuple[str, str | None]]:
        """The names and details offered after the text ``before``, without the vocabulary
        and the words of the buffer, which have no order of their own."""

        text = self.texts[name]
        assert text.count(before) == 1, before
        lines = text[: text.index(before) + len(before)].split("\n")
        position = {"line": len(lines) - 1, "character": len(lines[-1])}
        found = self.ask("completion", name, position)
        return [
            (item["label"], item.get("detail")) for item in found if "sortText" in item
        ]


CLAUSES = {
    "models.pietto": """export (shape Customer, shape Order, source customers, source orders)
export (relationship Buyer, def doubled, constant most)

type Money = Decimal(12, 2)

most: Int = 10

shape Customer:
    id: Int
    name: Text | None

shape Order:
    id: Int
    customer_id: Int | None
    state: Text
    amount: Money
    placed: Date
    key = unique(id)

source customers: Customer = postgres.table("shop.customers")
source orders: Order = postgres.table("shop.orders")

relationship Buyer(o: Order, c: Customer):
    o.customer_id == c.id

def doubled(value: Decimal) -> Decimal:
    return value + value
""",
    "main.pietto": """from "models.pietto" import (shape Order, source customers, source orders)
from "models.pietto" import (relationship Buyer, def doubled as twice, constant most)

query joined(least: Int):
    let c = customers
    from orders
    left join c on orders.customer_id == c.id and orders.id > least
    let share = twice(orders.amount)
    where share > 1
    select:
        orders.id
        buyer = c.name
        share

query called:
    let c = customers
    from orders
    inner join c on Buyer(orders, c)
    select:
        orders.id
        c.name

query grouped:
    let big:
        from orders
        where amount > 5
        select:
            customer_id
            amount
    from big
    group by customer_id
    select:
        customer_id
        total = sum(amount)
    having total > 7
    order by total desc, customer_id
    limit most

query ranked:
    from orders
    let recent = window(partition by customer_id order by placed desc, id)
    where any(c.id == customer_id for c in customers) and id not in late
    select:
        id
        place = row_number() window recent
        before = lag(amount) window(partition by state order by placed, id)
    qualify place == 1

table early:
    from orders
    where state == "early"
    select id

table late:
    from orders
    where state == "late"
    select id

check positive:
    from orders
    let net = amount * 2
    let up = upper(state)
    ensure net > 0 and up == "A"

query both:
    union all early, late

query nested:
    let latest:
        from orders
        select:
            id
            placed
        order by placed desc, id
    from customers
    select:
        id
        bought = collect latest

query expanded:
    from nested
    let item = unnest(nested.bought)
    cross join item
    select:
        nested.id
        item.placed
""",
}
KEYWORDS = frozenset(
    "all and any as by cast check collect constant cross def desc ensure export from group"
    " having import in inner join left let limit not on order partition qualify query"
    " relationship return select shape source table type union unique unnest where"
    " window for None".split()
)


def clauses_project(root: Path) -> None:
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    for name, text in CLAUSES.items():
        (root / name).write_text(text, encoding="utf-8")


TYPED_EDITOR: Message = {
    "textDocument": {
        "signatureHelp": {},
        "inlayHint": {},
        "semanticTokens": {
            "requests": {"full": {"delta": True}},
            "formats": ["relative"],
            "tokenTypes": [
                "piettoMeasure",
                "piettoDimension",
                "piettoPath",
                "piettoConstant",
                "piettoUnresolved",
            ],
            "tokenModifiers": [],
        },
        "rename": {"prepareSupport": True, "honorsChangeAnnotations": True},
    },
    "workspace": {
        "workspaceEdit": {"documentChanges": True, "changeAnnotationSupport": {}}
    },
}


def test_only_negotiated_editor_methods_are_available(tmp_path: Path) -> None:
    methods = (
        "signatureHelp",
        "inlayHint",
        "semanticTokens/full",
        "prepareRename",
        "rename",
    )
    requests = [notify(f"textDocument/{method}") for method in methods]
    assert [item["code"] for item in answers([], [], requests)] == [-32601] * len(
        methods
    )
    for client_caps, code in [
        (TYPED_EDITOR, -32602),
        (
            {
                "textDocument": {
                    "semanticTokens": {
                        "requests": {"full": False},
                        "formats": ["relative"],
                        "tokenTypes": ["function"],
                    },
                    "rename": {"prepareSupport": True},
                }
            },
            -32601,
        ),
    ]:
        client = Editing(tmp_path, capabilities=client_caps)
        for number, request in enumerate(requests, 1):
            client.send(request | {"id": number})
        while len([m for m in client.received if "id" in m]) < len(methods) + 1:
            assert client.receive() is not None
        assert client.finish() == 0
        assert [response(client.received, n)["error"]["code"] for n in range(1, 6)] == [
            code
        ] * len(methods)


@pytest.mark.parametrize("package", [False, True])
def test_import_links_survive_inlining_and_supply_editor_help(
    tmp_path: Path, package: bool
) -> None:
    library = """export (def twice, relationship Same, constant batch_size, model catalog)
shape Ticket:
    sid: Int
source catalog: Ticket = postgres.table("catalog")
model catalog:
    total_count = count()
def twice(n: Int) -> Int: return n + n
relationship Same(a: Ticket, b: Ticket): a.sid == b.sid
batch_size: Int = 10
"""
    name = "main.pietto"
    target = "package:example/lib/base.pietto" if package else "base.pietto"
    text = f'''from "{target}" import def twice
from "{target}" import (relationship Same, constant batch_size)
shape Local:
    value: Int
source local_rows: Local = postgres.table("local")
query picked:
    from local_rows
    select num = twice(value)
'''
    if package:
        _write_package_tree(
            tmp_path,
            _TreePackage("deps/lib", "lib", (("base.pietto", library.encode()),)),
            _TreePackage(".", "owner", ((name, text.encode()),), ("deps/lib",)),
        )
        base = tmp_path / "deps/lib/base.pietto"
    else:
        (tmp_path / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
        )
        base = tmp_path / target
        base.write_text(library, encoding="utf-8")
        (tmp_path / name).write_text(text, encoding="utf-8")

    client = Editing(tmp_path, tmp_path, capabilities=TYPED_EDITOR)
    # Each statement has one path, even when all its items disappear or a model brings a relation.
    for extra in ("", f'from "{target}" import model catalog\n'):
        source = extra + text
        assert client.edit(name, source) == []
        assert client.request("documentLink", name) == [
            {
                "range": {
                    "start": {"line": line, "character": 5},
                    "end": {"line": line, "character": 7 + len(target)},
                },
                "target": base.as_uri(),
            }
            for line, statement in enumerate(source.splitlines())
            if statement.startswith("from ")
        ]
        label = "def twice(n: Int) -> Int"
        assert client.offers(name, "import def ") == [("twice", label)]
        at = spot(source, "select num", "value")
        assert client.ask("signatureHelp", name, at)["signatures"][0]["label"] == label
    assert "PIE-S2701" in client.edit(name, text.replace(target, "missing.pietto", 1))
    assert client.request("documentLink", name) == []
    assert client.finish() == 0


def test_signature_help_uses_the_incomplete_call_and_keeps_nested_commas(
    tmp_path: Path,
) -> None:
    clauses_project(tmp_path)
    client = Editing(tmp_path, tmp_path, capabilities=TYPED_EDITOR)
    name = "main.pietto"
    assert client.edit(name, CLAUSES[name]) == []
    for line, start, label in [
        ("inner join", "orders, c)", "relationship Buyer(o: Order, c: Customer)"),
        ("let share", "orders.amount", "def doubled(value: Decimal) -> Decimal"),
    ]:
        answer = client.ask("signatureHelp", name, spot(CLAUSES[name], line, start))
        assert answer["activeParameter"] == 0
        assert answer["signatures"][0]["label"] == label

    def at_end(source: str) -> Any:
        # The current text need not parse or contain any import of the old text.
        client.edit(name, source)
        lines = source.split("\n")
        return client.ask(
            "signatureHelp",
            name,
            {
                "line": len(lines) - 1,
                "character": len(lines[-1].encode("utf-16-le")) // 2,
            },
        )

    incomplete = CLAUSES[name].split("twice(orders.amount)")[0] + "twice("
    assert (
        at_end(incomplete)["signatures"][0]["label"]
        == "def doubled(value: Decimal) -> Decimal"
    )
    client.edit(
        "models.pietto",
        CLAUSES["models.pietto"].replace("Decimal) -> Decimal", "Float) -> Float"),
    )
    assert (
        at_end(incomplete)["signatures"][0]["label"]
        == "def doubled(value: Float) -> Float"
    )
    assert (
        at_end("postgres.table(")["signatures"][0]["label"]
        == "postgres.table(name: Text)"
    )
    answer = at_end('quantile(\n    round("🍏,(", 2), ')
    assert answer["activeParameter"] == 1
    assert [p["label"] for p in answer["signatures"][1]["parameters"]] == [
        "x: Decimal(p, s)",
        "q: Float",
    ]
    answer = at_end("round((1 + 2), 3, ")
    assert answer["activeParameter"] == 2
    form = answer["signatures"][answer["activeSignature"]]
    assert form["parameters"][2]["label"].startswith("mode: Text")

    # A closing parenthesis on its own line still belongs to the declaration.
    source = (
        "def same_label(\n    x: Text,\n    y: Text\n) -> Bool:\n"
        "    return x == y\n\ndef example() -> Bool:\n"
        '    return same_label("🍏", "A")\n'
    ).replace("\n", "\r\n")
    assert client.edit(name, source) == []
    for cursor, parameter in [(",", 0), (' "A"', 1)]:
        at = spot(source, "return same_label", cursor)
        answer = client.ask("signatureHelp", name, at)
        assert answer["activeParameter"] == parameter
        assert answer["signatures"][0]["parameters"] == [
            {"label": "x: Text"},
            {"label": "y: Text"},
        ]

    # The editor inserted the closing parenthesis before the next argument.
    draft = "round(\n    12,\n    )"
    client.edit(name, draft)
    close = spot(draft, "    )", ")")
    answer = client.ask("signatureHelp", name, close)
    assert answer["activeParameter"] == 1
    form = answer["signatures"][answer["activeSignature"]]
    assert form["parameters"][1]["label"].startswith("digits: Int")
    after = close | {"character": close["character"] + 1}
    assert client.ask("signatureHelp", name, after) is None

    local = "def cost(x: Decimal(12, 2), y: Int) -> Int:\n    return y\n"
    answer = at_end(local + "    cost([1, 2], ")
    assert answer["activeParameter"] == 1
    assert answer["signatures"][0]["parameters"] == [
        {"label": "x: Decimal(12, 2)"},
        {"label": "y: Int"},
    ]
    for source in (
        'round("a,',
        "# round(",
        "round(1)",
        "no_such_function(",
        "unknown.round(",
        "def cost(",
        local + local + "    cost(",
        local + "    cost(1, 2,\n    ",
        "round([1), ",
    ):
        assert at_end(source) is None
    assert client.finish() == 0


@pytest.mark.parametrize("opened_sibling", [False, True])
def test_signature_help_of_an_import_answers_right_after_the_change(
    tmp_path: Path, opened_sibling: bool
) -> None:
    """An editor sends the change and then the request, before any analysis of the new text. The last
    analysis has the header, also where the document has an error since it was opened."""

    clauses_project(tmp_path)
    name, models = "main.pietto", CLAUSES["models.pietto"]
    before = CLAUSES[name].split("twice(orders.amount)")[0]
    late = (
        'from "models.pietto" import (source orders, def doubled as twice)\n\n'
        "query late:\n    from orders\n    select x = "
    )
    (tmp_path / "late.pietto").write_text(f"{late}twice(amount)\n", encoding="utf-8")
    late = late.replace("from orders", "from nowhere")
    client = Editing(tmp_path, tmp_path, capabilities=TYPED_EDITOR)
    if opened_sibling:
        assert client.edit("models.pietto", models) == []
    assert client.edit(name, CLAUSES[name]) == []
    assert client.edit("late.pietto", f"{late}1\n") != []

    def typed(name: str, text: str, *earlier: Message) -> str | None:
        """The signature at the end of `text`, asked for with the change that makes it `name`."""
        uri, lines = (tmp_path / name).as_uri(), text.split("\n")
        client.version += 2
        client.texts[name] = text
        asked = notify(
            "textDocument/signatureHelp",
            textDocument={"uri": uri},
            position={"line": len(lines) - 1, "character": len(lines[-1])},
        )
        change = changed(uri, text, client.version - 1)
        client.send(*earlier, change, asked | {"id": client.version})
        while client.received[-1].get("id") != client.version:
            assert client.receive() is not None
        answer = client.received[-1]["result"]
        return answer and answer["signatures"][0]["label"]

    label = "def doubled(value: Decimal) -> Decimal"
    for call in ("twice(", "twice(orders.amount", "twice("):
        assert typed(name, before + call) == label
    assert typed("late.pietto", f"{late}twice(") == label
    # The model file does not export this name.
    assert typed(name, before + "doubled(") is None
    renamed = models.replace("value", "other")
    if opened_sibling:
        # Its header is not known once its own text has changed, until that text is checked.
        uri = (tmp_path / "models.pietto").as_uri()
        change = changed(uri, renamed, client.version + 1)
        assert typed(name, before + "twice(", change) is None
    else:
        (tmp_path / "models.pietto").write_text(renamed, encoding="utf-8")
    # The next analysis reads the new header, whatever errors the document has.
    assert client.edit(name, before + "twice(") != []
    assert typed(name, before + "twice(o") == label.replace("value", "other")
    assert client.finish() == 0


def test_signature_help_repeats_the_last_parameter_of_an_open_list(
    tmp_path: Path,
) -> None:
    client = Editing(tmp_path, capabilities=TYPED_EDITOR)
    name = "calls.pietto"
    for call, count, active in [
        ("coalesce", 6, 2),
        ("concat", 5, 2),
        ("count_distinct", 4, 1),
        ("grouping_id", 4, 1),
        ("string_agg", 6, 3),
        ("first", 5, 2),
    ]:
        parameters = []
        for number in range(count):
            text = f"{call}(" + "a, " * number
            client.edit(name, text)
            answer = client.ask(
                "signatureHelp", name, {"line": 0, "character": len(text)}
            )
            parameters = answer["signatures"][answer["activeSignature"]]["parameters"]
            assert answer["activeParameter"] == min(number, active), text
            assert answer["activeParameter"] < len(parameters)
        assert parameters[active]["label"] == "..."
    # A closed list has no further argument.
    text = 'round(1.25, 1, "half_even", '
    client.edit(name, text)
    end = {"line": 0, "character": len(text)}
    assert client.ask("signatureHelp", name, end) is None
    assert client.finish() == 0


def semantic_words(client: Editing, name: str) -> list[tuple[str, str]]:
    """Decode the relative UTF-16 token stream against the actual open buffer."""
    capabilities = response(client.received, 0)["result"]["capabilities"]
    legend = capabilities["semanticTokensProvider"]["legend"]["tokenTypes"]
    data = client.request("semanticTokens/full", name)["data"]
    assert len(data) % 5 == 0
    lines = client.texts[name].splitlines()
    line = column = past = 0
    words = []
    for offset in range(0, len(data), 5):
        down, over, size, kind, modifiers = data[offset : offset + 5]
        assert down >= 0 and over >= 0 and size > 0 and modifiers == 0
        line += down
        column = over if down else column + over
        assert down or column >= past
        past = column + size
        raw = lines[line].encode("utf-16-le")[column * 2 : past * 2]
        assert len(raw) == size * 2
        words.append((raw.decode("utf-16-le"), legend[kind]))
    return words


def test_annotations_keep_the_type_and_overlap_of_each_read(tmp_path: Path) -> None:
    source = measures.schema("postgres") + measures.MODELS + OVER_MODELS
    name = "orders.pietto"
    client = Editing(tmp_path, capabilities=TYPED_EDITOR)
    assert client.edit(name, source) == []
    words = semantic_words(client, name)
    assert ("order_month", "piettoDimension") in words
    assert ("lines", "piettoPath") in words
    assert ("order_total", "piettoMeasure") in words
    start = {"line": 0, "character": 0}
    end = {"line": len(source.splitlines()), "character": 0}
    whole = {"start": start, "end": end}
    hints = client.request("inlayHint", name, range=whole)
    by_line = {item["position"]["line"]: item["label"] for item in hints}
    labels = {
        line.strip(): by_line[i]
        for i, line in enumerate(source.splitlines())
        if i in by_line
    }
    assert labels["let month = order_month"].startswith(": Date")
    assert labels["avg_order = order_total / order_count"].endswith(" | None")
    normal = labels["orders.order_total"]
    assert normal.startswith(": Decimal(")
    assert labels["order_total = sum(o_totalprice)"] == normal
    assert labels["order_total"] == normal + " · non-additive"
    position = hints[-1]["position"]
    assert (
        client.request("inlayHint", name, range={"start": start, "end": position})
        == hints[:-1]
    )
    assert (
        client.request("inlayHint", name, range={"start": position, "end": end})
        == hints[-1:]
    )
    assert client.finish() == 0


def test_tokens_follow_current_diagnostics_without_colouring_old_names(
    tmp_path: Path,
) -> None:
    client = Editing(tmp_path, capabilities=TYPED_EDITOR)
    name = "active.pietto"
    file = "\ufeffcap: Int = 9\n" + SINGLE.replace(
        "nope_u is None", "id is not None"
    ).replace('email == "x"', 'email == "🍏" and cap > 0')
    # Both positions are UTF-16, including a visible BOM and a surrogate pair.
    client.edit(name, file)
    assert semantic_words(client, name) == [("cap", "piettoConstant")] * 2
    capabilities = response(client.received, 0)["result"]["capabilities"]
    legend = capabilities["semanticTokensProvider"]["legend"]["tokenTypes"]
    for expression, code in [
        ("users.missing", "PIE-S2102"),
        ("users . missing", "PIE-S2102"),
        ("missing(cap)", "PIE-S2103"),
        ("missing(\n            cap  # unrelated\n        )", "PIE-S2103"),
    ]:
        source = file.replace("cap > 0", expression + " > 0")
        assert client.edit(name, source) == [code]
        # One UTF-16 token for the failed lookup, even when its diagnostic
        # includes the qualifier or spans the arguments and a comment.
        at = spot(source, "🍏", "missing")
        assert client.request("semanticTokens/full", name)["data"] == [
            at["line"],
            at["character"],
            len("missing"),
            legend.index("piettoUnresolved"),
            0,
        ]
        assert (
            client.request(
                "inlayHint",
                name,
                range={
                    "start": {"line": 0, "character": 0},
                    "end": {"line": 100, "character": 0},
                },
            )
            == []
        )
    client.edit(name, file)
    assert semantic_words(client, name) == [("cap", "piettoConstant")] * 2
    assert client.finish() == 0


RENAME_TABLE = """shape A:
    id: Int
    price: Decimal(12, 2) | None
    pk = unique(id)

source a: A = postgres.table("shop.a")

table sales:
    from a
    select id, price
"""

RENAME_QUERY = """query q:
    from sales
    let unit = sales.id + 1
    select unit, money = price, ident = id
"""


def changed_source(text: str, edits: list[Message]) -> str:
    """Apply an ordered list of single-line editor edits in UTF-16 units."""
    lines = text.splitlines(keepends=True)
    previous = (len(lines), 0)
    for edit in reversed(edits):
        start, end = edit["range"]["start"], edit["range"]["end"]
        line = start["line"]
        assert line == end["line"] and (line, end["character"]) <= previous
        previous = (line, start["character"])
        old = lines[line].encode("utf-16-le")
        before, after = old[: 2 * start["character"]], old[2 * end["character"] :]
        new = edit["newText"].encode("utf-16-le")
        lines[line] = (before + new + after).decode("utf-16-le")
    return "".join(lines)


def test_rename_rechecks_every_binding_and_uses_buffer_versions(tmp_path: Path) -> None:
    session = Editing(tmp_path, capabilities=TYPED_EDITOR)
    name = "shop.pietto"
    source = "\ufeff" + RENAME_TABLE + "\n" + RENAME_QUERY
    source += '\nquery other:\n    from sales\n    let unit = id\n    select label = "🍏unit", unit\n'
    source = source.replace("select unit,", 'select tag = "🍏unit", unit,').replace(
        "\n", "\r\n"
    )
    assert session.edit(name, source) == []
    at = spot(source, "let unit = sales", "unit")
    prepare = session.ask("prepareRename", name, at)
    assert prepare["range"]["start"] == at
    assert prepare["placeholder"] == "unit"
    answer = session.request("rename", name, position=at, newName="gross")
    assert answer["changeAnnotations"]["pietto.rename"]["needsConfirmation"]
    [document] = answer["documentChanges"]
    assert document["textDocument"] == {"uri": (tmp_path / name).as_uri(), "version": 1}
    assert all(e["annotationId"] == "pietto.rename" for e in document["edits"])
    assert changed_source(source, document["edits"]) == source.replace(
        "let unit = sales", "let gross = sales"
    ).replace('", unit,', '", gross,')
    for refused in [
        "",
        "unit",
        "id",
        "from",
        "two words",
        "unit.member",
        "bad\n",
        "💡",
        "x" * (1 << 19),  # multiple uses take the resulting file over its byte limit
    ]:
        assert session.request("rename", name, position=at, newName=refused) is None
    other = (tmp_path / name).as_uri().replace("shop.pietto", "%73hop.pietto")
    session.send(opened(other, source, 1))
    assert session.ask("prepareRename", name, at) is None
    assert session.request("rename", name, position=at, newName="gross") is None
    session.send(closed(other))
    assert session.ask("prepareRename", name, at) == prepare
    assert session.edit(name, source.replace("sales.id + 1", "undefined")) == [
        "PIE-S2102"
    ]
    assert session.ask("prepareRename", name, at) is None
    assert session.request("rename", name, position=at, newName="gross") is None
    assert not (tmp_path / name).exists()
    assert session.finish() == 0


def test_rename_separates_a_same_named_output_from_its_input(tmp_path: Path) -> None:
    session = Editing(tmp_path, capabilities=TYPED_EDITOR)
    name = "shop.pietto"
    base = RENAME_TABLE.replace("select id,", "select id = a.id + 1,")
    source = base + "\n" + RENAME_QUERY
    assert session.edit(name, source) == []

    def renamed(at: Message) -> str:
        answer = session.request("rename", name, position=at, newName="sku")
        [document] = answer["documentChanges"]
        return changed_source(source, document["edits"])

    output = (
        base.replace("select id =", "select sku =")
        + "\n"
        + re.sub(r"\bid\b", "sku", RENAME_QUERY)
    )
    assert renamed(spot(source, "select id =", "id")) == output
    assert renamed(spot(source, "sales.id", "id")) == output
    field = (
        source.replace("id: Int", "sku: Int")
        .replace("unique(id)", "unique(sku)")
        .replace("a.id +", "a.sku +")
    )
    assert renamed(spot(source, "id: Int", "id")) == field
    right = spot(source, "select id =", "a.id")
    right["character"] += len("a.")
    assert renamed(right) == field
    assert session.finish() == 0


def test_rename_reaches_the_fields_of_a_nested_list(tmp_path: Path) -> None:
    clauses_project(tmp_path)
    session = Editing(tmp_path, tmp_path, capabilities=TYPED_EDITOR)
    models, whole = CLAUSES["models.pietto"], CLAUSES["main.pietto"]
    # `nested` shows a list of (id: Int, placed: Date), whose type names the field.
    main = whole[: whole.index("\nquery expanded:")]
    texts = {"models.pietto": models, "main.pietto": main}
    for name, text in texts.items():
        assert session.edit(name, text) == []
    at = spot(models, "placed: Date", "placed")

    def renamed(new: str) -> dict[str, str] | None:
        answer = session.request("rename", "models.pietto", position=at, newName=new)
        if answer is None:
            return None
        found = {}
        for document in answer["documentChanges"]:
            name = Path(document["textDocument"]["uri"]).name
            found[name] = changed_source(texts[name], document["edits"])
        return found

    word = re.compile(r"\bplaced\b")
    assert renamed("ordered") == {
        name: word.sub("ordered", text) for name, text in texts.items()
    }
    # `state` is a field of the same rows, and no link leads to a read of the list's rows.
    assert renamed("state") is None
    texts["main.pietto"] = whole
    assert session.edit("main.pietto", whole) == []
    assert renamed("ordered") is None
    assert session.finish() == 0


@pytest.mark.parametrize("open_table", [False, True])
def test_rename_follows_only_bound_imports_and_implicit_outputs(
    tmp_path: Path, open_table: bool
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    a, b = "base.pietto", "query.pietto"
    base = RENAME_TABLE + "\nexport table sales\n"
    query = (
        'from "base.pietto" import table sales as basket\n\n'
        + RENAME_QUERY.replace("sales", "basket")
    )
    for filename, text in [(a, base), (b, query)]:
        (tmp_path / filename).write_text(text, encoding="utf-8")
    session = Editing(tmp_path, tmp_path, capabilities=TYPED_EDITOR)
    if open_table:
        base = "# unsaved\n" + base
        assert session.edit(a, base) == []
    assert session.edit(b, query) == []
    versions = {a: 1 if open_table else None, b: 2 if open_table else 1}

    def rename(at: Message, target: str) -> dict[str, str]:
        answer = session.request("rename", b, position=at, newName=target)
        changed = {}
        for item in answer["documentChanges"]:
            doc = item["textDocument"]
            filename = Path(doc["uri"]).name
            assert doc["version"] == versions[filename]
            changed[filename] = changed_source(
                {a: base, b: query}[filename], item["edits"]
            )
        return changed

    assert rename(spot(query, "import table", "sales"), "sold") == {
        a: base.replace("sales", "sold"),
        b: query.replace("sales", "sold"),
    }
    assert session.ask("prepareRename", b, spot(query, "from basket", "basket")) is None
    at = spot(query, "basket.id", "id")
    assert rename(at, "product_id") == {
        a: re.sub(r"\bid\b", "product_id", base),
        b: re.sub(r"\bid\b", "product_id", query),
    }
    assert session.request("rename", b, position=at, newName="price") is None
    # A closed file on disk no longer holds the text in the last analysis.
    (tmp_path / a).write_text("# changed outside\n" + base, encoding="utf-8")
    result = session.request("rename", b, position=at, newName="product_id")
    assert bool(result) == open_table
    assert (tmp_path / b).read_text(encoding="utf-8") == query
    assert session.finish() == 0


@pytest.mark.parametrize("alias", [None, "sales", "basket"])
def test_table_rename_stops_at_an_explicit_alias_even_after_reexport(
    tmp_path: Path, alias: str | None
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    original = 'from "base.pietto" import table sales'
    local = alias or "sales"
    suffix = f" as {alias}" if alias else ""
    restore = " as sales" if local != "sales" else ""
    texts = {
        "base.pietto": RENAME_TABLE + "\nexport table sales\n",
        "middle.pietto": f"{original}{suffix}\nexport table {local}\n",
        "next.pietto": (
            f'from "middle.pietto" import table {local}{restore}\nexport table sales\n'
        ),
        "read.pietto": 'from "next.pietto" import table sales\n' + RENAME_QUERY,
    }
    for filename, source in texts.items():
        (tmp_path / filename).write_text(source, encoding="utf-8")
    session = Editing(tmp_path, tmp_path, capabilities=TYPED_EDITOR)
    for filename in ("middle.pietto", "read.pietto"):
        assert session.edit(filename, texts[filename]) == []
    middle = texts["middle.pietto"]
    at = spot(middle, "import table", "sales")
    answer = session.request("rename", "middle.pietto", position=at, newName="sold")
    changed = {}
    for doc in answer["documentChanges"]:
        filename = Path(doc["textDocument"]["uri"]).name
        changed[filename] = changed_source(texts[filename], doc["edits"])
    if alias:
        assert changed == {
            "base.pietto": texts["base.pietto"].replace("sales", "sold"),
            "middle.pietto": middle.replace("sales", "sold", 1),
        }
        for filename, position in [
            ("middle.pietto", {"line": 0, "character": len(original + " as ")}),
            ("read.pietto", spot(texts["read.pietto"], "from sales", "sales")),
        ]:
            assert session.ask("prepareRename", filename, position) is None
            assert (
                session.request("rename", filename, position=position, newName="sold")
                is None
            )
    else:
        assert changed == {f: s.replace("sales", "sold") for f, s in texts.items()}
    assert session.finish() == 0


def test_rename_without_annotations_needs_every_affected_document_open(
    tmp_path: Path,
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    a, b = "base.pietto", "reader.pietto"
    base = RENAME_TABLE + "\nexport table sales\n"
    query = (
        'from "base.pietto" import table sales\n\n'
        "table projected:\n    from sales\n    select id, amount = price\n\n"
        "query totals:\n    from projected\n    select projected.id, amount\n"
    )
    (tmp_path / a).write_text(base, encoding="utf-8")
    (tmp_path / b).write_text(query, encoding="utf-8")
    session = Editing(
        tmp_path,
        tmp_path,
        capabilities={
            "textDocument": {"rename": {"prepareSupport": True}},
            "workspace": {"workspaceEdit": {"documentChanges": True}},
        },
    )
    assert session.edit(b, query) == []
    at = spot(query, "select projected.id", "id")
    assert session.ask("prepareRename", b, at) is None
    assert session.request("rename", b, position=at, newName="sku") is None
    assert session.edit(a, base) == []
    assert session.ask("prepareRename", b, at)["placeholder"] == "id"
    answer = session.request("rename", b, position=at, newName="sku")
    assert "changeAnnotations" not in answer
    changed = {}
    for item in answer["documentChanges"]:
        assert item["textDocument"]["version"] is not None
        filename = Path(item["textDocument"]["uri"]).name
        assert all("annotationId" not in edit for edit in item["edits"])
        changed[filename] = changed_source(session.texts[filename], item["edits"])
    assert changed == {
        a: re.sub(r"\bid\b", "sku", base),
        b: re.sub(r"\bid\b", "sku", query),
    }
    assert session.finish() == 0


def test_standard_token_types_are_negotiated_per_role(tmp_path: Path) -> None:
    name = "orders.pietto"
    session = Editing(
        tmp_path,
        capabilities={
            "textDocument": {
                "semanticTokens": {
                    "requests": {"full": True},
                    "formats": ["relative"],
                    "tokenTypes": ["property", "function"],
                    "tokenModifiers": [],
                }
            }
        },
    )
    source = measures.schema("postgres") + measures.MODELS + OVER_MODELS
    assert session.edit(name, source) == []
    words = semantic_words(session, name)
    assert ("order_month", "property") in words
    assert ("order_total", "function") in words
    assert all(
        kind in {"property", "function"} and word != "lines" for word, kind in words
    )
    assert session.finish() == 0


def test_package_dependencies_never_receive_rename_edits(tmp_path: Path) -> None:
    root = tmp_path / "shop"
    package_root(root)
    session = Editing(root, root, capabilities=TYPED_EDITOR)
    assert session.edit("main.pietto", ROOT_MAIN) == []
    at = spot(ROOT_MAIN, "        id", "id")
    assert session.ask("prepareRename", "main.pietto", at) is None
    assert (
        session.request("rename", "main.pietto", position=at, newName="number") is None
    )
    assert session.finish() == 0


def test_every_name_of_every_clause_has_its_type_and_its_declaration(
    tmp_path: Path,
) -> None:
    clauses_project(tmp_path)
    session = Editing(tmp_path, tmp_path)
    for name, text in CLAUSES.items():
        assert session.edit(name, text) == []
    # Each word that is no keyword means something.
    silent = set[str]()
    for name, text in CLAUSES.items():
        for number, line in enumerate(text.split("\n")):
            for word in re.finditer(r'"[^"]*"|[A-Za-z_]\w*', line):
                if word[0].startswith('"'):
                    continue
                place = {"line": number, "character": word.start()}
                if session.ask("hover", name, place) is None:
                    silent.add(word[0])
    assert silent <= KEYWORDS

    def answer(line: str, word: str, module: str = "main.pietto") -> tuple[Any, Any]:
        shown, target = session.names(module, spot(CLAUSES[module], line, word))
        return shown and shown.split("\n")[0], target

    optional = "field customer_id: Int | None"
    placed = "models.pietto: placed: Date"
    key = "models.pietto: id: Int"
    for line, word, shown, target in [
        # Imports, also under another name.
        ("import (shape Order", "Order", "shape Order", "models.pietto: shape Order:"),
        (
            "def doubled as twice",
            "twice",
            "def doubled(value: Decimal) -> Decimal",
            "models.pietto: def doubled(value: Decimal) -> Decimal:",
        ),
        # A JOIN: its rows, its condition, and what it can leave out.
        ("query joined", "least", "parameter least: Int", "main.pietto: least: Int):"),
        ("left join c", "c on", "row c of source customers", None),
        ("left join c", "customer_id", optional, None),
        ("left join c", "least", "parameter least: Int", "main.pietto: least: Int):"),
        ("let share", "twice", "def doubled(value: Decimal) -> Decimal", None),
        ("let share", "amount", "field amount: Money (Decimal(12, 2))", None),
        ("where share", "share", "let share: Decimal(13, 2)", None),
        ("buyer = c.name", "buyer", "output buyer: Text | None", None),
        ("buyer = c.name", "name", "field name: Text | None", None),
        # A relationship's call.
        (
            "on Buyer(",
            "Buyer",
            "relationship Buyer(o: Order, c: Customer)",
            "models.pietto: relationship Buyer(o: Order, c: Customer):",
        ),
        # A grouping leads through the relation `let`.
        ("from big", "big", "let big", "main.pietto: let big:"),
        ("group by", "customer_id", optional, "main.pietto: customer_id"),
        ("total = sum", "sum", "sum(x: Int) -> Int", None),
        ("having", "total", "output total: Decimal(31, 2)", None),
        ("order by total", "customer_id", "output customer_id: Int | None", None),
        (
            "limit most",
            "most",
            "constant most: Int = 10",
            "models.pietto: most: Int = 10",
        ),
        # Windows, `any` and `in` over relations, QUALIFY.
        ("let recent", "placed", "field placed: Date", placed),
        ("where any(", "c.id", "row c of source customers", None),
        ("where any(", "customers", "source customers", None),
        ("where any(", "late", "table late", "main.pietto: table late:"),
        ("row_number()", "recent", "window recent", None),
        ("lag(amount)", "state", "field state: Text", "models.pietto: state: Text"),
        ("qualify", "place", "output place: Int", None),
        # A check block.
        ("let net", "net", "let net: Decimal(13, 2)", None),
        ("ensure net", "net", "let net: Decimal(13, 2)", None),
        ("ensure net", "up", "let up: Text", "main.pietto: up = upper(state)"),
        # Set operands, nested results and their rows.
        ("union all", "early", "table early", "main.pietto: table early:"),
        ("collect latest", "latest", "let latest", "main.pietto: let latest:"),
        (
            "unnest(nested.bought)",
            "bought",
            "field bought: list of (id: Int, placed: Date)",
            "main.pietto: bought = collect latest",
        ),
        (
            "item.placed",
            "placed",
            "field placed: Date",
            "main.pietto: item = unnest(nested.bought)",
        ),
    ]:
        found = answer(line, word)
        assert found[0] == shown, (line, word)
        assert target is None or found[1] == target, (line, word)
    for line, word, shown, target in [
        ("o.customer_id ==", "customer_id", optional, None),
        ("o.customer_id ==", "o", "row o of shape Order", None),
        ("return value", "value", "parameter value: Decimal", None),
        ("key = unique(id)", "id", "field id: Int", key),
        ("amount: Money", "Money", "type Money = Decimal(12, 2)", None),
        ("source orders:", "Order =", "shape Order", "models.pietto: shape Order:"),
    ]:
        found = answer(line, word, "models.pietto")
        assert found[0] == shown, (line, word)
        assert target is None or found[1] == target, (line, word)
    # A relation shows its columns, and a row of a LEFT JOIN those that it may lack.
    shown, _ = session.names(
        "main.pietto", spot(CLAUSES["main.pietto"], "from big", "big")
    )
    assert (
        shown == "let big\n  customer_id: Int | None\n  amount: Money (Decimal(12, 2))"
    )
    assert session.finish() == 0


OVER_MODELS = """query by_nation:
    from orders
    where any(l.l_quantity > 1 for l in lines) and o_orderkey > 0
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        orders.order_total
        lines.line_quantity
        per = lines.line_quantity / order_count
    having order_count > 1
    order by n_name

query by_mode:
    from orders
    let month = order_month
    group by lines.l_shipmode
    select:
        lines.l_shipmode
        latest = max(month)
        order_total
        avg_order

query wide:
    from orders
    let c = customer
    left join c on c.c_custkey == orders.o_custkey
    where any(row.l_quantity > 2 for row in orders.lines)
    select:
        o_orderkey
        orders.customer.c_mktsegment
        order_month
        c.c_nationkey
"""
MODEL_NAMES = "model customer, model orders, model lineitem, source customer"


def over_models(root: Path, project: bool, queries: str = OVER_MODELS) -> Editing:
    """The TPC-H models and ``queries`` over them, in one file or in two modules, in a session
    that checked them."""

    models = measures.schema("postgres") + measures.MODELS
    texts = {"main.pietto": models + queries}
    if project:
        (root / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
        )
        exported = f"export ({MODEL_NAMES.replace(', source customer', '')})\n"
        imported = MODEL_NAMES.replace("model customer, ", "")
        imported = f'from "models.pietto" import ({imported})\n\n'
        texts = {
            "models.pietto": f"{exported}export source customer\n\n{models}",
            "main.pietto": imported + queries,
        }
    for name, text in texts.items():
        (root / name).write_text(text, encoding="utf-8")
    session = Editing(root, *([root] if project else []))
    for name, text in texts.items():
        assert session.edit(name, text) == [], text
    return session


OVER_TOTALS = """query shares:
    from orders
    group by customer.nation.n_name, o_orderpriority
    select:
        customer.nation.n_name
        o_orderpriority
        share = order_total / total(order_total)
        of_nation = total(lines.line_quantity, by customer.nation.n_name)
"""


@pytest.mark.parametrize("project", [False, True], ids=["file", "project"])
def test_a_measure_in_a_total_shows_the_rows_that_the_total_reads(
    tmp_path: Path, project: bool
) -> None:
    session = over_models(tmp_path, project, OVER_TOTALS)
    total = "measure order_total: Decimal(34, 2) = sum(o_totalprice)\ncounted once per orders row"
    quantity = "measure line_quantity: Decimal(34, 2) = sum(l_quantity)\ncounted once per lineitem row"
    direct = "computed from the rows of the query"
    for before, word, shown in [
        (
            "share = order_total",
            "order_total",
            f"{total}\n{direct}, grouped by n_name, o_orderpriority (direct, branch 0)\n"
            "additive",
        ),
        (
            "/ total(order_total",
            "order_total",
            f"{total}\n{direct} (direct, branch 1)\ntotal over all rows that where keeps",
        ),
        (
            "total(lines.line_quantity",
            "line_quantity",
            f"{quantity} reached from orders through lines\n{direct}, grouped by n_name "
            "(direct, branch 2)\nadditive\ntotal over the rows with the group's n_name",
        ),
        (
            "by customer.nation.n_name)",
            "n_name",
            "field n_name: Text | None",
        ),
    ]:
        text = session.texts["main.pietto"]
        [start] = [match.start() for match in re.finditer(re.escape(before), text)]
        here = text[: start + before.index(word)].split("\n")
        place = {"line": len(here) - 1, "character": len(here[-1])}
        assert session.names("main.pietto", place)[0] == shown, before
    # A key may stand behind `by`, and no measure.
    main = session.texts["main.pietto"]
    for typed, measure in (
        ("total(orders.", True),
        ("total(order_total, by orders.", False),
    ):
        session.edit("main.pietto", main.replace("total(order_total)", f"{typed})"))
        names = [name for name, _ in session.offers("main.pietto", f"/ {typed}")]
        assert "order_month" in names and ("order_count" in names) == measure, typed


@pytest.mark.parametrize("project", [False, True], ids=["file", "project"])
def test_every_name_of_a_model_shows_what_it_is_and_leads_to_it(
    tmp_path: Path, project: bool
) -> None:
    session = over_models(tmp_path, project)
    silent = set[str]()
    for name, text in session.texts.items():
        for number, line in enumerate(text.split("\n")):
            for word in re.finditer(r'"[^"]*"|[A-Za-z_]\w*', line):
                if not word[0].startswith('"'):
                    place = {"line": number, "character": word.start()}
                    if session.ask("hover", name, place) is None:
                        silent.add(word[0])
    assert silent <= KEYWORDS | {"model", "if", "else"}

    module = "models.pietto" if project else "main.pietto"
    at = " (models.pietto)" if project else ""

    def answer(name: str, line: str, word: str) -> tuple[str | None, str | None]:
        return session.names(name, spot(session.texts[name], line, word))

    customer = (
        f"path customer: source customer{at}, at most one per orders row "
        "(customer_key(c_custkey)); optional, its fields may be None"
    )
    nation = (
        f"path nation: source nation{at}, at most one per customer row "
        "(nation_key(n_nationkey)); optional, its fields may be None"
    )
    lines = (
        f"path lines: source lineitem{at}, many per orders row (no key of lineitem matched); "
        "each lineitem row has at most one orders row (order_key(o_orderkey))"
    )
    total = "measure order_total: Decimal(34, 2) = sum(o_totalprice)"
    quantity = "measure line_quantity: Decimal(34, 2) = sum(l_quantity)"
    for line, word, shown, target in [
        (
            "model orders:",
            "orders",
            f"model orders: source orders{at}; keys order_key(o_orderkey)\n"
            "  customer: path to source customer\n"
            "  lines: path to source lineitem\n"
            "  order_month: dimension Date\n"
            "  order_count: measure Int\n"
            "  order_total: measure Decimal(34, 2)\n"
            "  avg_order: measure Decimal(38, 12) | None\n"
            "  latest_month: measure Date | None\n"
            "  urgent_total: measure Decimal(34, 2)",
            "model orders:",
        ),
        ("customer = customer on", "customer", customer, "customer = customer on"),
        ("lines = lineitem on", "lines", lines, "lines = lineitem on"),
        ("lines = lineitem on", "LineOrder", None, "relationship LineOrder("),
        ("lines = lineitem on", "lineitem", None, "source lineitem:"),
        # The row of the path in its own condition.
        ("lines = lineitem on", "lines, orders", None, "lines = lineitem on"),
        (
            "order_month = ",
            "order_month",
            'dimension order_month: Date = date_trunc("month", o_orderdate)',
            "order_month = ",
        ),
        ("order_total = sum", "order_total", total, "order_total = sum"),
        ("avg_order = ", "order_total", total, "order_total = sum"),
        ("avg_order = ", "order_count", "measure order_count: Int = count()", None),
        ("latest_month = ", "order_month", None, "order_month = date_trunc("),
        ("revenue = ", "l_discount", "field l_discount: Decimal(15, 2)", None),
    ]:
        found = answer(module, line, word)
        assert shown is None or found[0] == shown, (line, word)
        start = f"{module}: {target}"
        assert target is None or str(found[1]).startswith(start), (line, word)
    source = "reads: " + ("models.pietto/" if project else "")
    by_nation = "customer.nation.n_name\n        orders."
    for before, word, shown, target in [
        # Each step of a path, and the field behind it.
        (by_nation, "customer", customer, "customer = customer on"),
        (by_nation, "nation", nation, "nation = nation on"),
        (
            by_nation,
            "n_name",
            f"field n_name: Text | None\n{source}nation.n_name",
            "n_",
        ),
        (
            "orders.order_total",
            "order_total",
            f"{total}\ncounted once per orders row\n"
            "computed from the rows of the query, grouped by n_name (direct, branch 0)\n"
            f"additive\n{source}orders.o_totalprice",
            "order_total = sum",
        ),
        (
            "lines.line_quantity\n",
            "line_quantity",
            f"{quantity}\ncounted once per lineitem row reached from orders through lines\n"
            "computed from the rows of the query that reach lineitem, grouped by n_name "
            f"(grain, branch 1)\nadditive\n{source}lineitem.l_quantity",
            "line_quantity = sum",
        ),
        ("having order_count", "order_count", None, "order_count = count()"),
        (
            "where any(l.l_quantity",
            "any",
            "any(condition for row in relation) -> Bool\n"
            "True when the condition holds for at least one row of the relation.",
            None,
        ),
        # The row of a test behind a path, which two texts can name.
        ("for l in lines)", "lines", lines, "lines = lineitem on"),
        ("in orders.lines)", "lines", lines, "lines = lineitem on"),
        ("any(row.", "row", None, None),
        ("let month = order_month", "order_month", None, "order_month = date"),
        # Rows that repeat in a group are named by their key.
        (
            "latest = max(month)\n        order_total",
            "order_total",
            f"{total}\ncounted once per orders row\n"
            "computed from the orders rows of each group by order_key(o_orderkey), "
            "grouped by l_shipmode (distinct_keys, branch 1)\n"
            "not additive: grouped by l_shipmode, one orders row can fall in several groups\n"
            f"{source}orders.o_totalprice",
            "order_total = sum",
        ),
        (
            "orders.customer.c_mktsegment",
            "c_mktsegment",
            f"field c_mktsegment: Text | None\n{source}customer.c_mktsegment",
            "c_mktsegment: Text",
        ),
    ]:
        text = session.texts["main.pietto"]
        [start] = [match.start() for match in re.finditer(re.escape(before), text)]
        here = text[: start + before.index(word)].split("\n")
        place = {"line": len(here) - 1, "character": len(here[-1])}
        found = session.names("main.pietto", place)
        assert shown is None or found[0] == shown, (before, word)
        assert target is None or str(found[1]).startswith(f"{module}: {target}"), before
    row, _ = session.names(
        "main.pietto", spot(session.texts["main.pietto"], "any(row.", "row.")
    )
    assert row and row.startswith("row row of source lineitem\n  l_orderkey: Int\n")
    if project:
        for name in ("orders", "lineitem"):
            shown, target = answer("main.pietto", 'from "models.pietto"', name)
            assert shown and shown.startswith(f"model {name}: source {name}{at}; keys ")
            assert target == f"models.pietto: model {name}:"
    assert session.finish() == 0


@pytest.mark.parametrize("project", [False, True], ids=["file", "project"])
def test_a_measure_names_repeated_rows_by_the_key_as_it_is_declared(
    tmp_path: Path, project: bool
) -> None:
    """Also where the key lists its fields in another order than the shape."""

    session = over_models(tmp_path, project)
    module = "models.pietto" if project else "main.pietto"
    text = session.texts[module]
    declared = text.replace("unique(o_orderkey)", "unique(o_custkey, o_orderkey)")
    assert session.edit(module, declared) == []
    main = session.texts["main.pietto"]
    query = main[: main.index("latest = max(month)\n        order_total")]
    line = query.count("\n") + 1
    shown, _ = session.names("main.pietto", {"line": line, "character": 8})
    assert shown and shown.startswith("measure order_total: ")
    assert "rows of each group by order_key(o_custkey, o_orderkey), " in shown
    assert session.finish() == 0


@pytest.mark.parametrize("project", [False, True], ids=["file", "project"])
def test_a_key_over_a_path_and_a_measure_say_what_their_groups_hold(
    tmp_path: Path, project: bool
) -> None:
    """A dimension that is a key can be None over a path, and the groups of a measure add up where
    each row is in one of them, with a JOIN or without."""

    queries = {
        "months": (
            "lineitem",
            "group by order.order_month",
            ["order.order_month", "line_count"],
        ),
        "joined": (
            "lineitem",
            "left join orders on orders.o_orderkey == lineitem.l_orderkey\n    "
            "group by orders.order_month",
            ["month = orders.order_month", "n = count()"],
        ),
        "simple": ("orders", "group by o_custkey", ["o_custkey", "order_total"]),
        "whole": ("orders", "where o_orderkey > 0", ["order_total"]),
        "rolled": (
            "orders",
            "group by o_custkey, rollup(order_month, customer.c_mktsegment)",
            ["o_custkey", "no = grouping(order_month)", "n = order_total"],
        ),
        "sets": (
            "orders",
            "group by grouping sets((o_custkey, o_orderpriority), (o_custkey))",
            ["o_custkey", "no = grouping(o_orderpriority)", "n = order_total"],
        ),
        "one_set": (
            "orders",
            "group by grouping sets((o_custkey))",
            ["o_custkey", "n = order_total"],
        ),
    }
    text = "\n".join(
        f"query {name}:\n    from {relation}\n    {clause}\n    select:\n"
        + "".join(f"        {item}\n" for item in items)
        for name, (relation, clause, items) in queries.items()
    )
    session = over_models(tmp_path, project, text)
    main = session.texts["main.pietto"]

    def shown(name: str, item: str, word: str) -> str:
        at = main.index(item, main.index("select:", main.index(f"query {name}:")))
        lines = main[: at + item.index(word)].split("\n")
        place = {"line": len(lines) - 1, "character": len(lines[-1])}
        found, _ = session.names("main.pietto", place)
        assert found is not None, (name, word)
        return found

    for name in ("months", "joined"):
        found = shown(name, queries[name][2][0], "order_month")
        assert found.startswith("dimension order_month: Date | None = "), name
    rows = "counted once per orders row\ncomputed from the rows of the query"
    several = "one orders row can fall in several groups"
    for name, plan in [
        ("simple", ", grouped by o_custkey (direct, branch 0)\nadditive"),
        ("whole", " (direct, branch 0)"),
        (
            "rolled",
            ", grouped by o_custkey, order_month, c_mktsegment (direct, branch 0)\n"
            f"not additive: grouped by order_month, c_mktsegment, {several}",
        ),
        (
            "sets",
            ", grouped by o_custkey, o_orderpriority (direct, branch 0)\n"
            f"not additive: grouped by o_orderpriority, {several}",
        ),
        ("one_set", ", grouped by o_custkey (direct, branch 0)\nadditive"),
    ]:
        found = shown(name, queries[name][2][-1], "order_total")
        lines = [line for line in found.split("\n") if not line.startswith("reads: ")]
        assert "\n".join(lines[1:]) == rows + plan, name
    # A measure over two relations, of which one has rows in several groups.
    module = "models.pietto" if project else "main.pietto"
    item = "    avg_order = "
    mixed = f"    mixed = order_total / lines.line_count\n{item}"
    assert session.edit(module, session.texts[module].replace(item, mixed)) == []
    text = session.texts["main.pietto"] + (
        "\nquery both:\n    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        each = mixed\n"
        # Beside a total a guard reads each of its aggregates by itself.
        "\nquery guarded:\n    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        some = mixed if order_count < total(order_count) else 0\n"
    )
    assert session.edit("main.pietto", text) == []
    of = "grouped by l_shipmode, one orders or lineitem row can fall in several groups"
    for read in ("each = mixed", "some = mixed"):
        found, _ = session.names("main.pietto", spot(text, read, "mixed"))
        assert found is not None and f"\nnot additive: {of}" in found, read
        assert "\ncomputed from several branches, grouped by l_shipmode\n" in found
    assert session.finish() == 0


@pytest.mark.parametrize("project", [False, True], ids=["file", "project"])
def test_completion_offers_the_members_that_the_place_can_read(
    tmp_path: Path, project: bool
) -> None:
    session = over_models(tmp_path, project)
    main = session.texts["main.pietto"]

    def offered(line: str, typed: str, before: str) -> list[tuple[str, str | None]]:
        assert main.count(line) == 1, line
        session.edit("main.pietto", main.replace(line, typed))
        return session.offers("main.pietto", before)

    paths = [
        ("customer", "path to source customer"),
        ("lines", "path to source lineitem"),
    ]
    month = ("order_month", "dimension Date")
    totals = [
        ("order_count", "measure Int"),
        ("order_total", "measure Decimal(34, 2)"),
        ("avg_order", "measure Decimal(38, 12) | None"),
        ("latest_month", "measure Date | None"),
        ("urgent_total", "measure Decimal(34, 2)"),
    ]
    row = "n_name\n        orders."
    found = offered(f"{row}order_total\n", f"{row}\n", row)
    assert found[0] == ("o_orderkey", "Int")
    assert found[5:] == [*paths, month, *totals]
    # Over a path every field can be None, and a measure keeps its type.
    step = "order_total\n        lines."
    found = offered(f"{step}line_quantity\n", f"{step}\n", step)
    assert ("l_quantity", "Decimal(15, 2) | None") in found
    assert ("order", "path to source orders") in found
    assert ("line_count", "measure Int") in found
    step = "        orders.customer.nation."
    found = offered("        orders.customer.c_mktsegment", step, step)
    assert found == [("n_nationkey", "Int | None"), ("n_name", "Text | None")]
    # WHERE and `let` read rows, the `on` of a JOIN fields alone, and a test the rows of a path.
    found = offered("o_orderkey > 0", "orders. > 0", "and orders.")
    assert found[5:] == [*paths, month]
    found = offered("orders.o_custkey\n", "orders.\n", "== orders.")
    assert [name for name, _ in found] == [
        name for name, _ in measures.FIELDS["orders"]
    ]
    assert offered("orders.lines)", "orders.)", "in orders.") == paths
    found = offered("for l in lines)", "for l in )", "for l in ")
    # A relation has the name `customer`, and wins it there.
    reached = [("orders.customer", paths[0][1]), paths[1]]
    assert [item for item in found if str(item[1]).startswith("path")] == reached
    assert ("customer", "source customer") in found
    found = offered("any(l.l_quantity", "any(l.", "any(l.")
    assert [name for name, _ in found] == [
        name for name, _ in measures.FIELDS["lineitem"]
    ]
    # Bare names, a path behind its input where a row has its name.
    found = offered(
        "        o_orderkey\n", "        o\n", "let c = customer\n    left join"
    )
    found = offered("having order_count", "having or", "having or")
    # `order_total` is an output there, which HAVING reads first.
    assert {*totals, month} - set(found) == {totals[1]}
    named = (
        "    from orders\n    left join customer on customer.c_custkey == o_custkey\n"
    )
    text = f"\nquery joined:\n{named}    select "
    session.edit("main.pietto", main + text)
    found = session.offers("main.pietto", text)
    assert ("orders.customer", "path to source customer") in found
    assert ("customer", "row of source customer") in found
    # A model reads the row of its relation, its members and those behind its paths.
    model = "\nmodel nation:\n    x = "
    if not project:
        session.edit("main.pietto", main + model)
        assert ("n_name", "Text") in session.offers("main.pietto", model)
        assert not [
            name
            for name, detail in session.offers("main.pietto", model)
            if detail == ""
        ]
    module = "models.pietto" if project else "main.pietto"
    text = session.texts[module] if project else main
    for line, typed, before, names in [
        (
            "avg_order = order_total /",
            "avg_order = lines. /",
            "avg_order = lines.",
            None,
        ),
        ("avg_order = order_total /", "avg_order = or /", "avg_order = or", None),
        (
            "nation = nation on CustomerNation(customer, nation)",
            "nation = nation on nation. == c_nationkey",
            "nation = nation on nation.",
            ["n_nationkey", "n_name"],
        ),
    ]:
        assert text.count(line) == 1, line
        session.edit(module, text.replace(line, typed))
        found = session.offers(module, before)
        if names is None:
            name = (
                "line_quantity" if "lines." in typed else "order_total",
                totals[1][1],
            )
            assert name in found, typed
        else:
            assert [name for name, _ in found] == names
    # The words of the language that a model alone writes.
    session.edit(module, text)
    everything = session.ask("completion", module, {"line": 0, "character": 0})
    kinds = {item["label"]: item["kind"] for item in everything}
    assert (kinds["model"], kinds["total"]) == (14, 3)
    if project:
        written = 'from "models.pietto" import model '
        session.edit("main.pietto", written)
        labels = [name for name, _ in session.offers("main.pietto", written)]
        assert labels == ["customer", "orders", "lineitem"]
    assert session.finish() == 0


@pytest.mark.parametrize("project", [False, True], ids=["file", "project"])
def test_an_earlier_answer_about_a_member_rests_on_the_model(
    tmp_path: Path, project: bool
) -> None:
    session = over_models(tmp_path, project)
    texts = dict(session.texts)
    module = "models.pietto" if project else "main.pietto"
    broken = ("having order_count > 1", "having order_count >")

    def answer(before: str, *edit: str) -> str | None:
        """The first line of the hover at the word after ``before`` once a query does not parse
        and ``edit`` came to the models."""

        for name, text in texts.items():
            session.edit(name, text)
        session.edit("main.pietto", session.texts["main.pietto"].replace(*broken))
        if edit:
            old, new = edit
            assert texts[module].count(old) == 1, old
            session.edit(module, session.texts[module].replace(old, new))
        text = session.texts["main.pietto"]
        assert text.count(before) == 1, before
        lines = text[: text.index(before) + len(before)].split("\n")
        place = {"line": len(lines) - 1, "character": len(lines[-1])}
        shown, _ = session.names("main.pietto", place)
        return shown and shown.split("\n")[0]

    total, name = "n_name\n        orders.", "select:\n        customer.nation."
    path = "select:\n        customer."
    measure = "measure order_total: Decimal(34, 2) = sum(o_totalprice)"
    assert answer(total) == measure
    assert answer(name) == "field n_name: Text | None"
    assert str(answer(path)).startswith("path nation: ")
    # How the query computes a measure rests on more than the measure: no line says it.
    text = session.texts["main.pietto"]
    place = spot(text, "        orders.order_total", "order_total")
    assert session.names("main.pietto", place)[0] == measure
    # What each of them is read through.
    for edit, stands in [
        (("order_total = sum(o_totalprice)", "order_total = max(o_totalprice)"), name),
        (
            (
                "nation = nation on CustomerNation(customer, nation)",
                "nation = orders on",
            ),
            total,
        ),
        (
            ("c.c_nationkey == n.n_nationkey", "c.c_custkey == n.n_nationkey"),
            total,
        ),
        (("nation_key = unique(n_nationkey)", "nation_key = unique(n_name)"), total),
        (("n_name: Text", "n_name: Int"), total),
        (("o_totalprice: Decimal(15, 2)", "o_totalprice: Decimal(12, 2)"), name),
    ]:
        answers = {before: answer(before, *edit) for before in (total, name, path)}
        assert answers[stands], (edit, answers)
        assert not all(answers.values()), edit
        if stands == total:
            assert answers[path] is None, edit
    # Another member is none of their business, and a new one of the name is.
    other = ("line_count = count()", "line_count = count_distinct(l_linenumber)")
    assert answer(total, *other) == measure
    assert (
        answer(total, "avg_order = ", "o_totals = count()\n    avg_order = ") == measure
    )
    assert session.finish() == 0


def test_an_earlier_answer_says_what_its_statements_say(tmp_path: Path) -> None:
    """A path rests on the filters that make a key, a model on its members, and an output beside a
    model says nothing of the fields behind it."""

    text = (
        "shape Row:\n    id: Int\n    kind: Int\n    row_key = unique(id, kind)\n\n"
        'source rows: Row = postgres.table("rows")\n\n'
        "table firsts:\n    from rows\n    where kind == 1\n    select id, kind\n\n"
        "model rows:\n    first = firsts on first.id == rows.id\n    n = sum(id)\n\n"
        "query q:\n    from rows\n    group by first.kind\n    select:\n"
        "        first.kind\n        m = n + 1\n"
    )
    broken = text + "\nquery broken:\n    from\n"
    path = "path first: table firsts, at most one per rows row ((id)); optional, its fields may be None"
    model = "model rows: source rows; keys row_key(id, kind)"
    session = Editing(tmp_path)

    def answers(after: str) -> list[str | None]:
        assert session.edit("main.pietto", text) == []
        session.edit("main.pietto", broken)
        session.edit("main.pietto", after)
        found = [
            session.names("main.pietto", spot(after, *place))[0]
            for place in [
                ("        first.kind", "first"),
                ("model rows:", "rows"),
                ("m = n", "m"),
            ]
        ]
        return [shown and shown.split("\n")[0] for shown in found[:2]] + found[2:]

    assert session.edit("main.pietto", text) == []
    shown, _ = session.names("main.pietto", spot(text, "m = n", "m"))
    assert shown == "output m: Int\nreads: rows.id"
    assert answers(broken) == [path, model, "output m: Int"]
    assert answers(broken.replace("kind == 1", "kind > 1"))[0] is None
    counted = broken.replace("n = sum(id)", "n = max(kind)")
    assert answers(counted) == [path, None, None]
    assert session.finish() == 0


def test_a_path_that_reads_itself_ends_no_session(tmp_path: Path) -> None:
    """The walk over a model's words ends where the check refuses the model."""

    session = over_models(tmp_path, True)
    models = session.texts["models.pietto"]
    path = "customer = customer on OrderCustomer(orders, customer)"
    for condition in ("orders.customer == customer.c_custkey", "orders.lines == lines"):
        assert models.count(path) == 1
        looped = models.replace(path, f"customer = customer on {condition}")
        assert session.edit("models.pietto", looped) != []
    assert session.edit("models.pietto", models) == []
    assert session.finish() == 0


def test_a_long_chain_of_members_ends_no_session(tmp_path: Path) -> None:
    """Each reads the one before it twice, and the walk follows none of them."""

    session = over_models(tmp_path, True)
    models, head = session.texts["models.pietto"], "model orders:\n"
    assert models.count(head) == 1
    chain = "".join(f"    d{n} = d{n - 1} + d{n - 1}\n" for n in range(1, 60))
    chained = models.replace(head, f"{head}    d0 = o_custkey\n{chain}")
    check = "\ncheck deep:\n    from orders\n    ensure d59 > 0\n"
    assert session.edit("models.pietto", chained) == ["PIE-S2399"]
    assert "PIE-S2399" in session.edit("models.pietto", chained + check)
    assert session.edit("models.pietto", models) == []
    assert session.finish() == 0


@pytest.mark.parametrize("reader", ["query", "check", "model"])
def test_a_table_keeps_its_names_where_a_member_leads_to_it_first(
    tmp_path: Path, reader: str
) -> None:
    """The module that reads the member comes before the one that declares the table."""

    tables = """shape Row:
    id: Int
    a: Int
    row_key = unique(id)

source rows: Row = postgres.table("app.rows")

table large:
    from rows
    where a > 1
    select:
        id
        big = a + 1

export source rows, table large
"""
    models = """from "tables.pietto" import source rows, table large

model rows:
    twice = found + found
    found = other.big
    other = large on rows.id == other.id
"""
    models += {
        "query": "\nquery first:\n    from rows\n    select found\n",
        "check": "\ncheck first:\n    from rows\n    ensure found > 0\n",
        "model": "",
    }[reader]
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    texts = {"models.pietto": models, "tables.pietto": tables}
    for name, text in texts.items():
        (tmp_path / name).write_text(text, encoding="utf-8")
    session = Editing(tmp_path, tmp_path)
    for name, text in texts.items():
        assert session.edit(name, text) == []
    for line, word, shown, target in [
        ("where a > 1", "a", "field a: Int", "a: Int"),
        ("big = a + 1", "big", "output big: Int\nreads: rows.a", "big = a + 1"),
    ]:
        found = session.names("tables.pietto", spot(tables, line, word))
        assert found == (shown, f"tables.pietto: {target}")
    assert session.finish() == 0


def test_an_error_in_another_model_takes_no_member_away(tmp_path: Path) -> None:
    """What the check proves of the models ends with it; their names, types and members do not."""

    (tmp_path / "other.pietto").write_text("most: Int = 1\n", encoding="utf-8")
    session = over_models(tmp_path, True)
    main = session.texts["main.pietto"]
    place = spot(main, "        orders.order_total", "order_total")
    step = spot(main, "        orders.order_total", "orders")
    row = "n_name\n        orders."
    known = session.offers("main.pietto", row)
    assert ("order_total", "measure Decimal(34, 2)") in known
    # An error of a query ends no proof.
    query = "query broken:\n    from nowhere\n    select id\n"
    assert session.edit("other.pietto", query) == ["PIE-S2301"]
    shown, _ = session.names("main.pietto", place)
    assert shown and shown.startswith("measure order_total: Decimal(34, 2) = ")
    broken = (
        "shape Row:\n    id: Int\n\n"
        'source rows: Row = postgres.table("rows")\n\n'
        "model rows:\n    n = sum(gone)\n"
    )
    assert session.edit("other.pietto", broken) == ["PIE-S2102"]
    shown, target = session.names("main.pietto", place)
    assert shown and shown.split("\n")[0].startswith(
        "member order_total of model orders"
    )
    assert target == "models.pietto: order_total = sum(o_totalprice)"
    assert session.offers("main.pietto", row) == known
    # Another query, typed meanwhile, has them too.
    added = main + "\nquery added:\n    from orders\n    select orders."
    assert session.edit("main.pietto", added) != []
    assert session.offers("main.pietto", "    select orders.") == known
    # A name that stands for another model has none of them, and has them again with its own.
    query = "\n\nquery q:\n    from orders\n    select one = {}\n"
    for item, own in [
        ("model lineitem as orders", False),
        ("model orders as own, source customer as orders", False),
        ("model orders", True),
    ]:
        module = f'from "models.pietto" import ({item})'
        assert session.edit("main.pietto", module + query.format("1")) == [], item
        assert session.edit("main.pietto", module + query.format("orders.")) != []
        found = session.offers("main.pietto", "one = orders.")
        assert (("order_total", "measure Decimal(34, 2)") in found) == own, item
        assert (("lines", "path to source lineitem") in found) == own, item
    assert session.edit("main.pietto", main) == []
    assert session.edit("other.pietto", "most: Int = 1\n") == []
    shown, _ = session.names("main.pietto", place)
    assert shown and shown.startswith("measure order_total: Decimal(34, 2) = ")
    shown, _ = session.names("main.pietto", step)
    assert shown and shown.startswith("source orders\n")
    assert session.finish() == 0


@pytest.mark.parametrize("project", [False, True], ids=["file", "project"])
def test_a_refused_aggregate_is_repaired_by_its_measure(
    tmp_path: Path, project: bool
) -> None:
    session = over_models(tmp_path, project)
    main = session.texts["main.pietto"]
    code = "PIE-S2333" if project else "PIE-S2381"
    query = (
        "\nquery told:\n    from orders\n    inner join lineitem on "
        "l_orderkey == o_orderkey\n    group by o_custkey\n    select:\n"
        "        o_custkey\n        x = {}\n"
    )
    for written, read in [
        ("sum(orders.o_totalprice)", "orders.order_total"),
        ("1 + sum(o_totalprice)", "1 + orders.order_total"),
    ]:
        assert session.edit("main.pietto", main + query.format(written)) == [code]
        repairs = session.repairs("main.pietto")
        title, repaired = next(iter(repairs.items()))
        assert title == "Read orders.order_total"
        assert repaired == main + query.format(read)
        assert session.edit("main.pietto", repaired) == []
    # A `count()` beside a path to many rows.
    paths = (
        "\nquery counted:\n    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        n = {}\n"
    )
    assert session.edit("main.pietto", main + paths.format("count()")) == [code]
    repairs = session.repairs("main.pietto")
    assert repairs["Read orders.order_count"] == main + paths.format(
        "orders.order_count"
    )
    assert session.edit("main.pietto", repairs["Read orders.order_count"]) == []
    # The condition of a data rule reads a measure only as an output of the body.
    rule = "\ncheck several:\n    from orders\n    group by lines.l_shipmode\n"
    for body, title in [
        ("    ensure count() > 1\n", None),
        ("    select n = count()\n    ensure n > 1\n", "Read orders.order_count"),
    ]:
        assert session.edit("main.pietto", main + rule + body) == [code]
        repairs = session.repairs("main.pietto")
        assert [name for name in repairs if name.startswith("Read ")] == (
            [title] if title else []
        )
    assert session.edit("main.pietto", repairs["Read orders.order_count"]) == []
    # Two measures of one text are a choice, which no edit makes.
    module = "models.pietto" if project else "main.pietto"
    twice = "order_total = sum(o_totalprice)"
    text = session.texts["models.pietto"] if project else main
    text = text.replace(twice, f"{twice}\n    gross = sum(o_totalprice)")
    again = query.format("sum(o_totalprice)")
    assert session.edit(module, text if project else text + again) == (
        [] if project else [code]
    )
    if project:
        assert session.edit("main.pietto", main + again) == [code]
    assert not [
        title for title in session.repairs("main.pietto") if title.startswith("Read ")
    ]
    assert session.finish() == 0


def test_functions_show_the_row_of_the_language_page(tmp_path: Path) -> None:
    """The hover of a function is its row of docs/language.md#function-table."""

    page = Path(__file__).parents[1] / "docs" / "language.md"
    section = page.read_text(encoding="utf-8").split("\n### Function table\n")[1]
    rows = dict[str, str]()
    for line in section.split("\n## ")[0].splitlines():
        if line.startswith("| `"):
            forms, gives = line.replace("\\|", "¦").strip("| ").split(" | ")
            shown = [form.strip("`") for form in forms.split("<br>")] + [gives]
            rows[shown[0].split("(")[0]] = "\n".join(shown).replace("¦", "|")
    # The two tests are called as their forms stand there: `all` takes `group` alone.
    test_any, test_all = (
        rows[name]
        .split(" -> ")[0]
        .replace("condition", "row.id > 1")
        .replace("relation", "paid")
        for name in ("any", "all")
    )
    calls = {
        "abs": "abs(id)",
        "coalesce": "coalesce(name, state)",
        "len": "len(state)",
        "round": "round(amount, 1)",
        "Text": "Text(id)",
        "year": "year(placed)",
        "lag": "lag(id) window(order by id)",
    }
    text = (
        "shape Order:\n    id: Int\n    name: Text | None\n    state: Text\n"
        "    amount: Decimal(9, 3)\n    placed: Date\n    key = unique(id)\n\n"
        'source orders: Order = postgres.table("shop.orders")\n\n'
        'source paid: Order = postgres.table("shop.paid")\n\n'
        f"query q:\n    from orders\n    where {test_any}\n    select:\n"
        + "".join(f"        of_{name} = {call}\n" for name, call in calls.items())
        + "\nquery g:\n    from orders\n    group by state\n"
        f"    select state, of_all = {test_all}\n"
    )
    session = Editing(tmp_path)
    assert session.edit("q.pietto", text) == []
    # A test over a relation is a call of `any` too.
    lines = {name: f"of_{name} =" for name in [*calls, "all"]} | {"any": "where any("}
    for name, line in lines.items():
        place = spot(text, line, f" {name}(")
        place["character"] += 1
        shown, target = session.names("q.pietto", place)
        # A Decimal result adds how it is held.
        assert (shown and shown.split("\nhere: ")[0], target) == (rows[name], None)
    assert session.finish() == 0


def test_a_file_that_does_not_check_keeps_the_answers_of_its_words(
    tmp_path: Path,
) -> None:
    clauses_project(tmp_path)
    session = Editing(tmp_path, tmp_path)
    for name, text in CLAUSES.items():
        assert session.edit(name, text) == []
    main = CLAUSES["main.pietto"]

    def at(line: str, word: str) -> tuple[str | None, str | None]:
        shown, target = session.names(
            "main.pietto", spot(session.texts["main.pietto"], line, word)
        )
        return shown and shown.split("\n")[0], target

    # A misspelled field, then a comment above it that moves everything.
    typo = main.replace("where share > 1", "where shaer > 1")
    assert session.edit("main.pietto", typo) == ["PIE-S2102"]
    typo = typo.replace("query joined", "# moved\n\nquery joined")
    assert session.edit("main.pietto", typo) == ["PIE-S2102"]
    assert at("where shaer", "shaer") == (None, None)
    assert at("buyer = c.name", "name") == (
        "field name: Text | None",
        "models.pietto: name: Text | None",
    )
    assert at("having", "total") == (
        "output total: Decimal(31, 2)",
        "main.pietto: total = sum(amount)",
    )
    # A statement that does not parse.
    broken = typo.replace("    having total > 7", "    having total >")
    assert session.edit("main.pietto", broken) == ["PIE-P1000"]
    assert at("having", "total") == (
        "output total: Decimal(31, 2)",
        "main.pietto: total = sum(amount)",
    )
    assert at("group by", "customer_id")[1] == "main.pietto: customer_id"
    # A declaration that an edit touched is no place to go to, and its type is unknown.
    renamed = broken.replace("total = sum(amount)", "totals = sum(amount)")
    session.edit("main.pietto", renamed)
    assert at("having", "total") == (None, None)
    assert at("totals = sum", "totals") == (None, None)
    # The other module moves the field, then loses it.
    models = CLAUSES["models.pietto"]
    session.edit(
        "models.pietto", models.replace("shape Customer:", "\n\nshape Customer:")
    )
    assert at("buyer = c.name", "name")[1] == "models.pietto: name: Text | None"
    session.edit("models.pietto", models.replace("    name: Text | None\n", ""))
    assert at("buyer = c.name", "name") == (None, None)
    # The file checks again: its answers are the new ones.
    session.edit("models.pietto", models)
    assert session.edit("main.pietto", main.replace("total", "sums")) == []
    assert at("having", "sums")[1] == "main.pietto: sums = sum(amount)"
    # Closed and opened again, a file that does not check has no earlier answer.
    session.send(closed((tmp_path / "main.pietto").as_uri()))
    del session.texts["main.pietto"]
    session.edit("main.pietto", broken)
    assert at("having", "total") == (None, None)
    assert session.finish() == 0


def test_an_earlier_answer_holds_while_what_it_was_read_through_stands(
    tmp_path: Path,
) -> None:
    clauses_project(tmp_path)
    session = Editing(tmp_path, tmp_path)
    for name, text in CLAUSES.items():
        assert session.edit(name, text) == []
    models = CLAUSES["models.pietto"]
    broken = CLAUSES["main.pietto"].replace("    limit most", "    limit")
    joined = "    where share > 1\n    select:\n        orders."
    early = 'table early:\n    from orders\n    where state == "early"\n    select '
    named = joined + "id\n        buyer = c."
    total = "        customer_id\n        total = sum("

    def answer(text: str, before: str) -> tuple[str | None, str | None]:
        """The answers at the word after ``before`` in a text that does not check."""

        assert text.count(before) == 1
        # One edit is one range of text: each text comes from the one that checked.
        session.edit("main.pietto", CLAUSES["main.pietto"])
        assert session.edit("main.pietto", text) != []
        lines = text[: text.index(before) + len(before)].split("\n")
        place = {"line": len(lines) - 1, "character": len(lines[-1])}
        shown, target = session.names("main.pietto", place)
        return shown and shown.split("\n")[0], target

    none = (None, None)
    key = ("field id: Int", "models.pietto: id: Int")
    assert answer(broken, joined) == answer(broken, early) == key
    assert answer(broken, named)[0] == "field name: Text | None"
    assert answer(broken, total)[0] == "field amount: Money (Decimal(12, 2))"
    # The row before the dot, a FROM, the row `let` behind a name, and the relation that is read.
    row = joined.replace("orders.", "c.")
    assert answer(broken.replace(joined, row), row) == none
    other = early.replace("orders", "customers")
    assert answer(broken.replace(early, other), other) == none
    assert answer(broken.replace(early, other), joined) == key
    rows = (
        "let c = customers\n    from orders\n    left",
        "let c = orders\n    from orders\n    left",
    )
    assert answer(broken.replace(*rows), named) == none
    big = (
        "            customer_id\n            amount\n",
        "            customer_id\n            amount = id\n",
    )
    assert answer(broken.replace(*big), total) == none
    # The type of a nested result lists the columns of its rows: `query nested` selects an `id` too.
    rows = ("            id\n            placed\n", "            placed\n")
    assert str(answer(broken, "unnest(nested.")[0]).startswith(
        "field bought: list of (id"
    )
    assert answer(broken.replace(*rows), "unnest(nested.")[0] is None
    # The declarations of another module.
    for edited in [
        ("orders: Order", "orders: Customer"),
        ("    id: Int\n    customer_id", "    id: Text\n    customer_id"),
    ]:
        assert models.count(edited[0]) == 1
        session.edit("models.pietto", models.replace(*edited) + "\nquery broken:\n")
        assert answer(broken, joined) == none, edited
        assert answer(broken, named)[0] == "field name: Text | None"
    # Another shape's `id` stands where the shape of `orders` wrote its own.
    other = models.replace("shape Customer:", "shape Old:").replace(
        "shape Order:", "shape Customer:"
    )
    session.edit("models.pietto", other.replace("shape Old:", "shape Order:"))
    assert answer(broken, joined)[1] is None
    session.edit("models.pietto", models)
    assert answer(broken, joined) == key
    assert session.finish() == 0


PLACES = """type Key = Int

enum Status:
    active
    closed

shape Customer:
    id: Key
    name: Text | None

shape Person:
    age: Int
    name: Text

shape Order:
    id: Key
    customer_id: Int | None
    status: Status
    order_key = unique(id)

shape More:
    id: Int
    customer_id: Int

source guests: Customer = postgres.table("shop.guests")
source sales: Order = postgres.table("shop.sales")
source more: More = postgres.table("shop.more")
source customers: Customer = postgres.table("shop.customers")
source regions: Customer = postgres.table("shop.regions")
source people: Person = postgres.table("shop.people")
source orders: Order = postgres.table("shop.orders")

query tested:
    from orders
    where any(name == "a" for c in guests)
    select id

query summed:
    from sales
    select:
        top = sum(o.customer_id for o in group if o.id > 1)

query joined:
    from orders
    inner join customers on orders.customer_id == customers.id
    left join regions on orders.customer_id == regions.id
    select:
        orders.id
        buyer = customers.name

query after:
    from joined
    where id > 2
    select id

query nested:
    let big:
        from orders
        select id
    let small:
        from customers
        select id  # a customer
    let other = small
    from big
    left join other on big.id == other.id
    where big.id > 3
    select big.id

query alike:
    let low:
        from orders
        where id < 5
        select id
    let high:
        from orders
        where id > 6
        select id  # of high
    from low
    where exists high and id > 7
    select id

query doubled:
    from orders
    let twice = id * 2
    where twice > 4
    select id

query valued:
    let first:
        from orders
        let net = customer_id
        where net > 8
        select id
    let second:
        from orders
        let net = id
        where net > 9
        select id
    from orders
    where exists first and exists second
    select id

query paired:
    from orders
    let both = any(p.name == "a" for p in guests) and any(p.name == "b" for p in people)
    select id, both

query called:
    from orders
    left join people on orders.id == people.age
    select x = coalesce(customer_id, age, 3)

change prepare:
    create table notes:
        number: Int
    create table marks:
        number: Int | None
    update notes:
        set number = 1
        where number == 2
    update marks:
        set number = 3
        where number == 4
"""


@pytest.mark.parametrize(
    ("line", "word", "edits"),
    [
        # A column of a row that `for` names, without a dot and of a row of `group`.
        ("where any", "name", [("c in guests)", "c in people)")]),
        ("where any", "name", [("guests: Customer", "guests: Person")]),
        ("where any", "name", [("name: Text | None", "name: Text")]),
        (
            "top = sum",
            "id > 1",
            [("summed:\n    from sales", "summed:\n    from more")],
        ),
        ("top = sum", "customer_id", [("customer_id: Int | None", "customer_id: Int")]),
        ("top = sum", "id > 1", [("sales: Order", "sales: More")]),
        # The members of an enum, and the JOINs before a JOIN and in the relation behind.
        ("status: Status", "Status", [("active\n    closed", "closed\n    active")]),
        (
            "left join regions",
            "customer_id",
            [
                (
                    "    inner join customers on orders.customer_id == customers.id\n",
                    "",
                ),
                (
                    " == regions.id\n",
                    " == regions.id\n"
                    "    inner join customers on orders.customer_id == customers.id\n",
                ),
            ],
        ),
        (
            "where id > 2",
            "id",
            [
                (
                    " == regions.id\n",
                    " == regions.id\n    full join people on orders.id == people.age\n",
                )
            ],
        ),
        # The declaration around a word, and the relation around a statement.
        (
            "unique(id)",
            "id",
            [("    order_key", "shape Item:\n    id: Key  # an item\n    order_key")],
        ),
        (
            "where twice",
            "twice",
            [
                (
                    "    where twice",
                    "    select id\n\nquery split:\n    from orders\n"
                    "    let twice = id * 2  # again\n    where twice",
                )
            ],
        ),
        (
            "where big.id",
            "id",
            [
                ("let big:", "let old:"),
                ("let small:", "let big:"),
                ("let old:", "let small:"),
            ],
        ),
        (
            "where exists high",
            "id",
            [
                ("let low:", "let old:"),
                ("let high:", "let low:"),
                ("let old:", "let high:"),
            ],
        ),
        # Two relation `let`s that each hold a row `let` of one name.
        *[
            (
                line,
                "net",
                [
                    ("let net = customer_id", "let net = state"),
                    ("let net = id", "let net = customer_id"),
                    ("let net = state", "let net = id"),
                ],
            )
            for line in ["where net > 8", "where net > 9"]
        ],
        # Two rows of one name in a line.
        (
            "let both",
            "name",
            [
                ("p in guests)", "p in regions)"),
                ("p in people)", "p in guests)"),
                ("p in regions)", "p in people)"),
            ],
        ),
        # Two tables of a `change`, and the statements that name them.
        *[
            (
                "where number == 4",
                "number",
                [
                    (f"{verb} notes:", f"{verb} others:"),
                    (f"{verb} marks:", f"{verb} notes:"),
                    (f"{verb} others:", f"{verb} marks:"),
                ],
            )
            for verb in ["create table", "update"]
        ],
        # An argument between two commas is no output.
        (
            "customer_id, age,",
            "age",
            [
                ("x = coalesce(customer_id", "customer_id"),
                ("age, 3)", "age, status"),
            ],
        ),
        # The first declaration, which a byte order mark can precede.
        ("where id > 2", "id", [("type Key = Int", "type Key = Float")]),
    ],
)
def test_an_earlier_answer_rests_on_the_place_of_each_statement(
    tmp_path: Path, line: str, word: str, edits: list[tuple[str, str]]
) -> None:
    """Beside another error an answer is that of the text without the error, or none."""

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    broken = "\nquery broken:\n    from \n"
    for mark in ["", "\ufeff"]:
        text = mark + PLACES
        # Only a file on disk is a module, and only a module admits `exists` over a `let`.
        (tmp_path / "main.pietto").write_text(text, encoding="utf-8")
        session = Editing(tmp_path, tmp_path)
        assert session.edit("main.pietto", text) == []
        was = session.names("main.pietto", spot(text, line, word))
        assert session.edit("main.pietto", text + broken) != []
        for edit in edits:
            assert text.count(edit[0]) == 1, edit
            text = text.replace(*edit)
            session.edit("main.pietto", text + broken)
        place = spot(text, line, word)
        shown, target = session.names("main.pietto", place)
        assert session.edit("main.pietto", text) == []
        true = session.names("main.pietto", place)
        assert true != was
        assert shown in (None, true[0]) and target in (None, true[1])
        assert session.finish() == 0


def test_an_earlier_answer_ends_where_a_new_name_hides_it(tmp_path: Path) -> None:
    """The columns of a source without a shape are unknown, so a `let` can take any name."""

    text = (
        'source items = postgres.table("items")\n\nquery q:\n    from items\n'
        "    select:\n        id\n        price\n    qualify:\n        price < id\n"
        "    order by price\n\nquery r:\n    from q\n    where id > 1\n    select id\n"
    )
    session = Editing(tmp_path)
    assert session.edit("q.pietto", text) == ["PIE-S2303"]
    places = [("price < id", "id"), ("where id", "id")]
    was = [session.names("q.pietto", spot(text, *place)) for place in places]
    broken = "\nquery broken:\n    from \n"
    session.edit("q.pietto", text + broken)
    text = text.replace("    from items\n", "    from items\n    let id = 1\n")
    session.edit("q.pietto", text + broken)
    for place in places:
        assert session.names("q.pietto", spot(text, *place)) == (None, None)
    assert session.edit("q.pietto", text) == ["PIE-S2303"]
    true = [session.names("q.pietto", spot(text, *place)) for place in places]
    assert all(old != new for old, new in zip(was, true, strict=True))
    assert session.finish() == 0


def test_an_earlier_answer_leaves_out_the_digits_of_a_call(tmp_path: Path) -> None:
    """The digits are those of the values that the call was given, which an edit can change."""

    text = (
        "shape Order:\n    price: Decimal(10, 2)\n\n"
        'source orders: Order = postgres.table("orders")\n\n'
        "query q:\n    from orders\n    select:\n        mean = avg(price)\n"
    )
    session = Editing(tmp_path)
    assert session.edit("q.pietto", text) == []
    place = spot(text, "mean = avg", "avg")
    was, _ = session.names("q.pietto", place)
    assert was is not None and "\nhere: Decimal(" in was
    broken = "\nquery broken:\n    from \n"
    session.edit("q.pietto", text + broken)
    text = text.replace("Decimal(10, 2)", "Decimal(12, 2)")
    session.edit("q.pietto", text + broken)
    assert session.names("q.pietto", place) == (was.split("\nhere: ")[0], None)
    assert session.edit("q.pietto", text) == []
    true, _ = session.names("q.pietto", place)
    assert true is not None and "\nhere: Decimal(" in true and true != was
    assert session.finish() == 0


def test_a_value_that_can_be_missing_says_so(tmp_path: Path) -> None:
    """A type names None, or says that the check cannot tell, in a file and in a project."""

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    text = (
        "shape Order:\n    id: Int\n    customer_id: Int | None\n    code: Text\n\n"
        'source orders: Order = postgres.table("shop.orders")\n\n'
        "query q:\n    from orders\n    let next = customer_id + 1\n    where id > 0\n"
        "    select:\n        id\n        customer_id\n        next\n"
        "        same = customer_id == 1\n        more = id + 1\n"
        '        odd = matches(code, "a")\n'
    )
    unknown = "(nullability unknown)"
    for roots in [(), (tmp_path,)]:
        session = Editing(tmp_path, *roots)
        assert session.edit("q.pietto", text) == []
        for line, word, shown in [
            ("let next", "next", "let next: Int | None"),
            (
                "same =",
                "same",
                "output same: Bool | None\nreads: orders.customer_id",
            ),
            ("more =", "more", "output more: Int\nreads: orders.id"),
            ("odd =", "odd", f"output odd: Bool {unknown}\nreads: orders.code"),
            ("let next", "customer_id", "field customer_id: Int | None"),
        ]:
            assert session.names("q.pietto", spot(text, line, word))[0] == shown
        relation, _ = session.names("q.pietto", spot(text, "query q", "q:"))
        assert relation is not None and relation.split("\n")[1:7] == [
            "  id: Int",
            "  customer_id: Int | None",
            "  next: Int | None",
            "  same: Bool | None",
            "  more: Int",
            f"  odd: Bool {unknown}",
        ]
        assert ("next", "Int | None") in session.offers("q.pietto", "where id")
        # A total leaves out its key, as the type of the output says.
        totals = text[: text.index("query q")] + (
            "query q:\n    from orders\n    let label = code\n    let kept = id\n"
            "    let share = 2.0 / 3\n    group by kept, rollup(label)\n    select:\n"
            "        label\n        kept\n        shown = label\n"
            "        all_label = grouping(label)\n        part = round(share * count(), 2)\n"
        )
        assert session.edit("q.pietto", totals) == []
        for line, word, shown in [
            ("let label", "label", "let label: Text"),
            ("        label", "label", "let label: Text | None"),
            ("shown =", "label", "let label: Text | None"),
            ("        kept", "kept", "let kept: Int"),
            # The check does not see that `part` is never None. No total leaves the constant out.
            ("part =", "share", "let share: Decimal(12, 12)"),
        ]:
            found = session.names("q.pietto", spot(totals, line, word))[0]
            assert (found or "").split("\n")[0] == shown
        assert session.finish() == 0


def test_an_import_from_a_broken_module_answers_from_the_last_good_analysis(
    tmp_path: Path,
) -> None:
    clauses_project(tmp_path)
    session = Editing(tmp_path, tmp_path)
    for name, text in CLAUSES.items():
        assert session.edit(name, text) == []
    main, models = CLAUSES["main.pietto"], CLAUSES["models.pietto"]
    session.edit("models.pietto", models + "\nquery broken:\n    from nowhere\n")
    place = spot(main, "from nested", "nested")
    assert (session.names("main.pietto", place)[0] or "").startswith("query nested\n")
    assert session.names("main.pietto", spot(main, "let recent", "placed")) == (
        "field placed: Date",
        "models.pietto: placed: Date",
    )
    assert session.finish() == 0


def test_completion_offers_the_names_that_the_place_can_read(tmp_path: Path) -> None:
    clauses_project(tmp_path)
    session = Editing(tmp_path, tmp_path)
    for name, text in CLAUSES.items():
        assert session.edit(name, text) == []
    main = CLAUSES["main.pietto"]
    optional = [("id", "Int | None"), ("name", "Text | None")]
    # A misspelled word and an unfinished line hide nothing.
    typed = main.replace("where share > 1", "where shaer > c.")
    assert session.edit("main.pietto", typed) == ["PIE-P1000"]
    assert session.offers("main.pietto", "where shaer > c.") == optional
    found = session.offers("main.pietto", "where sha")
    for name in [
        ("customer_id", "Int | None"),
        ("amount", "Money (Decimal(12, 2))"),
        ("orders.id", "Int"),
        ("c.id", "Int | None"),
        ("c", "row of source customers"),
        ("least", "Int"),
        ("share", "Decimal(13, 2)"),
        ("twice", "def doubled(value: Decimal) -> Decimal"),
        ("most", "constant most: Int = 10"),
        ("late", "table late"),
    ]:
        assert name in found, name
    # A row of `group` has the columns of the input.
    group = "\nquery summed:\n    from early\n    select top = sum("
    session.edit("main.pietto", f"{main}{group}o. for o in group if o.id > 1)\n")
    assert session.offers("main.pietto", f"{group}o.") == [("id", "Int")]
    assert ("o", "row of table early") in session.offers("main.pietto", group)
    session.edit("main.pietto", typed)
    # Relations alone after `in`, and what the module exports after `import`.
    relations = "both called customers early expanded grouped joined late nested orders"
    offered = {label for label, _ in session.offers("main.pietto", "and id not in ")}
    assert offered == set(relations.split())
    exported = session.offers("main.pietto", "import (relationship Buyer, def ")
    assert exported == [("doubled", "def doubled(value: Decimal) -> Decimal")]
    # The rest of the list is the vocabulary, but after a dot nothing else stands.
    position = spot(typed, "where shaer", "c.")
    position["character"] += 2
    whole = session.ask("completion", "main.pietto", position)
    assert [item["label"] for item in whole] == ["id", "name"]
    assert [item["kind"] for item in whole] == [5, 5]
    position = spot(typed, "where shaer", "shaer")
    labels = [
        item["label"] for item in session.ask("completion", "main.pietto", position)
    ]
    assert {"where", "count", "Decimal"} <= set(labels)
    # The clauses after `select` read its outputs, and a check block its `let`s.
    for typed, before, name in [
        ("having total > 7", "having to", ("total", "Decimal(31, 2)")),
        ("order by total desc", "order by to", ("total", "Decimal(31, 2)")),
        ("qualify place == 1", "qualify pl", ("place", "Int")),
        ("ensure net > 0", "ensure ne", ("net", "Decimal(13, 2)")),
    ]:
        session.edit("main.pietto", main.replace(typed, before))
        assert name in session.offers("main.pietto", before)
    # A misspelled relation hides none of its columns.
    early = "table early:\n    from order\n    where "
    session.edit("main.pietto", main.replace(early.replace("order", "orders"), early))
    assert ("state", "Text") in session.offers("main.pietto", early)
    # A relation or a `let` with the name `group` is no group.
    tested = "\nquery tested:\n    from orders\n    where any("
    rest = 'g.name == "a" for g in group)\n    select id\n'
    # A relationship can have the name too, before the import of the relation.
    renamed = (
        main.replace("(shape Order,", "(shape Customer, shape Order,").replace(
            "source orders)", "source orders, source guests as group)", 1
        )
        + "\nrelationship group(o: Order, c: Customer):\n    o.customer_id == c.id\n"
    )
    models = CLAUSES["models.pietto"]
    guests = (
        '\nexport source guests\nsource guests: Customer = postgres.table("shop.g")\n'
    )
    assert session.edit("models.pietto", models + guests) == []
    let = tested.replace("    where", "    let group = customers\n    where")
    for text, name in [(renamed + tested, "guests"), (main + let, "customers")]:
        assert session.edit("main.pietto", text + rest) == []
        before = text[text.index("\nquery tested") :]
        session.edit("main.pietto", text + rest.replace("g.name", "g."))
        assert session.offers("main.pietto", f"{before}g.") == [
            ("id", "Int"),
            ("name", "Text | None"),
        ]
        row = ("g", f"row of source {name}")
        assert row in session.offers("main.pietto", before)
    assert session.finish() == 0


def test_completion_offers_a_walk_without_its_private_layers(tmp_path: Path) -> None:
    text = (
        "shape Edge:\n    src: Int\n    dst: Int\n\n"
        'source edges: Edge = postgres.table("edges")\n\n'
        "query reach:\n    let walk:\n        recursive union distinct:\n"
        "            anchor edges.src\n            step edges.src, edges.dst\n"
        "    from walk\n    select vertex\n"
    )
    session = Editing(tmp_path)
    assert session.edit("walk.pietto", text) == []
    assert session.offers("walk.pietto", "    from ") == [
        ("walk", "let walk"),
        ("edges", "source edges"),
    ]
    assert session.offers("walk.pietto", "    select ")[:2] == [
        ("vertex", "Int"),
        ("walk", "row of let walk"),
    ]
    for before in ("anchor edges.", "step edges.", "step edges.src, edges."):
        found = session.offers("walk.pietto", before)
        assert found == [("src", "Int"), ("dst", "Int")], before
    assert session.finish() == 0


def test_a_dot_that_reads_no_row_opens_no_list(tmp_path: Path) -> None:
    """The dot asks for completion wherever it is typed, also in a file that never checked."""

    query = "query other:\n    from orders\n"
    for good in [CLAUSES["models.pietto"], ""]:
        session = Editing(tmp_path)
        session.edit("q.pietto", good)
        for typed in [
            "    # Read the orders.",
            "    where id > 1  # As before.",
            "    where id > 1.",
            '    where state == "a.',
            '    where state == "a."',
        ]:
            text = f"{good}\n{query}{typed}"
            session.edit("q.pietto", text)
            place = {"line": text.count("\n"), "character": len(typed)}
            place["character"] -= typed.endswith('."')
            assert session.ask("completion", "q.pietto", place) == [], typed
        assert session.finish() == 0


class UnsavedEditor(ContractSession):
    """An editor whose Pietto documents are `*.pietto` files alone. It takes registrations,
    applies each edit to its own buffer of the contract and saves none. As one that starts the
    server through `wsl.exe`, it has the project at another path: it maps the URIs that it sends
    and receives, and no pattern. The standard client then also lets the change that comes with
    the open of a document overtake it."""

    def __init__(self, root: Path, accepts: bool = True) -> None:
        self.contract, self.accepts = root / "contract.json", accepts
        self.seen = PurePosixPath("/c:/shop/contract.json")
        self.buffer: str | None = None
        self.asked_for = False
        self.shown: int | None = None  # the version the server knows
        self.registrations: list[Message] = []
        capabilities = json.loads(json.dumps(EDITS_FILES))
        capabilities["textDocument"]["synchronization"] = {"dynamicRegistration": True}
        super().__init__(root, capabilities)

    def register(self, message: Message) -> None:
        if not self.accepts:
            self.send({"id": message["id"], "error": {"code": -32601, "message": "no"}})
            return
        # As the standard client, it answers before it sends a document that was open already.
        self.send({"id": message["id"], "result": None})
        for item in message["params"]["registrations"]:
            self.registrations.append(item)
            for document in item["registerOptions"]["documentSelector"]:
                self.asked_for |= self.seen.full_match(document["pattern"])
            if item["method"] == "textDocument/didOpen":
                self.show()

    def show(self) -> None:
        """Send the buffer's event if it is open and the server asked for it."""
        if self.buffer is None or not self.asked_for:
            return
        uri, self.shown = self.contract.as_uri(), (self.shown or 0) + 1
        self.send(
            opened(uri, self.buffer)
            if self.shown == 1
            else changed(uri, self.buffer, self.shown)
        )

    def apply(self, action: Message) -> list[str]:
        """Apply the action's edit to the buffer; the sources the contract then describes."""
        edit, uri = action["edit"], self.contract.as_uri()
        if "documentChanges" in edit:
            create, change = edit["documentChanges"]
            assert create == {"kind": "create", "uri": uri}
            self.contract.write_bytes(b"")  # An error when the file exists already.
            [one] = change["edits"]
        else:
            [one] = edit["changes"][uri]
        old = self.buffer
        if old is None:
            old = self.contract.read_text(encoding="utf-8")
        lines = old.split("\n")
        end = {"line": len(lines) - 1, "character": len(lines[-1])}
        assert one["range"] == {"start": {"line": 0, "character": 0}, "end": end}
        overtakes = self.buffer is None and self.asked_for
        self.buffer = one["newText"]
        if overtakes:
            self.shown = 2
            self.send(changed(uri, one["newText"], 2), opened(uri, old, 1))
        else:
            self.show()
        entries = json.loads(one["newText"])["sources"]
        return [entry["selector"]["name"] for entry in entries]


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_an_editor_drafts_each_entry_in_turn_without_a_save(
    tmp_path: Path, dialect: str
) -> None:
    root = contract_root(tmp_path, dialect)
    region, nation = (source_line(name, dialect) for name in ("region", "nation"))
    client = UnsavedEditor(root)
    [action] = client.actions(region)
    # The server asks for the events of files with the contract's path in any directory, since
    # only the editor knows where it has the project.
    assert [item["method"] for item in client.registrations] == [
        "textDocument/didOpen",
        "textDocument/didChange",
        "textDocument/didClose",
    ]
    options = [item["registerOptions"] for item in client.registrations]
    pattern = {"scheme": "file", "pattern": "**/contract.json"}
    assert [item["documentSelector"] for item in options] == [[pattern]] * 3
    assert options[1]["syncKind"] == 1
    assert client.apply(action) == ["region"]
    assert client.contract.read_bytes() == b""
    assert client.actions(region) == []
    [action] = client.actions(nation)
    assert action["title"] == "Draft the contract entry from catalog.json"
    assert client.apply(action) == ["region", "nation"]
    assert client.actions(nation) == []
    assert len(client.registrations) == 3
    # It publishes nothing for the contract, and the buffer is the file the command writes.
    assert publishes(client.received, client.contract.as_uri()) == []
    assert client.finish() == 0
    client.contract.unlink()
    run = contract.draft(root, dialect, "--from", root / "catalog.json", "--write")
    assert run.code == 0
    assert client.contract.read_text(encoding="utf-8") == client.buffer


def test_an_editor_edits_a_contract_that_was_open_before_the_first_request(
    tmp_path: Path,
) -> None:
    root, document = drafted_contract(tmp_path)
    nation = source_line("nation", "postgres")
    client = UnsavedEditor(root)
    # The disk has both entries, the unsaved buffer one, with a narrower range by hand.
    [entry, _] = document["sources"]
    entry["fields"][0]["representation"]["domain"]["max"] = "24"
    client.buffer = json.dumps({**document, "sources": [entry]}, indent=1)
    client.hover(nation, 0)  # Then only the registration holds the request back.
    [action] = client.actions(nation)
    assert client.apply(action) == ["region", "nation"]
    assert json.loads(client.buffer)["sources"][0] == entry
    assert client.finish() == 0


def test_an_editor_limits_the_unsaved_contract_before_trimming(tmp_path: Path) -> None:
    client = UnsavedEditor(contract_root(tmp_path, "postgres"))
    region = source_line("region", "postgres")
    client.buffer = " " * (2**20 + 1)
    assert client.actions(region) == []
    client.buffer = client.buffer[:-1]
    client.show()
    [action] = client.actions(region)
    assert client.apply(action) == ["region"]
    assert client.buffer is not None
    client.buffer = client.buffer.ljust(2**20 + 1)
    client.show()
    assert client.actions(source_line("nation", "postgres")) == []
    assert client.finish() == 0


def test_an_unsaved_contract_stands_in_for_a_file_that_does_not_read(
    tmp_path: Path,
) -> None:
    root, document = drafted_contract(tmp_path)
    good = (root / "contract.json").read_bytes()
    config = contract_config("postgres", "made/contract.json")
    (root / "pietto.toml").write_text(config, encoding="utf-8")
    nation = source_line("nation", "postgres")
    client = UnsavedEditor(root)
    client.contract = root / "made/contract.json"
    client.seen = PurePosixPath("/c:/shop/made/contract.json")
    client.buffer = json.dumps({**document, "sources": document["sources"][:1]})
    client.contract.parent.mkdir()
    [offered] = client.actions(nation)
    for saved in (good.ljust(2**20 + 1), b"\xff" + good, good):
        client.contract.write_bytes(saved)
        assert client.actions(nation) == [offered]
    # The buffer changes nothing about where the file lies: a link leads out of the project.
    for path in (client.contract, client.contract.parent):
        path.rename(tmp_path / path.name)
        path.symlink_to(tmp_path / path.name)
        assert client.actions(nation) == []
        path.unlink()
        (tmp_path / path.name).rename(path)
    assert client.actions(nation) == [offered]
    assert client.finish() == 0


def test_a_file_of_another_place_with_the_contracts_name(tmp_path: Path) -> None:
    root = contract_root(tmp_path, "postgres")
    region, nation = (source_line(name, "postgres") for name in ("region", "nation"))
    client = UnsavedEditor(root)
    [first] = client.actions(region)
    [_, change] = first["edit"]["documentChanges"]
    # The pattern matches these too. Neither is this project's contract, nor a Pietto source.
    others = [tmp_path / "other/contract.json", root / "more/contract.json"]
    for path in others:
        client.send(opened(path.as_uri(), change["edits"][0]["newText"]))
        assert client.actions(region) == [first]
    # Then `pietto.toml` names one of them. An editor opens a document once.
    config = contract_config("postgres", "more/contract.json")
    (root / "pietto.toml").write_text(config, encoding="utf-8")
    assert client.actions(region) == []
    [action] = client.actions(nation)
    assert list(action["edit"]["changes"]) == [others[1].as_uri()]
    assert [publishes(client.received, path.as_uri()) for path in others] == [[], []]
    assert client.finish() == 0


def test_a_shutdown_ends_the_registration(tmp_path: Path) -> None:
    client = UnsavedEditor(contract_root(tmp_path, "postgres"))
    start = {"line": 0, "character": 0}
    ask = notify(
        "textDocument/codeAction",
        textDocument={"uri": client.uri},
        range={"start": start, "end": start},
        context={"diagnostics": []},
    )
    client.send({"id": 7, **ask})
    while message := client.receive():
        if message.get("method") == "client/registerCapability":
            break
    assert message is not None
    client.send(SHUTDOWN, {"id": message["id"], "result": None})
    assert client.finish() == 0
    asked = [m for m in client.received if m.get("method", "").startswith("client/")]
    assert asked == [message]
    assert response(client.received, 7)["result"] == []


@pytest.mark.parametrize("accepts", [None, False, True], ids=["no", "refused", "mute"])
def test_a_client_that_hides_the_open_contract_gets_no_edit_of_an_empty_file(
    tmp_path: Path, accepts: bool | None
) -> None:
    root = contract_root(tmp_path, "postgres")
    region, nation = (source_line(name, "postgres") for name in ("region", "nation"))
    # The last one accepts the registration and then sends no event.
    client = ContractSession(root) if accepts is None else UnsavedEditor(root, accepts)
    [action] = client.actions(region)
    [_, change] = action["edit"]["documentChanges"]
    # `create` leaves an empty file until the user saves the text.
    path = root / "contract.json"
    path.write_bytes(b"")
    assert client.actions(nation) == []
    path.write_text(change["edits"][0]["newText"], encoding="utf-8")
    [action] = client.actions(nation)
    apply_edit(action["edit"], root)
    assert contract.check(root, root / "catalog.json").code == 0
    assert client.finish() == 0


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_an_editor_updates_each_entry_of_a_shape_that_two_sources_share(
    tmp_path: Path, dialect: str
) -> None:
    root = contract_root(tmp_path, dialect)
    main, snapshot = root / "main.pietto", root / "catalog.json"
    region = source_line("region", dialect)
    again = region.replace("source region:", "source again:")
    full = main.read_text(encoding="utf-8").replace(region, f"{region}\n{again}")
    # The contract is of a `Region` without `r_name`, which then joins the shape's middle.
    main.write_text(
        full.replace("    r_name: Text\n", "").replace("        r_name\n", ""),
        encoding="utf-8",
    )
    draft = ("--from", snapshot, "--write")
    assert contract.draft(root, dialect, *draft).code == 0
    outdated = (root / "contract.json").read_bytes()
    main.write_text(full, encoding="utf-8")
    assert contract.check(root, snapshot).code == 2
    client = ContractSession(root)
    [action] = client.actions(region)
    assert action["title"] == (
        "Update the contract entry; the contract does not read until these entries are "
        "repaired too: again"
    )
    left = json.loads(outdated)["sources"]
    updated = json.loads(apply_edit(action["edit"], root))["sources"]
    assert [updated[1], updated[2]] == [left[1], left[2]] and updated[0] != left[0]
    assert contract.check(root, snapshot).code == 2
    [action] = client.actions(again)
    assert action["title"] == "Update the contract entry"
    repaired = apply_edit(action["edit"], root)
    assert contract.check(root, snapshot).code == 0
    assert client.finish() == 0

    # The command has the same tolerance for the entries that it replaces, and only for them.
    (root / "contract.json").write_bytes(outdated)
    run = contract.draft(root, dialect, *draft, "--replace", "region")
    assert run.code == 2
    [error] = {(e["kind"], e["message"]) for e in run.json["errors"]}
    assert error == ("emission_selector", "Field ordinal 1 must be named r_name.")
    assert {e["path"].split("/")[1] for e in run.json["errors"]} == {"1"}
    both = ("--replace", "region", "--replace", "again")
    assert contract.draft(root, dialect, *draft, *both).code == 0
    assert (root / "contract.json").read_bytes() == repaired


def test_an_editor_repairs_an_entry_that_blocks_the_contract_without_a_lost_column(
    tmp_path: Path,
) -> None:
    root, document = drafted_contract(tmp_path)
    region = source_line("region", "postgres")

    def drift(document: Message) -> None:
        contract.relation(document, "public", "region")["columns"].pop()

    contract.write_snapshot(root, "postgres", drift)
    client = ContractSession(root)
    # The table lost `r_comment`. A new draft leaves the field out, which settles nothing while
    # the entry reads.
    assert client.actions(region) == []
    # The shape gains a field too, and the entry does not read.
    client.edit(
        client.text.replace("    r_name: Text\n", "    r_x: Int\n    r_name: Text\n", 1)
    )
    [action] = client.actions(region)
    assert action["title"] == (
        "Update the contract entry; contract check then finds contract_field_missing"
    )
    # A column that the entry chose by hand is kept even then.
    document["sources"][0]["fields"][2]["column"] = "r_remark"
    (root / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    assert client.actions(region) == []
    assert client.finish() == 0


def test_an_editor_helps_beside_the_entry_of_a_source_that_is_gone(
    tmp_path: Path,
) -> None:
    root, document = drafted_contract(tmp_path)
    document["sources"].reverse()
    del document["sources"][1]["scan"]  # `region`'s entry does not read either.
    path = root / "contract.json"
    path.write_text(json.dumps(document), encoding="utf-8")
    region, nation = (source_line(name, "postgres") for name in ("region", "nation"))
    client = ContractSession(root)
    land = nation.replace("source nation", "source land")
    client.edit(client.text.replace(nation, land))
    names = "; the contract does not read until these entries are repaired too: "
    [action] = client.actions(land)
    assert action["title"] == (
        f"Draft the contract entry from catalog.json{names}nation, region"
    )
    [action] = client.actions(region)
    assert action["title"] == f"Update the contract entry{names}nation"
    apply_edit(action["edit"], root)
    client.path.write_text(client.text, encoding="utf-8")
    assert contract.check(root, root / "catalog.json").code == 2
    # What the page says to do: delete the entry of the source that is gone.
    document = json.loads(path.read_text(encoding="utf-8"))
    assert document["sources"].pop(0)["selector"]["name"] == "nation"
    path.write_text(json.dumps(document), encoding="utf-8")
    assert contract.check(root, root / "catalog.json").code == 0
    assert client.actions(region) == []
    assert client.finish() == 0


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_an_editor_updates_an_entry_after_a_change_of_one_type(
    tmp_path: Path, dialect: str
) -> None:
    root = contract_root(tmp_path, dialect)
    snapshot = root / "catalog.json"
    assert contract.draft(root, dialect, "--from", snapshot, "--write").code == 0
    client = ContractSession(root)
    region = source_line("region", dialect)
    assert client.actions(region) == []
    client.edit(client.text.replace("r_comment: Text\n", "r_comment: Text | None\n", 1))
    client.path.write_text(client.text, encoding="utf-8")
    [action] = client.actions(region)
    assert action["title"] == "Update the contract entry"
    apply_edit(action["edit"], root)
    assert contract.check(root, snapshot).code == 0
    assert client.finish() == 0


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_an_editor_updates_an_entry_whose_connector_names_another_table(
    tmp_path: Path, dialect: str
) -> None:
    root = contract_root(tmp_path, dialect)

    def copy(document: Message) -> None:
        spaces = {"postgres": "public", "mysql": "tpch"}
        region = contract.relation(document, spaces.get(dialect, "main"), "region")
        document["relations"].append({**region, "name": "region_v2"})
        # The entry gives `r_name` a column that the other table does not have.
        region["columns"] = [
            {**c, "name": "R Name"} if c["name"] == "r_name" else c
            for c in region["columns"]
        ]

    snapshot = contract.write_snapshot(root, dialect, copy)
    assert contract.draft(root, dialect, "--from", snapshot, "--write").code == 0
    client = ContractSession(root)
    region = source_line("region", dialect)
    moved = region.replace('region")', 'region_v2")')
    client.edit(client.text.replace(region, moved))
    client.path.write_text(client.text, encoding="utf-8")
    actions = client.actions(moved)
    # A PostgreSQL or MySQL entry may name another relation than the connector does.
    if dialect in {"postgres", "mysql"}:
        assert actions == [] and contract.check(root, snapshot).code == 0
        # Also when the entry no longer reads. The command drafts it from the connector.
        client.edit(
            client.text.replace("    r_name: Text\n", "").replace(
                "        r_name\n", ""
            )
        )
        client.path.write_text(client.text, encoding="utf-8")
        assert client.actions(moved) == [] and contract.check(root, snapshot).code == 2
        replace = ("--from", snapshot, "--replace", "region", "--write")
        run = contract.draft(root, dialect, *replace)
        assert run.json["contract"]["sources"][0]["relation"]["name"] == "region_v2"
        assert contract.check(root, snapshot).code == 0
    else:
        assert contract.check(root, snapshot).code == 1
        [action] = actions
        assert action["title"] == "Update the contract entry"
        apply_edit(action["edit"], root)
        assert contract.check(root, snapshot).code == 0
    assert client.finish() == 0


NUMBERS = """shape Item:
    id: Int
    qty: Int
    exact: Decimal(12, 2)
    rate: Decimal(4, 3)
    maybe: Decimal(12, 2) | None
    f: Float

source items: Item = postgres.table("items")

"""


def selected(value: str) -> str:
    return f"query q:\n    from items\n    select v = {value}\n"


def grouped(value: str, having: str) -> str:
    return (
        "query q:\n    from items\n    group by id\n"
        f"    select id, v = {value}\n    having {having}\n"
    )


# Its body reads the argument twice.
TWICE = "def twice(x: Float | None) -> Float | None:\n    return x * x\n\n"
HALF_UP = 'Write "half_away_from_zero"'
# The code, what stands after NUMBERS, and that text again with each repair, by its title.
NUMBER_REPAIRS: list[tuple[str, str, dict[str, str]]] = [
    *(
        (
            "PIE-S2105",
            selected(value),
            {f"Write {title or repaired}": selected(repaired)},
        )
        for value, repaired, title in (
            ("qty * 0.5 + f", "Float(qty) * 0.5 + f", None),
            ("f * (exact + 1)", "f * (Float(exact) + 1)", None),
            ("exact % f", "Float(exact) % f", None),
            (
                "(exact - id * (2 * 3)) * f",
                "(Float(exact - id * (2 * 3))) * f",
                "Float(exact - id * (2 * 3)) * f",
            ),
            ('Decimal("2.5") * f', "2.5 * f", None),
            ('Decimal("2.5") * qty * f', "Float(Decimal(2.5) * qty) * f", None),
            # The left operand of a chain ends before the chain does.
            (
                "exact * rate * f * 2",
                "Float(exact * rate) * f * 2",
                "Float(exact * rate) * f",
            ),
            (
                "exact * ( rate ) * f",
                "Float(exact * rate) * f",
                None,
            ),
            (
                "f if qty > 1 else exact",
                "f if qty > 1 else Float(exact)",
                "Float(exact) for exact",
            ),
            (
                "coalesce(maybe, f)",
                "coalesce(Float(maybe), f)",
                "Float(maybe) for maybe",
            ),
            # `min` and `max` read each operand twice.
            (
                "min(exact * id * f, 1)",
                "min(Float(exact * id) * f, 1)",
                "Float(exact * id) * f",
            ),
            (
                "max(f, (exact * rate) * f * 2)",
                "max(f, (Float(exact * rate)) * f * 2)",
                "Float(exact * rate) * f",
            ),
        )
    ),
    (
        "PIE-S2105",
        TWICE + selected("twice(-(exact * id * f))"),
        {
            "Write Float(exact * id) * f": TWICE
            + selected("twice(-(Float(exact * id) * f))")
        },
    ),
    # A `let` name keeps its name where a call, a sign or an operator reads its number.
    *(
        (
            "PIE-S2105",
            "query q:\n    from items\n    let share = 2.0 / 3\n    let least = -2.5\n"
            f"    let some = 5\n    select v = {value}\n",
            {
                f"Write {repaired}": "query q:\n    from items\n    let share = 2.0 / 3\n"
                f"    let least = -2.5\n    let some = 5\n    select v = {repaired}\n"
            },
        )
        for value, repaired in (
            ("abs(share) * f", "Float(abs(share)) * f"),
            ("f + abs(-least)", "f + Float(abs(-least))"),
            ("exact * share * f", "Float(exact) * share * f"),
            ("exact * (some + 2) * f", "Float(exact) * (some + 2) * f"),
            (
                "coalesce(maybe, some) * exact * f",
                "Float(coalesce(maybe, some) * exact) * f",
            ),
        )
    ),
    # The member of a generator over the group keeps its name.
    (
        "PIE-S2105",
        selected("sum(1 for o in group if o.exact * o.f > 1)"),
        {
            "Write Float(o.exact) * o.f": selected(
                "sum(1 for o in group if Float(o.exact) * o.f > 1)"
            )
        },
    ),
    (
        "PIE-S2106",
        selected("sum(1 for o in group if o.qty / o.id > 1)"),
        {
            f"Write {name}(o.qty) for o.qty": selected(
                f"sum(1 for o in group if {name}(o.qty) / o.id > 1)"
            )
            for name in ("Float", "Decimal")
        },
    ),
    # HAVING reads a total as a column of the query below, whose name nobody wrote.
    (
        "PIE-S2105",
        grouped("max(qty)", "sum(exact) * avg(f) > 1"),
        {
            "Write Float(sum(exact)) * avg(f)": grouped(
                "max(qty)", "Float(sum(exact)) * avg(f) > 1"
            )
        },
    ),
    (
        "PIE-S2106",
        grouped("max(qty)", "sum(qty) / 2 > 3"),
        {
            f"Write {name}(sum(qty)) for sum(qty)": grouped(
                "max(qty)", f"{name}(sum(qty)) / 2 > 3"
            )
            for name in ("Float", "Decimal")
        },
    ),
    (
        "PIE-S2104",
        selected('Decimal("1e-4")'),
        {'Write Decimal("0.0001")': selected('Decimal("0.0001")')},
    ),
    (
        "PIE-S2104",
        selected('Decimal("1e-4", 10, 4)'),
        {'Write Decimal("0.0001")': selected('Decimal("0.0001", 10, 4)')},
    ),
    (
        "PIE-S2104",
        selected('round(exact, 1, "half_up")'),
        {HALF_UP: selected('round(exact, 1, "half_away_from_zero")')},
    ),
    *(
        (
            "PIE-P1000",
            selected(f"exact * {value}"),
            {f"Write {repaired}": selected(f"exact * {repaired}")},
        )
        for value, repaired in (("1e-4", "0.0001"), (".5", "0.5"), ("5.", "5.0"))
    ),
    *(
        (
            code,
            text.format("Decimal(3, 1)"),
            {"Declare Decimal(5, 3)": text.format("Decimal(5, 3)")},
        )
        for code, text in (
            ("PIE-S2391", "cap: {} = 12.345\n\n" + selected("exact * cap")),
            (
                "PIE-S2395",
                "def next(a: {} | None) -> Decimal | None:\n    return a + 1\n\n"
                + selected("next(12.345)"),
            ),
        )
    ),
    *(
        (
            "PIE-S2364",
            values.format("Decimal(3, 1)"),
            {"Declare Decimal(5, 3)": values.format("Decimal(5, 3)")},
        )
        for values in (
            "query q:\n    values(a: {}, b: Int):\n        1.5, 1\n        12.345, 2\n",
            "query q:\n    values(b: Int, a: {} | None):\n        1, 12.345\n",
        )
    ),
    (
        "PIE-S2106",
        selected("qty * 3 / 2 + 1"),
        {
            f"Write {name}(qty * 3) for qty * 3": selected(f"{name}(qty * 3) / 2 + 1")
            for name in ("Float", "Decimal")
        },
    ),
    (
        "PIE-S2106",
        selected("sum(qty) / 2"),
        {
            f"Write {name}(sum(qty)) for sum(qty)": selected(f"{name}(sum(qty)) / 2")
            for name in ("Float", "Decimal")
        },
    ),
    (
        "PIE-S2106",
        selected("qty / id"),
        {
            f"Write {name}(qty) for qty": selected(f"{name}(qty) / id")
            for name in ("Float", "Decimal")
        },
    ),
    (
        "PIE-S2104",
        selected("Decimal(exact / 3, 12, 2)"),
        {
            "Write Decimal(round(exact / 3, 2), 12, 2)": selected(
                "Decimal(round(exact / 3, 2), 12, 2)"
            )
        },
    ),
]

# In a project a number constant above an Int stays as it is.
CONSTANT_ABOVE = (
    "PIE-S2106",
    selected("100 / qty"),
    {
        "Write Float(qty) for qty": selected("100 / Float(qty)"),
        "Write Decimal(100) for 100": selected("Decimal(100) / qty"),
    },
)
# A window split reads the window under a name that the author did not write.
WINDOW_BELOW = ("PIE-S2106", selected("sum(qty) window(partition by id) / 2"), {})
# The repair of a file is refused on MySQL here.
HEADER_BELOW = (
    "PIE-S2106",
    selected("qty / pack").replace("query q:", "query q(pack: Int):"),
    {},
)


@pytest.mark.parametrize("project", [False, True])
def test_a_refused_number_is_repaired_by_its_quick_fix(
    tmp_path: Path, project: bool
) -> None:
    """Each repair replaces one text, and the document that it leaves has no diagnostic."""
    root = public.project(tmp_path, {"main.pietto": NUMBERS})
    client = Editing(root, *([root] if project else []))
    apart = [CONSTANT_ABOVE, HEADER_BELOW] if project else []
    for code, text, repairs in [*NUMBER_REPAIRS, WINDOW_BELOW, *apart]:
        assert client.edit("main.pietto", NUMBERS + text) == [code], text
        offered = client.repairs("main.pietto")
        assert offered == {
            title: NUMBERS + repaired for title, repaired in repairs.items()
        }
        for repaired in offered.values():
            assert client.edit("main.pietto", repaired) == [], repaired
            assert client.repairs("main.pietto") == {}
    assert client.finish() == 0


@pytest.mark.parametrize("project", [False, True])
def test_a_word_of_python_is_repaired_by_its_quick_fix(
    tmp_path: Path, project: bool
) -> None:
    source = (
        "shape Item:\n    id: Int\n    code: Text\n    qty: Int\n    rate: Float\n    paid: Bool | None\n    cap: Int | None\n"
        "    fee: Decimal(10, 2)\n    at: Timestamp\n    price: Cents | None\n"
        '    item_key = unique(id)\n\nsource items: Item = postgres.table("items")\n\n'
        "type Cents = Int\n\n"
    )
    select = "query q:\n    from items\n    select:\n        id\n        v = 1 + {}\n"
    text = select.replace("1 + ", "")
    joined = text.replace(
        "    select:",
        "    let b = items\n    left join b on items.id == b.id\n    select:",
    ).replace("        id\n", "        id = items.id\n")
    where = "query q:\n    from items\n    where {}\n    select id\n"
    group = "query q:\n    from items\n    group by code\n    select code, v = {}\n"
    counted = group.format('sum(1 for o in group if {} > "2026-01-01")')
    tested = group.format("sum(1 for o in group if {})")
    of_let = group.replace("    group by", "    let z = qty * 2\n    group by")
    of_flag = where.replace("    where", "    let z = qty > 1\n    where")
    of_other = (
        "shape Other:\n    id: Int\n    price: Elsewhere\n\n"
        'source others: Other = postgres.table("others")\n\n'
    ) + where.replace("items", "others")
    root = public.project(tmp_path, {"main.pietto": source})
    client = Editing(root, *([root] if project else []))
    for clause, code, written, right in [
        (
            "query q:\n    from items\n    select v = {}\n",
            "PIE-S2103",
            "qty.stddev()",
            "stddev(Float(qty))",
        ),
        (text, "PIE-S2103", "code.strip()", "trim(code)"),
        (text, "PIE-S2103", 'code.rjust(5, "0")', 'lpad(code, 5, "0")'),
        (text, "PIE-S2103", 'code.startswith("...")', 'starts_with(code, "...")'),
        (joined, "PIE-S2103", 'b.code.str.endswith("...")', 'ends_with(b.code, "...")'),
        (
            joined,
            "PIE-S2103",
            "np.clip(b.qty, None, items.qty)",
            "min(b.qty, items.qty)",
        ),
        (text, "PIE-S2103", "qty.clip(None, 5)", "min(qty, 5)"),
        (text, "PIE-S2103", "cap.clip(None, qty)", "min(cap, qty)"),
        (
            "query q:\n    from items\n    let z = qty + 1\n    select v = {}\n",
            "PIE-S2103",
            "z.stddev()",
            "stddev(Float(z))",
        ),
        (text, "PIE-S2103", "np.clip(qty, 1, None)", "max(qty, 1)"),
        (text, "PIE-S2103", "code.lower()", "lower(code)"),
        (select, "PIE-S2103", "qty.fillna(0)", "coalesce(qty, 0)"),
        (select, "PIE-P1000", "qty // 2", "(qty - (qty % 2 + 2) % 2) / 2"),
        (select, "PIE-P1000", "qty ** 2", "qty * qty"),
        (text, "PIE-P1000", "qty + 0x10", "qty + 16"),
        (text, "PIE-P1000", 'concat(code, "a" "b")', 'concat(code, "ab")'),
        (
            text,
            "PIE-P1000",
            "concat(code, 'a' '\"b\"')",
            'concat(code, "a\\"b\\"")',
        ),
        # A change takes no text between `'`.
        (
            "change c:\n    insert into t:\n        name = {}\n",
            "PIE-P1000",
            "'a' 'b'",
            '"ab"',
        ),
        (where, "PIE-P1000", 'code in ["a", "b"]', 'code in ("a", "b")'),
        # The parser stops at the `)`, before the list that is the fault.
        (
            where,
            "PIE-P1000",
            "any((o.id == items.id) and o.qty in [1, 2] for o in items)",
            "any((o.id == items.id) and o.qty in (1, 2) for o in items)",
        ),
        (where, "PIE-P1005", "qty not in {1, 2}", "qty not in (1, 2)"),
        (where, "PIE-P1000", "paid is True", "coalesce(paid, False)"),
        (where, "PIE-P1000", "paid is not True", "not coalesce(paid, False)"),
        (where, "PIE-P1000", "paid is true", "coalesce(paid, False)"),
        (
            joined,
            "PIE-P1000",
            "items.paid is true",
            "coalesce(items.paid, False)",
        ),
        (of_flag, "PIE-P1000", "z is True", "coalesce(z, False)"),
        # The member of a generator over the group keeps its name.
        (counted, "PIE-S2103", "date(o.at)", "date_of(o.at)"),
        (
            tested,
            "PIE-S2103",
            'o.code.startswith("a")',
            'starts_with(o.code, "a")',
        ),
        (tested, "PIE-S2103", "o.qty.clip(0, 5) > 1", "min(max(o.qty, 0), 5) > 1"),
        (tested, "PIE-P1000", "o.paid is true", "coalesce(o.paid, False)"),
        (group, "PIE-S2103", "max_by(cap, qty)", "first(cap, order by qty desc, id)"),
        (text, "PIE-S2103", "isnull(cap, 0)", "coalesce(cap, 0)"),
        (text, "PIE-S2103", "trunc(fee, 1)", 'round(fee, 1, "toward_zero")'),
        (select, "PIE-S2103", "np.abs(qty)", "abs(qty)"),
        (text, "PIE-S2103", "code.startswith('`')", 'starts_with(code, "`")'),
        (text, "PIE-S2103", 'code.str.contains("a|b")', 'matches(code, "a|b")'),
        (select, "PIE-P1000", "qty ** 3", "qty * qty * qty"),
        (group, "PIE-S2103", "count_if(paid)", "sum(1 if paid else 0)"),
        (group, "PIE-S2103", "sum_if(qty, paid)", "sum(qty if paid else 0)"),
    ]:
        assert client.edit("main.pietto", source + clause.format(written)) == [code]
        (repaired,) = client.repairs("main.pietto").values()
        assert repaired == source + clause.format(right)
        left = client.edit("main.pietto", repaired)
        # An `Int` divided by an `Int` has its warning.
        assert left == (["PIE-S2106"] if "/" in right else []), written
    # No edit has the same value, or the whole operand cannot be told.
    for clause, written in [
        (text, 'code.strip("0")'),
        # The name of what the row gives is an example.
        (group, "arg_max(qty)"),
        (group, "qty.idxmin()"),
        # `first` reads fields.
        (of_let, "max_by(z, id)"),
        (of_let, "arg_max(id, z)"),
        (text, "trunc(fee, qty)"),
        # Python's `n is True` is no test of a number, and a Text is neither.
        (where, "cap is true"),
        (where, "qty is not False"),
        (where, "code is true"),
        (tested, "o.qty is true"),
        (joined, "items.cap is true"),
        # A sum is a number, an alias is what it names, and a type of another file can be any.
        (where, "qty - 1 is True"),
        (where, "price is not True"),
        (of_other, "price is True"),
        # The type behind a `let` is not known there, and SQL tests a number too.
        (joined, "b.cap is true"),
        (of_flag, "z is true"),
        # What the function refuses of a member.
        (tested, "o.rate.sign() > 0"),
        (tested, "o.rate.round(2) > 1"),
        (where, 'code ~ "^a"'),
        (text, "code.title()"),
        (text, "code.casefold()"),
        (text, "code.str.casefold()"),
        (text, "code.expandtabs()"),
        (text, "str.casefold(code)"),
        (text, "lpad(code, 1, code).strip()"),
        (text, "2 * qty // 2"),
        (where, "-qty // 2 == 1"),
        (text, "qty // max(id, 1)"),
        (text, "qty ** 5"),
        (text, 'code.startswith("a", 1)'),
        (text, 'code.replace("a", "b", 1)'),
        (text, "code.rjust(5, qty)"),
        (text, "code.zfill(5)"),
        (text, "code.zfill(qty)"),
        (text, "code.rjust(2147483648)"),
        (text, "code.zfill(2147483648)"),
        (joined, "items.qty.clip(None, b.qty)"),
        (joined, "np.clip(b.qty, items.rate, None)"),
        (text, "qty.clip(None)"),
        (text, "qty.clip(None, cap)"),
        (text, "qty.clip(cap, None)"),
        (text, "np.clip(qty, 0, cap)"),
        (text, "qty.clip(None, 9223372036854775808)"),
        (text, 'qty.startswith("...")'),
        (text, 'other.code.startswith("...")'),
        (text, 're.search("...", qty)'),
        (text, 'qty.endswith(("...", "ok"))'),
        (text, "code.endswith(qty)"),
        (text, 'qty.str.contains("...")'),
        (text, 'qty.replace("...", "a")'),
        (text, "paid.diff(0)"),
        (text, "code.pct_change(-0)"),
        (
            "query q:\n    from items\n    let z = lower(code)\n    select v = {}\n",
            "z.variance()",
        ),
        (
            "query q:\n    from items\n    let z = len(code)\n    select v = {}\n",
            "z.stddev()",
        ),
        (text, "np.clip(qty, None, None)"),
        (text, "code.stddev()"),
        (text, "code.sum()"),
        (text, "qty.rolling(3).sum(1)"),
        (text, "qty.nlargest(2)"),
        (text, "datetime.now(qty)"),
        (text, "qty.size()"),
        (text, 'code.endswith("b", 0, 3)'),
        (text, "qty.round(2)"),
        (text, 'f"{code}"'),
        # SQL writes one text with a quote so, and Python two texts without it.
        (text, "concat(code, 'it''s')"),
        (text, "1 if qty > 1 AND id > 1 else 0"),
        (where, "code in [id, 1]"),
    ]:
        client.edit("main.pietto", source + clause.format(written))
        assert client.repairs("main.pietto") == {}, written
    assert client.finish() == 0


REPEATED = """shape Order:
    id: Int
    region: Text
    amount: Int
    order_key = unique(id)

shape Line:
    order_id: Int
    line_no: Int
    qty: Int
    line_key = unique(order_id, line_no)

source orders: Order = postgres.table("orders")
source lines: Line = postgres.table("lines")

table facts:
    from orders
    inner join lines on lines.order_id == orders.id
    select region, oid = orders.id, line_no, amount, qty

"""
TOTALS = """query totals:
    # Only the large lines.
    from facts
    where qty > 1  # pieces
    group by region
    select:
        region
        total = sum(amount)
        pieces = sum(qty)
        n = count()
    order by total desc
"""
TOTALS_ONCE = """table totals_first:
    from facts
    where qty > 1  # pieces
    group by region, oid, amount
    select region, oid, amount, lines = count(), sum_value = sum(qty)

query totals:
    # Only the large lines.
    from totals_first
    group by region
    select:
        region
        total = sum(amount)
        pieces = sum(sum_value)
        n = sum(lines)
    order by total desc
"""
TOTALS_EACH = (
    TOTALS_ONCE.replace("oid, amount\n", "oid, line_no\n")
    .replace(
        "oid, amount, lines = count(), sum_value = sum(qty)",
        "oid, line_no, line_value = sum(amount), sum_value = sum(qty), lines = count()",
    )
    .replace("total = sum(amount)", "total = sum(line_value)")
)
BESIDE = """query beside:
    from lines
    inner join orders on orders.id == lines.order_id
    select orders.id, line_no, whole = sum(orders.amount) window(partition by region)
"""
COUNTED = """query counted:
    from facts
    where qty > 9
    select total = sum(amount), n = count(qty), c = count(), g = sum(r.qty for r in group if r.qty > 1)
"""
COUNTED_ONCE = """table counted_first:
    from facts
    where qty > 9
    group by oid, amount
    select oid, amount, lines = count(), count_value = count(qty), sum_value = sum(r.qty for r in group if r.qty > 1)

query counted:
    from counted_first
    select total = sum(amount), n = sum(count_value), c = sum(lines), g = sum(sum_value)
"""
COUNTED_EACH = (
    COUNTED_ONCE.replace("oid, amount\n", "oid, line_no\n")
    .replace(
        "oid, amount, lines = count(), count_value = count(qty)",
        "oid, line_no, line_value = sum(amount), count_value = count(qty), lines = count()",
    )
    .replace("total = sum(amount)", "total = sum(line_value)")
)
# A `let` that the first query takes over has the name that a column would have.
NAMED = """query named:
    from facts
    let {name} = amount
    let line_value_2 = 1
    group by region
    select region, total = sum({value}), n = count()
"""
NAMED_ONCE = """table named_first:
    from facts
    let {name} = amount
    let line_value_2 = 1
    group by region, oid, amount
    select region, oid, amount, {lines} = count()

query named:
    from named_first
    group by region
    select region, total = sum(amount), n = sum({lines})
"""
NAMED_EACH = """table named_first:
    from facts
    let {name} = amount
    let line_value_2 = 1
    group by region, oid, line_no
    select region, oid, line_no, {line} = sum({value}), {lines} = count()

query named:
    from named_first
    group by region
    select region, total = sum({line}), n = sum({lines})
"""
HIT = """query hits:
    from facts
    let hit = qty + 1
    let lines = 1
    group by region
    select region, total = sum(amount if hit > 1 else 0)
"""
HIT_ONCE = """table hits_first:
    from facts
    let hit = qty + 1
    let lines = 1
    group by region, oid, amount
    select region, oid, amount, hit_2 = max(1 if hit > 1 else 0)

query hits:
    from hits_first
    group by region
    select region, total = sum(amount if hit_2 == 1 else 0)
"""
HIT_EACH = """table hits_first:
    from facts
    let hit = qty + 1
    let lines = 1
    group by region, oid, line_no
    select region, oid, line_no, line_value = sum(amount if hit > 1 else 0)

query hits:
    from hits_first
    group by region
    select region, total = sum(line_value)
"""


def named(name: str, line: str, lines: str) -> tuple[str, dict[str, str]]:
    names = {"name": name, "value": name, "line": line, "lines": lines}
    return NAMED.format(**names), {
        "To read each row of orders once": NAMED_ONCE.format(**names),
        "To read it once for each row of lines": NAMED_EACH.format(**names),
    }


# A line without its order has the constant: one row of the first query would hold all of these.
WORTHS = """table worths:
    from lines
    left join orders on orders.id == lines.order_id
    select oid = orders.id, order_id, line_no, amount, worth = coalesce(orders.amount, 5)

query w:
    from worths
    select amounts = sum(amount), total = sum(worth)
"""
# The rows of a key of a line and its order hold one row of these, and no line all of the regions
# that have no order: an average of these for each line would count them as one.
SPREAD = """shape Region:
    code: Int
    size: Int
    region_key = unique(code)

source regions: Region = postgres.table("regions")

table spread:
    from lines
    inner join orders on orders.id == lines.order_id
    full join regions on regions.code == orders.amount
    select oid = orders.id, order_id, line_no, amount, size

query s:
    from spread
    group by oid
    select oid, amounts = sum(amount), sizes = avg(size)
"""
# The most aggregates of which a repair writes all again, and one more.
MANY = (
    "query many:\n    from facts\n    select:\n        total = sum(amount)\n"
    + "".join(f"        n{at} = sum(qty + {at})\n" for at in range(31))
)


@pytest.mark.parametrize("project", [False, True])
def test_a_total_that_repeats_a_row_is_written_as_two_queries(
    tmp_path: Path, project: bool
) -> None:
    """Each reading of the total is one repair of several edits, which keeps the comments, and
    the JOIN is the related place."""
    root = public.project(tmp_path, {"main.pietto": REPEATED})
    client = Editing(root, *([root] if project else []))
    code = "PIE-S2333" if project else "PIE-S2381"
    once, each = "To read each row of orders once", "To read it once for each row of "
    for text, repairs in (
        (TOTALS, {once: TOTALS_ONCE, f"{each}lines": TOTALS_EACH}),
        # No row of a sum is 0 where a count of none is.
        (COUNTED, {once: COUNTED_ONCE, f"{each}lines": COUNTED_EACH}),
        named("lines", "line_value", "lines_2"),
        named("line_value", "line_value_3", "lines"),
        (HIT, {once: HIT_ONCE, f"{each}lines": HIT_EACH}),
        # The fields of a line that it shows leave only one reading an edit: a choice.
        (BESIDE, {}),
        (MANY + "        last = sum(qty)\n", {}),
        (
            "query n:\n    from facts\n    select n = count(amount)\n",
            {
                once: "query n:\n    from facts\n    select n = count_distinct(oid)\n",
                f"{each}table facts": "query n:\n    from facts\n    select n = count()\n",
            },
        ),
    ):
        assert client.edit("main.pietto", REPEATED + text) == [code], text
        shown = publishes(client.received, (root / "main.pietto").as_uri())
        [[refused]] = [shown[-1]["diagnostics"]]
        [related] = refused["relatedInformation"]
        joined = (REPEATED + text).split("\n")[
            related["location"]["range"]["start"]["line"]
        ]
        assert joined.strip().startswith("inner join ")
        offered = client.repairs("main.pietto")
        assert offered == {title: REPEATED + new for title, new in repairs.items()}
        for repaired in offered.values():
            assert client.edit("main.pietto", repaired) == [], repaired
    for text in (WORTHS, SPREAD):
        assert client.edit("main.pietto", REPEATED + text) == [code] * 2
        assert client.repairs("main.pietto") == {}
    assert client.edit("main.pietto", REPEATED + MANY) == [code]
    assert [*client.repairs("main.pietto")] == [once, f"{each}lines"]
    assert client.finish() == 0


@pytest.mark.parametrize("project", [False, True])
def test_a_sum_repair_keeps_every_fallback(tmp_path: Path, project: bool) -> None:
    root = public.project(tmp_path, {"main.pietto": NUMBERS})
    client = Editing(root, *([root] if project else []))
    for tail in (
        "max(qty), 73",
        "max(qty), min(qty), 73",
        "max(qty), -1",
        "sum(id), 73",
    ):
        text = NUMBERS + selected(f"coalesce(sum(qty), {tail})")
        assert client.edit("main.pietto", text) == ["PIE-S2403"]
        [repaired] = client.repairs("main.pietto").values()
        assert repaired == text.replace(
            "sum(qty)", "sum(qty) if count(qty) > 0 else None"
        )
        assert client.edit("main.pietto", repaired) == []
    # Only the sum changes, even if the fallback spans lines and contains a comment.
    text = NUMBERS + selected(
        "coalesce(sum(qty),\n        max(qty),  # keep this remark\n        73)"
    )
    assert client.edit("main.pietto", text) == ["PIE-S2403"]
    [repaired] = client.repairs("main.pietto").values()
    assert repaired == text.replace("sum(qty)", "sum(qty) if count(qty) > 0 else None")
    assert client.edit("main.pietto", repaired) == []
    # Two arguments still give the direct alternative.
    text = NUMBERS + selected("coalesce(sum(qty), max(qty))")
    assert client.edit("main.pietto", text) == ["PIE-S2403"]
    [repaired] = client.repairs("main.pietto").values()
    assert repaired == NUMBERS + selected("(sum(qty) if count(qty) > 0 else max(qty))")
    assert client.edit("main.pietto", repaired) == []
    # The grouped check reads private columns for aggregates and the group key.
    # Its edits still apply to the expressions written in ensure.
    head = NUMBERS + "check c:\n    from items\n    group by id\n    ensure "
    for condition, replacement in (
        ("sum(qty) is not None", "count(qty) > 0"),
        (
            "coalesce(sum(qty), max(qty) + id) > 0",
            "(sum(qty) if count(qty) > 0 else max(qty) + id) > 0",
        ),
        (
            "coalesce(sum(qty), max(qty), 73) > 0",
            "coalesce(sum(qty) if count(qty) > 0 else None, max(qty), 73) > 0",
        ),
    ):
        assert client.edit("main.pietto", head + condition + "\n") == ["PIE-S2403"]
        [repaired] = client.repairs("main.pietto").values()
        assert repaired == head + replacement + "\n"
        assert client.edit("main.pietto", repaired) == []
    assert client.finish() == 0


@pytest.mark.parametrize("project", [False, True])
def test_qualify_reads_the_sum_of_its_own_select(tmp_path: Path, project: bool) -> None:
    numbers = NUMBERS.replace("    f: Float", "    f: Float\n    item = unique(id)")
    root = public.project(tmp_path, {"main.pietto": numbers})
    client = Editing(root, *([root] if project else []))
    head = numbers + "query q:\n    from items\n"
    group = (
        head + "    group by id\n    select id, n = row_number() window(order by id)"
    )
    for extra, condition, replacement in (
        ("", "sum(qty) is None", "count(qty) == 0"),
        (", s = sum(qty)", "s is not None", "count(qty) > 0"),
        (
            ", s = sum(qty)",
            "coalesce(s, 5) > 0",
            "(sum(qty) if count(qty) > 0 else 5) > 0",
        ),
    ):
        prefix = group + extra + "\n    qualify "
        assert client.edit("main.pietto", prefix + condition + "\n") == ["PIE-S2403"]
        [repaired] = client.repairs("main.pietto").values()
        assert repaired == prefix + replacement + "\n"
        assert client.edit("main.pietto", repaired) == []
    for arg in ("qty", "qty + 0", "qty if id > 1 else None"):
        rows = head + f"    select id, s = sum({arg}) window(order by id)\n    qualify "
        assert client.edit("main.pietto", rows + "s is None\n") == ["PIE-S2403"]
        [notice] = publishes(client.received, (root / "main.pietto").as_uri())[-1][
            "diagnostics"
        ]
        assert "same window" in notice["message"]
        assert client.repairs("main.pietto") == {}
        assert client.edit("main.pietto", rows + "coalesce(s, -0) > 0\n") == []
        other = rows.replace("sum(", "max(")
        assert client.edit("main.pietto", other + "s is None\n") == []
    assert client.finish() == 0


@pytest.mark.parametrize("project", [False, True])
def test_a_sum_warning_needs_no_printable_replacement(
    tmp_path: Path, project: bool
) -> None:
    numbers = NUMBERS.replace("    f: Float", "    f: Float\n    item = unique(id)")
    root = public.project(tmp_path, {"main.pietto": numbers})
    client = Editing(root, *([root] if project else []))
    for value in (
        "sum(qty if id == 7 else None) is None",
        "coalesce(sum(qty if id == 7 else None), 80)",
        "sum(qty) window(order by id rows 2 preceding) is None",
        "coalesce(sum(qty) window(order by id), 71)",
        "sum(qty" + " + id" * 22 + ") is not None",
    ):
        assert client.edit("main.pietto", numbers + selected(value)) == ["PIE-S2403"], (
            value
        )
        [notice] = publishes(client.received, (root / "main.pietto").as_uri())[-1][
            "diagnostics"
        ]
        assert "window(...)" not in notice["message"]
        assert "$" not in notice["message"]
        assert client.repairs("main.pietto") == {}
    for value in (
        "coalesce(sum(qty), -0)",
        "coalesce(sum(f), -0.0)",
        "coalesce(sum(f), Float(0))",
        "coalesce(sum(exact), -0.00)",
        "coalesce(sum(qty), +0, 73)",
        "max(qty) is None",
    ):
        assert client.edit("main.pietto", numbers + selected(value)) == [], value
    # A second, private SELECT over groups must not expose its generated names.
    nested = grouped("sum(sum(qty)) window() is None", "count() > 0")
    assert client.edit("main.pietto", numbers + nested) == ["PIE-S2403"]
    assert client.repairs("main.pietto") == {}
    # Without a declared key, both the ordering and the test for None need a warning.
    unkeyed = NUMBERS + selected(
        "sum(qty) window(order by id rows 2 preceding) is None"
    )
    assert client.edit("main.pietto", unkeyed) == ["PIE-S2389", "PIE-S2403"]
    assert client.finish() == 0


@pytest.mark.parametrize("project", [False, True])
def test_a_repair_replaces_only_what_the_check_read(
    tmp_path: Path, project: bool
) -> None:
    """A constant that is folded, and a window's column, have no text at their place."""
    root = public.project(tmp_path, {"main.pietto": NUMBERS})
    client = Editing(root, *([root] if project else []))
    divisor = {"Write Float(qty) for qty"} if project else set()
    for value, titles in (
        ("60 * 60 / qty", divisor),
        ("-60 * 60 / qty", divisor),
        ("exact - 2 * 3 / qty", divisor),
        ("row_number() window(order by id) / 4", set()),
        ("sum(qty) window(order by id) / 4 + 1", set()),
    ):
        assert len(client.edit("main.pietto", NUMBERS + selected(value))) == 1, value
        offered = client.repairs("main.pietto")
        assert set(offered) == titles, value
        for repaired in offered.values():
            assert repaired == NUMBERS + selected(
                value.replace("/ qty", "/ Float(qty)")
            )
    # A constant's name stands where the text that is wrong is read.
    for text, value in (
        ("half_up", "round(exact, 1, held)"),
        ("1e-4", "Decimal(held)"),
    ):
        named = f'held: Text = "{text}"\n\n{selected(value)}'
        assert client.edit("main.pietto", NUMBERS + named) == ["PIE-S2104"], value
        assert client.repairs("main.pietto") == {}, value
    assert client.finish() == 0


def test_each_division_of_a_chain_has_its_own_repairs(tmp_path: Path) -> None:
    """The chain is reported once, at one place."""
    client = Editing(tmp_path)
    text = NUMBERS + selected("qty / id / 2")
    assert client.edit("a.pietto", text) == ["PIE-S2106"]
    assert client.repairs("a.pietto") == {
        f"Write {name}({part}) for {part}": NUMBERS
        + selected(f"{name}({part}){'qty / id / 2'.removeprefix(part)}")
        for name in ("Float", "Decimal")
        for part in ("qty", "qty / id")
    }
    assert client.finish() == 0


@pytest.mark.parametrize("project", [False, True])
def test_a_division_over_sqlite_has_no_decimal_repair(
    tmp_path: Path, project: bool
) -> None:
    """SQLite SQL divides no Decimal."""
    text = NUMBERS.replace("postgres.table", "sqlite.table") + selected("qty / 2")
    root = public.project(tmp_path, {"main.pietto": text})
    client = Editing(root, *([root] if project else []))
    assert client.edit("main.pietto", text) == ["PIE-S2106"]
    assert client.repairs("main.pietto") == {
        "Write Float(qty) for qty": text.replace("qty / 2", "Float(qty) / 2")
    }
    assert client.finish() == 0


def test_a_repair_is_offered_where_it_applies_and_keeps_several_lines(
    tmp_path: Path,
) -> None:
    """At its diagnostic or its text, of the kind that is asked for, and on one line."""
    client = Editing(tmp_path)
    text = NUMBERS + selected("f * exact").replace(
        "select v", "where id > 1\n    select v"
    )
    assert client.edit("a.pietto", text) == ["PIE-S2105"]

    def titles(line: str, word: str, **context: object) -> list[str]:
        at = spot(text, line, word)
        span = {"start": at, "end": at}
        found = client.request("codeAction", "a.pietto", range=span, context=context)
        return [action["title"] for action in found]

    repair = ["Write f * Float(exact)"]
    assert titles("select v", "f *") == titles("select v", "exact") == repair
    assert titles("select v", "exact", only=["quickfix"]) == repair
    assert titles("select v", "exact", only=["refactor"]) == []
    assert titles("where id", "id") == titles("select v", "select") == []
    # A replaced text of several lines could hold a comment.
    broken = selected("f * abs(exact -  # net\n        rate)")
    assert client.edit("a.pietto", NUMBERS + broken) == ["PIE-S2105"]
    assert client.repairs("a.pietto") == {}
    assert client.finish() == 0


HELD = NUMBERS.replace(
    "    f: Float", "    wide: Decimal(38, 2)\n    plain: Decimal\n    f: Float"
)
TIED = "rounded here, half away from zero"
AROUND = "the exact value, which the `round` around it rounds once"
TESTED = "checked: a value that needs more than 38 digits is an error"
EACH = (
    "rounded by each target in its own way; declare `Decimal(p, s)` to get one answer"
)


@pytest.mark.parametrize(
    ("line", "word", "shown"),
    [
        (
            "quotient = exact / qty",
            "/",
            ["operator /: Decimal(22, 12) | None", TIED],
        ),
        ("mean = avg(exact)", "avg", ["here: Decimal(22, 12) | None", TIED]),
        ("over = avg(exact)", "avg", ["here: Decimal(22, 12) | None", TIED]),
        ("total = sum(wide)", "sum", ["here: Decimal(38, 2)", TESTED]),
        (
            "product = wide * exact",
            "*",
            ["operator *: Decimal(38, 4)", TESTED],
        ),
        (
            "once = round",
            "round",
            ["here: Decimal(17, 2) | None", "rounded here, floor"],
        ),
        ("once = round", "* exact", ["operator *: Decimal(15, 2)"]),
        ("once = round", "/", [f"operator /: {AROUND}"]),
        ("once = round", "* 2", [f"operator *: {AROUND}"]),
        ("once = round", "+", [f"operator +: {AROUND}"]),
        ("mean2 = round", "avg", [f"here: {AROUND}"]),
        ("same = round", "round", ["here: Decimal(12, 2)"]),
        ("fewer = round", "round", ["here: Decimal(12, 1)", TIED]),
        ("twice = round", "/", ["operator /: Decimal(22, 12) | None", TIED]),
        ("native = plain / 2", "/", ["operator /: Decimal", EACH]),
        ("native2 = round", "/", ["operator /: Decimal", EACH]),
        ("native2 = round", "round", ["here: Decimal", TIED]),
        ("product2 = plain * 2", "*", None),
        ("whole = qty * 2", "*", None),
        ("binary = f / 2", "/", None),
    ],
)
def test_a_decimal_operation_shows_its_digits_and_where_it_is_rounded(
    held_session: tuple[Editing, str], line: str, word: str, shown: list[str] | None
) -> None:
    """The page's own function text stands before a call's lines."""
    session, text = held_session
    found, target = session.names("held.pietto", spot(text, line, word))
    added = re.search(r"^(here|operator .): .*", found or "", re.DOTALL | re.MULTILINE)
    lines = added and added[0].split("\n")
    assert (lines, target) == (shown, None)


@pytest.fixture(scope="module")
def held_session(
    tmp_path_factory: pytest.TempPathFactory,
) -> Iterator[tuple[Editing, str]]:
    text = (
        HELD
        + """query rows:
    from items
    select:
        quotient = exact / qty
        product = wide * exact
        once = round(100 * exact / qty * 2 + 1, 2, "floor")
        same = round(exact, 2)
        fewer = round(exact, 1)
        twice = round(coalesce(maybe / 3, 1), 2)
        native = plain / 2
        native2 = round(plain / 2, 1)
        product2 = plain * 2
        whole = qty * 2
        binary = f / 2
query groups:
    from items
    group by qty
    select:
        qty
        mean = avg(exact)
        total = sum(wide)
        mean2 = round(avg(exact), 2)
query frames:
    from items
    select:
        id
        over = avg(exact) window(partition by qty)
"""
    )
    session = Editing(tmp_path_factory.mktemp("held"))
    assert "PIE-S2105" not in session.edit("held.pietto", text)
    yield session, text
    assert session.finish() == 0


def test_a_project_shows_the_digits_that_its_check_knows(tmp_path: Path) -> None:
    """A field that is only `Decimal` has those of its contract, which come with the SQL."""
    text = (
        HELD.replace("    f: Float", "    f: Float\n    key = unique(id)")
        + """query rows:
    from items
    select:
        quotient = exact / qty
        once = round(exact / qty, 2)
        product = wide * exact
        same = round(exact, 2)
        native = plain / qty
        product2 = plain * 2
query groups:
    from items
    group by qty
    select:
        qty
        total = sum(wide)
        mean = avg(exact)
        mean2 = round(avg(exact), 2)
        mean3 = avg(plain)
query joined:
    from items
    let other = items
    inner join other on other.id == items.id
    select:
        behind = sum(items.wide)
"""
    )
    root = public.project(tmp_path, {"main.pietto": text})
    session = Editing(root, root)
    assert session.edit("main.pietto", text) == []
    for line, word, shown in [
        ("quotient =", "/", f"operator /: Decimal(22, 12) | None\n{TIED}"),
        ("once =", "/", f"operator /: {AROUND}"),
        ("once =", "round", f"here: Decimal(12, 2) | None\n{TIED}"),
        ("product =", "*", f"operator *: Decimal(38, 4)\n{TESTED}"),
        ("same =", "round", "here: Decimal(12, 2)"),
        ("native =", "/", f"operator /: Decimal | None\n{TIED}"),
        ("product2 =", "*", None),
        ("total =", "sum", f"here: Decimal(38, 2)\n{TESTED}"),
        ("mean =", "avg", f"here: Decimal(22, 12) | None\n{TIED}"),
        ("mean2 =", "avg", f"here: {AROUND}"),
        ("mean3 =", "avg", f"here: Decimal | None\n{TIED}"),
        ("behind =", "sum", f"here: Decimal(38, 2)\n{TESTED}"),
    ]:
        found, _ = session.names("main.pietto", spot(text, line, word))
        added = re.search(
            r"^(here|operator .): .*", found or "", re.DOTALL | re.MULTILINE
        )
        assert (added and added[0]) == shown, (line, word)
    assert session.finish() == 0


@pytest.mark.parametrize("project", [False, True])
def test_a_hover_tells_a_declared_duration_from_the_built_in_one(
    tmp_path: Path, project: bool
) -> None:
    if project:
        (tmp_path / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
        )
    shape = "shape Trip:\n    took: Duration\n    seen: Instant\n"
    declared = "type Duration = Int\n"
    files = {"q.pietto": declared + shape}
    if project:
        files["m.pietto"] = "export (type Duration)\n" + declared
        files["r.pietto"] = 'from "m.pietto" import (type Duration)\n' + shape
    for name, text in files.items():
        (tmp_path / name).write_text(text, encoding="utf-8")
    session = Editing(tmp_path, *([tmp_path] if project else []))
    for name, text in files.items():
        assert session.edit(name, text) == []

    def names(name: str, line: str, word: str) -> tuple[str | None, str | None]:
        return session.names(name, spot(session.texts[name], line, word))

    mine = "type Duration = Int"
    assert names("q.pietto", "took:", "Duration") == (mine, f"q.pietto: {mine}")
    assert names("q.pietto", "seen:", "Instant") == ("builtin Instant", None)
    if project:
        assert names("r.pietto", "took:", "Duration") == (mine, f"m.pietto: {mine}")
    assert session.edit("q.pietto", shape) == []
    assert names("q.pietto", "took:", "Duration") == ("builtin Duration", None)
    assert session.finish() == 0


@pytest.mark.parametrize("project", [False, True])
def test_a_misspelled_time_zone_has_a_quick_fix(tmp_path: Path, project: bool) -> None:
    if project:
        (tmp_path / "pietto.toml").write_text(
            'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
        )
    text = (
        "shape Trip:\n    seen: Instant\n    key = unique(seen)\n"
        'source trips: Trip = postgres.table("trips")\n'
        "query result:\n    from trips\n    select:\n"
        '        shown = local(seen, "america/new_york")\n'
    )
    (tmp_path / "q.pietto").write_text(text, encoding="utf-8")
    session = Editing(tmp_path, *([tmp_path] if project else []))
    assert session.edit("q.pietto", text) == ["PIE-S2104"]
    right = text.replace("america/new_york", "America/New_York")
    assert session.repairs("q.pietto") == {'Write "America/New_York"': right}
    assert session.edit("q.pietto", right) == []
    # The name of a constant is not what is misspelled, and nobody computes with its text here.
    named = 'home: Text = "america/new_york"\n' + text.replace(
        '"america/new_york"', "home"
    )
    assert session.edit("q.pietto", named) == ["PIE-S2104"]
    assert session.repairs("q.pietto") == {}
    # No listed name is near this one, so there is nothing to offer.
    assert session.edit("q.pietto", text.replace("america/new_york", "Mars/Base")) == [
        "PIE-S2104"
    ]
    assert session.repairs("q.pietto") == {}
    assert session.finish() == 0


SUBTOTALS = """shape Sale:
    region: Text
    nation: Text | None
    amount: Int

source sales: Sale = postgres.table("sales")

query q:
    from sales
    group by rollup(region, nation)
"""


@pytest.mark.parametrize(
    ("select", "repaired"),
    [
        (
            "    select region, nation, n = count()\n",
            "    select region, nation, all_nation = grouping(nation), n = count()\n",
        ),
        (
            "    select:\n        region\n        nation  # of the buyer\n        n = count()\n",
            "    select:\n        region\n        nation, all_nation = grouping(nation)  # of the buyer\n"
            "        n = count()\n",
        ),
        (
            "    select land = nation, n = count()\n",
            "    select land = nation, all_land = grouping(nation), n = count()\n",
        ),
    ],
    ids=["a line", "a block", "another name"],
)
def test_a_key_beside_its_total_is_offered_its_flag(
    tmp_path: Path, select: str, repaired: str
) -> None:
    client = Editing(tmp_path)
    assert client.edit("a.pietto", SUBTOTALS + select) == ["PIE-S2393"]
    (title,) = client.repairs("a.pietto")
    name = repaired.partition(" = grouping")[0].rpartition(" ")[2]
    assert title == f"Select {name}"
    fixed = client.repairs("a.pietto")[title]
    assert fixed == SUBTOTALS + repaired
    assert client.edit("a.pietto", fixed) == []
    assert client.finish() == 0


@pytest.mark.parametrize(
    "query",
    [
        "group by rollup(nation)\n    select nation, all_nation = count()\n",
        "group by all_nation, rollup(nation)\n    select nation, n = count()\n"
        "    having all_nation is None\n",
        "let all_nation = nation\n    group by rollup(nation)\n"
        "    select nation, n = count()\n",
        "group by rollup(nation)\n    select nation, n = count()\n"
        "    order by nation, n\n    limit 3\n",
        "group by rollup(nation)\n    select nation, n = count()\n\n"
        "table both:\n    union all q, q\n",
    ],
    ids=["an output", "a key", "a let", "a limit", "an operand of a set"],
)
def test_no_flag_is_offered_where_it_changes_another_thing(
    tmp_path: Path, query: str
) -> None:
    client = Editing(tmp_path)
    text = SUBTOTALS.partition("group by")[0] + query
    if "group by all_nation" in query:
        text = text.replace(
            "amount: Int\n", "amount: Int\n    all_nation: Text | None\n"
        )
    assert client.edit("a.pietto", text) == ["PIE-S2393"]
    assert client.repairs("a.pietto") == {}
    assert client.finish() == 0


ONE_COLUMN_SUBTOTAL = """shape Sale:
    city: Int | None

source sales: Sale = postgres.table("app.sales")

table packed:
    from sales
    group by rollup(city)
    select district = city
    having count() > 0
"""


def test_a_membership_read_keeps_a_subtotal_to_one_column(tmp_path: Path) -> None:
    reader = """query display:
    from sales
    where city in packed
    select city
"""
    text = ONE_COLUMN_SUBTOTAL + reader
    root = public.project(tmp_path, {"a.pietto": text})
    client = Editing(root, root)
    assert client.edit("a.pietto", text) == ["PIE-S2393"]
    assert client.repairs("a.pietto") == {}
    key = "district = city"
    flagged = key + ", all_district = grouping(city)"
    assert client.edit("a.pietto", text.replace(key, flagged)) == ["PIE-S2105"]

    # A separate projection keeps the membership input at one column.
    projection = "table names:\n    from packed\n    select district\n"
    text = ONE_COLUMN_SUBTOTAL + projection + reader.replace("in packed", "in names")
    assert client.edit("a.pietto", text) == ["PIE-S2393"]
    fixed = client.repairs("a.pietto")["Select all_district"]
    assert fixed == text.replace(key, flagged)
    assert client.edit("a.pietto", fixed) == []
    assert client.finish() == 0


def test_a_membership_read_distinguishes_an_import_from_a_local_let(
    tmp_path: Path,
) -> None:
    source = ONE_COLUMN_SUBTOTAL + "export (source sales, table packed)\n"
    reader = """from "a.pietto" import (source sales, table packed as districts)
query display:
    let packed:
        from sales
        group by rollup(city)
        select district = city
        having count() > 0
    from sales
    where city not in districts
    select present = exists packed
"""
    root = public.project(tmp_path, {"a.pietto": source, "b.pietto": reader})
    client = Editing(root, root)
    assert client.edit("a.pietto", source) == ["PIE-S2393"]
    assert client.repairs("a.pietto") == {}
    # Opening a also publishes b's disk diagnostics. Keep them separate from
    # the versioned notifications Editing waits for once b is open.
    uri = (root / "b.pietto").as_uri()
    while not publishes(client.received, uri):
        assert client.receive() is not None
    initial, client.received = client.received, []
    disk = publishes(initial, uri)[-1]
    assert "version" not in disk
    assert client.edit("b.pietto", reader) == ["PIE-S2393"]
    assert publishes(client.received, uri)[-1] == disk | {"version": client.version}
    fixed = client.repairs("b.pietto")["Select all_district"]
    assert client.edit("b.pietto", fixed) == []
    local = reader.replace("exists packed", "city in packed")
    assert client.edit("b.pietto", local) == ["PIE-S2393"]
    assert client.repairs("b.pietto") == {}
    client.send(closed(uri))
    while "version" in publishes(client.received, uri)[-1]:
        assert client.receive() is not None
    assert publishes(client.received, uri)[-1] == disk
    assert client.finish() == 0


@pytest.mark.parametrize("project", [False, True], ids=["file", "project"])
def test_a_subtotal_flag_cannot_widen_any_set_operand(
    tmp_path: Path, project: bool
) -> None:
    body = (
        ONE_COLUMN_SUBTOTAL
        + """table plain:
    from sales
    select district = city

query result:
"""
    )
    control = body + "    except distinct plain, plain\n"
    root = public.project(tmp_path, {"a.pietto": control}) if project else tmp_path
    client = Editing(root, *([root] if project else []))
    for operation in (
        "except all",
        "except distinct",
        "intersect all",
        "intersect distinct",
    ):
        text = body + f"    {operation} plain, packed\n"
        assert client.edit("a.pietto", text) == ["PIE-S2393"], operation
        assert client.repairs("a.pietto") == {}, operation
    # The set operation no longer reads packed.
    assert client.edit("a.pietto", control) == ["PIE-S2393"]
    fixed = client.repairs("a.pietto")["Select all_district"]
    assert client.edit("a.pietto", fixed) == []
    assert client.finish() == 0


def test_a_flag_can_split_rows_that_distinct_combines(tmp_path: Path) -> None:
    body = """shape Sale:
    k: Int | None
    amount: Int

source sales: Sale = sqlite.table("sales")

table totals:
    from sales
    let raw = k
    group by rollup(raw)
    select distinct largest = max(amount), chosen = sales.k

query first_two:
    from totals
    select largest, chosen
    order by largest desc, chosen
    limit 2

query size:
    from totals
    select n = count()
"""
    source = checks.source(
        "sqlite", "a.pietto", "sales", {"k": "Int?", "amount": "Int"}
    )
    checks.write(tmp_path, {"a.pietto": body}, checks.contract("sqlite", source))
    session = Editing(tmp_path, tmp_path)
    assert session.edit("a.pietto", body) == ["PIE-S2393"]
    assert session.repairs("a.pietto") == {}
    plain = body.replace("select distinct", "select")
    assert session.edit("a.pietto", plain) == ["PIE-S2393"]
    edited = session.repairs("a.pietto")["Select all_chosen"]
    assert session.edit("a.pietto", edited) == []
    assert session.finish() == 0

    def readers(text: str) -> dict[str, list[tuple[Any, ...]]]:
        (tmp_path / "a.pietto").write_text(text, encoding="utf-8")
        emitted = compile_all_sql(
            tmp_path, kind="query", dialect="sqlite", emission_contract="contract.json"
        )
        batch = json.loads(emitted.document)
        assert batch["status"] == "VERIFIED"
        with contextlib.closing(sqlite3.connect(":memory:")) as db:
            db.execute("CREATE TABLE sales (k INTEGER, amount INTEGER NOT NULL)")
            db.execute("INSERT INTO sales VALUES (NULL, 99), (3, 10), (4, 7)")
            return {
                item["owner"]["name"]: db.execute(item["document"]["sql"]).fetchall()
                for item in batch["items"]
            }

    assert readers(body) == {"first_two": [(99, None), (10, 3)], "size": [(3,)]}
    split = {"first_two": [(99, None), (99, None)], "size": [(4,)]}
    assert (
        readers(edited.replace("select largest =", "select distinct largest ="))
        == split
    )
    assert readers(plain) == readers(edited) == split


@pytest.mark.parametrize("project", [False, True])
def test_a_flag_name_must_be_free_in_the_query_and_its_readers(
    tmp_path: Path, project: bool
) -> None:
    text = SUBTOTALS + "    select nation, n = count()\n"
    root = public.project(tmp_path, {"a.pietto": text}) if project else tmp_path
    client = Editing(root, *([root] if project else []))
    joined = text.replace("amount: Int", "all_nation: Int")
    for source in (
        "all_nation: Int = 17\n\n" + text,
        text.replace("n = count()", "ALL_NATION = count()"),
        text.replace("select nation", "select " + "n" * 60 + " = nation"),
        text
        + "\nquery r:\n    from q\n    let all_nation = n + 1\n    select all_nation\n",
        joined
        + "\nquery r:\n    from q\n    cross join sales\n    select all_nation\n",
        joined
        + "\nquery r:\n    from sales\n    where any(t.n > all_nation for t in q)\n    select all_nation\n",
        # Over the rows of a JOIN the member of a generator names no input.
        joined + "\nquery r:\n    from q\n    cross join sales\n    group by q.n\n"
        "    select q.n, v = sum(1 for o in group if o.all_nation > 1)\n",
    ):
        assert client.edit("a.pietto", source) == ["PIE-S2393"]
        assert client.repairs("a.pietto") == {}
    assert client.finish() == 0
