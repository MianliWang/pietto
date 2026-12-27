"""`let` visibility, ordering and shadowing through the public CLI.

Let-scope facts and row provenance have no public surface; their assertions
live in `rust/crates/pietto-project/tests/let_visibility.rs`.
"""

from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path
import subprocess
import sys
from typing import Any

import pytest

import pietto.cli as cli
from _pietto_semantic_expressions import analysis, error_codes


PRIVATE_JSON_FACTS = (
    "relation_let_scope_facts",
    "ProjectRelationLetScopeFacts",
    "ProjectLetScopeFactsStatus",
    "ProjectLetScopeFactsReason",
    "relation_row_schemas",
    "ProjectRowSchema",
    "ProjectRowField",
    "ProjectRowFieldProvenance",
    "ProjectRowFieldProvenanceKind",
    "LET_DERIVED",
    "let_derived",
    "provenance",
    "origin",
    "dependency",
    "lineage",
    "value_types",
    "upstream_concrete",
    "let_diagnostics_suppressed",
    "missing_or_unknown_value_type",
)

SINGLE_FILE_PREFIX = (
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int | None\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


def test_public_single_file_default_accepts_unaliased_selected_let_output() -> None:
    result = analysis(
        SINGLE_FILE_PREFIX + "query projected:\n"
        "    from orders\n"
        "    let gross = amount + tax\n"
        "    select:\n"
        "        gross\n"
    )

    # Before: PIE-S2329. Without GROUP BY a `let` name selected alone is an
    # output of the binding's value.
    assert result.diagnostics == ()
    schema = result.schema("projected")
    assert list(schema) == ["gross"]
    assert schema["gross"].resolved_type.name == "Int"


@pytest.mark.parametrize(
    ("body", "expected_code"),
    [
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let gross = amount - tax\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2604",
        ),
        (
            "    from orders\n    let amount = tax\n    select:\n        amount\n",
            "PIE-S2329",
        ),
        (
            "    from orders\n    let orders = amount\n    select:\n        amount\n",
            "PIE-S2329",
        ),
        (
            "    from orders\n"
            "    let gross = gross + tax\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = net + tax\n"
            "    let net = amount\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = sum(amount)\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2308",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let net = orders.gross\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2102",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total_amount = sum(amount)\n"
            "    having:\n"
            "        gross > 0\n",
            "PIE-S2324",
        ),
    ],
)
def test_public_let_visibility_order_and_shadowing_fail_closed(
    body: str,
    expected_code: str,
) -> None:
    assert expected_code in error_codes(SINGLE_FILE_PREFIX + "query boundary:\n" + body)


def test_project_direct_input_field_keeps_priority_over_local_let(
    tmp_path: Path,
) -> None:
    document = _cli(
        "check",
        _project(
            tmp_path,
            "query projected:\n"
            "    from users\n"
            "    let score = bonus\n"
            "    select:\n"
            "        score\n",
        ),
    )

    # The project check rejects the shadowing let; the field's priority in the
    # flat model is asserted by the crate test.
    assert document["ok"] is False
    assert [
        (item["code"], item["location"]["line"], item["message"])
        for item in document["diagnostics"]
    ] == [("PIE-S2329", 9, "Let binding cannot shadow input field: score")]


@pytest.mark.parametrize(
    ("relation_name", "relation_source", "expected_message"),
    [
        (
            "duplicate",
            "query duplicate:\n"
            "    from users\n"
            "    let total = score\n"
            "    let total = bonus\n"
            "    select:\n"
            "        total\n",
            "Unknown field: total",
        ),
        (
            "source_shadow",
            "query source_shadow:\n"
            "    from users\n"
            "    let users = score\n"
            "    select:\n"
            "        users\n",
            "Unknown field: users",
        ),
        (
            "self_reference",
            "query self_reference:\n"
            "    from users\n"
            "    let total = total + bonus\n"
            "    select:\n"
            "        total\n",
            "Unknown field: total",
        ),
        (
            "later_reference",
            "query later_reference:\n"
            "    from users\n"
            "    let total = subtotal + bonus\n"
            "    let subtotal = score\n"
            "    select:\n"
            "        total\n",
            "Unknown field: total",
        ),
        (
            "aggregate_let",
            "query aggregate_let:\n"
            "    from users\n"
            "    let total = sum(score)\n"
            "    select:\n"
            "        total\n",
            "Unknown field: total",
        ),
    ],
)
def test_project_invalid_let_cases_fail_closed(
    tmp_path: Path,
    relation_name: str,
    relation_source: str,
    expected_message: str,
) -> None:
    document = _cli("check", _project(tmp_path, relation_source))

    assert document["ok"] is False
    assert ("PIE-S2102", expected_message) in _diagnostics(document)


@pytest.mark.parametrize("project", [False, True])
@pytest.mark.parametrize(
    ("body", "codes"),
    [
        (
            "    let id = id + 1\n    group by id\n    select id, n = count()\n",
            {"PIE-S2329", "PIE-S2330"},
        ),
        (
            "    let k = v + 1\n    let v = k if k > 1 else None\n    group by k\n"
            "    select k, n = count()\n",
            {"PIE-S2330"},
        ),
        ("    let k = -k\n    select id\n    order by k\n", {"PIE-S2330"}),
        (
            "    let more = score + 1\n    let k = k\n    select:\n"
            "        place = row_number() window(order by k)\n"
            "        before = lag(more) window(order by id)\n",
            {"PIE-S2330"},
        ),
        (
            "    let u = users\n    inner join u on u.id == users.score\n"
            "    let k = k if u.score > 1 else None\n    select most = sum(u.score)\n"
            "    qualify sum(k) == 1\n",
            {"PIE-S2330"},
        ),
    ],
    ids=["group", "each other", "order", "window", "join"],
)
def test_a_let_that_reads_itself_is_an_error_of_its_query(
    tmp_path: Path, body: str, codes: set[str], project: bool
) -> None:
    """In a process of its own: a check once followed the name for ever."""
    root = _project(tmp_path, f"query q:\n    from users\n{body}")
    (root / "pietto.toml").write_text(
        'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    target = ["--project", str(root)] if project else [str(root / "models.pietto")]
    program = "import sys; from pietto.cli import main; sys.exit(main())"
    done = subprocess.run(
        [sys.executable, "-c", program, "check", *target, "--format", "json"],
        capture_output=True,
        timeout=30,
    )
    assert done.returncode == 1, done.stderr
    assert codes <= {item["code"] for item in json.loads(done.stdout)["diagnostics"]}


def test_project_qualified_let_reference_stays_unknown(tmp_path: Path) -> None:
    document = _cli(
        "check",
        _project(
            tmp_path,
            "query projected:\n"
            "    from users\n"
            "    let total = score + bonus\n"
            "    select:\n"
            "        exported_total = users.total\n",
        ),
    )

    assert document["ok"] is False
    assert _diagnostics(document) == [("PIE-S2102", "Unknown field: users.total")]


def test_project_json_v2_keeps_let_visibility_facts_private(
    tmp_path: Path,
) -> None:
    document = _cli(
        "check",
        _project(
            tmp_path,
            "query projected:\n"
            "    from users\n"
            "    let total = score + bonus\n"
            "    select:\n"
            "        total\n",
        ),
    )
    serialized = json.dumps(document)

    assert document["ok"] is True
    assert tuple(document) == (
        "schema_version",
        "command",
        "mode",
        "ok",
        "project",
        "inputs",
        "diagnostics",
        "cli_errors",
        "result",
    )
    for private_fact in PRIVATE_JSON_FACTS:
        assert private_fact not in serialized


def _cli(command: str, root: Path) -> dict[str, Any]:
    stdout = io.StringIO()
    with contextlib.redirect_stdout(stdout):
        cli.main([command, "--project", str(root), "--format", "json"])
    return json.loads(stdout.getvalue())


def _diagnostics(document: dict[str, Any]) -> list[tuple[str, str]]:
    return [(item["code"], item["message"]) for item in document["diagnostics"]]


def _project(tmp_path: Path, relation_source: str) -> Path:
    tmp_path.mkdir(parents=True, exist_ok=True)
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    (tmp_path / "models.pietto").write_text(
        "shape User:\n"
        "    id: Int\n"
        "    email: Text\n"
        "    score: Int\n"
        "    bonus: Int | None\n"
        'source users: User = postgres.table("users")\n'
        f"{relation_source}",
        encoding="utf-8",
    )
    return tmp_path
