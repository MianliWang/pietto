"""Phase65 portable input, correspondence and actual process-family contracts."""

from __future__ import annotations


import pytest

from pietto._project import project_sql_plan_portable_schema as schema
from pietto._project import project_sql_plan_pure_boundary as pure


@pytest.mark.parametrize(
    "raw",
    [
        b'{"format":"x","format":"x"}',
        b'{"outer":{"value":1,"value":1}}',
        b'{"outer":[{"value":true,"value":false}]}',
    ],
)
def test_raw_duplicate_object_keys_reject_at_every_depth(raw):
    outcome = pure.parse_project_sql_plan_document(raw)
    assert outcome.status is pure.Status.DUPLICATE_KEY
    assert outcome.canonical_bytes is None and outcome.document is None


@pytest.mark.parametrize(
    "raw,status",
    [
        (b"\xff", pure.Status.INVALID_UTF8),
        (b"{} {}", pure.Status.INVALID_JSON),
        (b'{"x":NaN}', pure.Status.INVALID_VALUE),
        (b'{"x":Infinity}', pure.Status.INVALID_VALUE),
        (b'{"x":-Infinity}', pure.Status.INVALID_VALUE),
        (b'{"x":1e99999}', pure.Status.INVALID_VALUE),
        (b'{"format":', pure.Status.INVALID_JSON),
        (b"[" * 65 + b"]" * 65, pure.Status.RESOURCE_LIMIT),
    ],
)
def test_raw_boundary_has_closed_rejections_without_bytes(raw, status):
    outcome = pure.parse_project_sql_plan_document(raw)
    assert outcome.status is status
    assert outcome.canonical_bytes is None


def test_raw_resource_limit_precedes_json_conversion():
    outcome = pure.parse_project_sql_plan_document(b" " * (schema.MAX_BYTES + 1))
    assert outcome.status is pure.Status.RESOURCE_LIMIT
    assert outcome.canonical_bytes is None


@pytest.mark.parametrize("text", ["+1", "01", "-0", "1.0", "١", " 1", "1e3"])
def test_integer_lexical_transport_is_exact(text):
    with pytest.raises(pure._Reject):
        pure._integer(text)


def test_numeric_transport_preserves_large_int_and_signed_zero():
    value = "9" * schema.MAX_DIGITS
    assert str(pure._integer(value)) == value
    assert pure._float("-0x0.0p+0").hex() == "-0x0.0p+0"
    assert pure._float("0x0.0p+0").hex() == "0x0.0p+0"
    for text in ("NaN", "inf", "-inf", "0x1p+999999", "1.0"):
        with pytest.raises(pure._Reject):
            pure._float(text)
