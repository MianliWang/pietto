//! Mirror of `pietto.semantic.constants` (`src/pietto/semantic/constants.py`, 476 lines; Pietto 191f0eed).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, ConstantDef, Date, DateTime, Definition, Expr, GroupByItem, Id, LiteralExpr, LiteralValue,
    ModuleDeclarationKind, NameExpr, Node, NodeId, Nullability, OrderItem, Script, SelectItem,
    Span, TypeExpr, UnaryExpr, ValuesRow,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pyvalue::{PyInt, PyStr};

use crate::_builtin_shadows::_SHADOWABLE;
use crate::py::TableDefOrQueryDef;
use crate::semantic::inline_functions::{
    _RESERVED_NAMES, _children, _def_call_name, _rebuild, _text, _tree_nodes, DefTemplate,
    OccurrenceObserver,
};
use crate::semantic::model::SemanticModel;

/// py: `semantic/constants.py:49`
pub const CONSTANT_CODE: &str = "PIE-S2391";

/// py: `semantic/constants.py:50`
pub const _TYPES: &[&str] = &["Bool", "Int", "Float", "Text", "Date", "Timestamp"];

/// py: `semantic/constants.py:51`
pub const _TYPE_MESSAGE: &str =
    "A constant is `Bool`, `Int`, `Float`, `Text`, `Date` or `Timestamp`, without `| None`.";

/// py: `semantic/constants.py:56`
pub const _SOURCE_FORMS: &[(&str, &str)] = &[
    ("Bool", "`True` or `False`"),
    (
        "Int",
        "an integer such as `10` or `-10`, from -9223372036854775808 to 9223372036854775807",
    ),
    (
        "Float",
        "a number with a decimal point such as `1.5` or `-1.5`",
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
    ("Float", "a number with a decimal point such as 1.5 or -1.5"),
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
    let declared = ast.get(declared);
    (_TYPES.contains(&declared.name.as_str())
        && declared.arguments.is_empty()
        && declared.nullability != Nullability::Nullable)
        .then(|| declared.name.clone())
}

/// py: `semantic/constants.py:120` — `type(value) is int` and in the signed
/// 64-bit range: the caller passes `Some` for an int.
pub fn _int64(value: Option<&PyInt>) -> bool {
    value.is_some_and(|value| value.decimal_unlimited().parse::<i64>().is_ok())
}

fn negated(value: &PyInt) -> PyInt {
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
/// it is one Int (`float = false`) or Float literal.
pub fn _number(text: &str, float: bool) -> Option<_Value> {
    if text.chars().count() > _MAX_NUMBER_LENGTH {
        return None;
    }
    let clean = text.replace('_', "");
    if float {
        if !float_text(text) {
            return None;
        }
        let value: f64 = clean.parse().expect("a decimal float");
        value.is_finite().then_some(LiteralValue::Float(value))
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

/// The operands of one comparison, range, membership or `same_value` that are `Text` literals
/// beside a `Date` or a `Timestamp` and compare as the value that they spell, each with that
/// type. An operand is its type and, where it is a literal, its text.
pub fn civil_literals(operands: &[(&str, Option<&str>)]) -> Vec<Option<&'static str>> {
    let civil = operands.iter().find_map(|(tag, _)| match *tag {
        "Date" => Some("Date"),
        "Timestamp" => Some("Timestamp"),
        _ => None,
    });
    (operands.iter())
        .map(|(tag, text)| {
            let spells = |civil: &&str| text.is_some_and(|text| _temporal(civil, text).is_some());
            civil.filter(|civil| *tag == "Text" && spells(civil))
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

/// py: `semantic/constants.py:150` — the value of a constant's initializer
/// when it is one literal of its type: a negative number is a minus sign
/// before the literal.
pub fn _source_value(ast: &Ast, type_name: &str, expression: Expr) -> Option<_Value> {
    let mut negative = false;
    let mut expression = expression;
    if matches!(type_name, "Int" | "Float")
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
        ("Float", value) => value
            .binary64()
            .map(|float| LiteralValue::Float(if negative { -float } else { float })),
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
        "Float" => _number(text, true),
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
        LiteralValue::Str(value) => value.to_string(),
        LiteralValue::Date(value) => value.isoformat(),
        LiteralValue::DateTime(value) => value.isoformat().replacen('T', " ", 1),
        _ => String::new(),
    }
}

/// py: `semantic/constants.py:194` — the expression a read of a constant of
/// `value` stands for, as it would be written there: a negative number keeps
/// its minus sign, as `-0.0` does.
pub fn _expression(ast: &mut Ast, type_name: &str, value: &_Value, span: &Span) -> Expr {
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
        let operand = literal(ast, positive, span);
        let unary = ast
            .push_checked(UnaryExpr {
                span: span.clone(),
                operator: "-".to_owned(),
                operand,
            })
            .expect("a unary minus");
        return Expr::UnaryExpr(unary);
    }
    literal(ast, value.clone(), span)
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
            let (Some(value), Some(utf8)) = (_set_value(&type_name, text), text.as_str()) else {
                return Err(usage(&[
                    &PyStr::from(": constant "),
                    name,
                    &PyStr::from(format!(
                        " has type {type_name}; write {}",
                        form(_VALUE_FORMS, &type_name)
                    )),
                ]));
            };
            if _source_value(ast, &type_name, constant.value).is_none() {
                continue;
            }
            let span = ast
                .node(constant.value.raw())
                .span()
                .expect("an expression is a Node")
                .clone();
            // As written in source: a Date or Timestamp is a Text literal.
            let value = if matches!(type_name.as_str(), "Date" | "Timestamp") {
                literal(ast, LiteralValue::Str(utf8.into()), &span)
            } else {
                _expression(ast, &type_name, &value, &span)
            };
            constants[index] = ast
                .push_checked(ConstantDef { value, ..constant })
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
            None => found.push(_error(
                CONSTANT_CODE,
                _TYPE_MESSAGE,
                &ast.get(constant.r#type).span,
            )),
            Some(type_name) => {
                if _source_value(ast, &type_name, constant.value).is_none() {
                    found.push(_error(
                        CONSTANT_CODE,
                        &format!(
                            "Constant `{}` takes one `{type_name}` literal: {}.",
                            constant.name,
                            form(_SOURCE_FORMS, &type_name)
                        ),
                        span_of(ast, constant.value.raw()),
                    ));
                }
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
    // One literal is read as it is: a project whose SQL casts a literal before its sign holds the
    // minimum Int so.
    let mut values: IndexMap<String, (String, _Value, bool)> = IndexMap::new();
    for constant in ast.get(script).constants.clone() {
        let constant = ast.get(constant);
        let type_name = _admitted_type(ast, constant.r#type).expect("an admitted type");
        let value = _source_value(ast, &type_name, constant.value).expect("a literal value");
        let one = matches!(constant.value, Expr::LiteralExpr(_));
        values.insert(constant.name.clone(), (type_name, value, one));
    }

    let mut visit = |ast: &mut Ast, original: NodeId, rebuilt: NodeId| -> NodeId {
        // A VALUES cell takes a fixed literal only: a name there keeps its refusal.
        if ast.cast::<ValuesRow>(original).is_some() {
            return original;
        }
        if let Some(name) = ast.cast::<NameExpr>(rebuilt)
            && let Some((type_name, value, one)) = values.get(&ast.get(name).name)
        {
            let span = ast.get(name).span.clone();
            let read = if *one {
                literal(ast, value.clone(), &span)
            } else {
                _expression(ast, type_name, value, &span)
            };
            let literal = match read {
                Expr::UnaryExpr(unary) => ast.get(unary).operand,
                read => read,
            };
            if let Expr::LiteralExpr(literal) = literal {
                ast.mark_constant_read(literal);
            }
            return read.raw();
        }
        rebuilt
    };
    let root = _without_constants(ast, script);
    let rebuilt = _rebuild(ast, root.raw(), &mut visit, occurrence_observer);
    ast.cast::<Script>(rebuilt).expect("a script")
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
            Node::NamedWindowDeclaration(node) => Some(&node.name),
            Node::Parameter(node) => Some(&node.name),
            Node::QueryDef(node) => Some(&node.name),
            Node::QueryLetDeclaration(node) => Some(&node.name),
            Node::QueryParameter(node) => Some(&node.name),
            Node::RelationshipEndpoint(node) => Some(&node.local_name),
            Node::RelationshipMetadata(node) => Some(&node.name),
            Node::RelationshipParameter(node) => Some(&node.name),
            Node::RelationshipTemplate(node) => Some(&node.name),
            Node::SelectItem(node) => node.alias.as_ref(),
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
/// decimal or fail.
pub fn int_literal_diagnostics(ast: &Ast, script: Id<Script>) -> Vec<Arc<Diagnostic>> {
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
