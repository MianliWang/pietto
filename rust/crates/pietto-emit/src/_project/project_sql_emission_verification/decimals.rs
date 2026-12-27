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

/// The digits that a Decimal literal writes: those before its point without a leading zero, and
/// every one after it.
pub(super) fn literal_digits(value: &PyValue) -> Option<Digits> {
    let PyValue::Decimal(parameters::DecimalValue::Finite(number)) = value else {
        return None;
    };
    let text = number.format_f();
    let (whole, places) = text
        .trim_start_matches('-')
        .split_once('.')
        .unwrap_or((&text, ""));
    let count = |digits: &str| i64::try_from(digits.len()).ok();
    let places = count(places)?;
    let precision = (count(whole.trim_start_matches(['-', '0']))? + places).max(1);
    (precision <= 65).then_some((precision, places))
}

/// The type of a Decimal slot, and whether it is one that a comparison reads.
fn slot_digits(leaf: &ValueNode) -> Option<(Digits, bool)> {
    let ValueNode::SQLParameter(parameter) = leaf else {
        return None;
    };
    let (tag, decimal) = match parameter.r#use.slot.as_ref()? {
        parameters::Slot::Project(slot) => (slot.tag, slot.decimal),
        parameters::Slot::Compiled(slot) => (slot.tag, slot.decimal),
    };
    (tag.value() == "Decimal").then(|| (decimal.unwrap_or((65, 30)), decimal.is_none()))
}

/// The end of the CAST around a Decimal constant.
pub(super) fn leaf_close(family: &str, leaf: &ValueNode) -> Option<String> {
    let ((precision, scale), compared) = match leaf {
        ValueNode::SQLLiteral(literal) => (literal_digits(&literal.value)?, false),
        _ => slot_digits(leaf)?,
    };
    Some(match family {
        "postgres" if compared => " AS pg_catalog.numeric)".to_owned(),
        "postgres" => format!(" AS pg_catalog.numeric({precision},{scale}))"),
        _ => format!(" AS DECIMAL({precision},{scale}))"),
    })
}

pub(super) fn digits_of(ast: &Ast, family: &str, value: &RowValue) -> Option<Digits> {
    let held = rows::constant_of(value)
        .and_then(|constant| slot_digits(parameters::value_nodes(&constant).last()?));
    if let Some((digits, _)) = held {
        return Some(digits);
    }
    let item = rows::realization_of(ast, value, family);
    // An `Int` constant has the range of any `Int`, and its value says nothing, as that of a slot,
    // which another binding fills with another. A name, of a `let` too, has the digits of its column
    // whatever value a slot of it holds.
    let single = rows::proven_int_bounds(&item).is_some_and(|(low, high)| low == high)
        && !scalars::_reads_slot(value);
    let literal = match rows::_written_literal_value(ast, value) {
        Some((tag, number)) if tag == "Decimal" => return literal_digits(&number),
        Some((tag, PyValue::Int(number))) if single && tag == "Int" => {
            Some(number.decimal_unlimited())
        }
        _ => None,
    };
    operand_digits(family, &item, literal.as_deref())
}

/// The type of `whole` integer digits and `places` decimal places over `operands`, and whether
/// a value can pass it.
pub(super) fn fitted(whole: i64, places: i64, operands: &[Digits]) -> Option<(Digits, bool)> {
    let most = operands
        .iter()
        .fold(MOST, |most, digits| most.max(digits.0));
    let precision = (whole + places).max(1);
    (places <= most).then_some(((precision.min(most), places), precision > most))
}

/// The decimal places of a quotient or an average of these values that no `round` takes.
pub(super) fn own_places(values: &[Digits]) -> i64 {
    values.iter().fold(12, |most, digits| most.max(digits.1))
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
        "%" => (whole(left).min(whole(right)), left.1.max(right.1)),
        "/" => {
            let places = own_places(&[left, right]);
            let carried = i64::from(places < left.1 - right.1);
            (whole(left) + right.1 + carried, places)
        }
        _ => return None,
    };
    fitted(wholes, places, &[left, right])
}

/// The common type of the values of a conditional, a `coalesce` or a `nullif`.
pub(super) fn branch_digits(values: &[Digits]) -> Option<(Digits, bool)> {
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
        ("cast", &[value]) => {
            let (precision, scale) = value?;
            let (most, places) = match &operation.original {
                rows::RowOriginal::Project(ProjectSQLExpression::ProjectSQLCast(cast)) => {
                    let target = ast.get(cast.expression).target;
                    if ast.get(target).arguments.is_empty() {
                        (precision, scale)
                    } else {
                        declared_decimal(ast, target)?
                    }
                }
                _ => rows::_decimal_parameters(family, &operation.realization)?,
            };
            (scale <= places).then_some(((most, places), precision - scale > most - places))
        }
        ("scalar_call", _) => match operation.original.callee_name()? {
            "coalesce" | "nullif" => branches(digits),
            "round" => fractions::rounded(ast, operation)?.result(ast, family),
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
    let branch = matches!(operation.kind.as_str(), "conditional" | "cast")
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

/// A Decimal `+`, `-` or `*`, which a target computes exactly.
fn exact(ast: &Ast, operation: &SQLOperation) -> bool {
    arithmetic(operation) && !matches!(operation.original.operator(ast), Some("/" | "%"))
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
        RowValue::SQLOperation(inner) if exact(ast, outer) && exact(ast, inner) => {
            (!computed(ast, family, inner).is_some_and(|c| c.1)).then_some(inner)
        }
        _ => None,
    }
}

/// The type of the exact total of fewer than 2^63 values, 19 digits more than one has, and
/// whether a total can pass it; None where MySQL, which keeps 65 digits of a total, may clamp it.
pub(super) fn total(family: &str, item: &Realization) -> Option<(Digits, bool)> {
    let (precision, scale) = rows::_decimal_parameters(family, item)?;
    if family == "mysql" && precision + 19 > 65 {
        return None;
    }
    fitted(precision - scale + 19, scale, &[(precision, scale)])
}

/// A target's name of a Decimal type.
pub(super) fn spelling(family: &str, (precision, scale): Digits) -> String {
    if family == "postgres" {
        format!("pg_catalog.numeric({precision}, {scale})")
    } else {
        format!("DECIMAL({precision},{scale})")
    }
}

/// The cast of one `sum` of a Decimal, None for any other value.
pub(super) fn total_cast(family: &str, item: Option<&Realization>) -> Option<String> {
    total(family, item?).map(|(digits, _)| spelling(family, digits))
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
