from __future__ import annotations

import inspect
import json
import re
import shutil
import subprocess
import sys
import tomllib
from importlib.metadata import distribution
from importlib.util import find_spec
from pathlib import Path

import pytest

import pietto
import pietto.cli as cli


def test_cli_and_package_can_be_imported() -> None:
    assert pietto.__doc__ == "Pietto compiler package."
    assert callable(cli.main)


def test_no_arguments_prints_help_to_stdout(
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main([]) == 0

    captured = capsys.readouterr()
    assert "Pietto semantic SQL authoring tools." in captured.out
    assert "usage: pietto" in captured.out
    assert captured.err == ""


def test_help_returns_success_and_writes_only_stdout(
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main(["--help"]) == 0

    captured = capsys.readouterr()
    assert "usage: pietto" in captured.out
    assert "--version" in captured.out
    assert captured.err == ""


def test_the_native_argparse_text_was_read_for_this_interpreter() -> None:
    """The extension prints argparse's text from a table read per CPython
    micro; a micro outside it may print other text, so it fails here and
    becomes an R-LAG row instead of a silent difference."""

    # shortcut: a pure install has no extension and prints this interpreter's own
    # argparse text; the guard goes when the switch removes the pure install.
    if find_spec("pietto._native") is None:
        return
    from pietto import _native

    read = {first[:2]: (first, last) for first, last in _native.argparse_versions()}
    first, last = read[sys.version_info[:2]]
    assert first <= tuple(sys.version_info[:3]) <= last


@pytest.mark.parametrize("minor", ["3.13", "3.14", "3.15"])
def test_every_parser_starts_on_each_installable_interpreter(minor: str) -> None:
    """The wheel installs on CPython 3.13 and later (support matrix), so every
    parser prints its help there; 0.2.3's crashed at start on 3.15, whose
    ``HelpFormatter`` no longer takes ``color``."""

    python = shutil.which(f"python{minor}")
    if python is None:
        pytest.skip(f"python{minor} is not on PATH")
    # The child sees its own standard library, this package (the extension is
    # abi3) and the metadata that --version reads, nothing else.
    paths = [
        str(Path(pietto.__file__).parents[1]),
        str(distribution("pietto").locate_file("")),
    ]
    code = f"import sys; sys.path += {paths!r}; from pietto.cli import main; sys.exit(main())"
    child = [python, "-I", "-S", "-c", code]

    def run(*arguments: str) -> str:
        result = subprocess.run(
            [*child, *arguments],
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        assert (result.returncode, result.stderr) == (0, ""), arguments
        return result.stdout

    assert run("--version").startswith("pietto ")
    commands = re.search(r"\{(.+?)\}", run("--help"))
    assert commands is not None
    for command in commands[1].split(","):
        assert run(command, "--help").startswith(f"usage: pietto {command} ")


def test_public_cli_main_help_and_version_are_available(
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert callable(cli.main)

    assert cli.main(["--help"]) == 0
    help_output = capsys.readouterr()
    assert "usage: pietto" in help_output.out
    assert "check" in help_output.out
    assert "emit-sql" in help_output.out
    assert help_output.err == ""

    assert cli.main(["--version"]) == 0
    version_output = capsys.readouterr()
    assert version_output.out.startswith("pietto ")
    assert version_output.err == ""


def test_version_uses_package_metadata(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.setattr(cli, "version", lambda package: f"{package}-test")

    assert cli.main(["--version"]) == 0

    captured = capsys.readouterr()
    assert captured.out == "pietto pietto-test\n"
    assert captured.err == ""


@pytest.mark.parametrize("arguments", [["--unknown"]])
def test_unimplemented_or_unknown_arguments_return_usage_error(
    arguments: list[str],
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main(arguments) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "usage: pietto" in captured.err
    assert "error:" in captured.err


def test_cli_usage_and_file_errors_return_two(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    example = Path("examples/tables/active_users.pietto")
    assert cli.main(["emit-sql", str(example), "--dialect", "oracle"]) == 2
    dialect_output = capsys.readouterr()
    assert dialect_output.out == ""
    assert "invalid choice: 'oracle'" in dialect_output.err

    missing = tmp_path / "missing.pietto"
    assert cli.main(["check", str(missing)]) == 2
    file_output = capsys.readouterr()
    assert file_output.out == ""
    assert str(missing) in file_output.err


def test_console_script_targets_cli_main() -> None:
    project = tomllib.loads(Path("pyproject.toml").read_text(encoding="utf-8"))

    assert project["project"]["scripts"] == {"pietto": "pietto.cli:main"}


def test_cli_main_keeps_its_documented_signature() -> None:
    assert str(inspect.signature(cli.main, eval_str=True)) == (
        "(argv: collections.abc.Sequence[str] | None = None) -> int"
    )


def test_cli_has_no_runtime_execution_or_convenience_compiler_wrappers() -> None:
    source = inspect.getsource(cli)

    assert find_spec("pietto.cli") is not None
    assert not hasattr(cli, "compile_to_ir")
    assert not hasattr(cli, "compile_to_sql")
    for forbidden in (
        "sqlglot",
        "psycopg",
        "sqlalchemy",
        ".connect(",
        ".execute(",
        "schema introspection",
    ):
        assert forbidden not in source.lower()


# Each documented command's options with the shortest prefix that selects each
# in the freeze release 0.2.3. A later option keeps every one of these and each
# longer prefix selecting its option (compatibility policy, "The CLI").
_UNIQUE_PREFIXES = [
    ("check", "--project", "--p"),
    ("check", "--format", "--f"),
    ("check", "--check-mode", "--c"),
    ("check", "--set", "--s"),
    ("check", "-h/--help", "--h"),
    ("emit-sql", "--dialect", "--d"),
    ("emit-sql", "--output", "--o"),
    ("emit-sql", "--format", "--f"),
    ("emit-sql", "--check-mode", "--c"),
    ("emit-sql", "--set", "--s"),
    ("emit-sql", "-h/--help", "--h"),
    ("explain", "--project", "--p"),
    ("explain", "--format", "--f"),
    ("explain", "--check-mode", "--c"),
    ("explain", "--set", "--s"),
    ("explain", "-h/--help", "--h"),
    ("migrate", "-h/--help", "--h"),
    ("fmt", "--project", "--p"),
    ("fmt", "--check", "--c"),
    ("fmt", "--write", "--w"),
    ("fmt", "-h/--help", "--h"),
    ("lsp", "--stdio", "--s"),
    ("lsp", "-h/--help", "--h"),
]
_FLAGS = frozenset({"-h/--help", "--check", "--write", "--stdio"})
_PROJECT_DOCUMENTS = {
    "check": ("mode", "project"),
    "explain": ("format", "pietto.project-relation-columns.v1"),
}


@pytest.mark.parametrize(("command", "option", "shortest"), _UNIQUE_PREFIXES)
def test_every_abbreviation_unique_in_the_freeze_release_selects_its_option(
    command: str,
    option: str,
    shortest: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    full = option.rpartition("/")[2]
    for length in range(len(shortest), len(full) + 1):
        prefix = full[:length]
        probe = [f"{prefix}=x"] if option in _FLAGS else [prefix]
        assert cli.main([command, *probe]) == 2
        assert f"error: argument {option}: " in capsys.readouterr().err
        if command in ("check", "emit-sql") and option not in ("--format", "--project"):
            # The JSON request's own parser reads the same abbreviations.
            assert cli.main([command, "--format=json", *probe]) == 2
            message = json.loads(capsys.readouterr().out)["cli_errors"][0]["message"]
            assert message.startswith(f"argument {option}: ")
        if option == "--format":
            # The pre-parse that selects JSON reads them as argparse does.
            cli.main([command, f"{prefix}=json", str(tmp_path / "missing.pietto")])
            assert json.loads(capsys.readouterr().out)["command"] == command
        if command in _PROJECT_DOCUMENTS and option == "--project":
            key, value = _PROJECT_DOCUMENTS[command]
            cli.main([command, f"{prefix}={tmp_path / 'missing'}", "--format=json"])
            assert json.loads(capsys.readouterr().out)[key] == value


@pytest.mark.parametrize(
    ("option", "output"), [("--version", "pietto "), ("--help", "usage: pietto ")]
)
def test_every_top_level_abbreviation_unique_in_the_freeze_release_selects_it(
    option: str, output: str, capsys: pytest.CaptureFixture[str]
) -> None:
    # `--v` and `--h` are the shortest unique top-level prefixes in 0.2.3.
    for length in range(3, len(option) + 1):
        assert cli.main([option[:length]]) == 0
        assert capsys.readouterr().out.startswith(output)
