"""Check a native release wheel's shape (the release recipe, .github/workflows/rust-release.yml).

    python -I tools/native/release/check_wheel.py WHEEL PLATFORM [FORBIDDEN ...]

PLATFORM is linux-x86_64, linux-aarch64, macos-arm64 or windows-x86_64. Checks: the file name
and WHEEL tag are cp312-abi3-<the platform's release tag>, not purelib; Requires-Python is
>=3.12 (the abi3 floor); exactly one extension pietto/_native.<abi3.so|pyd> and the
implementation marker; RECORD lists every file with its sha256; the extension holds none of
the FORBIDDEN strings (build-host paths). Prints one JSON object; exit 1 on any failure.
"""

import base64
import csv
import hashlib
import io
import json
import sys
import zipfile
from email.parser import Parser
from pathlib import Path

TAGS = {
    "linux-x86_64": ("manylinux_2_28_x86_64", "abi3.so"),
    "linux-aarch64": ("manylinux_2_28_aarch64", "abi3.so"),
    "macos-arm64": ("macosx_11_0_arm64", "abi3.so"),
    "windows-x86_64": ("win_amd64", "pyd"),
}


def check(path: Path, platform: str, forbidden: list[str]) -> list[str]:
    plat, suffix = TAGS[platform]
    tag = f"cp312-abi3-{plat}"
    problems = []
    if not path.name.endswith(f"-{tag}.whl"):
        problems.append(f"file name {path.name} does not end in -{tag}.whl")
    with zipfile.ZipFile(path) as whl:
        names = whl.namelist()
        info = next(n.split("/")[0] for n in names if n.endswith(".dist-info/WHEEL"))
        wheel = Parser().parsestr(whl.read(f"{info}/WHEEL").decode())
        if wheel.get_all("Tag") != [tag] or wheel["Root-Is-Purelib"] != "false":
            problems.append(
                f"WHEEL Tag {wheel.get_all('Tag')} purelib {wheel['Root-Is-Purelib']}"
            )
        floor = Parser().parsestr(whl.read(f"{info}/METADATA").decode())[
            "Requires-Python"
        ]
        if floor != ">=3.12":
            problems.append(f"Requires-Python {floor!r} is not the abi3 floor >=3.12")
        native = sorted(n for n in names if n.startswith("pietto/_native."))
        if native != sorted([f"pietto/_native.{suffix}", "pietto/_native.marker"]):
            problems.append(f"native files {native}")
        record = {
            row[0]: row[1]
            for row in csv.reader(io.StringIO(whl.read(f"{info}/RECORD").decode()))
        }
        if set(record) != set(names):
            problems.append(
                f"RECORD and archive differ: {sorted(set(record) ^ set(names))}"
            )
        for name in names:
            if name in record and record[name]:
                digest = base64.urlsafe_b64encode(
                    hashlib.sha256(whl.read(name)).digest()
                ).rstrip(b"=")
                if record[name] != f"sha256={digest.decode()}":
                    problems.append(f"RECORD hash differs for {name}")
        ext = (
            whl.read(f"pietto/_native.{suffix}")
            if f"pietto/_native.{suffix}" in names
            else b""
        )
        problems += [
            f"extension holds {s!r}" for s in forbidden if s and s.encode() in ext
        ]
    return problems


if __name__ == "__main__":
    wheel_path, platform, *forbidden = sys.argv[1:]
    found = check(Path(wheel_path), platform, forbidden)
    digest = hashlib.sha256(Path(wheel_path).read_bytes()).hexdigest()
    print(
        json.dumps(
            {"wheel": Path(wheel_path).name, "sha256": digest, "problems": found},
            indent=1,
        )
    )
    sys.exit(1 if found else 0)
