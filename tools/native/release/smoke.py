"""Smoke an installed native pietto wheel (the release recipe's wheel jobs).

    VENV_PYTHON -I tools/native/release/smoke.py REPO_ROOT

Run with the interpreter of a clean venv holding only the wheel and its dependencies. Checks:
the extension pietto._native loads and names its code identity; the installed `pietto` script answers --version, file emit-sql,
the README's project check and project emit-sql, and an LSP initialize/shutdown/exit round
trip. Prints what ran; exit 1 on the first failure.
"""

import json
import os
import subprocess
import sys
import tempfile
from importlib.metadata import version
from pathlib import Path

PIETTO = Path(sys.executable).with_name("pietto.exe" if os.name == "nt" else "pietto")
# The README's "Project SQL emission" example, verbatim in meaning.
PROJECT = {
    "pietto.toml": 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n',
    "main.pietto": (
        "shape Item:\n    id: Int\n    label: Text\n\n"
        'source items: Item = postgres.table("fixture.items")\n\n'
        "table active_items:\n    from items\n    select:\n        id\n        label\n"
    ),
    "contract.json": json.dumps(
        {
            "format": "pietto.emission-contract.v1",
            "target": {"family": "postgres", "release": "18.6"},
            "sources": [
                {
                    "selector": {
                        "module": "main.pietto",
                        "kind": "source",
                        "name": "items",
                    },
                    "relation": {"namespace": "fixture", "name": "items"},
                    "scan": "relation_rows",
                    "fields": [
                        {
                            "ordinal": 0,
                            "name": "id",
                            "column": "item_id",
                            "representation": {
                                "storage": {"kind": "pg_int8"},
                                "nullable": False,
                                "domain": {
                                    "kind": "int_range",
                                    "min": "0",
                                    "max": "100",
                                },
                            },
                        },
                        {
                            "ordinal": 1,
                            "name": "label",
                            "column": "item_label",
                            "representation": {
                                "storage": {"kind": "pg_text"},
                                "nullable": False,
                                "domain": {
                                    "kind": "text",
                                    "max_characters": 64,
                                    "encoding": "UTF8",
                                    "collation": "C",
                                    "padding": "NO PAD",
                                },
                            },
                        },
                    ],
                    "premises": [
                        {"key": "row_domain_matches", "scope": "source", "value": True},
                        {"key": "read_only_object", "scope": "source", "value": True},
                    ],
                }
            ],
            "environment": [
                {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
                {
                    "key": "operator_environment",
                    "scope": "statement",
                    "value": "builtin_only",
                },
            ],
        }
    ),
}


def pietto(*args: str) -> str:
    done = subprocess.run(
        [str(PIETTO), *args], capture_output=True, text=True, encoding="utf-8"
    )
    if done.returncode:
        raise SystemExit(
            f"smoke: pietto {' '.join(args)} exited {done.returncode}: {done.stderr}"
        )
    print(f"ok: pietto {' '.join(args)}")
    return done.stdout


def frame(message: dict) -> bytes:
    body = json.dumps(message).encode()
    return b"Content-Length: %d\r\n\r\n%s" % (len(body), body)


def read_reply(stream, wanted: int) -> dict:
    while True:
        length = None
        while line := stream.readline().strip():
            name, _, value = line.partition(b":")
            if name.lower() == b"content-length":
                length = int(value)
        if length is None:
            raise SystemExit("smoke: lsp closed before replying")
        message = json.loads(stream.read(length))
        if message.get("id") == wanted:
            return message


def lsp() -> None:
    server = subprocess.Popen(
        [str(PIETTO), "lsp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE
    )
    server.stdin.write(
        frame(
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {"processId": None, "rootUri": None, "capabilities": {}},
            }
        )
    )
    server.stdin.flush()
    if "result" not in read_reply(server.stdout, 1):
        raise SystemExit("smoke: lsp initialize has no result")
    server.stdin.write(frame({"jsonrpc": "2.0", "id": 2, "method": "shutdown"}))
    server.stdin.flush()
    read_reply(server.stdout, 2)
    server.stdin.write(frame({"jsonrpc": "2.0", "method": "exit"}))
    server.stdin.close()
    if server.wait(timeout=60):
        raise SystemExit(f"smoke: lsp exited {server.returncode}")
    print("ok: pietto lsp initialize/shutdown/exit")


if __name__ == "__main__":
    # The switch retired pietto._dispatch: the extension itself must load.
    from pietto import _native

    if not _native.code_identity():
        raise SystemExit("smoke: pietto._native has no code identity")
    if version("pietto") not in pietto("--version"):
        raise SystemExit("smoke: --version does not name the installed version")
    pietto(
        "emit-sql",
        "--dialect",
        "postgres",
        str(Path(sys.argv[1], "examples/queries/active_user_emails.pietto")),
    )
    with tempfile.TemporaryDirectory() as root:
        for name, text in PROJECT.items():
            Path(root, name).write_text(text, encoding="utf-8")
        pietto("check", "--project", root)
        pietto(
            "emit-sql",
            "--project",
            root,
            "--module",
            "main.pietto",
            "--kind",
            "table",
            "--name",
            "active_items",
            "--dialect",
            "postgres",
            "--emission-contract",
            "contract.json",
        )
    lsp()
