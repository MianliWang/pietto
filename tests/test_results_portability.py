"""Real neutral contracts, closed data-only grammar, and independent negatives."""

import json

import pytest

import _pietto_results_product as probe
from pietto._project import project_result_contract as c
from pietto._project import project_result_contract_pure_boundary as pure
from pietto._project import project_result_contract_portable as writer
import _pietto_results_correspondence as runtime
from pietto.ast_nodes import (
    CastExpr,
    ConditionalExpr,
    LiteralExpr,
    MembershipExpr,
    NameExpr,
    Nullability,
    Span,
    TypeExpr,
)


@pytest.fixture(scope="module")
def contracts(tmp_path_factory):
    root = tmp_path_factory.mktemp("contract-documents")
    return {name: probe.contract_fixture(root, name) for name in probe.CONTRACT_CORPUS}


def test_independent_checker_detects_coherent_writer_defect(contracts, monkeypatch):
    checked, contract = contracts["postgres"]
    exported = writer.export_result_contract(contract, checked)
    smaller = probe.coherent_tail(exported.view)
    monkeypatch.setattr(writer._Projection, "document", lambda *args: smaller.document)
    defective = writer.export_result_contract(contract, checked)
    with pytest.raises(c.ResultError, match="CORRESPONDENCE"):
        runtime.verify_bound_export(defective, checked)
    monkeypatch.setattr(
        writer, "export_result_contract", lambda *args: pytest.fail("writer called")
    )
    monkeypatch.setattr(
        writer._Projection, "document", lambda *args: pytest.fail("projection called")
    )
    runtime.verify_bound_export(exported, checked)


def test_expression_projection_retains_new_nodes_and_rejects_operand_or_target_tampering():
    span = Span(path="expressions.pietto", line=1, column=1, end_line=1, end_column=2)
    conditional = ConditionalExpr(
        span=span,
        when_true=LiteralExpr(span=span, value=1),
        condition=NameExpr(span=span, name="active"),
        when_false=LiteralExpr(span=span, value=2),
    )
    membership = MembershipExpr(
        span=span,
        value=NameExpr(span=span, name="id"),
        options=(LiteralExpr(span=span, value=1), LiteralExpr(span=span, value=1)),
        negated=True,
    )
    cast = CastExpr(
        span=span,
        value=NameExpr(span=span, name="id"),
        target=TypeExpr(
            span=span,
            name="Float",
            arguments=(),
            nullability=Nullability.IMPLICIT,
        ),
    )
    projection = writer._Projection(None, pure.DocumentLimits())
    checker = runtime._Correspondence({}, None)

    conditional_doc = projection.expression(conditional)
    membership_doc = projection.expression(membership)
    cast_doc = projection.expression(cast)
    checker.expression(conditional_doc, conditional)
    checker.expression(membership_doc, membership)
    checker.expression(cast_doc, cast)
    assert [
        conditional_doc[key]["tag"] for key in ("when_true", "condition", "when_false")
    ] == [
        "literal",
        "name",
        "literal",
    ]
    assert [option["value"] for option in membership_doc["options"]] == ["1", "1"]

    broken_operand = json.loads(json.dumps(membership_doc))
    broken_operand["options"][1]["value"] = "2"
    with pytest.raises(c.ResultError, match="CORRESPONDENCE"):
        checker.expression(broken_operand, membership)
    broken_target = json.loads(json.dumps(cast_doc))
    broken_target["target"]["name"] = "Text"
    with pytest.raises(c.ResultError, match="CORRESPONDENCE"):
        checker.expression(broken_target, cast)
