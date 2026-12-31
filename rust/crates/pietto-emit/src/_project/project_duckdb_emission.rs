//! Mirror of `pietto._project.project_duckdb_emission` (`src/pietto/_project/project_duckdb_emission.py`, 2095 lines; Pietto 191f0eed).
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
#![allow(non_snake_case)] // Python's table names kept for their lookups (RS-6)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, CallExpr, Id, LiteralValue, NameOrDotted, NodeId, OrderItem, Span,
};
use pietto_diag::errors::Diagnostic;
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue, same_value,
};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLPlan, ProjectSQLPlanRef as Ref, ProjectSQLPort, ProjectSQLProjection,
    ProjectSQLSourceBinding, Raised, owner_definition,
};
use pietto_plan::_project::project_sql_plan_aggregation::{
    Aggregate, GroupKey, ProjectSQLAggregate, ProjectSQLAggregateProjection, ProjectSQLGroupKey,
    aggregate_call, composition_fact, filtered_function, sum_or_zero,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLComparison, ProjectSQLExpression, ProjectSQLFilter, ProjectSQLLiteral,
    ProjectSQLParameterRead, ProjectSQLQueryParameter, ProjectSQLSite,
};
use pietto_plan::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use pietto_plan::_project::project_sql_plan_joins::{
    ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPort,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_reads::read_values;
use pietto_plan::_project::project_sql_plan_results::{
    ProjectSQLOrderExpression, ProjectSQLOrderItem, ProjectSQLOrderUse, ProjectSQLResultPort,
    projected_key_values,
};
use pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLSourceMap;
use pietto_plan::_project::project_sql_plan_target_assessment::{
    ProjectSQLTargetAssessmentVerification, prepare_database_target_request,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOrUnavailable;
use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as ScopeOrRef;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_project_core::_project::model::{
    ProjectResolvedTypeKind, ProjectRowField, ProjectRowFieldNullability,
};
use pietto_project_core::_project::module_catalog::{
    RelationReadExpression, occ_def_name, occ_def_raw,
};
use pietto_project_core::_project::project_once::query_members;
use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
use pietto_project_core::_project::trusted_source::ProjectSource;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::constants::{_temporal, uuid};
use pietto_semantic::semantic::decimal_types;
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueType, ValueTypeKind};
use pyvalue::decimal::PyDecimal;
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

use crate::_project::project_asof_joins::{JoinTest, join_tests, latest_row};
use crate::_project::project_duckdb_contract::{
    DuckDBContract, DuckDBField, DuckDBSource as ContractSource, FAMILY, INPUT_BYTES_CEILING,
    RELEASE, THREADS_DEFAULT, conflicts, read_duckdb_contract,
};
use crate::_project::project_duckdb_sql::{
    DecimalRules, DecimalSum, DuckDBColumn, DuckDBComparison, DuckDBComputed, DuckDBJoin,
    DuckDBLimit, DuckDBLiteral, DuckDBLogic, DuckDBNullTest, DuckDBOrderKey, DuckDBOrderValue,
    DuckDBParameter, DuckDBRead, DuckDBSelect, EMISSION, INT_DIGITS, OPERATORS, Predicate,
    RELATION, SIGNED64, SubjectPart, Test, Token, arithmetic_holds, ast_rules_hold, int_bounds,
    literal_decimal, literal_holds, node_count, null, render, written, written_digits,
};
use crate::_project::project_premises::relied_keys;
use crate::_project::project_sql_emission::{
    literal_text_excess, source_record, statement_diagnostic_values,
};
use crate::_project::project_sql_emission_aggregation::{is_source_definition, operator_kind};
use crate::_project::project_sql_emission_ast::SOURCE_PREMISES;
use crate::_project::project_sql_emission_contract::{
    self as contract, Blocker, BlockerSubject, CODES, InputError, MAX_NODES, MAX_PARAMETERS,
    Premise, PremiseScope, ResourceLimits, blocked_stage_span, unplanned_detail,
};
use crate::_project::project_sql_emission_rows::calendar_types;
use crate::_project::project_sql_emission_scopes::{reference_source_ports, stage_origins};
use crate::_project::project_sql_emission_suggestions::{blocker_suggestion, contract_entry_way};
use crate::_project::project_sql_emission_verification::decimals::DUCKDB as VERIFICATION;
use crate::py::{
    DuckDBContractOrList, DuckDBLiteralOrDuckDBParameter as Constant,
    DuckDBReadOrDuckDBLiteralOrDuckDBParameter as Term,
};

#[path = "project_duckdb_quantiles.rs"]
mod quantiles;
#[path = "project_duckdb_relations.rs"]
mod relations;
pub use relations::DuckDBStages;

/// py: `_project/project_duckdb_emission.py:93`
pub const FORMAT: &str = "pietto.sql-emission.v1";

/// py: `_project/project_duckdb_emission.py:94`
pub const PARAMETERIZED_FORMAT: &str = "pietto.sql-emission.v2";

/// py: `_project/project_duckdb_emission.py:95`
pub const COLUMNS: i64 = 4096;

/// py: `_project/project_duckdb_emission.py:97`
pub const MAX_PRECISION: i64 = 38;

/// py: `_project/project_duckdb_emission.py:98`
pub const TYPES: &[&str] = &[
    "Int",
    "Text",
    "Bool",
    "Float",
    "Date",
    "Timestamp",
    "Instant",
    "Decimal",
];

/// py: `_project/project_duckdb_emission.py:100`
pub const HAVING_TYPES: &[&str] = &["Int", "Text", "Bool", "Float"];

/// py: `_project/project_duckdb_emission.py:104`
pub const _JOINS: &[(&str, &[&str])] = &[
    ("inner", &["INNER", "matched_pairs"]),
    ("left", &["LEFT", "left_preserved"]),
    ("right", &["RIGHT", "right_preserved"]),
    ("full", &["FULL", "both_preserved"]),
    ("cross", &["CROSS", "cartesian_pairs"]),
];

/// py: `_project/project_duckdb_emission.py:106`: the Python value type (by name) of each literal
/// type that the source writes.
pub const _VALUES: &[(&str, &str)] = &[
    ("Int", "int"),
    ("Text", "str"),
    ("Bool", "bool"),
    ("Float", "float"),
    ("Date", "date"),
    ("Timestamp", "datetime"),
    ("Decimal", "Decimal"),
];

/// py: `_project/project_duckdb_emission.py:107`
pub const PHYSICAL: &[(&str, &str)] = &[
    ("Int", "duckdb_bigint"),
    ("Float", "duckdb_double"),
    ("Text", "duckdb_varchar"),
    ("Bool", "duckdb_boolean"),
    ("Date", "duckdb_date"),
    ("Timestamp", "duckdb_timestamp"),
    ("Decimal", "duckdb_decimal"),
    ("UUID", "duckdb_blob"),
];

/// py: `_project/project_duckdb_emission.py:116`
pub const PREMISES: &[(&str, &str)] = &[
    ("client_encoding", "UTF8"),
    ("operator_environment", "builtin_only"),
    ("parameter_protocol", "duckdb_prepared"),
];

/// py: `_project/project_duckdb_emission.py:121`
pub const NOT_ADMITTED: &[&str] = &[
    "identifier_case",
    "row_security",
    "session_sql_mode",
    "session_time_zone",
];

/// py: `_project/project_duckdb_emission.py:123`
pub const _EMPTY: &[&str] = &[
    "let_values",
    "relationship_matches",
    "single_matches",
    "windows",
    "window_arguments",
    "window_projections",
    "set_bodies",
    "values_bodies",
    "collects",
    "unnests",
    "captures",
    "literal_slots",
    "bind_uses",
];

/// py: `_project/project_duckdb_emission.py:140`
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
];

/// py: `_project/project_duckdb_emission.py:154`: after a JOIN the first block has no relation
/// input of its own.
pub static _JOINED_SHAPES: LazyLock<Vec<Vec<Vec<&'static str>>>> = LazyLock::new(|| {
    _SHAPES
        .iter()
        .map(|shape| {
            let mut blocks: Vec<Vec<&str>> = shape.iter().map(|b| b.to_vec()).collect();
            blocks[0].remove(0);
            blocks
        })
        .collect()
});

/// py: `_project/project_duckdb_emission.py:155`
pub const _FILTERS: &[&str] = &["row_filter", "result_filter"];

/// py: `_project/project_duckdb_emission.py:159`
pub const _RESULTS: &[&[&str]] = &[
    &[],
    &["relation_ordering"],
    &["limit"],
    &["relation_ordering", "limit"],
];

/// py: `_project/project_duckdb_emission.py:161`: the argument types of each admitted aggregate
/// (rule 7a).
pub const _AGGREGATES: &[(&str, &[&[&str]])] = &[
    (
        "count",
        &[
            &[],
            &["Int"],
            &["Text"],
            &["Bool"],
            &["Float"],
            &["Date"],
            &["Timestamp"],
            &["Instant"],
            &["Decimal"],
        ],
    ),
    ("sum", &[&["Int"], &["Float"], &["Decimal"]]),
    ("avg", &[&["Int"], &["Float"]]),
    ("variance", &[&["Float"]]),
    ("pvariance", &[&["Float"]]),
    ("stddev", &[&["Float"]]),
    ("pstdev", &[&["Float"]]),
    (
        "min",
        &[
            &["Int"],
            &["Float"],
            &["Date"],
            &["Timestamp"],
            &["Instant"],
            &["Decimal"],
        ],
    ),
    (
        "max",
        &[
            &["Int"],
            &["Float"],
            &["Date"],
            &["Timestamp"],
            &["Instant"],
            &["Decimal"],
        ],
    ),
];

/// py: `_project/project_duckdb_emission.py:168`
pub static _SUGGESTIONS: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    let mut table = vec![(
        "target_release_mismatch",
        format!("the reviewed duckdb release is \"{RELEASE}\""),
    )];
    table.extend(SUGGESTION_TEXTS.iter().map(|(k, v)| (*k, (*v).to_owned())));
    table
});

const SUGGESTION_TEXTS: &[(&str, &str)] = &[
    (
        "decimal_digits_limit_exceeded",
        "DuckDB computes a quotient, an average and a round with a mode in whole numbers of at most 38 digits, and here the decimal places alone take more. Round an operand first, such as a / round(b, 4), or keep fewer places, such as round(a / b, 6)",
    ),
    (
        "literal_policy_not_admitted",
        "DuckDB emission takes --literal-policy preserve only",
    ),
    (
        "rewrite_rules_not_admitted",
        concat!(
            "DuckDB emission does not take --rewrite-rules v1; leave the option out, as its rules are reviewed for PostgreSQL ",
            crate::postgres_release!()
        ),
    ),
    (
        "premise_not_admitted",
        "remove this premise; the DuckDB route does not use it",
    ),
    (
        "query_shape_not_admitted",
        "DuckDB emission admits duckdb.arrow source reads joined by cross joins or by inner, left, right or full joins \
         with any where test in on, such as inner join customers on orders.customer_id \
         == customers.id, then where, group by, having, select, order by and limit; \
         asof joins take a backward time test and optional equality keys, of matching Decimal precision and scale. Write a read of a relation let \
         that takes fields of the outer row as any(...), and try simple projections in each block of a window, set operation or derived relation",
    ),
    (
        "source_count_not_admitted",
        "read one or more duckdb.arrow sources; the DuckDB route runs one query over the Arrow \
         tables passed to execute()",
    ),
    (
        "select_expression_not_admitted",
        "select source fields directly, or group by keys and aggregates of fields, such as \
         select: customer, total = sum(amount), or add, subtract or multiply Int and \
         Float values, one at least a field or key, such as net = price - discount; for a \
         scalar projection use a supported call such as year(day) or len(note); write a value \
         that is no column, literal or arithmetic between an exact number and a Float as two \
         comparisons, such as low <= abs(n) and abs(n) <= rate",
    ),
    (
        "aggregate_not_admitted",
        "use count(), count(field), count_distinct of fields, sum or avg of an Int, Float, \
         Decimal or Duration field, Float variance, pvariance, stddev or pstdev, or min or max of an Int, Float, Decimal, Date, Timestamp, Instant or Duration field. For conditional totals use sum(o.amount for o in group if o.paid). For ordered values use first, last or string_agg with order by",
    ),
    (
        "group_key_not_admitted",
        "group by source fields, such as group by customer; to group by a computed value, name it \
         with let or select it in an earlier query and group by that name; DuckDB project SQL \
         groups by no Bytes or Json value",
    ),
    (
        "filter_predicate_not_admitted",
        "compare fields or selected outputs with literals or query parameters of the same type, \
         or numbers of any two types, and join the tests with and, or and not, such as where \
         amount >= min_amount and note is not None; write a value that is no column, literal or \
         arithmetic between an exact number and a Float as two comparisons",
    ),
    (
        "order_key_not_admitted",
        "order by a source field, a SELECT output or an expression that select admits; DuckDB project \
         SQL orders by no Bytes or Json value",
    ),
    (
        "text_literal_nul_not_admitted",
        "remove NUL from the Text literal; DuckDB emission writes no NUL into SQL text",
    ),
    (
        "parameter_not_admitted",
        "declare Int, Text, Bool, Float, Date, Timestamp, UUID or Decimal(p, s) parameters, \
         p at most 38, and read each one where this target takes a literal of its type",
    ),
    (
        "enum_storage_not_admitted",
        "A DuckDB project has no storage for an enum: declare the field as Text and test its labels \
         with a check.",
    ),
    (
        "field_type_not_admitted",
        "DuckDB emission reads Int, Text, Bool, Float, Date, Timestamp, Instant, UUID, Bytes and Json fields and \
         Decimal(p, s) fields with p at most 38",
    ),
    (
        "source_identifier_unrepresentable",
        "use the relation namespace \"arrow\"; the DuckDB route reads registered Arrow tables",
    ),
    (
        "contract_relation_mismatch",
        "make the contract relation name equal the duckdb.arrow key",
    ),
];

/// py: `_project/project_duckdb_emission.py:249`
/// The DuckDB text of the route's table, the premise rule with the DuckDB value, or the
/// existing text the other targets give the same detail.
pub fn suggestion(code: &str, detail: &str) -> String {
    if let Some(way) = contract_entry_way(detail, "duckdb") {
        return way;
    }
    if let Some((_, text)) = _SUGGESTIONS.iter().find(|(k, _)| *k == detail) {
        return text.clone();
    }
    for (key, value) in PREMISES {
        // canonical({"key": key, "scope": "statement", "value": value}): sorted, compact, ASCII.
        let premise = format!(r#"{{"key":"{key}","scope":"statement","value":"{value}"}}"#);
        if detail == format!("{key}_premise_missing") {
            return format!("add {premise} to \"environment\"");
        }
        if detail == format!("{key}_premise_mismatch") {
            return format!("the reviewed duckdb value is {premise}");
        }
    }
    blocker_suggestion(code, detail, None)
}

/// py: `_project/project_duckdb_emission.py:264`
pub struct DuckDBArtifact {
    pub checked: Arc<ProjectSQLPlanVerification>,
    pub contract: Arc<DuckDBContract>,
    pub policy: ProjectSQLLiteralPolicy,
    pub source_map: Arc<ProjectSQLSourceMap>,
    pub assessment: Arc<ProjectSQLTargetAssessmentVerification>,
    pub ast: Arc<DuckDBSelect>,
    pub sql: Vec<u8>,
    pub tokens: Vec<Arc<Token>>,
    pub document: Vec<u8>,
    /// Set once `verify_artifact` passed.
    pub proven: pietto_project_base::_project::project_verification_scope::Proven,
}
pyvalue::identity_eq!(DuckDBArtifact);
impl std::fmt::Debug for DuckDBArtifact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl std::fmt::Debug for DuckDBEmission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}
impl DuckDBArtifact {
    /// py: line 275
    pub fn __repr__(&self) -> String {
        "DuckDBArtifact(checked=..., ast=..., sql=..., document=...)".to_owned()
    }
}

/// py: `_project/project_duckdb_emission.py:280`
pub struct DuckDBEmission {
    pub status: String,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub artifact: Option<Arc<DuckDBArtifact>>,
    pub blockers: Vec<Arc<Blocker>>,
    pub cli_errors: Vec<Arc<InputError>>,
    pub family: Option<String>,
}
pyvalue::identity_eq!(DuckDBEmission);
impl DuckDBEmission {
    /// `DuckDBEmission(status, diagnostics)`: the defaults for the rest (family FAMILY).
    pub fn new(status: &str, diagnostics: &[Arc<Diagnostic>]) -> Self {
        Self {
            status: status.to_owned(),
            diagnostics: diagnostics.to_vec(),
            artifact: None,
            blockers: Vec::new(),
            cli_errors: Vec::new(),
            family: Some(FAMILY.to_owned()),
        }
    }
    /// py: line 290
    pub fn __repr__(&self) -> String {
        format!(
            "DuckDBEmission(status={}, artifact={})",
            pyvalue::repr::repr_str(&PyStr::from(self.status.as_str())),
            if self.artifact.is_some() {
                "present"
            } else {
                "none"
            }
        )
    }
}

/// py: `_project/project_duckdb_emission.py:297`
pub fn _key(span: &Span) -> (PyStr, i64, i64) {
    (
        span.path.as_deref().cloned().unwrap_or_default(),
        i64::from(span.line),
        i64::from(span.column),
    )
}

/// py: `_project/project_duckdb_emission.py:316`
pub fn _spelling(ast: &Ast, connector: Id<CallExpr>) -> String {
    match &ast.get(connector).callee {
        NameOrDotted::NameExpr(name) => ast.get(*name).name.clone(),
        NameOrDotted::DottedNameExpr(dotted) => ast.get(*dotted).parts.join("."),
    }
}

/// py: `_project/project_duckdb_emission.py:321`
pub fn _ports(plan: &ProjectSQLPlan, source: &ProjectSQLSourceBinding) -> Vec<Port> {
    plan.source_ports
        .iter()
        .filter(|p| Arc::ptr_eq(&p.owner, &source.r#ref))
        .map(|p| Port::Source(p.clone()))
        .collect()
}

/// A numbered field's port: a source port, or the port of a JOIN input that reads its source.
#[derive(Clone)]
pub enum Port {
    Source(Arc<ProjectSQLPort>),
    Join(Arc<ProjectSQLJoinPort>),
}
impl Port {
    /// `port.ref`.
    pub fn r#ref(&self) -> &Arc<Ref> {
        match self {
            Self::Source(p) => &p.r#ref,
            Self::Join(p) => &p.r#ref,
        }
    }
    /// `port.field.evidence`.
    pub fn evidence(&self) -> &Arc<ProjectRowField> {
        use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
        match self {
            Self::Source(p) => &p.field.evidence,
            Self::Join(p) => match &p.field {
                F::ProjectIROutputFieldOccurrence(f) => &f.evidence,
                F::ProjectIRJoinedRowField(f) => &f.evidence,
            },
        }
    }
    /// Python `is`.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Source(a), Self::Source(b)) => Arc::ptr_eq(a, b),
            (Self::Join(a), Self::Join(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// A source read in FROM and JOIN order: the source itself (no JOINs) or a JOIN input.
#[derive(Clone)]
pub enum Read {
    Source(Arc<ProjectSQLSourceBinding>),
    Input(Arc<ProjectSQLJoinInput>),
}
impl Read {
    /// `read.ref`.
    pub fn r#ref(&self) -> &Arc<Ref> {
        match self {
            Self::Source(s) => &s.r#ref,
            Self::Input(i) => &i.r#ref,
        }
    }
}

/// The tag of a collected list, which is no builtin type's name.
pub const COLLECTION: &str = "collection";

/// Whether a stage holds a value of this type. No source column holds a `Duration`.
fn computed_type(name: &str) -> bool {
    TYPES.contains(&name) || name == "Duration"
}

/// Direct data columns, and lists, have no general ordering, grouping or scalar domain.
fn data_column(name: &str) -> bool {
    matches!(name, "Bytes" | "Json" | "UUID" | COLLECTION)
}

/// The data columns that are no key: a `UUID` sorts and groups by its 16 bytes, as on PostgreSQL.
fn unordered(name: &str) -> bool {
    data_column(name) && name != "UUID"
}

fn parameter_type(name: &str) -> bool {
    PHYSICAL.iter().any(|(tag, _)| *tag == name)
}

fn direct_data(port: &Port) -> bool {
    _type_name(port).as_deref().is_some_and(data_column)
}

/// py: `_project/project_duckdb_emission.py:325`
pub fn _type_name(port: &Port) -> Option<String> {
    let logical = &port.evidence().resolved_type;
    if logical.kind != ProjectResolvedTypeKind::Builtin {
        return None;
    }
    (TYPES.contains(&logical.name.as_str()) || data_column(&logical.name))
        .then(|| logical.name.clone())
}

/// py: `_project/project_duckdb_emission.py:332`
/// The declared `Decimal(p, s)` of a source field, through its aliases, when `p` is at most
/// MAX_PRECISION; else None (rule 10).
pub fn _decimal(ast: &Ast, plan: &ProjectSQLPlan, port: &Port) -> Option<(i64, i64)> {
    let types = plan
        .scope
        .completed
        .semantic_result
        .module_type_source_resolutions
        .as_ref();
    let fact = contract::_evidence_logical(ast, port.evidence(), types).2?;
    (fact.precision <= MAX_PRECISION).then_some((fact.precision, fact.scale))
}

/// py: `_project/project_duckdb_emission.py:342`
/// The declared (precision, scale) of a `Decimal` parameter whose precision is at most
/// MAX_PRECISION, else None.
pub fn _admitted_decimal(parameter: &ProjectSQLQueryParameter) -> Option<(i64, i64)> {
    parameter
        .decimal
        .filter(|decimal| decimal.0 <= MAX_PRECISION)
}

/// The placeholder of a parameter of an admitted type, numbered at its first read in `numbers`
/// (parameter ordinal to placeholder).
fn placeholder(
    parameter: &ProjectSQLQueryParameter,
    numbers: &mut IndexMap<i64, i64>,
) -> Option<DuckDBParameter> {
    let (tag, decimal) = (&parameter.tag, _admitted_decimal(parameter));
    if !parameter_type(tag) || (tag == "Decimal") == decimal.is_none() {
        return None;
    }
    let next = numbers.len() as i64 + 1;
    Some(DuckDBParameter {
        placeholder: *numbers.entry(parameter.ordinal).or_insert(next),
        tag: tag.clone(),
        decimal,
        nullable: parameter.value_type.nullability == EffectiveNullability::Nullable,
    })
}

/// The ordinal of a parameter that gives a window count, a frame offset, a LIMIT or a
/// `fixed_argument`, with the least and greatest values that its place admits.
pub type CountBounds = (i64, (i64, i64));

/// The parameters that give a count in the statement; every binding checks them.
pub fn counts(ast: &DuckDBSelect) -> Vec<CountBounds> {
    match &ast.stages {
        Some(stages) => stages.counts().iter().map(|(_, count)| *count).collect(),
        None => (one_stage_counts(ast).into_iter())
            .map(|(_, count)| count)
            .collect(),
    }
}

/// The counts of a statement without stages, in the order of its SQL, each with the output, the operand
/// of an ORDER BY key or the LIMIT that it stands in (`_subjects`).
fn one_stage_counts(ast: &DuckDBSelect) -> Vec<(SubjectKey, CountBounds)> {
    use SubjectPart::{Index as I, Name as N};
    let count = |subject, parameter: &DuckDBParameter, bounds| {
        usize::try_from(parameter.placeholder - 1)
            .ok()
            .and_then(|number| ast.parameters.get(number))
            .map(|ordinal| (subject, (*ordinal, bounds)))
    };
    let outputs = (ast.columns.iter().zip(0..))
        .filter_map(|(column, i)| Some((column.value.as_ref()?, i, false)));
    let keys = (ast.order_by.iter().zip(0..)).filter_map(|(key, i)| match &key.computed {
        Some(DuckDBOrderValue::Hidden(value)) => Some((value, i, true)),
        _ => None,
    });
    let mut found: Vec<_> = (outputs.chain(keys))
        .flat_map(|(node, i, is_key)| {
            (node.operands.iter().enumerate()).filter_map(move |(position, operand)| {
                let (_, bounds) = fixed_argument(&node.operator, position)?;
                let subject = match is_key {
                    true => vec![N("order_value"), I(i), I(position as i64)],
                    false => vec![N("export"), I(i)],
                };
                match operand {
                    Term::DuckDBParameter(p) => count(subject, p, bounds),
                    _ => None,
                }
            })
        })
        .collect();
    if let Some(DuckDBLimit::Parameter(p)) = &ast.limit {
        found.extend(count(vec![N("limit")], p, (0, i64::MAX)));
    }
    found
}

/// py: `_project/project_duckdb_emission.py:349`
/// The representation table of the route for one logical type. `representation` is a
/// contract-validated object (exact storage and domain keys).
pub fn _fits(name: Option<&str>, representation: &Value, decimal: Option<(i64, i64)>) -> bool {
    let storage = get(representation, "storage");
    let domain = get(representation, "domain");
    if name == Some("Decimal") {
        let Some((precision, scale)) = decimal else {
            return false;
        };
        let pair = |value: Option<&Value>, kind: &str| {
            object_is(
                value,
                &[
                    ("kind", Value::Str(PyStr::from(kind))),
                    ("precision", Value::Int(PyInt::from(precision))),
                    ("scale", Value::Int(PyInt::from(scale))),
                ],
            )
        };
        let domain = domain.map(contract::without_decimal_bounds);
        return pair(storage, "arrow_decimal128") && pair(domain.as_ref(), "decimal");
    }
    let storage = text(get_opt(storage, "kind"));
    let domain_kind = text(get_opt(domain, "kind"));
    match name {
        // The contract writes the bounds as decimal strings (`int(...)` reads either form);
        // min <= max holds, so both fit when each parses as a signed 64-bit integer.
        Some("Int") => {
            storage == Some("arrow_int64")
                && domain_kind == Some("int_range")
                && int_value(get_opt(domain, "min")).is_some()
                && int_value(get_opt(domain, "max")).is_some()
        }
        Some("Text") => {
            storage == Some("arrow_string")
                && domain_kind == Some("text")
                && text(get_opt(domain, "encoding")) == Some("UTF8")
                && text(get_opt(domain, "collation")) == Some("C")
                && text(get_opt(domain, "padding")) == Some("NO PAD")
        }
        Some(name) => {
            let expected = match name {
                "Bool" => ("arrow_bool", "bool01"),
                "Float" => ("arrow_float64", "finite_float"),
                "Date" => ("arrow_date32", "date"),
                "Timestamp" => ("arrow_timestamp_us", "timestamp"),
                "Instant" => ("arrow_timestamp_us_utc", "instant"),
                "Bytes" => ("arrow_binary", "bytes"),
                "Json" => ("arrow_json_utf8", "json"),
                "UUID" => ("arrow_uuid_fixed_size_binary_16", "uuid"),
                _ => return false,
            };
            (storage, domain_kind) == (Some(expected.0), Some(expected.1))
        }
        None => false,
    }
}

fn get<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    match value {
        Value::Object(items) => items
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn get_opt<'v>(value: Option<&'v Value>, key: &str) -> Option<&'v Value> {
    value.and_then(|value| get(value, key))
}

fn text(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::Str(s)) => s.as_str(),
        _ => None,
    }
}

/// Python `value == {key: expected, ...}` of a JSON object.
fn object_is(value: Option<&Value>, expected: &[(&str, Value)]) -> bool {
    match value {
        Some(Value::Object(items)) => {
            items.len() == expected.len()
                && expected.iter().all(|(key, want)| {
                    get(value.expect("object"), key).is_some_and(|got| {
                        crate::_project::project_sql_emission_rows::py_eq(got, want)
                    })
                })
        }
        _ => false,
    }
}

/// py: `_project/project_duckdb_emission.py:386`
/// A known builtin value type's (name, nullable), else None.
pub fn _logical(value_type: &ValueType) -> Option<(String, bool)> {
    let nullable = match value_type.nullability {
        EffectiveNullability::NonNull => false,
        EffectiveNullability::Nullable => true,
        EffectiveNullability::Unknown => return None,
    };
    (value_type.kind == ValueTypeKind::Known && value_type.resolved_type.kind == TypeKind::Builtin)
        .then(|| (value_type.resolved_type.name.clone(), nullable))
}

/// py: `_project/project_duckdb_emission.py:400`
/// The operands of a `+`, `-` or `*`, or of a unary `-` or `+`; none for any other expression.
pub fn _arithmetic(ast: &Ast, expression: &ProjectSQLExpression) -> Vec<Arc<Ref>> {
    match expression {
        E::ProjectSQLBinary(b)
            if matches!(
                ast.get(b.expression).operator.as_str(),
                "+" | "-" | "*" | "/" | "%"
            ) =>
        {
            vec![b.left.clone(), b.right.clone()]
        }
        E::ProjectSQLUnary(u) if matches!(ast.get(u.expression).operator.as_str(), "-" | "+") => {
            vec![u.operand.clone()]
        }
        _ => Vec::new(),
    }
}

/// Direct operands in SQL order, shared by typing, parameter placement and token origins.
fn projection_inputs(ast: &Ast, root: &ProjectSQLExpression) -> Vec<Arc<Ref>> {
    match root {
        E::ProjectSQLParameterRead(p) => vec![p.r#ref.clone()],
        E::ProjectSQLScalarCall(_) | E::ProjectSQLIsNull(_) | E::ProjectSQLComparison(_) => {
            _operands(ast, root)
        }
        E::ProjectSQLConditional(c) => vec![
            c.condition.clone(),
            c.when_true.clone(),
            c.when_false.clone(),
        ],
        E::ProjectSQLCast(c) => vec![c.value.clone()],
        _ => _arithmetic(ast, root),
    }
}

/// py: `_project/project_duckdb_emission.py:411`
/// The declared `int_range` of each read source field that has one, by its number across the
/// source reads; the capture admits no value outside it.
pub fn _bounds(contract: &DuckDBContract, values: &_Values<'_>) -> IndexMap<i64, (i64, i64)> {
    let mut result = IndexMap::new();
    for (number, domain) in _domains(contract, values) {
        if text(get(domain, "kind")) == Some("int_range") {
            // A range beyond signed 64 bits is rule 28's.
            if let (Some(low), Some(high)) =
                (int_value(get(domain, "min")), int_value(get(domain, "max")))
            {
                result.insert(number, (low, high));
            }
        }
    }
    result
}

/// The declared domain of each read source field, by its number across the source reads.
fn _domains<'c>(
    contract: &'c DuckDBContract,
    values: &'c _Values<'_>,
) -> impl Iterator<Item = (i64, &'c Value)> {
    let chain = values.chain.iter().flatten();
    chain.flat_map(|(read, source, _)| {
        // `{entry.owner: entry for entry in contract.sources}`: the last entry of an owner.
        let entry = contract
            .sources
            .iter()
            .rev()
            .find(|entry| Arc::ptr_eq(&entry.owner, &source.source.owner()));
        let start = values.starts[read.r#ref()];
        entry
            .into_iter()
            .flat_map(|entry| &entry.fields)
            .filter_map(move |field| {
                Some((start + field.ordinal, get(&field.representation, "domain")?))
            })
    })
}

/// The values of each `Decimal` source field that declares bounds, in units of its last place.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub(super) fn _decimal_units(
    contract: &DuckDBContract,
    values: &_Values<'_>,
) -> IndexMap<i64, (i128, i128)> {
    let declared = _domains(contract, values).filter_map(|(number, domain)| {
        let (low, high) = _decimal_bounds(domain);
        low.or(high)?;
        let most = decimal_most(int_value(get(domain, "precision"))?);
        Some((number, (low.unwrap_or(-most), high.unwrap_or(most))))
    });
    declared.collect()
}

/// The greatest value of this many decimal digits, 38 at most, in units of the last place.
pub(super) fn decimal_most(precision: i64) -> i128 {
    let digits = u32::try_from(precision).map_or(38, |digits| digits.min(38));
    10_i128.pow(digits) - 1
}

/// The declared bounds of a `Decimal` domain in units of its last place; the capture admits no
/// value outside them.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
fn _decimal_bounds(domain: &Value) -> (Option<i128>, Option<i128>) {
    let digits = |key: &str| int_value(get(domain, key)).and_then(|n| usize::try_from(n).ok());
    let shape = digits("precision").zip(digits("scale"));
    let units = |key: &str| {
        let (precision, scale) = shape.filter(|_| text(get(domain, "kind")) == Some("decimal"))?;
        let units = contract::decimal_units(text(get(domain, key))?, precision, scale)?;
        units.decimal_unlimited().parse().ok()
    };
    (units("min"), units("max"))
}

/// `int(value)` of a contract bound (a validated decimal string, or an int) when it fits a
/// signed 64-bit integer.
fn int_value(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Str(text) => text.as_str()?.parse().ok(),
        Value::Int(int) => int.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// py: `_project/project_duckdb_emission.py:428`
/// The operands of a predicate node: `and`, `or` and `not`, a comparison or a null test; any
/// other expression is a leaf, a signed literal too.
pub fn _operands(ast: &Ast, expression: &ProjectSQLExpression) -> Vec<Arc<Ref>> {
    match expression {
        E::ProjectSQLComparison(c) => vec![c.left.clone(), c.right.clone()],
        E::ProjectSQLBinary(b)
            if matches!(ast.get(b.expression).operator.as_str(), "and" | "or") =>
        {
            vec![b.left.clone(), b.right.clone()]
        }
        E::ProjectSQLUnary(u) if ast.get(u.expression).operator == "not" => {
            vec![u.operand.clone()]
        }
        E::ProjectSQLBetween(b) => vec![b.value.clone(), b.lower.clone(), b.upper.clone()],
        E::ProjectSQLMembership(m) => std::iter::once(m.value.clone())
            .chain(m.options.iter().cloned())
            .collect(),
        E::ProjectSQLIsNull(n) => vec![n.value.clone()],
        E::ProjectSQLScalarCall(c) => c.arguments.clone(),
        E::ProjectSQLAggregateArgumentCall(c) => c.arguments.clone(),
        _ => Vec::new(),
    }
}

/// Each physical relation once, as a staged statement binds them.
fn by_relation(plan: &ProjectSQLPlan) -> Vec<SourceRead> {
    (plan.sources.iter())
        .map(|s| (Read::Source(s.clone()), s.clone(), _ports(plan, s)))
        .collect()
}

/// A read, the source that it reads and the ports of its fields.
type SourceRead = (Read, Arc<ProjectSQLSourceBinding>, Vec<Port>);

/// py: `_project/project_duckdb_emission.py:442`
/// Each source read in FROM and JOIN order as (read, source, ports); None when the JOINs do
/// not chain source reads so. A source no FROM or JOIN reads follows as itself.
pub fn _chain(ast: &Ast, plan: &ProjectSQLPlan) -> Option<Vec<SourceRead>> {
    // A staged statement binds each physical relation once. Its CTEs
    // distinguish repeated reads by input identity and local aliases.
    if plan.joins.is_empty() || relations::staged_inputs(ast, plan) {
        return Some(by_relation(plan));
    }
    let sources: HashMap<&Arc<Ref>, &Arc<ProjectSQLSourceBinding>> =
        plan.sources.iter().map(|s| (&s.r#ref, s)).collect();
    let inputs: HashMap<&Arc<Ref>, &Arc<ProjectSQLJoinInput>> =
        plan.join_inputs.iter().map(|i| (&i.r#ref, i)).collect();
    let ports: HashMap<&Arc<Ref>, &Arc<ProjectSQLJoinPort>> =
        plan.join_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let mut reads: Vec<&Arc<ProjectSQLJoinInput>> = Vec::new();
    let mut previous: Option<&Arc<ProjectSQLJoin>> = None;
    for (position, join) in plan.joins.iter().enumerate() {
        let (Some(left), Some(right)) = (inputs.get(&join.inputs.0), inputs.get(&join.inputs.1))
        else {
            return None;
        };
        if join.position != position as i64 {
            return None;
        }
        match previous {
            None => reads.push(left),
            Some(previous) => {
                if left.producer.is_some()
                    || !left
                        .predecessor
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(p, &previous.r#ref))
                {
                    return None;
                }
            }
        }
        reads.push(right);
        previous = Some(join);
    }
    let mut chain = Vec::new();
    for read in reads {
        let source = read.producer.as_ref().and_then(|p| sources.get(p))?;
        let own: Vec<Option<&Arc<ProjectSQLJoinPort>>> =
            read.ports.iter().map(|r| ports.get(r).copied()).collect();
        let fields = _ports(plan, source);
        // Each own port carries its source field unmodified, so that `_type_name` and
        // `_decimal` read it as that field.
        use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
        if own.len() != fields.len()
            || !own.iter().zip(&fields).all(|(port, field)| {
                let Port::Source(field) = field else {
                    unreachable!("_ports gives source ports")
                };
                port.is_some_and(|port| {
                    Arc::ptr_eq(&port.source, &field.r#ref)
                        && matches!(&port.field, F::ProjectIROutputFieldOccurrence(f) if Arc::ptr_eq(f, &field.field))
                })
            })
        {
            return None;
        }
        chain.push((
            Read::Input(read.clone()),
            (*source).clone(),
            own.into_iter()
                .map(|p| Port::Join(p.expect("checked").clone()))
                .collect(),
        ));
    }
    let chained: Vec<&Arc<ProjectSQLSourceBinding>> = chain.iter().map(|(_, s, _)| s).collect();
    let unread: Vec<_> = plan
        .sources
        .iter()
        .filter(|s| !chained.iter().any(|c| Arc::ptr_eq(c, s)))
        .map(|s| (Read::Source(s.clone()), s.clone(), _ports(plan, s)))
        .collect();
    chain.extend(unread);
    Some(chain)
}

/// py: `_project/project_duckdb_emission.py:489`
/// What the plan's values read: the ports of source reads, group keys and aggregates. Source
/// fields are numbered across the source reads in FROM and JOIN order, so a source read twice
/// has two numbers per field; the port a method gives for a field is its numbered port, the
/// source port without JOINs, else the port of the JOIN input that reads it.
pub struct _Values<'a> {
    pub ast: &'a Ast,
    pub plan: Arc<ProjectSQLPlan>,
    pub refs: IndexMap<Arc<Ref>, (ProjectSQLExpression, Arc<ProjectSQLPort>)>,
    pub origins: IndexMap<Arc<Ref>, Arc<ProjectSQLPort>>,
    pub chain: Option<Vec<SourceRead>>,
    pub starts: IndexMap<Arc<Ref>, i64>,
    pub index: IndexMap<Arc<Ref>, i64>,
    pub ports: IndexMap<Arc<Ref>, Port>,
    pub width: i64,
    pub inputs: IndexMap<Arc<Ref>, Arc<ProjectSQLJoinInput>>,
    pub carried: IndexMap<Arc<Ref>, Arc<Ref>>,
    pub results: IndexMap<Arc<Ref>, Arc<ProjectSQLResultPort>>,
    pub decimals: IndexMap<Arc<Ref>, Option<(i64, i64)>>,
    pub decimal_rules: DecimalRules,
    pub roots: IndexMap<Arc<Ref>, Arc<ProjectSQLOrderExpression>>,
    pub uses: IndexMap<Arc<Ref>, Arc<ProjectSQLOrderUse>>,
    pub owners: IndexMap<Arc<Ref>, Owner>,
    /// The value of each ORDER BY key that no output shows.
    hidden: HashMap<Id<OrderItem>, Arc<Ref>>,
    /// Whether `chain` holds each physical relation once, which a staged statement needs.
    staged: bool,
    /// Whether the statement may have tests earlier than the query (`DuckDBSelect::early`).
    early: bool,
    /// Whether a test for None needs a form of its own, which only a stage writes.
    loses_fields: bool,
    /// The tests for None that a stage of their own asks, by the JOIN whose rows it reads.
    none_first: HashMap<Arc<Ref>, Vec<Arc<Ref>>>,
}

/// A group key or an aggregate: what a stage port carries unmodified.
#[derive(Clone)]
pub enum Owner {
    Key(Arc<ProjectSQLGroupKey>),
    Aggregate(Arc<ProjectSQLAggregate>),
}

/// What a comparison matches of a source field: its type's name, or ("Decimal", p, s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Name(String),
    Decimal(i64, i64),
}

/// Whether two values compare exactly: of one kind, or two exact numbers that have a common type
/// within 38 digits, past which DuckDB drops decimal places. `width` holds the most integer
/// digits and decimal places of the values compared so far.
fn comparable(left: &FieldKind, right: &FieldKind, width: &mut (i64, i64)) -> bool {
    let exact = |kind: &FieldKind| match kind {
        FieldKind::Decimal(p, s) => Some((p - s, *s)),
        FieldKind::Name(name) => (name == "Int").then_some(INT_DIGITS),
    };
    let (Some(left_digits), Some(right_digits)) = (exact(left), exact(right)) else {
        return left == right;
    };
    for (whole, scale) in [left_digits, right_digits] {
        *width = (width.0.max(whole), width.1.max(scale));
    }
    width.0 + width.1 <= MAX_PRECISION
}

/// The type of an argument that a literal or a parameter gives, with the interval of its value,
/// or of its number of characters where it is Text.
pub(super) fn fixed_argument(
    operator: &str,
    position: usize,
) -> Option<(&'static str, (i64, i64))> {
    const MOST: i64 = i32::MAX as i64;
    Some(match (operator, position) {
        ("substr", 1) => ("Int", (1, MOST)),
        ("substr", 2) => ("Int", (0, MOST)),
        ("lpad", 1) => ("Int", (i32::MIN as i64, MOST)),
        ("lpad", 2) => ("Text", (1, 1)),
        _ => return None,
    })
}

/// Check all argument types before DuckDB can choose implicit coercions. The
/// form table first verifies arity and the closed set of result types.
fn scalar_types(node: &DuckDBComputed, kinds: &[Option<FieldKind>]) -> bool {
    if !node.has_input() {
        return false;
    }
    fn name(kind: &FieldKind) -> &str {
        match kind {
            FieldKind::Decimal(_, _) => "Decimal",
            FieldKind::Name(t) => t,
        }
    }
    let tags: Vec<_> = kinds.iter().map(|k| k.as_ref().map_or("", name)).collect();
    if tags.iter().any(|name| data_column(name)) {
        return match node.operator.as_str() {
            "parameter" => tags == ["UUID"] && node.tag == "UUID",
            "is_null" | "is_not_null" => true,
            "==" | "!=" | "same_value" => tags == ["Bytes", "Bytes"] || tags == ["UUID", "UUID"],
            "coalesce" | "nullif" => {
                node.tag == "UUID"
                    && (node.operator == "coalesce" || tags[0] == "UUID")
                    && tags.iter().all(|tag| matches!(*tag, "UUID" | ""))
            }
            _ => false,
        };
    }
    let same = |start: usize, expected: Option<&str>| {
        let mut actual = kinds[start..].iter().flatten();
        let Some(first) = actual.next() else {
            return false;
        };
        expected.is_none_or(|e| name(first) == e) && actual.all(|k| k == first)
    };
    let text = |i: usize| match &node.operands[i] {
        Term::DuckDBLiteral(l) => match &l.value {
            PyValue::Str(s) => s.as_str(),
            _ => None,
        },
        _ => None,
    };
    let number = |i: usize| match &node.operands[i] {
        Term::DuckDBLiteral(l) => match &l.value {
            PyValue::Int(n) => n.decimal_unlimited().parse::<i64>().ok(),
            _ => None,
        },
        _ => None,
    };
    let fixed = |i: usize| {
        let Some((tag, (least, most))) = fixed_argument(&node.operator, i) else {
            return false;
        };
        let characters = || text(i).map(|s| s.chars().count() as i64);
        match &node.operands[i] {
            Term::DuckDBParameter(p) => p.tag == tag && !p.nullable,
            _ => (number(i).filter(|_| tag == "Int"))
                .or_else(|| characters().filter(|_| tag == "Text"))
                .is_some_and(|value| (least..=most).contains(&value)),
        }
    };
    match node.operator.as_str() {
        "now" => tags.is_empty(),
        "parameter" => tags == [node.tag.as_str()],
        "round" => tags == ["Float"] || node.rounded_decimal().is_some(),
        "like" | "not like" => tags == ["Text", "Text"],
        "lpad" | "substr" => tags[0] == "Text" && fixed(1) && fixed(2),
        "len" | "trim" | "upper" | "lower" | "contains" | "starts_with" | "ends_with"
        | "concat" | "replace" | "matches" => tags.iter().all(|t| matches!(*t, "Text" | "")),
        "cast" => tags[0] == "Int" || tags[0] == "Decimal" && node.tag == "Float",
        "sign" => matches!(tags[0], "Int" | "Decimal"),
        "abs" => tags[0] == node.tag,
        "is_null" | "is_not_null" => true,
        "if" => {
            tags[0] == "Bool"
                && same(1, Some(&node.tag))
                && (node.tag != "Decimal"
                    || node.operands[1..]
                        .iter()
                        .any(|o| matches!(o, Term::DuckDBRead(_))))
        }
        "same_value" if kinds.iter().any(Option::is_none) => same(0, None),
        "same_value" | "==" | "!=" | "<" | "<=" | ">" | ">=" => match kinds {
            [Some(left), Some(right)] => comparable(left, right, &mut (0, 0)),
            _ => false,
        },
        "nullif" => kinds[0].is_some() && same(0, Some(&node.tag)),
        "coalesce" => same(0, Some(&node.tag)),
        operator => calendar_types(operator, &node.tag, &tags, text(0)),
    }
}

/// The approved JOIN together with the plan origins for both its authored
/// tests and the optional project ASOF latest-row test.
struct JoinEvidence {
    node: DuckDBJoin,
    tests: Vec<JoinTest>,
    latest: Option<Arc<Ref>>,
    later: Vec<JoinTest>,
}

impl<'a> _Values<'a> {
    /// py: line 497
    pub fn new(ast: &'a Ast, plan: &Arc<ProjectSQLPlan>, early: bool) -> Self {
        let staged = plan.joins.is_empty()
            || relations::staged_inputs(ast, plan)
            || early && relations::none_tests(ast, plan, &HashMap::new()).0;
        Self::numbered(ast, plan, staged, early)
    }
    /// The values that `select` reads: one stage and several number the fields of a JOIN apart.
    pub(super) fn written(ast: &'a Ast, plan: &Arc<ProjectSQLPlan>, select: &DuckDBSelect) -> Self {
        if select.stages.is_some() {
            Self::numbered(ast, plan, true, select.early)
        } else {
            Self::new(ast, plan, select.early)
        }
    }
    fn numbered(ast: &'a Ast, plan: &Arc<ProjectSQLPlan>, staged: bool, early: bool) -> Self {
        let chain = if staged {
            Some(by_relation(plan))
        } else {
            _chain(ast, plan)
        };
        let (loses_fields, none_first) = relations::none_tests(ast, plan, &HashMap::new());
        let mut starts = IndexMap::new();
        let mut index: IndexMap<Arc<Ref>, i64> = IndexMap::new();
        // Each numbered field's port: a source port, or the port of a JOIN input that reads
        // its source; numbered by source when the JOINs do not chain source reads.
        let mut ports = IndexMap::new();
        let fallback = by_relation(plan);
        for (read, _, read_ports) in chain.as_ref().unwrap_or(&fallback) {
            starts.insert(read.r#ref().clone(), index.len() as i64);
            for port in read_ports {
                let next = index.len() as i64;
                index.insert(port.r#ref().clone(), next);
                ports.insert(port.r#ref().clone(), port.clone());
            }
        }
        let width = index.len() as i64;
        // Each port's source port or the port it carries unmodified, through stages and JOINs.
        let mut carried: IndexMap<Arc<Ref>, Arc<Ref>> = plan
            .input_ports
            .iter()
            .filter_map(|p| {
                p.producer_port
                    .as_ref()
                    .map(|s| (p.r#ref.clone(), s.clone()))
            })
            .collect();
        carried.extend(
            plan.stage_ports
                .iter()
                .map(|p| (p.r#ref.clone(), p.source.clone())),
        );
        carried.extend(
            plan.join_ports
                .iter()
                .map(|p| (p.r#ref.clone(), p.source.clone())),
        );
        let decimals = (plan.source_ports.iter().map(|p| Port::Source(p.clone())))
            .chain(ports.values().cloned())
            .filter(|port| _type_name(port).as_deref() == Some("Decimal"))
            .map(|port| (port.r#ref().clone(), _decimal(ast, plan, &port)))
            .collect();
        let mut owner_of: HashMap<&Arc<Ref>, Owner> = HashMap::new();
        for key in &plan.group_keys {
            owner_of.insert(&key.r#ref, Owner::Key(key.clone()));
        }
        for aggregate in &plan.aggregates {
            owner_of.insert(&aggregate.r#ref, Owner::Aggregate(aggregate.clone()));
        }
        // Each stage port that carries a group key's or aggregate's result unmodified; a
        // port's source precedes it, as for stage_origins.
        let mut owners: IndexMap<Arc<Ref>, Owner> = IndexMap::new();
        for port in &plan.stage_ports {
            let owner = owner_of
                .get(&port.source)
                .cloned()
                .or_else(|| owners.get(&port.source).cloned());
            if let Some(owner) = owner {
                owners.insert(port.r#ref.clone(), owner);
            }
        }
        Self {
            ast,
            plan: plan.clone(),
            refs: reference_source_ports(plan),
            origins: stage_origins(plan),
            chain,
            starts,
            index,
            ports,
            width,
            inputs: plan
                .join_inputs
                .iter()
                .map(|i| (i.r#ref.clone(), i.clone()))
                .collect(),
            carried,
            results: plan
                .result_ports
                .iter()
                .map(|p| (p.r#ref.clone(), p.clone()))
                .collect(),
            decimals,
            decimal_rules: decimal_rules(),
            roots: plan
                .order_expressions
                .iter()
                .map(|e| (e.r#ref.clone(), e.clone()))
                .collect(),
            uses: plan
                .order_uses
                .iter()
                .map(|u| (u.r#ref.clone(), u.clone()))
                .collect(),
            owners,
            hidden: projected_key_values(plan),
            staged,
            early,
            loses_fields,
            none_first,
        }
    }
    /// py: line 543
    /// What a comparison matches of a source field; None for a field rule 10 refuses.
    pub fn kind(&self, port: &Port) -> Option<FieldKind> {
        let tag = _type_name(port);
        if tag.as_deref() != Some("Decimal") {
            return tag.map(FieldKind::Name);
        }
        let (precision, scale) = self.decimals.get(port.r#ref()).copied().flatten()?;
        Some(FieldKind::Decimal(precision, scale))
    }
    /// py: line 552
    /// The numbered port that a port carries unmodified, else None.
    pub fn origin(&self, r#ref: &Arc<Ref>) -> Option<Port> {
        let mut r#ref = r#ref;
        let mut seen: HashSet<&Arc<Ref>> = HashSet::new();
        while !self.ports.contains_key(r#ref) && !seen.contains(r#ref) {
            let Some(next) = self.carried.get(r#ref) else {
                break;
            };
            seen.insert(r#ref);
            r#ref = next;
        }
        self.ports.get(r#ref).cloned()
    }
    /// py: line 560
    /// The source port that `expression` reads directly, else None.
    pub fn direct(&self, expression: &ProjectSQLExpression) -> Option<Port> {
        match expression {
            E::ProjectSQLJoinedReference(e) => self.origin(&e.port),
            E::ProjectSQLReference(e) => {
                let (_, port) = self.refs.get(&e.r#ref)?;
                self.ports.get(&port.r#ref).cloned()
            }
            _ => None,
        }
    }
    /// py: line 569
    /// The source port that a group key reads directly, else None.
    pub fn key(&self, key: &ProjectSQLGroupKey) -> Option<Port> {
        self.stage(&key.input).filter(|p| !direct_data(p))
    }
    /// py: line 573
    /// The source port that a stage port carries unmodified, else None.
    pub fn stage(&self, r#ref: &Arc<Ref>) -> Option<Port> {
        match self.origins.get(r#ref) {
            None if self.plan.joins.is_empty() => None,
            None => self.origin(r#ref),
            Some(port) => port
                .producer_port
                .as_ref()
                .and_then(|p| self.ports.get(p).cloned()),
        }
    }
    fn on(&self, join: &ProjectSQLJoin) -> Option<JoinEvidence> {
        let kind = _JOINS.iter().find(|(k, _)| *k == join.kind.value())?.1;
        let joined = self.inputs.get(&join.inputs.1)?;
        let start = *self.starts.get(&joined.r#ref)?;
        if kind[1] != join.rows.value() || !join.equalities.is_empty() {
            return None;
        }
        let asof = self.ast.get(join.source.source.r#use.clause).asof;
        let mut node = DuckDBJoin {
            kind: kind[0].to_owned(),
            start,
            on: Vec::new(),
            asof,
        };
        if kind[0] == "CROSS" {
            return (join.on.is_none() && !asof).then_some(JoinEvidence {
                node,
                tests: Vec::new(),
                latest: None,
                later: Vec::new(),
            });
        }
        let source = joined.producer.as_ref()?;
        let end = start
            + self
                .plan
                .source_ports
                .iter()
                .filter(|p| Arc::ptr_eq(&p.owner, source))
                .count() as i64;
        let on = join.on.as_ref()?;
        // ASOF is lowered by project analysis to the written ON followed
        // by AND NOT ANY over the very same source. No user-authored
        // relation read may stand in for the generated use.
        let tests_of = |tests: &[Arc<ProjectSQLComparison>]| {
            Vec::from_iter(tests.iter().map(|test| JoinTest::of(self.ast, test)))
        };
        let (tests, latest) = if asof {
            let same = |a: &Arc<Ref>, b: &Arc<Ref>| match (self.origin(a), self.origin(b)) {
                (Some(a), Some(b)) => self.number(&a) == self.number(&b),
                _ => false,
            };
            let row = latest_row(self.ast, &self.plan, join, same)?;
            if !matches!(self.plan.expression_block_uses.as_slice(), [usage] if usage.r#ref == row.any.r#use)
            {
                return None;
            }
            (tests_of(&row.tests), Some(row))
        } else {
            (join_tests(self.ast, &self.plan, on)?, None)
        };
        for (n, test) in tests.iter().enumerate() {
            let read = |operand: &Ref| {
                let E::ProjectSQLMatchReference(m) = self.expression(operand) else {
                    return None;
                };
                self.origin(&m.port)
            };
            let (a, b) = (read(&test.left)?, read(&test.right)?);
            let (left, right) = (self.number(&a), self.number(&b));
            let field_kind = self.kind(&a)?;
            if matches!(&field_kind, FieldKind::Name(name) if matches!(name.as_str(), "Json" | "UUID"))
                || field_kind != self.kind(&b)?
                    && (asof || !comparable(&field_kind, &self.kind(&b)?, &mut (0, 0)))
                || (left >= start) == (right >= start)
                || left.max(right) >= end
            {
                return None;
            }
            let op = test.operator.as_str();
            if asof && n + 1 == tests.len() {
                let expected = if left < start { ">=" } else { "<=" };
                if op != expected
                    || !matches!(field_kind, FieldKind::Name(ref name) if matches!(name.as_str(), "Date" | "Timestamp" | "Instant"))
                {
                    return None;
                }
            } else if op != "==" && op != "same_value" {
                return None;
            }
            node.on.push((left, right, op == "same_value"));
        }
        Some(JoinEvidence {
            node,
            tests,
            latest: latest.as_ref().map(|row| row.any.r#ref.clone()),
            later: latest.map_or_else(Vec::new, |row| tests_of(&row.later)),
        })
    }

    fn expression(&self, r#ref: &Ref) -> &ProjectSQLExpression {
        &self.plan.expressions[r#ref.position as usize]
    }
    fn number(&self, port: &Port) -> i64 {
        // Every numbered port is in `index` (ports and index share their keys).
        self.index[port.r#ref()]
    }
    /// py: line 632
    /// The order key that reads a result field of `outputs` directly, or a source field when the
    /// statement neither groups nor aggregates, or a value that rule 7 admits; it reads nothing
    /// when rule 7 or 7a refuses that result field; None for any other key (rule 8a).
    pub fn order(
        &self,
        item: &ProjectSQLOrderItem,
        outputs: &[Output],
        numbers: &mut IndexMap<i64, i64>,
    ) -> Raises<Option<Arc<DuckDBOrderKey>>> {
        let key = |(port, function, extra_fields): Value2, computed| {
            Arc::new(DuckDBOrderKey {
                field: port.map(|port| self.number(&port)),
                function,
                extra_fields,
                computed,
                descending: item.source.direction.value() == "desc",
                nulls_first: self.ast.get(item.source.item).null_order().is_first(),
            })
        };
        if let Some(value) = self.hidden.get(&item.source.item) {
            return Ok(self
                .calculation(self.expression(value), numbers)?
                .filter(|value| !data_column(&value.tag))
                .map(|value| key(Value2::default(), Some(DuckDBOrderValue::Hidden(value)))));
        }
        let root = self.roots.get(&item.expression);
        let r#use = root
            .and_then(|root| root.r#use.as_ref())
            .and_then(|r#use| self.uses.get(r#use));
        let ports = match (root, r#use) {
            _ if item.projected() => std::slice::from_ref(&item.value),
            (Some(root), Some(r#use))
                if Arc::ptr_eq(&item.value, &item.expression)
                    && root.operands.is_empty()
                    && r#use.requirement.is_none() =>
            {
                &r#use.ports
            }
            _ => return Ok(None),
        };
        let mut ends: Vec<&Arc<Ref>> = Vec::new();
        for r#ref in ports {
            let mut r#ref = r#ref;
            while let Some(port) = self.results.get(r#ref) {
                r#ref = &port.source;
            }
            ends.push(r#ref);
        }
        if ends.is_empty() || ends.iter().any(|end| !Arc::ptr_eq(end, ends[0])) {
            return Ok(None);
        }
        let owner = self.owners.get(ends[0]);
        for (position, (projection, port, selected)) in outputs.iter().enumerate() {
            if let Some(projection) = projection
                && Arc::ptr_eq(projection.r#ref(), ends[0])
            {
                if let Some(selected) = selected {
                    return Ok(Some(key(self.value(selected), None)));
                }
                let value = match port {
                    None => self.computed(Some(projection), &mut IndexMap::new())?,
                    Some(_) => None,
                };
                if port.as_ref().is_some_and(direct_data)
                    || value.as_ref().is_some_and(|value| data_column(&value.tag))
                {
                    return Ok(None);
                }
                return Ok(Some(key(
                    (port.clone(), None, Vec::new()),
                    value.map(|_| DuckDBOrderValue::Output(position)),
                )));
            }
            if let (Some(selected), Some(owner)) = (selected, owner)
                && selected.same(owner)
            {
                return Ok(Some(key(self.value(selected), None)));
            }
        }
        let port = if self.plan.aggregations.is_empty() && self.plan.distincts.is_empty() {
            self.stage(ends[0]).filter(|p| !direct_data(p))
        } else {
            None
        };
        Ok(port.map(|port| key((Some(port), None, Vec::new()), None)))
    }
    /// The most rows of each source that the statement reads a column of: the columns that it
    /// reads measure at most `INPUT_BYTES_CEILING`.
    pub(super) fn source_rows(&self) -> HashMap<Arc<Ref>, i128> {
        let statement = read_values(&self.plan);
        let mut rows = HashMap::new();
        for (_, source, ports) in self.chain.iter().flatten() {
            let read = ports.iter().filter(|p| statement.contains(p.r#ref()));
            let bits = read.map(|port| match _type_name(port).as_deref() {
                Some("Decimal") => 128,
                Some("Int" | "Float" | "Timestamp" | "Instant") => 64,
                _ => 1,
            });
            if let Some(bits) = bits.max() {
                let most = i128::from(INPUT_BYTES_CEILING) * 8 / bits;
                let entry = rows.entry(source.r#ref.clone()).or_insert(most);
                *entry = most.min(*entry);
            }
        }
        rows
    }
    /// The most rows of a JOIN, by those of its inputs: where the fields of one input hold a key
    /// of the result, no row of that input stands twice, and one more row can hold only NULLs of
    /// it. The route checks the declared keys; where it does not, DuckDB's own sum still fails
    /// instead of wrapping.
    pub(super) fn join_rows(
        &self,
        join: &ProjectSQLJoin,
        rows: &HashMap<Arc<Ref>, i128>,
    ) -> Option<i128> {
        let keys = join.properties.keys.iter();
        let strict: Vec<_> = keys
            .filter(|key| key.strength == ProjectRowUniquenessStrength::Strict)
            .collect();
        let bounds = [&join.inputs.0, &join.inputs.1].map(|input| {
            let input = self.inputs.get(input)?;
            let most = rows.get(input.producer.as_ref().or(input.predecessor.as_ref())?)?;
            let inside = |position: i64| {
                let output = usize::try_from(position)
                    .ok()
                    .and_then(|position| join.outputs.get(position));
                output
                    .and_then(|output| self.carried.get(output))
                    .is_some_and(|port| input.ports.contains(port))
            };
            let keyed = strict.iter().any(|key| {
                (key.determinants.iter())
                    .all(|class| class.members.iter().any(|m| inside(m.field_position)))
            });
            keyed.then(|| most.saturating_add(1))
        });
        bounds.into_iter().flatten().min()
    }

    /// py: line 669
    /// (function, first source port or None in count(), other argument ordinals) of an aggregate that rule 7a
    /// admits, else None.
    pub fn aggregate(
        &self,
        aggregate: &ProjectSQLAggregate,
    ) -> Option<(String, Option<Port>, Vec<i64>)> {
        let function = relations::aggregate_name(self.ast, aggregate);
        let reads: Vec<Option<Port>> = aggregate
            .arguments
            .iter()
            .map(|argument| self.direct(self.expression(argument)))
            .collect();
        let types: Vec<Option<String>> = reads
            .iter()
            .map(|read| read.as_ref().and_then(_type_name))
            .collect();
        let admitted = if function == "count_distinct" {
            !types.is_empty()
                && types
                    .iter()
                    .all(|tag| tag.as_deref().is_some_and(|name| TYPES.contains(&name)))
        } else {
            _AGGREGATES
                .iter()
                .find(|(name, _)| *name == function)
                .is_some_and(|(_, signatures)| {
                    signatures.iter().any(|signature| {
                        signature.len() == types.len()
                            && signature
                                .iter()
                                .zip(&types)
                                .all(|(want, got)| got.as_deref() == Some(*want))
                    })
                })
        };
        if !aggregate.order_by.is_empty() || !admitted {
            return None;
        }
        let logical = _logical(&aggregate.value_type)?;
        let expected = if matches!(function.as_str(), "min" | "max" | "sum") {
            types[0]
                .clone()
                .expect("an admitted signature names its types")
        } else if matches!(
            function.as_str(),
            "avg" | "variance" | "pvariance" | "stddev" | "pstdev"
        ) {
            "Float".to_owned()
        } else {
            "Int".to_owned()
        };
        if logical.0 != expected || (function == "count_distinct" && logical.1) {
            return None;
        }
        if function == "sum"
            && expected == "Decimal"
            && (logical.1 || !matches!(self.kind(reads[0].as_ref()?)?, FieldKind::Decimal(..)))
        {
            return None;
        }
        let extra = reads
            .iter()
            .skip(1)
            .map(|p| Some(self.number(p.as_ref()?)))
            .collect::<Option<_>>()?;
        Some((function, reads.into_iter().next().flatten(), extra))
    }
    /// py: line 696
    /// Each result field's (projection, source port, group key or aggregate): a direct read of
    /// a source field, through a group key when the statement aggregates, has its port; an
    /// aggregate call has its aggregate; any other value has neither (rule 7).
    pub fn outputs(&self) -> Vec<Output> {
        let plan = &self.plan;
        let mut projections: HashMap<&Arc<Ref>, Projection> = HashMap::new();
        for p in &plan.projections {
            projections.insert(&p.export, Projection::Row(p.clone()));
        }
        for p in &plan.aggregate_projections {
            projections.insert(&p.export, Projection::Aggregate(p.clone()));
        }
        let mut result = Vec::new();
        for export in &plan.exports {
            let projection = projections.get(&export.r#ref).cloned();
            let (mut port, mut owner) = (None, None);
            match &projection {
                Some(Projection::Row(projection)) => {
                    if plan.aggregations.is_empty()
                        && (projection.input_port.is_some() || !plan.joins.is_empty())
                    {
                        port = self.direct(self.expression(&projection.expression));
                    }
                }
                Some(Projection::Aggregate(projection))
                    if composition_fact(&projection.source).is_none() =>
                {
                    owner = self.owners.get(&projection.input).cloned();
                    if let Some(Owner::Key(key)) = &owner {
                        port = self.key(key);
                    }
                }
                _ => {}
            }
            result.push((projection, port, owner));
        }
        result
    }
    /// py: line 725
    /// The arithmetic of a result field that rule 7 admits: `+`, `-` or `*` of two `Int` or
    /// two `Float` operands, or a `Float` sign of one, each a direct read of a source field (of
    /// a group key when the statement aggregates), a literal or a parameter, one at least a
    /// read; else None.
    pub fn computed(
        &self,
        projection: Option<&Projection>,
        numbers: &mut IndexMap<i64, i64>,
    ) -> Raises<Option<Arc<DuckDBComputed>>> {
        match projection {
            Some(Projection::Row(projection)) => {
                self.calculation(self.expression(&projection.expression), numbers)
            }
            _ => Ok(None),
        }
    }
    fn calculation(
        &self,
        expression: &ProjectSQLExpression,
        numbers: &mut IndexMap<i64, i64>,
    ) -> Raises<Option<Arc<DuckDBComputed>>> {
        let scalar = !matches!(expression, E::ProjectSQLUnary(_) | E::ProjectSQLBinary(_));
        let signed = |node: &DuckDBComputed| {
            matches!(node.operator.as_str(), "positive" | "negate")
                && matches!(node.operands.as_slice(), [Term::DuckDBRead(_)])
        };
        let node = self.computation(expression, numbers)?;
        Ok(node.filter(|node| scalar || arithmetic_holds(node) || signed(node)))
    }
    /// `calculation`, also where the Decimal result has no type.
    fn computation(
        &self,
        expression: &ProjectSQLExpression,
        numbers: &mut IndexMap<i64, i64>,
    ) -> Raises<Option<Arc<DuckDBComputed>>> {
        if !matches!(expression, E::ProjectSQLUnary(_) | E::ProjectSQLBinary(_)) {
            return self.scalar(expression, numbers, !self.plan.aggregations.is_empty());
        }
        let operator = match expression {
            E::ProjectSQLBinary(b) => self.ast.get(b.expression).operator.clone(),
            E::ProjectSQLUnary(u) => self.ast.get(u.expression).operator.clone(),
            _ => unreachable!("_arithmetic reads only binary and unary operations"),
        };
        let tag = expression.value_type().resolved_type.name.clone();
        let mut operands = Vec::new();
        let mut decimal_inputs = Vec::new();
        let mut decimal = false;
        for reference in _arithmetic(self.ast, expression) {
            let Some((term, kind)) =
                self.typed_operand(&reference, numbers, !self.plan.aggregations.is_empty())?
            else {
                return Ok(None);
            };
            match (&kind, tag.as_str()) {
                (FieldKind::Decimal(p, s), "Decimal") => {
                    decimal = true;
                    decimal_inputs.push((*p, *s));
                }
                (FieldKind::Name(name), "Decimal") if name == "Int" => {
                    decimal_inputs.push(match &term {
                        Term::DuckDBLiteral(literal) if !self.declared_int(&reference) => {
                            written_digits(&literal.value)
                        }
                        _ => INT_DIGITS,
                    });
                }
                (FieldKind::Name(name), "Int" | "Float") if *name == tag => {}
                _ => return Ok(None),
            }
            operands.push(term);
        }
        if tag == "Decimal" && !decimal {
            return Ok(None);
        }
        let operator = match (tag.as_str(), operator.as_str(), operands.len()) {
            ("Int", "/", 2) => "//".to_owned(),
            ("Int", "+", 1) => "positive".to_owned(),
            ("Int", "-", 1) => "negate".to_owned(),
            _ => operator,
        };
        let node = DuckDBComputed {
            operator,
            operands,
            decimal_inputs,
            digits: None,
            tag,
        }
        .typed(&self.decimal_rules);
        Ok(Some(Arc::new(node)))
    }
    /// The read of an `Int` constant in a Decimal operation: it counts as any `Int` there.
    fn declared_int(&self, reference: &Ref) -> bool {
        self.expression(reference).value_type().digits.0 == Some(decimal_types::INT)
    }

    /// A single scalar operation. Only source fields (or selected group keys),
    /// typed constants and parameters can appear below it.
    fn scalar(
        &self,
        expression: &ProjectSQLExpression,
        numbers: &mut IndexMap<i64, i64>,
        grouped: bool,
    ) -> Raises<Option<Arc<DuckDBComputed>>> {
        let operator = match expression {
            E::ProjectSQLParameterRead(_) if !grouped => "parameter",
            E::ProjectSQLScalarCall(c) => c.callee_symbol.name.as_str(),
            E::ProjectSQLIsNull(n) if self.ast.get(n.expression).negated => "is_not_null",
            E::ProjectSQLIsNull(_) => "is_null",
            E::ProjectSQLCast(_) => "cast",
            E::ProjectSQLComparison(c) => self.ast.get(c.expression).operator.as_str(),
            E::ProjectSQLConditional(_) => "if",
            _ => return Ok(None),
        };
        // Comparisons and matches may leave nullability unknown. The
        // operands below establish it for these strict Boolean operations.
        let ty = expression.value_type();
        let tag = if (matches!(expression, E::ProjectSQLComparison(_)) || operator == "matches")
            && ty.kind == ValueTypeKind::Known
            && ty.resolved_type.kind == TypeKind::Builtin
            && ty.resolved_type.name == "Bool"
        {
            ty.resolved_type.name.clone()
        } else if let Some((name, _)) = _logical(ty) {
            name
        } else {
            return Ok(None);
        };
        let mut operands = Vec::new();
        let mut kinds = Vec::new();
        for reference in projection_inputs(self.ast, expression) {
            if self.is_clock(&reference) {
                operands.push(Term::StatementTime);
                kinds.push(Some(FieldKind::Name("Timestamp".to_owned())));
            } else if matches!(self.expression(&reference),E::ProjectSQLLiteral(l) if matches!(self.ast.get(l.expression).value,LiteralValue::None))
            {
                operands.push(Term::DuckDBLiteral(Arc::new(DuckDBLiteral {
                    value: PyValue::None,
                })));
                kinds.push(None);
            } else if let Some((term, kind)) = self.typed_operand(&reference, numbers, grouped)? {
                operands.push(term);
                kinds.push(Some(kind));
            } else {
                return Ok(None);
            }
        }
        // An Int literal that a Decimal branch holds is written as a Decimal. An Int constant
        // counts as any Int, which no branch of this form holds.
        if matches!(operator, "coalesce" | "nullif" | "if")
            && let Some(FieldKind::Decimal(p, s)) = kinds
                .iter()
                .flatten()
                .find(|k| matches!(k, FieldKind::Decimal(..)))
                .cloned()
        {
            let inputs = projection_inputs(self.ast, expression);
            let values = operands.iter_mut().zip(&mut kinds).zip(&inputs);
            for (at, ((term, kind), input)) in values.enumerate() {
                if let Term::DuckDBLiteral(literal) = &*term
                    && let PyValue::Int(value) = &literal.value
                    // DuckDB gives `nullif` the type of its first value, so a stage converts a
                    // literal of other digits there.
                    && (at > 0 || operator != "nullif" || written_digits(&literal.value) == (p, s))
                    && !self.declared_int(input)
                    && written_digits(&literal.value).0 <= p - s
                    && let text = value.decimal_unlimited()
                    && let digits = text.trim_start_matches('-')
                    && let Some(value) = PyDecimal::from_tuple(digits != text, digits, 0)
                {
                    *term = Term::DuckDBLiteral(Arc::new(DuckDBLiteral {
                        value: PyValue::Decimal(DecimalValue::Finite(value)),
                    }));
                    *kind = Some(FieldKind::Decimal(p, s));
                }
            }
        }
        let decimal_inputs = match (operator, kinds.first()) {
            ("round", Some(Some(FieldKind::Decimal(p, s)))) => vec![(*p, *s)],
            _ => Vec::new(),
        };
        let node = DuckDBComputed {
            operator: operator.to_owned(),
            operands,
            decimal_inputs,
            digits: None,
            tag,
        }
        .typed(&self.decimal_rules);
        Ok((node.is_scalar() && scalar_types(&node, &kinds)).then(|| Arc::new(node)))
    }

    fn typed_operand(
        &self,
        r#ref: &Ref,
        numbers: &mut IndexMap<i64, i64>,
        grouped: bool,
    ) -> Raises<Option<(Term, FieldKind)>> {
        let expression = self.expression(r#ref);
        let port = if !grouped {
            self.direct(expression)
        } else if let E::ProjectSQLResultReference(e) = expression
            && let Some(Owner::Key(key)) = self.owners.get(&e.port)
        {
            self.key(key)
        } else {
            None
        };
        if let Some(port) = port {
            let read = DuckDBRead {
                extra_fields: Vec::new(),
                field: Some(self.number(&port)),
                function: None,
            };
            return Ok(self
                .kind(&port)
                .map(|kind| (Term::DuckDBRead(Arc::new(read)), kind)));
        }
        Ok(self
            .constant(r#ref, numbers, None)?
            .map(|(node, kind)| (constant_term(node), kind)))
    }
    fn uuid_null_test(&self, expression: &ProjectSQLExpression) -> bool {
        matches!(expression, E::ProjectSQLIsNull(test)
            if matches!(self.expression(&test.value), E::ProjectSQLParameterRead(r)
                if r.parameter.tag == "UUID"))
    }
    /// py: line 774
    /// (source port, aggregate function) of a group key or of an aggregate that rule 7a
    /// admits.
    pub fn value(&self, owner: &Owner) -> Value2 {
        match owner {
            Owner::Key(key) => (self.key(key), None, Vec::new()),
            Owner::Aggregate(aggregate) => match self.aggregate(aggregate) {
                Some((function, port, extra)) => (port, Some(function), extra),
                None => (None, None, Vec::new()),
            },
        }
    }

    fn is_clock(&self, reference: &Ref) -> bool {
        matches!(self.expression(reference), E::ProjectSQLScalarCall(c)
            if c.callee_symbol.name == "now" && c.arguments.is_empty())
    }

    fn comparison_clock(&self, reference: &Ref) -> Option<(Term, FieldKind)> {
        if self.is_clock(reference) {
            return Some((Term::StatementTime, FieldKind::Name("Timestamp".to_owned())));
        }
        let expr = self.expression(reference);
        if matches!(expr, E::ProjectSQLScalarCall(c) if c.callee_symbol.name == "date_of")
            && let [value] = _operands(self.ast, expr).as_slice()
            && self.is_clock(value)
        {
            return Some((Term::StatementDate, FieldKind::Name("Date".to_owned())));
        }
        None
    }

    /// py: line 782
    /// The SQL predicate of a `where` (`selected` None) or of a `having` over the `selected`
    /// group keys and aggregates, else None (rule 8). Each parameter's placeholder is numbered
    /// at its first read, in SQL order, into `numbers` (parameter ordinal to placeholder).
    pub fn predicate(
        &self,
        r#ref: &Ref,
        selected: Option<&[Owner]>,
        numbers: &mut IndexMap<i64, i64>,
    ) -> Raises<Option<Predicate>> {
        let expression = self.expression(r#ref);
        let operands = _operands(self.ast, expression);
        match expression {
            E::ProjectSQLComparison(c) => {
                let operator = &self.ast.get(c.expression).operator;
                if selected.is_none() && matches!(operator.as_str(), "like" | "not like") {
                    return Ok(self
                        .scalar(expression, numbers, false)?
                        .map(Predicate::Scalar));
                }
                let Some(sql) = OPERATORS
                    .iter()
                    .find(|(k, _)| k == operator)
                    .map(|(_, v)| *v)
                else {
                    return Ok(None);
                };
                let reads: Vec<_> = operands
                    .iter()
                    .map(|operand| self.read(operand, selected))
                    .collect();
                let found: Vec<&FieldKind> = reads.iter().flatten().map(|(_, kind)| kind).collect();
                let [against, ..] = found[..] else {
                    return Ok(None);
                };
                // (node, kind) of each side, in SQL order.
                let mut sides = Vec::new();
                for (operand, read) in operands.iter().zip(&reads) {
                    sides.push(match read {
                        Some((read, kind)) => Some((Term::DuckDBRead(read.clone()), kind.clone())),
                        None if selected.is_none()
                            && matches!(self.expression(operand), E::ProjectSQLScalarCall(_)) =>
                        {
                            self.comparison_clock(operand)
                        }
                        None => self
                            .constant(operand, numbers, Some(against))?
                            .map(|(node, kind)| (constant_term(node), kind)),
                    });
                }
                let [Some(left), Some(right)] = &sides[..] else {
                    return Ok(None);
                };
                if !comparable(&left.1, &right.1, &mut (0, 0)) {
                    return Ok(None);
                }
                if let FieldKind::Name(name) = &left.1
                    && (name == "Json"
                        || data_column(name) && !matches!(operator.as_str(), "==" | "!="))
                {
                    return Ok(None);
                }
                Ok(Some(Predicate::DuckDBComparison(Arc::new(
                    DuckDBComparison {
                        left: left.0.clone(),
                        operator: sql.to_owned(),
                        right: right.0.clone(),
                    },
                ))))
            }
            E::ProjectSQLIsNull(n) => {
                if selected.is_none() && self.uuid_null_test(expression) {
                    return Ok(self
                        .scalar(expression, numbers, false)?
                        .map(Predicate::Scalar));
                }
                let negated = self.ast.get(n.expression).negated;
                Ok(self.read(&operands[0], selected).map(|(read, _)| {
                    Predicate::DuckDBNullTest(Arc::new(DuckDBNullTest { read, negated }))
                }))
            }
            E::ProjectSQLBetween(_) | E::ProjectSQLMembership(_) => {
                let Some((read, kind)) = self.read(&operands[0], selected) else {
                    return Ok(None);
                };
                if matches!(&kind, FieldKind::Name(name) if data_column(name)) {
                    return Ok(None);
                }
                let test = match expression {
                    E::ProjectSQLBetween(_) => Test::Between,
                    E::ProjectSQLMembership(m) if self.ast.get(m.expression).negated => Test::NotIn,
                    _ => Test::In,
                };
                let mut options = Vec::new();
                // A common Decimal carrier must fit all operands together.
                let mut width = (0, 0);
                for operand in &operands[1..] {
                    if matches!(self.expression(operand), E::ProjectSQLLiteral(l) if matches!(self.ast.get(l.expression).value, LiteralValue::None))
                    {
                        options.push(None);
                        continue;
                    }
                    let (term, ty) = if let Some((r, tag)) = self.read(operand, selected) {
                        (Term::DuckDBRead(r), tag)
                    } else if let Some((c, tag)) = self.constant(operand, numbers, Some(&kind))? {
                        (constant_term(c), tag)
                    } else {
                        return Ok(None);
                    };
                    if let Term::DuckDBLiteral(l) = &term
                        && let PyValue::Decimal(value) = &l.value
                    {
                        let (p, s) = literal_decimal(value);
                        width = (width.0.max(p - s), width.1.max(s));
                    }
                    if !comparable(&kind, &ty, &mut width) {
                        return Ok(None);
                    }
                    options.push(Some(term));
                }
                if !options.is_empty() && options.iter().all(Option::is_none) {
                    return Ok(None);
                }
                Ok(Some(Predicate::FieldTest {
                    test,
                    read,
                    options,
                }))
            }
            E::ProjectSQLScalarCall(_) => {
                if selected.is_some() {
                    return Ok(None);
                }
                Ok(self
                    .scalar(expression, numbers, false)?
                    .filter(|n| n.tag == "Bool")
                    .map(Predicate::Scalar))
            }
            _ if operands.is_empty() => Ok(self.read(r#ref, selected).and_then(|(read, kind)| {
                (kind == FieldKind::Name("Bool".to_owned())).then(|| Predicate::FieldTest {
                    test: Test::Boolean,
                    read,
                    options: Vec::new(),
                })
            })),
            _ => {
                let mut nodes = Vec::new();
                for operand in &operands {
                    nodes.push(self.predicate(operand, selected, numbers)?);
                }
                if nodes.iter().any(Option::is_none) {
                    return Ok(None);
                }
                let operator = match expression {
                    E::ProjectSQLBinary(b) => &self.ast.get(b.expression).operator,
                    E::ProjectSQLUnary(u) => &self.ast.get(u.expression).operator,
                    _ => unreachable!("_operands reads and, or and not"),
                };
                Ok(Some(Predicate::DuckDBLogic(Arc::new(DuckDBLogic {
                    operator: operator.to_uppercase(),
                    operands: nodes.into_iter().flatten().collect(),
                }))))
            }
        }
    }
    /// py: line 821
    /// (read, kind) of a direct read of a source field in a `where`, or of a selected output of
    /// the tier 1 types in a `having`.
    pub fn read(
        &self,
        r#ref: &Ref,
        selected: Option<&[Owner]>,
    ) -> Option<(Arc<DuckDBRead>, FieldKind)> {
        let expression = self.expression(r#ref);
        let Some(selected) = selected else {
            let port = self.direct(expression)?;
            let tag = self.kind(&port)?;
            let read = DuckDBRead {
                extra_fields: Vec::new(),
                field: Some(self.number(&port)),
                function: None,
            };
            return Some((Arc::new(read), tag));
        };
        let E::ProjectSQLResultReference(expression) = expression else {
            return None;
        };
        let owner = self.owners.get(&expression.port)?;
        let logical = _logical(&expression.value_type)?;
        if !selected.iter().any(|item| owner.same(item))
            || !HAVING_TYPES.contains(&logical.0.as_str())
        {
            return None;
        }
        let (port, function, extra_fields) = self.value(owner);
        let field = port.map(|port| self.number(&port));
        Some((
            Arc::new(DuckDBRead {
                field,
                function,
                extra_fields,
            }),
            FieldKind::Name(logical.0),
        ))
    }
    /// py: line 847
    /// (node, kind) of a literal, a signed number literal or a parameter read of an admitted
    /// type, compared with a read of kind `against`: a `Date`, `Timestamp` or `UUID` read takes a
    /// `Text` literal that spells one, and a `Decimal` read a number literal, as the
    /// exact decimal it writes, whose cast fits with it in MAX_PRECISION digits.
    pub fn constant(
        &self,
        r#ref: &Ref,
        numbers: &mut IndexMap<i64, i64>,
        against: Option<&FieldKind>,
    ) -> Raises<Option<(Constant, FieldKind)>> {
        let mut expression = self.expression(r#ref);
        if let E::ProjectSQLParameterRead(read) = expression {
            return Ok(placeholder(&read.parameter, numbers).map(|node| {
                let kind = match node.decimal {
                    None => FieldKind::Name(node.tag.clone()),
                    Some((precision, scale)) => FieldKind::Decimal(precision, scale),
                };
                (Constant::DuckDBParameter(Arc::new(node)), kind)
            }));
        }
        let logical = _logical(expression.value_type());
        let signed = matches!(expression, E::ProjectSQLUnary(u) if self.ast.get(u.expression).operator == "-");
        if let (true, E::ProjectSQLUnary(u)) = (signed, expression) {
            expression = self.expression(&u.operand);
        }
        let (E::ProjectSQLLiteral(literal), Some(logical)) = (expression, logical) else {
            return Ok(None);
        };
        let tag = logical.0.as_str();
        let value = &self.ast.get(literal.expression).value.typed(tag);
        if logical.1
            || !TYPES.contains(&tag)
            || _logical(&literal.value_type).as_ref() != Some(&logical)
        {
            return Ok(None);
        }
        let Some((_, python_type)) = _VALUES.iter().find(|(k, _)| *k == tag) else {
            return Err(Raised::new("KeyError", &format!("'{tag}'")));
        };
        if literal_type(value) != *python_type
            || (signed && !matches!(tag, "Int" | "Float" | "Decimal"))
        {
            return Ok(None);
        }
        match against {
            Some(FieldKind::Name(against))
                if matches!(against.as_str(), "Date" | "Timestamp" | "UUID") && tag == "Text" =>
            {
                let LiteralValue::Str(text) = value else {
                    unreachable!("a Text literal holds a str")
                };
                let spelled = match against.as_str() {
                    "UUID" => uuid(text).map(PyValue::Uuid),
                    _ => _temporal(against, text).map(|value| py_value(&value)),
                };
                return Ok(spelled.map(|value| {
                    let literal = DuckDBLiteral { value };
                    (
                        Constant::DuckDBLiteral(Arc::new(literal)),
                        FieldKind::Name(against.clone()),
                    )
                }));
            }
            Some(decimal @ FieldKind::Decimal(precision, scale))
                if matches!(tag, "Int" | "Decimal") =>
            {
                let Some(mut value) = self.digits(literal) else {
                    return Ok(None);
                };
                // copy_negate is exact; `-` rounds to the context's 28 digits.
                if signed {
                    value = copy_negate(&value);
                }
                let value = DecimalValue::Finite(value);
                let (digits, exponent) = literal_decimal(&value);
                let whole = (precision - scale).max(digits - exponent);
                if whole + (*scale).max(exponent) > MAX_PRECISION {
                    return Ok(None);
                }
                let literal = DuckDBLiteral {
                    value: PyValue::Decimal(value),
                };
                return Ok(Some((
                    Constant::DuckDBLiteral(Arc::new(literal)),
                    decimal.clone(),
                )));
            }
            _ => {}
        }
        let value = if signed {
            negated(value)
        } else {
            py_value(value)
        };
        // A Text literal that holds NUL is rule 8b's alone.
        if tag != "Text" && !literal_holds(&value) {
            return Ok(None);
        }
        let kind = match &value {
            PyValue::Decimal(value) => {
                let (precision, scale) = literal_decimal(value);
                FieldKind::Decimal(precision, scale)
            }
            _ => FieldKind::Name(tag.to_owned()),
        };
        let literal = DuckDBLiteral { value };
        Ok(Some((Constant::DuckDBLiteral(Arc::new(literal)), kind)))
    }
    /// py: line 903
    /// The exact decimal number that an `Int` or `Decimal` literal writes.
    pub fn digits(&self, literal: &ProjectSQLLiteral) -> Option<PyDecimal> {
        match &self.ast.get(literal.expression).value {
            LiteralValue::Int(int) => {
                let text = int.decimal_unlimited();
                let (negative, digits) = match text.strip_prefix('-') {
                    Some(digits) => (true, digits),
                    None => (false, text.as_str()),
                };
                PyDecimal::from_tuple(negative, digits, 0)
            }
            LiteralValue::Decimal(number) => Some((**number).clone()),
            _ => None,
        }
    }
    /// py: line 928
    /// The admitted value, with its expression, of each result field and of each order key that
    /// has one.
    fn calculations(&self) -> Raises<Vec<(&ProjectSQLExpression, Arc<DuckDBComputed>)>> {
        let mut roots = Vec::new();
        for (projection, port, owner) in self.outputs() {
            if let (Some(Projection::Row(projection)), None, None) = (projection, port, owner) {
                roots.push(self.expression(&projection.expression));
            }
        }
        for item in &self.plan.order_items {
            roots.extend(
                self.hidden
                    .get(&item.source.item)
                    .map(|r| self.expression(r)),
            );
        }
        let mut result = Vec::new();
        for root in roots {
            result.extend(
                self.calculation(root, &mut IndexMap::new())?
                    .map(|value| (root, value)),
            );
        }
        Ok(result)
    }
    pub fn computations(&self) -> Raises<Vec<Arc<DuckDBComputed>>> {
        Ok((self.calculations()?.into_iter())
            .map(|(_, value)| value)
            .collect())
    }
    /// py: line 937
    /// Rule 16's nodes of a predicate, as `predicate` builds them.
    pub fn size(&self, r#ref: &Ref) -> i64 {
        let expression = self.expression(r#ref);
        1 + _operands(self.ast, expression)
            .iter()
            .map(|operand| self.size(operand))
            .sum::<i64>()
    }
    /// py: line 942
    /// Rule 16: the nodes of the SQL AST that the plan admits.
    pub fn nodes(&self) -> Raises<i64> {
        let plan = &self.plan;
        let arguments = self
            .outputs()
            .iter()
            .map(|(_, _, owner)| match owner {
                Some(Owner::Aggregate(aggregate)) => aggregate.arguments.len() as i64,
                _ => 0,
            })
            .sum::<i64>()
            + self
                .computations()?
                .iter()
                .map(|node| node.operands.len() as i64)
                .sum::<i64>();
        Ok(plan.distincts.len() as i64
            + node_count(
                plan.exports.len() as i64,
                arguments,
                plan.group_keys.len() as i64,
                plan.filters.iter().map(|f| self.size(&f.predicate)).sum(),
                plan.order_items.len() as i64,
                plan.result_limits.len() as i64,
                plan.joins
                    .iter()
                    .map(|j| {
                        let mut count = 2 + j.on.as_ref().map_or(0, |on| self.size(on));
                        if self.ast.get(j.source.source.r#use.clause).asof
                            && let Some(latest) = self.on(j).and_then(|e| e.latest)
                            && let E::ProjectSQLAny(a) = self.expression(&latest)
                        {
                            count += self.size(&a.predicate);
                        }
                        count
                    })
                    .sum(),
            ))
    }
}

/// A Python exception a function of this module raises (its class and `str`).
pub type Raises<T> = Result<T, Raised>;

/// First port, aggregate function and any further argument ordinals.
pub type Value2 = (Option<Port>, Option<String>, Vec<i64>);

/// A result field's (projection, source port, group key or aggregate).
pub type Output = (Option<Projection>, Option<Port>, Option<Owner>);

/// A result field's projection: a row projection or an aggregate projection.
#[derive(Clone)]
pub enum Projection {
    Row(Arc<ProjectSQLProjection>),
    Aggregate(Arc<ProjectSQLAggregateProjection>),
}
impl Projection {
    /// `projection.ref`.
    pub fn r#ref(&self) -> &Arc<Ref> {
        match self {
            Self::Row(p) => &p.r#ref,
            Self::Aggregate(p) => &p.r#ref,
        }
    }
}

impl Owner {
    /// Python `is`.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Key(a), Self::Key(b)) => Arc::ptr_eq(a, b),
            (Self::Aggregate(a), Self::Aggregate(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    /// `owner.ref`.
    pub fn r#ref(&self) -> &Arc<Ref> {
        match self {
            Self::Key(key) => &key.r#ref,
            Self::Aggregate(aggregate) => &aggregate.r#ref,
        }
    }
}

fn constant_term(node: Constant) -> Term {
    match node {
        Constant::DuckDBLiteral(literal) => Term::DuckDBLiteral(literal),
        Constant::DuckDBParameter(parameter) => Term::DuckDBParameter(parameter),
    }
}

/// `type(value).__name__` of a literal's value.
fn literal_type(value: &LiteralValue) -> &'static str {
    match value {
        LiteralValue::None => "NoneType",
        LiteralValue::Bool(_) => "bool",
        LiteralValue::Int(_) => "int",
        LiteralValue::Float(_) => "float",
        LiteralValue::Decimal(_) => "Decimal",
        LiteralValue::Str(_) => "str",
        LiteralValue::Date(_) => "date",
        LiteralValue::DateTime(_) => "datetime",
    }
}

/// A source literal's value as the SQL layer holds it.
fn py_value(value: &LiteralValue) -> PyValue {
    let date = |d: &pietto_ast::ast_nodes::Date| Date {
        year: i32::from(d.year),
        month: u32::from(d.month),
        day: u32::from(d.day),
    };
    match value {
        LiteralValue::None => PyValue::None,
        LiteralValue::Bool(flag) => PyValue::Bool(*flag),
        LiteralValue::Int(int) => PyValue::Int(int.clone()),
        LiteralValue::Float(float) => PyValue::Float(*float),
        LiteralValue::Decimal(number) => PyValue::Decimal(DecimalValue::Finite((**number).clone())),
        LiteralValue::Str(text) => PyValue::Str(PyStr::from(text)),
        LiteralValue::Date(d) => PyValue::Date(date(d)),
        LiteralValue::DateTime(t) => PyValue::Datetime(Datetime {
            date: date(&t.date),
            hour: u32::from(t.hour),
            minute: u32::from(t.minute),
            second: u32::from(t.second),
            microsecond: t.microsecond,
            utcoffset: None,
        }),
    }
}

/// `-value` of an `Int`, `Float` or `Decimal` literal's value.
fn negated(value: &LiteralValue) -> PyValue {
    match value {
        LiteralValue::Int(int) => {
            let text = int.decimal_unlimited();
            let int = match text.strip_prefix('-') {
                Some(digits) => PyInt::from_decimal(false, digits),
                None => PyInt::from_decimal(true, &text),
            };
            PyValue::Int(int.expect("decimal digits"))
        }
        LiteralValue::Float(float) => PyValue::Float(-float),
        LiteralValue::Decimal(number) => {
            PyValue::Decimal(DecimalValue::Finite((**number).negated()))
        }
        _ => unreachable!("only number literals take a sign"),
    }
}

/// `Decimal.copy_negate()`.
fn copy_negate(value: &PyDecimal) -> PyDecimal {
    let (sign, digits, exponent) = value.as_tuple();
    let digits: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
    PyDecimal::from_tuple(sign == 0, &digits, exponent).expect("decimal digits")
}

/// The key of a rule: its number in tenths.
pub(super) fn rule_key(rule: f64) -> u32 {
    (rule * 10.0).round() as u32
}

/// py: `_project/project_duckdb_emission.py:961`
/// Rules 1-29, with 3a, 7a, 7b, 8a and 8b keyed 3.1, 7.1, 7.2, 8.1 and 8.2: at most one
/// blocker per rule, at its first failing site. Keys are tenths of a rule (7.1 is 71).
pub struct _Rules<'a> {
    pub ast: &'a Ast,
    pub found: IndexMap<u32, Arc<Blocker>>,
    pub checked: Arc<ProjectSQLPlanVerification>,
    pub contract: Arc<DuckDBContract>,
    pub statement: Option<Span>,
    pub plan: Option<Arc<ProjectSQLPlan>>,
    pub values: Option<_Values<'a>>,
    pub reads: Vec<Arc<ProjectSQLParameterRead>>,
    pub ordered: Vec<Arc<ProjectSQLSourceBinding>>,
    pub limits: ResourceLimits,
    pub source_map: Option<Arc<ProjectSQLSourceMap>>,
    pub assessment: Option<Arc<ProjectSQLTargetAssessmentVerification>>,
    stages: Option<Arc<DuckDBStages>>,
}

impl<'a> _Rules<'a> {
    /// py: line 965
    pub fn new(
        ast: &'a Ast,
        checked: &Arc<ProjectSQLPlanVerification>,
        contract: &Arc<DuckDBContract>,
        policy: ProjectSQLLiteralPolicy,
        rewrites: bool,
        early: bool,
    ) -> Raises<Self> {
        let mut rules = Self::bare(ast, checked, contract);
        let premises = &contract.premises;
        if let Some(premise) = conflicts(premises).first() {
            let subject = BlockerSubject::Premise(premise.clone());
            rules.fail(1.0, "PIE-B1005", "declared_scope_conflict", subject, None);
        }
        if contract.release != RELEASE {
            let detail = "target_release_mismatch";
            rules.fail(2.0, "PIE-B1003", detail, BlockerSubject::Other, None);
        }
        if policy.value() != "preserve_literals" {
            let detail = "literal_policy_not_admitted";
            rules.fail_at(3.0, "PIE-B1003", detail);
        }
        if rewrites {
            let detail = "rewrite_rules_not_admitted";
            rules.fail_at(3.1, "PIE-B1003", detail);
        }
        for premise in premises {
            if NOT_ADMITTED.contains(&premise.key.as_str()) {
                let subject = BlockerSubject::Premise(premise.clone());
                rules.fail(4.0, "PIE-B1003", "premise_not_admitted", subject, None);
            }
        }
        let plan = match &checked.plan {
            PlanOrUnavailable::ProjectSQLPlan(plan) => plan.clone(),
            PlanOrUnavailable::ProjectSQLPlanUnavailable(unavailable) => {
                let location = match unavailable.blockers.first() {
                    None => rules.statement.clone(),
                    Some(first) => first
                        .site
                        .as_ref()
                        .and_then(|site| blocked_stage_span(ast, site))
                        .or_else(|| ast.node(owner_definition(&first.owner)).span().cloned()),
                };
                let detail = unplanned_detail(unavailable.blockers.first().map(|b| b.kind));
                rules.fail(5.0, "PIE-B1003", detail, BlockerSubject::Other, location);
                return Ok(rules);
            }
        };
        rules.values = Some(_Values::new(ast, &plan, early));
        rules.reads = plan
            .expressions
            .iter()
            .filter_map(|e| match e {
                E::ProjectSQLParameterRead(read) => Some(read.clone()),
                _ => None,
            })
            .collect();
        rules.plan = Some(plan);
        let (built, settled, named) = relations::build(rules.values(), contract);
        let built = if settled && !matches!(built, Err(None)) {
            built
        } else {
            // A single query that one stage writes keeps its one-stage SQL.
            let found = rules.found.len();
            rules.shape();
            rules.projections()?;
            let mut built = built;
            let mut named = named;
            if rules.found.len() == found {
                built = Err(None);
            } else if !rules.values().staged {
                // Stages number the fields of a JOIN by relation.
                let values = _Values::numbered(ast, rules.plan(), true, early);
                (built, _, _) = relations::build(&values, contract);
                named = false;
                if built.is_ok() {
                    rules.values = Some(values);
                }
            }
            if let Err(Some(refusal)) = &built
                && !named
                && rules.found.keys().skip(found).min() == Some(&rule_key(refusal.rule))
            {
                built = Err(None);
            }
            if !matches!(built, Err(None)) {
                rules.found.truncate(found);
            }
            built
        };
        match &built {
            // A refused stage names its own node; the one-stage rules would blame
            // the stages around it.
            Err(Some(r)) if r.rule == 16.0 => rules.fail_at(16.0, "PIE-B1007", r.detail),
            Err(Some(r)) => {
                let subject = rule_subject(&r.subject);
                rules.fail(r.rule, r.code, r.detail, subject, r.location.clone());
                let blocker = (rules.found.get_mut(&rule_key(r.rule))).and_then(Arc::get_mut);
                if let (Some(blocker), Some(way)) = (blocker, &r.way)
                    && blocker.detail == r.detail
                {
                    blocker.suggestion = Some(way.clone());
                }
            }
            _ => {}
        }
        if !matches!(built, Err(None)) {
            rules.ordered = rules.plan().sources.clone();
            rules.ordered.sort_by_key(|s| declaration_key(ast, s));
        }
        let staged = !matches!(built, Err(None));
        rules.stages = built.ok();
        rules.parameters(staged)?;
        rules.environment()?;
        rules.evidence()?;
        for source in rules.ordered.clone() {
            rules.source(&source)?;
        }
        Ok(rules)
    }
    fn bare(
        ast: &'a Ast,
        checked: &Arc<ProjectSQLPlanVerification>,
        contract: &Arc<DuckDBContract>,
    ) -> Self {
        let statement = ast
            .node(occ_def_raw(&checked.selected_owner.definition))
            .span()
            .cloned();
        Self {
            ast,
            found: IndexMap::new(),
            checked: checked.clone(),
            contract: contract.clone(),
            statement,
            plan: None,
            values: None,
            reads: Vec::new(),
            ordered: Vec::new(),
            limits: ResourceLimits::route(COLUMNS, MAX_PARAMETERS).bound(&contract.premises),
            source_map: None,
            assessment: None,
            stages: None,
        }
    }
    /// Whether rules 5 to 8b admit an artifact's statement in one stage, as `new` asks them.
    fn one_stage(
        ast: &'a Ast,
        artifact: &DuckDBArtifact,
        plan: &Arc<ProjectSQLPlan>,
    ) -> Raises<bool> {
        let mut rules = Self::bare(ast, &artifact.checked, &artifact.contract);
        rules.values = Some(_Values::new(ast, plan, artifact.ast.early));
        rules.plan = Some(plan.clone());
        rules.shape();
        rules.projections()?;
        Ok(rules.found.is_empty())
    }
    fn plan(&self) -> &Arc<ProjectSQLPlan> {
        self.plan.as_ref().expect("a verified plan")
    }
    fn values(&self) -> &_Values<'a> {
        self.values.as_ref().expect("a verified plan")
    }
    /// py: line 1005
    pub fn fail(
        &mut self,
        rule: f64,
        code: &str,
        detail: &str,
        subject: BlockerSubject,
        location: Option<Span>,
    ) {
        self.fail_related(rule, code, detail, subject, location, Vec::new());
    }
    /// `fail(..., at=True)`: at the statement, of no subject.
    fn fail_at(&mut self, rule: f64, code: &str, detail: &str) {
        let location = self.statement.clone();
        self.fail(rule, code, detail, BlockerSubject::Other, location);
    }
    fn fail_related(
        &mut self,
        rule: f64,
        code: &str,
        detail: &str,
        subject: BlockerSubject,
        location: Option<Span>,
        related: Vec<Option<Span>>,
    ) {
        self.found.entry(rule_key(rule)).or_insert_with(|| {
            let mut blocker = Blocker::new(code, detail, subject, location);
            blocker.related = related;
            Arc::new(blocker)
        });
    }
    /// py: line 1021
    pub fn blockers(&self) -> Vec<Arc<Blocker>> {
        let mut keys: Vec<&u32> = self.found.keys().collect();
        keys.sort();
        keys.into_iter()
            .map(|key| self.found[key].clone())
            .collect()
    }
    /// py: line 1024
    pub fn shape(&mut self) {
        let (ast, plan) = (self.ast, self.plan().clone());
        let values = self.values();
        let named: Vec<_> = plan
            .bindings
            .definitions
            .iter()
            .filter(|d| !is_source_definition(d))
            .collect();
        let operators: Vec<Vec<&str>> = plan
            .blocks
            .iter()
            .map(|block| block.operators.iter().map(operator_kind).collect())
            .collect();
        let results: Vec<&str> = std::iter::repeat_n("relation_ordering", plan.orders.len())
            .chain(std::iter::repeat_n("limit", plan.result_limits.len()))
            .collect();
        let refused: Vec<bool> = plan.joins.iter().map(|j| values.on(j).is_none()).collect();
        let shaped = if plan.joins.is_empty() {
            _SHAPES.iter().any(|shape| {
                shape.len() == operators.len()
                    && shape.iter().zip(&operators).all(|(a, b)| a[..] == b[..])
            })
        } else {
            _JOINED_SHAPES.contains(&operators)
        };
        let filters = operators
            .iter()
            .flatten()
            .filter(|o| _FILTERS.contains(o))
            .count();
        let boundaries: Vec<&str> = plan
            .result_boundaries
            .iter()
            .map(|b| b.kind.value())
            .collect();
        if !(named.len() == 1
            && values
                .chain
                .as_ref()
                .is_some_and(|chain| plan.input_uses.len() == chain.len())
            && shaped
            && plan.filters.len() == filters
            && _RESULTS.contains(&&results[..])
            && plan.distincts.len() <= 1
            && boundaries
                .iter()
                .copied()
                .eq(std::iter::repeat_n("distinct", plan.distincts.len()).chain(results))
            && !refused.iter().any(|no| *no)
            && plan.expression_block_uses.len()
                == plan
                    .joins
                    .iter()
                    .filter(|j| ast.get(j.source.source.r#use.clause).asof)
                    .count()
            && empty_parts(&plan))
        {
            let owner = &self.checked.selected_owner;
            let mut clauses: Vec<NodeId> = Vec::new();
            let query = query_parts(ast, &owner.definition);
            if let Some(parts) = &query {
                // An expression that reads a relation, such as an `any(...)` after the JOINs, is
                // a stage at itself.
                let reads = plan
                    .expression_block_uses
                    .iter()
                    .map(|u| &u.edge.r#use.evidence.read)
                    .filter(|read| Arc::ptr_eq(&read.owner, owner))
                    .map(|read| relation_read_raw(&read.expression));
                let mut joins: Vec<NodeId> = parts.join_clauses.iter().map(|j| j.raw()).collect();
                // A JOIN that the plan admits is no site; the plan's JOINs are the authored ones,
                // in order.
                if joins.len() == refused.len() && values.chain.is_some() {
                    joins = joins
                        .into_iter()
                        .zip(&refused)
                        .filter(|(_, no)| **no)
                        .map(|(j, _)| j)
                        .collect();
                }
                clauses.extend(parts.let_clause);
                clauses.extend(parts.qualify_clause);
                clauses.extend(joins);
                clauses.extend(parts.join_filters.iter().copied());
                clauses.extend(reads);
                clauses.extend(parts.named_windows.iter().copied());
                clauses.extend(parts.naming_declarations.iter().copied());
            }
            let spans: Vec<Span> = clauses
                .iter()
                .filter_map(|c| ast.node(*c).span().cloned())
                .collect();
            let site = match (spans.is_empty(), &query) {
                (false, _) => min_span(spans),
                (true, Some(parts)) if named.len() != 1 => {
                    ast.node(parts.from_clause).span().cloned()
                }
                _ => self.statement.clone(),
            };
            let detail = "query_shape_not_admitted";
            self.fail(5.0, "PIE-B1003", detail, BlockerSubject::Other, site);
        }
        let mut ordered = plan.sources.clone();
        ordered.sort_by_key(|s| declaration_key(ast, s));
        self.ordered = ordered;
        if self.ordered.is_empty() {
            self.fail_at(6.0, "PIE-B1003", "source_count_not_admitted");
        }
    }
    /// py: line 1092
    pub fn projections(&mut self) -> Raises<()> {
        let (ast, plan) = (self.ast, self.plan().clone());
        let values = self.values();
        let outputs = values.outputs();
        let mut failures: Vec<(f64, &str, BlockerSubject, Option<Span>)> = Vec::new();
        for (export, (projection, port, owner)) in plan.exports.iter().zip(&outputs) {
            // An output that is only None, which nothing but a set operation reads.
            if let Some(Projection::Row(row)) = projection
                && matches!(values.expression(&row.expression), E::ProjectSQLLiteral(literal)
                    if matches!(ast.get(literal.expression).value, LiteralValue::None))
            {
                continue;
            }
            let node = if port.is_some() || owner.is_some() {
                None
            } else {
                values.computed(projection.as_ref(), &mut IndexMap::new())?
            };
            let too_fine = if let (None, None, None, Some(Projection::Row(row))) =
                (&node, port, owner, projection)
            {
                let expression = values.expression(&row.expression);
                (values.computation(expression, &mut IndexMap::new())?).is_some_and(|node| {
                    matches!(node.operator.as_str(), "+" | "-" | "*")
                        && node.decimal_inputs.len() == 2
                        && node.digits.is_none()
                })
            } else {
                false
            };
            let (subject, location) = match projection {
                None => (&export.r#ref, self.statement.clone()),
                Some(Projection::Row(p)) => (&p.r#ref, projection_site_span(ast, &p.site)),
                Some(Projection::Aggregate(p)) => {
                    (&p.r#ref, Some(ast.get(p.semantic.item).span.clone()))
                }
            };
            if (!plan.distincts.is_empty()
                && (port.as_ref().is_some_and(direct_data)
                    || node.as_ref().is_some_and(|v| data_column(&v.tag))))
                || (port.is_none() && !matches!(owner, Some(Owner::Aggregate(_))) && node.is_none())
            {
                let (rule, detail) = if too_fine {
                    (relations::TOO_FINE, "decimal_scale_limit_exceeded")
                } else {
                    (7.0, "select_expression_not_admitted")
                };
                failures.push((rule, detail, rule_subject(subject), location));
            }
        }
        let mut aggregates = plan.aggregates.clone();
        aggregates.sort_by_key(|a| span_key(&self.aggregate_site(a)));
        for aggregate in &aggregates {
            if values.aggregate(aggregate).is_none() {
                let site = self.aggregate_site(aggregate);
                let detail = "aggregate_not_admitted";
                failures.push((7.1, detail, rule_subject(&aggregate.r#ref), site));
            }
        }
        let mut keys = plan.group_keys.clone();
        keys.sort_by_key(|k| span_key(&self.key_site(k)));
        for key in &keys {
            if values.key(key).is_none() {
                let site = self.key_site(key);
                let detail = "group_key_not_admitted";
                failures.push((7.2, detail, rule_subject(&key.r#ref), site));
            }
        }
        let selected: Vec<Owner> = outputs.iter().filter_map(|(_, _, o)| o.clone()).collect();
        for (position, filter) in plan.filters.iter().enumerate() {
            use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as S;
            let admitted = if filter_role(filter) == "satisfying" {
                matches!(filter.site, S::ProjectSQLAggregateSite(_))
                    && values
                        .predicate(&filter.predicate, Some(&selected), &mut IndexMap::new())?
                        .is_some()
            } else {
                position == 0
                    && values
                        .predicate(&filter.predicate, None, &mut IndexMap::new())?
                        .is_some()
            };
            if !admitted {
                let site = filter_site_span(ast, filter);
                let detail = "filter_predicate_not_admitted";
                failures.push((8.0, detail, rule_subject(&filter.r#ref), site));
            }
        }
        for item in &plan.order_items {
            if values
                .order(item, &outputs, &mut IndexMap::new())?
                .is_none()
            {
                let span = Some(ast.get(item.source.item).span.clone());
                let detail = "order_key_not_admitted";
                failures.push((8.1, detail, rule_subject(&item.r#ref), span));
            }
        }
        let mut nul: Vec<(&Arc<Ref>, &Span)> = plan
            .expressions
            .iter()
            .filter_map(|e| {
                let (r#ref, literal) = match e {
                    E::ProjectSQLLiteral(l) => (&l.r#ref, l.expression),
                    E::ProjectSQLBoundLiteral(l) => (&l.r#ref, l.expression),
                    _ => return None,
                };
                let node = ast.get(literal);
                matches!(&node.value, LiteralValue::Str(text) if text.contains('\0'))
                    .then_some((r#ref, &node.span))
            })
            .collect();
        nul.sort_by_key(|(_, span)| _key(span));
        if let Some((r#ref, span)) = nul.first() {
            let detail = "text_literal_nul_not_admitted";
            failures.push((8.2, detail, rule_subject(r#ref), Some((*span).clone())));
        }
        for (rule, detail, subject, location) in failures {
            self.fail(rule, refusal_code(rule), detail, subject, location);
        }
        Ok(())
    }
    /// py: line 1188: the call of an aggregate.
    fn aggregate_site(&self, aggregate: &ProjectSQLAggregate) -> Option<Span> {
        let call = match &aggregate.source {
            Aggregate::ProjectAggregateExpressionAnalysis(a) => a.call(self.ast),
            Aggregate::ProjectJoinedAggregateOccurrence(o) => o.call,
        };
        Some(self.ast.get(call).span.clone())
    }
    /// py: line 1188: the item of a group key.
    fn key_site(&self, key: &ProjectSQLGroupKey) -> Option<Span> {
        group_key_site(self.ast, key)
    }
    /// py: line 1193
    /// Rule 9 at the declaration of the first unsupported or unread parameter,
    /// or at the statement when a read is outside an admitted expression of one stage (the
    /// staged builder places or refuses each read itself).
    pub fn parameters(&mut self, staged: bool) -> Raises<()> {
        let (ast, plan) = (self.ast, self.plan().clone());
        let values = self.values();
        let mut placed: Vec<&ProjectSQLExpression> = Vec::new();
        let mut stack: Vec<&ProjectSQLExpression> = plan
            .filters
            .iter()
            .map(|f| values.expression(&f.predicate))
            .collect();
        while let Some(expression) = stack.pop() {
            let operands = _operands(ast, expression)
                .into_iter()
                .map(|o| values.expression(&o));
            if matches!(
                expression,
                E::ProjectSQLComparison(_)
                    | E::ProjectSQLBetween(_)
                    | E::ProjectSQLMembership(_)
                    | E::ProjectSQLScalarCall(_)
            ) || values.uuid_null_test(expression)
            {
                placed.extend(operands);
            } else {
                stack.extend(operands);
            }
        }
        for (root, _) in values.calculations()? {
            placed.extend(
                projection_inputs(ast, root)
                    .iter()
                    .map(|o| values.expression(o)),
            );
        }
        let counts = (plan
            .result_limits
            .iter()
            .filter_map(|l| l.parameter.as_ref()))
        .chain(
            plan.window_policies
                .iter()
                .flat_map(|p| &p.frame_parameters),
        );
        let ordinals: HashSet<i64> = (self.reads.iter().map(|r| r.parameter.ordinal))
            .chain(counts.map(|read| read.parameter.ordinal))
            .chain(
                (plan.window_arguments.iter()).filter_map(|a| Some(a.parameter.as_ref()?.ordinal)),
            )
            .collect();
        let mut problem: Option<Option<Span>> = plan
            .parameters
            .iter()
            .find(|p| {
                !parameter_type(&p.tag)
                    || (p.tag == "Decimal" && _admitted_decimal(p).is_none())
                    || p.value_type.nullability == EffectiveNullability::Unknown
                    || !ordinals.contains(&p.ordinal)
            })
            .map(|p| Some(ast.get(p.declaration).span.clone()));
        // A stage takes a parameter wherever it takes a value.
        let unplaced = self.reads.iter().any(|read| {
            !placed
                .iter()
                .any(|p| matches!(p, E::ProjectSQLParameterRead(r) if Arc::ptr_eq(r, read)))
        });
        if problem.is_none() && !staged && unplaced {
            problem = Some(self.statement.clone());
        }
        if let Some(location) = problem {
            let detail = "parameter_not_admitted";
            self.fail(9.0, "PIE-B1003", detail, BlockerSubject::Other, location);
        }
        let mut sources = plan.sources.clone();
        sources.sort_by_key(|s| declaration_key(ast, s));
        let mut refused = Vec::new();
        for source in &sources {
            for port in _ports(&plan, source) {
                if self.values().kind(&port).is_none() {
                    let definition = port.evidence().field_def;
                    let span = definition.map(|d| ast.get(d).span.clone());
                    let detail = match port.evidence().resolved_type.kind {
                        ProjectResolvedTypeKind::Enum => "enum_storage_not_admitted",
                        _ => "field_type_not_admitted",
                    };
                    refused.push((detail, rule_subject(port.r#ref()), span));
                }
            }
        }
        for (detail, subject, span) in refused {
            self.fail(10.0, "PIE-B1003", detail, subject, span);
        }
        Ok(())
    }
    /// py: line 1243
    pub fn environment(&mut self) -> Raises<()> {
        let limits = self.limits;
        let plan = self.plan().clone();
        let statement: Vec<Arc<Premise>> = self
            .contract
            .premises
            .iter()
            .filter(|p| matches!(p.scope, PremiseScope::Statement))
            .cloned()
            .collect();
        let operators_needed = self.stages.is_some()
            || !plan.filters.is_empty()
            || !self.values().computations()?.is_empty();
        for (rule, key, needed) in [
            (13.0, "operator_environment", operators_needed),
            (14.0, "parameter_protocol", !plan.parameters.is_empty()),
        ] {
            let found: Vec<&Arc<Premise>> = statement.iter().filter(|p| p.key == key).collect();
            if needed && found.is_empty() {
                self.fail_at(rule, "PIE-B1004", &format!("{key}_premise_missing"));
            } else if needed && !premise_is(&found[0].value, key) {
                self.fail_at(rule, "PIE-B1005", &format!("{key}_premise_mismatch"));
            }
        }
        // The placeholders the SQL writes: the checks of `Float` arithmetic repeat its
        // parameter operands.
        let placeholders = match &self.stages {
            Some(stages) => stages
                .tokens()
                .filter(|(_, kind, _)| *kind == "parameter")
                .count(),
            None => {
                let limits = plan.result_limits.iter().filter(|l| l.parameter.is_some());
                let mut repeated = limits.count();
                for node in self.values().computations()? {
                    let parameters = (node.operands.iter())
                        .filter(|o| matches!(o, Term::DuckDBParameter(_)))
                        .count();
                    repeated += (written(&node) - 1) as usize * parameters;
                }
                self.reads.len() + repeated
            }
        };
        if placeholders as i64 > limits.parameters {
            self.fail_at(15.0, "PIE-B1007", "parameter_occurrence_limit_exceeded");
        }
        let columns = limits.columns;
        if plan
            .sources
            .iter()
            .any(|s| _ports(&plan, s).len() as i64 > columns)
            || plan.exports.len() as i64 > columns
            || match &self.stages {
                Some(stages) => stages.nodes() > limits.nodes || stages.width() > columns,
                None => self.values().nodes()? > limits.nodes,
            }
        {
            self.fail_at(16.0, "PIE-B1007", "generated_structure_limit_exceeded");
        }
        Ok(())
    }
    /// py: line 1276
    pub fn evidence(&mut self) -> Raises<()> {
        let ast = self.ast;
        let view = inspect_project_sql_plan(ast, &self.checked)?;
        let report = view.requirements(ast)?.verification.clone();
        let request = prepare_database_target_request(FAMILY, RELEASE)?;
        // As on the other targets; the command passes no profile, so only
        // `explicit_target_profile_missing` arises there.
        for issue in &request.issues {
            match issue.value() {
                "profile_target_family_or_release_mismatch" => {
                    let detail = "target_profile_conflict";
                    self.fail(11.0, "PIE-B1005", detail, BlockerSubject::Other, None);
                }
                "profile_composition_blocked" => {
                    let detail = "requirement_profile_conflict";
                    self.fail(12.0, "PIE-B1006", detail, BlockerSubject::Other, None);
                }
                _ => {}
            }
        }
        self.source_map = Some(view.source_map(ast)?.verification.source_map.clone());
        let assessment = view
            .target_assessment(ast, &request, Some(&report))?
            .verification
            .clone();
        for aspect in &assessment.assessment.aspects {
            if aspect
                .outcomes
                .iter()
                .any(|state| matches!(state.value(), "exact_negative" | "conflicting_facts"))
            {
                let subject = rule_subject(&aspect.entry.subject);
                let detail = "requirement_conflict";
                self.fail(17.0, "PIE-B1006", detail, subject, None);
            }
        }
        for obligation in &report.report.summary.enforcement_required {
            let subject = rule_subject(&obligation.entry.subject);
            let detail = "requirement_enforcement_missing";
            self.fail(18.0, "PIE-B1006", detail, subject, None);
        }
        self.assessment = Some(assessment);
        Ok(())
    }
    /// py: line 1312
    pub fn source(&mut self, source: &ProjectSQLSourceBinding) -> Raises<()> {
        let (ast, plan) = (self.ast, self.plan().clone());
        let at = Some(ast.get(source.declaration).span.clone());
        let subject = || rule_subject(&source.r#ref);
        if _spelling(ast, source.connector) != "duckdb.arrow" {
            self.fail(
                19.0,
                "PIE-B1001",
                "source_family_mismatch",
                subject(),
                at.clone(),
            );
        }
        let entries: Vec<Arc<ContractSource>> = self
            .contract
            .sources
            .iter()
            .filter(|s| Arc::ptr_eq(&s.owner, &source.source.owner()))
            .cloned()
            .collect();
        let [entry] = &entries[..] else {
            self.fail(20.0, "PIE-B1001", "source_mapping_missing", subject(), at);
            return Ok(());
        };
        let ports = _ports(&plan, source);
        let ordinals: Vec<i64> = entry.fields.iter().map(|f| f.ordinal).collect();
        if ordinals != (0..ports.len() as i64).collect::<Vec<_>>() {
            let related = ports
                .iter()
                .enumerate()
                .filter(|(position, _)| {
                    entry
                        .fields
                        .get(*position)
                        .is_none_or(|f| f.ordinal != *position as i64)
                })
                .filter_map(|(_, port)| port.evidence().field_def)
                .map(|d| Some(ast.get(d).span.clone()))
                .collect();
            let detail = "contract_fields_mismatch";
            self.fail_related(21.0, "PIE-B1001", detail, subject(), at.clone(), related);
        }
        if entry.namespace != "arrow" {
            let detail = "source_identifier_unrepresentable";
            self.fail(22.0, "PIE-B1001", detail, subject(), at.clone());
        }
        if !connector_key_is(ast, source.connector, &entry.name) {
            self.fail(
                23.0,
                "PIE-B1001",
                "contract_relation_mismatch",
                subject(),
                at.clone(),
            );
        }
        let owned: Vec<Arc<Premise>> = self
            .contract
            .premises
            .iter()
            .filter(|p| matches!(&p.scope, PremiseScope::Source(o) if Arc::ptr_eq(o, &entry.owner)))
            .cloned()
            .collect();
        for (rule, (key, detail)) in [24.0, 25.0].into_iter().zip(SOURCE_PREMISES) {
            let values: Vec<_> = owned.iter().filter(|p| p.key == *key).collect();
            if values.is_empty() || values.iter().any(|p| p.value != b"true") {
                self.fail(rule, "PIE-B1001", detail, subject(), at.clone());
            }
        }
        let clients: Vec<Arc<Premise>> = self
            .contract
            .premises
            .iter()
            .filter(|p| matches!(p.scope, PremiseScope::Statement) && p.key == "client_encoding")
            .cloned()
            .collect();
        if clients.is_empty() {
            let detail = "client_encoding_premise_missing";
            self.fail(26.0, "PIE-B1004", detail, subject(), at.clone());
        } else if clients
            .iter()
            .any(|p| !premise_is(&p.value, "client_encoding"))
        {
            self.fail(
                26.0,
                "PIE-B1005",
                "client_encoding_premise_mismatch",
                subject(),
                at.clone(),
            );
        }
        let mut fields = entry.fields.clone();
        fields.sort_by_key(|f| f.ordinal);
        for field in fields {
            // `ports[field.ordinal]`: a negative ordinal reads from the end.
            let len = ports.len() as i64;
            let k = if field.ordinal < 0 {
                field.ordinal + len
            } else {
                field.ordinal
            };
            let Some(port) = usize::try_from(k).ok().and_then(|k| ports.get(k)) else {
                return Err(Raised::new("IndexError", "list index out of range"));
            };
            let definition = port.evidence().field_def;
            let place = || {
                (
                    rule_subject(port.r#ref()),
                    definition.map(|d| ast.get(d).span.clone()),
                )
            };
            let nullable = match port_nullability(port) {
                ProjectRowFieldNullability::NonNull => Some(false),
                ProjectRowFieldNullability::Nullable => Some(true),
                _ => None,
            };
            let declared = get(&field.representation, "nullable");
            if !matches!((nullable, declared), (Some(n), Some(Value::Bool(d))) if n == *d) {
                let (s, l) = place();
                self.fail(27.0, "PIE-B1002", "contract_nullability_mismatch", s, l);
            }
            let decimal = self.values().decimals.get(port.r#ref()).copied().flatten();
            if !_fits(_type_name(port).as_deref(), &field.representation, decimal) {
                let (s, l) = place();
                self.fail(28.0, "PIE-B1002", "contract_storage_mismatch", s, l);
            }
            let sites: Vec<ProjectSQLSite> = self
                .values()
                .refs
                .values()
                .filter(|(_, read)| port.same(&Port::Source(read.clone())))
                .map(|(expression, _)| expression.site())
                .collect();
            let domain = get(&field.representation, "domain");
            let mut mismatch = false;
            for premise in &self.contract.premises {
                let scoped = match &premise.scope {
                    PremiseScope::Source(owner) => Arc::ptr_eq(owner, &entry.owner),
                    PremiseScope::Expression(owner, site) => {
                        Arc::ptr_eq(owner, &entry.owner)
                            && sites.iter().any(|s| Arc::ptr_eq(s.r#ref(), site.r#ref()))
                    }
                    PremiseScope::Statement
                    | PremiseScope::CompiledSource(_)
                    | PremiseScope::CompiledExpression(..) => false,
                };
                if !scoped {
                    continue;
                }
                let expected = if premise.key == "value_domain" {
                    domain
                } else {
                    get_opt(domain, &premise.key)
                };
                if let Some(expected) = expected
                    && !matches!(expected, Value::Null)
                    && !premise_equals(&premise.value, expected)
                {
                    mismatch = true;
                }
            }
            if mismatch {
                let (s, l) = place();
                self.fail(29.0, "PIE-B1005", "field_domain_premise_mismatch", s, l);
            }
        }
        Ok(())
    }
}

/// The item of a group key.
fn group_key_site(ast: &Ast, key: &ProjectSQLGroupKey) -> Option<Span> {
    let item = match &key.source {
        GroupKey::ProjectGroupKeyFact(k) => k.item,
        GroupKey::ProjectComputedGroupKeyFact(k) => k.item,
        GroupKey::ProjectJoinedGroupKeyOccurrence(k) => k.item,
        GroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => k.item,
    };
    Some(ast.get(item).span.clone())
}

/// `port.field.effective_nullability` of a source port.
fn port_nullability(port: &Port) -> ProjectRowFieldNullability {
    match port {
        Port::Source(p) => p.field.effective_nullability,
        Port::Join(_) => unreachable!("_ports gives source ports"),
    }
}

/// The subject a blocker names of a plan ref.
fn rule_subject(r#ref: &Ref) -> BlockerSubject {
    subject(r#ref)
}

/// `json.loads(value) == PREMISES[key]`.
fn premise_is(value: &[u8], key: &str) -> bool {
    let expected = PREMISES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .expect("a reviewed premise key");
    premise_equals(value, &string(expected))
}

/// `json.loads(value) == expected` of a canonical premise value.
fn premise_equals(value: &[u8], expected: &Value) -> bool {
    let text = std::str::from_utf8(value).expect("canonical UTF-8");
    let value = pyvalue::json_read::loads(
        &PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .expect("canonical JSON");
    crate::_project::project_sql_emission_rows::py_eq(&value, expected)
}

/// `entry.name == source.connector.arguments[0].value`.
fn connector_key_is(ast: &Ast, connector: Id<CallExpr>, name: &str) -> bool {
    let arguments = &ast.get(connector).arguments;
    let Some(first) = arguments.first() else {
        unreachable!("a duckdb.arrow source names its key")
    };
    match ast.node(first.raw()) {
        pietto_ast::ast_nodes::Node::LiteralExpr(literal) => {
            matches!(&literal.value, LiteralValue::Str(text) if **text == *name)
        }
        _ => false,
    }
}

/// `min(spans, key=_key)`: the first of the least.
fn min_span(spans: Vec<Span>) -> Option<Span> {
    let mut best: Option<Span> = None;
    for span in spans {
        if best.as_ref().is_none_or(|b| _key(&span) < _key(b)) {
            best = Some(span);
        }
    }
    best
}

fn span_key(span: &Option<Span>) -> (PyStr, i64, i64) {
    _key(span.as_ref().expect("a call or item has a span"))
}

fn declaration_key(ast: &Ast, source: &ProjectSQLSourceBinding) -> (PyStr, i64, i64) {
    _key(&ast.get(source.declaration).span)
}

/// Every plan part the route does not emit is empty.
fn empty_parts(plan: &ProjectSQLPlan) -> bool {
    plan.let_values.is_empty()
        && plan.relationship_matches.is_empty()
        && plan.single_matches.is_empty()
        && plan.windows.is_empty()
        && plan.window_arguments.is_empty()
        && plan.window_projections.is_empty()
        && plan.set_bodies.is_empty()
        && plan.values_bodies.is_empty()
        && plan.collects.is_empty()
        && plan.unnests.is_empty()
        && plan.captures.is_empty()
        && plan.literal_slots.is_empty()
        && plan.bind_uses.is_empty()
}

/// The clauses of a `QueryDef` or `TableDef` that a shape refusal may name.
struct QueryParts {
    from_clause: NodeId,
    let_clause: Option<NodeId>,
    qualify_clause: Option<NodeId>,
    join_clauses: Vec<Id<pietto_ast::ast_nodes::JoinClause>>,
    join_filters: Vec<NodeId>,
    named_windows: Vec<NodeId>,
    naming_declarations: Vec<NodeId>,
}

fn query_parts(ast: &Ast, definition: &OccDef) -> Option<QueryParts> {
    use pietto_ast::ast_nodes::Definition as D;
    macro_rules! parts {
        ($d:expr) => {{
            let d = $d;
            QueryParts {
                from_clause: d.from_clause.raw(),
                let_clause: d.let_clause.map(|c| c.raw()),
                qualify_clause: d.qualify_clause.map(|c| c.raw()),
                join_clauses: d.join_clauses.clone(),
                join_filters: d.join_filters.iter().map(|c| c.raw()).collect(),
                named_windows: d.named_windows.iter().map(|c| c.raw()).collect(),
                naming_declarations: d.naming_declarations.iter().map(|c| c.raw()).collect(),
            }
        }};
    }
    match definition {
        OccDef::Definition(D::QueryDef(id)) => Some(parts!(ast.get(*id))),
        OccDef::Definition(D::TableDef(id)) => Some(parts!(ast.get(*id))),
        _ => None,
    }
}

fn relation_read_raw(expression: &RelationReadExpression) -> NodeId {
    match expression {
        RelationReadExpression::AnyExpr(id) => id.raw(),
        RelationReadExpression::CollectRelationExpr(id) => id.raw(),
        RelationReadExpression::RelationExistsExpr(id) => id.raw(),
        RelationReadExpression::RelationMembershipExpr(id) => id.raw(),
        RelationReadExpression::RelationScalarExpr(id) => id.raw(),
    }
}

/// `projection.site.occurrence.span` of a row projection.
fn projection_site_span(
    ast: &Ast,
    site: &pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421,
) -> Option<Span> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 as S;
    let raw = match site {
        S::ProjectSQLExpressionSite(s) => occurrence_raw(&s.occurrence),
        S::ProjectSQLJoinedSite(s) => occurrence_raw(&s.occurrence),
        S::ProjectSQLAggregateSite(s) => aggregate_occurrence_raw(&s.occurrence),
    };
    ast.node(raw).span().cloned()
}

/// `filter_.site.occurrence.span`.
fn filter_site_span(ast: &Ast, filter: &ProjectSQLFilter) -> Option<Span> {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as S;
    let raw = match &filter.site {
        S::ProjectSQLExpressionSite(s) => occurrence_raw(&s.occurrence),
        S::ProjectSQLJoinedSite(s) => occurrence_raw(&s.occurrence),
        S::ProjectSQLAggregateSite(s) => aggregate_occurrence_raw(&s.occurrence),
        S::ProjectSQLQualifySite(s) => s.occurrence.raw(),
    };
    ast.node(raw).span().cloned()
}

fn occurrence_raw(
    occurrence: &pietto_plan::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem,
) -> NodeId {
    use pietto_plan::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as O;
    match occurrence {
        O::LetBinding(id) => id.raw(),
        O::WhereClause(id) => id.raw(),
        O::SelectItem(id) => id.raw(),
        O::OrderItem(id) => id.raw(),
    }
}

fn aggregate_occurrence_raw(occurrence: &pietto_plan::py::SelectItemOrSatisfyingClause) -> NodeId {
    use pietto_plan::py::SelectItemOrSatisfyingClause as O;
    match occurrence {
        O::SelectItem(id) => id.raw(),
        O::SatisfyingClause(id) => id.raw(),
    }
}

/// py: `_project/project_duckdb_emission.py:1400`
/// The statement the plan admits, read from the JOINs, source ports, group keys and aggregates
/// that its values read.
pub fn _expected_ast(values: &_Values<'_>, contract: &DuckDBContract) -> Raises<Arc<DuckDBSelect>> {
    let plan = &values.plan;
    let field = |port: &Option<Port>| port.as_ref().map(|port| values.number(port));
    // Placeholders are numbered in SQL order: the projection's, the `where`'s, the `having`'s,
    // then the `order by`'s.
    let mut numbers: IndexMap<i64, i64> = IndexMap::new();
    let outputs = values.outputs();
    let mut columns = Vec::new();
    let mut decimal_sums = std::collections::BTreeMap::new();
    let mut zero_sums = std::collections::BTreeSet::new();
    // The most rows that the statement aggregates, and the declared Decimal bounds.
    let bounds = std::cell::LazyCell::new(|| {
        let mut rows = values.source_rows();
        let mut last = plan.sources.first().map(|source| &source.r#ref);
        for join in &plan.joins {
            if let Some(most) = values.join_rows(join, &rows) {
                rows.insert(join.r#ref.clone(), most);
            }
            last = Some(&join.r#ref);
        }
        let rows = last.and_then(|last| rows.get(last)).copied();
        (rows, _decimal_units(contract, values))
    });
    let mut float_aggregates = std::collections::BTreeSet::new();
    let mut float_picks = std::collections::BTreeSet::new();
    for (export, (projection, port, owner)) in plan.exports.iter().zip(&outputs) {
        let (mut port, mut function, mut extra_fields, mut value) =
            (port.clone(), None, Vec::new(), None);
        match owner {
            Some(owner @ Owner::Aggregate(_)) => {
                (port, function, extra_fields) = values.value(owner)
            }
            None if port.is_none() => value = values.computed(projection.as_ref(), &mut numbers)?,
            _ => {}
        }
        if let (Some(f), Some(source)) = (&function, &port)
            && (matches!(
                f.as_str(),
                "avg" | "variance" | "pvariance" | "stddev" | "pstdev"
            ) || f == "sum" && _type_name(source).as_deref() == Some("Float"))
        {
            float_aggregates.insert((values.number(source), f.clone()));
        }
        if function.as_deref() == Some("sum")
            && let (Some(source), Some(Owner::Aggregate(sum))) = (&port, owner)
            && sum_or_zero(plan, sum)
        {
            zero_sums.insert(values.number(source));
        }
        if function.as_deref() == Some("sum")
            && let Some(source) = &port
            && let Some(FieldKind::Decimal(precision, scale)) = values.kind(source)
        {
            let number = values.number(source);
            let (rows, units) = &*bounds;
            let most = decimal_most(precision);
            let units = units.get(&number).copied().unwrap_or((-most, most));
            let sum = DecimalSum::new((precision, scale), units, *rows, false);
            decimal_sums.insert(number, sum);
        }
        // A group key, an extreme and a DISTINCT row stand for rows that compare equal.
        if export.field.evidence.resolved_type.name == "Float"
            && (!plan.distincts.is_empty()
                || matches!(owner, Some(Owner::Key(_)))
                || matches!(function.as_deref(), Some("min" | "max")))
        {
            float_picks.insert(columns.len());
        }
        columns.push(Arc::new(DuckDBColumn {
            field: field(&port),
            label: export.identity.name.clone(),
            function,
            extra_fields,
            value,
        }));
    }
    let (mut r#where, mut having) = (None, None);
    let selected: Vec<Owner> = outputs
        .iter()
        .filter_map(|(_, _, owner)| owner.clone())
        .collect();
    let mut filters: Vec<_> = plan.filters.iter().collect();
    filters.sort_by_key(|f| filter_role(f) != "where");
    for filter in filters {
        if filter_role(filter) == "where" {
            r#where = values.predicate(&filter.predicate, None, &mut numbers)?;
        } else {
            having = values.predicate(&filter.predicate, Some(&selected), &mut numbers)?;
        }
    }
    let mut group_by = Vec::new();
    let mut float_keys = std::collections::BTreeSet::new();
    for key in &plan.group_keys {
        let Some(port) = values.key(key) else {
            return Err(Raised::new(
                "AttributeError",
                "'NoneType' object has no attribute 'ref'",
            ));
        };
        if _type_name(&port).as_deref() == Some("Float") {
            float_keys.insert(values.number(&port));
        }
        group_by.push(values.number(&port));
    }
    let mut order_by = Vec::new();
    for item in &plan.order_items {
        let key = values.order(item, &outputs, &mut numbers)?;
        order_by.push(key.ok_or_else(|| {
            Raised::value_error("Every ORDER BY key of the statement must be admitted.")
        })?);
    }
    let limit = match plan.result_limits.first() {
        None => None,
        Some(limit) => Some(match (&limit.parameter, limit.value) {
            (Some(read), _) => placeholder(&read.parameter, &mut numbers)
                .map(|node| DuckDBLimit::Parameter(Arc::new(node))),
            (None, value) => value.map(DuckDBLimit::Static),
        })
        .map(|limit| limit.ok_or_else(|| Raised::value_error("a LIMIT must be admitted")))
        .transpose()?,
    };
    let mut joins = Vec::new();
    for join in &plan.joins {
        let evidence = values
            .on(join)
            .ok_or_else(|| Raised::value_error("Every JOIN of the statement must be admitted."))?;
        joins.push(Arc::new(evidence.node));
    }
    Ok(Arc::new(DuckDBSelect {
        early: values.early,
        stages: None,
        distinct: !plan.distincts.is_empty(),
        relation: RELATION.to_owned(),
        columns,
        decimal_sums,
        zero_sums,
        float_aggregates,
        float_keys,
        float_picks,
        r#where,
        group_by,
        having,
        order_by,
        limit,
        parameters: numbers.into_keys().collect(),
        joins,
    }))
}

/// `filter_.site.role.value`.
fn filter_role(filter: &ProjectSQLFilter) -> &'static str {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as S;
    match &filter.site {
        S::ProjectSQLExpressionSite(site) => site.role.value(),
        S::ProjectSQLJoinedSite(site) => site.role.value(),
        S::ProjectSQLAggregateSite(site) => site.role.value(),
        S::ProjectSQLQualifySite(site) => site.role.value(),
    }
}

/// py: `_project/project_duckdb_emission.py:1461`
pub fn _labels(plan: &ProjectSQLPlan) -> Vec<String> {
    plan.exports
        .iter()
        .map(|export| export.identity.name.clone())
        .collect()
}

/// py: `_project/project_duckdb_emission.py:1465`: `_ref` of a plan ref (a token subject; None
/// is the plan scope, which has no kind).
pub fn _ref(value: Option<&Ref>) -> Value {
    match value {
        Some(r#ref) => positioned(r#ref.kind.value(), r#ref.position),
        None => positioned("selected_plan", 0),
    }
}

/// `_ref` of a blocker subject.
fn subject_ref(subject: &BlockerSubject) -> Value {
    match subject {
        BlockerSubject::Premise(premise) => positioned("premise", premise.position),
        BlockerSubject::Positioned { kind, position } => positioned(kind, *position),
        BlockerSubject::Other => positioned("selected_plan", 0),
    }
}

/// The subject a blocker names of a plan ref.
fn subject(r#ref: &Ref) -> BlockerSubject {
    BlockerSubject::Positioned {
        kind: r#ref.kind.value().to_owned(),
        position: r#ref.position,
    }
}

fn positioned(kind: &str, position: i64) -> Value {
    object([("kind", string(kind)), ("position", int(position))])
}

fn string(text: impl Into<PyStr>) -> Value {
    Value::Str(text.into())
}

fn int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn object<const N: usize>(items: [(&str, Value); N]) -> Value {
    Value::Object(
        items
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// py: `_project/project_duckdb_emission.py:1473`
pub fn _location(value: Option<&Span>) -> Value {
    let Some(span) = value else {
        return Value::Null;
    };
    object([
        ("path", span.path.as_deref().map_or(Value::Null, string)),
        ("line", int(i64::from(span.line))),
        ("column", int(i64::from(span.column))),
        ("end_line", int(i64::from(span.end_line))),
        ("end_column", int(i64::from(span.end_column))),
    ])
}

/// A token subject: its symbolic path.
pub type SubjectKey = Vec<SubjectPart>;

/// py: `_project/project_duckdb_emission.py:1482`
/// The plan owner of each symbolic token subject (None: the plan scope).
pub fn _subjects(
    plan: &ProjectSQLPlan,
    values: &_Values<'_>,
) -> Raises<IndexMap<SubjectKey, Option<Arc<Ref>>>> {
    use SubjectPart::{Index as I, Name as N};
    let outputs = values.outputs();
    let chain = values.chain.as_deref().unwrap_or_default();
    let index_error = || Raised::new("IndexError", "tuple index out of range");
    let mut result: IndexMap<SubjectKey, Option<Arc<Ref>>> = IndexMap::new();
    result.insert(vec![N("statement")], None);
    let first = chain.first().ok_or_else(index_error)?;
    result.insert(vec![N("source")], Some(first.1.r#ref.clone()));
    for (position, join) in plan.joins.iter().enumerate() {
        let p = position as i64;
        result.insert(vec![N("join"), I(p)], Some(join.r#ref.clone()));
        let joined = chain.get(position + 1).ok_or_else(index_error)?;
        result.insert(vec![N("join_source"), I(p)], Some(joined.1.r#ref.clone()));
        let evidence = values.on(join).ok_or_else(index_error)?;
        if let Some(any) = evidence.latest {
            result.insert(vec![N("latest"), I(p)], Some(any));
        }
        for (name, tests) in [("join_on", evidence.tests), ("later_on", evidence.later)] {
            for (pair, test) in tests.iter().enumerate() {
                let pair = pair as i64;
                result.insert(vec![N(name), I(p), I(pair)], Some(test.r#ref.clone()));
                for (side, operand) in [&test.left, &test.right].into_iter().enumerate() {
                    result.insert(
                        vec![N(name), I(p), I(pair), I(side as i64)],
                        Some(operand.clone()),
                    );
                }
            }
        }
    }
    for (position, (export, (projection, _, owner))) in
        plan.exports.iter().zip(&outputs).enumerate()
    {
        let p = position as i64;
        let Some(projection) = projection else {
            return Err(Raised::new(
                "AttributeError",
                "'NoneType' object has no attribute 'ref'",
            ));
        };
        result.insert(
            vec![N("projection"), I(p)],
            Some(projection.r#ref().clone()),
        );
        result.insert(vec![N("export"), I(p)], Some(export.r#ref.clone()));
        if let Projection::Row(projection) = projection {
            let root = values.expression(&projection.expression);
            result.insert(vec![N("computed"), I(p)], Some(root.r#ref().clone()));
            for (k, operand) in projection_inputs(values.ast, root).iter().enumerate() {
                result.insert(
                    vec![N("computed"), I(p), I(k as i64)],
                    Some(values.expression(operand).r#ref().clone()),
                );
            }
        }
        if let Some(Owner::Aggregate(owner)) = owner {
            result.insert(vec![N("aggregate"), I(p)], Some(owner.r#ref.clone()));
            for (i, argument) in owner.arguments.iter().enumerate() {
                let mut key = vec![N("argument"), I(p)];
                if owner.arguments.len() > 1 {
                    key.push(I(i as i64));
                }
                result.insert(key, Some(argument.clone()));
            }
        }
    }
    for aggregation in &plan.aggregations {
        result.insert(vec![N("aggregation")], Some(aggregation.r#ref.clone()));
    }
    for (position, key) in plan.group_keys.iter().enumerate() {
        result.insert(
            vec![N("group_key"), I(position as i64)],
            Some(key.r#ref.clone()),
        );
    }
    for distinct in &plan.distincts {
        result.insert(vec![N("distinct")], Some(distinct.r#ref.clone()));
    }
    for order in &plan.orders {
        result.insert(vec![N("order")], Some(order.r#ref.clone()));
    }
    for (position, item) in plan.order_items.iter().enumerate() {
        result.insert(
            vec![N("order_key"), I(position as i64)],
            Some(item.r#ref.clone()),
        );
        if let Some(value) = values.hidden.get(&item.source.item) {
            let (value, path) = (
                values.expression(value),
                [N("order_value"), I(position as i64)],
            );
            result.insert(path.to_vec(), Some(value.r#ref().clone()));
            for (k, operand) in projection_inputs(values.ast, value).iter().enumerate() {
                let path = [path.as_slice(), &[I(k as i64)]].concat();
                result.insert(path, Some(values.expression(operand).r#ref().clone()));
            }
        }
    }
    for limit in &plan.result_limits {
        result.insert(vec![N("limit")], Some(limit.r#ref.clone()));
    }
    for filter in &plan.filters {
        let r#where = filter_role(filter) == "where";
        result.insert(
            vec![N(if r#where { "filter" } else { "having" })],
            Some(filter.r#ref.clone()),
        );
        // Each predicate node at its path of operand positions.
        let root = N(if r#where {
            "predicate"
        } else {
            "having_predicate"
        });
        let mut stack: Vec<(SubjectKey, Arc<Ref>)> = vec![(vec![root], filter.predicate.clone())];
        while let Some((path, r#ref)) = stack.pop() {
            let expression = values.expression(&r#ref);
            result.insert(path.clone(), Some(expression.r#ref().clone()));
            for (k, operand) in _operands(values.ast, expression).into_iter().enumerate() {
                let mut inner = path.clone();
                inner.push(I(k as i64));
                stack.push((inner, operand));
            }
        }
    }
    Ok(result)
}

/// py: `_project/project_duckdb_emission.py:1539`
/// An outer join can extend either the entering read or the entire prefix
/// with NULL. Later stages retain those possible NULLs.
fn null_extended(joins: &[Arc<DuckDBJoin>], field: i64) -> bool {
    let position = joins.partition_point(|join| join.start <= field);
    (position > 0 && matches!(joins[position - 1].kind.as_str(), "LEFT" | "FULL"))
        || joins[position..]
            .iter()
            .any(|join| matches!(join.kind.as_str(), "RIGHT" | "FULL"))
}

/// py: `_project/project_duckdb_emission.py:1546`
pub fn _entry(
    contract: &DuckDBContract,
    source: &ProjectSQLSourceBinding,
) -> Raises<Arc<ContractSource>> {
    let entries: Vec<_> = contract
        .sources
        .iter()
        .filter(|s| Arc::ptr_eq(&s.owner, &source.source.owner()))
        .collect();
    match entries[..] {
        [entry] => Ok(entry.clone()),
        [] => Err(Raised::value_error(
            "not enough values to unpack (expected 1, got 0)",
        )),
        _ => Err(Raised::value_error(
            "too many values to unpack (expected 1)",
        )),
    }
}

/// py: `_project/project_duckdb_emission.py:1551`
pub fn _document(ast: &Ast, artifact: &DuckDBArtifact) -> Raises<Vec<u8>> {
    let checked = &artifact.checked;
    let plan = verified_plan(checked)?;
    let semantic = &checked.completed.semantic_result;
    let owner = &checked.selected_owner;
    let contract = load_json(&artifact.contract.normalized);
    let values = _Values::written(ast, &plan, &artifact.ast);
    let key_error = |what: &str| Raised::new("KeyError", what);
    let index_error = || Raised::new("IndexError", "list index out of range");
    // Each source field's (source port, contract entry, its field) by number.
    let mut fields: Vec<(Port, Arc<ContractSource>, Arc<DuckDBField>)> = Vec::new();
    for (_, source, _) in values.chain.iter().flatten() {
        let entry = _entry(&artifact.contract, source)?;
        let described: HashMap<i64, &Arc<DuckDBField>> =
            entry.fields.iter().map(|f| (f.ordinal, f)).collect();
        for (k, port) in _ports(&plan, source).into_iter().enumerate() {
            let field = described
                .get(&(k as i64))
                .ok_or_else(|| key_error(&k.to_string()))?;
            fields.push((port, entry.clone(), (*field).clone()));
        }
    }
    let outputs = values.outputs();
    let subjects = match &artifact.ast.stages {
        Some(stages) => stages.subjects(),
        None => _subjects(&plan, &values)?,
    };
    let subject_of = |key: &SubjectKey| {
        subjects
            .get(key)
            .cloned()
            .ok_or_else(|| key_error("token subject"))
    };
    let source_map = &artifact.source_map;
    let indexes = &source_map.indexes;
    let bounds = _bounds(&artifact.contract, &values);
    let mut ranges = Vec::new();
    for token in &artifact.tokens {
        let subject = subject_of(&token.subject)?;
        let mapped = indexes.subjects.get(&match &subject {
            None => ScopeOrRef::ProjectSQLPlanScope(plan.scope.clone()),
            Some(r#ref) => ScopeOrRef::ProjectSQLPlanRef(r#ref.clone()),
        });
        let mut origins = Vec::new();
        for origin in mapped.iter().flat_map(|m| &m.origins) {
            let associations = indexes
                .associations
                .get(&origin.r#ref())
                .ok_or_else(|| key_error("origin"))?;
            let sources = associations
                .iter()
                .map(|a| {
                    let at = &a.site.location;
                    object([
                        ("path", string(a.site.source.display_path())),
                        ("kind", string(a.kind.value())),
                        (
                            "location",
                            location_value(
                                at.path.as_ref(),
                                [at.line, at.column, at.end_line, at.end_column],
                            ),
                        ),
                    ])
                })
                .collect();
            origins.push(object([
                ("position", int(origin.position)),
                ("role", string(origin.original.role.value())),
                ("sources", Value::Array(sources)),
            ]));
        }
        ranges.push(object([
            ("start", int(token.start)),
            ("end", int(token.end)),
            ("kind", string(&token.kind)),
            ("role", string(&token.role)),
            ("subject", _ref(subject.as_deref())),
            ("origins", Value::Array(origins)),
        ]));
    }
    if artifact.ast.columns.len() != plan.exports.len() || plan.exports.len() != outputs.len() {
        return Err(Raised::value_error("zip() arguments differ in length"));
    }
    let mut columns = Vec::new();
    for (position, (column, (export, (projection, _, item)))) in artifact
        .ast
        .columns
        .iter()
        .zip(plan.exports.iter().zip(&outputs))
        .enumerate()
    {
        if let Some(stages) = &artifact.ast.stages {
            columns.push(stages.column(position, export, &fields)?);
            continue;
        }
        // A tuple has no single corresponding field. Its tokens carry all arguments.
        let (k, node) = (
            column.field.filter(|_| column.extra_fields.is_empty()),
            &column.value,
        );
        let mut logical = None;
        let (mut read, mut entry, mut described) = (None, None, None);
        if let Some(k) = k {
            let (p, e, d) = usize::try_from(k)
                .ok()
                .and_then(|k| fields.get(k))
                .ok_or_else(index_error)?;
            (read, entry, described) = (Some(p), Some(e), Some(d));
        } else if plan.joins.is_empty() {
            entry = Some(&fields.first().ok_or_else(index_error)?.1);
        }
        let mut correspondence: Vec<(&str, Value)> = vec![
            ("source", entry.map_or(Value::Null, |e| e.selector.clone())),
            ("field", described.map_or(Value::Null, |d| int(d.ordinal))),
            (
                "source_port",
                read.map_or(Value::Null, |p| _ref(Some(p.r#ref()))),
            ),
        ];
        let item_ref = || {
            item.as_ref().map(|o| _ref(Some(o.r#ref()))).ok_or_else(|| {
                Raised::new("AttributeError", "'NoneType' object has no attribute 'ref'")
            })
        };
        if let Some(function) = &column.function {
            correspondence.push(("aggregate", item_ref()?));
            correspondence.push(("function", string(function)));
            logical = match item {
                Some(Owner::Aggregate(a)) => _logical(&a.value_type),
                _ => {
                    return Err(Raised::new(
                        "AttributeError",
                        "object has no attribute 'value_type'",
                    ));
                }
            };
        } else if item.is_some() {
            correspondence.push(("group_key", item_ref()?));
        }
        let (name, nullable, representation): (Option<String>, Value, Value);
        if let Some(node) = node {
            // A computed output retains the authorship of the entire expression.
            correspondence.push((
                "computed",
                _ref(
                    subject_of(&vec![
                        SubjectPart::Name("computed"),
                        SubjectPart::Index(position as i64),
                    ])?
                    .as_deref(),
                ),
            ));
            let (mut any_null, mut all_null) = (false, true);
            let mut decimal = None;
            for operand in &node.operands {
                let missing = if let Term::DuckDBRead(r) = operand
                    && let Some(field) = r.field
                {
                    let (port, _, declared) = usize::try_from(field)
                        .ok()
                        .and_then(|k| fields.get(k))
                        .ok_or_else(index_error)?;
                    if _type_name(port).as_deref() == Some("Decimal") {
                        decimal = Some(contract::without_decimal_bounds(&declared.representation));
                    }
                    truthy(get(&declared.representation, "nullable"))
                        || null_extended(&artifact.ast.joins, field)
                } else if let Term::DuckDBParameter(p) = operand {
                    p.nullable
                } else {
                    null(operand)
                };
                any_null |= missing;
                all_null &= missing;
            }
            name = Some(node.tag.clone());
            nullable = Value::Bool(match node.operator.as_str() {
                "is_null" | "is_not_null" | "same_value" => false,
                "coalesce" => all_null,
                "nullif" => true,
                "if" => matches!(
                    export.field.effective_nullability,
                    ProjectRowFieldNullability::Nullable
                ),
                _ => any_null,
            });
            let (storage, domain) = match node.tag.as_str() {
                "Int" => {
                    let proved = if node.needs_int_bounds() {
                        int_bounds(node, &bounds).unwrap_or(SIGNED64)
                    } else {
                        (i64::MIN, i64::MAX)
                    };
                    (
                        object([("kind", string("arrow_int64"))]),
                        object([
                            ("kind", string("int_range")),
                            ("min", string(proved.0.to_string())),
                            ("max", string(proved.1.to_string())),
                        ]),
                    )
                }
                "Float" => (
                    object([("kind", string("arrow_float64"))]),
                    object([
                        ("kind", string("finite_float")),
                        ("format", string("binary64")),
                    ]),
                ),
                "Text" => (
                    object([("kind", string("arrow_string"))]),
                    object([
                        ("kind", string("text")),
                        // An Arrow string has signed 32-bit byte offsets. Even a
                        // parameter of unknown width cannot return more characters.
                        ("max_characters", int(i64::from(i32::MAX))),
                        ("encoding", string("UTF8")),
                        ("collation", string("C")),
                        ("padding", string("NO PAD")),
                    ]),
                ),
                "Decimal" if !node.decimal_inputs.is_empty() || node.operator == "parameter" => {
                    let (p, s) = match node.operands.as_slice() {
                        [Term::DuckDBParameter(p)] if node.operator == "parameter" => p.decimal,
                        _ => node.decimal_shape().or_else(|| node.rounded_decimal()),
                    }
                    .ok_or_else(|| Raised::value_error("decimal shape"))?;
                    let exact = |kind: &str| {
                        object([
                            ("kind", string(kind)),
                            ("precision", int(p)),
                            ("scale", int(s)),
                        ])
                    };
                    (exact("arrow_decimal128"), exact("decimal"))
                }
                "Decimal" => {
                    let repr = decimal.ok_or_else(|| Raised::value_error("decimal source"))?;
                    (
                        get(&repr, "storage").ok_or_else(index_error)?.clone(),
                        get(&repr, "domain").ok_or_else(index_error)?.clone(),
                    )
                }
                "Date" => (
                    object([("kind", string("arrow_date32"))]),
                    object([("kind", string("date"))]),
                ),
                "Timestamp" => (
                    object([("kind", string("arrow_timestamp_us"))]),
                    object([("kind", string("timestamp"))]),
                ),
                "Instant" => (
                    object([("kind", string("arrow_timestamp_us_utc"))]),
                    object([("kind", string("instant"))]),
                ),
                "UUID" => (
                    object([("kind", string("arrow_uuid_fixed_size_binary_16"))]),
                    object([
                        ("kind", string("uuid")),
                        ("encoding", string("standard_bytes")),
                    ]),
                ),
                "Bool" => (
                    object([("kind", string("arrow_bool"))]),
                    object([("kind", string("bool01"))]),
                ),
                _ => return Err(Raised::value_error("scalar type")),
            };
            representation = object([
                ("storage", storage),
                ("domain", domain),
                ("nullable", nullable.clone()),
            ]);
        } else if let (Some(field), Some(function)) = (k, &column.function)
            && artifact
                .ast
                .float_aggregates
                .contains(&(field, function.clone()))
        {
            name = Some("Float".to_owned());
            nullable = Value::Bool(logical.as_ref().ok_or_else(index_error)?.1);
            representation = object([
                ("storage", object([("kind", string("arrow_float64"))])),
                (
                    "domain",
                    object([
                        ("kind", string("finite_float")),
                        ("format", string("binary64")),
                    ]),
                ),
                ("nullable", nullable.clone()),
            ]);
        } else if column.function.as_deref() == Some("sum")
            && let Some(&sum) = k.and_then(|field| artifact.ast.decimal_sums.get(&field))
        {
            name = Some("Decimal".to_owned());
            nullable = Value::Bool(logical.as_ref().ok_or_else(index_error)?.1);
            let decimal = |kind: &str| {
                object([
                    ("kind", string(kind)),
                    ("precision", int(sum.precision)),
                    ("scale", int(sum.scale)),
                ])
            };
            representation = object([
                ("storage", decimal("arrow_decimal128")),
                ("domain", decimal("decimal")),
                ("nullable", nullable.clone()),
            ]);
        } else if matches!(
            column.function.as_deref(),
            Some("count" | "count_distinct" | "sum")
        ) || k.is_none()
        {
            // A count or an Int sum is a signed 64-bit Int, a count never negative.
            (name, nullable) = match &logical {
                Some((n, null)) => (Some(n.clone()), Value::Bool(*null)),
                None => (None, Value::Null),
            };
            let least = if matches!(column.function.as_deref(), Some("count" | "count_distinct")) {
                "0".to_owned()
            } else {
                i64::MIN.to_string()
            };
            representation = object([
                ("storage", object([("kind", string("arrow_int64"))])),
                (
                    "domain",
                    object([
                        ("kind", string("int_range")),
                        ("min", string(&least)),
                        ("max", string(i64::MAX.to_string())),
                    ]),
                ),
                ("nullable", nullable.clone()),
            ]);
        } else {
            // A read, or a min or max, which keeps its field's type and domain.
            let (_, _, declared) = k
                .and_then(|k| usize::try_from(k).ok())
                .and_then(|k| fields.get(k))
                .ok_or_else(index_error)?;
            let mut kept = contract::without_decimal_bounds(&declared.representation);
            let mut n = read.and_then(_type_name);
            let mut null = get(&kept, "nullable")
                .cloned()
                .ok_or_else(|| key_error("'nullable'"))?;
            if column.function.is_some() {
                (n, null) = match &logical {
                    Some((l, flag)) => (Some(l.clone()), Value::Bool(*flag)),
                    None => (None, Value::Null),
                };
                set(&mut kept, "nullable", null.clone());
            } else if !plan.joins.is_empty() {
                // Use the output of the complete join chain, including outer nulls.
                null = Value::Bool(matches!(
                    export.field.effective_nullability,
                    ProjectRowFieldNullability::Nullable
                ));
                set(&mut kept, "nullable", null.clone());
            }
            (name, nullable, representation) = (n, null, kept);
        }
        let Some(projection) = projection else {
            return Err(Raised::new(
                "AttributeError",
                "'NoneType' object has no attribute 'input'",
            ));
        };
        let mut input_port = match projection {
            Projection::Row(p) => p.input_port.clone(),
            Projection::Aggregate(p) => Some(p.input.clone()),
        };
        let domain = get(&representation, "domain").ok_or_else(|| key_error("'domain'"))?;
        if let (None, Projection::Row(p)) = (&input_port, projection) {
            // A read of JOIN rows names the stage port it reads.
            input_port = expression_port(values.expression(&p.expression));
        }
        let parameters = if name.as_deref() == Some("Decimal") {
            let part = |key: &str| {
                get(domain, key)
                    .cloned()
                    .ok_or_else(|| key_error(&format!("'{key}'")))
            };
            object([("precision", part("precision")?), ("scale", part("scale")?)])
        } else {
            Value::Null
        };
        correspondence.push(("input_port", _ref(input_port.as_deref())));
        correspondence.push(("export", _ref(Some(&export.r#ref))));
        correspondence.push(("projection", _ref(Some(projection.r#ref()))));
        correspondence.push(("sql_symbol", int(position as i64)));
        columns.push(object([
            ("ordinal", int(position as i64)),
            ("label", string(&column.label)),
            (
                "logical_type",
                object([
                    ("kind", string("builtin")),
                    ("name", name.as_deref().map_or(Value::Null, string)),
                    ("parameters", parameters),
                ]),
            ),
            ("nullable", nullable),
            ("representation", representation),
            ("correspondence", object_of(correspondence)),
        ]));
    }
    let assessment = &artifact.assessment.assessment;
    let requirements = assessment
        .demands
        .iter()
        .enumerate()
        .map(|(i, demand)| {
            let evidence = demand
                .aspects
                .iter()
                .map(|aspect| {
                    Value::Array(aspect.outcomes.iter().map(|s| string(s.value())).collect())
                })
                .collect();
            object([
                ("denominator", string("original")),
                ("ordinal", int(i as i64)),
                ("kind", string(demand.entry.family.value())),
                ("subject", _ref(Some(&demand.entry.subject))),
                ("rule", string("duckdb_b1")),
                ("disposition", string("checked_rule")),
                ("premises", Value::Array(Vec::new())),
                ("evidence", Value::Array(evidence)),
            ])
        })
        .collect();
    let placeholders: Vec<&Arc<Token>> = artifact
        .tokens
        .iter()
        .filter(|t| t.kind == "parameter")
        .collect();
    // The placeholder number that each token writes and the parameter it reads.
    let mut reads: Vec<(i64, Arc<ProjectSQLQueryParameter>)> = Vec::new();
    for token in &placeholders {
        let read = usize::try_from(token.start + 1)
            .ok()
            .zip(usize::try_from(token.end).ok())
            .and_then(|(start, end)| std::str::from_utf8(artifact.sql.get(start..end)?).ok())
            .and_then(|digits| digits.parse::<i64>().ok())
            .and_then(|number| {
                let ordinal = *artifact
                    .ast
                    .parameters
                    .get(usize::try_from(number - 1).ok()?)?;
                let parameter = plan.parameters.get(usize::try_from(ordinal).ok()?)?;
                Some((number, parameter.clone()))
            });
        reads.push(
            read.ok_or_else(|| {
                Raised::new("AttributeError", "object has no attribute 'parameter'")
            })?,
        );
    }
    let mut parameter_uses = Vec::new();
    for (i, (token, (number, read))) in placeholders.iter().zip(&reads).enumerate() {
        let physical = PHYSICAL
            .iter()
            .find(|(tag, _)| *tag == read.tag)
            .map(|(_, p)| *p)
            .ok_or_else(|| key_error(&format!("'{}'", read.tag)))?;
        parameter_uses.push(object([
            ("use", int(i as i64)),
            (
                "owner",
                object([
                    ("kind", string("parameter")),
                    ("parameter", int(read.ordinal)),
                ]),
            ),
            ("server_index", int(*number)),
            ("physical_type", string(physical)),
            (
                "range",
                object([("start", int(token.start)), ("end", int(token.end))]),
            ),
        ]));
    }
    let contract_part = |key: &str| get(&contract, key).cloned().ok_or_else(|| key_error(key));
    let sources = semantic
        .trusted_source_snapshots
        .iter()
        .map(|snapshot| {
            if let Some(record) = source_record(snapshot) {
                return record;
            }
            let ProjectSource::ProjectOverlaySource(s) = snapshot else {
                unreachable!("every other source has a record")
            };
            object([
                ("module", string(&s.identity().path)),
                ("sha256", string(s.sha256())),
                ("byte_count", int(s.byte_count())),
            ])
        })
        .collect();
    let module = semantic
        .modules
        .get(owner.module_position as usize)
        .ok_or_else(index_error)?;
    let mut document: Vec<(&str, Value)> = vec![
        (
            "format",
            string(if plan.parameters.is_empty() {
                FORMAT
            } else {
                PARAMETERIZED_FORMAT
            }),
        ),
        ("status", string("VERIFIED")),
        (
            "target",
            object([
                ("family", string(FAMILY)),
                ("release", string(&artifact.contract.release)),
                ("environment", contract_part("environment")?),
            ]),
        ),
        (
            "request",
            object([
                (
                    "owner",
                    object([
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
            ]),
        ),
        (
            "sql",
            string(
                std::str::from_utf8(&artifact.sql)
                    .map_err(|_| Raised::new("UnicodeDecodeError", "invalid utf-8"))?,
            ),
        ),
        ("fixed_values", Value::Array(Vec::new())),
        ("parameter_uses", Value::Array(parameter_uses)),
        ("columns", Value::Array(columns)),
        ("ranges", Value::Array(ranges)),
        ("requirements", Value::Array(requirements)),
        ("diagnostics", statement_diagnostic_values(ast, checked)),
    ];
    document.extend(query_members(ast, &checked.completed, owner));
    if !plan.parameters.is_empty() {
        let parameters = plan
            .parameters
            .iter()
            .map(|p| {
                let reads = placeholders
                    .iter()
                    .zip(&reads)
                    .filter(|(_, (_, read))| read.ordinal == p.ordinal)
                    .map(|(t, _)| Ok(_ref(subject_of(&t.subject)?.as_deref())))
                    .collect::<Raises<Vec<_>>>()?;
                Ok(object([
                    ("parameter", int(p.ordinal)),
                    ("name", string(&ast.get(p.declaration).name)),
                    ("tag", string(&p.tag)),
                    (
                        "nullable",
                        Value::Bool(p.value_type.nullability == EffectiveNullability::Nullable),
                    ),
                    ("reads", Value::Array(reads)),
                ]))
            })
            .collect::<Raises<Vec<_>>>()?;
        document.push(("parameters", Value::Array(parameters)));
        let owners: Vec<_> = match &artifact.ast.stages {
            Some(stages) => {
                let owners = stages.counts().iter().map(|(owner, _)| owner);
                owners.map(|owner| Some(owner.clone())).collect()
            }
            None => (one_stage_counts(&artifact.ast).iter())
                .map(|(subject, _)| subject_of(subject))
                .collect::<Raises<_>>()?,
        };
        let obligations = (counts(&artifact.ast).into_iter().zip(owners).enumerate())
            .map(|(i, ((parameter, _), owner))| {
                object([
                    ("obligation", int(i as i64)),
                    ("kind", string("structural_count_interval")),
                    ("subject", _ref(owner.as_deref())),
                    ("parameters", Value::Array(vec![int(parameter)])),
                ])
            })
            .collect();
        document.push(("binding_obligations", Value::Array(obligations)));
    }
    let mut bytes = contract::canonical(&object_of(document))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// The verified plan of a check; a blocked one has none (`AttributeError` in Python, whose
/// reads of plan fields fail on it).
fn verified_plan(checked: &ProjectSQLPlanVerification) -> Raises<Arc<ProjectSQLPlan>> {
    match &checked.plan {
        PlanOrUnavailable::ProjectSQLPlan(plan) => Ok(plan.clone()),
        PlanOrUnavailable::ProjectSQLPlanUnavailable(_) => Err(Raised::new(
            "AttributeError",
            "'ProjectSQLPlanUnavailable' object has no attribute",
        )),
    }
}

/// `json.loads` of canonical bytes this module or the contract reader wrote.
fn load_json(bytes: &[u8]) -> Value {
    let text = std::str::from_utf8(bytes).expect("canonical UTF-8");
    pyvalue::json_read::loads(
        &PyStr::from(text),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .expect("canonical JSON")
}

/// Python truthiness of an optional JSON value.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Int(n)) => n.decimal_unlimited() != "0",
        Some(Value::Float(f)) => *f != 0.0,
        Some(Value::Str(s)) => !s.as_str().is_some_and(str::is_empty),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(items)) => !items.is_empty(),
    }
}

/// `value | {key: item}` of a JSON object: replace in place, else append.
fn set(value: &mut Value, key: &str, item: Value) {
    let Value::Object(items) = value else {
        unreachable!("a representation is an object")
    };
    match items
        .iter_mut()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
    {
        Some((_, slot)) => *slot = item,
        None => items.push((Key::Str(PyStr::from(key)), item)),
    }
}

fn object_of(items: Vec<(&str, Value)>) -> Value {
    Value::Object(
        items
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// `_location` of an object with the five position attributes.
fn location_value(path: Option<&PyStr>, numbers: [Option<i64>; 4]) -> Value {
    let number = |n: Option<i64>| n.map_or(Value::Null, int);
    object([
        ("path", path.map_or(Value::Null, string)),
        ("line", number(numbers[0])),
        ("column", number(numbers[1])),
        ("end_line", number(numbers[2])),
        ("end_column", number(numbers[3])),
    ])
}

/// `asdict(diagnostic)`.
fn diagnostic_value(diagnostic: &Diagnostic) -> Value {
    let at = &diagnostic.location;
    object([
        ("code", string(&diagnostic.code)),
        ("severity", string(diagnostic.severity.value())),
        ("message", string(&diagnostic.message)),
        (
            "location",
            location_value(
                at.path.as_ref(),
                [Some(at.line), Some(at.column), at.end_line, at.end_column],
            ),
        ),
        (
            "suggestion",
            diagnostic.suggestion.as_ref().map_or(Value::Null, string),
        ),
    ])
}

/// `getattr(expression, "port", None)`.
fn expression_port(expression: &ProjectSQLExpression) -> Option<Arc<Ref>> {
    match expression {
        E::ProjectSQLReference(e) => Some(e.port.clone()),
        E::ProjectSQLJoinedReference(e) => Some(e.port.clone()),
        E::ProjectSQLMatchReference(e) => Some(e.port.clone()),
        E::ProjectSQLAnyReference(e) => e.port.clone(),
        E::ProjectSQLListOperation(e) => Some(e.port.clone()),
        E::ProjectSQLResultReference(e) => Some(e.port.clone()),
        E::ProjectSQLWindowReference(e) => Some(e.port.clone()),
        _ => None,
    }
}

/// Python `==` of two literal values as `DuckDBLiteral`'s dataclass equality compares them.
fn literal_eq(left: &PyValue, right: &PyValue) -> bool {
    match (left, right) {
        (PyValue::Float(a), PyValue::Float(b)) => a == b,
        // shortcut: cross-type numeric equality (1 == 1.0 == True) is unreachable here: both
        // ASTs come from `_expected_ast` over one plan; compare numerically if an artifact can
        // ever be built elsewhere.
        _ if std::mem::discriminant(left) == std::mem::discriminant(right) => {
            same_value(left, right).unwrap_or(false)
        }
        _ => false,
    }
}

fn term_eq(left: &Term, right: &Term) -> bool {
    match (left, right) {
        (Term::StatementTime, Term::StatementTime) => true,
        (Term::StatementDate, Term::StatementDate) => true,
        (Term::DuckDBRead(a), Term::DuckDBRead(b)) => a == b,
        (Term::DuckDBLiteral(a), Term::DuckDBLiteral(b)) => literal_eq(&a.value, &b.value),
        (Term::DuckDBParameter(a), Term::DuckDBParameter(b)) => a == b,
        _ => false,
    }
}

fn computed_eq(left: &DuckDBComputed, right: &DuckDBComputed) -> bool {
    left.operator == right.operator
        && left.decimal_inputs == right.decimal_inputs
        && left.digits == right.digits
        && left.tag == right.tag
        && left.operands.len() == right.operands.len()
        && left
            .operands
            .iter()
            .zip(&right.operands)
            .all(|(a, b)| term_eq(a, b))
}

fn order_eq(left: &DuckDBOrderKey, right: &DuckDBOrderKey) -> bool {
    left.field == right.field
        && left.function == right.function
        && left.extra_fields == right.extra_fields
        && left.descending == right.descending
        && left.nulls_first == right.nulls_first
        && match (&left.computed, &right.computed) {
            (None, None) => true,
            (Some(DuckDBOrderValue::Output(a)), Some(DuckDBOrderValue::Output(b))) => a == b,
            (Some(DuckDBOrderValue::Hidden(a)), Some(DuckDBOrderValue::Hidden(b))) => {
                computed_eq(a, b)
            }
            _ => false,
        }
}

fn predicate_eq(left: &Predicate, right: &Predicate) -> bool {
    match (left, right) {
        (Predicate::Scalar(a), Predicate::Scalar(b)) => computed_eq(a, b),
        (Predicate::DuckDBComparison(a), Predicate::DuckDBComparison(b)) => {
            term_eq(&a.left, &b.left) && a.operator == b.operator && term_eq(&a.right, &b.right)
        }
        (
            Predicate::FieldTest {
                test: a,
                read: ra,
                options: oa,
            },
            Predicate::FieldTest {
                test: b,
                read: rb,
                options: ob,
            },
        ) => {
            a == b
                && ra == rb
                && oa.len() == ob.len()
                && oa.iter().zip(ob).all(|(x, y)| match (x, y) {
                    (None, None) => true,
                    (Some(x), Some(y)) => term_eq(x, y),
                    _ => false,
                })
        }
        (Predicate::DuckDBNullTest(a), Predicate::DuckDBNullTest(b)) => a == b,
        (Predicate::DuckDBLogic(a), Predicate::DuckDBLogic(b)) => {
            a.operator == b.operator
                && a.operands.len() == b.operands.len()
                && a.operands
                    .iter()
                    .zip(&b.operands)
                    .all(|(x, y)| predicate_eq(x, y))
        }
        _ => false,
    }
}

/// `left == right` of two statements (dataclass equality: literals compare by value).
fn select_eq(left: &DuckDBSelect, right: &DuckDBSelect) -> bool {
    let optional = |a: &Option<Predicate>, b: &Option<Predicate>| match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => predicate_eq(a, b),
        _ => false,
    };
    left.relation == right.relation
        && left.stages == right.stages
        && left.distinct == right.distinct
        && left.columns.len() == right.columns.len()
        && left.columns.iter().zip(&right.columns).all(|(a, b)| {
            a.field == b.field
                && a.label == b.label
                && a.function == b.function
                && a.extra_fields == b.extra_fields
                && match (&a.value, &b.value) {
                    (None, None) => true,
                    (Some(a), Some(b)) => computed_eq(a, b),
                    _ => false,
                }
        })
        && optional(&left.r#where, &right.r#where)
        && left.group_by == right.group_by
        && optional(&left.having, &right.having)
        && left.order_by.len() == right.order_by.len()
        && (left.order_by.iter().zip(&right.order_by)).all(|(a, b)| order_eq(a, b))
        && left.limit == right.limit
        && left.parameters == right.parameters
        && left.joins == right.joins
        && left.decimal_sums == right.decimal_sums
        && left.zero_sums == right.zero_sums
        && left.float_aggregates == right.float_aggregates
        && left.float_keys == right.float_keys
        && left.float_picks == right.float_picks
}

/// The exception classes `verify_artifact` turns into `False`.
fn caught(raised: &Raised) -> bool {
    matches!(
        raised.class,
        "AttributeError"
            | "KeyError"
            | "IndexError"
            | "LookupError"
            | "TypeError"
            | "ValueError"
            | "UnicodeError"
            | "UnicodeEncodeError"
            | "UnicodeDecodeError"
    )
}

fn decimal_rules() -> DecimalRules {
    #[cfg(test)]
    if crate::_project::seam::WIDER_DECIMAL_RULES.get() {
        return DecimalRules {
            arithmetic: |operator, inputs| {
                (EMISSION.arithmetic)(operator, inputs).map(|(p, s)| (p + 1, s))
            },
            branches: |values| (EMISSION.branches)(values).map(|(p, s)| (p + 1, s)),
            rounded: |value, places| (EMISSION.rounded)(value, places).map(|(p, s)| (p + 1, s)),
        };
    }
    EMISSION
}

/// The code of a statement refusal of rules 5 to 8.3.
fn refusal_code(rule: f64) -> &'static str {
    if rule == relations::TOO_FINE {
        "PIE-B1002"
    } else {
        "PIE-B1003"
    }
}

/// py: `_project/project_duckdb_emission.py:1785`
/// The adapter's artifact verifier: the artifact is exactly what the current plan and
/// contract build, render and document.
pub fn verify_artifact(ast: &Ast, artifact: &DuckDBArtifact) -> Raises<bool> {
    let check = || match verify(ast, artifact) {
        Ok(true) => Ok(()),
        Err(raised) if caught(&raised) => Err(Ok(false)),
        found => Err(found),
    };
    (artifact.proven)
        .once("project_duckdb_emission.verify_artifact", check)
        .map_or_else(|found| found, |()| Ok(true))
}

fn verify(ast: &Ast, artifact: &DuckDBArtifact) -> Raises<bool> {
    let PlanOrUnavailable::ProjectSQLPlan(plan) = &artifact.checked.plan else {
        return Ok(false);
    };
    let mut values = _Values::written(ast, plan, &artifact.ast);
    values.decimal_rules = VERIFICATION;
    let expected = match relations::build(&values, &artifact.contract) {
        (Ok(stages), settled, _) if settled || !_Rules::one_stage(ast, artifact, plan)? => {
            stages.select(plan, artifact.ast.early)
        }
        _ => {
            if values
                .chain
                .as_ref()
                .is_none_or(|chain| chain.len() != plan.input_uses.len())
            {
                return Ok(false);
            }
            _expected_ast(&values, &artifact.contract)?
        }
    };
    let written = (artifact.sql.clone(), artifact.tokens.clone());
    if !select_eq(&artifact.ast, &expected)
        || !ast_rules_hold(&artifact.ast, values.width, &_labels(plan))
        || (expected.stages.is_none() && artifact.ast.nodes() != values.nodes()?)
        || render(&artifact.ast) != written
        // Literals compare by value, 1, 1.0 and True alike, -0.0 and 0.0 alike; their SQL
        // does not.
        || render(&expected) != written
    {
        return Ok(false);
    }
    Ok(_document(ast, artifact)? == artifact.document)
}

/// py: `_project/project_duckdb_emission.py:1812`
/// Rules 1-33 over one verified plan and the contract bytes; `rewrites`: a rule set other than
/// `off` was asked for (rule 3a).
pub fn emit_duckdb_sql(
    ast: &Ast,
    checked: &Arc<ProjectSQLPlanVerification>,
    data: &[u8],
    policy: ProjectSQLLiteralPolicy,
    rewrites: bool,
    read_sources_only: bool,
) -> Raises<Arc<DuckDBEmission>> {
    let emit = |early| {
        emitted(
            ast,
            checked,
            data,
            policy,
            rewrites,
            read_sources_only,
            early,
        )
    };
    let early = emit(true)?;
    // The tests that stand there again can take a document past a limit. So can the stages that
    // `loses_fields` asks for, which also take fewer tests in one condition.
    if early.blockers.is_empty() {
        return Ok(early);
    }
    emit(false)
}

/// `emit_duckdb_sql`, `early` with the tests that the SQL makes earlier than the query.
fn emitted(
    ast: &Ast,
    checked: &Arc<ProjectSQLPlanVerification>,
    data: &[u8],
    policy: ProjectSQLLiteralPolicy,
    rewrites: bool,
    read_sources_only: bool,
    early: bool,
) -> Raises<Arc<DuckDBEmission>> {
    let diagnostics = &checked.completed.diagnostics;
    let contract = match read_duckdb_contract(ast, checked, data, read_sources_only) {
        DuckDBContractOrList::List(errors) => {
            let mut outcome = DuckDBEmission::new("INPUT_REJECTED", diagnostics);
            outcome.cli_errors = errors;
            outcome.family = None;
            return Ok(Arc::new(outcome));
        }
        DuckDBContractOrList::DuckDBContract(contract) => contract,
    };
    let blocked = |code: &str, detail: &str| {
        let mut outcome = DuckDBEmission::new("BLOCKED", diagnostics);
        outcome.blockers = vec![Arc::new(Blocker::new(
            code,
            detail,
            BlockerSubject::Other,
            None,
        ))];
        Ok(Arc::new(outcome))
    };
    let rules = _Rules::new(ast, checked, &contract, policy, rewrites, early)?;
    // Stages hold only the outputs that are read; the plan holds them all.
    let excess = match (&rules.stages, &rules.plan) {
        (Some(stages), _) => {
            (stages.literal_bytes() > rules.limits.sql_bytes).then_some("sql_byte_limit_exceeded")
        }
        (None, Some(plan)) => literal_text_excess(ast, plan, &rules.limits),
        (None, None) => None,
    };
    if let Some(detail) = excess {
        return blocked("PIE-B1007", detail);
    }
    let blockers = rules.blockers();
    if !blockers.is_empty() {
        let mut outcome = DuckDBEmission::new("BLOCKED", diagnostics);
        outcome.blockers = blockers;
        return Ok(Arc::new(outcome));
    }
    let plan = verified_plan(checked)?;
    let select = match &rules.stages {
        Some(stages) => stages.select(&plan, early),
        None => _expected_ast(rules.values(), &contract)?,
    };
    let values = rules.values();
    if !ast_rules_hold(&select, values.width, &_labels(&plan))
        || (select.stages.is_none() && select.nodes() != values.nodes()?)
    {
        return blocked("PIE-B1008", "internal_plan_ast_correspondence");
    }
    let (sql, tokens) = render(&select);
    if sql.len() as i64 > rules.limits.sql_bytes {
        return blocked("PIE-B1007", "sql_byte_limit_exceeded");
    }
    let build = |document: Vec<u8>| DuckDBArtifact {
        checked: checked.clone(),
        contract: contract.clone(),
        policy,
        source_map: rules.source_map.clone().expect("rules read the source map"),
        assessment: rules.assessment.clone().expect("rules read the assessment"),
        ast: select.clone(),
        sql: sql.clone(),
        tokens: tokens.clone(),
        document,
        proven: Default::default(),
    };
    let artifact = build(_document(ast, &build(Vec::new()))?);
    if !verify_artifact(ast, &artifact)? {
        return blocked("PIE-B1008", "internal_artifact_correspondence");
    }
    if artifact.document.len() as i64 > rules.limits.artifact_bytes {
        return blocked("PIE-B1007", "artifact_byte_limit_exceeded");
    }
    let mut outcome = DuckDBEmission::new("VERIFIED", diagnostics);
    outcome.artifact = Some(Arc::new(artifact));
    Ok(Arc::new(outcome))
}

/// py: `_project/project_duckdb_emission.py:1869`
/// A VERIFIED document whose artifact verifies afresh, else the failure document, with the
/// DuckDB suggestions.
pub fn serialize_duckdb_emission(ast: &Ast, outcome: &DuckDBEmission) -> Raises<Vec<u8>> {
    let replaced;
    let mut outcome = outcome;
    if outcome.status == "VERIFIED" {
        if let Some(artifact) = &outcome.artifact
            && outcome.blockers.is_empty()
            && outcome.cli_errors.is_empty()
            // shortcut: `outcome.diagnostics is artifact.checked.completed.diagnostics` is
            // compared object by object (the outcome holds a copy of the vector); hold an
            // `Arc<Vec<_>>` if a caller ever builds an equal vector of the same objects.
            && same_diagnostics(&outcome.diagnostics, &artifact.checked.completed.diagnostics)
            && verify_artifact(ast, artifact)?
        {
            return Ok(artifact.document.clone());
        }
        let mut blocked = DuckDBEmission::new("BLOCKED", &outcome.diagnostics);
        blocked.blockers = vec![Arc::new(Blocker::new(
            "PIE-B1008",
            "internal_artifact_correspondence",
            BlockerSubject::Other,
            None,
        ))];
        replaced = blocked;
        outcome = &replaced;
    }
    let code_known = |code: &str| CODES.iter().any(|(k, _)| *k == code);
    if !matches!(outcome.status.as_str(), "INPUT_REJECTED" | "BLOCKED")
        || outcome.artifact.is_some()
        || (outcome.status == "INPUT_REJECTED") != !outcome.cli_errors.is_empty()
        || (outcome.status == "BLOCKED" && outcome.blockers.is_empty())
        || outcome.blockers.iter().any(|b| !code_known(&b.code))
    {
        return Err(Raised::value_error("Invalid emission failure branch."));
    }
    let mut blockers: IndexMap<Vec<u8>, Value> = IndexMap::new();
    for blocker in &outcome.blockers {
        let reason = CODES
            .iter()
            .find(|(k, _)| *k == blocker.code)
            .map(|(_, v)| *v)
            .expect("a known code");
        let item = object([
            ("code", string(&blocker.code)),
            ("reason", string(reason)),
            (
                "suggestion",
                string(
                    (blocker.suggestion.clone())
                        .unwrap_or_else(|| suggestion(&blocker.code, &blocker.detail)),
                ),
            ),
            (
                "subject",
                object([
                    ("reference", subject_ref(&blocker.subject)),
                    ("detail", string(&blocker.detail)),
                ]),
            ),
            ("location", _location(blocker.location.as_ref())),
            (
                "related",
                Value::Array(
                    blocker
                        .related
                        .iter()
                        .map(|l| _location(l.as_ref()))
                        .collect(),
                ),
            ),
        ]);
        blockers.entry(contract::canonical(&item)?).or_insert(item);
    }
    let cli_errors = outcome
        .cli_errors
        .iter()
        .map(|e| {
            object([
                ("kind", string(&e.kind)),
                ("message", string(&e.message)),
                ("path", e.path.as_ref().map_or(Value::Null, string)),
            ])
        })
        .collect();
    let mut bytes = contract::canonical(&object([
        ("format", string(FORMAT)),
        ("status", string(&outcome.status)),
        ("artifact", Value::Null),
        ("blockers", Value::Array(blockers.into_values().collect())),
        (
            "diagnostics",
            Value::Array(
                outcome
                    .diagnostics
                    .iter()
                    .map(|d| diagnostic_value(d))
                    .collect(),
            ),
        ),
        ("cli_errors", Value::Array(cli_errors)),
    ]))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn same_diagnostics(left: &[Arc<Diagnostic>], right: &[Arc<Diagnostic>]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// py: `_project/project_duckdb_emission.py:1923`
/// The live query of a VERIFIED DuckDB document and the installed code identity it was
/// compiled with; the `duckdb_arrow` route executes it.
pub struct DuckDBTemplate {
    pub emission: Arc<DuckDBArtifact>,
    pub compatibility: Vec<CompiledValue>,
}
pyvalue::identity_eq!(DuckDBTemplate);
impl std::fmt::Debug for DuckDBTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.__repr__())
    }
}

/// `query_facts` of a template: module, kind, name, family, release, literal policy, slot tags
/// and the header parameters as (name, tag, nullable).
pub type TemplateFacts = (
    PyStr,
    String,
    String,
    String,
    String,
    String,
    Vec<String>,
    Vec<(String, String, bool)>,
);

impl DuckDBTemplate {
    /// py: line 1930
    pub fn __repr__(&self) -> String {
        "DuckDBTemplate(emission=...)".to_owned()
    }
    /// py: line 1933
    /// Module, kind, name, family, release, literal policy, slot tags and header parameters,
    /// as `query_facts` gives them on the other targets.
    pub fn facts(&self, ast: &Ast) -> Raises<TemplateFacts> {
        let checked = &self.emission.checked;
        let owner = &checked.selected_owner;
        let module = checked
            .completed
            .semantic_result
            .modules
            .get(owner.module_position as usize)
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        let plan = verified_plan(checked)?;
        Ok((
            module.path.clone(),
            owner.identity.declaration_kind.value().to_owned(),
            occ_def_name(ast, &owner.definition)
                .unwrap_or_default()
                .to_owned(),
            FAMILY.to_owned(),
            self.emission.contract.release.clone(),
            "preserve".to_owned(),
            Vec::new(),
            plan.parameters
                .iter()
                .map(|p| {
                    (
                        ast.get(p.declaration).name.clone(),
                        p.tag.clone(),
                        p.value_type.nullability == EffectiveNullability::Nullable,
                    )
                })
                .collect(),
        ))
    }
}

/// py: `_project/project_duckdb_emission.py:1957`
/// The live template of a VERIFIED outcome whose artifact verifies afresh; None for any other
/// status (the command's failure document). `compatibility` is the composition root's
/// `project_compiled_loading.supported_compatibility()` (crate-dag 4.2, context value).
pub fn prepare_duckdb_live_template(
    ast: &Ast,
    outcome: &DuckDBEmission,
    compatibility: &[CompiledValue],
) -> Raises<Option<Arc<DuckDBTemplate>>> {
    let (true, Some(artifact)) = (outcome.status == "VERIFIED", &outcome.artifact) else {
        return Ok(None);
    };
    if !verify_artifact(ast, artifact)? {
        return Err(Raised::value_error("BINDING_ARTIFACT"));
    }
    Ok(Some(Arc::new(DuckDBTemplate {
        emission: artifact.clone(),
        compatibility: compatibility.to_vec(),
    })))
}

/// py: `_project/project_duckdb_emission.py:1970`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBSourceField {
    /// The field's number across the declared fields of all sources: the SQL reads the captured
    /// column as `"c<number>"`.
    pub number: i64,
    pub column: String,
    pub tag: String,
    pub nullable: bool,
    pub bounds: Option<(i64, i64)>,
    pub max_characters: Option<i64>,
    pub decimal: Option<(i64, i64)>,
    /// The least and the greatest value that a `Decimal` field's contract declares, in units of
    /// its last place.
    pub decimal_bounds: (Option<i128>, Option<i128>),
}

/// py: `_project/project_duckdb_emission.py:1985`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBSource {
    pub key: String,
    /// Only the fields that the statement reads (`read_values`) and those of the keys in `unique`.
    pub fields: Vec<std::sync::Arc<crate::_project::project_duckdb_emission::DuckDBSourceField>>,
    /// The keys on which the statement relies, each as its fields' numbers.
    pub unique: Vec<Vec<i64>>,
}

/// A field of the result: its label, logical type, nullability and digits.
pub type ResultField = (String, String, bool, Option<(i64, i64)>);

/// py: `_project/project_duckdb_emission.py:1997`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBExecutionFacts {
    pub sources: Vec<std::sync::Arc<crate::_project::project_duckdb_emission::DuckDBSource>>,
    pub sql: String,
    pub result: Vec<ResultField>,
    /// The fields of the rows of each [`COLLECTION`] in `result`, by its position.
    pub elements: BTreeMap<usize, Vec<ResultField>>,
    /// The size statements of the stages with lists ([`relations::list_sizes`]), in the order in
    /// which each may run, and the parameter of each of their placeholders.
    pub list_sizes: Vec<(String, Vec<i64>, i64)>,
    pub parameters: Vec<(String, String, bool, Option<(i64, i64)>)>,
    pub placeholders: Vec<i64>,
    pub counts: Vec<CountBounds>,
    /// DuckDB's `threads` unless the call names a number: 1 for a statement that rounds sums, whose
    /// last bits depend on the order in which the rows are added.
    pub threads: i64,
}

/// Whether the statement adds binary64 values: a `Float` aggregate or window other than those that
/// pick a value of the rows, or that divide two row counts.
fn rounds_sums(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    let float = |value: &ValueType| _logical(value).is_some_and(|(tag, _)| tag == "Float");
    let exact = |name: &str| {
        matches!(
            name,
            "min"
                | "max"
                | "first"
                | "last"
                | "median"
                | "quantile"
                | "first_value"
                | "last_value"
                | "nth_value"
                | "lag"
                | "lead"
                | "percent_rank"
                | "cume_dist"
        )
    };
    (plan.aggregates.iter())
        .any(|a| float(&a.value_type) && !exact(&relations::aggregate_name(ast, a)))
        || (plan.windows.iter()).any(|w| float(&w.value_type) && !exact(&w.function.name))
}

/// A field that a statement reads as `"c<number>"`, of the logical type `tag`, as its contract
/// entry describes it.
///
/// # Errors
/// What an entry that the contract reader did not accept raises.
pub fn source_field(
    number: i64,
    column: &str,
    tag: &str,
    representation: &Value,
) -> Raises<DuckDBSourceField> {
    let binding = || Raised::value_error("BINDING_ARTIFACT");
    let key_error = |key: &str| Raised::new("KeyError", &format!("'{key}'"));
    let domain = get(representation, "domain").ok_or_else(|| key_error("domain"))?;
    let Some(Value::Bool(nullable)) = get(representation, "nullable") else {
        return Err(binding());
    };
    let bound = |key: &str| -> Raises<i64> {
        int_value(get(domain, key)).ok_or_else(|| Raised::value_error("int bound"))
    };
    let number_of = |key: &str| -> Raises<i64> {
        match get(domain, key) {
            Some(Value::Int(n)) => n
                .decimal_unlimited()
                .parse()
                .map_err(|_| Raised::value_error("int bound")),
            _ => Err(key_error(key)),
        }
    };
    Ok(DuckDBSourceField {
        number,
        column: column.to_owned(),
        tag: tag.to_owned(),
        nullable: *nullable,
        bounds: if tag == "Int" {
            Some((bound("min")?, bound("max")?))
        } else {
            None
        },
        max_characters: if tag == "Text" {
            Some(number_of("max_characters")?)
        } else {
            None
        },
        decimal: if tag == "Decimal" {
            Some((number_of("precision")?, number_of("scale")?))
        } else {
            None
        },
        decimal_bounds: _decimal_bounds(domain),
    })
}

/// py: `_project/project_duckdb_emission.py:2012`
/// The facts of a live template whose artifact verifies afresh; any other value is
/// BINDING_ARTIFACT.
pub fn execution_facts(ast: &Ast, template: &DuckDBTemplate) -> Raises<Arc<DuckDBExecutionFacts>> {
    let binding = || Raised::value_error("BINDING_ARTIFACT");
    if !verify_artifact(ast, &template.emission)? {
        return Err(binding());
    }
    let artifact = &template.emission;
    let plan = verified_plan(&artifact.checked)?;
    let values = _Values::written(ast, &plan, &artifact.ast);
    let key_error = |key: &str| Raised::new("KeyError", &format!("'{key}'"));
    let statement = read_values(&plan);
    let mut sources = Vec::new();
    let relied = relied_keys(ast, &plan, &[])?;
    for (_, source, reads) in values.chain.iter().flatten() {
        let ports = _ports(&plan, source);
        let numbers: Vec<i64> = reads.iter().map(|port| values.number(port)).collect();
        let entry = _entry(&artifact.contract, source)?;
        let position = (plan.sources.iter())
            .position(|own| Arc::ptr_eq(own, source))
            .ok_or_else(binding)?;
        let unique = (relied[position].iter())
            .map(|key| (key.iter().map(|&field| numbers.get(field).copied())).collect())
            .collect::<Option<Vec<Vec<i64>>>>()
            .ok_or_else(binding)?;
        let mut declared = entry.fields.clone();
        declared.sort_by_key(|f| f.ordinal);
        let mut fields = Vec::new();
        for field in declared {
            let position = usize::try_from(field.ordinal).ok();
            let (port, read, at) = position
                .and_then(|k| Some((ports.get(k)?, reads.get(k)?, *numbers.get(k)?)))
                .ok_or_else(|| Raised::new("IndexError", "list index out of range"))?;
            if !statement.contains(read.r#ref()) && !unique.iter().any(|key| key.contains(&at)) {
                continue;
            }
            let tag = _type_name(port).ok_or_else(binding)?;
            let read = source_field(at, &field.column, &tag, &field.representation)?;
            fields.push(Arc::new(read));
        }
        sources.push(Arc::new(DuckDBSource {
            key: entry.name.clone(),
            fields,
            unique,
        }));
    }
    let document = load_json(&artifact.document);
    let column = |c: &Value| -> Raises<ResultField> {
        let logical = get(c, "logical_type").ok_or_else(|| key_error("logical_type"))?;
        let text_of = |v: Option<&Value>| text(v).map(str::to_owned);
        let list = get(logical, "element").is_some();
        let (Some(label), Some(tag), Some(Value::Bool(nullable))) = (
            text_of(get(c, "label")),
            text_of(get(logical, if list { "kind" } else { "name" })),
            get(c, "nullable"),
        ) else {
            return Err(binding());
        };
        let pair = match get(logical, "parameters") {
            Some(Value::Null) | None => None,
            Some(parameters) => {
                let part = |key: &str| match get(parameters, key) {
                    Some(Value::Int(n)) => n.decimal_unlimited().parse().map_err(|_| binding()),
                    _ => Err(key_error(key)),
                };
                Some((part("precision")?, part("scale")?))
            }
        };
        if !(computed_type(&tag) || data_column(&tag)) || (tag == "Decimal") == pair.is_none() {
            return Err(binding());
        }
        Ok((label, tag, *nullable, pair))
    };
    let columns = match get(&document, "columns") {
        Some(Value::Array(items)) => items,
        _ => return Err(key_error("columns")),
    };
    let result = columns.iter().map(column).collect::<Raises<Vec<_>>>()?;
    let mut elements = BTreeMap::new();
    for (at, c) in columns.iter().enumerate() {
        if let Some(Value::Array(fields)) = get_opt(get(c, "logical_type"), "element") {
            let fields = fields.iter().map(column).collect::<Raises<Vec<_>>>()?;
            elements.insert(at, fields);
        }
    }
    let mut bound: Vec<(i64, i64)> = Vec::new();
    if let Some(Value::Array(uses)) = get(&document, "parameter_uses") {
        for u in uses {
            let index = |v: Option<&Value>| match v {
                Some(Value::Int(n)) => n.decimal_unlimited().parse::<i64>().ok(),
                _ => None,
            };
            let (Some(server), Some(parameter)) = (
                index(get(u, "server_index")),
                index(get_opt(get(u, "owner"), "parameter")),
            ) else {
                return Err(key_error("server_index"));
            };
            match bound.iter_mut().find(|(k, _)| *k == server) {
                Some(slot) => slot.1 = parameter,
                None => bound.push((server, parameter)),
            }
        }
    }
    bound.sort_by_key(|(k, _)| *k);
    let headers = template.facts(ast)?.7;
    if headers.len() != plan.parameters.len() {
        return Err(Raised::value_error("zip() arguments differ in length"));
    }
    Ok(Arc::new(DuckDBExecutionFacts {
        sources,
        sql: std::str::from_utf8(&artifact.sql)
            .map_err(|_| Raised::new("UnicodeDecodeError", "invalid utf-8"))?
            .to_owned(),
        result,
        elements,
        list_sizes: relations::list_sizes(&values, &artifact.contract).ok_or_else(binding)?,
        parameters: headers
            .into_iter()
            .zip(&plan.parameters)
            .map(|((name, tag, nullable), p)| (name, tag, nullable, p.decimal))
            .collect(),
        placeholders: bound.into_iter().map(|(_, parameter)| parameter).collect(),
        threads: if rounds_sums(ast, &plan) {
            1
        } else {
            THREADS_DEFAULT
        },
        counts: counts(&artifact.ast),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_joined_fields_follow_the_last_join_at_or_before_them() {
        let join = |kind: &str, start| {
            Arc::new(DuckDBJoin {
                kind: kind.to_owned(),
                start,
                asof: false,
                on: Vec::new(),
            })
        };
        let joins = [join("INNER", 2), join("LEFT", 5)];
        assert!(!null_extended(&joins, 0));
        assert!(!null_extended(&joins, 3));
        assert!(null_extended(&joins, 5));
        assert!(null_extended(&joins, 9));
        assert!(!null_extended(&[], 0));
    }

    #[test]
    fn negation_and_bounds_keep_python_values() {
        let int = |text: &str| LiteralValue::Int(PyInt::from(text.parse::<i64>().unwrap()));
        assert!(matches!(negated(&int("5")), PyValue::Int(n) if n.decimal_unlimited() == "-5"));
        assert!(matches!(negated(&int("-5")), PyValue::Int(n) if n.decimal_unlimited() == "5"));
        assert!(
            matches!(negated(&LiteralValue::Float(0.0)), PyValue::Float(f) if f.is_sign_negative())
        );
        let zero = PyDecimal::from_tuple(false, "0", -2).unwrap();
        assert_eq!(copy_negate(&zero).as_tuple().0, 1);
        assert_eq!(
            int_value(Some(&string("-9223372036854775808"))),
            Some(i64::MIN)
        );
        assert_eq!(int_value(Some(&string("9223372036854775808"))), None);
        assert_eq!(int_value(Some(&Value::Int(PyInt::from(7)))), Some(7));
    }
}
