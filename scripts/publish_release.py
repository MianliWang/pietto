"""Publish a pietto release: annotated tag, GitHub pre-release with the four
wheels and SHA256SUMS, PyPI upload, then byte checks of both channels.

--commit must be a commit whose tree is --tree, the tree that Gate 2 passed on.
--dist-dir holds what the release-wheel run on the commit kept, exactly:
`gh run download RUN --name release-wheels-<commit> --dir DIR` gives the four
abi3 wheels, cp3N-abi3 for the commit's requires-python >=3.N, and the compare
job's SHA256SUMS, and no sdist (SW-03 B).
--gate2-run is the completed launcher directory. A successful preflight writes
a shareable gate2.json next to SHA256SUMS. Only wheels and SHA256SUMS go
to GitHub. The record does not include paths, process output or credentials.
--gate2-wheel is the Linux x86-64 wheel that Gate 2 installed: the release's
must have its member list and each member's content (PL.135 (3), SW-04 A′).

Dry run by default. A dry run reads local Git objects, --dist-dir,
--gate2-wheel and --gate2-run. On success it writes SHA256SUMS and gate2.json
in a new --out directory. It prints the proposed actions without reading
credentials or opening a network connection.

--execute is refused before anything else where the environment variable CI or
GITHUB_ACTIONS is set: CI runs only the dry run and the self-tests. Otherwise
it performs the actions in this order, stopping at the first failure:
remote state, natural CI of the commit, its Windows run and its release-wheel
run, that run's artifact fetched by the run's id, tag, GitHub pre-release,
PyPI upload, channel checks. The Windows and release-wheel workflows run on no
push (topology 5, PL.140; PL.141 (3)): the operator dispatches each on main once
main is the commit, and --execute needs each dispatched run green, all its jobs
successful, every other run of that workflow on the commit, a daily one, green on
attempt 1, and the artifact's bytes equal to --dist-dir's. It
reads the tokens only from the environment variables
PIETTO_RELEASE_GH_TOKEN and PIETTO_PYPI_TOKEN and never prints them; set them
in the command line that runs it, never with `set -x`. Each token is stripped of
surrounding whitespace (a CRLF file) and must then be 20 or more letters,
digits, `_` or `-`; otherwise it stops naming only the variable. Both variables are read and
removed from the environment before the first git command, so no git process
inherits a token and `uv` gets only UV_PUBLISH_TOKEN. Removing them does not
clear the environment block that this process (and uv, for UV_PUBLISH_TOKEN)
started with: /proc/<pid>/environ shows it to every process of the same user
until the process exits, so --execute runs while no other agent session or
workflow runs on the host. `uv` must be on PATH
before anything touches the network, and it uploads only to
https://upload.pypi.org/legacy/. Only https://api.github.com and
https://uploads.github.com get the GitHub token, in a header that a redirect
does not carry. In --execute, an exception other than a stop prints only its
type, and any text that the server or uv returned is withheld when it holds 4
characters of a token in a row (a window that lies wholly inside the public
prefix github_pat_, ghp_ or pypi- does not count) before it is cut to 500
characters. tests/test_repo_release_notes_fragments.py checks this offline.

The owner's conditions that this script cannot see stay with the operator:
the owner permitted this release, the release commit passed Gate 2, its batch
audit is CLEAN, every checklist item passed, and the wheel install smoke of
--dist-dir passed.

usage: python3 -I -B scripts/publish_release.py --repo ROOT --commit SHA --tree TREE
           --version X --dist-dir DIR --gate2-wheel WHEEL --gate2-run RUN --out DIR --ci-jobs N [--execute]
"""

from __future__ import annotations

import argparse
import base64
import configparser
import csv
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import sys
import time
import tomllib
import urllib.error
import urllib.parse
import urllib.request
import zipfile

OWNER_REPO = "MianliWang/pietto"
REMOTE = "origin"
NAME = "Mianli Wang"
EMAIL = "mianli.wang@mail.utoronto.ca"
API = "https://api.github.com"
PYPI_JSON = "https://pypi.org/pypi/pietto/{version}/json"
AGENT = "release-script"
TOKEN_VARIABLES = ("PIETTO_RELEASE_GH_TOKEN", "PIETTO_PYPI_TOKEN")
TOKEN = re.compile(r"[A-Za-z0-9_-]{20,}")
CI_VARIABLES = ("CI", "GITHUB_ACTIONS")
# Natural CI's Windows jobs, in a workflow of their own since topology 5 (PL.140):
# the Windows wheel (topology 7, SW-05) and three shards of each Python, 3.13 and
# 3.14 (0.2.4 requires 3.13, PL.149 (2)); from topology 8 (PL.158 (1), PL.160)
# also macOS's native wheel, A/B and four test shards, with the Linux wheel and
# A/B whose outcomes the macOS A/B reads.
WINDOWS_WORKFLOW = ".github/workflows/windows.yml"
WINDOWS_JOBS = 15
# The release recipe's four native wheels off every push (PL.141 (3)): each platform's two
# replicas, the job that compares them and the four platforms' installs.
RELEASE_WORKFLOW = ".github/workflows/rust-release.yml"
RELEASE_JOBS = 13
# git grep -E patterns that the tag would freeze, with the paths each reads (between releases only the third
# matches: README's links to main, which `release_prep.py bump` pins): a fill
# placeholder or the rehearsal's stand-in for one, a candidate's <FACT-NAME> placeholder, a README link to main
# (PyPI shows that README), and the DuckDB route page's pre-B1 state.
STALE = {
    r"LEAD:|#ANCHOR|REHEARSAL-PLACEHOLDER": ("docs", "README.md"),
    r"<[A-Z][A-Z0-9_.]*-[A-Z0-9_.-]*[A-Z0-9]>": ("docs", "README.md"),
    r"MianliWang/pietto/(blob|tree)/main/": ("README.md",),
    r"Construction state: PLANNED|Until S04 lands the route": (
        "docs/spec/duckdb-arrow-route-v1.md",
    ),
}
GITHUB_HOSTS = {"api.github.com", "uploads.github.com"}
PUBLIC_PREFIXES = ("github_pat_", "ghp_", "pypi-")
PYPI_UPLOAD = "https://upload.pypi.org/legacy/"
# The wheel tag's platform part of each released wheel, in SHA256SUMS order; Gate 2 installs the third.
PLATFORMS = (
    "macosx_11_0_arm64",
    "manylinux_2_28_aarch64",
    "manylinux_2_28_x86_64",
    "win_amd64",
)
GATE2_PLATFORM = "manylinux_2_28_x86_64"
# The version owner that the native module reports (R-L5-7); src/pietto/cli.py no longer owns it.
RUST_VERSION = "rust/crates/pietto-cli-core/src/cli.rs"
# The dist-info members that maturin writes besides pyproject.toml's license-files, which it
# writes under licenses/. Any other member (a .pth) is refused. binding_problems() checks
# the content of each.
DIST_INFO = {"", "METADATA", "WHEEL", "RECORD", "entry_points.txt"}


class Stop(Exception):
    pass


def read_tokens(environ) -> tuple[str, ...]:
    """Both tokens, stripped and removed from environ; a malformed one stops naming only its variable."""
    tokens = tuple(environ.pop(name, "").strip() for name in TOKEN_VARIABLES)
    for name, token in zip(TOKEN_VARIABLES, tokens):
        if not TOKEN.fullmatch(token):
            raise Stop(
                f"{name} is unset or not a token (20 or more letters, digits, '_' or '-')"
            )
    return tokens


def shown(text: str, secrets: tuple[str, ...]) -> str:
    """text, unless it holds 4 characters of a secret in a row outside its public prefix."""
    for secret in secrets:
        # A window wholly inside github_pat_, ghp_ or pypi- is public ("gith" is in every GitHub URL).
        start = max(
            (
                len(prefix) - 3
                for prefix in PUBLIC_PREFIXES
                if secret.startswith(prefix)
            ),
            default=0,
        )
        if any(secret[i : i + 4] in text for i in range(start, len(secret) - 3)):
            return "<withheld: the text holds part of a token>\n"
    return text


def git(repo: Path, *args: str, binary: bool = False):
    result = subprocess.run(["git", "-C", str(repo), *args], capture_output=True)
    if result.returncode != 0:
        raise Stop(
            f"git {' '.join(args)}: {result.stderr.decode(errors='replace').strip()}"
        )
    return result.stdout if binary else result.stdout.decode()


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def slug(text: str) -> str:
    text = (
        re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text).replace("`", "").replace("*", "")
    )
    text = "".join(c for c in text.strip().lower() if c.isalnum() or c in "_- ")
    return text.replace(" ", "-")


def gate2_record(
    run: Path, commit: str, tree: str, wheel_name: str, wheel: bytes
) -> dict[str, object]:
    """Bind one local launcher run to the installed wheel. Never export raw log text."""
    try:
        logs = run / "logs"
        if (run / "RESULT").read_bytes().strip() != b"PASS" or (
            logs / "validate.exit"
        ).read_bytes().strip() != b"0":
            raise Stop("Gate 2 result or validation exit is not successful")
        launcher = (logs / "launcher.log").read_bytes()
        validation = (logs / "validate.log").read_bytes()
    except OSError:
        raise Stop("missing or unreadable Gate 2 evidence") from None

    def one(pattern: str, text: str, field: str) -> re.Match[str]:
        hits = list(re.finditer(pattern, text, re.MULTILINE))
        if len(hits) != 1:
            raise Stop(f"missing or ambiguous Gate 2 {field}")
        return hits[0]

    log = launcher.decode(errors="replace")
    head = one(r"^\S+ head=(\S+) tree=(\S+)$", log, "input")
    finish = one(r"^\S+ GATE2 (\S+) \S+ (\S+) (\S+)$", log, "verdict")
    if (
        head.groups() != (commit, tree)
        or finish.groups() != ("PASS", commit, tree)
        or head.start() >= finish.start()
        or finish.end() != len(log.rstrip())
    ):
        raise Stop(
            "Gate 2 input or final PASS does not match the release commit and tree"
        )

    ended = one(r"^\S+ END validate rc=(\S+) .*$", log, "validation exit")
    summary = one(r"^ +validate +(\S+) +\d+$", log, "validation summary")
    built = one(r"^wheel: (\S+)  (.+)$", log, "launcher wheel")
    if not (
        head.start() < ended.start() < summary.start() < built.start() < finish.start()
        and ended[1] == summary[1] == "0"
    ):
        raise Stop("inconsistent Gate 2 launcher validation status")

    tests = validation.decode(errors="replace")
    installed = one(r"^\[validate\] wheel (\S+) sha256=(\S+)$", tests, "wheel")
    digest = sha256(wheel)
    if installed.groups() != (wheel_name, digest) or (
        Path(built[2]).name,
        built[1],
    ) != (wheel_name, digest):
        raise Stop("Gate 2 installed wheel does not match the supplied wheel")
    # Select the only session before checking its version and outcome.
    # A second failing session must not disappear behind a success-only regex.
    platform = one(r"^platform .* -- Python .*$", tests, "interpreter")
    version = re.fullmatch(
        r"platform linux -- Python (3\.13\.\d+), pytest-.*", platform[0]
    )
    collection = one(r"^(\d+) workers \[(\d+) items\]$", tests, "collection")
    result = one(r"^=+ .* in .*s.* =+$", tests, "pytest result")
    if not log.startswith("\n" + result[0] + "\n", built.end()):
        raise Stop("Gate 2 launcher and validation test summaries disagree")
    if not re.fullmatch(
        r"\n\[validate\] tests completed in \d+\.\d+s\n\[validate\] total completed in \d+\.\d+s\n?",
        tests[result.end() :],
    ):
        raise Stop("unexpected or incomplete Gate 2 validation log")
    counts = re.fullmatch(
        r"=+ (\d+) passed(?:, (\d+) skipped)? in \d+(?:\.\d+)?s(?: \([0-9:]+\))? =+",
        result[0],
    )
    if not version or not counts or not int(collection[1]):
        raise Stop("unexpected Gate 2 pytest session")
    passed, skipped = int(counts[1]), int(counts[2] or 0)
    # Count pytest's individual progress marks as well as its summary.
    progress = tests[collection.end() : result.start()].splitlines()
    marks = []
    percent = 0
    for line in progress:
        if not line:
            continue
        match = re.fullmatch(r"([.s]+) +\[ *(\d{1,3})%\]", line)
        if not match or not percent <= int(match[2]) <= 100:
            raise Stop("unexpected Gate 2 pytest progress")
        percent = int(match[2])
        marks.append(match[1])
    events = "".join(marks)
    if (
        not installed.start() < platform.start() < collection.start() < result.start()
        or not passed
        or (events.count("."), events.count("s")) != (passed, skipped)
        or percent != 100
        or int(collection[2]) != passed + skipped
    ):
        raise Stop("inconsistent Gate 2 test counts or order")

    return {
        "commit": commit,
        "tree": tree,
        "result": "PASS",
        "python": version[1],
        "collected": len(events),
        "passed": passed,
        "skipped": skipped,
        "wheel": wheel_name,
        "wheel_sha256": digest,
        "launcher_sha256": sha256(launcher),
        "validate_sha256": sha256(validation),
    }


def preflight(
    repo: Path, commit: str, tree: str, version: str, dist: Path, gate2: Path, run: Path
) -> tuple[str, dict[str, bytes], list[str], dict[str, object]]:
    """Local checks only. Returns the heading, wheels, problems and local Gate 2 record."""
    problems: list[str] = []
    show = lambda path: git(repo, "show", f"{commit}:{path}", binary=True)  # noqa: E731
    if (actual := git(repo, "rev-parse", f"{commit}^{{tree}}").strip()) != tree:
        problems.append(
            f"the tree of {commit[:12]} is {actual}, not the Gate 2 tree {tree}"
        )
    project = tomllib.loads(show("pyproject.toml").decode())
    if project["project"]["version"] != version:
        problems.append(
            f"pyproject.toml at {commit[:12]} says {project['project']['version']}"
        )
    if f'_FALLBACK_VERSION: &str = "{version}";'.encode() not in show(RUST_VERSION):
        problems.append(f"{RUST_VERSION} fallback version differs")
    notes = show("docs/release-notes.md").decode()
    titles = re.findall(rf"^## (.* — {re.escape(version)})$", notes, re.MULTILINE)
    if len(titles) != 1:
        problems.append(
            f"docs/release-notes.md has {len(titles)} '## ... — {version}' headings"
        )
    left = [
        p
        for p in git(
            repo, "ls-tree", "--name-only", f"{commit}:docs/release-notes.d"
        ).split()
        if p != "README.md"
    ]
    if left:
        problems.append(f"fragments not assembled: {left}")
    for pattern, paths in STALE.items():
        found = subprocess.run(
            ["git", "-C", str(repo), "grep", "-n", "-E", pattern, commit, "--", *paths],
            capture_output=True,
        )
        if found.returncode not in (0, 1):  # 1: no match
            raise Stop(
                f"git grep {pattern}: {found.stderr.decode(errors='replace').strip()}"
            )
        problems.extend(
            f"{hit.removeprefix(commit + ':')} matches {pattern}"
            for hit in found.stdout.decode().splitlines()
        )
    author = git(repo, "log", "-1", "--format=%an <%ae>%n%cn <%ce>%n%B", commit)
    if author.splitlines()[:2] != [f"{NAME} <{EMAIL}>"] * 2:
        problems.append(
            f"commit identity is not {NAME} <{EMAIL}>: {author.splitlines()[:2]}"
        )
    if re.search(r"(?im)^co-authored-by:", author):
        problems.append("commit message has a Co-Authored-By trailer")
    if (
        subprocess.run(
            [
                "git",
                "-C",
                str(repo),
                "rev-parse",
                "-q",
                "--verify",
                f"refs/tags/v{version}",
            ],
            capture_output=True,
        ).returncode
        == 0
    ):
        problems.append(f"local tag v{version} already exists")
    # The abi3 floor that maturin tags (pyo3's abi3-py3N) must be the commit's requires-python.
    requires = project["project"].get("requires-python", "")
    if (floor := re.fullmatch(r">=3\.(\d+)", requires)) is None:
        raise Stop(f"requires-python {requires!r} at {commit[:12]} is not >=3.N")
    abi = f"cp3{floor[1]}-abi3"
    wheels = {f"pietto-{version}-{abi}-{p}.whl": p for p in PLATFORMS}
    names = sorted(p.name for p in dist.iterdir()) if dist.is_dir() else []
    if names != sorted([*wheels, "SHA256SUMS"]):
        raise Stop(
            f"{dist} must hold exactly {sorted(wheels)} and SHA256SUMS, holds {names}"
        )
    data = {name: (dist / name).read_bytes() for name in wheels}
    listed, computed = (dist / "SHA256SUMS").read_bytes(), sums_of(data)
    if listed != computed:
        problems.append(
            "SHA256SUMS is not the wheels' sha256; lines in one only: "
            f"{sorted(set(listed.decode(errors='replace').splitlines()) ^ set(computed.decode().splitlines()))}"
        )
    tracked = git(
        repo, "ls-tree", "-r", "-z", "--name-only", commit, "src/pietto"
    ).split("\0")[:-1]
    for name, platform in wheels.items():
        problems.extend(
            binding_problems(show, data[name], abi, platform, version, tracked)
        )
    wheel_name = f"pietto-{version}-{abi}-{GATE2_PLATFORM}.whl"
    installed = gate2.read_bytes()
    problems.extend(gate2_problems(data[wheel_name], installed))
    record = {}
    try:
        record = gate2_record(run, commit, actual, wheel_name, installed)
    except Stop as error:
        problems.append(str(error))
    return (titles[0] if len(titles) == 1 else ""), data, problems, record


def odd(name: str) -> bool:
    """A member name with an empty, . or .. component: a second name for a path, or a way out of the archive."""
    return any(part in ("", ".", "..") for part in name.removesuffix("/").split("/"))


def binding_problems(
    show, wheel: bytes, abi: str, platform: str, version: str, tracked: list[str]
) -> list[str]:
    """Every packaged file must be the commit's blob, byte for byte, and every
    file in tracked (the commit's src/pietto) must be in the wheel; so must the
    commit's license-files (under dist-info/licenses/). The native module and
    the implementation marker that build.rs writes are the only members under
    pietto/ that the commit does not hold: the one extension the platform
    loads, and a 64-digit lowercase hex code identity.

    No member name has an empty, . or .. component. The wheel has no duplicate
    member and, outside pietto/, only the DIST_INFO members and the
    license-files with their directories; each directory member is empty and
    holds a file member. Its entry_points.txt has exactly the commit's
    pyproject.toml scripts, its WHEEL says Root-Is-Purelib: false and the one
    Tag <abi>-<platform>, and its RECORD lists each file
    member's sha256 and size, with an empty row for itself. Its METADATA must
    carry the commit's README.md and dependencies.
    """
    problems: list[str] = []
    label = f"wheel {platform}"
    project = tomllib.loads(show("pyproject.toml").decode())["project"]
    # shortcut: license-files as the literal paths that pietto's pyproject.toml gives; a license-files glob
    # would need resolving here.
    licenses = project.get("license-files", [])
    known = DIST_INFO | {
        name
        for path in licenses
        for name in (
            f"licenses/{path}",
            *(f"{d}/" for d in PurePosixPath(f"licenses/{path}").parents[:-1]),
        )
    }
    info = f"pietto-{version}.dist-info/"
    native = {
        "pietto/_native.pyd" if platform == "win_amd64" else "pietto/_native.abi3.so",
        "pietto/_native.marker",
    }
    with zipfile.ZipFile(io.BytesIO(wheel)) as archive:
        names = archive.namelist()
        files = [name for name in names if not name.endswith("/")]
        meta = archive.read(f"{info}METADATA")
        if f"\nVersion: {version}\n" not in meta.decode():
            problems.append(f"{label} METADATA has another Version")
        problems.extend(metadata_problems(f"{label} METADATA", meta, show))
        if len(names) != len(set(names)):
            problems.append(f"{label} has duplicate members")
        for name in names:
            if odd(name):
                problems.append(
                    f"{label} member {name} has an empty, . or .. path component"
                )
            elif name.endswith("/") and (
                archive.getinfo(name).file_size
                or not any(f.startswith(name) for f in files)
            ):
                # odd() drops the slash and the content check skips it: pietto/cli.py/ would pass both.
                problems.append(
                    f"{label} directory member {name} has content or no file member under it"
                )
            elif name == "pietto/_native.marker":
                if not re.fullmatch(rb"[0-9a-f]{64}", archive.read(name)):
                    problems.append(f"{label} {name} is not a code identity")
            elif name in native:
                pass  # the extension: CI's replicas and SW-04 C vouch for its bytes
            elif name.startswith("pietto/"):
                if not name.endswith("/") and archive.read(name) != _blob(
                    show, f"src/{name}"
                ):
                    problems.append(f"{label} {name} differs from the commit")
            elif not (name.startswith(info) and name.removeprefix(info) in known):
                problems.append(
                    f"{label} member {name} is neither under pietto/ nor a known dist-info member"
                )
            elif (
                (path := name.removeprefix(f"{info}licenses/")) != name
                and not name.endswith("/")
                and archive.read(name) != _blob(show, path)
            ):
                problems.append(f"{label} {name} differs from the commit")
        problems.extend(
            f"{label} lacks {path}"
            for path in sorted(set(tracked) - {f"src/{name}" for name in names})
        )
        problems.extend(f"{label} lacks {name}" for name in sorted(native - set(names)))
        problems.extend(
            f"{label} lacks {info}licenses/{path}"
            for path in licenses
            if f"{info}licenses/{path}" not in names
        )
        scripts = configparser.ConfigParser(delimiters=("=",), interpolation=None)
        scripts.optionxform = str  # script names keep their case
        scripts.read_string(archive.read(f"{info}entry_points.txt").decode())
        groups = {
            "console_scripts": project.get("scripts", {}),
            "gui_scripts": project.get("gui-scripts", {}),
            **project.get("entry-points", {}),
        }
        if {group: dict(scripts[group]) for group in scripts.sections()} != {
            g: e for g, e in groups.items() if e
        }:
            problems.append(
                f"{label} entry_points.txt differs from the commit's pyproject.toml scripts"
            )
        fields = [
            line.partition(": ")[::2]
            for line in archive.read(f"{info}WHEEL").decode().splitlines()
        ]
        if sorted(f for f in fields if f[0] in ("Root-Is-Purelib", "Tag")) != [
            ("Root-Is-Purelib", "false"),
            ("Tag", f"{abi}-{platform}"),
        ]:
            problems.append(
                f"{label} WHEEL is not Root-Is-Purelib: false with the one Tag {abi}-{platform}"
            )
        rows = [[f"{info}RECORD", "", ""]]
        for name in files:
            if name != f"{info}RECORD":
                data = archive.read(name)
                digest = (
                    base64.urlsafe_b64encode(hashlib.sha256(data).digest())
                    .rstrip(b"=")
                    .decode()
                )
                rows.append([name, f"sha256={digest}", str(len(data))])
        if sorted(
            csv.reader(archive.read(f"{info}RECORD").decode().splitlines())
        ) != sorted(rows):
            problems.append(
                f"{label} RECORD does not list each file member's sha256 and size"
            )
    return problems


def gate2_problems(release: bytes, gate2: bytes) -> list[str]:
    """PL.135 (3)'s byte reading of SW-04 A′: the release's Linux x86-64 wheel has
    the member list of the wheel that Gate 2 installed, in order, and each member's
    content; only the zip's own fields, such as the time stamps that follow the
    commit time, may differ."""
    label = f"wheel {GATE2_PLATFORM}"
    with (
        zipfile.ZipFile(io.BytesIO(release)) as ours,
        zipfile.ZipFile(io.BytesIO(gate2)) as theirs,
    ):
        names = ours.namelist()
        if names != theirs.namelist():
            return [
                f"{label} member list is not Gate 2's wheel's; in one only: "
                f"{sorted(set(names) ^ set(theirs.namelist()))}"
            ]
        return [
            f"{label} {name} differs from Gate 2's wheel"
            for name in names
            if ours.read(name) != theirs.read(name)
        ]


def metadata_problems(label: str, meta: bytes, show) -> list[str]:
    """PyPI's page shows the first upload's metadata: its body must be the
    commit's README.md byte for byte and the line end that maturin adds, and its
    Requires-Dist and Provides-Extra lines must be the commit's pyproject.toml
    dependencies and extras."""
    head, _, body = meta.partition(b"\n\n")
    problems = (
        []
        if body == (_blob(show, "README.md") or b"") + b"\n"
        else [f"{label} description is not the commit's README.md"]
    )
    project = tomllib.loads(show("pyproject.toml").decode())["project"]
    extras = project.get("optional-dependencies", {})
    # shortcut: maturin's spelling of each requirement, compared verbatim; a requirement with spaces or a
    # marker in pyproject.toml would need packaging's normalization here.
    want = [
        *project.get("dependencies", []),
        *(f"{r} ; extra == '{e}'" for e, rs in extras.items() for r in rs),
    ]
    fields = [line.partition(": ")[::2] for line in head.decode().splitlines()]
    if sorted(v for k, v in fields if k == "Requires-Dist") != sorted(want):
        problems.append(
            f"{label} Requires-Dist differs from the commit's pyproject.toml"
        )
    if sorted(v for k, v in fields if k == "Provides-Extra") != sorted(extras):
        problems.append(
            f"{label} Provides-Extra differs from the commit's pyproject.toml"
        )
    return problems


def _blob(show, path: str) -> bytes | None:
    try:
        return show(path)
    except Stop:
        return None


def sums_of(data: dict[str, bytes]) -> bytes:
    """sha256sum's lines, sorted by name as the compare job's `sha256sum *.whl` lists them."""
    return "".join(f"{sha256(data[name])}  {name}\n" for name in sorted(data)).encode()


def write_sums(out: Path, data: dict[str, bytes]) -> bytes:
    out.mkdir(parents=True, exist_ok=False)
    sums = sums_of(data)
    (out / "SHA256SUMS").write_bytes(sums)
    return sums


def pypi_problems(document: dict, local: dict[str, bytes]) -> list[str]:
    """Compare the PyPI JSON document of the version with the local files."""
    remote = {
        item["filename"]: item["digests"]["sha256"] for item in document.get("urls", [])
    }
    expected = {name: sha256(content) for name, content in local.items()}
    if remote == expected:
        return []
    return [f"PyPI lists {remote}, local is {expected}"]


def http(
    url: str,
    token: str | None = None,
    method: str = "GET",
    body: bytes | None = None,
    content_type: str = "application/json",
) -> tuple[int, bytes]:
    headers = {"User-Agent": AGENT}
    parts = urllib.parse.urlsplit(url)
    github = parts.scheme == "https" and parts.hostname in GITHUB_HOSTS
    if github:
        headers |= {
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
        }
    if body is not None:
        headers["Content-Type"] = content_type
    request = urllib.request.Request(url, data=body, method=method, headers=headers)
    if github and token:
        # Unredirected: urllib does not carry it to a redirect's host.
        request.add_unredirected_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(request, timeout=120) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


def must(status_body: tuple[int, bytes], *ok: int) -> dict:
    status, body = status_body
    if status not in ok:
        # Whole body: shown() must see all of it before the print cuts it.
        raise Stop(f"HTTP {status}: {body.decode(errors='replace')}")
    return json.loads(body) if body and status < 300 else {}


def check_ci(commit: str, jobs: int, token: str) -> tuple[str, int]:
    """The lines to print (they quote the server's run ids) when the natural CI of
    commit and the Windows and release-wheel runs dispatched on it passed, and the
    release-wheel run's id."""
    lines = ""
    for label, event, query, path, count in (
        ("natural CI", "push", "&event=push", ".github/workflows/ci.yml", jobs),
        # Every event: a daily run on the commit counts too, so a green dispatch
        # never stands in for a failed or unfinished one.
        ("Windows", "workflow_dispatch", "", WINDOWS_WORKFLOW, WINDOWS_JOBS),
        ("release wheels", "workflow_dispatch", "", RELEASE_WORKFLOW, RELEASE_JOBS),
    ):
        runs = must(
            http(
                f"{API}/repos/{OWNER_REPO}/actions/runs?head_sha={commit}{query}&branch=main&per_page=100",
                token,
            ),
            200,
        )
        ci = [r for r in runs["workflow_runs"] if r["path"] == path]
        own = [r for r in ci if r["event"] == event]
        # One run on the event, and every run completed, green and on attempt 1, never
        # a rerun (Lean Gate v3): a failed Windows or release-wheel run is repaired in a
        # child commit, not dispatched again.
        if len(own) != 1 or any(
            (r["run_attempt"], r["status"], r["conclusion"])
            != (1, "completed", "success")
            for r in ci
        ):
            raise Stop(
                f"{label} of {commit[:12]}: {[(r['id'], r['event'], r['run_attempt'], r['status'], r['conclusion']) for r in ci]}"
            )
        (run,) = own
        listed = must(
            http(
                f"{API}/repos/{OWNER_REPO}/actions/runs/{run['id']}/jobs?per_page=100",
                token,
            ),
            200,
        )
        done = [j for j in listed["jobs"] if j["conclusion"] == "success"]
        if listed["total_count"] != count or len(done) != count:
            raise Stop(
                f"{label} run {run['id']}: {len(done)} of {listed['total_count']} jobs succeeded, need {count}/{count}"
            )
        lines += f"{label} run {run['id']} attempt {run['run_attempt']}: {count}/{count} jobs succeeded\n"
    return lines, run["id"]  # the loop's last run: the release-wheel one


def check_artifact(commit: str, run: int, token: str, files: dict[str, bytes]) -> str:
    """The line to print when the release-wheel run's artifact release-wheels-<commit>,
    fetched by the run's id, is the zip whose sha256 GitHub recorded and holds exactly
    files (--dist-dir's wheels and SHA256SUMS), byte for byte."""
    name = f"release-wheels-{commit}"
    listed = must(
        http(
            f"{API}/repos/{OWNER_REPO}/actions/runs/{run}/artifacts?per_page=100",
            token,
        ),
        200,
    )["artifacts"]
    found = [a for a in listed if a["name"] == name and not a["expired"]]
    if len(found) != 1:
        raise Stop(
            f"release-wheel run {run}: artifacts {[(a['name'], a['expired']) for a in listed]}, need one unexpired {name}"
        )
    (artifact,) = found
    # The token stays with api.github.com: the redirect to the signed blob URL drops it.
    status, content = http(artifact["archive_download_url"], token)
    if status != 200 or artifact["digest"] != f"sha256:{sha256(content)}":
        raise Stop(
            f"artifact {name}: HTTP {status}, sha256 {sha256(content)}, GitHub recorded {artifact['digest']}"
        )
    with zipfile.ZipFile(io.BytesIO(content)) as archive:
        names = archive.namelist()
        differ = sorted(
            n
            for n in {*names, *files}
            if n not in names or n not in files or archive.read(n) != files[n]
        )
        if differ or len(names) != len(files):
            raise Stop(f"artifact {name} differs from --dist-dir: {differ}")
    return f"release-wheel run {run} artifact {name}: {len(files)} files equal to --dist-dir\n"


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--tree", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--dist-dir", type=Path, required=True)
    parser.add_argument("--gate2-wheel", type=Path, required=True)
    parser.add_argument("--gate2-run", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--ci-jobs", type=int, required=True)
    parser.add_argument("--execute", action="store_true")
    args = parser.parse_args(argv)
    run = args.execute
    version, tag = args.version, f"v{args.version}"
    secrets: tuple[str, ...] = ()
    try:
        if run:
            if set(CI_VARIABLES) & os.environ.keys():
                raise Stop(
                    f"--execute is refused where {' or '.join(CI_VARIABLES)} is set; nothing was done"
                )
            # Before the first git command, so no child process inherits a token.
            secrets = read_tokens(os.environ)
        commit = git(args.repo, "rev-parse", f"{args.commit}^{{commit}}").strip()
        title, data, problems, record = preflight(
            args.repo,
            commit,
            args.tree,
            version,
            args.dist_dir,
            args.gate2_wheel,
            args.gate2_run,
        )
        sums = write_sums(args.out, data)
        if not problems:
            with (args.out / "gate2.json").open("x", encoding="utf-8") as output:
                json.dump(record, output, indent=2, sort_keys=True)
                output.write("\n")
    except (Stop, FileExistsError) as error:
        print(f"STOP {shown(str(error), secrets)}", file=sys.stderr)
        return 1
    except Exception as error:  # noqa: BLE001
        if not run:
            raise  # no token was read: the traceback is safe and says where
        # As below: a message or traceback can quote what the tokens were near, so only the type is printed.
        print(f"STOP {type(error).__name__} (message not printed)", file=sys.stderr)
        return 1
    print(
        f"{'EXECUTE' if run else 'DRY RUN'}: pietto {version} from {commit} (Gate 2 tree {args.tree})"
    )
    print(f"SHA256SUMS written to {args.out / 'SHA256SUMS'}:\n{sums.decode()}", end="")
    for problem in problems:
        print(f"PREFLIGHT {problem}", file=sys.stderr)
    # The comparator itself: equal digests pass, one changed digest fails.
    fake = {
        "urls": [
            {"filename": n, "digests": {"sha256": sha256(c)}} for n, c in data.items()
        ]
    }
    assert pypi_problems(fake, data) == []
    fake["urls"][0]["digests"]["sha256"] = "0" * 64
    assert pypi_problems(fake, data) != []
    notes_url = f"https://github.com/{OWNER_REPO}/blob/{tag}/docs/release-notes.md#{slug(title)}"
    body = (
        f"pietto {version} public alpha.\n\nRelease notes: {notes_url}\n\n"
        "The wheels are the files on PyPI. Check downloaded files with "
        "`sha256sum --ignore-missing -c SHA256SUMS`.\n"
    )
    release = {
        "tag_name": tag,
        "target_commitish": commit,
        "name": f"pietto {version}",
        "body": body,
        "draft": True,
        "prerelease": True,
    }
    assets = {**data, "SHA256SUMS": sums}
    plan = [
        f"git ls-remote {REMOTE} refs/heads/main refs/tags/{tag}: main must be {commit}, no tag",
        f"GET {API}/repos/{OWNER_REPO}/actions/runs?head_sha={commit}&event=push&branch=main: CI {args.ci_jobs}/{args.ci_jobs} success",
        f"GET {API}/repos/{OWNER_REPO}/actions/runs?head_sha={commit}&branch=main: every Windows run success, one dispatched, its {WINDOWS_JOBS}/{WINDOWS_JOBS} jobs success",
        f"GET {API}/repos/{OWNER_REPO}/actions/runs?head_sha={commit}&branch=main: every release-wheel run success, one dispatched, its {RELEASE_JOBS}/{RELEASE_JOBS} jobs success",
        f"GET {API}/repos/{OWNER_REPO}/actions/runs/<that run>/artifacts: release-wheels-{commit}, its sha256 GitHub's digest, its {len(assets)} files equal to --dist-dir's",
        f"GET {API}/repos/{OWNER_REPO}/releases/tags/{tag}: must be 404",
        f"GET {PYPI_JSON.format(version=version)}: must be 404",
        f"git -c user.name='{NAME}' -c user.email={EMAIL} tag -a {tag} -m 'pietto {version}' {commit}",
        f"git push {REMOTE} refs/tags/{tag}; ls-remote must show {tag}^{{}} = {commit}",
        f"POST {API}/repos/{OWNER_REPO}/releases {json.dumps(release)}",
        *(
            f"POST <upload_url>?name={name} ({len(content)} bytes, sha256 {sha256(content)})"
            for name, content in assets.items()
        ),
        "PATCH the release: draft false, prerelease true; download each asset and compare sha256",
        f"UV_PUBLISH_TOKEN=<env> uv publish --trusted-publishing never --publish-url {PYPI_UPLOAD} --check-url https://pypi.org/simple/ {' '.join(sorted(data))}",
        f"GET {PYPI_JSON.format(version=version)} until all {len(data)} files are listed; compare digests; download each file and compare sha256",
    ]
    if not run:
        print("\nwould do, in order:")
        for step in plan:
            print(f"  - {step}")
        print("comparator self-check passed; no credential read, no network used")
        return 1 if problems else 0
    if problems:
        print("STOP preflight failed; nothing was done", file=sys.stderr)
        return 1
    try:
        gh, pypi = secrets
        uv = shutil.which("uv")
        if uv is None:
            raise Stop("uv not found on PATH")
        remote = git(
            args.repo, "ls-remote", REMOTE, "refs/heads/main", f"refs/tags/{tag}"
        )
        if remote.split() != [commit, "refs/heads/main"]:
            raise Stop(f"remote is not main = {commit} without {tag}: {remote.split()}")
        lines, release_run = check_ci(commit, args.ci_jobs, gh)
        print(shown(lines, secrets), end="")
        # Equal files (SHA256SUMS included), so the ones published are the run's.
        print(shown(check_artifact(commit, release_run, gh, assets), secrets), end="")
        must(http(f"{API}/repos/{OWNER_REPO}/releases/tags/{tag}", gh), 404)
        must(http(PYPI_JSON.format(version=version)), 404)
        git(
            args.repo,
            "-c",
            f"user.name={NAME}",
            "-c",
            f"user.email={EMAIL}",
            "tag",
            "-a",
            tag,
            "-m",
            f"pietto {version}",
            commit,
        )
        tagger = git(
            args.repo,
            "for-each-ref",
            f"refs/tags/{tag}",
            "--format=%(taggername) %(taggeremail)",
        ).strip()
        if tagger != f"{NAME} <{EMAIL}>":
            raise Stop(f"tagger is {tagger}")
        git(args.repo, "push", REMOTE, f"refs/tags/{tag}")
        peeled = git(args.repo, "ls-remote", REMOTE, f"refs/tags/{tag}^{{}}").split()
        if peeled[:1] != [commit]:
            raise Stop(f"remote {tag} peels to {peeled}")
        print(f"tag {tag} pushed")
        created = must(
            http(
                f"{API}/repos/{OWNER_REPO}/releases",
                gh,
                "POST",
                json.dumps(release).encode(),
            ),
            201,
        )
        upload = created["upload_url"].split("{")[0]
        for name, content in assets.items():
            must(
                http(
                    f"{upload}?name={name}",
                    gh,
                    "POST",
                    content,
                    "application/octet-stream",
                ),
                201,
            )
        published = must(
            http(
                f"{API}/repos/{OWNER_REPO}/releases/{created['id']}",
                gh,
                "PATCH",
                json.dumps({"draft": False, "prerelease": True}).encode(),
            ),
            200,
        )
        listed = {a["name"]: a["browser_download_url"] for a in published["assets"]}
        if sorted(listed) != sorted(assets):
            raise Stop(f"release assets are {sorted(listed)}")
        for name, url in listed.items():
            status, content = http(url)
            if status != 200 or sha256(content) != sha256(assets[name]):
                raise Stop(
                    f"GitHub asset {name}: HTTP {status}, sha256 {sha256(content)}"
                )
        print(
            shown(
                f"GitHub pre-release {published['html_url']}: {len(assets)} assets byte-equal\n",
                secrets,
            ),
            end="",
        )
        env = {**os.environ, "UV_PUBLISH_TOKEN": pypi}
        files = [str(args.dist_dir / name) for name in sorted(data)]
        upload_run = subprocess.run(
            [
                uv,
                "publish",
                "--trusted-publishing",
                "never",
                "--publish-url",
                PYPI_UPLOAD,
                "--check-url",
                "https://pypi.org/simple/",
                *files,
            ],
            env=env,
            capture_output=True,
            text=True,
        )
        print(shown(upload_run.stdout + upload_run.stderr, secrets), end="")
        if upload_run.returncode != 0:
            raise Stop(f"uv publish exited {upload_run.returncode}")
        for attempt in range(20):
            status, raw = http(PYPI_JSON.format(version=version))
            document = json.loads(raw) if status == 200 else {}
            if status == 200 and len(document.get("urls", [])) == len(data):
                break
            time.sleep(15)
        else:
            raise Stop(f"PyPI did not list all {len(data)} files within 5 minutes")
        if found := pypi_problems(document, data):
            raise Stop(found[0])
        for item in document["urls"]:
            status, content = http(item["url"])
            if status != 200 or sha256(content) != sha256(data[item["filename"]]):
                raise Stop(
                    f"PyPI file {item['filename']}: HTTP {status}, sha256 {sha256(content)}"
                )
        print(f"PyPI {version}: all {len(data)} files listed and downloaded byte-equal")
    except Stop as error:
        print(f"STOP {shown(str(error), secrets)[:500]}", file=sys.stderr)
        return 1
    except Exception as error:  # noqa: BLE001
        # A message can quote a request header, so only the type is printed.
        print(f"STOP {type(error).__name__} (message not printed)", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
