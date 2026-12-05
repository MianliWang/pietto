"""Dump the parse oracle: the generated parser's results for the repository's sources.

    uv run python scripts/dump_parse.py OUT.jsonl [--mutants K] [--jobs N]

``grammar/Pietto.g4`` is the grammar's authority. ``src/pietto/generated``,
which ANTLR generates from it, is the oracle that the hand-written native
parser (``rust/crates/pietto-syntax``) must agree with; CI checks it with

    PIETTO_PARSE_ORACLE=OUT.jsonl cargo test --locked -p pietto-syntax \\
        --test oracle_parse -- --ignored

The sources are every tracked ``*.pietto`` file and every ```` ```pietto ````
block of a tracked Markdown file, and K line mutants and K one-character
mutants of each (default 16). Each text is parsed under each reading of
``parser_api._parse_contained``: ``modern`` (``parse_source``), ``legacy``,
``unadmitted`` and ``header``. One JSON line per parse, sorted: ``{"source",
"path", "text", "reading" (not for modern), "tree", "ast", "diagnostics"}``.
``tree`` is the retained parse tree in preorder (``r<rule index>`` opens a
rule context, ``t<token index>`` is a terminal, ``)`` closes; null when none
was retained), ``ast`` the pietto-ast-1 document (``encode_document``) and
``diagnostics`` each diagnostic's ``repr``.
"""

from __future__ import annotations

import json
import os
import random
import subprocess
import sys
import threading
from concurrent.futures import ProcessPoolExecutor
from dataclasses import fields, is_dataclass
from datetime import date, datetime
from enum import StrEnum
from pathlib import Path

from antlr4.tree.Tree import TerminalNode

from pietto import ast_nodes, parser_api
from pietto.ast_nodes import Span, inlined_arguments

REPO_ROOT = Path(__file__).resolve().parents[1]
READINGS = {
    "modern": {"modern": True},
    "legacy": {"modern": False},
    "unadmitted": {"modern": True, "admit": False},
    "header": {"modern": True},
}
_MODULES = frozenset(
    {"pietto.ast_nodes", "pietto._window_identity", "pietto._inline_argument"}
)
_INSERTS = (
    "select *", "group by f(x)", "where a = 1", "(select 1 from t)", "case when a then b end",
    "x || y", "count(distinct x)", "a <> b", "-- note", "asof join t on a", "let x = 1;",
    "qualify: x", "values(1, 2)", "WITH x AS (", "Null", "from (select 1)", "export *",
    "import a.b: *", "sum([o.x for o in c])", "rank() over (order by x)", "within group",
    "const x = 1", "x: Int = ", "select distinct:", "asof left join t as p on a",
    "asof inner join t by k", "(with x as y)", "count_distinct((a, b))", "unnest(x)", "é = 1",
)  # fmt: skip
_CHARS = "():,.;'\"[]{}=<>-+*/#\\ \n\t`@$|!?_0aé \r"


def encode_document(root: object) -> str:
    """pietto-ast-1: ``{"pietto-ast":1,"root":...}``, as the Rust codec writes it.

    A dataclass is ``{"$": class name, <field>: <value>, ...}`` in field order
    (an expression's non-empty inlined arguments follow as ``"$inlined"``), a
    ``Span`` is ``[path, line, column, end_line, end_column, occurrence]``, a
    tuple an array, an enum member its value, a date ``{"date": iso}``. Each
    ``ast_nodes`` object is numbered in preorder; a second visit is
    ``{"$ref": number}``.
    """

    ids: dict[int, int] = {}
    keep: list[object] = []  # keeps every numbered object alive, so ids stay unique

    def encode(value: object) -> object:
        kind = type(value)
        if value is None or kind in (bool, int, float, str):
            return value
        if isinstance(value, tuple):
            return [encode(item) for item in value]
        if isinstance(value, StrEnum):
            if kind.__module__ not in _MODULES:
                raise TypeError(f"foreign enum {kind.__qualname__}")
            return value.value
        if isinstance(value, Span):
            return [
                value.path,
                value.line,
                value.column,
                value.end_line,
                value.end_column,
                value.occurrence,
            ]
        if isinstance(value, datetime):
            return {"datetime": value.isoformat()}
        if isinstance(value, date):
            return {"date": value.isoformat()}
        if not (is_dataclass(value) and kind.__module__ in _MODULES):
            raise TypeError(f"unsupported AST value {kind.__qualname__}")
        if kind.__module__ == "pietto.ast_nodes":
            seen = ids.get(id(value))
            if seen is not None:
                return {"$ref": seen}
            ids[id(value)] = len(ids)
            keep.append(value)
        out: dict[str, object] = {"$": kind.__name__}
        for item in fields(value):
            out[item.name] = encode(getattr(value, item.name))
        if isinstance(value, ast_nodes.Expression):
            inlined = inlined_arguments(value)
            if inlined:
                out["$inlined"] = [encode(argument) for argument in inlined]
        return out

    document = {"pietto-ast": 1, "root": encode(root)}
    return json.dumps(document, ensure_ascii=True, separators=(",", ":")) + "\n"


def _deep(function, *args):
    """Run ``function`` where the encoder's recursion fits the tree's depth."""

    out: list[object] = []
    limit = sys.getrecursionlimit()
    sys.setrecursionlimit(1_000_000)
    threading.stack_size(512 * 1024 * 1024)
    thread = threading.Thread(target=lambda: out.append(function(*args)))
    thread.start()
    threading.stack_size(0)
    thread.join()
    sys.setrecursionlimit(limit)
    if not out:
        raise RuntimeError("the AST encoder failed")
    return out[0]


def _tree(trees: list) -> str | None:
    if not trees:
        return None
    out: list[str] = []
    pending: list[object] = [trees[0]]
    while pending:
        node = pending.pop()
        if node is None:
            out.append(")")
        elif isinstance(node, TerminalNode):
            out.append(f"t{node.symbol.tokenIndex}")
        else:
            out.append(f"r{node.getRuleIndex()}")  # type: ignore[attr-defined]
            pending.append(None)
            pending.extend(reversed(node.children or []))  # type: ignore[attr-defined]
    return " ".join(out)


def _mutants(text: str, count: int, seed: str, chars: bool) -> list[str]:
    lines = text.splitlines(keepends=True)
    rng = random.Random(seed)
    out = []
    for _ in range(count if lines else 0):
        edited = list(lines)
        at = rng.randrange(len(edited))
        line = edited[at]
        if chars:
            pos = rng.randrange(len(line) + 1)
            if pos < len(line) and rng.randrange(2):
                edited[at] = line[:pos] + line[pos + 1 :]
            else:
                edited[at] = line[:pos] + rng.choice(_CHARS) + line[pos:]
        else:
            kind = rng.randrange(6)
            if kind == 0:
                del edited[at]
            elif kind == 1:
                edited.insert(at, line)
            elif kind == 2:
                edited[at] = line.lstrip(" ")
            elif kind == 3:
                edited[at] = "    " + line
            elif kind == 4:
                words = line.rstrip("\n").split(" ")
                edited[at] = " ".join(words[: rng.randrange(len(words) + 1)]) + "\n"
            else:
                body = line.rstrip("\n")
                indent = body[: len(body) - len(body.lstrip(" "))]
                insert = rng.choice(_INSERTS)
                edited[at] = (
                    indent + insert + "\n"
                    if rng.randrange(2)
                    else body + " " + insert + "\n"
                )
        out.append("".join(edited))
    return out


def _parses(job: tuple[str, str, str, int]) -> list[str]:
    source, path, text, mutants = job
    texts = [(source, text)]
    for chars in (False, True):
        kind = "c" if chars else "l"
        texts += [
            (f"{source}#{kind}{number}", mutant)
            for number, mutant in enumerate(
                _mutants(text, mutants, source + kind, chars)
            )
        ]
    lines = []
    for name, code in texts:
        for reading, options in READINGS.items():
            trees: list = []
            header = {"header_lines": []} if reading == "header" else {}
            result = parser_api._parse_contained(
                code, path=path, trees=trees, **options, **header
            )
            entry = {"source": name if reading == "modern" else f"{name}@{reading}"}
            entry |= {"path": path, "text": code}
            entry |= {} if reading == "modern" else {"reading": reading}
            entry |= {
                "tree": _tree(trees),
                "ast": _deep(encode_document, result.ast),
                "diagnostics": [repr(item) for item in result.diagnostics],
            }
            lines.append(json.dumps(entry, ensure_ascii=True))
    return lines


def _sources() -> list[tuple[str, str, str]]:
    """``(source, path, text)``: tracked ``.pietto`` files and Markdown blocks."""

    listed = subprocess.run(
        ("git", "ls-files", "-z", "--", "*.pietto", "*.md"),
        cwd=REPO_ROOT,
        check=True,
        stdout=subprocess.PIPE,
    ).stdout.decode("utf-8")
    sources = []
    for path in sorted(item for item in listed.split("\0") if item):
        text = (REPO_ROOT / path).read_bytes().decode("utf-8")
        if path.endswith(".pietto"):
            sources.append((path, path, text))
            continue
        block: list[str] | None = None
        for number, line in enumerate(text.splitlines(keepends=True), 1):
            if block is None:
                if line.startswith("```pietto"):
                    block, start = [], number + 1
            elif line.rstrip("\r\n") == "```":
                sources.append((f"{path}:{start}", f"{path}:{start}", "".join(block)))
                block = None
            else:
                block.append(line)
    return sources


def main(argv: list[str]) -> int:
    target, rest = Path(argv[0]), argv[1:]
    options = dict(zip(rest[::2], rest[1::2], strict=True))
    if not set(options) <= {"--mutants", "--jobs"}:
        raise SystemExit(f"unknown options {sorted(options)}")
    mutants = int(options.get("--mutants", "16"))
    jobs = [(*source, mutants) for source in _sources()]
    if not jobs:
        raise SystemExit("no sources")
    with ProcessPoolExecutor(int(options.get("--jobs", os.cpu_count() or 1))) as pool:
        lines = sorted(line for chunk in pool.map(_parses, jobs) for line in chunk)
    target.write_text("\n".join(lines) + "\n", encoding="ascii")
    print(f"{len(lines)} parses of {len(jobs)} sources in {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
