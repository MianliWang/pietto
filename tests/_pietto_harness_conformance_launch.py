"""One conformance cell's process: the installed Pietto as its user runs it.

    python -P tests/_pietto_harness_conformance_launch.py cli ARGV...
    python -I tests/_pietto_harness_conformance_launch.py api ARGV...
    python -I tests/_pietto_harness_conformance_launch.py exec SCRIPT

``cli`` runs ``pietto.cli.main`` as the ``pietto`` console script does;
``api`` and ``exec`` run the api-render-1 and exec-render-1 drivers beside this file.
"""

from pathlib import Path
import runpy
import sys


def main() -> None:
    kind, *argv = sys.argv[1:]
    if kind == "cli":
        from pietto.cli import main as cli

        sys.argv = ["pietto", *argv]
        raise SystemExit(cli(argv))
    if kind not in ("api", "exec"):
        raise SystemExit(f"unknown kind {kind!r}")
    driver = (
        Path(__file__).resolve().with_name(f"_pietto_harness_conformance_{kind}.py")
    )
    sys.argv = [str(driver), *argv]
    runpy.run_path(str(driver), run_name="__main__")


if __name__ == "__main__":
    main()
