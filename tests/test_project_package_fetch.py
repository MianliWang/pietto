"""`pietto fetch` through the CLI (Phase84; addendum J2 to J5): a project
whose dependency directories are missing gets them from local streams or over
https from a loopback server with the test CA, then checks and emits byte for
byte as the project vendored by hand; each refusal prints its exact text and
leaves the tree as it found it; and no compile surface fetches. The walk's own
cases (the placement and name rules, the limits and deadlines, the races, the
interrupt, the response parser and the TLS matrix) are pietto-fetch's tests."""

from __future__ import annotations

import base64
from collections.abc import Iterator
import contextlib
from dataclasses import replace
import hashlib
import http.server
import os
from pathlib import Path
import re
import shutil
import ssl
import subprocess
import sys
import threading
import tomllib

import pytest

import _pietto_project_package_compilation as packages
from _pietto_project_package import _TreePackage, _stream
from pietto.compiler import compile_sql
from pietto.execution import CompileRejected, compile_query

DIALECT = "postgres"
GEO = "deps/model/deps/geo"
QUERY = ("--module", "queries.pietto", "--kind", "query", "--name", "customer_totals")
MISSING = (
    "project error: project_resource: Package dependency directory is missing, "
    "inaccessible, or changed. (path: deps/model)\n"
)
UNIX = pytest.mark.skipif(sys.platform == "win32", reason="fetch is refused on Windows")
LINUX = pytest.mark.skipif(
    sys.platform != "linux", reason="the https cases run on Linux"
)
TLS = (
    Path(__file__).resolve().parents[1]
    / "rust/crates/pietto-execution/tests/fixtures/forge_l5fp_exec3_tls"
)


def _project(tmp_path: Path) -> tuple[Path, Path, dict[str, str]]:
    """The shop example vendored by hand at ``shop``, with a third package
    nested in the model's directory and declared by the model; each
    dependency's stream in ``streams``, named by its pin; and the pins."""
    model, root = packages.tree(DIALECT)
    geo = _TreePackage(
        GEO, "geo", assets=(("geo.pietto", b"shape Point:\n    x: Int\n"),)
    )
    return _vendored(tmp_path, geo, replace(model, dependencies=(GEO,)), root)


def _vendored(tmp_path: Path, *tree: _TreePackage) -> tuple[Path, Path, dict[str, str]]:
    project = packages.write(tmp_path / "shop", tree, packages.contract(DIALECT))
    streams = tmp_path / "streams"
    streams.mkdir()
    pins = {}
    for dependency in tree[:-1]:
        package = dependency.path
        stream = _pack(project / package)
        pins[package] = hashlib.sha256(stream).hexdigest()
        (streams / pins[package]).write_bytes(stream)
    return project, streams, pins


def _pack(directory: Path) -> bytes:
    """The stream of a package directory, as ``package_pack.py`` writes it."""
    manifest = (directory / "pietto-package.toml").read_bytes()
    assets = tuple(
        (asset["path"], (directory / asset["path"]).read_bytes())
        for asset in tomllib.loads(manifest.decode("utf-8"))["assets"]
    )
    return _stream(manifest, assets)


def _listing(root: Path) -> dict[str, bytes | None]:
    """Each path beneath ``root``, links not followed, with a file's bytes."""
    found: dict[str, bytes | None] = {}
    for directory, folders, files in os.walk(root):
        for name in folders + files:
            path = Path(directory, name)
            regular = path.is_file() and not path.is_symlink()
            found[path.relative_to(root).as_posix()] = (
                path.read_bytes() if regular else None
            )
    return found


def _fetch(root: Path, *locations: Path | str) -> tuple[int, str, str]:
    """``fetch`` with each location as a ``--from``; an option (``--ca-file``,
    ``--sources``) and its value pass through as they are."""
    arguments: list[str] = []
    for location in map(str, locations):
        if location.startswith("--") or arguments[-1:] == ["--ca-file"]:
            arguments.append(location)
        else:
            arguments += ["--from", location]
    return packages.run(["fetch", "--project", str(root), *arguments])


def _pem(der: bytes, label: str) -> bytes:
    lines = base64.encodebytes(der)
    return b"-----BEGIN %s-----\n%s-----END %s-----\n" % (
        label.encode(),
        lines,
        label.encode(),
    )


@contextlib.contextmanager
def _https(tmp_path: Path, answers: dict[str, tuple[int, bytes]]) -> Iterator[str]:
    """A loopback HTTPS server with the test CA's ``server`` certificate
    (127.0.0.1); a GET of a path in ``answers`` gets its status and body, any
    other path 404. Yields the server's base, ``https://127.0.0.1:PORT``."""
    certificate = tmp_path / "server.crt"
    key = tmp_path / "server-key.txt"
    certificate.write_bytes(_pem((TLS / "server.der").read_bytes(), "CERTIFICATE"))
    key.write_bytes(_pem((TLS / "server.key.der").read_bytes(), "PRIVATE KEY"))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(certificate, key)

    class Streams(http.server.BaseHTTPRequestHandler):
        def do_GET(self) -> None:  # noqa: N802 (the handler's name)
            status, body = answers.get(self.path, (404, b""))
            self.send_response(status)
            if status == 302:
                self.send_header("Location", "https://127.0.0.1/elsewhere")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, format: str, *args: object) -> None:  # noqa: A002
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Streams)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"https://127.0.0.1:{server.server_address[1]}"
    finally:
        server.shutdown()
        server.server_close()
        thread.join()


@UNIX
def test_fetch_places_the_missing_packages_as_vendored_by_hand(tmp_path: Path) -> None:
    root, streams, _ = _project(tmp_path)
    vendored = _listing(root)
    compiled = (packages.check(root), packages.emit(root, DIALECT, "--all"))
    shutil.rmtree(root / "deps")
    absent = _listing(root)
    assert packages.run(["check", "--project", str(root)]) == (2, "", MISSING)
    assert _listing(root) == absent

    empty = tmp_path / "empty"
    empty.mkdir()
    assert _fetch(root, empty, streams) == (
        0,
        f"placed example/geo@1.0.0 at {GEO} from {streams}\n"
        f"placed example/model@1.0.0 at deps/model from {streams}\n",
        "",
    )
    assert _listing(root) == vendored
    assert (packages.check(root), packages.emit(root, DIALECT, "--all")) == compiled

    # A rerun reads no location: reading a FIFO at either pin would refuse it.
    fifos = tmp_path / "fifos"
    fifos.mkdir()
    for pin in os.listdir(streams):
        os.mkfifo(fifos / pin)
    assert _fetch(root, fifos) == (
        0,
        f"present example/geo@1.0.0 at {GEO}\npresent example/model@1.0.0 at deps/model\n",
        "",
    )
    assert _listing(root) == vendored


@UNIX
@pytest.mark.parametrize("direct", [False, True])
def test_a_shared_mount_is_placed_once_under_either_root_order(
    tmp_path: Path, direct: bool
) -> None:
    model, root = packages.tree(DIALECT)
    geo = _TreePackage("deps/geo", "geo")
    model = replace(model, dependencies=(geo.path,))
    maps = _TreePackage("deps/maps", "maps", dependencies=(geo.path,))
    entries = (model.path, maps.path) + ((geo.path,) if direct else ())
    for index, order in enumerate((entries, entries[::-1])):
        project, streams, _ = _vendored(
            tmp_path / str(index), geo, model, maps, replace(root, dependencies=order)
        )
        expected = _listing(project)
        shutil.rmtree(project / "deps")

        code, out, err = _fetch(project, streams)
        assert (code, err) == (0, "")
        assert (
            out.splitlines().count(
                f"placed example/geo@1.0.0 at deps/geo from {streams}"
            )
            == 1
        )
        assert _listing(project) == expected
        assert packages.check(project)[0] == 0


def _tamper(streams: Path, pin: str) -> None:
    data = (streams / pin).read_bytes()
    (streams / pin).write_bytes(data.replace(b"shape Point", b"shape Pound"))


@UNIX
@pytest.mark.parametrize(
    "case",
    [
        "missing",
        "partial",
        "tampered",
        "coordinated",
        "fifo",
        "url",
        "https",
        "unmounted",
        "link",
    ],
)
def test_a_refused_fetch_prints_its_text_and_leaves_the_tree_as_it_was(
    tmp_path: Path, case: str
) -> None:
    root, streams, pins = _project(tmp_path)
    if case == "coordinated":
        # The geo package and the model's pin for it change together: the
        # model's stream then fails the pin that the root declares for it.
        (root / GEO / "geo.pietto").write_bytes(b"shape Point:\n    x: Text\n")
        geo = _pack(root / GEO)
        (streams / hashlib.sha256(geo).hexdigest()).write_bytes(geo)
        model = root / packages.MODEL / "pietto-package.toml"
        model.write_bytes(
            model.read_bytes().replace(
                pins[GEO].encode(), hashlib.sha256(geo).hexdigest().encode()
            )
        )
        (streams / pins[packages.MODEL]).write_bytes(_pack(root / packages.MODEL))
    shutil.rmtree(root / "deps")
    error = "pietto fetch: error: "
    outside = tmp_path / "outside"
    locations: tuple[Path | str, ...] = (streams,)
    if case == "missing":
        locations = (outside,)
        outside.mkdir()
        expected = (
            f"{error}fetch_location: No --from location and no source holds the pinned "
            "stream of example/model@1.0.0.\n"
        )
    elif case == "partial":
        # The model is placed first; its own dependency is in no location, so
        # the run removes the model again.
        (streams / pins[GEO]).unlink()
        expected = (
            f"{error}fetch_location: No --from location and no source holds the pinned "
            "stream of example/geo@1.0.0.\n"
        )
    elif case == "tampered":
        # The geo stream alone changes: the model, placed first, is removed.
        _tamper(streams, pins[GEO])
        expected = (
            f"{error}fetch_content: The stream of example/geo@1.0.0 at {streams} does "
            "not match its pin.\n"
        )
    elif case == "coordinated":
        expected = (
            f"{error}fetch_content: The stream of example/model@1.0.0 at {streams} does "
            "not match its pin.\n"
        )
    elif case == "fifo":
        (streams / pins[packages.MODEL]).unlink()
        os.mkfifo(streams / pins[packages.MODEL])
        expected = (
            f"{error}fetch_location: The stream of example/model@1.0.0 at {streams} is "
            "not a regular file.\n"
        )
    elif case == "url":
        locations = ("file:///streams",)
        expected = (
            f"{error}fetch_location: Location file:///streams is not a local directory "
            "or a valid https location: scheme.\n"
        )
    elif case == "https":
        locations = (streams, "https://pkgs.example/streams")
        expected = (
            f"{error}fetch_location: Location https://pkgs.example/streams is an https "
            "location; pass --ca-file.\n"
        )
    elif case == "unmounted":
        locations = (tmp_path / "nowhere", streams)
        expected = f"{error}fetch_location: Location {tmp_path / 'nowhere'} could not be read.\n"
    else:
        outside.mkdir()
        (root / "deps").symlink_to(outside, target_is_directory=True)
        code, out, expected = packages.run(["check", "--project", str(root)])
        assert (code, out, expected.startswith("project error: ")) == (2, "", True)
    before = _listing(root)
    assert _fetch(root, *locations) == (2, "", expected)
    assert _listing(root) == before
    if case == "link":
        assert not any(outside.iterdir()), "nothing written outside the root"


def test_sources_without_a_ca_file_is_a_usage_error(tmp_path: Path) -> None:
    assert packages.run(["fetch", "--project", str(tmp_path), "--sources"]) == (
        2,
        "",
        "usage: pietto fetch [-h] --project PROJECT [--from LOCATION] [--ca-file FILE]\n"
        "                    [--sources]\n"
        "pietto fetch: error: --sources needs --ca-file\n",
    )


@pytest.mark.skipif(sys.platform != "win32", reason="the Windows refusal")
def test_fetch_is_refused_on_windows_before_any_location_is_read(
    tmp_path: Path,
) -> None:
    root, _, _ = _project(tmp_path)
    shutil.rmtree(root / "deps")
    before = _listing(root)
    nowhere = tmp_path / "nowhere"
    assert _fetch(root, nowhere, "--ca-file", nowhere, "--sources") == (
        2,
        "",
        "pietto fetch: error: fetch_destination: pietto fetch is unavailable on Windows; "
        "place each package directory by hand.\n",
    )
    assert _listing(root) == before


def test_no_compile_surface_fetches_a_missing_dependency_with_a_source(
    tmp_path: Path,
) -> None:
    root = packages.write(
        tmp_path / "shop", packages.tree(DIALECT), packages.contract(DIALECT)
    )
    manifest = root / "pietto-package.toml"
    entry = f'path = "{packages.MODEL}"\n'
    assert manifest.read_text("utf-8").count(entry) == 1
    manifest.write_text(
        manifest.read_text("utf-8").replace(
            entry, f'{entry}source = "https://pkgs.example/streams"\n'
        ),
        "utf-8",
    )
    config = root / "pietto.toml"  # the root, now edited, is read unpinned
    config.write_text(
        re.sub(r'sha256 = "[0-9a-f]{64}"\n', "", config.read_text("utf-8"))
    )
    shutil.rmtree(root / "deps")
    before = _listing(root)

    assert packages.run(["check", "--project", str(root)]) == (2, "", MISSING)
    code, document, err = packages.emit(root, DIALECT, *QUERY)
    assert (code, err, "Package dependency directory is missing" in document) == (
        2,
        "",
        True,
    )
    emission = compile_sql(
        root,
        module="queries.pietto",
        kind="query",
        name="customer_totals",
        dialect=DIALECT,
        emission_contract=packages.CONTRACT,
    )
    assert emission.document == document.encode()
    with pytest.raises(CompileRejected) as rejected:
        compile_query(
            root,
            module="queries.pietto",
            kind="query",
            name="customer_totals",
            dialect=DIALECT,
            emission_contract=packages.CONTRACT,
        )
    assert rejected.value.emission == document.encode()
    if sys.platform != "win32":
        assert _fetch(root, tmp_path) == (
            2,
            "",
            "pietto fetch: error: fetch_location: example/model@1.0.0 is in no --from "
            "location; pass --sources to fetch it from its source "
            "https://pkgs.example/streams.\n",
        )
    assert _listing(root) == before


@LINUX
def test_https_fetch_places_the_missing_packages_as_vendored_by_hand(
    tmp_path: Path,
) -> None:
    root, streams, pins = _project(tmp_path)
    vendored = _listing(root)
    compiled = (packages.check(root), packages.emit(root, DIALECT, "--all"))
    assert [result[0] for result in compiled] == [0, 0]

    # Run the published packer against a tree whose pins were made independently.
    guide = Path(__file__).resolve().parents[1] / "docs/project-package.md"
    block = re.search(
        r"^```python\n(# package_pack\.py\b.+?)\n```$",
        guide.read_text("utf-8"),
        re.MULTILINE | re.DOTALL,
    )
    assert block is not None
    script = tmp_path / "package_pack.py"
    script.write_text(block[1], "utf-8")
    for package, pin in pins.items():
        data = subprocess.check_output(
            [sys.executable, "-I", str(script), str(root / package)], cwd=tmp_path
        )
        assert hashlib.sha256(data).hexdigest() == pin
        (streams / pin).write_bytes(data)

    answers = {
        f"/streams/{pin}": (200, (streams / pin).read_bytes()) for pin in pins.values()
    }
    with _https(tmp_path, answers) as base:
        location = f"{base}/streams"
        for origin, options in (
            (str(streams), ()),
            (location, ("--ca-file", str(TLS / "ca.crt"))),
        ):
            shutil.rmtree(root / "deps")
            assert _fetch(root, origin, *options) == (
                0,
                f"placed example/geo@1.0.0 at {GEO} from {origin}\n"
                f"placed example/model@1.0.0 at deps/model from {origin}\n",
                "",
            )
            assert _listing(root) == vendored
            assert (
                packages.check(root),
                packages.emit(root, DIALECT, "--all"),
            ) == compiled

        # A trusted HTTPS server still cannot change a child pinned by its parent.
        shutil.rmtree(root / "deps")
        absent = _listing(root)
        _tamper(streams, pins[GEO])
        answers[f"/streams/{pins[GEO]}"] = (200, (streams / pins[GEO]).read_bytes())
        assert _fetch(root, location, "--ca-file", TLS / "ca.crt") == (
            2,
            "",
            f"pietto fetch: error: fetch_content: The stream of example/geo@1.0.0 at "
            f"{location} does not match its pin.\n",
        )
        assert _listing(root) == absent


@LINUX
@pytest.mark.parametrize("case", ["other_ca", "404", "302", "source"])
def test_https_locations_in_order_and_their_refusals(
    tmp_path: Path, case: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    root, streams, pins = _project(tmp_path)
    vendored = _listing(root)
    if case == "source":
        # The model's entry names a source: with --sources, the CLI location
        # that holds the stream wins and the source is never resolved.
        manifest = root / "pietto-package.toml"
        entry = f'path = "{packages.MODEL}"\n'
        manifest.write_bytes(
            manifest.read_bytes().replace(
                entry.encode(),
                f'{entry}source = "https://pkgs.example/streams"\n'.encode(),
            )
        )
        config = root / "pietto.toml"
        config.write_bytes(
            re.sub(rb'sha256 = "[0-9a-f]{64}"\n', b"", config.read_bytes())
        )
        vendored = _listing(root)
    shutil.rmtree(root / "deps")
    before = _listing(root)
    answers = {"/streams/" + pins[packages.MODEL]: (302, b"")} if case == "302" else {}
    with _https(tmp_path, answers) as base:
        location = f"{base}/streams"
        ca = TLS / ("other_ca.crt" if case == "other_ca" else "ca.crt")
        # Ambient roots may neither override nor add to the explicit trust store.
        ambient = TLS / ("ca.crt" if case == "other_ca" else "other_ca.crt")
        monkeypatch.setenv("SSL_CERT_FILE", str(ambient))
        extra = ("--sources",) if case == "source" else ()
        got = _fetch(root, location, streams, "--ca-file", ca, *extra)
    error = "pietto fetch: error: fetch_transport: "
    if case == "other_ca":
        assert got == (
            2,
            "",
            f"{error}TLS with 127.0.0.1 failed for example/model@1.0.0: certificate.\n",
        )
    elif case == "302":
        assert got == (
            2,
            "",
            f"{error}{location} answered HTTP status 302 for example/model@1.0.0.\n",
        )
    else:
        assert got == (
            0,
            f"placed example/geo@1.0.0 at {GEO} from {streams}\n"
            f"placed example/model@1.0.0 at deps/model from {streams}\n",
            "",
        )
        assert _listing(root) == vendored
        return
    assert _listing(root) == before
