"""Exercise cross-layer contracts before committing. Run with make precommit."""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from scripts import validate

# These replay real CLI input and independently compute the expected bindings.
FAMILIES = (
    "fix_replays::",
    "binding_oracle::binding_matches_the_oracle",
    "guard_preparation_oracle::guarded_binding_matches_the_oracle",
    "test_execution_compiled_source_free::",
)
CHECKS = (
    "tests/test_cli_capabilities.py",
    "tests/test_execution_compiled_families.py",
    "tests/test_harness_conformance.py::test_the_register_is_well_formed_and_pinned",
    "tests/test_harness_conformance.py::test_the_ci_subset_is_equal_outside_the_register",
    "tests/test_harness_target_conformance.py::"
    "test_data_only_receipt_controls_have_nonempty_positive_denominators",
    "tests/test_release_installation.py",
    "tests/test_sql_project_scalar_expressions.py",
    "tests/test_sql_sqlite_project_emission.py",
    "tests/test_project_grouped_aggregate_project_row_schema.py",
    "tests/test_repo_docs_examples.py",
    "tests/test_repo_docs_links.py",
    "tests/test_repo_release_notes_fragments.py",
    "tests/test_repo_crate_graph.py",
    "tests/test_repo_server_faults.py::test_the_code_has_a_tag_for_each_open_fault_and_for_no_other",
    "tests/test_repo_static_checks.py",
    "tests/test_repo_time_zones.py",
    "tests/test_release_native_build.py",
)


def check_coverage(output: str) -> None:
    # libtest succeeds even when every matching test was removed or ignored.
    passed = [
        line[5:-7]
        for line in output.splitlines()
        if line.startswith("test ") and line.endswith(" ... ok")
    ]
    for family in FAMILIES:
        if family.endswith("::"):
            if any(family[:-2] in name.split("::")[:-1] for name in passed):
                continue
        elif family in passed:
            continue
        raise ValueError(f"no passing Rust test for {family}")


def main() -> None:
    if sys.version_info[:2] != (3, 13) or sys.prefix == sys.base_prefix:
        raise SystemExit("use make precommit with an isolated Python 3.13")
    os.chdir(validate.REPO_ROOT)
    tests = subprocess.run(
        [
            "cargo",
            "test",
            "--locked",
            "--manifest-path",
            "rust/Cargo.toml",
            "-p",
            "pietto-cli-core",
            "-p",
            "pietto-exec",
            "--test",
            "integration",
            "--no-fail-fast",
            "--",
            "--format",
            "pretty",
            "--color",
            "never",
            *FAMILIES,
        ],
        stdout=subprocess.PIPE,
        text=True,
    )
    print(tests.stdout, end="", flush=True)
    tests.check_returncode()
    check_coverage(tests.stdout)
    with tempfile.TemporaryDirectory() as out:
        subprocess.run(
            [
                "maturin",
                "build",
                "--locked",
                "--interpreter",
                sys.executable,
                "--out",
                out,
            ],
            check=True,
        )
        (wheel,) = Path(out).glob("*.whl")
        env = os.environ.copy()
        for name in ("PYTHONPATH", "PYTEST_ADDOPTS", "PYTEST_PLUGINS"):
            env.pop(name, None)
        digest = validate.install_wheel(wheel, env)
        print(f"Development wheel {wheel.name} sha256={digest}", flush=True)
        # A checkout's editor .venv may contain an older wheel. Inherit
        # both projects' settings, changing only the environment under test.
        venv = Path(sys.prefix)
        for name, command in validate.TYPING_GATES:
            print(f"Checking {name}", flush=True)
            args = list(command)
            if "--project" not in args:
                args.extend(["--project", "pyrightconfig.json"])
            index = args.index("--project") + 1
            # Pyright resolves imports between tests relative to the
            # project root, which is the directory containing this file.
            with tempfile.NamedTemporaryFile(
                mode="w",
                encoding="utf-8",
                dir=validate.REPO_ROOT,
                prefix=".pyright-",
                suffix=".json",
                delete_on_close=False,
            ) as config:
                json.dump(
                    {
                        "extends": "./" + args[index],
                        "venvPath": str(venv.parent),
                        "venv": venv.name,
                    },
                    config,
                )
                config.close()
                args[index] = config.name
                subprocess.run(args, env=env, check=True)
        subprocess.run(
            [sys.executable, "-m", "pytest", "-q", *CHECKS], env=env, check=True
        )


if __name__ == "__main__":
    main()
