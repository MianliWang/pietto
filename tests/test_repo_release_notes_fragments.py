"""Release-note fragments and the release scripts.

Each slice writes its notes as docs/release-notes.d/<phase>-<slice>-<topic>.md;
the release commit assembles them into docs/release-notes.md (see
docs/development.md, Lean Gate v3). scripts/release_notes.py checks and
assembles them, and both commands run on a temporary copy. The release commit
also uses scripts/release_prep.py, scripts/publish_release.py tags and
publishes it, and scripts/rebuild_release_wheel.py rebuilds its Linux x86-64
wheel on the host; their tests below are their self-tests.
"""

from __future__ import annotations

import base64
import contextlib
import functools
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tomllib
import urllib.request
import warnings
import zipfile
from pathlib import Path
from typing import NamedTuple
from unittest import mock

import pytest

from scripts import publish_release, rebuild_release_wheel, release_notes, release_prep

REPO_ROOT = Path(__file__).resolve().parents[1]
# Built so that the bare-code law does not read this file as one.
BARE = "S" + "2333"
FENCE = "`" * 3
NOTES = (
    "# Pietto release notes\n"
    "\n"
    "## Earlier public alpha release notes — 0.1.10\n"
    "\n"
    "### Earlier\n"
    "\n"
    "- Earlier.\n"
)


def _tree(tmp_path: Path, fragments: dict[str, str]) -> Path:
    (tmp_path / "docs/release-notes.d").mkdir(parents=True)
    (tmp_path / "docs/release-notes.md").write_text(NOTES, encoding="utf-8")
    for name, text in {"README.md": "# Fragments\n", **fragments}.items():
        path = tmp_path / "docs/release-notes.d" / name
        path.parent.mkdir(exist_ok=True)
        path.write_text(text, encoding="utf-8")
    return tmp_path


def _names(root: Path) -> list[str]:
    return sorted(path.name for path in (root / "docs/release-notes.d").iterdir())


def test_guide_and_fragment_examples_obey_the_same_fences() -> None:
    text = (
        "````text\n```pietto\nnot a query\n```\n````\n"
        "  ~~~pietto PIE-S2102\n  select x\n   ~~~~  \n"
        "````pietto\n```\n````\n"
        "```~pietto\nnot a language match\n```\n"
    )
    assert list(release_notes.examples(text)) == [
        (6, ["PIE-S2102"], "select x\n"),
        (9, [], "```\n"),
    ]


def test_the_repository_fragments_pass_the_check() -> None:
    assert release_notes.check(REPO_ROOT) == []


def test_check_reports_every_malformed_fragment(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _tree(
        tmp_path,
        {
            "76-s01-good.md": (
                "### Good\n\n"
                f"{FENCE}bash\n# a comment, not a heading\n{FENCE}\n\n"
                f"{FENCE}pietto\nshape User:\n    id: Int\n{FENCE}\n\n"
                "#### Detail\n\n- PIE-S2333 stays.\n"
            ),
            "notes.md": "### Misnamed\n",
            "76-s02-levels.md": "### A\n\n## B\n\n# C\n",
            "76-s03-start.md": "Text first.\n",
            "76-s04-code.md": f"### Code\n\n- {BARE} is refused.\n",
            "76-s05-format.md": f"### Format\n\n{FENCE}pietto\nshape User:\n  id: Int\n{FENCE}\n",
            "76-s06-newline.md": "### Newline\n\n- One.\n\n",
            "76-s07-fence.md": f"### Fence\n\n{FENCE}pietto\nshape User:\n",
            "native/90-l01-good.md": "### Native\n\n- Native only.\n",
            "native/90-l02-start.md": "Text first.\n",
            "native/notes.md": "### Misnamed\n",
        },
    )

    assert release_notes.main(["--root", str(root), "check"]) == 1
    assert capsys.readouterr().err.splitlines() == [
        "76-s02-levels.md: line 3: a ## heading",
        "76-s02-levels.md: line 5: a # heading",
        "76-s03-start.md: does not start with a ### heading",
        f"76-s04-code.md: bare diagnostic code {BARE}",
        "76-s05-format.md: line 3: the pietto block is not formatted",
        "76-s06-newline.md: does not end with exactly one newline",
        "76-s07-fence.md: line 3: unclosed ``` fence",
        "notes.md: not named <phase>-<slice>-<topic>.md",
        "native/90-l02-start.md: does not start with a ### heading",
        "native/notes.md: not named <phase>-<slice>-<topic>.md",
    ]
    for path in (root / "docs/release-notes.d").rglob("*.md"):
        if path.name not in {"README.md", "76-s01-good.md", "90-l01-good.md"}:
            path.unlink()
    assert release_notes.main(["--root", str(root), "check"]) == 0
    assert capsys.readouterr().out == "2 fragment(s) ok\n"


def test_assemble_writes_one_section_in_order_and_deletes_the_fragments(
    tmp_path: Path,
) -> None:
    root = _tree(
        tmp_path,
        {
            "100-s01-later.md": "### Phase100\n\n- Later.\n",
            "76-s10-tenth.md": "### Tenth\n\n- Ten.\n",
            "76-s02-zeta.md": "### Zeta\n\n- Z.\n",
            "76-s02-alpha.md": "### Alpha\n\n- A.\n\n#### Detail\n\n- D.\n",
            "native/90-l01-native.md": "### Native\n\n- Native only.\n",
        },
    )
    argv = ["--root", str(root), "assemble", "--version", "0.1.11"]

    assert release_notes.main([*argv, "--title", "New public alpha release notes"]) == 0
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == (
        "# Pietto release notes\n"
        "\n"
        "## New public alpha release notes — 0.1.11\n"
        "\n"
        "### Alpha\n\n- A.\n\n#### Detail\n\n- D.\n"
        "\n"
        "### Zeta\n\n- Z.\n"
        "\n"
        "### Tenth\n\n- Ten.\n"
        "\n"
        "### Native\n\n- Native only.\n"
        "\n"
        "### Phase100\n\n- Later.\n"
        "\n"
        "## Earlier public alpha release notes — 0.1.10\n"
        "\n"
        "### Earlier\n"
        "\n"
        "- Earlier.\n"
    )
    assert _names(root) == ["README.md", "native"]
    assert not any((root / "docs/release-notes.d/native").iterdir())


def test_check_and_assemble_refuse_a_native_fragment_named_as_another(
    tmp_path: Path,
) -> None:
    root = _tree(
        tmp_path, {"76-s01-x.md": "### X\n", "native/76-s01-x.md": "### Native X\n"}
    )
    problem = "native/76-s01-x.md: 76-s01-x.md is outside native/ too"

    assert release_notes.check(root) == [problem]
    assert release_notes.assemble(root, "0.1.11", "Title") == [problem]
    assert (root / "docs/release-notes.d/native/76-s01-x.md").is_file()
    assert (root / "docs/release-notes.d/76-s01-x.md").is_file()


def test_assemble_follows_the_archive_pointer_and_refuses_an_archived_version(
    tmp_path: Path,
) -> None:
    root = _tree(tmp_path, {"76-s01-alpha.md": "### Alpha\n\n- A.\n"})
    pointer = "# Pietto release notes\n\nThe earlier notes are archived.\n"
    (root / "docs/release-notes.md").write_text(pointer, encoding="utf-8")
    (root / "docs/release-notes-archive.md").write_text(NOTES, encoding="utf-8")

    assert release_notes.assemble(root, "0.1.10", "Again") == [
        "docs/release-notes-archive.md already has a 0.1.10 section"
    ]
    assert release_notes.assemble(root, "0.1.11", "New") == []
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == (
        f"{pointer}\n## New — 0.1.11\n\n### Alpha\n\n- A.\n"
    )
    assert _names(root) == ["README.md"]


def test_assemble_relocates_fragment_links_without_touching_code_literals(
    tmp_path: Path,
) -> None:
    root = _tree(
        tmp_path,
        {
            "76-s01-links.md": (
                "### Links\n\n"
                "[Float values](../language.md#float-values)\n"
                "[Results](../execution.md#results)\n"
                "[Capabilities](../capabilities.md)\n\n"
                "[Self](#links) [Pietto](https://example.test/pietto)\n\n"
                "`[Inline](../language.md#literal)`\n\n"
                f"{FENCE}markdown\n[Fence](../execution.md#literal)\n{FENCE}\n"
            )
        },
    )

    assert (
        release_notes.assemble(root, "0.1.11", "New public alpha release notes") == []
    )
    notes = (root / "docs/release-notes.md").read_text(encoding="utf-8")
    assert "[Float values](language.md#float-values)" in notes
    assert "[Results](execution.md#results)" in notes
    assert "[Capabilities](capabilities.md)" in notes
    assert "[Self](#links) [Pietto](https://example.test/pietto)" in notes
    assert f"`[Inline](../language.md#literal)`\n\n{FENCE}markdown\n" in notes
    assert "[Fence](../execution.md#literal)" in notes


# Forty code spans in one link text: a backtracking matcher takes hours on them.
KEYS = " ".join(f"`k{index}`" for index in range(40))


# Link text and code spans may run over the lines of one paragraph, but never
# out of it: a blank line or a new block ends the paragraph, as in CommonMark.
@pytest.mark.parametrize(
    ("link", "relocated"),
    [
        (
            "[the `../language.md` page](../language.md)",
            "[the `../language.md` page](language.md)",
        ),
        (
            "[the ``a`b`` page](../language.md)",
            "[the ``a`b`` page](language.md)",
        ),
        ("[the `a\nb` page](../language.md)", "[the `a\nb` page](language.md)"),
        ("[language\n  page](../language.md)", "[language\n  page](language.md)"),
        ('[x](../language.md\n"t")', '[x](language.md\n"t")'),
        ("`a\n[x](../language.md)`", "`a\n[x](../language.md)`"),
        (
            "``now()` x`` and\n[x](../language.md) `b`",
            "``now()` x`` and\n[x](language.md) `b`",
        ),
        ("``a [x](../language.md) `b`", "``a [x](language.md) `b`"),
        ("`a``b` [x](../language.md) `c`", "`a``b` [x](language.md) `c`"),
        ("`a\n\n[x](../language.md) `b`", "`a\n\n[x](language.md) `b`"),
        ("`a\n- [x](../language.md) `b`", "`a\n- [x](language.md) `b`"),
        ("`a\n1. [x](../language.md) `b`", "`a\n1. [x](language.md) `b`"),
        ("`a\n#### [x](../language.md) `b`", "`a\n#### [x](language.md) `b`"),
        ("`a\n> [x](../language.md) `b`", "`a\n> [x](language.md) `b`"),
        ("[x](../language.md\n\nnot a title)", "[x](../language.md\n\nnot a title)"),
        ("`a\n  - [x](../language.md) `b`", "`a\n  - [x](language.md) `b`"),
        ("`a\n2. [x](../language.md) `b`", "`a\n2. [x](../language.md) `b`"),
        (
            "`a\n- b `c\n2. [x](../language.md) `d`",
            "`a\n- b `c\n2. [x](language.md) `d`",
        ),
        (
            "`a\n- b\n\n  c `d\n2. [x](../language.md) `e`",
            "`a\n- b\n\n  c `d\n2. [x](language.md) `e`",
        ),
        (
            "`a\n#### b `c\n[x](../language.md) `d`",
            "`a\n#### b `c\n[x](language.md) `d`",
        ),
        ("`a\n***\n[x](../language.md) `b`", "`a\n***\n[x](language.md) `b`"),
        ("`a\n---\n[x](../language.md) `b`", "`a\n---\n[x](language.md) `b`"),
        ("`a\n===\n[x](../language.md) `b`", "`a\n===\n[x](language.md) `b`"),
        (
            "[`a`] b [x](../language.md) `c` [y](../language.md#z)",
            "[`a`] b [x](language.md) `c` [y](language.md#z)",
        ),
        (
            "[a `b` [x] `c](../language.md)` [y](../language.md)",
            "[a `b` [x] `c](../language.md)` [y](language.md)",
        ),
        (f"[{KEYS}] [x](../language.md)", f"[{KEYS}] [x](language.md)"),
        (
            f"`a\n{FENCE}\n[x](../language.md)\n{FENCE}\n[y](../language.md) `b`",
            f"`a\n{FENCE}\n[x](../language.md)\n{FENCE}\n[y](language.md) `b`",
        ),
        (
            "\n~~~\n`a\n~~~\n[x](../language.md) `b`",
            "\n~~~\n`a\n~~~\n[x](language.md) `b`",
        ),
        (
            f"1. `a\n   {FENCE}\n   b\n   {FENCE}\n   [x](../language.md) `c`",
            f"1. `a\n   {FENCE}\n   b\n   {FENCE}\n   [x](language.md) `c`",
        ),
        ("`a\n**\n[x](../language.md) `b`", "`a\n**\n[x](../language.md) `b`"),
        ("`a\n1) [x](../language.md) `b`", "`a\n1) [x](language.md) `b`"),
        ("`a\n#x\n[x](../language.md) `b`", "`a\n#x\n[x](../language.md) `b`"),
        ("[a] b](../language.md)", "[a] b](../language.md)"),
        (
            '[a](../language.md "[t](../language.md)")',
            '[a](language.md "[t](../language.md)")',
        ),
        ("[a](`x`)", "[a](release-notes.d/`x`)"),
        ("[a](`../language.md` b)", "[a](`../language.md` b)"),
        ("[a](../language.md `b)` c", "[a](../language.md `b)` c"),
    ],
    ids=[
        "inline-code",
        "inline-code-with-backtick",
        "inline-code-across-lines",
        "across-lines",
        "title-across-lines",
        "code-across-lines",
        "after-code-with-backtick",
        "after-unclosed-run",
        "after-code-with-run",
        "after-blank-line",
        "after-list-item",
        "after-ordered-item",
        "after-heading",
        "after-quote",
        "title-after-blank-line",
        "after-indented-item",
        "ordered-item-not-numbered-1",
        "after-next-item",
        "after-next-item-of-a-paragraph-in-a-list",
        "after-heading-line",
        "after-thematic-break",
        "after-setext-dashes",
        "after-setext-equals",
        "after-bracketed-code",
        "code-holding-link-syntax",
        "forty-code-spans",
        "after-fence",
        "after-tilde-fence",
        "after-indented-fence",
        "after-two-stars",
        "after-ordered-item-with-parenthesis",
        "after-hash-without-space",
        "bracket-before-link-text",
        "title-holding-link-syntax",
        "code-in-target",
        "unquoted-title",
        "title-into-code",
    ],
)
def test_assemble_relocates_links_whose_text_holds_code_or_spans_lines(
    tmp_path: Path, link: str, relocated: str
) -> None:
    root = _tree(tmp_path, {"76-s01-links.md": f"### Links\n\nSee {link}.\n"})

    assert (
        release_notes.assemble(root, "0.1.11", "New public alpha release notes") == []
    )
    notes = (root / "docs/release-notes.md").read_text(encoding="utf-8")
    assert f"See {relocated}.\n" in notes


@pytest.mark.parametrize(
    "link",
    [
        "[Unreleased](release-notes.d/76-s01-a.md)",
        "[`76-s01` notes](release-notes.d/76-s01-a.md)",
        "[Unreleased\nnotes](release-notes.d/76-s01-a.md)",
        "``now()` x`` and\n[Unreleased](release-notes.d/76-s01-a.md) `y`",
        "| `x |\n| [Unreleased](release-notes.d/76-s01-a.md) `y` |",
        "[`a`] b [Unreleased](release-notes.d/76-s01-a.md) `c` [y](other.md)",
        "a \\`b\n[Unreleased](release-notes.d/76-s01-a.md) `c`",
        "a `b\n<!-- c -->\n[Unreleased](release-notes.d/76-s01-a.md) `d`",
    ],
    ids=[
        "plain",
        "inline-code",
        "across-lines",
        "after-code-with-backtick",
        "after-table-row",
        "after-bracketed-code",
        "after-escaped-backtick",
        "after-html-line",
    ],
)
def test_assemble_requires_documentation_to_migrate_fragment_links(
    tmp_path: Path, link: str
) -> None:
    root = _tree(tmp_path, {"76-s01-a.md": "### A\n"})
    (root / "docs/capabilities.md").write_text(f"{link}\n", encoding="utf-8")

    problems = release_notes.assemble(root, "0.1.11", "New public alpha release notes")

    assert problems == [
        "docs/capabilities.md: link to a release-note fragment must be migrated to the "
        "assembled release-notes.md section"
    ]
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == NOTES
    assert _names(root) == ["76-s01-a.md", "README.md"]


def test_assemble_requires_the_root_readme_to_migrate_fragment_links(
    tmp_path: Path,
) -> None:
    root = _tree(tmp_path, {"76-s01-a.md": "### A\n"})
    (root / "README.md").write_text(
        "[Unreleased](docs/release-notes.d/76-s01-a.md)\n", encoding="utf-8"
    )

    problems = release_notes.assemble(root, "0.1.11", "New public alpha release notes")

    assert problems == [
        "README.md: link to a release-note fragment must be migrated to the "
        "assembled release-notes.md section"
    ]
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == NOTES
    assert _names(root) == ["76-s01-a.md", "README.md"]


@pytest.mark.parametrize(
    ("fragments", "version", "title", "problem"),
    [
        ({}, "0.1.11", "New", "no fragments to assemble"),
        ({"76-s01-a.md": "### A\n"}, "0.1.10", "New", "already has a 0.1.10 section"),
        ({"76-s01-a.md": "### A\n"}, "next", "New", "version 'next' is not X.Y.Z"),
        ({"76-s01-a.md": "### A\n"}, "0.1.11", " New", "is not one trimmed line"),
        ({"76-s01-a.md": "### A\n\n## B\n"}, "0.1.11", "New", "line 3: a ## heading"),
    ],
)
def test_assemble_refuses_and_changes_nothing(
    tmp_path: Path, fragments: dict[str, str], version: str, title: str, problem: str
) -> None:
    root = _tree(tmp_path, fragments)
    names = _names(root)

    problems = release_notes.assemble(root, version, title)

    assert len(problems) == 1 and problem in problems[0], problems
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == NOTES
    assert _names(root) == names


def test_assemble_rolls_back_when_a_fragment_cannot_be_removed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = _tree(
        tmp_path,
        {
            "76-s01-first.md": "### First\n\n- First.\n",
            "76-s02-second.md": "### Second\n\n- Second.\n",
        },
    )
    original_replace = os.replace

    def fail_second(source: str | Path, target: str | Path) -> None:
        if Path(source).name == "76-s02-second.md":
            raise OSError("cannot remove fragment")
        original_replace(source, target)

    monkeypatch.setattr(release_notes.os, "replace", fail_second)

    problems = release_notes.assemble(root, "0.1.11", "New public alpha release notes")

    assert problems == [
        "could not remove "
        + str(root / "docs/release-notes.d/76-s02-second.md")
        + ": cannot remove fragment"
    ]
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == NOTES
    assert _names(root) == ["76-s01-first.md", "76-s02-second.md", "README.md"]
    assert not list((root / "docs").glob(".release-notes-*"))


def test_assemble_removes_its_temporary_notes_if_staging_cannot_be_created(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = _tree(tmp_path, {"76-s01-a.md": "### A\n"})

    def fail_staging(**_: object) -> str:
        raise OSError("cannot stage fragments")

    monkeypatch.setattr(release_notes.tempfile, "mkdtemp", fail_staging)

    assert release_notes.assemble(root, "0.1.11", "New public alpha release notes") == [
        "could not stage release-note fragments: cannot stage fragments"
    ]
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == NOTES
    assert _names(root) == ["76-s01-a.md", "README.md"]
    assert not list((root / "docs").glob(".release-notes.md-*"))


def test_assemble_restores_fragments_if_replacing_notes_fails(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = _tree(tmp_path, {"76-s01-a.md": "### A\n"})
    original_replace = os.replace

    def fail_notes_replace(source: str | Path, target: str | Path) -> None:
        if Path(source).name.startswith(".release-notes.md-"):
            raise OSError("cannot replace notes")
        original_replace(source, target)

    monkeypatch.setattr(release_notes.os, "replace", fail_notes_replace)

    assert release_notes.assemble(root, "0.1.11", "New public alpha release notes") == [
        "could not update docs/release-notes.md: cannot replace notes"
    ]
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == NOTES
    assert _names(root) == ["76-s01-a.md", "README.md"]
    assert not list((root / "docs").glob(".release-notes-*"))


def test_assemble_reports_the_recovery_path_when_rollback_cannot_restore_a_fragment(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = _tree(
        tmp_path,
        {
            "76-s01-first.md": "### First\n\n- First.\n",
            "76-s02-second.md": "### Second\n\n- Second.\n",
        },
    )
    original_replace = os.replace

    def fail_move_and_restore(source: str | Path, target: str | Path) -> None:
        source_path = Path(source)
        if source_path.name == "76-s02-second.md":
            raise OSError("cannot remove fragment")
        if source_path.name == "76-s01-first.md" and source_path.parent.name.startswith(
            ".release-notes-fragments-"
        ):
            raise OSError("cannot restore fragment")
        original_replace(source, target)

    monkeypatch.setattr(release_notes.os, "replace", fail_move_and_restore)

    problems = release_notes.assemble(root, "0.1.11", "New public alpha release notes")

    recovery = next((root / "docs").glob(".release-notes-fragments-*"))
    assert problems == [
        "could not remove "
        + str(root / "docs/release-notes.d/76-s02-second.md")
        + ": cannot remove fragment",
        "could not restore "
        + str(root / "docs/release-notes.d/76-s01-first.md")
        + "; original bytes remain recoverable at "
        + str(recovery / "76-s01-first.md")
        + ": cannot restore fragment",
    ]
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == NOTES
    assert _names(root) == ["76-s02-second.md", "README.md"]
    assert (recovery / "76-s01-first.md").read_text(
        encoding="utf-8"
    ) == "### First\n\n- First.\n"
    assert not list((root / "docs").glob(".release-notes.md-*"))


# The release scripts. publish_release.py --execute runs here only against
# fakes of git, preflight, HTTP and uv, or up to one of its refusals; no test
# reads a credential or opens a network connection.

PUBLISH = REPO_ROOT / "scripts/publish_release.py"
COMMIT = "1" * 40
# Every 4-character window of each fake token's secret part holds an upper-case
# letter, so none can occur by chance in the script's own messages, paths,
# digests or the servers' URLs. The last two have the real public prefixes,
# split so that no secret scanner reads a token in this file.
GH, PYPI = "Qz7Xw3Vk9Pl2Mn8Rt4Yb6Cd", "Jd6Hs0Gq5Fa1Ec9Wu3Ox7Lk"
PAT = "github_pat" + (
    "_D0rY1mT2hO3cJ4xE5sZ6nU_F2tA3oV4jQ5eL6zG7uB8pW9kR0fM1aH2vC3qX4lS5gN6bI7wD8rY9mT0hO1"
)
PYPI_REAL = "pypi" + "-L8zG9uB0pW1kR2fM3aH4vC5qX6lS7gN8bI9wD0rY"
GH_VARIABLE, PYPI_VARIABLE = publish_release.TOKEN_VARIABLES
CRLF = {GH_VARIABLE: f"{GH}\r\n", PYPI_VARIABLE: f" {PYPI}\r\n"}
REAL = {GH_VARIABLE: f"{PAT}\n", PYPI_VARIABLE: f"{PYPI_REAL}\n"}
WHEEL_NAME = "pietto-7.8.9-cp313-abi3-win_amd64.whl"
WHEELS = {WHEEL_NAME: b"s"}
ASSETS = {
    **WHEELS,
    "SHA256SUMS": f"{hashlib.sha256(b's').hexdigest()}  {WHEEL_NAME}\n".encode(),
}
ECHO_UV = (1, f"Uploading {WHEEL_NAME}\n", f"error: token ending {PYPI[-7:]}\n")
QUIET_UV = (1, f"Uploading {WHEEL_NAME}\n", "error: rejected\n")


def _fragments(*tokens: str) -> set[str]:
    """Every 4-character window of each token that is not wholly inside its public prefix."""
    windows: set[str] = set()
    for token in tokens:
        start = max(
            (
                len(p) - 3
                for p in publish_release.PUBLIC_PREFIXES
                if token.startswith(p)
            ),
            default=0,
        )
        windows |= {token[i : i + 4] for i in range(start, len(token) - 3)}
    return windows


FRAGMENTS, REAL_FRAGMENTS = _fragments(GH, PYPI), _fragments(PAT, PYPI_REAL)


class _Run(NamedTuple):
    code: int
    output: str  # stdout, stderr and every file written
    calls: list[tuple[str, ...]]
    tokens: list[str | None]  # the token of each HTTP request
    uv_runs: list[tuple[list[str], dict[str, str], dict[str, str]]]
    inherited: list[str]  # the steps that ran while a token variable was set


WINDOWS_RUN = {
    "id": 8,
    "path": ".github/workflows/windows.yml",
    "event": "workflow_dispatch",
    "run_attempt": 1,
    "status": "completed",
    "conclusion": "success",
}
DAILY_RUN = WINDOWS_RUN | {"id": 6, "event": "schedule"}
RELEASE_RUN = WINDOWS_RUN | {"id": 11, "path": ".github/workflows/rust-release.yml"}
RELEASE_DAILY_RUN = RELEASE_RUN | {"id": 10, "event": "schedule"}


def _runs(
    url,
    run_id: object = 7,
    windows: list[dict] | None = None,
    release: list[dict] | None = None,
):
    """The runs of the commit: a green natural CI on push and, of every event, a
    green daily Windows run (id 6) and a green dispatched one (id 8), or the
    Windows runs given, and a green daily release-wheel run (id 10) and a green
    dispatched one (id 11), or the release-wheel runs given."""
    if "&event=push&" in url:
        runs = [
            WINDOWS_RUN
            | {"id": run_id, "path": ".github/workflows/ci.yml", "event": "push"}
        ]
    else:
        assert "&event=" not in url, url
        runs = [DAILY_RUN, WINDOWS_RUN] if windows is None else windows
        runs += [RELEASE_DAILY_RUN, RELEASE_RUN] if release is None else release
    return 200, json.dumps({"workflow_runs": runs}).encode()


def _jobs(url, run_id: object = 7, windows: int = 15, release: int = 13):
    count = windows if "/runs/8/" in url else release if "/runs/11/" in url else 21
    return 200, json.dumps(
        {"total_count": count, "jobs": [{"conclusion": "success"}] * count}
    ).encode()


def _zip(files: dict[str, bytes]) -> bytes:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name, content in files.items():
            archive.writestr(name, content)
    return buffer.getvalue()


ARTIFACT_ZIP = _zip(ASSETS)
ARTIFACT = {
    "name": f"release-wheels-{COMMIT}",
    "expired": False,
    "archive_download_url": "https://api.github.com/repos/MianliWang/pietto/actions/artifacts/11/zip",
    "digest": f"sha256:{hashlib.sha256(ARTIFACT_ZIP).hexdigest()}",
}


def _artifacts(url, artifacts: list[dict] | None = None, content: bytes = ARTIFACT_ZIP):
    """The release-wheel run's artifacts, and the zip of release-wheels-<commit>."""
    if url.endswith("/runs/11/artifacts?per_page=100"):
        listed = [ARTIFACT] if artifacts is None else artifacts
        return 200, json.dumps({"artifacts": listed}).encode()
    assert url == ARTIFACT["archive_download_url"], url
    return 200, content


def _github(
    url,
    token=None,
    method="GET",
    body=None,
    content_type=None,
    run_id: object = 7,  # a test may make it echo the token
    html_url="https://github.com/r",
):
    """GitHub and PyPI that accept every step before `uv publish`."""
    if "/actions/runs?" in url:
        return _runs(url, run_id)
    if url.endswith("/jobs?per_page=100"):
        return _jobs(url, run_id)
    if "/artifacts" in url:
        return _artifacts(url)
    if method == "POST":
        return 201, json.dumps(
            {"upload_url": "https://uploads.github.com/u{?name}", "id": 9}
        ).encode()
    if method == "PATCH":
        listed = [
            {"name": name, "browser_download_url": f"https://github.com/d/{name}"}
            for name in ASSETS
        ]
        return 200, json.dumps({"html_url": html_url, "assets": listed}).encode()
    if url.startswith("https://github.com/d/"):
        return 200, ASSETS[url.rsplit("/", 1)[1]]
    return 404, b"{}"


def _raising(url, token=None, *rest, **keywords):
    # http.client's message for a bad header quotes the header, token included.
    raise ValueError(f"Invalid header value b'Bearer {token}\\r'")


def _echoing(url, token=None, *rest, **keywords):
    return 401, f'{{"message": "Bad credentials", "sent": "{token}"}}'.encode()


def _forbidden(url, token=None, *rest, **keywords):
    return 403, (
        b'{"message": "Resource not accessible by personal access token", '
        b'"documentation_url": "https://docs.github.com/rest/actions"}'
    )


def _answering(body: bytes):
    return lambda *arguments, **keywords: (401, body)


def _quoting_preflight(*arguments):
    raise publish_release.Stop(f"git show: fatal: path {GH} does not exist")


def _crashing_preflight(*arguments):
    # Not a Stop: a malformed archive or pyproject.toml raises before the network.
    raise KeyError(f"pietto-7.8.9.dist-info/{GH}")


def _run(
    work: Path,
    environ: dict[str, str],
    http,
    *,
    uv: str | None = "/fake/bin/uv",
    uv_output: tuple[int, str, str] = ECHO_UV,
    preflight=None,
    execute: bool = True,
) -> _Run:
    """main(--execute, or a dry run) with fakes of git, preflight, HTTP and uv."""
    calls: list[tuple[str, ...]] = []
    tokens: list[str | None] = []
    uv_runs: list[tuple[list[str], dict[str, str], dict[str, str]]] = []
    inherited: list[str] = []

    def note_environment(step: str) -> None:
        if set(publish_release.TOKEN_VARIABLES) & os.environ.keys():
            inherited.append(step)

    def fake_git(repo, *args, binary=False):
        calls.append(("git", *args))
        note_environment(f"git {args[0]}")
        if args[0] == "rev-parse":
            return f"{COMMIT}\n"
        if args[0] == "ls-remote":
            return f"{COMMIT}\t{args[-1] if args[-1].endswith('^{}') else 'refs/heads/main'}\n"
        if args[0] == "for-each-ref":
            return f"{publish_release.NAME} <{publish_release.EMAIL}>\n"
        if args[0] in ("-c", "push"):  # tag -a, and its push
            return ""
        raise AssertionError(f"unexpected git {args}")

    def fake_preflight(*arguments):
        note_environment("preflight")
        return "T — 7.8.9", WHEELS, [], {"result": "PASS"}

    def recorded_http(
        url, token=None, method="GET", body=None, content_type="application/json"
    ):
        calls.append(("http", method, url))
        tokens.append(token)
        return http(url, token, method, body, content_type)

    def fake_uv(command, env, **keywords):
        uv_runs.append((command, env, dict(os.environ)))
        return subprocess.CompletedProcess(command, *uv_output)

    # A CI marker in this process's environment would stop every --execute run first.
    kept = {
        k: v for k, v in os.environ.items() if k not in publish_release.CI_VARIABLES
    }
    captured = io.StringIO()
    with (
        mock.patch.dict(os.environ, {**kept, **environ}, clear=True),
        mock.patch.object(publish_release, "git", fake_git),
        mock.patch.object(publish_release, "http", recorded_http),
        mock.patch.object(publish_release, "preflight", preflight or fake_preflight),
        mock.patch.object(publish_release.shutil, "which", {"uv": uv}.get),
        mock.patch.object(publish_release.subprocess, "run", fake_uv),
        contextlib.redirect_stdout(captured),
        contextlib.redirect_stderr(captured),
    ):
        code = publish_release.main(
            [
                "--repo",
                str(work),
                "--commit",
                "HEAD",
                "--tree",
                "2" * 40,
                "--version",
                "7.8.9",
                "--dist-dir",
                str(work),
                "--gate2-wheel",
                str(work / "gate2.whl"),
                "--gate2-run",
                str(work / "gate2"),
                "--out",
                str(work / "sums"),
                "--ci-jobs",
                "21",
                *(["--execute"] if execute else []),
            ]
        )
    written = "".join(
        path.read_text(errors="replace") for path in work.rglob("*") if path.is_file()
    )
    return _Run(code, captured.getvalue() + written, calls, tokens, uv_runs, inherited)


def _check(run: _Run, *expected: str, secret: set[str] = FRAGMENTS) -> None:
    leaked = sorted(fragment for fragment in secret if fragment in run.output)
    assert run.code == 1, run.output
    assert not leaked, ("token fragments in the output", len(leaked))
    assert not run.inherited, (
        "a token variable was in the environment during",
        run.inherited,
    )
    for text in expected:
        assert text in run.output, (text, run.output)


def test_publish_release_fake_tokens_cannot_occur_by_chance() -> None:
    assert all(
        any(c.isupper() for c in window) for window in FRAGMENTS | REAL_FRAGMENTS
    )


def test_publish_release_strips_the_tokens_and_hides_an_exception_message(
    tmp_path: Path,
) -> None:
    run = _run(tmp_path, CRLF, _raising)

    _check(run, "STOP ValueError (message not printed)")
    assert run.tokens == [GH], "the token reached http unstripped"


@pytest.mark.parametrize(
    ("environ", "http", "options", "expected", "secret"),
    [
        pytest.param(
            CRLF,
            _echoing,
            {},
            ("<withheld:",),
            FRAGMENTS,
            id="a stop message that quotes the token",
        ),
        pytest.param(
            CRLF,
            _echoing,
            {"preflight": _quoting_preflight},
            ("STOP <withheld:",),
            FRAGMENTS,
            id="a preflight stop that quotes the token",
        ),
        pytest.param(
            CRLF,
            _echoing,
            {"preflight": _crashing_preflight},
            ("STOP KeyError (message not printed)",),
            FRAGMENTS,
            id="a preflight exception that quotes the token",
        ),
        # A 500-byte cut before shown() left 7 characters of the token here.
        pytest.param(
            CRLF,
            _answering(b"x" * 493 + GH.encode() + b'"}'),
            {},
            ("<withheld:",),
            FRAGMENTS,
            id="an HTTP body that echoes the token from byte 493",
        ),
        pytest.param(
            CRLF,
            _answering(b'{"m": "' + GH[5:9].encode() + b'"}'),
            {},
            ("<withheld:",),
            FRAGMENTS,
            id="an HTTP body with exactly 4 characters of the token",
        ),
        pytest.param(
            CRLF,
            functools.partial(_github, run_id=f"7{GH}"),
            {"uv_output": QUIET_UV},
            ("<withheld:", "STOP uv publish exited 1"),
            FRAGMENTS,
            id="a CI run id that echoes the token",
        ),
        pytest.param(
            CRLF,
            functools.partial(_github, html_url=f"https://github.com/r/{GH}"),
            {"uv_output": QUIET_UV},
            ("<withheld:", "STOP uv publish exited 1"),
            FRAGMENTS,
            id="a release html_url that echoes the token",
        ),
        pytest.param(
            REAL,
            _forbidden,
            {},
            ("STOP HTTP 403", "docs.github.com"),
            REAL_FRAGMENTS,
            id="github_pat_ token, a 403 that links docs.github.com",
        ),
        pytest.param(
            REAL,
            _echoing,
            {},
            ("<withheld:",),
            REAL_FRAGMENTS,
            id="github_pat_ token, a stop message that quotes it",
        ),
        pytest.param(
            REAL,
            _answering(b'{"m": "' + PAT[10:14].encode() + b'"}'),
            {},
            ("<withheld:",),
            REAL_FRAGMENTS,
            id="github_pat_ token, 4 characters across its public prefix",
        ),
        pytest.param(
            REAL,
            _github,
            {
                "uv_output": (
                    1,
                    f"Uploading {WHEEL_NAME} to https://upload.pypi.org/legacy/\n",
                    "error: 403 Forbidden\n",
                )
            },
            (
                "https://upload.pypi.org/legacy/",
                "GitHub pre-release https://github.com/r",
                "STOP uv publish exited 1",
            ),
            REAL_FRAGMENTS,
            id="pypi- token, uv output that names upload.pypi.org",
        ),
    ],
)
def test_publish_release_execute_never_prints_a_token(
    tmp_path: Path, environ, http, options, expected: tuple[str, ...], secret: set[str]
) -> None:
    _check(_run(tmp_path, environ, http, **options), *expected, secret=secret)


def test_publish_release_gives_uv_only_its_token_and_the_pypi_upload_url(
    tmp_path: Path,
) -> None:
    run = _run(tmp_path, CRLF, _github)

    _check(run, "<withheld:", "STOP uv publish exited 1")
    ((command, env, environ),) = run.uv_runs
    assert command[0] == "/fake/bin/uv" and env["UV_PUBLISH_TOKEN"] == PYPI, (
        "uv or its token"
    )
    assert (
        command[command.index("--publish-url") + 1] == "https://upload.pypi.org/legacy/"
    ), command
    assert not set(publish_release.TOKEN_VARIABLES) & (env.keys() | environ.keys())


@pytest.mark.parametrize(
    ("environ", "options", "message", "calls"),
    [
        pytest.param(
            {**CRLF, GH_VARIABLE: f"{GH[:9]}\r{GH[9:]}"},
            {},
            "STOP PIETTO_RELEASE_GH_TOKEN is unset or not a token",
            [],
            id="a CR inside a token",
        ),
        pytest.param(
            {GH_VARIABLE: GH, PYPI_VARIABLE: ""},
            {},
            "STOP PIETTO_PYPI_TOKEN is unset or not a token",
            [],
            id="an empty token",
        ),
        pytest.param(
            {**CRLF, "CI": "true"},
            {},
            "STOP --execute is refused where CI or GITHUB_ACTIONS is set",
            [],
            id="CI",
        ),
        pytest.param(
            {**CRLF, "GITHUB_ACTIONS": "true"},
            {},
            "STOP --execute is refused where CI or GITHUB_ACTIONS is set",
            [],
            id="GitHub Actions",
        ),
        pytest.param(
            CRLF,
            {"uv": None},
            "STOP uv not found on PATH",
            [("git", "rev-parse", "HEAD^{commit}")],
            id="no uv on PATH",
        ),
    ],
)
def test_publish_release_execute_stops_before_any_action(
    tmp_path: Path,
    environ: dict[str, str],
    options,
    message: str,
    calls: list[tuple[str, ...]],
) -> None:
    run = _run(tmp_path, environ, _github, **options)

    _check(run, message)
    assert run.calls == calls


def test_publish_release_dry_run_keeps_a_preflight_traceback(tmp_path: Path) -> None:
    # A dry run reads no token, so an exception keeps its traceback.
    with pytest.raises(KeyError):
        _run(tmp_path, {}, _github, preflight=_crashing_preflight, execute=False)


def test_publish_release_checks_natural_ci_then_the_windows_and_release_runs() -> None:
    urls: list[str] = []

    def http(url, token=None, *rest):
        urls.append(url)
        return (_runs if "/actions/runs?" in url else _jobs)(url)

    with mock.patch.object(publish_release, "http", http):
        lines, run = publish_release.check_ci(COMMIT, 21, GH)

    assert run == 11
    assert lines == (
        "natural CI run 7 attempt 1: 21/21 jobs succeeded\n"
        "Windows run 8 attempt 1: 15/15 jobs succeeded\n"
        "release wheels run 11 attempt 1: 13/13 jobs succeeded\n"
    )
    assert [url.split("/actions/")[1] for url in urls] == [
        f"runs?head_sha={COMMIT}&event=push&branch=main&per_page=100",
        "runs/7/jobs?per_page=100",
        f"runs?head_sha={COMMIT}&branch=main&per_page=100",
        "runs/8/jobs?per_page=100",
        f"runs?head_sha={COMMIT}&branch=main&per_page=100",
        "runs/11/jobs?per_page=100",
    ]


@pytest.mark.parametrize(
    ("windows", "jobs", "stop"),
    [
        pytest.param([], 10, "Windows of 111111111111: []", id="no run"),
        pytest.param(
            [DAILY_RUN],
            15,
            "Windows of 111111111111: [(6, 'schedule', 1, 'completed', 'success')]",
            id="a daily run but no dispatched one",
        ),
        pytest.param(
            [WINDOWS_RUN | {"path": ".github/workflows/ci.yml"}],
            15,
            "Windows of 111111111111: []",
            id="another workflow's run",
        ),
        pytest.param(
            [WINDOWS_RUN | {"conclusion": "failure"}],
            15,
            "Windows of 111111111111: [(8, 'workflow_dispatch', 1, 'completed', 'failure')]",
            id="a failed run",
        ),
        pytest.param(
            [DAILY_RUN | {"conclusion": "failure"}, WINDOWS_RUN],
            15,
            "Windows of 111111111111: [(6, 'schedule', 1, 'completed', 'failure'), (8, ",
            id="a failed daily run before a green dispatch",
        ),
        pytest.param(
            [DAILY_RUN | {"status": "in_progress", "conclusion": None}, WINDOWS_RUN],
            15,
            "Windows of 111111111111: [(6, 'schedule', 1, 'in_progress', None), (8, ",
            id="a daily run still going beside a green dispatch",
        ),
        pytest.param(
            [DAILY_RUN | {"run_attempt": 2}, WINDOWS_RUN],
            15,
            "Windows of 111111111111: [(6, 'schedule', 2, 'completed', 'success'), (8, ",
            id="a rerun daily run beside a green dispatch",
        ),
        pytest.param(
            [WINDOWS_RUN | {"status": "in_progress", "conclusion": None}],
            15,
            "Windows of 111111111111: [(8, 'workflow_dispatch', 1, 'in_progress', None)]",
            id="a run still going",
        ),
        pytest.param(
            [WINDOWS_RUN | {"run_attempt": 2}],
            15,
            "Windows of 111111111111: [(8, 'workflow_dispatch', 2, 'completed', 'success')]",
            id="a rerun",
        ),
        pytest.param(
            [WINDOWS_RUN, WINDOWS_RUN | {"id": 9}],
            15,
            "Windows of 111111111111: [(8, 'workflow_dispatch', 1, 'completed', 'success'), (9, ",
            id="a second dispatch",
        ),
        pytest.param(
            [WINDOWS_RUN],
            14,
            "Windows run 8: 14 of 14 jobs succeeded, need 15/15",
            id="a job short",
        ),
    ],
)
def test_publish_release_needs_one_dispatched_windows_run_and_every_one_green(
    windows: list[dict], jobs: int, stop: str
) -> None:
    def http(url, token=None, *rest):
        if "/actions/runs?" in url:
            return _runs(url, windows=windows)
        return _jobs(url, windows=jobs)

    with (
        mock.patch.object(publish_release, "http", http),
        pytest.raises(publish_release.Stop) as stopped,
    ):
        publish_release.check_ci(COMMIT, 21, GH)
    assert str(stopped.value).startswith(stop)


@pytest.mark.parametrize(
    ("release", "jobs", "stop"),
    [
        pytest.param([], 13, "release wheels of 111111111111: []", id="no run"),
        pytest.param(
            [RELEASE_DAILY_RUN],
            13,
            "release wheels of 111111111111: [(10, 'schedule', 1, 'completed', 'success')]",
            id="a daily run but no dispatched one",
        ),
        pytest.param(
            [RELEASE_DAILY_RUN | {"conclusion": "failure"}, RELEASE_RUN],
            13,
            "release wheels of 111111111111: [(10, 'schedule', 1, 'completed', 'failure'), (11, ",
            id="a failed daily run before a green dispatch",
        ),
        pytest.param(
            [RELEASE_RUN | {"status": "in_progress", "conclusion": None}],
            13,
            "release wheels of 111111111111: [(11, 'workflow_dispatch', 1, 'in_progress', None)]",
            id="a run still going",
        ),
        pytest.param(
            [RELEASE_RUN | {"run_attempt": 2}],
            13,
            "release wheels of 111111111111: [(11, 'workflow_dispatch', 2, 'completed', 'success')]",
            id="a rerun",
        ),
        pytest.param(
            [RELEASE_RUN, RELEASE_RUN | {"id": 12}],
            13,
            "release wheels of 111111111111: [(11, 'workflow_dispatch', 1, 'completed', 'success'), (12, ",
            id="a second dispatch",
        ),
        pytest.param(
            [RELEASE_RUN],
            9,
            "release wheels run 11: 9 of 9 jobs succeeded, need 13/13",
            id="the wheels and compare without the installs",
        ),
    ],
)
def test_publish_release_needs_one_dispatched_release_wheel_run_and_every_one_green(
    release: list[dict], jobs: int, stop: str
) -> None:
    # After a green Windows run: the release wheels are held to the Windows rule.
    def http(url, token=None, *rest):
        if "/actions/runs?" in url:
            return _runs(url, release=release)
        return _jobs(url, release=jobs)

    with (
        mock.patch.object(publish_release, "http", http),
        pytest.raises(publish_release.Stop) as stopped,
    ):
        publish_release.check_ci(COMMIT, 21, GH)
    assert str(stopped.value).startswith(stop)


@pytest.mark.parametrize(
    ("run", "count", "stop"),
    [
        pytest.param(
            7,
            21,
            "natural CI run 7: 20 of 21 jobs succeeded, need 21/21",
            id="natural CI",
        ),
        pytest.param(
            8, 15, "Windows run 8: 14 of 15 jobs succeeded, need 15/15", id="Windows"
        ),
        pytest.param(
            11,
            13,
            "release wheels run 11: 12 of 13 jobs succeeded, need 13/13",
            id="release wheels",
        ),
    ],
)
def test_publish_release_needs_every_listed_job_successful(
    run: int, count: int, stop: str
) -> None:
    def http(url, token=None, *rest):
        if f"/runs/{run}/jobs" in url:
            jobs = [{"conclusion": "success"}] * (count - 1) + [
                {"conclusion": "failure"}
            ]
            return 200, json.dumps({"total_count": count, "jobs": jobs}).encode()
        return (_runs if "/actions/runs?" in url else _jobs)(url)

    with (
        mock.patch.object(publish_release, "http", http),
        pytest.raises(publish_release.Stop) as stopped,
    ):
        publish_release.check_ci(COMMIT, 21, GH)
    assert str(stopped.value) == stop


def _altered(name: str, content: bytes) -> bytes:
    return _zip(ASSETS | {name: content})


@pytest.mark.parametrize(
    ("artifacts", "content", "stop"),
    [
        pytest.param(
            [],
            ARTIFACT_ZIP,
            "release-wheel run 11: artifacts [], need one unexpired release-wheels-",
            id="no artifact",
        ),
        pytest.param(
            [ARTIFACT | {"expired": True}],
            ARTIFACT_ZIP,
            f"release-wheel run 11: artifacts [('release-wheels-{COMMIT}', True)]",
            id="an expired artifact",
        ),
        pytest.param(
            [ARTIFACT | {"name": "release-wheels-2222"}],
            ARTIFACT_ZIP,
            "release-wheel run 11: artifacts [('release-wheels-2222', False)]",
            id="another commit's artifact",
        ),
        pytest.param(
            [ARTIFACT],
            _altered(WHEEL_NAME, b"t"),
            f"artifact release-wheels-{COMMIT}: HTTP 200, sha256 ",
            id="a zip that is not the one GitHub recorded",
        ),
    ]
    + [
        pytest.param(
            [ARTIFACT | {"digest": f"sha256:{hashlib.sha256(altered).hexdigest()}"}],
            altered,
            f"artifact release-wheels-{COMMIT} differs from --dist-dir: {names}",
            id=label,
        )
        for label, altered, names in (
            ("a wheel's sha altered", _altered(WHEEL_NAME, b"t"), [WHEEL_NAME]),
            (
                "a SHA256SUMS line altered",
                _altered("SHA256SUMS", ASSETS["SHA256SUMS"].replace(b"  ", b" *")),
                ["SHA256SUMS"],
            ),
            (
                "an sdist beside the wheels",
                _altered("pietto-7.8.9.tar.gz", b"s"),
                ["pietto-7.8.9.tar.gz"],
            ),
            (
                "no SHA256SUMS",
                _zip({WHEEL_NAME: b"s"}),
                ["SHA256SUMS"],
            ),
        )
    ],
)
def test_publish_release_fetches_the_release_wheel_artifact_by_run_id(
    artifacts: list[dict], content: bytes, stop: str
) -> None:
    def http(url, token=None, *rest, altered: bool = True):
        assert token == GH
        return _artifacts(url, artifacts, content) if altered else _artifacts(url)

    with mock.patch.object(
        publish_release, "http", functools.partial(http, altered=False)
    ):
        assert publish_release.check_artifact(COMMIT, 11, GH, ASSETS) == (
            f"release-wheel run 11 artifact release-wheels-{COMMIT}: 2 files equal to --dist-dir\n"
        )
    with (
        mock.patch.object(publish_release, "http", http),
        pytest.raises(publish_release.Stop) as stopped,
    ):
        publish_release.check_artifact(COMMIT, 11, GH, ASSETS)
    assert str(stopped.value).startswith(stop), stopped.value


class _Response(io.BytesIO):
    status = 200


@pytest.mark.parametrize(
    ("url", "authorized"),
    [
        ("https://api.github.com/repos/x", True),
        ("https://uploads.github.com/u?name=a", True),
        ("https://evil.example/?api.github.com", False),
        ("https://api.github.com.evil.example/", False),
        ("https://evil.example/uploads.github.com/", False),
        ("http://api.github.com/repos/x", False),
        ("http://uploads.github.com/u?name=a", False),
    ],
)
def test_publish_release_sends_the_github_token_only_to_github(
    url: str, authorized: bool
) -> None:
    requests: list[urllib.request.Request] = []

    def urlopen(request: urllib.request.Request, timeout: float) -> _Response:
        requests.append(request)
        return _Response(b"{}")

    with mock.patch.object(publish_release.urllib.request, "urlopen", urlopen):
        publish_release.http(url, GH)

    (request,) = requests
    if authorized:
        assert request.unredirected_hdrs == {"Authorization": f"Bearer {GH}"}
        assert "Authorization" not in request.headers
    else:
        assert not request.has_header("Authorization")


# A commit that publish_release.py binds wheels to, and wheels in maturin's shape.
BLOBS = {
    "pyproject.toml": b'[project]\nname = "pietto"\nversion = "7.8.9"\nreadme = "README.md"\n'
    b'requires-python = ">=3.13"\nlicense-files = ["LICENSE"]\nkeywords = ["sql", "dsl"]\n'
    b'dependencies = ["a==1"]\n\n'
    b'[project.optional-dependencies]\nx = ["b==2", "a==1"]\n\n'
    b'[project.scripts]\npietto = "pietto.cli:main"\n',
    "README.md": b"r\n",
    "LICENSE": b"l\n",
    "src/pietto/cli.py": b"import sys\n",
    publish_release.RUST_VERSION: b'pub const _FALLBACK_VERSION: &str = "7.8.9";\n',
}
INFO = "pietto-7.8.9.dist-info/"
LICENSE = f"{INFO}licenses/LICENSE"
ENTRY_POINTS = b"[console_scripts]\npietto=pietto.cli:main\n\n"
HEAD = b"Metadata-Version: 2.4\nName: pietto\nVersion: 7.8.9\nRequires-Dist: a==1\n"
EXTRA_X = b"Requires-Dist: b==2 ; extra == 'x'\nRequires-Dist: a==1 ; extra == 'x'\nProvides-Extra: x\n"
METADATA = (
    HEAD + EXTRA_X + b"\n" + BLOBS["README.md"] + b"\n"
)  # headers, a blank line, README.md and the line end maturin adds
X86 = "manylinux_2_28_x86_64"
ABI = "cp313-abi3"
MARKER = b"0123456789abcdef" * 4


def _tags(platform: str) -> bytes:
    return (
        b"Wheel-Version: 1.0\nGenerator: maturin (1.16.0)\nRoot-Is-Purelib: false\n"
        + f"Tag: cp313-abi3-{platform}\n".encode()
    )


def _show(path: str, blobs: dict[str, bytes] = BLOBS) -> bytes:
    path = path.removeprefix(
        "./"
    )  # git reads rev:./path from the work tree's root, as -C repo sets it
    if path not in blobs:
        raise publish_release.Stop(f"no {path}")
    return blobs[path]


def _wheel(
    *extra: tuple[str, bytes],
    platform: str = X86,
    without: str = "",
    metadata: bytes = METADATA,
    license: bytes = BLOBS["LICENSE"],
    entry_points: bytes = ENTRY_POINTS,
    wheel_file: bytes | None = None,
    record: bytes | None = None,
    cli: bytes = BLOBS["src/pietto/cli.py"],
    marker: bytes = MARKER,
    date_time: tuple[int, int, int, int, int, int] = (1980, 1, 1, 0, 0, 0),
) -> bytes:
    """maturin's shape for platform; its RECORD lists each file member as written, unless record replaces it."""
    extension = "_native.pyd" if platform == "win_amd64" else "_native.abi3.so"
    members = [
        ("pietto/cli.py", cli),
        (f"pietto/{extension}", b"\x7fELF"),
        ("pietto/_native.marker", marker),
        (f"{INFO}METADATA", metadata),
        (f"{INFO}WHEEL", wheel_file or _tags(platform)),
        (f"{INFO}entry_points.txt", entry_points),
        (LICENSE, license),
        *extra,
    ]
    members = [(name, content) for name, content in members if name != without]

    def digest(content: bytes) -> str:
        return (
            base64.urlsafe_b64encode(hashlib.sha256(content).digest())
            .rstrip(b"=")
            .decode()
        )

    written = "".join(
        f"{name},sha256={digest(content)},{len(content)}\n"
        for name, content in members
        if not name.endswith("/")
    )
    buffer = io.BytesIO()
    # A duplicate name warns.
    with (
        warnings.catch_warnings(action="ignore"),
        zipfile.ZipFile(buffer, "w") as archive,
    ):
        for name, content in [
            *members,
            (f"{INFO}RECORD", record or f"{written}{INFO}RECORD,,\n".encode()),
        ]:
            archive.writestr(zipfile.ZipInfo(name, date_time), content)
    return buffer.getvalue()


W = f"wheel {X86}"
WHEEL_MESSAGE = (
    f"{W} WHEEL is not Root-Is-Purelib: false with the one Tag cp313-abi3-{X86}"
)
BINDING_CASES = [
    ("maturin's shape", _wheel(), []),
    (
        "a wheel without a tracked file",
        _wheel(without="pietto/cli.py"),
        [f"{W} lacks src/pietto/cli.py"],
    ),
    (
        "a file outside the commit",
        _wheel(("pietto/notes.txt", b"n")),
        [f"{W} pietto/notes.txt differs from the commit"],
    ),
    (
        "a wheel without its extension",
        _wheel(without="pietto/_native.abi3.so"),
        [f"{W} lacks pietto/_native.abi3.so"],
    ),
    (
        "a Windows extension in a Linux wheel",
        _wheel(("pietto/_native.pyd", b"MZ")),
        [f"{W} pietto/_native.pyd differs from the commit"],
    ),
    (
        "a wheel without its implementation marker",
        _wheel(without="pietto/_native.marker"),
        [f"{W} lacks pietto/_native.marker"],
    ),
    (
        "a marker that is not a code identity",
        _wheel(marker=MARKER.upper()),
        [f"{W} pietto/_native.marker is not a code identity"],
    ),
    (
        "an unknown dist-info member",
        _wheel(("pietto-7.8.9.dist-info/evil.pth", b"import os\n")),
        [
            f"{W} member pietto-7.8.9.dist-info/evil.pth is neither under pietto/ nor a known dist-info member"
        ],
    ),
    (
        "a second entry_points.txt",
        _wheel(
            (
                "pietto-7.8.9.dist-info/entry_points.txt",
                b"[console_scripts]\nx = os:system\n",
            )
        ),
        [
            f"{W} has duplicate members",
            f"{W} entry_points.txt differs from the commit's pyproject.toml scripts",
            f"{W} RECORD does not list each file member's sha256 and size",
        ],
    ),
    (
        "a description from another README",
        _wheel(metadata=HEAD + EXTRA_X + b"\nother\n\n"),
        [f"{W} METADATA description is not the commit's README.md"],
    ),
    (
        "a description without maturin's line end",
        _wheel(metadata=HEAD + EXTRA_X + b"\n" + BLOBS["README.md"]),
        [f"{W} METADATA description is not the commit's README.md"],
    ),
    (
        "another version",
        _wheel(metadata=METADATA.replace(b"7.8.9", b"7.8.8")),
        [f"{W} METADATA has another Version"],
    ),
    (
        "another Requires-Dist",
        _wheel(metadata=HEAD + b"Requires-Dist: evil==1\n" + EXTRA_X + b"\nr\n\n"),
        [f"{W} METADATA Requires-Dist differs from the commit's pyproject.toml"],
    ),
    (
        "no Provides-Extra",
        _wheel(
            metadata=HEAD + EXTRA_X.replace(b"Provides-Extra: x\n", b"") + b"\nr\n\n"
        ),
        [f"{W} METADATA Provides-Extra differs from the commit's pyproject.toml"],
    ),
    (
        "a wheel without a license file",
        _wheel(without=LICENSE),
        [f"{W} lacks {LICENSE}"],
    ),
    (
        "a wheel license file that is not the commit's",
        _wheel(license=b"other\n"),
        [f"{W} {LICENSE} differs from the commit"],
    ),
    (
        "a member named through ./",
        _wheel(("pietto/./cli.py", BLOBS["src/pietto/cli.py"])),
        [f"{W} member pietto/./cli.py has an empty, . or .. path component"],
    ),
    (
        "a member named through ..",
        _wheel(("pietto/../cli.py", BLOBS["src/pietto/cli.py"])),
        [f"{W} member pietto/../cli.py has an empty, . or .. path component"],
    ),
    # odd() drops a trailing / and the content check skips directory members.
    (
        "a directory member with content",
        _wheel(("pietto/cli.py/", b"x = 2\n")),
        [f"{W} directory member pietto/cli.py/ has content or no file member under it"],
    ),
    (
        "an empty directory member without a file under it",
        _wheel(("pietto/b/", b"")),
        [f"{W} directory member pietto/b/ has content or no file member under it"],
    ),
    (
        "an extra console script",
        _wheel(
            entry_points=ENTRY_POINTS.replace(b"\n\n", b"\npip=pietto.cli:main\n\n")
        ),
        [f"{W} entry_points.txt differs from the commit's pyproject.toml scripts"],
    ),
    (
        "a wheel tagged for another platform",
        _wheel(wheel_file=_tags("manylinux_2_28_aarch64")),
        [WHEEL_MESSAGE],
    ),
    (
        "the pure wheel's tag",
        _wheel(wheel_file=_tags("x").replace(b"cp313-abi3-x", b"py3-none-any")),
        [WHEEL_MESSAGE],
    ),
    (
        "a purelib wheel",
        _wheel(wheel_file=_tags(X86).replace(b": false", b": true")),
        [WHEEL_MESSAGE],
    ),
    (
        "a RECORD that is not the members'",
        _wheel(record=f"pietto/cli.py,sha256=x,6\n{INFO}RECORD,,\n".encode()),
        [f"{W} RECORD does not list each file member's sha256 and size"],
    ),
]


@pytest.mark.parametrize(
    ("wheel", "expected"),
    [pytest.param(wheel, expected, id=name) for name, wheel, expected in BINDING_CASES],
)
def test_publish_release_binds_each_wheel_to_the_commit(
    wheel: bytes, expected: list[str]
) -> None:
    assert (
        publish_release.binding_problems(
            _show, wheel, ABI, X86, "7.8.9", ["src/pietto/cli.py"]
        )
        == expected
    )


def test_publish_release_binds_the_windows_wheel_to_its_own_extension() -> None:
    def problems(wheel: bytes) -> list[str]:
        return publish_release.binding_problems(
            _show, wheel, ABI, "win_amd64", "7.8.9", ["src/pietto/cli.py"]
        )

    assert problems(_wheel(platform="win_amd64")) == []
    assert problems(
        _wheel(("pietto/_native.abi3.so", b"\x7fELF"), platform="win_amd64")
    ) == ["wheel win_amd64 pietto/_native.abi3.so differs from the commit"]


def test_publish_release_knows_the_license_members_from_license_files() -> None:
    blobs = BLOBS | {
        "pyproject.toml": BLOBS["pyproject.toml"].replace(
            b'["LICENSE"]', b'["LICENSE", "LICENSES/D/x.txt"]'
        ),
        "LICENSES/D/x.txt": b"x\n",
    }
    directories = ("licenses/LICENSES/", "licenses/LICENSES/D/")
    wheel = _wheel(
        (f"{INFO}licenses/", b""),
        *((f"{INFO}{d}", b"") for d in directories),
        (f"{INFO}licenses/LICENSES/D/x.txt", b"x\n"),
    )

    def problems(show) -> list[str]:
        return publish_release.binding_problems(
            show, wheel, ABI, X86, "7.8.9", ["src/pietto/cli.py"]
        )

    assert problems(functools.partial(_show, blobs=blobs)) == []
    assert problems(_show) == [
        f"{W} member {INFO}{name} is neither under pietto/ nor a known dist-info member"
        for name in (*directories, "licenses/LICENSES/D/x.txt")
    ]


@pytest.mark.parametrize(
    ("release", "expected"),
    [
        pytest.param(
            _wheel(date_time=(2026, 12, 9, 12, 0, 0)),
            [],
            id="only the time stamps differ",
        ),
        pytest.param(
            _wheel(cli=b"import os\n"),
            [
                f"{W} pietto/cli.py differs from Gate 2's wheel",
                f"{W} {INFO}RECORD differs from Gate 2's wheel",
            ],
            id="a member's content",
        ),
        pytest.param(
            _wheel(("pietto/x.py", b"")),
            [f"{W} member list is not Gate 2's wheel's; in one only: ['pietto/x.py']"],
            id="an extra member",
        ),
        pytest.param(
            _wheel(without="pietto/cli.py"),
            [
                f"{W} member list is not Gate 2's wheel's; in one only: ['pietto/cli.py']"
            ],
            id="a missing member",
        ),
    ],
)
def test_publish_release_reads_the_linux_wheel_against_gate2s_by_members_and_contents(
    release: bytes, expected: list[str]
) -> None:
    assert publish_release.gate2_problems(release, _wheel()) == expected


# The preflight's git grep -E patterns, read here by Python re: these are the same in both dialects.
FILL, PLACEHOLDER, MAIN_LINK, PLANNED = publish_release.STALE


@pytest.mark.parametrize(
    ("pattern", "hits", "misses"),
    [
        (
            FILL,
            ("- LEAD: add each", "[x](#ANCHOR)", "  REHEARSAL-PLACEHOLDER state S06's"),
            ("the lead: x", "#anchor", "REHEARSAL"),
        ),
        (
            PLACEHOLDER,
            (
                "<BATCH-HEAD>",
                "<D76.12-RULING>",
                "<INT1-AD78.02-ROW>",
                "<P79-S06-RESULT>",
                "x <PL-0200-ROW>.",
            ),
            # Angle-bracket words that the documents hold.
            ("<PHASE>", "<N>", "<NA>", "<KIND>", "<a-b>", "<B->"),
        ),
        (
            MAIN_LINK,
            ("https://github.com/MianliWang/pietto/tree/main/docs",),
            ("https://github.com/MianliWang/pietto/blob/v7.8.9/docs/x.md",),
        ),
        (
            PLANNED,
            (
                "Construction state: PLANNED. S02 lands",
                "qualification. Until S04 lands the route, a compiled",
            ),
            ("Construction state: IMPLEMENTED", "Until S04 landed the route"),
        ),
    ],
)
def test_publish_release_stale_text_patterns(
    pattern: str, hits: tuple[str, ...], misses: tuple[str, ...]
) -> None:
    assert all(re.search(pattern, text) for text in hits)
    assert not any(re.search(pattern, text) for text in misses)


def test_publish_release_preflight_finds_no_stale_text_in_this_tree() -> None:
    # Between releases only README's links to main match; `release_prep.py bump` pins them.
    hits = [
        f"{path.relative_to(REPO_ROOT)}:{number} matches {pattern}"
        for pattern, roots in publish_release.STALE.items()
        if pattern != MAIN_LINK
        for root in roots
        for path in [REPO_ROOT / root, *sorted((REPO_ROOT / root).rglob("*"))]
        if path.is_file()
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1)
        if re.search(pattern, line)
    ]
    assert hits == []


def _environment(**extra: str) -> dict[str, str]:
    """This environment without tokens, CI markers, GIT_ variables or the user's git configuration."""
    skip = {*publish_release.TOKEN_VARIABLES, *publish_release.CI_VARIABLES}
    kept = {
        k: v
        for k, v in os.environ.items()
        if k not in skip and not k.startswith("GIT_")
    }
    return {
        **kept,
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_CONFIG_NOSYSTEM": "1",
        **extra,
    }


def _release_ready(
    tmp_path: Path, extra: dict[str, bytes] | None = None
) -> tuple[Path, str, str, Path]:
    """A repository whose HEAD is release 7.8.9, its commit and tree, and the release's dist
    directory as the release-wheel run's artifact holds it; Gate 2's wheel is tmp_path/gate2.whl."""
    repo, dist = tmp_path / "repo", tmp_path / "dist"
    files = {
        **BLOBS,
        "docs/release-notes.md": "# Notes\n\n## Title — 7.8.9\n".encode(),
        "docs/release-notes.d/README.md": b"# Fragments\n",
        **(extra or {}),
    }
    for path, content in files.items():
        (repo / path).parent.mkdir(parents=True, exist_ok=True)
        (repo / path).write_bytes(content)
    identity = (
        "-c",
        f"user.name={publish_release.NAME}",
        "-c",
        f"user.email={publish_release.EMAIL}",
    )
    for command in (
        ("init", "-q"),
        ("add", "-A"),
        (*identity, "commit", "-q", "-m", "Release 7.8.9"),
    ):
        subprocess.run(
            ("git", "-C", str(repo), *command), env=_environment(), check=True
        )
    commit, tree = subprocess.run(
        ("git", "-C", str(repo), "rev-parse", "HEAD", "HEAD^{tree}"),
        env=_environment(),
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split()
    dist.mkdir()
    wheels = {
        f"pietto-7.8.9-cp313-abi3-{p}.whl": _wheel(platform=p)
        for p in publish_release.PLATFORMS
    }
    for name, content in wheels.items():
        (dist / name).write_bytes(content)
    (dist / "SHA256SUMS").write_bytes(publish_release.sums_of(wheels))
    (tmp_path / "gate2.whl").write_bytes(_wheel(date_time=(2026, 12, 9, 12, 0, 0)))
    _validation_run(tmp_path, commit, tree)
    return repo, commit, tree, dist


def _validation_run(root: Path, commit: str, tree: str) -> None:
    logs = root / "gate2/logs"
    logs.mkdir(parents=True)
    digest = hashlib.sha256((root / "gate2.whl").read_bytes()).hexdigest()
    summary = "================ 3 passed, 1 skipped in 1.50s =================\n"
    (logs.parent / "RESULT").write_bytes(b"PASS\n")
    (logs / "validate.exit").write_bytes(b"0\n")
    (logs / "launcher.log").write_bytes(
        (
            f"00:00:00Z head={commit} tree={tree}\n"
            "00:11:00Z END validate rc=0 wall=120s\n"
            "  validate         0   120\n"
            f"wheel: {digest}  /private local path not for the summary/{X86_WHEEL}\n"
            f"{summary}"
            f"00:12:00Z GATE2 PASS example {commit} {tree}\n"
        ).encode()
    )
    (logs / "validate.log").write_bytes(
        (
            f"[validate] wheel {X86_WHEEL} sha256={digest}\n"
            "platform linux -- Python 3.13.13, pytest-9.2.0, pluggy-1.6.0\n"
            "2 workers [4 items]\n\n..    [ 50%]\n.s    [100%]\n"
            f"{summary}"
            "[validate] tests completed in 2.000s\n"
            "[validate] total completed in 119.999s\n"
        ).encode()
    )


def _publish(
    tmp_path: Path, repo: Path, tree: str, dist: Path, *options: str, **environment: str
):
    """scripts/publish_release.py as the release checklist runs it."""
    arguments = (
        "--repo",
        repo,
        "--commit",
        "HEAD",
        "--tree",
        tree,
        "--version",
        "7.8.9",
        "--dist-dir",
        dist,
        "--gate2-wheel",
        tmp_path / "gate2.whl",
        "--gate2-run",
        tmp_path / "gate2",
        "--out",
        tmp_path / "sums",
        "--ci-jobs",
        "30",
        *options,
    )
    return subprocess.run(
        (sys.executable, "-I", "-B", str(PUBLISH), *map(str, arguments)),
        env=_environment(**environment),
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )


def test_signed_handoff_covers_tag_commit_wheels_and_gate(tmp_path: Path) -> None:
    """No key or signing operation. Inspect exactly what reaches OpenSSH."""
    from unittest.mock import patch

    from scripts import verify_candidate

    commit, sums, gate = "a" * 40, "b" * 64, "c" * 64
    signers = tmp_path / "signers"
    signers.touch()
    message = (
        f"object {commit}\ntype commit\ntag v0.2.42\ntagger Reviewer <{publish_release.EMAIL}> 1 +0000\n\n"
        f"pietto 0.2.42\n\nSHA256SUMS-SHA256: {sums}\nGate2-SHA256: {gate}\n"
    ).encode()
    signature = b"-----BEGIN SSH SIGNATURE-----\ninvalid\n-----END SSH SIGNATURE-----\n"

    def inspect(command, *, input, check):
        assert command[:-1] == [
            "ssh-keygen",
            "-Y",
            "verify",
            "-f",
            str(signers.resolve()),
            "-I",
            "pietto-release",
            "-n",
            "git",
            "-s",
        ]
        assert Path(command[-1]).read_bytes() == signature
        assert input == message and check is True

    def verify(raw: bytes) -> None:
        verify_candidate.verify_tag(raw, "0.2.42", commit, sums, gate, signers)

    with patch.object(
        verify_candidate.subprocess, "run", side_effect=inspect
    ) as runner:
        verify(message + signature)
        runner.assert_called_once()
        runner.reset_mock()
        for mismatch in (
            message,
            message + signature * 2,
            message + signature + b"extra\n",
            *(
                message.replace(before, after) + signature
                for before, after in (
                    (b"type commit", b"type tag"),
                    (b"tag v0.2.42", b"tag v0.2.43"),
                    (commit.encode(), b"d" * 40),
                    (sums.encode(), b"d" * 64),
                    (gate.encode(), b"d" * 64),
                )
            ),
        ):
            with pytest.raises(ValueError):
                verify(mismatch)
        runner.assert_not_called()
        runner.side_effect = subprocess.CalledProcessError(1, "ssh-keygen")
        with pytest.raises(subprocess.CalledProcessError):
            verify(message + signature)


def test_candidate_stages_only_the_authenticated_bytes(tmp_path: Path) -> None:
    from unittest.mock import patch

    from scripts import verify_candidate as candidate

    dist = tmp_path / "dist"
    dist.mkdir()
    commit = "a" * 40
    stage = tmp_path / "stage"
    sums = dist / "SHA256SUMS"
    wheels = {"example.whl": b"original"}
    sums.write_bytes(publish_release.sums_of(wheels))
    project = '[project]\nversion = "0.2.42"\nrequires-python = ">=3.13"'
    with (
        patch.object(
            candidate.inventory.publisher,
            "git",
            side_effect=[commit, project, b"tag"] * 4,
        ),
        patch.object(candidate, "verify_tag") as check,
        patch.object(candidate.inventory, "wheel_inputs", return_value=wheels),
    ):

        def stage_files() -> None:
            candidate.verify(commit, dist, "f" * 64, tmp_path / "signers", stage)

        check.side_effect = ValueError("unsigned")
        with pytest.raises(ValueError, match="unsigned"):
            stage_files()
        assert not stage.exists()
        check.side_effect = None
        sums.write_bytes(b"replaced")
        with pytest.raises(ValueError, match="wheel set changed"):
            stage_files()
        assert not stage.exists()
        sums.write_bytes(publish_release.sums_of(wheels))
        stage_files()
        assert {file.name: file.read_bytes() for file in stage.iterdir()} == wheels
        with pytest.raises(FileExistsError):
            stage_files()


def test_publish_release_dry_run_of_a_release_ready_commit(tmp_path: Path) -> None:
    repo, commit, tree, dist = _release_ready(tmp_path)

    result = _publish(tmp_path, repo, tree, dist)

    names = sorted(
        f"pietto-7.8.9-cp313-abi3-{p}.whl" for p in publish_release.PLATFORMS
    )
    sums = "".join(
        f"{hashlib.sha256((dist / name).read_bytes()).hexdigest()}  {name}\n"
        for name in names
    )
    assert (result.returncode, result.stderr) == (0, "")
    assert (tmp_path / "sums/SHA256SUMS").read_text(encoding="utf-8") == sums
    assert (dist / "SHA256SUMS").read_text(encoding="utf-8") == sums
    record = json.loads((tmp_path / "sums/gate2.json").read_bytes())
    assert record == {
        "commit": commit,
        "tree": tree,
        "result": "PASS",
        "python": "3.13.13",
        "passed": 3,
        "skipped": 1,
        "collected": 4,
        "wheel": X86_WHEEL,
        "wheel_sha256": hashlib.sha256(
            (tmp_path / "gate2.whl").read_bytes()
        ).hexdigest(),
        **{
            f"{name}_sha256": hashlib.sha256(
                (tmp_path / f"gate2/logs/{name}.log").read_bytes()
            ).hexdigest()
            for name in ("launcher", "validate")
        },
    }
    assert result.stdout.startswith(
        f"DRY RUN: pietto 7.8.9 from {commit} (Gate 2 tree {tree})\n"
    )
    assert "blob/v7.8.9/docs/release-notes.md#title--789" in result.stdout
    assert result.stdout.endswith(
        "comparator self-check passed; no credential read, no network used\n"
    )


@pytest.mark.parametrize(
    ("file", "before", "after"),
    [
        ("RESULT", b"PASS", b"FAILED"),
        ("logs/validate.exit", b"0", b"1"),
        ("logs/launcher.log", b"head=", b"head=f"),
        ("logs/launcher.log", b"PASS example ", b"PASS example f"),
        ("logs/launcher.log", b"tree=", b"tree=f"),
        ("logs/launcher.log", b"GATE2 PASS", b"GATE2 FAILED"),
        ("logs/launcher.log", b"rc=0", b"rc=1"),
        ("logs/launcher.log", b"0   120", b"1   120"),
        ("logs/launcher.log", b"wheel: ", b"wheel: f"),
        ("logs/launcher.log", b"7.8.9-", b"7.8.8-"),
        ("logs/launcher.log", b"3 passed", b"4 passed"),
        ("logs/validate.log", b"119.999s", b"119.999s\n1 failed in 0.10s"),
        ("logs/validate.log", b"119.999s", b""),
        ("logs/validate.log", b"3.13.13", b"3.14.5"),
        (
            "logs/validate.log",
            b"platform linux",
            b"platform linux -- Python 3.14.5, pytest-9\nplatform linux",
        ),
        ("logs/validate.log", b"2 workers", b"0 workers"),
        ("logs/validate.log", b"100%", b"98%"),
        ("logs/validate.log", b"1.50s ===", b"1.50s ===\n==== 1 failed in 0.10s ==="),
        ("logs/validate.log", b"7.8.9-", b"7.8.8-"),
        ("logs/validate.log", b"sha256=", b"sha256=f"),
        ("logs/validate.log", b".s ", b".. "),
        ("logs/validate.log", b"4 items", b"5 items"),
        ("logs/validate.log", b"3 passed", b"2 passed"),
        ("logs/validate.log", b"1 skipped", b"2 skipped"),
        ("logs/validate.log", b"2 workers", b"2 workers [4 items]\n2 workers"),
        ("logs/validate.log", b"1 skipped", b"1 skipped, 1 failed"),
    ],
)
def test_gate2_rejects_inconsistent_records(tmp_path, file, before, after):
    commit, tree = "1" * 40, "2" * 40
    (tmp_path / "gate2.whl").write_bytes(b"wheel")
    _validation_run(tmp_path, commit, tree)
    run = tmp_path / "gate2"
    target = run / file
    data = target.read_bytes()
    assert before in data
    target.write_bytes(data.replace(before, after, 1))
    with pytest.raises(publish_release.Stop):
        publish_release.gate2_record(run, commit, tree, X86_WHEEL, b"wheel")


def test_publish_release_requires_gate2_logs_before_publication(tmp_path):
    repo, _, tree, dist = _release_ready(tmp_path)
    (tmp_path / "gate2/logs/validate.log").unlink()
    result = _publish(tmp_path, repo, tree, dist)
    assert result.returncode == 1
    assert "missing or unreadable Gate 2 evidence" in result.stderr
    assert not (tmp_path / "sums/gate2.json").exists()


def test_publish_release_dry_run_reports_each_preflight_problem(tmp_path: Path) -> None:
    repo, commit, tree, dist = _release_ready(
        tmp_path,
        {
            "docs/x.md": b"- LEAD: fill\n",
            "docs/release-notes.d/81-p14-x.md": b"### X\n",
            "docs/release-notes.d/native/90-l01-x.md": b"### Native\n",
        },
    )

    result = _publish(tmp_path, repo, "2" * 40, dist)

    assert result.returncode == 1
    assert result.stderr.splitlines() == [
        f"PREFLIGHT the tree of {commit[:12]} is {tree}, not the Gate 2 tree {'2' * 40}",
        "PREFLIGHT fragments not assembled: ['81-p14-x.md', 'native']",
        "PREFLIGHT docs/x.md:1:- LEAD: fill matches LEAD:|#ANCHOR|REHEARSAL-PLACEHOLDER",
    ]
    assert (tmp_path / "sums/SHA256SUMS").is_file()


def _alter(tmp_path: Path, dist: Path, mutant: str) -> None:
    if mutant == "sha":
        sums = (dist / "SHA256SUMS").read_bytes()
        (dist / "SHA256SUMS").write_bytes(b"0" * 64 + sums[64:])
    elif mutant == "sdist":
        (dist / "pietto-7.8.9.tar.gz").write_bytes(b"s")
    elif mutant == "gate2":
        (tmp_path / "gate2.whl").write_bytes(_wheel(cli=b"import os\n"))


@pytest.mark.parametrize(
    ("mutant", "extra", "stderr"),
    [
        pytest.param(
            "sha",
            {},
            "PREFLIGHT SHA256SUMS is not the wheels' sha256; lines in one only: ['0000000000",
            id="a sha altered",
        ),
        pytest.param(
            "sdist",
            {},
            "STOP {dist} must hold exactly ['pietto-7.8.9-cp313-abi3-macosx_11_0_arm64.whl', "
            "'pietto-7.8.9-cp313-abi3-manylinux_2_28_aarch64.whl', "
            "'pietto-7.8.9-cp313-abi3-manylinux_2_28_x86_64.whl', "
            "'pietto-7.8.9-cp313-abi3-win_amd64.whl'] and SHA256SUMS, holds [",
            id="an sdist present",
        ),
        pytest.param(
            "",
            {"pyproject.toml": BLOBS["pyproject.toml"].replace(b">=3.13", b">=3.12")},
            "STOP {dist} must hold exactly ['pietto-7.8.9-cp312-abi3-macosx_11_0_arm64.whl', ",
            id="wheels whose abi3 floor is not requires-python",
        ),
        pytest.param(
            "",
            {
                "pyproject.toml": BLOBS["pyproject.toml"].replace(
                    b'">=3.13"', b'">=3.13,<4"'
                )
            },
            "STOP requires-python '>=3.13,<4' at ",
            id="a requires-python that is not >=3.N",
        ),
        pytest.param(
            "",
            {
                publish_release.RUST_VERSION: b'pub const _FALLBACK_VERSION: &str = "7.8.8";\n'
            },
            f"PREFLIGHT {publish_release.RUST_VERSION} fallback version differs\n",
            id="a Rust version mismatch",
        ),
        pytest.param(
            "",
            {"src/pietto/cli.py": b'_FALLBACK_VERSION = "7.8.8"\n'},
            "PREFLIGHT wheel macosx_11_0_arm64 pietto/cli.py differs from the commit\n",
            id="cli.py no longer owns the version",
        ),
        pytest.param(
            "gate2",
            {},
            "PREFLIGHT wheel manylinux_2_28_x86_64 pietto/cli.py differs from Gate 2's wheel\n",
            id="a release wheel that is not Gate 2's",
        ),
    ],
)
def test_publish_release_dry_run_refuses_each_release_mutant(
    tmp_path: Path, mutant: str, extra: dict[str, bytes], stderr: str
) -> None:
    repo, _, tree, dist = _release_ready(tmp_path, extra)
    _alter(tmp_path, dist, mutant)

    result = _publish(tmp_path, repo, tree, dist)

    assert result.returncode == 1
    assert result.stderr.startswith(stderr.format(dist=dist)), result.stderr


# rebuild_release_wheel.py runs only with a fake container runner here.
QUALIFIED = rebuild_release_wheel.QUALIFIED_IMAGE
X86_WHEEL = f"pietto-7.8.9-cp313-abi3-{X86}.whl"


def _rebuild(
    tmp_path: Path,
    built: list[tuple[str, bytes]],
    *,
    image: str = QUALIFIED,
    execute: bool = True,
) -> tuple[int, str, list[tuple[str, ...]]]:
    """main() on a release-ready repository whose workflow pins image; the fake runner's
    n-th build writes built[n - 1] (a name and its bytes) into the build's /out."""
    workflow = f"jobs:\n  wheel:\n    image: {image}\n".encode()
    repo, commit, _, dist = _release_ready(
        tmp_path,
        {
            publish_release.RELEASE_WORKFLOW: workflow,
            rebuild_release_wheel.BUILD: b"#!/bin/bash\n",
        },
    )
    calls: list[tuple[str, ...]] = []

    def docker(*args: str) -> int:
        calls.append(args)
        if args[0] == "run":
            volumes = [args[i + 1] for i, a in enumerate(args) if a == "-v"]
            source = Path(volumes[0].removesuffix(":/io:ro"))
            out = Path(volumes[1].removesuffix(":/out"))
            assert (source / rebuild_release_wheel.BUILD).is_file()
            name, content = built[sum(c[0] == "run" for c in calls) - 1]
            (out / name).write_bytes(content)
        return 0

    captured = io.StringIO()
    with (
        mock.patch.object(rebuild_release_wheel, "docker", docker),
        contextlib.redirect_stdout(captured),
        contextlib.redirect_stderr(captured),
        mock.patch.dict(os.environ, _environment(), clear=True),
    ):
        code = rebuild_release_wheel.main(
            [
                "--repo",
                str(repo),
                "--commit",
                commit,
                "--ci-wheel",
                str(dist / X86_WHEEL),
                "--work",
                str(tmp_path / "work"),
                *(["--execute"] if execute else []),
            ]
        )
    return code, captured.getvalue(), calls


def test_rebuild_release_wheel_reads_the_release_workflow() -> None:
    assert rebuild_release_wheel.RELEASE_WORKFLOW == publish_release.RELEASE_WORKFLOW


def test_rebuild_release_wheel_builds_twice_in_the_qualified_image(
    tmp_path: Path,
) -> None:
    ci = _wheel(platform=X86)
    code, output, calls = _rebuild(tmp_path, [(X86_WHEEL, ci)] * 2)

    assert code == 0, output
    assert [c[0] for c in calls] == ["pull", "run", "run"]
    assert calls[0] == ("pull", QUALIFIED)
    epoch = next(a for a in calls[1] if a.startswith("SOURCE_DATE_EPOCH="))
    assert epoch.removeprefix("SOURCE_DATE_EPOCH=").isdigit()
    for n, call in enumerate(calls[1:], 1):
        assert call[-3:] == (QUALIFIED, "bash", f"/io/{rebuild_release_wheel.BUILD}")
        assert f"{tmp_path / 'work' / f'src-{n}'}:/io:ro" in call
    assert output.count("equal to CI's") == 2 and "NOT" not in output


@pytest.mark.parametrize(
    ("built", "expected"),
    [
        pytest.param(
            [(X86_WHEEL, _wheel()), (X86_WHEEL, _wheel(cli=b"import os\n"))],
            "build 2: ",
            id="the second build differs",
        ),
        pytest.param(
            [(X86_WHEEL, _wheel(date_time=(2026, 12, 9, 12, 0, 0)))] * 2,
            "build 1: ",
            id="both builds differ from CI's",
        ),
        pytest.param(
            [(X86_WHEEL.replace("7.8.9", "7.8.8"), _wheel())] * 2,
            "build 1: ",
            id="a wheel of another name",
        ),
    ],
)
def test_rebuild_release_wheel_needs_both_builds_equal_to_cis(
    tmp_path: Path, built: list[tuple[str, bytes]], expected: str
) -> None:
    code, output, _ = _rebuild(tmp_path, built)

    assert code == 1
    assert [line for line in output.splitlines() if "NOT equal" in line][0].startswith(
        expected
    ), output


@pytest.mark.parametrize(
    "image",
    [
        pytest.param(QUALIFIED[:-1] + "0", id="a foreign digest"),
        pytest.param(
            f"{QUALIFIED}\n    other: {QUALIFIED[:-1]}0", id="a second digest"
        ),
    ],
)
def test_rebuild_release_wheel_refuses_a_digest_that_was_not_qualified(
    tmp_path: Path, image: str
) -> None:
    code, output, calls = _rebuild(tmp_path, [], image=image)

    assert (code, calls) == (1, [])
    assert output.startswith(
        f"STOP {publish_release.RELEASE_WORKFLOW} at "
    ) and output.rstrip().endswith(f"not the qualified {QUALIFIED}"), output
    assert not (tmp_path / "work").exists()


def test_rebuild_release_wheel_dry_run_runs_no_container(tmp_path: Path) -> None:
    code, output, calls = _rebuild(tmp_path, [], execute=False)

    assert (code, calls) == (0, [])
    assert not (tmp_path / "work").exists()
    assert output.startswith(f"DRY RUN: {QUALIFIED} rebuilds ")
    assert f"  - docker pull {QUALIFIED}\n" in output
    assert output.count(f"{QUALIFIED} bash /io/{rebuild_release_wheel.BUILD}") == 2


def test_publish_release_refuses_execute_in_ci_before_any_action(
    tmp_path: Path,
) -> None:
    repo, _, tree, dist = _release_ready(tmp_path)

    result = _publish(tmp_path, repo, tree, dist, "--execute", CI="true")

    assert (result.returncode, result.stdout) == (1, "")
    assert (
        result.stderr
        == "STOP --execute is refused where CI or GITHUB_ACTIONS is set; nothing was done\n"
    )
    assert not (tmp_path / "sums").exists()


@pytest.mark.parametrize(
    ("text", "targets"),
    [
        (
            "see [`Float` statistics](77-s05.md) and [plain](a.md#x)",
            ["77-s05.md", "a.md#x"],
        ),
        ("code `[x](inside.md)` then [y](out.md)", ["out.md"]),
        ("![img](pic.png) [t](<sp ace.md>)", ["sp ace.md"]),
        ('```\n[f](fenced.md)\n```\n[`a` `b`](z.md "title")', ["z.md"]),
        (
            "the [language\n  page](../language.md) and [`a\nb` c](d.md)",
            ["../language.md", "d.md"],
        ),
        ("[two\n\nparagraphs](no.md) `code\nspan [x](in.md)` [y](\n", []),
    ],
)
def test_release_prep_link_grammar(text: str, targets: list[str]) -> None:
    assert release_prep.links(release_notes, text) == targets


def test_release_prep_bump_writes_nothing_while_one_version_owner_is_missing(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    texts: dict[str, str] = {}
    for path, pattern, _ in (*release_prep.EXACT, *release_prep.EVERY):
        texts[path] = texts.get(path, "") + pattern.format(o="7.8.8") + "\n"
    texts["README.md"] = texts["README.md"].replace(
        "**Version 7.8.8, public alpha.**\n", ""
    )
    for path, text in texts.items():
        (tmp_path / path).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / path).write_text(text, encoding="utf-8")

    assert release_prep.bump(tmp_path, "7.8.8", "7.8.9") == 1
    assert capsys.readouterr().err == (
        "PROBLEM README.md: '**Version 7.8.8, public alpha.**' occurs 0 times, expected 1\nnothing written\n"
    )
    assert {
        path: (tmp_path / path).read_text(encoding="utf-8") for path in texts
    } == texts


def test_support_matrix_points_to_the_package_version_on_both_channels() -> None:
    # These are versioned destinations. Before publication they may not exist yet.
    project = tomllib.loads((REPO_ROOT / "pyproject.toml").read_text(encoding="utf-8"))
    version = project["project"]["version"]
    matrix = (REPO_ROOT / "docs/spec/support-matrix-v1.md").read_text(encoding="utf-8")
    targets = set(release_prep.links(release_notes, matrix))
    releases = "https://github.com/MianliWang/pietto/releases"
    assert {
        f"{releases}/tag/v{version}",
        f"{releases}/download/v{version}/SHA256SUMS",
        f"https://pypi.org/project/pietto/{version}/",
    } <= targets


def test_release_prep_bump_finds_each_version_owner_once_in_the_repository() -> None:
    # A text that moves off a version owner makes the release commit's bump refuse.
    project = (REPO_ROOT / "pyproject.toml").read_text(encoding="utf-8")
    version = tomllib.loads(project)["project"]["version"]
    counts = {
        (path, pattern): (REPO_ROOT / path)
        .read_text(encoding="utf-8")
        .count(pattern.format(o=version))
        for path, pattern, _ in release_prep.EXACT
    }

    assert counts == dict.fromkeys(counts, 1)
    for path, pattern, _ in release_prep.EVERY:
        if "{o}" in pattern:
            assert pattern.format(o=version) in (REPO_ROOT / path).read_text(
                encoding="utf-8"
            )
    # The version owner that publish_release.py's preflight reads is one that bump moves.
    assert (
        publish_release.RUST_VERSION,
        'pub const _FALLBACK_VERSION: &str = "{o}";',
    ) in counts


def test_release_prep_fill_refuses_a_part_that_holds_the_preflight_placeholder(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _tree(tmp_path, {})
    draft = tmp_path / "draft.md"
    draft.write_text(
        "<!-- BEGIN head -->\n- LEAD: the status\n<!-- END head -->\n<!-- BEGIN tail -->\nTail.\n<!-- END tail -->\n",
        encoding="utf-8",
    )

    assert release_prep.fill(root, draft, "0.1.10") == 1
    assert (
        capsys.readouterr().err
        == "PROBLEM the draft's head part still holds a LEAD: placeholder\n"
    )
    assert (root / "docs/release-notes.md").read_text(encoding="utf-8") == NOTES


def test_release_prep_fills_the_last_section_of_the_notes(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _tree(tmp_path, {})
    notes = root / "docs/release-notes.md"
    notes.write_text(
        "# Pietto release notes\n\nPointer.\n\n## New — 0.1.11\n\n### A\n\n- A.\n",
        encoding="utf-8",
    )
    draft = tmp_path / "draft.md"
    draft.write_text(
        "<!-- BEGIN head -->\n**Status:** S.\n<!-- END head -->\n"
        "<!-- BEGIN tail -->\n### Highlights\n\n- H.\n<!-- END tail -->\n",
        encoding="utf-8",
    )

    assert release_prep.fill(root, draft, "0.1.11") == 0
    assert notes.read_text(encoding="utf-8") == (
        "# Pietto release notes\n\nPointer.\n\n## New — 0.1.11\n\n"
        "**Status:** S.\n\n### A\n\n- A.\n\n### Highlights\n\n- H.\n"
    )
    capsys.readouterr()
    assert release_prep.fill(root, draft, "0.1.11") == 1
    assert capsys.readouterr().err == "PROBLEM the section is already filled\n"


def test_release_prep_audit_reads_an_archived_anchor_in_the_archive(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    before, after = tmp_path / "before", tmp_path / "after"
    for root in (before, after):
        (root / "docs").mkdir(parents=True)
        (root / "scripts").mkdir()
        (root / "scripts/release_notes.py").write_bytes(
            (REPO_ROOT / "scripts/release_notes.py").read_bytes()
        )
    (before / "docs/release-notes.md").write_text(NOTES, encoding="utf-8")
    (before / "docs/x.md").write_text("[e](release-notes.md#earlier)\n")
    (after / "docs/release-notes.md").write_text("# Pietto release notes\n")
    (after / "docs/release-notes-archive.md").write_text(NOTES, encoding="utf-8")
    (after / "docs/x.md").write_text(
        "[e](release-notes-archive.md#earlier) and [f](release-notes.md#earlier)\n"
    )

    assert release_prep.audit(before, after) == 1
    assert capsys.readouterr().out.splitlines() == [
        "MISSING docs/x.md release-notes.md#earlier",
        "checked 2 links to the release notes' anchors; problems 1",
    ]
