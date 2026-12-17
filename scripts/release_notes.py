"""Check and assemble the release-note fragments of docs/release-notes.d.

``check``: every fragment is named ``<phase>-<slice>-<topic>.md``, starts with
a ``###`` heading, has no ``#`` or ``##`` heading, ends with one newline,
writes every diagnostic code with its ``PIE-`` prefix and every ``pietto``
block as ``pietto fmt`` writes it.

``assemble --version X --title T``: puts ``## T — X`` and the fragments,
ordered by phase, slice and topic, above the previous release in
docs/release-notes.md, or after its pointer to the archive of the releases
before the freeze when it holds none, then deletes the fragments.

The native-only fragments in ``native/`` are fragments too, since the switch
release 0.2.4 ships the native build (PL.152): ``check`` checks them and
refuses a name that is in both directories, and ``assemble`` takes them in the
same order as the others.
"""

from __future__ import annotations

import argparse
from collections.abc import Callable, Iterator
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
FRAGMENTS = Path("docs/release-notes.d")
NATIVE = "native"
NOTES = Path("docs/release-notes.md")
# The notes of 0.1.2 to 0.2.2, moved verbatim before the freeze (P09).
ARCHIVE = Path("docs/release-notes-archive.md")
NAME = re.compile(r"(\d+)-([a-z]\d{2})-([a-z0-9]+(?:-[a-z0-9]+)*)\.md")
VERSION = re.compile(r"\d+\.\d+\.\d+(?:(?:a|b|rc)\d+)?")
HEADING = re.compile(r"(#+) ")
BARE_CODE = re.compile(r"(?<!PIE-)\b[PSIB][0-9]{4}\b")
# Code spans and links are found one paragraph at a time, as in CommonMark. A
# quote or list item starts a new paragraph (an item numbered other than 1 only
# inside a list), and a blank line, table row, heading, thematic break, setext
# underline or fence line is a block of its own.
NEW_BLOCK = re.compile(r"[ \t]*(?:>|[-*+][ \t]|1[.)][ \t])")
ITEM = re.compile(r"[ \t]*(?:[-*+]|\d+[.)])[ \t]")
OWN_LINE = re.compile(
    r"[ \t]*(?:$|\||```[^`]*$|~~~|#{1,6}[ \t]"
    r"|([-*_])(?:[ \t]*\1){2,}[ \t]*$|(?:=+|-+)[ \t]*$)"
)
TICKS = re.compile(r"`+")
LABEL = re.compile(r"(?<!!)\[[^\]]+\]")
DESTINATION = re.compile(
    r"\((?P<target><[^>\n]+>|[^\s)\n]+)"
    r"""(?:\s+(?:"[^"\n]*"|'[^'\n]*'|\([^)\n]*\)))?\)"""
)
# The line grammar of release 0.2.0, which the fragment-link check also runs.
LINE_LINK = re.compile(
    r"(?<!!)\[[^\]\n]+\]\((?P<target><[^>\n]+>|[^\s)\n]+)(?P<tail>\s+[^)\n]+)?\)"
)


FENCE = re.compile(r" {0,3}(`{3,}|~{3,})(.*)")


def _chunks(text: str, require_closed: bool) -> Iterator[tuple[int, list[str], bool]]:
    """Yield one prose line or one complete fenced block, including delimiters."""
    lines = enumerate(text.splitlines(keepends=True), 1)
    for start, line in lines:
        opening = FENCE.match(line)
        if not opening or (opening[1][0] == "`" and "`" in opening[2]):
            yield start, [line], False
            continue
        marker = opening[1]
        block = [line]
        for _, body in lines:
            block.append(body)
            closing = FENCE.match(body)
            if (
                closing
                and closing[1].startswith(marker)
                and not closing[2].strip(" \t\r")
            ):
                break
        else:
            if require_closed:
                raise ValueError(f"line {start}: unclosed {marker} fence")
        yield start, block, True


def markdown_lines(
    text: str, *, require_closed: bool = False
) -> Iterator[tuple[int, str, bool]]:
    """Yield numbered lines with endings and whether they belong to fenced code."""
    for start, chunk, code in _chunks(text, require_closed):
        for number, line in enumerate(chunk, start):
            yield number, line, code


def examples(
    text: str, language: str = "pietto"
) -> Iterator[tuple[int, list[str], str]]:
    """Extract fenced examples and optional diagnostic codes as the reader sees them."""
    for start, block, code in _chunks(text, True):
        if not code:
            continue
        header = block[0].lstrip(" ")
        words = header.lstrip(header[0]).split()
        if words and words[0] == language:
            indent = len(block[0]) - len(header)
            source = "".join(
                line[min(indent, len(line) - len(line.lstrip(" "))) :]
                for line in block[1:-1]
            )
            yield start, words[1:], source


def fragments(root: Path) -> list[Path]:
    """The well-named fragments of ``FRAGMENTS`` and its ``native/``, in assembly order."""
    named = (
        (match, path)
        for directory in (FRAGMENTS, FRAGMENTS / NATIVE)
        for path in (root / directory).glob("*.md")
        if (match := NAME.fullmatch(path.name)) is not None
    )
    ordered = sorted(named, key=lambda item: (int(item[0][1]), item[0][2], item[0][3]))
    return [path for _, path in ordered]


def check(root: Path) -> list[str]:
    """Every problem of every fragment, native/ ones included, by its path."""
    directory = root / FRAGMENTS
    native = directory / NATIVE
    problems: list[str] = []
    for path in sorted(directory.glob("*")) + sorted(native.glob("*")):
        name = path.relative_to(directory).as_posix()
        if name == "README.md" or (path == native and path.is_dir()):
            continue
        if NAME.fullmatch(path.name) is None or not path.is_file():
            problems.append(f"{name}: not named <phase>-<slice>-<topic>.md")
            continue
        if path.parent == native and (directory / path.name).exists():
            problems.append(f"{name}: {path.name} is outside native/ too")
        text = path.read_text(encoding="utf-8")
        problems.extend(f"{name}: {problem}" for problem in _problems(text))
    return problems


def _problems(text: str) -> list[str]:
    problems: list[str] = []
    if not text.startswith("### "):
        problems.append("does not start with a ### heading")
    if not text.endswith("\n") or text.endswith("\n\n"):
        problems.append("does not end with exactly one newline")
    for number, line, code in markdown_lines(text):
        if not code and (heading := HEADING.match(line)) and len(heading[1]) < 3:
            problems.append(f"line {number}: a {heading[1]} heading")
    problems.extend(f"bare diagnostic code {m[0]}" for m in BARE_CODE.finditer(text))
    try:
        for line, _, source in examples(text):
            if not _formatted(source):
                problems.append(f"line {line}: the pietto block is not formatted")
    except ValueError as error:
        problems.append(str(error))
    return problems


def _formatted(source: str) -> bool:
    """Whether ``pietto fmt --check`` passes the block, run by this interpreter."""

    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory, "block.pietto")
        path.write_bytes(source.encode("utf-8"))
        command = "import sys; from pietto.cli import main; sys.exit(main())"
        run = subprocess.run(
            (sys.executable, "-c", command, "fmt", "--check", str(path)),
            capture_output=True,
        )
    return run.returncode == 0


def _rewrite_links_outside_code(
    text: str, rewrite: Callable[[re.Match[str]], str]
) -> str:
    """Rewrite Markdown links, leaving fenced and inline code literal.

    ``rewrite`` gets the ``(target title)`` part of each link and returns its
    replacement.
    """
    in_list = False
    out: list[str] = []
    paragraph: list[str] = []

    def flush() -> None:
        out.append(_rewrite_paragraph("".join(paragraph), rewrite))
        paragraph.clear()

    for _, line, code in markdown_lines(text):
        if code:
            if paragraph:
                flush()
            out.append(line)
        else:
            if (
                OWN_LINE.match(line)
                or NEW_BLOCK.match(line)
                or (in_list and ITEM.match(line))
            ):
                flush()
            if not paragraph:
                in_list = line.startswith((" ", "\t")) or bool(ITEM.match(line))
            paragraph.append(line)
            if OWN_LINE.match(line):
                flush()
    flush()
    return "".join(out)


def _rewrite_paragraph(text: str, rewrite: Callable[[re.Match[str]], str]) -> str:
    """Rewrite the links of one paragraph, leaving its code spans literal."""
    # A backtick run opens a code span that the next run of its own length
    # closes, or else stays literal. Finding each run's closer from the end keeps
    # the scan linear; links are then found with the code spans masked out.
    runs = [run.span() for run in TICKS.finditer(text)]
    closers: list[int | None] = [None] * len(runs)
    nearest: dict[int, int] = {}
    for index in reversed(range(len(runs))):
        start, end = runs[index]
        closers[index] = nearest.get(end - start)
        nearest[end - start] = index
    pieces: list[str] = []
    done = index = 0
    while index < len(runs):
        closer = closers[index]
        if closer is None:
            index += 1
            continue
        start, end = runs[index][0], runs[closer][1]
        pieces += [text[done:start], " " * (end - start)]
        done, index = end, closer + 1
    masked = "".join(pieces) + text[done:]
    out: list[str] = []
    done = position = 0
    while (closing := masked.find("]", position)) >= 0:
        label = LABEL.search(masked, position, closing + 1)
        position = closing + 1
        if label and (destination := DESTINATION.match(text, position)):
            out += [text[done:position], rewrite(destination)]
            done = position = destination.end()
    return "".join(out) + text[done:]


def _line_links(text: str) -> Iterator[re.Match[str]]:
    """The links of the 0.2.0 grammar: one line at a time, split at backticks."""
    for _, line, code in markdown_lines(text):
        if not code:
            for piece in line.split("`")[::2]:
                yield from LINE_LINK.finditer(piece)


def _link_target(match: re.Match[str]) -> str:
    target = match["target"]
    return target[1:-1] if target.startswith("<") else target


def _relocate_fragment_links(path: Path, notes_path: Path) -> str:
    """Keep a fragment's local Markdown links valid after it moves to notes."""

    def relocate(match: re.Match[str]) -> str:
        target = _link_target(match)
        location, separator, anchor = target.partition("#")
        if not location or location.startswith(("/", "http:", "https:", "mailto:")):
            return match[0]
        destination = (path.parent / location).resolve()
        relative = os.path.relpath(destination, notes_path.parent.resolve()).replace(
            os.sep, "/"
        )
        suffix = f"#{anchor}" if separator else ""
        return match[0].replace(match["target"], relative + suffix, 1)

    return _rewrite_links_outside_code(path.read_text(encoding="utf-8"), relocate)


def _fragment_link_problems(root: Path, paths: list[Path]) -> list[str]:
    """Reject documentation links that disappear when assembled fragments do."""
    fragment_paths = {path.resolve() for path in paths}
    problems: list[str] = []
    documents = [root / "README.md", *sorted((root / "docs").rglob("*.md"))]
    for document in documents:
        if not document.is_file():
            continue
        if document.resolve() in fragment_paths:
            continue
        found: list[str] = []

        def reject(match: re.Match[str]) -> str:
            target = _link_target(match)
            location = target.split("#", 1)[0]
            if location and (document.parent / location).resolve() in fragment_paths:
                found.append(
                    f"{document.relative_to(root)}: link to a release-note fragment "
                    "must be migrated to the assembled release-notes.md section"
                )
            return match[0]

        text = document.read_text(encoding="utf-8")
        _rewrite_links_outside_code(text, reject)
        in_paragraphs = len(found)
        for match in _line_links(text):
            reject(match)
        # Each grammar can miss a link the other sees: the larger count keeps the
        # check from seeing fewer links than either.
        problems += found[: max(in_paragraphs, len(found) - in_paragraphs)]
    return problems


def assemble(root: Path, version: str, title: str) -> list[str]:
    """Write the release section or leave notes unchanged and recover fragments."""
    problems = check(root)
    paths = fragments(root)
    notes_path = root / NOTES
    notes = notes_path.read_text(encoding="utf-8")
    if not paths:
        problems.append("no fragments to assemble")
    if VERSION.fullmatch(version) is None:
        problems.append(f"version {version!r} is not X.Y.Z")
    if not title or title != " ".join(title.split()):
        problems.append(f"title {title!r} is not one trimmed line")
    for path, text in ((NOTES, notes), (ARCHIVE, _text(root / ARCHIVE))):
        if re.search(rf"^## .* — {re.escape(version)}$", text, re.MULTILINE):
            problems.append(f"{path} already has a {version} section")
    problems.extend(_fragment_link_problems(root, paths))
    if problems:
        return problems
    section = f"## {title} — {version}\n\n" + "\n".join(
        _relocate_fragment_links(path, notes_path) for path in paths
    )
    top, found, rest = notes.partition("\n## ")
    if found:
        notes = f"{top}\n{section}\n## {rest}"
    else:
        notes = notes.rstrip("\n") + "\n\n" + section
    temporary_notes: str | None = None
    staging: Path | None = None
    moved: list[tuple[Path, Path]] = []
    try:
        temporary_notes = _write_temporary(notes_path, notes)
        try:
            staging = Path(
                tempfile.mkdtemp(
                    prefix=".release-notes-fragments-", dir=notes_path.parent
                )
            )
        except OSError as error:
            return [f"could not stage release-note fragments: {error}"]
        for path in paths:
            staged = staging / path.name
            try:
                os.replace(path, staged)
            except OSError as error:
                return _failed_assembly(
                    f"could not remove {path}: {error}", moved, staging
                )
            moved.append((path, staged))
        try:
            os.replace(temporary_notes, notes_path)
        except OSError as error:
            return _failed_assembly(
                f"could not update {NOTES}: {error}", moved, staging
            )
    finally:
        if temporary_notes is not None:
            Path(temporary_notes).unlink(missing_ok=True)
    try:
        for _, staged in moved:
            staged.unlink()
        staging.rmdir()
    except OSError:
        # The release section is already durable and fragments are no longer visible.
        pass
    return []


def _text(path: Path) -> str:
    return path.read_text(encoding="utf-8") if path.is_file() else ""


def _write_temporary(path: Path, text: str) -> str:
    """Write replacement bytes beside their target for an atomic rename."""
    descriptor, temporary = tempfile.mkstemp(prefix=f".{path.name}-", dir=path.parent)
    with os.fdopen(descriptor, "w", encoding="utf-8") as handle:
        handle.write(text)
    return temporary


def _failed_assembly(
    problem: str, moved: list[tuple[Path, Path]], staging: Path
) -> list[str]:
    """Restore each moved fragment, retaining any irrecoverable bytes in staging."""
    problems = [problem]
    for path, staged in reversed(moved):
        try:
            os.replace(staged, path)
        except OSError as error:
            problems.append(
                f"could not restore {path}; original bytes remain recoverable at {staged}: {error}"
            )
    if len(problems) == 1:
        try:
            staging.rmdir()
        except OSError as error:
            problems.append(
                f"could not remove empty fragment staging directory {staging}: {error}"
            )
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Release-note fragments.")
    parser.add_argument("--root", type=Path, default=REPO_ROOT)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check", help="check every fragment")
    assembly = commands.add_parser("assemble", help="write the release section")
    assembly.add_argument("--version", required=True)
    assembly.add_argument("--title", required=True)
    args = parser.parse_args(argv)
    count = len(fragments(args.root))
    if args.command == "check":
        problems = check(args.root)
    else:
        problems = assemble(args.root, args.version, args.title)
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        return 1
    done = "assembled into docs/release-notes.md" if args.command != "check" else "ok"
    print(f"{count} fragment(s) {done}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
