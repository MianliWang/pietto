from __future__ import annotations

from pathlib import Path
import re

REPO_ROOT = Path(__file__).resolve().parents[1]
CONFIG_PATH = REPO_ROOT / ".github/dependabot.yml"

# Each Cargo workspace has its own lockfile and review group.
SCHEDULES = {
    ("uv", "/"): ("09:00", "python-tooling"),
    ("github-actions", "/"): ("09:30", "routine-actions"),
    ("cargo", "/rust"): ("10:00", "rust-workspace"),
    ("cargo", "/tools/pietto-review"): ("10:30", "review-tools"),
}


def _read_config() -> str:
    return CONFIG_PATH.read_text(encoding="utf-8")


def test_dependabot_config_uses_single_canonical_file() -> None:
    assert CONFIG_PATH.is_file()
    assert not CONFIG_PATH.with_suffix(".yaml").exists()


def test_dependabot_schedules_each_workspace_once() -> None:
    header, *updates = _read_config().split("  - package-ecosystem: ")
    assert header == "version: 2\nupdates:\n"
    expected = SCHEDULES.copy()
    for block in updates:
        pair = re.match(r'^"([^"]+)"\n    directory: "([^"]+)"\n', block)
        assert pair
        ecosystem, directory = pair.groups()
        time, group = expected.pop((ecosystem, directory))
        if ecosystem == "cargo":
            assert 'interval: "weekly"\n      day: "monday"' in block
        else:
            assert 'interval: "daily"' in block
            assert "day:" not in block
        assert f'time: "{time}"' in block
        assert 'timezone: "America/Toronto"' in block
        assert "    open-pull-requests-limit: 5\n" in block
        groups = block.split("    groups:\n", 1)[1]
        assert re.findall(r"^      (\S+):$", groups, re.M) == [group]
    assert not expected


def test_dependabot_config_omits_unapproved_noise_controls() -> None:
    config = _read_config()
    for key in (
        "registries",
        "automerge",
        "auto-merge",
        "assignees",
        "reviewers",
        "milestone",
        "target-branch",
        "labels",
        "ignore",
        "allow",
        "insecure-external-code-execution",
        "dependency-type",
    ):
        assert f"{key}:" not in config
    assert "security-updates" not in config


def test_dependabot_policy_does_not_reference_other_update_surfaces() -> None:
    config = _read_config()
    for reference in (".github/workflows", "pyproject.toml", "uv.lock"):
        assert reference not in config


def _entries(group: str, option: str) -> list[str]:
    section = group.partition(f"        {option}:\n")[2]
    values = re.split(r"^        \S", section, maxsplit=1, flags=re.M)[0]
    return re.findall(r'^          - "([^"]+)"$', values, re.M)


def test_groups_match_only_approved_version_updates() -> None:
    config = _read_config()
    for _, name in SCHEDULES.values():
        group = config.split(f"      {name}:\n", 1)[1].split(
            "  - package-ecosystem:", 1
        )[0]
        assert "applies-to: version-updates" in group
        assert _entries(group, "update-types") == ["minor", "patch"]
        patterns = (
            ["ruff", "pyright", "pytest", "pytest-cov", "pytest-xdist"]
            if name == "python-tooling"
            else ["*"]
        )
        assert _entries(group, "patterns") == patterns
        excluded = ["duckdb", "libduckdb-sys"] if name == "rust-workspace" else []
        assert _entries(group, "exclude-patterns") == excluded
