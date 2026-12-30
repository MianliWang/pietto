//! Mirror of `pietto.semantic.constants` (`src/pietto/semantic/constants.py`, 476 lines; Pietto 191f0eed).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CastExpr, ConstantDef, Date, DateTime, Definition, Expr, GroupByItem, Id, LiteralExpr,
    LiteralOrigin, LiteralValue, ModuleDeclarationKind, NameExpr, NameOrDotted, Node, NodeId,
    Nullability, OrderItem, Script, SelectItem, Span, TypeArgument, TypeExpr, UnaryExpr, ValuesRow,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pyvalue::decimal::PyDecimal;
use pyvalue::{PyInt, PyStr};

use crate::_builtin_shadows::_SHADOWABLE;
use crate::py::TableDefOrQueryDef;
use crate::semantic::analyzer::_decimal_precision_scale_fact;
use crate::semantic::constant_numbers::ConstantNumber;
use crate::semantic::expressions::{TypeMap, declaring_digits, encloses};
use crate::semantic::inline_functions::{
    _RESERVED_NAMES, _children, _def_call_name, _rebuild, _text, _tree_nodes, DefTemplate,
    OccurrenceObserver,
};
use crate::semantic::model::SemanticModel;

/// py: `semantic/constants.py:49`
pub const CONSTANT_CODE: &str = "PIE-S2391";

/// py: `semantic/constants.py:50`
pub const _TYPES: &[&str] = &[
    "Bool",
    "Int",
    "Float",
    "Decimal",
    "Text",
    "Date",
    "Timestamp",
];

/// py: `semantic/constants.py:51`
pub const _TYPE_MESSAGE: &str = "A constant is `Bool`, `Int`, `Float`, `Decimal`, `Text`, `Date` or `Timestamp`, without `| None`.";

/// py: `semantic/constants.py:56`
pub const _SOURCE_FORMS: &[(&str, &str)] = &[
    ("Bool", "`True` or `False`"),
    (
        "Int",
        "an integer such as `10` or `-10`, from -9223372036854775808 to 9223372036854775807",
    ),
    ("Float", "a number such as `1.5`, `-1.5` or `2`"),
    (
        "Decimal",
        "a number of at most 65 digits such as `1.5`, `-1.5` or `2`, or `Decimal(\"1.5\")`",
    ),
    ("Text", "a Text literal such as `\"EU\"`"),
    (
        "Date",
        "a Text literal `\"YYYY-MM-DD\"` from 1000-01-01 to 9999-12-31",
    ),
    (
        "Timestamp",
        "a Text literal `\"YYYY-MM-DD HH:MM:SS\"`, with up to six fractional digits, from 1000-01-01 00:00:00 to 9999-12-31 23:59:59.499999",
    ),
];

/// py: `semantic/constants.py:66`
pub const _VALUE_FORMS: &[(&str, &str)] = &[
    ("Bool", "True or False"),
    (
        "Int",
        "an integer such as 10 or -10, from -9223372036854775808 to 9223372036854775807",
    ),
    ("Float", "a number such as 1.5, -1.5 or 2"),
    ("Decimal", "a number such as 1.5, -1.5 or 2"),
    ("Text", "UTF-8 text"),
    ("Date", "YYYY-MM-DD from 1000-01-01 to 9999-12-31"),
    (
        "Timestamp",
        "YYYY-MM-DD HH:MM:SS, with up to six fractional digits, from 1000-01-01 00:00:00 to 9999-12-31 23:59:59.499999",
    ),
];

/// py: `semantic/constants.py:82`
pub const _MAX_NUMBER_LENGTH: usize = 4096;

/// py: `semantic/constants.py:83` — `datetime(9999, 12, 31, 23, 59, 59, 499999)`.
pub const _LAST_TIMESTAMP: DateTime = DateTime {
    date: Date {
        year: 9999,
        month: 12,
        day: 31,
    },
    hour: 23,
    minute: 59,
    second: 59,
    microsecond: 499_999,
};

/// py: `semantic/constants.py:86` — every builtin call name: a constant named
/// so would read as the constant alone and as the builtin when called.
pub static _BUILTIN_CALL_NAMES: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let mut names = _RESERVED_NAMES.clone();
    names.extend(_SHADOWABLE.iter().map(|name| (*name).to_owned()));
    names
});

/// py: `semantic/constants.py:89` — the fields that declare a name another
/// read could mean, on any node but the reads and type references themselves.
pub const _DECLARING_FIELDS: &[&str] = &[
    "name",
    "alias",
    "binding_name",
    "target_binding_name",
    "local_name",
];

/// py: `semantic/constants.py:96`
pub const _NAME_READS: &[&str] = &[
    "NameExpr",
    "ParameterRefExpr",
    "TypeExpr",
    "TypeArgument",
    "Annotation",
    "NamedWindowReference",
];

/// py: `semantic/constants.py:107` — `bool | int | float | str | date`: the
/// literal values, as a [`LiteralExpr`] holds them.
pub type _Value = LiteralValue;

fn form(table: &[(&str, &'static str)], type_name: &str) -> &'static str {
    table
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, text)| *text)
        .expect("a constant type")
}

/// py: `semantic/constants.py:110`
pub fn _admitted_type(ast: &Ast, declared: Id<TypeExpr>) -> Option<String> {
    let node = ast.get(declared);
    (_TYPES.contains(&node.name.as_str())
        && (node.arguments.is_empty() || _decimal_precision_scale_fact(ast, declared).0.is_some())
        && node.nullability != Nullability::Nullable)
        .then(|| node.name.clone())
}

/// The precision and scale of a Decimal constant.
type Digits = Option<(i64, i64)>;

/// The digits of the Decimal constant `constant`, whose source value is `value`: those that its
/// type writes, else those of the value.
fn decimal_digits(ast: &Ast, constant: &ConstantDef, value: &_Value) -> Digits {
    if ast.get(constant.r#type).name != "Decimal" {
        return None;
    }
    if let (Some(declared), _) = _decimal_precision_scale_fact(ast, constant.r#type) {
        return Some((declared.precision, declared.scale));
    }
    let (precision, scale) = ConstantNumber::literal(value)?.precision_scale();
    Some((i64::try_from(precision).ok()?, i64::try_from(scale).ok()?))
}

/// The type, the value and, for a Decimal, the digits of `constant`; None where one is not
/// admitted.
pub fn declared_value(ast: &Ast, constant: &ConstantDef) -> Option<(String, _Value, Digits)> {
    let type_name = _admitted_type(ast, constant.r#type)?;
    let value = _source_value(ast, &type_name, constant.value)?;
    let digits = decimal_digits(ast, constant, &value);
    (misfit(digits, &value).is_none()).then_some((type_name, value, digits))
}

/// What `value` needs that the digits of a Decimal constant do not hold.
fn misfit(digits: Digits, value: &_Value) -> Option<String> {
    let (precision, scale) = digits?;
    ConstantNumber::literal(value)?.misfit(precision, scale)
}

/// py: `semantic/constants.py:120` — `type(value) is int` and in the signed
/// 64-bit range: the caller passes `Some` for an int.
pub fn _int64(value: Option<&PyInt>) -> bool {
    value.is_some_and(|value| value.decimal_unlimited().parse::<i64>().is_ok())
}

pub(crate) fn negated(value: &PyInt) -> PyInt {
    let text = value.decimal_unlimited();
    match text.strip_prefix('-') {
        Some(digits) => PyInt::from_decimal(false, digits),
        None => PyInt::from_decimal(true, &text),
    }
    .expect("decimal digits")
}

/// `-?[0-9](?:_?[0-9])*` (`fullmatch`).
fn int_text(text: &str) -> bool {
    digit_groups(text.strip_prefix('-').unwrap_or(text))
}

/// `[0-9](?:_?[0-9])*` (`fullmatch`).
fn digit_groups(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty()
        && bytes[0].is_ascii_digit()
        && bytes[bytes.len() - 1].is_ascii_digit()
        && bytes.iter().all(|b| b.is_ascii_digit() || *b == b'_')
        && !text.contains("__")
}

/// `-?[0-9](?:_?[0-9])*\.[0-9](?:_?[0-9])*` (`fullmatch`).
fn float_text(text: &str) -> bool {
    text.split_once('.')
        .is_some_and(|(whole, fraction)| int_text(whole) && digit_groups(fraction))
}

/// `[0-9]{n}` at `text[at..at + n]`.
fn digits_at(text: &[u8], at: usize, n: usize) -> Option<u32> {
    let part = text.get(at..at + n)?;
    part.iter().all(u8::is_ascii_digit).then(|| {
        part.iter()
            .fold(0, |value, digit| value * 10 + u32::from(digit - b'0'))
    })
}

/// py: `semantic/constants.py:124` — the number a `--set` text spells, when
/// it is one Int (`dotted = false`) literal or one with a dot, its digits as written.
pub fn _number(text: &str, dotted: bool) -> Option<_Value> {
    if text.chars().count() > _MAX_NUMBER_LENGTH {
        return None;
    }
    let clean = text.replace('_', "");
    if dotted {
        if !float_text(text) {
            return None;
        }
        PyDecimal::from_literal(&clean).map(|value| LiteralValue::Decimal(value.into()))
    } else {
        if !int_text(text) {
            return None;
        }
        let (negative, digits) = match clean.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, clean.as_str()),
        };
        Some(LiteralValue::Int(
            PyInt::from_decimal(negative, digits).expect("decimal digits"),
        ))
    }
}

/// py: `semantic/constants.py:133` — the `Date` or `Timestamp` a Text literal
/// or `--set` value spells (`date.fromisoformat`/`datetime.fromisoformat` on
/// CPython 3.13 for the shapes the patterns admit).
pub fn _temporal(type_name: &str, text: &str) -> Option<_Value> {
    let bytes = text.as_bytes();
    let date = |bytes: &[u8]| -> Option<Date> {
        if bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        let year = digits_at(bytes, 0, 4)?;
        let month = digits_at(bytes, 5, 2)?;
        let day = digits_at(bytes, 8, 2)?;
        Date::new(
            u16::try_from(year).ok()?,
            u8::try_from(month).ok()?,
            u8::try_from(day).ok()?,
        )
    };
    let value = match type_name {
        // `[0-9]{4}-[0-9]{2}-[0-9]{2}`
        "Date" if bytes.len() == 10 => {
            // The pattern matched only when every non-dash place is a digit.
            if !(digits_at(bytes, 0, 4).is_some()
                && bytes[4] == b'-'
                && digits_at(bytes, 5, 2).is_some()
                && bytes[7] == b'-'
                && digits_at(bytes, 8, 2).is_some())
            {
                return None;
            }
            LiteralValue::Date(date(bytes)?)
        }
        // `[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,6})?`
        "Timestamp" if bytes.len() == 19 || (21..=26).contains(&bytes.len()) => {
            let shape = digits_at(bytes, 0, 4).is_some()
                && bytes[4] == b'-'
                && digits_at(bytes, 5, 2).is_some()
                && bytes[7] == b'-'
                && digits_at(bytes, 8, 2).is_some()
                && bytes[10] == b' '
                && digits_at(bytes, 11, 2).is_some()
                && bytes[13] == b':'
                && digits_at(bytes, 14, 2).is_some()
                && bytes[16] == b':'
                && digits_at(bytes, 17, 2).is_some()
                && (bytes.len() == 19
                    || (bytes[19] == b'.' && digits_at(bytes, 20, bytes.len() - 20).is_some()));
            if !shape {
                return None;
            }
            let date = date(bytes)?;
            let hour = u8::try_from(digits_at(bytes, 11, 2)?).ok()?;
            let minute = u8::try_from(digits_at(bytes, 14, 2)?).ok()?;
            let second = u8::try_from(digits_at(bytes, 17, 2)?).ok()?;
            // 3.13 refuses 24:00 (3.14 would roll it over: LB-3).
            if hour > 23 || minute > 59 || second > 59 {
                return None;
            }
            let microsecond = if bytes.len() == 19 {
                0
            } else {
                let fraction = &text[20..];
                format!("{fraction:0<6}").parse().expect("six digits")
            };
            let value = DateTime {
                date,
                hour,
                minute,
                second,
                microsecond,
            };
            if timestamp_key(&value) > timestamp_key(&_LAST_TIMESTAMP) {
                return None;
            }
            LiteralValue::DateTime(value)
        }
        _ => return None,
    };
    let year = match &value {
        LiteralValue::Date(date) => date.year,
        LiteralValue::DateTime(value) => value.date.year,
        _ => unreachable!("a temporal value"),
    };
    (year >= 1000).then_some(value)
}

/// The UUID that `text` writes: 32 hexadecimal digits of any case as 8-4-4-4-12, the one form that
/// each target reads alike.
#[must_use]
pub fn uuid(text: &str) -> Option<u128> {
    let written = text.len() == 36
        && (text.bytes().enumerate()).all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        });
    written.then(|| u128::from_str_radix(&text.replace('-', ""), 16).ok())?
}

/// What is wrong with a text beside a UUID that spells none. It quotes no more than the longest
/// spelling of a UUID has, `urn:uuid:` before 36 characters: a constant is quoted at each use.
#[must_use]
pub fn no_uuid(text: &str) -> Option<String> {
    if uuid(text).is_some() {
        return None;
    }
    let shown: String = text.chars().take(45).collect();
    let cut = if shown.len() < text.len() { "..." } else { "" };
    Some(format!(
        "\"{shown}{cut}\" is no UUID; write 32 hexadecimal digits as 8-4-4-4-12"
    ))
}

/// Whether a `Text` literal beside a value of the type `tag` spells one.
#[must_use]
pub fn spells(tag: &str, text: &str) -> bool {
    match tag {
        "UUID" => uuid(text).is_some(),
        // The check has refused each text that is no label.
        "Enum" => true,
        _ => _temporal(tag, text).is_some(),
    }
}

/// The operands of one comparison, range, membership or `same_value` that are `Text` literals
/// beside a `Date`, a `Timestamp` or a `UUID` and compare as the value that they spell, each with
/// that type, or that are labels beside an `enum`. An operand is its type, `Enum` for each `enum`,
/// and, where it is a literal, its text.
pub fn civil_literals(operands: &[(&str, Option<&str>)]) -> Vec<Option<&'static str>> {
    let civil = operands.iter().find_map(|(tag, _)| match *tag {
        "Date" => Some("Date"),
        "Timestamp" => Some("Timestamp"),
        "UUID" => Some("UUID"),
        "Enum" => Some("Enum"),
        _ => None,
    });
    (operands.iter())
        .map(|(tag, text)| {
            civil.filter(|civil| *tag == "Text" && text.is_some_and(|text| spells(civil, text)))
        })
        .collect()
}

fn timestamp_key(value: &DateTime) -> (u16, u8, u8, u8, u8, u8, u32) {
    (
        value.date.year,
        value.date.month,
        value.date.day,
        value.hour,
        value.minute,
        value.second,
        value.microsecond,
    )
}

/// `value`, a number, as a Decimal of at most `LITERAL_DIGITS` digits.
fn decimal(value: &_Value) -> Option<_Value> {
    ConstantNumber::literal(value)?;
    Some(value.typed("Decimal"))
}

/// The number that `Decimal("...")` writes, which a Decimal constant takes too.
fn decimal_call(ast: &Ast, expression: Expr) -> Option<_Value> {
    let Expr::CallExpr(id) = expression else {
        return None;
    };
    let call = ast.get(id);
    let (NameOrDotted::NameExpr(callee), [Expr::LiteralExpr(argument)]) =
        (call.callee, &call.arguments[..])
    else {
        return None;
    };
    match &ast.get(*argument).value {
        LiteralValue::Str(text) if ast.get(callee).name == "Decimal" => {
            decimal(&_number(text, true).or_else(|| _number(text, false))?)
        }
        _ => None,
    }
}

/// py: `semantic/constants.py:150` — the value of a constant's initializer
/// when it is one literal of its type: a negative number is a minus sign
/// before the literal.
pub fn _source_value(ast: &Ast, type_name: &str, expression: Expr) -> Option<_Value> {
    let mut negative = false;
    let mut expression = expression;
    if type_name == "Decimal"
        && let Some(value) = decimal_call(ast, expression)
    {
        return Some(value);
    }
    if matches!(type_name, "Int" | "Float" | "Decimal")
        && let Expr::UnaryExpr(id) = expression
        && ast.get(id).operator == "-"
    {
        negative = true;
        expression = ast.get(id).operand;
    }
    let Expr::LiteralExpr(id) = expression else {
        return None;
    };
    let value = &ast.get(id).value;
    match (type_name, value) {
        ("Bool", LiteralValue::Bool(_)) => Some(value.clone()),
        ("Bool", _) => None,
        ("Int", LiteralValue::Int(int)) => {
            let signed = if negative { negated(int) } else { int.clone() };
            _int64(Some(&signed)).then_some(LiteralValue::Int(signed))
        }
        ("Int", _) => None,
        ("Float", value) => {
            let float = value.typed("Float").binary64()?;
            float
                .is_finite()
                .then_some(LiteralValue::Float(if negative { -float } else { float }))
        }
        ("Decimal", LiteralValue::Int(_) | LiteralValue::Decimal(_)) => {
            let LiteralValue::Decimal(value) = decimal(value)? else {
                return None;
            };
            let sign = if negative { "-" } else { "" };
            let value = PyDecimal::from_literal(&format!("{sign}{}", value.format_f()))?;
            Some(LiteralValue::Decimal(value.into()))
        }
        ("Decimal", _) => None,
        ("Text", LiteralValue::Str(_)) => Some(value.clone()),
        (_, LiteralValue::Str(text)) => _temporal(type_name, text),
        _ => None,
    }
}

/// py: `semantic/constants.py:175` — the value a `--set` text spells, read as
/// a literal of the type. A text holding a lone surrogate is no value of any type: Python's
/// Text branch fails `encode("utf-8")`, and no other pattern matches a surrogate.
pub fn _set_value(type_name: &str, text: &PyStr) -> Option<_Value> {
    let text = text.as_str()?;
    match type_name {
        "Bool" => match text {
            "True" | "true" => Some(LiteralValue::Bool(true)),
            "False" | "false" => Some(LiteralValue::Bool(false)),
            _ => None,
        },
        "Int" => _number(text, false).filter(|value| match value {
            LiteralValue::Int(int) => _int64(Some(int)),
            _ => false,
        }),
        "Float" => {
            _number(text, true).or_else(|| _number(text, false))?;
            // From the text: `-0` is the negative zero here, as it is in a file.
            let value: f64 = text.replace('_', "").parse().ok()?;
            value.is_finite().then_some(LiteralValue::Float(value))
        }
        "Decimal" => decimal(&_number(text, true).or_else(|| _number(text, false))?),
        "Text" => Some(LiteralValue::Str(text.into())),
        _ => _temporal(type_name, text),
    }
}

/// The text of a constant's value: `_set_value` reads it back as the same value.
pub fn value_text(value: &_Value) -> String {
    match value {
        LiteralValue::Bool(true) => "True".to_owned(),
        LiteralValue::Bool(false) => "False".to_owned(),
        LiteralValue::Int(value) => value.decimal_unlimited(),
        LiteralValue::Float(value) => {
            let text = value.to_string();
            if text.contains('.') {
                text
            } else {
                text + ".0"
            }
        }
        LiteralValue::Decimal(value) => value.format_f(),
        LiteralValue::Str(value) => value.to_string(),
        LiteralValue::Date(value) => value.isoformat(),
        LiteralValue::DateTime(value) => value.isoformat().replacen('T', " ", 1),
        _ => String::new(),
    }
}

/// py: `semantic/constants.py:194` — the expression a read of a constant of
/// `value` stands for, as it would be written there: a negative number keeps
/// its minus sign, as `-0.0` does. Its type is the declared one, whatever stands beside it: a
/// Decimal has the digits `digits`, and an `Int` those of any `Int`. The constant's value stands at
/// `declared`.
pub fn _expression(
    ast: &mut Ast,
    type_name: &str,
    value: &_Value,
    digits: Option<(i64, i64)>,
    span: &Span,
    declared: &Span,
) -> Expr {
    if let Some((precision, scale)) = digits {
        return decimal_expression(ast, value, precision, scale, span)
            .expect("a constant fits its digits");
    }
    let negative = match (type_name, value) {
        ("Int", LiteralValue::Int(int)) => int.decimal_unlimited().starts_with('-'),
        ("Float", LiteralValue::Float(float)) => float.is_sign_negative(),
        _ => false,
    };
    if negative {
        let positive = match value {
            LiteralValue::Int(int) => LiteralValue::Int(negated(int)),
            LiteralValue::Float(float) => LiteralValue::Float(-float),
            _ => unreachable!("a negative number"),
        };
        let operand = declared_literal(ast, positive, span, declared);
        let unary = ast
            .push_checked(UnaryExpr {
                span: span.clone(),
                operator: "-".to_owned(),
                operand,
            })
            .expect("a unary minus");
        return Expr::UnaryExpr(unary);
    }
    declared_literal(ast, value.clone(), span, declared)
}

/// A literal of a declared type: its digits say nothing about its type, and no value beside it
/// changes it.
fn declared_literal(ast: &mut Ast, value: LiteralValue, span: &Span, declared: &Span) -> Expr {
    let literal = literal(ast, value, span);
    ast.name_literal(literal.raw(), LiteralOrigin::Constant);
    ast.declare_literal(literal.raw(), Arc::new([declared.clone()]));
    literal
}

fn literal(ast: &mut Ast, value: LiteralValue, span: &Span) -> Expr {
    Expr::LiteralExpr(
        ast.push_checked(LiteralExpr {
            span: span.clone(),
            value,
        })
        .expect("a literal"),
    )
}

/// `Decimal(value, precision, scale)`, its literal written with every decimal place of its type.
fn decimal_expression(
    ast: &mut Ast,
    value: &_Value,
    precision: i64,
    scale: i64,
    span: &Span,
) -> Option<Expr> {
    let places = usize::try_from(scale).ok()?;
    let (negative, number) = ConstantNumber::literal(value)?
        .at_scale(places)?
        .written()?;
    let mut operand = literal(ast, number, span);
    if negative {
        operand = Expr::UnaryExpr(ast.push(UnaryExpr {
            span: span.clone(),
            operator: "-".to_owned(),
            operand,
        }));
    }
    Some(decimal_cast(ast, operand, precision, scale, &|| {
        span.clone()
    }))
}

/// Express a checked Decimal conversion in a compiler-written expression.
pub(crate) fn decimal_cast(
    ast: &mut Ast,
    operand: Expr,
    precision: i64,
    scale: i64,
    place: &dyn Fn() -> Span,
) -> Expr {
    let mut digit = |number: i64| {
        let value = literal(ast, LiteralValue::Int(PyInt::from(number)), &place());
        ast.push(TypeArgument {
            span: place(),
            name: None,
            value,
        })
    };
    let arguments = vec![digit(precision), digit(scale)];
    let target = ast.push(TypeExpr {
        span: place(),
        name: "Decimal".to_owned(),
        arguments,
        nullability: Nullability::Implicit,
    });
    Expr::CastExpr(ast.push(CastExpr {
        span: place(),
        value: operand,
        target,
    }))
}

/// py: `semantic/constants.py:210` — `script` with each `--set NAME=VALUE`
/// written as the value of every constant `NAME`; the usage message (Python's
/// `ValueError`) for a name that no constant declares or a value that is no
/// literal of its type. A constant of a type that has no constants, or whose
/// source value is no literal of its type, keeps its source value, whose
/// error analysis reports: `--set` changes a value, never whether the file
/// is valid.
///
/// # Errors
/// The `ValueError` message.
pub fn override_constants(
    ast: &mut Ast,
    script: Id<Script>,
    settings: &[(PyStr, PyStr)],
) -> Result<Id<Script>, PyStr> {
    let mut constants = ast.get(script).constants.clone();
    for (name, text) in settings {
        let found: Vec<usize> = (0..constants.len())
            .filter(|index| *name == ast.get(constants[*index]).name.as_str())
            .collect();
        let usage = |tail: &[&PyStr]| {
            let mut message = PyStr::from("--set ");
            message.push_pystr(name);
            tail.iter().for_each(|part| message.push_pystr(part));
            message
        };
        if found.is_empty() {
            return Err(usage(&[
                &PyStr::from(": no top-level constant "),
                name,
                &PyStr::from(" is declared"),
            ]));
        }
        for index in found {
            let constant = ast.get(constants[index]).clone();
            let Some(type_name) = _admitted_type(ast, constant.r#type) else {
                continue;
            };
            let source = _source_value(ast, &type_name, constant.value);
            let digits = (source.as_ref()).and_then(|value| decimal_digits(ast, &constant, value));
            let shown = digits.map_or_else(
                || type_name.clone(),
                |(precision, scale)| format!("{type_name}({precision}, {scale})"),
            );
            let (Some(value), Some(utf8)) = (_set_value(&type_name, text), text.as_str()) else {
                return Err(usage(&[
                    &PyStr::from(": constant "),
                    name,
                    &PyStr::from(format!(
                        " has type {shown}; write {}",
                        form(_VALUE_FORMS, &type_name)
                    )),
                ]));
            };
            if let Some(needs) = misfit(digits, &value) {
                return Err(usage(&[
                    &PyStr::from(": constant "),
                    name,
                    &PyStr::from(format!(" has type {shown}, and the value {needs}")),
                ]));
            }
            if source.is_none() {
                continue;
            }
            let span = ast
                .node(constant.value.raw())
                .span()
                .expect("an expression is a Node")
                .clone();
            // As written in source: a Date or Timestamp is a Text literal.
            let mut r#type = constant.r#type;
            let value = if matches!(type_name.as_str(), "Date" | "Timestamp") {
                literal(ast, LiteralValue::Str(utf8.into()), &span)
            } else {
                let value = _expression(ast, &type_name, &value, digits, &span, &span);
                // A bare `Decimal` keeps the digits of the value in the file, and a constant
                // is a literal under its sign.
                if let Expr::CastExpr(cast) = value {
                    r#type = ast.get(cast).target;
                    ast.get(cast).value
                } else {
                    value
                }
            };
            constants[index] = ast
                .push_checked(ConstantDef {
                    value,
                    r#type,
                    ..constant
                })
                .expect("a constant");
        }
    }
    let mut copy = ast.get(script).clone();
    copy.constants = constants;
    Ok(ast.push_checked(copy).expect("a script"))
}

/// py: `semantic/constants.py:247` — every error of the constants of a single
/// file, in source order: a type or value that is not one literal of a
/// constant type, a repeated name (PIE-S2001), a name the file also declares
/// otherwise or a builtin call name, and a read that is a source connector
/// argument, a GROUP BY or ORDER BY key or an unnamed SELECT item.
pub fn constant_diagnostics(ast: &Ast, script: Id<Script>) -> Vec<Arc<Diagnostic>> {
    let root = ast.get(script);
    if root.constants.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let declared = _declared_names(ast, script);
    for constant in &root.constants {
        let constant = ast.get(*constant);
        match _admitted_type(ast, constant.r#type) {
            None => {
                let decimal = _decimal_precision_scale_fact(ast, constant.r#type);
                let message = match &decimal {
                    (_, Some(_)) => {
                        "A constant's `Decimal(p, s)` has a p from 1 to 65 and an s from 0 to p."
                    }
                    _ => _TYPE_MESSAGE,
                };
                found.push(_error(
                    CONSTANT_CODE,
                    message,
                    &ast.get(constant.r#type).span,
                ));
            }
            Some(type_name) => {
                let value = _source_value(ast, &type_name, constant.value);
                let refused = |message: &str| {
                    _error(CONSTANT_CODE, message, span_of(ast, constant.value.raw()))
                };
                found.extend(match &value {
                    None => Some(refused(&format!(
                        "Constant `{}` takes one `{type_name}` literal: {}.",
                        constant.name,
                        form(_SOURCE_FORMS, &type_name)
                    ))),
                    Some(value) => {
                        misfit(decimal_digits(ast, constant, value), value).map(|needs| {
                            let refusal = refused(&format!(
                                "Constant `{}` does not fit its type: it {needs}.",
                                constant.name
                            ));
                            declaring_digits(ast, refusal, &needs, constant.r#type)
                        })
                    }
                });
            }
        }
        if seen.contains(&constant.name) {
            found.push(_error(
                "PIE-S2001",
                &format!(
                    "Duplicate symbol name in constant namespace: {}",
                    constant.name
                ),
                &constant.span,
            ));
        } else if declared.contains(&constant.name) {
            found.push(_error(
                CONSTANT_CODE,
                &format!(
                    "Constant `{}` is also declared as another name in this file; give the constant a name of its own.",
                    constant.name
                ),
                &constant.span,
            ));
        } else if _BUILTIN_CALL_NAMES.contains(&constant.name) {
            found.push(_error(
                CONSTANT_CODE,
                &format!(
                    "Constant `{}` has the name of a built-in function; give the constant a name of its own.",
                    constant.name
                ),
                &constant.span,
            ));
        }
        seen.insert(constant.name.clone());
    }
    let names = seen;
    // What a source reads is part of its identity, never a constant's value.
    for definition in &root.definitions {
        if let Definition::SourceDef(source) = *definition {
            for node in _tree_nodes(ast, ast.get(source).connector.raw()) {
                if let Some(read) = name_read(ast, node, &names) {
                    found.push(_error(
                        CONSTANT_CODE,
                        &format!(
                            "Constant `{}` is no source connector argument; a source names what it reads with a literal written there.",
                            read.name
                        ),
                        &read.span,
                    ));
                }
            }
        }
    }
    for node in tree_nodes_without_constants(ast, script) {
        if let Some(read) = _key_read(ast, node, &names) {
            found.push(_error(
                CONSTANT_CODE,
                &format!(
                    "Constant `{}` is no GROUP BY or ORDER BY key; a key reads a field or an output.",
                    read.name
                ),
                &read.span,
            ));
        } else if let Some(item) = ast.cast::<SelectItem>(node) {
            let item = ast.get(item);
            if item.alias.is_none()
                && let Some(read) = name_read(ast, item.expression.raw(), &names)
            {
                let name = &read.name;
                found.push(_error(
                    CONSTANT_CODE,
                    &format!(
                        "A SELECT item that reads only constant `{name}` needs its own name, such as `value = {name}`."
                    ),
                    &item.span,
                ));
            }
        }
    }
    // A stable sort, as `sorted` is.
    found.sort_by(|a: &Arc<Diagnostic>, b: &Arc<Diagnostic>| {
        let key = |item: &Arc<Diagnostic>| {
            (
                item.location.path.clone().unwrap_or_default(),
                item.location.line,
                item.location.column,
                item.code.clone(),
            )
        };
        key(a).cmp(&key(b))
    });
    found
}

/// The walk of `_tree_nodes(_without_constants(script))`: the script's
/// constants are not visited (the root stands for the replaced script).
fn tree_nodes_without_constants(ast: &Ast, script: Id<Script>) -> Vec<NodeId> {
    let constants: BTreeSet<NodeId> = ast
        .get(script)
        .constants
        .iter()
        .map(|constant| constant.raw())
        .collect();
    let mut found = vec![script.raw()];
    for child in _children(ast, script.raw()) {
        if !constants.contains(&child) {
            found.extend(_tree_nodes(ast, child));
        }
    }
    found
}

fn span_of(ast: &Ast, node: NodeId) -> &Span {
    ast.node(node).span().expect("a Node has a span")
}

/// py: `semantic/constants.py:352` — `script` without its constants, each
/// read replaced by its value at the read's span; `constant_diagnostics`
/// found no error.
pub fn substitute_constants(
    ast: &mut Ast,
    script: Id<Script>,
    occurrence_observer: Option<OccurrenceObserver<'_>>,
) -> Id<Script> {
    if ast.get(script).constants.is_empty() {
        return script;
    }
    let mut values = IndexMap::new();
    for constant in ast.get(script).constants.clone() {
        let constant = ast.get(constant);
        let read = ConstantRead::new(ast, constant).expect("a valid constant");
        values.insert(constant.name.clone(), read);
    }

    let mut visit = |ast: &mut Ast, original: NodeId, rebuilt: NodeId| -> NodeId {
        // A VALUES cell takes a fixed literal only: a name there keeps its refusal.
        if ast.cast::<ValuesRow>(original).is_some() {
            return original;
        }
        if let Some(name) = ast.cast::<NameExpr>(rebuilt)
            && let Some(read) = values.get(&ast.get(name).name)
        {
            let span = ast.get(name).span.clone();
            return read.at(ast, &span).raw();
        }
        rebuilt
    };
    let root = _without_constants(ast, script);
    let rebuilt = _rebuild(ast, root.raw(), &mut visit, occurrence_observer);
    ast.cast::<Script>(rebuilt).expect("a script")
}

/// What stands in place of a read of a constant.
pub(crate) struct ConstantRead {
    type_name: String,
    value: _Value,
    digits: Digits,
    /// One literal is read as it is: a project whose SQL casts a literal before its sign holds the
    /// minimum Int so.
    one: bool,
    declared: Span,
}

impl ConstantRead {
    /// None where `constant` is not valid.
    pub(crate) fn new(ast: &Ast, constant: &ConstantDef) -> Option<Self> {
        let (type_name, value, digits) = declared_value(ast, constant)?;
        Some(Self {
            type_name,
            value,
            digits,
            one: digits.is_none() && matches!(constant.value, Expr::LiteralExpr(_)),
            declared: span_of(ast, constant.value.raw()).clone(),
        })
    }

    pub(crate) fn at(&self, ast: &mut Ast, span: &Span) -> Expr {
        let (value, declared) = (&self.value, &self.declared);
        if self.one {
            return declared_literal(ast, value.clone(), span, declared);
        }
        _expression(ast, &self.type_name, value, self.digits, span, declared)
    }
}

/// py: `semantic/constants.py:383`
pub fn _without_constants(ast: &mut Ast, script: Id<Script>) -> Id<Script> {
    let mut copy = ast.get(script).clone();
    copy.constants = Vec::new();
    ast.push_checked(copy).expect("a script")
}

/// py: `semantic/constants.py:387` — the `NameExpr` that reads one of `names`.
pub fn _reads(ast: &Ast, expression: NodeId, names: &BTreeSet<String>) -> bool {
    name_read(ast, expression, names).is_some()
}

fn name_read<'a>(ast: &'a Ast, node: NodeId, names: &BTreeSet<String>) -> Option<&'a NameExpr> {
    let read = ast.get(ast.cast::<NameExpr>(node)?);
    names.contains(&read.name).then_some(read)
}

/// py: `semantic/constants.py:391`
pub fn _key_read<'a>(ast: &'a Ast, node: NodeId, names: &BTreeSet<String>) -> Option<&'a NameExpr> {
    let key = if let Some(item) = ast.cast::<GroupByItem>(node) {
        ast.get(item).key.raw()
    } else {
        ast.get(ast.cast::<OrderItem>(node)?).expression.raw()
    };
    name_read(ast, key, names)
}

/// py: `semantic/constants.py:401` — every name the file declares other than
/// its constants: definitions, fields, parameters, lets, outputs, windows,
/// bindings and imports.
pub fn _declared_names(ast: &Ast, script: Id<Script>) -> BTreeSet<String> {
    use pietto_ast::ast_nodes::FieldValue;

    let mut found = BTreeSet::new();
    let mut pending: Vec<FieldValue> = ast
        .fields(script.raw())
        .into_iter()
        .filter(|(name, _)| *name != "constants")
        .map(|(_, value)| value)
        .collect();
    while let Some(value) = pending.pop() {
        let raw = match value {
            FieldValue::Leaf => continue,
            FieldValue::Tuple(items) => {
                pending.extend(items);
                continue;
            }
            FieldValue::Node(raw) => raw,
        };
        // The `str` fields named in `_DECLARING_FIELDS`, outside `_NAME_READS`.
        let name: Option<&String> = match ast.node(raw) {
            Node::AnyExpr(node) => Some(&node.binding_name),
            Node::BlockRelationDef(node) => Some(&node.name),
            Node::CaptureClause(node) => Some(&node.name),
            Node::CheckDef(node) => Some(&node.name),
            Node::ConstantDef(node) => Some(&node.name),
            Node::ConstraintDef(node) => Some(&node.name),
            Node::DeriveDef(node) => Some(&node.name),
            Node::EnumDef(node) => Some(&node.name),
            // An export of a constant names it, and declares nothing.
            Node::ExportItem(node) => (node.declaration_kind != ModuleDeclarationKind::Constant)
                .then_some(&node.local_name),
            Node::FieldDef(node) => Some(&node.name),
            Node::FromClause(node) => node.binding_name.as_ref(),
            Node::FunctionDef(node) => Some(&node.name),
            Node::GeneratorExpr(node) => Some(&node.binding_name),
            // The import itself refuses the name of a def, a relationship or a constant.
            Node::ImportItem(node) => (!matches!(
                node.declaration_kind,
                ModuleDeclarationKind::Def
                    | ModuleDeclarationKind::Relationship
                    | ModuleDeclarationKind::Constant
            ))
            .then(|| node.local_name.as_ref().unwrap_or(&node.exported_name)),
            Node::IndexDef(node) => Some(&node.name),
            Node::JoinClause(node) => Some(&node.target_binding_name),
            Node::LetBinding(node) => Some(&node.name),
            Node::LetRelationDef(node) => Some(&node.name),
            Node::ModelMemberDef(node) => Some(&node.name),
            Node::ModelPathDef(node) => Some(&node.name),
            Node::NamedWindowDeclaration(node) => Some(&node.name),
            Node::Parameter(node) => Some(&node.name),
            Node::QueryDef(node) => Some(&node.name),
            Node::QueryLetDeclaration(node) => Some(&node.name),
            Node::QueryParameter(node) => Some(&node.name),
            Node::RelationshipEndpoint(node) => Some(&node.local_name),
            Node::RelationshipMetadata(node) => Some(&node.name),
            Node::RelationshipParameter(node) => Some(&node.name),
            Node::RelationshipTemplate(node) => Some(&node.name),
            // A fixed point carries the incoming key only in its generated
            // projections. It does not declare those names in the file.
            Node::SelectItem(node) => node.alias.as_ref().filter(|alias| {
                node.span.occurrence == 0
                    || !matches!(
                        alias.as_str(),
                        "edge_key" | "edge_key_1" | "edge_key_2" | "edge_key_3" | "edge_key_4"
                    )
            }),
            Node::SetRelationDef(node) => Some(&node.name),
            Node::ShapeDef(node) => Some(&node.name),
            Node::SourceDef(node) => Some(&node.name),
            Node::TableDef(node) => Some(&node.name),
            Node::TableFunctionFromClause(node) => Some(&node.binding_name),
            Node::TableFunctionRelationDef(node) => Some(&node.name),
            Node::TypeDef(node) => Some(&node.name),
            Node::UniqueDef(node) => Some(&node.name),
            Node::UnnestRelationDef(node) => Some(&node.name),
            Node::ValuesColumn(node) => Some(&node.name),
            Node::ValuesRelationDef(node) => Some(&node.name),
            _ => None,
        };
        found.extend(name.cloned());
        pending.extend(ast.fields(raw).into_iter().map(|(_, value)| value));
    }
    found
}

/// py: `semantic/constants.py:431` — PIE-S2364 at each Int literal of a single
/// file outside the signed 64-bit range, a sign written directly before it
/// included, as a VALUES cell is read: SQL would compute such a value as a
/// decimal or fail. A literal within one of `decimals`, the literals that the
/// values beside them make a Decimal or a Float, is no Int.
pub fn int_literal_diagnostics(
    ast: &Ast,
    script: Id<Script>,
    decimals: &[Span],
) -> Vec<Arc<Diagnostic>> {
    let mut signed: BTreeSet<NodeId> = BTreeSet::new();
    let mut found = Vec::new();
    for node in _tree_nodes(ast, script.raw()) {
        let value = if let Some(unary) = ast.cast::<UnaryExpr>(node)
            && let Expr::LiteralExpr(operand) = ast.get(unary).operand
        {
            signed.insert(operand.raw());
            match &ast.get(operand).value {
                LiteralValue::Int(int) if ast.get(unary).operator == "-" => Some(negated(int)),
                LiteralValue::Int(int) => Some(int.clone()),
                _ => None,
            }
        } else if let Some(literal) = ast.cast::<LiteralExpr>(node)
            && !signed.contains(&node)
        {
            match &ast.get(literal).value {
                LiteralValue::Int(int) => Some(int.clone()),
                _ => None,
            }
        } else {
            continue;
        };
        if let Some(value) = value
            && !_int64(Some(&value))
            && !(decimals.iter()).any(|decimal| encloses(decimal, span_of(ast, node)))
        {
            found.push(_error(
                "PIE-S2364",
                &format!(
                    "Int literal {} is outside the signed 64-bit range from -9223372036854775808 to 9223372036854775807.",
                    value.repr().unwrap_or_else(|error| panic!("{error}"))
                ),
                span_of(ast, node),
            ));
        }
    }
    found
}

/// The number literals of `value_types` that are a Decimal or a Float, and PIE-S2364 at each that
/// its type does not hold: a Decimal has at most 65 digits, and a Float is finite.
pub fn number_literal_diagnostics(
    ast: &Ast,
    value_types: &TypeMap,
) -> (Vec<Span>, Vec<Arc<Diagnostic>>) {
    let mut spans = Vec::new();
    let mut found = Vec::new();
    for (expression, value_type) in value_types {
        let Expr::LiteralExpr(id) = expression else {
            continue;
        };
        let LiteralExpr { span, value } = ast.get(*id);
        if !matches!(value, LiteralValue::Int(_) | LiteralValue::Decimal(_)) {
            continue;
        }
        let message = match value_type.resolved_type.name.as_str() {
            "Decimal" if ConstantNumber::literal(value).is_none() => {
                match ast.literal_origin(id.raw()) {
                    Some(LiteralOrigin::Fixed) => {
                        "Decimal literal has too many digits: a Decimal holds at most 65 digits, \
                         and this calculation of numbers has more; round an operand first, \
                         round(x, n), such as round(a * b, 12) * c."
                    }
                    _ => "Decimal literal has too many digits: a Decimal holds at most 65 digits.",
                }
            }
            "Float" if !value.typed("Float").binary64().is_some_and(f64::is_finite) => {
                "Float literal is outside the range of a Float."
            }
            "Decimal" | "Float" => {
                spans.push(span.clone());
                continue;
            }
            _ => continue,
        };
        spans.push(span.clone());
        found.push(_error("PIE-S2364", message, span));
    }
    (spans, found)
}

/// The unsigned digit token that can form a signed Int only under a direct minus.
pub fn minimum_magnitude(ast: &Ast, node: NodeId) -> bool {
    static MAGNITUDE: LazyLock<PyInt> = LazyLock::new(|| PyInt::from(i64::MIN.unsigned_abs()));
    matches!(ast.node(node), Node::LiteralExpr(literal)
        if matches!(&literal.value, LiteralValue::Int(n)
            if n.digit_count() == 19 && *n == *MAGNITUDE))
}

// A plus preserves the minimum. Stop at the first minus: looking through
// another minus would lose the intermediate overflow in -(-(-2^63)).
fn is_minimum(ast: &Ast, mut value: Expr, lets: &BTreeSet<&str>) -> bool {
    while let Expr::UnaryExpr(id) = value {
        let unary = ast.get(id);
        match unary.operator.as_str() {
            "+" => value = unary.operand,
            "-" => return minimum_magnitude(ast, unary.operand.raw()),
            _ => return false,
        }
    }
    matches!(value, Expr::NameExpr(id) if lets.contains(ast.get(id).name.as_str()))
}

/// Check signs on the expanded single-file expressions, after the literal
/// and all its arguments have passed their own range checks. Report copies
/// of one offending expression at its written location only once.
pub(super) fn negation_diagnostics(
    ast: &Ast,
    before_inlining: Id<Script>,
    script: Id<Script>,
    model: &SemanticModel,
    templates: &IndexMap<String, Arc<DefTemplate>>,
) -> Vec<Arc<Diagnostic>> {
    let empty = BTreeSet::new();
    let mut found = BTreeMap::new();
    let mut invalid = IndexMap::new();
    let bodies = templates
        .iter()
        .map(|(name, t)| (t.body.raw(), Some((name, t.function))));
    let roots = _children(ast, script.raw())
        .into_iter()
        .map(|root| (root, None));
    for (root, template) in bodies.chain(roots) {
        // A binding can read only earlier bindings of this relation.
        // Summarize aliases once rather than expanding every read.
        let mut lets = BTreeSet::new();
        if let Some(owner) = Definition::of(ast, root).and_then(TableDefOrQueryDef::of)
            && let Some(scope) = model.let_scopes.get(&owner)
        {
            for &id in &scope.bindings {
                let binding = ast.get(id);
                if scope.value_types.contains_key(&binding.name)
                    && is_minimum(ast, binding.expression, &lets)
                {
                    lets.insert(binding.name.as_str());
                }
            }
        }
        let mut pending = vec![(root, &lets)];
        while let Some((node, mut visible)) = pending.pop() {
            if matches!(ast.node(node), Node::JoinOnClause(_)) {
                visible = &empty;
            }
            if let Node::UnaryExpr(unary) = ast.node(node)
                && unary.operator == "-"
                && is_minimum(ast, unary.operand, visible)
            {
                found.insert(_text(&unary.span), &unary.span);
                if let Some((name, function)) = template {
                    invalid.insert(name.clone(), function);
                }
            }
            pending.extend(
                _children(ast, node)
                    .into_iter()
                    .map(|child| (child, visible)),
            );
        }
    }
    // A body that overflows without any argument reports at its declaration.
    // Remove copies at calls of that def, including calls in other defs.
    if !invalid.is_empty() {
        for node in _tree_nodes(ast, before_inlining.raw()) {
            if _def_call_name(ast, node, &invalid).is_some() {
                found.remove(&_text(span_of(ast, node)));
            }
        }
    }
    found
        .into_values()
        .map(|span| {
            _error(
                "PIE-S2364",
                "Negating -9223372036854775808 exceeds the signed 64-bit Int range.",
                span,
            )
        })
        .collect()
}

/// py: `semantic/constants.py:464`
pub fn _error(code: &str, message: &str, span: &Span) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        code,
        Severity::Error,
        message,
        Arc::new(SourceLocation::new(
            span.path.as_deref().cloned(),
            span.line.into(),
            span.column.into(),
            Some(span.end_line.into()),
            Some(span.end_column.into()),
        )),
        None,
    ))
}
