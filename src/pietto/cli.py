"""The ``pietto`` command: ``main(argv)``.

The command runs in the native extension (``pietto._native.cli_main``), which
returns its writes in order; this shell writes them through ``sys.stdout`` and
``sys.stderr``, so closed and failing streams behave as before, and serves
``pietto lsp`` on this process's streams.
"""

from __future__ import annotations

import errno
import io
import os
import shutil
import sys
from collections.abc import Callable, Sequence
from importlib.metadata import PackageNotFoundError, version
from pathlib import Path
from typing import IO

from pietto import _native

_EXIT_USAGE_ERROR = 2

_OS_ERROR_CLASS_REASONS: tuple[tuple[type[OSError], str], ...] = (
    (FileNotFoundError, "No such file or directory"),
    (IsADirectoryError, "Is a directory"),
    (NotADirectoryError, "Not a directory"),
    (PermissionError, "Permission denied"),
    (FileExistsError, "File exists"),
)
_OS_ERROR_ERRNO_REASONS: dict[int | None, str] = {
    errno.ENOSPC: "No space left on device",
    errno.EROFS: "Read-only file system",
    errno.ENAMETOOLONG: "File name too long",
    errno.ELOOP: "Too many levels of symbolic links",
}


class _StdoutWriteError(Exception):
    """Standard output is closed or rejected command output; see __cause__.

    An optional argument is a command's own notice, reported even for a
    broken pipe in place of the default notices.
    """


def main(argv: Sequence[str] | None = None) -> int:
    """Run Pietto developer tooling and return a process exit code."""

    try:
        _end_stdout_lines_with_lf()
        exit_code = _main(argv)
    except UnicodeEncodeError:
        _print_output_encoding_error()
        exit_code = _EXIT_USAGE_ERROR
    except _StdoutWriteError as error:
        _discard(sys.stdout)
        cause = error.__cause__
        if error.args:
            _write_stderr(f"{error}\n")
        elif not isinstance(cause, OSError):
            _write_stderr("pietto: error: standard output is closed\n")
        elif not _reader_closed(cause):
            _write_stderr(
                "pietto: error: standard output could not be written: "
                f"{_cli_error_message(cause, None)}\n"
            )
        exit_code = _EXIT_USAGE_ERROR
    _flush_stderr()
    return exit_code


def _reader_closed(error: OSError) -> bool:
    """Whether stdout failed because its reader closed the pipe, a quiet exit.

    Windows reports a pipe whose reader has gone as EINVAL rather than EPIPE,
    which CPython also treats as a closed pipe (bpo-19612, bpo-30418).
    """

    return isinstance(error, BrokenPipeError) or (
        sys.platform == "win32" and error.errno == errno.EINVAL
    )


def _main(argv: Sequence[str] | None = None) -> int:
    """Run one CLI command in the extension and write what it wrote."""

    arguments = list(argv) if argv is not None else sys.argv[1:]
    end, chunks = _native.cli_main(
        arguments, shutil.get_terminal_size().columns, _package_version()
    )
    for kind, data, note in chunks:
        if kind == 2:
            _write_stderr(data.decode("utf-8", "surrogatepass"))
        elif kind == 0:
            _write_stdout(data.decode("utf-8", "surrogatepass"))
        else:
            try:
                _write_stdout(data)
                if note is not None:
                    _flush_stdout()
            except _StdoutWriteError as error:
                if note is None:
                    raise
                raise _StdoutWriteError(note) from error.__cause__
    if end is None:
        return _serve_lsp()  # Its output needs no flush, and may be closed.
    if isinstance(end, _native._EmissionSession):
        end = _serve_compiles(end)
    elif isinstance(end, str):
        _write_stderr(f"{end}\n")
        end = _EXIT_USAGE_ERROR
    _flush_stdout()
    return end


def _serve_compiles(session: _native._EmissionSession) -> int:
    """Keep one command open, flushing each complete document before the next read."""
    while True:
        try:
            # One more byte than the longest accepted CRLF request.
            line = sys.stdin.buffer.readline(10)
        except (AttributeError, OSError, ValueError):
            _write_stderr("pietto emit-sql: error: session input could not be read\n")
            return _EXIT_USAGE_ERROR
        if line == b"":
            return 0
        data = session.compile(line)
        if data is None:
            _write_stderr("pietto emit-sql: error: expected a compile line\n")
            return _EXIT_USAGE_ERROR
        _write_stdout(data)
        _flush_stdout()


def _serve_lsp() -> int:
    """Serve one editor session; a closed output ends it with status 1.

    The server flushes each frame. What is still buffered at the end is a frame
    that the output refused. It must not fail again when the process exits, and
    it tells a closed output from one that fails otherwise, such as a full disk.
    """

    if sys.stdin is None or sys.stdout is None:
        closed = "input" if sys.stdin is None else "output"
        _write_stderr(f"pietto: error: standard {closed} is closed\n")
        return 1
    stdin, stdout = sys.stdin.buffer, sys.stdout.buffer
    code = _native.serve_lsp(stdout, _package_version(), stdin, _read_stdin)
    try:
        stdout.flush()
    except (OSError, ValueError) as error:
        if isinstance(error, OSError) and not _reader_closed(error):
            raise _StdoutWriteError from error
        _discard(sys.stdout)
    return code


def _read_stdin(
    descriptor: int, size: Callable[[], int], put: Callable[[bytes | None], None]
) -> None:
    """The extension's `pietto lsp` reader, on a daemon thread as serve's: it
    reads each size the extension asks until it asks none, and an exception
    ends the input. Here, not in the extension, so no Rust frame is on the
    thread when it wakes in `os.read` while the interpreter exits."""

    try:
        while count := size():
            put(os.read(descriptor, count))
    except Exception:
        put(None)


def _cli_error_message(error: Exception, path: Path | None) -> str:
    """Describe a handled read/write error about one user path or stdout.

    Non-OSError text is already fixed English and is kept; an OSError gets a
    fixed reason and its codes, never OS-supplied names or text.
    """

    if not isinstance(error, OSError):
        return str(error)
    reason = next(
        (text for kind, text in _OS_ERROR_CLASS_REASONS if isinstance(error, kind)),
        _OS_ERROR_ERRNO_REASONS.get(error.errno, "Operating system error"),
    )
    if isinstance(error, PermissionError) and path is not None:
        # Windows reports opening or replacing a directory as EACCES; the stat
        # only words the message and never changes the failure.
        try:
            if path.is_dir():
                reason = "Is a directory"
        except OSError:
            pass
    codes = [] if error.errno is None else [f"errno {error.errno}"]
    winerror = getattr(error, "winerror", None)
    if winerror is not None:
        codes.append(f"winerror {winerror}")
    return f"{reason} ({', '.join(codes)})" if codes else reason


def _print_output_encoding_error() -> None:
    """Report a terminal encoding failure without repeating unencodable text."""

    _write_stderr("pietto: error: terminal output could not be encoded\n")


def _write_stdout(output: str | bytes) -> None:
    """Write command output; bytes go to the binary buffer when there is one.

    A closed stdout or a failed write raises _StdoutWriteError instead of
    dropping the output or escaping as a traceback.
    """

    stream = sys.stdout
    if stream is None:
        raise _StdoutWriteError
    try:
        if isinstance(output, str):
            stream.write(output)
        elif (buffer := getattr(stream, "buffer", None)) is None:
            stream.write(output.decode("utf-8"))
        else:
            buffer.write(output)
    except UnicodeEncodeError:
        raise
    except (OSError, ValueError) as error:
        raise _StdoutWriteError from error


def _end_stdout_lines_with_lf() -> None:
    """End the lines the CLI writes to stdout with LF on every platform.

    --output files do the same; stderr keeps the platform's newline (CRLF on
    Windows), and bytes written to stdout's buffer, such as fmt's and
    migrate's source, keep their own. A closed stdout is left to the
    command's write or flush; a detached one, or pending output that fails
    to flush, raises _StdoutWriteError.
    """

    stream = sys.stdout
    if not isinstance(stream, io.TextIOWrapper):
        return
    try:
        if not stream.closed:
            stream.reconfigure(newline="\n")
    except (OSError, ValueError) as error:
        raise _StdoutWriteError from error


def _flush_stdout() -> None:
    """Flush buffered output so its failure is handled before interpreter exit."""

    if sys.stdout is None:
        return
    try:
        sys.stdout.flush()
    except (OSError, ValueError) as error:
        raise _StdoutWriteError from error


def _discard(stream: IO[str] | None) -> None:
    """Point a failed standard stream at the null device, as the Python docs advise.

    Output still buffered then cannot fail again in the interpreter's exit
    flush, which would print "Exception ignored" and exit 120. Only the
    interpreter's own stdout and stderr are redirected, never a stream that a
    caller installed.
    """

    if stream is None or (
        stream is not sys.__stdout__ and stream is not sys.__stderr__
    ):
        return
    try:
        descriptor = stream.fileno()
        null = os.open(os.devnull, os.O_WRONLY)
    except (OSError, ValueError):
        return
    if null == descriptor:
        return  # The descriptor was closed and the null device now holds it.
    try:
        os.dup2(null, descriptor)
    except OSError:
        pass
    finally:
        os.close(null)


def _write_stderr(text: str) -> None:
    """Write to stderr without letting it change the command's result.

    A closed stderr (None) drops the text, where print(file=sys.stderr) would
    fall back to stdout and mix notices into the command output. A failing
    stderr is discarded, so the command still finishes, writes its stdout and
    exits with its own code.
    """

    stream = sys.stderr
    if stream is None:
        return
    try:
        stream.write(text)
    except UnicodeEncodeError:
        raise
    except (OSError, ValueError):
        _discard(stream)


def _flush_stderr() -> None:
    """Flush stderr so its failure is handled before interpreter exit."""

    stream = sys.stderr
    if stream is None:
        return
    try:
        stream.flush()
    except (OSError, ValueError):
        _discard(stream)


def _package_version() -> str | None:
    """The installed package's version; None in a source tree (the extension's fallback)."""

    try:
        return version("pietto")
    except PackageNotFoundError:
        return None
