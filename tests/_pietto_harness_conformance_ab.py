"""The conformance comparison outside pytest: the in-tree A/B of ci.yml's native wheel jobs, or a shard by hand.

    python -I tests/_pietto_harness_conformance_ab.py --python PY --work DIR
        [--shard K/N | --ci-subset] [--no-lsp] [--exec] [--jobs N] [--report FILE]

PY is the interpreter of the install to compare (a native wheel's clean venv, or a pure
install); the comparison and the register are those of tests/test_harness_conformance.py:
a native install's native path against its Python path, a pure install against the
reference release's stored outcomes on that release's interpreter and platform only.
``--shard K/N`` keeps the cells whose position in the sorted cell list is K modulo N
(default all), ``--ci-subset`` the CI subset; ``--no-lsp`` leaves out the lsp cells
(Windows: a drive path is not a plain file URI). The exec cells run only with ``--exec``
(the shard's exec cells, or the exec CI subset), and then PY's install must have the
execute-duckdb extra. Linux-only cells (env E0-linux) are skipped elsewhere, with the
reason, in the report. Exit 0 when the install is equal
outside the register and, if native, claims exactly the keys of the tree's routes.txt
and, if it claims any, answers some cell natively; 1 otherwise. A pack, corpus or
register defect raises, as does a pure install on another interpreter or platform.
"""

import argparse
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))

import _pietto_harness_conformance_compare as compare  # noqa: E402
import _pietto_harness_conformance_corpus as corpus  # noqa: E402
import _pietto_harness_conformance_run as run  # noqa: E402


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
    args = parser.parse_args(argv)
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
        cells, cells.ids, all_ids, register, args.python, args.work / "cells", args.jobs
    )
    if cells.skipped:
        verdict["skipped"] = {"cells": len(cells.skipped), "reason": corpus.LINUX_ONLY}
        print(
            f"skipped {len(cells.skipped)} cells: {corpus.LINUX_ONLY}", file=sys.stderr
        )
    if verdict["implementation"] == "native":
        # As the pytest twin: a wheel that claims no key compares Python with Python.
        routes = sorted(
            line
            for line in (ROOT / "rust/crates/pietto-native/routes.txt")
            .read_text(encoding="utf-8")
            .splitlines()
            if line and not line.startswith("#")
        )
        g4 = verdict["g4"]
        if verdict["routes"] != routes:
            verdict["failures"].append(
                f"routes: the install claims {verdict['routes']}, routes.txt {routes}"
            )
        elif routes and not g4["claimed equal"] + g4["claimed registered"]:
            verdict["failures"].append("routes: no cell ran natively")
    text = json.dumps(verdict, indent=1, sort_keys=True) + "\n"
    if args.report:
        args.report.write_text(text, encoding="utf-8")
    print(
        json.dumps(
            {k: verdict[k] for k in ("implementation", "counts", "g4", "seconds")},
            sort_keys=True,
        )
    )
    for line in verdict["failures"][:50]:
        print(line, file=sys.stderr)
    return 1 if verdict["failures"] else 0


if __name__ == "__main__":
    sys.exit(main())
