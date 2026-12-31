from __future__ import annotations

import os
import stat
import sys
from pathlib import Path

import pytest

from pietto import cli
from _pietto_project_package import _TreePackage, _digest, _write_package_tree
from _pietto_project_package_compilation import QUERIES, tree, write, write_twin

MESSY = b"shape A:\r\n  id: Int   \r\n"
FORMATTED = b"shape A:\r\n    id: Int\r\n"
# Within the size bound with two-space fields, beyond it once each has four.
GROWS_PAST_THE_BOUND = b"shape A:\n" + b"".join(
    b"  f%05d%s: Int\n" % (index, b"x" * 24) for index in range(27000)
)


def _source(tmp_path: Path, data: bytes = MESSY) -> Path:
    path = tmp_path / "a.pietto"
    path.write_bytes(data)
    return path


@pytest.mark.parametrize(
    ("messy", "formatted"),
    [
        pytest.param(MESSY, FORMATTED, id="crlf"),
        pytest.param(
            b"shape A:\r  id: Int  # a \r", b"shape A:\r    id: Int  # a\r", id="cr"
        ),
        pytest.param(
            b"\xef\xbb\xbfshape A:\n  id: Int\n",
            b"\xef\xbb\xbfshape A:\n    id: Int\n",
            id="bom",
        ),
        pytest.param(
            b"shape A:\n    id :Int\n    b: Text|None\n",
            b"shape A:\n    id: Int\n    b: Text | None\n",
            id="gaps_the_last_release_kept",
        ),
    ],
)
def test_fmt_writes_the_formatted_source_to_stdout_or_the_file(
    messy: bytes,
    formatted: bytes,
    tmp_path: Path,
    capsysbinary: pytest.CaptureFixture[bytes],
) -> None:
    path = _source(tmp_path, messy)

    assert cli.main(["fmt", str(path)]) == 0

    captured = capsysbinary.readouterr()
    assert (captured.out, captured.err) == (formatted, b"")
    assert path.read_bytes() == messy
    assert cli.main(["fmt", "--check", str(path)]) == 1
    assert capsysbinary.readouterr().out == b""

    assert cli.main(["fmt", "--write", str(path)]) == 0
    assert capsysbinary.readouterr() == (b"", b"")
    assert path.read_bytes() == formatted
    assert cli.main(["fmt", "--check", str(path)]) == 0


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX file locks")
@pytest.mark.parametrize("project", [False, True])
def test_fmt_writes_a_file_that_its_caller_has_locked(
    tmp_path: Path, project: bool
) -> None:
    """As in `flock a.pietto pietto fmt --write a.pietto`."""
    import fcntl

    root = _project(tmp_path, {"a.pietto": MESSY})
    path = root / "a.pietto"
    target = ["--project", str(root)] if project else [str(path)]
    with path.open() as held:
        fcntl.flock(held, fcntl.LOCK_EX)
        assert cli.main(["fmt", "--write", *target]) == 0
    assert path.read_bytes() == FORMATTED


def test_fmt_check_reports_an_unformatted_file_and_never_writes(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _source(tmp_path)

    assert cli.main(["fmt", "--check", str(path)]) == 1
    assert capsys.readouterr() == ("", f"would reformat: {path}\n")
    assert path.read_bytes() == MESSY

    path.write_bytes(FORMATTED)
    assert cli.main(["fmt", "--check", str(path)]) == 0
    assert capsys.readouterr() == ("", "")


def test_fmt_write_replaces_only_an_unformatted_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _source(tmp_path)
    path.chmod(0o640)
    read = os.stat(path)

    assert cli.main(["fmt", "--write", str(path)]) == 0
    assert capsys.readouterr() == ("", "")
    assert path.read_bytes() == FORMATTED
    written = os.stat(path)
    # Windows shows only the read-only attribute, which the replacement lacks.
    assert stat.S_IMODE(written.st_mode) == (
        0o666 if sys.platform == "win32" else 0o640
    )
    assert written.st_ino != read.st_ino  # replaced, not written in place

    assert cli.main(["fmt", "--write", str(path)]) == 0
    assert capsys.readouterr() == ("", "")
    assert os.stat(path).st_ino == written.st_ino
    assert os.stat(path).st_mtime_ns == written.st_mtime_ns
    assert sorted(item.name for item in tmp_path.iterdir()) == ["a.pietto"]


@pytest.mark.skipif(not Path("/dev/null").exists(), reason="needs /dev/null")
def test_fmt_write_refuses_a_file_that_is_not_regular(
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert cli.main(["fmt", "--write", "/dev/null"]) == 2

    assert capsys.readouterr() == (
        "",
        "/dev/null: error: source file must be a regular file\n",
    )


@pytest.mark.skipif(not hasattr(os, "mkfifo"), reason="needs os.mkfifo")
def test_fmt_write_refuses_a_fifo_before_reading_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "a.pietto"
    os.mkfifo(path)

    # Reading a FIFO without a writer would block this call.
    assert cli.main(["fmt", "--write", str(path)]) == 2

    assert capsys.readouterr() == (
        "",
        f"{path}: error: source file must be a regular file\n",
    )
    assert stat.S_ISFIFO(path.lstat().st_mode)


@pytest.mark.parametrize(
    "source",
    [
        b"shape A:\n    id: Int\n  name: Text\n",
        b"\xef\xbb\xbfshape A:\n    id: Int\n  name: Text\n",
        b"\xef\xbb\xbfshape A\n    id: Int\n",
        b"shape A:\r\n    id: Int\r\n  name: Text\r\n",
        b"shape A:\r    id: Int\r  name: Text\r",
        b"shape A:\n\tid: Int\n",
        b'source a = postgres.table("a"\n',
        b'title: Text = "a\\\nb"\n',
        b"#" * (1024 * 1024 + 1),
    ],
    ids=[
        "PIE-P1003",
        "PIE-P1003-bom",
        "line-1-bom",
        "PIE-P1003-crlf",
        "PIE-P1003-cr",
        "PIE-P1004",
        "PIE-P1008",
        "PIE-P1000-backslash-newline",
        "PIE-P1006",
    ],
)
@pytest.mark.parametrize("mode", [[], ["--check"], ["--write"]])
def test_fmt_refuses_a_source_with_parser_errors_as_check_reports_them(
    source: bytes,
    mode: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _source(tmp_path, source)
    assert cli.main(["check", str(path)]) == 1
    expected = capsys.readouterr().err

    assert cli.main(["fmt", *mode, str(path)]) == 1

    assert capsys.readouterr() == ("", expected)
    assert path.read_bytes() == source


WARNED = b"query q:\n  from a\n  where 1 -- 2 > 0\n  select x\n"
WARNED_FORMATTED = b"query q:\n    from a\n    where 1 --2 > 0\n    select x\n"


@pytest.mark.parametrize(
    ("mode", "data", "out", "written"),
    [
        ([], WARNED, WARNED_FORMATTED, WARNED),
        (["--check"], WARNED_FORMATTED, b"", WARNED_FORMATTED),
        (["--write"], WARNED, b"", WARNED_FORMATTED),
    ],
    ids=["stdout", "check", "write"],
)
def test_fmt_reports_parser_warnings_and_still_formats(
    mode: list[str],
    data: bytes,
    out: bytes,
    written: bytes,
    tmp_path: Path,
    capsysbinary: pytest.CaptureFixture[bytes],
) -> None:
    path = _source(tmp_path, data)
    cli.main(["check", str(path)])
    warnings = [
        line
        for line in capsysbinary.readouterr().err.splitlines(keepends=True)
        if b"PIE-P1009" in line
    ]
    assert len(warnings) == 1

    assert cli.main(["fmt", *mode, str(path)]) == 0

    # Positions refer to the file as it was read.
    assert capsysbinary.readouterr() == (out, warnings[0])
    assert warnings[0].startswith(f"{path}:3:".encode())
    assert path.read_bytes() == written


@pytest.mark.parametrize("mode", [[], ["--check"], ["--write"]])
def test_fmt_fails_closed_when_the_result_would_exceed_the_size_limit(
    mode: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    data = GROWS_PAST_THE_BOUND
    path = _source(tmp_path, data)

    assert cli.main(["fmt", *mode, str(path)]) == 1

    assert capsys.readouterr() == (
        "",
        f"{path}: error: the formatted source would exceed the maximum supported "
        "size of 1048576 UTF-8 bytes; nothing was printed or written\n",
    )
    assert path.read_bytes() == data


@pytest.mark.parametrize(
    ("arguments", "message"),
    [
        (
            ["--check", "--write"],
            "pietto fmt: error: argument --write: not allowed with argument --check",
        ),
        (["--project"], "pietto fmt: error: argument --project: expected one argument"),
        (
            ["--project", "."],
            "pietto fmt: error: argument --project: not allowed with argument path",
        ),
        (
            ["--format", "json"],
            "pietto: error: unrecognized arguments: --format json",
        ),
        (["a.pietto"], "pietto: error: unrecognized arguments: a.pietto"),
    ],
)
def test_fmt_usage_errors(
    arguments: list[str],
    message: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _source(tmp_path)

    assert cli.main(["fmt", str(path), *arguments]) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err.splitlines()[-1] == message
    assert path.read_bytes() == MESSY


@pytest.mark.parametrize("kind", ["missing", "directory", "invalid_utf8", "-"])
def test_fmt_file_errors_are_usage_failures_as_migrate_reports_them(
    kind: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.chdir(tmp_path)  # "-" names a file, as it does for migrate
    path = Path(kind) if kind == "-" else tmp_path / kind
    if kind == "directory":
        path.mkdir()
    elif kind == "invalid_utf8":
        path.write_bytes(b"\xff")
    assert cli.main(["migrate", str(path)]) == 2
    expected = capsys.readouterr()
    assert expected.out == "" and expected.err.startswith(f"{path}: error:")

    for mode in ([], ["--check"], ["--write"]):
        assert cli.main(["fmt", *mode, str(path)]) == 2, mode

        assert capsys.readouterr() == expected, mode
        if kind == "invalid_utf8":
            assert path.read_bytes() == b"\xff"


@pytest.mark.parametrize("data", [MESSY, FORMATTED], ids=["messy", "formatted"])
def test_fmt_write_refuses_a_symbolic_link(
    data: bytes, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    target = _source(tmp_path, data)
    link = tmp_path / "link.pietto"
    link.symlink_to(target)

    assert cli.main(["fmt", "--write", str(link)]) == 2

    assert capsys.readouterr() == (
        "",
        f"{link}: error: source file must not be a symbolic link\n",
    )
    assert link.is_symlink() and target.read_bytes() == data


@pytest.mark.skipif(
    not hasattr(os, "geteuid") or os.geteuid() == 0, reason="root writes any file"
)
def test_fmt_write_refuses_a_read_only_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _source(tmp_path)
    path.chmod(0o444)

    assert cli.main(["fmt", "--write", str(path)]) == 2

    assert capsys.readouterr() == (
        "",
        f"{path}: error: source file is read-only; the source file was not changed\n",
    )
    assert path.read_bytes() == MESSY


def test_fmt_write_leaves_a_formatted_read_only_file_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _source(tmp_path, FORMATTED)
    path.chmod(0o444)
    read = os.stat(path)

    assert cli.main(["fmt", "--write", str(path)]) == 0

    assert capsys.readouterr() == ("", "")
    assert path.read_bytes() == FORMATTED
    assert (os.stat(path).st_ino, os.stat(path).st_mtime_ns) == (
        read.st_ino,
        read.st_mtime_ns,
    )


CONFIG = 'schema_version = 2\n[sources]\ninclude = ["*.pietto", "sub/*.pietto"]\n'


def _project(tmp_path: Path, modules: dict[str, bytes]) -> Path:
    root = tmp_path / "project"
    (root / "sub").mkdir(parents=True)
    (root / "pietto.toml").write_text(CONFIG + 'exclude = ["skip.pietto"]\n')
    for name, data in modules.items():
        (root / name).write_bytes(data)
    return root


def _contents(root: Path) -> dict[str, bytes]:
    return {
        path.relative_to(root).as_posix(): path.read_bytes()
        for path in sorted(root.rglob("*"))
        if path.is_file()
    }


def test_fmt_project_checks_and_rewrites_every_module_in_module_order(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _project(
        tmp_path,
        {
            "sub/c.pietto": MESSY,
            "b.pietto": MESSY,
            "a.pietto": FORMATTED,
            "skip.pietto": MESSY,
            "notes.txt": MESSY,
        },
    )
    before = _contents(root)
    untouched = os.stat(root / "a.pietto")

    assert cli.main(["fmt", "--project", str(root), "--check"]) == 1
    assert capsys.readouterr() == (
        "",
        "would reformat: b.pietto\nwould reformat: sub/c.pietto\n",
    )
    assert _contents(root) == before

    assert cli.main(["fmt", "--write", "--project", str(root)]) == 0
    assert capsys.readouterr() == ("", "")
    assert _contents(root) == {
        **before,
        "b.pietto": FORMATTED,
        "sub/c.pietto": FORMATTED,
    }
    assert (
        os.stat(root / "a.pietto").st_ino,
        os.stat(root / "a.pietto").st_mtime_ns,
    ) == (
        untouched.st_ino,
        untouched.st_mtime_ns,
    )

    assert cli.main(["fmt", "--check", "--project", str(root)]) == 0
    assert capsys.readouterr() == ("", "")


@pytest.mark.parametrize("mode", ["--check", "--write"])
def test_fmt_project_refuses_the_whole_project_as_check_reports_its_parser_errors(
    mode: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _project(
        tmp_path,
        {
            "a.pietto": MESSY,
            "b.pietto": b"shape A:\n    id: Int\n  name: Text\n",
            "sub/c.pietto": WARNED,
            "sub/d.pietto": b"shape A:\n\tid: Int\n",
        },
    )
    before = _contents(root)
    assert cli.main(["check", "--project", str(root)]) == 1
    expected = capsys.readouterr().err

    assert cli.main(["fmt", mode, "--project", str(root)]) == 1

    assert capsys.readouterr() == ("", expected)
    assert "PIE-P1009" in expected and _contents(root) == before


@pytest.mark.parametrize("mode", ["--check", "--write"])
def test_fmt_project_refuses_the_whole_project_when_one_module_cannot_be_formatted(
    mode: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(
        tmp_path,
        {
            "a.pietto": MESSY,
            "b.pietto": GROWS_PAST_THE_BOUND,
            "c.pietto": b"#" * (1024 * 1024 + 1),
        },
    )
    before = _contents(root)

    assert cli.main(["fmt", mode, "--project", str(root)]) == 1
    assert capsys.readouterr() == (
        "",
        "b.pietto: error: the formatted source would exceed the maximum supported "
        "size of 1048576 UTF-8 bytes; nothing was printed or written\n"
        "c.pietto:1:1 PIE-P1006 error: Source exceeds the maximum supported size "
        "of 1048576 UTF-8 bytes.\n",
    )
    assert _contents(root) == before


@pytest.mark.parametrize(
    ("data", "check_err"),
    [
        (MESSY, "would reformat: a.pietto\nwould reformat: link.pietto\n"),
        (FORMATTED, "would reformat: a.pietto\n"),
        (
            b"#" * 1_048_577,
            "link.pietto:1:1 PIE-P1006 error: Source exceeds the maximum supported "
            "size of 1048576 UTF-8 bytes.\n",
        ),
    ],
    ids=["messy", "formatted", "oversize"],
)
def test_fmt_project_write_refuses_a_symbolic_link_module(
    data: bytes, check_err: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _project(tmp_path, {"a.pietto": MESSY, "sub/target.txt": data})
    (root / "link.pietto").symlink_to(root / "sub" / "target.txt")
    before = _contents(root)

    assert cli.main(["fmt", "--write", "--project", str(root)]) == 2

    assert capsys.readouterr() == (
        "",
        "link.pietto: error: source file must not be a symbolic link\n",
    )
    assert _contents(root) == before and (root / "link.pietto").is_symlink()

    assert cli.main(["fmt", "--check", "--project", str(root)]) == 1
    assert capsys.readouterr().err == check_err


@pytest.mark.skipif(
    not hasattr(os, "geteuid") or os.geteuid() == 0, reason="root writes any file"
)
@pytest.mark.parametrize(
    ("read_only", "refusal"),
    [
        ("b.pietto", "b.pietto: error: source file is read-only"),
        ("sub", "sub/c.pietto: error: source file directory is not writable"),
    ],
    ids=["file", "directory"],
)
def test_fmt_project_write_writes_no_module_when_one_cannot_be_replaced(
    read_only: str, refusal: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _project(
        tmp_path,
        {
            "a.pietto": MESSY,
            "b.pietto": MESSY,
            "c.pietto": FORMATTED,
            "sub/c.pietto": MESSY,
        },
    )
    (root / "c.pietto").chmod(0o444)
    (root / read_only).chmod(0o555)
    before = _contents(root)
    try:
        assert cli.main(["fmt", "--write", "--project", str(root)]) == 2
    finally:
        (root / "sub").chmod(0o755)

    assert capsys.readouterr() == (
        "",
        f"{refusal}; the source file was not changed\n",
    )
    assert _contents(root) == before


@pytest.mark.parametrize(
    ("config", "modules"),
    [
        (None, {}),
        ('schema_version = 2\n[sources]\ninclude = ["none/*.pietto"]\n', {}),
        ("x", {}),
        (CONFIG, {"b.pietto": b"\xff\n", "c.pietto": b"#" * (1024 * 1024 + 1)}),
    ],
    ids=["no_config", "no_match", "invalid", "unreadable_and_oversize"],
)
@pytest.mark.parametrize("mode", ["--check", "--write"])
def test_fmt_project_reports_project_errors_as_check_does(
    config: str | None,
    modules: dict[str, bytes],
    mode: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(tmp_path, {"a.pietto": MESSY, **modules})
    if config is None:
        (root / "pietto.toml").unlink()
    else:
        (root / "pietto.toml").write_text(config)
    before = _contents(root)
    assert cli.main(["check", "--project", str(root)]) == 2
    expected = capsys.readouterr()

    assert cli.main(["fmt", mode, "--project", str(root)]) == 2

    assert capsys.readouterr() == expected
    assert expected.err.startswith("project error: ")
    assert ("PIE-P1006" in expected.err) == bool(modules)
    assert _contents(root) == before


PACKAGE_ROOT = (
    '[package]\npath = "pkg"\nnamespace = "example"\nname = "shop"\n'
    f'version = "1.0.0"\nsha256 = "{"0" * 64}"\n'
)


@pytest.mark.parametrize(
    ("config", "version", "hint"),
    [
        (
            CONFIG.replace("2", "1"),
            1,
            "Set schema_version = 2 and declare the names a file uses from "
            "another file with import and export.",
        ),
        (
            f"schema_version = 3\n{PACKAGE_ROOT}",
            3,
            "Format each package module with pietto fmt FILE.",
        ),
    ],
    ids=["v1", "v3"],
)
@pytest.mark.parametrize("mode", ["--check", "--write"])
def test_fmt_project_refuses_another_schema_version_with_a_hint(
    config: str,
    version: int,
    hint: str,
    mode: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(tmp_path, {"a.pietto": MESSY})
    (root / "pietto.toml").write_text(config)

    assert cli.main(["fmt", mode, "--project", str(root)]) == 2

    assert capsys.readouterr() == (
        "",
        "project error: config_schema: fmt --project needs schema_version = 2 "
        f"(explicit modules); this project uses schema_version {version}. {hint} "
        "(path: pietto.toml)\n",
    )
    assert (root / "a.pietto").read_bytes() == MESSY


def _shop_tree(root: Path, main: bytes = MESSY) -> None:
    """Schema-4 root package ``shop`` at ``root`` with ``main.pietto``, and
    its pinned dependency ``model`` with one messy module."""
    root.mkdir()
    _write_package_tree(
        root,
        _TreePackage("deps/model", "model", (("model.pietto", MESSY),)),
        _TreePackage(".", "shop", (("main.pietto", main),), ("deps/model",)),
    )


def _drop_root_pin(root: Path) -> None:
    """Remove the root package's optional ``sha256`` line from pietto.toml."""
    config = root / "pietto.toml"
    lines = config.read_bytes().splitlines(keepends=True)
    config.write_bytes(b"".join(x for x in lines if not x.startswith(b"sha256 = ")))


@pytest.mark.parametrize("root_pin", [True, False], ids=["root_pin", "no_root_pin"])
def test_fmt_project_formats_only_the_root_packages_modules(
    root_pin: bool, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # D6: a schema-4 root formats its own package's modules only; the pinned
    # dependency's module, every manifest and pietto.toml keep their bytes,
    # and nothing is re-pinned.
    root = tmp_path / "project"
    _shop_tree(root)
    if not root_pin:
        _drop_root_pin(root)
    before = _contents(root)
    assert cli.main(["check", "--project", str(root)]) == 0
    capsys.readouterr()

    assert cli.main(["fmt", "--project", str(root), "--check"]) == 1
    assert capsys.readouterr() == ("", "would reformat: main.pietto\n")
    assert _contents(root) == before

    assert cli.main(["fmt", "--write", "--project", str(root)]) == 0
    assert capsys.readouterr() == ("", "")
    assert _contents(root) == {**before, "main.pietto": FORMATTED}

    status = cli.main(["check", "--project", str(root)])
    if not root_pin:
        assert (status, capsys.readouterr().err) == (0, "")
        return
    found = _digest(before["pietto-package.toml"], (("main.pietto", FORMATTED),))
    assert (status, capsys.readouterr()) == (
        2,
        (
            "",
            "project error: project_resource: Package content digest does not"
            f" match the declared root sha256 (found {found}). (path:"
            " pietto-package.toml)\n",
        ),
    )


def test_fmt_project_formats_the_shop_packages_as_a_schema_2_project(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # The shop example split in two packages, its root's queries
    # with trailing spaces, formats and exits as its schema-2 twin (every
    # module at its K) does; the root's queries regain their formatting and
    # the model package is not written (D6). With no root pin, check passes
    # afterwards, as on schema 2.
    packages = tree(queries=QUERIES.replace(":\n", ":   \n"))
    package = write(tmp_path / "package", packages)
    _drop_root_pin(package)
    twin = write_twin(tmp_path / "twin", packages)
    before = _contents(package)

    for mode, status, err in (
        ("--check", 1, "would reformat: queries.pietto\n"),
        ("--write", 0, ""),
        ("--check", 0, ""),
    ):
        for project in (package, twin):
            assert cli.main(["fmt", mode, "--project", str(project)]) == status
            assert capsys.readouterr() == ("", err)

    assert _contents(package) == {**before, "queries.pietto": QUERIES.encode()}
    assert (twin / "queries.pietto").read_bytes() == QUERIES.replace(
        '"package:example/model/shop.pietto"', '"deps/model/shop.pietto"'
    ).encode()
    assert cli.main(["check", "--project", str(package)]) == 0


@pytest.mark.parametrize(
    ("main", "edited", "detail"),
    [
        (
            MESSY,
            "deps/model/model.pietto",
            " does not match the sha256 pinned by [[dependencies]] in ",
        ),
        (MESSY, "main.pietto", " does not match the declared root sha256 (found "),
        (
            b"#" * (1024 * 1024 + 1),
            None,
            "Package asset exceeds the maximum supported size of 1048576 bytes.",
        ),
    ],
    ids=["stale_dependency_pin", "stale_root_pin", "oversize_root_module"],
)
@pytest.mark.parametrize("mode", ["--check", "--write"])
def test_fmt_project_reports_a_package_roots_front_half_errors_as_check_does(
    main: bytes,
    edited: str | None,
    detail: str,
    mode: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # A stale pin anywhere refuses the whole run as check --project does; a
    # root module over the size limit is the package loader's error, not
    # schema 2's PIE-P1006. Nothing is written.
    root = tmp_path / "project"
    _shop_tree(root, main)
    if edited is not None:
        with (root / edited).open("ab") as file:
            file.write(b"\n")
    before = _contents(root)
    assert cli.main(["check", "--project", str(root)]) == 2
    expected = capsys.readouterr()

    assert cli.main(["fmt", mode, "--project", str(root)]) == 2

    assert capsys.readouterr() == expected
    assert expected.err.startswith("project error: ") and detail in expected.err
    assert "PIE-P1006" not in expected.err
    assert _contents(root) == before


@pytest.mark.parametrize(
    ("arguments", "message"),
    [
        ([], "--project needs --check or --write"),
        (["--format=json", "--check"], "unrecognized arguments: --format=json"),
        (
            ["a.pietto", "--check"],
            "argument path: not allowed with argument --project",
        ),
    ],
)
def test_fmt_project_usage_errors(
    arguments: list[str],
    message: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    root = _project(tmp_path, {"a.pietto": MESSY})

    assert cli.main(["fmt", "--project", str(root), *arguments]) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err.splitlines()[-1].endswith(f" error: {message}")
    assert (root / "a.pietto").read_bytes() == MESSY


def test_fmt_needs_a_path_or_a_project(capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["fmt"]) == 2
    assert capsys.readouterr().err.splitlines()[-1] == (
        "pietto fmt: error: one of the arguments path --project is required"
    )
    assert cli.main(["fmt", "--project", ""]) == 2
    assert capsys.readouterr().err.splitlines()[-1] == (
        "pietto fmt: error: argument --project: Project root must be a non-empty path."
    )


@pytest.mark.skipif(
    sys.platform == "win32", reason="requires directory-relative writes"
)
def test_fmt_project_write_formats_more_directories_than_free_descriptors(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    import resource

    root = tmp_path / "project"
    for index in range(300):
        (root / f"d{index:03}").mkdir(parents=True)
        (root / f"d{index:03}/m.pietto").write_bytes(MESSY)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["**/*.pietto"]\n'
    )
    lowest_free = os.open(os.devnull, os.O_RDONLY)
    os.close(lowest_free)
    soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    resource.setrlimit(resource.RLIMIT_NOFILE, (min(soft, lowest_free + 64), hard))
    try:
        status = cli.main(["fmt", "--write", "--project", str(root)])
    finally:
        resource.setrlimit(resource.RLIMIT_NOFILE, (soft, hard))

    assert status == 0
    assert capsys.readouterr() == ("", "")
    assert all(path.read_bytes() == FORMATTED for path in root.glob("d*/m.pietto"))
