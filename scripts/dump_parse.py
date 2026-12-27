"""Dump the parse oracle's sources, and check the native parser's trees against it.

    uv run python scripts/dump_parse.py SOURCES.jsonl [--mutants K]
    uv run python scripts/dump_parse.py --check TREES.jsonl [--jobs N]

``grammar/Pietto.g4`` is the grammar's authority. ``tools/parser_oracle``,
which ANTLR generates from it for development only, is the oracle that the
hand-written native parser (``rust/crates/pietto-syntax``) must agree with;
CI checks it in three steps:

    uv run python scripts/dump_parse.py SOURCES.jsonl
    PIETTO_PARSE_ORACLE=SOURCES.jsonl PIETTO_PARSE_TREES=TREES.jsonl \\
        cargo test --locked -p pietto-syntax --test oracle_parse -- --ignored
    uv run python scripts/dump_parse.py --check TREES.jsonl

The sources are every tracked ``*.pietto`` file and every ```` ```pietto ````
block of a tracked Markdown file, and K line mutants and K one-character
mutants of each (default 16), each under each reading of the native
``_parse_contained``: ``modern`` (``parse_source``), ``legacy``,
``unadmitted`` and ``header``. One JSON line per parse, sorted: ``{"source",
"path", "text", "reading" (not for modern)}``. For each parse that keeps a
tree, the native test writes ``{"source", "tokens", "tree"}``: the types of the
tokens its parser read (after the indentation, header and constant-name
passes; ``-1`` is EOF) and the tree in preorder (``r<rule index>`` opens a
rule context, ``t<token index>`` is a terminal, ``)`` closes). ``--check``
parses each token list with the oracle and fails unless it gives the same
tree. The native parser departs from ANTLR's predictions only to report an
error in a better place or to save stack depth, so a tree it keeps is the one
ANTLR's predictions give, which this check confirms.
"""

from __future__ import annotations

import json
import os
import random
import subprocess
import sys
import threading
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from antlr4 import CommonTokenStream
from antlr4.error.ErrorStrategy import BailErrorStrategy
from antlr4.error.Errors import ParseCancellationException
from antlr4.ListTokenSource import ListTokenSource
from antlr4.Token import CommonToken
from antlr4.tree.Tree import TerminalNode

REPO_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO_ROOT / "tools"))
from parser_oracle.PiettoParser import PiettoParser  # noqa: E402

READINGS = ("modern", "legacy", "unadmitted", "header")
_INSERTS = (
    "select *", "group by f(x)", "where a = 1", "(select 1 from t)", "case when a then b end",
    "x || y", "count(distinct x)", "a <> b", "-- note", "asof join t on a", "let x = 1;",
    "qualify: x", "values(1, 2)", "WITH x AS (", "Null", "from (select 1)", "export *",
    "import a.b: *", "sum([o.x for o in c])", "rank() over (order by x)", "within group",
    "group by a, rollup(b, c)", "group by grouping sets((a, b), (a), ())", "group by cube(a, ",
    "const x = 1", "x: Int = ", "select distinct:", "asof left join t as p on a",
    "asof inner join t by k", "(with x as y)", "count_distinct((a, b))", "unnest(x)", "é = 1",
)  # fmt: skip
_CHARS = "():,.;'\"[]{}=<>-+*/#\\ \n\t`@$|!?_0aé \r"


def _oracle_tree(types: list[int]) -> str | None:
    """The oracle's tree of the token types, or None when they do not parse."""

    tokens = [CommonToken(type=kind) for kind in types]
    for token in tokens:
        token.text = ""  # read only by the error report before the bail
    parser = PiettoParser(CommonTokenStream(ListTokenSource(tokens)))
    parser.removeErrorListeners()
    parser._errHandler = BailErrorStrategy()
    try:
        return _tree([parser.script()])
    except (ParseCancellationException, RecursionError):
        return None


def _deep(function, *args):
    """Run ``function`` where ANTLR's recursion fits the deepest tree."""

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
        raise RuntimeError("the oracle failed")
    return out[0]


def _differences(lines: list[str]) -> list[str]:
    out = []
    for line in lines:
        entry = json.loads(line)
        types = [int(kind) for kind in entry["tokens"].split()]
        if _oracle_tree(types) != entry["tree"]:
            out.append(entry["source"])
    return out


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


def _entries(job: tuple[str, str, str, int]) -> list[str]:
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
        for reading in READINGS:
            entry = {"source": name if reading == "modern" else f"{name}@{reading}"}
            entry |= {"path": path, "text": code}
            entry |= {} if reading == "modern" else {"reading": reading}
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
    check = argv[:1] == ["--check"]
    target, rest = Path(argv[int(check)]), argv[int(check) + 1 :]
    options = dict(zip(rest[::2], rest[1::2], strict=True))
    if not set(options) <= ({"--jobs"} if check else {"--mutants"}):
        raise SystemExit(f"unknown options {sorted(options)}")
    if check:
        lines = target.read_text(encoding="utf-8").splitlines()
        if not lines:
            raise SystemExit("no trees")
        jobs = int(options.get("--jobs", os.cpu_count() or 1))
        chunks = [lines[start :: jobs * 8] for start in range(jobs * 8)]
        with ProcessPoolExecutor(jobs) as pool:
            differ = sorted(
                source
                for found in pool.map(_deep, [_differences] * len(chunks), chunks)
                for source in found
            )
        for source in differ[:20]:
            print(f"{source}: the oracle's tree differs", file=sys.stderr)
        print(f"{len(lines) - len(differ)} / {len(lines)} trees equal the oracle's")
        return 1 if differ else 0
    mutants = int(options.get("--mutants", "16"))
    jobs = [(*source, mutants) for source in _sources()]
    if not jobs:
        raise SystemExit("no sources")
    lines = sorted(line for job in jobs for line in _entries(job))
    target.write_text("\n".join(lines) + "\n", encoding="ascii")
    print(f"{len(lines)} parses of {len(jobs)} sources in {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
