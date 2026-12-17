"""Compare two trusted local manylinux wheels. No index or application database."""

import argparse
import hashlib
import json
import platform
import statistics
import subprocess
import tempfile
import time
import venv
from pathlib import Path
from zipfile import ZipFile

PROBE = Path(__file__).resolve().with_name("_probe.py")
MARKER = "pietto/_native.marker"
BUILDS = ("full", "without_duckdb")


def measure(path):
    with path.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    with ZipFile(path) as wheel:
        files = wheel.infolist()
        (native,) = [f for f in files if f.filename.endswith((".so", ".pyd"))]
        assert len(files) == len(set(wheel.namelist()))
        return dict(
            filename=path.name,
            sha256=digest,
            wheel_bytes=path.stat().st_size,
            unpacked_bytes=sum(f.file_size for f in files),
            native_compressed_bytes=native.compress_size,
            native_bytes=native.file_size,
            marker=wheel.read(MARKER).decode(),
        )


def compare_members(full, small):
    assert full.name == small.name
    with ZipFile(full) as a, ZipFile(small) as b:
        assert set(a.namelist()) == set(b.namelist())
        for name in a.namelist():
            if not name.endswith((".so", ".dist-info/RECORD")) and name != MARKER:
                assert a.read(name) == b.read(name), name


def install(python, *wheels):
    start = time.perf_counter()
    subprocess.run(
        [
            python,
            "-I",
            "-m",
            "pip",
            "--isolated",
            "--disable-pip-version-check",
            "install",
            "--no-index",
            "--no-cache-dir",
            "--no-compile",
            *wheels,
        ],
        check=True,
        stdout=subprocess.DEVNULL,
        cwd=python.parent.parent,
    )
    return round(1000 * (time.perf_counter() - start), 1)


def probe(python, mode, source):
    return json.loads(
        subprocess.check_output(
            [python, "-I", "-B", PROBE, mode, source],
            cwd=python.parent.parent / "probe",
        )
    )


def compare(work, args, wheels):
    paths = {}
    data = {name: measure(path) for name, path in wheels.items()}
    full, small = data["full"], data["without_duckdb"]
    assert full["marker"] != small["marker"]
    compare_members(wheels["full"], wheels["without_duckdb"])
    timings = {name: [] for name in BUILDS}
    for i in range(args.rounds):
        for name in BUILDS if i % 2 == 0 else reversed(BUILDS):
            env = work / f"{name}-{i}"
            venv.EnvBuilder(with_pip=True).create(env)
            python = env / "bin/python"
            timings[name].append(install(python, wheels[name]))
            paths[name] = python

    for name, python in paths.items():
        (python.parent.parent / "probe").mkdir()
        result = data[name]
        result["install_ms"] = timings[name]
        result["median_ms"] = statistics.median(timings[name])
        result["base"] = base = probe(python, "base", args.source)
        assert base["code_identity"] == result["marker"]
        version = subprocess.check_output(
            [python.with_name("pietto"), "--version"], cwd=work
        )
        assert version.decode().strip() == "pietto " + base["installed"]["pietto"]
        consumer = args.source / "tests/_pietto_release_consumer.py"
        subprocess.run(
            [python, "-I", "-B", consumer],
            cwd=work,
            check=True,
            stdout=subprocess.DEVNULL,
        )
    assert full["base"]["documents"] == small["base"]["documents"]
    assert full["base"]["installed"] == small["base"]["installed"]
    for name, other in zip(BUILDS, reversed(BUILDS)):
        python = paths[name]
        data[name]["foreign_bundle"] = probe(
            python, "foreign", paths[other].parent.parent / "probe"
        )
        if args.pyarrow_wheel:
            install(python, f"{wheels[name]}[execute-duckdb]", args.pyarrow_wheel)
            result = probe(python, name, args.source)
            assert result["code_identity"] == data[name]["marker"]
            assert (
                result["documents"].items() <= data[name]["base"]["documents"].items()
            )
            data[name]["with_extra"] = result
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", type=Path, required=True)
    parser.add_argument("--without-duckdb", type=Path, required=True)
    parser.add_argument("--pyarrow-wheel", type=Path)
    parser.add_argument("--released-dir", type=Path)
    parser.add_argument("--rounds", type=int, default=6)
    parser.add_argument("--source", type=Path, default=PROBE.parents[2])
    args = parser.parse_args()
    if not __debug__ or args.rounds < 2 or args.rounds % 2:
        parser.error("Use normal Python assertions and an even number of rounds >= 2")
    args.source = args.source.resolve()
    wheels = {name: getattr(args, name).resolve() for name in BUILDS}
    report = dict(python=platform.python_version(), platform=platform.platform())
    if args.pyarrow_wheel:
        args.pyarrow_wheel = args.pyarrow_wheel.resolve()
    if args.released_dir:
        released = sorted(args.released_dir.glob("pietto-*.whl"))
        assert len(released) == 4
        report["release_sizes"] = [measure(w) for w in released]
    with tempfile.TemporaryDirectory(prefix="pietto-comparison-") as work:
        report["builds"] = compare(Path(work), args, wheels)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
