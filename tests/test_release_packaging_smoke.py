from __future__ import annotations

import ast
import base64
import hashlib
import inspect
import io
import json
import shutil
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path, PureWindowsPath

import pytest

import pietto.cli as cli
from _pietto_repo_package import (
    LICENSE_FILES,
    REPO_ROOT,
    SMOKE_PATH,
    license_members,
    metadata_bytes,
    smoke,
)


def test_packaging_smoke_exists_and_uses_only_standard_library_imports() -> None:
    tree = ast.parse(SMOKE_PATH.read_text(encoding="utf-8"))
    imported_modules = {
        node.module
        for node in ast.walk(tree)
        if isinstance(node, ast.ImportFrom) and node.module is not None
    }
    imported_modules.update(
        alias.name
        for node in ast.walk(tree)
        if isinstance(node, ast.Import)
        for alias in node.names
    )

    assert SMOKE_PATH.is_file()
    assert {module.split(".", 1)[0] for module in imported_modules} <= (
        sys.stdlib_module_names
    )


def test_smoke_uses_temporary_build_venv_and_external_scratch_directories() -> None:
    source = inspect.getsource(smoke.main)
    cli_source = inspect.getsource(smoke._smoke_installed_cli)

    assert "TemporaryDirectory" in source
    assert 'temporary_root / "dist"' in source
    assert 'temporary_root / "venv"' in source
    assert 'temporary_root / "scratch"' in source
    assert 'REPO_ROOT / "dist"' not in source
    assert "scratch_dir.relative_to(REPO_ROOT)" in cli_source
    assert "cwd=scratch_dir" in inspect.getsource(smoke._run_installed_cli)


def test_main_refuses_an_existing_or_symlink_dist_dir_before_any_build(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    def forbidden(*args: object, **kwargs: object) -> None:
        pytest.fail("an existing dist directory reached the build or its artifacts")

    monkeypatch.setattr(smoke, "_run_command", forbidden)
    monkeypatch.setattr(smoke, "_find_artifacts", forbidden)
    stale = tmp_path / "stale"
    stale.mkdir()
    (stale / "pietto-0.0.0-py3-none-any.whl").write_bytes(b"stale")
    link = tmp_path / "link"
    link.symlink_to(tmp_path / "absent", target_is_directory=True)
    for dist in (stale, link):
        assert smoke.main(["--dist-dir", str(dist)]) == 1
        assert "dist directory must begin at a new owned path" in (
            capsys.readouterr().err
        )
    assert [path.name for path in stale.iterdir()] == ["pietto-0.0.0-py3-none-any.whl"]
    assert not (tmp_path / "absent").exists()


def test_main_smokes_a_given_native_wheel_instead_of_building_one(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    def forbidden(*args: object, **kwargs: object) -> None:
        pytest.fail("a native wheel smoke built or inspected an sdist")

    stages: list[str] = []
    inspected: list[Path] = []
    monkeypatch.setattr(smoke, "_find_artifacts", forbidden)
    monkeypatch.setattr(smoke, "_inspect_sdist", forbidden)
    monkeypatch.setattr(
        smoke, "_run_command", lambda stage, *a, **k: stages.append(stage)
    )
    monkeypatch.setattr(
        smoke,
        "_inspect_wheel",
        lambda wheel, _, native: inspected.append(wheel) if native else None,
    )
    monkeypatch.setattr(smoke, "_smoke_installed_cli", lambda *args: None)
    monkeypatch.setattr(smoke, "_check_installed_cell", lambda *args: None)
    native = tmp_path / "pietto-0.0.0-cp312-abi3-linux_x86_64.whl"
    native.write_bytes(b"native")
    dist = tmp_path / "dist"
    assert smoke.main(["--native-wheel", str(native), "--dist-dir", str(dist)]) == 0
    assert stages == ["create clean virtual environment", "install wheel"]
    assert inspected == [dist / native.name]
    assert inspected[0].read_bytes() == b"native"
    link = tmp_path / "link.whl"
    link.symlink_to(native)
    assert smoke.main(["--native-wheel", str(link)]) == 1
    assert "native wheel is not a regular file" in capsys.readouterr().err


def test_core_metadata_takes_the_readme_as_each_build_backend_writes_it() -> None:
    contract = smoke._project_contract()
    pure = metadata_bytes()
    native = (
        pure.replace(
            b"Description-Content-Type: text/markdown\n",
            b"Description-Content-Type: text/markdown; charset=UTF-8; variant=GFM\n",
        )
        + b"\n"
    )
    smoke._validate_core_metadata(pure, contract)
    smoke._validate_core_metadata(native, contract, native=True)
    # Each artifact takes its own backend's spelling only.
    for metadata, kind in ((native, False), (pure, True)):
        with pytest.raises(smoke.SmokeFailure, match="Markdown README metadata"):
            smoke._validate_core_metadata(metadata, contract, kind)
    for swapped, kind in ((pure + b"\n", False), (native[:-1], True)):
        with pytest.raises(smoke.SmokeFailure, match="declared README body"):
            smoke._validate_core_metadata(swapped, contract, kind)


def test_the_native_wheel_records_its_marker_and_one_extension(tmp_path: Path) -> None:
    contract = smoke._project_contract()
    prefix = f"{contract.name}-{contract.version}.dist-info"
    metadata = (
        metadata_bytes().replace(
            b"Description-Content-Type: text/markdown\n",
            b"Description-Content-Type: text/markdown; charset=UTF-8; variant=GFM\n",
        )
        + b"\n"
    )
    files = {
        **dict.fromkeys(smoke._required_runtime_files("pietto"), b""),
        f"{prefix}/METADATA": metadata,
        f"{prefix}/WHEEL": b"Wheel-Version: 1.0\n",
        f"{prefix}/entry_points.txt": b"[console_scripts]\npietto = pietto.cli:main\n",
        **{f"{prefix}/licenses/{p}": c for p, c in license_members().items()},
        "pietto/_native.abi3.so": b"\x7fELF",
        "pietto/_native.marker": b"0" * 64,
    }

    def wheel(members: dict[str, bytes], recorded: dict[str, bytes]) -> Path:
        rows = []
        for name, content in recorded.items():
            digest = base64.urlsafe_b64encode(hashlib.sha256(content).digest())
            rows.append(
                f"{name},sha256={digest.rstrip(b'=').decode()},{len(content)}\n"
            )
        path = tmp_path / f"{contract.name}-{contract.version}-cp312-abi3-any.whl"
        with zipfile.ZipFile(path, mode="w") as archive:
            for name, content in members.items():
                archive.writestr(name, content)
            archive.writestr(f"{prefix}/RECORD", "".join(rows))
        return path

    smoke._inspect_wheel(wheel(files, files), contract, native=True)
    with pytest.raises(smoke.SmokeFailure, match="pure wheel carries native files"):
        smoke._inspect_wheel(wheel(files, files), contract)
    unlisted = {k: v for k, v in files.items() if k != "pietto/_native.marker"}
    for recorded in (unlisted, {**files, "pietto/_native.marker": b"1" * 64}):
        with pytest.raises(smoke.SmokeFailure, match="RECORD does not hold"):
            smoke._inspect_wheel(wheel(files, recorded), contract, native=True)
    with pytest.raises(smoke.SmokeFailure, match="lacks its marker"):
        smoke._inspect_wheel(wheel(unlisted, unlisted), contract, native=True)


def test_builds_sdist_and_wheel_and_installs_a_non_editable_wheel() -> None:
    source = inspect.getsource(smoke.main)

    for argument in ('"build"', '"--sdist"', '"--wheel"', '"--out-dir"'):
        assert argument in source
    assert '(sys.executable, "-m", "venv", str(venv_dir))' in source
    assert '"pip"' in source
    assert '"install"' in source
    assert '"--python"' in source
    assert "str(wheel)" in source
    assert "--editable" not in source
    assert '"-e"' not in source


def test_wheel_and_sdist_inventory_metadata_and_entry_point_are_checked(
    tmp_path: Path,
) -> None:
    contract = smoke._project_contract()
    sdist_prefix = f"{contract.name}-{contract.version}"
    wheel = tmp_path / f"{sdist_prefix}-py3-none-any.whl"
    sdist = tmp_path / f"{sdist_prefix}.tar.gz"
    wheel_prefix = f"{sdist_prefix}.dist-info"
    metadata = metadata_bytes()

    with zipfile.ZipFile(wheel, mode="w") as archive:
        for name in smoke._required_runtime_files("pietto"):
            archive.writestr(name, b"")
        archive.writestr(f"{wheel_prefix}/METADATA", metadata)
        archive.writestr(f"{wheel_prefix}/WHEEL", b"Wheel-Version: 1.0\n")
        for path, content in license_members().items():
            archive.writestr(f"{wheel_prefix}/licenses/{path}", content)
        archive.writestr(
            f"{wheel_prefix}/entry_points.txt",
            b"[console_scripts]\npietto = pietto.cli:main\n",
        )

    def write_sdist(*extra: str) -> None:
        with tarfile.open(sdist, mode="w:gz") as archive:
            licenses = {f"{sdist_prefix}/{p}": c for p, c in license_members().items()}
            names = smoke._required_runtime_files(f"{sdist_prefix}/src/pietto") | {
                f"{sdist_prefix}/PKG-INFO",
                f"{sdist_prefix}/pyproject.toml",
                f"{sdist_prefix}/README.md",
                *licenses,
                *extra,
            }
            for name in names:
                content = metadata if name.endswith("PKG-INFO") else b""
                if name.endswith("pyproject.toml"):
                    content = (REPO_ROOT / "pyproject.toml").read_bytes()
                elif name.endswith("README.md"):
                    content = (REPO_ROOT / "README.md").read_bytes()
                elif name in licenses:
                    content = licenses[name]
                info = tarfile.TarInfo(name)
                info.size = len(content)
                archive.addfile(info, io.BytesIO(content))

    write_sdist()
    smoke._inspect_wheel(wheel, contract)
    smoke._inspect_sdist(sdist, contract)

    # The pure-wheel guard: a native build's file fails either pure artifact.
    with zipfile.ZipFile(wheel, mode="a") as archive:
        archive.writestr("pietto/_native.abi3.so", b"")
    with pytest.raises(smoke.SmokeFailure, match="pure wheel carries native files"):
        smoke._inspect_wheel(wheel, contract)
    write_sdist(f"{sdist_prefix}/src/pietto/_native.marker")
    with pytest.raises(smoke.SmokeFailure, match="pure sdist carries native files"):
        smoke._inspect_sdist(sdist, contract)


def test_pure_artifacts_leave_out_a_native_build_left_in_the_source(
    tmp_path: Path,
) -> None:
    """The pure-wheel guard: [tool.uv.build-backend] keeps the extension, under
    each platform's suffix, and the implementation marker that a native build
    leaves in src/pietto out of the pure sdist and wheel."""
    source = tmp_path / "source"
    for path in ("pyproject.toml", "README.md", *LICENSE_FILES):
        (source / path).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO_ROOT / path, source / path)
    shutil.copytree(
        REPO_ROOT / "src", source / "src", ignore=shutil.ignore_patterns("__pycache__")
    )
    for name in (
        "_native.abi3.so",
        "_native.cpython-313-x86_64-linux-gnu.so",
        "_native.cp313-win_amd64.pyd",
        "_native.abi3.dylib",
        "_native.marker",
    ):
        (source / "src/pietto" / name).write_bytes(b"native")
    dist = tmp_path / "dist"
    subprocess.run(
        ("uv", "build", "--offline", "--sdist", "--wheel", "--out-dir", str(dist)),
        cwd=source,
        check=True,
        capture_output=True,
    )
    sdist, wheel = smoke._find_artifacts(dist)
    contract = smoke._project_contract()
    smoke._inspect_wheel(wheel, contract)
    smoke._inspect_sdist(sdist, contract)


def test_missing_generated_module_fails_artifact_inspection(tmp_path: Path) -> None:
    contract = smoke._project_contract()
    wheel = tmp_path / f"{contract.name}-{contract.version}-py3-none-any.whl"
    prefix = f"{contract.name}-{contract.version}.dist-info"
    required = smoke._required_runtime_files("pietto") - {
        "pietto/generated/PiettoParser.py"
    }

    with zipfile.ZipFile(wheel, mode="w") as archive:
        for name in required:
            archive.writestr(name, b"")
        archive.writestr(f"{prefix}/METADATA", metadata_bytes())
        archive.writestr(f"{prefix}/WHEEL", b"Wheel-Version: 1.0\n")
        for path, content in license_members().items():
            archive.writestr(f"{prefix}/licenses/{path}", content)
        archive.writestr(
            f"{prefix}/entry_points.txt",
            b"[console_scripts]\npietto = pietto.cli:main\n",
        )

    with pytest.raises(smoke.SmokeFailure, match="PiettoParser.py"):
        smoke._inspect_wheel(wheel, contract)


def test_installed_cli_uses_console_executable_and_reviewed_comparisons() -> None:
    source = inspect.getsource(smoke._smoke_installed_cli)

    assert "_venv_cli(venv_dir)" in source
    assert '"--version"' in source
    assert '"--help"' in source
    assert '"check"' in source
    assert '"--project"' in source
    assert '"installed CLI project check text"' in source
    assert '"installed CLI project check JSON v2"' in source
    assert '"pietto.toml"' in source
    assert "schema_version = 1" in source
    assert "models/*.pietto" in source
    assert "Project check OK: ." in source
    assert "Files checked: 1" in source
    assert '"schema_version": 2' in source
    assert '"mode": "project"' in source
    assert '"path": "models/user.pietto"' in source
    assert '"status": "parsed"' in source
    assert '"files_total": 1' in source
    assert '"files_ok": 1' in source
    assert '"files_with_errors": 0' in source
    assert '"explain"' in source
    assert "Semantic Metadata Artifact v1" in source
    assert "explain_document.get" in source
    assert '"postgres"' in source
    assert "postgres.stdout != expected_postgres" in source
    assert '"mysql"' in source
    assert '"json"' in source
    assert "_check_mysql_json(mysql)" in source


def test_mysql_json_smoke_reads_the_golden_path_as_the_platform_spells_it(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    golden = json.loads((REPO_ROOT / smoke.MYSQL_GOLDEN).read_bytes())

    def output(
        document: object, stderr: bytes = b""
    ) -> subprocess.CompletedProcess[bytes]:
        stdout = json.dumps(document).encode() + b"\n"
        return subprocess.CompletedProcess((), 0, stdout, stderr)

    smoke._check_mysql_json(output({**golden, "path": str(Path(golden["path"]))}))
    # The CLI prints str(Path(argument)), with backslashes on Windows.
    monkeypatch.setattr(smoke, "Path", PureWindowsPath)
    windows = str(PureWindowsPath(golden["path"]))
    smoke._check_mysql_json(output({**golden, "path": windows}))
    with pytest.raises(smoke.SmokeFailure) as raised:
        smoke._check_mysql_json(output({**golden, "ok": False}, b"note\n"))
    assert str(raised.value).splitlines()[1:] == [
        "  $.ok: False, expected True",
        f"  $.path: {golden['path']!r}, expected {windows!r}",
        "  stderr: b'note\\n'",
    ]


def test_installed_check_resolves_the_wheel_url_that_uv_records(
    tmp_path: Path,
) -> None:
    real = tmp_path / "real"
    real.mkdir()
    wheel = real / "pietto-0.0.0-py3-none-any.whl"
    wheel.write_bytes(b"wheel")
    (real / "other.whl").write_bytes(b"other")
    # uv records the wheel path as it was given: here through a directory
    # link, on Windows through the temporary directory's 8.3 short name.
    given = tmp_path / "link"
    given.symlink_to(real, target_is_directory=True)
    url = (given / wheel.name).as_uri()
    assert url != wheel.resolve().as_uri()
    assert smoke._file_url_names(url, given / wheel.name)
    assert smoke._file_url_names(url, wheel)
    for refused in (
        None,
        (real / "other.whl").as_uri(),
        url + "#sha256=0",
        url.replace("file:///", "file://elsewhere/"),
        "https" + url.removeprefix("file"),
    ):
        assert not smoke._file_url_names(refused, wheel), refused


def test_installed_lsp_smoke_requires_the_exact_round_trip(tmp_path: Path) -> None:
    import importlib.metadata

    def round_trip(program: str) -> None:
        smoke._smoke_installed_lsp(
            (sys.executable, "-c", program),
            scratch_dir=tmp_path,
            environment=smoke._clean_environment(),
            version=importlib.metadata.version("pietto"),
        )

    round_trip("import sys; from pietto.cli import main; sys.exit(main(sys.argv[1:]))")
    with pytest.raises(smoke.SmokeFailure, match="lsp round trip is unexpected"):
        round_trip("pass")


def test_smoke_pietto_sources_check_cleanly_in_the_modern_syntax(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    explain_source = next(
        ast.literal_eval(node.value)
        for node in ast.walk(ast.parse(inspect.getsource(smoke._smoke_installed_cli)))
        if isinstance(node, ast.Assign)
        and ast.unparse(node.targets[0]) == "project_explain_source"
    )
    for name, source in (
        ("emit", smoke.PROJECT_EMIT_SOURCE),
        ("explain", explain_source.decode()),
    ):
        path = tmp_path / f"{name}.pietto"
        path.write_text(source, encoding="utf-8")
        assert cli.main(["check", str(path), "--format", "json"]) == 0
        captured = capsys.readouterr()
        assert captured.err == ""
        assert json.loads(captured.out)["diagnostics"] == []


def test_smoke_sanitizes_import_environment_and_copies_only_temp_inputs(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("PYTHONPATH", "/unexpected")
    monkeypatch.setenv("PYTHONHOME", "/unexpected")

    environment = smoke._clean_environment()
    copy_source = inspect.getsource(smoke._copy_smoke_inputs)

    assert "PYTHONPATH" not in environment
    assert "PYTHONHOME" not in environment
    assert environment["PYTHONNOUSERSITE"] == "1"
    assert "scratch_dir / relative_path" in copy_source
    assert "shutil.copyfile" in copy_source


def test_subprocess_failure_is_reported_with_its_exit_code(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def fake_run(
        command: tuple[str, ...],
        *,
        cwd: Path,
        check: bool,
        capture_output: bool,
        env: dict[str, str] | None,
    ) -> subprocess.CompletedProcess[bytes]:
        assert cwd == tmp_path
        assert check is False
        assert capture_output is False
        assert env is None
        return subprocess.CompletedProcess(command, 23)

    monkeypatch.setattr(smoke.subprocess, "run", fake_run)

    with pytest.raises(smoke.SmokeFailure) as raised:
        smoke._run_command("failing stage", ("tool", "arg"), cwd=tmp_path)
    assert raised.value.exit_code == 23


def test_smoke_has_no_distribution_or_credential_behavior() -> None:
    source = SMOKE_PATH.read_text(encoding="utf-8").lower()

    for forbidden in (
        "tw" + "ine",
        "pyp" + "i",
        "pub" + "lish",
        "up" + "load",
        "dep" + "loy",
        "create_" + "release",
        "attest" + "ation",
        "sign" + "ing",
        "sec" + "ret",
        "pass" + "word",
        "cred" + "ential",
    ):
        assert forbidden not in source


def test_prior_scripts_and_all_compiler_packaging_boundaries_are_unchanged() -> None:
    for path in (
        "scripts/validate.py",
        "scripts/check_generated.py",
        "scripts/check_goldens.py",
    ):
        assert "package_smoke" not in (REPO_ROOT / path).read_text(encoding="utf-8")

    for path in ("package.json", "setup.py", "setup.cfg", "MANIFEST.in"):
        assert not (REPO_ROOT / path).exists()


def test_project_declares_mit_and_the_reviewed_license_files() -> None:
    contract = smoke._project_contract()
    assert (contract.license, contract.license_files) == ("MIT", LICENSE_FILES)


def test_project_declares_the_reviewed_classifiers_urls_and_keywords() -> None:
    contract = smoke._project_contract()
    repository = "https://github.com/MianliWang/pietto"
    assert contract.classifiers == (
        "Development Status :: 2 - Pre-Alpha",
        "Intended Audience :: Developers",
        "Operating System :: Microsoft :: Windows",
        "Operating System :: POSIX :: Linux",
        "Programming Language :: Python :: 3",
        "Programming Language :: Python :: 3 :: Only",
        "Programming Language :: Python :: 3.12",
        "Programming Language :: Python :: 3.13",
        "Programming Language :: Python :: 3.14",
        "Topic :: Database",
        "Topic :: Software Development :: Compilers",
    )
    # The documentation link is pinned to the tag of the declared version.
    assert contract.urls == (
        ("Homepage", repository),
        ("Repository", repository),
        ("Documentation", f"{repository}/tree/v{contract.version}/docs"),
        ("Issues", f"{repository}/issues"),
        ("Releases", f"{repository}/releases"),
    )
    assert contract.keywords == ("sql", "dsl", "compiler", "postgresql", "mysql")
