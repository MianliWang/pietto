"""Optional distribution selection; real clean install cells live in package_smoke."""

from __future__ import annotations

import base64
import hashlib
from pathlib import Path
import zipfile


from _pietto_repo_package import (
    license_members,
    smoke,
)


EXTRAS_DIFFER = "artifact Provides-Extra declarations differ"
REQUIREMENTS_DIFFER = "artifact runtime dependency/extra declarations differ"


def _artifact(
    tmp_path: Path,
    kind: str,
    metadata: bytes,
    *,
    missing: str = "",
    project: bytes | None = None,
    entry: bytes | None = None,
    license_damage: str = "",
) -> Path:
    contract = smoke._project_contract()
    licenses = license_members()
    if license_damage == "missing":
        licenses.pop("LICENSE")
    elif license_damage == "altered":
        licenses["LICENSE"] += b"\n"
    stem = f"{contract.name}-{contract.version}"
    if kind == "wheel":
        path = tmp_path / f"{stem}-py3-none-any.whl"
        info = f"{stem}.dist-info/"
        with zipfile.ZipFile(path, "w") as archive:
            for name in smoke._required_runtime_files("pietto"):
                if not name.endswith(missing) or not missing:
                    archive.writestr(name, b"")
            archive.writestr(
                info + "METADATA",
                metadata.replace(
                    b"Description-Content-Type: text/markdown\n",
                    b"Description-Content-Type: text/markdown; charset=UTF-8; variant=GFM\n",
                )
                + b"\n",
            )
            archive.writestr(info + "WHEEL", "Wheel-Version: 1.0\n")
            archive.writestr(
                info + "entry_points.txt",
                entry or b"[console_scripts]\npietto = pietto.cli:main\n",
            )
            for name, content in licenses.items():
                archive.writestr(f"{info}licenses/{name}", content)
            # The maturin wheel's own members: the extension and its marker, each a
            # RECORD row with its sha256, and the README as maturin spells it.
            native = {
                "pietto/_native.abi3.so": b"\x7fELF",
                "pietto/_native.marker": b"0" * 64,
            }
            rows = []
            for name, content in native.items():
                archive.writestr(name, content)
                digest = base64.urlsafe_b64encode(hashlib.sha256(content).digest())
                rows.append(
                    f"{name},sha256={digest.rstrip(b'=').decode()},{len(content)}\n"
                )
            archive.writestr(info + "RECORD", "".join(rows))
        return path
    raise AssertionError(f"no {kind} ships (SW-03)")


def _inspect(path: Path, kind: str) -> None:
    assert kind == "wheel"
    smoke._inspect_wheel(path, smoke._project_contract())
