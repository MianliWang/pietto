"""The release recipe's wheel checks (tools/native/release, rust-release.yml).

check_wheel.py accepts a wheel of the release shape for each platform and names
each way a wheel departs from it; install_matrix.py requires each GIL
interpreter to resolve this platform's abi3 wheel and load it natively, each
free-threaded one 0.2.3's pure wheel, and only 3.14t and 3.15 may be missing.
"""

from __future__ import annotations

import base64
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
from typing import Any
import zipfile

import pytest

RELEASE = Path(__file__).resolve().parents[1] / "tools/native/release"


def _load(name: str) -> Any:
    spec = importlib.util.spec_from_file_location(
        f"pietto_release_{name}", RELEASE / f"{name}.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.path.insert(0, str(RELEASE))  # install_matrix imports its sibling
    try:
        spec.loader.exec_module(module)
    finally:
        sys.path.remove(str(RELEASE))
    return module


check_wheel = _load("check_wheel")
install_matrix = _load("install_matrix")
EXTENSION = b"\x7fELF built under /src and /cargo"
# The sections of THIRD_PARTY_NOTICES.md: one named text for the crates' own code, one in
# the native-wheel section with each platform's C++ runtime row, and one that no wheel has.
NOTICES = (
    "# Third-party notices\n\n## Wheels and dependencies\n\n"
    "| Material | Licence |\n|---|---|\n| The TOML parser | `LICENSES/tomli.txt` |\n\n"
    "## Native wheels\n\n"
    "| Component | Licence |\n|---|---|\n| Rust crates | `LICENSES/Rust-crates.txt` |\n"
    "| libstdc++ | GPL-3.0-or-later WITH GCC-exception-3.1 |\n"
    "| libc++ | Apache-2.0 WITH LLVM-exception |\n"
    "| The static MSVC runtime | Visual Studio's distributable code |\n\n## Sources\n\n"
    "| Material | Licence |\n|---|---|\n| A tool | `LICENSES/tool.txt` |\n"
).encode()
LICENSES = (
    "LICENSE",
    "LICENSES/SOURCES.md",
    "LICENSES/tomli.txt",
    "LICENSES/Rust-crates.txt",
    *check_wheel.ALWAYS[3:],
    *(text for _, texts in check_wheel.CXX_RUNTIME.values() for text in texts),
)


def _wheel(
    tmp_path: Path,
    platform: str = "linux-x86_64",
    *,
    tag: str | None = None,
    purelib: str = "false",
    floor: str = ">=3.13",
    extra: dict[str, bytes] | None = None,
    drop: tuple[str, ...] = (),
    record: dict[str, str] | None = None,
) -> Path:
    plat, suffix = check_wheel.TAGS[platform]
    tag = tag or f"cp313-abi3-{plat}"
    info = "pietto-0.2.3.dist-info"
    files = {
        "pietto/__init__.py": b"",
        f"pietto/_native.{suffix}": EXTENSION,
        "pietto/_native.marker": b"0" * 64,
        "pietto/_native.pyi": b"",
        f"{info}/licenses/THIRD_PARTY_NOTICES.md": NOTICES,
        **{f"{info}/licenses/{name}": b"text" for name in LICENSES},
        f"{info}/WHEEL": (
            f"Wheel-Version: 1.0\nRoot-Is-Purelib: {purelib}\nTag: {tag}\n"
        ).encode(),
        f"{info}/METADATA": (
            f"Metadata-Version: 2.4\nName: pietto\nVersion: 0.2.3\nRequires-Python: {floor}\n"
        ).encode(),
        **(extra or {}),
    }
    files = {name: data for name, data in files.items() if name not in drop}
    rows = {
        name: "sha256="
        + base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()
        for name, data in files.items()
    } | (record or {})
    lines = [f"{name},{digest},1" for name, digest in rows.items()]
    files[f"{info}/RECORD"] = ("\n".join([*lines, f"{info}/RECORD,,"]) + "\n").encode()
    path = tmp_path / f"pietto-0.2.3-{tag}.whl"
    with zipfile.ZipFile(path, "w") as whl:
        for name, data in files.items():
            whl.writestr(name, data)
    return path


@pytest.mark.parametrize("platform", tuple(check_wheel.TAGS))
def test_a_wheel_of_the_release_shape_passes(tmp_path: Path, platform: str) -> None:
    path = _wheel(tmp_path, platform)
    assert check_wheel.check(path, platform, ["/opt/runner/work", "/root/.cargo"]) == []
    done = subprocess.run(
        [sys.executable, "-I", str(RELEASE / "check_wheel.py"), str(path), platform],
        capture_output=True,
        text=True,
        check=False,
    )
    assert done.returncode == 0, done.stderr
    assert json.loads(done.stdout)["problems"] == []


@pytest.mark.parametrize(
    ("options", "platform", "forbidden", "problems"),
    [
        pytest.param(
            {"tag": "cp313-abi3-manylinux_2_39_x86_64"},
            "linux-x86_64",
            [],
            (
                "file name pietto-0.2.3-cp313-abi3-manylinux_2_39_x86_64.whl does not end",
                "WHEEL Tag ['cp313-abi3-manylinux_2_39_x86_64'] purelib false",
            ),
            id="a runner-native tag",
        ),
        pytest.param(
            {"purelib": "true"},
            "linux-x86_64",
            [],
            ("WHEEL Tag ['cp313-abi3-manylinux_2_28_x86_64'] purelib true",),
            id="purelib",
        ),
        pytest.param(
            {"floor": ">=3.12"},
            "macos-arm64",
            [],
            ("Requires-Python '>=3.12' is not the abi3 floor >=3.13",),
            id="another floor",
        ),
        pytest.param(
            {"tag": "cp312-abi3-manylinux_2_28_x86_64"},
            "linux-x86_64",
            [],
            (
                "file name pietto-0.2.3-cp312-abi3-manylinux_2_28_x86_64.whl does not end",
                "WHEEL Tag ['cp312-abi3-manylinux_2_28_x86_64'] purelib false",
            ),
            id="0.2.x's abi3 floor",
        ),
        pytest.param(
            {"drop": ("pietto/_native.marker",)},
            "windows-x86_64",
            [],
            ("native files ['pietto/_native.pyd', 'pietto/_native.pyi']",),
            id="no implementation marker",
        ),
        pytest.param(
            {"extra": {"pietto/_native.cpython-313-x86_64-linux-gnu.so": b""}},
            "linux-aarch64",
            [],
            ("native files ['pietto/_native.abi3.so', 'pietto/_native.cpython-313",),
            id="a second extension",
        ),
        pytest.param(
            {"drop": ("pietto-0.2.3.dist-info/licenses/LICENSES/Rust-crates.txt",)},
            "linux-x86_64",
            [],
            ("licenses: missing LICENSES/Rust-crates.txt",),
            id="a text the notices name",
        ),
        pytest.param(
            {"drop": ("pietto-0.2.3.dist-info/licenses/LICENSES/tomli.txt",)},
            "linux-x86_64",
            [],
            ("licenses: missing LICENSES/tomli.txt",),
            id="a text for the crates' own code",
        ),
        pytest.param(
            {"drop": ("pietto-0.2.3.dist-info/licenses/LICENSES/LLVM-exception.txt",)},
            "macos-arm64",
            [],
            ("licenses: missing LICENSES/LLVM-exception.txt",),
            id="the platform's C++ runtime text",
        ),
        pytest.param(
            {"record": {"pietto/__init__.py": "sha256=AAAA"}},
            "linux-x86_64",
            [],
            ("RECORD hash differs for pietto/__init__.py",),
            id="a RECORD hash",
        ),
        pytest.param(
            {"record": {"pietto/__init__.py": ""}},
            "linux-x86_64",
            [],
            ("RECORD hash differs for pietto/__init__.py",),
            id="a RECORD row without a hash",
        ),
        pytest.param(
            {"record": {"pietto/gone.py": "sha256=AAAA"}},
            "linux-x86_64",
            [],
            ("RECORD and archive differ: ['pietto/gone.py']",),
            id="a RECORD row with no file",
        ),
        pytest.param(
            {},
            "linux-x86_64",
            ["/opt/runner/work", "/src"],
            ("extension holds '/src'",),
            id="a build-host path",
        ),
    ],
)
def test_each_departure_from_the_release_shape_is_named(
    tmp_path: Path,
    options: dict[str, Any],
    platform: str,
    forbidden: list[str],
    problems: tuple[str, ...],
) -> None:
    found = check_wheel.check(
        _wheel(tmp_path, platform, **options), platform, forbidden
    )
    assert len(found) == len(problems), found
    assert all(f.startswith(p) for f, p in zip(found, problems)), found


def _facts(
    tags: list[str], implementation: str, *, free: bool = False, python: str = "3.14.10"
) -> str:
    return json.dumps(
        {
            "python": python,
            "gil_disabled": free,
            "version": "0.2.3",
            "tags": tags,
            "implementation": implementation,
        }
    )


@pytest.fixture
def installed(monkeypatch: pytest.MonkeyPatch, tmp_path: Path):
    """Replace the installers and the venv's interpreter: each call of check()
    finds the facts the test sets, and `pietto --version` answers 0.2.3."""
    state: dict[str, str] = {}

    def run(cmd: list[str]) -> subprocess.CompletedProcess:
        out = (
            state["facts"]
            if "-c" in cmd
            else "pietto 0.2.3\n"
            if "--version" in cmd
            else ""
        )
        return subprocess.CompletedProcess(cmd, 0, out, "")

    monkeypatch.setattr(install_matrix, "install", lambda *args: "")
    monkeypatch.setattr(install_matrix, "run", run)
    monkeypatch.setattr(
        install_matrix.tempfile, "mkdtemp", lambda prefix: str(tmp_path / prefix)
    )
    return state


ABI3 = "cp313-abi3-manylinux_2_28_x86_64"


@pytest.mark.parametrize(
    ("facts", "problem"),
    [
        pytest.param(_facts([ABI3], "native"), None, id="GIL: abi3, native"),
        pytest.param(
            _facts(["py3-none-any"], "python", free=True),
            None,
            id="free-threaded: the pure wheel",
        ),
        pytest.param(
            _facts(["py3-none-any"], "python", python="3.12.10"),
            None,
            id="3.12, below the floor: the pure wheel",
        ),
        pytest.param(
            _facts([ABI3], "native", python="3.12.10"),
            "3.14 pip: installed ['cp313-abi3-manylinux_2_28_x86_64'], wanted ['py3-none-any']",
            id="3.12: abi3",
        ),
        pytest.param(
            _facts(["py3-none-any"], "python"),
            "3.14 pip: installed ['py3-none-any'], wanted ['cp313-abi3-manylinux_2_28_x86_64']",
            id="GIL: the pure wheel (an empty release set)",
        ),
        pytest.param(
            _facts(["cp313-abi3-manylinux_2_28_aarch64"], "native"),
            "3.14 pip: installed ['cp313-abi3-manylinux_2_28_aarch64'], wanted",
            id="GIL: another platform's wheel",
        ),
        pytest.param(
            _facts([ABI3], "python"),
            "3.14 pip: implementation 'python'",
            id="GIL: abi3 that does not dispatch natively",
        ),
        pytest.param(
            _facts([ABI3], "native", free=True),
            "3.14 pip: installed ['cp313-abi3-manylinux_2_28_x86_64'], wanted ['py3-none-any']",
            id="free-threaded: abi3",
        ),
    ],
)
def test_each_interpreter_must_resolve_its_wheel(
    installed: dict[str, str], facts: str, problem: str | None
) -> None:
    installed["facts"] = facts
    problems = install_matrix.check("linux-x86_64", "3.14", "python3", "r", "f")
    if problem is None:
        assert problems == []
    else:
        assert problems and problems[0].startswith(problem), problems


def test_only_the_optional_interpreters_may_be_missing(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    pairs = ["3.12=", "3.13=", "3.14=", "3.14t=", "3.15="]
    monkeypatch.setattr(
        sys, "argv", ["install_matrix.py", "r", "f", "macos-arm64", *pairs]
    )
    assert install_matrix.main() == 1
    out = capsys.readouterr().out
    report = json.loads(out[out.index("{\n") :])
    assert report["problems"] == [
        f"{label}: no interpreter, and it is required"
        for label in ("3.12", "3.13", "3.14")
    ]
    monkeypatch.setattr(
        sys, "argv", ["install_matrix.py", "r", "f", "macos-arm64", *pairs[3:]]
    )
    assert install_matrix.main() == 0
