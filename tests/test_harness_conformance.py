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
import gzip
import json
import re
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


def _masked_ident(register) -> str:
    """A cell that differs from the reference in its masked identity only."""
    (row,) = [r for r in register["row"] if r["id"] == "RG-0001"]
    return row["cells"][0]


def _equal_ident(all_ids, register) -> str:
    """A PostgreSQL cell in the text form that no row of the register names."""
    ids = [i for i in all_ids if i.startswith("project.emit.postgres::text::")]
    named = compare.holders(register["row"], ids)
    return next(i for i in ids if i not in named)


@pytest.fixture(scope="module")
def cells(members, all_ids, register, tmp_path_factory) -> corpus.Corpus:
    # The masked cell, an equal one, the exec CI subset and the registered exec cells only for the self-checks.
    keep = {
        _masked_ident(register),
        _equal_ident(all_ids, register),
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
    # Each row with cells has its entry, and no entry outlives its row.
    assert set(compare.SHOWS) == {r["id"] for r in register["row"] if r["cells"]}
    outcomes = compare.sum_outcomes()
    assert outcomes.keys() == compare.SUM_ROWS
    for row in register["row"]:
        if row["id"] in outcomes:
            assert outcomes[row["id"]].keys() == set(row["cells"])
    assert set(compare.EVERY) <= set(compare.SHOWS)
    # Whatever a row names, a crash, also of an editor session that showed it before, a refusal
    # that no row knows, by its code beside a warning or by its detail word, and an empty output
    # are not it.
    refusal = "one.pietto:4:5 PIE-S9999 error: A refusal of a later landing\n"
    for damage in (
        "exit 1\n\nTraceback (most recent call last):\n"
        '  File "/venv/bin/pietto", line 8, in <module>\n    sys.exit(main())\n'
        "pyo3_runtime.PanicException: index out of bounds: the len is 0\n",
        "exit 101\n\nthread 'main' panicked at crates/pietto-cli/src/main.rs:1:1:\n",
        *(
            f"exit 1\n\none.pietto:3:5 {code} warning: A row names it, "
            f"except on SQLite, for a fractional result\n{refusal}"
            for code in (
                "PIE-S2106",
                "PIE-S2107",
                "PIE-S2114",
                "PIE-S2115",
                "PIE-S2303",
                "PIE-S2383",
                "PIE-S2385",
                "PIE-S2388",
            )
        ),
        'exit 101\n{"result":{"contents":{"value":"field id: Int\nreads: users.id\n'
        'premises: Q5 (proved)"}}}{"label":"months_between","kind":3}\n',
        *(
            f"exit 3\nblocker PIE-S9999 UNSUPPORTED_RULE: {word}\n"
            for word in (
                "brand_new_not_admitted",
                "source_brand_new_mismatch",
                "bundle_brand_new_mismatch",
            )
        ),
        "exit 3\ncall.0.error.type 15\nRequestRejected\ncall.0.error.text 63\n"
        "PIE-R9999 VALUE_REFUSED: no reason (detail=brand_new_mismatch)\n",
        f"exit 1\n\n{refusal}",
        "exit 1\n\n",
        "exit 2\n\n",
    ):
        assert [r for r, p in compare.SHOWS.items() if re.search(p, damage, re.S)] == []
    # Only a formatted project, and a package without relations in text, pass and print nothing.
    assert [
        row for row, p in compare.SHOWS.items() if re.search(p, "exit 0\n\n", re.S)
    ] == ["RG-PC2-1", "RG-PC2-3"]


ONE, TWO = (f"file.check::text::{name}.pietto::E0" for name in ("one", "two"))
SAID = {
    ONE: b"one.pietto:4:5 PIE-S2389 error: Rows that tie\n",
    TWO: b'{"sql": "SELECT\\n    \\"id\\" + 0e0"}\n',
}


def test_overlapping_selectors_hold_each_occurrence_once_per_row() -> None:
    rows = [
        {"id": "first", "cells": [ONE, "*::*::[ot]??.pietto::E0", ONE]},
        {"id": "second", "cells": ["file.*::te?t::two*::*"]},
    ]
    ids = [TWO, ONE, TWO, TWO.upper(), ONE + "-linux"]
    assert compare.matched(rows[0], ids) == [TWO, ONE, TWO]
    held = compare.holders(rows, ids)
    assert list(held.items()) == [
        (TWO, ["first", "first", "second", "second"]),
        (ONE, ["first"]),
    ]
    held[TWO].clear()
    assert compare.holders(rows, ids)[TWO] == ["first", "first", "second", "second"]
    ids[0], ids[1] = ids[1], ids[0]
    assert list(compare.holders(rows, ids)) == [ONE, TWO]
    rows.reverse()
    assert list(compare.holders(rows, ids).items()) == [
        (TWO, ["second", "second", "first", "first"]),
        (ONE, ["first"]),
    ]
    with pytest.raises(corpus.CorpusError, match="four"):
        compare.holders([{"id": "bad", "cells": ["*::text::one*"]}], ids)
    with pytest.raises(corpus.CorpusError, match="cell id"):
        compare.holders(rows, [ONE + "::extra"])


def test_register_reuses_only_matching_cells_and_rechecks_pins(monkeypatch) -> None:
    paths = [f"tree/{i:03}/" for i in range(32)]
    ids = [f"file.check::text::{path}x::E0" for path in paths]
    row = {
        "id": "covered",
        "cells": [f"*::*::{path}*::E0" for path in paths],
        "match": {"count": len(ids), "ids_sha256": corpus.ids_digest(ids)},
    }
    quarantine = {
        "id": "held",
        "cells": [ids[0]],
        "match": {"count": 1, "ids_sha256": corpus.ids_digest(ids[:1])},
    }
    register = {"row": [row], "quarantine": [quarantine]}
    calls = 0

    def counted(selector: str, ident: str) -> bool:
        nonlocal calls
        calls += 1
        return corpus.selector_matches(selector, ident)

    monkeypatch.setattr(compare, "selector_matches", counted)
    assert not compare.stale(register, ids)
    first = calls
    assert 0 < first <= len(ids)  # Only candidates under each glob's own input prefix.
    assert not compare.stale(register, ids.copy())
    row["match"]["count"] -= 1
    quarantine["match"]["ids_sha256"] = corpus.ids_digest(ids[1:2])
    failures = [f.split(":")[0] for f in compare.stale(register, ids)]
    assert failures == ["covered", "held"]
    assert calls == first
    row["match"]["count"] += 1
    quarantine["cells"][0] = ids[1]
    assert not compare.stale(register, ids)
    verdict = compare.judge(
        {"quarantine": [quarantine]},
        "anchor~current",
        ids,
        {i: [{"class": "differ", "summary": "changed"}] for i in ids[:2]},
    )
    assert verdict["failures"] == [f"unregistered {ids[0]}: changed"]
    ids[0] = ids[1]
    assert [f.split(":")[0] for f in compare.stale(register, ids)] == failures


def _row_failures(
    rows: dict[str, list[str]], findings=None, status: int | None = None, err=b""
) -> list[str]:
    """The judge's failures for a register of ``rows`` over ONE and TWO, which print SAID and
    ``err`` and exit 1 and 0, or both ``status``."""
    register = {
        "row": [
            {
                "id": name,
                "category": "KNOWN_DIFFERENCE",
                "between": "anchor~current",
                "cells": cells,
                "match": {"count": len(cells), "ids_sha256": corpus.ids_digest(cells)},
            }
            for name, cells in rows.items()
        ]
    }
    held = compare.holders(register["row"], [ONE, TWO])
    records = {}
    for ident, stdout in SAID.items():
        record = {
            "exit": int(ident == ONE) if status is None else status,
            "stdout": {"sha256": "out"},
            "stderr": {"sha256": "err"},
            "files": {},
        }
        blobs = {"out": stdout, "err": err}
        records[ident] = record | compare.evidence(held[ident], record, blobs)
    differ = [{"part": "stdout", "class": "differ", "summary": "stdout"}]
    findings = {ONE: differ, TWO: differ} | (findings or {})
    return compare.judge(register, "anchor~current", [ONE, TWO], findings, records)[
        "failures"
    ]


@pytest.mark.parametrize(
    ("row", "ident", "status", "output"),
    [
        (
            "RG-F14-1",
            "file.explain::text::docs/9340c3b17cf6d70d.pietto::E0",
            0,
            b"orders_count: Int non_null\nspent_cents: Int nullable\n",
        ),
        (
            "RG-F14-2",
            "file.emit-sql.postgres::text::generated/broad-13/postgres.pietto::E0",
            0,
            b"SELECT COALESCE(SUM(f2), 5) AS a1\n",
        ),
        (
            "RG-F14-3",
            "exec.session::local::exec/duckdb_arrow/grouped-empty-p0::E0",
            3,
            compare.frame("call.0.handle", b"<Handle>")
            + compare.frame("call.0.schema", b"schema")
            + compare.frame("call.0.error", b"failed to fetch batch after schema"),
        ),
    ],
)
def test_sum_differences_require_the_result_for_that_cell(row, ident, status, output):
    record = {
        "id": ident,
        "exit": status,
        "stdout": {"sha256": compare.sha(output)},
        "stderr": {"sha256": compare.sha(b"")},
        "files": {},
        "outcome": compare.outcome(status, output, b"", {}),
    }
    blobs = {compare.sha(s): s for s in (output, b"")}
    assert row in compare.evidence([row], record, blobs)["misfits"]


def test_syntax_evidence_requires_the_complete_message_delimiter() -> None:
    row = "RG-SYNTAX-1"
    record = {
        "exit": 1,
        "stdout": {"sha256": "out"},
        "stderr": {"sha256": "err"},
        "files": {},
    }

    def fits(out=b"", err=b"") -> bool:
        result = compare.evidence([row], record, {"out": out, "err": err})
        return row not in result["misfits"]

    message = b"Unexpected 'as'; expected ':'."
    text = b"one.pietto:1:9 PIE-P1000 error: " + message
    document = b'{"code": "PIE-P1000", "severity": "error", "message": "' + message
    for ending in (b"\r\n", b"\n"):
        assert fits(err=text + ending)
        assert fits(out=document + b'"}' + ending)
        assert not fits(out=document + ending)
    for suffix in (b"", b"\r", b"\r\r\n", b"\rmore\n", b'"\n', b" More.\n"):
        assert not fits(err=text + suffix)


def test_each_cell_of_a_row_shows_what_the_row_names(monkeypatch) -> None:
    shows = {"RG-TIE": r"PIE-S2389", "RG-ZERO": r'\n    "id" \+ 0e0'}
    monkeypatch.setattr(compare, "SHOWS", shows)
    monkeypatch.setattr(compare, "EVERY", ("RG-TIE",))
    fitting = {"RG-TIE": [ONE], "RG-ZERO": [TWO]}
    assert _row_failures(fitting) == []
    # Each cell moved to the other row.
    zero, tie = 'exit 0, {"sql": "SELECT', "exit 1, PIE-S2389"
    lost, lacks = (
        "does not show what the row names",
        "shows what the row names, and the row does not hold it",
    )
    assert _row_failures({"RG-TIE": [TWO], "RG-ZERO": [ONE]}) == [
        f"RG-TIE: {ONE} {lacks}: {tie}",
        f"RG-TIE: {TWO} {lost}: {zero}",
        f"RG-ZERO: {ONE} {lost}: {tie}",
    ]
    # A tie is in its row whatever other row names something that the cell shows too.
    monkeypatch.setitem(shows, "RG-OTHER", r"\Aexit 1\n")
    assert _row_failures({"RG-OTHER": [ONE], "RG-TIE": [], "RG-ZERO": [TWO]}) == [
        f"RG-TIE: {ONE} {lacks}: {tie}"
    ]
    # A matching row cannot excuse an extra, mismatched row for the same cell.
    both = {"RG-TIE": [ONE], "RG-ZERO": [ONE, TWO]}
    assert _row_failures({"RG-TIE": [ONE, TWO], "RG-ZERO": [TWO]}) == [
        f"RG-TIE: {TWO} {lost}: {zero}"
    ]
    assert _row_failures(both) == [f"RG-ZERO: {ONE} {lost}: {tie}"]
    # A crash after a whole output, even for matching rows: a panic, `pietto lsp`'s, which
    # goes on and exits 0, an exception out of a public call, and a signal.
    traceback = "Traceback (most recent call last)"
    panic = f"{traceback}:\npyo3_runtime.PanicException: explicit panic\n".encode()
    fault = "pietto lsp: internal error"
    for crash, status, err in (
        (traceback, None, panic),
        (fault, None, f"{fault}; continuing\n".encode()),
        ("AttributeError", 3, b"call.0.error.type 14\nAttributeError\n"),
        ("ZeroDivisionError", 3, b"call.0.error.type 17\nZeroDivisionError\n"),
        ("exit -11", -11, b""),
    ):
        assert _row_failures(fitting, None, status, err) == [
            f"crash {ident}: {crash}" for ident in (ONE, TWO)
        ]
    # A row whose cell no longer differs, and a new row without its entry.
    assert _row_failures(fitting, {TWO: []}) == [
        f"RG-ZERO: unused, {TWO} does not differ as the row says"
    ]
    assert _row_failures({"RG-NEW": [TWO], "RG-TIE": [ONE]}) == [
        "RG-NEW: no entry in SHOWS says what its cells show"
    ]


def test_a_changed_cell_of_a_row_is_printed_for_two_runs(tmp_path, capsys) -> None:
    def cell(stdout: str, **more) -> dict:
        out, none = ({"bytes": len(s), "sha256": s} for s in (stdout, ""))
        record = {"exit": 0, "stdout": out, "stderr": none, "files": {}, **more}
        return {**record, "outcome": corpus.sha(repr(record).encode())}

    def run(name: str, cells: dict, masks: dict) -> str:
        data = json.dumps({"cells": cells, "masks": masks}).encode()
        path = tmp_path / name
        path.write_bytes(gzip.compress(data) if name.endswith(".gz") else data)
        return str(path)

    row = {"rows": ["RG-A"], "shows": "exit 0, SELECT"}
    file = {"out.sql": {"op": "new", "bytes": 9, "sha256": "f"}}
    before = {
        ONE: cell("a", rows=["RG-A", "RG-B"], shows="exit 0, SELECT"),
        TWO: cell("a", **row),
        "bundle, other identity": cell("a", **row),
        "bundle, other SQL": cell("a", **row),
        "no bundle": cell("a", **row),
        "not in a row": cell("a"),
        "other files": cell("a", **row),
        "same": cell("a", **row),
    }
    after = {
        **before,
        ONE: cell("b", exit=1, rows=["RG-A"], shows="exit 1, PIE-S2389"),
        TWO: cell("b"),
        "bundle, other identity": cell("b", **row),
        "bundle, other SQL": cell("bcd", **row),
        "no bundle": cell("bc", **row),
        "not in a row": cell("b"),
        "other files": cell("a", files=file, **row),
    }
    masks = {name: "m" if name.startswith("bundle") else None for name in before}
    old = run("before.json.gz", before, masks)
    new = run("after.json", after, {**masks, "bundle, other SQL": "n"})
    assert ab.main(["changed", old, new]) == 0
    assert capsys.readouterr().out.splitlines() == [
        "RG-A: bundle, other SQL: exit 0, SELECT; stdout 1 bytes -> 3 bytes",
        f"RG-A RG-B -> RG-A: {ONE}: exit 0, SELECT -> exit 1, PIE-S2389",
        f"RG-A -> no row: {TWO}: exit 0, SELECT -> exit 0",
        "RG-A: no bundle: exit 0, SELECT; stdout 1 bytes -> 2 bytes",
        "RG-A: other files: exit 0, SELECT; file out.sql none -> 9 bytes",
        "5 cells of a row changed their outcome",
    ]
    # A run of fewer cells, on either side, says how many it did not compare.
    few = run("few.json", {ONE: before[ONE]}, {})
    for pair in ((old, few), (few, old)):
        assert ab.main(["changed", *pair]) == 0
        assert capsys.readouterr().out.splitlines() == [
            "0 cells of a row changed their outcome",
            f"not compared: 6 such cells of {old} are not in {few}",
        ]
    # A run compared with another platform's says of no cell which rows hold it.
    plain = run("plain.json", {ONE: cell("a")}, {})
    for pair in ((plain, old), (old, plain)):
        with pytest.raises(SystemExit, match="plain.json does not say which cells"):
            ab.main(["changed", *pair])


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
        rust + "an_error_before_the_buffer_is_full_is_raised_at_open"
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


def _masked_cell(cells, register) -> str:
    """A cell of the masked row: only the bundle differs from its anchor."""
    (row,) = [r for r in register["row"] if r["id"] == "RG-0001"]
    return next(i for i in cells.ids if i in row["cells"])


def _printed(frames: dict[bytes, bytes]) -> bytes:
    return b"".join(compare.frame(k.decode(), v) for k, v in frames.items())


def _rebuilt(frames: dict[bytes, bytes], payload: bytes) -> dict[bytes, bytes]:
    """``frames`` with ``payload`` and the pin and producer that it gives."""

    size = len(payload).to_bytes(8, "big")
    pin = compare.sha(compare.CONTENT_DOMAIN + size + payload)
    producer = compare.sha(compare.BUILD_DOMAIN + payload)
    return {
        **frames,
        b"bundle.payload": payload,
        b"bundle.pin": pin.encode(),
        b"bundle.producer": producer.encode(),
    }


def test_the_bundle_masks_hide_only_a_well_formed_bundle(
    cells, register, tmp_path
) -> None:
    """The reference release's bundle has another format, so a bundle cell differs from its
    stored outcome in the four ``bundle.*`` frames; what it prints of the live and of the loaded
    query is compared with the reference's digest, and so are its exit code and stderr."""
    ident = _masked_cell(cells, register)
    current, blobs = run.run_cell(cells, sys.executable, ident, tmp_path / "w")
    stdout = blobs[current["stdout"]["sha256"]]
    masked, values = compare.identity_mask(stdout) or (b"", {})
    assert set(values) == set(compare.IDENTITY_FRAMES) and masked.count(b"#") > 0
    frames = dict(compare.api_frames(stdout) or [])
    assert _printed(frames) == stdout and len(frames) == 8
    # Another build's bundle of the same inputs differs only in its identities.
    code = values["bundle.compatibility"].encode()
    other = {**frames, b"bundle.compatibility": b"0" * 64}
    payload = frames[b"bundle.payload"].replace(code, b"0" * 64)
    other = _printed(_rebuilt(other, payload))
    assert other != stdout
    assert compare.masked_digest(other) == compare.masked_digest(stdout)

    def fields(changed: bytes, **record) -> list[list[str] | None]:
        """What the comparison with the stored outcome masks, None for a plain difference."""
        digest = {"bytes": len(changed), "sha256": compare.sha(changed)}
        found = compare.diff(
            cells.index[ident],
            {**current, "stdout": digest, **record},
            NOTHING,
            {digest["sha256"]: changed}.get,
            {ident: cells.masks[ident]["masked_sha256"]},
        )
        return [f.get("fields") for f in found]

    whole = [list(compare.BUNDLE_FRAMES)]
    assert fields(stdout) == fields(other) == whole
    # A changed query in the live or the loaded query's frames, or a lost one, is no bundle's.
    for name in frames.keys() - {f.encode() for f in compare.BUNDLE_FRAMES}:
        assert fields(_printed({**frames, name: frames[name] + b" "})) == [None], name
        rest = {k: v for k, v in frames.items() if k != name}
        assert fields(_printed(rest)) == [None], name
    # Neither is a bundle whose identities its bytes do not give, or of another format.
    damaged = frames[b"bundle.payload"].replace(b'"modules"', b'"module5"')
    older = frames[b"bundle.payload"].replace(b"execution.v3", b"execution.v2")
    for wrong in (
        {**frames, b"bundle.payload": damaged},
        {**frames, b"bundle.pin": b"0" * 64},
        {**frames, b"bundle.producer": b"0" * 64},
        {**frames, b"bundle.compatibility": b"0" * 64},
        _rebuilt(frames, older),
    ):
        assert _printed(wrong) != stdout
        assert compare.identity_mask(_printed(wrong)) is None
        assert fields(_printed(wrong)) == [None]
    assert fields(stdout, exit=101) == [None, *whole]
    assert fields(stdout, stderr={"bytes": 0, "sha256": "0" * 64}) == [*whole, None]


@pytest.mark.parametrize(
    ("family", "product", "old", "new"),
    [
        (b"postgres", b"PostgreSQL", b"18.6", b"18.7"),
        (b"mysql", b"MySQL", b"8.4.12", b"8.4.13"),
        (b"sqlite", b"SQLite", b"3.53.1", b"3.53.2"),
    ],
    ids=("postgres", "mysql", "sqlite"),
)
def test_the_two_releases_of_a_server_change_places_and_nothing_else(
    family, product, old, new
) -> None:
    """The exchange takes no other text: not another release, not a digit more, not the same
    digits of a value, and nothing of an engine whose release did not move."""

    contract = b'{"family": "%b", "release": "%b", "value": "%b"}'
    before, after = (contract % (family, version, old) for version in (old, new))
    assert compare.read_release(before) == after
    assert compare.read_release(after) == before
    for text in (
        b'{"target": {"family": "duckdb", "release": "2.0.1"}}',
        b'{"release": "%b5"}' % old,
        b'{"release": "1%b"}' % old,
        b'{"version": "%b"}' % old,
        b'where price > %b or note == "%b"' % (old, old),
        b'the reviewed duckdb release is "2.0.1"',
        b"%b %b0, %b %b" % (product, old, product, old[:-3]),
    ):
        assert compare.read_release(text) == compare.printed_release(text) == text
    for text in (
        b'{"release": "%b"}',
        b'"{\\"release\\":\\"%b\\"}"',
        b"the reviewed " + family + b' release is "%b"',
        b"Query(dialect='" + family + b"', release='%b')",
        b"target: " + family + b" %b\n",
        b"step.4.repr %d\n'%%b'\n" % (len(old) + 2),
        b"use " + product + b" %b",
    ):
        assert compare.printed_release(text % new) == text % old
        assert compare.printed_release(text % old) == text % new


def test_a_cell_equals_its_stored_outcome_through_the_exchange_alone(
    cells, all_ids, register, tmp_path
) -> None:
    """A PostgreSQL cell without a row of the register; every MySQL cell with SQL has one."""

    (old, new), *_ = compare._MOVED
    ident = _equal_ident(all_ids, register)
    want = cells.index[ident]["stdout"]["sha256"]
    current, blobs = run.run_cell(cells, sys.executable, ident, tmp_path / "w")
    assert current["stdout"]["sha256"] == want
    printed = compare.printed_release(blobs[want])  # as Pietto printed it
    assert printed.count(new) > blobs[want].count(new)
    target = b"target: postgres " + new
    assert target in printed
    for wrong in (old, b"18.8", b"18.77", b"17.7"):
        damaged = printed.replace(target, b"target: postgres " + wrong)
        assert compare.sha(compare.printed_release(damaged)) != want, wrong


def _one_finding(cells, register, all_ids, ident: str) -> dict:
    record = cells.index[ident]
    damaged = {**record, "stdout": {**record["stdout"], "sha256": "0" * 64}}
    findings = {ident: compare.diff(record, damaged, NOTHING, NOTHING)}
    return compare.judge(register, "anchor~current", all_ids, findings)


@pytest.mark.parametrize("route", ["file.check", "exec.session"])
def test_an_injected_difference_fails(cells, register, all_ids, route) -> None:
    named = compare.holders(register["row"], all_ids)
    ident = next(i for i in cells.ids if i.startswith(f"{route}::") and i not in named)
    verdict = _one_finding(cells, register, all_ids, ident)
    assert verdict["counts"]["unregistered"] == 1
    assert len(verdict["failures"]) == 1
    assert verdict["failures"][0].startswith(f"unregistered {ident}: stdout")


def test_an_unregistered_difference_fails(cells, register, all_ids) -> None:
    ident = _masked_cell(cells, register)
    # The masked row covers this cell's bundle only, not a stdout that differs otherwise.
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
    # A cell that no longer differs leaves each row that names it unused.
    equal = compare.judge(register, "anchor~current", all_ids, {ident: []})
    named = [r["id"] for r in register["row"] if ident in r["cells"]]
    assert [f.split(",")[0] for f in equal["failures"]] == [
        f"{name}: unused" for name in named
    ]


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


def test_another_platform_is_held_to_the_sqlite_file_route_s_refusal(
    cells, register, all_ids, tmp_path, monkeypatch
) -> None:
    """``sqlite_file`` admits Linux x86-64 only (PL.138 (8)): on another platform
    (``linux~platform``) a session of its calls is held to the route's refusal of each,
    ``PIE-R2002`` ``engine_build_mismatch``, instead of to the anchor run's exit code and stdout,
    and of the companion files of its databases that only the anchor run changed; every
    other part still compares. The same bytes where the route is admitted, another exit
    code, refusal or frame, or another route's session are no refusal."""
    sqlite = "exec.session::sqlite::sqlite/defence/blob-column::E0"
    other = next(i for i in cells.ids if i.startswith("exec.session::duckdb::"))
    inputs = cells.root / "corpus" / "inputs"
    calls = len(json.loads((inputs / cells.argv(other)[1][0]).read_bytes())["calls"])
    failure = json.dumps(
        {"code": "PIE-R2002", "detail": "engine_build_mismatch"}
    ).encode()

    def refusal(detail: bytes = b"engine_build_mismatch", calls: int = 1) -> bytes:
        parts = (
            ("type", b"RequestRejected"),
            (
                "text",
                b"PIE-R2002 DRIVER_PROFILE: refused (detail=engine_build_mismatch)",
            ),
            ("code", b"PIE-R2002"),
            ("detail", detail),
            ("failure", failure),
        )
        return b"".join(
            compare.frame(f"call.{n}.error.{part}", value)
            for n in range(calls)
            for part, value in parts
        )

    held, refused = run.refused_by_admission, {"exit": 3}
    assert held(cells, sqlite, refused, refusal(), "linux-aarch64")
    assert not held(cells, sqlite, refused, refusal(), "linux-x86_64")
    assert not held(cells, sqlite, {"exit": 0}, refusal(), "macosx-11.0-arm64")
    assert not held(cells, sqlite, refused, refusal(b"SQLITE_FILE"), "win-amd64")
    closed = refusal() + compare.frame("call.0.closed", b"")
    assert not held(cells, sqlite, refused, closed, "linux-aarch64")
    assert not held(cells, other, refused, refusal(calls=calls), "linux-aarch64")
    # compare_cells: the anchor run's exit code and stdout give way, a file does not.
    stdout, nothing = refusal(), {"bytes": 0, "sha256": corpus.sha(b"")}
    current = {
        "id": sqlite,
        "exit": 3,
        "stdout": {"bytes": len(stdout), "sha256": corpus.sha(stdout)},
        "stderr": nothing,
        "files": {},
        "home": [],
        "timed_out": False,
        "outcome": "0" * 64,
    }
    linux = {**current, "exit": 0, "stdout": {"bytes": 9, "sha256": "1" * 64}}
    blobs = {corpus.sha(stdout): stdout, nothing["sha256"]: b""}
    monkeypatch.setattr(
        run, "probe", lambda python: (("cpython", "linux-aarch64"), True)
    )
    monkeypatch.setattr(run, "run_cell", lambda *args, **moved: (current, blobs))
    against = {"cells": {sqlite: linux}, "masks": {}}
    verdict = run.compare_cells(
        cells, [sqlite], all_ids, register, "py", tmp_path, against=against
    )
    assert verdict["failures"] == [] and verdict["refused_by_admission"] == [sqlite]
    current["files"] = {"x": {"bytes": 0, "op": "created", "sha256": nothing["sha256"]}}
    verdict = run.compare_cells(
        cells, [sqlite], all_ids, register, "py", tmp_path, against=against
    )
    assert [f.split(": file x")[0] for f in verdict["failures"]] == [
        f"unregistered {sqlite}"
    ]
    # SQLite's companion files of the session's database give way where only the anchor run
    # changed them (wal-grouped: Linux's -shm and -wal); a companion the refused side wrote, the
    # database itself, another database's companion, or a cell not refused still compare.
    tree = corpus.split_cell(sqlite)[2]
    db = f"{tree}/orders.db"
    assert run.companions(cells, sqlite) == {f"{db}-journal", f"{db}-wal", f"{db}-shm"}
    new = {"bytes": 0, "op": "new", "sha256": nothing["sha256"]}
    shm = {"bytes": 32768, "op": "new", "sha256": "2" * 64}

    def failures(anchor: dict, files: dict) -> tuple[list[str], list[str]]:
        current["files"] = files
        against["cells"][sqlite] = {**linux, "files": anchor}
        verdict = run.compare_cells(
            cells, [sqlite], all_ids, register, "py", tmp_path, against=against
        )
        found = [
            f.removeprefix(f"unregistered {sqlite}: ") for f in verdict["failures"]
        ]
        return found, verdict.get("refused_by_admission", [])

    assert failures({f"{db}-shm": shm, f"{db}-wal": new}, {}) == ([], [sqlite])
    assert failures({}, {f"{db}-wal": new}) == (
        [f"file {db}-wal: None vs new"],
        [sqlite],
    )
    assert failures({f"{db}-shm": shm}, {f"{db}-shm": new}) == (
        [f"file {db}-shm: digests differ (32768 vs 0 bytes)"],
        [sqlite],
    )
    modified = {**new, "op": "modified"}
    assert failures(
        {f"{db}-wal": new, db: modified, f"{tree}/other.db-wal": new}, {}
    ) == (
        [f"file {db}: modified vs None; file {tree}/other.db-wal: new vs None"],
        [sqlite],
    )
    current.update(exit=linux["exit"], stdout=linux["stdout"])
    assert failures({f"{db}-wal": new}, {}) == ([f"file {db}-wal: new vs None"], [])


@pytest.mark.parametrize("dialect", ["postgres", "sqlite"])
def test_a_cell_names_the_server_releases_of_the_install_that_runs_it(
    cells, tmp_path, dialect
) -> None:
    """The corpus names 0.2.3's releases. This tree's install finds its own in their place;
    with ``moved=False``, as 0.2.3 runs, it finds the corpus's and refuses them."""
    ident = next(
        i
        for i in cells.ids
        if i.startswith(f"project.emit.{dialect}::json") and not cells.index[i]["exit"]
    )
    record, _ = run.run_cell(cells, sys.executable, ident, tmp_path / "moved")
    assert record["exit"] == 0
    record, blobs = run.run_cell(
        cells, sys.executable, ident, tmp_path / "own", moved=False
    )
    refusal = blobs[record["stdout"]["sha256"]]
    assert record["exit"] == 1
    assert b"PIE-B1003" in refusal and b"target_release_mismatch" in refusal


def test_off_linux_the_install_is_compared_with_the_reference_release_there(
    members, cells, tmp_path, monkeypatch
) -> None:
    """macOS and Windows (``--reference``, the lead's ruling under PL.153 (4)): the reference
    release's pure wheel on the same runner runs every cell but the exec cells against the
    Linux outcomes, which reports and never fails; then the install is compared with its
    records, and its exec cells with the Linux outcomes. The reference release alone reads
    the server releases that the corpus names. A difference in a cell that an
    ``anchor~current`` row names is held by that row, but not by a row that masks only the
    bundle frames, which the comparison masks anyway; any other difference fails."""
    plain = [i for i in cells.ids if not corpus.is_exec(i)]
    execs = [i for i in cells.ids if corpus.is_exec(i)]
    bundle = next(i for i in plain if i.startswith("project.emit.bundle::"))
    named, other = [i for i in plain if i != bundle][:2]
    rows = [
        {"id": "R1", "category": "R-REPAIR", "cells": [named]},
        {"id": "R2", "category": "MASKED", "cells": [bundle], "masked": ["bundle.pin"]},
    ]
    register = {"row": [{**r, "between": "anchor~current"} for r in rows]}
    linux = {"cells": {i: f"linux {i}" for i in cells.ids}, "masks": {}}
    (tmp_path / "linux.json").write_text(json.dumps(linux), encoding="utf-8")
    calls, failing = [], [named, bundle, other]

    def compare_cells(
        cells_, ids, all_ids, register_, python, work, jobs, against, moved=True
    ):
        calls.append((python, ids, against))
        own = python == "py023"
        assert moved is not own
        return {
            "counts": {},
            "seconds": 0,
            "failures": [
                f"unregistered {i}: stdout" for i in ([other] if own else failing)
            ],
            "outcomes": {"cells": {i: f"py023 {i}" for i in ids}, "masks": {}},
        }

    monkeypatch.setattr(ab.corpus, "pack_members", lambda: members)
    monkeypatch.setattr(ab.corpus, "materialize", lambda *args: cells)
    monkeypatch.setattr(ab.compare, "load_register", lambda path: register)
    monkeypatch.setattr(ab.run, "compare_cells", compare_cells)
    monkeypatch.setattr(ab, "install_failures", lambda python: [])

    def main(n: int) -> tuple[int, dict]:
        argv = ["--python", "py", "--work", str(tmp_path / str(n)), "--ci-subset"]
        argv += ["--exec", "--against", str(tmp_path / "linux.json")]
        argv += ["--reference", "py023", "--report", str(tmp_path / f"{n}.json")]
        code = ab.main(argv)
        return code, json.loads((tmp_path / f"{n}.json").read_text(encoding="utf-8"))

    code, report = main(0)
    (first, ids, against), (second, all_cells, records) = calls
    assert (first, ids, against, second, all_cells) == (
        "py023",
        plain,
        linux,
        "py",
        cells.ids,
    )
    assert records["cells"] == {
        **{i: f"py023 {i}" for i in plain},
        **{i: f"linux {i}" for i in execs},
    }
    assert code == 1 and report["anchor_registered"] == {named: ["R1"]}
    assert [f.split(": ")[0] for f in report["failures"]] == [
        f"unregistered {bundle}",
        f"unregistered {other}",
    ]
    assert report["reference"]["failures"] == [f"unregistered {other}: stdout"]
    failing[1:] = []
    assert main(1) == (0, {**report, "failures": []})
    with pytest.raises(SystemExit):
        ab.main(["--python", "py", "--work", str(tmp_path / "x"), "--reference", "y"])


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
    # The capabilities that the same answer adds are a second masked field; anything else that
    # differs, another capability or a later answer, stays a difference.
    answer = (
        b'{"id":1,"result":{"capabilities":{"hoverProvider":true%b},"serverInfo"'
        b':{"name":"pietto","version":"%b"}}}'
    )
    added = b"".join(compare.ADDED_CAPABILITIES)
    left = _frames(answer % (b"", b"0.2.3"), other)
    masked_fields = [compare.VERSION, compare.CAPABILITIES]
    for stdout, fields in (
        (_frames(answer % (b"", b"0.3.0"), other), [compare.VERSION]),
        (_frames(answer % (added, b"0.3.0"), other), masked_fields),
        (_frames(answer % (added * 2, b"0.3.0"), other), None),
        (_frames(answer % (added.replace(b"true", b"{}"), b"0.3.0"), other), None),
        (_frames(answer % (added, b"0.3.0"), other.replace(b"0.2.3", added)), None),
    ):
        sides = [
            {
                "id": "lsp.session::one",
                "exit": 0,
                "stdout": {"bytes": len(data), "sha256": corpus.sha(data)},
                "stderr": {"bytes": 0, "sha256": corpus.sha(b"")},
                "files": {},
                "home": {},
            }
            for data in (left, stdout)
        ]
        [item] = compare.diff(
            sides[0],
            sides[1],
            NOTHING,
            {corpus.sha(stdout): stdout}.get,
            None,
            "0.2.3",
        )
        assert item.get("fields") == fields, stdout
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
