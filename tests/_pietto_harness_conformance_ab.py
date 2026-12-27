"""The conformance comparison outside pytest: the in-tree comparison of ci.yml's wheel job, or a shard by hand.

    python -I tests/_pietto_harness_conformance_ab.py --python PY --work DIR
        [--shard K/N | --ci-subset] [--no-lsp] [--exec] [--jobs N] [--report FILE]
        [--outcomes FILE | --against FILE [--reference PY023]]
    python -I tests/_pietto_harness_conformance_ab.py changed BEFORE AFTER

PY is the interpreter of the wheel's clean install; the comparison and the register are
those of tests/test_harness_conformance.py: the install against the reference release's
stored outcomes, on that release's interpreter and platform only. First the install itself
is checked (R-L5-6): its extension's ``code_identity()`` is the marker the build wrote
beside it, and its RECORD holds exactly the ``.py`` files of the tree's ``src/pietto``,
the glue, so every public entry it serves resolves into ``pietto._native``.
``--shard K/N`` keeps the cells whose position in the sorted cell list is K modulo N
(default all), ``--ci-subset`` the CI subset; ``--no-lsp`` leaves out the lsp cells
(Windows: a drive path is not a plain file URI). The exec cells run only with ``--exec``
(the shard's exec cells, or the exec CI subset), and then PY's install must have the
execute-duckdb extra. Linux-only cells (env E0-linux) are skipped elsewhere, with the
reason, in the report. With ``--against``, an exec cell of the ``sqlite_file`` route is
held off Linux x86-64 to that route's refusal there, by design, and the report names it
(``refused_by_admission``). ``--reference`` names PY023, the reference release's pure
wheel installed on the same runner: the oracle on macOS and Windows, where that release's
own output is not Linux's (Windows' CRLF on stderr, backslash paths and code page; macOS'
batch output). PY023 first runs every cell but the exec cells (its install has no
execute-duckdb extra), with the server releases that the corpus names, against the
``--against`` outcomes, a comparison that only reports its own differences; PY's install
is then compared with PY023's records, and its exec cells with the ``--against`` outcomes. A difference from PY023 in a cell that an
``anchor~current`` row names is that row's approved change from the reference release:
held, not failed (``anchor_registered``), unless the row masks only the bundle frames,
which this comparison masks without a row. ``changed`` runs nothing: BEFORE and AFTER are
the ``--outcomes`` of two runs (or their gzip files), and it prints each cell that a row
held in the first and whose outcome is another in the second, so that a landing sees the
cells that need another row or another reason, and how many of the cells that a row holds
only one of the two runs has.
Exit 0 when the install passes its checks and is equal outside the register; 1 otherwise.
A pack, corpus or register defect raises, as does an install on another interpreter or
platform.
"""

import argparse
import gzip
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))

import _pietto_harness_conformance_compare as compare  # noqa: E402
import _pietto_harness_conformance_corpus as corpus  # noqa: E402
import _pietto_harness_conformance_run as run  # noqa: E402


# The extension's identity against its build's marker, and the RECORD's Python files.
INSTALL = (
    "import json, pathlib; from importlib import metadata; from pietto import _native;"
    " marker = pathlib.Path(_native.__file__).with_name('_native.marker');"
    " files = metadata.distribution('pietto').files or ();"
    " print(json.dumps([_native.code_identity() == marker.read_text(encoding='ascii'),"
    " sorted(f.as_posix() for f in files if f.suffix == '.py')]))"
)


def install_failures(python: str) -> list[str]:
    """R-L5-6's checks of ``python``'s install, which replace the trace of each claimed key."""

    done = subprocess.run(
        [python, "-I", "-c", INSTALL], capture_output=True, text=True, check=False
    )
    if done.returncode:
        return [f"install: {(done.stderr.strip().splitlines() or ['no output'])[-1]}"]
    identity, record = json.loads(done.stdout)
    glue = sorted(
        p.relative_to(ROOT / "src").as_posix()
        for p in (ROOT / "src" / "pietto").rglob("*.py")
    )
    failures = [] if identity else ["install: code_identity() is not the marker's"]
    if record != glue:
        failures.append(
            "install: the RECORD's .py files are not the tree's glue:"
            f" extra {sorted(set(record) - set(glue))[:10]},"
            f" missing {sorted(set(glue) - set(record))[:10]}"
        )
    return failures


def hold_anchor_rows(
    register: dict, ids: list[str], verdict: dict
) -> dict[str, list[str]]:
    """Take out of ``verdict``'s failures each difference of a cell of ``ids`` that an
    ``anchor~current`` row names, and return those cells with their rows: compared with
    the reference release on the same runner, the install differs there as the register
    approves it to differ from the stored outcomes."""

    # compare_cells masks the bundle frames here without a row, so a row that masks only
    # those holds no other difference of its cells.
    rows = compare.holders(
        [
            row
            for row in register.get("row", [])
            if row["between"] == "anchor~current"
            and not (
                row["category"] == "MASKED"
                and set(row["masked"]) <= set(compare.BUNDLE_FRAMES)
            )
        ],
        ids,
    )
    held, failures = {}, []
    for line in verdict["failures"]:
        ident = line.removeprefix("unregistered ").split(": ", 1)[0]
        if line.startswith("unregistered ") and ident in rows:
            held[ident] = rows[ident]
        else:
            failures.append(line)
    verdict["failures"] = failures
    return held


def stored_run(path: Path) -> dict:
    data = path.read_bytes()
    return json.loads(gzip.decompress(data) if data[:2] == b"\x1f\x8b" else data)


def changed_cells(before: Path, after: Path) -> int:
    runs = {before: stored_run(before), after: stored_run(after)}
    held = {
        path: {ident for ident, record in run["cells"].items() if "rows" in record}
        for path, run in runs.items()
    }
    for path, cells in held.items():
        if not cells:
            raise SystemExit(f"{path} does not say which cells a row held")
    lines = compare.changed(runs[before], runs[after])
    print(
        "\n".join(
            [*lines.values(), f"{len(lines)} cells of a row changed their outcome"]
        )
    )
    for path, other in ((before, after), (after, before)):
        if lone := held[path] - set(runs[other]["cells"]):
            print(f"not compared: {len(lone)} such cells of {path} are not in {other}")
    return 0


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if argv[:1] == ["changed"] and len(argv) == 3:
        return changed_cells(Path(argv[1]), Path(argv[2]))
    parser = argparse.ArgumentParser(prog="_pietto_harness_conformance_ab.py")
    parser.add_argument("--python", required=True)
    parser.add_argument("--work", required=True, type=Path)
    picked = parser.add_mutually_exclusive_group()
    picked.add_argument("--shard", default="0/1")
    picked.add_argument("--ci-subset", action="store_true")
    parser.add_argument("--no-lsp", action="store_true")
    parser.add_argument("--exec", action="store_true")
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--report", type=Path)
    # The run on the anchor's platform writes its records; another platform's run
    # compares with them (linux~platform) instead of with the stored outcomes.
    parser.add_argument("--outcomes", type=Path)
    parser.add_argument("--against", type=Path)
    parser.add_argument("--reference")
    args = parser.parse_args(argv)
    if args.reference and not args.against:
        parser.error("--reference needs --against")
    against = (
        json.loads(args.against.read_text(encoding="utf-8")) if args.against else None
    )
    checked = install_failures(args.python)
    members = corpus.pack_members()
    all_ids = corpus.pack_ids(members)
    ids = (
        corpus.ci_subset(all_ids) + corpus.ci_subset(all_ids, exec_cells=True)
        if args.ci_subset
        else corpus.shard(all_ids, args.shard)
    )
    keep = {
        i
        for i in ids
        if not (args.no_lsp and corpus.split_cell(i)[0].startswith("lsp."))
        and (args.exec or not corpus.is_exec(i))
    }
    args.work.mkdir(parents=True, exist_ok=False)
    cells = corpus.materialize(args.work / "baseline", keep.__contains__, members)
    cells.verify_inputs(cells.ids)
    register = compare.load_register(corpus.REGISTER)
    plain = [i for i in cells.ids if not corpus.is_exec(i)]
    reference = None
    if args.reference and against is not None:
        reference = run.compare_cells(
            cells,
            plain,
            all_ids,
            register,
            args.reference,
            args.work / "reference",
            args.jobs,
            against,
            moved=False,
        )
        records = reference.pop("outcomes")
        against = {part: {**against[part], **records[part]} for part in records}
    verdict = run.compare_cells(
        cells,
        cells.ids,
        all_ids,
        register,
        args.python,
        args.work / "cells",
        args.jobs,
        against,
    )
    outcomes = verdict.pop("outcomes")
    if args.outcomes:
        args.outcomes.parent.mkdir(parents=True, exist_ok=True)
        args.outcomes.write_text(json.dumps(outcomes, sort_keys=True), encoding="utf-8")
    if cells.skipped:
        verdict["skipped"] = {"cells": len(cells.skipped), "reason": corpus.LINUX_ONLY}
        print(
            f"skipped {len(cells.skipped)} cells: {corpus.LINUX_ONLY}", file=sys.stderr
        )
    for ident in verdict.get("refused_by_admission", ()):
        print(
            f"refused here by the route's platform admission: {ident}", file=sys.stderr
        )
    if reference is not None:
        verdict["reference"] = reference
        print(json.dumps({"reference": reference["counts"]}, sort_keys=True))
        held = hold_anchor_rows(register, plain, verdict)
        if held:
            verdict["anchor_registered"] = held
        for ident, rows in held.items():
            print(
                f"held by {', '.join(rows)}, a change from the reference release: {ident}",
                file=sys.stderr,
            )
    verdict["failures"][:0] = checked
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(text, encoding="utf-8")
    print(
        json.dumps(
            {k: verdict[k] for k in ("counts", "seconds")},
            sort_keys=True,
        )
    )
    for line in verdict["failures"][:50]:
        print(line, file=sys.stderr)
    return 1 if verdict["failures"] else 0


if __name__ == "__main__":
    sys.exit(main())
