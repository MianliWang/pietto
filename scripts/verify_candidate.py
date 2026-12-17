"""Check a proposed release handoff offline. Never signs, pushes or publishes."""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
import zipfile
import zlib

from scripts import supply_chain as inventory

ROOT = inventory.ROOT
SIGNATURE = b"-----BEGIN SSH SIGNATURE-----\n"


def verify_tag(
    raw: bytes, version: str, commit: str, sums: str, gate: str, signers: Path
) -> None:
    """Bind the direct commit, version, wheel set and Gate 2 record to one signer."""
    if (
        re.fullmatch(r"0\.2\.(0|[1-9][0-9]*)", version) is None
        or re.fullmatch("[0-9a-f]{40}", commit) is None
        or any(re.fullmatch("[0-9a-f]{64}", digest) is None for digest in (sums, gate))
    ):
        raise ValueError("invalid release identity")
    message, separator, signature = raw.partition(SIGNATURE)
    if (
        not separator
        or SIGNATURE in signature
        or not signature.endswith(b"-----END SSH SIGNATURE-----\n")
    ):
        raise ValueError("expected one SSH signature")
    header, _, body = message.partition(b"\n\n")
    fields = header.split(b"\n")
    if (
        len(fields) != 4
        or fields[:3]
        != [f"object {commit}".encode(), b"type commit", f"tag v{version}".encode()]
        or not fields[3].startswith(b"tagger ")
        or body
        != f"pietto {version}\n\nSHA256SUMS-SHA256: {sums}\nGate2-SHA256: {gate}\n".encode()
    ):
        raise ValueError("tag does not match the requested release")
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "signature"
        path.write_bytes(separator + signature)
        subprocess.run(
            [
                "ssh-keygen",
                "-Y",
                "verify",
                "-f",
                str(signers.resolve(strict=True)),
                "-I",
                "pietto-release",
                "-n",
                "git",
                "-s",
                str(path),
            ],
            input=message,
            check=True,
        )


def verify(
    commit: str, dist: Path, gate: str, signers: Path, stage: Path | None
) -> None:
    git = inventory.publisher.git
    if git(ROOT, "--no-replace-objects", "rev-parse", "HEAD").strip() != commit:
        raise ValueError("expected the approved commit at HEAD")
    project = tomllib.loads(
        git(ROOT, "--no-replace-objects", "show", f"{commit}:pyproject.toml")
    )["project"]
    version = project["version"]
    tag = f"refs/tags/v{version}"
    raw = git(ROOT, "--no-replace-objects", "cat-file", "tag", tag, binary=True)
    sums = inventory.sha((dist / "SHA256SUMS").read_bytes())
    verify_tag(raw, version, commit, sums, gate, signers)
    data = inventory.wheel_inputs(
        dist, project, inventory.wheel_abi(project), commit=commit
    )
    if inventory.sha(inventory.publisher.sums_of(data)) != sums:
        raise ValueError("wheel set changed after signature verification")
    if stage is not None:
        stage.mkdir(exist_ok=False)
        for name, payload in data.items():
            with (stage / name).open("xb") as output:
                output.write(payload)
    print(f"Verified v{version} commit={commit} SHA256SUMS={sums} gate2={gate}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--dist-dir", required=True, type=Path)
    parser.add_argument("--gate2-sha256", required=True)
    parser.add_argument("--allowed-signers", required=True, type=Path)
    parser.add_argument(
        "--stage", type=Path, help="fresh directory for the verified wheel bytes"
    )
    args = parser.parse_args()
    try:
        verify(
            args.commit,
            args.dist_dir,
            args.gate2_sha256,
            args.allowed_signers,
            args.stage,
        )
    except (
        OSError,
        ValueError,
        KeyError,
        zipfile.BadZipFile,
        zlib.error,
        subprocess.CalledProcessError,
        inventory.publisher.Stop,
    ) as error:
        parser.exit(1, f"STOP {error}\n")


if __name__ == "__main__":
    main()
