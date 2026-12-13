from __future__ import annotations

from dataclasses import dataclass
import hashlib
from pathlib import Path
import posixpath
import struct


_SOURCE_A = b"shape Row:\n    id: Int\n"


def _write_package(
    project: Path,
    package_path: str,
    *,
    namespace: str = "example",
    name: str = "root",
    version: str = "1.0.0",
    assets: tuple[tuple[str, bytes], ...] = (("main.pietto", _SOURCE_A),),
    dependencies: tuple[tuple[str, str, str, str, str], ...] = (),
) -> str:
    package_root = project / package_path
    package_root.mkdir(parents=True, exist_ok=True)
    manifest = _manifest(
        namespace=namespace,
        name=name,
        version=version,
        assets=tuple(path for path, _ in assets),
        dependencies=dependencies,
    )
    (package_root / "pietto-package.toml").write_bytes(manifest)
    for logical_path, content in assets:
        path = package_root.joinpath(*logical_path.split("/"))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
    return _digest(manifest, assets)


@dataclass(frozen=True)
class _TreePackage:
    path: str  # project-relative directory; "." allowed
    name: str
    assets: tuple[tuple[str, bytes], ...] = (("main.pietto", _SOURCE_A),)
    dependencies: tuple[str, ...] = ()  # paths of earlier packages; duplicates kept
    namespace: str = "example"
    version: str = "1.0.0"


def _write_package_tree(
    project: Path, *packages: _TreePackage, stale: tuple[str, str] = ("", "")
) -> dict[str, str]:
    """Write ``packages`` (each after its dependencies, the root last), every
    dependency pinned to the digest written for it but the entry ``stale``
    names, (declaring path, dependency path), which pins zeros, and the
    schema-4 ``pietto.toml`` that activates the root; return each package's
    digest."""

    written: dict[str, _TreePackage] = {}
    digests: dict[str, str] = {}
    for package in packages:
        dependencies = tuple(
            (
                dependency.namespace,
                dependency.name,
                dependency.version,
                "0" * 64
                if (package.path, dependency.path) == stale
                else digests[dependency.path],
                posixpath.relpath(dependency.path, package.path),
            )
            for dependency in (written[path] for path in package.dependencies)
        )
        digests[package.path] = _write_package(
            project,
            package.path,
            namespace=package.namespace,
            name=package.name,
            version=package.version,
            assets=package.assets,
            dependencies=dependencies,
        )
        written[package.path] = package
    root = packages[-1]
    (project / "pietto.toml").write_bytes(
        "\n".join(
            (
                "schema_version = 4",
                "",
                "[package]",
                f'path = "{root.path}"',
                f'namespace = "{root.namespace}"',
                f'name = "{root.name}"',
                f'version = "{root.version}"',
                f'sha256 = "{digests[root.path]}"',
                "",
                "[capability_environment]",
                "",
            )
        ).encode()
    )
    return digests


def _manifest(
    *,
    namespace: str,
    name: str,
    version: str,
    assets: tuple[str, ...],
    dependencies: tuple[tuple[str, str, str, str, str], ...],
) -> bytes:
    lines = [
        "schema_version = 1",
        f'namespace = "{namespace}"',
        f'name = "{name}"',
        f'version = "{version}"',
    ]
    for path in assets:
        lines.extend(
            (
                "",
                "[[assets]]",
                'kind = "module_source"',
                f'path = "{path}"',
            )
        )
    for dep_namespace, dep_name, dep_version, sha256, path in dependencies:
        lines.extend(
            (
                "",
                "[[dependencies]]",
                f'namespace = "{dep_namespace}"',
                f'name = "{dep_name}"',
                f'version = "{dep_version}"',
                f'sha256 = "{sha256}"',
                f'path = "{path}"',
            )
        )
    return ("\n".join(lines) + "\n").encode()


def _digest(
    manifest: bytes,
    assets: tuple[tuple[str, bytes], ...],
) -> str:
    return hashlib.sha256(_stream(manifest, assets)).hexdigest()


def _stream(manifest: bytes, assets: tuple[tuple[str, bytes], ...]) -> bytes:
    """The package's stream, whose SHA-256 is its pin: the tag, then the
    manifest's record, then each asset's record in the manifest's order."""
    stream = bytearray(b"pietto-package-content-v1\0")
    for path, content in (("pietto-package.toml", manifest), *assets):
        path_bytes = path.encode()
        stream.extend(struct.pack(">Q", len(path_bytes)))
        stream.extend(path_bytes)
        stream.extend(struct.pack(">Q", len(content)))
        stream.extend(content)
    return bytes(stream)
