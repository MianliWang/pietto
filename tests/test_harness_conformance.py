"""Byte parity of the running install: with the reference release (pure) and between its paths (native).

The pack in ``tests/conformance/`` holds the reference release's database-free corpus
(the CLI's commands, ``pietto.compiler`` and ``pietto lsp``) with each cell's stored
outcome. On a pure install on the reference release's interpreter and platform,
CPython 3.13.13 on Linux x86-64 as in Gate 2, each cell of the fixed CI subset runs
once and is compared with the stored outcome (``anchor~current``); elsewhere, as in
CI's pure contexts, that test skips, since some stored bytes are the interpreter's
(``argparse``'s messages among them). On a native install each runs twice in
that one install, as it is and with every key on the Python path, and the two runs are
compared byte for byte (``current~native``) while ``pietto._dispatch._TRACE`` proves
which cells ran native. A difference passes only under a valid row of
``tests/conformance/register.toml``. ``tests/_pietto_harness_conformance_ab.py`` runs
the same comparison outside pytest, on the CI subset in each of ``ci.yml``'s native
wheel jobs or on a shard by hand; Gate 2's full corpus uses the sandbox's corpus tool.
"""

from __future__ import annotations

import sys

import pytest

import _pietto_harness_conformance_compare as compare
import _pietto_harness_conformance_corpus as corpus
import _pietto_harness_conformance_run as run

pytestmark = pytest.mark.ci_workload("shared-acquisition", family="conformance")

NOTHING = lambda digest: None  # noqa: E731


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
def cells(members, all_ids, tmp_path_factory) -> corpus.Corpus:
    keep = set(corpus.ci_subset(all_ids))
    materialized = corpus.materialize(
        tmp_path_factory.mktemp("conformance"), keep.__contains__, members
    )
    materialized.verify_inputs(materialized.ids)
    return materialized


def test_the_ci_subset_is_equal_outside_the_register(
    cells, all_ids, register, tmp_path
) -> None:
    python = sys.executable
    try:
        verdict = run.compare_cells(
            cells, cells.ids, all_ids, register, python, tmp_path
        )
    except run.Incomparable as error:
        pytest.skip(str(error))
    assert verdict["counts"]["cells"] == len(cells.ids)
    assert not verdict["failures"], "\n".join(verdict["failures"][:20])
    if verdict["routes"]:  # a build that routes keys answers some subset cell natively
        assert verdict["g4"]["claimed equal"] + verdict["g4"]["claimed registered"] > 0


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
    current, blobs = run.run_cell(
        cells, sys.executable, "python", ident, tmp_path / "w"
    )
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


def _one_finding(
    cells, register, all_ids, ident: str, between: str, claims=None
) -> dict:
    record = cells.index[ident]
    damaged = {**record, "stdout": {**record["stdout"], "sha256": "0" * 64}}
    findings = {ident: compare.diff(record, damaged, NOTHING, NOTHING)}
    return compare.judge(register, between, all_ids, findings, claims)


def test_an_injected_native_difference_fails(cells, register, all_ids) -> None:
    ident = next(i for i in cells.ids if i.startswith("file.check::"))
    verdict = _one_finding(
        cells, register, all_ids, ident, "current~native", {ident: (True, None)}
    )
    assert verdict["g4"]["claimed unregistered"] == 1
    assert len(verdict["failures"]) == 1
    assert verdict["failures"][0].startswith(f"unregistered {ident}: stdout")


def test_an_unregistered_difference_fails(cells, register, all_ids) -> None:
    ident = next(
        i
        for i in cells.ids
        if i.startswith("project.emit.bundle::") and i in cells.masks
    )
    # The masked row covers this cell's identity only, not a stdout that differs otherwise.
    verdict = _one_finding(cells, register, all_ids, ident, "anchor~current")
    assert verdict["counts"]["unregistered"] == 1
    assert any(f.startswith(f"unregistered {ident}") for f in verdict["failures"])
    assert any(f.startswith("RG-0001: unused") for f in verdict["failures"])


def test_a_stale_register_row_fails(register, all_ids) -> None:
    (row,) = [r for r in register["row"] if r["id"] == "RG-0001"]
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


def test_an_unclaimed_key_that_runs_native_fails(cells, register, all_ids) -> None:
    routes = frozenset({"file.check"})
    claim = compare.witness(
        routes, [("project.emit.sqlite", "native")], [("project.emit.sqlite", "python")]
    )
    assert claim[0] is None
    assert (
        compare.witness(routes, [("file.check", "python")], [("file.check", "python")])[
            0
        ]
        is None
    )
    assert (
        compare.witness(routes, [("file.check", "native")], [("file.check", "native")])[
            0
        ]
        is None
    )
    assert compare.witness(
        routes, [("file.check", "native")], [("file.check", "python")]
    ) == (True, None)
    ident = cells.ids[0]
    verdict = compare.judge(
        register, "current~native", all_ids, {ident: []}, {ident: claim}
    )
    assert verdict["g4"]["unclaimed native"] == 1
    assert verdict["failures"] == [f"witness {ident}: {claim[1]}"]
