"""Install the release set on every interpreter a runner has (the release recipe's installs job).

    python -I tools/native/release/install_matrix.py RELEASE_DIR FALLBACK_DIR PLATFORM LABEL=PYTHON ...

RELEASE_DIR holds the four abi3 wheels (the compare job's set), FALLBACK_DIR PyPI's 0.2.3
py3-none-any wheel and its antlr4 runtime, both checked by sha256 before this runs. For each
interpreter, pip (the venv's own) and uv each install `pietto` by resolution from those two
directories only, so the installer picks the file as it would from PyPI. A GIL interpreter from
3.13 on must get this platform's abi3 wheel and import the extension (`pietto._native`, `pietto
--version`); 3.12, below the abi3 floor and Requires-Python (SW-28), and a free-threaded one,
which cannot load abi3, must get 0.2.3's pure wheel, with no extension. A label
whose PYTHON is empty (the runner image has no such interpreter) is reported as skipped; only
3.14t and 3.15 may be skipped. Prints one line per check; exit 1 on any failure.
"""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from check_wheel import TAGS

OPTIONAL = {"3.14t", "3.15"}
PROBE = (
    "import json, sys, sysconfig\n"
    "from importlib.metadata import distribution\n"
    "d = distribution('pietto')\n"
    "tags = [l.split(': ', 1)[1] for l in d.read_text('WHEEL').splitlines() if l.startswith('Tag: ')]\n"
    "try:\n"
    "    import pietto._native\n"
    "    impl = 'native'\n"
    "except ImportError as error:\n"
    "    impl = f'ImportError: {error}'\n"
    "print(json.dumps({'python': sys.version.split()[0], 'gil_disabled': bool(sysconfig.get_config_var('Py_GIL_DISABLED')),\n"
    "                  'version': d.version, 'tags': tags, 'implementation': impl}))\n"
)


def run(cmd: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(
        cmd, check=False, capture_output=True, text=True, encoding="utf-8"
    )


def install(installer: str, python: str, venv: Path, finds: list[str]) -> str:
    links = [arg for d in finds for arg in ("--find-links", d)]
    if installer == "pip":
        steps = [
            [python, "-m", "venv", str(venv)],
            [
                str(bin_dir(venv) / "python"),
                "-m",
                "pip",
                "install",
                "--no-index",
                *links,
                "pietto",
            ],
        ]
    else:
        steps = [
            ["uv", "venv", "--python", python, str(venv)],
            [
                "uv",
                "pip",
                "install",
                "--python",
                str(venv),
                "--no-index",
                *links,
                "pietto",
            ],
        ]
    for step in steps:
        done = run(step)
        if done.returncode:
            return f"{' '.join(step[:4])} exited {done.returncode}: {done.stderr.strip()[-400:]}"
    return ""


def bin_dir(venv: Path) -> Path:
    return venv / ("Scripts" if os.name == "nt" else "bin")


def check(
    platform: str, label: str, python: str, release: str, fallback: str
) -> list[str]:
    abi3 = f"cp313-abi3-{TAGS[platform][0]}"
    problems = []
    for installer in ("pip", "uv"):
        venv = Path(tempfile.mkdtemp(prefix=f"im-{installer}-"))
        failed = install(installer, python, venv, [release, fallback])
        if failed:
            problems.append(f"{label} {installer}: {failed}")
            continue
        facts = json.loads(
            run([str(bin_dir(venv) / "python"), "-I", "-c", PROBE]).stdout or "{}"
        )
        pure = facts.get("gil_disabled") or facts.get("python", "").startswith("3.12.")
        want = ["py3-none-any"] if pure else [abi3]
        if facts.get("tags") != want:
            problems.append(
                f"{label} {installer}: installed {facts.get('tags')}, wanted {want}"
            )
        native = facts.get("implementation") == "native"
        if native == bool(pure):
            problems.append(
                f"{label} {installer}: implementation {facts.get('implementation')!r}"
            )
        script = bin_dir(venv) / ("pietto.exe" if os.name == "nt" else "pietto")
        shown = run([str(script), "--version"])
        if shown.returncode or str(facts.get("version")) not in shown.stdout:
            problems.append(
                f"{label} {installer}: pietto --version gave {shown.returncode} {shown.stdout!r}"
            )
        print(f"{label} {installer}: {facts}, --version {shown.stdout.strip()!r}")
    return problems


def main() -> int:
    release, fallback, platform, *pairs = sys.argv[1:]
    problems = []
    for pair in pairs:
        label, _, python = pair.partition("=")
        if not python:
            if label not in OPTIONAL:
                problems.append(f"{label}: no interpreter, and it is required")
            print(f"{label}: skipped, not on this runner image")
            continue
        problems += check(platform, label, python, release, fallback)
    print(json.dumps({"platform": platform, "problems": problems}, indent=1))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
