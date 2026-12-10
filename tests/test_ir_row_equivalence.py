"""Real authored DISTINCT over canonical completed outputs and exact evidence."""

from pathlib import Path
from dataclasses import replace

import pytest

from _pietto_project_join import (
    _completed,
)
from _pietto_ir_sources import distinct_entry as _entry
from _pietto_ir_sources import distinct_source as _source


def test_foreign_and_equal_looking_authority_cannot_graft(tmp_path: Path) -> None:
    result = _completed(tmp_path / "a", _source())
    foreign = _completed(tmp_path / "b", _source())
    entry, other = _entry(result), _entry(foreign)
    distinct = entry.row_domain.distinct
    assert distinct is not None and other.row_domain.distinct is not None
    with pytest.raises(ValueError):
        replace(distinct, clause=replace(distinct.clause))
    with pytest.raises(ValueError):
        replace(entry, row_domain=other.row_domain)
    with pytest.raises(ValueError):
        replace(entry, fields=tuple(replace(f) for f in entry.fields))
    for field_name, value in (
        ("equivalence", other.row_domain.distinct.equivalence),
        ("origin", other.row_domain.distinct.origin),
        ("uniqueness", other.row_domain.distinct.uniqueness),
    ):
        with pytest.raises((TypeError, ValueError), match="init=False"):
            replace(distinct, **{field_name: value})


def test_decimal_parameters_are_exact_not_nullable_or_widened(tmp_path: Path) -> None:
    source = (
        _source("Decimal(10, 2)")
        .replace(
            "    hidden: Float | None",
            "    same: Decimal(10, 2)\n    wider: Decimal(12, 2) | None\n    scale: Decimal(10, 3) | None",
        )
        .replace(
            "        value\n",
            "        value\n        same\n        wider\n        scale\n",
        )
    )
    result = _completed(tmp_path, source)
    assert result.ok, result.diagnostics
    distinct = _entry(result).row_domain.distinct
    assert distinct is not None
    first, same, wider, scale = distinct.equivalence.evidence
    assert first.decimal == same.decimal
    assert first.decimal != wider.decimal and first.decimal != scale.decimal
    with pytest.raises((TypeError, ValueError), match="init=False"):
        replace(first, decimal=wider.decimal)


def test_decimal_source_type_evidence_cannot_be_substituted(tmp_path: Path) -> None:
    source = (
        _source("Decimal(10, 2)")
        .replace("    hidden: Float | None", "    other: Decimal(12, 3) | None")
        .replace("        value\n", "        value\n        other\n")
    )
    completed = _completed(tmp_path, source)
    entry = _entry(completed)
    distinct = entry.row_domain.distinct
    assert distinct is not None
    first, second = entry.fields
    forged = replace(
        first, field=replace(first.field, field_def=second.field.field_def)
    )
    forged_fields = (forged, second)
    with pytest.raises(ValueError, match="field|type|source"):
        forged_distinct = replace(distinct, fields=forged_fields)
        replace(
            entry,
            fields=forged_fields,
            schema=replace(
                entry.schema, fields={f.output_name: f.field for f in forged_fields}
            ),
            row_domain=replace(entry.row_domain, distinct=forged_distinct),
        )


def test_order_evidence_cannot_be_removed(tmp_path: Path) -> None:
    completed = _completed(tmp_path, _source() + "    order by:\n        value\n")
    entry = _entry(completed)
    distinct = entry.row_domain.distinct
    assert distinct is not None
    with pytest.raises(ValueError, match="ORDER|order"):
        replace(
            entry,
            row_domain=replace(
                entry.row_domain, distinct=replace(distinct, order_proofs=())
            ),
        )


@pytest.mark.parametrize("mutation", ("root", "global", "order"))
def test_distinct_producer_itself_requires_closed_roots(
    tmp_path: Path, mutation: str
) -> None:
    entry = _entry(_completed(tmp_path, _source() + "    order by:\n        value\n"))
    distinct = entry.row_domain.distinct
    assert distinct is not None
    changes = (
        {"root": object()}
        if mutation == "root"
        else {"global_input": True}
        if mutation == "global"
        else {"order_proofs": ()}
    )
    with pytest.raises((TypeError, ValueError)):
        replace(distinct, **changes)
