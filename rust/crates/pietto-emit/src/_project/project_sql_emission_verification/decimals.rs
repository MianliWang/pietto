//! The verifier's own Decimal types: the digits of an operand, of a computed value and of
//! MySQL's arithmetic, recomputed here so that a wrong formula of emission cannot agree with itself.

use super::*;
use crate::_project::project_duckdb_sql::DecimalRules;
use crate::_project::project_sql_emission_rows::SQLOperation;

/// (precision, scale).
pub(super) type Digits = (i64, i64);

/// The most digits of a computed value whose operands have no more.
const MOST: i64 = 38;

fn arithmetic(operation: &SQLOperation) -> bool {
    operation.kind == "arithmetic" && operation.realization.tag == "Decimal"
}

/// The digits of one operand, from its carrier and its written literal.
pub(super) fn operand_digits(
    family: &str,
    item: &Realization,
    literal: Option<&str>,
) -> Option<Digits> {
    match item.tag.as_str() {
        "Decimal" | "Int" if rows::_typed_null(item) => Some((0, 0)),
        "Decimal" => rows::_decimal_parameters(family, item),
        "Int" => Some((
            literal.map_or(Some(19), |text| {
                let digits = text.trim_start_matches('-');
                i64::try_from(digits.len())
                    .ok()
                    .filter(|_| !digits.is_empty())
            })?,
            0,
        )),
        _ => None,
    }
}

fn digits_of(ast: &Ast, family: &str, value: &RowValue) -> Option<Digits> {
    // A name, of a `let` too, is an `Int` of any value.
    let written = !matches!(
        value,
        RowValue::SQLStageReference(_) | RowValue::SQLOperation(_)
    );
    let literal = match rows::_static_literal_value(ast, value) {
        Some((tag, PyValue::Int(number))) if written && tag == "Int" => {
            Some(number.decimal_unlimited())
        }
        _ => None,
    };
    let item = rows::realization_of(ast, value, family);
    operand_digits(family, &item, literal.as_deref())
}

/// The type of `whole` integer digits and `places` decimal places over `operands`, and whether
/// a value can pass it.
fn fitted(whole: i64, places: i64, operands: &[Digits]) -> Option<(Digits, bool)> {
    let most = operands
        .iter()
        .fold(MOST, |most, digits| most.max(digits.0));
    let precision = (whole + places).max(1);
    (places <= most).then_some(((precision.min(most), places), precision > most))
}

/// The exact result of `left operator right`.
pub(super) fn arithmetic_digits(
    operator: Option<&str>,
    [left, right]: [Digits; 2],
) -> Option<(Digits, bool)> {
    let whole = |(precision, scale): Digits| precision - scale;
    let (wholes, places) = match operator? {
        "*" => (whole(left) + whole(right), left.1 + right.1),
        "+" | "-" => (whole(left).max(whole(right)) + 1, left.1.max(right.1)),
        _ => return None,
    };
    fitted(wholes, places, &[left, right])
}

/// The common type of the values of a conditional, a `coalesce` or a `nullif`.
fn branch_digits(values: &[Digits]) -> Option<(Digits, bool)> {
    let whole = values.iter().map(|digits| digits.0 - digits.1).max()?;
    fitted(whole, values.iter().map(|digits| digits.1).max()?, values)
}

/// The type of a Decimal value rounded to `places` places.
fn rounded_digits((precision, scale): Digits, places: i64) -> Option<(Digits, bool)> {
    let carried = precision - scale + i64::from(places < scale);
    fitted(carried, places.max(0), &[(precision, scale)])
}

/// The same rules for the statement that `verify_artifact` of the DuckDB route builds again.
pub(in crate::_project) const DUCKDB: DecimalRules = DecimalRules {
    arithmetic: |operator, operands| Some(arithmetic_digits(Some(operator), operands)?.0),
    branches: |values| Some(branch_digits(values)?.0),
    rounded: |value, places| Some(rounded_digits(value, places)?.0),
};

/// The words of nine digits in which MySQL computes, of its nine: `exact` for a source column,
/// whose integer digits a product keeps as declared and which no sum fills past its type. Any
/// other value can have its declared words and one digit more, leading zeros included.
pub(super) fn mysql_words(operator: Option<&str>, operands: [(Digits, bool, bool); 2]) -> i64 {
    let round_up = |digits: i64| (digits + 8).div_euclid(9);
    let filled = |((precision, scale), int, _): (Digits, bool, bool)| {
        round_up(precision - scale + i64::from(!int))
    };
    let places = operands.map(|(digits, ..)| digits.1);
    if operator != Some("*") {
        let computed = operands.into_iter().filter(|(.., exact)| !exact);
        return computed.map(filled).fold(0, i64::max) + round_up(places[0].max(places[1]));
    }
    let whole = operands.map(|value| match value {
        ((precision, scale), _, true) => precision - scale,
        _ => 9 * filled(value),
    });
    round_up(whole[0] + whole[1]) + round_up(places[0]) + round_up(places[1])
}

/// The type of each operand's CAST in a MySQL equality of exact numbers, or a BETWEEN, which with two
/// equal bounds is one. A hash join compares them in DECIMAL(most digits, most places), whose
/// largest value stands for a larger one, and an integer key rounds a Decimal, so the operands with
/// fewer places are read in a type that holds all, or in 65 digits, whose largest value a narrower
/// other operand does not have. A lookup in an index of fewer whole digits in as many bytes gives a
/// larger value that index's largest one too, so such an operand is read in that type as well.
pub(super) fn equality(family: &str, operands: &[&Realization]) -> Check<Vec<Option<Digits>>> {
    let plain = vec![None; operands.len()];
    let exact = |item: &&Realization| {
        ["Decimal", "Int"].contains(&item.tag.as_str()) && !rows::_typed_null(item)
    };
    let read: Vec<usize> = (0..operands.len())
        .filter(|at| exact(&operands[*at]))
        .collect();
    let decimal = read.iter().any(|at| operands[*at].tag == "Decimal");
    if family != "mysql" || read.len() < 2 || !decimal {
        return Ok(plain);
    }
    let digits: Vec<Digits> = (read.iter())
        .map(|at| operand_digits(family, operands[*at], None).ok_or("decimal equality carrier"))
        .collect::<Check<_>>()?;
    let most = |count: fn(&Digits) -> i64| digits.iter().map(count).max().unwrap_or(0);
    let (places, whole) = (most(|item| item.1), most(|item| item.0 - item.1));
    let integer_key = places > 0 && read.iter().any(|at| operands[*at].tag == "Int");
    let decimals = || (read.iter().zip(&digits)).filter(|(at, _)| operands[**at].tag == "Decimal");
    // MySQL's DECIMAL storage: four bytes for nine digits, and 1, 1, 2, 2, 3, 3, 4, 4 for the rest.
    let bytes = |whole: i64| 4 * whole.div_euclid(9) + (whole.rem_euclid(9) + 1).div_euclid(2);
    let one_size = |own: i64, other: i64| own < other && bytes(own) == bytes(other);
    let clamped = decimals().any(|(_, left)| {
        decimals().any(|(_, right)| {
            let (own, other) = (left.0 - left.1, right.0 - right.1);
            left.0.max(right.0) - left.1.max(right.1) < own.max(other) || one_size(own, other)
        })
    });
    if !integer_key && !clamped {
        return Ok(plain);
    }
    if places > 30 || whole + places > 65 && digits.contains(&(65, places)) {
        return Err("decimal equality outside MySQL's range");
    }
    let precision = (whole + places).min(65);
    let mut casts = plain;
    for (at, item) in read.into_iter().zip(digits) {
        let small_key =
            operands[at].tag == "Decimal" && one_size(item.0 - item.1, precision - places);
        casts[at] = (item.1 < places || small_key).then_some((precision, places));
    }
    Ok(casts)
}

/// The type of one Decimal operation and whether a value can pass it; None for any other one.
pub(super) fn computed(
    ast: &Ast,
    family: &str,
    operation: &SQLOperation,
) -> Option<(Digits, bool)> {
    if operation.realization.tag != "Decimal" {
        return None;
    }
    let digits: Vec<Option<Digits>> = (operation.operands.iter())
        .map(|value| digits_of(ast, family, value))
        .collect();
    let branches = |values: Vec<Option<Digits>>| {
        branch_digits(&values.into_iter().collect::<Option<Vec<_>>>()?)
    };
    match (operation.kind.as_str(), &digits[..]) {
        ("arithmetic", &[left, right]) => {
            arithmetic_digits(operation.original.operator(ast), [left?, right?])
        }
        ("conditional", &[when_true, _, when_false]) => branches(vec![when_true, when_false]),
        ("scalar_call", _) => match operation.original.callee_name()? {
            "coalesce" | "nullif" => branches(digits),
            "round" => {
                let value = digits.first().copied()??;
                let places: i64 = match operation.operands.get(1) {
                    None => 0,
                    Some(places) => match rows::_static_literal_value(ast, places)? {
                        (_, PyValue::Int(places)) => places.decimal_unlimited().parse().ok()?,
                        _ => return None,
                    },
                };
                rounded_digits(value, places)
            }
            _ => None,
        },
        _ => None,
    }
}

/// The type that an operation's SQL converts to, and whether a value can pass it; None where its
/// values already have it.
pub(super) fn conversion(
    ast: &Ast,
    family: &str,
    operation: &SQLOperation,
) -> Option<(Digits, bool)> {
    let (digits, passes) = computed(ast, family, operation)?;
    let branch = operation.kind == "conditional"
        || matches!(
            operation.original.callee_name(),
            Some("coalesce" | "nullif")
        );
    let values = (operation.operands.iter().enumerate())
        .filter(|(position, _)| operation.kind != "conditional" || *position != 1);
    let mut others = values.filter(|(_, value)| {
        let item = rows::realization_of(ast, value, family);
        !rows::_typed_null(&item) && rows::_decimal_parameters(family, &item) != Some(digits)
    });
    (!branch || others.next().is_some()).then_some((digits, passes))
}

/// A Decimal `+`, `-` or `*` that another one reads without its own conversion, which one that may
/// not fit its type keeps.
pub(super) fn bare<'v>(
    ast: &Ast,
    family: &str,
    outer: &SQLOperation,
    value: &'v RowValue,
) -> Option<&'v Arc<SQLOperation>> {
    match value {
        RowValue::SQLOperation(inner) if arithmetic(outer) && arithmetic(inner) => {
            (!computed(ast, family, inner).is_some_and(|c| c.1)).then_some(inner)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MySQL 8.4 keeps every decimal place in nine words and drops some past them.
    #[test]
    fn mysql_computes_in_words_of_whole_and_decimal_digits() {
        let column = |precision, scale| ((precision, scale), false, true);
        let computed = |precision, scale| ((precision, scale), false, false);
        let int = ((19, 0), true, false);
        let table = [
            ("-", column(50, 0), column(38, 30), 4),
            ("+", computed(44, 0), column(38, 30), 9),
            ("+", computed(45, 0), column(38, 30), 10),
            ("-", column(38, 30), computed(51, 0), 10),
            ("+", int, column(38, 30), 7),
            ("*", column(15, 2), computed(16, 2), 6),
            ("*", column(65, 30), int, 11),
        ];
        for (operator, left, right, words) in table {
            let found = mysql_words(Some(operator), [left, right]);
            assert_eq!(found, words, "{left:?} {operator} {right:?}");
        }
    }
}
