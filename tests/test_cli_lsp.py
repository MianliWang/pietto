"""`pietto lsp`: lifecycle, protocol errors, single-file and project
diagnostics, overlays, overlapping roots, versions, stale results and
cancellation, through an in-test JSON-RPC client."""

from __future__ import annotations

import contextlib
import io
import json
import queue
import subprocess
import sys
import threading
from pathlib import Path
from typing import Any, cast

import pytest

from _pietto_project_package import _TreePackage, _write_package_tree
from pietto import cli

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
    )
    assert client.finish() == 0
    assert publishes(client.received, uri)[-1]["diagnostics"] == []
    for request_id in (1, 2):
        symbols = response(client.received, request_id)["result"]
        assert sorted(item["name"] for item in symbols) == ["result", "seed"]
    target = response(client.received, 3)["result"]
    assert target["uri"] == uri
    assert target["range"]["start"] == {"line": 0, "character": 0}
    for request_id in (4, 5, 6, 7):
        assert response(client.received, request_id)["result"] is None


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


def test_project_constants_are_outlined_and_read_across_modules(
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
        "    select:\n        id\n"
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
        changed(uri, text.replace("id < most", "note == low"), 2),
    )
    while publishes(client.received, uri)[-1]["version"] != 2:
        assert client.receive() is not None
    assert client.finish() == 0
    first, *_, last = publishes(client.received, uri)
    assert first["diagnostics"] == []
    symbols = response(client.received, 1)["result"]
    assert [(item["name"], item["kind"], item["detail"]) for item in symbols] == [
        ("Order", 5, "shape Order"),
        ("orders", 13, "source orders"),
        ("most", 14, "constant most"),
        ("q", 5, "query q"),
    ]
    # The read is an Int, as the constant of the other module is.
    assert [item["code"] for item in last["diagnostics"]] == ["PIE-S2105"]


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


@pytest.mark.parametrize("schema", [None, 2])
def test_an_invalid_check_block_is_published(
    tmp_path: Path, schema: int | None
) -> None:
    text = CHECKED.replace("ensure o_orderkey > 0", "ensure o_orderkey + 1")
    (diagnostic,) = _published(tmp_path, text, schema)
    assert diagnostic["code"] == "PIE-S2808"
    assert diagnostic["range"]["start"] == {"line": 7, "character": 11}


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


@pytest.mark.parametrize("physical", [False, True])
def test_recursive_let_hover_only_names_the_authored_binding(
    tmp_path: Path, physical: bool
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
        text = """shape Edge:
    src: Int
    dst: Int
source edges: Edge = postgres.table("app.edges")
query q:
    let __walk:
        recursive union all limit 1:
            anchor edges.src
            step edges.src, edges.dst
    from __walk
    select vertex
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
    lines = text.splitlines()
    requests = [
        ("anchor", "hover"),
        ("step", "hover"),
        ("from __walk", "hover"),
    ]
    if physical:
        requests.extend([("dst", "hover"), ("dst", "definition")])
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
    assert response(client.received, 5)["result"]["contents"]["value"] == "let __walk"
    if physical:
        assert response(client.received, 6)["result"] is None
        assert response(client.received, 7)["result"] is None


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
    having sum(amount) >= 2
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
    assert {item["code"] for item in diagnostics} == {"PIE-S2308", "PIE-S2321"}
    hint = "Use the selected output `revenue` here."
    assert errors.getvalue().count(hint) == (0 if duplicate else 2)
    for item, before in zip(diagnostics, original, strict=True):
        line = before["location"]["line"]
        start = before["location"]["column"] - 1
        matched = text.splitlines()[line - 1][start:].startswith("sum(")
        expected = hint if matched and not duplicate else None
        assert before["suggestion"] == expected
        assert item["message"] == before["message"] + ("\n" + hint if expected else "")
        assert item["range"]["start"] == {"line": line - 1, "character": start}
