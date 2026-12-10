"""Rebuild the Linux x86-64 release wheel twice on this host and compare it with CI's (SW-04 C).

The image is the one the release workflow pins at --commit for linux-x86_64, by digest, and it
must be QUALIFIED_IMAGE, whose SQLite build PL.123's campaign qualified (l3campaign, PL.138 (8)):
any other digest stops before anything runs, since a new digest reruns the campaign first
(route stop point 12). Each build gets its own `git archive` of --commit under --work, which
must not exist, SOURCE_DATE_EPOCH the commit time, and runs the recipe's build script in the
image, as the workflow's Linux step does. Exit 0 only when both wheels are named as --ci-wheel
and equal it byte for byte.

Dry run by default: it checks the digest and prints the commands, and runs no container. Only
--execute pulls and runs the image (by digest), and only the lead runs it (SW-04 (iii)).

usage: python3 -I -B scripts/rebuild_release_wheel.py --repo ROOT --commit SHA
           --ci-wheel WHEEL --work DIR [--execute]
"""

from __future__ import annotations

import argparse
import hashlib
import io
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile

# publish_release.py's RELEASE_WORKFLOW; tests/test_repo_release_notes_fragments.py ties the two.
RELEASE_WORKFLOW = ".github/workflows/rust-release.yml"
BUILD = "tools/native/release/build-manylinux.sh"
IMAGE = re.compile(r"quay\.io/pypa/manylinux_2_28_x86_64@sha256:[0-9a-f]{64}")
QUALIFIED_IMAGE = (
    "quay.io/pypa/manylinux_2_28_x86_64"
    "@sha256:d086f64cddcace250ef0f0073583c51b8298159303290a730c9f59bd91edfd2c"
)


class Stop(Exception):
    pass


def git(repo: Path, *args: str) -> bytes:
    result = subprocess.run(["git", "-C", str(repo), *args], capture_output=True)
    if result.returncode != 0:
        raise Stop(
            f"git {' '.join(args)}: {result.stderr.decode(errors='replace').strip()}"
        )
    return result.stdout


def docker(*args: str) -> int:
    """The container runner; the tests replace it."""
    return subprocess.run(["docker", *args]).returncode


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--ci-wheel", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--execute", action="store_true")
    args = parser.parse_args(argv)
    try:
        commit = (
            git(args.repo, "rev-parse", f"{args.commit}^{{commit}}").decode().strip()
        )
        workflow = git(args.repo, "show", f"{commit}:{RELEASE_WORKFLOW}").decode()
        if (images := sorted(set(IMAGE.findall(workflow)))) != [QUALIFIED_IMAGE]:
            raise Stop(
                f"{RELEASE_WORKFLOW} at {commit[:12]} pins {images}, not the qualified {QUALIFIED_IMAGE}"
            )
        epoch = git(args.repo, "log", "-1", "--format=%ct", commit).decode().strip()
        ci = args.ci_wheel.read_bytes()
        if args.work.exists():
            raise Stop(f"{args.work} exists")
        if args.execute:
            archive = git(args.repo, "archive", "--format=tar", commit)
            args.work.mkdir(parents=True)
    except (Stop, OSError) as error:
        print(f"STOP {error}", file=sys.stderr)
        return 1
    runs = [
        (
            args.work / f"src-{n}",
            args.work / f"out-{n}",
            [
                "run",
                "--rm",
                "-e",
                f"SOURCE_DATE_EPOCH={epoch}",
                "-e",
                f"HOST_UID={os.getuid()}",
                "-v",
                f"{args.work / f'src-{n}'}:/io:ro",
                "-v",
                f"{args.work / f'out-{n}'}:/out",
                QUALIFIED_IMAGE,
                "bash",
                f"/io/{BUILD}",
            ],
        )
        for n in (1, 2)
    ]
    print(
        f"{'EXECUTE' if args.execute else 'DRY RUN'}: {QUALIFIED_IMAGE} rebuilds {commit} "
        f"(SOURCE_DATE_EPOCH={epoch}) against {args.ci_wheel.name} sha256 {hashlib.sha256(ci).hexdigest()}"
    )
    if not args.execute:
        for command in (["pull", QUALIFIED_IMAGE], *(c for _, _, c in runs)):
            print(f"  - docker {' '.join(command)}")
        return 0
    if docker("pull", QUALIFIED_IMAGE) != 0:
        print("STOP docker pull failed", file=sys.stderr)
        return 1
    equal = True
    for n, (source, out, command) in enumerate(runs, 1):
        with tarfile.open(fileobj=io.BytesIO(archive)) as tree:
            tree.extractall(source, filter="data")
        out.mkdir()
        if (code := docker(*command)) != 0:
            print(f"STOP build {n}: docker exited {code}", file=sys.stderr)
            return 1
        built = sorted(out.iterdir())
        names = [p.name for p in built]
        same = names == [args.ci_wheel.name] and built[0].read_bytes() == ci
        digests = [hashlib.sha256(p.read_bytes()).hexdigest() for p in built]
        print(
            f"build {n}: {names} sha256 {digests}:{'equal to' if same else 'NOT equal to'} CI's"
        )
        equal &= same
    return 0 if equal else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
