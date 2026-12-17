"""Discover examples in their authored mode, including project-only connectors."""

from pathlib import Path
import re
import shlex

ROOT = Path("examples")
PROJECTS = tuple(sorted(path.parent for path in ROOT.rglob("pietto.toml")))
SOURCES = tuple(sorted(ROOT.rglob("*.pietto")))
SINGLE_FILES = tuple(
    path for path in SOURCES if not any(root in path.parents for root in PROJECTS)
)


def guide_commands(guide: Path = ROOT / "README.md") -> list[list[str]]:
    markdown = guide.read_text(encoding="utf-8")
    blocks = re.findall(r"^```bash\n(.*?)^```$", markdown, re.MULTILINE | re.DOTALL)
    return [
        shlex.split(line)
        for block in blocks
        for line in block.replace("\\\n", "").splitlines()
        if line.startswith("pietto ")
    ]
