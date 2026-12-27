//! Exact values of constant number expressions (rule L5 of the 2026-12-21 decisions Q1 and Q2 in
//! `docs/decisions.md`): decimal digits and a scale, never a binary fraction. An expression over
//! `Int` and dotted literals has one value, which its context then reads as `Int`, Decimal or
//! binary64.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::cmp::Ordering;

use pietto_ast::ast_nodes::{ConstantQuotient, DecimalLiteral, LiteralValue};
use pyvalue::PyInt;
use pyvalue::decimal::PyDecimal;

use crate::semantic::decimal_quotients::least_places;
use crate::semantic::decimal_rounding::Rounding;

/// The most digits that a value read as a Decimal has (rule L6).
pub const LITERAL_DIGITS: usize = 65;

/// The most digits of a number that Pietto computes, and of each part of its fraction.
const EXACT_DIGITS: usize = 4 * LITERAL_DIGITS;

/// The most digits of the divisor of several constant quotients that a `round` reads as a division,
/// and before the point of their dividend, whose type counts them: every target then holds the
/// product with a sum, an average or another quotient of a `Decimal(12, 2)`. The zeros at the end of
/// the dividend, as of `10800 / 3.141592653589793`, do not count: such a fraction is wide.
const DIVIDED_DIGITS: usize = 17;

/// The most digits before the point of a wide dividend with those zeros: DuckDB then rounds each
/// product with a `Decimal(12, 2)` at up to 6 places.
const WIDE_DIGITS: usize = 21;

/// The most digits of the dividend of such a fraction, which a Decimal has where nothing in the
/// source has more.
const DIVIDEND_DIGITS: usize = 38;

/// The most decimal places, after its leading zeros, of a longer fraction as a `round` reads it: a
/// product of many quotients has the places of them all, and no target has room for those.
const ROUNDED_PLACES: usize = 15;

/// Decimal digits, the least significant first, without leading zeros: none for zero.
type Magnitude = Vec<u8>;

/// One exact value: `digits / 10^places`, below zero where `negative` (which a zero is only as
/// it is written, never as a result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantNumber {
    negative: bool,
    digits: Magnitude,
    places: usize,
    integer: bool,
}

/// One exact value that digits may only round: a dividend and a divisor.
pub type Fraction = (ConstantNumber, ConstantNumber);

/// A constant quotient as the division that a `round` reads.
pub struct Division {
    /// The literals of the magnitudes.
    pub parts: [LiteralValue; 2],
    /// Whether the type of the quotient alone counts more digits before the point than
    /// `DIVIDED_DIGITS`: a product with it has room only as `value * dividend / divisor`.
    pub wide: bool,
}

/// Why a constant expression has no exact value: it stays as written, and its operation reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoValue {
    /// A divisor of zero.
    ZeroDivisor,
    /// More than `EXACT_DIGITS` digits.
    TooLong,
    /// An operator that no number has.
    Operator,
}

fn trimmed(mut digits: Magnitude) -> Magnitude {
    while digits.last() == Some(&0) {
        digits.pop();
    }
    digits
}

fn compared(left: &[u8], right: &[u8]) -> Ordering {
    left.len()
        .cmp(&right.len())
        .then_with(|| left.iter().rev().cmp(right.iter().rev()))
}

/// `digits * 10^zeros`.
fn shifted(digits: &[u8], zeros: usize) -> Magnitude {
    if digits.is_empty() {
        return Vec::new();
    }
    let mut result = vec![0; zeros];
    result.extend(digits);
    result
}

fn sum(left: &[u8], right: &[u8]) -> Magnitude {
    let mut result = Vec::with_capacity(left.len().max(right.len()) + 1);
    let mut carry = 0;
    for index in 0..left.len().max(right.len()) {
        let digit = left.get(index).unwrap_or(&0) + right.get(index).unwrap_or(&0) + carry;
        result.push(digit % 10);
        carry = digit / 10;
    }
    result.push(carry);
    trimmed(result)
}

/// `left - right`, where `right` is no more than `left`.
fn difference(left: &[u8], right: &[u8]) -> Magnitude {
    let mut borrow = 0;
    let result = left.iter().enumerate().map(|(index, digit)| {
        let taken = right.get(index).unwrap_or(&0) + borrow;
        borrow = u8::from(*digit < taken);
        digit + 10 * borrow - taken
    });
    trimmed(result.collect())
}

fn product(left: &[u8], right: &[u8]) -> Magnitude {
    let mut result = Vec::new();
    for (index, digit) in right.iter().enumerate() {
        for _ in 0..*digit {
            result = sum(&result, &shifted(left, index));
        }
    }
    result
}

/// The integer quotient and the remainder of a division by a `divisor` that is not zero.
fn division(dividend: &[u8], divisor: &[u8]) -> (Magnitude, Magnitude) {
    let mut quotient = Vec::with_capacity(dividend.len());
    let mut rest: Magnitude = Vec::new();
    for digit in dividend.iter().rev() {
        rest.insert(0, *digit);
        rest = trimmed(rest);
        let mut times = 0;
        while compared(&rest, divisor).is_ge() {
            rest = difference(&rest, divisor);
            times += 1;
        }
        quotient.insert(0, times);
    }
    (trimmed(quotient), rest)
}

/// `numerator / denominator` of the sign `negative` as an integer, once rounded.
fn neighbour(
    negative: bool,
    numerator: &[u8],
    denominator: &[u8],
    rounding: Rounding,
) -> Magnitude {
    let (quotient, rest) = division(numerator, denominator);
    let half = compared(&sum(&rest, &rest), denominator);
    let odd = quotient.first().is_some_and(|digit| digit % 2 == 1);
    let farther = match rounding {
        Rounding::HalfAwayFromZero => half.is_ge(),
        Rounding::HalfEven => half.is_gt() || half.is_eq() && odd,
        Rounding::TowardZero => false,
        Rounding::AwayFromZero => !rest.is_empty(),
        Rounding::Floor => negative && !rest.is_empty(),
        Rounding::Ceiling => !negative && !rest.is_empty(),
    };
    if farther {
        sum(&quotient, &[1])
    } else {
        quotient
    }
}

/// The binary64 nearest the magnitude of `dividend / divisor`, ties to even.
fn nearest(dividend: &ConstantNumber, divisor: &ConstantNumber) -> Option<f64> {
    let (left, right, _) = dividend.aligned(divisor);
    // Two whole numbers that binary64 holds have the nearest quotient there.
    let held = |digits: &Magnitude| {
        let value =
            (digits.iter().rev()).fold(0_f64, |value, digit| value * 10.0 + f64::from(*digit));
        (digits.len() <= 15).then_some(value)
    };
    if let (Some(left), Some(right)) = (held(&left), held(&right)) {
        return Some(left / right);
    }
    // The quotient is above 10^-zeros, so neither a binary64 near it nor the middle of two has more
    // decimal places than these, and one digit for the rest decides on which side it is.
    let zeros = (right.len() + 1).saturating_sub(left.len());
    let places = 60 + 4 * zeros;
    let (quotient, rest) = division(&shifted(&left, places), &right);
    let digits: String = (quotient.iter().rev())
        .map(|digit| char::from(b'0' + digit))
        .collect();
    let rest = u8::from(!rest.is_empty());
    format!("0{digits}{rest}e-{}", places + 1).parse().ok()
}

/// `dividend / divisor`, two numbers that are not below zero but for the sign of the first, in
/// lowest terms: the divisor is a whole number that does not end with a zero, where the dividend
/// takes the power of ten.
fn lowest(dividend: &ConstantNumber, divisor: &ConstantNumber) -> Fraction {
    let (left, right, _) = dividend.aligned(divisor);
    let (mut common, mut rest) = (left.clone(), right.clone());
    while !rest.is_empty() {
        let next = division(&common, &rest).1;
        common = std::mem::replace(&mut rest, next);
    }
    let [left, right] = [left, right].map(|part| division(&part, &common).0);
    let zeros = right.iter().take_while(|digit| **digit == 0).count();
    let part = |negative, digits, places| ConstantNumber {
        negative,
        digits,
        places,
        integer: places == 0,
    };
    let divisor = right.into_iter().skip(zeros).collect();
    (
        part(dividend.negative, left, zeros),
        part(false, divisor, 0),
    )
}

/// `dividend / divisor`, in lowest terms, as the division that a `round` reads, where a long
/// dividend leaves the zeros at its end to the decimal places of the divisor; None where it is too
/// long for one.
fn short(dividend: &ConstantNumber, divisor: &ConstantNumber) -> Option<Fraction> {
    let digits = dividend.digits.len();
    let whole = digits.saturating_sub(dividend.places);
    let zeros = (dividend.digits.iter().take_while(|digit| **digit == 0)).count();
    if whole.saturating_sub(zeros).max(divisor.digits.len()) > DIVIDED_DIGITS
        || whole > WIDE_DIGITS
        || digits > DIVIDEND_DIGITS
    {
        return None;
    }
    let places = match whole > DIVIDED_DIGITS {
        true => zeros.min(divisor.digits.len().saturating_sub(1)),
        false => 0,
    };
    let dividend = ConstantNumber {
        digits: dividend.digits.iter().skip(places).copied().collect(),
        ..dividend.clone()
    };
    let divisor = ConstantNumber {
        places,
        integer: places == 0,
        ..divisor.clone()
    };
    Some((dividend, divisor))
}

impl ConstantNumber {
    fn new(negative: bool, digits: Magnitude, places: usize, integer: bool) -> Self {
        Self {
            negative: negative && !digits.is_empty(),
            digits,
            places,
            integer,
        }
    }

    /// The value, where it has at most `most` digits.
    fn within(self, most: usize) -> Result<Self, NoValue> {
        match self.precision_scale().0 > most {
            true => Err(NoValue::TooLong),
            false => Ok(self),
        }
    }

    /// The value of a number literal: None for any other literal, for a binary64 one, whose
    /// written digits are gone, and for one of more than `LITERAL_DIGITS` digits.
    #[must_use]
    pub fn literal(value: &LiteralValue) -> Option<Self> {
        Self::read(value)?.within(LITERAL_DIGITS).ok()
    }

    /// The value of a number literal, also of one that Pietto computed with more digits than a
    /// Decimal has.
    #[must_use]
    pub fn read(value: &LiteralValue) -> Option<Self> {
        let (negative, digits, exponent, integer) = match value {
            LiteralValue::Int(int) => {
                let text = int.decimal_unlimited();
                let digits = text.trim_start_matches('-');
                let digits = digits.bytes().map(|digit| digit - b'0').collect();
                (text.starts_with('-'), digits, 0, true)
            }
            LiteralValue::Decimal(number) => {
                let (sign, digits, exponent) = number.as_tuple();
                (sign == 1, digits, exponent, false)
            }
            _ => return None,
        };
        let places = usize::try_from(exponent.checked_neg()?).ok()?;
        let digits = trimmed(digits.into_iter().rev().collect());
        let value = Self::new(negative, digits, places, integer);
        value.within(EXACT_DIGITS).ok()
    }

    /// The value with no zero at the end of its decimal places.
    #[must_use]
    pub fn shortest(&self) -> Self {
        let zeros = self.digits.iter().take(self.places);
        let zeros = match self.digits.is_empty() {
            true => self.places,
            false => zeros.take_while(|digit| **digit == 0).count(),
        };
        Self {
            digits: self.digits.iter().skip(zeros).copied().collect(),
            places: self.places - zeros,
            ..self.clone()
        }
    }

    /// The sign and the literal of the magnitude, as a sign before a literal writes them.
    #[must_use]
    pub fn written(&self) -> Option<(bool, LiteralValue)> {
        let digits: String = self.text();
        let value = if self.integer {
            LiteralValue::Int(PyInt::from_decimal(false, &digits)?)
        } else {
            let exponent = i64::try_from(self.places).ok()?.checked_neg()?;
            LiteralValue::Decimal(PyDecimal::from_tuple(false, &digits, exponent)?.into())
        };
        Some((self.negative, value))
    }

    fn text(&self) -> String {
        if self.digits.is_empty() {
            return "0".to_owned();
        }
        let digits = self.digits.iter().rev();
        digits.map(|digit| char::from(b'0' + digit)).collect()
    }

    /// The smallest `Decimal(precision, scale)` that holds the value with the places it has
    /// (rule L3).
    #[must_use]
    pub fn precision_scale(&self) -> (usize, usize) {
        (self.digits.len().max(self.places).max(1), self.places)
    }

    /// The decimal places that a `round` reads of a fraction which has this value in its own type.
    #[must_use]
    pub fn places_read(&self) -> usize {
        let zeros = self.places.saturating_sub(self.digits.len());
        self.places.min(zeros + ROUNDED_PLACES)
    }

    /// The value of an `Int` expression as a `T` that holds it.
    #[must_use]
    pub fn integer<T: std::str::FromStr>(&self) -> Option<T> {
        let sign = if self.negative { "-" } else { "" };
        let text = self.integer.then(|| format!("{sign}{}", self.text()))?;
        text.parse().ok()
    }

    /// Whether every operand is an `Int`, as the value then is.
    #[must_use]
    pub fn is_integer(&self) -> bool {
        self.integer
    }

    /// The value as a `Decimal(precision, scale)`, which must hold it without rounding: a
    /// trailing zero past `scale` is no digit of it.
    #[must_use]
    pub fn fits(&self, precision: usize, scale: usize) -> bool {
        let zeros = self.digits.iter().take_while(|digit| **digit == 0).count();
        self.digits.is_empty()
            || self.places.saturating_sub(zeros) <= scale
                && self.digits.len() + scale <= precision + self.places
    }

    /// The value written with `places` decimal places; None where that would round it.
    #[must_use]
    pub fn at_scale(&self, places: usize) -> Option<Self> {
        let digits = if places >= self.places {
            shifted(&self.digits, places - self.places)
        } else {
            let dropped = self.places - places;
            if self.digits.iter().take(dropped).any(|digit| *digit != 0) {
                return None;
            }
            self.digits.iter().skip(dropped).copied().collect()
        };
        let value = Self::new(self.negative, digits, places, false);
        value.within(LITERAL_DIGITS).ok()
    }

    /// The value as an `Int`; None where it has a part of one.
    #[must_use]
    pub fn whole(&self) -> Option<Self> {
        let value = self.shortest();
        (value.places == 0).then(|| Self::new(value.negative, value.digits, 0, true))
    }

    /// What the value needs that a `Decimal(precision, scale)` does not hold, and the type to
    /// declare; None where it fits.
    #[must_use]
    pub fn misfit(&self, precision: i64, scale: i64) -> Option<String> {
        let (precision, scale) = (
            usize::try_from(precision).ok()?,
            usize::try_from(scale).ok()?,
        );
        if self.fits(precision, scale) {
            return None;
        }
        let zeros = self.digits.iter().take_while(|digit| **digit == 0).count();
        let places = self.places.saturating_sub(zeros);
        let whole = self.digits.len().saturating_sub(self.places);
        let needs = if places > scale {
            format!("needs {places} decimal places")
        } else {
            format!("needs {whole} integer digits")
        };
        let places = places.max(scale);
        let declared = whole.max(precision.saturating_sub(scale)) + places;
        Some(if declared > LITERAL_DIGITS {
            needs
        } else {
            format!("{needs}; declare Decimal({declared}, {places})")
        })
    }

    /// A dotted zero keeps the sign, which it has as a Float.
    #[must_use]
    pub fn negated(&self) -> Self {
        Self {
            negative: !self.negative && !(self.integer && self.digits.is_empty()),
            ..self.clone()
        }
    }

    /// Both digits at the larger scale.
    fn aligned(&self, other: &Self) -> (Magnitude, Magnitude, usize) {
        let places = self.places.max(other.places);
        (
            shifted(&self.digits, places - self.places),
            shifted(&other.digits, places - other.places),
            places,
        )
    }

    /// `self operator other`: exact for `+`, `-`, `*` and `%`; `/` over two `Int` values truncates
    /// and any other quotient rounds once at its own scale.
    ///
    /// # Errors
    /// The reason that the operation has no value.
    pub fn arithmetic(&self, operator: &str, other: &Self) -> Result<Self, NoValue> {
        self.operated(operator, other)?.within(EXACT_DIGITS)
    }

    /// [`Self::arithmetic`] of any length.
    fn operated(&self, operator: &str, other: &Self) -> Result<Self, NoValue> {
        let integer = self.integer && other.integer;
        let (left, right, places) = self.aligned(other);
        Ok(match operator {
            "+" => {
                let (negative, digits) = if self.negative == other.negative {
                    (self.negative, sum(&left, &right))
                } else if compared(&left, &right).is_ge() {
                    (self.negative, difference(&left, &right))
                } else {
                    (other.negative, difference(&right, &left))
                };
                Self::new(negative, digits, places, integer)
            }
            "-" => self.operated("+", &other.negated())?,
            "*" => Self::new(
                self.negative != other.negative,
                product(&self.digits, &other.digits),
                self.places + other.places,
                integer,
            ),
            "/" | "%" if other.digits.is_empty() => return Err(NoValue::ZeroDivisor),
            "/" if integer => {
                let quotient = division(&left, &right).0;
                Self::new(self.negative != other.negative, quotient, 0, true)
            }
            "/" => {
                let places = i64::try_from(places)
                    .and_then(|places| i32::try_from(least_places(places)))
                    .map_err(|_| NoValue::TooLong)?;
                self.quotient(other, places, Rounding::HalfAwayFromZero)?
            }
            "%" => Self::new(self.negative, division(&left, &right).1, places, integer),
            _ => return Err(NoValue::Operator),
        })
    }

    /// `round(self / other, places)` of the exact quotient, rounded once (rule R); below zero,
    /// `places` round to tens and hundreds.
    ///
    /// # Errors
    /// The reason that the quotient has no value.
    pub fn quotient(&self, other: &Self, places: i32, rounding: Rounding) -> Result<Self, NoValue> {
        if other.digits.is_empty() {
            return Err(NoValue::ZeroDivisor);
        }
        let (left, right, _) = self.aligned(other);
        let shift = usize::try_from(places.unsigned_abs()).unwrap_or(0);
        let negative = self.negative != other.negative;
        let (scale, digits) = if places >= 0 {
            let left = shifted(&left, shift);
            (shift, neighbour(negative, &left, &right, rounding))
        } else {
            let tens = neighbour(negative, &left, &shifted(&right, shift), rounding);
            (0, shifted(&tens, shift))
        };
        Self::new(negative, digits, scale, false).within(EXACT_DIGITS)
    }

    /// Whether the value is below zero, or a zero with that sign.
    #[must_use]
    pub fn is_negative(&self) -> bool {
        self.negative
    }

    /// The value as a fraction.
    #[must_use]
    pub fn over_one(self) -> Fraction {
        let one = Self {
            negative: false,
            digits: vec![1],
            places: 0,
            integer: true,
        };
        (self, one)
    }

    /// `left operator right` as one exact fraction in lowest terms, its divisor above zero; the
    /// quotient of two plain numbers stays as it is written.
    ///
    /// # Errors
    /// `ZeroDivisor`, `Operator`, and `TooLong` for a value too near zero.
    pub fn joined(
        operator: &str,
        (dividend, divisor): &Fraction,
        (other, by): &Fraction,
    ) -> Result<Fraction, NoValue> {
        let times = |left: &Self, right| left.operated("*", right);
        let one = |part: &Self| part.places == 0 && part.digits == [1];
        let written = operator == "/" && one(divisor) && one(by);
        let (dividend, divisor) = match operator {
            "*" => (times(dividend, other)?, times(divisor, by)?),
            "/" if other.digits.is_empty() => return Err(NoValue::ZeroDivisor),
            _ if written => (dividend.clone(), other.clone()),
            "/" => (times(dividend, by)?, times(divisor, other)?),
            _ => {
                let left = times(dividend, by)?;
                let right = times(other, divisor)?;
                (left.operated(operator, &right)?, times(divisor, by)?)
            }
        };
        let (dividend, divisor) = match divisor.negative {
            true => (dividend.negated(), divisor.negated()),
            false => (dividend, divisor),
        };
        if written {
            return Ok((dividend, divisor));
        }
        let (dividend, divisor) = lowest(&dividend, &divisor);
        let digits = [&dividend, &divisor].map(|part| part.digits.len());
        if digits.iter().all(|digits| *digits <= EXACT_DIGITS) {
            return Ok((dividend, divisor));
        }
        // shortcut: a longer fraction keeps half as many digits, far more than any reader rounds
        // it to; keep the whole fraction if a program ever shows the difference.
        let zeros = (digits[1] + dividend.places).saturating_sub(digits[0]);
        let places = EXACT_DIGITS / 2 + zeros;
        let places = i32::try_from(places).map_err(|_| NoValue::TooLong)?;
        let value = dividend.quotient(&divisor, places, Rounding::HalfAwayFromZero)?;
        Ok(value.over_one())
    }

    /// Whether the value is `dividend / divisor` itself, not that number rounded.
    #[must_use]
    pub fn is_exactly(&self, (dividend, divisor): &Fraction) -> bool {
        (self.operated("*", divisor)).is_ok_and(|value| {
            let (left, right, _) = value.aligned(dividend);
            left == right && (value.negative == dividend.negative || left.is_empty())
        })
    }

    /// The literal of the value, at least zero, which rounds the exact `fraction`.
    #[must_use]
    pub fn rounding(&self, (dividend, divisor): &Fraction) -> Option<LiteralValue> {
        let LiteralValue::Decimal(digits) = self.written()?.1 else {
            return None;
        };
        let quotient = ConstantQuotient {
            dividend: dividend.magnitude()?,
            divisor: divisor.magnitude()?,
        };
        let digits = PyDecimal::clone(&digits);
        let binary64 = nearest(dividend, divisor)?;
        Some(LiteralValue::Decimal(DecimalLiteral::rounded(
            digits, quotient, binary64,
        )))
    }

    /// The division of a dividend with a dot by its divisor, whose quotient is that fraction as
    /// Decimals and its nearest binary64 as Floats, also of a product with a wide dividend; None
    /// where they are too long for one.
    #[must_use]
    pub fn divided((dividend, divisor): &Fraction) -> Option<Division> {
        let digits = |part: &Self| part.precision_scale().0;
        if digits(dividend).max(digits(divisor)) > LITERAL_DIGITS {
            return None;
        }
        // A quotient that the source writes is as long as its numbers, and seldom in lowest terms.
        let written = (dividend.clone(), divisor.clone());
        let (dividend, divisor) = &match lowest(dividend, divisor) == written {
            true => short(dividend, divisor)?,
            false => written,
        };
        let whole = dividend.digits.len().saturating_sub(dividend.places);
        let wide = whole + divisor.places > DIVIDED_DIGITS;
        let dividend = &match dividend.integer && (wide || divisor.integer) {
            true => dividend.at_scale(1)?,
            false => dividend.clone(),
        };
        let exact = nearest(dividend, divisor)?;
        let one = Self::new(false, vec![1], 0, true);
        if !wide && nearest(dividend, &one)? / nearest(divisor, &one)? == exact {
            let parts = [dividend.written()?.1, divisor.written()?.1];
            return Some(Division { parts, wide });
        }
        let part = |part: &Self, binary64| {
            let literal = DecimalLiteral::read_as(part.magnitude()?, binary64);
            Some(LiteralValue::Decimal(literal))
        };
        let parts = [part(dividend, exact)?, part(divisor, 1.0)?];
        Some(Division { parts, wide })
    }

    /// The exact fraction that the digits of `literal` round.
    #[must_use]
    pub fn rounded_by(literal: &LiteralValue) -> Option<Fraction> {
        let LiteralValue::Decimal(literal) = literal else {
            return None;
        };
        let quotient = literal.quotient()?;
        let number = |part: &PyDecimal| {
            let value = Self::read(&LiteralValue::Decimal(part.clone().into()))?;
            let integer = value.places == 0;
            Some(Self { integer, ..value })
        };
        Some((number(&quotient.dividend)?, number(&quotient.divisor)?))
    }

    fn magnitude(&self) -> Option<PyDecimal> {
        let exponent = i64::try_from(self.places).ok()?.checked_neg()?;
        PyDecimal::from_tuple(false, &self.text(), exponent)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::semantic::decimal_rounding::ROUNDINGS;

    fn number(text: &str) -> ConstantNumber {
        let (negative, digits) = match text.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, text),
        };
        let value = if digits.contains('.') {
            LiteralValue::Decimal(PyDecimal::from_literal(digits).unwrap().into())
        } else {
            LiteralValue::Int(PyInt::from_decimal(false, digits).unwrap())
        };
        let value = ConstantNumber::literal(&value).unwrap();
        if negative { value.negated() } else { value }
    }

    fn shown(value: Result<ConstantNumber, NoValue>) -> String {
        match value {
            Err(reason) => format!("{reason:?}"),
            Ok(value) => {
                let (negative, literal) = value.written().unwrap();
                let text = match literal {
                    LiteralValue::Int(int) => int.decimal_unlimited(),
                    LiteralValue::Decimal(number) => number.format_f(),
                    _ => unreachable!("a number"),
                };
                format!("{}{text}", if negative { "-" } else { "" })
            }
        }
    }

    /// Kept by hand; the quotients are the exact fractions rounded once at max(12, sa, sb) places.
    #[test]
    fn constant_arithmetic_is_exact() {
        let table = [
            ("0.1", "+", "0.2", "0.3"),
            ("1", "-", "0.05", "0.95"),
            ("0.05", "-", "1", "-0.95"),
            ("-0.5", "+", "0.5", "0.0"),
            ("0.10", "*", "-3", "-0.30"),
            ("99.99", "+", "0.01", "100.00"),
            ("0.0001", "*", "0.0001", "0.00000001"),
            ("7", "/", "2", "3"),
            ("-7", "/", "2", "-3"),
            ("-7", "%", "2", "-1"),
            ("7.5", "%", "-2", "1.5"),
            ("1.0", "/", "3", "0.333333333333"),
            ("2.0", "/", "3", "0.666666666667"),
            ("-1.000", "/", "8", "-0.125000000000"),
            ("1", "/", "0.00000064", "1562500.000000000000"),
            ("1.0", "/", "0.0000000000003", "3333333333333.3333333333333"),
            ("1.0", "/", "0.0", "ZeroDivisor"),
            ("1", "%", "0", "ZeroDivisor"),
            ("1", "^", "1", "Operator"),
        ];
        for (left, operator, right, expected) in table {
            let value = number(left).arithmetic(operator, &number(right));
            assert_eq!(shown(value), expected, "{left} {operator} {right}");
        }
        // A number that Pietto computes may pass the 65 digits of a literal: beside a Float and
        // in a `round` it still has a value.
        let long = number(&"9".repeat(65));
        assert_eq!(
            shown(long.arithmetic("+", &number("1"))),
            format!("1{}", "0".repeat(65))
        );
        let longest = ConstantNumber::new(false, vec![9; 260], 0, true);
        assert_eq!(longest.arithmetic("+", &number("1")), Err(NoValue::TooLong));
    }

    #[test]
    fn a_quotient_inside_round_rounds_once() {
        let (one, eighty) = (number("1.0"), number("81"));
        // 1/81 = 0.0123456790...: 0.012346 at six places, and 0.01235 from there.
        let half = Rounding::HalfAwayFromZero;
        assert_eq!(shown(one.quotient(&eighty, 5, half)), "0.01235");
        // 0.0444445 / 0.1 = 0.444445: rounding 0.44445 again would carry at each step.
        assert_eq!(
            shown(number("0.0444445").quotient(&number("0.1"), 1, half)),
            "0.4"
        );
        for (value, places, expected) in [
            ("2.5", 0, "3"),
            ("-2.5", 0, "-3"),
            ("0.125", 2, "0.13"),
            ("0.5", 3, "0.500"),
            ("150", -2, "200"),
            ("-0.4", 0, "0"),
        ] {
            let (value, one) = number(value).over_one();
            let rounded = value.quotient(&one, places, half);
            assert_eq!(shown(rounded), expected, "{value:?}");
        }
    }

    /// Kept by hand: half_away_from_zero, half_even, toward_zero, away_from_zero, floor, ceiling.
    #[test]
    fn a_constant_is_rounded_by_the_mode() {
        for (value, places, expected) in [
            ("2.5", 0, ["3", "2", "2", "3", "2", "3"]),
            ("-2.5", 0, ["-3", "-2", "-2", "-3", "-3", "-2"]),
            ("3.5", 0, ["4", "4", "3", "4", "3", "4"]),
            ("0.51", 1, ["0.5", "0.5", "0.5", "0.6", "0.5", "0.6"]),
            ("-0.50", 1, ["-0.5"; 6]),
            ("1.0", -1, ["0", "0", "0", "10", "0", "10"]),
        ] {
            for ((name, mode), expected) in ROUNDINGS.into_iter().zip(expected) {
                let (value, one) = number(value).over_one();
                let rounded = value.quotient(&one, places, mode);
                assert_eq!(shown(rounded), expected, "{value:?} {name}");
            }
        }
    }

    #[test]
    fn a_literal_has_the_type_of_its_digits() {
        for (text, expected) in [
            ("0.0001", (4, 4)),
            ("1.50", (3, 2)),
            ("0.10", (2, 2)),
            ("007.50", (3, 2)),
            ("0.0", (1, 1)),
            ("0", (1, 0)),
            ("120", (3, 0)),
        ] {
            assert_eq!(number(text).precision_scale(), expected, "{text}");
        }
        let past = format!("0.{}", "1".repeat(66));
        let past = LiteralValue::Decimal(PyDecimal::from_literal(&past).unwrap().into());
        assert!(ConstantNumber::literal(&past).is_none());
        assert!(ConstantNumber::literal(&LiteralValue::Float(0.5)).is_none());
    }

    #[test]
    fn a_declared_type_holds_a_value_only_exactly() {
        for (text, precision, scale, expected) in [
            ("0.0001", 5, 4, true),
            ("0.00015", 5, 4, false),
            ("0.00015", 6, 5, true),
            ("0.00010", 5, 4, true),
            ("9.9999", 5, 4, true),
            ("10", 5, 4, false),
            ("100", 3, 0, true),
            ("0.0000", 1, 0, true),
        ] {
            assert_eq!(number(text).fits(precision, scale), expected, "{text}");
        }
    }

    #[test]
    fn a_quotient_converts_to_the_nearest_binary64() {
        for (dividend, divisor, expected) in [
            ("5.0", "9", 5.0 / 9.0),
            ("0.1", "0.3", 1.0 / 3.0),
            ("1.0", "2", 0.5),
            ("0.0", "3", 0.0),
            ("1000000000000000.0", "3000000000000000", 1.0 / 3.0),
            // 2^53 + 1 is a tie; a little more is not.
            ("9007199254740993.0", "1", 9_007_199_254_740_992.0),
            ("9007199254740993.0001", "1", 9_007_199_254_740_994.0),
        ] {
            let value = nearest(&number(dividend), &number(divisor));
            assert_eq!(value, Some(expected), "{dividend} / {divisor}");
        }
        let small = format!("0.{}1", "0".repeat(63));
        let value = nearest(&number(&small), &number(&"9".repeat(65)));
        assert_eq!(value, Some(1e-129), "{small}");
    }

    #[test]
    fn a_fraction_keeps_what_the_digits_round() {
        let of = |dividend, divisor| (number(dividend), number(divisor));
        let half = || number("0.5").over_one();
        for (operator, left, right, expected) in [
            ("+", of("1.0", "3"), of("2.0", "7"), "13 / 21"),
            ("-", half(), of("1.0", "3"), "1 / 6"),
            ("*", of("1.0", "3"), half(), "1 / 6"),
            ("/", half(), of("-1.0", "3"), "-3 / 2"),
            ("%", of("-7.0", "3"), of("1.0", "2"), "-1 / 3"),
            (
                "+",
                of("0.0425", "365"),
                of("0.0426", "365"),
                "0.0851 / 365",
            ),
            (
                "+",
                of("100.0", "1.05"),
                of("100.0", "1.1025"),
                "82000 / 441",
            ),
            // One quotient of two numbers stays as the source writes it.
            (
                "/",
                number("0.0425").over_one(),
                number("365").over_one(),
                "0.0425 / 365",
            ),
            (
                "/",
                number("6.3").over_one(),
                number("-2.7").over_one(),
                "-6.3 / 2.7",
            ),
        ] {
            let (dividend, divisor) = ConstantNumber::joined(operator, &left, &right).unwrap();
            let found = format!("{} / {}", shown(Ok(dividend)), shown(Ok(divisor)));
            assert_eq!(found, expected, "{operator}");
        }
        assert!(number("0.500000").is_exactly(&of("1.0", "2")));
        assert!(!number("0.333333").is_exactly(&of("1.0", "3")));
        let literal = number("0.333333").rounding(&of("1.0", "3")).unwrap();
        assert_eq!(literal.binary64(), Some(1.0 / 3.0));
        assert_eq!(ConstantNumber::rounded_by(&literal), Some(of("1.0", "3")));
    }

    #[test]
    fn a_fraction_past_every_limit_keeps_its_nearest_binary64() {
        // 1/10007 + 1/10009 + ...: divisors with no common factor pass 260 digits again and again.
        let mut sum = number("0.0").over_one();
        let mut nearest_sum = 0.0;
        let primes = (10_007_u32..).step_by(2).filter(|n| {
            (3_u32..)
                .step_by(2)
                .take_while(|d| d * d <= *n)
                .all(|d| n % d != 0)
        });
        for prime in primes.take(300) {
            let term = (number("1.0"), number(&prime.to_string()));
            sum = ConstantNumber::joined("+", &sum, &term).unwrap();
            assert!(sum.0.digits.len().max(sum.1.digits.len()) <= EXACT_DIGITS);
            nearest_sum += 1.0 / f64::from(prime);
        }
        let value = nearest(&sum.0, &sum.1).unwrap();
        assert!((value - nearest_sum).abs() < 1e-14, "{value} {nearest_sum}");
    }

    #[test]
    fn the_parts_of_a_quotient_divide_to_its_nearest_binary64() {
        for (dividend, divisor, floats) in [
            ("5.0", "9", [5.0, 9.0]),
            ("6.3", "2.7", [7.0 / 3.0, 1.0]),
            ("3.5", "4.9", [5.0 / 7.0, 1.0]),
        ] {
            let fraction = (number(dividend), number(divisor));
            let parts = ConstantNumber::divided(&fraction).unwrap().parts;
            let read = parts.map(|part| part.typed("Float").binary64().unwrap());
            assert_eq!(read, floats, "{dividend} / {divisor}");
        }
        assert_ne!(6.3 / 2.7, 7.0 / 3.0);
        let (seventeen, zeros) = ("7".repeat(17), "0".repeat(4));
        for (dividend, divisor, short) in [
            ("1", "7".repeat(17), true),
            ("1", "7".repeat(18), false),
            ("1.0", "7".repeat(18), true),
            (&seventeen, "10".to_owned(), true),
            (&format!("{seventeen}7"), "17".to_owned(), false),
            // The zeros at its end do not count, as in 180 / 3.141592653589793.
            (&format!("{seventeen}{zeros}"), "17".to_owned(), true),
            (&format!("{seventeen}{zeros}0"), "17".to_owned(), false),
            (&format!("0.{}", "7".repeat(38)), "17".to_owned(), true),
            (&format!("0.{}", "7".repeat(39)), "17".to_owned(), false),
        ] {
            let found = ConstantNumber::divided(&(number(dividend), number(&divisor)));
            assert_eq!(found.is_some(), short, "{dividend} / {divisor}");
        }
        // A fraction past 260 digits is one number of 130 over 1, also where it ends in a 5.
        let cut = ConstantNumber::new(false, vec![5; 130], 130, false).over_one();
        assert!(ConstantNumber::divided(&cut).is_none());
    }

    #[test]
    fn a_round_reads_fifteen_places_after_the_leading_zeros() {
        for (value, places) in [
            ("0.481017098091", 12),
            ("6366.70701949370749583557200", 15),
            ("0.99999999999999999999", 15),
            ("0.00412345678901234567890123", 17),
            ("0.000", 3),
        ] {
            assert_eq!(number(value).places_read(), places, "{value}");
        }
    }

    #[test]
    fn a_long_dividend_leaves_its_zeros_to_the_divisor() {
        let (pi, e) = ("3.141592653589793", "2.718281828459045");
        for (dividend, divisor, expected, wide) in [
            ("180", pi, ["180.0", pi], true),
            ("3600", e, ["7200.0", "5.43656365691809"], true),
            ("1", pi, ["1000000000000000.0", "3141592653589793"], false),
            ("1.0", "1.05", ["20.0", "21"], false),
        ] {
            let one = || number("1").over_one();
            let fraction = (number(dividend), number(divisor));
            let fraction = ConstantNumber::joined("*", &fraction, &one()).unwrap();
            let found = ConstantNumber::divided(&fraction).unwrap();
            // A `Float` beside a wide dividend is multiplied by the nearest binary64 alone.
            let read = found
                .parts
                .clone()
                .map(|part| part.typed("Float").binary64());
            let exact = nearest(&fraction.0, &fraction.1);
            assert!(!wide || read == [exact, Some(1.0)], "{read:?}");
            let read = (found.parts).map(|part| shown(Ok(ConstantNumber::read(&part).unwrap())));
            assert_eq!(read, expected, "{dividend} / {divisor}");
            assert_eq!(found.wide, wide, "{dividend} / {divisor}");
        }
    }
}
