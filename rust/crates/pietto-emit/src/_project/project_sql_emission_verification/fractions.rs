//! The verifier's own reading, digits and SQL of the exact fraction that a Decimal `/`, `%`,
//! average or `round` rounds once (rules T7 to T10 and R of the 2026-12-21 decision Q2 in
//! `docs/decisions.md`). Nothing here reads the recipes of emission, so that a wrong one cannot
//! agree with itself.

use super::decimals::{Digits, digits_of, fitted, own_places};
use super::*;
use crate::_project::project_sql_emission_rows::SQLOperation;

/// A mode of `round`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    HalfAway,
    HalfEven,
    Zero,
    Away,
    Floor,
    Ceiling,
}

/// What a fraction does with one more value: an index into `Rounded::values`.
#[derive(Clone, Copy)]
enum Turn {
    Times(usize),
    Plus(usize),
    Less(usize),
    From(usize),
    Negated,
}

/// What a rounding takes, in the first `values`: one value, a dividend and a divisor, or a column
/// that carries the SUM and the COUNT of an average.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Core {
    Value,
    Quotient,
    Average,
}

/// One rounding.
pub(super) struct Rounded<'v> {
    pub(super) values: Vec<&'v RowValue>,
    core: Core,
    turns: Vec<Turn>,
    places: Option<i64>,
    pub(super) mode: Mode,
}

fn decimal<'v>(ast: &'v Ast, value: &'v RowValue) -> Option<(&'v str, &'v SQLOperation)> {
    match value {
        RowValue::SQLOperation(operation) if operation.realization.tag == "Decimal" => {
            let name = match operation.kind.as_str() {
                "scalar_call" => operation.original.callee_name(),
                "conditional" => Some("if"),
                _ => operation.original.operator(ast),
            };
            name.filter(|name| *name != "round")
                .map(|name| (name, &**operation))
        }
        _ => None,
    }
}

/// Whether a value may be None.
fn absent(ast: &Ast, value: &RowValue, family: &str) -> bool {
    !rows::realization_of(ast, value, family).nullable_false()
}

/// The averaged values of a column that carries their SUM and their COUNT.
pub(super) fn carried(value: &RowValue) -> Option<&Realization> {
    match value {
        RowValue::SQLStageReference(read) => read.column.mean.as_deref(),
        _ => None,
    }
}

/// Whether a value holds a quotient that no `round` in it has taken.
fn divides(ast: &Ast, value: &RowValue) -> bool {
    carried(value).is_some()
        || decimal(ast, value).is_some_and(|(name, operation)| {
            name == "/"
                || (operation.operands.iter().enumerate())
                    .any(|(at, operand)| (name != "if" || at != 1) && divides(ast, operand))
        })
}

/// The path from a rounded value down to its one quotient; None where it has no such path.
fn path<'v>(ast: &'v Ast, root: &'v RowValue) -> Option<Rounded<'v>> {
    let (mut value, mut turns) = (root, Vec::new());
    let mut others: Vec<&RowValue> = Vec::new();
    let mut found = loop {
        if carried(value).is_some() {
            break (Core::Average, vec![value]);
        }
        let (name, operation) = decimal(ast, value)?;
        value = match (name, operation.operands.as_slice()) {
            ("/", [left, right]) if !divides(ast, left) && !divides(ast, right) => {
                break (Core::Quotient, vec![left, right]);
            }
            ("-", [operand]) => {
                turns.push(Turn::Negated);
                operand
            }
            ("+", [operand]) => operand,
            ("*" | "+" | "-", [left, right]) => {
                let (inner, other, first) = match (divides(ast, left), divides(ast, right)) {
                    (true, false) => (left, right, true),
                    (false, true) => (right, left, false),
                    _ => return None,
                };
                others.push(other);
                turns.push(match (name, first) {
                    ("*", _) => Turn::Times(0),
                    ("+", _) => Turn::Plus(0),
                    (_, true) => Turn::Less(0),
                    (_, false) => Turn::From(0),
                });
                inner
            }
            _ => return None,
        };
    };
    // The turns were met from the outside, each value of theirs in that order.
    let mut next = found.1.len();
    found.1.extend(others.into_iter().rev());
    turns.reverse();
    for turn in &mut turns {
        if let Turn::Times(at) | Turn::Plus(at) | Turn::Less(at) | Turn::From(at) = turn {
            *at = next;
            next += 1;
        }
    }
    Some(Rounded {
        values: found.1,
        core: found.0,
        turns,
        places: None,
        mode: Mode::HalfAway,
    })
}

/// The rounding of a Decimal `/` or `round`; None for another operation or an argument that no
/// `round` admits.
pub(super) fn rounded<'v>(ast: &'v Ast, operation: &'v SQLOperation) -> Option<Rounded<'v>> {
    let values = operation.operands.as_slice();
    match operation.original.callee_name() {
        _ if operation.realization.tag != "Decimal" => None,
        Some("round") => round_of(ast, values),
        _ if operation.kind == "arithmetic" && operation.original.operator(ast) == Some("/") => {
            Some(Rounded {
                values: values.iter().collect(),
                core: Core::Quotient,
                turns: Vec::new(),
                places: None,
                mode: Mode::HalfAway,
            })
        }
        _ => None,
    }
}

/// The rounding of a Decimal `round` of these arguments.
pub(super) fn round_of<'v>(ast: &'v Ast, values: &'v [RowValue]) -> Option<Rounded<'v>> {
    let [value, arguments @ ..] = values else {
        return None;
    };
    let places = match arguments.first() {
        None => 0,
        Some(places) => match rows::_static_literal_value(ast, places)? {
            (tag, PyValue::Int(places)) if tag == "Int" => {
                places.decimal_unlimited().parse::<i64>().ok()?
            }
            _ => return None,
        },
    };
    let mode = match arguments.get(1) {
        None => Mode::HalfAway,
        Some(mode) => match rows::_static_literal_value(ast, mode)? {
            (tag, PyValue::Str(mode)) if tag == "Text" => match mode.as_str()? {
                "half_away_from_zero" => Mode::HalfAway,
                "half_even" => Mode::HalfEven,
                "toward_zero" => Mode::Zero,
                "away_from_zero" => Mode::Away,
                "floor" => Mode::Floor,
                "ceiling" => Mode::Ceiling,
                _ => return None,
            },
            _ => return None,
        },
    };
    let found = path(ast, value).unwrap_or(Rounded {
        values: vec![value],
        core: Core::Value,
        turns: Vec::new(),
        places: None,
        mode,
    });
    (arguments.len() < 3 && (-30..=30).contains(&places)).then_some(Rounded {
        places: Some(places),
        mode,
        ..found
    })
}

/// `10^exponent`, or `digit` at that place.
fn power(exponent: i64) -> String {
    let zeros = "0".repeat(usize::try_from(exponent.unsigned_abs()).unwrap_or(0));
    if exponent < 0 {
        format!("0.{}1", &zeros[1..])
    } else {
        format!("1{zeros}")
    }
}

/// The mark of one value in a text, which no SQL of a recipe holds.
pub(super) fn mark(at: usize) -> String {
    format!("\u{1}{at}\u{2}")
}

/// The SUM and the COUNT of the first value, the column of an average of these digits: MySQL holds
/// both in JSON, where a sum of 19 more digits stays the DECIMAL that it was.
fn carried_part(family: &str, averaged: Digits) -> (String, String) {
    let column = mark(0);
    if family == "postgres" {
        return (format!("{column}[1]"), format!("{column}[2]"));
    }
    let read = |at: usize, carrier: &str| {
        format!("JSON_VALUE({column}, _utf8mb4'$[{at}]' RETURNING {carrier} ERROR ON ERROR)")
    };
    let sum = format!("DECIMAL({},{})", averaged.0 + 19, averaged.1);
    (read(0, &sum), read(1, "SIGNED"))
}

/// The SQL of an average that no `round` takes, over the column that carries its two parts.
pub(super) fn carried_text(family: &str, averaged: &Realization) -> Option<String> {
    let digits = rows::_decimal_parameters(family, averaged)?;
    let (sum, count) = carried_part(family, digits);
    let text = mean_text(family, digits, None)?.replace(&mark(0), &sum);
    Some(text.replace(&mark(1), &count))
}

/// The parts of a text between its marks, each with the value that stands after it.
pub(super) fn parts(text: &str) -> Vec<(&str, Option<usize>)> {
    let mut found = Vec::new();
    for part in text.split('\u{2}') {
        match part.split_once('\u{1}') {
            Some((before, at)) => found.push((before, at.parse().ok())),
            None if part.is_empty() => {}
            None => found.push((part, None)),
        }
    }
    found
}

/// The digits of a fraction on its way: integer digits, and decimal places that its dividend has
/// more than its divisor.
type Size = (i64, i64);

impl Rounded<'_> {
    /// A `round` of a value without a quotient that a function of MySQL computes.
    pub(super) fn native(&self) -> bool {
        self.core == Core::Value && matches!(self.mode, Mode::HalfAway | Mode::Zero)
    }

    fn places(&self, digits: &[Digits]) -> i64 {
        self.places.unwrap_or_else(|| own_places(digits))
    }

    fn digits(&self, ast: &Ast, family: &str) -> Option<Vec<Digits>> {
        (self.values.iter())
            .map(
                |value| match carried(value).filter(|_| self.core == Core::Average) {
                    Some(averaged) => rows::_decimal_parameters(family, averaged),
                    None => digits_of(ast, family, value),
                },
            )
            .collect()
    }

    /// Whether the first value is a column whose two parts the SQL reads.
    pub(super) fn averages(&self) -> bool {
        self.core == Core::Average
    }

    /// Its type, and whether a value can pass it.
    pub(super) fn result(&self, ast: &Ast, family: &str) -> Option<(Digits, bool)> {
        let digits = self.digits(ast, family)?;
        let whole = |(precision, scale): Digits| precision - scale;
        let (mut whole_digits, mut finer): Size = match digits[..] {
            [dividend, divisor, ..] if self.core == Core::Quotient => {
                (whole(dividend) + divisor.1, dividend.1 - divisor.1)
            }
            [value, ..] => (whole(value), value.1),
            [] => return None,
        };
        for turn in &self.turns {
            match turn {
                Turn::Negated => {}
                Turn::Times(at) => {
                    whole_digits += whole(digits[*at]);
                    finer += digits[*at].1;
                }
                Turn::Plus(at) | Turn::Less(at) | Turn::From(at) => {
                    whole_digits = whole_digits.max(whole(digits[*at])) + 1;
                    finer = finer.max(digits[*at].1);
                }
            }
        }
        let places = self.places(&digits);
        if matches!(self.mode, Mode::Away | Mode::Floor | Mode::Ceiling) {
            whole_digits = whole_digits.max(-places);
        }
        let carried = whole_digits + i64::from(places < finer);
        fitted(carried, places.max(0), &digits)
    }

    /// Whether MySQL would lose decimal places on the way without an error.
    pub(super) fn past_mysql(&self, ast: &Ast) -> Option<bool> {
        let digits = self.digits(ast, "mysql")?;
        let places = self.places(&digits);
        past_mysql(&digits, self.core, &self.turns, places, self.mode)
    }

    /// Whether its divisor can be zero: a literal other than 0 shows that it is not.
    pub(super) fn zero(&self, ast: &Ast) -> bool {
        self.core == Core::Quotient && can_be_zero(ast, self.values[1])
    }

    /// The values that MySQL's SQL reads more than once.
    pub(super) fn repeated(&self, ast: &Ast, family: &str) -> Vec<&RowValue> {
        if !matches!(self.mode, Mode::HalfAway | Mode::Zero) {
            return self.values.clone();
        }
        if !self.zero(ast) {
            return Vec::new();
        }
        (self.values.iter().enumerate())
            .filter(|(at, value)| *at == 1 || absent(ast, value, family))
            .map(|(_, value)| *value)
            .collect()
    }

    /// The SQL, with the marks of its values.
    pub(super) fn text(&self, ast: &Ast, family: &str) -> Option<String> {
        let digits = self.digits(ast, family)?;
        let exact = |at: usize| {
            let integer = rows::realization_of(ast, self.values.get(at)?, family).tag == "Int";
            Some(match (integer, family) {
                (false, _) => mark(at),
                (true, "postgres") => format!("CAST({} AS pg_catalog.numeric)", mark(at)),
                (true, _) => format!("CAST({} AS DECIMAL(19, 0))", mark(at)),
            })
        };
        let (over, under) = match self.core {
            Core::Value => (exact(0)?, None),
            Core::Quotient => (exact(0)?, Some(exact(1)?)),
            Core::Average => {
                let (sum, count) = carried_part(family, *digits.first()?);
                (sum, Some(count))
            }
        };
        let places = self.places(&digits);
        // MySQL's count is an integer: a product of it and another, or of it and a billion, could
        // leave 64 bits.
        let counts = family == "mysql" && self.core == Core::Average;
        let beside = |at: usize| if counts { exact(at) } else { Some(mark(at)) };
        let value = fraction_text(
            family,
            (over, under),
            &self.turns,
            places,
            self.mode,
            counts,
            beside,
        )?;
        if family == "postgres" || !self.zero(ast) {
            return Some(value);
        }
        let mut tests: Vec<String> = Vec::new();
        for (at, value) in self.values.iter().enumerate() {
            if at != 1 && absent(ast, value, family) {
                tests.push(format!("{} IS NOT NULL", mark(at)));
            }
        }
        tests.push(format!("{} = 0", mark(1)));
        Some(zero_failed(&tests.join(" AND "), &value))
    }
}

pub(super) fn can_be_zero(ast: &Ast, divisor: &RowValue) -> bool {
    let written = match rows::written_literal_value(ast, divisor) {
        Some((tag, PyValue::Int(number))) if tag == "Int" => number.decimal_unlimited(),
        Some((tag, PyValue::Decimal(parameters::DecimalValue::Finite(number))))
            if tag == "Decimal" =>
        {
            number.format_f()
        }
        _ => return true,
    };
    written.trim_start_matches(['-', '0', '.']).is_empty()
}

/// Only this failure of MySQL's error 1690 adds 2.
fn zero_failed(test: &str, value: &str) -> String {
    format!(
        "CASE WHEN {test} THEN CAST(9223372036854775807 AS SIGNED) + CAST(2 AS SIGNED) ELSE \
         {value} END"
    )
}

/// The SQL of one fraction, given that of its dividend and its divisor, over the marks of its
/// other values, `factor` that of a value which multiplies the divisor, which `counts` says is an
/// integer.
fn fraction_text(
    family: &str,
    (mut over, under): (String, Option<String>),
    turns: &[Turn],
    places: i64,
    mode: Mode,
    counts: bool,
    factor: impl Fn(usize) -> Option<String>,
) -> Option<String> {
    let postgres = family == "postgres";
    for turn in turns {
        let beside = |at: usize| {
            Some(match &under {
                Some(under) => format!("{} * {under}", factor(at)?),
                None => mark(at),
            })
        };
        over = match *turn {
            Turn::Negated => format!("(-{over})"),
            Turn::Times(at) => format!("({over} * {})", mark(at)),
            Turn::Plus(at) => format!("({over} + {})", beside(at)?),
            Turn::Less(at) => format!("({over} - {})", beside(at)?),
            Turn::From(at) => format!("({} - {over})", beside(at)?),
        };
    }
    if matches!(mode, Mode::HalfAway | Mode::Zero) && (!postgres || under.is_none()) {
        let function = match (mode, postgres) {
            (Mode::Zero, true) => "trunc",
            (Mode::Zero, false) => "TRUNCATE",
            (_, true) => "round",
            (_, false) => "ROUND",
        };
        return Some(match under {
            None => format!("{function}({over}, {places})"),
            Some(under) if places < 0 => format!("{function}({over} / {under}, {places})"),
            Some(under) => {
                let zero = format!("0.{}", "0".repeat(usize::try_from(places).unwrap_or(0) + 1));
                format!("{function}(({over} + {zero}) / {under}, {places})")
            }
        });
    }
    let kept = places + i64::from(mode == Mode::HalfAway);
    let under = match under {
        None => "1".to_owned(),
        Some(count) if counts && places < -8 => format!("CAST({count} AS DECIMAL(19, 0))"),
        Some(under) => under,
    };
    let (negative, sign_under) = (format!("({over} < 0)"), format!("({under} < 0)"));
    let n = if kept > 0 {
        format!("({over} * {})", power(kept))
    } else {
        over
    };
    let d = if kept < 0 {
        format!("({under} * {})", power(-kept))
    } else {
        under
    };
    let scaled = |count: String, place: i64| match place {
        0 => count,
        _ => format!("{count} * {}", power(-place)),
    };
    let (rest, magnitude) = if postgres {
        (format!("mod({n}, {d})"), "abs")
    } else {
        (format!("MOD({n}, {d})"), "ABS")
    };
    let cut = if postgres {
        format!("div({n}, {d})")
    } else {
        format!("FLOOR(({n} - {rest}) / {d})")
    };
    if mode == Mode::HalfAway {
        return Some(format!("round({}, {places})", scaled(cut, kept)));
    }
    let alike = format!("{negative} = {sign_under}");
    let away = format!("(CASE WHEN {alike} THEN 1 ELSE -1 END)");
    let half =
        |sign: &str| format!("{magnitude}({rest}) {sign} {magnitude}({d}) - {magnitude}({rest})");
    let odd = if postgres { "mod" } else { "MOD" };
    let step = match mode {
        Mode::Zero | Mode::HalfAway => None,
        Mode::HalfEven => Some((
            format!("{} OR ({} AND {odd}({cut}, 2) <> 0)", half(">"), half("=")),
            away.as_str(),
        )),
        Mode::Away => Some((format!("{rest} <> 0"), away.as_str())),
        Mode::Floor => Some((format!("{rest} <> 0 AND NOT {alike}"), "-1")),
        Mode::Ceiling => Some((format!("{rest} <> 0 AND {alike}"), "1")),
    };
    let count = match step {
        None => cut,
        Some((test, unit)) => format!("{cut} + CASE WHEN {test} THEN {unit} ELSE 0 END"),
    };
    Some(scaled(format!("({count})"), places))
}

/// Whether MySQL would lose decimal places of a fraction over values of these digits: it computes
/// in nine words of nine digits, the integer digits and the decimal places in words of their own,
/// and in at most 30 decimal places.
fn past_mysql(
    digits: &[Digits],
    core: Core,
    turns: &[Turn],
    places: i64,
    mode: Mode,
) -> Option<bool> {
    let sizes: Vec<Size> = digits.iter().map(|(p, s)| (p - s, *s)).collect();
    let words = |digits: i64| (digits.max(0) + 8).div_euclid(9);
    let (mut most, mut finest) = (0, places);
    let product = |most: &mut i64, finest: &mut i64, left: Size, right: Size| {
        let whole = words(left.0 + 1) + words(right.0 + 1);
        *most = (*most).max(whole + words(left.1) + words(right.1));
        *finest = (*finest).max(left.1 + right.1);
        (left.0 + right.0, left.1 + right.1)
    };
    let sum = |most: &mut i64, finest: &mut i64, value: Size| {
        *most = (*most).max(words(value.0 + 1) + words(value.1));
        *finest = (*finest).max(value.1);
    };
    let (mut over, mut under) = match (core, &sizes[..]) {
        (Core::Quotient, [dividend, divisor, ..]) => (*dividend, *divisor),
        // Fewer than 2^64 values.
        (Core::Average, [value, ..]) => ((value.0 + 19, value.1), (19, 0)),
        (Core::Value, [value, ..]) => (*value, (1, 0)),
        _ => return None,
    };
    let mut quotient = over.0 + under.1;
    for turn in turns {
        match turn {
            Turn::Negated => {}
            Turn::Times(at) => {
                quotient += sizes[*at].0;
                over = product(&mut most, &mut finest, over, sizes[*at]);
            }
            Turn::Plus(at) | Turn::Less(at) | Turn::From(at) => {
                quotient = quotient.max(sizes[*at].0) + 1;
                let beside = product(&mut most, &mut finest, sizes[*at], under);
                over = (over.0.max(beside.0) + 1, over.1.max(beside.1));
                sum(&mut most, &mut finest, over);
            }
        }
    }
    if matches!(mode, Mode::HalfAway | Mode::Zero) {
        sum(&mut most, &mut finest, over);
        most = most
            .max(words(over.0 + 1) + words(over.1.max(places + 1)))
            .max(words(quotient) + words(places + 1));
    } else {
        let (up, down) = (places.max(0), (-places).max(0));
        over = product(&mut most, &mut finest, over, (up + 1, 0));
        under = product(&mut most, &mut finest, under, (down + 1, 0));
        let widest = (over.0.max(under.0), over.1.max(under.1));
        sum(&mut most, &mut finest, widest);
        product(
            &mut most,
            &mut finest,
            (quotient + up + 1, 0),
            (down + 1, up),
        );
    }
    Some(most > 9 || finest > 30)
}

/// Whether MySQL would lose decimal places of a Decimal `/` that has this type.
pub(super) fn quotient_past_mysql(operands: [Digits; 2], places: i64) -> bool {
    past_mysql(&operands, Core::Quotient, &[], places, Mode::HalfAway) != Some(false)
}

/// The SQL of a Decimal `/`, `%` or `round` that the target's own operator does not give, the
/// values at its marks, and whether the first of them is the column of an average.
pub(super) fn written<'v>(
    ast: &'v Ast,
    family: &str,
    operation: &'v SQLOperation,
) -> Check<Option<(String, Vec<&'v RowValue>, bool)>> {
    if operation.realization.tag != "Decimal" {
        return Ok(None);
    }
    if operation.kind == "arithmetic" && operation.original.operator(ast) == Some("%") {
        let text = remainder_text(ast, family, operation).ok_or("decimal remainder")?;
        return Ok(Some((text, operation.operands.iter().collect(), false)));
    }
    let own = |rounded: &Rounded| rounded.core == Core::Value && operation.operands.len() <= 2;
    let Some(rounded) = rounded(ast, operation).filter(|rounded| !own(rounded)) else {
        return Ok(None);
    };
    let text = rounded.text(ast, family).ok_or("decimal fraction")?;
    let averages = rounded.averages();
    Ok(Some((text, rounded.values, averages)))
}

/// The type of the average of a Decimal of these digits, and whether a value can pass it.
pub(super) fn mean_digits(value: Digits) -> Option<(Digits, bool)> {
    let places = own_places(&[value]);
    fitted(value.0 - value.1, places, &[value])
}

/// Whether MySQL would lose digits of a sum of such values, fewer than 2^64 of them, in its 65
/// digits, or decimal places of their average.
pub(super) fn mean_past_mysql(value: Digits) -> bool {
    let places = own_places(&[value]);
    let past = past_mysql(&[value], Core::Average, &[], places, Mode::HalfAway);
    value.0 + 19 > 65 || past != Some(false)
}

/// The SQL of that average over the marks of its SUM and its COUNT: an exact sum over a count
/// that is zero only where the sum is NULL.
pub(super) fn mean_text(family: &str, value: Digits, site: Option<(i64, i64)>) -> Option<String> {
    let ((precision, scale), held) = mean_digits(value)?;
    let (sum, count) = (mark(0), mark(1));
    if family == "postgres" {
        let (up, down) = (power(scale + 1), power(-scale - 1));
        let rounded = format!("round(div(({sum} * {up}), {count}) * {down}, {scale})");
        let cast = format!(" AS pg_catalog.numeric({precision}, {scale}))");
        let result = format!("CAST({rounded}{cast}");
        return Some(match site {
            Some((source, field)) => format!(
                "CASE WHEN abs({rounded}) >= 1e{} THEN CAST((SELECT 'Pietto Decimal misfit: {source}/{field}!') || ''{cast} ELSE {result} END",
                precision - scale
            ),
            None => result,
        });
    }
    let zero = "0".repeat(usize::try_from(scale + 1).ok()?);
    let mean = format!("ROUND(({sum} + 0.{zero}) / {count}, {scale})");
    let target = format!("DECIMAL({precision},{scale})");
    Some(if held {
        format!("JSON_VALUE(CAST({mean} AS JSON), _utf8mb4'$' RETURNING {target} ERROR ON ERROR)")
    } else {
        format!("CAST({mean} AS {target})")
    })
}

/// The SQL of a Decimal `%` over the marks of its two values.
fn remainder_text(ast: &Ast, family: &str, operation: &SQLOperation) -> Option<String> {
    let [dividend, divisor] = operation.operands.as_slice() else {
        return None;
    };
    if family == "postgres" {
        return Some(format!("mod({}, {})", mark(0), mark(1)));
    }
    let value = format!("MOD({}, {})", mark(0), mark(1));
    if !can_be_zero(ast, divisor) {
        return Some(value);
    }
    let test = if absent(ast, dividend, family) {
        format!("{} IS NOT NULL AND {} = 0", mark(0), mark(1))
    } else {
        format!("{} = 0", mark(1))
    };
    Some(zero_failed(&test, &value))
}

/// Whether MySQL would lose decimal places of a Decimal `%` without an error.
pub(super) fn remainder_past_mysql([left, right]: [Digits; 2]) -> bool {
    let words = |digits: i64| (digits + 8).div_euclid(9);
    let places = left.1.max(right.1);
    let whole = (left.0 - left.1).max(right.0 - right.1) + 1;
    words(whole) + words(places) > 9 || places > 30
}

/// Whether an operation is a `%` whose divisor can be zero.
pub(super) fn remainder_zero(ast: &Ast, operation: &SQLOperation) -> bool {
    operation.original.operator(ast) == Some("%")
        && matches!(operation.operands.as_slice(), [_, divisor] if can_be_zero(ast, divisor))
}

/// The values of a Decimal `%` that MySQL's SQL reads more than once.
pub(super) fn remainder_repeated<'v>(
    ast: &Ast,
    family: &str,
    operation: &'v SQLOperation,
) -> Vec<&'v RowValue> {
    match operation.operands.as_slice() {
        [dividend, divisor] if can_be_zero(ast, divisor) => {
            let dividend = Some(dividend).filter(|value| absent(ast, value, family));
            dividend.into_iter().chain([divisor]).collect()
        }
        _ => Vec::new(),
    }
}
