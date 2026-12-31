from __future__ import annotations

import ast
from copy import deepcopy
from dataclasses import replace
import fnmatch
import importlib.util
import io
import json
import os
import re
import shutil
import subprocess
import sys
import time
import tomllib
from types import SimpleNamespace
from typing import Any, cast
from xml.etree import ElementTree

import pytest
from pathlib import Path

from _pietto_ci_workflow import job as _job
from scripts import ci_rust_cache, ci_rust_tests, ci_sqlite, publish_release

REPO_ROOT = Path(__file__).resolve().parents[1]
WORKFLOW_PATH = REPO_ROOT / ".github/workflows/ci.yml"
MAC_FETCH = WORKFLOW_PATH.with_name("macos-fetch.yml")
# Natural CI's Windows jobs, off every push since topology 5 (PL.140), behind the
# Windows wheel they install since topology 7 (SW-05), and from topology 8
# (PL.158 (1), PL.160) macOS's native jobs, copies of ci.yml's with the Linux wheel
# and A/B whose outcomes the macOS A/B reads.
WINDOWS_PATH = REPO_ROOT / ".github/workflows/windows.yml"
WINDOWS_JOBS = ("windows_thirteen", "windows_fourteen")
DAILY_NATIVE = (
    "native_wheel_linux",
    "native_ab_linux",
    "native_wheel",
    "native_ab",
    "native_tests",
)
DAILY_JOBS = ("windows_wheel", *WINDOWS_JOBS, *DAILY_NATIVE)
# The release recipe's four native wheels, off every push too (PL.141 (3)): each
# platform built twice on its runner, the Linux ones in the manylinux_2_28 image
# pinned by digest.
RELEASE_PATH = REPO_ROOT / ".github/workflows/rust-release.yml"
RELEASE_RUNNERS = {
    "linux-x86_64": "ubuntu-24.04",
    "linux-aarch64": "ubuntu-24.04-arm",
    "macos-arm64": "macos-15",
    "windows-x86_64": "windows-2025",
}
RELEASE_IMAGES = {
    "linux-x86_64": "quay.io/pypa/manylinux_2_28_x86_64@sha256:d086f64cddcace250ef0f0073583c51b8298159303290a730c9f59bd91edfd2c",
    "linux-aarch64": "quay.io/pypa/manylinux_2_28_aarch64@sha256:34a5e614a4eb26f73f8bf44cbbf2acf8011620453d03ea35a58537bb3cde44de",
}
# The recipe that builds a Linux wheel in its image: the release's, Gate 2's and, since
# its SQLite is the qualified build, the push's Linux wheel (PL.138 (8)).
RECIPE = "tools/native/release/build-manylinux.sh"
WINDOWS_SHARDS = ("sql-a-f-and-areas", "sql-g-and-semantic", "sql-h-z")
PYTHON_VERSION_PATH = REPO_ROOT / ".python-version"
PRIMARY = (("3.13", "thirteen"), ("3.14", "fourteen"))
# Exact setup-python patch per logical family. Reports compare the full
# python_version, so every producer and consumer of a family moves together.
SETUP_PATCH = {"3.13": "3.13.15", "3.14": "3.14.10"}
# The two Windows jobs reuse the ARM jobs' complete step lists.
STEP_ALIASES = {
    "native_wheel_windows": "native_wheel",
    "native_ab_windows": "native_ab",
}
EXPECTED_JOBS = (
    "checks_thirteen",
    "package_thirteen",
    "runtime_thirteen",
    "python_thirteen",
    "checks_fourteen",
    "package_fourteen",
    "runtime_fourteen",
    "python_fourteen",
    "qualified_thirteen",
    *(
        NATIVE_JOBS := (
            "native_lint",
            "native_duckdb",
            "native_oracle",
            "native_wheel_linux",
            "native_ab_linux",
            "native_wheel",
            "native_ab",
            *STEP_ALIASES,
            "native_tests",
        )
    ),
    "target_conformance",
    "target_conformance_aggregate",
)
# The distinct build recipes, each on the build cache, run on the pinned images
# of the wheel platforms, since the compiler enters the bundled SQLite's identity; each
# other platform's A/B job runs on that platform's.
BUILDS = {
    "native_lint": "ubuntu-24.04",
    "native_duckdb": "ubuntu-24.04",
    "native_oracle": "ubuntu-24.04",
    "native_wheel_linux": "ubuntu-24.04",
    "native_wheel": "${{ matrix.os }}",
    "native_tests": "${{ matrix.os }}",
}
NATIVE_RUNNERS = BUILDS | {
    job: "${{ matrix.os }}" for job in ("native_ab", *STEP_ALIASES)
}
# The build cache's two composite actions (PL.153 (4)).
CACHE_ACTIONS = {
    step: REPO_ROOT / f".github/actions/rust-cache/{step}/action.yml"
    for step in ("restore", "save")
}
# The target jobs use 3.13. Qualification pins its own patch. The wheel
# jobs build with 3.13 one abi3 wheel that every Python installs.
EXPECTED_PINS = {
    job: [SETUP_PATCH[next((p for p, w in PRIMARY if job.endswith("_" + w)), "3.13")]]
    for job in (*EXPECTED_JOBS, *DAILY_JOBS)
} | {
    "qualified_thirteen": ["3.13.13"],
    "native_lint": [],
    "native_duckdb": [],
    "native_tests": [],
}
ACTIONS = {
    "actions/checkout": ("3d3c42e5aac5ba805825da76410c181273ba90b1", "v7.0.1"),
    "actions/setup-python": ("6d4fd22b20465ccc0f7354476588e8df7c9ca0e0", "v7.1.0"),
    "actions/setup-java": ("d1374f8ac74474200d16ef8ecee22c7ae7a51880", "v6.3.0"),
    "astral-sh/setup-uv": ("36300bab3f61b84e19f32b6bd26b7897f3c7e951", "v10.4.2"),
    "actions/upload-artifact": ("cf430e030ddbb5b0abf93d22962f4752f3646cd9", "v7.0.2"),
    "actions/download-artifact": ("9000827ccba6bdab643e8b6fd33ac0654aef8333", "v8.0.2"),
    "actions/cache": ("55cc8345863c7cc4c66a329aec7e433d2d1c52a9", "v6.1.0"),
}
AUXILIARY = (
    "uv run python scripts/check_generated.py",
    "uv run python scripts/check_goldens.py",
    "uv run python scripts/package_smoke.py",
)


def _setup_pins(workflow: str, jobs=EXPECTED_JOBS) -> dict[str, list[str]]:
    pins = {
        job: re.findall(
            r'(?m)^          python-version: "([^"]*)"$', _job(workflow, job)
        )
        for job in jobs
    }
    assert workflow.count("python-version:") == sum(map(len, pins.values()))
    for alias, owner in STEP_ALIASES.items():
        if alias in pins:
            assert not pins[alias]
            pins[alias] = pins[owner]
    return pins


def _all_setup_pins(ci: str, windows: str) -> dict[str, list[str]]:
    return _setup_pins(ci) | _setup_pins(windows, DAILY_JOBS)


def test_ci_triggers_permissions_runner_and_matrix_are_exact() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    assert re.search(
        r"(?m)^on:\n  pull_request:\n  push:\n    branches:\n      - main$", workflow
    )
    assert re.search(r"(?m)^permissions:\n  contents: read$", workflow)
    assert (
        tuple(re.findall(r"(?m)^  ([a-z_]+):$", workflow.split("jobs:\n", 1)[1]))
        == EXPECTED_JOBS
    )
    for job in EXPECTED_JOBS:
        runner = NATIVE_RUNNERS.get(job, "ubuntu-latest")
        assert _job(workflow, job).count(f"runs-on: {runner}") == 1
    assert workflow.count("runs-on:") == len(EXPECTED_JOBS)
    assert PYTHON_VERSION_PATH.read_text(encoding="utf-8") == "3.13\n"
    windows = WINDOWS_PATH.read_text(encoding="utf-8")
    assert _all_setup_pins(workflow, windows) == EXPECTED_PINS
    for _python, word in PRIMARY:
        runtime = _job(workflow, f"runtime_{word}")
        assert re.findall(r"(?m)^          - ([\w-]+)$", runtime) == [
            "shared-acquisition",
            "general-runtime-1",
            "general-runtime-2",
            "general-runtime-3",
            "general-runtime-4",
            "general-runtime-5",
        ]
        assert "fail-fast: false" in runtime
        assert "include:" not in runtime and "exclude:" not in runtime
    # Two six-way runtime matrices and the two-target matrix: 22 Python jobs once
    # topology 7 (SW-05) retired 3.12. Each installs the run's Linux wheel, and the
    # A/B has a job of its own. PL.153 (4) split the Rust checks in three, each
    # platform's tests in three shards and each other platform's wheel from its A/B
    # job; topology 8 (PL.158 (1), PL.160) took macOS's five to windows.yml and gave
    # pietto-jobs a shard of its own: 21 native jobs. 18 native jobs start; the 19
    # that install the wheel and the Linux A/B start once the wheel's job ends,
    # beside the other 17 (37, within the account's 40
    # concurrent hosted jobs, so no job waits for queue order, PL.146); the other A/B
    # jobs each need their own wheel and the Linux A/B outcomes.
    realized = _realized_job_names(workflow)
    assert sorted(realized) == sorted(ci.workloads.natural_jobs(ci.POLICY))
    assert len(realized) == 43
    needs = {
        job: re.findall(r"(?m)^    needs: (.*)$", _job(workflow, job))
        for job in EXPECTED_JOBS
    }
    first = [job for job in EXPECTED_JOBS if not needs[job]]
    assert set(first) == {*BUILDS, "native_wheel_windows"}
    installing = [
        j
        for j in EXPECTED_JOBS
        if needs[j] == ["native_wheel_linux"] and j != "native_ab_linux"
    ]
    assert installing == [
        *(
            f"{kind}_{word}"
            for _, word in PRIMARY
            for kind in ("checks", "package", "runtime")
        ),
        "qualified_thirteen",
        "target_conformance",
    ]
    started = len(_realized_job_names(workflow, first))
    assert started == 18
    assert needs["native_ab_linux"] == ["native_wheel_linux"]
    for suffix, platform in (("", "linux-aarch64"), ("_windows", "windows-x86_64")):
        wheel, compare = "native_wheel" + suffix, "native_ab" + suffix
        assert needs[compare] == [f"[{wheel}, native_ab_linux]"]
        for job in (wheel, compare):
            body = _job(workflow, job)
            assert re.findall(r"(?m)^          - ([\w-]+)$", body) == [platform]
            assert re.findall(r"- platform: (\S+)\n            os: (\S+)", body) == [
                (platform, RELEASE_RUNNERS[platform])
            ]
    assert len(_realized_job_names(workflow, installing)) + 1 + started - 1 == 37
    comparisons = ["native_ab_linux", "native_ab", "native_ab_windows"]
    waiting = [
        job for job in EXPECTED_JOBS if job not in first + installing + comparisons
    ]
    assert waiting == [
        "python_thirteen",
        "python_fourteen",
        "target_conformance_aggregate",
    ]
    assert "cancelled()" not in workflow


def test_native_jobs_install_the_toolchain_the_repository_pins() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    pinned = tomllib.loads(
        (REPO_ROOT / "rust-toolchain.toml").read_text(encoding="utf-8")
    )["toolchain"]
    install = (
        f"run: rustup toolchain install {pinned['channel']} --profile "
        f"{pinned['profile']} --component {','.join(pinned['components'])} "
        "--no-self-update\n"
    )
    assert install in MAC_FETCH.read_text(encoding="utf-8")
    # The Linux wheel's toolchain is the release recipe's, in its container.
    for job in BUILDS:
        assert _job(workflow, job).count(install) == (job != "native_wheel_linux")
    assert workflow.count("rustup toolchain install") == len(BUILDS) - 1
    # Every install brings the pinned components: rustup otherwise adds them inside maturin's
    # `cargo metadata`, where a failed install fails the release build.
    recipe = (REPO_ROOT / RECIPE).read_text(encoding="utf-8")
    components = ",".join(pinned["components"])
    assert (
        f" --default-toolchain {pinned['channel']} --component {components}\n" in recipe
    )
    release = RELEASE_PATH.read_text(encoding="utf-8")
    assert release.count(install.removeprefix("run: ").removesuffix("\n") + " && ") == 1
    windows = WINDOWS_PATH.read_text(encoding="utf-8")
    # windows.yml's copies of ci.yml's build jobs install it as theirs do.
    daily = ("windows_wheel", *(job for job in DAILY_NATIVE if job in BUILDS))
    for job in daily:
        assert _job(windows, job).count(install) == (job != "native_wheel_linux")
    assert windows.count("rustup toolchain install") == len(daily) - 1


def test_native_checks_lint_test_duckdb_and_run_the_parse_oracle() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    # Lane ciperf's split of the Rust checks (PL.153 (4)): each command in one job.
    owners = {
        "native_lint": (
            "run: python3 -I scripts/vendor_duckdb.py --check\n",
            "run: python3 -I scripts/gen_native_notices.py --check\n",
            "run: cargo fmt --manifest-path rust/Cargo.toml --all --check\n",
            "run: cargo clippy --locked --workspace --all-targets "
            "--features pietto-native/duckdb -- -D warnings\n",
            "rustup target add x86_64-pc-windows-msvc --toolchain 1.100.0\n",
            "cargo clippy --locked --target x86_64-pc-windows-msvc -p pietto-winfs "
            "-p pietto-cli-text -p pietto-project-base --all-targets -- -D warnings\n",
            "run: python3 -I scripts/crate_graph.py rust\n",
            "manifest=tools/pietto-review/Cargo.toml\n",
            'cargo fmt --manifest-path "$manifest" --all --check\n',
            'cargo clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings\n',
            'cargo test --locked --manifest-path "$manifest" --all-targets\n',
        ),
        "native_duckdb": (
            "cargo test --locked -p pietto-drivers -p pietto-execution --features duckdb "
            "--lib --test duckdb_pending --test duckdb_oracle\n",
            "cargo test --locked -p pietto-drivers -p pietto-execution --features duckdb "
            "--test integration forge_l5fp_exec3::test_execution_api_duckdb_arrow\n",
        ),
        "native_oracle": (
            "run: cargo test --locked -p pietto-cli-core --test portable_paths\n",
            "run: uv run python scripts/gen_parser_tables.py --check\n",
            "run: uv run python scripts/gen_vocabulary.py --check\n",
            'uv run python scripts/dump_parse.py "$RUNNER_TEMP/parse-oracle.jsonl"\n',
            'PIETTO_PARSE_ORACLE="$RUNNER_TEMP/parse-oracle.jsonl" '
            'PIETTO_PARSE_TREES="$RUNNER_TEMP/parse-trees.jsonl" cargo test --locked '
            "-p pietto-syntax --test oracle_parse -- --ignored\n",
            'uv run python scripts/dump_parse.py --check "$RUNNER_TEMP/parse-trees.jsonl"\n',
        ),
    }
    for job, commands in owners.items():
        for command in commands:
            assert workflow.count(command) == _job(workflow, job).count(command) == 1
    oracle = _job(workflow, "native_oracle")
    assert oracle.index("uv sync --locked") < oracle.index(
        "scripts/gen_parser_tables.py"
    )
    # The vendored duckdb's check fetches the index entry whose publication time G6
    # reads, which a cold cargo home lacks.
    at = _job(workflow, "native_lint").index
    assert (
        at("run: cargo fetch --locked\n")
        < at("scripts/vendor_duckdb.py --check")
        < at("scripts/crate_graph.py rust")
    )
    # Only the DuckDB and test jobs optimize their builds.
    opt = '      CARGO_PROFILE_DEV_OPT_LEVEL: "1"\n'
    assert workflow.count(opt) == 2
    for job in ("native_duckdb", "native_tests"):
        assert _job(workflow, job).count(opt) == 1


def test_linux_runs_the_scripted_postgres_cases_with_the_locked_driver() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    name = "      - name: Test the PostgreSQL ADBC owner on a scripted server\n"
    step = _job(workflow, "native_tests").split(name, 1)[1]
    assert step.startswith(
        "        # postgres_scripted's cases that load the driver are ignored without\n"
    )
    assert (
        "        if: matrix.platform == 'linux-x86_64' && matrix.shard == 'exec'\n"
    ) in step
    assert (
        "python3 -m pip install --disable-pip-version-check --require-hashes "
        '--no-deps --only-binary :all: --target "$RUNNER_TEMP/adbc" '
        "-r ../ci/adbc-postgresql-requirements.txt\n"
    ) in step
    assert (
        'PIETTO_ADBC_LIBRARY="$RUNNER_TEMP/adbc/adbc_driver_postgresql/'
        'libadbc_driver_postgresql.so" cargo test --locked -p pietto-exec '
        "--test integration -- --include-ignored postgres_scripted::\n"
    ) in step
    assert workflow.count(name) == workflow.count("--include-ignored") == 1
    # The target and the filter are the crate's integration binary and its module.
    crate = REPO_ROOT / "rust/crates/pietto-exec"
    manifest = tomllib.loads((crate / "Cargo.toml").read_text(encoding="utf-8"))
    assert {"name": "integration", "path": "tests/main.rs"} in manifest["test"]
    main = (crate / "tests/main.rs").read_text(encoding="utf-8")
    assert '\n#[path = "postgres_scripted.rs"]\nmod postgres_scripted;\n' in main
    # The driver is the wheel uv.lock locks for the execute-postgres-adbc extra.
    lock = tomllib.loads((REPO_ROOT / "uv.lock").read_text(encoding="utf-8"))
    (driver,) = (p for p in lock["package"] if p["name"] == "adbc-driver-postgresql")
    pins = (REPO_ROOT / "ci/adbc-postgresql-requirements.txt").read_text("utf-8")
    assert f"\nadbc-driver-postgresql=={driver['version']} \\\n" in pins
    assert re.findall(r"--hash=(sha256:[0-9a-f]{64})", pins) == [
        wheel["hash"]
        for wheel in driver["wheels"]
        if "manylinux" in wheel["url"] and "x86_64" in wheel["url"]
    ]


def test_each_native_wheel_smoke_checks_the_build_identity() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    # The extension's own identity against its marker (R-W9-52), with no Python
    # implementation module in between (R-L5-6).
    identity = (
        '-I -c "import pathlib; from pietto import _native; marker = '
        "pathlib.Path(_native.__file__).with_name('_native.marker'); assert "
        "_native.code_identity() == marker.read_text(encoding='ascii')\"\n"
    )
    for job in ("native_wheel_linux", "native_wheel"):
        assert _job(workflow, job).count(identity) == 1
    assert workflow.count(identity) == 2
    windows = WINDOWS_PATH.read_text(encoding="utf-8")
    assert _job(windows, "windows_wheel").count(identity) == 1
    # And in windows.yml's copies of the two wheel jobs (topology 8).
    assert windows.count(identity) == 1 + workflow.count(identity)
    for text in (workflow, windows):
        assert "import _dispatch" not in text and "project_compiled_loading" not in text


def test_every_push_wheel_compares() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    windows = WINDOWS_PATH.read_text(encoding="utf-8")
    for alias, owner in STEP_ALIASES.items():
        anchor = owner + "_steps"
        assert workflow.count("&" + anchor) == 1
        assert f"\n    steps: &{anchor}\n" in _job(workflow, owner)
        header, steps = _job(workflow, alias).split("\n    steps: ")
        assert steps.strip() == "*" + anchor
        assert "    defaults:\n      run:\n        shell: bash" in header
    # The Linux wheel's A/B job compares it with the stored 0.2.3 outcomes, each other
    # wheel of a push with that job's outcomes or, off Linux, with 0.2.3 on its runner
    # (below); the daily Windows wheel's jobs run the platform-neutral areas instead,
    # and windows.yml's copies of the two A/B jobs compare macOS's (topology 8).
    compare = "python -I tests/_pietto_harness_conformance_ab.py "
    for job in ("native_ab_linux", "native_ab"):
        assert _job(workflow, job).count(compare) == 1
    assert workflow.count(compare) == 2 == windows.count(compare)
    # With the duckdb_arrow route's engine in each comparison's CPython 3.13.13
    # environment, the comparison runs the exec cells, on Windows not yet.
    extra = '"$wheel[execute-duckdb]"; done\n'
    for job in ("native_ab_linux", "native_ab"):
        assert _job(workflow, job).count(extra) == 1
    assert workflow.count(extra) == 2 == windows.count(extra)
    assert _job(workflow, "native_ab_linux").count("--ci-subset --exec ") == 1
    for job in ("native_ab_linux", "native_ab"):
        assert _job(workflow, job).count("uv python install --no-bin 3.13.13\n") == 1
    outcomes = '"$RUNNER_TEMP/ab-outcomes/ab-outcomes.json"'
    assert _job(workflow, "native_ab_linux").count("--outcomes " + outcomes) == 1
    assert _job(workflow, "native_ab").count("--against " + outcomes) == 1
    exec_flag = "EXEC: ${{ runner.os != 'Windows' && '--exec' || '' }}\n"
    assert exec_flag in _job(workflow, "native_ab")
    # Each other platform's wheel builds at once and goes up for its A/B job, which
    # alone waits for the Linux A/B job (PL.153 (4)).
    wheel = "native-wheel-${{ github.run_id }}-${{ github.run_attempt }}-${{ matrix.platform }}\n"
    assert _job(workflow, "native_wheel").count("          name: " + wheel) == 1
    assert _job(workflow, "native_ab").count("          name: " + wheel) == 1
    assert workflow.count(wheel) == 2


def test_macos_and_windows_compare_with_0_2_3_on_their_runner() -> None:
    """0.2.3's own output on macOS and Windows is not Linux's (Windows' CRLF on stderr,
    backslash paths and code page, macOS' batch output), so there, by the lead's ruling
    under PL.153 (4), the native wheel is compared with 0.2.3 on the same runner: its pure
    wheel and its one runtime dependency, the two files rust-release.yml's installs job
    fetches and checks by sha256, in a second clean environment. aarch64 keeps this run's
    Linux outcomes and Linux x86-64 the stored ones."""
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    installs = _job(RELEASE_PATH.read_text(encoding="utf-8"), "installs")
    start, end = installs.index("          curl -fsSLO "), "| sha256sum -c -\n"
    fetch = installs[start : installs.index(end, start) + len(end)]
    assert fetch.count("curl -fsSLO https://files.pythonhosted.org/") == 2
    job = _job(workflow, "native_ab")
    reference = (
        "        if: runner.os != 'Linux'\n"
        "        run: |\n"
        '          mkdir "$RUNNER_TEMP/reference" && cd "$RUNNER_TEMP/reference"\n'
        + fetch
    )
    assert job.count(reference) == 1 and workflow.count(fetch) == 1
    compare = (
        '          if [ "$RUNNER_OS" != Linux ]; then\n'
        '            uv venv --python "$(uv python find --system --managed-python 3.13.13)"'
        ' "$RUNNER_TEMP/ref-venv"\n'
        '            uv pip install --python "$RUNNER_TEMP/ref-venv" --no-deps'
        ' "$RUNNER_TEMP"/reference/*.whl\n'
        '            set -- --reference "$RUNNER_TEMP/ref-venv/$BIN/python"\n'
        "          fi\n"
    )
    assert job.count(compare) == 1 and workflow.count("--reference ") == 1
    against = '--against "$RUNNER_TEMP/ab-outcomes/ab-outcomes.json" "$@"\n'
    assert job.index(reference) < job.index(compare) < job.index(against)


def test_arm_examples_use_the_run_wheel_outside_the_comparison_environment() -> None:
    for path in (WORKFLOW_PATH, WINDOWS_PATH):
        job = _job(path.read_text(encoding="utf-8"), "native_ab")
        steps = (
            '--against "$RUNNER_TEMP/ab-outcomes/ab-outcomes.json"',
            "if: matrix.platform == 'linux-aarch64' || matrix.platform == 'macos-arm64'",
            'export UV_PYTHON="$RUNNER_TEMP/ab-venv/bin/python"',
            'export UV_PROJECT_ENVIRONMENT="$RUNNER_TEMP/platform-venv"',
            "uv sync --locked --no-install-project",
            'uv pip install --python "$UV_PROJECT_ENVIRONMENT" --no-deps "$RUNNER_TEMP"/wheel/*.whl',
            '"$UV_PROJECT_ENVIRONMENT/bin/python" -I -c "import duckdb, pietto"',
            '"$UV_PROJECT_ENVIRONMENT/bin/python" -m pytest -q @ci/arm-wheel-tests.txt',
        )
        assert sorted(steps, key=job.index) == list(steps)
    nodes = (
        (REPO_ROOT / "ci/arm-wheel-tests.txt").read_text(encoding="utf-8").splitlines()
    )
    assert nodes and len(nodes) == len(set(nodes))
    assert all(
        re.fullmatch(r"tests/test_\w+\.py::test_\w+(?:\[\w+\])?", n) for n in nodes
    )


def test_the_linux_wheel_is_built_by_the_release_recipe() -> None:
    """PL.138 (8): Qualified 3.13 and the Linux A/B need the qualified SQLite build,
    whose compiler is the release image's, so the push's Linux wheel, which every Linux
    job installs, is built as rust-release.yml builds it: by its recipe in its image.
    Only the cache's two mounts, the target directory's owner and a fixed epoch differ."""
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    job = _job(workflow, "native_wheel_linux")
    assert f"\n      IMAGE: {RELEASE_IMAGES['linux-x86_64']}\n" in job
    steps = (
        'mv rust/target "$RUNNER_TEMP/target"\n',
        'docker run --rm -e SOURCE_DATE_EPOCH=946684800 -e HOST_UID="$(id -u)" \\\n'
        '            -v "$PWD:/io:ro" -v "$RUNNER_TEMP/wheel:/out" \\\n'
        '            -v "$RUNNER_TEMP/target:/build/target" '
        '-v "$HOME/.cargo/registry:/root/.cargo/registry" \\\n'
        f'            "$IMAGE" bash -c \'bash /io/{RECIPE} '
        '&& chown -R "$HOST_UID" /build/target\'\n',
        'mv "$RUNNER_TEMP/target" rust/target\n',
        "Save the build cache\n",
    )
    assert sorted(steps, key=job.index) == list(steps)
    assert workflow.count("docker run") == 1
    assert "maturin" not in job and "cargo " not in job


def test_native_builds_restore_two_cache_layers_that_no_pull_request_saves() -> None:
    """Lane ciperf's build cache (PL.153 (4)): a third-party layer keyed by what builds
    those crates and the month, and a layer of Pietto's crates keyed by the rust/ tree
    on top of it, saved by every run but a pull request's: a push, and windows.yml's
    daily and dispatched runs, which alone build macOS from topology 8."""
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    windows = WINDOWS_PATH.read_text(encoding="utf-8")
    restore = (
        "      - name: Restore the build cache\n"
        "        uses: ./.github/actions/rust-cache/restore\n"
        "        with:\n"
        "          name: "
    )
    save = (
        "      - name: Save the build cache\n"
        "        uses: ./.github/actions/rust-cache/save\n"
    )
    names = {}
    daily = ("windows_wheel", *(job for job in DAILY_NATIVE if job in BUILDS))
    for text, job in (
        *((workflow, job) for job in BUILDS),
        *((windows, job) for job in daily),
    ):
        block = _job(text, job)
        assert block.count(restore) == 1
        # windows.yml's copies of ci.yml's jobs keep their names (the copy test).
        names.setdefault(job, block.split(restore, 1)[1].split("\n", 1)[0])
        # After the toolchain (the Linux wheel's recipe brings its own) and before any
        # build. Save after uploads and before the separate review workspace.
        at = block.index
        builds = [at(c) for c in ("cargo ", "maturin build", RECIPE) if c in block]
        assert at(restore) < min(builds)
        if job != "native_wheel_linux":
            assert at("rustup toolchain install") < at(restore)
        if job == "native_tests":
            block, review = block.split(
                "      - name: Test the standalone review commands"
            )
            assert (
                "        if: matrix.platform == 'linux-aarch64' && matrix.shard == 'jobs'\n"
                "        working-directory: rust\n"
                "        run: cargo test --locked --manifest-path ../tools/pietto-review/Cargo.toml "
                "--target-dir target --test mcp --test import\n"
            ) in review
        assert block.endswith(save)
    # A job's cache name names its build: one whose cargo commands, features or
    # profile change takes a new one, as does the Linux wheel's image. The daily
    # Windows wheel restores the push's.
    assert names == {
        "native_lint": "lint",
        "native_duckdb": "duckdb-o1-joint",
        "native_oracle": "oracle",
        "native_wheel_linux": "wheel-${{ env.IMAGE }}",
        "native_wheel": "wheel",
        "native_tests": "${{ matrix.cache }}",
        "windows_wheel": "wheel",
    }
    assert workflow.count("rust-cache/") == 2 * len(BUILDS)
    assert windows.count("rust-cache/") == 2 * len(daily)
    release = RELEASE_PATH.read_text(encoding="utf-8")
    for text in (workflow, windows, release):
        assert "actions/cache" not in text and "hashFiles" not in text
    assert "rust-cache" not in release
    restore_action, save_action = (
        path.read_text(encoding="utf-8") for path in CACHE_ACTIONS.values()
    )
    # The third-party key: the job's name, the runner, the month (a cold start each
    # month bounds the builds that changes leave unused) and what builds those crates;
    # the Pietto layer's adds the rust/ tree.
    for fragment in (
        'prefix="rust-${{ inputs.name }}-$RUNNER_OS-$RUNNER_ARCH-$(date -u +%Y-%m)-"\n',
        "deps=\"${prefix}${{ hashFiles('rust-toolchain.toml', 'rust/Cargo.lock', "
        "'rust/Cargo.toml', 'rust/.cargo/config.toml', 'rust/vendor/**') }}\"\n",
        'own="$deps-own-$(git rev-parse HEAD:rust)"\n',
        "        restore-keys: ${{ steps.key.outputs.prefix }}\n",
        "        restore-keys: |\n"
        "          ${{ steps.key.outputs.deps }}-own-\n"
        "          ${{ steps.key.outputs.prefix }}\n",
        '"$PY" -I scripts/ci_rust_cache.py '
        '"${DEPS:+rust/target/rust-cache-deps.manifest}" '
        '"${OWN:+rust/target/rust-cache-own.manifest}"\n',
    ):
        assert restore_action.count(fragment) == 1
    # The Pietto layer restores first, so a job's stale one is evicted (least recent
    # use) before the third-party layer under it.
    order = [s.split("\n", 1)[0] for s in restore_action.split("\n    - name: ")[1:]]
    assert order[1:3] == ["Restore the Pietto layer", "Restore the third-party layer"]
    deps_paths = (
        "        path: |\n"
        "          ~/.cargo/registry/index\n"
        "          ~/.cargo/registry/cache\n"
        "          rust/target\n"
    )
    own = (
        "rust/target/*/build/pietto-*",
        "rust/target/*/build/pyvalue",
        "rust/target/*/*/build/pietto-*",
        "rust/target/*/*/build/pyvalue",
        "rust/target/rust-cache-own.manifest",
    )
    own_paths = "        path: |\n" + "".join(f"          {p}\n" for p in own)
    for text in (restore_action, save_action):
        assert text.count(own_paths) == 1
        assert text.count(deps_paths) == 1 + (text is save_action)
    # The Pietto layer holds every crate of the workspace, and the third-party layer
    # is saved without them.
    members = [
        tomllib.loads(path.read_text(encoding="utf-8"))["package"]["name"]
        for path in (REPO_ROOT / "rust/crates").glob("*/Cargo.toml")
    ]
    assert members
    assert all(fnmatch.fnmatchcase(m, "pietto-*") or m == "pyvalue" for m in members)
    # scripts/ci_rust_cache.py finds a path crate's builds by its directory's name.
    for path in REPO_ROOT.glob("rust/*/*/Cargo.toml"):
        manifest = tomllib.loads(path.read_text(encoding="utf-8"))
        assert manifest["package"]["name"] == path.parent.name
    assert f"rm -rf {' '.join(own)}\n" in save_action
    for manifest in ("own", "deps"):
        assert (
            f"git ls-files --stage -z -- rust > rust/target/rust-cache-{manifest}.manifest\n"
            in save_action
        )
    steps = save_action.split("\n    - name: ")[1:]
    assert len(steps) == 5
    for step, layer in zip(steps, ("OWN", "OWN", "DEPS", "DEPS")):
        assert (
            f"      if: github.event_name != 'pull_request' && env.RUST_CACHE_{layer}_HIT != 'true'\n"
            in step
        )
    # Each saving run looks a hit third-party layer up again at the job's end, so that
    # evictions take the Pietto layers it supersedes first (least recent use).
    assert steps[4].startswith("Mark the third-party layer used last\n")
    for line in (
        "      if: github.event_name != 'pull_request' && env.RUST_CACHE_DEPS_HIT == 'true'\n",
        "      uses: actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0\n",
        deps_paths,
        "        key: ${{ env.RUST_CACHE_DEPS_KEY }}\n        lookup-only: true\n",
    ):
        assert line in steps[4]
    # The tests' scratch under rust/target/tmp leaves before the third-party layer is saved.
    assert "\n        rm -rf rust/target/tmp  #" in steps[2]
    trim = steps[2].index('"$PY" -I scripts/ci_rust_cache.py --trim-deps\n')
    assert trim < steps[2].index("rm -rf rust/target/*/build/pietto-")
    for text in (restore_action, save_action):
        lowered = text.lower()
        assert not [f for f in FORBIDDEN if f in lowered] and "token" not in lowered


def test_rust_cache_omits_only_exports_linked_to_pietto_builds(
    tmp_path, monkeypatch
) -> None:
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("PATH", "")  # ar is optional
    target = tmp_path / "rust/target"
    for crate, binary, profile in (
        ("pietto-cli-core", "pietto", target / "debug"),
        ("pietto-native", "lib_native.so", target / "arm/release"),
    ):
        out = profile / "build" / crate / "unit/out"
        out.mkdir(parents=True)
        (out / binary).write_bytes(b"tool")
        (profile / binary).hardlink_to(out / binary)
        # Cargo's dep-info at the profile root is a separate file.
        (profile / "binary.d").write_bytes(b"info")
        (out / "binary.d").write_bytes(b"info")
        assert ci_rust_cache.trim_deps() == (1, len(b"tool"))
        assert not (profile / binary).exists()
        assert (out / binary).read_bytes() == b"tool"
        assert (profile / "binary.d").read_bytes() == b"info"
        assert (out / "binary.d").read_bytes() == b"info"


@pytest.mark.skipif(
    sys.platform != "linux" or not shutil.which("ar"), reason="GNU ar fixture"
)
def test_duckdb_cache_keeps_archives_and_objects_still_needed(
    tmp_path, monkeypatch
) -> None:
    monkeypatch.chdir(tmp_path)
    target = tmp_path / "rust/target"
    native = target / "debug/build/libduckdb-sys/one/out"
    cross = target / "arm/release/build/libduckdb-sys/two/out"
    thin = target / "release/build/libduckdb-sys/three/out"
    unrelated = target / "debug/build/other/one/out"
    for folder in (native, cross, thin, unrelated):
        folder.mkdir(parents=True)
        (folder / "part.o").write_bytes(b"archived")
        (folder / "other.o").write_bytes(b"separate")
        (folder / "bindgen.rs").write_bytes(b"bindings")
        archive = (
            "libduckdb_static_extension_autoregister.a"
            if folder == cross
            else "libduckdb.a"
        )
        subprocess.run(
            ["ar", "rcS", archive, "part.o"],
            cwd=folder,
            check=True,
        )
    (native.parent.parent / "link").symlink_to(
        unrelated.parent, target_is_directory=True
    )
    # Even a member in libduckdb.a must remain if a thin archive refers to it.
    subprocess.run(
        ["ar", "rcST", "libduckdb_static_extension_autoregister.a", "part.o"],
        cwd=thin,
        check=True,
    )
    before = {p: p.read_bytes() for p in target.rglob("*") if p.is_file()}
    assert ci_rust_cache.trim_deps() == (2, 2 * len(b"archived"))
    assert ci_rust_cache.trim_deps() == (0, 0)
    for folder in native, cross:
        del before[folder / "part.o"]
    assert {p: p.read_bytes() for p in target.rglob("*") if p.is_file()} == before


def test_rust_cache_dates_back_each_layers_files_and_deletes_stale_builds(
    tmp_path, monkeypatch, capsys
) -> None:
    monkeypatch.chdir(tmp_path)
    for name in (
        "rust/crates/pietto-a/Cargo.toml",
        "rust/crates/pietto-a/src/lib.rs",
        "rust/crates/pietto-a/src/b.rs",
        "rust/vendor/duckdb/Cargo.toml",
        "rust/vendor/duckdb/src/lib.rs",
    ):
        (tmp_path / name).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / name).write_text(name + "\n", encoding="utf-8")
    subprocess.run(["git", "init", "-q"], check=True)
    subprocess.run(["git", "add", "rust"], check=True)
    listing = subprocess.run(
        ["git", "ls-files", "--stage", "-z", "--", "rust"],
        check=True,
        capture_output=True,
    ).stdout
    # Each layer read this tree but for files of the other layer's crates, which it
    # does not vouch for, and the Pietto layer read an older lib.rs.
    target = tmp_path / "rust/target"
    target.mkdir()
    deps, own = target / "rust-cache-deps.manifest", target / "rust-cache-own.manifest"

    def older(*names: str) -> bytes:
        return b"\0".join(
            entry[:7] + b"1" * 40 + entry[47:]
            if entry and os.fsdecode(entry.split(b"\t", 1)[1]) in names
            else entry
            for entry in listing.split(b"\0")
        )

    deps.write_bytes(older("rust/crates/pietto-a/src/b.rs"))
    own.write_bytes(
        older("rust/crates/pietto-a/src/lib.rs", "rust/vendor/duckdb/src/lib.rs")
    )
    built = 978307200  # 2001-01-01: an earlier run's builds

    def unit(path: str, *sources: str) -> Path:
        out = target / path / "out"
        out.mkdir(parents=True)
        info = out / "unit.d"
        info.write_text(f"{out / 'unit.rlib'}: {' '.join(sources)}\n\n", "utf-8")
        os.utime(info, (built, built))
        return out.parent

    kept = {
        "sources dated back": unit(
            "debug/build/pietto-a/1", "crates/pietto-a/src/b.rs"
        ),
        "vendored, by its layer": unit(
            "debug/build/duckdb/2", "vendor/duckdb/src/lib.rs"
        ),
        "a registry crate": unit("debug/build/libc/3", "/gone/libc/src/lib.rs"),
    }
    dropped = {
        "a newer source": unit(
            "debug/build/pietto-a/4",
            "crates/pietto-a/src/b.rs",
            "crates/pietto-a/src/lib.rs",
        ),
        "a target's": unit(
            "x86_64-pc-windows-msvc/debug/build/pietto-a/5",
            "crates/pietto-a/src/lib.rs",
        ),
        "a source gone": unit("debug/build/pietto-a/6", "crates/pietto-a/src/c.rs"),
        "a vendored source gone": unit(
            "debug/build/duckdb/9", "vendor/duckdb/src/c.rs"
        ),
        "a build script's run": unit(
            "debug/build/pietto-a/7", "crates/pietto-a/src/b.rs"
        ),
        "no dep-info": target / "debug/build/pietto-a/8",
    }
    (target / "debug/build/pietto-a/7/run").mkdir()
    (target / "debug/build/pietto-a/8").mkdir()
    start = time.time()
    assert not (target / "tmp").exists()
    ci_rust_cache.main(*(path.relative_to(tmp_path).as_posix() for path in (deps, own)))
    # The tests' CARGO_TARGET_TMPDIR, which the save action deletes and cargo makes only when
    # it compiles an integration test or a bench, is there before the tests run.
    assert (target / "tmp").is_dir()
    assert capsys.readouterr().out == (
        "dated back 4 of 5 tracked rust/ files\ndeleted 6 stale builds of path crates\n"
        "dated 1 builds of Pietto's crates now\n"
    )
    # A Pietto build left is dated now, all of it at one instant, so that a third-party
    # layer saved after it (lane cispeed) does not make cargo rebuild it; the vendored
    # and registry builds keep their dates.
    stamps = {
        os.stat(Path(root) / name).st_mtime
        for root, _dirs, files in os.walk(kept["sources dated back"])
        for name in files
    }
    assert len(stamps) == 1 and stamps.pop() >= start
    for why in ("vendored, by its layer", "a registry crate"):
        assert os.stat(kept[why] / "out/unit.d").st_mtime == built

    def dated(name: str) -> bool:
        return os.stat(name).st_mtime == ci_rust_cache.OLD

    assert dated("rust/crates/pietto-a/src/b.rs")
    assert dated("rust/vendor/duckdb/src/lib.rs")
    assert not dated("rust/crates/pietto-a/src/lib.rs")
    assert [why for why, path in kept.items() if not path.is_dir()] == []
    assert [why for why, path in dropped.items() if path.exists()] == []
    # A layer not restored dates none of its files back.
    manifests = (deps.as_posix(), own.as_posix())
    assert ci_rust_cache.date_back(manifests[0], "") == (2, 5)
    assert ci_rust_cache.date_back("", manifests[1]) == (2, 5)
    assert ci_rust_cache.date_back("", "") == (0, 5)


def _shards(workflow: str) -> dict[str, dict[str, str]]:
    """Each native test shard's matrix entry: its packages, --alone binaries and cache."""
    include = _job(workflow, "native_tests").split("        include:\n", 1)[1]
    entries = re.findall(
        r"(?m)^          - shard: ([\w-]+)\n((?:            [a-z]+: .*\n|            #.*\n)+)",
        include,
    )
    return {
        shard: dict(re.findall(r"(?m)^            ([a-z]+): (.*)$", body))
        for shard, body in entries
    }


def _test_targets(package: str) -> set[str]:
    crate = REPO_ROOT / "rust/crates" / package
    manifest = tomllib.loads((crate / "Cargo.toml").read_text(encoding="utf-8"))
    names = {target["name"] for target in manifest.get("test", [])}
    if manifest["package"].get("autotests", True):
        names |= {path.stem for path in (crate / "tests").glob("*.rs")}
    return names


def test_native_test_shards_run_their_slowest_binaries_beside_the_rest() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    job = _job(workflow, "native_tests")
    assert (
        job.count(
            '          "$PY" -I ../scripts/ci_rust_tests.py ${{ matrix.alone }} -- --locked '
            "${{ matrix.packages }}\n"
        )
        == 1
    )
    assert (
        "          PY: ${{ runner.os == 'Windows' && 'python' || 'python3' }}\n" in job
    )
    shards = _shards(workflow)
    assert list(shards) == list(ci.workloads.NATIVE_SHARDS)
    crates = sorted(
        path.parent.name for path in REPO_ROOT.glob("rust/crates/*/Cargo.toml")
    )
    selected = {}
    for shard, entry in shards.items():
        words = entry["packages"].split()
        if words[0] == "--workspace":
            selected[shard] = set(crates) - set(words[2::2])
        else:
            selected[shard] = set(words[1::2])
        # Each --alone binary is a test target of the shard's packages.
        alone = entry.get("alone", "").split()
        assert alone[::2] == ["--alone"] * (len(alone) // 2)
        targets = set().union(*map(_test_targets, selected[shard]))
        assert set(alone[1::2]) <= targets
        # A shard whose build changes takes a new cache name (rust-cache/restore).
        assert entry["cache"].startswith(f"tests-{shard}")
    # Every crate but pietto-native tests in exactly one shard; pietto-native has no
    # test, and the script refuses its test = false library.
    assert sorted(set().union(*selected.values())) == [
        c for c in crates if c != "pietto-native"
    ]
    assert sum(map(len, selected.values())) == len(crates) - 1
    native = tomllib.loads(
        (REPO_ROOT / "rust/crates/pietto-native/Cargo.toml").read_text(encoding="utf-8")
    )
    assert (
        native["lib"]["test"] is False
        and not (REPO_ROOT / "rust/crates/pietto-native/tests").exists()
    )


def _metadata(*packages: tuple[str, list[tuple[str, str, bool]]]) -> dict[str, Any]:
    return {
        "workspace_members": [f"id-{name}" for name, _ in packages],
        "packages": [
            {
                "id": f"id-{name}",
                "name": name,
                "targets": [
                    {"kind": [kind], "name": target, "test": test, "doctest": test}
                    for kind, target, test in targets
                ],
            }
            for name, targets in packages
        ],
    }


def test_rust_test_runner_selects_as_cargo_does_and_refuses_untested_libraries() -> (
    None
):
    metadata = _metadata(
        ("a", [("lib", "a", True), ("test", "integration", True)]),
        ("b", [("lib", "b", True), ("bin", "b", True)]),
        ("native", [("cdylib", "_native", False)]),
    )
    pick = ci_rust_tests.selected
    names = lambda args: [p["name"] for p in pick(metadata, args)]  # noqa: E731
    assert names(["--locked", "-p", "b", "-p", "a"]) == ["a", "b"]
    assert names(["--workspace", "--exclude", "native"]) == ["a", "b"]
    for args in (
        ["--workspace"],  # holds native, whose library says test = false
        ["-p", "a", "--workspace"],
        ["-p", "a", "--exclude", "b"],
        ["-p", "c"],
        ["-p", "a", "--all-features"],
        [],
    ):
        with pytest.raises(SystemExit):
            pick(metadata, args)


def test_rust_test_runner_runs_every_built_test_target_once() -> None:
    def artifact(kind: str, name: str, test: bool = True) -> dict[str, Any]:
        return {
            "reason": "compiler-artifact",
            "profile": {"test": test},
            "target": {"kind": [kind], "name": name},
        }

    artifacts = [
        artifact("lib", "a"),
        artifact("lib", "a", test=False),  # a dependency's build, not a test
        artifact("test", "integration"),
        artifact("test", "slow"),
        artifact("lib", "b"),
        artifact("test", "integration"),  # b's binary of the same name: one --test
        artifact("bin", "tool"),
        artifact("example", "trace", test=False),  # built to compile, never run
        artifact("test", "oracle"),
        {"reason": "build-finished", "success": True},
    ]
    assert ci_rust_tests.runs(artifacts, ["slow"]) == [
        ["--test", "slow"],
        ["--test", "integration", "--test", "oracle"],
        ["--lib", "--bin", "tool"],
        ["--doc"],
    ]
    assert ci_rust_tests.runs(artifacts, ["slow", "integration", "oracle"])[3:] == [
        ["--lib", "--bin", "tool"],
        ["--doc"],
    ]
    with pytest.raises(SystemExit):
        ci_rust_tests.runs(artifacts, ["missing"])


def _realized_job_names(workflow: str, jobs=EXPECTED_JOBS) -> list[str]:
    names = []
    for job in jobs:
        block = _job(workflow, job)
        name = re.search(r"(?m)^    name: (.*)$", block)
        assert name is not None
        realized = [name[1]]
        for key in re.findall(r"\$\{\{ matrix\.([a-z]+) \}\}", name[1]):
            values = re.search(
                rf"(?m)^        {key}:\n((?:          - [\w-]+\n)+)", block
            )
            assert values is not None
            realized = [
                each.replace(f"${{{{ matrix.{key} }}}}", value)
                for each in realized
                for value in re.findall(r"- ([\w-]+)", values[1])
            ]
        names += realized
    return names


@pytest.mark.parametrize(
    "target,old,new",
    (
        ("checks_thirteen", '"3.13.15"', '"3.13"'),  # floats
        ("python_fourteen", '"3.14.10"', '"3.14.11"'),  # drifts (PR #81)
        ("windows_fourteen", '"3.14.10"', '"3.14.11"'),
    ),
)
def test_one_floating_or_differently_patched_setup_site_is_rejected(target, old, new):
    texts = {
        path: path.read_text(encoding="utf-8") for path in (WORKFLOW_PATH, WINDOWS_PATH)
    }
    path = WINDOWS_PATH if target in WINDOWS_JOBS else WORKFLOW_PATH
    block = _job(texts[path], target)
    texts[path] = texts[path].replace(block, block.replace(old, new, 1), 1)
    damaged = _all_setup_pins(texts[WORKFLOW_PATH], texts[WINDOWS_PATH])
    assert [job for job in damaged if damaged[job] != EXPECTED_PINS[job]] == [target]


def test_ci_sets_java_21_and_pins_the_local_uv_version() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    for python, word in PRIMARY:
        # The ANTLR guard of the compiler checks and of the runtime tests needs
        # Java; the package job builds and installs wheels only.
        assert "setup-java" not in _job(workflow, f"package_{word}")
        for owner in ("checks", "runtime"):
            job = _job(workflow, f"{owner}_{word}")
            for fragment in (
                "distribution: temurin",
                'java-version: "21"',
                "overwrite-settings: false",
                "verify-signature: true",
            ):
                assert fragment in job
        for owner in ("checks", "package", "runtime", "python"):
            job = _job(workflow, f"{owner}_{word}")
            for fragment in (
                'version: "0.11.19"',
                "enable-cache: false",
                'echo "UV_PROJECT_ENVIRONMENT=$RUNNER_TEMP/pietto-venv" >> "$GITHUB_ENV"',
                'echo "UV_CACHE_DIR=$RUNNER_TEMP/uv-cache" >> "$GITHUB_ENV"',
                'echo "UV_PYTHON=$pythonLocation/bin/python" >> "$GITHUB_ENV"',
            ):
                assert fragment in job
            assert job.count("UV_PYTHON") == 1
            assert job.count("uv sync --locked") == 1
            assert job.index("uv sync --locked") < job.index("uv run python scripts/")
    windows = WINDOWS_PATH.read_text(encoding="utf-8")
    for forbidden in ("uv sync --python", "--upgrade", "--refresh"):
        assert forbidden not in workflow and forbidden not in windows


def _windows_shards(job: str) -> dict[str, list[str]]:
    arms = re.findall(r"(?ms)^            ([\w-]+)\) set -- (.*?) ;;$", job)
    return {name: files.replace("\\", " ").split() for name, files in arms}


def _expand(pattern: str) -> set[str]:
    brace = re.search(r"\{([^}]*)\}", pattern)
    if brace is not None:
        return set().union(
            *(_expand(pattern.replace(brace[0], o, 1)) for o in brace[1].split(","))
        )
    return {path.relative_to(REPO_ROOT).as_posix() for path in REPO_ROOT.glob(pattern)}


def test_the_sqlite_build_checks_the_archive_before_opening_it(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    def changed(url: str, *, timeout: int) -> io.BytesIO:
        return io.BytesIO(b"changed archive")

    monkeypatch.setattr(ci_sqlite.urllib.request, "urlopen", changed)
    with pytest.raises(ValueError, match="differs from Cargo.lock"):
        ci_sqlite.amalgamation()
    archive = tmp_path / "changed.crate"
    archive.write_bytes(b"changed archive")
    with pytest.raises(ValueError, match="differs from Cargo.lock"):
        ci_sqlite.amalgamation(archive)


def test_the_qualified_sqlite_builds_in_the_release_image_and_is_probed(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """The container is the release's by digest, offline and not root, and later steps
    get the library only after a new process has checked the whole build."""
    calls: list[tuple[str, ...]] = []
    exported = tmp_path / "env"
    exported.write_text("")

    def run(command: list[str], *, check: bool, **_: object) -> None:
        assert check and exported.read_text() == ""
        calls.append(tuple(command))

    monkeypatch.setenv("RUNNER_TEMP", str(tmp_path))
    monkeypatch.setenv("GITHUB_ENV", str(exported))
    monkeypatch.setattr(ci_sqlite, "amalgamation", lambda path: b"")
    monkeypatch.setattr(ci_sqlite.platform, "machine", lambda: "x86_64")
    monkeypatch.setattr(ci_sqlite.sys, "argv", ["ci_sqlite.py", "--qualified"])
    monkeypatch.setattr(ci_sqlite.subprocess, "run", run)
    ci_sqlite.main()
    build, check = calls
    image = build.index(RELEASE_IMAGES["linux-x86_64"])
    assert build[:3] == ("docker", "run", "--rm") and build[image + 1] == "gcc"
    assert "--network=none" in build[:image]
    assert build[build.index("--user") + 1] == f"{os.getuid()}:{os.getgid()}"
    assert check == (sys.executable, "-c", "from ci_sqlite import probe; probe(True)")
    assert exported.read_text().startswith(f"LD_LIBRARY_PATH={tmp_path.resolve()}/")


@pytest.mark.parametrize(
    ("release", "part"),
    [
        ("3.53.1", {}),
        ("3.53.2", {"source_id": "other"}),
        ("3.53.2", {"compile_options": ()}),
    ],
)
def test_the_sqlite_probe_refuses_another_build(
    monkeypatch: pytest.MonkeyPatch, release: str, part: dict[str, Any]
) -> None:
    import _pietto_sql_sqlite as files

    engine = SimpleNamespace(
        execute=lambda sql: SimpleNamespace(fetchone=lambda: (release, 2.0)),
        close=lambda: None,
    )
    build = replace(files.QUALIFIED_SQLITE_BUILD, **part)
    monkeypatch.setattr("sqlite3.connect", lambda name: engine)
    monkeypatch.setattr(files, "observe", lambda db: build)
    with pytest.raises(SystemExit, match="unexpected|SQLITE_BUILD"):
        ci_sqlite.probe(True)


def test_windows_jobs_run_the_platform_neutral_areas_outside_coverage() -> None:
    workflow = WINDOWS_PATH.read_text(encoding="utf-8")
    areas = _expand("tests/test_{parser,semantic,ir,plan,sql,project,cli,results}_*.py")
    # The SQLite file route asserts its own refusal there (PL.59).
    areas.add("tests/test_execution_api_sqlite_file.py")
    for python, word in PRIMARY:
        job = _job(workflow, f"windows_{word}")
        assert f"name: Windows {python} / ${{{{ matrix.shard }}}}" in job
        assert "    defaults:\n      run:\n        shell: bash\n" in job
        assert "fail-fast: false" in job
        for fragment in (
            'version: "0.11.19"',
            "enable-cache: false",
            'echo "UV_PROJECT_ENVIRONMENT=$RUNNER_TEMP/pietto-venv" >> "$GITHUB_ENV"',
            'echo "UV_CACHE_DIR=$RUNNER_TEMP/uv-cache" >> "$GITHUB_ENV"',
            'echo "UV_PYTHON=$pythonLocation/python.exe" >> "$GITHUB_ENV"',
            "uv sync --locked",
            "          SHARD: ${{ matrix.shard }}\n",
            # An unknown shard fails rather than run pytest's default selection.
            "            *) exit 1 ;;\n",
            # All three shards keep four workers and xdist work stealing.
            "uv run pytest -n 4 --dist=worksteal ",
            # The installed wheel smoke without extras backs the Windows claim;
            # one shard of each Python runs it.
            "        if: matrix.shard == 'sql-g-and-semantic'\n"
            "        run: uv run python scripts/package_smoke.py "
            '--native-wheel "$RUNNER_TEMP"/wheel/*.whl\n',
        ):
            assert job.count(fragment) == 1
        assert job.index("uv sync --locked") < job.index("uv run pytest")
        assert "--extra-env" not in job
        # Each installs the run's Windows wheel, the one artifact it reads.
        assert job.count("\n    needs: windows_wheel\n") == 1
        assert job.count("-artifact@") == 1
        assert (
            job.count(
                "name: native-wheel-${{ github.run_id }}-${{ github.run_attempt }}-windows-x86_64\n"
            )
            == 1
        )
        # POSIX-only tests skip themselves; the job joins no coverage reconcile.
        assert "scripts/ci_validation.py" not in job
        shards = _windows_shards(job)
        assert tuple(shards) == WINDOWS_SHARDS
        assert re.findall(r"(?m)^          - ([\w-]+)$", job) == list(shards)
        # Every file of the areas runs in exactly one shard of each Python.
        files = [_expand(p) for patterns in shards.values() for p in patterns]
        assert all(files) and sum(map(len, files)) == len(set().union(*files))
        assert set().union(*files) == areas
        # So does any future SQL file, whatever its name.
        sql = [p for patterns in shards.values() for p in patterns if "_sql_" in p]
        for first in "abcdefghijklmnopqrstuvwxyz0123456789_":
            name = f"tests/test_sql_{first}x.py"
            assert sum(fnmatch.fnmatchcase(name, p) for p in sql) == 1
    # Goldens and fixtures are compared as bytes, so a Windows checkout keeps LF.
    attributes = (REPO_ROOT / ".gitattributes").read_text(encoding="utf-8")
    assert attributes.startswith("* text=auto eol=lf\n")


def test_daily_jobs_run_each_day_and_on_dispatch_but_on_no_push() -> None:
    windows = WINDOWS_PATH.read_text(encoding="utf-8")
    # Topology 5 (PL.140): each day on main's head and, dispatched, on a release
    # commit, with the read-only token of natural CI.
    assert re.search(
        r'(?m)^on:\n  schedule:\n    - cron: "\d+ \d+ \* \* \*"\n  workflow_dispatch:\n\n'
        r"permissions:\n  contents: read\n\njobs:\n",
        windows,
    )
    assert (
        tuple(re.findall(r"(?m)^  ([a-z_]+):$", windows.split("jobs:\n", 1)[1]))
        == DAILY_JOBS
    )
    for job in WINDOWS_JOBS:
        assert _job(windows, job).count("runs-on: windows-latest") == 1
    assert _job(windows, "windows_wheel").count("runs-on: windows-2025") == 1
    # From topology 8 (PL.160, the owner's M1) macOS's native jobs run here, not
    # on each push: each is ci.yml's job but for its matrix, which here holds macOS
    # alone, and the two workflows' platforms are the release's four.
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    platforms = "|".join(map(re.escape, RELEASE_RUNNERS))

    def unmatrixed(block: str) -> tuple[str, set[str]]:
        found = set(re.findall(rf"(?m)^          - ({platforms})$", block))
        entry = rf"(?m)^          - (?:platform: )?(?:{platforms})\n(?:            os: \S+\n)?"
        return re.sub(entry, "", block), found

    daily, on_push = set(), set()
    for job in DAILY_NATIVE:
        (ours, here), (theirs, there) = (
            unmatrixed(_job(text, job)) for text in (windows, workflow)
        )
        assert ours == theirs.replace(f"steps: &{job}_steps", "steps:")
        daily |= here
        on_push |= there
    assert daily == {"macos-arm64"} and not daily & on_push
    assert daily | on_push == set(RELEASE_RUNNERS)
    assert windows.count("runs-on:") == len(DAILY_JOBS)
    assert windows.count("persist-credentials: false") == len(DAILY_JOBS)
    lowered = windows.lower()
    assert not [f for f in FORBIDDEN if f != "workflow_dispatch:" and f in lowered]
    realized = _realized_job_names(windows, DAILY_JOBS)
    assert realized == [
        "Windows / wheel",
        *(f"Windows {p} / {s}" for p, _ in PRIMARY for s in WINDOWS_SHARDS),
        "Native / wheel linux-x86_64",
        "Native / A/B linux-x86_64",
        "Native / wheel macos-arm64",
        "Native / A/B macos-arm64",
        *(
            f"Native / tests macos-arm64 {s}"
            for s in ("exec", "execution", "jobs", "rest")
        ),
    ]
    # The release script requires each of them green on the release commit.
    assert len(realized) == publish_release.WINDOWS_JOBS
    assert (
        publish_release.WINDOWS_WORKFLOW
        == WINDOWS_PATH.relative_to(REPO_ROOT).as_posix()
    )
    assert not [n for n in _realized_job_names(workflow) if n.startswith("Windows")]
    # Topology 7 retired the native 3.13 context (SW-05): every Python job is native.
    assert "3.13-native" not in workflow and "3.13-native" not in windows
    # The Windows wheel goes up after its smoke, as does the Linux wheel, whose A/B job
    # sends its outcomes up last.
    wheel = _job(windows, "windows_wheel").split("\n      - name: ")
    assert wheel[-3].startswith("Smoke the native wheel in a clean environment\n")
    assert wheel[-2].startswith("Upload the native wheel for the Windows jobs\n")
    assert wheel[-1].startswith("Save the build cache\n")
    push = _job(workflow, "native_wheel_linux").split("\n      - name: ")
    assert push[-3].startswith("Smoke the native wheel in a clean environment\n")
    assert push[-2].startswith("Upload the native wheel for the A/B and Python jobs\n")
    assert push[-1].startswith("Save the build cache\n")
    ab = _job(workflow, "native_ab_linux").split("\n      - name: ")
    assert ab[-2].startswith(
        "Compare the native wheel with the stored 0.2.3 outcomes on the conformance subset\n"
    )
    assert ab[-1].startswith(
        "Upload the outcomes for the other platforms' comparison\n"
    )


def test_release_wheels_run_each_day_and_on_dispatch_but_on_no_push() -> None:
    release = RELEASE_PATH.read_text(encoding="utf-8")
    assert re.search(
        r'(?m)^on:\n  schedule:\n    - cron: "\d+ \d+ \* \* \*"\n  workflow_dispatch:\n\n'
        r"permissions:\n  contents: read\n\njobs:\n",
        release,
    )
    jobs = re.findall(r"(?m)^  ([a-z_]+):$", release.split("jobs:\n", 1)[1])
    assert jobs == ["wheel", "compare", "installs"]
    wheel, compare, installs = (_job(release, job) for job in jobs)
    platforms = re.findall(r"(?m)^          - platform: ([\w-]+)$", wheel)
    assert platforms == re.findall(r"(?m)^          - platform: ([\w-]+)$", installs)
    assert platforms == list(RELEASE_RUNNERS)
    for block in (wheel, installs):
        assert re.findall(r"(?m)^            os: (\S+)$", block) == list(
            RELEASE_RUNNERS.values()
        )
        assert block.count("runs-on: ${{ matrix.os }}") == 1
    assert re.findall(r"(?m)^            image: (\S+)$", wheel) == list(
        RELEASE_IMAGES.values()
    )
    assert "\n        replica:\n          - a\n          - b\n" in wheel
    assert "\n    needs: wheel\n" in compare and "\n    needs: compare\n" in installs
    # The release script requires each job green on the release commit.
    assert (
        2 * len(RELEASE_RUNNERS) + 1 + len(RELEASE_RUNNERS)
        == publish_release.RELEASE_JOBS
    )
    assert (
        publish_release.RELEASE_WORKFLOW
        == RELEASE_PATH.relative_to(REPO_ROOT).as_posix()
    )
    # Pinned actions and nothing cached: generated artifacts are trust boundaries.
    uses = re.findall(r"(?m)^        uses: (\S+)@([0-9a-f]{40}) # (v[0-9.]+)$", release)
    assert len(uses) == release.count("uses:")
    assert all(ACTIONS[action] == (sha, version) for action, sha, version in uses)
    assert "actions/cache" not in release and "enable-cache: false" in release
    assert release.count("persist-credentials: false") == release.count(
        "actions/checkout@"
    )
    # Only the two interpreters a runner image may lack may fail to set up.
    assert release.count("continue-on-error: true") == 2
    for step in ("py314t", "py315"):
        assert f"id: {step}\n        continue-on-error: true\n" in installs
    lowered = release.lower().replace("macosx_deployment_target", "")
    assert not [
        f
        for f in FORBIDDEN
        if f not in ("workflow_dispatch:", "continue-on-error") and f in lowered
    ]
    assert "github-token:" not in release and "run-id:" not in release


def test_every_python_job_installs_the_run_wheel_never_the_project() -> None:
    """SW-05 (a): maturin, the build back end, would compile rust/ in each job; the
    jobs install the wheel that one job of the run built, after the locked
    environment without the project, and never sync again."""
    texts = {
        path: path.read_text(encoding="utf-8") for path in (WORKFLOW_PATH, WINDOWS_PATH)
    }
    installing = {
        WORKFLOW_PATH: [j for j in EXPECTED_JOBS if j not in NATIVE_JOBS],
        WINDOWS_PATH: list(WINDOWS_JOBS),
    }
    for path, jobs in installing.items():
        platform = "windows-x86_64" if path == WINDOWS_PATH else "linux-x86_64"
        for job in jobs:
            block = _job(texts[path], job)
            download = block.index(
                "        uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8.0.2\n"
                "        with:\n"
                f"          name: native-wheel-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}-{platform}\n"
                "          path: ${{ runner.temp }}/wheel\n"
                "          digest-mismatch: error\n"
            )
            sync = block.index("uv sync --locked --no-install-project")
            install = block.index(
                'uv pip install --python "$UV_PROJECT_ENVIRONMENT" --no-deps "$RUNNER_TEMP"/wheel/*.whl\n'
            )
            frozen = block.index('echo "UV_NO_SYNC=1" >> "$GITHUB_ENV"\n')
            assert download < sync < install < frozen < block.index("uv run ")
            assert block.count("uv sync --locked") == 1
    # The parser oracle installs no wheel and no project: its Python steps run tools.
    checks = _job(texts[WORKFLOW_PATH], "native_oracle")
    assert "-artifact@" not in checks
    assert checks.count("uv sync --locked --no-install-project\n") == 1
    # One job of each workflow uploads the wheel that its other jobs download.
    for path, job in (
        (WORKFLOW_PATH, "native_wheel_linux"),
        (WINDOWS_PATH, "windows_wheel"),
    ):
        uploads = re.findall(
            r"(?m)^          name: (native-wheel-.*)$", _job(texts[path], job)
        )
        assert len(uploads) == 1
        # The A/B job downloads the Linux wheel too.
        assert texts[path].count("name: " + uploads[0] + "\n") == 1 + len(
            installing[path]
        ) + (path == WORKFLOW_PATH)
    for text in texts.values():
        assert text.count("maturin build") == text.count(
            "-r ci/maturin-requirements.txt"
        )
        assert "--no-install-project" in text and "uv build" not in text


def test_the_build_back_end_is_the_maturin_installed_by_hash() -> None:
    text = (REPO_ROOT / "ci/maturin-requirements.txt").read_text(encoding="utf-8")
    project = tomllib.loads((REPO_ROOT / "pyproject.toml").read_text(encoding="utf-8"))
    pins = re.findall(r"(?m)^maturin==\S+", text)
    assert pins and project["build-system"]["requires"] == pins


@pytest.mark.skipif(sys.platform != "linux", reason="Ubuntu package jobs")
def test_pillow_build_uses_ready_headers_or_stops_before_a_failed_install(
    tmp_path: Path,
) -> None:
    # Keep the probe and package manager local, even on a minimal runner.
    tools = tmp_path / "bin"
    tools.mkdir()
    for name, body in {
        "cc": 'if [[ $1 == -print-multiarch ]]; then echo test; else exit "$PROBE"; fi',
        "dpkg-query": "echo 1",
        "apt-get": "exit 73",
    }.items():
        tool = tools / name
        tool.write_text(f"#!/bin/bash\n{body}\n", encoding="utf-8")
        tool.chmod(0o755)
    wrapper = REPO_ROOT / "ci/with-pillow-headers.sh"
    env = dict(os.environ, PATH=f"{tools}:{os.environ['PATH']}", TMPDIR=str(tmp_path))
    for probe, expected in [("0", 42), ("1", 73)]:
        result = subprocess.run(
            ["bash", str(wrapper), "bash", "-c", "exit 42"],
            env=dict(env, PROBE=probe),
            check=False,
        )
        assert result.returncode == expected
        assert list(tmp_path.iterdir()) == [tools]


def test_ci_invokes_only_the_accepted_release_readiness_commands() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    assert workflow.count(" --common") == 1
    for python, word in PRIMARY:
        checks = _job(workflow, f"checks_{word}")
        package = _job(workflow, f"package_{word}")
        assert f"scripts/ci_validation.py gates --python {python}" in checks
        assert (" --common" in checks) == (python == "3.13")
        for command in AUXILIARY:
            owner = package if "package_smoke" in command else checks
            assert (checks + package).count(command) == owner.count(command) == 1
        assert f"scripts/ci_validation.py collect --python {python}" in checks
        assert "scripts/ci_validation.py run" not in checks + package
        runtime = _job(workflow, f"runtime_{word}")
        assert (
            f"scripts/ci_validation.py run --python {python} --partition ${{{{ matrix.partition }}}}"
            in runtime
        )
        assert all(command not in runtime for command in AUXILIARY)
    assert "scripts/validate.py" not in workflow
    for forbidden in (
        "emit_" + "postgres_sql",
        "emit_" + "mysql_sql",
        "build_" + "ir",
        "pa" + "rse_" + "file",
        "pietto emit-" + "sql",
    ):
        assert forbidden not in workflow


@pytest.mark.parametrize(
    "path",
    (WORKFLOW_PATH, WINDOWS_PATH, MAC_FETCH, *CACHE_ACTIONS.values()),
    ids=("ci", "windows", "macos-fetch", *CACHE_ACTIONS),
)
def test_every_action_is_pinned_to_a_reviewed_full_sha(path: Path) -> None:
    workflow = path.read_text(encoding="utf-8")
    uses = re.findall(
        r"(?m)^ +uses: ([a-zA-Z0-9_.-]+/[a-zA-Z0-9_.-]+)(?:/[a-z]+)?"
        r"@([0-9a-f]{40}) # (v[0-9.]+)$",
        workflow,
    )
    # The build cache is the repository's own two actions, on actions/cache's
    # restore and save; no other step uses actions/cache.
    local = re.findall(r"(?m)^ +uses: \./\.github/actions/rust-cache/[a-z]+$", workflow)
    assert len(uses) + len(local) == workflow.count("uses:")
    used = {repository for repository, _, _ in uses}
    # The Windows jobs need no Java.
    java = {"actions/setup-java"} if path == WINDOWS_PATH else set()
    if path == MAC_FETCH:
        assert used == {"actions/checkout"} and not local
    elif path in CACHE_ACTIONS.values():
        assert used == {"actions/cache"} and not local
    else:
        assert used == set(ACTIONS) - java - {"actions/cache"}
    for repository, sha, version in uses:
        assert (sha, version) == ACTIONS[repository]
    assert not re.search(
        r"(?m)^\s*uses:\s+\S+@(v[0-9]+|main|master|HEAD|latest)\s*$", workflow
    )


FORBIDDEN = (
    "contents: write",
    "write-all",
    "pull-requests:",
    "id-token:",
    "secrets.",
    "pass" + "word",
    "pyp" + "i",
    "tw" + "ine",
    "pub" + "lish",
    "dep" + "loy",
    "pull_request_target",
    "workflow_run:",
    "workflow_dispatch:",
    "continue-on-error",
    "cancel-in-progress",
    "|| true",
    "set +e",
)


def test_ci_has_no_write_credentials_and_only_scoped_evidence_artifacts() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    fetch = MAC_FETCH.read_text(encoding="utf-8")
    assert "contents: read" in fetch and "persist-credentials: false" in fetch
    lowered = (workflow + fetch).lower()
    for forbidden in FORBIDDEN:
        assert forbidden not in lowered
    for job in EXPECTED_JOBS:
        recipe = _job(workflow, STEP_ALIASES.get(job, job))
        assert recipe.count("persist-credentials: false") == 1
    for python, word in PRIMARY:
        for owner, part in (
            ("checks", "collection"),
            ("runtime", "${{ matrix.partition }}"),
        ):
            job = _job(workflow, f"{owner}_{word}")
            name = f"ci-coverage-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}-{python}-{part}.json"
            assert f"name: {name}" in job
            assert f"path: ${{{{ runner.temp }}}}/coverage-reports/{name}" in job
            for fragment in (
                "archive: false",
                "if-no-files-found: error",
                "overwrite: false",
                "include-hidden-files: false",
                "retention-days: 1",
                "ARTIFACT_ID: ${{ steps.coverage.outputs.artifact-id }}",
                "ARTIFACT_DIGEST: ${{ steps.coverage.outputs.artifact-digest }}",
                '--artifact-id "$ARTIFACT_ID" --artifact-digest "$ARTIFACT_DIGEST"',
            ):
                assert fragment in job
        summary = _job(workflow, f"python_{word}")
        # Its 14 reports and the run's wheel.
        assert summary.count("digest-mismatch: error") == 15
        assert summary.count("skip-decompress: true") == 14
        for part in (
            "collection",
            "shared-acquisition",
            "general-runtime-1",
            "general-runtime-2",
            "general-runtime-3",
            "general-runtime-4",
            "general-runtime-5",
        ):
            assert (
                f"name: ci-coverage-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}-{python}-{part}.json"
                in summary
            )
    windows = WINDOWS_PATH.read_text(encoding="utf-8")
    for forbidden in ("github-token:", "run-id:", "repository:", "pattern:"):
        assert forbidden not in workflow and forbidden not in windows
    target = _job(workflow, "target_conformance")
    aggregate = _job(workflow, "target_conformance_aggregate")
    for fragment in (
        "archive: false",
        "if-no-files-found: error",
        "overwrite: false",
        "include-hidden-files: false",
        "retention-days: 1",
    ):
        assert fragment in target
    assert aggregate.count("digest-mismatch: error") == 3
    assert aggregate.count("skip-decompress: true") == 2


@pytest.mark.parametrize(
    "path",
    (WORKFLOW_PATH, WINDOWS_PATH, RELEASE_PATH),
    ids=("ci", "windows", "release"),
)
def test_ci_does_not_rewrite_repository_outputs(path: Path) -> None:
    workflow = path.read_text(encoding="utf-8")
    for forbidden in (
        "ruff format .",
        "make generate-" + "par" + "ser",
        "-o tools/parser_oracle",
        "git commit",
        "git push",
        "run: uv build",
    ):
        assert forbidden not in workflow


def test_no_run_script_puts_an_expression_right_after_a_bare_variable() -> None:
    # Actions substitutes ${{ }} before the shell runs, so `$name${{ x }}` reads as one
    # unset variable `$name<value>` (it once emptied every cache key): write `${name}`.
    paths = [
        *(REPO_ROOT / ".github/workflows").glob("*.yml"),
        *(REPO_ROOT / ".github/actions").glob("**/*.yml"),
    ]
    assert {WORKFLOW_PATH, WINDOWS_PATH, RELEASE_PATH, *CACHE_ACTIONS.values()} <= {
        *paths
    }
    for path in paths:
        text = path.read_text(encoding="utf-8")
        assert not re.search(r"\$[A-Za-z_][A-Za-z_0-9]*\$\{\{", text), path


@pytest.mark.parametrize(
    "path",
    (WORKFLOW_PATH, WINDOWS_PATH, RELEASE_PATH),
    ids=("ci", "windows", "release"),
)
def test_ci_python_entrypoints_are_current_files(path: Path) -> None:
    workflow = path.read_text(encoding="utf-8")
    entrypoints = {
        Path(path)
        for path in re.findall(
            r"(?:scripts|tests|tools|ci)/[A-Za-z0-9_./-]+\.(?:py|sh|txt)", workflow
        )
    }
    assert entrypoints
    assert all((REPO_ROOT / entrypoint).is_file() for entrypoint in entrypoints)


def test_existing_release_readiness_scripts_remain_independent() -> None:
    scripts = {
        name: (REPO_ROOT / "scripts" / name).read_text(encoding="utf-8")
        for name in ("validate.py", "check_generated.py", "check_goldens.py")
    }
    for name in ("check_generated", "check_goldens", "package_smoke"):
        assert name not in scripts["validate.py"]
    assert "check_goldens" not in scripts["check_generated.py"]
    assert "package_smoke" not in scripts["check_generated.py"]
    assert "check_generated" not in scripts["check_goldens.py"]
    assert "package_smoke" not in scripts["check_goldens.py"]
    assert "scripts/validate.py" not in scripts["check_generated.py"]
    assert "scripts/validate.py" not in scripts["check_goldens.py"]


def test_two_target_cells_and_strict_always_aggregate_are_explicit() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    for python, word in PRIMARY:
        summary = _job(workflow, f"python_{word}")
        assert f"name: Python {python}" in summary
        assert f"needs: [checks_{word}, package_{word}, runtime_{word}]" in summary
        assert "if: always()" in summary
        assert (
            f"CHECKS_STATUS: ${{{{ needs.checks_{word}.result == 'success' && needs.package_{word}.result == 'success' && 'success' || 'failure' }}}}"
            in summary
        )
        assert f"RUNTIME_STATUS: ${{{{ needs.runtime_{word}.result }}}}" in summary
        assert (
            '--checks-status "$CHECKS_STATUS" --runtime-status "$RUNTIME_STATUS"'
            in summary
        )
        assert f"scripts/ci_validation.py verify --python {python}" in summary
    target = _job(workflow, "target_conformance")
    aggregate = _job(workflow, "target_conformance_aggregate")
    assert (
        "      matrix:\n        target:\n          - postgres\n          - mysql\n"
        in target
    )
    assert "fail-fast: false" in target
    assert "exclude:" not in target and "include:" not in target
    assert "needs: [python_thirteen, python_fourteen, target_conformance]" in aggregate
    assert "if: always()" in aggregate
    assert (
        "COMPILER_STATUS: ${{ needs.python_thirteen.result == 'success' && needs.python_fourteen.result == 'success' && 'success' || 'failure' }}"
        in aggregate
    )
    assert "TARGET_STATUS: ${{ needs.target_conformance.result }}" in aggregate
    assert (
        '--compiler-status "$COMPILER_STATUS" --target-status "$TARGET_STATUS"'
        in aggregate
    )
    assert "_pietto_target_conformance.py run" in target
    for section in (target, aggregate):
        assert "_pietto_target_conformance.py verify-receipts" in section
        assert '--expected-commit "$GITHUB_SHA" --run-id "$GITHUB_RUN_ID"' in section
        assert '--run-attempt "$GITHUB_RUN_ATTEMPT"' in section
        assert "--pins tests/phase66_target_pins.json" in section
    assert "ARTIFACT_DIGEST: ${{ steps.receipt.outputs.artifact-digest }}" in target
    assert "ARTIFACT_ID: ${{ steps.receipt.outputs.artifact-id }}" in target
    assert '--artifact-digest "$ARTIFACT_DIGEST" --artifact-id "$ARTIFACT_ID"' in target


ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "pietto_ci_validation", ROOT / "scripts/ci_validation.py"
)
assert SPEC is not None and SPEC.loader is not None
ci = cast(Any, importlib.util.module_from_spec(SPEC))
SPEC.loader.exec_module(ci)
CONTEXT = {
    "checkout": "1" * 40,
    "run_id": "37",
    "run_attempt": 1,
    "python": "3.13",
    "python_version": "3.13.13",
}
FUTURE = "tests/test_new_ordinary.py::test_future"
# The shared-acquisition shard takes only declared nodes.
SHARED = (
    "tests/test_harness_conformance.py::test_existing",
    "tests/test_harness_conformance.py::test_other",
)
MARKS = {n: [(("shared-acquisition",), {"family": "conformance"})] for n in SHARED}


def _universe():
    # This is the full collected input, constructed before asking the classifier.
    return sorted(
        [
            *SHARED,
            FUTURE,
            FUTURE + "_other",
            FUTURE + "_third",
            FUTURE + "_fourth",
            FUTURE + "_fifth",
            FUTURE + "_sixth",
        ]
    )


def _reports():
    universe = _universe()
    descriptors = ci.workloads.resolve(ci.POLICY, universe, MARKS)
    base = {
        "format": ci.FORMAT,
        "context": dict(CONTEXT),
        "exit_code": 0,
        "collection": ci.collection_identity(universe, descriptors),
        "policy": ci.POLICY_ID,
        "inputs": ci.INPUT_ID,
        "domain": [[3, 13]],
        "elapsed_seconds": 1.0,
    }
    descriptors = ci.workloads.resolve(ci.POLICY, universe, MARKS)
    by_node = dict(zip(universe, descriptors, strict=True))
    collection = {
        **base,
        "kind": "collection",
        "nodes": universe,
        "requirements": {
            "table": ci.workloads.table(ci.POLICY),
            "indices": descriptors,
        },
    }
    partitions = []
    for part, nodes in ci.partition_nodes(universe, descriptors).items():
        partitions.append(
            {
                **deepcopy(base),
                "kind": "partition",
                "partition": part,
                "nodes": nodes,
                "requirements": {
                    "table": ci.workloads.table(ci.POLICY),
                    "indices": [by_node[n] for n in nodes],
                },
                "outcomes": [
                    [i, "passed", "passed", "passed"] for i in range(len(nodes))
                ],
                "workers": 4,
                "properties": [],
                "skips": [],
            }
        )
    return collection, partitions


def _verify(collection, partitions, checks="success", runtime="success"):
    return ci.reconcile(collection, partitions, CONTEXT, checks, runtime)


def test_unknown_ordinary_nodes_keep_complete_coverage():
    collection, reports = _reports()
    result = _verify(collection, reports)
    shared, *general = reports
    # Sorted general-runtime nodes are dealt to the five shards in turn.
    assert [report["nodes"] for report in general] == [
        [FUTURE, FUTURE + "_third"],
        [FUTURE + "_fifth"],
        [FUTURE + "_fourth"],
        [FUTURE + "_other"],
        [FUTURE + "_sixth"],
    ]
    assert shared["nodes"] == list(SHARED)
    selections = [set(report["nodes"]) for report in reports]
    assert sum(map(len, selections)) == len(set.union(*selections))
    assert set.union(*selections) == set(collection["nodes"])
    assert (
        result["collected"]
        == result["selected"]
        == result["executed_terminal"]
        == len(collection["nodes"])
    )
    assert result["passed"] == len(collection["nodes"]) and result["skipped"] == 0


@pytest.mark.parametrize("damage", ("missing", "duplicate", "foreign", "empty"))
def test_selector_drift_never_becomes_an_empty_or_partial_success(damage):
    collection, reports = _reports()
    if damage == "missing":
        reports[1]["nodes"].pop()
        reports[1]["outcomes"].pop()
    elif damage == "duplicate":
        reports[1]["nodes"].append(reports[0]["nodes"][0])
    elif damage == "foreign":
        reports[1]["nodes"][0] = "foreign::test_foreign"
    else:
        reports[1]["nodes"] = []
        reports[1]["outcomes"] = []
    with pytest.raises(ValueError):
        _verify(collection, reports)


def test_independent_universe_catches_a_classifier_that_omits_a_node(monkeypatch):
    original = ci.partition_nodes

    def incomplete(nodes, indices=None):
        partitions = original(nodes, indices)
        partitions["general-runtime-1"].remove(FUTURE)
        return partitions

    monkeypatch.setattr(ci, "partition_nodes", incomplete)
    collection, reports = _reports()
    with pytest.raises(ValueError, match="union"):
        _verify(collection, reports)


@pytest.mark.parametrize(
    "field,value",
    (
        ("python", "3.12"),
        ("python_version", "3.13.12"),
        ("checkout", "2" * 40),
        ("run_id", "38"),
        ("run_attempt", 2),
        ("run_attempt", True),
    ),
)
def test_foreign_runtime_checkout_run_and_attempt_are_rejected(field, value):
    collection, reports = _reports()
    reports[0]["context"][field] = value
    with pytest.raises(ValueError):
        _verify(collection, reports)


def test_collection_patch_must_equal_the_consumer_patch():
    # PR #81 run 37468124114: the 3.12 collection recorded 3.12.14 while its
    # aggregate consumer ran 3.12.15; only identical full contexts reconcile.
    collection, reports = _reports()
    producer = {**CONTEXT, "python": "3.14", "python_version": "3.14.10"}
    for report in (collection, *reports):
        report["context"] = dict(producer)
        report["domain"] = [[3, 13], [3, 14]]
    result = ci.reconcile(collection, reports, producer, "success", "success")
    assert result["passed"] == len(collection["nodes"])
    consumer = {**producer, "python_version": "3.14.11"}
    with pytest.raises(ValueError, match="wrong report identity or fields"):
        ci.reconcile(collection, reports, consumer, "success", "success")


@pytest.mark.parametrize(
    "damage",
    (
        "missing_shard",
        "duplicate_shard",
        "wrong_collection",
        "wrong_digest",
        "wrong_owner",
        "foreign_owner",
        "foreign_field",
        "pytest_failed",
    ),
)
def test_reports_cannot_substitute_other_parts_or_hide_pytest_failure(damage):
    collection, reports = _reports()
    if damage == "missing_shard":
        reports.pop()
    elif damage == "duplicate_shard":
        reports[1] = deepcopy(reports[0])
    elif damage == "wrong_collection":
        reports[0]["collection"]["count"] += 1
    elif damage == "wrong_digest":
        reports[0]["collection"]["sha256"] = "0" * 64
    elif damage == "wrong_owner":
        reports[0]["partition"] = "general-runtime-1"
    elif damage == "foreign_owner":
        reports[1]["partition"] = "foreign"
    elif damage == "foreign_field":
        reports[0]["claimed_pass"] = True
    else:
        reports[0]["exit_code"] = 1
    with pytest.raises(ValueError):
        _verify(collection, reports)


@pytest.mark.parametrize(
    "row",
    (
        [0, "failed", None, "passed"],
        [0, "passed", "failed", "passed"],
        [0, "passed", "passed", "failed"],
        [0, "passed", None, "passed"],
        [0, "passed", "passed", None],
        [True, "passed", "passed", "passed"],
        [99, "passed", "passed", "passed"],
    ),
)
def test_setup_call_teardown_and_terminal_identity_must_all_be_complete(row):
    collection, reports = _reports()
    reports[0]["outcomes"][0] = row
    with pytest.raises(ValueError):
        _verify(collection, reports)


def test_missing_and_duplicate_terminal_ids_are_rejected():
    for duplicate in (False, True):
        collection, reports = _reports()
        if duplicate:
            reports[0]["outcomes"][1] = list(reports[0]["outcomes"][0])
        else:
            reports[0]["outcomes"].pop()
        with pytest.raises(ValueError):
            _verify(collection, reports)


def test_existing_test_skips_remain_observed_terminal_results():
    collection, reports = _reports()
    reports[0]["outcomes"][0] = [0, "skipped", None, "passed"]
    reports[0]["outcomes"][1] = [1, "passed", "skipped", "passed"]
    reports[0]["skips"] = [
        [0, "existing historical object absent"],
        [1, "existing historical object absent"],
    ]
    result = _verify(collection, reports)
    assert result["skipped"] == 2 and result["passed"] == len(collection["nodes"]) - 2


@pytest.mark.parametrize(
    "status", ("failure", "skipped", "cancelled", "timed_out", "", "unknown")
)
@pytest.mark.parametrize("owner", ("checks", "runtime"))
def test_green_reports_cannot_mask_non_successful_dependency_jobs(status, owner):
    collection, reports = _reports()
    with pytest.raises(ValueError, match="jobs"):
        _verify(collection, reports, **{owner: status})


def test_raw_reports_are_bounded_data_and_duplicate_keys_are_rejected(tmp_path):
    path = tmp_path / "report.json"
    path.write_text('{"format":1,"format":2}')
    with pytest.raises(ValueError, match="duplicate"):
        ci.read_report(path)
    path.write_bytes(b" " * (ci.MAX_REPORT_BYTES + 1))
    with pytest.raises(ValueError, match="8 MiB"):
        ci.read_report(path)
    path.unlink()
    collection, _ = _reports()
    ci.write_report(path, collection)
    assert ci.read_report(path) == collection
    with pytest.raises(FileExistsError):
        ci.write_report(path, collection)
    link = tmp_path / "link.json"
    link.symlink_to(path)
    with pytest.raises(ValueError, match="regular"):
        ci.read_report(link)


def test_default_local_gates_and_existing_worker_policy_remain_complete(monkeypatch):
    v = ci.validate
    assert tuple(name for name, _ in v.GATES) == (
        "lockfile",
        "format",
        "lint",
        "production typing",
        "test typing",
        "tests",
    )
    assert v.PYTEST_MAX_RESOURCE_WORKERS == 20
    parser = v._build_parser()
    monkeypatch.setattr(
        v, "_resource_worker_count", lambda maximum=None: min(maximum or 4, 4)
    )
    assert ci.runtime_command() == (
        sys.executable,
        "-m",
        "pytest",
        "-n",
        "4",
        "--dist=loadfile",
    )
    assert ci.runtime_command(2) == (
        sys.executable,
        "-m",
        "pytest",
        "-n",
        "2",
        "--dist=loadfile",
    )
    for part in ("general-runtime-1", "general-runtime-2"):
        assert ci.runtime_command(4, part)[-1] == "--dist=loadfile"
    assert tuple(
        name for name, _ in v._resolved_gates(parser.parse_args(()), parser)
    ) == tuple(name for name, _ in v.GATES)
    monkeypatch.setattr(v, "_resource_worker_count", lambda maximum=None: 1)
    for part in ci.PARTITIONS:
        assert ci.runtime_command(partition=part) == (sys.executable, "-m", "pytest")
    assert v.REPO_ROOT == ROOT


def test_raw_artifact_names_bind_current_run_attempt_runtime_and_partition():
    assert (
        ci.report_name(CONTEXT, "shared-acquisition")
        == "ci-coverage-37-1-3.13-shared-acquisition.json"
    )
    assert (
        len({ci.report_name(CONTEXT, part) for part in ("collection", *ci.PARTITIONS)})
        == 7
    )
    with pytest.raises(ValueError):
        ci.report_name(CONTEXT, "missing")


def test_ci_plugin_exports_only_known_or_optional_pytest_hooks():
    manager = pytest.PytestPluginManager()
    manager.register(ci)
    manager.check_pending()


def test_runtime_launch_prepares_fresh_invocation_parent(tmp_path, monkeypatch):
    commands = []

    def gate(name, command, guard):
        commands.append(command)
        base = Path(command[command.index("--basetemp") + 1])
        assert base.parent.is_dir() and not base.exists()
        assert "--durations=30" in command and "--durations-min=1" in command
        return 0

    monkeypatch.setattr(ci, "run_gate", gate)
    report = tmp_path / "reports" / "partition.json"
    nodes = tmp_path / "external-nodes.json"
    nodes.write_text(
        '["tests/test_ci_workflow.py::test_runtime_launch_prepares_fresh_invocation_parent"]'
    )
    arguments = [
        "run",
        "--python",
        f"{sys.version_info.major}.{sys.version_info.minor}",
        "--run-id",
        "unit",
        "--run-attempt",
        "1",
        "--partition",
        "shared-acquisition",
        "--report",
        str(report),
        "--nodes-file",
        str(nodes),
    ]
    assert ci.main(arguments) == 0 and len(commands) == 1
    command = commands[0]
    assert command[command.index("--ci-nodes-file") + 1] == str(nodes.resolve())
    config = pytest.Config.fromdictargs({}, list(command[3:]))
    try:
        assert config.rootpath == ci.ROOT
        assert config.inipath == ci.ROOT / "pytest.ini"
        assert [Path(path).resolve() for path in config.getini("pythonpath")] == [
            ci.ROOT
        ]
    finally:
        config._ensure_unconfigure()
    report.write_text("preserve existing evidence")
    assert ci.main(arguments) == 1 and len(commands) == 1
    assert report.read_text() == "preserve existing evidence"


@pytest.mark.parametrize("extension", (False, True))
def test_coverage_runs_only_on_the_installed_extension(
    tmp_path, monkeypatch, capsys, extension
):
    running = f"{sys.version_info.major}.{sys.version_info.minor}"
    commands = []
    monkeypatch.setattr(ci, "run_gate", lambda *args: commands.append(args) or 0)
    find_spec = importlib.util.find_spec
    monkeypatch.setattr(
        ci.importlib.util,
        "find_spec",
        lambda name, *rest: (
            (object() if extension else None)
            if name == "pietto._native"
            else find_spec(name, *rest)
        ),
    )
    report = tmp_path / "reports" / "collection.json"
    arguments = ["collect", "--python", running, "--run-id", "unit"]
    arguments += ["--run-attempt", "1", "--report", str(report)]
    assert ci.main(arguments) == int(not extension)
    assert len(commands) == int(extension)
    if extension:
        assert json.loads(commands[0][1][-1])["python"] == running
    else:
        assert "wrong installed pietto implementation" in capsys.readouterr().err
    # Topology 7 (SW-05) retired the native 3.13 context: no runtime names it.
    with pytest.raises(SystemExit):
        ci.main(["collect", "--python", running + "-native", "--report", str(report)])


@pytest.mark.parametrize("not_run", (False, True))
def test_hosted_verify_refuses_not_run_capability_positives(
    tmp_path, monkeypatch, capsys, not_run
):
    collection, reports = _reports()
    shard = next(report for report in reports if report["nodes"])
    shard["outcomes"][0] = [0, "skipped", None, "passed"]
    reason = "PIETTO_NOT_RUN storage-positive" if not_run else "optional driver absent"
    shard["skips"] = [[0, f"('tests/x.py', 1, 'Skipped: {reason} WORKSPACE')"]]
    ci.write_report(tmp_path / ci.report_name(CONTEXT, "collection"), collection)
    for report in reports:
        ci.write_report(tmp_path / ci.report_name(CONTEXT, report["partition"]), report)
    completed = []
    monkeypatch.setattr(ci, "runtime_context", lambda *args: dict(CONTEXT))
    monkeypatch.setattr(ci, "complete_runtime", lambda *args: completed.append(args))
    arguments = [
        "verify",
        "--python",
        f"{sys.version_info.major}.{sys.version_info.minor}",
        "--evidence-dir",
        str(tmp_path),
        "--checks-status",
        "success",
        "--runtime-status",
        "success",
    ]
    assert ci.main(arguments) == int(not_run)
    assert len(completed) == int(not not_run)
    if not_run:
        assert "carries PIETTO_NOT_RUN skips" in capsys.readouterr().err


# The `Qualified 3.13` job (PL.108) runs every test file that applies the
# storage gate (the jobs probe's `qualified`) or the SQLite class.
STORAGE_GATE = ("_pietto_execution_jobs_probe", "qualified")
SQLITE_GATE = ("_pietto_sql_sqlite", "sqlite_class")
# The helpers that apply a gate: two explicit campaign entries that pytest
# never collects. No helper applies the SQLite class.
GATE_HELPERS = {
    "_pietto_execution_public_journey_runner",
    "_pietto_execution_joint_acceptance",
}


def _gates(path: Path) -> set[tuple[str, str]]:
    """The gates a module applies, with import aliases resolved."""
    text = path.read_text(encoding="utf-8")
    if not any(name in text for name in (STORAGE_GATE[0], SQLITE_GATE[0])):
        return set()
    tree = ast.parse(text)
    modules: dict[str, str] = {}
    names: dict[str, tuple[str, str]] = {}
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            modules.update((a.asname or a.name, a.name) for a in node.names)
        elif isinstance(node, ast.ImportFrom) and node.module:
            for alias in node.names:
                if alias.name == "*":
                    # A star import binds a gate of its module by its name.
                    names.update(
                        (gate[1], gate)
                        for gate in (STORAGE_GATE, SQLITE_GATE)
                        if gate[0] == node.module
                    )
                else:
                    names[alias.asname or alias.name] = (node.module, alias.name)
    gates = set()
    # Any reference counts, not only a call, so a gate bound to a local name
    # first is found too.
    for node in ast.walk(tree):
        if isinstance(node, ast.Name) and node.id in names:
            reference = names[node.id]
        elif (
            isinstance(node, ast.Attribute)
            and isinstance(node.value, ast.Name)
            and node.value.id in modules
        ):
            reference = (modules[node.value.id], node.attr)
        else:
            continue
        gates |= {reference} & {STORAGE_GATE, SQLITE_GATE}
    return gates


def _class_files(directory: Path) -> list[str]:
    return [
        "tests/" + path.name
        for path in sorted(directory.glob("test_*.py"))
        if _gates(path)
    ]


def test_qualified_job_checks_both_prerequisites_on_dynamic_cpython() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    job = _job(workflow, "qualified_thirteen")
    patch = ci.QUALIFIED_PYTHON
    assert f"    name: {ci.workloads.QUALIFIED_JOB}\n" in job
    assert "timeout-minutes: 45" in job
    for fragment in (
        'version: "0.11.19"',
        "enable-cache: false",
        f'python-version: "{patch}"',
        'echo "UV_PYTHON=$(command -v python)" >> "$GITHUB_ENV"',
        "run: uv run python scripts/ci_sqlite.py --qualified\n",
        'echo "UV_PROJECT_ENVIRONMENT=$RUNNER_TEMP/pietto-venv" >> "$GITHUB_ENV"',
        'echo "UV_CACHE_DIR=$RUNNER_TEMP/uv-cache" >> "$GITHUB_ENV"',
        "uv sync --locked --no-install-project --extra arrow\n",
        "run: uv run python scripts/ci_validation.py check-qualified --python 3.13\n",
        "uv run pytest -n 4 --dist=loadfile ",
        "--pietto-storage-class=qualified --pietto-sqlite-class=qualified",
        "-o faulthandler_timeout=300 ",
        '--junitxml "$RUNNER_TEMP/qualified.xml"',
        'check-qualified --python 3.13 \\\n            --junit "$RUNNER_TEMP/qualified.xml"\n',
        "run: uv run python scripts/package_smoke.py "
        '--native-wheel "$RUNNER_TEMP"/wheel/*.whl --dist-dir "$RUNNER_TEMP/dist"\n',
        'set -- "$RUNNER_TEMP"/dist/pietto-*.whl\n',
        '--interpreter "$UV_PYTHON"',
        "--target postgres --shape param_r2\n",
    ):
        assert job.count(fragment) == 1, fragment
    order = (
        "- name: Print the runner's filesystem facts\n",
        "uses: actions/setup-python@",
        "UV_PYTHON=",
        "sudo mount",
        "TMPDIR=",
        "uv sync --locked",
        "scripts/ci_sqlite.py --qualified",
        "check-qualified --python 3.13\n",
        "uv run pytest",
        "--junit ",
        "scripts/package_smoke.py",
        "_pietto_execution_joint_acceptance.py run",
    )
    assert sorted(order, key=job.index) == list(order)
    # Only the Linux wheel precedes it. No job depends on qualification.
    assert job.count("\n    needs: native_wheel_linux\n") == job.count("needs:") == 1
    for absent in ("--managed-python", "uv python install", "--extra-env"):
        assert absent not in job
    assert "qualified_" not in "".join(re.findall(r"(?m)^    needs: .*$", workflow))
    # The arrow extra is this job's alone; the coverage environments stay core.
    assert workflow.count("--extra ") == 1
    # The PostgreSQL image is pulled by the pin file's digest at run time; the one
    # digest here is the Linux wheel's image, the release recipe's (PL.138 (8)).
    assert "postgres@" not in workflow
    wheel = _job(workflow, "native_wheel_linux")
    assert workflow.count("sha256:") == wheel.count("sha256:") == 1
    # Only a failed joint step uploads its raw report, for seven days.
    condition = "if: failure() && steps.joint.outcome == 'failure'"
    assert job.count("if:") == job.count(condition) == 2
    upload = job.split("- name: Upload the joint report of a failed run\n", 1)[1]
    name = "joint-report-${{ github.run_id }}-${{ github.run_attempt }}.json"
    for fragment in (
        condition,
        f"name: {name}",
        f"path: ${{{{ runner.temp }}}}/{name}",
        "archive: false",
        "if-no-files-found: warn",
        "overwrite: false",
        "include-hidden-files: false",
        "retention-days: 7",
    ):
        assert fragment in upload


# The hosted runner's RUNNER_TEMP is on its root ext4, which the runner image
# mounts nobarrier and the storage profile refuses, so the job mounts an ext4
# of its own and keeps there each temporary root of its qualified steps; the
# pre-check still decides whether that filesystem qualifies.
QUALIFIED_MOUNT = "$RUNNER_TEMP/ext4"
QUALIFIED_ROOTS = (
    ("TMPDIR", r"TMPDIR[=:] *\"?([^\s\"]+)"),
    ("--basetemp", r"--basetemp \"([^\"]+)\""),
    ("--directory", r"--directory \"([^\"]+)\""),
    ("--house", r"--house \"([^\"]+)\""),
)


def _roots_off_the_mount(job: str) -> list[str]:
    """Each temporary root of the job that is not set exactly once, below
    the job's own mount."""
    off = []
    for option, pattern in QUALIFIED_ROOTS:
        roots = re.findall(pattern, job)
        if (
            len(roots) != 1
            or job.count(option) != 1
            or not roots[0].startswith(QUALIFIED_MOUNT + "/")
        ):
            off.append(option)
    return off


def test_qualified_job_keeps_its_temporary_roots_on_an_ext4_of_its_own() -> None:
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    job = _job(workflow, "qualified_thirteen")
    steps = job.split("\n      - name: ")[1:]
    # First the runner's own facts, for the record: commands that only print.
    assert steps[0].startswith("Print the runner's filesystem facts\n")
    commands = steps[0].split("run: |\n", 1)[1].strip().splitlines()
    assert {command.split()[0] for command in commands} <= {
        "findmnt",
        "awk",
        "df",
        "cat",
    }
    for fragment in (
        'findmnt --target "$RUNNER_TEMP" --output TARGET,SOURCE,FSTYPE,OPTIONS\n',
        "' /proc/self/mountinfo\n",
        'df -T "$RUNNER_TEMP"\n',
    ):
        assert steps[0].count(fragment) == 1, fragment
    mount = _ext4_mount(job, f'"{QUALIFIED_MOUNT}/tmp" "{QUALIFIED_MOUNT}/joint-house"')
    # The mounts are the workflow's only privileged commands: this one and the
    # Linux Rust tests'.
    native = _ext4_mount(_job(workflow, "native_tests"), f'"{QUALIFIED_MOUNT}/tmp"')
    assert workflow.count("sudo") == mount.count("sudo ") + native.count("sudo ") == 2
    assert _roots_off_the_mount(job) == []
    # The pre-check would read this variable instead of TMPDIR.
    assert "PYTEST_DEBUG_TEMPROOT" not in workflow


def _ext4_mount(job: str, directories: str) -> str:
    """The job's step that mounts an ext4 of its own, with `directories`
    made on it and TMPDIR set to its tmp directory."""
    steps = job.split("\n      - name: ")[1:]
    (mount,) = [s for s in steps if s.startswith("Mount an ext4 filesystem ")]
    image = f'"{QUALIFIED_MOUNT}.img"'
    assert re.search(
        rf"\n          truncate -s [1-9][0-9]*G {re.escape(image)}\n", mount
    )
    for fragment in (
        f'mkfs.ext4 -q -E root_owner="$(id -u):$(id -g)" {image}\n',
        f'mkdir -m 700 "{QUALIFIED_MOUNT}"\n',
        f'sudo mount -t ext4 -o loop,rw {image} "{QUALIFIED_MOUNT}"\n',
        f'chmod 700 "{QUALIFIED_MOUNT}"\n',
        f"mkdir -m 700 {directories}\n",
        f'echo "TMPDIR={QUALIFIED_MOUNT}/tmp" >> "$GITHUB_ENV"',
    ):
        assert mount.count(fragment) == 1, fragment
    return mount


def test_linux_rust_tests_keep_their_scratch_on_an_ext4_of_their_own() -> None:
    # Linux x86-64 admits the job store on a qualified file system, and the
    # store's Rust tests keep their scratch under TMPDIR, which must be one.
    job = _job(WORKFLOW_PATH.read_text(encoding="utf-8"), "native_tests")
    mount = _ext4_mount(job, f'"{QUALIFIED_MOUNT}/tmp"')
    assert mount.count("\n        if: matrix.platform == 'linux-x86_64'\n") == 1
    assert job.count("TMPDIR") == mount.count("TMPDIR") == 1
    assert job.index("- name: Mount an ext4 ") < job.index("- name: Test the shard\n")


@pytest.mark.parametrize(
    ("option", "old", "new"),
    (
        ("TMPDIR", "TMPDIR=$RUNNER_TEMP/ext4/tmp", "TMPDIR=$RUNNER_TEMP/tmp"),
        ("TMPDIR", "\n    steps:\n", "\n    env:\n      TMPDIR: /tmp\n    steps:\n"),
        (
            "--basetemp",
            '--basetemp "$RUNNER_TEMP/ext4/pytest"',
            '--basetemp "$RUNNER_TEMP/pytest"',
        ),
        (
            "--directory",
            '--directory "$RUNNER_TEMP/ext4/joint"',
            '--directory "$RUNNER_TEMP/ext4"',
        ),
        (
            "--house",
            '--house "$RUNNER_TEMP/ext4/joint-house"',
            '--house "$RUNNER_TEMP/joint-house"',
        ),
    ),
)
def test_qualified_roots_law_finds_a_root_off_the_mount(option, old, new) -> None:
    job = _job(WORKFLOW_PATH.read_text(encoding="utf-8"), "qualified_thirteen")
    assert job.count(old) == 1
    assert _roots_off_the_mount(job.replace(old, new)) == [option]


def test_qualified_job_runs_every_test_file_that_applies_a_class() -> None:
    listed = ci.qualified_files(WORKFLOW_PATH.read_text(encoding="utf-8"))
    assert listed == sorted(set(listed)) == _class_files(REPO_ROOT / "tests")
    helpers = {
        path.stem: _gates(path) for path in (REPO_ROOT / "tests").glob("_pietto_*.py")
    }
    assert {stem for stem, gates in helpers.items() if gates} == GATE_HELPERS
    assert all(gates == {STORAGE_GATE} for gates in helpers.values() if gates)
    # Each required DuckDB function belongs to a listed file.
    for module, function in ci.QUALIFIED_DUCKDB:
        path = module.replace(".", "/") + ".py"
        assert path in listed
        assert f"\ndef {function}(" in (REPO_ROOT / path).read_text(encoding="utf-8")


@pytest.mark.parametrize("damage", ("missing", "extra"))
def test_qualified_job_listing_must_equal_the_class_files(damage):
    workflow = WORKFLOW_PATH.read_text(encoding="utf-8")
    line = f"            {ci.qualified_files(workflow)[0]} \\\n"
    other = "            tests/test_ci_workflow.py \\\n"
    damaged = workflow.replace(line, "" if damage == "missing" else line + other, 1)
    assert damaged != workflow
    assert ci.qualified_files(damaged) != _class_files(REPO_ROOT / "tests")
    renamed = workflow.replace("\n  qualified_thirteen:\n", "\n  qualified_other:\n")
    with pytest.raises(ValueError, match="no single qualified pytest step"):
        ci.qualified_files(renamed)


def test_qualified_selection_resolves_import_aliases(tmp_path):
    for name, text in {
        "test_alias.py": "import _pietto_execution_jobs_probe as p\np.qualified(1)\n",
        "test_named.py": "from _pietto_execution_jobs_probe import qualified as q\nq(1)\n",
        "test_sqlite.py": "from _pietto_sql_sqlite import sqlite_class as c\nc({}, None)\n",
        "test_bound.py": "import _pietto_execution_jobs_probe as p\ngate = p.qualified\ngate(1)\n",
        "test_star.py": "from _pietto_execution_jobs_probe import *\nqualified(1)\n",
        "test_other.py": "import _pietto_execution_jobs_probe as p\np.compiled_template(1)\n",
        "test_text.py": "# _pietto_execution_jobs_probe.qualified(path)\n",
    }.items():
        (tmp_path / name).write_text(text, encoding="utf-8")
    assert _class_files(tmp_path) == [
        "tests/test_alias.py",
        "tests/test_bound.py",
        "tests/test_named.py",
        "tests/test_sqlite.py",
        "tests/test_star.py",
    ]
    assert _gates(tmp_path / "test_sqlite.py") == {SQLITE_GATE}


def _junit(path: Path, cases) -> Path:
    root = ElementTree.Element("testsuites")
    suite = ElementTree.SubElement(root, "testsuite", name="pytest")
    for module, name, outcome in cases:
        case = ElementTree.SubElement(suite, "testcase", classname=module, name=name)
        if outcome in ("failure", "error"):
            ElementTree.SubElement(case, outcome, message="raised")
        elif outcome is not None:
            ElementTree.SubElement(case, "skipped", message=outcome)
    ElementTree.ElementTree(root).write(path, encoding="utf-8")
    return path


def _check_qualified(*options: str) -> int:
    python = f"{sys.version_info.major}.{sys.version_info.minor}"
    return ci.main(["check-qualified", "--python", python, *options])


def _admitted() -> list[tuple[str, str, str | None]]:
    """One pass per DuckDB function and one additional pass per file."""
    files = ci.qualified_files(WORKFLOW_PATH.read_text(encoding="utf-8"))
    return [
        *((module, function + "[0]", None) for module, function in ci.QUALIFIED_DUCKDB),
        *((file[:-3].replace("/", "."), "test_ran", None) for file in files),
    ]


def test_qualified_counts_every_duckdb_cell(tmp_path, capsys):
    engines = "tests.test_harness_generated_forms_engines"
    cases = [*_admitted(), (engines, "test_generated_case_on_duckdb[1]", None)]
    assert _check_qualified("--junit", str(_junit(tmp_path / "r.xml", cases))) == 0
    output = capsys.readouterr().out.strip()
    counts = json.loads(output.removeprefix("[ci-validation] qualified DuckDB "))
    assert counts == {
        f"{engines}::test_generated_case_on_duckdb": 2,
        f"{engines}::test_generated_measures_on_duckdb": 1,
        f"{engines}::test_null_order_case_on_duckdb": 1,
        f"{engines}::test_left_join_case_on_duckdb": 1,
    }


@pytest.mark.parametrize(
    "damage",
    (
        "no_case",
        "failure",
        "error",
        "not_run",
        "plain_skip",
        "listed_elsewhere",
        "listed_reason",
        "formerly_admitted_skip",
        "measures_absent",
        "listed_absent",
        "route_absent",
        "listed_only",
        "malformed",
    ),
)
def test_qualified_refuses_missing_or_unsuccessful_cases(tmp_path, capsys, damage):
    # Past an empty or malformed report, each damage breaks one rule only, so
    # each rule has its own witness.
    cases = _admitted()
    module, name, _ = cases[0]
    storage, other = "tests.test_jobs_store", name.replace("[0]", "[1]")
    if damage == "no_case":
        cases = []
    elif damage in ("failure", "error"):
        cases[-1] = (*cases[-1][:2], damage)
    elif damage == "not_run":
        cases.append(
            (storage, "test_skipped", "PIETTO_NOT_RUN storage-positive WORKSPACE")
        )
    elif damage == "plain_skip":
        # A storage cell that needs PyArrow must run in the job's environment.
        cases.append((storage, "test_skipped", "R1 delivery consumes pinned PyArrow"))
    elif damage == "listed_elsewhere":
        cases[0] = (storage, name, None)
    elif damage == "listed_reason":
        cases.append((module, other, "the route needs PyArrow"))
    elif damage == "formerly_admitted_skip":
        cases.append((module, other, "the oracle needs the pinned duckdb"))
    elif damage == "measures_absent":
        cases.remove((module, "test_generated_measures_on_duckdb[0]", None))
    elif damage == "listed_absent":
        cases.pop(0)
    elif damage == "route_absent":
        # Each listed file, the route's among them, needs a case that ran.
        route = "tests.test_execution_api_sqlite_file"
        cases = [case for case in cases if case[0] != route]
    elif damage == "listed_only":
        # The engine file must exercise its other cases too.
        cases.remove((module, "test_ran", None))
    path = _junit(tmp_path / "report.xml", cases)
    if damage == "malformed":
        path.write_text("<testsuites>", encoding="utf-8")
    assert _check_qualified("--junit", str(path)) == 1
    assert "[ci-validation] rejected: " in capsys.readouterr().err


def test_qualified_precheck_refuses_another_patch_storage_or_sqlite_build(
    monkeypatch, capsys
):
    observer = ci.validate.STORAGE_PRECHECK
    monkeypatch.setattr(ci.platform, "python_version", lambda: ci.QUALIFIED_PYTHON)
    monkeypatch.setattr(ci.validate, "STORAGE_PRECHECK", "")
    monkeypatch.setattr(ci, "route_build_refused", lambda: False)
    assert _check_qualified() == 0
    output = capsys.readouterr().out
    identity = json.loads(output.split("[ci-validation] qualified runtime ", 1)[1])
    assert identity["executable"] == sys.executable
    assert set(identity) == {
        "python",
        "executable",
        "sqlite",
        "source_id",
        "compile_options",
    }
    monkeypatch.setattr(ci, "route_build_refused", lambda: True)
    assert _check_qualified() == 1
    assert "qualified SQLite build refused" in capsys.readouterr().err
    # Gate 2's own storage pre-check, on a temporary root it cannot use.
    monkeypatch.setattr(ci.validate, "STORAGE_PRECHECK", observer)
    monkeypatch.setenv("PYTEST_DEBUG_TEMPROOT", "/proc")
    assert _check_qualified() == 1
    assert "qualified storage refused: [Errno " in capsys.readouterr().err
    monkeypatch.setattr(ci.platform, "python_version", lambda: "3.13.12")
    assert _check_qualified() == 1
    assert "runs CPython 3.13.13" in capsys.readouterr().err


def test_qualified_sqlite_build_is_the_installed_routes_answer(monkeypatch):
    from pietto import execution

    # The probe passes every earlier check of execute(), so the route answers
    # with its build check alone; any other refusal is raised.
    assert ci.route_build_refused() in (True, False)
    given = execution.SQLiteFileInput
    monkeypatch.setattr(execution, "SQLiteFileInput", lambda path: given(""))
    with pytest.raises(execution.RequestRejected) as refused:
        ci.route_build_refused()
    assert refused.value.detail == "access_not_admitted"


def test_independent_universe_rejects_classifier_created_overlap(monkeypatch):
    original = ci.partition_nodes

    def overlapping(nodes, indices=None):
        partitions = original(nodes, indices)
        partitions["general-runtime-1"] = sorted(
            [*partitions["general-runtime-1"], partitions["shared-acquisition"][0]]
        )
        return partitions

    monkeypatch.setattr(ci, "partition_nodes", overlapping)
    collection, reports = _reports()
    with pytest.raises(ValueError, match="overlapping"):
        _verify(collection, reports)


def test_timing_summary_is_bounded_escaped_and_separate_from_coverage(tmp_path):
    import json

    unusual = 'tests/test_new.py::test_value["line\n雪]'
    ids = [unusual, *(f"test_{n}" for n in range(40))]
    reports = [
        pytest.TestReport(
            nodeid=node,
            location=("test.py", 0, "test"),
            keywords={},
            outcome="passed",
            longrepr=None,
            when=phase,
            duration=2.0,
            start=100.0,
            stop=102.0,
            worker_id=f"gw{index % 4}",
        )
        for index, node in enumerate(ids)
        for phase in ("setup", "call", "teardown")
    ]
    timing = ci.workloads.timing_summary(reports, 99.0, "load")
    output = "[ci-timing] " + json.dumps(timing, ensure_ascii=True)
    assert len(output.splitlines()) == 1
    decoded = json.loads(output.removeprefix("[ci-timing] "))
    assert len(decoded["nodes"]) == 30
    assert unusual in {row["node"] for row in decoded["nodes"]}
    assert sum(w["calls"] for w in decoded["workers"].values()) == len(ids)
    assert all(
        set(row["phases"]) == {"setup", "call", "teardown"} for row in decoded["nodes"]
    )
    assert decoded["scheduler"] == "load"
    assert not (tmp_path / "report.json").exists()
