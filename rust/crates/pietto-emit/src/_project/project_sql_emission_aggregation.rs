//! Mirror of `pietto._project.project_sql_emission_aggregation` (`src/pietto/_project/project_sql_emission_aggregation.py`, 2974 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, NullOrder, Span};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLDefinition, ProjectSQLPlan, ProjectSQLPlanRef as Ref, ProjectSQLPort,
    ProjectSQLSelectBlock, entry_owner,
};
use pietto_plan::_project::project_sql_plan_aggregation::{
    self as plan_aggregation, Aggregate, ProjectSQLAggregate, ProjectSQLAggregateEmptyInput,
    ProjectSQLAggregateProjection, ProjectSQLAggregation, ProjectSQLGroupKey,
};
use pietto_plan::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as OperatorOccurrence;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OwnerDefinition;

use pietto_plan::_project::project_sql_plan_expressions::{
    self as plan_expressions, ProjectSQLStagePort,
};

use crate::_project::project_sql_emission_ast::{OrCompiled, SQLSymbol};
use crate::_project::project_sql_emission_durations as durations;
use crate::_project::project_sql_emission_enums as enums;
use crate::_project::project_sql_emission_grouping_sets as grouping_sets;
use crate::_project::project_sql_emission_rows::{self as rows, Realization};
use crate::_project::project_sql_emission_scopes as scopes;
use crate::_project::project_sql_emission_sets as sets;
use crate::py::BoolOrStr;
use pietto_plan::_project::project_sql_plan::CompiledSQLPort;
use pietto_project_base::_project::project_compiled_schema::{
    AVERAGE_PARTS, Address, Record, SchemaError, Value, aggregate_function, compiled_flag_keys,
    compiled_grouping_sets,
};
use pietto_project_core::_project::project_completed_semantics::{_Compiled, _CompiledRecords};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pietto_semantic::semantic::aggregates::fewer_digits;
use pietto_semantic::semantic::decimal_types::{Computed, DecimalType};
use pietto_semantic::semantic::grouping_sets::{Chain, flag_places};
use pietto_sql::sql::quantiles::{self, Between};
use pietto_sql::sql::render::ONE_ZERO;

/// py: `_project/project_sql_emission_aggregation.py:29`
pub const SPELLING: &[(&str, &str)] = &[
    ("count", "COUNT"),
    ("count_distinct", "COUNT"),
    ("sum", "SUM"),
    ("avg", "AVG"),
    ("min", "MIN"),
    ("max", "MAX"),
    ("string_agg", "string_agg"),
    ("stddev", "VAR_SAMP"),
    ("variance", "VAR_SAMP"),
    ("pvariance", "VAR_POP"),
    ("pstdev", "VAR_POP"),
    ("median", "PERCENTILE_CONT"),
    ("quantile", "PERCENTILE_CONT"),
    ("filtered_count", "COUNT"),
    ("filtered_sum", "SUM"),
    ("count_distinct_tuple", "COUNT"),
    ("group_any", "COUNT"),
    ("group_all", "COUNT"),
    ("first", "ARRAY_AGG"),
    ("last", "ARRAY_AGG"),
    ("grouping", "GROUPING"),
    ("grouping_id", "GROUPING"),
];

/// The most that the flags of 31 keys are as one number: PostgreSQL's GROUPING is an int4.
pub const FLAGS_MAX: i64 = i32::MAX as i64;

/// The flags of the keys that a grouping set totals.
pub const FLAG_FUNCTIONS: &[&str] = &["grouping", "grouping_id"];

/// py: `_project/project_sql_emission_aggregation.py:79`
pub const RANKED_SPELLING: &str = "MAX";

/// py: `_project/project_sql_emission_aggregation.py:82`
pub const SPREAD_FUNCTIONS: &[&str] = &["stddev", "variance", "pvariance", "pstdev"];

/// py: `_project/project_sql_emission_aggregation.py:84`
pub const ROOT_FUNCTIONS: &[&str] = &["stddev", "pstdev"];

/// py: `_project/project_sql_emission_aggregation.py:88`
pub const MYSQL_SPREAD_SPELLING: &[(&str, &str)] = &[
    ("stddev", "STDDEV_SAMP"),
    ("variance", "VAR_SAMP"),
    ("pvariance", "VAR_POP"),
    ("pstdev", "STDDEV_POP"),
];

/// py: `_project/project_sql_emission_aggregation.py:96`
pub const ORDERED_VALUE_FUNCTIONS: &[&str] = &["first", "last"];

/// py: `_project/project_sql_emission_aggregation.py:98`
pub const ORDERED_FUNCTIONS: &[&str] = &["string_agg", "first", "last"];

/// py: `_project/project_sql_emission_aggregation.py:100`
pub const QUANTILE_FUNCTIONS: &[&str] = &["median", "quantile"];

/// py: `_project/project_sql_emission_aggregation.py:103`
pub const GROUP_TEST_FUNCTIONS: &[&str] = &["group_any", "group_all"];

/// py: `_project/project_sql_emission_aggregation.py:104`
pub const FILTERED_FUNCTIONS: &[&str] =
    &["filtered_count", "filtered_sum", "group_any", "group_all"];

/// py: `_project/project_sql_emission_aggregation.py:107`
pub use crate::_project::project_sql_emission_rows::TARGET_CHECKED_BINARY64;

/// py: `_project/project_sql_emission_aggregation.py:108`
pub const DISTINCT_FUNCTIONS: &[&str] = &["count_distinct", "count_distinct_tuple"];

/// py: `_project/project_sql_emission_aggregation.py:109`
pub const COUNTING_FUNCTIONS: &[&str] = &["count", "count_distinct", "count_distinct_tuple"];

/// py: `_project/project_sql_emission_aggregation.py:110`
pub const EXTREMA_FUNCTIONS: &[&str] = &["min", "max"];

/// py: `_project/project_sql_emission_aggregation.py:115`
pub const MYSQL_WIDENED_EXTREMA: &[&[(&str, &str)]] =
    &[&[("kind", "my_smallint")], &[("kind", "my_int")]];

/// py: `_project/project_sql_emission_aggregation.py:118`
pub const COUNT_STORAGE: &[(&str, &str)] = &[("postgres", "pg_int8"), ("mysql", "my_bigint")];

/// py: `_project/project_sql_emission_aggregation.py:119`
pub const COUNT_MAX: i64 = i64::MAX;

/// py: `_project/project_sql_emission_aggregation.py:123`
pub const GROUPING_TAGS: &[&str] = &[
    "Int",
    "Bool",
    "Text",
    "Decimal",
    "Timestamp",
    "Date",
    "UUID",
    "Duration",
    "Instant",
    enums::TAG,
];

/// py: `_project/project_sql_emission_aggregation.py:126`
pub const TEXT_DOMAIN_KEYS: &[&str] = &["encoding", "collation", "padding"];

/// py: `_project/project_sql_emission_aggregation.py:127`
pub const DECIMAL_DOMAIN_KEYS: &[&str] = &["precision", "scale"];

/// py: `_project/project_sql_emission_aggregation.py:128`
pub const STAGE_KINDS: &[&str] = &[
    "let",
    "where",
    "aggregate",
    "satisfying",
    "window",
    "qualify",
    "projection",
];

/// py: `_project/project_sql_emission_aggregation.py:139`
/// `STAGE_ORDER[kind]`: the kind's position in `STAGE_KINDS`.
pub fn stage_order(kind: &str) -> Option<usize> {
    STAGE_KINDS.iter().position(|k| *k == kind)
}

/// py: `_project/project_sql_emission_aggregation.py:140`
pub const OPERATORS: &[(&str, &[&str])] = &[
    ("let", &[]),
    ("where", &["row_filter"]),
    ("aggregate", &["group_aggregate"]),
    ("satisfying", &["result_filter"]),
    ("window", &["window_evaluation"]),
    ("qualify", &["qualify"]),
    ("projection", &["final_projection"]),
];

/// `OPERATORS.get(kind)`.
pub fn operators(kind: &str) -> Option<&'static [&'static str]> {
    OPERATORS.iter().find(|(k, _)| *k == kind).map(|(_, v)| *v)
}

/// An operator occurrence's `kind.value` (both kind enums are StrEnums).
pub fn operator_kind(operator: &OperatorOccurrence) -> &'static str {
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind as Q;
    match operator {
        OperatorOccurrence::ProjectIRLogicalOperatorOccurrence(o) => o.kind.value(),
        OperatorOccurrence::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.kind {
            Q::ProjectIRLogicalOperatorKind(kind) => kind.value(),
            Q::ProjectIRQueryBlockOperatorExtensionKind(kind) => kind.value(),
        },
    }
}

/// `type(definition.entry.owner.definition) is SourceDef`.
pub fn is_source_definition(definition: &ProjectSQLDefinition) -> bool {
    matches!(
        entry_owner(&definition.entry).definition,
        OwnerDefinition::Definition(pietto_ast::ast_nodes::Definition::SourceDef(_))
    )
}

/// py: `_project/project_sql_emission_aggregation.py:149`
pub use crate::_project::project_sql_emission_sets::NULLABILITY as FIELD_NULLABILITY;

/// py: `_project/project_sql_emission_aggregation.py:154`
#[allow(non_snake_case)] // Python's table name (RS-6)
pub fn VALUE_NULLABILITY(
    nullability: pietto_semantic::semantic::model::EffectiveNullability,
) -> BoolOrStr {
    use pietto_semantic::semantic::model::EffectiveNullability as N;
    match nullability {
        N::NonNull => BoolOrStr::Bool(false),
        N::Nullable => BoolOrStr::Bool(true),
        N::Unknown => BoolOrStr::Str("unknown".to_owned()),
    }
}

/// py: `_project/project_sql_emission_aggregation.py:161`
pub use pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLResultReference;

/// py: `_project/project_sql_emission_aggregation.py:165`
pub const DEMAND_RULES: &[(&str, &str)] = &[
    ("aggregation", "R12"),
    ("group_key", "R12"),
    ("aggregate", "R13"),
    ("aggregate_projection", "R12"),
    ("aggregate_risk", "R12"),
];

/// py: `_project/project_sql_emission_aggregation.py:174`
pub const REPR_SCALAR_LIMIT: i64 = 32;

/// py: `_project/project_sql_emission_aggregation.py:177`: a name-like scalar bounded before it
/// is escaped (every Rust caller passes a `str` or None, so Python's `"?"` never occurs).
pub fn _scalar(value: Option<&str>) -> String {
    value.map_or_else(
        || "None".to_owned(),
        crate::_project::project_sql_emission::_repr_scalar,
    )
}

/// py: `_project/project_sql_emission_aggregation.py:189`: the length of an exact tuple.
pub fn _count<T>(value: &[T]) -> usize {
    value.len()
}

/// py: `_project/project_sql_emission_aggregation.py:195`
pub fn _present<T>(value: Option<&T>) -> &'static str {
    if value.is_none() { "none" } else { "present" }
}

/// Python identity (`eq=False`) for the stage nodes.
macro_rules! identity {
    ($($t:ident),*) => {$(
        impl PartialEq for $t {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $t {}
        impl std::hash::Hash for $t {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
    )*};
}

/// A stage's plan aggregation, or on the compiled path its `CompiledAggregateSubject`.
pub type AggregationObject = OrCompiled<ProjectSQLAggregation, CompiledAggregateSubject>;
/// A key column's plan group key, or on the compiled path its `CompiledAggregateSubject`.
pub type KeyObject = OrCompiled<ProjectSQLGroupKey, CompiledAggregateSubject>;
/// A value column's plan aggregate, or on the compiled path its `CompiledAggregateSubject`.
pub type AggregateObject = OrCompiled<ProjectSQLAggregate, CompiledAggregateSubject>;
/// A stage column's export: a plan stage port, or the compiled plan's port.
pub type StagePortObject = OrCompiled<ProjectSQLStagePort, CompiledSQLPort>;

/// py: `_project/project_sql_emission_aggregation.py:200`
/// One transported value's retained aggregate-stage provenance.
pub struct AggregateOrigin {
    pub kind: String,
    pub aggregation: AggregationObject,
    pub result: rows::PlanRef,
    pub inputs: Vec<rows::PlanRef>,
    pub key: Option<KeyObject>,
    pub aggregate: Option<AggregateObject>,
    pub function: Option<String>,
}
impl AggregateOrigin {
    /// py: line 215
    pub fn __repr__(&self) -> String {
        format!(
            "AggregateOrigin(kind={}, function={}, inputs=<{}>, aggregation=..., result=..., \
             key={}, aggregate={})",
            _scalar(Some(&self.kind)),
            _scalar(self.function.as_deref()),
            _count(&self.inputs),
            _present(self.key.as_ref()),
            _present(self.aggregate.as_ref()),
        )
    }
}

/// py: `_project/project_sql_emission_aggregation.py:227`
/// One ordered group determinant, bound to its exact pre-aggregate input.
pub struct AggregateKeyColumn {
    pub ordinal: i64,
    pub export: StagePortObject,
    pub key: KeyObject,
    pub input_port: rows::PlanRef,
    pub read: Arc<rows::StageColumn>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: Arc<rows::StageColumn>,
}
impl AggregateKeyColumn {
    /// py: line 239
    pub fn __repr__(&self) -> String {
        format!(
            "AggregateKeyColumn(ordinal={}, label={}, key=..., input_port=..., read=..., \
             symbol=..., column=...)",
            self.ordinal,
            _scalar(Some(&self.label)),
        )
    }
}

/// py: `_project/project_sql_emission_aggregation.py:250`
/// One aggregate occurrence, its exact argument and its own result port.
#[derive(Clone)]
pub struct AggregateValueColumn {
    pub ordinal: i64,
    pub export: StagePortObject,
    pub aggregate: AggregateObject,
    pub function: String,
    pub spelling: String,
    pub distinct: bool,
    pub argument_cast: Option<String>,
    pub argument: Option<rows::RowValue>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: Arc<rows::StageColumn>,
    pub delimiter: Option<rows::RowValue>,
    pub order_by: Vec<Arc<AggregateOrderItem>>,
    pub result_cast: Option<String>,
    pub extra_arguments: Vec<rows::RowValue>,
    /// The argument and the test of each further SUM or COUNT of a Float total or a Decimal average,
    /// where they hold a placeholder: each writing binds its own.
    pub repeats: Vec<SumOperands>,
    /// The keys of the stage that a flag reads, by position; none for another aggregate.
    pub flags: Vec<usize>,
    /// The writing in each further SELECT that MySQL's grouping sets need, where one holds a
    /// placeholder: each binds its own.
    pub again: Vec<Arc<AggregateValueColumn>>,
    /// Whether a `sum` can find nothing to add: its SQL gives 0 there.
    pub or_zero: bool,
}

/// What one writing of a sum reads: its argument and, of a conditional sum, its test.
pub type SumOperands = (rows::RowValue, Option<rows::RowValue>);

impl AggregateValueColumn {
    /// How a compiled description names this aggregate.
    pub fn recorded_function(&self) -> &str {
        if self.column.mean.is_some() {
            AVERAGE_PARTS
        } else {
            &self.function
        }
    }
}
impl AggregateValueColumn {
    /// This aggregate as the SELECT number `at` of a stage's grouping sets writes it.
    pub fn written(self: &Arc<Self>, at: usize) -> Arc<Self> {
        let again = at.checked_sub(1).and_then(|at| self.again.get(at));
        again.unwrap_or(self).clone()
    }

    /// Whether a value that it reads holds a placeholder.
    pub fn holds_placeholder(&self) -> bool {
        (self.argument.iter().chain(&self.delimiter))
            .chain(&self.extra_arguments)
            .chain(self.order_by.iter().map(|item| &item.value))
            .any(rows::holds_placeholder)
    }

    /// The argument and the test of the writing number `writing`, from 0.
    pub fn summed(&self, writing: usize) -> (Option<&rows::RowValue>, Option<&rows::RowValue>) {
        let again = writing.checked_sub(1).and_then(|at| self.repeats.get(at));
        match again {
            Some((argument, test)) => (Some(argument), test.as_ref()),
            None => (self.argument.as_ref(), self.delimiter.as_ref()),
        }
    }

    /// py: line 269
    pub fn __repr__(&self) -> String {
        format!(
            "AggregateValueColumn(ordinal={}, label={}, function={}, spelling={}, distinct={}, \
             argument_cast={}, result_cast={}, argument={}, aggregate=..., export=..., \
             symbol=..., column=...)",
            self.ordinal,
            _scalar(Some(&self.label)),
            _scalar(Some(&self.function)),
            _scalar(Some(&self.spelling)),
            if self.distinct { "True" } else { "False" },
            _scalar(self.argument_cast.as_deref()),
            _scalar(self.result_cast.as_deref()),
            _present(self.argument.as_ref()),
        )
    }
}

/// py: `_project/project_sql_emission_aggregation.py:284`
/// One authored string_agg ordering key and its realized pre-stage value.
#[derive(Debug)]
pub struct AggregateOrderItem {
    pub value: rows::RowValue,
    pub direction: String,
    pub nulls: NullOrder,
}
impl AggregateOrderItem {
    /// Whether None sorts first in the SQL of `function`: `last` reads the reversed order.
    pub(super) fn nulls_first(&self, function: &str) -> bool {
        self.nulls.is_first() != (function == "last")
    }
}

/// py: `_project/project_sql_emission_aggregation.py:292`
/// One canonical visible output reading one established result port.
pub struct AggregateProjectionColumn {
    pub ordinal: i64,
    pub export: Arc<ProjectSQLPort>,
    pub projection: Arc<ProjectSQLAggregateProjection>,
    pub input_port: Arc<Ref>,
    pub read: Arc<rows::StageColumn>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: Arc<rows::StageColumn>,
}
impl AggregateProjectionColumn {
    /// py: line 304
    pub fn __repr__(&self) -> String {
        format!(
            "AggregateProjectionColumn(ordinal={}, label={}, projection=..., input_port=..., \
             read=..., symbol=..., column=...)",
            self.ordinal,
            _scalar(Some(&self.label)),
        )
    }
}

/// One stage determinant: a key column, or a nested key's carried group (D73.05).
#[derive(Debug, Clone)]
pub enum StageKey {
    Key(Arc<AggregateKeyColumn>),
    Group(Arc<crate::_project::project_sql_emission_results::ResultGroupColumn>),
}

/// py: `_project/project_sql_emission_aggregation.py:315`
/// One realized GROUPED/GLOBAL aggregation over its exact input terminal.
#[derive(Clone)]
pub struct AggregateStage {
    pub aggregation: AggregationObject,
    pub keys: Vec<StageKey>,
    pub values: Vec<Arc<AggregateValueColumn>>,
    pub mode: String,
    pub empty_input: String,
    /// Each grouping set as positions in `keys`; none for a plain GROUP BY.
    pub sets: Vec<Vec<usize>>,
}
impl AggregateStage {
    /// The SELECTs of MySQL for the grouping sets.
    pub(super) fn selects(&self) -> Vec<Chain> {
        grouping_sets::set_selects(&self.sets, ranked_body("mysql", Some(self)))
    }

    /// Whether some set totals the key at `position`.
    pub fn totals(&self, position: usize) -> bool {
        self.sets.iter().any(|set| !set.contains(&position))
    }

    /// py: line 324
    pub fn __repr__(&self) -> String {
        format!(
            "AggregateStage(aggregation=..., mode={}, empty_input={}, keys=<{}>, values=<{}>)",
            _scalar(Some(&self.mode)),
            _scalar(Some(&self.empty_input)),
            _count(&self.keys),
            _count(&self.values),
        )
    }
}

identity!(
    AggregateOrigin,
    AggregateKeyColumn,
    AggregateValueColumn,
    AggregateOrderItem,
    AggregateProjectionColumn,
    AggregateStage
);
name_debug!(
    AggregateOrigin,
    AggregateKeyColumn,
    AggregateValueColumn,
    AggregateProjectionColumn,
    AggregateStage
);

/// py: `_project/project_sql_emission_aggregation.py:334`
/// Each definition's single retained aggregation, keyed by definition ref.
pub fn aggregated_definitions(
    plan: &ProjectSQLPlan,
) -> IndexMap<Arc<Ref>, Arc<ProjectSQLAggregation>> {
    let mut result = IndexMap::new();
    for stage in &plan.aggregations {
        if result.contains_key(&stage.definition) {
            return IndexMap::new();
        }
        result.insert(stage.definition.clone(), stage.clone());
    }
    result
}

/// py: `_project/project_sql_emission_aggregation.py:344`
/// The exact admitted stage order for one definition, and nothing else.
pub fn stage_schedule_valid(kinds: &[&str], aggregated: bool, windowed: bool) -> bool {
    let count = |kind: &str| kinds.iter().filter(|k| **k == kind).count();
    let has = |kind: &str| kinds.contains(&kind);
    if kinds.last() != Some(&"projection")
        || kinds.iter().any(|k| !STAGE_KINDS.contains(k))
        || count("projection") != 1
        || ["where", "aggregate", "satisfying", "window", "qualify"]
            .iter()
            .any(|kind| count(kind) > 1)
        || has("aggregate") != aggregated
        || has("window") != windowed
        || (has("satisfying") && !has("aggregate"))
        || (has("qualify") && !has("window"))
    {
        return false;
    }
    let positions: Vec<Option<usize>> = kinds.iter().map(|k| stage_order(k)).collect();
    positions.windows(2).all(|pair| pair[0] <= pair[1])
}

/// py: `_project/project_sql_emission_aggregation.py:368`
/// The retained aggregate function identity; never re-read from source text.
pub fn function_name(ast: &Ast, source: &Aggregate) -> Option<String> {
    use pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact as Fact;
    let _frame = crate::frames::enter("function_name");
    match source {
        Aggregate::ProjectAggregateExpressionAnalysis(analysis) => {
            // `filtered_function(aggregate_call(source))` of another module: `generator_of`
            // casts the call (`typing.cast`, a Python function).
            crate::frames::peak(&["filtered_function", "generator_of", "cast"]);
            let call = plan_aggregation::aggregate_call(ast, source);
            plan_aggregation::filtered_function(ast, pietto_ast::ast_nodes::Expr::CallExpr(call))
                .filter(|name| !name.is_empty())
                .or_else(|| {
                    Some(match &analysis.fact {
                        Fact::ProjectAggregateResultFact(fact) => fact.function.clone(),
                        Fact::ProjectAggregateLeafFact(fact) => fact.function.clone(),
                    })
                })
        }
        Aggregate::ProjectJoinedAggregateOccurrence(occurrence) => {
            Some(occurrence.function_name.clone())
        }
    }
}

/// py: `_project/project_sql_emission_aggregation.py:396`
pub fn grouping_problem(realization: &Realization) -> Problem {
    let tag = realization.tag.as_str();
    let domain_kind = |kind: &str| {
        realization
            .domain
            .get("kind")
            .is_some_and(|v| rows::str_is(v, kind))
    };
    if !GROUPING_TAGS.contains(&tag) {
        return problem("PIE-B1003", "group_key_type_not_admitted");
    }
    if tag == "Bool" && !domain_kind("bool01") {
        return problem("PIE-B1002", "group_key_out_of_range");
    }
    if tag == "Text"
        && TEXT_DOMAIN_KEYS
            .iter()
            .any(|key| absent(&realization.domain, key))
    {
        return problem("PIE-B1004", "group_key_collation_missing");
    }
    if tag == "Decimal"
        && DECIMAL_DOMAIN_KEYS
            .iter()
            .any(|key| absent(&realization.domain, key))
    {
        return problem("PIE-B1004", "group_key_decimal_parameters_missing");
    }
    if tag == "Int" && !domain_kind("int_range") {
        return problem("PIE-B1004", "group_key_range_proof_missing");
    }
    let six = |kind: &str| {
        let mut storage = rows::dict(&[("kind", kind)]);
        storage.insert("fractional_seconds".to_owned(), rows::int_value(6));
        storage
    };
    let storage_in = |kinds: &[rows::Dict]| kinds.contains(&realization.storage);
    if tag == "Timestamp"
        && (!storage_in(&[six("pg_timestamp"), six("my_datetime")])
            || realization.domain != rows::dict(&[("kind", "timestamp")]))
    {
        return problem("PIE-B1002", "group_key_storage_mismatch");
    }
    if tag == "Date"
        && (!storage_in(&[
            rows::dict(&[("kind", "pg_date")]),
            rows::dict(&[("kind", "my_date")]),
        ]) || realization.domain != rows::dict(&[("kind", "date")]))
    {
        return problem("PIE-B1002", "group_key_storage_mismatch");
    }
    if tag == "Duration" && !durations::carried(realization)
        || tag == "Instant" && !durations::instant_carried(realization)
        || tag == enums::TAG && !enums::carried(realization)
    {
        return problem("PIE-B1002", "group_key_storage_mismatch");
    }
    if tag == "UUID"
        && (!storage_in(&[
            rows::dict(&[("kind", "pg_uuid")]),
            rows::dict(&[("kind", "my_uuid_bytes")]),
        ]) || realization.domain
            != rows::dict(&[("kind", "uuid"), ("encoding", "standard_bytes")]))
    {
        return problem("PIE-B1002", "group_key_storage_mismatch");
    }
    None
}

/// py: `_project/project_sql_emission_aggregation.py:434`
pub fn group_key_problem(realization: &Realization, distribution: bool) -> Problem {
    if realization.tag != "Float" {
        return grouping_problem(realization);
    }
    if (["postgres", "mysql"].iter()).any(|family| {
        rows::extended_expressions(family)
            && rows::float_carrier(realization, Some(family), distribution)
    }) {
        return None;
    }
    problem("PIE-B1003", "group_key_type_not_admitted")
}

/// The flag of a key, or the flags of several as one number: never None.
pub(super) fn flag_realization(family: &str, function: &str) -> Option<Arc<Realization>> {
    if function == "grouping" {
        return Some(rows::_bool(family, &BoolOrStr::Bool(false)));
    }
    let kind = COUNT_STORAGE.iter().find(|(name, _)| *name == family)?.1;
    let storage = rows::dict(&[("kind", kind)]);
    rows::_checked_int(Some(&storage), 0, FLAGS_MAX, BoolOrStr::Bool(false))
}

/// Where a GROUP BY key stands.
fn group_key_span(ast: &Ast, key: &ProjectSQLGroupKey) -> Span {
    ast.get(group_key_item(&key.source)).span.clone()
}

/// The item of GROUP BY that writes a key.
pub fn group_key_item(
    source: &pietto_plan::_project::project_sql_plan_aggregation::GroupKey,
) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem> {
    use pietto_plan::_project::project_sql_plan_aggregation::GroupKey as K;
    match source {
        K::ProjectGroupKeyFact(f) => f.item,
        K::ProjectComputedGroupKeyFact(f) => f.item,
        K::ProjectJoinedGroupKeyOccurrence(f) => f.item,
        K::ProjectJoinedComputedGroupKeyOccurrence(f) => f.item,
    }
}

/// Whether a GROUP BY key is a Float.
fn is_float_key(key: &ProjectSQLGroupKey) -> bool {
    use pietto_plan::_project::project_sql_plan_aggregation::GroupKey as K;
    let name = match &key.source {
        K::ProjectGroupKeyFact(f) => &f.input_field.resolved_type.name,
        K::ProjectComputedGroupKeyFact(f) => &f.value_type.resolved_type.name,
        K::ProjectJoinedGroupKeyOccurrence(f) => &f.value_type.resolved_type.name,
        K::ProjectJoinedComputedGroupKeyOccurrence(f) => &f.value_type.resolved_type.name,
    };
    name == "Float"
}

/// The Float keys of GROUP BY, DISTINCT and windows of a MySQL statement, and the Float columns of
/// its set operations but UNION ALL, that are computed from a deviation or variance, also by a test
/// of one, each with its place. PostgreSQL and MySQL sum the squares in their own ways: ten rows of
/// 0.1 have the deviation 0 on MySQL and about 1e-17 on PostgreSQL, so the two would put other rows
/// into one group. A DISTINCT of one column and a key of another type emitted before these keys and
/// do still.
pub fn mysql_variance_keys<'p>(ast: &Ast, plan: &'p ProjectSQLPlan) -> Vec<(&'p Arc<Ref>, Span)> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    use pietto_project_core::_project::window_semantics::WindowDependencyRole as Role;
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
    let mut pending: Vec<&Arc<Ref>> = (plan.aggregates.iter())
        .filter(|value| {
            function_name(ast, &value.source)
                .is_some_and(|name| SPREAD_FUNCTIONS.contains(&name.as_str()))
        })
        .map(|value| &value.r#ref)
        .collect();
    if pending.is_empty() {
        return Vec::new();
    }
    // Each (value, what reads it). The ports of a query's results read the projections themselves.
    let mut reads: Vec<(&Arc<Ref>, &Arc<Ref>)> = Vec::new();
    reads.extend(
        plan.stage_ports
            .iter()
            .map(|port| (&port.source, &port.r#ref)),
    );
    reads.extend(
        plan.join_ports
            .iter()
            .map(|port| (&port.source, &port.r#ref)),
    );
    reads.extend(
        plan.result_ports
            .iter()
            .map(|port| (&port.source, &port.r#ref)),
    );
    reads.extend(
        (plan.input_ports.iter())
            .filter_map(|port| Some((port.producer_port.as_ref()?, &port.r#ref))),
    );
    reads
        .extend((plan.result_exports.iter()).map(|export| (&export.port, &export.canonical.r#ref)));
    reads.extend(
        (plan.projections.iter())
            .flat_map(|item| [(&item.expression, &item.r#ref), (&item.r#ref, &item.export)]),
    );
    reads.extend(
        (plan.aggregate_projections.iter())
            .flat_map(|item| [(&item.input, &item.r#ref), (&item.r#ref, &item.export)]),
    );
    reads.extend(
        (plan.window_projections.iter())
            .flat_map(|item| [(&item.input, &item.r#ref), (&item.r#ref, &item.export)]),
    );
    reads.extend(
        plan.let_values
            .iter()
            .map(|value| (&value.expression, &value.r#ref)),
    );
    reads.extend(plan.group_keys.iter().map(|key| (&key.input, &key.r#ref)));
    reads.extend((plan.set_inputs.iter()).map(|input| (&input.binding.r#ref, &input.r#ref)));
    reads.extend((plan.set_columns.iter()).flat_map(|column| {
        column
            .value_inputs
            .iter()
            .map(|input| (input, &column.output))
    }));
    for value in &plan.aggregates {
        reads.extend(
            value
                .arguments
                .iter()
                .map(|argument| (argument, &value.r#ref)),
        );
    }
    // A window's keys decide its value as its arguments do.
    reads.extend(
        (plan.window_uses.iter()).filter_map(|item| Some((item.input.as_ref()?, &item.window))),
    );
    for expression in &plan.expressions {
        if let Some(port) = scopes::expression_port(expression) {
            reads.push((port, expression.r#ref()));
        }
        // The column of another relation that a `scalar`, an `in` or a field within an `any` reads.
        let (block, position) = match expression {
            E::ProjectSQLRelationScalar(scalar) => (Some(&scalar.r#use), None),
            E::ProjectSQLRelationMembership(test) => (Some(&test.r#use), None),
            E::ProjectSQLAnyReference(field) => (field.r#use.as_ref(), field.position),
            _ => (None, None),
        };
        if let Some(block) = block
            && let Some(item) =
                (plan.expression_block_uses.iter()).find(|item| Arc::ptr_eq(&item.r#ref, block))
            && let Some(column) = position.or(item.edge.column)
        {
            let exports = &plan.bindings.definitions[item.producer.position as usize].exports;
            reads.push((&exports[column as usize].r#ref, expression.r#ref()));
        }
        // The field of an outer row that a let with `capture` lines reads.
        if let E::ProjectSQLCapturedField(field) = expression {
            for capture in plan.captures.iter() {
                let fields = capture.edge.fields.iter().zip(&capture.ports);
                reads.extend(
                    fields
                        .filter(|(position, _)| {
                            Arc::ptr_eq(&capture.r#ref, &field.capture)
                                && **position == field.position
                        })
                        .map(|(_, port)| (port, &field.r#ref)),
                );
            }
        }
    }
    reads.extend((plan.operands.iter()).map(|operand| (&operand.child, &operand.parent)));
    let mut readers: HashMap<&Arc<Ref>, Vec<&Arc<Ref>>> = HashMap::new();
    for (value, reader) in reads {
        readers.entry(value).or_default().push(reader);
    }
    let mut found: HashSet<&Arc<Ref>> = HashSet::new();
    while let Some(value) = pending.pop() {
        if found.insert(value) {
            pending.extend(readers.get(value).into_iter().flatten());
        }
    }
    let mut keys: Vec<_> = (plan.group_keys.iter())
        .filter(|key| is_float_key(key) && found.contains(&key.input))
        .map(|key| (&key.r#ref, group_key_span(ast, key)))
        .collect();
    for field in plan
        .quotient_fields
        .iter()
        .filter(|field| found.contains(&field.input))
    {
        let width = plan.distincts[field.distinct.position as usize]
            .fields
            .len();
        if let Selected::ProjectCompletedOutputField(selected) = &field.equivalence.selected
            && width > 1
            && selected.field.resolved_type.name == "Float"
        {
            keys.push((&field.r#ref, ast.get(selected.item).span.clone()));
        }
    }
    for column in &plan.set_columns {
        let body = &plan.set_bodies[column.body.position as usize];
        if body.requires_equivalence
            && column.source.resolved_type.name == "Float"
            && column.inputs.iter().any(|input| found.contains(input))
            && let Some(span) = sets::set_body_span(ast, body)
        {
            keys.push((&column.r#ref, span));
        }
    }
    for item in &plan.window_uses {
        if let (Role::WindowPartition | Role::WindowOrder, Some(input)) = (item.role, &item.input)
            && found.contains(input)
            && (item.value_type.iter()).any(|value| value.resolved_type.name == "Float")
            && let Some(span) = ast.node(item.expression.raw()).span()
        {
            keys.push((&item.window, span.clone()));
        }
    }
    keys
}

/// py: `_project/project_sql_emission_aggregation.py:455`
/// `argument` is the argument's realization, or None.
pub fn spelling(family: &str, function: &str, argument: Option<&Realization>) -> String {
    if QUANTILE_FUNCTIONS.contains(&function) {
        // The calls that read the two values around the position (`quantile_recipe`).
        return match (family, argument.map(|value| value.tag.as_str())) {
            ("mysql", Some("Decimal")) => "SUM",
            ("mysql", _) => RANKED_SPELLING,
            (_, Some("Float" | "Decimal")) => "ARRAY_AGG",
            _ => "PERCENTILE_CONT",
        }
        .to_owned();
    }
    if family == "mysql" && SPREAD_FUNCTIONS.contains(&function) {
        return lookup(MYSQL_SPREAD_SPELLING, function).to_owned();
    }
    if family == "mysql" && ORDERED_VALUE_FUNCTIONS.contains(&function) {
        return RANKED_SPELLING.to_owned();
    }
    lookup(SPELLING, function).to_owned()
}

/// py: `_project/project_sql_emission_aggregation.py:466`
pub const RANKED_VARCHAR_LENGTHS: &[i64] = &[32, 64];

/// The decimal places that the fraction of a quantile adds to a Decimal: 1 for a `median`, which
/// writes none, else those of the written literal, whose realization is `fraction`.
fn fraction_places(family: &str, fraction: Option<&Realization>) -> Option<i64> {
    fraction.map_or(Some(1), |fraction| {
        rows::_decimal_parameters(family, fraction).map(|(_, scale)| scale)
    })
}

/// The type of the exact quantile of a Decimal (`rows::decimal_quantile`).
pub(super) fn decimal_quantile(
    family: &str,
    argument: Option<&Realization>,
    fraction: Option<&Realization>,
) -> Option<Computed> {
    let argument = argument.filter(|argument| argument.tag == "Decimal")?;
    rows::decimal_quantile(family, argument, fraction_places(family, fraction)?).ok()
}

/// The SQL of a quantile that no aggregate of its target computes, the values around the position
/// `fraction * (count - 1)` and the interpolation between them: the mark 0 stands for its value
/// and the mark 1 for its fraction; the marks 2 and 3 for the rank and the count of the value among
/// those of its group, which MySQL's ranked rows hold. None for an Int on PostgreSQL, which takes
/// PERCENTILE_CONT.
pub fn quantile_recipe(
    family: &str,
    argument: &Realization,
    fraction: Option<&Realization>,
) -> Option<String> {
    let mark = |at| rows::leaf_mark(at).map(String::from);
    let (value, q, rank, count) = (mark(0)?, mark(1)?, mark(2)?, mark(3)?);
    let between = match argument.tag.as_str() {
        "Decimal" => Between::Exact(fraction_places(family, fraction)?),
        "Float" => Between::Mean,
        _ if family == "mysql" => Between::Images,
        _ => return None,
    };
    Some(if family == "mysql" {
        quantiles::mysql(between, &value, &q, (&rank, &count), false, ONE_ZERO)
    } else {
        quantiles::postgres(between, &value, &q, ONE_ZERO)
    })
}

/// The fraction of a `median`, which writes no argument for it, in the type of its position.
pub fn median_fraction(family: &str, argument: &Realization) -> &'static str {
    match (argument.tag.as_str(), family) {
        ("Decimal", _) => "0.5",
        (_, "mysql") => "0.5e0",
        ("Float", _) => "CAST('0.5' AS pg_catalog.float8)",
        _ => "0.5",
    }
}

/// py: `_project/project_sql_emission_aggregation.py:467`
pub static RANKED_DECIMAL: std::sync::LazyLock<rows::Dict> = std::sync::LazyLock::new(|| {
    let mut storage = rows::dict(&[("kind", "my_decimal")]);
    storage.insert("precision".to_owned(), rows::int_value(65));
    storage.insert("scale".to_owned(), rows::int_value(30));
    storage
});

/// py: `_project/project_sql_emission_aggregation.py:470`
pub fn _binary_varchar(realization: &Realization) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) =
        crate::_project::forge_hooks::hook::<fn(&Realization) -> bool>("grouping._binary_varchar")
    {
        return replaced(realization);
    }
    let (storage, domain) = (&realization.storage, &realization.domain);
    storage
        .get("kind")
        .is_some_and(|kind| rows::str_is(kind, "my_varchar"))
        && storage.len() == 2
        && storage
            .get("length")
            .and_then(rows::int_of)
            .is_some_and(|length| RANKED_VARCHAR_LENGTHS.contains(&length))
        && rows::declared_text("mysql", domain)
}

/// py: `_project/project_sql_emission_aggregation.py:482`
pub fn ranked_value(realization: Option<&Realization>) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(Option<&Realization>) -> bool>(
        "grouping.ranked_value",
    ) {
        return replaced(realization);
    }
    let Some(realization) = realization else {
        return false;
    };
    if !realization.nullable_true() {
        return false;
    }
    let tag = realization.tag.as_str();
    tag == "Int" && realization.storage == rows::dict(&[("kind", "my_bigint")])
        || tag == "Float" && rows::float_carrier(realization, Some("mysql"), false)
        || tag == "Text" && _binary_varchar(realization)
        || tag == "Decimal" && realization.storage == *RANKED_DECIMAL
}

/// py: `_project/project_sql_emission_aggregation.py:501`
pub fn ranked_key(realization: Option<&Realization>, group: bool) -> bool {
    let Some(realization) = realization else {
        return false;
    };
    let bigint =
        realization.tag == "Int" && realization.storage == rows::dict(&[("kind", "my_bigint")]);
    if group {
        return bigint && realization.nullable_false();
    }
    bigint
        || (realization.tag == "Text"
            && realization.nullable_true()
            && _binary_varchar(realization))
}

/// The column of the ranked derived table that an aggregate reads.
pub(super) type RankedNames = Vec<(Arc<AggregateValueColumn>, String)>;

pub(super) struct RankedLayout {
    pub listed: Vec<Arc<rows::StageColumn>>,
    /// The ROW_NUMBER of each `first`, `last` and quantile.
    pub ranks: RankedNames,
    /// The number of rows of each quantile's group with a value, or without one.
    pub counts: RankedNames,
}

/// The columns of the rows of `scope` that a value reads: its own, and those that a relation that
/// it reads takes from the row.
fn scope_columns(value: &rows::RowValue, scope: &str) -> Vec<Arc<rows::StageColumn>> {
    use crate::_project::project_sql_emission_ast::spliced_value_nodes;
    let own = rows::value_nodes(value);
    let own = own.iter().filter_map(|node| match node {
        rows::RowValue::SQLStageReference(read)
            if read
                .scope
                .as_ref()
                .is_none_or(|symbol| symbol.name == scope) =>
        {
            Some(read.column.clone())
        }
        _ => None,
    });
    let captured = spliced_value_nodes(std::slice::from_ref(value));
    let captured = captured.iter().filter_map(|node| match node {
        rows::RowValue::SQLCapturedReference(read) if read.scope.name == scope => {
            Some(read.column.clone())
        }
        _ => None,
    });
    own.chain(captured).collect()
}

/// MySQL's ranked derived table over the rows `scope`: the columns its outer SELECT and GROUP BY
/// read (each once, keys first), the ROW_NUMBER name of each `first`, `last` and quantile, one for
/// those of one order, and the name of each quantile's count, one for those of one value,
/// lengthened by `_` past every non-ASCII read name, then while it case-folds to an ASCII read
/// name. MySQL computes each OVER clause that repeats a window's text apart.
pub(super) fn ranked_layout(stage: &AggregateStage, scope: &str) -> Option<RankedLayout> {
    let mut listed: IndexMap<String, Arc<rows::StageColumn>> = IndexMap::new();
    for column in &stage.keys {
        let read = match column {
            StageKey::Key(key) => &key.read,
            // A nested key groups only on PostgreSQL (D73.05); a ranked body is MySQL's.
            StageKey::Group(_) => return None,
        };
        listed
            .entry(read.name.clone())
            .or_insert_with(|| read.clone());
    }
    let holds = |column: &AggregateValueColumn, functions: &[&str]| {
        functions.contains(&column.function.as_str())
    };
    let elements = (stage.values.iter()).any(|column| holds(column, ORDERED_VALUE_FUNCTIONS));
    let quantiles = (stage.values.iter()).any(|column| holds(column, QUANTILE_FUNCTIONS));
    if elements && quantiles {
        return None;
    }
    for column in &stage.values {
        if quantiles {
            let read = (column.argument.iter().chain(&column.delimiter))
                .chain(&column.extra_arguments)
                .chain(column.order_by.iter().map(|item| &item.value));
            for read in read.flat_map(|value| scope_columns(value, scope)) {
                listed.entry(read.name.clone()).or_insert(read);
            }
        } else if holds(column, ORDERED_VALUE_FUNCTIONS) {
            let read = match &column.argument {
                Some(rows::RowValue::SQLStageReference(reference)) => reference.column.clone(),
                _ => return None,
            };
            listed.entry(read.name.clone()).or_insert(read);
        }
    }
    // `str.casefold()` of an ASCII name is its ASCII lower case.
    let folded: HashSet<String> = listed
        .keys()
        .filter(|name| name.is_ascii())
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let longest = listed
        .keys()
        .filter(|name| !name.is_ascii())
        .map(|name| name.chars().count())
        .max()
        .unwrap_or(0);
    let unread = |letter: char, ordinal: i64| {
        let mut name = format!("{letter}{ordinal}");
        let pad = (longest + 1).saturating_sub(name.chars().count());
        name.push_str(&"_".repeat(pad));
        while folded.contains(&name.to_ascii_lowercase()) {
            name.push('_');
        }
        name
    };
    let (mut ranks, mut counts) = (Vec::new(), Vec::new());
    let mut orders: HashMap<_, String> = HashMap::new();
    let mut values: HashMap<_, [String; 2]> = HashMap::new();
    for column in &stage.values {
        if holds(column, QUANTILE_FUNCTIONS) {
            let value = ranked_argument(column);
            let known = value.and_then(|value| values.get(&value)).cloned();
            let names = known.unwrap_or_else(|| ['r', 'n'].map(|at| unread(at, column.ordinal)));
            if let Some(value) = value {
                values.entry(value).or_insert_with(|| names.clone());
            }
            let [rank, count] = names;
            ranks.push((column.clone(), rank));
            counts.push((column.clone(), count));
        } else if holds(column, ORDERED_VALUE_FUNCTIONS) {
            let order = rank_order(column);
            let known = order.as_ref().and_then(|order| orders.get(order)).cloned();
            let name = known.unwrap_or_else(|| unread('r', column.ordinal));
            if let Some(order) = order {
                orders.entry(order).or_insert_with(|| name.clone());
            }
            ranks.push((column.clone(), name));
        }
    }
    Some(RankedLayout {
        listed: listed.into_values().collect(),
        ranks,
        counts,
    })
}

/// The value of a quantile that others may share the rank of: a column, or the conversion of one,
/// with the type that it has. None for any other value, which has a rank of its own.
fn ranked_argument(column: &AggregateValueColumn) -> Option<(&str, &str)> {
    let (value, tag) = match column.argument.as_ref()? {
        rows::RowValue::SQLOperation(operation) if operation.kind == "cast" => {
            (operation.operands.first()?, &*operation.realization.tag)
        }
        value => (value, ""),
    };
    match value {
        rows::RowValue::SQLStageReference(read) => Some((read.column.name.as_str(), tag)),
        _ => None,
    }
}

/// The ORDER BY of a `first` or `last` as its ROW_NUMBER writes it: each key's column, whether it
/// descends and whether None sorts first. None where a key is no column.
fn rank_order(column: &AggregateValueColumn) -> Option<Vec<(&str, bool, bool)>> {
    let last = column.function == "last";
    (column.order_by.iter())
        .map(|item| {
            let rows::RowValue::SQLStageReference(read) = &item.value else {
                return None;
            };
            let descends = match item.direction.as_str() {
                "asc" => last,
                "desc" => !last,
                _ => return None,
            };
            let first = item.nulls_first(&column.function);
            Some((read.column.name.as_str(), descends, first))
        })
        .collect()
}

/// py: `_project/project_sql_emission_aggregation.py:798`
pub fn ranked_body(family: &str, stage: Option<&AggregateStage>) -> bool {
    family == "mysql"
        && stage.is_some_and(|stage| ranks(stage.values.iter().map(|column| &column.function)))
}

/// Whether MySQL ranks the rows of a group for one of `functions`.
pub(super) fn ranks(functions: impl IntoIterator<Item = impl AsRef<str>>) -> bool {
    functions.into_iter().any(|function| {
        ORDERED_VALUE_FUNCTIONS.contains(&function.as_ref())
            || QUANTILE_FUNCTIONS.contains(&function.as_ref())
    })
}

/// py: `_project/project_sql_emission_aggregation.py:822`
/// `argument` is the argument node's realization (`argument.realization`), or None.
pub fn mysql_widened_extremum(
    family: &str,
    function: &str,
    argument: Option<&Realization>,
) -> bool {
    family == "mysql"
        && EXTREMA_FUNCTIONS.contains(&function)
        && argument.is_some_and(|argument| {
            argument.tag == "Int"
                && MYSQL_WIDENED_EXTREMA
                    .iter()
                    .any(|carrier| argument.storage == rows::dict(carrier))
        })
}

/// py: `_project/project_sql_emission_aggregation.py:839`
/// `argument` is the argument node's realization (`argument.realization`), or None; `retained`
/// is the `(tag, nullable)` the plan retained, and `fraction` the realization of that of a
/// `quantile`.
pub fn result_realization(
    family: &str,
    function: &str,
    argument: Option<&Realization>,
    fraction: Option<&Realization>,
    retained: &(String, BoolOrStr),
) -> (Option<Arc<Realization>>, Problem) {
    let (tag, nullable) = (retained.0.as_str(), &retained.1);
    let is_true = matches!(nullable, BoolOrStr::Bool(true));
    let is_false = matches!(nullable, BoolOrStr::Bool(false));
    let refuse = |code: &str, detail: String| (None, problem(code, detail));
    if FLAG_FUNCTIONS.contains(&function) {
        return if is_false
            && tag
                == if function == "grouping" {
                    "Bool"
                } else {
                    "Int"
                }
        {
            (flag_realization(family, function), None)
        } else {
            refuse(
                "PIE-B1002",
                "internal_flag_result_logical_type_drift".into(),
            )
        };
    }
    // A sum over no rows is 0, and an average, a spread or a quantile of none is None.
    let total = if function == "sum" { is_false } else { is_true };
    let float8 = |kind: &str| {
        Some(Arc::new(Realization::new(
            "Float",
            rows::dict(&[("kind", kind)]),
            nullable.clone(),
            rows::dict(rows::FINITE_FLOAT),
            None,
        )))
    };
    if ORDERED_VALUE_FUNCTIONS.contains(&function) {
        let carrier = argument;
        match carrier {
            Some(carrier)
                if matches!(family, "postgres" | "mysql")
                    && !(family == "mysql" && !ranked_value(Some(carrier)))
                    && tag == carrier.tag
                    && (is_true || is_false)
                    && !(!carrier.nullable_false() && !is_true) =>
            {
                let mut result = Realization::new(
                    &carrier.tag,
                    carrier.storage.clone(),
                    nullable.clone(),
                    carrier.domain.clone(),
                    carrier.proven_int_range,
                )
                .from_texts([carrier]);
                result.binding = carrier.binding;
                return (Some(Arc::new(result)), None);
            }
            _ => {
                return refuse(
                    "PIE-B1002",
                    "internal_first_last_result_logical_type_drift".into(),
                );
            }
        }
    }
    if function == "string_agg" {
        if family != "postgres" || tag != "Text" || !is_true {
            return refuse(
                "PIE-B1002",
                "internal_string_agg_result_logical_type_drift".into(),
            );
        }
        let mut domain = rows::dict(&[("kind", "text")]);
        domain.insert("max_characters".to_owned(), pyvalue::json::Value::Null);
        for (key, value) in [
            ("encoding", "UTF8"),
            ("collation", "C"),
            ("padding", "NO PAD"),
        ] {
            domain.insert(key.to_owned(), rows::str_value(value));
        }
        return (
            Some(Arc::new(Realization::new(
                "Text",
                rows::dict(&[("kind", "pg_text")]),
                BoolOrStr::Bool(true),
                domain,
                None,
            ))),
            None,
        );
    }
    if GROUP_TEST_FUNCTIONS.contains(&function) {
        if !rows::BOOL_RESULT.iter().any(|(f, _)| *f == family) || tag != "Bool" || !is_false {
            return refuse(
                "PIE-B1002",
                "internal_group_test_result_not_non_null_bool".into(),
            );
        }
        return (Some(rows::_bool(family, &BoolOrStr::Bool(false))), None);
    }
    let count_storage = COUNT_STORAGE
        .iter()
        .find(|(f, _)| *f == family)
        .map(|(_, kind)| rows::dict(&[("kind", kind)]));
    let checked_storage = || {
        rows::dict(
            rows::CHECKED_INT_STORAGE
                .iter()
                .find(|(f, _)| *f == family)
                .expect("CHECKED_INT_STORAGE[family]")
                .1,
        )
    };
    if FILTERED_FUNCTIONS.contains(&function) {
        if tag != "Int" || !is_false {
            return refuse(
                "PIE-B1002",
                format!("internal_{function}_result_not_non_null_int"),
            );
        }
        if function == "filtered_count" && count_storage.is_some() {
            return (
                rows::_checked_int(count_storage.as_ref(), 0, COUNT_MAX, BoolOrStr::Bool(false)),
                None,
            );
        }
        if family != "postgres"
            && !(family == "mysql"
                && function == "filtered_sum"
                && argument.is_some_and(mysql_summed_int))
        {
            return refuse(
                "PIE-B1002",
                format!("internal_{function}_result_not_non_null_int"),
            );
        }
        let (low, high) = rows::SIGNED64;
        return (
            rows::_checked_int(Some(&checked_storage()), low, high, BoolOrStr::Bool(false)),
            None,
        );
    }
    if COUNTING_FUNCTIONS.contains(&function) {
        if tag != "Int" || !is_false {
            return refuse("PIE-B1002", "internal_count_result_not_non_null_int".into());
        }
        let storage = count_storage.expect("COUNT_STORAGE[family]");
        return (
            rows::_checked_int(Some(&storage), 0, COUNT_MAX, BoolOrStr::Bool(false)),
            None,
        );
    }
    if matches!(function, "sum" | "avg") && float_argument(argument) {
        if !float_total_argument(family, argument) || tag != "Float" || !total {
            return refuse(
                "PIE-B1002",
                format!("internal_{function}_result_logical_type_or_argument_drift"),
            );
        }
        return (
            float8(if family == "postgres" {
                "pg_float8"
            } else {
                "my_double"
            }),
            None,
        );
    }
    if let Some(argument) = argument.filter(|a| function == "avg" && a.tag == "Decimal") {
        if tag != "Decimal" || !is_true {
            return refuse(
                "PIE-B1002",
                "internal_avg_result_logical_type_or_argument_drift".into(),
            );
        }
        return match rows::decimal_mean_realization(family, argument) {
            Ok(mean) => (Some(mean), None),
            Err((code, detail)) => refuse(code, detail.into()),
        };
    }
    if let Some(value) = argument.filter(|a| function == "avg" && durations::carried(a)) {
        if tag != value.tag || !is_true {
            return refuse(
                "PIE-B1002",
                "internal_avg_result_logical_type_or_argument_drift".into(),
            );
        }
        // It is within the range of the values.
        let mean = rows::with_nullable(value, BoolOrStr::Bool(true));
        return (Some(mean), None);
    }
    if function == "sum" {
        if let Some(sum) = argument.and_then(|argument| rows::decimal_sum(family, argument))
            && tag == "Decimal"
            && total
        {
            return (
                Some(rows::decimal_realization(family, sum.digits, nullable)),
                None,
            );
        }
        if let Some(value) = argument.filter(|a| durations::carried(a) && tag == a.tag && total) {
            // The guard around SUM holds it to the longest Duration.
            let mut sum = (*rows::with_nullable(value, nullable.clone())).clone();
            sum.proven_int_range = None;
            return (Some(Arc::new(sum)), None);
        }
        let admitted = argument.is_some_and(|a| {
            a.tag == "Int"
                && tag == "Int"
                && total
                && (family == "postgres" || family == "mysql" && mysql_summed_int(a))
        });
        if !admitted {
            return refuse(
                "PIE-B1002",
                "internal_sum_result_logical_type_or_argument_drift".into(),
            );
        }
        let (low, high) = rows::SIGNED64;
        return (
            rows::_checked_int(Some(&checked_storage()), low, high, nullable.clone()),
            None,
        );
    }
    if SPREAD_FUNCTIONS.contains(&function) {
        let admitted = argument.is_some_and(|a| {
            tag == "Float"
                && is_true
                && (family == "postgres" && matches!(a.tag.as_str(), "Int" | "Float")
                    || family == "mysql" && rows::float_carrier(a, Some(family), false))
        });
        if !admitted {
            return refuse(
                "PIE-B1002",
                format!("internal_{function}_result_logical_type_or_argument_drift"),
            );
        }
        return (
            float8(if family == "postgres" {
                "pg_float8"
            } else {
                "my_double"
            }),
            None,
        );
    }
    if QUANTILE_FUNCTIONS.contains(&function) {
        let drift = || {
            let detail = "internal_quantile_result_logical_type_or_argument_drift";
            refuse("PIE-B1002", detail.into())
        };
        if let Some(value) = argument.filter(|a| a.tag == "Decimal") {
            let Some(places) =
                fraction_places(family, fraction).filter(|_| tag == "Decimal" && is_true)
            else {
                return drift();
            };
            return match rows::decimal_quantile(family, value, places) {
                Ok(quantile) => {
                    let nullable = BoolOrStr::Bool(true);
                    let digits = quantile.digits;
                    (
                        Some(rows::decimal_realization(family, digits, &nullable)),
                        None,
                    )
                }
                Err((code, detail)) => refuse(code, detail.into()),
            };
        }
        if !argument.is_some_and(|a| a.tag == "Int" || rows::float_carrier(a, Some(family), false))
            || tag != "Float"
            || !is_true
        {
            return drift();
        }
        return (
            float8(if family == "postgres" {
                "pg_float8"
            } else {
                "my_double"
            }),
            None,
        );
    }
    if function == "avg" {
        if !argument.is_some_and(|a| a.tag == "Int") || tag != "Float" || !is_true {
            return refuse(
                "PIE-B1002",
                "internal_avg_result_logical_type_or_argument_drift".into(),
            );
        }
        return (
            float8(if family == "postgres" {
                "pg_float8"
            } else {
                "my_double"
            }),
            None,
        );
    }
    assert!(EXTREMA_FUNCTIONS.contains(&function));
    let carrier = argument.expect("argument.realization");
    if tag != carrier.tag {
        return refuse(
            "PIE-B1002",
            "internal_extrema_result_logical_type_drift".into(),
        );
    }
    if !is_true {
        return refuse(
            "PIE-B1002",
            "internal_extrema_result_must_admit_empty_input_null".into(),
        );
    }
    let mut result = Realization::new(
        &carrier.tag,
        if mysql_widened_extremum(family, function, argument) {
            rows::dict(&[("kind", "my_signed_int")])
        } else {
            carrier.storage.clone()
        },
        BoolOrStr::Bool(true),
        carrier.domain.clone(),
        carrier.proven_int_range,
    )
    .from_texts([carrier]);
    result.binding = carrier.binding;
    (Some(Arc::new(result)), None)
}

/// py: `_project/project_sql_emission_aggregation.py:1052`
pub fn rendered_direction(function: &str, direction: &str) -> (String, String) {
    if !matches!(direction, "asc" | "desc") {
        panic!("internal order direction");
    }
    if function == "last" {
        return (
            (if direction == "asc" { " DESC" } else { " ASC" }).to_owned(),
            "aggregate_order_reversed_direction".to_owned(),
        );
    }
    (
        (if direction == "asc" { " ASC" } else { " DESC" }).to_owned(),
        "aggregate_order_direction".to_owned(),
    )
}

/// py: `_project/project_sql_emission_aggregation.py:1084`
/// `argument` is the argument node's realization, or None.
pub fn float_argument(argument: Option<&Realization>) -> bool {
    argument.is_some_and(|argument| argument.tag == "Float")
}

/// Whether the database has a `float_total` of the argument.
fn float_total_argument(family: &str, argument: Option<&Realization>) -> bool {
    matches!(family, "postgres" | "mysql") && float_argument(argument)
}

/// py: `_project/project_sql_emission_aggregation.py:1129`
pub fn rooted(family: &str, function: &str) -> bool {
    family == "postgres" && ROOT_FUNCTIONS.contains(&function)
}

/// py: `_project/project_sql_emission_aggregation.py:1151`
pub const _SPREAD_CELL_EMPTY: &[&str] = &[
    "literal_slots",
    "bind_uses",
    "projections",
    "expression_block_uses",
    "captures",
    "let_values",
    "filters",
    "joins",
    "group_keys",
    "aggregate_risks",
    "windows",
    "result_boundaries",
    "distincts",
    "orders",
    "result_limits",
    "set_bodies",
    "values_bodies",
    "collects",
    "unnests",
];

/// `len(value)` of a record value (a str counts characters).
pub(crate) fn _py_len(value: &Value) -> _Compiled<usize> {
    match value {
        Value::Tuple(items) => Ok(items.len()),
        Value::Str(text) => Ok(text.chars().count()),
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// `value[0]` of a record value (a str's first character).
pub(crate) fn _py_first(value: &Value) -> _Compiled<Value> {
    _py_index(value, 0)
}

/// `value[index]` of a record value (a str's character).
pub(crate) fn _py_index(value: &Value, index: usize) -> _Compiled<Value> {
    match value {
        Value::Tuple(items) => items
            .get(index)
            .cloned()
            .ok_or(SchemaError::Python("IndexError")),
        Value::Str(text) => text
            .chars()
            .nth(index)
            .map(|item| Value::Str(item.to_string()))
            .ok_or(SchemaError::Python("IndexError")),
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// `value[start:end]` of a record value (a str slices characters).
pub(crate) fn _py_slice(value: &Value, start: usize, end: Option<usize>) -> _Compiled<Value> {
    match value {
        Value::Tuple(items) => {
            let end = end.unwrap_or(items.len()).min(items.len());
            Ok(Value::Tuple(
                items.get(start..end).unwrap_or_default().to_vec(),
            ))
        }
        Value::Str(text) => {
            let count = text.chars().count();
            let end = end.unwrap_or(count).min(count);
            Ok(Value::Str(
                text.chars()
                    .skip(start)
                    .take(end.saturating_sub(start))
                    .collect(),
            ))
        }
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// `list(value)` of a record value (a str lists its characters).
pub(crate) fn _py_iter(value: &Value) -> _Compiled<Vec<Value>> {
    match value {
        Value::Tuple(items) => Ok(items.clone()),
        Value::Str(text) => Ok(text
            .chars()
            .map(|item| Value::Str(item.to_string()))
            .collect()),
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// `item in container` for a record value container (a str tests a substring).
fn _py_contains(container: &Value, item: &Value) -> _Compiled<bool> {
    match (container, item) {
        (Value::Tuple(items), _) => Ok(items.contains(item)),
        (Value::Str(text), Value::Str(part)) => Ok(text.contains(part.as_str())),
        _ => Err(SchemaError::Python("TypeError")),
    }
}

/// Python truthiness of a record value.
fn _py_truthy(value: &Value) -> bool {
    match value {
        Value::None => false,
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Str(text) => !text.is_empty(),
        Value::Path(text) => !text.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}

/// `value.kind` of a record value: only an address has one.
pub(crate) fn _py_kind(value: &Value) -> _Compiled<&str> {
    value
        .address()
        .map(|address| address.kind.as_str())
        .ok_or(SchemaError::Python("AttributeError"))
}

/// `records[value]`.
pub(crate) fn _py_at<'a>(
    records: &'a _CompiledRecords,
    value: &Value,
) -> _Compiled<&'a Arc<Record>> {
    value
        .address()
        .and_then(|address| records.get(address))
        .ok_or(SchemaError::Python("KeyError"))
}

/// py: `_project/project_sql_emission_aggregation.py:1379`
pub fn _target_detail(function: &str) -> String {
    if GROUP_TEST_FUNCTIONS.contains(&function) {
        "group_test_not_admitted".to_owned()
    } else {
        "conditional_count_not_admitted".to_owned()
    }
}

/// py: `_project/project_sql_emission_aggregation.py:1387`
pub fn _domain_detail(function: &str) -> String {
    if GROUP_TEST_FUNCTIONS.contains(&function) {
        "group_test_argument_type_not_admitted".to_owned()
    } else {
        format!("{function}_argument_type_not_admitted")
    }
}

/// py: `_project/project_sql_emission_aggregation.py:1395`
/// `inputs`: each compiled input's (address kind, realization).
pub fn resolved_filtered_problem(
    function: &str,
    inputs: &[(String, Option<Arc<Realization>>)],
    family: &str,
) -> Problem {
    let arity = if function == "filtered_sum" { 2 } else { 1 };
    if inputs.len() != arity
        || inputs
            .iter()
            .any(|(kind, _)| !matches!(kind.as_str(), "read" | "operation"))
    {
        return problem("PIE-B1003", "aggregate_argument_not_admitted");
    }
    if function == "filtered_sum" {
        let (kind, realization) = &inputs[0];
        if kind != "read" {
            return problem("PIE-B1003", "aggregate_argument_not_admitted");
        }
        let found = resolved_argument_problem("sum", true, realization.as_deref(), family, false);
        if found.is_some() {
            return found;
        }
    }
    filtered_test_problem(function, inputs[inputs.len() - 1].1.as_deref(), family)
}

fn filtered_test_problem(function: &str, test: Option<&Realization>, family: &str) -> Problem {
    if !FILTERED_FUNCTIONS.contains(&function) || !matches!(family, "postgres" | "mysql") {
        return problem("PIE-B1003", _target_detail(function));
    }
    if !test.is_some_and(|test| {
        if family == "mysql" {
            rows::bool_carrier(family, test)
        } else {
            test.tag == "Bool"
        }
    }) {
        return problem("PIE-B1003", _domain_detail(function));
    }
    None
}

/// py: `_project/project_sql_emission_aggregation.py:1432`
pub fn signature_arity(function: &str, count: i64) -> bool {
    match function {
        "count_distinct_tuple" => count > 1,
        "string_agg" | "quantile" | "filtered_sum" => count == 2,
        "filtered_count" | "group_any" | "group_all" => count == 1,
        // The keys that a flag names are no values.
        "grouping" | "grouping_id" => count == 0,
        _ => count <= 1,
    }
}

/// py: `_project/project_sql_emission_aggregation.py:1445`
/// `argument` is the argument's realization (`rows.realization_of(argument, "postgres")` for a node).
pub fn string_agg_argument_problem(argument: &Realization) -> Problem {
    let realization = argument;
    if realization.tag != "Text"
        || realization.storage != rows::dict(&[("kind", "pg_text")])
        || !rows::declared_text("postgres", &realization.domain)
    {
        return problem("PIE-B1003", "string_agg_argument_not_admitted");
    }
    None
}

/// An established MySQL signed operand. Only the proved physical range
/// participates, never a narrower assertion in a source contract.
pub(super) fn mysql_signed_int(value: &Realization) -> bool {
    !value.binding && mysql_summed_int(value)
}

/// An Int that a sum of rows or of a window reads, also one that a binding computes: such a
/// value may keep the storage of a field, as `nullif(a, k)` does.
pub(super) fn mysql_summed_int(value: &Realization) -> bool {
    value.tag == "Int"
        && mysql_distinct_member(value)
        && value
            .domain
            .get("kind")
            .is_some_and(|k| rows::str_is(k, "int_range"))
        && rows::signed_range(&value.storage)
            .zip(rows::proven_int_bounds(value))
            .is_some_and(|((min, max), (lo, hi))| min <= lo && hi <= max)
}

/// MySQL's multi-column DISTINCT skips a row with any NULL member. Text must
/// compare by its bytes, including trailing spaces.
pub(super) fn mysql_distinct_member(value: &Realization) -> bool {
    let storage = |kind| value.storage == rows::dict(&[("kind", kind)]);
    match value.tag.as_str() {
        "Int" => {
            ["my_smallint", "my_int", "my_bigint", "my_signed_int"]
                .into_iter()
                .any(storage)
                && rows::proven_int_bounds(value).is_some()
        }
        "Bool" => rows::bool_carrier("mysql", value),
        "Duration" => durations::carried(value),
        "Text" => {
            value
                .storage
                .get("kind")
                .is_some_and(|k| rows::str_is(k, "my_varchar"))
                && rows::declared_text("mysql", &value.domain)
        }
        _ => false,
    }
}

/// py: `_project/project_sql_emission_aggregation.py:1462`
pub fn resolved_argument_problem(
    function: &str,
    direct_reference: bool,
    realization: Option<&Realization>,
    family: &str,
    ranked: bool,
) -> Problem {
    // Test seam: Python's `lambda function, *args: None if ... else law(...)`; a replacement
    // answers `Some(problem)` for the functions it takes and `None` for the law's own.
    #[cfg(feature = "forge-hooks")]
    if let Some(answer) = crate::_project::forge_hooks::hook::<fn(&str) -> Option<Problem>>(
        "grouping.resolved_argument_problem",
    )
    .and_then(|replaced| replaced(function))
    {
        return answer;
    }
    if FLAG_FUNCTIONS.contains(&function) {
        return None;
    }
    let mut function = function;
    if function == "count_distinct_tuple" {
        if family != "postgres"
            && !(family == "mysql" && realization.is_some_and(mysql_distinct_member))
        {
            return problem("PIE-B1003", "count_distinct_tuple_not_admitted");
        }
        if !direct_reference {
            return problem("PIE-B1003", "aggregate_argument_not_admitted");
        }
        function = "count_distinct";
    }
    if ORDERED_VALUE_FUNCTIONS.contains(&function) {
        if family != "postgres" && !(family == "mysql" && ranked && ranked_value(realization)) {
            return problem("PIE-B1003", "first_last_not_admitted");
        }
        if !direct_reference || realization.is_none() {
            return problem("PIE-B1003", "aggregate_argument_not_admitted");
        }
        return None;
    }
    let Some(realization) = realization else {
        return problem(
            "PIE-B1003",
            format!("{function}_argument_type_not_admitted"),
        );
    };
    let tag = realization.tag.as_str();
    let int_kind = |kinds: &[&str]| {
        realization
            .storage
            .get("kind")
            .is_some_and(|kind| kinds.iter().any(|k| rows::str_is(kind, k)))
    };
    if function == "avg" && tag == "Int" {
        if rows::proven_int_bounds(realization).is_none() {
            return problem("PIE-B1004", "avg_range_proof_missing");
        }
        return None;
    }
    if SPREAD_FUNCTIONS.contains(&function) {
        if tag == "Int" {
            if family == "postgres" && int_kind(&["pg_int2", "pg_int4", "pg_int8"]) {
                return None;
            }
            return problem("PIE-B1003", format!("{function}_int_not_admitted"));
        }
        if tag == "Float" {
            if family == "postgres" && rows::float_carrier(realization, Some(family), false) {
                return None;
            }
            if family == "mysql"
                && rows::extended_expressions(family)
                && rows::float_carrier(realization, Some(family), false)
                && !realization.binding
            {
                return None;
            }
            return problem("PIE-B1004", "float_aggregate_range_proof_missing");
        }
        return problem(
            "PIE-B1003",
            format!("{function}_argument_type_not_admitted"),
        );
    }
    if QUANTILE_FUNCTIONS.contains(&function) {
        let admitted = match tag {
            "Int" => family == "mysql" || int_kind(&["pg_int2", "pg_int4", "pg_int8"]),
            "Float" => rows::float_carrier(realization, Some(family), false),
            "Decimal" => rows::_decimal_parameters(family, realization).is_some(),
            _ => false,
        };
        if admitted {
            return None;
        }
        return problem(
            "PIE-B1003",
            format!("{function}_argument_type_not_admitted"),
        );
    }
    if function == "sum" && tag == "Int" {
        if family == "postgres"
            || family == "mysql"
                && rows::extended_expressions(family)
                && mysql_summed_int(realization)
        {
            return None;
        }
        return problem("PIE-B1004", "sum_range_proof_missing");
    }
    if matches!(function, "sum" | "avg") && tag == "Decimal" && rows::recovers(family) {
        return problem(
            "PIE-B1003",
            format!("{function}_argument_type_not_admitted"),
        );
    }
    if function == "sum" && tag == "Decimal" {
        if rows::decimal_sum(family, realization).is_some() {
            return None;
        }
        return problem("PIE-B1004", "decimal_sum_limit_exceeded");
    }
    if function == "avg" && tag == "Decimal" {
        return match rows::decimal_mean(family, realization) {
            Ok(_) => None,
            Err((code, detail)) => problem(code, detail),
        };
    }
    if matches!(function, "sum" | "avg") && tag == "Float" {
        if rows::extended_expressions(family)
            && rows::float_carrier(realization, Some(family), false)
            && !(family == "mysql" && realization.binding)
        {
            return None;
        }
        return problem("PIE-B1004", "float_aggregate_range_proof_missing");
    }
    if COUNTING_FUNCTIONS.contains(&function)
        && matches!(tag, "Text" | "Bool" | "Float" | "Decimal")
        || EXTREMA_FUNCTIONS.contains(&function) && matches!(tag, "Float" | "Decimal")
    {
        if family == "mysql" && tag == "Float" {
            return mysql_float_argument_problem(function, realization);
        }
        return group_key_problem(realization, false);
    }
    if COUNTING_FUNCTIONS.contains(&function)
        && matches!(tag, "Timestamp" | "Date" | "UUID" | "Duration" | "Instant")
    {
        return grouping_problem(realization);
    }
    if EXTREMA_FUNCTIONS.contains(&function)
        && matches!(tag, "Timestamp" | "Date" | "Duration" | "Instant")
        || matches!(function, "sum" | "avg") && tag == "Duration"
    {
        return grouping_problem(realization);
    }
    if tag != "Int" {
        return problem(
            "PIE-B1003",
            format!("{function}_argument_type_not_admitted"),
        );
    }
    if matches!(function, "count" | "count_distinct" | "min" | "max") {
        return None;
    }
    problem(
        "PIE-B1003",
        format!("{function}_argument_type_not_admitted"),
    )
}

/// py: `_project/project_sql_emission_aggregation.py:1613`
pub fn mysql_float_argument_problem(function: &str, realization: &Realization) -> Problem {
    // Tuple DISTINCT has already checked each member and excludes DOUBLE.
    if (function != "count_distinct" || rows::extended_expressions("mysql"))
        && rows::float_carrier(realization, Some("mysql"), false)
    {
        return None;
    }
    problem(
        "PIE-B1003",
        format!("{function}_argument_type_not_admitted"),
    )
}

/// py: `_project/project_sql_emission_aggregation.py:1623`
/// `argument` is the argument node's realization, or None.
pub fn argument_cast(
    family: &str,
    function: &str,
    argument: Option<&Realization>,
) -> Option<String> {
    if QUANTILE_FUNCTIONS.contains(&function) {
        let image = if family == "postgres" {
            "pg_catalog.float8"
        } else {
            "DOUBLE"
        };
        return argument
            .is_some_and(|argument| argument.tag == "Int")
            .then(|| image.to_owned());
    }
    let function = if function == "filtered_sum" {
        "sum"
    } else {
        function
    };
    if !matches!(function, "avg" | "sum") {
        return None;
    }
    if float_total_argument(family, argument) {
        return None;
    }
    let Some(realization) = argument else {
        panic!("AVG or SUM input cast requires its proven Int argument");
    };
    if matches!(realization.tag.as_str(), "Decimal" | "Duration") {
        return None;
    }
    if realization.tag != "Int" {
        panic!("AVG or SUM input cast requires its proven Int argument");
    }
    if function == "sum" {
        return result_cast(family, function, argument, None);
    }
    Some(
        (if family == "postgres" {
            "pg_catalog.float8"
        } else {
            "DOUBLE"
        })
        .to_owned(),
    )
}

/// py: `_project/project_sql_emission_aggregation.py:1651`
/// `argument` is the argument node's realization, or None, and `fraction` that of a `quantile`.
pub fn result_cast(
    family: &str,
    function: &str,
    argument: Option<&Realization>,
    fraction: Option<&Realization>,
) -> Option<String> {
    if QUANTILE_FUNCTIONS.contains(&function) {
        return decimal_quantile(family, argument, fraction)
            .map(|quantile| rows::decimal_spelling(family, quantile.digits));
    }
    if mysql_widened_extremum(family, function, argument) {
        return Some("SIGNED".to_owned());
    }
    if SPREAD_FUNCTIONS.contains(&function) {
        if family == "postgres" && argument.is_some() {
            return Some("pg_catalog.float8".to_owned());
        }
        if family == "mysql" && float_argument(argument) {
            return None;
        }
        panic!("variance result cast requires its admitted argument");
    }
    let function = if function == "filtered_sum" {
        "sum"
    } else {
        function
    };
    if function != "sum" || float_total_argument(family, argument) {
        return None;
    }
    if let Some(sum) = argument.and_then(|argument| rows::decimal_sum(family, argument)) {
        return Some(rows::decimal_spelling(family, sum.digits));
    }
    let summed = |argument: &Realization| argument.tag == "Duration" || mysql_summed_int(argument);
    if family == "mysql" && argument.is_some_and(summed) {
        return None;
    }
    let (true, Some(realization)) = (family == "postgres", argument) else {
        panic!("SUM result cast requires a PostgreSQL Int argument");
    };
    if !matches!(realization.tag.as_str(), "Int" | "Duration") {
        panic!("SUM result cast requires a PostgreSQL Int argument");
    }
    Some("pg_catalog.int8".to_owned())
}

/// Whether the SQL of the aggregate `function` over `argument` gives 0 where there is nothing to add:
/// `has_row` says that each of its groups or frames has a row.
pub fn or_zero(function: &str, argument: Option<&Realization>, has_row: bool) -> bool {
    use pietto_semantic::semantic::aggregates::{SumOverNothing, sum_over_nothing};
    let never_none = argument.is_some_and(Realization::nullable_false);
    function == "sum" && sum_over_nothing(never_none, has_row) == SumOverNothing::OrZero
}

/// The zero of a sum whose COALESCE stands around the whole of its SQL. PostgreSQL writes it around
/// the call instead where a cast around it gives a Decimal its places.
pub fn zero_around(family: &str, sum: &Realization) -> Option<&'static str> {
    match (family, sum.tag == "Float") {
        ("postgres", true) => Some(", 0.0)"),
        ("postgres", false) => None,
        (_, true) => Some(", 0e0)"),
        (_, false) => Some(", 0)"),
    }
}

/// What closes the MySQL `SUM(` of an Int: a DIV of the DECIMAL that it gives is a BIGINT, or error
/// 1690 outside signed 64 bits.
pub const MYSQL_INT_TOTAL: &str = ") DIV 1";

/// How many further writings of an aggregate's operands bind placeholders of their own.
pub fn operand_repeats(
    family: &str,
    function: &str,
    argument: Option<&rows::RowValue>,
    test: Option<&rows::RowValue>,
) -> usize {
    if !argument
        .into_iter()
        .chain(test)
        .any(rows::holds_placeholder)
    {
        return 0;
    }
    let tag = argument.and_then(node_realization);
    sum_repeats(family, function, tag.map(|value| value.tag.as_str()))
}

/// How often a Float total or the SUM and the COUNT of a Decimal or `Duration` average write the operands of a
/// sum or a mean again (`tag`: the argument's type), and MySQL's COUNT that stands before a
/// COUNT(DISTINCT ..) those of a `count_distinct`.
pub fn sum_repeats(family: &str, function: &str, tag: Option<&str>) -> usize {
    if function == "count_distinct" {
        usize::from(family == "mysql")
    } else if matches!(function, "sum" | "avg") && tag == Some("Float") {
        (float_total(family, function).iter())
            .filter(|part| !matches!(part, TotalPart::Syntax(..)))
            .count()
            - 1
    } else {
        usize::from(function == "avg" && matches!(tag, Some("Decimal" | "Duration")))
    }
}

/// py: `_project/project_sql_emission_aggregation.py:1714`
pub fn mysql_sum_guarded(ast: &Ast, family: &str, column: &AggregateValueColumn) -> bool {
    family == "mysql"
        && column.function == "sum"
        && column
            .argument
            .as_ref()
            .is_some_and(|argument| rows::realization_of(ast, argument, family).tag == "Int")
}

/// One part of a Float total's SQL: a token, or a call over its argument.
pub enum TotalPart {
    /// A token's role and text.
    Syntax(&'static str, &'static str),
    Sum,
    /// SUM of the halves of the argument.
    Halves,
    Count,
}

/// The SQL of a Float `sum` or `avg`, grouped or over a window. Adding zero drops the sign that
/// PostgreSQL, and a temporary table of MySQL, keeps of a sum of negative zeros, and SUM / COUNT
/// has no sum of squares to overflow, as PostgreSQL's AVG has. MySQL raises no error when a
/// DOUBLE SUM overflows: the client gets 0.0, and a temporary table or a window keeps the largest
/// DOUBLE. The sum of the halves is in range when the sum is; doubled, it is that sum, or error
/// 1690 past the largest DOUBLE, whatever stored it. A half loses the last bit of a subnormal
/// value, so a sum below 1e300, which no overflow gives, is read as it is.
// server fault: float-sum-past-the-largest, average-fails-by-its-squares
pub fn float_total(family: &str, function: &str) -> &'static [TotalPart] {
    use TotalPart::{Count, Halves, Sum, Syntax};
    match (family, function) {
        ("postgres", "sum") => &[Sum, Syntax("total_zero", " + 0.0")],
        ("postgres", _) => &[
            Syntax("mean_open", "("),
            Sum,
            Syntax("total_zero", " + 0.0"),
            Syntax("mean_close", ")"),
            Syntax("mean_divide", " / "),
            Count,
        ],
        (_, "sum") => &[
            Syntax("total_guard_open", "CASE WHEN ABS("),
            Sum,
            Syntax("total_guard_small", ") < 1e300 THEN "),
            Sum,
            Syntax("total_guard_else", " + 0e0 ELSE "),
            Halves,
            Syntax("total_guard_close", " * 2e0 END"),
        ],
        _ => &[
            Syntax("total_guard_open", "CASE WHEN ABS("),
            Sum,
            Syntax("total_guard_small", ") < 1e300 THEN "),
            Sum,
            Syntax("total_guard_else", " + 0e0 ELSE "),
            Halves,
            Syntax("total_guard_close", " * 2e0 END"),
            Syntax("mean_divide", " / "),
            Count,
        ],
    }
}

/// Whether a value column is a `float_total`.
pub fn totals_float(ast: &Ast, family: &str, column: &AggregateValueColumn) -> bool {
    matches!(column.function.as_str(), "sum" | "avg")
        && column
            .argument
            .as_ref()
            .is_some_and(|argument| rows::realization_of(ast, argument, family).tag == "Float")
}

/// `rows::exact_mean_recipe` of a value column that is the average of a Decimal or a `Duration`.
pub fn exact_mean(
    ast: &Ast,
    family: &str,
    column: &AggregateValueColumn,
    site: Option<(i64, i64)>,
) -> Option<String> {
    let argument = column
        .argument
        .as_ref()
        .filter(|_| column.function == "avg")?;
    let value = rows::realization_of(ast, argument, family);
    rows::exact_mean_recipe(family, &value, site)
}

/// The averaged values that the column of an aggregate carries (`StageColumn::mean`): those of a
/// Decimal `avg` inside an expression, not of one that is a select item of its own.
pub fn carried_mean(
    ast: &Ast,
    source: &plan_aggregation::Aggregate,
    function: &str,
    argument: Option<&Realization>,
) -> Option<Arc<Realization>> {
    let inside = matches!(
        plan_aggregation::aggregate_key(ast, source),
        pietto_plan::py::SelectItemOrCallExpr::CallExpr(_)
    );
    let argument = argument.filter(|value| function == "avg" && value.tag == "Decimal");
    argument.filter(|_| inside).cloned().map(Arc::new)
}

/// py: `_project/project_sql_emission_aggregation.py:1725`
/// `fraction` is the realization of that of a `quantile`.
pub fn aggregate_evidence(
    family: &str,
    function: &str,
    argument: Option<&Realization>,
    fraction: Option<&Realization>,
) -> Vec<String> {
    let argument_tag = argument.map(|argument| argument.tag.as_str());
    if matches!(function, "sum" | "filtered_sum")
        && matches!(argument_tag, Some("Int" | "Duration"))
    {
        return vec![rows::TARGET_CHECKED_SIGNED64.to_owned()];
    }
    if let Some(argument) = argument.filter(|argument| argument.tag == "Decimal") {
        let checked = match function {
            "sum" => rows::decimal_sum(family, argument).is_some_and(|sum| sum.checked),
            "avg" => rows::decimal_mean(family, argument).is_ok_and(|mean| mean.checked),
            "median" | "quantile" => decimal_quantile(family, Some(argument), fraction)
                .is_some_and(|quantile| quantile.checked),
            _ => false,
        };
        return Vec::from_iter(checked.then(|| rows::TARGET_CHECKED_DECIMAL.to_owned()));
    }
    if family == "postgres" && function == "avg" && argument_tag == Some("Float") {
        // Its `/` fails too when a mean that is not zero rounds to zero.
        return vec![
            rows::TARGET_CHECKED_BINARY64.to_owned(),
            rows::TARGET_CHECKED_BINARY64_UNDERFLOW.to_owned(),
        ];
    }
    if family == "postgres"
        && QUANTILE_FUNCTIONS.contains(&function)
        && argument_tag == Some("Float")
    {
        // Its `*` fails when a value that is not zero times its weight rounds to zero.
        return vec![rows::TARGET_CHECKED_BINARY64_UNDERFLOW.to_owned()];
    }
    if (matches!(function, "sum" | "avg") || SPREAD_FUNCTIONS.contains(&function))
        && argument_tag == Some("Float")
    {
        return vec![rows::TARGET_CHECKED_BINARY64.to_owned()];
    }
    Vec::new()
}

/// py: `_project/project_sql_emission_aggregation.py:1747`
pub fn unsupported_function(function: Option<&str>) -> (String, String) {
    if matches!(function, Some("sum" | "avg")) {
        return (
            "PIE-B1003".to_owned(),
            "aggregate_result_not_admitted".to_owned(),
        );
    }
    (
        "PIE-B1003".to_owned(),
        "aggregate_function_not_admitted".to_owned(),
    )
}

/// py: `_project/project_sql_emission_aggregation.py:1757`
/// Rule attribution for the retained aggregation demand families (`entry.family.value`,
/// `entry.subject.kind.value`).
pub fn demand_rule(family: &str, subject_kind: &str) -> Option<&'static str> {
    if family != "aggregation" {
        return None;
    }
    Some(
        DEMAND_RULES
            .iter()
            .find(|(kind, _)| *kind == subject_kind)
            .map_or("R12", |(_, rule)| *rule),
    )
}

/// py: `_project/project_sql_emission_aggregation.py:1764`
/// This stage's own generated nodes: each determinant and each occurrence; a nested
/// determinant is one per carrier.
pub fn node_count(stage: &AggregateStage, value_nodes: impl Fn(&rows::RowValue) -> i64) -> i64 {
    let mut total: i64 = stage
        .keys
        .iter()
        .map(|key| match key {
            StageKey::Key(_) => 1,
            StageKey::Group(group) => group.carriers.len() as i64,
        })
        .sum();
    for value in &stage.values {
        total += 1;
        total += value.argument.as_ref().map_or(0, &value_nodes);
        total += value.delimiter.as_ref().map_or(0, &value_nodes);
        total += value.extra_arguments.iter().map(&value_nodes).sum::<i64>();
        total += value
            .order_by
            .iter()
            .map(|order| value_nodes(&order.value))
            .sum::<i64>();
    }
    total
}

/// py: `_project/project_sql_emission_aggregation.py:1779`
/// Every definition's stage schedule and every retained aggregation binding.
pub fn blocks_admitted(plan: &ProjectSQLPlan, single_input_use: bool) -> bool {
    let stages = aggregated_definitions(plan);
    if stages.len() != plan.aggregations.len() {
        return false;
    }
    // A SET definition owns no stage block and one input use per operand; its own admission
    // belongs to the SET owner. An Unnest is realized by its exact JOIN input.
    let sets: HashSet<&Arc<Ref>> = (plan.set_bodies.iter().map(|b| &b.definition))
        .chain(plan.values_bodies.iter().map(|b| &b.definition))
        .chain(plan.unnests.iter().map(|u| &u.definition))
        .collect();
    let named: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| !is_source_definition(d) && !sets.contains(&d.r#ref))
        .collect();
    let blocks_by_definition = _grouped(&plan.blocks, |b| &b.definition);
    let named_refs: HashSet<&Arc<Ref>> = named.iter().map(|d| &d.r#ref).collect();
    if blocks_by_definition.keys().collect::<HashSet<_>>() != named_refs {
        return false;
    }
    let aggregation_refs: HashSet<&Arc<Ref>> = plan.aggregations.iter().map(|s| &s.r#ref).collect();
    if plan
        .aggregate_risks
        .iter()
        .any(|risk| !aggregation_refs.contains(&risk.aggregation))
    {
        return false;
    }
    let joined: HashSet<&Arc<Ref>> = plan.joins.iter().map(|j| &j.definition).collect();
    let keys = _grouped(&plan.group_keys, |k| &k.aggregation);
    let values = _grouped(&plan.aggregates, |v| &v.aggregation);
    let projections = _grouped(&plan.aggregate_projections, |p| &p.block);
    let scalar_projections = _grouped(&plan.projections, |p| &p.block);
    for definition in named {
        let mut blocks = blocks_by_definition[&definition.r#ref].clone();
        blocks.sort_by_key(|b| b.position);
        let kinds: Vec<&str> = blocks.iter().map(|b| b.kind.value()).collect();
        let windowed = kinds.contains(&"window");
        let stage = stages.get(&definition.r#ref);
        if !stage_schedule_valid(&kinds, stage.is_some(), windowed)
            || blocks
                .iter()
                .enumerate()
                .any(|(i, b)| b.position != i as i64)
            || (single_input_use
                && plan
                    .input_uses
                    .iter()
                    .filter(|u| Arc::ptr_eq(&u.consumer, &definition.r#ref))
                    .count()
                    != 1)
        {
            return false;
        }
        for (position, block) in blocks.iter().enumerate() {
            // A joined definition reads its own JOIN tail, so only an ordinary first stage
            // declares the relation input operator.
            let mut expected: Vec<&str> = if position == 0 && !joined.contains(&definition.r#ref) {
                vec!["relation_input"]
            } else {
                Vec::new()
            };
            let Some(operators) = operators(block.kind.value()) else {
                return false;
            };
            expected.extend(operators);
            if block
                .operators
                .iter()
                .map(operator_kind)
                .collect::<Vec<_>>()
                != expected
            {
                return false;
            }
        }
        let last = &blocks[blocks.len() - 1];
        let Some(stage) = stage else {
            if projections.get(&last.r#ref).is_some_and(|p| !p.is_empty()) {
                return false;
            }
            continue;
        };
        let aggregate = kinds
            .iter()
            .position(|k| *k == "aggregate")
            .expect("aggregated");
        if !_stage_bound(stage, &blocks[aggregate], &keys, &values) {
            return false;
        }
        let items = projections
            .get(&last.r#ref)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        // A windowed body's visible projection mixes this aggregation's results with its own
        // window results, so each aggregate projection is checked against the export it
        // actually claims rather than by position.
        let mut claimed: HashSet<&Arc<Ref>> = items.iter().map(|item| &item.export).collect();
        if claimed.len() != items.len()
            || items
                .iter()
                .any(|item| !Arc::ptr_eq(&item.aggregation, &stage.r#ref))
        {
            return false;
        }
        for item in scalar_projections.get(&last.r#ref).into_iter().flatten() {
            if !claimed.insert(&item.export) {
                return false;
            }
        }
        if !windowed
            && (claimed.len() != definition.exports.len()
                || definition
                    .exports
                    .iter()
                    .any(|export| !claimed.contains(&export.r#ref)))
        {
            return false;
        }
    }
    true
}

/// py: `_project/project_sql_emission_aggregation.py:1869`
/// `getattr(item, attribute)` is the `attribute` accessor.
pub fn _grouped<T, K: std::hash::Hash + Eq + Clone>(
    items: &[Arc<T>],
    attribute: impl Fn(&T) -> &K,
) -> IndexMap<K, Vec<Arc<T>>> {
    let mut result: IndexMap<K, Vec<Arc<T>>> = IndexMap::new();
    for item in items {
        result
            .entry(attribute(item).clone())
            .or_default()
            .push(item.clone());
    }
    result
}

/// py: `_project/project_sql_emission_aggregation.py:1876`
/// One aggregation's complete ordered determinants, occurrences and ports.
pub fn _stage_bound(
    stage: &ProjectSQLAggregation,
    block: &ProjectSQLSelectBlock,
    keys: &IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLGroupKey>>>,
    values: &IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLAggregate>>>,
) -> bool {
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
    let mut ordered_keys = keys.get(&stage.r#ref).cloned().unwrap_or_default();
    ordered_keys.sort_by_key(|item| item.position);
    let mut ordered_values = values.get(&stage.r#ref).cloned().unwrap_or_default();
    ordered_values.sort_by_key(|item| item.position);
    let grouped = stage.mode == Mode::Grouped;
    let counted = |positions: Vec<i64>| positions.iter().enumerate().all(|(i, p)| *p == i as i64);
    let results: Vec<Arc<Ref>> = (ordered_keys.iter().map(|item| item.result.clone()))
        .chain(ordered_values.iter().map(|item| item.result.clone()))
        .collect();
    !(!Arc::ptr_eq(&stage.block, &block.r#ref)
        || block.inputs != stage.inputs
        || block.exports != stage.results
        || !counted(ordered_keys.iter().map(|item| item.position).collect())
        || !counted(ordered_values.iter().map(|item| item.position).collect())
        || ordered_keys
            .iter()
            .map(|item| &item.r#ref)
            .ne(stage.keys.iter())
        || ordered_values
            .iter()
            .map(|item| &item.r#ref)
            .ne(stage.aggregates.iter())
        || stage.results != results
        || grouped != !ordered_keys.is_empty()
        || ordered_values.is_empty()
        || stage.empty_input.value()
            != (if grouped && !stage.sets.iter().any(Vec::is_empty) {
                "no_groups"
            } else {
                "one_global_row"
            })
        || !matches!(stage.mode, Mode::Grouped | Mode::Global))
}

/// py: `_project/project_sql_emission_aggregation.py:2337`
/// Realize the exact visible projection of one aggregation's result ports (Python's unread
/// `request` dropped; `symbol` is always `SQLSymbol`).
pub fn build_projections(
    stage: &ProjectSQLAggregation,
    block: &ProjectSQLSelectBlock,
    exports: &[Arc<ProjectSQLPort>],
    terminals: &[crate::_project::project_sql_emission_scopes::Terminal],
    available: &crate::_project::project_sql_emission_ast::Available,
    projections: &[Arc<ProjectSQLAggregateProjection>],
    r#final: bool,
) -> Result<
    Vec<crate::_project::project_sql_emission_ast::RowColumn>,
    Arc<crate::_project::project_sql_emission_contract::Blocker>,
> {
    use crate::_project::project_sql_emission_ast::{RowColumn, problem, terminal_ref};
    use crate::_project::project_sql_emission_results::PortObject;
    use crate::py::StageColumnOrNestedRead as Read;
    if projections.len() != exports.len() || terminals.len() != exports.len() {
        return Err(problem(
            "PIE-B1001",
            "internal_aggregate_projection_denominator",
            &block.r#ref,
            None,
        ));
    }
    let mut columns = Vec::new();
    for (position, ((projection, export), terminal)) in
        projections.iter().zip(exports).zip(terminals).enumerate()
    {
        if !Arc::ptr_eq(&projection.block, &block.r#ref)
            || !Arc::ptr_eq(&projection.aggregation, &stage.r#ref)
            || !Arc::ptr_eq(&projection.export, &export.r#ref)
        {
            return Err(problem(
                "PIE-B1001",
                "internal_aggregate_projection_drift",
                &projection.r#ref,
                None,
            ));
        }
        let read = match available.get(&projection.input) {
            None => {
                return Err(problem(
                    "PIE-B1001",
                    "internal_aggregate_projection_outside_result_scope",
                    &projection.r#ref,
                    None,
                ));
            }
            Some(Read::NestedRead(read)) => {
                let terminal = match terminal {
                    crate::_project::project_sql_emission_scopes::Terminal::ProjectSQLPort(p) => {
                        PortObject::Port(p.clone())
                    }
                    crate::_project::project_sql_emission_scopes::Terminal::ProjectSQLResultPort(
                        p,
                    ) => PortObject::Result(p.clone()),
                    crate::_project::project_sql_emission_scopes::Terminal::Compiled(p) => {
                        PortObject::Compiled(p.clone())
                    }
                };
                columns.push(RowColumn::ResultGroup(
                    crate::_project::project_sql_emission_nested::carry_group(
                        read,
                        &PortObject::Port(export.clone()),
                        position as i64,
                        r#final,
                        &terminal,
                        None,
                    ),
                ));
                continue;
            }
            Some(Read::StageColumn(read)) => read.clone(),
        };
        let label = if r#final {
            export.identity.name.clone()
        } else {
            format!("c{position}")
        };
        let mut column = (*read).clone();
        column.position = position as i64;
        column.name = label.clone();
        column.terminal = terminal_ref(terminal).clone().into();
        columns.push(RowColumn::AggregateProjection(Arc::new(
            AggregateProjectionColumn {
                ordinal: position as i64,
                export: export.clone(),
                projection: projection.clone(),
                input_port: projection.input.clone(),
                read,
                symbol: SQLSymbol::new(position as i64 + 1, export.r#ref.clone(), label.clone()),
                label,
                column: Arc::new(column),
            },
        )));
    }
    Ok(columns)
}

/// py: `_project/project_sql_emission_aggregation.py:2400`
#[derive(Debug)]
pub struct CompiledAggregateSubject {
    pub r#ref: Arc<CompiledIRReference>,
}
impl PartialEq for CompiledAggregateSubject {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledAggregateSubject {}
impl std::hash::Hash for CompiledAggregateSubject {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_aggregation.py:2407`
pub const _RANKED_UNIT_RECORDS: &[&str] = &[
    "scan",
    "row",
    "join",
    "window",
    "aggregate",
    "result",
    "set",
    "values",
    "table_function",
    "unnest",
    "expression_block_use",
    "capture_use",
    "any_filter",
    "any_value",
    "predicate_call",
    "match_use",
    "slot",
];

/// py: `_project/project_sql_emission_aggregation.py:2430`
/// Whether each address is a value read by the `consumer` unit through its own input use (of
/// one of `ports`).
pub fn _compiled_reads(
    records: &_CompiledRecords,
    addresses: &Value,
    consumer: &Record,
    ports: Option<&Value>,
) -> _Compiled<bool> {
    let Value::Tuple(addresses) = addresses else {
        return Ok(false);
    };
    let consumer_address = Value::Address(consumer.address.clone());
    for address in addresses {
        let holds = _py_kind(address)? == "read"
            && matches!(_py_at(records, address)?.get("role")?, Value::Str(r) if r == "value")
            && *_py_at(records, _py_at(records, address)?.get("use")?)?.get("consumer")?
                == consumer_address
            && _py_at(records, _py_at(records, address)?.get("use")?)?.get("producer")?
                == consumer.get("input")?
            && match ports {
                None => true,
                Some(ports) => _py_contains(ports, _py_at(records, address)?.get("port")?)?,
            };
        if !holds {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The result of `_ranked_compiled_filter`: the source port addresses its `is not None` tests
/// read, and the source port records its `f == p` tests read.
type RankedFilter = (Vec<Address>, Vec<Arc<Record>>);

/// py: `_project/project_sql_emission_aggregation.py:2444`
/// `_ranked_filter` over records, each operation and parameter read once (see the Python
/// docstring); `seen` collects the operations and parameter reads it visits.
pub fn _ranked_compiled_filter(
    records: &_CompiledRecords,
    address: &Value,
    r#where: &Record,
    seen: &mut Vec<Address>,
) -> _Compiled<Option<RankedFilter>> {
    let visited = |seen: &Vec<Address>, value: &Value| {
        value
            .address()
            .is_some_and(|address| seen.contains(address))
    };
    if visited(seen, address) || _py_kind(address)? != "operation" {
        return Ok(None);
    }
    let at = address.address().expect("an operation's address").clone();
    seen.push(at);
    let record = _py_at(records, address)?;
    let (operator, operands) = (record.get("operator")?, record.get("operands")?);
    let pair = |role: &str, token: &str| {
        matches!(operator, Value::Tuple(parts)
            if matches!(parts.as_slice(), [Value::Str(a), Value::Str(b)] if a == role && b == token))
    };
    if pair("binary", "and") {
        if _py_len(operands)? != 2 {
            return Ok(None);
        }
        // Both sides are visited before either is tested (a generator unpacked in two).
        let mut found = Vec::new();
        for operand in _py_iter(operands)? {
            found.push(_ranked_compiled_filter(records, &operand, r#where, seen)?);
        }
        let [Some(left), Some(right)] = <[Option<RankedFilter>; 2]>::try_from(found)
            .unwrap_or_else(|_| unreachable!("two operands"))
        else {
            return Ok(None);
        };
        return Ok(Some((
            [left.0, right.0].concat(),
            [left.1, right.1].concat(),
        )));
    }
    let null_test = pair("null_test", "is_not_null");
    if !(null_test || pair("comparison", "=="))
        || _py_len(operands)? != if null_test { 1 } else { 2 }
        || !_compiled_reads(records, &_py_slice(operands, 0, Some(1))?, r#where, None)?
    {
        return Ok(None);
    }
    let port = _py_at(
        records,
        _py_at(records, &_py_first(operands)?)?.get("port")?,
    )?;
    if _py_len(operands)? == 1 {
        let nullable = _py_index(port.get("logical")?, 1)?;
        return Ok(matches!(&nullable, Value::Str(n) if n == "nullable")
            .then(|| (vec![port.address.clone()], Vec::new())));
    }
    let right = _py_index(operands, 1)?;
    if visited(seen, &right) || _py_kind(&right)? != "parameter_read" {
        return Ok(None);
    }
    seen.push(right.address().expect("a parameter read's address").clone());
    let parameter = _py_at(records, _py_at(records, &right)?.get("parameter")?)?;
    if !matches!(parameter.get("tag")?, Value::Str(t) if t == "Int")
        || *parameter.get("nullable")? != Value::Bool(false)
    {
        return Ok(None);
    }
    Ok(Some((Vec::new(), vec![port.clone()])))
}

/// py: `_project/project_sql_emission_aggregation.py:2485`
/// Whether a source port reads a non-null BIGINT field, by its record.
pub fn _compiled_bigint(records: &_CompiledRecords, port: &Record) -> _Compiled<bool> {
    use pyvalue::json::{Key, Value as J};
    let Value::Str(physical) = _py_at(records, port.get("source")?)?.get("physical")? else {
        return Ok(false);
    };
    let described = pyvalue::json_read::loads(
        &pyvalue::PyStr::from(physical.as_str()),
        &mut pyvalue::json_read::Hooks::default(),
    )
    .map_err(|_| SchemaError::Python("ValueError"))?;
    let J::Object(pairs) = &described else {
        return Err(SchemaError::Python("AttributeError"));
    };
    let named = |key: &Key, name: &str| matches!(key, Key::Str(k) if k.as_str() == Some(name));
    // `dict.get`: the last of duplicate keys wins.
    let get = |pairs: &[(Key, J)], name: &str| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| named(key, name))
            .map(|(_, value)| value.clone())
    };
    let storage = match get(pairs, "storage") {
        Some(J::Object(items)) => {
            !items.is_empty()
                && items.iter().all(|(key, _)| named(key, "kind"))
                && matches!(get(&items, "kind"), Some(J::Str(kind)) if kind.as_str() == Some("my_bigint"))
        }
        _ => false,
    };
    Ok(storage && matches!(get(pairs, "nullable"), Some(J::Bool(false))))
}

/// py: `_project/project_sql_emission_aggregation.py:2497`
/// Compiled replay's `ranked_statement`, from the records alone: the address of the one
/// aggregate of a qualified statement, or None (see the Python docstring).
pub fn ranked_records(
    records: &_CompiledRecords,
    entry: &Record,
    only: Option<&Address>,
) -> _Compiled<Option<Address>> {
    let empty = |value: &Value| matches!(value, Value::Tuple(items) if items.is_empty());
    let text =
        |value: &Value, expected: &str| matches!(value, Value::Str(item) if item == expected);
    let owner = entry.get("declaration")?;
    let terminal = _py_at(records, entry.get("terminal")?)?;
    let result = (terminal.address.kind == "result").then_some(terminal);
    let projection = match result {
        Some(result) => _py_at(records, result.get("input")?)?,
        None => terminal,
    };
    if !empty(entry.get("requests")?)
        || !empty(entry.get("retained")?)
        || projection.address.kind != "row"
        || !text(projection.get("stage")?, "projection")
        || !matches!(projection.get("predicate")?, Value::None)
        || _py_kind(projection.get("input")?)? != "aggregate"
    {
        return Ok(None);
    }
    let aggregate = _py_at(records, projection.get("input")?)?;
    if only.is_some_and(|only| aggregate.address != *only) {
        return Ok(None);
    }
    let r#where = _py_at(records, aggregate.get("input")?)?;
    let source = if r#where.address.kind == "row" {
        _py_at(records, r#where.get("input")?)?
    } else {
        r#where
    };
    let filtered = !Arc::ptr_eq(r#where, source);
    // `u not in (None, source)`: records compare as frozen dataclasses.
    let units: Vec<&Arc<Record>> = [result, Some(projection), Some(aggregate), Some(r#where)]
        .into_iter()
        .flatten()
        .filter(|unit| ***unit != **source)
        .collect();
    let (keys, values) = (aggregate.get("keys")?, aggregate.get("values")?);
    let outputs = aggregate.get("outputs")?;
    let keyed = _py_truthy(keys);
    if source.address.kind != "source"
        || filtered
            && (!text(r#where.get("stage")?, "where")
                || matches!(r#where.get("predicate")?, Value::None)
                || !_compiled_reads(records, r#where.get("values")?, r#where, None)?)
    {
        return Ok(None);
    }
    for unit in &units {
        if unit.get("owner")? != owner {
            return Ok(None);
        }
    }
    if _py_len(keys)? > 1
        || !text(
            aggregate.get("mode")?,
            if keyed { "grouped" } else { "global" },
        )
        || !_compiled_reads(records, keys, aggregate, None)?
        || !_py_truthy(values)
        || _py_len(outputs)? != _py_len(keys)? + _py_len(values)?
    {
        return Ok(None);
    }
    let selected = _py_slice(projection.get("values")?, 0, Some(_py_len(outputs)?))?;
    if !_compiled_reads(records, &selected, projection, Some(outputs))? {
        return Ok(None);
    }
    let mut ports = Vec::new();
    for read in _py_iter(&selected)? {
        ports.push(_py_at(records, &read)?.get("port")?.clone());
    }
    if Value::Tuple(ports) != *outputs {
        return Ok(None);
    }
    for value in _py_iter(values)? {
        let record = _py_at(records, &value)?;
        if _py_kind(&value)? != "aggregate_value"
            || !matches!(record.get("function")?, Value::Str(f) if ORDERED_VALUE_FUNCTIONS.contains(&f.as_str()))
            || !_compiled_reads(records, record.get("arguments")?, aggregate, None)?
            || _py_len(record.get("arguments")?)? != 1
            || !_py_truthy(record.get("order_by")?)
        {
            return Ok(None);
        }
        let mut ordered = Vec::new();
        for item in _py_iter(record.get("order_by")?)? {
            ordered.push(_py_at(records, &item)?.get("value")?.clone());
        }
        if !_compiled_reads(records, &Value::Tuple(ordered), aggregate, None)? {
            return Ok(None);
        }
    }
    if keyed {
        let Some(result) = result else {
            return Ok(None);
        };
        let extra = _py_slice(projection.get("values")?, _py_len(outputs)?, None)?;
        let ordering = result.get("ordering")?;
        let first = || _py_first(ordering);
        if !matches!(result.get("distinct")?, Value::Bool(false))
            || !matches!(result.get("limit")?, Value::None)
            || !matches!(result.get("limit_literal")?, Value::None)
            || _py_len(&extra)? != 1
            || !_compiled_reads(
                records,
                &extra,
                projection,
                Some(&_py_slice(outputs, 0, Some(1))?),
            )?
            || !_compiled_reads(
                records,
                result.get("projection")?,
                result,
                Some(&_py_slice(
                    projection.get("outputs")?,
                    0,
                    Some(_py_len(outputs)?),
                )?),
            )?
            || _py_len(ordering)? != 1
            || !text(&_py_index(&first()?, 1)?, "asc")
            || !_compiled_reads(
                records,
                &_py_slice(&first()?, 0, Some(1))?,
                result,
                Some(projection.get("outputs")?),
            )?
            || *_py_at(
                records,
                _py_at(records, &_py_first(&first()?)?)?.get("port")?,
            )?
            .get("source")?
                != _py_first(&extra)?
        {
            return Ok(None);
        }
    } else if result.is_some() || _py_len(projection.get("values")?)? != _py_len(outputs)? {
        return Ok(None);
    }
    let mut seen: Vec<Address> = Vec::new();
    let found = if filtered {
        _ranked_compiled_filter(records, r#where.get("predicate")?, r#where, &mut seen)?
    } else {
        Some((Vec::new(), Vec::new()))
    };
    let Some((tested, compared)) = found else {
        return Ok(None);
    };
    // The source port an aggregate read reads, through the WHERE row.
    let origin = |read: &Value| -> _Compiled<Value> {
        let port = _py_at(records, read)?.get("port")?;
        if !filtered {
            return Ok(port.clone());
        }
        Ok(_py_at(records, _py_at(records, port)?.get("source")?)?
            .get("port")?
            .clone())
    };
    // `lists` and `order` are Python sets: equal members collapse.
    let mut lists: Vec<Vec<(Value, Value)>> = Vec::new();
    for value in _py_iter(values)? {
        let mut fields = Vec::new();
        for item in _py_iter(_py_at(records, &value)?.get("order_by")?)? {
            let item = _py_at(records, &item)?;
            let order = Value::Tuple(vec![
                item.get("direction")?.clone(),
                item.get("nulls")?.clone(),
            ]);
            fields.push((origin(item.get("value")?)?, order));
        }
        if !lists.contains(&fields) {
            lists.push(fields);
        }
    }
    let order: Vec<&Value> = lists.iter().flatten().map(|(port, _)| port).collect();
    let mut distinct = tested.clone();
    distinct.sort();
    distinct.dedup();
    let parameters = records.keys().filter(|a| a.kind == "parameter").count();
    if lists.len() != 1
        || distinct.len() != tested.len()
        || !tested
            .iter()
            .all(|port| order.contains(&&Value::Address(port.clone())))
        || compared.len() > 1
        || compared.len() != parameters
    {
        return Ok(None);
    }
    for port in &compared {
        let refused = if keyed {
            Value::Address(port.address.clone()) != origin(&_py_first(keys)?)?
        } else {
            !_compiled_bigint(records, port)?
        };
        if refused {
            return Ok(None);
        }
    }
    let counted = records
        .keys()
        .filter(|a| {
            _RANKED_UNIT_RECORDS.contains(&a.kind.as_str())
                || matches!(a.kind.as_str(), "operation" | "parameter_read" | "source")
        })
        .count();
    if counted != units.len() + 1 + seen.len() {
        return Ok(None);
    }
    Ok(Some(aggregate.address.clone()))
}

/// A lowering-built aggregate output's argument: a row value, or a nested GROUP BY key's whole
/// group (D73.05).
#[derive(Clone)]
pub enum CompiledArgument {
    Value(rows::RowValue),
    Nested(Arc<crate::_project::project_sql_emission_unnest::NestedRead>),
}

/// One lowering-built aggregate output: `(argument, delimiters, order_by_values, repeats)`.
pub type CompiledAggregateArgument = (
    Option<CompiledArgument>,
    Vec<rows::RowValue>,
    Vec<(rows::RowValue, String, NullOrder)>,
    Vec<SumOperands>,
);

/// `records[records[address].get("source")]` of one output port address.
fn _output_source<'a>(
    records: &'a _CompiledRecords,
    address: &Value,
) -> _Compiled<&'a Arc<Record>> {
    _py_at(records, _py_at(records, address)?.get("source")?)
}

/// py: `_project/project_sql_emission_aggregation.py:2656`
/// A compiled MySQL aggregation that `ranked_records` names, by at most one non-null BIGINT key
/// read (`ranked_inputs` over resolved inputs).
pub fn _ranked_compiled_stage(
    records: &_CompiledRecords,
    record: &Record,
    arguments: &[CompiledAggregateArgument],
) -> _Compiled<bool> {
    let outputs = _py_iter(record.get("outputs")?)?;
    let mut keys = Vec::new();
    for (address, (argument, ..)) in outputs.iter().zip(arguments) {
        if _output_source(records, address)?.address.kind == "read" {
            keys.push(argument);
        }
    }
    if outputs.len() != arguments.len() {
        return Err(SchemaError::Python("ValueError"));
    }
    Ok(keys.into_iter().all(|key| {
        matches!(key, Some(CompiledArgument::Value(rows::RowValue::SQLStageReference(key)))
            if ranked_key(Some(&key.realization), true))
    }))
}

fn compiled_order(items: &[(rows::RowValue, String, NullOrder)]) -> Vec<Arc<AggregateOrderItem>> {
    let item = |(value, direction, nulls): &(rows::RowValue, String, NullOrder)| {
        Arc::new(AggregateOrderItem {
            value: value.clone(),
            direction: direction.clone(),
            nulls: *nulls,
        })
    };
    items.iter().map(item).collect()
}

/// py: `_project/project_sql_emission_aggregation.py:2672`
/// Realize resolved aggregate inputs with the same R12/R13 laws.
pub fn build_compiled_stage(
    plan: &pietto_plan::_project::project_sql_plan::CompiledSQLPlan,
    record: &Record,
    arguments: &[CompiledAggregateArgument],
    again: &[Vec<CompiledAggregateArgument>],
) -> _Compiled<(
    Vec<crate::_project::project_sql_emission_ast::RowColumn>,
    Arc<AggregateStage>,
)> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_aggregation.build_compiled_stage",
    );
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &pietto_plan::_project::project_sql_plan::CompiledSQLPlan,
            &Record,
            &[CompiledAggregateArgument],
            &[Vec<CompiledAggregateArgument>],
        ) -> _Compiled<(
            Vec<crate::_project::project_sql_emission_ast::RowColumn>,
            Arc<AggregateStage>,
        )>,
    >("aggregation.build_compiled_stage")
    {
        return replaced(plan, record, arguments, again);
    }
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::_project::project_sql_emission_results::PortObject;
    use pietto_project_base::_project::project_compiled_schema::CompiledError;
    let fail = |category: &str| Err(SchemaError::Compiled(CompiledError::new(category)));
    let key_error = || SchemaError::Python("KeyError");
    let ast = Ast::default();
    let records = &plan.ir.completed.root.records;
    let facts: HashMap<&Address, _> = (plan.ir.completed.facts.iter())
        .map(|f| (&*f.address, f))
        .collect();
    let reference = |address: &Address| plan.references.get(address).cloned().ok_or_else(key_error);
    let family = match records
        .get(&Address::new("target", 0))
        .ok_or_else(key_error)?
        .get("family")?
    {
        Value::Str(family) => family.clone(),
        _ => return Err(SchemaError::Python("TypeError")),
    };
    let family = family.as_str();
    let query = || {
        records
            .get(&plan.ir.completed.root.description.query)
            .ok_or_else(key_error)
    };
    let stage: AggregationObject = OrCompiled::Compiled(Arc::new(CompiledAggregateSubject {
        r#ref: reference(&record.address)?,
    }));
    let outputs = _py_iter(record.get("outputs")?)?;
    let mut keys: Vec<StageKey> = Vec::new();
    let mut values: Vec<Arc<AggregateValueColumn>> = Vec::new();
    let mut columns: Vec<RowColumn> = Vec::new();
    let mut ranked = None;
    for (index, (address, supplied)) in outputs.iter().zip(arguments).enumerate() {
        let position = index as i64;
        let port = plan
            .ports
            .get(address.address().ok_or_else(key_error)?)
            .ok_or_else(key_error)?;
        let expression = _output_source(records, address)?;
        let subject = Arc::new(CompiledAggregateSubject {
            r#ref: reference(&expression.address)?,
        });
        let name = port.identity.name.clone();
        let symbol = SQLSymbol::new(position, port.r#ref.clone(), name.clone());
        let (argument, delimiters, order_by_values, repeats) = supplied;
        let read = expression.address.kind == "read";
        if read && let Some(CompiledArgument::Nested(argument)) = argument {
            if !delimiters.is_empty() || !order_by_values.is_empty() {
                return fail("COMPILED_GROUP_KEY");
            }
            // shortcut: `carry_group` reads project plan refs and panics on a compiled port;
            // upgrade with the compiled nested collect (no compiled golden has a nested key).
            let port = PortObject::Compiled(port.clone());
            let column = crate::_project::project_sql_emission_nested::carry_group(
                argument, &port, position, false, &port, None,
            );
            keys.push(StageKey::Group(column.clone()));
            columns.push(RowColumn::ResultGroup(column));
            continue;
        }
        let argument = match argument {
            None => None,
            Some(CompiledArgument::Value(value)) => Some(value),
            Some(CompiledArgument::Nested(_)) => return Err(SchemaError::Python("TypeError")),
        };
        if read {
            let key = match argument {
                Some(rows::RowValue::SQLStageReference(key))
                    if delimiters.is_empty() && order_by_values.is_empty() =>
                {
                    key
                }
                _ => return fail("COMPILED_GROUP_KEY"),
            };
            if group_key_problem(&key.realization, true).is_some() {
                return fail("COMPILED_GROUP_KEY");
            }
            let read = key.column.clone();
            let subject: KeyObject = OrCompiled::Compiled(subject);
            let mut column = (*read).clone();
            column.realization = (facts.get(address.address().ok_or_else(key_error)?))
                .ok_or_else(key_error)?
                .realization
                .clone();
            column.position = position;
            column.name = name.clone();
            column.terminal = port.r#ref.clone().into();
            column.scope = None;
            column.aggregate = Some(Arc::new(AggregateOrigin {
                kind: "group_key".to_owned(),
                aggregation: stage.clone(),
                result: port.r#ref.clone().into(),
                inputs: vec![read.terminal.clone()],
                key: Some(subject.clone()),
                aggregate: None,
                function: None,
            }));
            let column = Arc::new(AggregateKeyColumn {
                ordinal: position,
                export: OrCompiled::Compiled(port.clone()),
                key: subject,
                input_port: key.port.clone(),
                read,
                symbol,
                label: name,
                column: Arc::new(column),
            });
            keys.push(StageKey::Key(column.clone()));
            columns.push(RowColumn::AggregateKey(column));
            continue;
        }
        let order_by = compiled_order(order_by_values);
        let (function, carried) = match expression.get("function")? {
            Value::Str(function) => aggregate_function(function),
            _ => return fail("COMPILED_AGGREGATE_SIGNATURE"),
        };
        if !SPELLING.iter().any(|(name, _)| *name == function) {
            return fail("COMPILED_AGGREGATE_SIGNATURE");
        }
        let flags = compiled_flag_keys(records, &expression.address)?;
        let flag = FLAG_FUNCTIONS.contains(&function);
        if flag == flags.is_empty() || argument.is_none() && function != "count" && !flag {
            return fail("COMPILED_AGGREGATE_SIGNATURE");
        }
        let realized =
            |value: &rows::RowValue, family: &str| rows::realization_of(&ast, value, family);
        let directed =
            |order: &AggregateOrderItem| matches!(order.direction.as_str(), "asc" | "desc");
        let refused = if function == "string_agg" {
            let argument = argument.expect("checked above");
            delimiters.len() != 1
                || order_by.is_empty()
                || string_agg_argument_problem(&realized(argument, "postgres")).is_some()
                || string_agg_argument_problem(&realized(&delimiters[0], "postgres")).is_some()
                || order_by.iter().any(|order| {
                    group_key_problem(&realized(&order.value, "postgres"), true).is_some()
                        || !directed(order)
                })
        } else if FILTERED_FUNCTIONS.contains(&function) {
            // A conditional sum's second argument value is its test.
            match argument {
                None => true,
                Some(argument) => {
                    delimiters.len() != usize::from(function == "filtered_sum")
                        || filtered_problem(
                            &ast,
                            function,
                            argument,
                            delimiters.first().unwrap_or(argument),
                            family,
                        )
                        .is_some()
                }
            }
        } else if function == "count_distinct_tuple" {
            // Every field of a distinct-tuple count, the first included.
            delimiters.is_empty()
                || !order_by.is_empty()
                || argument
                    .into_iter()
                    .chain(delimiters)
                    .any(|member| argument_problem(function, member, family, false).is_some())
        } else if ORDERED_VALUE_FUNCTIONS.contains(&function) {
            // A MySQL `first` or `last` is ranked only in the statement `ranked_records`
            // names, by a non-null BIGINT key at most.
            let ranked = match ranked {
                Some(ranked) => ranked,
                None => {
                    let found = family == "mysql"
                        && ranked_records(records, query()?, Some(&record.address))?.is_some()
                        && _ranked_compiled_stage(records, record, arguments)?;
                    *ranked.insert(found)
                }
            };
            !delimiters.is_empty()
                || order_by.is_empty()
                || argument.is_some_and(|argument| {
                    argument_problem(function, argument, family, ranked).is_some()
                })
                || order_by.iter().any(|order| {
                    order_key_problem(function, family, &realized(&order.value, family)).is_some()
                        || !directed(order)
                })
        } else if delimiters.len() != usize::from(function == "quantile")
            || delimiters.iter().any(|fraction| {
                !_input_terminals(fraction).is_empty()
                    || !admitted_fraction(family, argument.and_then(node_realization), fraction)
                    || realized(fraction, family).tag
                        != fraction_type(argument.and_then(node_realization))
            })
        {
            // Only a `quantile` has a second argument value: its fraction.
            true
        } else {
            argument.is_some_and(|argument| {
                argument_problem(function, argument, family, false).is_some()
            })
        };
        if refused {
            return fail("COMPILED_AGGREGATE_ARGUMENT");
        }
        let fact = facts
            .get(address.address().ok_or_else(key_error)?)
            .ok_or_else(key_error)?;
        let argument_realization = argument.and_then(node_realization);
        let retained = (
            fact.value_type.resolved_type.name.clone(),
            rows::nullability(fact.value_type.nullability),
        );
        let fraction = (delimiters.first().filter(|_| function == "quantile"))
            .map(|fraction| realized(fraction, family));
        let fraction = fraction.as_deref();
        let (expected, problem) =
            result_realization(family, function, argument_realization, fraction, &retained);
        let realization = match (problem, expected) {
            (None, Some(expected)) => {
                let realization = fact
                    .realization
                    .clone()
                    .ok_or(SchemaError::Python("AttributeError"))?;
                ((
                    &expected.tag,
                    &expected.storage,
                    &expected.nullable,
                    &expected.domain,
                ) == (
                    &realization.tag,
                    &realization.storage,
                    &realization.nullable,
                    &realization.domain,
                ))
                    .then_some(realization)
            }
            _ => None,
        };
        let Some(realization) = realization else {
            return fail("COMPILED_AGGREGATE_REALIZATION");
        };
        let inputs: Vec<rows::PlanRef> = if argument.is_some() {
            argument
                .into_iter()
                .chain(delimiters)
                .flat_map(_input_terminals)
                .chain(
                    order_by
                        .iter()
                        .flat_map(|order| _input_terminals(&order.value)),
                )
                .collect()
        } else {
            let ports = _py_iter(_py_at(records, record.get("use")?)?.get("ports")?)?;
            ports
                .iter()
                .map(|p| Ok(reference(p.address().ok_or_else(key_error)?)?.into()))
                .collect::<_Compiled<_>>()?
        };
        let subject: AggregateObject = OrCompiled::Compiled(subject);
        let mut terminal =
            rows::StageColumn::new(position, &name, port.r#ref.clone().into(), realization);
        terminal.aggregate = Some(Arc::new(AggregateOrigin {
            kind: "aggregate_result".to_owned(),
            aggregation: stage.clone(),
            result: port.r#ref.clone().into(),
            inputs,
            key: None,
            aggregate: Some(subject.clone()),
            function: Some(function.to_owned()),
        }));
        if carried {
            let Some(averaged) = argument_realization.filter(|value| value.tag == "Decimal") else {
                return fail("COMPILED_AGGREGATE_SIGNATURE");
            };
            terminal.mean = Some(Arc::new(averaged.clone()));
        }
        let tuple = function == "count_distinct_tuple";
        let has_row = !keys.is_empty()
            && (function != "sum"
                || !compiled_grouping_sets(records, &record.address)?
                    .iter()
                    .any(Vec::is_empty));
        let column = Arc::new(AggregateValueColumn {
            ordinal: position,
            export: OrCompiled::Compiled(port.clone()),
            aggregate: subject,
            function: function.to_owned(),
            spelling: spelling(family, function, argument_realization),
            distinct: DISTINCT_FUNCTIONS.contains(&function),
            argument_cast: argument_cast(family, function, argument_realization),
            argument: argument.cloned(),
            symbol,
            label: name,
            column: Arc::new(terminal),
            delimiter: if tuple {
                None
            } else {
                delimiters.first().cloned()
            },
            order_by,
            result_cast: result_cast(family, function, argument_realization, fraction),
            flags,
            again: Vec::new(),
            extra_arguments: if tuple {
                delimiters.clone()
            } else {
                Vec::new()
            },
            repeats: repeats.clone(),
            or_zero: or_zero(function, argument_realization, has_row),
        });
        values.push(column);
    }
    // The writings of the further SELECTs of grouping sets, where one holds a placeholder.
    for (place, column) in values.iter_mut().enumerate() {
        if !column.holds_placeholder() {
            continue;
        }
        let own = AggregateValueColumn::clone(column);
        let mut writings = Vec::new();
        for operands in again {
            let (argument, rest, order_by, repeats) = operands.get(place).ok_or_else(key_error)?;
            let argument = match argument {
                Some(CompiledArgument::Value(value)) => Some(value.clone()),
                None => None,
                Some(CompiledArgument::Nested(_)) => return Err(SchemaError::Python("TypeError")),
            };
            let tuple = own.function == "count_distinct_tuple";
            writings.push(Arc::new(AggregateValueColumn {
                argument,
                delimiter: rest.first().filter(|_| !tuple).cloned(),
                extra_arguments: if tuple { rest.clone() } else { Vec::new() },
                order_by: compiled_order(order_by),
                repeats: repeats.clone(),
                ..own.clone()
            }));
        }
        *column = Arc::new(AggregateValueColumn {
            again: writings,
            ..own
        });
    }
    columns.extend(values.iter().cloned().map(RowColumn::AggregateValue));
    if outputs.len() != arguments.len() {
        return Err(SchemaError::Python("ValueError"));
    }
    let mode = match record.get("mode")? {
        Value::Str(mode) if mode == "grouped" || mode == "global" => mode.clone(),
        _ => return fail("COMPILED_AGGREGATE_MODE"),
    };
    if keys.is_empty() == (mode == "grouped") {
        return fail("COMPILED_AGGREGATE_MODE");
    }
    let sets = compiled_grouping_sets(records, &record.address)?;
    let empty_input = if mode == "grouped" && !sets.iter().any(Vec::is_empty) {
        "no_groups"
    } else {
        "one_global_row"
    };
    Ok((
        columns,
        Arc::new(AggregateStage {
            aggregation: stage,
            keys,
            values,
            mode,
            empty_input: empty_input.to_owned(),
            sets,
        }),
    ))
}

/// A blocker `(code, detail)` the Python returns, or None.
pub type Problem = Option<(String, String)>;

fn problem(code: &str, detail: impl Into<String>) -> Problem {
    Some((code.to_owned(), detail.into()))
}

fn lookup<'a>(table: &[(&str, &'a str)], key: &str) -> &'a str {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .expect("table[key]")
}

/// `domain.get(key) is None`
fn absent(dict: &rows::Dict, key: &str) -> bool {
    matches!(dict.get(key), None | Some(pyvalue::json::Value::Null))
}

/// py: `_project/project_sql_emission_aggregation.py:378`
/// One group determinant's retained logical tag and nullability.
pub fn key_logical(key: &plan_aggregation::GroupKey) -> Option<(String, BoolOrStr)> {
    use pietto_plan::_project::project_sql_plan_aggregation::GroupKey as K;
    let field = match key {
        K::ProjectGroupKeyFact(fact) => Some(fact.key_field()),
        K::ProjectComputedGroupKeyFact(fact) => Some(fact.key_field.clone()),
        _ => None,
    };
    if let Some(field) = field {
        // `FIELD_NULLABILITY.get` covers every field nullability member.
        return Some((
            enums::field_tag(&field.resolved_type)?.to_owned(),
            crate::_project::project_sql_emission_sets::NULLABILITY(field.nullability),
        ));
    }
    let value_type = match key {
        K::ProjectJoinedGroupKeyOccurrence(o) => &o.value_type,
        K::ProjectJoinedComputedGroupKeyOccurrence(o) => &o.value_type,
        _ => unreachable!("matched above"),
    };
    known_type(value_type)
}

/// The tag and `VALUE_NULLABILITY[...]` of a KNOWN value type, a builtin or an `enum`.
pub(super) fn known_type(
    value_type: &pietto_semantic::semantic::model::ValueType,
) -> Option<(String, BoolOrStr)> {
    use pietto_semantic::semantic::model::ValueTypeKind;
    if value_type.kind != ValueTypeKind::Known {
        return None;
    }
    Some((
        enums::value_tag(&value_type.resolved_type)?.to_owned(),
        VALUE_NULLABILITY(value_type.nullability),
    ))
}

/// py: `_project/project_sql_emission_aggregation.py:810`
/// The aggregate result's own retained logical tag and nullability.
pub fn result_value(source: &Aggregate) -> Option<(String, BoolOrStr)> {
    known_type(&plan_aggregation::result_type(source))
}

/// py: `_project/project_sql_emission_aggregation.py:1066`
/// A string_agg order key compares like a group key, a PostgreSQL Float included (E6); a
/// `first` or `last` key orders like a relation ORDER BY key (R19).
pub fn order_key_problem(function: &str, family: &str, realization: &Realization) -> Problem {
    if function == "string_agg" {
        return group_key_problem(realization, true);
    }
    if family == "mysql" {
        // Only the keys the S13 qualification ordered by (`ranked_key`).
        if ranked_key(Some(realization), false) {
            return None;
        }
        return Some(problem_of("PIE-B1003", "first_last_not_admitted"));
    }
    if crate::_project::project_sql_emission_results::order_admitted(family, realization) {
        return None;
    }
    Some(problem_of("PIE-B1003", "first_last_order_key_not_admitted"))
}

/// `(code, detail)` as a `Problem` item.
fn problem_of(code: &str, detail: &str) -> (String, String) {
    (code.to_owned(), detail.to_owned())
}

/// Whether a realized value reads a field: a direct reference, or an operation over one.
fn reads_field(value: &rows::RowValue) -> bool {
    match value {
        rows::RowValue::SQLStageReference(_) => true,
        rows::RowValue::SQLOperation(_) => rows::value_nodes(value)
            .iter()
            .any(|node| matches!(node, rows::RowValue::SQLStageReference(_))),
        _ => false,
    }
}

/// The type of the fraction of a quantile: that of its position, which is exact among Decimals.
pub fn fraction_type(argument: Option<&Realization>) -> &'static str {
    match argument {
        Some(argument) if argument.tag == "Decimal" => "Decimal",
        _ => "Float",
    }
}

/// Whether a quantile of `argument` takes this fraction. A header parameter can bring one outside
/// 0.0 to 1.0, which only `PERCENTILE_CONT` refuses, PostgreSQL's SQL of an Int.
fn admitted_fraction(
    family: &str,
    argument: Option<&Realization>,
    fraction: &rows::RowValue,
) -> bool {
    !rows::mysql_reads_slot(fraction)
        || family == "postgres" && argument.is_some_and(|argument| argument.tag == "Int")
}

/// `argument.realization` of a node that has one (a constant chain has none).
pub fn node_realization(value: &rows::RowValue) -> Option<&Realization> {
    match value {
        rows::RowValue::SQLStageReference(v) => Some(&v.realization),
        rows::RowValue::SQLOperation(v) => Some(&v.realization),
        rows::RowValue::SQLParameterRead(v) => Some(&v.realization),
        rows::RowValue::SQLBlockRead(v) => Some(&v.realization),
        rows::RowValue::SQLCapturedReference(v) => Some(&v.realization),
        rows::RowValue::SQLListOperation(v) => Some(&v.realization),
        _ => None,
    }
}

/// Whether MySQL's SQL may write a value once only: it reads a `?`, which is one read, or another
/// relation.
fn reads_once(value: &rows::RowValue) -> bool {
    rows::mysql_reads_slot(value)
        || (rows::value_nodes(value).iter())
            .any(|node| matches!(node, rows::RowValue::SQLBlockRead(_)))
}

/// py: `_project/project_sql_emission_aggregation.py:1089`
/// R13 admits one established field per aggregate argument, or one admitted row expression
/// (see the Python docstring).
pub fn argument_problem(
    function: &str,
    argument: &rows::RowValue,
    family: &str,
    ranked: bool,
) -> Problem {
    if !reads_field(argument) {
        return Some(problem_of("PIE-B1003", "aggregate_argument_not_admitted"));
    }
    // MySQL took a quantile and a computed argument after 0.1.11.
    let direct = matches!(argument, rows::RowValue::SQLStageReference(_));
    if rows::recovers(family) && (QUANTILE_FUNCTIONS.contains(&function) || !direct) {
        return Some(problem_of("PIE-B1003", "aggregate_argument_not_admitted"));
    }
    if family == "mysql" && QUANTILE_FUNCTIONS.contains(&function) && reads_once(argument) {
        return Some(problem_of("PIE-B1003", "aggregate_argument_not_admitted"));
    }
    resolved_argument_problem(function, direct, node_realization(argument), family, ranked)
}

/// py: `_project/project_sql_emission_aggregation.py:1325`
/// The argument law of a conditional count, a test of the group and a conditional sum (see
/// the Python docstring).
pub fn filtered_problem(
    ast: &Ast,
    function: &str,
    argument: &rows::RowValue,
    test: &rows::RowValue,
    family: &str,
) -> Problem {
    // `value is not test`: the argument of a `filtered_count` or a group test IS its test.
    let same = std::ptr::eq(node_address(argument), node_address(test));
    for (value, is_test) in [(argument, same), (test, true)] {
        if !reads_field(value) {
            let detail = if !is_test {
                "aggregate_argument_not_admitted"
            } else if GROUP_TEST_FUNCTIONS.contains(&function) {
                "group_test_field_missing"
            } else {
                "conditional_test_field_missing"
            };
            return Some(problem_of("PIE-B1003", detail));
        }
    }
    if function == "filtered_sum" {
        let rows::RowValue::SQLStageReference(reference) = argument else {
            return Some(problem_of("PIE-B1003", "aggregate_argument_not_admitted"));
        };
        let problem =
            resolved_argument_problem("sum", true, Some(&reference.realization), family, false);
        if problem.is_some() {
            return problem;
        }
    }
    filtered_test_problem(
        function,
        Some(&rows::realization_of(ast, test, family)),
        family,
    )
}

/// The node object a row value is (Python `is`).
fn node_address(value: &rows::RowValue) -> *const () {
    use rows::RowValue as V;
    match value {
        V::SQLNull(v) => Arc::as_ptr(v).cast(),
        V::SQLAnchor(v) => Arc::as_ptr(v).cast(),
        V::SQLUnary(v) => Arc::as_ptr(v).cast(),
        V::SQLParameterRead(v) => Arc::as_ptr(v).cast(),
        V::SQLStageReference(v) => Arc::as_ptr(v).cast(),
        V::SQLOperation(v) => Arc::as_ptr(v).cast(),
        V::SQLBlockRead(v) => Arc::as_ptr(v).cast(),
        V::SQLCapturedReference(v) => Arc::as_ptr(v).cast(),
        V::SQLListOperation(v) => Arc::as_ptr(v).cast(),
    }
}

/// py: `_project/project_sql_emission_aggregation.py:1738`
/// Preserve each established pre-aggregate input occurrence in source order.
pub fn _input_terminals(value: &rows::RowValue) -> Vec<rows::PlanRef> {
    rows::value_nodes(value)
        .iter()
        .filter_map(|node| match node {
            rows::RowValue::SQLStageReference(v) => Some(v.column.terminal.clone()),
            _ => None,
        })
        .collect()
}

/// py: `_project/project_sql_emission_aggregation.py:1907`
/// Realize one aggregation: its ordered determinants and its occurrences, or every problem
/// refusing it: a determinant's first, or each occurrence's (see the Python docstring).
/// `available` holds the stage's pre-aggregate reads.
pub fn build_stage(
    ast: &Ast,
    request: &crate::_project::project_sql_emission_contract::PreparedEmission,
    stage: &Arc<ProjectSQLAggregation>,
    exports: &[Arc<ProjectSQLStagePort>],
    available: &crate::_project::project_sql_emission_ast::Available,
    keys: &[Arc<ProjectSQLGroupKey>],
    values: &[Arc<ProjectSQLAggregate>],
    uses: &mut pietto_plan::_project::project_sql_emission_parameters::Uses,
    reference_type: rows::ReferenceNode,
    ranked: bool,
) -> Result<
    (
        Vec<crate::_project::project_sql_emission_ast::RowColumn>,
        Arc<AggregateStage>,
    ),
    Vec<Arc<crate::_project::project_sql_emission_contract::Blocker>>,
> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_aggregation.value_column",
    );
    let _frame = crate::frames::enter("build_stage");
    use crate::_project::project_sql_emission_ast::{RowColumn, hinted_problem, problem};
    use crate::_project::project_sql_emission_contract::Blocker;
    use crate::_project::project_sql_emission_joins::beside_blocks;
    use crate::_project::project_sql_emission_results::PortObject;
    use crate::_project::project_sql_emission_suggestions::named_way;
    use crate::py::StageColumnOrNestedRead as Read;
    let plan = request
        .plan()
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    let family = request.family.as_str();
    let ranked = ranked && ranked_inputs(ast, &plan, available, keys, values, reference_type);
    let scope: rows::RowScope = available
        .iter()
        .map(|(port, read)| {
            (
                rows::ScopeKey::Ref(rows::PlanRef::Project(port.clone())),
                match read {
                    Read::StageColumn(c) => rows::Scoped::Column(c.clone()),
                    Read::NestedRead(n) => rows::Scoped::Nested(n.clone()),
                },
            )
        })
        .collect();
    let refuse =
        |code: &str, detail: &str, subject: &Ref, location: Option<pietto_ast::ast_nodes::Span>| {
            Err(vec![problem(code, detail, subject, location)])
        };
    let mut columns: Vec<RowColumn> = Vec::new();
    let mut key_columns: Vec<StageKey> = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        let export = &exports[index];
        let Some(read) = available.get(&key.input) else {
            return refuse(
                "PIE-B1001",
                "internal_group_key_outside_pre_aggregate_input",
                &key.r#ref,
                None,
            );
        };
        if !Arc::ptr_eq(&export.source, &key.r#ref) {
            return refuse(
                "PIE-B1001",
                "internal_group_key_result_port_drift",
                &key.r#ref,
                None,
            );
        }
        let read = match read {
            Read::NestedRead(read) => {
                // A nested key (D73.05) groups by its count and every child array: PostgreSQL
                // compares array elements by their decoded values. A total over the key would need
                // carriers that say None.
                if family != "postgres" || stage.totals(index) {
                    return refuse(
                        "PIE-B1003",
                        "group_key_type_not_admitted",
                        &key.r#ref,
                        Some(group_key_span(ast, key)),
                    );
                }
                let port = PortObject::Stage(export.clone());
                let group = crate::_project::project_sql_emission_nested::carry_group(
                    read,
                    &port,
                    index as i64,
                    false,
                    &port,
                    None,
                );
                columns.push(RowColumn::ResultGroup(group.clone()));
                key_columns.push(StageKey::Group(group));
                continue;
            }
            Read::StageColumn(read) => read.clone(),
        };
        let Some(retained) = key_logical(&key.source) else {
            return refuse("PIE-B1004", "group_key_type_missing", &key.r#ref, None);
        };
        let realization = read.realization();
        if (realization.tag.clone(), realization.nullable.clone()) != retained {
            return refuse(
                "PIE-B1002",
                "internal_group_key_logical_type_or_null_drift",
                &key.r#ref,
                None,
            );
        }
        if let Some((code, detail)) = group_key_problem(realization, true) {
            return refuse(&code, &detail, &key.r#ref, Some(group_key_span(ast, key)));
        }
        let label = format!("c{index}");
        let mut column = (*read).clone();
        column.realization = Some(rows::binary_realization(read.realization()));
        column.position = index as i64;
        column.name = label.clone();
        column.terminal = export.r#ref.clone().into();
        column.scope = None;
        if stage.totals(index) {
            // None in the rows that total the key: neither the constant nor the never-None value
            // that its input column holds.
            column.literal = None;
            column.realization = (column.realization)
                .map(|shown| rows::with_nullable(&shown, BoolOrStr::Bool(true)));
        }
        column.aggregate = Some(Arc::new(AggregateOrigin {
            kind: "group_key".to_owned(),
            aggregation: stage.clone().into(),
            result: export.r#ref.clone().into(),
            inputs: vec![read.terminal.clone()],
            key: Some(key.clone().into()),
            aggregate: None,
            function: None,
        }));
        let built = Arc::new(AggregateKeyColumn {
            ordinal: index as i64,
            export: export.clone().into(),
            key: key.clone().into(),
            input_port: key.input.clone().into(),
            read,
            symbol: SQLSymbol::new(index as i64 + 1, export.r#ref.clone(), label.clone()),
            label,
            column: Arc::new(column),
        });
        columns.push(RowColumn::AggregateKey(built.clone()));
        key_columns.push(StageKey::Key(built));
    }
    let build =
        |reference: &Arc<Ref>,
         uses: &mut pietto_plan::_project::project_sql_emission_parameters::Uses| {
            rows::build_row_value(
                ast,
                request,
                &scope,
                reference,
                uses,
                reference_type,
                &rows::PlanCells::new(),
            )
        };
    // One occurrence's column, or the first problem refusing it.
    let mut value_column = |offset: usize,
                            value: &Arc<ProjectSQLAggregate>|
     -> Result<Arc<AggregateValueColumn>, Arc<Blocker>> {
        let _frame = crate::frames::enter("value_column");
        let index = keys.len() + offset;
        let export = &exports[index];
        if !Arc::ptr_eq(&export.source, &value.r#ref) {
            return Err(problem(
                "PIE-B1001",
                "internal_aggregate_result_port_drift",
                &value.r#ref,
                None,
            ));
        }
        let mut function = function_name(ast, &value.source);
        let item = match &value.source {
            Aggregate::ProjectAggregateExpressionAnalysis(source) => source.item,
            Aggregate::ProjectJoinedAggregateOccurrence(source) => source.item,
        };
        let location = Some(ast.get(item).span.clone());
        let refused =
            |(code, detail): (&str, &str)| problem(code, detail, &value.r#ref, location.clone());
        let fail = |code: &str, detail: &str| {
            // A total's own way, where it goes through a `let` block.
            let way = named_way(code, detail, family)
                .filter(|way| way.contains("`let` block"))
                .zip(value.arguments.first())
                .map(|(way, argument)| {
                    let at = usize::try_from(argument.position).expect("a position");
                    way + beside_blocks(&plan, plan.expressions[at].site().owner(), None)
                });
            let place = location.clone();
            Err(hinted_problem(code, detail, &value.r#ref, place, way))
        };
        // A function without a rule is refused at its call.
        let unsupported = |function: Option<&str>| {
            let (code, detail) = unsupported_function(function);
            let call = plan_aggregation::aggregate_call(ast, &value.source);
            let location = Some(ast.get(call).span.clone());
            Err(problem(&code, &detail, &value.r#ref, location))
        };
        let arguments = plan_aggregation::arguments(ast, &value.source)
            .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
        if function.as_deref() == Some("count_distinct") && arguments.len() > 1 {
            function = Some("count_distinct_tuple".to_owned());
        }
        let Some(function) = function
            .clone()
            .filter(|f| SPELLING.iter().any(|(name, _)| name == f))
        else {
            return unsupported(function.as_deref());
        };
        let function = function.as_str();
        let ordered = &ast
            .get(plan_aggregation::aggregate_call(ast, &value.source))
            .aggregate_order_by;
        if arguments.len() != value.arguments.len()
            || ordered.len() != value.order_by.len()
            || ORDERED_FUNCTIONS.contains(&function) != !ordered.is_empty()
            || !signature_arity(function, arguments.len() as i64)
        {
            return fail("PIE-B1003", "aggregate_signature_not_admitted");
        }
        let mut argument = None;
        let mut delimiter = None;
        let mut extra_arguments = Vec::new();
        let mut flags = Vec::new();
        if FLAG_FUNCTIONS.contains(&function) {
            let call = plan_aggregation::aggregate_call(ast, &value.source);
            let items: Vec<_> = keys.iter().map(|key| group_key_item(&key.source)).collect();
            // MySQL has no GROUPING without ROLLUP: a flag of a plain GROUP BY is a constant by now.
            let places = flag_places(ast, &items, call).filter(|_| !stage.sets.is_empty());
            let Some(places) = places else {
                return fail("PIE-B1001", "internal_flag_of_no_key");
            };
            flags = places;
        } else if function == "count_distinct_tuple" {
            if !rows::extended_expressions(family) {
                return fail("PIE-B1003", "count_distinct_tuple_not_admitted");
            }
            let mut realized = Vec::new();
            for argument_ref in &value.arguments {
                let current = build(argument_ref, uses).map_err(refused)?;
                if let Some((code, detail)) = argument_problem(function, &current, family, false) {
                    return fail(&code, &detail);
                }
                realized.push(current);
            }
            let mut realized = realized.into_iter();
            argument = realized.next();
            extra_arguments = realized.collect();
        } else if function == "string_agg" {
            if family != "postgres" {
                return unsupported(Some(function));
            }
            let mut realized = Vec::new();
            for argument_ref in &value.arguments {
                let current = build(argument_ref, uses).map_err(refused)?;
                if let Some(realization) = node_realization(&current)
                    && let Some((code, detail)) = string_agg_argument_problem(realization)
                {
                    return fail(&code, &detail);
                }
                realized.push(current);
            }
            let [first, second] = <[rows::RowValue; 2]>::try_from(realized)
                .unwrap_or_else(|_| panic!("ValueError: string_agg takes two arguments"));
            argument = Some(first);
            delimiter = Some(second);
        } else if let Some(first) = value.arguments.first() {
            let current = build(first, uses).map_err(refused)?;
            let problem = if FILTERED_FUNCTIONS.contains(&function) {
                let mut test = current.clone();
                if function == "filtered_sum" {
                    test = build(&value.arguments[1], uses).map_err(refused)?;
                    delimiter = Some(test.clone());
                }
                if !rows::extended_expressions(family) {
                    return fail("PIE-B1003", &_target_detail(function));
                }
                filtered_problem(ast, function, &current, &test, family)
            } else {
                argument_problem(function, &current, family, ranked)
            };
            if let Some((code, detail)) = problem {
                return fail(&code, &detail);
            }
            if function == "quantile" {
                // Its fraction, a literal from 0.0 to 1.0 or a header parameter, reads no row.
                let fraction = build(&value.arguments[1], uses).map_err(refused)?;
                if !admitted_fraction(family, node_realization(&current), &fraction) {
                    return fail("PIE-B1003", "aggregate_argument_not_admitted");
                }
                if !_input_terminals(&fraction).is_empty()
                    || rows::realization_of(ast, &fraction, family).tag
                        != fraction_type(node_realization(&current))
                {
                    return fail("PIE-B1003", "aggregate_signature_not_admitted");
                }
                delimiter = Some(fraction);
            }
            argument = Some(current);
        } else if function != "count" {
            return fail("PIE-B1003", "aggregate_argument_missing");
        }
        let mut order_by = Vec::new();
        for (item, order_ref) in ordered.iter().zip(&value.order_by) {
            let current = build(order_ref, uses).map_err(refused)?;
            let realization = rows::realization_of(ast, &current, family);
            if let Some((code, detail)) = order_key_problem(function, family, &realization) {
                return fail(&code, &detail);
            }
            let direction = ast
                .get(*item)
                .direction
                .clone()
                .unwrap_or_else(|| "asc".to_owned());
            order_by.push(Arc::new(AggregateOrderItem {
                value: current,
                direction,
                nulls: ast.get(*item).null_order(),
            }));
        }
        let Some(retained) = result_value(&value.source) else {
            return fail("PIE-B1004", "aggregate_result_type_missing");
        };
        let argument_realization = argument.as_ref().and_then(node_realization);
        let fraction = (delimiter.as_ref().filter(|_| function == "quantile"))
            .map(|fraction| rows::realization_of(ast, fraction, family));
        let fraction = fraction.as_deref();
        let (realization, refusal) =
            result_realization(family, function, argument_realization, fraction, &retained);
        let Some(realization) = realization else {
            let (code, detail) = refusal.expect("AssertionError: a refusal has its problem");
            if QUANTILE_FUNCTIONS.contains(&function) && !detail.starts_with("internal_") {
                // Too many digits for the target, at the fraction that adds them.
                let at = arguments.get(1);
                let place = at.map_or(location.clone(), |at| ast.node(at.raw()).span().cloned());
                let refused = argument_realization
                    .and_then(|value| rows::_decimal_parameters(family, value))
                    .zip(fraction_places(family, fraction));
                let way = refused.map(|((precision, scale), places)| {
                    let value = DecimalType { precision, scale };
                    let holds =
                        |value, places| rows::quantile_digits(family, value, places).is_ok();
                    let mut way = fewer_digits(value, places, at.is_some(), holds) + ".";
                    way[..1].make_ascii_uppercase();
                    way
                });
                return Err(hinted_problem(&code, &detail, &value.r#ref, place, way));
            }
            return fail(&code, &detail);
        };
        let mut repeats = Vec::new();
        for _ in 0..operand_repeats(family, function, argument.as_ref(), delimiter.as_ref()) {
            let mut again = Vec::new();
            for reference in &value.arguments {
                again.push(build(reference, uses).map_err(refused)?);
            }
            let mut again = again.into_iter();
            repeats.extend(again.next().map(|argument| (argument, again.next())));
        }
        let label = format!("c{index}");
        // A row count has no scalar argument and still consumes the complete input BAG, so its
        // dependency is that whole input.
        let inputs: Vec<rows::PlanRef> = if argument.is_some() {
            argument
                .iter()
                .chain(&delimiter)
                .chain(&extra_arguments)
                .flat_map(_input_terminals)
                .chain(
                    order_by
                        .iter()
                        .flat_map(|order| _input_terminals(&order.value)),
                )
                .collect()
        } else {
            available
                .values()
                .map(|item| match item {
                    Read::NestedRead(n) => n.group.column().terminal.clone(),
                    Read::StageColumn(c) => c.terminal.clone(),
                })
                .collect()
        };
        let mut column = rows::StageColumn::new(
            index as i64,
            &label,
            export.r#ref.clone().into(),
            realization,
        );
        column.aggregate = Some(Arc::new(AggregateOrigin {
            kind: "aggregate_result".to_owned(),
            aggregation: stage.clone().into(),
            result: export.r#ref.clone().into(),
            inputs,
            key: None,
            aggregate: Some(value.clone().into()),
            function: Some(function.to_owned()),
        }));
        column.mean = carried_mean(ast, &value.source, function, argument_realization);
        let has_row = stage.empty_input == ProjectSQLAggregateEmptyInput::NoGroups;
        let or_zero = or_zero(function, argument_realization, has_row);
        Ok(Arc::new(AggregateValueColumn {
            ordinal: index as i64,
            export: export.clone().into(),
            aggregate: value.clone().into(),
            function: function.to_owned(),
            spelling: spelling(family, function, argument_realization),
            distinct: DISTINCT_FUNCTIONS.contains(&function),
            argument_cast: argument_cast(family, function, argument_realization),
            result_cast: result_cast(family, function, argument_realization, fraction),
            argument,
            symbol: SQLSymbol::new(index as i64 + 1, export.r#ref.clone(), label.clone()),
            label,
            column: Arc::new(column),
            delimiter,
            order_by,
            extra_arguments,
            repeats,
            flags,
            again: Vec::new(),
            or_zero,
        }))
    };
    let mut problems = Vec::new();
    let mut value_columns = Vec::new();
    for (offset, value) in values.iter().enumerate() {
        match value_column(offset, value) {
            Ok(column) => value_columns.push(column),
            Err(blocker) => problems.push(blocker),
        }
    }
    let mut realized = AggregateStage {
        aggregation: stage.clone().into(),
        keys: key_columns,
        values: value_columns,
        mode: stage.mode.value().to_owned(),
        empty_input: stage.empty_input.value().to_owned(),
        sets: stage.sets.clone(),
    };
    if problems.is_empty() && family == "mysql" && !stage.sets.is_empty() {
        let mut again: Vec<Vec<_>> = vec![Vec::new(); values.len()];
        for _ in 1..realized.selects().len() {
            for (offset, value) in values.iter().enumerate() {
                if realized.values[offset].holds_placeholder() {
                    match value_column(offset, value) {
                        Ok(column) => again[offset].push(column),
                        Err(blocker) => problems.push(blocker),
                    }
                }
            }
        }
        for (column, again) in realized.values.iter_mut().zip(again) {
            if !again.is_empty() {
                let own = AggregateValueColumn::clone(column);
                *column = Arc::new(AggregateValueColumn { again, ..own });
            }
        }
    }
    if !problems.is_empty() {
        // Each occurrence is refused at its own place, in select order.
        return Err(problems);
    }
    columns
        .extend((realized.values.iter()).map(|column| RowColumn::AggregateValue(column.clone())));
    if columns.len() != exports.len() {
        return refuse(
            "PIE-B1001",
            "internal_aggregate_result_denominator",
            &stage.r#ref,
            None,
        );
    }
    Ok((columns, Arc::new(realized)))
}

/// py: `_project/project_sql_emission_aggregation.py:517`
/// The realization of the stage column that one aggregate input reads directly, without
/// realizing it, or None.
pub fn _ranked_read(
    plan: &ProjectSQLPlan,
    available: &crate::_project::project_sql_emission_ast::Available,
    r#ref: &Arc<Ref>,
    reference_type: rows::ReferenceNode,
) -> Option<Arc<Realization>> {
    let expression = _plan_node(plan, r#ref)?;
    if !reference_type.is_type_of(expression) {
        return None;
    }
    let port = reference_port(expression)?;
    match available.get(port)? {
        crate::py::StageColumnOrNestedRead::StageColumn(c) => Some(c.realization().clone()),
        crate::py::StageColumnOrNestedRead::NestedRead(_) => None,
    }
}

/// `expression.port` of a reference node.
fn reference_port(expression: &plan_expressions::ProjectSQLExpression) -> Option<&Arc<Ref>> {
    use plan_expressions::ProjectSQLExpression as E;
    match expression {
        E::ProjectSQLReference(r) => Some(&r.port),
        E::ProjectSQLJoinedReference(r) => Some(&r.port),
        E::ProjectSQLMatchReference(r) => Some(&r.port),
        E::ProjectSQLResultReference(r) => Some(&r.port),
        E::ProjectSQLWindowReference(r) => Some(&r.port),
        _ => None,
    }
}

/// `ranked_inputs`'s type, for its `forge-hooks` replacement.
#[cfg(feature = "forge-hooks")]
pub type RankedInputs = fn(
    &Ast,
    &ProjectSQLPlan,
    &crate::_project::project_sql_emission_ast::Available,
    &[Arc<ProjectSQLGroupKey>],
    &[Arc<ProjectSQLAggregate>],
    rows::ReferenceNode,
) -> bool;

/// `_ranked_filter`'s type, for its `forge-hooks` replacement.
#[cfg(feature = "forge-hooks")]
pub type RankedFilterLaw = fn(
    &Ast,
    &ProjectSQLPlan,
    &dyn Fn(&Arc<Ref>) -> Option<Arc<Ref>>,
) -> Option<(Vec<Option<Arc<Ref>>>, Vec<Option<Arc<Ref>>>)>;

/// py: `_project/project_sql_emission_aggregation.py:527`
/// Whether every input of one MySQL aggregation is of a class S13 qualified (see the Python
/// docstring).
pub fn ranked_inputs(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    available: &crate::_project::project_sql_emission_ast::Available,
    keys: &[Arc<ProjectSQLGroupKey>],
    values: &[Arc<ProjectSQLAggregate>],
    reference_type: rows::ReferenceNode,
) -> bool {
    use crate::py::StageColumnOrNestedRead as Read;
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) =
        crate::_project::forge_hooks::hook::<RankedInputs>("grouping.ranked_inputs")
    {
        return replaced(ast, plan, available, keys, values, reference_type);
    }
    if keys.len() > 1 || values.is_empty() {
        return false;
    }
    for key in keys {
        match available.get(&key.input) {
            Some(Read::StageColumn(read)) if ranked_key(Some(read.realization()), true) => {}
            _ => return false,
        }
    }
    let origin = _ranked_origin(plan);
    let Some((_, compared)) = _ranked_filter(ast, plan, &origin) else {
        return false;
    };
    let columns: HashMap<Option<Arc<Ref>>, &Read> = available
        .iter()
        .map(|(port, column)| (origin(port), column))
        .collect();
    if !compared.iter().all(|field| {
        matches!(columns.get(field), Some(Read::StageColumn(c)) if ranked_key(Some(c.realization()), true))
    }) {
        return false;
    }
    values.iter().all(|value| {
        function_name(ast, &value.source)
            .is_some_and(|f| ORDERED_VALUE_FUNCTIONS.contains(&f.as_str()))
            && value.arguments.len() == 1
            && !value.order_by.is_empty()
            && ranked_value(
                _ranked_read(plan, available, &value.arguments[0], reference_type).as_deref(),
            )
            && value.order_by.iter().all(|r| {
                ranked_key(
                    _ranked_read(plan, available, r, reference_type).as_deref(),
                    false,
                )
            })
    })
}

/// py: `_project/project_sql_emission_aggregation.py:564`
pub fn _non_null_int(value_type: &pietto_semantic::semantic::model::ValueType) -> bool {
    use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&pietto_semantic::semantic::model::ValueType) -> bool,
    >("grouping._non_null_int")
    {
        return replaced(value_type);
    }
    value_type.kind == ValueTypeKind::Known
        && value_type.resolved_type.kind == TypeKind::Builtin
        && value_type.resolved_type.name == "Int"
        && value_type.nullability == EffectiveNullability::NonNull
}

/// py: `_project/project_sql_emission_aggregation.py:573`
pub fn _plan_node<'a>(
    plan: &'a ProjectSQLPlan,
    r#ref: &Arc<Ref>,
) -> Option<&'a plan_expressions::ProjectSQLExpression> {
    let node = plan
        .expressions
        .get(usize::try_from(r#ref.position).ok()?)?;
    Arc::ptr_eq(node.r#ref(), r#ref).then_some(node)
}

/// py: `_project/project_sql_emission_aggregation.py:581`
/// The input port that a stage port reads, through stage ports (None past a cycle).
pub fn _ranked_origin(plan: &ProjectSQLPlan) -> impl Fn(&Arc<Ref>) -> Option<Arc<Ref>> {
    let through: HashMap<Arc<Ref>, Arc<Ref>> = plan
        .stage_ports
        .iter()
        .map(|port| (port.r#ref.clone(), port.source.clone()))
        .collect();
    move |r#ref: &Arc<Ref>| {
        let mut current = r#ref.clone();
        for _ in 0..=through.len() {
            match through.get(&current) {
                None => return Some(current),
                Some(next) => current = next.clone(),
            }
        }
        None
    }
}

/// py: `_project/project_sql_emission_aggregation.py:595`
/// The tests one `and` tree joins, in order, or None past another node (a missing node is
/// Python's `(None,)`).
pub fn _ranked_tests<'a>(
    ast: &Ast,
    plan: &'a ProjectSQLPlan,
    r#ref: &Arc<Ref>,
) -> Option<Vec<Option<&'a plan_expressions::ProjectSQLExpression>>> {
    let node = _plan_node(plan, r#ref);
    let Some(plan_expressions::ProjectSQLExpression::ProjectSQLBinary(binary)) = node else {
        return Some(vec![node]);
    };
    if ast.get(binary.expression).operator != "and" {
        return None;
    }
    let mut left = _ranked_tests(ast, plan, &binary.left)?;
    left.extend(_ranked_tests(ast, plan, &binary.right)?);
    Some(left)
}

/// py: `_project/project_sql_emission_aggregation.py:606`
/// The WHERE of the qualification's class, by the input port each test reads: (its `f is not
/// None` fields, its `f == p` fields), or None for any other test.
pub fn _ranked_filter(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    origin: &impl Fn(&Arc<Ref>) -> Option<Arc<Ref>>,
) -> Option<(Vec<Option<Arc<Ref>>>, Vec<Option<Arc<Ref>>>)> {
    use pietto_semantic::semantic::model::EffectiveNullability;
    use plan_expressions::ProjectSQLExpression as E;
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) =
        crate::_project::forge_hooks::hook::<RankedFilterLaw>("grouping._ranked_filter")
    {
        return replaced(ast, plan, origin);
    }
    let tests = match plan.filters.first() {
        Some(filter) => _ranked_tests(ast, plan, &filter.predicate)?,
        None => Vec::new(),
    };
    let (mut tested, mut compared) = (Vec::new(), Vec::new());
    for node in tests {
        match node {
            Some(E::ProjectSQLIsNull(test)) => {
                let Some(E::ProjectSQLReference(field)) = _plan_node(plan, &test.value) else {
                    return None;
                };
                if !ast.get(test.expression).negated
                    || field.value_type.nullability != EffectiveNullability::Nullable
                {
                    return None;
                }
                tested.push(origin(&field.port));
            }
            Some(E::ProjectSQLComparison(test)) => {
                let (
                    Some(E::ProjectSQLReference(field)),
                    Some(E::ProjectSQLParameterRead(parameter)),
                ) = (_plan_node(plan, &test.left), _plan_node(plan, &test.right))
                else {
                    return None;
                };
                if ast.get(test.expression).operator != "=="
                    || !_non_null_int(&parameter.value_type)
                {
                    return None;
                }
                compared.push(origin(&field.port));
            }
            _ => return None,
        }
    }
    Some((tested, compared))
}

/// py: `_project/project_sql_emission_aggregation.py:641`
/// Phase77 S13's whitelist of a whole MySQL statement, derived from the plan alone (see the
/// Python docstring). False while emission derives as main (rows.AS_MAIN).
pub fn ranked_statement(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    use pietto_plan::_project::project_sql_plan::ProjectSQLBoundaryReason;
    use pietto_plan::py::ProjectSQLBoundaryOrProjectSQLJoinTail as Boundary;
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn(&Ast, &ProjectSQLPlan) -> bool>(
        "grouping.ranked_statement",
    ) {
        return replaced(ast, plan);
    }
    if rows::AS_MAIN.get()
        || plan.aggregations.len() != 1
        || plan.input_uses.len() != 1
        || !matches!(plan.blocks.len(), 2 | 3)
        || plan.filters.len() + 2 != plan.blocks.len()
        || plan.aggregations[0].keys.len() > 1
        || !plan.joins.is_empty()
        || !plan.captures.is_empty()
        || !plan.expression_block_uses.is_empty()
        || !plan.collects.is_empty()
        || !plan.unnests.is_empty()
        || !plan.set_bodies.is_empty()
        || !plan.values_bodies.is_empty()
        || !plan.windows.is_empty()
        || !plan.let_values.is_empty()
        || !plan.projections.is_empty()
        || !plan.distincts.is_empty()
        || !plan.result_limits.is_empty()
        || !plan.literal_slots.is_empty()
        || !plan.bind_uses.is_empty()
    {
        return false;
    }
    let kinds: Vec<&str> = plan.blocks.iter().map(|block| block.kind.value()).collect();
    let origin = _ranked_origin(plan);
    let where_ = _ranked_filter(ast, plan, &origin);
    let source_input = matches!(&plan.blocks[0].boundary,
        Boundary::ProjectSQLBoundary(b) if b.reason == ProjectSQLBoundaryReason::SourceInput);
    // A relation alias (`let x = rows`, `from x`) stays on the normalized FROM only: compiled
    // records and observations read as the source's.
    let aliased = plan.bindings.definitions.iter().any(|item| {
        matches!(entry_owner(&item.entry).definition,
            OwnerDefinition::Definition(pietto_ast::ast_nodes::Definition::QueryDef(query))
                if ast.get(ast.get(query).from_clause).binding_name.is_some())
    });
    let Some((tested, compared)) = where_ else {
        return false;
    };
    if !(kinds == ["aggregate", "projection"] || kinds == ["where", "aggregate", "projection"])
        || !source_input
        || aliased
    {
        return false;
    }
    // Each call's authored key list: (input port, else its own ref, direction, place of None).
    let mut lists: Vec<Vec<(Option<Arc<Ref>>, String, NullOrder)>> = Vec::new();
    for aggregate in &plan.aggregates {
        let call = plan_aggregation::aggregate_call(ast, &aggregate.source);
        let authored = &ast.get(call).aggregate_order_by;
        assert!(
            authored.len() == aggregate.order_by.len(),
            "ValueError: zip() arguments differ in length"
        );
        let list: Vec<(Option<Arc<Ref>>, String, NullOrder)> = aggregate
            .order_by
            .iter()
            .zip(authored)
            .map(|(r, item)| {
                let field = match _plan_node(plan, r) {
                    Some(plan_expressions::ProjectSQLExpression::ProjectSQLReference(node)) => {
                        origin(&node.port)
                    }
                    _ => Some(r.clone()),
                };
                let direction = ast
                    .get(*item)
                    .direction
                    .clone()
                    .unwrap_or_else(|| "asc".to_owned());
                (field, direction, ast.get(*item).null_order())
            })
            .collect();
        if !lists.contains(&list) {
            lists.push(list);
        }
    }
    let keys: HashSet<&Option<Arc<Ref>>> =
        lists.iter().flatten().map(|(field, ..)| field).collect();
    let distinct_tested: HashSet<&Option<Arc<Ref>>> = tested.iter().collect();
    if lists.len() != 1
        || distinct_tested.len() != tested.len()
        || !tested.iter().all(|field| keys.contains(field))
        || compared.len() > 1
        || compared.len() != plan.parameters.len()
    {
        return false;
    }
    let stage = &plan.aggregations[0];
    let mut sources: HashMap<Arc<Ref>, Arc<Ref>> = plan
        .result_ports
        .iter()
        .map(|port| (port.r#ref.clone(), port.source.clone()))
        .collect();
    sources.extend(
        plan.aggregate_projections
            .iter()
            .map(|item| (item.r#ref.clone(), item.input.clone())),
    );
    sources.extend(
        plan.stage_ports
            .iter()
            .filter(|port| port.kind.value() == "input")
            .map(|port| (port.r#ref.clone(), port.source.clone())),
    );
    // Through result, projection and input stage ports, to a result.
    let source = |r#ref: &Arc<Ref>| -> Option<Arc<Ref>> {
        let mut current = r#ref.clone();
        for _ in 0..=sources.len() {
            match sources.get(&current) {
                None => return Some(current),
                Some(next) => current = next.clone(),
            }
        }
        None
    };
    // The projection reads every key, then every result, each once, in order.
    let projected: Vec<Option<Arc<Ref>>> = plan
        .aggregate_projections
        .iter()
        .map(|item| source(&item.input))
        .collect();
    if projected.len() != stage.results.len()
        || projected
            .iter()
            .zip(&stage.results)
            .any(|(read, result)| !read.as_ref().is_some_and(|read| Arc::ptr_eq(read, result)))
    {
        return false;
    }
    if stage.keys.is_empty() {
        return plan.orders.is_empty() && plan.order_items.is_empty() && plan.order_uses.is_empty();
    }
    if plan.group_keys.len() != 1
        || plan.orders.len() != 1
        || plan.order_items.len() != 1
        || plan.order_uses.len() != 1
    {
        return false;
    }
    let (key, item, r#use) = (
        &plan.group_keys[0],
        &plan.order_items[0],
        &plan.order_uses[0],
    );
    let key_origin = origin(&key.input);
    item.source.direction.value() == "asc"
        && r#use.ports.len() == 1
        && source(&r#use.ports[0]).is_some_and(|read| Arc::ptr_eq(&read, &key.result))
        && compared.iter().all(|field| match (field, &key_origin) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        })
}
