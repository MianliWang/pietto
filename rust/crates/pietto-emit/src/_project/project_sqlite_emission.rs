//! Mirror of `pietto._project.project_sqlite_emission` (`src/pietto/_project/project_sqlite_emission.py`, 2104 lines; Pietto 191f0eed).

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
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, Expr, GroupByItem, Id, LiteralExpr, LiteralValue, NodeId,
    Span,
};
use pietto_diag::errors::Diagnostic;
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLBlockedStage, ProjectSQLPlan, ProjectSQLPlanRef as Ref, ProjectSQLPort,
    ProjectSQLProjection, ProjectSQLSourceBinding,
};
use pietto_plan::_project::project_sql_plan_aggregation::{
    Aggregate, GroupKey, ProjectSQLAggregate, ProjectSQLAggregateProjection, ProjectSQLGroupKey,
    aggregate_call, filtered_function,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression, ProjectSQLParameterRead, ProjectSQLQueryParameter, ProjectSQLSite,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_joins::{
    ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPortKind, ProjectSQLJoinRows,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_results::{ProjectSQLOrderItem, ProjectSQLOrderUse};
use pietto_plan::_project::project_sql_plan_source_maps::{
    ProjectSQLSourceMap, ProjectSQLSourcePosition,
};
use pietto_plan::_project::project_sql_plan_target_assessment::{
    ProjectSQLTargetAssessmentVerification, prepare_database_target_request,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::_project::project_sql_plan_windows::{
    ProjectSQLWindow, ProjectSQLWindowProjection, Source as WindowSource,
};
use pietto_plan::py::{
    ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as BlockOperator,
    ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as ProjectionSite,
    ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as FilterSite,
    ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOr,
    ProjectSQLPlanScopeOrProjectSQLPlanRef as SubjectObject,
};
use pietto_project_core::_project::model::ProjectResolvedTypeKind;
use pietto_project_core::_project::module_catalog::{occ_def_name, occ_def_raw};
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact as Fact;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind as QueryBlockKind;
use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as Frame;
use pietto_semantic::semantic::constants::_temporal;
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

use crate::_project::project_sql_emission::source_record;
use crate::_project::project_sql_emission::{diagnostic_value, failure_value, object};
use crate::_project::project_sql_emission_ast::SOURCE_PREMISES;
use crate::_project::project_sql_emission_contract::{
    self as contract, Blocker, BlockerSubject, CODES, InputError, PremiseScope, ResourceLimits,
};
use crate::_project::project_sql_emission_results::{IntKey, bound_int_key};
use crate::_project::project_sql_emission_scopes::reference_source_ports;
use crate::_project::project_sql_emission_suggestions::blocker_suggestion;
use crate::_project::project_sqlite_contract::{
    FAMILY, RELEASE, SQLiteContract, SQLiteSource, conflicts, read_sqlite_contract,
};
use crate::_project::project_sqlite_range::{self as ranges, Bounds};
use crate::_project::project_sqlite_sql::{
    ARITHMETIC, Bound, Count, FUNCTIONS, GUARDED, LOGICAL, MAX_INT, OPERATORS, SQLiteAbs,
    SQLiteAggregate, SQLiteArithmetic, SQLiteBetween, SQLiteColumn, SQLiteComparison, SQLiteExists,
    SQLiteExpression, SQLiteFrame, SQLiteIsNull, SQLiteJoin, SQLiteKey, SQLiteLimit, SQLiteLiteral,
    SQLiteLogical, SQLiteMembership, SQLiteNegative, SQLiteNested, SQLiteNot, SQLiteParameter,
    SQLiteQualify, SQLiteResult, SQLiteScalar, SQLiteSelect, SQLiteWindow, Subject, Token, UNITS,
    WHOLE, WINDOWS, ast_rules_hold, glob_pattern, levels, literal_text, merged_depth, padding,
    render, scalar_arity, size, unframed, window_signature,
};
use crate::py::SQLiteContractOrList;

#[path = "project_sqlite_inputs.rs"]
mod inputs;
use inputs::Input;

/// py: `_project/project_sqlite_emission.py:93`
pub const FORMAT: &str = "pietto.sql-emission.v1";

/// py: `_project/project_sqlite_emission.py:94`
pub const PARAMETERIZED_FORMAT: &str = "pietto.sql-emission.v2";

/// py: `_project/project_sqlite_emission.py:97`
pub const COLUMNS: i64 = 2000;

/// py: `_project/project_sqlite_emission.py:98`
pub const PARAMETERS: i64 = 32766;

/// py: `_project/project_sqlite_emission.py:99`
pub const DEPTH: i64 = 500;

/// py: `_project/project_sqlite_emission.py:100`
pub const TYPES: &[&str] = &["Int", "Text", "Bool", "Float"];

/// The types that compare and order as their stored values, civil ones by their fixed-width text.
pub const KEYS: &[&str] = &["Int", "Text", "Bool", "Float", "Date", "Timestamp"];

/// py: `_project/project_sqlite_emission.py:101`
pub const STORAGES: &[(&str, &str)] = &[
    ("Int", "sqlite_integer"),
    ("Bool", "sqlite_bool01"),
    ("Text", "sqlite_text"),
    ("Float", "sqlite_real"),
    ("Bytes", "sqlite_blob"),
    ("Date", "sqlite_date_text"),
    ("Timestamp", "sqlite_timestamp_text_us"),
    ("UUID", "sqlite_uuid_blob"),
];

/// py: `_project/project_sqlite_emission.py:107`
pub const PREMISES: &[(&str, &str)] = &[
    ("client_encoding", "UTF-8"),
    ("operator_environment", "builtin_only"),
    ("parameter_protocol", "sqlite_prepared"),
];

/// py: `_project/project_sqlite_emission.py:112`
pub const NOT_ADMITTED: &[&str] = &["identifier_case", "session_sql_mode", "session_time_zone"];

/// py: `_project/project_sqlite_emission.py:114`
pub const _EMPTY: &[&str] = &[
    "let_values",
    "relationship_matches",
    "single_matches",
    "set_bodies",
    "values_bodies",
    "collects",
    "unnests",
    "expression_block_uses",
    "captures",
];

/// py: `_project/project_sqlite_emission.py:128`
pub const _SHAPES: &[&[&[&str]]] = &[
    &[&["relation_input", "final_projection"]],
    &[&["relation_input", "row_filter"], &["final_projection"]],
    &[
        &["relation_input", "group_aggregate"],
        &["final_projection"],
    ],
    &[
        &["relation_input", "row_filter"],
        &["group_aggregate"],
        &["final_projection"],
    ],
    &[
        &["relation_input", "group_aggregate"],
        &["result_filter"],
        &["final_projection"],
    ],
    &[
        &["relation_input", "row_filter"],
        &["group_aggregate"],
        &["result_filter"],
        &["final_projection"],
    ],
    &[
        &["relation_input", "window_evaluation"],
        &["final_projection"],
    ],
    &[
        &["relation_input", "row_filter"],
        &["window_evaluation"],
        &["final_projection"],
    ],
];

/// py: `_project/project_sqlite_emission.py:144`
pub const _JOINED_SHAPES: &[&[&[&str]]] = &[
    &[&["final_projection"]],
    &[&["row_filter"], &["final_projection"]],
    &[&["window_evaluation"], &["final_projection"]],
    &[
        &["row_filter"],
        &["window_evaluation"],
        &["final_projection"],
    ],
    &[&["group_aggregate"], &["final_projection"]],
    &[&["row_filter"], &["group_aggregate"], &["final_projection"]],
    &[
        &["group_aggregate"],
        &["result_filter"],
        &["final_projection"],
    ],
    &[
        &["row_filter"],
        &["group_aggregate"],
        &["result_filter"],
        &["final_projection"],
    ],
];

/// py: `_project/project_sqlite_emission.py:160`
pub const _INPUTS: i64 = 64;

/// py: `_project/project_sqlite_emission.py:162`
pub const _ARGUMENTS: &[(&str, &[&str])] = &[
    ("count", TYPES),
    ("filtered_count", &["Bool"]),
    ("group_any", &["Bool"]),
    ("group_all", &["Bool"]),
    ("min", &["Int", "Float", "Date", "Timestamp"]),
    ("max", &["Int", "Float", "Date", "Timestamp"]),
    ("avg", &["Int", "Float"]),
];

/// py: `_project/project_sqlite_emission.py:170`
pub const _WINDOW_ARGUMENTS: &[(&str, &[&str])] = &[
    ("lag", TYPES),
    ("lead", TYPES),
    ("first_value", TYPES),
    ("last_value", TYPES),
    ("nth_value", TYPES),
    ("count", TYPES),
    ("avg", &["Int", "Float"]),
    ("min", &["Int", "Float"]),
    ("max", &["Int", "Float"]),
    ("sum", &["Int", "Float"]),
];

/// py: `_project/project_sqlite_emission.py:176`
pub const _RESULTS: &[&[&str]] = &[
    &[],
    &["relation_ordering"],
    &["limit"],
    &["relation_ordering", "limit"],
];

/// py: `_project/project_sqlite_emission.py:180`
pub const _TEXT: &[(&str, &str)] = &[
    ("encoding", "UTF-8"),
    ("collation", "BINARY"),
    ("padding", "NO PAD"),
];

/// py: `_project/project_sqlite_emission.py:181`
pub const _SUGGESTIONS: &[(&str, &str)] = &[
    (
        "target_release_mismatch",
        "the reviewed sqlite release is \"3.53.1\"",
    ),
    (
        "literal_policy_not_admitted",
        "SQLite emission takes --literal-policy preserve only",
    ),
    (
        "rewrite_rules_not_admitted",
        concat!(
            "SQLite emission takes --rewrite-rules off only; rewrite rules are reviewed for PostgreSQL ",
            crate::postgres_release!()
        ),
    ),
    (
        "premise_not_admitted",
        "remove this premise; SQLite project SQL does not use it",
    ),
    (
        "query_shape_not_admitted",
        "read sqlite.table sources or VALUES relations, directly or through tables and queries that only rename and filter one of them or their JOIN; test any(...) over a sqlite.table source in the selected relation's where or select, not in a let or a where before a JOIN. Use direct Int, Text, Bool or Float fields for DISTINCT and ungrouped input for windows. In qualify, compare a selected Int window with an Int literal or parameter",
    ),
    (
        "window_not_admitted",
        "use a window over ungrouped rows without RANGE offsets or exclusions, with sum, min and max of an Int or Float field, avg of one without a frame or over the frame from unbounded preceding to current row or unbounded following, and other value functions of an Int, Text, Bool or Float field. Use literals for offsets, positions, bucket counts and defaults",
    ),
    (
        "window_sum_frame_not_admitted",
        "write a window sum over the frame from unbounded preceding to current row or unbounded following, or omit the frame: SQLite can fail a sliding sum whose every frame fits",
    ),
    (
        "join_condition_not_admitted",
        "use cross join without on, or compare fields of the same type (Int, Text, Bool, Float, Date or Timestamp) from the new source and an earlier input, directly or through a relationship. Test any(...) in the selected relation's where or select, not in a let or a where before a JOIN",
    ),
    (
        "source_count_not_admitted",
        "read one sqlite.table source, or join sqlite.table sources",
    ),
    (
        "field_type_not_admitted",
        "use Int, Text, Bool, Float, Bytes, Date, Timestamp or UUID fields",
    ),
    (
        "parameter_not_admitted",
        "declare Int, Text, Bool, Float, Date, Timestamp or UUID parameters, with or without None",
    ),
    (
        "expression_not_admitted",
        "use same-type comparisons, logical and NULL tests, supported scalar calls, range-proved Int arithmetic or +, -, * and / of two Float values. Float(n) converts an Int in select and where. In an aggregate argument use +, - and * of Float fields and Float literals. Compare a Date or Timestamp with a Text literal that spells one value (YYYY-MM-DD, YYYY-MM-DD HH:MM:SS[.ffffff]), and UUID or Bytes values with == or !=. Test any(...) in the selected relation's where or select, not in a let or a where before a JOIN",
    ),
    (
        "int_arithmetic_range_proof_missing",
        "declare int_range bounds that keep each operand and result inside signed 64 bits and exclude zero from divisors",
    ),
    (
        "aggregate_not_admitted",
        "use count, count_distinct of an Int, Text, Bool or Float field, min or max of a number, Date or Timestamp, avg or sum of an Int or Float, or a group test, filtered count or filtered Int sum",
    ),
    (
        "select_expression_not_admitted",
        "in a relation with group by or an aggregate, select group by keys, aggregates and literals",
    ),
    (
        "group_key_not_admitted",
        "group by direct Int, Text, Bool, Float, Date or Timestamp fields of the sqlite.table sources or VALUES relations that this statement reads, directly or through tables and queries that only rename and filter them, not by columns that another query groups or computes",
    ),
    (
        "order_key_not_admitted",
        "order by an eligible field or selected window. After grouping, use selected keys or aggregates. After qualify, use visible outputs",
    ),
    ("limit_not_admitted", "write limit as an Int literal"),
    (
        "source_identifier_unrepresentable",
        "use the relation namespace \"main\" and a bare table name with no dot or NUL that does not start with sqlite_",
    ),
    (
        "contract_relation_mismatch",
        "make the contract relation name equal the sqlite.table name",
    ),
    (
        "column_identifier_unrepresentable",
        "map each field to its own column; SQLite matches column names without ASCII case, so \"A\" and \"a\" are one column",
    ),
    (
        "contract_nullability_mismatch",
        "set nullable to false for a non-null field and true for an optional one",
    ),
    (
        "contract_storage_mismatch",
        "use the SQLite storage and domain of the field's logical type",
    ),
    (
        "sum_range_proof_missing",
        "declare an int_range on one side of zero, or keep this sum in check/plan: SQLite can fail a sum over values of both signs whose result fits",
    ),
];

/// py: `_project/project_sqlite_emission.py:273`
pub fn suggestion(code: &str, detail: &str) -> String {
    if let Some((_, text)) = _SUGGESTIONS.iter().find(|(key, _)| *key == detail) {
        return (*text).to_owned();
    }
    for (key, value) in PREMISES {
        let premise = format!(r#"{{"key":"{key}","scope":"statement","value":"{value}"}}"#);
        if detail == format!("{key}_premise_missing") {
            return format!(r#"add {premise} to "environment""#);
        }
        if detail == format!("{key}_premise_mismatch") {
            return format!("the reviewed sqlite value is {premise}");
        }
    }
    blocker_suggestion(code, detail, None)
}

/// py: `_project/project_sqlite_emission.py:288`. `subjects` numbers the plan objects the
/// statement's nodes render (see [`Subjects`]).
pub struct SQLiteArtifact {
    pub checked: Arc<ProjectSQLPlanVerification>,
    /// The AST arena `checked` reads, which Python's objects carry along.
    pub arena: Arc<Ast>,
    pub contract: Arc<SQLiteContract>,
    pub policy: ProjectSQLLiteralPolicy,
    pub source_map: Arc<ProjectSQLSourceMap>,
    pub assessment: Arc<ProjectSQLTargetAssessmentVerification>,
    pub ast: Arc<SQLiteSelect>,
    pub subjects: Subjects,
    pub sql: Vec<u8>,
    pub tokens: Vec<Token>,
    pub document: Vec<u8>,
}
impl std::fmt::Debug for SQLiteArtifact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl PartialEq for SQLiteArtifact {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLiteArtifact {}
impl std::hash::Hash for SQLiteArtifact {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SQLiteArtifact {
    /// py: line 299
    pub fn __repr__(&self) -> String {
        "SQLiteArtifact(checked=..., ast=..., sql=..., document=...)".to_owned()
    }
    /// `checked.plan` when it is a `ProjectSQLPlan`.
    pub fn plan(&self) -> Option<&ProjectSQLPlan> {
        match &self.checked.plan {
            PlanOr::ProjectSQLPlan(plan) => Some(plan),
            PlanOr::ProjectSQLPlanUnavailable(_) => None,
        }
    }
}

/// py: `_project/project_sqlite_emission.py:304`
#[derive(Debug)]
pub struct SQLiteEmission {
    pub status: String,
    pub diagnostics: Vec<std::sync::Arc<pietto_diag::errors::Diagnostic>>,
    pub artifact: Option<std::sync::Arc<crate::_project::project_sqlite_emission::SQLiteArtifact>>,
    pub blockers: Vec<std::sync::Arc<crate::_project::project_sql_emission_contract::Blocker>>,
    pub cli_errors: Vec<Arc<InputError>>,
    pub family: Option<String>,
}
impl PartialEq for SQLiteEmission {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SQLiteEmission {}
impl std::hash::Hash for SQLiteEmission {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl SQLiteEmission {
    /// py: line 314
    pub fn __repr__(&self) -> String {
        format!(
            "SQLiteEmission(status={}, artifact={})",
            pyvalue::repr::repr_str(&PyStr::from(self.status.as_str())),
            if self.artifact.is_some() {
                "present"
            } else {
                "none"
            }
        )
    }
}

/// py: `_project/project_sqlite_emission.py:321`
pub fn _key(span: &Span) -> (PyStr, i64, i64) {
    (
        span.path.as_deref().cloned().unwrap_or_default(),
        i64::from(span.line),
        i64::from(span.column),
    )
}

/// py: `_project/project_sqlite_emission.py:325`
pub fn _fold(name: &str) -> String {
    // ASCII only, as SQLite folds identifiers.
    name.chars().map(|c| c.to_ascii_lowercase()).collect()
}

/// py: `_project/project_sqlite_emission.py:345`: the connector's callee as written.
pub use crate::_project::project_duckdb_emission::_spelling;

/// py: `_project/project_sqlite_emission.py:350`
pub fn _ports(plan: &ProjectSQLPlan, source: &ProjectSQLSourceBinding) -> Vec<Arc<ProjectSQLPort>> {
    plan.source_ports
        .iter()
        .filter(|port| Arc::ptr_eq(&port.owner, &source.r#ref))
        .cloned()
        .collect()
}

/// py: `_project/project_sqlite_emission.py:354`
pub fn _type_name(port: &ProjectSQLPort) -> Option<String> {
    let logical = &port.field.evidence.resolved_type;
    (logical.kind == ProjectResolvedTypeKind::Builtin && has(STORAGES, &logical.name))
        .then(|| logical.name.clone())
}

/// py: `_project/project_sqlite_emission.py:361`: the logical type of a plan expression, when
/// it is a known builtin.
pub fn _tag(expression: &ProjectSQLExpression) -> Option<String> {
    let value_type = expression.value_type();
    (value_type.kind == ValueTypeKind::Known && value_type.resolved_type.kind == TypeKind::Builtin)
        .then(|| value_type.resolved_type.name.clone())
}

// Chronological order is byte order only under the canonical civil formats.
fn binary_collation(tag: Option<&str>) -> bool {
    matches!(tag, Some("Text" | "Date" | "Timestamp"))
}

/// The least bytes of one record of `ranges`, which names the token's place, its subject and
/// the place of its source.
const RANGE_BYTES: i64 = 200;

/// The AST's name of a function: a `sum` or `avg` of `Float` has its own checked form.
fn accumulator(function: String, argument: Option<&str>) -> String {
    match (function.as_str(), argument) {
        ("sum" | "avg", Some("Float")) => format!("float_{function}"),
        _ => function,
    }
}

fn member<'v>(value: &'v Value, key: &str) -> &'v Value {
    match value {
        Value::Object(items) => {
            &items
                .iter()
                .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
                .unwrap_or_else(|| panic!("KeyError: {key:?}"))
                .1
        }
        _ => panic!("TypeError: not a dict"),
    }
}

fn text(value: &Value) -> Option<&str> {
    match value {
        Value::Str(text) => text.as_str(),
        _ => None,
    }
}

/// `int(text)` of a contract-validated decimal string.
fn decimal(value: &Value) -> PyInt {
    let text = text(value).expect("a validated int_range bound");
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    PyInt::from_decimal(negative, digits).expect("a validated int_range bound")
}

/// py: `_project/project_sqlite_emission.py:379`: the representation table of the
/// specification for one logical type (`representation` is contract-validated).
pub fn _fits(name: Option<&str>, representation: &Value) -> bool {
    let storage = text(member(member(representation, "storage"), "kind"));
    let domain = member(representation, "domain");
    let kind = text(member(domain, "kind"));
    match name {
        Some("Int") => {
            storage == Some("sqlite_integer")
                && kind == Some("int_range")
                && contract::int_cmp(&PyInt::from(i64::MIN), &decimal(member(domain, "min")))
                    .is_le()
                && contract::int_cmp(&decimal(member(domain, "max")), &PyInt::from(MAX_INT)).is_le()
        }
        Some("Text") => {
            storage == Some("sqlite_text")
                && kind == Some("text")
                && _TEXT
                    .iter()
                    .all(|(key, value)| text(member(domain, key)) == Some(value))
        }
        Some("Bool") => (storage, kind) == (Some("sqlite_bool01"), Some("bool01")),
        Some("Bytes") => (storage, kind) == (Some("sqlite_blob"), Some("bytes")),
        Some("UUID") => (storage, kind) == (Some("sqlite_uuid_blob"), Some("uuid")),
        Some("Date") => (storage, kind) == (Some("sqlite_date_text"), Some("date")),
        Some("Timestamp") => {
            (storage, kind) == (Some("sqlite_timestamp_text_us"), Some("timestamp"))
        }
        Some("Float") => (storage, kind) == (Some("sqlite_real"), Some("finite_float")),
        _ => false,
    }
}

/// Python's AssertionError, AttributeError, LookupError, TypeError or ValueError over a plan
/// the adapter does not admit: the emitter, the verifier and rule 20 catch it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing;

/// What may raise [`Missing`].
pub type Got<T> = Result<T, Missing>;

fn ensure(condition: bool) -> Got<()> {
    if condition { Ok(()) } else { Err(Missing) }
}

/// Python's `id()` of a shared plan object.
fn id_of<T>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value).cast::<()>() as usize
}

/// The plan objects the statement's nodes render, numbered: a node's `subject` indexes this
/// table, one index per object (Python's `is`), so a fresh build over a copy of the table
/// equals the artifact's AST only when it renders the same objects.
pub type Subjects = IndexSet<SubjectObject>;

fn number(subjects: &mut Subjects, r#ref: &Arc<Ref>) -> Subject {
    subjects
        .insert_full(SubjectObject::ProjectSQLPlanRef(r#ref.clone()))
        .0
}

fn span_of(ast: &Ast, raw: NodeId) -> Span {
    ast.node(raw)
        .span()
        .cloned()
        .expect("a plan node names a node with a span")
}

fn expression_span(ast: &Ast, expression: &ProjectSQLExpression) -> Span {
    span_of(ast, expression.node())
}

/// `node.expression.value` of a node of `_LITERALS`: rule 3 owns the literal policy, so a
/// bind-safe literal is read as its value.
fn literal_of<'v>(ast: &'v Ast, node: &ProjectSQLExpression) -> Option<&'v LiteralValue> {
    match node {
        E::ProjectSQLLiteral(e) => Some(&ast.get(e.expression).value),
        E::ProjectSQLBoundLiteral(e) => Some(&ast.get(e.expression).value),
        _ => None,
    }
}

/// A Python `int` literal (not a `bool`) as i128; past i128 it is no admitted SQLite value.
fn int_literal(value: &LiteralValue) -> Option<i128> {
    match value {
        LiteralValue::Int(value) => value.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

fn subject_of(r#ref: &Ref) -> BlockerSubject {
    BlockerSubject::Positioned {
        kind: r#ref.kind.value().to_owned(),
        position: r#ref.position,
    }
}

/// py: `_project/project_sqlite_emission.py:370`
pub fn _function(ast: &Ast, aggregate: &ProjectSQLAggregate) -> Option<String> {
    let (call, fallback) = match &aggregate.source {
        Aggregate::ProjectAggregateExpressionAnalysis(source) => (
            source.call(ast),
            match &source.fact {
                Fact::ProjectAggregateResultFact(fact) => fact.function.clone(),
                Fact::ProjectAggregateLeafFact(fact) => fact.function.clone(),
            },
        ),
        Aggregate::ProjectJoinedAggregateOccurrence(source) => {
            (source.call, source.function_name.clone())
        }
    };
    let filtered = filtered_function(ast, Expr::CallExpr(call)).filter(|name| !name.is_empty());
    Some(filtered.unwrap_or(fallback))
}

/// `aggregate.source.call.span`: each aggregate source the plan holds has its call.
fn call_span(ast: &Ast, aggregate: &ProjectSQLAggregate) -> Span {
    ast.get(aggregate_call(ast, &aggregate.source)).span.clone()
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum WindowKey {
    Field(usize),
    Expression(Arc<Ref>),
}

struct Qualification<'a> {
    position: usize,
    reference: &'a Arc<Ref>,
    operator: &'static str,
    bound: &'a ProjectSQLExpression,
}

/// An admitted window. Keep computed keys distinct from fields, including
/// when a partition key is used to prove a one-sided sum.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct _Window {
    pub function: String,
    pub argument: Option<(Arc<Ref>, usize)>,
    pub count: Option<(Count<i64>, Arc<Ref>)>,
    pub default: Option<(LagDefault, Arc<Ref>)>,
    pub partitions: Vec<(Arc<Ref>, WindowKey)>,
    pub orders: Vec<(Arc<Ref>, WindowKey, bool)>,
    pub frame: Option<(String, Bound<i64>, Bound<i64>)>,
}
/// The default of a `lag` or `lead`: a literal, or a header parameter's position.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum LagDefault {
    Literal(Id<LiteralExpr>),
    Parameter(i64),
}
impl _Window {
    /// The header parameters that it reads.
    fn parameters(&self) -> impl Iterator<Item = i64> + '_ {
        let bounds = (self.frame.iter()).flat_map(|(_, start, end)| [&start.1, &end.1]);
        let default = (self.default.iter()).filter_map(|(default, _)| match default {
            LagDefault::Literal(_) => None,
            LagDefault::Parameter(parameter) => Some(*parameter),
        });
        (self.count.iter().map(|(count, _)| count))
            .chain(bounds.flatten())
            .filter_map(|count| count.parameter().copied())
            .chain(default)
    }
    /// py: line 421: the frame starts at UNBOUNDED PRECEDING and ends at CURRENT ROW or
    /// UNBOUNDED FOLLOWING, so it only grows.
    pub fn monotone(&self) -> bool {
        self.frame.as_ref().is_some_and(|(_, start, end)| {
            start.0 == "unbounded_preceding"
                && matches!(end.0.as_str(), "current_row" | "unbounded_following")
        })
    }

    /// A ROWS frame cannot accumulate more than its width plus the next row
    /// before evicting the previous one. A GROUPS or RANGE peer set has no
    /// such bound. Prove both signs even for a one-sided input.
    fn bounded_sum(&self, bounds: Bounds) -> bool {
        let Some((unit, start, end)) = &self.frame else {
            return false;
        };
        let offset = |(kind, offset): &Bound<i64>| match (kind.as_str(), offset) {
            ("current_row", _) => Some(0),
            ("offset_preceding", Some(Count::Static(n))) => Some(-i128::from(*n)),
            ("offset_following", Some(Count::Static(n))) => Some(i128::from(*n)),
            _ => None,
        };
        let (Some(first), Some(last)) = (offset(start), offset(end)) else {
            return false;
        };
        let rows = last - first + 2;
        unit == "rows"
            && first <= last
            && ranges::inside(&ranges::combine("*", &[bounds, (rows, rows)]))
    }
}

/// py: `_project/project_sqlite_emission.py:430`
pub fn _window_site(ast: &Ast, window: &ProjectSQLWindow) -> Option<Span> {
    match &window.source {
        WindowSource::ProjectModuleWindowOutputFact(fact) => Some(ast.get(fact.item).span.clone()),
        _ => None,
    }
}

/// What a plan ref carries in the end (`_View.end`): a numbered source field, as the ref its
/// reads end at, a group key or an aggregate.
#[derive(Clone)]
pub enum End {
    Field(Arc<Ref>),
    Key(Arc<ProjectSQLGroupKey>),
    Aggregate(Arc<ProjectSQLAggregate>),
}
impl End {
    /// Python's `id()`.
    fn id(&self) -> usize {
        match self {
            Self::Field(r#ref) => id_of(r#ref),
            Self::Key(key) => id_of(key),
            Self::Aggregate(aggregate) => id_of(aggregate),
        }
    }
}

/// A node `_View.planned` counts: an expression, an aggregate or a window the statement
/// renders, or a leaf (a column, a group key, a window's column, or a value no rule admits).
enum Counted {
    Expression(ProjectSQLExpression),
    Aggregate(Arc<ProjectSQLAggregate>),
    Window(Arc<ProjectSQLWindow>),
    Key(IntKey),
    Leaf,
}

fn counted(end: Option<End>) -> Counted {
    match end {
        Some(End::Aggregate(aggregate)) => Counted::Aggregate(aggregate),
        _ => Counted::Leaf,
    }
}

/// py: `_project/project_sqlite_emission.py:154` (`_JOINS`): the JOINs rule 5a admits, with
/// the rows the plan keeps for each.
pub fn _join(kind: AuthoredJoinKind) -> Option<(&'static str, ProjectSQLJoinRows)> {
    match kind {
        AuthoredJoinKind::Inner => Some(("INNER", ProjectSQLJoinRows::MatchedPairs)),
        AuthoredJoinKind::Left => Some(("LEFT", ProjectSQLJoinRows::LeftPreserved)),
        AuthoredJoinKind::Right => Some(("RIGHT", ProjectSQLJoinRows::RightPreserved)),
        AuthoredJoinKind::Full => Some(("FULL", ProjectSQLJoinRows::BothPreserved)),
        AuthoredJoinKind::Cross => Some(("CROSS", ProjectSQLJoinRows::CartesianPairs)),
        _ => None,
    }
}

fn has(table: &[(&str, &str)], key: &str) -> bool {
    table.iter().any(|(name, _)| *name == key)
}

fn lookup<'t>(table: &'t [(&str, &'t str)], key: &str) -> Option<&'t str> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

fn types_of(table: &'static [(&str, &[&str])], key: &str) -> Option<&'static [&'static str]> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, types)| *types)
}

/// py: `_project/project_sqlite_emission.py:434`: the plan seen as one SQLite statement: what
/// each port carries, and the source field, group key or aggregate it ends at.
///
/// The statement's inputs are its one source, or the source each JOIN input reads, in input
/// order, which is alias order. Their fields are numbered together, input after input:
/// `ports` holds each one's source port, `places` its (input, field) pair and `ends` the plan
/// ref that a read of it ends at, the source port or, after a JOIN, the input's match port,
/// which tells the inputs of a self-join apart.
pub struct _View<'a> {
    pub ast: &'a Ast,
    pub plan: &'a ProjectSQLPlan,
    pub refs: IndexMap<Arc<Ref>, (ProjectSQLExpression, Arc<ProjectSQLPort>)>,
    pub carried: HashMap<Arc<Ref>, Arc<Ref>>,
    pub joins: Vec<Arc<ProjectSQLJoin>>,
    pub join_inputs: HashMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    pub leading: Vec<Input>,
    /// The FROM and JOIN inputs, then the source each admitted `any(...)` reads with EXISTS.
    pub inputs: Vec<Input>,
    /// How many of `inputs` are FROM and JOIN inputs.
    pub outer: usize,
    /// The selected relation reads a staged JOIN (`inputs::joined_path`).
    pub staged: bool,
    /// The alias of each admitted `any(...)`'s input, by its expression block use.
    pub uses: HashMap<Arc<Ref>, usize>,
    pub ports: Vec<Arc<ProjectSQLPort>>,
    pub places: Vec<(i64, i64)>,
    pub ends: Vec<Arc<Ref>>,
    pub index: HashMap<Arc<Ref>, usize>,
    pub positions: HashMap<(i64, i64), usize>,
    pub projections: HashMap<Arc<Ref>, Arc<ProjectSQLProjection>>,
    pub grouped: HashMap<Arc<Ref>, Arc<ProjectSQLAggregateProjection>>,
    pub group_keys: HashMap<Arc<Ref>, Arc<ProjectSQLGroupKey>>,
    pub aggregates: HashMap<Arc<Ref>, Arc<ProjectSQLAggregate>>,
    pub order_uses: HashMap<Arc<Ref>, Arc<ProjectSQLOrderUse>>,
    pub windowed: HashMap<Arc<Ref>, Arc<ProjectSQLWindowProjection>>,
    pub windows: HashMap<Arc<Ref>, Arc<ProjectSQLWindow>>,
    pub aggregated: bool,
    pub selected: HashSet<usize>,
    pub negated: HashSet<usize>,
}

impl<'a> _View<'a> {
    /// py: line 445
    pub fn new(ast: &'a Ast, plan: &'a ProjectSQLPlan) -> Self {
        let mut carried: HashMap<Arc<Ref>, Arc<Ref>> = HashMap::new();
        for port in &plan.input_ports {
            if let Some(producer) = &port.producer_port {
                carried.insert(port.r#ref.clone(), producer.clone());
            }
        }
        for port in &plan.stage_ports {
            carried.insert(port.r#ref.clone(), port.source.clone());
        }
        for port in &plan.result_ports {
            carried.insert(port.r#ref.clone(), port.source.clone());
        }
        // A staged JOIN's tables and queries rename fields: each output carries its field.
        let root = plan.bindings.definitions.last().map(|d| d.r#ref.clone());
        let staged = inputs::joined_path(plan).is_some();
        for projection in &plan.projections {
            let renamed = match plan
                .expressions
                .get(projection.expression.position as usize)
            {
                Some(E::ProjectSQLJoinedReference(e)) => Some(&e.port),
                Some(E::ProjectSQLReference(e)) => Some(&e.port),
                _ => None,
            }
            .filter(|_| {
                staged
                    && plan
                        .blocks
                        .get(projection.block.position as usize)
                        .is_some_and(|b| Some(&b.definition) != root.as_ref())
            });
            if let Some(port) = &projection.source_port {
                carried.insert(projection.r#ref.clone(), port.clone());
                carried.insert(projection.export.clone(), port.clone());
            } else if let Some(port) = renamed {
                carried.insert(projection.export.clone(), port.clone());
            } else if !plan.distincts.is_empty()
                && let E::ProjectSQLJoinedReference(field) =
                    &plan.expressions[projection.expression.position as usize]
            {
                // DISTINCT ordering reads the projected result. The joined
                // reference identifies its occurrence even in a self-join.
                carried.insert(projection.r#ref.clone(), field.port.clone());
            }
        }
        for projection in &plan.aggregate_projections {
            carried.insert(projection.r#ref.clone(), projection.input.clone());
        }
        for port in &plan.join_ports {
            if port.kind == ProjectSQLJoinPortKind::Output {
                carried.insert(port.r#ref.clone(), port.source.clone());
            }
        }
        let mut joins = plan.joins.clone();
        joins.sort_by_key(|join| join.position);
        let join_inputs: HashMap<_, _> = (plan.join_inputs.iter())
            .map(|item| (item.r#ref.clone(), item.clone()))
            .collect();
        let found = Self::_inputs(plan, &joins, &join_inputs);
        // The leading inputs that read a source; rule 5a reads their fields when a later
        // input does not, and the statement has no inputs then.
        let leading: Vec<_> = found.iter().map(|(source, _)| source.clone()).collect();
        let mut inputs = if leading.len() == joins.len() + 1 {
            leading.clone()
        } else {
            Vec::new()
        };
        let outer = inputs.len();
        let (mut ports, mut places, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        for (alias, (source, source_ends)) in found.iter().enumerate() {
            let source_ports = source.ports(plan);
            assert_eq!(source_ends.len(), source_ports.len(), "zip(strict=True)");
            for (field, (end, port)) in source_ends.iter().zip(source_ports).enumerate() {
                ports.push(port);
                places.push((alias as i64, field as i64));
                ends.push(end.clone());
            }
        }
        // Each `any(...)` of the selected relation's WHERE or SELECT that reads a source gets an
        // input of its own, which its EXISTS alone reads by field position.
        let mut uses = HashMap::new();
        for read in plan.expression_block_uses.iter().filter(|_| outer > 0) {
            let reads: Vec<_> = (plan.expressions.iter())
                .filter_map(|e| match e {
                    E::ProjectSQLAny(any) if Arc::ptr_eq(&any.r#use, &read.r#ref) => Some(any),
                    _ => None,
                })
                .collect();
            let source = plan
                .sources
                .iter()
                .find(|s| Arc::ptr_eq(&s.r#ref, &read.producer));
            let (Some(source), [any]) = (source, reads.as_slice()) else {
                continue;
            };
            if !(plan.bindings.definitions.last())
                .is_some_and(|d| Arc::ptr_eq(&d.r#ref, &read.consumer))
                || !matches!(any.site.role().value(), "where" | "select")
            {
                continue;
            }
            let input = Input::Table(source.clone());
            let alias = inputs.len();
            for (field, port) in input.ports(plan).into_iter().enumerate() {
                ports.push(port);
                places.push((alias as i64, field as i64));
            }
            uses.insert(read.r#ref.clone(), alias);
            inputs.push(input);
        }
        let index: HashMap<_, _> = ends
            .iter()
            .enumerate()
            .map(|(k, end)| (end.clone(), k))
            .collect();
        let positions = places
            .iter()
            .enumerate()
            .map(|(k, place)| (*place, k))
            .collect();
        // A later JOIN's left input is the joined rows so far: its match ports carry the
        // earlier JOIN's outputs.
        for port in &plan.join_ports {
            if port.kind == ProjectSQLJoinPortKind::Match && !index.contains_key(&port.r#ref) {
                carried.insert(port.r#ref.clone(), port.source.clone());
            }
        }
        let mut view = Self {
            ast,
            plan,
            refs: reference_source_ports(plan),
            carried,
            joins,
            join_inputs,
            leading,
            inputs,
            outer,
            staged,
            uses,
            ports,
            places,
            ends,
            index,
            positions,
            projections: (plan.projections.iter())
                .map(|p| (p.export.clone(), p.clone()))
                .collect(),
            grouped: (plan.aggregate_projections.iter())
                .map(|p| (p.export.clone(), p.clone()))
                .collect(),
            group_keys: (plan.group_keys.iter())
                .map(|k| (k.r#ref.clone(), k.clone()))
                .collect(),
            aggregates: (plan.aggregates.iter())
                .map(|a| (a.r#ref.clone(), a.clone()))
                .collect(),
            order_uses: (plan.order_uses.iter())
                .map(|u| (u.r#ref.clone(), u.clone()))
                .collect(),
            windowed: (plan.window_projections.iter())
                .map(|p| (p.export.clone(), p.clone()))
                .collect(),
            windows: plan
                .windows
                .iter()
                .map(|w| (w.r#ref.clone(), w.clone()))
                .collect(),
            aggregated: !plan.aggregations.is_empty(),
            selected: HashSet::new(),
            negated: HashSet::new(),
        };
        view.selected = (plan.aggregate_projections.iter())
            .filter_map(|p| view.end(&p.input).map(|end| end.id()))
            .collect();
        // Each literal right after a unary `-`, which may be 2**63 (rule 9).
        view.negated = (plan.expressions.iter())
            .filter_map(|e| match e {
                E::ProjectSQLUnary(e) if ast.get(e.expression).operator == "-" => {
                    Some(id_of(view.expression(&e.operand).r#ref()))
                }
                _ => None,
            })
            .collect();
        view
    }

    /// py: line 515: each input's source binding and the refs its fields end at, in alias
    /// order, up to the first input that reads no source of the plan or whose match ports are
    /// not the source's fields in order (rule 5a).
    pub fn _inputs(
        plan: &ProjectSQLPlan,
        joins: &[Arc<ProjectSQLJoin>],
        join_inputs: &HashMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    ) -> Vec<(Input, Vec<Arc<Ref>>)> {
        let refs = |source: &Input| -> Vec<Arc<Ref>> {
            source
                .ports(plan)
                .iter()
                .map(|port| port.r#ref.clone())
                .collect()
        };
        let inputs: Vec<_> = plan
            .sources
            .iter()
            .cloned()
            .map(Input::Table)
            .chain(plan.values_bodies.iter().cloned().map(Input::Values))
            .collect();
        if joins.is_empty() {
            // A source that only `any(...)` reads is no FROM input.
            let read: Vec<_> = (inputs.iter())
                .filter(|source| {
                    !(plan.expression_block_uses.iter())
                        .any(|u| Arc::ptr_eq(&u.producer, source.id()))
                        || (plan.input_uses.iter()).any(|u| Arc::ptr_eq(&u.producer, source.id()))
                })
                .collect();
            return match read.as_slice() {
                [source] => vec![((*source).clone(), refs(source))],
                _ => Vec::new(),
            };
        }
        let sources: HashMap<_, _> = inputs
            .into_iter()
            .map(|source| (source.id().clone(), source))
            .collect();
        let matches: HashMap<_, _> = (plan.join_ports.iter())
            .map(|port| (port.r#ref.clone(), port.clone()))
            .collect();
        let mut found = Vec::new();
        for (position, join) in joins.iter().enumerate() {
            let items = [
                join_inputs.get(&join.inputs.0),
                join_inputs.get(&join.inputs.1),
            ];
            for item in &items[usize::from(position != 0)..] {
                let source =
                    item.and_then(|item| item.producer.as_ref().and_then(|p| sources.get(p)));
                let (Some(item), Some(source)) = (item, source) else {
                    return found;
                };
                let read: Vec<Option<&Arc<Ref>>> = (item.ports.iter())
                    .map(|r#ref| matches.get(r#ref).map(|port| &port.source))
                    .collect();
                let fields = refs(source);
                if read.len() != fields.len()
                    || read
                        .iter()
                        .zip(&fields)
                        .any(|(r, f)| r.is_none_or(|r| !Arc::ptr_eq(r, f)))
                {
                    return found;
                }
                found.push((source.clone(), item.ports.clone()));
            }
        }
        found
    }

    /// py: line 544: the column of the field numbered `position`.
    pub fn column(&self, position: usize, subject: Subject) -> Arc<SQLiteColumn> {
        let (alias, field) = self.places[position];
        Arc::new(SQLiteColumn {
            field,
            subject,
            input: alias,
        })
    }

    /// Rule 5a joins the rows so far and one more source read.
    pub fn join_admitted(&self, join: &ProjectSQLJoin, position: usize) -> bool {
        if self.leading.len() < position + 2 {
            return false;
        }
        let Some(left) = self.join_inputs.get(&join.inputs.0) else {
            return false;
        };
        let Some((_, rows)) = _join(join.kind) else {
            return false;
        };
        if join.rows != rows
            || !join.equalities.is_empty()
            || left.predecessor.is_none() != (position == 0)
            || (position > 0
                && !left
                    .predecessor
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &self.joins[position - 1].r#ref)))
        {
            return false;
        }
        if join.kind == AuthoredJoinKind::Cross {
            return join.on.is_none() && join.site.is_none();
        }
        // The plan writes a relationship call out as its body's comparisons.
        let (Some(on), Some(_)) = (&join.on, &join.site) else {
            return false;
        };
        self.on_admitted(self.expression(on), position + 1)
    }

    /// A logical combination of same-type comparisons, each between one field of the
    /// input `alias` and one of an earlier input.
    pub fn on_admitted(&self, node: &ProjectSQLExpression, alias: usize) -> bool {
        match node {
            E::ProjectSQLBinary(e) => {
                has(LOGICAL, &self.ast.get(e.expression).operator)
                    && self
                        .children(node)
                        .iter()
                        .all(|child| self.on_admitted(child, alias))
            }
            E::ProjectSQLComparison(_) | E::ProjectSQLScalarCall(_) => {
                let comparison = match node {
                    E::ProjectSQLComparison(e) => {
                        has(OPERATORS, &self.ast.get(e.expression).operator)
                    }
                    _ => matches!(self.scalar(node), Some(("same_value", _))),
                };
                let operands = self.children(node);
                let fields: Vec<usize> = (operands.iter())
                    .filter_map(|operand| match operand {
                        E::ProjectSQLMatchReference(o) => self.field(&o.port),
                        _ => None,
                    })
                    .collect();
                if !comparison || fields.len() != 2 || operands.len() != 2 {
                    return false;
                }
                let types: BTreeSet<Option<String>> =
                    fields.iter().map(|f| _type_name(&self.ports[*f])).collect();
                let mut aliases: Vec<i64> = fields.iter().map(|f| self.places[*f].0).collect();
                aliases.sort_unstable();
                types.len() == 1
                    && types
                        .iter()
                        .all(|t| t.as_deref().is_some_and(|t| KEYS.contains(&t)))
                    && _tag(operands[0]) == _tag(operands[1])
                    && aliases[0] < aliases[1]
                    && aliases[1] == alias as i64
            }
            _ => false,
        }
    }

    /// py: line 602: the predicate of the `where` or of the `having`, else None.
    pub fn filter(&self, role: &str) -> Option<&ProjectSQLExpression> {
        let found: Vec<_> = (self.plan.filters.iter())
            .filter(|f| filter_role(&f.site) == role)
            .collect();
        match found.as_slice() {
            [only] => Some(self.expression(&only.predicate)),
            _ => None,
        }
    }

    /// py: line 611: the source port, group key or aggregate that `ref` carries, else None.
    fn origin<'v>(&'v self, r#ref: &'v Arc<Ref>) -> &'v Arc<Ref> {
        let mut r#ref = r#ref;
        let mut seen: HashSet<usize> = HashSet::new();
        while let Some(next) = self.carried.get(r#ref) {
            if !seen.insert(id_of(r#ref)) {
                break;
            }
            r#ref = next;
        }
        r#ref
    }

    pub fn end(&self, r#ref: &Arc<Ref>) -> Option<End> {
        let r#ref = self.origin(r#ref);
        if self.index.contains_key(r#ref) {
            return Some(End::Field(r#ref.clone()));
        }
        if let Some(key) = self.group_keys.get(r#ref) {
            return Some(End::Key(key.clone()));
        }
        self.aggregates
            .get(r#ref)
            .map(|a| End::Aggregate(a.clone()))
    }

    /// py: line 621
    pub fn field(&self, r#ref: &Arc<Ref>) -> Option<usize> {
        match self.end(r#ref) {
            Some(End::Field(found)) => self.index.get(&found).copied(),
            _ => None,
        }
    }

    /// py: line 625: the source field that `expression` reads directly, else None.
    pub fn direct(&self, expression: &ProjectSQLExpression) -> Option<usize> {
        match expression {
            E::ProjectSQLJoinedReference(e) => self.field(&e.port),
            E::ProjectSQLMatchReference(e) => self.field(&e.port),
            E::ProjectSQLAnyReference(e) => match (&e.r#use, e.position, &e.port) {
                (Some(read), Some(position), _) => {
                    let alias = *self.uses.get(read)? as i64;
                    self.positions.get(&(alias, position)).copied()
                }
                (None, None, Some(port)) => self.field(port),
                _ => None,
            },
            E::ProjectSQLReference(e) => self
                .refs
                .get(&e.r#ref)
                .and_then(|(_, port)| self.index.get(&port.r#ref).copied())
                .or_else(|| {
                    self.field(&e.port).filter(|&i| {
                        self.staged
                            || matches!(
                                self.inputs.get(self.places[i].0 as usize),
                                Some(Input::Values(_))
                            )
                    })
                }),
            _ => None,
        }
    }

    /// py: line 637
    /// shortcut: a verified plan's expression refs resolve, so a miss panics here where
    /// Python raises an IndexError; upgrade if an unverified plan ever reaches the adapter.
    pub fn expression(&self, r#ref: &Ref) -> &'a ProjectSQLExpression {
        &self.plan.expressions[usize::try_from(r#ref.position).expect("a position")]
    }

    /// py: line 640
    pub fn children(&self, node: &ProjectSQLExpression) -> Vec<&'a ProjectSQLExpression> {
        match node {
            E::ProjectSQLComparison(e) => vec![self.expression(&e.left), self.expression(&e.right)],
            E::ProjectSQLBetween(e) => vec![
                self.expression(&e.value),
                self.expression(&e.lower),
                self.expression(&e.upper),
            ],
            E::ProjectSQLMembership(e) => std::iter::once(&e.value)
                .chain(&e.options)
                .map(|r| self.expression(r))
                .collect(),
            E::ProjectSQLConditional(e) => vec![
                self.expression(&e.condition),
                self.expression(&e.when_true),
                self.expression(&e.when_false),
            ],
            E::ProjectSQLBinary(e) => vec![self.expression(&e.left), self.expression(&e.right)],
            E::ProjectSQLUnary(e) => vec![self.expression(&e.operand)],
            E::ProjectSQLCast(e) => vec![self.expression(&e.value)],
            E::ProjectSQLIsNull(e) => vec![self.expression(&e.value)],
            E::ProjectSQLScalarCall(e) => e.arguments.iter().map(|a| self.expression(a)).collect(),
            E::ProjectSQLAny(e) => vec![self.expression(&e.predicate)],
            _ => Vec::new(),
        }
    }

    /// The levels of an `and`, an `or` or a range before `right`, its right operand or upper
    /// bound, which may hold a checked operation.
    fn guarded(&self, right: &ProjectSQLExpression) -> usize {
        let mut pending = vec![right];
        while let Some(node) = pending.pop() {
            if levels(self.scalar(node).map(|(function, _)| function)) > 1 {
                return GUARDED;
            }
            pending.extend(self.children(node));
        }
        1
    }

    /// The integer operation that needs a range proof.
    pub fn arithmetic(&self, node: &ProjectSQLExpression) -> Option<String> {
        if _tag(node).as_deref() != Some("Int") {
            return None;
        }
        match node {
            E::ProjectSQLBinary(e) => {
                let operator = &self.ast.get(e.expression).operator;
                ARITHMETIC
                    .contains(&operator.as_str())
                    .then(|| operator.clone())
            }
            E::ProjectSQLUnary(e) => {
                (self.ast.get(e.expression).operator == "-").then(|| "-".to_owned())
            }
            E::ProjectSQLScalarCall(e)
                if e.callee_symbol.name == "abs" && e.arguments.len() == 1 =>
            {
                Some("abs".to_owned())
            }
            _ => None,
        }
    }

    /// The possible non-NULL result branches of an Int scalar. A predicate
    /// selects a branch but never contributes an integer value.
    fn branches(&self, node: &ProjectSQLExpression) -> Option<Vec<&'a ProjectSQLExpression>> {
        let mut values = self.children(node);
        match self.scalar(node)?.0 {
            "conditional" => {
                values.remove(0);
            }
            "nullif" => values.truncate(1),
            "coalesce" | "positive" => {}
            _ => return None,
        }
        values.retain(|arg| !matches!(literal_of(self.ast, arg), Some(LiteralValue::None)));
        (!values.is_empty()).then_some(values)
    }

    /// Every non-NULL integer operand must have a range derivable from
    /// literals, the source domains or a bounded operation.
    pub fn operand(&self, node: &ProjectSQLExpression) -> bool {
        _tag(node).as_deref() == Some("Int")
            && (self.direct(node).is_some()
                || literal_of(self.ast, node).is_some()
                || self.arithmetic(node).is_some()
                || matches!(self.scalar(node), Some(("sign" | "len", _)))
                || self
                    .branches(node)
                    .is_some_and(|values| values.iter().all(|v| self.operand(v))))
    }

    /// The compiler has checked the signature. Preserve a single storage
    /// class even through NULL branches and decline implicit numeric widening.
    fn scalar<'n>(&self, node: &'n ProjectSQLExpression) -> Option<(&'n str, bool)> {
        let tag = _tag(node)?;
        let output = tag.as_str();
        let function = match node {
            E::ProjectSQLComparison(e) => match self.ast.get(e.expression).operator.as_str() {
                "like" => "like",
                "not like" => "not like",
                _ => return None,
            },
            E::ProjectSQLConditional(_) => "conditional",
            E::ProjectSQLBinary(e) if output == "Float" => {
                let operator = &self.ast.get(e.expression).operator;
                ARITHMETIC.iter().find(|op| *op == operator)?
            }
            E::ProjectSQLCast(_) if output == "Float" => "cast_float",
            E::ProjectSQLCast(_) if output == "Text" => "cast_text",
            E::ProjectSQLUnary(e) => match self.ast.get(e.expression).operator.as_str() {
                "-" if output == "Float" => "negative_float",
                "+" if matches!(output, "Float" | "Int") => "positive",
                _ => return None,
            },
            E::ProjectSQLScalarCall(c) if output == "Float" && c.callee_symbol.name == "abs" => {
                "abs_float"
            }
            E::ProjectSQLScalarCall(c) => c.callee_symbol.name.as_str(),
            _ => return None,
        };
        let args = self.children(node);
        if let [arg] = args.as_slice() {
            let input = _tag(arg);
            let timestamp = input.as_deref() == Some("Timestamp");
            let calendar = timestamp || input.as_deref() == Some("Date");
            match (function, output) {
                // A None takes the type the call asks for, and no field to read a part of.
                _ if calendar && matches!(literal_of(self.ast, arg), Some(LiteralValue::None)) => {
                    return None;
                }
                ("date_of", "Date") if timestamp => return Some((function, true)),
                ("year" | "month" | "day", "Int") if calendar => return Some((function, false)),
                ("hour" | "minute", "Int") if timestamp => return Some((function, false)),
                _ => {}
            }
        }
        if !TYPES.contains(&output) || !scalar_arity(function, args.len()) {
            return None;
        }
        let has_type = |arg: &ProjectSQLExpression, expected: &str| {
            matches!(literal_of(self.ast, arg), Some(LiteralValue::None))
                || _tag(arg).as_deref() == Some(expected)
        };
        let all = |name: &str| args.iter().all(|arg| has_type(arg, name));
        let holds = match function {
            "positive" | "negative_float" | "abs_float" => _tag(args[0]).as_deref() == Some(output),
            "+" | "-" | "*" | "/" => (args.iter()).all(|arg| _tag(arg).as_deref() == Some("Float")),
            "cast_text" | "cast_float" | "sign" => _tag(args[0]).as_deref() == Some("Int"),
            "conditional" => {
                has_type(args[0], "Bool") && args[1..].iter().all(|arg| has_type(arg, output))
            }
            "coalesce" | "nullif" => all(output),
            "same_value" => {
                let operand = _tag(args[0])?;
                // As `==` compares them: BLOBs between two fields.
                let admitted = KEYS.contains(&operand.as_str())
                    || matches!(operand.as_str(), "Bytes" | "UUID")
                        && args.iter().all(|arg| self.direct(arg).is_some());
                return (output == "Bool" && admitted && _tag(args[1]).as_ref() == Some(&operand))
                    .then_some((function, binary_collation(Some(&operand))));
            }
            "contains" | "starts_with" | "ends_with" => output == "Bool" && all("Text"),
            "like" | "not like" => {
                output == "Bool"
                    && _tag(args[0]).as_deref() == Some("Text")
                    && literal_of(self.ast, args[1])
                        .and_then(glob_pattern)
                        .is_some()
            }
            // Only repeat a field, literal or parameter, never a nested call.
            "lpad" => {
                output == "Text"
                    && _tag(args[0]).as_deref() == Some("Text")
                    && (self.direct(args[0]).is_some()
                        || literal_of(self.ast, args[0]).is_some()
                        || matches!(args[0], E::ProjectSQLParameterRead(_)))
                    && padding(
                        literal_of(self.ast, args[1])?,
                        literal_of(self.ast, args[2])?,
                    )
                    .is_some()
            }
            "len" => output == "Int" && all("Text"),
            "substr" => {
                output == "Text"
                    && has_type(args[0], "Text")
                    && args[1..]
                        .iter()
                        .all(|arg| _tag(arg).as_deref() == Some("Int"))
            }
            // The SQL repeats such a replacement, so it holds no other one.
            "replace" if self.null_replacement(node) => {
                let mut pending = vec![args[2]];
                while let Some(part) = pending.pop() {
                    if self.null_replacement(part) {
                        return None;
                    }
                    pending.extend(self.children(part));
                }
                return (output == "Text" && all("Text")).then_some(("replace_null", true));
            }
            "trim" | "lower" | "upper" | "replace" | "concat" => output == "Text" && all("Text"),
            _ => false,
        };
        holds.then_some((function, output == "Text"))
    }

    /// Whether `node` is a `replace` whose replacement may be NULL and whose search text may be
    /// empty, for which SQLite's REPLACE returns the text instead of NULL.
    fn null_replacement(&self, node: &ProjectSQLExpression) -> bool {
        matches!(node, E::ProjectSQLScalarCall(call) if call.callee_symbol.name == "replace")
            && matches!(self.children(node).as_slice(), [_, search, replacement]
                if replacement.value_type().nullability != EffectiveNullability::NonNull
                    && !matches!(literal_of(self.ast, search),
                        Some(LiteralValue::Str(text)) if !text.is_empty()))
    }

    /// py: line 676: rule 9 at one node of a `select`, `where` or aggregate argument.
    pub fn admitted(&self, node: &ProjectSQLExpression) -> bool {
        if _tag(node).as_deref() == Some("UUID") {
            return matches!(node.site().role().value(), "select" | "where")
                && (self.direct(node).is_some() || matches!(node, E::ProjectSQLParameterRead(_)));
        }
        match node {
            E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLAnyReference(_) => {
                return self.direct(node).is_some();
            }
            E::ProjectSQLAny(e) => return self.uses.contains_key(&e.r#use),
            // A `having` or composed output read of a group key or aggregate; rules 10 and 11
            // own which aggregates and outputs.
            E::ProjectSQLResultReference(e) => {
                return matches!(self.end(&e.port), Some(End::Key(_) | End::Aggregate(_)));
            }
            _ => {}
        }
        if let Some(value) = literal_of(self.ast, node) {
            let negated = self.negated.contains(&id_of(node.r#ref()));
            return literal_text(value, negated).is_some();
        }
        if self.arithmetic(node).is_some() {
            return _tag(node).as_deref() == Some("Int")
                && self
                    .children(node)
                    .into_iter()
                    .all(|child| self.operand(child));
        }
        match node {
            E::ProjectSQLComparison(e) => {
                let children = self.children(node);
                let operator = self.ast.get(e.expression).operator.as_str();
                if matches!(operator, "like" | "not like") {
                    return self.scalar(node).is_some();
                }
                let tag = self.compared(&children);
                has(OPERATORS, operator)
                    && tag.is_some()
                    && match tag.as_deref() {
                        Some("Bytes") => {
                            matches!(operator, "==" | "!=")
                                && children.iter().all(|child| self.direct(child).is_some())
                        }
                        Some("UUID") => matches!(operator, "==" | "!="),
                        _ => true,
                    }
            }
            E::ProjectSQLBetween(_) | E::ProjectSQLMembership(_) => self
                .tested(&self.children(node))
                .is_some_and(|tag| KEYS.contains(&tag.as_str())),
            E::ProjectSQLBinary(e) => {
                has(LOGICAL, &self.ast.get(e.expression).operator) || self.scalar(node).is_some()
            }
            E::ProjectSQLScalarCall(_) | E::ProjectSQLConditional(_) | E::ProjectSQLCast(_) => {
                self.scalar(node).is_some()
            }
            E::ProjectSQLUnary(e) => {
                self.ast.get(e.expression).operator == "not" || self.scalar(node).is_some()
            }
            E::ProjectSQLParameterRead(_) | E::ProjectSQLIsNull(_) => true,
            _ => false,
        }
    }

    /// The type `operands` compare as: one type, where a `Text` literal beside a `Date` or
    /// `Timestamp` compares as the value it spells.
    pub fn compared(&self, operands: &[&ProjectSQLExpression]) -> Option<String> {
        let civil = (operands.iter())
            .filter_map(|operand| _tag(operand))
            .find(|tag| matches!(tag.as_str(), "Date" | "Timestamp"));
        let mut found: Option<String> = None;
        for operand in operands {
            let tag = match (&civil, literal_of(self.ast, operand)) {
                (Some(civil), Some(LiteralValue::Str(text)))
                    if _temporal(civil, text).is_some() =>
                {
                    civil.clone()
                }
                _ => _tag(operand)?,
            };
            if *found.get_or_insert_with(|| tag.clone()) != tag {
                return None;
            }
        }
        found
    }

    /// The type a range or membership test compares its value and its options other than `None`
    /// as, when it has one such option.
    fn tested(&self, children: &[&ProjectSQLExpression]) -> Option<String> {
        let typed: Vec<_> = (children.iter().enumerate())
            .filter(|(k, child)| {
                *k == 0 || !matches!(literal_of(self.ast, child), Some(LiteralValue::None))
            })
            .map(|(_, child)| *child)
            .collect();
        (typed.len() > 1).then(|| self.compared(&typed)).flatten()
    }

    /// The plan has already proved row equivalence. SQLite implements it over the
    /// full ordered visible row of direct fields, including repeated projections.
    fn distinct_fields(&self) -> bool {
        let plan = self.plan;
        let [distinct] = plan.distincts.as_slice() else {
            return false;
        };
        !self.aggregated
            && plan.windows.is_empty()
            && !plan.exports.is_empty()
            && plan.quotient_fields.len() == plan.exports.len()
            && plan
                .quotient_fields
                .iter()
                .zip(&plan.exports)
                .all(|(field, export)| {
                    Arc::ptr_eq(&field.distinct, &distinct.r#ref)
                        && Arc::ptr_eq(&field.canonical, export)
                        && _type_name(export).is_some_and(|tag| TYPES.contains(&tag.as_str()))
                        && self
                            .projections
                            .get(&export.r#ref)
                            .and_then(|p| self.direct(self.expression(&p.expression)))
                            .is_some()
                })
    }

    /// py: line 712: the source port, group key or aggregate one `order by` item reads.
    fn window_position(&self, item: &ProjectSQLOrderItem) -> Option<usize> {
        let [read] = item.uses.as_slice() else {
            return None;
        };
        let [port] = self.order_uses.get(read)?.ports.as_slice() else {
            return None;
        };
        let expression = self
            .plan
            .order_expressions
            .get(item.expression.position as usize)?;
        if !expression.operands.is_empty()
            || self
                .plan
                .hidden_order_requirements
                .iter()
                .any(|h| h.item == item.r#ref)
        {
            return None;
        }
        self.selected_window(port)
    }

    fn selected_window(&self, port: &Arc<Ref>) -> Option<usize> {
        let origin = self.origin(port);
        let mut positions = self
            .plan
            .exports
            .iter()
            .enumerate()
            .filter_map(|(i, export)| {
                let w = self.windowed.get(&export.r#ref)?;
                (*origin == w.r#ref || *origin == w.window || *origin == w.export).then_some(i)
            });
        let position = positions.next()?;
        positions.next().is_none().then_some(position)
    }

    fn qualification(&self) -> Option<Qualification<'_>> {
        let E::ProjectSQLComparison(c) = self.filter("qualify")? else {
            return None;
        };
        let left = self.expression(&c.left);
        let right = self.expression(&c.right);
        if _tag(left).as_deref() != Some("Int") || _tag(right).as_deref() != Some("Int") {
            return None;
        }
        let op = lookup(OPERATORS, &self.ast.get(c.expression).operator)?;
        let (window, operator, bound) = match (left, right) {
            (E::ProjectSQLWindowReference(w), value) => (w, op, value),
            (value, E::ProjectSQLWindowReference(w)) => (
                w,
                match op {
                    "<" => ">",
                    "<=" => ">=",
                    ">" => "<",
                    ">=" => "<=",
                    _ => op,
                },
                value,
            ),
            _ => return None,
        };
        if !matches!(bound, E::ProjectSQLParameterRead(_))
            && !matches!(literal_of(self.ast, bound), Some(LiteralValue::Int(_)))
        {
            return None;
        }
        Some(Qualification {
            position: self.selected_window(&window.port)?,
            reference: &window.r#ref,
            operator,
            bound,
        })
    }

    // QUALIFY runs outside the projection. No hidden column or alias can
    // stand in for an input field that has several output occurrences.
    fn ordered_position(&self, item: &ProjectSQLOrderItem) -> Option<usize> {
        if let pietto_project_core::_project::project_final_outputs::ProjectRelationOrderSource::ProjectModuleSelectFact(f) =
            &item.source.source
        {
            let i = usize::try_from(f.selected_output_ordinal).ok()?;
            let export = self.plan.exports.get(i)?;
            let projection = self.projections.get(&export.r#ref)?;
            let [usage] = item.uses.as_slice() else {
                return None;
            };
            let [port] = self.order_uses.get(usage)?.ports.as_slice() else {
                return None;
            };
            return (Arc::ptr_eq(self.origin(port), &projection.r#ref)
                && self.arithmetic(self.expression(&projection.expression)).is_some())
                .then_some(i);
        }
        self.window_position(item).or_else(|| {
            self.filter("qualify")?;
            let End::Field(port) = self.key(item).ok()?? else {
                return None;
            };
            let wanted = self.field(&port)?;
            let mut hits = self
                .plan
                .exports
                .iter()
                .enumerate()
                .filter_map(|(i, export)| {
                    let p = self.projections.get(&export.r#ref)?;
                    (self.direct(self.expression(&p.expression)) == Some(wanted)).then_some(i)
                });
            let position = hits.next()?;
            hits.next().is_none().then_some(position)
        })
    }

    fn math_key(&self, item: &ProjectSQLOrderItem) -> Option<(IntKey, usize)> {
        let (op, read) = bound_int_key(self.ast, self.plan, item)?;
        let field = self.field(read.ports.first()?)?;
        (_type_name(&self.ports[field]).as_deref() == Some("Int")).then_some((op, field))
    }

    pub fn key(&self, item: &ProjectSQLOrderItem) -> Got<Option<End>> {
        let order = (self.plan.order_expressions)
            .get(usize::try_from(item.expression.position).map_err(|_| Missing)?)
            .ok_or(Missing)?;
        let hidden = &self.plan.hidden_order_requirements;
        if item.uses.len() != 1
            || !order.operands.is_empty()
            || hidden.iter().any(|h| Arc::ptr_eq(&h.item, &item.r#ref))
        {
            return Ok(None);
        }
        let Some(r#use) = self.order_uses.get(&item.uses[0]) else {
            return Ok(None);
        };
        let Some((port, others)) = r#use.ports.split_first() else {
            return Ok(None);
        };
        let found = self.end(port);
        // Repeated direct fields keep every visible occurrence. They can
        // supply one ORDER BY key only when all paths end at that same field.
        if !others.is_empty()
            && (self.plan.distincts.is_empty()
                || others.iter().any(|port| {
                    self.end(port).as_ref().map(End::id) != found.as_ref().map(End::id)
                }))
        {
            return Ok(None);
        }
        if !self.aggregated {
            return Ok(found.filter(|end| matches!(end, End::Field(port)
                if self.field(port).is_some_and(|field| !matches!(_type_name(&self.ports[field]).as_deref(), Some("Bytes" | "UUID"))))));
        }
        Ok(found.filter(|end| self.selected.contains(&end.id())))
    }

    /// py: line 730: rule 5b at one window: a selected window over ungrouped rows, of an
    /// admitted function and argument, whose partition and order keys are fields of the
    /// source and whose frame has no RANGE offset and no EXCLUDE other than NO OTHERS, which
    /// excludes nothing, and is WHOLE for `count()` with no key; else None.
    pub fn window(&self, window: &ProjectSQLWindow) -> Got<Option<_Window>> {
        let (plan, function) = (self.plan, window.function.name.as_str());
        let policies: Vec<_> = (plan.window_policies.iter())
            .filter(|p| Arc::ptr_eq(&p.window, &window.r#ref))
            .collect();
        let [policy] = policies.as_slice() else {
            return Ok(None);
        };
        if self.aggregated
            || !window.function.namespace.is_empty()
            || !has(WINDOWS, function)
            || window.selected.is_none()
            || crate::_project::project_sql_emission_windows::unsupported_modifier(
                policy.modifiers.as_deref(),
            )
            .is_some()
        {
            return Ok(None);
        }
        let uses: IndexMap<Arc<Ref>, _> = (plan.window_uses.iter())
            .filter(|u| Arc::ptr_eq(&u.window, &window.r#ref))
            .map(|u| (u.r#ref.clone(), u.clone()))
            .collect();
        let mut fields = HashMap::new();
        for (key, usage) in &uses {
            let Some(input) = &usage.input else { continue };
            let value = if let Some(field) = self.field(input) {
                // Civil values order by their fixed-width text; no argument reads one.
                let ordering = matches!(usage.role.value(), "window_order" | "window_partition");
                match _type_name(&self.ports[field]).as_deref() {
                    Some("Bytes" | "UUID") => return Ok(None),
                    Some("Date" | "Timestamp") if !ordering => return Ok(None),
                    _ => {}
                }
                WindowKey::Field(field)
            } else {
                let origin = self.origin(input);
                if !matches!(usage.role.value(), "window_order" | "window_partition")
                    || !plan.let_values.iter().any(|l| l.expression == *origin)
                    || self.arithmetic(self.expression(origin)).is_none()
                {
                    return Ok(None);
                }
                WindowKey::Expression(origin.clone())
            };
            fields.insert(key.clone(), value);
        }
        let mut sorted: Vec<_> = uses.values().collect();
        sorted.sort_by_key(|u| u.role_position);
        let mut roles: IndexMap<&str, Vec<_>> = IndexMap::new();
        for r#use in sorted {
            roles.entry(r#use.role.value()).or_default().push(r#use);
        }
        let partitions = roles.shift_remove("window_partition").unwrap_or_default();
        let orders = roles.shift_remove("window_order").unwrap_or_default();
        roles.shift_remove("relation_input");
        let mut arguments: Vec<_> = (plan.window_arguments.iter())
            .filter(|a| Arc::ptr_eq(&a.window, &window.r#ref))
            .collect();
        arguments.sort_by_key(|a| a.position);
        let used = roles.shift_remove("window_argument").unwrap_or_default();
        if !roles.is_empty()
            || partitions.len() != policy.partitions.len()
            || orders.len() != policy.orders.len()
            || arguments.len() != window.arguments.len()
            || used.len() > 1
            || arguments.iter().enumerate().any(|(position, a)| {
                a.position != position as i64 || !Arc::ptr_eq(&a.r#ref, &window.arguments[position])
            })
        {
            return Ok(None);
        }
        let (mut count, mut default) = (None, None);
        for arg in &arguments {
            let role = arg.role.value();
            if role == "value" {
                if arg.position != 0
                    || !matches!((&arg.r#use, used.as_slice()),
                    (Some(r), [u]) if Arc::ptr_eq(r, &u.r#ref))
                {
                    return Ok(None);
                }
                continue;
            }
            if role == "default"
                && matches!(function, "lag" | "lead")
                && arg.position == 2
                && arg.r#use.is_none()
                && count.is_some()
            {
                let found = match (&arg.parameter, arg.expression) {
                    (Some(p), _) if TYPES.contains(&p.tag.as_str()) => {
                        LagDefault::Parameter(p.ordinal)
                    }
                    (None, Expr::LiteralExpr(literal))
                        if matches!(self.ast.get(literal).value, LiteralValue::None)
                            || literal_text(&self.ast.get(literal).value, false).is_some() =>
                    {
                        LagDefault::Literal(literal)
                    }
                    _ => return Ok(None),
                };
                default = Some((found, arg.r#ref.clone()));
                continue;
            }
            if arg.r#use.is_some()
                || count.is_some()
                || !matches!(
                    (function, role),
                    ("ntile", "bucket") | ("nth_value", "position") | ("lag" | "lead", "offset")
                )
            {
                return Ok(None);
            }
            let found = match (&arg.parameter, arg.expression) {
                (Some(parameter), _) => Count::Parameter(parameter.ordinal),
                (None, Expr::LiteralExpr(literal)) => {
                    match int_literal(&self.ast.get(literal).value).map(i64::try_from) {
                        Some(Ok(n)) => Count::Static(n),
                        _ => return Ok(None),
                    }
                }
                _ => return Ok(None),
            };
            count = Some((found, arg.r#ref.clone()));
        }
        if arguments.len()
            != used.len() + usize::from(count.is_some()) + usize::from(default.is_some())
            || !window_signature(
                function,
                !used.is_empty(),
                count.as_ref().map(|(n, _)| n.sample()),
            )
        {
            return Ok(None);
        }
        let mut argument = None;
        if let Some(first) = used.first() {
            let Some(WindowKey::Field(field)) = fields.get(&first.r#ref).cloned() else {
                return Ok(None);
            };
            let admitted = types_of(_WINDOW_ARGUMENTS, function).ok_or(Missing)?;
            if !_type_name(&self.ports[field]).is_some_and(|t| admitted.contains(&t.as_str())) {
                return Ok(None);
            }
            argument = Some((first.r#ref.clone(), field));
        }
        let mut directions = Vec::new();
        for r#use in &orders {
            let order = (policy.orders)
                .get(usize::try_from(r#use.role_position).map_err(|_| Missing)?)
                .ok_or(Missing)?;
            directions.push(order.effective_direction.clone());
        }
        if !directions.iter().all(|d| d == "asc" || d == "desc") {
            return Ok(None);
        }
        let resolved = match &policy.specification.frame {
            Frame::ValidatedFrame(frame) => &frame.resolved,
            Frame::ValidatedFrameNotApplicable(frame) => &frame.resolved,
        };
        let unit = resolved.unit;
        if unit.is_none() != unframed(function) {
            return Ok(None);
        }
        let mut frame = None;
        if let Some(unit) = unit {
            // SQLite recomputes an EXCLUDE frame row by row: S15 measured one past the
            // route's default 20 s deadline over 1,048,576 rows. EXCLUDE NO OTHERS excludes
            // nothing and is left out.
            if !has(UNITS, unit.value())
                || resolved.exclusion.is_some_and(|e| e.value() != "no_others")
            {
                return Ok(None);
            }
            let mut reads = policy.frame_parameters.iter();
            let mut bounds: Vec<Bound<i64>> = Vec::new();
            for bound in [resolved.start, resolved.end] {
                let Some(bound) = bound else {
                    return Ok(None);
                };
                let bound = self.ast.get(bound);
                let kind = bound.kind.value();
                let mut offset = None;
                if kind.starts_with("offset_") {
                    offset = match bound.offset {
                        Some(Expr::LiteralExpr(literal)) => {
                            (int_literal(&self.ast.get(literal).value))
                                .and_then(|value| i64::try_from(value).ok())
                                .filter(|value| *value >= 0)
                                .map(Count::Static)
                        }
                        Some(Expr::ParameterRefExpr(_)) => {
                            (reads.next()).map(|read| Count::Parameter(read.parameter.ordinal))
                        }
                        _ => None,
                    };
                    if offset.is_none() || unit.value() == "range" {
                        return Ok(None);
                    }
                }
                bounds.push((kind.to_owned(), offset));
            }
            let end = bounds.pop().expect("two bounds");
            let start = bounds.pop().expect("two bounds");
            frame = Some((unit.value().to_owned(), start, end));
        }
        if function == "count" && arguments.is_empty() && partitions.is_empty() && orders.is_empty()
        {
            let (unit, start, end) = WHOLE;
            let whole = (
                unit.to_owned(),
                (start.to_owned(), None),
                (end.to_owned(), None),
            );
            if frame.as_ref() != Some(&whole) {
                return Ok(None);
            }
        }
        if partitions
            .iter()
            .chain(&orders)
            .any(|u| !fields.contains_key(&u.r#ref))
        {
            return Ok(None);
        }
        Ok(Some(_Window {
            function: function.to_owned(),
            argument,
            count,
            default,
            partitions: (partitions.iter())
                .map(|u| (u.r#ref.clone(), fields[&u.r#ref].clone()))
                .collect(),
            orders: (orders.iter().zip(&directions))
                .map(|(u, direction)| {
                    (
                        u.r#ref.clone(),
                        fields[&u.r#ref].clone(),
                        direction == "desc",
                    )
                })
                .collect(),
            frame,
        }))
    }

    /// py: line 826: each plan value the statement renders: the results, the `where` and
    /// `having` filters, then each `group by` and `order by` key.
    fn roots(&self) -> Got<Vec<Counted>> {
        let plan = self.plan;
        let mut found = Vec::new();
        for export in &plan.exports {
            if inputs::root(plan).is_some() {
                found.push(Counted::Leaf);
            } else if let Some(grouped) = self.grouped.get(&export.r#ref) {
                found.push(counted(self.end(&grouped.input)));
            } else if let Some(windowed) = self.windowed.get(&export.r#ref) {
                let window = self.windows.get(&windowed.window).ok_or(Missing)?;
                found.push(Counted::Window(window.clone()));
            } else if let Some(projection) = self.projections.get(&export.r#ref) {
                found.push(Counted::Expression(
                    self.expression(&projection.expression).clone(),
                ));
            }
        }
        for join in &self.joins {
            if let Some(on) = &join.on {
                found.push(Counted::Expression(self.expression(on).clone()));
            }
        }
        for filter in plan
            .filters
            .iter()
            .filter(|f| filter_role(&f.site) != "where")
        {
            found.push(Counted::Expression(
                self.expression(&filter.predicate).clone(),
            ));
        }
        found.extend(plan.group_keys.iter().map(|_| Counted::Leaf));
        for item in &plan.order_items {
            found.push(if let Some((op, _)) = self.math_key(item) {
                Counted::Key(op)
            } else {
                counted(self.key(item)?)
            });
        }
        Ok(found)
    }

    /// py: line 845: `size` of the statement the plan admits, counted from the plan.
    pub fn planned(&self) -> Got<(i64, i64)> {
        let plan = self.plan;
        let mut nodes = 2 + self.joins.len() + plan.exports.len() + plan.group_keys.len();
        nodes += self.inputs.len() - self.outer;
        if self.filter("qualify").is_some() {
            nodes += plan.exports.len() + 1;
        }
        for input in &self.inputs {
            if let Input::Values(body) = input {
                nodes += body.rows.iter().map(|row| row.len() + 1).sum::<usize>();
            }
        }
        nodes += plan.order_items.len()
            + plan.result_limits.len()
            + (plan.result_limits.iter())
                .filter(|limit| limit.parameter.is_some())
                .count()
            + plan.distincts.len();
        let mut depth = 0;
        let mut pending: Vec<(Counted, usize)> =
            self.roots()?.into_iter().map(|root| (root, 1)).collect();
        let predicates: Vec<_> = plan
            .filters
            .iter()
            .filter(|f| filter_role(&f.site) == "where")
            .collect();
        nodes += predicates.len().saturating_sub(1);
        // The predicates fold to the left, so each `AND` holds the ones before it.
        let mut level = 1;
        for (i, predicate) in predicates.iter().enumerate().rev() {
            let predicate = self.expression(&predicate.predicate);
            if i > 0 {
                level += self.guarded(predicate);
            }
            pending.push((Counted::Expression(predicate.clone()), level));
        }
        while let Some((mut node, level)) = pending.pop() {
            nodes += 1;
            depth = depth.max(level);
            if let Counted::Expression(E::ProjectSQLResultReference(e)) = &node {
                node = counted(self.end(&e.port)); // rendered as the key or aggregate
            }
            let children: Vec<Counted> = match &node {
                Counted::Aggregate(aggregate) => aggregate
                    .arguments
                    .iter()
                    .chain(&aggregate.order_by)
                    .map(|a| Counted::Expression(self.expression(a).clone()))
                    .collect(),
                Counted::Window(window) => match self.window(window)? {
                    None => Vec::new(),
                    Some(found) => found
                        .argument
                        .iter()
                        .map(|_| Counted::Leaf)
                        .chain(found.parameters().map(|_| Counted::Leaf))
                        .chain(
                            found
                                .partitions
                                .iter()
                                .map(|(_, k)| k)
                                .chain(found.orders.iter().map(|(_, k, _)| k))
                                .map(|key| match key {
                                    WindowKey::Field(_) => Counted::Leaf,
                                    WindowKey::Expression(r) => {
                                        Counted::Expression(self.expression(r).clone())
                                    }
                                }),
                        )
                        .collect(),
                },
                Counted::Expression(e) => (self.children(e).into_iter())
                    .map(|child| Counted::Expression(child.clone()))
                    .collect(),
                Counted::Key(IntKey::Negate) => vec![Counted::Leaf],
                Counted::Key(IntKey::Binary(..)) => vec![Counted::Leaf, Counted::Leaf],
                Counted::Leaf => Vec::new(),
            };
            let below = level
                + match &node {
                    Counted::Expression(E::ProjectSQLBinary(e))
                        if has(LOGICAL, &self.ast.get(e.expression).operator) =>
                    {
                        self.guarded(self.expression(&e.right))
                    }
                    Counted::Expression(E::ProjectSQLBetween(e)) => {
                        self.guarded(self.expression(&e.upper))
                    }
                    Counted::Expression(e) => levels(self.scalar(e).map(|(name, _)| name)) as usize,
                    _ => 1,
                };
            pending.extend(children.into_iter().map(|child| (child, below)));
        }
        Ok((nodes as i64, depth as i64))
    }
}

/// `f.site.role.value` of a filter.
fn filter_role(site: &FilterSite) -> &'static str {
    match site {
        FilterSite::ProjectSQLExpressionSite(s) => s.role.value(),
        FilterSite::ProjectSQLJoinedSite(s) => s.role.value(),
        FilterSite::ProjectSQLAggregateSite(s) => s.role.value(),
        FilterSite::ProjectSQLQualifySite(s) => s.role.value(),
    }
}

/// A rule's place in the blocker order: a lettered rule sorts after its number, rule 3a as
/// 3.1, 5a as 5.1, 5b as 5.2, 5c as 5.3 and 9b as 9.2.
fn rule_key(rule: f64) -> u32 {
    (rule * 10.0).round() as u32
}

/// The source spans of the clauses of a `query` or `table` definition rule 5 reports: `let`,
/// `qualify` and `distinct` (head), each JOIN, then the JOIN filters, named windows and
/// naming declarations (tail).
struct RelationClauses {
    from: Span,
    head: Vec<Span>,
    joins: Vec<Span>,
    tail: Vec<Span>,
}

fn relation_clauses(ast: &Ast, definition: &OccDef) -> Option<RelationClauses> {
    macro_rules! read {
        ($node:expr) => {{
            let node = $node;
            RelationClauses {
                from: ast.get(node.from_clause).span.clone(),
                head: [
                    node.let_clause.map(|c| ast.get(c).span.clone()),
                    node.qualify_clause.map(|c| ast.get(c).span.clone()),
                    node.distinct_clause.map(|c| ast.get(c).span.clone()),
                ]
                .into_iter()
                .flatten()
                .collect(),
                joins: node
                    .join_clauses
                    .iter()
                    .map(|c| ast.get(*c).span.clone())
                    .collect(),
                tail: (node.join_filters.iter().map(|c| ast.get(*c).span.clone()))
                    .chain(node.named_windows.iter().map(|c| ast.get(*c).span.clone()))
                    .chain(
                        node.naming_declarations
                            .iter()
                            .map(|c| ast.get(*c).span.clone()),
                    )
                    .collect(),
            }
        }};
    }
    match definition {
        OccDef::Definition(Definition::QueryDef(id)) => Some(read!(ast.get(*id))),
        OccDef::Definition(Definition::TableDef(id)) => Some(read!(ast.get(*id))),
        _ => None,
    }
}

/// The first of `spans` in source order (`min(.., key=_key)`: the first of equal keys).
fn first_span<'s>(spans: impl IntoIterator<Item = &'s Span>) -> Option<&'s Span> {
    spans
        .into_iter()
        .fold(None, |best: Option<&Span>, span| match best {
            Some(best) if _key(best) <= _key(span) => Some(best),
            _ => Some(span),
        })
}

/// `getattr(first.site, "span", None)` of a plan blocker.
fn blocked_span(ast: &Ast, site: &ProjectSQLBlockedStage) -> Option<Span> {
    use ProjectSQLBlockedStage as B;
    let raw = match site {
        B::JoinClause(id) => id.raw(),
        B::JoinOnClause(id) => id.raw(),
        B::LetBinding(id) => id.raw(),
        B::WhereClause(id) => id.raw(),
        B::GroupByClause(id) => id.raw(),
        B::SatisfyingClause(id) => id.raw(),
        B::NamedWindowDeclaration(id) => id.raw(),
        B::QualifyClause(id) => id.raw(),
        B::SelectItem(id) => id.raw(),
        B::DistinctClause(id) => id.raw(),
        B::OrderByClause(id) => id.raw(),
        B::OrderItem(id) => id.raw(),
        B::LimitClause(id) => id.raw(),
        _ => return None,
    };
    ast.node(raw).span().cloned()
}

/// The plan state the rules read once the plan is a `ProjectSQLPlan`.
struct Checker<'a> {
    ast: &'a Ast,
    checked: &'a Arc<ProjectSQLPlanVerification>,
    contract: &'a SQLiteContract,
    statement: Span,
    plan: &'a ProjectSQLPlan,
    view: _View<'a>,
    reads: Vec<Arc<ProjectSQLParameterRead>>,
    entries: Vec<Option<Arc<SQLiteSource>>>,
    bounds: RefCell<HashMap<Arc<Ref>, Option<Bounds>>>,
    ordered: Vec<Arc<ProjectSQLSourceBinding>>,
    found: RefCell<BTreeMap<u32, Arc<Blocker>>>,
}

/// py: `_project/project_sqlite_emission.py:871`: rules 1-35, at most one blocker per rule, at
/// its first failing site.
pub struct _Rules {
    sum_keys: BTreeSet<usize>,
    pub found: BTreeMap<u32, Arc<Blocker>>,
    pub limits: ResourceLimits,
    pub source_map: Option<Arc<ProjectSQLSourceMap>>,
    pub assessment: Option<Arc<ProjectSQLTargetAssessmentVerification>>,
}

fn fail_into(
    found: &RefCell<BTreeMap<u32, Arc<Blocker>>>,
    rule: f64,
    code: &str,
    detail: &str,
    subject: BlockerSubject,
    location: Option<Span>,
    related: Vec<Option<Span>>,
) {
    found.borrow_mut().entry(rule_key(rule)).or_insert_with(|| {
        let mut blocker = Blocker::new(code, detail, subject, location);
        blocker.related = related;
        Arc::new(blocker)
    });
}

impl _Rules {
    /// py: line 876
    pub fn new(
        ast: &Ast,
        checked: &Arc<ProjectSQLPlanVerification>,
        contract: &SQLiteContract,
        policy: ProjectSQLLiteralPolicy,
        rewrites: bool,
    ) -> Self {
        let found = RefCell::new(BTreeMap::new());
        let definition = &checked.selected_owner.definition;
        let statement = span_of(ast, occ_def_raw(definition));
        let at = || Some(statement.clone());
        let premises = &contract.premises;
        for premise in conflicts(premises).into_iter().take(1) {
            let subject = BlockerSubject::Premise(premise);
            fail_into(
                &found,
                1.0,
                "PIE-B1005",
                "declared_scope_conflict",
                subject,
                None,
                vec![],
            );
        }
        if contract.release != RELEASE {
            let detail = "target_release_mismatch";
            fail_into(
                &found,
                2.0,
                "PIE-B1003",
                detail,
                BlockerSubject::Other,
                None,
                vec![],
            );
        }
        if policy.value() != "preserve_literals" {
            let detail = "literal_policy_not_admitted";
            fail_into(
                &found,
                3.0,
                "PIE-B1003",
                detail,
                BlockerSubject::Other,
                at(),
                vec![],
            );
        }
        if rewrites {
            let detail = "rewrite_rules_not_admitted";
            fail_into(
                &found,
                3.1,
                "PIE-B1003",
                detail,
                BlockerSubject::Other,
                at(),
                vec![],
            );
        }
        for premise in premises {
            if NOT_ADMITTED.contains(&premise.key.as_str()) {
                let subject = BlockerSubject::Premise(premise.clone());
                let detail = "premise_not_admitted";
                fail_into(&found, 4.0, "PIE-B1003", detail, subject, None, vec![]);
            }
        }
        let limits = ResourceLimits::route(COLUMNS, PARAMETERS).bound(premises);
        let plan = match &checked.plan {
            PlanOr::ProjectSQLPlan(plan) => plan,
            PlanOr::ProjectSQLPlanUnavailable(unavailable) => {
                let location = match unavailable.blockers.first() {
                    None => statement.clone(),
                    Some(first) => (first.site.as_ref().and_then(|site| blocked_span(ast, site)))
                        .unwrap_or_else(|| span_of(ast, occ_def_raw(&first.owner.definition))),
                };
                let detail = "query_shape_not_admitted";
                let subject = BlockerSubject::Other;
                fail_into(
                    &found,
                    5.0,
                    "PIE-B1003",
                    detail,
                    subject,
                    Some(location),
                    vec![],
                );
                return Self {
                    sum_keys: BTreeSet::new(),
                    found: found.into_inner(),
                    limits,
                    source_map: None,
                    assessment: None,
                };
            }
        };
        let view = _View::new(ast, plan);
        let reads = (plan.expressions.iter())
            .filter_map(|e| match e {
                E::ProjectSQLParameterRead(read) => Some(read.clone()),
                _ => None,
            })
            .collect();
        let entries = _entries(contract, &view);
        let checker = Checker {
            ast,
            checked,
            contract,
            statement,
            plan,
            view,
            reads,
            entries,
            bounds: RefCell::new(HashMap::new()),
            ordered: Vec::new(),
            found,
        };
        checker.run(limits)
    }
}

impl Checker<'_> {
    fn fail(
        &self,
        rule: f64,
        code: &str,
        detail: &str,
        subject: BlockerSubject,
        location: Option<Span>,
        related: Vec<Option<Span>>,
    ) {
        fail_into(&self.found, rule, code, detail, subject, location, related);
    }

    /// `fail(.., at=True)`: at the statement, of no subject.
    fn fail_at(&self, rule: f64, code: &str, detail: &str) {
        let at = Some(self.statement.clone());
        self.fail(rule, code, detail, BlockerSubject::Other, at, vec![]);
    }

    /// py: line 955: one blocker at the first of `sites`, (subject, span) pairs, in source
    /// order.
    fn first(&self, rule: f64, code: &str, detail: &str, sites: Vec<(&Ref, Span)>) {
        let Some(at) = first_span(sites.iter().map(|(_, span)| span)) else {
            return;
        };
        let (subject, span) = sites
            .iter()
            .find(|(_, span)| std::ptr::eq(span, at))
            .expect("a site");
        self.fail(
            rule,
            code,
            detail,
            subject_of(subject),
            Some(span.clone()),
            vec![],
        );
    }

    fn run(mut self, limits: ResourceLimits) -> _Rules {
        self.shape();
        self.windows();
        self.joins();
        self.fields();
        let mut sum_keys = BTreeSet::new();
        // Rule 5 refuses a JOIN to a table or query, and the view then has only the fields of
        // the inputs before it: rules 9, 9b, 10-13 and 35, which read fields, are not checked.
        if !self.view.inputs.is_empty() || self.view.joins.is_empty() {
            for node in self.plan.expressions.iter().rev() {
                // an operand after its node
                let bounds = self.interval(node);
                self.bounds
                    .borrow_mut()
                    .insert(node.r#ref().clone(), bounds);
            }
            self.values();
            self.overflows();
            self.aggregates(&mut sum_keys);
            self.projections();
            self.keys();
            self.sums(&mut sum_keys);
        }
        self.result_limits();
        self.environment(&limits);
        let (source_map, assessment) = self.evidence();
        for source in std::mem::take(&mut self.ordered).iter() {
            self.source(source);
        }
        _Rules {
            sum_keys,
            found: self.found.into_inner(),
            limits,
            source_map: Some(source_map),
            assessment: Some(assessment),
        }
    }

    /// py: line 967
    fn shape(&mut self) {
        let (ast, plan) = (self.ast, self.plan);
        let named = (plan.bindings.definitions.iter())
            .filter(|d| {
                !matches!(
                    d.entry.owner().definition,
                    OccDef::Definition(Definition::SourceDef(_))
                )
            })
            .count();
        // A source that only admitted `any(...)` reads is no input of the FROM or a JOIN.
        let exists_only = |source: &ProjectSQLSourceBinding| {
            (plan.expression_block_uses.iter()).any(|u| {
                Arc::ptr_eq(&u.producer, &source.r#ref) && self.view.uses.contains_key(&u.r#ref)
            }) && !(plan.input_uses.iter()).any(|u| Arc::ptr_eq(&u.producer, &source.r#ref))
        };
        let path = inputs::projection_path(plan, |d| {
            (plan.sources.iter()).any(|s| s.r#ref == *d && exists_only(s))
        })
        .or_else(|| inputs::joined_path(plan));
        let (prefix, predicates) = path.unwrap_or_default();
        let blocks = &plan.blocks[prefix..];
        let mut operators: Vec<Vec<&str>> = (blocks.iter())
            .map(|block| block.operators.iter().map(operator_kind).collect())
            .collect();
        // Inline only row arithmetic consumed as a window key. A LET stage
        // contributes no operation other than the initial relation input.
        if !plan.let_values.is_empty()
            && plan.let_values.iter().all(|value| {
                plan.window_uses.iter().any(|u| {
                    matches!(u.role.value(), "window_order" | "window_partition")
                        && u.input
                            .as_ref()
                            .is_some_and(|p| *self.view.origin(p) == value.expression)
                })
            })
        {
            for (i, block) in blocks.iter().enumerate().rev() {
                if block.kind.value() == "let" && i + 1 < operators.len() {
                    let mut preceding = operators.remove(i);
                    preceding.append(&mut operators[i]);
                    operators[i] = preceding;
                }
            }
        }
        let qualify = self.view.qualification().is_some()
            && operators.len() >= 3
            && operators[operators.len() - 2] == ["qualify"]
            && operators[operators.len() - 3].last() == Some(&"window_evaluation")
            && plan
                .order_items
                .iter()
                .all(|item| self.view.ordered_position(item).is_some());
        if qualify {
            operators.remove(operators.len() - 2);
        }
        let flat: Vec<&str> = operators.iter().flatten().copied().collect();
        let results: Vec<&str> = plan
            .result_boundaries
            .iter()
            .map(|b| b.kind.value())
            .collect();
        let joined = !plan.joins.is_empty();
        // A staged JOIN's reader starts from its relation input, as a single source does.
        let shapes = if joined && !self.view.staged {
            _JOINED_SHAPES
        } else {
            _SHAPES
        };
        let shaped = shapes.iter().any(|shape| {
            shape.len() == operators.len()
                && shape
                    .iter()
                    .zip(&operators)
                    .all(|(s, o)| s.len() == o.len() && s.iter().zip(o).all(|(a, b)| a == b))
        });
        let holds = |name: &str| usize::from(flat.contains(&name));
        let ordering = results.contains(&"relation_ordering");
        let tail = results.strip_prefix(&["distinct"]);
        let distinct = match tail {
            None => plan.distincts.is_empty(),
            Some(_) => self.view.distinct_fields(),
        };
        let direct = inputs::root(plan).is_some();
        let read = plan.sources.iter().filter(|s| !exists_only(s)).count();
        if !((named == plan.values_bodies.len() + usize::from(!direct) || path.is_some())
            && (joined || (read + plan.values_bodies.len() == 1))
            && (plan.input_uses.len() == plan.joins.len() + usize::from(!direct) || path.is_some())
            && (shaped || direct)
            && plan.filters.len()
                == predicates + holds("row_filter") + holds("result_filter") + usize::from(qualify)
            && plan.aggregations.len() == holds("group_aggregate")
            && !plan.windows.is_empty() == flat.contains(&"window_evaluation")
            && _RESULTS.contains(&tail.unwrap_or(&results))
            && plan.orders.len() == usize::from(ordering)
            && plan.result_limits.len() == usize::from(results.contains(&"limit"))
            && plan.relationship_matches.is_empty()
            && plan.single_matches.is_empty()
            && distinct
            && plan.set_bodies.is_empty()
            && plan.values_bodies.iter().all(|body| {
                self.view
                    .inputs
                    .iter()
                    .any(|input| input.id() == &body.definition)
                    && inputs::literal_rows(plan, body, &mut Subjects::new()).is_some()
            })
            && plan.collects.is_empty()
            && plan.unnests.is_empty()
            && plan.expression_block_uses.len() == self.view.uses.len()
            && plan.captures.is_empty())
        {
            let definition = &self.checked.selected_owner.definition;
            let sources: Vec<Span> = (self.view.joins.iter().enumerate())
                .filter(|(position, _)| position + 2 <= self.view.leading.len())
                .map(|(position, join)| self.join_site(join, position))
                .collect();
            let clauses = relation_clauses(ast, definition);
            let site = match &clauses {
                Some(clauses) => {
                    // Rule 5a reports a JOIN of sources.
                    let found: Vec<&Span> = (clauses.head.iter())
                        .chain(clauses.joins.iter().filter(|c| !sources.contains(c)))
                        .chain(clauses.tail.iter())
                        .collect();
                    match first_span(found) {
                        Some(span) => span.clone(),
                        None if named != 1 => clauses.from.clone(),
                        None => self.statement.clone(),
                    }
                }
                None => self.statement.clone(),
            };
            let detail = "query_shape_not_admitted";
            self.fail(
                5.0,
                "PIE-B1003",
                detail,
                BlockerSubject::Other,
                Some(site),
                vec![],
            );
        }
        let mut ordered = plan.sources.clone();
        ordered.sort_by_key(|s| _key(&ast.get(s.declaration).span));
        let counted: Vec<_> = ordered.iter().filter(|s| !exists_only(s)).collect();
        match counted.as_slice() {
            [] if plan.values_bodies.is_empty() => {
                self.fail_at(6.0, "PIE-B1003", "source_count_not_admitted")
            }
            [_, second, ..] if !joined => {
                // The source that the FROM reads, itself or through tables and queries.
                let root = plan.bindings.definitions.last().map(|d| &d.r#ref);
                let from = std::iter::successors(root, |at| {
                    (plan.input_uses.iter())
                        .find(|u| &u.consumer == *at)
                        .map(|u| &u.producer)
                })
                .take(plan.input_uses.len() + 1)
                .last();
                // Name, at the earliest `any(...)` that reads another source, that source.
                let (source, site) = (counted.iter())
                    .filter(|s| from.is_none_or(|f| *f != s.r#ref))
                    .filter_map(|s| Some((*s, self.read_site(s)?)))
                    .min_by_key(|(_, site)| _key(site))
                    .unwrap_or_else(|| (*second, ast.get(second.declaration).span.clone()));
                self.fail(
                    6.0,
                    "PIE-B1003",
                    "source_count_not_admitted",
                    subject_of(&source.r#ref),
                    Some(site),
                    vec![],
                );
            }
            _ => {}
        }
        self.ordered = ordered;
    }

    /// The first `any(...)` whose relation reads `source`, itself or through tables and queries.
    fn read_site(&self, source: &ProjectSQLSourceBinding) -> Option<Span> {
        let plan = self.plan;
        let mut readers = vec![source.r#ref.clone()];
        let mut pending = readers.clone();
        while let Some(producer) = pending.pop() {
            for consumer in (plan.input_uses.iter().map(|u| (&u.producer, &u.consumer)))
                .chain(
                    plan.expression_block_uses
                        .iter()
                        .map(|u| (&u.producer, &u.consumer)),
                )
                .filter(|(p, _)| Arc::ptr_eq(p, &producer))
                .map(|(_, c)| c)
            {
                if !readers.iter().any(|r| Arc::ptr_eq(r, consumer)) {
                    readers.push(consumer.clone());
                    pending.push(consumer.clone());
                }
            }
        }
        let sites = (plan.expressions.iter()).filter_map(|e| match e {
            E::ProjectSQLAny(any) => (plan.expression_block_uses.iter())
                .find(|u| Arc::ptr_eq(&u.r#ref, &any.r#use))
                .filter(|u| readers.iter().any(|r| Arc::ptr_eq(r, &u.producer)))
                .map(|_| expression_span(self.ast, e)),
            _ => None,
        });
        let sites: Vec<Span> = sites.collect();
        first_span(&sites).cloned()
    }

    /// py: line 1044: rules 5b and 5c: each window is admitted (`_View.window`), and a `sum`
    /// has a monotone frame.
    fn windows(&self) {
        let (mut refused, mut frames) = (Vec::new(), Vec::new());
        for window in &self.plan.windows {
            let site = (
                &*window.r#ref,
                _window_site(self.ast, window).unwrap_or_else(|| self.statement.clone()),
            );
            match self.view.window(window).expect("Python raises here") {
                None => refused.push(site),
                Some(found)
                    if found.function == "sum"
                        && !found.monotone()
                        && !found.argument.as_ref().is_some_and(|(_, field)| {
                            self.field_bounds(*field)
                                .is_some_and(|b| found.bounded_sum(b))
                        }) =>
                {
                    frames.push(site)
                }
                Some(found) if found.function == "avg" && !found.monotone() => refused.push(site),
                Some(_) => {}
            }
        }
        self.first(5.2, "PIE-B1003", "window_not_admitted", refused);
        self.first(5.3, "PIE-B1003", "window_sum_frame_not_admitted", frames);
    }

    /// py: line 1058: rule 5a: each JOIN is admitted (`_View.join_admitted`), at its clause.
    fn joins(&self) {
        let sites = (self.view.joins.iter().enumerate())
            .filter(|(position, join)| !self.view.join_admitted(join, *position))
            .map(|(position, join)| (&*join.r#ref, self.join_site(join, position)))
            .collect();
        self.first(5.1, "PIE-B1003", "join_condition_not_admitted", sites);
    }

    /// py: line 1072: the clause that holds the JOIN's `on`, else the statement.
    fn join_site(&self, join: &ProjectSQLJoin, position: usize) -> Span {
        let definition = &self.checked.selected_owner.definition;
        let mut clauses = relation_clauses(self.ast, definition)
            .map(|c| c.joins)
            .unwrap_or_default();
        clauses.sort_by_key(_key);
        let on = join
            .site
            .as_ref()
            .map(|site| &self.ast.get(site.occurrence).span);
        let mut within: Vec<&Span> = match on {
            None => Vec::new(),
            Some(on) => (clauses.iter())
                .filter(|span| {
                    (span.line, span.column) <= (on.line, on.column)
                        && (on.end_line, on.end_column) <= (span.end_line, span.end_column)
                })
                .collect(),
        };
        if within.is_empty() && clauses.len() == self.view.joins.len() {
            within = vec![&clauses[position]]; // a JOIN without `on`
        }
        within
            .last()
            .map_or_else(|| self.statement.clone(), |span| (*span).clone())
    }

    /// py: line 1090
    fn fields(&self) {
        let (ast, plan) = (self.ast, self.plan);
        for source in &self.ordered {
            for port in _ports(plan, source) {
                if _type_name(&port).is_none() {
                    let definition = port
                        .field
                        .evidence
                        .field_def
                        .map(|d| ast.get(d).span.clone());
                    let detail = "field_type_not_admitted";
                    self.fail(
                        7.0,
                        "PIE-B1003",
                        detail,
                        subject_of(&port.r#ref),
                        definition,
                        vec![],
                    );
                }
            }
        }
        for parameter in &plan.parameters {
            if !TYPES.contains(&parameter.tag.as_str())
                && !matches!(parameter.tag.as_str(), "UUID" | "Date" | "Timestamp")
            {
                let at = Some(ast.get(parameter.declaration).span.clone());
                let detail = "parameter_not_admitted";
                self.fail(8.0, "PIE-B1003", detail, BlockerSubject::Other, at, vec![]);
            }
        }
    }

    /// py: line 1113
    fn values(&self) {
        let (view, mut sites) = (&self.view, Vec::new());
        // SQL NULL is a typed comparison option, never a standalone SQLite value.
        let mut options = HashSet::new();
        for node in &self.plan.expressions {
            match node {
                E::ProjectSQLBetween(e) => options.extend([id_of(&e.lower), id_of(&e.upper)]),
                E::ProjectSQLMembership(e) => options.extend(e.options.iter().map(id_of)),
                E::ProjectSQLScalarCall(c)
                    if scalar_arity(&c.callee_symbol.name, c.arguments.len()) =>
                {
                    options.extend(c.arguments.iter().map(id_of));
                }
                E::ProjectSQLConditional(c) => {
                    options.extend([
                        id_of(&c.condition),
                        id_of(&c.when_true),
                        id_of(&c.when_false),
                    ]);
                }
                _ => {}
            }
        }
        for node in &self.plan.expressions {
            let admitted = match node.site() {
                ProjectSQLSite::ProjectSQLExpressionSite(_)
                | ProjectSQLSite::ProjectSQLJoinedSite(_)
                | ProjectSQLSite::ProjectSQLAggregateSite(_) => {
                    view.admitted(node)
                        || (options.contains(&id_of(node.r#ref()))
                            && matches!(literal_of(self.ast, node), Some(LiteralValue::None)))
                }
                // a match site, which rule 5a checks, or a qualify site
                _ => literal_of(self.ast, node)
                    .is_none_or(|value| literal_text(value, false).is_some()),
            };
            if !admitted {
                sites.push((&**node.r#ref(), expression_span(self.ast, node)));
            }
        }
        self.first(9.0, "PIE-B1003", "expression_not_admitted", sites);
    }

    /// py: line 1130: the bounds of an `Int` field, literal or arithmetic, each field read on
    /// its own, or None where a field has no `int_range` that passes rule 33, which rules 24,
    /// 25 and 33 refuse, or an operand is no such value or a literal that rule 9 refuses.
    fn interval(&self, node: &ProjectSQLExpression) -> Option<Bounds> {
        let view = &self.view;
        if let Some(field) = view.direct(node) {
            return self.field_bounds(field);
        }
        if let Some(value) = literal_of(self.ast, node) {
            let admitted =
                literal_text(value, view.negated.contains(&id_of(node.r#ref()))).is_some();
            return int_literal(value)
                .filter(|_| admitted)
                .map(|value| (value, value));
        }
        if _tag(node).as_deref() != Some("Int") {
            return None;
        }
        let operator = view.arithmetic(node);
        let children = if operator.is_some() {
            view.children(node)
        } else {
            match view.scalar(node)?.0 {
                "sign" => return Some((-1, 1)),
                // SQLite limits text to at most 2^31 - 1 bytes.
                "len" => return Some((0, i128::from(i32::MAX))),
                _ => view.branches(node)?,
            }
        };
        let mut operands = Vec::new();
        for &child in &children {
            // the plan lists a node first
            let known = self.bounds.borrow().get(child.r#ref()).copied();
            let bounds = match known {
                Some(bounds) => bounds,
                None => {
                    let bounds = self.interval(child);
                    self.bounds
                        .borrow_mut()
                        .insert(child.r#ref().clone(), bounds);
                    bounds
                }
            };
            operands.push(bounds?);
        }
        let Some(operator) = operator else {
            return operands
                .into_iter()
                .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        };
        let mut result = ranges::combine(&operator, &operands);
        // Only occurrences of the very same source field share a value.
        // Self-joins use separate positions even for the same physical table.
        if let [left, right] = children.as_slice()
            && view.direct(left).is_some()
            && view.direct(left) == view.direct(right)
        {
            match operator.as_str() {
                "-" => result = (0, 0),
                "*" => result.0 = result.0.max(0),
                _ => {}
            }
        }
        Some(result)
    }

    /// py: line 1156: the `int_range` of the `Int` field numbered `position` that passes rule
    /// 33, or None.
    fn field_bounds(&self, position: usize) -> Option<Bounds> {
        let (alias, field) = self.view.places[position];
        if let Some(Input::Values(body)) = self.view.inputs.get(alias as usize) {
            return body
                .rows
                .iter()
                .filter_map(|row| row.get(field as usize)?.as_i64())
                .map(|n| (i128::from(n), i128::from(n)))
                .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        }
        let entry = self.entries.get(usize::try_from(alias).ok()?)?.as_ref()?;
        let found = entry.fields.iter().rev().find(|f| f.ordinal == field)?;
        if _type_name(&self.view.ports[position]).as_deref() != Some("Int")
            || !_fits(Some("Int"), &found.representation)
        {
            return None;
        }
        let domain = member(&found.representation, "domain");
        // shortcut: a bound past i128 reads as no proof; a contract's int_range past 64 bits
        // fails rule 33 first.
        let bound = |key| {
            decimal(member(domain, key))
                .decimal_unlimited()
                .parse::<i128>()
                .ok()
        };
        Some((bound("min")?, bound("max")?))
    }

    /// py: line 1173: rule 9b holds at `node` and at each operation under it.
    fn proved(&self, node: &ProjectSQLExpression) -> bool {
        let mut pending = vec![node];
        while let Some(node) = pending.pop() {
            let bounds = self.bounds.borrow()[node.r#ref()];
            match bounds {
                None => return false,
                Some(bounds)
                    if self.view.arithmetic(node).is_some() && !ranges::inside(&bounds) =>
                {
                    return false;
                }
                _ => {}
            }
            if self.view.arithmetic(node).is_some() {
                pending.extend(self.view.children(node));
            } else if let Some(values) = self.view.branches(node) {
                pending.extend(values);
            }
        }
        true
    }

    /// py: line 1186: rule 9b: the bounds of every result of `Int` arithmetic, in each clause
    /// and in an aggregate's argument row by row, lie inside signed 64 bits, since SQLite
    /// turns one outside them into a REAL.
    fn overflows(&self) {
        let mut sites = Vec::new();
        for node in &self.plan.expressions {
            let bounds = self.bounds.borrow()[node.r#ref()];
            if self.view.arithmetic(node).is_some() && bounds.is_some_and(|b| !ranges::inside(&b)) {
                sites.push((&**node.r#ref(), expression_span(self.ast, node)));
            }
        }
        for item in &self.plan.order_items {
            if let Some((op, i)) = self.view.math_key(item) {
                let bounds = self.field_bounds(i).map(|b| match op {
                    IntKey::Negate => ranges::combine("-", &[b]),
                    IntKey::Binary(operator, n) => {
                        ranges::combine(operator, &[b, (i128::from(n), i128::from(n))])
                    }
                });
                if bounds.is_none_or(|b| !ranges::inside(&b)) {
                    sites.push((
                        &*item.r#ref,
                        span_of(self.ast, item.source.expression.raw()),
                    ));
                }
            }
        }
        self.first(
            9.2,
            "PIE-B1004",
            "int_arithmetic_range_proof_missing",
            sites,
        );
    }

    /// py: line 1201
    fn aggregates(&self, proof_keys: &mut BTreeSet<usize>) {
        let (view, mut sites) = (&self.view, Vec::new());
        let mut whole = view.selected.clone();
        for item in &self.plan.order_items {
            if let Some(end) = view.key(item).expect("Python raises here") {
                whole.insert(end.id());
            }
        }
        for aggregate in &self.plan.aggregates {
            let function = _function(self.ast, aggregate).unwrap_or_default();
            let arguments: Vec<_> = aggregate
                .arguments
                .iter()
                .map(|a| view.expression(a))
                .collect();
            // A delimiter or a fraction that a header parameter gives; the database checks the
            // fraction's range.
            let parameter = |node: &ProjectSQLExpression, tag: &str| {
                matches!(node, E::ProjectSQLParameterRead(read) if read.parameter.tag == tag
                    && read.value_type.nullability == EffectiveNullability::NonNull)
            };
            // Rows are checked independently by rules 9 and 9b. Never
            // admit an aggregate as an argument to another aggregate.
            let admitted = aggregate.order_by.is_empty()
                != matches!(function.as_str(), "string_agg" | "first" | "last")
                && whole.contains(&id_of(aggregate))
                && arguments.iter().all(|arg| {
                    view.admitted(arg) && !matches!(arg, E::ProjectSQLResultReference(_))
                })
                && match (function.as_str(), arguments.as_slice()) {
                    ("first" | "last", [value]) => {
                        view.direct(value).is_some()
                            && _tag(value).is_some_and(|tag| KEYS.contains(&tag.as_str()))
                            && self.total_order(aggregate, proof_keys)
                    }
                    ("string_agg", [value, delimiter]) => {
                        view.direct(value).is_some()
                            && _tag(value).as_deref() == Some("Text")
                            && (parameter(delimiter, "Text")
                                || matches!(
                                    literal_of(self.ast, delimiter),
                                    Some(LiteralValue::Str(_))
                                ))
                            && aggregate.order_by.iter().all(|item| {
                                let arg = view.expression(item);
                                view.direct(arg).is_some()
                                    && _tag(arg).is_some_and(|tag| TYPES.contains(&tag.as_str()))
                            })
                    }
                    ("count", []) => true,
                    ("count", [arg]) if view.direct(arg).is_some() => {
                        _tag(arg).is_some_and(|tag| KEYS.contains(&tag.as_str()))
                    }
                    ("filtered_sum", [value, test]) => {
                        view.operand(value) && _tag(test).as_deref() == Some("Bool")
                    }
                    ("sum", [value]) => {
                        view.operand(value) || _tag(value).as_deref() == Some("Float")
                    }
                    ("median", [value]) | ("quantile", [value, _]) => {
                        _tag(value).as_deref() == Some("Int")
                            && view.direct(value).is_some()
                            && arguments.get(1).is_none_or(|q| {
                                parameter(q, "Float")
                                    || literal_of(self.ast, q)
                                        .and_then(LiteralValue::binary64)
                                        .is_some_and(|f| (0.0..=1.0).contains(&f))
                            })
                    }
                    ("count_distinct", [_, ..]) => {
                        (arguments.len() == 1
                            || (self.plan.exports.len() == 1
                                && self.plan.aggregates.len() == 1
                                && self.plan.group_keys.is_empty()
                                && self.plan.orders.is_empty()
                                && view.filter("satisfying").is_none()))
                            && arguments.iter().all(|value| {
                                view.direct(value).is_some()
                                    && _tag(value).is_some_and(|tag| TYPES.contains(&tag.as_str()))
                            })
                    }
                    (name, [arg]) => types_of(_ARGUMENTS, name).is_some_and(|allowed| {
                        _tag(arg).is_some_and(|tag| allowed.contains(&tag.as_str()))
                    }),
                    _ => false,
                };
            if !admitted {
                sites.push((&*aggregate.r#ref, call_span(self.ast, aggregate)));
            }
        }
        self.first(10.0, "PIE-B1003", "aggregate_not_admitted", sites);
    }

    /// The semantic check establishes a total order. Recover the exact
    /// source key positions for the file reader's existing uniqueness check.
    fn total_order(
        &self,
        aggregate: &Arc<ProjectSQLAggregate>,
        proofs: &mut BTreeSet<usize>,
    ) -> bool {
        let [Input::Table(source)] = &self.view.inputs[..self.view.outer] else {
            return false;
        };
        if !self.view.selected.contains(&id_of(aggregate))
            || self
                .plan
                .filters
                .iter()
                .any(|f| filter_role(&f.site) != "where")
            || self
                .plan
                .order_items
                .iter()
                .any(|item| !matches!(self.view.key(item), Ok(Some(End::Key(_)))))
        {
            return false;
        }
        let mut fields = BTreeSet::new();
        for item in &aggregate.order_by {
            let arg = self.view.expression(item);
            let Some(field) = self.view.direct(arg) else {
                return false;
            };
            if !_tag(arg).is_some_and(|tag| KEYS.contains(&tag.as_str())) {
                return false;
            }
            fields.insert(field);
        }
        fields.extend(
            self.plan
                .group_keys
                .iter()
                .filter_map(|k| self.view.field(&k.input)),
        );
        let relational = &source.source.active_properties.relational;
        let mut found = false;
        for (position, key) in relational.keys.iter().enumerate() {
            if !key.determinants.is_empty()
                && key.determinants.iter().all(|value| {
                    value.members.first().is_some_and(|member| {
                        fields.iter().any(|&i| {
                            self.view.ports[i].field.effective_nullability.value() == "non_null"
                                && relational
                                    .fields
                                    .get(i)
                                    .is_some_and(|f| Arc::ptr_eq(f, member))
                        })
                    })
                })
            {
                proofs.insert(position);
                found = true;
            }
        }
        found
    }

    /// py: line 1234
    fn projections(&self) {
        if !self.view.aggregated {
            return;
        }
        let (view, mut sites) = (&self.view, Vec::new());
        for export in &self.plan.exports {
            if let Some(grouped) = view.grouped.get(&export.r#ref) {
                if view.end(&grouped.input).is_none() {
                    sites.push((&*grouped.r#ref, self.statement.clone()));
                }
                continue;
            }
            match view.projections.get(&export.r#ref) {
                None => sites.push((&*export.r#ref, self.statement.clone())),
                Some(projection)
                    if !matches!(
                        view.expression(&projection.expression),
                        E::ProjectSQLParameterRead(_)
                    ) && literal_of(self.ast, view.expression(&projection.expression))
                        .is_none() =>
                {
                    sites.push((
                        &*projection.r#ref,
                        projection_span(self.ast, &projection.site),
                    ));
                }
                Some(_) => {}
            }
        }
        self.first(11.0, "PIE-B1003", "select_expression_not_admitted", sites);
    }

    /// py: line 1251
    fn keys(&self) {
        let (ast, view, plan) = (self.ast, &self.view, self.plan);
        let keys = (plan.group_keys.iter())
            .filter(|key| {
                !matches!(
                    key.source,
                    GroupKey::ProjectGroupKeyFact(_) | GroupKey::ProjectJoinedGroupKeyOccurrence(_)
                ) || view.field(&key.input).is_none_or(|f| {
                    matches!(
                        _type_name(&view.ports[f]).as_deref(),
                        Some("Bytes" | "UUID")
                    )
                })
            })
            .map(|key| {
                (
                    &*key.r#ref,
                    ast.get(group_key_item(&key.source)).span.clone(),
                )
            })
            .collect();
        self.first(12.0, "PIE-B1003", "group_key_not_admitted", keys);
        let mut orders = Vec::new();
        for item in &plan.order_items {
            if view.key(item).expect("Python raises here").is_none()
                && view.ordered_position(item).is_none()
                && view.math_key(item).is_none()
            {
                let order = &plan.order_expressions
                    [usize::try_from(item.expression.position).expect("a position")];
                orders.push((&*item.r#ref, span_of(ast, order.expression.raw())));
            }
        }
        self.first(13.0, "PIE-B1003", "order_key_not_admitted", orders);
    }

    /// py: line 1279
    fn result_limits(&self) {
        for limit in &self.plan.result_limits {
            if limit.value.is_some_and(|value| value < 0) {
                let at = Some(self.ast.get(limit.clause).span.clone());
                let detail = "limit_not_admitted";
                self.fail(
                    14.0,
                    "PIE-B1003",
                    detail,
                    subject_of(&limit.r#ref),
                    at,
                    vec![],
                );
            }
        }
    }

    /// py: line 1294
    fn environment(&self, limits: &ResourceLimits) {
        let (plan, view) = (self.plan, &self.view);
        let computed = (plan.projections.iter())
            .any(|p| view.direct(view.expression(&p.expression)).is_none());
        let statement: Vec<_> = (self.contract.premises.iter())
            .filter(|p| matches!(p.scope, PremiseScope::Statement))
            .collect();
        let operators = !plan.values_bodies.is_empty()
            || !plan.joins.is_empty()
            || !plan.filters.is_empty()
            || !plan.aggregations.is_empty()
            || !plan.windows.is_empty()
            || !plan.orders.is_empty()
            || !plan.result_limits.is_empty()
            || computed;
        for (rule, key, needed) in [
            (17.0, "operator_environment", operators),
            (18.0, "parameter_protocol", !plan.parameters.is_empty()),
        ] {
            let found: Vec<_> = statement.iter().filter(|p| p.key == key).collect();
            if needed && found.is_empty() {
                self.fail_at(rule, "PIE-B1004", &format!("{key}_premise_missing"));
            } else if needed && !json_is(&found[0].value, lookup(PREMISES, key).expect("a premise"))
            {
                self.fail_at(rule, "PIE-B1005", &format!("{key}_premise_mismatch"));
            }
        }
        let window = plan
            .window_arguments
            .iter()
            .filter(|a| a.parameter.is_some());
        let frames = plan
            .window_policies
            .iter()
            .map(|p| p.frame_parameters.len());
        let limited = plan.result_limits.iter().filter(|l| l.parameter.is_some());
        let reads = self.reads.len() + window.count() + frames.sum::<usize>() + limited.count();
        if reads as i64 > limits.parameters {
            self.fail_at(19.0, "PIE-B1007", "parameter_occurrence_limit_exceeded");
        }
        if plan.sources.is_empty() && !plan.values_bodies.is_empty() {
            let encoding = lookup(PREMISES, "client_encoding").expect("a premise");
            let clients: Vec<_> = statement
                .iter()
                .filter(|p| p.key == "client_encoding")
                .collect();
            if clients.is_empty() {
                self.fail_at(30.0, "PIE-B1004", "client_encoding_premise_missing");
            } else if clients.iter().any(|p| !json_is(&p.value, encoding)) {
                self.fail_at(30.0, "PIE-B1005", "client_encoding_premise_mismatch");
            }
        }
        // an unadmitted plan, which rules 5-14 refuse
        let (nodes, depth) = view.planned().unwrap_or((0, 0));
        // Every tuple member adds an IS NOT NULL test to the WHERE
        // conjunction, even when the original predicate is already deep.
        let tuple_width = plan
            .aggregates
            .iter()
            .filter(|a| {
                a.arguments.len() > 1 && _function(self.ast, a).as_deref() == Some("count_distinct")
            })
            .map(|a| a.arguments.len() as i64)
            .max()
            .unwrap_or(0);
        let ranks = plan
            .aggregate_projections
            .iter()
            .filter(|p| {
                matches!(view.end(&p.input), Some(End::Aggregate(a))
                if matches!(_function(self.ast, &a).as_deref(), Some("first" | "last")))
            })
            .count();
        if plan
            .sources
            .iter()
            .any(|s| _ports(plan, s).len() as i64 > limits.columns)
            || plan
                .values_bodies
                .iter()
                .any(|b| b.columns.len() as i64 > limits.columns)
            || tuple_width > limits.columns
            || plan.exports.len() as i64 > limits.columns
            || (ranks > 0 && (view.ports.len() + ranks) as i64 > limits.columns)
            || plan.joins.len() as i64 >= _INPUTS
            || nodes > limits.nodes
            || depth + tuple_width > DEPTH
        {
            self.fail_at(20.0, "PIE-B1007", "generated_structure_limit_exceeded");
        }
    }

    /// py: line 1337
    fn evidence(
        &self,
    ) -> (
        Arc<ProjectSQLSourceMap>,
        Arc<ProjectSQLTargetAssessmentVerification>,
    ) {
        let ast = self.ast;
        let raised = "Python raises here: a defect, not an outcome";
        let view = inspect_project_sql_plan(ast, self.checked).expect(raised);
        let report = view.requirements(ast).expect(raised).verification.clone();
        let request = prepare_database_target_request(FAMILY, RELEASE).expect(raised);
        // As on the other targets; the command passes no profile, so only
        // `explicit_target_profile_missing` arises there.
        for issue in &request.issues {
            match issue.value() {
                "profile_target_family_or_release_mismatch" => {
                    let detail = "target_profile_conflict";
                    self.fail(
                        15.0,
                        "PIE-B1005",
                        detail,
                        BlockerSubject::Other,
                        None,
                        vec![],
                    );
                }
                "profile_composition_blocked" => {
                    let detail = "requirement_profile_conflict";
                    self.fail(
                        16.0,
                        "PIE-B1006",
                        detail,
                        BlockerSubject::Other,
                        None,
                        vec![],
                    );
                }
                _ => {}
            }
        }
        let source_map = view
            .source_map(ast)
            .expect(raised)
            .verification
            .source_map
            .clone();
        let assessment = (view.target_assessment(ast, &request, Some(&report)))
            .expect(raised)
            .verification
            .clone();
        for aspect in &assessment.assessment.aspects {
            if (aspect.outcomes.iter())
                .any(|state| matches!(state.value(), "exact_negative" | "conflicting_facts"))
            {
                let subject = subject_of(&aspect.entry.subject);
                let detail = "requirement_conflict";
                self.fail(21.0, "PIE-B1006", detail, subject, None, vec![]);
            }
        }
        for obligation in &report.report.summary.enforcement_required {
            let subject = subject_of(&obligation.entry.subject);
            let detail = "requirement_enforcement_missing";
            self.fail(22.0, "PIE-B1006", detail, subject, None, vec![]);
        }
        (source_map, assessment)
    }

    /// py: line 1373
    fn source(&self, source: &ProjectSQLSourceBinding) {
        let (ast, plan) = (self.ast, self.plan);
        let at = || Some(ast.get(source.declaration).span.clone());
        let fail = |rule: f64, code: &str, detail: &str| {
            self.fail(rule, code, detail, subject_of(&source.r#ref), at(), vec![]);
        };
        if _spelling(ast, source.connector) != "sqlite.table" {
            fail(23.0, "PIE-B1001", "source_family_mismatch");
        }
        let owner = source.source.owner();
        let entries: Vec<_> = (self.contract.sources.iter())
            .filter(|s| Arc::ptr_eq(&s.owner, &owner))
            .collect();
        let [entry] = entries.as_slice() else {
            fail(24.0, "PIE-B1001", "source_mapping_missing");
            return;
        };
        let ports = _ports(plan, source);
        let field_span = |port: &ProjectSQLPort| {
            port.field
                .evidence
                .field_def
                .map(|d| ast.get(d).span.clone())
        };
        if !entry
            .fields
            .iter()
            .map(|f| f.ordinal)
            .eq(0..ports.len() as i64)
        {
            let related = (ports.iter().enumerate())
                .filter(|(position, port)| {
                    entry
                        .fields
                        .get(*position)
                        .is_none_or(|f| f.ordinal != *position as i64)
                        && port.field.evidence.field_def.is_some()
                })
                .map(|(_, port)| field_span(port))
                .collect();
            let detail = "contract_fields_mismatch";
            self.fail(
                25.0,
                "PIE-B1001",
                detail,
                subject_of(&source.r#ref),
                at(),
                related,
            );
        }
        let name = &entry.name;
        if entry.namespace != "main"
            || name.contains('.')
            || name.contains('\0')
            || _fold(name).starts_with("sqlite_")
        {
            fail(26.0, "PIE-B1001", "source_identifier_unrepresentable");
        }
        let written = match ast.get(source.connector).arguments.first() {
            Some(Expr::LiteralExpr(id)) => match &ast.get(*id).value {
                LiteralValue::Str(text) => Some(&**text),
                _ => None,
            },
            _ => None,
        };
        if written != Some(name.as_str()) {
            fail(27.0, "PIE-B1001", "contract_relation_mismatch");
        }
        let owned: Vec<_> = (self.contract.premises.iter())
            .filter(|p| matches!(&p.scope, PremiseScope::Source(o) if Arc::ptr_eq(o, &entry.owner)))
            .collect();
        for (rule, (key, detail)) in [28.0, 29.0].into_iter().zip(SOURCE_PREMISES) {
            let values: Vec<_> = owned.iter().filter(|p| p.key == *key).collect();
            if values.is_empty() || values.iter().any(|p| p.value != b"true") {
                fail(rule, "PIE-B1001", detail);
            }
        }
        let clients: Vec<_> = (self.contract.premises.iter())
            .filter(|p| matches!(p.scope, PremiseScope::Statement) && p.key == "client_encoding")
            .collect();
        let encoding = lookup(PREMISES, "client_encoding").expect("a premise");
        if clients.is_empty() {
            fail(30.0, "PIE-B1004", "client_encoding_premise_missing");
        } else if clients.iter().any(|p| !json_is(&p.value, encoding)) {
            fail(30.0, "PIE-B1005", "client_encoding_premise_mismatch");
        }
        let mut folded: HashSet<String> = HashSet::new();
        let mut fields: Vec<_> = entry.fields.iter().collect();
        fields.sort_by_key(|f| f.ordinal);
        for field in fields {
            let port = &ports[usize::try_from(field.ordinal).expect("an ordinal")];
            let place = |rule: f64, code: &str, detail: &str| {
                self.fail(
                    rule,
                    code,
                    detail,
                    subject_of(&port.r#ref),
                    field_span(port),
                    vec![],
                );
            };
            if field.column.contains('\0') || folded.contains(&_fold(&field.column)) {
                place(31.0, "PIE-B1001", "column_identifier_unrepresentable");
            }
            folded.insert(_fold(&field.column));
            let nullable = match port.field.effective_nullability.value() {
                "non_null" => Some(false),
                "nullable" => Some(true),
                _ => None,
            };
            let declared = match member_get(&field.representation, "nullable") {
                Some(Value::Bool(value)) => Some(*value),
                _ => None,
            };
            if nullable.is_none() || declared != nullable {
                place(32.0, "PIE-B1002", "contract_nullability_mismatch");
            }
            if !_fits(_type_name(port).as_deref(), &field.representation) {
                place(33.0, "PIE-B1002", "contract_storage_mismatch");
            }
            let sites: Vec<ProjectSQLSite> = (self.view.refs.values())
                .filter(|(_, read)| Arc::ptr_eq(read, port))
                .map(|(expression, _)| expression.site())
                .collect();
            let domain = member(&field.representation, "domain");
            for premise in &self.contract.premises {
                let scoped = match &premise.scope {
                    PremiseScope::Source(o) => Arc::ptr_eq(o, &entry.owner),
                    PremiseScope::Expression(o, site) => {
                        Arc::ptr_eq(o, &entry.owner) && sites.iter().any(|s| s == site)
                    }
                    PremiseScope::Statement
                    | PremiseScope::CompiledSource(_)
                    | PremiseScope::CompiledExpression(..) => false,
                };
                if !scoped {
                    continue;
                }
                let expected = if premise.key == "value_domain" {
                    Some(domain)
                } else {
                    member_get(domain, &premise.key).filter(|v| !matches!(v, Value::Null))
                };
                if let Some(expected) = expected
                    && !py_eq(&json_value(&premise.value), expected)
                {
                    place(34.0, "PIE-B1005", "field_domain_premise_mismatch");
                }
            }
        }
    }

    /// Each non-null unique key bounds the rows of a single source by
    /// the product of its column domains. Never use a file reader's row
    /// limit: the SQL may also run outside that reader. JOINs can multiply rows.
    fn source_row_bounds(&self) -> Vec<(usize, i128)> {
        let [Input::Table(source)] = &self.view.inputs[..self.view.outer] else {
            return vec![];
        };
        let relational = &source.source.active_properties.relational;
        relational
            .keys
            .iter()
            .enumerate()
            .filter_map(|(position, key)| {
                if key.determinants.is_empty() {
                    return None;
                }
                let rows = key.determinants.iter().try_fold(1i128, |rows, value| {
                    let member = value.members.first()?;
                    let index = relational
                        .fields
                        .iter()
                        .position(|f| Arc::ptr_eq(f, member))?;
                    let port = self.view.ports.get(index)?;
                    if port.field.effective_nullability.value() != "non_null" {
                        return None;
                    }
                    let size = match _type_name(port)?.as_str() {
                        "Int" => {
                            let (low, high) = self.field_bounds(index)?;
                            high - low + 1
                        }
                        "Bool" => 2,
                        _ => return None,
                    };
                    rows.checked_mul(size)
                })?;
                Some((position, rows))
            })
            .collect()
    }

    /// Only the rows that pass WHERE and the aggregate filter contribute.
    /// This never narrows a row expression before it is evaluated.
    fn sign_filter(&self, filter: &ProjectSQLExpression, field: usize) -> bool {
        let view = &self.view;
        match filter {
            E::ProjectSQLBinary(e) if self.ast.get(e.expression).operator == "and" => view
                .children(filter)
                .iter()
                .any(|arg| self.sign_filter(arg, field)),
            E::ProjectSQLComparison(e) => {
                let operator = &self.ast.get(e.expression).operator;
                let left = view.expression(&e.left);
                let right = view.expression(&e.right);
                let zero = |value| literal_of(self.ast, value).and_then(int_literal) == Some(0);
                matches!(operator.as_str(), "<" | "<=" | "==" | ">" | ">=")
                    && ((view.direct(left) == Some(field) && zero(right))
                        || (view.direct(right) == Some(field) && zero(left)))
            }
            _ => false,
        }
    }

    /// A one-sided sum grows in magnitude. For mixed signs, prove every
    /// partial sum fits, or that the argument is itself a grouping key.
    fn sums(&self, sum_keys: &mut BTreeSet<usize>) {
        // A sign or partition proof incurs no key checks. Otherwise retain
        // every sufficient key in source order, including ties between keys.
        let bounds = std::cell::OnceCell::new();
        let mut bounded = |low: i128, high: i128| {
            let mut proved = false;
            for &(position, n) in bounds.get_or_init(|| self.source_row_bounds()) {
                if ranges::inside(&ranges::combine("*", &[(low, high), (n, n)])) {
                    sum_keys.insert(position);
                    proved = true;
                }
            }
            proved
        };
        let mut sites = Vec::new();
        for aggregate in &self.plan.aggregates {
            if !matches!(
                (
                    _function(self.ast, aggregate).as_deref(),
                    aggregate.arguments.len()
                ),
                (Some("sum"), 1) | (Some("filtered_sum"), 2)
            ) {
                continue;
            }
            // Unknown, or rule 9b fails in it: rule 9, 9b or 33 refuses it.
            let argument = self.view.expression(&aggregate.arguments[0]);
            let bounds = self.bounds.borrow()[argument.r#ref()];
            if let Some((low, high)) = bounds
                && self.proved(argument)
                && low < 0
                && 0 < high
                && !self.view.direct(argument).is_some_and(|field| {
                    self.plan
                        .group_keys
                        .iter()
                        .any(|key| self.view.field(&key.input) == Some(field))
                        || self
                            .view
                            .filter("where")
                            .is_some_and(|p| self.sign_filter(p, field))
                        || aggregate
                            .arguments
                            .get(1)
                            .is_some_and(|p| self.sign_filter(self.view.expression(p), field))
                })
                && !bounded(low, high)
            {
                sites.push((&*aggregate.r#ref, call_span(self.ast, aggregate)));
            }
        }
        for window in &self.plan.windows {
            let Some(found) = self.view.window(window).expect("Python raises here") else {
                continue;
            };
            if found.function != "sum" {
                continue;
            }
            let field = found.argument.as_ref().expect("rule 5b: one field").1;
            if let Some((low, high)) = self.field_bounds(field)
                && low < 0
                && 0 < high
                && !found.bounded_sum((low, high))
                && !found
                    .partitions
                    .iter()
                    .any(|(_, key)| *key == WindowKey::Field(field))
                && !self
                    .view
                    .filter("where")
                    .is_some_and(|p| self.sign_filter(p, field))
                && !bounded(low, high)
            {
                let site = _window_site(self.ast, window).unwrap_or_else(|| self.statement.clone());
                sites.push((&*window.r#ref, site));
            }
        }
        self.first(35.0, "PIE-B1004", "sum_range_proof_missing", sites);
    }
}

/// `o.kind.value` of a block operator.
fn operator_kind(operator: &BlockOperator) -> &'static str {
    match operator {
        BlockOperator::ProjectIRLogicalOperatorOccurrence(o) => o.kind.value(),
        BlockOperator::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.kind {
            QueryBlockKind::ProjectIRLogicalOperatorKind(kind) => kind.value(),
            QueryBlockKind::ProjectIRQueryBlockOperatorExtensionKind(kind) => kind.value(),
        },
    }
}

/// `projection.site.occurrence.span`.
fn projection_span(ast: &Ast, site: &ProjectionSite) -> Span {
    use pietto_plan::py::LetBindingOrWhereClauseOrSelectItem as Occurrence;
    use pietto_plan::py::SelectItemOrSatisfyingClause as Aggregated;
    let occurrence = |o: &Occurrence| match o {
        Occurrence::LetBinding(id) => id.raw(),
        Occurrence::WhereClause(id) => id.raw(),
        Occurrence::SelectItem(id) => id.raw(),
    };
    let raw = match site {
        ProjectionSite::ProjectSQLExpressionSite(s) => occurrence(&s.occurrence),
        ProjectionSite::ProjectSQLJoinedSite(s) => occurrence(&s.occurrence),
        ProjectionSite::ProjectSQLAggregateSite(s) => match &s.occurrence {
            Aggregated::SelectItem(id) => id.raw(),
            Aggregated::SatisfyingClause(id) => id.raw(),
        },
    };
    span_of(ast, raw)
}

/// `key.source.item` of a group key.
fn group_key_item(source: &GroupKey) -> Id<GroupByItem> {
    match source {
        GroupKey::ProjectGroupKeyFact(s) => s.item,
        GroupKey::ProjectComputedGroupKeyFact(s) => s.item,
        GroupKey::ProjectJoinedGroupKeyOccurrence(s) => s.item,
        GroupKey::ProjectJoinedComputedGroupKeyOccurrence(s) => s.item,
    }
}

/// `dict.get` of a JSON object.
pub(crate) fn member_get<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    let Value::Object(items) = value else {
        return None;
    };
    (items.iter().rev())
        .find(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some(key)))
        .map(|(_, v)| v)
}

/// `json.loads(data)` of contract bytes, which are canonical JSON.
pub(crate) fn json_value(data: &[u8]) -> Value {
    let text = std::str::from_utf8(data).expect("canonical UTF-8");
    pyvalue::json_read::loads(
        &PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .expect("canonical JSON")
}

/// `json.loads(data) == text`.
fn json_is(data: &[u8], text: &str) -> bool {
    matches!(json_value(data), Value::Str(found) if found.as_str() == Some(text))
}

/// Python's `==` of two JSON values: numbers by value (`True == 1 == 1.0`), objects by their
/// items in any order.
fn py_eq(left: &Value, right: &Value) -> bool {
    fn number(value: &Value) -> Option<Result<PyInt, f64>> {
        match value {
            Value::Bool(b) => Some(Ok(PyInt::from(i64::from(*b)))),
            Value::Int(i) => Some(Ok(i.clone())),
            Value::Float(f) => Some(Err(*f)),
            _ => None,
        }
    }
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| py_eq(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.iter().any(|(k, v)| k == key && py_eq(value, v)))
        }
        _ => match (number(left), number(right)) {
            (Some(Ok(a)), Some(Ok(b))) => contract::int_cmp(&a, &b).is_eq(),
            (Some(Err(a)), Some(Err(b))) => a == b,
            (Some(Ok(i)), Some(Err(f))) | (Some(Err(f)), Some(Ok(i))) => {
                f.is_finite() && f.fract() == 0.0 && format!("{f:.0}") == i.decimal_unlimited()
            }
            _ => false,
        },
    }
}

/// py: `_project/project_sqlite_emission.py:1507`: the contract entry of each input, in alias
/// order.
fn _entries(contract: &SQLiteContract, view: &_View<'_>) -> Vec<Option<Arc<SQLiteSource>>> {
    view.inputs
        .iter()
        .map(|input| input.entry(contract))
        .collect()
}

/// py: `_project/project_sqlite_emission.py:1516`
pub fn _columns_of(entry: &SQLiteSource) -> Vec<String> {
    let mut fields: Vec<_> = entry.fields.iter().collect();
    fields.sort_by_key(|field| field.ordinal);
    fields
        .into_iter()
        .map(|field| field.column.clone())
        .collect()
}

/// A value `_expected_ast` builds: an expression, an aggregate, a group key, or what a key
/// or a grouped output ends at.
enum Built<'p> {
    Expression(&'p ProjectSQLExpression),
    Aggregate(Arc<ProjectSQLAggregate>),
    Key(Arc<ProjectSQLGroupKey>),
    Other,
}

fn built(end: Option<End>) -> Built<'static> {
    match end {
        Some(End::Aggregate(aggregate)) => Built::Aggregate(aggregate),
        Some(End::Key(key)) => Built::Key(key),
        _ => Built::Other,
    }
}

/// The nested builders of `_expected_ast`: parameters are numbered by first read in
/// rendering order, which is the order the AST is built in.
struct Builder<'v, 'a> {
    view: &'v _View<'a>,
    subjects: &'v mut Subjects,
    numbers: IndexMap<i64, i64>,
}

impl Builder<'_, '_> {
    fn number(&mut self, r#ref: &Arc<Ref>) -> Subject {
        number(self.subjects, r#ref)
    }

    fn parameter(&mut self, parameter: i64, subject: &Arc<Ref>) -> Arc<SQLiteParameter> {
        let next = self.numbers.len() as i64 + 1;
        Arc::new(SQLiteParameter {
            number: *self.numbers.entry(parameter).or_insert(next),
            parameter,
            subject: self.number(subject),
        })
    }

    fn count(&mut self, count: Count<i64>, subject: &Arc<Ref>) -> Count {
        match count {
            Count::Static(value) => Count::Static(value),
            Count::Parameter(ordinal) => Count::Parameter(self.parameter(ordinal, subject)),
        }
    }

    fn aggregate(
        &mut self,
        found: &ProjectSQLAggregate,
        subject: &Arc<Ref>,
    ) -> Got<SQLiteExpression> {
        let function = _function(self.view.ast, found).unwrap_or_else(|| "None".to_owned());
        ensure(has(FUNCTIONS, &function))?;
        let mut arguments = found
            .arguments
            .iter()
            .map(|argument| self.value(Built::Expression(self.view.expression(argument))));
        let argument = arguments.next().transpose()?;
        let second_argument = arguments.next().transpose()?;
        let remaining_arguments = arguments.collect::<Got<Vec<_>>>()?;
        let authored = &self
            .view
            .ast
            .get(aggregate_call(self.view.ast, &found.source))
            .aggregate_order_by;
        ensure(authored.len() == found.order_by.len())?;
        let mut order_by = Vec::new();
        for (item, expression) in authored.iter().zip(&found.order_by) {
            let descending = match self.view.ast.get(*item).direction.as_deref() {
                None | Some("asc") => false,
                Some("desc") => true,
                _ => return Err(Missing),
            };
            let value = self.value(Built::Expression(self.view.expression(expression)))?;
            let owner = self.number(expression);
            order_by.push(self.key(value, Some(descending), owner)?);
        }
        let collate = matches!(function.as_str(), "count_distinct" | "min" | "max")
            && self.text(argument.as_ref())?;
        let subject = self.number(subject);
        let first = found.arguments.first().map(|a| self.view.expression(a));
        Ok(SQLiteExpression::SQLiteAggregate(Arc::new(
            SQLiteAggregate {
                function: accumulator(function, first.and_then(_tag).as_deref()),
                argument,
                second_argument,
                remaining_arguments,
                order_by,
                collate,
                subject,
            },
        )))
    }

    fn value(&mut self, node: Built<'_>) -> Got<SQLiteExpression> {
        let view = self.view;
        let node = match node {
            Built::Aggregate(found) => return self.aggregate(&found, &found.r#ref),
            Built::Key(key) => {
                let field = view.field(&key.input).ok_or(Missing)?;
                let subject = self.number(&key.r#ref);
                return Ok(SQLiteExpression::SQLiteColumn(view.column(field, subject)));
            }
            Built::Other => return Err(Missing),
            Built::Expression(node) => node,
        };
        let subject = node.r#ref();
        match node {
            // A `having` read of a selected key or aggregate, written as that key or
            // aggregate, never as its output alias.
            E::ProjectSQLResultReference(e) => match view.end(&e.port) {
                Some(End::Aggregate(found)) => return self.aggregate(&found, subject),
                Some(End::Key(found)) => {
                    let field = view.field(&found.input).ok_or(Missing)?;
                    let subject = self.number(subject);
                    return Ok(SQLiteExpression::SQLiteColumn(view.column(field, subject)));
                }
                _ => return Err(Missing),
            },
            E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLAnyReference(_) => {
                let field = view.direct(node).ok_or(Missing)?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteColumn(view.column(field, subject)));
            }
            E::ProjectSQLAny(e) => {
                let alias = *view.uses.get(&e.r#use).ok_or(Missing)?;
                let predicate = self.value(Built::Expression(view.expression(&e.predicate)))?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteExists(Arc::new(SQLiteExists {
                    input: alias as i64,
                    predicate,
                    subject,
                })));
            }
            E::ProjectSQLLiteral(e) => {
                let value = view.ast.get(e.expression).value.clone();
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                    value,
                    subject,
                })));
            }
            E::ProjectSQLParameterRead(e) => {
                let node = self.parameter(e.parameter.ordinal, subject);
                return Ok(SQLiteExpression::SQLiteParameter(node));
            }
            _ => {}
        }
        let children = view.children(node);
        if let Some((function, text)) = view.scalar(node) {
            return Ok(SQLiteExpression::SQLiteScalar(Arc::new(SQLiteScalar {
                function: function.to_owned(),
                arguments: children
                    .into_iter()
                    .map(|arg| self.value(Built::Expression(arg)))
                    .collect::<Got<_>>()?,
                text,
                subject: self.number(subject),
            })));
        }
        let operator = view.arithmetic(node);
        if let Some(operator) = operator {
            if ARITHMETIC.contains(&operator.as_str()) && children.len() == 2 {
                let left = self.value(Built::Expression(children[0]))?;
                let right = self.value(Built::Expression(children[1]))?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteArithmetic(Arc::new(
                    SQLiteArithmetic {
                        operator,
                        left,
                        right,
                        subject,
                    },
                )));
            }
            let [operand] = children.as_slice() else {
                return Err(Missing);
            };
            let operand = self.value(Built::Expression(operand))?;
            let subject = self.number(subject);
            return Ok(if operator == "abs" {
                SQLiteExpression::SQLiteAbs(Arc::new(SQLiteAbs { operand, subject }))
            } else {
                SQLiteExpression::SQLiteNegative(Arc::new(SQLiteNegative { operand, subject }))
            });
        }
        match node {
            E::ProjectSQLComparison(e) => {
                let [left, right] = children.as_slice() else {
                    return Err(Missing);
                };
                let operator = lookup(OPERATORS, &view.ast.get(e.expression).operator)
                    .ok_or(Missing)?
                    .to_owned();
                let collate = binary_collation(_tag(left).as_deref());
                let tag = view.compared(&children);
                let left = self.compared(left, tag.as_deref())?;
                let right = self.compared(right, tag.as_deref())?;
                let subject = self.number(subject);
                Ok(SQLiteExpression::SQLiteComparison(Arc::new(
                    SQLiteComparison {
                        operator,
                        left,
                        right,
                        collate,
                        subject,
                    },
                )))
            }
            E::ProjectSQLBetween(_) => {
                let [value, lower, upper] = children.as_slice() else {
                    return Err(Missing);
                };
                let tag = view.tested(&children);
                Ok(SQLiteExpression::SQLiteBetween(Arc::new(SQLiteBetween {
                    collate: binary_collation(_tag(value).as_deref()),
                    value: self.compared(value, tag.as_deref())?,
                    lower: self.compared(lower, tag.as_deref())?,
                    upper: self.compared(upper, tag.as_deref())?,
                    subject: self.number(subject),
                })))
            }
            E::ProjectSQLMembership(e) => {
                let tag = view.tested(&children);
                let (value, options) = children.split_first().ok_or(Missing)?;
                Ok(SQLiteExpression::SQLiteMembership(Arc::new(
                    SQLiteMembership {
                        collate: binary_collation(_tag(value).as_deref()),
                        value: self.compared(value, tag.as_deref())?,
                        options: options
                            .iter()
                            .map(|option| self.compared(option, tag.as_deref()))
                            .collect::<Got<_>>()?,
                        negated: view.ast.get(e.expression).negated,
                        subject: self.number(subject),
                    },
                )))
            }
            E::ProjectSQLBinary(e) => {
                let [left, right] = children.as_slice() else {
                    return Err(Missing);
                };
                let operator = lookup(LOGICAL, &view.ast.get(e.expression).operator)
                    .ok_or(Missing)?
                    .to_owned();
                let left = self.value(Built::Expression(left))?;
                let right = self.value(Built::Expression(right))?;
                let subject = self.number(subject);
                Ok(SQLiteExpression::SQLiteLogical(Arc::new(SQLiteLogical {
                    operator,
                    left,
                    right,
                    subject,
                })))
            }
            E::ProjectSQLUnary(_) | E::ProjectSQLIsNull(_) => {
                let [operand] = children.as_slice() else {
                    return Err(Missing);
                };
                let operand = self.value(Built::Expression(operand))?;
                let subject = self.number(subject);
                Ok(match node {
                    E::ProjectSQLIsNull(e) => {
                        let negated = view.ast.get(e.expression).negated;
                        SQLiteExpression::SQLiteIsNull(Arc::new(SQLiteIsNull {
                            operand,
                            negated,
                            subject,
                        }))
                    }
                    _ => SQLiteExpression::SQLiteNot(Arc::new(SQLiteNot { operand, subject })),
                })
            }
            _ => Err(Missing),
        }
    }

    /// `node`, where a `Text` literal beside a `Date` or `Timestamp` (`tag`) is the value it
    /// spells, which renders in the stored values' fixed width.
    fn compared(
        &mut self,
        node: &ProjectSQLExpression,
        tag: Option<&str>,
    ) -> Got<SQLiteExpression> {
        if let (Some(tag @ ("Date" | "Timestamp")), Some(LiteralValue::Str(text))) =
            (tag, literal_of(self.view.ast, node))
        {
            let value = _temporal(tag, text).ok_or(Missing)?;
            let subject = self.number(node.r#ref());
            return Ok(SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                value,
                subject,
            })));
        }
        self.value(Built::Expression(node))
    }

    fn text(&self, column: Option<&SQLiteExpression>) -> Got<bool> {
        let Some(SQLiteExpression::SQLiteColumn(column)) = column else {
            // A civil MIN or MAX keeps its argument's text, which it collates.
            return Ok(
                matches!(column, Some(SQLiteExpression::SQLiteAggregate(agg))
                if agg.function == "string_agg"
                    || (matches!(agg.function.as_str(), "min" | "max") && agg.collate)),
            );
        };
        let position = *self
            .view
            .positions
            .get(&(column.input, column.field))
            .ok_or(Missing)?;
        Ok(binary_collation(
            _type_name(&self.view.ports[position]).as_deref(),
        ))
    }

    fn key(
        &mut self,
        column: SQLiteExpression,
        descending: Option<bool>,
        subject: Subject,
    ) -> Got<Arc<SQLiteKey>> {
        let collate = self.text(Some(&column))?;
        Ok(Arc::new(SQLiteKey {
            value: column,
            collate,
            descending,
            subject,
        }))
    }

    fn window_key(&mut self, key: &WindowKey, subject: Subject) -> Got<SQLiteExpression> {
        match key {
            WindowKey::Field(field) => Ok(SQLiteExpression::SQLiteColumn(
                self.view.column(*field, subject),
            )),
            WindowKey::Expression(r) => self.value(Built::Expression(self.view.expression(r))),
        }
    }
    fn window(&mut self, found: &ProjectSQLWindow) -> Got<SQLiteExpression> {
        let view = self.view;
        let admitted = view.window(found)?.ok_or(Missing)?;
        // The placeholders are numbered in rendering order: the arguments, then the frame.
        let argument = (admitted.argument.as_ref())
            .map(|(r#use, field)| view.column(*field, self.number(r#use)));
        let count = (admitted.count).map(|(n, r)| (self.count(n, &r), self.number(&r)));
        let default = admitted.default.map(|(default, r)| match default {
            LagDefault::Literal(literal) => {
                SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                    value: view.ast.get(literal).value.clone(),
                    subject: self.number(&r),
                }))
            }
            LagDefault::Parameter(parameter) => {
                SQLiteExpression::SQLiteParameter(self.parameter(parameter, &r))
            }
        });
        let mut partition_by = Vec::new();
        for (r#use, field) in &admitted.partitions {
            let subject = self.number(r#use);
            let column = self.window_key(field, subject)?;
            partition_by.push(self.key(column, None, subject)?);
        }
        let mut order_by = Vec::new();
        for (r#use, field, descending) in &admitted.orders {
            let subject = self.number(r#use);
            let column = self.window_key(field, subject)?;
            order_by.push(self.key(column, Some(*descending), subject)?);
        }
        let frame = admitted.frame.map(|(unit, start, end)| {
            let mut bound = |(kind, offset): Bound<i64>| {
                (kind, offset.map(|offset| self.count(offset, &found.policy)))
            };
            Arc::new(SQLiteFrame {
                unit,
                start: bound(start),
                end: bound(end),
                subject: self.number(&found.policy),
            })
        });
        let read = admitted.argument.as_ref();
        let tag = read.and_then(|(_, field)| _type_name(&view.ports[*field]));
        Ok(SQLiteExpression::SQLiteWindow(Arc::new(SQLiteWindow {
            function: accumulator(admitted.function, tag.as_deref()),
            argument,
            count,
            default,
            partition_by,
            order_by,
            frame,
            subject: self.number(&found.r#ref),
        })))
    }
}

/// py: `_project/project_sqlite_emission.py:1520`: the statement the plan admits; parameters
/// are numbered by first read in rendering order, which is the order the AST is built in.
pub fn _expected_ast(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    contract: &SQLiteContract,
    subjects: &mut Subjects,
) -> Got<SQLiteSelect> {
    let view = _View::new(ast, plan);
    let entries = _entries(contract, &view);
    let mut values = BTreeMap::new();
    for (alias, input) in view.inputs.iter().enumerate() {
        if let Input::Values(body) = input {
            values.insert(
                alias,
                inputs::literal_rows(plan, body, subjects).ok_or(Missing)?,
            );
        }
    }
    let mut builder = Builder {
        view: &view,
        subjects,
        numbers: IndexMap::new(),
    };
    let distinct = match plan.distincts.as_slice() {
        [] => None,
        [d] if view.distinct_fields() => Some(builder.number(&d.r#ref)),
        _ => return Err(Missing),
    };
    let mut results = Vec::new();
    for export in &plan.exports {
        let (subject, value) = if let Some(body) = inputs::root(plan) {
            let field = *view.index.get(&export.r#ref).ok_or(Missing)?;
            let key = body.columns.get(field).ok_or(Missing)?;
            (
                key,
                SQLiteExpression::SQLiteColumn(view.column(field, builder.number(key))),
            )
        } else if let Some(grouped) = view.grouped.get(&export.r#ref) {
            (
                &grouped.r#ref,
                builder.value(built(view.end(&grouped.input)))?,
            )
        } else if let Some(windowed) = view.windowed.get(&export.r#ref) {
            let window = view.windows.get(&windowed.window).ok_or(Missing)?;
            (&windowed.r#ref, builder.window(window)?)
        } else {
            let projection = view.projections.get(&export.r#ref).ok_or(Missing)?;
            let expression = view.expression(&projection.expression);
            (
                &projection.r#ref,
                builder.value(Built::Expression(expression))?,
            )
        };
        results.push(Arc::new(SQLiteResult {
            collate: distinct.is_some() && builder.text(Some(&value))?,
            value,
            label: export.identity.name.clone(),
            subject: builder.number(subject),
            export: builder.number(&export.r#ref),
        }));
    }
    let mut r#where = None;
    for filter in plan
        .filters
        .iter()
        .filter(|f| filter_role(&f.site) == "where")
    {
        let right = builder.value(Built::Expression(view.expression(&filter.predicate)))?;
        r#where = Some(match r#where {
            None => right,
            Some(left) => SQLiteExpression::SQLiteLogical(Arc::new(SQLiteLogical {
                operator: "AND".to_owned(),
                left,
                right,
                subject: builder.number(&filter.predicate),
            })),
        });
    }
    let mut group_by = Vec::new();
    for key in &plan.group_keys {
        let column = builder.value(Built::Key(key.clone()))?;
        let subject = builder.number(&key.r#ref);
        group_by.push(builder.key(column, None, subject)?);
    }
    let having = match view.filter("satisfying") {
        None => None,
        Some(node) => Some(builder.value(Built::Expression(node))?),
    };
    let qualify = if let Some(predicate) = view.filter("qualify") {
        let q = view.qualification().ok_or(Missing)?;
        Some(SQLiteQualify {
            position: q.position,
            reference: builder.number(q.reference),
            operator: q.operator.to_owned(),
            bound: builder.value(Built::Expression(q.bound))?,
            subject: builder.number(predicate.r#ref()),
        })
    } else {
        None
    };
    let mut order_by = Vec::new();
    for item in &plan.order_items {
        let descending = item.source.direction.value() == "desc";
        if let Some(index) = view.ordered_position(item) {
            let subject = builder.number(&item.r#ref);
            order_by.push(Arc::new(SQLiteKey {
                value: SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                    value: LiteralValue::Int(PyInt::from(index as i64 + 1)),
                    subject,
                })),
                collate: _type_name(&plan.exports[index]).as_deref() == Some("Text"),
                descending: Some(descending),
                subject,
            }));
            continue;
        }
        if let Some((op, i)) = view.math_key(item) {
            let subject = builder.number(&item.r#ref);
            let source = SQLiteExpression::SQLiteColumn(view.column(i, subject));
            let value = match op {
                IntKey::Negate => SQLiteExpression::SQLiteNegative(Arc::new(SQLiteNegative {
                    operand: source,
                    subject,
                })),
                IntKey::Binary(op, n) => {
                    SQLiteExpression::SQLiteArithmetic(Arc::new(SQLiteArithmetic {
                        operator: op.to_owned(),
                        left: source,
                        right: SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                            value: LiteralValue::Int(PyInt::from(n)),
                            subject,
                        })),
                        subject,
                    }))
                }
            };
            order_by.push(builder.key(value, Some(descending), subject)?);
            continue;
        }
        let found = view.key(item)?;
        let column = match found {
            Some(End::Field(r#ref)) => {
                let subject = builder.number(&item.r#ref);
                SQLiteExpression::SQLiteColumn(view.column(view.index[&r#ref], subject))
            }
            found => builder.value(built(found))?,
        };
        let subject = builder.number(&item.r#ref);
        order_by.push(builder.key(column, Some(descending), subject)?);
    }
    let limit = (plan.result_limits.first())
        .map(|found| {
            let value = match &found.parameter {
                None => Count::Static(found.value.ok_or(Missing)?),
                Some(read) => Count::Parameter(read.parameter.ordinal),
            };
            Ok(Arc::new(SQLiteLimit {
                value: builder.count(value, &found.r#ref),
                subject: builder.number(&found.r#ref),
            }))
        })
        .transpose()?;
    let mut joins = Vec::new();
    for (alias, join) in (1..).zip(&view.joins) {
        let on = join
            .on
            .as_ref()
            .map(|on| builder.value(Built::Expression(view.expression(on))))
            .transpose()?;
        let joined = view.inputs.get(alias).ok_or(Missing)?;
        let (table, columns) = joined.table(entries.get(alias).ok_or(Missing)?.as_ref())?;
        let (kind, _) = _join(join.kind).ok_or(Missing)?;
        let source = joined.id();
        joins.push(Arc::new(SQLiteJoin {
            kind: kind.to_owned(),
            table,
            columns,
            on,
            subject: builder.number(&join.r#ref),
            source: builder.number(source),
        }));
    }
    let mut nested = Vec::new();
    for (alias, input) in view.inputs.iter().enumerate().skip(view.outer) {
        let (table, columns) = input.table(entries.get(alias).ok_or(Missing)?.as_ref())?;
        let source = builder.number(input.id());
        nested.push(Arc::new(SQLiteNested {
            table,
            columns,
            source,
        }));
    }
    let first = view.inputs.first().ok_or(Missing)?;
    let (table, columns) = first.table(entries.first().ok_or(Missing)?.as_ref())?;
    let scope = (builder.subjects)
        .insert_full(SubjectObject::ProjectSQLPlanScope(plan.scope.clone()))
        .0;
    Ok(SQLiteSelect {
        qualify,
        values,
        distinct,
        table,
        columns,
        results,
        r#where,
        group_by,
        having,
        order_by,
        limit,
        subject: scope,
        source: builder.number(first.id()),
        joins,
        nested,
    })
}

/// py: `_project/project_sqlite_emission.py:1682`
pub fn _labels(plan: &ProjectSQLPlan) -> Vec<String> {
    plan.exports
        .iter()
        .map(|export| export.identity.name.clone())
        .collect()
}

/// The plan ref a subject numbers, else None (the plan scope).
fn subject_ref(subjects: &Subjects, subject: Subject) -> Option<&Arc<Ref>> {
    match subjects.get_index(subject) {
        Some(SubjectObject::ProjectSQLPlanRef(r#ref)) => Some(r#ref),
        _ => None,
    }
}

/// The header parameter that a parameter node reads.
fn parameter_of<'p>(
    plan: &'p ProjectSQLPlan,
    node: &SQLiteParameter,
) -> Got<&'p Arc<ProjectSQLQueryParameter>> {
    let position = usize::try_from(node.parameter).map_err(|_| Missing)?;
    plan.parameters.get(position).ok_or(Missing)
}

/// py: `_project/project_sqlite_emission.py:1686`: the AST's own SQL rules, over the plan's
/// `Text` fields and parameters, and its size as counted from the plan.
pub fn _holds(ast: &Ast, statement: &SQLiteSelect, plan: &ProjectSQLPlan) -> Got<bool> {
    let view = _View::new(ast, plan);
    let fields = (view.ports.iter().enumerate())
        .filter(|(_, port)| binary_collation(_type_name(port).as_deref()))
        .map(|(k, _)| view.places[k])
        .collect();
    let mut texts = BTreeSet::new();
    for node in _parameters(statement) {
        if binary_collation(Some(&parameter_of(plan, &node)?.tag)) {
            texts.insert(node.number);
        }
    }
    Ok(ast_rules_hold(statement, &_labels(plan), &fields, &texts)
        && size(statement) == view.planned()?)
}

/// py: `_project/project_sqlite_emission.py:1707`: each parameter node in rendering order.
pub fn _parameters(ast: &SQLiteSelect) -> Vec<Arc<SQLiteParameter>> {
    (nodes(ast).into_iter())
        .filter_map(|node| match node {
            SQLiteExpression::SQLiteParameter(parameter) => Some(parameter),
            _ => None,
        })
        .collect()
}

/// Every node that may hold a parameter, as often as the SQL writes it and in that order: neither
/// an ON nor a key does.
fn nodes(ast: &SQLiteSelect) -> Vec<SQLiteExpression> {
    let mut found = Vec::new();
    let mut pending: Vec<_> = ast
        .results
        .iter()
        .map(|r| r.value.clone())
        .chain(ast.r#where.clone())
        .chain(ast.having.clone())
        .chain(ast.qualify.iter().map(|q| q.bound.clone()))
        .chain(
            (ast.limit.iter())
                .filter_map(|limit| limit.value.parameter().cloned())
                .map(SQLiteExpression::SQLiteParameter),
        )
        .collect();
    pending.reverse();
    while let Some(node) = pending.pop() {
        pending.extend(super::project_sqlite_sql::repeated(&node).cloned());
        pending.extend(
            super::project_sqlite_sql::_children(&node)
                .into_iter()
                .rev(),
        );
        found.push(node);
    }
    found
}

/// The parameters that give a `substr` index, a window count, a frame offset or a LIMIT, in
/// rendering order, each with the least value that its place admits; every binding checks them.
pub fn counts(ast: &SQLiteSelect) -> Vec<(Arc<SQLiteParameter>, i64)> {
    let mut found = Vec::new();
    let mut keep = |parameter: Option<&Arc<SQLiteParameter>>, least| {
        found.extend(parameter.map(|node| (node.clone(), least)));
    };
    for node in nodes(ast) {
        match &node {
            SQLiteExpression::SQLiteScalar(call) if call.function == "substr" => {
                for (index, least) in call.arguments.iter().skip(1).zip([1, 0]) {
                    if let SQLiteExpression::SQLiteParameter(parameter) = index {
                        keep(Some(parameter), least);
                    }
                }
            }
            SQLiteExpression::SQLiteWindow(window) => {
                if let Some((count, _)) = &window.count {
                    let positive = matches!(window.function.as_str(), "ntile" | "nth_value");
                    keep(count.parameter(), i64::from(positive));
                }
                if let Some(frame) = &window.frame {
                    for (_, offset) in [&frame.start, &frame.end] {
                        keep(offset.as_ref().and_then(Count::parameter), 0);
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(limit) = &ast.limit {
        keep(limit.value.parameter(), 0);
    }
    found
}

/// py: `_project/project_sqlite_emission.py:1727` (a plan ref, else the selected plan).
pub fn _ref(value: Option<&Ref>) -> Value {
    match value {
        Some(r#ref) => object(vec![
            ("kind", string(r#ref.kind.value())),
            ("position", Value::Int(PyInt::from(r#ref.position))),
        ]),
        None => object(vec![
            ("kind", string("selected_plan")),
            ("position", Value::Int(PyInt::from(0))),
        ]),
    }
}

/// py: `_project/project_sqlite_emission.py:1735` (of a source map position).
pub fn _location(value: &ProjectSQLSourcePosition) -> Value {
    let int = |v: Option<i64>| v.map_or(Value::Null, |v| Value::Int(PyInt::from(v)));
    object(vec![
        ("path", value.path.as_ref().map_or(Value::Null, string)),
        ("line", int(value.line)),
        ("column", int(value.column)),
        ("end_line", int(value.end_line)),
        ("end_column", int(value.end_column)),
    ])
}

fn string(text: impl Into<PyStr>) -> Value {
    Value::Str(text.into())
}

/// py: `_project/project_sqlite_emission.py:1744`
pub fn _int_range(low: i128, high: i128) -> Value {
    object(vec![
        ("kind", string("int_range")),
        ("min", string(low.to_string())),
        ("max", string(high.to_string())),
    ])
}

/// py: `_project/project_sqlite_emission.py:1748`: the domain of a computed `tag` value; an
/// Int literal (`value`) is its own range.
pub fn _domain(tag: &str, value: Option<i128>, width: Option<i64>) -> Value {
    match tag {
        "Int" => match value {
            None => _int_range(i128::from(i64::MIN), i128::from(MAX_INT)),
            Some(value) => _int_range(value, value),
        },
        "Text" => {
            let mut items = vec![
                ("kind", string("text")),
                (
                    "max_characters",
                    width.map_or(Value::Null, |w| Value::Int(PyInt::from(w))),
                ),
            ];
            items.extend(_TEXT.iter().map(|(key, value)| (*key, string(*value))));
            object(items)
        }
        "Bool" => object(vec![("kind", string("bool01"))]),
        "Date" => object(vec![("kind", string("date"))]),
        "Timestamp" => object(vec![("kind", string("timestamp"))]),
        "UUID" => object(vec![
            ("kind", string("uuid")),
            ("encoding", string("standard_bytes")),
        ]),
        _ => object(vec![
            ("kind", string("finite_float")),
            ("format", string("binary64")),
        ]),
    }
}

/// `representation | {key: value}`: replaced in place, else appended.
fn with(value: &Value, key: &str, item: Value) -> Value {
    let Value::Object(items) = value else {
        return value.clone();
    };
    let mut items = items.clone();
    match (items.iter_mut()).find(|(k, _)| matches!(k, Key::Str(k) if k.as_str() == Some(key))) {
        Some((_, v)) => *v = item,
        None => items.push((Key::Str(PyStr::from(key)), item)),
    }
    Value::Object(items)
}

/// The representation of the contract field one column reads.
fn field_representation(
    view: &_View<'_>,
    entries: &[Option<Arc<SQLiteSource>>],
    column: &SQLiteColumn,
) -> Got<Value> {
    let alias = usize::try_from(column.input).map_err(|_| Missing)?;
    if let Some(Input::Values(body)) = view.inputs.get(alias) {
        let r = body
            .columns
            .get(usize::try_from(column.field).map_err(|_| Missing)?)
            .ok_or(Missing)?;
        let field = &view
            .plan
            .values_columns
            .iter()
            .find(|c| c.r#ref == *r)
            .ok_or(Missing)?
            .source;
        let tag = &field.logical_type;
        return Ok(object(vec![
            (
                "storage",
                object(vec![(
                    "kind",
                    string(lookup(STORAGES, tag).ok_or(Missing)?),
                )]),
            ),
            ("nullable", Value::Bool(field.nullable)),
            ("domain", _domain(tag, None, None)),
        ]));
    }
    let entry = entries.get(alias).and_then(Option::as_ref).ok_or(Missing)?;
    let field = entry
        .fields
        .iter()
        .rev()
        .find(|f| f.ordinal == column.field)
        .ok_or(Missing)?;
    Ok(field.representation.clone())
}

fn subject_value(subjects: &Subjects, subject: Subject) -> Value {
    _ref(subject_ref(subjects, subject).map(|r| &**r))
}

/// py: `_project/project_sqlite_emission.py:1763`: each result column: its type,
/// representation and correspondence.
pub fn _columns(artifact: &SQLiteArtifact) -> Got<Vec<Value>> {
    let ast = &*artifact.arena;
    let plan = artifact.plan().ok_or(Missing)?;
    let subjects = &artifact.subjects;
    let view = _View::new(ast, plan);
    let entries = _entries(&artifact.contract, &view);
    let joined = !view.joins.is_empty();
    let int_range = |low: i128| _int_range(low, i128::from(MAX_INT));
    let mut columns = Vec::new();
    ensure(artifact.ast.results.len() == plan.exports.len())?;
    for (position, (result, export)) in artifact.ast.results.iter().zip(&plan.exports).enumerate() {
        let value = &result.value;
        let tag = _type_name(export);
        // A nullability that `check` leaves unknown, as a comparison's, may be NULL, so the
        // `sqlite_file` route's Arrow schema must allow it.
        let nullable = export.field.effective_nullability.value() != "non_null";
        let computed = |storage: &str, domain: Value| {
            object(vec![
                ("storage", object(vec![("kind", string(storage))])),
                ("nullable", Value::Bool(nullable)),
                ("domain", domain),
            ])
        };
        let read = |argument: &Option<SQLiteExpression>| -> Got<(String, Value)> {
            let Some(SQLiteExpression::SQLiteColumn(argument)) = argument else {
                return Err(Missing);
            };
            let read = field_representation(&view, &entries, argument)?;
            let storage = member_get(&read, "storage").and_then(|s| member_get(s, "kind"));
            let Some(Value::Str(storage)) = storage else {
                return Err(Missing);
            };
            let domain = member_get(&read, "domain").ok_or(Missing)?.clone();
            Ok((storage.as_str().ok_or(Missing)?.to_owned(), domain))
        };
        let storage_of = |tag: &Option<String>| -> Got<&'static str> {
            lookup(STORAGES, tag.as_deref().ok_or(Missing)?).ok_or(Missing)
        };
        let mut correspondence: Vec<(&str, Value)>;
        let representation = match value {
            SQLiteExpression::SQLiteColumn(column) => {
                let entry = entries
                    .get(usize::try_from(column.input).map_err(|_| Missing)?)
                    .ok_or(Missing)?;
                let mut representation = field_representation(&view, &entries, column)?;
                let place = *view
                    .positions
                    .get(&(column.input, column.field))
                    .ok_or(Missing)?;
                correspondence = if let Some(entry) = entry {
                    vec![
                        ("source", entry.selector.clone()),
                        ("field", Value::Int(PyInt::from(column.field))),
                        ("source_port", _ref(Some(&view.ports[place].r#ref))),
                    ]
                } else {
                    let Some(Input::Values(body)) = view.inputs.get(column.input as usize) else {
                        return Err(Missing);
                    };
                    vec![(
                        "values_column",
                        _ref(Some(
                            body.columns.get(column.field as usize).ok_or(Missing)?,
                        )),
                    )]
                };
                if joined {
                    // The plan carries nullability for the unmatched side of an outer join.
                    representation = with(&representation, "nullable", Value::Bool(nullable));
                    correspondence.push(("join_port", _ref(Some(&view.ends[place]))));
                }
                if view.aggregated {
                    correspondence.push(("group_key", subject_value(subjects, column.subject)));
                } else if !joined && inputs::root(plan).is_none() {
                    let projection = view.projections.get(&export.r#ref).ok_or(Missing)?;
                    correspondence.push(("input_port", _ref(projection.input_port.as_deref())));
                }
                representation
            }
            SQLiteExpression::SQLiteAggregate(aggregate) => {
                ensure(tag.is_some())?;
                let (storage, domain) = match aggregate.function.as_str() {
                    "count" | "count_distinct" | "filtered_count" => {
                        ("sqlite_integer".to_owned(), int_range(0))
                    }
                    "min" | "max" | "first" | "last"
                        if matches!(
                            aggregate.argument,
                            Some(SQLiteExpression::SQLiteColumn(_))
                        ) =>
                    {
                        read(&aggregate.argument)?
                    }
                    // A computed argument may extend beyond the source field's domain.
                    _ => (
                        storage_of(&tag)?.to_owned(),
                        _domain(tag.as_deref().ok_or(Missing)?, None, None),
                    ),
                };
                correspondence = vec![("aggregate", subject_value(subjects, aggregate.subject))];
                computed(&storage, domain)
            }
            SQLiteExpression::SQLiteWindow(window) => {
                ensure(tag.is_some())?;
                let (storage, domain) = match window.function.as_str() {
                    "min" | "max" | "first_value" | "last_value" | "nth_value" | "lag" | "lead"
                        if window.default.as_ref().is_none_or(|d| {
                            matches!(d, SQLiteExpression::SQLiteLiteral(l)
                                    if matches!(l.value, LiteralValue::None))
                        }) =>
                    {
                        read(&window.argument.clone().map(SQLiteExpression::SQLiteColumn))?
                    }
                    // A boundary default may lie outside the source field's domain.
                    function => (
                        storage_of(&tag)?.to_owned(),
                        match function {
                            "sum" | "avg" | "float_sum" | "float_avg" | "percent_rank"
                            | "cume_dist" | "lag" | "lead" => {
                                _domain(tag.as_deref().ok_or(Missing)?, None, None)
                            }
                            "count" => int_range(0),
                            _ => int_range(1),
                        },
                    ),
                };
                correspondence = vec![("window", subject_value(subjects, window.subject))];
                computed(&storage, domain)
            }
            other => {
                let tag_name = tag.as_deref().ok_or(Missing)?;
                let literal = match other {
                    SQLiteExpression::SQLiteLiteral(literal) => Some(&literal.value),
                    _ => None,
                };
                let width = match literal {
                    Some(LiteralValue::Str(text)) => Some(text.chars().count() as i64),
                    _ => None,
                };
                let value = match literal {
                    Some(literal) if tag_name == "Int" => {
                        Some(int_literal(literal).ok_or(Missing)?)
                    }
                    _ => None,
                };
                correspondence = vec![("expression", subject_value(subjects, other.subject()))];
                computed(storage_of(&tag)?, _domain(tag_name, value, width))
            }
        };
        correspondence.extend([
            ("export", _ref(Some(&export.r#ref))),
            ("projection", subject_value(subjects, result.subject)),
            ("sql_symbol", Value::Int(PyInt::from(position as i64))),
        ]);
        let logical = object(vec![
            ("kind", string("builtin")),
            ("name", tag.as_deref().map_or(Value::Null, string)),
            ("parameters", Value::Null),
        ]);
        columns.push(object(vec![
            ("ordinal", Value::Int(PyInt::from(position as i64))),
            ("label", string(&result.label)),
            ("logical_type", logical),
            (
                "nullable",
                member_get(&representation, "nullable")
                    .ok_or(Missing)?
                    .clone(),
            ),
            ("representation", representation),
            ("correspondence", object(correspondence)),
        ]));
    }
    Ok(columns)
}

/// py: `_project/project_sqlite_emission.py:1866`
pub fn _document(artifact: &SQLiteArtifact) -> Got<Vec<u8>> {
    let ast = &*artifact.arena;
    let (checked, plan) = (&artifact.checked, artifact.plan().ok_or(Missing)?);
    let subjects = &artifact.subjects;
    let (semantic, owner) = (&checked.completed.semantic_result, &checked.selected_owner);
    let contract = json_value(&artifact.contract.normalized);
    let indexes = &artifact.source_map.indexes;
    let int = |value: i64| Value::Int(PyInt::from(value));
    let mut ranges = Vec::new();
    for token in &artifact.tokens {
        let subject = subjects.get_index(token.subject).ok_or(Missing)?;
        let mut origins = Vec::new();
        for origin in indexes
            .subjects
            .get(subject)
            .map(|s| s.origins.as_slice())
            .unwrap_or_default()
        {
            let associations = indexes.associations.get(&origin.r#ref()).ok_or(Missing)?;
            let sources = (associations.iter())
                .map(|a| {
                    object(vec![
                        ("path", string(a.site.source.display_path())),
                        ("kind", string(a.kind.value())),
                        ("location", _location(&a.site.location)),
                    ])
                })
                .collect();
            origins.push(object(vec![
                ("position", int(origin.position)),
                ("role", string(origin.original.role.value())),
                ("sources", Value::Array(sources)),
            ]));
        }
        ranges.push(object(vec![
            ("start", int(token.start)),
            ("end", int(token.end)),
            ("kind", string(token.kind)),
            ("role", string(token.role)),
            ("subject", subject_value(subjects, token.subject)),
            ("origins", Value::Array(origins)),
        ]));
    }
    let placeholders: Vec<&Token> = artifact
        .tokens
        .iter()
        .filter(|t| t.kind == "parameter")
        .collect();
    // A checked `Float` operation writes its operands several times: each writing is a read.
    // The bounds of one frame have one subject, so the text tells them apart.
    let read: HashMap<(Subject, Vec<u8>), Arc<SQLiteParameter>> = _parameters(&artifact.ast)
        .into_iter()
        .map(|node| {
            (
                (node.subject, format!("?{}", node.number).into_bytes()),
                node,
            )
        })
        .collect();
    let nodes = (placeholders.iter())
        .map(|token| {
            let span = usize::try_from(token.start).ok()?..usize::try_from(token.end).ok()?;
            read.get(&(token.subject, artifact.sql.get(span)?.to_vec()))
        })
        .map(|node| node.ok_or(Missing))
        .collect::<Got<Vec<_>>>()?;
    let mut requirements = Vec::new();
    for (i, demand) in artifact.assessment.assessment.demands.iter().enumerate() {
        let evidence = (demand.aspects.iter())
            .map(|aspect| Value::Array(aspect.outcomes.iter().map(|s| string(s.value())).collect()))
            .collect();
        requirements.push(object(vec![
            ("denominator", string("original")),
            ("ordinal", int(i as i64)),
            ("kind", string(demand.entry.family.value())),
            ("subject", _ref(Some(&demand.entry.subject))),
            ("rule", string("sqlite_b2")),
            ("disposition", string("checked_rule")),
            ("premises", Value::Array(Vec::new())),
            ("evidence", Value::Array(evidence)),
        ]));
    }
    let mut parameter_uses = Vec::new();
    for (i, (token, node)) in placeholders.iter().zip(&nodes).enumerate() {
        let parameter = parameter_of(plan, node)?;
        requirements.push(object(vec![
            ("denominator", string("generated")),
            ("ordinal", int(i as i64)),
            ("kind", string("query_parameter")),
            ("subject", subject_value(subjects, token.subject)),
            ("rule", string("R04")),
            ("disposition", string("checked_rule")),
            ("premises", Value::Array(Vec::new())),
            (
                "evidence",
                Value::Array(vec![object(vec![("parameter", int(parameter.ordinal))])]),
            ),
        ]));
        parameter_uses.push(object(vec![
            ("use", int(i as i64)),
            (
                "owner",
                object(vec![
                    ("kind", string("parameter")),
                    ("parameter", int(parameter.ordinal)),
                ]),
            ),
            ("server_index", int(node.number)),
            (
                "physical_type",
                string(lookup(STORAGES, &parameter.tag).ok_or(Missing)?),
            ),
            (
                "range",
                object(vec![("start", int(token.start)), ("end", int(token.end))]),
            ),
        ]));
    }
    let module = semantic
        .modules
        .get(usize::try_from(owner.module_position).map_err(|_| Missing)?)
        .ok_or(Missing)?;
    let mut sources = Vec::new();
    for snapshot in &semantic.trusted_source_snapshots {
        // An overlay has no `sha256`: Python's AttributeError.
        sources.push(source_record(snapshot).ok_or(Missing)?);
    }
    let request = object(vec![
        (
            "owner",
            object(vec![
                ("module", string(&module.path)),
                ("kind", string(owner.identity.declaration_kind.value())),
                (
                    "name",
                    occ_def_name(ast, &owner.definition).map_or(Value::Null, string),
                ),
            ]),
        ),
        ("sources", Value::Array(sources)),
        ("contract", contract.clone()),
        ("literal_policy", string(checked.literal_policy.value())),
    ]);
    let target = object(vec![
        ("family", string(FAMILY)),
        ("release", string(&artifact.contract.release)),
        (
            "environment",
            member_get(&contract, "environment").ok_or(Missing)?.clone(),
        ),
    ]);
    let sql = std::str::from_utf8(&artifact.sql).map_err(|_| Missing)?;
    let format = if plan.parameters.is_empty() {
        FORMAT
    } else {
        PARAMETERIZED_FORMAT
    };
    let mut document = vec![
        ("format", string(format)),
        ("status", string("VERIFIED")),
        ("target", target),
        ("request", request),
        ("sql", string(sql)),
        ("fixed_values", Value::Array(Vec::new())),
        ("parameter_uses", Value::Array(parameter_uses)),
        ("columns", Value::Array(_columns(artifact)?)),
        ("ranges", Value::Array(ranges)),
        ("requirements", Value::Array(requirements)),
        (
            "diagnostics",
            Value::Array(
                checked
                    .completed
                    .diagnostics
                    .iter()
                    .map(|d| diagnostic_value(d))
                    .collect(),
            ),
        ),
    ];
    if !plan.parameters.is_empty() {
        let parameters = (plan.parameters.iter())
            .map(|p| {
                let mut reads: Vec<_> = (nodes.iter())
                    .filter(|node| node.parameter == p.ordinal)
                    .filter_map(|node| subject_ref(subjects, node.subject))
                    .collect();
                // In plan order, as every target lists them; a LIMIT is the last.
                reads.sort_by_key(|read| {
                    let kinds = ["expression", "window_argument", "window_policy"];
                    let kind = kinds.iter().position(|kind| *kind == read.kind.value());
                    (kind.unwrap_or(kinds.len()), read.position)
                });
                let reads = reads.into_iter().map(|read| _ref(Some(read))).collect();
                object(vec![
                    ("parameter", int(p.ordinal)),
                    ("name", string(&ast.get(p.declaration).name)),
                    ("tag", string(&p.tag)),
                    (
                        "nullable",
                        Value::Bool(p.value_type.nullability.value() == "nullable"),
                    ),
                    ("reads", Value::Array(reads)),
                ])
            })
            .collect();
        document.push(("parameters", Value::Array(parameters)));
        let obligations = (counts(&artifact.ast).into_iter().enumerate())
            .map(|(i, (node, _))| {
                object(vec![
                    ("obligation", int(i as i64)),
                    ("kind", string("structural_count_interval")),
                    ("subject", subject_value(subjects, node.subject)),
                    ("parameters", Value::Array(vec![int(node.parameter)])),
                ])
            })
            .collect();
        document.push(("binding_obligations", Value::Array(obligations)));
    }
    let mut data = contract::canonical(&object(document)).map_err(|_| Missing)?;
    data.push(b'\n');
    Ok(data)
}

/// py: `_project/project_sqlite_emission.py:1994`: the adapter's artifact verifier: the
/// artifact is exactly what the current plan and contract build, render and document.
pub fn verify_artifact(artifact: &SQLiteArtifact) -> bool {
    let ast = &*artifact.arena;
    let verified = || -> Got<bool> {
        let plan = artifact.plan().ok_or(Missing)?;
        let mut subjects = artifact.subjects.clone();
        let expected = _expected_ast(ast, plan, &artifact.contract, &mut subjects)?;
        if subjects.len() != artifact.subjects.len()
            || !same_select(&expected, &artifact.ast)
            || !_holds(ast, &artifact.ast, plan)?
            || render(&artifact.ast) != (artifact.sql.clone(), artifact.tokens.clone())
        {
            return Ok(false);
        }
        Ok(_document(artifact)? == artifact.document)
    };
    verified().unwrap_or(false)
}

/// Re-establish a file reader's key obligations from the checked plan
/// and contract. There is no extra field in the public SQL artifact.
pub fn sum_proof_keys(artifact: &SQLiteArtifact) -> Option<BTreeSet<usize>> {
    let plan = artifact.plan()?;
    if !plan.joins.is_empty()
        || plan
            .sources
            .iter()
            .all(|s| s.source.active_properties.relational.keys.is_empty())
        || (!plan.aggregates.iter().any(|a| {
            matches!(
                _function(&artifact.arena, a).as_deref(),
                Some("sum" | "filtered_sum" | "first" | "last")
            )
        }) && !plan.windows.iter().any(|w| w.function.name == "sum"))
    {
        return Some(BTreeSet::new());
    }
    let rules = _Rules::new(
        &artifact.arena,
        &artifact.checked,
        &artifact.contract,
        artifact.policy,
        false,
    );
    rules.found.is_empty().then_some(rules.sum_keys)
}

/// The dataclass `==` of two statements: every field, with Python's `==` of literal values.
fn same_select(left: &SQLiteSelect, right: &SQLiteSelect) -> bool {
    left == right
}

/// py: `_project/project_sqlite_emission.py:2013`: rules 1-39, 3a and 9b included, over one
/// verified plan and the contract bytes; `rewrites`: a rule set other than `off` was asked for.
pub fn emit_sqlite_sql(
    arena: &Arc<Ast>,
    checked: &Arc<ProjectSQLPlanVerification>,
    data: &[u8],
    policy: ProjectSQLLiteralPolicy,
    rewrites: bool,
    read_sources_only: bool,
) -> Arc<SQLiteEmission> {
    let ast = &**arena;
    let diagnostics = checked.completed.diagnostics.clone();
    let outcome = |status: &str, blockers: Vec<Arc<Blocker>>| {
        Arc::new(SQLiteEmission {
            status: status.to_owned(),
            diagnostics: diagnostics.clone(),
            artifact: None,
            blockers,
            cli_errors: Vec::new(),
            family: Some(FAMILY.to_owned()),
        })
    };
    let contract = match read_sqlite_contract(ast, checked, data, read_sources_only) {
        SQLiteContractOrList::List(errors) => {
            return Arc::new(SQLiteEmission {
                status: "INPUT_REJECTED".to_owned(),
                diagnostics,
                artifact: None,
                blockers: Vec::new(),
                cli_errors: errors,
                family: None,
            });
        }
        SQLiteContractOrList::SQLiteContract(contract) => contract,
    };
    let rules = _Rules::new(ast, checked, &contract, policy, rewrites);
    if !rules.found.is_empty() {
        return outcome("BLOCKED", rules.found.into_values().collect());
    }
    let blocked = |code: &str, detail: &str| {
        outcome(
            "BLOCKED",
            vec![Arc::new(Blocker::new(
                code,
                detail,
                BlockerSubject::Other,
                None,
            ))],
        )
    };
    let PlanOr::ProjectSQLPlan(plan) = &checked.plan else {
        unreachable!("rule 5 refuses an unavailable plan");
    };
    let mut subjects = Subjects::new();
    let built = _expected_ast(ast, plan, &contract, &mut subjects)
        .and_then(|statement| Ok((_holds(ast, &statement, plan)?, statement)));
    let statement = match built {
        Ok((true, statement)) => statement,
        _ => return blocked("PIE-B1008", "internal_plan_ast_correspondence"),
    };
    // Of SQLite's 1,000 levels, 20 are left for the nodes that it adds.
    if merged_depth(&statement) > 2 * DEPTH - 20 {
        return blocked("PIE-B1007", "generated_structure_limit_exceeded");
    }
    let (sql, tokens) = render(&statement);
    // The checks of `Float` arithmetic repeat its operands.
    let placeholders = tokens.iter().filter(|t| t.kind == "parameter").count();
    if placeholders as i64 > rules.limits.parameters {
        return blocked("PIE-B1007", "parameter_occurrence_limit_exceeded");
    }
    if sql.len() as i64 > rules.limits.sql_bytes {
        return blocked("PIE-B1007", "sql_byte_limit_exceeded");
    }
    // Such a document is refused by rule 39, but only once it stands in gigabytes of memory.
    if tokens.len() as i64 * RANGE_BYTES > rules.limits.artifact_bytes {
        return blocked("PIE-B1007", "artifact_byte_limit_exceeded");
    }
    let mut artifact = SQLiteArtifact {
        checked: checked.clone(),
        arena: arena.clone(),
        contract,
        policy,
        source_map: rules.source_map.expect("the rules read the evidence"),
        assessment: rules.assessment.expect("the rules read the evidence"),
        ast: Arc::new(statement),
        subjects,
        sql,
        tokens,
        document: Vec::new(),
    };
    artifact.document = _document(&artifact).expect("Python raises here: a defect, not an outcome");
    if !verify_artifact(&artifact) {
        return blocked("PIE-B1008", "internal_artifact_correspondence");
    }
    if artifact.document.len() as i64 > rules.limits.artifact_bytes {
        return blocked("PIE-B1007", "artifact_byte_limit_exceeded");
    }
    Arc::new(SQLiteEmission {
        status: "VERIFIED".to_owned(),
        diagnostics,
        artifact: Some(Arc::new(artifact)),
        blockers: Vec::new(),
        cli_errors: Vec::new(),
        family: Some(FAMILY.to_owned()),
    })
}

/// py: `_project/project_sqlite_emission.py:2054`: a VERIFIED document whose artifact
/// verifies afresh, else the failure document, with the SQLite suggestions.
pub fn serialize_sqlite_emission(outcome: &Arc<SQLiteEmission>) -> Vec<u8> {
    if outcome.status == "VERIFIED"
        && let Some(artifact) = &outcome.artifact
        && outcome.blockers.is_empty()
        && outcome.cli_errors.is_empty()
        // shortcut: Python asks `is` of the diagnostics tuple; the same diagnostics, in
        // order, stand in for it.
        && outcome.diagnostics.len() == artifact.checked.completed.diagnostics.len()
        && (outcome.diagnostics.iter().zip(&artifact.checked.completed.diagnostics))
            .all(|(a, b)| Arc::ptr_eq(a, b))
        && verify_artifact(artifact)
    {
        return artifact.document.clone();
    }
    serialize_sqlite_failure(
        &outcome.status,
        &outcome.diagnostics,
        outcome.artifact.is_some(),
        &outcome.blockers,
        &outcome.cli_errors,
    )
}

/// The failure branch of `serialize_sqlite_emission` over any outcome's fields: the CLI hands
/// it an `EmissionOutcome` of family sqlite too, and a VERIFIED one that is no
/// `SQLiteEmission` fails `type(outcome) is SQLiteEmission`.
pub fn serialize_sqlite_failure(
    status: &str,
    diagnostics: &[Arc<Diagnostic>],
    artifact: bool,
    blockers: &[Arc<Blocker>],
    cli_errors: &[Arc<InputError>],
) -> Vec<u8> {
    if status == "VERIFIED" {
        let blocker = Arc::new(Blocker::new(
            "PIE-B1008",
            "internal_artifact_correspondence",
            contract::BlockerSubject::Other,
            None,
        ));
        return serialize_sqlite_failure("BLOCKED", diagnostics, false, &[blocker], &[]);
    }
    if !matches!(status, "INPUT_REJECTED" | "BLOCKED")
        || artifact
        || (status == "INPUT_REJECTED") != !cli_errors.is_empty()
        || (status == "BLOCKED" && blockers.is_empty())
        || blockers
            .iter()
            .any(|b| !CODES.iter().any(|(code, _)| *code == b.code))
    {
        // Python's ValueError, which no caller catches: a defect, not an outcome.
        panic!("Invalid emission failure branch.");
    }
    let document = failure_value(status, diagnostics, blockers, cli_errors, suggestion);
    let mut data = contract::canonical_bytes(&document);
    data.push(b'\n');
    data
}
