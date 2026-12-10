"""The conformance comparison outside pytest: the in-tree comparison of ci.yml's wheel job, or a shard by hand.

    python -I tests/_pietto_harness_conformance_ab.py --python PY --work DIR
        [--shard K/N | --ci-subset] [--no-lsp] [--exec] [--jobs N] [--report FILE]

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
reason, in the report. Exit 0 when the install passes its checks and is equal outside
the register; 1 otherwise. A pack, corpus or register defect raises, as does an install
on another interpreter or platform.
"""

import argparse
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


def main(argv: list[str] | None = None) -> int:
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
    args = parser.parse_args(argv)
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
        args.outcomes.write_text(json.dumps(outcomes, sort_keys=True), encoding="utf-8")
    if cells.skipped:
        verdict["skipped"] = {"cells": len(cells.skipped), "reason": corpus.LINUX_ONLY}
        print(
            f"skipped {len(cells.skipped)} cells: {corpus.LINUX_ONLY}", file=sys.stderr
        )
    verdict["failures"][:0] = checked
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if args.report:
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
