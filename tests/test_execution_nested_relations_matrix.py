"""The public-entry matrix of collection-carrying queries, its laws and the
carrier bounds of sibling collections.

These mechanism cells replace exactly one name, the collection predicate,
and each has an unseamed flat control driven in the same window. Real nested
producer/consumer behavior belongs to the installed native campaign. Accesses point
at a loopback listener of the test function; observers forward to the real
workspace opener and sink resolver. Expected words are hand-written.
"""

from __future__ import annotations

from dataclasses import replace
import os
from pathlib import Path
import subprocess
import sys
import types

import pytest

import _pietto_execution_nested_matrix as m
import pietto.execution as execution

pytestmark = pytest.mark.ci_workload("general-runtime")


def test_public_entries_are_closed_into_shape_classes():
    assert m.unclassified(execution) == ()
    names = {name: getattr(execution, name) for name in execution.__all__}

    def smuggle(query):
        return query

    def inspect_job(workspace, query):
        return query

    grown = types.SimpleNamespace(
        **names, smuggle=smuggle, __all__=[*execution.__all__, "smuggle"]
    )
    reshaped = types.SimpleNamespace(
        **{**names, "inspect_job": inspect_job}, __all__=execution.__all__
    )
    shrunk = types.SimpleNamespace(
        **names, __all__=[n for n in execution.__all__ if n != "save"]
    )
    assert m.unclassified(grown) == ("smuggle",)
    assert m.unclassified(reshaped) == ("inspect_job",)
    assert m.unclassified(shrunk) == ("save",)


def _fact(entry, route, origin, closure, code, detail, workspaces=0, sinks=0, **kw):
    return m.Fact(
        "q",
        "postgres",
        origin,
        entry,
        route,
        closure,
        code,
        detail,
        again=(code, detail, workspaces, sinks),
        workspaces=workspaces,
        sinks=sinks,
        **kw,
    )


def _cell(entry, route, origin, control, word):
    return [_fact(entry, route, origin, m.FLAT, *control)] + [
        _fact(entry, route, origin, closure, *word) for closure in m.CLOSURES
    ]


ROUTE = ("PIE-R1003", "collection_route_not_admitted")
ENTRY = ("PIE-R1004", "relay_collection_not_admitted")
LIVE_QUERY = ("PIE-R1004", "internal_recovery_live_query")
ADMIT = ("ADMIT", "ResultHandle")
OPENED = ("PIE-R1009", "internal_workspace_object", 1)
BASELINE = (
    *_cell("execute", "postgres_rows", "live", ADMIT, ADMIT),
    *_cell("execute", "postgres_adbc", "live", ADMIT, ROUTE),
    *_cell("save", "postgres_rows", "live", OPENED, OPENED),
    *_cell("save", "postgres_adbc", "live", OPENED, ROUTE),
    *_cell("recover", "postgres_rows", "bundle", LIVE_QUERY, LIVE_QUERY),
    *_cell(
        "relay_live",
        "postgres_rows",
        "live",
        ("PIE-R1001", "sink_root_missing", 0, 1),
        ENTRY,
    ),
)
COLLECT = m.CLOSURES[0]


def _set(entry, route, closure=COLLECT, **changes):
    """BASELINE with one fact changed; its second run follows unless given."""
    facts = []
    for f in BASELINE:
        if (f.entry, f.route, f.closure) == (entry, route, closure):
            f = replace(f, **changes)
            if "again" not in changes:
                f = replace(f, again=(f.code, f.detail, f.workspaces, f.sinks))
        facts.append(f)
    return facts


def _without_controls():
    return [f for f in BASELINE if f.closure]


def _leaves(*words):
    return [
        _fact("save", "postgres_rows", "live", COLLECT, *word, leaf=leaf)
        for leaf, word in zip(("Int", "Float"), words)
    ]


SAVE_FOLLOWS = dict(code="PIE-R1009", detail="internal_workspace_object", workspaces=1)
CORRUPTIONS = {
    # Each law reports its own corruption ...
    "L1 connection": (lambda: _set("save", "postgres_adbc", connects=1), "L1", True),
    "L2 admitted beside an admitted control": (
        lambda: _set("execute", "postgres_adbc", code="ADMIT", detail="ResultHandle"),
        "L2",
        True,
    ),
    "L3 unnest differs": (
        lambda: _set(
            "save",
            "postgres_adbc",
            m.CLOSURES[1],
            code="PIE-R1004",
            detail="relay_collection_not_admitted",
        ),
        "L3",
        True,
    ),
    "L4 permanent internal error": (
        lambda: _set(
            "relay_live", "postgres_rows", code="PIE-R1999", detail="INTERNAL"
        ),
        "L4",
        True,
    ),
    "L4 permanent admitted": (
        lambda: _set("save", "postgres_adbc", code="ADMIT", detail="SaveReply"),
        "L4",
        True,
    ),
    "L5 obsolete collection refusal": (
        lambda: _set(
            "save",
            "postgres_rows",
            code="PIE-R1004",
            detail="relay_collection_not_admitted",
            workspaces=0,
        ),
        "L5",
        True,
    ),
    "L6 chained": (lambda: _set("save", "postgres_adbc", chained=True), "L6", True),
    "L6 sentinel": (lambda: _set("save", "postgres_adbc", leaked=True), "L6", True),
    "L6 second run differs": (
        lambda: _set("save", "postgres_adbc", again=(*ENTRY, 0, 0)),
        "L6",
        True,
    ),
    "L7 swapped": (
        lambda: _set(
            "recover",
            "postgres_rows",
            code="PIE-R1004",
            detail="recovery_collection_not_admitted",
        ),
        "L7",
        True,
    ),
    "L8 leaves differ": (lambda: _leaves(ENTRY, ROUTE), "L8", True),
    # ... and none applies when its premise is false.
    "L1 admitted with a connection": (
        lambda: _set("execute", "postgres_rows", connects=1),
        "L1",
        False,
    ),
    "L5 transitional follows its control": (
        lambda: _follow_all("save", "postgres_rows"),
        "L5",
        False,
    ),
    "L2 without a control": (
        lambda: [
            replace(
                f, code="PIE-R1002", detail="OTHER", again=("PIE-R1002", "OTHER", 0, 0)
            )
            if f.entry == "execute" and f.route == "postgres_adbc"
            else f
            for f in _without_controls()
        ],
        "L2",
        False,
    ),
    "L3 leaf word": (
        lambda: _set(
            "save",
            "postgres_adbc",
            m.CLOSURES[1],
            code="PIE-R1004",
            detail="collection_child_not_admitted",
        ),
        "L3",
        False,
    ),
    "L4 transitional": (lambda: _follow_all("save", "postgres_rows"), "L4", False),
    "L6 admitted detail": (lambda: list(BASELINE), "L6", False),
    "L7 one applicable refusal": (
        lambda: _follow_all("save", "postgres_rows"),
        "L7",
        False,
    ),
    "L8 one leaf": (lambda: _leaves(ENTRY), "L8", False),
    "L8 leaf word": (
        lambda: _leaves(ENTRY, ("PIE-R1004", "collection_child_not_admitted")),
        "L8",
        False,
    ),
}


def _follow_all(entry, route):
    """Every closure of the cell stops where its flat control stops."""
    facts = []
    for f in BASELINE:
        if f.closure and (f.entry, f.route) == (entry, route):
            f = replace(f, **SAVE_FOLLOWS, again=(*OPENED[:2], 1, 0))
        facts.append(f)
    return facts


def test_the_baseline_facts_keep_every_law():
    assert m.laws(BASELINE) == ()
    assert m.laws(_follow_all("save", "postgres_rows")) == ()


@pytest.mark.parametrize("name", CORRUPTIONS)
def test_each_law_reports_its_corruption_and_only_under_its_premise(name):
    corrupt, law, reported = CORRUPTIONS[name]
    assert (law in m.laws(corrupt())) is reported


def test_importing_the_matrix_helper_loads_no_driver(tmp_path):
    tests = Path(__file__).resolve().parent
    source = Path(execution.__file__).resolve().parents[2]
    code = (
        "import sys; import _pietto_execution_nested_matrix as m; "
        "print(sorted(n for n in sys.modules if n.startswith(m.DRIVERS)))"
    )
    env = dict(os.environ, PYTHONPATH=os.pathsep.join((str(tests), str(source))))
    done = subprocess.run(
        [sys.executable, "-c", code],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert (done.returncode, done.stdout, done.stderr) == (0, "[]\n", "")
