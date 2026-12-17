# Build the offline Pietto documentation

Run this development tool from a clean source checkout. It renders the
[guide](../../docs/README.md), [reference](../../docs/spec/README.md),
[examples](../../examples/README.md) and [historical records](../../docs/history.md)
from Markdown. It does not use the Pietto wheel, a database, Git or a web server.

## Build and check

Use CPython 3.13 or later with `markdown-it-py==3.0.0`. With that version
already installed, run these commands at the repository root.

```bash
python3 -I -B tools/docs-site/selfcheck.py
python3 -I -B tools/docs-site/build.py --out .cache/docs-preview
```

To reproduce the tool environment separately, install the Markdown parser
and its dependency in a dedicated virtual environment. This installation
step needs a package index or a local wheelhouse. The build itself is offline.

```bash
python3 -m venv .cache/docs-env
.cache/docs-env/bin/python -m pip install markdown-it-py==3.0.0 mdurl==0.1.2
.cache/docs-env/bin/python -I -B tools/docs-site/selfcheck.py
.cache/docs-env/bin/python -I -B tools/docs-site/build.py --out .cache/docs-preview
```

Choose a new output directory for each build. Open `index.html` directly
and keep the directory together when copying it. Press `/` to search headings,
body text and code, or Escape to close search. Search opens a local index on
first use. Select **Include historical records** to include older decisions
and evidence. On narrow screens use **Browse docs** and **On this page**.
Articles and their links are present in the HTML even without JavaScript.

## What the build checks

- The builder reads the repository README, `docs/`, this guide and local
  Markdown pages linked from them. It reuses the release tools' heading
  anchors, including repeated headings and explicit anchor aliases.
  A missing local target, broken fragment or unclosed code fence stops the
  build before it writes pages. Review the reported source in the checkout.
- Markdown content cannot supply active HTML. Images in Markdown render as
  their alternative text. The site uses the checked local Pietto mark,
  local CSS and classic scripts. Older Unix home-directory prefixes are
  abbreviated to `~/`. The builder does not add machine paths or timestamps.
- Links to Markdown on this repository's GitHub `main` open their local
  equivalents. Links pinned to a tag or commit stay pinned. Other external
  links, the **View source** action and links to source code or data files
  open online only when selected. The build checks that referenced local
  files exist and does not fetch remote destinations.
- Source links default to `main`. When building from an existing release
  checkout, pass its matching tag, for example `--ref v0.2.7`, or a full
  lowercase Git commit ID. This changes the generated GitHub links only.
  It does not select or verify the checkout. The tool never publishes
  the directory, creates a release or changes the package.
