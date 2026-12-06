"""One conformance cell's process: the installed Pietto under the harness's hook and witness.

    python -P tests/_pietto_harness_conformance_launch.py MODE TRACE cli ARGV...
    python -I tests/_pietto_harness_conformance_launch.py MODE TRACE api ARGV...

MODE ``current`` runs the install as it is. MODE ``python`` first puts every key the
install routes into ``pietto._dispatch._PYTHON_ONLY``, so a native install answers
every call on its Python path; no environment variable selects an implementation.
Either way ``_dispatch._TRACE`` records each claim, written to TRACE as JSON when the
process ends. ``cli`` runs ``pietto.cli.main`` as the ``pietto`` console script does;
``api`` runs the api-render-1 driver beside this file.
"""

import json
from pathlib import Path
import runpy
import sys


def main() -> None:
    mode, trace, kind, *argv = sys.argv[1:]
    from pietto import _dispatch

    if mode == "python":
        native = _dispatch._native()
        _dispatch._PYTHON_ONLY = native[1] if native is not None else frozenset()
    elif mode != "current":
        raise SystemExit(f"unknown mode {mode!r}")
    _dispatch._TRACE = []
    try:
        if kind == "cli":
            from pietto.cli import main as cli

            sys.argv = ["pietto", *argv]
            raise SystemExit(cli(argv))
        driver = (
            Path(__file__).resolve().with_name("_pietto_harness_conformance_api.py")
        )
        sys.argv = [str(driver), *argv]
        runpy.run_path(str(driver), run_name="__main__")
    finally:
        Path(trace).write_text(json.dumps(_dispatch._TRACE), encoding="utf-8")


if __name__ == "__main__":
    main()
