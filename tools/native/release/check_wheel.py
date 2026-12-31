"""Check a native release wheel's shape (the release recipe, .github/workflows/rust-release.yml).

    python -I tools/native/release/check_wheel.py WHEEL PLATFORM [FORBIDDEN ...]

PLATFORM is linux-x86_64, linux-aarch64, macos-arm64 or windows-x86_64. Checks: the file name
and WHEEL tag are cp313-abi3-<the platform's release tag>, not purelib; Requires-Python is
>=3.13 (the abi3 floor, SW-28); exactly one extension pietto/_native.<abi3.so|pyd>, its type stub and
the implementation marker; RECORD lists every file with its sha256; the extension holds none of
the FORBIDDEN strings (build-host paths); the licence notices: the dist-info's licenses/ holds
every LICENSES/ path that THIRD_PARTY_NOTICES.md names up to the end of its native-wheel section,
the ASF NOTICE files of DuckDB's parquet extension, and this platform's C++ runtime: its section row
and, where its licence asks for one, its texts. Prints one JSON object; exit 1 on any failure.
"""

import base64
import csv
import hashlib
import io
import json
import re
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
# The C++ runtime each platform's extension links (the recipe's toolchains): the phrase its row in
# the native-wheel section starts with, and the texts the wheel must carry for it.
CXX_RUNTIME = {
    "linux-x86_64": (
        "libstdc++",
        ["LICENSES/GPL-3.0-or-later.txt", "LICENSES/GCC-exception-3.1.txt"],
    ),
    "linux-aarch64": (
        "libstdc++",
        ["LICENSES/GPL-3.0-or-later.txt", "LICENSES/GCC-exception-3.1.txt"],
    ),
    "macos-arm64": (
        "libc++",
        ["LICENSES/Apache-2.0.txt", "LICENSES/LLVM-exception.txt"],
    ),
    "windows-x86_64": ("The static MSVC runtime", []),
}
# Apache-2.0 section 4(d): the NOTICE files of the ASF works parquet compiles in (owner Q-L3-A = B).
ALWAYS = [
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    "LICENSES/SOURCES.md",
    "LICENSES/DuckDB-2.0.1/thrift-NOTICE",
    "LICENSES/DuckDB-2.0.1/parquet-format-NOTICE",
]
SECTION = "## Native wheels"


def notice_problems(whl: zipfile.ZipFile, info: str, platform: str) -> list[str]:
    carried = {
        n.removeprefix(f"{info}/licenses/")
        for n in whl.namelist()
        if n.startswith(f"{info}/licenses/")
    }
    notices = (
        whl.read(f"{info}/licenses/THIRD_PARTY_NOTICES.md").decode()
        if "THIRD_PARTY_NOTICES.md" in carried
        else ""
    )
    before, _, rest = notices.partition(f"\n{SECTION}\n")
    section = rest.split("\n## ", 1)[0]
    if not section:
        return [f"licenses: no {SECTION!r} section in THIRD_PARTY_NOTICES.md"]
    phrase, texts = CXX_RUNTIME[platform]
    named = set(re.findall(r"`(LICENSES/[^`]+)`", before + section))
    problems = [
        f"licenses: missing {path}"
        for path in sorted(named | set(ALWAYS) | set(texts))
        if path not in carried
    ]
    if not re.search(rf"^\| {re.escape(phrase)}", section, re.MULTILINE):
        problems.append(f"licenses: no row for {phrase} in {SECTION!r}")
    return problems


def check(path: Path, platform: str, forbidden: list[str]) -> list[str]:
    plat, suffix = TAGS[platform]
    tag = f"cp313-abi3-{plat}"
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
        if floor != ">=3.13":
            problems.append(f"Requires-Python {floor!r} is not the abi3 floor >=3.13")
        native = sorted(n for n in names if n.startswith("pietto/_native."))
        if native != sorted(
            [f"pietto/_native.{suffix}", "pietto/_native.marker", "pietto/_native.pyi"]
        ):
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
            if name in record and name != f"{info}/RECORD":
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
        problems += notice_problems(whl, info, platform)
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
