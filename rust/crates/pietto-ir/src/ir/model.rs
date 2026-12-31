//! Mirror of `pietto.ir.model` (`src/pietto/ir/model.py`, 1872 lines; Pietto 191f0eed).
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

/// Extra facts for a single file with relation blocks. The keys are the
/// unique relation symbols assigned during scope resolution. Column types
/// come from the corresponding RelationIR's checked output schema.
#[derive(Debug, Clone, Default)]
pub struct FileRelationsIR {
    pub locals: std::collections::BTreeSet<String>,
    /// Generated walk relations whose vertex comparisons require exact equality.
    pub walk_layers: std::collections::BTreeSet<String>,
    pub values: std::collections::BTreeMap<String, Vec<Vec<StaticValue>>>,
    /// The relations that PostgreSQL stores: groups that a partner's keys pick.
    pub stored: std::collections::BTreeSet<String>,
    /// Those that end in an `OFFSET 0`, out of which it keeps the conditions of their readers
    /// (`filter_guards`).
    pub fenced: std::collections::BTreeSet<String>,
    /// The queries that read a measure of a model whose value needs a SELECT of its own: the measure
    /// as it is written, and where.
    pub apart: std::collections::BTreeMap<String, (String, SourceSpan)>,
    /// For a warehouse, where the windows stand that take rows that tie.
    pub tied: std::collections::BTreeSet<SourceSpan>,
}

/// py: `ir/model.py:11`: `str | int | float | bool | date | None` (`date` includes `datetime`).
// `int` is i128: PIE-S2364 bounds a source Int literal to -2**63..=2**63 before its sign is applied.
#[derive(Debug, Clone)]
pub enum StaticValue {
    None,
    Bool(bool),
    Int(i128),
    Float(f64),
    /// A number read as a Decimal: its digits as written.
    Decimal(pyvalue::decimal::PyDecimal),
    Str(std::sync::Arc<str>),
    /// `datetime.date` as (year, month, day).
    Date(i32, u32, u32),
    /// A naive `datetime.datetime` (a `Timestamp` constant's value).
    DateTime(pietto_ast::ast_nodes::DateTime),
}
impl StaticValue {
    fn numeric(&self) -> Option<f64> {
        match self {
            Self::Bool(value) => Some(f64::from(u8::from(*value))),
            Self::Int(value) => Some(*value as f64),
            _ => self.binary64(),
        }
    }
    /// The value of a literal of type `Float`: for written digits, the nearest binary64.
    pub fn binary64(&self) -> Option<f64> {
        match self {
            Self::Float(value) => Some(*value),
            Self::Decimal(value) => Some(value.to_f64()),
            _ => None,
        }
    }
    /// Python `date.isoformat()`.
    pub fn date_isoformat(year: i32, month: u32, day: u32) -> String {
        format!("{year:04}-{month:02}-{day:02}")
    }
    /// Python `str(value)` of a `datetime`: `value.isoformat(sep=" ")`.
    pub fn datetime_str(value: &pietto_ast::ast_nodes::DateTime) -> String {
        value.isoformat().replacen('T', " ", 1)
    }
}
impl PartialEq for StaticValue {
    /// Python `==`: `True == 1 == 1.0`, NaN is unequal to itself.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Str(left), Self::Str(right)) => left == right,
            (Self::Date(a, b, c), Self::Date(d, e, f)) => (a, b, c) == (d, e, f),
            (Self::DateTime(left), Self::DateTime(right)) => left == right,
            (Self::Int(left), Self::Int(right)) => left == right,
            _ => match (self.numeric(), other.numeric()) {
                (Some(left), Some(right)) => left == right,
                _ => false,
            },
        }
    }
}
impl Eq for StaticValue {}
impl std::hash::Hash for StaticValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match self {
            Self::None => 0u8.hash(state),
            Self::Str(value) => value.hash(state),
            Self::Date(year, month, day) => (year, month, day).hash(state),
            Self::DateTime(value) => value.hash(state),
            // equal numbers hash alike, as in Python
            _ => self.numeric().map(f64::to_bits).hash(state),
        }
    }
}
impl PartialOrd for StaticValue {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for StaticValue {
    /// A total order for sorted containers only; Python does not order these values.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        format!("{self:?}").cmp(&format!("{other:?}"))
    }
}

/// py: `ir/model.py:14`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolNamespace {
    /// `TYPE`
    Type,
    /// `CALLABLE`
    Callable,
    /// `RELATION`
    Relation,
}
impl SymbolNamespace {
    pub const ALL: &'static [Self] = &[Self::Type, Self::Callable, Self::Relation];
    pub fn value(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Callable => "callable",
            Self::Relation => "relation",
        }
    }
}
impl PartialOrd for SymbolNamespace {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for SymbolNamespace {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:22`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeKindIR {
    /// `BUILTIN`
    Builtin,
    /// `TYPE_ALIAS`
    TypeAlias,
    /// `ENUM`
    Enum,
    /// `SHAPE`
    Shape,
    /// `UNKNOWN`
    Unknown,
}
impl TypeKindIR {
    pub const ALL: &'static [Self] = &[
        Self::Builtin,
        Self::TypeAlias,
        Self::Enum,
        Self::Shape,
        Self::Unknown,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::TypeAlias => "type_alias",
            Self::Enum => "enum",
            Self::Shape => "shape",
            Self::Unknown => "unknown",
        }
    }
}
impl PartialOrd for TypeKindIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TypeKindIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:32`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NullabilityIR {
    /// `NON_NULL`
    NonNull,
    /// `NULLABLE`
    Nullable,
    /// `UNKNOWN`
    Unknown,
}
impl NullabilityIR {
    pub const ALL: &'static [Self] = &[Self::NonNull, Self::Nullable, Self::Unknown];
    pub fn value(self) -> &'static str {
        match self {
            Self::NonNull => "non_null",
            Self::Nullable => "nullable",
            Self::Unknown => "unknown",
        }
    }
}
impl PartialOrd for NullabilityIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NullabilityIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:41`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceSpan {
    pub path: Option<pyvalue::PyStr>,
    pub line: i64,
    pub column: i64,
    pub end_line: i64,
    pub end_column: i64,
}

/// py: `ir/model.py:52`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SymbolId {
    pub namespace: crate::ir::model::SymbolNamespace,
    pub name: String,
}

/// py: `ir/model.py:60`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FieldId {
    pub owner: Option<std::sync::Arc<crate::ir::model::SymbolId>>,
    pub name: String,
    pub input: Option<i64>,
}

/// py: `ir/model.py:69`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeRefIR {
    pub symbol: Option<std::sync::Arc<crate::ir::model::SymbolId>>,
    pub canonical_symbol: Option<std::sync::Arc<crate::ir::model::SymbolId>>,
    pub declared_name: String,
    pub canonical_name: String,
    pub kind: crate::ir::model::TypeKindIR,
    pub canonical_kind: crate::ir::model::TypeKindIR,
    pub nullability: crate::ir::model::NullabilityIR,
    pub digits: pietto_semantic::semantic::decimal_types::Digits,
}

/// py: `ir/model.py:82`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowFieldIR {
    pub name: String,
    pub type_ref: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub nullability: crate::ir::model::NullabilityIR,
    pub span: Option<std::sync::Arc<crate::ir::model::SourceSpan>>,
}

/// py: `ir/model.py:92`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowSchemaIR {
    pub fields: Vec<std::sync::Arc<crate::ir::model::RowFieldIR>>,
    pub is_unknown: bool,
}

/// py: `ir/model.py:100`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ExpressionIR {
    AggregateCallIR(std::sync::Arc<crate::ir::model::AggregateCallIR>),
    LiteralIR(std::sync::Arc<crate::ir::model::LiteralIR>),
    FieldRefIR(std::sync::Arc<crate::ir::model::FieldRefIR>),
    AnyFieldIR(std::sync::Arc<crate::ir::model::AnyFieldIR>),
    ExistsIR(std::sync::Arc<crate::ir::model::ExistsIR>),
    CallIR(std::sync::Arc<crate::ir::model::CallIR>),
    UnaryIR(std::sync::Arc<crate::ir::model::UnaryIR>),
    ConditionalIR(std::sync::Arc<crate::ir::model::ConditionalIR>),
    MembershipIR(std::sync::Arc<crate::ir::model::MembershipIR>),
    CastIR(std::sync::Arc<crate::ir::model::CastIR>),
    BinaryIR(std::sync::Arc<crate::ir::model::BinaryIR>),
    ComparisonIR(std::sync::Arc<crate::ir::model::ComparisonIR>),
    BetweenIR(std::sync::Arc<crate::ir::model::BetweenIR>),
    IsNullIR(std::sync::Arc<crate::ir::model::IsNullIR>),
    WindowCallIR(std::sync::Arc<crate::ir::model::WindowCallIR>),
    AggregateWindowCallIR(std::sync::Arc<crate::ir::model::AggregateWindowCallIR>),
    ExpressionIRBase(std::sync::Arc<ExpressionIRBase>),
}
impl ExpressionIR {}
/// The base class's own instances.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExpressionIRBase {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
}

/// py: `ir/model.py:108`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AggregateCallIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub function: String,
    pub arguments: Vec<crate::ir::model::ExpressionIR>,
    pub order_by: Vec<std::sync::Arc<crate::ir::model::OrderItemIR>>,
    /// A `sum` that can find no value to add: its SQL gives 0 there.
    pub or_zero: bool,
}

/// py: `ir/model.py:117`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LiteralIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub value: crate::ir::model::StaticValue,
}

/// py: `ir/model.py:124`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FieldRefIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub name: String,
    pub qualifier: Vec<String>,
    pub field: Option<std::sync::Arc<crate::ir::model::FieldId>>,
}

/// py: `ir/model.py:133`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnyFieldIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub binding: String,
    pub source_binding: String,
    pub name: String,
    pub relation: std::sync::Arc<crate::ir::model::SymbolId>,
}
impl AnyFieldIR {
    /// py: line 141
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.binding.is_empty()
            || self.source_binding.is_empty()
            || self.name.is_empty()
            || self.relation.namespace != SymbolNamespace::Relation
        {
            return Err(ir_value_error(
                "ANY fields require a local binding and relation identity",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:152`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExistsIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub target: std::sync::Arc<crate::ir::model::SymbolId>,
    pub binding: String,
    pub connector: Option<std::sync::Arc<crate::ir::model::ConnectorIR>>,
    pub authored_span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub authored_occurrence: i64,
    pub current_occurrence: i64,
    pub authored_context_span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub context_span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub owner: std::sync::Arc<crate::ir::model::SymbolId>,
    pub authored_join_count: i64,
    pub join_prefix_count: i64,
    pub predicate: crate::ir::model::ExpressionIR,
    pub captures: Vec<crate::ir::model::ExpressionIR>,
}
impl ExistsIR {
    /// py: line 169 (the exact-type checks are Rust's types)
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let predicate_type = self.predicate.value_type();
        if self.target.namespace != SymbolNamespace::Relation
            || self.binding.is_empty()
            || self.authored_occurrence < 0
            || self.current_occurrence < 0
            || self.owner.namespace != SymbolNamespace::Relation
            || self.authored_join_count < 0
            || self.join_prefix_count < 0
            || self.captures.iter().any(|item| {
                !matches!(
                    item,
                    ExpressionIR::FieldRefIR(_) | ExpressionIR::AnyFieldIR(_)
                )
            })
            || self.value_type.canonical_name != "Bool"
            || self.value_type.nullability != NullabilityIR::NonNull
            || (predicate_type.canonical_name != "Bool"
                && !matches!(&self.predicate, ExpressionIR::LiteralIR(literal) if literal.value == StaticValue::None))
        {
            return Err(ir_value_error(
                "Scalar ANY requires a resolved relation and Bool predicate",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:205`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CallIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub callee: String,
    pub callee_symbol: Option<std::sync::Arc<crate::ir::model::SymbolId>>,
    pub arguments: Vec<crate::ir::model::ExpressionIR>,
}

/// py: `ir/model.py:214`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UnaryIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub operator: String,
    pub operand: crate::ir::model::ExpressionIR,
}

/// py: `ir/model.py:222`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConditionalIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub when_true: crate::ir::model::ExpressionIR,
    pub condition: crate::ir::model::ExpressionIR,
    pub when_false: crate::ir::model::ExpressionIR,
}

/// py: `ir/model.py:231`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MembershipIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub value: crate::ir::model::ExpressionIR,
    pub options: Vec<crate::ir::model::ExpressionIR>,
    pub negated: bool,
}

/// py: `ir/model.py:240`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CastIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub value: crate::ir::model::ExpressionIR,
    pub target: std::sync::Arc<crate::ir::model::TypeRefIR>,
}

/// py: `ir/model.py:248`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BinaryIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub left: crate::ir::model::ExpressionIR,
    pub operator: String,
    pub right: crate::ir::model::ExpressionIR,
}

/// py: `ir/model.py:257`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ComparisonIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub left: crate::ir::model::ExpressionIR,
    pub operator: String,
    pub right: crate::ir::model::ExpressionIR,
}

/// py: `ir/model.py:266`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BetweenIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub value: crate::ir::model::ExpressionIR,
    pub lower: crate::ir::model::ExpressionIR,
    pub upper: crate::ir::model::ExpressionIR,
}

/// py: `ir/model.py:275`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IsNullIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub value: crate::ir::model::ExpressionIR,
    pub negated: bool,
}

/// py: `ir/model.py:283`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExpressionLoweringResult {
    pub expression: Option<crate::ir::model::ExpressionIR>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}

/// py: `ir/model.py:291`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DefinitionIR {
    TypeIR(std::sync::Arc<crate::ir::model::TypeIR>),
    EnumIR(std::sync::Arc<crate::ir::model::EnumIR>),
    ShapeIR(std::sync::Arc<crate::ir::model::ShapeIR>),
    ConstraintIR(std::sync::Arc<crate::ir::model::ConstraintIR>),
    DeriveIR(std::sync::Arc<crate::ir::model::DeriveIR>),
    SourceIR(std::sync::Arc<crate::ir::model::SourceIR>),
    RelationIR(std::sync::Arc<crate::ir::model::RelationIR>),
}
impl DefinitionIR {}

/// py: `ir/model.py:296`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeIR {
    pub symbol: std::sync::Arc<crate::ir::model::SymbolId>,
    pub name: String,
    pub declared_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub canonical_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:307`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EnumIR {
    pub symbol: std::sync::Arc<crate::ir::model::SymbolId>,
    pub name: String,
    pub members: Vec<String>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:317`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeFieldDeriveIR {
    pub expression: crate::ir::model::ExpressionIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:325`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeFieldIR {
    pub name: String,
    pub type_ref: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub nullability: crate::ir::model::NullabilityIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub derive: Option<std::sync::Arc<crate::ir::model::ShapeFieldDeriveIR>>,
}

/// py: `ir/model.py:336`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeCheckIR {
    pub name: String,
    pub expression: crate::ir::model::ExpressionIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:345`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeUniqueIR {
    pub name: String,
    pub fields: Vec<String>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:354`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeIndexIR {
    pub name: String,
    pub fields: Vec<String>,
    pub predicate: Option<crate::ir::model::ExpressionIR>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:363`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ShapeItemIR {
    ShapeFieldIR(std::sync::Arc<crate::ir::model::ShapeFieldIR>),
    ShapeCheckIR(std::sync::Arc<crate::ir::model::ShapeCheckIR>),
    ShapeUniqueIR(std::sync::Arc<crate::ir::model::ShapeUniqueIR>),
    ShapeIndexIR(std::sync::Arc<crate::ir::model::ShapeIndexIR>),
}

/// py: `ir/model.py:367`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeIR {
    pub symbol: std::sync::Arc<crate::ir::model::SymbolId>,
    pub name: String,
    pub fields: Vec<std::sync::Arc<crate::ir::model::ShapeFieldIR>>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub items: Vec<crate::ir::model::ShapeItemIR>,
}

/// py: `ir/model.py:378`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ParameterIR {
    pub name: String,
    pub type_ref: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:387`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConstraintIR {
    pub symbol: std::sync::Arc<crate::ir::model::SymbolId>,
    pub name: String,
    pub parameters: Vec<std::sync::Arc<crate::ir::model::ParameterIR>>,
    pub return_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub body: crate::ir::model::ExpressionIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:399`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeriveIR {
    pub symbol: std::sync::Arc<crate::ir::model::SymbolId>,
    pub name: String,
    pub parameters: Vec<std::sync::Arc<crate::ir::model::ParameterIR>>,
    pub return_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub body: crate::ir::model::ExpressionIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:411`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectorIR {
    pub name: String,
    pub arguments: Vec<crate::ir::model::StaticValue>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:420`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceIR {
    pub symbol: std::sync::Arc<crate::ir::model::SymbolId>,
    pub name: String,
    pub shape_symbol: Option<std::sync::Arc<crate::ir::model::SymbolId>>,
    pub row_schema: std::sync::Arc<crate::ir::model::RowSchemaIR>,
    pub connector: std::sync::Arc<crate::ir::model::ConnectorIR>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:431`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RelationKindIR {
    /// `TABLE`
    Table,
    /// `QUERY`
    Query,
}
impl RelationKindIR {
    pub const ALL: &'static [Self] = &[Self::Table, Self::Query];
    pub fn value(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Query => "query",
        }
    }
}
impl PartialOrd for RelationKindIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RelationKindIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:439`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationSourceIR {
    pub target: std::sync::Arc<crate::ir::model::SymbolId>,
    pub name: String,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:447`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RelationInputRoleIR {
    /// `FROM`
    From,
    /// `TARGET`
    Target,
}
impl RelationInputRoleIR {
    pub const ALL: &'static [Self] = &[Self::From, Self::Target];
    pub fn value(self) -> &'static str {
        match self {
            Self::From => "from",
            Self::Target => "target",
        }
    }
}
impl PartialOrd for RelationInputRoleIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RelationInputRoleIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:455`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationInputIR {
    pub ordinal: i64,
    pub role: crate::ir::model::RelationInputRoleIR,
    pub target: std::sync::Arc<crate::ir::model::SymbolId>,
    pub binding: String,
    pub visible: bool,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:466`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JoinKindIR {
    /// `INNER`
    Inner,
    /// `LEFT`
    Left,
    /// `RIGHT`
    Right,
    /// `FULL`
    Full,
    /// `CROSS`
    Cross,
    /// `SEMI`
    Semi,
    /// `ANTI`
    Anti,
}
impl JoinKindIR {
    pub const ALL: &'static [Self] = &[
        Self::Inner,
        Self::Left,
        Self::Right,
        Self::Full,
        Self::Cross,
        Self::Semi,
        Self::Anti,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Inner => "inner",
            Self::Left => "left",
            Self::Right => "right",
            Self::Full => "full",
            Self::Cross => "cross",
            Self::Semi => "semi",
            Self::Anti => "anti",
        }
    }
}
impl PartialOrd for JoinKindIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for JoinKindIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:479`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JoinEqualityIR {
    pub left: std::sync::Arc<crate::ir::model::FieldRefIR>,
    pub right: std::sync::Arc<crate::ir::model::FieldRefIR>,
}

/// py: `ir/model.py:487`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JoinHopIR {
    pub relationship: String,
    pub left_input: i64,
    pub right_input: i64,
    pub equalities: Vec<std::sync::Arc<crate::ir::model::JoinEqualityIR>>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:498`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JoinIR {
    pub ordinal: i64,
    pub kind: crate::ir::model::JoinKindIR,
    pub source_input: i64,
    pub source_inferred: bool,
    pub target_input: i64,
    pub hops: Vec<std::sync::Arc<crate::ir::model::JoinHopIR>>,
    pub condition: Option<crate::ir::model::ExpressionIR>,
    pub null_extends: Vec<i64>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub latest: Option<std::sync::Arc<crate::ir::model::FieldRefIR>>,
}

/// py: `ir/model.py:514`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FilterIR {
    pub expression: crate::ir::model::ExpressionIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:522`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResultPredicateIR {
    pub expression: crate::ir::model::ExpressionIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:530`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct QualifyIR {
    pub expression: crate::ir::model::ExpressionIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:538`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectionIR {
    pub name: Option<String>,
    pub expression: crate::ir::model::ExpressionIR,
    pub type_ref: Option<std::sync::Arc<crate::ir::model::TypeRefIR>>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:547`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderDirectionIR {
    /// `ASC`
    Asc,
    /// `DESC`
    Desc,
}
impl OrderDirectionIR {
    pub const ALL: &'static [Self] = &[Self::Asc, Self::Desc];
    pub fn value(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}
impl PartialOrd for OrderDirectionIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for OrderDirectionIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:554`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFunctionRoleIR {
    /// `WINDOW_FUNCTION`
    WindowFunction,
}
impl WindowFunctionRoleIR {
    pub const ALL: &'static [Self] = &[Self::WindowFunction];
    pub fn value(self) -> &'static str {
        match self {
            Self::WindowFunction => "window_function",
        }
    }
}
impl PartialOrd for WindowFunctionRoleIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFunctionRoleIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:561`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowFunctionIdentityIR {
    pub namespace: Vec<String>,
    pub name: String,
    pub role: crate::ir::model::WindowFunctionRoleIR,
}
impl WindowFunctionIdentityIR {
    /// py: line 568
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.namespace.iter().any(String::is_empty) {
            return Err(ir_value_error("namespace components must be non-empty"));
        }
        if self.name.is_empty() {
            return Err(ir_value_error("name must be non-empty"));
        }
        Ok(())
    }
}

/// py: `ir/model.py:588`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowOrderItemIR {
    pub expression: crate::ir::model::ExpressionIR,
    pub direction: crate::ir::model::OrderDirectionIR,
    pub direction_is_explicit: bool,
    /// Whether `None` sorts first; it sorts last otherwise.
    pub nulls_first: bool,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}
impl WindowOrderItemIR {
    /// py: line 596
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if !self.direction_is_explicit && self.direction != OrderDirectionIR::Asc {
            return Err(ir_value_error(
                "an omitted direction must have effective ASC direction",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:614`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFrameUnitIR {
    /// `ROWS`
    Rows,
    /// `RANGE`
    Range,
    /// `GROUPS`
    Groups,
}
impl WindowFrameUnitIR {
    pub const ALL: &'static [Self] = &[Self::Rows, Self::Range, Self::Groups];
    pub fn value(self) -> &'static str {
        match self {
            Self::Rows => "ROWS",
            Self::Range => "RANGE",
            Self::Groups => "GROUPS",
        }
    }
}
impl PartialOrd for WindowFrameUnitIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFrameUnitIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:620`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFrameBoundKindIR {
    /// `UNBOUNDED_PRECEDING`
    UnboundedPreceding,
    /// `OFFSET_PRECEDING`
    OffsetPreceding,
    /// `CURRENT_ROW`
    CurrentRow,
    /// `OFFSET_FOLLOWING`
    OffsetFollowing,
    /// `UNBOUNDED_FOLLOWING`
    UnboundedFollowing,
}
impl WindowFrameBoundKindIR {
    pub const ALL: &'static [Self] = &[
        Self::UnboundedPreceding,
        Self::OffsetPreceding,
        Self::CurrentRow,
        Self::OffsetFollowing,
        Self::UnboundedFollowing,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::UnboundedPreceding => "UNBOUNDED PRECEDING",
            Self::OffsetPreceding => "OFFSET PRECEDING",
            Self::CurrentRow => "CURRENT ROW",
            Self::OffsetFollowing => "OFFSET FOLLOWING",
            Self::UnboundedFollowing => "UNBOUNDED FOLLOWING",
        }
    }
}
impl PartialOrd for WindowFrameBoundKindIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFrameBoundKindIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:628`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowFrameExclusionIR {
    /// `NO_OTHERS`
    NoOthers,
    /// `CURRENT_ROW`
    CurrentRow,
    /// `GROUP`
    Group,
    /// `TIES`
    Ties,
}
impl WindowFrameExclusionIR {
    pub const ALL: &'static [Self] = &[Self::NoOthers, Self::CurrentRow, Self::Group, Self::Ties];
    pub fn value(self) -> &'static str {
        match self {
            Self::NoOthers => "NO OTHERS",
            Self::CurrentRow => "CURRENT ROW",
            Self::Group => "GROUP",
            Self::Ties => "TIES",
        }
    }
}
impl PartialOrd for WindowFrameExclusionIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowFrameExclusionIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:635`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowNullTreatmentIR {
    /// `RESPECT_NULLS`
    RespectNulls,
    /// `IGNORE_NULLS`
    IgnoreNulls,
}
impl WindowNullTreatmentIR {
    pub const ALL: &'static [Self] = &[Self::RespectNulls, Self::IgnoreNulls];
    pub fn value(self) -> &'static str {
        match self {
            Self::RespectNulls => "respect_nulls",
            Self::IgnoreNulls => "ignore_nulls",
        }
    }
}
impl PartialOrd for WindowNullTreatmentIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowNullTreatmentIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:640`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowNthDirectionIR {
    /// `FROM_FIRST`
    FromFirst,
    /// `FROM_LAST`
    FromLast,
}
impl WindowNthDirectionIR {
    pub const ALL: &'static [Self] = &[Self::FromFirst, Self::FromLast];
    pub fn value(self) -> &'static str {
        match self {
            Self::FromFirst => "from_first",
            Self::FromLast => "from_last",
        }
    }
}
impl PartialOrd for WindowNthDirectionIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowNthDirectionIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:645`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowUseKindIR {
    /// `NAMED_DIRECT`
    NamedDirect,
    /// `NAMED_EXTENDED`
    NamedExtended,
}
impl WindowUseKindIR {
    pub const ALL: &'static [Self] = &[Self::NamedDirect, Self::NamedExtended];
    pub fn value(self) -> &'static str {
        match self {
            Self::NamedDirect => "named_direct",
            Self::NamedExtended => "named_extended",
        }
    }
}
impl PartialOrd for WindowUseKindIR {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowUseKindIR {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `ir/model.py:651`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowFrameBoundIR {
    pub kind: crate::ir::model::WindowFrameBoundKindIR,
    pub offset: Option<crate::ir::model::ExpressionIR>,
}
impl WindowFrameBoundIR {
    /// py: line 655
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let offset_kind = matches!(
            self.kind,
            WindowFrameBoundKindIR::OffsetPreceding | WindowFrameBoundKindIR::OffsetFollowing
        );
        if offset_kind && self.offset.is_none() {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::TypeError,
                message: "offset frame bounds require expression IR".to_owned(),
            });
        }
        if !offset_kind && self.offset.is_some() {
            return Err(ir_value_error("non-offset frame bounds forbid offset IR"));
        }
        Ok(())
    }
}

/// py: `ir/model.py:669`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowFrameIR {
    pub unit: crate::ir::model::WindowFrameUnitIR,
    pub start: std::sync::Arc<crate::ir::model::WindowFrameBoundIR>,
    pub end: std::sync::Arc<crate::ir::model::WindowFrameBoundIR>,
    pub exclusion: crate::ir::model::WindowFrameExclusionIR,
    pub frame_is_explicit: bool,
    pub end_is_explicit: bool,
    pub exclusion_is_explicit: bool,
}
impl WindowFrameIR {
    /// py: line 678
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if !self.frame_is_explicit && (self.end_is_explicit || self.exclusion_is_explicit) {
            return Err(ir_value_error(
                "default frames forbid authored subcomponent flags",
            ));
        }
        if !self.frame_is_explicit
            && (self.unit != WindowFrameUnitIR::Range
                || self.start.kind != WindowFrameBoundKindIR::UnboundedPreceding
                || self.end.kind != WindowFrameBoundKindIR::CurrentRow
                || self.exclusion != WindowFrameExclusionIR::NoOthers)
        {
            return Err(ir_value_error(
                "default frame IR must retain Pietto effective defaults",
            ));
        }
        if self.frame_is_explicit
            && !self.end_is_explicit
            && self.end.kind != WindowFrameBoundKindIR::CurrentRow
        {
            return Err(ir_value_error(
                "shorthand frame IR requires an effective CURRENT ROW end",
            ));
        }
        if !self.exclusion_is_explicit && self.exclusion != WindowFrameExclusionIR::NoOthers {
            return Err(ir_value_error(
                "omitted frame exclusion must mean NO OTHERS",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:721`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowRelationOccurrenceIR {
    pub symbol: std::sync::Arc<crate::ir::model::SymbolId>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}
impl WindowRelationOccurrenceIR {
    /// py: line 725
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.symbol.namespace != SymbolNamespace::Relation {
            return Err(ir_value_error(
                "window relation owner must use the relation namespace",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:735`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NamedWindowOccurrenceIR {
    pub owner: std::sync::Arc<crate::ir::model::WindowRelationOccurrenceIR>,
    pub ordinal: i64,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}
impl NamedWindowOccurrenceIR {
    /// py: line 740
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.ordinal < 0 {
            return Err(ir_value_error(
                "named window occurrence ordinal must be nonnegative",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:750`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NamedWindowBaseIR {
    pub spelling: String,
    pub target: std::sync::Arc<crate::ir::model::NamedWindowOccurrenceIR>,
}
impl NamedWindowBaseIR {
    /// py: line 754
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.spelling.is_empty() {
            return Err(ir_value_error(
                "named window base spelling must be nonempty",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:762`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NamedWindowLocalSpecIR {
    pub partition_by: Vec<crate::ir::model::ExpressionIR>,
    pub order_by: Vec<std::sync::Arc<crate::ir::model::WindowOrderItemIR>>,
    pub frame: Option<std::sync::Arc<crate::ir::model::WindowFrameIR>>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}
impl NamedWindowLocalSpecIR {
    /// py: line 768
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self
            .frame
            .as_ref()
            .is_some_and(|frame| !frame.frame_is_explicit)
        {
            return Err(ir_value_error(
                "named window local frames require authored evidence",
            ));
        }
        Ok(())
    }
    /// py: line 785
    pub fn has_components(&self) -> bool {
        !self.partition_by.is_empty() || !self.order_by.is_empty() || self.frame.is_some()
    }
}

/// py: `ir/model.py:790`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NamedWindowDeclarationIR {
    pub occurrence: std::sync::Arc<crate::ir::model::NamedWindowOccurrenceIR>,
    pub name: String,
    pub base: Option<std::sync::Arc<crate::ir::model::NamedWindowBaseIR>>,
    pub local_spec: std::sync::Arc<crate::ir::model::NamedWindowLocalSpecIR>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}
impl NamedWindowDeclarationIR {
    /// py: line 797
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.name.is_empty() {
            return Err(ir_value_error(
                "named window declaration name must be nonempty",
            ));
        }
        if self.span != self.occurrence.span {
            return Err(ir_value_error(
                "named window declaration span must match its occurrence",
            ));
        }
        if self
            .base
            .as_ref()
            .is_some_and(|base| base.target.owner != self.occurrence.owner)
        {
            return Err(ir_value_error(
                "named window declaration base must stay relation-local",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:813`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowUseOccurrenceIR {
    pub owner: std::sync::Arc<crate::ir::model::WindowRelationOccurrenceIR>,
    pub selected_output_ordinal: i64,
    pub kind: crate::ir::model::WindowUseKindIR,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}
impl WindowUseOccurrenceIR {
    /// py: line 819
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.selected_output_ordinal < 0 {
            return Err(ir_value_error(
                "named window use ordinal must be nonnegative",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:834`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NamedWindowUseIR {
    pub occurrence: std::sync::Arc<crate::ir::model::WindowUseOccurrenceIR>,
    pub target: std::sync::Arc<crate::ir::model::NamedWindowOccurrenceIR>,
    pub reference_spelling: String,
    pub local_spec: std::sync::Arc<crate::ir::model::NamedWindowLocalSpecIR>,
}
impl NamedWindowUseIR {
    /// py: line 840
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.reference_spelling.is_empty() {
            return Err(ir_value_error(
                "named window reference spelling must be nonempty",
            ));
        }
        if self.target.owner != self.occurrence.owner {
            return Err(ir_value_error(
                "named window use target must stay relation-local",
            ));
        }
        if self.occurrence.kind == WindowUseKindIR::NamedDirect && self.local_spec.has_components()
        {
            return Err(ir_value_error(
                "named window use kind must match local components",
            ));
        }
        Ok(())
    }
}

/// py: `ir/model.py:859`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowSpecIR {
    pub partition_by: Vec<crate::ir::model::ExpressionIR>,
    pub order_by: Vec<std::sync::Arc<crate::ir::model::WindowOrderItemIR>>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub frame: Option<std::sync::Arc<crate::ir::model::WindowFrameIR>>,
}
impl WindowSpecIR {
    /// py: line 867: every check is an exact-type check, which Rust's types make.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        Ok(())
    }
}

/// py: `ir/model.py:886`
pub const _WINDOW_ARGUMENT_ARITIES: &[(&str, &[i64])] = &[
    ("row_number", &[0]),
    ("rank", &[0]),
    ("dense_rank", &[0]),
    ("percent_rank", &[0]),
    ("cume_dist", &[0]),
    ("ntile", &[1]),
    ("lag", &[1, 2, 3]),
    ("lead", &[1, 2, 3]),
    ("first_value", &[1]),
    ("last_value", &[1]),
    ("nth_value", &[2]),
];

/// py: `ir/model.py:902`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowCallIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub identity: std::sync::Arc<crate::ir::model::WindowFunctionIdentityIR>,
    pub arguments: Vec<crate::ir::model::ExpressionIR>,
    pub spec: std::sync::Arc<crate::ir::model::WindowSpecIR>,
    pub null_treatment: Option<crate::ir::model::WindowNullTreatmentIR>,
    pub null_treatment_is_explicit: bool,
    pub nth_direction: Option<crate::ir::model::WindowNthDirectionIR>,
    pub nth_direction_is_explicit: bool,
    pub named_use: Option<std::sync::Arc<crate::ir::model::NamedWindowUseIR>>,
}
impl WindowCallIR {
    /// py: line 914 (the exact-type checks are Rust's types)
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.spec.order_by.is_empty() {
            return Err(ir_value_error(
                "window call requires at least one order item",
            ));
        }
        if !self.identity.namespace.is_empty() {
            return Err(ir_value_error(
                "builtin window call identity namespace must be empty",
            ));
        }
        let name = self.identity.name.as_str();
        let Some((_, arities)) = _WINDOW_ARGUMENT_ARITIES
            .iter()
            .find(|(key, _)| *key == name)
        else {
            return Err(ir_value_error("window call identity is unsupported"));
        };
        if !arities.contains(&(self.arguments.len() as i64)) {
            return Err(ir_value_error("window call argument arity is invalid"));
        }
        let null_applies = matches!(
            name,
            "lag" | "lead" | "first_value" | "last_value" | "nth_value"
        );
        if null_applies == self.null_treatment.is_none() {
            return Err(ir_value_error(
                "window NULL treatment must match function policy",
            ));
        }
        if !null_applies && self.null_treatment_is_explicit {
            return Err(ir_value_error(
                "inapplicable NULL treatment cannot be explicit",
            ));
        }
        if self.null_treatment == Some(WindowNullTreatmentIR::IgnoreNulls)
            && !self.null_treatment_is_explicit
        {
            return Err(ir_value_error(
                "IGNORE NULLS cannot have omitted authorship",
            ));
        }
        if name == "nth_value" {
            match self.nth_direction {
                None => return Err(ir_value_error("nth_value IR requires a direction")),
                Some(WindowNthDirectionIR::FromLast) if !self.nth_direction_is_explicit => {
                    return Err(ir_value_error("FROM LAST cannot have omitted authorship"));
                }
                Some(_) => {}
            }
        } else if self.nth_direction.is_some() || self.nth_direction_is_explicit {
            return Err(ir_value_error("non-nth window IR forbids nth direction"));
        }
        let frame_sensitive = matches!(name, "first_value" | "last_value" | "nth_value");
        if frame_sensitive == self.spec.frame.is_none() {
            return Err(ir_value_error("window frame IR must match function policy"));
        }
        if frame_sensitive {
            if self.value_type.nullability != NullabilityIR::Nullable {
                return Err(ir_value_error("frame-value IR requires a nullable result"));
            }
            // A grouped window reads a selected aggregate output as its call.
            let first = &self.arguments[0];
            if !matches!(
                first,
                ExpressionIR::FieldRefIR(_)
                    | ExpressionIR::LiteralIR(_)
                    | ExpressionIR::AggregateCallIR(_)
            ) {
                return Err(ir_value_error(
                    "frame-value IR requires one bounded value input",
                ));
            }
            let value_type = first.value_type();
            // A type alias input binds T to the builtin type it expands to.
            let same = TypeRefIR {
                nullability: self.value_type.nullability,
                ..(**value_type).clone()
            };
            let canonical = TypeRefIR {
                symbol: value_type.canonical_symbol.clone(),
                declared_name: value_type.canonical_name.clone(),
                kind: value_type.canonical_kind,
                ..same.clone()
            };
            if *self.value_type != same && *self.value_type != canonical {
                return Err(ir_value_error(
                    "frame-value input and result must share exact T",
                ));
            }
        }
        if name == "nth_value" {
            let ExpressionIR::LiteralIR(position) = &self.arguments[1] else {
                return Err(ir_value_error(
                    "nth_value IR requires a positive integer literal",
                ));
            };
            if !matches!(position.value, StaticValue::Int(value) if value >= 1) {
                return Err(ir_value_error(
                    "nth_value IR requires a positive integer literal",
                ));
            }
            let position_type = &position.value_type;
            let int_symbol = SymbolId {
                namespace: SymbolNamespace::Type,
                name: "Int".to_owned(),
            };
            if position_type.symbol.as_deref() != Some(&int_symbol)
                || position_type.canonical_symbol.as_deref() != Some(&int_symbol)
                || position_type.declared_name != "Int"
                || position_type.canonical_name != "Int"
                || position_type.kind != TypeKindIR::Builtin
                || position_type.canonical_kind != TypeKindIR::Builtin
                || position_type.nullability != NullabilityIR::NonNull
            {
                return Err(ir_value_error(
                    "nth_value IR requires exact non-null Int typing",
                ));
            }
        }
        Ok(())
    }
}

/// py: `ir/model.py:1029`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AggregateWindowCallIR {
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub value_type: std::sync::Arc<crate::ir::model::TypeRefIR>,
    pub function: String,
    pub arguments: Vec<crate::ir::model::ExpressionIR>,
    pub spec: std::sync::Arc<crate::ir::model::WindowSpecIR>,
    pub named_use: Option<std::sync::Arc<crate::ir::model::NamedWindowUseIR>>,
    /// As [`AggregateCallIR::or_zero`].
    pub or_zero: bool,
}
impl AggregateWindowCallIR {
    /// py: line 1037 (the exact-type checks are Rust's types)
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        let arities: &[usize] = match self.function.as_str() {
            "count" => &[0, 1],
            "sum" | "avg" | "min" | "max" => &[1],
            _ => return Err(ir_value_error("aggregate window function is unsupported")),
        };
        if !arities.contains(&self.arguments.len()) {
            return Err(ir_value_error("aggregate window argument arity is invalid"));
        }
        if self
            .spec
            .frame
            .as_ref()
            .is_some_and(|frame| frame.unit == WindowFrameUnitIR::Groups)
            && self.spec.order_by.is_empty()
        {
            return Err(ir_value_error(
                "GROUPS aggregate windows require an ORDER BY",
            ));
        }
        if self
            .named_use
            .as_ref()
            .is_some_and(|named_use| named_use.occurrence.span != self.span)
        {
            return Err(ir_value_error(
                "aggregate named window use must retain its source span",
            ));
        }
        if self
            .arguments
            .iter()
            .chain(&self.spec.partition_by)
            .any(_aggregate_window_contains_window)
            || self
                .spec
                .order_by
                .iter()
                .any(|item| _aggregate_window_contains_window(&item.expression))
        {
            return Err(ir_value_error(
                "aggregate windows cannot contain nested window calls",
            ));
        }
        if !aggregate_call_contract(&self.function, &self.arguments, &self.value_type, &[], true)
            || !zero_contract(
                &self.function,
                self.or_zero,
                &self.arguments,
                &self.value_type,
            )
        {
            return Err(ir_value_error(
                "aggregate window arguments or result violate its contract",
            ));
        }
        Ok(())
    }
}

pub fn _aggregate_window_builtin_type(
    expression: &crate::ir::model::ExpressionIR,
) -> Option<String> {
    let value_type = expression.value_type();
    if value_type.canonical_kind != TypeKindIR::Builtin {
        return None;
    }
    Some(value_type.canonical_name.clone())
}

fn builtin_is(expression: &ExpressionIR, name: &str) -> bool {
    _aggregate_window_builtin_type(expression).as_deref() == Some(name)
}

fn builtin_in(expression: &ExpressionIR, names: &[&str]) -> bool {
    _aggregate_window_builtin_type(expression).is_some_and(|name| names.contains(&name.as_str()))
}

pub fn _aggregate_window_has_type(
    value_type: &std::sync::Arc<crate::ir::model::TypeRefIR>,
    name: &str,
    nullability: crate::ir::model::NullabilityIR,
) -> bool {
    value_type.canonical_kind == TypeKindIR::Builtin
        && value_type.canonical_name == name
        && value_type.nullability == nullability
}

fn resolved_field(expression: &ExpressionIR) -> bool {
    matches!(expression, ExpressionIR::FieldRefIR(reference) if reference.field.is_some())
}

fn callable_symbol(expression: &CallIR) -> bool {
    expression.callee_symbol.as_deref()
        == Some(&SymbolId {
            namespace: SymbolNamespace::Callable,
            name: expression.callee.clone(),
        })
}

/// Whether the type of an aggregate says what its SQL gives: only `or_zero` makes a `sum` that can
/// find no value to add one that is never None.
#[must_use]
pub fn zero_contract(
    function: &str,
    or_zero: bool,
    arguments: &[ExpressionIR],
    value_type: &TypeRefIR,
) -> bool {
    let never_none = |value_type: &TypeRefIR| value_type.nullability == NullabilityIR::NonNull;
    if function != "sum" {
        return !or_zero;
    }
    if never_none(value_type) {
        or_zero || arguments.iter().all(|value| never_none(value.value_type()))
    } else {
        !or_zero
    }
}

pub fn aggregate_call_contract(
    function: &str,
    arguments: &[crate::ir::model::ExpressionIR],
    value_type: &std::sync::Arc<crate::ir::model::TypeRefIR>,
    order_by: &[std::sync::Arc<crate::ir::model::OrderItemIR>],
    allow_grouped_value: bool,
) -> bool {
    use NullabilityIR::{NonNull, Nullable};
    let has = |name: &str, nullability| _aggregate_window_has_type(value_type, name, nullability);
    // A `sum` that an average reads is None over no rows (`zero_contract`).
    let total = |name| has(name, Nullable) || function == "sum" && has(name, NonNull);
    if function == "string_agg" {
        return arguments.len() == 2
            && !order_by.is_empty()
            && arguments
                .iter()
                .all(|argument| builtin_is(argument, "Text"))
            && arguments
                .iter()
                .chain(order_by.iter().map(|item| &item.expression))
                .all(|argument| !_aggregate_call_contains_nested_stage(argument))
            && has("Text", Nullable);
    }
    if ORDERED_VALUE_FUNCTIONS.contains(&function) {
        let name = if arguments.len() == 1 {
            _aggregate_window_builtin_type(&arguments[0])
        } else {
            None
        };
        return name
            .as_deref()
            .is_some_and(|name| ORDERED_VALUE_TYPES.contains(&name))
            && !order_by.is_empty()
            && arguments
                .iter()
                .chain(order_by.iter().map(|item| &item.expression))
                .all(resolved_field)
            && value_type.canonical_kind == TypeKindIR::Builtin
            && Some(&value_type.canonical_name) == name.as_ref()
            && (value_type.nullability == Nullable
                || arguments[0].value_type().nullability == NonNull
                    && value_type.nullability == NonNull);
    }
    if !order_by.is_empty() {
        return false;
    }
    if let [argument @ ExpressionIR::ConditionalIR(_)] = arguments
        && matches!(function, "count" | "count_distinct" | "sum" | "avg")
    {
        let kind = argument.value_type();
        let result = match (function, kind.canonical_name.as_str()) {
            ("count" | "count_distinct", _) => has("Int", NonNull),
            (_, "Decimal") => total("Decimal"),
            (_, "Duration") => total("Duration"),
            ("sum", "Int") => total("Int"),
            (_, "Int" | "Float") => total("Float"),
            _ => false,
        };
        return result
            && kind.canonical_kind == TypeKindIR::Builtin
            && !_aggregate_call_contains_nested_stage(argument)
            && branch_values(argument).into_iter().all(|value| {
                let signed =
                    matches!(value, ExpressionIR::UnaryIR(_)) && _field_refs(&[value]).is_empty();
                matches!(value, ExpressionIR::LiteralIR(_))
                    || match function {
                        "count" => _aggregate_window_count_argument_shape(value, false).0,
                        "count_distinct" => {
                            signed || _aggregate_window_is_count_distinct_argument(value)
                        }
                        _ => _aggregate_window_numeric_argument_shape(value, false).0,
                    }
            })
            && _field_refs(&[argument])
                .iter()
                .all(|field| field.field.is_some())
            && reads_a_row(argument);
    }
    match function {
        "count" => {
            return has("Int", NonNull)
                && (arguments.is_empty()
                    || arguments.len() == 1
                        && _aggregate_window_is_count_argument(
                            &arguments[0],
                            allow_grouped_value,
                        ));
        }
        "count_distinct" => {
            return arguments.len() == 1
                && has("Int", NonNull)
                && _aggregate_window_is_count_distinct_argument(&arguments[0]);
        }
        "count_distinct_tuple" => {
            return arguments.len() > 1
                && has("Int", NonNull)
                && arguments.iter().all(|argument| {
                    matches!(argument, ExpressionIR::FieldRefIR(_))
                        && _aggregate_window_is_count_distinct_argument(argument)
                });
        }
        "grouping" => return arguments.len() == 1 && has("Bool", NonNull),
        "grouping_id" => return (1..=31).contains(&arguments.len()) && has("Int", NonNull),
        // A GROUP BY key that MySQL SQL shows by ANY_VALUE; only that emitter makes it.
        "any_value" => {
            return arguments.len() == 1 && value_type == arguments[0].value_type();
        }
        _ => {}
    }
    if (function == "sum" || function == "avg") && arguments.len() == 1 {
        let argument = &arguments[0];
        let argument_type = _aggregate_window_builtin_type(argument);
        let (valid, has_input) =
            _aggregate_window_numeric_argument_shape(argument, allow_grouped_value);
        let result = match argument_type.as_deref() {
            Some("Decimal") => "Decimal",
            Some("Int") if function == "sum" => "Int",
            Some("Duration") => "Duration",
            _ => "Float",
        };
        return matches!(
            argument_type.as_deref(),
            Some("Int" | "Float" | "Decimal" | "Duration")
        ) && valid
            && has_input
            && total(result);
    }
    if (function == "min" || function == "max") && arguments.len() == 1 {
        let argument = &arguments[0];
        let argument_type = _aggregate_window_builtin_type(argument);
        return _aggregate_window_is_extrema_argument(argument, allow_grouped_value)
            && argument_type.as_deref().is_some_and(|name| {
                [
                    "Int",
                    "Float",
                    "Decimal",
                    "Date",
                    "Timestamp",
                    "Duration",
                    "Instant",
                ]
                .contains(&name)
            })
            && has(argument_type.as_deref().unwrap_or_default(), Nullable);
    }
    if ["stddev", "variance", "pvariance", "pstdev"].contains(&function) && arguments.len() == 1 {
        return statistic_argument(&arguments[0])
            && builtin_in(&arguments[0], &["Int", "Float"])
            && has("Float", Nullable);
    }
    if let Some(&(_, arity)) = FILTERED_AGGREGATE_ARITIES
        .iter()
        .find(|(name, _)| *name == function)
    {
        return arguments.len() as i64 == arity
            && builtin_is(&arguments[arguments.len() - 1], "Bool")
            && arguments
                .iter()
                .all(|argument| !_aggregate_call_contains_nested_stage(argument))
            && (arguments.len() == 1
                || resolved_field(&arguments[0]) && builtin_is(&arguments[0], "Int"))
            && has("Int", NonNull);
    }
    if GROUP_TEST_AGGREGATE_FUNCTIONS.contains(&function) {
        return arguments.len() == 1
            && builtin_is(&arguments[0], "Bool")
            && !_aggregate_call_contains_nested_stage(&arguments[0])
            && has("Bool", NonNull);
    }
    let written = match function {
        "median" => 1,
        "quantile" => 2,
        _ => return false,
    };
    if let Some((arguments, ranks)) = arguments.split_at_checked(written) {
        // The fraction has the type that its position is computed in.
        let result = match _aggregate_window_builtin_type(&arguments[0]).as_deref() {
            Some("Decimal") => "Decimal",
            _ => "Float",
        };
        // The rank of the value in its group and the count of the values, which only the MySQL
        // emitter adds.
        let ranked = |ranks: &[ExpressionIR]| {
            ranks.len() == 2
                && (ranks.iter()).all(|rank| resolved_field(rank) && builtin_is(rank, "Int"))
        };
        return (ranks.is_empty() || ranked(ranks))
            && statistic_argument(&arguments[0])
            && builtin_in(&arguments[0], &["Int", "Float", "Decimal"])
            && arguments[1..].iter().all(|fraction| {
                matches!(fraction, ExpressionIR::LiteralIR(literal)
                    if literal_is(&literal.value, result)
                        && literal.value.binary64().is_some_and(|value| (0.0..=1.0).contains(&value)))
            })
            && has(result, Nullable);
    }
    false
}

/// Whether `expression` reads a field, or an `any(...)`.
fn reads_a_row(expression: &ExpressionIR) -> bool {
    let mut pending = vec![expression];
    while let Some(value) = pending.pop() {
        if matches!(
            value,
            ExpressionIR::FieldRefIR(_) | ExpressionIR::ExistsIR(_)
        ) {
            return true;
        }
        pending.extend(value.nested_expressions());
    }
    false
}

/// The values that an aggregated expression can be: each branch of a conditional, of one in a
/// branch too, but for None; the expression itself where it is no conditional.
fn branch_values(expression: &ExpressionIR) -> Vec<&ExpressionIR> {
    let mut values = Vec::new();
    let mut pending = vec![expression];
    while let Some(value) = pending.pop() {
        if let ExpressionIR::ConditionalIR(node) = value {
            pending.extend([&node.when_false, &node.when_true]);
        } else if !value.is_null_literal() {
            values.push(value);
        }
    }
    values
}

/// The argument of a statistic: a field, or `Float(...)` of what `sum` takes.
fn statistic_argument(argument: &ExpressionIR) -> bool {
    resolved_field(argument)
        || matches!(argument, ExpressionIR::CastIR(_))
            && builtin_is(argument, "Float")
            && _aggregate_window_numeric_argument_shape(argument, false) == (true, true)
}

/// The decimal places of a fraction of a `quantile`, 1 for a `median`, which writes none: those of
/// the literal, which holds no zero at its end.
pub fn quantile_places(arguments: &[ExpressionIR]) -> Option<i64> {
    match arguments.get(1) {
        Some(ExpressionIR::LiteralIR(fraction)) => match &fraction.value {
            StaticValue::Decimal(number) => Some((-number.as_tuple().2).max(0)),
            _ => None,
        },
        _ => Some(1),
    }
}

pub const ORDERED_VALUE_FUNCTIONS: &[&str] = &["first", "last"];

pub const ORDERED_VALUE_TYPES: &[&str] = &[
    "Bool",
    "Int",
    "Float",
    "Decimal",
    "Text",
    "Date",
    "Timestamp",
    "Duration",
    "Instant",
    "UUID",
];

pub const FILTERED_AGGREGATE_ARITIES: &[(&str, i64)] =
    &[("filtered_count", 1), ("filtered_sum", 2)];

pub const GROUP_TEST_AGGREGATE_FUNCTIONS: &[&str] = &["group_any", "group_all"];

pub fn aggregate_composition_leaves(
    expression: &crate::ir::model::ExpressionIR,
    group_keys: &[crate::ir::model::ExpressionIR],
) -> Option<Vec<crate::ir::model::ExpressionIR>> {
    if matches!(
        expression,
        ExpressionIR::AggregateCallIR(_) | ExpressionIR::FieldRefIR(_) | ExpressionIR::LiteralIR(_)
    ) || group_keys.contains(expression)
    {
        return Some(vec![expression.clone()]);
    }
    let children: Vec<&ExpressionIR> = match expression {
        ExpressionIR::CallIR(call) => call.arguments.iter().collect(),
        ExpressionIR::BinaryIR(binary) => vec![&binary.left, &binary.right],
        ExpressionIR::UnaryIR(unary) => vec![&unary.operand],
        ExpressionIR::CastIR(cast) => vec![&cast.value],
        ExpressionIR::ConditionalIR(choice) => {
            vec![&choice.when_true, &choice.condition, &choice.when_false]
        }
        ExpressionIR::ComparisonIR(test) => vec![&test.left, &test.right],
        ExpressionIR::BetweenIR(test) => vec![&test.value, &test.lower, &test.upper],
        ExpressionIR::IsNullIR(test) => vec![&test.value],
        ExpressionIR::MembershipIR(test) => {
            std::iter::once(&test.value).chain(&test.options).collect()
        }
        _ => return None,
    };
    let mut leaves = Vec::new();
    for child in children {
        leaves.extend(aggregate_composition_leaves(child, group_keys)?);
    }
    Some(leaves)
}

impl ExpressionIR {
    /// The `span` every expression carries.
    pub fn span(&self) -> &std::sync::Arc<SourceSpan> {
        match self {
            Self::AggregateCallIR(node) => &node.span,
            Self::LiteralIR(node) => &node.span,
            Self::FieldRefIR(node) => &node.span,
            Self::AnyFieldIR(node) => &node.span,
            Self::ExistsIR(node) => &node.span,
            Self::CallIR(node) => &node.span,
            Self::UnaryIR(node) => &node.span,
            Self::ConditionalIR(node) => &node.span,
            Self::MembershipIR(node) => &node.span,
            Self::CastIR(node) => &node.span,
            Self::BinaryIR(node) => &node.span,
            Self::ComparisonIR(node) => &node.span,
            Self::BetweenIR(node) => &node.span,
            Self::IsNullIR(node) => &node.span,
            Self::WindowCallIR(node) => &node.span,
            Self::AggregateWindowCallIR(node) => &node.span,
            Self::ExpressionIRBase(node) => &node.span,
        }
    }

    /// The `value_type` every expression carries.
    pub fn value_type(&self) -> &std::sync::Arc<TypeRefIR> {
        match self {
            Self::AggregateCallIR(node) => &node.value_type,
            Self::LiteralIR(node) => &node.value_type,
            Self::FieldRefIR(node) => &node.value_type,
            Self::AnyFieldIR(node) => &node.value_type,
            Self::ExistsIR(node) => &node.value_type,
            Self::CallIR(node) => &node.value_type,
            Self::UnaryIR(node) => &node.value_type,
            Self::ConditionalIR(node) => &node.value_type,
            Self::MembershipIR(node) => &node.value_type,
            Self::CastIR(node) => &node.value_type,
            Self::BinaryIR(node) => &node.value_type,
            Self::ComparisonIR(node) => &node.value_type,
            Self::BetweenIR(node) => &node.value_type,
            Self::IsNullIR(node) => &node.value_type,
            Self::WindowCallIR(node) => &node.value_type,
            Self::AggregateWindowCallIR(node) => &node.value_type,
            Self::ExpressionIRBase(node) => &node.value_type,
        }
    }

    /// Python `type(self).__name__`.
    pub fn class_name(&self) -> &'static str {
        match self {
            Self::AggregateCallIR(_) => "AggregateCallIR",
            Self::LiteralIR(_) => "LiteralIR",
            Self::FieldRefIR(_) => "FieldRefIR",
            Self::AnyFieldIR(_) => "AnyFieldIR",
            Self::ExistsIR(_) => "ExistsIR",
            Self::CallIR(_) => "CallIR",
            Self::UnaryIR(_) => "UnaryIR",
            Self::ConditionalIR(_) => "ConditionalIR",
            Self::MembershipIR(_) => "MembershipIR",
            Self::CastIR(_) => "CastIR",
            Self::BinaryIR(_) => "BinaryIR",
            Self::ComparisonIR(_) => "ComparisonIR",
            Self::BetweenIR(_) => "BetweenIR",
            Self::IsNullIR(_) => "IsNullIR",
            Self::WindowCallIR(_) => "WindowCallIR",
            Self::AggregateWindowCallIR(_) => "AggregateWindowCallIR",
            Self::ExpressionIRBase(_) => "ExpressionIR",
        }
    }

    /// Whether this is the literal `None`.
    pub fn is_null_literal(&self) -> bool {
        matches!(self, Self::LiteralIR(literal) if matches!(literal.value, StaticValue::None))
    }

    /// The expression-valued dataclass fields, in declaration order, as the generic
    /// `fields(item)` walks of `ir.model` see them: a direct `ExpressionIR` field or the
    /// `ExpressionIR` members of a tuple field (`order_by` and `spec` hold no expression
    /// directly).
    pub fn expression_fields(&self) -> Vec<&ExpressionIR> {
        match self {
            Self::AggregateCallIR(node) => node.arguments.iter().collect(),
            Self::ExistsIR(node) => {
                let mut out = vec![&node.predicate];
                out.extend(node.captures.iter());
                out
            }
            Self::CallIR(node) => node.arguments.iter().collect(),
            Self::UnaryIR(node) => vec![&node.operand],
            Self::ConditionalIR(node) => vec![&node.when_true, &node.condition, &node.when_false],
            Self::MembershipIR(node) => {
                let mut out = vec![&node.value];
                out.extend(node.options.iter());
                out
            }
            Self::CastIR(node) => vec![&node.value],
            Self::BinaryIR(node) => vec![&node.left, &node.right],
            Self::ComparisonIR(node) => vec![&node.left, &node.right],
            Self::BetweenIR(node) => vec![&node.value, &node.lower, &node.upper],
            Self::IsNullIR(node) => vec![&node.value],
            Self::WindowCallIR(node) => node.arguments.iter().collect(),
            Self::AggregateWindowCallIR(node) => node.arguments.iter().collect(),
            Self::LiteralIR(_)
            | Self::FieldRefIR(_)
            | Self::AnyFieldIR(_)
            | Self::ExpressionIRBase(_) => Vec::new(),
        }
    }

    /// `dataclasses.replace(self, **changes)` with each field `expression_fields` lists
    /// mapped through `f`, in that order; a node without such fields is returned as is.
    pub fn map_expression_fields(&self, mut f: impl FnMut(&ExpressionIR) -> ExpressionIR) -> Self {
        use std::sync::Arc;
        let mut all = |values: &[ExpressionIR]| values.iter().map(&mut f).collect::<Vec<_>>();
        match self {
            Self::AggregateCallIR(node) => Self::AggregateCallIR(Arc::new(AggregateCallIR {
                arguments: all(&node.arguments),
                ..(**node).clone()
            })),
            Self::ExistsIR(node) => {
                let mut values = all(std::slice::from_ref(&node.predicate));
                let captures = all(&node.captures);
                Self::ExistsIR(Arc::new(ExistsIR {
                    predicate: values.remove(0),
                    captures,
                    ..(**node).clone()
                }))
            }
            Self::CallIR(node) => Self::CallIR(Arc::new(CallIR {
                arguments: all(&node.arguments),
                ..(**node).clone()
            })),
            Self::UnaryIR(node) => Self::UnaryIR(Arc::new(UnaryIR {
                operand: f(&node.operand),
                ..(**node).clone()
            })),
            Self::ConditionalIR(node) => {
                let (when_true, condition) = (f(&node.when_true), f(&node.condition));
                Self::ConditionalIR(Arc::new(ConditionalIR {
                    when_true,
                    condition,
                    when_false: f(&node.when_false),
                    ..(**node).clone()
                }))
            }
            Self::MembershipIR(node) => {
                let value = f(&node.value);
                Self::MembershipIR(Arc::new(MembershipIR {
                    value,
                    options: node.options.iter().map(&mut f).collect(),
                    ..(**node).clone()
                }))
            }
            Self::CastIR(node) => Self::CastIR(Arc::new(CastIR {
                value: f(&node.value),
                ..(**node).clone()
            })),
            Self::BinaryIR(node) => {
                let left = f(&node.left);
                Self::BinaryIR(Arc::new(BinaryIR {
                    left,
                    right: f(&node.right),
                    ..(**node).clone()
                }))
            }
            Self::ComparisonIR(node) => {
                let left = f(&node.left);
                Self::ComparisonIR(Arc::new(ComparisonIR {
                    left,
                    right: f(&node.right),
                    ..(**node).clone()
                }))
            }
            Self::BetweenIR(node) => {
                let (value, lower) = (f(&node.value), f(&node.lower));
                Self::BetweenIR(Arc::new(BetweenIR {
                    value,
                    lower,
                    upper: f(&node.upper),
                    ..(**node).clone()
                }))
            }
            Self::IsNullIR(node) => Self::IsNullIR(Arc::new(IsNullIR {
                value: f(&node.value),
                ..(**node).clone()
            })),
            Self::WindowCallIR(node) => Self::WindowCallIR(Arc::new(WindowCallIR {
                arguments: all(&node.arguments),
                ..(**node).clone()
            })),
            Self::AggregateWindowCallIR(node) => {
                Self::AggregateWindowCallIR(Arc::new(AggregateWindowCallIR {
                    arguments: all(&node.arguments),
                    ..(**node).clone()
                }))
            }
            Self::LiteralIR(_)
            | Self::FieldRefIR(_)
            | Self::AnyFieldIR(_)
            | Self::ExpressionIRBase(_) => self.clone(),
        }
    }
}

pub fn _aggregate_window_contains_window(expression: &crate::ir::model::ExpressionIR) -> bool {
    let mut pending = vec![expression];
    while let Some(item) = pending.pop() {
        if matches!(
            item,
            ExpressionIR::WindowCallIR(_) | ExpressionIR::AggregateWindowCallIR(_)
        ) {
            return true;
        }
        pending.extend(item.expression_fields());
    }
    false
}

pub fn _aggregate_call_contains_nested_stage(expression: &crate::ir::model::ExpressionIR) -> bool {
    let mut pending = vec![expression];
    while let Some(item) = pending.pop() {
        if matches!(
            item,
            ExpressionIR::AggregateCallIR(_)
                | ExpressionIR::WindowCallIR(_)
                | ExpressionIR::AggregateWindowCallIR(_)
        ) {
            return true;
        }
        pending.extend(item.expression_fields());
    }
    false
}

pub fn _aggregate_window_is_grouped_value(expression: &crate::ir::model::ExpressionIR) -> bool {
    let ExpressionIR::AggregateCallIR(call) = expression else {
        return false;
    };
    aggregate_call_contract(
        &call.function,
        &call.arguments,
        &call.value_type,
        &call.order_by,
        false,
    )
}

/// Whether a number literal holds a value of the type `name`.
#[must_use]
pub fn literal_is(value: &StaticValue, name: &str) -> bool {
    matches!(
        (value, name),
        (StaticValue::Int(_), "Int")
            | (StaticValue::Float(_), "Float")
            | (StaticValue::Decimal(_), "Decimal")
    )
}

pub fn _aggregate_window_numeric_argument_shape(
    expression: &crate::ir::model::ExpressionIR,
    allow_grouped_value: bool,
) -> (bool, bool) {
    let expression_type = _aggregate_window_builtin_type(expression);
    let Some(expression_type) = expression_type.filter(|name| {
        ["Int", "Float", "Decimal"].contains(&name.as_str())
            || pietto_semantic::semantic::times::TIME_TYPES.contains(&name.as_str())
    }) else {
        return (false, false);
    };
    if let ExpressionIR::FieldRefIR(reference) = expression {
        let valid = reference.field.is_some();
        return (valid, valid);
    }
    if allow_grouped_value && _aggregate_window_is_grouped_value(expression) {
        return (true, true);
    }
    match expression {
        ExpressionIR::LiteralIR(literal) => (literal_is(&literal.value, &expression_type), false),
        // `Float(...)` of what an aggregate takes.
        ExpressionIR::CastIR(cast) if expression_type == "Float" => {
            _aggregate_window_numeric_argument_shape(&cast.value, allow_grouped_value)
        }
        ExpressionIR::UnaryIR(unary) => {
            let (valid, has_input) =
                _aggregate_window_numeric_argument_shape(&unary.operand, allow_grouped_value);
            (
                (unary.operator == "+" || unary.operator == "-")
                    && valid
                    && _aggregate_window_builtin_type(&unary.operand).as_deref()
                        == Some(expression_type.as_str()),
                has_input,
            )
        }
        ExpressionIR::BinaryIR(binary) => {
            if !["+", "-", "*"].contains(&binary.operator.as_str()) {
                return (false, false);
            }
            let (left_valid, left_input) =
                _aggregate_window_numeric_argument_shape(&binary.left, allow_grouped_value);
            let (right_valid, right_input) =
                _aggregate_window_numeric_argument_shape(&binary.right, allow_grouped_value);
            let left_type = _aggregate_window_builtin_type(&binary.left);
            let right_type = _aggregate_window_builtin_type(&binary.right);
            if !left_valid || !right_valid {
                return (false, false);
            }
            let (left_type, right_type) = (left_type.as_deref(), right_type.as_deref());
            let valid = match expression_type.as_str() {
                "Decimal" => {
                    let allowed = |name: Option<&str>| matches!(name, Some("Decimal" | "Int"));
                    allowed(left_type)
                        && allowed(right_type)
                        && (left_type == Some("Decimal") || right_type == Some("Decimal"))
                }
                "Int" => left_type == Some("Int") && right_type == Some("Int"),
                time if pietto_semantic::semantic::times::TIME_TYPES.contains(&time) => {
                    left_type.zip(right_type).is_some_and(|(left, right)| {
                        pietto_semantic::semantic::times::arithmetic(&binary.operator, left, right)
                            == Some(time)
                    })
                }
                _ => [left_type, right_type]
                    .iter()
                    .all(|name| matches!(name, Some("Int" | "Float"))),
            };
            (valid, left_input || right_input)
        }
        _ => (false, false),
    }
}

pub fn _aggregate_window_is_count_argument(
    expression: &crate::ir::model::ExpressionIR,
    allow_grouped_value: bool,
) -> bool {
    let (valid, has_input) =
        _aggregate_window_count_argument_shape(expression, allow_grouped_value);
    valid && has_input
}

pub fn _aggregate_window_count_argument_shape(
    expression: &crate::ir::model::ExpressionIR,
    allow_grouped_value: bool,
) -> (bool, bool) {
    let name = _aggregate_window_builtin_type(expression);
    if name.is_none() || name.as_deref() == Some("Any") {
        return (false, false);
    }
    if let ExpressionIR::FieldRefIR(reference) = expression {
        let valid =
            reference.field.is_some() && reference.value_type.canonical_kind == TypeKindIR::Builtin;
        return (valid, valid);
    }
    if allow_grouped_value && _aggregate_window_is_grouped_value(expression) {
        return (true, true);
    }
    match expression {
        ExpressionIR::LiteralIR(_) => (true, false),
        ExpressionIR::CastIR(cast) if name.as_deref() == Some("Float") => {
            _aggregate_window_count_argument_shape(&cast.value, allow_grouped_value)
        }
        ExpressionIR::UnaryIR(unary) => {
            let (valid, has_input) =
                _aggregate_window_count_argument_shape(&unary.operand, allow_grouped_value);
            (
                ["+", "-", "not"].contains(&unary.operator.as_str()) && valid,
                has_input,
            )
        }
        ExpressionIR::BinaryIR(binary) => {
            let (left_valid, left_input) =
                _aggregate_window_count_argument_shape(&binary.left, allow_grouped_value);
            let (right_valid, right_input) =
                _aggregate_window_count_argument_shape(&binary.right, allow_grouped_value);
            (
                ["+", "-", "*", "%", "and", "or"].contains(&binary.operator.as_str())
                    && left_valid
                    && right_valid,
                left_input || right_input,
            )
        }
        ExpressionIR::CallIR(call) => {
            let valid = ["lower", "trim", "len"].contains(&call.callee.as_str())
                && callable_symbol(call)
                && call.arguments.len() == 1;
            let (argument_valid, has_input) = if valid {
                _aggregate_window_count_argument_shape(&call.arguments[0], allow_grouped_value)
            } else {
                (false, false)
            };
            (valid && argument_valid, has_input)
        }
        _ => (false, false),
    }
}

pub fn _aggregate_window_is_count_distinct_argument(
    expression: &crate::ir::model::ExpressionIR,
) -> bool {
    if let ExpressionIR::FieldRefIR(reference) = expression {
        return reference.field.is_some()
            && builtin_in(
                expression,
                &[
                    "Bool",
                    "Int",
                    "Float",
                    "Decimal",
                    "Text",
                    "Date",
                    "Timestamp",
                    "Duration",
                    "Instant",
                    "UUID",
                ],
            );
    }
    _aggregate_window_is_count_distinct_text_transform(expression)
}

pub fn _aggregate_window_is_count_distinct_text_transform(
    expression: &crate::ir::model::ExpressionIR,
) -> bool {
    match expression {
        ExpressionIR::FieldRefIR(reference) => {
            reference.field.is_some() && builtin_is(expression, "Text")
        }
        ExpressionIR::CallIR(call) => {
            (call.callee == "lower" || call.callee == "trim")
                && callable_symbol(call)
                && call.arguments.len() == 1
                && builtin_is(expression, "Text")
                && _aggregate_window_is_count_distinct_text_transform(&call.arguments[0])
        }
        _ => false,
    }
}

pub fn _aggregate_window_is_extrema_argument(
    expression: &crate::ir::model::ExpressionIR,
    allow_grouped_value: bool,
) -> bool {
    if let ExpressionIR::FieldRefIR(reference) = expression {
        return reference.field.is_some();
    }
    if allow_grouped_value {
        return _aggregate_window_is_grouped_value(expression);
    }
    !_aggregate_call_contains_nested_stage(expression)
        && _field_refs(&[expression])
            .iter()
            .all(|reference| reference.field.is_some())
}

/// py: `ir/model.py:1558`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OrderItemIR {
    pub expression: crate::ir::model::ExpressionIR,
    pub direction: crate::ir::model::OrderDirectionIR,
    /// Whether `None` sorts first; it sorts last otherwise.
    pub nulls_first: bool,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:1567`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LimitIR {
    pub value: i64,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
}

/// py: `ir/model.py:1574`
pub const _EXISTENCE_JOIN_KINDS: &[JoinKindIR] = &[JoinKindIR::Semi, JoinKindIR::Anti];

// py: `ir/model.py:1576` `_FIELDLESS_TYPES` only prunes Python's generic walks; the typed
// walks below never enter a span, symbol or type reference.

/// py: `ir/model.py:1579`
pub fn _field_refs(
    values: &[&crate::ir::model::ExpressionIR],
) -> Vec<std::sync::Arc<crate::ir::model::FieldRefIR>> {
    let mut found = Vec::new();
    let mut pending: Vec<&ExpressionIR> = values.to_vec();
    while let Some(value) = pending.pop() {
        if let ExpressionIR::FieldRefIR(reference) = value {
            found.push(reference.clone());
        } else {
            pending.extend(value.nested_expressions());
        }
    }
    found
}

pub fn _input_of(reference: &std::sync::Arc<crate::ir::model::FieldRefIR>) -> Option<i64> {
    reference.field.as_ref().and_then(|field| field.input)
}

fn ir_value_error(message: &str) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// Every field reference inside `values` and their nested expressions.
fn field_refs_of(values: &[ExpressionIR]) -> Vec<std::sync::Arc<FieldRefIR>> {
    _field_refs(&values.iter().collect::<Vec<_>>())
}

/// py: `ir/model.py:1603`
pub fn _output_aliases(
    relation: &crate::ir::model::RelationIR,
) -> indexmap::IndexMap<String, std::sync::Arc<crate::ir::model::TypeRefIR>> {
    let mut counts: indexmap::IndexMap<&str, usize> = indexmap::IndexMap::new();
    let mut values: indexmap::IndexMap<&str, &std::sync::Arc<TypeRefIR>> =
        indexmap::IndexMap::new();
    for projection in &relation.projections {
        let Some(name) = projection.name.as_deref() else {
            continue;
        };
        *counts.entry(name).or_insert(0) += 1;
        values.insert(name, projection.expression.value_type());
    }
    counts
        .iter()
        .filter(|(_, count)| **count == 1)
        .map(|(name, _)| ((*name).to_owned(), values[name].clone()))
        .collect()
}

/// py: `ir/model.py:1614`: keep scalar ANY binders distinct from outer and sibling input
/// identities. Python's stack walk (last field first) decides which error comes first.
pub fn _check_any_scopes(relation: &crate::ir::model::RelationIR) -> Result<(), pyvalue::PyError> {
    let outer: std::collections::BTreeSet<&str> = if relation.inputs.is_empty() {
        std::collections::BTreeSet::from([relation.source.name.as_str()])
    } else {
        relation
            .inputs
            .iter()
            .map(|item| item.binding.as_str())
            .collect()
    };
    type Scopes = std::collections::BTreeMap<String, std::sync::Arc<SymbolId>>;
    let mut pending: Vec<(ExpressionIR, std::sync::Arc<Scopes>)> = Vec::new();
    let empty = std::sync::Arc::new(Scopes::new());
    for (_, values) in relation.field_expressions() {
        pending.extend(values.into_iter().map(|value| (value, empty.clone())));
    }
    while let Some((value, scopes)) = pending.pop() {
        match &value {
            ExpressionIR::AnyFieldIR(field) => {
                if scopes.get(&field.binding) != Some(&field.relation) {
                    return Err(ir_value_error(
                        "ANY field must belong to a visible local binder",
                    ));
                }
            }
            ExpressionIR::ExistsIR(exists) => {
                if outer.contains(exists.binding.as_str()) || scopes.contains_key(&exists.binding) {
                    return Err(ir_value_error("ANY binder must not shadow a visible input"));
                }
                pending.extend(
                    exists
                        .captures
                        .iter()
                        .map(|capture| (capture.clone(), scopes.clone())),
                );
                let mut inner = (*scopes).clone();
                inner.insert(exists.binding.clone(), exists.target.clone());
                pending.push((exists.predicate.clone(), std::sync::Arc::new(inner)));
            }
            _ => pending.extend(
                value
                    .nested_expressions()
                    .into_iter()
                    .map(|item| (item.clone(), scopes.clone())),
            ),
        }
    }
    Ok(())
}

/// py: `ir/model.py:1636`: the first JOIN invariant the relation violates.
pub fn _check_join_invariants(
    relation: &crate::ir::model::RelationIR,
) -> Result<(), pyvalue::PyError> {
    let (inputs, joins) = (&relation.inputs, &relation.joins);
    let parts = relation.field_expressions();
    let part = |names: &[&str]| -> Vec<ExpressionIR> {
        parts
            .iter()
            .filter(|(name, _)| names.contains(name))
            .flat_map(|(_, values)| values.iter().cloned())
            .collect()
    };
    let tail = part(&[
        "projections",
        "filter",
        "group_keys",
        "result_predicate",
        "named_windows",
    ]);
    let qualify_order = part(&["qualify", "order_by"]);
    let existence = |kind: JoinKindIR| _EXISTENCE_JOIN_KINDS.contains(&kind);
    // 1. Inputs and joins come together; join-free fields name no input.
    let mismatched = if !inputs.is_empty() || !joins.is_empty() {
        joins.is_empty() || inputs.len() != joins.len() + 1
    } else {
        field_refs_of(&tail)
            .iter()
            .chain(field_refs_of(&qualify_order).iter())
            .any(|item| _input_of(item).is_some())
    };
    if mismatched {
        return Err(ir_value_error(
            "relation inputs must be one more than its joins; join-free fields name no input",
        ));
    }
    let aliases = _output_aliases(relation);
    let is_output_alias = |reference: &FieldRefIR| {
        reference.field.is_none()
            && reference.qualifier.is_empty()
            && aliases.get(&reference.name) == Some(&reference.value_type)
    };
    if joins.is_empty() {
        for reference in field_refs_of(&qualify_order) {
            if reference.field.is_none() && !is_output_alias(&reference) {
                return Err(ir_value_error(
                    "relation output aliases must retain exact projection identity",
                ));
            }
        }
        return Ok(());
    }
    // 2. The relation's source as FROM, then one target per JOIN, with unique bindings.
    let bindings: std::collections::BTreeSet<&str> =
        inputs.iter().map(|item| item.binding.as_str()).collect();
    if inputs
        .iter()
        .enumerate()
        .any(|(ordinal, item)| item.ordinal != ordinal as i64)
        || inputs[0].role != RelationInputRoleIR::From
        || inputs[0].target != relation.source.target
        || inputs[0].binding != relation.source.name
        || inputs[0].span != relation.source.span
        || inputs[1..]
            .iter()
            .any(|item| item.role != RelationInputRoleIR::Target)
        || bindings.len() != inputs.len()
    {
        return Err(ir_value_error(
            "relation inputs must be its source as FROM then JOIN targets in ordinal order, uniquely bound",
        ));
    }
    // 3. Each JOIN reads an earlier input that is visible before it.
    let mut hidden: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
    for (index, join) in joins.iter().enumerate() {
        let ordinal = index as i64 + 1;
        if join.ordinal != ordinal
            || join.target_input != ordinal
            || !(0 <= join.source_input && join.source_input < ordinal)
            || hidden.contains(&join.source_input)
        {
            return Err(ir_value_error(
                "relation joins must be in ordinal order and read an earlier visible input",
            ));
        }
        if existence(join.kind) {
            hidden.insert(ordinal);
        }
    }
    // 4. CROSS has nothing to match on; every other JOIN has something.
    for join in joins {
        let matches = !join.hops.is_empty() || join.condition.is_some();
        let invalid = if join.kind == JoinKindIR::Cross {
            matches || !join.null_extends.is_empty()
        } else {
            !matches
        };
        if invalid {
            return Err(ir_value_error(
                "CROSS joins must have no hops, condition or null extension; others need a hop or condition",
            ));
        }
    }
    // 5. At most one hop, from the source to the target, by equalities that all run that way.
    for join in joins {
        if join.hops.len() > 1
            || join.hops.iter().any(|hop| {
                hop.left_input != join.source_input
                    || hop.right_input != join.target_input
                    || hop.equalities.is_empty()
                    || !hop.equalities.iter().all(|equality| {
                        _input_of(&equality.left) == Some(hop.left_input)
                            && _input_of(&equality.right) == Some(hop.right_input)
                    })
            })
        {
            return Err(ir_value_error(
                "relation joins must have at most one hop, from source input to target input by equalities that all run that way",
            ));
        }
    }
    // 6. Null extension per kind; SEMI and ANTI targets are not row inputs.
    let mut rows: Vec<i64> = vec![0];
    for join in joins {
        let expected: Vec<i64> = match join.kind {
            JoinKindIR::Left => vec![join.target_input],
            JoinKindIR::Right => rows.clone(),
            JoinKindIR::Full => rows
                .iter()
                .copied()
                .chain(std::iter::once(join.target_input))
                .collect(),
            _ => Vec::new(),
        };
        if join.null_extends != expected {
            return Err(ir_value_error(
                "relation join null extensions must match the join kind",
            ));
        }
        if !existence(join.kind) {
            rows.push(join.target_input);
        }
    }
    // 7. SEMI and ANTI targets are hidden; every other input is visible.
    let visible: Vec<bool> = inputs.iter().map(|item| item.visible).collect();
    let expected: Vec<bool> = std::iter::once(true)
        .chain(joins.iter().map(|join| !existence(join.kind)))
        .collect();
    if visible != expected {
        return Err(ir_value_error(
            "relation inputs must be visible except SEMI and ANTI join targets",
        ));
    }
    // 8. Every field reference names a readable input, that input's relation as owner and its
    //    binding as qualifier.
    let readable: std::collections::BTreeSet<i64> = inputs
        .iter()
        .enumerate()
        .filter(|(_, item)| item.visible)
        .map(|(ordinal, _)| ordinal as i64)
        .collect();
    let mut regions: Vec<(
        Vec<std::sync::Arc<FieldRefIR>>,
        std::collections::BTreeSet<i64>,
        bool,
    )> = vec![(field_refs_of(&tail), readable.clone(), false)];
    if relation.qualify.is_some() {
        regions.push((field_refs_of(&part(&["qualify"])), readable.clone(), true));
    }
    if !relation.order_by.is_empty() {
        regions.push((field_refs_of(&part(&["order_by"])), readable.clone(), true));
    }
    let mut visible_before: std::collections::BTreeSet<i64> = std::collections::BTreeSet::from([0]);
    for join in joins {
        let mut references = field_refs_of(join.condition.as_slice());
        for hop in &join.hops {
            for equality in &hop.equalities {
                references.extend([equality.left.clone(), equality.right.clone()]);
            }
        }
        let mut allowed = visible_before.clone();
        allowed.insert(join.target_input);
        regions.push((references, allowed, false));
        if !existence(join.kind) {
            visible_before.insert(join.target_input);
        }
    }
    for (references, allowed, allow_output_aliases) in regions {
        for reference in references {
            let ordinal = _input_of(&reference);
            if allow_output_aliases && ordinal.is_none() && is_output_alias(&reference) {
                continue;
            }
            let valid = ordinal.is_some_and(|ordinal| {
                let input = usize::try_from(ordinal)
                    .ok()
                    .and_then(|index| inputs.get(index));
                allowed.contains(&ordinal)
                    && input.is_some_and(|input| {
                        reference
                            .field
                            .as_ref()
                            .and_then(|field| field.owner.as_ref())
                            == Some(&input.target)
                            && reference.qualifier == [input.binding.clone()]
                    })
            });
            if !valid {
                return Err(ir_value_error(
                    "relation field references must name a visible input, be owned by its relation and qualify with its binding",
                ));
            }
        }
    }
    Ok(())
}

/// The operation of a set body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SetKindIR {
    Union,
    Intersect,
    Except,
    /// The fixed point of an anchor and a directed edge relation.
    RecursiveUnion,
}

/// The rows that a relation of a single file takes from a set operation. Its projections name the
/// columns, whose types are those of `row_schema`; its source names no table.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SetIR {
    pub kind: SetKindIR,
    pub distinct: bool,
    pub operands: Vec<SetOperandIR>,
}

impl SetIR {
    /// Whether it compares rows, which only UNION ALL does not.
    #[must_use]
    pub fn compares(&self) -> bool {
        self.distinct || self.kind != SetKindIR::Union
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SetOperandIR {
    pub source: std::sync::Arc<crate::ir::model::RelationSourceIR>,
    /// Its columns by place; None for one that holds only None, which the set types.
    pub columns: Vec<Option<crate::ir::model::RowFieldIR>>,
}

/// The aggregate calls that tell a total from a group: of one key as a Bool, and of several as the
/// digits of an Int.
pub const GROUPING_FLAG_FUNCTIONS: &[&str] = &["grouping", "grouping_id"];

/// Several grouping sets stand in a relation of their own, which selects keys, flags of its keys
/// and aggregates and has no clause that reads its groups.
fn _check_grouping_sets(relation: &RelationIR) -> Result<(), pyvalue::PyError> {
    let (keys, sets) = (&relation.group_keys, &relation.grouping_sets);
    let rising = |set: &Vec<usize>| {
        set.windows(2).all(|pair| pair[0] < pair[1])
            && set.last().is_none_or(|key| *key < keys.len())
    };
    let distinct: std::collections::BTreeSet<_> = sets.iter().collect();
    let bare = relation.distinct.is_none()
        && relation.order_by.is_empty()
        && relation.limit.is_none()
        && relation.result_predicate.is_none()
        && relation.qualify.is_none()
        && relation.named_windows.is_empty()
        && (relation.projections.iter()).all(|item| {
            keys.contains(&item.expression)
                || matches!(
                    item.expression,
                    ExpressionIR::FieldRefIR(_) | ExpressionIR::AggregateCallIR(_)
                )
        });
    if !sets.is_empty()
        && !(bare
            && sets.len() > 1
            && distinct.len() == sets.len()
            && sets.iter().all(rising)
            && (0..keys.len()).all(|key| sets.iter().any(|set| set.contains(&key))))
    {
        return Err(ir_value_error(
            "grouping sets hold keys of their relation, which has no clause that reads its groups",
        ));
    }
    Ok(())
}

/// py: `ir/model.py:1789`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationIR {
    pub symbol: std::sync::Arc<crate::ir::model::SymbolId>,
    pub name: String,
    pub kind: crate::ir::model::RelationKindIR,
    pub source: std::sync::Arc<crate::ir::model::RelationSourceIR>,
    pub filter: Option<std::sync::Arc<crate::ir::model::FilterIR>>,
    /// Deduplicate the projected row before ORDER and LIMIT, at the authored token.
    pub distinct: Option<std::sync::Arc<SourceSpan>>,
    pub projections: Vec<std::sync::Arc<crate::ir::model::ProjectionIR>>,
    pub row_schema: std::sync::Arc<crate::ir::model::RowSchemaIR>,
    pub span: std::sync::Arc<crate::ir::model::SourceSpan>,
    pub order_by: Vec<std::sync::Arc<crate::ir::model::OrderItemIR>>,
    pub limit: Option<std::sync::Arc<crate::ir::model::LimitIR>>,
    pub group_keys: Vec<crate::ir::model::ExpressionIR>,
    /// The sets of a GROUP BY that has more than one, as places among `group_keys`: the relation
    /// has the groups of each, with None for a key outside it. Empty for a plain GROUP BY.
    pub grouping_sets: Vec<Vec<usize>>,
    pub result_predicate: Option<std::sync::Arc<crate::ir::model::ResultPredicateIR>>,
    pub qualify: Option<std::sync::Arc<crate::ir::model::QualifyIR>>,
    pub named_windows: Vec<std::sync::Arc<crate::ir::model::NamedWindowDeclarationIR>>,
    pub inputs: Vec<std::sync::Arc<crate::ir::model::RelationInputIR>>,
    pub joins: Vec<std::sync::Arc<crate::ir::model::JoinIR>>,
    pub set: Option<std::sync::Arc<crate::ir::model::SetIR>>,
}
impl RelationIR {
    /// py: line 1809. The type checks are the Rust types'.
    pub fn __post_init__(&self) -> Result<(), pyvalue::PyError> {
        if self.symbol.namespace != SymbolNamespace::Relation {
            return Err(ir_value_error(
                "window relation owner must use the relation namespace",
            ));
        }
        let owner = WindowRelationOccurrenceIR {
            symbol: self.symbol.clone(),
            span: self.span.clone(),
        };
        if self
            .named_windows
            .iter()
            .enumerate()
            .any(|(ordinal, declaration)| {
                *declaration.occurrence.owner != owner
                    || declaration.occurrence.ordinal != ordinal as i64
            })
        {
            return Err(ir_value_error(
                "relation named windows must retain source order and owner",
            ));
        }
        let names: std::collections::BTreeSet<&str> = self
            .named_windows
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        if names.len() != self.named_windows.len() {
            return Err(ir_value_error("relation named window names must be unique"));
        }
        let mut declarations: std::collections::HashMap<
            &NamedWindowOccurrenceIR,
            &std::sync::Arc<NamedWindowDeclarationIR>,
        > = std::collections::HashMap::new();
        for declaration in &self.named_windows {
            declarations.insert(&declaration.occurrence, declaration);
        }
        for declaration in &self.named_windows {
            let Some(base) = &declaration.base else {
                continue;
            };
            match declarations.get(&*base.target) {
                Some(target)
                    if !std::sync::Arc::ptr_eq(target, declaration)
                        && target.name == base.spelling => {}
                _ => {
                    return Err(ir_value_error(
                        "named window base must target its exact declaration",
                    ));
                }
            }
        }
        for (ordinal, projection) in self.projections.iter().enumerate() {
            let expression = &projection.expression;
            let named_use = match expression {
                ExpressionIR::WindowCallIR(call) => &call.named_use,
                ExpressionIR::AggregateWindowCallIR(call) => &call.named_use,
                _ => continue,
            };
            let Some(named_use) = named_use else {
                continue;
            };
            let target = declarations.get(&*named_use.target);
            if *named_use.occurrence.owner != owner
                || named_use.occurrence.selected_output_ordinal != ordinal as i64
                || named_use.occurrence.span != *expression.span()
                || target.is_none_or(|target| target.name != named_use.reference_spelling)
            {
                return Err(ir_value_error(
                    "named window call must retain its exact relation use",
                ));
            }
        }
        if let Some(set) = &self.set {
            let width = self.projections.len();
            let bare = self.filter.is_none()
                && self.distinct.is_none()
                && self.group_keys.is_empty()
                && self.order_by.is_empty()
                && self.limit.is_none()
                && self.joins.is_empty()
                && self.row_schema.fields.len() == width;
            if !bare
                || set.operands.len() < 2
                || set.operands.iter().any(|item| item.columns.len() != width)
            {
                return Err(ir_value_error(
                    "a set operation holds its operands' columns and no other clause",
                ));
            }
        }
        _check_grouping_sets(self)?;
        _check_any_scopes(self)?;
        _check_join_invariants(self)
    }

    /// The expressions directly under each dataclass field, in field order
    /// (`fields(RelationIR)`), as Python's generic walks reach them: projection, filter,
    /// order, HAVING and QUALIFY expressions, GROUP BY keys, each named window's partition,
    /// order and frame offsets, and each JOIN's equality sides, condition and `latest`.
    pub fn field_expressions(&self) -> Vec<(&'static str, Vec<ExpressionIR>)> {
        let mut windows = Vec::new();
        for declaration in &self.named_windows {
            let local = &declaration.local_spec;
            let mut found = Vec::new();
            window_parts(
                &local.partition_by,
                &local.order_by,
                local.frame.as_ref(),
                &mut found,
            );
            windows.extend(found.into_iter().cloned());
        }
        let mut joins = Vec::new();
        for join in &self.joins {
            for hop in &join.hops {
                for equality in &hop.equalities {
                    joins.push(ExpressionIR::FieldRefIR(equality.left.clone()));
                    joins.push(ExpressionIR::FieldRefIR(equality.right.clone()));
                }
            }
            joins.extend(join.condition.iter().cloned());
            joins.extend(join.latest.iter().cloned().map(ExpressionIR::FieldRefIR));
        }
        vec![
            (
                "filter",
                self.filter
                    .iter()
                    .map(|item| item.expression.clone())
                    .collect(),
            ),
            (
                "projections",
                self.projections
                    .iter()
                    .map(|item| item.expression.clone())
                    .collect(),
            ),
            (
                "order_by",
                self.order_by
                    .iter()
                    .map(|item| item.expression.clone())
                    .collect(),
            ),
            ("group_keys", self.group_keys.clone()),
            (
                "result_predicate",
                self.result_predicate
                    .iter()
                    .map(|item| item.expression.clone())
                    .collect(),
            ),
            (
                "qualify",
                self.qualify
                    .iter()
                    .map(|item| item.expression.clone())
                    .collect(),
            ),
            ("named_windows", windows),
            ("joins", joins),
        ]
    }
}

/// py: `ir/model.py:1861`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScriptIR {
    pub definitions: Vec<crate::ir::model::DefinitionIR>,
}

/// py: `ir/model.py:1868`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IrResult {
    pub ir: Option<std::sync::Arc<crate::ir::model::ScriptIR>>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
}

fn window_parts<'a>(
    partition_by: &'a [ExpressionIR],
    order_by: &'a [std::sync::Arc<WindowOrderItemIR>],
    frame: Option<&'a std::sync::Arc<WindowFrameIR>>,
    out: &mut Vec<&'a ExpressionIR>,
) {
    out.extend(partition_by.iter());
    out.extend(order_by.iter().map(|item| &item.expression));
    if let Some(frame) = frame {
        out.extend(frame.start.offset.iter().chain(frame.end.offset.iter()));
    }
}

impl ExpressionIR {
    /// The expressions one dataclass level below, through every field (aggregate `order_by`
    /// items, window specs and named uses included), as `_field_refs` walks them.
    pub fn nested_expressions(&self) -> Vec<&ExpressionIR> {
        let mut out = self.expression_fields();
        let (spec, named_use) = match self {
            Self::AggregateCallIR(node) => {
                out.extend(node.order_by.iter().map(|item| &item.expression));
                return out;
            }
            Self::WindowCallIR(node) => (&node.spec, &node.named_use),
            Self::AggregateWindowCallIR(node) => (&node.spec, &node.named_use),
            _ => return out,
        };
        window_parts(
            &spec.partition_by,
            &spec.order_by,
            spec.frame.as_ref(),
            &mut out,
        );
        if let Some(named_use) = named_use {
            let local = &named_use.local_spec;
            window_parts(
                &local.partition_by,
                &local.order_by,
                local.frame.as_ref(),
                &mut out,
            );
        }
        out
    }
}

/// A field reference rewrite: the replacement of a reference, or None to keep it.
pub type FieldRefRewrite<'a> =
    dyn FnMut(&std::sync::Arc<FieldRefIR>) -> Option<std::sync::Arc<FieldRefIR>> + 'a;

/// A rewrite of any expression: its replacement, or None to go on with the parts of it.
pub type ExpressionRewrite<'a> = dyn FnMut(&ExpressionIR) -> Option<ExpressionIR> + 'a;

/// `f` as a rewrite of expressions.
pub fn field_rewrite<'a>(
    f: &'a mut FieldRefRewrite<'_>,
) -> impl FnMut(&ExpressionIR) -> Option<ExpressionIR> + 'a {
    |item| match item {
        ExpressionIR::FieldRefIR(reference) => {
            Some(f(reference).map_or_else(|| item.clone(), ExpressionIR::FieldRefIR))
        }
        _ => None,
    }
}

fn rewrite_window_order(
    items: &[std::sync::Arc<WindowOrderItemIR>],
    f: &mut ExpressionRewrite,
) -> Vec<std::sync::Arc<WindowOrderItemIR>> {
    items
        .iter()
        .map(|item| {
            std::sync::Arc::new(WindowOrderItemIR {
                expression: item.expression.rewrite(f),
                ..(**item).clone()
            })
        })
        .collect()
}

fn rewrite_frame(
    frame: &Option<std::sync::Arc<WindowFrameIR>>,
    f: &mut ExpressionRewrite,
) -> Option<std::sync::Arc<WindowFrameIR>> {
    let frame = frame.as_ref()?;
    let mut bound = |bound: &std::sync::Arc<WindowFrameBoundIR>| {
        std::sync::Arc::new(WindowFrameBoundIR {
            kind: bound.kind,
            offset: bound.offset.as_ref().map(|offset| offset.rewrite(f)),
        })
    };
    let start = bound(&frame.start);
    Some(std::sync::Arc::new(WindowFrameIR {
        start,
        end: bound(&frame.end),
        ..(**frame).clone()
    }))
}

/// A named window's local specification with each expression rewritten.
pub fn rewrite_local_spec(
    spec: &std::sync::Arc<NamedWindowLocalSpecIR>,
    f: &mut ExpressionRewrite,
) -> std::sync::Arc<NamedWindowLocalSpecIR> {
    let partition_by = spec
        .partition_by
        .iter()
        .map(|item| item.rewrite(f))
        .collect();
    let order_by = rewrite_window_order(&spec.order_by, f);
    std::sync::Arc::new(NamedWindowLocalSpecIR {
        partition_by,
        order_by,
        frame: rewrite_frame(&spec.frame, f),
        span: spec.span.clone(),
    })
}

fn rewrite_window_parts(
    spec: &std::sync::Arc<WindowSpecIR>,
    named_use: &Option<std::sync::Arc<NamedWindowUseIR>>,
    f: &mut ExpressionRewrite,
) -> (
    std::sync::Arc<WindowSpecIR>,
    Option<std::sync::Arc<NamedWindowUseIR>>,
) {
    let partition_by = spec
        .partition_by
        .iter()
        .map(|item| item.rewrite(f))
        .collect();
    let order_by = rewrite_window_order(&spec.order_by, f);
    let spec = std::sync::Arc::new(WindowSpecIR {
        partition_by,
        order_by,
        span: spec.span.clone(),
        frame: rewrite_frame(&spec.frame, f),
    });
    let named_use = named_use.as_ref().map(|named| {
        std::sync::Arc::new(NamedWindowUseIR {
            local_spec: rewrite_local_spec(&named.local_spec, f),
            ..(**named).clone()
        })
    });
    (spec, named_use)
}

impl ExpressionIR {
    /// The expression with every field reference inside it, at any depth (window specs, named
    /// uses and aggregate ORDER BY included), passed through `f` in pre-order, as a generic
    /// `dataclasses.replace` walk over every field rebuilds it.
    pub fn rewrite_field_refs(&self, f: &mut FieldRefRewrite) -> ExpressionIR {
        self.rewrite(&mut field_rewrite(f))
    }

    /// As `rewrite_field_refs`, for every expression.
    pub fn rewrite(&self, f: &mut ExpressionRewrite) -> ExpressionIR {
        use std::sync::Arc;
        if let Some(rewritten) = f(self) {
            return rewritten;
        }
        match self {
            Self::AggregateCallIR(node) => {
                let arguments = node.arguments.iter().map(|item| item.rewrite(f)).collect();
                let order_by = node
                    .order_by
                    .iter()
                    .map(|item| {
                        Arc::new(OrderItemIR {
                            expression: item.expression.rewrite(f),
                            ..(**item).clone()
                        })
                    })
                    .collect();
                Self::AggregateCallIR(Arc::new(AggregateCallIR {
                    arguments,
                    order_by,
                    ..(**node).clone()
                }))
            }
            Self::WindowCallIR(node) => {
                let arguments = node.arguments.iter().map(|item| item.rewrite(f)).collect();
                let (spec, named_use) = rewrite_window_parts(&node.spec, &node.named_use, f);
                Self::WindowCallIR(Arc::new(WindowCallIR {
                    arguments,
                    spec,
                    named_use,
                    ..(**node).clone()
                }))
            }
            Self::AggregateWindowCallIR(node) => {
                let arguments = node.arguments.iter().map(|item| item.rewrite(f)).collect();
                let (spec, named_use) = rewrite_window_parts(&node.spec, &node.named_use, f);
                Self::AggregateWindowCallIR(Arc::new(AggregateWindowCallIR {
                    arguments,
                    spec,
                    named_use,
                    ..(**node).clone()
                }))
            }
            _ => self.map_expression_fields(|item| item.rewrite(&mut *f)),
        }
    }
}
