//! WHERE only. The caller resolves each column in its own dialect and scope.
use crate::R;
use sqlparser::ast::{BinaryOperator as Op, Expr, UnaryOperator, Value};

pub(super) fn inner(mut e: &Expr) -> &Expr {
    while let Expr::Nested(child) = e {
        e = child;
    }
    e
}

// Validate the signed spelling as a whole. The magnitude of i64::MIN alone
// does not fit i64. Do not interpret a second sign or an expression as a number.
fn integer(e: &Expr) -> R<String> {
    let (sign, literal) = match e {
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => ("-", expr.as_ref()),
        Expr::UnaryOp {
            op: UnaryOperator::Plus,
            expr,
        } => ("", expr.as_ref()),
        _ => ("", e),
    };
    let Expr::Value(value) = literal else {
        return Err("sql_unsupported");
    };
    let Value::Number(digits, false) = &value.value else {
        return Err("sql_unsupported");
    };
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err("sql_unsupported");
    }
    let text = format!("{sign}{digits}");
    text.parse::<i64>().map_err(|_| "sql_unsupported")?;
    Ok(text)
}

pub(super) fn render(
    expr: &Expr,
    dialect: &str,
    resolve: &impl Fn(&Expr) -> R<(String, bool)>,
    parameters: &[String],
) -> R<String> {
    match inner(expr) {
        Expr::BinaryOp {
            left,
            op: op @ (Op::And | Op::Or),
            right,
        } => {
            // Preserve explicit grouping across AND/OR. Keep the previous
            // flat spelling for redundant parentheses in a conjunction.
            let operand = |e: &Expr| -> R<String> {
                let text = render(e, dialect, resolve, parameters)?;
                if matches!(e, Expr::Nested(_))
                    && (*op == Op::Or || matches!(inner(e), Expr::BinaryOp { op: Op::Or, .. }))
                {
                    Ok(format!("({text})"))
                } else {
                    Ok(text)
                }
            };
            let word = if *op == Op::And { "and" } else { "or" };
            Ok(format!("{} {word} {}", operand(left)?, operand(right)?))
        }
        Expr::IsNull(e) => Ok(format!("{} is None", resolve(inner(e))?.0)),
        Expr::IsNotNull(e) => Ok(format!("{} is not None", resolve(inner(e))?.0)),
        Expr::BinaryOp { left, op, right } => {
            let operator = match op {
                Op::Eq => "==",
                Op::NotEq => "!=",
                Op::Gt => ">",
                Op::GtEq => ">=",
                Op::Lt => "<",
                Op::LtEq => "<=",
                _ => return Err("sql_unsupported"),
            };
            let (left, right) = (inner(left), inner(right));
            let first = matches!(left, Expr::Identifier(_) | Expr::CompoundIdentifier(_));
            let (column, literal) = if first { (left, right) } else { (right, left) };
            let (name, true) = resolve(column)? else {
                return Err("sql_unsupported");
            };
            let literal = if dialect == "postgres" {
                super::int8_operand(literal).unwrap_or(literal)
            } else {
                literal
            };
            let number = if !parameters.is_empty()
                && let Expr::Value(v) = literal
                && let Value::Placeholder(marker) = &v.value
            {
                let pos = marker
                    .strip_prefix('$')
                    .and_then(|digits| digits.parse::<usize>().ok())
                    .filter(|&i| i > 0 && *marker == format!("${i}"))
                    .ok_or("sql_parameters")?;
                parameters.get(pos - 1).ok_or("sql_parameters")?.clone()
            } else {
                integer(literal)?
            };
            let (a, b) = if first {
                (name, number)
            } else {
                (number, name)
            };
            Ok(format!("{a} {operator} {b}"))
        }
        _ => Err("sql_unsupported"),
    }
}
