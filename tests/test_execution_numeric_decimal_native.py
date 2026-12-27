"""Pure checks for the separately invoked native Decimal witness runner."""

from decimal import ROUND_HALF_EVEN, ROUND_HALF_UP, Context, Decimal
from fractions import Fraction
import re

import pytest

import _pietto_execution_numeric_decimal_native as witness

_PYTHON = {"half_away_from_zero": ROUND_HALF_UP, "half_even": ROUND_HALF_EVEN}


@pytest.mark.parametrize("mode", witness.MODES)
def test_the_oracle_rounds_as_the_decimal_module_does(mode):
    names = {
        "toward_zero": "ROUND_DOWN",
        "away_from_zero": "ROUND_UP",
        "floor": "ROUND_FLOOR",
        "ceiling": "ROUND_CEILING",
    }
    for text in ("2.25", "2.35", "-2.25", "-2.35", "2.20", "-2.21", "0.05", "0"):
        found = Decimal(text).quantize(
            Decimal("0.1"), rounding=_PYTHON.get(mode) or names[mode]
        )
        assert witness.rounded(Fraction(text), 1, mode) == Fraction(found), text


def _limit(sql):
    """What each value of the column `r` stays below in its type."""
    digits = re.search(
        r"(?:numeric|DECIMAL)\((\d+), (\d+)\)(?: ERROR ON ERROR)?\) AS .r", sql
    )
    assert digits is not None, sql
    return 10 ** (int(digits[1]) - int(digits[2]))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("shape", witness.SHAPES)
def test_every_witness_expression_is_emitted_and_no_quotient_stands_alone(
    target, shape
):
    for expression, places, value in witness.checks(shape):
        sql = witness.statement(target, shape, expression)
        limit = _limit(sql)
        for a, b in witness.quotients(shape, places):
            assert abs(value(Fraction(a), Fraction(b))) < limit, (expression, a, b)
        if target == "mysql" and expression == "a / b":
            zeros = "0" * (shape.places + 1)
            assert f"ROUND((`a` + 0.{zeros}) / `b`, {shape.places})" in sql


def _served(shape, places, keep):
    """The answers of a server that keeps `keep(quotient)` for the ROUND around it."""
    pairs = witness.quotients(shape, places)
    expected, rows = {}, []
    for identity, (a, b) in enumerate(pairs):
        quotient = Fraction(a) / Fraction(b)
        expected[identity] = witness.rounded(quotient, places)
        rows.append((identity, witness.rounded(keep(quotient), places)))
    return expected, rows


@pytest.mark.parametrize("shape", witness.SHAPES[:3])
def test_the_cases_tell_a_server_that_rounds_its_quotient(shape):
    """MySQL keeps whole words of nine decimal places. A quotient cut there is on its side of
    the tie; one that is rounded there can reach the tie, and one more ROUND passes it."""
    places = shape.places
    words = -(-(places + 1) // 9) * 9
    cut = _served(shape, places, lambda q: witness.rounded(q, words, "toward_zero"))
    assert witness.validate("cut", *cut) == len(cut[1])
    near = _served(shape, places, lambda q: witness.rounded(q, words))
    if shape.b[0] > words - places + 1:
        with pytest.raises(ValueError, match="not exact"):
            witness.validate("rounded", *near)


@pytest.mark.parametrize("shape", witness.SHAPES)
def test_every_witness_value_fits_its_column(shape):
    for _, places, _ in witness.checks(shape):
        pairs = [*witness.quotients(shape, places), *witness.absent(shape)]
        for values, (precision, scale) in zip(zip(*pairs, strict=True), shape):
            for value in filter(None, values):
                units = Fraction(value) * 10**scale
                assert units.denominator == 1 and abs(units) < 10**precision


def test_the_cases_are_the_nearest_to_a_tie():
    shape = witness.SHAPES[0]
    for a, b in witness.quotients(shape, shape.places)[:2]:
        unit = Context(prec=60).scaleb(1, shape.places)
        rest = abs(Fraction(a) / Fraction(b)) * Fraction(unit) % 1
        assert abs(rest - Fraction(1, 2)) == Fraction(1, 200 * abs(Fraction(b)))


@pytest.mark.parametrize("digits", witness.AVERAGED)
def test_every_witness_average_fits_its_type(digits):
    shape = witness.Shape(digits, (1, 0))
    for expression, places in witness.averages(shape):
        limit = _limit(witness.statement("postgres", shape, expression, grouped=True))
        groups = [
            [abs(Fraction(value)) for value in group if value is not None]
            for group in witness.groups(digits, places)
        ]
        largest = max(max(group, default=0) for group in groups)
        assert limit / 10 < largest < limit, expression


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_every_witness_ratio_and_key_is_emitted_and_fits_its_type(target):
    for expression, value in witness.ratios():
        limit = _limit(
            witness.statement(target, witness.RATIO, expression, grouped=True)
        )
        for group in witness.ratio_groups():
            a, b = ([Fraction(v) for v in side] for side in zip(*group, strict=True))
            assert value(a, b) < limit, expression
    for shape, expression, pairs, divisor in witness.keys():
        sql = witness.statement(target, shape, expression, keyed=True)
        limit = _limit(sql)
        for a, b in pairs:
            assert Fraction(a) / (divisor or Fraction(b)) < limit, expression
        # MySQL would clamp a key of the digits that its own `/` declares.
        assert target == "postgres" or "GROUP BY\n    CAST(" in sql, sql
