"""Byte parity of the running install with the reference release's stored outcomes.

The pack in ``tests/conformance/`` holds the reference release's database-free corpus
(the CLI's commands, ``pietto.compiler``, ``pietto lsp`` and the in-process execution
sessions of ``pietto.execution`` and ``pietto.interop``) with each cell's stored outcome.
The exec cells need the execute-duckdb extra, which no test environment installs, so
here they serve the self-checks only. On the reference release's interpreter and
platform, CPython 3.13.13 on Linux x86-64 as in Gate 2, each other cell of the fixed CI
subset runs once and is compared with the stored outcome (``anchor~current``), the
one comparison since the Python implementation left (R-L5-6); elsewhere that test
skips, since some stored bytes are the interpreter's (``argparse``'s messages among
them). A difference passes only under a valid row of ``tests/conformance/register.toml``.
``tests/_pietto_harness_conformance_ab.py`` runs the same comparison outside pytest,
after checking the install's code identity and RECORD, on the CI subset in ``ci.yml``'s
wheel job or on a shard by hand, the exec cells with ``--exec``; Gate 2's full corpus
uses the sandbox's corpus tool.
"""

from __future__ import annotations

import concurrent.futures
import subprocess
import sys

import pytest

import _pietto_harness_conformance_ab as ab
import _pietto_harness_conformance_compare as compare
import _pietto_harness_conformance_corpus as corpus
import _pietto_harness_conformance_run as run

pytestmark = pytest.mark.ci_workload("shared-acquisition", family="conformance")

NOTHING = lambda digest: None  # noqa: E731
SEEDS = ("0", "1", "7", "4294967295")


@pytest.fixture(scope="module")
def members() -> dict[str, bytes]:
    return corpus.pack_members()


@pytest.fixture(scope="module")
def all_ids(members) -> list[str]:
    return corpus.pack_ids(members)


@pytest.fixture(scope="module")
def register() -> dict:
    return compare.load_register(corpus.REGISTER)


@pytest.fixture(scope="module")
def cells(members, all_ids, register, tmp_path_factory) -> corpus.Corpus:
    # The exec CI subset and the registered exec cells only for the self-checks.
    keep = {
        *corpus.ci_subset(all_ids),
        *corpus.ci_subset(all_ids, exec_cells=True),
        *(c for row in register["row"] for c in row["cells"] if corpus.is_exec(c)),
    }
    materialized = corpus.materialize(
        tmp_path_factory.mktemp("conformance"), keep.__contains__, members
    )
    materialized.verify_inputs(materialized.ids)
    return materialized


def test_the_ci_subset_is_equal_outside_the_register(
    cells, all_ids, register, tmp_path
) -> None:
    python = sys.executable
    ids = [i for i in cells.ids if not corpus.is_exec(i)]
    try:
        verdict = run.compare_cells(cells, ids, all_ids, register, python, tmp_path)
    except run.Incomparable as error:
        pytest.skip(str(error))
    assert verdict["counts"]["cells"] == len(ids)
    assert not verdict["failures"], "\n".join(verdict["failures"][:20])


def test_a_project_cell_s_outcome_does_not_depend_on_the_hash_seed(
    cells, tmp_path
) -> None:
    """The process differential families' property that ships, kept for the install:
    each of their four hash seeds gives the same outcome, every run in a fresh
    directory of its own (so wherever the input lies). Every third project explain
    and emit cell of the CI subset, on any interpreter and platform."""
    picked = [
        i for i in cells.ids if i.startswith(("project.explain::", "project.emit."))
    ][::3]
    assert len(picked) >= 20
    runs = [(seed, ident) for seed in SEEDS for ident in picked]

    def one(n: int) -> tuple[tuple[str, str], dict]:
        seed, ident = runs[n]
        return runs[n], run.run_cell(
            cells, sys.executable, ident, tmp_path / str(n), seed
        )[0]

    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        records = dict(pool.map(one, range(len(runs))))
    assert [
        (seed, ident)
        for seed, ident in runs
        if records[seed, ident] != records[SEEDS[0], ident]
    ] == []


def test_the_linux_only_cells_run_only_on_linux(members, all_ids, tmp_path) -> None:
    linux = [i for i in all_ids if corpus.split_cell(i)[3] == corpus.LINUX_ENV]
    subsets = {*corpus.ci_subset(all_ids), *corpus.ci_subset(all_ids, exec_cells=True)}
    assert linux and not subsets & set(linux)
    cells = corpus.materialize(tmp_path / "pack", set(linux).__contains__, members)
    if sys.platform != "linux":
        assert (cells.ids, cells.skipped) == ([], linux)
        assert not (tmp_path / "pack" / "corpus" / "inputs").exists()
        pytest.skip(corpus.LINUX_ONLY)
    assert (cells.ids, cells.skipped) == (linux, [])
    # Names that are not UTF-8, and links, against their digests.
    cells.verify_inputs(cells.ids)
    # A run that rewrites a file whose name is not UTF-8 records it as the release did.
    ident = next(i for i in linux if "::carry-d-fmt-write-fe::" in i)
    record, _ = run.run_cell(cells, sys.executable, ident, tmp_path / "w")
    assert (
        [*record["files"]]
        == [*cells.index[ident]["files"]]
        == [f"{corpus.split_cell(ident)[2]}/c\udcfe.pietto"]
    )
    assert record["outcome"] == cells.index[ident]["outcome"]


def test_the_register_is_well_formed_and_pinned(register, all_ids) -> None:
    assert compare.stale(register, all_ids) == []


def test_a_row_without_cells_names_its_reproducer(tmp_path, monkeypatch) -> None:
    path = tmp_path / "register.toml"
    row = (
        'schema = "conformance-register-1"\nstage = "port"\n\n[[row]]\nid = "RG-X"\n'
        'category = "R-REPAIR"\nbetween = "anchor~current"\ncells = []\n'
        'match = { count = 0 }\nreason = "r"\napproved = { by = "lead", record = "r" }\n'
        'release = "next"\n'
    )
    path.write_text(row, encoding="utf-8")
    with pytest.raises(compare.RegisterError, match="cells is empty"):
        compare.load_register(path)
    this = "tests/test_harness_conformance.py::"
    for missing in ("tests/test_x.py::test_x", this + "test_x", "/tmp/x.py"):
        path.write_text(row + f'reproducer = "{missing}"\n', encoding="utf-8")
        with pytest.raises(compare.RegisterError, match="not in the tree"):
            compare.load_register(path)
    node = this + "test_a_row_without_cells_names_its_reproducer"
    path.write_text(row + f'reproducer = "{node}"\n', encoding="utf-8")
    assert [r["id"] for r in compare.load_register(path)["row"]] == ["RG-X"]
    assert compare._in_tree("scripts/privacy_scan.py")
    rust = "rust/crates/pietto-drivers/tests/duckdb_pending.rs::"
    assert compare._in_tree(
        rust + "an_error_in_a_later_chunk_is_the_first_read_s_oserror"
    )
    for wrong in (rust + "no_such_test", rust + "x[1]", "rust/crates/x/build.rs::main"):
        assert not compare._in_tree(wrong), wrong
    for outside in (
        "scripts/../tests/test_harness_conformance.py",
        "tests/../" + node,
        compare.ROOT.as_posix() + "/" + node,
        compare.ROOT.as_posix() + "/scripts/privacy_scan.py",
    ):
        assert not compare._in_tree(outside), outside
    # A link in the tree that leads out of it is outside too.
    tree = tmp_path / "tree"
    (tree / "scripts").mkdir(parents=True)
    (tree / "scripts" / "in.py").write_text("", encoding="utf-8")
    (tree / "scripts" / "out.py").symlink_to(path)
    monkeypatch.setattr(compare, "ROOT", tree.resolve())
    assert compare._in_tree("scripts/in.py")
    assert not compare._in_tree("scripts/out.py")


def test_the_comparator_sees_each_damage_kind(cells) -> None:
    record = cells.index[cells.ids[0]]
    assert compare.selftest(record) == {kind: True for kind in compare.selftest(record)}


def test_the_identity_mask_hides_only_well_formed_identities(cells, tmp_path) -> None:
    ident = next(i for i in cells.ids if i in cells.masks)
    current, blobs = run.run_cell(cells, sys.executable, ident, tmp_path / "w")
    stdout = blobs[current["stdout"]["sha256"]]
    masked, values = compare.identity_mask(stdout) or (b"", {})
    assert set(values) == set(compare.IDENTITY_FRAMES)
    assert compare.masked_digest(stdout) == cells.masks[ident]["masked_sha256"]
    # A payload byte changed: the pin no longer pins the payload, so nothing is masked.
    payload = stdout.index(b"bundle.payload ")
    damaged = (
        stdout[: payload + 40]
        + bytes([stdout[payload + 40] ^ 1])
        + stdout[payload + 41 :]
    )
    assert compare.identity_mask(damaged) is None
    assert masked.count(b"#") > 0


def _one_finding(cells, register, all_ids, ident: str) -> dict:
    record = cells.index[ident]
    damaged = {**record, "stdout": {**record["stdout"], "sha256": "0" * 64}}
    findings = {ident: compare.diff(record, damaged, NOTHING, NOTHING)}
    return compare.judge(register, "anchor~current", all_ids, findings)


@pytest.mark.parametrize("route", ["file.check", "exec.session"])
def test_an_injected_difference_fails(cells, register, all_ids, route) -> None:
    ident = next(i for i in cells.ids if i.startswith(f"{route}::"))
    verdict = _one_finding(cells, register, all_ids, ident)
    assert verdict["counts"]["unregistered"] == 1
    assert len(verdict["failures"]) == 1
    assert verdict["failures"][0].startswith(f"unregistered {ident}: stdout")


def test_an_unregistered_difference_fails(cells, register, all_ids) -> None:
    ident = next(
        i
        for i in cells.ids
        if i.startswith("project.emit.bundle::") and i in cells.masks
    )
    # The masked row covers this cell's identity only, not a stdout that differs otherwise.
    verdict = _one_finding(cells, register, all_ids, ident)
    assert verdict["counts"]["unregistered"] == 1
    assert any(f.startswith(f"unregistered {ident}") for f in verdict["failures"])
    assert any(f.startswith("RG-0001: unused") for f in verdict["failures"])


def test_a_known_difference_row_holds_its_cell_against_the_reference(
    cells, register, all_ids
) -> None:
    (row,) = [r for r in register["row"] if r["id"] == "RD-R-W9-51"]
    (ident,) = row["cells"]
    verdict = _one_finding(cells, register, all_ids, ident)
    assert verdict["counts"]["registered"] == 1
    assert verdict["failures"] == []
    # A cell that no longer differs leaves its row unused.
    equal = compare.judge(register, "anchor~current", all_ids, {ident: []})
    assert [f.split(",")[0] for f in equal["failures"]] == [f"{row['id']}: unused"]


def test_another_platform_is_compared_with_the_anchor_run_s_records(
    cells, register, all_ids, tmp_path
) -> None:
    """macOS, aarch64 and Windows (``linux~platform``, lead 2026-12-07T06:13Z): each cell
    against the same run's record from the anchor's platform (``--outcomes``, then
    ``--against``), on any interpreter and platform; each build's identity frames are its
    own, so they are masked without a row, and any other difference fails."""
    bundle = next(
        i
        for i in cells.ids
        if i.startswith("project.emit.bundle::") and i in cells.masks
    )
    ids = [i for i in cells.ids if i.startswith("file.check::")][:4] + [bundle]
    against: dict = {"cells": {}, "masks": {}}
    for n, ident in enumerate(ids):
        record, blobs = run.run_cell(cells, sys.executable, ident, tmp_path / str(n))
        against["cells"][ident] = record
        against["masks"][ident] = compare.masked_digest(
            blobs.get(record["stdout"]["sha256"])
        )
    python = sys.executable
    same = run.compare_cells(
        cells, ids, all_ids, register, python, tmp_path / "same", against=against
    )
    assert same["failures"] == [] and same["outcomes"] == against
    first, second = ids[0], bundle
    against["cells"][first] = {**against["cells"][first], "exit": 99}
    # The bundle's stdout differs only where its identity mask hides it.
    stdout = against["cells"][second]["stdout"]
    against["cells"][second] = {
        **against["cells"][second],
        "stdout": {**stdout, "sha256": "0" * 64},
    }
    damaged = run.compare_cells(
        cells, ids, all_ids, register, python, tmp_path / "damaged", against=against
    )
    assert len(damaged["failures"]) == 1
    assert damaged["failures"][0].startswith(f"unregistered {first}: exit")
    with pytest.raises(corpus.CorpusError, match="not in the anchor run's outcomes"):
        run.compare_cells(
            cells,
            ids,
            all_ids,
            register,
            python,
            tmp_path / "x",
            against={"cells": {}, "masks": {}},
        )


@pytest.mark.parametrize("ident", ["RG-0001", "RD-R-W9-51"])
def test_a_stale_register_row_fails(register, all_ids, ident) -> None:
    (row,) = [r for r in register["row"] if r["id"] == ident]
    rest = [r for r in register["row"] if r is not row]
    moved = {
        **register,
        "row": [
            {**row, "match": {**row["match"], "count": row["match"]["count"] + 1}},
            *rest,
        ],
    }
    assert [f.split(":")[0] for f in compare.stale(moved, all_ids)] == [row["id"]]
    narrowed = {**register, "row": [{**row, "cells": row["cells"][1:]}, *rest]}
    assert [f.split(":")[0] for f in compare.stale(narrowed, all_ids)] == [row["id"]]


def _frames(*bodies: bytes) -> bytes:
    return b"".join(b"Content-Length: %d\r\n\r\n%b" % (len(b), b) for b in bodies)


def test_the_producer_version_is_masked_only_where_the_build_prints_it(
    members, all_ids, tmp_path
) -> None:
    info = b'{"result":{"serverInfo":{"name":"pietto","version":"%b"}}}'
    other = b'{"result":"frozen from 0.2.3"}'
    anchor = _frames(info % b"0.2.3", other)
    dev = _frames(info % b"0.3.0.dev1", other)
    assert compare.version_mask(dev, "0.2.3") == anchor
    assert compare.version_mask(b"pietto 0.3.0\n", "0.2.3") == b"pietto 0.2.3\n"
    for printed in (_frames(other), b"pietto 0.3.0 x\n", b"pietto 0.3.0\n\n"):
        assert compare.version_mask(printed, "0.2.3") is None
    # The --version cell printed by another version: masked, and passing only under a MASKED
    # row that names producer.version.
    ident = "api.cli::version::cli/none::E0"
    reference = corpus.materialize(tmp_path, {ident}.__contains__, members).index[ident]
    assert reference["stdout"]["sha256"] == corpus.sha(b"pietto 0.2.3\n")
    for stdout, masked in (
        (b"pietto 0.3.0\n", [True]),
        (b"pietto 0.2.3\n", []),
        (b"pietto 0.3.0 x\n", [False]),
        (b"Pietto 0.3.0\n", [False]),
    ):
        current = {
            **reference,
            "stdout": {"bytes": len(stdout), "sha256": corpus.sha(stdout)},
        }
        found = compare.diff(
            reference, current, NOTHING, {corpus.sha(stdout): stdout}.get, None, "0.2.3"
        )
        assert [f["class"] == "masked" for f in found] == masked, stdout
    stdout = b"pietto 0.3.0\n"
    current = {**reference, "stdout": {"bytes": 13, "sha256": corpus.sha(stdout)}}
    found = compare.diff(
        reference, current, NOTHING, {corpus.sha(stdout): stdout}.get, None, "0.2.3"
    )
    assert found[0]["fields"] == [compare.VERSION]
    row = {
        "id": "RG-VERSION",
        "category": "MASKED",
        "between": "anchor~current",
        "cells": [ident],
        "match": {"count": 1, "ids_sha256": corpus.ids_digest([ident])},
        "masked": [compare.VERSION],
    }
    identity = {**row, "id": "RG-IDENTITY", "masked": ["bundle.producer"]}
    for rows, outcome in (([row], "registered"), ([identity], "unregistered")):
        verdict = compare.judge(
            {"row": rows}, "anchor~current", all_ids, {ident: found}
        )
        assert verdict["counts"][outcome] == 1, verdict["failures"]


def test_the_install_check_wants_the_build_s_identity_and_only_the_glue(
    monkeypatch,
) -> None:
    glue = sorted(
        p.relative_to(ab.ROOT / "src").as_posix()
        for p in (ab.ROOT / "src" / "pietto").rglob("*.py")
    )

    def reply(stdout: str = "", returncode: int = 0, stderr: str = ""):
        done = ab.subprocess.CompletedProcess([], returncode, stdout, stderr)
        monkeypatch.setattr(ab.subprocess, "run", lambda *a, **k: done)
        return ab.install_failures(sys.executable)

    assert reply(ab.json.dumps([True, glue])) == []
    failures = reply(ab.json.dumps([False, [*glue, "pietto/_project/x.py"]]))
    assert failures[0] == "install: code_identity() is not the marker's"
    assert "extra ['pietto/_project/x.py'], missing []" in failures[1]
    missing = "ModuleNotFoundError: No module named 'pietto._native'"
    assert reply(returncode=1, stderr=f"Traceback\n{missing}\n") == [
        f"install: {missing}"
    ]


def test_a_child_on_the_checkout_runs_the_install_or_fails() -> None:
    """R-L5-10: a test child runs the installed package, never other code.

    A child that puts the checkout's ``src`` first on its path gets either the
    install itself (an editable one) or an import failure: the checkout's glue
    needs the extension, which only the install has.
    """
    import pietto

    child = (
        "import sys; sys.path.insert(0, sys.argv[1])\n"
        "try:\n"
        "    import pietto.cli\n"
        "except ImportError:\n"
        "    print('fails')\n"
        "else:\n"
        "    print(pietto.__file__)\n"
    )
    done = subprocess.run(
        [sys.executable, "-I", "-c", child, str(ab.ROOT / "src")],
        capture_output=True,
        text=True,
        check=True,
    )
    assert done.stdout.strip() in ("fails", pietto.__file__)
