"""Generate, verify or compare Pietto's CycloneDX inventories offline."""

from __future__ import annotations

import argparse
import configparser
import csv
from email.parser import BytesHeaderParser
from functools import cache
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import re
import subprocess
import sys
import tomllib
from typing import Any
from urllib.parse import quote
import zipfile
import zlib

ROOT = Path(__file__).resolve().parents[1]
NATIVE = ROOT / "rust"
REVIEW = ROOT / "tools/pietto-review"
PLATFORMS = {
    "x86_64-unknown-linux-gnu": "manylinux_2_28_x86_64",
    "aarch64-unknown-linux-gnu": "manylinux_2_28_aarch64",
    "aarch64-apple-darwin": "macosx_11_0_arm64",
    "x86_64-pc-windows-msvc": "win_amd64",
}
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
Json = dict[str, Any]
Crate = tuple[str, str]


def sibling(name: str) -> Any:
    spec = importlib.util.spec_from_file_location(
        name, Path(__file__).with_name(name + ".py")
    )
    if spec is None or spec.loader is None:
        raise ImportError(name)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


notices = sibling("gen_native_notices")
publisher = sibling("publish_release")
vendor = sibling("vendor_duckdb")


class Refused(ValueError):
    pass


def require(ok: bool, message: str) -> None:
    if not ok:
        raise Refused(message)


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def hashes(digest: str) -> list[dict[str, str]]:
    require(bool(re.fullmatch("[a-f0-9]{64}", digest)), "invalid SHA-256")
    return [{"alg": "SHA-256", "content": digest}]


def properties(**items: str) -> list[dict[str, str]]:
    return [{"name": f"pietto:{k}", "value": v} for k, v in sorted(items.items())]


def identifier(name: str) -> str:
    require(
        bool(re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.+-]*", name)),
        "unexpected package identifier",
    )
    return name


def component(name: str, version: str, source: str, **props: str) -> Json:
    ref = f"{source}:{identifier(name)}@{identifier(version)}"
    item: Json = {
        "type": "library",
        "name": name,
        "version": version,
        "bom-ref": ref,
        "properties": properties(source=source, **props),
    }
    if source in ("cargo", "pypi"):
        item["purl"] = f"pkg:{source}/{name}@{quote(version, safe='')}"
    return item


def document(
    root: Json, nodes: dict[Any, Json], edges: dict[Any, set[Any]], starts: set[Any]
) -> bytes:
    """Emit a closed direct-edge graph, with stable identifiers and no host or clock fields."""
    refs = {key: item["bom-ref"] for key, item in nodes.items()}
    require(
        len({root["bom-ref"], *refs.values()}) == len(refs) + 1, "duplicate component"
    )
    require(
        nodes.keys() == edges.keys()
        and starts <= refs.keys()
        and all(deps <= refs.keys() for deps in edges.values()),
        "incomplete graph",
    )
    links = {root["bom-ref"]: starts} | {refs[key]: deps for key, deps in edges.items()}
    result = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {"component": root},
        "components": sorted(nodes.values(), key=lambda item: item["bom-ref"]),
        "dependencies": [
            {"ref": ref, "dependsOn": sorted(refs[d] for d in links[ref])}
            for ref in sorted(links)
        ],
    }
    return (json.dumps(result, sort_keys=True, indent=2) + "\n").encode()


def lock_root(lock: Path, data: bytes, **props: str) -> Json:
    name = lock.relative_to(ROOT).as_posix()
    return {
        "type": "file",
        "name": name,
        "bom-ref": f"lock:{name}",
        "hashes": hashes(sha(data)),
        "properties": properties(**props),
    }


def vendor_identity(version: str) -> dict[str, str]:
    require(version == vendor.VERSION, "unexpected vendored DuckDB version")
    directory = NATIVE / "vendor/duckdb"
    patch = NATIVE / f"vendor/patches/duckdb-{version}-pending.patch"
    require(
        not patch.is_symlink()
        and not directory.is_symlink()
        and not any(p.is_symlink() for p in directory.rglob("*")),
        "symlink in vendor input",
    )
    # File names only participate in this digest. No absolute paths are exported.
    tree = [(name, sha(data)) for name, data in vendor.files(directory).items()]
    require(bool(tree), "empty DuckDB vendor tree")
    return {
        "tree_sha256": sha(json.dumps(tree, separators=(",", ":")).encode()),
        "patch_sha256": sha(patch.read_bytes()),
        "upstream_pin_sha256": vendor.SHA256,
    }


def rust_item(package: Json, locked: Json) -> Json:
    name, version = package["name"], package["version"]
    manifest = Path(package["manifest_path"])
    require(package["source"] == locked.get("source"), "Cargo source mismatch")
    if package["source"] is not None:
        require(package["source"] == CRATES_IO, "unexpected Cargo registry")
        item = component(name, version, "cargo")
        item["hashes"] = hashes(locked["checksum"])
        registry = manifest.parents[3]
        require(
            registry.name == "registry" and manifest.parents[2].name == "src",
            "unsupported Cargo cache",
        )
        archive = (
            registry / "cache" / manifest.parents[1].name / f"{name}-{version}.crate"
        )
        with archive.open("rb") as stream:
            require(
                hashlib.file_digest(stream, "sha256").hexdigest() == locked["checksum"],
                f"crate archive checksum mismatch for {name} {version}",
            )
        return item
    if name == "duckdb":
        require(
            manifest == NATIVE / "vendor/duckdb/Cargo.toml", "unexpected DuckDB source"
        )
        return component(name, version, "vendored", **vendor_identity(version))
    own = REVIEW if name == "pietto-review" else NATIVE / "crates" / identifier(name)
    require(manifest == own / "Cargo.toml", "unrecognized path dependency")
    return component(
        name, version, "workspace", manifest_sha256=sha(manifest.read_bytes())
    )


def cargo_inventory(
    workspace: Path, metadata: Json, usage: str
) -> tuple[bytes, dict[Crate, Json]]:
    lock = workspace / "Cargo.lock"
    data = lock.read_bytes()
    packages = tomllib.loads(data.decode())["package"]
    locked = {(p["name"], p["version"]): p for p in packages}
    ids = {p["id"]: (p["name"], p["version"]) for p in metadata["packages"]}
    require(
        len(locked) == len(packages) == len(ids) == len(metadata["packages"])
        and locked.keys() == set(ids.values()),
        "Cargo metadata does not match the lock",
    )
    items = {
        ids[p["id"]]: rust_item(p, locked[ids[p["id"]]]) for p in metadata["packages"]
    }
    edges = {
        ids[n["id"]]: {ids[d] for d in n["dependencies"]}
        for n in metadata["resolve"]["nodes"]
    }
    starts = {ids[d] for d in metadata["workspace_members"]}
    root = lock_root(
        lock,
        data,
        usage=usage,
        basis="cargo-metadata-all-targets",
        manifest_sha256=sha((workspace / "Cargo.toml").read_bytes()),
    )
    return document(root, items, edges, starts), items


def pillow_archive(config: Json, lock: Json) -> tuple[str, str] | None:
    """A checkout without the temporary constraint must use the usual PyPI path."""
    error = "unapproved Pillow constraint"
    tool = config.get("tool", {})
    manifest = lock.get("manifest", {})
    require(isinstance(tool, dict) and isinstance(manifest, dict), error)
    uv = tool.get("uv", {})
    require(isinstance(uv, dict), error)
    pins = uv.get("constraint-dependencies", [])
    locked = manifest.get("constraints", [])
    require(
        isinstance(pins, list)
        and all(isinstance(pin, str) for pin in pins)
        and isinstance(locked, list)
        and all(isinstance(entry, dict) for entry in locked),
        error,
    )
    pins = [pin for pin in pins if re.match(r"\s*pillow(?![\w.-])", pin, re.I)]
    locked = [entry for entry in locked if entry.get("name") == "pillow"]
    if not pins and not locked:
        return None
    require(len(pins) == 1, error)
    match = re.fullmatch(
        r"pillow @ (https://github\.com/python-pillow/Pillow/archive/[0-9a-f]{40}\.tar\.gz)"
        r"#sha256=([0-9a-f]{64})",
        pins[0],
    )
    if match is None or locked != [{"name": "pillow", "url": match[1]}]:
        raise Refused(error)
    return match[1], match[2]


def python_inventory(project: Json, lock: Path) -> bytes:
    data = lock.read_bytes()
    resolved = tomllib.loads(data.decode())
    packages = resolved["package"]
    by_name = {p["name"]: p for p in packages}
    require(len(packages) == len(by_name), "ambiguous uv package resolution")
    manifest = lock.with_name("pyproject.toml").read_bytes()
    archive = pillow_archive(tomllib.loads(manifest.decode()), resolved)
    require(archive is None or "pillow" in by_name, "missing Pillow source")
    root = by_name[project["name"]]
    require(
        root["source"] == {"editable": "."} and root["version"] == project["version"],
        "uv project mismatch",
    )
    extras = root.get("optional-dependencies", {})
    pins = {
        extra: sorted(
            f"{edge['name']}=={by_name[edge['name']]['version']}" for edge in deps
        )
        for extra, deps in extras.items()
    }
    require(
        all(edge.keys() == {"name"} for deps in extras.values() for edge in deps)
        and pins == {k: sorted(v) for k, v in project["optional-dependencies"].items()}
        and not project["dependencies"]
        and not root.get("dependencies"),
        "uv optional or runtime dependencies differ from pyproject.toml",
    )
    # The union over platforms. Follow only requested transitive extras.
    uses: dict[str, set[str]] = {name: set() for name in by_name}
    edges: dict[str, set[str]] = {name: set() for name in by_name}
    pending = [
        (root["name"], edge, f"{kind}:{identifier(group)}")
        for kind, groups in (("extra", extras), ("tool", root["dev-dependencies"]))
        for group, deps in groups.items()
        for edge in deps
    ]
    seen = set()
    while pending:
        owner, edge, usage = pending.pop()
        name = edge["name"]
        dep = by_name[name]
        require(
            edge.get("version", dep["version"]) == dep["version"]
            and edge.get("source", dep["source"]) == dep["source"],
            "uv dependency mismatch",
        )
        edges[owner].add(name)
        uses[name].add(usage)
        key = (name, usage, tuple(edge.get("extra", ())))
        if key in seen:
            continue
        seen.add(key)
        pending.extend((name, child, usage) for child in dep.get("dependencies", ()))
        for extra in edge.get("extra", ()):
            pending.extend(
                (name, child, usage) for child in dep["optional-dependencies"][extra]
            )

    items = {}
    for name, package in by_name.items():
        if package is root:
            items[name] = component(
                name, package["version"], "workspace", usage="project"
            )
            continue
        require(bool(uses[name]), "unreachable uv package")
        usage = ",".join(sorted(uses[name]))
        if name == "pillow" and archive is not None:
            url, digest = archive
            require(
                package.get("version") == "13.1.0.dev0"
                and package.get("source") == {"url": url}
                and package.get("sdist") == {"hash": f"sha256:{digest}"}
                and "wheels" not in package,
                "unapproved Pillow source",
            )
            item = component(name, package["version"], "github", usage=usage)
            item["externalReferences"] = [
                {"type": "distribution", "url": url, "hashes": hashes(digest)}
            ]
            items[name] = item
            continue
        require(
            package["source"] == {"registry": "https://pypi.org/simple"},
            "unexpected Python registry",
        )
        item = component(name, package["version"], "pypi", usage=usage)
        files = [*package.get("wheels", ())]
        if "sdist" in package:
            files.append(package["sdist"])
        refs = []
        for file in files:
            require(
                isinstance(file, dict)
                and isinstance(file.get("url"), str)
                and isinstance(file.get("hash"), str)
                and bool(
                    re.fullmatch(
                        r"https://files\.pythonhosted\.org/packages/[a-zA-Z0-9_+%./-]+",
                        file["url"],
                    )
                )
                and file["hash"].startswith("sha256:"),
                "unexpected PyPI artifact",
            )
            refs.append(
                {
                    "type": "distribution",
                    "url": file["url"],
                    "hashes": hashes(file["hash"].removeprefix("sha256:")),
                }
            )
        require(
            bool(refs) and len({ref["url"] for ref in refs}) == len(refs),
            "missing or duplicate PyPI artifact",
        )
        item["externalReferences"] = sorted(refs, key=lambda ref: ref["url"])
        items[name] = item
    return document(
        lock_root(
            lock,
            data,
            basis="uv-lock-marker-union",
            manifest_sha256=sha(manifest),
        ),
        items,
        edges,
        {root["name"]},
    )


def wheel_abi(project: Json) -> str:
    floor = re.fullmatch(r">=3\.(\d+)", project["requires-python"])
    if not floor:
        raise Refused("unexpected Python floor")
    return f"cp3{floor[1]}-abi3"


def wheel_inputs(
    dist: Path, project: Json, abi: str, *, commit: str | None = None
) -> dict[str, bytes]:
    """Check the wheel set and packaged files. No proof of native build features."""
    version = project["version"]
    names = {
        f"pietto-{version}-{abi}-{platform}.whl": platform
        for platform in publisher.PLATFORMS
    }
    require(
        not dist.is_symlink()
        and {p.name for p in dist.iterdir()} == {*names, "SHA256SUMS"}
        and all(p.is_file() and not p.is_symlink() for p in dist.iterdir()),
        "invalid wheel directory",
    )
    data = {name: (dist / name).read_bytes() for name in names}
    require(
        (dist / "SHA256SUMS").read_bytes() == publisher.sums_of(data),
        "wheel SHA256SUMS mismatch",
    )
    if commit is None:
        tracked = [
            file.relative_to(ROOT).as_posix()
            for file in (ROOT / "src/pietto").rglob("*")
            if file.is_file() and file.suffix in (".py", ".pyi", ".json")
        ]
    else:
        tracked = publisher.git(
            ROOT,
            "--no-replace-objects",
            "ls-tree",
            "-r",
            "-z",
            "--name-only",
            commit,
            "src/pietto",
        ).split("\0")[:-1]
    allowed = {"pyproject.toml", "README.md", *tracked, *project["license-files"]}

    @cache
    def show(name: str) -> bytes:
        if name not in allowed:
            raise publisher.Stop("unknown file")
        if commit is not None:
            return publisher.git(
                ROOT, "--no-replace-objects", "show", f"{commit}:{name}", binary=True
            )
        return (ROOT / name).read_bytes()

    for name, platform in names.items():
        with zipfile.ZipFile(io.BytesIO(data[name])) as archive:
            metadata = BytesHeaderParser().parsebytes(
                archive.read(f"pietto-{version}.dist-info/METADATA")
            )
        require(
            metadata.get_all("Name") == ["pietto"]
            and metadata.get_all("Version") == [version]
            and metadata.get_all("Requires-Python") == [project["requires-python"]]
            and not publisher.binding_problems(
                show, data[name], abi, platform, version, tracked
            ),
            f"wheel contents or checkout do not match for {platform}",
        )
    return data


def wheel_inventory(
    filename: str,
    target: str,
    packages: dict[Crate, Json],
    graph: dict[Crate, set[Crate]],
    wheel: bytes | None,
    lock_sha: str,
) -> bytes:
    items = {key: packages[key] for key in graph}
    starts = {key for key in graph if key[0] == "pietto-native"}
    require(len(starts) == 1, "ambiguous native wheel root")
    # The same metadata can accompany a smaller extension built without DuckDB.
    # The dependency root must remain the projection, never the observed wheel.
    props = {
        "target": target,
        "expected_wheel": filename,
        "expected_feature": notices.FEATURES,
        "cargo_lock_sha256": lock_sha,
        "basis": "cargo-tree-normal-no-proc-macro-projection",
        "coverage": "Projected Rust dependencies only. Native features, binary linkage, bundled C/C++ and system runtime are unverified.",
    }
    root: Json = {
        "type": "application",
        "name": f"Pietto Cargo projection for {target}",
        "bom-ref": f"projection:{target}",
    }
    if wheel is not None:
        props["observed_wheel_sha256"] = sha(wheel)
        extension = (
            "pietto/_native.pyd"
            if PLATFORMS[target] == "win_amd64"
            else "pietto/_native.abi3.so"
        )
        with zipfile.ZipFile(io.BytesIO(wheel)) as archive:
            digest = hashlib.sha256()
            with archive.open(extension) as binary:
                while chunk := binary.read(1024 * 1024):
                    digest.update(chunk)
            props["observed_extension_sha256"] = digest.hexdigest()
            props["observed_marker"] = archive.read("pietto/_native.marker").decode(
                "ascii"
            )
    root["properties"] = properties(**props)
    return document(root, items, graph, starts)


def inventories(dist: Path | None) -> dict[str, bytes]:
    config = tomllib.loads((ROOT / "pyproject.toml").read_text("utf-8"))
    project = config["project"]
    require(
        config["tool"]["maturin"]["features"]
        == [notices.FEATURES.removeprefix("pietto-native/")],
        "unexpected maturin wheel features",
    )
    require(
        set(notices.TARGETS) == PLATFORMS.keys()
        and sorted(PLATFORMS.values()) == list(publisher.PLATFORMS),
        "release targets disagree",
    )
    abi = wheel_abi(project)
    main, packages = cargo_inventory(
        NATIVE, notices.native_metadata(), "main-workspace-lock"
    )
    tool_metadata = json.loads(
        notices.cargo("metadata", "--format-version", "1", workspace=REVIEW)
    )
    tool, _ = cargo_inventory(REVIEW, tool_metadata, "standalone-review-tool-lock")
    outputs = {
        "rust.cdx.json": main,
        "review.cdx.json": tool,
        "python.cdx.json": python_inventory(project, ROOT / "uv.lock"),
    }
    wheels = wheel_inputs(dist, project, abi) if dist is not None else {}
    lock_sha = sha((NATIVE / "Cargo.lock").read_bytes())
    for target, platform in PLATFORMS.items():
        name = f"pietto-{project['version']}-{abi}-{platform}.whl"
        outputs[name + ".cdx.json"] = wheel_inventory(
            name,
            target,
            packages,
            notices.linked_graph(target),
            wheels[name] if dist is not None else None,
            lock_sha,
        )
    return outputs


def write_or_check(directory: Path, documents: dict[str, bytes], check: bool) -> None:
    if check:
        require(
            not directory.is_symlink()
            and {p.name for p in directory.iterdir()} == documents.keys(),
            "inventory file set differs",
        )
        for name, expected in documents.items():
            item = directory / name
            require(
                not item.is_symlink()
                and item.is_file()
                and item.read_bytes() == expected,
                f"inventory differs for {name}",
            )
    else:
        directory.mkdir(exist_ok=False)
        for name, data in documents.items():
            with (directory / name).open("xb") as stream:
                stream.write(data)


Graph = tuple[dict[str, Json], dict[str, set[str]]]


def fields(item: Json) -> dict[str, str]:
    """Keep artifact hashes keyed by URL, including all platforms in the uv lock."""
    props = {p["name"]: p["value"] for p in item["properties"]}
    require(
        len(props) == len(item["properties"])
        and all(isinstance(k, str) and isinstance(v, str) for k, v in props.items()),
        "invalid or duplicate property",
    )
    for record in (item, *item.get("externalReferences", ())):
        if record is not item or "hashes" in record:
            (entry,) = record["hashes"]
            require(hashes(entry["content"]) == [entry], "expected SHA-256")
            key = "sha256" if record is item else record["url"]
            require(
                isinstance(key, str) and key not in props,
                "invalid or duplicate artifact",
            )
            props[key] = entry["content"]
    return props


def read_inventories(directory: Path) -> dict[str, Graph]:
    """Accept the generator's complete, canonical set. Never execute either checkout."""
    locks = {
        "lock:rust/Cargo.lock": "rust.cdx.json",
        "lock:tools/pietto-review/Cargo.lock": "review.cdx.json",
        "lock:uv.lock": "python.cdx.json",
    }
    targets = {f"projection:{target}" for target in PLATFORMS}
    graphs: dict[str, Graph] = {}
    require(not directory.is_symlink(), "unexpected inventory symlink")
    for path in directory.iterdir():
        require(path.is_file() and not path.is_symlink(), "unexpected inventory file")
        data = path.read_bytes()
        doc = json.loads(data)
        root = doc["metadata"]["component"]
        scope = root["bom-ref"]
        require(scope not in graphs, "duplicate inventory scope")
        if scope in locks:
            require(path.name == locks[scope], "wrong lock file")
        else:
            props = fields(root)
            target = props["pietto:target"]
            require(
                scope == f"projection:{target}"
                and scope in targets
                and path.name == props["pietto:expected_wheel"] + ".cdx.json"
                and path.name.endswith(f"-{PLATFORMS[target]}.whl.cdx.json"),
                "wrong projection target",
            )
        nodes = {item["bom-ref"]: item for item in doc["components"]}
        edges = {link["ref"]: set(link["dependsOn"]) for link in doc["dependencies"]}
        starts = edges.pop(scope)
        # Re-emitting also checks for duplicate rows, dropped fields and dangling edges.
        require(data == document(root, nodes, edges, starts), "noncanonical inventory")
        for ref, item in nodes.items():
            source = fields(item)["pietto:source"]
            require(
                ref
                == f"{source}:{identifier(item['name'])}@{identifier(item['version'])}",
                "inconsistent component identity",
            )
        graphs[scope] = (nodes | {scope: root}, edges | {scope: starts})
    require(graphs.keys() == locks.keys() | targets, "incomplete inventory set")
    rust = "lock:rust/Cargo.lock"
    packages = graphs[rust][0]
    uv = "lock:uv.lock"
    (project,) = graphs[uv][1][uv]
    version = graphs[uv][0][project]["version"]
    for scope in targets:
        projected = graphs[scope][0]
        details = fields(projected[scope])
        require(
            details["pietto:expected_wheel"].startswith(f"pietto-{version}-")
            and details["pietto:cargo_lock_sha256"] == fields(packages[rust])["sha256"]
            and all(
                item == packages.get(ref)
                for ref, item in projected.items()
                if ref != scope
            ),
            "projection differs from project or Rust lock",
        )
    return graphs


def changes(before: Graph, after: Graph) -> Json:
    """Match exact identities first. Never pair simultaneous versions arbitrarily."""
    left, old_edges = before
    right, new_edges = after
    removed = left.keys() - right.keys()
    added = right.keys() - left.keys()
    versions: dict[str, Json] = {}
    for action, refs in (("removed", removed), ("added", added)):
        for ref in sorted(refs):
            versions.setdefault(ref.rpartition("@")[0], {}).setdefault(
                action, []
            ).append(ref)
    versions = {name: group for name, group in versions.items() if len(group) == 2}
    for group in versions.values():
        removed.difference_update(group["removed"])
        added.difference_update(group["added"])
    digests = {}
    usage = {}
    edges = {}
    for ref in left.keys() | right.keys():
        a = fields(left[ref]) if ref in left else {}
        b = fields(right[ref]) if ref in right else {}
        old, new = a.get("pietto:usage"), b.get("pietto:usage")
        if ref not in left or ref not in right:
            if old != new:
                usage[ref] = [old, new]
            continue
        different = {
            key: [a.get(key), b.get(key)]
            for key in a.keys() | b.keys()
            # A development-only lock change does not change all four projections.
            if key != "pietto:cargo_lock_sha256"
            and (
                key.endswith("sha256")
                or key == "pietto:observed_marker"
                or key.startswith("https://")
            )
            and a.get(key) != b.get(key)
        }
        if different:
            digests[ref] = different
        if old_edges[ref] != new_edges[ref]:
            edges[ref] = {
                "removed": sorted(old_edges[ref] - new_edges[ref]),
                "added": sorted(new_edges[ref] - old_edges[ref]),
            }
        if old != new or (old and (different or ref in edges)):
            usage[ref] = [old, new]
    result = dict(
        added=sorted(added),
        removed=sorted(removed),
        versions=versions,
        digests=digests,
        usage=usage,
        edges=edges,
    )
    return {key: value for key, value in result.items() if value}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--out", type=Path, help="write only to a new directory")
    mode.add_argument(
        "--check", type=Path, help="recompute and compare an existing directory"
    )
    mode.add_argument(
        "--compare",
        type=Path,
        nargs=2,
        metavar=("BEFORE", "AFTER"),
        help="read two inventory sets and report changes by lock and target",
    )
    parser.add_argument(
        "--dist-dir",
        type=Path,
        help="check SHA256SUMS and record wheel hashes separately from projected graphs",
    )
    args = parser.parse_args()
    if args.compare and args.dist_dir:
        parser.error("--compare reads inventories only, omit --dist-dir")
    try:
        if args.compare:
            before, after = map(read_inventories, args.compare)
            report = {
                scope: changes(graph, after[scope]) for scope, graph in before.items()
            }
            print(json.dumps(report, indent=2, sort_keys=True))
            return 0
        if args.dist_dir and args.out:
            require(
                not args.out.resolve().is_relative_to(args.dist_dir.resolve()),
                "output may not be inside the wheel directory",
            )
        documents = inventories(args.dist_dir)
        write_or_check(args.check or args.out, documents, args.check is not None)
    except Refused as error:
        print(f"supply chain check refused: {error}", file=sys.stderr)
        return 1
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        RuntimeError,
        configparser.Error,
        csv.Error,
        subprocess.CalledProcessError,
        zipfile.BadZipFile,
        zlib.error,
        publisher.Stop,
    ) as error:
        print(f"supply chain check failed ({type(error).__name__})", file=sys.stderr)
        return 1
    mode_text = "verified" if args.check else "wrote"
    basis = "wheel hashes recorded" if args.dist_dir else "no wheel bytes"
    print(
        f"{mode_text} {len(documents)} CycloneDX 1.6 inventories "
        f"(projected targets only, native features unverified, {basis})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
