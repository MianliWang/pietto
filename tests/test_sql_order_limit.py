"""R03 ORDER/LIMIT sharing, R11/C09 LIMIT membership and Slice9 composition.

A definition with result boundaries is a complete terminal producer: every
named use, JOIN input and `[not] any` read binds its post-DISTINCT/ORDER/LIMIT
output, never its projection or its source. The window, QUALIFY and
aggregate stages of Slice8/9 are consumed as established ports and keep their
own meaning.
"""

import tempfile
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_emission as probe
from pietto._project import project_sql_emission_results as resulting

TARGETS = ("postgres", "mysql")

LIMIT1_RIGHT = """table ranked:
    from rhs
    select:
        id
    order by:
        id
    limit 1
"""


def consumer(kind):
    """The tail `[not] any` read of `ranked` (a semi/anti JOIN before S6)."""
    negation = "not " if kind == "anti" else ""
    return f"""query result:
    from lhs
    let r = ranked
    where {negation}any(lhs.id == r.id for r in r)
    select:
        a = lhs.id
"""


def emit_join(target, source):
    item = probe.join_witness(target, source)
    with tempfile.TemporaryDirectory() as directory:
        _, outcome = probe.build_case(
            Path(directory) / "case",
            item["source"],
            item["contract"],
            "preserve_literals",
        )
    return outcome


def artifact_of(outcome) -> Any:
    assert outcome.artifact is not None
    return outcome.artifact


def blockers(outcome) -> list[str]:
    return [item.detail for item in (outcome.blockers or ())]


def units(outcome) -> Any:
    query = artifact_of(outcome).ast
    return getattr(query, "units", query.bodies)


@pytest.mark.parametrize("target", TARGETS)
def test_a_membership_right_side_never_short_circuits_the_result_body(target):
    """An `any` read bound to its producer's projection instead of its terminal is
    rejected."""
    from pietto._project.project_sql_emission_verification import verify_row_query

    outcome = emit_join(target, LIMIT1_RIGHT + consumer("semi"))
    assert outcome.status == "VERIFIED", blockers(outcome)
    artifact = artifact_of(outcome)
    query = artifact.ast
    (result,) = [u for u in units(outcome) if type(u) is resulting.RowResultBody]
    (read,) = probe.block_reads(query)
    assert read.kind == "exists" and read.predicate is not None
    assert read.target.producer is result
    try:
        object.__setattr__(read.target, "producer", result.scan.body)
        assert not verify_row_query(artifact.request, query)
    finally:
        object.__setattr__(read.target, "producer", result)
    assert verify_row_query(artifact.request, query)


def test_unknown_order_expression_builder_comparison_fails_closed() -> None:
    from pietto import ast_nodes as ast

    class UnknownExpression(ast.Expression):
        pass

    span = ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    with pytest.raises(ValueError, match="Unknown ORDER expression"):
        resulting._same_order_expression(
            ast.NameExpr(span=span, name="a"), UnknownExpression(span=span)
        )


def test_unknown_order_expression_verifier_comparison_fails_closed() -> None:
    from pietto import ast_nodes as ast
    from pietto._project import project_sql_emission_verification as verification

    class UnknownExpression(ast.Expression):
        pass

    span = ast.Span(path=None, line=1, column=1, end_line=1, end_column=2)
    with pytest.raises(ValueError, match="Unknown ORDER expression"):
        verification._same_order_expression(
            UnknownExpression(span=span), ast.NameExpr(span=span, name="a")
        )
