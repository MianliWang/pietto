"""Build a static, offline copy of Pietto's Markdown. No Git or network access."""

from __future__ import annotations

import argparse
from html import escape
from html.parser import HTMLParser
import json
from pathlib import Path
import posixpath
import re
import sys
from urllib.parse import quote, unquote, urlsplit
from xml.etree import ElementTree

import markdown_it

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT))
from scripts import release_notes, release_prep  # noqa: E402

GITHUB = "https://github.com/MianliWang/pietto"
MAIN = re.compile(re.escape(GITHUB) + r"/(?:blob|tree)/main/(.*)")
EXPLICIT = re.compile(r'<a id="([^"]+)"></a>')
START = "docs/README.md"
SPEC = "docs/spec/README.md"
HISTORY = "docs/history.md"
NAV = {
    "Getting started": [
        ("Overview", START),
        ("Install & quick start", "README.md"),
        ("Examples", "examples/README.md"),
        ("Worked example", "docs/worked-example.md"),
        ("Editor setup", "docs/editor-lsp.md"),
    ],
    "Write queries": [
        ("Language", "docs/language.md"),
        ("Style", "docs/style.md"),
        ("Projects & packages", "docs/project-package.md"),
        ("Dialect capabilities", "docs/capabilities.md"),
        ("Numeric types", "docs/numeric-types.md"),
        ("SQL migration", "tools/pietto-review/IMPORT.md"),
    ],
    "Reference": [
        ("Reference index", SPEC),
        ("Support matrix", "docs/spec/support-matrix-v1.md"),
        ("Diagnostics", "docs/spec/diagnostics.md"),
        ("Python compilation", "docs/spec/python-compile-api-v1.md"),
        ("Execution", "docs/execution.md"),
        ("Interoperability", "docs/interop.md"),
    ],
    "Project": [
        ("Upgrading", "docs/upgrading.md"),
        ("Release notes", "docs/release-notes.md"),
        ("Development", "docs/development.md"),
        ("Roadmap", "docs/roadmap.md"),
    ],
    "History": [
        ("Historical records", HISTORY),
        ("Release archive", "docs/release-notes-archive.md"),
    ],
}


def source(path: str) -> str:
    file = ROOT / path
    if file.resolve() != file or not file.is_file():
        raise ValueError(f"{path}: missing file or symlink")
    # Two older reports include absolute home paths. Keep the relative evidence.
    return re.sub(r"/(?:home|Users)/[\w.-]+/", "~/", file.read_text(encoding="utf-8"))


def brand(name: str) -> str:
    """Copy only the local path-and-gradient mark, never active SVG content."""
    image = source(f"docs/assets/brand/pietto-{name}.svg")
    if "<?" in image or "<!" in image:
        raise ValueError("unexpected directive in the brand mark")
    for node in ElementTree.fromstring(image).iter():
        if node.tag.split("}")[-1] not in {
            "svg",
            "title",
            "defs",
            "linearGradient",
            "stop",
            "g",
            "path",
        }:
            raise ValueError("unexpected element in the brand mark")
        for key, value in node.attrib.items():
            if key not in {
                "viewBox",
                "role",
                "aria-label",
                "id",
                "x1",
                "x2",
                "y1",
                "y2",
                "stop-color",
                "offset",
                "d",
                "fill",
                "transform",
                "fill-rule",
            }:
                raise ValueError("unexpected attribute in the brand mark")
            if key in {"fill", "stop-color"} and not re.fullmatch(
                r"#[\da-fA-F]{6}|url\(#[\w-]+\)", value
            ):
                raise ValueError("the brand mark can only use local colors")
    return image


def destination(path: str) -> str:
    return "index.html" if path == START else path.removesuffix(".md") + ".html"


def relative(page: str, target: str) -> str:
    return quote(posixpath.relpath(target, posixpath.dirname(page)))


def repository_link(target: str, ref: str) -> str:
    kind = "tree" if (ROOT / target).is_dir() else "blob"
    return f"{GITHUB}/{kind}/{ref}/{quote(target)}"


def link(path: str, href: str, pages: set[str], ref: str) -> str:
    """Localise current articles only. Preserve links to a specific release."""
    main = MAIN.fullmatch(href)
    url = urlsplit(main[1] if main else href)
    if not main and url.scheme in ("https", "http") and url.netloc:
        return href
    target = unquote(url.path)
    if url.scheme or url.netloc or target.startswith("/") or "\\" in target:
        raise ValueError(f"{path}: unsupported link {href!r}")
    start = "" if main else posixpath.dirname(path)
    name = posixpath.normpath(posixpath.join(start, target)) if target else path
    file = ROOT / name
    if name.split("/")[0] == ".." or file.resolve() != file or not file.exists():
        raise ValueError(f"{path}: missing or unsafe local target {href!r}")
    if file.is_dir() and f"{name}/README.md" in pages:
        name += "/README.md"
    if name in pages:
        result = relative(destination(path), destination(name)) if name != path else ""
    else:
        result = repository_link(name, ref)
    if url.query:
        result += "?" + url.query
    if url.fragment:
        result += "#" + quote(unquote(url.fragment))
    return result or relative(destination(path), destination(path))


def articles() -> set[str]:
    # Include Markdown reached outside docs/ (examples, conformance, review tools).
    queue = release_prep.documents(ROOT) + [HERE / "README.md"]
    found = set()
    while queue:
        path = queue.pop()
        name = path.relative_to(ROOT).as_posix()
        if name in found:
            continue
        found.add(name)
        for href in release_prep.links(release_notes, source(name)):
            main = MAIN.fullmatch(href)
            url = urlsplit(main[1] if main else href)
            if url.scheme or url.netloc or not url.path:
                continue
            file = Path(
                posixpath.normpath((ROOT if main else path.parent) / unquote(url.path))
            )
            if not file.is_relative_to(ROOT) or file.resolve() != file:
                raise ValueError(f"{name}: link outside checkout or symlink {href!r}")
            if file.is_dir() and (file / "README.md").exists():
                file /= "README.md"
            if file.suffix == ".md" and not any(
                part.startswith(".") for part in file.relative_to(ROOT).parts
            ):
                queue.append(file)
    return found


def is_history(path: str, references: set[str]) -> bool:
    if path.startswith("docs/spec/"):
        return path not in references
    return path in (
        HISTORY,
        "docs/decisions.md",
        "docs/development-history.md",
        "docs/status-history.md",
    ) or path.startswith(
        (
            "docs/phases/",
            "docs/plan/",
            "docs/mysql-catchup/",
            "docs/releases/",
            "docs/package-compilation/",
            "docs/release-notes-archive.",
            "docs/editor/",
        )
    )


def rendered_text(tokens, idx, options, env):
    # Raw HTML is off. Only the repository's explicit anchor notation is
    # translated into an empty element, with its single attribute escaped.
    text = re.sub(r"</?(?:details|summary)>|<!--.*?-->", "", tokens[idx].content)
    parts = EXPLICIT.split(text)
    return "".join(
        f'<span id="{escape(value)}"></span>' if i % 2 else escape(value)
        for i, value in enumerate(parts)
    )


def markdown():
    md = markdown_it.MarkdownIt("commonmark", {"html": False}).enable("table")
    md.renderer.rules["text"] = rendered_text
    md.renderer.rules["image"] = lambda tokens, i, *_: escape(tokens[i].content)
    md.renderer.rules["table_open"] = lambda *_: (
        '<div class="table" tabindex="0"><table>'
    )
    md.renderer.rules["table_close"] = lambda *_: "</table></div>\n"
    return md


def article(md, path: str, text: str, pages: set[str], ref: str):
    # The root README already gets the local brand from the page header.
    if path == "README.md" and text.startswith("<picture>"):
        if "</picture>" not in text:
            raise ValueError("README.md: missing end of brand picture")
        text = text.split("</picture>", 1)[1]
    if path == "docs/assets/brand/README.md":
        text = re.sub(r"^<img [^>]*>$", "", text, flags=re.MULTILINE)
    if path.endswith("/SKILL.md"):
        text = re.sub(r"\A---\n.*?\n---\n", "", text, flags=re.DOTALL)
    try:
        for _ in release_notes.markdown_lines(text, require_closed=True):
            pass
    except ValueError as error:
        raise ValueError(f"{path}: {error}") from error
    anchors = release_prep.anchors(text)
    lines = {line: key for key, (line, _) in anchors.items()}
    tokens = md.parse(text)
    toc, sections = [], []
    title = path.rsplit("/", 1)[-1].removesuffix(".md")
    body = []
    headers = []
    column = 0
    for i, item in enumerate(tokens):
        if item.type == "heading_open":
            line = item.map[0] + 1
            if line not in lines:
                raise ValueError(f"{path}:{line}: no release anchor for heading")
            anchor = lines[line]
            item.attrSet("id", anchor)
            heading = "".join(t.content for t in tokens[i + 1].children)
            if not sections:
                title = heading
            level = int(item.tag[1])
            if level in (2, 3):
                toc.append((level, anchor, heading))
            body = []
            sections.append((anchor, heading, body))
        # On small screens the guide repeats each column label above its cell.
        if path == START:
            if item.type == "table_open":
                headers.clear()
            elif item.type == "th_open":
                item.attrSet("scope", "col")
                headers.append("".join(t.content for t in tokens[i + 1].children))
            elif item.type == "tr_open":
                column = 0
            elif item.type == "td_open":
                item.attrSet("data-label", headers[column])
                column += 1
        if item.type in ("th_open", "td_open"):
            # Table alignment must obey the page's no-inline-styles policy.
            alignment = item.attrs.pop("style", "")
            if alignment:
                item.attrSet("class", alignment.replace(":", "-"))
        if item.type in ("fence", "code_block"):
            body.append(item.content)
        for child in item.children or ():
            if child.type == "link_open":
                href = link(path, str(child.attrGet("href")), pages, ref)
                child.attrSet("href", href)
                if urlsplit(href).scheme:
                    child.attrSet("rel", "noreferrer")
            elif child.type == "image":
                link(path, str(child.attrGet("src")), pages, ref)
            elif child.type in ("text", "code_inline"):
                body.append(child.content)
    rendered = md.renderer.render(tokens, md.options, {})
    if not sections:
        sections.append(("", title, body))
    return title, rendered, toc, sections


def page(path, title, rendered, toc, history, ref):
    name = destination(path)
    base = posixpath.relpath(".", posixpath.dirname(name)) + "/"
    nav = []
    for section, items in NAV.items():
        nav.append(f"<h2>{escape(section)}</h2>")
        for label, target in items:
            current = ' aria-current="page"' if path == target else ""
            url = relative(name, destination(target))
            nav.append(f'<a href="{url}"{current}>{escape(label)}</a>')
    contents = "".join(
        f'<a class="l{level}" href="#{quote(key)}">{escape(label)}</a>'
        for level, key, label in toc
    )
    note = ""
    if history:
        guide = relative(name, destination(SPEC))
        note = f'<p class="archive">Historical record · <a href="{guide}">Current reference</a></p>'
    elif path == "docs/assets/brand/README.md":
        note = f'<img src="{base}mark.svg" alt="Pietto mark" width="64" height="80">'
    elif path.startswith("docs/release-notes.d/") and not path.endswith("/README.md"):
        note = '<p class="archive">Unreleased change</p>'
    return f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'self'; script-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer">
<title>{escape(title)} · Pietto</title>
<link rel="stylesheet" href="{base}site.css"><script src="{base}site.js" defer></script>
</head><body>
<a class="skip" href="#_article">Skip to content</a>
<header><div>
<a class="brand" href="{base}index.html"><picture>
<source media="(prefers-color-scheme: dark)" srcset="{base}pietto-dark.svg">
<img src="{base}pietto.svg" alt="Pietto" width="161" height="48"></picture><span>Docs</span></a>
<button id="_find" aria-haspopup="dialog"><span>Search<span> docs</span></span><kbd>/</kbd></button>
<a class="source" href="{repository_link(path, ref)}" rel="noreferrer">View source</a>
</div></header>
<div class="layout">
<details class="menu" open><summary>Browse docs</summary><nav aria-label="Documentation">{"".join(nav)}</nav></details>
<details class="toc" open><summary>On this page</summary><nav aria-label="On this page">
<h2>On this page</h2>{contents}<a href="#_article">Back to top ↑</a></nav></details>
<main id="_article" class="{"guide" if path == START else "article"}">{note}{rendered}</main>
</div>
<dialog aria-label="Search documentation">
<div class="search"><input type="search" placeholder="Search guides and reference" aria-label="Search terms">
<button id="_close">Close</button></div>
<label><input type="checkbox" {"checked" if history else ""}> Include historical records</label>
<p role="status"></p><div id="_results"></div>
</dialog></body></html>"""


class Audit(HTMLParser):
    def __init__(self, path: str):
        super().__init__()
        self.path = path
        self.ids, self.links = set(), set()

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        key = values.get("id")
        if key:
            if key in self.ids:
                raise ValueError(f"{self.path}: duplicate id {key!r}")
            self.ids.add(key)
        if (
            tag in ("iframe", "object", "embed", "style")
            or "style" in values
            or any(k.startswith("on") for k in values)
        ):
            raise ValueError(f"{self.path}: unexpected active content")
        if tag == "script" and not values.get("src"):
            raise ValueError(f"{self.path}: inline script")
        for attr in ("href", "src", "srcset"):
            if attr not in values:
                continue
            url = urlsplit(values[attr])
            if tag == "a" and url.scheme in ("http", "https") and url.netloc:
                continue
            if url.scheme or url.netloc or url.path.startswith("/"):
                raise ValueError(f"{self.path}: remote or absolute resource")
            target = posixpath.normpath(
                posixpath.join(posixpath.dirname(self.path), unquote(url.path))
            )
            self.links.add((target if url.path else self.path, unquote(url.fragment)))


def verify(files: dict[str, str], index=()):
    pages = {}
    for path, html in files.items():
        if not path.endswith(".html"):
            continue
        parsed = Audit(path)
        parsed.feed(html)
        parsed.close()
        pages[path] = parsed
    for _, href, *_ in index:
        name, _, anchor = href.partition("#")
        if unquote(name) not in pages or (
            anchor and unquote(anchor) not in pages[unquote(name)].ids
        ):
            raise ValueError(f"search.js: missing target {href}")
    for path, parsed in pages.items():
        for name, anchor in sorted(parsed.links):
            if name not in files or (
                anchor and (name not in pages or anchor not in pages[name].ids)
            ):
                raise ValueError(f"{path}: missing target {name}#{anchor}")


def generate(ref: str):
    if not re.fullmatch(r"main|v\d+\.\d+\.\d+|[a-f0-9]{40}", ref):
        raise ValueError("choose main, a version tag such as v0.2.7, or a full commit")
    if markdown_it.__version__ != "3.0.0":
        raise ValueError("install markdown-it-py==3.0.0 in a separate tool environment")
    pages = articles()
    refs = {
        posixpath.normpath("docs/spec/" + urlsplit(href).path)
        for href in release_prep.links(release_notes, source(SPEC))
    } | {SPEC}
    md = markdown()
    files = {
        "site.css": (HERE / "site.css").read_text(encoding="utf-8"),
        "site.js": (HERE / "site.js").read_text(encoding="utf-8"),
        "mark.svg": brand("mark-primary-transparent"),
        "pietto.svg": brand("horizontal-transparent"),
        "pietto-dark.svg": brand("horizontal-transparent-on-dark"),
    }
    index = []
    for path in sorted(pages):
        title, html, toc, sections = article(md, path, source(path), pages, ref)
        history = is_history(path, refs)
        name = destination(path)
        files[name] = page(path, title, html, toc, history, ref)
        for anchor, label, body in sections:
            content = " ".join(" ".join(body).split())
            index.append(
                [history, quote(name) + "#" + quote(anchor), title, label, content]
            )
    data = json.dumps(index, ensure_ascii=False, separators=(",", ":"))
    files["search.js"] = "window.piettoSearch=" + data.replace("<", r"\u003c") + ";\n"
    verify(files, index)
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path, help="a new directory")
    parser.add_argument(
        "--ref", default="main", help="source links only (main, tag or commit)"
    )
    args = parser.parse_args()
    if args.out.exists():
        parser.error("choose a new output directory")
    try:
        files = generate(args.ref)
        args.out.mkdir(parents=True)
        for path, data in files.items():
            target = args.out / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(data, encoding="utf-8", newline="\n")
    except (ValueError, OSError) as error:
        parser.error(str(error))
    print(
        f"Wrote {sum(name.endswith('.html') for name in files)} pages. Open index.html offline."
    )


if __name__ == "__main__":
    main()
