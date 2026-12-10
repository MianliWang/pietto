from __future__ import annotations

import errno
import json
import os
import stat
import struct
import subprocess
import sys
from pathlib import Path

import pytest

import pietto.cli as cli

SOURCE = (
    "shape User:\n"
    "    email: Text\n"
    'source users: User = postgres.table("users")\n'
    "table user_emails:\n"
    "    from users\n"
    "    select:\n"
    "        email\n"
)
# PostgreSQL cannot emit a relation over a MySQL source: PIE-B1000.
MYSQL_ONLY = (
    'source orders: User = mysql.table("orders")\n'
    "table order_count:\n"
    "    from orders\n"
    "    select:\n"
    "        total = count()\n"
)


def test_output_same_as_input_is_rejected_without_truncation(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "same-file.pietto", SOURCE)
    original = path.read_bytes()

    assert _emit(path, path) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "output path must differ from the input file" in captured.err
    assert path.read_bytes() == original


def test_hard_link_to_input_is_rejected_without_truncation(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "input.pietto", SOURCE)
    output = tmp_path / "hard-link.pietto"
    os.link(path, output)
    original = path.read_bytes()

    assert _emit(path, output) == 2

    assert "output path must differ from the input file" in capsys.readouterr().err
    assert path.read_bytes() == original
    assert output.read_bytes() == original


def test_symlink_output_is_rejected_and_target_is_unchanged(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "input.pietto", SOURCE)
    target = _write(tmp_path, "target.sql", "original SQL\n")
    output = tmp_path / "output.sql"
    output.symlink_to(target)

    assert _emit(path, output) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "output path must not be a symbolic link" in captured.err
    assert output.is_symlink()
    assert target.read_text(encoding="utf-8") == "original SQL\n"


def test_successful_output_atomically_overwrites_regular_file(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "input.pietto", SOURCE)
    output = _write(tmp_path, "output.sql", "stale SQL\n")

    assert _emit(path, output) == 0

    captured = capsys.readouterr()
    assert captured.out == ""
    assert captured.err == ""
    assert output.read_text(encoding="utf-8") == (
        '-- user_emails\nSELECT\n    "email" AS "email"\nFROM "users";\n'
    )
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX permission bits")
def test_new_output_file_mode_follows_the_umask(tmp_path: Path) -> None:
    _without_inherited_acl(tmp_path)
    path = _write(tmp_path, "input.pietto", SOURCE)
    for umask, expected in ((0o022, 0o644), (0o077, 0o600)):
        output = tmp_path / f"new-{umask:03o}.sql"
        previous = os.umask(umask)
        try:
            assert _emit(path, output) == 0
        finally:
            os.umask(previous)
        assert stat.S_IMODE(output.stat().st_mode) == expected, oct(umask)
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX permission bits")
def test_replaced_output_file_keeps_its_permission_bits(tmp_path: Path) -> None:
    _without_inherited_acl(tmp_path)
    path = _write(tmp_path, "input.pietto", SOURCE)
    # Neither narrowed by the umask nor widened to it; elsewhere than on Linux
    # only the owner bits are kept.
    for mode, umask in ((0o664, 0o077), (0o600, 0o022)):
        output = _write(tmp_path, f"kept-{mode:03o}.sql", "stale SQL\n")
        output.chmod(mode)
        previous = os.umask(umask)
        try:
            assert _emit(path, output) == 0
        finally:
            os.umask(previous)
        kept = mode if sys.platform == "linux" else mode & 0o700
        assert stat.S_IMODE(output.stat().st_mode) == kept, oct(mode)
        assert output.read_text(encoding="utf-8") == (
            '-- user_emails\nSELECT\n    "email" AS "email"\nFROM "users";\n'
        )
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.skipif(sys.platform != "linux", reason="needs Linux POSIX ACL xattrs")
@pytest.mark.parametrize("acl", ["access", "default"])
def test_a_real_posix_acl_never_widens_a_replaced_file(
    acl: str, tmp_path: Path
) -> None:
    _without_inherited_acl(tmp_path)
    path = _write(tmp_path, "input.pietto", SOURCE)
    directory = tmp_path / "out"
    directory.mkdir()
    output = _write(directory, "output.sql", "stale SQL\n")
    output.chmod(0o640)
    if acl == "access":
        # The owning group is denied; stat shows the mask as its read bit.
        target, name = output, "system.posix_acl_access"
        entries = [(1, 6, _NO_ID), (4, 0, _NO_ID), (16, 4, _NO_ID)]
    else:
        # New files here would let nobody read and write.
        target, name = directory, "system.posix_acl_default"
        entries = [(1, 6, _NO_ID), (2, 6, _NOBODY), (4, 4, _NO_ID), (16, 6, _NO_ID)]
    try:
        os.setxattr(target, name, _posix_acl([*entries, (32, 0, _NO_ID)]))
    except OSError as error:
        if error.errno in {errno.ENOTSUP, errno.EOPNOTSUPP}:
            pytest.skip("the file system under tmp_path stores no POSIX ACLs")
        if acl == "default" and error.errno == errno.EINVAL:
            # The access case shows the encoding is accepted here, so only the
            # named user is refused: a user namespace that does not map it.
            pytest.skip("this user namespace does not map the user nobody")
        raise
    assert stat.S_IMODE(output.stat().st_mode) == 0o640

    assert _emit(path, output) == 0

    assert stat.S_IMODE(output.stat().st_mode) == 0o600
    # A replacement carries only the ACL its directory hands every new file,
    # and the cleared group bits are its mask: nobody and the group get none.
    assert _posix_acl_entries(output) == (
        None
        if acl == "access"
        else [
            (1, 6, _NO_ID),
            (2, 6, _NOBODY),
            (4, 4, _NO_ID),
            (16, 0, _NO_ID),
            (32, 0, _NO_ID),
        ]
    )
    assert output.read_text(encoding="utf-8") == (
        '-- user_emails\nSELECT\n    "email" AS "email"\nFROM "users";\n'
    )
    assert not tuple(directory.glob("*.tmp"))


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX groups")
@pytest.mark.parametrize("changed", ["replaced", "directory"])
def test_a_replacement_in_another_group_keeps_only_the_owner_bits(
    changed: str, tmp_path: Path
) -> None:
    _without_inherited_acl(tmp_path)
    path = _write(tmp_path, "input.pietto", SOURCE)
    directory = tmp_path / "out"
    directory.mkdir()
    output = _write(directory, "output.sql", "stale SQL\n")
    output.chmod(0o664)
    new_gid = output.stat().st_gid
    for other_gid in os.getgroups():
        if other_gid == new_gid:
            continue
        try:
            os.chown(output if changed == "replaced" else directory, -1, other_gid)
        except OSError:
            continue  # A group this user namespace does not map, say.
        break
    else:
        pytest.skip("needs membership in a second group the file system accepts")
    if changed == "directory":
        # A set-group-ID directory gives every new file its own group.
        directory.chmod(0o2775)
    assert stat.S_IMODE(output.stat().st_mode) == 0o664

    assert _emit(path, output) == 0

    state = output.stat()
    assert (stat.S_IMODE(state.st_mode), state.st_gid) == (
        0o600,
        new_gid if changed == "replaced" else other_gid,
    )
    assert not tuple(directory.glob("*.tmp"))


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX FIFOs")
@pytest.mark.parametrize("presentation", ["text", "json"])
def test_a_fifo_output_is_refused_before_compilation(
    presentation: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = _write(tmp_path, "input.pietto", SOURCE)
    output = tmp_path / "output.sql"
    os.mkfifo(output)
    arguments = ["emit-sql", str(path), "--dialect", "postgres"]
    if presentation == "json":
        arguments += ["--format", "json"]

    assert cli.main([*arguments, "--output", str(output)]) == 2

    message = "output path must be a regular file"
    captured = capsys.readouterr()
    if presentation == "json":
        assert captured.err == ""
        document = json.loads(captured.out)
        assert document["cli_errors"] == [
            {"kind": "output_path", "message": message, "path": str(output)}
        ]
        assert document["output"] == {"path": str(output), "written": False}
    else:
        assert captured.out == ""
        assert captured.err == f"{output}: error: {message}\n"
    assert stat.S_ISFIFO(output.lstat().st_mode)
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.skipif(sys.platform == "win32", reason="needs POSIX owners")
def test_root_replaces_another_users_output(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = _write(tmp_path, "input.pietto", SOURCE)
    output = _write(tmp_path, "output.sql", "original SQL\n")
    monkeypatch.setattr(os, "geteuid", lambda: 0)

    assert _emit(path, output) == 0

    assert output.read_text(encoding="utf-8") == (
        '-- user_emails\nSELECT\n    "email" AS "email"\nFROM "users";\n'
    )
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.skipif(sys.platform != "linux", reason="needs Linux user namespaces")
@pytest.mark.parametrize("mapped", [True, False], ids=["owner-mapped", "none-mapped"])
def test_ids_a_user_namespace_does_not_map_never_count_as_the_same(
    mapped: bool, tmp_path: Path
) -> None:
    _without_inherited_acl(tmp_path)
    path = _write(tmp_path, "input.pietto", SOURCE)
    output = _write(tmp_path, "output.sql", "original SQL\n")
    output.chmod(0o660)
    # A fresh user namespace that maps at most this user shows every group,
    # and without the map every user, as the one overflow id, whichever group
    # or user owns the file. The group bits then cannot be shown to grant the
    # same access, and an owner shown so cannot be shown to be this user.
    child = (
        "import os, sys\n"
        "user = os.geteuid()\n"
        "try:\n"
        "    os.unshare(os.CLONE_NEWUSER)\n"
        "    if sys.argv[1] == 'mapped':\n"
        "        with open('/proc/self/uid_map', 'w') as uid_map:\n"
        "            uid_map.write(f'0 {user} 1')\n"
        "except OSError:\n"
        "    sys.exit(77)\n"
        "from pietto.cli import main\n"
        "sys.exit(main(sys.argv[2:]))\n"
    )
    arguments = ["mapped" if mapped else "unmapped"]
    arguments += ["emit-sql", str(path), "--dialect", "postgres"]
    arguments += ["--output", str(output)]
    result = subprocess.run(
        [sys.executable, "-c", child, *arguments],
        # The child imports exactly what this process imports.
        env={**os.environ, "PYTHONPATH": os.pathsep.join(sys.path)},
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode == 77:
        pytest.skip("unprivileged user namespaces are unavailable here")

    if mapped:
        assert (result.returncode, result.stdout, result.stderr) == (0, "", "")
        assert output.read_text(encoding="utf-8") == (
            '-- user_emails\nSELECT\n    "email" AS "email"\nFROM "users";\n'
        )
        assert stat.S_IMODE(output.stat().st_mode) == 0o600
    else:
        message = "output file belongs to another user; the output file was not changed"
        assert (result.returncode, result.stdout, result.stderr) == (
            2,
            "",
            f"{output}: error: {message}\n",
        )
        assert output.read_text(encoding="utf-8") == "original SQL\n"
        assert stat.S_IMODE(output.stat().st_mode) == 0o660
    assert not tuple(tmp_path.glob("*.tmp"))


@pytest.mark.parametrize("presentation", ["text", "json"])
def test_read_only_output_is_refused_and_left_unchanged(
    presentation: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "input.pietto", SOURCE)
    output = _write(tmp_path, "output.sql", "original SQL\n")
    output.chmod(0o444)
    if os.access(output, os.W_OK):
        pytest.skip("this user may write a read-only file")
    before = output.stat()
    arguments = ["emit-sql", str(path), "--dialect", "postgres"]
    if presentation == "json":
        arguments += ["--format", "json"]

    assert cli.main([*arguments, "--output", str(output)]) == 2

    message = "output file is read-only; the output file was not changed"
    captured = capsys.readouterr()
    if presentation == "json":
        assert captured.err == ""
        document = json.loads(captured.out)
        assert document["cli_errors"] == [
            {"kind": "output_write", "message": message, "path": str(output)}
        ]
        assert document["output"] == {"path": str(output), "written": False}
        assert document["artifacts"] == [
            {
                "kind": "relation",
                "name": "user_emails",
                "sql": 'SELECT\n    "email" AS "email"\nFROM "users"',
            }
        ]
    else:
        assert captured == ("", f"{output}: error: {message}\n")
    assert output.read_text(encoding="utf-8") == "original SQL\n"
    after = output.stat()
    assert (after.st_mode, after.st_ino) == (before.st_mode, before.st_ino)
    assert not tuple(tmp_path.glob("*.tmp"))


def test_backend_error_does_not_truncate_existing_output(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "input.pietto", SOURCE + MYSQL_ONLY)
    output = _write(tmp_path, "output.sql", "original SQL\n")

    assert _emit(path, output) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "PIE-B1000 error:" in captured.err
    assert output.read_text(encoding="utf-8") == "original SQL\n"


@pytest.mark.skipif(sys.platform == "win32", reason="needs control characters in names")
def test_newline_in_path_is_escaped_in_diagnostic_record(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "forged\nPIE-S9999 error.pietto", "type = Int\n")

    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "\\nPIE-S9999" in captured.err
    assert "\nPIE-S9999" not in captured.err
    assert len(captured.err.splitlines()) == 1


def test_newline_in_missing_path_is_escaped_in_cli_error(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "missing\nforged-error.pietto"

    assert cli.main(["check", str(path)]) == 2

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "\\nforged-error.pietto" in captured.err
    assert "\nforged-error.pietto" not in captured.err
    assert len(captured.err.splitlines()) == 1


@pytest.mark.skipif(sys.platform == "win32", reason="needs control characters in names")
def test_escape_in_path_is_not_emitted_as_raw_ansi(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "color\x1b[31m.pietto", "shape User {\n")

    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "\x1b" not in captured.err
    assert "\\x1b[31m" in captured.err


@pytest.mark.parametrize("character", ["\u009b", "\u2028", "\u202e"])
def test_source_unicode_controls_are_escaped_in_text_and_parser_messages(
    character: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "controls.pietto", f"{SOURCE}{character}\n")
    escape = f"\\u{ord(character):04x}"

    assert cli.main(["check", str(path)]) == 1

    captured = capsys.readouterr()
    assert captured.out == ""
    assert f"Unexpected '{escape}'" in captured.err
    assert character not in captured.err

    # The parser message itself spells the character as an escape, so the
    # JSON message carries that spelling and never the raw control.
    assert cli.main(["check", str(path), "--format", "json"]) == 1
    message = json.loads(capsys.readouterr().out)["diagnostics"][0]["message"]
    assert f"Unexpected '{escape}'" in message and character not in message

    valid = _write(tmp_path, f"ok{character}.pietto", SOURCE)
    assert cli.main(["check", str(valid)]) == 0
    assert capsys.readouterr().out == f"OK: {str(valid).replace(character, escape)}\n"


@pytest.mark.skipif(sys.platform == "win32", reason="needs control characters in names")
def test_success_path_with_newline_is_escaped_on_stdout(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "valid\nname.pietto", "shape User:\n    id: UUID\n")

    assert cli.main(["check", str(path)]) == 0

    captured = capsys.readouterr()
    assert captured.out == f"OK: {str(path).replace(chr(10), r'\n')}\n"
    assert len(captured.out.splitlines()) == 1
    assert captured.err == ""


@pytest.mark.skipif(sys.platform == "win32", reason="needs control characters in names")
def test_explain_text_path_is_escaped_and_json_path_stays_raw(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "nl\nesc\x1b[31m.pietto", SOURCE)
    escaped = str(path).replace("\n", r"\n").replace("\x1b", r"\x1b")

    assert cli.main(["explain", str(path)]) == 0

    captured = capsys.readouterr()
    assert captured.out.splitlines()[3] == f"path: {escaped}"
    assert "\x1b" not in captured.out
    assert captured.err == ""

    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    assert json.loads(capsys.readouterr().out)["path"] == str(path)


def _emit(path: Path, output: Path) -> int:
    return cli.main(
        [
            "emit-sql",
            str(path),
            "--dialect",
            "postgres",
            "--output",
            str(output),
        ]
    )


def _write(tmp_path: Path, name: str, content: str) -> Path:
    path = tmp_path / name
    path.write_text(content, encoding="utf-8")
    return path


def _without_inherited_acl(directory: Path) -> None:
    """Let new files in directory get exactly their mode less the umask.

    A shared or HPC base directory can pass tmp_path a default POSIX ACL,
    which overrides the umask and masks the group bits of every new file.
    """

    if sys.platform != "linux":
        return
    for name in ("system.posix_acl_default", "system.posix_acl_access"):
        try:
            os.removexattr(directory, name)
        except OSError as error:
            if error.errno not in {errno.ENODATA, errno.ENOTSUP, errno.EOPNOTSUPP}:
                raise


# Linux POSIX ACL xattr: version 2, then little-endian (tag, perm, id) entries;
# tags 1 owner, 2 named user, 4 owning group, 16 mask, 32 other.
_NO_ID = 0xFFFFFFFF
_NOBODY = 65534


def _posix_acl(entries: list[tuple[int, int, int]]) -> bytes:
    return struct.pack("<I", 2) + b"".join(
        struct.pack("<HHI", *entry) for entry in entries
    )


def _posix_acl_entries(path: Path) -> list[tuple[int, int, int]] | None:
    try:
        value = os.getxattr(path, "system.posix_acl_access")
    except OSError as error:
        if error.errno == errno.ENODATA:
            return None
        raise
    return list(struct.iter_unpack("<HHI", value[4:]))
