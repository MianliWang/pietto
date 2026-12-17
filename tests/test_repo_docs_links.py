"""Check the checkout and source archives with the release tools' Markdown rules."""

from __future__ import annotations

from collections.abc import Iterator
from functools import cache
from pathlib import Path
import re
from urllib.parse import unquote, urlsplit

from scripts import release_notes, release_prep

REPO_ROOT = Path(__file__).resolve().parents[1]
MAIN_LINK = re.compile(r"https://github\.com/MianliWang/pietto/(?:blob|tree)/main/(.*)")


def _documents(root: Path) -> Iterator[Path]:
    # Prune before descent. A source archive has no Git index to enumerate.
    ignored = {
        "__pycache__",
        "build",
        "dist",
        "env",
        "htmlcov",
        "node_modules",
        "target",
        "venv",
    }
    for folder, dirs, files in root.walk():
        dirs[:] = sorted(
            d
            for d in dirs
            if (not d.startswith(".") or d == ".github")
            and d not in ignored
            and folder / d != root / "rust/vendor"
        )
        for name in sorted(files):
            path = folder / name
            if path.suffix.lower() == ".md" and not path.is_symlink():
                yield path


def _local_links(root: Path, source: Path) -> Iterator[tuple[str, Path, str]]:
    text = source.read_text(encoding="utf-8")
    for target in release_prep.links(release_notes, text):
        # README uses absolute GitHub URLs so the same links work on PyPI.
        # A tag or commit refers to its own tree, not the current checkout.
        main = MAIN_LINK.fullmatch(target)
        url = urlsplit(main[1] if main else target)
        if url.scheme or url.netloc or url.path.startswith("/"):
            continue
        base = root if main else source.parent
        path = (base / unquote(url.path)).resolve() if url.path else source
        yield target, path, unquote(url.fragment)


def _broken_links(root: Path) -> list[str]:
    @cache
    def anchors(path: Path) -> dict[str, tuple[int, str]]:
        return release_prep.anchors(path.read_text(encoding="utf-8"))

    problems = []
    for source in _documents(root):
        try:
            for _ in release_notes.markdown_lines(
                source.read_text(encoding="utf-8"), require_closed=True
            ):
                pass
        except ValueError as error:
            problems.append(f"{source.relative_to(root)}: {error}")
        for target, path, fragment in _local_links(root, source):
            ref = f"{source.relative_to(root)} -> {target}"
            if not path.is_relative_to(root) or not path.exists():
                problems.append(f"{ref}: missing local target")
            elif fragment:
                if path.is_dir():
                    path = path / "README.md"
                if path.suffix.lower() == ".md" and (
                    not path.is_file() or fragment not in anchors(path)
                ):
                    problems.append(f"{ref}: missing anchor")
    return problems


def test_local_markdown_links_resolve() -> None:
    problems = _broken_links(REPO_ROOT)
    assert not problems, "\n".join(problems)


def test_authority_documents_have_distinct_navigation_titles() -> None:
    pages = {
        path
        for _, path, _ in _local_links(REPO_ROOT, REPO_ROOT / "AGENTS.md")
        if path.parent.name in {"architecture", "references"}
    }
    assert pages
    titles = set()
    for page in pages:
        headings = release_prep.headings(page.read_text(encoding="utf-8"))
        assert headings and headings[0][1] == 1, page
        title = headings[0][2]
        assert title not in titles, page
        titles.add(title)


def test_archive_links_distinguish_current_sources_from_code_and_pinned_history(
    tmp_path: Path,
) -> None:
    github = "https://github.com/MianliWang/pietto"
    guide = tmp_path / "guide"
    guide.mkdir()
    (guide / "README.md").write_text(
        '# Start\n## Step\n## Step\n<a id="legacy"></a>\n', encoding="utf-8"
    )
    (tmp_path / "README.md").write_text(
        "# Home\n"
        "[self](#home) [mistyped](#missing) [absent](gone.md)\n"
        "[step](guide/README.md#step-1) [custom](guide/README.md#legacy)\n"
        f"[current]({github}/blob/main/guide/README.md#lost)\n"
        f"[tree]({github}/tree/main/guide#start) [missing]({github}/tree/main/other)\n"
        f"[old]({github}/blob/v1.0.0/retired.md)\n"
        "`[code](inline.md)`\n```md\n[code](fenced.md)\n```\n",
        encoding="utf-8",
    )
    for name in (".cache", "rust/target", "rust/vendor", "tools/review/target"):
        folder = tmp_path / name
        folder.mkdir(parents=True)
        (folder / "sample.md").write_text("[fixture](absent.md)", encoding="utf-8")

    assert _broken_links(tmp_path) == [
        "README.md -> #missing: missing anchor",
        "README.md -> gone.md: missing local target",
        f"README.md -> {github}/blob/main/guide/README.md#lost: missing anchor",
        f"README.md -> {github}/tree/main/other: missing local target",
    ]


def test_release_links_and_anchors_respect_the_rendered_fence(tmp_path: Path) -> None:
    page = tmp_path / "guide.md"
    text = (
        "````sh\n```\n```` still code\n# Hidden\n[x](absent.md)\n  `````\n## Visible\n"
    )
    page.write_text(text, encoding="utf-8")
    assert _broken_links(tmp_path) == []
    assert release_prep.headings(text) == [(7, 2, "Visible")]
    assert release_prep.anchors(text) == {"visible": (7, "Visible")}
    assert release_notes._rewrite_links_outside_code(text, lambda _: "bad") == text
    page.write_text("~~~sh\n~~~ prose\n# Hidden\n", encoding="utf-8")
    assert release_prep.headings(page.read_text(encoding="utf-8")) == []
    assert _broken_links(tmp_path) == ["guide.md: line 1: unclosed ~~~ fence"]
