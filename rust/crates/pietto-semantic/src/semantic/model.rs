//! Mirror of `pietto.semantic.model` (`src/pietto/semantic/model.py`, 613 lines; Pietto 191f0eed).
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

/// py: `semantic/model.py:51`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckMode {
    /// `LOOSE`
    Loose,
    /// `CHECKED`
    Checked,
    /// `STRICT`
    Strict,
}
impl CheckMode {
    pub const ALL: &'static [Self] = &[Self::Loose, Self::Checked, Self::Strict];
    pub fn value(self) -> &'static str {
        match self {
            Self::Loose => "loose",
            Self::Checked => "checked",
            Self::Strict => "strict",
        }
    }
}
impl PartialOrd for CheckMode {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CheckMode {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/model.py:59`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeKind {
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
impl TypeKind {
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
impl PartialOrd for TypeKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TypeKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/model.py:69`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectiveNullability {
    /// `NON_NULL`
    NonNull,
    /// `NULLABLE`
    Nullable,
    /// `UNKNOWN`
    Unknown,
}
impl EffectiveNullability {
    pub const ALL: &'static [Self] = &[Self::NonNull, Self::Nullable, Self::Unknown];
    pub fn value(self) -> &'static str {
        match self {
            Self::NonNull => "non_null",
            Self::Nullable => "nullable",
            Self::Unknown => "unknown",
        }
    }
}
impl PartialOrd for EffectiveNullability {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for EffectiveNullability {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/model.py:77`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueTypeKind {
    /// `KNOWN`
    Known,
    /// `UNKNOWN`
    Unknown,
}
impl ValueTypeKind {
    pub const ALL: &'static [Self] = &[Self::Known, Self::Unknown];
    pub fn value(self) -> &'static str {
        match self {
            Self::Known => "known",
            Self::Unknown => "unknown",
        }
    }
}
impl PartialOrd for ValueTypeKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ValueTypeKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `semantic/model.py:85`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResolvedType {
    pub name: String,
    pub kind: crate::semantic::model::TypeKind,
    pub definition: Option<pietto_ast::ast_nodes::NodeId>,
}

/// py: `semantic/model.py:94`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ValueType {
    pub resolved_type: std::sync::Arc<crate::semantic::model::ResolvedType>,
    pub nullability: crate::semantic::model::EffectiveNullability,
    pub kind: crate::semantic::model::ValueTypeKind,
    pub digits: crate::semantic::decimal_types::Digits,
}

/// py: `semantic/model.py:103`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DecimalPrecisionScale {
    pub precision: i64,
    pub scale: i64,
}

impl ValueType {
    /// The digits of a column that holds this value: an `Int` column, that of a literal
    /// included, is any `Int`.
    #[must_use]
    pub fn column_digits(&self) -> crate::semantic::decimal_types::Digits {
        if self.resolved_type.name == "Int" {
            return crate::semantic::decimal_types::Digits::default();
        }
        self.digits
    }
}

/// py: `semantic/model.py:110`
/// (`MappingProxyType(dict(values or {}))`: Rust's ownership already makes the copy read-only)
pub fn _readonly_mapping<Key: Clone + std::hash::Hash + Eq, Value: Clone>(
    values: Option<&indexmap::IndexMap<Key, Value>>,
) -> indexmap::IndexMap<Key, Value> {
    values.cloned().unwrap_or_default()
}

/// py: `semantic/model.py:119`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowField {
    pub name: String,
    pub resolved_type: std::sync::Arc<crate::semantic::model::ResolvedType>,
    pub nullability: crate::semantic::model::EffectiveNullability,
    pub definition: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FieldDef>>,
    pub elements: Option<std::sync::Arc<crate::semantic::model::RowSchema>>,
    pub digits: crate::semantic::decimal_types::Digits,
}

/// py: `semantic/model.py:134`
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowSchema {
    pub fields: indexmap::IndexMap<String, std::sync::Arc<crate::semantic::model::RowField>>,
    pub is_unknown: bool,
    pub joined: bool,
}

/// py: `semantic/model.py:152`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationshipSemanticEndpointInfo {
    pub local_name: String,
    pub relation_name: String,
    pub relation: crate::py::SourceDefOrTableDefOrQueryDef,
}

/// py: `semantic/model.py:161`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationshipSemanticInfo {
    pub name: String,
    pub endpoints: (
        std::sync::Arc<crate::semantic::model::RelationshipSemanticEndpointInfo>,
        std::sync::Arc<crate::semantic::model::RelationshipSemanticEndpointInfo>,
    ),
}

/// py: `semantic/model.py:172`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationshipTemplateInfo {
    pub declaration: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationshipTemplate>,
    pub parameter_shapes: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ShapeDef>>,
}

/// py: `semantic/model.py:180`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationshipArgumentInfo {
    pub parameter: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::RelationshipParameter>,
    pub argument: pietto_ast::ast_nodes::Expr,
    pub occurrence: pietto_ast::ast_nodes::NodeId,
    pub relation: crate::py::SourceDefOrTableDefOrQueryDef,
    pub shape: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ShapeDef>,
}

/// py: `semantic/model.py:191`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelationshipCallInfo {
    pub template: std::sync::Arc<crate::semantic::model::RelationshipTemplateInfo>,
    pub call: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CallExpr>,
    pub owner: crate::py::TableDefOrQueryDef,
    pub context: pietto_ast::ast_nodes::NodeId,
    pub ordinal: i64,
    pub arguments: Vec<std::sync::Arc<crate::semantic::model::RelationshipArgumentInfo>>,
    pub expanded: pietto_ast::ast_nodes::Expr,
    pub mandatory_equalities: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ComparisonExpr>>,
}

/// py: `semantic/model.py:205`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SatisfyingResultPredicateInfo {
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SatisfyingClause>,
    pub output_expressions: indexmap::IndexMap<String, pietto_ast::ast_nodes::Expr>,
    pub expression_value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<crate::semantic::model::ValueType>,
    >,
}

/// py: `semantic/model.py:228`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LetScopeSemanticInfo {
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetClause>,
    pub bindings: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LetBinding>>,
    pub value_types: indexmap::IndexMap<String, std::sync::Arc<crate::semantic::model::ValueType>>,
}

/// py: `semantic/model.py:243`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JoinFieldRef {
    pub input: i64,
    pub field: String,
}

/// py: `semantic/model.py:251`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JoinInputInfo {
    pub ordinal: i64,
    pub binding: String,
    pub relation: crate::py::SourceDefOrTableDefOrQueryDef,
    pub clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>>,
    pub visible: bool,
}

/// py: `semantic/model.py:262`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JoinEqualityInfo {
    pub left: std::sync::Arc<crate::semantic::model::JoinFieldRef>,
    pub right: std::sync::Arc<crate::semantic::model::JoinFieldRef>,
    pub left_type: std::sync::Arc<crate::semantic::model::ValueType>,
    pub right_type: std::sync::Arc<crate::semantic::model::ValueType>,
    pub comparison: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::ComparisonExpr>,
    pub left_operand: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>,
    pub right_operand: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::DottedNameExpr>,
}

/// py: `semantic/model.py:275`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JoinInfo {
    pub ordinal: i64,
    pub clause: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinClause>,
    pub kind: pietto_ast::ast_nodes::AuthoredJoinKind,
    pub mode: String,
    pub source_input: i64,
    pub source_inferred: bool,
    pub target_input: i64,
    pub relationship: Option<String>,
    pub step: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::JoinTraversalStep>>,
    pub equalities: Vec<std::sync::Arc<crate::semantic::model::JoinEqualityInfo>>,
    pub condition: Option<pietto_ast::ast_nodes::Expr>,
    pub null_extends: Vec<i64>,
    pub latest: Option<std::sync::Arc<crate::semantic::model::JoinFieldRef>>,
}

/// py: `semantic/model.py:294`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationJoinsInfo {
    pub inputs: Vec<std::sync::Arc<crate::semantic::model::JoinInputInfo>>,
    pub joins: Vec<std::sync::Arc<crate::semantic::model::JoinInfo>>,
    pub row_schema: std::sync::Arc<crate::semantic::model::RowSchema>,
    pub field_reads: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<crate::semantic::model::JoinFieldRef>,
    >,
}

/// py: `semantic/model.py:310`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnyFieldReadInfo {
    pub occurrence: crate::py::FromClauseOrJoinClauseOrAnyExpr,
    pub relation: crate::py::SourceDefOrTableDefOrQueryDef,
    pub binding: String,
    pub field_name: String,
    pub value_type: std::sync::Arc<crate::semantic::model::ValueType>,
}

/// py: `semantic/model.py:321`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnyValueSemanticInfo {
    pub r#use: std::sync::Arc<crate::semantic::existence_generators::AnyValueInfo>,
    pub iterator: crate::py::SourceDefOrTableDefOrQueryDef,
    pub input_schema: std::sync::Arc<crate::semantic::model::RowSchema>,
    pub predicate: pietto_ast::ast_nodes::Expr,
    pub field_reads: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<crate::semantic::model::AnyFieldReadInfo>,
    >,
    pub captures: Vec<std::sync::Arc<crate::semantic::model::AnyFieldReadInfo>>,
    pub nested_values: Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>>,
}

/// py: `semantic/model.py:337`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticModel {
    pub mode: crate::semantic::model::CheckMode,
    pub type_symbols: indexmap::IndexMap<String, pietto_ast::ast_nodes::Definition>,
    pub callable_symbols: indexmap::IndexMap<String, pietto_ast::ast_nodes::Definition>,
    pub relation_symbols: indexmap::IndexMap<String, pietto_ast::ast_nodes::Definition>,
    pub type_resolutions: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
        std::sync::Arc<crate::semantic::model::ResolvedType>,
    >,
    pub type_expansions: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
        std::sync::Arc<crate::semantic::model::ResolvedType>,
    >,
    pub type_nullability: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
        crate::semantic::model::EffectiveNullability,
    >,
    pub decimal_precision_scales: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
        std::sync::Arc<crate::semantic::model::DecimalPrecisionScale>,
    >,
    pub source_row_schemas: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SourceDef>,
        std::sync::Arc<crate::semantic::model::RowSchema>,
    >,
    pub from_resolutions: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::FromClause>,
        crate::py::SourceDefOrTableDefOrQueryDef,
    >,
    /// The set operations of a single file, by the source that stands for each.
    pub set_inputs: crate::semantic::set_operations::SetSources,
    pub relation_row_schemas: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::semantic::model::RowSchema>,
    >,
    pub expression_value_types: indexmap::IndexMap<
        pietto_ast::ast_nodes::Expr,
        std::sync::Arc<crate::semantic::model::ValueType>,
    >,
    pub window_expression_analyses: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
        std::sync::Arc<crate::semantic::window_semantics::WindowExpressionAnalysis>,
    >,
    pub aggregate_window_analyses: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::WindowExpr>,
        std::sync::Arc<crate::semantic::window_semantics::AggregateWindowAnalysis>,
    >,
    pub named_window_namespaces: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::semantic::window_semantics::ResolvedNamedWindowNamespace>,
    >,
    pub result_predicates: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::semantic::model::SatisfyingResultPredicateInfo>,
    >,
    pub let_scopes: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::semantic::model::LetScopeSemanticInfo>,
    >,
    pub relation_joins: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        std::sync::Arc<crate::semantic::model::RelationJoinsInfo>,
    >,
    pub relationships: Vec<std::sync::Arc<crate::semantic::model::RelationshipSemanticInfo>>,
    pub relationship_templates:
        Vec<std::sync::Arc<crate::semantic::model::RelationshipTemplateInfo>>,
    pub relationship_calls: Vec<std::sync::Arc<crate::semantic::model::RelationshipCallInfo>>,
    pub existence_generators:
        Vec<std::sync::Arc<crate::semantic::existence_generators::AnyUseInfo>>,
    pub any_values: indexmap::IndexMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::AnyExpr>,
        std::sync::Arc<crate::semantic::model::AnyValueSemanticInfo>,
    >,
    /// The keys that the proofs of each table and query rely on (a file's; a project keeps its
    /// own).
    pub reliances: indexmap::IndexMap<
        crate::py::TableDefOrQueryDef,
        Vec<crate::semantic::premises::Reliance<crate::semantic::premises::SourceKey>>,
    >,
    /// What the queries of a file read of its models.
    pub model_reads: std::sync::Arc<crate::semantic::member_reads::ModelReads>,
}
impl SemanticModel {
    /// py: line 411 — the window-analysis invariants the constructor checks
    /// (the mapping copies are Rust ownership). Python's `is` between nodes is
    /// the arena id, and between shared values `==` (identity implies equality,
    /// so this never rejects what Python accepts).
    pub fn __post_init__(&self, ast: &pietto_ast::ast_nodes::Ast) -> Result<(), pyvalue::PyError> {
        let error = |kind, message: &str| pyvalue::PyError {
            kind,
            message: message.to_owned(),
        };
        if self
            .window_expression_analyses
            .keys()
            .any(|expression| self.aggregate_window_analyses.contains_key(expression))
        {
            return Err(error(
                pyvalue::PyErrorKind::ValueError,
                "a window expression cannot have two analysis families",
            ));
        }
        let analyses = self
            .window_expression_analyses
            .iter()
            .map(|(key, item)| (*key, &item.semantic_fact, &item.validated_specification))
            .chain(
                self.aggregate_window_analyses
                    .iter()
                    .map(|(key, item)| (*key, &item.semantic_fact, &item.validated_specification)),
            );
        for (expression, fact, validated) in analyses {
            let window = ast.get(expression);
            // The fact's own expression is the authored key, so its call, modifiers and spec are the key's.
            if *fact.identity != window.identity
                || fact.occurrence.span != window.span
                || fact.expression != expression
            {
                return Err(error(
                    pyvalue::PyErrorKind::ValueError,
                    "window analysis mapping must retain its exact source use",
                ));
            }
            if window.use_kind != pietto_ast::ast_nodes::WindowUseKind::Inline {
                let authored = &validated.resolved.authored;
                let spec = ast.get(window.spec);
                if authored.span != window.span
                    || authored.partition_by != spec.partition_by
                    || authored.order_by != spec.order_by
                    || authored.frame != spec.frame
                {
                    return Err(error(
                        pyvalue::PyErrorKind::ValueError,
                        "named window analysis mapping must retain local authorship",
                    ));
                }
            }
            let key = pietto_ast::ast_nodes::Expr::WindowExpr(expression);
            if self.expression_value_types.get(&key) != fact.result.value_type.as_ref() {
                return Err(error(
                    pyvalue::PyErrorKind::ValueError,
                    "window analysis mapping must retain its exact result type",
                ));
            }
        }
        for (definition, namespace) in &self.named_window_namespaces {
            let named_windows = match *definition {
                crate::py::TableDefOrQueryDef::TableDef(id) => &ast.get(id).named_windows,
                crate::py::TableDefOrQueryDef::QueryDef(id) => &ast.get(id).named_windows,
            };
            if namespace.definition != *definition || named_windows.is_empty() {
                return Err(error(
                    pyvalue::PyErrorKind::TypeError,
                    "named window namespaces must retain exact relation owners",
                ));
            }
        }
        Ok(())
    }
    /// py: line 584
    pub fn decimal_precision_scale_for(
        &self,
        type_expr: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
    ) -> Option<std::sync::Arc<crate::semantic::model::DecimalPrecisionScale>> {
        self.decimal_precision_scales.get(&type_expr).cloned()
    }
    /// The digits of the Decimal value `expression`, where they are known.
    #[must_use]
    pub fn decimal_type_for(
        &self,
        expression: pietto_ast::ast_nodes::Expr,
    ) -> Option<crate::semantic::decimal_types::DecimalType> {
        (self.expression_value_types.get(&expression))
            .filter(|value_type| value_type.resolved_type.name != "Int")
            .and_then(|value_type| value_type.digits.0)
    }
    /// native: the digits each declared field of each source holds, by the source's name and
    /// the field's, which the IR does not carry: a `Decimal(p, s)` field, also through type
    /// aliases, `(p, s)`, and an `Int` field `(19, 0)`, a signed 64-bit value. A bare `Decimal`
    /// has none. MySQL single-file SQL refuses by them a sum that MySQL may clamp.
    pub fn declared_digits(&self, ast: &pietto_ast::ast_nodes::Ast) -> DeclaredDigits {
        let mut found = DeclaredDigits::new();
        for (source, schema) in &self.source_row_schemas {
            for (name, field) in &schema.fields {
                let digits = (field.definition)
                    .and_then(|definition| self.type_digits(ast, ast.get(definition).type_expr));
                if let Some(digits) = digits {
                    found.insert((ast.get(*source).name.clone(), name.clone()), digits);
                }
            }
        }
        found
    }
    /// The digits a value of the declared type `type_expr` holds, as `declared_digits` counts
    /// them.
    fn type_digits(
        &self,
        ast: &pietto_ast::ast_nodes::Ast,
        type_expr: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TypeExpr>,
    ) -> Option<DecimalPrecisionScale> {
        let mut current = type_expr;
        // One alias a step; an alias cycle is an error before emission, and the bound ends it.
        for _ in 0..=self.type_resolutions.len() {
            if let Some(found) = self.decimal_precision_scales.get(&current) {
                return Some((**found).clone());
            }
            let resolved = self.type_resolutions.get(&current)?;
            match resolved.kind {
                TypeKind::Builtin => {
                    return (resolved.name == "Int").then_some(DecimalPrecisionScale {
                        precision: 19,
                        scale: 0,
                    });
                }
                TypeKind::TypeAlias => {
                    let alias = resolved
                        .definition
                        .and_then(|raw| ast.cast::<pietto_ast::ast_nodes::TypeDef>(raw))?;
                    current = ast.get(alias).base;
                }
                _ => return None,
            }
        }
        None
    }
}

/// `SemanticModel::declared_digits`: by source name and field name.
pub type DeclaredDigits = indexmap::IndexMap<(String, String), DecimalPrecisionScale>;

/// py: `semantic/model.py:602`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticResult {
    pub model: std::sync::Arc<crate::semantic::model::SemanticModel>,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub script: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>>,
    /// The file's models without a refusal, in source order.
    pub models: Vec<crate::semantic::models::ModelFact>,
}
