"""Result-boundary emission: visible DISTINCT, relation ORDER carriers, static LIMIT.

Every artifact below is produced by the installed emission path from an ordinary
authored project. A verdict is taken from the published status, the emitted
bytes and the public document, never from a production builder deciding that
its own output is correct.
"""

from dataclasses import replace
import tempfile
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest

import _pietto_sql_emission as probe
from pietto._project import project_sql_emission_results as resulting
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
    verify_row_bytes,
    verify_row_query,
)

TARGETS = ("postgres", "mysql")
Q = {"postgres": '"', "mysql": "`"}
UNIQUE_ID = "shape Row:\n    id: Int\n    by_id = unique(id)\n"


def emit(target, body, *, unique=False):
    """One authored result-boundary body through the installed pipeline."""
    item = probe.parameterized_fixture(target, body, protocol=False)
    source = item["source"]
    if unique:
        header = source.removesuffix(body)
        source = header.replace("shape Row:\n    id: Int\n", UNIQUE_ID) + body
    with tempfile.TemporaryDirectory() as directory:
        _, outcome = probe.build_case(
            Path(directory) / "case", source, item["contract"], item["policy"]
        )
    return outcome


def artifact_of(outcome) -> Any:
    assert outcome.artifact is not None
    return outcome.artifact


def blockers(outcome) -> list[str]:
    return [item.detail for item in (outcome.blockers or ())]


def col(target, alias, name):
    return f"{Q[target]}{alias}{Q[target]}.{Q[target]}{name}{Q[target]}"


GROUPED_ORDER = """query result:
    from rows
    group by:
        id
    select:
        k = id
        total = count()
    order by:
        {key}
{limit}"""


@pytest.mark.parametrize("mutation", [None, "helper_reads_the_key", "total_is_helper"])
def test_grouped_order_helper_drift_is_rejected_independently(mutation):
    """A helper carrying another port, or a visible column on the helper, is refused."""
    artifact = _artifact("postgres", GROUPED_ORDER.format(key="total desc", limit=""))
    aggregate, stage, result = artifact.ast.bodies
    key, total, helper = stage.columns
    if mutation == "helper_reads_the_key":
        helper = replace(helper, input_port=key.input_port, read=key.read)
    elif mutation == "total_is_helper":
        total = replace(total, column=replace(total.column, terminal=helper.export.ref))
    stage = replace(stage, columns=(key, total, helper))
    result = replace(result, scan=replace(result.scan, body=stage))
    ast = replace(artifact.ast, bodies=(aggregate, stage, result))
    # The unchanged rebuild is the control: only the drift itself is refused.
    assert verify_row_query(artifact.request, ast) is (mutation is None)
    if mutation is not None:
        forged = replace(artifact, ast=ast)
        checked = verify_project_sql_emission(forged, artifact.request)
        assert "plan_ast_correspondence" in checked.issues


DISTINCT_ORDER_LIMIT = """query result:
    from rows
    select distinct:
        record_id = id
    order by:
        id desc
    limit 2
"""


def _artifact(target, body=DISTINCT_ORDER_LIMIT) -> Any:
    outcome = emit(target, body)
    assert outcome.status == "VERIFIED", blockers(outcome)
    return artifact_of(outcome)


def _with_final(query, body):
    if hasattr(query, "units"):
        return replace(query, units=(*query.units[:-1], body))
    return replace(query, bodies=(*query.bodies[:-1], body))


@pytest.mark.parametrize(
    "mutation",
    [
        "distinct_removed",
        "distinct_added",
        "order_removed",
        "order_item_omitted",
        "order_items_reordered",
        "direction_flipped",
        "null_posture_spelled",
        "port_rebound",
        "hidden_requirement_as_value",
        "limit_removed",
        "limit_changed",
        "limit_zero_deleted",
        "visible_field_omitted",
        "quotient_reordered",
        "forged_reason",
    ],
)
def test_plan_ast_corruptions_are_rejected_independently(mutation):
    """Every mutation contradicts the retained plan; the verifier catches it."""
    artifact = _artifact(
        "postgres",
        "query result:\n    from rows\n    select distinct:\n        record_id = id\n"
        "        active = flag\n    order by:\n        id desc\n        flag\n"
        "    limit 2\n",
    )
    request = artifact.request
    query = artifact.ast
    body = query.bodies[-1]
    assert type(body) is resulting.RowResultBody
    order = body.order
    assert order is not None and body.distinct is not None and body.limit is not None
    plan = request.plan
    if mutation == "distinct_removed":
        changed = replace(body, distinct=None)
    elif mutation == "distinct_added":
        other = _artifact(
            "postgres",
            "query result:\n    from rows\n    select:\n        record_id = id\n"
            "        active = flag\n    order by:\n        id desc\n        flag\n"
            "    limit 2\n",
        )
        plain = other.ast.bodies[-1]
        changed = replace(plain, distinct=body.distinct)
        query, request = other.ast, other.request
    elif mutation == "order_removed":
        changed = replace(body, order=None)
    elif mutation == "order_item_omitted":
        changed = replace(body, order=replace(order, items=order.items[:1]))
    elif mutation == "order_items_reordered":
        first, second = order.items
        changed = replace(
            body,
            order=replace(
                order,
                items=(replace(second, position=0), replace(first, position=1)),
            ),
        )
    elif mutation == "direction_flipped":
        first, second = order.items
        changed = replace(
            body, order=replace(order, items=(replace(first, direction="asc"), second))
        )
    elif mutation == "null_posture_spelled":
        first, second = order.items
        changed = replace(
            body, order=replace(order, items=(first, replace(second, nulls="first")))
        )
    elif mutation == "port_rebound":
        first, second = order.items
        changed = replace(
            body,
            order=replace(
                order,
                items=(
                    replace(first, port=second.port, read=second.read),
                    second,
                ),
            ),
        )
    elif mutation == "hidden_requirement_as_value":
        # A pending requirement now names the first item: the realized value
        # port must be rejected as an unrealizable STRICT-FD requirement.
        pending = SimpleNamespace(item=plan.order_items[0].ref)
        object.__setattr__(plan, "hidden_order_requirements", (pending,))
        changed = body
    elif mutation == "limit_removed":
        changed = replace(body, limit=None)
    elif mutation == "limit_changed":
        changed = replace(body, limit=replace(body.limit, value=3))
    elif mutation == "limit_zero_deleted":
        zero = _artifact(
            "postgres",
            "query result:\n    from rows\n    select:\n        record_id = id\n"
            "    limit 0\n",
        )
        changed = replace(zero.ast.bodies[-1], limit=None)
        query, request = zero.ast, zero.request
    elif mutation == "visible_field_omitted":
        changed = replace(
            body,
            columns=body.columns[:1],
            terminals=body.terminals[:1],
            distinct=replace(body.distinct, fields=body.distinct.fields[:1]),
        )
    elif mutation == "quotient_reordered":
        changed = replace(
            body,
            distinct=replace(
                body.distinct, fields=tuple(reversed(body.distinct.fields))
            ),
        )
    else:
        assert mutation == "forged_reason"
        field = plan.quotient_fields[0]
        object.__setattr__(field.equivalence, "reason", "float_equivalence_deferred")
        changed = body
    grafted = _with_final(query, changed)
    assert not verify_row_query(request, grafted)
    checked = verify_project_sql_emission(replace(artifact, ast=grafted), request)
    assert not checked.verified and "plan_ast_correspondence" in checked.issues


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "mutation",
    [
        "distinct_dropped_from_bytes",
        "direction_swapped_in_bytes",
        "limit_value_changed_in_bytes",
        "key_rendered_as_ordinal",
        "order_by_moved_into_cte",
    ],
)
def test_rendered_byte_corruptions_are_rejected(target, mutation):
    """The byte verifier re-derives every result token; substrings prove nothing."""
    artifact = _artifact(target)
    rendered = artifact.rendered
    sql = rendered.sql.decode()
    q = Q[target]
    if mutation == "distinct_dropped_from_bytes":
        corrupted = sql.replace("SELECT DISTINCT ", "SELECT ", 1)
    elif mutation == "direction_swapped_in_bytes":
        corrupted = sql.replace(" DESC LIMIT", " ASC  LIMIT", 1)
    elif mutation == "limit_value_changed_in_bytes":
        corrupted = sql.replace(" LIMIT 2", " LIMIT 1", 1)
    elif mutation == "key_rendered_as_ordinal":
        corrupted = sql.replace(
            f"ORDER BY {col(target, 't0', 'c0')} DESC", "ORDER BY 1 DESC"
        )
    else:
        assert mutation == "order_by_moved_into_cte"
        corrupted = sql.replace(
            f" ORDER BY {col(target, 't0', 'c0')} DESC LIMIT 2", ""
        ).replace(
            f"AS {q}c0{q} FROM",
            f"AS {q}c0{q} ORDER BY {q}s0{q}.{q}order.id{q} DESC FROM",
        )
    assert corrupted != sql
    changed = replace(rendered, sql=corrupted.encode("utf-8"))
    assert not verify_row_bytes(artifact.ast, changed)
    checked = verify_project_sql_emission(
        replace(artifact, rendered=changed), artifact.request
    )
    assert not checked.verified and "sql_bytes_or_ranges" in checked.issues
