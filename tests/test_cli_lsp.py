"""`pietto lsp`: lifecycle, protocol errors, single-file and project
diagnostics, overlays, overlapping roots, versions, stale results and
cancellation, through an in-test JSON-RPC client."""

from __future__ import annotations

import contextlib
import dataclasses
import io
import json
import queue
import re
import subprocess
import sys
import threading
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path, PurePath
from typing import Any, cast

import pytest

from pietto import _lsp, cli, source_format
from pietto.generated.PiettoLexer import PiettoLexer

DEADLINE = 30
PROGRAM = "import sys; from pietto.cli import main; sys.exit(main(sys.argv[1:]))"
TOML = 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
MODELS = """shape User:
    id: UUID
    email: Text | None
    deleted_at: Timestamp | None

source users: User = postgres.table("public.users")

export (
    shape User,
    source users,
)
"""
A_OK = """from "models.pietto" import (
    source users,
)

table active_users:
    from users
    where deleted_at is None
    select:
        id
        email
"""
A_BAD = A_OK.replace("where deleted_at is None", "where nope_a is None")
B_BAD = A_BAD.replace("active_users", "emails").replace("nope_a", "nope_b")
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


def request(
    request_id: int,
    method: str,
    uri: str,
    line: int | None = None,
    character: int | None = None,
) -> Message:
    params: Message = {"textDocument": {"uri": uri}}
    if line is not None and character is not None:
        params["position"] = {"line": line, "character": character}
    return {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}


class Script:
    """A scripted inbox. The server reads each batch as already received and
    analyses only when the batch is used up; a callable runs when reached."""

    def __init__(self, *batches: Sequence[object]) -> None:
        self.batches = [list(batch) for batch in batches]

    def get(self) -> object:
        while self.batches and not self.batches[0]:
            self.batches.pop(0)
        return self._next() if self.batches else _lsp._EOF

    def get_nowait(self) -> object:
        if not self.batches or not self.batches[0]:
            raise queue.Empty
        return self._next()

    def _next(self) -> object:
        item = self.batches[0].pop(0)
        if callable(item):
            cast(Callable[[], None], item)()
            return self.get_nowait() if self.batches[0] else self.get()
        return item


def session(
    first: Message, *batches: Sequence[object], script: Script | None = None
) -> list[Message]:
    """Run one in-process session: `first` with `initialized`, each batch,
    then shutdown and exit; return everything the server wrote."""

    script = script or Script()
    script.batches = [
        [first, notify("initialized")],
        *(list(batch) for batch in batches),
        [SHUTDOWN, EXIT],
    ]
    out = io.BytesIO()
    assert _lsp._Server(script, out, "test").run() == 0
    return frames(out.getvalue())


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


def project(tmp_path: Path, name: str = "harbor", **sources: str) -> Path:
    root = tmp_path / name
    root.mkdir(parents=True)
    (root / "pietto.toml").write_text(TOML, encoding="utf-8")
    for file, text in sources.items():
        (root / f"{file}.pietto").write_bytes(text.encode("utf-8"))
    return root


class FoldedPath(Path):
    """A path whose equality ignores letter case, as a Windows path's does;
    a test sets it as the server's `Path` to apply that rule on any
    platform."""

    def __eq__(self, other: object) -> bool:
        return isinstance(other, PurePath) and str(self).lower() == str(other).lower()

    def __hash__(self) -> int:
        return hash(str(self).lower())


def test_formatting_over_a_process() -> None:
    uri, text = "untitled:Untitled-1", "shape A:\r\n  id: Int  # \xe9\U0001d11e\r\n"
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
                        "end": {"line": 2, "character": 0},
                    },
                    "newText": "shape A:\r\n    id: Int  # \xe9\U0001d11e\r\n",
                }
            ],
        },
        {"jsonrpc": "2.0", "id": 99, "result": None},
    ]


def test_editor_requests_wait_for_the_pending_epoch_and_drop_stale_positions(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    first = "shape User:\n    id: Int\n"
    second = "shape Account:\n    id: Int\n"
    uri = (tmp_path / "shape.pietto").as_uri()
    script = Script()
    real = _lsp._check_text_with_editor_facts

    def checking(text: str, *, path: str | None = None) -> object:
        # A request received while this epoch is analysed waits for it.
        script.batches[0].append(request(3, "textDocument/documentSymbol", uri))
        return real(text, path=path)

    monkeypatch.setattr(_lsp, "_check_text_with_editor_facts", checking)
    messages = session(
        init(),
        [
            opened(uri, first, 1),
            request(1, "textDocument/documentSymbol", uri),
            changed(uri, second, 2),
            request(2, "textDocument/documentSymbol", uri),
        ],
        script=script,
    )
    # The document changed before its first request could be answered.
    assert response(messages, 1)["result"] == []
    assert response(messages, 2)["result"][0]["name"] == "Account"
    assert response(messages, 3)["result"][0]["name"] == "Account"
    # Each request has exactly one answer; on one document the waiting
    # requests are answered in arrival order.
    assert [item["id"] for item in messages if "id" in item] == [0, 1, 2, 3, 99]


JOINED = """shape Order:
    id: Int
    customer_id: Int | None
    amount: Int
shape Customer:
    id: Int
    name: Text
source orders: Order = postgres.table("shop.orders")
source customers: Customer = postgres.table("shop.customers")
relationship order_customer(order: Order, customer: Customer):
    order.customer_id == customer.id
def double(x: Int) -> Int: return x * 2

query order_names:
    from orders
    let customer = customers
    inner join customer on order_customer(orders, customer)
    select:
        order_id = orders.id
        customer_name = customer.name

query plain:
    from orders
    let twice = double(amount)
    where twice > id
    select:
        id
        twice
"""


def _field_and_call_uses(text: str) -> list[tuple[object, ...]]:
    diagnostics, facts = _lsp._check_text_with_editor_facts(text)
    assert diagnostics == ()
    return [
        (
            (use.location.line, use.location.column, use.location.end_column),
            use.detail,
            None
            if use.target is None
            else (use.target.location.line, use.target.location.column),
        )
        for use in facts.uses
        if use.detail.startswith(("field ", "relationship "))
    ]


def test_single_file_join_field_reads_and_relationship_calls_define_their_targets(
    tmp_path: Path,
) -> None:
    """A JOIN relation's field read defines the source's shape field and a
    relationship call its template, one fact per authored occurrence; the
    reads that expanding the call adds, a read outside a JOIN, a let use, a
    def call and a relationship parameter have none."""

    assert _field_and_call_uses(JOINED) == [
        ((19, 20, 29), "field id", (2, 5)),
        ((20, 25, 38), "field name", (7, 5)),
        ((17, 28, 42), "relationship order_customer", (10, 1)),
    ]
    for count in (1, 6):
        repeated = JOINED.replace(
            "        customer_name = customer.name\n",
            "".join(f"        n{item} = customer.name\n" for item in range(count)),
        )
        uses = _field_and_call_uses(repeated)
        assert [detail for _, detail, _ in uses].count("field name") == count
        assert len(uses) == count + 2
    uri = (tmp_path / "joined.pietto").as_uri()
    positions = [(19, 30), (16, 30), (16, 45), (10, 6), (23, 25), (23, 18)]
    positions += [(24, 12), (26, 9)]
    messages = session(
        init(),
        [opened(uri, JOINED, 1)],
        [
            request(number, method, uri, line, character)
            for index, (line, character) in enumerate(positions)
            for number, method in (
                (2 * index + 1, "textDocument/hover"),
                (2 * index + 2, "textDocument/definition"),
            )
        ],
    )
    assert publishes(messages, uri)[-1]["diagnostics"] == []
    assert response(messages, 1)["result"]["contents"]["value"] == "field name"
    assert response(messages, 2)["result"] == {
        "uri": uri,
        "range": {
            "start": {"line": 6, "character": 4},
            "end": {"line": 6, "character": 14},
        },
    }
    assert (
        response(messages, 3)["result"]["contents"]["value"]
        == "relationship order_customer"
    )
    assert response(messages, 4)["result"]["range"]["start"] == {
        "line": 9,
        "character": 0,
    }
    assert [response(messages, number)["result"] for number in range(5, 17)] == [
        None
    ] * 12


def test_editor_request_does_not_start_a_second_analysis(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    text = """shape User:
    id: Int

source users: User = postgres.table("users")

table rows:
    from users
    select id
"""
    uri = (tmp_path / "shape.pietto").as_uri()
    script = Script()
    real = _lsp._check_text_with_editor_facts

    def checked(value: str, *, path: str | None = None) -> object:
        result = real(value, path=path)
        monkeypatch.setattr(
            _lsp,
            "_check_text_with_editor_facts",
            lambda *_args, **_kwargs: (_ for _ in ()).throw(
                AssertionError("second analysis")
            ),
        )
        return result

    monkeypatch.setattr(_lsp, "_check_text_with_editor_facts", checked)
    messages = session(
        init(),
        [opened(uri, text, 1), request(1, "textDocument/hover", uri, 1, 8)],
        [
            request(2, "textDocument/definition", uri, 6, 9),
            request(3, "textDocument/documentSymbol", uri),
        ],
        script=script,
    )
    assert response(messages, 1)["result"]["contents"]["value"] == "builtin Int"
    assert response(messages, 2)["result"]["uri"] == uri
    assert response(messages, 3)["result"][0]["name"] == "User"


def test_project_type_definition_and_capability_response_shapes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = project(tmp_path, models=MODELS, a=A_OK)
    models_uri = (root / "models.pietto").as_uri()
    script = Script()
    real = _lsp.check_project_editor_diagnostics
    later = [request(4, "textDocument/documentSymbol", models_uri)]

    def checking(root: str | Path, *, overlays: Mapping[str, str]) -> object:
        # A request on another module, received while the root analysis
        # that the edit of a.pietto schedules runs, waits for it.
        if "a.pietto" in overlays:
            script.batches[0].extend(later)
            later.clear()
        return real(root, overlays=overlays)

    monkeypatch.setattr(_lsp, "check_project_editor_diagnostics", checking)
    messages = session(
        init(root, plaintext_hover=True, hierarchical_symbols=True),
        [],
        [
            opened((root / "a.pietto").as_uri(), A_OK, 1),
            request(1, "textDocument/hover", models_uri, 1, 8),
            request(2, "textDocument/definition", models_uri, 1, 8),
            request(3, "textDocument/documentSymbol", models_uri),
        ],
        script=script,
    )
    assert later == []
    assert response(messages, 4)["result"] == response(messages, 3)["result"]
    assert response(messages, 1)["result"] == {
        "contents": {"kind": "plaintext", "value": "builtin UUID"},
        "range": {
            "start": {"line": 1, "character": 8},
            "end": {"line": 1, "character": 12},
        },
    }
    assert response(messages, 2)["result"] is None
    symbols = response(messages, 3)["result"]
    assert [symbol["name"] for symbol in symbols] == ["User", "users"]
    assert all("selectionRange" in symbol for symbol in symbols)


def symbols(request_id: int, query: object) -> Message:
    return {
        "jsonrpc": "2.0",
        "id": request_id,
        "method": "workspace/symbol",
        "params": {"query": query},
    }


def test_workspace_symbols_and_links_wait_and_call_no_analysis(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A workspace symbol request waits while any analysis is pending, even
    of a unit outside every root, and a link request as the other requests
    on its document do. Answering either calls no analysis entry point;
    shutdown answers a waiting one with no items, and malformed parameters
    and resolve requests are errors."""

    root = project(tmp_path, models=MODELS, a=A_OK)
    a_uri, alone = (root / "a.pietto").as_uri(), (tmp_path / "x.pietto").as_uri()
    script = Script()
    real = _lsp._check_text_with_editor_facts
    inside: list[str] = []

    def checking(text: str, *, path: str | None = None) -> object:
        # A request received while this analysis runs waits for it.
        script.batches[0].append(symbols(3, ""))
        return real(text, path=path)

    def guard(owner: object, name: str) -> None:
        wrapped = getattr(owner, name)

        def guarded(*args: Any, **kwargs: Any) -> object:
            assert not inside, f"{name} while answering"
            return wrapped(*args, **kwargs)

        monkeypatch.setattr(owner, name, guarded)

    def answering(name: str) -> None:
        wrapped = getattr(_lsp._Server, name)

        def answer(*args: Any, **kwargs: Any) -> object:
            inside.append(name)
            try:
                return wrapped(*args, **kwargs)
            finally:
                inside.pop()

        monkeypatch.setattr(_lsp._Server, name, answer)

    monkeypatch.setattr(_lsp, "_check_text_with_editor_facts", checking)
    for name in (
        "_check_text_with_editor_facts",
        "check_project_editor_diagnostics",
        "selected_project_paths",
        "parse_source",
        "analyze",
        "format_source",
    ):
        guard(_lsp, name)
    for name in ("_touch", "_analyse"):
        guard(_lsp._Server, name)
    for name in ("_answer", "_answer_symbols"):
        answering(name)
    messages = session(
        init(root),
        [
            opened(a_uri, A_OK),
            opened(alone, "shape Alone:\n    id: Int\n"),
            symbols(1, ""),
            request(2, "textDocument/documentLink", a_uri),
        ],
        [
            symbols(4, 7),
            {"jsonrpc": "2.0", "id": 5, "method": "workspace/symbol"},
            {**request(6, "textDocument/documentLink", a_uri), "params": {}},
            {"jsonrpc": "2.0", "id": 7, "method": "workspaceSymbol/resolve"},
            {"jsonrpc": "2.0", "id": 8, "method": "documentLink/resolve"},
        ],
        script=script,
    )
    order = [item.get("id", item.get("params", {}).get("uri")) for item in messages]
    # The link request waits only for its root; the symbol requests also for
    # the file outside it.
    assert order.index(a_uri) < order.index(2) < order.index(alone)
    assert order.index(alone) < order.index(1) < order.index(3)
    everything = response(messages, 1)["result"]
    assert [item["name"] for item in everything] == [
        "active_users",
        "User",
        "users",
        "Alone",
    ]
    assert response(messages, 3)["result"] == everything
    assert response(messages, 2)["result"] == [
        {
            "range": {
                "start": {"line": 0, "character": 5},
                "end": {"line": 0, "character": 20},
            },
            "target": (root / "models.pietto").as_uri(),
        }
    ]
    assert [response(messages, n)["error"]["code"] for n in (4, 5, 6, 7, 8)] == [
        -32602,
        -32602,
        -32602,
        -32601,
        -32601,
    ]
    script = Script(
        [init(root), notify("initialized")],
        [
            opened(a_uri, A_OK),
            symbols(1, ""),
            request(2, "textDocument/documentLink", a_uri),
            SHUTDOWN,
        ],
        [EXIT],
    )
    out = io.BytesIO()
    assert _lsp._Server(script, out, "test").run() == 0
    answers = [item for item in frames(out.getvalue()) if "id" in item]
    assert [(item["id"], item["result"]) for item in answers[1:]] == [
        (1, []),
        (2, []),
        (99, None),
    ]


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


def offset(text: str, position: Mapping[str, int]) -> int:
    """The index in `text` of an LSP position, as a client counts it: lines
    end at CRLF, CR or LF, and an astral character takes two UTF-16 units."""

    starts = [0, *(item.end() for item in re.finditer(r"\r\n|\r|\n", text))]
    index, units = starts[position["line"]], 0
    while units < position["character"]:
        units += 2 if ord(text[index]) > 0xFFFF else 1
        index += 1
    return index


def applied(text: str, edits: list[Message]) -> str:
    """The buffer once a client applies `edits`, last first."""

    for edit in reversed(edits):
        start, end = (offset(text, edit["range"][key]) for key in ("start", "end"))
        text = text[:start] + edit["newText"] + text[end:]
    return text


def test_formatting_has_no_result_when_fmt_refuses_its_output(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    uri = "untitled:Untitled-1"
    text = "shape A:\n  id: Int\n"
    refused: list[tuple[object, str, object]] = [
        (source_format, "_render", lambda lines, newline: "shape B:\n    id: Int\n"),
        (
            source_format.parser_api,
            "_source_exceeds_utf8_budget",
            lambda value: len(value) > len(text),
        ),
    ]
    for owner, name, replacement in refused:
        with monkeypatch.context() as patched:
            patched.setattr(owner, name, replacement)
            with pytest.raises(source_format.FormatRefusedError):
                source_format.format_source(text)
            messages = session(init(), [opened(uri, text), formatting(1, uri)])
        assert response(messages, 1)["result"] is None


def test_formatting_answers_at_once_and_calls_no_analysis(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """While it handles a formatting request, before or after the analyses of
    its buffer, the server makes one format_source call on that buffer, calls
    no analysis entry point, schedules, holds or forgets nothing and sends
    only the answer, so the symbols request that the root analysis holds gets
    its symbols and the session publishes what it publishes without
    formatting."""

    root = project(tmp_path, models=MODELS, a=A_OK)
    a_uri, alone = (root / "a.pietto").as_uri(), (tmp_path / "x.pietto").as_uri()
    messy, alone_text = A_OK.replace("\n", "  \n"), SINGLE.replace("\n", "  \n")
    batch = [
        opened(a_uri, messy),
        request(1, "textDocument/documentSymbol", a_uri),
        formatting(2, a_uri),
        opened(alone, alone_text),
        formatting(3, alone),
    ]
    later = [formatting(4, a_uri), formatting(5, alone)]
    plain = session(
        init(root),
        [item for item in batch if item["method"] != "textDocument/formatting"],
    )
    symbols = response(plain, 1)["result"]
    assert symbols
    inside: list[object] = []
    formatted: list[str] = []
    sent: list[Message] = []
    seen: list[tuple[int, ...]] = []
    real_format, real_send = _lsp._Server._format, _lsp._Server._send
    real_format_source = _lsp.format_source

    def kept(server: _lsp._Server) -> object:
        return (
            {uri: dataclasses.replace(item) for uri, item in server.documents.items()},
            dict(server.epochs),
            dict(server.dirty),
            list(server.held),
            dict(server.snapshots),
            list(server.selections),
            list(server.extras),
            dict(server.published),
            dict(server.shown),
        )

    def format_once(
        server: _lsp._Server, request_id: int | str, params: dict[str, object]
    ) -> None:
        state = kept(server)
        seen.append(
            (
                len(server.snapshots),
                len(server.published),
                sum(map(len, server.selections)),
                sum(map(len, server.extras)),
                len(server.shown),
            )
        )
        start = len(sent)
        inside.append(request_id)
        try:
            real_format(server, request_id, params)
        finally:
            inside.pop()
        assert kept(server) == state
        assert [message.get("id") for message in sent[start:]] == [request_id]

    def format_source(text: str, **options: Any) -> object:
        assert inside, "format_source outside formatting"
        formatted.append(text)
        return real_format_source(text, **options)

    def send(server: _lsp._Server, message: Message) -> None:
        sent.append(message)
        real_send(server, message)

    def guard(owner: object, name: str) -> None:
        real = getattr(owner, name)

        def guarded(*args: Any, **kwargs: Any) -> object:
            assert not inside, f"{name} while formatting"
            return real(*args, **kwargs)

        monkeypatch.setattr(owner, name, guarded)

    for name in (
        "_check_text_with_editor_facts",
        "check_project_editor_diagnostics",
        "selected_project_paths",
        "parse_source",
        "analyze",
    ):
        guard(_lsp, name)
    for name in ("_touch", "_analyse"):
        guard(_lsp._Server, name)
    monkeypatch.setattr(_lsp, "format_source", format_source)
    monkeypatch.setattr(_lsp._Server, "_format", format_once)
    monkeypatch.setattr(_lsp._Server, "_send", send)
    messages = session(init(root), batch, later)
    assert formatted == [messy, alone_text] * 2
    # The later requests find the root and the file unit analysed, the
    # file's diagnostics published, and the root's selection, extra paths
    # and message kept from its analyses, so a formatting that forgot any of
    # them would show; the first ones find documents, epochs, units to
    # analyse and a waiting request.
    assert seen == [(0, 0, 2, 1, 1)] * 2 + [(2, 1, 2, 1, 1)] * 2
    order = [message.get("id", message.get("method")) for message in messages]
    published = order.index("textDocument/publishDiagnostics")
    # The root analysis that the open schedules holds the symbols request, but
    # not the formatting of either buffer.
    assert order.index(2) < order.index(3) < published < order.index(1)
    assert response(messages, 1)["result"] == symbols
    assert publishes(messages) == publishes(plain)
    assert applied(messy, response(messages, 2)["result"]) == A_OK
    assert applied(alone_text, response(messages, 3)["result"]) == SINGLE
    for number in (4, 5):
        assert (
            response(messages, number)["result"]
            == response(messages, number - 2)["result"]
        )


@pytest.mark.parametrize("folded", [False, True])
def test_a_file_open_under_a_linked_root_s_real_path_is_its_module(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, folded: bool
) -> None:
    root = project(tmp_path, models=MODELS, a=A_OK)
    link = tmp_path / "link"
    try:
        link.symlink_to(root, target_is_directory=True)
    except OSError as error:
        pytest.skip(f"symlink directories are not supported: {error}")
    uri = (root / "a.pietto").as_uri()
    if folded:
        # Where paths ignore letter case, as on Windows, so does the real
        # path; VS Code sends file:///c%3A/... for C:\.
        monkeypatch.setattr(_lsp, "Path", FoldedPath)
        uri = uri[:8] + uri[8:].swapcase()
    messages = session(init(link), [], [opened(uri, A_BAD, 1)], [changed(uri, A_OK, 2)])
    # The buffer is the root's module, not a file checked alone.
    assert [
        (item.get("version"), [d["code"] for d in item["diagnostics"]])
        for item in publishes(messages, uri)
    ] == [(1, ["PIE-S2102"]), (2, [])]
    assert publishes(messages, (link / "a.pietto").as_uri()) == []


ALONE = ["PIE-S2708", "PIE-S2301"]


@pytest.mark.parametrize(
    ("failing", "error", "sets"),
    [
        ("analyze", ValueError, [(2, ALONE)]),
        # While its root has never been checked, the root selects no module,
        # so the document is checked alone.
        (
            "check_project_editor_diagnostics",
            RuntimeError,
            [(1, ALONE), (2, ["PIE-S2102"])],
        ),
    ],
)
def test_an_internal_analysis_error_leaves_the_server_running(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    failing: str,
    error: type[Exception],
    sets: list[tuple[int, list[str]]],
) -> None:
    root = project(tmp_path, models=MODELS, a=A_BAD)
    uri = (root / "a.pietto").as_uri()

    def fail(*args: object, **kwargs: object) -> None:
        raise error("internal")

    monkeypatch.setattr(_lsp, failing, fail)
    roots = (root,) if failing == "check_project_editor_diagnostics" else ()
    messages = session(
        init(*roots),
        [opened(uri, A_BAD, 1), request(5, "textDocument/hover", uri, 0, 0)],
        [monkeypatch.undo, changed(uri, A_BAD, 2)],
    )
    # The failed analysis publishes nothing, a request that waited for it
    # gets no result, and the next change is checked again.
    assert response(messages, 5)["result"] is None
    assert [
        (item["uri"], item.get("version"), [d["code"] for d in item["diagnostics"]])
        for item in publishes(messages)
    ] == [(uri, version, codes) for version, codes in sets]
    err = capsys.readouterr().err
    assert err.startswith("pietto lsp: internal error")
    assert f"{error.__name__}: internal" in err


@pytest.mark.parametrize("in_root", [False, True])
@pytest.mark.parametrize(
    "failing",
    [
        # Checking, storing the facts, publishing the diagnostics.
        ("analyze", "check_project_editor_diagnostics"),
        ("_EditorSnapshot", "_root_editor_facts"),
        ("_lsp_diagnostic", "_lsp_diagnostic"),
    ],
    ids=["check", "store", "publish"],
)
def test_a_failed_analysis_clears_its_diagnostics_and_the_server_goes_on(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    in_root: bool,
    failing: tuple[str, str],
) -> None:
    root = project(tmp_path, models=MODELS, a=A_OK)
    uri = (root / "a.pietto").as_uri() if in_root else (tmp_path / "x.pietto").as_uri()
    bad, good = (
        (A_BAD, A_OK)
        if in_root
        else (SINGLE, SINGLE.replace(" and nope_u is None", ""))
    )

    def fail(*args: object, **kwargs: object) -> None:
        raise RuntimeError("internal")

    messages = session(
        init(*((root,) if in_root else ())),
        [opened(uri, bad, 1)],
        [
            lambda: monkeypatch.setattr(_lsp, failing[in_root], fail),
            changed(uri, bad, 2),
            request(5, "textDocument/hover", uri, 0, 0),
            symbols(7, ""),
        ],
        [
            monkeypatch.undo,
            changed(uri, good, 3),
            request(6, "textDocument/documentSymbol", uri),
        ],
    )
    # The failed version's set is cleared, not left from version 1; requests
    # that waited for it get none of its facts, and the next version is
    # served.
    assert [
        (item.get("version"), bool(item["diagnostics"]))
        for item in publishes(messages, uri)
    ] == [(1, True), (2, False), (3, False)]
    assert response(messages, 5)["result"] is None
    assert response(messages, 7)["result"] == []
    assert [item["name"] for item in response(messages, 6)["result"]] == (
        ["active_users"] if in_root else ["User", "users", "active_users"]
    )
    err = capsys.readouterr().err
    assert err.startswith("pietto lsp: internal error; continuing")
    assert "RuntimeError: internal" in err


@pytest.mark.parametrize(
    "failing", ["completion_items", "_editor_use_at", "_absolute_uri_path"]
)
def test_an_internal_error_handling_a_message_leaves_the_server_running(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    failing: str,
) -> None:
    uri, other = (tmp_path / "x.pietto").as_uri(), (tmp_path / "y.pietto").as_uri()
    text = SINGLE.replace(" and nope_u is None", "")

    def fail(*args: object, **kwargs: object) -> None:
        raise RuntimeError("internal")

    messages = session(
        init(),
        [opened(uri, text, 1)],
        [
            lambda: monkeypatch.setattr(_lsp, failing, fail),
            # Answered at once, answered after an analysis, and a notification.
            request(5, "textDocument/completion", uri, 0, 0),
            changed(uri, text, 2),
            request(6, "textDocument/hover", uri, 1, 8),
            opened(other, text, 1),
        ],
        [monkeypatch.undo, request(7, "textDocument/hover", uri, 1, 8)],
    )
    # Only the request that failed gets the internal error, and the next one
    # is answered.
    failed = {"completion_items": [5], "_editor_use_at": [6]}.get(failing, [])
    assert [(item["id"], item["error"]) for item in messages if "error" in item] == [
        (id_, {"code": -32603, "message": "Internal error"}) for id_ in failed
    ]
    assert response(messages, 7)["result"] is not None
    assert bool(publishes(messages, other)) == (failing != "_absolute_uri_path")
    err = capsys.readouterr().err
    assert err.startswith("pietto lsp: internal error; continuing")
    assert "RuntimeError: internal" in err


@pytest.mark.parametrize("closing", [True, False])
@pytest.mark.parametrize(
    "failing", ["completion_items", "_lsp_diagnostic", "_editor_use_at"]
)
def test_an_error_that_must_end_the_session_is_not_taken_for_an_internal_one(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    failing: str,
    closing: bool,
) -> None:
    uri, other = (tmp_path / "x.pietto").as_uri(), (tmp_path / "y.pietto").as_uri()
    out = io.BytesIO()
    real = getattr(_lsp, failing)

    def answering(*args: Any) -> object:
        if not closing:
            raise KeyboardInterrupt
        out.close()
        return real(*args)

    monkeypatch.setattr(_lsp, failing, answering)
    script = Script(
        [
            INIT,
            opened(uri, SINGLE, 1),
            opened(other, SINGLE.replace(" and nope_u is None", ""), 1),
            request(5, "textDocument/completion", uri, 0, 0),
            request(6, "textDocument/hover", other, 1, 8),
        ]
    )
    server = _lsp._Server(script, out, "test")
    # While answering a request at once or after an analysis, or publishing
    # an analysis, closed output ends the session with 1, and an interrupt
    # propagates.
    if closing:
        assert server.run() == 1
    else:
        with pytest.raises(KeyboardInterrupt):
            server.run()
        assert not any("error" in item for item in frames(out.getvalue()))
    assert capsys.readouterr().err == ""


def test_a_standard_error_that_cannot_be_written_changes_no_outcome(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    uri = (tmp_path / "x.pietto").as_uri()

    class Closed(io.StringIO):
        def write(self, text: str) -> int:
            raise BrokenPipeError

    def fail(*args: object, **kwargs: object) -> None:
        raise RuntimeError("internal")

    # A framing error still stops the session at once, and an internal error
    # still lets it go on to the next version.
    monkeypatch.setattr(sys, "stderr", Closed())
    stopped = Script([INIT, _lsp._FRAMING_ERROR, lambda: pytest.fail("read on")])
    assert _lsp._Server(stopped, io.BytesIO(), "test").run() == 1
    monkeypatch.setattr(_lsp, "analyze", fail)
    messages = session(
        init(),
        [opened(uri, SINGLE, 1)],
        [monkeypatch.undo, changed(uri, SINGLE, 2)],
    )
    assert [item.get("version") for item in publishes(messages, uri)] == [2]


@pytest.mark.parametrize("spelling", ["./a.pietto", "A.pietto"])
@pytest.mark.parametrize("plain_first", [True, False])
def test_a_file_open_under_two_uris_gets_only_the_alias_error(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, spelling: str, plain_first: bool
) -> None:
    if spelling == "A.pietto":
        # Where paths ignore letter case, as on Windows, so do the URIs.
        monkeypatch.setattr(_lsp, "Path", FoldedPath)
    root = project(tmp_path, models=MODELS, a=A_OK)
    plain, other = (root / "a.pietto").as_uri(), f"{root.as_uri()}/{spelling}"
    opens: list[object] = [
        opened(plain, A_BAD, 1),
        opened(other, A_BAD.replace("nope_a", "nope_d"), 1),
    ]
    messages = session(
        init(root),
        [],
        opens if plain_first else opens[::-1],
        [closed(other)],
    )
    alias = {
        "range": {
            "start": {"line": 0, "character": 0},
            "end": {"line": 0, "character": 0},
        },
        "severity": 1,
        "source": "pietto",
        "message": (
            f"This file is open under two URIs: {other} and {plain}."
            " Keep one of them open."
        ),
    }
    plain_sets = publishes(messages, plain)
    # Whichever opened first, no buffer wins; the disk text has no error.
    assert plain_sets[0] == {"uri": plain, "diagnostics": [alias], "version": 1}
    assert publishes(messages, other) == [
        {"uri": other, "diagnostics": [alias], "version": 1},
        {"uri": other, "diagnostics": []},
    ]
    # Once one URI is left, its buffer is checked again.
    assert [d["code"] for d in plain_sets[-1]["diagnostics"]] == ["PIE-S2102"]
    assert "nope_a" in plain_sets[-1]["diagnostics"][0]["message"]
    assert len(plain_sets) == 2


@pytest.mark.parametrize("spelling", ["./a.pietto", "A.pietto"])
def test_another_uri_of_a_module_is_cleared_before_the_module_is_published(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, spelling: str
) -> None:
    if spelling == "A.pietto":
        monkeypatch.setattr(_lsp, "Path", FoldedPath)
    root = project(tmp_path, models=MODELS, a=A_BAD)
    plain, other = (root / "a.pietto").as_uri(), f"{root.as_uri()}/{spelling}"
    messages = session(init(root), [], [opened(other, A_BAD, 1)], [closed(other)])
    # A client such as VS Code may take both URIs for one file (on Windows,
    # file:///C:/... and file:///c%3A/...), so a set of one URI is never
    # cleared after the other URI got its set.
    assert [
        (item["uri"], [d["code"] for d in item["diagnostics"]])
        for item in publishes(messages)
        if item["uri"] in (plain, other)
    ] == [
        (plain, ["PIE-S2102"]),
        (plain, []),
        (other, ["PIE-S2102"]),
        (other, []),
        (plain, ["PIE-S2102"]),
    ]


def test_a_uri_in_another_letter_case_checks_its_buffer(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # Where paths ignore letter case, as on Windows, the buffer is keyed by
    # the selected entry, not by the URI's spelling.
    monkeypatch.setattr(_lsp, "Path", FoldedPath)
    root = project(tmp_path, models=MODELS, a=A_OK)
    uri = (root / "A.pietto").as_uri()
    messages = session(init(root), [], [opened(uri, A_BAD, 1)], [changed(uri, A_OK, 2)])
    assert [
        (item.get("version"), [d["code"] for d in item["diagnostics"]])
        for item in publishes(messages, uri)
    ] == [(1, ["PIE-S2102"]), (2, [])]
    assert publishes(messages, (root / "a.pietto").as_uri()) == []


def test_editor_facts_refuse_selected_name_collisions_and_their_targets(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    copied = """from "a.pietto" import (
    table active_users,
)

table copied:
    from active_users
    select:
        id
"""
    exported = A_OK + "\nexport (\n    table active_users,\n)\n"
    root = project(tmp_path, models=MODELS, a=exported, copied=copied)
    if (root / "A.pietto").exists():
        pytest.skip("needs two file names that differ only in letter case")
    (root / "A.pietto").write_text(
        exported.replace("active_users", "other_users"), encoding="utf-8"
    )
    monkeypatch.setattr(_lsp, "Path", FoldedPath)
    uri = (root / "a.pietto").as_uri()
    copied_uri = (root / "copied.pietto").as_uri()
    messages = session(
        init(root),
        [opened(uri, exported, 1), opened(copied_uri, copied, 1)],
        [
            request(1, "textDocument/documentSymbol", uri),
            request(2, "textDocument/hover", uri, 5, 9),
            request(3, "textDocument/definition", copied_uri, 5, 9),
            request(4, "textDocument/hover", copied_uri, 5, 9),
            request(5, "textDocument/documentSymbol", copied_uri),
            request(6, "textDocument/documentLink", copied_uri),
            symbols(7, ""),
        ],
    )
    assert "two names" in publishes(messages, uri)[-1]["diagnostics"][0]["message"]
    assert response(messages, 1)["result"] == []
    assert response(messages, 2)["result"] is None
    assert response(messages, 3)["result"] is None
    assert response(messages, 4)["result"] is None
    assert [item["name"] for item in response(messages, 5)["result"]] == ["copied"]
    # Neither name lists its declarations, and no import path links there.
    assert response(messages, 6)["result"] == []
    assert [item["name"] for item in response(messages, 7)["result"]] == [
        "copied",
        "User",
        "users",
    ]


def test_two_selected_names_of_one_path_get_only_the_names_error(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = project(tmp_path, models=MODELS, a=A_BAD)
    if (root / "A.pietto").exists():
        pytest.skip("needs two file names that differ only in letter case")
    (root / "A.pietto").write_bytes(B_BAD.encode("utf-8"))
    # Where paths ignore letter case, as in a case-sensitive directory on
    # Windows, both selected files have one path.
    monkeypatch.setattr(_lsp, "Path", FoldedPath)
    seen: list[dict[str, str]] = []
    real = _lsp.check_project_editor_diagnostics

    def checking(root: Path, *, overlays: dict[str, str]) -> object:
        seen.append(dict(overlays))
        return real(root, overlays=overlays)

    monkeypatch.setattr(_lsp, "check_project_editor_diagnostics", checking)
    upper, lower = (root / "A.pietto").as_uri(), (root / "a.pietto").as_uri()
    messages = session(
        init(root),
        [],
        [opened(lower, A_OK, 7), opened((root / "models.pietto").as_uri(), MODELS, 1)],
    )
    # Neither name wins the buffer, and neither file's diagnostics are shown.
    assert seen == [{}, {"models.pietto": MODELS}]
    zero = {"line": 0, "character": 0}
    names = {
        "range": {"start": zero, "end": zero},
        "severity": 1,
        "source": "pietto",
        "message": (
            "This file is selected under two names that differ only in letter"
            " case: A.pietto and a.pietto. Rename one of them."
        ),
    }
    assert publishes(messages, upper) == [
        {"uri": upper, "diagnostics": [names]},
        {"uri": upper, "diagnostics": []},
    ]
    assert publishes(messages, lower) == [
        {"uri": lower, "diagnostics": [names], "version": 7}
    ]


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


def test_a_result_made_stale_while_checking_is_dropped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = project(tmp_path, models=MODELS, a=A_OK)
    uri = (root / "a.pietto").as_uri()
    script = Script()
    real = _lsp.check_project_editor_diagnostics

    def checking(root: Path, *, overlays: dict[str, str]) -> object:
        if overlays.get("a.pietto") == A_BAD:
            script.batches[0].append(changed(uri, A_OK, 2))
        return real(root, overlays=overlays)

    monkeypatch.setattr(_lsp, "check_project_editor_diagnostics", checking)
    messages = session(init(root), [opened(uri, A_BAD, 1)], script=script)
    assert publishes(messages, uri) == [{"uri": uri, "diagnostics": [], "version": 2}]


def test_nothing_is_written_after_exit_arrives_during_an_analysis(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    uri = (tmp_path / "x.pietto").as_uri()
    script = Script(
        [INIT, opened(uri, SINGLE, 1), request(1, "textDocument/documentSymbol", uri)]
    )
    real = _lsp._check_text_with_editor_facts

    def checking(text: str, *, path: str | None = None) -> object:
        # The waiting request becomes stale, then the session ends.
        script.batches[0].extend([changed(uri, SINGLE, 2), EXIT])
        return real(text, path=path)

    monkeypatch.setattr(_lsp, "_check_text_with_editor_facts", checking)
    out = io.BytesIO()
    assert _lsp._Server(script, out, "test").run() == 1
    assert [m.get("id") for m in frames(out.getvalue())] == [0]


TEXT, KEYWORD, CLASS, FUNCTION = 1, 14, 7, 3
COMPLETION_ORACLE = [
    *(
        (word, KEYWORD)
        for word in """False None True all and any as asc asof between by capture
        check collect constraint cross current def derive desc distinct else
        ensure enum except exclude exists export first following for from full
        group groups having if ignore import in index inner intersect is join
        last left let like limit no not nulls on or order others partition
        preceding qualify query range relationship respect return right row rows
        scalar select shape source table ties type unbounded union unique values
        when where window""".split()
    ),
    *(
        (name, CLASS)
        for name in "Any Bool Bytes Date Decimal Float Int Json Text Timestamp UUID".split()
    ),
    *(
        (name, FUNCTION)
        for name in """abs add_months coalesce concat contains date_of date_trunc day
        ends_with hour len lower lpad matches minute month now nullif replace round
        same_value sign starts_with substr trim upper year""".split()
    ),
    *(
        (name, FUNCTION)
        for name in """all any avg count count_distinct first last max median min
        pstdev pvariance quantile stddev string_agg sum variance""".split()
    ),
]


def test_completion_answers_the_oracle_at_once_at_every_position(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    items = [{"label": label, "kind": kind} for label, kind in COMPLETION_ORACLE]
    code, messages, stderr = run_process(
        frame(INIT)
        + frame(request(1, "textDocument/completion", "untitled:Untitled-1", 0, 0))
        + frame(SHUTDOWN)
        + frame(EXIT)
    )
    assert (code, stderr) == (0, b"")
    assert response(messages, 0)["result"]["capabilities"]["completionProvider"] == {}
    assert response(messages, 1)["result"] == items
    # Requests on a document whose analysis is pending, past its end, on a
    # module of a root and on a URI that is not open are answered when read
    # and start no analysis; the open buffer adds its identifiers, and the
    # others get the static list.
    root = project(tmp_path, models=MODELS)
    uri = (tmp_path / "x.pietto").as_uri()
    analyses: list[str] = []
    running: list[str] = []
    guarded: set[str] = set()
    check_file = _lsp._check_text_with_editor_facts
    check_root = _lsp.check_project_editor_diagnostics

    def checked_file(text: str, *, path: str | None = None) -> object:
        analyses.append("file")
        running.append("file")
        try:
            return check_file(text, path=path)
        finally:
            running.pop()

    def checked_root(root: str | Path, *, overlays: Mapping[str, str]) -> object:
        analyses.append("root")
        running.append("root")
        try:
            return check_root(root, overlays=overlays)
        finally:
            running.pop()

    def analysing(name: str, function: Callable[..., object]) -> Callable[..., object]:
        # Lexing, parsing and analysis run only inside the two analyses.
        def call(*args: object, **kwargs: object) -> object:
            assert running, f"{name} outside an analysis"
            guarded.add(name)
            return function(*args, **kwargs)

        return call

    monkeypatch.setattr(_lsp, "_check_text_with_editor_facts", checked_file)
    monkeypatch.setattr(_lsp, "check_project_editor_diagnostics", checked_root)
    for owner, name in (
        (_lsp, "parse_source"),
        (_lsp, "analyze"),
        (PiettoLexer, "__init__"),
    ):
        monkeypatch.setattr(owner, name, analysing(name, getattr(owner, name)))
    messages = session(
        init(root),
        [
            opened(uri, SINGLE, 1),
            request(1, "textDocument/completion", uri, 0, 0),
            request(2, "textDocument/completion", uri, 99, 99),
            request(
                3, "textDocument/completion", (root / "models.pietto").as_uri(), 2, 4
            ),
            request(4, "textDocument/completion", "untitled:Untitled-1", 0, 0),
        ],
        [request(5, "textDocument/completion", uri, 8, 10)],
    )
    published = next(
        index
        for index, message in enumerate(messages)
        if message.get("method") == "textDocument/publishDiagnostics"
        and message["params"]["uri"] == uri
    )
    single = [
        *items,
        *(
            {"label": word, "kind": TEXT}
            for word in "User active_users email id nope_u postgres users".split()
        ),
    ]
    assert [response(messages, n)["result"] for n in range(1, 6)] == [
        single,
        single,
        items,
        items,
        [item for item in single if item["label"] != "email"],
    ]
    assert all(messages.index(response(messages, n)) < published for n in range(1, 5))
    assert analyses == ["root", "file"]
    assert guarded == {"parse_source", "analyze", "__init__"}
    # With no document open, answering lexes, parses and analyses nothing
    # either; malformed parameters are refused as for the other position
    # requests.

    def refused(*_args: object, **_kwargs: object) -> object:
        raise AssertionError("lexed, parsed or analysed")

    for owner, name in (
        (_lsp, "parse_source"),
        (_lsp, "analyze"),
        (_lsp, "_check_text_with_editor_facts"),
        (_lsp, "check_project_editor_diagnostics"),
        (PiettoLexer, "__init__"),
    ):
        monkeypatch.setattr(owner, name, refused)
    malformed = [
        {"position": {"line": 0, "character": 0}},
        {"textDocument": {"uri": 1}, "position": {"line": 0, "character": 0}},
        {"textDocument": {"uri": uri}},
        {"textDocument": {"uri": uri}, "position": {"line": -1, "character": 0}},
        {"textDocument": {"uri": uri}, "position": {"line": 0, "character": True}},
    ]
    messages = session(
        init(),
        [
            request(1, "textDocument/completion", uri, 0, 0),
            *(
                {
                    "jsonrpc": "2.0",
                    "id": 2 + index,
                    "method": "textDocument/completion",
                    "params": params,
                }
                for index, params in enumerate(malformed)
            ),
        ],
    )
    assert response(messages, 1)["result"] == items
    assert [response(messages, 2 + n)["error"]["code"] for n in range(5)] == [
        -32602
    ] * 5
