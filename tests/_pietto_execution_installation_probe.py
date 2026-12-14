"""S18 wheelhouse and fresh prefixes; import acquires nothing.

`wheelhouse` verifies the lock's exact artifacts; `materialize` installs one
selection into a fresh prefix by one normal resolver command (no --no-deps, no
preloaded drivers), then runs `uv pip check` and `uv pip freeze`.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
import subprocess
import time
import tomllib
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "pietto-phase68-slice18-"
# The exact CPython 3.13 Linux x86-64 artifact of each selected distribution.
WHEELHOUSE = {
    "antlr4-python3-runtime": "antlr4_python3_runtime-4.13.2-py3-none-any.whl",
    "pyarrow": "pyarrow-26.0.1-cp313-cp313-manylinux_2_28_x86_64.whl",
    "psycopg": "psycopg-3.3.10-py3-none-any.whl",
    "psycopg-binary": "psycopg_binary-3.3.10-cp313-cp313-manylinux2014_x86_64.manylinux_2_17_x86_64.whl",
    "mysql-connector-python": "mysql_connector_python-26.10.0-cp313-cp313-manylinux_2_28_x86_64.whl",
    "adbc-driver-manager": "adbc_driver_manager-1.13.0-cp313-cp313-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
    "adbc-driver-postgresql": "adbc_driver_postgresql-1.13.0-py3-none-manylinux_2_26_x86_64.manylinux_2_28_x86_64.whl",
    "typing-extensions": "typing_extensions-4.16.0-py3-none-any.whl",
}
MAX_ARTIFACT = 96 * 1024 * 1024


def _environment(cache):
    """The registered-worker environment without any ambient interpreter,
    project or uv configuration; installers get an explicit owned cache."""
    from _pietto_target_conformance_resources import clean_environment

    env = {
        k: v
        for k, v in clean_environment().items()
        if k
        not in {
            "VIRTUAL_ENV",
            "PYTHONPATH",
            "PYTHONHOME",
            "UV_PYTHON",
            "UV_PROJECT_ENVIRONMENT",
            "UV_NO_SYNC",
            "UV_LOCKED",
            "CONDA_PREFIX",
        }
    }
    env.update(UV_CACHE_DIR=str(cache), UV_NO_CONFIG="1", UV_NO_PROGRESS="1")
    env["PYTHONNOUSERSITE"] = "1"
    return env


def _run(argv, log, *, env, cwd, seconds=900):
    with log.open("ab") as handle:
        handle.write(("$ " + " ".join(map(str, argv)) + "\n").encode())
        handle.flush()
        result = subprocess.run(
            [str(a) for a in argv],
            cwd=cwd,
            env=env,
            capture_output=True,
            timeout=seconds,
        )
        handle.write(result.stdout + result.stderr)
    return {
        "argv": [str(a) for a in argv],
        "returncode": result.returncode,
        "stdout": result.stdout.decode("utf-8", "replace")[-16384:],
        "stderr": result.stderr.decode("utf-8", "replace")[-16384:],
    }


def _download(url, path, size, attempts=3):
    """A bounded transfer of an exact recorded artifact from its URL: 1 MiB
    reads, an idle timeout and a deadline per attempt, at most `attempts`
    attempts, each recorded; a partial file never survives an attempt."""
    temporary = path.with_name(path.name + ".partial")
    record = []
    for attempt in range(1, attempts + 1):
        started = time.monotonic()
        temporary.unlink(missing_ok=True)
        try:
            request = urllib.request.Request(
                url, headers={"User-Agent": "pietto-s18-probe"}
            )
            with urllib.request.urlopen(request, timeout=60) as response:
                final, status, received = response.geturl(), response.status, 0
                with temporary.open("wb") as out:
                    while True:
                        if time.monotonic() - started > 900:
                            raise TimeoutError("S18_ARTIFACT_DEADLINE")
                        chunk = response.read(1024 * 1024)
                        if not chunk:
                            break
                        received += len(chunk)
                        if received > min(size, MAX_ARTIFACT):
                            raise ValueError("S18_ARTIFACT_SIZE:" + path.name)
                        out.write(chunk)
            if received != size:
                raise ValueError("S18_ARTIFACT_SIZE:" + path.name)
            temporary.rename(path)
            record.append(
                {
                    "attempt": attempt,
                    "status": status,
                    "final_url_host": final.split("/")[2],
                    "bytes": received,
                    "seconds": time.monotonic() - started,
                }
            )
            return record
        except (OSError, TimeoutError) as error:
            record.append(
                {
                    "attempt": attempt,
                    "error": type(error).__name__,
                    "seconds": time.monotonic() - started,
                }
            )
    temporary.unlink(missing_ok=True)
    raise ValueError("S18_ARTIFACT_TRANSFER:" + path.name + ":" + json.dumps(record))


def wheelhouse(directory):
    """The lock's exact artifacts, verified by size and hash; reused when an
    identical verified file already exists in this owned directory."""
    lock = tomllib.loads((ROOT / "uv.lock").read_text())
    target = directory / (PREFIX + "wheelhouse")
    target.mkdir(mode=0o700, exist_ok=True)
    entries = []
    packages = {p["name"]: p for p in lock["package"]}
    for name, filename in WHEELHOUSE.items():
        (wheel,) = [
            w
            for w in packages[name]["wheels"]
            if w["url"].rsplit("/", 1)[1] == filename
        ]
        path = target / filename
        transfer = None
        if not path.exists():
            transfer = _download(wheel["url"], path, wheel["size"])
        data = path.read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        if len(data) != wheel["size"] or "sha256:" + digest != wheel["hash"]:
            raise ValueError("S18_WHEELHOUSE:" + filename)
        entries.append(
            {
                "name": name,
                "version": packages[name]["version"],
                "file": filename,
                "url": wheel["url"],
                "bytes": len(data),
                "sha256": digest,
                "transfer": transfer,
            }
        )
    constraints = directory / (PREFIX + "constraints.txt")
    constraints.write_text(
        "".join(e["name"] + "==" + e["version"] + "\n" for e in entries)
    )
    return target, constraints, entries


def materialize(prefix, interpreter, wheel, extras, house, constraints, cache, log):
    """One fresh prefix and one normal resolver command for this selection."""
    env = _environment(cache)
    cwd = prefix.parent
    venv = _run(["uv", "venv", "--python", interpreter, prefix], log, env=env, cwd=cwd)
    if venv["returncode"]:
        raise ValueError("S18_PREFIX:" + prefix.name)
    python = prefix / "bin/python"
    target = str(wheel) + ("[" + ",".join(extras) + "]" if extras else "")
    install = _run(
        [
            "uv",
            "pip",
            "install",
            "--python",
            python,
            "--no-index",
            "--find-links",
            house,
            "--constraint",
            constraints,
            "--link-mode",
            "copy",
            "--strict",
            target,
        ],
        log,
        env=env,
        cwd=cwd,
    )
    check = _run(["uv", "pip", "check", "--python", python], log, env=env, cwd=cwd)
    freeze = _run(["uv", "pip", "freeze", "--python", python], log, env=env, cwd=cwd)
    return {"venv": venv, "install": install, "check": check, "freeze": freeze}
