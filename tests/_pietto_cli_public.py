"""Pietto's public CLI, run in this process on a written source file or project.

Where a test called the compiler's internals (the parser's tree, `analyze`,
`build_ir`, the SQL emitters, the project pipeline), it asserts what a user
sees instead: the exit code and the exact stdout and stderr bytes of
`pietto.cli.main`, which every install serves the same way.
"""

from __future__ import annotations

import argparse
from collections.abc import Mapping
from contextlib import chdir, redirect_stderr, redirect_stdout
from dataclasses import dataclass
import io
import json
import os
from pathlib import Path
from typing import Any

from pietto.cli import main

PROJECT_CONFIG = 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'

EMIT_USAGE = (
    "usage: pietto emit-sql [-h] --dialect {postgres,mysql,sqlite,snowflake,bigquery,trino,redshift} [--kind {check}]"
    " [--name NAME] [--output OUTPUT] [--rewrite-rules {off,v2}] [--format {text,json}]"
    " [--check-mode {loose,checked,strict}]"
    " [--set NAME=VALUE] path\npietto emit-sql: error: "
)


def invalid_kind(value: str, *choices: str) -> str:
    """The running interpreter's argparse decides how to quote the choices."""
    parser = argparse.ArgumentParser(exit_on_error=False)
    parser.add_argument("--kind", choices=choices)
    try:
        parser.parse_args(["--kind", value])
    except argparse.ArgumentError as error:
        return str(error)
    raise AssertionError(f"--kind {value} was accepted")


@dataclass(frozen=True)
class Run:
    """One CLI run: its exit code and the bytes it wrote."""

    code: int
    out: bytes
    err: bytes

    @property
    def text(self) -> str:
        return self.out.decode("utf-8")

    @property
    def json(self) -> Any:
        return json.loads(self.out)

    @property
    def codes(self) -> list[str]:
        """The JSON output's diagnostic codes, in order."""
        return [item["code"] for item in self.json["diagnostics"]]


def run(*argv: str | os.PathLike[str], cwd: str | os.PathLike[str] = ".") -> Run:
    """`pietto ARGV` in this process, from `cwd`, as a process would see it."""
    # newline="": the bytes as written on every platform (no "\r\n" on Windows), as the
    # suite's other in-process captures take them.
    out = io.TextIOWrapper(io.BytesIO(), encoding="utf-8", newline="")
    err = io.TextIOWrapper(io.BytesIO(), encoding="utf-8", newline="")
    with chdir(cwd), redirect_stdout(out), redirect_stderr(err):
        code = main([os.fspath(argument) for argument in argv])
    out.flush()
    err.flush()
    return Run(code, out.buffer.getvalue(), err.buffer.getvalue())


def in_room(mebibytes: int, call: str = "sys.exit(main(sys.argv[1:]))") -> str:
    """A program for `python -c`: `call` in a process that can map only `mebibytes` MiB more.
    Linux alone enforces the limit."""
    return f"""import resource, sys
from pietto.cli import main
from pietto.compiler import compile_sql
from pietto.parser_api import parse_source
size = open("/proc/self/status").read().split("VmSize:")[1].split()[0]
limit = (int(size) << 10) + ({mebibytes} << 20)
resource.setrlimit(resource.RLIMIT_AS, (limit, limit))
{call}
"""


def source(directory: Path, text: str, name: str = "main.pietto") -> Path:
    """Write one source file; JSON output names it by `name` when run from `directory`."""
    path = directory / name
    path.write_text(text, encoding="utf-8")
    return path


def project(
    directory: Path, files: Mapping[str, str], config: str = PROJECT_CONFIG
) -> Path:
    """Write `directory/project` with `pietto.toml` and `files`; return its root."""
    root = directory / "project"
    for name, text in {"pietto.toml": config, **files}.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    return root


def check(directory: Path, text: str, *options: str) -> Run:
    """`pietto check main.pietto --format json OPTIONS` on `text`."""
    name = source(directory, text).name
    return run("check", name, "--format", "json", *options, cwd=directory)


def emit_sql(directory: Path, text: str, dialect: str, *options: str) -> Run:
    """`pietto emit-sql main.pietto --dialect DIALECT OPTIONS` on `text`."""
    name = source(directory, text).name
    return run("emit-sql", name, "--dialect", dialect, *options, cwd=directory)
