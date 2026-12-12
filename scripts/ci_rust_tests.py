"""Run a native CI test shard's crate tests, its slowest test targets beside the rest.

`cargo test` runs a shard's test binaries one after another, so a shard used to wait for
their sum. This builds the shard once (`cargo test --no-run`), then runs each target named
by --alone in a `cargo test` of its own, beside one of the other test targets that build
reported, one of the unit tests and one of the doc tests: every test target the build made
runs exactly once, one added later included. Each run passes the shard's own package
selection, so cargo resolves the same features and builds nothing more. A run's output
prints whole once it ends; any failure fails.

`--lib` and `--doc` would test a library whose manifest says `test = false` or
`doctest = false`, so a selection holding one is refused rather than tested differently.

Usage: ci_rust_tests.py [--alone NAME]... [--jobs N] -- [--locked] (-p PACKAGE... |
--workspace [--exclude PACKAGE]...). Runs from rust/, the workspace root, with the
runner's Python.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import subprocess
import sys
import tempfile
import time

LIBRARIES = {"lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro"}
FLAGS = {"bin": "--bin", "test": "--test", "example": "--example", "bench": "--bench"}


def selected(metadata: dict, args: list[str]) -> list[dict]:
    """The workspace packages that -p, or --workspace less --exclude, selects."""
    named: dict[str, set[str]] = {"-p": set(), "--exclude": set()}
    workspace, at = False, 0
    while at < len(args):
        if args[at] == "--workspace":
            workspace = True
        elif args[at] in ("-p", "--package", "--exclude") and at + 1 < len(args):
            named["--exclude" if args[at] == "--exclude" else "-p"].add(args[at + 1])
            at += 1
        elif args[at] != "--locked":
            raise SystemExit(
                f"ci_rust_tests.py: unsupported cargo argument {args[at]!r}"
            )
        at += 1
    if workspace == bool(named["-p"]) or (named["--exclude"] and not workspace):
        raise SystemExit(
            "ci_rust_tests.py: select by -p, or by --workspace and --exclude"
        )
    members = {
        package["name"]: package
        for package in metadata["packages"]
        if package["id"] in metadata["workspace_members"]
    }
    unknown = sorted((named["-p"] | named["--exclude"]) - set(members))
    if unknown:
        raise SystemExit(
            f"ci_rust_tests.py: not a workspace member: {', '.join(unknown)}"
        )
    names = set(members) - named["--exclude"] if workspace else named["-p"]
    chosen = [members[name] for name in sorted(names)]
    for package in chosen:
        library = [t for t in package["targets"] if LIBRARIES & set(t["kind"])]
        if len(library) != 1 or not (library[0]["test"] and library[0]["doctest"]):
            raise SystemExit(
                f"ci_rust_tests.py: {package['name']} has no library that cargo tests and "
                "doc-tests by default; leave it out of the shard"
            )
    return chosen


def runs(artifacts: list[dict], alone: list[str]) -> list[list[str]]:
    """The target flags of each cargo test run, from the build's compiler artifacts."""
    tests: list[tuple[str, str]] = []
    bins: list[tuple[str, str]] = []
    for message in artifacts:
        if message.get("reason") == "compiler-artifact" and message["profile"]["test"]:
            kind, name = message["target"]["kind"][0], message["target"]["name"]
            into = bins if kind == "bin" else tests
            if kind in FLAGS and (FLAGS[kind], name) not in into:
                into.append((FLAGS[kind], name))
    missing = [name for name in alone if ("--test", name) not in tests]
    if missing:
        raise SystemExit(
            f"ci_rust_tests.py: the shard built no test target {missing[0]!r}"
        )
    shared = [
        pair for pair in tests if pair not in [("--test", name) for name in alone]
    ]
    others = [flag for pair in shared for flag in pair]
    return [
        *(["--test", name] for name in alone),
        *([others] if others else []),
        ["--lib", *(flag for pair in bins for flag in pair)],
        ["--doc"],
    ]


def run(command: list[str]) -> tuple[list[str], int, float, str]:
    start = time.monotonic()
    with tempfile.TemporaryFile("w+", encoding="utf-8", errors="replace") as log:
        code = subprocess.run(
            command, stdout=log, stderr=subprocess.STDOUT, check=False
        ).returncode
        log.seek(0)
        return command, code, time.monotonic() - start, log.read()


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Run a native CI test shard.")
    parser.add_argument("--alone", action="append", default=[], metavar="NAME")
    parser.add_argument("--jobs", type=int, default=3)
    parser.add_argument("cargo", nargs=argparse.REMAINDER)
    options = parser.parse_args(argv)
    args = options.cargo[1:] if options.cargo[:1] == ["--"] else options.cargo
    metadata = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    selected(json.loads(metadata), args)
    build = subprocess.run(
        [
            "cargo",
            "test",
            *args,
            "--no-run",
            "--message-format=json-render-diagnostics",
        ],
        stdout=subprocess.PIPE,
        text=True,
        check=False,
    )
    if build.returncode:
        return 1
    artifacts = [
        json.loads(line) for line in build.stdout.splitlines() if line.startswith("{")
    ]
    commands = [
        ["cargo", "test", *args, *flags, "--no-fail-fast"]
        for flags in runs(artifacts, options.alone)
    ]
    failed = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=options.jobs) as pool:
        for future in concurrent.futures.as_completed(
            [pool.submit(run, c) for c in commands]
        ):
            command, code, took, output = future.result()
            print(f"== {' '.join(command)}: exit {code} in {took:.0f} s", flush=True)
            print(output, end="" if output.endswith("\n") else "\n", flush=True)
            if code:
                failed.append(" ".join(command))
    for command in failed:
        print(f"ci_rust_tests.py: failed: {command}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
