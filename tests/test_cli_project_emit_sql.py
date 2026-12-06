"""Installed Project emit-SQL: explicit contract input, public output, legacy compatibility.

Every positive document below is produced by the public command over an
ordinary authored project and is compared byte-for-byte with the installed
API pipeline's artifact for the same source, contract and policy; the data-only
public decoder is the only reader of command output. Real-filesystem checks
(symlinks, hard links, FIFOs, oversize files, atomic replacement) run against
real files; injected I/O faults are labelled as stubs. Installed-console and
native-target evidence live in the package smoke and the target facility.
"""

from __future__ import annotations

import ast
import contextlib
from dataclasses import replace
import errno
import io
import json
import os
import re
import shlex
import stat
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast

import pytest

from _pietto_project_path_trust import (
    CLOUD_FILE_TAG,
    JUNCTION_TAG,
    later_descriptor_ctime,
    mutate_before_fallback_open,
    report_reparse_point,
)
import _pietto_sql_duckdb as duckdb
import _pietto_sql_emission as probe
from pietto import _batch_output as batch_output
from pietto import _output_file as output_file
from pietto import cli
from pietto._project import path_trust
from pietto._project import project_sql_emission_cli as emission_cli
from pietto._project.path_trust import (
    ProjectIdentityUnavailableError,
    ProjectRootChangedError,
)
from pietto._project.project_sql_emission import (
    EmissionOutcome,
    serialize_project_sql_emission,
)
from pietto._project.project_sql_emission_contract import MAX_INPUT_BYTES
from pietto.errors import Diagnostic, Severity, SourceLocation
from _pietto_cli_python_route import python_route
import pietto

REPO_ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("postgres", "mysql")
SENTINEL = "SECRET_SENTINEL_9f3a"
LEGACY_INPUT = (
    REPO_ROOT / "tests/fixtures/postgres/compatibility_ordering_metadata.pietto"
)
LEGACY_GOLDEN = (
    REPO_ROOT / "tests/fixtures/golden/emit_sql_compatibility_ordering_metadata.sql"
)
MYSQL_LEGACY_INPUT = (
    REPO_ROOT / "tests/fixtures/mysql/compatibility_ordering_metadata.pietto"
)


def run(argv: list[str]) -> tuple[int, bytes, str]:
    out = io.TextIOWrapper(io.BytesIO(), encoding="utf-8", newline="")
    err = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cli.main(list(argv))
    out.flush()
    return code, out.buffer.getvalue(), err.getvalue()


def project(
    tmp_path: Path,
    target: str,
    case: str = "G_emission_table_bag",
    variant: str = "bag",
    name: str = "project",
) -> tuple[Path, dict[str, Any]]:
    item = probe.fixture(target, case, variant)
    root = tmp_path / name
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    return root, item


def argv(root: Path | str, target: str, kind: str = "table", **extra: str) -> list[str]:
    result = [
        "emit-sql",
        "--project",
        str(root),
        "--module",
        "main.pietto",
        "--kind",
        kind,
        "--name",
        "result",
        "--dialect",
        target,
        "--emission-contract",
        "contract.json",
    ]
    if "emission_contract" in extra:
        result[12] = extra.pop("emission_contract")
    for key, value in extra.items():
        result += ["--" + key.replace("_", "-"), value]
    return result


def api_bytes(tmp_path: Path, item: dict[str, Any], policy: str | None = None) -> bytes:
    """The installed API pipeline's artifact for the same input (the oracle)."""
    _, outcome = probe.build_case(
        tmp_path / "api", item["source"], item["contract"], policy or item["policy"]
    )
    return serialize_project_sql_emission(outcome)


def batch_argv(root: Path | str, target: str, **extra: str) -> list[str]:
    arguments = argv(root, target)
    for option in ("--module", "--kind", "--name"):
        index = arguments.index(option)
        del arguments[index : index + 2]
    arguments.append("--all")
    for key, value in extra.items():
        arguments += ["--" + key.replace("_", "-"), value]
    return arguments


def batch_document(data: bytes) -> dict[str, Any]:
    document = probe.decode_batch_public(data)
    for index, item in enumerate(document["items"]):
        assert item["path"] == f"artifacts/{index:06d}.json"
    return document


def batch_project(tmp_path: Path, target: str) -> tuple[Path, dict[str, Any]]:
    root, item = project(tmp_path, target, name="batch-project")
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8")
        + "\nquery selected:\n    from rows\n    select:\n        selected_id = id\n",
        encoding="utf-8",
    )
    return root, item


def failure(out: bytes) -> dict[str, Any]:
    document = probe.decode_public(out)
    assert document["status"] != "VERIFIED" and document["artifact"] is None
    for key in ("sql", "fixed_values", "parameter_uses", "columns", "ranges"):
        assert key not in document
    return document


def kinds(out: bytes) -> list[tuple[str, str | None]]:
    return [(e["kind"], e["path"]) for e in failure(out)["cli_errors"]]


def open_descriptors() -> int:
    return len(os.listdir("/proc/self/fd")) if os.path.isdir("/proc/self/fd") else 0


# --- dispatch, defaults and legacy precedence -----------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_project_default_json_preserve_is_the_installed_api_artifact(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target)
    code, out, err = run(argv(root, target))
    assert (code, err) == (0, "")
    assert out == api_bytes(tmp_path, item)
    assert out.endswith(b"\n") and out.count(b"\n") == 1
    document = probe.decode_public(out)
    assert document["status"] == "VERIFIED"
    assert document["request"]["literal_policy"] == "preserve_literals"
    assert document["request"]["owner"] == {
        "module": "main.pietto",
        "kind": "table",
        "name": "result",
    }
    assert document["target"] == {
        "family": target,
        "release": "18.6" if target == "postgres" else "8.4.12",
        "environment": json.loads(item["contract"])["environment"],
    }
    # Explicit spellings, option order and `--` select the same document.
    for spelling in (
        ["emit-sql", f"--project={root}", "--emission-contract=contract.json"]
        + argv(root, target)[3:11],
        argv(root, target)[:1]
        + argv(root, target)[3:]
        + argv(root, target)[1:3]
        + ["--"],
        argv(root, target, format="json", literal_policy="preserve"),
    ):
        assert run(spelling) == (0, out, "")


@pytest.mark.parametrize("target", TARGETS)
def test_project_batch_emission_reuses_each_single_document_once(
    tmp_path: Path, target: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    python_route(monkeypatch)
    root, _ = batch_project(tmp_path, target)
    calls = 0
    real_parse = emission_cli.check_project_parse_only

    def counted_parse(path: Path):
        nonlocal calls
        calls += 1
        return real_parse(path)

    monkeypatch.setattr(emission_cli, "check_project_parse_only", counted_parse)
    code, out, err = run(batch_argv(root, target))
    assert (code, err, calls) == (0, "", 1)
    batch = batch_document(out)
    assert batch["status"] == "VERIFIED" and batch["failure"] is None
    assert [item["owner"] for item in batch["items"]] == [
        {"module": "main.pietto", "kind": "table", "name": "result"},
        {"module": "main.pietto", "kind": "query", "name": "selected"},
    ]
    for item in batch["items"]:
        arguments = argv(root, target, item["owner"]["kind"])
        for key in ("module", "name"):
            arguments[arguments.index("--" + key) + 1] = item["owner"][key]
        single = run(arguments)
        assert single[0:3:2] == (0, "")
        assert single[1] == probe.encoded(item["document"])


@pytest.mark.skipif(
    not batch_output.supported(), reason="Linux or Windows publication required"
)
@pytest.mark.parametrize("target", TARGETS)
def test_project_batch_output_directory_has_artifacts_before_its_manifest(
    tmp_path: Path, target: str
) -> None:
    root, _ = batch_project(tmp_path, target)
    output = tmp_path / "batch"
    code, out, err = run(batch_argv(root, target, output=str(output)))
    assert (code, err) == (0, "")
    batch = batch_document(out)
    assert (output / "manifest.json").read_bytes() == out
    assert [path.name for path in sorted((output / "artifacts").iterdir())] == [
        item["path"].removeprefix("artifacts/") for item in batch["items"]
    ]
    for item in batch["items"]:
        assert (output / item["path"]).read_bytes() == probe.encoded(item["document"])
    code, repeat, err = run(batch_argv(root, target, output=str(output)))
    assert (code, err) == (2, "")
    assert batch_document(repeat)["items"] == []


def test_project_batch_selector_zero_match_is_input_rejected(tmp_path: Path) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    code, out, err = run(batch_argv(root, "postgres", name="missing"))
    assert (code, err) == (2, "")
    document = batch_document(out)
    assert document["status"] == "INPUT_REJECTED" and document["items"] == []


@pytest.mark.parametrize("case", ("missing_contract", "unknown_option"))
def test_project_batch_usage_errors_keep_the_batch_envelope(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, case: str
) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    arguments = batch_argv(root, "postgres")
    if case == "missing_contract":
        position = arguments.index("--emission-contract")
        del arguments[position : position + 2]
    else:
        arguments.append("--not-an-option")

    def forbidden(*args, **kwargs):
        raise AssertionError("usage failures do not read the project")

    monkeypatch.setattr(emission_cli, "check_project_parse_only", forbidden)
    code, out, err = run(arguments)
    document = batch_document(out)
    assert (code, err) == (2, "")
    assert document["status"] == "INPUT_REJECTED" and document["items"] == []
    assert document["failure"]["cli_errors"][0]["kind"] == "usage"
    code, out, err = run([*arguments, "--format", "text"])
    assert (code, out) == (2, b"")
    assert err.startswith("usage: pietto emit-sql")


def test_batch_help_is_explicit_and_does_not_change_single_help() -> None:
    code, single, error = run(["emit-sql", "--project", "not-opened", "--help"])
    assert (code, error) == (0, "")
    assert b"--all" not in single and b"[--output FILE]" in single
    code, batch, error = run(["emit-sql", "--project", "not-opened", "--all", "--help"])
    assert (code, error) == (0, "")
    assert b"--all" in batch and b"[--output DIR]" in batch
    assert b"[--module LOGICAL_MODULE]" in batch


def test_all_without_project_keeps_the_legacy_emit_route() -> None:
    code, out, err = run(
        ["emit-sql", "not-opened.pietto", "--all", "--dialect", "postgres"]
    )
    assert (code, out) == (2, b"")
    assert "unrecognized arguments: --all" in err


def test_project_batch_common_semantic_failure_and_text_keep_existing_streams(
    tmp_path: Path,
) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8")
        + "\nquery invalid:\n    from result\n    select:\n        missing\n",
        encoding="utf-8",
    )
    code, out, err = run(batch_argv(root, "postgres"))
    assert (code, err) == (1, "")
    document = batch_document(out)
    assert document["status"] == "BLOCKED" and document["items"] == []
    assert document["failure"]["status"] == "BLOCKED"
    code, out, err = run(batch_argv(root, "postgres", format="text"))
    assert code == 1 and out == b""
    assert err.startswith("pietto.sql-emission.v1 BLOCKED\n")


def test_project_batch_keeps_each_owner_outcome_when_one_is_blocked(
    tmp_path: Path,
) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    main = root / "main.pietto"
    main.write_text(
        main.read_text(encoding="utf-8")
        + "\nquery blocked:\n    from result\n    select:\n        record_id\n",
        encoding="utf-8",
    )
    code, out, err = run(batch_argv(root, "postgres"))
    document = batch_document(out)
    assert (code, err, document["status"], document["failure"]) == (
        1,
        "",
        "BLOCKED",
        None,
    )
    assert [item["document"]["status"] for item in document["items"]] == [
        "VERIFIED",
        "VERIFIED",
        "BLOCKED",
    ]


@pytest.mark.skipif(
    not batch_output.supported(), reason="Linux or Windows publication required"
)
def test_project_batch_output_input_drift_removes_its_manifest(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    python_route(monkeypatch)
    root, _ = batch_project(tmp_path, "postgres")
    output = tmp_path / "batch"
    checks = iter((True, False))
    monkeypatch.setattr(emission_cli, "_protected_current", lambda _: next(checks))
    code, out, err = run(batch_argv(root, "postgres", output=str(output)))
    assert (code, err) == (2, "")
    document = batch_document(out)
    assert document["status"] == "INPUT_REJECTED" and document["failure"] is not None
    assert not output.exists()


@pytest.mark.skipif(
    not batch_output.supported(), reason="Linux or Windows publication required"
)
@pytest.mark.parametrize("presentation", ("json", "text"))
def test_batch_limit_is_exact_and_refuses_before_directory_creation(
    tmp_path, monkeypatch, presentation
):
    python_route(monkeypatch)
    root, _ = batch_project(tmp_path, "postgres")
    code, baseline, _ = run(batch_argv(root, "postgres"))
    assert code == 0
    monkeypatch.setattr(emission_cli, "MAX_BATCH_BYTES", len(baseline))
    assert run(batch_argv(root, "postgres"))[1] == baseline
    monkeypatch.setattr(emission_cli, "MAX_BATCH_BYTES", len(baseline) - 1)
    output = tmp_path / "limited"
    code, out, err = run(
        batch_argv(root, "postgres", format=presentation, output=str(output))
    )
    assert code == 2 and not output.exists()
    if presentation == "json":
        value = batch_document(out)
        assert value["status"] == "INPUT_REJECTED" and value["items"] == []
        assert value["failure"]["cli_errors"][0]["kind"] == "batch_output_limit"
    else:
        assert out == b"" and "batch_output_limit" in err
    assert run(argv(root, "postgres"))[0] == 0


def test_batch_directory_platform_refuses_without_reading_or_creating(
    tmp_path, monkeypatch
):
    python_route(monkeypatch)
    root, _ = batch_project(tmp_path, "postgres")
    monkeypatch.setattr(batch_output.os, "supports_dir_fd", set())
    # Neither Windows nor a Linux with descriptor publication, as on macOS.
    monkeypatch.setattr(batch_output, "supported", batch_output._descriptors_supported)
    output = tmp_path / "unsupported"
    code, out, _ = run(batch_argv(root, "postgres", output=str(output)))
    assert code == 2 and not output.exists()
    assert (
        batch_document(out)["failure"]["cli_errors"][0]["kind"]
        == "batch_output_platform"
    )
    assert run(batch_argv(root, "postgres"))[0] == 0


@pytest.mark.skipif(
    not batch_output._descriptors_supported(),
    reason="Linux descriptor publication required",
)
@pytest.mark.parametrize(
    "fault",
    (
        "root_after_mkdir",
        "artifacts_swap",
        "artifact_exists",
        "manifest_exists",
        "foreign_cleanup",
        "restored_mtime",
        "foreign_hardlink",
        "before_manifest",
    ),
)
def test_batch_directory_faults_never_modify_foreign_names(
    tmp_path, monkeypatch, fault
):
    python_route(monkeypatch)
    root, _ = batch_project(tmp_path, "postgres")
    output = tmp_path / "batch"
    parked = tmp_path / "parked"
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    sentinel = foreign / "000000.json"
    sentinel.write_bytes(b"KEEP")
    real_mkdir, real_link, real_write = (
        batch_output.os.mkdir,
        batch_output.os.link,
        batch_output._write_new,
    )
    fired = False

    def mkdir(name, *args, **kwargs):
        nonlocal fired
        result = real_mkdir(name, *args, **kwargs)
        if (
            fault == "root_after_mkdir"
            and name == output.name
            and kwargs.get("dir_fd") is not None
            and not fired
        ):
            fired = True
            output.rename(parked)
            real_mkdir(output, 0o700)
            (output / "foreign.txt").write_bytes(b"KEEP")
        return result

    def link(source, name, *args, **kwargs):
        nonlocal fired
        if not fired and fault == "artifacts_swap" and name == "000000.json":
            fired = True
            (output / "artifacts").rename(parked)
            (output / "artifacts").symlink_to(foreign, target_is_directory=True)
        elif not fired and (
            (fault == "artifact_exists" and name == "000000.json")
            or (fault == "manifest_exists" and name == "manifest.json")
        ):
            fired = True
            descriptor = os.open(
                name,
                os.O_WRONLY | os.O_CREAT | os.O_EXCL,
                0o600,
                dir_fd=kwargs["dst_dir_fd"],
            )
            try:
                os.write(descriptor, b"KEEP")
            finally:
                os.close(descriptor)
        return real_link(source, name, *args, **kwargs)

    def write(directory, name, data, before_install, **kwargs):
        nonlocal fired
        if fault == "foreign_cleanup" and name == "000001.json":
            fired = True
            path = output / "artifacts/000000.json"
            path.unlink()
            path.write_bytes(b"KEEP")
            raise OSError("later write failed")
        if fault in ("restored_mtime", "foreign_hardlink") and name == "manifest.json":
            fired = True
            path = output / "artifacts/000000.json"
            if fault == "foreign_hardlink":
                real_link(path, foreign / "linked.json")
            else:
                state = path.stat()
                path.write_bytes(b"X" * state.st_size)
                os.utime(path, ns=(state.st_atime_ns, state.st_mtime_ns))
        if fault == "before_manifest" and name == "manifest.json":
            fired = True
            assert not (output / name).exists()
            assert all(
                path.read_bytes().endswith(b"\n")
                for path in (output / "artifacts").iterdir()
            )
            raise OSError("manifest write failed")
        return real_write(directory, name, data, before_install, **kwargs)

    if fault in ("restored_mtime", "foreign_hardlink"):
        original_identity = batch_output._file_identity

        def coarse_identity(state):
            device, inode, _ctime, mtime, size = original_identity(state)
            return device, inode, 0, mtime, size

        monkeypatch.setattr(batch_output, "_file_identity", coarse_identity)
    monkeypatch.setattr(batch_output, "_descriptors_supported", lambda: True)
    monkeypatch.setattr(batch_output.os, "mkdir", mkdir)
    monkeypatch.setattr(batch_output.os, "link", link)
    monkeypatch.setattr(batch_output, "_write_new", write)
    before = open_descriptors()
    code, out, _ = run(batch_argv(root, "postgres", output=str(output)))
    assert open_descriptors() == before
    assert fired and code == 2
    assert batch_document(out)["status"] == "INPUT_REJECTED"
    assert sentinel.read_bytes() == b"KEEP"
    if fault == "root_after_mkdir":
        assert sorted(path.name for path in output.iterdir()) == ["foreign.txt"]
        assert (output / "foreign.txt").read_bytes() == b"KEEP"
    elif fault in ("artifact_exists", "foreign_cleanup"):
        assert (output / "artifacts/000000.json").read_bytes() == b"KEEP"
    elif fault == "manifest_exists":
        assert (output / "manifest.json").read_bytes() == b"KEEP"
    elif fault == "restored_mtime":
        assert (output / "artifacts/000000.json").read_bytes().startswith(b"XXX")
        assert not (output / "manifest.json").exists()
    elif fault == "foreign_hardlink":
        assert (foreign / "linked.json").is_file()
        assert (output / "artifacts/000000.json").is_file()
        assert not (output / "manifest.json").exists()
    else:
        assert not (output / "manifest.json").exists()


@pytest.mark.skipif(
    not batch_output._descriptors_supported(),
    reason="Linux descriptor publication required",
)
def test_batch_manifest_is_the_commit_point(tmp_path, monkeypatch):
    root, _ = batch_project(tmp_path, "postgres")
    output = tmp_path / "batch"
    original = batch_output._write_new

    def write(directory, name, data, before_install, **kwargs):
        result = original(directory, name, data, before_install, **kwargs)
        if name == "manifest.json":
            replacement = root / "new-contract.json"
            replacement.write_bytes((root / "contract.json").read_bytes())
            os.replace(replacement, root / "contract.json")
        return result

    monkeypatch.setattr(batch_output, "_write_new", write)
    before = open_descriptors()
    code, out, _ = run(batch_argv(root, "postgres", output=str(output)))
    assert code == 0 and open_descriptors() == before
    assert (output / "manifest.json").read_bytes() == out
    for item in batch_document(out)["items"]:
        assert (output / item["path"]).read_bytes() == probe.encoded(item["document"])


# --- the Windows path writer; elsewhere its Windows calls are simulated -------

PATH_ARTIFACTS = (b'{"item":0}\n', b'{"item":1}\n')
PATH_MANIFEST = b'{"manifest":true}\n'


def path_writer_calls():
    """The Windows writer's pin, no-replace rename and checked removal: the
    real ones on Windows; elsewhere an O_PATH descriptor, which like the
    Windows handle opens a link itself but does not hold the name, a hard
    link, which refuses an existing target as Windows does, and a removal
    that checks the directory's identity first."""
    if sys.platform == "win32":
        return (
            batch_output._pin_directory,
            os.rename,
            batch_output._remove_directory,
        )

    def pin(path):
        return os.open(path, os.O_PATH | os.O_NOFOLLOW)

    def rename(source, target):
        os.link(source, target)
        os.unlink(source)

    def remove(path, identity):
        state = os.lstat(path)
        if not stat.S_ISDIR(state.st_mode) or (state.st_dev, state.st_ino) != identity:
            raise OSError("batch directory changed")
        os.rmdir(path)

    return pin, rename, remove


def listing(directory: Path) -> list[str]:
    return sorted(
        path.relative_to(directory).as_posix() for path in directory.rglob("*")
    )


def test_path_writer_installs_each_file_by_name_and_the_manifest_last(tmp_path):
    pin, rename, remove = path_writer_calls()
    output = tmp_path / "batch"
    installed = []

    def recording_rename(source, target):
        assert Path(source).parent == Path(target).parent
        assert (
            Path(source).read_bytes()
            == (PATH_ARTIFACTS + (PATH_MANIFEST,))[len(installed)]
        )
        rename(source, target)
        installed.append(Path(target).relative_to(output).as_posix())

    before = open_descriptors()
    batch_output._publish_by_path(
        output,
        PATH_ARTIFACTS,
        PATH_MANIFEST,
        lambda: True,
        pin,
        recording_rename,
        remove,
    )
    assert open_descriptors() == before
    assert installed == [
        "artifacts/000000.json",
        "artifacts/000001.json",
        "manifest.json",
    ]
    assert listing(output) == ["artifacts", *installed]
    assert [(output / name).read_bytes() for name in installed] == [
        *PATH_ARTIFACTS,
        PATH_MANIFEST,
    ]
    if sys.platform != "win32":
        # The mode that on Windows gives an owner-only protected DACL.
        modes = {
            stat.S_IMODE(os.stat(output / name).st_mode) for name in ("", "artifacts")
        }
        assert modes == {0o700}
    # On Windows a handle left open would refuse this rename.
    output.rename(tmp_path / "moved")


@pytest.mark.skipif(sys.platform != "win32", reason="Windows holds by handle")
def test_path_writer_holds_its_new_directories_while_it_writes(tmp_path):
    pin, rename, remove = path_writer_calls()
    output = tmp_path / "batch"
    refused = []

    def moving_rename(source, target):
        for directory in (output, output / "artifacts"):
            with pytest.raises(PermissionError):
                directory.rename(tmp_path / "moved")
            refused.append(directory)
        rename(source, target)

    batch_output._publish_by_path(
        output, PATH_ARTIFACTS, PATH_MANIFEST, lambda: True, pin, moving_rename, remove
    )
    assert len(refused) == 6 and listing(output)[-1] == "manifest.json"


def test_path_writer_refuses_a_reparse_point_as_its_directory(tmp_path):
    assert batch_output._plain_directory(os.lstat(tmp_path))
    state = SimpleNamespace(
        st_mode=stat.S_IFDIR | 0o700,
        st_file_attributes=stat.FILE_ATTRIBUTE_REPARSE_POINT,
    )
    assert not batch_output._plain_directory(cast(os.stat_result, state))


@pytest.mark.parametrize(
    ("version", "expected"), (((3, 12, 3), False), ((3, 12, 4), True))
)
def test_path_writer_needs_an_owner_only_mkdir(monkeypatch, version, expected):
    # Before 3.12.4 os.mkdir ignores the mode on Windows.
    windows = SimpleNamespace(platform="win32", version_info=version)
    monkeypatch.setattr(batch_output, "sys", windows)
    assert batch_output.supported() is expected


@pytest.mark.parametrize(
    "fault",
    (
        "exists",
        "link_before_pin",
        *(
            pytest.param(
                fault,
                marks=pytest.mark.skipif(
                    sys.platform == "win32", reason="Windows refuses the rename"
                ),
            )
            for fault in ("replaced", "relinked", "parent_replaced")
        ),
        "artifact_exists",
        "manifest_exists",
        "artifact_changed",
        "artifact_swapped",
        "manifest_swapped",
        "manifest_changed",
        "staged_substituted",
        "foreign_hardlink",
        "inputs_changed",
        "late_failure",
        "cleanup_replaced",
    ),
)
def test_path_writer_faults_never_modify_foreign_names(tmp_path, monkeypatch, fault):
    pin, rename, remove = path_writer_calls()
    home, parked, foreign = (
        tmp_path / "home",
        tmp_path / "parked",
        tmp_path / "foreign",
    )
    output = home / "batch"
    home.mkdir()
    foreign.mkdir()
    (foreign / "000000.json").write_bytes(b"KEEP")
    untouched = foreign.stat().st_mtime_ns
    if fault == "exists":
        output.mkdir()
        (output / "keep.txt").write_bytes(b"KEEP")

    def hooked_pin(path):
        if fault == "link_before_pin" and path == output:
            os.rmdir(path)
            if sys.platform == "win32":
                import _winapi

                _winapi.CreateJunction(str(foreign), str(path))
            else:
                path.symlink_to(foreign, target_is_directory=True)
        return pin(path)

    installed = []

    def substitute(path, data):
        # A new file takes the name; the old one still exists, so its
        # identity cannot be reused.
        other = path.with_name("other")
        other.write_bytes(data)
        os.replace(other, path)

    def hooked_rename(source, target):
        name = Path(target).name
        installed.append(name)
        if (fault, name) in (
            ("artifact_exists", "000000.json"),
            ("manifest_exists", "manifest.json"),
        ):
            Path(target).write_bytes(b"KEEP")
        if (fault, name) in (
            ("artifact_swapped", "000000.json"),
            ("manifest_swapped", "manifest.json"),
        ):
            substitute(Path(source), b"KEEP")
        if (fault, name) == ("late_failure", "000001.json"):
            raise OSError("later install failed")
        rename(source, target)
        if (fault, name) == ("replaced", "000000.json"):
            output.rename(parked)
            (output / "artifacts").mkdir(parents=True)
            (output / "foreign.txt").write_bytes(b"KEEP")
        if (fault, name) == ("relinked", "000000.json"):
            output.rename(parked)
            output.symlink_to(parked, target_is_directory=True)
        if (fault, name) == ("parent_replaced", "000000.json"):
            home.rename(parked)
            home.mkdir()
            (parked / "batch").rename(output)

    def inputs_current():
        if fault in ("artifact_changed", "manifest_changed"):
            path = (
                output / "artifacts/000000.json"
                if fault == "artifact_changed"
                else next(output.glob(".pietto-*.tmp"))
            )
            state = path.stat()
            path.write_bytes(b"X" * state.st_size)
            os.utime(path, ns=(state.st_atime_ns, state.st_mtime_ns))
        if fault == "foreign_hardlink":
            os.link(output / "artifacts/000000.json", tmp_path / "linked.json")
        return fault not in ("inputs_changed", "cleanup_replaced")

    def hooked_remove(path, identity):
        if fault == "cleanup_replaced" and path == output:
            output.rename(parked)
            output.mkdir()
        remove(path, identity)

    if fault == "staged_substituted":
        installed_file = batch_output._installed_file

        def substituting(path):
            if path.name.startswith(".pietto-"):
                substitute(path, path.read_bytes())
                monkeypatch.setattr(batch_output, "_installed_file", installed_file)
            return installed_file(path)

        monkeypatch.setattr(batch_output, "_installed_file", substituting)

    before = open_descriptors()
    with pytest.raises(OSError):
        batch_output._publish_by_path(
            output,
            PATH_ARTIFACTS,
            PATH_MANIFEST,
            inputs_current,
            hooked_pin,
            hooked_rename,
            hooked_remove,
        )
    assert open_descriptors() == before
    assert listing(foreign) == ["000000.json"]
    assert (foreign / "000000.json").read_bytes() == b"KEEP"
    assert foreign.stat().st_mtime_ns == untouched  # not even entered
    if fault in ("link_before_pin", "relinked"):
        # Nothing is written once a held name no longer names its directory.
        assert installed == (["000000.json"] if fault == "relinked" else [])
    else:
        remaining = [
            re.sub(r"\.pietto-[0-9a-f]{8}\.tmp$", ".pietto-*.tmp", name)
            for name in (listing(output) if output.exists() else [])
        ]
        assert remaining == {
            "exists": ["keep.txt"],
            "replaced": ["artifacts", "foreign.txt"],
            "artifact_exists": ["artifacts", "artifacts/000000.json"],
            "manifest_exists": ["manifest.json"],
            "artifact_changed": ["artifacts", "artifacts/000000.json"],
            "artifact_swapped": ["artifacts", "artifacts/000000.json"],
            "manifest_swapped": ["manifest.json"],
            "staged_substituted": ["artifacts", "artifacts/.pietto-*.tmp"],
            "foreign_hardlink": ["artifacts", "artifacts/000000.json"],
        }.get(fault, [])
        content = {
            "artifact_changed": b"X",
            "staged_substituted": PATH_ARTIFACTS[0],
            "foreign_hardlink": PATH_ARTIFACTS[0],
        }.get(fault, b"KEEP")
        for path in output.rglob("*") if output.exists() else ():
            assert path.is_dir() or path.read_bytes().startswith(content)
    if fault in ("replaced", "parent_replaced"):
        assert installed == ["000000.json"]
    if fault == "replaced":
        assert listing(parked) == ["artifacts", "artifacts/000000.json"]
    if fault == "foreign_hardlink":
        assert (tmp_path / "linked.json").read_bytes() == PATH_ARTIFACTS[0]
    if fault == "cleanup_replaced":
        assert output.is_dir() and listing(parked) == []
    # On Windows a handle left open would refuse these renames.
    for directory in (output / "artifacts", output):
        if directory.is_dir():
            directory.rename(tmp_path / f"released-{directory.name}")


@pytest.mark.parametrize("name", ("U1_cross", "U2_inner_true", "U4_left_true"))
def test_batch_preserves_public_unnest_documents(tmp_path, name):
    from _pietto_execution_api import write_nested_unnest

    root = write_nested_unnest(tmp_path / "project", name)
    single_arguments = argv(root, "postgres", kind="query")
    code, single, error = run(single_arguments)
    assert (code, error) == (0, "")
    code, data, error = run([*single_arguments, "--all"])
    assert (code, error) == (0, "")
    items = batch_document(data)["items"]
    assert len(items) == 1 and probe.encoded(items[0]["document"]) == single
    if batch_output.supported():
        output = tmp_path / "batch"
        assert run([*single_arguments, "--all", "--output", str(output)])[0] == 0
        assert (output / "artifacts/000000.json").read_bytes() == single
    damaged = json.loads(data)
    damaged["items"][0]["document"]["request"]["owner"]["name"] = "foreign"
    with pytest.raises(ValueError):
        probe.decode_batch_public(probe.encoded(damaged))


def test_batch_owner_recursion_keeps_later_owners_and_single_diagnostic(
    tmp_path, monkeypatch
):
    python_route(monkeypatch)
    root, _ = batch_project(tmp_path, "postgres")
    original = emission_cli.build_project_sql_plan

    def exhaust_selected(completed, bundle, owner, **kwargs):
        if owner.definition.name == "result":
            raise RecursionError
        return original(completed, bundle, owner, **kwargs)

    monkeypatch.setattr(emission_cli, "build_project_sql_plan", exhaust_selected)
    code, single, error = run(argv(root, "postgres"))
    assert (code, error) == (1, "")
    code, data, error = run(batch_argv(root, "postgres"))
    assert (code, error) == (1, "")
    items = batch_document(data)["items"]
    assert [item["document"]["status"] for item in items] == ["BLOCKED", "VERIFIED"]
    assert probe.encoded(items[0]["document"]) == single
    assert items[0]["document"]["diagnostics"][0]["code"] == "PIE-S2006"


def test_strict_batch_reader_rejects_oversize_before_parsing():
    with pytest.raises(ValueError):
        probe.decode_batch_public(b" " * (64 * 1024 * 1024 + 1))


def test_strict_batch_reader_rejects_a_duplicate_owner(tmp_path: Path) -> None:
    root, _ = batch_project(tmp_path, "postgres")
    _, data, _ = run(batch_argv(root, "postgres"))
    document = batch_document(data)
    duplicate = dict(document["items"][0])
    duplicate["path"] = f"artifacts/{len(document['items']):06d}.json"
    document["items"].append(duplicate)
    with pytest.raises(ValueError, match="invalid batch public emission document"):
        probe.decode_batch_public(
            json.dumps(document, sort_keys=True, separators=(",", ":")).encode() + b"\n"
        )


def test_legacy_single_file_forms_are_unchanged(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    code, out, err = run(["emit-sql", str(LEGACY_INPUT), "--dialect", "postgres"])
    assert (code, err) == (0, "") and out == LEGACY_GOLDEN.read_bytes()
    code, out, err = run(
        ["emit-sql", str(MYSQL_LEGACY_INPUT), "--dialect", "mysql", "--format", "json"]
    )
    document = json.loads(out)
    assert code == 0 and document["schema_version"] == 1
    assert document["command"] == "emit-sql" and document["ok"] is True
    assert set(document) == {
        "schema_version",
        "command",
        "ok",
        "path",
        "dialect",
        "diagnostics",
        "cli_errors",
        "artifacts",
        "output",
    }
    output = tmp_path / "legacy.sql"
    code, out, err = run(
        [
            "emit-sql",
            str(LEGACY_INPUT),
            "--dialect",
            "postgres",
            "--output",
            str(output),
        ]
    )
    assert (code, out, err) == (0, b"", "")
    assert output.read_bytes() == LEGACY_GOLDEN.read_bytes()
    # A positional value that merely contains an option-like string is legacy.
    code, out, err = run(["emit-sql", "--dialect", "postgres", "--", "--project"])
    assert code == 2 and out == b"" and err.startswith("--project: error:")
    code, out, err = run(
        ["emit-sql", str(LEGACY_INPUT), "--dialect", "postgres", "--module", "x"]
    )
    assert code == 2 and out == b"" and "unrecognized arguments" in err
    code, out, err = run(["emit-sql", "missing.pietto", "--dialect", "sqlite"])
    assert code == 2 and out == b""
    # argparse wraps help to COLUMNS and may break inside a hyphenated option.
    monkeypatch.setenv("COLUMNS", "80")
    assert run(["emit-sql", "--help"])[0] == 0
    help_text = b" ".join(run(["emit-sql", "--help"])[1].split())
    assert b"project mode: pietto emit-sql --project" in help_text
    # Project mode --output always writes the JSON artifact (Slice13).
    assert b"In project mode --output writes the JSON artifact in either --format." in (
        help_text
    )
    # It lists the batch form too, as `--project PATH --all --help` prints it.
    batch = " ".join(emission_cli.BATCH_USAGE.removeprefix("usage: ").split())
    assert f"Project batch mode: {batch} emits every".encode() in help_text
    assert run([])[0] == 0 and run(["--version"])[0] == 0
    assert run(["check", str(LEGACY_INPUT)])[0] == 0
    assert run(["explain", str(LEGACY_INPUT), "--format", "json"])[0] == 0


@pytest.mark.parametrize(
    ("arguments", "fragment"),
    (
        ([], "required: --module, --kind, --name, --dialect, --emission-contract"),
        (["--module", "m", "--kind", "table", "--name", "r"], "required: --dialect"),
        (["--kind", "view"], "invalid choice"),
        (["--literal-policy", "rebind"], "invalid choice"),
        (["--format", "yaml"], "invalid choice"),
        (["--dialect", "sqlserver"], "invalid choice"),
        (["--module", "a", "--module", "b"], "given more than once"),
        (["--format", "json", "--format", "json"], "given more than once"),
        (["--output", "a", "--output", "a"], "given more than once"),
        (["--dialect", "postgres", "--dialect", "postgres"], "given more than once"),
        (["--emission-contract"], "expected one argument"),
        (["--verbose"], "unrecognized arguments"),
        (["file.pietto"], "path and --project are mutually exclusive"),
        (["--", "file.pietto"], "path and --project are mutually exclusive"),
        (["--proj", "x"], "unrecognized arguments"),
    ),
)
def test_project_usage_errors_are_the_new_failure_family_without_side_effects(
    tmp_path: Path, arguments: list[str], fragment: str
) -> None:
    root = tmp_path / "absent"
    output = tmp_path / "never.json"
    code, out, err = run(
        ["emit-sql", "--project", str(root), "--output", str(output), *arguments]
    )
    assert (code, err) == (2, "")
    document = failure(out)
    assert document["status"] == "INPUT_REJECTED" and document["blockers"] == []
    assert [e["kind"] for e in document["cli_errors"]] == ["usage"]
    assert fragment in document["cli_errors"][0]["message"]
    assert not root.exists() and not output.exists()
    assert str(tmp_path) not in out.decode()


def test_text_usage_error_uses_stderr_banner_and_help_opens_nothing(
    tmp_path: Path,
) -> None:
    root = tmp_path / "absent"
    code, out, err = run(["emit-sql", "--project", str(root), "--format", "text"])
    assert (code, out) == (2, b"")
    assert err.startswith("usage: pietto emit-sql --project PATH")
    assert "pietto emit-sql: error: the following arguments are required" in err
    # An ambiguous text request (repeated --format) falls back to the JSON document.
    code, out, err = run(
        ["emit-sql", "--project", str(root), "--format", "text", "--format", "text"]
    )
    assert code == 2 and err == "" and kinds(out) == [("usage", None)]
    code, out, err = run(["emit-sql", "--project", str(root), "--help"])
    assert (code, err) == (0, "") and out.startswith(
        b"usage: pietto emit-sql --project PATH"
    )
    assert not root.exists()


def test_project_dialects_are_postgres_mysql_duckdb_and_sqlite(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # AD78.03 adds duckdb and PL.47 sqlite to the project dialects.
    assert emission_cli.DIALECTS == ("postgres", "mysql", "duckdb", "sqlite")
    choices = "--dialect {postgres,mysql,duckdb,sqlite}"
    assert choices in emission_cli.USAGE and choices in emission_cli.BATCH_USAGE
    monkeypatch.setenv("COLUMNS", "80")
    help_text = " ".join(run(["emit-sql", "--help"])[1].decode().split())
    assert help_text.count(choices) == 2  # the single and the batch form
    # The argument parser takes each adapter dialect; its adapter refuses the
    # postgres contract's target family as contract structure.
    root, _ = project(tmp_path, "postgres")
    for dialect in ("duckdb", "sqlite"):
        _, out, err = run(argv(root, dialect))
        assert err == "" and "usage" not in dict(kinds(out))
        assert ("emission_contract_schema", "target/family") in kinds(out)
        _, out, err = run(batch_argv(root, dialect))
        refused = json.loads(out)["failure"] or {"cli_errors": []}
        assert err == "" and "usage" not in [e["kind"] for e in refused["cli_errors"]]


def test_duckdb_emission_prints_writes_and_batches_its_own_document(
    tmp_path: Path,
) -> None:
    root = duckdb.write(tmp_path / "duckdb", duckdb.PROJECTION, duckdb.contract())
    code, out, err = run(argv(root, "duckdb"))
    document = json.loads(out)
    assert (code, err, document["sql"]) == (0, "", duckdb.PROJECTION_SQL)
    target = tmp_path / "artifact.json"
    code, text, err = run(argv(root, "duckdb", format="text", output=str(target)))
    assert (code, err, target.read_bytes()) == (0, "", out)
    assert text.decode().startswith(
        "pietto.sql-emission.v1 VERIFIED\ntarget: duckdb 2.0.1\n"
    )
    assert f"\nsql:\n{duckdb.PROJECTION_SQL}\nend sql\n" in text.decode()
    code, data, err = run(batch_argv(root, "duckdb"))
    batch = json.loads(data)
    assert (code, err, batch["status"]) == (0, "", "VERIFIED")
    assert [item["document"] for item in batch["items"]] == [document]
    blocked = duckdb.contract()
    blocked["target"]["release"] = "1.4.0"
    root = duckdb.write(tmp_path / "blocked", duckdb.PROJECTION, blocked)
    code, out, err = run(argv(root, "duckdb", format="text"))
    assert (code, out) == (1, b"")
    assert err == (
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1003 UNSUPPORTED_RULE: target_release_not_reviewed\n"
        '  hint: the reviewed duckdb release is "2.0.1"\n'
    )


# --- explicit project boundary ---------------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_explicit_project_requires_configured_explicit_modules(
    tmp_path: Path, target: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    root, item = project(tmp_path, target)
    # Relative root from an unrelated working directory; no ancestor discovery.
    elsewhere = tmp_path / "elsewhere"
    elsewhere.mkdir()
    monkeypatch.chdir(elsewhere)
    expected = api_bytes(tmp_path, item)
    assert run(argv(Path("..") / "project", target)) == (0, expected, "")
    nested = root / "nested"
    nested.mkdir()
    assert kinds(run(argv(nested, target))[1]) == [("config_read", "pietto.toml")]
    assert kinds(run(argv(tmp_path / "missing", target))[1]) == [("project_root", None)]
    assert kinds(run(argv(root / "pietto.toml", target))[1]) == [("project_root", None)]
    legacy = tmp_path / "legacy"
    legacy.mkdir()
    (legacy / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (legacy / "main.pietto").write_text((root / "main.pietto").read_text())
    (legacy / "contract.json").write_text(item["contract"])
    assert kinds(run(argv(legacy, target))[1]) == [("config_schema", "pietto.toml")]
    broken = tmp_path / "broken"
    broken.mkdir()
    (broken / "pietto.toml").write_text("schema_version = [\n")
    code, out, err = run(argv(broken, target))
    assert code == 2 and err == "" and [k for k, _ in kinds(out)] == ["config_parse"]
    # Environment variables never select a project or a target.
    monkeypatch.setenv("PIETTO_PROJECT", str(root))
    assert kinds(run(argv(tmp_path / "missing", target))[1]) == [("project_root", None)]


@pytest.mark.parametrize(
    ("query", "error"),
    [
        (
            "query q:\n    from result\n    let r = nowhere\n"
            "    inner join r on True\n    select:\n        x = 1\n",
            ("PIE-S2301", "Unknown relation: nowhere"),
        ),
        (
            "query q(n: Int):\n    from result\n    select:\n        x = 1\n"
            "    limit n\n",
            ("PIE-S2355", "Query parameters are not available in this position."),
        ),
    ],
)
@pytest.mark.parametrize("target", TARGETS)
def test_a_naming_error_never_masks_a_module_error_in_emission(
    tmp_path: Path, target: str, query: str, error: tuple[str, str]
) -> None:
    root, _ = project(tmp_path, target)
    (root / "other.pietto").write_text(
        'from "missing.pietto" import (\n    shape Row)\n' + query,
        encoding="utf-8",
    )
    code, out, err = run(argv(root, target))
    document = failure(out)
    assert (code, err, document["status"]) == (1, "", "BLOCKED")
    assert [
        (item["code"], item["message"], item["location"]["path"])
        for item in document["diagnostics"]
    ] == [
        (
            "PIE-S2701",
            'Unresolved module import target: "missing.pietto"',
            "other.pietto",
        ),
        (*error, "other.pietto"),
    ]


@pytest.mark.parametrize("target", TARGETS)
def test_a_selected_file_name_that_is_not_utf8_rejects_emission(
    tmp_path: Path, target: str
) -> None:
    root, _ = project(tmp_path, target)
    try:
        Path(os.fsdecode(os.fsencode(root) + b"/\xff.pietto")).write_bytes(b"")
    except (OSError, UnicodeError):
        pytest.skip("this file system refuses a file name that is not UTF-8")
    # Check reads the file, but an emission document, which is UTF-8 and names
    # every selected source, cannot: a document says so, never a traceback.
    assert cli.main(["check", "--project", str(root)]) == 0
    code, out, err = run(argv(root, target))
    document = failure(out)
    rejected = [
        {
            "kind": "project_path",
            "message": "Project source path must be valid UTF-8 to emit SQL:"
            ' "\\udcff.pietto"; rename it.',
            "path": None,
        }
    ]
    assert (code, err, document["status"], document["cli_errors"]) == (
        2,
        "",
        "INPUT_REJECTED",
        rejected,
    )
    code, out, err = run(batch_argv(root, target))
    batch = batch_document(out)
    assert (code, err, batch["status"], batch["failure"]) == (
        2,
        "",
        "INPUT_REJECTED",
        None,
    )
    assert [item["document"]["cli_errors"] for item in batch["items"]] == [rejected]
    # A diagnostic located in that file cannot be carried either: the error
    # names the file in its place.
    unnamed = Path(os.fsdecode(os.fsencode(root) + b"/\xff.pietto"))
    unnamed.write_text("query bad:\n    from\n")
    code, out, err = run(argv(root, target))
    document = failure(out)
    assert (code, document["cli_errors"], document["diagnostics"]) == (
        2,
        rejected,
        [],
    )
    # An input error about that file keeps its kind and message, path null.
    unnamed.write_bytes(b"\xff")
    assert kinds(run(argv(root, target))[1]) == [
        ("source_read", None),
        ("project_path", None),
    ]
    # A project refused for another reason reports it as before: a refusal
    # of the selected owner (its blocker, its selector, its contract or the
    # target family), a parse or semantic error located elsewhere with exit 1
    # and its diagnostics, or its own input error.
    unnamed.write_bytes(b"")
    main = root / "main.pietto"

    def changed(position: int, value: str, kind: str = "table") -> list[str]:
        arguments = argv(root, target, kind)
        arguments[position] = value
        return arguments

    main.write_text(
        main.read_text() + "\nquery counted:\n    from rows\n    select:\n"
        "        n = sum(money)\n"
    )
    if target == "postgres":
        contract_path = root / "contract.json"
        contract = json.loads(contract_path.read_text())
        contract["environment"].append(
            {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}
        )
        contract_path.write_text(json.dumps(contract))
        # Qualify the SUM before restoring the invalid source filename.
        unnamed.unlink()
        try:
            code, out, err = run(changed(8, "counted", "query"))
            admitted = json.loads(out)
            assert (code, err, admitted["status"]) == (0, "", "VERIFIED")
            assert admitted["columns"][0]["representation"]["storage"] == {
                "kind": "pg_numeric",
                "precision": 28,
                "scale": 2,
            }
        finally:
            unnamed.write_bytes(b"")
    code, out, err = run(changed(8, "counted", "query"))
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (
        (2, "INPUT_REJECTED", rejected) if target == "postgres" else (1, "BLOCKED", [])
    )
    if target == "mysql":
        assert [item["subject"]["detail"] for item in document["blockers"]] == [
            "decimal_aggregate_range_proof_missing",
            "identifier_case_declaration_missing",
        ]
    # AVG remains refused before source-path serialization on both targets.
    main.write_text(main.read_text().replace("n = sum(money)", "n = avg(money)"))
    code, out, err = run(changed(8, "counted", "query"))
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
    # Only the PostgreSQL contract above gained the identifier_case it needs.
    assert [item["subject"]["detail"] for item in document["blockers"]] == [
        "decimal_aggregate_range_proof_missing",
        *(["identifier_case_declaration_missing"] if target == "mysql" else []),
    ]
    assert kinds(run(changed(8, "nosuch"))[1]) == [("emission_selector", None)]
    (root / "empty.json").write_text("{}")
    assert [kind for kind, _ in kinds(run(changed(12, "empty.json"))[1])] == [
        "emission_contract_schema"
    ]
    other = "mysql" if target == "postgres" else "postgres"
    assert kinds(run(changed(10, other))[1]) == [
        ("emission_contract_schema", "target/family")
    ]
    # A selector listing names the file escaped, as project_path does.
    assert failure(run(changed(4, "nosuch.pietto"))[1])["cli_errors"] == [
        {
            "kind": "emission_selector",
            "message": "No project module matches --module; project modules:"
            " main.pietto, \\udcff.pietto.",
            "path": None,
        }
    ]
    main.write_text(main.read_text().partition("\nquery counted:")[0])
    main.write_text(
        main.read_text() + "\nquery bad:\n    from nosuch\n    select:\n        id\n"
    )
    code, out, err = run(argv(root, target))
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
    assert [item["code"] for item in document["diagnostics"]] == ["PIE-S2301"]
    (root / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    assert kinds(run(argv(root, target))[1]) == [("config_schema", "pietto.toml")]


def test_a_diagnostic_naming_a_path_that_is_not_utf8_shows_it_escaped(
    tmp_path: Path,
) -> None:
    root, _ = project(tmp_path, "postgres")
    try:
        directory = Path(os.fsdecode(os.fsencode(root) + b"/m\xff"))
        directory.mkdir()
    except (OSError, UnicodeError):
        pytest.skip("this file system refuses a file name that is not UTF-8")
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["**/*.pietto"]\n'
    )
    (directory / "a.pietto").write_text(
        "shape A:\n    id: Int\n"
        'source items: A = postgres.table("items")\n'
        "def twice(x: Int) -> Int:\n    return x * 2\n"
        "export (\n    shape A,\n    source items)\n"
    )

    def diagnostics(source: str) -> list[tuple[str, str, str]]:
        (root / "b.pietto").write_text(source)
        code, out, err = run(argv(root, "postgres"))
        document = failure(out)
        assert (code, err, document["status"], document["cli_errors"]) == (
            1,
            "",
            "BLOCKED",
            [],
        )
        return [
            (item["code"], item["message"], item["location"]["path"])
            for item in document["diagnostics"]
        ]

    # No Pietto string spells that path, so neither b.pietto's PIE-S2701 nor
    # an import hint suggests it. A def hint names it, escaped as
    # project_path names it, and the error located in b.pietto is kept.
    assert diagnostics('from "a.pietto" import (\n    shape A)\n') == [
        ("PIE-S2701", 'Unresolved module import target: "a.pietto"', "b.pietto")
    ]
    assert diagnostics(
        "shape B:\n    id: Int\n"
        'source bs: B = postgres.table("b")\n'
        "query q:\n    from items\n    select:\n        id\n"
        "query p:\n    from bs\n    select:\n        doubled = twice(id)\n"
    ) == [
        ("PIE-S2301", "Unknown relation: items", "b.pietto"),
        (
            "PIE-S2103",
            "Unknown function: twice; twice is a def of m\\udcff/a.pietto, which"
            " a module cannot import: declare it in this module",
            "b.pietto",
        ),
    ]
    # A source directory that is not valid UTF-8 and cannot be read is named
    # beside its own error, whose path is then null.
    (root / "b.pietto").unlink()
    (directory / "a.pietto").unlink()
    directory.chmod(0)
    try:
        if os.access(directory, os.R_OK):
            pytest.skip("this process reads a directory without permission")
        assert kinds(run(argv(root, "postgres"))[1]) == [
            ("project_glob", None),
            ("project_path", None),
        ]
        assert failure(run(argv(root, "postgres"))[1])["cli_errors"][1]["message"] == (
            'Project source path must be valid UTF-8 to emit SQL: "m\\udcff";'
            " rename it."
        )
    finally:
        directory.chmod(0o700)


@pytest.mark.skipif(sys.platform == "win32", reason="needs undecodable bytes in names")
def test_an_unopened_contract_path_that_is_not_utf8_is_named_by_null(
    tmp_path: Path,
) -> None:
    root, _ = project(tmp_path, "postgres")
    # The document is UTF-8 text, where that path has none.
    contract = os.fsdecode(b"c\xff.json")
    for text in ("json", "text"):
        code, out, err = run(
            argv(root, "postgres", emission_contract=contract, format=text)
        )
        assert code == 2
    assert kinds(run(argv(root, "postgres", emission_contract=contract))[1]) == [
        ("emission_contract_read", None)
    ]
    assert err == (
        "pietto.sql-emission.v1 INPUT_REJECTED\nerror emission_contract_read:"
        " Emission contract file could not be opened inside the project root.\n"
    )


@pytest.mark.parametrize("target", TARGETS)
def test_owner_selection_is_exact_and_never_first_match(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "N_imported_chain", "bag")
    expected = api_bytes(tmp_path, item)
    assert run(argv(root, target, kind="query")) == (0, expected, "")
    selector = [("emission_selector", None)]
    assert kinds(run(argv(root, target, kind="table"))[1]) == selector
    for module, kind, name in (
        ("main.pietto", "table", "Alias"),  # an import facade is not an owner
        ("b.pietto", "table", "Public"),
        ("b.pietto", "table", "first"),
        ("a.pietto", "query", "first"),
        ("missing.pietto", "table", "first"),
        ("main.pietto", "query", "absent"),
        ("main.pietto", "query", ""),
    ):
        arguments = argv(root, target, kind=kind)
        arguments[4], arguments[8] = module, name
        assert kinds(run(arguments)[1]) == selector, (module, kind, name)
    # The exact defining occurrence in another module is its own owner.
    arguments = argv(root, target, kind="table")
    arguments[4], arguments[8] = "a.pietto", "first"
    code, out, err = run(arguments)
    document = probe.decode_public(out)
    assert code == 0 and document["request"]["owner"] == {
        "module": "a.pietto",
        "kind": "table",
        "name": "first",
    }
    # The same spelling in a different module is a different owner: the contract
    # binds only main.pietto's source, so other.pietto's result lacks realization.
    root, item = project(tmp_path, target, name="twin")
    (root / "other.pietto").write_text(
        (root / "main.pietto").read_text(), encoding="utf-8"
    )
    code, out, err = run(argv(root, target))
    assert (
        code == 0
        and probe.decode_public(out)["request"]["owner"]["module"] == "main.pietto"
    )
    arguments = argv(root, target)
    arguments[4] = "other.pietto"
    code, out, err = run(arguments)
    document = failure(out)
    assert code == 1 and document["status"] == "BLOCKED"
    assert [b["code"] for b in document["blockers"]] == ["PIE-B1001"]


@pytest.mark.parametrize("target", TARGETS)
def test_relation_lets_emit_with_their_declaration_and_are_never_selected(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "L_let_relations", "chain")
    expected = api_bytes(tmp_path, item)
    assert item["policy"] == "bind_safe_literals"
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = probe.decode_public(expected)
    assert document["request"]["owner"] == {
        "module": "main.pietto",
        "kind": "query",
        "name": "result",
    }
    # A let is a block of its declaration: its name is no owner, in any kind.
    for kind, name in (("query", "first"), ("query", "second"), ("table", "first")):
        arguments = argv(root, target, kind=kind)
        arguments[8] = name
        assert kinds(run(arguments)[1]) == [("emission_selector", None)], name


@pytest.mark.parametrize("target", TARGETS)
def test_existence_reads_emit_through_the_project_command(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "L_relation_exists", "kept")
    expected = api_bytes(tmp_path, item)
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = probe.decode_public(expected)
    # Each read is its own EXISTS subquery over a complete named producer.
    assert document["sql"].count("EXISTS (SELECT 1 FROM ") == 2


@pytest.mark.parametrize("target", TARGETS)
def test_a_correlated_existence_read_emits_through_the_project_command(
    tmp_path: Path, target: str
) -> None:
    # Phase70 S10: the let with a capture line is the derived relation of its
    # own read, correlated to the reading body's FROM row.
    item = probe.join_witness(
        target,
        "query result:\n    let matched:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key and rhs.id > 0\n        select:\n"
        "            id\n    from lhs\n    where exists matched\n    select:\n"
        "        a = lhs.id\n",
        policy="bind_safe_literals",
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    expected = api_bytes(tmp_path, item)
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = json.loads(expected)
    quote = '"' if target == "postgres" else "`"
    outer = f"{quote}s1{quote}.{quote}key value{quote}"
    assert document["status"] == "VERIFIED" and len(document["parameter_uses"]) == 1
    assert document["sql"].count("EXISTS (SELECT 1 FROM (SELECT ") == 1
    assert document["sql"].count(outer) == 2


@pytest.mark.parametrize("target", TARGETS)
def test_a_lateral_join_emits_through_the_project_command(
    tmp_path: Path, target: str
) -> None:
    # Phase70 S12: the let with a capture line is the JOIN's LATERAL derived
    # relation, correlated to the JOIN's left input alias.
    item = probe.join_witness(
        target,
        "query result:\n    let m:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key and rhs.id > 0\n        select:\n"
        "            id\n    from lhs\n    let m1 = m\n    cross join m1\n"
        "    select:\n        a = lhs.id\n        b = m1.id\n",
        policy="bind_safe_literals",
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    expected = api_bytes(tmp_path, item)
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = json.loads(expected)
    quote = '"' if target == "postgres" else "`"
    outer = f"= {quote}m0{quote}.{quote}key value{quote})"
    assert document["status"] == "VERIFIED" and len(document["parameter_uses"]) == 1
    assert document["sql"].count(" CROSS JOIN LATERAL (SELECT ") == 1
    assert document["sql"].count(outer) == 1


@pytest.mark.parametrize("target", TARGETS)
def test_correlated_scalar_and_in_reads_emit_through_the_project_command(
    tmp_path: Path, target: str
) -> None:
    # Phase70 S14: a NOT IN and a scalar read of two lets with capture lines;
    # each let is the derived relation of its own read.
    item = probe.join_witness(
        target,
        "query result:\n    let matched:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key and rhs.id > 0\n        select:\n"
        "            id\n    let keyed:\n        capture lhs\n        from rhs\n"
        "        where rhs.id == lhs.id\n        select:\n            key\n"
        "    from lhs\n    where lhs.id not in matched\n    select:\n"
        "        a = lhs.id\n        k = scalar keyed.key\n",
        policy="bind_safe_literals",
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    expected = api_bytes(tmp_path, item)
    arguments = argv(root, target, kind="query", literal_policy="bind-safe")
    assert run(arguments) == (0, expected, "")
    document = json.loads(expected)
    q = '"' if target == "postgres" else "`"
    assert document["status"] == "VERIFIED" and len(document["parameter_uses"]) == 1
    assert (
        document["sql"].count(f" NOT IN (SELECT {q}e0{q}.{q}c0{q} FROM (SELECT ") == 1
    )
    assert document["sql"].count(f"(SELECT {q}e1{q}.{q}c0{q} FROM (SELECT ") == 1
    assert [(c["label"], c["nullable"]) for c in document["columns"]] == [
        ("a", False),
        ("k", True),
    ]


@pytest.mark.parametrize("target", TARGETS)
def test_a_correlated_order_and_limit_read_emits_only_for_postgres(
    tmp_path: Path, target: str
) -> None:
    # Owner decision 2026-10-15 (D70.05): a scalar read of a let ending in
    # ORDER BY and LIMIT wraps the let's result body in its own derived table
    # on PostgreSQL; the MySQL command refuses it with one PIE-B1003 blocker.
    item = probe.join_witness(
        target,
        "query result:\n    let last:\n        capture lhs\n        from rhs\n"
        "        where rhs.key == lhs.key\n        select:\n            id\n"
        "        order by:\n            id desc\n        limit 1\n"
        "    from lhs\n    select:\n        a = lhs.id\n        k = scalar last.id\n",
        policy="bind_safe_literals",
    )
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(item["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    expected = api_bytes(tmp_path, item)
    code, out, err = run(argv(root, target, kind="query", literal_policy="bind-safe"))
    assert (out, err) == (expected, "")
    if target == "postgres":
        document = json.loads(out)
        assert (code, document["status"]) == (0, "VERIFIED")
        assert document["sql"].count(' ORDER BY "t0"."c1" DESC LIMIT 1) AS "e0")') == 1
        return
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
    lines = (root / "main.pietto").read_text(encoding="utf-8").splitlines()
    line = lines.index("        k = scalar last.id") + 1
    assert document["diagnostics"] == []
    assert [
        (
            b["code"],
            b["subject"]["detail"],
            b["location"]["line"],
            b["location"]["column"],
        )
        for b in document["blockers"]
    ] == [
        (
            "PIE-B1003",
            "mysql_correlated_order_or_limit_read_not_admitted",
            line,
            13,
        )
    ]


# --- contract read boundary ------------------------------------------------------


@pytest.mark.skipif(not hasattr(os, "mkfifo"), reason="needs os.mkfifo")
@pytest.mark.parametrize("fallback", (False, True))
@pytest.mark.parametrize("target", TARGETS)
def test_contract_read_is_contained_bounded_and_closes_descriptors(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, target: str, fallback: bool
) -> None:
    monkeypatch.setattr(
        path_trust, "_supports_directory_relative_open", lambda: not fallback
    )
    root, item = project(tmp_path, target)
    expected = api_bytes(tmp_path, item)
    outside = tmp_path / "outside.json"
    outside.write_text(item["contract"])
    (root / "sub").mkdir()
    (root / "sub" / "contract.json").write_text(item["contract"])
    os.symlink(outside, root / "link.json")
    os.symlink(root / "sub", root / "linkdir")
    (tmp_path / "escape").mkdir()
    (tmp_path / "escape" / "contract.json").write_text(item["contract"])
    os.symlink(tmp_path / "escape", root / "escape")
    (root / "hard.json").hardlink_to(outside)
    os.mkfifo(root / "fifo.json")
    (root / "dir.json").mkdir()
    read = "emission_contract_read"
    before = open_descriptors()
    for contract, path in (
        (str(outside), None),
        ("../outside.json", None),
        ("./contract.json", None),
        ("sub/../contract.json", None),
        ("sub//contract.json", None),
        ("contract.json/", None),
        ("", None),
        ("link.json", "link.json"),
        ("linkdir/contract.json", "linkdir/contract.json"),
        ("escape/contract.json", "escape/contract.json"),
        ("fifo.json", "fifo.json"),
        ("dir.json", "dir.json"),
        ("absent.json", "absent.json"),
        ("sub", "sub"),
    ):
        code, out, err = run(argv(root, target, emission_contract=contract))
        assert (code, err) == (2, ""), contract
        assert kinds(out) == [(read, path)], contract
        assert str(root) not in out.decode() and str(outside) not in out.decode()
        if contract in {"linkdir/contract.json", "escape/contract.json"}:
            assert failure(out)["cli_errors"][0]["message"] == (
                "Emission contract file could not be opened inside the project root."
            )
    assert open_descriptors() == before
    # A hard link to a regular file inside the root is a regular file.
    assert run(argv(root, target, emission_contract="hard.json")) == (0, expected, "")
    assert run(argv(root, target, emission_contract="sub/contract.json")) == (
        0,
        expected,
        "",
    )
    # The 1 MiB ceiling is inclusive and enforced while reading.
    padded = item["contract"].encode()
    exact = padded + b" " * (MAX_INPUT_BYTES - len(padded))
    (root / "exact.json").write_bytes(exact)
    (root / "over.json").write_bytes(exact + b" ")
    code, out, err = run(argv(root, target, emission_contract="exact.json"))
    assert code == 0 and probe.decode_public(out)["status"] == "VERIFIED"
    code, out, err = run(argv(root, target, emission_contract="over.json"))
    assert kinds(out) == [(read, "over.json")]
    assert str(MAX_INPUT_BYTES) in failure(out)["cli_errors"][0]["message"]
    assert open_descriptors() == before


@pytest.mark.parametrize(
    ("reparse_tag", "admitted"),
    ((JUNCTION_TAG, False), (CLOUD_FILE_TAG, True)),
    ids=("junction", "cloud-file"),
)
def test_contract_parent_name_surrogate_is_not_traversed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, reparse_tag: int, admitted: bool
) -> None:
    """Simulated Windows: a junction parent is refused; other reparse tags are not links."""
    python_route(monkeypatch)
    root, item = project(tmp_path, "postgres")
    (root / "sub").mkdir()
    (root / "sub" / "contract.json").write_text(item["contract"], encoding="utf-8")
    monkeypatch.setattr(path_trust, "_supports_directory_relative_open", lambda: False)
    report_reparse_point(monkeypatch, (root / "sub").resolve(), reparse_tag)

    code, out, err = run(argv(root, "postgres", emission_contract="sub/contract.json"))

    if admitted:
        assert (code, err) == (0, "")
        assert probe.decode_public(out)["status"] == "VERIFIED"
        return
    assert (code, err) == (2, "") and kinds(out) == [
        ("emission_contract_read", "sub/contract.json")
    ]
    assert failure(out)["cli_errors"][0]["message"] == (
        "Emission contract file could not be opened inside the project root."
    )


def test_contract_identity_controls_are_mapped_without_traceback(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Stubbed: the trusted-open primitives are made to report the controls."""
    python_route(monkeypatch)
    root, _ = project(tmp_path, "postgres")
    real = emission_cli._fstat_state
    states: list[Any] = []

    def drifting(descriptor: int) -> Any:
        state = real(descriptor)
        states.append(state)
        if len(states) == 2:
            return type(state)(
                physical_identity=state.physical_identity,
                file_type=state.file_type,
                size=state.size + 1,
                mtime_ns=state.mtime_ns,
                ctime_ns=state.ctime_ns,
            )
        return state

    monkeypatch.setattr(emission_cli, "_fstat_state", drifting)
    document = failure(run(argv(root, "postgres"))[1])
    assert (
        document["cli_errors"][0]["message"]
        == "Emission contract file changed while being read."
    )
    monkeypatch.setattr(emission_cli, "_fstat_state", real)
    for error, message in (
        (
            ProjectRootChangedError("x"),
            "Project root identity changed while reading the emission contract.",
        ),
        (
            ProjectIdentityUnavailableError("x"),
            "Project filesystem identity is unavailable.",
        ),
        (
            PermissionError(errno.EACCES, SENTINEL),
            "Emission contract file could not be opened inside the project root.",
        ),
    ):

        def failing(*args: Any, error: Exception = error) -> int:
            raise error

        monkeypatch.setattr(emission_cli, "_open_pinned_file", failing)
        code, out, err = run(argv(root, "postgres"))
        assert (code, err) == (2, "") and kinds(out) == [
            ("emission_contract_read", "contract.json")
        ]
        assert failure(out)["cli_errors"][0]["message"] == message
        assert SENTINEL not in out.decode()


@pytest.mark.parametrize("mutation", ("none", "replace", "size", "mtime"))
def test_fallback_contract_open_race_is_reported_as_changed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, mutation: str
) -> None:
    """Real files: the contract changes between the fallback's inspection and open."""
    python_route(monkeypatch)
    root, _ = project(tmp_path, "postgres")
    fired = mutate_before_fallback_open(monkeypatch, root / "contract.json", mutation)
    code, out, err = run(argv(root, "postgres"))

    assert fired == [True]
    if mutation == "none":
        assert (code, err) == (0, "")
        assert probe.decode_public(out)["status"] == "VERIFIED"
        return
    assert (code, err) == (2, "") and kinds(out) == [
        ("emission_contract_read", "contract.json")
    ]
    assert (
        failure(out)["cli_errors"][0]["message"]
        == "Emission contract file changed while being read."
    )


@pytest.mark.parametrize(
    "ctime_is_comparable",
    (
        False,
        pytest.param(
            True,
            marks=pytest.mark.skipif(
                sys.platform == "win32", reason="Windows ctime is not an identity fact"
            ),
        ),
    ),
)
def test_descriptor_ctime_split_is_tolerated_only_where_ctime_is_not_comparable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, ctime_is_comparable: bool
) -> None:
    """Simulated Windows CPython: os.fstat reports a later st_ctime than os.lstat."""
    python_route(monkeypatch)
    root, _ = project(tmp_path, "postgres")
    contract = os.stat(root / "contract.json")
    monkeypatch.setattr(path_trust, "_supports_directory_relative_open", lambda: False)
    monkeypatch.setattr(path_trust, "_CTIME_IS_COMPARABLE", ctime_is_comparable)
    if not ctime_is_comparable:
        later_descriptor_ctime(monkeypatch)
        code, out, err = run(argv(root, "postgres"))
        assert (code, err) == (0, "")
        assert probe.decode_public(out)["status"] == "VERIFIED"
        return

    later_descriptor_ctime(monkeypatch, only=(contract.st_dev, contract.st_ino))
    code, out, err = run(argv(root, "postgres"))
    assert (code, err) == (2, "") and kinds(out) == [
        ("emission_contract_read", "contract.json")
    ]
    assert (
        failure(out)["cli_errors"][0]["message"]
        == "Emission contract file changed while being read."
    )


# --- strict input and compiler outcomes -------------------------------------------


@pytest.mark.parametrize("target", TARGETS)
def test_strict_contract_input_and_target_agreement(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target)
    contract = json.loads(item["contract"])
    schema = "emission_contract_schema"

    def with_bytes(data: bytes) -> tuple[int, bytes, str]:
        (root / "variant.json").write_bytes(data)
        return run(argv(root, target, emission_contract="variant.json"))

    def encoded(value: Any) -> bytes:
        return json.dumps(value, ensure_ascii=False).encode("utf-8")

    for data in (
        b"\xef\xbb\xbf" + item["contract"].encode(),
        item["contract"].encode()[:-1] + b'"',
        item["contract"].encode() + b" {}",
        b'{"format": 1, "format": "pietto.emission-contract.v1", "target": {}, "sources": [], "environment": []}',
        item["contract"].encode().replace(b'"scan"', '"scán"'.encode("latin-1")),
        encoded({**contract, "extra": 1}),
        encoded({k: v for k, v in contract.items() if k != "environment"}),
        encoded({**contract, "target": {"family": target, "release": " 18.6"}}),
    ):
        code, out, err = with_bytes(data)
        assert (code, err) == (2, ""), data[:40]
        assert {k for k, _ in kinds(out)} == {schema}, data[:40]
    # Bool-as-ordinal and a malformed unused description are rejected even when
    # the selected closure is otherwise complete.
    bad_ordinal = json.loads(item["contract"])
    bad_ordinal["sources"][0]["fields"][0]["ordinal"] = True
    assert kinds(with_bytes(encoded(bad_ordinal))[1]) == [
        ("emission_selector", "sources/0/fields/0/ordinal")
    ]
    unused = json.loads(item["contract"])
    unused["sources"].append(
        {
            **unused["sources"][0],
            "selector": {"module": "main.pietto", "kind": "source", "name": "ghost"},
        }
    )
    assert kinds(with_bytes(encoded(unused))[1]) == [
        ("emission_selector", "sources/1/selector")
    ]
    # A well-formed release outside the allowlist is BLOCKED, never negotiated.
    unsupported = {**contract, "target": {"family": target, "release": "17.0"}}
    code, out, err = with_bytes(encoded(unsupported))
    document = failure(out)
    assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
    assert [b["code"] for b in document["blockers"]] == ["PIE-B1003"]
    # CLI/file target families must agree; neither wins.
    other = "mysql" if target == "postgres" else "postgres"
    arguments = argv(root, target)
    arguments[10] = other
    assert kinds(run(arguments)[1]) == [(schema, "target/family")]
    # A same-scope declaration conflict is a premise conflict, not a repair.
    conflict = json.loads(item["contract"])
    conflict["environment"].append(
        {"key": "client_encoding", "scope": "statement", "value": "LATIN1"}
    )
    code, out, err = with_bytes(encoded(conflict))
    document = failure(out)
    assert code == 1 and {b["code"] for b in document["blockers"]} == {"PIE-B1005"}
    assert document["cli_errors"] == [] and err == ""


@pytest.mark.parametrize("target", TARGETS)
def test_compiler_outcomes_keep_complete_diagnostics_without_candidate_sql(
    tmp_path: Path, target: str
) -> None:
    for case, variant, kind, code in (
        ("K_emission_rejected", "duplicate_selector", "query", 2),
        ("K_emission_rejected", "stale_selector", "query", 2),
        ("L_emission_blocked", "missing_source", "query", 1),
        ("L_emission_blocked", "timestamp_meaning", "query", 0),
        ("L_emission_blocked", "uuid_meaning", "query", 0),
        ("L_emission_blocked", "decimal_mismatch", "query", 1),
        ("V_result_blocked", "hidden_strict_fd", "query", 1),
        ("S_set_boundaries", "limit_zero_operand", "query", 0),
        ("M_named_chain", "table_bag", "table", 0),
        ("S_set_forms", "union_all", "query", 0),
        ("O_result_order", "ordinary_desc", "query", 0),
        ("Z_aggregate_joined", "inner_fanout", "query", 0),
        ("A_window_frame", "rows", "query", 0),
    ):
        root, item = project(tmp_path, target, case, variant, name=f"{case}-{variant}")
        expected = api_bytes(root.parent / f"{case}-{variant}-api", item)
        arguments = argv(root, target, kind=kind)
        if item["policy"] == "bind_safe_literals":
            arguments += ["--literal-policy", "bind-safe"]
        actual, out, err = run(arguments)
        assert (actual, out, err) == (code, expected, ""), (case, variant)
        document = probe.decode_public(out)
        assert document["status"] == (
            "VERIFIED" if code == 0 else probe.expected_status(case, variant, target)
        )
        if document["status"] == "VERIFIED":
            assert (
                document["columns"] and document["requirements"] and document["ranges"]
            )
            assert "blockers" not in document and "cli_errors" not in document
    # MySQL keeps FULL as a typed non-support while PostgreSQL admits it.
    root, item = project(tmp_path, target, "V_join_full", "restricted", name="full")
    code, out, err = run(argv(root, target, kind="query"))
    assert out == api_bytes(root.parent / "full-api", item)
    assert code == (0 if target == "postgres" else 1)
    # A whole-project parse or semantic ERROR blocks emission with every
    # diagnostic in order and no cli_errors. A cross-family comparison is such
    # an ERROR rather than an emission blocker, also for a sibling declaration.
    for name, body, prefix in (
        ("parse", "table result:\n    from rows\n    select\n        id\n", "PIE-P"),
        (
            "semantic",
            "table result:\n    from rows\n    select:\n        missing\n",
            "PIE-S",
        ),
        (
            "comparison",
            'table result:\n    from rows\n    where id == "x"\n    select:\n        id\n',
            "PIE-S2105",
        ),
        (
            "sibling_comparison",
            "table result:\n    from rows\n    select:\n        id\n"
            'query other:\n    from rows\n    where id == "x"\n    select:\n        id\n',
            "PIE-S2105",
        ),
        # A declaration error blocks emission as it fails a check.
        (
            "sibling_declaration",
            "table result:\n    from rows\n    select:\n        id\n"
            "constraint other(x: Int) -> Int:\n    return x > 0\n",
            "PIE-S2401",
        ),
        # A sibling's header beside a table-function let stays unadmitted.
        (
            "unadmitted_sibling_header_beside_table_function",
            "table result:\n    from rows\n    select:\n        id\n"
            "query other(k: Int):\n    let l:\n"
            "        from generate_series(1, 3, 1) as n\n"
            "        select:\n            n\n    from l\n    select:\n        n\n",
            "PIE-S2346",
        ),
    ):
        root, item = project(tmp_path, target, name=name)
        source = (root / "main.pietto").read_text().split("table result:", 1)[0]
        (root / "main.pietto").write_text(source + body)
        code, out, err = run(argv(root, target))
        document = failure(out)
        assert (code, document["status"], document["cli_errors"]) == (1, "BLOCKED", [])
        assert document["diagnostics"] and all(
            d["code"].startswith(prefix) and d["severity"] == "error"
            for d in document["diagnostics"]
        )
        if prefix in ("PIE-S2105", "PIE-S2346", "PIE-S2401"):
            assert len(document["diagnostics"]) == 1
        assert probe.decode_public(out)["blockers"] == []
        code, out, err = run(argv(root, target, format="text"))
        assert (code, out) == (1, b"")
        assert err.startswith("pietto.sql-emission.v1 BLOCKED\n") and prefix in err


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("stage", ["semantics", "def", "planning"])
def test_the_recursion_limit_blocks_emission_with_one_diagnostic(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, target: str, stage: str
) -> None:
    # A WHERE of 3,000 conditions used to raise RecursionError out of emit-sql;
    # planning or emitting a shallower one may exhaust the limit first, and
    # is reported over the selected module even beside a module that nests
    # deeper but is neither planned nor emitted. Def calls count as inlined.
    python_route(monkeypatch)
    root, _ = project(tmp_path, target)
    source = (root / "main.pietto").read_text().split("table result:", 1)[0]
    if stage == "semantics":
        condition = " and ".join(["id == 1"] * 3000)
    elif stage == "def":
        source = "def one(x: Int) -> Bool | None: return x == 1\n" + source
        condition = " and ".join(["one(id)"] * 3000)
    else:
        condition = "id == 1"
        (root / "a.pietto").write_text(
            source
            + "table other:\n    from rows\n"
            + f"    where {' and '.join(['id == 1'] * 50)}\n"
            + "    select:\n        id\n"
        )

        def exhausted(*args: object, **kwargs: object) -> object:
            del args, kwargs
            raise RecursionError

        monkeypatch.setattr(emission_cli, "build_project_sql_plan", exhausted)
    (root / "main.pietto").write_text(
        source
        + f"table result:\n    from rows\n    where {condition}\n"
        + "    select:\n        id\n"
    )

    code, out, err = run(argv(root, target))

    document = failure(out)
    assert (code, err, document["status"], document["cli_errors"]) == (
        1,
        "",
        "BLOCKED",
        [],
    )
    assert probe.decode_public(out)["blockers"] == []
    assert document["diagnostics"] == [
        {
            "code": "PIE-S2006",
            "severity": "error",
            "message": "Semantic analysis recursion limit exceeded while "
            "processing source.",
            "location": {
                "path": "main.pietto",
                "line": 1,
                "column": 1,
                "end_line": 13 if stage == "def" else 12,
                "end_column": 11,
            },
            "suggestion": None,
        }
    ]
    code, out, err = run(argv(root, target, format="text"))
    assert (code, out, err) == (
        1,
        b"",
        "pietto.sql-emission.v1 BLOCKED\nmain.pietto:1:1 PIE-S2006 error: "
        "Semantic analysis recursion limit exceeded while processing source.\n",
    )


@pytest.mark.parametrize("target", TARGETS)
def test_c03_fixed_values_preserve_and_bind_safe(tmp_path: Path, target: str) -> None:
    documents = {}
    for variant, policy in (
        ("table_preserve", "preserve"),
        ("table_bind", "bind-safe"),
    ):
        root, item = project(tmp_path, target, "R_fixed_direct", variant, name=variant)
        expected = api_bytes(root.parent / f"{variant}-api", item)
        code, out, err = run(argv(root, target, literal_policy=policy))
        assert (code, out, err) == (0, expected, "")
        documents[policy] = probe.decode_public(out)
    preserve, bind = documents["preserve"], documents["bind-safe"]
    assert preserve["parameter_uses"] == [] and bind["parameter_uses"]
    values = [(v["tag"], v["value"]) for v in bind["fixed_values"]]
    assert ("Int", "9007199254740993") in values
    assert ("Bool", True) in values and ("Bool", False) in values
    # Equal values keep their own positional slots; nothing is deduplicated.
    assert values.count(("Int", "17")) == 2 and values.count(("Int", "2")) == 2
    # The authored sign is unary SQL structure, never folded into the value:
    # +0.0 and -0.0 both transport the positive-zero binary64 payload.
    assert values.count(("Float", (0.0).hex())) == 2
    assert ("Float", (-0.0).hex()) not in values
    assert ("Float", (1.5).hex()) in values and ("Float", (-1.5).hex()) not in values
    assert bind["sql"].count("(-") == 3 and bind["sql"].count("(+") == 2
    assert preserve["sql"].count("(-") == 3 and preserve["sql"].count("(+") == 2
    assert ("Text", "雪e\u0301😀") in values and ("Text", "? %s $1") in values
    assert all(type(value) is str for tag, value in values if tag != "Bool")
    sql = bind["sql"].encode("utf-8")
    for use in bind["parameter_uses"]:
        token = sql[use["range"]["start"] : use["range"]["end"]].decode("utf-8")
        assert token == (
            "$" + str(use["server_index"]) if target == "postgres" else "?"
        )
    if target == "mysql":
        assert [u["server_index"] for u in bind["parameter_uses"]] == list(
            range(1, len(bind["parameter_uses"]) + 1)
        )
    assert (
        "9007199254740993" in preserve["sql"] and "9007199254740993" not in bind["sql"]
    )
    # The large Int is exact in the decoded native arguments, never a float.
    assert 9007199254740993 in probe.decoded_arguments(bind)
    # Text presentation carries the same tagged records and the complete SQL.
    root, item = project(tmp_path, target, "R_fixed_direct", "table_bind", name="text")
    code, out, err = run(argv(root, target, literal_policy="bind-safe", format="text"))
    text = out.decode("utf-8")
    assert (code, err) == (0, "") and text.startswith(
        "pietto.sql-emission.v1 VERIFIED\n"
    )
    assert "\nsql:\n" + bind["sql"] + "\nend sql\n" in text
    assert f"fixed_values ({len(bind['fixed_values'])}):\n" in text
    assert f"parameter_uses ({len(bind['parameter_uses'])}):\n" in text
    for record in bind["fixed_values"]:
        assert (
            "  "
            + json.dumps(
                record, ensure_ascii=False, sort_keys=True, separators=(",", ":")
            )
            + "\n"
            in text
        )
    assert "literal_policy: bind_safe_literals\n" in text
    assert (
        "contract: "
        + json.dumps(
            json.loads(item["contract"]),
            ensure_ascii=False,
            sort_keys=True,
            separators=(",", ":"),
        )
        + "\n"
        in text
    )
    assert f"columns ({len(bind['columns'])}):\n" in text
    assert f"requirements ({len(bind['requirements'])}):\n" in text
    assert f"ranges ({len(bind['ranges'])}):\n" in text
    assert text.endswith("diagnostics (0):\n")


# --- channels, privacy and files -------------------------------------------------


@pytest.mark.skipif(sys.platform == "win32", reason="needs control characters in names")
def test_verified_text_escapes_controls_in_paths_and_canonical_records(
    tmp_path: Path,
) -> None:
    root, item = project(tmp_path, "postgres")
    # ESC, DEL, C1 CSI and RIGHT-TO-LEFT OVERRIDE in the module file name.
    module = "m\x1b[31m\x7f\u009b\u202e.pietto"
    (root / "main.pietto").rename(root / module)
    (root / "contract.json").write_text(
        item["contract"].replace('"main.pietto"', json.dumps(module))
    )
    arguments = argv(root, "postgres")
    arguments[arguments.index("main.pietto")] = module

    code, out, err = run(arguments + ["--format", "text"])
    text = out.decode("utf-8")
    assert (code, err) == (0, "")
    assert not any(control in text for control in "\x1b\x7f\u009b\u202e")
    lines = text.splitlines()
    assert "owner: m\\x1b[31m\\x7f\\u009b\\u202e.pietto table result" in lines
    # Every canonical record line still decodes to the JSON document's values.
    document = probe.decode_public(run(arguments)[1])
    request = document["request"]
    start = lines.index(f"sources ({len(request['sources'])}):") + 1
    sources = lines[start : start + len(request["sources"])]
    assert [json.loads(line) for line in sources] == request["sources"]
    contract = next(line for line in lines if line.startswith("contract: "))
    assert json.loads(contract.removeprefix("contract: ")) == request["contract"]
    assert [source["module"] for source in request["sources"]] == [module]
    assert "\\u001b[31m\\u007f\\u009b\\u202e.pietto" in sources[0]


@pytest.mark.parametrize("target", TARGETS)
def test_failure_messages_never_echo_roots_or_raw_input(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, name=SENTINEL)
    (root / "contract.json").write_text('{"format": "' + SENTINEL + '"')
    code, out, err = run(argv(root, target))
    assert code == 2 and SENTINEL not in out.decode() and err == ""
    code, out, err = run(argv(root, target, format="text"))
    assert (code, out) == (2, b"") and SENTINEL not in err
    assert err.startswith(
        "pietto.sql-emission.v1 INPUT_REJECTED\nerror emission_contract_schema:"
    )
    code, out, err = run(argv(tmp_path / ("nope-" + SENTINEL), target))
    assert code == 2 and SENTINEL not in out.decode()
    # Control characters in a source diagnostic are escaped in text presentation.
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    (root / "main.pietto").write_text(
        (root / "main.pietto").read_text(encoding="utf-8") + "table \x1b[31mbad:\n",
        encoding="utf-8",
    )
    code, out, err = run(argv(root, target, format="text"))
    assert code == 1 and "\x1b" not in err and "\\x1b" in err
    # So are C1 controls (CSI here) and bidi controls (RIGHT-TO-LEFT OVERRIDE).
    source = (root / "main.pietto").read_text(encoding="utf-8")
    for control in ("\u009b", "\u202e"):
        (root / "main.pietto").write_text(
            source.replace("\x1b[31m", control), encoding="utf-8"
        )
        code, out, err = run(argv(root, target, format="text"))
        assert code == 1 and control not in err
        assert f"Unexpected '\\u{ord(control):04x}'" in err


def test_a_diagnostic_without_a_path_has_no_location_in_text(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    python_route(monkeypatch)
    root, _ = project(tmp_path, "postgres")
    main = root / "main.pietto"
    main.write_text(main.read_text(encoding="utf-8") + "table bad:\n")
    pathless = Diagnostic(
        code="PIE-S2338",
        severity=Severity.ERROR,
        message="Invalid single-match request: x.",
        location=SourceLocation(path=None, line=1, column=1),
    )
    parse = emission_cli.check_project_parse_only

    def with_pathless(root: Path) -> Any:
        parsed = parse(root)
        return replace(parsed, diagnostics=(*parsed.diagnostics, pathless))

    monkeypatch.setattr(emission_cli, "check_project_parse_only", with_pathless)
    code, out, _ = run(argv(root, "postgres"))
    located = [d["location"] for d in failure(out)["diagnostics"]]
    assert code == 1 and [place["path"] for place in located] == ["main.pietto", None]
    code, out, err = run(argv(root, "postgres", format="text"))
    head, first, *rest = err.splitlines()
    assert (code, out, head) == (1, b"", "pietto.sql-emission.v1 BLOCKED")
    assert first.startswith(
        f"main.pietto:{located[0]['line']}:{located[0]['column']} PIE-"
    )
    assert rest == ["PIE-S2338 error: Invalid single-match request: x."]


@pytest.mark.parametrize("target", TARGETS)
def test_output_file_is_the_exact_artifact_and_replacement_is_atomic(
    tmp_path: Path, target: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    root, item = project(tmp_path, target)
    expected = api_bytes(tmp_path, item)
    elsewhere = tmp_path / "cwd"
    elsewhere.mkdir()
    monkeypatch.chdir(elsewhere)
    # Ordinary cwd-relative output interpretation, not project containment.
    code, out, err = run(argv(root, target, output="out/artifact.json"))
    assert code == 2 and kinds(out) == [("output_path", None)]
    (elsewhere / "out").mkdir()
    code, out, err = run(argv(root, target, output="out/artifact.json"))
    assert (code, out, err) == (0, expected, "")
    assert (elsewhere / "out" / "artifact.json").read_bytes() == expected
    assert (
        probe.decode_public((elsewhere / "out" / "artifact.json").read_bytes())[
            "status"
        ]
        == "VERIFIED"
    )
    assert sorted(p.name for p in (elsewhere / "out").iterdir()) == ["artifact.json"]
    # Existing destination is replaced; text stdout with the JSON file.
    existing = tmp_path / "existing.json"
    existing.write_bytes(b"stale")
    code, out, err = run(argv(root, target, format="text", output=str(existing)))
    assert (code, err) == (0, "") and out.startswith(
        b"pietto.sql-emission.v1 VERIFIED\n"
    )
    assert existing.read_bytes() == expected
    assert not tuple(tmp_path.glob("*.tmp"))
    # Only VERIFIED publishes: a failure leaves an existing destination unchanged.
    existing.write_bytes(b"stale")
    arguments = argv(root, target, kind="query", output=str(existing))
    assert run(arguments)[0] == 2 and existing.read_bytes() == b"stale"
    absent = tmp_path / "absent.json"
    arguments = argv(root, target, kind="query", output=str(absent))
    assert run(arguments)[0] == 2 and not absent.exists()
    # Unsuitable destinations are rejected before compilation or mutation.
    (tmp_path / "dir.json").mkdir()
    os.symlink(existing, tmp_path / "link.json")
    for destination in (
        tmp_path / "dir.json",
        tmp_path / "link.json",
        tmp_path / "missing" / "x.json",
    ):
        code, out, err = run(argv(root, target, output=str(destination)))
        assert code == 2 and kinds(out) == [("output_path", None)]
    assert existing.read_bytes() == b"stale"


@pytest.mark.skipif(
    sys.platform == "win32", reason="needs POSIX directory permissions and names"
)
@pytest.mark.parametrize("presentation", ["json", "text"])
@pytest.mark.parametrize(
    "case", ["unsearchable-parent", "link-loop-parent", "name-too-long"]
)
def test_an_uninspectable_destination_is_an_output_write_error(
    tmp_path: Path, case: str, presentation: str
) -> None:
    root, _ = project(tmp_path, "postgres")
    locked = tmp_path / "locked"
    if case == "unsearchable-parent":
        if os.geteuid() == 0:
            pytest.skip("needs POSIX directory permissions that bind the user")
        locked.mkdir()
        locked.chmod(0)
        destination = locked / "artifact.json"
    elif case == "link-loop-parent":
        os.symlink(tmp_path / "loop-b", tmp_path / "loop-a")
        os.symlink(tmp_path / "loop-a", tmp_path / "loop-b")
        destination = tmp_path / "loop-a" / "artifact.json"
    else:
        longest = os.pathconf(tmp_path, "PC_NAME_MAX")
        destination = tmp_path / f"{'a' * (longest + 1 - len('.json'))}.json"
    arguments = argv(root, "postgres", output=str(destination))
    if presentation == "text":
        arguments += ["--format", "text"]
    try:
        code, out, err = run(arguments)
    finally:
        if locked.exists():
            locked.chmod(0o700)
    if presentation == "json":
        assert (code, err) == (2, "")
        assert [(e["kind"], e["message"]) for e in failure(out)["cli_errors"]] == [
            ("output_write", "Output file could not be written.")
        ]
    else:
        assert (code, out) == (2, b"")
        assert err.startswith(
            "pietto.sql-emission.v1 INPUT_REJECTED\n"
            "error output_write: Output file could not be written.\n"
        )
    assert not tuple(tmp_path.rglob("*.tmp"))


@pytest.mark.skipif(
    sys.platform == "win32", reason="Windows limits the whole path, not one name"
)
def test_output_file_accepts_the_longest_file_name_the_os_accepts(
    tmp_path: Path,
) -> None:
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    longest = os.pathconf(tmp_path, "PC_NAME_MAX")
    output = tmp_path / f"{'a' * (longest - len('.json'))}.json"
    assert run(argv(root, "postgres", output=str(output))) == (0, expected, "")
    assert output.read_bytes() == expected
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX permission bits")
def test_output_file_mode_follows_the_umask_and_a_replaced_file_keeps_its_bits(
    tmp_path: Path,
) -> None:
    if sys.platform == "linux":
        # A default ACL a shared base directory passes on would override the
        # umask and mask the group bits of every new file.
        for name in ("system.posix_acl_default", "system.posix_acl_access"):
            try:
                os.removexattr(tmp_path, name)
            except OSError as error:
                if error.errno not in {errno.ENODATA, errno.ENOTSUP, errno.EOPNOTSUPP}:
                    raise
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    # A new file gets 0o666 less the umask; a replaced file keeps its own bits,
    # neither narrowed by the umask nor widened to it (only its owner bits
    # elsewhere than on Linux).
    cases = ((0o022, None, 0o644), (0o077, None, 0o600))
    cases += ((0o077, 0o664, 0o664 if sys.platform == "linux" else 0o600),)
    cases += ((0o022, 0o600, 0o600),)
    for umask, existing, mode in cases:
        output = tmp_path / f"artifact-{umask:03o}-{existing}.json"
        if existing is not None:
            output.write_bytes(b"stale")
            output.chmod(existing)
        previous = os.umask(umask)
        try:
            result = run(argv(root, "postgres", output=str(output)))
        finally:
            os.umask(previous)
        assert result == (0, expected, "")
        assert output.read_bytes() == expected
        assert stat.S_IMODE(output.stat().st_mode) == mode, (umask, existing)
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX owners")
@pytest.mark.parametrize("presentation", ["json", "text"])
def test_another_users_destination_is_refused_as_an_output_write_error(
    tmp_path: Path, presentation: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    python_route(monkeypatch)
    root, _ = project(tmp_path, "postgres")
    output = tmp_path / "artifact.json"
    output.write_bytes(b"stale")
    before = output.stat()
    # The command runs as a user who is neither the file's owner nor root.
    monkeypatch.setattr(os, "geteuid", lambda: before.st_uid + 1)
    arguments = argv(root, "postgres", output=str(output))
    if presentation == "text":
        arguments += ["--format", "text"]
    code, out, err = run(arguments)
    if presentation == "json":
        assert (code, err) == (2, "")
        assert out == (
            b'{"artifact":null,"blockers":[],"cli_errors":[{"kind":"output_write",'
            b'"message":"Output file belongs to another user.","path":null}],'
            b'"diagnostics":[],"format":"pietto.sql-emission.v1",'
            b'"status":"INPUT_REJECTED"}\n'
        )
    else:
        assert (code, out, err) == (
            2,
            b"",
            "pietto.sql-emission.v1 INPUT_REJECTED\n"
            "error output_write: Output file belongs to another user.\n",
        )
    assert output.read_bytes() == b"stale"
    after = output.stat()
    assert (after.st_mode, after.st_ino) == (before.st_mode, before.st_ino)
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.parametrize("presentation", ["json", "text"])
def test_a_destination_whose_state_cannot_be_read_is_never_replaced(
    tmp_path: Path, presentation: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    python_route(monkeypatch)
    root, _ = project(tmp_path, "postgres")
    output = tmp_path / "artifact.json"
    output.write_bytes(b"stale")
    before = output.stat()
    real_stat = os.stat

    def stat_failing_for_output(
        target: Any, *arguments: Any, **keywords: Any
    ) -> os.stat_result:
        # Only a missing entry shows a destination absent; this one is there.
        if str(target) == str(output):
            raise OSError(errno.EIO, "state could not be read")
        return real_stat(target, *arguments, **keywords)

    monkeypatch.setattr(os, "stat", stat_failing_for_output)
    arguments = argv(root, "postgres", output=str(output))
    if presentation == "text":
        arguments += ["--format", "text"]
    code, out, err = run(arguments)
    if presentation == "json":
        assert (code, err) == (2, "")
        assert out == (
            b'{"artifact":null,"blockers":[],"cli_errors":[{"kind":"output_write",'
            b'"message":"Output file could not be written.","path":null}],'
            b'"diagnostics":[],"format":"pietto.sql-emission.v1",'
            b'"status":"INPUT_REJECTED"}\n'
        )
    else:
        assert (code, out, err) == (
            2,
            b"",
            "pietto.sql-emission.v1 INPUT_REJECTED\n"
            "error output_write: Output file could not be written.\n",
        )
    assert output.read_bytes() == b"stale"
    after = real_stat(output)
    assert (after.st_mode, after.st_ino) == (before.st_mode, before.st_ino)
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.parametrize("presentation", ["json", "text"])
def test_a_read_only_destination_is_refused_as_an_output_write_error(
    tmp_path: Path, presentation: str
) -> None:
    root, _ = project(tmp_path, "postgres")
    output = tmp_path / "artifact.json"
    output.write_bytes(b"stale")
    output.chmod(0o444)
    if os.access(output, os.W_OK):
        pytest.skip("this user may write a read-only file")
    before = output.stat()
    arguments = argv(root, "postgres", output=str(output))
    if presentation == "text":
        arguments += ["--format", "text"]
    code, out, err = run(arguments)
    if presentation == "json":
        assert (code, err) == (2, "")
        assert out == (
            b'{"artifact":null,"blockers":[],"cli_errors":[{"kind":"output_write",'
            b'"message":"Output file is read-only.","path":null}],"diagnostics":[],'
            b'"format":"pietto.sql-emission.v1","status":"INPUT_REJECTED"}\n'
        )
        assert failure(out)["status"] == "INPUT_REJECTED"
    else:
        assert (code, out, err) == (
            2,
            b"",
            "pietto.sql-emission.v1 INPUT_REJECTED\n"
            "error output_write: Output file is read-only.\n",
        )
    assert output.read_bytes() == b"stale"
    after = output.stat()
    assert (after.st_mode, after.st_ino) == (before.st_mode, before.st_ino)
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.parametrize("target", TARGETS)
def test_protected_inputs_and_their_aliases_are_never_replaced(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "N_imported_chain", "bag")
    (root / "unrelated.pietto").write_text(
        "shape Extra:\n    id: Int\n", encoding="utf-8"
    )
    os.symlink(root, tmp_path / "alias")
    (tmp_path / "hard-main.pietto").hardlink_to(root / "main.pietto")
    (tmp_path / "hard-contract.json").hardlink_to(root / "contract.json")
    (tmp_path / "hard-config.toml").hardlink_to(root / "pietto.toml")
    protected = [
        root / "pietto.toml",
        root / "main.pietto",
        root / "a.pietto",
        root / "b.pietto",
        root / "unrelated.pietto",
        root / "contract.json",
        tmp_path / "hard-main.pietto",
        tmp_path / "hard-contract.json",
        tmp_path / "hard-config.toml",
        tmp_path / "alias" / "pietto.toml",
        tmp_path / "alias" / "a.pietto",
        tmp_path / "alias" / "contract.json",
        tmp_path / "project" / ".." / "project" / "b.pietto",
        Path(os.path.relpath(root / "main.pietto")),
    ]
    facts = {path: (path.read_bytes(), os.stat(path).st_ino) for path in protected}
    for destination in protected:
        code, out, err = run(argv(root, target, kind="query", output=str(destination)))
        assert (code, err) == (2, ""), destination
        assert kinds(out) == [("output_path", None)], destination
        assert (
            "differ from the project configuration"
            in failure(out)["cli_errors"][0]["message"]
        )
    assert {
        path: (path.read_bytes(), os.stat(path).st_ino) for path in protected
    } == facts
    # A different file with the same spelling elsewhere is not protected.
    other = tmp_path / "other"
    other.mkdir()
    code, out, err = run(
        argv(root, target, kind="query", output=str(other / "main.pietto"))
    )
    assert code == 0 and (other / "main.pietto").read_bytes() == out


def test_injected_file_faults_preserve_destinations_and_report_honestly(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Stubbed I/O faults: creation, write, replacement and cleanup failures."""
    python_route(monkeypatch)
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    existing = tmp_path / "existing.json"
    absent = tmp_path / "absent.json"

    def check(destination: Path, before: bytes | None, messages: list[str]) -> None:
        code, out, err = run(argv(root, "postgres", output=str(destination)))
        assert (code, err) == (2, "")
        document = failure(out)
        assert [e["kind"] for e in document["cli_errors"]] == ["output_write"] * len(
            messages
        )
        assert [e["message"] for e in document["cli_errors"]] == messages
        assert (
            destination.read_bytes() if before is not None else not destination.exists()
        ) == (before if before is not None else True)
        assert not [p for p in tmp_path.iterdir() if p.name.endswith(".tmp")]

    real_open_replacement = emission_cli.open_replacement

    def failing_creation(output: Path) -> Any:
        raise OSError(errno.ENOSPC, SENTINEL)

    written = "Output file could not be written."
    cleanup = "Temporary output file could not be removed."
    existing.write_bytes(b"stale")
    monkeypatch.setattr(emission_cli, "open_replacement", failing_creation)
    check(existing, b"stale", [written])
    check(absent, None, [written])

    class FailingWrite:
        def __init__(self, handle: Any) -> None:
            self.handle = handle

        def __enter__(self) -> "FailingWrite":
            return self

        def __exit__(self, *exc: Any) -> None:
            self.handle.close()

        def write(self, data: bytes) -> int:
            raise OSError(errno.EIO, SENTINEL)

    def failing_write(output: Path) -> tuple[FailingWrite, Path]:
        handle, temporary = real_open_replacement(output)
        return FailingWrite(handle), temporary

    monkeypatch.setattr(emission_cli, "open_replacement", failing_write)
    check(existing, b"stale", [written])
    monkeypatch.setattr(emission_cli, "open_replacement", real_open_replacement)

    def failing_replace(source: Any, destination: Any) -> None:
        raise OSError(errno.EXDEV, SENTINEL)

    real_replace = os.replace
    monkeypatch.setattr(emission_cli.os, "replace", failing_replace)
    check(existing, b"stale", [written])
    check(absent, None, [written])
    real_unlink = Path.unlink

    def failing_unlink(self: Path, missing_ok: bool = False) -> None:
        raise OSError(errno.EPERM, SENTINEL)

    monkeypatch.setattr(Path, "unlink", failing_unlink)
    code, out, err = run(argv(root, "postgres", output=str(existing)))
    assert code == 2 and [e["message"] for e in failure(out)["cli_errors"]] == [
        written,
        cleanup,
    ]
    assert existing.read_bytes() == b"stale" and SENTINEL not in out.decode()
    monkeypatch.setattr(Path, "unlink", real_unlink)
    leftovers = tuple(tmp_path.glob("*.tmp"))
    assert len(leftovers) == 1  # the temporary file whose removal failed
    leftovers[0].unlink()
    monkeypatch.setattr(emission_cli.os, "replace", real_replace)
    assert run(argv(root, "postgres", output=str(existing))) == (0, expected, "")
    assert existing.read_bytes() == expected


def test_a_refused_temporary_file_open_leaves_nothing_to_remove(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Stubbed fault: an audit hook refuses the open of the temporary file.

    Python audits an open before the file is created, so even a removal the
    file system would refuse has nothing left to remove or report.
    """
    python_route(monkeypatch)
    root, _ = project(tmp_path, "postgres")
    existing = tmp_path / "existing.json"
    existing.write_bytes(b"stale")

    def refuse(*args: Any, **kwargs: Any) -> Any:
        raise PermissionError(errno.EACCES, SENTINEL)

    monkeypatch.setattr(output_file, "open", refuse, raising=False)
    monkeypatch.setattr(os, "unlink", refuse)
    monkeypatch.setattr(Path, "unlink", refuse)
    code, out, err = run(argv(root, "postgres", output=str(existing)))

    assert (code, err) == (2, "")
    assert [(e["kind"], e["message"]) for e in failure(out)["cli_errors"]] == [
        ("output_write", "Output file could not be written.")
    ]
    assert existing.read_bytes() == b"stale" and SENTINEL not in out.decode()
    assert not tuple(tmp_path.glob("*.tmp"))


def test_stdout_failure_is_not_success_and_never_rolls_back_a_replaced_file(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Stubbed stream fault: the write/flush of the presentation fails."""
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    destination = tmp_path / "artifact.json"

    class BrokenBuffer:
        def write(self, data: bytes) -> int:
            raise OSError(errno.EPIPE, "broken pipe")

    class BrokenStdout:
        buffer = BrokenBuffer()

        def write(self, text: str) -> int:
            raise OSError(errno.EPIPE, "broken pipe")

        def flush(self) -> None:
            return None

    err = io.StringIO()
    monkeypatch.setattr(sys, "stdout", BrokenStdout())
    with contextlib.redirect_stderr(err):
        code = cli.main(argv(root, "postgres", output=str(destination)))
    assert code == 2 and destination.read_bytes() == expected
    assert err.getvalue() == (
        "pietto emit-sql: error: standard output could not be written;"
        " the replaced artifact file is kept\n"
    )
    err = io.StringIO()
    with contextlib.redirect_stderr(err):
        code = cli.main(argv(root, "postgres"))
    assert code == 2 and err.getvalue() == (
        "pietto emit-sql: error: standard output could not be written\n"
    )

    # A closed descriptor 1 leaves sys.stdout None, and a stream may fail only
    # in every flush: each is the same failure, reported exactly once.
    class FullStdout(io.StringIO):
        def flush(self) -> None:
            raise OSError(errno.ENOSPC, "no space")

    for stdout in (None, FullStdout()):
        monkeypatch.setattr(sys, "stdout", stdout)
        for arguments in (argv(root, "postgres"), argv(root, "postgres") + ["--help"]):
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                code = cli.main(arguments)
            assert code == 2 and err.getvalue() == (
                "pietto emit-sql: error: standard output could not be written\n"
            )
    # A stream without a binary buffer still receives the exact UTF-8 text.
    plain = io.StringIO()
    monkeypatch.setattr(sys, "stdout", plain)
    assert cli.main(argv(root, "postgres")) == 0
    assert plain.getvalue().encode("utf-8") == expected


def test_invalid_runtime_outcome_cannot_publish_a_success_file(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Injected: a VERIFIED-labelled outcome without its artifact reaches the serializer."""
    python_route(monkeypatch)
    root, _ = project(tmp_path, "postgres")
    destination = tmp_path / "artifact.json"
    monkeypatch.setattr(
        emission_cli,
        "realize_project_sql",
        lambda prepared: EmissionOutcome(
            "VERIFIED", prepared.verification.completed.diagnostics, None
        ),
    )
    code, out, err = run(argv(root, "postgres", output=str(destination)))
    document = failure(out)
    assert (code, err, document["status"]) == (1, "", "BLOCKED")
    assert [(b["code"], b["reason"]) for b in document["blockers"]] == [
        ("PIE-B1008", "ARTIFACT_INTEGRITY")
    ]
    assert not destination.exists()


@pytest.mark.parametrize("target", TARGETS)
def test_independent_decoder_refuses_corrupted_console_output(
    tmp_path: Path, target: str
) -> None:
    root, item = project(tmp_path, target, "R_fixed_direct", "table_bind")
    code, out, err = run(argv(root, target, literal_policy="bind-safe"))
    document = json.loads(out)

    def corrupted(**changes: Any) -> bytes:
        value = json.loads(out)
        for key, change in changes.items():
            value[key] = change(value[key])
        return json.dumps(value, ensure_ascii=False).encode("utf-8")

    for data in (
        corrupted(sql=lambda s: s.replace("SELECT", "DELETE", 1)),
        corrupted(sql=lambda s: s + " "),
        corrupted(fixed_values=lambda v: []),
        corrupted(fixed_values=lambda v: v[:-1]),
        corrupted(parameter_uses=lambda v: v[1:]),
        corrupted(parameter_uses=lambda v: [{**v[0], "server_index": 99}, *v[1:]]),
        corrupted(ranges=lambda v: [{**v[0], "end": v[0]["end"] + 1}, *v[1:]]),
        corrupted(columns=lambda v: []),
        json.dumps({**json.loads(out), "extra": 1}).encode(),
        b'{"format": "pietto.sql-emission.v1", "status": "INPUT_REJECTED", "artifact": null, "blockers": [], "diagnostics": [], "cli_errors": [{"kind": "surprise", "message": "m", "path": null}]}',
    ):
        with pytest.raises(ValueError):
            probe.decode_public(data)
    assert probe.decode_public(out)["sql"] == document["sql"]


def test_real_subprocess_streams_and_exit_codes(tmp_path: Path) -> None:
    """A genuine child process from an unrelated working directory."""
    root, item = project(tmp_path, "postgres")
    expected = api_bytes(tmp_path, item)
    elsewhere = tmp_path / "cwd"
    elsewhere.mkdir()
    command = [
        sys.executable,
        "-c",
        "from pietto.cli import main; raise SystemExit(main())",
    ]
    env = {
        **os.environ,
        "PYTHONPATH": str(Path(pietto.__file__).resolve().parents[1]),
        "PYTHONIOENCODING": "ascii",
    }
    result = subprocess.run(
        command + argv(root, "postgres", output="artifact.json"),
        cwd=elsewhere,
        env=env,
        capture_output=True,
        check=False,
    )
    assert (result.returncode, result.stderr) == (0, b"")
    assert (
        result.stdout == expected
        and (elsewhere / "artifact.json").read_bytes() == expected
    )
    result = subprocess.run(
        command + argv(root, "postgres", format="text"),
        cwd=elsewhere,
        env=env,
        capture_output=True,
        check=False,
    )
    assert result.returncode == 0 and result.stderr == b""
    assert result.stdout.decode("utf-8").startswith("pietto.sql-emission.v1 VERIFIED\n")
    assert json.loads(expected)["sql"].encode("utf-8") in result.stdout
    result = subprocess.run(
        command + argv(root, "postgres", kind="query", format="text"),
        cwd=elsewhere,
        env=env,
        capture_output=True,
        check=False,
    )
    assert (result.returncode, result.stdout) == (2, b"")
    # stderr is a text stream, so it keeps the platform's newline convention.
    assert result.stderr.startswith(
        b"pietto.sql-emission.v1 INPUT_REJECTED" + os.linesep.encode("ascii")
    )
    result = subprocess.run(
        command + argv(root, "postgres", kind="query"),
        cwd=elsewhere,
        env=env,
        capture_output=True,
        check=False,
    )
    assert (result.returncode, result.stderr) == (2, b"")
    assert kinds(result.stdout) == [("emission_selector", None)]


def test_readme_example_is_copyable_verified_and_shared_with_the_package_smoke(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The documented project, contract and commands run exactly as written."""
    readme = (REPO_ROOT / "README.md").read_text(encoding="utf-8")
    section = readme.split("## Project SQL emission", 1)[1].split("\n## ", 1)[0]
    blocks = dict(
        (language, body)
        for language, body in re.findall(r"```(\w+)\n(.*?)```", section, re.S)
        if language != "bash"
    )
    commands = re.findall(r"```bash\n(.*?)```", section, re.S)
    assert set(blocks) == {"text", "toml", "pietto", "json"} and len(commands) == 2
    smoke = (REPO_ROOT / "scripts/package_smoke.py").read_text(encoding="utf-8")
    assert blocks["pietto"] in smoke and blocks["json"] in smoke
    root = tmp_path / "demo-emit"
    root.mkdir()
    (root / "pietto.toml").write_text(blocks["toml"], encoding="utf-8")
    (root / "main.pietto").write_text(blocks["pietto"], encoding="utf-8")
    (root / "contract.json").write_text(blocks["json"], encoding="utf-8")
    monkeypatch.chdir(tmp_path)
    first, second = (
        shlex.split(command.replace("\\\n", " "))[1:] for command in commands
    )
    assert all(c[0] == "emit-sql" for c in (first, second))
    code, out, err = run(first)
    assert (code, err) == (0, "")
    document = probe.decode_public(out)
    assert document["status"] == "VERIFIED" and document["sql"].startswith("SELECT ")
    assert document["request"]["owner"] == {
        "module": "main.pietto",
        "kind": "table",
        "name": "active_items",
    }
    code, text, err = run(second)
    assert (code, err) == (0, "") and text.startswith(
        b"pietto.sql-emission.v1 VERIFIED\n"
    )
    assert (tmp_path / "active_items.sql-emission.json").read_bytes() == out


# --- precise refusal reasons, places and remedies --------------------------------

REASONS_SOURCE = """shape Item:
    id: Int
    label: Text
    qty: Int
    price: Float
    amount: Decimal(10, 2)
    item_key = unique(id)

source items: Item = postgres.table("fixture.items")

query aggregates:
    from items
    group by qty
    select:
        qty
        a = sum(amount)
        b = count_distinct(price)
        c = max(amount)
        d = avg(amount)

query ratio_group:
    from ranked
    group by pr
    select:
        pr
        n = count()

query renamed:
    from items
    select:
        item = label
    order by item

query arithmetic:
    from items
    select:
        d = qty * 0 + 9223372036854775807 + 1

query plain:
    from items
    select:
        id

table ranked:
    from items
    select:
        pr = percent_rank() window(order by qty)
"""


def _reasons_contract(**changes: Any) -> dict[str, Any]:
    int_range = {"kind": "int_range", "min": "0", "max": "100"}
    representations = {
        "id": {"storage": {"kind": "pg_int8"}, "domain": int_range},
        "label": {
            "storage": {"kind": "pg_text"},
            "domain": {
                "kind": "text",
                "max_characters": 64,
                "encoding": "UTF8",
                "collation": "C",
                "padding": "NO PAD",
            },
        },
        "qty": {"storage": {"kind": "pg_int8"}, "domain": int_range},
        "price": {
            "storage": {"kind": "pg_float8"},
            "domain": {"kind": "finite_float", "format": "binary64"},
        },
        "amount": {
            "storage": {"kind": "pg_numeric", "precision": 10, "scale": 2},
            "domain": {"kind": "decimal", "precision": 10, "scale": 2},
        },
    }
    contract: dict[str, Any] = {
        "format": "pietto.emission-contract.v1",
        "target": {"family": "postgres", "release": "18.6"},
        "sources": [
            {
                "selector": {
                    "module": "main.pietto",
                    "kind": "source",
                    "name": "items",
                },
                "relation": {"namespace": "fixture", "name": "items"},
                "scan": "relation_rows",
                "fields": [
                    {
                        "ordinal": ordinal,
                        "name": name,
                        "column": name,
                        "representation": {**value, "nullable": False},
                    }
                    for ordinal, (name, value) in enumerate(representations.items())
                ],
                "premises": [
                    {"key": "row_domain_matches", "scope": "source", "value": True},
                    {"key": "read_only_object", "scope": "source", "value": True},
                ],
            }
        ],
        "environment": [
            {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
            {
                "key": "operator_environment",
                "scope": "statement",
                "value": "builtin_only",
            },
            {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"},
        ],
    }
    contract.update(changes)
    return contract


def _reasons_project(tmp_path: Path, contract: dict[str, Any]) -> Path:
    root = tmp_path / "reasons"
    root.mkdir(exist_ok=True)
    (root / "pietto.toml").write_text(probe.CONFIG)
    (root / "main.pietto").write_text(REASONS_SOURCE, encoding="utf-8")
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    return root


def _reasons(tmp_path: Path, name: str, contract: dict[str, Any]) -> tuple[int, str]:
    arguments = argv(_reasons_project(tmp_path, contract), "postgres", kind="query")
    arguments[8] = name
    code, out, err = run([*arguments, "--format", "text"])
    assert out == b""
    return code, err


def test_blockers_name_their_own_reason_place_and_remedy(tmp_path: Path) -> None:
    from pietto._project.project_sql_emission_suggestions import blocker_suggestion

    decimal_hint = (
        "  hint: Keep this expression in check/plan, or select a direct field"
        " with a reviewed carrier: the compiler lacks the required proof. Do not"
        " invent a range, meaning or bound in the contract.\n"
    )
    contract = _reasons_contract()
    # Decimal SUM now emits with its checked widened carrier; AVG retains its
    # exact refusal location and remedy, beside accepted extremes and counts.
    assert _reasons(tmp_path, "aggregates", contract) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1004 MISSING_EVIDENCE:"
        f" decimal_aggregate_range_proof_missing (main.pietto:19:9)\n{decimal_hint}",
    )
    # A window distribution result groups on PostgreSQL (E6), as a plain
    # Float field does.
    arguments = argv(_reasons_project(tmp_path, contract), "postgres", kind="query")
    arguments[8] = "ratio_group"
    code, text, err = run([*arguments, "--format", "text"])
    assert (code, err) == (0, "")
    assert text.startswith(b"pietto.sql-emission.v1 VERIFIED\n")
    # A MySQL Float INTERSECT/EXCEPT is refused at its set body; the remedy
    # names the set forms each target reviews.
    assert blocker_suggestion(
        "PIE-B1003", "set_row_equivalence_domain_unsupported", "mysql"
    ) == (
        "Use Int, Bool, Text, Decimal or Float with exact matching carriers. On"
        " MySQL a Float set, a window distribution result included, is limited"
        " to UNION ALL, and Timestamp to UNION ALL/DISTINCT; keep other"
        " unreviewed set carriers in check --project."
    )
    # A plan-stage refusal is at its clause, not the whole declaration.
    assert _reasons(tmp_path, "renamed", contract) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1003 UNSUPPORTED_RULE: order (main.pietto:32:5)\n"
        "  hint: without GROUP BY, a key must be an input field, a restated"
        " selected expression or a selected let name, of a type that orders\n",
    )
    assert _reasons(tmp_path, "arithmetic", contract) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1002 REPRESENTATION: arithmetic_outside_physical_range"
        " (main.pietto:37:9)\n"
        "  hint: every value of this result lies outside a signed 64-bit"
        " integer, so PostgreSQL's checked bigint operation could only fail\n",
    )
    # PostgreSQL's checked bigint `qty + 1` is admitted (Q2): only a range
    # wholly outside signed 64 bits stays refused. MySQL computes every Int
    # operation in signed 64 bits and refuses any result not proved to fit.
    assert blocker_suggestion(
        "PIE-B1002", "arithmetic_outside_physical_range", "mysql"
    ) == (
        "an Int field ranges over its whole storage type; its declared"
        " int_range does not narrow that, so the result must fit a signed"
        " 64-bit integer"
    )
    # Premise and target refusals name the reviewed value to write.
    assert _reasons(
        tmp_path,
        "plain",
        _reasons_contract(
            target={"family": "postgres", "release": "17.0"}, environment=[]
        ),
    ) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1003 UNSUPPORTED_RULE: target_release_not_reviewed\n"
        '  hint: the reviewed postgres release is "18.6"\n'
        "blocker PIE-B1004 MISSING_EVIDENCE: client_encoding_declaration_missing\n"
        '  hint: add {"key":"client_encoding","scope":"statement","value":"UTF8"}'
        ' to "environment"\n',
    )
    # A source mapping that leaves a field out is at the source declaration,
    # related to the missing shape field.
    dropped = _reasons_contract()
    del dropped["sources"][0]["fields"][4]
    code, err = _reasons(tmp_path, "plain", dropped)
    assert (code, err) == (
        1,
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1001 SOURCE_REALIZATION:"
        " complete_ordered_source_schema_required (main.pietto:9:1)\n"
        "  related: main.pietto:6:5\n"
        '  hint: map every field of the source\'s shape once in "fields", in shape'
        " order; related lists the fields left out or out of order\n",
    )
    arguments = argv(tmp_path / "reasons", "postgres", kind="query")
    arguments[8] = "plain"
    blocker = failure(run(arguments)[1])["blockers"][0]
    assert (blocker["location"], blocker["related"]) == (
        {
            "path": "main.pietto",
            "line": 9,
            "column": 1,
            "end_line": 9,
            "end_column": 53,
        },
        [
            {
                "path": "main.pietto",
                "line": 6,
                "column": 5,
                "end_line": 6,
                "end_column": 27,
            }
        ],
    )
    # A JOIN that reads the left-out field is refused at the same source.
    (tmp_path / "reasons" / "main.pietto").write_text(
        REASONS_SOURCE + "\nquery joined:\n    from items\n    let other = items\n"
        "    inner join other on items.id == other.id\n    select:\n"
        "        a = items.id\n",
        encoding="utf-8",
    )
    arguments[8] = "joined"
    assert [
        (blocker["subject"]["detail"], blocker["location"]["line"])
        for blocker in failure(run(arguments)[1])["blockers"]
    ] == [
        ("join_input_source_field_not_bound", 9),
        ("complete_ordered_source_schema_required", 9),
    ]


def test_a_plain_decimal_field_names_the_decimal_type_to_declare(
    tmp_path: Path,
) -> None:
    """The contract's numeric column is matched against the field's own
    precision and scale, which a plain `Decimal` lacks."""

    root = _reasons_project(tmp_path, _reasons_contract())
    plain = REASONS_SOURCE.replace("amount: Decimal(10, 2)", "amount: Decimal")
    (root / "main.pietto").write_text(plain, encoding="utf-8")
    arguments = argv(root, "postgres", kind="query")
    arguments[8] = "plain"
    code, out, err = run([*arguments, "--format", "text"])
    assert (code, out) == (1, b"")
    assert err == (
        "pietto.sql-emission.v1 BLOCKED\n"
        "blocker PIE-B1004 MISSING_EVIDENCE: validated_decimal_parameters_missing"
        " (main.pietto:6:5)\n"
        "  hint: Declare this field, or the type alias it uses, as Decimal(p, s)"
        " with the precision and scale of its column, such as Decimal(12, 2); a"
        " plain Decimal has none to match the contract.\n"
    )
    # What the hint says to write emits.
    (root / "main.pietto").write_text(REASONS_SOURCE, encoding="utf-8")
    assert run(arguments)[0] == 0


def test_selection_and_contract_errors_name_their_fault(tmp_path: Path) -> None:
    root = _reasons_project(tmp_path, _reasons_contract())

    def message(
        *replacements: tuple[int, str],
        contract: str = "contract.json",
        dialect: str = "postgres",
    ) -> str:
        arguments = argv(root, dialect, kind="query", emission_contract=contract)
        arguments[8] = "plain"
        for position, value in replacements:
            arguments[position] = value
        code, out, err = run(arguments)
        document = failure(out)
        assert (code, err, len(document["cli_errors"])) == (2, "", 1)
        error = document["cli_errors"][0]
        return f"{error['kind']} {error['path']}: {error['message']}"

    assert message((4, "models\\main.pietto")) == (
        "emission_selector None: No project module matches --module; project"
        " modules: main.pietto. --module uses / as the separator."
    )
    assert message((6, "table")) == (
        "emission_selector None: main.pietto declares no table named by --name;"
        " its tables: ranked."
    )
    assert message((8, "absent")) == (
        "emission_selector None: main.pietto declares no query named by --name;"
        " its queries: aggregates, arithmetic, plain, ratio_group, renamed."
    )

    def contract_message(data: bytes, dialect: str = "postgres") -> str:
        (root / "variant.json").write_bytes(data)
        return message(contract="variant.json", dialect=dialect)

    contract = _reasons_contract()
    assert contract_message(b"\xef\xbb\xbf" + json.dumps(contract).encode()) == (
        "emission_contract_schema None: Emission contract starts with a UTF-8"
        " byte-order mark; save it as UTF-8 without BOM."
    )
    # The reason is the json module's; this one reads the same on 3.12 and 3.13.
    assert contract_message(b'{"format": 1') == (
        "emission_contract_schema None: Invalid JSON emission input: Expecting"
        " ',' delimiter (line 1, column 13)."
    )
    # Each dialect's reader refuses bytes whose arrays or objects nest deeper
    # than 128 levels outside strings before json reads them, so json's own
    # limit, which differs between interpreters, no longer picks the reason.
    for dialect in ("postgres", "duckdb", "sqlite"):
        assert contract_message(b"[" * 128 + b"x", dialect) == (
            "emission_contract_schema None: Invalid JSON emission input: Expecting"
            " value (line 1, column 129)."
        )
        assert contract_message(b"[" * 127 + b'"\\"[{"x', dialect) == (
            "emission_contract_schema None: Invalid JSON emission input: Expecting"
            " ',' delimiter (line 1, column 134)."
        )
        for deeper in (b"[" * 129 + b"x", b'{"a":' * 129 + b"x", b"[" * 100_000):
            assert contract_message(deeper, dialect) == (
                "emission_contract_schema None: Emission contract nests deeper"
                " than 128 levels."
            )
        # The UTF-8 checks come first: deep bytes that start with a byte-order
        # mark or are not UTF-8 keep those reasons.
        assert contract_message(b"\xef\xbb\xbf" + b"[" * 129, dialect) == (
            "emission_contract_schema None: Emission contract starts with a UTF-8"
            " byte-order mark; save it as UTF-8 without BOM."
        )
        assert contract_message(b"\xff" + b"[" * 129, dialect) == (
            "emission_contract_schema None: Emission contract must be valid UTF-8."
        )
    # Valid UTF-8 JSON whose number overflows, or whose integer is longer
    # than Python reads, names that fault.
    assert contract_message(b'{"format": 1e400}') == (
        "emission_contract_schema None: Emission contract numbers must be finite."
    )
    assert contract_message(b'{"format": ' + b"1" * 5000 + b"}") == (
        "emission_contract_schema None: Invalid JSON emission input: Exceeds the"
        " limit (4300 digits) for integer string conversion: value has 5000"
        " digits."
    )
    # Valid UTF-8 whose escape stands for an unpaired surrogate.
    assert contract_message(b'{"format": "\\ud800"}') == (
        "emission_contract_schema None: Emission contract strings must not hold"
        " a lone surrogate escape (\\uD800-\\uDFFF)."
    )
    assert contract_message(b'{"format": "\xff"}') == (
        "emission_contract_schema None: Emission contract must be valid UTF-8."
    )
    assert contract_message(json.dumps({**contract, "note": 1}).encode()) == (
        "emission_contract_schema None: Invalid emission contract object: 1"
        " unexpected key; expected exactly the keys: format, target, sources,"
        " environment."
    )
    source = contract["sources"][0]
    missing = {
        **contract,
        "sources": [{k: v for k, v in source.items() if k != "scan"}],
    }
    assert contract_message(json.dumps(missing).encode()) == (
        "emission_contract_schema sources/0/scan: Invalid emission contract"
        " object: missing key scan; expected exactly the keys: selector, relation,"
        " scan, fields, premises."
    )
    renamed = json.loads(json.dumps(contract))
    renamed["sources"][0]["fields"][0]["name"] = "ident"
    assert contract_message(json.dumps(renamed).encode()) == (
        "emission_selector sources/0/fields/0/name: Field ordinal 0 must be named id."
    )
    elsewhere = json.loads(json.dumps(contract))
    elsewhere["sources"][0]["selector"]["name"] = "ghost"
    assert contract_message(json.dumps(elsewhere).encode()) == (
        "emission_selector sources/0/selector: main.pietto declares no source of"
        " the selector's name; its sources: items."
    )
    # An empty selector key or another kind names that key and what it takes.
    for key, value, expected in (
        (
            "module",
            "",
            "Source selector module must be a non-empty string; modules with"
            " sources: main.pietto.",
        ),
        ("name", "", "Source selector name must be a non-empty string."),
        ("kind", "table", 'Source selector kind must be "source".'),
    ):
        broken = json.loads(json.dumps(contract))
        broken["sources"][0]["selector"][key] = value
        assert contract_message(json.dumps(broken).encode()) == (
            f"emission_selector sources/0/selector/{key}: {expected}"
        )


def test_wrong_schema_and_empty_root_name_the_next_step(tmp_path: Path) -> None:
    root = _reasons_project(tmp_path, _reasons_contract())
    (root / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    code, out, err = run(argv(root, "postgres", kind="query"))
    assert (code, err) == (2, "") and failure(out)["cli_errors"] == [
        {
            "kind": "config_schema",
            "message": "emit-sql --project needs schema_version = 2 (explicit"
            " modules); this project uses schema_version 1. Set schema_version = 2"
            " and declare the names a file uses from another file with import and"
            " export.",
            "path": "pietto.toml",
        }
    ]
    # An integer too long for tomllib is a configuration error, not a root
    # that could not be pinned.
    (root / "pietto.toml").write_text(f"schema_version = 2\nx = {'9' * 5000}\n")
    code, out, err = run(argv(root, "postgres", kind="query"))
    assert (code, err) == (2, "") and failure(out)["cli_errors"] == [
        {
            "kind": "config_parse",
            "message": "Project configuration TOML is invalid: Exceeds the limit"
            " (4300 digits) for integer string conversion: value has 5000 digits.",
            "path": "pietto.toml",
        }
    ]
    for project_argument in ("--project=", "--project"):
        arguments = argv("", "postgres", kind="query")
        if project_argument == "--project=":
            arguments[1:3] = ["--project="]
        code, out, err = run(arguments)
        assert (code, err) == (2, "") and failure(out)["cli_errors"] == [
            {
                "kind": "usage",
                "message": "argument --project: Project root must be a non-empty path.",
                "path": None,
            }
        ]


@pytest.mark.parametrize("target", TARGETS)
def test_each_public_blocker_suggestion_is_the_text_hint(tmp_path, target):
    root, _ = project(tmp_path, target)
    contract_path = root / "contract.json"
    contract = json.loads(contract_path.read_text())
    contract["environment"] = []
    contract_path.write_text(json.dumps(contract))
    code, data, error = run(argv(root, target))
    assert (code, error) == (1, "")
    blockers = probe.decode_public(data)["blockers"]
    assert blockers and all(blocker["suggestion"] for blocker in blockers)
    code, stdout, text = run(argv(root, target, format="text"))
    assert (code, stdout) == (1, b"")
    assert [
        line.removeprefix("  hint: ")
        for line in text.splitlines()
        if line.startswith("  hint: ")
    ] == [blocker["suggestion"] for blocker in blockers]
    _, batch, _ = run([*argv(root, target), "--all"])
    assert probe.encoded(batch_document(batch)["items"][0]["document"]) == data


def test_new_semantic_blocker_requires_a_classified_suggestion():
    from pietto._project.project_sql_emission_suggestions import blocker_suggestion

    with pytest.raises(ValueError, match="unclassified blocker"):
        blocker_suggestion("PIE-B1003", "future_unreviewed_operation", "postgres")


RANKED = """query ranked:
    from rows
    select:
        id
        f = cume_dist() window(order by id)
"""


@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
@pytest.mark.parametrize(
    "target,relation,value,detail",
    [
        ("mysql", "rows", "ratio / 2.0", "float_division_not_realized"),
        ("mysql", "rows", "ratio / ratio", "float_division_not_realized"),
        ("mysql", "rows", "ratio % 0.1", "float_remainder_exact_binary64_not_realized"),
        # S15 opens a MySQL `%` over fields only as a whole SELECT item.
        (
            "mysql",
            "rows",
            "ratio % ratio * ratio",
            "float_remainder_exact_binary64_not_realized",
        ),
        ("postgres", "rows", "ratio / None", "float_division_not_realized"),
        (
            "postgres",
            "rows",
            "None % ratio",
            "float_remainder_exact_binary64_not_realized",
        ),
        ("postgres", "ranked", "f / 2.0", "float_division_not_realized"),
        (
            "postgres",
            "ranked",
            "f % 2.0",
            "float_remainder_exact_binary64_not_realized",
        ),
        # The form these are located and remedied as, still refused on MySQL
        # (R08 opens a field over a literal of 2 or more only).
        ("mysql", "rows", "id / 1", "binary_operator_not_admitted"),
    ],
)
def test_project_float_division_and_remainder_are_deterministic_refusals(
    tmp_path: Path, target: str, relation: str, value: str, detail: str, policy: str
) -> None:
    """A Float `/` or `%` the target cannot realize, a MySQL one over a literal
    or field operand, a PostgreSQL one with a `None` operand and one over a
    distribution result read from another relation, is refused at its select
    item with the suggestion of
    `binary_operator_not_admitted`, alike in JSON and text and for both
    literal policies."""
    from pietto._project.project_sql_emission_suggestions import blocker_suggestion

    item = "g = " + value
    body = (
        f"query result:\n    from {relation}\n    select:\n        id\n        {item}\n"
    )
    case = probe.parameterized_fixture(target, RANKED + body)
    root = tmp_path / "project"
    root.mkdir()
    (root / "pietto.toml").write_text(probe.CONFIG)
    for file, content in probe.source_files(case["source"]).items():
        (root / file).write_text(content, encoding="utf-8", newline="\n")
    (root / "contract.json").write_text(case["contract"], encoding="utf-8")
    line = case["source"].splitlines().index(" " * 8 + item) + 1
    place = {
        "column": 9,
        "end_column": 9 + len(item),
        "end_line": line,
        "line": line,
        "path": "main.pietto",
    }
    hint = blocker_suggestion("PIE-B1003", "binary_operator_not_admitted", target)
    query = {"kind": "query", "literal_policy": policy}
    code, out, err = run(argv(root, target, format="json", **query))
    assert code == 1 and err == ""
    assert [
        (b["code"], b["subject"]["detail"], b["location"], b["suggestion"])
        for b in json.loads(out)["blockers"]
    ] == [("PIE-B1003", detail, place, hint)]
    code, out, err = run(argv(root, target, format="text", **query))
    assert code == 1 and out == b""
    blocker = f"blocker PIE-B1003 UNSUPPORTED_RULE: {detail} (main.pietto:{line}:9)"
    assert f"{blocker}\n  hint: {hint}\n" in err


def _stated_blocker_details() -> tuple[
    set[tuple[str, str]], list[str], dict[str, set[tuple[str, str]]]
]:
    """Each (code, detail) pair the compiler's sources state, each place
    whose detail this reading cannot tell, and apart the pairs each third
    dialect's adapter states, which it serializes through its own
    suggestions.

    A pair is a PIE-B1001 to PIE-B1008 literal followed by its detail in one
    call or tuple. The detail is a literal, either branch of a conditional,
    what a local helper's callers pass as that parameter, what the function a
    detail variable is bound from returns, or a computed family below,
    enumerated by the functions and constants that compute it and read only
    in the functions that state it. A helper parameter is read only when
    every call of the helper is in view and the helper never rebinds it, so
    that of a module-level helper or of one passed on as a value is unread. A
    detail variable is read only when its scope binds it by plain `name = ...`
    assignments alone, so one that an unpacking, augmented, annotated, walrus
    or chained assignment, a for, with or comprehension target or a del also
    binds is unread. A code literal outside a pair, a comparison or a mapping
    key is unread too."""
    from pietto._project import project_sql_emission_aggregation as grouping
    from pietto._project import project_sql_emission_windows as windowing
    from pietto._project.project_sql_emission_ast import PREMISE_VALUES
    from pietto._project.project_sql_plan import ProjectSQLPlanBlockerKind

    filtered = grouping.FILTERED_FUNCTIONS
    counted = filtered - grouping.GROUP_TEST_FUNCTIONS
    spread = grouping.SPREAD_FUNCTIONS
    # The argument law judges each function the R13 gate (SPELLING) admits,
    # and each window aggregate, except string_agg's Text law, the filtered
    # forms' _domain_detail, a first or last argument (refused before its
    # domain) and a distinct-tuple count (judged as count_distinct).
    argued = (
        grouping.SPELLING.keys()
        - {"string_agg", "count_distinct_tuple"}
        - filtered
        - grouping.ORDERED_VALUE_FUNCTIONS
    ) | windowing.AGGREGATE
    premises = ("row_domain_matches", "read_only_object")
    families = {
        "issue": {"artifact_correspondence"},  # every PIE-B1008 has one remedy
        "b.kind.value": {kind.value for kind in ProjectSQLPlanBlockerKind},
        "key + '_declaration_missing'": {
            f"{k}_declaration_missing" for k in PREMISE_VALUES
        },
        "key + '_declaration_mismatch'": {
            f"{k}_declaration_mismatch" for k in PREMISE_VALUES
        },
        "key + '_declaration_required'": {
            f"{k}_declaration_required" for k in premises
        },
        "function + '_argument_outside_reviewed_int_domain'": {
            f"{f}_argument_outside_reviewed_int_domain" for f in argued
        },
        "_domain_detail(function)": {grouping._domain_detail(f) for f in filtered},
        "_target_detail(function)": {grouping._target_detail(f) for f in filtered},
        "function + '_int_not_admitted_on_target'": {
            f"{f}_int_not_admitted_on_target" for f in spread
        },
        "function + '_result_not_non_null_int'": {
            f"{f}_result_not_non_null_int" for f in counted
        },
        "function + '_result_logical_type_or_argument_drift'": {
            f"{f}_result_logical_type_or_argument_drift"
            for f in {"sum", "avg", *spread}
        },
        # Only a target that refuses it is named: an aggregate window off
        # PostgreSQL, a frame unit or exclusion the target does not admit.
        "f'window_aggregate_approved_non_support_on_{target}'": {
            windowing.aggregate_target_problem("mysql")[1]
        },
        "f'window_frame_{unit}_approved_non_support_on_{target}'": {
            f"window_frame_{unit}_approved_non_support_on_{t}"
            for unit, admitted in windowing.FRAME_UNIT_TARGETS.items()
            for t in TARGETS
            if t not in admitted
        },
        "f'window_frame_exclusion_approved_non_support_on_{target}'": {
            f"window_frame_exclusion_approved_non_support_on_{t}"
            for admitted in windowing.EXCLUSION_TARGETS.values()
            for t in TARGETS
            if t not in admitted
        },
    }
    # Where each family is computed. The same text anywhere else is unread,
    # since its variable may range over other values there.
    emission = "project_sql_emission"
    homes = {
        "issue": {
            f"{emission}._realize_prepared_sql",
            f"{emission}._realize_row_query",
        },
        "b.kind.value": {f"{emission}_contract.prepare_project_sql_emission"},
        # The adapters' premise keys are among these families' keys.
        "key + '_declaration_missing'": {
            f"{emission}_ast.operator_premise_problems",
            "project_duckdb_emission.environment",
            "project_sqlite_emission.environment",
        },
        "key + '_declaration_mismatch'": {
            f"{emission}_ast.operator_premise_problems",
            "project_duckdb_emission.environment",
            "project_sqlite_emission.environment",
        },
        "key + '_declaration_required'": {
            f"{emission}_ast.source_premise_problems",
            "project_duckdb_emission.source",
            "project_sqlite_emission.source",
        },
        "function + '_argument_outside_reviewed_int_domain'": {
            f"{emission}_aggregation.resolved_argument_problem",
            f"{emission}_aggregation.mysql_float_argument_problem",
            f"{emission}_windows.aggregate_argument_problem",
        },
        "_domain_detail(function)": {
            f"{emission}_aggregation.filtered_problem",
            f"{emission}_aggregation.resolved_filtered_problem",
        },
        "_target_detail(function)": {
            f"{emission}_aggregation.filtered_problem",
            f"{emission}_aggregation.resolved_filtered_problem",
        },
        "function + '_int_not_admitted_on_target'": {
            f"{emission}_aggregation.resolved_argument_problem"
        },
        "function + '_result_not_non_null_int'": {
            f"{emission}_aggregation.result_realization"
        },
        "function + '_result_logical_type_or_argument_drift'": {
            f"{emission}_aggregation.result_realization"
        },
        "f'window_aggregate_approved_non_support_on_{target}'": {
            f"{emission}_windows.aggregate_target_problem"
        },
        "f'window_frame_{unit}_approved_non_support_on_{target}'": {
            f"{emission}_windows.frame_problem"
        },
        "f'window_frame_exclusion_approved_non_support_on_{target}'": {
            f"{emission}_windows.frame_problem"
        },
    }
    assert homes.keys() == families.keys()
    code = re.compile(r"PIE-B100[1-8]")
    suggestions = "project_sql_emission_suggestions.py"  # names, not states
    stated: set[tuple[str, str]] = set()
    adapted: dict[str, set[tuple[str, str]]] = {
        "project_duckdb_emission": set(),
        "project_sqlite_emission": set(),
    }
    unread: list[str] = []
    used: set[tuple[str, str]] = set()
    for path in sorted(Path(cli.__file__).resolve().parent.rglob("*.py")):
        source = path.read_text(encoding="utf-8")
        if not code.search(source) or path.name == suggestions:
            continue
        tree = ast.parse(source)
        parent = {c: n for n in ast.walk(tree) for c in ast.iter_child_nodes(n)}
        defs = {n.name: n for n in tree.body if isinstance(n, ast.FunctionDef)}

        def function(node: ast.AST) -> ast.FunctionDef | ast.Module:
            while not isinstance(node, (ast.FunctionDef, ast.Module)):
                node = parent[node]
            return node

        def sources(name: ast.Name) -> list[ast.expr] | None:
            """What a detail variable can hold: what a local helper's callers
            pass as that parameter, or what the module function it is bound
            from returns; None for any other variable, and for one its scope
            binds in any other way."""
            scope = function(parent[name])
            stores = [
                n
                for n in ast.walk(scope)
                if isinstance(n, ast.Name)
                and n.id == name.id
                and not isinstance(n.ctx, ast.Load)
            ]
            if isinstance(scope, ast.FunctionDef):
                params = [a.arg for a in scope.args.args]
                if name.id in params:
                    at = params.index(name.id)
                    owner = parent[scope]
                    uses = [
                        n
                        for n in ast.walk(owner)
                        if isinstance(n, ast.Name) and n.id == scope.name
                    ]
                    calls = [
                        c
                        for c in ast.walk(owner)
                        if isinstance(c, ast.Call) and c.func in uses
                    ]
                    # Another module may call a module-level helper, a
                    # helper passed on as a value has callers out of sight,
                    # and a rebound parameter no longer holds what they pass.
                    if (
                        stores
                        or isinstance(owner, ast.Module)
                        or len(calls) != len(uses)
                        or any(at >= len(c.args) for c in calls)
                    ):
                        return None
                    return [c.args[at] for c in calls]
            bound = [
                n.value
                for n in ast.walk(scope)
                if isinstance(n, ast.Assign)
                and [getattr(t, "id", None) for t in n.targets] == [name.id]
            ]
            # Each plain assignment stores the name once, so any other store
            # (an unpacking, augmented, annotated, walrus or chained
            # assignment, a for, with or comprehension target, a del) may give
            # it a value this reading does not see.
            if len(bound) != len(stores):
                return None
            callees = [
                defs.get(getattr(getattr(v, "func", None), "id", "")) for v in bound
            ]
            resolved = [callee for callee in callees if callee is not None]
            if not callees or len(resolved) != len(callees):
                return None
            return [
                n.value
                for callee in resolved
                for n in ast.walk(callee)
                if isinstance(n, ast.Return)
                and n.value is not None
                and not (isinstance(n.value, ast.Constant) and n.value.value is None)
            ]

        def details(node: ast.expr) -> set[str] | None:
            """What one detail expression can be, or None when unread."""
            if isinstance(node, ast.Constant) and type(node.value) is str:
                return {node.value}
            if isinstance(node, ast.IfExp):
                parts = [details(node.body), details(node.orelse)]
            elif isinstance(node, ast.Name) and (values := sources(node)) is not None:
                parts = [details(value) for value in values]
            else:
                key = ast.unparse(node)
                home = f"{path.stem}.{getattr(function(node), 'name', '')}"
                if home not in homes.get(key, ()):
                    return None
                used.add((key, home))
                return families[key]
            known = [part for part in parts if part is not None]
            return (
                None if not parts or len(known) != len(parts) else set().union(*known)
            )

        heads = set()
        for node in ast.walk(tree):
            items = getattr(node, "args" if isinstance(node, ast.Call) else "elts", [])
            for head, detail in zip(items, items[1:]):
                if not (
                    isinstance(head, ast.Constant) and code.fullmatch(str(head.value))
                ):
                    continue
                heads.add(head)
                found = details(detail)
                if found is None:
                    unread.append(f"{path.name}:{head.lineno}: {ast.unparse(detail)}")
                pairs = adapted.get(path.stem, stated)
                pairs.update((str(head.value), item) for item in found or ())
        unread.extend(
            f"{path.name}:{node.lineno}: {node.value} without a detail"
            for node in ast.walk(tree)
            if isinstance(node, ast.Constant)
            and code.fullmatch(str(node.value))
            and node not in heads
            and not isinstance(parent.get(node), (ast.Compare, ast.Dict))
        )
    unread.extend(
        f"no producer computes {key} in {home}"
        for key in sorted(homes)
        for home in sorted(homes[key])
        if (key, home) not in used
    )
    return stated, unread, adapted


def test_every_stated_blocker_detail_has_a_suggestion_on_each_target():
    """A detail without a suggestion would make serializing its BLOCKED
    document raise ValueError instead of reporting it, so each detail a
    producer can state is classified before any input reaches it."""
    from pietto._project import project_duckdb_emission, project_sqlite_emission
    from pietto._project.project_sql_emission_suggestions import blocker_suggestion

    def classified(code: str, detail: str) -> bool:
        try:
            return all(blocker_suggestion(code, detail, f) for f in (*TARGETS, None))
        except ValueError:
            return False

    def adapter_classified(stem: str, code: str, detail: str) -> bool:
        adapter = {
            "project_duckdb_emission": project_duckdb_emission,
            "project_sqlite_emission": project_sqlite_emission,
        }[stem]
        try:
            return bool(adapter.suggestion(code, detail))
        except ValueError:
            return False

    stated, unread, adapted = _stated_blocker_details()
    assert unread == []
    # A literal pair, and one stated through a local `problem(detail)` helper.
    assert {
        ("PIE-B1003", "float_division_not_realized"),
        ("PIE-B1001", "unnest_children_drift"),
    } <= stated
    assert sorted(pair for pair in stated if not classified(*pair)) == []
    assert ("PIE-B1001", "duckdb_arrow_key_mismatch") in adapted[
        "project_duckdb_emission"
    ]
    assert ("PIE-B1001", "sqlite_table_name_mismatch") in adapted[
        "project_sqlite_emission"
    ]
    assert [
        (stem, pair)
        for stem, pairs in sorted(adapted.items())
        for pair in sorted(pairs)
        if not adapter_classified(stem, *pair)
    ] == []
