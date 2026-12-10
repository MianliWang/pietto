"""Narrow producer connection and actual production submit seam, offline controls."""

import pytest

from _pietto_execution_binding import bind, template
from pietto._project import project_execution as execution


def test_record_checker_rejects_independent_damage(tmp_path):
    """Synthetic receipt tests the checker only; the native lab owns live proof."""
    from copy import deepcopy
    import hashlib
    import importlib
    import json
    from pathlib import Path
    import sys
    from dataclasses import asdict
    import _pietto_execution_postgres_rows_probe as lab
    import pietto
    from pietto._project.project_sql_emission import (
        serialize_project_sql_emission,
        EmissionOutcome,
    )

    a = bind(template(tmp_path), 1)
    names = (
        "project_execution_template",
        "project_execution_binding_verification",
        "project_execution_projection",
        "project_execution_postgres",
        "project_execution_reader",
    )
    origins = {}
    for name in names:
        name = "pietto._project." + name
        filename = importlib.import_module(name).__file__
        assert filename is not None
        path = Path(filename).resolve()
        origins[name] = dict(
            path=str(path), sha256=hashlib.sha256(path.read_bytes()).hexdigest()
        )
    # Where this process's Pietto came from: the checkout, or an installed
    # wheel such as the native one.
    library = Path(pietto.__file__).resolve()
    origin = "source" if library.is_relative_to(lab.ROOT / "src") else "installed"
    row = dict(
        case="A",
        values=[lab.s01.scalar(1)],
        public=json.loads(
            serialize_project_sql_emission(EmissionOutcome("VERIFIED", (), a.artifact))
        ),
        sql=lab.SQL,
        submissions=[dict(sql=lab.SQL, arguments=[lab.s01.scalar(1)], prepare=True)],
        rows=[[lab.s01.scalar(v) for v in row] for row in lab.ROWS if row[0] > 1],
        schemas=[[["renamed", "int64", False], ["other", "int64", True]]] * 3,
        bound_schema=[["renamed", "int64", False], ["other", "int64", True]],
        metadata=[["renamed", 20, None], ["other", 20, None]],
        context=["pietto_query", "repeatable read", "on", "UTF8", "pg_catalog"],
        outcome=asdict(
            execution.ExecutionOutcome(
                "synthetic-attempt",
                "EOF",
                "COMMIT_ACK",
                "COMPLETE",
                "CLOSED",
                5,
                3,
                86,
                None,
                (),
                False,
                False,
                False,
            )
        ),
        session=123,
        control_joined=True,
        cancel=None,
        caught=None,
    )
    # JSON process boundary turns tuples into lists, as in the real receipt.
    data = json.loads(
        json.dumps(
            dict(
                origin=origin,
                prefix=sys.prefix,
                results=[row],
                origins=origins,
                invalid="BINDING_VALUE:0:Int",
            )
        )
    )
    lab.check_observation(data, origin, ("A",), Path(sys.prefix))

    def damage(record, kind):
        r = record["results"][0]
        if kind == "value":
            r["values"][0]["value"] = "5"
        elif kind == "use":
            r["public"]["parameter_uses"][0]["server_index"] = 2
        elif kind == "sql":
            r["submissions"][0]["sql"] += " WHERE FALSE"
        elif kind == "metadata":
            r["metadata"][0][1] = 23
        elif kind == "rows":
            r["rows"].pop()
        elif kind == "schema":
            r["bound_schema"][0][2] = True
        elif kind == "context":
            r["context"][0] = "foreign"
        elif kind == "origin":
            next(iter(record["origins"].values()))["sha256"] = "0" * 64
        elif kind == "terminal":
            r["outcome"]["transaction"] = "UNKNOWN"

    for kind in (
        "value",
        "use",
        "sql",
        "metadata",
        "rows",
        "schema",
        "context",
        "origin",
        "terminal",
    ):
        corrupted = deepcopy(data)
        damage(corrupted, kind)
        with pytest.raises(ValueError):
            lab.check_observation(corrupted, origin, ("A",), Path(sys.prefix))

    for case, source, phase, kind in (
        ("cancel", "FAILED", "read", "ExecutionError"),
        ("consumer_error", "EARLY_CLOSE", "consumer", "ValueError"),
    ):
        controlled = deepcopy(data)
        r = controlled["results"][0]
        r.update(
            case=case,
            rows=r["rows"][:2],
            schemas=r["schemas"][:1],
            caught=kind,
            cancel=dict(requested=True, sent=True, observed=False, late=False)
            if case == "cancel"
            else None,
        )
        r["outcome"].update(
            source=source,
            transaction="ROLLBACK_ACK",
            delivery="FAILED",
            rows=2,
            batches=1,
            primary=dict(phase=phase, kind=kind, sqlstate=None),
            cancel_requested=case == "cancel",
            cancel_sent=case == "cancel",
        )
        lab.check_observation(controlled, origin, (case,), Path(sys.prefix))
        for field, value in (
            ("source", "UNKNOWN"),
            ("delivery", "EARLY_CLOSE"),
            ("cancel_observed", True),
            ("primary", None),
            ("batches", 2),
        ):
            damaged = deepcopy(controlled)
            damaged["results"][0]["outcome"][field] = value
            with pytest.raises(ValueError):
                lab.check_observation(damaged, origin, (case,), Path(sys.prefix))
