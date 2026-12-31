//! The digits of exact Decimal quotients, remainders and averages, rounded once (rules T7 to T10
//! and R of the 2026-12-21 decision Q2 in `docs/decisions.md`). The verifier and the replay each
//! keep their own copy, as for `decimal_types`.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::decimal_rounding::Rounding;
use super::decimal_types::{self, Computed, DecimalType, TooFine, capped};

/// The fewest decimal places of a quotient or an average that no `round` stands around.
const LEAST_PLACES: i64 = 12;

/// An exact quotient before its one rounding: less than `10^integer`, and written as a fraction
/// whose dividend has `finer` more decimal places than its divisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quotient {
    integer: i64,
    finer: i64,
    /// The widest operand, which can raise the cap (T3).
    widest: DecimalType,
}

/// T7: `dividend / divisor`.
#[must_use]
pub fn quotient(dividend: DecimalType, divisor: DecimalType) -> Quotient {
    Quotient {
        integer: dividend.precision - dividend.scale + divisor.scale,
        finer: dividend.scale - divisor.scale,
        widest: dividend.max(divisor),
    }
}

/// T9: the average of values of the type `value`, which none of them exceeds.
#[must_use]
pub fn mean(value: DecimalType) -> Quotient {
    Quotient {
        integer: value.precision - value.scale,
        finer: value.scale,
        widest: value,
    }
}

/// What one value is to the search for a quotient (R).
#[derive(Debug, Clone)]
pub enum Part<V> {
    /// `a / b` with a Decimal operand.
    Quotient(V, V),
    /// `avg(x)` of a Decimal.
    Average(V),
    /// `a * b`, `a + b`, `a - b` and a sign, of Decimals.
    Times(V, V),
    Plus(V, V),
    Minus(V, V),
    Negated(V),
    Signed(V),
    /// A value of its own: a name, a literal, `round(...)`, an aggregate other than `avg`.
    Whole,
    /// A value of its own that holds a quotient, which is rounded already.
    Rounded,
    /// Any other operation over these values.
    Of(Vec<V>),
}

/// The one quotient, average or plain value that a `round` reads as an exact fraction, and what
/// it does with it, from the inside out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fraction<V> {
    pub core: Core<V>,
    pub steps: Vec<Step<V>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Core<V> {
    Quotient(V, V),
    Average(V),
    /// A value that holds no quotient.
    Value(V),
}

/// One operation on a fraction, with a value that holds no quotient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step<V> {
    Times(V),
    Plus(V),
    /// The fraction `-` the value.
    Minus(V),
    /// The value `-` the fraction.
    From(V),
    Negated,
}

/// How many quotients and averages `value` holds outside a `round`, which are rounded where they
/// are written unless one `round` takes them: 2 stands for any larger number.
pub fn quotients<V>(value: &V, part: &impl Fn(&V) -> Part<V>) -> usize {
    let (own, parts) = match part(value) {
        Part::Quotient(left, right) => (1, vec![left, right]),
        Part::Average(_) | Part::Rounded => (1, Vec::new()),
        Part::Times(left, right) | Part::Plus(left, right) | Part::Minus(left, right) => {
            (0, vec![left, right])
        }
        Part::Negated(value) | Part::Signed(value) => (0, vec![value]),
        Part::Whole => (0, Vec::new()),
        Part::Of(values) => (0, values),
    };
    let held: usize = parts.iter().map(|value| quotients(value, part)).sum();
    (own + held).min(2)
}

/// R: `value` as one exact fraction: a quotient or an average whose operands hold none, joined
/// by signs, `+`, `-` and `*` to values that hold none. Any other value is its own core, and a
/// quotient in it is rounded where it is written.
pub fn fraction<V: Clone>(value: V, part: &impl Fn(&V) -> Part<V>) -> Fraction<V> {
    let one = (quotients(&value, part) != 0).then(|| one_fraction(value.clone(), part));
    one.flatten().unwrap_or(Fraction {
        core: Core::Value(value),
        steps: Vec::new(),
    })
}

/// `fraction` of a value that holds a quotient; None where it is not one fraction.
fn one_fraction<V>(value: V, part: &impl Fn(&V) -> Part<V>) -> Option<Fraction<V>> {
    let core = |core| {
        Some(Fraction {
            core,
            steps: Vec::new(),
        })
    };
    let step = |inner: V, step: Option<Step<V>>| {
        let mut found = one_fraction(inner, part)?;
        found.steps.extend(step);
        Some(found)
    };
    let holds = |value: &V| quotients(value, part) != 0;
    match part(&value) {
        Part::Quotient(left, right) if !holds(&left) && !holds(&right) => {
            core(Core::Quotient(left, right))
        }
        Part::Average(argument) => core(Core::Average(argument)),
        Part::Negated(value) => step(value, Some(Step::Negated)),
        Part::Signed(value) => step(value, None),
        Part::Times(left, right) if !holds(&right) => step(left, Some(Step::Times(right))),
        Part::Times(left, right) if !holds(&left) => step(right, Some(Step::Times(left))),
        Part::Plus(left, right) if !holds(&right) => step(left, Some(Step::Plus(right))),
        Part::Plus(left, right) if !holds(&left) => step(right, Some(Step::Plus(left))),
        Part::Minus(left, right) if !holds(&right) => step(left, Some(Step::Minus(right))),
        Part::Minus(left, right) if !holds(&left) => step(right, Some(Step::From(left))),
        _ => None,
    }
}

impl<V> Fraction<V> {
    /// Whether this is one quotient or average and not a plain value.
    #[must_use]
    pub fn divides(&self) -> bool {
        !matches!(self.core, Core::Value(_))
    }

    /// The same fraction over what `read` makes of each of its values.
    pub fn read<W, E>(&self, mut read: impl FnMut(&V) -> Result<W, E>) -> Result<Fraction<W>, E> {
        let core = match &self.core {
            Core::Quotient(left, right) => Core::Quotient(read(left)?, read(right)?),
            Core::Average(value) => Core::Average(read(value)?),
            Core::Value(value) => Core::Value(read(value)?),
        };
        let steps = self.steps.iter().map(|step| step.read(&mut read));
        Ok(Fraction {
            core,
            steps: steps.collect::<Result<_, _>>()?,
        })
    }
}

impl<V> Step<V> {
    pub fn value(&self) -> Option<&V> {
        match self {
            Self::Times(value) | Self::Plus(value) | Self::Minus(value) | Self::From(value) => {
                Some(value)
            }
            Self::Negated => None,
        }
    }

    /// The same step with what `read` makes of its value.
    pub fn read<W, E>(&self, read: impl FnOnce(&V) -> Result<W, E>) -> Result<Step<W>, E> {
        Ok(match self {
            Self::Times(value) => Step::Times(read(value)?),
            Self::Plus(value) => Step::Plus(read(value)?),
            Self::Minus(value) => Step::Minus(read(value)?),
            Self::From(value) => Step::From(read(value)?),
            Self::Negated => Step::Negated,
        })
    }
}

impl Fraction<DecimalType> {
    /// The type of the fraction after its one rounding.
    pub fn at(&self, places: i64, rounding: Rounding) -> Result<Computed, TooFine> {
        let core = match self.core {
            Core::Quotient(dividend, divisor) => quotient(dividend, divisor),
            Core::Average(value) | Core::Value(value) => mean(value),
        };
        let steps = self.steps.iter().fold(core, |value, step| match step {
            Step::Times(by) => value.times(*by),
            Step::Plus(by) | Step::Minus(by) | Step::From(by) => value.plus(*by),
            Step::Negated => value,
        });
        steps.at(places, rounding)
    }
}

/// The type of a quotient or an average that no `round` takes: T7, T9.
pub fn unrounded(core: Core<DecimalType>) -> Result<Computed, TooFine> {
    let places = default_places(&core);
    let steps = Vec::new();
    Fraction { core, steps }.at(places, Rounding::HalfAwayFromZero)
}

/// `places` as the second argument of `round` admits them.
#[must_use]
pub fn round_places(places: i128) -> Option<i64> {
    i64::try_from(places)
        .ok()
        .filter(|places| (-30..=30).contains(places))
}

/// The places at which a quotient (T7) or an average (T9) is rounded where no `round` stands
/// around it: those of its operands, and at least 12.
#[must_use]
pub fn default_places(core: &Core<DecimalType>) -> i64 {
    let scale = match core {
        Core::Quotient(dividend, divisor) => dividend.scale.max(divisor.scale),
        Core::Average(value) | Core::Value(value) => value.scale,
    };
    least_places(scale)
}

/// Those places for operands of at most `scale` places.
#[must_use]
pub fn least_places(scale: i64) -> i64 {
    scale.max(LEAST_PLACES)
}

impl Quotient {
    /// R: this quotient `*` a value without one.
    #[must_use]
    pub fn times(self, value: DecimalType) -> Self {
        Self {
            integer: self.integer + value.precision - value.scale,
            finer: self.finer + value.scale,
            widest: self.widest.max(value),
        }
    }

    /// R: this quotient `+` or `-` a value without one, in either order.
    #[must_use]
    pub fn plus(self, value: DecimalType) -> Self {
        Self {
            integer: self.integer.max(value.precision - value.scale) + 1,
            finer: self.finer.max(value.scale),
            widest: self.widest.max(value),
        }
    }

    /// The type after the one rounding at `places`, with one more integer digit where that can
    /// carry. A mode that can leave zero for the next power of ten needs the digits of that power:
    /// `round(5, -3, "ceiling")` is 1000.
    pub fn at(self, places: i64, rounding: Rounding) -> Result<Computed, TooFine> {
        let integer = match rounding {
            Rounding::AwayFromZero | Rounding::Floor | Rounding::Ceiling => {
                self.integer.max(-places)
            }
            Rounding::HalfAwayFromZero | Rounding::HalfEven | Rounding::TowardZero => self.integer,
        };
        let carry = i64::from(places < self.finer);
        capped(integer + carry, places.max(0), &[self.widest])
    }
}

/// The type of `left operator right` for `+`, `-`, `*`, `/` and `%`; None for another operator.
#[must_use]
pub fn arithmetic(
    operator: &str,
    left: DecimalType,
    right: DecimalType,
) -> Option<Result<Computed, TooFine>> {
    match operator {
        "/" => Some(unrounded(Core::Quotient(left, right))),
        "%" => Some(remainder(left, right)),
        _ => decimal_types::arithmetic(operator, left, right),
    }
}

/// T8: `dividend % divisor`, smaller than either operand allows.
pub fn remainder(dividend: DecimalType, divisor: DecimalType) -> Result<Computed, TooFine> {
    let whole = |value: DecimalType| value.precision - value.scale;
    capped(
        whole(dividend).min(whole(divisor)),
        dividend.scale.max(divisor.scale),
        &[dividend, divisor],
    )
}

#[cfg(test)]
mod tests {
    use super::super::decimal_types::INT;
    use super::*;

    const MONEY: DecimalType = digits(12, 2);

    const fn digits(precision: i64, scale: i64) -> DecimalType {
        DecimalType { precision, scale }
    }

    fn shown(result: Result<Computed, TooFine>) -> (i64, i64, bool) {
        match result {
            Ok(Computed { digits, checked }) => (digits.precision, digits.scale, checked),
            Err(TooFine { scale, most }) => (-scale, -most, false),
        }
    }

    fn unrounded(dividend: DecimalType, divisor: DecimalType) -> (i64, i64, bool) {
        shown(super::unrounded(Core::Quotient(dividend, divisor)))
    }

    #[test]
    fn a_quotient_keeps_the_places_of_its_operands_and_at_least_twelve() {
        assert_eq!(unrounded(MONEY, MONEY), (24, 12, false));
        assert_eq!(unrounded(MONEY, INT), (22, 12, false));
        assert_eq!(unrounded(INT, MONEY), (33, 12, false));
        assert_eq!(unrounded(digits(18, 4), digits(18, 4)), (30, 12, false));
        assert_eq!(unrounded(digits(38, 10), digits(38, 10)), (38, 12, true));
        assert_eq!(unrounded(digits(38, 36), MONEY), (38, 36, true));
        assert_eq!(unrounded(digits(50, 36), MONEY), (50, 36, true));
        // A chain of divisions stays at 12 places.
        assert_eq!(unrounded(digits(24, 12), MONEY), (26, 12, false));
        for scale in 0..=38 {
            let fine = digits(38, scale);
            for (dividend, divisor) in [(fine, MONEY), (MONEY, fine), (fine, fine)] {
                assert_eq!(unrounded(dividend, divisor).1, scale.max(12));
            }
        }
    }

    #[test]
    fn an_average_has_the_integer_digits_of_its_argument() {
        let average = |value| shown(super::unrounded(Core::Average(value)));
        assert_eq!(average(MONEY), (22, 12, false));
        assert_eq!(average(digits(38, 0)), (38, 12, true));
        assert_eq!(average(digits(38, 37)), (38, 37, false));
        let cents = mean(MONEY).at(2, Rounding::HalfAwayFromZero);
        assert_eq!(shown(cents), (12, 2, false));
    }

    #[test]
    fn a_percentage_is_one_rounding() {
        let percent = |divisor| {
            let value = quotient(MONEY, divisor).times(digits(3, 0));
            shown(value.at(1, Rounding::HalfAwayFromZero))
        };
        assert_eq!(percent(MONEY), (16, 1, false));
        // 99.96 * 100 / 1 can carry at one place.
        assert_eq!(percent(INT), (15, 1, false));
        let shifted = quotient(MONEY, MONEY).plus(MONEY);
        assert_eq!(
            shown(shifted.at(2, Rounding::HalfAwayFromZero)),
            (15, 2, false)
        );
    }

    /// `q(a, b)`, `m(x)`, `+`, `-`, `*`, `n(x)`, `r(x)` and `f(x)` over names, in prefix form.
    fn part(text: &&'static str) -> Part<&'static str> {
        let Some((head, rest)) = text.split_once('(') else {
            return Part::Whole;
        };
        let rest = &rest[..rest.len() - 1];
        let mut depth = 0;
        let comma = rest.find(|c| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            depth == 0 && c == ','
        });
        let pair = || comma.map(|at| (&rest[..at], &rest[at + 1..]));
        match (head, pair()) {
            ("q", Some((left, right))) => Part::Quotient(left, right),
            ("*", Some((left, right))) => Part::Times(left, right),
            ("+", Some((left, right))) => Part::Plus(left, right),
            ("-", Some((left, right))) => Part::Minus(left, right),
            ("m", _) => Part::Average(rest),
            ("n", _) => Part::Negated(rest),
            ("r", _) => Part::Whole,
            _ => Part::Of(vec![rest]),
        }
    }

    #[test]
    fn one_quotient_beside_values_without_one_is_one_fraction() {
        let read = |text| {
            let found = fraction(text, &part);
            (found.core, found.steps)
        };
        let steps = vec![Step::Times("c")];
        assert_eq!(read("*(q(a,b),c)"), (Core::Quotient("a", "b"), steps));
        let steps = vec![Step::Plus("d"), Step::Negated, Step::From("c")];
        assert_eq!(read("-(c,n(+(d,m(x))))"), (Core::Average("x"), steps));
        // A rounded quotient is a value.
        let steps = vec![Step::Plus("r(q(c,d))")];
        assert_eq!(
            read("+(q(a,b),r(q(c,d)))"),
            (Core::Quotient("a", "b"), steps)
        );
        for whole in [
            "f(a)",
            "q(q(a,b),c)",
            "+(q(a,b),q(c,d))",
            "*(q(a,b),f(q(c,d)))",
            "f(q(a,b))",
        ] {
            assert_eq!(read(whole), (Core::Value(whole), Vec::new()));
        }
        assert_eq!(quotients(&"q(q(q(a,b),c),d)", &part), 2);
        assert_eq!(quotients(&"r(q(a,b))", &part), 0);
    }

    #[test]
    fn a_rounded_value_can_carry_only_where_a_place_is_dropped() {
        let at = |(precision, scale), places| {
            shown(mean(digits(precision, scale)).at(places, Rounding::HalfAwayFromZero))
        };
        assert_eq!(at((12, 2), 0), (11, 0, false));
        assert_eq!(at((12, 2), 1), (12, 1, false));
        assert_eq!(at((12, 2), 2), (12, 2, false));
        assert_eq!(at((12, 2), 4), (14, 4, false));
        assert_eq!(at((12, 2), -3), (11, 0, false));
        assert_eq!(at((38, 2), 4), (38, 4, true));
        assert_eq!(at((2, 2), 0), (1, 0, false));
    }

    #[test]
    fn a_directed_mode_holds_the_next_power_of_ten() {
        let at = |mode| shown(mean(digits(1, 0)).at(-3, mode));
        assert_eq!(at(Rounding::HalfEven), (2, 0, false));
        assert_eq!(at(Rounding::TowardZero), (2, 0, false));
        for mode in [Rounding::AwayFromZero, Rounding::Floor, Rounding::Ceiling] {
            assert_eq!(at(mode), (4, 0, false));
        }
    }

    #[test]
    fn a_remainder_is_no_wider_than_either_operand() {
        assert_eq!(shown(remainder(MONEY, digits(4, 2))), (4, 2, false));
        assert_eq!(shown(remainder(MONEY, INT)), (12, 2, false));
        assert_eq!(
            shown(remainder(digits(5, 0), digits(10, 6))),
            (10, 6, false)
        );
        assert_eq!(shown(remainder(digits(4, 4), INT)), (4, 4, false));
    }
}
