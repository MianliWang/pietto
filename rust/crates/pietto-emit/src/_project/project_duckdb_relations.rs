//! Project blocks whose values must be evaluated once before a later stage reads them.
//! Only checked references identify fields. User labels appear at the final boundary.
use super::*;
use crate::_project::project_asof_joins::{conjuncts, latest_row};
use crate::_project::project_duckdb_sql::{self as sql, Guard};
use crate::_project::project_duckdb_times::{DAY, DAYS, TimeForm, time_form};
use crate::_project::project_grouping_sets as grouping;
use crate::_project::project_scalar_meaning::{
    MAX_TIMESTAMP_TICKS, MIN_TIMESTAMP_TICKS, civil_ticks,
};
use crate::_project::project_sql_emission_durations::{is_utc, named_zone, written_time};
use crate::_project::project_sql_emission_first::CALLS;
use crate::_project::project_sql_emission_grouping_sets::sets_spelling;
use crate::_project::project_sql_emission_joins::{EXPECTED_ROWS, MEMBERSHIP};
use crate::_project::project_sql_emission_rows::{
    StaticValue, calendar_types, callee_name, child_fields, leaf_mark, nonzero, recipe_parts,
    round_arguments,
};
use crate::_project::project_sql_emission_windows as frames;
use pietto_ast::ast_nodes::{AuthoredJoinKind, Expr, LiteralExpr};
use pietto_ast::syntax_admission::MAX_SOURCE_STEPS;
use pietto_plan::_project::project_sql_plan::{ProjectSQLDefinition, ProjectSQLSelectBlock};
use pietto_plan::_project::project_sql_plan_aggregation::{
    aggregate_key, sum_or_zero, window_sum_or_zero,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLCapturedField, ProjectSQLFilter, ProjectSQLLetValue, ProjectSQLListOperation,
    ProjectSQLMembership,
};
use pietto_plan::_project::project_sql_plan_nested::{ProjectSQLCollect, ProjectSQLUnnest};
use pietto_plan::_project::project_sql_plan_reads::{
    Branches, Edges, ListReads, branch_values, branch_values_in_extremes, edges, read_values,
    read_values_of_lists,
};
use pietto_plan::_project::project_sql_plan_results::{
    ProjectSQLResultLimit, projected_key_values,
};
use pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow;
use pietto_project_core::_project::model::ProjectResolvedTypeKind;
use pietto_project_core::_project::project_row_equivalence::untyped_none;
use pietto_project_core::_project::query_parameters::declared_decimal;
use pietto_project_core::_project::window_semantics::WindowDependencyRole as Role;
use pietto_semantic::semantic::aggregates::fraction_places;
use pietto_semantic::semantic::catalog::DURATION_UNITS;
use pietto_semantic::semantic::constants::{civil_literals, minimum_magnitude};
use pietto_semantic::semantic::decimal_quotients::{self, Core, Fraction, Part, default_places};
use pietto_semantic::semantic::decimal_rounding::Rounding;
use pietto_semantic::semantic::decimal_types::{self, DecimalType};
use pietto_semantic::semantic::times::{MAX_DURATION, arithmetic};
use pietto_sql::sql::decimal_recipes::{self, Engine, Leaf, Recipe};
use pietto_sql::sql::early_tests::COUNTS;
use pietto_sql::sql::render::ONE_ZERO;
use pietto_sql::sql::sqlite_calendar::calendar_range;
use pietto_sql::sql::time_zones::far_inside;
use std::cell::OnceCell;
use std::ops::Range;

/// The most columns that a condition reads once it is written over the stages that DuckDB
/// inlines. 256 reads cost a million rows about 0.1 s, and storing two columns 0.01 s.
const INLINED_READS: usize = 100;

/// The tests of two values, as `same_value` and [`OPERATORS`] write them.
const COMPARISONS: [&str; 7] = ["=", "<>", "<", "<=", ">", ">=", "IS NOT DISTINCT FROM"];

type IdRef = Arc<Ref>;

/// The largest `Duration` in microseconds, whose negative is the smallest.
const LONGEST: i64 = MAX_DURATION as i64;

#[derive(PartialEq, Eq, Clone)]
struct Shape {
    tag: String,
    nullable: bool,
    decimal: Option<(i64, i64)>,
    // The digits that an Int literal writes, which it has beside a Decimal.
    written: Option<(i64, i64)>,
    bounds: Option<(i64, i64)>,
    // The values of a Decimal in units of its last place, where they are closer than its digits.
    units: Option<(i128, i128)>,
    // A direct aggregate argument has an origin even when the aggregate
    // changes its type or range. Only value-preserving reads reuse the domain.
    source: Option<i64>,
    source_domain: bool,
    // The averaged values of an `avg` inside an expression: its column carries their sum and
    // their count as `s` and `n`, so that a `round` around it rounds once.
    mean: Option<(i64, i64)>,
    // The rows of a collected list.
    list: Option<Arc<List>>,
}
/// A collected list: its read, and each field of its rows.
#[derive(PartialEq, Eq)]
struct List {
    collect: IdRef,
    // One for each field of the let: None for one that the statement does not read.
    fields: Vec<Option<ListField>>,
}
#[derive(PartialEq, Eq)]
struct ListField {
    label: String,
    // Its key in the list's structs.
    key: String,
    shape: Shape,
}
impl Shape {
    fn new(tag: &str, nullable: bool) -> Self {
        Self {
            tag: tag.into(),
            nullable,
            decimal: None,
            written: None,
            bounds: None,
            units: None,
            source: None,
            source_domain: false,
            mean: None,
            list: None,
        }
    }
    fn compatible(&self, other: &Self) -> bool {
        self.tag == other.tag && self.decimal == other.decimal
    }
    /// The digits of this value beside a Decimal; None for a value that is no exact number.
    fn digits(&self) -> Option<(i64, i64)> {
        match self.tag.as_str() {
            "Decimal" => self.decimal,
            "Int" => Some(self.written.unwrap_or(sql::INT_DIGITS)),
            _ => None,
        }
    }
    /// The least and the greatest value of an exact number in units of 10^-`scale`.
    fn units(&self, scale: i64) -> Option<(i128, i128)> {
        let ((low, high), own) = match self.decimal {
            Some((precision, own)) => {
                let most = decimal_most(precision);
                (self.units.unwrap_or((-most, most)), own)
            }
            None if self.tag == "Int" => {
                let (low, high) = self.bounds.unwrap_or(sql::SIGNED64);
                ((low.into(), high.into()), 0)
            }
            None => return None,
        };
        let factor = 10_i128.checked_pow(u32::try_from(scale - own).ok()?)?;
        Some((low.checked_mul(factor)?, high.checked_mul(factor)?))
    }
    /// The least and the greatest value of an Int, or of a Duration in microseconds.
    fn range(&self) -> (i128, i128) {
        let (low, high) = self.bounds.unwrap_or(match self.tag.as_str() {
            "Duration" => (-LONGEST, LONGEST),
            _ => sql::SIGNED64,
        });
        (low.into(), high.into())
    }
    /// The bytes that DuckDB and Arrow take for a value, a `Text` without its characters.
    fn width(&self) -> i64 {
        match self.tag.as_str() {
            "Bool" => 1,
            "Date" => 4,
            "Int" | "Float" | "Timestamp" | "Instant" | "Duration" => 8,
            // A BLOB of 16 bytes, which DuckDB keeps outside its 16 bytes of a string.
            "UUID" => 32,
            _ => 16,
        }
    }
    fn kind(&self) -> FieldKind {
        match self.decimal {
            Some((p, s)) => FieldKind::Decimal(p, s),
            None => FieldKind::Name(self.tag.clone()),
        }
    }
    fn logical_type(&self) -> Value {
        let parameters = self.decimal.map_or(Value::Null, |(p, s)| {
            object([("precision", int(p)), ("scale", int(s))])
        });
        object([
            ("kind", string("builtin")),
            ("name", string(&self.tag)),
            ("parameters", parameters),
        ])
    }
    fn representation(&self) -> Raises<Value> {
        let (storage, domain) = match self.tag.as_str() {
            "Int" => {
                let (lo, hi) = self.bounds.unwrap_or(sql::SIGNED64);
                (
                    "arrow_int64",
                    object([
                        ("kind", string("int_range")),
                        ("min", string(lo.to_string())),
                        ("max", string(hi.to_string())),
                    ]),
                )
            }
            "Float" => (
                "arrow_float64",
                object([
                    ("kind", string("finite_float")),
                    ("format", string("binary64")),
                ]),
            ),
            "Text" => (
                "arrow_string",
                object([
                    ("kind", string("text")),
                    ("max_characters", int(i64::from(i32::MAX))),
                    ("encoding", string("UTF8")),
                    ("collation", string("C")),
                    ("padding", string("NO PAD")),
                ]),
            ),
            "Bool" => ("arrow_bool", object([("kind", string("bool01"))])),
            "Date" => ("arrow_date32", object([("kind", string("date"))])),
            "Timestamp" => (
                "arrow_timestamp_us",
                object([("kind", string("timestamp"))]),
            ),
            "Instant" => (
                "arrow_timestamp_us_utc",
                object([("kind", string("instant"))]),
            ),
            "Duration" => (
                "arrow_int64",
                object([
                    ("kind", string("duration")),
                    ("unit", string("microsecond")),
                ]),
            ),
            "Decimal" => ("arrow_decimal128", object([("kind", string("decimal"))])),
            // A parameter or a field of a list: an input's column keeps the domain of its source.
            "UUID" => (
                "arrow_uuid_fixed_size_binary_16",
                object([
                    ("kind", string("uuid")),
                    ("encoding", string("standard_bytes")),
                ]),
            ),
            // A column of a UNION ALL.
            "Bytes" => ("arrow_binary", object([("kind", string("bytes"))])),
            "Json" => ("arrow_json_utf8", object([("kind", string("json"))])),
            _ => return Err(Raised::value_error("unsupported stage type")),
        };
        let mut storage = object([("kind", string(storage))]);
        let mut domain = domain;
        if let Some((p, s)) = self.decimal {
            for item in [&mut domain, &mut storage] {
                let Value::Object(props) = item else {
                    unreachable!()
                };
                props.push((Key::Str("precision".into()), int(p)));
                props.push((Key::Str("scale".into()), int(s)));
            }
        }
        Ok(object([
            ("storage", storage),
            ("domain", domain),
            ("nullable", Value::Bool(self.nullable)),
        ]))
    }
}

impl List {
    /// As on PostgreSQL, whose list is several columns.
    fn logical_type(&self) -> Value {
        let element = self.fields.iter().flatten().enumerate().map(|(i, field)| {
            object([
                ("ordinal", int(i as i64)),
                ("label", string(&field.label)),
                ("logical_type", field.shape.logical_type()),
                ("nullable", Value::Bool(field.shape.nullable)),
            ])
        });
        object([
            ("kind", string("collection")),
            ("name", Value::Null),
            ("parameters", Value::Null),
            ("element", Value::Array(element.collect())),
        ])
    }
    fn representation(&self) -> Raises<Value> {
        let fields = (self.fields.iter().flatten())
            .map(|field| field.shape.representation())
            .collect::<Raises<_>>()?;
        Ok(object([
            ("carrier", string("arrow_list_of_structs_v1")),
            ("fields", Value::Array(fields)),
        ]))
    }
}

#[derive(PartialEq, Eq, Clone)]
struct Slot {
    name: String,
    shape: Shape,
}
#[derive(PartialEq, Eq)]
struct OutputColumn {
    shape: Shape,
    projection: IdRef,
    input: Option<IdRef>,
    producer: Option<(&'static str, IdRef, String)>,
}

#[derive(PartialEq, Eq, Clone)]
struct Fragment {
    text: Arc<str>,
    kind: &'static str,
    role: &'static str,
    owner: IdRef,
    // A DECIMAL cast whose operand may exceed the available digits.
    narrowing: bool,
    // Each possible product fits the result's precision and scale.
    exact_product: bool,
    // DuckDB fails on this operation for some values, which its text does not tell.
    fallible: bool,
}

/// The ordered, typed lowering of the verified blocks. Only the builder below
/// can construct fragments. Verification rebuilds them from the plan.
#[derive(PartialEq, Eq)]
pub struct DuckDBStages {
    code: Vec<Fragment>,
    columns: Vec<OutputColumn>,
    width: i64,
    fields: i64,
    // The header parameter that each placeholder reads, and those that give a count.
    parameters: Vec<i64>,
    counts: Vec<(IdRef, CountBounds)>,
}

impl std::fmt::Debug for DuckDBStages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DuckDBStages")
            .field("nodes", &self.nodes())
            .field("width", &self.width)
            .finish()
    }
}

impl DuckDBStages {
    pub(crate) fn nodes(&self) -> i64 {
        self.code.len() as i64
    }
    pub(super) fn width(&self) -> i64 {
        self.width
    }
    /// The bytes that the literals take in the SQL. The fragments share a long text; the SQL
    /// holds it once for each.
    pub(super) fn literal_bytes(&self) -> i64 {
        (self.code.iter().filter(|f| f.kind == "literal"))
            .map(|f| f.text.len() as i64)
            .sum()
    }
    pub(super) fn counts(&self) -> &[(IdRef, CountBounds)] {
        &self.counts
    }
    pub(crate) fn tokens(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.code.iter().map(|f| (&*f.text, f.kind, f.role))
    }
    pub(super) fn subjects(&self) -> IndexMap<SubjectKey, Option<IdRef>> {
        self.code
            .iter()
            .enumerate()
            .map(|(i, f)| {
                (
                    vec![SubjectPart::Name("stage"), SubjectPart::Index(i as i64)],
                    Some(f.owner.clone()),
                )
            })
            .collect()
    }
    pub(super) fn select(
        self: &Arc<Self>,
        plan: &ProjectSQLPlan,
        early: bool,
    ) -> Arc<DuckDBSelect> {
        Arc::new(DuckDBSelect {
            early,
            stages: Some(self.clone()),
            relation: RELATION.into(),
            columns: _labels(plan)
                .into_iter()
                .map(|label| {
                    Arc::new(DuckDBColumn {
                        field: None,
                        label,
                        function: None,
                        extra_fields: vec![],
                        value: None,
                    })
                })
                .collect(),
            distinct: false,
            decimal_sums: Default::default(),
            zero_sums: Default::default(),
            float_aggregates: Default::default(),
            float_keys: Default::default(),
            float_picks: Default::default(),
            r#where: None,
            group_by: vec![],
            having: None,
            order_by: vec![],
            limit: None,
            parameters: self.parameters.clone(),
            joins: vec![],
        })
    }
    pub(crate) fn holds(&self, select: &DuckDBSelect, fields: i64) -> bool {
        self.fields == fields
            && self.width <= COLUMNS
            && self.nodes() <= MAX_NODES
            && self.columns.len() == select.columns.len()
            && !self.code.is_empty()
            && self
                .code
                .iter()
                .all(|f| !f.text.is_empty() && !f.text.contains('\0'))
            && select.columns.iter().all(|c| {
                c.field.is_none()
                    && c.function.is_none()
                    && c.value.is_none()
                    && c.extra_fields.is_empty()
            })
            && !select.distinct
            && select.r#where.is_none()
            && select.having.is_none()
            && select.joins.is_empty()
            && select.group_by.is_empty()
            && select.order_by.is_empty()
            && select.limit.is_none()
            && select.decimal_sums.is_empty()
            && select.zero_sums.is_empty()
            && select.float_aggregates.is_empty()
            && select.float_keys.is_empty()
            && select.float_picks.is_empty()
    }
    pub(super) fn column(
        &self,
        position: usize,
        export: &ProjectSQLPort,
        fields: &[(Port, Arc<ContractSource>, Arc<DuckDBField>)],
    ) -> Raises<Value> {
        let c = self
            .columns
            .get(position)
            .ok_or_else(|| Raised::value_error("stage output ordinal"))?;
        let origin = c.shape.source.and_then(|n| fields.get(n as usize));
        let mut correspondence = vec![
            (
                "source",
                origin.map_or(Value::Null, |(_, s, _)| s.selector.clone()),
            ),
            (
                "field",
                origin.map_or(Value::Null, |(_, _, f)| int(f.ordinal)),
            ),
            (
                "source_port",
                origin.map_or(Value::Null, |(p, _, _)| _ref(Some(p.r#ref()))),
            ),
            ("input_port", _ref(c.input.as_deref())),
            ("export", _ref(Some(&export.r#ref))),
            ("projection", _ref(Some(&c.projection))),
            ("sql_symbol", int(position as i64)),
        ];
        if let Some((kind, owner, name)) = &c.producer {
            correspondence.push((*kind, _ref(Some(owner))));
            if !name.is_empty() {
                correspondence.push(("function", string(name)));
            }
        }
        if let Some(list) = &c.shape.list {
            correspondence.push(("collect", _ref(Some(&list.collect))));
            return Ok(object([
                ("ordinal", int(position as i64)),
                ("label", string(&export.identity.name)),
                ("logical_type", list.logical_type()),
                ("nullable", Value::Bool(c.shape.nullable)),
                ("representation", list.representation()?),
                ("correspondence", object_of(correspondence)),
            ]));
        }
        let representation = if let Some((_, _, field)) = origin.filter(|_| c.shape.source_domain) {
            let mut repr = crate::_project::project_sql_emission_contract::without_decimal_bounds(
                &field.representation,
            );
            set(&mut repr, "nullable", Value::Bool(c.shape.nullable));
            repr
        } else {
            c.shape.representation()?
        };
        Ok(object([
            ("ordinal", int(position as i64)),
            ("label", string(&export.identity.name)),
            ("logical_type", c.shape.logical_type()),
            ("nullable", Value::Bool(c.shape.nullable)),
            ("representation", representation),
            ("correspondence", object_of(correspondence)),
        ]))
    }
}

/// Why a staged statement is refused: the rule of the clause that holds the refused
/// node, the node and its location.
#[derive(Clone)]
pub(super) struct Refusal {
    pub(super) rule: f64,
    pub(super) code: &'static str,
    pub(super) detail: &'static str,
    pub(super) subject: IdRef,
    pub(super) location: Option<Span>,
    /// A suggestion other than that of the detail.
    pub(super) way: Option<String>,
}
/// The rule of a Decimal operation whose exact result has too many decimal places.
pub(super) const TOO_FINE: f64 = 8.3;
impl Refusal {
    fn new(rule: f64, subject: &IdRef, location: Option<Span>) -> Self {
        let detail = match rule_key(rule) {
            70 => "select_expression_not_admitted",
            71 => "aggregate_not_admitted",
            72 => "group_key_not_admitted",
            80 => "filter_predicate_not_admitted",
            81 => "order_key_not_admitted",
            82 => "text_literal_nul_not_admitted",
            160 => "generated_structure_limit_exceeded",
            _ => "query_shape_not_admitted",
        };
        Self {
            rule,
            code: "PIE-B1003",
            detail,
            subject: subject.clone(),
            location,
            way: None,
        }
    }
}

/// Later conditions that a value has to come after (`late_tests`).
#[derive(Default)]
struct Late {
    /// Those that a stage before the value tests in place of the later one: each that only compares fields
    /// or reads another relation, and, where no condition reads the value, each other one that cannot
    /// fail, or that no JOIN and no other condition stands before.
    early: Vec<IdRef>,
    /// Those that such a stage tests beside the later one, for a CASE around the value.
    held: Vec<IdRef>,
    /// Whether a condition of a later query is one that the value has to come after.
    is_later: bool,
}

impl Late {
    fn is_empty(&self) -> bool {
        self.early.is_empty() && self.held.is_empty()
    }
}

/// What stands between a stage and a later condition.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum After {
    /// Stages of the same query alone.
    Own,
    Query,
    Join,
    /// DuckDB takes no condition below it.
    Asof,
}

/// A Decimal result with more decimal places than a value holds.
const SCALE_LIMIT: Limit = (Some(TOO_FINE), "PIE-B1002", "decimal_scale_limit_exceeded");
/// A Decimal result with more digits than DuckDB computes in.
const DIGITS_LIMIT: Limit = (None, "PIE-B1004", "decimal_digits_limit_exceeded");
/// A time zone that no SQL is written for.
/// The rule, or None for that of the clause, the code and the detail of a limit.
type Limit = (Option<f64>, &'static str, &'static str);

struct Builder<'a> {
    values: &'a _Values<'a>,
    slots: HashMap<IdRef, Slot>,
    tables: HashMap<IdRef, String>,
    statement: DuckDBStages,
    // Each CTE: its name, the index of its fence fragment and, for a JOIN stage, the
    // names of the relations it joins.
    ctes: Vec<(String, usize, Vec<String>)>,
    // What the statement reads (`read_values`): the second pass writes only these definitions
    // and stage columns. The first writes them all.
    keep: Option<HashSet<IdRef>>,
    // The clause being built, and the first node refused in it.
    clause: Option<Refusal>,
    refused: Option<Refusal>,
    // A form beyond the first staged set: lists, calls, typed literals, a None branch,
    // Decimal and Float arithmetic. A single query that takes one keeps its one-stage SQL
    // when one stage writes it.
    wider: bool,
    // The most rows of each relation, where one is known.
    rows: HashMap<IdRef, i128>,
    // Whether an operand is written again, after the read that raises its own failures.
    unguarded: bool,
    // Whether DuckDB may take the rows of a relation for none (`sql::NO_BOUND`).
    miscounted: bool,
    // The `where` stages whose condition stands in an earlier stage (`early_filter`), the `let`
    // values that the condition of the last one looked at reads, and the columns between the two
    // stages that only the condition read.
    filtered: HashSet<IdRef>,
    tested: Option<(IdRef, Vec<&'a Arc<ProjectSQLLetValue>>)>,
    spared: HashSet<IdRef>,
    // The definition and the port of each `let` that a stage before its own computed (`early_let`),
    // which the stages between the two carry on.
    moved: Vec<(IdRef, IdRef)>,
    edges: Option<Edges<'a>>,
    // Whether a test for None has its other form (`none_tests`), and what stands in the CASEs so far.
    loses_fields: bool,
    guards: Guards,
    // The conditional reads of this statement and the values already guarded for them.
    asked: HashMap<IdRef, Vec<Branches>>,
    // The same without the tests of a `max(a, b)` or `min(a, b)`, for a value whose tests in `asked`
    // are too many to repeat.
    extremes: HashMap<IdRef, Vec<Branches>>,
    left_out: HashSet<IdRef>,
    testing: bool,
    // The port that each output hands on, while the conditions of later queries are written before the
    // stage that they read (`late_tests`).
    passed: HashMap<IdRef, IdRef>,
    // Those of these conditions that an earlier stage tests in their place.
    early: HashSet<IdRef>,
    // Inner joins of two sources, through filters and projections of bare columns.
    joined: HashSet<IdRef>,
    // Whether a window computes one value for each partition.
    regroups: bool,
    // The relations that such a condition reads and that have no stage yet, each after the definition
    // that they have to stand before.
    wanted: Vec<(IdRef, IdRef)>,
    // Whether an ORDER BY value is being written, where a name alone, also in parentheses,
    // means a SELECT output first.
    ordering: bool,
    // An order probe only needs to know whether a conjunct reads a relation or can fail.
    // Probing the predicates of nested ANYs again would double the work at each level.
    probing: bool,
    // Whether a test is written into a CASE or a SELECT.
    cased: bool,
    // The SQL of each text that was read: every call of a `def` shares its texts, and so do their
    // fragments, which are all built before the limit of the SQL is tested. A text is checked and
    // written once.
    texts: HashMap<*const str, Arc<str>>,
    // The columns that a block adds to its input, each with its value: the computed arguments that
    // its aggregates read twice, and where a Float is -0.0.
    arguments: Vec<(String, Vec<Fragment>)>,
    // Those that a captured let adds to the input of the block that reads it.
    captured: Vec<(String, Vec<Fragment>)>,
    // The alias of the rows that a stage reads. A captured let is written inside its read, where
    // it has another, so that `"r"` is the outer row.
    alias: &'static str,
    // Whether a `lambda` is being written, in which DuckDB takes no subquery.
    element: bool,
    // The ORDER BY of each collected let, for its list.
    orders: HashMap<IdRef, Sorted>,
    // The later tests that a stage before an asof JOIN holds.
    placed: HashSet<IdRef>,
    // The expression that computes each output and each `let`.
    computed: HashMap<IdRef, IdRef>,
    // Whether the statement is `settled`, once asked.
    settled: OnceCell<bool>,
    // The fields that the statement reads of each collected list: the last pass writes no other.
    used: ListReads,
    // The field that each port of an Unnest is.
    items: HashMap<IdRef, (IdRef, usize)>,
    // The statements of `list_sizes` so far, in the pass that writes them. There each list has a
    // column beside it with its bytes.
    sizes: Option<Vec<ListSizes>>,
    // The bytes of the list that this block collected last.
    size: Vec<Fragment>,
    // The columns so far that hold a list or the bytes of one: where the code has the value, the
    // name, and whether it is the list.
    lists: Vec<(Range<usize>, String, bool)>,
}
/// A statement that gives the bytes of the lists of each row of a stage, the
/// ordinal of the parameter of each of its placeholders, and how many lists a row has where the
/// stage collects none of them itself, or 0.
pub(super) type ListSizes = (String, Vec<i64>, i64);
/// The order of a collected list: the column of each key and its direction.
#[derive(Clone)]
struct Sorted {
    keys: Vec<(String, String)>,
    // The columns that have a column beside them that says where they are -0.0.
    signed: Vec<String>,
}
/// Where a block's SELECT stands: the statement's own, a CTE, or inside the stage that reads it,
/// with the block before it, if any.
enum Place {
    Last,
    Stage,
    Inside(Option<Vec<Fragment>>),
}
/// A CTE, or the SELECT that reads them all.
struct Stage<'s> {
    name: &'s str,
    /// Each label with the fragments of its value, for every operand of a set operation.
    values: Vec<(&'s str, Vec<&'s Fragment>)>,
    /// What follows the last label, up to an ORDER BY: the FROM, its JOIN and the conditions.
    rest: Vec<&'s Fragment>,
    is_set: bool,
}

impl<'a> Builder<'a> {
    fn new(values: &'a _Values<'a>, keep: Option<HashSet<IdRef>>) -> Self {
        Self {
            values,
            slots: HashMap::new(),
            tables: HashMap::new(),
            statement: DuckDBStages {
                code: vec![],
                columns: vec![],
                width: 0,
                fields: values.width,
                parameters: vec![],
                counts: vec![],
            },
            ctes: vec![],
            clause: None,
            refused: None,
            wider: false,
            unguarded: false,
            miscounted: miscounted(&values.plan),
            filtered: HashSet::new(),
            tested: None,
            spared: HashSet::new(),
            moved: Vec::new(),
            edges: None,
            loses_fields: values.loses_fields,
            guards: HashMap::new(),
            asked: if keep.is_some() {
                branch_values(&values.plan)
            } else {
                HashMap::new()
            },
            extremes: if keep.is_some() {
                branch_values_in_extremes(values.ast, &values.plan)
            } else {
                HashMap::new()
            },
            left_out: HashSet::new(),
            testing: false,
            keep,
            passed: HashMap::new(),
            early: HashSet::new(),
            joined: HashSet::new(),
            regroups: false,
            wanted: Vec::new(),
            ordering: false,
            probing: false,
            cased: false,
            arguments: Vec::new(),
            captured: Vec::new(),
            alias: "r",
            element: false,
            orders: HashMap::new(),
            placed: HashSet::new(),
            computed: (values.plan.projections.iter())
                .map(|row| (row.export.clone(), row.expression.clone()))
                .chain(
                    (values.plan.let_values.iter())
                        .map(|value| (value.port.clone(), value.expression.clone())),
                )
                .collect(),
            settled: OnceCell::new(),
            used: HashMap::new(),
            items: HashMap::new(),
            sizes: None,
            size: Vec::new(),
            lists: Vec::new(),
            rows: HashMap::new(),
            texts: HashMap::new(),
        }
    }
}
impl<'a> Builder<'a> {
    /// The pass after this one, which writes the lists with the fields that this one read.
    fn of_lists(&self) -> Self {
        let keep = read_values_of_lists(&self.values.plan, &self.used);
        Self {
            loses_fields: self.loses_fields,
            ..Self::new(self.values, Some(keep))
        }
    }
    /// Build one clause. A refusal inside it names the clause's rule.
    fn within<T>(
        &mut self,
        rule: f64,
        subject: &IdRef,
        location: Option<Span>,
        build: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<T> {
        let outer = (self.clause).replace(Refusal::new(rule, subject, location));
        let built = build(self);
        if built.is_some() {
            self.clause = outer;
            self.refused = None;
        }
        built
    }
    fn refuse(&mut self, rule: f64, subject: &IdRef, location: Option<Span>) {
        if self.refused.is_none() {
            self.refused = Some(Refusal::new(rule, subject, location));
        }
    }
    /// Whether the statement is past its limit. The size statements hold more than the emitted one,
    /// which its own passes tested.
    fn full(&self) -> bool {
        self.sizes.is_none() && self.statement.nodes() > MAX_NODES
    }
    fn part(
        &mut self,
        owner: &IdRef,
        kind: &'static str,
        role: &'static str,
        text: impl Into<Arc<str>>,
    ) {
        if !self.full() {
            self.statement.code.push(Fragment {
                narrowing: false,
                exact_product: false,
                fallible: false,
                owner: owner.clone(),
                kind,
                role,
                text: text.into(),
            });
        }
    }
    fn syntax(&mut self, owner: &IdRef, text: &str) {
        self.part(owner, "syntax", "operator", text);
    }
    /// After a value that stands for rows that compare equal.
    fn one_zero(&mut self, owner: &IdRef, shape: &Shape) {
        if shape.tag == "Float" {
            self.part(owner, "syntax", "guard", ONE_ZERO);
        }
    }
    fn comma(&mut self, owner: &IdRef, i: usize) {
        if i > 0 {
            self.syntax(owner, ", ");
        }
    }
    /// Whether the Float in `column` is -0.0, for `signed` to read.
    fn negative_zero(&mut self, owner: &IdRef, column: &str) {
        self.part(owner, "identifier", "column", column);
        self.syntax(owner, " = 0 AND signbit(");
        self.part(owner, "identifier", "column", column);
        self.syntax(owner, ")");
    }
    /// A Float read where DuckDB may have made 0.0 of a -0.0, which the column `sign` tells.
    fn signed<T>(
        &mut self,
        owner: &IdRef,
        sign: &str,
        read: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<T> {
        self.syntax(owner, "CASE WHEN ");
        self.part(owner, "identifier", "column", sign);
        self.syntax(owner, " THEN -0e0 ELSE ");
        let value = read(self)?;
        self.syntax(owner, " END");
        Some(value)
    }
    /// The column beside `column` for `signed`, as a column that a block adds to its input.
    fn sign_column(&mut self, owner: &IdRef, column: &str) -> (String, Vec<Fragment>) {
        let at = self.statement.code.len();
        self.negative_zero(owner, column);
        let value = self.statement.code.split_off(at);
        (beside(column, 'z'), value)
    }
    /// Whether a filter may follow the row numbers of a stage. DuckDB may then take the first rows
    /// of each partition by `arg_min` over structs, which makes 0.0 of a -0.0.
    fn numbered(&self, block: &IdRef) -> bool {
        let p = &self.values.plan;
        let place = |def: &IdRef| p.bindings.definitions.iter().position(|d| d.r#ref == *def);
        let Some(at) = p.blocks.iter().position(|b| b.r#ref == *block) else {
            return false;
        };
        (p.windows.iter()).any(|w| w.block == *block && w.function.name == "row_number")
            && ((p.blocks[at..].iter())
                .any(|b| matches!(b.kind.value(), "where" | "satisfying" | "qualify"))
                || (p.joins.iter()).any(|j| {
                    j.on.is_some() && place(&j.definition) > place(&p.blocks[at].definition)
                }))
    }
    /// The bytes of the list that the output `label` holds, as the column beside it: those of a
    /// list that the block collected, or those that came with the list, whose read starts at `at`.
    fn list_size(
        &mut self,
        owner: &IdRef,
        at: usize,
        label: &str,
        grouped: bool,
    ) -> Option<String> {
        // The value ends before ` AS ` and the label.
        let list = at..self.statement.code.len().saturating_sub(2);
        let mut size = std::mem::take(&mut self.size);
        if size.is_empty() {
            let mut read = self.statement.code.get(at)?.clone();
            read.text = beside(&read.text, 'n').into();
            size.push(read);
        }
        self.syntax(owner, if grouped { ", any_value(" } else { ", (" });
        let at = self.statement.code.len();
        self.copy(&size);
        let name = beside(label, 'n');
        let bytes = at..self.statement.code.len();
        self.lists
            .extend([(list, label.into(), true), (bytes, name.clone(), false)]);
        self.syntax(owner, ")");
        self.syntax(owner, " AS ");
        self.part(owner, "identifier", "label", name.as_str());
        Some(name)
    }
    /// The size statement of the stage `table`, whose rows end the code so far, before its
    /// DISTINCT, which stands at `distinct`, its ORDER BY and its LIMIT.
    fn list_sizes(
        &mut self,
        id: &IdRef,
        table: &str,
        sizes: &[String],
        carried: i64,
        distinct: Option<usize>,
    ) -> Option<()> {
        if sizes.is_empty() {
            return Some(());
        }
        let code = self.statement.code.clone();
        if let Some(distinct) = distinct.and_then(|at| self.statement.code.get_mut(at)) {
            distinct.text = "".into();
        }
        self.syntax(id, ") SELECT ");
        for (i, size) in sizes.iter().enumerate() {
            self.syntax(id, if i == 0 { "coalesce(" } else { " + coalesce(" });
            self.part(id, "identifier", "column", size.as_str());
            self.syntax(id, ", 0)");
        }
        self.syntax(id, " AS \"n\" FROM ");
        self.part(id, "identifier", "relation", table);
        self.syntax(id, " ORDER BY 1 DESC");
        // DuckDB joins the rows of a subquery also where nothing reads its column, so the statement
        // has no bytes that it does not read, nor the lists of its own stage. An earlier DISTINCT
        // reads its lists.
        let stage = self.ctes.last()?.1;
        for (value, name, list) in self.lists.iter().rev() {
            let code = &mut self.statement.code;
            let read = |f: &Fragment| f.role != "label" && f.text.contains(name.as_str());
            if (!list || value.start > stage) && !code.iter().skip(value.end).any(read) {
                for (i, f) in code.get_mut(value.clone())?.iter_mut().enumerate() {
                    (f.kind, f.role) = ("syntax", "operator");
                    f.text = if i == 0 { "NULL" } else { "" }.into();
                }
            }
        }
        self.fence();
        self.placeholders()?;
        let parameters = std::mem::take(&mut self.statement.parameters);
        let stage = std::mem::replace(&mut self.statement.code, code);
        if let Some(statements) = &mut self.sizes {
            let statement = stage.iter().map(|f| &*f.text).collect();
            statements.push((statement, parameters, carried));
        }
        Some(())
    }
    /// The ports that pass a value on, back to its producer.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    fn carried_ports<'p>(&'p self, id: &'p IdRef) -> impl Iterator<Item = &'p IdRef> {
        std::iter::successors(Some(id), |&port| {
            self.values
                .carried
                .get(port)
                .or_else(|| self.passed.get(port))
        })
        .take(self.values.carried.len() + self.passed.len() + 1)
    }
    /// The slot that holds a value, and the port it is held under.
    fn slot(&self, id: &IdRef) -> Option<(IdRef, Slot)> {
        self.carried_ports(id).find_map(|port| {
            let slot = self.slots.get(port)?;
            Some((port.clone(), slot.clone()))
        })
    }
    /// The field of the outer row that a let reads.
    fn captured_port(&self, c: &ProjectSQLCapturedField) -> Option<&'a IdRef> {
        let mut captures = self.values.plan.captures.iter();
        let capture = captures.find(|x| x.r#ref == c.capture)?;
        let field = (capture.edge.fields.iter()).position(|f| *f == c.position)?;
        capture.ports.get(field)
    }
    /// Whether this pass writes a stage column or a definition.
    fn writes(&self, id: &IdRef) -> bool {
        self.keep.as_ref().is_none_or(|keep| keep.contains(id))
    }
    /// Whether this pass writes `id` in the stage that exports it.
    fn selects(&self, id: &IdRef) -> bool {
        self.writes(id) && !self.spared.contains(id)
    }
    fn read(&mut self, id: &IdRef, subject: &IdRef) -> Option<Shape> {
        // Written SQL reads nothing beyond the fact, or the statement is refused.
        if !self.writes(id) {
            return None;
        }
        let (port, slot) = self.slot(id)?;
        if let Some((list, i)) = self.items.get(&port) {
            self.used.entry(list.clone()).or_default().insert(*i);
        }
        self.part(subject, "identifier", "column", slot.name);
        // A value that is read by a name, also a literal's, has the digits of its type.
        let mut shape = slot.shape;
        shape.written = None;
        Some(shape)
    }
    /// A read of every field of a list: a result, a key or a DISTINCT row.
    fn whole(&mut self, shape: &Shape) {
        if let Some(list) = &shape.list {
            (self.used.entry(list.collect.clone()).or_default()).extend(0..list.fields.len());
        }
    }
    fn relation(&mut self, producer: &IdRef) -> Option<()> {
        // All reads of a physical table name point to its definition, even
        // across nested references and self-joins.
        self.part(
            producer,
            "identifier",
            "relation",
            self.tables.get(producer)?.clone(),
        );
        Some(())
    }
    /// The literal `expr`, a value of the type `tag`.
    fn literal(&mut self, owner: &IdRef, expr: Expr, tag: &str) -> Option<Shape> {
        let Expr::LiteralExpr(id) = expr else {
            return None;
        };
        let literal = self.values.ast.get(id);
        let value = &literal.value.typed(tag);
        if let LiteralValue::Str(text) = value
            && let Some(known) = self.texts.get(&Arc::as_ptr(text)).cloned()
        {
            self.part(owner, "literal", "literal", known);
            return Some(Shape::new("Text", false));
        }
        let val = py_value(value);
        if !literal_holds(&val) {
            if matches!(value, LiteralValue::Str(text) if text.contains('\0')) {
                self.refuse(8.2, owner, Some(literal.span.clone()));
            }
            return None;
        }
        let mut shape = Shape::new(
            _VALUES
                .iter()
                .find(|(_, kind)| *kind == literal_type(value))?
                .0,
            false,
        );
        if let PyValue::Int(i) = &val {
            let n = i.decimal_unlimited().parse().ok()?;
            shape.bounds = Some((n, n));
            shape.written = Some(sql::written_digits(&val));
        }
        if let PyValue::Decimal(number) = &val {
            shape.decimal = Some(literal_decimal(number));
        }
        let (start, text, end) = sql::_literal(&val);
        let written: Arc<str> = format!("{start}{text}{end}").into();
        if let LiteralValue::Str(text) = value {
            self.texts.insert(Arc::as_ptr(text), written.clone());
        }
        self.part(owner, "literal", "literal", written);
        Some(shape)
    }
    /// A header parameter; `placeholders` numbers the reads.
    fn parameter(&mut self, id: &IdRef, parameter: &ProjectSQLQueryParameter) -> Option<Shape> {
        let mut shape = Shape::new(
            &parameter.tag,
            parameter.value_type.nullability == EffectiveNullability::Nullable,
        );
        shape.decimal = _admitted_decimal(parameter);
        if !parameter_type(&parameter.tag)
            || (parameter.tag == "Decimal") != shape.decimal.is_some()
        {
            return None;
        }
        let cast = sql::CASTS.iter().find(|(tag, _)| *tag == shape.tag)?.1;
        let digits = shape.decimal.as_ref().map(sql::_pair).unwrap_or_default();
        self.part(id, "syntax", "anchor_open", "CAST(");
        self.part(id, "parameter", "parameter", parameter.ordinal.to_string());
        self.part(id, "syntax", "anchor_close", format!(" AS {cast}{digits})"));
        Some(shape)
    }
    /// A parameter that gives a count between `least` and `most`.
    fn count(
        &mut self,
        owner: &IdRef,
        parameter: &ProjectSQLQueryParameter,
        bounds: (i64, i64),
    ) -> Option<Shape> {
        (self.statement.counts).push((owner.clone(), (parameter.ordinal, bounds)));
        self.parameter(owner, parameter)
            .filter(|shape| shape.tag == "Int" && !shape.nullable)
    }
    /// `$1` for the parameter that the SQL reads first, as one stage numbers them. The counts take the order of
    /// the SQL too: some of what was written on the way to it is gone or stands elsewhere.
    fn placeholders(&mut self) -> Option<()> {
        let mut numbers: IndexMap<i64, i64> = IndexMap::new();
        let mut places = IndexMap::new();
        for fragment in (self.statement.code.iter_mut()).filter(|f| f.kind == "parameter") {
            let ordinal = fragment.text.parse().ok()?;
            places.insert((fragment.owner.clone(), ordinal), ());
            let next = numbers.len() as i64 + 1;
            let number = *numbers.entry(ordinal).or_insert(next);
            fragment.text = format!("${number}").into();
        }
        let place = |(owner, (ordinal, _)): &(IdRef, CountBounds)| {
            places.get_index_of(&(owner.clone(), *ordinal))
        };
        self.statement.counts.retain(|count| place(count).is_some());
        self.statement.counts.sort_by_key(place);
        self.statement.parameters = numbers.into_keys().collect();
        Some(())
    }
    fn int_unary(&mut self, id: &IdRef, arg: &IdRef, depth: usize, op: &str) -> Option<Shape> {
        let prefix = match op {
            "abs" => "abs(",
            "negate" => "-(",
            "positive" => "(",
            _ => return None,
        };
        let digits = self.values.expression(arg);
        if op == "negate"
            && digits.value_type().resolved_type.name == "Int"
            && minimum_magnitude(self.values.ast, digits.expression().raw())
        {
            // These digits are an Int only with their sign, so both are one literal.
            let written = format!("CAST({} AS BIGINT)", i64::MIN);
            self.part(id, "literal", "literal", written);
            let mut out = Shape::new("Int", false);
            out.bounds = Some((i64::MIN, i64::MIN));
            return Some(out);
        }
        let start = self.statement.code.len();
        self.syntax(id, prefix);
        let input = self.expression(arg, depth + 1)?;
        if matches!(input.tag.as_str(), "Float" | "Decimal") {
            // As in one stage: the type, the Decimal shape and the sign of a zero stay.
            self.wider = true;
            self.syntax(id, ")");
            let mut out = Shape::new(&input.tag, input.nullable);
            out.decimal = input.decimal;
            out.units = input.units.map(|(low, high)| match op {
                "abs" if low < 0 => (0, high.max(-low)),
                "negate" => (-high, -low),
                _ => (low, high),
            });
            return Some(out);
        }
        if input.tag == "Duration" {
            // As large as its negative: no sign leaves the range.
            self.wider = true;
            self.syntax(id, ")");
            let (low, high) = input.bounds.unwrap_or((-LONGEST, LONGEST));
            let mut out = Shape::new("Duration", input.nullable);
            out.bounds = Some(match op {
                "abs" => (0, high.max(-low)),
                "negate" => (-high, -low),
                _ => (low, high),
            });
            return Some(out);
        }
        if input.tag != "Int" {
            return None;
        }
        let (lo, hi) = input.bounds.unwrap_or(sql::SIGNED64);
        let mut out = Shape::new("Int", input.nullable);
        if let Some(bounds) = sql::checked_bounds(op, &[(i128::from(lo), i128::from(hi))]) {
            self.syntax(id, ")");
            out.bounds = Some(bounds);
            out.written = input.written.filter(|_| op != "abs");
        } else {
            self.statement.code.get_mut(start)?.text = format!("CAST({prefix}CAST(").into();
            self.syntax(id, " AS HUGEINT)) AS BIGINT)");
            out.bounds = Some(sql::SIGNED64);
        }
        Some(out)
    }
    /// The innermost node that fails is the refused one.
    fn expression(&mut self, id: &IdRef, depth: usize) -> Option<Shape> {
        let shape = self.node(id, depth);
        if shape.is_none() {
            self.refuse_node(id);
        }
        shape
    }
    fn refuse_node(&mut self, id: &IdRef) {
        let rule = if self.statement.nodes() > MAX_NODES {
            16.0
        } else {
            self.clause.as_ref().map_or(5.0, |c| c.rule)
        };
        let node = self.values.expression(id).node();
        let location = self.values.ast.node(node).span().cloned();
        self.refuse(rule, id, location);
    }
    /// The refusal of an operation past a limit, by the name that it has on every target;
    /// `id` is the operation, or None for the aggregate that the clause names.
    fn past_limit(&mut self, id: Option<&IdRef>, (rule, code, detail): Limit) -> Option<Shape> {
        if self.refused.is_none() && self.statement.nodes() <= MAX_NODES {
            match id {
                Some(id) => self.refuse_node(id),
                None => self.refused = self.clause.clone(),
            }
            if let Some(refused) = &mut self.refused {
                (refused.code, refused.detail) = (code, detail);
                refused.rule = rule.unwrap_or(refused.rule);
            }
        }
        None
    }
    fn node(&mut self, id: &IdRef, depth: usize) -> Option<Shape> {
        if depth > 64 || self.full() {
            return None;
        }
        let values = self.values;
        let e = values.expression(id);
        if let E::ProjectSQLListOperation(list) = e {
            return self.list(id, list, depth);
        }
        let ast = values.ast;
        if let Some(port) = e.port() {
            // In `on` the name of a field already holds its input's.
            let joined = (self.slot(port))
                .is_some_and(|(_, s)| s.name.starts_with("\"l\".") || s.name.starts_with("\"r\"."));
            if !joined && (self.ordering || matches!(e, E::ProjectSQLAnyReference(_))) {
                self.syntax(id, &format!("\"{}\".", self.alias));
            }
            if self.testing
                && let Some(value) = self.beneath(port, |value| self.slots.contains_key(value))
            {
                if self.slots.contains_key(&value) {
                    return self.read(&value, id);
                }
                return self.expression(&value, depth + 1);
            }
            let start = self.statement.code.len();
            let shape = self.read(port, id)?;
            let Some(value) = shape.mean else {
                return Some(shape);
            };
            let parts = self.carried_parts(id, start);
            return self.decimal_mean(id, parts, value);
        }
        match e {
            E::ProjectSQLLiteral(_) | E::ProjectSQLBoundLiteral(_) => {
                let mut shape =
                    self.literal(id, e.expression(), &e.value_type().resolved_type.name)?;
                if e.value_type().digits.0 == Some(decimal_types::INT) {
                    shape.written = None;
                }
                Some(shape)
            }
            E::ProjectSQLParameterRead(read) => self.parameter(id, &read.parameter),
            E::ProjectSQLRelationExists(_)
            | E::ProjectSQLRelationScalar(_)
            | E::ProjectSQLRelationMembership(_)
            | E::ProjectSQLAny(_)
                if self.element =>
            {
                None
            }
            E::ProjectSQLCapturedField(c) => {
                let port = self.captured_port(c)?;
                let Slot { name, shape } = self.slot(port)?.1;
                let read = |s: &mut Self| {
                    s.syntax(id, "\"r\".");
                    s.read(port, id)
                };
                // DuckDB joins the let's rows back by the captured values, of which 0.0 and -0.0
                // are one. A filter tells them apart nowhere, and an equality keeps its hash JOIN.
                let filter = self
                    .clause
                    .as_ref()
                    .is_some_and(|clause| clause.rule == 8.0);
                if shape.tag != "Float" || filter || !self.writes(port) {
                    return read(self);
                }
                let sign = self.sign_column(id, &name);
                let column = format!("\"r\".{}", sign.0);
                self.captured.push(sign);
                self.signed(id, &column, read)
            }
            E::ProjectSQLElementReference(r) => {
                let E::ProjectSQLListOperation(o) = values.expression(&r.operation) else {
                    return None;
                };
                let list = self.slot(&o.port)?.1.shape.list?;
                let i = usize::try_from(r.position).ok()?;
                let field = list.fields.get(i)?.as_ref()?;
                self.used.entry(list.collect.clone()).or_default().insert(i);
                self.part(id, "identifier", "column", element(field));
                Some(field.shape.clone())
            }
            E::ProjectSQLRelationExists(e) => {
                let start = self.statement.code.len();
                self.syntax(id, "EXISTS (SELECT 1 FROM ");
                self.relation(&self.target(&e.r#use)?.0.r#ref.clone())?;
                self.exists_end(id, start);
                Some(Shape::new("Bool", false))
            }
            E::ProjectSQLRelationScalar(e) => self.subquery(&e.r#use, None),
            E::ProjectSQLRelationMembership(e) => {
                self.syntax(id, "(");
                let start = self.statement.code.len();
                let left = self.expression(&e.value, depth + 1)?;
                let end = self.statement.code.len();
                self.syntax(
                    id,
                    if ast.get(e.expression).negated {
                        " NOT IN "
                    } else {
                        " IN "
                    },
                );
                let right = self.subquery(&e.r#use, Some(&left))?;
                if let Some(scale) = apart(&self.values.decimal_rules, &left, &right) {
                    self.split(id, &[(start..end, left)], scale);
                } else if !comparable(&left.kind(), &right.kind(), &mut (0, 0))
                    || left.tag == "Json"
                {
                    return None;
                }
                self.syntax(id, ")");
                Some(Shape::new("Bool", true))
            }
            E::ProjectSQLAny(a) => {
                self.syntax(id, "EXISTS (SELECT 1 FROM ");
                self.relation(&self.target(&a.r#use)?.0.r#ref.clone())?;
                let start = self.statement.code.len();
                self.syntax(id, &format!(" AS \"u{}\" WHERE ", a.r#use.position));
                if self.condition(&a.predicate, depth + 1, true)?.tag != "Bool" {
                    return None;
                }
                self.exists_end(id, start);
                Some(Shape::new("Bool", false))
            }
            E::ProjectSQLAnyReference(a) => {
                let key = a.r#use.as_ref()?;
                let (def, _) = self.target(key)?;
                let field = def.exports.get(a.position? as usize)?.r#ref.clone();
                self.syntax(id, &format!("\"u{}\".", key.position));
                self.read(&field, id)
            }
            E::ProjectSQLComparison(c) => {
                let operator = ast.get(c.expression).operator.as_str();
                if matches!(operator, "like" | "not like") {
                    let operands = [c.left.clone(), c.right.clone()];
                    return self.call(id, operator, "Bool", &operands, depth);
                }
                let op = OPERATORS.iter().find(|(op, _)| *op == operator)?.1;
                let equality = matches!(operator, "==" | "!=");
                self.comparison(id, op, equality, [&c.left, &c.right], depth)
            }
            E::ProjectSQLBetween(b) => {
                self.wider = true;
                let operands = [&b.value, &b.lower, &b.upper];
                let common = self.common_type(&operands);
                let civil = self.civil(&operands);
                let separate =
                    common == Some("Float") && self.two_tests(&b.value, [&b.lower, &b.upper]);
                let guarded = !null_literal(values, &b.lower) && self.needs_guard(&b.upper);
                if separate || guarded {
                    // The SQL holds the value twice.
                    if separate && !self.calculated(&b.value) {
                        return None;
                    }
                    let start = self.statement.code.len();
                    self.syntax(id, "(");
                    let low = self.comparison(id, ">=", false, [&b.value, &b.lower], depth)?;
                    let middle = self.statement.code.len();
                    self.syntax(id, " AND ");
                    let high = self.comparison(id, "<=", false, [&b.value, &b.upper], depth)?;
                    if guarded {
                        self.logical(id, start, middle, " AND ", low.nullable)?;
                    } else {
                        self.syntax(id, ")");
                    }
                    return Some(Shape::new("Bool", low.nullable || high.nullable));
                }
                self.syntax(id, "(");
                let start = self.statement.code.len();
                let value = self.civil_operand((&b.value, civil[0]), common, depth)?;
                let ordered = !unordered(&value.tag);
                let mut options = vec![(start..self.statement.code.len(), value)];
                let mut absent = false;
                for (i, bound) in operands.into_iter().zip(civil).skip(1).enumerate() {
                    self.syntax(id, if i == 0 { " BETWEEN " } else { " AND " });
                    absent |= self.option(&b.value, bound, common, &mut options, depth)?;
                }
                let tested = self.tested(id, &options, absent);
                self.syntax(id, ")");
                tested.filter(|_| ordered)
            }
            E::ProjectSQLMembership(m) if m.options.is_empty() => {
                // A UUID field follows the empty-list rule even when the field is NULL.
                let port = values.expression(&m.value).port()?;
                if !self.writes(port) || self.slot(port)?.1.shape.tag != "UUID" {
                    return None;
                }
                self.wider = true;
                let truth = if ast.get(m.expression).negated {
                    "TRUE"
                } else {
                    "FALSE"
                };
                self.part(id, "literal", "literal", truth);
                Some(Shape::new("Bool", false))
            }
            E::ProjectSQLMembership(m) => {
                self.wider = true;
                let negated = ast.get(m.expression).negated;
                // Alone in a WHERE, DuckDB takes an `in` for an `or` and computes no option behind one that
                // equals the value. In a CASE it computes all, so those before one that can fail are
                // tested first.
                let mut first = 0;
                for (at, option) in m.options.iter().enumerate().skip(1) {
                    let mut before = m.options.iter().take(at).skip(first);
                    if self.cased
                        && values.early
                        && before.any(|option| !null_literal(values, option))
                        && self.needs_guard(option)
                        && self.written(option, fails)
                    {
                        self.syntax(id, if first == 0 { "CASE WHEN " } else { " WHEN " });
                        self.listed(id, m, first..at, false, depth)?;
                        self.syntax(id, if negated { " THEN FALSE" } else { " THEN TRUE" });
                        first = at;
                    }
                }
                if first > 0 {
                    self.syntax(id, " ELSE ");
                }
                let tested = self.listed(id, m, 0..m.options.len(), negated, depth);
                if first > 0 {
                    self.syntax(id, " END");
                }
                tested
            }
            E::ProjectSQLConditional(c) => {
                // Two-argument min/max are conditionals. Keep the first value
                // on ties and preserve NULLs on either side.
                self.syntax(id, "CASE WHEN ");
                if self.expression(&c.condition, depth + 1)?.tag != "Bool" {
                    return None;
                }
                self.syntax(id, " THEN ");
                let when_true = self.statement.code.len();
                let mut yes = self.branch(&c.when_true, depth)?;
                let separator = self.statement.code.len();
                self.syntax(id, " ELSE ");
                let mut no = self.branch(&c.when_false, depth)?;
                if let (Some(yes), Some(no)) = (&mut yes, &mut no) {
                    let common = decimal_branches(&values.decimal_rules, [&*yes, &*no]);
                    let rest = self.statement.code.split_off(separator);
                    self.converted(id, when_true, yes, common, "CAST(");
                    let when_false = self.statement.code.len() + 1;
                    self.statement.code.extend(rest);
                    self.converted(id, when_false, no, common, "CAST(");
                }
                self.syntax(id, " END");
                // A None branch takes the other branch's type, as in one stage.
                let (yes, no) = match (yes, no) {
                    (Some(yes), Some(no)) => (yes, no),
                    (Some(mut one), None) | (None, Some(mut one)) => {
                        one.nullable = true;
                        (one.clone(), one)
                    }
                    (None, None) => return None,
                };
                if !yes.compatible(&no) || data_column(&yes.tag) && yes.tag != "UUID" {
                    return None;
                }
                let mut out = Shape::new(&yes.tag, yes.nullable || no.nullable);
                out.decimal = yes.decimal;
                out.units = hull([&yes, &no]);
                if let (Some((lo, hi)), Some((a, b))) = (yes.bounds, no.bounds) {
                    out.bounds = Some((lo.min(a), hi.max(b)));
                }
                Some(out)
            }
            E::ProjectSQLScalarCall(_) | E::ProjectSQLAggregateArgumentCall(_) => {
                let name = callee_name(e)?;
                let tag = e.value_type().resolved_type.name.as_str();
                // A `let` name of digits, a mode or a unit stands for the literal that it holds.
                let fixed = |at: usize| match name {
                    "round" => at > 0,
                    "date_trunc" => at == 0,
                    _ => false,
                };
                let written: Vec<_> = (_operands(ast, e).into_iter().enumerate())
                    .map(|(at, arg)| if fixed(at) { self.held(&arg) } else { arg })
                    .collect();
                let mut args = &written[..];
                if name == "abs"
                    && matches!(tag, "Int" | "Float" | "Decimal" | "Duration")
                    && let [arg] = args
                {
                    return self.int_unary(id, arg, depth, "abs");
                }
                let unit = args.first().and_then(|unit| {
                    let Expr::LiteralExpr(unit) = values.expression(unit).expression() else {
                        return None;
                    };
                    match &ast.get(unit).value {
                        LiteralValue::Str(unit) => Some(&**unit),
                        _ => None,
                    }
                });
                if name == "round" && tag == "Decimal" {
                    let statics: Vec<_> = args[1..].iter().map(|arg| self.constant(arg)).collect();
                    let (places, rounding) = round_arguments(&statics)?;
                    let part = |value: &IdRef| self.decimal_part(value);
                    let fraction = decimal_quotients::fraction(args[0].clone(), &part);
                    if fraction.divides() || rounding != Rounding::HalfAwayFromZero {
                        return self.rounded(id, &fraction, Some((places, rounding)), depth);
                    }
                    args = &args[..args.len().min(2)];
                }
                if let ("same_value", [left, right]) = (name, args)
                    && !null_literal(values, left)
                    && !null_literal(values, right)
                {
                    self.wider = true;
                    let op = "IS NOT DISTINCT FROM";
                    let tested = self.comparison(id, op, true, [left, right], depth);
                    return tested.map(|_| Shape::new("Bool", false));
                }
                if matches!(name, "date_bin" | "total_seconds" | "local" | "instant")
                    || DURATION_UNITS.iter().any(|(unit, _)| *unit == name)
                {
                    return self.time_call(id, name, tag, args, depth);
                }
                if sql::calendar_form(name, args.len(), tag, unit, Guard::Plain).is_some() {
                    self.calendar(id, name, tag, args, unit, depth)
                } else {
                    self.call(id, name, tag, args, depth)
                }
            }
            E::ProjectSQLBinary(b) => {
                let tag = e.value_type().resolved_type.name.as_str();
                let op = match ast.get(b.expression).operator.as_str() {
                    "and" => " AND ",
                    "or" => " OR ",
                    "+" => " + ",
                    "-" => " - ",
                    "*" => " * ",
                    "/" if tag == "Float" => " / ",
                    "/" => " // ",
                    "%" => " % ",
                    _ => return None,
                };
                if tag == "Decimal" && op == " // " {
                    let fraction = Fraction {
                        core: Core::Quotient(b.left.clone(), b.right.clone()),
                        steps: Vec::new(),
                    };
                    return self.rounded(id, &fraction, None, depth);
                }
                if tag == "Decimal" && op == " % " {
                    return self.remainder(id, &b.left, &b.right, depth);
                }
                if matches!(tag, "Duration" | "Timestamp" | "Date" | "Instant") {
                    let op = if op == " // " { "/" } else { op.trim() };
                    return self.time_binary(id, op, tag, [&b.left, &b.right], depth);
                }
                let common = (tag == "Float").then_some("Float");
                // `logical` writes both sides into a CASE.
                let guarded = matches!(op, " AND " | " OR ") && self.needs_guard(&b.right);
                let start = self.statement.code.len();
                self.syntax(id, "(");
                let l = self.in_case(guarded, |s| s.compared(&b.left, common, depth))?;
                let middle = self.statement.code.len();
                self.syntax(id, op);
                let r = if op == " / " {
                    let at = self.statement.code.len();
                    let shape = self.divisor(&b.right, depth)?;
                    self.in_type(&b.right, at, shape, common)
                } else {
                    self.in_case(guarded, |s| s.compared(&b.right, common, depth))?
                };
                if tag == "Decimal" {
                    let out = self.exact(id, op, start, middle, &l, &r)?;
                    // An operation of 38 digits has them whatever the digits of its operands.
                    if out.decimal.is_some_and(|(digits, _)| digits == 38) {
                        let close = self.statement.code.len() - 1;
                        self.uncast(&b.left, start + 1..middle);
                        self.uncast(&b.right, middle + 1..close);
                    }
                    return Some(out);
                }
                if tag == "Float" && l.tag == "Float" && r.tag == "Float" {
                    let none = nullif_zero(values, &b.right).is_some();
                    let nullable = l.nullable || r.nullable;
                    return self.float(id, op, start..middle, none, nullable);
                }
                if !l.compatible(&r) {
                    return None;
                }
                let mut out = Shape::new(&l.tag, l.nullable || r.nullable);
                if matches!(op, " AND " | " OR ") {
                    if guarded {
                        for test in self.operands(&b.right, "and") {
                            self.guard(&test, std::slice::from_ref(&b.left));
                        }
                        self.logical(id, start, middle, op, l.nullable)?;
                    } else {
                        self.syntax(id, ")");
                    }
                    return (l.tag == "Bool").then_some(out);
                }
                if l.tag != "Int" {
                    return None;
                }
                let ranges = [l, r].map(|s| {
                    let (lo, hi) = s.bounds.unwrap_or(sql::SIGNED64);
                    (i128::from(lo), i128::from(hi))
                });
                if let Some(bounds) = sql::checked_bounds(op.trim(), &ranges) {
                    self.syntax(id, ")");
                    out.bounds = Some(bounds);
                } else {
                    // DuckDB can rewrite sum(x+1) as sum(x)+count(x), losing
                    // the row overflow. Check each intermediate before reuse.
                    self.statement.code.get_mut(start)?.text = "CAST(CAST(".into();
                    self.statement.code.get_mut(middle)?.text = format!(" AS HUGEINT){op}").into();
                    self.syntax(id, " AS BIGINT)");
                    out.bounds = Some(sql::SIGNED64);
                }
                Some(out)
            }
            E::ProjectSQLUnary(u) if ast.get(u.expression).operator == "not" => {
                self.syntax(id, "(NOT ");
                let arg = self.expression(&u.operand, depth + 1)?;
                self.syntax(id, ")");
                (arg.tag == "Bool").then(|| Shape::new("Bool", arg.nullable))
            }
            E::ProjectSQLUnary(u) => {
                let op = match ast.get(u.expression).operator.as_str() {
                    "-" => "negate",
                    "+" => "positive",
                    _ => return None,
                };
                self.int_unary(id, &u.operand, depth, op)
            }
            E::ProjectSQLIsNull(n) => {
                let (open, close) = if ast.get(n.expression).negated {
                    ("(", " IS NOT NULL)")
                } else if self.asks_none(id) {
                    ("(NOT (", " IS NOT NULL))")
                } else {
                    ("(", " IS NULL)")
                };
                self.syntax(id, open);
                self.expression(&n.value, depth + 1)?;
                self.syntax(id, close);
                Some(Shape::new("Bool", false))
            }
            E::ProjectSQLCast(c) => {
                let tag = c.value_type.resolved_type.name.as_str();
                if tag != "Decimal" {
                    return self.call(id, "cast", tag, std::slice::from_ref(&c.value), depth);
                }
                // DuckDB fails the statement for a value past the digits of a DECIMAL.
                let start = self.statement.code.len();
                let mut shape = self.expression(&c.value, depth + 1)?;
                let target = declared_decimal(ast, ast.get(c.expression).target);
                let common = sql::decimal_converted(shape.digits()?, target)?;
                self.converted(id, start, &mut shape, Some(common), "CAST(");
                Some(shape)
            }
            _ => None,
        }
    }
    /// The operands of a comparison already have their types here, including
    /// a literal typed by its neighbour. Only the operands can still fail, a
    /// Decimal that the common type of its conditional or `coalesce` cannot hold
    /// and a `like` that `reads_pattern`.
    fn needs_guard(&mut self, id: &IdRef) -> bool {
        let value = self.values.expression(id);
        if (matches!(value, E::ProjectSQLConditional(_)) || callee_name(value) == Some("coalesce"))
            && value.value_type().resolved_type.name == "Decimal"
            && self.written(id, |code| code.iter().any(|part| part.narrowing))
        {
            return true;
        }
        let parts = match value {
            E::ProjectSQLAny(_) => return !self.certain(value, &mut |_| true),
            // As in `in_type`, converting an Int or Decimal to Float cannot fail.
            // Its operand can still fail, for example in Float(100 / n).
            E::ProjectSQLCast(c) if c.value_type.resolved_type.name == "Float" => {
                return self.needs_guard(&c.value);
            }
            _ if reads_pattern(self.values.ast, &self.values.plan, value) => return true,
            E::ProjectSQLComparison(_)
            | E::ProjectSQLBetween(_)
            | E::ProjectSQLMembership(_)
            | E::ProjectSQLConditional(_) => child_fields(value),
            // Extracting the year of a Date or Timestamp cannot fail. Check the
            // argument below, leaving safe correlation keys visible to DuckDB.
            _ if self.sound(value)
                || callee_name(value)
                    .is_some_and(|name| name == "year" || CALLS.contains(&name)) =>
            {
                _operands(self.values.ast, value)
            }
            _ => return true,
        };
        parts.iter().any(|part| self.needs_guard(part))
    }
    /// Whether `holds` is true of the SQL of a value, which stands nowhere yet.
    fn written(&mut self, id: &IdRef, holds: impl Fn(&[Fragment]) -> bool) -> bool {
        if self.probing {
            return false;
        }
        let (start, refused) = (self.statement.code.len(), self.refused.take());
        let codes = self.probed(std::slice::from_ref(id));
        // The second copy of a value can pass the limit of a statement that fits.
        self.statement.code.truncate(start);
        self.refused = refused;
        codes.is_none_or(|codes| codes.iter().any(|code| holds(code)))
    }

    /// DuckDB evaluates both sides of a Boolean value. Only a decisive left
    /// operand skips the right one. NULL needs the ordinary three-valued result.
    fn logical(
        &mut self,
        id: &IdRef,
        start: usize,
        middle: usize,
        op: &str,
        nullable: bool,
    ) -> Option<()> {
        if self.full() {
            return None;
        }
        let stop = if op == " AND " { "FALSE" } else { "TRUE" };
        let right = self.statement.code.split_off(middle + 1);
        self.statement.code.truncate(middle);
        // DuckDB expands a simple CASE into one copy of its input per WHEN.
        // Bind a longer left side once. A lambda takes no subquery.
        let bind = nullable
            && middle - start > right.len()
            && !right
                .iter()
                .any(|part| part.kind == "syntax" && part.text.contains("SELECT "));
        if bind {
            self.statement.code.get_mut(start)?.text = "list_transform([".into();
            self.syntax(id, "], lambda \"g\": CASE WHEN \"g\"");
        } else {
            self.statement.code.get_mut(start)?.text = "CASE WHEN (".into();
            self.syntax(id, ")");
        }
        self.syntax(id, &format!(" IS {stop} THEN {stop} ELSE "));
        if nullable {
            if bind {
                self.syntax(id, "\"g\"");
            } else {
                let left = self.statement.code.get(start + 1..middle)?.to_vec();
                self.copy(&left);
            }
            self.syntax(id, op);
        }
        self.statement.code.extend(right);
        self.syntax(id, if bind { " END)[1]" } else { " END" });
        Some(())
    }

    /// `left op right` of two values that are not None literals.
    fn comparison(
        &mut self,
        id: &IdRef,
        op: &str,
        equality: bool,
        [left_id, right_id]: [&IdRef; 2],
        depth: usize,
    ) -> Option<Shape> {
        // Both tests of a chain type a civil literal beside the whole chain.
        // A Float, in contrast, widens only its own pair.
        let mut common = self.common_type(&[left_id, right_id]);
        let mut civil = [None, None];
        if let E::ProjectSQLBetween(b) = self.values.expression(id) {
            let operands = [&b.value, &b.lower, &b.upper];
            let types = self.civil(&operands);
            civil = [types[0], types[if op == ">=" { 1 } else { 2 }]];
            if self.common_type(&operands) == Some("Timestamp") {
                common = Some("Timestamp");
            }
        }
        self.syntax(id, "(");
        let left = self.statement.code.len();
        let mut l = self.civil_operand((left_id, civil[0]), common, depth)?;
        let middle = self.statement.code.len();
        self.syntax(id, &format!(" {op} "));
        let right = self.statement.code.len();
        let mut r = self.civil_operand((right_id, civil[1]), common, depth)?;
        // Where another condition has a constant for a field, DuckDB 2.0.1 writes the field and a
        // conditional value that reads it into each other, and can plan their equality without end. It
        // takes no `coalesce` for an equality, and no JOIN finds a row by this one. A `<>` below a NOT or
        // beside a FALSE becomes such an equality too.
        let (first, second) = self.statement.code[left..].split_at(middle - left);
        let is_circular = !self.element
            && (chooses_by(&second[1..], first) || chooses_by(first, &second[1..]))
            && (op == "=" || op == "<>" && self.is_negated(id));
        if !l.compatible(&r) {
            let end = self.statement.code.len();
            if let Some(typed) = self.typed(right_id, right..end, &l) {
                r = typed;
            } else if let Some(typed) = self.typed(left_id, left..middle, &r) {
                l = typed;
            }
        }
        // The bytes of a `Bytes` value are equal or not, and have no order.
        let admitted = match l.tag.as_str() {
            "UUID" => true,
            "Bytes" => equality,
            tag => !data_column(tag),
        };
        if let Some(scale) = apart(&self.values.decimal_rules, &l, &r) {
            let end = self.statement.code.len();
            let parts = [(left..middle, l.clone()), (right..end, r.clone())];
            self.split(id, &parts, scale);
        } else if !comparable(&l.kind(), &r.kind(), &mut (0, 0)) || !admitted {
            return None;
        }
        let is_apart = is_circular || self.asks_none(id);
        if is_apart {
            self.statement.code.get_mut(left - 1)?.text = "coalesce((".into();
        }
        self.syntax(id, if is_apart { "), NULL)" } else { ")" });
        Some(Shape::new("Bool", l.nullable || r.nullable))
    }
    /// Whether a test for None has its other form here.
    fn asks_none(&mut self, id: &IdRef) -> bool {
        let v = self.values;
        self.loses_fields && {
            let edges = self.edges.get_or_insert_with(|| edges(&v.plan, None));
            asks_none(v.ast, &v.plan, edges, v.expression(id))
        }
    }
    /// Whether a test stands in a `not`, or in a comparison as with False, through `and`s and `or`s.
    fn is_negated(&self, id: &IdRef) -> bool {
        let values = self.values;
        let operand = values.plan.operands.iter().find(|o| o.child == *id);
        operand.is_some_and(|operand| match values.expression(&operand.parent) {
            E::ProjectSQLBinary(_) => self.is_negated(&operand.parent),
            E::ProjectSQLUnary(_) | E::ProjectSQLComparison(_) => true,
            _ => false,
        })
    }
    /// A literal beside a `Date`, `Timestamp`, `UUID` or `Decimal` value takes its type, as in
    /// one stage (`_Values::constant`): a `Text` literal the value it spells, a number the
    /// exact decimal it writes. Its fragments are replaced.
    fn typed(
        &mut self,
        id: &IdRef,
        written: std::ops::Range<usize>,
        against: &Shape,
    ) -> Option<Shape> {
        let kind = match (against.tag.as_str(), against.decimal) {
            ("Decimal", Some((p, s))) => FieldKind::Decimal(p, s),
            ("Date" | "Timestamp" | "UUID", _) => FieldKind::Name(against.tag.clone()),
            _ => return None,
        };
        let constant = self.values.constant(id, &mut IndexMap::new(), Some(&kind));
        let Ok(Some((Constant::DuckDBLiteral(literal), found))) = constant else {
            return None;
        };
        if found != kind || !literal_holds(&literal.value) {
            return None;
        }
        let mut shape = Shape::new(&against.tag, false);
        if let PyValue::Decimal(value) = &literal.value {
            shape.decimal = Some(literal_decimal(value));
        }
        let (start, text, end) = sql::_literal(&literal.value);
        let fragment = Fragment {
            narrowing: false,
            exact_product: false,
            fallible: false,
            text: format!("{start}{text}{end}").into(),
            kind: "literal",
            role: "literal",
            owner: id.clone(),
        };
        self.statement.code.splice(written, [fragment]);
        self.wider = true;
        Some(shape)
    }
    /// An `in` option or a chain bound, added to `parts`, whose first is the value `tested`; whether
    /// it is a None, which has no part.
    fn option(
        &mut self,
        tested: &IdRef,
        (id, civil): (&IdRef, Option<&str>),
        common: Option<&str>,
        parts: &mut Vec<(std::ops::Range<usize>, Shape)>,
        depth: usize,
    ) -> Option<bool> {
        if null_literal(self.values, id) {
            self.part(id, "literal", "literal", "NULL");
            return Some(true);
        }
        let start = self.statement.code.len();
        let mut shape = self.civil_operand((id, civil), common, depth)?;
        let end = self.statement.code.len();
        let (written, value) = parts.first_mut()?;
        if !shape.compatible(value) {
            if let Some(typed) = self.typed(id, start..end, value) {
                shape = typed;
            } else if value.tag == "Text"
                && written.len() == 1
                && let Some(typed) = self.typed(tested, written.clone(), &shape)
            {
                *value = typed;
            }
        }
        parts.push((start..self.statement.code.len(), shape));
        Some(false)
    }
    /// `value in (options)`, or `not in`, with these options of an `in`.
    fn listed(
        &mut self,
        id: &IdRef,
        m: &ProjectSQLMembership,
        options: Range<usize>,
        negated: bool,
        depth: usize,
    ) -> Option<Shape> {
        self.syntax(id, "(");
        let start = self.statement.code.len();
        // PostgreSQL's emission takes no list of a Date beside a Timestamp.
        let common = (self.common_type(&[&m.value])).filter(|tag| *tag == "Float");
        let operands: Vec<_> = std::iter::once(&m.value).chain(&m.options).collect();
        let civil = self.civil(&operands);
        let value = self.civil_operand((&m.value, civil[0]), None, depth)?;
        let json = value.tag == "Json";
        let mut parts = vec![(start..self.statement.code.len(), value)];
        let mut absent = false;
        self.syntax(id, if negated { " NOT IN (" } else { " IN (" });
        let all = operands.into_iter().zip(civil).skip(1);
        for (i, option) in all.skip(options.start).take(options.len()).enumerate() {
            self.comma(id, i);
            absent |= self.option(&m.value, option, common, &mut parts, depth)?;
        }
        let tested = self.tested(id, &parts, absent);
        self.syntax(id, "))");
        tested.filter(|_| !json)
    }
    /// The test of the first of these parts against the others, each of its type or, as two exact
    /// numbers are, comparable with it; `absent` for a None among them.
    fn tested(
        &mut self,
        id: &IdRef,
        parts: &[(std::ops::Range<usize>, Shape)],
        absent: bool,
    ) -> Option<Shape> {
        let ((_, value), options) = parts.split_first()?;
        if options.is_empty() {
            return None;
        }
        let mut width = (0, 0);
        let mut kinds = options.iter().map(|(_, option)| option.kind());
        if !kinds.all(|kind| comparable(&value.kind(), &kind, &mut width)) {
            let (_, scale) = decimal_branches(
                &self.values.decimal_rules,
                parts.iter().map(|(_, shape)| shape),
            )?;
            self.split(id, parts, scale);
        }
        let nullable = absent || parts.iter().any(|(_, shape)| shape.nullable);
        Some(Shape::new("Bool", nullable))
    }
    /// Exact numbers that no type of 38 digits holds together, such as a sum and a quotient,
    /// compare as pairs: first the digits before the point, then the rest at the `scale` of the
    /// finest. DuckDB's own common type would drop decimal places.
    fn split(&mut self, id: &IdRef, parts: &[(std::ops::Range<usize>, Shape)], scale: i64) {
        self.wider = true;
        let Some(first) = parts.first().map(|(range, _)| range.start) else {
            return;
        };
        let mut rest = self.statement.code.split_off(first).into_iter();
        let mut at = first;
        for (range, shape) in parts {
            let between = rest.by_ref().take(range.start - at);
            self.statement.code.extend(between);
            let mut value: Vec<_> = rest.by_ref().take(range.len()).collect();
            at = range.end;
            if shape.tag == "Int" {
                // The trunc of a BIGINT is a BIGINT, whose rest has no type of decimal places.
                let start = self.statement.code.len();
                self.statement.code.extend(value);
                self.converted(
                    id,
                    start,
                    &mut shape.clone(),
                    Some((MAX_PRECISION, 0)),
                    "CAST(",
                );
                value = self.statement.code.split_off(start);
            }
            for text in [
                "CASE WHEN (",
                ") IS NOT NULL THEN row(CAST(trunc(",
                ") AS DECIMAL(38,0)), CAST((",
                ") - trunc(",
            ] {
                self.syntax(id, text);
                self.copy(&value);
            }
            self.syntax(id, &format!(") AS DECIMAL(38,{scale}))) END"));
        }
        self.statement.code.extend(rest);
    }
    /// The type of a comparison of values of two types: a Float beside a Decimal (rule D7), a
    /// Timestamp beside a Date.
    fn common_type(&self, ids: &[&IdRef]) -> Option<&'static str> {
        let holds = |tag: &str| {
            (ids.iter()).any(|id| self.values.expression(id).value_type().resolved_type.name == tag)
        };
        (["Float", "Timestamp"].into_iter()).find(|tag| holds(tag))
    }
    /// Whether a value is a column or a literal, or calculated from such values alone.
    fn calculated(&self, id: &IdRef) -> bool {
        match self.values.expression(id) {
            e @ (E::ProjectSQLCast(_) | E::ProjectSQLUnary(_) | E::ProjectSQLBinary(_)) => {
                child_fields(e).iter().all(|child| self.calculated(child))
            }
            E::ProjectSQLLiteral(_) | E::ProjectSQLAnyReference(_) => true,
            e => e.port().is_some(),
        }
    }
    /// Whether a chain with a Float is a test for each of its `bounds`: its value and one of them are
    /// exact, and as Floats two of their values could be one.
    fn two_tests(&self, value: &IdRef, bounds: [&IdRef; 2]) -> bool {
        let digits = |id: &IdRef| {
            let value = self.values.expression(id);
            if let Some((_, slot)) = value.port().and_then(|port| self.slot(port)) {
                return slot.shape.digits().map(sql::digits);
            }
            let known = value.value_type();
            let int = known.resolved_type.name == "Int";
            (known.digits.0).or_else(|| int.then_some(decimal_types::INT))
        };
        let exact = |id: &IdRef| {
            let tag = &self.values.expression(id).value_type().resolved_type.name;
            matches!(tag.as_str(), "Int" | "Decimal") && !null_literal(self.values, id)
        };
        let alike = |bound: &IdRef| {
            let digits = [value, bound].map(digits);
            matches!(digits, [Some(value), Some(bound)] if decimal_types::compare_as_floats(value, bound))
        };
        exact(value) && (bounds.into_iter()).any(|bound| exact(bound) && !alike(bound))
    }
    /// One side of a comparison or of arithmetic, in the type `common` where it has another of its
    /// types. Rule D7: an exact number beside a Float stands as `Float(value)`.
    fn compared(&mut self, id: &IdRef, common: Option<&str>, depth: usize) -> Option<Shape> {
        let start = self.statement.code.len();
        let shape = self.expression(id, depth + 1)?;
        Some(self.in_type(id, start, shape, common))
    }
    /// The value written from `start` on, in the type `common` as [`Self::compared`] gives it.
    fn in_type(&mut self, id: &IdRef, start: usize, shape: Shape, common: Option<&str>) -> Shape {
        let (tag, target) = match (common, shape.tag.as_str()) {
            (Some("Float"), "Int" | "Decimal") => ("Float", "DOUBLE"),
            (Some("Timestamp"), "Date") => ("Timestamp", "TIMESTAMP"),
            _ => return shape,
        };
        self.cast(id, start, target);
        Shape::new(tag, shape.nullable)
    }
    /// A divisor, and of `nullif(b, 0)` only `b`, in the type of the call: DuckDB reads `b` twice in
    /// that call, so the quotient itself is None where `b` is 0.
    fn divisor(&mut self, id: &IdRef, depth: usize) -> Option<Shape> {
        let Some([value, zero]) = nullif_zero(self.values, id) else {
            return self.expression(id, depth + 1);
        };
        let start = self.statement.code.len();
        let zero = self.expression(&zero, depth + 2)?;
        self.statement.code.truncate(start);
        let mut shape = self.expression(&value, depth + 2)?;
        let common = decimal_branches(&self.values.decimal_rules, [&shape, &zero]);
        self.converted(id, start, &mut shape, common, "CAST(");
        shape.nullable = true;
        Some(shape)
    }
    /// The type that each `Text` literal of one range or list takes from the others, as on
    /// PostgreSQL: that of the first `Date` or `Timestamp`, where it spells one.
    fn civil(&self, ids: &[&IdRef]) -> Vec<Option<&'static str>> {
        let operands: Vec<_> = (ids.iter())
            .map(|id| {
                let node = self.values.expression(id);
                let text = match node {
                    E::ProjectSQLLiteral(literal) => {
                        match &self.values.ast.get(literal.expression).value {
                            LiteralValue::Str(text) => Some(&**text),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                (node.value_type().resolved_type.name.as_str(), text)
            })
            .collect();
        civil_literals(&operands)
    }
    fn is_text(&self, id: &IdRef) -> bool {
        self.values.expression(id).value_type().resolved_type.name == "Text"
    }
    /// One side of a range or a list, as [`Self::compared`] writes it, where `civil` is the type
    /// that it takes as a literal: a `Date` beside a `Timestamp` is the midnight that begins it.
    fn civil_operand(
        &mut self,
        (id, civil): (&IdRef, Option<&str>),
        common: Option<&str>,
        depth: usize,
    ) -> Option<Shape> {
        let start = self.statement.code.len();
        let shape = self.compared(id, common, depth)?;
        let Some(tag) = civil else {
            return Some(shape);
        };
        let end = self.statement.code.len();
        let typed = self.typed(id, start..end, &Shape::new(tag, false))?;
        if (common, tag) != (Some("Timestamp"), "Date") {
            return Some(typed);
        }
        self.cast(id, start, "TIMESTAMP");
        Some(Shape::new("Timestamp", false))
    }
    /// A conditional's branch: a None, or a value.
    fn branch(&mut self, id: &IdRef, depth: usize) -> Option<Option<Shape>> {
        if null_literal(self.values, id) {
            self.wider = true;
            self.part(id, "literal", "literal", "NULL");
            return Some(None);
        }
        self.expression(id, depth + 1).map(Some)
    }
    /// Converts the value written from `start` on to `common`, the Decimal type of its branches:
    /// DuckDB's own common type drops decimal places past 38 digits.
    fn converted(
        &mut self,
        id: &IdRef,
        start: usize,
        shape: &mut Shape,
        common: Option<(i64, i64)>,
        cast: &str,
    ) {
        let Some(common) = common.filter(|common| shape.decimal != Some(*common)) else {
            return;
        };
        self.wider = true;
        let value = self.statement.code.split_off(start);
        self.syntax(id, cast);
        self.statement.code.extend(value);
        self.syntax(id, &format!(" AS DECIMAL{})", sql::_pair(&common)));
        let units = shape.units(common.1);
        let most = decimal_most(common.0);
        if let Some(cast) = self.statement.code.get_mut(start) {
            cast.narrowing = !holds(common.0, units);
        }
        *shape = Shape::new("Decimal", shape.nullable);
        shape.decimal = Some(common);
        // The input decides whether the cast can fail. Only values that fit reach a later sum.
        shape.units = units.and_then(|(low, high)| {
            let low = low.max(-most);
            let high = high.min(most);
            (low <= high).then_some((low, high))
        });
    }
    /// Writes a CAST to `target` around what is written from `start` on.
    fn cast(&mut self, id: &IdRef, start: usize, target: &str) {
        self.wider = true;
        let value = self.statement.code.split_off(start);
        self.syntax(id, "CAST(");
        self.statement.code.extend(value);
        self.syntax(id, &format!(" AS {target})"));
    }
    fn copy(&mut self, fragments: &[Fragment]) {
        for f in fragments {
            if !self.full() {
                self.statement.code.push(f.clone());
            }
        }
    }
    /// A calendar call. Only the first read of an operand holds the guards inside it.
    fn calendar(
        &mut self,
        id: &IdRef,
        name: &str,
        tag: &str,
        args: &[IdRef],
        unit: Option<&str>,
        depth: usize,
    ) -> Option<Shape> {
        let args: Vec<_> = args.iter().map(|arg| (arg, None)).collect();
        self.read_operands(id, &args, depth, |shapes, guard| {
            let form = sql::calendar_form(name, args.len(), tag, unit, guard)?;
            let tags: Vec<&str> = shapes.iter().map(|shape| shape.tag.as_str()).collect();
            if !calendar_types(name, tag, &tags, unit) {
                return None;
            }
            let mut out = Shape::new(tag, shapes.iter().any(|shape| shape.nullable));
            out.bounds = match name {
                // An Arrow date and an unguarded shift can leave the civil range.
                "year" | "iso_year" | "months_between" => {
                    Some((i64::from(i32::MIN), i64::from(i32::MAX)))
                }
                _ => calendar_range(name),
            };
            Some((form, out))
        })
    }
    /// Writes the form that `asked` gives for operands of these shapes. Under each guard but
    /// `Guard::Read` it reads the same operands more than once. An operand with a type may be a None,
    /// which takes that type.
    fn read_operands(
        &mut self,
        id: &IdRef,
        args: &[(&IdRef, Option<&str>)],
        depth: usize,
        asked: impl Fn(&[Shape], Guard) -> Option<(sql::CalendarForm, Shape)>,
    ) -> Option<Shape> {
        let (mut shapes, mut written) = (Vec::new(), Vec::new());
        for (operand, tag) in args {
            let start = self.statement.code.len();
            shapes.push(match tag {
                Some(tag) if null_literal(self.values, operand) => {
                    let (_, cast) = sql::CASTS.iter().find(|(name, _)| name == tag)?;
                    let null = format!("CAST(NULL AS {cast})");
                    self.part(operand, "literal", "literal", null);
                    Shape::new(tag, true)
                }
                // The text that spells the time of an `instant`.
                Some(tag @ "Timestamp") if self.is_text(operand) => {
                    self.civil_operand((operand, Some(tag)), None, depth)?
                }
                _ => self.expression(operand, depth + 1)?,
            });
            written.push(self.statement.code.split_off(start));
        }
        let guard = if self.unguarded {
            Guard::Read
        } else {
            Guard::Plain
        };
        let (mut form, out) = asked(&shapes, guard)?;
        let mut again = Vec::new();
        for (position, (operand, _)) in args.iter().enumerate() {
            let count = (form.reads.iter()).filter(|(_, at)| *at == position);
            again.push(
                if count.count() > 1
                    && !self.unguarded
                    && !null_literal(self.values, operand)
                    && !self.is_text(operand)
                {
                    let start = self.statement.code.len();
                    self.unguarded = true;
                    self.expression(operand, depth + 1)?;
                    self.unguarded = false;
                    self.statement.code.split_off(start)
                } else {
                    written.get(position)?.clone()
                },
            );
        }
        if written != again {
            let mut parts = written.iter().flatten();
            let known = !parts.any(|part| matches!(part.role, "column" | "relation"));
            let guard = if known { Guard::Known } else { Guard::Nested };
            form = asked(&shapes, guard)?.0;
        }
        self.write_form(id, &form, &written, &again)?;
        Some(out)
    }
    /// Writes `form`, whose first read of each operand is that of `written`, and a later one that
    /// of `again`.
    fn write_form(
        &mut self,
        id: &IdRef,
        form: &sql::CalendarForm,
        written: &[Vec<Fragment>],
        again: &[Vec<Fragment>],
    ) -> Option<()> {
        for (i, (text, position)) in form.reads.iter().enumerate() {
            self.syntax(id, text);
            let read_before = form.reads[..i].iter().any(|(_, at)| at == position);
            self.copy(if read_before { again } else { written }.get(*position)?);
        }
        // An outer call would take the parts out and fill the statement again.
        if self.full() {
            return None;
        }
        self.syntax(id, form.close.as_str());
        Some(())
    }
    /// `+`, `-`, `*` or `/` with a Duration, or `-` of two times, whose result is a `tag`.
    fn time_binary(
        &mut self,
        id: &IdRef,
        op: &str,
        tag: &str,
        operands: [&IdRef; 2],
        depth: usize,
    ) -> Option<Shape> {
        let values = self.values;
        // A None has the one type that gives this result.
        let types = operands.map(|operand| {
            let own = values.expression(operand).value_type();
            let null = null_literal(values, operand);
            ["Duration", "Timestamp", "Instant", "Date", "Int"]
                .into_iter()
                .filter(move |name| null || own.resolved_type.name == *name)
        });
        let [left, right] = types;
        let (left, right) = left
            .flat_map(|left| right.clone().map(move |right| (left, right)))
            .find(|(left, right)| arithmetic(op, left, right) == Some(tag))?;
        let [a, b] = operands;
        let (form, args) = match (op, left, right) {
            ("-", "Timestamp", "Timestamp") | ("-", "Instant", "Instant") => {
                (TimeForm::BetweenTimestamps, [a, b])
            }
            ("-", "Date", "Date") => (TimeForm::BetweenDates, [a, b]),
            ("+" | "-", "Duration", "Duration") => (TimeForm::Sum(op), [a, b]),
            ("*", "Duration", _) => (TimeForm::Product, [a, b]),
            ("*", _, "Duration") => (TimeForm::Product, [b, a]),
            ("/", "Duration", _) => {
                let zero = self.can_be_zero(b);
                (TimeForm::Quotient { zero }, [a, b])
            }
            ("+" | "-", "Timestamp", _) => (TimeForm::Moved(op), [a, b]),
            ("+" | "-", "Instant", _) => (TimeForm::MovedInstant(op), [a, b]),
            ("+" | "-", "Date", _) => (TimeForm::MovedDate(op), [a, b]),
            ("+", _, "Timestamp") => (TimeForm::Moved(op), [b, a]),
            ("+", _, "Instant") => (TimeForm::MovedInstant(op), [b, a]),
            ("+", _, "Date") => (TimeForm::MovedDate(op), [b, a]),
            _ => return None,
        };
        let types = if args == [a, b] {
            [left, right]
        } else {
            [right, left]
        };
        self.timed(
            id,
            form,
            tag,
            &[(args[0], types[0]), (args[1], types[1])],
            depth,
        )
    }
    /// A call that makes or reads a Duration or an Instant, or `date_bin`.
    fn time_call(
        &mut self,
        id: &IdRef,
        name: &str,
        tag: &str,
        args: &[IdRef],
        depth: usize,
    ) -> Option<Shape> {
        match (name, args) {
            ("total_seconds", [value]) => self.timed(
                id,
                TimeForm::TotalSeconds,
                tag,
                &[(value, "Duration")],
                depth,
            ),
            ("local", [value, _]) => {
                let form = self.conversion(name, args)?;
                self.timed(id, form, tag, &[(value, "Instant")], depth)
            }
            ("instant", [value, ..]) => {
                let form = self.conversion(name, args)?;
                // The text of a time may stand in a `let`, which writes no time.
                let text = Some(self.held(value)).filter(|held| self.is_text(held));
                let value = text.as_ref().unwrap_or(value);
                self.timed(id, form, tag, &[(value, "Timestamp")], depth)
            }
            ("date_bin", [width, value, origin @ ..]) => {
                let width = i64::try_from(self.width(width)?).ok()?;
                let start = match origin {
                    [] => LiteralValue::Str("2000-01-03 00:00:00".into()),
                    [origin] => match self.values.expression(&self.held(origin)).expression() {
                        Expr::LiteralExpr(id) => self.values.ast.get(id).value.clone(),
                        _ => return None,
                    },
                    _ => return None,
                };
                let start = match start {
                    LiteralValue::Str(text) => _temporal("Timestamp", &text)?,
                    start => start,
                };
                let PyValue::Datetime(start) = py_value(&start) else {
                    return None;
                };
                let (open, text, close) = sql::_literal(&PyValue::Datetime(start));
                let form = TimeForm::Bucket {
                    width,
                    first: MIN_TIMESTAMP_TICKS
                        + (civil_ticks(&start) - MIN_TIMESTAMP_TICKS).rem_euclid(width),
                    origin: &format!("{open}{text}{close}"),
                };
                self.timed(id, form, tag, &[(value, "Timestamp")], depth)
            }
            (_, [count]) => {
                let (_, unit) = DURATION_UNITS.iter().find(|(unit, _)| *unit == name)?;
                let form = TimeForm::Unit(i64::try_from(*unit).ok()?);
                self.timed(id, form, tag, &[(count, "Int")], depth)
            }
            _ => None,
        }
    }
    /// The form of a `local` or an `instant`, by its zone and its policy.
    fn conversion(&self, name: &str, args: &[IdRef]) -> Option<TimeForm<'static>> {
        let statics: Vec<_> = args.iter().map(|id| self.constant(id)).collect();
        if is_utc(statics.get(1)) {
            return Some(if name == "local" {
                TimeForm::Local
            } else {
                TimeForm::Instant
            });
        }
        let mut zoned = named_zone(name, &statics)?;
        let written = statics.first().and_then(written_time);
        zoned.fits = name == "instant" && written.is_some_and(|time| far_inside(&time));
        Some(TimeForm::Zoned(zoned))
    }
    /// The microseconds of a `date_bin` width: units of Int literals and sums of such.
    fn width(&self, id: &IdRef) -> Option<i128> {
        let id = self.held(id);
        match self.values.expression(&id) {
            E::ProjectSQLBinary(sum) => {
                (self.width(&sum.left)?).checked_add(self.width(&sum.right)?)
            }
            call => {
                let name = callee_name(call)?;
                let (_, unit) = DURATION_UNITS.iter().find(|(unit, _)| *unit == name)?;
                let (_, PyValue::Int(count)) =
                    self.constant(_operands(self.values.ast, call).first()?)?
                else {
                    return None;
                };
                let count: i128 = count.decimal_unlimited().parse().ok()?;
                count.checked_mul(*unit)
            }
        }
    }
    /// `asked` over operands of these types, which a None takes.
    fn timed(
        &mut self,
        id: &IdRef,
        asked: TimeForm<'_>,
        tag: &str,
        args: &[(&IdRef, &str)],
        depth: usize,
    ) -> Option<Shape> {
        self.wider = true;
        let operands: Vec<_> = args.iter().map(|(id, tag)| (*id, Some(*tag))).collect();
        self.read_operands(id, &operands, depth, |shapes, guard| {
            if !(shapes.iter().zip(args)).all(|(shape, (_, tag))| shape.tag == *tag) {
                return None;
            }
            let span = |most: i64| (-i128::from(most), i128::from(most));
            let products = |(low, high): (i128, i128), (a, b): (i128, i128)| {
                let ends = [low * a, low * b, high * a, high * b];
                ends.into_iter()
                    .fold((i128::MAX, i128::MIN), |(low, high), end| {
                        (low.min(end), high.max(end))
                    })
            };
            let ranges: Vec<_> = shapes.iter().map(Shape::range).collect();
            let range = match (asked, &ranges[..]) {
                (TimeForm::BetweenTimestamps, _) => {
                    Some(span(MAX_TIMESTAMP_TICKS - MIN_TIMESTAMP_TICKS))
                }
                (TimeForm::BetweenDates, _) => Some(span(DAYS * DAY)),
                (TimeForm::Sum("-"), [(a, b), (c, d)]) => Some((a - d, b - c)),
                (TimeForm::Sum(_), [(a, b), (c, d)]) => Some((a + c, b + d)),
                (TimeForm::Product, [a, b]) => Some(products(*a, *b)),
                (TimeForm::Quotient { .. }, [(a, b), (least, _)]) => {
                    let (a, b) = (0.min(*a), 0.max(*b));
                    // A divisor below 0 turns the sign.
                    let turned = if *least < 0 { (-b, -a) } else { (a, b) };
                    Some((a.min(turned.0), b.max(turned.1)))
                }
                (TimeForm::Unit(unit), [count]) => {
                    Some(products(*count, (unit.into(), unit.into())))
                }
                _ => None,
            };
            let (least, most) = span(LONGEST);
            let fits = range.is_some_and(|(low, high)| low >= least && high <= most);
            let mut out = Shape::new(tag, shapes.iter().any(|shape| shape.nullable));
            out.bounds = range.and_then(|(low, high)| {
                let within = |end: i128| i64::try_from(end.clamp(least, most)).ok();
                Some((within(low)?, within(high)?))
            });
            if asked == TimeForm::TotalSeconds {
                out.decimal = Some((18, 6));
            }
            Some((time_form(asked, fits, guard), out))
        })
    }
    /// Checks the range of the sum of Durations that is written from `start` on.
    fn duration_total(&mut self, id: &IdRef, start: usize) -> Option<()> {
        let sum = [self.statement.code.split_off(start)];
        self.write_form(
            id,
            &time_form(TimeForm::Total, false, Guard::Plain),
            &sum,
            &sum,
        )
    }
    /// The average of the Durations whose sum is written from `start` on: over the count of the
    /// same rows.
    fn duration_mean(&mut self, id: &IdRef, start: usize) -> Option<()> {
        let sum = self.statement.code.split_off(start);
        let mut count = sum.clone();
        count.first_mut()?.text = "count(".into();
        let parts = [sum, count];
        let form = time_form(TimeForm::Mean, true, Guard::Plain);
        self.write_form(id, &form, &parts, &parts)
    }
    /// DuckDB can extract repeated arithmetic, for example a division in
    /// a rounded product, from a later COALESCE argument. CASE keeps it
    /// inside the branch. Bind a long operand once as in `logical`.
    fn guarded_coalesce(&mut self, id: &IdRef, written: &[Vec<Fragment>]) -> Option<()> {
        let (last, earlier) = written.split_last()?;
        let mut remaining = written.iter().map(Vec::len).sum::<usize>();
        let subquery = written.iter().rposition(|value| {
            value
                .iter()
                .any(|part| part.kind == "syntax" && part.text.contains("SELECT "))
        });
        let mut ends = Vec::new();
        for (position, value) in earlier.iter().enumerate() {
            remaining -= value.len();
            if value.len() > remaining && subquery.is_none_or(|last| last <= position) {
                self.syntax(id, "list_transform([");
                self.copy(value);
                self.syntax(
                    id,
                    "], lambda \"g\": CASE WHEN \"g\" IS NOT NULL THEN \"g\" ELSE ",
                );
                ends.push(" END)[1]");
            } else {
                self.syntax(id, "CASE WHEN (");
                self.copy(value);
                self.syntax(id, ") IS NOT NULL THEN ");
                self.copy(value);
                self.syntax(id, " ELSE ");
                ends.push(" END");
            }
        }
        self.copy(last);
        for end in ends.into_iter().rev() {
            self.syntax(id, end);
        }
        Some(())
    }

    /// One call of the single-stage table over staged operands: the spellings of
    /// `DuckDBComputed::scalar_form` and the argument rules of `scalar_types`.
    fn call(
        &mut self,
        id: &IdRef,
        operator: &str,
        tag: &str,
        args: &[IdRef],
        depth: usize,
    ) -> Option<Shape> {
        self.wider = true;
        let values = self.values;
        let (mut operands, mut shapes, mut written) = (vec![], vec![], vec![]);
        for (position, arg) in args.iter().enumerate() {
            let start = self.statement.code.len();
            if null_literal(values, arg) {
                self.part(arg, "literal", "literal", sql::null_argument(operator));
                operands.push(Term::DuckDBLiteral(Arc::new(DuckDBLiteral {
                    value: PyValue::None,
                })));
                shapes.push(None);
            } else {
                let shape = self.expression(arg, depth + 1)?;
                // The table reads literal arguments, signed ones too, such as
                // substr's start or round's digits.
                operands.push(match values.constant(arg, &mut IndexMap::new(), None) {
                    Ok(Some((Constant::DuckDBLiteral(literal), _))) => Term::DuckDBLiteral(literal),
                    Ok(Some((Constant::DuckDBParameter(node), _)))
                        if fixed_argument(operator, position).is_some() =>
                    {
                        Term::DuckDBParameter(node)
                    }
                    _ => Term::DuckDBRead(Arc::new(DuckDBRead {
                        field: None,
                        function: None,
                        extra_fields: Vec::new(),
                    })),
                });
                shapes.push(Some(shape));
            }
            if let (Some((_, bounds)), E::ProjectSQLParameterRead(read)) =
                (fixed_argument(operator, position), values.expression(arg))
            {
                let count = (arg.clone(), (read.parameter.ordinal, bounds));
                // A call is written more than once, also to see whether it can fail.
                if !self.statement.counts.contains(&count) {
                    self.statement.counts.push(count);
                }
            }
            written.push(self.statement.code.split_off(start));
        }
        // DuckDB gives `nullif` the type of its first value: a None takes that of the second.
        if operator == "nullif"
            && let [None, Some(second)] = &shapes[..]
        {
            let digits = second.decimal.as_ref().map(sql::_pair).unwrap_or_default();
            let (_, cast) = sql::CASTS.iter().find(|(name, _)| *name == tag)?;
            let first = Shape {
                nullable: true,
                ..second.clone()
            };
            let start = self.statement.code.len();
            let null = format!("CAST(NULL AS {cast}{digits})");
            self.part(args.first()?, "literal", "literal", null);
            *written.first_mut()? = self.statement.code.split_off(start);
            *shapes.first_mut()? = Some(first);
        }
        if matches!(operator, "coalesce" | "nullif") {
            let common = decimal_branches(&values.decimal_rules, shapes.iter().flatten());
            for (i, (shape, value)) in shapes.iter_mut().zip(&mut written).enumerate() {
                if let Some(shape) = shape {
                    let start = self.statement.code.len();
                    self.statement.code.append(value);
                    // `nullif` only compares its second value: one that the common type cannot
                    // hold is another value, and the NULL of TRY_CAST keeps the first.
                    let whole = |digits: Option<(i64, i64)>| digits.map(|(p, s)| p - s);
                    let compared = operator == "nullif" && i == 1;
                    let cast = if compared && whole(shape.digits()) > whole(common) {
                        "TRY_CAST("
                    } else {
                        "CAST("
                    };
                    self.converted(id, start, shape, common, cast);
                    *value = self.statement.code.split_off(start);
                }
            }
        }
        if operator == "same_value"
            && let [Some(left), Some(right)] = &shapes[..]
            && let Some(scale) = apart(&values.decimal_rules, left, right)
        {
            for (shape, value) in shapes.iter_mut().flatten().zip(&mut written) {
                let start = self.statement.code.len();
                self.statement.code.append(value);
                let end = self.statement.code.len();
                self.split(id, &[(start..end, shape.clone())], scale);
                *value = self.statement.code.split_off(start);
                *shape = Shape::new("Decimal", shape.nullable);
                shape.decimal = Some((MAX_PRECISION, scale));
            }
        }
        let kinds: Vec<_> = (shapes.iter())
            .map(|shape| shape.as_ref().map(Shape::kind))
            .collect();
        let decimal = shapes.iter().flatten().find_map(|shape| shape.decimal);
        let nulls: Vec<_> = (shapes.iter())
            .map(|shape| shape.as_ref().is_none_or(|shape| shape.nullable))
            .collect();
        let node = DuckDBComputed {
            decimal_inputs: match (operator, kinds.first()) {
                ("round", Some(Some(FieldKind::Decimal(p, s)))) => vec![(*p, *s)],
                _ => Vec::new(),
            },
            digits: None,
            operator: operator.to_owned(),
            operands,
            tag: tag.to_owned(),
        }
        .typed(&values.decimal_rules);
        let (open, separator, close) = node.form()?;
        if !scalar_types(&node, &kinds) {
            return None;
        }
        if operator == "coalesce" && args.iter().skip(1).any(|arg| self.needs_guard(arg)) {
            self.guarded_coalesce(id, &written)?;
        } else {
            if !open.is_empty() {
                self.syntax(id, &open);
            }
            for (i, fragments) in written.iter().enumerate() {
                if i > 0 && !separator.is_empty() {
                    self.syntax(id, separator);
                }
                if operator == "lpad"
                    && i == 1
                    && let Some(first) = written.first()
                {
                    // SQL lpad shortens a longer value: pad to the greater length.
                    self.syntax(id, "CAST(greatest(length(");
                    self.copy(first);
                    self.syntax(id, "), ");
                    self.copy(fragments);
                    self.syntax(id, ") AS INTEGER)");
                } else {
                    self.copy(fragments);
                }
            }
            if !close.is_empty() {
                self.syntax(id, &close);
            }
        }
        // A `round` to more places than its value has can pass 38 digits, and a row can hold a pattern
        // that DuckDB cannot read.
        let fallible = match (operator, &shapes[..], &node.operands[..]) {
            ("round", [Some(value), ..], _) => {
                (node.rounded_decimal()).is_some_and(|(precision, scale)| {
                    value.decimal.is_some_and(|(_, own)| own < scale)
                        && !holds(precision, value.units(scale))
                })
            }
            ("matches" | "like" | "not like", _, [_, Term::DuckDBRead(_)]) => {
                !matches!(values.expression(&args[1]), E::ProjectSQLParameterRead(_))
            }
            _ => false,
        };
        if let Some(part) = self.statement.code.last_mut().filter(|_| fallible) {
            part.fallible = true;
        }
        let nullable = match operator {
            "same_value" | "now" => false,
            "nullif" => true,
            "coalesce" => nulls.iter().all(|n| *n),
            _ => nulls.iter().any(|n| *n),
        };
        let mut out = Shape::new(tag, nullable);
        if tag == "Decimal" {
            out.decimal = node.rounded_decimal().or(decimal);
            out.units = match operator {
                "coalesce" => hull(shapes.iter().flatten()),
                "nullif" => shapes.first()?.as_ref().and_then(|value| value.units),
                _ => None,
            };
        }
        if operator == "sign" {
            out.bounds = Some((-1, 1));
        }
        Some(out)
    }
    /// Decimal `+`, `-` and `*` as one stage writes them: a result past the 38 digits of its
    /// type fails.
    fn exact(
        &mut self,
        id: &IdRef,
        op: &str,
        start: usize,
        middle: usize,
        l: &Shape,
        r: &Shape,
    ) -> Option<Shape> {
        self.wider = true;
        let inputs = [l.digits()?, r.digits()?];
        if l.tag != "Decimal" && r.tag != "Decimal" {
            return None;
        }
        let operator = op.trim();
        let Some(result) = (self.values.decimal_rules.arithmetic)(operator, inputs) else {
            return matches!(operator, "+" | "-" | "*")
                .then(|| self.past_limit(Some(id), SCALE_LIMIT))
                .flatten();
        };
        let literals = [l, r].map(|shape| shape.written.is_some());
        let [open, between, close] = sql::decimal_operation(op.trim(), inputs, literals, result);
        self.statement.code.get_mut(start)?.text = open.into();
        self.statement.code.get_mut(middle)?.text = between.into();
        self.syntax(id, &close);
        let mut out = Shape::new("Decimal", l.nullable || r.nullable);
        out.decimal = Some(result);
        // A value outside the result's digits fails.
        out.units = computed_units(op.trim(), l, r, result.1);
        let fits = holds(result.0, out.units);
        let part = self.statement.code.get_mut(middle)?;
        if operator == "*" {
            part.exact_product = fits;
        } else {
            part.fallible = !fits;
        }
        Some(out)
    }
    /// Leave out the cast of a Decimal product, these fragments, to its own type. DuckDB gives it
    /// more digits than that, so the cast changes no value and what reads one does not need it.
    fn uncast(&mut self, id: &IdRef, product: std::ops::Range<usize>) {
        if let E::ProjectSQLBinary(b) = self.values.expression(id)
            && self.values.ast.get(b.expression).operator.as_str() == "*"
            && let Some([open, .., close]) = self.statement.code.get_mut(product)
            && open.text.starts_with("CAST(")
            && let Some(cast) = close.text.rfind(" AS DECIMAL(")
        {
            open.text = format!("({}", &open.text[5..]).into();
            close.text = format!("{})", &close.text[..cast]).into();
        }
    }
    /// The end of an `EXISTS` whose relation has its name and its condition from `start` on. DuckDB
    /// reads one row of a relation that reads no outer row, by a LIMIT of its own.
    fn exists_end(&mut self, id: &IdRef, start: usize) {
        let code = self.statement.code.get(start..).unwrap_or_default();
        let named = |name: &str| {
            (code.iter()).any(|f| f.text.strip_prefix(" AS ") == Some(&format!("{name} WHERE ")))
        };
        // The name of the row stands before the column, in its text or as a fragment of its own.
        let outer = code.windows(2).any(|read| match read {
            [before, column] if column.role == "column" => (column.text.split_once(".\""))
                .map(|(name, _)| name)
                .or_else(|| before.text.strip_suffix('.'))
                .is_some_and(|name| !named(name)),
            _ => false,
        });
        if self.miscounted && !outer {
            self.syntax(id, " LIMIT 1");
            self.syntax(id, sql::NO_BOUND);
        }
        self.syntax(id, ")");
    }
    /// Write the argument of a sum, from `start` on, as a value of which DuckDB knows no bounds, so
    /// that it knows none of the sum (`sql::NO_BOUND`).
    fn unbounded(&mut self, id: &IdRef, start: usize) {
        let value = self.statement.code.split_off(start);
        for (text, part) in sql::UNBOUNDED.iter().zip([&value[..], &value[..], &[]]) {
            self.syntax(id, text);
            self.copy(part);
        }
    }
    /// What one value is to the search for the quotient that a `round` takes.
    fn decimal_part(&self, id: &IdRef) -> Part<IdRef> {
        let ast = self.values.ast;
        let expression = self.values.expression(id);
        if expression.value_type().resolved_type.name != "Decimal" {
            return Part::Whole;
        }
        if let Some(port) = expression.port() {
            let carried = self
                .slot(port)
                .is_some_and(|(_, slot)| slot.shape.mean.is_some());
            return if carried {
                Part::Average(id.clone())
            } else {
                Part::Whole
            };
        }
        match expression {
            E::ProjectSQLBinary(b) => {
                let (left, right) = (b.left.clone(), b.right.clone());
                match ast.get(b.expression).operator.as_str() {
                    "/" => Part::Quotient(left, right),
                    "*" => Part::Times(left, right),
                    "+" => Part::Plus(left, right),
                    "-" => Part::Minus(left, right),
                    _ => Part::Of(vec![left, right]),
                }
            }
            E::ProjectSQLUnary(u) if ast.get(u.expression).operator == "-" => {
                Part::Negated(u.operand.clone())
            }
            E::ProjectSQLUnary(u) => Part::Signed(u.operand.clone()),
            E::ProjectSQLConditional(c) => {
                Part::Of(vec![c.when_true.clone(), c.when_false.clone()])
            }
            E::ProjectSQLCast(c) => Part::Of(vec![c.value.clone()]),
            E::ProjectSQLScalarCall(c) if c.callee_symbol.name != "round" => {
                Part::Of(c.arguments.clone())
            }
            _ => Part::Whole,
        }
    }
    /// The value of the `let` name that `id` reads, through each further name; else `id` itself.
    fn held(&self, id: &IdRef) -> IdRef {
        let values = self.values;
        let mut port = values.expression(id).port();
        while let Some(read) = port {
            if let Some(value) = values
                .plan
                .let_values
                .iter()
                .find(|value| value.port == *read)
            {
                return self.held(&value.expression);
            }
            port = values.carried.get(read);
        }
        id.clone()
    }
    /// The type and value of an Int, Decimal or Text literal, or of a `let` name that holds one.
    fn constant(&self, id: &IdRef) -> StaticValue {
        match self
            .values
            .constant(&self.held(id), &mut IndexMap::new(), None)
        {
            Ok(Some((Constant::DuckDBLiteral(literal), kind))) => {
                let tag = match (kind, &literal.value) {
                    (FieldKind::Decimal(..), PyValue::Decimal(_)) => "Decimal".to_owned(),
                    (FieldKind::Name(tag), PyValue::Int(_) | PyValue::Str(_)) => tag,
                    _ => return None,
                };
                Some((tag, literal.value.clone()))
            }
            _ => None,
        }
    }
    /// Whether a divisor can be zero: a literal and `nullif(b, 0)` show that it is not.
    fn can_be_zero(&self, id: &IdRef) -> bool {
        !nonzero(&self.constant(id)) && nullif_zero(self.values, id).is_none()
    }
    /// One value of a Decimal recipe, taken out of the statement; `divides` says that it is the
    /// divisor.
    fn leaf(
        &mut self,
        id: &IdRef,
        divides: bool,
        depth: usize,
        written: &mut Vec<(Vec<Fragment>, Shape)>,
    ) -> Option<Leaf> {
        let start = self.statement.code.len();
        let shape = if divides {
            self.divisor(id, depth)?
        } else {
            self.expression(id, depth + 1)?
        };
        let leaf = Leaf {
            sql: leaf_mark(written.len())?.to_string(),
            digits: sql::digits(shape.digits()?),
            int: shape.tag == "Int",
            nullable: shape.nullable,
        };
        written.push((self.statement.code.split_off(start), shape));
        Some(leaf)
    }
    /// A recipe with its values at their marks, as a Decimal of its own type.
    fn recipe(
        &mut self,
        id: &IdRef,
        recipe: &str,
        digits: DecimalType,
        written: &[(Vec<Fragment>, Shape)],
    ) -> Option<Shape> {
        self.wider = true;
        let digits = sql::pair(digits);
        self.syntax(id, "CAST(");
        for (text, value) in recipe_parts(recipe) {
            if !text.is_empty() {
                self.syntax(id, text);
            }
            if let Some(value) = value {
                self.copy(&written.get(value)?.0);
            }
        }
        self.syntax(id, &format!(" AS DECIMAL{})", sql::_pair(&digits)));
        let mut out = Shape::new("Decimal", written.iter().any(|(_, value)| value.nullable));
        out.decimal = Some(digits);
        Some(out)
    }
    /// One exact fraction rounded once, or for no `rounding` where a quotient's own type is.
    fn rounded(
        &mut self,
        id: &IdRef,
        fraction: &Fraction<IdRef>,
        rounding: Option<(i64, Rounding)>,
        depth: usize,
    ) -> Option<Shape> {
        let mut written = Vec::new();
        // An average stands first among the values.
        if let Core::Average(value) = &fraction.core {
            let port = self.values.expression(value).port()?.clone();
            let start = self.statement.code.len();
            let averaged = self.read(&port, value)?.mean?;
            let [sum, count] = self.carried_parts(value, start);
            let mut total = Shape::new("Decimal", true);
            total.decimal = Some(averaged);
            written = vec![(sum, total), (count, Shape::new("Int", false))];
        }
        let total = _totals(written.first().and_then(|(_, sum)| sum.decimal));
        let quotient = matches!(fraction.core, Core::Quotient(..));
        let recipe = Recipe::of(
            fraction,
            |value| {
                // The divisor comes second.
                let divides = quotient && written.len() == 1;
                self.leaf(value, divides, depth, &mut written).ok_or(())
            },
            |_| total.ok_or(()),
        );
        let mut recipe = recipe.ok()?;
        let mut none = false;
        if let Core::Quotient(_, divisor) = &fraction.core {
            recipe.guarded = self.can_be_zero(divisor);
            none = nullif_zero(self.values, divisor).is_some();
        }
        // The count of an average is no value of the fraction.
        let averages = matches!(fraction.core, Core::Average(_));
        let shapes = written
            .iter()
            .enumerate()
            .filter(|(at, _)| !averages || *at != 1);
        let mut digits = shapes.map(|(_, (_, shape))| shape.digits());
        let fraction = fraction.read(|_| digits.next().flatten().map(sql::digits).ok_or(()));
        let fraction = fraction.ok()?;
        let (places, rounding) =
            rounding.unwrap_or((default_places(&fraction.core), Rounding::HalfAwayFromZero));
        let Ok(computed) = fraction.at(places, rounding) else {
            return self.past_limit(Some(id), SCALE_LIMIT);
        };
        if !decimal_recipes::duckdb_fits(&fraction, places, rounding) {
            return self.past_limit(Some(id), DIGITS_LIMIT);
        }
        let digits = computed.digits;
        let recipe = recipe.rounded(Engine::DuckDb, places, rounding);
        self.recipe(id, &none_at_zero(recipe, none)?, digits, &written)
    }
    /// The `sum(` written from `start` on, as in `decimal_total`, and the count of the rows that
    /// it adds up.
    fn summed_parts(
        &mut self,
        id: &IdRef,
        role: &'static str,
        start: usize,
        close: usize,
        sum: sql::DecimalSum,
    ) -> Option<[Vec<Fragment>; 2]> {
        let mut count = self.statement.code.get(start..)?.to_vec();
        count.first_mut()?.text = "count(".into();
        // The recipe takes DuckDB's own total in the type that DuckDB gives it.
        if sum.form != sql::SumForm::Own {
            self.decimal_total(id, role, start, close, sum);
        }
        Some([self.statement.code.split_off(start), count])
    }
    /// The sum and the count in the column that is written from `start` on.
    fn carried_parts(&mut self, id: &IdRef, start: usize) -> [Vec<Fragment>; 2] {
        let column = self.statement.code.split_off(start);
        ["s", "n"].map(|part| {
            self.copy(&column);
            self.syntax(id, &format!(".{part}"));
            self.statement.code.split_off(start)
        })
    }
    /// The average of a Decimal of `value` digits over its sum and its count.
    fn decimal_mean(
        &mut self,
        id: &IdRef,
        [sum, count]: [Vec<Fragment>; 2],
        value: (i64, i64),
    ) -> Option<Shape> {
        let core = Core::Average(sql::digits(value));
        let [dividend, divisor] = _totals(Some(value))?;
        let recipe = Recipe {
            dividend,
            divisor: Some(divisor),
            steps: Vec::new(),
            // The count is zero only where the sum is NULL.
            guarded: false,
            counts: false,
        };
        let places = default_places(&core);
        let recipe = recipe.rounded(Engine::DuckDb, places, Rounding::HalfAwayFromZero);
        let Ok(mean) = decimal_quotients::unrounded(core) else {
            return self.past_limit(None, SCALE_LIMIT);
        };
        let digits = mean.digits;
        let written = [
            (sum, Shape::new("Decimal", true)),
            (count, Shape::new("Int", false)),
        ];
        self.recipe(id, &recipe, digits, &written)
    }
    /// The exact remainder of a Decimal division.
    fn remainder(
        &mut self,
        id: &IdRef,
        dividend: &IdRef,
        divisor: &IdRef,
        depth: usize,
    ) -> Option<Shape> {
        let mut written = Vec::new();
        let left = self.leaf(dividend, false, depth, &mut written)?;
        let right = self.leaf(divisor, true, depth, &mut written)?;
        let digits = decimal_quotients::remainder(left.digits, right.digits)
            .ok()?
            .digits;
        let zero = self.can_be_zero(divisor);
        let recipe = decimal_recipes::remainder(Engine::DuckDb, &left, &right, digits, zero);
        let none = nullif_zero(self.values, divisor).is_some();
        self.recipe(id, &none_at_zero(recipe, none)?, digits, &written)
    }
    /// Float `+`, `-`, `*` and `/` with the checks of one stage, so that a result outside
    /// binary64, a product or quotient of non-zero values that rounds to 0 and a zero
    /// divisor fail the statement where PostgreSQL's float8 operators fail it. `left` is where the
    /// first operand stands, and `none` says that a quotient is None at a zero divisor instead.
    fn float(
        &mut self,
        id: &IdRef,
        op: &str,
        left: Range<usize>,
        none: bool,
        nullable: bool,
    ) -> Option<Shape> {
        if !matches!(op, " + " | " - " | " * " | " / ") {
            return None;
        }
        self.wider = true;
        self.syntax(id, ")");
        let value = self.statement.code.split_off(left.start);
        let split = left.len();
        let left = value.get(1..split)?.to_vec();
        let right = value.get(split + 1..value.len() - 1)?.to_vec();
        let error = |text: &str| format!(" THEN error({})", sql::_text(text));
        if op == " / " {
            self.syntax(id, "CASE WHEN ");
            self.copy(&right);
            if none {
                self.syntax(id, " = 0 THEN NULL WHEN isinf(");
            } else {
                self.syntax(id, " = 0 AND ");
                self.copy(&left);
                self.syntax(
                    id,
                    &format!(" IS NOT NULL{} WHEN isinf(", error(sql::FLOAT_ZERO_DIVISOR)),
                );
            }
        } else {
            self.syntax(id, "CASE WHEN isinf(");
        }
        self.copy(&value);
        self.syntax(id, &format!("){}", error(sql::FLOAT_OVERFLOW)));
        if matches!(op, " * " | " / ") {
            self.syntax(id, " WHEN ");
            self.copy(&value);
            self.syntax(id, " = 0 AND ");
            self.copy(&left);
            if op == " * " {
                self.syntax(id, " <> 0 AND ");
                self.copy(&right);
                self.syntax(id, &format!(" <> 0{}", error(sql::FLOAT_UNDERFLOW)));
            } else {
                self.syntax(
                    id,
                    &format!(" <> 0{}", error(sql::FLOAT_QUOTIENT_UNDERFLOW)),
                );
            }
        }
        self.syntax(id, " ELSE ");
        self.copy(&value);
        self.syntax(id, " END");
        Some(Shape::new("Float", nullable))
    }
    fn window(&mut self, w: &ProjectSQLWindow, from: &IdRef) -> Option<Shape> {
        let values = self.values;
        let plan = &values.plan;
        let ast = values.ast;
        let id = &w.r#ref;
        let policy = plan
            .window_policies
            .iter()
            .find(|p| p.r#ref == w.policy && p.window == *id)?;
        if frames::unsupported_modifier(policy.modifiers.as_deref()).is_some() {
            return None;
        }
        let name = w.function.name.as_str();
        // A lag or lead over a computed column may be null only where one of its operands is.
        let mut value_type = (*w.value_type).clone();
        let by_operands = value_type.nullability == EffectiveNullability::Unknown;
        if by_operands {
            value_type.nullability = EffectiveNullability::NonNull;
        }
        let (tag, nullable) = _logical(&value_type)?;
        if !computed_type(&tag) {
            return None;
        }
        let mut result = Shape::new(&tag, nullable);
        let mut sum = None;
        let mut value_shape: Option<Shape> = None;
        let mut order = Vec::new();
        let mut partition = Vec::new();
        let single = matches!(name, "rank" | "dense_rank" | "row_number" | "ntile");
        if single {
            result.bounds = Some((1, i64::MAX));
        } else if name == "count" {
            result.bounds = Some((0, i64::MAX));
        } else if !matches!(
            name,
            "lag"
                | "lead"
                | "first_value"
                | "last_value"
                | "nth_value"
                | "percent_rank"
                | "cume_dist"
                | "sum"
                | "avg"
                | "min"
                | "max"
        ) {
            return None;
        }
        use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as F;
        let resolved = match &policy.specification.frame {
            F::ValidatedFrame(f) => &f.resolved,
            F::ValidatedFrameNotApplicable(f) => &f.resolved,
        };
        // DuckDB 2.0.1 computes the end of a RANGE frame from UNBOUNDED PRECEDING to n PRECEDING
        // from memory that it never wrote. In the opposite order the same rows run from
        // n FOLLOWING to UNBOUNDED FOLLOWING. nth_value counts from the first row, so it keeps the
        // order and starts 2^64 - 1 PRECEDING: no two signed 64-bit keys are farther apart.
        let kinds = [resolved.start, resolved.end].map(|b| b.map(|b| ast.get(b).kind.value()));
        let misread = resolved.unit.is_some_and(|unit| unit.value() == "range")
            && kinds == [Some("unbounded_preceding"), Some("offset_preceding")];
        let reversed = misread && name != "nth_value";
        let whole = self.statement.code.len();
        let guard = self.finite_start(id, tag == "Float" && matches!(name, "avg" | "sum"));
        let int_sum = tag == "Int" && name == "sum";
        if int_sum {
            self.syntax(id, "CAST(");
        }
        let start = self.statement.code.len();
        let mut averaged = None;
        let decimal_mean = name == "avg" && tag == "Decimal";
        let float_mean = name == "avg" && tag == "Float";
        let called = match name {
            "avg" if !float_mean => "sum",
            "first_value" if reversed => "last_value",
            "last_value" if reversed => "first_value",
            _ => name,
        };
        self.part(id, "syntax", "window_function", format!("{called}("));
        if name == "count" && w.arguments.is_empty() {
            self.syntax(id, "*");
        }
        let uses = &plan.window_uses;
        for (i, key) in w.arguments.iter().enumerate() {
            let a = plan
                .window_arguments
                .iter()
                .find(|a| a.r#ref == *key && a.window == *id)?;
            self.comma(key, i);
            if float_mean {
                self.syntax(key, "CAST(");
            }
            let shape = if let Some(p) = &a.parameter {
                if matches!(a.role.value(), "value" | "default") {
                    self.parameter(key, p)?
                } else {
                    let least = i64::from(matches!(name, "ntile" | "nth_value"));
                    self.count(key, p, (least, i64::MAX))?
                }
            } else if let Some(r) = &a.r#use {
                let u = uses.iter().find(|u| u.r#ref == *r && u.window == *id)?;
                self.read(u.input.as_ref()?, r)?
            } else if matches!(a.expression,Expr::LiteralExpr(l) if matches!(ast.get(l).value,LiteralValue::None))
            {
                if a.role.value() != "default" {
                    return None;
                }
                self.part(key, "literal", "literal", "NULL");
                value_shape.clone()?
            } else {
                let tag = value_shape.as_ref().map_or("", |value| value.tag.as_str());
                let tag = if a.role.value() == "default" { tag } else { "" };
                self.literal(key, a.expression, tag)?
            };
            if data_column(&shape.tag) && (name, shape.tag.as_str()) != ("count", "UUID") {
                return None;
            }
            result.nullable |= by_operands && shape.nullable;
            if float_mean {
                if !matches!(shape.tag.as_str(), "Int" | "Float") {
                    return None;
                }
                self.syntax(key, " AS DOUBLE)");
            }
            if a.role.value() == "value" {
                value_shape = Some(shape);
            } else if a.role.value() == "default" && !shape.compatible(value_shape.as_ref()?) {
                return None;
            }
        }
        if let Some(value) = value_shape {
            result.source = value.source;
            if matches!(name, "sum" | "avg") && tag == "Decimal" {
                // Where no bound or exclusion leaves rows out, the frame of a partition's first
                // or last row holds the whole partition, and DuckDB adds no part with more rows.
                let whole = match kinds {
                    [Some("unbounded_preceding"), end] => end != Some("offset_preceding"),
                    [start, Some("unbounded_following")] => start != Some("offset_following"),
                    _ => resolved.unit.is_none(),
                };
                let excluded = resolved.exclusion.and_then(frames::EXCLUSION_SPELLING);
                let total = self.decimal_sum(&value, from, !whole || excluded.is_some())?;
                if decimal_mean {
                    averaged = Some((value.decimal?, total.0));
                } else {
                    sum = Some(total);
                }
            } else if !float_mean && name != "count" {
                if tag != value.tag {
                    return None;
                }
                result.decimal = value.decimal;
                // A navigation default can fall outside the field's domain.
                if !matches!(name, "sum" | "lag" | "lead") {
                    result.bounds = value.bounds;
                    result.units = value.units;
                    result.source_domain = value.source_domain;
                }
            }
        }
        // DuckDB gives a sum over a window no bounds, and adds 128 bits always with a check.
        let own = |sum: sql::DecimalSum| sum.form == sql::SumForm::Own;
        let small = sum.map(|(sum, _)| sum).or(averaged.map(|(_, sum)| sum));
        if self.miscounted && called == "sum" && tag != "Float" && small.is_none_or(own) {
            self.unbounded(id, start + 1);
        }
        let close = self.statement.code.len();
        self.syntax(id, ") OVER (");
        for u in uses.iter().filter(|u| u.window == *id) {
            match u.role {
                Role::WindowOrder => order.push(u),
                Role::WindowPartition => partition.push(u),
                _ => {}
            }
        }
        if partition.len() != policy.partitions.len() || order.len() != policy.orders.len() {
            return None;
        }
        let whole_frame = [Some("unbounded_preceding"), Some("unbounded_following")];
        if matches!(name, "count" | "sum" | "avg" | "min" | "max")
            && !partition.is_empty()
            && (order.is_empty() || kinds == whole_frame)
            && (resolved.exclusion.and_then(frames::EXCLUSION_SPELLING)).is_none()
        {
            self.regroups = true;
        }
        for (i, u) in partition.iter().enumerate() {
            if i == 0 {
                self.syntax(id, "PARTITION BY ");
            } else {
                self.syntax(id, ", ");
            }
            if unordered(&self.read(u.input.as_ref()?, &u.r#ref)?.tag) {
                return None;
            }
        }
        for (i, u) in order.iter().enumerate() {
            if i == 0 {
                self.syntax(
                    id,
                    if partition.is_empty() {
                        "ORDER BY "
                    } else {
                        " ORDER BY "
                    },
                );
            } else {
                self.syntax(id, ", ");
            }
            if unordered(&self.read(u.input.as_ref()?, &u.r#ref)?.tag) {
                return None;
            }
            let key = policy.orders.get(u.role_position as usize)?;
            let desc = key.effective_direction == "desc";
            let nulls_first = ast.get(key.order_item).null_order().is_first();
            self.part(
                &u.r#ref,
                "syntax",
                "order_direction",
                sql::sort_order(desc != reversed, nulls_first != reversed),
            );
        }
        if let Some(unit) = resolved.unit {
            let unit = frames::UNIT_SPELLING
                .iter()
                .find(|(key, _)| *key == unit.value())?
                .1;
            if !partition.is_empty() || !order.is_empty() {
                self.syntax(id, " ");
            }
            self.part(
                &policy.r#ref,
                "syntax",
                "window_frame",
                format!("{unit} BETWEEN "),
            );
            let mut reads = policy.frame_parameters.iter();
            let mut bounds = [resolved.start?, resolved.end?];
            if reversed {
                bounds.reverse();
            }
            for (i, b) in bounds.into_iter().enumerate() {
                if i > 0 {
                    self.syntax(&policy.r#ref, " AND ");
                }
                let b = ast.get(b);
                let kind = b.kind.value();
                if let Some((_, s)) = frames::BOUND_SPELLING.iter().find(|(k, _)| *k == kind) {
                    let s = if reversed {
                        "UNBOUNDED FOLLOWING"
                    } else if misread {
                        "18446744073709551615 PRECEDING"
                    } else {
                        s
                    };
                    self.syntax(&policy.r#ref, s);
                } else {
                    let suffix = frames::OFFSET_BOUNDS.iter().find(|(k, _)| *k == kind)?.1;
                    let suffix = if reversed { "FOLLOWING" } else { suffix };
                    let offset = match b.offset? {
                        Expr::LiteralExpr(l) => {
                            let LiteralValue::Int(n) = &ast.get(l).value else {
                                return None;
                            };
                            let n = n.decimal_unlimited().parse::<i64>().ok()?;
                            if n < 0 {
                                return None;
                            }
                            Ok(n)
                        }
                        Expr::ParameterRefExpr(_) => Err(&reads.next()?.parameter),
                        _ => return None,
                    };
                    let mut most = i64::MAX;
                    if unit == "RANGE" {
                        // As on the other project targets, prove every offset
                        // against a single signed ordering domain.
                        let [key] = order.as_slice() else {
                            return None;
                        };
                        let input = self.slot(key.input.as_ref()?)?.1.shape;
                        if input.tag != "Int" {
                            return None;
                        }
                        let (low, high) = input.bounds?;
                        let desc = policy.orders.first()?.effective_direction == "desc";
                        most = if (kind == "offset_preceding") != desc {
                            low.checked_sub(i64::MIN).unwrap_or(most)
                        } else {
                            i64::MAX.checked_sub(high).unwrap_or(most)
                        };
                        if offset.as_ref().copied().unwrap_or(1) > most {
                            return None;
                        }
                    }
                    match offset {
                        Ok(n) => {
                            self.part(&policy.r#ref, "literal", "window_offset", n.to_string());
                        }
                        Err(parameter) => {
                            self.count(&policy.r#ref, parameter, (0, most))?;
                        }
                    }
                    self.syntax(&policy.r#ref, &format!(" {suffix}"));
                }
            }
            if let Some(exclusion) = resolved.exclusion.and_then(frames::EXCLUSION_SPELLING) {
                self.syntax(&policy.r#ref, &format!(" {exclusion}"));
            }
        }
        self.syntax(id, if int_sum { ") AS BIGINT)" } else { ")" });
        if let Some((value, sum)) = averaged {
            let parts = self.summed_parts(id, "window_function", start, close, sum)?;
            let mut mean = self.decimal_mean(id, parts, value)?;
            mean.source = result.source;
            return Some(mean);
        }
        if let Some((sum, units)) = sum {
            self.decimal_total(id, "window_function", start, close, sum);
            result.decimal = Some((sum.precision, sum.scale));
            result.units = units;
        }
        match name {
            "sum" if tag == "Duration" => self.duration_total(id, start)?,
            "avg" if tag == "Duration" => self.duration_mean(id, start)?,
            _ => {}
        }
        self.finite_end(id, guard);
        if name == "sum" && window_sum_or_zero(ast, plan, w) {
            self.or_zero(id, whole, &result);
        }
        if matches!(name, "min" | "max") {
            self.one_zero(id, &result);
        }
        Some(result)
    }
    /// Make the sum written from `start` on give 0 where it finds nothing to add.
    fn or_zero(&mut self, id: &IdRef, start: usize, sum: &Shape) {
        let written = self.statement.code.split_off(start);
        self.syntax(id, "coalesce(");
        self.statement.code.extend(written);
        self.syntax(id, &sql::zero_close(&sum.tag, sum.decimal));
    }
    fn cte(&mut self, id: &IdRef, name: &str, joined: Vec<String>) {
        let separator = if !self.ctes.is_empty() {
            ", "
        } else if self
            .values
            .plan
            .set_bodies
            .iter()
            .any(|body| body.kind == pietto_ast::ast_nodes::SetOperationKind::RecursiveUnion)
        {
            "WITH RECURSIVE "
        } else {
            "WITH "
        };
        self.syntax(id, separator);
        self.part(id, "identifier", "relation", name);
        let at = self.statement.code.len();
        self.ctes.push((name.into(), at, joined));
        self.syntax(id, " AS MATERIALIZED (");
    }
    /// The CTEs of the statement and then the SELECT that reads them.
    fn stages(&self) -> Vec<Stage<'_>> {
        let mut stages = Vec::new();
        let mut end = 0;
        let ctes = (self.ctes.iter()).map(|(name, at, _)| (name.as_str(), Some(*at)));
        for (name, at) in ctes.chain([("", None)]) {
            let (mut depth, own) = (0, usize::from(at.is_some()));
            let start = at.unwrap_or(end);
            let body = self.statement.code.iter().skip(start).map(|f| {
                if f.kind == "syntax" {
                    depth += f.text.matches('(').count();
                    depth = depth.saturating_sub(f.text.matches(')').count());
                }
                (depth, f)
            });
            let body: Vec<_> = body.take_while(|(depth, _)| *depth >= own).collect();
            end = start + body.len();
            let is_set = body.iter().any(|(_, f)| f.role == "set_operation");
            let (mut values, mut rest) = (Vec::new(), Vec::new());
            let mut again = false;
            for (depth, f) in body {
                // The second read of a summed value (`unbounded`) is the first one again.
                if std::mem::replace(&mut again, *f.text == *sql::UNBOUNDED[1]) {
                    continue;
                }
                // No condition reads the keys of an ORDER BY, and none of them reads a relation.
                if f.role == "order_by" && depth == own {
                    break;
                }
                if f.role == "label" && (is_set || depth == own) {
                    values.push((&*f.text, std::mem::take(&mut rest)));
                } else {
                    rest.push(f);
                }
            }
            stages.push(Stage {
                name,
                values,
                rest,
                is_set,
            });
        }
        stages
    }
    /// Adds to `stored` the CTEs that a condition, or an aggregate above a JOIN, reads by values
    /// which would hold more than `INLINED_READS` columns with the stages below it written out.
    /// DuckDB pushes a condition down through each stage that it inlines, and a part of the
    /// aggregate down to the lowest JOIN with what the JOINs on its way compare, and writes the
    /// stage's value for each read of it, so a chain of stages that each read the value before
    /// twice doubles it at each. It tests what a JOIN compares by each condition on the other
    /// side, wherever in the statement that stands, and joins the relation that a value reads. A
    /// collected list is an aggregate of what it holds and is sorted by.
    fn store_deep(&self, stored: &mut HashSet<usize>) {
        let stages = self.stages();
        // Where JOINs only compare a column of the one side to one of the other, and nothing else
        // tests a row, it has no condition to push down.
        let filtered = stages.iter().any(|Stage { rest, .. }| {
            let has = |text| (rest.iter()).any(|f| f.kind == "syntax" && f.text.contains(text));
            let columns = rest.iter().filter(|f| f.role == "column").count();
            let compared = rest.windows(3).filter(|test| match test {
                [one, test, other] => {
                    let side = |f: &Fragment| f.text.starts_with("\"l\".");
                    one.role == "column"
                        && other.role == "column"
                        && side(one) != side(other)
                        && COMPARISONS.contains(&test.text.trim())
                }
                _ => false,
            });
            has(" WHERE ") || has(" ON ") && 2 * compared.count() < columns
        });
        // The stage of each column, and how many columns its value reads in full and above the
        // lowest JOIN.
        let mut held: HashMap<&str, (usize, [usize; 2])> = HashMap::new();
        // The stages that hold a JOIN, or another read of a relation, once inlined, with the
        // columns that it compares.
        let mut joined: HashMap<&str, (usize, Vec<&Fragment>)> = HashMap::new();
        for (stage, this) in stages.iter().enumerate() {
            let values = || this.values.iter().flat_map(|(_, value)| value);
            let body = || values().chain(&this.rest);
            // DuckDB pushes no part of an aggregate into a set operation.
            let relations = || body().filter(|f| f.role == "relation" && !this.is_set);
            let below: Vec<_> = relations()
                .filter_map(|f| joined.get(&*f.text))
                .filter(|(stage, _)| !stored.contains(stage))
                .collect();
            let over = !below.is_empty();
            let mut compared: Vec<_> = below.into_iter().flat_map(|(_, on)| on).copied().collect();
            // An asof JOIN has a GROUP BY of its own.
            let has = |text| body().any(|f| f.kind == "syntax" && f.text.contains(text));
            let grouped =
                body().any(|f| f.role == "aggregate_open") || has(" GROUP BY ") && !has(" JOIN ");
            let read = |held: &HashMap<_, _>, stored: &HashSet<_>, f: &Fragment| {
                let name = f.text.rsplit('.').next().unwrap_or_default();
                let (from, reads) = held.get(name).copied().unwrap_or((stage, [1; 2]));
                (
                    from,
                    if stored.contains(&from) {
                        [1; 2]
                    } else {
                        reads
                    },
                )
            };
            // Each tested column, and whether its value counts in full (0) or above the lowest JOIN.
            let mut tested: Vec<(usize, &Fragment)> = Vec::new();
            if grouped {
                tested.extend(body().map(|f| (1, *f)));
                tested.extend(compared.drain(..).map(|f| (1, f)));
            } else {
                if filtered {
                    tested.extend(this.rest.iter().map(|f| (0, *f)));
                }
                for (_, value) in this.values.iter().filter(|_| !this.is_set) {
                    let inputs = value.iter().filter(|f| f.role == "relation");
                    let inputs: Vec<_> = inputs.map(|f| &*f.text).collect();
                    // What stands before the FROM no condition tests, but that of an `in`.
                    let from = (value.iter())
                        .position(|f| f.role == "relation" || f.text.ends_with(" IN "));
                    let read_there = value.iter().enumerate().filter(|(_, f)| {
                        let from = stages.get(read(&held, stored, f).0);
                        from.is_some_and(|from| inputs.contains(&from.name))
                    });
                    tested.extend(read_there.map(|(at, f)| (usize::from(Some(at) < from), *f)));
                }
                if over || relations().nth(1).is_some() {
                    compared.extend(&this.rest);
                    joined.insert(this.name, (stage, compared));
                }
            }
            let columns = tested.iter().filter(|(_, f)| f.role == "column");
            let tested: Vec<_> = columns
                .map(|(part, f)| {
                    let (from, reads) = read(&held, stored, f);
                    (from, reads[*part])
                })
                .collect();
            let all = (tested.iter()).fold(0_usize, |all, (_, reads)| all.saturating_add(*reads));
            if all > INLINED_READS.max(2 * tested.len()) {
                stored.extend((tested.iter()).filter_map(|(from, n)| (*n > 1).then_some(*from)));
            }
            for (label, value) in &this.values {
                let columns = value.iter().filter(|f| f.role == "column");
                let [all, above] = columns.fold([0_usize; 2], |[all, above], f| {
                    let (_, reads) = read(&held, stored, f);
                    [all.saturating_add(reads[0]), above.saturating_add(reads[1])]
                });
                // No condition on an aggregate goes below it, as one on a key does.
                let total = value.iter().any(|f| f.role == "aggregate_open");
                let all = if total { 1 } else { all };
                let above = if over && !grouped { above } else { 1 };
                // Each operand of a set operation has the labels of the first.
                let known = held.get(label).filter(|(from, _)| *from == stage);
                let [a, b] = known.map_or([1; 2], |(_, reads)| *reads);
                held.insert(label, (stage, [all.max(a), above.max(b)]));
            }
        }
    }
    /// A CTE that two or more fragments after it read, a stage that numbers its rows, a
    /// JOIN stage over a CTE of the first kind, one of `store_deep`, the edges of a walk and VALUES that
    /// DuckDB would copy keep `AS MATERIALIZED (`: the first is a shared computation, and the third keeps
    /// DuckDB from joining two reads of it first. DuckDB inlines any other CTE.
    fn fence(&mut self) {
        let code = &self.statement.code;
        // The definition and at least two reads.
        let shared: HashSet<&str> = self
            .ctes
            .iter()
            .map(|(name, _, _)| name.as_str())
            .filter(|name| {
                code.iter()
                    .filter(|f| f.role == "relation" && *f.text == **name)
                    .nth(2)
                    .is_some()
            })
            .collect();
        let mut stored: HashSet<usize> = (self.ctes.iter().enumerate())
            .filter(|(_, (name, _, joined))| {
                shared.contains(name.as_str())
                    || (joined.iter()).any(|j| j == name || shared.contains(j.as_str()))
            })
            .map(|(stage, _)| stage)
            .collect();
        self.store_deep(&mut stored);
        // DuckDB 2.0.1 makes a window that `regroups` a JOIN of its rows with their groups. Its copy of the
        // input has no value for a parameter, unless the statement reads a table: then DuckDB plans it again
        // for the values. It copies no stored stage.
        let reads_table = |part: &Fragment| part.text.starts_with("temp.main.");
        if self.regroups
            && code.iter().any(|part| part.kind == "parameter")
            && !code.iter().any(reads_table)
        {
            let stages = self.ctes.iter().enumerate();
            let values = stages.filter(|(_, (name, ..))| name.starts_with("\"v"));
            stored.extend(values.map(|(stage, _)| stage));
        }
        for (stage, (_, at, _)) in self.ctes.iter().enumerate() {
            if !stored.contains(&stage)
                && let Some(fence) = self.statement.code.get_mut(*at)
            {
                fence.text = " AS (".into();
            }
        }
    }
    /// A stage with no written column selects one that nothing reads, since DuckDB refuses a
    /// relation with no column; an aggregate without keys still gives its one row.
    fn rows_only(&mut self, id: &IdRef, written: usize, aggregate: bool) {
        if written == 0 {
            let value = if aggregate { "count(*)" } else { "TRUE" };
            self.syntax(id, &format!("{value} AS \"row\""));
        }
    }
    fn stage_value(
        &mut self,
        b: &ProjectSQLSelectBlock,
        from: &IdRef,
        out: &IdRef,
    ) -> Option<Shape> {
        let v = self.values;
        let p = &v.plan;
        let source = v.carried.get(out)?;
        if let Some(w) = p
            .windows
            .iter()
            .find(|w| w.r#ref == *source && w.block == b.r#ref && w.result == *out)
        {
            let site = Some(v.ast.get(w.authored).span.clone());
            return self.within(5.0, &w.r#ref, site, |s| s.window(w, from));
        }
        if let Some(a) = p
            .aggregates
            .iter()
            .find(|a| a.r#ref == *source && a.result == *out)
        {
            let site = Some(v.ast.get(aggregate_call(v.ast, &a.source)).span.clone());
            return self.within(7.1, &a.r#ref, site, |s| s.aggregate(a, from));
        }
        if let Some(k) = p
            .group_keys
            .iter()
            .find(|k| k.r#ref == *source && k.result == *out)
        {
            let mut shape = self.read(&k.input, &k.r#ref)?;
            self.one_zero(&k.r#ref, &shape);
            let stage = p.aggregations.iter().find(|a| a.r#ref == k.aggregation)?;
            let place = stage.keys.iter().position(|key| *key == k.r#ref)?;
            // NULL in the rows of a set that totals it.
            shape.nullable |= (stage.sets.iter()).any(|set| !set.contains(&place));
            return Some(shape);
        }
        if let Some(l) = p
            .let_values
            .iter()
            .find(|l| l.port == *out && l.expression == *source)
        {
            let site = v
                .ast
                .node(v.expression(&l.expression).node())
                .span()
                .cloned();
            return self.within(7.0, &l.r#ref, site, |s| {
                s.asked(&l.expression, &b.exports, |s| {
                    s.expression(&l.expression, 0)
                })
            });
        }
        let Slot { name, shape } = self.slot(source)?.1;
        if shape.tag != "Float" || !self.numbered(&b.r#ref) {
            return self.read(source, out);
        }
        let sign = self.sign_column(out, &name);
        let column = sign.0.clone();
        self.arguments.push(sign);
        self.signed(out, &column, |s| s.read(source, out))
    }
    /// A value that `write` writes, only for the rows that ask for it where it can fail: DuckDB
    /// computes a stage also for the rows for which a later conditional takes its other branch. The
    /// SELECT that computes it cannot read the ports of its `own` stage.
    fn asked(
        &mut self,
        id: &IdRef,
        own: &[IdRef],
        write: impl FnOnce(&mut Self) -> Option<Shape>,
    ) -> Option<Shape> {
        let start = self.statement.code.len();
        let shape = write(self)?;
        let reads = self.asked.get(id).or_else(|| self.extremes.get(id));
        let Some(mut reads) = reads.cloned() else {
            return Some(shape);
        };
        if !fails(&self.statement.code[start..]) {
            return Some(shape);
        }
        if self.none_beside(id, &reads) {
            self.left_out.insert(id.clone());
            return Some(shape);
        }
        let own = Vec::from_iter(own.iter().filter_map(|out| self.slots.remove_entry(out)));
        let held = |reads: &[Branches]| {
            let mut left = crate::_project::project_sql_emission_guards::GUARD_SIZE;
            (reads.iter().flatten()).all(|(test, _)| self.knows(test, 0, &mut left))
        };
        let mut known = held(&reads);
        if !known && let Some(fewer) = self.extremes.get(id) {
            known = held(fewer);
            reads.clone_from(fewer);
        }
        if known {
            self.left_out.insert(id.clone());
            let tests = reads.iter().flatten().map(|(test, _)| test.clone());
            self.guard(id, &tests.collect::<Vec<_>>());
            let value = self.statement.code.split_off(start);
            // A `max` or `min` writes a value up to four times, each time below the same tests.
            let mut tests = IndexMap::new();
            for branches in &reads {
                self.branch_of(id, branches, |s| s.syntax(id, "TRUE"))?;
                let test = self.statement.code.split_off(start);
                let text: String = test.iter().map(|part| &*part.text).collect();
                tests.entry(text).or_insert((branches, test));
            }
            if let (1, Some((branches, _))) = (tests.len(), tests.values().next()) {
                self.branch_of(id, branches, |s| s.copy(&value))?;
            } else {
                self.syntax(id, "CASE WHEN ");
                for (i, (_, test)) in tests.values().enumerate() {
                    if i > 0 {
                        self.syntax(id, " OR ");
                    }
                    self.copy(test);
                }
                self.syntax(id, " THEN ");
                self.copy(&value);
                self.syntax(id, " END");
            }
        }
        self.slots.extend(own);
        // No reader sees the None of a row that does not ask.
        Some(shape)
    }
    /// What `write` writes, where a row takes each of the `branches`. A test that is None takes the
    /// second branch, as in the conditional itself.
    fn branch_of(
        &mut self,
        id: &IdRef,
        branches: &[(IdRef, bool)],
        write: impl FnOnce(&mut Self),
    ) -> Option<()> {
        for (test, taken) in branches {
            self.syntax(id, "CASE WHEN ");
            self.testing = true;
            let tested = self.expression(test, 0);
            self.testing = false;
            tested?;
            self.syntax(id, if *taken { " THEN " } else { " THEN NULL ELSE " });
        }
        write(self);
        branches.iter().for_each(|_| self.syntax(id, " END"));
        Some(())
    }
    /// The expression that computes what a port of a later stage or relation carries, or the port on
    /// the way there that `known` holds.
    fn beneath(&self, port: &IdRef, known: impl Fn(&IdRef) -> bool) -> Option<IdRef> {
        let v = self.values;
        let p = &v.plan;
        let computes = |value: &IdRef| {
            let e = usize::try_from(value.position).ok();
            e.and_then(|at| p.expressions.get(at))
                .filter(|e| e.r#ref() == value)
        };
        let mut value = port;
        for _ in 0..=v.carried.len() + p.projections.len() + p.expressions.len() {
            if known(value) {
                return Some(value.clone());
            }
            value = if let Some(e) = computes(value) {
                match e.port() {
                    Some(port) => port,
                    None => return Some(value.clone()),
                }
            } else {
                v.carried.get(value).or_else(|| self.computed.get(value))?
            };
        }
        None
    }
    /// Whether a test of a later stage can stand here: over the columns of the stage before this one
    /// and the values of the `let`s between the two.
    fn knows(&self, id: &IdRef, depth: usize, left: &mut usize) -> bool {
        if depth > 64 || *left == 0 {
            return false;
        }
        *left -= 1;
        let e = self.values.expression(id);
        if let Some(port) = e.port() {
            let value = self.beneath(port, |value| self.slots.contains_key(value));
            return value.is_some_and(|value| match self.slots.get(&value) {
                Some(slot) => slot.shape.list.is_none() && slot.shape.mean.is_none(),
                None => {
                    !matches!(e, E::ProjectSQLAnyReference(_))
                        && self.knows(&value, depth + 1, left)
                }
            });
        }
        let available = |key: &IdRef| {
            self.target(key)
                .is_some_and(|(target, _)| self.tables.contains_key(&target.r#ref))
        };
        match e {
            E::ProjectSQLAny(a) => {
                return available(&a.r#use) && self.knows(&a.predicate, depth + 1, left);
            }
            E::ProjectSQLAnyReference(a) => return a.r#use.as_ref().is_some_and(available),
            E::ProjectSQLRelationExists(r) => return available(&r.r#use),
            E::ProjectSQLRelationScalar(r) => return available(&r.r#use),
            E::ProjectSQLRelationMembership(r) => {
                return available(&r.r#use) && self.knows(&r.value, depth + 1, left);
            }
            _ => {}
        }
        matches!(
            e,
            E::ProjectSQLLiteral(_)
                | E::ProjectSQLBoundLiteral(_)
                | E::ProjectSQLParameterRead(_)
                | E::ProjectSQLUnary(_)
                | E::ProjectSQLBinary(_)
                | E::ProjectSQLComparison(_)
                | E::ProjectSQLIsNull(_)
                | E::ProjectSQLBetween(_)
                | E::ProjectSQLConditional(_)
                | E::ProjectSQLMembership(_)
                | E::ProjectSQLCast(_)
                | E::ProjectSQLScalarCall(_)
        ) && (self.values.plan.operands.iter().filter(|o| o.parent == *id))
            .all(|o| self.knows(&o.child, depth + 1, left))
    }
    /// Whether each operation of a value has an operand that is None for a row that does not ask: one
    /// that only the same branches read, and that stands under their tests itself.
    fn none_beside(&self, id: &IdRef, reads: &[Branches]) -> bool {
        let v = self.values;
        let operands = _arithmetic(v.ast, v.expression(id));
        if operands.is_empty() {
            return false;
        }
        let known = |operand: &IdRef| {
            let port = v.expression(operand).port();
            port.and_then(|port| self.beneath(port, |_| false))
                .is_some_and(|value| {
                    self.left_out.contains(&value)
                        && self.asked.get(&value).is_some_and(|own| own[..] == *reads)
                })
        };
        let mut omitted = false;
        for operand in &operands {
            let e = v.expression(operand);
            if e.port().is_some() {
                omitted |= known(operand);
            } else if self.none_beside(operand, reads) {
                omitted = true;
            } else if !matches!(e, E::ProjectSQLLiteral(_) | E::ProjectSQLBoundLiteral(_)) {
                return false;
            }
        }
        omitted
    }
    /// A captured let's query as its read writes it, each block inside the next.
    fn inside(
        &mut self,
        blocks: &[&Arc<ProjectSQLSelectBlock>],
        def: &ProjectSQLDefinition,
    ) -> Option<()> {
        let (block, before) = blocks.split_last()?;
        let at = self.statement.code.len();
        let place = if before.is_empty() {
            None
        } else {
            self.inside(before, def)?;
            Some(self.statement.code.split_off(at))
        };
        self.syntax(&block.r#ref, "(");
        self.block(block, def, Place::Inside(place))?;
        self.syntax(&block.r#ref, ")");
        Some(())
    }
    /// The parameter that limits a captured let. DuckDB takes no such LIMIT in a query that reads
    /// an outer row, so the list numbers the rows that it reads.
    fn counted(
        &self,
        def: &IdRef,
    ) -> Option<(&'a ProjectSQLResultLimit, &'a ProjectSQLQueryParameter)> {
        let values = self.values;
        let p = &values.plan;
        (p.collects.iter()).find(|c| c.producer == *def && !c.captures.is_empty())?;
        let limit = p.result_limits.iter().find(|l| {
            (p.result_boundaries.iter()).any(|b| b.r#ref == l.boundary && b.definition == *def)
        })?;
        Some((limit, &limit.parameter.as_ref()?.parameter))
    }
    /// The rows of a let as one list, in the let's order; no row is an empty list. The rows are
    /// built first, which names their columns.
    fn collect(&mut self, c: &ProjectSQLCollect) -> Option<Shape> {
        let p = &self.values.plan;
        let id = &c.r#ref;
        let def = (p.bindings.definitions.iter()).find(|d| d.r#ref == c.producer)?;
        let at = self.statement.code.len();
        if c.captures.is_empty() {
            self.relation(&def.r#ref)?;
        } else {
            let blocks = p.blocks.iter().filter(|b| b.definition == def.r#ref);
            let outer = std::mem::replace(&mut self.alias, "x");
            self.inside(&Vec::from_iter(blocks), def)?;
            self.alias = outer;
            self.arguments.append(&mut self.captured);
        }
        let mut rows = self.statement.code.split_off(at);
        // DuckDB numbers the rows of a query that reads the outer row (`"r"`), so it drops no limit
        // there, and an OFFSET would have it sort them all to find the first ones.
        if rows.iter().any(|f| f.text.starts_with("\"r\".")) {
            rows.retain(|f| f.role != "limit" || *f.text != *sql::NO_BOUND);
        }
        let most = match self.counted(&def.r#ref) {
            Some((limit, parameter)) => {
                self.count(&limit.r#ref, parameter, (0, i64::MAX))?;
                Some(self.statement.code.split_off(at))
            }
            None => None,
        };
        let sorted = self.orders.get(&def.r#ref)?.clone();
        let names = Vec::from_iter(def.exports.iter().map(|e| &e.identity.name));
        // DuckDB takes two keys that differ only in the case of ASCII letters for one.
        let folded: HashSet<_> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        let mut fields = Vec::new();
        self.syntax(id, "(SELECT coalesce(list({");
        let (mut written, mut width, mut texts) = (0, 0, Vec::new());
        for (i, (child, name)) in c.children.iter().zip(&names).enumerate() {
            if !self.writes(child) {
                fields.push(None);
                continue;
            }
            self.comma(child, written);
            written += 1;
            let key = if folded.len() == names.len() {
                (*name).to_string()
            } else {
                format!("f{i}")
            };
            self.part(child, "literal", "label", sql::_text(&key));
            self.syntax(child, ": ");
            let column = self.slot(child)?.1.name;
            let shape = if sorted.signed.contains(&column) {
                self.signed(child, &beside(&column, 'z'), |s| s.read(child, child))?
            } else {
                self.read(child, child)?
            };
            if shape.tag == "Text" {
                texts.push(column);
            }
            width += shape.width();
            fields.push(Some(ListField {
                label: (*name).to_string(),
                key,
                shape,
            }));
        }
        let order = |s: &mut Self| {
            for (i, (name, direction)) in sorted.keys.iter().enumerate() {
                s.syntax(id, if i == 0 { " ORDER BY " } else { ", " });
                s.part(id, "identifier", "column", name.as_str());
                s.part(id, "syntax", "order_direction", direction.as_str());
            }
        };
        self.syntax(id, "}");
        order(self);
        self.syntax(id, "), []) FROM ");
        if let Some(most) = &most {
            self.syntax(id, "(SELECT * FROM ");
            self.copy(&rows);
            self.syntax(id, " AS \"x\" QUALIFY row_number() OVER (");
            order(self);
            self.syntax(id, ") <= ");
            self.copy(most);
            self.syntax(id, ")");
        } else {
            self.copy(&rows);
        }
        self.syntax(id, " AS \"x\")");
        if self.sizes.is_some() {
            let at = self.statement.code.len();
            // To find the first rows of each outer row takes as long as the list, so all its rows
            // bound the size of a limited one.
            let last = |role| {
                rows.iter()
                    .rposition(|f| f.role == role && !c.captures.is_empty())
            };
            let written = last("order_by").zip(last("limit_value"));
            let (read, limit) = match (written, &most) {
                (Some((order, limit)), _) => (&rows[..order], Some(&rows[limit..=limit])),
                (None, most) => (&rows[..], most.as_deref()),
            };
            let count = |s: &mut Self| {
                let Some(limit) = limit else {
                    return s.syntax(id, "count(*)");
                };
                s.syntax(id, "least(count(*), ");
                s.copy(limit);
                s.syntax(id, ")");
            };
            self.syntax(id, "(SELECT ");
            count(self);
            self.syntax(id, &format!(" * {width}"));
            for text in texts {
                self.syntax(id, " + ");
                let total = if limit.is_some() {
                    count(self);
                    " * coalesce(max(strlen("
                } else {
                    "coalesce(sum(strlen("
                };
                self.syntax(id, total);
                self.part(id, "identifier", "column", text);
                self.syntax(id, ")), 0)");
            }
            self.syntax(id, " FROM ");
            self.copy(read);
            if written.is_some() {
                self.syntax(id, ")");
            }
            self.syntax(id, " AS \"x\")");
            self.size = self.statement.code.split_off(at);
        }
        let mut shape = Shape::new(COLLECTION, false);
        shape.list = Some(Arc::new(List {
            collect: id.clone(),
            fields,
        }));
        Some(shape)
    }
    /// `len`, `sum` or `any` over a collected list: None for a missing list.
    fn list(&mut self, id: &IdRef, o: &ProjectSQLListOperation, depth: usize) -> Option<Shape> {
        self.wider = true;
        let list = self.slot(&o.port)?.1.shape;
        list.list.as_ref()?;
        let mut out = Shape::new(&o.value_type.resolved_type.name, list.nullable);
        if o.operation == "len" {
            self.syntax(id, "len(");
            self.read(&o.port, id)?;
            self.syntax(id, ")");
            out.bounds = Some((0, i64::MAX));
            return (out.tag == "Int").then_some(out);
        }
        if list.nullable {
            self.syntax(id, "CASE WHEN ");
            self.read(&o.port, id)?;
            self.syntax(id, " IS NULL THEN NULL ELSE ");
        }
        let (open, tag, close) = match o.operation.as_str() {
            "sum" => ("CAST(coalesce(list_sum(", "Int", "), 0) AS BIGINT)"),
            "any" => ("coalesce(list_bool_or(", "Bool", "), FALSE)"),
            _ => return None,
        };
        self.syntax(id, open);
        self.syntax(id, "list_transform(");
        match &o.condition {
            Some(test) => self.kept(id, &o.port, test, depth)?,
            None => {
                self.read(&o.port, id)?;
            }
        }
        let body = self.each(id, o.body.as_ref()?, depth)?;
        if body.tag != tag || out.tag != tag {
            return None;
        }
        self.syntax(id, close);
        // The total of a list can leave the range of an Int, but not where it counts.
        let counts = (body.bounds).is_some_and(|(low, high)| low >= -1 && high <= 1);
        if let Some(part) = self.statement.code.last_mut() {
            part.fallible = tag == "Int" && !counts;
        }
        if list.nullable {
            self.syntax(id, " END");
        }
        Some(out)
    }
    /// The rows of the list at `port` for which `test` is True.
    fn kept(&mut self, id: &IdRef, port: &IdRef, test: &IdRef, depth: usize) -> Option<()> {
        self.syntax(id, "list_filter(");
        self.read(port, id)?;
        (self.each(id, test, depth)?.tag == "Bool").then_some(())
    }
    /// The last argument of a list function: `value`, which is a number or a condition, for each row of
    /// its list.
    fn each(&mut self, id: &IdRef, value: &IdRef, depth: usize) -> Option<Shape> {
        self.syntax(id, ", lambda \"x\": ");
        let outer = std::mem::replace(&mut self.element, true);
        let shape = self.row_test(value, depth + 1);
        self.element = outer;
        self.syntax(id, ")");
        shape
    }
    /// The value of an output. One that is only None is read by nothing but set operations.
    fn output(&mut self, id: &IdRef) -> Option<Shape> {
        if null_literal(self.values, id) {
            self.part(id, "literal", "literal", "NULL");
            return Some(Shape::new("Bool", true));
        }
        self.expression(id, 0)
    }
    fn projection(&mut self, out: &IdRef) -> Option<OutputColumn> {
        let v = self.values;
        let p = &v.plan;
        if let Some(c) = p.collects.iter().find(|c| c.export == *out) {
            let site = v.ast.get(c.semantic.item).expression;
            let site = v.ast.node(site.raw()).span().cloned();
            return Some(OutputColumn {
                shape: self.within(7.0, &c.r#ref, site, |s| s.collect(c))?,
                projection: c.r#ref.clone(),
                input: None,
                producer: None,
            });
        }
        if let Some(row) = p.projections.iter().find(|row| row.export == *out) {
            let site = projection_site_span(v.ast, &row.site);
            let own = p.projections.iter().filter(|own| own.block == row.block);
            let own: Vec<_> = own.map(|own| own.export.clone()).collect();
            let shape = self.within(7.0, &row.r#ref, site, |s| {
                s.asked(&row.expression, &own, |s| s.output(&row.expression))
            })?;
            let input = row
                .input_port
                .clone()
                .or_else(|| expression_port(v.expression(&row.expression)));
            let producer = input
                .is_none()
                .then(|| ("computed", row.expression.clone(), String::new()));
            return Some(OutputColumn {
                shape,
                projection: row.r#ref.clone(),
                input,
                producer,
            });
        }
        if let Some(w) = p.window_projections.iter().find(|w| w.export == *out) {
            let window = p.windows.iter().find(|v| v.r#ref == w.window)?;
            let shape = self.read(&w.input, &w.r#ref)?;
            return Some(OutputColumn {
                shape,
                projection: w.r#ref.clone(),
                input: Some(w.input.clone()),
                producer: Some(("window", w.window.clone(), window.function.name.clone())),
            });
        }
        let item = p.aggregate_projections.iter().find(|a| a.export == *out)?;
        if composition_fact(&item.source).is_some() {
            return None;
        }
        let producer = match v.owners.get(&item.input)? {
            Owner::Key(k) => ("group_key", k.r#ref.clone(), String::new()),
            Owner::Aggregate(a) => ("aggregate", a.r#ref.clone(), aggregate_name(v.ast, a)),
        };
        Some(OutputColumn {
            shape: self.read(&item.input, &item.r#ref)?,
            projection: item.r#ref.clone(),
            input: Some(item.input.clone()),
            producer: Some(producer),
        })
    }
    fn values_body(&mut self, def: &ProjectSQLDefinition, last: bool) -> Option<()> {
        use pietto_project_core::_project::project_values::ProjectValuesLiteral as V;
        let p = &self.values.plan;
        let body = p.values_bodies.iter().find(|v| v.definition == def.r#ref)?;
        if body.rows.is_empty()
            || body.function.is_some()
            || body.columns.len() != def.exports.len()
        {
            return None;
        }
        let id = &body.r#ref;
        let table = format!("\"v{}\"", id.position);
        self.statement.width = self.statement.width.max(body.columns.len() as i64);
        let mut types = Vec::new();
        if last {
            // DuckDB folds case in subquery columns. Give each its own ordinal
            // name, and introduce the original labels only in the final SELECT.
            self.syntax(id, "SELECT ");
            for (i, (key, out)) in body.columns.iter().zip(&def.exports).enumerate() {
                self.comma(id, i);
                self.part(
                    key,
                    "identifier",
                    "column",
                    format!("\"e{}\"", out.r#ref.position),
                );
                self.syntax(key, " AS ");
                self.part(key, "identifier", "label", sql::_quoted(&out.identity.name));
            }
            self.syntax(id, " FROM (VALUES ");
        } else {
            self.cte(id, &table, vec![]);
            self.syntax(id, "SELECT * FROM (VALUES ");
        }
        for key in &body.columns {
            let field = &p
                .values_columns
                .iter()
                .find(|c| c.r#ref == *key && c.body == *id)?
                .source;
            let mut shape = Shape::new(&field.logical_type, field.nullable);
            shape.decimal = field.decimal;
            if shape
                .decimal
                .is_some_and(|(precision, _)| precision > MAX_PRECISION)
            {
                return None;
            }
            types.push(shape);
        }
        for (i, row) in body.rows.iter().enumerate() {
            if row.len() != types.len() {
                return None;
            }
            self.comma(id, i);
            self.syntax(id, "(");
            for (n, ((key, shape), value)) in
                body.columns.iter().zip(&mut types).zip(row).enumerate()
            {
                self.comma(id, n);
                let val = match value {
                    V::Int(v) if shape.tag == "Int" => {
                        let x = value.as_i64()?;
                        shape.bounds = Some(
                            shape
                                .bounds
                                .map_or((x, x), |(lo, hi)| (lo.min(x), hi.max(x))),
                        );
                        PyValue::Int(v.clone())
                    }
                    V::Str(s) if shape.tag == "Text" => PyValue::Str(PyStr::from(s.as_str())),
                    V::Bool(b) if shape.tag == "Bool" => PyValue::Bool(*b),
                    V::Float(f) if shape.tag == "Float" => PyValue::Float(*f),
                    V::Decimal(d) if shape.tag == "Decimal" => {
                        let digits = shape.decimal?;
                        let kind = format!("DECIMAL{}", sql::_pair(&digits));
                        let value = DecimalValue::Finite(d.clone());
                        if literal_decimal(&value).0 > digits.0 {
                            return None;
                        }
                        let text = format!("CAST('{}' AS {kind})", d.format_f());
                        self.part(key, "literal", "literal", text);
                        continue;
                    }
                    V::None if shape.nullable => {
                        let kind = match (shape.tag.as_str(), shape.decimal) {
                            ("Int", _) => "BIGINT".to_owned(),
                            ("Text", _) => "VARCHAR".to_owned(),
                            ("Bool", _) => "BOOLEAN".to_owned(),
                            ("Float", _) => "DOUBLE".to_owned(),
                            (_, Some(digits)) => format!("DECIMAL{}", sql::_pair(&digits)),
                            _ => return None,
                        };
                        self.part(key, "literal", "literal", format!("CAST(NULL AS {kind})"));
                        continue;
                    }
                    _ => return None,
                };
                if !literal_holds(&val) {
                    return None;
                }
                let (start, text, end) = sql::_literal(&val);
                self.part(key, "literal", "literal", format!("{start}{text}{end}"));
            }
            self.syntax(id, ")");
        }
        self.syntax(id, ") AS \"v\"(");
        for (i, (out, shape)) in def.exports.iter().zip(types).enumerate() {
            self.comma(id, i);
            let name = format!("\"e{}\"", out.r#ref.position);
            self.part(&out.r#ref, "identifier", "label", name.as_str());
            if last {
                let key = &body.columns[i];
                self.statement.columns.push(OutputColumn {
                    shape,
                    projection: key.clone(),
                    input: None,
                    producer: Some(("values_column", key.clone(), String::new())),
                });
            } else {
                self.slots.insert(out.r#ref.clone(), Slot { name, shape });
            }
        }
        self.syntax(id, if last { ")" } else { "))" });
        if !last {
            self.tables.insert(def.r#ref.clone(), table);
        }
        Some(())
    }
    fn join(&mut self, j: &ProjectSQLJoin) -> Option<()> {
        let v = self.values;
        let p = &v.plan;
        // A `where any(...)` or `not any(...)` before a JOIN is a semi or anti JOIN: `EXISTS`, as
        // the same filter after the last JOIN is written, which keeps each row once.
        let filter = match MEMBERSHIP(j.kind) {
            Some("exists") => Some(" WHERE EXISTS (SELECT 1 FROM "),
            Some(_) => Some(" WHERE NOT EXISTS (SELECT 1 FROM "),
            None => None,
        };
        let kind = match filter {
            Some(_) => "",
            None => _JOINS.iter().find(|(name, _)| *name == j.kind.value())?.1[0],
        };
        if j.rows != EXPECTED_ROWS(j.kind) || !j.equalities.is_empty() {
            return None;
        }
        if let Some(unnest) = p.unnests.iter().find(|u| u.join == j.r#ref) {
            return self.unnest(j, unnest);
        }
        let asof = v.ast.get(j.source.source.r#use.clause).asof;
        let id = &j.r#ref;
        let left = v.inputs.get(&j.inputs.0)?;
        let right = v.inputs.get(&j.inputs.1)?;
        let first = if asof {
            self.first_stage(j, left)?
        } else {
            None
        };
        let table = format!("\"j{}\"", id.position);
        let mut sources = Vec::new();
        // The column that holds each written input field, for the asof JOIN's other scopes.
        let mut columns = HashMap::new();
        for (input, alias) in [(left, "l"), (right, "r")] {
            let key = input.producer.as_ref().or(input.predecessor.as_ref())?;
            sources.push(key);
            for field in &input.ports {
                if !self.writes(field) {
                    continue;
                }
                let (_, Slot { name, shape }) = self.slot(field)?;
                columns.insert(field.clone(), name.clone());
                self.slots.insert(
                    field.clone(),
                    Slot {
                        name: format!("\"{alias}\".{name}"),
                        shape,
                    },
                );
            }
        }
        if let Some(first) = &first {
            sources[0] = first;
        }
        let joined = sources
            .iter()
            .map(|s| self.tables.get(*s).cloned())
            .collect::<Option<_>>()?;
        self.cte(id, &table, joined);
        self.statement.width = self.statement.width.max(j.outputs.len() as i64);
        let sizes = self.join_outputs(j)?;
        self.syntax(id, " FROM ");
        self.relation(sources[0])?;
        if asof {
            self.syntax(id, " AS \"l\"");
            self.asof(j, kind, (sources[0], sources[1]), &columns)?;
        } else if let Some(filter) = filter {
            self.syntax(id, &format!(" AS \"l\"{filter}"));
            self.relation(sources[1])?;
            let start = self.statement.code.len();
            self.syntax(id, " AS \"r\" WHERE ");
            if self.condition(j.on.as_ref()?, 0, true)?.tag != "Bool" {
                return None;
            }
            self.exists_end(id, start);
        } else {
            self.syntax(id, &format!(" AS \"l\" {kind} JOIN "));
            self.relation(sources[1])?;
            self.syntax(id, " AS \"r\"");
            if let Some(on) = &j.on {
                if kind == "CROSS" {
                    return None;
                }
                self.syntax(id, " ON ");
                let shared = self.shared_tests(on);
                for test in &shared {
                    self.expression(test, 1)?;
                    self.syntax(id, " AND ");
                }
                let depth = usize::from(!shared.is_empty());
                if self.condition(on, depth, true)?.tag != "Bool" {
                    return None;
                }
            } else if kind != "CROSS" {
                return None;
            }
        }
        self.list_sizes(id, &table, &sizes, sizes.len() as i64, None)?;
        self.syntax(id, ")");
        if self.keep.is_some()
            && !asof
            && j.kind == AuthoredJoinKind::Inner
            && sources
                .iter()
                .all(|s| p.sources.iter().any(|t| t.r#ref == **s))
        {
            self.joined.insert(id.clone());
        }
        let rows = v.join_rows(j, &self.rows);
        self.rows.extend(rows.map(|rows| (id.clone(), rows)));
        self.tables.insert(id.clone(), table);
        Some(())
    }
    /// A stage of the rows before an asof JOIN that pass the later tests of these alone
    /// (`later_tests`), and the ref under which `tables` has it. DuckDB takes no test of the
    /// JOIN's rows into the relation that finds the latest ones, nor below a stage that it
    /// computes once, as the earlier relation is. None over a source, which it reads fast enough.
    fn first_stage(
        &mut self,
        j: &ProjectSQLJoin,
        left: &ProjectSQLJoinInput,
    ) -> Option<Option<IdRef>> {
        let sources = &self.values.plan.sources;
        let source = |producer: &IdRef| sources.iter().any(|source| source.r#ref == *producer);
        if !self.values.early || left.producer.as_ref().is_some_and(source) {
            return Some(None);
        }
        let (mut tests, shown) = self.later_tests(j, left);
        // One that an asof JOIN below has before it already holds here.
        tests.retain(|(_, test)| !self.placed.contains(test));
        let few = (tests.iter()).any(|(_, test)| self.finds_few(self.values.expression(test)));
        if !few || !self.settled() {
            return Some(None);
        }
        (self.placed).extend(tests.iter().map(|(_, test)| test.clone()));
        let id = &j.r#ref;
        let key = &j.inputs.0;
        let name = format!("\"b{}\"", id.position);
        self.cte(id, &name, Vec::new());
        self.syntax(id, "SELECT ");
        let mut written = 0;
        for field in &left.ports {
            if !self.writes(field) {
                continue;
            }
            self.comma(id, written);
            written += 1;
            let column = self.slot(field)?.1.name;
            self.part(field, "identifier", "column", column);
        }
        self.rows_only(id, written, false);
        let over_window = self.over_window(left);
        self.syntax(
            id,
            if over_window {
                " FROM (SELECT * FROM "
            } else {
                " FROM "
            },
        );
        self.relation(left.producer.as_ref().or(left.predecessor.as_ref())?)?;
        self.syntax(
            id,
            if over_window {
                " OFFSET 0) AS \"r\""
            } else {
                " AS \"r\""
            },
        );
        // Until the JOIN's outputs have names, each later column is the field that it shows.
        for (port, field) in &shown {
            // A field that nothing reads has none.
            if let Some((_, slot)) = self.slot(field) {
                self.slots.insert(port.clone(), slot);
            }
        }
        for (n, (filter, test)) in tests.iter().enumerate() {
            if n == 0 {
                self.part(filter, "syntax", "where", " WHERE ");
            } else {
                self.syntax(filter, " AND ");
            }
            if self.expression(test, 1)?.tag != "Bool" {
                return None;
            }
        }
        for port in shown.keys() {
            self.slots.remove(port);
        }
        self.syntax(id, ")");
        self.tables.insert(key.clone(), name);
        Some(Some(key.clone()))
    }
    /// Whether a window stands below the rows of a JOIN's input. DuckDB finds the first rows of each
    /// key by an aggregate where their number alone is tested, and computes the whole window
    /// where it takes another test down beside that one: a test of these rows stands above
    /// `OFFSET 0`, which it takes none below.
    fn over_window(&self, input: &ProjectSQLJoinInput) -> bool {
        let p = &self.values.plan;
        let mut input = input;
        while let Some(join) = &input.predecessor {
            let below = p.joins.iter().find(|j| j.r#ref == *join);
            match below.and_then(|j| self.values.inputs.get(&j.inputs.0)) {
                Some(left) => input = left,
                None => return false,
            }
        }
        let joined = (self.values.inputs.values()).filter(|input| input.ordinal > 0);
        let joined: HashSet<_> = joined
            .filter_map(|input| input.binding_use.as_ref())
            .collect();
        let first = p
            .input_uses
            .iter()
            .find(|u| input.binding_use.as_ref() == Some(&u.r#ref));
        let mut pending: Vec<_> = first.map(|u| &u.producer).into_iter().collect();
        let mut seen = HashSet::new();
        while let Some(definition) = pending.pop() {
            if p.windows.iter().any(|w| w.definition == *definition) {
                return true;
            }
            if seen.insert(definition) {
                let below = p.input_uses.iter().filter(|u| u.consumer == *definition);
                pending.extend(
                    below
                        .filter(|u| !joined.contains(&u.r#ref))
                        .map(|u| &u.producer),
                );
            }
        }
        false
    }
    /// The tests of later filters that read only the fields of `left`, the earlier input of an asof
    /// JOIN, each with its filter, and the field that each later export shows: of this query and of
    /// those above it, as far as each of their rows is one of the JOIN's and nothing else reads
    /// these. Only a test that cannot fail is one, with every value that it reads: another test may
    /// leave its row out. An `any(...)` is none: it stands after the JOIN too, where DuckDB would look
    /// for its rows a second time.
    fn later_tests(
        &self,
        j: &ProjectSQLJoin,
        left: &ProjectSQLJoinInput,
    ) -> (Vec<(IdRef, IdRef)>, HashMap<IdRef, IdRef>) {
        let v = self.values;
        let p = &v.plan;
        let (mut found, mut shown) = (Vec::new(), HashMap::new());
        let (mut at, mut definition) = (&j.r#ref, &j.definition);
        let keeps = |kind| !matches!(kind, AuthoredJoinKind::Right | AuthoredJoinKind::Full);
        loop {
            while let Some(next) = (p.joins.iter()).find(|next| {
                let input = v.inputs.get(&next.inputs.0);
                input.is_some_and(|input| input.predecessor.as_ref() == Some(at))
            }) {
                if !keeps(next.kind) {
                    return (found, shown);
                }
                at = &next.r#ref;
            }
            for block in p.blocks.iter().filter(|b| b.definition == *definition) {
                match block.kind.value() {
                    "let" => {}
                    "where" => {
                        for filter in &p.filters {
                            if filter_block(filter) == &block.r#ref {
                                let tests = conjuncts(v.ast, p, &filter.predicate);
                                let tests = tests.into_iter().flatten().filter(|test| {
                                    let mut reads = false;
                                    let certain = self.certain(test, &mut |port| {
                                        reads = true;
                                        self.field(port, left, &shown).is_some()
                                    });
                                    certain && reads && !self.holds_any(test.r#ref())
                                });
                                found.extend(
                                    tests.map(|test| (filter.r#ref.clone(), test.r#ref().clone())),
                                );
                            }
                        }
                    }
                    "projection" => {
                        for row in p.projections.iter().filter(|row| row.block == block.r#ref) {
                            let port = v.expression(&row.expression).port();
                            if let Some(field) =
                                port.and_then(|port| self.field(port, left, &shown))
                            {
                                shown.insert(row.export.clone(), field);
                            }
                        }
                    }
                    _ => return (found, shown),
                }
            }
            let bounded = (p.result_boundaries.iter())
                .any(|b| b.definition == *definition && b.kind.value() != "order");
            let nested = p
                .expression_block_uses
                .iter()
                .any(|u| u.producer == *definition)
                || p.collects.iter().any(|c| c.producer == *definition);
            let mut uses = p.input_uses.iter().filter(|u| u.producer == *definition);
            let (Some(read), None) = (uses.next(), uses.next()) else {
                return (found, shown);
            };
            if bounded || nested {
                return (found, shown);
            }
            definition = &read.consumer;
            let joined =
                (v.inputs.values()).any(|input| input.binding_use.as_ref() == Some(&read.r#ref));
            if joined {
                let next = p.joins.iter().find(|next| {
                    let input = v.inputs.get(&next.inputs.0);
                    input.is_some_and(|input| input.binding_use.as_ref() == Some(&read.r#ref))
                });
                match next {
                    Some(next) if keeps(next.kind) => at = &next.r#ref,
                    _ => return (found, shown),
                }
            } else if p.blocks.iter().any(|block| block.predecessor == read.r#ref) {
                at = &read.r#ref;
            } else {
                return (found, shown);
            }
        }
    }
    /// The tests that every branch of an `or` in a condition holds word for word. DuckDB finds no row
    /// of an `on` by one of these, as it does in a WHERE. None in a statement with a test that can fail,
    /// which it could then run for other rows.
    fn shared_tests(&mut self, on: &IdRef) -> Vec<IdRef> {
        let mut found = Vec::new();
        if !self.values.early {
            return found;
        }
        for test in self.operands(on, "and") {
            let branches = self.operands(&test, "or");
            if branches.len() < 2 || !self.settled() {
                continue;
            }
            let mut branches: Vec<Vec<(IdRef, Option<String>)>> = (branches.iter())
                .map(|branch| {
                    let tests = self.operands(branch, "and").into_iter();
                    tests
                        .map(|test| (test.clone(), self.words(&test)))
                        .collect()
                })
                .collect();
            let first = branches.remove(0);
            found.extend((first.into_iter()).filter_map(|(test, words)| {
                let words = Some(words?);
                let holds = |branch: &Vec<_>| branch.iter().any(|(_, own)| *own == words);
                branches.iter().all(holds).then_some(test)
            }));
        }
        found
    }
    /// The operands of a chain of one operator, in their order.
    fn operands(&self, id: &IdRef, operator: &str) -> Vec<IdRef> {
        let (mut found, mut pending) = (Vec::new(), vec![id.clone()]);
        while let Some(id) = pending.pop() {
            match self.values.expression(&id) {
                E::ProjectSQLBinary(b)
                    if self.values.ast.get(b.expression).operator == operator =>
                {
                    pending.extend([b.right.clone(), b.left.clone()]);
                }
                _ => found.push(id),
            }
        }
        found
    }
    /// Whether a test can run earlier in the statement, and no row fails it that did not: no test in it
    /// can fail, of a filter, of a JOIN or of an `any(...)`, by itself or by a value that it reads, and
    /// nor can a value of a relation that it reads beside its first rows. DuckDB looks up a key that is
    /// tested for a constant by that constant in the other relations too: after a move it can compute
    /// what it had left out.
    fn settled(&self) -> bool {
        *self.settled.get_or_init(|| {
            let v = self.values;
            let filters = v.plan.filters.iter().map(|filter| &filter.predicate);
            let on = v.plan.joins.iter().filter_map(|join| join.on.as_ref());
            let any = v.plan.expressions.iter().filter_map(|value| match value {
                E::ProjectSQLAny(any) => Some(&any.predicate),
                _ => None,
            });
            let mut reads = Vec::new();
            let mut tests = filters.chain(on).chain(any);
            tests.all(|test| {
                self.certain(v.expression(test), &mut |port| {
                    reads.push(port.clone());
                    true
                })
            }) && self.sure(reads)
                && self.sure_beside()
        })
    }
    /// Whether the values of these ports cannot fail for a row that a test would leave out. An
    /// aggregate and a window have computed theirs before any test of them.
    fn sure(&self, mut open: Vec<IdRef>) -> bool {
        let v = self.values;
        let grouped: HashMap<_, _> = (v.plan.aggregate_projections.iter())
            .map(|row| (&row.export, &row.input))
            .collect();
        let mut seen = HashSet::new();
        while let Some(port) = open.pop() {
            if !seen.insert(port.clone()) {
                continue;
            }
            // The port of a `let` carries it too.
            if let Some(value) = self.computed.get(&port) {
                let certain = self.certain(v.expression(value), &mut |port| {
                    open.push(port.clone());
                    true
                });
                if !certain {
                    return false;
                }
            } else if let Some(Owner::Key(key)) = v.owners.get(&port) {
                open.push(key.input.clone());
            } else if let Some(below) = v.carried.get(&port).or(grouped.get(&port).copied()) {
                open.push(below.clone());
            } else if let Some(result) = v.results.get(&port) {
                open.push(result.source.clone());
            } else if let Some(column) = v.plan.set_columns.iter().find(|c| c.output == port) {
                open.extend(column.inputs.iter().cloned());
            }
        }
        true
    }
    /// Whether no value can fail of a relation that the statement reads beside its first rows.
    fn sure_beside(&self) -> bool {
        let p = &self.values.plan;
        let joined = (self.values.inputs.values()).filter(|input| input.ordinal > 0);
        let joined: HashSet<_> = joined
            .filter_map(|input| input.binding_use.as_ref())
            .collect();
        let mut readers: HashMap<&IdRef, usize> = HashMap::new();
        let mut from: HashMap<&IdRef, Vec<&IdRef>> = HashMap::new();
        for read in &p.input_uses {
            *readers.entry(&read.producer).or_default() += 1;
            if !joined.contains(&read.r#ref) {
                from.entry(&read.consumer).or_default().push(&read.producer);
            }
        }
        let nested = p.expression_block_uses.iter().map(|read| &read.producer);
        for producer in nested.chain(p.collects.iter().map(|collect| &collect.producer)) {
            *readers.entry(producer).or_default() += 1;
        }
        let mut first = HashSet::new();
        let mut next = p.exports.first().map(|export| &export.owner);
        while let Some(definition) = next {
            first.insert(definition);
            next = match from.get(definition).map(Vec::as_slice) {
                Some([below]) if readers.get(below) == Some(&1) => Some(below),
                _ => None,
            };
        }
        let beside: HashSet<_> = (p.blocks.iter())
            .filter(|block| !first.contains(&block.definition))
            .map(|block| &block.r#ref)
            .collect();
        let call = |value: &E| match value {
            E::ProjectSQLScalarCall(call) => CALLS.contains(&&*call.callee_symbol.name),
            E::ProjectSQLAggregateArgumentCall(call) => CALLS.contains(&&*call.callee_symbol.name),
            _ => false,
        };
        let aggregates = (p.aggregations.iter())
            .filter(|aggregation| beside.contains(&aggregation.block))
            .flat_map(|aggregation| &aggregation.aggregates);
        let aggregates: HashSet<_> = aggregates.collect();
        let ast = self.values.ast;
        let mut values = (p.expressions.iter()).filter(|v| beside.contains(v.site().block()));
        let mut totals = (p.aggregates.iter()).filter(|total| aggregates.contains(&total.r#ref));
        let mut windows = (p.windows.iter()).filter(|w| !first.contains(&w.definition));
        values.all(|value| self.sound(value) || call(value))
            && totals.all(|total| COUNTS.contains(&&*aggregate_name(ast, total)))
            && windows.all(|window| COUNTS.contains(&&*window.function.name))
    }
    fn holds_any(&self, test: &IdRef) -> bool {
        let test = self.values.expression(test);
        matches!(test, E::ProjectSQLAny(_))
            || (_operands(self.values.ast, test).iter()).any(|part| self.holds_any(part))
    }
    /// Whether a test looks for given values. A range or a `!=` can keep most rows, and a stage with a
    /// copy of these costs more than it saves.
    fn finds_few(&self, test: &E) -> bool {
        let ast = self.values.ast;
        match test {
            E::ProjectSQLComparison(c) => ast.get(c.expression).operator == "==",
            E::ProjectSQLMembership(m) => !ast.get(m.expression).negated,
            _ => false,
        }
    }
    /// The SQL of a test.
    fn words(&mut self, id: &IdRef) -> Option<String> {
        let start = self.statement.code.len();
        self.expression(id, 1)?;
        let words = self.statement.code.drain(start..);
        Some(words.map(|fragment| fragment.text.to_string()).collect())
    }
    /// The field of `left` that a later port shows.
    fn field(
        &self,
        port: &IdRef,
        left: &ProjectSQLJoinInput,
        shown: &HashMap<IdRef, IdRef>,
    ) -> Option<IdRef> {
        let mut current = port;
        for _ in 0..=self.values.carried.len() + self.values.results.len() {
            if left.ports.contains(current) {
                return Some(current.clone());
            }
            if let Some(field) = shown.get(current) {
                return Some(field.clone());
            }
            let result = || {
                self.values
                    .results
                    .get(current)
                    .map(|result| &result.source)
            };
            current = self.values.carried.get(current).or_else(result)?;
        }
        None
    }
    /// Whether a test has a value for each row, from fields of it that `reads` takes: each operation
    /// of it is `sound`, and it reads no query.
    fn certain(&self, test: &E, reads: &mut dyn FnMut(&IdRef) -> bool) -> bool {
        let v = self.values;
        if !self.sound(test) {
            return false;
        }
        if let Some(port) = test.port() {
            return reads(port);
        }
        if let E::ProjectSQLAny(any) = test {
            let table =
                (self.target(&any.r#use)).is_some_and(|(target, _)| is_source_definition(target));
            return table && self.certain(v.expression(&any.predicate), reads);
        }
        (_operands(v.ast, test).iter()).all(|id| self.certain(v.expression(id), &mut *reads))
    }
    /// Whether the operation of a value itself, and not of what it holds, cannot fail: it reads a
    /// field or a constant, compares values of one type or tests them.
    fn sound(&self, value: &E) -> bool {
        let v = self.values;
        let name = |id: &IdRef| &v.expression(id).value_type().resolved_type.name;
        match value {
            E::ProjectSQLLiteral(_)
            | E::ProjectSQLBoundLiteral(_)
            | E::ProjectSQLParameterRead(_)
            | E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLAnyReference(_)
            | E::ProjectSQLResultReference(_)
            | E::ProjectSQLWindowReference(_)
            | E::ProjectSQLIsNull(_)
            | E::ProjectSQLAny(_) => true,
            E::ProjectSQLComparison(c) => {
                name(&c.left) == name(&c.right) && !reads_pattern(v.ast, &v.plan, value)
            }
            E::ProjectSQLBetween(b) => {
                name(&b.value) == name(&b.lower) && name(&b.value) == name(&b.upper)
            }
            E::ProjectSQLMembership(m) => {
                (m.options.iter()).all(|option| name(option) == name(&m.value))
            }
            E::ProjectSQLUnary(u) => v.ast.get(u.expression).operator == "not",
            E::ProjectSQLBinary(b) => {
                matches!(v.ast.get(b.expression).operator.as_str(), "and" | "or")
            }
            _ => false,
        }
    }
    /// The outputs of a JOIN. In the pass of the sizes, returns the column of each list's bytes.
    fn join_outputs(&mut self, j: &ProjectSQLJoin) -> Option<Vec<String>> {
        let p = &self.values.plan;
        let id = &j.r#ref;
        self.syntax(id, "SELECT ");
        let (mut n, mut sizes) = (0, Vec::new());
        for key in &j.outputs {
            let port = p
                .join_ports
                .iter()
                .find(|o| o.r#ref == *key && o.block == *id)?;
            if !self.writes(key) {
                continue;
            }
            self.comma(id, n);
            n += 1;
            let at = self.statement.code.len();
            let mut shape = self.read(&port.source, key)?;
            shape.nullable |= !port.nulling.is_empty();
            let name = format!("\"j{}\"", key.position);
            self.syntax(key, " AS ");
            self.part(key, "identifier", "label", name.as_str());
            if self.sizes.is_some() && shape.list.is_some() {
                sizes.push(self.list_size(key, at, &name, false)?);
            }
            self.slots.insert(key.clone(), Slot { name, shape });
        }
        self.rows_only(id, n, false);
        Some(sizes)
    }
    /// The JOIN of an Unnest: `unnest` in a SELECT list, which gives one row for each row of the
    /// list. A LEFT one first takes the rows that `on` keeps, or one missing row for none. A
    /// LATERAL join could find the rows of an equal list, whose zeros may have other signs.
    fn unnest(&mut self, j: &ProjectSQLJoin, unnest: &ProjectSQLUnnest) -> Option<()> {
        let v = self.values;
        let id = &j.r#ref;
        let (left, right) = (v.inputs.get(&j.inputs.0)?, v.inputs.get(&j.inputs.1)?);
        let source = left.producer.as_ref().or(left.predecessor.as_ref())?;
        let list = self.slot(&unnest.source)?.1.shape.list?;
        for (i, (field, port)) in list.fields.iter().zip(&right.ports).enumerate() {
            let Some(field) = field else { continue };
            let slot = Slot {
                name: element(field),
                shape: field.shape.clone(),
            };
            self.slots.insert(port.clone(), slot);
            (self.items).insert(port.clone(), (list.collect.clone(), i));
        }
        let table = format!("\"j{}\"", id.position);
        self.cte(id, &table, vec![self.tables.get(source)?.clone()]);
        self.statement.width = self.statement.width.max(j.outputs.len() as i64);
        let sizes = self.join_outputs(j)?;
        self.syntax(id, " FROM (SELECT *, unnest(");
        // `on True` keeps every row.
        let test = j.on.as_ref().filter(|on| {
            !matches!(v.expression(on).expression(), Expr::LiteralExpr(literal)
                if matches!(v.ast.get(literal).value, LiteralValue::Bool(true)))
        });
        match (j.kind.value(), test) {
            ("left", test) => {
                self.syntax(id, "coalesce(nullif(");
                match test {
                    Some(test) => self.kept(id, &unnest.source, test, 0)?,
                    None => {
                        self.read(&unnest.source, id)?;
                    }
                }
                self.syntax(id, ", []), [NULL])");
            }
            ("inner" | "cross", _) => {
                self.read(&unnest.source, id)?;
            }
            _ => return None,
        }
        self.syntax(id, ") AS \"x\" FROM ");
        self.relation(source)?;
        self.syntax(id, " AS \"l\") AS \"r\"");
        if let Some(test) = test.filter(|_| j.kind.value() == "inner") {
            self.syntax(id, " WHERE ");
            if self.row_test(test, 0)?.tag != "Bool" {
                return None;
            }
        }
        self.list_sizes(id, &table, &sizes, sizes.len() as i64, None)?;
        self.syntax(id, ")");
        self.tables.insert(id.clone(), table);
        Some(())
    }
    /// A backward asof JOIN after `FROM <l> AS "l"`, as one stage writes it
    /// (`project_duckdb_sql.rs`, `asof`): DuckDB's ASOF picks the latest (keys, time) of
    /// `"m"`, the distinct (keys, time) of the joined rows that some earlier row can choose,
    /// and a JOIN back returns every joined row of those, so every tied row stays. `"x"` and
    /// `"e"` read the joined and earlier inputs again; `columns` names their held columns.
    fn asof(
        &mut self,
        j: &ProjectSQLJoin,
        kind: &str,
        (earlier, joined): (&IdRef, &IdRef),
        columns: &HashMap<IdRef, String>,
    ) -> Option<()> {
        let v = self.values;
        let id = &j.r#ref;
        let row = latest_row(
            v.ast,
            &v.plan,
            j,
            |a, b| matches!((self.slot(a), self.slot(b)), (Some(a), Some(b)) if a.0 == b.0),
        )?;
        let any = &row.any.r#ref;
        let (time, keys) = row.sides.split_last()?;
        // Each key's fields compare as one type; the times are two Dates or two Timestamps.
        for (n, (e, r)) in row.sides.iter().enumerate() {
            let (a, b) = (self.slot(e)?.1.shape, self.slot(r)?.1.shape);
            if !a.compatible(&b)
                || data_column(&a.tag)
                || (n == keys.len() && !matches!(a.tag.as_str(), "Date" | "Timestamp" | "Instant"))
            {
                return None;
            }
        }
        let name = |n: usize| {
            if n == keys.len() {
                "\"t\"".to_owned()
            } else {
                format!("\"k{n}\"")
            }
        };
        self.syntax(id, &format!(" ASOF {kind} JOIN (SELECT DISTINCT "));
        for (n, (_, r)) in row.sides.iter().enumerate() {
            self.comma(any, n);
            self.again(r, "x", &row.later[n].right, columns)?;
            self.syntax(any, &format!(" AS {}", name(n)));
        }
        self.syntax(any, " FROM ");
        self.relation(joined)?;
        self.syntax(any, " AS \"x\" INNER JOIN (SELECT ");
        for (n, (e, _)) in keys.iter().enumerate() {
            self.again(e, "e", &row.later[n].left, columns)?;
            self.syntax(any, &format!(" AS {}, ", name(n)));
        }
        self.syntax(any, "max(");
        self.again(&time.0, "e", &row.later[keys.len()].left, columns)?;
        self.syntax(any, ") AS \"hi\" FROM ");
        self.relation(earlier)?;
        self.syntax(any, " AS \"e\" WHERE ");
        for (n, (e, _)) in row.sides.iter().enumerate() {
            if n > 0 {
                self.syntax(any, " AND ");
            }
            self.again(e, "e", &row.later[n].left, columns)?;
            self.syntax(any, " IS NOT NULL");
        }
        if !keys.is_empty() {
            self.syntax(any, " GROUP BY ");
            for (n, (e, _)) in keys.iter().enumerate() {
                self.comma(any, n);
                self.again(e, "e", &row.later[n].left, columns)?;
            }
        }
        self.syntax(any, ") AS \"lb\" ON ");
        for (n, (_, r)) in row.sides.iter().enumerate() {
            if n > 0 {
                self.syntax(any, " AND ");
            }
            self.again(r, "x", &row.later[n].right, columns)?;
            let bound = if n == keys.len() {
                " <= \"lb\".\"hi\"".to_owned()
            } else {
                format!(" = \"lb\".{}", name(n))
            };
            self.syntax(any, &bound);
        }
        self.syntax(id, ") AS \"m\" ON ");
        // Each test in written order: in the ASOF the earlier field against "m", in the JOIN
        // back the joined field.
        for back in [false, true] {
            if back {
                self.syntax(id, &format!(" {kind} JOIN "));
                self.relation(joined)?;
                self.syntax(id, " AS \"r\" ON ");
            }
            for (n, test) in row.tests.iter().enumerate() {
                if n > 0 {
                    self.syntax(id, " AND ");
                }
                let ((e, r), first) = (&row.sides[n], row.earlier_first[n]);
                let (earlier_operand, joined_operand) = if first {
                    (&test.left, &test.right)
                } else {
                    (&test.right, &test.left)
                };
                let (port, read, other) = if back {
                    (r, joined_operand, earlier_operand)
                } else {
                    (e, earlier_operand, joined_operand)
                };
                let operator = match (back || n < keys.len(), first) {
                    (true, _) => " = ",
                    (false, true) => " >= ",
                    (false, false) => " <= ",
                };
                let column = format!("\"m\".{}", name(n));
                if first != back {
                    self.read(port, read)?;
                    self.syntax(&test.r#ref, operator);
                    self.part(other, "identifier", "column", column);
                } else {
                    self.part(other, "identifier", "column", column);
                    self.syntax(&test.r#ref, operator);
                    self.read(port, read)?;
                }
            }
        }
        Some(())
    }
    /// A read of an input field in another scope of its input, as its clause reads it.
    fn again(
        &mut self,
        field: &IdRef,
        alias: &str,
        owner: &IdRef,
        columns: &HashMap<IdRef, String>,
    ) -> Option<()> {
        let name = columns.get(field)?;
        self.part(owner, "identifier", "column", format!("\"{alias}\".{name}"));
        Some(())
    }
    fn set(&mut self, def: &ProjectSQLDefinition, last: bool) -> Option<()> {
        use crate::_project::project_sql_emission_sets::{KIND_SPELLING, QUANTIFIER_SPELLING};
        use pietto_ast::ast_nodes::{SetOperationKind as K, SetOperationQuantifier as Q};
        let p = &self.values.plan;
        let body = p.set_bodies.iter().find(|s| s.definition == def.r#ref)?;
        let id = &body.r#ref;
        if body.operands.len() < 2
            || body.fold != "source_order_left_fold"
            || body.columns.len() != def.exports.len()
        {
            return None;
        }
        let recursive = body.kind == K::RecursiveUnion;
        let width = def.exports.len() / 2;
        let distances = recursive && def.exports.len() > 2 * width;
        if recursive
            && (last
                || body.quantifier != Q::Distinct
                || body.operands.len() != 2
                || pietto_ast::syntax_admission::recursive_width(def.exports.len()).is_none())
        {
            return None;
        }
        let table = format!("\"s{}\"", id.position);
        if !last {
            self.cte(id, &table, vec![]);
        } else if !self.ctes.is_empty() {
            self.syntax(id, " ");
        }
        let mut shapes: Vec<Option<Shape>> = vec![None; def.exports.len()];
        self.statement.width = self.statement.width.max(def.exports.len() as i64);
        for _ in 2..body.operands.len() {
            self.syntax(id, "(");
        }
        for (i, key) in body.operands.iter().enumerate() {
            let op = p
                .set_operands
                .iter()
                .find(|o| o.r#ref == *key && o.body == *id)?;
            if op.fields.len() != def.exports.len() {
                return None;
            }
            if i > 0 {
                self.part(
                    id,
                    "syntax",
                    "set_operation",
                    format!(
                        " {} {} ",
                        KIND_SPELLING(body.kind),
                        QUANTIFIER_SPELLING(body.quantifier)
                    ),
                );
            }
            self.syntax(key, "SELECT ");
            let mut written = 0;
            let mut edges = Vec::new();
            for (n, (input, out)) in op.fields.iter().zip(&def.exports).enumerate() {
                if !self.writes(&out.r#ref) {
                    continue;
                }
                let f = p
                    .set_inputs
                    .iter()
                    .find(|f| f.r#ref == *input && f.operand == *key && f.position == n as i64)?;
                self.comma(key, written);
                written += 1;
                let start = self.statement.code.len();
                // An Int, or a Decimal of other places, in the type of its column (T4).
                let column = out.field.evidence.resolved_type.digits.0;
                let column = column.map(|own| (own.precision, own.scale));
                // An operand that is only None there gives a NULL, which DuckDB types as the
                // column of the others.
                let mut shape = if distances && n == 2 * width && i == 1 {
                    let bound = self.slot(&f.binding.r#ref)?.1.shape;
                    if bound.tag != "Int" || bound.nullable {
                        return None;
                    }
                    edges.push((&f.binding.r#ref, input));
                    self.part(
                        input,
                        "identifier",
                        "column",
                        format!("{}.\"e{}\"", table, out.r#ref.position),
                    );
                    self.syntax(input, " + 1");
                    bound
                } else if recursive && (width..2 * width).contains(&n) {
                    if (i == 0) != untyped_none(&f.evidence) {
                        return None;
                    }
                    if i == 1 {
                        edges.push((&f.binding.r#ref, input));
                    }
                    // The join consumes the edge key, which never distinguishes visited rows.
                    let kind = out.field.evidence.resolved_type.name.as_str();
                    let typed = match kind {
                        "Int" => "CAST(NULL AS BIGINT)",
                        "Text" => "CAST(NULL AS VARCHAR)",
                        _ => return None,
                    };
                    self.part(input, "literal", "literal", typed);
                    Shape::new(kind, true)
                } else if untyped_none(&f.evidence) {
                    self.part(input, "literal", "literal", "NULL");
                    let mut none = Shape::new(&out.field.evidence.resolved_type.name, true);
                    none.decimal = column;
                    none
                } else {
                    self.read(&f.binding.r#ref, input)?
                };
                if column.map(|(_, scale)| scale) != shape.decimal.map(|(_, scale)| scale) {
                    self.converted(input, start, &mut shape, column, "CAST(");
                }
                let compares = (body.kind, body.quantifier) != (K::Union, Q::All);
                if shape.tag != out.field.evidence.resolved_type.name
                    || recursive && !matches!(shape.tag.as_str(), "Int" | "Text")
                    || distances && n == 2 * width && (shape.tag != "Int" || shape.nullable)
                    || shape.tag == COLLECTION
                    || compares && unordered(&shape.tag)
                {
                    return None;
                }
                if compares {
                    self.one_zero(input, &shape);
                }
                match shapes.get_mut(n)? {
                    Some(current) => {
                        // Decimals of one scale take the size of the widest, as DuckDB types them.
                        if let (Some((own, scale)), Some((other, same))) =
                            (current.decimal, shape.decimal)
                            && scale == same
                        {
                            (current.units, shape.units) =
                                (current.units(scale), shape.units(scale));
                            current.decimal = Some((own.max(other), scale));
                            shape.decimal = current.decimal;
                        }
                        if !current.compatible(&shape) {
                            return None;
                        }
                        current.nullable = match body.kind {
                            K::Union | K::RecursiveUnion => current.nullable || shape.nullable,
                            K::Except => current.nullable,
                            K::Intersect => current.nullable && shape.nullable,
                        };
                        current.units = hull([&*current, &shape]);
                        current.bounds = current
                            .bounds
                            .zip(shape.bounds)
                            .map(|((lo, hi), (l, h))| (lo.min(l), hi.max(h)));
                    }
                    first => {
                        shape.source = None;
                        shape.source_domain = false;
                        *first = Some(shape);
                    }
                }
                self.syntax(input, " AS ");
                let label = if last {
                    sql::_quoted(&out.identity.name)
                } else {
                    format!("\"e{}\"", out.r#ref.position)
                };
                self.part(input, "identifier", "label", label);
            }
            self.rows_only(key, written, false);
            self.syntax(key, " FROM ");
            self.relation(&op.producer)?;
            if recursive && written != def.exports.len() {
                return None;
            }
            // Each round reads the edges again: `fence` stores them, since a scan of Arrow data costs more
            // than one of a stage.
            if recursive && i == 1 {
                let step = self.tables.get(&op.producer);
                if let Some((name, _, joined)) =
                    (self.ctes.iter_mut()).find(|(name, ..)| Some(name) == step)
                {
                    joined.push(name.clone());
                }
            }
            if !edges.is_empty() {
                self.syntax(id, " INNER JOIN ");
                self.part(id, "identifier", "relation", table.clone());
                self.syntax(id, " ON ");
                for (n, (binding, input)) in edges.into_iter().enumerate() {
                    let depth = n == width;
                    let vertex = def.exports.get(if depth { 2 * width } else { n })?;
                    if n != 0 {
                        self.syntax(id, " AND ");
                    }
                    self.part(
                        id,
                        "identifier",
                        "column",
                        format!("{}.\"e{}\"", table, vertex.r#ref.position),
                    );
                    self.syntax(id, if depth { " < " } else { " = " });
                    if self.read(binding, input)?.tag != vertex.field.evidence.resolved_type.name {
                        return None;
                    }
                }
            }
            if i > 0 && i + 1 < body.operands.len() {
                self.syntax(id, ")");
            }
        }
        let operands = p.set_operands.iter().filter(|o| o.body == *id);
        let rows: Option<Vec<i128>> = operands
            .map(|op| self.rows.get(&op.producer).copied())
            .collect();
        let rows = rows.and_then(|rows| {
            let all = (rows.iter()).try_fold(0_i128, |all, rows| all.checked_add(*rows))?;
            // A step gives each destination once. A walk has fewer steps than vertices, or a limit.
            match (distances, &rows[..]) {
                (true, [_, edges]) => {
                    all.checked_add(edges.checked_mul(all.max(MAX_SOURCE_STEPS as i128))?)
                }
                _ => Some(all),
            }
        });
        self.rows.extend(rows.map(|rows| (def.r#ref.clone(), rows)));
        let mut selected = Vec::new();
        for ((out, key), shape) in def.exports.iter().zip(&body.columns).zip(shapes) {
            // A column that the second pass drops has no shape.
            let Some(shape) = shape else {
                continue;
            };
            selected.push(key.clone());
            if last {
                self.statement.columns.push(OutputColumn {
                    shape,
                    projection: key.clone(),
                    input: None,
                    producer: Some(("set_column", key.clone(), String::new())),
                });
            } else {
                self.slots.insert(
                    out.r#ref.clone(),
                    Slot {
                        name: format!("\"e{}\"", out.r#ref.position),
                        shape,
                    },
                );
            }
        }
        self.boundaries(&def.r#ref, &selected)?;
        if !last {
            self.syntax(id, ")");
            self.tables.insert(def.r#ref.clone(), table);
        }
        Some(())
    }
    fn target(&self, key: &IdRef) -> Option<(&ProjectSQLDefinition, Option<i64>)> {
        let p = &self.values.plan;
        let edge = p.expression_block_uses.iter().find(|u| u.r#ref == *key)?;
        Some((
            p.bindings
                .definitions
                .iter()
                .find(|d| d.r#ref == edge.producer)?,
            edge.edge.column,
        ))
    }
    /// The one column of a relation read; `member` is the value that an `in` looks for there.
    fn subquery(&mut self, key: &IdRef, member: Option<&Shape>) -> Option<Shape> {
        let (target, index) = self.target(key)?;
        if member.is_some() && target.exports.len() != 1 {
            return None;
        }
        let export = target.exports.get(index? as usize)?.r#ref.clone();
        let producer = target.r#ref.clone();
        self.syntax(key, "(SELECT ");
        let start = self.statement.code.len();
        let mut shape = self.read(&export, key)?;
        if let Some(scale) =
            member.and_then(|value| apart(&self.values.decimal_rules, value, &shape))
        {
            let end = self.statement.code.len();
            self.split(key, &[(start..end, shape.clone())], scale);
        }
        self.syntax(key, " FROM ");
        self.relation(&producer)?;
        self.syntax(key, ")");
        shape.nullable = true;
        Some(shape)
    }
    fn block(
        &mut self,
        b: &ProjectSQLSelectBlock,
        def: &ProjectSQLDefinition,
        place: Place,
    ) -> Option<()> {
        let v = self.values;
        let p = &v.plan;
        let id = &b.r#ref;
        let last = matches!(place, Place::Last);
        let outer = std::mem::take(&mut self.arguments);
        let projection = b.kind.value() == "projection";
        let name = format!("\"p{}\"", id.position);
        let mut from = if let Some(input) = p
            .input_uses
            .iter()
            .find(|i| i.r#ref == b.predecessor && i.consumer == def.r#ref)
        {
            &input.producer
        } else {
            &b.predecessor
        };
        // The value of a `let` is written before its stage, whose place depends on it.
        let mut value = None;
        let mut early = None;
        // The column that tells the rows that later conditions keep, for the values that can fail.
        let mut held = None;
        if let Some(l) = self.own_let(b).filter(|_| self.keep.is_some()) {
            let start = self.statement.code.len();
            let moved = self.moved.iter().position(|(_, port)| *port == l.port);
            let shape = match moved.map(|at| self.moved.remove(at)) {
                Some((_, port)) => self.read(&port, &l.r#ref)?,
                None => self.stage_value(b, from, &l.port)?,
            };
            let mut code = self.statement.code.split_off(start);
            let tests = match fails(&code) && !matches!(place, Place::Inside(_)) {
                true => self.late_tests(b, def)?,
                false => Late::default(),
            };
            // The conditions of the query itself stand in the SELECT of the value, where they can.
            let own =
                tests.held.is_empty() && !tests.is_later && (can_fail(&code) || !tests.is_empty());
            let own = own.then(|| self.early_filter(b, &place));
            if let Some((filter, lets)) = own.flatten() {
                self.passed.clear();
                for l in lets {
                    self.early_let(l, from)?;
                    from = &l.port;
                    if self.selects(from) {
                        self.moved.push((def.r#ref.clone(), from.clone()));
                    }
                }
                early = Some(filter);
            } else if !tests.is_empty() {
                let column = self.hold(id, &tests, from, std::slice::from_ref(&l.port))?;
                from = id;
                if let Some(column) = column {
                    code = self.where_held(id, &column, code);
                }
            }
            value = Some((l.port.clone(), code, shape));
        } else if projection && self.keep.is_some() && !matches!(place, Place::Inside(_)) {
            let failing = self.failing_outputs(b)?;
            if !failing.is_empty() {
                let tests = self.late_tests(b, def)?;
                if !tests.is_empty() {
                    held = self.hold(id, &tests, from, &failing)?;
                    from = id;
                }
            }
        }
        match place {
            Place::Stage => {
                // Above an inlined `row_number() = 1` DuckDB reads the table a second time and joins
                // it to the kept rows, which is dearer when most rows are kept: its own name keeps
                // the fence of the stage that numbers.
                let numbers = (p.windows.iter()).any(|w| {
                    w.block == *id && w.function.name == "row_number" && self.writes(&w.result)
                });
                self.cte(id, &name, if numbers { vec![name.clone()] } else { vec![] });
            }
            Place::Last if !self.ctes.is_empty() => self.syntax(id, " "),
            _ => {}
        }
        self.part(id, "syntax", "select", "SELECT ");
        let boundaries: Vec<_> = p
            .result_boundaries
            .iter()
            .filter(|b| b.definition == def.r#ref)
            .collect();
        let distinct = boundaries.iter().find(|b| b.kind.value() == "distinct");
        let mut repeats = None;
        if projection && let Some(d) = distinct {
            repeats = Some(self.statement.code.len());
            self.part(&d.r#ref, "syntax", "distinct", "DISTINCT ");
        }
        let (mut selected, mut shown) = (Vec::new(), Vec::new());
        let (mut sizes, mut collects) = (Vec::new(), false);
        self.statement.width = self
            .statement
            .width
            .max(b.exports.len().max(b.inputs.len()) as i64);
        let mut written = 0;
        for (i, out) in b.exports.iter().enumerate() {
            if !self.selects(out) {
                continue;
            }
            self.comma(id, written);
            written += 1;
            let at = self.statement.code.len();
            let (shape, label, read) = if projection {
                let export = def.exports.get(i)?;
                if export.r#ref != *out {
                    return None;
                }
                let mut col = self.projection(out)?;
                if let Some(column) = &held
                    && fails(&self.statement.code[at..])
                {
                    let code = self.statement.code.split_off(at);
                    let code = self.where_held(id, column, code);
                    self.statement.code.extend(code);
                }
                // An equality of the `on` of an INNER JOIN keeps no NULL of the fields it compares.
                col.shape.nullable &=
                    export.field.effective_nullability != ProjectRowFieldNullability::NonNull;
                let shape = col.shape.clone();
                let read = match &self.statement.code[at..] {
                    [column] if column.role == "column" => Some(column.text.to_string()),
                    _ => None,
                };
                let expected = &export.field.evidence.resolved_type;
                if shape.list.is_some() != expected.nested.is_some()
                    || shape.list.is_none()
                        && shape.tag != expected.name
                        && expected.kind != ProjectResolvedTypeKind::Unknown
                    || (shape.tag == "Decimal") != shape.decimal.is_some()
                {
                    return None;
                }
                if distinct.is_some() {
                    if shape.list.is_none() && unordered(&shape.tag) {
                        let row = p.projections.iter().find(|row| row.export == *out);
                        let site = row.and_then(|row| projection_site_span(v.ast, &row.site));
                        return self.within(7.0, &col.projection, site, |_| None);
                    }
                    self.one_zero(out, &shape);
                }
                if last || distinct.is_some() {
                    self.whole(&shape);
                }
                selected.push(col.projection.clone());
                if last {
                    self.statement.columns.push(col);
                }
                (
                    shape,
                    if last {
                        sql::_quoted(&export.identity.name)
                    } else {
                        format!("\"e{}\"", out.position)
                    },
                    read,
                )
            } else {
                let shape = match value.take_if(|(port, ..)| port == out) {
                    Some((_, code, shape)) => {
                        self.statement.code.extend(code);
                        shape
                    }
                    None => self.stage_value(b, from, out)?,
                };
                (shape, format!("\"f{}\"", out.position), None)
            };
            let float = (shape.tag == "Float").then(|| self.statement.code[at..].to_vec());
            self.syntax(out, " AS ");
            self.part(out, "identifier", "label", label.as_str());
            if self.sizes.is_some() && shape.list.is_some() {
                collects |= !self.size.is_empty();
                sizes.push(self.list_size(out, at, &label, b.kind.value() == "aggregate")?);
            }
            shown.push((label.clone(), read, float));
            self.slots.insert(out.clone(), Slot { name: label, shape });
        }
        if collects && let Some((_, _, joined)) = self.ctes.last_mut() {
            // A size statement reads the stage before this one for the list and again for the
            // bytes: inlined, each more stage that collects would double the work. Any other
            // stage has the fence of the emitted statement, or a row that a later query leaves
            // out could take memory or fail here and not there.
            joined.push(name.clone());
        }
        let moved = self.moved.clone();
        for (_, port) in moved.iter().filter(|(own, _)| *own == def.r#ref) {
            self.comma(id, written);
            written += 1;
            self.read(port, id)?;
            self.syntax(id, " AS ");
            let label = format!("\"f{}\"", port.position);
            self.part(id, "identifier", "label", label);
        }
        self.rows_only(id, written, b.kind.value() == "aggregate");
        if projection && p.collects.iter().any(|c| c.producer == def.r#ref) {
            let inside = matches!(place, Place::Inside(_));
            self.collected_order(&def.r#ref, &selected, &shown, inside)?;
        }
        self.syntax(id, " FROM ");
        let alias = format!(" AS \"{}\"", self.alias);
        let arguments = std::mem::replace(&mut self.arguments, outer);
        for (i, (name, argument)) in arguments.iter().enumerate() {
            // Two reads of a Float ask for its sign.
            if arguments[..i].iter().any(|(known, _)| known == name) {
                continue;
            }
            self.syntax(id, if i == 0 { "(SELECT *, " } else { ", " });
            self.copy(argument);
            self.syntax(id, " AS ");
            self.part(id, "identifier", "label", name.as_str());
        }
        if !arguments.is_empty() {
            self.syntax(id, " FROM ");
        }
        if let Place::Inside(Some(before)) = &place {
            self.copy(before);
        } else {
            self.relation(from)?;
        }
        if !arguments.is_empty() {
            self.syntax(from, &format!("{alias})"));
        }
        self.syntax(from, &alias);
        if let Some(filter) = early {
            // The condition reads the stage before, not the columns of this one.
            let own = b.exports.iter();
            let own = Vec::from_iter(own.filter_map(|out| self.slots.remove_entry(out)));
            self.filter(&filter)?;
            self.slots.extend(own);
            self.filtered.insert(filter);
        }
        if matches!(b.kind.value(), "where" | "satisfying" | "qualify")
            && !self.filtered.contains(id)
        {
            self.filter(id)?;
        }
        for a in p.aggregations.iter().filter(|a| a.block == *id) {
            let sets = &a.sets[..];
            let (open, apart) = sets_spelling(a.keys.len(), sets);
            for (i, key) in a.keys.iter().enumerate() {
                if i == 0 {
                    self.syntax(id, " GROUP BY ");
                    if !sets.is_empty() {
                        self.syntax(id, open);
                    }
                } else if sets.is_empty() || !apart {
                    self.syntax(id, ", ");
                }
                let k = p.group_keys.iter().find(|k| k.r#ref == *key)?;
                let at = self.statement.code.len();
                self.within(7.2, key, group_key_site(v.ast, k), |s| {
                    let shape = s.read(&k.input, key)?;
                    s.whole(&shape);
                    (shape.list.is_some() || !unordered(&shape.tag)).then_some(())
                })?;
                if !sets.is_empty() && apart {
                    self.statement.code.truncate(at);
                }
            }
            for (i, set) in sets.iter().enumerate().filter(|_| apart) {
                self.syntax(id, if i == 0 { "(" } else { ", (" });
                for (i, place) in set.iter().enumerate() {
                    self.comma(id, i);
                    let key = a.keys.get(*place)?;
                    let k = p.group_keys.iter().find(|k| k.r#ref == *key)?;
                    self.read(&k.input, key)?;
                }
                self.syntax(id, ")");
            }
            if !sets.is_empty() {
                self.syntax(id, ")");
            }
        }
        // A stage that only reads one list on holds no more of it than the stage before.
        if collects || sizes.len() > 1 {
            let carried = if collects { 0 } else { sizes.len() as i64 };
            self.list_sizes(id, &name, &sizes, carried, repeats)?;
        }
        if projection {
            self.boundaries(&def.r#ref, &selected)?;
        }
        if matches!(place, Place::Stage) {
            self.syntax(id, ")");
        }
        let stage = p.aggregations.iter().find(|a| a.block == *id);
        let sets = stage.map_or(&[][..], |stage| &stage.sets);
        if matches!(place, Place::Stage) && self.joined.contains(from) {
            let bare = shown.iter().all(|(_, read, _)| read.is_some());
            if projection && boundaries.is_empty() && bare {
                self.joined.insert(def.r#ref.clone());
            } else if b.kind.value() == "where" {
                self.joined.insert(id.clone());
            }
        }
        let rows = (self.rows.get(from)).map(|rows| grouping::most_groups(sets, *rows));
        self.rows.extend(rows.map(|rows| (id.clone(), rows)));
        self.tables.insert(id.clone(), name.clone());
        if projection {
            self.rows.extend(rows.map(|rows| (def.r#ref.clone(), rows)));
            self.tables.insert(def.r#ref.clone(), name);
        }
        Some(())
    }
    /// What `write` gives, inside a CASE or a SELECT if `cased`.
    fn in_case<T>(&mut self, cased: bool, write: impl FnOnce(&mut Self) -> T) -> T {
        let outer = self.cased;
        self.cased |= cased;
        let written = write(self);
        self.cased = outer;
        written
    }
    /// The SQL of a value, which stands nowhere yet.
    fn apart(&mut self, id: &IdRef) -> Option<Vec<Fragment>> {
        let start = self.statement.code.len();
        self.expression(id, 1)?;
        Some(self.statement.code.split_off(start))
    }
    /// A condition. DuckDB tests one that reads another relation after one that can fail, whose value it
    /// then computes for a row that the first removes. So the first stands in a CASE around it, beside
    /// those that only compare fields, which can still come first.
    ///
    /// DuckDB finds no row by a test in a CASE, and joins a relation that one reads before it asks the
    /// CASE. So where it has rows to find (`finds`) or a test reads a relation, `all_of` writes the tests,
    /// first those that lead. Where none does, the CASE of `logical` stays, but not around a test that
    /// `is_exposed` in it.
    fn condition(&mut self, id: &IdRef, depth: usize, finds: bool) -> Option<Shape> {
        let tests = self.operands(id, "and");
        if self.is_ordered(&tests)? {
            return self.ordered(id, &tests);
        }
        if self.probing || !tests.iter().skip(1).any(|test| self.needs_guard(test)) {
            return self.expression(id, depth);
        }
        let codes = self.probed(&tests)?;
        if !finds && !codes.iter().any(|code| reads_query(code)) {
            return self.row_test(id, depth);
        }
        let (first, others): (Vec<_>, Vec<_>) = (tests.iter().zip(&codes).enumerate())
            .partition(|(i, (test, code))| self.leads(*i, test, code));
        if first.is_empty() && !self.is_exposed(&tests, &codes) {
            return self.expression(id, depth);
        }
        let tests = first.into_iter().chain(others);
        let tests = tests.map(|(_, (test, _))| test.clone());
        self.all_of(id, &tests.collect::<Vec<_>>())
    }
    /// A condition over rows of which DuckDB looks for none, such as those of a list.
    fn row_test(&mut self, id: &IdRef, depth: usize) -> Option<Shape> {
        let tests = self.operands(id, "and");
        if self.probing || tests.len() < 2 {
            return self.expression(id, depth);
        }
        let codes = self.probed(&tests)?;
        if !self.is_exposed(&tests, &codes) {
            return self.expression(id, depth);
        }
        self.in_order(id, &tests, None)?;
        Some(Shape::new("Bool", true))
    }
    /// Whether the CASE of `logical` would run a test that can fail for a row that an earlier one leaves
    /// out: with a None there it does, and DuckDB joins a relation before it asks the CASE.
    fn is_exposed(&self, tests: &[IdRef], codes: &[Vec<Fragment>]) -> bool {
        let v = self.values;
        let has_none = |value: &E| value.value_type().nullability != EffectiveNullability::NonNull;
        let is_nullable = |test: &IdRef| match v.expression(test) {
            // The type of a `matches` does not tell whether one of its two texts can be None.
            test if callee_name(test) == Some("matches") => {
                (_operands(v.ast, test).iter()).any(|text| has_none(v.expression(text)))
            }
            test => has_none(test),
        };
        (codes.iter().enumerate().skip(1))
            .filter(|(_, code)| fails(code))
            .any(|(i, code)| reads_query(code) || tests.iter().take(i).any(is_nullable))
    }
    /// Whether a test can stand before the others in no CASE: it can run for any row, or it is an equality
    /// of two relations and the first test, since no test keeps a row from that one.
    fn leads(&self, i: usize, test: &IdRef, code: &[Fragment]) -> bool {
        let is_key = || {
            self.finds_few(self.values.expression(test)) && reads_two(code) && !reads_query(code)
        };
        is_sure(code) || i == 0 && is_key()
    }
    /// The SQL of each test, with the conditions in it as `expression` writes them.
    fn probed(&mut self, tests: &[IdRef]) -> Option<Vec<Vec<Fragment>>> {
        self.probing = true;
        let codes = tests.iter().map(|test| self.apart(test)).collect();
        self.probing = false;
        codes
    }
    /// Whether DuckDB would run one of these that `is_guarded` before one that reads another relation.
    fn is_ordered(&mut self, tests: &[IdRef]) -> Option<bool> {
        if self.probing || tests.len() < 2 {
            return Some(false);
        }
        let mut reads = false;
        for test in tests {
            self.probing = true;
            let code = self.apart(test);
            self.probing = false;
            let code = code?;
            if reads && is_guarded(&code) {
                return Some(true);
            }
            reads |= reads_query(&code);
        }
        Some(false)
    }
    /// The conjuncts of a condition that no earlier stage tests in its place.
    fn rest(&self, predicate: &IdRef) -> Vec<IdRef> {
        let mut tests = self.operands(predicate, "and");
        tests.retain(|test| !self.early.contains(test));
        tests
    }
    /// Tests that stand in one WHERE without the `and`s between them. DuckDB runs one that compares a
    /// value with a constant after the others, so each that `is_guarded` has those before it in a CASE.
    fn all_of(&mut self, id: &IdRef, tests: &[IdRef]) -> Option<Shape> {
        let start = self.statement.code.len();
        for (i, test) in tests.iter().enumerate() {
            if i > 0 {
                self.syntax(id, " AND ");
            }
            let own = self.statement.code.len();
            if self.expression(test, 1)?.tag != "Bool" {
                return None;
            }
            if i > 0 && is_guarded(self.statement.code.get(own..)?) {
                self.statement.code.truncate(start);
                return self.ordered(id, tests);
            }
        }
        Some(Shape::new("Bool", true))
    }
    fn ordered(&mut self, id: &IdRef, tests: &[IdRef]) -> Option<Shape> {
        let codes = self.probed(tests)?;
        // `in_order` writes those before the last one that has a CASE into it.
        let last = (codes.iter()).rposition(|code| fails(code) && !reads_query(code));
        let joined = (codes.iter()).position(|code| fails(code) && reads_query(code));
        let mut is_late = false;
        for (i, (test, code)) in tests.iter().zip(&codes).enumerate() {
            let comes_first = self.is_plain(test) || Some(i) < last && self.leads(i, test, code);
            // The CASE holds these too. A statement past a limit has each of them there alone.
            if comes_first && self.values.early {
                self.expression(test, 1)?;
                self.syntax(id, " AND ");
            } else {
                is_late |= Some(i) < joined;
            }
        }
        // There DuckDB would join the relation that one of them reads before it asks any other. So those
        // before it stand in front of the CASE too.
        if let Some(joined) = joined.filter(|joined| is_late && Some(*joined) < last) {
            self.in_order(id, tests.get(..joined)?, None)?;
            self.syntax(id, " AND ");
        }
        self.in_order(id, tests, None)?;
        Some(Shape::new("Bool", true))
    }
    /// All of `tests`, each that can fail in a CASE of those before it. One that reads a relation has none in
    /// a WHERE: DuckDB joins the relation before it asks a CASE, and after the tests beside it that read none.
    /// `tried`: in a SELECT, between these two texts where a TRY takes it, for a row that an earlier condition
    /// removes: it reads no relation and has no error of Pietto's in it.
    fn in_order(&mut self, owner: &IdRef, tests: &[IdRef], tried: Option<[&str; 2]>) -> Option<()> {
        let start = self.statement.code.len();
        for (i, test) in tests.iter().enumerate() {
            let mut own = self.in_case(true, |s| s.apart(test))?;
            if let Some([open, close]) = tried.filter(|_| fails(&own) && takes_try(&own)) {
                let at = self.statement.code.len();
                self.syntax(owner, open);
                self.statement.code.extend(own);
                self.syntax(owner, close);
                own = self.statement.code.split_off(at);
            } else if i > 0 && fails(&own) && (tried.is_some() || !reads_query(&own)) {
                let before = self.statement.code.split_off(start);
                self.syntax(owner, "CASE WHEN ");
                self.statement.code.extend(before);
                self.syntax(owner, " THEN ");
                self.statement.code.extend(own);
                self.syntax(owner, " END");
                self.guard(test, tests.get(..i)?);
                continue;
            }
            if i > 0 {
                self.syntax(owner, " AND ");
            }
            self.statement.code.extend(own);
        }
        Some(())
    }
    /// Notes that a test or a value stands in a CASE of `tests`.
    fn guard(&mut self, id: &IdRef, tests: &[IdRef]) {
        let guards = self.guards.entry(id.clone()).or_default();
        guards.extend(tests.iter().cloned());
    }
    /// Whether the statement can need one of `values` for a row whose test fails: another condition reads the
    /// value, by which it could remove the row first.
    fn needs_values(&mut self, values: &[IdRef]) -> bool {
        let plan = &self.values.plan;
        let edges = self.edges.get_or_insert_with(|| edges(plan, None));
        let filters = plan.filters.iter().map(|filter| &filter.predicate);
        let joins = plan.joins.iter().filter_map(|join| join.on.as_ref());
        let lists = plan.unnests.iter().map(|unnest| &unnest.source);
        let read = edges.read(filters.chain(joins).chain(lists), |_| false);
        values.iter().any(|value| read.contains(value))
    }
    /// Whether a test only compares fields of the row.
    fn is_plain(&self, test: &IdRef) -> bool {
        let mut pending = vec![test.clone()];
        while let Some(id) = pending.pop() {
            if matches!(self.values.expression(&id), E::ProjectSQLAny(_)) {
                return false;
            }
            pending.extend(self.parts(&id));
        }
        self.certain(self.values.expression(test), &mut |_| true)
    }
    fn parts(&self, id: &IdRef) -> impl Iterator<Item = IdRef> {
        let operands = self.values.plan.operands.iter();
        let test = match self.values.expression(id) {
            E::ProjectSQLAny(any) => Some(any.predicate.clone()),
            _ => None,
        };
        (operands
            .filter(|o| o.parent == *id)
            .map(|o| o.child.clone()))
        .chain(test)
    }
    /// The conditions of later stages that hold for each row of the stage `b` that the statement
    /// shows, and that read what the stage reads. DuckDB can compute a value of `b` that can fail before
    /// one that can fail itself or that reads another relation; there are none where it does not.
    fn late_tests(
        &mut self,
        b: &ProjectSQLSelectBlock,
        def: &ProjectSQLDefinition,
    ) -> Option<Late> {
        // Two reads of a relation share a slot. Only one passes through this stage's input.
        let inputs = b.inputs.iter().filter(|port| self.slot(port).is_some());
        let inputs: HashSet<_> = inputs.cloned().collect();
        let (mut found, mut is_late, mut is_next) = (Late::default(), false, true);
        let (later, is_whole) = self.later_conditions(b, def);
        if !later.is_empty() && self.passed.is_empty() {
            let p = &self.values.plan;
            let rows = p.projections.iter().filter_map(|row| {
                let read = self.values.expression(&row.expression).port()?;
                Some((row.export.clone(), read.clone()))
            });
            let groups = p.aggregate_projections.iter();
            let groups = groups.map(|row| (row.export.clone(), row.input.clone()));
            let windows = p.window_projections.iter();
            let windows = windows.map(|row| (row.export.clone(), row.input.clone()));
            self.passed = rows.chain(groups).chain(windows).collect();
        }
        let mut unwritten = Vec::new();
        let tests: Vec<_> = (later.into_iter())
            .map(|(test, after)| {
                let mut reads = Vec::new();
                let is_known = self.reads_only(&test, &inputs, &mut reads);
                let is_written = reads.is_empty();
                unwritten.append(&mut reads);
                (test, after, is_known, is_known && is_written)
            })
            .collect();
        let first = unwritten.into_iter().map(|read| (def.r#ref.clone(), read));
        self.wanted.extend(first);
        // DuckDB takes a condition on the value itself down to one that can fail, and tests either first.
        let is_free = is_whole && tests.iter().all(|(_, _, is_known, _)| *is_known);
        for (test, after, _, is_usable) in tests {
            // No row is gone between the stage and the test but by the tests before it.
            is_next &= is_usable && after <= After::Query;
            if !is_usable {
                continue;
            }
            let code = self.apart(&test)?;
            let is_plain = self.is_plain(&test);
            if after == After::Asof || !is_plain {
                is_late = true;
                found.is_later |= after > After::Own;
            }
            // To DuckDB, any that calculates can fail.
            // Even a non-failing IN or ANY beside a let can run after the reader's
            // condition on that let. Have the CASE ask the test before computing it.
            let beside = after == After::Own && !is_free;
            let is_sure = is_plain || !beside && reads_query(&code) && !fails(&code);
            if is_sure || is_free && (is_next || !fails(&code)) {
                found.early.push(test);
            } else if is_next || takes_try(&code) {
                found.held.push(test);
            }
        }
        if !is_late {
            found = Late::default();
        }
        if found.is_empty() {
            self.passed.clear();
        }
        Some(found)
    }
    /// Whether a test reads no field of its row but these, by the ports that hold them. `unwritten` takes
    /// the relations that it reads and that the statement does not have yet.
    fn reads_only(
        &self,
        test: &IdRef,
        inputs: &HashSet<IdRef>,
        unwritten: &mut Vec<IdRef>,
    ) -> bool {
        let mut pending = vec![test.clone()];
        while let Some(id) = pending.pop() {
            let expression = self.values.expression(&id);
            let read = match expression {
                E::ProjectSQLAny(e) => Some(&e.r#use),
                E::ProjectSQLRelationExists(e) => Some(&e.r#use),
                E::ProjectSQLRelationScalar(e) => Some(&e.r#use),
                E::ProjectSQLRelationMembership(e) => Some(&e.r#use),
                _ => None,
            };
            if let Some((read, _)) = read.and_then(|read| self.target(read))
                && !self.tables.contains_key(&read.r#ref)
            {
                unwritten.push(read.r#ref.clone());
            }
            match expression {
                E::ProjectSQLAnyReference(field) if field.port.is_none() => {}
                E::ProjectSQLCapturedField(_) => return false,
                _ => match expression.port() {
                    Some(port) => {
                        if !self.carried_ports(port).any(|p| inputs.contains(p)) {
                            return false;
                        }
                    }
                    None => pending.extend(self.parts(&id)),
                },
            }
        }
        true
    }
    /// The conditions after the stage `b` of `def`, down to one whose rows are no longer those of `b`:
    /// groups, windows, a `distinct`, a `limit`, a set, a relation that is read twice or whose row an
    /// outer JOIN can leave out. With them, whether they are all that the statement has.
    fn later_conditions(
        &self,
        b: &ProjectSQLSelectBlock,
        def: &ProjectSQLDefinition,
    ) -> (Vec<(IdRef, After)>, bool) {
        let v = self.values;
        let p = &v.plan;
        let (mut place, mut is_whole) = (After::Own, true);
        let (mut found, mut definition, mut start) = (Vec::new(), &def.r#ref, Some(&b.r#ref));
        loop {
            let blocks = (p.blocks.iter()).filter(|block| block.definition == *definition);
            let after = blocks.skip_while(|block| start.is_some_and(|start| block.r#ref != *start));
            for block in after.skip(usize::from(start.is_some())) {
                match block.kind.value() {
                    "where" => {
                        // A let can drop columns after filtering. Across a JOIN the other input
                        // may have applied the filter, so this input still needs its own guard.
                        let same_path = place < After::Join;
                        if same_path && self.filtered.contains(&block.r#ref) {
                            continue;
                        }
                        let filter = filter_of(p, &block.r#ref);
                        let tests = filter.iter().flat_map(|f| {
                            if same_path {
                                self.rest(&f.predicate)
                            } else {
                                self.operands(&f.predicate, "and")
                            }
                        });
                        found.extend(tests.map(|test| (test, place)));
                    }
                    "let" | "projection" => {}
                    _ => return (found, false),
                }
            }
            // A subquery's predicate can be the only reader, with no input use.
            if (p.expression_block_uses.iter()).any(|u| u.producer == *definition) {
                return (found, false);
            }
            let uses = p.input_uses.iter().filter(|i| i.producer == *definition);
            let input = match uses.collect::<Vec<_>>()[..] {
                [] => return (found, is_whole),
                [input] => input,
                _ => return (found, false),
            };
            let consumer = &input.consumer;
            let ends = p
                .result_boundaries
                .iter()
                .any(|b| b.definition == *definition)
                || p.set_bodies.iter().any(|set| set.definition == *consumer)
                || p.unnests
                    .iter()
                    .any(|unnest| unnest.definition == *consumer)
                || p.collects
                    .iter()
                    .any(|c| c.producer == *definition || c.producer == *consumer);
            let joins = p.joins.iter().filter(|j| j.definition == *consumer);
            let is_asof = |j: &ProjectSQLJoin| v.ast.get(j.source.source.r#use.clause).asof;
            // A LEFT or an asof JOIN keeps or drops a row of an earlier input as it is.
            let (outer, inner): (Vec<_>, Vec<_>) = (joins.map(|j| &**j))
                .partition(|j| is_asof(j) || !matches!(j.kind.value(), "inner" | "cross"));
            let loses = |j: &&ProjectSQLJoin| {
                let joined = v.inputs.get(&j.inputs.1);
                joined.is_none_or(|joined| joined.binding_use.as_ref() == Some(&input.r#ref))
                    || !matches!(j.kind.value(), "inner" | "left")
            };
            if ends || outer.iter().any(loses) {
                return (found, false);
            }
            is_whole &= outer.is_empty();
            place = place.max(match (&outer[..], &inner[..]) {
                ([], []) => After::Query,
                (outer, _) if outer.iter().any(|j| is_asof(j)) => After::Asof,
                _ => After::Join,
            });
            (definition, start) = (consumer, None);
            let on = inner.into_iter().filter_map(|j| j.on.as_ref());
            let tests = on.flat_map(|on| self.operands(on, "and"));
            found.extend(tests.map(|test| (test, place)));
        }
    }
    /// The outputs of the projection `b` that hold an operation that can fail.
    fn failing_outputs(&mut self, b: &ProjectSQLSelectBlock) -> Option<Vec<IdRef>> {
        let mut found = Vec::new();
        let counts = self.statement.counts.len();
        for out in &b.exports {
            let start = self.statement.code.len();
            if self.selects(out) {
                self.projection(out)?;
            }
            if fails(&self.statement.code.split_off(start)) {
                found.push(out.clone());
            }
        }
        self.statement.counts.truncate(counts);
        Some(found)
    }
    /// Writes a stage with the rows of `from` that the early conditions keep, under the ref `id`, and
    /// gives its last column, which tells the rows that compute `values`: those that the others keep and,
    /// where the statement can need a value of them, those that fail one of these.
    fn hold(
        &mut self,
        id: &IdRef,
        late: &Late,
        from: &IdRef,
        values: &[IdRef],
    ) -> Option<Option<String>> {
        let [table, column] = ["h", "held"].map(|name| format!("\"{name}{}\"", id.position));
        self.cte(id, &table, vec![]);
        self.part(id, "syntax", "select", "SELECT ");
        self.syntax(id, "*");
        if !late.held.is_empty() {
            self.syntax(id, ", (");
            // The TRY is None for a row that fails the test.
            let tried = match self.needs_values(values) {
                true => ["coalesce(TRY(", " IS TRUE), TRUE)"],
                false => ["TRY(", ")"],
            };
            self.in_order(id, &late.held, Some(tried))?;
            for value in values {
                self.guard(value, &late.held);
            }
            self.syntax(id, ") IS TRUE AS ");
            self.part(id, "identifier", "label", column.as_str());
        }
        // A moved ANY can run on the whole source before the join removes rows.
        // Keep it above the join and below the value, only over safe inputs and tests.
        let joined = self.joined.contains(from)
            && late.is_later
            && late.held.is_empty()
            && late.early.iter().any(|test| self.holds_any(test))
            && self.settled();
        self.syntax(id, " FROM ");
        if joined {
            self.syntax(id, "(SELECT * FROM ");
        }
        self.relation(from)?;
        if joined {
            self.syntax(id, " OFFSET 0)");
        }
        self.syntax(from, &format!(" AS \"{}\"", self.alias));
        if !late.early.is_empty() {
            self.part(id, "syntax", "where", " WHERE ");
            self.all_of(id, &late.early)?;
        }
        self.passed.clear();
        self.syntax(id, ")");
        self.asked_early(&late.early);
        let rows = self.rows.get(from).copied();
        self.rows.extend(rows.map(|rows| (id.clone(), rows)));
        self.tables.insert(id.clone(), table);
        Some((!late.held.is_empty()).then_some(column))
    }
    /// Takes conditions that a stage has now from the later stages.
    fn asked_early(&mut self, tests: &[IdRef]) {
        self.early.extend(tests.iter().cloned());
        let filters = self.values.plan.filters.iter();
        let moved = filters.filter(|f| self.rest(&f.predicate).is_empty());
        let moved: Vec<_> = moved.map(|f| filter_block(f).clone()).collect();
        self.filtered.extend(moved);
    }
    /// Writes the tests for None of `none_tests` over the last JOIN of a query, in a stage that DuckDB stores.
    fn none_first(&mut self, join: &IdRef, tests: &[IdRef]) -> Option<()> {
        let table = format!("\"n{}\"", join.position);
        self.cte(join, &table, vec![table.clone()]);
        self.part(join, "syntax", "select", "SELECT ");
        self.syntax(join, "* FROM ");
        self.relation(join)?;
        self.syntax(join, " AS \"r\"");
        self.part(join, "syntax", "where", " WHERE ");
        self.all_of(join, tests)?;
        self.syntax(join, ")");
        self.asked_early(tests);
        self.tables.insert(join.clone(), table);
        Some(())
    }
    /// A value that is computed only where the column of `hold` says so.
    fn where_held(&mut self, id: &IdRef, column: &str, value: Vec<Fragment>) -> Vec<Fragment> {
        let start = self.statement.code.len();
        self.syntax(id, "CASE WHEN ");
        self.part(id, "identifier", "column", column);
        self.syntax(id, " THEN ");
        self.statement.code.extend(value);
        self.syntax(id, " END");
        self.statement.code.split_off(start)
    }
    /// Whether the rows of the stage `id` are those of one table, with no JOIN, group or window below it.
    /// A captured let finds its rows by those that read it.
    fn reads_one_table(&self, id: &IdRef) -> bool {
        let p = &self.values.plan;
        let captures = |inner: &IdRef| p.captures.iter().any(|capture| capture.inner == *inner);
        let mut at = id;
        while let Some(block) = p.blocks.iter().find(|block| block.r#ref == *at) {
            if matches!(block.kind.value(), "aggregate" | "window") || captures(&block.definition) {
                return false;
            }
            let read = (p.input_uses.iter()).find(|read| read.r#ref == block.predecessor);
            at = read.map_or(&block.predecessor, |read| &read.producer);
            // Of another query, the last stage.
            let last = p.blocks.iter().rfind(|block| block.definition == *at);
            at = last.map_or(at, |block| &block.r#ref);
        }
        p.sources.iter().any(|source| source.r#ref == *at)
    }
    /// The condition of the filter stage `id`.
    fn filter(&mut self, id: &IdRef) -> Option<()> {
        let v = self.values;
        let p = &v.plan;
        let f = filter_of(p, id)?;
        self.part(&f.r#ref, "syntax", "where", " WHERE ");
        // A let's rows equal a field of the outer row. DuckDB takes this JOIN away and builds the
        // list of every group that it reads, unless the filter also tests the field alone. That
        // is worth its time where the outer rows are not all those of a table.
        let captured = (conjuncts(v.ast, p, &f.predicate)?.into_iter())
            .filter_map(|test| match test {
                E::ProjectSQLComparison(c) if v.ast.get(c.expression).operator == "==" => {
                    Some([&c.left, &c.right])
                }
                _ => None,
            })
            .flatten()
            .find(|side| match v.expression(side) {
                E::ProjectSQLCapturedField(c) => (self.captured_port(c))
                    .and_then(|port| self.slot(port))
                    .is_some_and(|(_, slot)| !slot.name.starts_with("\"c")),
                _ => false,
            });
        let finds = !self.reads_one_table(id);
        self.within(8.0, &f.r#ref, filter_site_span(v.ast, f), |s| {
            let rest = s.rest(&f.predicate);
            let tested = if rest.len() == s.operands(&f.predicate, "and").len() {
                s.condition(&f.predicate, 0, finds)?
            } else {
                s.all_of(&f.r#ref, &rest)?
            };
            let tested = tested.tag == "Bool";
            if let Some(field) = captured {
                s.syntax(&f.r#ref, " AND ");
                s.expression(field, 0)?;
                s.syntax(&f.r#ref, " IS NOT NULL");
            }
            tested.then_some(())
        })
    }
    /// The `let` that the stage `b` computes, unless it is a list, which only its own stage builds.
    fn own_let(&self, b: &ProjectSQLSelectBlock) -> Option<&'a Arc<ProjectSQLLetValue>> {
        let p = &self.values.plan;
        (p.let_values.iter().find(|l| *let_block(l) == b.r#ref))
            .filter(|l| self.selects(&l.port))
            .filter(|l| p.collects.iter().all(|c| c.r#ref != l.expression))
    }
    /// The `where` stage of the query whose condition stands in the SELECT of the `let` of `b`, which
    /// can fail, and the later `let` values that it reads. DuckDB computes a stage before a condition
    /// over it that can fail itself, as any that calculates, also for the rows that it removes.
    fn early_filter(
        &mut self,
        b: &ProjectSQLSelectBlock,
        place: &Place,
    ) -> Option<(IdRef, Vec<&'a Arc<ProjectSQLLetValue>>)> {
        let p = &self.values.plan;
        let later = (p.blocks.iter().skip_while(|w| w.r#ref != b.r#ref))
            .take_while(|w| w.definition == b.definition);
        let filter = later.clone().find(|w| w.kind.value() == "where")?;
        if self.filtered.contains(&filter.r#ref) {
            return None;
        }
        if self.edges.is_none() {
            self.edges = Some(edges(p, None));
        }
        let edges = self.edges.as_ref()?;
        let known = |value: &IdRef| self.slots.contains_key(value);
        if (self.tested.as_ref()).is_none_or(|(known, _)| *known != filter.r#ref) {
            let read = edges.read([&filter_of(p, &filter.r#ref)?.predicate], known);
            let lets = (p.let_values.iter()).filter(|l| read.contains(&l.expression));
            self.tested = Some((filter.r#ref.clone(), lets.collect()));
        }
        let (_, tested) = self.tested.as_ref()?;
        if tested.iter().any(|l| *let_block(l) == b.r#ref) {
            return None;
        }
        let stages = later.take_while(|w| w.r#ref != filter.r#ref);
        let mut lets = Vec::new();
        for stage in stages.clone() {
            if tested.iter().any(|l| *let_block(l) == stage.r#ref) {
                lets.push(self.own_let(stage)?);
            }
        }
        // No stage stands before one inside another.
        if !lets.is_empty() && !matches!(place, Place::Stage) {
            return None;
        }
        // The columns that only the condition read, or a value that a stage before computes, end
        // here.
        let known = |value: &IdRef| known(value) || lets.iter().any(|l| l.expression == *value);
        let kept = edges.read(filter.exports.iter().filter(|out| self.writes(out)), known);
        let spared = (stages.flat_map(|stage| &stage.exports)).filter(|out| !kept.contains(*out));
        self.spared.extend(spared.cloned());
        Some((filter.r#ref.clone(), lets))
    }
    /// Writes a stage that computes `l` beside the columns of the stage `from`.
    fn early_let(&mut self, l: &ProjectSQLLetValue, from: &IdRef) -> Option<()> {
        let (id, table) = (&l.r#ref, format!("\"w{}\"", l.port.position));
        let name = format!("\"f{}\"", l.port.position);
        self.cte(id, &table, vec![]);
        self.part(id, "syntax", "select", "SELECT ");
        self.syntax(id, "*, ");
        let shape = self.expression(&l.expression, 0)?;
        self.syntax(id, " AS ");
        self.part(id, "identifier", "label", name.as_str());
        self.syntax(id, " FROM ");
        self.relation(from)?;
        self.syntax(from, &format!(" AS \"{}\")", self.alias));
        self.slots.insert(l.port.clone(), Slot { name, shape });
        let rows = self.rows.get(from).copied();
        self.rows.extend(rows.map(|rows| (l.port.clone(), rows)));
        self.tables.insert(l.port.clone(), table);
        Some(())
    }
    /// The value that a result port carries through the boundaries.
    fn carried(&self, port: &IdRef) -> Option<IdRef> {
        let v = self.values;
        let mut port = port;
        for _ in 0..v.results.len() {
            let Some(r) = v.results.get(port) else {
                break;
            };
            port = &r.source;
        }
        (!v.results.contains_key(port)).then(|| port.clone())
    }
    /// The one value that an ORDER BY name reads.
    fn order_field(&self, item: &ProjectSQLOrderItem) -> Option<IdRef> {
        let v = self.values;
        if item.projected() {
            return self.carried(&item.value);
        }
        let root = v.roots.get(&item.expression)?;
        if root.r#ref != item.value || !root.operands.is_empty() {
            return None;
        }
        let ends = (v.uses.get(root.r#use.as_ref()?)?.ports.iter())
            .map(|port| self.carried(port))
            .collect::<Option<Vec<_>>>()?;
        let end = ends.first()?;
        ends.iter().all(|f| f == end).then(|| end.clone())
    }
    /// The position of the output that an ORDER BY key names.
    fn order_output(&self, item: &ProjectSQLOrderItem, selected: &[IdRef]) -> Option<usize> {
        if self.values.hidden.contains_key(&item.source.item) {
            return None;
        }
        let end = self.order_field(item)?;
        selected.iter().position(|x| *x == end)
    }
    /// An ORDER BY key that no output shows, which a DISTINCT has none of.
    fn order_value(&mut self, item: &ProjectSQLOrderItem, distinct: bool) -> Option<()> {
        let v = self.values;
        let shape = if let Some(value) = v.hidden.get(&item.source.item) {
            // DuckDB takes no bare constant but a number as a key.
            let cast = match v.expression(value) {
                key @ (E::ProjectSQLLiteral(_) | E::ProjectSQLBoundLiteral(_)) => {
                    match key.value_type().resolved_type.name.as_str() {
                        "Text" => Some(" AS VARCHAR)"),
                        "Bool" => Some(" AS BOOLEAN)"),
                        _ => None,
                    }
                }
                _ => None,
            };
            if cast.is_some() {
                self.part(value, "syntax", "anchor_open", "CAST(");
            }
            self.ordering = true;
            let shape = self.expression(value, 0);
            self.ordering = false;
            if let Some(close) = cast {
                self.part(value, "syntax", "anchor_close", close);
            }
            shape?
        } else {
            let end = self.order_field(item)?;
            if distinct {
                return None;
            }
            self.syntax(&item.r#ref, &format!("\"{}\".", self.alias));
            self.read(&end, &item.r#ref)?
        };
        (!unordered(&shape.tag)).then_some(())
    }
    fn sort_order(&self, item: &ProjectSQLOrderItem) -> String {
        sql::sort_order(
            item.source.direction.value() == "desc",
            self.values
                .ast
                .get(item.source.item)
                .null_order()
                .is_first(),
        )
    }
    /// The ORDER BY keys of a collected let as columns, for the list to sort by: the outputs
    /// that they name or that show their field, and each other one written here.
    fn collected_order(
        &mut self,
        def: &IdRef,
        selected: &[IdRef],
        shown: &[(String, Option<String>, Option<Vec<Fragment>>)],
        inside: bool,
    ) -> Option<()> {
        let v = self.values;
        let p = &v.plan;
        let boundary = |kind: &str| {
            (p.result_boundaries.iter()).find(|b| b.definition == *def && b.kind.value() == kind)
        };
        let ordering = boundary("relation_ordering")?;
        let order = p.orders.iter().find(|o| o.boundary == ordering.r#ref)?;
        let mut keys = Vec::new();
        for id in &order.items {
            let item = p.order_items.iter().find(|x| x.r#ref == *id)?;
            let site = Some(v.ast.get(item.source.item).span.clone());
            let name = self.within(8.1, id, site, |s| {
                let output = s.order_output(item, selected).or_else(|| {
                    if v.hidden.contains_key(&item.source.item) {
                        return None;
                    }
                    let column = s.slot(&s.order_field(item)?)?.1.name;
                    (shown.iter()).position(|(_, read, _)| read.as_ref() == Some(&column))
                });
                if let Some(n) = output {
                    return shown.get(n).map(|(label, ..)| label.clone());
                }
                s.syntax(id, ", ");
                s.order_value(item, boundary("distinct").is_some())?;
                let name = format!("\"k{}\"", id.position);
                s.syntax(id, " AS ");
                s.part(id, "identifier", "label", name.as_str());
                Some(name)
            })?;
            keys.push((name, self.sort_order(item)));
        }
        // DuckDB may take the first rows of each outer row by `arg_min` of a struct, which gives
        // 0.0 for a -0.0, or by a window, which keeps it. A DISTINCT row has no -0.0.
        let mut signed = Vec::new();
        if inside && boundary("limit").is_some() && boundary("distinct").is_none() {
            let id = &ordering.r#ref;
            for (label, read, float) in shown {
                let Some(value) = float else {
                    continue;
                };
                self.syntax(id, ", ");
                if read.is_some() {
                    self.negative_zero(id, label);
                } else {
                    // DuckDB refuses a second read, by its name, of a value that can fail.
                    self.syntax(id, "(");
                    self.copy(value);
                    self.syntax(id, ") = 0 AND signbit(");
                    self.copy(value);
                    self.syntax(id, ")");
                }
                self.syntax(id, " AS ");
                self.part(id, "identifier", "label", beside(label, 'z'));
                signed.push(label.clone());
            }
        }
        self.orders.insert(def.clone(), Sorted { keys, signed });
        Some(())
    }
    fn boundaries(&mut self, def: &IdRef, selected: &[IdRef]) -> Option<()> {
        let v = self.values;
        let p = &v.plan;
        let boundaries: Vec<_> = p
            .result_boundaries
            .iter()
            .filter(|b| b.definition == *def)
            .collect();
        let kinds: Vec<_> = boundaries.iter().map(|b| b.kind.value()).collect();
        let ordered = kinds.strip_prefix(&["distinct"]).unwrap_or(&kinds);
        if !_RESULTS.contains(&ordered) {
            return None;
        }
        // The list sorts its rows itself.
        let collected = self.orders.contains_key(def);
        let counted = self.counted(def).is_some();
        let sorted = kinds.contains(&"limit") && !counted || !collected;
        for b in boundaries {
            match b.kind.value() {
                "distinct" => {}
                "relation_ordering" if !sorted => {}
                "relation_ordering" => {
                    let order = p.orders.iter().find(|o| o.boundary == b.r#ref)?;
                    self.part(&order.r#ref, "syntax", "order_by", " ORDER BY ");
                    for (i, id) in order.items.iter().enumerate() {
                        self.comma(id, i);
                        let item = p.order_items.iter().find(|x| x.r#ref == *id)?;
                        let site = Some(v.ast.get(item.source.item).span.clone());
                        self.within(8.1, id, site, |s| {
                            if let Some(n) = s.order_output(item, selected) {
                                s.part(id, "literal", "order_key", (n + 1).to_string());
                            } else {
                                s.order_value(item, ordered.len() != kinds.len())?;
                            }
                            s.part(id, "syntax", "order_direction", s.sort_order(item));
                            Some(())
                        })?;
                    }
                }
                "limit" if counted => {}
                "limit" => {
                    let l = p.result_limits.iter().find(|l| l.boundary == b.r#ref)?;
                    self.part(&l.r#ref, "syntax", "limit", " LIMIT ");
                    match (&l.parameter, l.value) {
                        (Some(read), _) => {
                            self.count(&l.r#ref, &read.parameter, (0, i64::MAX))?;
                        }
                        (None, value) => {
                            self.part(&l.r#ref, "literal", "limit_value", value?.to_string());
                        }
                    }
                    if self.miscounted {
                        self.part(&l.r#ref, "syntax", "limit", sql::NO_BOUND);
                    }
                }
                _ => return None,
            }
        }
        Some(())
    }

    fn finite_start(&mut self, id: &IdRef, needed: bool) -> Option<usize> {
        needed.then(|| {
            self.part(id, "syntax", "guard", "CASE WHEN NOT isfinite(");
            self.statement.code.len()
        })
    }
    fn finite_end(&mut self, id: &IdRef, start: Option<usize>) {
        if let Some(start) = start {
            let end = self.statement.code.len();
            self.part(
                id,
                "syntax",
                "guard",
                format!(") THEN error({}) ELSE ", sql::_text(sql::FLOAT_OVERFLOW)),
            );
            self.statement.code.extend_from_within(start..end);
            self.part(id, "syntax", "guard", " END");
        }
    }
    /// How a sum of these values over the rows of `from` is written, and the units of its totals.
    fn decimal_sum(
        &self,
        value: &Shape,
        from: &IdRef,
        parts: bool,
    ) -> Option<(sql::DecimalSum, Option<(i128, i128)>)> {
        let digits = value.decimal?;
        let units = value.units(digits.1)?;
        let sum = sql::DecimalSum::new(digits, units, self.rows.get(from).copied(), parts);
        let most = decimal_most(sum.precision);
        let totals = match units {
            (0.., _) => Some((0, most)),
            (_, ..=0) => Some((-most, 0)),
            _ => None,
        };
        Some((sum, totals))
    }
    /// Give the `sum(` written from `start` on, whose `)` stands at `close`, its form.
    fn decimal_total(
        &mut self,
        id: &IdRef,
        role: &'static str,
        start: usize,
        close: usize,
        sum: sql::DecimalSum,
    ) {
        let closing = self.statement.code.split_off(close);
        let written = self.statement.code.split_off(start);
        let argument: Vec<_> = written.into_iter().skip(1).collect();
        for part in sum.parts() {
            match part {
                sql::SumPart::Open(text) => self.part(id, "syntax", role, text),
                sql::SumPart::Argument | sql::SumPart::Summed => self.copy(&argument),
                sql::SumPart::Close => self.copy(&closing),
                sql::SumPart::Text(text) => self.part(id, "syntax", "guard", text),
            }
        }
    }
    /// The fractions that the quantiles of the value of `a`, a field or its conversion to Float, read
    /// together in one relation.
    fn quantile_reads(&self, a: &ProjectSQLAggregate, tag: &str) -> Vec<String> {
        let v = self.values;
        let value = |a: &ProjectSQLAggregate| {
            let (field, _) = measured(v, &a.arguments)?;
            match v.expression(field) {
                ProjectSQLExpression::ProjectSQLCast(cast) => {
                    Some((expression_port(v.expression(&cast.value))?, true))
                }
                field => Some((expression_port(field)?, false)),
            }
        };
        let own = value(a);
        let mut reads: Vec<String> = Vec::new();
        for other in v.plan.aggregates.iter().filter(|other| {
            other.r#ref == a.r#ref
                || own.is_some()
                    && other.aggregation == a.aggregation
                    && matches!(&*aggregate_name(v.ast, other), "median" | "quantile")
                    && value(other) == own
        }) {
            let written = measured(v, &other.arguments).and_then(|(_, q)| q);
            let more = match written.map(|literal| &literal.value) {
                None if tag == "Decimal" => quantiles::decimal_reads("0.5", 1),
                None => quantiles::binary64_reads(tag == "Int", 0.5),
                Some(q) if tag == "Decimal" => match (q, fraction_places(q)) {
                    (LiteralValue::Decimal(number), Some(places)) => {
                        quantiles::decimal_reads(&number.format_f(), places)
                    }
                    _ => Vec::new(),
                },
                Some(q) => (q.binary64())
                    .map_or_else(Vec::new, |q| quantiles::binary64_reads(tag == "Int", q)),
            };
            for read in more {
                if !reads.contains(&read) {
                    reads.push(read);
                }
            }
        }
        reads
    }
    /// A `median` or a `quantile`, whose type gives `result`.
    fn quantile(&mut self, a: &ProjectSQLAggregate, mut result: Shape) -> Option<Shape> {
        let id = &a.r#ref;
        let (field, written) = measured(self.values, &a.arguments)?;
        let start = self.statement.code.len();
        let input = self.expression(field, 0)?;
        let argument = self.statement.code.split_off(start);
        result.source = input.source;
        let reads = self.quantile_reads(a, &input.tag);
        let text = match (input.tag.as_str(), result.tag.as_str()) {
            ("Decimal", "Decimal") => {
                let digits = input.decimal?;
                let half = LiteralValue::Decimal(PyDecimal::from_literal("0.5")?.into());
                let fraction = written.map_or(&half, |literal| &literal.value);
                let places = fraction_places(fraction)?;
                let LiteralValue::Decimal(number) = fraction else {
                    return None;
                };
                let Some(text) = quantiles::decimal(digits, &number.format_f(), places, &reads)
                else {
                    let refused = self.past_limit(None, DIGITS_LIMIT);
                    if let Some(refusal) = &mut self.refused {
                        refusal.way = Some(quantiles::refusal(digits, places, written.is_some()));
                        if let Some(literal) = written {
                            refusal.location = Some(literal.span.clone());
                        }
                    }
                    return refused;
                };
                result.decimal = Some((digits.0 + places, digits.1 + places));
                result.units = input.units(digits.1 + places);
                text
            }
            (tag @ ("Int" | "Float"), "Float") => {
                let fraction = written.map_or(Some(0.5), |literal| literal.value.binary64())?;
                (0.0..=1.0)
                    .contains(&fraction)
                    .then(|| quantiles::binary64(tag == "Int", fraction, &reads))?
            }
            _ => return None,
        };
        for (at, piece) in text.split("{x}").enumerate() {
            if at > 0 {
                self.copy(&argument);
            }
            self.syntax(id, piece);
        }
        if input.tag == "Float" {
            self.one_zero(id, &result);
        }
        Some(result)
    }
    /// Compute the argument `key` of the aggregate `id`, written from `start` on, in a column of the
    /// input, so that its text can stand more than once.
    fn once(&mut self, id: &IdRef, key: &IdRef, start: usize) {
        if self.statement.code.len() > start + 1 {
            let name = format!("\"a{}\"", id.position);
            let argument = self.statement.code.split_off(start);
            self.part(key, "identifier", "column", name.as_str());
            self.arguments.push((name, argument));
        }
    }
    /// The flag of a key, or those of several as one number, whose type gives `result`.
    fn flag(&mut self, a: &ProjectSQLAggregate, mut result: Shape) -> Option<Shape> {
        let p = &self.values.plan;
        let id = &a.r#ref;
        let stage = p.aggregations.iter().find(|s| s.r#ref == a.aggregation)?;
        let places = grouping::flag_places(self.values.ast, p, a)?;
        if result.nullable || places.is_empty() {
            return None;
        }
        let test = result.tag == "Bool";
        self.syntax(id, if test { "(GROUPING(" } else { "GROUPING(" });
        for (i, place) in places.iter().enumerate() {
            self.comma(id, i);
            let key = stage.keys.get(*place)?;
            let k = p.group_keys.iter().find(|k| k.r#ref == *key)?;
            self.read(&k.input, id)?;
        }
        self.syntax(id, if test { ") = 1)" } else { ")" });
        if !test {
            result.bounds = Some((0, grouping::most(places.len())?));
        }
        Some(result)
    }
    fn aggregate(&mut self, a: &ProjectSQLAggregate, from: &IdRef) -> Option<Shape> {
        let ast = self.values.ast;
        let id = &a.r#ref;
        let function = aggregate_name(ast, a);
        let name = function.as_str();
        let (tag, nullable) = _logical(&a.value_type)?;
        if !computed_type(&tag) {
            return None;
        }
        let mut result = Shape::new(&tag, nullable);
        if grouping::is_flag(name) {
            return self.flag(a, result);
        }
        let args = &a.arguments;
        let order = &ast.get(aggregate_call(ast, &a.source)).aggregate_order_by;
        if order.len() != a.order_by.len()
            || order.is_empty() == matches!(name, "string_agg" | "first" | "last")
        {
            return None;
        }
        let call = match name {
            "median" | "quantile" if nullable => return self.quantile(a, result),
            "filtered_count" | "filtered_sum" | "group_any" | "group_all" => {
                let is_sum = name == "filtered_sum";
                if args.len() != 1 + usize::from(is_sum) || nullable {
                    return None;
                }
                let (open, close) = match name {
                    "group_any" if tag == "Bool" => ("coalesce(bool_or((", ") IS TRUE), FALSE)"),
                    "group_all" if tag == "Bool" => ("coalesce(bool_and((", ") IS TRUE), TRUE)"),
                    "filtered_count" if tag == "Int" => {
                        result.bounds = Some((0, i64::MAX));
                        ("count(*) FILTER (WHERE ", ")")
                    }
                    "filtered_sum" if tag == "Int" => {
                        self.syntax(id, "CAST(coalesce(sum(");
                        let start = self.statement.code.len();
                        let value = self.expression(&args[0], 0)?;
                        if value.tag != "Int" {
                            return None;
                        }
                        if self.miscounted {
                            self.once(id, &args[0], start);
                            self.unbounded(id, start);
                        }
                        result.source = value.source;
                        (") FILTER (WHERE ", "), 0) AS BIGINT)")
                    }
                    _ => return None,
                };
                self.syntax(id, open);
                if self.row_test(args.last()?, 0)?.tag != "Bool" {
                    return None;
                }
                self.syntax(id, close);
                return Some(result);
            }
            "count" if tag == "Int" && args.len() <= 1 => "count",
            "count_distinct" if tag == "Int" && !args.is_empty() => "count",
            "avg" if matches!(&*tag, "Decimal" | "Duration") && args.len() == 1 => "sum",
            "sum" | "avg" | "first" | "last" | "min" | "max" if args.len() == 1 => name,
            "variance" if tag == "Float" && args.len() == 1 => "var_samp",
            "pvariance" if tag == "Float" && args.len() == 1 => "var_pop",
            "stddev" if tag == "Float" && args.len() == 1 => "stddev_samp",
            "pstdev" if tag == "Float" && args.len() == 1 => "stddev_pop",
            "string_agg"
                if args.len() == 2
                    && tag == "Text"
                    && matches!(
                        self.values.expression(&args[1]).expression(),
                        Expr::LiteralExpr(_) | Expr::ParameterRefExpr(_)
                    )
                    && self.values.expression(&args[1]).value_type().nullability
                        == EffectiveNullability::NonNull =>
            {
                "string_agg"
            }
            _ => return None,
        };
        let spread = matches!(name, "variance" | "pvariance" | "stddev" | "pstdev");
        let whole = self.statement.code.len();
        let guard = self.finite_start(
            id,
            tag == "Float" && (spread || matches!(name, "avg" | "sum")),
        );
        let int_sum = name == "sum" && tag == "Int";
        if int_sum {
            self.syntax(id, "CAST(");
        }
        let start = self.statement.code.len();
        let mut averaged = None;
        let mut sum = None;
        self.part(id, "syntax", "aggregate_open", format!("{call}("));
        let fields = name == "count_distinct" && args.len() > 1;
        if name == "count_distinct" {
            self.syntax(id, if fields { "DISTINCT row(" } else { "DISTINCT " });
        }
        let mut tested = Vec::new();
        if call == "count" {
            if args.is_empty() {
                self.syntax(id, "*");
            }
            result.bounds = Some((0, i64::MAX));
        }
        if name == "avg" && tag == "Float" {
            self.syntax(id, "CAST(");
        }
        for (i, key) in args.iter().enumerate() {
            self.comma(id, i);
            let argument = self.statement.code.len();
            let shape = self.expression(key, 0)?;
            if matches!(name, "sum" | "avg") && tag == "Decimal" {
                self.uncast(key, argument..self.statement.code.len());
            }
            if fields {
                tested.push(self.statement.code.get(argument..)?.to_vec());
            } else if i == 0 {
                result.source = shape.source;
            }
            match name {
                "count" | "count_distinct" if computed_type(&shape.tag) || shape.tag == "UUID" => {}
                "avg" if tag == "Float" && matches!(shape.tag.as_str(), "Float" | "Int") => {
                    self.syntax(id, " AS DOUBLE)");
                }
                "avg" if shape.tag == "Decimal" => {
                    averaged = Some((shape.decimal?, self.decimal_sum(&shape, from, false)?.0));
                }
                "avg" if tag == "Duration" && shape.tag == tag => result.bounds = shape.bounds,
                "sum"
                    if tag == shape.tag
                        && matches!(tag.as_str(), "Float" | "Int" | "Decimal" | "Duration") =>
                {
                    if tag == "Decimal" {
                        sum = Some(self.decimal_sum(&shape, from, false)?);
                    }
                }
                "string_agg" if shape.tag == "Text" => {}
                _ if spread && shape.tag == "Float" => {}
                "first" | "last" | "min" | "max" if tag == shape.tag && !data_column(&tag) => {
                    result = shape;
                    result.written = None;
                    result.nullable = nullable;
                }
                _ => return None,
            }
        }
        for (i, (key, item)) in a.order_by.iter().zip(order).enumerate() {
            self.syntax(id, if i == 0 { " ORDER BY " } else { ", " });
            if unordered(&self.expression(key, 0)?.tag) {
                return None;
            }
            let item = ast.get(*item);
            self.part(
                key,
                "syntax",
                "order_direction",
                sql::sort_order(
                    item.direction.as_deref() == Some("desc"),
                    item.null_order().is_first(),
                ),
            );
        }
        if fields {
            // A DuckDB row with a NULL component is itself non-null.
            self.syntax(id, ")) FILTER (WHERE ");
            for (i, argument) in tested.iter().enumerate() {
                self.syntax(id, if i > 0 { " AND (" } else { "(" });
                self.copy(argument);
                self.syntax(id, ") IS NOT NULL");
            }
        }
        let once = sum.is_none_or(|(sum, _)| sum.form == sql::SumForm::Own)
            && averaged.is_none()
            && !(name == "avg" && tag == "Duration");
        let unbounded = self.miscounted && call == "sum" && tag != "Float";
        if unbounded && !once {
            self.unbounded(id, start + 1);
        }
        if unbounded || !once {
            self.once(id, args.first()?, start + 1);
        }
        if unbounded && once {
            self.unbounded(id, start + 1);
        }
        let close = self.statement.code.len();
        self.part(
            id,
            "syntax",
            "aggregate_close",
            if int_sum { ") AS BIGINT)" } else { ")" },
        );
        if let Some((value, sum)) = averaged {
            let parts = self.summed_parts(id, "aggregate_open", start, close, sum)?;
            // An `avg` that is not the whole select item is rounded with what stands around it.
            let inside = matches!(
                aggregate_key(ast, &a.source),
                pietto_plan::py::SelectItemOrCallExpr::CallExpr(_)
            );
            if inside {
                for (text, part) in ["struct_pack(s := ", ", n := "].into_iter().zip(&parts) {
                    self.syntax(id, text);
                    self.copy(part);
                }
                self.syntax(id, ")");
                let Ok(mean) = decimal_quotients::unrounded(Core::Average(sql::digits(value)))
                else {
                    return self.past_limit(None, SCALE_LIMIT);
                };
                result.decimal = Some(sql::pair(mean.digits));
                result.mean = Some(value);
                return Some(result);
            }
            let mut mean = self.decimal_mean(id, parts, value)?;
            mean.source = result.source;
            return Some(mean);
        }
        if let Some((sum, units)) = sum {
            self.decimal_total(id, "aggregate_open", start, close, sum);
            result.decimal = Some((sum.precision, sum.scale));
            result.units = units;
        }
        match name {
            "sum" if tag == "Duration" => self.duration_total(id, start)?,
            "avg" if tag == "Duration" => self.duration_mean(id, start)?,
            _ => {}
        }
        self.finite_end(id, guard);
        if name == "sum" && sum_or_zero(&self.values.plan, a) {
            self.or_zero(id, whole, &result);
        }
        if matches!(name, "min" | "max") {
            self.one_zero(id, &result);
        }
        Some(result)
    }
}
/// Whether relations meet in the statement other than by an inner or cross JOIN or a set operation,
/// so that DuckDB can take the rows of one for none, or the rows of an input stand in several
/// grouping sets, of which it expects no more groups than rows (`sql::NO_BOUND`).
fn miscounted(plan: &ProjectSQLPlan) -> bool {
    use AuthoredJoinKind::{Cross, Inner};
    (plan.joins.iter()).any(|join| !matches!(join.kind, Inner | Cross))
        || !plan.expression_block_uses.is_empty()
        || !plan.collects.is_empty()
        || plan.aggregations.iter().any(|stage| !stage.sets.is_empty())
}
/// The one filter of the block `id`.
fn filter_of<'p>(plan: &'p ProjectSQLPlan, id: &IdRef) -> Option<&'p Arc<ProjectSQLFilter>> {
    let mut matches = plan.filters.iter().filter(|f| filter_block(f) == id);
    matches.next().filter(|_| matches.next().is_none())
}
/// The stage that computes `value`.
fn let_block(value: &ProjectSQLLetValue) -> &IdRef {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite as Site;
    match &value.site {
        Site::ProjectSQLExpressionSite(s) => &s.block,
        Site::ProjectSQLJoinedSite(s) => &s.block,
    }
}
/// Whether a row can fail the statement in this SQL: at a guard, or at the range of an `Int`.
fn can_fail(code: &[Fragment]) -> bool {
    (code.iter().filter(|part| part.kind == "syntax")).any(|part| {
        part.narrowing
            || ["error(", " AS HUGEINT)"]
                .iter()
                .any(|text| part.text.contains(text))
    })
}
/// The same with what DuckDB fails on by itself: a zero divisor, a product of Decimals past its digits,
/// and each part that is `fallible`.
fn fails(code: &[Fragment]) -> bool {
    let operators = [" // ", " % ", " * "];
    can_fail(code)
        || (code.iter().enumerate()).any(|(i, part)| {
            let is_written = || {
                // A literal inside a compound divisor says nothing about its value.
                let next = code.get(i + 1).filter(|part| part.kind == "literal");
                next.is_some_and(|part| part.text.chars().any(|digit| ('1'..='9').contains(&digit)))
            };
            part.fallible
                || part.kind == "syntax"
                    && !part.exact_product
                    && operators.iter().any(|text| part.text.contains(text))
                    && (part.text.contains(" * ") || !is_written())
        })
}
/// Whether a CASE keeps rows from a test that can fail. DuckDB joins a relation that the test reads, and
/// computes what it compares with it, before it asks the CASE.
fn is_guarded(code: &[Fragment]) -> bool {
    fails(code) && !reads_query(code)
}
/// Whether a test can run for any row of its relation: it cannot fail and reads no other relation.
fn is_sure(code: &[Fragment]) -> bool {
    !fails(code) && !reads_query(code)
}
/// Whether SQL can stand in a TRY: DuckDB takes there no relation and no `error`, and still fails on the
/// pattern of a `like` that it cannot read.
fn takes_try(code: &[Fragment]) -> bool {
    let fails_there = |part: &Fragment| {
        part.text.contains("error(") || part.fallible && part.text.contains(" ESCAPE ")
    };
    !reads_query(code) && !code.iter().any(fails_there)
}
/// Whether SQL reads columns of two relations, by the names before the columns: `"l"."c0"` and `"r"."c5"`,
/// or `"c3"` and `"r"."c1"`.
fn reads_two(code: &[Fragment]) -> bool {
    let text: String = code.iter().map(|part| &*part.text).collect();
    let names: Vec<_> = (text.match_indices("\".\""))
        .filter_map(|(at, _)| text[..at].rsplit('"').next())
        .collect();
    let columns = code.iter().filter(|part| part.role == "column").count();
    !names.is_empty() && (names.len() < columns || names.iter().any(|name| *name != names[0]))
}
/// Whether the conditional `value` reads the column `field`, and no row that has an alias.
fn chooses_by(value: &[Fragment], field: &[Fragment]) -> bool {
    let holds = |text: &str| value.iter().any(|part| part.text.contains(text));
    let reads = |field: &Fragment| value.iter().any(|part| part.text == field.text);
    matches!(field, [field] if field.role == "column" && reads(field))
        && (holds("CASE WHEN ") || holds("coalesce(") || holds("nullif("))
        && !value.iter().any(|part| part.text.ends_with('.'))
}
/// Whether SQL reads a relation.
fn reads_query(code: &[Fragment]) -> bool {
    code.iter().any(|part| part.role == "relation")
}
/// The block of a filter.
fn filter_block(filter: &ProjectSQLFilter) -> &IdRef {
    use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as Site;
    match &filter.site {
        Site::ProjectSQLExpressionSite(s) => &s.block,
        Site::ProjectSQLQualifySite(s) => &s.block,
        Site::ProjectSQLAggregateSite(s) => &s.block,
        Site::ProjectSQLJoinedSite(s) => &s.block,
    }
}
/// The column beside `column`, such as `"r"."c5"`, whose name starts with `letter`: `"z5"` says where
/// a Float is -0.0, and `"n5"` has the bytes of a list.
fn beside(column: &str, letter: char) -> String {
    let at = column.rfind(".\"").map_or(1, |dot| dot + 2);
    format!("{}{letter}{}", &column[..at], &column[at + 1..])
}
/// A field of the row `"x"` of a list.
fn element(field: &ListField) -> String {
    format!("\"x\".{}", sql::_quoted(&field.key))
}
/// The sum and the count of an average as the first two values of its recipe.
fn _totals(value: Option<(i64, i64)>) -> Option<[Leaf; 2]> {
    let total = decimal_types::sum(sql::digits(value?)).digits;
    let leaf = |at: usize, digits: DecimalType| {
        Some(Leaf {
            sql: leaf_mark(at)?.to_string(),
            digits,
            int: at == 1,
            nullable: at == 0,
        })
    };
    Some([leaf(0, total)?, leaf(1, decimal_types::INT)?])
}

/// The common type of a Decimal's branches; None where none of them is a Decimal, or one is no
/// exact number.
fn decimal_branches<'s>(
    rules: &sql::DecimalRules,
    values: impl IntoIterator<Item = &'s Shape>,
) -> Option<(i64, i64)> {
    let values: Vec<_> = values.into_iter().collect();
    let digits: Vec<_> = values.iter().map(|s| s.digits()).collect::<Option<_>>()?;
    let decimal = values.iter().any(|s| s.tag == "Decimal");
    (rules.branches)(&digits).filter(|_| decimal)
}
/// The decimal places of two exact numbers that no type of 38 digits holds.
fn apart(rules: &sql::DecimalRules, l: &Shape, r: &Shape) -> Option<i64> {
    let (_, scale) = decimal_branches(rules, [l, r])?;
    (!comparable(&l.kind(), &r.kind(), &mut (0, 0))).then_some(scale)
}
/// Whether a Decimal of this precision holds every value in `units`; None are any.
fn holds(precision: i64, units: Option<(i128, i128)>) -> bool {
    let most = decimal_most(precision);
    units.is_some_and(|(low, high)| low >= -most && high <= most)
}
/// The units that hold every one of these Decimals of one type.
fn hull<'s>(values: impl IntoIterator<Item = &'s Shape>) -> Option<(i128, i128)> {
    let units = values.into_iter().map(|value| value.units);
    units.reduce(|a, b| {
        let ((low, high), (other, most)) = (a?, b?);
        Some((low.min(other), high.max(most)))
    })?
}
/// The units of `l op r` at the result's scale.
fn computed_units(op: &str, l: &Shape, r: &Shape, scale: i64) -> Option<(i128, i128)> {
    if op != "*" {
        let ((a, b), (c, d)) = (l.units(scale)?, r.units(scale)?);
        return if op == "+" {
            Some((a.checked_add(c)?, b.checked_add(d)?))
        } else {
            Some((a.checked_sub(d)?, b.checked_sub(c)?))
        };
    }
    let (left, right) = (l.digits()?.1, r.digits()?.1);
    let ((a, b), (c, d)) = (l.units(left)?, r.units(right)?);
    let corners = [(a, c), (a, d), (b, c), (b, d)].map(|(x, y)| x.checked_mul(y));
    let [w, x, y, z] = corners;
    let corners = [w?, x?, y?, z?];
    (left + right == scale)
        .then(|| (corners.iter().min().copied()).zip(corners.iter().max().copied()))?
}
fn null_literal(values: &_Values<'_>, id: &Ref) -> bool {
    matches!(values.expression(id), E::ProjectSQLLiteral(l)
        if matches!(values.ast.get(l.expression).value, LiteralValue::None))
}

/// The value and the 0 of a `nullif(b, 0)`.
fn nullif_zero(values: &_Values<'_>, id: &Ref) -> Option<[IdRef; 2]> {
    let call = values.expression(id);
    if callee_name(call) != Some("nullif") {
        return None;
    }
    let operands: [IdRef; 2] = _operands(values.ast, call).try_into().ok()?;
    let zero = matches!(values.expression(&operands[1]), E::ProjectSQLLiteral(l)
        if values.ast.get(l.expression).value.typed("Float").binary64() == Some(0.0));
    (zero && !null_literal(values, &operands[0])).then_some(operands)
}

/// `recipe`, or where `none` says so None where its second value, the divisor, is 0 or None: no
/// dividend is too large for the recipe there.
fn none_at_zero(recipe: String, none: bool) -> Option<String> {
    if !none {
        return Some(recipe);
    }
    let divisor = leaf_mark(1)?;
    Some(format!(
        "CASE WHEN {divisor} <> 0 THEN {recipe} ELSE NULL END"
    ))
}

/// The value of a `median` or, with a fraction, of a `quantile`, and that fraction.
fn measured<'a>(
    v: &_Values<'a>,
    args: &'a [IdRef],
) -> Option<(&'a IdRef, Option<&'a LiteralExpr>)> {
    match args {
        [field] => Some((field, None)),
        [field, fraction] => {
            let Expr::LiteralExpr(literal) = v.expression(fraction).expression() else {
                return None;
            };
            Some((field, Some(v.ast.get(literal))))
        }
        _ => None,
    }
}

pub(super) fn aggregate_name(ast: &Ast, aggregate: &ProjectSQLAggregate) -> String {
    use pietto_project_core::py::ProjectAggregateResultFactOrProjectAggregateLeafFact as Fact;

    let filtered = |call| {
        filtered_function(ast, pietto_ast::ast_nodes::Expr::CallExpr(call))
            .filter(|name| !name.is_empty())
    };
    match &aggregate.source {
        Aggregate::ProjectAggregateExpressionAnalysis(analysis) => {
            filtered(aggregate_call(ast, &aggregate.source)).unwrap_or_else(|| {
                match &analysis.fact {
                    Fact::ProjectAggregateResultFact(fact) => fact.function.clone(),
                    Fact::ProjectAggregateLeafFact(fact) => fact.function.clone(),
                }
            })
        }
        // An aggregate over JOIN rows.
        Aggregate::ProjectJoinedAggregateOccurrence(occurrence) => {
            filtered(occurrence.call).unwrap_or_else(|| occurrence.function_name.clone())
        }
    }
}
// The plan verifier has already established the identities. Account for every
// operation as well: rejecting a block is preferable to emitting only its
// first predicate, or dropping a producer that another definition reads.
fn covered(p: &ProjectSQLPlan) -> bool {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStageKind as Kind;
    let filters = p
        .blocks
        .iter()
        .filter(|b| matches!(b.kind, Kind::Where | Kind::Satisfying | Kind::Qualify));
    let groups = p.blocks.iter().filter(|b| b.kind == Kind::Aggregate);
    if filters.count() != p.filters.len()
        || groups.count() != p.aggregations.len()
        || !p
            .aggregations
            .iter()
            .flat_map(|a| &a.aggregates)
            .eq(p.aggregates.iter().map(|a| &a.r#ref))
        || !p
            .aggregations
            .iter()
            .flat_map(|a| &a.keys)
            .eq(p.group_keys.iter().map(|g| &g.r#ref))
        || !p
            .blocks
            .iter()
            .filter(|b| b.kind == Kind::Window)
            .flat_map(|b| &b.exports)
            .filter(|id| p.windows.iter().any(|w| w.result == **id))
            .eq(p.windows.iter().map(|w| &w.result))
        || p.blocks.iter().filter(|b| b.kind == Kind::Let).count() != p.let_values.len()
    {
        return false;
    }
    let boundaries = |kind: &'static str| {
        p.result_boundaries
            .iter()
            .filter(move |b| b.kind.value() == kind)
            .map(|b| &b.r#ref)
    };
    if !boundaries("distinct").eq(p.distincts.iter().map(|d| &d.boundary))
        || !boundaries("relation_ordering").eq(p.orders.iter().map(|o| &o.boundary))
        || !boundaries("limit").eq(p.result_limits.iter().map(|l| &l.boundary))
    {
        return false;
    }
    for b in &p.blocks {
        let op = match b.kind {
            Kind::Let => None,
            Kind::Where => Some("row_filter"),
            Kind::Projection => Some("final_projection"),
            Kind::Aggregate => Some("group_aggregate"),
            Kind::Satisfying => Some("result_filter"),
            Kind::Window => Some("window_evaluation"),
            Kind::Qualify => Some("qualify"),
        };
        let first = b.predecessor.kind.value() == "input_use";
        if !b
            .operators
            .iter()
            .map(operator_kind)
            .eq(first.then_some("relation_input").into_iter().chain(op))
        {
            return false;
        }
        if b.kind == Kind::Aggregate
            && !p
                .aggregations
                .iter()
                .any(|a| a.block == b.r#ref && a.results == b.exports)
        {
            return false;
        }
        if b.kind == Kind::Let && !p.let_values.iter().any(|l| b.exports.contains(&l.port)) {
            return false;
        }
    }
    true
}
/// Whether a value reads a field of a row.
fn reads_field(plan: &ProjectSQLPlan, id: &IdRef) -> bool {
    let value = plan.expressions.get(id.position as usize);
    let mut operands = plan.operands.iter().filter(|o| o.parent == *id);
    value.is_some_and(|value| value.port().is_some())
        || operands.any(|o| reads_field(plan, &o.child))
}
/// Whether a test asks for None alone: `x is None`, or `same_value` with a value that DuckDB can know to be
/// None before it reads a row, as a constant, a parameter, `n + p` or `n if p > 1 else None`. One of
/// `a == b or a is None and b is None` of two values of the row does not: DuckDB takes all three for one
/// equality, by which it finds the rows of a JOIN.
fn asks_none<'p>(ast: &Ast, plan: &'p ProjectSQLPlan, edges: &Edges<'p>, test: &E) -> bool {
    let value = |id: &IdRef| {
        let value = plan.expressions.get(id.position as usize);
        value.filter(|value| value.r#ref() == id)
    };
    let above = |id: &IdRef| Some(&plan.operands.iter().find(|o| o.child == *id)?.parent);
    let is_none = |id: &IdRef| match value(id) {
        // A test of the row that chooses a None leaves the value open.
        Some(E::ProjectSQLLiteral(l)) => {
            matches!(ast.get(l.expression).value, LiteralValue::None)
                && !matches!(above(id).and_then(value), Some(E::ProjectSQLConditional(c))
                    if reads_field(plan, &c.condition))
        }
        Some(E::ProjectSQLParameterRead(p)) => {
            p.value_type.nullability != EffectiveNullability::NonNull
        }
        _ => false,
    };
    let reads_row = |side: &IdRef| {
        let side = value(side).map(|value| value.r#ref());
        let read = edges.read(side, |read| read.kind.value() == "definition");
        side.is_some_and(|side| reads_field(plan, side)) && !read.iter().any(is_none)
    };
    let E::ProjectSQLIsNull(n) = test else {
        return callee_name(test) == Some("same_value")
            && !_operands(ast, test).iter().all(reads_row);
    };
    if ast.get(n.expression).negated {
        return false;
    }
    let is_equality = |id: &IdRef| match value(id) {
        Some(E::ProjectSQLComparison(c)) if ast.get(c.expression).operator == "==" => {
            reads_row(&c.left) && reads_row(&c.right)
        }
        _ => false,
    };
    let is_paired = match above(&n.r#ref).and_then(above).and_then(value) {
        Some(E::ProjectSQLBinary(b)) if ast.get(b.expression).operator == "or" => {
            is_equality(&b.left) || is_equality(&b.right)
        }
        _ => false,
    };
    !is_paired
}
/// The queries around whose rows an `any(...)` or a collected list stands, and whether it stands in one of their
/// JOINs. An asof JOIN has none in its SQL.
fn queries_with_any<'p>(ast: &Ast, plan: &'p ProjectSQLPlan) -> HashSet<(&'p IdRef, bool)> {
    let joins = plan.joins.iter().filter(|j| MEMBERSHIP(j.kind).is_some());
    let lists = plan.collects.iter().filter_map(|list| {
        let block = plan.blocks.iter().find(|b| b.r#ref == list.block)?;
        Some((&block.definition, false))
    });
    let anys = plan.expressions.iter().filter_map(|value| {
        let E::ProjectSQLAny(any) = value else {
            return None;
        };
        let used = (plan.expression_block_uses.iter()).find(|u| u.r#ref == any.r#use)?;
        let join = (plan.joins.iter()).find(|j| j.r#ref == *any.site.block());
        let is_asof = join.is_some_and(|j| ast.get(j.source.source.r#use.clause).asof);
        (!is_asof).then_some((&used.consumer, join.is_some()))
    });
    let joins = joins.map(|j| (&j.definition, true));
    joins.chain(anys).chain(lists).collect()
}
/// Whether each test for None has another form, and by the last JOIN of a query those that a stage of their own
/// asks (`none_first`).
pub(super) type NoneTests = (bool, HashMap<IdRef, Vec<IdRef>>);
/// The tests that stand in the CASE around a test or a value, as the SQL has it (`Builder::guard`).
pub(super) type Guards = HashMap<IdRef, Vec<IdRef>>;
/// How a statement asks for the rows that an outer JOIN leaves without a partner. DuckDB 2.0.1 makes an anti JOIN
/// of a plain test for None, which has no fields of the partner. It misses that a test of another JOIN reads
/// one, but where the test compares the relations of that JOIN, and then ends in an internal error.
///
/// DuckDB makes such a test itself where it reads rows twice: it joins what each read asks of them by OR. A
/// query that is read twice is stored, so this test has only what is asked of its columns. DuckDB reads the rows
/// around an `any(...)` or a list twice too, back to the last JOIN or stored stage. So a stage that it stores asks
/// for None below it, and nothing else may ask for a field of the partner.
///
/// DuckDB takes a test and those in the CASE around it for one, once it has simplified away what made the test
/// one that can fail, as in `x * 1`. So the tests of `guards` count with each test and value.
pub(super) fn none_tests(ast: &Ast, plan: &ProjectSQLPlan, guards: &Guards) -> NoneTests {
    let other_form = || (true, HashMap::new());
    let mut first = HashMap::<_, Vec<_>>::new();
    let ports = (plan.join_ports.iter()).map(|port| (&port.r#ref, &port.nulling));
    let nulled: HashMap<_, _> = ports.filter(|(_, joins)| !joins.is_empty()).collect();
    let joins_once = plan.joins.len() < 2;
    let is_alone = plan.expression_block_uses.is_empty() && plan.collects.is_empty();
    if nulled.is_empty() || joins_once && is_alone {
        return (false, first);
    }
    let mut edges = edges(plan, None);
    // Of a query that a value names, the column that it reads, and not what decides which rows there are.
    let is_query = |read: &IdRef| read.kind.value() == "definition";
    // The JOINs whose rows without a partner a test asks for, and the fields that these can leave empty.
    let tests = (plan.expressions.iter()).filter(|test| asks_none(ast, plan, &edges, test));
    let asked = tests.flat_map(|test| edges.read([test.r#ref()], is_query));
    let asked = asked.filter_map(|port| nulled.get(&port).copied());
    let asked: HashSet<_> = asked.flatten().collect();
    let outer = (nulled.iter()).filter(|(_, joins)| joins.iter().any(|join| asked.contains(join)));
    let outer: HashSet<_> = outer.map(|(port, _)| *port).collect();
    if outer.is_empty() {
        return (false, first);
    }
    for (value, tests) in guards {
        tests.iter().for_each(|test| edges.value(value, test));
    }
    let read = |value: &IdRef| edges.read([value], is_query);
    let is_lost = |value: &IdRef| read(value).iter().any(|port| outer.contains(port));
    // The query whose `where` a filter is.
    let query_of = |filter: &ProjectSQLFilter| {
        let mut blocks = plan.blocks.iter().filter(|b| b.kind.value() == "where");
        let block = blocks.find(|b| b.r#ref == *filter_block(filter));
        block.map(|block| &block.definition)
    };
    // DuckDB joins the rows that an `any(...)` or a list reads, too.
    let anys = plan.expressions.iter().filter_map(|value| match value {
        E::ProjectSQLAny(any) => Some(&any.predicate),
        _ => None,
    });
    let is_listed = |query: &IdRef| plan.collects.iter().any(|list| list.producer == *query);
    let lists = (plan.filters.iter()).filter(|f| query_of(f).is_some_and(is_listed));
    if (anys.chain(lists.map(|filter| &filter.predicate))).any(is_lost) {
        return other_form();
    }
    if joins_once {
        return (false, first);
    }
    if !plan.unnests.is_empty() {
        return other_form();
    }
    let doubled = queries_with_any(ast, plan);
    // Whether an `any(...)` or a list stands above the JOINs of a query.
    let is_below = |query: &IdRef| {
        doubled.iter().any(|(reader, in_join)| {
            if *reader == query {
                !in_join
            } else {
                edges.read([*reader], |_| false).contains(query)
            }
        })
    };
    let mut readers: HashMap<&IdRef, usize> = HashMap::new();
    let named = plan.expression_block_uses.iter().map(|read| &read.producer);
    for query in (plan.input_uses.iter().map(|read| &read.producer)).chain(named) {
        *readers.entry(query).or_default() += 1;
    }
    let shared: HashSet<_> = (plan.bindings.definitions.iter())
        .filter(|query| readers.get(&query.r#ref) > Some(&1))
        .flat_map(|query| query.exports.iter().map(|export| &export.r#ref))
        .collect();
    let is_shared = |test: &E| {
        let read = read(test.r#ref());
        let mut columns = read.iter().filter(|port| shared.contains(port));
        columns.any(is_lost)
    };
    let inputs = plan.join_inputs.iter().filter(|i| i.producer.is_some());
    let inputs: HashMap<_, _> = inputs
        .flat_map(|input| input.ports.iter().map(move |port| (port, &input.r#ref)))
        .collect();
    let fields = |value: &IdRef| {
        let mut read = read(value);
        read.retain(|port| inputs.contains_key(port));
        read
    };
    // Whether a value has fields of two relations: of one with JOINs of its own, those that it joins.
    let mixes = |value: &IdRef| {
        let read = fields(value);
        let first = read.iter().filter(|port| fields(port).len() == 1);
        let relations: HashSet<_> = first.filter_map(|port| inputs.get(port)).collect();
        relations.len() > 1
    };
    let compared = |test: &E| {
        let compares = match test {
            E::ProjectSQLComparison(c) => !ast.get(c.expression).operator.ends_with("like"),
            _ => callee_name(test) == Some("same_value"),
        };
        (compares && !guards.contains_key(test.r#ref())).then(|| _operands(ast, test))
    };
    let is_mixed = |test: &E| match compared(test) {
        Some(sides) => sides.iter().any(mixes),
        None => mixes(test.r#ref()),
    };
    // Whether a test names a query, which is another relation for DuckDB.
    let names_query = |test: &E| {
        read(test.r#ref()).iter().any(|id| {
            let value = plan.expressions.get(id.position as usize);
            matches!(
                value.filter(|value| value.r#ref() == id),
                Some(
                    E::ProjectSQLAny(_)
                        | E::ProjectSQLRelationExists(_)
                        | E::ProjectSQLRelationMembership(_)
                        | E::ProjectSQLRelationScalar(_)
                )
            )
        })
    };
    let loses = |test: &E| is_mixed(test) || is_shared(test) || names_query(test);
    // Whether a test compares a field of the relation with these ports with one of the rows before it.
    let is_key = |test: &E, ports: &[IdRef]| {
        let value = |id: &IdRef| plan.expressions.get(id.position as usize);
        let sides = compared(test).unwrap_or_default();
        let sides = sides
            .iter()
            .filter_map(|side| Some(ports.contains(value(side)?.port()?)));
        matches!(sides.collect::<Vec<_>>()[..], [true, false] | [false, true])
    };
    // Whether a test for None reads its field from the last JOIN below it, and no value of a `let`.
    let is_first = |test: &E| {
        let read = edges.read([test.r#ref()], |port| outer.contains(port));
        let own = _operands(ast, test);
        let mut values = (read.iter()).filter(|value| value.kind.value() != "stage_port");
        asks_none(ast, plan, &edges, test) && values.all(|v| v == test.r#ref() || own.contains(v))
    };
    let tests = |id| {
        let tests = conjuncts(ast, plan, id).unwrap_or_default().into_iter();
        tests.filter(|test| is_lost(test.r#ref()))
    };
    let joins = plan.joins.iter().map(|join| (&join.definition, join));
    let last: HashMap<_, _> = joins.collect();
    for filter in &plan.filters {
        let join = query_of(filter).and_then(|query| last.get(query));
        for test in tests(&filter.predicate) {
            if loses(test) {
                return other_form();
            }
            if doubled.is_empty() {
                continue;
            }
            let Some(join) = join.filter(|_| is_first(test)) else {
                return other_form();
            };
            if is_below(&join.definition) {
                let tests = first.entry(join.r#ref.clone()).or_default();
                tests.push(test.r#ref().clone());
            }
        }
    }
    let in_joins = plan.joins.iter().any(|join| {
        let joined = plan.join_inputs.iter().find(|i| i.r#ref == join.inputs.1);
        let (Some(on), Some(joined)) = (&join.on, joined) else {
            return false;
        };
        // An outer JOIN holds a test of the rows before it alone too, and DuckDB can make it an inner one.
        tests(on).any(|test| match join.kind {
            _ if !doubled.is_empty() => true,
            AuthoredJoinKind::Inner => loses(test),
            _ => !is_key(test, &joined.ports) || is_shared(test),
        })
    });
    match in_joins {
        true => other_form(),
        false => (false, first),
    }
}
/// Whether a `like` or a `matches` takes its pattern from a row. DuckDB fails on one that it cannot read,
/// such as a `like` that ends in a lone `!`.
fn reads_pattern(ast: &Ast, plan: &ProjectSQLPlan, test: &E) -> bool {
    let searches = match test {
        E::ProjectSQLComparison(c) => {
            matches!(&*ast.get(c.expression).operator, "like" | "not like")
        }
        _ => callee_name(test) == Some("matches"),
    };
    let is_constant = |id: &IdRef| {
        matches!(
            plan.expressions.get(id.position as usize),
            Some(
                E::ProjectSQLLiteral(_)
                    | E::ProjectSQLBoundLiteral(_)
                    | E::ProjectSQLParameterRead(_)
            )
        )
    };
    searches && !_operands(ast, test).get(1).is_some_and(is_constant)
}
/// Whether a pattern of a row stands after another test, in a CASE that only a stage writes.
fn guards_pattern(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    let value = |id: &IdRef| plan.expressions.get(id.position as usize);
    let filters = plan.filters.iter();
    let mut pending: Vec<_> = (filters.filter_map(|filter| value(&filter.predicate)))
        .map(|test| (test, false))
        .collect();
    while let Some((test, is_later)) = pending.pop() {
        if is_later && reads_pattern(ast, plan, test) {
            return true;
        }
        let is_logical = matches!(test, E::ProjectSQLBinary(b)
            if matches!(&*ast.get(b.expression).operator, "and" | "or"));
        let parts = _operands(ast, test).into_iter().enumerate();
        pending.extend(
            parts.filter_map(|(i, part)| Some((value(&part)?, is_later || is_logical && i > 0))),
        );
    }
    false
}
pub(super) fn staged_inputs(ast: &Ast, plan: &ProjectSQLPlan) -> bool {
    !plan.windows.is_empty()
        || plan
            .bindings
            .definitions
            .iter()
            .filter(|d| !is_source_definition(d))
            .nth(1)
            .is_some()
        // A quotient reads its operands more than once, which only a stage writes.
        || plan.expressions.iter().any(|value| {
            matches!(value, E::ProjectSQLBinary(b)
                if b.value_type.resolved_type.name == "Decimal"
                    && matches!(ast.get(b.expression).operator.as_str(), "/" | "%"))
        })
        // So does the average of a Decimal; the total of a computed one adds up a stage's column.
        || plan.aggregates.iter().any(|a| {
            let computed = |value: &E| {
                a.arguments.first() == Some(value.r#ref()) && value.port().is_none()
            };
            a.value_type.resolved_type.name == "Decimal"
                && (aggregate_name(ast, a) == "avg" || plan.expressions.iter().any(computed))
        })
        || guards_pattern(ast, plan)
}

// Keep the flat emitter's SQL for single-operation projections. Nested
// calls and expressions need the intermediate types and ranges of a stage.
fn composed_projection(values: &_Values<'_>) -> bool {
    let hidden = projected_key_values(&values.plan);
    let selected = values.plan.projections.iter().map(|p| &p.expression);
    selected.chain(hidden.values()).any(|value| {
        let expr = values.expression(value);
        matches!(
            expr,
            E::ProjectSQLConditional(_)
                | E::ProjectSQLScalarCall(_)
                | E::ProjectSQLBinary(_)
                | E::ProjectSQLUnary(_)
        ) && projection_inputs(values.ast, expr).iter().any(|child| {
            !values.is_clock(child)
                && match values.expression(child) {
                    E::ProjectSQLConditional(_)
                    | E::ProjectSQLScalarCall(_)
                    | E::ProjectSQLBinary(_)
                    | E::ProjectSQLComparison(_)
                    | E::ProjectSQLIsNull(_) => true,
                    E::ProjectSQLUnary(u) => !matches!(
                        values.expression(&u.operand),
                        E::ProjectSQLLiteral(_) | E::ProjectSQLBoundLiteral(_)
                    ),
                    _ => false,
                }
        })
    })
}

// `-field`, or a field `+`, `-` or `*` a literal.
fn field_and_literal(ast: &Ast, expression: Expr) -> bool {
    let field = |e: Expr| matches!(e, Expr::NameExpr(_) | Expr::DottedNameExpr(_));
    let literal = |e: Expr| {
        matches!(e, Expr::LiteralExpr(id)
            if matches!(&ast.get(id).value, LiteralValue::Int(n)
                if n.decimal_unlimited().parse::<i64>().is_ok()))
    };
    match expression {
        Expr::UnaryExpr(id) => ast.get(id).operator == "-" && field(ast.get(id).operand),
        Expr::BinaryExpr(id) => {
            let e = ast.get(id);
            matches!(e.operator.as_str(), "+" | "-" | "*") && field(e.left) && literal(e.right)
        }
        _ => false,
    }
}

// Restrict the additional staged route to arithmetic over one source.
// A comparison involving only signed literals must keep its existing SQL.
fn checked_filter(values: &_Values<'_>) -> bool {
    let plan = &values.plan;
    if plan.sources.len() != 1
        || !plan.aggregations.is_empty()
        || !plan.distincts.is_empty()
        || !plan.let_values.is_empty()
    {
        return false;
    }
    let [filter] = plan.filters.as_slice() else {
        return false;
    };
    let E::ProjectSQLComparison(c) = values.expression(&filter.predicate) else {
        return false;
    };
    let mut computed = false;
    for reference in [&c.left, &c.right] {
        let value = values.expression(reference);
        if value.value_type().resolved_type.name != "Int" {
            return false;
        }
        if values.direct(value).is_some() || matches!(value, E::ProjectSQLLiteral(_)) {
            continue;
        }
        if !field_and_literal(values.ast, value.expression())
            || !_arithmetic(values.ast, value)
                .iter()
                .any(|operand| values.direct(values.expression(operand)).is_some())
        {
            return false;
        }
        computed = true;
    }
    computed
}

// A checked filter must not turn an unsupported output or sort key into a supported
// one merely because the staged renderer accepts more expression shapes.
fn checked_row(values: &_Values<'_>) -> bool {
    let outputs = values.outputs();
    checked_filter(values)
        && outputs.iter().all(|(projection, port, owner)| {
            port.is_some()
                || owner.is_some()
                || matches!(
                    values.computed(projection.as_ref(), &mut IndexMap::new()),
                    Ok(Some(_))
                )
        })
        && (values.plan.order_items.iter()).all(|item| {
            matches!(
                values.order(item, &outputs, &mut IndexMap::new()),
                Ok(Some(_))
            )
        })
}

// A Decimal computation, or a test of Decimals: one stage writes only a part of them.
fn decimal_value(values: &_Values<'_>) -> bool {
    let decimal = |e: &ProjectSQLExpression| e.value_type().resolved_type.name == "Decimal";
    values.plan.expressions.iter().any(|e| match e {
        E::ProjectSQLBinary(_)
        | E::ProjectSQLUnary(_)
        | E::ProjectSQLConditional(_)
        | E::ProjectSQLScalarCall(_) => decimal(e),
        E::ProjectSQLComparison(_) | E::ProjectSQLBetween(_) | E::ProjectSQLMembership(_) => {
            (_operands(values.ast, e).iter()).any(|v| decimal(values.expression(v)))
        }
        E::ProjectSQLCast(c) => decimal(e) || decimal(values.expression(&c.value)),
        _ => false,
    })
}

/// Whether a call reads a time in a time zone, which one stage does not write.
fn zone_conversion(values: &_Values<'_>) -> bool {
    let mut names = values.plan.expressions.iter().filter_map(callee_name);
    names.any(|name| matches!(name, "local" | "instant"))
}

// A Float quotient always needs a stage: one stage writes no Float `/`.
fn float_division(values: &_Values<'_>) -> bool {
    values.plan.expressions.iter().any(|e| {
        matches!(e, E::ProjectSQLBinary(b) if values.ast.get(b.expression).operator == "/")
            && e.value_type().resolved_type.name == "Float"
    })
}

/// The staged statement, or why it is refused (`None` leaves the statement to the
/// one-stage rules), whether that stands without asking the one-stage rules first:
/// they refuse every statement of more than one query, and a single query keeps stages
/// that take only the first staged forms, and whether a refusal stands for theirs in any case.
pub(super) fn build(
    values: &_Values<'_>,
    contract: &DuckDBContract,
) -> (Result<Arc<DuckDBStages>, Option<Refusal>>, bool, bool) {
    let plan = &values.plan;
    if !values.staged
        || (plan.sources.is_empty() && plan.values_bodies.is_empty())
        || !plan.relationship_matches.is_empty()
        || !plan.single_matches.is_empty()
        // A captured let has a form only where `collect` reads it.
        || !(plan.captures.iter())
            .all(|capture| (plan.collects.iter()).any(|c| c.captures.contains(&capture.r#ref)))
        || !plan.literal_slots.is_empty()
        || !plan.bind_uses.is_empty()
    {
        return (Err(None), false, false);
    }
    let mut defs: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| !is_source_definition(d))
        .collect();
    // Why the first staged path took a statement. A `let` value and a Float quotient, of
    // which one stage writes neither, and a Decimal computation came later.
    let first = defs.len() > 1
        || !plan.expression_block_uses.is_empty()
        || !plan.values_bodies.is_empty()
        || !plan.set_bodies.is_empty()
        || !plan.windows.is_empty()
        || plan
            .aggregates
            .iter()
            .any(|a| values.aggregate(a).is_none())
        || composed_projection(values)
        || checked_row(values);
    // Any other statement is refused in the words of the one-stage rules where they name the
    // refused clause.
    let named = first
        || !plan.let_values.is_empty()
        || float_division(values)
        || decimal_value(values)
        || zone_conversion(values);
    let Some(selected) = plan.exports.first().map(|e| &e.owner) else {
        return (Err(None), false, false);
    };
    if defs.last().is_none_or(|d| d.r#ref != *selected) || !covered(plan) {
        return (Err(None), false, false);
    }
    // The first pass decides admission; the second, a subset of it, writes only the definitions
    // and stage columns that the statement reads.
    let mut builder = Builder::new(values, None);
    let mut built = builder.definitions(contract, &defs, Some(selected));
    let wider = builder.wider;
    if built.is_some() && builder.statement.columns.len() == plan.exports.len() {
        (builder, defs, built) = second_pass(values, contract, defs, selected, values.loses_fields);
        // A pass more writes the lists with the fields that this one read.
        if built.is_some() && !plan.collects.is_empty() {
            builder = builder.of_lists();
            built = builder.definitions(contract, &defs, Some(selected));
        }
    }
    match built {
        Some(()) if builder.statement.columns.len() == plan.exports.len() => {
            builder.fence();
            // One stage keeps its SQL for a statement with parameters.
            let settled = defs.len() > 1
                || guards_pattern(values.ast, plan)
                || (first && !wider && plan.parameters.is_empty());
            if builder.placeholders().is_none() {
                return (Err(None), settled, named);
            }
            let settled = settled || values.loses_fields && values.staged;
            (Ok(Arc::new(builder.statement)), settled, named)
        }
        _ => (
            Err(builder.refused.or(builder.clause)),
            defs.len() > 1,
            named,
        ),
    }
}

/// The items by the place of their definition.
fn in_order<T>(
    items: &[Arc<T>],
    place: impl Fn(&T) -> Option<usize>,
) -> std::iter::Peekable<std::vec::IntoIter<&Arc<T>>> {
    let mut items = Vec::from_iter(items);
    items.sort_by_key(|item| place(item));
    items.into_iter().peekable()
}

type Definitions<'a> = Vec<&'a Arc<ProjectSQLDefinition>>;

/// The pass that writes only what the statement reads, with the order of its definitions: `defs`, but
/// for the relations that a later condition reads, which stand before a value that it keeps from
/// failing. Only the written SQL tells which tests stand in a CASE of others, so `none_tests` can ask
/// for the pass again, where the statement then `loses_fields`.
fn second_pass<'a>(
    values: &'a _Values<'a>,
    contract: &DuckDBContract,
    mut defs: Definitions<'a>,
    selected: &IdRef,
    loses_fields: bool,
) -> (Builder<'a>, Definitions<'a>, Option<()>) {
    let pass = |defs: &[_]| {
        let mut builder = Builder::new(values, Some(read_values(&values.plan)));
        builder.loses_fields = loses_fields;
        let built = builder.definitions(contract, defs, Some(selected));
        (builder, built)
    };
    let (mut builder, mut built) = pass(&defs);
    // Each round can show relations that the one before had not reached.
    for _ in 0..3 {
        let Some(order) = built.and_then(|()| reordered(&values.plan, &defs, &builder.wanted))
        else {
            break;
        };
        let next = pass(&order);
        if next.1.is_none() {
            break;
        }
        (defs, (builder, built)) = (order, next);
    }
    if !loses_fields && none_tests(values.ast, &values.plan, &builder.guards).0 {
        return second_pass(values, contract, defs, selected, true);
    }
    (builder, defs, built)
}

/// `defs` with each relation of `wanted`, and what it reads, before the definition that wants it; None
/// where none can move, as one that reads that definition cannot.
fn reordered<'a>(
    plan: &ProjectSQLPlan,
    defs: &[&'a Arc<ProjectSQLDefinition>],
    wanted: &[(IdRef, IdRef)],
) -> Option<Definitions<'a>> {
    let mut order = defs.to_vec();
    for (before, relation) in wanted {
        let mut reads = HashSet::new();
        let mut pending = vec![relation];
        while let Some(read) = pending.pop() {
            if reads.insert(read) {
                let rows = (plan.input_uses.iter()).filter(|u| u.consumer == *read);
                let tests = (plan.expression_block_uses.iter()).filter(|u| u.consumer == *read);
                pending.extend(rows.map(|u| &u.producer).chain(tests.map(|u| &u.producer)));
            }
        }
        let at = order.iter().position(|def| def.r#ref == *before);
        let Some(at) = at.filter(|_| !reads.contains(before)) else {
            continue;
        };
        let (first, rest): (Vec<_>, Vec<_>) =
            (order.split_off(at).into_iter()).partition(|def| reads.contains(&def.r#ref));
        order.extend(first.into_iter().chain(rest));
    }
    let is_new = order
        .iter()
        .zip(defs)
        .any(|(new, old)| new.r#ref != old.r#ref);
    is_new.then_some(order)
}

/// A statement for each stage of an emitted statement that collects lists or joins them, in the order
/// of the stages: DuckDB copies a list for each row of such a stage, outside its `memory_limit`.
/// None of them builds the lists that it measures.
pub(super) fn list_sizes(
    values: &_Values<'_>,
    contract: &DuckDBContract,
) -> Option<Vec<ListSizes>> {
    let plan = &values.plan;
    if plan.collects.is_empty() {
        return Some(Vec::new());
    }
    let defs =
        Vec::from_iter((plan.bindings.definitions.iter()).filter(|d| !is_source_definition(d)));
    let selected = &plan.exports.first()?.owner;
    let (mut builder, defs, built) =
        second_pass(values, contract, defs, selected, values.loses_fields);
    built?;
    builder = builder.of_lists();
    builder.sizes = Some(Vec::new());
    builder.definitions(contract, &defs, None)?;
    builder.sizes
}

impl Builder<'_> {
    fn definitions(
        &mut self,
        contract: &DuckDBContract,
        defs: &[&Arc<ProjectSQLDefinition>],
        selected: Option<&IdRef>,
    ) -> Option<()> {
        let values = self.values;
        let plan = &values.plan;
        let builder = self;
        let bounds = _bounds(contract, values);
        let units = _decimal_units(contract, values);
        builder.rows = values.source_rows();
        for (i, (_, s, ports)) in values.chain.as_ref()?.iter().enumerate() {
            builder.tables.insert(
                s.r#ref.clone(),
                format!("temp.main.{}", sql::_quoted(&sql::relation(i as i64))),
            );
            for port in ports {
                let n = values.number(port);
                let mut shape = Shape::new(
                    &_type_name(port)?,
                    port_nullability(port) == ProjectRowFieldNullability::Nullable,
                );
                if !TYPES.contains(&shape.tag.as_str()) && !data_column(&shape.tag) {
                    return None;
                }
                if shape.tag == "Decimal" {
                    shape.decimal = Some(_decimal(values.ast, plan, port)?);
                }
                shape.source = Some(n);
                shape.source_domain = true;
                shape.bounds = bounds.get(&n).copied();
                shape.units = units.get(&n).copied();
                builder.slots.insert(
                    port.r#ref().clone(),
                    Slot {
                        name: format!("\"c{n}\""),
                        shape,
                    },
                );
            }
        }
        let places = defs.iter().enumerate().map(|(at, def)| (&def.r#ref, at));
        let places: HashMap<_, _> = places.collect();
        let place = |def: &IdRef| places.get(def).copied();
        let mut remaining = in_order(&plan.blocks, |b| place(&b.definition));
        let mut sets = in_order(&plan.set_bodies, |s| place(&s.definition));
        let mut literals = in_order(&plan.values_bodies, |s| place(&s.definition));
        let mut joins = in_order(&plan.joins, |j| place(&j.definition));
        for def in defs.iter().copied() {
            let last = selected == Some(&def.r#ref);
            if plan.unnests.iter().any(|u| u.definition == def.r#ref) {
                // Its JOIN writes it.
                continue;
            }
            let captured =
                (plan.collects.iter()).any(|c| c.producer == def.r#ref && !c.captures.is_empty());
            if captured || !builder.writes(&def.r#ref) {
                // A let that its read writes, or a query that only an unread expression names.
                while literals.next_if(|s| s.definition == def.r#ref).is_some() {}
                while sets.next_if(|s| s.definition == def.r#ref).is_some() {}
                while joins.next_if(|j| j.definition == def.r#ref).is_some() {}
                while remaining.next_if(|b| b.definition == def.r#ref).is_some() {}
                continue;
            }
            if literals.next_if(|s| s.definition == def.r#ref).is_some() {
                if plan
                    .result_boundaries
                    .iter()
                    .any(|b| b.definition == def.r#ref)
                {
                    return None;
                }
                builder.values_body(def, last)?;
                continue;
            }
            if sets.next_if(|s| s.definition == def.r#ref).is_some() {
                if plan
                    .result_boundaries
                    .iter()
                    .any(|b| b.definition == def.r#ref && b.kind.value() == "distinct")
                {
                    return None;
                }
                builder.set(def, last)?;
                continue;
            }
            let mut predecessor = None;
            while let Some(join) = joins.next_if(|j| j.definition == def.r#ref) {
                if values.inputs.get(&join.inputs.0)?.predecessor.as_ref() != predecessor {
                    return None;
                }
                let site = Some(values.ast.get(join.source.source.r#use.clause).span.clone());
                builder.within(5.0, &join.r#ref, site, |s| s.join(join))?;
                predecessor = Some(&join.r#ref);
            }
            if let Some((join, tests)) = predecessor
                .filter(|_| !builder.loses_fields)
                .and_then(|join| values.none_first.get_key_value(join))
            {
                builder.none_first(join, tests)?;
            }
            loop {
                let block = remaining.next_if(|b| b.definition == def.r#ref)?;
                if let Some(previous) = predecessor {
                    if &block.predecessor != previous {
                        return None;
                    }
                } else if !plan
                    .input_uses
                    .iter()
                    .any(|i| i.r#ref == block.predecessor && i.consumer == def.r#ref)
                {
                    return None;
                }
                let projection = block.kind.value() == "projection";
                let place = if last && projection {
                    Place::Last
                } else {
                    Place::Stage
                };
                builder.block(block, def, place)?;
                if projection {
                    break;
                }
                predecessor = Some(&block.r#ref);
            }
        }
        if remaining.next().is_some()
            || sets.next().is_some()
            || literals.next().is_some()
            || joins.next().is_some()
        {
            return None;
        }
        Some(())
    }
}
