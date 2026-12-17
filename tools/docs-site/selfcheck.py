"""Run offline site checks explicitly, outside the wheel's pytest collection."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build  # noqa: E402


def article(text):
    return build.article(build.markdown(), build.START, text, {build.START}, "main")


class SiteTests(unittest.TestCase):
    def test_article_keeps_code_tables_and_heading_aliases(self):
        title, html, toc, _ = article("""# Test
## Query
<a id="earlier"></a>

[Previous](#earlier)

````sql
## Query
```
a < b
````

## Query

| A | B |
| :- | -: |
| 1 | 2 |
""")
        self.assertEqual(title, "Test")
        self.assertEqual([anchor for _, anchor, _ in toc], ["query", "query-1"])
        self.assertIn('<span id="earlier"></span>', html)
        self.assertIn("<table>", html)
        self.assertIn('data-label="B"', html)
        self.assertNotIn("style=", html)
        self.assertIn('class="language-sql">## Query\n```\na &lt; b', html)
        build.verify({"index.html": html})

    def test_source_cannot_supply_active_content(self):
        _, html, _, _ = article("""# Test

<script>alert(1)</script> <img src="file:///tmp/example">
![Alternative](https://example.org/image.svg)
[External](https://example.org)
""")
        self.assertNotIn("<script", html)
        self.assertNotIn("<img", html)
        self.assertNotIn("image.svg", html)
        self.assertIn("Alternative", html)
        self.assertIn('href="https://example.org" rel="noreferrer"', html)
        build.verify({"index.html": html})

    def test_local_links_and_pinned_references(self):
        def resolve(href):
            return build.link(
                "docs/style.md", href, {"README.md", build.START}, "v0.2.7"
            )

        self.assertEqual(resolve("../README.md#install"), "../README.html#install")
        self.assertEqual(resolve(build.GITHUB + "/tree/main/docs"), "../index.html")
        pinned = build.GITHUB + "/blob/v0.2.6/README.md#install"
        self.assertEqual(resolve(pinned), pinned)
        self.assertEqual(
            resolve("../scripts/release_prep.py#L1"),
            build.GITHUB + "/blob/v0.2.7/scripts/release_prep.py#L1",
        )
        for href in (
            "missing.md",
            "/README.md",
            "../../",
            "file:///tmp",
            "//example.org",
        ):
            with self.subTest(href=href), self.assertRaises(ValueError):
                resolve(href)

    def test_broken_inputs_stop_the_build(self):
        for fence in ("~~~", "````sql\n```", "~~~\n~~~ text"):
            with (
                self.subTest(fence=fence),
                self.assertRaisesRegex(ValueError, "unclosed"),
            ):
                article(fence)
        for html in (
            '<a href="gone.html">missing</a>',
            '<a href="#gone">missing</a>',
            '<p id="a"></p><p id="a"></p>',
            '<script src="https://example.org/script"></script>',
            "<script>alert(1)</script>",
            '<img src="//example.org/image">',
        ):
            with self.subTest(html=html), self.assertRaises(ValueError):
                build.verify({"index.html": html})
        with self.assertRaisesRegex(ValueError, "search.js"):
            build.verify({"index.html": ""}, [(False, "index.html#gone")])

    def test_checkout_renders_and_indexes_current_and_historical_sections(self):
        files = build.generate("main")
        index = (
            files["search.js"].removeprefix("window.piettoSearch=").removesuffix(";\n")
        )
        self.assertFalse("<" in index)
        groups = {
            (history, url.partition("#")[0]) for history, url, *_ in json.loads(index)
        }
        self.assertIn((False, "index.html"), groups)
        self.assertIn((True, build.destination(build.HISTORY)), groups)
        for path, data in files.items():
            self.assertFalse(str(build.ROOT) in data, path)
            self.assertFalse("/home/" in data or "/Users/" in data, path)


if __name__ == "__main__":
    unittest.main()
