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
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, Expr, GroupByItem, Id, LiteralExpr, LiteralValue, NodeId,
    OrderItem, SetOperationKind, SetOperationQuantifier, Span,
};
use pietto_diag::errors::Diagnostic;
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, parameter_value};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLBlockedStage, ProjectSQLPlan, ProjectSQLPlanRef as Ref, ProjectSQLPlanRefKind,
    ProjectSQLPort, ProjectSQLProjection, ProjectSQLSourceBinding,
};
use pietto_plan::_project::project_sql_plan_aggregation::{
    Aggregate, GroupKey, ProjectSQLAggregate, ProjectSQLAggregateProjection, ProjectSQLGroupKey,
    aggregate_call, filtered_function, sum_or_zero, window_sum_or_zero,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLExpression, ProjectSQLFilter, ProjectSQLQueryParameter, ProjectSQLSite,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_joins::{
    ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPortKind, ProjectSQLJoinRows,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_reads::read_values;
use pietto_plan::_project::project_sql_plan_results::{
    ProjectSQLOrderItem, ProjectSQLOrderUse, projected_key_values,
};
use pietto_plan::_project::project_sql_plan_sets::ProjectSQLSetBody;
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
use pietto_project_core::_project::model::{ProjectResolvedTypeKind, ProjectRowFieldNullability};
use pietto_project_core::_project::module_catalog::{occ_def_name, occ_def_raw};
use pietto_project_core::_project::project_once::query_members;
use pietto_project_core::_project::query_parameters::declared_decimal;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact as Fact;
use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind as QueryBlockKind;
use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as Frame;
use pietto_semantic::semantic::aggregates::fraction_places;
use pietto_semantic::semantic::catalog::DURATION_UNITS;
use pietto_semantic::semantic::constants::{self, _temporal};
use pietto_semantic::semantic::decimal_quotients::{Core, unrounded};
use pietto_semantic::semantic::decimal_types::{self, DecimalType};
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
use pietto_semantic::semantic::premises::SourceKey;
use pietto_semantic::semantic::times::{MAX_DURATION, SECONDS};
use pietto_semantic::semantic::window_stages::is_window_stage;
use pietto_sql::sql::sqlite_calendar::{
    Bin, CHECKED_DURATION, calendar_name, calendar_range, civil_literal, moved_name,
};
use pietto_sql::sql::sqlite_parser::{MAX_TABLE_READS, table_reads};
use pietto_sql::sql::sqlite_range::{self as ranges, Bounds};
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

use crate::_project::project_asof_joins::{LatestRow, latest_row};
use crate::_project::project_duckdb_emission::{_decimal, Port};
use crate::_project::project_grouping_sets as grouping;
use crate::_project::project_sql_emission::source_record;
use crate::_project::project_sql_emission::{failure_value, object, statement_diagnostic_values};
use crate::_project::project_sql_emission_ast::SOURCE_PREMISES;
use crate::_project::project_sql_emission_contract::{
    self as contract, Blocker, BlockerSubject, CODES, InputError, PremiseScope, ResourceLimits,
    unplanned_detail,
};
use crate::_project::project_sql_emission_joins::{EXPECTED_ROWS, MEMBERSHIP};
use crate::_project::project_sql_emission_rows::{calendar_types, callee_name};
use crate::_project::project_sql_emission_scopes::reference_source_ports;
use crate::_project::project_sql_emission_suggestions::{blocker_suggestion, contract_entry_way};
use crate::_project::project_sqlite_contract::{
    FAMILY, RELEASE, SQLiteContract, SQLiteSource, conflicts, read_sqlite_contract,
};
use crate::_project::project_sqlite_decimals::{
    self as decimals, DIGITS, RESULT, Rounding, Storage, literal_units, written,
};
use crate::_project::project_sqlite_quotients::{
    self as quotients, DECIMAL_FAILURES, Held, Recipe, Rounded, To,
};
use crate::_project::project_sqlite_sql::{
    ARITHMETIC, Bound, CHECKED_DECIMAL, CHECKED_INT, COMPOUND, Count, FUNCTIONS, GUARDED, LOGICAL,
    MAX_INT, OPERATORS, SQLiteAbs, SQLiteAggregate, SQLiteArithmetic, SQLiteBetween, SQLiteColumn,
    SQLiteComparison, SQLiteDecimal, SQLiteExists, SQLiteExpression, SQLiteFlag, SQLiteFrame,
    SQLiteIsNull, SQLiteJoin, SQLiteKey, SQLiteLimit, SQLiteLiteral, SQLiteLogical, SQLiteMatch,
    SQLiteMembership, SQLiteNegative, SQLiteNested, SQLiteNot, SQLiteOperand, SQLiteParameter,
    SQLiteQualify, SQLiteRelation, SQLiteRelationMembership, SQLiteRelationScalar, SQLiteResult,
    SQLiteScalar, SQLiteScaled, SQLiteSelect, SQLiteSet, SQLiteSetColumn, SQLiteUuid, SQLiteWindow,
    Shown, Subject, Token, UNITS, WHOLE, WINDOWS, ast_rules_hold, chained_depth, count_on, fails,
    fence, glob_pattern, inner_columns, levels, literal_text, merged_depth, nested_depth, nesting,
    ordinal, padding, positional, render, scalar_arity, scaled_levels, show_totals, size,
    test_groups, totals, unframed, window_signature,
};
use crate::py::SQLiteContractOrList;

#[path = "project_sqlite_branches.rs"]
mod branches;
#[path = "project_sqlite_inputs.rs"]
mod inputs;
use inputs::{Input, Relation};
#[path = "project_sqlite_units.rs"]
mod units;
use units::{Unit, is_stage, named_field, units};
#[path = "project_sqlite_recipes.rs"]
mod recipes;
use recipes::{common, leaves, literal_held, pair_constant};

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

/// More rows than a table can hold: a database file has at most 2^48 bytes.
const TABLE_ROWS: i128 = 1 << 48;

/// The origin of a `date_bin` that names none: a Monday, so that a week of seven days is an ISO week.
const DEFAULT_ORIGIN: &str = "2000-01-03 00:00:00";

/// py: `_project/project_sqlite_emission.py:100`
pub const TYPES: &[&str] = &["Int", "Text", "Bool", "Float", "Decimal", "Duration"];

/// The types that compare and order: as their stored values, civil ones by their fixed-width
/// text, a `Decimal` by its units and a `Duration` by its microseconds.
pub const KEYS: &[&str] = &[
    "Int",
    "Text",
    "Bool",
    "Float",
    "Decimal",
    "Date",
    "Timestamp",
    "Instant",
    "Duration",
];

/// The types whose values are a key or counted: those of [`KEYS`], which are an aggregated value too,
/// and a `UUID`, whose bytes compare and order as on PostgreSQL.
pub const ORDERED: &[&str] = &[
    "Int",
    "Text",
    "Bool",
    "Float",
    "Decimal",
    "Date",
    "Timestamp",
    "Instant",
    "Duration",
    "UUID",
];

fn ordered(tag: &str) -> bool {
    ORDERED.contains(&tag)
}

/// py: `_project/project_sqlite_emission.py:101`
pub const STORAGES: &[(&str, &str)] = &[
    ("Int", "sqlite_integer"),
    ("Bool", "sqlite_bool01"),
    ("Text", "sqlite_text"),
    ("Float", "sqlite_real"),
    ("Decimal", RESULT),
    ("Bytes", "sqlite_blob"),
    ("Date", "sqlite_date_text"),
    ("Timestamp", "sqlite_timestamp_text_us"),
    ("Instant", "sqlite_instant_text_us"),
    ("UUID", "sqlite_uuid_blob"),
];

/// The storage of an `Instant` as its microseconds from 1970, which each read turns into the text of
/// the other one.
pub const EPOCH: &str = "sqlite_instant_integer_us";

/// How the SQL holds a value of the type `tag`. No source field holds a `Duration`.
fn storage(tag: &str) -> Option<&'static str> {
    if tag == "Duration" {
        return Some("sqlite_integer");
    }
    lookup(STORAGES, tag)
}

/// py: `_project/project_sqlite_emission.py:107`
pub const PREMISES: &[(&str, &str)] = &[
    ("client_encoding", "UTF-8"),
    ("operator_environment", "builtin_only"),
    ("parameter_protocol", "sqlite_prepared"),
];

/// py: `_project/project_sqlite_emission.py:112`
pub const NOT_ADMITTED: &[&str] = &[
    "identifier_case",
    "row_security",
    "session_sql_mode",
    "session_time_zone",
];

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

/// The clauses of one SELECT in the order in which they run. A window reads rows or, where a SELECT
/// of its own returns them, groups.
const CLAUSES: &[&str] = &[
    "relation_input",
    "row_filter",
    "group_aggregate",
    "result_filter",
    "window_evaluation",
    "qualify",
    "final_projection",
    "distinct",
    "relation_ordering",
    "limit",
];

/// py: `_project/project_sqlite_emission.py:160`
pub const _INPUTS: i64 = 64;

/// py: `_project/project_sqlite_emission.py:162`
pub const _ARGUMENTS: &[(&str, &[&str])] = &[
    ("filtered_count", &["Bool"]),
    ("group_any", &["Bool"]),
    ("group_all", &["Bool"]),
    (
        "min",
        &[
            "Int",
            "Float",
            "Decimal",
            "Date",
            "Timestamp",
            "Instant",
            "Duration",
        ],
    ),
    (
        "max",
        &[
            "Int",
            "Float",
            "Decimal",
            "Date",
            "Timestamp",
            "Instant",
            "Duration",
        ],
    ),
    ("avg", &["Int", "Float", "Decimal", "Duration"]),
];

/// py: `_project/project_sqlite_emission.py:170`
pub const _WINDOW_ARGUMENTS: &[(&str, &[&str])] = &[
    ("lag", KEYS),
    ("lead", KEYS),
    ("first_value", KEYS),
    ("last_value", KEYS),
    ("nth_value", KEYS),
    ("count", ORDERED),
    ("avg", &["Int", "Float", "Decimal", "Duration"]),
    (
        "min",
        &[
            "Int",
            "Float",
            "Decimal",
            "Date",
            "Timestamp",
            "Instant",
            "Duration",
        ],
    ),
    (
        "max",
        &[
            "Int",
            "Float",
            "Decimal",
            "Date",
            "Timestamp",
            "Instant",
            "Duration",
        ],
    ),
    ("sum", &["Int", "Float", "Decimal", "Duration"]),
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
            "SQLite emission does not take --rewrite-rules v1; leave the option out, as its rules are reviewed for PostgreSQL ",
            crate::postgres_release!()
        ),
    ),
    (
        "premise_not_admitted",
        "remove this premise; SQLite project SQL does not use it",
    ),
    (
        "query_shape_not_admitted",
        "read or join sqlite.table sources, VALUES relations, tables and queries. Test the rows of a let with capture lines with any(...) instead, such as any(i.k == a.k and i.n > 1 for i in items). For a collected list join the rows and read them flat. Under distinct, select Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant, Duration or UUID values",
    ),
    (
        "window_not_admitted",
        "use a window without RANGE offsets or exclusions, with sum of an Int, Decimal, Float or Duration field, min and max of an Int, Decimal, Float, Date, Timestamp, Instant or Duration field, avg of a Decimal or Duration field, avg of an Int or Float field without a frame or over the frame from unbounded preceding to current row or unbounded following, and other value functions of an Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant or Duration field. Use literals for offsets, positions, bucket counts and defaults, and a default of lag or lead with no more decimal places than the argument",
    ),
    (
        "window_sum_frame_not_admitted",
        "write a window sum of a Float over the frame from unbounded preceding to current row or unbounded following, or omit the frame: SQLite keeps the rounding of the rows that leave a sliding frame",
    ),
    (
        "join_condition_not_admitted",
        "use cross join without on, or test the inputs that are joined so far in on. An asof join compares fields of one type (Int, Text, Bool, Float, Date, Timestamp or Instant)",
    ),
    (
        "source_count_not_admitted",
        "read a sqlite.table source or a VALUES relation, directly or through other queries",
    ),
    (
        "field_type_not_admitted",
        "read only Int, Decimal(p, s) with p at most 18, Text, Bool, Float, Bytes, Date, Timestamp, Instant or UUID fields. A source may declare a field of another type that nothing reads",
    ),
    (
        "enum_storage_not_admitted",
        "A SQLite project has no storage for an enum: declare the field as Text and test its labels with a check.",
    ),
    (
        "parameter_not_admitted",
        "declare Int, Text, Bool, Float, Date, Timestamp or UUID parameters, with or without None",
    ),
    (
        "expression_not_admitted",
        "use comparisons of two values of one type or of two numbers, two of them for an Int or a Decimal between one and a Float, logical and NULL tests, supported scalar calls, +, -, *, / and % of two Int values or of a Decimal and a Decimal or Int value, or +, -, * and / of a Float with a Float or an Int. Add and subtract times and Durations, and multiply or divide a Duration by an Int, without a literal None. Float(x) converts a Decimal. In an aggregate argument use +, - and * of fields and number literals. Compare a Date or Timestamp with the other of the two or with a Text literal that spells one value (YYYY-MM-DD, YYYY-MM-DD HH:MM:SS[.ffffff]), a UUID with one that spells it, and Bytes fields with == or !=. Instead of matches(...) or a like with another pattern use like with a literal pattern, contains, starts_with or ends_with. For round(x) of a Float test the bounds of x. A query that in reads has one column. One that scalar reads has at most one row: aggregate it without group by or give it an order by a unique key and limit 1. Write a number literal in arithmetic with at most 18 digits, the decimal places of the value beside it included",
    ),
    (
        "aggregate_not_admitted",
        "use count or count_distinct of a value that is not Bytes, min or max of a number, Date, Timestamp, Instant or Duration, avg or sum of an Int, Decimal, Float or Duration, median or quantile of an Int field, a Decimal or a Float, or a group test, filtered count or filtered Int sum. Select first and last of one sqlite.table source in a query where no where, group by or other aggregate reads a computed let. Their value has a type other than Bytes or UUID, and their order and the group by keys cover a unique key of fields declared without None. Select count_distinct of several fields as the only output of a query without group by",
    ),
    (
        "select_expression_not_admitted",
        "in a relation with group by or an aggregate, select group by keys, aggregates, literals and expressions over them",
    ),
    (
        "group_key_not_admitted",
        "group by direct Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant, Duration or UUID fields of the relations that this one reads, or by a let that computes a value of such a type",
    ),
    (
        "order_key_not_admitted",
        "order by a field, a SELECT output or a calculation of a type other than Bytes. After grouping, use selected outputs",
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
        "decimal_scale_limit_exceeded",
        "declare the fields or write the numbers with fewer decimal places: SQLite project SQL computes with at most 18 in a Decimal, and a quotient or an average without round has 12 or more. Round one before it is multiplied by another, as in round(a / b, 4) * c. Decimal(x, p, s) drops no decimal place of x, so give it an s that keeps them all",
    ),
];

/// py: `_project/project_sqlite_emission.py:273`
pub fn suggestion(code: &str, detail: &str) -> String {
    if let Some(way) = contract_entry_way(detail, "sqlite") {
        return way;
    }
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
    /// Whether the SQL has tests earlier than the query (`render`).
    pub early: bool,
    pub document: Vec<u8>,
    /// Set once `verify_artifact` passed.
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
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
    (logical.kind == ProjectResolvedTypeKind::Builtin && storage(&logical.name).is_some())
        .then(|| logical.name.clone())
}

/// py: `_project/project_sqlite_emission.py:361`: the logical type of a plan expression, when
/// it is a known builtin.
pub fn _tag(expression: &ProjectSQLExpression) -> Option<String> {
    let value_type = expression.value_type();
    (value_type.kind == ValueTypeKind::Known && value_type.resolved_type.kind == TypeKind::Builtin)
        .then(|| value_type.resolved_type.name.clone())
}

/// The name of a [`_View::in_utc`], of which the SQL writes the time alone.
const IN_UTC: &str = "in_utc";

/// Whether `node` converts a time from or to a time zone.
fn zoned(node: &ProjectSQLExpression) -> bool {
    matches!(callee_name(node), Some("local" | "instant"))
}

/// Whether the values of `expression` compare and order as SQLite stores them.
fn is_key(expression: &ProjectSQLExpression) -> bool {
    _tag(expression).is_some_and(|tag| ordered(&tag))
}

// Chronological order is byte order only under the canonical civil formats.
fn binary_collation(tag: Option<&str>) -> bool {
    matches!(tag, Some("Text" | "Date" | "Timestamp" | "Instant"))
}

/// The least bytes of one record of `ranges`, which names the token's place, its subject and
/// the place of its source.
const RANGE_BYTES: i64 = 200;

/// The AST's name of a function: a `sum` or `avg` of `Float` has its own checked form, and so
/// has an `Int` or `Decimal` sum that is `unproved`. A `median` or `quantile` of `Float`
/// reads halves.
fn accumulator(function: String, argument: Option<&str>, unproved: bool) -> String {
    match (function.as_str(), argument) {
        ("sum" | "avg", Some("Float")) => format!("float_{function}"),
        ("median" | "quantile", Some("Float")) => format!("halved_{function}"),
        ("sum", Some("Decimal")) if unproved => "decimal_split_sum".to_owned(),
        ("sum", Some("Duration")) if unproved => "duration_split_sum".to_owned(),
        ("sum", _) if unproved => "split_sum".to_owned(),
        ("filtered_sum", _) if unproved => "filtered_split_sum".to_owned(),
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

/// Whether a statement can read a field of the type `name`, where `digits` are those of a
/// `Decimal`.
#[must_use]
pub fn held(name: &str, digits: Option<(i64, i64)>) -> bool {
    has(STORAGES, name)
        && (name != "Decimal" || digits.is_some_and(|(precision, _)| precision <= DIGITS))
}

/// py: `_project/project_sqlite_emission.py:379`: the representation table of the
/// specification for one logical type (`representation` is contract-validated), where `digits`
/// are those of a `Decimal`.
pub fn _fits(name: Option<&str>, representation: &Value, digits: Option<(i64, i64)>) -> bool {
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
        Some("Instant") => {
            matches!(storage, Some("sqlite_instant_text_us" | EPOCH)) && kind == Some("instant")
        }
        Some("Float") => (storage, kind) == (Some("sqlite_real"), Some("finite_float")),
        Some("Decimal") => {
            let number = |key| match member_get(domain, key) {
                Some(Value::Int(n)) => n.decimal_unlimited().parse::<i64>().ok(),
                _ => None,
            };
            kind == Some("decimal")
                && digits.is_some()
                && number("precision").zip(number("scale")) == digits
                && (storage.and_then(Storage::of))
                    .zip(digits)
                    .is_some_and(|(storage, (precision, _))| precision <= storage.digits())
        }
        _ => false,
    }
}

/// The least and the greatest units of a stored `Decimal` of `digits` whose domain is `domain`.
#[must_use]
pub fn declared_units(domain: &Value, digits: DecimalType) -> Option<Bounds> {
    let shape = (usize::try_from(digits.precision).ok()).zip(usize::try_from(digits.scale).ok());
    let bound = |key| {
        let (precision, scale) = shape?;
        let units = contract::decimal_units(text(member_get(domain, key)?)?, precision, scale)?;
        units.decimal_unlimited().parse::<i128>().ok()
    };
    let most = decimals::most(digits.precision);
    (most <= ranges::MAX_INT).then(|| (bound("min").unwrap_or(-most), bound("max").unwrap_or(most)))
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

/// The value of `literal_of` that SQLite reads, of the node's own type.
fn literal_value(ast: &Ast, node: &ProjectSQLExpression) -> Option<LiteralValue> {
    Some(literal_of(ast, node)?.typed(&node.value_type().resolved_type.name))
}

/// The number literal that `node` is, maybe behind minus signs and behind the `Decimal(...)` that
/// a constant is, which writes its literal with each decimal place of its type; and whether the
/// signs negate it.
fn signed_literal<'e>(
    view: &_View<'e>,
    node: &'e ProjectSQLExpression,
) -> Option<(&'e ProjectSQLExpression, bool)> {
    match node {
        E::ProjectSQLUnary(e) if view.ast.get(e.expression).operator == "-" => {
            let (literal, negated) = signed_literal(view, view.expression(&e.operand))?;
            Some((literal, !negated))
        }
        E::ProjectSQLCast(e) => {
            let (precision, scale) = declared_decimal(view.ast, view.ast.get(e.expression).target)?;
            let found = signed_literal(view, view.expression(&e.value))?;
            let own = written(&literal_value(view.ast, found.0)?)?;
            (own.scale == scale && own.precision <= precision).then_some(found)
        }
        _ => matches!(
            literal_of(view.ast, node),
            Some(LiteralValue::Int(_) | LiteralValue::Decimal(_))
        )
        .then_some((node, false)),
    }
}

/// Whether `node` is an exact number, an `Int` or a `Decimal`.
fn exact(node: &ProjectSQLExpression) -> bool {
    matches!(_tag(node).as_deref(), Some("Int" | "Decimal"))
}

/// The value that the `Text` literal `text` spells beside a value of the type `tag`, where a `Date`
/// beside a `Timestamp` is its first instant.
fn spelled(tag: &str, text: &str) -> Option<LiteralValue> {
    _temporal(tag, text).or_else(|| _temporal(tag, &format!("{text} 00:00:00")))
}

/// The call that reads `node` in a comparison as the type `tag` of another operand: a `Date` as a
/// `Timestamp`, or an `Int` as a `Float`.
fn conversion(ast: &Ast, node: &ProjectSQLExpression, tag: Option<&str>) -> Option<&'static str> {
    match (tag, _tag(node).as_deref()) {
        _ if matches!(literal_of(ast, node), Some(LiteralValue::None)) => None,
        (Some("Timestamp"), Some("Date")) => Some("timestamp_of"),
        (Some("Float"), Some("Int")) => Some("cast_float"),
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
    pub orders: Vec<(Arc<Ref>, WindowKey, bool, bool)>,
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
    /// The `EXISTS` of a filter before a JOIN and its predicate, after a `NOT` where it holds.
    Test(ProjectSQLExpression, bool),
    Expression(ProjectSQLExpression),
    Aggregate(Arc<ProjectSQLAggregate>),
    Window(Arc<ProjectSQLWindow>),
    Leaf,
    /// The value and one bound of a range that is two tests.
    Range(ProjectSQLExpression, ProjectSQLExpression),
    /// The average that a `round` reads as its sum and its count.
    Averaged(Arc<ProjectSQLAggregate>),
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
    /// The whole plan, whose lists the refs index by position.
    pub whole: &'a ProjectSQLPlan,
    /// The part of it that this SELECT writes.
    pub plan: &'a ProjectSQLPlan,
    pub unit: &'a Unit,
    pub refs: IndexMap<Arc<Ref>, (ProjectSQLExpression, Arc<ProjectSQLPort>)>,
    pub carried: HashMap<Arc<Ref>, Arc<Ref>>,
    pub joins: Vec<Arc<ProjectSQLJoin>>,
    /// Each `where any(...)` or `not any(...)` before a JOIN, a semi or anti JOIN of the plan,
    /// with the alias of what it reads. Its test reads only earlier inputs, and no RIGHT or FULL
    /// JOIN of the SELECT follows it, so the `WHERE` after the JOINs keeps the same rows.
    tests: Vec<(Arc<ProjectSQLJoin>, usize)>,
    pub join_inputs: HashMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    pub leading: Vec<Input>,
    /// The FROM and JOIN inputs, then the one that each admitted `any(...)` reads with EXISTS.
    pub inputs: Vec<Input>,
    /// How many of `inputs` are FROM and JOIN inputs.
    pub outer: usize,
    /// The positions of the exports that the SELECT writes, or None where the statement does not
    /// read its rows, and so leaves the SELECT out.
    pub written: Option<Vec<usize>>,
    /// How many of `inputs` the SELECT writes. An `any(...)` that only an unread export holds has
    /// one of the others.
    pub rendered: usize,
    /// The alias of each admitted `any(...)`'s input, by its expression block use.
    pub uses: HashMap<Arc<Ref>, usize>,
    pub ports: Vec<Arc<ProjectSQLPort>>,
    pub places: Vec<(i64, i64)>,
    pub ends: Vec<Arc<Ref>>,
    pub index: HashMap<Arc<Ref>, usize>,
    pub positions: HashMap<(i64, i64), usize>,
    /// The field that each column of the SQL inputs holds, by alias and column.
    pub columns: HashMap<(i64, i64), usize>,
    pub projections: HashMap<Arc<Ref>, Arc<ProjectSQLProjection>>,
    pub grouped: HashMap<Arc<Ref>, Arc<ProjectSQLAggregateProjection>>,
    pub group_keys: HashMap<Arc<Ref>, Arc<ProjectSQLGroupKey>>,
    pub aggregates: HashMap<Arc<Ref>, Arc<ProjectSQLAggregate>>,
    pub order_uses: HashMap<Arc<Ref>, Arc<ProjectSQLOrderUse>>,
    /// The expression of each computed `order by` key that its projection holds.
    order_values: HashMap<Id<OrderItem>, Arc<Ref>>,
    pub windowed: HashMap<Arc<Ref>, Arc<ProjectSQLWindowProjection>>,
    pub windows: HashMap<Arc<Ref>, Arc<ProjectSQLWindow>>,
    pub aggregated: bool,
    pub selected: HashSet<usize>,
    pub negated: HashSet<usize>,
    /// The digits of each `Decimal` field, how it stands in the SQL, and how a table keeps it: a
    /// relation and a VALUES input hold it as it stands.
    decimals: Vec<Option<(DecimalType, Held, Option<Storage>)>>,
    /// What each field was computed from that is the average of a group which an earlier SELECT of
    /// the same definition returns: the digits of the values and how they stand.
    averages: Vec<Option<(DecimalType, Held)>>,
    /// The exports that hand on the totals of such an average behind it, and the fields that
    /// hold them.
    handed: HashSet<usize>,
    totalled: HashSet<usize>,
    /// The fields that a table keeps as [`EPOCH`].
    epochs: HashSet<usize>,
    /// The field that each operand of the set operation gives each of its columns.
    set_fields: Vec<Vec<Option<usize>>>,
    /// The nodes that a `round` takes into its one fraction.
    taken: HashSet<Arc<Ref>>,
    proofs: Proofs,
}

/// What the declared ranges prove about one SELECT.
#[derive(Default)]
struct Proofs {
    /// The `Int` operations that can leave signed 64 bits or divide by zero, and the `Int` sums
    /// with a partial sum outside them. The SQL checks each as it runs.
    unproved: HashSet<Arc<Ref>>,
    /// The first keys that bound each mixed-sign sum.
    sum_bounds: BTreeSet<KeyPlace>,
    /// How each exact number stands in the operation or the comparison that reads it, where not
    /// as its own units.
    scaled: HashMap<Arc<Ref>, Scaling>,
    /// The values with more decimal places than 64 bits have.
    fine: HashSet<Arc<Ref>>,
    /// The recipe of each expression, aggregate and window that has one.
    recipes: HashMap<Arc<Ref>, Recipe>,
    /// The buckets of each `date_bin`.
    bins: HashMap<Arc<Ref>, Bin>,
    facts: Facts,
}

/// The units of an exact number at the decimal places of what reads it.
#[derive(Clone, Copy)]
struct Scaling {
    scale: i64,
    /// How many places that adds to its own, or to its relation's column for a membership test.
    power: i64,
    /// For a literal that a comparison reads: the units that stand for one with more places.
    rounding: Option<Rounding>,
    /// The largest units that the SQL lets pass; None where no others can occur, or where the
    /// reader takes them.
    limit: Option<i64>,
    /// How the value, or the relation's column, stands and what the reader takes it as, where not
    /// as units.
    lift: Option<(Held, To)>,
}

/// Whether the output is `None` alone, which has no type until a set operation gives it one.
fn untyped_none(port: &ProjectSQLPort) -> bool {
    let provenance = port.field.evidence.provenance.as_ref();
    _type_name(port).is_none() && provenance.is_some_and(|provenance| provenance.untyped_null)
}

/// What an operand gives a column of its set operation, where not its own field as it stands.
enum SetValue {
    /// The operand has `None` alone.
    Null,
    Pair(Recipe),
    /// How many more decimal places the units of the column have.
    Units(u32),
}

impl SetValue {
    fn levels(&self) -> i64 {
        match self {
            Self::Null => 0,
            Self::Pair(lift) => lift.levels(),
            Self::Units(power) => scaled_levels((*power).into(), false),
        }
    }
}

impl<'a> _View<'a> {
    /// The view of each SELECT of the statement, each after those that it reads.
    pub fn all(
        ast: &'a Ast,
        whole: &'a ProjectSQLPlan,
        units: &'a [Unit],
        contract: &SQLiteContract,
    ) -> Vec<Self> {
        let read = read_values(whole);
        let mut views: Vec<Self> = Vec::new();
        for unit in units {
            let relations = (unit.relations.iter())
                .map(|(number, definition)| {
                    let earlier = views.get(*number);
                    Input::Relation(Relation {
                        unit: *number,
                        definition: definition.clone(),
                        written: earlier.and_then(|v| v.written.clone()).unwrap_or_default(),
                        columns: earlier.map_or(1, Self::columns_written),
                    })
                })
                .collect();
            let mut view = Self::new(ast, whole, unit, relations, &read);
            if read.contains(&unit.head.r#ref) || views.len() + 1 == units.len() {
                view.written = Some(view.needed(&read));
            }
            view.decimals = view.decimals(&views, contract);
            view.epochs = view.epochs(contract);
            view.averages = view.averages(&views);
            view.taken = view.taken();
            view.proofs = Ranges::proofs(&view, &views, contract, &read);
            views.push(view);
        }
        for at in (0..views.len()).rev() {
            let totalled = views[at].totals();
            for field in &totalled {
                let (alias, export) = views[at].places[*field];
                if let (Ok(alias), Ok(export)) = (usize::try_from(alias), usize::try_from(export))
                    && let Some(Input::Relation(relation)) = views[at].inputs.get(alias)
                {
                    let unit = relation.unit;
                    views[unit].handed.insert(export);
                }
            }
            views[at].totalled = totalled;
        }
        views
    }

    /// The averages among the fields, with the SELECTs before this one in `below`.
    fn averages(&self, below: &[Self]) -> Vec<Option<(DecimalType, Held)>> {
        let of = |(alias, field): &(i64, i64)| {
            let input = self.inputs.get(usize::try_from(*alias).ok()?)?;
            let Input::Relation(relation) = input else {
                return None;
            };
            let averages = &below.get(relation.unit)?.proofs.facts.averages;
            let found = *averages.get(usize::try_from(*field).ok()?)?;
            // What a definition returns is the average rounded.
            found.filter(|_| is_stage(&relation.definition))
        };
        self.places.iter().map(of).collect()
    }

    /// The digits and the storage of each `Decimal` field, with the SELECTs before this one in
    /// `below`.
    fn decimals(
        &self,
        below: &[Self],
        contract: &SQLiteContract,
    ) -> Vec<Option<(DecimalType, Held, Option<Storage>)>> {
        let entries = _entries(contract, self);
        let of = |position: usize| {
            let port = &self.ports[position];
            if _type_name(port).as_deref() != Some("Decimal") {
                return None;
            }
            let (alias, field) = self.places[position];
            let (alias, field) = (usize::try_from(alias).ok()?, usize::try_from(field).ok()?);
            let digits = |(precision, scale)| DecimalType { precision, scale };
            let units = |digits: DecimalType| Some(Held::Units(u32::try_from(digits.scale).ok()?));
            match self.inputs.get(alias)? {
                Input::Table(_) => {
                    let declared = _decimal(self.ast, self.whole, &Port::Source(port.clone()))?;
                    let entry = entries.get(alias)?.as_ref()?;
                    let mut fields = entry.fields.iter().rev();
                    let field = fields.find(|f| usize::try_from(f.ordinal) == Ok(field))?;
                    let storage = member_get(&field.representation, "storage")?;
                    let storage = Storage::of(text(member_get(storage, "kind")?)?);
                    let digits = digits(declared);
                    (declared.0 <= DIGITS).then_some((digits, units(digits)?, storage))
                }
                Input::Values(body) => {
                    let key = body.columns.get(field)?;
                    let mut columns = self.whole.values_columns.iter();
                    let column = columns.find(|c| c.r#ref == *key)?;
                    let digits = digits(column.source.decimal?);
                    Some((digits, units(digits)?, None))
                }
                Input::Relation(relation) => {
                    let facts = &below.get(relation.unit)?.proofs.facts;
                    let (digits, held) = (*facts.digits.get(field)?)?;
                    Some((digits, held, None))
                }
                // Below, from the fields of its operands.
                Input::Set(_) => None,
            }
        };
        let mut found: Vec<_> = (0..self.ports.len()).map(of).collect();
        // The columns of the set operation are the first fields of the view.
        for position in 0..self.set_fields.len() {
            if _type_name(&self.ports[position]).as_deref() != Some("Decimal") {
                continue;
            }
            // An `Int` operand gives its value as units without places.
            let operand = |field: Option<usize>| match _type_name(&self.ports[field?]).as_deref() {
                Some("Int") => Some((decimal_types::INT, Held::Units(0))),
                _ => found
                    .get(field?)
                    .copied()
                    .flatten()
                    .map(|(digits, held, _)| (digits, held)),
            };
            let operands: Option<Vec<_>> = (self.set_fields[position].iter().copied())
                .filter(|field| !field.is_some_and(|field| untyped_none(&self.ports[field])))
                .map(operand)
                .collect();
            let Some(operands) = operands else {
                continue;
            };
            let digits: Vec<_> = operands.iter().map(|(digits, _)| *digits).collect();
            let held = common(operands.iter().map(|(_, held)| *held));
            // One integer holds 18 digits, those that more places add included.
            let wide = operands.iter().any(|(digits, own)| {
                let more = i64::from(held.scale()) - i64::from(own.scale());
                more > 0 && digits.precision + more > DIGITS
            });
            let held = if wide { Held::Pair(held.scale()) } else { held };
            found[position] = Some((decimal_types::branches(&digits).digits, held, None));
        }
        found
    }

    /// The set operation whose rows the SELECT returns.
    fn set(&self) -> Option<&Arc<ProjectSQLSetBody>> {
        match self.inputs.first()? {
            Input::Set(body) => Some(body),
            _ => None,
        }
    }

    /// The field that each operand of the set operation gives each of its columns.
    fn operand_fields(&self) -> Vec<Vec<Option<usize>>> {
        let Some(body) = self.set() else {
            return Vec::new();
        };
        let whole = self.whole;
        let inputs: HashMap<_, _> = (whole.set_inputs.iter())
            .map(|input| (&input.r#ref, input.binding.producer_port.as_ref()))
            .collect();
        let mut found = vec![Vec::new(); body.columns.len()];
        for (alias, operand) in (1..).zip(&body.operands) {
            let operand = whole.set_operands.iter().find(|o| o.r#ref == *operand);
            let ports = (self.inputs.get(alias)).map_or_else(Vec::new, |i| i.ports(self.plan));
            let places: HashMap<_, _> = (ports.iter().zip(0..))
                .map(|(port, place)| (&port.r#ref, place))
                .collect();
            for (position, fields) in found.iter_mut().enumerate() {
                let field = || {
                    let read = (*inputs.get(operand?.fields.get(position)?)?)?;
                    let place = (i64::try_from(alias).ok()?, *places.get(read)?);
                    self.positions.get(&place).copied()
                };
                fields.push(field());
            }
        }
        found
    }

    /// The fields that a table keeps as [`EPOCH`].
    fn epochs(&self, contract: &SQLiteContract) -> HashSet<usize> {
        let entries = _entries(contract, self);
        let kept = |(position, (alias, ordinal)): (usize, &(i64, i64))| {
            let entry = entries.get(usize::try_from(*alias).ok()?)?.as_ref()?;
            let field = entry.fields.iter().rev().find(|f| f.ordinal == *ordinal)?;
            let storage = member_get(&field.representation, "storage")?;
            (text(member_get(storage, "kind")?)? == EPOCH).then_some(position)
        };
        self.places.iter().enumerate().filter_map(kept).collect()
    }

    /// The digits of the `Decimal` field numbered `position`.
    fn digits(&self, position: usize) -> Option<DecimalType> {
        Some((*self.decimals.get(position)?)?.0)
    }

    /// The exports to write: those that the statement reads, and those that the SQL reads by
    /// position.
    fn needed(&self, read: &HashSet<Arc<Ref>>) -> Vec<usize> {
        let mut by_position: HashSet<usize> = (self.plan.order_items.iter())
            .filter_map(|item| self.ordered_position(item))
            .collect();
        by_position.extend(self.qualification().map(|q| q.position));
        (self.plan.exports.iter().enumerate())
            .filter(|(i, export)| {
                read.contains(&export.r#ref)
                    || !self.plan.distincts.is_empty()
                    || by_position.contains(i)
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// How many columns the SELECT has.
    fn columns_written(&self) -> usize {
        self.written.as_ref().map_or(0, Vec::len) + usize::from(self.unnamed())
    }

    /// Whether the SELECT ends with a column that nothing names. It has no other column, or it
    /// returns the one row of its aggregates and writes none of them, only constants.
    fn unnamed(&self) -> bool {
        let written = self.written.as_deref().unwrap_or_default();
        written.is_empty() || self.one_row() && !written.iter().any(|at| self.aggregates_in(*at))
    }

    /// Whether the SELECT returns the one row of its aggregates, whatever its input, by itself or as
    /// the row of the grouping set of no key.
    fn one_row(&self) -> bool {
        let sets = grouping::sets_of(self.plan);
        self.aggregated && (self.plan.group_keys.is_empty() || sets.iter().any(Vec::is_empty))
    }

    /// Whether the export numbered `at` reads an aggregate of this SELECT.
    fn aggregates_in(&self, at: usize) -> bool {
        let export = self.plan.exports.get(at);
        let node = match export.and_then(|export| self.output(&export.r#ref)) {
            Some((_, Output::End(Some(End::Aggregate(found))))) => {
                // A flag is a number of its set.
                return !_function(self.ast, &found).is_some_and(|f| grouping::is_flag(&f));
            }
            Some((_, Output::End(_))) => return false,
            Some((_, Output::Expression(node))) => node,
            _ => return false,
        };
        let mut pending = vec![node];
        while let Some(node) = pending.pop() {
            if self.aggregate_of(node).is_some() {
                return true;
            }
            pending.extend(self.children(node));
        }
        false
    }

    /// The aggregate of this SELECT that `node` reads.
    fn aggregate_of(&self, node: &ProjectSQLExpression) -> Option<Arc<ProjectSQLAggregate>> {
        match self.end(node.port()?) {
            Some(End::Aggregate(found)) => Some(found),
            _ => None,
        }
    }

    /// py: line 445
    fn new(
        ast: &'a Ast,
        whole: &'a ProjectSQLPlan,
        unit: &'a Unit,
        relations: Vec<Input>,
        values: &HashSet<Arc<Ref>>,
    ) -> Self {
        let plan = &unit.plan;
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
        // A folded definition renames fields: each output carries its field.
        let folded: HashSet<_> = (plan.blocks[..unit.folded.0].iter())
            .map(|block| &block.r#ref)
            .collect();
        for projection in &plan.projections {
            let read = named_field(whole, &projection.expression);
            let renamed = read.filter(|_| folded.contains(&projection.block));
            // DISTINCT ordering reads the projected result. The reference identifies its
            // occurrence even in a self-join, and the column of an earlier SELECT.
            let shown = read.filter(|_| !plan.distincts.is_empty());
            if let Some(port) = &projection.source_port {
                carried.insert(projection.r#ref.clone(), shown.unwrap_or(port).clone());
                carried.insert(projection.export.clone(), port.clone());
            } else if let Some(port) = renamed {
                carried.insert(projection.export.clone(), port.clone());
            } else if let Some(port) = shown {
                carried.insert(projection.r#ref.clone(), port.clone());
            }
        }
        for value in &plan.let_values {
            if let Some(port) = named_field(whole, &value.expression) {
                carried.insert(value.expression.clone(), port.clone());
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
        let available: Vec<_> = (plan.sources.iter().cloned().map(Input::Table))
            .chain(plan.values_bodies.iter().cloned().map(Input::Values))
            .chain(relations)
            .collect();
        // A set operation reads its operands, and the SELECT reads it.
        let set = inputs::set(plan);
        let operands: Vec<_> = (set.iter().flat_map(|body| &body.operands))
            .filter_map(|operand| whole.set_operands.iter().find(|o| o.r#ref == *operand))
            .filter_map(|operand| available.iter().find(|i| *i.id() == operand.producer))
            .cloned()
            .collect();
        let available = match set {
            Some(body) => vec![Input::Set(body.clone())],
            None => available,
        };
        let first = joins.first().map(|join| join.inputs.0.clone());
        let last = (joins.iter())
            .rposition(|j| matches!(j.kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full))
            .map_or(0, |last| last + 1);
        let (tests, joins): (Vec<_>, Vec<_>) = (joins.into_iter().enumerate())
            .partition(|(n, join)| *n >= last && MEMBERSHIP(join.kind).is_some());
        let joins: Vec<_> = joins.into_iter().map(|(_, join)| join).collect();
        let items: Vec<_> = (first.into_iter())
            .chain(joins.iter().map(|join| join.inputs.1.clone()))
            .collect();
        let found = Self::_inputs(plan, &available, &items, &join_inputs);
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
        // Each `any(...)` and each read of a whole query of a row expression gets an input of its
        // own, which its subquery alone reads by field position. Those that nothing reads come
        // last.
        let mut read = Vec::new();
        for (_, join) in tests.iter().filter(|_| outer > 0) {
            let item = Self::_inputs(
                plan,
                &available,
                std::slice::from_ref(&join.inputs.1),
                &join_inputs,
            );
            for (input, fields) in item {
                read.push((join.clone(), input, fields));
            }
        }
        let mut tests = Vec::new();
        let mut index: HashMap<_, _> = (ends.iter().enumerate())
            .map(|(k, end)| (end.clone(), k))
            .collect();
        for (join, input, fields) in read {
            let alias = inputs.len();
            for (field, (end, port)) in fields.iter().zip(input.ports(plan)).enumerate() {
                index.insert(end.clone(), ports.len());
                ports.push(port);
                places.push((alias as i64, field as i64));
            }
            tests.push((join, alias));
            inputs.push(input);
        }
        for input in operands {
            let alias = inputs.len();
            for (field, port) in input.ports(plan).into_iter().enumerate() {
                ports.push(port);
                places.push((alias as i64, field as i64));
            }
            inputs.push(input);
        }
        let mut uses = HashMap::new();
        let mut found: Vec<_> = (plan.expression_block_uses.iter())
            .filter(|_| outer > 0)
            .filter_map(|read| {
                let mut reads = (plan.expressions.iter())
                    .filter(|e| nested_use(e).is_some_and(|u| Arc::ptr_eq(u, &read.r#ref)));
                let reader = reads.next().filter(|_| reads.next().is_none())?;
                let input = available.iter().find(|i| i.id() == &read.producer)?;
                // Rule 5a writes the `not any(...)` of an asof JOIN.
                let latest = matches!(reader.site(), ProjectSQLSite::ProjectSQLMatchSite(site)
                    if (joins.iter()).any(|j| j.r#ref == site.block && asof(ast, j)));
                let role = reader.site().role().value();
                (!latest && matches!(role, "where" | "select" | "let" | "qualify" | "match"))
                    .then_some((!values.contains(reader.r#ref()), read, input))
            })
            .collect();
        found.sort_by_key(|(unread, ..)| *unread);
        let rendered = inputs.len() + found.iter().filter(|(unread, ..)| !unread).count();
        for (_, read, input) in found {
            let alias = inputs.len();
            for (field, port) in input.ports(plan).into_iter().enumerate() {
                ports.push(port);
                places.push((alias as i64, field as i64));
            }
            uses.insert(read.r#ref.clone(), alias);
            inputs.push(input.clone());
        }
        let positions: HashMap<_, _> = places
            .iter()
            .enumerate()
            .map(|(k, place)| (*place, k))
            .collect();
        let columns = (positions.iter())
            .filter_map(|((alias, field), k)| {
                let input = inputs.get(*alias as usize)?;
                Some(((*alias, input.column(*field as usize)? as i64), *k))
            })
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
            whole,
            plan,
            unit,
            refs: reference_source_ports(plan),
            carried,
            joins,
            tests,
            join_inputs,
            leading,
            inputs,
            outer,
            written: None,
            rendered,
            uses,
            ports,
            places,
            ends,
            index,
            positions,
            columns,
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
            order_values: projected_key_values(plan),
            decimals: Vec::new(),
            averages: Vec::new(),
            handed: HashSet::new(),
            totalled: HashSet::new(),
            epochs: HashSet::new(),
            set_fields: Vec::new(),
            taken: HashSet::new(),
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
            proofs: Proofs::default(),
        };
        view.set_fields = view.operand_fields();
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
    fn _inputs(
        plan: &ProjectSQLPlan,
        available: &[Input],
        items: &[Arc<Ref>],
        join_inputs: &HashMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    ) -> Vec<(Input, Vec<Arc<Ref>>)> {
        let refs = |source: &Input| -> Vec<Arc<Ref>> {
            source
                .ports(plan)
                .iter()
                .map(|port| port.r#ref.clone())
                .collect()
        };
        if items.is_empty() {
            // A source that only `any(...)` reads is no FROM input.
            let read: Vec<_> = (available.iter())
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
        let sources: HashMap<_, _> = (available.iter())
            .map(|source| (source.id(), source))
            .collect();
        let matches: HashMap<_, _> = (plan.join_ports.iter())
            .map(|port| (port.r#ref.clone(), port.clone()))
            .collect();
        let mut found = Vec::new();
        for item in items.iter().map(|item| join_inputs.get(item)) {
            let source = item.and_then(|item| {
                let read = item.producer.as_ref().or(item.predecessor.as_ref())?;
                sources.get(read)
            });
            let (Some(item), Some(source)) = (item, source) else {
                return found;
            };
            let read: Vec<Option<&Arc<Ref>>> = (item.ports.iter())
                .map(|r#ref| matches.get(r#ref).map(|port| &port.source))
                .collect();
            let fields = refs(source);
            if read.len() != fields.len()
                || (read.iter().zip(&fields)).any(|(r, f)| r.is_none_or(|r| !Arc::ptr_eq(r, f)))
            {
                return found;
            }
            found.push(((*source).clone(), item.ports.clone()));
        }
        found
    }

    /// py: line 544: the column of the field numbered `position`.
    pub fn column(&self, position: usize, subject: Subject) -> Arc<SQLiteColumn> {
        let (alias, field) = self.places[position];
        let column = (usize::try_from(alias).ok().zip(usize::try_from(field).ok()))
            .and_then(|(alias, field)| self.inputs.get(alias)?.column(field))
            .and_then(|column| i64::try_from(column).ok());
        let units = (self.decimals.get(position).copied().flatten())
            .and_then(|(_, held, storage)| Some((storage?, held.scale())));
        let average = self.totalled.contains(&position);
        let epoch = self.epochs.contains(&position);
        Arc::new(SQLiteColumn {
            units,
            average: average.then(|| self.held(position).scale()),
            epoch,
            time: !epoch
                && (_type_name(&self.ports[position]))
                    .is_some_and(|tag| matches!(&*tag, "Date" | "Timestamp" | "Instant")),
            // `ast_rules_hold` refuses a field that the relation leaves out.
            field: column.unwrap_or(-1),
            subject,
            input: alias,
        })
    }

    /// Rule 5a joins the rows so far and one more source read.
    pub fn join_admitted(&self, join: &ProjectSQLJoin, position: usize) -> bool {
        if self.leading.len() < position + 2 || _join(join.kind).is_none() || !self.joined(join) {
            return false;
        }
        if join.kind == AuthoredJoinKind::Cross {
            return join.on.is_none() && join.site.is_none();
        }
        if self.asof(join) {
            // The type of the field at `port` and the input that has it.
            let read = |port: &Arc<Ref>| {
                let field = self.field(port)?;
                let tag = _type_name(&self.ports[field])?;
                (KEYS.contains(&tag.as_str()) && tag != "Decimal")
                    .then_some((tag, self.places[field].0))
            };
            return self.latest(join).is_some_and(|row| {
                (row.sides.iter()).all(|(a, b)| match (read(a), read(b)) {
                    (Some((a, earlier)), Some((b, joined))) => {
                        a == b && earlier <= position as i64 && joined == position as i64 + 1
                    }
                    _ => false,
                })
            });
        }
        // The plan writes a relationship call out as its body's comparisons.
        let (Some(on), Some(_)) = (&join.on, &join.site) else {
            return false;
        };
        self.on_admitted(self.expression(on), position + 1)
    }

    /// Whether a filter before a JOIN tests the rows of the JOINs before it and what it reads.
    fn test_admitted(&self, join: &ProjectSQLJoin) -> bool {
        let before = (self.joins.iter()).filter(|j| j.position < join.position);
        let on = join.on.as_ref().filter(|_| join.site.is_some());
        self.joined(join)
            && on.is_some_and(|on| self.on_admitted(self.expression(on), before.count()))
    }

    /// Whether `join` keeps the rows of its kind and its left input is the one JOIN before it.
    fn joined(&self, join: &ProjectSQLJoin) -> bool {
        let before = (self.plan.joins.iter())
            .filter(|j| j.position < join.position)
            .max_by_key(|j| j.position);
        join.rows == EXPECTED_ROWS(join.kind)
            && join.equalities.is_empty()
            && (self.join_inputs.get(&join.inputs.0)).is_some_and(|left| {
                // An earlier SELECT makes the JOINs before one that no other precedes here.
                let before = before.map(|before| &before.r#ref).or_else(|| {
                    let first = self.leading.first().map(Input::id);
                    first.filter(|id| id.kind == ProjectSQLPlanRefKind::Join)
                });
                left.predecessor.as_ref() == before
            })
    }

    pub fn asof(&self, join: &ProjectSQLJoin) -> bool {
        asof(self.ast, join)
    }

    /// The latest-row JOIN that an asof JOIN of the plan is.
    fn latest(&self, join: &ProjectSQLJoin) -> Option<LatestRow> {
        latest_row(self.ast, self.whole, join, |a, b| {
            self.field(a)
                .is_some_and(|field| self.field(b) == Some(field))
        })
    }

    /// A test that reads only the inputs up to `alias`, the ones that the JOIN joins, and what an
    /// `any(...)` in it reads. Rule 9 checks its expressions.
    pub fn on_admitted(&self, node: &ProjectSQLExpression, alias: usize) -> bool {
        let read = self.direct(node).map(|field| self.places[field].0);
        read.is_none_or(|input| input <= alias as i64 || input >= self.outer as i64)
            && (self.children(node).into_iter()).all(|child| self.on_admitted(child, alias))
    }

    /// The clause of `filter`: a `qualify` tests the rows of an earlier SELECT in a WHERE.
    fn role(&self, filter: &ProjectSQLFilter) -> &'static str {
        match filter_role(&filter.site) {
            "qualify" if self.plan.windows.is_empty() => "where",
            role => role,
        }
    }

    /// py: line 602: the predicate of the `where` or of the `having`, else None.
    pub fn filter(&self, role: &str) -> Option<&ProjectSQLExpression> {
        let found: Vec<_> = (self.plan.filters.iter())
            .filter(|f| self.role(f) == role)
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
            // What an earlier SELECT computes is a field of this one.
            E::ProjectSQLResultReference(e) => self.field(&e.port),
            E::ProjectSQLWindowReference(e) => self.field(&e.port),
            E::ProjectSQLAnyReference(e) => match (&e.r#use, e.position, &e.port) {
                (Some(read), Some(position), _) => {
                    let alias = *self.uses.get(read)? as i64;
                    self.positions.get(&(alias, position)).copied()
                }
                (None, None, Some(port)) => self.field(port),
                _ => None,
            },
            E::ProjectSQLReference(e) => (self.refs.get(&e.r#ref))
                .and_then(|(_, port)| self.index.get(&port.r#ref).copied())
                .or_else(|| self.field(&e.port)),
            _ => None,
        }
    }

    /// The position of `source` among the plan's.
    fn position(&self, source: &ProjectSQLSourceBinding) -> Option<usize> {
        (self.whole.sources.iter()).position(|s| s.r#ref == source.r#ref)
    }

    /// py: line 637
    /// shortcut: a verified plan's expression refs resolve, so a miss panics here where
    /// Python raises an IndexError; upgrade if an unverified plan ever reaches the adapter.
    pub fn expression(&self, r#ref: &Ref) -> &'a ProjectSQLExpression {
        &self.whole.expressions[usize::try_from(r#ref.position).expect("a position")]
    }

    /// The field of its own input that a `value in r` or a `scalar r.c` reads.
    fn nested_field(&self, node: &ProjectSQLExpression) -> Option<usize> {
        let (E::ProjectSQLRelationMembership(_) | E::ProjectSQLRelationScalar(_)) = node else {
            return None;
        };
        let key = nested_use(node)?;
        let alias = *self.uses.get(key)?;
        let columns = self.inputs.get(alias)?.ports(self.plan).len();
        // Check does not know the columns of a JOIN or of a VALUES relation.
        if matches!(node, E::ProjectSQLRelationMembership(_)) && columns != 1 {
            return None;
        }
        let read = (self.plan.expression_block_uses.iter()).find(|u| u.r#ref == *key)?;
        (self.positions.get(&(alias as i64, read.edge.column?))).copied()
    }

    /// py: line 640
    /// The values that the SQL of `node` reads.
    pub fn children(&self, node: &ProjectSQLExpression) -> Vec<&'a ProjectSQLExpression> {
        if let Some((fraction, ..)) = self.round(node) {
            let leaves = leaves(&fraction);
            return leaves.iter().map(|leaf| self.expression(leaf)).collect();
        }
        if self.proofs.bins.contains_key(node.r#ref()) {
            // Its width and its origin are numbers of the SQL.
            return vec![self.expression(&arguments_of(node)[1])];
        }
        if let Some(converted) = self.in_utc(node) {
            return vec![converted];
        }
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
            E::ProjectSQLScalarCall(_) | E::ProjectSQLAggregateArgumentCall(_) => {
                (arguments_of(node).iter())
                    .map(|a| self.expression(a))
                    .collect()
            }
            E::ProjectSQLAny(e) => vec![self.expression(&e.predicate)],
            E::ProjectSQLRelationMembership(e) => vec![self.expression(&e.value)],
            _ => Vec::new(),
        }
    }

    /// The levels of an `and`, an `or` or a range before `right`, its right operand or upper
    /// bound, which may hold a checked operation.
    fn guarded(&self, right: &ProjectSQLExpression) -> usize {
        let mut pending = vec![right];
        while let Some(node) = pending.pop() {
            if self.constant(node) {
                continue;
            }
            let scaled = self.proofs.scaled.get(node.r#ref());
            // The SQL writes an aggregate where it is read, with the aggregate's own recipe.
            let aggregate = self.aggregate_of(node);
            let value = (aggregate.as_ref()).map_or(node.r#ref(), |found| &found.r#ref);
            if (self.proofs.recipes.get(value)).is_some_and(Recipe::fails)
                || (self.scalar(node)).is_some_and(|(function, _)| fails(function))
                || scaled.is_some_and(|scaled| {
                    scaled.limit.is_some()
                        || (scaled.lift).is_some_and(|(from, to)| Recipe::Lift(from, to).fails())
                })
            {
                return GUARDED;
            }
            pending.extend(self.children(node));
        }
        1
    }

    pub fn arithmetic(&self, node: &ProjectSQLExpression) -> Option<String> {
        if _tag(node).as_deref() != Some("Duration") {
            return arithmetic(self.ast, node);
        }
        let counts = |child: &&ProjectSQLExpression| {
            matches!(_tag(child).as_deref(), Some("Duration" | "Int"))
        };
        operation(self.ast, node).filter(|_| self.children(node).iter().all(counts))
    }

    /// The time that `node` reads, a `local` or an `instant` with the zone `"UTC"`, whose text is that
    /// of the result.
    fn in_utc(&self, node: &ProjectSQLExpression) -> Option<&'a ProjectSQLExpression> {
        let arguments = arguments_of(node);
        let [time, zone, ..] = arguments else {
            return None;
        };
        let utc =
            matches!(self.fixed(zone), Some((LiteralValue::Str(name), _)) if &**name == "UTC");
        (utc && zoned(node)).then(|| self.expression(time))
    }

    /// The operation of `node` that gives a time, or a `Duration` from another type.
    fn timed(&self, node: &ProjectSQLExpression) -> Option<(&'static str, bool)> {
        let output = _tag(node)?;
        if let Some(bin) = self.proofs.bins.get(node.r#ref()) {
            let time = self.children(node).into_iter().next()?;
            return self.typed(time).map(|_| (bin.name, true));
        }
        if zoned(node) {
            return self.typed(self.in_utc(node)?).map(|_| (IN_UTC, true));
        }
        let args = self.children(node);
        let name = match (node, callee_name(node), args.as_slice()) {
            (E::ProjectSQLBinary(e), _, [left, right]) => {
                let (left, right) = (self.typed(left)?, self.typed(right)?);
                moved_name(&self.ast.get(e.expression).operator, &left, &right)?
            }
            // As a calendar call, a unit takes a `None`.
            (_, Some(callee), [count])
                if output == "Duration" && self.typed(count).is_none_or(|tag| tag == "Int") =>
            {
                match self.proofs.unproved.contains(node.r#ref()) {
                    true => lookup(CHECKED_DURATION, callee)?,
                    false => DURATION_UNITS.iter().find(|(unit, _)| *unit == callee)?.0,
                }
            }
            _ => return None,
        };
        Some((name, output != "Duration"))
    }

    /// The type of `node`, but for a `None`, of which an operation has no SQL.
    fn typed(&self, node: &ProjectSQLExpression) -> Option<String> {
        let none = matches!(literal_of(self.ast, node), Some(LiteralValue::None));
        _tag(node).filter(|_| !none)
    }

    /// The possible non-NULL result branches of an Int or Decimal scalar. A predicate
    /// selects a branch but never contributes a value.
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

    /// Whether `node` is an exact operand of an operation or a sum: never a bare NULL.
    pub fn operand(&self, node: &ProjectSQLExpression) -> bool {
        if _tag(node).as_deref() == Some("Duration") {
            return self.typed(node).is_some();
        }
        exact(node)
            && (self.direct(node).is_some()
                || literal_of(self.ast, node).is_some()
                || self.arithmetic(node).is_some()
                || self.proofs.recipes.contains_key(node.r#ref())
                || matches!(
                    node,
                    E::ProjectSQLResultReference(_)
                        | E::ProjectSQLParameterRead(_)
                        | E::ProjectSQLRelationScalar(_)
                )
                || (self.scalar(node)).is_some_and(|(function, _)| {
                    matches!(function, "sign" | "len") || calendar_range(function).is_some()
                })
                || self
                    .branches(node)
                    .is_some_and(|values| values.iter().all(|v| self.operand(v))))
    }

    /// The compiler has checked the signature. Preserve a single storage
    /// class even through NULL branches and decline implicit numeric widening.
    fn scalar<'n>(&self, node: &'n ProjectSQLExpression) -> Option<(&'n str, bool)> {
        let tag = _tag(node)?;
        let output = tag.as_str();
        if let Some(found) = self.timed(node) {
            return Some(found);
        }
        if self.proofs.unproved.contains(node.r#ref()) {
            let operator = self.arithmetic(node)?;
            let operator = match self.children(node).len() {
                1 if operator == "-" => "negative",
                _ => &operator,
            };
            let checked = match output {
                "Decimal" => CHECKED_DECIMAL,
                "Duration" => CHECKED_DURATION,
                _ => CHECKED_INT,
            };
            return lookup(checked, operator).map(|function| (function, false));
        }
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
            // The units of the value at the places of the result are its value there.
            E::ProjectSQLCast(_) if output == "Decimal" => "positive",
            E::ProjectSQLUnary(e) => match self.ast.get(e.expression).operator.as_str() {
                "-" if output == "Float" => "negative_float",
                "+" if matches!(output, "Float" | "Int" | "Decimal" | "Duration") => "positive",
                _ => return None,
            },
            _ => match callee_name(node)? {
                "abs" if output == "Float" => "abs_float",
                // One that has no recipe changes no value.
                "round" if self.round(node).is_some() => "positive",
                // The microseconds are the units of the seconds at six places.
                "total_seconds" => "positive",
                name => name,
            },
        };
        let args = self.children(node);
        if callee_name(node).is_some() {
            let tags: Option<Vec<_>> = args.iter().map(|arg| _tag(arg)).collect();
            let tags = tags.unwrap_or_default();
            let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
            let unit = match args.first().and_then(|unit| literal_of(self.ast, unit)) {
                Some(LiteralValue::Str(unit)) => Some(&**unit),
                _ => None,
            };
            if calendar_types(function, output, &tags, unit) {
                let function = calendar_name(function, output, unit);
                return Some((function, output != "Int"));
            }
        }
        let chosen = matches!(function, "conditional" | "coalesce" | "nullif");
        if !(TYPES.contains(&output) || chosen && ordered(output))
            || !scalar_arity(function, args.len())
        {
            return None;
        }
        // An `Int` beside a `Decimal` stands there as its units.
        let has_type = |arg: &ProjectSQLExpression, expected: &str| {
            matches!(literal_of(self.ast, arg), Some(LiteralValue::None))
                || _tag(arg).as_deref() == Some(expected)
                || (expected == "Decimal" && exact(arg))
        };
        let all = |name: &str| args.iter().all(|arg| has_type(arg, name));
        let holds = match function {
            "positive" if callee_name(node) == Some("total_seconds") => all("Duration"),
            "positive" if output == "Decimal" => exact(args[0]),
            "positive" | "negative_float" | "abs_float" => _tag(args[0]).as_deref() == Some(output),
            // SQLite converts an `Int` beside a `Float` to binary64.
            "+" | "-" | "*" | "/" => {
                self.compared(&args).as_deref() == Some("Float")
                    && !(args.iter()).any(|arg| _tag(arg).as_deref() == Some("Decimal"))
            }
            "sign" => exact(args[0]),
            "cast_text" | "cast_float" => _tag(args[0]).as_deref() == Some("Int"),
            "conditional" => {
                has_type(args[0], "Bool") && args[1..].iter().all(|arg| has_type(arg, output))
            }
            "coalesce" | "nullif" => all(output),
            "same_value" => {
                let operand = self.compared(&args)?;
                // As `==` compares them: the bytes of two fields.
                let admitted = ordered(&operand)
                    || operand == "Bytes" && args.iter().all(|arg| self.direct(arg).is_some());
                return (output == "Bool" && admitted)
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
        holds.then_some((function, binary_collation(Some(output))))
    }

    /// Whether `node` is a `replace` whose replacement may be NULL and whose search text may be
    /// empty, for which SQLite's REPLACE returns the text instead of NULL.
    fn null_replacement(&self, node: &ProjectSQLExpression) -> bool {
        callee_name(node) == Some("replace")
            && matches!(self.children(node).as_slice(), [_, search, replacement]
                if replacement.value_type().nullability != EffectiveNullability::NonNull
                    && !matches!(literal_of(self.ast, search),
                        Some(LiteralValue::Str(text)) if !text.is_empty()))
    }

    /// py: line 676: rule 9 at one node of a `select`, `where`, aggregate argument or
    /// computed `order by` key, whose own type rule 13 checks.
    pub fn admitted(&self, node: &ProjectSQLExpression) -> bool {
        if _tag(node).as_deref() == Some("UUID") {
            return self.direct(node).is_some()
                || self.nested_field(node).is_some()
                || matches!(node, E::ProjectSQLParameterRead(_))
                || matches!(node, E::ProjectSQLResultReference(e) if self.end(&e.port).is_some())
                || self.scalar(node).is_some();
        }
        match node {
            E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLWindowReference(_)
            | E::ProjectSQLAnyReference(_) => {
                return self.direct(node).is_some();
            }
            E::ProjectSQLAny(_) | E::ProjectSQLRelationExists(_) => {
                return nested_use(node).is_some_and(|key| self.uses.contains_key(key));
            }
            E::ProjectSQLRelationScalar(_) => return self.nested_field(node).is_some(),
            E::ProjectSQLRelationMembership(e) => {
                let column = (self.nested_field(node)).and_then(|f| _type_name(&self.ports[f]));
                let value = self.expression(&e.value);
                return column.is_some_and(|tag| {
                    ordered(&tag)
                        && (_tag(value).as_ref() == Some(&tag)
                            || (matches!(tag.as_str(), "Int" | "Decimal") && exact(value)))
                });
            }
            // A `having` or composed output read of a group key or aggregate; rules 10 and 11
            // own which aggregates and outputs.
            E::ProjectSQLResultReference(e) => {
                return self.end(&e.port).is_some();
            }
            _ => {}
        }
        if let Some(value) = literal_value(self.ast, node) {
            let negated = self.negated.contains(&id_of(node.r#ref()));
            return literal_text(&value, negated).is_some();
        }
        if self.arithmetic(node).is_some() || self.proofs.recipes.contains_key(node.r#ref()) {
            return (self.children(node).into_iter()).all(|child| self.operand(child));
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
                        _ => true,
                    }
            }
            E::ProjectSQLBetween(_) => {
                let children = self.children(node);
                (self.tested(&children)).is_some_and(|tag| ordered(&tag))
                    && (!self.apart(&children) || self.two_tests(node))
            }
            // PostgreSQL's emission takes no list of a `Date` beside a `Timestamp`.
            E::ProjectSQLMembership(_) => {
                let children = self.children(node);
                let tag = self.tested(&children);
                tag.as_deref().is_some_and(ordered)
                    && !(children.iter())
                        .any(|child| conversion(self.ast, child, tag.as_deref()).is_some())
            }
            E::ProjectSQLBinary(e) => {
                has(LOGICAL, &self.ast.get(e.expression).operator) || self.scalar(node).is_some()
            }
            E::ProjectSQLScalarCall(_)
            | E::ProjectSQLAggregateArgumentCall(_)
            | E::ProjectSQLConditional(_)
            | E::ProjectSQLCast(_) => self.scalar(node).is_some(),
            E::ProjectSQLUnary(e) => {
                self.ast.get(e.expression).operator == "not" || self.scalar(node).is_some()
            }
            E::ProjectSQLParameterRead(_) | E::ProjectSQLIsNull(_) => true,
            _ => false,
        }
    }

    /// The type `operands` compare as: one type, where a `Text` literal beside a `Date`, `UUID` or
    /// `Timestamp` compares as the value it spells ([`spelled`]), a `Date` beside a `Timestamp` as its
    /// first instant, an `Int` beside a `Decimal` as its units, and one beside a `Float` as `Float(value)`.
    pub fn compared(&self, operands: &[&ProjectSQLExpression]) -> Option<String> {
        if operands.iter().all(|operand| exact(operand)) {
            let decimal =
                |operand: &&ProjectSQLExpression| _tag(operand).is_some_and(|tag| tag == "Decimal");
            let tag = if operands.iter().any(decimal) {
                "Decimal"
            } else {
                "Int"
            };
            return Some(tag.to_owned());
        }
        // `Decimal` values too compare with a `Float` as the nearest binary64.
        let number =
            |tag: Option<String>| matches!(tag.as_deref(), Some("Int" | "Float" | "Decimal"));
        if operands.iter().all(|operand| number(_tag(operand))) {
            return Some("Float".to_owned());
        }
        let holds = |tag: &str| (operands.iter()).any(|o| _tag(o).is_some_and(|own| own == tag));
        let civil = ["Timestamp", "Date", "UUID"]
            .into_iter()
            .find(|tag| holds(tag));
        // PostgreSQL's emission gives a literal the type of the first of them.
        let first = (operands.iter().filter_map(|operand| _tag(operand)))
            .find(|tag| matches!(tag.as_str(), "Date" | "Timestamp"));
        let dated = first.is_some_and(|tag| tag == "Date");
        let mut found: Option<String> = None;
        for operand in operands {
            let own = _tag(operand)?;
            let tag = match (civil, literal_of(self.ast, operand)) {
                (Some(civil), Some(LiteralValue::Str(text)))
                    if constants::spells(civil, text)
                        || dated && spelled(civil, text).is_some() =>
                {
                    civil.to_owned()
                }
                (Some(civil), _) if own == "Date" => civil.to_owned(),
                _ => own,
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

    /// Whether a chain with a `Float` compares two exact numbers, its value and a bound, of which one
    /// BETWEEN over Floats would not keep all values apart.
    fn apart(&self, children: &[&ProjectSQLExpression]) -> bool {
        let Some((value, bounds)) = children.split_first() else {
            return false;
        };
        let null = |child| matches!(literal_of(self.ast, child), Some(LiteralValue::None));
        let alike = |bound| {
            let digits = [*value, bound].map(|child| self.number_digits(child));
            matches!(digits, [Some(value), Some(bound)]
                if decimal_types::compare_as_floats(value, bound))
        };
        exact(value)
            && bounds
                .iter()
                .any(|bound| _tag(bound).as_deref() == Some("Float"))
            && (bounds.iter()).any(|bound| exact(bound) && !null(bound) && !alike(bound))
    }

    /// Whether the SQL of a chain is a test for each bound (`apart`): of `Int` values, whose value, a
    /// column or a literal, stands twice. A `Decimal` stands in one form, its units or a `Float`.
    fn two_tests(&self, node: &ProjectSQLExpression) -> bool {
        let children = self.children(node);
        matches!(node, E::ProjectSQLBetween(_))
            && self.apart(&children)
            && !(children.iter()).any(|child| _tag(child).as_deref() == Some("Decimal"))
            && (self.direct(children[0]).is_some() || literal_of(self.ast, children[0]).is_some())
    }

    /// The digits of an `Int` or a `Decimal`, where its column or its type states them.
    fn number_digits(&self, node: &ProjectSQLExpression) -> Option<DecimalType> {
        let field = self.direct(node).or_else(|| self.nested_field(node));
        (field.and_then(|field| self.digits(field)))
            .or(node.value_type().digits.0)
            .or_else(|| (_tag(node).as_deref() == Some("Int")).then_some(decimal_types::INT))
    }

    /// The type as which `node` compares its operands, where it reads one of another type so
    /// (`conversion`): one look at all of them.
    fn converted(&self, node: &ProjectSQLExpression) -> Option<String> {
        let compares = matches!(
            node,
            E::ProjectSQLComparison(_) | E::ProjectSQLBetween(_) | E::ProjectSQLMembership(_)
        ) || callee_name(node) == Some("same_value");
        (compares.then(|| self.tested(&self.children(node)))).flatten()
    }

    /// Whether a DISTINCT compares each output, of a type whose values SQLite compares as they are
    /// stored. The plan has proved row equivalence.
    fn distinct_rows(&self) -> bool {
        let plan = self.plan;
        let [distinct] = plan.distincts.as_slice() else {
            return false;
        };
        !plan.exports.is_empty()
            && plan.quotient_fields.len() == plan.exports.len()
            && plan
                .quotient_fields
                .iter()
                .zip(&plan.exports)
                .all(|(field, export)| {
                    Arc::ptr_eq(&field.distinct, &distinct.r#ref)
                        && Arc::ptr_eq(&field.canonical, export)
                        && _type_name(export).is_some_and(|tag| ordered(&tag))
                })
    }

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
        let computed = self.aggregated || !self.plan.distincts.is_empty();
        self.shown(port, computed).or_else(|| {
            // Beside a window over groups, a value over aggregates is an output of this SELECT.
            let read = self.key(item).ok()?.is_some() || self.computed_key(item).is_some();
            self.shown(port, !read)
        })
    }

    /// The one output at `port` that is a window or that an aggregated relation or one with a
    /// DISTINCT computes.
    fn selected_window(&self, port: &Arc<Ref>) -> Option<usize> {
        self.shown(port, self.aggregated || !self.plan.distincts.is_empty())
    }

    /// The one output at `port` that is a window or, where `computed`, any other value.
    fn shown(&self, port: &Arc<Ref>, computed: bool) -> Option<usize> {
        let origin = self.origin(port);
        let mut positions = self
            .plan
            .exports
            .iter()
            .enumerate()
            .filter_map(|(i, export)| {
                let read = match self.windowed.get(&export.r#ref) {
                    Some(w) => [&w.r#ref, &w.window, &w.export].contains(&origin),
                    None => {
                        computed
                            && (self.projections.get(&export.r#ref))
                                .is_some_and(|p| [&p.r#ref, &p.export].contains(&origin))
                    }
                };
                read.then_some(i)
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

    /// Whether an outer SELECT tests the `qualify` by the position of a selected window.
    pub fn wrapped(&self) -> bool {
        self.qualification().is_some()
            && self.plan.distincts.is_empty()
            && (self.plan.order_items.iter()).all(|item| self.ordered_position(item).is_some())
    }

    // QUALIFY runs outside the projection. No hidden column or alias can
    // stand in for an input field that has several output occurrences.
    fn ordered_position(&self, item: &ProjectSQLOrderItem) -> Option<usize> {
        // The rows of a DISTINCT are its outputs.
        if self.aggregated
            && !self.plan.distincts.is_empty()
            && let Some(key) = self.key(item).ok()?
        {
            return self.plan.exports.iter().position(|export| {
                (self.grouped.get(&export.r#ref))
                    .and_then(|grouped| self.end(&grouped.input))
                    .is_some_and(|end| end.id() == key.id())
            });
        }
        if item.projected() {
            return self.selected_window(&item.value).or_else(|| {
                // An output that shows a field of one stage reads that field itself.
                if self.filter("qualify").is_none() && self.key(item).ok()?.is_some() {
                    return None;
                }
                let output = self.origin(&item.value);
                self.plan.exports.iter().position(|export| {
                    (self.projections.get(&export.r#ref)).is_some_and(|p| {
                        self.origin(&p.r#ref) == output && is_key(self.expression(&p.expression))
                    })
                })
            });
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

    /// The value of the output `export`, and the plan object that gives it. A stage returns what
    /// its ports carry.
    fn output<'v>(&'v self, export: &'v Arc<Ref>) -> Option<(&'v Arc<Ref>, Output<'a>)> {
        if let Some(grouped) = self.grouped.get(export) {
            return Some((&grouped.r#ref, Output::End(self.end(&grouped.input))));
        }
        if let Some(windowed) = self.windowed.get(export) {
            let value = match self.windows.get(&windowed.window) {
                Some(window) => Output::Window(window.clone()),
                None => Output::End(self.end(&windowed.input)),
            };
            return Some((&windowed.r#ref, value));
        }
        if let Some(projection) = self.projections.get(export) {
            let value = Output::Expression(self.expression(&projection.expression));
            return Some((&projection.r#ref, value));
        }
        if !self.unit.stage() {
            return None;
        }
        let origin = self.origin(export);
        let value = match self.windows.get(origin) {
            Some(window) => Output::Window(window.clone()),
            None if (self.plan.let_values.iter()).any(|value| value.expression == *origin) => {
                Output::Expression(self.expression(origin))
            }
            None => Output::End(Some(self.end(origin)?)),
        };
        Some((export, value))
    }

    /// The value of a computed key that no output shows.
    fn computed_key(&self, item: &ProjectSQLOrderItem) -> Option<&'a ProjectSQLExpression> {
        let node = self.expression(self.order_values.get(&item.source.item)?);
        is_key(node).then_some(node)
    }

    /// py: line 712: the source port, group key or aggregate one `order by` item reads.
    pub fn key(&self, item: &ProjectSQLOrderItem) -> Got<Option<End>> {
        if item.projected() {
            return Ok(self.key_end(self.end(&item.value)));
        }
        let order = (self.plan.order_expressions)
            .get(usize::try_from(item.expression.position).map_err(|_| Missing)?)
            .ok_or(Missing)?;
        let mut hidden = (self.plan.hidden_order_requirements.iter())
            .filter(|h| Arc::ptr_eq(&h.item, &item.r#ref));
        if item.uses.len() != 1 || !order.operands.is_empty() {
            return Ok(None);
        }
        // A DISTINCT sorts by a field that an output shows, also where the key names its `let`.
        if let Some(hidden) = hidden.next() {
            let [(_, image)] = hidden.input_images.as_slice() else {
                return Ok(None);
            };
            let field = self.field(image);
            let shown = field.is_some()
                && (self.plan.projections.iter())
                    .any(|p| self.direct(self.expression(&p.expression)) == field);
            return Ok(self.key_end(self.end(image).filter(|_| shown)));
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
        Ok(self.key_end(found))
    }

    /// `found` when an `order by` key can read it.
    fn key_end(&self, found: Option<End>) -> Option<End> {
        if !self.aggregated {
            return found.filter(|end| matches!(end, End::Field(port)
                if self.field(port).is_some_and(|field| _type_name(&self.ports[field]).as_deref() != Some("Bytes"))));
        }
        found.filter(|end| self.selected.contains(&end.id()))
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
            || (window.selected.is_none() && !self.unit.stage())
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
                if !_type_name(&self.ports[field]).is_some_and(|tag| ordered(&tag)) {
                    return Ok(None);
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
                // The argument, where it is a Decimal, that the SQL holds as units.
                let scaled = (used.first())
                    .and_then(|u| match fields.get(&u.r#ref)? {
                        WindowKey::Field(field) => Some(*field),
                        WindowKey::Expression(_) => None,
                    })
                    .filter(|f| _type_name(&self.ports[*f]).as_deref() == Some("Decimal"));
                let found = match (&arg.parameter, arg.expression) {
                    // A bound number is not in the units of a Decimal.
                    (Some(p), _) if scaled.is_none() && TYPES.contains(&p.tag.as_str()) => {
                        LagDefault::Parameter(p.ordinal)
                    }
                    (None, Expr::LiteralExpr(literal)) => LagDefault::Literal(literal),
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
            let Some(tag) = _type_name(&self.ports[field]).filter(|t| admitted.contains(&&**t))
            else {
                return Ok(None);
            };
            if let Some((LagDefault::Literal(literal), _)) = &default {
                let value = &self.ast.get(*literal).value;
                // One with more places than the argument would change those of every row.
                let held = self.held(field);
                let fits = tag != "Decimal"
                    || match held {
                        Held::Units(scale) => matches!(
                            literal_units(value, scale.into(), Rounding::Down),
                            Some(LiteralValue::Int(_))
                        ),
                        Held::Pair(scale) => pair_constant(value, false, scale, false).is_some(),
                    } && literal_held(value).scale() <= held.scale();
                if !matches!(value, LiteralValue::None)
                    && (literal_text(&value.typed(&tag), false).is_none() || !fits)
                {
                    return Ok(None);
                }
            }
            argument = Some((first.r#ref.clone(), field));
        }
        let mut directions = Vec::new();
        for r#use in &orders {
            let order = (policy.orders)
                .get(usize::try_from(r#use.role_position).map_err(|_| Missing)?)
                .ok_or(Missing)?;
            directions.push((
                order.effective_direction.clone(),
                self.ast.get(order.order_item).null_order().is_first(),
            ));
        }
        if !directions.iter().all(|(d, _)| d == "asc" || d == "desc") {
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
                .map(|(u, (direction, nulls_first))| {
                    (
                        u.r#ref.clone(),
                        fields[&u.r#ref].clone(),
                        direction == "desc",
                        *nulls_first,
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
        let written = self.written.as_deref().unwrap_or_default();
        if self.unnamed() {
            found.push(Counted::Leaf);
        }
        for export in written.iter().filter_map(|i| plan.exports.get(*i)) {
            if inputs::direct(plan).is_some() {
                found.push(Counted::Leaf);
            } else if let Some((_, output)) = self.output(&export.r#ref) {
                found.push(match output {
                    Output::End(end) => counted(end),
                    Output::Window(window) => Counted::Window(window),
                    Output::Expression(node) => Counted::Expression(node.clone()),
                });
            }
        }
        for join in &self.joins {
            if let Some(on) = &join.on {
                found.push(Counted::Expression(self.expression(on).clone()));
            }
        }
        for filter in plan.filters.iter().filter(|f| self.role(f) != "where") {
            found.push(Counted::Expression(
                self.expression(&filter.predicate).clone(),
            ));
        }
        found.extend(plan.group_keys.iter().map(|_| Counted::Leaf));
        for item in &plan.order_items {
            found.push(match self.computed_key(item) {
                _ if self.ordered_position(item).is_some() => Counted::Leaf,
                Some(node) => Counted::Expression(node.clone()),
                None => counted(self.key(item)?),
            });
        }
        Ok(found)
    }

    /// `size` of the statement the plan admits, counted from the plan.
    pub fn planned(views: &[Self]) -> Got<(i64, i64)> {
        let mut levels: Vec<i64> = Vec::new();
        let (mut nodes, mut depth) = (-1, 0);
        for view in views {
            let level = nesting(view.relations().map(|(_, unit)| unit), &levels);
            levels.push(level);
            if view.written.is_some() {
                let (own, deep) = view.select_planned()?;
                nodes += 1 + own;
                depth = depth.max(level + deep);
            }
        }
        Ok((nodes, depth))
    }

    /// The alias and the unit of each relation that the SELECT reads.
    fn relations(&self) -> impl Iterator<Item = (usize, usize)> {
        (self.inputs[..self.rendered].iter().enumerate()).filter_map(|(alias, input)| match input {
            Input::Relation(relation) => Some((alias, relation.unit)),
            _ => None,
        })
    }

    /// The levels that the SQL adds around `node` to bring it to the decimal places of its reader.
    /// The scaling of a membership test is that of its relation's column.
    fn scaled_levels(&self, node: &ProjectSQLExpression) -> usize {
        let membership = matches!(node, E::ProjectSQLRelationMembership(_));
        let scaling = self.proofs.scaled.get(node.r#ref()).filter(|_| !membership);
        scaling.map_or(0, |scaling| {
            if let Some((from, to)) = scaling.lift {
                return match self.constant(node) {
                    true => 0,
                    false => Recipe::Lift(from, to).levels() as usize,
                };
            }
            let literal = literal_of(self.ast, node).is_some();
            let power = if literal { 0 } else { scaling.power };
            scaled_levels(power, scaling.limit.is_some()) as usize
        })
    }

    /// The fields that the operands of the set operation give each column that the SQL writes, and
    /// what brings a `Decimal` to how the column stands.
    fn set_columns(&self) -> Got<Vec<Vec<(usize, Option<SetValue>)>>> {
        let Some(body) = self.set() else {
            return Ok(Vec::new());
        };
        let written = self.written.as_deref().unwrap_or_default();
        let column = |position: &usize| {
            let held = self.held(*position);
            let field = |field: Option<usize>| {
                let field = field.ok_or(Missing)?;
                let own = self.held(field);
                if untyped_none(&self.ports[field]) {
                    return Ok((field, Some(SetValue::Null)));
                }
                let more = held.scale().checked_sub(own.scale()).ok_or(Missing)?;
                let value = match (own.pair(), held.pair()) {
                    _ if own == held => None,
                    (_, true) => Some(SetValue::Pair(Recipe::Lift(own, To::Pair(held.scale())))),
                    (false, false) => Some(SetValue::Units(more)),
                    (true, false) => return Err(Missing),
                };
                Ok((field, value))
            };
            let fields = self.set_fields.get(*position).ok_or(Missing)?;
            ensure(fields.len() == body.operands.len())?;
            fields.iter().copied().map(field).collect()
        };
        written.iter().map(column).collect()
    }

    /// Whether the SQL writes `node`, a number literal, as the text of a pair.
    fn constant(&self, node: &ProjectSQLExpression) -> bool {
        let scaling = self.proofs.scaled.get(node.r#ref());
        matches!(
            scaling.and_then(|scaling| scaling.lift),
            Some((_, To::Pair(_)))
        ) && signed_literal(self, node).is_some()
    }

    /// py: line 845: the size of this SELECT.
    fn select_planned(&self) -> Got<(i64, i64)> {
        let plan = self.plan;
        let results = self.columns_written();
        let mut nodes = 2 + self.joins.len() + results + plan.group_keys.len();
        nodes += self.rendered - self.outer;
        let mut depth = 0;
        if let Some(body) = self.set() {
            let columns = self.set_columns()?;
            nodes += body.operands.len() * (1 + columns.len().max(1));
            let lifted = columns
                .iter()
                .flatten()
                .filter_map(|(_, value)| value.as_ref());
            depth = 1 + lifted.map(SetValue::levels).max().unwrap_or(0) as usize;
        }
        if self.filter("qualify").is_some() {
            nodes += results + 1;
        }
        for input in &self.inputs[..self.rendered] {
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
        let mut pending: Vec<(Counted, usize)> =
            self.roots()?.into_iter().map(|root| (root, 1)).collect();
        let predicates: Vec<_> = (self.tests.iter())
            .filter_map(|(join, _)| {
                let on = self.expression(join.on.as_ref()?);
                let negated = join.kind == AuthoredJoinKind::Anti;
                Some((on, Counted::Test(on.clone(), negated)))
            })
            .chain(
                (plan.filters.iter())
                    .filter(|f| self.role(f) == "where")
                    .map(|f| self.expression(&f.predicate))
                    .map(|predicate| (predicate, Counted::Expression(predicate.clone()))),
            )
            .collect();
        nodes += predicates.len().saturating_sub(1);
        // The predicates fold to the left, so each `AND` holds the ones before it.
        let mut level = 1;
        for (i, (predicate, counted)) in predicates.into_iter().enumerate().rev() {
            if i > 0 {
                level += self.guarded(predicate);
            }
            pending.push((counted, level));
        }
        while let Some((mut node, mut level)) = pending.pop() {
            while let Counted::Expression(call) = &node
                && let Some(time) = self.in_utc(call)
            {
                node = Counted::Expression(time.clone());
            }
            nodes += 1;
            if let Counted::Expression(e) = &node {
                level += self.scaled_levels(e);
            }
            if let Counted::Expression(E::ProjectSQLResultReference(e)) = &node {
                node = counted(self.end(&e.port)); // rendered as the key or aggregate
            }
            let recipe = |r#ref: &Arc<Ref>| self.proofs.recipes.get(r#ref);
            let around = match &node {
                Counted::Aggregate(found) => recipe(&found.r#ref),
                Counted::Window(found) => recipe(&found.r#ref),
                _ => None,
            };
            level += around.map_or(0, Recipe::levels) as usize;
            if let Counted::Averaged(found) = node {
                node = Counted::Aggregate(found);
            }
            depth = depth.max(level);
            let children: Vec<Counted> = match &node {
                Counted::Averaged(_) => Vec::new(),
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
                                .chain(found.orders.iter().map(|(_, k, ..)| k))
                                .map(|key| match key {
                                    WindowKey::Field(_) => Counted::Leaf,
                                    WindowKey::Expression(r) => {
                                        Counted::Expression(self.expression(r).clone())
                                    }
                                }),
                        )
                        .collect(),
                },
                // A literal beside a pair is one text, with its sign.
                Counted::Expression(e) if self.constant(e) => Vec::new(),
                Counted::Expression(e) if let Some(Recipe::Mean { .. }) = recipe(e.r#ref()) => {
                    let mut children = self.children(e).into_iter();
                    let average = children.next().and_then(|node| self.end(node.port()?));
                    let average = match average {
                        Some(End::Aggregate(average)) => Counted::Averaged(average),
                        Some(End::Field(_)) => Counted::Leaf,
                        _ => return Err(Missing),
                    };
                    std::iter::once(average)
                        .chain(children.map(|child| Counted::Expression(child.clone())))
                        .collect()
                }
                Counted::Expression(e) if self.two_tests(e) => {
                    let children = self.children(e);
                    let (value, bounds) = children.split_first().ok_or(Missing)?;
                    (bounds.iter())
                        .map(|bound| Counted::Range((*value).clone(), (*bound).clone()))
                        .collect()
                }
                Counted::Range(value, bound) => [value, bound]
                    .map(|side| Counted::Expression(side.clone()))
                    .into(),
                Counted::Expression(e) => (self.children(e).into_iter())
                    .map(|child| Counted::Expression(child.clone()))
                    .chain(self.nested_field(e).map(|_| Counted::Leaf))
                    .chain((self.proofs.bins.get(e.r#ref()).into_iter()).flat_map(|_| {
                        [Counted::Leaf, Counted::Leaf] // the numbers of a `date_bin`
                    }))
                    .collect(),
                Counted::Test(on, true) => vec![Counted::Test(on.clone(), false)],
                Counted::Test(on, false) => vec![Counted::Expression(on.clone())],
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
                    Counted::Expression(e) if let Some(found) = recipe(e.r#ref()) => {
                        found.levels() as usize
                    }
                    Counted::Expression(e) => levels(self.scalar(e).map(|(name, _)| name)) as usize,
                    _ => 1,
                };
            let tag = match &node {
                Counted::Expression(e) => self.converted(e),
                Counted::Range(value, bound) => self.compared(&[value, bound]),
                _ => None,
            };
            for child in children {
                let converts = matches!(&child, Counted::Expression(child)
                    if conversion(self.ast, child, tag.as_deref()).is_some());
                nodes += usize::from(converts);
                pending.push((child, below + usize::from(converts)));
            }
        }
        let arms = grouping::sets_of(plan).len().max(1) as i64;
        Ok(((nodes as i64).saturating_mul(arms), depth as i64))
    }
}

/// The `Int` operation whose result can leave signed 64 bits or whose divisor can be zero, or
/// the exact one on the units of a `Decimal`.
fn arithmetic(ast: &Ast, node: &ProjectSQLExpression) -> Option<String> {
    exact(node).then(|| operation(ast, node)).flatten()
}

fn operation(ast: &Ast, node: &ProjectSQLExpression) -> Option<String> {
    match node {
        E::ProjectSQLBinary(e) => {
            let operator = &ast.get(e.expression).operator;
            let quotient = matches!(operator.as_str(), "/" | "%");
            (ARITHMETIC.contains(&operator.as_str())
                && !(quotient && _tag(node).as_deref() != Some("Int")))
            .then(|| operator.clone())
        }
        E::ProjectSQLUnary(e) => (ast.get(e.expression).operator == "-").then(|| "-".to_owned()),
        _ => (callee_name(node) == Some("abs") && arguments_of(node).len() == 1)
            .then(|| "abs".to_owned()),
    }
}

fn asof(ast: &Ast, join: &ProjectSQLJoin) -> bool {
    ast.get(join.source.source.r#use.clause).asof
}

/// The arguments of a scalar call, also of one in an aggregate argument.
fn arguments_of(node: &ProjectSQLExpression) -> &[Arc<Ref>] {
    match node {
        E::ProjectSQLScalarCall(e) => &e.arguments,
        E::ProjectSQLAggregateArgumentCall(e) => &e.arguments,
        _ => &[],
    }
}

/// The read of a whole query that an `any(...)`, `exists r`, `value in r` or `scalar r.c` makes.
fn nested_use(node: &ProjectSQLExpression) -> Option<&Arc<Ref>> {
    match node {
        E::ProjectSQLAny(e) => Some(&e.r#use),
        E::ProjectSQLRelationExists(e) => Some(&e.r#use),
        E::ProjectSQLRelationMembership(e) => Some(&e.r#use),
        E::ProjectSQLRelationScalar(e) => Some(&e.r#use),
        _ => None,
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
/// 3.1, 5a as 5.1, 5b as 5.2 and 5c as 5.3.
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
    whole: &'a ProjectSQLPlan,
    views: &'a [_View<'a>],
    /// The SELECT that the rules read, its part of the plan and its definition's place.
    view: &'a _View<'a>,
    plan: &'a ProjectSQLPlan,
    statement: Span,
    /// What the statement reads (`read_values`). The SQL has no other value.
    read: &'a HashSet<Arc<Ref>>,
    ordered: Vec<Arc<ProjectSQLSourceBinding>>,
    found: RefCell<BTreeMap<u32, Arc<Blocker>>>,
}

/// The position of a key among those of its source, after that source's in the plan.
type KeyPlace = (usize, usize);

/// What the readers of a SELECT rely on about its rows.
#[derive(Default)]
struct Facts {
    /// The range of each export, by position, of the units for a `Decimal`: any `Int` for
    /// another type.
    bounds: Vec<Bounds>,
    /// The digits of each `Decimal` export, and how it stands.
    digits: Vec<Option<(DecimalType, Held)>>,
    /// What each export was computed from that is the average of a group ([`_View::average`]).
    averages: Vec<Option<(DecimalType, Held)>>,
    /// How many rows there are at most, by the keys that each count rests on.
    rows: Vec<(BTreeSet<KeyPlace>, i128)>,
    /// How many rows there are at most in any database.
    most: i128,
}

/// py: `_project/project_sqlite_emission.py:871`: rules 1-35, at most one blocker per rule, at
/// its first failing site.
pub struct _Rules {
    /// The first keys that bound each mixed-sign sum.
    sum_bounds: BTreeSet<KeyPlace>,
    pub found: BTreeMap<u32, Arc<Blocker>>,
    pub limits: ResourceLimits,
    pub source_map: Option<Arc<ProjectSQLSourceMap>>,
    pub assessment: Option<Arc<ProjectSQLTargetAssessmentVerification>>,
}

/// The refusal of a statement's clauses.
fn refused_shape(site: Span) -> Arc<Blocker> {
    Arc::new(Blocker::new(
        "PIE-B1003",
        "query_shape_not_admitted",
        BlockerSubject::Other,
        Some(site),
    ))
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
                let detail = unplanned_detail(unavailable.blockers.first().map(|b| b.kind));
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
                    sum_bounds: BTreeSet::new(),
                    found: found.into_inner(),
                    limits,
                    source_map: None,
                    assessment: None,
                };
            }
        };
        let units = units(ast, plan).unwrap_or_default();
        let views = _View::all(ast, plan, &units, contract);
        let Some(view) = views.last() else {
            found
                .borrow_mut()
                .insert(rule_key(5.0), refused_shape(statement));
            return Self {
                sum_bounds: BTreeSet::new(),
                found: found.into_inner(),
                limits,
                source_map: None,
                assessment: None,
            };
        };
        let mut ordered = plan.sources.clone();
        ordered.sort_by_key(|s| _key(&ast.get(s.declaration).span));
        let read = read_values(plan);
        let checker = Checker {
            ast,
            checked,
            contract,
            whole: plan,
            views: &views,
            view,
            plan: view.plan,
            statement,
            read: &read,
            ordered,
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
        let mut sum_bounds = BTreeSet::new();
        for view in self.views {
            self.view = view;
            self.plan = view.plan;
            self.statement = span_of(self.ast, occ_def_raw(&self.definition()));
            self.select();
            sum_bounds.extend(&view.proofs.sum_bounds);
        }
        if self.whole.sources.is_empty() && self.whole.values_bodies.is_empty() {
            self.fail_at(6.0, "PIE-B1003", "source_count_not_admitted");
        }
        self.fields();
        self.environment(&limits);
        let (source_map, assessment) = self.evidence();
        for source in &self.ordered {
            self.source(source);
        }
        _Rules {
            sum_bounds,
            found: self.found.into_inner(),
            limits,
            source_map: Some(source_map),
            assessment: Some(assessment),
        }
    }

    /// The definition whose rows the SELECT returns.
    fn definition(&self) -> OccDef {
        self.view.unit.head.entry.owner().definition.clone()
    }

    /// The rules of one SELECT.
    fn select(&self) {
        self.shape();
        self.windows();
        self.joins();
        // Rule 5 refuses such a JOIN, and the view then has only the fields of the inputs before
        // it: rules 9-13, which read fields, are not checked.
        if !self.view.inputs.is_empty() || self.view.joins.is_empty() {
            self.values();
            self.aggregates();
            self.projections();
            self.keys();
        }
        self.result_limits();
    }

    /// py: line 967
    fn shape(&self) {
        let (ast, plan) = (self.ast, self.plan);
        let (prefix, predicates) = self.view.unit.folded;
        // A LET adds no clause. What reads its value repeats it as a window key or reads the
        // stage that computes it. A stage returns the rows before the next clause of its
        // definition.
        let clauses: Vec<&str> = (plan.blocks[prefix..].iter())
            .flat_map(|block| block.operators.iter().map(operator_kind))
            .map(|kind| match kind {
                "qualify" if plan.windows.is_empty() => "row_filter",
                kind => kind,
            })
            .chain(self.view.unit.stage().then_some("final_projection"))
            .chain(plan.result_boundaries.iter().map(|b| b.kind.value()))
            .collect();
        let joined = !plan.joins.is_empty();
        let order: Option<Vec<usize>> = (clauses.iter())
            .map(|clause| CLAUSES.iter().position(|c| c == clause))
            .collect();
        let count = |name: &str| usize::from(clauses.contains(&name));
        let shaped = order.is_some_and(|order| order.is_sorted_by(|a, b| a < b))
            && count("final_projection") == 1
            && count("group_aggregate") + count("window_evaluation") < 2
            && count("result_filter") <= count("group_aggregate")
            && (count("qualify") == 0 || self.view.wrapped());
        let direct = inputs::direct(plan).is_some();
        if !(self.view.outer == self.view.joins.len() + 1
            && self.view.joins.len() + self.view.tests.len() == plan.joins.len()
            && (shaped || direct)
            && plan.filters.len()
                == predicates + count("row_filter") + count("result_filter") + count("qualify")
            && plan.aggregations.len() == count("group_aggregate")
            && !plan.windows.is_empty() == clauses.contains(&"window_evaluation")
            && plan.orders.len() == count("relation_ordering")
            && plan.result_limits.len() == count("limit")
            && plan.relationship_matches.is_empty()
            && plan.single_matches.is_empty()
            && plan.distincts.len() == count("distinct")
            && (plan.distincts.is_empty() || self.view.distinct_rows())
            && (self.view.set()).map_or(plan.set_bodies.is_empty(), |body| {
                self.view.inputs.len() == 1 + body.operands.len()
            })
            && plan.values_bodies.iter().all(|body| {
                self.view
                    .inputs
                    .iter()
                    .any(|input| input.id() == &body.definition)
                    && inputs::literal_rows(plan, body, &mut Subjects::new()).is_some()
            })
            && plan.collects.is_empty()
            && plan.unnests.is_empty()
            && plan.expression_block_uses.len()
                == self.view.uses.len()
                    + (self.view.joins.iter())
                        .filter(|join| self.view.latest(join).is_some())
                        .count()
            && plan.captures.is_empty())
        {
            let definition = &self.definition();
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
                        None if prefix > 0 || !self.view.unit.relations.is_empty() => {
                            clauses.from.clone()
                        }
                        None => self.statement.clone(),
                    }
                }
                None => self.statement.clone(),
            };
            (self.found.borrow_mut().entry(rule_key(5.0))).or_insert_with(|| refused_shape(site));
        }
        // Name, at the first read of a whole query that is not admitted, what it reads.
        let sites = (plan.expressions.iter())
            .filter(|_| !joined)
            .filter_map(|e| {
                let key = nested_use(e).filter(|key| !self.view.uses.contains_key(*key))?;
                let read = (plan.expression_block_uses.iter()).find(|u| u.r#ref == *key)?;
                Some((&*read.producer, expression_span(ast, e)))
            })
            .collect();
        self.first(6.0, "PIE-B1003", "source_count_not_admitted", sites);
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
                        && self.read.contains(&window.r#ref)
                        && !found.monotone()
                        && found.argument.as_ref().is_some_and(|(_, field)| {
                            _type_name(&self.view.ports[*field]).as_deref() == Some("Float")
                        }) =>
                {
                    frames.push(site)
                }
                Some(found)
                    if found.function == "avg"
                        && !found.monotone()
                        && found.argument.as_ref().is_some_and(|(_, field)| {
                            let tag = _type_name(&self.view.ports[*field]);
                            !matches!(tag.as_deref(), Some("Decimal" | "Duration"))
                        }) =>
                {
                    refused.push(site)
                }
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
            .chain(
                (self.view.tests.iter())
                    .filter(|(join, _)| !self.view.test_admitted(join))
                    .map(|(join, _)| (&*join.r#ref, self.statement.clone())),
            )
            .collect();
        self.first(5.1, "PIE-B1003", "join_condition_not_admitted", sites);
    }

    /// py: line 1072: the clause that holds the JOIN's `on`, else the statement.
    fn join_site(&self, join: &ProjectSQLJoin, position: usize) -> Span {
        let mut clauses = relation_clauses(self.ast, &self.definition())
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

    /// The type of a source field if a statement can read it, and the digits of a `Decimal`.
    fn readable(&self, port: &Arc<ProjectSQLPort>) -> (Option<String>, Option<(i64, i64)>) {
        let digits = _decimal(self.ast, self.whole, &Port::Source(port.clone()));
        (_type_name(port).filter(|tag| held(tag, digits)), digits)
    }

    /// py: line 1090
    fn fields(&self) {
        let (ast, plan) = (self.ast, self.whole);
        for source in &self.ordered {
            for port in _ports(plan, source) {
                if self.read.contains(&port.r#ref) && self.readable(&port).0.is_none() {
                    let definition = port
                        .field
                        .evidence
                        .field_def
                        .map(|d| ast.get(d).span.clone());
                    let detail = match port.field.evidence.resolved_type.kind {
                        ProjectResolvedTypeKind::Enum => "enum_storage_not_admitted",
                        _ => "field_type_not_admitted",
                    };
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
            if !matches!(
                parameter.tag.as_str(),
                "Int" | "Text" | "Bool" | "Float" | "UUID" | "Date" | "Timestamp"
            ) {
                let at = Some(ast.get(parameter.declaration).span.clone());
                let detail = "parameter_not_admitted";
                self.fail(8.0, "PIE-B1003", detail, BlockerSubject::Other, at, vec![]);
            }
        }
    }

    /// py: line 1113
    fn values(&self) {
        let view = &self.view;
        let (mut sites, mut fine, mut zones) = (Vec::new(), Vec::new(), Vec::new());
        // SQL NULL is a typed comparison option, never a standalone SQLite value.
        let mut options = HashSet::new();
        for node in &self.plan.expressions {
            match node {
                E::ProjectSQLBetween(e) => options.extend([id_of(&e.lower), id_of(&e.upper)]),
                E::ProjectSQLMembership(e) => options.extend(e.options.iter().map(id_of)),
                E::ProjectSQLConditional(c) => {
                    options.extend([
                        id_of(&c.condition),
                        id_of(&c.when_true),
                        id_of(&c.when_false),
                    ]);
                }
                _ => {
                    let arguments = arguments_of(node);
                    if callee_name(node).is_some_and(|name| scalar_arity(name, arguments.len())) {
                        options.extend(arguments.iter().map(id_of));
                    }
                }
            }
        }
        // An operand of a set operation can have a column of `None` alone.
        let none = |export: &Arc<Ref>| {
            (self.plan.exports.iter()).any(|own| own.r#ref == *export && untyped_none(own))
        };
        let columns = self.plan.projections.iter().filter(|p| none(&p.export));
        options.extend(columns.map(|p| id_of(&p.expression)));
        // Rule 5a checks an asof JOIN, and rule 5 a `qualify` around the windows of its SELECT.
        let asof: HashSet<_> = (view.joins.iter())
            .filter(|join| view.asof(join))
            .map(|join| &join.r#ref)
            .collect();
        let expressions = self.plan.expressions.iter();
        for node in expressions.filter(|node| !view.taken.contains(node.r#ref())) {
            let elsewhere = match node.site() {
                ProjectSQLSite::ProjectSQLMatchSite(site) => asof.contains(&site.block),
                ProjectSQLSite::ProjectSQLQualifySite(_) => !self.plan.windows.is_empty(),
                _ => false,
            };
            let admitted = if elsewhere {
                literal_value(self.ast, node)
                    .is_none_or(|value| literal_text(&value, false).is_some())
            } else {
                (view.admitted(node) && self.single(node) && self.fits(node))
                    || (options.contains(&id_of(node.r#ref()))
                        && matches!(literal_of(self.ast, node), Some(LiteralValue::None)))
            };
            let site = || (&**node.r#ref(), expression_span(self.ast, node));
            if view.proofs.fine.contains(node.r#ref()) {
                fine.push(site());
            } else if zoned(node) && view.in_utc(node).is_none() {
                zones.push(site());
            } else if !admitted {
                sites.push(site());
            }
        }
        self.first(9.0, "PIE-B1003", "expression_not_admitted", sites);
        self.first(9.1, "PIE-B1002", "decimal_scale_limit_exceeded", fine);
        self.first(9.2, "PIE-B1003", "time_zone_not_admitted", zones);
    }

    /// Whether signed 64 bits hold the units of `node`, if it is a number literal that no
    /// comparison reads, at the decimal places that its reader has.
    fn fits(&self, node: &ProjectSQLExpression) -> bool {
        let scaling = self.view.proofs.scaled.get(node.r#ref());
        let Some(value) = literal_value(self.ast, node) else {
            return true;
        };
        let scale = match (scaling, &value, literal_held(&value)) {
            (
                Some(Scaling {
                    lift: Some((_, to)),
                    rounding,
                    ..
                }),
                ..,
            ) => {
                return match to {
                    To::Pair(scale) if rounding.is_none() => {
                        pair_constant(&value, false, *scale, false).is_some()
                    }
                    _ => true,
                };
            }
            (Some(scaling), ..) => scaling.scale,
            (None, LiteralValue::Decimal(_), Held::Units(scale)) => scale.into(),
            (None, LiteralValue::Decimal(_), Held::Pair(scale)) => {
                return pair_constant(&value, false, scale, false).is_some();
            }
            _ => return true,
        };
        scaling.is_some_and(|scaling| scaling.rounding.is_some())
            || matches!(
                literal_units(&value, scale, Rounding::Down),
                Some(LiteralValue::Int(_))
            )
    }

    /// Whether `node` is no `scalar` read, or one of at most one row, since SQLite takes the first
    /// of several rows without an error.
    fn single(&self, node: &ProjectSQLExpression) -> bool {
        let E::ProjectSQLRelationScalar(e) = node else {
            return true;
        };
        let alias = self.view.uses.get(&e.r#use);
        (alias.and_then(|alias| self.view.inputs.get(*alias)))
            .is_some_and(|input| most_rows(input, self.views) <= 1)
    }
}

/// The most rows that `input` has, with the SELECTs before its reader in `views`.
fn most_rows(input: &Input, views: &[_View]) -> i128 {
    match input {
        Input::Table(_) => TABLE_ROWS,
        Input::Values(body) => body.rows.len() as i128,
        Input::Relation(r) => (views.get(r.unit)).map_or(TABLE_ROWS, |v| v.proofs.facts.most),
        Input::Set(_) => ranges::MAX_INT, // the view knows its operands
    }
}

/// A value of a comparison, and where it is a number literal or a constant, that literal, whether a
/// sign negates it and the units that stand for it.
type Compared<'n> = (
    &'n ProjectSQLExpression,
    Option<((&'n ProjectSQLExpression, bool), Rounding)>,
);

/// The analysis behind [`Proofs`].
struct Ranges<'r, 'a> {
    view: &'r _View<'a>,
    /// The SELECTs before it.
    below: &'r [_View<'a>],
    entries: Vec<Option<Arc<SQLiteSource>>>,
    /// What the statement reads. The SQL has no other sum, which then relies on no key.
    read: &'r HashSet<Arc<Ref>>,
    /// How many rows its inputs give at most in any database.
    most: i128,
    bounds: RefCell<HashMap<Arc<Ref>, Bounds>>,
    digits: RefCell<HashMap<Arc<Ref>, Option<DecimalType>>>,
    unproved: RefCell<HashSet<Arc<Ref>>>,
    scaled: RefCell<HashMap<Arc<Ref>, Scaling>>,
    fine: RefCell<HashSet<Arc<Ref>>>,
    held: RefCell<HashMap<Arc<Ref>, Held>>,
    recipes: RefCell<HashMap<Arc<Ref>, Option<Recipe>>>,
}

impl<'r, 'a> Ranges<'r, 'a> {
    const ANY: Bounds = (ranges::MIN_INT, ranges::MAX_INT);
    /// Those of a `Duration`.
    const LONGEST: Bounds = (-MAX_DURATION, MAX_DURATION);

    fn proofs(
        view: &'r _View<'a>,
        below: &'r [_View<'a>],
        contract: &SQLiteContract,
        read: &'r HashSet<Arc<Ref>>,
    ) -> Proofs {
        // Rule 5 refuses such a JOIN, and the view then has only the fields of the inputs before
        // it.
        if view.inputs.is_empty() && !view.joins.is_empty() {
            return Proofs::default();
        }
        // An unmatched row of an outer JOIN adds one to the rows of each side.
        let most = (view.inputs[..view.outer].iter()).fold(1i128, |most, input| {
            most.saturating_mul(most_rows(input, below) + i128::from(view.outer > 1))
                .min(ranges::MAX_INT)
        });
        // INTERSECT and EXCEPT return rows of the first operand, UNION at most those of all.
        let most = view.set().map_or(most, |body| {
            let taken = match body.kind {
                SetOperationKind::Union => body.operands.len(),
                _ => 1,
            };
            (view.inputs.iter().skip(1).take(taken))
                .map(|input| most_rows(input, below))
                .fold(0i128, i128::saturating_add)
                .min(ranges::MAX_INT)
        });
        let ranges = Self {
            view,
            below,
            entries: _entries(contract, view),
            read,
            most,
            bounds: RefCell::new(HashMap::new()),
            digits: RefCell::new(HashMap::new()),
            unproved: RefCell::new(HashSet::new()),
            scaled: RefCell::new(HashMap::new()),
            fine: RefCell::new(HashSet::new()),
            held: RefCell::new(HashMap::new()),
            recipes: RefCell::new(HashMap::new()),
        };
        let expressions = view.plan.expressions.iter().rev();
        for node in expressions.filter(|node| !view.taken.contains(node.r#ref())) {
            ranges.interval(node); // an operand after its node
            // An `order by` key, which nothing else asks for them, can have too many places too.
            if signed_literal(view, node).is_none() {
                ranges.digits(node);
            }
        }
        let bins = (view.plan.expressions.iter())
            .filter_map(|node| Some((node.r#ref().clone(), ranges.bin(node)?)))
            .collect();
        let mut sum_bounds = BTreeSet::new();
        ranges.sums(&mut sum_bounds);
        for found in &view.plan.aggregates {
            ranges.aggregate_recipe(found);
        }
        for window in &view.plan.windows {
            let found = view.window(window).ok().flatten();
            let recipe = found.and_then(|found| ranges.window_recipe(&found));
            (ranges.recipes.borrow_mut()).insert(window.r#ref.clone(), recipe);
        }
        let facts = ranges.facts();
        let recipes = ranges.recipes.into_inner().into_iter();
        Proofs {
            facts,
            recipes: (recipes.filter_map(|(node, recipe)| Some((node, recipe?)))).collect(),
            unproved: ranges.unproved.into_inner(),
            scaled: ranges.scaled.into_inner(),
            fine: ranges.fine.into_inner(),
            bins,
            sum_bounds,
        }
    }

    /// The digits of an exact number, an `Int` ones as it stands beside a `Decimal`; None where a
    /// rule refuses the value.
    fn digits(&self, node: &ProjectSQLExpression) -> Option<DecimalType> {
        let known = self.digits.borrow().get(node.r#ref()).copied();
        known.unwrap_or_else(|| {
            let digits = self.typed(node);
            if digits.is_some_and(|digits| digits.scale > DIGITS) {
                self.fine.borrow_mut().insert(node.r#ref().clone());
            }
            (self.digits.borrow_mut()).insert(node.r#ref().clone(), digits);
            digits
        })
    }

    fn typed(&self, node: &ProjectSQLExpression) -> Option<DecimalType> {
        let view = self.view;
        if let Some(value) = literal_of(view.ast, node) {
            // A declared `Int` constant counts as any `Int`.
            return node.value_type().digits.0.or_else(|| written(value));
        }
        match _tag(node).as_deref() {
            Some("Decimal") => {}
            // A sign preserves the digits of an Int literal beside a Decimal.
            Some("Int") => return node.value_type().digits.0.or(Some(decimal_types::INT)),
            _ => return None,
        }
        if let Some(field) = view.direct(node).or_else(|| view.nested_field(node)) {
            return view.digits(field);
        }
        if callee_name(node) == Some("total_seconds") {
            return SECONDS.0;
        }
        let children = view.children(node);
        let branches = |values: &[&ProjectSQLExpression]| {
            let digits: Vec<_> = (values.iter().map(|v| self.digits(v))).collect::<Option<_>>()?;
            Some(Ok(decimal_types::branches(&digits)))
        };
        let computed = match node {
            E::ProjectSQLResultReference(e) => {
                return match view.end(&e.port)? {
                    End::Key(key) => view.digits(view.field(&key.input)?),
                    End::Aggregate(found) => self.aggregate_digits(&found),
                    End::Field(_) => None,
                };
            }
            E::ProjectSQLCast(e) => {
                let declared = declared_decimal(view.ast, view.ast.get(e.expression).target);
                let declared = declared.map(|(precision, scale)| DecimalType { precision, scale });
                Some(decimal_types::converted(
                    self.digits(children.first()?)?,
                    declared,
                ))
            }
            E::ProjectSQLConditional(_) => branches(children.get(1..)?),
            _ if matches!(callee_name(node), Some("coalesce" | "nullif")) => branches(&children),
            _ if view.round(node).is_some()
                || matches!(node, E::ProjectSQLBinary(_)) && view.arithmetic(node).is_none() =>
            {
                return self.quotient_digits(node);
            }
            _ => match children.as_slice() {
                [left, right] => decimal_types::arithmetic(
                    &view.arithmetic(node)?,
                    self.digits(left)?,
                    self.digits(right)?,
                ),
                [operand] => return self.digits(operand),
                _ => return None,
            },
        };
        match computed? {
            Ok(computed) => Some(computed.digits),
            Err(_) => {
                self.fine.borrow_mut().insert(node.r#ref().clone());
                None
            }
        }
    }

    fn aggregate_digits(&self, found: &ProjectSQLAggregate) -> Option<DecimalType> {
        let value = self.digits(self.view.expression(found.arguments.first()?))?;
        let quantile = |places| Some(decimal_types::quantile(value, places).ok()?.digits);
        match _function(self.view.ast, found)?.as_str() {
            "sum" => Some(decimal_types::sum(value).digits),
            "avg" => Some(unrounded(Core::Average(value)).ok()?.digits),
            "median" => quantile(1),
            "quantile" => {
                let fraction = self.view.expression(found.arguments.get(1)?);
                match literal_of(self.view.ast, fraction)? {
                    LiteralValue::Int(_) => quantile(0),
                    fraction => quantile(fraction_places(fraction)?),
                }
            }
            "min" | "max" | "first" | "last" => Some(value),
            _ => None,
        }
    }

    /// The bounds of the units of `node` at `scale` decimal places, as `reader` holds them. Past
    /// `most`, if any, its SQL fails the statement.
    fn at(&self, node: &ProjectSQLExpression, scale: i64, most: Option<i64>) -> Bounds {
        if matches!(literal_of(self.view.ast, node), Some(LiteralValue::None)) {
            return Self::ANY; // a NULL has no units
        }
        let own = i64::from(self.held(node).scale());
        let power = (scale - own).clamp(0, DIGITS);
        let factor = i128::from(decimals::power(power as u32));
        let bounds = ranges::combine("*", &[self.interval(node), (factor, factor)]);
        let most = most.map(i128::from);
        let limit = most.filter(|most| bounds.0 < -most || *most < bounds.1);
        if power > 0 || limit.is_some() {
            let scaling = Scaling {
                scale,
                power,
                rounding: None,
                limit: limit.and_then(|most| i64::try_from(most).ok()),
                lift: None,
            };
            (self.scaled.borrow_mut()).insert(node.r#ref().clone(), scaling);
        }
        limit.map_or(bounds, |most| (bounds.0.max(-most), bounds.1.min(most)))
    }

    /// Notes the common decimal places of the values that `node` compares, if one is a `Decimal`:
    /// those of the values, and a literal with more rounds to the units that compare alike.
    fn compare(&self, node: &ProjectSQLExpression) {
        use Rounding::{Between, Down, Up};
        let view = self.view;
        let mut children = view.children(node);
        let mut column = None;
        // A `Decimal` beside a `Float` compares as the nearest binary64.
        let tags: Vec<_> = children.iter().map(|child| _tag(child)).collect();
        let float = |tag: &Option<String>| tag.as_deref() == Some("Float");
        if tags.iter().any(float) {
            let compares = matches!(
                node,
                E::ProjectSQLComparison(_) | E::ProjectSQLBetween(_) | E::ProjectSQLMembership(_)
            ) || callee_name(node) == Some("same_value");
            for (child, tag) in children.iter().zip(&tags).filter(|_| compares) {
                if tag.as_deref() == Some("Decimal") {
                    self.lift(child, To::Real, true);
                }
            }
            return;
        }
        let roundings = match node {
            E::ProjectSQLComparison(e) => match view.ast.get(e.expression).operator.as_str() {
                "<" => vec![Some(Down), Some(Up)],
                "<=" => vec![Some(Up), Some(Down)],
                ">" => vec![Some(Up), Some(Down)],
                ">=" => vec![Some(Down), Some(Up)],
                "==" | "!=" => vec![Some(Between); 2],
                _ => return,
            },
            // The two bounds round a literal value in two ways.
            E::ProjectSQLBetween(_) => vec![None, Some(Up), Some(Down)],
            E::ProjectSQLMembership(_) => vec![Some(Between); children.len()],
            _ if callee_name(node) == Some("same_value") => vec![Some(Between); 2],
            E::ProjectSQLRelationMembership(_) => {
                let Some(field) = view.nested_field(node) else {
                    return;
                };
                let known = _type_name(&view.ports[field]).as_deref() == Some("Int")
                    || view.digits(field).is_some();
                column = known.then(|| (view.held(field), self.field_bounds(field)));
                vec![Some(Between)]
            }
            _ => return,
        };
        let mut values: Vec<Compared<'_>> = (children.drain(..).zip(roundings))
            .filter(|(child, _)| !matches!(literal_of(view.ast, child), Some(LiteralValue::None)))
            .map(|(child, rounding)| {
                let literal = rounding.and_then(|r| Some((signed_literal(view, child)?, r)));
                (child, literal)
            })
            .collect();
        let decimal = |child: &ProjectSQLExpression| _tag(child).as_deref() == Some("Decimal");
        if !(values.iter()).all(|(child, _)| exact(child))
            || !(values.iter().any(|(child, _)| decimal(child))
                || column.is_some_and(|(held, _)| held != Held::Units(0)))
        {
            return;
        }
        if values.iter().any(|(child, _)| self.digits(child).is_none()) {
            return;
        }
        // What the values other than literals stand as decides how all of them compare.
        let held = |all: bool| {
            let values = (values.iter()).filter(move |(_, literal)| all || literal.is_none());
            (values.map(|(child, _)| self.held(child))).chain(column.map(|(held, _)| held))
        };
        if let Held::Pair(scale) = common(held(false)) {
            if i64::from(scale) > DIGITS {
                self.fine.borrow_mut().insert(node.r#ref().clone());
                return;
            }
            for (child, literal) in &values {
                if literal.is_some() {
                    self.reads_as(child);
                }
                self.lift(child, To::Pair(scale), true);
            }
            if let Some((held, _)) = column.filter(|(held, _)| *held != Held::Pair(scale)) {
                let scaling = Scaling {
                    scale: scale.into(),
                    power: 0,
                    rounding: None,
                    limit: None,
                    lift: Some((held, To::Pair(scale))),
                };
                (self.scaled.borrow_mut()).insert(node.r#ref().clone(), scaling);
            }
            return;
        }
        let places = |all: bool| held(all).map(|held| i64::from(held.scale())).max();
        // Literals alone need no exact units.
        let Some(scale) = places(false).or_else(|| places(true).map(|most| most.min(DIGITS)))
        else {
            return;
        };
        self.literals(
            matches!(node, E::ProjectSQLComparison(_)),
            &mut values,
            scale,
        );
        if scale > DIGITS {
            self.fine.borrow_mut().insert(node.r#ref().clone());
            return;
        }
        // SQLite compares an INTEGER with any REAL exactly, but not two REALs, which both sides
        // are where their units leave 64 bits, and -2^63 is also the REAL of units below it. A
        // total compares by its halves, which only an INTEGER has.
        let total = |child: &ProjectSQLExpression| {
            matches!(child, E::ProjectSQLResultReference(e)
                if matches!(view.end(&e.port), Some(End::Aggregate(found))
                    if matches!(_function(view.ast, &found).as_deref(), Some("sum" | "filtered_sum"))))
        };
        let ends = |bounds: Bounds| (!ranges::inside(&bounds), bounds.0 <= ranges::MIN_INT);
        let sides: Vec<_> = (values.iter())
            .map(|(child, literal)| match literal {
                Some(((literal, _), _)) => {
                    let units = literal_value(view.ast, literal)
                        .and_then(|value| literal_units(&value, scale, Down));
                    (!matches!(units, Some(LiteralValue::Int(_))), false)
                }
                None => ends(self.at(child, scale, None)),
            })
            .collect();
        let column = column.map(|(own, bounds)| {
            let power = scale - i64::from(own.scale());
            if power > 0 {
                let scaling = Scaling {
                    scale,
                    power,
                    rounding: None,
                    limit: None,
                    lift: None,
                };
                (self.scaled.borrow_mut()).insert(node.r#ref().clone(), scaling);
            }
            let factor = i128::from(decimals::power(power as u32));
            ends(ranges::combine("*", &[bounds, (factor, factor)]))
        });
        let meet = |(beyond, least): (bool, bool), other: (bool, bool)| {
            beyond && (other.0 || other.1) || least && other.0
        };
        let Some((first, others)) = sides.split_first() else {
            return; // `None in r`, which the rules refuse
        };
        let unsafe_pair = (others.iter().copied().chain(column)).any(|o| meet(*first, o))
            || values.iter().any(|(child, _)| total(child));
        for ((child, literal), (beyond, _)) in values.drain(..).zip(sides) {
            let Some(((literal, negated), rounding)) = literal else {
                if (beyond || column.is_some()) && unsafe_pair {
                    self.at(child, scale, Some(i64::MAX));
                }
                continue;
            };
            let scaling = Scaling {
                scale,
                power: 0,
                rounding: Some(if negated {
                    rounding.negated()
                } else {
                    rounding
                }),
                limit: None,
                lift: None,
            };
            // The units that compare alike have no more places than the values, and may be any.
            self.reads_as(child);
            (self.scaled.borrow_mut()).insert(literal.r#ref().clone(), scaling);
        }
    }

    /// Takes back what is noted of `node`, a literal in a comparison that writes another number for
    /// it, and of the signs and the constant around it.
    fn reads_as(&self, node: &ProjectSQLExpression) {
        self.interval(node);
        let inside = |node: &&_| self.view.children(node).first().copied();
        for node in std::iter::successors(Some(node), inside) {
            self.fine.borrow_mut().remove(node.r#ref());
            self.unproved.borrow_mut().remove(node.r#ref());
            self.scaled.borrow_mut().remove(node.r#ref());
            // A pair of a literal under a sign is one of its own places.
            (self.recipes.borrow_mut()).insert(node.r#ref().clone(), None);
        }
    }

    /// Decides the literals of `values` that compare with the first one, a literal too, where
    /// units at `scale` decimal places do not hold both: those of two literals could be one
    /// number. `ordered` compares two values by their order, else each with the first for equality.
    fn literals(&self, ordered: bool, values: &mut [Compared<'_>], scale: i64) {
        let value = |literal: &Option<((&ProjectSQLExpression, bool), Rounding)>| {
            literal_value(self.view.ast, literal.as_ref()?.0.0)
        };
        let whole = |value: &LiteralValue| {
            let units = literal_units(value, scale, Rounding::Between);
            matches!(units, Some(LiteralValue::Int(_)))
        };
        let Some(((_, first), others)) = values.split_first_mut() else {
            return;
        };
        let Some(tested) = value(first) else {
            return;
        };
        for (_, other) in others {
            let Some(option) = value(other) else {
                continue;
            };
            if whole(&tested) && (!ordered || whole(&option)) {
                continue;
            }
            let order = decimals::magnitudes(&tested, &option);
            let zero = |literal: &mut Option<(_, Rounding)>, zero: bool| {
                if let Some((_, rounding)) = literal {
                    *rounding = if zero {
                        Rounding::Zero
                    } else {
                        Rounding::Between
                    };
                }
            };
            if ordered {
                zero(first, order == Some(Ordering::Less));
                zero(other, order == Some(Ordering::Greater));
            } else {
                zero(other, order != Some(Ordering::Equal));
            }
        }
    }

    /// The bounds of an `Int` value or of the units of a `Decimal`, each field read on its own,
    /// or of any `Int` for another value and one that a rule refuses. An operation that can leave
    /// them is `unproved`: it fails the statement there, so its result stays inside.
    fn interval(&self, node: &ProjectSQLExpression) -> Bounds {
        let known = self.bounds.borrow().get(node.r#ref()).copied();
        known.unwrap_or_else(|| {
            let bounds = match (self.computed(node), _tag(node).as_deref()) {
                ((low, high), Some("Duration")) => {
                    (low.max(Self::LONGEST.0), high.min(Self::LONGEST.1))
                }
                (bounds, _) => bounds,
            };
            (self.bounds.borrow_mut()).insert(node.r#ref().clone(), bounds);
            bounds
        })
    }

    /// The buckets of `node`, a `date_bin` whose width and origin the program writes.
    fn bin(&self, node: &ProjectSQLExpression) -> Option<Bin> {
        if callee_name(node) != Some("date_bin") {
            return None;
        }
        let view = self.view;
        let arguments = arguments_of(node);
        let (low, high) = self.interval(view.expression(arguments.first()?));
        let origin = match arguments.get(2) {
            None => _temporal("Timestamp", DEFAULT_ORIGIN)?,
            Some(origin) => match view.fixed(origin)?.0 {
                LiteralValue::Str(text) => _temporal("Timestamp", text)?,
                value => value.clone(),
            },
        };
        let LiteralValue::DateTime(origin) = origin else {
            return None;
        };
        let text = civil_literal(&LiteralValue::DateTime(origin))?;
        let text = PyValue::Str(text.trim_matches('\'').into());
        let PyValue::Datetime(origin) = parameter_value("Timestamp", &text).ok()? else {
            return None;
        };
        let origin = origin.naive_micros() - 719_162 * 86_400_000_000;
        (low == high && low > 0)
            .then(|| Bin::new(i64::try_from(low).ok()?, i64::try_from(origin).ok()?))
            .flatten()
    }

    /// Whether the exact result of an operation with the range `bounds` is one of its type.
    fn holds(&self, duration: bool, bounds: &Bounds) -> bool {
        match duration {
            true => Self::LONGEST.0 <= bounds.0 && bounds.1 <= Self::LONGEST.1,
            false => ranges::inside(bounds),
        }
    }

    fn computed(&self, node: &ProjectSQLExpression) -> Bounds {
        let view = self.view;
        let field = match node {
            E::ProjectSQLRelationMembership(_) => None,
            _ => view.direct(node).or_else(|| view.nested_field(node)),
        };
        if let Some(field) = field {
            return self.field_bounds(field);
        }
        if let Some(value) = literal_value(view.ast, node) {
            let units = match &value {
                LiteralValue::Decimal(_) => match literal_held(&value) {
                    Held::Units(scale) => literal_units(&value, scale.into(), Rounding::Down),
                    Held::Pair(_) => return Self::ANY,
                },
                _ => Some(value),
            };
            return match units {
                Some(LiteralValue::Decimal(_)) => (i128::MAX, i128::MAX), // `fits` refuses it
                units => {
                    (units.as_ref().and_then(int_literal)).map_or(Self::ANY, |value| (value, value))
                }
            };
        }
        self.compare(node);
        if let Some(recipe) = self.recipe(node) {
            for child in view.children(node) {
                self.interval(child);
            }
            if _tag(node).as_deref() == Some("Duration") {
                // No quotient is longer than its dividend.
                let (low, high) = (view.children(node).first())
                    .map_or(Self::LONGEST, |dividend| self.interval(dividend));
                let most = high.max(-low);
                return (-most, most);
            }
            return match (recipe, self.digits(node)) {
                (Recipe::Sign(_), _) => (-1, 1),
                (recipe, Some(digits)) if !recipe.held().pair() => self.typed_bounds(digits),
                _ => Self::ANY,
            };
        }
        if callee_name(node) == Some("total_seconds")
            && let [duration] = view.children(node).as_slice()
        {
            return self.interval(duration);
        }
        let duration = _tag(node).as_deref() == Some("Duration");
        if !exact(node) && !duration {
            return Self::ANY;
        }
        if let E::ProjectSQLResultReference(e) = node {
            return match view.end(&e.port) {
                Some(End::Aggregate(found)) => self.aggregate(&found),
                Some(End::Key(key)) => {
                    (view.field(&key.input)).map_or(Self::ANY, |field| self.field_bounds(field))
                }
                _ => Self::ANY,
            };
        }
        if let Some((_, size)) =
            (DURATION_UNITS.iter()).find(|(unit, _)| duration && callee_name(node) == Some(*unit))
            && let [count] = view.children(node).as_slice()
        {
            let bounds = ranges::combine("*", &[self.interval(count), (*size, *size)]);
            if !self.holds(true, &bounds) {
                self.unproved.borrow_mut().insert(node.r#ref().clone());
            }
            return bounds;
        }
        let Some(operator) = view.arithmetic(node) else {
            return match view.scalar(node) {
                Some(("sign", _)) => (-1, 1),
                // SQLite limits text to at most 2^31 - 1 bytes.
                Some(("len", _)) => (0, i128::from(i32::MAX)),
                Some((name, _)) => match calendar_range(name) {
                    Some((low, high)) => (low.into(), high.into()),
                    None => self.branch_bounds(node),
                },
                None => Self::ANY,
            };
        };
        let children = view.children(node);
        // The operands of a sum or a difference stand at its decimal places.
        let places = (self.digits(node)).filter(|_| {
            children.len() == 2 && operator != "*" && _tag(node).as_deref() == Some("Decimal")
        });
        let operands: Vec<_> = (children.iter())
            .map(|child| match places {
                Some(_) => self.at(child, self.held(node).scale().into(), None),
                None => self.interval(child),
            })
            .collect();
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
        // `fits` has the negation of a literal, and a comparison takes any.
        let literal = matches!(node, E::ProjectSQLUnary(_))
            && (children.iter()).all(|child| literal_of(view.ast, child).is_some());
        if (!self.holds(duration, &result) || !operands.iter().all(ranges::inside)) && !literal {
            self.unproved.borrow_mut().insert(node.r#ref().clone());
        }
        let inside = |n: i128| n.clamp(ranges::MIN_INT, ranges::MAX_INT);
        (inside(result.0), inside(result.1))
    }

    /// The units of a value of these digits that is one INTEGER.
    fn typed_bounds(&self, digits: DecimalType) -> Bounds {
        let most = decimals::most(digits.precision).min(ranges::MAX_INT);
        (-most, most)
    }

    /// The bounds of the value of one branch of `node`, whose decimal places each branch takes.
    fn branch_bounds(&self, node: &ProjectSQLExpression) -> Bounds {
        let view = self.view;
        let branches = view.branches(node).unwrap_or_default();
        let held = self.held(node);
        if let Held::Pair(scale) = held {
            let compared = matches!(view.scalar(node), Some(("nullif", _)));
            let other = view.children(node).into_iter().skip(1).filter(|_| compared);
            for value in branches.into_iter().chain(other) {
                self.lift(value, To::Pair(scale), false);
            }
            return Self::ANY;
        }
        let scale = i64::from(held.scale());
        let digits = (self.digits(node)).filter(|_| _tag(node).as_deref() == Some("Decimal"));
        // `Decimal(value, precision, scale)` fails for a value that it does not hold. Signed 64
        // bits hold each value that stands at these places already.
        let most = |value: &ProjectSQLExpression, digits: DecimalType| {
            let declared = match node {
                E::ProjectSQLCast(_) => i64::try_from(decimals::most(digits.precision)).ok(),
                _ => None,
            };
            let own = i64::from(self.held(value).scale());
            declared.or((own != scale).then_some(i64::MAX))
        };
        if let (Some(_), Some(("nullif", _)), [_, other]) =
            (digits, view.scalar(node), view.children(node).as_slice())
        {
            self.at(other, scale, None); // unequal past 64 bits
        }
        (branches.into_iter())
            .map(|value| match digits {
                Some(digits) => self.at(value, scale, most(value, digits)),
                None => self.interval(value),
            })
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
            .unwrap_or(Self::ANY)
    }

    /// The bounds of an aggregate of a group.
    fn aggregate(&self, found: &ProjectSQLAggregate) -> Bounds {
        if let Some(recipe) = self.aggregate_recipe(found) {
            let argument = (found.arguments.first()).map(|a| self.view.expression(a));
            if let Some(value) = argument.filter(|a| _tag(a).as_deref() == Some("Duration")) {
                return self.interval(value); // no average is outside the range of its values
            }
            let digits = self
                .aggregate_digits(found)
                .filter(|_| !recipe.held().pair());
            return digits.map_or(Self::ANY, |digits| self.typed_bounds(digits));
        }
        let argument =
            (found.arguments.first()).map_or(Self::ANY, |a| self.interval(self.view.expression(a)));
        match _function(self.view.ast, found).as_deref() {
            Some("count" | "count_distinct" | "filtered_count") => (0, self.most),
            Some("sum" | "filtered_sum") => self.total(argument),
            Some("min" | "max" | "first" | "last") => argument,
            Some("grouping_id") => {
                let keys = grouping::flag_places(self.view.ast, self.view.whole, found);
                (keys.and_then(|keys| grouping::most(keys.len())))
                    .map_or(Self::ANY, |most| (0, most.into()))
            }
            _ => Self::ANY,
        }
    }

    /// The bounds of a sum of values inside `bounds`.
    fn total(&self, (low, high): Bounds) -> Bounds {
        let sum = |n: i128| (n.saturating_mul(self.most)).clamp(ranges::MIN_INT, ranges::MAX_INT);
        (sum(low.min(0)), sum(high.max(0)))
    }

    /// The range of the `Int` or `Decimal` field numbered `position` that passes rule 33.
    fn field_bounds(&self, position: usize) -> Bounds {
        self.declared(position).unwrap_or(Self::ANY)
    }

    fn declared(&self, position: usize) -> Option<Bounds> {
        let (alias, field) = self.view.places[position];
        match self.view.inputs.get(alias as usize) {
            Some(Input::Values(body)) => {
                let digits = self.view.digits(position);
                return body
                    .rows
                    .iter()
                    .filter_map(|row| inputs::units(row.get(field as usize)?, digits))
                    .map(|n| (i128::from(n), i128::from(n)))
                    .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
            }
            Some(Input::Relation(relation)) => {
                let facts = &self.below.get(relation.unit)?.proofs.facts;
                return facts.bounds.get(field as usize).copied();
            }
            Some(Input::Set(_)) => {
                let held = self.view.held(position);
                let none = |field: &usize| untyped_none(&self.view.ports[*field]);
                let bounds: Option<Vec<_>> = (self.view.set_fields.get(position)?.iter().copied())
                    .filter(|field| !field.as_ref().is_some_and(none))
                    .map(|field| {
                        let own = self.view.held(field?);
                        let (low, high) = self.declared(field?)?;
                        if own == held {
                            return Some((low, high));
                        }
                        // The operand multiplies its units.
                        let units = !own.pair() && !held.pair();
                        let more = held.scale().checked_sub(own.scale()).filter(|_| units)?;
                        let more = i128::from(decimals::power(more));
                        Some((low.checked_mul(more)?, high.checked_mul(more)?))
                    })
                    .collect();
                return (bounds?.into_iter()).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
            }
            _ => {}
        }
        let entry = self.entries.get(usize::try_from(alias).ok()?)?.as_ref()?;
        let found = entry.fields.iter().rev().find(|f| f.ordinal == field)?;
        let tag = _type_name(&self.view.ports[position]);
        let digits = self.view.digits(position);
        let shape = digits.map(|digits| (digits.precision, digits.scale));
        if !matches!(tag.as_deref(), Some("Int" | "Decimal"))
            || !_fits(tag.as_deref(), &found.representation, shape)
        {
            return None;
        }
        let domain = member(&found.representation, "domain");
        if let Some(digits) = digits {
            return declared_units(domain, digits);
        }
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
}

impl Checker<'_> {
    /// py: line 1201
    fn aggregates(&self) {
        let (view, mut sites) = (&self.view, Vec::new());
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
            // Rule 9 checks the rows on its own. Never admit an
            // aggregate as an argument to another aggregate.
            let admitted = aggregate.order_by.is_empty()
                != matches!(function.as_str(), "string_agg" | "first" | "last")
                && arguments.iter().all(|arg| {
                    view.admitted(arg) && !matches!(arg, E::ProjectSQLResultReference(_))
                })
                && match (function.as_str(), arguments.as_slice()) {
                    ("grouping" | "grouping_id", []) => {
                        grouping::flag_places(self.ast, view.whole, aggregate).is_some()
                    }
                    ("first" | "last", [value]) => {
                        view.direct(value).is_some()
                            && _tag(value).is_some_and(|tag| KEYS.contains(&tag.as_str()))
                            && self.total_order(aggregate)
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
                    ("count" | "count_distinct", [arg]) => {
                        _tag(arg).is_some_and(|tag| ordered(&tag))
                    }
                    ("filtered_sum", [value, test]) => {
                        view.operand(value) && _tag(test).as_deref() == Some("Bool")
                    }
                    ("sum", [value]) => {
                        view.operand(value) || _tag(value).as_deref() == Some("Float")
                    }
                    ("median" | "quantile", [value, ..])
                        if _tag(value).as_deref() == Some("Decimal") =>
                    {
                        view.operand(value) && view.proofs.recipes.contains_key(&aggregate.r#ref)
                    }
                    ("median", [value]) | ("quantile", [value, _]) => {
                        (_tag(value).as_deref() == Some("Float")
                            || _tag(value).as_deref() == Some("Int")
                                && view.direct(value).is_some())
                            && arguments.get(1).is_none_or(|q| {
                                parameter(q, "Float")
                                    || literal_of(self.ast, q)
                                        .and_then(LiteralValue::binary64)
                                        .is_some_and(|f| (0.0..=1.0).contains(&f))
                            })
                    }
                    ("count_distinct", [_, _, ..]) => {
                        view.selected.contains(&id_of(aggregate))
                            && self.plan.exports.len() == 1
                            && self.plan.aggregates.len() == 1
                            && self.plan.group_keys.is_empty()
                            && self.plan.orders.is_empty()
                            && view.filter("satisfying").is_none()
                            && arguments.iter().all(|value| {
                                view.direct(value).is_some()
                                    && _tag(value).is_some_and(|tag| ordered(&tag))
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

    /// Whether a declared key of the FROM table makes the order of `aggregate` total.
    fn total_order(&self, aggregate: &Arc<ProjectSQLAggregate>) -> bool {
        let [Input::Table(source)] = &self.view.inputs[..self.view.outer] else {
            return false;
        };
        // A stage returns each aggregate of its groups in a column.
        if !(self.view.unit.stage() || self.view.selected.contains(&id_of(aggregate)))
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
            if !_tag(arg).is_some_and(|tag| ordered(&tag)) {
                return false;
            }
            fields.insert(field);
        }
        // In each grouping set, whose keys are what its groups hold.
        let keys: Vec<_> = (self.plan.group_keys.iter())
            .map(|k| self.view.field(&k.input))
            .collect();
        let every = [(0..keys.len()).collect::<Vec<_>>()];
        let sets = match grouping::sets_of(self.plan) {
            [] => &every[..],
            sets => sets,
        };
        sets.iter().all(|set| {
            let held = set.iter().filter_map(|key| *keys.get(*key)?);
            self.ordered_by(source, &fields.iter().copied().chain(held).collect())
        })
    }

    /// Whether `fields` hold a declared key of `source`.
    fn ordered_by(&self, source: &ProjectSQLSourceBinding, fields: &BTreeSet<usize>) -> bool {
        let relational = &source.source.active_properties.relational;
        relational.keys.iter().any(|key| {
            !key.determinants.is_empty()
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
        })
    }

    /// Whether `node` reads only keys and aggregates of its group, literals and header parameters.
    fn composed(&self, node: &ProjectSQLExpression) -> bool {
        let children = self.view.children(node);
        match node {
            E::ProjectSQLResultReference(e) => self.view.end(&e.port).is_some(),
            E::ProjectSQLParameterRead(_) => true,
            _ if children.is_empty() => literal_of(self.ast, node).is_some(),
            _ if nested_use(node).is_some() => false,
            _ => children.into_iter().all(|child| self.composed(child)),
        }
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
                None if view.output(&export.r#ref).is_some() => {}
                None => sites.push((&*export.r#ref, self.statement.clone())),
                Some(projection) if !self.composed(view.expression(&projection.expression)) => {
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
                // An earlier SELECT computes the key that a `let` names.
                view.field(&key.input)
                    .is_none_or(|f| _type_name(&view.ports[f]).as_deref() == Some("Bytes"))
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
                && view.computed_key(item).is_none()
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
        let plan = self.whole;
        let computed = self.views.iter().any(|view| {
            (view.plan.projections.iter())
                .any(|p| view.direct(view.expression(&p.expression)).is_none())
        });
        let reads = (plan.expressions.iter())
            .filter(|e| matches!(e, E::ProjectSQLParameterRead(_)))
            .count();
        let statement: Vec<_> = (self.contract.premises.iter())
            .filter(|p| matches!(p.scope, PremiseScope::Statement))
            .collect();
        let operators = !plan.values_bodies.is_empty()
            || !plan.set_bodies.is_empty()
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
        let reads = reads + window.count() + frames.sum::<usize>() + limited.count();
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
        let (nodes, depth) = _View::planned(self.views).unwrap_or((0, 0));
        let wide = self.views.iter().map(|view| self.width(view));
        let (tuple_width, columns) = wide.fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        // The rows beside an asof JOIN (`latest_rows::asof_rows`).
        let rows: usize = (self.views.iter())
            .filter_map(|view| {
                let at = view.joins.iter().position(|join| view.asof(join))?;
                Some(1 + usize::from(at + 1 < view.joins.len()))
            })
            .sum();
        if columns > limits.columns
            || (plan.joins.len() + rows) as i64 >= _INPUTS
            || nodes > limits.nodes
            || depth + tuple_width > DEPTH
            || (plan.set_bodies.iter()).any(|body| body.operands.len() > COMPOUND)
        {
            self.fail_at(20.0, "PIE-B1007", "generated_structure_limit_exceeded");
        }
    }

    /// The widest tuple that a SELECT counts and the most columns that it names at once.
    fn width(&self, view: &_View<'_>) -> (i64, i64) {
        let plan = view.plan;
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
        let ranks = (plan.exports.iter())
            .filter(|export| {
                matches!(view.output(&export.r#ref), Some((_, Output::End(Some(End::Aggregate(a)))))
                if matches!(_function(self.ast, &a).as_deref(), Some("first" | "last")))
            })
            .count();
        // The derived table of an asof JOIN adds the earlier keys and time to the joined fields.
        let tests = |alias: usize| {
            (alias
                .checked_sub(1)
                .and_then(|n| view.latest(view.joins.get(n)?)))
            .map_or(0, |row| row.sides.len())
        };
        let read = (view.inputs.iter().enumerate())
            .map(|(alias, input)| input.ports(plan).len() + tests(alias));
        let ranked = if ranks > 0 {
            view.ports.len() + ranks
        } else {
            0
        };
        let columns = read.chain([plan.exports.len(), ranked]).max().unwrap_or(0) as i64;
        (tuple_width, columns.max(tuple_width))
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
        let (ast, plan) = (self.ast, self.whole);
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
            let (tag, digits) = self.readable(port);
            // Any storage describes a field of a type outside this tier that nothing reads.
            if (tag.is_some() || self.read.contains(&port.r#ref))
                && !_fits(tag.as_deref(), &field.representation, digits)
            {
                place(33.0, "PIE-B1002", "contract_storage_mismatch");
            }
            let sites: Vec<ProjectSQLSite> = (self.views.iter())
                .flat_map(|view| view.refs.values())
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
}

impl Ranges<'_, '_> {
    /// Each non-null unique key bounds the rows of a single source by
    /// the product of its column domains. Never use a file reader's row
    /// limit: the SQL may also run outside that reader. JOINs can multiply rows.
    fn source_row_bounds(&self) -> Vec<(BTreeSet<KeyPlace>, i128)> {
        let source = match &self.view.inputs[..self.view.outer] {
            [Input::Table(source)] => source,
            [Input::Relation(relation)] => {
                let below = self.below.get(relation.unit);
                return below.map_or_else(Vec::new, |view| view.proofs.facts.rows.clone());
            }
            [Input::Values(body)] => return vec![(BTreeSet::new(), body.rows.len() as i128)],
            _ => return vec![],
        };
        let Some(at) = self.view.position(source) else {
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
                            let (low, high) = self.field_bounds(index);
                            high - low + 1
                        }
                        "Bool" => 2,
                        _ => return None,
                    };
                    rows.checked_mul(size)
                })?;
                Some((BTreeSet::from([(at, position)]), rows))
            })
            .collect()
    }

    /// What the readers of this SELECT rely on, once its own rules hold.
    fn facts(&self) -> Facts {
        let (view, plan) = (self.view, self.view.plan);
        let bounds = (plan.exports.iter())
            .map(|export| {
                if !matches!(
                    _type_name(export).as_deref(),
                    Some("Int" | "Decimal" | "Duration")
                ) {
                    return None;
                }
                if let Some(columns) = inputs::direct(plan) {
                    let field = view.index.get(&export.r#ref)?;
                    ensure(*field < columns.len()).ok()?;
                    return Some(self.field_bounds(*field));
                }
                let window = match view.output(&export.r#ref)?.1 {
                    Output::End(end) => {
                        return match end? {
                            End::Key(key) => Some(self.field_bounds(view.field(&key.input)?)),
                            End::Aggregate(found) => Some(self.aggregate(&found)),
                            End::Field(port) => Some(self.field_bounds(*view.index.get(&port)?)),
                        };
                    }
                    Output::Expression(node) => return Some(self.interval(node)),
                    Output::Window(window) => view.window(&window).ok()??,
                };
                let argument =
                    (window.argument.as_ref()).map(|(_, field)| self.field_bounds(*field));
                let digits = (window.argument.as_ref()).and_then(|(_, field)| view.digits(*field));
                let default = window.default.as_ref().map(|(default, _)| {
                    let LagDefault::Literal(literal) = default else {
                        return (None, None);
                    };
                    let value = &view.ast.get(*literal).value;
                    let units = match digits.zip(window.argument.as_ref()) {
                        Some((_, (_, field))) => {
                            let scale = view.held(*field).scale().into();
                            literal_units(value, scale, Rounding::Down)
                        }
                        None => Some(value.clone()),
                    };
                    (Some(value), units.as_ref().and_then(int_literal))
                });
                match (window.function.as_str(), default) {
                    ("row_number" | "rank" | "dense_rank" | "ntile", _) => Some((1, self.most)),
                    ("count", _) => Some((0, self.most)),
                    ("sum", _) => argument.map(|bounds| self.total(bounds)),
                    ("avg", _) if _type_name(export).as_deref() == Some("Duration") => argument,
                    ("min" | "max" | "first_value" | "last_value" | "nth_value", _)
                    | ("lag" | "lead", None | Some((Some(LiteralValue::None), _))) => argument,
                    ("lag" | "lead", Some((_, Some(n)))) => {
                        argument.map(|(low, high)| (low.min(n), high.max(n)))
                    }
                    _ => None,
                }
            })
            .map(|found| found.unwrap_or(Self::ANY))
            .collect();
        let digits = (plan.exports.iter())
            .map(|e| Some((self.export_digits(e)?, self.export_held(e))))
            .collect();
        let averages = (plan.exports.iter())
            .map(|export| match view.output(&export.r#ref)?.1 {
                Output::End(end) => self.averaged(&end?),
                _ => None,
            })
            .collect();
        let (mut rows, mut most) = (self.source_row_bounds(), self.most);
        if view.aggregated && plan.group_keys.is_empty() {
            (rows, most) = (vec![(BTreeSet::new(), 1)], 1);
        }
        let sets = grouping::sets_of(plan);
        for (_, rows) in &mut rows {
            *rows = grouping::most_groups(sets, *rows);
        }
        most = grouping::most_groups(sets, most).min(ranges::MAX_INT);
        // A LIMIT that a header parameter gives bounds nothing.
        for limit in (plan.result_limits.iter()).filter_map(|limit| limit.value) {
            rows.push((BTreeSet::new(), i128::from(limit)));
            most = most.min(i128::from(limit));
        }
        Facts {
            bounds,
            digits,
            averages,
            rows,
            most,
        }
    }

    /// The digits of a `Decimal` export.
    fn export_digits(&self, export: &Arc<ProjectSQLPort>) -> Option<DecimalType> {
        let view = self.view;
        if _type_name(export).as_deref() != Some("Decimal") {
            return None;
        }
        if inputs::direct(view.plan).is_some() {
            return view.digits(*view.index.get(&export.r#ref)?);
        }
        let window = match view.output(&export.r#ref)?.1 {
            Output::End(end) => {
                return match end? {
                    End::Key(key) => view.digits(view.field(&key.input)?),
                    End::Aggregate(found) => self.aggregate_digits(&found),
                    End::Field(port) => view.digits(*view.index.get(&port)?),
                };
            }
            Output::Expression(node) => return self.digits(node),
            Output::Window(window) => view.window(&window).ok()??,
        };
        let value = view.digits(window.argument.as_ref()?.1)?;
        match (window.function.as_str(), &window.default) {
            ("sum", _) => Some(decimal_types::sum(value).digits),
            ("avg", _) => Some(unrounded(Core::Average(value)).ok()?.digits),
            // A Decimal takes no header parameter as its default.
            (_, Some((LagDefault::Parameter(_), _))) => None,
            (_, Some((LagDefault::Literal(literal), _))) => {
                let default = written(&view.ast.get(*literal).value)?;
                Some(decimal_types::branches(&[value, default]).digits)
            }
            _ => Some(value),
        }
    }

    /// Only the rows that pass WHERE and the aggregate filter contribute.
    /// This never narrows a row expression before it is evaluated.
    fn sign_filter(&self, filter: &ProjectSQLExpression, field: usize) -> bool {
        let view = self.view;
        match filter {
            E::ProjectSQLBinary(e) if view.ast.get(e.expression).operator == "and" => view
                .children(filter)
                .iter()
                .any(|arg| self.sign_filter(arg, field)),
            E::ProjectSQLComparison(e) => {
                let operator = &view.ast.get(e.expression).operator;
                let left = view.expression(&e.left);
                let right = view.expression(&e.right);
                let zero = |value| literal_of(view.ast, value).and_then(int_literal) == Some(0);
                matches!(operator.as_str(), "<" | "<=" | "==" | ">" | ">=")
                    && ((view.direct(left) == Some(field) && zero(right))
                        || (view.direct(right) == Some(field) && zero(left)))
            }
            _ => false,
        }
    }

    /// A one-sided sum grows in magnitude. For mixed signs, prove every
    /// partial sum fits, or that the argument is itself a grouping key. A sum
    /// that has no such proof is `unproved`. So is a `Decimal` sum whose total can leave 64
    /// bits, on one side too: SQLite's own error for it names an integer.
    fn sums(&self, sum_bounds: &mut BTreeSet<KeyPlace>) {
        let (view, plan) = (self.view, self.view.plan);
        // A sign or partition proof relies on no key, nor does a limit. Otherwise the sum relies
        // on the first sufficient key in source order.
        let rows = std::cell::OnceCell::new();
        let fits = |bounds, n| ranges::inside(&ranges::combine("*", &[bounds, (n, n)]));
        // SQLite does not know the range of a `Duration`, so no sign proves one.
        let longer = |bounds| {
            let most = (self.most, self.most);
            !self.holds(true, &ranges::combine("*", &[bounds, most]))
        };
        let mut bounded = |bounds: Bounds| {
            let proofs: Vec<_> = (rows.get_or_init(|| self.source_row_bounds()).iter())
                .filter(|(_, n)| fits(bounds, *n))
                .map(|(keys, _)| keys)
                .collect();
            let Some(first) = proofs.first() else {
                return fits(bounds, self.most);
            };
            if !proofs.iter().any(|keys| keys.is_empty()) {
                sum_bounds.extend(first.iter());
            }
            true
        };
        // Whether the rows of each group have one value of `field`: a set can total its key.
        let held = |field: usize| {
            (plan.group_keys.iter().enumerate()).any(|(place, key)| {
                view.field(&key.input) == Some(field)
                    && (grouping::sets_of(plan).iter()).all(|set| set.contains(&place))
            })
        };
        let positive =
            |field: usize| (view.filter("where")).is_some_and(|test| self.sign_filter(test, field));
        for aggregate in (plan.aggregates.iter()).filter(|a| self.read.contains(&a.r#ref)) {
            if !matches!(
                (
                    _function(view.ast, aggregate).as_deref(),
                    aggregate.arguments.len()
                ),
                (Some("sum"), 1) | (Some("filtered_sum"), 2)
            ) {
                continue;
            }
            let argument = view.expression(&aggregate.arguments[0]);
            let duration = _tag(argument).as_deref() == Some("Duration");
            if !exact(argument) && !duration {
                continue;
            }
            let bounds = self.interval(argument);
            if duration {
                if longer(bounds) {
                    self.unproved.borrow_mut().insert(aggregate.r#ref.clone());
                }
                continue;
            }
            if _tag(argument).as_deref() == Some("Decimal") {
                if !self.held(argument).pair() && !fits(bounds, self.most) {
                    self.unproved.borrow_mut().insert(aggregate.r#ref.clone());
                }
                continue;
            }
            if bounds.0 < 0
                && 0 < bounds.1
                && !view.direct(argument).is_some_and(|field| {
                    held(field)
                        || positive(field)
                        || (aggregate.arguments.get(1))
                            .is_some_and(|test| self.sign_filter(view.expression(test), field))
                })
                && !bounded(bounds)
            {
                self.unproved.borrow_mut().insert(aggregate.r#ref.clone());
            }
        }
        for window in (plan.windows.iter()).filter(|w| self.read.contains(&w.r#ref)) {
            let Ok(Some(found)) = view.window(window) else {
                continue;
            };
            let Some((_, field)) = found.argument.as_ref().filter(|_| found.function == "sum")
            else {
                continue;
            };
            let tag = _type_name(&view.ports[*field]);
            let bounds = self.field_bounds(*field);
            if tag.as_deref() == Some("Decimal") {
                let pair = view.held(*field).pair();
                if !pair && !found.bounded_sum(bounds) && !fits(bounds, self.most) {
                    self.unproved.borrow_mut().insert(window.r#ref.clone());
                }
                continue;
            }
            if tag.as_deref() == Some("Duration") && longer(bounds) {
                self.unproved.borrow_mut().insert(window.r#ref.clone());
            }
            if tag.as_deref() != Some("Int") {
                continue;
            }
            // A frame that also loses rows can hold values of both signs in turn.
            let one_signed = found.monotone()
                && (0 <= bounds.0
                    || bounds.1 <= 0
                    || (found.partitions.iter()).any(|(_, key)| *key == WindowKey::Field(*field))
                    || positive(*field));
            if !found.bounded_sum(bounds) && !one_signed && !bounded(bounds) {
                self.unproved.borrow_mut().insert(window.r#ref.clone());
            }
        }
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
    use pietto_plan::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as Occurrence;
    use pietto_plan::py::SelectItemOrSatisfyingClause as Aggregated;
    let occurrence = |o: &Occurrence| match o {
        Occurrence::LetBinding(id) => id.raw(),
        Occurrence::WhereClause(id) => id.raw(),
        Occurrence::SelectItem(id) => id.raw(),
        Occurrence::OrderItem(id) => id.raw(),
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

/// What a SELECT returns as one of its outputs.
enum Output<'a> {
    End(Option<End>),
    Window(Arc<ProjectSQLWindow>),
    Expression(&'a ProjectSQLExpression),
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

/// The column that `value` reads as its file holds it, for a use that no order and no units
/// matter to: one `Decimal` has one stored value.
fn stored(value: SQLiteExpression) -> SQLiteExpression {
    match value {
        SQLiteExpression::SQLiteColumn(column) => {
            SQLiteExpression::SQLiteColumn(stored_column(&column))
        }
        value => value,
    }
}

fn stored_column(column: &SQLiteColumn) -> Arc<SQLiteColumn> {
    Arc::new(SQLiteColumn {
        units: None,
        epoch: false,
        ..column.clone()
    })
}

/// The average `value` with its totals behind it, for the `round` of a later SELECT.
fn handed(value: SQLiteExpression) -> SQLiteExpression {
    match value {
        SQLiteExpression::SQLiteDecimal(mean) => {
            SQLiteExpression::SQLiteDecimal(Arc::new(SQLiteDecimal {
                recipe: Recipe::Handed(Box::new(mean.recipe.clone())),
                ..(*mean).clone()
            }))
        }
        SQLiteExpression::SQLiteColumn(column) => {
            SQLiteExpression::SQLiteColumn(Arc::new(SQLiteColumn {
                average: None,
                ..(*column).clone()
            }))
        }
        value => value,
    }
}

/// Reads two columns of one storage and scale that are tested for equality as their files hold
/// them, so that an index serves.
fn as_stored(sides: &mut [SQLiteExpression]) {
    if let [
        SQLiteExpression::SQLiteColumn(left),
        SQLiteExpression::SQLiteColumn(right),
    ] = sides
        && (left.units, left.epoch) == (right.units, right.epoch)
    {
        (*left, *right) = (stored_column(left), stored_column(right));
    }
}

/// `operands` in the SQL of `recipe`, one node of the plan or, where not `counted`, none.
fn recipe(recipe: Recipe, operands: Vec<SQLiteExpression>, counted: bool) -> SQLiteExpression {
    SQLiteExpression::SQLiteDecimal(Arc::new(SQLiteDecimal {
        subject: operands.first().map_or(0, SQLiteExpression::subject),
        recipe,
        operands,
        counted,
    }))
}

/// A number literal as the text of a pair.
fn constant(text: String, subject: Subject) -> SQLiteExpression {
    SQLiteExpression::SQLiteDecimal(Arc::new(SQLiteDecimal {
        recipe: Recipe::Constant(text),
        operands: Vec::new(),
        counted: true,
        subject,
    }))
}

/// The nested builders of `_expected_ast`: parameters are numbered by first read in
/// rendering order, which is the order the AST is built in.
struct Builder<'v, 'a> {
    view: &'v _View<'a>,
    subjects: &'v mut Subjects,
    numbers: &'v mut IndexMap<i64, i64>,
    float_picks: BTreeSet<Subject>,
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

    /// An aggregate, or only the calls that the recipe around it reads as its `parts`.
    fn aggregate(
        &mut self,
        found: &ProjectSQLAggregate,
        subject: &Arc<Ref>,
        parts: bool,
    ) -> Got<SQLiteExpression> {
        let function = _function(self.view.ast, found).unwrap_or_else(|| "None".to_owned());
        if grouping::is_flag(&function) {
            let keys = grouping::flag_places(self.view.ast, self.view.whole, found);
            return Ok(SQLiteExpression::SQLiteFlag(Arc::new(SQLiteFlag {
                keys: keys.ok_or(Missing)?,
                subject: self.number(subject),
            })));
        }
        ensure(has(FUNCTIONS, &function))?;
        let mut arguments = found
            .arguments
            .iter()
            .map(|argument| self.value(Built::Expression(self.view.expression(argument))));
        let mut argument = arguments.next().transpose()?;
        let mut second_argument = arguments.next().transpose()?;
        let mut remaining_arguments = arguments.collect::<Got<Vec<_>>>()?;
        if matches!(function.as_str(), "count" | "count_distinct") {
            argument = argument.map(stored);
            second_argument = second_argument.map(stored);
            remaining_arguments = remaining_arguments.into_iter().map(stored).collect();
        }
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
            let nulls_first = self.view.ast.get(*item).null_order().is_first();
            order_by.push(self.key(value, Some((descending, nulls_first)), owner)?);
        }
        let collate = matches!(function.as_str(), "count_distinct" | "min" | "max")
            && self.text(argument.as_ref())?;
        let subject = self.number(subject);
        let first = found.arguments.first().map(|a| self.view.expression(a));
        self.extreme(&function, first.and_then(_tag).as_deref(), subject);
        let found_recipe = self.view.proofs.recipes.get(&found.r#ref);
        let or_zero = function == "sum" && !parts && sum_or_zero(self.view.whole, found);
        let aggregate = SQLiteExpression::SQLiteAggregate(Arc::new(SQLiteAggregate {
            function: match found_recipe.and_then(Recipe::parts) {
                Some(parts) => parts.to_owned(),
                None => accumulator(
                    function,
                    first.and_then(_tag).as_deref(),
                    self.view.proofs.unproved.contains(&found.r#ref),
                ),
            },
            argument,
            second_argument,
            remaining_arguments,
            order_by,
            collate,
            or_zero,
            subject,
        }));
        Ok(match found_recipe.filter(|_| !parts) {
            Some(found) => recipe(found.clone(), vec![aggregate], false),
            None => aggregate,
        })
    }

    fn value(&mut self, node: Built<'_>) -> Got<SQLiteExpression> {
        let Built::Expression(expression) = node else {
            return self.own(node);
        };
        if matches!(expression, E::ProjectSQLRelationMembership(_)) {
            return self.own(node); // whose scaling is that of its relation's column
        }
        let scaling = self.view.proofs.scaled.get(expression.r#ref()).copied();
        if let Some(Scaling {
            lift: Some((from, to)),
            rounding,
            ..
        }) = scaling
        {
            if let (To::Pair(scale), Some((literal, negated))) =
                (to, signed_literal(self.view, expression))
            {
                let value = literal_value(self.view.ast, literal).ok_or(Missing)?;
                return self.constant(&value, negated, scale, rounding.is_some(), expression);
            }
            let value = self.own(node)?;
            return Ok(recipe(Recipe::Lift(from, to), vec![value], false));
        }
        if let (None, Some(value @ LiteralValue::Decimal(_))) =
            (scaling, literal_value(self.view.ast, expression))
            && let Held::Pair(scale) = literal_held(&value)
        {
            return self.constant(&value, false, scale, false, expression);
        }
        let value = self.own(node)?;
        let (value, power, limit) = match (&value, scaling) {
            (SQLiteExpression::SQLiteLiteral(n), _)
                if scaling.is_some() || matches!(n.value, LiteralValue::Decimal(_)) =>
            {
                let own = i64::from(literal_held(&n.value).scale());
                let scale = scaling.map_or(own, |scaling| scaling.scale);
                let rounding = scaling.and_then(|scaling| scaling.rounding);
                let rounding = rounding.unwrap_or(Rounding::Down);
                let value = literal_units(&n.value, scale, rounding).ok_or(Missing)?;
                let subject = n.subject;
                let units =
                    SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral { value, subject }));
                (units, 0, scaling.and_then(|scaling| scaling.limit))
            }
            (_, Some(scaling)) => (value, scaling.power, scaling.limit),
            (_, None) => return Ok(value),
        };
        if power == 0 && limit.is_none() {
            return Ok(value);
        }
        Ok(SQLiteExpression::SQLiteScaled(Arc::new(SQLiteScaled {
            subject: value.subject(),
            operand: value,
            power: u32::try_from(power).map_err(|_| Missing)?,
            limit,
        })))
    }

    /// The set operation of the SELECT, with the columns of `exports`.
    fn set(&mut self, body: &Arc<ProjectSQLSetBody>, exports: &[usize]) -> Got<SQLiteSet> {
        let view = self.view;
        let subject = self.number(&body.r#ref);
        let all = body.quantifier == SetOperationQuantifier::All;
        let compares = body.kind != SetOperationKind::Union || !all;
        let mut operands: Vec<_> = (body.operands.iter())
            .map(|operand| SQLiteOperand {
                values: Vec::new(),
                subject: self.number(operand),
            })
            .collect();
        let mut columns = Vec::new();
        for (position, fields) in exports.iter().zip(view.set_columns()?) {
            let tag = view
                .plan
                .exports
                .get(*position)
                .and_then(|export| _type_name(export));
            columns.push(SQLiteSetColumn {
                position: *position,
                collate: compares && binary_collation(tag.as_deref()),
                zero: compares && tag.as_deref() == Some("Float"),
            });
            for ((field, stands), operand) in fields.into_iter().zip(&mut operands) {
                let column = view.column(field, operand.subject);
                let value = SQLiteExpression::SQLiteColumn(column);
                operand.values.push(match stands {
                    Some(SetValue::Null) => {
                        SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                            value: LiteralValue::None,
                            subject: operand.subject,
                        }))
                    }
                    Some(SetValue::Pair(lift)) => recipe(lift, vec![value], false),
                    Some(SetValue::Units(power)) => {
                        SQLiteExpression::SQLiteScaled(Arc::new(SQLiteScaled {
                            subject: value.subject(),
                            operand: value,
                            power,
                            limit: None,
                        }))
                    }
                    None => value,
                });
            }
        }
        if columns.is_empty() {
            // Only the rows are read.
            columns.push(SQLiteSetColumn {
                position: 0,
                collate: false,
                zero: false,
            });
            for operand in &mut operands {
                let one = SQLiteLiteral {
                    value: LiteralValue::Int(PyInt::from(1)),
                    subject: operand.subject,
                };
                (operand.values).push(SQLiteExpression::SQLiteLiteral(Arc::new(one)));
            }
        }
        Ok(SQLiteSet {
            operation: body.kind,
            all,
            columns,
            operands,
            subject,
        })
    }

    /// The literal `value` as a pair.
    fn constant(
        &mut self,
        value: &LiteralValue,
        negated: bool,
        scale: u32,
        compared: bool,
        node: &ProjectSQLExpression,
    ) -> Got<SQLiteExpression> {
        let text = pair_constant(value, negated, scale, compared).ok_or(Missing)?;
        Ok(constant(text, self.number(node.r#ref())))
    }

    /// `node`, an exact number as it stands at its own decimal places.
    fn own(&mut self, node: Built<'_>) -> Got<SQLiteExpression> {
        let view = self.view;
        let node = match node {
            Built::Aggregate(found) => return self.aggregate(&found, &found.r#ref, false),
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
            E::ProjectSQLResultReference(e) if view.direct(node).is_none() => {
                match view.end(&e.port) {
                    Some(End::Aggregate(found)) => return self.aggregate(&found, subject, false),
                    // In a grouping set this read is the key, even below
                    // a guard. The renderer identifies omitted keys by subject.
                    Some(End::Key(found)) if !grouping::sets_of(view.plan).is_empty() => {
                        return self.own(Built::Key(found));
                    }
                    Some(End::Key(found)) => {
                        let field = view.field(&found.input).ok_or(Missing)?;
                        let subject = self.number(subject);
                        return Ok(SQLiteExpression::SQLiteColumn(view.column(field, subject)));
                    }
                    _ => return Err(Missing),
                }
            }
            E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLResultReference(_)
            | E::ProjectSQLWindowReference(_)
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
                    predicate: Some(predicate),
                    subject,
                })));
            }
            E::ProjectSQLRelationExists(e) => {
                let alias = *view.uses.get(&e.r#use).ok_or(Missing)?;
                return Ok(SQLiteExpression::SQLiteExists(Arc::new(SQLiteExists {
                    input: alias as i64,
                    predicate: None,
                    subject: self.number(subject),
                })));
            }
            E::ProjectSQLRelationMembership(e) => {
                let field = view.nested_field(node).ok_or(Missing)?;
                let tag = _type_name(&view.ports[field]);
                let value = self.compared(view.expression(&e.value), tag.as_deref())?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteRelationMembership(Arc::new(
                    SQLiteRelationMembership {
                        value,
                        column: view.column(field, subject),
                        power: (view.proofs.scaled.get(node.r#ref()))
                            .map_or(0, |scaling| scaling.power as u32),
                        lift: (view.proofs.scaled.get(node.r#ref()))
                            .and_then(|scaling| scaling.lift),
                        negated: view.ast.get(e.expression).negated,
                        collate: binary_collation(tag.as_deref()),
                        real: tag.as_deref() == Some("Float"),
                        subject,
                    },
                )));
            }
            E::ProjectSQLRelationScalar(_) => {
                let field = view.nested_field(node).ok_or(Missing)?;
                let subject = self.number(subject);
                return Ok(SQLiteExpression::SQLiteRelationScalar(Arc::new(
                    SQLiteRelationScalar {
                        column: view.column(field, subject),
                        subject,
                    },
                )));
            }
            E::ProjectSQLLiteral(_) => {
                let value = literal_value(view.ast, node).ok_or(Missing)?;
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
        if let Some(found) = view.proofs.recipes.get(subject) {
            let mut operands = Vec::new();
            for (at, child) in children.into_iter().enumerate() {
                // The sum and the count of an average are parts of the same recipe.
                let average = (matches!(found, Recipe::Mean { .. }) && at == 0)
                    .then(|| view.end(child.port()?))
                    .flatten();
                operands.push(match average {
                    Some(End::Aggregate(found)) => self.aggregate(&found, child.r#ref(), true)?,
                    _ => self.value(Built::Expression(child))?,
                });
            }
            return Ok(SQLiteExpression::SQLiteDecimal(Arc::new(SQLiteDecimal {
                recipe: found.clone(),
                operands,
                counted: true,
                subject: self.number(subject),
            })));
        }
        if let Some((function, text)) = view.scalar(node) {
            if function == IN_UTC {
                let [time] = children.as_slice() else {
                    return Err(Missing);
                };
                let Some((LiteralValue::Str(text), _)) = view.fixed(time.r#ref()) else {
                    return self.value(Built::Expression(time));
                };
                let value = spelled("Timestamp", text).ok_or(Missing)?;
                let subject = self.number(time.r#ref());
                let literal = SQLiteLiteral { value, subject };
                return Ok(SQLiteExpression::SQLiteLiteral(Arc::new(literal)));
            }
            let same = function == "same_value";
            let tag = view.compared(&children).filter(|_| same);
            let mut arguments = (children.into_iter())
                .map(|arg| self.compared(arg, tag.as_deref()))
                .collect::<Got<Vec<_>>>()?;
            if let Some(bin) = view.proofs.bins.get(subject) {
                for number in [bin.width, bin.before] {
                    let subject = self.number(subject);
                    let value = LiteralValue::Int(PyInt::from(number));
                    let number = SQLiteLiteral { value, subject };
                    arguments.push(SQLiteExpression::SQLiteLiteral(Arc::new(number)));
                }
            }
            if same {
                as_stored(&mut arguments);
            }
            count_on(function, &mut arguments);
            return Ok(SQLiteExpression::SQLiteScalar(Arc::new(SQLiteScalar {
                function: function.to_owned(),
                arguments,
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
                let tag = view.compared(&children);
                let collate = binary_collation(tag.as_deref());
                let mut sides = [
                    self.compared(left, tag.as_deref())?,
                    self.compared(right, tag.as_deref())?,
                ];
                if matches!(operator.as_str(), "=" | "<>") {
                    as_stored(&mut sides);
                }
                let [left, right] = sides;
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
            E::ProjectSQLBetween(_) if view.two_tests(node) => {
                let [value, lower, upper] = children.as_slice() else {
                    return Err(Missing);
                };
                let mut test = |operator: &str, bound: &ProjectSQLExpression| {
                    let tag = view.compared(&[value, bound]);
                    Ok(SQLiteExpression::SQLiteComparison(Arc::new(
                        SQLiteComparison {
                            operator: operator.to_owned(),
                            left: self.compared(value, tag.as_deref())?,
                            right: self.compared(bound, tag.as_deref())?,
                            collate: false,
                            subject: self.number(subject),
                        },
                    )))
                };
                let (left, right) = (test(">=", lower)?, test("<=", upper)?);
                Ok(SQLiteExpression::SQLiteLogical(Arc::new(SQLiteLogical {
                    operator: "AND".to_owned(),
                    left,
                    right,
                    subject: self.number(subject),
                })))
            }
            E::ProjectSQLBetween(_) => {
                let [value, lower, upper] = children.as_slice() else {
                    return Err(Missing);
                };
                let tag = view.tested(&children);
                Ok(SQLiteExpression::SQLiteBetween(Arc::new(SQLiteBetween {
                    collate: binary_collation(tag.as_deref()),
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
                        collate: binary_collation(tag.as_deref()),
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
                            operand: stored(operand),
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

    /// `node`, where a `Text` literal beside a `Date`, `Timestamp` or `UUID` (`tag`) is the value it
    /// spells, which renders as the stored values are, a `Date` beside a `Timestamp` its
    /// first instant, and an `Int` beside a `Float` `Float(value)`: SQLite compares the two exactly,
    /// which no other target does.
    fn compared(
        &mut self,
        node: &ProjectSQLExpression,
        tag: Option<&str>,
    ) -> Got<SQLiteExpression> {
        let text = match literal_of(self.view.ast, node) {
            Some(LiteralValue::Str(text)) => Some(text),
            _ => None,
        };
        if let (Some("UUID"), Some(text)) = (tag, text) {
            let value = constants::uuid(text).ok_or(Missing)?;
            let subject = self.number(node.r#ref());
            return Ok(SQLiteExpression::SQLiteUuid(Arc::new(SQLiteUuid {
                value,
                subject,
            })));
        }
        if let (Some(tag @ ("Date" | "Timestamp")), Some(text)) = (tag, text) {
            let value = spelled(tag, text).ok_or(Missing)?;
            let subject = self.number(node.r#ref());
            return Ok(SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                value,
                subject,
            })));
        }
        let value = self.value(Built::Expression(node))?;
        let Some(function) = conversion(self.view.ast, node, tag) else {
            return Ok(value);
        };
        Ok(SQLiteExpression::SQLiteScalar(Arc::new(SQLiteScalar {
            function: function.to_owned(),
            arguments: vec![value],
            text: function == "timestamp_of",
            subject: self.number(node.r#ref()),
        })))
    }

    fn text(&self, column: Option<&SQLiteExpression>) -> Got<bool> {
        let column = match column {
            Some(SQLiteExpression::SQLiteColumn(column)) => column,
            Some(SQLiteExpression::SQLiteScalar(n)) => {
                return Ok(n.text && n.function != "same_value");
            }
            // A civil MIN or MAX keeps its argument's text, which it collates.
            Some(SQLiteExpression::SQLiteAggregate(agg)) => {
                return Ok(agg.function == "string_agg"
                    || (matches!(agg.function.as_str(), "min" | "max") && agg.collate));
            }
            _ => return Ok(false),
        };
        let position = *self
            .view
            .columns
            .get(&(column.input, column.field))
            .ok_or(Missing)?;
        Ok(binary_collation(
            _type_name(&self.view.ports[position]).as_deref(),
        ))
    }

    fn key(
        &mut self,
        column: SQLiteExpression,
        order: Option<(bool, bool)>,
        subject: Subject,
    ) -> Got<Arc<SQLiteKey>> {
        let collate = self.text(Some(&column))?;
        let field = match &column {
            SQLiteExpression::SQLiteColumn(column) => {
                self.view.columns.get(&(column.input, column.field))
            }
            _ => None,
        };
        let nullable = field.is_none_or(|field| {
            self.view.ports[*field].field.effective_nullability
                != ProjectRowFieldNullability::NonNull
        });
        Ok(Arc::new(SQLiteKey {
            value: if order.is_none() {
                stored(column)
            } else {
                column
            },
            collate,
            descending: order.map(|(descending, _)| descending),
            nulls_first: order.is_some_and(|(_, nulls_first)| nulls_first),
            nullable,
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
        let read = admitted.argument.as_ref();
        let tag = read.and_then(|(_, field)| _type_name(&view.ports[*field]));
        let held = read.and_then(|(_, field)| view.digits(*field).map(|_| view.held(*field)));
        // The placeholders are numbered in rendering order: the arguments, then the frame.
        let argument = (admitted.argument.as_ref())
            .map(|(r#use, field)| view.column(*field, self.number(r#use)))
            .map(|column| match admitted.function.as_str() {
                "count" => stored_column(&column),
                _ => column,
            });
        let count = (admitted.count).map(|(n, r)| (self.count(n, &r), self.number(&r)));
        let default = match admitted.default {
            None => None,
            Some((LagDefault::Literal(literal), r)) => {
                let value = &view.ast.get(literal).value;
                let subject = self.number(&r);
                let literal = |value| {
                    SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral { value, subject }))
                };
                Some(
                    match held.filter(|_| !matches!(value, LiteralValue::None)) {
                        None => literal(value.typed(tag.as_deref().unwrap_or(""))),
                        Some(Held::Units(scale)) => literal(
                            literal_units(value, scale.into(), Rounding::Down).ok_or(Missing)?,
                        ),
                        Some(Held::Pair(scale)) => {
                            let text = pair_constant(value, false, scale, false).ok_or(Missing)?;
                            constant(text, subject)
                        }
                    },
                )
            }
            Some((LagDefault::Parameter(parameter), r)) => Some(SQLiteExpression::SQLiteParameter(
                self.parameter(parameter, &r),
            )),
        };
        let mut partition_by = Vec::new();
        for (r#use, field) in &admitted.partitions {
            let subject = self.number(r#use);
            let column = self.window_key(field, subject)?;
            partition_by.push(self.key(column, None, subject)?);
        }
        let mut order_by = Vec::new();
        for (r#use, field, descending, nulls_first) in &admitted.orders {
            let subject = self.number(r#use);
            let column = self.window_key(field, subject)?;
            order_by.push(self.key(column, Some((*descending, *nulls_first)), subject)?);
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
        let collate =
            matches!(admitted.function.as_str(), "min" | "max") && binary_collation(tag.as_deref());
        let subject = self.number(&found.r#ref);
        self.extreme(&admitted.function, tag.as_deref(), subject);
        let found_recipe = view.proofs.recipes.get(&found.r#ref);
        let or_zero = admitted.function == "sum" && window_sum_or_zero(view.ast, view.whole, found);
        let window = SQLiteExpression::SQLiteWindow(Arc::new(SQLiteWindow {
            function: match found_recipe.and_then(Recipe::parts) {
                Some(parts) => parts.to_owned(),
                None => accumulator(
                    admitted.function,
                    tag.as_deref(),
                    view.proofs.unproved.contains(&found.r#ref),
                ),
            },
            argument,
            count,
            default,
            partition_by,
            order_by,
            frame,
            collate,
            or_zero,
            subject,
        }));
        Ok(match found_recipe {
            Some(found) => recipe(found.clone(), vec![window], false),
            None => window,
        })
    }

    /// Notes a `min`, a `max` or a quantile of `Float`s.
    fn extreme(&mut self, function: &str, tag: Option<&str>, subject: Subject) {
        if matches!(function, "min" | "max" | "median" | "quantile") && tag == Some("Float") {
            self.float_picks.insert(subject);
        }
    }
}

/// The statement the plan admits. A test copied to an earlier SELECT can be the first
/// read of a parameter. Number by that order, as in an unguarded statement.
pub fn _expected_ast(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    contract: &SQLiteContract,
    subjects: &mut Subjects,
    early: bool,
) -> Got<SQLiteSelect> {
    let units = units(ast, plan).ok_or(Missing)?;
    let views = _View::all(ast, plan, &units, contract);
    let build = |subjects: &mut Subjects, numbers| {
        statement_of(plan, &views, contract, subjects, numbers, early)
    };
    let statement = build(subjects, IndexMap::new())?;
    if early && plan.parameters.len() > 1 {
        let mut numbers = IndexMap::new();
        let mut moved = false;
        for read in _parameters(&statement) {
            let next = numbers.len() as i64 + 1;
            moved |= *numbers.entry(read.parameter).or_insert(next) != read.number;
        }
        if moved {
            return build(subjects, numbers);
        }
    }
    Ok(statement)
}

fn statement_of(
    plan: &ProjectSQLPlan,
    views: &[_View<'_>],
    contract: &SQLiteContract,
    subjects: &mut Subjects,
    mut numbers: IndexMap<i64, i64>,
    early: bool,
) -> Got<SQLiteSelect> {
    let (last, below) = views.split_last().ok_or(Missing)?;
    let mut relations = Vec::new();
    let mut stages = BTreeSet::new();
    // The place of each SELECT among those that the statement writes.
    let mut places = Vec::new();
    for view in below {
        places.push(relations.len());
        if view.written.is_none() {
            continue;
        }
        let definition = number(subjects, &view.unit.head.r#ref);
        let mut select = _select(view, contract, subjects, &mut numbers, &places, definition)?;
        for (position, result) in select.results.iter_mut().enumerate() {
            Arc::make_mut(result).label = positional(position);
        }
        // A last column of `1` or `COUNT(*)` has no name and no type (`_View::unnamed`).
        let written = view.written.iter().flatten();
        let facts = |at: usize| view.proofs.facts.digits.get(at).copied().flatten();
        let types = (written.filter_map(|at| view.plan.exports.get(*at)))
            .zip(view.written.iter().flatten())
            .map(|(export, at)| match _type_name(export).as_deref() {
                Some("Decimal") if matches!(facts(*at), Some((_, Held::Pair(_)))) => Ok("TEXT"),
                // A relation holds the units of any other `Decimal`.
                Some("Int" | "Bool" | "Decimal" | "Duration") => Ok("INTEGER"),
                Some("Float") => Ok("REAL"),
                Some("Text" | "Date" | "Timestamp" | "Instant") => Ok("TEXT"),
                Some("Bytes" | "UUID") => Ok("BLOB"),
                None if untyped_none(export) => Ok("INTEGER"),
                _ => Err(Missing),
            })
            .collect::<Got<_>>()?;
        if is_window_stage(&view.unit.head.entry.owner().identity.declared_name) {
            stages.insert(relations.len());
        }
        relations.push(SQLiteRelation {
            materialized: false,
            types,
            cast: BTreeSet::new(),
            select,
            definition,
        });
    }
    let scope = subjects
        .insert_full(SubjectObject::ProjectSQLPlanScope(plan.scope.clone()))
        .0;
    let mut statement = _select(last, contract, subjects, &mut numbers, &places, scope)?;
    let written = last.written.as_deref().unwrap_or_default();
    for (result, export) in statement.results.iter_mut().zip(written) {
        if let Some(Some((digits, held))) = last.proofs.facts.digits.get(*export) {
            let shown = u32::try_from(digits.scale).map_err(|_| Missing)?;
            Arc::make_mut(result).decimal = Some(Shown { held: *held, shown });
        }
    }
    statement.relations = relations;
    // The plan counts the original values. The guarded tree still goes through the SQL
    // rules, the generated limits and the independent rebuild in verify_artifact.
    ensure(size(&statement) == _View::planned(views)?)?;
    if early {
        branches::guard(&mut statement, plan, subjects)?;
    }
    test_groups(&mut statement, &stages);
    show_totals(&mut statement);
    // Inspect the original join kinds. Fencing can narrow an outer join.
    statement.page_by_key = page_by_key(&statement, last);
    fence(&mut statement);
    Ok(statement)
}

/// Never introduce a new trust requirement to shorten an order. The file
/// route already verifies these keys before it runs the statement.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn page_by_key(statement: &SQLiteSelect, view: &_View<'_>) -> bool {
    let int = |column: &SQLiteColumn| {
        view.columns
            .get(&(column.input, column.field))
            .and_then(|at| view.ports.get(*at))
            .and_then(|port| _type_name(port))
            .as_deref()
            == Some("Int")
    };
    let Some(keys) = statement.page_keys(int) else {
        return false;
    };
    let plan = view.whole;
    let Ok(relied) = super::project_premises::relied_keys(view.ast, plan, &[]) else {
        return false;
    };
    keys.iter().enumerate().all(|(alias, field)| {
        let Some(Input::Table(source)) = view.inputs.get(alias) else {
            return false;
        };
        plan.sources.iter().zip(&relied).any(|(own, keys)| {
            Arc::ptr_eq(&own.r#ref, &source.r#ref) && keys.iter().any(|key| key == &[*field])
        })
    })
}

/// One SELECT of the statement, whose clauses `subject` owns.
fn _select(
    view: &_View<'_>,
    contract: &SQLiteContract,
    subjects: &mut Subjects,
    numbers: &mut IndexMap<i64, i64>,
    places: &[usize],
    subject: Subject,
) -> Got<SQLiteSelect> {
    let plan = view.plan;
    let entries = _entries(contract, view);
    let exports = view.written.as_deref().ok_or(Missing)?;
    let mut values = BTreeMap::new();
    for (alias, input) in view.inputs[..view.rendered].iter().enumerate() {
        if let Input::Values(body) = input {
            values.insert(
                alias,
                inputs::literal_rows(plan, body, subjects).ok_or(Missing)?,
            );
        }
    }
    let mut builder = Builder {
        view,
        subjects,
        numbers,
        float_picks: BTreeSet::new(),
    };
    let distinct = match plan.distincts.as_slice() {
        [] => None,
        [d] if view.distinct_rows() => Some(builder.number(&d.r#ref)),
        _ => return Err(Missing),
    };
    let mut results = Vec::new();
    for (at, export) in (exports.iter()).filter_map(|i| Some((i, plan.exports.get(*i)?))) {
        let (subject, value) = if let Some(columns) = inputs::direct(plan) {
            let field = *view.index.get(&export.r#ref).ok_or(Missing)?;
            let key = columns.get(field).ok_or(Missing)?;
            (
                key,
                SQLiteExpression::SQLiteColumn(view.column(field, builder.number(key))),
            )
        } else {
            let (subject, output) = view.output(&export.r#ref).ok_or(Missing)?;
            let value = match output {
                Output::End(Some(End::Field(port))) => {
                    let field = *view.index.get(&port).ok_or(Missing)?;
                    SQLiteExpression::SQLiteColumn(view.column(field, builder.number(subject)))
                }
                Output::End(end) => builder.value(built(end))?,
                Output::Window(window) => builder.window(&window)?,
                Output::Expression(node) => builder.value(Built::Expression(node))?,
            };
            (subject, value)
        };
        let subject = builder.number(subject);
        if distinct.is_some() && _type_name(export).as_deref() == Some("Float") {
            builder.float_picks.insert(subject);
        }
        let value = match view.handed.contains(at) {
            true => handed(value),
            false => value,
        };
        results.push(Arc::new(SQLiteResult {
            collate: distinct.is_some() && binary_collation(_type_name(export).as_deref()),
            decimal: None,
            value,
            label: export.identity.name.clone(),
            subject,
            export: builder.number(&export.r#ref),
        }));
    }
    if view.unnamed() {
        // An aggregate returns one row, whatever its input.
        let value = if view.one_row() {
            SQLiteExpression::SQLiteAggregate(Arc::new(SQLiteAggregate {
                function: "count".to_owned(),
                argument: None,
                second_argument: None,
                remaining_arguments: Vec::new(),
                order_by: Vec::new(),
                collate: false,
                or_zero: false,
                subject,
            }))
        } else {
            SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                value: LiteralValue::Int(PyInt::from(1)),
                subject,
            }))
        };
        results.push(Arc::new(SQLiteResult {
            value,
            label: String::new(),
            collate: false,
            decimal: None,
            subject,
            export: subject,
        }));
    }
    let mut joins = Vec::new();
    for (alias, join) in (1..).zip(&view.joins) {
        let (mut on, mut latest) = (None, Vec::new());
        if view.asof(join) {
            for (earlier, joined) in view.latest(join).ok_or(Missing)?.sides {
                let mut column = |port: &Arc<Ref>| -> Got<Arc<SQLiteColumn>> {
                    let field = view.field(port).ok_or(Missing)?;
                    Ok(view.column(field, builder.number(port)))
                };
                let (earlier, joined) = (column(&earlier)?, column(&joined)?);
                latest.push(SQLiteMatch {
                    collate: builder.text(Some(&SQLiteExpression::SQLiteColumn(joined.clone())))?,
                    earlier,
                    joined,
                });
            }
        } else if let Some(node) = &join.on {
            on = Some(builder.value(Built::Expression(view.expression(node)))?);
        }
        let joined = view.inputs.get(alias).ok_or(Missing)?;
        let (table, columns) = joined.table(entries.get(alias).ok_or(Missing)?.as_ref())?;
        let (kind, _) = _join(join.kind).ok_or(Missing)?;
        let source = joined.id();
        joins.push(Arc::new(SQLiteJoin {
            kind: kind.to_owned(),
            table,
            columns,
            on,
            latest,
            subject: builder.number(&join.r#ref),
            source: builder.number(source),
        }));
    }
    let mut tests = Vec::new();
    for (join, alias) in &view.tests {
        let on = join.on.as_ref().ok_or(Missing)?;
        let subject = builder.number(&join.r#ref);
        let exists = SQLiteExpression::SQLiteExists(Arc::new(SQLiteExists {
            input: *alias as i64,
            predicate: Some(builder.value(Built::Expression(view.expression(on)))?),
            subject,
        }));
        let test = match join.kind {
            AuthoredJoinKind::Anti => SQLiteExpression::SQLiteNot(Arc::new(SQLiteNot {
                operand: exists,
                subject,
            })),
            _ => exists,
        };
        tests.push((test, on));
    }
    for filter in plan.filters.iter().filter(|f| view.role(f) == "where") {
        let predicate = Built::Expression(view.expression(&filter.predicate));
        tests.push((builder.value(predicate)?, &filter.predicate));
    }
    let mut r#where = None;
    for (right, predicate) in tests {
        r#where = Some(match r#where {
            None => right,
            Some(left) => SQLiteExpression::SQLiteLogical(Arc::new(SQLiteLogical {
                operator: "AND".to_owned(),
                left,
                right,
                subject: builder.number(predicate),
            })),
        });
    }
    // A result by its position reads the columns that the SELECT writes.
    let written = |export: usize| (exports.iter().position(|w| *w == export)).ok_or(Missing);
    let mut group_by = Vec::new();
    let mut float_keys = BTreeSet::new();
    for key in &plan.group_keys {
        let column = builder.value(Built::Key(key.clone()))?;
        if let SQLiteExpression::SQLiteColumn(read) = &column
            && let Some(field) = view.field(&key.input)
            && _type_name(&view.ports[field]).as_deref() == Some("Float")
        {
            float_keys.insert((read.input, read.field));
        }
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
            position: written(q.position)?,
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
        let nulls_first = view.ast.get(item.source.item).null_order().is_first();
        if let Some(index) = view.ordered_position(item) {
            let subject = builder.number(&item.r#ref);
            order_by.push(Arc::new(SQLiteKey {
                value: SQLiteExpression::SQLiteLiteral(Arc::new(SQLiteLiteral {
                    value: LiteralValue::Int(PyInt::from(written(index)? as i64 + 1)),
                    subject,
                })),
                collate: binary_collation(_type_name(&plan.exports[index]).as_deref()),
                descending: Some(descending),
                nulls_first,
                nullable: plan.exports[index].field.effective_nullability
                    != ProjectRowFieldNullability::NonNull,
                subject,
            }));
            continue;
        }
        if let Some(node) = view.computed_key(item) {
            let mut value = builder.value(Built::Expression(node))?;
            if ordinal(&value) {
                value = SQLiteExpression::SQLiteScaled(Arc::new(SQLiteScaled {
                    subject: value.subject(),
                    operand: value,
                    power: 0,
                    limit: None,
                }));
            }
            order_by.push(Arc::new(SQLiteKey {
                value,
                collate: binary_collation(_tag(node).as_deref()),
                descending: Some(descending),
                nulls_first,
                nullable: node.value_type().nullability != EffectiveNullability::NonNull,
                subject: builder.number(&item.r#ref),
            }));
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
        order_by.push(builder.key(column, Some((descending, nulls_first)), subject)?);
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
    let mut nested = Vec::new();
    for (alias, input) in (view.inputs[..view.rendered].iter().enumerate()).skip(view.outer) {
        let (table, columns) = input.table(entries.get(alias).ok_or(Missing)?.as_ref())?;
        let source = builder.number(input.id());
        nested.push(Arc::new(SQLiteNested {
            table,
            columns,
            source,
        }));
    }
    let set = view
        .set()
        .map(|body| builder.set(body, exports))
        .transpose()?;
    let first = view.inputs.first().ok_or(Missing)?;
    let (table, columns) = first.table(entries.first().ok_or(Missing)?.as_ref())?;
    let reads = (view.relations())
        .map(|(alias, unit)| Ok((alias, *places.get(unit).ok_or(Missing)?)))
        .collect::<Got<_>>()?;
    let known = (view.columns.iter())
        .filter(|(_, port)| {
            view.ports[**port].field.effective_nullability == ProjectRowFieldNullability::NonNull
        })
        .map(|(column, _)| *column)
        .collect();
    let mut unique = BTreeSet::new();
    for (alias, input) in (0..).zip(&view.inputs) {
        let Input::Table(source) = input else {
            continue;
        };
        for key in &source.source.active_properties.relational.keys {
            if let [value] = &key.determinants[..]
                && let [field] = &value.members[..]
                && field.effective_nullability == ProjectRowFieldNullability::NonNull
            {
                unique.insert((alias, field.field_position));
            }
        }
    }
    Ok(SQLiteSelect {
        qualify,
        values,
        set,
        distinct,
        table,
        columns,
        results,
        r#where,
        group_by,
        grouping_sets: grouping::sets_of(plan).to_vec(),
        float_keys,
        known,
        unique,
        float_picks: std::mem::take(&mut builder.float_picks),
        having,
        planned_having: None,
        alone: false,
        order_by,
        page_by_key: false,
        limit,
        subject,
        source: builder.number(first.id()),
        joins,
        nested,
        relations: Vec::new(),
        reads,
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
/// `Text` fields and parameters.
pub fn _holds(
    ast: &Ast,
    statement: &SQLiteSelect,
    plan: &ProjectSQLPlan,
    contract: &SQLiteContract,
) -> Got<bool> {
    let units = units(ast, plan).ok_or(Missing)?;
    let views = _View::all(ast, plan, &units, contract);
    let mut fields: Vec<BTreeSet<(i64, i64)>> =
        (views.iter().filter(|view| view.written.is_some()))
            .map(|view| {
                (view.columns.iter())
                    .filter(|(_, k)| binary_collation(_type_name(&view.ports[**k]).as_deref()))
                    .map(|(place, _)| *place)
                    .collect()
            })
            .collect();
    // A copy of a subquery in an earlier test reads the same input at a new alias.
    let mut nested = HashMap::new();
    let written = views.iter().filter(|view| view.written.is_some());
    for ((select, view), fields) in statement
        .selects()
        .zip(written)
        .zip(&mut fields)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        fields.retain(|(alias, _)| *alias < view.rendered as i64);
        for (input, alias) in select.nested.iter().zip(view.outer..) {
            let alias = alias as i64;
            if alias < view.rendered as i64 {
                let text: Vec<_> = fields
                    .range((alias, i64::MIN)..=(alias, i64::MAX))
                    .map(|(_, field)| *field)
                    .collect();
                nested.insert(id_of(input), text);
            } else {
                let text = nested.get(&id_of(input)).ok_or(Missing)?;
                fields.extend(text.iter().map(|field| (alias, *field)));
            }
        }
    }
    let mut texts = BTreeSet::new();
    for node in _parameters(statement) {
        if binary_collation(Some(&parameter_of(plan, &node)?.tag)) {
            texts.insert(node.number);
        }
    }
    // Without an aggregate a SELECT returns a row for each input row.
    let written = views.iter().filter(|view| view.written.is_some());
    let one_row = written.zip(statement.selects()).all(|(view, select)| {
        !view.one_row() || (select.results.iter()).any(|result| totals(&result.value))
    });
    Ok(one_row && ast_rules_hold(statement, &_labels(plan), &fields, &texts))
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
    let mut pending: Vec<_> = ast.selects().flat_map(SQLiteSelect::roots).collect();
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
        "Instant" => object(vec![("kind", string("instant"))]),
        "Duration" => object(vec![
            ("kind", string("duration")),
            ("unit", string("microsecond")),
        ]),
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
    below: &[Vec<Value>],
    column: &SQLiteColumn,
) -> Got<Value> {
    let alias = usize::try_from(column.input).map_err(|_| Missing)?;
    if let Some(Input::Relation(relation)) = view.inputs.get(alias) {
        let column = relation_column(relation, below, column)?;
        return (member_get(column, "representation").cloned()).ok_or(Missing);
    }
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
    if let Some(Input::Set(_)) = view.inputs.get(alias) {
        let position = view.columns.get(&(column.input, column.field));
        let tag = position
            .and_then(|at| _type_name(&view.ports[*at]))
            .ok_or(Missing)?;
        let storage = string(storage(&tag).ok_or(Missing)?);
        // The export says whether it may be NULL.
        return Ok(object(vec![
            ("storage", object(vec![("kind", storage)])),
            ("nullable", Value::Bool(true)),
            ("domain", _domain(&tag, None, None)),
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

/// The described column of an earlier SELECT that `column` reads.
fn relation_column<'v>(
    relation: &Relation,
    below: &'v [Vec<Value>],
    column: &SQLiteColumn,
) -> Got<&'v Value> {
    let field = usize::try_from(column.field).map_err(|_| Missing)?;
    (below
        .get(relation.unit)
        .and_then(|columns| columns.get(field)))
    .ok_or(Missing)
}

fn subject_value(subjects: &Subjects, subject: Subject) -> Value {
    _ref(subject_ref(subjects, subject).map(|r| &**r))
}

/// The members of a column's correspondence that name what its values come from.
const ORIGINS: &[&str] = &[
    "source",
    "field",
    "source_port",
    "values_column",
    "set_column",
    "aggregate",
    "window",
    "expression",
];

/// py: `_project/project_sqlite_emission.py:1763`: each result column: its type,
/// representation and correspondence.
pub fn _columns(artifact: &SQLiteArtifact) -> Got<Vec<Value>> {
    let plan = artifact.plan().ok_or(Missing)?;
    let units = units(&artifact.arena, plan).ok_or(Missing)?;
    let views = _View::all(&artifact.arena, plan, &units, &artifact.contract);
    let mut selects = artifact.ast.selects();
    let mut described = Vec::new();
    for view in &views {
        described.push(match &view.written {
            Some(written) => {
                let select = selects.next().ok_or(Missing)?;
                _select_columns(artifact, view, select, written, &described)?
            }
            None => Vec::new(),
        });
    }
    ensure(selects.next().is_none())?;
    described.pop().ok_or(Missing)
}

/// The columns of one SELECT, where `below` holds those of the SELECTs before it.
fn _select_columns(
    artifact: &SQLiteArtifact,
    view: &_View<'_>,
    select: &SQLiteSelect,
    written: &[usize],
    below: &[Vec<Value>],
) -> Got<Vec<Value>> {
    let subjects = &artifact.subjects;
    let entries = _entries(&artifact.contract, view);
    let joined = !view.joins.is_empty();
    let int_range = |low: i128| _int_range(low, i128::from(MAX_INT));
    let mut columns = Vec::new();
    if written.is_empty() {
        return Ok(columns);
    }
    let exports: Vec<_> = (written.iter())
        .filter_map(|i| view.plan.exports.get(*i))
        .collect();
    ensure(exports.len() == written.len())?;
    ensure(select.results.len() == view.columns_written())?;
    for (position, (result, export)) in select.results.iter().zip(exports).enumerate() {
        let value = result.value.unwrapped();
        // A column of `None` alone stands only in a relation that a set operation reads.
        let none = untyped_none(export).then(|| "Bool".to_owned());
        let tag = _type_name(export).or(none);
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
            let read = field_representation(view, &entries, below, argument)?;
            let storage = member_get(&read, "storage").and_then(|s| member_get(s, "kind"));
            let Some(Value::Str(storage)) = storage else {
                return Err(Missing);
            };
            let domain = member_get(&read, "domain").ok_or(Missing)?.clone();
            Ok((storage.as_str().ok_or(Missing)?.to_owned(), domain))
        };
        let storage_of = |tag: &Option<String>| -> Got<&'static str> {
            storage(tag.as_deref().ok_or(Missing)?).ok_or(Missing)
        };
        let mut correspondence: Vec<(&str, Value)>;
        // The column that such a call reads is no field of the result.
        let in_utc = (view.projections.get(&export.r#ref))
            .is_some_and(|found| zoned(view.expression(&found.expression)));
        let representation = match value {
            SQLiteExpression::SQLiteColumn(column) if !in_utc => {
                let entry = entries
                    .get(usize::try_from(column.input).map_err(|_| Missing)?)
                    .ok_or(Missing)?;
                let mut representation = field_representation(view, &entries, below, column)?;
                let place = *view
                    .columns
                    .get(&(column.input, column.field))
                    .ok_or(Missing)?;
                correspondence = if let Some(entry) = entry {
                    vec![
                        ("source", entry.selector.clone()),
                        ("field", Value::Int(PyInt::from(column.field))),
                        ("source_port", _ref(Some(&view.ports[place].r#ref))),
                    ]
                } else {
                    match view.inputs.get(column.input as usize) {
                        Some(Input::Values(body)) => vec![(
                            "values_column",
                            _ref(Some(
                                body.columns.get(column.field as usize).ok_or(Missing)?,
                            )),
                        )],
                        Some(Input::Set(body)) => vec![(
                            "set_column",
                            _ref(Some(
                                body.columns.get(column.field as usize).ok_or(Missing)?,
                            )),
                        )],
                        // The relation's own column says where its values come from.
                        Some(Input::Relation(relation)) => {
                            let column = relation_column(relation, below, column)?;
                            let own = member_get(column, "correspondence").ok_or(Missing)?;
                            ORIGINS
                                .iter()
                                .filter_map(|key| Some((*key, member_get(own, key)?.clone())))
                                .collect()
                        }
                        _ => return Err(Missing),
                    }
                };
                let staged = matches!(view.inputs.get(column.input as usize),
                    Some(Input::Relation(relation)) if is_stage(&relation.definition));
                let totalled = !grouping::sets_of(view.plan).is_empty();
                if joined || staged || totalled || view.set().is_some() {
                    // The plan carries nullability for the unmatched side of an outer join and for a
                    // key that a grouping set totals.
                    representation = with(&representation, "nullable", Value::Bool(nullable));
                }
                if joined {
                    correspondence.push(("join_port", _ref(Some(&view.ends[place]))));
                }
                if view.aggregated {
                    correspondence.push(("group_key", subject_value(subjects, column.subject)));
                } else if !joined && inputs::direct(view.plan).is_none() {
                    match view.projections.get(&export.r#ref) {
                        Some(projection) => correspondence
                            .push(("input_port", _ref(projection.input_port.as_deref()))),
                        // The output shows what an earlier SELECT computes.
                        None => ensure(staged || view.unit.stage())?,
                    }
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
            SQLiteExpression::SQLiteFlag(flag) => {
                let tag = tag.as_deref().ok_or(Missing)?;
                let domain = match tag {
                    "Int" => _int_range(0, grouping::most(flag.keys.len()).ok_or(Missing)?.into()),
                    _ => _domain(tag, None, None),
                };
                correspondence = vec![("aggregate", subject_value(subjects, flag.subject))];
                computed(lookup(STORAGES, tag).ok_or(Missing)?, domain)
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
                            "sum" | "split_sum" | "duration_split_sum" | "avg" | "float_sum"
                            | "float_avg" | "decimal_mean" | "percent_rank" | "cume_dist"
                            | "lag" | "lead" => _domain(tag.as_deref().ok_or(Missing)?, None, None),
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
        let (mut representation, mut parameters) = (representation, Value::Null);
        if tag.as_deref() == Some("Decimal") {
            // The statement writes the text of a `Decimal`, however a file keeps it.
            let digits = (written.get(position))
                .and_then(|export| (*view.proofs.facts.digits.get(*export)?).as_ref())
                .map(|(digits, _)| digits)
                .ok_or(Missing)?;
            let number = |digits: i64| Value::Int(PyInt::from(digits));
            let shape = [
                ("precision", number(digits.precision)),
                ("scale", number(digits.scale)),
            ];
            let domain = std::iter::once(("kind", string("decimal"))).chain(shape.clone());
            let nullable = member_get(&representation, "nullable").ok_or(Missing)?;
            representation = object(vec![
                ("storage", object(vec![("kind", string(RESULT))])),
                ("nullable", nullable.clone()),
                ("domain", object(domain.collect())),
            ]);
            parameters = object(shape.to_vec());
        }
        if matches!(tag.as_deref(), Some("Instant" | "Timestamp")) {
            // The statement writes the text of an `Instant`, however a file keeps it, also as a
            // `Timestamp`.
            let storage = object(vec![("kind", string(storage_of(&tag)?))]);
            representation = with(&representation, "storage", storage);
            let domain = _domain(tag.as_deref().ok_or(Missing)?, None, None);
            representation = with(&representation, "domain", domain);
        }
        let logical = object(vec![
            ("kind", string("builtin")),
            ("name", tag.as_deref().map_or(Value::Null, string)),
            ("parameters", parameters),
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
        ("diagnostics", statement_diagnostic_values(ast, checked)),
    ];
    document.extend(query_members(ast, &checked.completed, owner));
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
        let expected = _expected_ast(ast, plan, &artifact.contract, &mut subjects, artifact.early)?;
        if subjects.len() != artifact.subjects.len()
            || !same_select(&expected, &artifact.ast)
            || !_holds(ast, &artifact.ast, plan, &artifact.contract)?
            || render(&artifact.ast, artifact.early)
                != (artifact.sql.clone(), artifact.tokens.clone())
        {
            return Ok(false);
        }
        Ok(_document(artifact)? == artifact.document)
    };
    let check = || (verified().is_ok_and(|held| held)).then_some(()).ok_or(());
    (artifact.proven)
        .once("project_sqlite_emission.verify_artifact", check)
        .is_ok()
}

/// The declared keys that bound the statement's mixed-sign sums; `None` for a statement without a
/// plan or that a rule refuses.
pub(super) fn sum_bound_keys(artifact: &SQLiteArtifact) -> Option<Vec<SourceKey>> {
    let plan = artifact.plan()?;
    if plan
        .sources
        .iter()
        .all(|s| s.source.active_properties.relational.keys.is_empty())
        || (!plan.aggregates.iter().any(|a| {
            matches!(
                _function(&artifact.arena, a).as_deref(),
                Some("sum" | "filtered_sum")
            )
        }) && !plan.windows.iter().any(|w| w.function.name == "sum"))
    {
        return Some(Vec::new());
    }
    let rules = _Rules::new(
        &artifact.arena,
        &artifact.checked,
        &artifact.contract,
        artifact.policy,
        false,
    );
    if !rules.found.is_empty() {
        return None;
    }
    let mut relied = Vec::new();
    for (source, position) in rules.sum_bounds {
        let source = &plan.sources.get(source)?.source;
        let key = (source.active_properties.relational.keys).get(position)?;
        relied.extend_from_slice(key.relied.keys());
    }
    Some(relied)
}

/// The dataclass `==` of two statements: every field, with Python's `==` of literal values.
fn same_select(left: &SQLiteSelect, right: &SQLiteSelect) -> bool {
    left == right
}

/// py: `_project/project_sqlite_emission.py:2013`: rules 1-39, 3a included, over one
/// verified plan and the contract bytes; `rewrites`: a rule set other than `off` was asked for.
pub fn emit_sqlite_sql(
    arena: &Arc<Ast>,
    checked: &Arc<ProjectSQLPlanVerification>,
    data: &[u8],
    policy: ProjectSQLLiteralPolicy,
    rewrites: bool,
    read_sources_only: bool,
) -> Arc<SQLiteEmission> {
    let emit = |early| {
        emitted(
            arena,
            checked,
            data,
            policy,
            rewrites,
            read_sources_only,
            early,
        )
    };
    let early = emit(true);
    // The tests that stand there again can take a document past a limit.
    if early
        .blockers
        .iter()
        .any(|blocker| blocker.code == "PIE-B1007")
    {
        return emit(false);
    }
    early
}

/// `emit_sqlite_sql`, `early` with the tests that the SQL makes earlier than the query.
fn emitted(
    arena: &Arc<Ast>,
    checked: &Arc<ProjectSQLPlanVerification>,
    data: &[u8],
    policy: ProjectSQLLiteralPolicy,
    rewrites: bool,
    read_sources_only: bool,
    early: bool,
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
    let built = _expected_ast(ast, plan, &contract, &mut subjects, early)
        .and_then(|statement| Ok((_holds(ast, &statement, plan, &contract)?, statement)));
    let statement = match built {
        Ok((true, statement)) => statement,
        _ => return blocked("PIE-B1008", "internal_plan_ast_correspondence"),
    };
    // Of SQLite's 1,000 levels, 20 are left for the nodes that it adds.
    let deepest = (statement.selects())
        .map(|select| merged_depth(select).max(nested_depth(select)))
        .fold(chained_depth(&statement), i64::max);
    if deepest > 2 * DEPTH - 20 || inner_columns(&statement) > rules.limits.columns {
        return blocked("PIE-B1007", "generated_structure_limit_exceeded");
    }
    let (sql, tokens) = render(&statement, early);
    if table_reads(&sql) > MAX_TABLE_READS {
        return blocked("PIE-B1007", "generated_structure_limit_exceeded");
    }
    // The checks of arithmetic repeat its operands.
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
        early,
        document: Vec::new(),
        proven: Default::default(),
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
