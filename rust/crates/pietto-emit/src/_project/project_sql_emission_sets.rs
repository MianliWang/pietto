//! Mirror of `pietto._project.project_sql_emission_sets` (`src/pietto/_project/project_sql_emission_sets.py`, 639 lines; Pietto 191f0eed).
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
use pietto_ast::ast_nodes::{Ast, Span};
use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
use pietto_plan::_project::project_sql_emission_parameters::{anchor_suffix, enum_type};
use pietto_plan::_project::project_sql_plan::ProjectSQLSourceBinding;
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef as Ref};
use pietto_plan::_project::project_sql_plan_sets::{
    ProjectSQLSetBody, ProjectSQLSetColumn, ProjectSQLSetInput, ProjectSQLSetOperand,
};
use pietto_project_core::_project::model::ProjectRowFieldNullability;
use pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceReason;
use pietto_semantic::semantic::decimal_types::{self, DecimalType};
use pyvalue::json::Value;

use crate::_project::project_sql_emission_ast::{
    OrCompiled, Producer, SQLSymbol, Scan, Unit, ValueRoot, canonical_is, hinted_problem, problem,
    row_value_roots, terminal_ref, unit_column,
};
use crate::_project::project_sql_emission_contract::{Blocker, BoundSource};
use crate::_project::project_sql_emission_enums as enums;
use crate::_project::project_sql_emission_rows::{
    self as rows, Realization, RowValue, StageColumn, value_nodes,
};
use crate::_project::project_sql_emission_scopes::PortOrCompiled;
use crate::_project::project_sql_emission_scopes::{
    ScopeDefinition, ScopeUse, Terminal, same_terminal,
};
use crate::py::BoolOrStr;
use pietto_plan::_project::project_sql_plan::{
    CompiledSQLPlan, CompiledSQLPort, CompiledSQLSource,
};
use pietto_project_base::_project::project_compiled_schema::{
    Record, SchemaError, Value as RecordValue,
};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

/// py: `_project/project_sql_emission_sets.py:25`
#[allow(non_snake_case)] // the Python dict, as its lookup
pub fn KIND_SPELLING(kind: SetOperationKind) -> &'static str {
    match kind {
        SetOperationKind::Union | SetOperationKind::RecursiveUnion => "UNION",
        SetOperationKind::Intersect => "INTERSECT",
        SetOperationKind::Except => "EXCEPT",
    }
}

/// py: `_project/project_sql_emission_sets.py:30`
#[allow(non_snake_case)] // the Python dict, as its lookup
pub fn QUANTIFIER_SPELLING(quantifier: SetOperationQuantifier) -> &'static str {
    match quantifier {
        SetOperationQuantifier::All => "ALL",
        SetOperationQuantifier::Distinct => "DISTINCT",
    }
}

/// py: `_project/project_sql_emission_sets.py:39`
/// The types whose rows every set operation compares.
pub const EQUIVALENCE_TAGS: &[&str] = &[
    "Int",
    "Bool",
    "Text",
    "Decimal",
    "Float",
    "Date",
    "Timestamp",
    "Instant",
    "Duration",
    "UUID",
    enums::TAG,
];

/// py: `_project/project_sql_emission_sets.py:43`
pub const MYSQL_SIGNED_SET_KINDS: &[&str] = &["my_smallint", "my_int", "my_bigint"];

/// py: `_project/project_sql_emission_sets.py:44`
#[allow(non_snake_case)] // the Python dict, as its lookup
pub fn NULLABILITY(nullability: ProjectRowFieldNullability) -> BoolOrStr {
    match nullability {
        ProjectRowFieldNullability::NonNull => BoolOrStr::Bool(false),
        ProjectRowFieldNullability::Nullable => BoolOrStr::Bool(true),
        ProjectRowFieldNullability::Unknown => BoolOrStr::Str("unknown".to_owned()),
    }
}

/// py: `_project/project_sql_emission_sets.py:49`
pub const DEMAND_RULE: &str = "R22";

/// py: `_project/project_sql_emission_sets.py:52`
/// `_scalar(value)` of an int or str field, as an f-string writes it.
pub fn _scalar(value: &dyn std::fmt::Display) -> String {
    value.to_string()
}

/// py: `_project/project_sql_emission_sets.py:56`
/// `_count(value)` of a tuple field.
pub fn _count<T>(value: &[T]) -> usize {
    value.len()
}

/// py: `_project/project_sql_emission_sets.py:61`
#[derive(Clone)]
pub struct SetOperandBody {
    pub position: i64,
    pub operand: OrCompiled<ProjectSQLSetOperand, CompiledSetSubject>,
    pub r#use: Arc<ScopeUse>,
    pub producer: Producer,
    /// The plan source binding the operand scans, when its producer is a source table.
    pub source: Option<OrCompiled<ProjectSQLSourceBinding, CompiledSQLSource>>,
    pub symbol: Arc<SQLSymbol>,
    pub columns: Vec<std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>>,
    pub inputs: Vec<OrCompiled<ProjectSQLSetInput, CompiledSQLPort>>,
}
pyvalue::identity_eq!(SetOperandBody);
impl SetOperandBody {
    /// py: line 73
    pub fn __repr__(&self) -> String {
        format!(
            "SetOperandBody(position={}, alias={}, columns=<{}>, producer=..., operand=...)",
            _scalar(&self.position),
            _scalar(&self.symbol.name),
            _count(&self.columns)
        )
    }
}

/// py: `_project/project_sql_emission_sets.py:82`
pub struct SetColumn {
    pub ordinal: i64,
    pub source: OrCompiled<ProjectSQLSetColumn, CompiledSetSubject>,
    pub export: PortOrCompiled,
    pub output: Terminal,
    pub inputs: Vec<std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>>,
    pub realization: std::sync::Arc<crate::_project::project_sql_emission_rows::Realization>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
}
pyvalue::identity_eq!(SetColumn);
impl SetColumn {
    /// py: line 95
    pub fn __repr__(&self) -> String {
        format!(
            "SetColumn(ordinal={}, label={}, inputs=<{}>, source=..., column=...)",
            _scalar(&self.ordinal),
            _scalar(&self.label),
            _count(&self.inputs)
        )
    }
}

/// py: `_project/project_sql_emission_sets.py:103`
#[derive(Clone)]
pub struct SetBody {
    pub definition: Arc<ScopeDefinition>,
    pub body: OrCompiled<ProjectSQLSetBody, CompiledSetBodySubject>,
    pub index: i64,
    pub kind: pietto_ast::ast_nodes::SetOperationKind,
    pub quantifier: pietto_ast::ast_nodes::SetOperationQuantifier,
    pub operands: Vec<std::sync::Arc<crate::_project::project_sql_emission_sets::SetOperandBody>>,
    pub columns: Vec<std::sync::Arc<crate::_project::project_sql_emission_sets::SetColumn>>,
    pub terminals: Vec<Terminal>,
    pub r#final: bool,
    pub symbol: Option<Arc<SQLSymbol>>,
    pub cte_columns: Vec<Arc<SQLSymbol>>,
    pub predicate: (),
    pub aggregation: (),
    pub window: (),
}
/// The edges of each recursive walk. MySQL stores them with a key by which it finds those of each
/// step, unless their table has one (`lookups::served_edges`). PostgreSQL reads the table again in
/// each step, by an index of the table: a statement reads one snapshot, so each step finds the same
/// rows. A view that gives other rows in another scan, such as one that calls `random()`, breaks the
/// premise of every source that is read twice.
pub(super) fn recursive_edges(units: &[Unit]) -> HashSet<Unit> {
    units
        .iter()
        .filter_map(|unit| {
            let Unit::Set(set) = unit else { return None };
            if set.kind != SetOperationKind::RecursiveUnion {
                return None;
            }
            let Producer::Unit(edge) = &set.operands.get(1)?.producer else {
                return None;
            };
            Some(edge.clone())
        })
        .collect()
}

/// The steps of each walk with a limit that another step reads, where the statement tests no rows.
/// MySQL stores them. It would merge them into one join of the table with itself, which it can begin at
/// edges that no seed reaches. But a test can keep few rows, and MySQL then begins that join at them.
pub(super) fn walk_steps(units: &[Unit]) -> HashSet<Unit> {
    // What a step joins with the edges: the seeds or the step before.
    fn before(unit: &Unit) -> Option<&Unit> {
        let Unit::Row(body) = unit else { return None };
        let Scan::Join(join) = &body.scan else {
            return None;
        };
        let own = match &body.definition.original {
            OrCompiled::Project(own) => own.entry.owner().is_walk_layer(),
            OrCompiled::Compiled(own) => own.entry.owner.is_walk_layer(),
        };
        match &join.body.inputs.0.producer {
            Producer::Unit(before) if own => Some(before),
            _ => None,
        }
    }
    // Whether a relation tests its own rows, those of a JOIN by a constant, or those of an `any(...)`.
    fn tests(unit: &Unit) -> bool {
        let values = row_value_roots(std::slice::from_ref(unit)).into_iter();
        let mut nodes = values.flat_map(|root| match root {
            ValueRoot::Value(value) => value_nodes(&value),
            _ => Vec::new(),
        });
        matches!(unit, Unit::Row(body) if body.predicate.is_some())
            || nodes.any(|node| match node {
                RowValue::SQLStageReference(_) | RowValue::SQLOperation(_) => false,
                RowValue::SQLBlockRead(_) => true,
                _ => matches!(unit, Unit::Join(_)),
            })
    }
    let steps = (units.iter().filter_map(before)).filter(|unit| before(unit).is_some());
    let mut steps: HashSet<Unit> = steps.cloned().collect();
    if !steps.is_empty() && units.iter().any(tests) {
        steps.clear();
    }
    steps
}

pyvalue::identity_eq!(SetBody);
name_debug!(SetOperandBody, SetColumn, SetBody);
impl SetBody {
    /// py: line 122
    /// The plan SET body names this unit wherever a stage block would.
    pub fn block(&self) -> &Arc<ProjectSQLSetBody> {
        &self.body
    }
    /// py: line 127
    pub fn __repr__(&self) -> String {
        format!(
            "SetBody(index={}, final={}, kind={}, quantifier={}, operands=<{}>, columns=<{}>)",
            self.index,
            if self.r#final { "True" } else { "False" },
            self.kind.value(),
            self.quantifier.value(),
            self.operands.len(),
            self.columns.len()
        )
    }
}

/// py: `_project/project_sql_emission_sets.py:136`
pub fn operator_spelling(kind: SetOperationKind, quantifier: SetOperationQuantifier) -> String {
    format!(
        "{} {}",
        KIND_SPELLING(kind),
        QUANTIFIER_SPELLING(quantifier)
    )
}

/// py: `_project/project_sql_emission_sets.py:140`
/// Every retained SET demand belongs to R22 (`entry.family.value`).
pub fn demand_rule(family: &str) -> Option<&'static str> {
    (family == "set").then_some(DEMAND_RULE)
}

/// py: `_project/project_sql_emission_sets.py:146`
pub fn bodies_by_definition(plan: &ProjectSQLPlan) -> IndexMap<Arc<Ref>, Arc<ProjectSQLSetBody>> {
    let mut result = IndexMap::new();
    for body in &plan.set_bodies {
        if result.contains_key(&body.definition) {
            return IndexMap::new();
        }
        result.insert(body.definition.clone(), body.clone());
    }
    result
}

/// py: `_project/project_sql_emission_sets.py:155`
/// Whether every SET body has the closed explicit shape this owner emits. (`kind` and
/// `quantifier` are closed enums here, always spelled.)
pub fn bodies_admitted(plan: &ProjectSQLPlan) -> bool {
    if plan.set_bodies.is_empty() {
        return true;
    }
    let operands: HashMap<&Arc<Ref>, &Arc<ProjectSQLSetOperand>> =
        plan.set_operands.iter().map(|o| (&o.r#ref, o)).collect();
    let columns: HashSet<&Arc<Ref>> = plan.set_columns.iter().map(|c| &c.r#ref).collect();
    if bodies_by_definition(plan).len() != plan.set_bodies.len() {
        return false;
    }
    plan.set_bodies.iter().all(|body| {
        body.fold == "source_order_left_fold"
            && (body.kind != SetOperationKind::RecursiveUnion
                || body.quantifier == SetOperationQuantifier::Distinct
                    && body.operands.len() == 2
                    && pietto_ast::syntax_admission::recursive_width(body.columns.len()).is_some())
            && body.operands.len() >= 2
            && !body.columns.is_empty()
            && body.operands.iter().all(|r| operands.contains_key(r))
            && body.columns.iter().all(|r| columns.contains(r))
            && body
                .operands
                .iter()
                .enumerate()
                .all(|(i, r)| operands[r].position == i as i64)
    })
}

/// py: `_project/project_sql_emission_sets.py:180`
/// The bounded node contribution of one SET unit.
pub fn node_count(unit: &SetBody) -> i64 {
    3 + unit.operands.len() as i64 * (2 + unit.columns.len() as i64)
}

/// py: `_project/project_sql_emission_sets.py:186`
/// The published operation-specific nullability rule over operand states.
pub fn nullability(kind: SetOperationKind, states: &[BoolOrStr]) -> BoolOrStr {
    let no = BoolOrStr::Bool(false);
    if kind == SetOperationKind::Except {
        return states[0].clone(); // IndexError on no operand, as Python
    }
    if kind == SetOperationKind::Intersect && states.contains(&no) {
        return no;
    }
    if states.iter().all(|state| *state == no) {
        return no;
    }
    if states
        .iter()
        .any(|s| matches!(s, BoolOrStr::Str(s) if s == "unknown"))
    {
        return BoolOrStr::Str("unknown".to_owned());
    }
    BoolOrStr::Bool(true)
}

/// py: `_project/project_sql_emission_sets.py:200`
/// One SET output's independently checked physical realization (`evidence`: the operands'
/// equivalence fields at this position).
pub fn column_realization(
    kind: SetOperationKind,
    quantifier: SetOperationQuantifier,
    column: &ProjectSQLSetColumn,
    inputs: &[Arc<StageColumn>],
    evidence: &[Option<ProjectRowEquivalenceReason>],
) -> Result<Arc<Realization>, (&'static str, &'static str)> {
    let realizations: Vec<&Realization> = inputs.iter().map(|item| &**item.realization()).collect();
    resolved_column_realization(
        kind,
        quantifier,
        &NULLABILITY(column.source.nullability),
        &realizations,
        evidence,
    )
}

/// `int(value)` of a JSON domain value (an int, a decimal string or a bool).
/// A contract may state a width of any size, so this stays an integer of any size.
fn py_int(value: &Value) -> pyvalue::PyInt {
    match value {
        Value::Int(v) => v.clone(),
        Value::Bool(b) => pyvalue::PyInt::from(i64::from(*b)),
        Value::Str(s) => {
            pyvalue::PyInt::parse(s).expect("ValueError: int() of a non-integer max_characters")
        }
        _ => panic!("TypeError: int() of a non-number max_characters"),
    }
}

/// The target and the digits of a Decimal column whose operands have other places, or an `Int`
/// among them (T4); None for any other column.
fn decimal_column(inputs: &[&Realization]) -> Option<(&'static str, DecimalType)> {
    let family = |item: &&&Realization| match item.storage.get("kind")? {
        kind if rows::str_is(kind, "pg_numeric") => Some("postgres"),
        kind if rows::str_is(kind, "my_decimal") => Some("mysql"),
        _ => None,
    };
    let family = inputs.iter().find_map(|item| family(&item))?;
    let digits: Vec<_> = (inputs.iter())
        .map(|item| operand_digits(family, item))
        .collect::<Option<_>>()?;
    let differ = digits.iter().any(|own| own.scale != digits[0].scale);
    let int = inputs.iter().any(|item| item.tag == "Int");
    (differ || int).then(|| (family, decimal_types::branches(&digits).digits))
}

/// What MySQL stores the texts or bytes of a set column in: a TEXT or a BLOB where an operand has
/// one, else the longest VARCHAR or VARBINARY.
fn mysql_text(inputs: &[&Realization]) -> Option<rows::Dict> {
    let mut widest: Option<(i128, &rows::Dict)> = None;
    for item in inputs {
        let kind = item.storage.get("kind")?;
        let is = |names: [&str; 2]| names.iter().any(|name| rows::str_is(kind, name));
        let length = if is(["my_utf8mb4_text", "my_blob"]) {
            i128::MAX
        } else {
            let length = item.storage.get("length").and_then(rows::int_wide);
            length.filter(|_| is(["my_varchar", "my_varbinary"]))?
        };
        if widest.is_none_or(|(most, _)| length > most) {
            widest = Some((length, &item.storage));
        }
    }
    widest.map(|(_, storage)| storage.clone())
}

/// MySQL sizes the working row from the anchor alone. Each vertex
/// component needs a single CHAR(n) cast that can hold either input.
fn too_wide_for_walk(input: &Realization) -> bool {
    input
        .storage
        .get("kind")
        .is_some_and(|k| rows::str_is(k, "my_utf8mb4_text"))
        && input
            .domain
            .get("max_characters")
            .and_then(rows::int_wide)
            .is_none_or(|n| !(0..=rows::MYSQL_VARCHAR_CHARACTERS).contains(&n))
}

fn operand_digits(family: &str, item: &Realization) -> Option<DecimalType> {
    if item.tag == "Int" {
        return Some(decimal_types::INT);
    }
    let (precision, scale) = rows::_decimal_parameters(family, item)?;
    Some(DecimalType { precision, scale })
}

/// Whether the SQL converts a value of an operand that may not fit its column. A server tests a
/// reader's condition in each operand, at times before those of the operand itself, and so converts
/// a value that they remove: such a set ends in a LIMIT on MySQL and is MATERIALIZED on PostgreSQL.
pub fn converts_checked(family: &str, unit: &SetBody) -> bool {
    let checked = |column: &SetColumn, read: &StageColumn| {
        let own = operand_digits(family, read.realization.as_deref()?)?;
        Some(may_not_fit(
            own,
            operand_digits(family, &column.realization)?,
        ))
    };
    (unit.columns.iter())
        .any(|column| (column.inputs.iter()).any(|read| checked(column, read) == Some(true)))
}

fn may_not_fit(own: DecimalType, column: DecimalType) -> bool {
    own.scale != column.scale && own.precision - own.scale > column.precision - column.scale
}

/// The SQL around an operand's value whose digits are not those of its column. A value that may
/// not fit fails: PostgreSQL's CAST does, and MySQL's gives the largest value instead.
pub fn operand_conversion(
    family: &str,
    input: Option<&Realization>,
    column: &Realization,
) -> Option<[String; 2]> {
    let input = input?;
    let own = operand_digits(family, input)?;
    let (precision, scale) = rows::_decimal_parameters(family, column)?;
    if input.tag == "Decimal" && own.scale == scale {
        return None;
    }
    let digits = DecimalType { precision, scale };
    Some(if family == "mysql" && may_not_fit(own, digits) {
        rows::decimal_guard(digits)
    } else {
        ["CAST(".to_owned(), rows::decimal_cast(family, digits)]
    })
}

/// The NULL that an operand gives for a column in which it is only None. PostgreSQL types the
/// first two operands of a set before it reads the third, so its NULL names the type. The statement's
/// last SELECT, a `shown` one, gives the labels of an `enum`.
pub fn untyped_null(family: &str, column: &Realization, shown: bool) -> Option<String> {
    if family != "postgres" {
        return Some("NULL".to_owned());
    }
    let Some(Value::Str(kind)) = column.storage.get("kind") else {
        return None;
    };
    let close = match rows::text_carrier(kind.as_str()?) {
        "pg_enum" if shown => enums::label_close(family).to_owned(),
        "pg_enum" => format!(" AS {})", enum_type(&column.storage)?),
        "pg_int2" => " AS pg_catalog.int2)".to_owned(),
        "pg_int4" => " AS pg_catalog.int4)".to_owned(),
        "pg_bytea" => " AS pg_catalog.bytea)".to_owned(),
        "pg_json" => " AS pg_catalog.json)".to_owned(),
        "pg_jsonb" => " AS pg_catalog.jsonb)".to_owned(),
        "pg_numeric" => rows::decimal_cast(family, operand_digits(family, column)?),
        // An explicit C on a missing path segment can conflict with
        // the implicit collation of the segments that supply text.
        "pg_text" if rows::text_collation(column)? != "C" => " AS pg_catalog.text)".to_owned(),
        kind => anchor_suffix(kind, None).ok()?,
    };
    Some(format!("CAST(NULL{close}"))
}

/// py: `_project/project_sql_emission_sets.py:220`
/// Original R22 representation rule over complete resolved operand facts (`inputs`: each
/// operand's `.realization` at this position).
pub fn resolved_column_realization(
    kind: SetOperationKind,
    quantifier: SetOperationQuantifier,
    expected_nullability: &BoolOrStr,
    inputs: &[&Realization],
    equivalence_reasons: &[Option<ProjectRowEquivalenceReason>],
) -> Result<Arc<Realization>, (&'static str, &'static str)> {
    let states: Vec<BoolOrStr> = inputs.iter().map(|item| item.nullable.clone()).collect();
    // An operand that is only None there takes the type of the others.
    let typed = |item: &&Realization| !rows::_typed_null(item);
    let left: Vec<&Realization> = inputs.iter().take(1).copied().filter(typed).collect();
    let all = inputs.len();
    let unequal = (inputs.iter().zip(equivalence_reasons))
        .any(|(item, reason)| typed(item) && reason.is_some());
    let inputs: Vec<&Realization> = inputs.iter().copied().filter(typed).collect();
    let inputs = inputs.as_slice();
    let Some(first) = inputs.first().copied() else {
        return Err(("PIE-B1002", "internal_set_column_logical_type_drift"));
    };
    if inputs.len() < all && rows::recovers("mysql") {
        return Err(("PIE-B1002", "set_column_storage_mismatch"));
    }
    let digits = decimal_column(inputs);
    let tag = if digits.is_some() {
        "Decimal"
    } else {
        first.tag.as_str()
    };
    if digits.is_none() && inputs.iter().any(|item| item.tag != tag) {
        return Err(("PIE-B1002", "internal_set_column_logical_type_drift"));
    }
    let union_all = (kind, quantifier) == (SetOperationKind::Union, SetOperationQuantifier::All);
    let admitted = match tag {
        // 0.1.11 took these in a UNION alone, or in no set.
        "Timestamp" if rows::recovers("mysql") => kind == SetOperationKind::Union,
        "Date" | "Instant" | "UUID" | "Bytes" | "Json" if rows::recovers("mysql") => false,
        // They compare no rows.
        "Bytes" | "Json" => union_all,
        _ => EQUIVALENCE_TAGS.contains(&tag),
    };
    if !admitted {
        return Err(("PIE-B1003", "set_row_types_not_admitted"));
    }
    // R2 has its own statement of a set, which nothing has qualified over MySQL's Float.
    let family = (!rows::extended_expressions("mysql")).then_some("postgres");
    if tag == "Float" && !union_all && !rows::float_carrier(first, family, true) {
        return Err(("PIE-B1003", "set_row_types_not_admitted"));
    }
    let mut storage = first.storage.clone();
    let mut domain = first.domain.clone();
    let mut proofs: Vec<Option<(i64, i64)>> = Vec::new();
    if tag == "Int" {
        // `{item.realization.storage["kind"] for item in inputs}`: KeyError without a kind.
        let mut kinds: Vec<&Value> = Vec::new();
        for item in inputs {
            let kind = item.storage.get("kind").expect("KeyError: kind");
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        let signed = rows::str_value("my_signed_int");
        if kinds.contains(&&signed)
            && kinds.iter().all(|k| {
                **k == signed
                    || MYSQL_SIGNED_SET_KINDS
                        .iter()
                        .any(|m| matches!(k, Value::Str(s) if s.as_str() == Some(m)))
            })
        {
            kinds.retain(|k| **k != signed);
            storage = rows::dict(&[("kind", "my_signed_int")]);
        }
        let widths: Vec<Option<i64>> = kinds
            .iter()
            .map(|k| match k {
                Value::Str(s) => s.as_str().and_then(|s| {
                    rows::INT_WIDTHS
                        .iter()
                        .find(|(n, _)| *n == s)
                        .map(|(_, w)| *w)
                }),
                _ => None,
            })
            .collect();
        let declared: Vec<Option<(i64, i64)>> =
            inputs.iter().map(|item| rows::int_bounds(item)).collect();
        proofs = inputs
            .iter()
            .map(|item| rows::proven_int_bounds(item))
            .collect();
        let differ = widths.iter().any(|width| *width != widths[0]);
        // MySQL joined Ints of two widths after 0.2.8.
        if widths.contains(&None) || declared.contains(&None) || differ && rows::recovers("mysql") {
            return Err(("PIE-B1002", "set_column_storage_mismatch"));
        }
        if differ && storage.get("kind") != Some(&signed) {
            // The widest type is the one that each target gives the column.
            let widest = |item: &&&Realization| item.storage.get("kind").and_then(rows::int_width);
            storage = (inputs.iter().max_by_key(widest).expect("operands").storage).clone();
        }
        let low = declared
            .iter()
            .flatten()
            .map(|b| b.0)
            .min()
            .expect("operands");
        let high = declared
            .iter()
            .flatten()
            .map(|b| b.1)
            .max()
            .expect("operands");
        domain = rows::Dict::new();
        domain.insert("kind".to_owned(), rows::str_value("int_range"));
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
    } else if let Some((family, digits)) = digits {
        if rows::recovers("mysql") {
            return Err(("PIE-B1002", "set_column_storage_mismatch"));
        }
        let column = rows::decimal_realization(family, digits, &BoolOrStr::Bool(true));
        (storage, domain) = (column.storage.clone(), column.domain.clone());
    } else if tag == "Decimal" {
        // Decimals of one scale take the size of the widest, in which every value is exact.
        let widen = |common: &mut rows::Dict, own: &rows::Dict| {
            let size = |values: &rows::Dict| values.get("precision").and_then(rows::int_wide);
            let mut sized = own.clone();
            if let (Some(_), Some(size)) = (own.get("precision"), common.get("precision")) {
                sized.insert("precision".to_owned(), size.clone());
            }
            let alike = sized == *common;
            if alike && size(own) > size(common) {
                common.clone_from(own);
            }
            alike
        };
        if !(inputs.iter()).all(|item| widen(&mut storage, &item.storage)) {
            return Err(("PIE-B1002", "set_column_storage_mismatch"));
        }
        if !(inputs.iter()).all(|item| widen(&mut domain, &item.domain)) {
            return Err(("PIE-B1005", "set_column_decimal_parameters_mismatch"));
        }
    } else {
        // MySQL compares the lengths, which a binding can still make different.
        if inputs
            .iter()
            .any(|item| matches!(item.storage.get("length"), Some(Value::Null)))
        {
            return Err(("PIE-B1003", "set_column_parameter_width_not_admitted"));
        }
        if let Some(widest) = mysql_text(inputs).filter(|_| !rows::recovers("mysql")) {
            storage = widest;
        } else if inputs.iter().any(|item| item.storage != storage) {
            // A BOOLEAN column of MySQL beside a test.
            let bools = ["my_bool01", "my_signed_bool"].map(rows::str_value);
            let bool01 =
                |item: &&Realization| (item.storage.get("kind")).is_some_and(|k| bools.contains(k));
            if !inputs.iter().all(bool01) || rows::recovers("mysql") {
                return Err(("PIE-B1002", "set_column_storage_mismatch"));
            }
            storage = rows::dict(&[("kind", "my_signed_bool")]);
        }
        if tag == "Text" {
            use crate::_project::project_sql_emission_rows as rows;
            let profile = rows::_text_domain(first);
            if inputs
                .iter()
                .any(|item| rows::_text_domain(item) != profile)
            {
                return Err(("PIE-B1005", "set_column_collation_mismatch"));
            }
            // The operands' one collation, or the one that the SQL of each writes.
            let compares =
                kind != SetOperationKind::Union || quantifier == SetOperationQuantifier::Distinct;
            if compares && inputs.iter().any(|item| rows::own_collation(item))
                || (inputs.iter())
                    .any(|item| rows::text_collation(item) != rows::text_collation(first))
            {
                for (key, value) in ["encoding", "collation", "padding"].iter().zip(profile) {
                    if let Some(value) = value {
                        domain.insert((*key).to_owned(), value.clone());
                    }
                }
            }
            // Its SQL names this one, which gives way to that of the edge key. Every collation that a
            // contract can declare compares equal texts by their bytes.
            if kind == SetOperationKind::RecursiveUnion && rows::declared_text("postgres", &domain)
            {
                domain.insert("collation".to_owned(), rows::str_value("default"));
            }
            // MySQL compares such texts in INTERSECT and EXCEPT after 0.2.8.
            if rows::recovers("mysql")
                && kind != SetOperationKind::Union
                && storage.get("kind") == Some(&rows::str_value("my_utf8mb4_text"))
                && inputs.iter().any(|item| {
                    let width = item.domain.get("max_characters").and_then(rows::int_wide);
                    !item.binding && width.is_some_and(|w| w > rows::MYSQL_VARCHAR_CHARACTERS)
                })
            {
                return Err(("PIE-B1002", "set_column_storage_mismatch"));
            }
            let zero = Value::Int(pyvalue::PyInt::from(0i64));
            let widths =
                || (inputs.iter()).map(|item| item.domain.get("max_characters").unwrap_or(&zero));
            // An operand without a width, such as string_agg, leaves the column without one.
            let widest = if widths().any(|width| matches!(width, Value::Null)) {
                Value::Null
            } else {
                Value::Int(widths().map(py_int).max().expect("operands"))
            };
            // Only the vertex columns enter the working row. The incoming
            // edge key has a NULL seed and is consumed by the join alone.
            if kind == SetOperationKind::RecursiveUnion
                && !left.is_empty()
                && inputs.iter().any(|item| too_wide_for_walk(item))
            {
                return Err(("PIE-B1002", "set_column_storage_mismatch"));
            }
            domain.insert("max_characters".to_owned(), widest);
        } else if inputs.iter().any(|item| item.domain != first.domain) {
            return Err(("PIE-B1002", "set_column_storage_mismatch"));
        }
    }
    let physical = nullability(kind, &states);
    if physical != *expected_nullability {
        return Err(("PIE-B1002", "internal_set_column_nullability_drift"));
    }
    if !union_all && unequal {
        return Err(("PIE-B1003", "set_row_types_not_admitted"));
    }
    let proof = if tag != "Int" || proofs.contains(&None) {
        None
    } else {
        Some((
            proofs
                .iter()
                .flatten()
                .map(|b| b.0)
                .min()
                .expect("operands"),
            proofs
                .iter()
                .flatten()
                .map(|b| b.1)
                .max()
                .expect("operands"),
        ))
    };
    // INTERSECT and EXCEPT take Text origins from the first operand, but
    // the Int proof above can vary with a binding in any operand.
    let given = if matches!(
        kind,
        SetOperationKind::Union | SetOperationKind::RecursiveUnion
    ) || tag == "Int"
    {
        inputs
    } else {
        left.as_slice()
    };
    Ok(Arc::new(
        Realization::new(tag, storage, physical, domain, proof).from_texts(given.iter().copied()),
    ))
}

/// `getattr(body.operation.owner.definition.body, "span", None)`: the SET body's span.
pub(super) fn set_body_span(ast: &Ast, body: &ProjectSQLSetBody) -> Option<Span> {
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
    match &body.operation.owner.definition {
        OccDef::Definition(D::SetRelationDef(id)) => Some(ast.get(ast.get(*id).body).span.clone()),
        OccDef::ValuesRelationDef(id) => Some(ast.get(ast.get(*id).body).span.clone()),
        // Python raises AttributeError: the owner's definition has no `body`.
        _ => panic!("AttributeError: SET owner definition has no body"),
    }
}

/// py: `_project/project_sql_emission_sets.py:304`
/// Realize one SET definition as its own closed unit. Python's `symbol` argument is always the
/// `SQLSymbol` class; `Err` is the `(code, detail, subject, location)` problem.
pub fn build_set_unit(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    sources: &[Arc<BoundSource>],
    definition: &Arc<ScopeDefinition>,
    body: &Arc<ProjectSQLSetBody>,
    uses_by_ref: &HashMap<Arc<Ref>, Arc<ScopeUse>>,
    source_refs: &HashMap<Arc<Ref>, Arc<ProjectSQLSourceBinding>>,
    by_definition: &HashMap<Arc<Ref>, Unit>,
    index: i64,
    r#final: bool,
) -> Result<Arc<SetBody>, Arc<Blocker>> {
    let exports = &definition.original.exports;
    let mut operands: Vec<&Arc<ProjectSQLSetOperand>> = plan
        .set_operands
        .iter()
        .filter(|o| Arc::ptr_eq(&o.body, &body.r#ref))
        .collect();
    operands.sort_by_key(|o| o.position);
    let inputs: HashMap<&Arc<Ref>, &Arc<ProjectSQLSetInput>> =
        plan.set_inputs.iter().map(|i| (&i.r#ref, i)).collect();
    let mut columns: Vec<&Arc<ProjectSQLSetColumn>> = plan
        .set_columns
        .iter()
        .filter(|c| Arc::ptr_eq(&c.body, &body.r#ref))
        .collect();
    columns.sort_by_key(|c| c.position);
    let same = |a: &[Arc<Ref>], b: &mut dyn Iterator<Item = &Arc<Ref>>| {
        let b: Vec<&Arc<Ref>> = b.collect();
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y))
    };
    if !same(&body.operands, &mut operands.iter().map(|o| &o.r#ref))
        || !same(&body.columns, &mut columns.iter().map(|c| &c.r#ref))
    {
        return Err(problem(
            "PIE-B1001",
            "internal_set_inventory_drift",
            &body.r#ref,
            None,
        ));
    }
    let mut realized_operands: Vec<Arc<SetOperandBody>> = Vec::new();
    for operand in operands {
        let use_ = match uses_by_ref.get(&operand.r#use.r#ref) {
            Some(use_)
                if Arc::ptr_eq(&use_.original, &operand.r#use)
                    && Arc::ptr_eq(&use_.original.consumer, &definition.original.r#ref) =>
            {
                use_
            }
            _ => {
                return Err(problem(
                    "PIE-B1001",
                    "internal_set_operand_use_not_bound",
                    &operand.r#ref,
                    None,
                ));
            }
        };
        let fields: Vec<Option<&Arc<ProjectSQLSetInput>>> = operand
            .fields
            .iter()
            .map(|r| inputs.get(r).copied())
            .collect();
        if fields.contains(&None) || fields.len() != use_.bindings.len() {
            return Err(problem(
                "PIE-B1001",
                "internal_set_operand_inventory_drift",
                &operand.r#ref,
                None,
            ));
        }
        let fields: Vec<&Arc<ProjectSQLSetInput>> = fields.into_iter().flatten().collect();
        let alias = SQLSymbol::new(
            0,
            operand.r#ref.clone(),
            format!("o{}", operand.r#ref.position),
        );
        let mut reads: Vec<Arc<StageColumn>> = Vec::new();
        let mut source = None;
        let producer;
        if let Some(bound) = source_refs.get(&use_.original.producer) {
            source = Some(bound.clone());
            let owner = bound.source.owner();
            let matches: Vec<&Arc<BoundSource>> = sources
                .iter()
                .filter(|s| Arc::ptr_eq(&s.owner, &owner))
                .collect();
            if matches.len() != 1 {
                return Err(problem(
                    "PIE-B1001",
                    "source_mapping_missing",
                    &bound.r#ref,
                    None,
                ));
            }
            let table = matches[0];
            producer = Producer::Source(table.clone());
            for (position, (field, link)) in fields.iter().zip(&use_.bindings).enumerate() {
                let found: Vec<_> = table
                    .fields
                    .iter()
                    .filter(|item| Arc::ptr_eq(&item.field, &link.canonical.field))
                    .collect();
                if found.len() != 1
                    || !matches!(&link.terminal, Terminal::ProjectSQLPort(p) if Arc::ptr_eq(p, &link.canonical))
                    || !same_terminal(&field.terminal.clone().into(), &link.terminal)
                    || !Arc::ptr_eq(&field.binding, &link.input_port)
                {
                    return Err(problem(
                        "PIE-B1001",
                        "internal_set_operand_terminal_not_bound",
                        &field.r#ref,
                        None,
                    ));
                }
                let Some(realization) = rows::field_realization(found[0]) else {
                    return Err(problem(
                        "PIE-B1004",
                        "set_operand_storage_missing",
                        &field.r#ref,
                        None,
                    ));
                };
                let mut column = StageColumn::new(
                    position as i64,
                    &found[0].column,
                    link.canonical.r#ref.clone().into(),
                    realization,
                );
                column.field = Some(found[0].clone());
                column.source_port = Some(link.canonical.r#ref.clone().into());
                reads.push(Arc::new(column));
            }
        } else {
            let Some(named) = by_definition.get(&use_.original.producer) else {
                return Err(problem(
                    "PIE-B1001",
                    "internal_named_producer_missing",
                    &operand.r#ref,
                    None,
                ));
            };
            producer = Producer::Unit(named.clone());
            for (position, (field, link)) in fields.iter().zip(&use_.bindings).enumerate() {
                let column = unit_column(named, position);
                if !column.terminal.is(terminal_ref(&link.terminal))
                    || !same_terminal(&field.terminal.clone().into(), &link.terminal)
                    || !Arc::ptr_eq(&field.binding, &link.input_port)
                {
                    return Err(problem(
                        "PIE-B1001",
                        "internal_set_operand_terminal_not_bound",
                        &field.r#ref,
                        None,
                    ));
                }
                let mut read = (*column).clone();
                read.position = position as i64;
                read.name = format!("c{position}");
                reads.push(Arc::new(read));
            }
        }
        realized_operands.push(Arc::new(SetOperandBody {
            position: operand.position,
            operand: operand.clone().into(),
            r#use: use_.clone(),
            producer,
            source: source.map(Into::into),
            symbol: alias,
            columns: reads,
            inputs: fields.into_iter().map(|f| f.clone().into()).collect(),
        }));
    }
    if columns.len() != exports.len() || exports.len() != definition.terminals.len() {
        return Err(problem(
            "PIE-B1001",
            "internal_set_terminal_denominator",
            &body.r#ref,
            None,
        ));
    }
    let mut realized_columns = Vec::new();
    for (ordinal, ((column, export), terminal)) in columns
        .iter()
        .zip(exports)
        .zip(&definition.terminals)
        .enumerate()
    {
        if !Arc::ptr_eq(&column.output, terminal_ref(terminal))
            || !canonical_is(terminal, export)
            || column.inputs.len() != realized_operands.len()
            || column
                .inputs
                .iter()
                .zip(&realized_operands)
                .any(|(r, operand)| !Arc::ptr_eq(r, &operand.inputs[ordinal].r#ref))
            || realized_operands
                .iter()
                .any(|operand| operand.columns.len() != columns.len())
        {
            return Err(problem(
                "PIE-B1001",
                "internal_set_column_inventory_drift",
                &column.r#ref,
                None,
            ));
        }
        let positional: Vec<Arc<StageColumn>> = realized_operands
            .iter()
            .map(|operand| operand.columns[ordinal].clone())
            .collect();
        let evidence: Vec<Option<ProjectRowEquivalenceReason>> = realized_operands
            .iter()
            .map(|operand| operand.inputs[ordinal].evidence.reason)
            .collect();
        let realization =
            match column_realization(body.kind, body.quantifier, column, &positional, &evidence) {
                Ok(realization) => realization,
                Err((code, detail)) => {
                    let wide = body.kind == SetOperationKind::RecursiveUnion
                        && detail == "set_column_storage_mismatch"
                        && ordinal < columns.len() / 2
                        && positional
                            .iter()
                            .any(|item| too_wide_for_walk(item.realization()));
                    let suggestion = wide.then(|| {
                        format!(
                            "The anchor and step destination each allow at most {} \
                             characters in this Text component. Set max_characters \
                             to each column's verified limit.",
                            rows::MYSQL_VARCHAR_CHARACTERS
                        )
                    });
                    return Err(hinted_problem(
                        code,
                        detail,
                        &column.r#ref,
                        set_body_span(ast, body),
                        suggestion,
                    ));
                }
            };
        let label = if r#final {
            export.identity.name.clone()
        } else {
            format!("c{ordinal}")
        };
        realized_columns.push(Arc::new(SetColumn {
            ordinal: ordinal as i64,
            source: (*column).clone().into(),
            export: export.clone().into(),
            output: terminal.clone(),
            inputs: positional,
            realization: realization.clone(),
            symbol: SQLSymbol::new(ordinal as i64 + 1, export.r#ref.clone(), label.clone()),
            column: Arc::new(StageColumn::new(
                ordinal as i64,
                &label,
                terminal_ref(terminal).clone().into(),
                realization,
            )),
            label,
        }));
    }
    Ok(Arc::new(SetBody {
        definition: definition.clone(),
        body: body.clone().into(),
        index,
        kind: body.kind,
        quantifier: body.quantifier,
        operands: realized_operands,
        columns: realized_columns,
        terminals: definition.terminals.clone(),
        r#final,
        symbol: (!r#final).then(|| SQLSymbol::new(index, body.r#ref.clone(), format!("p{index}"))),
        cte_columns: if r#final {
            Vec::new()
        } else {
            definition
                .terminals
                .iter()
                .enumerate()
                .map(|(i, t)| SQLSymbol::new(i as i64, terminal_ref(t).clone(), format!("c{i}")))
                .collect()
        },
        predicate: (),
        aggregation: (),
        window: (),
    }))
}

/// py: `_project/project_sql_emission_sets.py:488`
/// Every requirement this SET unit's own generated structures introduce.
pub fn requirements<R: crate::_project::project_sql_emission_ast::EmissionRequest + ?Sized>(
    request: &R,
    unit: &SetBody,
    naming: &[Arc<crate::_project::project_sql_emission_contract::Premise>],
) -> Vec<crate::_project::project_sql_emission_ast::GeneratedRequirement> {
    use crate::_project::project_sql_emission_ast::{
        GeneratedRequirement, Producer, scan_requirements,
    };
    use crate::_project::project_sql_emission_contract::PremiseScope;
    let encoding: Vec<_> = request
        .premises()
        .iter()
        .filter(|p| matches!(p.scope, PremiseScope::Statement) && p.key == "client_encoding")
        .cloned()
        .collect();
    let mut result = vec![GeneratedRequirement::new(
        "set_operation",
        &unit.body.r#ref(),
        DEMAND_RULE,
        naming.to_vec(),
    )];
    for operand in &unit.operands {
        result.push(GeneratedRequirement::new(
            "set_operand",
            &operand.operand.r#ref(),
            DEMAND_RULE,
            naming.to_vec(),
        ));
        if operand.source.is_some() {
            let Producer::Source(producer) = &operand.producer else {
                panic!("AttributeError: a source operand's producer is a bound source");
            };
            result.extend(scan_requirements(request, producer));
        }
    }
    for column in &unit.columns {
        let premises = if column.realization.tag == "Text" {
            encoding.clone()
        } else {
            Vec::new()
        };
        result.push(GeneratedRequirement::new(
            "set_column",
            &column.source.r#ref(),
            DEMAND_RULE,
            premises,
        ));
    }
    let requires_equivalence = match &unit.body {
        OrCompiled::Project(body) => body.requires_equivalence,
        OrCompiled::Compiled(body) => body.requires_equivalence(),
    };
    if requires_equivalence {
        result.push(GeneratedRequirement::new(
            "set_row_equivalence",
            &unit.body.r#ref(),
            DEMAND_RULE,
            Vec::new(),
        ));
    }
    result
}

/// py: `_project/project_sql_emission_sets.py:521`
/// Public evidence for one generated SET requirement (`kind`, `subject`), from its AST node:
/// `getattr(query, "units", ())`, so a row query (no units) has none.
pub fn requirement_evidence(
    units: &[crate::_project::project_sql_emission_ast::Unit],
    kind: &str,
    subject: &Arc<Ref>,
) -> Vec<indexmap::IndexMap<String, pyvalue::json::Value>> {
    use crate::_project::project_sql_emission_ast::Unit;
    use crate::_project::project_sql_emission_rows::{int_value, str_value};
    let entry = |pairs: Vec<(&str, pyvalue::json::Value)>| {
        vec![pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()]
    };
    for unit in units {
        let Unit::Set(unit) = unit else { continue };
        if matches!(kind, "set_operation" | "set_row_equivalence")
            && Arc::ptr_eq(&unit.body.r#ref, subject)
        {
            return entry(vec![
                ("kind", str_value(unit.kind.value())),
                ("quantifier", str_value(unit.quantifier.value())),
                ("operands", int_value(unit.operands.len() as i64)),
                ("fold", str_value(&unit.body.fold)),
            ]);
        }
        if kind == "set_column" {
            for column in &unit.columns {
                if Arc::ptr_eq(&column.source.r#ref, subject) {
                    let nullable = match &column.realization.nullable {
                        crate::py::BoolOrStr::Bool(b) => pyvalue::json::Value::Bool(*b),
                        crate::py::BoolOrStr::Str(text) => str_value(text),
                    };
                    return entry(vec![
                        ("position", int_value(column.ordinal)),
                        ("tag", str_value(&column.realization.tag)),
                        ("nullable", nullable),
                    ]);
                }
            }
        }
    }
    Vec::new()
}

/// py: `_project/project_sql_emission_sets.py:553`
#[derive(Debug)]
pub struct CompiledSetSubject {
    pub r#ref: Arc<CompiledIRReference>,
}
pyvalue::identity_eq!(CompiledSetSubject);

/// py: `_project/project_sql_emission_sets.py:558`
#[derive(Debug)]
pub struct CompiledSetBodySubject {
    pub r#ref: Arc<CompiledIRReference>,
    pub kind: pietto_ast::ast_nodes::SetOperationKind,
    pub quantifier: pietto_ast::ast_nodes::SetOperationQuantifier,
    pub fold: String,
}
pyvalue::identity_eq!(CompiledSetBodySubject);
impl CompiledSetBodySubject {
    /// py: line 565
    pub fn requires_equivalence(&self) -> bool {
        pietto_project_core::_project::project_set_operations::resolved_requires_equivalence(
            self.kind,
            Some(self.quantifier),
        )
    }
}

/// One operand's input to `build_compiled_unit`: `(producer, source, reads, use)` as
/// `_emit_compiled` gathers them (the producer unit or bound source, the compiled plan's source
/// when the producer is one, the producer's columns, the operand's scope use).
pub type CompiledSetProducer = (
    Producer,
    Option<Arc<CompiledSQLSource>>,
    Vec<Arc<StageColumn>>,
    Arc<ScopeUse>,
);

/// py: `_project/project_sql_emission_sets.py:571`
/// Realize the original six SET forms over fresh complete input uses.
///
/// # Errors
/// The Python exception class a malformed record raises (`KeyError`, `ValueError`,
/// `IndexError`; a field of another type is `TypeError`), or `COMPILED_LOGICAL_ONLY_FACT`.
pub fn build_compiled_unit(
    plan: &CompiledSQLPlan,
    record: &Record,
    definition: &Arc<ScopeDefinition>,
    producers: &[CompiledSetProducer],
) -> Result<Arc<SetBody>, SchemaError> {
    let (key_error, value_error, type_error) = (
        || SchemaError::Python("KeyError"),
        || SchemaError::Python("ValueError"),
        || SchemaError::Python("TypeError"),
    );
    let facts: IndexMap<_, _> = (plan.ir.completed.facts.iter())
        .map(|f| (&*f.address, f))
        .collect();
    let refs = &plan.references;
    let reference = |value: &RecordValue| {
        let address = value.address().ok_or_else(key_error)?;
        refs.get(address).cloned().ok_or_else(key_error)
    };
    let tuple = |value: &RecordValue| match value {
        RecordValue::Tuple(items) => Ok(items.clone()),
        _ => Err(type_error()),
    };
    let text = |value: &RecordValue| match value {
        RecordValue::Str(text) => Ok(text.clone()),
        _ => Err(type_error()),
    };
    let layout = tuple(record.get("layout")?)?;
    let [name, labels, aliases, r#final, index] = layout.as_slice() else {
        return Err(value_error());
    };
    let (RecordValue::Bool(r#final), RecordValue::Int(index)) = (r#final, index) else {
        return Err(type_error());
    };
    let aliases = tuple(aliases)?;
    let operand_addresses = tuple(record.get("operands")?)?;
    let mut operands = Vec::new();
    for (ordinal, (address, (producer, source, reads, r#use))) in
        operand_addresses.iter().zip(producers).enumerate()
    {
        let subject = reference(address)?;
        let alias = text(
            aliases
                .get(ordinal)
                .ok_or(SchemaError::Python("IndexError"))?,
        )?;
        operands.push(Arc::new(SetOperandBody {
            position: ordinal as i64,
            operand: OrCompiled::Compiled(Arc::new(CompiledSetSubject {
                r#ref: subject.clone(),
            })),
            r#use: r#use.clone(),
            producer: producer.clone(),
            source: source.clone().map(OrCompiled::Compiled),
            symbol: SQLSymbol::new(ordinal as i64, subject, alias),
            columns: reads.clone(),
            inputs: (r#use.bindings.iter())
                .map(|pair| pair.input_port.clone())
                .map(|port| match port {
                    OrCompiled::Compiled(port) => OrCompiled::Compiled(port),
                    OrCompiled::Project(_) => panic!("a compiled use binds compiled ports"),
                })
                .collect(),
        }));
    }
    if operand_addresses.len() != producers.len() {
        return Err(value_error());
    }
    let records = &plan.ir.completed.root.records;
    let mut columns = Vec::new();
    for (ordinal, address) in tuple(record.get("outputs")?)?.iter().enumerate() {
        let ordinal = ordinal as i64;
        let at = address.address().ok_or_else(key_error)?;
        let port = plan.ports.get(at).ok_or_else(key_error)?;
        // shortcut: Python stores a logical-only fact's None realization and fails later; a
        // verified compiled set output is realized, so None is refused here.
        let realization = facts.get(at).ok_or_else(key_error)?.require_realization()?;
        let name = port.identity.name.clone();
        let column = Arc::new(StageColumn::new(
            ordinal,
            &name,
            port.r#ref.clone().into(),
            realization.clone(),
        ));
        let output = records.get(at).ok_or_else(key_error)?;
        let source = reference(output.get("source")?)?;
        let inputs = (operands.iter())
            .map(|o| o.columns.get(ordinal as usize).cloned())
            .collect::<Option<Vec<_>>>()
            .ok_or(SchemaError::Python("IndexError"))?;
        columns.push(Arc::new(SetColumn {
            ordinal,
            source: OrCompiled::Compiled(Arc::new(CompiledSetSubject { r#ref: source })),
            export: OrCompiled::Compiled(port.clone()),
            output: Terminal::Compiled(port.clone()),
            inputs,
            realization,
            symbol: SQLSymbol::new(ordinal, port.r#ref.clone(), name.clone()),
            label: name,
            column,
        }));
    }
    let subject = reference(&RecordValue::Address(record.address.clone()))?;
    // `SetOperationKind(value)`: ValueError for any other value.
    let member = |name: &str| match record.get(name) {
        Ok(RecordValue::Str(text)) => Ok(Some(text.clone())),
        Ok(_) => Ok(None),
        Err(error) => Err(error),
    };
    let kind = (member("kind")?.as_deref())
        .and_then(SetOperationKind::from_value)
        .ok_or_else(value_error)?;
    let quantifier = (member("quantifier")?.as_deref())
        .and_then(SetOperationQuantifier::from_value)
        .ok_or_else(value_error)?;
    let labels = tuple(labels)?;
    if !labels.is_empty() && labels.len() != columns.len() {
        return Err(value_error());
    }
    let cte_columns = (columns.iter().zip(&labels).enumerate())
        .map(|(i, (c, label))| Ok(SQLSymbol::new(i as i64, c.export.r#ref(), text(label)?)))
        .collect::<Result<_, SchemaError>>()?;
    Ok(Arc::new(SetBody {
        definition: definition.clone(),
        body: OrCompiled::Compiled(Arc::new(CompiledSetBodySubject {
            r#ref: subject.clone(),
            kind,
            quantifier,
            fold: "source_order_left_fold".to_owned(),
        })),
        index: *index,
        kind,
        quantifier,
        operands,
        terminals: (columns.iter())
            .map(|c| Terminal::Compiled(c.export.compiled().clone()))
            .collect(),
        columns,
        r#final: *r#final,
        symbol: match name {
            RecordValue::None => None,
            name => Some(SQLSymbol::new(*index, subject, text(name)?)),
        },
        cte_columns,
        predicate: (),
        aggregation: (),
        window: (),
    }))
}
