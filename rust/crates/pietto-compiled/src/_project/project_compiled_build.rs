//! Mirror of `pietto._project.project_compiled_build` (`src/pietto/_project/project_compiled_build.py`, 3295 lines; Pietto 191f0eed).
//!
//! Trusted export of resolved compiler products, never source syntax transport. [`_Export`] walks
//! one verified project emission artifact and writes its records; Python's `id()`-keyed maps are
//! keyed by the `Arc` pointer of the same object.
// The emission nodes hold plan objects with interior mutability, as pietto-emit's own `Arc`s do.
#![allow(clippy::arc_with_non_send_sync)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, NodeId};
use pietto_emit::_project::project_needed_rows::key_name;
use pietto_emit::_project::project_premises::{
    Premise, StatementPremises, relied_evidence, request_premises,
};
use pietto_emit::_project::project_sql_emission::EmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_ast::{
    self as sql, Producer, RowColumn, SQLSelect, Scan, Unit,
};
use pietto_emit::_project::project_sql_emission_contract::{
    BoundField, BoundSource, PremiseScope, PreparedEmission, source_family,
};
use pietto_emit::_project::project_sql_emission_enums as enums;
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinOutput};
use pietto_emit::_project::project_sql_emission_nested::CollectColumn;
use pietto_emit::_project::project_sql_emission_rendering::{Access, declared_access};
use pietto_emit::_project::project_sql_emission_results::LimitValue;
use pietto_emit::_project::project_sql_emission_rows::{
    PlanRef, RowOriginal, RowValue, SQLBlockRead, SQLBlockTarget, SQLParameterRead, StageColumn,
    converted_zones, realization_of,
};
use pietto_emit::_project::project_sql_emission_sets::SetBody;
use pietto_emit::_project::project_sql_emission_unnest::UnnestRows;
use pietto_emit::_project::project_sql_emission_values::ValuesBody;
use pietto_emit::_project::project_sql_emission_windows::WindowSpecification;
use pietto_emit::py::{
    ResultColumnOrResultGroupColumn as RC, SQLColumnOrSQLLiteralColumn as SC, SQLScanOrSQLNamedUse,
    StageColumnOrNestedRead,
};
use pietto_plan::_project::project_sql_emission_parameters::{Original, Parameter, Slot};
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_project_base::_project::project_compiled_schema::{
    Address, COLLECT_OPERATOR, CompiledError, Conversion, Description, LATEST_ROW, MEMBERS,
    READ_ONCE, Record, Scalar, ScalarValue, SchemaError, Value, declaration_values, fields_of,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::ports::Realization;
use pietto_project_core::py::BoolOrStr;

use crate::_project::project_compiled_verification::{
    MEMBER_KINDS, bool_or_str_json, canonical, dict_json,
};
use crate::ports::ExecArtifactPort;

mod logical;
mod merge;
pub use logical::_LogicalExport;
pub use merge::{RetainedComponent, merge_retained_components};

type R<T> = Result<T, SchemaError>;

fn fail<T>(category: &str) -> R<T> {
    Err(CompiledError::new(category).into())
}

fn s(text: &str) -> Value {
    Value::str(text)
}

fn tuple(items: Vec<Value>) -> Value {
    Value::Tuple(items)
}

fn at(address: Address) -> Value {
    Value::Address(address)
}

fn addrs(items: &[Address]) -> Value {
    Value::Tuple(items.iter().cloned().map(Value::Address).collect())
}

fn opt<T>(value: Option<T>, f: impl FnOnce(T) -> Value) -> Value {
    value.map_or(Value::None, f)
}

fn key_error() -> SchemaError {
    SchemaError::Python("KeyError")
}

/// The `Arc` pointer Python's `id()` of the same object is.
pub(crate) fn key<T: ?Sized>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value).cast::<()>() as usize
}

pub(crate) fn unit_key(unit: &Unit) -> usize {
    match unit {
        Unit::Row(u) => key(u),
        Unit::Result(u) => key(u),
        Unit::Join(u) => key(u),
        Unit::Set(u) => key(u),
        Unit::Values(u) => key(u),
    }
}

/// Python identity of an anchor key: an `Arc`'s object or a plan ref's.
trait Keyed {
    fn k(&self) -> usize;
}
impl<T: ?Sized> Keyed for Arc<T> {
    fn k(&self) -> usize {
        key(self)
    }
}
impl Keyed for PlanRef {
    fn k(&self) -> usize {
        plan_ref_key(self)
    }
}
impl<T: Keyed + ?Sized> Keyed for &T {
    fn k(&self) -> usize {
        (**self).k()
    }
}

pub(crate) fn pyint(value: &pyvalue::PyInt) -> R<i64> {
    (value.decimal_unlimited().parse()).map_err(|_| SchemaError::Python("OverflowError"))
}

pub(crate) fn plan_ref_key(value: &PlanRef) -> usize {
    match value {
        PlanRef::Project(r) => key(r),
        PlanRef::Compiled(r) => key(r),
    }
}

/// `{False: "non_null", True: "nullable", "unknown": "unknown"}[nullable]`.
pub(crate) fn nullability(value: &BoolOrStr) -> R<&'static str> {
    match value {
        BoolOrStr::Bool(false) => Ok("non_null"),
        BoolOrStr::Bool(true) => Ok("nullable"),
        BoolOrStr::Str(s) if s == "unknown" => Ok("unknown"),
        BoolOrStr::Str(_) => Err(key_error()),
    }
}

/// `(realization.tag, nullability)` of a stage column.
pub(crate) fn realized(realization: &Realization) -> R<Value> {
    Ok(tuple(vec![
        s(&realization.tag),
        s(nullability(&realization.nullable)?),
    ]))
}

pub(crate) fn column_realization(column: &StageColumn) -> R<Value> {
    realized(
        column
            .realization
            .as_deref()
            .ok_or(SchemaError::Python("AttributeError"))?,
    )
}

/// `"nullable" if realization.nullable is True else "non_null"`.
pub(crate) fn realized_strict(realization: &Realization) -> Value {
    tuple(vec![
        s(&realization.tag),
        s(if matches!(realization.nullable, BoolOrStr::Bool(true)) {
            "nullable"
        } else {
            "non_null"
        }),
    ])
}

/// The canonical text of `{"storage", "nullable", "domain"}` of a realization.
pub(crate) fn physical(realization: &Realization) -> R<String> {
    use pyvalue::PyStr;
    use pyvalue::json::{Key, Value as Json};
    let document = Json::Object(vec![
        (
            Key::Str(PyStr::from("storage")),
            dict_json(&realization.storage),
        ),
        (
            Key::Str(PyStr::from("nullable")),
            bool_or_str_json(&realization.nullable),
        ),
        (
            Key::Str(PyStr::from("domain")),
            dict_json(&realization.domain),
        ),
    ]);
    String::from_utf8(canonical(&document)?).map_err(|_| SchemaError::Python("UnicodeDecodeError"))
}

/// py: line 58
pub fn _logical(value: &pietto_semantic::semantic::model::ValueType) -> Value {
    tuple(vec![
        s(enums::recorded(&value.resolved_type)),
        s(value.nullability.value()),
    ])
}

/// What a body reads (`_Export.producer`): a bound source, a generated unit or a CTE body of
/// the projection chain.
#[derive(Clone)]
pub enum Source {
    Bound(Arc<BoundSource>),
    Unit(Unit),
    Select(Arc<SQLSelect>),
    Unnest(Arc<UnnestRows>),
}

impl Source {
    pub(crate) fn key(&self) -> usize {
        match self {
            Self::Bound(b) => key(b),
            Self::Unit(u) => unit_key(u),
            Self::Select(u) => key(u),
            Self::Unnest(u) => key(u),
        }
    }
    pub(crate) fn of(producer: &Producer) -> Self {
        match producer {
            Producer::Unit(u) => Self::Unit(u.clone()),
            Producer::Source(b) => Self::Bound(b.clone()),
            Producer::Unnest(u) => Self::Unnest(u.clone()),
        }
    }
    /// `getattr(c, "column", None)` of each producer column.
    /// The positions of `producer.columns` that are `read.group` (by identity), or a withheld
    /// port of a read of that group.
    pub(crate) fn nested_positions(
        &self,
        read: &pietto_emit::_project::project_sql_emission_unnest::NestedRead,
    ) -> Vec<usize> {
        use pietto_emit::_project::project_sql_emission_nested::GroupColumn;
        let id = |group: &GroupColumn| match group {
            GroupColumn::Collect(c) => Arc::as_ptr(c).cast::<()>(),
            GroupColumn::Result(c) => Arc::as_ptr(c).cast::<()>(),
        };
        let ids: Vec<Option<*const ()>> = match self {
            Self::Unit(Unit::Row(u)) => (u.columns.iter())
                .map(|c| match c {
                    RowColumn::Collect(c) => Some(Arc::as_ptr(c).cast()),
                    RowColumn::ResultGroup(c) => Some(Arc::as_ptr(c).cast()),
                    _ => None,
                })
                .collect(),
            Self::Unit(Unit::Result(u)) => (u.columns.iter())
                .map(|c| match c {
                    RC::ResultGroupColumn(c) => Some(Arc::as_ptr(c).cast()),
                    RC::ResultColumn(_) => None,
                })
                .collect(),
            Self::Unit(Unit::Join(u)) => (u.columns.iter())
                .map(|c| match c {
                    JoinOutput::Group(c) => Some(Arc::as_ptr(c).cast()),
                    JoinOutput::Withheld(w) => w.read.as_ref().map(|r| id(&r.group)),
                    JoinOutput::Column(_) => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let group = Some(id(&read.group));
        (ids.iter().enumerate())
            .filter(|(_, c)| **c == group)
            .map(|(i, _)| i)
            .collect()
    }

    pub(crate) fn columns(&self) -> Vec<Option<Arc<StageColumn>>> {
        match self {
            Self::Bound(_) | Self::Select(_) => Vec::new(),
            Self::Unnest(u) => (u.columns.iter()).map(|c| Some(c.column.clone())).collect(),
            Self::Unit(Unit::Row(u)) => (u.columns.iter())
                .map(|c| Some(c.column().clone()))
                .collect(),
            Self::Unit(Unit::Result(u)) => (u.columns.iter())
                .map(|c| {
                    Some(match c {
                        RC::ResultColumn(c) => c.column.clone(),
                        RC::ResultGroupColumn(c) => c.column.clone(),
                    })
                })
                .collect(),
            Self::Unit(Unit::Join(u)) => (u.columns.iter())
                .map(|c| match c {
                    JoinOutput::Column(c) => Some(c.column.clone()),
                    JoinOutput::Withheld(_) => None,
                    JoinOutput::Group(c) => Some(c.column.clone()),
                })
                .collect(),
            Self::Unit(Unit::Set(u)) => {
                (u.columns.iter()).map(|c| Some(c.column.clone())).collect()
            }
            Self::Unit(Unit::Values(u)) => {
                (u.columns.iter()).map(|c| Some(c.column.clone())).collect()
            }
        }
    }
}

/// One body `ordinary_unit` exports: a generated unit or a projection-chain `SQLSelect`.
#[derive(Clone)]
pub enum Body {
    Unit(Unit),
    Select(Arc<SQLSelect>),
}

impl Body {
    pub(crate) fn key(&self) -> usize {
        match self {
            Self::Unit(u) => unit_key(u),
            Self::Select(u) => key(u),
        }
    }
}

/// A list operation's `(element alias, Collect block use, let ports)`.
type ListScope = (Option<Arc<sql::SQLSymbol>>, Address, Vec<Address>);

/// A JOIN's input contexts: `(id(symbol), producer, use)`.
type JoinInputs = [(usize, Source, Address)];

/// `id(read)` of a native use's original: its expression's ref, the window argument or the count.
pub(crate) fn original_key(original: &Original) -> usize {
    match original {
        Original::Expression(e) => key(e.r#ref()),
        Original::WindowArgument(a) => key(a),
        Original::Count(c) => key(c),
        Original::Compiled(_) => usize::MAX,
    }
}

/// `value.original.ref` of a row value, by identity.
pub(crate) fn row_ref(original: &RowOriginal) -> Option<usize> {
    match original {
        RowOriginal::Project(e) => Some(key(e.r#ref())),
        _ => None,
    }
}

pub(crate) fn original_ref(original: &Original) -> Option<usize> {
    match original {
        Original::Expression(e) => Some(key(e.r#ref())),
        _ => None,
    }
}

pub(crate) fn row_original(value: &RowValue) -> Option<usize> {
    match value {
        RowValue::SQLNull(v) => original_ref(&v.original),
        RowValue::SQLAnchor(v) => original_ref(&v.original),
        RowValue::SQLUnary(v) => original_ref(&v.original),
        RowValue::SQLParameterRead(v) => original_ref(&v.original),
        RowValue::SQLStageReference(v) => row_ref(&v.original),
        RowValue::SQLOperation(v) => row_ref(&v.original),
        RowValue::SQLBlockRead(v) => row_ref(&v.original),
        RowValue::SQLCapturedReference(v) => row_ref(&v.original),
        RowValue::SQLListOperation(v) => row_ref(&v.original),
    }
}

/// `id(value.original.expression)` of a literal, null or bound parameter: its literal node.
fn literal_node(ast: &Ast, original: &Original) -> R<usize> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    match original {
        Original::Expression(X::ProjectSQLLiteral(l)) => Ok(l.expression.raw().index()),
        Original::Expression(X::ProjectSQLBoundLiteral(l)) => Ok(l.expression.raw().index()),
        _ => {
            let _ = ast;
            Err(SchemaError::Python("AttributeError"))
        }
    }
}

/// The labels of `units[-1].columns` of an artifact (`inspect_project_sql_emission`'s
/// `columns`), for stand-ins of the exec port's `inspect`.
pub fn view_labels(artifact: &EmissionArtifactBase) -> Vec<String> {
    use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
    let columns: Vec<ColumnRef> = match &artifact.ast {
        Q::SQLSelect(select) => select
            .columns
            .iter()
            .cloned()
            .map(ColumnRef::Select)
            .collect(),
        Q::SQLRowQuery(query) => match query.bodies.last() {
            Some(Unit::Row(u)) => u.columns.iter().cloned().map(ColumnRef::Row).collect(),
            Some(Unit::Result(u)) => u.columns.iter().cloned().map(ColumnRef::Result).collect(),
            Some(unit) => return unit_labels(unit),
            None => Vec::new(),
        },
        Q::SQLJoinQuery(query) => match query.units.last() {
            Some(Unit::Row(u)) => u.columns.iter().cloned().map(ColumnRef::Row).collect(),
            Some(Unit::Result(u)) => u.columns.iter().cloned().map(ColumnRef::Result).collect(),
            Some(unit) => return unit_labels(unit),
            None => Vec::new(),
        },
        Q::CompiledSQLQuery(_) => Vec::new(),
    };
    columns.iter().map(|c| c.label().to_owned()).collect()
}

/// `column.label` of a JOIN, set or VALUES unit's columns (a withheld port's is `c<position>`).
fn unit_labels(unit: &Unit) -> Vec<String> {
    match unit {
        Unit::Join(u) => (u.columns.iter())
            .map(|c| match c {
                JoinOutput::Column(c) => c.label.clone(),
                JoinOutput::Group(c) => c.label.clone(),
                JoinOutput::Withheld(w) => format!("c{}", w.position),
            })
            .collect(),
        Unit::Set(u) => u.columns.iter().map(|c| c.label.clone()).collect(),
        Unit::Values(u) => u.columns.iter().map(|c| c.label.clone()).collect(),
        Unit::Row(_) | Unit::Result(_) => Vec::new(),
    }
}

/// `site.ordinal`.
pub(crate) fn site_ordinal(
    site: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite,
) -> i64 {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    match site {
        S::ProjectSQLExpressionSite(v) => v.ordinal,
        S::ProjectSQLJoinedSite(v) => v.ordinal,
        S::ProjectSQLMatchSite(v) => v.ordinal,
        S::ProjectSQLAggregateSite(v) => v.ordinal,
        S::ProjectSQLQualifySite(v) => v.ordinal,
    }
}

/// `predicate_identity(node)` of an AST node: its span and `getattr(node, "name", None)`.
pub(crate) fn node_identity(ast: &Ast, node: pietto_ast::ast_nodes::NodeId) -> R<Value> {
    use pietto_project_base::_project::project_compiled_schema::predicate_identity;
    let node = ast.node(node);
    let span = node.span().ok_or(SchemaError::Python("AttributeError"))?;
    Ok(predicate_identity(span, node.text_field("name")))
}

/// The operator name of the conversion of a `source` value.
pub(crate) fn cast_token(
    ast: &Ast,
    cast: &pietto_plan::_project::project_sql_plan_expressions::ProjectSQLCast,
    source: &str,
) -> R<String> {
    use pietto_project_core::_project::query_parameters::declared_decimal;
    let target = ast.get(cast.expression).target;
    Conversion::new(source, &ast.get(target).name, declared_decimal(ast, target))
        .map(|found| found.token())
        .ok_or(SchemaError::Python("KeyError"))
}

/// `(precision, scale)` of a Decimal realization, None for any other.
pub(crate) fn decimal_digits(realization: &Realization) -> R<Value> {
    let storage = |name: &str| -> R<Value> {
        match realization.storage.get(name) {
            Some(pyvalue::json::Value::Int(i)) => Ok(Value::Int(pyint(i)?)),
            Some(_) => Err(SchemaError::Python("TypeError")),
            None => Err(key_error()),
        }
    };
    Ok(if realization.tag == "Decimal" {
        tuple(vec![storage("precision")?, storage("scale")?])
    } else {
        Value::None
    })
}

/// The operation token of one `SQLOperation` (py lines 838-861); `source` is the type of its
/// first operand.
pub(crate) fn operation_token(
    ast: &Ast,
    role: &str,
    original: &ProjectSQLExpression,
    source: &str,
) -> R<String> {
    use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    Ok(match (role, original) {
        ("scalar_call", X::ProjectSQLScalarCall(call)) => call.callee_symbol.name.clone(),
        ("scalar_call", X::ProjectSQLAggregateArgumentCall(call)) => {
            call.callee_symbol.name.clone()
        }
        ("membership", X::ProjectSQLMembership(m)) => {
            if ast.get(m.expression).negated {
                "not_in".to_owned()
            } else {
                "in".to_owned()
            }
        }
        ("cast", X::ProjectSQLCast(c)) => cast_token(ast, c, source)?,
        ("conditional", _) => "if_else".to_owned(),
        ("between", _) => "between".to_owned(),
        ("not", _) => "not".to_owned(),
        ("null_test", X::ProjectSQLIsNull(t)) => {
            if ast.get(t.expression).negated {
                "is_not_null".to_owned()
            } else {
                "is_null".to_owned()
            }
        }
        (_, X::ProjectSQLUnary(u)) => ast.get(u.expression).operator.clone(),
        (_, X::ProjectSQLBinary(b)) => ast.get(b.expression).operator.clone(),
        (_, X::ProjectSQLComparison(c)) => ast.get(c.expression).operator.clone(),
        _ => return Err(SchemaError::Python("AttributeError")),
    })
}

/// py: `_project/project_compiled_build.py:62`
pub struct _Export<'a, E: ExecArtifactPort> {
    ast: &'a Ast,
    pub artifact: &'a EmissionArtifactBase,
    #[allow(dead_code)] // `inspect` runs through it once exec ports it
    exec: &'a E,
    request: Arc<PreparedEmission>,
    plan: Arc<ProjectSQLPlan>,
    records: IndexMap<Address, Option<Record>>,
    counts: HashMap<String, i64>,
    // shortcut: keyed by the record values, not `id(owner)`: Rust may hold one occurrence in two
    // `Arc`s where Python shares the object, and what else tells two owners of equal values apart.
    declarations: HashMap<(Vec<Value>, bool), Address>,
    sources: HashMap<usize, Address>,
    source_ports: HashMap<usize, Vec<Address>>,
    units: HashMap<usize, Address>,
    unit_ports: HashMap<usize, Vec<Address>>,
    join_refs: HashMap<usize, Address>,
    input_refs: HashMap<usize, Address>,
    pub match_uses: IndexMap<usize, Address>,
    pub requests: IndexMap<usize, Address>,
    guarded: bool,
    refinement: Option<crate::ports::Refinement>,
    sites: HashMap<usize, Address>,
    pub literals: IndexMap<usize, Address>,
    slots: HashMap<usize, Address>,
    reads: HashMap<usize, Address>,
    contexts: HashMap<usize, Address>,
    field_refs: HashMap<usize, Address>,
    /// Each `source_unique` by its source and its declaration.
    uniques: HashMap<(usize, NodeId), Address>,
    block_uses: Option<HashMap<usize, Address>>,
    current_unit: Option<Body>,
    capture_context: Option<(Source, Address)>,
    predicate_values: HashMap<usize, (Address, Vec<Option<Address>>)>,
    any_inputs: HashMap<usize, (Arc<SQLBlockTarget>, Address)>,
    /// `list_scopes`: a list operation's element alias, Collect block use and let ports, by
    /// the operation's plan ref, while its body is exported.
    list_scopes: HashMap<usize, ListScope>,
    any_uses: HashMap<usize, Address>,
    requirement_anchors: IndexMap<usize, Vec<Address>>,
    pub compatibility: Vec<Value>,
}

impl<'a, E: ExecArtifactPort> _Export<'a, E> {
    /// py: line 63. `compatibility` is `supported_compatibility()`, the composition root's
    /// context value (crate-dag 4.2). `build_compiled` sets `guarded`
    /// (Python's `guarded is not None`) and `refinement` (the verified refinement's facts).
    pub fn new(
        ast: &'a Ast,
        artifact: &'a EmissionArtifactBase,
        exec: &'a E,
        compatibility: Vec<Value>,
    ) -> R<Self> {
        // No values: the shell's `supported_compatibility()` raised (a value always holds
        // VERSIONS). Python raises it here, before anything later can refuse; the shell replays
        // it on this refusal (lead ruling R-W9-54).
        if compatibility.is_empty() {
            return fail("COMPILED_COMPATIBILITY");
        }
        let request = artifact.request.clone();
        let plan = (request.plan()).map_err(|_| SchemaError::Python("ValueError"))?;
        let parsed = &request
            .verification
            .completed
            .semantic_result
            .module_attribution_facts
            .as_ref()
            .ok_or(SchemaError::Python("AttributeError"))?
            ._authority
            .parse_result;
        pietto_project_core::_project::trusted_source::require_trusted_sources(
            &parsed.trusted_source_snapshots,
        )
        .map_err(|_| SchemaError::Python("TypeError"))?;
        Ok(Self {
            ast,
            artifact,
            exec,
            request,
            plan,
            records: IndexMap::new(),
            counts: HashMap::new(),
            declarations: HashMap::new(),
            sources: HashMap::new(),
            source_ports: HashMap::new(),
            units: HashMap::new(),
            unit_ports: HashMap::new(),
            join_refs: HashMap::new(),
            input_refs: HashMap::new(),
            match_uses: IndexMap::new(),
            requests: IndexMap::new(),
            guarded: false,
            refinement: None,
            sites: HashMap::new(),
            literals: IndexMap::new(),
            slots: HashMap::new(),
            reads: HashMap::new(),
            contexts: HashMap::new(),
            field_refs: HashMap::new(),
            uniques: HashMap::new(),
            block_uses: None,
            current_unit: None,
            capture_context: None,
            predicate_values: HashMap::new(),
            any_inputs: HashMap::new(),
            list_scopes: HashMap::new(),
            any_uses: HashMap::new(),
            requirement_anchors: IndexMap::new(),
            compatibility,
        })
    }

    /// py: line 113
    pub fn reserve(&mut self, kind: &str) -> Address {
        let counter = self.counts.entry(kind.to_owned()).or_insert(0);
        let address = Address::new(kind, *counter);
        *counter += 1;
        self.records.insert(address.clone(), None);
        address
    }

    /// py: line 120
    pub fn finish(&mut self, address: &Address, values: Vec<Value>) -> R<Address> {
        let width = fields_of(&address.kind).map_or(usize::MAX, <[&str]>::len);
        if !matches!(self.records.get(address), Some(None)) || values.len() != width {
            return fail("COMPILED_EXPORT_RECORD");
        }
        let record = Record {
            address: address.clone(),
            values,
        };
        self.records.insert(address.clone(), Some(record));
        Ok(address.clone())
    }

    /// py: line 128
    pub fn add(&mut self, kind: &str, values: Vec<Value>) -> R<Address> {
        let address = self.reserve(kind);
        self.finish(&address, values)
    }

    fn get(&self, address: &Address, name: &str) -> R<Value> {
        match self.records.get(address) {
            Some(Some(record)) => record.get(name).cloned(),
            Some(None) => Err(SchemaError::Python("AttributeError")),
            None => Err(key_error()),
        }
    }

    fn get_addr(&self, address: &Address, name: &str) -> R<Address> {
        match self.get(address, name)? {
            Value::Address(a) => Ok(a),
            _ => Err(key_error()),
        }
    }

    fn get_addrs(&self, address: &Address, name: &str) -> R<Vec<Address>> {
        match self.get(address, name)? {
            Value::Tuple(items) => items
                .into_iter()
                .map(|v| match v {
                    Value::Address(a) => Ok(a),
                    _ => Err(key_error()),
                })
                .collect(),
            _ => Err(SchemaError::Python("TypeError")),
        }
    }

    /// py: line 131
    pub fn declaration(&mut self, owner: &ProjectDeclarationOccurrence) -> R<Address> {
        let values = declaration_values(
            &owner.identity.module_path,
            owner.module_position,
            owner.declaration_position,
            owner.identity.namespace.value(),
            owner.identity.declaration_kind.value(),
            &owner.identity.declared_name,
            owner.let_position,
        );
        // A table function shares its reader's coordinates, and may share its name.
        let occurrence = (values.clone(), owner.table_function.is_some());
        if let Some(address) = self.declarations.get(&occurrence) {
            return Ok(address.clone());
        }
        let address = self.add("declaration", values)?;
        self.declarations.insert(occurrence, address.clone());
        Ok(address)
    }

    /// py: line 137
    pub fn source_meaning(&self, field: &BoundField) -> R<Value> {
        Self::source_meaning_of(field)
    }

    /// `_source_entry` and `verify_law` of one bound field: its meaning's tag, or `None`.
    pub(crate) fn source_meaning_of(field: &BoundField) -> R<Value> {
        use pietto_emit::_project::project_scalar_meaning::{_source_entry, verify_law};
        let entry = _source_entry(field.scalar_meaning.as_deref(), &field.field)
            .map_err(|_| SchemaError::Python("ScalarMeaningError"))?;
        let Some(entry) = entry else {
            return Ok(Value::None);
        };
        let name = &field.field.evidence.resolved_type.name;
        verify_law(&entry.law, name).map_err(|_| SchemaError::Python("ScalarMeaningError"))?;
        Ok(s(name))
    }

    /// py: line 147
    pub fn source_records(&mut self) -> R<()> {
        for source in self.request.sources.clone() {
            let address = self.reserve("source");
            self.sources.insert(key(&source), address.clone());
            let (mut fields, mut ports) = (Vec::new(), Vec::new());
            for f in &source.fields {
                let logical = tuple(vec![
                    s(enums::recorded_field(&f.field.evidence.resolved_type)),
                    s(f.field.effective_nullability.value()),
                ]);
                let representation = String::from_utf8(f.representation.clone())
                    .map_err(|_| SchemaError::Python("UnicodeDecodeError"))?;
                let meaning = self.source_meaning(f)?;
                let record = self.add(
                    "field",
                    vec![
                        at(address.clone()),
                        Value::Int(f.ordinal),
                        s(&f.name),
                        s(&f.column),
                        logical.clone(),
                        s(&representation),
                        opt(f.decimal.as_ref(), |d| {
                            tuple(vec![Value::Int(d.precision), Value::Int(d.scale)])
                        }),
                        meaning,
                    ],
                )?;
                fields.push(record.clone());
                self.field_refs.insert(key(&f.field), record.clone());
                ports.push(self.add(
                    "port",
                    vec![
                        at(address.clone()),
                        Value::Int(f.ordinal),
                        s(&f.name),
                        at(record),
                        logical,
                    ],
                )?);
            }
            self.source_ports.insert(key(&source), ports);
            let bindings: Vec<_> = (self.plan.sources.iter())
                .filter(|b| Arc::ptr_eq(&b.source.owner(), &source.owner))
                .cloned()
                .collect();
            if bindings.len() != 1 {
                return fail("COMPILED_EXPORT_SOURCE_BINDING");
            }
            let family = source_family(self.ast, &bindings[0]);
            let declaration = self.declaration(&source.owner)?;
            self.finish(
                &address,
                vec![
                    at(declaration),
                    s(&source.namespace),
                    s(&source.name),
                    addrs(&fields),
                    opt(family, s),
                ],
            )?;
        }
        Ok(())
    }

    /// py: line 192, with each wider key that `premises` hold.
    fn source_unique_records(&mut self, premises: &StatementPremises) -> R<()> {
        let mut seen = HashSet::new();
        for source in self.request.sources.clone() {
            let definitions: Vec<_> = (self.plan.bindings.definitions.iter())
                .filter(|d| Arc::ptr_eq(&d.entry.owner(), &source.owner))
                .cloned()
                .collect();
            if definitions.len() != 1 {
                return fail("COMPILED_SOURCE_KEY_OWNER");
            }
            let mut supports = Vec::new();
            for unique in &definitions[0].entry.active_properties().relational.keys {
                for fact in &unique.supports {
                    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport as F;
                    let F::CandidateKeyFact(fact) = fact else {
                        return Err(SchemaError::Python("AttributeError"));
                    };
                    supports.extend(fact.supports.iter().cloned());
                }
            }
            supports.extend(relied_evidence(&self.plan, premises, &source.owner));
            for support in supports {
                if !seen.insert(key(&support)) {
                    continue;
                }
                let ports = self.source_ports[&key(&source)].clone();
                let fields: Vec<Address> = (support.determinants.iter())
                    .map(|d| {
                        usize::try_from(d.source_field_identity().field_position)
                            .ok()
                            .and_then(|i| ports.get(i).cloned())
                            .ok_or(SchemaError::Python("IndexError"))
                    })
                    .collect::<R<_>>()?;
                let source_address = self.sources[&key(&source)].clone();
                let shape = self.declaration(&support.declaration.shape_occurrence)?;
                let address = self.add(
                    "source_unique",
                    vec![
                        at(source_address),
                        at(shape),
                        Value::Int(support.identity.declaration.shape_item_position),
                        addrs(&fields),
                        s(support.null_policy.value()),
                        s(support.origin.value()),
                        s(support.trust.value()),
                        s(support.enforcement.value()),
                    ],
                )?;
                let declared = support.declaration.unique.raw();
                self.uniques.insert((key(&source), declared), address);
            }
        }
        Ok(())
    }

    /// The facts of the stored data that the statement relies on, by source.
    fn reliance_records(&mut self, premises: StatementPremises) -> R<()> {
        let plan = self.plan.clone();
        for (binding, facts) in plan.sources.iter().zip(premises) {
            let source = (self.request.sources.iter())
                .find(|source| Arc::ptr_eq(&source.owner, &binding.source.owner()))
                .map(key)
                .ok_or_else(key_error)?;
            for fact in facts {
                let (kind, subject) = match &fact.subject {
                    Premise::NonNull(port) => ("non_null", self.field_refs.get(&key(&port.field))),
                    Premise::Unique(item) => ("unique", self.uniques.get(&(source, item.raw()))),
                    Premise::Collation(port) => {
                        ("collation", self.field_refs.get(&key(&port.field)))
                    }
                };
                let subject = at(subject.cloned().ok_or_else(key_error)?);
                let roles = fact.roles.iter().map(|role| s(role.value())).collect();
                let source = at(self.sources[&source].clone());
                self.add("reliance", vec![s(kind), source, subject, tuple(roles)])?;
            }
        }
        Ok(())
    }

    /// The time zones whose rules the statement needs of its server.
    fn zone_records(&mut self) -> R<()> {
        for zone in converted_zones(self.ast, &self.plan) {
            self.add("time_zone", vec![s(zone)])?;
        }
        Ok(())
    }

    /// What the program declares of the indexes and the parents of the sources (`Access`).
    fn access_records(&mut self) -> R<()> {
        let request = self.request.clone();
        for Access {
            source,
            fields,
            parent,
        } in declared_access(&request)
        {
            let source = &request.sources[source];
            let parent = parent.map(|(parent, fields)| (&request.sources[parent], fields));
            let described = |positions: Vec<i64>, of: &Arc<BoundSource>| -> R<Value> {
                let mut found = Vec::new();
                for position in positions {
                    let mut own = of.fields.iter();
                    let field = own
                        .find(|field| field.ordinal == position)
                        .ok_or_else(key_error)?;
                    found.push(
                        self.field_refs
                            .get(&key(&field.field))
                            .cloned()
                            .ok_or_else(key_error)?,
                    );
                }
                Ok(addrs(&found))
            };
            let fields = described(fields, source)?;
            let (parent, matches) = match parent {
                Some((parent, fields)) => (
                    at(self.sources[&key(parent)].clone()),
                    described(fields, parent)?,
                ),
                None => (Value::None, tuple(Vec::new())),
            };
            let source = at(self.sources[&key(source)].clone());
            self.add("access", vec![source, fields, parent, matches])?;
        }
        Ok(())
    }

    /// The several grouping sets of the record `aggregate`, and the keys that each flag among its
    /// values names.
    fn grouping_sets<'v>(
        &mut self,
        aggregate: &Address,
        sets: &[Vec<usize>],
        flags: impl Iterator<Item = (&'v Address, &'v Vec<usize>)>,
    ) -> R<()> {
        let places = |keys: &[usize]| -> R<Value> {
            let places = keys.iter().map(|key| i64::try_from(*key).map(Value::Int));
            let places: Result<Vec<_>, _> = places.collect();
            Ok(tuple(
                places.map_err(|_| SchemaError::Python("OverflowError"))?,
            ))
        };
        for (position, set) in (0..).zip(sets) {
            let fields = vec![at(aggregate.clone()), Value::Int(position), places(set)?];
            self.add("grouping_set", fields)?;
        }
        for (value, keys) in flags.filter(|(_, keys)| !keys.is_empty()) {
            self.add("grouping_flag", vec![at(value.clone()), places(keys)?])?;
        }
        Ok(())
    }

    /// py: line 226
    pub fn premise_records(&mut self) -> R<()> {
        use pietto_emit::_project::project_sql_emission_scopes::reference_source_ports;
        let references = reference_source_ports(&self.plan);
        for premise in self.request.premises.clone() {
            let scope = match &premise.scope {
                PremiseScope::Statement => s("statement"),
                PremiseScope::Expression(owner, context) => {
                    let context_key = key(context.r#ref());
                    if !self.contexts.contains_key(&context_key) {
                        let fields: Vec<Address> = (references.values())
                            .filter(|(expression, _)| expression.site() == *context)
                            .map(|(_, port)| {
                                self.field_refs
                                    .get(&key(&port.field))
                                    .cloned()
                                    .ok_or_else(key_error)
                            })
                            .collect::<R<_>>()?;
                        let declaration = self.declaration(context.owner())?;
                        let pietto_plan::_project::project_sql_plan_expressions::ProjectSQLSite::ProjectSQLExpressionSite(site) = context else {
                            return Err(SchemaError::Python("AttributeError"));
                        };
                        let block = site.block.clone();
                        let address = self.add(
                            "expression_context",
                            vec![
                                at(declaration),
                                s(context.r#ref().kind.value()),
                                Value::Int(context.r#ref().position),
                                s(block.kind.value()),
                                Value::Int(block.position),
                                addrs(&fields),
                            ],
                        )?;
                        self.contexts.insert(context_key, address);
                    }
                    let declaration = self.declaration(owner)?;
                    tuple(vec![
                        at(declaration),
                        at(self.contexts[&context_key].clone()),
                    ])
                }
                PremiseScope::Source(owner) => at(self.declaration(owner)?),
                PremiseScope::CompiledSource(_) | PremiseScope::CompiledExpression(..) => {
                    return Err(SchemaError::Python("AttributeError"));
                }
            };
            let value = String::from_utf8(premise.value.clone())
                .map_err(|_| SchemaError::Python("UnicodeDecodeError"))?;
            self.add(
                "premise",
                vec![
                    Value::Int(premise.position),
                    s(&premise.key),
                    scope,
                    s(&value),
                ],
            )?;
        }
        Ok(())
    }

    /// py: line 257 (the primary export passes no `plan`: the request's).
    pub fn literal_records(&mut self) -> R<()> {
        use pietto_ast::ast_nodes::Expr as X;
        let plan = self.plan.clone();
        for (index, site) in plan.literal_sites.iter().enumerate() {
            let p = &site.position;
            let mut ancestry = Vec::new();
            for (parent, position) in &p.ancestry {
                let name = match parent {
                    X::UnaryExpr(_) => "unary",
                    X::BinaryExpr(_) => "binary",
                    X::ComparisonExpr(_) => "comparison",
                    X::IsNullExpr(_) => "null_test",
                    X::BetweenExpr(_) => "between",
                    X::CallExpr(_) => "call",
                    X::ConditionalExpr(_) => "conditional",
                    X::MembershipExpr(_) => "membership",
                    X::RelationMembershipExpr(_) => "relation_membership",
                    X::CastExpr(_) => "cast",
                    X::AnyExpr(_) => "exists",
                    // A list operation's body and test (S06) lie under its generator.
                    X::GeneratorExpr(_) => "generator",
                    _ => return fail("COMPILED_EXPORT_ANCESTRY"),
                };
                ancestry.push(tuple(vec![s(name), Value::Int(*position)]));
            }
            let declaration = self.declaration(&p.owner)?;
            let reference = self.add(
                "site",
                vec![
                    at(declaration),
                    s(p.role.value()),
                    Value::Int(index as i64),
                    tuple(ancestry),
                    s(site.disposition.value()),
                    opt(site.reason.as_ref(), |r| s(r.value())),
                ],
            )?;
            self.sites.insert(key(site), reference.clone());
            use pietto_ast::ast_nodes::LiteralValue as L;
            let (tag, value) = match &p.value(self.ast) {
                L::None => {
                    let address = self.add("null_literal", vec![at(reference)])?;
                    self.literals.insert(p.literal.raw().index(), address);
                    continue;
                }
                L::Bool(b) => ("Bool", ScalarValue::Bool(*b)),
                L::Int(i) => ("Int", ScalarValue::Int(pyint(i)?)),
                L::Float(f) => ("Float", ScalarValue::Float(*f)),
                L::Decimal(d) => ("Decimal", ScalarValue::Decimal((**d).clone())),
                L::Str(t) => ("Text", ScalarValue::Str(t.to_string())),
                L::Date(d) => ("Date", ScalarValue::Str(d.isoformat())),
                L::DateTime(t) => ("Timestamp", ScalarValue::Str(t.isoformat())),
            };
            let scalar = Value::Scalar(Scalar {
                tag: tag.to_owned(),
                value,
            });
            let address = self.add("literal", vec![s(tag), scalar, at(reference)])?;
            // Each use of a named frame retains its own literal site. The
            // first use defines the shared SQL window and its bound reads.
            if p.role
                == pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralRole::Frame
            {
                self.literals
                    .entry(p.literal.raw().index())
                    .or_insert(address);
            } else {
                self.literals.insert(p.literal.raw().index(), address);
            }
        }
        for slot in &plan.literal_slots {
            let site = self.sites[&key(&slot.site)].clone();
            let literal = self.literals[&slot.site.position.literal.raw().index()].clone();
            let address = self.add("slot", vec![at(site), at(literal), s(slot.tag.value())])?;
            self.slots.insert(key(slot), address);
        }
        // A retained owner's plan exports no parameter and no native use.
        let selected = (self.request.plan()).is_ok_and(|p| Arc::ptr_eq(&p, &plan));
        let mut parameters = HashMap::new();
        for parameter in plan.parameters.iter().filter(|_| selected) {
            let declaration = self.declaration(&parameter.owner)?;
            let name = self.ast.get(parameter.declaration).name.clone();
            let address = self.add(
                "parameter",
                vec![
                    at(declaration),
                    Value::Int(parameter.ordinal),
                    s(&name),
                    s(&parameter.tag),
                    Value::Bool(parameter.value_type.nullability.value() == "nullable"),
                    opt(parameter.decimal, |(p, s)| {
                        tuple(vec![Value::Int(p), Value::Int(s)])
                    }),
                ],
            )?;
            parameters.insert(parameter.ordinal, address);
        }
        let uses = if selected {
            self.artifact.parameter_uses.clone()
        } else {
            Vec::new()
        };
        for r#use in uses {
            let owner = match (&r#use.parameter, &r#use.slot) {
                (Some(Parameter::Project(parameter)), _) => {
                    // One record per read, in native order; a call that writes an operand again
                    // binds its reads again.
                    let original = original_key(&r#use.original);
                    if !self.reads.contains_key(&original) {
                        let parameter = parameters[&parameter.ordinal].clone();
                        let read = self.add("parameter_read", vec![at(parameter)])?;
                        self.reads.insert(original, read);
                    }
                    self.reads[&original].clone()
                }
                (None, Some(Slot::Project(slot))) => self.slots[&key(slot)].clone(),
                _ => return Err(key_error()),
            };
            self.add(
                "native_use",
                vec![
                    at(owner),
                    Value::Int(r#use.ordinal),
                    Value::Int(r#use.server_index),
                    s(&r#use.physical_type),
                ],
            )?;
        }
        Ok(())
    }

    /// py: line 352
    pub(crate) fn producer(scan: &Scan) -> Source {
        match scan {
            Scan::Source(scan) => Source::Bound(scan.realization.clone()),
            Scan::Named(scan) => Source::Unit(scan.body.clone()),
            Scan::Stage(scan) => Source::Unit(Unit::Row(scan.body.clone())),
            Scan::Join(scan) => Source::Unit(Unit::Join(scan.body.clone())),
            Scan::Input(input) => Source::of(&input.producer),
            Scan::Result(scan) => Source::Unit(Unit::Row(scan.body.clone())),
        }
    }

    pub(crate) fn select_producer(scan: &SQLScanOrSQLNamedUse) -> Source {
        match scan {
            SQLScanOrSQLNamedUse::SQLScan(scan) => Source::Bound(scan.realization.clone()),
            SQLScanOrSQLNamedUse::SQLNamedUse(scan) => Source::Select(scan.cte.body.clone()),
        }
    }

    /// py: line 366
    fn producer_ref(&self, producer: &Source) -> R<Address> {
        let k = producer.key();
        (self.sources.get(&k).or_else(|| self.units.get(&k)))
            .cloned()
            .ok_or_else(key_error)
    }

    /// py: line 373
    fn producer_ports(&self, producer: &Source) -> R<Vec<Address>> {
        let k = producer.key();
        (self
            .source_ports
            .get(&k)
            .or_else(|| self.unit_ports.get(&k)))
        .cloned()
        .ok_or_else(key_error)
    }

    /// The position of the producer column `read` names (`_Export.read`'s index search).
    fn read_index(&self, read: &StageColumn, producer: &Source) -> R<usize> {
        let indexes: Vec<usize> = match producer {
            Source::Bound(bound) => (bound.fields.iter().enumerate())
                .filter(|(_, f)| read.field.as_ref().is_some_and(|r| Arc::ptr_eq(r, f)))
                .map(|(i, _)| i)
                .collect(),
            _ => (producer.columns().iter().enumerate())
                .filter(|(_, c)| c.as_ref().is_some_and(|c| c.terminal == read.terminal))
                .map(|(i, _)| i)
                .collect(),
        };
        if indexes.len() != 1 {
            return fail("COMPILED_EXPORT_READ");
        }
        Ok(indexes[0])
    }

    /// py: line 380
    fn read(&mut self, read: &StageColumn, producer: &Source, r#use: &Address) -> R<Address> {
        let index = self.read_index(read, producer)?;
        let port = self.producer_ports(producer)?[index].clone();
        self.add("read", vec![at(port), at(r#use.clone()), s("value")])
    }

    /// py: line 394
    fn anchor(&mut self, reference: Option<usize>, address: &Address) {
        let Some(reference) = reference else {
            return;
        };
        let bucket = self.requirement_anchors.entry(reference).or_default();
        if !bucket.contains(address) {
            bucket.push(address.clone());
        }
    }

    fn anchor_ref(&mut self, reference: impl Keyed, address: &Address) {
        self.anchor(Some(reference.k()), address);
    }

    /// The bookkeeping of `scalar` after `scalar_value` (py lines 401-406).
    fn scalar_done(
        &mut self,
        reference: Option<usize>,
        address: Address,
        r#use: Option<&Address>,
        join_inputs: Option<&JoinInputs>,
    ) -> Address {
        self.anchor(reference, &address);
        let uses = match join_inputs {
            Some(inputs) if !inputs.is_empty() => {
                inputs.iter().map(|(_, _, u)| Some(u.clone())).collect()
            }
            _ => vec![r#use.cloned()],
        };
        if let Some(reference) = reference {
            self.predicate_values
                .insert(reference, (address.clone(), uses));
        }
        address
    }

    /// py: line 401
    fn scalar(
        &mut self,
        value: &RowValue,
        producer: Option<&Source>,
        r#use: Option<&Address>,
        join_inputs: Option<&JoinInputs>,
    ) -> R<Address> {
        let address = self.scalar_value(value, producer, r#use, join_inputs)?;
        Ok(self.scalar_done(row_original(value), address, r#use, join_inputs))
    }

    /// `self.literals[id(value.original.expression)]` of a literal, null or bound parameter.
    fn literal_of(&self, original: &Original) -> R<Address> {
        let node = literal_node(self.ast, original)?;
        self.literals.get(&node).cloned().ok_or_else(key_error)
    }

    /// py: line 408
    fn any_records(&mut self) -> R<()> {
        use pietto_project_base::_project::project_compiled_schema::any_context;
        use pietto_semantic::py::JoinFilterClauseOrWhereClause as C;
        let plan = self.plan.clone();
        for r#use in plan.existence_generators() {
            let joins: Vec<_> = (plan.joins.iter())
                .filter(|j| j.source.condition.r#use.clause == r#use.clause)
                .collect();
            let C::JoinFilterClause(context) = r#use.context else {
                return fail("COMPILED_EXPORT_ANY_STAGE");
            };
            let [join] = joins.as_slice() else {
                return fail("COMPILED_EXPORT_ANY_STAGE");
            };
            if join.position != r#use.input_ordinal - 1
                || join.source.condition.r#use.identity.join_position != r#use.input_ordinal - 1
            {
                return fail("COMPILED_EXPORT_ANY_STAGE");
            }
            let stage = (self.join_refs.get(&key(&join.r#ref)).cloned()).ok_or_else(key_error)?;
            self.add(
                "any_filter",
                vec![
                    at(stage),
                    node_identity(self.ast, r#use.expression.raw())?,
                    s("join_filter"),
                    node_identity(self.ast, context.raw())?,
                    Value::Int(r#use.preceding_join_count),
                ],
            )?;
        }
        let generators = self.plan.scalar_existence_generators();
        for expression in self.plan.expressions.clone() {
            let ProjectSQLExpression::ProjectSQLAny(expression) = expression else {
                continue;
            };
            let origin = expression.evidence.input.binding.origin.clone();
            if !generators.iter().any(|g| Arc::ptr_eq(g, &origin)) {
                return fail("COMPILED_EXPORT_ANY_ORIGIN");
            }
            let read =
                (self.any_uses.get(&key(&expression.r#use)).cloned()).ok_or_else(key_error)?;
            let context = any_context(self.ast.kind(origin.authored_context))?;
            self.add(
                "any_value",
                vec![
                    at(read),
                    node_identity(self.ast, origin.authored_expression.raw())?,
                    s(context),
                    node_identity(self.ast, origin.authored_context)?,
                    Value::Int(origin.authored_join_count),
                ],
            )?;
        }
        Ok(())
    }

    /// py: line 449
    fn predicate_records(&mut self) -> R<()> {
        use pietto_plan::_project::project_sql_plan::{predicate_bindings, predicate_expression};
        use pietto_project_base::_project::project_compiled_schema::row_bindings;
        use pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding as B;
        let same = |a: &B, b: &B| match (a, b) {
            (B::ProjectRelationBindingOccurrence(a), B::ProjectRelationBindingOccurrence(b)) => {
                Arc::ptr_eq(a, b)
            }
            (
                B::ProjectResolvedModuleRelationReference(a),
                B::ProjectResolvedModuleRelationReference(b),
            ) => Arc::ptr_eq(a, b),
            (B::ProjectAnyRowBinding(a), B::ProjectAnyRowBinding(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        let plan = self.plan.clone();
        for site in &plan.expression_sites {
            let predicate =
                predicate_expression(site).map_err(|_| SchemaError::Python("ValueError"))?;
            let Some(predicate) = predicate.filter(|p| !p.calls.is_empty()) else {
                continue;
            };
            let expressions: HashMap<_, _> = (plan.expressions.iter())
                .filter(|item| item.site() == *site)
                .map(|item| (item.node(), key(item.r#ref())))
                .collect();
            let value = |this: &Self, node: pietto_ast::ast_nodes::NodeId| {
                (expressions.get(&node))
                    .and_then(|r| this.predicate_values.get(r))
                    .cloned()
                    .ok_or_else(|| {
                        SchemaError::from(CompiledError::new(
                            "COMPILED_EXPORT_PREDICATE_EXPRESSION",
                        ))
                    })
            };
            let (root, uses) = value(self, predicate.expression.raw())?;
            if uses.is_empty() || uses.iter().any(Option::is_none) {
                return fail("COMPILED_EXPORT_PREDICATE_SCOPE");
            }
            let uses: Vec<Address> = uses.into_iter().flatten().collect();
            let mut owners: Vec<Value> = Vec::new();
            for r#use in &uses {
                let consumer = self.get(r#use, "consumer")?;
                if !owners.contains(&consumer) {
                    owners.push(consumer);
                }
            }
            if owners.len() != 1 {
                return fail("COMPILED_EXPORT_PREDICATE_SCOPE");
            }
            let records: pietto_project_base::_project::project_compiled_schema::Records =
                (self.records.iter())
                    .filter_map(|(a, r)| Some((Arc::new(a.clone()), Arc::new(r.clone()?))))
                    .collect();
            let bindings = predicate_bindings(self.ast, site)
                .map_err(|_| SchemaError::Python("ValueError"))?;
            let mut groups = Vec::new();
            for r#use in &uses {
                for ports in row_bindings(&records, r#use)? {
                    groups.push((r#use.clone(), ports));
                }
            }
            if bindings.len() != groups.len()
                && (predicate.argument_bindings.iter().flatten())
                    .any(|b| !matches!(b, B::ProjectAnyRowBinding(_)))
            {
                return fail("COMPILED_EXPORT_PREDICATE_BINDINGS");
            }
            if predicate.calls.len() != predicate.argument_bindings.len() {
                return Err(SchemaError::Python("ValueError"));
            }
            for (call, arguments) in predicate.calls.iter().zip(&predicate.argument_bindings) {
                let address = self.reserve("predicate_call");
                if call.arguments.len() != arguments.len() {
                    return Err(SchemaError::Python("ValueError"));
                }
                let mut described = Vec::new();
                for (ordinal, (argument, binding)) in
                    call.arguments.iter().zip(arguments).enumerate()
                {
                    let (r#use, ports) = if let B::ProjectAnyRowBinding(any) = binding {
                        let expression = any.resolution.read.expression;
                        let local: Vec<_> = (plan.expression_block_uses.iter())
                            .filter(|item| item.edge.expression() == expression)
                            .collect();
                        let found = match local.as_slice() {
                            [item] => self.any_uses.get(&key(&item.r#ref)).cloned(),
                            _ => None,
                        };
                        let Some(r#use) = found else {
                            return fail("COMPILED_EXPORT_PREDICATE_ARGUMENT");
                        };
                        let rows = row_bindings(&records, &r#use)?;
                        let [ports] = rows.as_slice() else {
                            return Err(SchemaError::Python("ValueError"));
                        };
                        (r#use.clone(), ports.clone())
                    } else {
                        let positions: Vec<usize> = (bindings.iter().enumerate())
                            .filter(|(_, item)| same(item, binding))
                            .map(|(i, _)| i)
                            .collect();
                        if positions.len() != 1 {
                            return fail("COMPILED_EXPORT_PREDICATE_ARGUMENT");
                        }
                        groups[positions[0]].clone()
                    };
                    let position = match binding {
                        B::ProjectRelationBindingOccurrence(b) => b.identity.binding_position,
                        _ => 0,
                    };
                    let parameter = self.ast.get(argument.parameter).name.clone();
                    described.push(self.add(
                        "predicate_argument",
                        vec![
                            at(address.clone()),
                            Value::Int(ordinal as i64),
                            s(&parameter),
                            node_identity(self.ast, argument.shape.raw())?,
                            Value::Int(position),
                            at(r#use),
                            addrs(&ports),
                        ],
                    )?);
                }
                let role = site.role().value();
                let mut equalities = Vec::new();
                for item in &call.mandatory_equalities {
                    equalities.push(at(value(self, item.raw())?.0));
                }
                let expanded = value(self, call.expanded.raw())?.0;
                self.finish(
                    &address,
                    vec![
                        owners[0].clone(),
                        s(if role == "match" { "on" } else { role }),
                        Value::Int(site_ordinal(site)),
                        Value::Int(call.ordinal),
                        node_identity(self.ast, call.template.declaration.raw())?,
                        node_identity(self.ast, call.call.raw())?,
                        at(root.clone()),
                        at(expanded),
                        addrs(&described),
                        tuple(equalities),
                    ],
                )?;
            }
        }
        Ok(())
    }

    /// py: line 543
    fn block_read(
        &mut self,
        value: &SQLBlockRead,
        producer: Option<&Source>,
        r#use: Option<&Address>,
        join_inputs: Option<&JoinInputs>,
    ) -> R<Address> {
        let target = &value.target;
        if (r#use.is_none() && join_inputs.is_none_or(<[_]>::is_empty))
            || !matches!(value.kind.as_str(), "exists" | "scalar" | "in" | "not_in")
        {
            return fail("COMPILED_EXPORT_BLOCK_READ");
        }
        let address = self.block_use(target)?;
        if target.source.is_none()
            && let Producer::Unit(unit) = &target.producer
            && sql::inline_body(unit)
        {
            self.inline_let(unit, row_ref(&value.original), r#use, &address)?;
        }
        let mut operands = Vec::new();
        for v in &value.operands {
            operands.push(at(self.scalar(v, producer, r#use, join_inputs)?));
        }
        if let Some(predicate) = &value.predicate {
            let reference = key(&target.r#use.r#ref);
            self.any_uses.insert(reference, address.clone());
            self.any_inputs
                .insert(reference, (target.clone(), address.clone()));
            let result = self.scalar(predicate, producer, r#use, join_inputs);
            self.any_inputs.remove(&reference);
            operands.push(at(result?));
        }
        let RowOriginal::Project(original) = &value.original else {
            return Err(SchemaError::Python("AttributeError"));
        };
        let operator = if matches!(value.kind.as_str(), "exists" | "scalar") {
            tuple(vec![s(&value.kind), s(&value.kind)])
        } else {
            tuple(vec![s("relation_membership"), s(&value.kind)])
        };
        let operation = self.add(
            "operation",
            vec![
                operator,
                tuple(operands),
                _logical(original.value_type()),
                Value::None,
            ],
        )?;
        let consumer_use = match join_inputs {
            Some(inputs) if !inputs.is_empty() => inputs[0].2.clone(),
            _ => r#use.cloned().ok_or_else(key_error)?,
        };
        let consumer = self.get(&consumer_use, "consumer")?;
        let target_producer = match (&target.source, &target.producer) {
            (Some(_), Producer::Source(b)) => self.sources.get(&key(b)).cloned(),
            (None, Producer::Unit(u)) => self.units.get(&unit_key(u)).cloned(),
            _ => None,
        }
        .ok_or_else(key_error)?;
        self.finish(
            &address,
            vec![
                at(operation.clone()),
                consumer,
                at(target_producer),
                opt(value.column, Value::Int),
            ],
        )?;
        Ok(operation)
    }

    /// py: line 613
    fn block_use(&mut self, target: &SQLBlockTarget) -> R<Address> {
        if self.block_uses.is_none() {
            // One record per statement block use, in its plan order, so record ``n`` is the
            // read the live statement aliases ``e<n>``.
            let mut uses = HashMap::new();
            for item in self.plan.expression_block_uses.clone() {
                uses.insert(key(&item.r#ref), self.reserve("expression_block_use"));
            }
            self.block_uses = Some(uses);
        }
        let reference = &target.r#use.r#ref;
        let address = (self.block_uses.as_ref()).and_then(|u| u.get(&key(reference)).cloned());
        match address {
            Some(address)
                if address.position == reference.position
                    && target.symbol.name == format!("e{}", address.position) =>
            {
                Ok(address)
            }
            _ => fail("COMPILED_EXPORT_BLOCK_READ"),
        }
    }

    /// py: line 631
    fn collect(&mut self, column: &CollectColumn, r#use: Option<&Address>) -> R<Address> {
        let target = &column.lateral.target;
        let Some(r#use) = r#use else {
            return fail("COMPILED_EXPORT_COLLECT");
        };
        if target.source.is_some() || !Arc::ptr_eq(&target.r#use.r#ref, &column.collect.r#use) {
            return fail("COMPILED_EXPORT_COLLECT");
        }
        let address = self.block_use(target)?;
        let Producer::Unit(unit) = &target.producer else {
            return fail("COMPILED_EXPORT_COLLECT");
        };
        if sql::inline_body(unit) {
            self.inline_let(
                unit,
                Some(key(&column.collect.r#ref)),
                Some(r#use),
                &address,
            )?;
        }
        let operation = self.add(
            "operation",
            vec![
                tuple(vec![s(COLLECT_OPERATOR.0), s(COLLECT_OPERATOR.1)]),
                tuple(vec![]),
                tuple(vec![s("collection"), s("non_null")]),
                Value::None,
            ],
        )?;
        self.anchor_ref(&column.collect.r#ref, &operation);
        let consumer = self.get(r#use, "consumer")?;
        let produced = (self.units.get(&unit_key(unit)).cloned()).ok_or_else(key_error)?;
        self.finish(
            &address,
            vec![at(operation.clone()), consumer, at(produced), Value::None],
        )?;
        Ok(operation)
    }

    /// py: line 586. A list operation (S06): the operation `("list", <len|sum|any>)` over the
    /// read of its row's collected field, then its body and test; each element read inside is
    /// a `read` (role `element`) of the collected let's port, through the Collect's block use.
    fn list_operation(
        &mut self,
        value: &pietto_emit::_project::project_sql_emission_rows::SQLListOperation,
        producer: Option<&Source>,
        r#use: Option<&Address>,
        join_inputs: Option<&JoinInputs>,
    ) -> R<Address> {
        let group =
            pietto_emit::_project::project_sql_emission_nested::original_group(&value.read.group);
        let (Some(r#use), Some(group)) = (r#use, group) else {
            return fail("COMPILED_EXPORT_LIST");
        };
        if join_inputs.is_some_and(|inputs| !inputs.is_empty()) {
            return fail("COMPILED_EXPORT_LIST");
        }
        let target = &group.lateral.target;
        let producer = producer.ok_or(SchemaError::Python("AttributeError"))?;
        let column = StageColumnOrNestedRead::NestedRead(value.read.clone());
        let port = self.port_of(&column, producer)?;
        let read = self.add("read", vec![at(port), at(r#use.clone()), s("value")])?;
        let RowOriginal::Project(original) = &value.original else {
            return Err(SchemaError::Python("AttributeError"));
        };
        let block = self.block_use(target)?;
        let ports = self.producer_ports(&Source::of(&target.producer))?;
        let scope = key(original.r#ref());
        self.list_scopes
            .insert(scope, (value.symbol.clone(), block, ports));
        let operands: R<Vec<Value>> = (value.operands.iter())
            .map(|v| Ok(at(self.scalar(v, Some(producer), Some(r#use), None)?)))
            .collect();
        self.list_scopes.remove(&scope);
        let operands = operands?;
        self.add(
            "operation",
            vec![
                tuple(vec![s("list"), s(&value.operation)]),
                tuple(std::iter::once(at(read)).chain(operands).collect()),
                _logical(original.value_type()),
                Value::None,
            ],
        )
    }

    /// py: line 660
    fn port_of(&self, read: &StageColumnOrNestedRead, producer: &Source) -> R<Address> {
        match read {
            StageColumnOrNestedRead::NestedRead(read) => {
                if matches!(producer, Source::Bound(_)) {
                    return fail("COMPILED_EXPORT_READ");
                }
                let indexes = producer.nested_positions(read);
                if indexes.len() != 1 || usize::try_from(read.position) != Ok(indexes[0]) {
                    return fail("COMPILED_EXPORT_READ");
                }
                Ok(self.producer_ports(producer)?[indexes[0]].clone())
            }
            StageColumnOrNestedRead::StageColumn(read) => {
                let index = self.read_index(read, producer)?;
                Ok(self.producer_ports(producer)?[index].clone())
            }
        }
    }

    /// py: line 688
    fn inline_let(
        &mut self,
        terminal: &Unit,
        read: Option<usize>,
        r#use: Option<&Address>,
        block_use: &Address,
    ) -> R<()> {
        let Some(Body::Unit(Unit::Row(outer))) = self.current_unit.clone() else {
            return fail("COMPILED_EXPORT_CAPTURE");
        };
        let producer = Self::producer(&outer.scan);
        let r#use = r#use.cloned().ok_or_else(key_error)?;
        let previous = self.capture_context.replace((producer.clone(), r#use));
        let result = self.inline_bodies(terminal);
        self.capture_context = previous;
        result?;
        let captures: Vec<_> = (self.plan.captures.iter())
            .filter(|c| Some(key(&c.read)) == read)
            .cloned()
            .collect();
        if captures.is_empty() {
            return fail("COMPILED_EXPORT_CAPTURE");
        }
        let inputs = outer.block.inputs.clone();
        for capture in captures {
            let mut ports = Vec::new();
            for reference in &capture.ports {
                let position = (inputs.iter())
                    .position(|i| Arc::ptr_eq(i, reference))
                    .ok_or(SchemaError::Python("ValueError"))?;
                let found = sql::_stage_read(&self.plan, &outer.scan, position, reference)
                    .ok_or_else(|| {
                        SchemaError::from(CompiledError::new("COMPILED_EXPORT_CAPTURE"))
                    })?;
                ports.push(at(self.port_of(&found, &producer)?));
            }
            let address = self.add(
                "capture_use",
                vec![
                    at(block_use.clone()),
                    Value::Int(capture.edge.capture.ordinal),
                    tuple(ports),
                ],
            )?;
            self.anchor_ref(&capture.r#ref, &address);
        }
        Ok(())
    }

    /// Innermost first; ORDER BY and LIMIT end it in its result body.
    fn inline_bodies(&mut self, terminal: &Unit) -> R<()> {
        for body in sql::inline_chain(terminal) {
            let body = Body::Unit(body);
            self.ordinary_unit(&body, &HashMap::new(), None)?;
            self.requirement_unit_anchors(&body)?;
        }
        Ok(())
    }

    /// py: line 725
    fn lateral_let(&mut self, unit: &JoinBody, uses: &[Address]) -> R<()> {
        let (left, right) = &unit.inputs;
        if right.ordinal != 1 || uses.len() != 1 {
            return fail("COMPILED_EXPORT_CAPTURE");
        }
        let Producer::Unit(terminal) = &right.producer else {
            return fail("COMPILED_EXPORT_CAPTURE");
        };
        let previous = self
            .capture_context
            .replace((Source::of(&left.producer), uses[0].clone()));
        let result = self.inline_bodies(terminal);
        self.capture_context = previous;
        result
    }

    /// py: line 741
    fn lateral_captures(&mut self, unit: &JoinBody, uses: &[Address]) -> R<()> {
        let (left, right) = &unit.inputs;
        let read = &right.original.r#ref;
        let captures: Vec<_> = (self.plan.captures.iter())
            .filter(|c| Arc::ptr_eq(&c.read, read))
            .cloned()
            .collect();
        if captures.is_empty() {
            return fail("COMPILED_EXPORT_CAPTURE");
        }
        let producer = Source::of(&left.producer);
        for capture in captures {
            let mut ports = Vec::new();
            for reference in &capture.ports {
                let positions: Vec<usize> = (left.ports.iter().enumerate())
                    .filter(|(_, p)| plan_ref_key(p) == key(reference))
                    .map(|(i, _)| i)
                    .collect();
                if positions.len() != 1 {
                    return fail("COMPILED_EXPORT_CAPTURE");
                }
                ports.push(at(self.port_of(&left.columns[positions[0]], &producer)?));
            }
            let address = self.add(
                "capture_use",
                vec![
                    at(uses[1].clone()),
                    Value::Int(capture.edge.capture.ordinal),
                    tuple(ports),
                ],
            )?;
            self.anchor_ref(&capture.r#ref, &address);
        }
        Ok(())
    }

    /// py: line 762
    fn scalar_value(
        &mut self,
        value: &RowValue,
        producer: Option<&Source>,
        r#use: Option<&Address>,
        join_inputs: Option<&JoinInputs>,
    ) -> R<Address> {
        use pietto_plan::py::{SQLAnchorOrSQLUnary as AU, SQLLiteralOrSQLParameter as LP};
        match value {
            RowValue::SQLCapturedReference(value) => {
                let Some((outer_producer, outer_use)) = self.capture_context.clone() else {
                    return fail("COMPILED_EXPORT_CAPTURE");
                };
                if join_inputs.is_some() {
                    return fail("COMPILED_EXPORT_CAPTURE");
                }
                let column = StageColumnOrNestedRead::StageColumn(value.column.clone());
                let port = self.port_of(&column, &outer_producer)?;
                self.add("read", vec![at(port), at(outer_use), s("capture")])
            }
            RowValue::SQLBlockRead(value) => self.block_read(value, producer, r#use, join_inputs),
            RowValue::SQLListOperation(value) => {
                self.list_operation(value, producer, r#use, join_inputs)
            }
            RowValue::SQLStageReference(value) => {
                use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
                if let RowOriginal::Project(X::ProjectSQLElementReference(element)) =
                    &value.original
                {
                    let Some((symbol, block, ports)) =
                        self.list_scopes.get(&key(&element.operation))
                    else {
                        return fail("COMPILED_EXPORT_LIST_SCOPE");
                    };
                    let same = match (&value.scope, symbol) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        (None, None) => true,
                        _ => false,
                    };
                    if !same {
                        return fail("COMPILED_EXPORT_LIST_SCOPE");
                    }
                    let Some(port) = usize::try_from(element.position)
                        .ok()
                        .and_then(|i| ports.get(i))
                    else {
                        return fail("COMPILED_EXPORT_LIST_ELEMENT");
                    };
                    let (port, block) = (port.clone(), block.clone());
                    return self.add("read", vec![at(port), at(block), s("element")]);
                }
                if let RowOriginal::Project(X::ProjectSQLAnyReference(any)) = &value.original
                    && let Some(any_use) = &any.r#use
                {
                    let local = self.any_inputs.get(&key(any_use)).cloned();
                    let Some((target, block)) = local else {
                        return fail("COMPILED_EXPORT_ANY_SCOPE");
                    };
                    if !(value.scope.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &target.symbol)) {
                        return fail("COMPILED_EXPORT_ANY_SCOPE");
                    }
                    let column = StageColumnOrNestedRead::StageColumn(value.column.clone());
                    let port = self.port_of(&column, &Source::of(&target.producer))?;
                    return self.add("read", vec![at(port), at(block), s("any")]);
                }
                let (producer, r#use) = match join_inputs {
                    Some(inputs) => {
                        let scope = value.scope.as_ref().map(key);
                        let matches: Vec<_> = (inputs.iter())
                            .filter(|(symbol, _, _)| Some(*symbol) == scope)
                            .collect();
                        if matches.len() != 1 {
                            return fail("COMPILED_EXPORT_MATCH_SCOPE");
                        }
                        (matches[0].1.clone(), matches[0].2.clone())
                    }
                    None => (
                        producer
                            .cloned()
                            .ok_or(SchemaError::Python("AttributeError"))?,
                        r#use.cloned().ok_or_else(key_error)?,
                    ),
                };
                self.read(&value.column, &producer, &r#use)
            }
            RowValue::SQLAnchor(value) => {
                // `self.scalar(value.operand, ...)`: a literal or bound parameter.
                let original = match &value.operand {
                    LP::SQLLiteral(l) => &l.original,
                    LP::SQLParameter(p) => &p.original,
                };
                let address = self.literal_of(original)?;
                Ok(self.scalar_done(original_ref(original), address, r#use, join_inputs))
            }
            RowValue::SQLParameterRead(value) => (self.reads.get(&original_key(&value.original)))
                .cloned()
                .ok_or_else(key_error),
            RowValue::SQLNull(value) => self.literal_of(&value.original),
            RowValue::SQLUnary(value) => {
                let operand = match &value.operand {
                    AU::SQLAnchor(a) => RowValue::SQLAnchor(a.clone()),
                    AU::SQLUnary(u) => RowValue::SQLUnary(u.clone()),
                };
                let inner = self.scalar(&operand, producer, r#use, join_inputs)?;
                let Original::Expression(original) = &value.original else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                let ProjectSQLExpression::ProjectSQLUnary(unary) = original else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                let operator = self.ast.get(unary.expression).operator.clone();
                self.add(
                    "operation",
                    vec![
                        tuple(vec![s("unary"), s(&operator)]),
                        tuple(vec![at(inner)]),
                        _logical(original.value_type()),
                        Value::None,
                    ],
                )
            }
            RowValue::SQLOperation(value) => {
                let RowOriginal::Project(original) = &value.original else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                let role = match value.kind.as_str() {
                    "sign" => "unary",
                    "not" => "not",
                    "arithmetic" | "logical" => "binary",
                    "comparison" => "comparison",
                    "null_test" => "null_test",
                    "between" => "between",
                    "scalar_call" => "scalar_call",
                    "conditional" => "conditional",
                    "membership" => "membership",
                    "cast" => "cast",
                    _ => return fail("COMPILED_EXPORT_SCALAR"),
                };
                let source = (value.operands.first()).map_or_else(String::new, |operand| {
                    let family = self.request.family.as_str();
                    realization_of(self.ast, operand, family).tag.clone()
                });
                let token = operation_token(self.ast, role, original, &source)?;
                let mut operands = Vec::new();
                for v in &value.operands {
                    operands.push(at(self.scalar(v, producer, r#use, join_inputs)?));
                }
                self.add(
                    "operation",
                    vec![
                        tuple(vec![s(role), s(&token)]),
                        tuple(operands),
                        _logical(original.value_type()),
                        Value::None,
                    ],
                )
            }
        }
    }

    /// py: line 883
    fn window_spec(
        &mut self,
        specification: &WindowSpecification,
        policy: &pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowPolicy,
        producer: &Source,
        r#use: &Address,
        definitions: &HashMap<usize, Address>,
    ) -> R<Address> {
        let mut partitions = Vec::new();
        for (_, read) in &specification.partitions {
            partitions.push(at(self.read(read, producer, r#use)?));
        }
        let mut ordering = Vec::new();
        for item in &specification.orders {
            let read = self.read(&item.read, producer, r#use)?;
            ordering.push(tuple(vec![
                at(read),
                s(&item.direction),
                s(item.nulls.value()),
            ]));
        }
        let frame = match &specification.frame {
            None => Value::None,
            Some(actual) => {
                use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as F;
                let F::ValidatedFrame(frame) = &policy.specification.frame else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                let resolved = frame.resolved.clone();
                let [first, last] = &actual.parameters;
                let bound = |this: &Self,
                             kind: &str,
                             parameter: &Option<Arc<SQLParameterRead>>,
                             offset: Option<usize>|
                 -> R<Value> {
                    let offset = match (parameter, offset) {
                        // The read record of this offset's own native use.
                        (Some(read), _) => this.reads.get(&original_key(&read.original)),
                        (None, None) => return Ok(tuple(vec![s(kind), Value::None])),
                        (None, Some(node)) => this.literals.get(&node),
                    };
                    Ok(tuple(vec![
                        s(kind),
                        at(offset.cloned().ok_or_else(key_error)?),
                    ]))
                };
                let attribute = || SchemaError::Python("AttributeError");
                let start = self.ast.get(resolved.start.ok_or_else(attribute)?);
                let end = self.ast.get(resolved.end.ok_or_else(attribute)?);
                tuple(vec![
                    s(resolved.unit.ok_or_else(attribute)?.value()),
                    bound(
                        self,
                        start.kind.value(),
                        first,
                        start.offset.map(|o| o.raw().index()),
                    )?,
                    bound(
                        self,
                        end.kind.value(),
                        last,
                        end.offset.map(|o| o.raw().index()),
                    )?,
                    opt(resolved.exclusion.as_ref(), |e| s(e.value())),
                ])
            }
        };
        let named = match &specification.symbol {
            None => Value::None,
            Some(symbol) => at(definitions
                .get(&key(symbol))
                .cloned()
                .ok_or_else(key_error)?),
        };
        self.add(
            "window_spec",
            vec![tuple(partitions), tuple(ordering), frame, named],
        )
    }

    /// py: line 917
    fn set_unit(&mut self, unit: &Arc<SetBody>, position: Option<i64>) -> R<Address> {
        let address = self.reserve("set");
        self.units.insert(key(unit), address.clone());
        let (mut uses, mut aliases) = (Vec::new(), Vec::new());
        for operand in &unit.operands {
            let producer = Source::of(&operand.producer);
            let reference = self.producer_ref(&producer)?;
            let ports = self.producer_ports(&producer)?;
            uses.push(self.add(
                "use",
                vec![
                    at(address.clone()),
                    at(reference),
                    Value::Int(operand.position),
                    addrs(&ports),
                ],
            )?);
            aliases.push(s(&operand.symbol.name));
        }
        let mut ports = Vec::new();
        for column in &unit.columns {
            let mut inputs = Vec::new();
            for (operand, r#use) in unit.operands.iter().zip(&uses) {
                let read = usize::try_from(column.ordinal)
                    .ok()
                    .and_then(|i| operand.columns.get(i))
                    .ok_or(SchemaError::Python("IndexError"))?;
                inputs.push(at(self.read(
                    read,
                    &Source::of(&operand.producer),
                    r#use,
                )?));
            }
            let logical = realized(&column.realization)?;
            let value = self.add(
                "set_value",
                vec![at(address.clone()), tuple(inputs), logical.clone()],
            )?;
            ports.push(self.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(column.ordinal),
                    s(&column.label),
                    at(value),
                    logical,
                ],
            )?);
        }
        self.unit_ports.insert(key(unit), ports.clone());
        let layout = tuple(vec![
            opt(unit.symbol.as_ref(), |sym| s(&sym.name)),
            tuple(unit.cte_columns.iter().map(|c| s(&c.name)).collect()),
            tuple(aliases),
            Value::Bool(unit.r#final),
            opt(position, Value::Int),
        ]);
        let declaration = self.declaration(&unit.definition.original.entry.owner())?;
        self.finish(
            &address,
            vec![
                at(declaration),
                s(unit.kind.value()),
                s(unit.quantifier.value()),
                addrs(&uses),
                addrs(&ports),
                layout,
            ],
        )
    }

    /// py: line 967
    fn values_unit(&mut self, unit: &Arc<ValuesBody>, position: Option<i64>) -> R<Address> {
        let address = self.reserve(if unit.function.is_none() {
            "values"
        } else {
            "table_function"
        });
        self.units.insert(key(unit), address.clone());
        let (mut fields, mut ports) = (Vec::new(), Vec::new());
        for column in &unit.columns {
            let logical = realized_strict(&column.realization);
            let field = self.add(
                "field",
                vec![
                    at(address.clone()),
                    Value::Int(column.ordinal),
                    s(&column.source.source.name),
                    s(&format!("c{}", column.ordinal)),
                    logical.clone(),
                    s(&physical(&column.realization)?),
                    decimal_digits(&column.realization)?,
                    Value::None,
                ],
            )?;
            fields.push(field.clone());
            ports.push(self.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(column.ordinal),
                    s(&column.label),
                    at(field),
                    logical,
                ],
            )?);
        }
        self.unit_ports.insert(key(unit), ports.clone());
        let layout = tuple(vec![
            opt(unit.symbol.as_ref(), |sym| s(&sym.name)),
            tuple(unit.cte_columns.iter().map(|c| s(&c.name)).collect()),
            s(&unit.scope.name),
            Value::Bool(unit.r#final),
            opt(position, Value::Int),
        ]);
        let declaration = self.declaration(&unit.definition.original.entry.owner())?;
        if let Some(function) = &unit.function {
            let arguments = (unit.arguments.iter())
                .map(|v| {
                    Value::Scalar(Scalar {
                        tag: "Int".to_owned(),
                        value: ScalarValue::Int(*v),
                    })
                })
                .collect();
            return self.finish(
                &address,
                vec![
                    at(declaration),
                    s(function),
                    tuple(arguments),
                    addrs(&fields),
                    addrs(&ports),
                    layout,
                ],
            );
        }
        let mut cells = Vec::new();
        for row in &unit.rows {
            if row.len() != unit.columns.len() {
                return Err(SchemaError::Python("ValueError"));
            }
            let mut line = Vec::new();
            for (column, value) in unit.columns.iter().zip(row) {
                line.push(match values_cell(value) {
                    None => Value::None,
                    Some(value) => Value::Scalar(Scalar {
                        tag: column.realization.tag.clone(),
                        value,
                    }),
                });
            }
            cells.push(tuple(line));
        }
        self.finish(
            &address,
            vec![
                at(declaration),
                addrs(&fields),
                tuple(cells),
                addrs(&ports),
                layout,
            ],
        )
    }

    /// py: line 1123
    fn join_unit(&mut self, unit: &Arc<JoinBody>, position: Option<i64>) -> R<Address> {
        let address = self.reserve("join");
        self.units.insert(key(unit), address.clone());
        self.join_refs
            .insert(plan_ref_key(&unit.join.r#ref()), address.clone());
        self.unnest_unit(unit, &address)?;
        let definitions: Vec<_> = (self.plan.bindings.definitions.iter())
            .filter(|d| Arc::ptr_eq(&d.r#ref, &unit.join.definition))
            .cloned()
            .collect();
        if definitions.len() != 1 {
            return fail("COMPILED_EXPORT_JOIN_OWNER");
        }
        let (mut uses, mut aliases, mut contexts) = (Vec::new(), Vec::new(), Vec::new());
        for item in [&unit.inputs.0, &unit.inputs.1] {
            let producer = Source::of(&item.producer);
            if let Producer::Unit(inline) = &item.producer
                && sql::inline_body(inline)
            {
                self.lateral_let(unit, &uses)?;
                // The JOIN record follows the inline let it reads, so every relation record
                // follows its producers.
                let record = self.records.shift_remove(&address).flatten();
                self.records.insert(address.clone(), record);
            }
            let reference = self.producer_ref(&producer)?;
            let ports = self.producer_ports(&producer)?;
            let r#use = self.add(
                "use",
                vec![
                    at(address.clone()),
                    at(reference),
                    Value::Int(item.ordinal),
                    addrs(&ports),
                ],
            )?;
            uses.push(r#use.clone());
            self.input_refs
                .insert(key(&item.original.r#ref), r#use.clone());
            aliases.push(s(&item.symbol.name));
            contexts.push((key(&item.symbol), producer, r#use));
        }
        if let Producer::Unit(inline) = &unit.inputs.1.producer
            && sql::inline_body(inline)
        {
            self.lateral_captures(unit, &uses)?;
        }
        let mut equalities = Vec::new();
        for item in &unit.equalities {
            let left = self.read(&item.left, &Source::of(&unit.inputs.0.producer), &uses[0])?;
            let right = self.read(&item.right, &Source::of(&unit.inputs.1.producer), &uses[1])?;
            equalities.push(self.add(
                "join_equality",
                vec![at(address.clone()), at(left), at(right)],
            )?);
        }
        let predicate = match &unit.predicate {
            None => Value::None,
            Some(predicate) => at(self.scalar(predicate, None, None, Some(&contexts))?),
        };
        let mut ports = Vec::new();
        for column in &unit.columns {
            let (scope, read, label, position, logical) = match column {
                JoinOutput::Withheld(withheld) => {
                    use pietto_emit::_project::project_sql_emission_results::PortObject as P;
                    let P::Join(port) = &withheld.port else {
                        return Err(SchemaError::Python("AttributeError"));
                    };
                    let positions: Vec<(Source, usize)> = [&unit.inputs.0, &unit.inputs.1]
                        .into_iter()
                        .flat_map(|item| {
                            (item.ports.iter().enumerate())
                                .filter(|(_, p)| plan_ref_key(p) == key(&port.source))
                                .map(|(i, _)| (Source::of(&item.producer), i))
                        })
                        .collect();
                    let [(producer, position)] = positions.as_slice() else {
                        return fail("COMPILED_EXPORT_UNNEST");
                    };
                    let source = self.producer_ports(producer)?[*position].clone();
                    use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
                    let nullability = match &port.field {
                        F::ProjectIROutputFieldOccurrence(f) => f.effective_nullability.value(),
                        F::ProjectIRJoinedRowField(f) => f.effective_nullability.value(),
                    };
                    ports.push(self.add(
                        "port",
                        vec![
                            at(address.clone()),
                            Value::Int(withheld.position),
                            s(&format!("c{}", withheld.position)),
                            at(source),
                            tuple(vec![s("collection"), s(nullability)]),
                        ],
                    )?);
                    continue;
                }
                JoinOutput::Column(c) => (
                    c.scope.as_ref().map(key),
                    &c.read,
                    &c.label,
                    c.position,
                    column_realization(&c.column)?,
                ),
                JoinOutput::Group(c) => {
                    use pietto_emit::_project::project_sql_emission_results::PortObject as P;
                    // `column.port` is the group's `output`.
                    let nullable = match &c.output {
                        P::Port(p) => p.field.effective_nullability.value(),
                        P::Join(p) => {
                            use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
                            match &p.field {
                                F::ProjectIROutputFieldOccurrence(f) => {
                                    f.effective_nullability.value()
                                }
                                F::ProjectIRJoinedRowField(f) => f.effective_nullability.value(),
                            }
                        }
                        _ => return Err(SchemaError::Python("AttributeError")),
                    };
                    if !matches!(nullable, "non_null" | "nullable") {
                        return fail("COMPILED_EXPORT_JOIN_COLUMN");
                    }
                    (
                        c.read.scope.as_ref().map(key),
                        &c.read,
                        &c.label,
                        c.ordinal,
                        tuple(vec![s("collection"), s(nullable)]),
                    )
                }
            };
            let matches: Vec<_> = (contexts.iter())
                .filter(|(symbol, _, _)| Some(*symbol) == scope)
                .collect();
            if matches.len() != 1 {
                return fail("COMPILED_EXPORT_JOIN_COLUMN");
            }
            let (producer, r#use) = (matches[0].1.clone(), matches[0].2.clone());
            let read = self.read(read, &producer, &r#use)?;
            let value = self.add(
                "join_value",
                vec![at(address.clone()), at(read), logical.clone()],
            )?;
            ports.push(self.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(position),
                    s(label),
                    at(value),
                    logical,
                ],
            )?);
        }
        self.unit_ports.insert(key(unit), ports.clone());
        let (law, source_positions) = join_law(self.ast, &unit.join)?;
        let layout = tuple(vec![
            s(&unit.symbol.name),
            tuple(unit.cte_columns.iter().map(|c| s(&c.name)).collect()),
            tuple(aliases),
            Value::Bool(false),
            opt(position, Value::Int),
        ]);
        let declaration = self.declaration(&definitions[0].entry.owner())?;
        self.finish(
            &address,
            vec![
                at(declaration),
                Value::Int(unit.join.position),
                s(unit.join.kind.value()),
                s(law),
                tuple(source_positions.into_iter().map(Value::Int).collect()),
                addrs(&uses),
                addrs(&equalities),
                predicate,
                addrs(&ports),
                layout,
            ],
        )
    }

    /// py: line 1036: an S13 Unnest right input as one private relation record.
    fn unnest_unit(&mut self, unit: &JoinBody, join: &Address) -> R<()> {
        let (left, right) = &unit.inputs;
        let Producer::Unnest(producer) = &right.producer else {
            return Ok(());
        };
        let item = &producer.unnest;
        let positions: Vec<usize> = (left.ports.iter().enumerate())
            .filter(|(_, p)| plan_ref_key(p) == key(&item.source))
            .map(|(i, _)| i)
            .collect();
        let definitions: Vec<_> = (self.plan.bindings.definitions.iter())
            .filter(|d| Arc::ptr_eq(&d.r#ref, &item.definition))
            .cloned()
            .collect();
        let valid = definitions.len() == 1
            && positions.len() == 1
            && !producer.columns.is_empty()
            && producer.columns.len() == producer.arrays.len()
            && producer.columns.len() == definitions[0].exports.len()
            && (producer.columns.iter().zip(&definitions[0].exports))
                .all(|(child, port)| plan_ref_key(&child.column.terminal) == key(&port.r#ref));
        if !valid {
            return fail("COMPILED_EXPORT_UNNEST");
        }
        let source = self.producer_ports(&Source::of(&left.producer))?[positions[0]].clone();
        let address = self.reserve("unnest");
        self.units.insert(key(producer), address.clone());
        self.anchor_ref(&item.r#ref, &address);
        let (mut fields, mut outputs) = (Vec::new(), Vec::new());
        for (ordinal, child) in producer.columns.iter().enumerate() {
            let column = &child.column;
            let realization =
                (column.realization.as_deref()).ok_or(SchemaError::Python("AttributeError"))?;
            let logical = realized_strict(realization);
            let decimal = decimal_digits(realization)?;
            let meaning = if matches!(realization.tag.as_str(), "Timestamp" | "UUID") {
                s(&realization.tag)
            } else {
                Value::None
            };
            let field = self.add(
                "field",
                vec![
                    at(address.clone()),
                    Value::Int(ordinal as i64),
                    s(&column.name),
                    s(&format!("c{ordinal}")),
                    logical.clone(),
                    s(&physical(realization)?),
                    decimal,
                    meaning,
                ],
            )?;
            fields.push(field.clone());
            outputs.push(self.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(ordinal as i64),
                    s(&column.name),
                    at(field),
                    logical,
                ],
            )?);
        }
        self.unit_ports.insert(key(producer), outputs.clone());
        let declaration = self.declaration(&definitions[0].entry.owner())?;
        // No CTE of its own: the final None keeps generic relation-layout readers from treating
        // the right-input ordinal as a unit position.
        let layout = tuple(vec![
            s(&right.symbol.name),
            tuple(producer.columns.iter().map(|c| s(&c.column.name)).collect()),
            at(join.clone()),
            Value::Int(1),
            Value::None,
        ]);
        self.finish(
            &address,
            vec![
                at(declaration),
                Value::Int(item.r#ref.position),
                at(source),
                addrs(&fields),
                addrs(&outputs),
                layout,
            ],
        )?;
        Ok(())
    }

    /// py: line 1246
    fn ordinary_unit(
        &mut self,
        unit: &Body,
        ctes: &HashMap<usize, Arc<sql::SQLCTE>>,
        position: Option<i64>,
    ) -> R<Address> {
        let (kind, owner) = match unit {
            Body::Unit(Unit::Join(u)) => return self.join_unit(u, position),
            Body::Unit(Unit::Set(u)) => return self.set_unit(u, position),
            Body::Unit(Unit::Values(u)) => return self.values_unit(u, position),
            Body::Unit(Unit::Row(u)) => (
                if u.aggregation.is_some() {
                    "aggregate"
                } else if u.window.is_some() {
                    "window"
                } else {
                    "row"
                },
                u.definition.original.entry.owner().clone(),
            ),
            Body::Unit(Unit::Result(u)) => ("result", u.definition.original.entry.owner().clone()),
            Body::Select(u) => ("row", u.definition.original.entry.owner().clone()),
        };
        let address = self.reserve(kind);
        self.units.insert(unit.key(), address.clone());
        let outer = self.current_unit.replace(unit.clone());
        let result = self.unit_body(unit, ctes, position, &owner, kind, &address);
        self.current_unit = outer;
        result
    }

    /// py: line 1275
    fn unit_body(
        &mut self,
        unit: &Body,
        ctes: &HashMap<usize, Arc<sql::SQLCTE>>,
        position: Option<i64>,
        owner: &ProjectDeclarationOccurrence,
        kind: &str,
        address: &Address,
    ) -> R<Address> {
        let (producer, scan_symbol, columns): (Source, String, Vec<ColumnRef>) = match unit {
            Body::Select(u) => (
                Self::select_producer(&u.scan),
                select_scan_symbol(&u.scan),
                u.columns.iter().cloned().map(ColumnRef::Select).collect(),
            ),
            Body::Unit(Unit::Row(u)) => (
                Self::producer(&u.scan),
                u.scan.symbol().name.clone(),
                u.columns.iter().cloned().map(ColumnRef::Row).collect(),
            ),
            Body::Unit(Unit::Result(u)) => (
                Self::producer(&Scan::Result(u.scan.clone())),
                u.scan.symbol.name.clone(),
                u.columns.iter().cloned().map(ColumnRef::Result).collect(),
            ),
            _ => return fail("COMPILED_EXPORT_UNIT"),
        };
        let row = match unit {
            Body::Unit(Unit::Row(u)) => Some(u.clone()),
            _ => None,
        };
        let window = row.as_ref().and_then(|u| u.window.clone());
        let producer_ref = self.producer_ref(&producer)?;
        let producer_ports = self.producer_ports(&producer)?;
        let r#use = self.add(
            "use",
            vec![
                at(address.clone()),
                at(producer_ref.clone()),
                Value::Int(0),
                addrs(&producer_ports),
            ],
        )?;
        let mut definitions = HashMap::new();
        let mut definition_order = Vec::new();
        if let Some(window) = &window {
            for d in &window.definitions {
                let reserved = self.reserve("window_definition");
                definitions.insert(key(&d.symbol), reserved.clone());
                definition_order.push(reserved);
            }
            for d in &window.definitions {
                let columns: Vec<_> = (window.columns.iter())
                    .filter(|c| {
                        (c.specification.symbol.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &d.symbol))
                    })
                    .collect();
                if columns.is_empty() {
                    return fail("COMPILED_EXPORT_WINDOW_DEFINITION");
                }
                let policy = self.window_policy(&columns[0].window.policy)?;
                let spec =
                    self.window_spec(&d.specification, &policy, &producer, &r#use, &definitions)?;
                let reserved = definitions[&key(&d.symbol)].clone();
                self.finish(&reserved, vec![Value::Int(d.index), s(&d.label), at(spec)])?;
            }
        }
        let (mut values, mut ports) = (Vec::new(), Vec::new());
        let collected = kind == "result"
            && match unit {
                Body::Unit(Unit::Result(u)) => {
                    let reference = u.definition.original.r#ref();
                    (self.plan.collects.iter())
                        .any(|c| key(&c.producer) == plan_ref_key(&reference))
                }
                _ => false,
            };
        for (i, column) in columns.iter().enumerate() {
            let (expr, logical) = self.column_value(column, &producer, &r#use, &definitions)?;
            values.push(expr.clone());
            // A collected terminal's port keeps its let's field name, the Collect's child
            // label; the body renders it as ``c<i>`` (S09).
            let label = if collected {
                column.export_name()?
            } else {
                column.port_label().to_owned()
            };
            ports.push(self.add(
                "port",
                vec![
                    at(address.clone()),
                    Value::Int(i as i64),
                    s(&label),
                    at(expr),
                    logical,
                ],
            )?);
        }
        self.unit_ports.insert(unit.key(), ports.clone());
        let condition = match row.as_ref().and_then(|u| u.predicate.clone()) {
            None => Value::None,
            Some(predicate) => {
                at(self.scalar(&predicate.value, Some(&producer), Some(&r#use), None)?)
            }
        };
        let cte = ctes.get(&unit.key());
        let (symbol, cte_names, r#final) = match (cte, unit) {
            (Some(cte), _) => (
                Some(cte.symbol.name.clone()),
                cte.columns.iter().map(|c| s(&c.name)).collect::<Vec<_>>(),
                false,
            ),
            (None, Body::Select(_)) => (None, Vec::new(), true),
            (None, Body::Unit(u)) => (
                u.symbol().map(|sym| sym.name.clone()),
                u.cte_columns().iter().map(|c| s(&c.name)).collect(),
                u.r#final(),
            ),
        };
        let layout = tuple(vec![
            opt(symbol, |n| s(&n)),
            tuple(cte_names),
            s(&scan_symbol),
            Value::Bool(r#final),
            opt(position, Value::Int),
        ]);
        let declaration = self.declaration(owner)?;
        match kind {
            "window" => {
                self.finish(
                    address,
                    vec![
                        at(declaration),
                        at(r#use),
                        at(producer_ref),
                        addrs(&definition_order),
                        addrs(&values),
                        addrs(&ports),
                        layout,
                    ],
                )?;
            }
            "aggregate" => {
                let aggregation =
                    (row.as_ref().and_then(|u| u.aggregation.clone())).ok_or_else(|| {
                        SchemaError::from(CompiledError::new("COMPILED_EXPORT_AGGREGATION"))
                    })?;
                let risk_law = aggregate_risk_law(&aggregation)?;
                let keys = aggregation.keys.len().min(values.len());
                self.finish(
                    address,
                    vec![
                        at(declaration),
                        at(r#use),
                        at(producer_ref),
                        s(&aggregation.mode),
                        opt(risk_law, s),
                        addrs(&values[..keys]),
                        addrs(&values[keys..]),
                        addrs(&ports),
                        layout,
                    ],
                )?;
                let flags = aggregation.values.iter().map(|value| &value.flags);
                self.grouping_sets(address, &aggregation.sets, values[keys..].iter().zip(flags))?;
            }
            "row" => {
                let stage = match &row {
                    None => "projection".to_owned(),
                    Some(u) => u.block.kind().value().to_owned(),
                };
                self.finish(
                    address,
                    vec![
                        at(declaration),
                        at(r#use),
                        at(producer_ref),
                        s(&stage),
                        addrs(&values),
                        condition,
                        addrs(&ports),
                        layout,
                    ],
                )?;
            }
            _ => {
                let Body::Unit(Unit::Result(u)) = unit else {
                    return fail("COMPILED_EXPORT_UNIT");
                };
                let mut ordering = Vec::new();
                if let Some(order) = &u.order {
                    for item in &order.items {
                        let read = self.read(&item.read, &producer, &r#use)?;
                        ordering.push(tuple(vec![
                            at(read),
                            s(&item.direction),
                            s(item.nulls.value()),
                        ]));
                    }
                }
                let (limit, limit_literal) = match &u.limit {
                    None => (Value::None, Value::None),
                    Some(limit) => {
                        let (value, literal) = match &limit.value {
                            LimitValue::Static(value) => {
                                let literal = limit.limit.literal().ok_or_else(key_error)?;
                                let literal = self.literals.get(&literal.raw().index());
                                (Value::Int(*value), literal)
                            }
                            LimitValue::Parameter(read) => {
                                (Value::None, self.reads.get(&original_key(&read.original)))
                            }
                        };
                        (value, at(literal.cloned().ok_or_else(key_error)?))
                    }
                };
                self.finish(
                    address,
                    vec![
                        at(declaration),
                        at(producer_ref),
                        addrs(&values),
                        Value::Bool(u.distinct.is_some()),
                        tuple(ordering),
                        limit,
                        limit_literal,
                        addrs(&ports),
                        layout,
                    ],
                )?;
            }
        }
        Ok(address.clone())
    }

    /// `next(p for p in plan.window_policies if p.ref is reference)`.
    fn window_policy(
        &self,
        reference: &Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>,
    ) -> R<Arc<pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindowPolicy>> {
        (self.plan.window_policies.iter())
            .find(|p| Arc::ptr_eq(&p.r#ref, reference))
            .cloned()
            .ok_or(SchemaError::Python("StopIteration"))
    }

    /// One column of `unit_body`'s loop (py lines 1314-1466): its value record and logical type.
    fn column_value(
        &mut self,
        column: &ColumnRef,
        producer: &Source,
        r#use: &Address,
        definitions: &HashMap<usize, Address>,
    ) -> R<(Address, Value)> {
        match column {
            ColumnRef::Select(SC::SQLColumn(column)) => {
                let positions: Vec<usize> = match producer {
                    Source::Bound(bound) => (bound.fields.iter().enumerate())
                        .filter(|(_, f)| Arc::ptr_eq(f, &column.source_field))
                        .map(|(j, _)| j)
                        .collect(),
                    Source::Select(select) => (select.columns.iter().enumerate())
                        .filter(|(_, c)| {
                            column
                                .input_port
                                .producer_port
                                .as_ref()
                                .is_some_and(|p| Arc::ptr_eq(&select_export(c).r#ref, p))
                        })
                        .map(|(j, _)| j)
                        .collect(),
                    Source::Unit(_) | Source::Unnest(_) => Vec::new(),
                };
                if positions.len() != 1 {
                    return fail("COMPILED_EXPORT_PROJECTION");
                }
                let port = self.producer_ports(producer)?[positions[0]].clone();
                let expr = self.add("read", vec![at(port), at(r#use.clone()), s("value")])?;
                let field = &column.source_field.field;
                let logical = tuple(vec![
                    s(enums::recorded_field(&field.evidence.resolved_type)),
                    s(field.effective_nullability.value()),
                ]);
                Ok((expr, logical))
            }
            ColumnRef::Select(SC::SQLLiteralColumn(column)) => {
                let original =
                    literal_original(column.value.as_ref().unwrap_or(&column.origin.value))?;
                let expr = match &column.value {
                    None => {
                        let Source::Select(select) = producer else {
                            return fail("COMPILED_EXPORT_LITERAL_CARRY");
                        };
                        let Some(carried) = &column.producer else {
                            return fail("COMPILED_EXPORT_LITERAL_CARRY");
                        };
                        let canonical = &carried.canonical.r#ref;
                        let positions: Vec<usize> = (select.columns.iter().enumerate())
                            .filter(|(_, c)| Arc::ptr_eq(&select_export(c).r#ref, canonical))
                            .map(|(j, _)| j)
                            .collect();
                        if positions.len() != 1 {
                            return fail("COMPILED_EXPORT_LITERAL_CARRY");
                        }
                        let port = self.producer_ports(producer)?[positions[0]].clone();
                        self.add("read", vec![at(port), at(r#use.clone()), s("value")])?
                    }
                    Some(value) => {
                        let value = literal_column_value(value);
                        self.scalar(&value, Some(producer), Some(r#use), None)?
                    }
                };
                Ok((expr, _logical(original.value_type())))
            }
            ColumnRef::Row(RowColumn::Carry(c)) => Ok((
                self.read(&c.read, producer, r#use)?,
                column_realization(&c.column)?,
            )),
            ColumnRef::Row(RowColumn::AggregateKey(c)) => Ok((
                self.read(&c.read, producer, r#use)?,
                column_realization(&c.column)?,
            )),
            ColumnRef::Row(RowColumn::AggregateProjection(c)) => Ok((
                self.read(&c.read, producer, r#use)?,
                column_realization(&c.column)?,
            )),
            ColumnRef::Row(RowColumn::WindowProjection(c)) => Ok((
                self.read(&c.read, producer, r#use)?,
                column_realization(&c.column)?,
            )),
            ColumnRef::Result(RC::ResultColumn(c)) => Ok((
                self.read(&c.read, producer, r#use)?,
                column_realization(&c.column)?,
            )),
            ColumnRef::Row(RowColumn::Window(column)) => {
                let policy = self.window_policy(&column.window.policy)?;
                let window_ref = &column.window.r#ref;
                let declared: Vec<_> = (self.plan.window_arguments.iter())
                    .filter(|a| Arc::ptr_eq(&a.window, window_ref))
                    .cloned()
                    .collect();
                if declared.len() != column.arguments.len() {
                    return Err(SchemaError::Python("ValueError"));
                }
                let mut arguments = Vec::new();
                for (actual, original) in column.arguments.iter().zip(&declared) {
                    let value = if actual.parameter.is_some() {
                        // The read record of this argument's own native use.
                        self.reads
                            .get(&key(original))
                            .cloned()
                            .ok_or_else(key_error)?
                    } else if let Some(read) = &actual.read {
                        self.read(read, producer, r#use)?
                    } else {
                        let node = window_argument_literal(&original.expression)?;
                        self.literals.get(&node).cloned().ok_or_else(key_error)?
                    };
                    arguments.push(tuple(vec![s(&actual.role), at(value)]));
                }
                let spec =
                    self.window_spec(&column.specification, &policy, producer, r#use, definitions)?;
                let logical = _logical(&column.window.value_type);
                let ports = self.producer_ports(producer)?;
                let expr = self.add(
                    "window_value",
                    vec![
                        s(&column.function),
                        tuple(arguments),
                        at(spec),
                        addrs(&ports),
                        Value::Bool(column.selected),
                        logical.clone(),
                    ],
                )?;
                Ok((expr, logical))
            }
            ColumnRef::Row(RowColumn::AggregateValue(column)) => {
                let logical = column_realization(&column.column)?;
                let mut arguments = Vec::new();
                if let Some(argument) = &column.argument {
                    arguments.push(at(self.scalar(
                        argument,
                        Some(producer),
                        Some(r#use),
                        None,
                    )?));
                    if let Some(delimiter) = &column.delimiter {
                        arguments.push(at(self.scalar(
                            delimiter,
                            Some(producer),
                            Some(r#use),
                            None,
                        )?));
                    }
                    for extra in &column.extra_arguments {
                        arguments.push(at(self.scalar(
                            extra,
                            Some(producer),
                            Some(r#use),
                            None,
                        )?));
                    }
                }
                let mut order_by = Vec::new();
                for item in &column.order_by {
                    let value = self.scalar(&item.value, Some(producer), Some(r#use), None)?;
                    order_by.push(self.add(
                        "aggregate_order",
                        vec![at(value), s(&item.direction), s(item.nulls.value())],
                    )?);
                }
                let expr = self.add(
                    "aggregate_value",
                    vec![
                        s(column.recorded_function()),
                        tuple(arguments),
                        addrs(&order_by),
                        logical.clone(),
                    ],
                )?;
                Ok((expr, logical))
            }
            ColumnRef::Row(RowColumn::Value(column)) => {
                let expr = self.scalar(&column.value, Some(producer), Some(r#use), None)?;
                let RowOriginal::Project(original) = row_value_original(&column.value)? else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                Ok((expr, _logical(original.value_type())))
            }
            ColumnRef::Row(RowColumn::Collect(column)) => Ok((
                self.collect(column, Some(r#use))?,
                tuple(vec![s("collection"), s("non_null")]),
            )),
            ColumnRef::Row(RowColumn::ResultGroup(column))
            | ColumnRef::Result(RC::ResultGroupColumn(column)) => {
                // The parent's result unit carries the nested group whole.
                let expr = self.read(&column.read, producer, r#use)?;
                let port = self.get_addr(&expr, "port")?;
                Ok((expr, self.get(&port, "logical")?))
            }
        }
    }
}

/// `unit.columns` of a row, result or projection body.
#[derive(Clone)]
pub enum ColumnRef {
    Select(SC),
    Row(RowColumn),
    Result(RC),
}

impl ColumnRef {
    pub(crate) fn label(&self) -> &str {
        match self {
            Self::Select(SC::SQLColumn(c)) => &c.label,
            Self::Select(SC::SQLLiteralColumn(c)) => &c.label,
            Self::Row(c) => row_column_label(c),
            Self::Result(RC::ResultColumn(c)) => &c.label,
            Self::Result(RC::ResultGroupColumn(c)) => &c.label,
        }
    }
    /// The label of its port. A column of keys keeps the name that marks it, by which `execute()`
    /// stores the groups that they pick; the body renders it as ``c<i>``.
    pub(crate) fn port_label(&self) -> &str {
        match self {
            Self::Row(column) => key_name(column),
            _ => None,
        }
        .unwrap_or_else(|| self.label())
    }
    /// `column.export.identity.name`.
    pub(crate) fn export_name(&self) -> R<String> {
        match self {
            Self::Result(RC::ResultColumn(c)) => port_name(&c.export),
            Self::Result(RC::ResultGroupColumn(c)) => port_name(&c.export),
            _ => None,
        }
        .ok_or(SchemaError::Python("AttributeError"))
    }
}

pub(crate) fn row_column_label(column: &RowColumn) -> &str {
    match column {
        RowColumn::Carry(c) => &c.label,
        RowColumn::Value(c) => &c.label,
        RowColumn::AggregateKey(c) => &c.label,
        RowColumn::AggregateProjection(c) => &c.label,
        RowColumn::AggregateValue(c) => &c.label,
        RowColumn::Window(c) => &c.label,
        RowColumn::WindowProjection(c) => &c.label,
        RowColumn::Collect(c) => &c.label,
        RowColumn::ResultGroup(c) => &c.label,
    }
}

pub(crate) fn select_scan_symbol(scan: &SQLScanOrSQLNamedUse) -> String {
    match scan {
        SQLScanOrSQLNamedUse::SQLScan(s) => s.symbol.name.clone(),
        SQLScanOrSQLNamedUse::SQLNamedUse(s) => s.symbol.name.clone(),
    }
}

pub(crate) fn select_export(
    column: &SC,
) -> &Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPort> {
    match column {
        SC::SQLColumn(c) => &c.export,
        SC::SQLLiteralColumn(c) => &c.export,
    }
}

/// A projection literal column's value as the row value `scalar` takes.
pub(crate) fn literal_column_value(
    value: &pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary,
) -> RowValue {
    use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as V;
    match value {
        V::SQLNull(v) => RowValue::SQLNull(v.clone()),
        V::SQLAnchor(v) => RowValue::SQLAnchor(v.clone()),
        V::SQLUnary(v) => RowValue::SQLUnary(v.clone()),
    }
}

pub(crate) fn row_value_original(value: &RowValue) -> R<RowOriginal> {
    match value {
        RowValue::SQLStageReference(v) => Ok(v.original.clone()),
        RowValue::SQLOperation(v) => Ok(v.original.clone()),
        RowValue::SQLBlockRead(v) => Ok(v.original.clone()),
        RowValue::SQLCapturedReference(v) => Ok(v.original.clone()),
        RowValue::SQLListOperation(v) => Ok(v.original.clone()),
        RowValue::SQLNull(v) => original_row(&v.original),
        RowValue::SQLAnchor(v) => original_row(&v.original),
        RowValue::SQLUnary(v) => original_row(&v.original),
        RowValue::SQLParameterRead(v) => original_row(&v.original),
    }
}

fn original_row(original: &Original) -> R<RowOriginal> {
    match original {
        Original::Expression(e) => Ok(RowOriginal::Project(e.clone())),
        _ => Err(SchemaError::Python("AttributeError")),
    }
}

/// `self.literals[id(original.expression)]` of a window argument: its literal node.
pub(crate) fn window_argument_literal(expression: &pietto_ast::ast_nodes::Expr) -> R<usize> {
    match expression {
        pietto_ast::ast_nodes::Expr::LiteralExpr(id) => Ok(id.raw().index()),
        _ => Err(key_error()),
    }
}

/// A VALUES cell's scalar payload, None for SQL NULL.
pub(crate) fn values_cell(
    value: &pietto_project_core::_project::project_values::ProjectValuesLiteral,
) -> Option<ScalarValue> {
    use pietto_project_core::_project::project_values::ProjectValuesLiteral as L;
    match value {
        L::None => None,
        L::Bool(b) => Some(ScalarValue::Bool(*b)),
        L::Int(i) => pyint(i).ok().map(ScalarValue::Int),
        L::Float(f) => Some(ScalarValue::Float(*f)),
        L::Decimal(d) => Some(ScalarValue::Decimal(d.clone())),
        L::Str(t) => Some(ScalarValue::Str(t.clone())),
    }
}

/// `law, source_positions` of a JOIN (py lines 1214-1225).
pub(crate) fn join_law(
    ast: &Ast,
    join: &pietto_plan::_project::project_sql_plan_joins::ProjectSQLJoin,
) -> R<(&'static str, Vec<i64>)> {
    let original = &join.source.source;
    let candidates = &original.condition.environment.source_candidates;
    let positions = (original.left_fields.iter().enumerate())
        .filter(|(_, (binding, _))| {
            candidates.len() == 1
                && binding
                    .as_ref()
                    .is_some_and(|b| Arc::ptr_eq(b, &candidates[0]))
        })
        .map(|(i, _)| i as i64)
        .collect();
    let asof = ast.get(original.r#use.clause).asof;
    Ok((if asof { LATEST_ROW } else { "current" }, positions))
}

/// The risk law of an aggregate stage (py lines 1415-1426).
pub(crate) fn aggregate_risk_law(
    aggregation: &pietto_emit::_project::project_sql_emission_aggregation::AggregateStage,
) -> R<Option<&'static str>> {
    use pietto_plan::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as A;
    // Every concrete joined aggregation's region is a current multi-fact region in Rust.
    Ok(match &aggregation.aggregation.authority.source {
        A::ProjectConcreteJoinedAggregation(joined) if joined.read_once => Some(READ_ONCE),
        A::ProjectConcreteJoinedAggregation(_) => Some("current"),
        _ => None,
    })
}

/// py: `_project/project_compiled_build.py:2989`: the selected export plus every actual retained
/// request owner. `guarded` is the guard preparation of a `GuardedArtifact` (`None` for a plain
/// one), `refinement` a `RefinedQuery` of `artifact`. A raised `verify_refinement` refusal keeps
/// only its class here (`SchemaError`); exec's caller runs it first to keep its category.
pub fn build_compiled<E: ExecArtifactPort>(
    ast: &Ast,
    artifact: &EmissionArtifactBase,
    guarded: Option<&E::GuardedPreparation>,
    refinement: Option<&E::RefinedQuery>,
    exec: &E,
    compatibility: Vec<Value>,
    check: Arc<dyn pietto_project_core::ports::DescriptionCheck>,
) -> R<Arc<CompiledProjectInput>> {
    // `_Export.__init__`'s `self.view = inspect(artifact, guarded)`, which the check reads too.
    let view =
        (exec.inspect(artifact, guarded)).map_err(|_| SchemaError::Python("BindingError"))?;
    let refined = match refinement {
        None => None,
        Some(value) => {
            let facts = (exec.verify_refinement(value, artifact, guarded))
                .map_err(|raised| SchemaError::Python(raised.class))?;
            if !facts.root {
                return fail("COMPILED_EXPORT_REFINEMENT_ROOT");
            }
            Some(facts)
        }
    };
    let mut primary = _Export::new(ast, artifact, exec, compatibility.clone())?;
    primary.guarded = guarded.is_some();
    primary.refinement = refined;
    let root = CompiledProjectInput::new(Arc::new(primary.run()?), check.clone())?;
    crate::_project::project_compiled_verification::verify_view_export(
        &root.description,
        &root.records,
        &view,
        ast,
        artifact,
        guarded,
        refinement,
        exec,
    )?;
    let verification = &artifact.request.verification;
    let completed = &verification.completed;
    let missing: Vec<_> = (completed.effective_outputs.schedule.iter())
        .filter(|owner| {
            (completed.single_match_requests.iter())
                .any(|r| Arc::ptr_eq(&r.owner, owner) && !primary.requests.contains_key(&key(r)))
        })
        .cloned()
        .collect();
    if missing.is_empty() {
        return Ok(root);
    }
    let mut components = vec![RetainedComponent {
        literals: primary.literals.clone(),
        requests: primary.requests.clone(),
        match_uses: primary.match_uses.clone(),
        description: root.description.clone(),
    }];
    for owner in &missing {
        use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals;
        let raised = |error: pietto_plan::_project::project_sql_plan::Raised| {
            SchemaError::Python(error.class)
        };
        let plan = pietto_plan::_project::project_sql_plan::build_project_sql_plan(
            ast,
            completed,
            &verification.analysis_bundle,
            owner,
            PreserveLiterals,
        )
        .map_err(raised)?;
        let checked =
            pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan(
                ast,
                &plan,
                completed,
                &verification.analysis_bundle,
                owner,
                PreserveLiterals,
                None,
            )
            .map_err(raised)?;
        let mut exporter =
            _LogicalExport::new(ast, artifact, exec, compatibility.clone(), &checked)?;
        let child = exporter.run()?;
        // Test seam: Python's recording spy of `verification.verify_logical_export` (it sees the
        // checker's arguments, then calls through).
        #[cfg(feature = "forge-hooks")]
        if let Some(spy) = pietto_emit::_project::forge_hooks::hook::<
            fn(
                &Description,
                &pietto_ast::ast_nodes::Ast,
                &pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification,
                &IndexMap<usize, Address>,
            ),
        >("verification.verify_logical_export")
        {
            spy(&child, ast, &checked, &exporter.references);
        }
        crate::_project::project_compiled_verification::verify_logical_export(
            &child,
            ast,
            &checked,
            &exporter.references,
        )?;
        components.push(exporter.component(child));
    }
    merge_retained_components(&components, &completed.single_match_requests, check)
}

impl<E: ExecArtifactPort> _Export<'_, E> {
    /// py: line 1556: explicit correspondence for the original finite dialect carriers.
    fn requirement_unit_anchors(&mut self, unit: &Body) -> R<()> {
        let address = self.units.get(&unit.key()).cloned().ok_or_else(key_error)?;
        let ports = self
            .unit_ports
            .get(&unit.key())
            .cloned()
            .ok_or_else(key_error)?;
        match unit {
            Body::Unit(Unit::Join(unit)) => {
                self.anchor_ref(unit.join.r#ref(), &address);
                let inputs = self.get_addrs(&address, "inputs")?;
                for (item, r#use) in [&unit.inputs.0, &unit.inputs.1].into_iter().zip(&inputs) {
                    self.anchor_ref(&item.original.r#ref, r#use);
                    let targets = self.get_addrs(r#use, "ports")?;
                    let originals = item.original.ports.clone();
                    if originals.len() != targets.len() {
                        return Err(SchemaError::Python("ValueError"));
                    }
                    for (old, target) in originals.iter().zip(&targets) {
                        self.anchor_ref(old, target);
                    }
                }
                for (column, port) in unit.columns.iter().zip(&ports) {
                    self.anchor(Some(join_output_port(column)), port);
                }
                let equalities = self.get_addrs(&address, "equalities")?;
                for (equality, target) in unit.equalities.iter().zip(&equalities) {
                    self.anchor_ref(&equality.original.r#ref, target);
                }
                return Ok(());
            }
            Body::Unit(Unit::Values(unit)) => {
                self.anchor_ref(unit.definition.original.r#ref(), &address);
                self.anchor_ref(unit.body.r#ref(), &address);
                for (column, port) in unit.columns.iter().zip(&ports) {
                    let source = self.get_addr(port, "source")?;
                    self.anchor_ref(column.source.r#ref(), &source);
                    self.anchor(Some(plan_ref_key(&column.export.r#ref())), port);
                }
                return Ok(());
            }
            Body::Unit(Unit::Set(unit)) => {
                self.anchor_ref(unit.definition.original.r#ref(), &address);
                self.anchor_ref(unit.body.r#ref(), &address);
                let operands = self.get_addrs(&address, "operands")?;
                for (operand, r#use) in unit.operands.iter().zip(&operands) {
                    self.anchor_ref(operand.operand.r#ref(), r#use);
                }
                for (column, port) in unit.columns.iter().zip(&ports) {
                    let source = self.get_addr(port, "source")?;
                    self.anchor_ref(column.source.r#ref(), &source);
                    self.anchor(Some(plan_ref_key(&column.export.r#ref())), port);
                }
                return Ok(());
            }
            Body::Select(select) => {
                let definition = select.definition.original.r#ref().clone();
                self.anchor_ref(&definition, &address);
                let blocks: Vec<_> = (self.plan.blocks.iter())
                    .filter(|b| key(&b.definition) == plan_ref_key(&definition))
                    .cloned()
                    .collect();
                if blocks.len() != 1 {
                    return fail("COMPILED_REQUIREMENT_COMPACT_BLOCK");
                }
                self.anchor_ref(&blocks[0].r#ref, &address);
                for (column, port) in select.columns.iter().zip(&ports) {
                    let value = self.get_addr(port, "source")?;
                    let (export, projection) = match column {
                        SC::SQLColumn(c) => (&c.export, &c.projection),
                        SC::SQLLiteralColumn(c) => (&c.export, &c.projection),
                    };
                    self.anchor_ref(&export.r#ref, port);
                    self.anchor_ref(&projection.r#ref, port);
                    self.anchor_ref(&projection.expression, &value);
                }
                return Ok(());
            }
            Body::Unit(Unit::Result(result)) => {
                self.anchor_ref(result.definition.original.r#ref(), &address);
                for boundary in &result.boundaries {
                    self.anchor(Some(plan_ref_key(&boundary.r#ref())), &address);
                }
                if let Some(distinct) = &result.distinct {
                    self.anchor_ref(distinct.distinct.r#ref(), &address);
                    for (field, port) in distinct.fields.iter().zip(&ports) {
                        self.anchor_ref(&field.r#ref, port);
                    }
                }
                if let Some(order) = &result.order {
                    self.anchor_ref(order.order.r#ref(), &address);
                    let ordering = match self.get(&address, "ordering")? {
                        Value::Tuple(items) => items,
                        _ => return Err(SchemaError::Python("TypeError")),
                    };
                    for (item, entry) in order.items.iter().zip(&ordering) {
                        let Some(Value::Address(read)) = entry.tuple().and_then(|t| t.first())
                        else {
                            return Err(SchemaError::Python("TypeError"));
                        };
                        self.anchor_ref(item.item.r#ref(), read);
                        self.anchor_ref(item.expression.r#ref(), read);
                        if let Some(order_use) = &item.r#use {
                            self.anchor_ref(order_use.r#ref(), read);
                        }
                    }
                }
                if let Some(limit) = &result.limit {
                    let literal = self.get_addr(&address, "limit_literal")?;
                    self.anchor_ref(limit.limit.r#ref(), &literal);
                }
            }
            Body::Unit(Unit::Row(row)) => {
                self.anchor_ref(row.definition.original.r#ref(), &address);
                self.anchor(Some(plan_ref_key(&row.block.r#ref())), &address);
                if let Some(aggregation) = &row.aggregation {
                    self.anchor_ref(&aggregation.aggregation.r#ref, &address);
                }
            }
        }
        let columns: Vec<ColumnRef> = match unit {
            Body::Unit(Unit::Row(u)) => u.columns.iter().cloned().map(ColumnRef::Row).collect(),
            Body::Unit(Unit::Result(u)) => {
                u.columns.iter().cloned().map(ColumnRef::Result).collect()
            }
            _ => Vec::new(),
        };
        let row = match unit {
            Body::Unit(Unit::Row(u)) => Some(u.clone()),
            _ => None,
        };
        for (column, port) in columns.iter().zip(&ports) {
            let value = self.get_addr(port, "source")?;
            let (export, terminal) = column_anchors(column);
            self.anchor(Some(export), port);
            self.anchor(Some(terminal), port);
            match column {
                ColumnRef::Row(RowColumn::AggregateKey(c)) => {
                    self.anchor_ref(&c.key.r#ref, &value);
                }
                ColumnRef::Row(RowColumn::AggregateValue(c)) => {
                    self.anchor_ref(&c.aggregate.r#ref, &value);
                }
                ColumnRef::Row(RowColumn::AggregateProjection(c)) => {
                    self.anchor_ref(&c.projection.r#ref, port);
                }
                ColumnRef::Row(RowColumn::WindowProjection(c)) => {
                    self.anchor_ref(&c.projection.r#ref, port);
                }
                ColumnRef::Row(RowColumn::Window(c)) => {
                    self.anchor_ref(&c.window.r#ref, &value);
                    let specification = self.get_addr(&value, "specification")?;
                    self.anchor_ref(&c.window.policy, &specification);
                }
                ColumnRef::Result(RC::ResultColumn(c)) => {
                    self.result_anchors(&c.projection_port, &c.stages, &c.output, port, &value)?;
                }
                ColumnRef::Row(RowColumn::ResultGroup(c))
                | ColumnRef::Result(RC::ResultGroupColumn(c)) => {
                    if let Some(row) = &row
                        && row.block.kind().value() == "projection"
                    {
                        let block = row.block.r#ref();
                        let export = c.export.r#ref();
                        let projections: Vec<_> = (self.plan.projections.iter())
                            .filter(|p| {
                                plan_ref_key(&block) == key(&p.block)
                                    && Arc::ptr_eq(&p.export, export)
                            })
                            .cloned()
                            .collect();
                        let keyed: Vec<_> = (self.plan.aggregate_projections.iter())
                            .filter(|p| {
                                plan_ref_key(&block) == key(&p.block)
                                    && Arc::ptr_eq(&p.export, export)
                            })
                            .cloned()
                            .collect();
                        if projections.len() + keyed.len() != 1 {
                            return fail("COMPILED_REQUIREMENT_PROJECTION");
                        }
                        if let Some(k) = keyed.first() {
                            // A nested GROUP BY key's visible projection (D73.05).
                            self.anchor_ref(&k.r#ref, port);
                        } else {
                            self.anchor_ref(&projections[0].r#ref, port);
                            self.anchor_ref(&projections[0].expression, &value);
                        }
                    }
                    if row.as_ref().is_some_and(|u| u.aggregation.is_some()) {
                        // A nested GROUP BY key: its plan determinant is the source of its own
                        // export port.
                        use pietto_emit::_project::project_sql_emission_results::PortObject as P;
                        let source = match &c.export {
                            P::Result(p) => &p.source,
                            P::Stage(p) => &p.source,
                            P::Join(p) => &p.source,
                            _ => {
                                panic!("AttributeError: the export port has no attribute 'source'")
                            }
                        };
                        self.anchor_ref(source, &value);
                    }
                    self.result_anchors(&c.projection_port, &c.stages, &c.output, port, &value)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The anchors every result column adds (py lines 1680-1687).
    fn result_anchors(
        &mut self,
        projection_port: &pietto_emit::_project::project_sql_emission_results::PortObject,
        stages: &[Arc<pietto_emit::_project::project_sql_emission_results::ResultStage>],
        output: &pietto_emit::_project::project_sql_emission_results::PortObject,
        port: &Address,
        value: &Address,
    ) -> R<()> {
        let read_port = self.get_addr(value, "port")?;
        self.anchor_ref(projection_port.r#ref(), &read_port);
        for stage in stages {
            self.anchor_ref(stage.input_port.r#ref(), port);
            self.anchor_ref(stage.output_port.r#ref(), port);
        }
        self.anchor_ref(output.r#ref(), port);
        Ok(())
    }

    /// py: line 1689
    fn requirement_records(&mut self) -> R<()> {
        use pietto_plan::_project::project_sql_plan_requirements::verify_project_sql_requirement_report;
        use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;
        let plan = self.plan.clone();
        let report = self.request.report.report.clone();
        let verified =
            verify_project_sql_requirement_report(self.ast, &report, &self.request.verification)
                .map_err(|_| SchemaError::Python("ValueError"))?;
        if !verified.verified() {
            return fail("COMPILED_EXPORT_REQUIREMENT_ROOT");
        }
        for source in self.request.sources.clone() {
            let definition = (plan.bindings.definitions.iter())
                .find(|d| Arc::ptr_eq(&d.entry.owner(), &source.owner))
                .cloned()
                .ok_or(SchemaError::Python("StopIteration"))?;
            let address = self.sources[&key(&source)].clone();
            self.anchor_ref(&definition.r#ref, &address);
            let ports = self.source_ports[&key(&source)].clone();
            if definition.exports.len() != ports.len() {
                return Err(SchemaError::Python("ValueError"));
            }
            for (old, address) in definition.exports.iter().zip(&ports) {
                self.anchor_ref(&old.r#ref, address);
            }
        }
        for site in &plan.literal_sites {
            let address = self.sites[&key(site)].clone();
            self.anchor_ref(&site.r#ref, &address);
        }
        for slot in &plan.literal_slots {
            let address = self.slots[&key(slot)].clone();
            self.anchor_ref(&slot.r#ref, &address);
        }
        if plan.fixed_envelope.values.len() != plan.bind_uses.len() {
            return Err(SchemaError::Python("ValueError"));
        }
        for (value, r#use) in plan.fixed_envelope.values.iter().zip(&plan.bind_uses) {
            let address = self
                .slots
                .get(&key(&value.slot))
                .cloned()
                .ok_or_else(key_error)?;
            self.anchor_ref(&value.r#ref, &address);
            let address = self
                .slots
                .get(&key(&r#use.slot))
                .cloned()
                .ok_or_else(key_error)?;
            self.anchor_ref(&r#use.r#ref, &address);
        }
        for expression in &plan.expressions {
            let node = match expression {
                ProjectSQLExpression::ProjectSQLLiteral(l) => l.expression.raw().index(),
                ProjectSQLExpression::ProjectSQLBoundLiteral(l) => l.expression.raw().index(),
                _ => continue,
            };
            let address = self.literals.get(&node).cloned().ok_or_else(key_error)?;
            self.anchor_ref(expression.r#ref(), &address);
        }
        for obligation in &plan.single_matches {
            let address =
                (self.requests.get(&key(&obligation.request)).cloned()).ok_or_else(key_error)?;
            self.anchor_ref(&obligation.r#ref, &address);
        }
        for proof in &plan.single_match_proofs {
            let original = (plan.single_matches.iter())
                .find(|o| Arc::ptr_eq(&o.r#ref, &proof.obligation))
                .ok_or(SchemaError::Python("StopIteration"))?;
            let address =
                (self.requests.get(&key(&original.request)).cloned()).ok_or_else(key_error)?;
            self.anchor_ref(&proof.r#ref, &address);
        }
        for risk in &plan.aggregate_risks {
            let address = (self.requirement_anchors.get(&key(&risk.aggregation)))
                .and_then(|a| a.first().cloned())
                .ok_or_else(key_error)?;
            self.anchor_ref(&risk.r#ref, &address);
        }
        let scope = key(&plan.scope);
        let reference =
            |value: &Arc<pietto_plan::_project::project_sql_plan::ProjectSQLPlanRef>| -> R<Value> {
                if key(&value.scope) != scope {
                    return fail("COMPILED_EXPORT_REQUIREMENT_REFERENCE");
                }
                Ok(tuple(vec![
                    s(value.kind.value()),
                    Value::Int(value.position),
                ]))
            };
        let subject_reference = |value: &Subject| -> R<Value> {
            match value {
                Subject::ProjectSQLPlanScope(v) if key(v) == scope => {
                    Ok(tuple(vec![s("scope"), Value::Int(0)]))
                }
                Subject::ProjectSQLPlanScope(_) => fail("COMPILED_EXPORT_REQUIREMENT_REFERENCE"),
                Subject::ProjectSQLPlanRef(r) => reference(r),
            }
        };
        let mut origin_addresses = HashMap::new();
        for origin in &plan.origins {
            origin_addresses.insert(key(&origin.r#ref), self.reserve("requirement_origin"));
        }
        for origin in &plan.origins {
            let span = (self.ast.node(
                pietto_plan::_project::project_sql_plan_verification::cause_raw(&origin.cause),
            ))
            .span()
            .cloned()
            .ok_or(SchemaError::Python("AttributeError"))?;
            let declaration = self.declaration(&origin.owner)?;
            let antecedents = (origin.antecedents.iter())
                .map(reference)
                .collect::<R<_>>()?;
            self.finish(
                &origin_addresses[&key(&origin.r#ref)],
                vec![
                    subject_reference(&origin.subject)?,
                    s(origin.role.value()),
                    s(origin.provenance.value()),
                    at(declaration),
                    tuple(vec![
                        span.path
                            .as_deref()
                            .map_or(Value::None, |path| Value::Path(path.clone())),
                        Value::Int(i64::from(span.line)),
                        Value::Int(i64::from(span.column)),
                        Value::Int(i64::from(span.end_line)),
                        Value::Int(i64::from(span.end_column)),
                    ]),
                    tuple(antecedents),
                ],
            )?;
        }
        let mut origins_by_subject: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut origins_by_ref: HashMap<usize, usize> = HashMap::new();
        for (i, origin) in plan.origins.iter().enumerate() {
            origins_by_ref.insert(key(&origin.r#ref), i);
            let subject = match &origin.subject {
                Subject::ProjectSQLPlanScope(v) => key(v),
                Subject::ProjectSQLPlanRef(r) => key(r),
            };
            origins_by_subject.entry(subject).or_default().push(i);
        }
        let mut entries = Vec::new();
        for entry in &report.entries {
            // anchors(entry.subject)
            let mut found: Vec<Address> = Vec::new();
            let mut pending = vec![key(&entry.subject)];
            let mut seen = HashSet::new();
            while let Some(current) = pending.pop() {
                if !seen.insert(current) {
                    continue;
                }
                if let Some(anchored) = self.requirement_anchors.get(&current) {
                    for a in anchored {
                        if !found.contains(a) {
                            found.push(a.clone());
                        }
                    }
                    continue;
                }
                let origins: Vec<usize> = match origins_by_ref.get(&current) {
                    Some(i) => vec![*i],
                    None => origins_by_subject
                        .get(&current)
                        .cloned()
                        .unwrap_or_default(),
                };
                for i in origins.iter().rev() {
                    for a in plan.origins[*i].antecedents.iter().rev() {
                        pending.push(key(a));
                    }
                }
            }
            let stages = (entry.scope.stages.iter())
                .map(reference)
                .collect::<R<_>>()?;
            let input_uses = (entry.scope.input_uses.iter())
                .map(reference)
                .collect::<R<_>>()?;
            let origin =
                (origin_addresses.get(&key(&entry.origin.r#ref)).cloned()).ok_or_else(key_error)?;
            entries.push(self.add(
                "requirement",
                vec![
                    s(entry.family.value()),
                    opt(entry.subkind.value(), s),
                    reference(&entry.subject)?,
                    reference(&entry.scope.definition)?,
                    tuple(stages),
                    tuple(input_uses),
                    at(origin),
                    addrs(&found),
                ],
            )?);
        }
        for link in &report.links {
            let source = usize::try_from(link.source.position)
                .ok()
                .and_then(|i| entries.get(i).cloned());
            let target = usize::try_from(link.target.position)
                .ok()
                .and_then(|i| entries.get(i).cloned());
            let (Some(source), Some(target)) = (source, target) else {
                return Err(SchemaError::Python("IndexError"));
            };
            self.add(
                "requirement_link",
                vec![s(link.kind.value()), at(source), at(target)],
            )?;
        }
        Ok(())
    }

    /// py: line 1804 (the primary export passes no `plan`: the request's).
    fn request_records(&mut self) -> R<Vec<Address>> {
        use pietto_project_core::_project::project_single_match::_boundaries;
        let plan = self.plan.clone();
        let completed = self.request.verification.completed.clone();
        let reached: Vec<_> = (plan.bindings.definitions.iter())
            .map(|d| d.entry.owner().clone())
            .collect();
        let originals: Vec<_> = (completed.single_match_requests.iter())
            .filter(|r| reached.iter().any(|owner| Arc::ptr_eq(&r.owner, owner)))
            .cloned()
            .collect();
        for request in &originals {
            if self.requests.contains_key(&key(request)) {
                continue;
            }
            let Some(obligation) = (plan.single_matches.iter())
                .find(|o| Arc::ptr_eq(&o.request, request))
                .cloned()
            else {
                return fail("COMPILED_RETAINED_REQUEST_SCOPE");
            };
            let Some(condition) = obligation.assessment.condition.clone() else {
                return fail("COMPILED_REQUEST_CONDITION");
            };
            if !self.match_uses.contains_key(&key(&request.r#use)) {
                let mut boundaries = Vec::new();
                for boundary in _boundaries(&completed.effective_outputs, &condition) {
                    let joins: Vec<_> = (plan.joins.iter())
                        .filter(|j| Arc::ptr_eq(&j.source.source, &boundary))
                        .cloned()
                        .collect();
                    if joins.len() != 1 {
                        return fail("COMPILED_REQUEST_BOUNDARY");
                    }
                    let address = (self.join_refs.get(&key(&joins[0].r#ref)).cloned())
                        .ok_or_else(key_error)?;
                    boundaries.push(address);
                }
                let authority =
                    operative_entries(&completed.effective_outputs.operative_conditions)?;
                let positions: Vec<usize> = (authority.iter().enumerate())
                    .filter(|(_, c)| Arc::ptr_eq(c, &condition))
                    .map(|(i, _)| i)
                    .collect();
                if positions.len() != 1 {
                    return fail("COMPILED_REQUEST_ORDER");
                }
                let declaration = self.declaration(&request.owner)?;
                let address = self.add(
                    "match_use",
                    vec![
                        at(declaration),
                        Value::Int(positions[0] as i64),
                        addrs(&boundaries),
                        // No JOIN is a relationship path.
                        Value::None,
                    ],
                )?;
                self.match_uses.insert(key(&request.r#use), address);
            }
            let mut pairs = Vec::new();
            for (a, b) in &obligation.input_pairs {
                let left = self
                    .input_refs
                    .get(&key(a))
                    .cloned()
                    .ok_or_else(key_error)?;
                let right = self
                    .input_refs
                    .get(&key(b))
                    .cloned()
                    .ok_or_else(key_error)?;
                pairs.push(tuple(vec![at(left), at(right)]));
            }
            let declaration = self.declaration(&request.owner)?;
            let match_use = self.match_uses[&key(&request.r#use)].clone();
            let address = self.add(
                "request",
                vec![
                    at(declaration),
                    at(match_use),
                    s(request.scope.value()),
                    s(request.unit.value()),
                    Value::None,
                    Value::None,
                    tuple(pairs),
                ],
            )?;
            self.requests.insert(key(request), address);
        }
        Ok(originals
            .iter()
            .map(|r| self.requests[&key(r)].clone())
            .collect())
    }

    /// py: line 1866
    pub fn run(&mut self) -> R<Description> {
        use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q;
        self.source_records()?;
        let premises = request_premises(&self.request)
            .and_then(Result::ok)
            .ok_or(SchemaError::Python("ValueError"))?;
        self.source_unique_records(&premises)?;
        self.reliance_records(premises)?;
        self.access_records()?;
        self.zone_records()?;
        self.premise_records()?;
        self.literal_records()?;
        let (units, ctes): (Vec<Body>, HashMap<usize, Arc<sql::SQLCTE>>) = match &self.artifact.ast
        {
            Q::SQLSelect(select) => (
                (select.ctes.iter())
                    .map(|c| Body::Select(c.body.clone()))
                    .chain([Body::Select(select.clone())])
                    .collect(),
                (select.ctes.iter())
                    .map(|c| (key(&c.body), c.clone()))
                    .collect(),
            ),
            Q::SQLJoinQuery(query) => (
                query.units.iter().cloned().map(Body::Unit).collect(),
                HashMap::new(),
            ),
            Q::SQLRowQuery(query) => (
                query.bodies.iter().cloned().map(Body::Unit).collect(),
                HashMap::new(),
            ),
            Q::CompiledSQLQuery(_) => return Err(SchemaError::Python("AttributeError")),
        };
        for (position, unit) in units.iter().enumerate() {
            self.ordinary_unit(unit, &ctes, Some(position as i64))?;
            self.requirement_unit_anchors(unit)?;
        }
        self.any_records()?;
        self.predicate_records()?;
        let last = units.last().ok_or(SchemaError::Python("IndexError"))?;
        let terminal = self.units[&last.key()].clone();
        let ports = self.unit_ports[&last.key()].clone();
        let requests = self.request_records()?;
        self.requirement_records()?;
        let declaration = self.declaration(&self.request.verification.selected_owner.clone())?;
        let query = self.add(
            "entry",
            vec![
                at(declaration),
                at(terminal),
                addrs(&ports),
                addrs(&requests),
                tuple(vec![]),
            ],
        )?;
        let family = self.request.family.clone();
        let accepted = String::from_utf8(self.request.accepted_bytes.clone())
            .map_err(|_| SchemaError::Python("UnicodeDecodeError"))?;
        self.add(
            "target",
            vec![
                s(&family),
                s(&self.request.release.clone()),
                s(&accepted),
                s(if family == "postgres" {
                    "finite_pg_v1"
                } else {
                    "finite_mysql_v1"
                }),
            ],
        )?;
        let mut requirements = Vec::new();
        let sources = (self.refinement.as_ref()).map_or_else(Vec::new, |r| r.sources.clone());
        for (source, values) in sources {
            let source = self
                .sources
                .get(&key(&source))
                .cloned()
                .ok_or_else(key_error)?;
            let mut record = vec![at(source)];
            record.extend(values);
            requirements.push(self.add("provider", record)?);
        }
        self.add(
            "policy",
            vec![
                s(self.request.verification.literal_policy.value()),
                Value::Bool(self.guarded),
                opt(self.refinement.as_ref(), |r| s(&r.choice)),
                addrs(&requirements),
            ],
        )?;
        for (index, port) in ports.iter().enumerate() {
            let label = self.get(port, "label")?;
            let logical = self.get(port, "logical")?;
            self.add(
                "output",
                vec![
                    Value::Int(index as i64),
                    label,
                    at(port.clone()),
                    logical,
                    Value::None,
                ],
            )?;
        }
        if self.records.values().any(Option::is_none) {
            return fail("COMPILED_EXPORT_INCOMPLETE");
        }
        let records: Vec<Arc<Record>> = (self.records.values().flatten())
            .map(|r| Arc::new(r.clone()))
            .collect();
        let members = MEMBERS
            .iter()
            .map(|name| {
                let kinds = &MEMBER_KINDS[*name];
                (
                    (*name).to_owned(),
                    (records.iter())
                        .filter(|r| kinds.contains(r.address.kind.as_str()))
                        .cloned()
                        .collect(),
                )
            })
            .collect();
        Ok(Description {
            compatibility: self.compatibility.clone(),
            query,
            members,
        })
    }
}

/// `column.port.ref` of a JOIN output.
fn join_output_port(column: &JoinOutput) -> usize {
    match column {
        JoinOutput::Column(c) => plan_ref_key(&c.port.r#ref()),
        JoinOutput::Withheld(c) => key(c.port.r#ref()),
        JoinOutput::Group(c) => key(c.export.r#ref()),
    }
}

/// `(column.export.ref, column.column.terminal)` of a row or result column, or for a projection
/// column `(column.export.ref, column.projection.ref)`.
fn column_anchors(column: &ColumnRef) -> (usize, usize) {
    match column {
        ColumnRef::Row(c) => (row_export_key(c), plan_ref_key(&c.column().terminal)),
        ColumnRef::Result(RC::ResultColumn(c)) => {
            (key(c.export.r#ref()), plan_ref_key(&c.column.terminal))
        }
        ColumnRef::Result(RC::ResultGroupColumn(c)) => {
            (key(c.export.r#ref()), plan_ref_key(&c.column.terminal))
        }
        ColumnRef::Select(_) => (0, 0),
    }
}

fn row_export_key(column: &RowColumn) -> usize {
    match column {
        RowColumn::Carry(c) => key(c.export.r#ref()),
        RowColumn::Value(c) => key(c.export.r#ref()),
        RowColumn::AggregateKey(c) => key(&c.export.r#ref),
        RowColumn::AggregateProjection(c) => key(&c.export.r#ref),
        RowColumn::AggregateValue(c) => key(&c.export.r#ref),
        RowColumn::Window(c) => key(&c.export.r#ref),
        RowColumn::WindowProjection(c) => key(&c.export.r#ref),
        RowColumn::Collect(c) => key(c.export.r#ref()),
        RowColumn::ResultGroup(c) => key(c.export.r#ref()),
    }
}

/// The value's original of a projection literal column (`value.original`).
pub(crate) fn literal_original(
    value: &pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary,
) -> R<ProjectSQLExpression> {
    use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as V;
    let original = match value {
        V::SQLNull(v) => &v.original,
        V::SQLAnchor(v) => &v.original,
        V::SQLUnary(v) => &v.original,
    };
    match original {
        Original::Expression(e) => Ok(e.clone()),
        _ => Err(SchemaError::Python("AttributeError")),
    }
}

/// `column.export.identity.name` of a result column's export port.
fn port_name(
    port: &pietto_emit::_project::project_sql_emission_results::PortObject,
) -> Option<String> {
    use pietto_emit::_project::project_sql_emission_results::PortObject as P;
    match port {
        P::Port(p) => Some(p.identity.name.clone()),
        _ => None,
    }
}

/// `authority.entries` of the effective outputs' operative conditions.
pub(crate) fn operative_entries(
    value: &Option<
        pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion,
    >,
) -> R<Vec<Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinCondition>>> {
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as C;
    match value {
        Some(C::ProjectJoinConditionSet(set)) => Ok(set.entries.clone()),
        Some(C::ProjectJoinConditionCompletion(completion)) => Ok(completion.entries.clone()),
        None => Err(SchemaError::Python("AttributeError")),
    }
}
