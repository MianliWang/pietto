//! Mirror of `pietto._project.project_sql_emission_parameters` (`src/pietto/_project/project_sql_emission_parameters.py`, 547 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

/// py: `_project/project_sql_emission_parameters.py:19`
pub const PHYSICAL: &[(&str, &[(&str, &str)])] = &[
    (
        "postgres",
        &[
            ("Bool", "pg_bool"),
            ("Int", "pg_int8"),
            ("Float", "pg_float8"),
            ("Decimal", "pg_numeric"),
            ("Text", "pg_text"),
        ],
    ),
    (
        "mysql",
        &[
            ("Bool", "my_signed_bool"),
            ("Int", "my_signed_int"),
            ("Float", "my_double"),
            ("Decimal", "my_decimal"),
            ("Text", "my_utf8mb4_text"),
        ],
    ),
];

/// py: `_project/project_sql_emission_parameters.py:33`
pub const SQL_TYPES: &[(&str, &str)] = &[
    ("pg_bool", "pg_catalog.bool"),
    ("pg_int8", "pg_catalog.int8"),
    ("pg_float8", "pg_catalog.float8"),
    ("pg_text", "pg_catalog.text"),
    ("my_signed_bool", "SIGNED"),
    ("my_signed_int", "SIGNED"),
    ("my_double", "DOUBLE"),
    ("my_utf8mb4_text", "CHAR CHARACTER SET utf8mb4"),
];

/// py: `_project/project_sql_emission_parameters.py:50`
pub const HEADER_PHYSICAL: &[(&str, &[(&str, &str)])] = &[
    (
        "postgres",
        &[
            ("Decimal", "pg_numeric"),
            ("Date", "pg_date"),
            ("Timestamp", "pg_timestamp"),
            ("Instant", "pg_timestamptz"),
            ("UUID", "pg_uuid"),
        ],
    ),
    (
        "mysql",
        &[
            ("Decimal", "my_decimal"),
            ("Date", "my_date"),
            ("Timestamp", "my_datetime"),
            ("Instant", "my_datetime"),
            ("UUID", "my_uuid_bytes"),
        ],
    ),
];

/// py: `_project/project_sql_emission_parameters.py:63`
pub const HEADER_SQL_TYPES: &[(&str, &str)] = &[
    ("pg_numeric", "pg_catalog.numeric"),
    ("pg_date", "pg_catalog.date"),
    ("pg_timestamp", "pg_catalog.timestamp"),
    ("pg_timestamptz", "pg_catalog.timestamptz"),
    ("pg_uuid", "pg_catalog.uuid"),
    ("my_decimal", "DECIMAL"),
    ("my_date", "DATE"),
    ("my_datetime", "DATETIME(6)"),
];

use pietto_project_core::ports::RealizationDict;
/// Moved down to `pietto-project-core` (crate-dag 4.2 "move down and re-export"): the binding
/// and header values the compiled route of `project_completed_semantics` holds.
pub use pietto_project_core::ports::{Date, Datetime, DecimalValue, PyValue};

fn int_i64(value: &pyvalue::PyInt) -> Option<i64> {
    value.decimal_unlimited().parse().ok()
}

/// Numeric `==` of two finite Decimals (`1.0 == 1`, `-0 == 0`).
fn decimal_eq(left: &pyvalue::decimal::PyDecimal, right: &pyvalue::decimal::PyDecimal) -> bool {
    let key = |d: &pyvalue::decimal::PyDecimal| {
        let (sign, mut digits, mut exponent) = d.as_tuple();
        if digits.iter().all(|&b| b == 0) {
            return (0, Vec::new(), 0);
        }
        while digits.last() == Some(&0) {
            digits.pop();
            exponent += 1;
        }
        (sign, digits, exponent)
    };
    key(left) == key(right)
}

pub use crate::_project::project_sql_plan::Raised;

fn lookup<'a>(table: &'a [(&str, &'a [(&str, &str)])], family: &str, tag: &str) -> Option<&'a str> {
    let (_, rows) = table.iter().find(|(name, _)| *name == family)?;
    rows.iter()
        .find(|(name, _)| *name == tag)
        .map(|(_, value)| *value)
}

/// py: `_project/project_sql_emission_parameters.py:74`
/// The native carrier of a header parameter of `tag` (None: none).
pub fn parameter_physical(family: &str, tag: &str) -> Option<&'static str> {
    lookup(PHYSICAL, family, tag).or_else(|| lookup(HEADER_PHYSICAL, family, tag))
}

/// `Date`, `Timestamp` or `UUID` for its native carrier, None for any other carrier.
pub fn civil_tag(physical: &str) -> Option<&'static str> {
    match physical {
        "pg_date" | "my_date" => Some("Date"),
        "pg_timestamp" | "my_datetime" => Some("Timestamp"),
        "pg_uuid" | "my_uuid_bytes" => Some("UUID"),
        _ => None,
    }
}

/// The opening text of the anchor of `physical`: MySQL reads the text of a UUID by a call.
pub fn anchor_open(physical: &str) -> &'static str {
    match physical {
        "my_uuid_bytes" => "UUID_TO_BIN(",
        _ => "CAST(",
    }
}

/// `PHYSICAL[family][tag]`.
pub fn physical(family: &str, tag: &str) -> Option<&'static str> {
    lookup(PHYSICAL, family, tag)
}

/// The native carrier of a literal of `tag`: a Date or Timestamp constant is written in the
/// carrier of a header parameter of its type and is never a bound slot.
pub fn literal_physical(family: &str, tag: &str) -> Option<&'static str> {
    match tag {
        "Date" | "Timestamp" => lookup(HEADER_PHYSICAL, family, tag),
        _ => physical(family, tag),
    }
}

use crate::_project::project_sql_plan::{
    CompiledFixedValue, CompiledLiteralSite, CompiledLiteralSlot, CompiledSQLPort, ProjectSQLPlan,
    ProjectSQLPlanRef, ProjectSQLPort,
};
use crate::_project::project_sql_plan_expressions::{
    CompiledPlanValue, CompiledQueryParameter, ProjectSQLCountRead, ProjectSQLExpression,
    ProjectSQLQueryParameter,
};
use crate::_project::project_sql_plan_literals::{
    ProjectSQLFixedLiteralValue, ProjectSQLLiteralSite, ProjectSQLLiteralSlot, ProjectSQLLiteralTag,
};
use crate::_project::project_sql_plan_results::ProjectSQLResultPort;
use crate::_project::project_sql_plan_windows::ProjectSQLWindowArgument;
use crate::py::{SQLAnchorOrSQLUnary, SQLLiteralOrSQLParameter, SQLNullOrSQLAnchorOrSQLUnary};
use pietto_ast::ast_nodes::{Ast, Id, LiteralExpr, LiteralValue};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pietto_semantic::semantic::constant_numbers::ConstantNumber;
use pietto_semantic::semantic::decimal_types::COMPARED;
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueType, ValueTypeKind};
use std::sync::Arc;

/// Python's `original`: the plan record a native use or a constant node stands for (a project
/// plan expression, a compiled plan value, or a window argument that reads a header parameter).
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Original {
    Expression(ProjectSQLExpression),
    Compiled(CompiledPlanValue),
    WindowArgument(Arc<ProjectSQLWindowArgument>),
    /// A LIMIT or frame offset that reads a header parameter.
    Count(Arc<ProjectSQLCountRead>),
}

/// `original.ref`: the key of `occurrence_uses`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum OriginalRef {
    Project(Arc<ProjectSQLPlanRef>),
    Compiled(Arc<CompiledIRReference>),
}

impl Original {
    /// `original.ref`.
    pub fn r#ref(&self) -> OriginalRef {
        match self {
            Self::Expression(e) => OriginalRef::Project(e.r#ref().clone()),
            Self::Compiled(c) => OriginalRef::Compiled(c.r#ref().clone()),
            Self::WindowArgument(a) => OriginalRef::Project(a.r#ref.clone()),
            Self::Count(c) => OriginalRef::Project(c.r#ref.clone()),
        }
    }

    /// `original.value_type` (a window argument's may be None).
    pub fn value_type(&self) -> Option<&Arc<ValueType>> {
        match self {
            Self::Expression(e) => Some(e.value_type()),
            Self::Compiled(c) => Some(c.value_type()),
            Self::WindowArgument(a) => a.value_type.as_ref(),
            Self::Count(c) => Some(&c.parameter.value_type),
        }
    }

    /// `original.expression.operator` of a sign (a project unary or a compiled operation).
    pub fn operator<'a>(&'a self, ast: &'a Ast) -> Option<&'a str> {
        match self {
            Self::Expression(ProjectSQLExpression::ProjectSQLUnary(u)) => {
                Some(ast.get(u.expression).operator.as_str())
            }
            Self::Compiled(c) => c.expression().operator.as_deref(),
            _ => None,
        }
    }

    /// The value of a literal leaf, as its type reads it: an Int or dotted literal beside a Float
    /// is a Float.
    fn literal_value(&self, ast: &Ast) -> PyValue {
        let typed = |literal: Id<LiteralExpr>| {
            let name = self
                .value_type()
                .map(|found| found.resolved_type.name.as_str());
            (&ast.get(literal).value.typed(name.unwrap_or_default())).into()
        };
        match self {
            Self::Expression(ProjectSQLExpression::ProjectSQLLiteral(l)) => typed(l.expression),
            Self::Expression(ProjectSQLExpression::ProjectSQLBoundLiteral(l)) => {
                typed(l.expression)
            }
            Self::Compiled(c) => c.expression().value.clone(),
            _ => panic!("AttributeError: a literal leaf has a value"),
        }
    }
}

/// `use.slot`: a bound literal's slot.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Slot {
    Project(Arc<ProjectSQLLiteralSlot>),
    Compiled(Arc<CompiledLiteralSlot>),
}

impl Slot {
    /// `slot.tag`, and the type of a Decimal that is part of a value.
    fn kind(&self) -> (ProjectSQLLiteralTag, Option<(i64, i64)>) {
        match self {
            Self::Project(slot) => (slot.tag, slot.decimal),
            Self::Compiled(slot) => (slot.tag, slot.decimal),
        }
    }

    /// Whether it is a Decimal that a comparison reads, whose digits are part of no type.
    #[must_use]
    pub fn compared(&self) -> bool {
        self.kind() == (ProjectSQLLiteralTag::Decimal, None)
    }

    /// The type (precision, scale) that holds each value of a Decimal slot; None for another tag.
    #[must_use]
    pub fn digits(&self) -> Option<(i64, i64)> {
        let (tag, decimal) = self.kind();
        (tag == ProjectSQLLiteralTag::Decimal)
            .then(|| decimal.unwrap_or((COMPARED.precision, COMPARED.scale)))
    }
}

/// `use.parameter`: the header parameter a read names.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Parameter {
    Project(Arc<ProjectSQLQueryParameter>),
    Compiled(Arc<CompiledQueryParameter>),
}

impl Parameter {
    /// `parameter.tag`.
    pub fn tag(&self) -> &str {
        match self {
            Self::Project(p) => &p.tag,
            Self::Compiled(p) => &p.tag,
        }
    }
}

/// `site`: the literal site of a constant leaf.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Site {
    Project(Arc<ProjectSQLLiteralSite>),
    Compiled(Arc<CompiledLiteralSite>),
}

/// `fixed`: the fixed value of a bound literal's slot.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Fixed {
    Project(Arc<ProjectSQLFixedLiteralValue>),
    Compiled(Arc<CompiledFixedValue>),
}

impl Fixed {
    /// `fixed.value`.
    pub fn value(&self) -> PyValue {
        match self {
            Self::Project(f) => (&f.value).into(),
            Self::Compiled(f) => f.value.clone(),
        }
    }
}

/// A literal origin's `export` or `terminal`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum OriginPort {
    ProjectSQLPort(Arc<ProjectSQLPort>),
    ProjectSQLResultPort(Arc<ProjectSQLResultPort>),
    /// A let stage's export (a let column's literal origin).
    ProjectSQLStagePort(Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>),
    CompiledSQLPort(Arc<CompiledSQLPort>),
}

/// The plan records hold no `Debug`: these unions print their type name only.
macro_rules! opaque_debug {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($name))
            }
        }
    )*};
}
opaque_debug!(
    Original,
    OriginalRef,
    Slot,
    Parameter,
    Site,
    Fixed,
    OriginPort
);

/// py: `_project/project_sql_emission_parameters.py:80`
/// One native placeholder occurrence; its owner is a slot or a parameter.
#[derive(Debug)]
pub struct NativeUse {
    pub ordinal: i64,
    pub original: Original,
    pub slot: Option<Slot>,
    pub physical_type: String,
    pub server_index: i64,
    pub parameter: Option<Parameter>,
}
impl PartialEq for NativeUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for NativeUse {}
impl std::hash::Hash for NativeUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_parameters.py:92`
#[derive(Debug)]
pub struct SQLLiteral {
    pub original: Original,
    pub site: Site,
    pub value: PyValue,
}
impl PartialEq for SQLLiteral {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLLiteral {}
impl std::hash::Hash for SQLLiteral {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_parameters.py:99`
/// One contextual typed NULL that never becomes a bound native value.
#[derive(Debug)]
pub struct SQLNull {
    pub original: Original,
    pub site: Site,
}
impl PartialEq for SQLNull {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLNull {}
impl std::hash::Hash for SQLNull {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_parameters.py:107`
#[derive(Debug)]
pub struct SQLParameter {
    pub original: Original,
    pub site: Site,
    pub fixed: Fixed,
    pub r#use: Arc<NativeUse>,
}
impl PartialEq for SQLParameter {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLParameter {}
impl std::hash::Hash for SQLParameter {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_parameters.py:115`
#[derive(Debug)]
pub struct SQLAnchor {
    pub original: Original,
    pub physical_type: String,
    pub operand: SQLLiteralOrSQLParameter,
    /// For a `Text` literal that is a label beside an `enum`: the carrier of that value.
    pub label: Option<Arc<LabelCarrier>>,
}

/// The storage and the domain of the values of an `enum`.
#[derive(Debug, Clone)]
pub struct LabelCarrier {
    pub storage: RealizationDict,
    pub domain: RealizationDict,
}

/// The name of the type of a `pg_enum`, None for another storage.
pub fn enum_type(storage: &RealizationDict) -> Option<String> {
    let name = |key| match storage.get(key)? {
        pyvalue::json::Value::Str(name) => Some(name.as_str()?.replace('"', "\"\"")),
        _ => None,
    };
    Some(format!("\"{}\".\"{}\"", name("schema")?, name("name")?))
}
impl PartialEq for SQLAnchor {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLAnchor {}
impl std::hash::Hash for SQLAnchor {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_parameters.py:122`
#[derive(Debug)]
pub struct SQLUnary {
    pub original: Original,
    pub operand: SQLAnchorOrSQLUnary,
}
impl PartialEq for SQLUnary {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLUnary {}
impl std::hash::Hash for SQLUnary {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_parameters.py:128`
#[derive(Debug)]
pub struct LiteralOrigin {
    pub value: SQLNullOrSQLAnchorOrSQLUnary,
    pub export: OriginPort,
    pub terminal: OriginPort,
}
impl PartialEq for LiteralOrigin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for LiteralOrigin {}
impl std::hash::Hash for LiteralOrigin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// `(signs, leaf)`: the `+`/`-` unaries outermost first, then the literal they sign.
pub type Chain = (Vec<Original>, Original);

/// py: `_project/project_sql_emission_parameters.py:134`
pub fn original_chain(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    reference: &Arc<ProjectSQLPlanRef>,
) -> Option<Chain> {
    use ProjectSQLExpression as E;
    let mut signs = Vec::new();
    let mut seen: Vec<Arc<ProjectSQLPlanRef>> = Vec::new();
    let mut reference = reference.clone();
    while !seen.iter().any(|s| Arc::ptr_eq(s, &reference)) {
        let expression = usize::try_from(reference.position)
            .ok()
            .and_then(|p| plan.expressions.get(p))?;
        if !Arc::ptr_eq(expression.r#ref(), &reference) {
            return None;
        }
        seen.push(reference.clone());
        match expression {
            E::ProjectSQLUnary(unary) => {
                if !matches!(ast.get(unary.expression).operator.as_str(), "+" | "-") {
                    return None;
                }
                signs.push(Original::Expression(expression.clone()));
                reference = unary.operand.clone();
            }
            E::ProjectSQLLiteral(_) | E::ProjectSQLBoundLiteral(_) => {
                return Some((signs, Original::Expression(expression.clone())));
            }
            _ => return None,
        }
    }
    None
}

/// py: `_project/project_sql_emission_parameters.py:157`
pub fn tag_of<'a>(ast: &Ast, original: &'a Original) -> Option<&'a str> {
    let value_type = original
        .value_type()
        .expect("AttributeError: 'NoneType' object has no attribute 'kind'");
    let known = value_type.kind == ValueTypeKind::Known;
    let known_builtin = known && value_type.resolved_type.kind == TypeKind::Builtin;
    if let Original::Expression(ProjectSQLExpression::ProjectSQLLiteral(literal)) = original
        && matches!(ast.get(literal.expression).value, LiteralValue::None)
        && known
        && value_type.nullability == EffectiveNullability::Nullable
    {
        match value_type.resolved_type.kind {
            TypeKind::Builtin => return Some(&value_type.resolved_type.name),
            TypeKind::Enum => return Some("Enum"),
            _ => {}
        }
    }
    let name = value_type.resolved_type.name.as_str();
    (known_builtin
        && value_type.nullability == EffectiveNullability::NonNull
        && matches!(
            name,
            "Bool" | "Int" | "Float" | "Decimal" | "Text" | "Date" | "Timestamp"
        ))
    .then_some(name)
}

/// py: `_project/project_sql_emission_parameters.py:177`
///
/// # Errors
/// `InvalidOperation` when either side is a signaling-NaN Decimal (Python's `==` traps it).
pub fn same_value(left: &PyValue, right: &PyValue) -> Result<bool, Raised> {
    Ok(match (left, right) {
        (PyValue::None, PyValue::None) => true,
        (PyValue::Bool(l), PyValue::Bool(r)) => l == r,
        (PyValue::Int(l), PyValue::Int(r)) => l == r,
        (PyValue::Float(l), PyValue::Float(r)) => {
            l.is_finite() && r.is_finite() && l.to_bits() == r.to_bits()
        }
        (PyValue::Str(l), PyValue::Str(r)) => l == r,
        (PyValue::Decimal(l), PyValue::Decimal(r)) => match (l, r) {
            (
                DecimalValue::NaN {
                    signaling: true, ..
                },
                _,
            )
            | (
                _,
                DecimalValue::NaN {
                    signaling: true, ..
                },
            ) => {
                return Err(Raised::new(
                    "InvalidOperation",
                    "[<class 'decimal.InvalidOperation'>]",
                ));
            }
            (DecimalValue::Finite(l), DecimalValue::Finite(r)) => decimal_eq(l, r),
            (DecimalValue::Infinite { negative: l }, DecimalValue::Infinite { negative: r }) => {
                l == r
            }
            _ => false,
        },
        (PyValue::Date(l), PyValue::Date(r)) => l == r,
        (PyValue::Datetime(l), PyValue::Datetime(r)) => match (l.utcoffset, r.utcoffset) {
            (None, None) => l == r,
            (Some(lo), Some(ro)) => {
                l.naive_micros() - i128::from(lo) * 1_000_000
                    == r.naive_micros() - i128::from(ro) * 1_000_000
            }
            _ => false,
        },
        (PyValue::Uuid(l), PyValue::Uuid(r)) => l == r,
        // shortcut: two other objects compare unequal; no caller passes one.
        _ => false,
    })
}

/// py: `_project/project_sql_emission_parameters.py:187`
/// Civil Timestamp bounds; a Date has the same civil interval from 1000-01-01.
pub static TIMESTAMP_RANGE: std::sync::LazyLock<(Datetime, Datetime)> =
    std::sync::LazyLock::new(|| {
        let at = |year, month, day, hour, minute, second, microsecond| Datetime {
            date: Date::new(year, month, day).expect("a calendar date"),
            hour,
            minute,
            second,
            microsecond,
            utcoffset: None,
        };
        (
            at(1000, 1, 1, 0, 0, 0, 0),
            at(9999, 12, 31, 23, 59, 59, 499_999),
        )
    });

/// py: `_project/project_sql_emission_parameters.py:189`
/// Header parameter tags beyond the literal ones (their Python value types are the
/// `PyValue` variants `Decimal`, `Date`, `Datetime` and `Uuid`).
pub const PARAMETER_VALUE_TYPES: &[&str] = &["Decimal", "Date", "Timestamp", "UUID"];

/// py: `_project/project_sql_emission_parameters.py:197`
/// A value of `tag`'s exact Python type in its domain; a Decimal is any finite one here,
/// its declared precision and scale are checked by `decimal_fits`.
pub fn value_valid(tag: &str, value: &PyValue, family: &str) -> bool {
    match (tag, value) {
        ("Decimal", PyValue::Decimal(decimal)) => decimal.is_finite(),
        ("Timestamp", PyValue::Datetime(stamp)) => {
            let (low, high) = &*TIMESTAMP_RANGE;
            stamp.utcoffset.is_none()
                && low.naive_micros() <= stamp.naive_micros()
                && stamp.naive_micros() <= high.naive_micros()
        }
        ("Date", PyValue::Date(date)) => date.year >= 1000,
        ("UUID", PyValue::Uuid(_)) => true,
        ("Bool", PyValue::Bool(_)) => true,
        ("Int", PyValue::Int(int)) => int_i64(int).is_some(),
        ("Float", PyValue::Float(float)) => float.is_finite(),
        ("Text", PyValue::Str(text)) => match text.as_str() {
            None => false,
            Some(text) => family != "postgres" || !text.contains('\0'),
        },
        _ => false,
    }
}

/// py: `_project/project_sql_emission_parameters.py:227`
/// `(code, detail)` of the first problem of a literal sign chain, or None.
pub fn chain_problem(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    reference: &Arc<ProjectSQLPlanRef>,
    family: &str,
) -> Option<(&'static str, &'static str)> {
    let Some((signs, leaf)) = original_chain(ast, plan, reference) else {
        return Some(("PIE-B1003", "sign_operand_not_admitted"));
    };
    let tag = match tag_of(ast, &leaf) {
        Some(tag) if signs.is_empty() || matches!(tag, "Int" | "Float" | "Decimal") => tag,
        _ => return Some(("PIE-B1003", "literal_context_not_admitted")),
    };
    if typed_null(ast, &leaf) {
        return (!signs.is_empty()).then_some(("PIE-B1003", "null_sign_not_admitted"));
    }
    let mut value = leaf.literal_value(ast);
    if !value_valid(tag, &value, family) || tag == "Decimal" && literal_digits(&value).is_none() {
        return Some(("PIE-B1002", "literal_unrepresentable"));
    }
    if family == "mysql" && literal_digits(&value).is_some_and(|(_, scale)| scale > 30) {
        return Some(("PIE-B1002", "decimal_scale_limit_exceeded"));
    }
    for sign in signs.iter().rev() {
        if tag_of(ast, sign) != Some(tag) {
            return Some(("PIE-B1002", "internal_unary_logical_type_mismatch"));
        }
        if sign.operator(ast) == Some("-") {
            value = negated(&value).expect("a number");
        }
        if !value_valid(tag, &value, family) {
            return Some(("PIE-B1002", "unary_result_unrepresentable"));
        }
    }
    None
}

/// The type (precision, scale) of a Decimal literal: the digits it writes. None for another
/// value, and past the 65 digits that a Decimal holds.
#[must_use]
pub fn literal_digits(value: &PyValue) -> Option<(i64, i64)> {
    let PyValue::Decimal(DecimalValue::Finite(value)) = value else {
        return None;
    };
    let number = ConstantNumber::literal(&LiteralValue::Decimal(value.clone().into()))?;
    let (precision, scale) = number.precision_scale();
    Some((i64::try_from(precision).ok()?, i64::try_from(scale).ok()?))
}

/// The type (precision, scale) of the leaf of a constant that is a Decimal: its slot's, else the
/// digits that it writes.
#[must_use]
pub fn leaf_digits(leaf: &ValueNode) -> Option<(i64, i64)> {
    match leaf {
        ValueNode::SQLLiteral(literal) => literal_digits(&literal.value),
        ValueNode::SQLParameter(parameter) => parameter.r#use.slot.as_ref()?.digits(),
        _ => None,
    }
}

/// The closing text of the anchor of a constant's leaf. A `numeric` without digits is every number
/// as it is, which is what PostgreSQL compares.
///
/// # Errors
/// As `anchor_suffix`.
pub fn leaf_suffix(anchor: &SQLAnchor, leaf: &ValueNode) -> Result<String, Raised> {
    let physical = anchor.physical_type.as_str();
    if physical == "pg_enum" {
        let named = anchor.label.as_ref().and_then(|of| enum_type(&of.storage));
        return named
            .map(|name| format!(" AS {name})"))
            .ok_or_else(|| Raised::new("ValueError", "enum anchor carrier"));
    }
    let compared = matches!(leaf, ValueNode::SQLParameter(parameter)
        if parameter.r#use.slot.as_ref().is_some_and(Slot::compared));
    if compared && physical == "pg_numeric" {
        return Ok(" AS pg_catalog.numeric)".to_owned());
    }
    anchor_suffix(physical, leaf_digits(leaf))
}

/// `-value` of a non-bool int, a float or a Decimal (None for any other value).
fn negated(value: &PyValue) -> Option<PyValue> {
    match value {
        PyValue::Int(int) => {
            let text = int.decimal_unlimited();
            let (negative, digits) = match text.strip_prefix('-') {
                Some(digits) => (false, digits),
                None => (true, text.as_str()),
            };
            Some(PyValue::Int(
                pyvalue::PyInt::from_decimal(negative, digits).expect("decimal digits"),
            ))
        }
        PyValue::Float(float) => Some(PyValue::Float(-float)),
        PyValue::Decimal(DecimalValue::Finite(value)) => {
            Some(PyValue::Decimal(DecimalValue::Finite(value.negated())))
        }
        _ => None,
    }
}

/// py: `_project/project_sql_emission_parameters.py:251`
/// Recognize only the plan-retained contextual NULL image.
pub fn typed_null(ast: &Ast, original: &Original) -> bool {
    matches!(
        original,
        Original::Expression(ProjectSQLExpression::ProjectSQLLiteral(literal))
            if matches!(ast.get(literal.expression).value, LiteralValue::None)
    ) && tag_of(ast, original).is_some()
}

/// The owner a native use is allocated for (`seen`'s key).
#[derive(Clone, PartialEq, Eq, Hash)]
enum Owner {
    Slot(Slot),
    Parameter(Parameter),
}

/// py: `_project/project_sql_emission_parameters.py:260`
///
/// `occurrences` pairs each original with its context's carrier (`parameter_physical`'s None
/// included).
///
/// # Errors
/// `ValueError` with Python's text for a bad target or limit, an original that is no bound
/// occurrence, or a slot/parameter/context mismatch.
pub fn allocate_uses(
    ast: &Ast,
    family: &str,
    occurrences: &[(Original, Option<&str>)],
    limit: i64,
) -> Result<Vec<Arc<NativeUse>>, Raised> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("project_sql_emission_parameters.allocate_uses");
    use ProjectSQLExpression as E;
    let carriers = PHYSICAL.iter().find(|(name, _)| *name == family);
    if carriers.is_none() || limit < 0 || occurrences.len() as i64 > limit {
        return Err(Raised::new(
            "ValueError",
            "native occurrence limit or target",
        ));
    }
    let mut seen: indexmap::IndexMap<Owner, (Option<&str>, i64)> = indexmap::IndexMap::new();
    let mut result = Vec::new();
    for (ordinal, (original, physical)) in occurrences.iter().enumerate() {
        // A header-parameter read, in a row expression or as a window argument.
        let named = match original {
            Original::Expression(E::ProjectSQLParameterRead(read)) => {
                Some(Parameter::Project(read.parameter.clone()))
            }
            Original::Compiled(CompiledPlanValue::CompiledParameterRead(read)) => {
                Some(Parameter::Compiled(read.parameter.clone()))
            }
            Original::WindowArgument(argument) => {
                argument.parameter.clone().map(Parameter::Project)
            }
            Original::Count(read) => Some(Parameter::Project(read.parameter.clone())),
            _ => None,
        };
        let owner = match (&named, original) {
            (Some(parameter), _) => Owner::Parameter(parameter.clone()),
            (None, Original::Expression(E::ProjectSQLBoundLiteral(literal))) => {
                Owner::Slot(Slot::Project(literal.r#use.slot.clone()))
            }
            (None, Original::Compiled(CompiledPlanValue::CompiledBoundLiteral(literal))) => {
                Owner::Slot(Slot::Compiled(literal.r#use.slot.clone()))
            }
            _ => {
                return Err(Raised::new(
                    "ValueError",
                    "original bound occurrence required",
                ));
            }
        };
        if let Some((previous, _)) = seen.get(&owner)
            && previous != physical
        {
            return Err(Raised::new("ValueError", "incompatible_slot_context"));
        }
        match &named {
            Some(parameter) => {
                if *physical != parameter_physical(family, parameter.tag()) {
                    return Err(Raised::new(
                        "ValueError",
                        "original parameter/context correspondence",
                    ));
                }
            }
            None => {
                let tag = tag_of(ast, original);
                let corresponds = tag.is_some_and(|tag| {
                    *physical == self::physical(family, tag)
                        && match original {
                            Original::Expression(E::ProjectSQLBoundLiteral(literal)) => {
                                let position = &literal.r#use.slot.site.position;
                                Arc::ptr_eq(&literal.r#use.expression, &literal.r#ref)
                                    && position
                                        .expression
                                        .as_ref()
                                        .is_some_and(|e| Arc::ptr_eq(e, &literal.r#ref))
                                    && position.literal == literal.expression
                                    && literal.r#use.slot.tag.value() == tag
                            }
                            Original::Compiled(CompiledPlanValue::CompiledBoundLiteral(
                                literal,
                            )) => {
                                let position = &literal.r#use.slot.site.position;
                                Arc::ptr_eq(&literal.r#use.expression, &literal.r#ref)
                                    && Arc::ptr_eq(&position.expression, &literal.r#ref)
                                    && Arc::ptr_eq(&position.literal, &literal.expression)
                                    && literal.r#use.slot.tag.value() == tag
                            }
                            _ => unreachable!("an owner was found above"),
                        }
                });
                if !corresponds {
                    return Err(Raised::new(
                        "ValueError",
                        "original slot/context correspondence",
                    ));
                }
            }
        }
        let index = if family == "mysql" {
            ordinal as i64 + 1
        } else if let Some((_, index)) = seen.get(&owner) {
            *index
        } else {
            seen.len() as i64 + 1
        };
        seen.insert(owner.clone(), (*physical, index));
        // shortcut: Python keeps a None carrier that matched `parameter_physical`'s None; every
        // caller refuses a carrier-less parameter before allocation, so it is never reached.
        let physical_type = physical
            .expect("a header parameter with a native carrier")
            .to_owned();
        let (slot, parameter) = match owner {
            Owner::Slot(slot) => (Some(slot), None),
            Owner::Parameter(parameter) => (None, Some(parameter)),
        };
        result.push(Arc::new(NativeUse {
            ordinal: ordinal as i64,
            original: original.clone(),
            slot,
            physical_type,
            server_index: index,
            parameter,
        }));
    }
    Ok(result)
}

/// The ordered allocation stream per retained expression (`occurrence_uses`'s result).
pub type Uses = indexmap::IndexMap<OriginalRef, std::collections::VecDeque<Arc<NativeUse>>>;

/// py: `_project/project_sql_emission_parameters.py:313`
/// Keep the ordered allocation stream for every retained expression.
pub fn occurrence_uses(allocated: &[Arc<NativeUse>]) -> Uses {
    let mut result = Uses::new();
    for r#use in allocated {
        result
            .entry(r#use.original.r#ref())
            .or_default()
            .push_back(r#use.clone());
    }
    result
}

/// py: `_project/project_sql_emission_parameters.py:321`
pub fn take_use(uses: &mut Uses, reference: &OriginalRef) -> Option<Arc<NativeUse>> {
    uses.get_mut(reference)?.pop_front()
}

/// `(x,) = tuple(...)`: exactly one item, else CPython's ValueError.
fn unpack_one<T>(mut items: impl Iterator<Item = T>) -> Result<T, Raised> {
    match (items.next(), items.next()) {
        (Some(item), None) => Ok(item),
        (None, _) => Err(Raised::new(
            "ValueError",
            "not enough values to unpack (expected 1, got 0)",
        )),
        (Some(_), Some(_)) => Err(Raised::new(
            "ValueError",
            "too many values to unpack (expected 1)",
        )),
    }
}

/// py: `_project/project_sql_emission_parameters.py:326`
///
/// # Errors
/// `AssertionError` for a reference outside the literal sign domain, `ValueError` when the
/// leaf has not exactly one site or fixed value, or no native use is left for it.
pub fn build_value(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    reference: &Arc<ProjectSQLPlanRef>,
    family: &str,
    uses: &mut Uses,
) -> Result<SQLNullOrSQLAnchorOrSQLUnary, Raised> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("project_sql_emission_parameters.build_value");
    let (signs, original) =
        original_chain(ast, plan, reference).ok_or_else(|| Raised::new("AssertionError", ""))?;
    let Original::Expression(expression) = &original else {
        unreachable!("a chain leaf is a project literal")
    };
    let site = unpack_one(plan.literal_sites.iter().filter(|s| {
        s.position
            .expression
            .as_ref()
            .is_some_and(|e| Arc::ptr_eq(e, expression.r#ref()))
    }))?;
    let site = Site::Project(site.clone());
    if typed_null(ast, &original) {
        if !signs.is_empty() {
            return Err(Raised::new("AssertionError", ""));
        }
        return Ok(SQLNullOrSQLAnchorOrSQLUnary::SQLNull(Arc::new(SQLNull {
            original,
            site,
        })));
    }
    let leaf = if let ProjectSQLExpression::ProjectSQLBoundLiteral(literal) = expression {
        let fixed = unpack_one(
            plan.fixed_envelope
                .values
                .iter()
                .filter(|value| Arc::ptr_eq(&value.slot, &literal.r#use.slot)),
        )?;
        let native = take_use(uses, &original.r#ref())
            .ok_or_else(|| Raised::new("ValueError", "native occurrence allocation"))?;
        SQLLiteralOrSQLParameter::SQLParameter(Arc::new(SQLParameter {
            original: original.clone(),
            site,
            fixed: Fixed::Project(fixed.clone()),
            r#use: native,
        }))
    } else {
        SQLLiteralOrSQLParameter::SQLLiteral(Arc::new(SQLLiteral {
            value: original.literal_value(ast),
            original: original.clone(),
            site,
        }))
    };
    let tag = tag_of(ast, &original).ok_or_else(|| Raised::new("AssertionError", ""))?;
    let physical_type = literal_physical(family, tag)
        .ok_or_else(|| Raised::new("KeyError", &format!("'{tag}'")))?
        .to_owned();
    let mut value = SQLAnchorOrSQLUnary::SQLAnchor(Arc::new(SQLAnchor {
        original: original.clone(),
        physical_type,
        operand: leaf,
        label: None,
    }));
    for sign in signs.into_iter().rev() {
        value = SQLAnchorOrSQLUnary::SQLUnary(Arc::new(SQLUnary {
            original: sign,
            operand: value,
        }));
    }
    Ok(match value {
        SQLAnchorOrSQLUnary::SQLAnchor(anchor) => SQLNullOrSQLAnchorOrSQLUnary::SQLAnchor(anchor),
        SQLAnchorOrSQLUnary::SQLUnary(unary) => SQLNullOrSQLAnchorOrSQLUnary::SQLUnary(unary),
    })
}

/// A node of a constant SQL value (`value_nodes`' items).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ValueNode {
    SQLNull(Arc<SQLNull>),
    SQLUnary(Arc<SQLUnary>),
    SQLAnchor(Arc<SQLAnchor>),
    SQLLiteral(Arc<SQLLiteral>),
    SQLParameter(Arc<SQLParameter>),
}

impl ValueNode {
    /// `node.original`.
    pub fn original(&self) -> &Original {
        match self {
            Self::SQLNull(n) => &n.original,
            Self::SQLUnary(n) => &n.original,
            Self::SQLAnchor(n) => &n.original,
            Self::SQLLiteral(n) => &n.original,
            Self::SQLParameter(n) => &n.original,
        }
    }
}

/// py: `_project/project_sql_emission_parameters.py:356`
/// The signs outermost first, then the anchor and its leaf; a typed NULL alone. (Python's
/// cycle and unknown-structure errors cannot arise from these typed, immutable nodes.)
pub fn value_nodes(value: &SQLNullOrSQLAnchorOrSQLUnary) -> Vec<ValueNode> {
    let mut value = match value {
        SQLNullOrSQLAnchorOrSQLUnary::SQLNull(null) => {
            return vec![ValueNode::SQLNull(null.clone())];
        }
        SQLNullOrSQLAnchorOrSQLUnary::SQLAnchor(anchor) => {
            SQLAnchorOrSQLUnary::SQLAnchor(anchor.clone())
        }
        SQLNullOrSQLAnchorOrSQLUnary::SQLUnary(unary) => {
            SQLAnchorOrSQLUnary::SQLUnary(unary.clone())
        }
    };
    let mut result = Vec::new();
    loop {
        match value {
            SQLAnchorOrSQLUnary::SQLUnary(unary) => {
                value = unary.operand.clone();
                result.push(ValueNode::SQLUnary(unary));
            }
            SQLAnchorOrSQLUnary::SQLAnchor(anchor) => {
                let leaf = match &anchor.operand {
                    SQLLiteralOrSQLParameter::SQLLiteral(l) => ValueNode::SQLLiteral(l.clone()),
                    SQLLiteralOrSQLParameter::SQLParameter(p) => ValueNode::SQLParameter(p.clone()),
                };
                result.push(ValueNode::SQLAnchor(anchor));
                result.push(leaf);
                return result;
            }
        }
    }
}

/// py: `_project/project_sql_emission_parameters.py:375`
///
/// # Errors
/// `AssertionError` for a typed NULL, `ValueError` when a sign meets a non-numeric value.
pub fn result_value(ast: &Ast, value: &SQLNullOrSQLAnchorOrSQLUnary) -> Result<PyValue, Raised> {
    let nodes = value_nodes(value);
    let mut result = match nodes.last() {
        Some(ValueNode::SQLLiteral(leaf)) => leaf.value.clone(),
        Some(ValueNode::SQLParameter(leaf)) => leaf.fixed.value(),
        _ => return Err(Raised::new("AssertionError", "")),
    };
    for sign in nodes[..nodes.len() - 2].iter().rev() {
        let negate = sign.original().operator(ast) == Some("-");
        result = match (&result, negate) {
            (PyValue::Int(_) | PyValue::Float(_) | PyValue::Decimal(_), false) => result,
            (PyValue::Int(_) | PyValue::Float(_) | PyValue::Decimal(_), true) => {
                negated(&result).expect("a number")
            }
            _ => return Err(Raised::new("ValueError", "non-numeric sign operand")),
        };
    }
    Ok(result)
}

/// py: `_project/project_sql_emission_parameters.py:390`
/// The token of a typed NULL or a literal leaf.
pub fn literal_token(ast: &Ast, leaf: &ValueNode, family: &str) -> String {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("project_sql_emission_parameters.literal_token");
    match leaf {
        ValueNode::SQLNull(_) => "NULL".to_owned(),
        ValueNode::SQLLiteral(leaf) => {
            let tag = tag_of(ast, &leaf.original).unwrap_or("");
            scalar_token(tag, &leaf.value, family)
        }
        _ => panic!("AttributeError: only a typed NULL or a literal leaf has a token"),
    }
}
/// Whether a text stands between quotes as it is. Every other one is written by its bytes: no
/// server, template, driver or shell that the SQL passes through reads one of these in its own way.
pub fn plain_text(text: &str) -> bool {
    (text.bytes()).all(|b| b.is_ascii_alphanumeric() || b" _-.,/+()&#=".contains(&b))
}

/// Whether a collation of MySQL may hold another plain text equal to this one, which differs in the
/// case of a letter or in the spaces at its end. MySQL takes `COALESCE(b, 'A')` and
/// `COALESCE(b, 'a')` of a statement for one expression under the collation of the client's
/// connection, whatever stands around the texts, and compares two binary ones by their bytes.
fn has_twins(text: &str) -> bool {
    text.ends_with(' ') || text.bytes().any(|b| b.is_ascii_alphabetic())
}

/// py: `_project/project_sql_emission_parameters.py:396`
/// The one fixed spelling of a non-NULL builtin scalar inside its anchor (`value` is valid
/// for `tag`, as every caller checks first).
pub fn scalar_token(tag: &str, value: &PyValue, family: &str) -> String {
    match (tag, value) {
        ("Bool", PyValue::Bool(value)) => (if *value { "TRUE" } else { "FALSE" }).to_owned(),
        ("Int", PyValue::Int(value)) => value.decimal_unlimited(),
        ("Decimal", PyValue::Decimal(DecimalValue::Finite(value))) => value.format_f(),
        ("Float", PyValue::Float(value)) => {
            let text = pyvalue::float::repr(*value);
            if family == "postgres" {
                format!("'{text}'")
            } else if text.contains('e') {
                text
            } else {
                text + "e0"
            }
        }
        (_, PyValue::Str(value)) => {
            let text = value.as_str().expect("a UTF-8 encodable Text value");
            let bytes = text.as_bytes();
            if plain_text(text) {
                let introducer = if family == "mysql" && has_twins(text) {
                    "_binary"
                } else {
                    ""
                };
                format!("{introducer}'{text}'")
            } else if family == "postgres" {
                let octal: String = bytes.iter().map(|b| format!("\\{b:03o}")).collect();
                format!("E'{octal}'")
            } else {
                let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                format!("X'{hex}'")
            }
        }
        ("Date", PyValue::Date(date)) => format!("'{}'", date.isoformat()),
        ("Timestamp", PyValue::Datetime(stamp)) => format!("'{}'", stamp.isoformat_micro()),
        _ => panic!("scalar_token: {tag} value outside its domain"),
    }
}

/// The opening of a sign. Where MySQL knows `x` as a negative constant when it resolves the
/// statement (through a merged stage or view too), it types `-x` as a DECIMAL, which passes the
/// end of a signed 64-bit Int without an error. `0 - x` stays a BIGINT. A `literal` has no sign.
pub fn sign_open(family: &str, tag: &str, operator: &str, literal: bool) -> &'static str {
    match (family, tag, operator) {
        ("mysql", "Int" | "Duration", "-") if !literal => "(CAST(0 AS SIGNED) - ",
        (_, _, "+") => "(+",
        _ => "(-",
    }
}

/// py: `_project/project_sql_emission_parameters.py:414`
/// The closing text of a CAST anchor; a Decimal header-parameter read passes its storage
/// `(precision, scale)`, which the cast names.
///
/// # Errors
/// `KeyError` for an unknown carrier, `ValueError` for a Decimal carrier without storage.
pub fn anchor_suffix(physical: &str, storage: Option<(i64, i64)>) -> Result<String, Raised> {
    #[cfg(feature = "forge-counters")]
    crate::forge_counters::hit("project_sql_emission_parameters.anchor_suffix");
    if physical == "my_uuid_bytes" {
        // The native parameter carries a canonical UUID string. Swap flag
        // zero retains all sixteen bytes in standard order.
        return Ok(", 0)".to_owned());
    }
    let find = |table: &[(&str, &'static str)]| {
        table
            .iter()
            .find(|(name, _)| *name == physical)
            .map(|(_, value)| *value)
    };
    let mut sql_type = find(SQL_TYPES)
        .or_else(|| find(HEADER_SQL_TYPES))
        .ok_or_else(|| Raised::new("KeyError", &format!("'{physical}'")))?
        .to_owned();
    if physical == "pg_numeric" || physical == "my_decimal" {
        let (precision, scale) =
            storage.ok_or_else(|| Raised::new("ValueError", "Decimal anchor carrier"))?;
        sql_type += &format!("({precision},{scale})");
    }
    let mut suffix = " AS ".to_owned() + &sql_type + ")";
    if physical == "pg_text" {
        suffix += " COLLATE \"C\"";
    } else if physical == "my_utf8mb4_text" {
        suffix += " COLLATE utf8mb4_0900_bin";
    }
    Ok(suffix)
}

/// py: `_project/project_sql_emission_parameters.py:432`
///
/// # Errors
/// As `result_value` and `literal_representation`; `AssertionError` for an untagged original.
pub fn representation(
    ast: &Ast,
    value: &SQLNullOrSQLAnchorOrSQLUnary,
    family: &str,
) -> Result<pyvalue::json::Value, Raised> {
    let original = match value {
        SQLNullOrSQLAnchorOrSQLUnary::SQLNull(_) => {
            let typed_null = || json_object(vec![("kind", json_str("typed_null"))]);
            return Ok(json_object(vec![
                ("storage", typed_null()),
                ("nullable", pyvalue::json::Value::Bool(true)),
                ("domain", typed_null()),
            ]));
        }
        SQLNullOrSQLAnchorOrSQLUnary::SQLAnchor(anchor) => &anchor.original,
        SQLNullOrSQLAnchorOrSQLUnary::SQLUnary(unary) => &unary.original,
    };
    let tag = tag_of(ast, original).ok_or_else(|| Raised::new("AssertionError", ""))?;
    let digits = value_nodes(value).last().and_then(leaf_digits);
    literal_representation(tag, &result_value(ast, value)?, family, digits)
}
fn json_object(items: Vec<(&str, pyvalue::json::Value)>) -> pyvalue::json::Value {
    pyvalue::json::Value::Object(
        items
            .into_iter()
            .map(|(key, value)| (pyvalue::json::Key::Str(pyvalue::PyStr::from(key)), value))
            .collect(),
    )
}

fn json_str(text: &str) -> pyvalue::json::Value {
    pyvalue::json::Value::Str(pyvalue::PyStr::from(text))
}

/// py: `_project/project_sql_emission_parameters.py:444`
/// The original exact literal-domain rule, without an AST or plan operand; `digits` is the type
/// (precision, scale) of a Decimal.
///
/// # Errors
/// `ValueError` when `result` is outside `tag`'s exact scalar domain.
pub fn literal_representation(
    tag: &str,
    result: &PyValue,
    family: &str,
    digits: Option<(i64, i64)>,
) -> Result<pyvalue::json::Value, Raised> {
    use pyvalue::json::Value as J;
    if !value_valid(tag, result, family) {
        return Err(Raised::new(
            "ValueError",
            "literal representation requires its exact scalar domain",
        ));
    }
    let storage = literal_physical(family, tag)
        .ok_or_else(|| Raised::new("KeyError", &format!("'{tag}'")))?;
    let mut storage = vec![("kind", json_str(storage))];
    let domain = match (tag, result) {
        ("Date", _) => json_object(vec![("kind", json_str("date"))]),
        ("Timestamp", _) => {
            storage.push(("fractional_seconds", J::Int(pyvalue::PyInt::from(6_u64))));
            json_object(vec![("kind", json_str("timestamp"))])
        }
        ("Decimal", _) => {
            let (precision, scale) =
                digits.ok_or_else(|| Raised::new("ValueError", "a Decimal literal's digits"))?;
            let digits = [
                ("precision", J::Int(precision.into())),
                ("scale", J::Int(scale.into())),
            ];
            storage.extend(digits.clone());
            let mut domain = vec![("kind", json_str("decimal"))];
            domain.extend(digits);
            json_object(domain)
        }
        ("Bool", _) => json_object(vec![("kind", json_str("bool01"))]),
        ("Int", PyValue::Int(int)) => json_object(vec![
            ("kind", json_str("int_range")),
            ("min", json_str(&int.decimal_unlimited())),
            ("max", json_str(&int.decimal_unlimited())),
        ]),
        ("Float", _) => json_object(vec![
            ("kind", json_str("finite_float")),
            ("format", json_str("binary64")),
        ]),
        (_, PyValue::Str(text)) => json_object(vec![
            ("kind", json_str("text")),
            (
                "max_characters",
                J::Int(pyvalue::PyInt::from(text.len() as u64)),
            ),
            (
                "encoding",
                json_str(if family == "postgres" {
                    "UTF8"
                } else {
                    "utf8mb4"
                }),
            ),
            (
                "collation",
                json_str(if family == "postgres" {
                    "C"
                } else {
                    "utf8mb4_0900_bin"
                }),
            ),
            ("padding", json_str("NO PAD")),
        ]),
        _ => unreachable!("value_valid admits only these"),
    };
    Ok(json_object(vec![
        ("storage", json_object(storage)),
        ("nullable", J::Bool(false)),
        ("domain", domain),
    ]))
}

/// py: `_project/project_sql_emission_parameters.py:467`
pub fn wire_value(tag: &str, value: &PyValue) -> PyValue {
    match (tag, value) {
        (_, PyValue::None) => PyValue::None,
        ("Int", PyValue::Int(int)) => {
            PyValue::Str(pyvalue::PyStr::from(int.decimal_unlimited().as_str()))
        }
        ("Float", PyValue::Float(float)) => {
            PyValue::Str(pyvalue::PyStr::from(pyvalue::float::hex(*float).as_str()))
        }
        ("Date", PyValue::Date(date)) => {
            PyValue::Str(pyvalue::PyStr::from(date.isoformat().as_str()))
        }
        ("Timestamp", PyValue::Datetime(stamp)) => {
            PyValue::Str(pyvalue::PyStr::from(stamp.isoformat_micro().as_str()))
        }
        ("Decimal", PyValue::Decimal(DecimalValue::Finite(decimal))) => {
            PyValue::Str(pyvalue::PyStr::from(decimal.format_f().as_str()))
        }
        _ => value.clone(),
    }
}

/// py: `_project/project_sql_emission_parameters.py:477`
/// A finite Decimal exactly representable as `numeric(precision, scale)`: never rounded,
/// never widened. (`quantize` under a 66-digit context: a result over 66 digits traps.)
pub fn decimal_fits(value: &PyValue, precision: i64, scale: i64) -> bool {
    let PyValue::Decimal(DecimalValue::Finite(decimal)) = value else {
        return false;
    };
    let (_, digits, exponent) = decimal.as_tuple();
    if digits.iter().all(|&d| d == 0) {
        return 1 <= precision;
    }
    let target = -scale;
    let length = digits.len() as i64;
    let exact_length = if exponent >= target {
        length + (exponent - target)
    } else {
        let drop = (target - exponent) as usize;
        if drop >= digits.len() || digits[digits.len() - drop..].iter().any(|&d| d != 0) {
            return false; // rounded: `exact != value`
        }
        length - drop as i64
    };
    exact_length <= 66 && exact_length <= precision
}

/// py: `_project/project_sql_emission_parameters.py:491`
/// A header value of `tag` on `family`; `decimal` is the declared (precision, scale) of a
/// Decimal parameter.
pub fn parameter_valid(
    tag: &str,
    value: &PyValue,
    family: &str,
    decimal: Option<(i64, i64)>,
) -> bool {
    if !value_valid(tag, value, family) {
        return false;
    }
    tag != "Decimal"
        || decimal.is_some_and(|(precision, scale)| decimal_fits(value, precision, scale))
}

/// py: `_project/project_sql_emission_parameters.py:501`
/// The one canonical text of a valid Decimal, Date, Timestamp or UUID value: the native
/// argument the anchor casts and its typed wire payload. A Decimal is written without
/// exponent or trailing zeros (`-0` is `0`), so equal values have one text.
///
/// # Errors
/// `ValueError` for another tag.
pub fn parameter_text(tag: &str, value: &PyValue) -> Result<String, Raised> {
    match (tag, value) {
        ("Decimal", PyValue::Decimal(DecimalValue::Finite(decimal))) => {
            let normalized = decimal
                .normalize(66)
                .map_err(|_| Raised::new("Overflow", "[<class 'decimal.Overflow'>]"))?;
            let (_, digits, _) = normalized.as_tuple();
            Ok(if digits.iter().all(|&d| d == 0) {
                "0".to_owned()
            } else {
                normalized.format_f()
            })
        }
        ("Date", PyValue::Date(date)) => Ok(date.isoformat()),
        ("Timestamp", PyValue::Datetime(stamp)) => Ok(stamp.isoformat_micro()),
        ("UUID", PyValue::Uuid(uuid)) => {
            let hex = format!("{uuid:032x}");
            Ok(format!(
                "{}-{}-{}-{}-{}",
                &hex[..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..]
            ))
        }
        ("Decimal" | "Date" | "Timestamp" | "UUID", _) => {
            panic!("parameter_text: {tag} value outside its domain")
        }
        _ => Err(Raised::new("ValueError", "parameter text tag")),
    }
}

/// `Decimal(text)` as far as `parameter_value` needs it: `Err(message)` when the constructor
/// raises `InvalidOperation`, `Ok(None)` for a non-finite value, else the finite value's
/// coefficient digits (ASCII-mapped, leading zeros kept) and exponent. CPython maps each
/// character (ASCII kept, `_` dropped, other whitespace to a space, other decimal digits to a
/// digit), strips whitespace, then reads the General Decimal Arithmetic grammar.
fn decimal_syntax(text: &pyvalue::PyStr) -> Result<Option<(String, i128)>, &'static str> {
    const SYNTAX: &str = "[<class 'decimal.ConversionSyntax'>]";
    let mut mapped = String::new();
    for cp in text.code_points() {
        if cp == u32::from(b'_') {
            continue;
        }
        if (1..=127).contains(&cp) {
            mapped.push(char::from_u32(cp).expect("ASCII"));
        } else if pyvalue::unicode::is_space(cp) {
            mapped.push(' ');
        } else if pyvalue::unicode::is_decimal(cp) {
            // shortcut: every non-ASCII digit reads as 0; only a rounding carry over 66 digits
            // (the Overflow edge below) could tell, and such a text is never canonical.
            mapped.push('0');
        } else {
            return Err(SYNTAX);
        }
    }
    let body = mapped.trim_matches(|c: char| pyvalue::unicode::is_space(c as u32));
    let unsigned = body.strip_prefix(['+', '-']).unwrap_or(body);
    let lower = unsigned.to_ascii_lowercase();
    if lower == "inf" || lower == "infinity" {
        return Ok(None);
    }
    if let Some(payload) = lower
        .strip_prefix("snan")
        .or_else(|| lower.strip_prefix("nan"))
    {
        return if payload.bytes().all(|b| b.is_ascii_digit()) {
            Ok(None)
        } else {
            Err(SYNTAX)
        };
    }
    let (mantissa, exponent) = match lower.split_once('e') {
        Some((m, e)) => (m, Some(e)),
        None => (lower.as_str(), None),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if int.is_empty() && frac.is_empty()
        || !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit())
    {
        return Err(SYNTAX);
    }
    let exponent = match exponent {
        None => 0,
        Some(e) => {
            let digits = e.strip_prefix(['+', '-']).unwrap_or(e);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(SYNTAX);
            }
            e.parse::<i128>().unwrap_or(i128::MAX)
        }
    };
    let coefficient = format!("{int}{frac}");
    let exponent = exponent.saturating_sub(frac.len() as i128);
    // shortcut: libmpdec's MAX_EMAX/MIN_ETINY limits on the adjusted exponent; only a corrupt
    // stored text reaches them.
    let significant = coefficient.trim_start_matches('0').len().max(1) as i128;
    if !(-1_999_999_999_999_999_997..=999_999_999_999_999_999)
        .contains(&(exponent + significant - 1))
    {
        return Err("[<class 'decimal.InvalidOperation'>]");
    }
    Ok(Some((coefficient, exponent)))
}

/// Exactly `n` ASCII digits as a number.
fn digits_of(text: &str, n: usize) -> Option<u32> {
    (text.len() == n && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().expect("digits"))
}

/// py: `_project/project_sql_emission_parameters.py:520`
/// The value of one canonical `parameter_text`; anything else raises.
///
/// # Errors
/// `ValueError` for a non-canonical text (whatever its reason in Python: the callers catch
/// the class only), `InvalidOperation` for a text `Decimal()` cannot read.
pub fn parameter_value(tag: &str, text: &PyValue) -> Result<PyValue, Raised> {
    let bad = || Raised::new("ValueError", "parameter text");
    let PyValue::Str(text) = text else {
        return Err(bad());
    };
    if text.len() > 80 {
        return Err(bad());
    }
    let ascii = text.as_str().filter(|t| t.is_ascii());
    let value = match tag {
        "Decimal" => {
            let Some((coefficient, exponent)) =
                decimal_syntax(text).map_err(|m| Raised::new("InvalidOperation", m))?
            else {
                return Err(bad()); // non-finite: outside the domain
            };
            // `parameter_text` normalizes under a 66-digit context (Emax 999999): an adjusted
            // exponent beyond it raises Overflow, which no caller catches.
            let digits = coefficient.trim_start_matches('0');
            if !digits.is_empty() {
                let carry = digits.len() > 66
                    && digits[..66].bytes().all(|b| b == b'9')
                    && digits.as_bytes()[66] >= b'5';
                if exponent + digits.len() as i128 - 1 + i128::from(carry) > 999_999 {
                    return Err(Raised::new("Overflow", "[<class 'decimal.Overflow'>]"));
                }
            }
            let canonical = ascii.filter(|t| {
                let digits = t.strip_prefix('-').unwrap_or(t);
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            });
            let decimal = canonical
                .and_then(pyvalue::decimal::PyDecimal::from_literal)
                .ok_or_else(bad)?;
            PyValue::Decimal(DecimalValue::Finite(decimal))
        }
        "Date" => {
            let t = ascii.ok_or_else(bad)?;
            let parts: Vec<&str> = t.split('-').collect();
            let [y, m, d] = parts[..] else {
                return Err(bad());
            };
            let date =
                (|| Date::new(digits_of(y, 4)? as i32, digits_of(m, 2)?, digits_of(d, 2)?))();
            PyValue::Date(date.ok_or_else(bad)?)
        }
        "Timestamp" => {
            let t = ascii.ok_or_else(bad)?;
            let stamp = (|| {
                let (day, time) = t.split_once(' ')?;
                let parts: Vec<&str> = day.split('-').collect();
                let [y, m, d] = parts[..] else { return None };
                let (hms, micro) = time.split_once('.')?;
                let parts: Vec<&str> = hms.split(':').collect();
                let [h, mi, s] = parts[..] else { return None };
                let stamp = Datetime {
                    date: Date::new(digits_of(y, 4)? as i32, digits_of(m, 2)?, digits_of(d, 2)?)?,
                    hour: digits_of(h, 2)?,
                    minute: digits_of(mi, 2)?,
                    second: digits_of(s, 2)?,
                    microsecond: digits_of(micro, 6)?,
                    utcoffset: None,
                };
                (stamp.hour < 24 && stamp.minute < 60 && stamp.second < 60).then_some(stamp)
            })();
            PyValue::Datetime(stamp.ok_or_else(bad)?)
        }
        "UUID" => {
            let t = ascii.ok_or_else(bad)?;
            let groups: Vec<&str> = t.split('-').collect();
            let shape = groups.iter().map(|g| g.len()).collect::<Vec<_>>() == [8, 4, 4, 4, 12];
            let lower_hex = t
                .bytes()
                .all(|b| b == b'-' || b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
            if !shape || !lower_hex {
                return Err(bad());
            }
            PyValue::Uuid(u128::from_str_radix(&t.replace('-', ""), 16).map_err(|_| bad())?)
        }
        _ => return Err(Raised::new("ValueError", "parameter text tag")),
    };
    if !value_valid(tag, &value, "postgres")
        || parameter_text(tag, &value)? != text.as_str().unwrap_or("")
    {
        return Err(bad());
    }
    Ok(value)
}

/// py: `_project/project_sql_emission_parameters.py:539`
/// The statement premises an anchor of `kind` (`"literal"` or `"parameter"`) and `tag` reads,
/// in request order; `statement_key` gives a premise's key when its scope is `"statement"`.
pub fn anchor_premises<'a, P>(
    premises: &'a [P],
    kind: &str,
    tag: &str,
    statement_key: impl Fn(&P) -> Option<&str>,
) -> Vec<&'a P> {
    premises
        .iter()
        .filter(|p| {
            statement_key(p).is_some_and(|key| {
                key == "operator_environment"
                    || (tag == "Text" && key == "client_encoding")
                    || (kind == "parameter" && key == "parameter_protocol")
            })
        })
        .collect()
}
