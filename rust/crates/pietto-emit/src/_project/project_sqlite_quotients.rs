//! The SQL texts of `Decimal` quotients, averages, roundings and quantiles in a SQLite project.
//!
//! A quotient has at least 12 decimal places, so one INTEGER of its last place would hold no value
//! above 9.2 million. It stands as two: the whole part and the places, each signed as the value,
//! in one text of a fixed width ([`Held::Pair`]). Such texts compare as their values do, so a
//! comparison, a key, `MIN`, `MAX` and `DISTINCT` read them as they are.
//!
//! A text names its operands in an inner `SELECT` without a table and computes outwards. SQLite
//! turns an INTEGER result past signed 64 bits into a REAL, and each further operation on it gives
//! a REAL too, so the outermost test of the whole part finds it. A `%` alone does not: beside each
//! one stands the `/` of the same dividend.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_semantic::semantic::decimal_quotients::Step;
use pietto_semantic::semantic::decimal_rounding::Rounding;

use super::project_sqlite_decimals::{DECIMAL_OVERFLOW, DIGITS, LIMB, most, power, units_text};

/// The JSON path that a zero divisor of a `Decimal` evaluates.
const DECIMAL_ZERO_DIVISOR: &str = "Pietto Decimal division by zero";
/// The JSON paths of a zero divisor and of a value past its range.
pub type Failures = [&'static str; 2];
pub const DECIMAL_FAILURES: Failures = [DECIMAL_ZERO_DIVISOR, DECIMAL_OVERFLOW];

/// Added to a whole part, which makes it a number of 19 digits, as 5 * 10^s makes one of s + 1
/// digits of the places.
const BIAS: i64 = 5_000_000_000_000_000_000;
/// The largest whole part of a pair.
const WHOLE: i64 = 4_000_000_000_000_000_000;
/// The digits of a biased whole part.
const WIDTH: usize = 19;
/// The most characters of an INTEGER.
const INTEGER: usize = 20;
/// The decimal places at which a quotient reads a pair.
const PAIR: u32 = 12;

/// How an exact number stands in the SQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Held {
    /// One INTEGER: the value * 10^places.
    Units(u32),
    /// The whole part and this many decimal places in one text.
    Pair(u32),
}

impl Held {
    #[must_use]
    pub fn scale(self) -> u32 {
        match self {
            Self::Units(scale) | Self::Pair(scale) => scale,
        }
    }

    #[must_use]
    pub fn pair(self) -> bool {
        matches!(self, Self::Pair(_))
    }

    /// `name`, a column that holds such a value, as one INTEGER.
    fn units(self, name: &str) -> String {
        match self {
            Self::Units(_) => name.to_owned(),
            Self::Pair(scale) => {
                let (whole, places) = self.parts(name, scale);
                format!("({whole}) * {} + ({places})", power(scale))
            }
        }
    }

    /// The whole part and the places, at `scale` of them, of `name`.
    fn parts(self, name: &str, scale: u32) -> (String, String) {
        let up = match scale.saturating_sub(self.scale()) {
            0 => String::new(),
            more => format!(" * {}", power(more)),
        };
        match self {
            Self::Units(0) => (name.to_owned(), "0".to_owned()),
            Self::Units(own) => {
                let one = power(own);
                (format!("{name} / {one}"), format!("{name} % {one}{up}"))
            }
            Self::Pair(own) => {
                let places = format!(
                    "SUBSTR({name}, {}) - {}",
                    WIDTH + 1,
                    5 * i128::from(power(own))
                );
                (
                    format!("SUBSTR({name}, 1, {WIDTH}) - {BIAS}"),
                    if up.is_empty() {
                        places
                    } else {
                        format!("({places}){up}")
                    },
                )
            }
        }
    }
}

/// What the text of a recipe gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gives {
    /// The value as [`Recipe::held`] says.
    Value,
    /// The canonical decimal text with this many places, at least those of the value.
    Text(u32),
}

/// What the reader of a value takes it as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum To {
    Pair(u32),
    /// The nearest binary64, ties to even.
    Real,
}

/// The one rounding of an exact value: a pair of `places` decimal places, or the units of a value
/// with `places`, which below 0 rounds to tens and hundreds and gives a whole number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rounded {
    pub places: i64,
    pub rounding: Rounding,
    pub pair: bool,
    pub failures: Failures,
}

impl Rounded {
    fn scale(self) -> u32 {
        u32::try_from(self.places).unwrap_or(0)
    }

    fn held(self) -> Held {
        match self.pair {
            true => Held::Pair(self.scale()),
            false => Held::Units(self.scale()),
        }
    }
}

/// One computation over exact numbers.
#[derive(Debug, Clone, PartialEq)]
pub enum Recipe {
    /// A number literal as a pair: its text.
    Constant(String),
    /// A value as its reader takes it.
    Lift(Held, To),
    /// `a / b`, then each step, where `digits` are the most that the units of `b` have.
    Quotient {
        dividend: Held,
        divisor: Held,
        digits: i64,
        steps: Vec<Step<Held>>,
        to: Rounded,
    },
    /// The average of a group or a frame of such values, then each step.
    Mean {
        value: Held,
        steps: Vec<Step<Held>>,
        to: Rounded,
    },
    /// The average that this [`Recipe::Mean`] gives, and behind it what it reads, as a JSON array:
    /// the totals and the count that a `round` in a later SELECT takes ([`handed`]).
    Handed(Box<Self>),
    /// The sum of pairs.
    Sum(u32),
    Round(Held, Rounded),
    Remainder(Held, Held),
    Product(Held, Held),
    Add {
        left: Held,
        right: Held,
        minus: bool,
    },
    Negated(u32),
    Abs(u32),
    Sign(u32),
    /// `Decimal(x, precision, scale)` of or as a pair, which never rounds.
    Fit {
        value: Held,
        precision: i64,
        scale: u32,
    },
    /// The value at `numerator` / 10^`places` of the sorted values, as a `pair` or units.
    Quantile {
        value: Held,
        numerator: i64,
        places: u32,
        pair: bool,
    },
}

/// What a text of a recipe reads at one of its [`mark`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    /// The operand of this number.
    Operand(usize),
    /// The sum of a part of each value of the first operand, an aggregate or a window: the text
    /// around the value, which stands at `mark(0)`.
    Sum(String),
    /// How many values it has.
    Count,
    /// All its values in order, joined, each in the text around it, which has one width.
    Sorted(String),
}

/// The place of the read numbered `at` in a text.
#[must_use]
pub fn mark(at: usize) -> char {
    u32::try_from(at)
        .ok()
        .and_then(|at| char::from_u32(0xE000 + at))
        .unwrap_or('\u{F8FF}')
}

/// The number of the read that stands at `mark`.
#[must_use]
pub fn marked(mark: char) -> Option<usize> {
    let at = u32::from(mark).checked_sub(0xE000)?;
    (at < 0x1900).then_some(at as usize)
}

/// A `SELECT` over another. SQLite writes no subquery with an OFFSET into its reader, which would
/// compute each value once for each of its reads.
fn select(columns: &str, from: &str) -> String {
    format!("(SELECT {columns} FROM {from} LIMIT 1 OFFSET 0)")
}

/// The reads under `names`.
fn operands<'n>(names: impl IntoIterator<Item = &'n str>) -> String {
    let named: Vec<_> = (names.into_iter().enumerate())
        .map(|(at, name)| format!("{} AS {name}", mark(at)))
        .collect();
    format!("(SELECT {})", named.join(", "))
}

/// `value` where `holds`. Elsewhere a path that fails, or NULL where `computed` is NULL.
fn checked(
    holds: &str,
    value: &str,
    computed: &str,
    zero: Option<&str>,
    [divided, passed]: Failures,
) -> String {
    let zero = zero.map_or_else(String::new, |zero| format!("WHEN {zero} THEN '{divided}' "));
    format!(
        "CASE WHEN {holds} THEN {value} ELSE json_extract('{{}}', \
         CASE {zero}WHEN {computed} IS NOT NULL THEN '{passed}' END) END"
    )
}

/// The pair of the whole part `whole` and the places `places`.
fn key(whole: &str, places: &str, scale: u32) -> String {
    format!(
        "({BIAS} + {whole}) || ({} + {places})",
        5 * i128::from(power(scale))
    )
}

/// The decimal text of the pair `w`, `f` with `scale` places.
fn pair_text(scale: u32) -> String {
    let one = power(scale);
    let places = match scale {
        0 => String::new(),
        _ => format!(" || '.' || SUBSTR(ABS(f) + {one}, 2)"),
    };
    format!("SUBSTR('-', 1, w < 0 OR f < 0) || ABS(w){places}")
}

/// What follows the digits of a value of `scale` places to show `shown` of them.
#[must_use]
pub fn zeros(scale: u32, shown: u32) -> String {
    let more = "0".repeat(shown.saturating_sub(scale) as usize);
    match scale {
        0 if !more.is_empty() => format!(".{more}"),
        _ => more,
    }
}

/// The SQL of `text`, a value of `scale` places, with those zeros.
#[must_use]
pub fn padded(text: String, scale: u32, shown: u32) -> String {
    match zeros(scale, shown) {
        zeros if zeros.is_empty() => text,
        zeros => format!("{text} || '{zeros}'"),
    }
}

/// The nearest binary64 of the pair `w`, `f`. SQLite reads a decimal of at most 19 digits right. A
/// longer one is above 8, so its half places between two binary64 values are multiples of 2^-50 or
/// more: the places cut to 50 binary ones, with a half more for a rest, round as the value does.
/// From 2^53 on only the last bits of the whole part and the sign of the places decide.
fn real(scale: u32) -> String {
    let bits = 50 - scale;
    let (first, second) = (1_i64 << (bits - bits / 2), 1_i64 << (bits / 2));
    let five = 5_i64.pow(scale);
    let next = format!("f % {five} * {first}");
    let cut = format!(
        "f / {five} * {} + {next} / {five} * {second} + {next} % {five} * {second} / {five}",
        first * second
    );
    let small = 9 * power(18 - scale) - 1;
    format!(
        "CASE WHEN w BETWEEN -{small} AND {small} THEN CAST((w * {} + f) || 'e-{scale}' AS REAL) \
         WHEN w BETWEEN -9007199254740991 AND 9007199254740991 \
         THEN w + ({cut} + SIGN({next} % {five} * {second} % {five}) * 0.5) / 1125899906842624.0 \
         ELSE w - w % 1024 + (w % 1024 + SIGN(f) * 0.5) END",
        power(scale)
    )
}

/// The value of `from`, which has a pair as `w` and `f`, each signed as the value, or the units
/// of a value as `v`. `zero` tells a zero divisor.
fn result(held: Held, gives: Gives, from: &str, zero: Option<&str>, failures: Failures) -> String {
    let (value, holds, computed) = match (held, gives) {
        (Held::Pair(scale), Gives::Value) => (
            key("w", "f", scale),
            format!("TYPEOF(w) = 'integer' AND w BETWEEN -{WHOLE} AND {WHOLE}"),
            "w",
        ),
        (Held::Pair(scale), Gives::Text(shown)) => (
            padded(pair_text(scale), scale, shown),
            format!("TYPEOF(w) = 'integer' AND w BETWEEN -{WHOLE} AND {WHOLE}"),
            "w",
        ),
        (Held::Units(scale), gives) => (
            match gives {
                Gives::Value => "v".to_owned(),
                Gives::Text(shown) => padded(units_text("v", scale), scale, shown),
            },
            "TYPEOF(v) = 'integer'".to_owned(),
            "v",
        ),
    };
    select(&checked(&holds, &value, computed, zero, failures), from)
}

/// The test of a zero divisor, where the columns `e` and `z` say that it is zero or no number and
/// that the dividend is NULL.
const ZERO: &str = "e AND NOT z";

/// What the rest `r` / `d` adds to the last digit, whose parity is that of `last`.
fn adjusted(rounding: Rounding, last: &str) -> String {
    let away = "SIGN(r) * SIGN(d)";
    let half = "r * 2 / d";
    match rounding {
        Rounding::HalfAwayFromZero => half.to_owned(),
        Rounding::HalfEven => {
            format!("CASE WHEN r * 2 IN (d, -d) AND {last} % 2 = 0 THEN 0 ELSE {half} END")
        }
        Rounding::TowardZero => "0".to_owned(),
        Rounding::AwayFromZero => away.to_owned(),
        Rounding::Floor => format!("MIN({away}, 0)"),
        Rounding::Ceiling => format!("MAX({away}, 0)"),
    }
}

/// `places` digits in equal steps of at most `step`.
fn steps_of(places: u32, step: u32) -> Vec<u32> {
    let count = places.div_ceil(step);
    let (size, more) = match count {
        0 => return Vec::new(),
        _ => (places / count, places % count),
    };
    (0..count).map(|at| size + u32::from(at < more)).collect()
}

/// The next `places` digits of `rest` / d as one integer, and the rest after them. Each step
/// multiplies the rest, which is below d, by at most 10^`step`.
fn digits(rest: &str, places: u32, step: u32) -> (String, String) {
    let (mut rest, mut left) = (rest.to_owned(), places);
    let mut terms = Vec::new();
    for size in steps_of(places, step) {
        left -= size;
        let one = power(size);
        let up = match left {
            0 => String::new(),
            left => format!(" * {}", power(left)),
        };
        terms.push(format!("{rest} * {one} / d{up}"));
        rest = format!("{rest} * {one} % d");
    }
    match terms.is_empty() {
        true => ("0".to_owned(), rest),
        false => (terms.join(" + "), rest),
    }
}

/// The parts `w` and `f` of `from` with one sign, where only that of `f`, below `one`, can differ.
fn settled(from: &str, one: i64, kept: &str) -> String {
    let borrow = "((w > 0 AND f < 0) - (w < 0 AND f > 0))";
    select(
        &format!("w - {borrow} AS w, f + {borrow} * {one} AS f{kept}"),
        from,
    )
}

/// `text`, in parentheses where it is no name.
fn factor(text: &str) -> String {
    let name = text.bytes().all(|b| b.is_ascii_alphanumeric());
    if name {
        text.to_owned()
    } else {
        format!("({text})")
    }
}

/// `text` * 10^`places`.
fn raised(text: &str, places: u32) -> String {
    match places {
        0 => text.to_owned(),
        _ => format!("{} * {}", factor(text), power(places)),
    }
}

/// (q + r / d) * 10^`shift`, of a `from` that has q, r and d, rounded once. `r` / `d` has the sign
/// of q and is less than 1.
fn rounded(
    from: &str,
    shift: i64,
    step: u32,
    to: Rounded,
    gives: Gives,
    zero: Option<&str>,
) -> String {
    let scale = to.scale();
    let one = power(scale);
    let more = shift + to.places;
    let up = |places: i64| u32::try_from(places).unwrap_or(0);
    let (mut from, kept) = (from.to_owned(), zero.map_or("", |_| ", e, z"));
    let (whole, places, rest);
    if more < 0 {
        // The digits after the last one, twice, and one more for a rest below them.
        let cut = i128::from(power(up(-more)));
        from = select(
            &format!(
                "q / {cut} AS q, q % {cut} * 2 + SIGN(r) * SIGN(d) AS r, {} AS d{kept}",
                2 * cut
            ),
            &from,
        );
        (whole, places) = match scale {
            0 => ("q".to_owned(), "0".to_owned()),
            _ => (format!("q / {one}"), format!("q % {one}")),
        };
        rest = "r".to_owned();
    } else if scale == 0 {
        let (next, left) = digits("r", up(more), step);
        whole = match more {
            0 => "q".to_owned(),
            _ => format!("{} + {next}", raised("q", up(more))),
        };
        (places, rest) = ("0".to_owned(), left);
    } else if shift >= 0 {
        let (first, left) = digits("r", up(shift), step);
        let (next, left) = digits(&left, scale, step);
        whole = match shift {
            0 => "q".to_owned(),
            _ => format!("{} + {first}", raised("q", up(shift))),
        };
        (places, rest) = (next, left);
    } else {
        let below = power(up(-shift));
        let (next, left) = digits("r", up(more), step);
        whole = format!("q / {below}");
        places = match more {
            0 => format!("q % {below}"),
            _ => format!("q % {below} * {} + {next}", power(up(more))),
        };
        rest = left;
    }
    from = select(
        &format!("{whole} AS w, {places} AS p, {rest} AS r, d{kept}"),
        &from,
    );
    let adjusted = adjusted(to.rounding, if scale == 0 { "w" } else { "p" });
    if !to.pair {
        let value = match (scale, to.places) {
            (0, 0) => format!("w + {adjusted}"),
            (0, tens) => raised(&format!("w + {adjusted}"), up(-tens)),
            _ => format!("w * {one} + p + {adjusted}"),
        };
        from = select(&format!("{value} AS v{kept}"), &from);
    } else {
        from = select(&format!("w, p + {adjusted} AS p{kept}"), &from);
        from = select(&format!("w + p / {one} AS w, p % {one} AS f{kept}"), &from);
    }
    result(to.held(), gives, &from, zero, to.failures)
}

/// The pair `w`, `p` of `own` places and a rest `r` / `d` below them, rounded once at the places
/// of `to`, at more of them only where there is no rest.
fn cut(from: &str, own: u32, to: Rounded, gives: Gives, zero: Option<&str>) -> String {
    let (places, scale) = (i64::from(own), to.scale());
    let kept = zero.map_or("", |_| ", e, z");
    let one = power(scale);
    let sign = "SIGN(r) * SIGN(d)";
    let adjusted = adjusted(to.rounding, if to.places > 0 { "p" } else { "w" });
    let carried = |from: &str, own: u32| {
        let from = select(&format!("w, p + {adjusted} AS p{kept}"), from);
        let (one, up) = (power(own), scale.saturating_sub(own));
        let places = raised(&format!("p % {one}"), up);
        select(&format!("w + p / {one} AS w, {places} AS f{kept}"), &from)
    };
    let from = if to.places >= places {
        carried(from, own)
    } else if to.places >= 0 {
        let below = power(own - scale);
        let columns = format!(
            "w, p / {below} AS p, p % {below} * 2 + {sign} AS r, {} AS d{kept}",
            2 * i128::from(below)
        );
        carried(&select(&columns, from), scale)
    } else {
        let tens = power(u32::try_from(-to.places).unwrap_or(0));
        let columns = format!(
            "w / {tens} AS w, w % {tens} * 2 + SIGN(SIGN(p) + {sign}) AS r, {} AS d{kept}",
            2 * i128::from(tens)
        );
        let value = format!("(w + {adjusted}) * {tens} AS w, 0 AS f{kept}");
        select(&value, &select(&columns, from))
    };
    let from = match to.pair {
        true => from,
        false => select(
            &match scale {
                0 => format!("w AS v{kept}"),
                _ => format!("w * {one} + f AS v{kept}"),
            },
            &from,
        ),
    };
    result(to.held(), gives, &from, zero, to.failures)
}

/// The numerator, or the halves of one, after `steps`, and its decimal places. The value is
/// `parts` / `divisor`, and `added` gives what a step adds to the last of them and the decimal
/// places of that.
fn stepped(
    mut parts: Vec<String>,
    mut scale: u32,
    divisor: &str,
    added: impl Fn(Held, &str) -> (Vec<String>, u32),
    steps: &[Step<Held>],
) -> (Vec<String>, u32) {
    let mut names = (0..).map(|at| format!("y{at}"));
    for step in steps {
        let mut name = || names.next().unwrap_or_default();
        let negated = |parts: &mut Vec<String>| {
            for part in parts {
                *part = format!("-{}", factor(part));
            }
        };
        match step {
            Step::Times(held) => {
                let by = factor(&held.units(&name()));
                for part in &mut parts {
                    *part = format!("{} * {by}", factor(part));
                }
                scale += held.scale();
            }
            Step::Negated => negated(&mut parts),
            Step::Plus(held) | Step::Minus(held) | Step::From(held) => {
                let (terms, own) = added(*held, &name());
                let to = scale.max(own);
                if matches!(step, Step::From(_)) {
                    negated(&mut parts);
                }
                for part in &mut parts {
                    *part = raised(part, to - scale);
                }
                let sign = if matches!(step, Step::Minus(_)) {
                    '-'
                } else {
                    '+'
                };
                for (part, term) in parts.iter_mut().rev().zip(terms.iter().rev()) {
                    let term = raised(&format!("{term} * {divisor}"), to - own);
                    *part = format!("{part} {sign} {term}");
                }
                scale = to;
            }
        }
    }
    (parts, scale)
}

/// What a step adds to a fraction whose divisor has `below` decimal places: its units.
fn units(below: u32) -> impl Fn(Held, &str) -> (Vec<String>, u32) {
    move |held, name| (vec![factor(&held.units(name))], held.scale() + below)
}

/// What a step adds to the halves of a total of pairs of `wide` places: its own.
fn split(wide: u32) -> impl Fn(Held, &str) -> (Vec<String>, u32) {
    move |held, name| {
        let (whole, places) = held.parts(name, wide);
        let halves = [whole, places].map(|part| factor(&part));
        let halves =
            (halves.iter()).flat_map(|part| ["/", "%"].map(|half| format!("{part} {half} {LIMB}")));
        (halves.collect(), 0)
    }
}

/// The names of the operands of `steps`.
fn named(steps: &[Step<Held>]) -> Vec<String> {
    let values = steps.iter().filter(|step| step.value().is_some());
    values.enumerate().map(|(at, _)| format!("y{at}")).collect()
}

/// The most places that one step of a division by an integer of `digits` digits gives: the rest,
/// which is below the divisor, times 10^step stays in signed 64 bits. A sum has more digits than
/// its values need, and three places leave it 15.
fn step(digits: i64) -> u32 {
    match digits {
        ..=12 => 6,
        13..=15 => 3,
        16 => 2,
        17..=18 => 1,
        _ => 3,
    }
}

/// a / b of two values, one of them a pair, whose units leave 64 bits: long division in blocks of
/// digits of the dividend, whose whole part `MAX(a, -a)` is a REAL for the least INTEGER, where
/// `ABS` would fail by another name. Each digit of the result is the nearest integer to what binary64
/// estimates, and the integers keep the exact signed rest `r`, `t`, at most half the divisor and a
/// bit. The dividend past the places of the divisor stands in `x`.
fn ratio(dividend: Held, divisor: Held, to: Rounded, gives: Gives) -> String {
    let below = divisor.scale().max(PAIR);
    let one = power(below);
    // A rest below 10^`below` times a block stays in 10^18.
    let size = blocks(divisor);
    let block = power(size);
    let more = dividend.scale().saturating_sub(below);
    let extra = more.div_ceil(size) * size;
    let own = to.scale().max(extra);
    let (a, b) = dividend.parts("a", dividend.scale().max(below));
    let (g, h) = divisor.parts("b", below);
    let (b, x) = match more {
        0 => (b, "0".to_owned()),
        _ => (
            format!("({b}) / {}", power(more)),
            format!("({b}) % {}", power(more)),
        ),
    };
    let columns = format!("{a} AS a, {b} AS b, {x} AS x, {g} AS g, {h} AS h");
    let mut from = select(&columns, &operands(["a", "b"]));
    let columns = "CASE WHEN (a < 0 OR b < 0 OR x < 0) = (g < 0 OR h < 0) THEN 1 ELSE -1 END AS s, \
                   MAX(a, -a) AS a, ABS(b) AS b, ABS(x) AS x, MAX(g, -g) AS g, ABS(h) AS h";
    from = select(columns, &from);
    // The whole part takes the digits below the first rest, 18 of them or a few more.
    let digits = 18_u32.div_ceil(size) * size;
    let top = power(digits - below);
    let columns =
        format!("s, a, b, x, g, h, a / {top} / {one} AS r, a / {top} % {one} AS t, 0 AS w, 0 AS p");
    from = select(&columns, &from);
    let whole = |low: u32| {
        if low >= below {
            format!("a / {} % {block}", power(low - below))
        } else if low + size <= below {
            format!("b / {} % {block}", power(low))
        } else {
            let (high, low) = (power(low + size - below), (power(below - low), power(low)));
            format!("a % {high} * {} + b / {}", low.0, low.1)
        }
    };
    let mut parts = Vec::new();
    for at in (0..digits / size).rev() {
        parts.push((size, whole(at * size), true));
    }
    let mut left = own;
    while left > 0 {
        let next = size.min(left);
        left -= next;
        let done = own - left;
        let digits = match extra.checked_sub(done) {
            Some(rest) => {
                let up = power(extra - more);
                format!("x * {up} / {} % {block}", power(rest))
            }
            None => "0".to_owned(),
        };
        parts.push((next, digits, false));
    }
    for (size, digits, whole) in parts {
        let up = power(size);
        let columns = format!(
            "s, a, b, x, g, h, r, t, w, p, {digits} AS y, CAST(ROUND(((r * {one}.0 + t) * {up} \
             + {digits}) / (g * {one}.0 + h)) AS INTEGER) AS e"
        );
        from = select(&columns, &from);
        let low = format!("(t * {up} + y - e * h)");
        let digit = match whole {
            true => format!("w * {up} + e AS w, p"),
            false => format!("w, p * {up} + e AS p"),
        };
        let columns = format!(
            "s, a, b, x, g, h, r * {up} - e * g + {low} / {one} AS r, {low} % {one} AS t, {digit}"
        );
        from = select(&columns, &from);
    }
    // A rest below zero takes one from the last digit.
    let columns = format!("s, a, g, h, r, t, w, p, r * {one}.0 + t < 0 AS e");
    from = select(&columns, &from);
    let digit = match own {
        0 => "w - e AS w, 0 AS p".to_owned(),
        _ => {
            let borrow = "(p - e < 0)";
            format!("w - {borrow} AS w, p - e + {borrow} * {} AS p", power(own))
        }
    };
    let columns = format!("s, a, g, h, {digit}, r + e * g AS r, t + e * h AS t");
    from = select(&columns, &from);
    // Twice the rest less the divisor: 4 stands for the divisor, and 1, 2 and 3 for a rest below,
    // at and above its half. `0 * r` hands on a REAL.
    let columns = format!(
        "s, a, g, h, w + 0 * r AS w, p, r <> 0 OR t <> 0 AS e, \
         2 * r - g + (2 * t - h) / {one} AS r, (2 * t - h) % {one} AS t"
    );
    from = select(&columns, &from);
    let columns = "s * w AS w, s * p AS p, \
                   s * e * (2 + CASE WHEN r THEN SIGN(r) ELSE SIGN(t) END) AS r, 4 AS d, \
                   g = 0 AND h = 0 AS e, a IS NULL AS z";
    from = select(columns, &from);
    cut(&from, own, to, gives, Some(ZERO))
}

/// The digits of one block of a long division by a pair: 6, or what 18 leave past its places.
fn blocks(divisor: Held) -> u32 {
    6.min(18_u32.saturating_sub(divisor.scale().max(PAIR)))
}

/// The sums of the halves of pairs, `a`, `b` of the whole parts and `c`, `d` of the places, as one
/// pair of one sign.
fn totalled(scale: u32, from: &str, kept: &str) -> String {
    let one = power(scale);
    let up = power(scale.saturating_sub(9));
    let from = select(
        &format!("a, b, c + d / {LIMB} AS c, d % {LIMB} AS d{kept}"),
        from,
    );
    let from = select(
        &format!("a * {LIMB} + b + c / {up} AS w, c % {up} * {LIMB} + d AS f{kept}"),
        &from,
    );
    settled(
        &select(&format!("w + f / {one} AS w, f % {one} AS f{kept}"), &from),
        one,
        kept,
    )
}

/// The sum of each half of the values that stand as `held`.
fn halves(held: Held) -> Vec<Read> {
    let value = String::from(mark(0));
    let parts = match held {
        Held::Units(_) => vec![value],
        // Pairs of fewer places than a half has digits are read with nine.
        Held::Pair(scale) => {
            let (whole, places) = held.parts(&value, scale.max(9));
            vec![format!("({whole})"), format!("({places})")]
        }
    };
    (parts.iter())
        .flat_map(|part| ["/", "%"].map(|half| Read::Sum(format!("{part} {half} {LIMB}"))))
        .collect()
}

impl Recipe {
    /// How the value of the recipe stands in the SQL; a `Lift` to a `Float` and a sign are no
    /// `Decimal`.
    #[must_use]
    pub fn held(&self) -> Held {
        match self {
            Self::Constant(text) => {
                let digits = text.len().saturating_sub(WIDTH + 1);
                Held::Pair(u32::try_from(digits).unwrap_or(0))
            }
            Self::Lift(_, To::Pair(scale))
            | Self::Sum(scale)
            | Self::Negated(scale)
            | Self::Abs(scale) => Held::Pair(*scale),
            Self::Lift(_, To::Real) | Self::Sign(_) => Held::Units(0),
            Self::Quotient { to, .. } | Self::Mean { to, .. } | Self::Round(_, to) => to.held(),
            Self::Handed(mean) => mean.held(),
            Self::Remainder(left, right) => Held::Units(left.scale().max(right.scale())),
            Self::Product(left, right) => Held::Pair(left.scale() + right.scale()),
            Self::Add { left, right, .. } => Held::Pair(left.scale().max(right.scale())),
            Self::Fit {
                precision, scale, ..
            } => match *precision <= DIGITS {
                true => Held::Units(*scale),
                false => Held::Pair(*scale),
            },
            Self::Quantile {
                value,
                places,
                pair,
                ..
            } => match value.scale() + places {
                scale if *pair => Held::Pair(scale),
                scale => Held::Units(scale),
            },
        }
    }

    /// The aggregate or window function whose calls the recipe reads in place of a value.
    #[must_use]
    pub fn parts(&self) -> Option<&'static str> {
        match self {
            Self::Mean { .. } => Some("decimal_mean"),
            Self::Handed(mean) => mean.parts(),
            Self::Sum(_) => Some("decimal_pairs"),
            Self::Quantile { .. } => Some("decimal_sorted"),
            _ => None,
        }
    }

    /// The levels of SQL that the recipe adds around its operands. SQLite 3.53.1 refuses about 400
    /// SELECTs in one another, and an emitted statement has at most 500 levels.
    #[must_use]
    pub fn levels(&self) -> i64 {
        if !self.fits() {
            return 1; // it has no text
        }
        let selects = self.text(Gives::Value).matches("(SELECT ").count();
        i64::try_from(selects + selects / 3 + 1).unwrap_or(i64::MAX)
    }

    /// Whether the SQL can fail the statement.
    #[must_use]
    pub fn fails(&self) -> bool {
        match self {
            Self::Constant(_) | Self::Sign(_) | Self::Quantile { pair: false, .. } => false,
            Self::Lift(from, to) => *from == Held::Units(0) && *to != To::Real,
            _ => true,
        }
    }

    /// Whether every power of ten that the text writes is one of signed 64 bits.
    #[must_use]
    pub fn fits(&self) -> bool {
        let limit = u32::try_from(DIGITS).unwrap_or(0);
        let below = |scale: i64, to: Rounded| scale - to.places <= DIGITS && to.places <= DIGITS;
        let after = |scale: u32, divisor: u32, steps: &[Step<Held>]| {
            stepped(Vec::new(), scale, "d", units(divisor), steps).1
        };
        match self {
            Self::Quotient {
                dividend,
                divisor,
                steps,
                to,
                ..
            } => {
                if (dividend.pair() || divisor.pair()) && steps.is_empty() {
                    let block = blocks(*divisor);
                    let scale = i64::from(dividend.scale());
                    return block > 1 && scale <= DIGITS && below(scale, *to);
                }
                let scale = after(dividend.scale(), divisor.scale(), steps);
                scale <= limit && below(i64::from(scale) - i64::from(divisor.scale()), *to)
            }
            Self::Mean {
                value: Held::Pair(scale),
                steps,
                to,
            } => {
                let wide = widest(*scale, steps);
                let more = stepped(Vec::new(), 0, "e", split(wide), steps).1;
                wide + more <= limit && below((scale + more).into(), *to)
            }
            Self::Mean { value, steps, to } => {
                let scale = after(value.scale(), 0, steps);
                scale <= limit && below(scale.into(), *to)
            }
            Self::Handed(mean) => mean.fits(),
            Self::Round(value, to) => below(value.scale().into(), *to),
            Self::Product(left, right) => left.scale() + right.scale() <= limit,
            Self::Quantile { value, places, .. } => value.scale() + places <= limit && *places <= 9,
            Self::Constant(_) => true,
            Self::Sum(scale) | Self::Negated(scale) | Self::Abs(scale) | Self::Sign(scale) => {
                *scale <= limit
            }
            Self::Lift(value, To::Real) => value.scale() <= limit,
            Self::Lift(value, To::Pair(scale)) | Self::Fit { value, scale, .. } => {
                value.scale().max(*scale) <= limit
            }
            Self::Add { left, right, .. } | Self::Remainder(left, right) => {
                left.scale().max(right.scale()) <= limit
            }
        }
    }

    /// What the marks of the text stand for.
    #[must_use]
    pub fn reads(&self) -> Vec<Read> {
        let mut reads = match self {
            Self::Constant(_) => Vec::new(),
            Self::Handed(mean) => mean.reads(),
            Self::Quotient { .. } | Self::Remainder(..) | Self::Product(..) | Self::Add { .. } => {
                vec![Read::Operand(0), Read::Operand(1)]
            }
            Self::Sum(scale) => halves(Held::Pair(*scale)),
            Self::Mean { value, .. } => {
                let mut reads = halves(*value);
                reads.push(Read::Count);
                reads
            }
            Self::Quantile { value, .. } => {
                let text = match value {
                    // Any INTEGER, behind spaces that a CAST leaves out.
                    Held::Units(_) => {
                        let spaces = " ".repeat(INTEGER);
                        format!("SUBSTR('{spaces}' || {}, -{INTEGER})", mark(0))
                    }
                    Held::Pair(_) => mark(0).to_string(),
                };
                vec![Read::Sorted(text), Read::Count]
            }
            _ => vec![Read::Operand(0)],
        };
        let (steps, first) = match self {
            Self::Quotient { steps, .. } => (steps.as_slice(), 2),
            Self::Mean { steps, .. } => (steps.as_slice(), 1),
            _ => (&[][..], 0),
        };
        let values = steps.iter().filter(|step| step.value().is_some());
        reads.extend(values.enumerate().map(|(at, _)| Read::Operand(first + at)));
        reads
    }

    /// The SQL, an atom.
    #[must_use]
    pub fn text(&self, gives: Gives) -> String {
        match self {
            Self::Constant(text) => format!("'{text}'"),
            Self::Lift(from, to) => lift(*from, *to),
            Self::Quotient {
                dividend,
                divisor,
                digits,
                steps,
                to,
            } => {
                if (dividend.pair() || divisor.pair()) && steps.is_empty() {
                    return ratio(*dividend, *divisor, *to, gives);
                }
                let plain = steps.is_empty() && !dividend.pair() && !divisor.pair();
                let (from, scale) = if plain {
                    (operands(["n", "d"]), dividend.scale())
                } else {
                    let below = factor(&divisor.units("b"));
                    let (parts, scale) = stepped(
                        vec![dividend.units("a")],
                        dividend.scale(),
                        &below,
                        units(divisor.scale()),
                        steps,
                    );
                    let names = named(steps);
                    let names = ["a", "b"]
                        .into_iter()
                        .chain(names.iter().map(String::as_str));
                    let columns = format!("{} AS n, {below} AS d", parts.concat());
                    (select(&columns, &operands(names)), scale)
                };
                let columns = "n / d AS q, n % d AS r, d, d = 0 AS e, n IS NULL AS z";
                let from = select(columns, &from);
                let shift = i64::from(divisor.scale()) - i64::from(scale);
                rounded(&from, shift, step(*digits), *to, gives, Some(ZERO))
            }
            Self::Mean {
                value: Held::Pair(scale),
                steps,
                to,
            } => pair_mean(*scale, steps, *to, gives),
            Self::Mean { value, steps, to } => {
                let names = named(steps);
                let names = ["h", "l", "c"]
                    .into_iter()
                    .chain(names.iter().map(String::as_str));
                let mut from = operands(names);
                let parts = vec!["h".to_owned(), "l".to_owned()];
                let (parts, scale) = stepped(parts, value.scale(), "c", units(0), steps);
                let (high, low) = (parts.first(), parts.last());
                if let (Some(high), Some(low), false) = (high, low, steps.is_empty()) {
                    from = select(&format!("{high} AS h, {low} AS l, c"), &from);
                }
                let columns = format!("h + l / {LIMB} AS w, l % {LIMB} AS f, c");
                let from = settled(&select(&columns, &from), LIMB, ", c");
                let rest = format!("(w % c * {LIMB} + f)");
                let columns = format!("w / c * {LIMB} + {rest} / c AS q, {rest} % c AS r, c AS d");
                let from = select(&columns, &from);
                rounded(&from, -i64::from(scale), 6, *to, gives, None)
            }
            Self::Handed(mean) => {
                let read =
                    |at| format!("({} || {})", if at == 0 { "'['" } else { "','" }, mark(at));
                let totals: Vec<_> = (0..mean.reads().len()).map(read).collect();
                format!("({} || ({} || ']'))", mean.text(gives), totals.join(" || "))
            }
            Self::Sum(scale) => {
                let wide = (*scale).max(9);
                let from = totalled(wide, &operands(["a", "b", "c", "d"]), "");
                let from = match wide - scale {
                    0 => from,
                    more => select(&format!("w, f / {} AS f", power(more)), &from),
                };
                result(Held::Pair(*scale), gives, &from, None, DECIMAL_FAILURES)
            }
            Self::Round(held @ Held::Pair(scale), to) => {
                let (whole, places) = held.parts("a", *scale);
                let columns = format!("{whole} AS w, {places} AS p, 0 AS r, 1 AS d");
                cut(
                    &select(&columns, &operands(["a"])),
                    *scale,
                    *to,
                    gives,
                    None,
                )
            }
            Self::Round(Held::Units(scale), to) => {
                let below = power(u32::try_from(i64::from(*scale) - to.places).unwrap_or(0));
                let columns = format!("a / {below} AS w, a % {below} AS r, {below} AS d");
                let from = select(&columns, &operands(["a"]));
                let value = format!("w + {}", adjusted(to.rounding, "w"));
                let value = raised(&value, u32::try_from(-to.places).unwrap_or(0));
                result(
                    to.held(),
                    gives,
                    &select(&format!("{value} AS v"), &from),
                    None,
                    to.failures,
                )
            }
            Self::Remainder(left, right) => remainder(*left, *right, gives),
            Self::Product(left, right) => {
                let finer = (left.pair(), left.scale()) >= (right.pair(), right.scale());
                match finer {
                    true => product(("a", *left), ("b", *right), gives),
                    false => product(("b", *right), ("a", *left), gives),
                }
            }
            Self::Add { left, right, minus } => {
                let scale = left.scale().max(right.scale());
                let one = power(scale);
                let (a, c) = left.parts("a", scale);
                let (b, d) = right.parts("b", scale);
                let sign = if *minus { '-' } else { '+' };
                let columns = format!("{a} {sign} ({b}) AS w, {c} {sign} ({d}) AS f");
                let from = select(&columns, &operands(["a", "b"]));
                let from = select(&format!("w + f / {one} AS w, f % {one} AS f"), &from);
                result(
                    Held::Pair(scale),
                    gives,
                    &settled(&from, one, ""),
                    None,
                    DECIMAL_FAILURES,
                )
            }
            Self::Negated(scale) | Self::Abs(scale) => {
                let held = Held::Pair(*scale);
                let (whole, places) = held.parts("a", *scale);
                let columns = match self {
                    Self::Abs(_) => format!("ABS({whole}) AS w, ABS({places}) AS f"),
                    _ => format!("-({whole}) AS w, -({places}) AS f"),
                };
                result(
                    held,
                    gives,
                    &select(&columns, &operands(["a"])),
                    None,
                    DECIMAL_FAILURES,
                )
            }
            Self::Sign(scale) => {
                let zero = key_of(0, 0, *scale);
                format!(
                    "(SELECT (a > '{zero}') - (a < '{zero}') FROM {})",
                    operands(["a"])
                )
            }
            Self::Fit {
                value,
                precision,
                scale,
            } => {
                let held = self.held();
                let from = operands(["a"]);
                if let Held::Units(_) = held {
                    let units = raised(&value.units("a"), scale - value.scale());
                    let limit = most(*precision);
                    let from = select(&format!("{units} AS v"), &from);
                    let value = format!(
                        "CASE WHEN v BETWEEN -{limit} AND {limit} THEN v ELSE v * 1.0 END AS v"
                    );
                    return result(held, gives, &select(&value, &from), None, DECIMAL_FAILURES);
                }
                let (whole, places) = value.parts("a", *scale);
                let from = select(&format!("{whole} AS w, {places} AS f"), &from);
                let digits = precision - i64::from(*scale);
                if digits > DIGITS {
                    return result(held, gives, &from, None, DECIMAL_FAILURES);
                }
                let limit = most(digits);
                let value = format!(
                    "CASE WHEN w BETWEEN -{limit} AND {limit} THEN w ELSE w * 1.0 END AS w, f"
                );
                result(held, gives, &select(&value, &from), None, DECIMAL_FAILURES)
            }
            Self::Quantile {
                value,
                numerator,
                places,
                pair,
            } => {
                let from = quantile(*value, *numerator, *places, *pair);
                result(self.held(), gives, &from, None, DECIMAL_FAILURES)
            }
        }
    }
}

/// The text of an average of `scale` places in a column that [`Recipe::Handed`] writes.
#[must_use]
pub fn average(column: &str, scale: u32) -> String {
    format!("SUBSTR({column}, 1, {})", WIDTH + 1 + scale as usize)
}

/// The read numbered `at` of that average in the same column.
#[must_use]
pub fn handed(column: &str, scale: u32, at: usize) -> String {
    let after = WIDTH + 2 + scale as usize;
    format!("json_extract(SUBSTR({column}, {after}), '$[{at}]')")
}

/// The decimal text with `shown` places of a value that stands as `held` at `mark(0)`, which the
/// text has several times but where it is to stand `once`.
#[must_use]
pub fn shown_text(held: Held, shown: u32, once: bool) -> String {
    match held {
        Held::Units(scale) if once => format!(
            "(SELECT {} FROM {})",
            padded(units_text("a", scale), scale, shown),
            operands(["a"])
        ),
        Held::Units(scale) => padded(units_text(&mark(0).to_string(), scale), scale, shown),
        Held::Pair(scale) => {
            let (whole, places) = held.parts("a", scale);
            let from = select(&format!("{whole} AS w, {places} AS f"), &operands(["a"]));
            let text = padded(pair_text(scale), scale, shown);
            format!("(SELECT {text} FROM {from})")
        }
    }
}

/// The text of a pair whose whole part and places are these numbers.
fn key_of(whole: i64, places: i64, scale: u32) -> String {
    format!(
        "{}{}",
        i128::from(BIAS) + i128::from(whole),
        5 * i128::from(power(scale)) + i128::from(places)
    )
}

/// The pair of a number literal with `whole` before its point and `places` after it, at `scale`
/// decimal places. More of them follow as they are: such a text lies between two pairs. None for
/// a whole part that no pair has, which a `compared` one takes as past them all.
#[must_use]
pub fn constant(
    negated: bool,
    (whole, places): (&str, &str),
    scale: u32,
    compared: bool,
) -> Option<String> {
    let sign = if negated { -1 } else { 1 };
    let number = (if whole.is_empty() { "0" } else { whole }).parse::<i64>();
    let whole = match number {
        Ok(whole) if whole <= WHOLE => whole,
        // The text of each pair begins with a digit from 1 to 9.
        _ if compared => return Some(if negated { "0" } else { "99" }.to_owned()),
        _ => return None,
    };
    let width = scale as usize;
    let near = places.get(..width.min(places.len()))?;
    let more = places.get(near.len()..)?.trim_end_matches('0');
    let near = format!("{near:0<width$}").parse::<i64>().unwrap_or(0);
    if more.is_empty() || !negated {
        return Some(key_of(sign * whole, sign * near, scale) + more);
    }
    // Below the pair of the digits at hand by the rest: the next lower one and its complement.
    let (whole, near) = (-whole, -near - 1);
    let rest: String = more
        .bytes()
        .map(|digit| char::from(b'0' + (b'9' - digit)))
        .collect();
    Some(key_of(whole, near, scale) + &rest + "5")
}

/// The value between the two of the sorted text whose places are next to the position, each
/// weighted by the distance to the other one.
fn quantile(value: Held, numerator: i64, places: u32, pair: bool) -> String {
    let one = power(places);
    let from = format!(
        "(SELECT a, MAX(n, 1) - 1 AS n FROM {})",
        operands(["a", "n"])
    );
    let columns = format!(
        "a, n / {one} * {numerator} + n % {one} * {numerator} / {one} AS i, \
         n % {one} * {numerator} % {one} AS f"
    );
    let from = select(&columns, &from);
    let at = |place: &str| match value {
        Held::Units(_) => {
            format!("CAST(SUBSTR(a, {place} * {INTEGER} + 1, {INTEGER}) AS INTEGER)")
        }
        Held::Pair(scale) => {
            let width = WIDTH + 1 + scale as usize;
            format!("SUBSTR(a, {place} * {width} + 1, {width})")
        }
    };
    let columns = format!("{} AS l, {} AS h, f", at("i"), at("(i + (f > 0))"));
    let from = select(&columns, &from);
    if !pair {
        return select(&format!("l * ({one} - f) + h * f AS v"), &from);
    }
    let scale = value.scale();
    let ((a, c), (b, d)) = (value.parts("l", scale), value.parts("h", scale));
    let mix = |low: &str, high: &str| format!("({low}) * ({one} - f) + ({high}) * f");
    let from = select(
        &format!("{} AS w, {} AS p", mix(&a, &b), mix(&c, &d)),
        &from,
    );
    let columns = format!("w / {one} AS w, w % {one} * {} + p AS f", power(scale));
    let from = select(&columns, &from);
    let one = power(scale + places);
    let from = select(&format!("w + f / {one} AS w, f % {one} AS f"), &from);
    settled(&from, one, "")
}

/// A value as its reader takes it.
fn lift(from: Held, to: To) -> String {
    let value = mark(0);
    match (from, to) {
        // As many digits more behind the 5 of the places.
        (Held::Pair(own), To::Pair(scale)) => {
            let more = "0".repeat(scale.saturating_sub(own) as usize);
            format!("({value} || '{more}')")
        }
        (Held::Units(0), To::Real) => format!("CAST({value} AS REAL)"),
        (Held::Units(scale), To::Real) => format!("CAST({value} || 'e-{scale}' AS REAL)"),
        (Held::Pair(scale), To::Real) => {
            let (whole, places) = from.parts("a", scale);
            let from = select(&format!("{whole} AS w, {places} AS f"), &operands(["a"]));
            select(&real(scale), &from)
        }
        (Held::Units(_), To::Pair(scale)) => {
            let (whole, places) = from.parts("a", scale);
            if from == Held::Units(0) {
                let from = select(&format!("{whole} AS w, {places} AS f"), &operands(["a"]));
                return result(
                    Held::Pair(scale),
                    Gives::Value,
                    &from,
                    None,
                    DECIMAL_FAILURES,
                );
            }
            format!(
                "(SELECT {} FROM {})",
                key(&whole, &places, scale),
                operands(["a"])
            )
        }
    }
}

/// `a` % `b` at the finer of their places, with the sign of the dividend. The remainder of a
/// divisor past 64 bits is the dividend, which is smaller.
fn remainder(left: Held, right: Held, gives: Gives) -> String {
    let scale = left.scale().max(right.scale());
    let n = raised(&left.units("a"), scale - left.scale());
    let d = raised(&right.units("b"), scale - right.scale());
    let from = select(&format!("{n} AS n, {d} AS d"), &operands(["a", "b"]));
    let value = "CASE WHEN TYPEOF(n) = 'real' OR d IS NULL THEN n * 1.0 * d \
                 WHEN TYPEOF(d) = 'real' THEN n ELSE n % d END AS v, d = 0 AND n IS NOT NULL AS z";
    let zero = Some("z");
    result(
        Held::Units(scale),
        gives,
        &select(value, &from),
        zero,
        DECIMAL_FAILURES,
    )
}

/// The decimal places of the total of pairs of `scale` places that `steps` adds its values to.
fn widest(scale: u32, steps: &[Step<Held>]) -> u32 {
    let added = steps.iter().filter(|step| !matches!(step, Step::Times(_)));
    let places = added.filter_map(|step| Some(step.value()?.scale()));
    places.fold(scale.max(9), u32::max)
}

/// The average of pairs of `scale` places, then each step.
fn pair_mean(scale: u32, steps: &[Step<Held>], to: Rounded, gives: Gives) -> String {
    let summed = scale.max(9);
    let mut wide = widest(scale, steps);
    let halves = ["a", "b", "c", "d"];
    let names = [vec!["e".to_owned()], named(steps)].concat();
    let read = halves.into_iter().chain(names.iter().map(String::as_str));
    let mut from = totalled(summed, &operands(read), &format!(", {}", names.join(", ")));
    if !steps.is_empty() {
        // The halves of the one total: how large a factor can be does not follow the count.
        let places = raised("f", wide - summed);
        let parts = ["w /", "w %", &format!("{places} /"), &format!("{places} %")];
        let parts = parts.map(|half| format!("{half} {LIMB}"));
        let (parts, more) = stepped(parts.to_vec(), 0, "e", split(wide), steps);
        let columns = parts.iter().zip(halves);
        let columns: String = columns
            .map(|(part, name)| format!("{part} AS {name}, "))
            .collect();
        from = totalled(wide, &select(&format!("{columns}e"), &from), ", e");
        if more > 0 {
            let (over, one) = (power(more), power(wide));
            let columns = format!("w / {over} AS w, w % {over} * {one} + f AS f, e");
            from = select(&columns, &from);
            wide += more;
        }
    }
    let own = wide.max(to.scale());
    // The places of the total follow the rest of its whole part, in blocks of six digits.
    let (mut digit, mut rest, mut left) = ("0".to_owned(), "w % e".to_owned(), wide);
    let sizes = (steps_of(wide, 6).into_iter()).chain(steps_of(own - wide, 6));
    for size in sizes {
        let one = power(size);
        let next = match left.checked_sub(size) {
            None => "0".to_owned(),
            Some(0) => format!("f % {one}"),
            Some(below) => format!("f / {} % {one}", power(below)),
        };
        left = left.saturating_sub(size);
        let block = format!("({rest} * {one} + {next})");
        digit = match digit.as_str() {
            "0" => format!("{block} / e"),
            _ => format!("({digit}) * {one} + {block} / e"),
        };
        rest = format!("{block} % e");
    }
    let columns = format!("w / e AS w, {digit} AS p, {rest} AS r, e AS d");
    cut(&select(&columns, &from), own, to, gives, None)
}

/// The number in the column `pair` times the one in `other`, which has fewer places, both parts of each split so
/// that no product of two leaves 64 bits before the result does.
fn product((pair, held): (&str, Held), (other, by): (&str, Held), gives: Gives) -> String {
    let (scale, more) = (held.scale(), by.scale());
    let half = scale / 2;
    let (low, high) = (power(half), power(scale - half));
    let (whole, places) = held.parts(pair, scale);
    let units = factor(&by.units(other));
    let (integer, rest) = match more {
        0 => (units, "0".to_owned()),
        _ => (
            format!("{units} / {}", power(more)),
            format!("{units} % {}", power(more)),
        ),
    };
    let columns = format!("{whole} AS w, {places} AS f, {integer} AS g, {rest} AS h");
    let from = select(&columns, &operands(["a", "b"]));
    let columns =
        format!("w, f, h, g, f / {low} AS a, f % {low} AS b, g / {high} AS c, g % {high} AS d");
    let from = select(&columns, &from);
    let mut whole = format!("w * g + a * c + a * d / {high} + b * c / {low}");
    let mut places = format!("a * d % {high} * {low} + b * c % {low} * {high} + b * d");
    if more > 0 {
        let one = power(more);
        whole += &format!(" + w / {one} * h + w % {one} * h / {one}");
        places = format!(
            "({places}) * {one} + w % {one} * h % {one} * {} + f * h",
            power(scale)
        );
    }
    let from = select(&format!("{whole} AS w, {places} AS f"), &from);
    let one = power(scale + more);
    let from = select(&format!("w + f / {one} AS w, f % {one} AS f"), &from);
    result(
        Held::Pair(scale + more),
        gives,
        &from,
        None,
        DECIMAL_FAILURES,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const HALF: Rounding = Rounding::HalfAwayFromZero;

    fn to(places: i64, pair: bool) -> Rounded {
        Rounded {
            places,
            rounding: HALF,
            pair,
            failures: DECIMAL_FAILURES,
        }
    }

    fn quotient(dividend: Held, divisor: Held, places: i64) -> Recipe {
        Recipe::Quotient {
            dividend,
            divisor,
            digits: 12,
            steps: Vec::new(),
            to: to(places, true),
        }
    }

    #[test]
    fn a_literal_sorts_between_the_pairs_beside_it() {
        let pair = |text: &str, compared| {
            let (negated, text) = text
                .strip_prefix('-')
                .map_or((false, text), |text| (true, text));
            constant(
                negated,
                text.split_once('.').unwrap_or((text, "")),
                2,
                compared,
            )
        };
        let written = [
            "-9999999999999999999",
            "-1.5",
            "-1.234",
            "-1.23",
            "-0.001",
            "0",
            "0.001",
        ];
        let more = ["0.01", "7", "7.0099", "9999999999999999999"];
        let texts: Vec<_> = (written.iter().chain(&more))
            .map(|text| pair(text, true).unwrap())
            .collect();
        assert!(texts.is_sorted_by(|a, b| a < b), "{texts:?}");
        let least = key_of(-WHOLE, -99, 2);
        assert!(texts[0] < least && key_of(WHOLE, 99, 2) < texts[texts.len() - 1]);
        assert_eq!(pair("-1.50", false).unwrap(), "4999999999999999999450");
        assert_eq!(pair("9999999999999999999", false), None);
    }

    /// Each text names its reads and no other, closes what it opens and has the levels that it
    /// says.
    #[test]
    fn a_text_reads_what_it_says() {
        let (units, pair) = (Held::Units(2), Held::Pair(12));
        let steps = vec![Step::Times(units), Step::Negated, Step::From(pair)];
        let mean = |value, steps| Recipe::Mean {
            value,
            steps,
            to: to(12, true),
        };
        let recipes = [
            Recipe::Lift(Held::Units(0), To::Pair(12)),
            Recipe::Lift(units, To::Pair(12)),
            Recipe::Lift(pair, To::Pair(14)),
            Recipe::Lift(units, To::Real),
            Recipe::Lift(pair, To::Real),
            quotient(units, units, 12),
            quotient(units, pair, 12),
            quotient(Held::Pair(16), Held::Pair(14), 16),
            Recipe::Quotient {
                dividend: units,
                divisor: units,
                digits: 18,
                steps: steps.clone(),
                to: to(2, false),
            },
            mean(units, Vec::new()),
            mean(units, steps.clone()),
            mean(pair, Vec::new()),
            mean(pair, steps),
            Recipe::Handed(Box::new(mean(units, Vec::new()))),
            Recipe::Handed(Box::new(mean(pair, Vec::new()))),
            Recipe::Sum(12),
            Recipe::Sum(8),
            Recipe::Round(units, to(-1, false)),
            Recipe::Round(pair, to(2, false)),
            Recipe::Remainder(units, pair),
            Recipe::Product(units, pair),
            Recipe::Add {
                left: pair,
                right: units,
                minus: true,
            },
            Recipe::Negated(12),
            Recipe::Abs(12),
            Recipe::Sign(12),
            Recipe::Fit {
                value: pair,
                precision: 38,
                scale: 14,
            },
            Recipe::Quantile {
                value: pair,
                numerator: 5,
                places: 1,
                pair: true,
            },
        ];
        for recipe in recipes {
            assert!(recipe.fits(), "{recipe:?}");
            let text = recipe.text(Gives::Value);
            let mut found: Vec<_> = text.chars().filter_map(marked).collect();
            found.sort_unstable();
            found.dedup();
            assert_eq!(
                found,
                (0..recipe.reads().len()).collect::<Vec<_>>(),
                "{text}"
            );
            let count = |c| text.chars().filter(|found| *found == c).count();
            assert_eq!(count('('), count(')'), "{text}");
            assert_eq!(count('\'') % 2, 0, "{text}");
            assert!(recipe.levels() > text.matches("(SELECT ").count() as i64);
        }
    }

    #[test]
    fn a_power_of_ten_past_64_bits_does_not_fit() {
        let pair = Held::Pair(12);
        assert!(!Recipe::Product(pair, Held::Pair(12)).fits());
        assert!(!quotient(pair, Held::Pair(17), 17).fits());
        assert!(!Recipe::Round(Held::Units(18), to(-1, false)).fits());
        let fine = Held::Pair(19);
        for recipe in [
            Recipe::Sign(19),
            Recipe::Lift(fine, To::Real),
            Recipe::Lift(pair, To::Pair(19)),
            Recipe::Remainder(pair, fine),
        ] {
            assert!(!recipe.fits());
        }
        let quantile = |places| Recipe::Quantile {
            value: Held::Units(2),
            numerator: 1,
            places,
            pair: false,
        };
        assert!(quantile(9).fits() && !quantile(10).fits());
    }

    /// The text that the page shows and that 100,000 random divisions took (0 wrong).
    #[test]
    fn a_rounded_quotient() {
        let recipe = Recipe::Quotient {
            dividend: Held::Units(2),
            divisor: Held::Units(2),
            digits: 12,
            steps: Vec::new(),
            to: to(2, false),
        };
        let text = recipe
            .text(Gives::Value)
            .replace(mark(0), "x")
            .replace(mark(1), "y");
        assert_eq!(text, ROUNDED);
    }

    const ROUNDED: &str = "(SELECT CASE WHEN TYPEOF(v) = 'integer' THEN v ELSE \
json_extract('{}', CASE WHEN e AND NOT z THEN 'Pietto Decimal division by zero' WHEN v IS NOT NULL \
THEN 'Pietto Decimal overflow' END) END FROM (SELECT w * 100 + p + r * 2 / d AS v, e, z FROM \
(SELECT q AS w, r * 100 / d AS p, r * 100 % d AS r, d, e, z FROM (SELECT n / d AS q, n % d AS r, d, \
d = 0 AS e, n IS NULL AS z FROM (SELECT x AS n, y AS d) LIMIT 1 OFFSET 0) LIMIT 1 OFFSET 0) \
LIMIT 1 OFFSET 0) LIMIT 1 OFFSET 0)";
}
