//! Mirror of `pietto._project.project_refinement_verification` (`src/pietto/_project/project_refinement_verification.py`, 1611 lines; Pietto 191f0eed).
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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr as AstExpr};
use pietto_emit::_project::project_sql_emission_aggregation::StageKey;
use pietto_emit::_project::project_sql_emission_ast::{
    Producer, ResourceLimits, RowColumn, SQLSymbol, Scan, Unit,
};
use pietto_emit::_project::project_sql_emission_extremes::{
    misread_distinct, misread_extremes, misread_operand, misread_rows,
};
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionColumn, last_columns, unit_columns,
};
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinOutput};
use pietto_emit::_project::project_sql_emission_pushed::page_equalities;
use pietto_emit::_project::project_sql_emission_rendering::{
    Kept, MysqlNeeds, ZeroTest, mysql_hint, mysql_needs, plans_again, reads_in_order,
};
use pietto_emit::_project::project_sql_emission_results::RowResultUse;
use pietto_emit::_project::project_sql_emission_rows::{
    self as rows, Realization, RowValue, SQLBlockRead, SQLOperation, StageColumn, char_column,
    int_of, realization_of,
};
use pietto_emit::_project::project_sql_emission_sets::SetBody;
use pietto_emit::_project::project_sql_emission_verification::{_zero_test, value_spaces};
use pietto_emit::_project::project_sql_emission_windows::WindowColumn;
use pietto_emit::py::{
    BoolOrStr, ResultColumnOrResultGroupColumn as ResultCol,
    SQLColumnOrSQLLiteralColumn as SelectCol, SQLScanOrSQLNamedUse as SelectScan,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    NativeUse, PyValue, SQLAnchor, SQLLiteral, SQLParameter, SQLUnary, Slot, ValueNode, same_value,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as Constant;
use pietto_project_base::_project::project_verification_scope::entry;
use pietto_results::_project::project_result_output::{
    Column, GeneralOutput, OutputUnit, label_of, source_read_columns, verify_output,
};
use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as ValidatedFrame;
use pietto_semantic::semantic::decimal_types::DecimalType;

use crate::_project::project_execution::results_raised;
use crate::_project::project_execution_binding_verification::{
    UseOwner, native_value, occurrence_value,
};
use crate::_project::project_execution_source::requirement_state;
use crate::_project::project_guard_program::{NativeGuardStatement, column_label};
use crate::_project::project_refinement::{
    RefinedQuery, UnitRefinement, conjuncts, existence_reads, existence_test, same_states,
    statement_units, verify_sources,
};
use crate::_project::project_refinement_lowering::relocated;
use crate::_project::project_refinement_order::{
    Coordinate, CoordinateAddress as A, before, check_coordinates, equality, integer_coordinate,
    scalar_coordinate,
};
use crate::_project::project_refinement_reads::{mysql_reads, mysql_reads_hold};
use crate::_project::project_refinement_rendering::{
    _now, _parameters, Arg, CTE, Expr, Join, NativeStatement, Order, ParameterLeaf, ParameterUse,
    Relation, Select, SetQuery, Source, Statement, Syntax, UseOwnerValue, absent_key, conjunction,
    disjunction, integer, original_aggregate, py_str, r#ref, syntax_resources,
};
use crate::_project::project_refinement_windows::{CHOICE, PEERS};
use crate::ports::is_artifact;
use crate::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact, IntOrExpr,
    SelectOrSetQuery, ValueError,
};

/// `zip(a, b, strict=True)`'s length check.
fn strict(a: usize, b: usize) -> Result<(), Raised> {
    match a.cmp(&b) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Less => Err(Raised::value_error(
            "zip() argument 2 is longer than argument 1",
        )),
        std::cmp::Ordering::Greater => Err(Raised::value_error(
            "zip() argument 2 is shorter than argument 1",
        )),
    }
}

fn constant(value: &Constant) -> RowValue {
    match value {
        Constant::SQLNull(v) => RowValue::SQLNull(v.clone()),
        Constant::SQLAnchor(v) => RowValue::SQLAnchor(v.clone()),
        Constant::SQLUnary(v) => RowValue::SQLUnary(v.clone()),
    }
}

/// The scan a scan unit reads (`unit.scan`).
enum UnitScan<'a> {
    Select(&'a SelectScan),
    Row(&'a Scan),
    Result(&'a Arc<RowResultUse>),
}

/// The closed syntax `_same` compares field by field (`_SYNTAX`): the rendering types' own
/// `PartialEq` (exact primitives, closed syntax by value, original objects by identity).
fn same<T: PartialEq + ?Sized>(actual: &T, expected: &T) -> bool {
    actual == expected
}

/// py: `_project/project_refinement_verification.py:83`
fn _int(address: A, low: i64, high: i64) -> Arc<Coordinate> {
    Arc::new(integer_coordinate(address, low, high))
}

/// py: `_project/project_refinement_verification.py:92`
fn _scalar(address: A, realization: &Option<Arc<Realization>>) -> Result<Arc<Coordinate>, Raised> {
    let realization = (realization.as_deref())
        .ok_or_else(|| Raised::new("AttributeError", "'NoneType' object has no attribute 'tag'"))?;
    _need(
        ["Int", "Bool", "Text", "Decimal"].contains(&realization.tag.as_str()),
        "KEY_TYPE",
    )?;
    let coordinate =
        scalar_coordinate(address, realization, None).map_err(|e| Raised::value_error(&e.0))?;
    Ok(Arc::new(coordinate))
}

/// py: `_project/project_refinement_verification.py:103`
fn _shift(
    coordinates: &[Arc<Coordinate>],
    offset: i64,
    enclosing: &[(i64, i64)],
) -> Vec<Arc<Coordinate>> {
    relocated(coordinates, offset, enclosing)
}

/// `(address, *parts)`.
fn at(address: i64, parts: &[A]) -> A {
    A::Tuple(
        std::iter::once(A::Int(address))
            .chain(parts.iter().cloned())
            .collect(),
    )
}

fn tag(text: &str) -> A {
    A::Str(text.to_owned())
}

fn expr(kind: &str, args: Vec<Arc<Expr>>) -> Arc<Expr> {
    Expr::new(kind, args.into_iter().map(Arg::Expr).collect())
}

fn cast_integer(value: Arc<Expr>) -> Arc<Expr> {
    expr("cast_integer", vec![value])
}

fn not(value: Arc<Expr>) -> Arc<Expr> {
    expr("not", vec![value])
}

fn original_scalar(value: RowValue, alias: &str) -> Arc<Expr> {
    Expr::new(
        "original_scalar",
        vec![Arg::Value(value), Arg::Str(alias.to_owned())],
    )
}

fn relation(name: &str, alias: &str) -> Source {
    Source::Relation(Arc::new(Relation {
        name: vec![name.to_owned()],
        alias: alias.to_owned(),
    }))
}

fn join(left: Source, right: Source, kind: &str, condition: Arc<Expr>) -> Source {
    Source::Join(Arc::new(Join {
        left,
        right,
        kind: kind.to_owned(),
        condition: Some(condition),
    }))
}

fn order(value: Arc<Expr>, direction: &str) -> Arc<Order> {
    Arc::new(Order {
        value,
        direction: direction.to_owned(),
    })
}

/// `tuple(zip(names, values, strict=True))`.
fn zipped(names: &[String], values: &[Arc<Expr>]) -> Result<Vec<(String, Arc<Expr>)>, Raised> {
    strict(names.len(), values.len())?;
    Ok(names.iter().cloned().zip(values.iter().cloned()).collect())
}

fn order_error(error: ValueError) -> Raised {
    Raised::value_error(&error.0)
}

fn key_error() -> Raised {
    Raised::new("KeyError", "refinement input")
}

fn scope_name(scope: Option<&Arc<SQLSymbol>>) -> Result<&str, Raised> {
    (scope.map(|s| s.name.as_str())).ok_or_else(|| {
        Raised::new(
            "AttributeError",
            "'NoneType' object has no attribute 'name'",
        )
    })
}

fn casefold(name: &str) -> String {
    pyvalue::unicode::casefold(&pyvalue::PyStr::from(name))
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// A Python object's identity, the key of `inputs`.
fn ptr<T: ?Sized>(value: &Arc<T>) -> usize {
    Arc::as_ptr(value) as *const () as usize
}

fn unit_key(unit: &Unit) -> usize {
    match unit {
        Unit::Row(u) => ptr(u),
        Unit::Result(u) => ptr(u),
        Unit::Join(u) => ptr(u),
        Unit::Set(u) => ptr(u),
        Unit::Values(u) => ptr(u),
    }
}

fn output_key(unit: &OutputUnit) -> usize {
    match unit {
        OutputUnit::Select(select) => ptr(select),
        OutputUnit::Unit(unit) => unit_key(unit),
    }
}

fn producer_key(producer: &Producer) -> usize {
    match producer {
        Producer::Source(source) => ptr(source),
        Producer::Unit(unit) => unit_key(unit),
        Producer::Unnest(unnest) => ptr(unnest),
    }
}

/// `tuple(unit.columns)` of an output unit.
fn output_columns(unit: &OutputUnit) -> Vec<InspectionColumn> {
    match unit {
        OutputUnit::Select(select) => last_columns(&Q::SQLSelect(select.clone())),
        OutputUnit::Unit(unit) => unit_columns(unit),
    }
}

/// py: `_project/project_refinement_verification.py:115`
#[derive(Debug, Clone, PartialEq)]
pub struct _Input {
    pub relation: String,
    pub fields: Vec<String>,
    pub keys: Vec<String>,
    pub coordinates: Vec<Arc<Coordinate>>,
    pub order_names: Vec<String>,
    pub order_coordinates: Vec<Arc<Coordinate>>,
    pub directions: Vec<String>,
    pub dependency: i64,
}
impl _Input {
    fn new(
        relation: String,
        fields: Vec<String>,
        keys: Vec<String>,
        coordinates: Vec<Arc<Coordinate>>,
        dependency: i64,
    ) -> Self {
        Self {
            relation,
            fields,
            keys,
            coordinates,
            order_names: Vec::new(),
            order_coordinates: Vec::new(),
            directions: Vec::new(),
            dependency,
        }
    }
}

/// What one unit's rule check derives: `(rule, dependencies, input, capacity)`.
type Derived = (String, Vec<i64>, _Input, String);

/// py: `_project/project_refinement_verification.py:126`
/// Closed rule checks that consume every native CTE in order.
pub struct _Rules<'a> {
    pub value: &'a RefinedQuery,
    pub output: &'a GeneralOutput,
    pub fields: ArtifactFields<'a>,
    pub family: &'a str,
    pub prefix: &'a str,
    pub actual: &'a [Arc<CTE>],
    pub cursor: usize,
    /// Keyed by the identity of a source, a unit or a SELECT body (Python's `inputs` dict).
    pub inputs: HashMap<usize, _Input>,
    pub recursive: bool,
    pub select_names: HashMap<usize, Vec<String>>,
    /// The project arena the originals' operators live in (empty when compiled).
    arena: Arc<Ast>,
}

impl<'a> _Rules<'a> {
    /// py: line 127
    pub fn new(value: &'a RefinedQuery) -> Self {
        let fields = value.original.fields();
        let mut select_names = HashMap::new();
        let arena = match fields {
            ArtifactFields::Project(a) => {
                if let Q::SQLSelect(select) = &a.ast {
                    for c in &select.ctes {
                        let names = c.columns.iter().map(|s| s.name.clone()).collect();
                        select_names.insert(ptr(&c.body), names);
                    }
                }
                a.arena.clone()
            }
            ArtifactFields::Compiled(_) => Arc::new(Ast::default()),
        };
        Self {
            value,
            output: &value.output,
            fields,
            family: fields.family(),
            prefix: &value.prefix,
            actual: &value.statement.ctes,
            cursor: 0,
            inputs: HashMap::new(),
            recursive: false,
            select_names,
            arena,
        }
    }

    /// py: line 144
    pub fn names(&self, kind: &str, count: usize) -> Vec<String> {
        (0..count)
            .map(|i| format!("{}{kind}{i}", self.prefix))
            .collect()
    }

    /// py: line 148
    pub fn reads(alias: &str, names: &[String]) -> Vec<Arc<Expr>> {
        names.iter().map(|name| r#ref(alias, name)).collect()
    }

    /// py: line 151
    pub fn cte(
        &mut self,
        name: &str,
        columns: Vec<String>,
        query: SelectOrSetQuery,
    ) -> Result<Arc<CTE>, Raised> {
        _need(self.cursor < self.actual.len(), "MISSING_NATIVE_UNIT")?;
        let actual = self.actual[self.cursor].clone();
        let expected = CTE {
            name: name.to_owned(),
            columns,
            query,
        };
        _need(same(&*actual, &expected), "NATIVE_RULE_CORRESPONDENCE")?;
        self.cursor += 1;
        Ok(actual)
    }

    /// py: line 161: `select` carries the columns and the clauses.
    pub fn select(&mut self, name: &str, select: Select) -> Result<Arc<CTE>, Raised> {
        let columns = select.columns.iter().map(|(n, _)| n.clone()).collect();
        self.cte(name, columns, SelectOrSetQuery::Select(Arc::new(select)))
    }

    /// py: line 168
    pub fn sources(&mut self) -> Result<(), Raised> {
        let columns = source_read_columns(self.output).map_err(results_raised)?;
        let sources = self.fields.sources();
        strict(sources.len(), self.value.sources.len())?;
        strict(sources.len(), columns.len())?;
        for (index, ((source, capability), names)) in
            (sources.iter().zip(&self.value.sources).zip(&columns)).enumerate()
        {
            let at_index = index as i64;
            let alias = format!("{}base", self.prefix);
            let keys = self.names("k", capability.token_columns.len() + 1);
            let mut selected: Vec<(String, Arc<Expr>)> = names
                .iter()
                .map(|n| {
                    let read = r#ref(&alias, n);
                    let read = if char_column(source, n) {
                        expr("cast_text", vec![read])
                    } else {
                        read
                    };
                    (n.clone(), read)
                })
                .collect();
            selected.push((keys[0].clone(), cast_integer(integer(at_index))));
            for (name, physical) in keys[1..].iter().zip(&capability.token_columns) {
                selected.push((name.clone(), cast_integer(r#ref(&alias, physical))));
            }
            let name = format!("{}source{index}", self.prefix);
            let table = Source::Relation(Arc::new(Relation {
                name: vec![source.namespace.clone(), source.name.clone()],
                alias,
            }));
            self.select(&name, Select::new(selected, Some(table)))?;
            let mut coordinates = vec![_int(
                A::Tuple(vec![tag("source"), A::Int(at_index)]),
                at_index,
                at_index,
            )];
            coordinates.extend((0..capability.token_columns.len()).map(|i| {
                _int(
                    A::Tuple(vec![
                        tag("source"),
                        A::Int(at_index),
                        tag("token"),
                        A::Int(i as i64),
                    ]),
                    i64::MIN,
                    i64::MAX,
                )
            }));
            self.inputs.insert(
                ptr(source),
                _Input::new(name, names.clone(), keys, coordinates, -at_index - 1),
            );
        }
        Ok(())
    }

    fn input_at(&self, key: usize) -> Result<&_Input, Raised> {
        _need(self.inputs.contains_key(&key), "DEPENDENCY_ORDER")?;
        Ok(&self.inputs[&key])
    }

    /// py: line 195
    fn input(&self, scan: &UnitScan<'_>) -> Result<&_Input, Raised> {
        let key = match scan {
            UnitScan::Select(SelectScan::SQLScan(scan)) => ptr(&scan.realization),
            UnitScan::Select(SelectScan::SQLNamedUse(scan)) => ptr(&scan.cte.body),
            UnitScan::Row(Scan::Source(scan)) => ptr(&scan.realization),
            UnitScan::Row(Scan::Named(scan)) => unit_key(&scan.body),
            UnitScan::Row(Scan::Stage(scan)) => ptr(&scan.body),
            UnitScan::Row(Scan::Join(scan)) => ptr(&scan.body),
            UnitScan::Row(Scan::Result(scan)) | &UnitScan::Result(scan) => ptr(&scan.body),
        };
        self.input_at(key)
    }

    /// py: line 205
    fn read_input(&self, read: &SQLBlockRead) -> Result<&_Input, Raised> {
        self.input_at(producer_key(&read.target.producer))
    }

    /// py: line 210
    /// A `[not] any(...)` conjunct reads its refined input, as the EXISTS of a semi or anti JOIN
    /// does; every other part is the original value.
    pub fn r#where(&self, value: &RowValue, alias: &str) -> Result<Arc<Expr>, Raised> {
        if let Some((read, negated)) = existence_test(value) {
            let predicate = (read.predicate.clone()).expect("existence_test reads a predicate");
            let test = self.exists(
                &self.read_input(&read)?.relation,
                &read.target.symbol.name,
                original_scalar(predicate, alias),
            );
            return Ok(if negated { not(test) } else { test });
        }
        if conjuncts(&self.arena, value).len() > 1
            && !existence_reads(&self.arena, value).is_empty()
        {
            let RowValue::SQLOperation(operation) = value else {
                unreachable!("several conjuncts come from an AND operation")
            };
            let operands = (operation.operands.iter())
                .map(|o| self.r#where(o, alias))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(expr("and", operands));
        }
        Ok(original_scalar(value.clone(), alias))
    }

    /// py: line 226
    pub fn rows(
        &mut self,
        unit: &OutputUnit,
        address: i64,
        terminal: &str,
        public: &[String],
    ) -> Result<Derived, Raised> {
        let (scan, named, alias) = match unit {
            OutputUnit::Select(select) => match &select.scan {
                SelectScan::SQLScan(scan) => (UnitScan::Select(&select.scan), false, &scan.symbol),
                SelectScan::SQLNamedUse(scan) => {
                    (UnitScan::Select(&select.scan), true, &scan.symbol)
                }
            },
            OutputUnit::Unit(Unit::Row(body)) => (
                UnitScan::Row(&body.scan),
                matches!(body.scan, Scan::Named(_)),
                body.scan.symbol(),
            ),
            OutputUnit::Unit(Unit::Result(body)) => {
                (UnitScan::Result(&body.scan), false, &body.scan.symbol)
            }
            OutputUnit::Unit(Unit::Values(_)) => {
                return Err(Raised::new(
                    "AttributeError",
                    "'ValuesBody' object has no attribute 'scan'",
                ));
            }
            OutputUnit::Unit(Unit::Join(_) | Unit::Set(_)) => unreachable!("own rules"),
        };
        let source = self.input(&scan)?.clone();
        let alias = alias.name.as_str();
        let mut keys = Self::reads(alias, &source.keys);
        let mut coordinates = source.coordinates.clone();
        if named {
            keys.insert(0, cast_integer(integer(address)));
            coordinates = std::iter::once(_int(at(address, &[tag("use")]), address, address))
                .chain(_shift(&coordinates, 1, &[]))
                .collect();
        }
        let mut orders = Self::reads(alias, &source.order_names);
        let (mut order_types, mut directions) =
            (source.order_coordinates.clone(), source.directions.clone());
        let (predicate, window, grouping) = match unit {
            OutputUnit::Unit(Unit::Row(body)) => (
                body.predicate.as_ref(),
                body.window.is_some(),
                body.aggregation.as_ref(),
            ),
            _ => (None, false, None),
        };
        let mut dependencies = vec![source.dependency];
        let mut filter = None;
        if let Some(predicate) = predicate {
            for read in existence_reads(&self.arena, &predicate.value) {
                dependencies.push(self.read_input(&read)?.dependency);
            }
            filter = Some(self.r#where(&predicate.value, alias)?);
        }
        let mut relation_name = source.relation.clone();
        if window && let Some(condition) = filter.take() {
            relation_name = format!("{terminal}filtered");
            let names = [&source.fields[..], &source.keys, &source.order_names].concat();
            let mut select = Select::new(
                names.iter().map(|n| (n.clone(), r#ref(alias, n))).collect(),
                Some(relation(&source.relation, alias)),
            );
            select.r#where = Some(condition);
            self.select(&relation_name, select)?;
        }
        let mut groups = Vec::new();
        let (mut rule, mut capacity) = ("projection", "structural_keys");
        if let Some(grouping) = grouping {
            rule = if grouping.keys.is_empty() {
                "global"
            } else {
                "grouped"
            };
            let reads: Vec<&Arc<StageColumn>> = (grouping.keys.iter())
                .map(|k| match k {
                    StageKey::Key(c) => &c.read,
                    StageKey::Group(c) => &c.read,
                })
                .collect();
            groups = reads.iter().map(|read| r#ref(alias, &read.name)).collect();
            keys = std::iter::once(cast_integer(integer(0)))
                .chain(groups.iter().cloned())
                .collect();
            coordinates = vec![_int(at(address, &[tag("group")]), 0, 0)];
            for (i, read) in reads.iter().enumerate() {
                coordinates.push(_scalar(
                    at(address, &[tag("group"), A::Int(i as i64)]),
                    &read.realization,
                )?);
            }
            (orders, order_types, directions) = Default::default();
        }
        let mut limit = None;
        if let OutputUnit::Unit(Unit::Result(body)) = unit {
            rule = "result";
            let read_of = |c: &ResultCol| match c {
                ResultCol::ResultColumn(c) => c.read.clone(),
                ResultCol::ResultGroupColumn(c) => c.read.clone(),
            };
            if body.distinct.is_some() {
                relation_name = format!("{terminal}quotient");
                let names: Vec<String> = body
                    .columns
                    .iter()
                    .map(|c| read_of(c).name.clone())
                    .collect();
                let mut select = Select::new(
                    names.iter().map(|n| (n.clone(), r#ref(alias, n))).collect(),
                    Some(relation(&source.relation, alias)),
                );
                select.make_distinct(misread_distinct(&self.arena, self.family, body));
                self.select(&relation_name, select)?;
                keys = std::iter::once(cast_integer(integer(0)))
                    .chain(Self::reads(alias, &names))
                    .collect();
                coordinates = vec![_int(at(address, &[tag("class")]), 0, 0)];
                for (i, c) in body.columns.iter().enumerate() {
                    let realization = match c {
                        ResultCol::ResultColumn(c) => &c.column.realization,
                        ResultCol::ResultGroupColumn(c) => &c.column.realization,
                    };
                    coordinates.push(_scalar(
                        at(address, &[tag("class"), A::Int(i as i64)]),
                        realization,
                    )?);
                }
                (orders, order_types, directions) = Default::default();
            }
            if let Some(ordering) = &body.order {
                orders = ordering
                    .items
                    .iter()
                    .map(|item| r#ref(alias, &item.read.name))
                    .collect();
                order_types = Vec::new();
                for (i, item) in ordering.items.iter().enumerate() {
                    order_types.push(_scalar(
                        at(address, &[tag("order"), A::Int(i as i64)]),
                        &item.read.realization,
                    )?);
                }
                directions = ordering
                    .items
                    .iter()
                    .map(|item| item.direction.clone())
                    .collect();
            }
            limit = (body.limit.as_ref())
                .map(|l| {
                    (l.count().map(IntOrExpr::Int))
                        .ok_or_else(|| Raised::value_error("REFINEMENT_LIMIT"))
                })
                .transpose()?;
        }
        let name_at = |i: usize| {
            public
                .get(i)
                .cloned()
                .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
        };
        let mut selected = Vec::new();
        match unit {
            OutputUnit::Select(select) => {
                for (i, original) in select.columns.iter().enumerate() {
                    let value = match original {
                        SelectCol::SQLLiteralColumn(c) if c.value.is_some() => {
                            original_scalar(constant(c.value.as_ref().expect("checked")), alias)
                        }
                        SelectCol::SQLLiteralColumn(c) => r#ref(alias, &c.symbol.name),
                        SelectCol::SQLColumn(c) => r#ref(alias, &c.symbol.name),
                    };
                    selected.push((name_at(i)?, value));
                }
            }
            OutputUnit::Unit(Unit::Row(body)) => {
                let misread = misread_extremes(&self.arena, self.family, body);
                for (i, original) in body.columns.iter().enumerate() {
                    let value = match original {
                        RowColumn::AggregateValue(c) => {
                            original_aggregate(c.clone(), alias, misread.contains(c))
                        }
                        RowColumn::Window(c) => {
                            let value = self.window(
                                c,
                                &relation_name,
                                alias,
                                &source.keys,
                                &format!("{terminal}w{i}"),
                                misread_rows(
                                    &self.arena,
                                    self.family,
                                    &body.scan,
                                    body.predicate.as_deref(),
                                ),
                            )?;
                            (rule, capacity) = (
                                "window",
                                "original_native_call_range_structural_frame_endpoints",
                            );
                            value
                        }
                        RowColumn::Carry(c) => r#ref(alias, &c.read.name),
                        RowColumn::AggregateKey(c) => r#ref(alias, &c.read.name),
                        RowColumn::AggregateProjection(c) => r#ref(alias, &c.read.name),
                        RowColumn::WindowProjection(c) => r#ref(alias, &c.read.name),
                        RowColumn::ResultGroup(c) => r#ref(alias, &c.read.name),
                        RowColumn::Value(c) => original_scalar(c.value.clone(), alias),
                        RowColumn::Collect(_) => {
                            return Err(Raised::value_error("REFINEMENT_ORIGINAL_COLUMN"));
                        }
                    };
                    selected.push((name_at(i)?, value));
                }
            }
            OutputUnit::Unit(Unit::Result(body)) => {
                for (i, original) in body.columns.iter().enumerate() {
                    let read = match original {
                        ResultCol::ResultColumn(c) => &c.read,
                        ResultCol::ResultGroupColumn(c) => &c.read,
                    };
                    selected.push((name_at(i)?, r#ref(alias, &read.name)));
                }
            }
            OutputUnit::Unit(_) => unreachable!("matched above"),
        }
        let (key_names, order_names) = (self.names("k", keys.len()), self.names("o", orders.len()));
        selected.extend(zipped(&key_names, &keys)?);
        selected.extend(zipped(&order_names, &orders)?);
        let mut select = Select::new(selected, Some(relation(&relation_name, alias)));
        if matches!(unit, OutputUnit::Unit(Unit::Result(_))) {
            strict(orders.len(), directions.len())?;
            select.orders = (orders.iter().zip(&directions))
                .map(|(v, d)| order(v.clone(), d))
                .chain(keys.iter().map(|v| order(v.clone(), "asc")))
                .collect();
            select.limit = limit;
        }
        select.r#where = filter;
        select.groups = groups;
        self.select(terminal, select)?;
        let mut result = _Input::new(
            terminal.to_owned(),
            public.to_vec(),
            key_names,
            coordinates,
            address,
        );
        (
            result.order_names,
            result.order_coordinates,
            result.directions,
        ) = (order_names, order_types, directions);
        Ok((rule.to_owned(), dependencies, result, capacity.to_owned()))
    }

    /// py: line 358
    pub fn joins(
        &mut self,
        unit: &JoinBody,
        address: i64,
        terminal: &str,
        public: &[String],
    ) -> Result<Derived, Raised> {
        let (left, right) = (&unit.inputs.0, &unit.inputs.1);
        let mut left_input = self
            .inputs
            .get(&producer_key(&left.producer))
            .ok_or_else(key_error)?
            .clone();
        let mut right_input = self
            .inputs
            .get(&producer_key(&right.producer))
            .ok_or_else(key_error)?
            .clone();
        let (a, b) = (left.symbol.name.as_str(), right.symbol.name.as_str());
        let kind = unit.kind().value();
        if self.family == "mysql" && ["left", "right"].contains(&kind) {
            let side = usize::from(kind == "left");
            let nullable = if side == 1 { &right_input } else { &left_input };
            _need(!nullable.keys.is_empty(), "NULLABLE_INPUT_IDENTITY")?;
            let names = [&nullable.fields[..], &nullable.order_names, &nullable.keys].concat();
            let name = format!("{terminal}nullable{side}");
            let mut select = Select::new(
                names.iter().map(|n| (n.clone(), r#ref("s", n))).collect(),
                Some(relation(&nullable.relation, "s")),
            );
            select.distinct = true;
            self.select(&name, select)?;
            if side == 1 {
                right_input.relation = name;
            } else {
                left_input.relation = name;
            }
        }
        let mut predicates = Vec::new();
        for e in &unit.equalities {
            predicates.push(expr(
                "=",
                vec![
                    r#ref(scope_name(e.left_scope.as_ref())?, &e.left.name),
                    r#ref(scope_name(e.right_scope.as_ref())?, &e.right.name),
                ],
            ));
        }
        predicates.extend(unit.predicate.clone().map(|p| original_scalar(p, "")));
        let condition = conjunction(predicates);
        strict(public.len(), unit.columns.len())?;
        let mut selected = Vec::new();
        for (n, c) in public.iter().zip(&unit.columns) {
            let (scope, read) = match c {
                JoinOutput::Column(c) => (c.scope.as_ref(), &c.read),
                JoinOutput::Group(c) => (c.scope(), &c.read),
                JoinOutput::Withheld(_) => {
                    return Err(Raised::new(
                        "AttributeError",
                        "'WithheldPort' object has no attribute 'scope'",
                    ));
                }
            };
            selected.push((n.clone(), r#ref(scope_name(scope)?, &read.name)));
        }
        let (source, r#where, coordinates, keys);
        if let Some(membership) = unit.membership {
            source = relation(&left_input.relation, a);
            let test = self.exists(&right_input.relation, b, condition);
            r#where = Some(if membership == "not_exists" {
                not(test)
            } else {
                test
            });
            coordinates = left_input.coordinates.clone();
            keys = Self::reads(a, &left_input.keys);
        } else {
            let native = kind.to_uppercase();
            _need(
                ["INNER", "CROSS", "LEFT", "RIGHT", "FULL"].contains(&native.as_str()),
                "JOIN_KIND",
            )?;
            source = join(
                relation(&left_input.relation, a),
                relation(&right_input.relation, b),
                &native,
                condition,
            );
            r#where = None;
            let (mut found, mut exprs): (Vec<Arc<Coordinate>>, Vec<Arc<Expr>>) =
                (Vec::new(), Vec::new());
            for (side, inp, alias) in [(0, &left_input, a), (1, &right_input, b)] {
                let presence = found.len() as i64;
                found.push(_int(at(address, &[tag("presence"), A::Int(side)]), 0, 1));
                found.extend(_shift(&inp.coordinates, presence + 1, &[(presence, 1)]));
                let first = inp
                    .keys
                    .first()
                    .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
                exprs.push(cast_integer(expr(
                    "case",
                    vec![
                        expr("is_null", vec![r#ref(alias, first)]),
                        integer(0),
                        integer(1),
                    ],
                )));
                exprs.extend(Self::reads(alias, &inp.keys));
            }
            (coordinates, keys) = (found, exprs);
        }
        let key_names = self.names("k", keys.len());
        selected.extend(zipped(&key_names, &keys)?);
        let mut select = Select::new(selected, Some(source));
        select.r#where = r#where;
        self.select(terminal, select)?;
        Ok((
            format!("join_{kind}"),
            vec![left_input.dependency, right_input.dependency],
            _Input::new(
                terminal.to_owned(),
                public.to_vec(),
                key_names,
                coordinates,
                address,
            ),
            "structural_keys".to_owned(),
        ))
    }

    /// py: line 453
    pub fn exists(&self, relation_name: &str, alias: &str, predicate: Arc<Expr>) -> Arc<Expr> {
        let mut select = Select::new(
            vec![(format!("{}one", self.prefix), integer(1))],
            Some(relation(relation_name, alias)),
        );
        select.r#where = Some(predicate);
        Expr::new(
            "exists",
            vec![Arg::Query(SelectOrSetQuery::Select(Arc::new(select)))],
        )
    }

    /// The frame of a value window: `(unit, start, end, exclusion)`.
    fn frame(&self, original: &WindowColumn) -> Result<Frame, Raised> {
        let a = match self.fields {
            ArtifactFields::Project(a) => a,
            ArtifactFields::Compiled(c) => return compiled_frame(c, original),
        };
        let window = original.window.project();
        let plan = a.request.plan()?;
        let policies: Vec<_> = (plan.window_policies.iter())
            .filter(|p| Arc::ptr_eq(&p.window, &window.r#ref))
            .collect();
        _need(policies.len() == 1, "WINDOW_POLICY")?;
        let resolved = match &policies[0].specification.frame {
            ValidatedFrame::ValidatedFrame(frame) => &frame.resolved,
            ValidatedFrame::ValidatedFrameNotApplicable(frame) => &frame.resolved,
        };
        let mut frame: Frame = (
            "range".to_owned(),
            ("unbounded_preceding".to_owned(), None),
            ("current_row".to_owned(), None),
            None,
        );
        if let Some(unit) = resolved.unit {
            let mut bounds = [resolved.start, resolved.end].into_iter().map(|bound| {
                // Python's AttributeError on a missing bound; a validated frame has both.
                let bound = self
                    .arena
                    .get(bound.expect("a frame with a unit has both bounds"));
                // `getattr(bound.offset, "value", None)`: only a literal offset has a value.
                let offset = match bound.offset {
                    Some(AstExpr::LiteralExpr(id)) => Some((&self.arena.get(id).value).into()),
                    _ => None,
                };
                (bound.kind.value().to_owned(), offset)
            });
            let (start, end) = (bounds.next().expect("start"), bounds.next().expect("end"));
            frame = (
                unit.value().to_owned(),
                start,
                end,
                resolved.exclusion.map(|e| e.value().to_owned()),
            );
        }
        Ok(frame)
    }

    /// py: line 465
    pub fn window(
        &mut self,
        original: &Arc<WindowColumn>,
        relation_name: &str,
        outer: &str,
        keys: &[String],
        stem: &str,
        misread: bool,
    ) -> Result<Arc<Expr>, Raised> {
        let specification = &original.specification;
        let partitions: Vec<String> = specification
            .partitions
            .iter()
            .map(|(_, read)| read.name.clone())
            .collect();
        let peer_names: Vec<String> = specification
            .orders
            .iter()
            .map(|o| o.read.name.clone())
            .collect();
        let peer_directions: Vec<String> = specification
            .orders
            .iter()
            .map(|o| o.direction.clone())
            .collect();
        let ordered = |alias: &str, chosen: bool| -> Vec<Arc<Order>> {
            let mut names = peer_names.clone();
            let mut directions = peer_directions.clone();
            if chosen {
                names.extend(keys.iter().cloned());
                directions.extend(keys.iter().map(|_| "asc".to_owned()));
            }
            names
                .iter()
                .zip(&directions)
                .map(|(n, d)| order(r#ref(alias, n), d))
                .collect()
        };
        let function = original.function.as_str();
        if CHOICE.contains(&function) || PEERS.contains(&function) {
            let choice = CHOICE.contains(&function);
            return Ok(Expr::new(
                "window",
                vec![
                    Arg::Window(original.clone()),
                    Arg::Str(outer.to_owned()),
                    Arg::Exprs(Self::reads(outer, &partitions)),
                    Arg::Orders(ordered(outer, choice)),
                    Arg::Bool(false),
                ],
            ));
        }
        _need(
            ["first_value", "last_value", "nth_value"].contains(&function),
            "WINDOW_FUNCTION",
        )?;
        let (unit, start, end, exclusion) = self.frame(original)?;
        let (member, candidate) = (format!("{stem}member"), format!("{stem}endpoint"));
        let mut endpoint_relation = relation_name.to_owned();
        if unit == "groups" {
            endpoint_relation = format!("{stem}peers");
            let mut names: Vec<String> = Vec::new();
            for name in partitions.iter().chain(&peer_names) {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
            _need(!names.is_empty(), "GROUPS_ORDER")?;
            let mut select = Select::new(
                names
                    .iter()
                    .map(|n| (n.clone(), r#ref(&candidate, n)))
                    .collect(),
                Some(relation(relation_name, &candidate)),
            );
            select.make_distinct(misread);
            self.select(&endpoint_relation, select)?;
        }
        let rows = unit == "rows";
        let mut names = peer_names.clone();
        let mut directions = peer_directions.clone();
        if rows {
            names.extend(keys.iter().cloned());
            directions.extend(keys.iter().map(|_| "asc".to_owned()));
        }
        let family = self.family;
        let inclusive = |lower: &[Arc<Expr>], upper: &[Arc<Expr>]| -> Result<Arc<Expr>, Raised> {
            if names.is_empty() {
                return Ok(conjunction([]));
            }
            Ok(disjunction(vec![
                before(upper, lower, &directions, family).map_err(order_error)?,
                equality(lower, upper).map_err(order_error)?,
            ]))
        };
        let boundary = |(kind, distance): &(String, Option<PyValue>),
                        is_start: bool|
         -> Result<Arc<Expr>, Raised> {
            if kind == "unbounded_preceding" || kind == "unbounded_following" {
                return Ok(conjunction([]));
            }
            // `distance == 0` (Python's `False == 0.0 == 0`).
            let zero = matches!(distance, Some(PyValue::Bool(false)))
                || matches!(distance, Some(PyValue::Float(f)) if *f == 0.0)
                || matches!(distance, Some(PyValue::Int(i)) if i.decimal_unlimited() == "0");
            if kind == "current_row" || zero {
                let (m, x) = (Self::reads(&member, &names), Self::reads(outer, &names));
                return if is_start {
                    inclusive(&m, &x)
                } else {
                    inclusive(&x, &m)
                };
            }
            let distance = match distance {
                Some(PyValue::Int(i)) => {
                    i.decimal_unlimited().parse::<i64>().ok().filter(|n| *n > 0)
                }
                _ => None,
            };
            let (true, Some(distance)) = (
                kind == "offset_preceding" || kind == "offset_following",
                distance,
            ) else {
                return Err(Raised::value_error("REFINEMENT_FRAME_CAPACITY"));
            };
            let preceding = kind == "offset_preceding";
            if unit == "range" {
                _need(peer_names.len() == 1, "RANGE_KEY")?;
                let ascending = peer_directions[0] == "asc";
                let threshold = expr(
                    if preceding != ascending { "+" } else { "-" },
                    vec![
                        cast_integer(r#ref(outer, &peer_names[0])),
                        integer(distance),
                    ],
                );
                return Ok(expr(
                    if is_start == ascending { ">=" } else { "<=" },
                    vec![r#ref(&member, &peer_names[0]), threshold],
                ));
            }
            let near = Self::reads(&candidate, &names);
            let anchor = Self::reads(outer, &names);
            let side = if preceding {
                before(&near, &anchor, &directions, family)
            } else {
                before(&anchor, &near, &directions, family)
            }
            .map_err(order_error)?;
            let eligible = conjunction([
                equality(
                    &Self::reads(&candidate, &partitions),
                    &Self::reads(outer, &partitions),
                )
                .map_err(order_error)?,
                side,
            ]);
            let native_order: Vec<Arc<Order>> = (near.iter().zip(&directions))
                .map(|(v, d)| {
                    let d = if !preceding {
                        d.as_str()
                    } else if d == "asc" {
                        "desc"
                    } else {
                        "asc"
                    };
                    order(v.clone(), d)
                })
                .collect();
            let endpoint = |value: Arc<Expr>| {
                let mut select = Select::new(
                    vec![(format!("{stem}value"), value)],
                    Some(relation(&endpoint_relation, &candidate)),
                );
                select.r#where = Some(eligible.clone());
                select.orders = native_order.clone();
                select.limit = Some(IntOrExpr::Int(1));
                select.offset = IntOrExpr::Int(distance - 1);
                Arg::Query(SelectOrSetQuery::Select(Arc::new(select)))
            };
            let exists = expr(
                "is_not_null",
                vec![Expr::new("scalar_query", vec![endpoint(integer(1))])],
            );
            let point: Vec<Arc<Expr>> = near
                .iter()
                .map(|v| Expr::new("scalar_query", vec![endpoint(v.clone())]))
                .collect();
            let row = Self::reads(&member, &names);
            let inside = if is_start {
                inclusive(&row, &point)?
            } else {
                inclusive(&point, &row)?
            };
            // A missing lower predecessor means before-start; a missing upper predecessor means
            // an empty prefix. Following has the dual law.
            Ok(if is_start == preceding {
                disjunction(vec![not(exists), inside])
            } else {
                conjunction([exists, inside])
            })
        };
        let mut predicate = conjunction([
            equality(
                &Self::reads(&member, &partitions),
                &Self::reads(outer, &partitions),
            )
            .map_err(order_error)?,
            boundary(&start, true)?,
            boundary(&end, false)?,
        ]);
        let same_peer = equality(
            &Self::reads(&member, &peer_names),
            &Self::reads(outer, &peer_names),
        )
        .map_err(order_error)?;
        let same_row = equality(&Self::reads(&member, keys), &Self::reads(outer, keys))
            .map_err(order_error)?;
        match exclusion.as_deref() {
            Some("current_row") => predicate = conjunction([predicate, not(same_row)]),
            Some("group") => predicate = conjunction([predicate, not(same_peer)]),
            Some("ties") => {
                predicate = conjunction([predicate, disjunction(vec![not(same_peer), same_row])])
            }
            None | Some("no_others") => {}
            Some(_) => return Err(Raised::value_error("REFINEMENT_EXCLUSION")),
        }
        let function = Expr::new(
            "window",
            vec![
                Arg::Window(original.clone()),
                Arg::Str(member.clone()),
                Arg::Exprs(Vec::new()),
                Arg::Orders(ordered(&member, true)),
                Arg::Bool(true),
            ],
        );
        let mut select = Select::new(
            vec![(format!("{stem}value"), function)],
            Some(relation(relation_name, &member)),
        );
        select.r#where = Some(predicate);
        select.orders = ordered(&member, true);
        select.limit = Some(IntOrExpr::Int(1));
        Ok(Expr::new(
            "scalar_query",
            vec![Arg::Query(SelectOrSetQuery::Select(Arc::new(select)))],
        ))
    }

    /// py: line 687
    pub fn paired_copies(
        &mut self,
        left: &_Input,
        right: &_Input,
        public: &[String],
        operation: &str,
        stem: &str,
        misread: bool,
    ) -> Result<_Input, Raised> {
        let (a, b, between, p) = (
            format!("{stem}a"),
            format!("{stem}b"),
            format!("{stem}m"),
            format!("{stem}p"),
        );
        let family = self.family;
        let before_of = |l: &[Arc<Expr>], r: &[Arc<Expr>]| {
            let directions = vec!["asc"; l.len()];
            before(l, r, &directions, family).map_err(order_error)
        };
        let equal = |l: &[Arc<Expr>], r: &[Arc<Expr>]| equality(l, r).map_err(order_error);
        let mut successor_names = Vec::new();
        for (side, inp) in [left, right].into_iter().enumerate() {
            let (now, later, middle) = (
                Self::reads(&a, &inp.keys),
                Self::reads(&b, &inp.keys),
                Self::reads(&between, &inp.keys),
            );
            let predicate = not(self.exists(
                &inp.relation,
                &between,
                conjunction([
                    equal(&Self::reads(&a, public), &Self::reads(&between, public))?,
                    before_of(&now, &middle)?,
                    before_of(&middle, &later)?,
                ]),
            ));
            let source = join(
                relation(&inp.relation, &a),
                relation(&inp.relation, &b),
                "INNER",
                conjunction([
                    equal(&Self::reads(&a, public), &Self::reads(&b, public))?,
                    before_of(&now, &later)?,
                ]),
            );
            let successor = format!("{stem}successor{side}");
            let mut columns = zipped(&self.names("c", now.len()), &now)?;
            columns.extend(zipped(&self.names("n", now.len()), &later)?);
            let mut select = Select::new(columns, Some(source));
            select.r#where = Some(predicate);
            self.select(&successor, select)?;
            successor_names.push(successor);
        }
        let (lnames, rnames) = (
            self.names("l", left.keys.len()),
            self.names("r", right.keys.len()),
        );
        let mut initial = equal(&Self::reads(&a, public), &Self::reads(&b, public))?;
        for (inp, alias) in [(left, &a), (right, &b)] {
            let first = not(self.exists(
                &inp.relation,
                &between,
                conjunction([
                    equal(&Self::reads(&between, public), &Self::reads(alias, public))?,
                    before_of(
                        &Self::reads(&between, &inp.keys),
                        &Self::reads(alias, &inp.keys),
                    )?,
                ]),
            ));
            initial = conjunction([initial, first]);
        }
        let pair_names = [&lnames[..], &rnames].concat();
        let anchor = Select::new(
            zipped(
                &pair_names,
                &[Self::reads(&a, &left.keys), Self::reads(&b, &right.keys)].concat(),
            )?,
            Some(join(
                relation(&left.relation, &a),
                relation(&right.relation, &b),
                "INNER",
                initial,
            )),
        );
        let name = format!("{stem}pairs");
        let source = join(
            relation(&name, &p),
            relation(&successor_names[0], &a),
            "INNER",
            equal(
                &Self::reads(&p, &lnames),
                &Self::reads(&a, &self.names("c", lnames.len())),
            )?,
        );
        let source = join(
            source,
            relation(&successor_names[1], &b),
            "INNER",
            equal(
                &Self::reads(&p, &rnames),
                &Self::reads(&b, &self.names("c", rnames.len())),
            )?,
        );
        let next_pair = Select::new(
            zipped(
                &pair_names,
                &[
                    Self::reads(&a, &self.names("n", lnames.len())),
                    Self::reads(&b, &self.names("n", rnames.len())),
                ]
                .concat(),
            )?,
            Some(source),
        );
        self.cte(
            &name,
            pair_names.clone(),
            SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
                left: SelectOrSetQuery::Select(Arc::new(anchor)),
                right: SelectOrSetQuery::Select(Arc::new(next_pair)),
                kind: "UNION".to_owned(),
                quantifier: "ALL".to_owned(),
            })),
        )?;
        let quotient = format!("{stem}classes");
        let mut select = Select::new(
            zipped(public, &Self::reads(&a, public))?,
            Some(relation(&left.relation, &a)),
        );
        select.make_distinct(misread);
        self.select(&quotient, select)?;
        let matched = self.exists(
            &name,
            &p,
            equal(&Self::reads(&p, &lnames), &Self::reads(&a, &left.keys))?,
        );
        let r#where = if operation == "INTERSECT" {
            matched
        } else {
            not(matched)
        };
        let source = join(
            relation(&left.relation, &a),
            relation(&quotient, &b),
            "INNER",
            equal(&Self::reads(&a, public), &Self::reads(&b, public))?,
        );
        let mut columns = zipped(public, &Self::reads(&b, public))?;
        columns.extend(zipped(&left.keys, &Self::reads(&a, &left.keys))?);
        let mut select = Select::new(columns, Some(source));
        select.r#where = Some(r#where);
        self.select(stem, select)?;
        Ok(_Input::new(
            stem.to_owned(),
            public.to_vec(),
            left.keys.clone(),
            left.coordinates.clone(),
            -1,
        ))
    }

    /// py: line 826
    pub fn sets(
        &mut self,
        unit: &SetBody,
        address: i64,
        terminal: &str,
        public: &[String],
    ) -> Result<Derived, Raised> {
        let mut operands = Vec::new();
        for (i, operand) in unit.operands.iter().enumerate() {
            let key = producer_key(&operand.producer);
            _need(self.inputs.contains_key(&key), "SET_DEPENDENCY")?;
            let inp = self.inputs[&key].clone();
            let alias = operand.symbol.name.as_str();
            let name = format!("{terminal}operand{i}");
            strict(public.len(), operand.columns.len())?;
            let mut columns: Vec<(String, Arc<Expr>)> = (public.iter().zip(&operand.columns))
                .map(|(n, c)| (n.clone(), r#ref(alias, &c.name)))
                .collect();
            columns.extend(zipped(&inp.keys, &Self::reads(alias, &inp.keys))?);
            self.select(
                &name,
                Select::new(columns, Some(relation(&inp.relation, alias))),
            )?;
            operands.push(_Input {
                relation: name,
                fields: public.to_vec(),
                ..inp
            });
        }
        let dependencies = operands.iter().map(|inp| inp.dependency).collect();
        let (operation, quantifier) = (
            unit.kind.value().to_uppercase(),
            unit.quantifier.value().to_uppercase(),
        );
        let mut capacity = "structural_keys";
        let (coordinates, key_names);
        if (operation.as_str(), quantifier.as_str()) == ("UNION", "ALL") {
            let mut found = vec![_int(
                at(address, &[tag("branch")]),
                0,
                operands.len() as i64 - 1,
            )];
            for (branch, inp) in operands.iter().enumerate() {
                let offset = found.len() as i64;
                found.extend(_shift(&inp.coordinates, offset, &[(0, branch as i64)]));
            }
            key_names = self.names("k", found.len());
            coordinates = found;
            let mut fold: Option<SelectOrSetQuery> = None;
            for (branch, inp) in operands.iter().enumerate() {
                let alias = format!("{terminal}union");
                let mut keys = vec![cast_integer(integer(branch as i64))];
                for (other, part) in operands.iter().enumerate() {
                    if other == branch {
                        keys.extend(Self::reads(&alias, &part.keys));
                    } else {
                        let absent =
                            |key: &Arc<Coordinate>| absent_key(self.family, operands.len(), key);
                        keys.extend(part.coordinates.iter().map(absent));
                    }
                }
                let mut columns = zipped(public, &Self::reads(&alias, public))?;
                columns.extend(zipped(&key_names, &keys)?);
                let term = SelectOrSetQuery::Select(Arc::new(Select::new(
                    columns,
                    Some(relation(&inp.relation, &alias)),
                )));
                fold = Some(match fold {
                    None => term,
                    Some(left) => SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
                        left,
                        right: term,
                        kind: "UNION".to_owned(),
                        quantifier: "ALL".to_owned(),
                    })),
                });
            }
            let fold = fold.ok_or_else(|| Raised::new("IndexError", "list index out of range"))?;
            self.cte(terminal, [public, &key_names[..]].concat(), fold)?;
        } else if quantifier == "DISTINCT" {
            // MySQL reads a NULL as 0 or '' where another operand's column is NOT NULL, and
            // a second reader of such a quotient sees the rows it removed. A key lookup in the
            // table of a UNION DISTINCT finds no NULL: one that may hold one is a UNION ALL.
            let removing = self.family == "mysql" && operation != "UNION";
            let may_be_null = |position: usize| {
                unit.operands.iter().any(|o| {
                    (o.columns.get(position).and_then(|c| c.realization.as_ref()))
                        .is_none_or(|r| r.nullable != BoolOrStr::Bool(false))
                })
            };
            let unique = self.family == "mysql"
                && operation == "UNION"
                && (0..public.len()).any(may_be_null);
            let mut reads = Self::reads("s", public);
            for (position, read) in reads.iter_mut().enumerate() {
                if removing && may_be_null(position) {
                    let (always, null) = (expr("and", Vec::new()), expr("null", Vec::new()));
                    *read = expr("case", vec![always, read.clone(), null]);
                }
            }
            let mut fold: Option<SelectOrSetQuery> = None;
            for inp in &operands {
                let term = SelectOrSetQuery::Select(Arc::new(Select::new(
                    zipped(public, &reads)?,
                    Some(relation(&inp.relation, "s")),
                )));
                fold = Some(match fold {
                    None => term,
                    Some(left) => SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
                        left,
                        right: term,
                        kind: operation.clone(),
                        quantifier: if unique { "ALL" } else { "DISTINCT" }.to_owned(),
                    })),
                });
            }
            let fold = fold.ok_or_else(|| Raised::new("IndexError", "list index out of range"))?;
            let name = format!("{terminal}quotient");
            self.cte(&name, public.to_vec(), fold)?;
            let mut found = vec![_int(at(address, &[tag("class")]), 0, 0)];
            for (i, c) in unit.columns.iter().enumerate() {
                found.push(_scalar(
                    at(address, &[tag("class"), A::Int(i as i64)]),
                    &Some(c.realization.clone()),
                )?);
            }
            key_names = self.names("k", found.len());
            coordinates = found;
            let keys: Vec<Arc<Expr>> = std::iter::once(cast_integer(integer(0)))
                .chain(Self::reads("s", public))
                .collect();
            let mut columns = zipped(public, &Self::reads("s", public))?;
            columns.extend(zipped(&key_names, &keys)?);
            let mut select = Select::new(columns, Some(relation(&name, "s")));
            select.distinct = removing || unique;
            self.select(terminal, select)?;
        } else {
            _need(
                ["INTERSECT", "EXCEPT"].contains(&operation.as_str()) && quantifier == "ALL",
                "SET_FORM",
            )?;
            self.recursive = true;
            capacity = "structural_successor_pairing_native_resource_terminal";
            let mut accumulated = operands
                .first()
                .ok_or_else(|| Raised::new("IndexError", "list index out of range"))?
                .clone();
            for (i, operand) in operands[1..].iter().enumerate() {
                accumulated = self.paired_copies(
                    &accumulated,
                    operand,
                    public,
                    &operation,
                    &format!("{terminal}fold{i}"),
                    // The steps before make every later left side a JOIN.
                    i == 0 && misread_operand(&self.arena, self.family, &unit.operands[0].producer),
                )?;
            }
            coordinates = accumulated.coordinates.clone();
            key_names = accumulated.keys.clone();
            let names = [public, &key_names[..]].concat();
            self.select(
                terminal,
                Select::new(
                    names.iter().map(|n| (n.clone(), r#ref("s", n))).collect(),
                    Some(relation(&accumulated.relation, "s")),
                ),
            )?;
        }
        Ok((
            format!("set_{}_{}", unit.kind.value(), unit.quantifier.value()),
            dependencies,
            _Input::new(
                terminal.to_owned(),
                public.to_vec(),
                key_names,
                coordinates,
                address,
            ),
            capacity.to_owned(),
        ))
    }

    /// py: line 923
    pub fn run(&mut self) -> Result<(), Raised> {
        self.sources()?;
        let (output, value) = (self.output, self.value);
        _need(value.units.len() == output.units.len(), "UNIT_DENOMINATOR")?;
        for (address, (original, supplied)) in output.units.iter().zip(&value.units).enumerate() {
            let address = address as i64;
            _need(
                supplied.original.same(original) && supplied.address == address,
                "UNIT_IDENTITY",
            )?;
            let first = self.cursor;
            let terminal = format!("{}unit{address}", self.prefix);
            let mut public: Vec<String> =
                match (self.select_names.get(&output_key(original)), original) {
                    (Some(names), _) => names.clone(),
                    (None, OutputUnit::Unit(unit)) => {
                        unit.cte_columns().iter().map(|s| s.name.clone()).collect()
                    }
                    (None, OutputUnit::Select(_)) => Vec::new(),
                };
            if public.is_empty() {
                public = (output_columns(original).iter())
                    .map(|c| label_of(c).map(str::to_owned).map_err(results_raised))
                    .collect::<Result<_, _>>()?;
            }
            if self.family == "mysql"
                && public
                    .iter()
                    .map(|n| casefold(n))
                    .collect::<HashSet<_>>()
                    .len()
                    != public.len()
            {
                public = self.names("v", public.len());
            }
            let (rule, dependencies, result, capacity) = match original {
                OutputUnit::Unit(Unit::Set(body)) => {
                    self.sets(body, address, &terminal, &public)?
                }
                OutputUnit::Unit(Unit::Join(body)) => {
                    self.joins(body, address, &terminal, &public)?
                }
                _ => self.rows(original, address, &terminal, &public)?,
            };
            let facts = supplied.rule == rule
                && supplied.dependencies == dependencies
                && supplied.terminal == terminal
                && supplied.public_names == public
                && supplied.key_names == result.keys
                && supplied.coordinates == result.coordinates
                && supplied.order_names == result.order_names
                && supplied.order_coordinates == result.order_coordinates
                && supplied.directions == result.directions
                && supplied.capacity == capacity;
            _need(facts, "FACT_CORRESPONDENCE")?;
            let expected = &self.actual[first..self.cursor];
            _need(
                supplied.ctes.len() == expected.len()
                    && supplied
                        .ctes
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| Arc::ptr_eq(a, b)),
                "UNIT_NATIVE_INVENTORY",
            )?;
            self.inputs.insert(output_key(original), result);
        }
        _need(self.cursor == self.actual.len(), "EXTRA_NATIVE_UNIT")?;
        let last = value
            .units
            .last()
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        let alias = format!("{}result", self.prefix);
        strict(output.columns.len(), last.public_names.len())?;
        let mut columns: Vec<(String, Arc<Expr>)> = (output.columns.iter().zip(&last.public_names))
            .map(|(c, n)| (column_label(c).to_owned(), r#ref(&alias, n)))
            .collect();
        let tail = [&last.order_names[..], &last.key_names].concat();
        columns.extend(tail.iter().map(|n| (n.clone(), r#ref(&alias, n))));
        let directions: Vec<String> = (last.directions.iter().cloned())
            .chain(last.key_names.iter().map(|_| "asc".to_owned()))
            .collect();
        strict(tail.len(), directions.len())?;
        let mut query = Select::new(columns, Some(relation(&last.terminal, &alias)));
        query.orders = tail
            .iter()
            .zip(&directions)
            .map(|(n, d)| order(r#ref(&alias, n), d))
            .collect();
        _need(same(&*value.statement.query, &query), "FINAL_ERASURE_ORDER")?;
        _need(
            value.statement.recursive == self.recursive,
            "RECURSION_SCOPE",
        )
    }
}

/// A value window's frame: `(unit, start, end, exclusion)`, each bound `(kind, distance)`.
/// py 504-529: a compiled value window's frame, read from the verified records (Python's
/// `records[...]` and `.get(...)`; their KeyError, TypeError and IndexError kept).
fn compiled_frame(
    artifact: &pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase,
    original: &WindowColumn,
) -> Result<Frame, Raised> {
    use crate::_project::project_execution_template::schema_raised;
    use pietto_emit::_project::project_sql_emission_ast::OrCompiled;
    use pietto_project_base::_project::project_compiled_schema::{
        Address, ScalarValue, Value as Record,
    };
    let records = &artifact.request.verification.completed.root.records;
    let at = |address: Option<&Address>| {
        address
            .and_then(|a| records.get(a))
            .ok_or_else(|| Raised::new("KeyError", "address"))
    };
    let item = |value: &Record, index: usize| -> Result<Record, Raised> {
        let items = value
            .tuple()
            .ok_or_else(|| Raised::new("TypeError", "subscript"))?;
        items
            .get(index)
            .cloned()
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
    };
    let text = |value: Record| match value {
        Record::Str(text) => Ok(text),
        _ => Err(Raised::new("TypeError", "str")),
    };
    let OrCompiled::Compiled(subject) = &original.window else {
        return Err(Raised::new("AttributeError", "ref"));
    };
    let window = at(Some(&Address::new(
        &subject.r#ref.kind,
        subject.r#ref.position,
    )))?;
    let specification = window.get("specification").map_err(schema_raised)?;
    let described = at(specification.address())?
        .get("frame")
        .map_err(schema_raised)?;
    if described.is_none() {
        return Ok((
            "range".to_owned(),
            ("unbounded_preceding".to_owned(), None),
            ("current_row".to_owned(), None),
            None,
        ));
    }
    let bound = |index: usize| -> Result<(String, Option<PyValue>), Raised> {
        let bound = item(described, index)?;
        let offset = item(&bound, 1)?;
        let offset = if offset.is_none() {
            None
        } else if offset.address().is_some_and(|a| a.kind == "parameter_read") {
            // The value that this binding proves; the binding's own check compared it.
            let frame = original.specification.frame.as_ref();
            (frame.and_then(|f| f.bound_offsets()[index - 1])).map(|n| PyValue::Int(n.into()))
        } else {
            let Record::Scalar(scalar) =
                at(offset.address())?.get("value").map_err(schema_raised)?
            else {
                return Err(Raised::new("AttributeError", "value"));
            };
            Some(match &scalar.value {
                ScalarValue::Bool(b) => PyValue::Bool(*b),
                ScalarValue::Int(i) => PyValue::Int(pyvalue::PyInt::from(*i)),
                ScalarValue::Float(f) => PyValue::Float(*f),
                ScalarValue::Str(t) => PyValue::Str(pyvalue::PyStr::from(t.as_str())),
            })
        };
        Ok((text(item(&bound, 0)?)?, offset))
    };
    let exclusion = item(described, 3)?;
    Ok((
        text(item(described, 0)?)?,
        bound(1)?,
        bound(2)?,
        if exclusion.is_none() {
            None
        } else {
            Some(text(exclusion)?)
        },
    ))
}

type Frame = (
    String,
    (String, Option<PyValue>),
    (String, Option<PyValue>),
    Option<String>,
);

/// py: `_project/project_refinement_verification.py:1009`
pub fn _syntax_resources(
    statement: &Statement,
    fields: ArtifactFields<'_>,
) -> Result<ResourceLimits, Raised> {
    let limits = fields.limits();
    syntax_resources(Syntax::Statement(statement), limits.nodes, limits.columns)
        .map_err(|_| Raised::value_error("REFINEMENT_RESOURCE_LIMIT"))?;
    Ok(limits)
}

/// `re.fullmatch(r"__pietto_r2_(?:[1-9][0-9]*_)?", prefix)`.
fn private_prefix(prefix: &str) -> bool {
    let Some(rest) = prefix.strip_prefix("__pietto_r2_") else {
        return false;
    };
    let Some(number) = rest.strip_suffix('_') else {
        return rest.is_empty();
    };
    number.starts_with(|c: char| ('1'..='9').contains(&c))
        && number.bytes().all(|b| b.is_ascii_digit())
}

/// `item[1] is column` of the erasure.
fn same_column(a: &Column, b: &Column) -> bool {
    match (a, b) {
        (Column::Output(a), Column::Output(b)) => Arc::ptr_eq(a, b),
        (Column::Nested(a), Column::Nested(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_refinement_verification.py:1034`
/// The checked refinement's final unit.
pub fn verify_refinement(value: &RefinedQuery) -> Result<Arc<UnitRefinement>, Raised> {
    entry(|| {
        _need(
            value.policy.choice == "structural_occurrence_ascending",
            "POLICY",
        )?;
        let output = &value.output;
        _need(
            is_artifact(&value.original, &output.artifact),
            "ORIGINAL_ROOT",
        )?;
        verify_output(
            output,
            &value.original.held(),
            &output.contract,
            output.binding.as_ref(),
        )
        .map_err(results_raised)?;
        let fields = value.original.fields();
        verify_sources(&value.sources, fields.sources(), fields.family())?;
        let expected: Vec<_> = value
            .sources
            .iter()
            .map(|s| requirement_state(Some(s)))
            .collect();
        _need(same_states(&value.source_states, &expected), "SOURCE_STATE")?;
        _need(private_prefix(&value.prefix), "NAMESPACE")?;
        let mut reserved: Vec<String> = (fields.sources().iter())
            .flat_map(|s| s.fields.iter().map(|f| f.column.clone()))
            .collect();
        for unit in &output.units {
            for column in &output_columns(unit) {
                reserved.push(label_of(column).map_err(results_raised)?.to_owned());
            }
        }
        if fields.family() == "mysql" {
            reserved = reserved.iter().map(|n| casefold(n)).collect();
        }
        _need(
            !reserved.iter().any(|n| n.starts_with(&value.prefix)),
            "NAMESPACE_COLLISION",
        )?;
        _need(!value.units.is_empty(), "STATEMENT")?;
        let limits = _syntax_resources(&value.statement, fields)?;
        let names: HashSet<&str> = value
            .statement
            .ctes
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        _need(
            names.len() == value.statement.ctes.len(),
            "DUPLICATE_NATIVE_UNIT",
        )?;
        _need(
            value.erasure.len() == output.columns.len(),
            "ERASURE_DENOMINATOR",
        )?;
        for (index, (item, column)) in value.erasure.iter().zip(&output.columns).enumerate() {
            _need(
                item.0 == index as i64 && same_column(&item.1, column),
                "ERASURE_IDENTITY",
            )?;
        }
        _Rules::new(value).run()?;
        // D70.07: the largest page, a continuation whose predicate reads every coordinate, fits
        // the placeholder limit before any page is requested.
        let largest = _page_statement(value, !_page_coordinates(value).is_empty())?;
        _need(
            _placeholders(&largest)?.len() as i64 <= limits.parameters,
            "RESOURCE_LIMIT",
        )?;
        Ok(value.units.last().expect("checked").clone())
    })
}

/// One placeholder occurrence `_placeholders` finds: an original value's parameter or `now()`
/// leaf, or a page or control expression.
pub enum Placeholder {
    Leaf(ParameterLeaf),
    Expr(Arc<Expr>),
}

/// py: `_project/project_refinement_verification.py:1103`
/// The placeholder occurrences rendering `statement` writes: the parameter and `now()` leaves of
/// its original values and its controls (in Python's stack order).
pub fn _placeholders(statement: &Statement) -> Result<Vec<Placeholder>, Raised> {
    fn expr_of(value: &Arc<Expr>, found: &mut Vec<Placeholder>) -> Result<(), Raised> {
        match (value.kind.as_str(), value.args.first()) {
            ("original_scalar", Some(Arg::Value(v))) => {
                found.extend(_parameters(v)?.into_iter().map(Placeholder::Leaf));
            }
            ("original_aggregate", Some(Arg::Aggregate(c))) => {
                if let Some(argument) = &c.argument {
                    found.extend(_parameters(argument)?.into_iter().map(Placeholder::Leaf));
                }
            }
            ("page" | "page_limit" | "guard_control", _) => {
                found.push(Placeholder::Expr(value.clone()))
            }
            _ => {
                for arg in value.args.iter().rev() {
                    match arg {
                        Arg::Expr(e) => expr_of(e, found)?,
                        Arg::Exprs(t) => {
                            for e in t.iter().rev() {
                                expr_of(e, found)?;
                            }
                        }
                        Arg::Orders(t) => {
                            for o in t.iter().rev() {
                                expr_of(&o.value, found)?;
                            }
                        }
                        Arg::Query(q) => query_of(q, found)?,
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }
    fn source_of(value: &Source, found: &mut Vec<Placeholder>) -> Result<(), Raised> {
        if let Source::Join(j) = value {
            if let Some(c) = &j.condition {
                expr_of(c, found)?;
            }
            source_of(&j.right, found)?;
            source_of(&j.left, found)?;
        }
        Ok(())
    }
    fn bound_of(value: &IntOrExpr, found: &mut Vec<Placeholder>) -> Result<(), Raised> {
        if let IntOrExpr::Expr(e) = value {
            expr_of(e, found)?;
        }
        Ok(())
    }
    fn select_of(s: &Select, found: &mut Vec<Placeholder>) -> Result<(), Raised> {
        // Python pops the fields last first.
        bound_of(&s.offset, found)?;
        if let Some(limit) = &s.limit {
            bound_of(limit, found)?;
        }
        for o in s.orders.iter().rev() {
            expr_of(&o.value, found)?;
        }
        for g in s.groups.iter().rev() {
            expr_of(g, found)?;
        }
        if let Some(w) = &s.r#where {
            expr_of(w, found)?;
        }
        if let Some(source) = &s.source {
            source_of(source, found)?;
        }
        for (_, e) in s.columns.iter().rev() {
            expr_of(e, found)?;
        }
        Ok(())
    }
    fn query_of(q: &SelectOrSetQuery, found: &mut Vec<Placeholder>) -> Result<(), Raised> {
        match q {
            SelectOrSetQuery::Select(s) => select_of(s, found),
            SelectOrSetQuery::SetQuery(q) => {
                query_of(&q.right, found)?;
                query_of(&q.left, found)
            }
        }
    }
    let mut found = Vec::new();
    select_of(&statement.query, &mut found)?;
    for cte in statement.ctes.iter().rev() {
        query_of(&cte.query, &mut found)?;
    }
    Ok(found)
}

/// py: `_project/project_refinement_verification.py:1129`
/// Whether refinement `value` reads `now()`: its pages then bind the attempt's one statement time.
pub fn reads_now(value: &RefinedQuery) -> Result<bool, Raised> {
    Ok(_placeholders(&value.statement)?
        .iter()
        .any(|p| matches!(p, Placeholder::Leaf(ParameterLeaf::Now(_)))))
}

/// py: `_project/project_refinement_verification.py:78`
pub fn _need(condition: bool, reason: &str) -> Result<(), Raised> {
    if condition {
        return Ok(());
    }
    Err(Raised::value_error(&format!("REFINEMENT_{reason}")))
}

/// `_same` of two argument values: the exact type and value (a float by its hex, so `-0.0` and
/// `0.0` differ and every NaN is one value).
pub fn same_argument(actual: &PyValue, expected: &PyValue) -> bool {
    match (actual, expected) {
        (PyValue::None, PyValue::None) => true,
        (PyValue::Bool(a), PyValue::Bool(b)) => a == b,
        (PyValue::Int(a), PyValue::Int(b)) => a == b,
        (PyValue::Float(a), PyValue::Float(b)) => {
            a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
        }
        (PyValue::Str(a), PyValue::Str(b)) => a == b,
        // shortcut: another value is compared by identity in Python; no native argument is one.
        _ => false,
    }
}

/// `actual.owner is owner if domain == "original" else type(actual.owner) is int and
/// actual.owner == owner`.
fn same_owner(domain: &str, actual: &UseOwnerValue, owner: &UseOwnerValue) -> bool {
    match (actual, owner) {
        (UseOwnerValue::Original(a), UseOwnerValue::Original(b)) => domain == "original" && a == b,
        (UseOwnerValue::Index(a), UseOwnerValue::Index(b)) => domain != "original" && a == b,
        _ => false,
    }
}

/// One scalar `_Bytes.scalar` recognizes: an emitted row value or an anchor's plan leaf.
enum ScalarNode<'v> {
    Row(&'v RowValue),
    Anchor(&'v Arc<SQLAnchor>),
    Unary(&'v Arc<SQLUnary>),
    Literal(&'v Arc<SQLLiteral>),
    Parameter(&'v Arc<SQLParameter>),
}

/// The native statement `_Bytes` reads: a refinement page's, or a guard statement's (the
/// `_Read` subclass, whose `parameter` override `_Bytes::parameter` dispatches to).
#[derive(Clone, Copy)]
pub enum Native<'a> {
    Refinement(&'a NativeStatement),
    Guard(&'a NativeGuardStatement),
}
impl<'a> Native<'a> {
    pub fn sql(self) -> &'a [u8] {
        match self {
            Self::Refinement(n) => &n.sql,
            Self::Guard(n) => &n.sql,
        }
    }
    pub fn uses(self) -> &'a [Arc<ParameterUse>] {
        match self {
            Self::Refinement(n) => &n.uses,
            Self::Guard(n) => &n.uses,
        }
    }
    pub fn arguments(self) -> &'a [PyValue] {
        match self {
            Self::Refinement(n) => &n.arguments,
            Self::Guard(n) => &n.arguments,
        }
    }
}

/// py: `_project/project_refinement_verification.py:1137`
/// Recognize the one checked closed syntax, never parse caller SQL into authority.
pub struct _Bytes<'a> {
    pub native: Native<'a>,
    pub artifact: &'a Artifact,
    pub family: &'a str,
    pub controls: &'a [PyValue],
    pub clock: Option<&'a PyValue>,
    /// On MySQL without the spaces that keep the bound values apart, unless `misspaced`.
    pub text: String,
    /// A byte offset into `text` (Python counts code points; both advance by whole tokens).
    pub position: usize,
    pub uses: Vec<(String, UseOwnerValue, i64, PyValue)>,
    pub base: i64,
    /// `_Read.allocated`: a PostgreSQL guard statement's `(domain, owner)` per placeholder.
    pub allocated: Vec<(String, UseOwnerValue)>,
    /// MySQL text that binds one value for another or has a needless space, refused once it is
    /// read, so that a text the reader cannot read is refused for that first.
    pub misspaced: bool,
    /// What the statement read so far holds that its MySQL hint tells, and what the hint told.
    needs: MysqlNeeds,
    hinted: Option<MysqlNeeds>,
    /// The answer for which the place at hand keeps a row, and whether this is a MySQL statement
    /// that `reads_in_order`, where a test of a Float for zero has a form of its own.
    kept: Kept,
    in_order: bool,
    /// The equalities that the page writer coalesces an operand of, on MySQL.
    pushed: HashMap<Arc<SQLOperation>, usize>,
    /// The project arena the originals' operators and literals live in (empty when compiled).
    arena: Arc<Ast>,
}

impl<'a> _Bytes<'a> {
    /// py: line 1140
    pub fn new(
        native: &'a NativeStatement,
        artifact: &'a Artifact,
        controls: &'a [PyValue],
        clock: Option<&'a PyValue>,
    ) -> Result<Self, Raised> {
        Self::of(Native::Refinement(native), artifact, controls, clock)
    }

    /// `_Bytes.__init__` over either native statement.
    pub fn of(
        native: Native<'a>,
        artifact: &'a Artifact,
        controls: &'a [PyValue],
        clock: Option<&'a PyValue>,
    ) -> Result<Self, Raised> {
        let fields = artifact.fields();
        let mut text = String::from_utf8(native.sql().to_vec())
            .map_err(|_| Raised::new("UnicodeDecodeError", "'utf-8' codec can't decode"))?;
        let spaces = (fields.family() == "mysql").then(|| value_spaces(&text));
        if let Some(Some(spaces)) = &spaces {
            (spaces.iter().rev()).for_each(|range| text.replace_range(range.clone(), ""));
        }
        let arena = match fields {
            ArtifactFields::Project(a) => a.arena.clone(),
            ArtifactFields::Compiled(_) => Arc::new(Ast::default()),
        };
        // A guard statement over fragments of the emitted SQL has their equalities as they are.
        let page = match native {
            Native::Refinement(_) => true,
            Native::Guard(guard) => guard.statement.program.refinement.is_some(),
        };
        let pushed = if page && fields.family() == "mysql" {
            page_equalities(&arena, statement_units(artifact))
        } else {
            HashMap::new()
        };
        Ok(Self {
            native,
            artifact,
            family: fields.family(),
            controls,
            clock,
            text,
            position: 0,
            uses: Vec::new(),
            allocated: Vec::new(),
            misspaced: spaces.is_some_and(|spaces| spaces.is_none()),
            needs: MysqlNeeds::default(),
            hinted: None,
            kept: Kept::Any,
            in_order: fields.family() == "mysql" && reads_in_order(native.sql()),
            base: fields
                .parameter_uses()
                .iter()
                .map(|u| u.server_index)
                .max()
                .unwrap_or(0),
            pushed,
            arena,
        })
    }

    /// py: line 1151
    pub fn take(&mut self, text: &str) -> Result<(), Raised> {
        _need(self.text[self.position..].starts_with(text), "NATIVE_SQL")?;
        self.position += text.len();
        Ok(())
    }

    /// The statement's own SELECT, right after which a MySQL one pins its switches, once.
    pub(crate) fn statement_select(&mut self) -> Result<(), Raised> {
        self.take("SELECT ")?;
        if self.family == "mysql" {
            let text = &self.text[self.position..];
            let hint = text.find("*/").and_then(|end| text.get(..end + 2));
            self.hinted = hint.and_then(mysql_needs);
            self.take(&format!("{} ", mysql_hint(self.hinted.unwrap_or_default())))?;
        }
        Ok(())
    }

    /// Whether the hint that `statement_select` took tells what the statement holds.
    pub(crate) fn well_hinted(&self) -> bool {
        self.hinted.is_none_or(|hinted| {
            let again = plans_again(self.text.as_bytes());
            hinted
                == MysqlNeeds {
                    again,
                    ..self.needs
                }
        })
    }

    /// py: line 1155
    pub fn identifier(&mut self, expected: &str) -> Result<(), Raised> {
        _need(!expected.contains('\0'), "IDENTIFIER")?;
        let quote = if self.family == "postgres" { '"' } else { '`' };
        self.take(&quote.to_string())?;
        let mut decoded = String::new();
        while let Some(char) = self.text[self.position..].chars().next() {
            self.position += char.len_utf8();
            if char == quote {
                if self.text[self.position..].starts_with(quote) {
                    decoded.push(quote);
                    self.position += quote.len_utf8();
                    continue;
                }
                return _need(decoded == expected, "NATIVE_IDENTIFIER");
            }
            decoded.push(char);
        }
        Err(Raised::value_error("REFINEMENT_NATIVE_IDENTIFIER"))
    }

    /// py: line 1179
    pub fn parameter(
        &mut self,
        domain: &str,
        owner: UseOwnerValue,
        index: i64,
        value: PyValue,
        original: Option<&Arc<NativeUse>>,
    ) -> Result<(), Raised> {
        if let Native::Guard(native) = self.native {
            return self.guard_parameter(native, domain, owner, index, value, original);
        }
        let postgres = self.family == "postgres";
        let expected_index = if postgres {
            index
        } else {
            self.uses.len() as i64 + 1
        };
        self.take(&if postgres {
            format!("${expected_index}")
        } else {
            "?".to_owned()
        })?;
        let ordinal = self.uses.len();
        _need(ordinal < self.native.uses().len(), "PARAMETER_DENOMINATOR")?;
        let actual = &self.native.uses()[ordinal];
        _need(
            actual.domain == domain && actual.index == expected_index,
            "PARAMETER_USE",
        )?;
        _need(same_owner(domain, &actual.owner, &owner), "PARAMETER_OWNER")?;
        let same_original = match (&actual.original, original) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        _need(same_original, "PARAMETER_OCCURRENCE")?;
        let same = match &value {
            PyValue::Bool(_) | PyValue::Int(_) | PyValue::Float(_) | PyValue::Str(_) => {
                same_value(&actual.value, &value)?
            }
            // `actual.value is value`: None is the one None.
            PyValue::None => matches!(actual.value, PyValue::None),
            // shortcut: another object compares by identity in Python; no native value is one.
            _ => false,
        };
        _need(same, "PARAMETER_VALUE")?;
        self.uses
            .push((domain.to_owned(), owner, expected_index, value));
        Ok(())
    }

    /// `value.original.expression.operator`: a compiled expression's may be None; a project
    /// AST node without one is Python's AttributeError.
    fn operator(&self, value: &SQLOperation) -> Result<Option<String>, Raised> {
        use pietto_emit::_project::project_sql_emission_rows::RowOriginal;
        use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
        if let Some(operator) = value.original.operator(&self.arena) {
            return Ok(Some(operator.to_owned()));
        }
        let class = match &value.original {
            RowOriginal::Project(E::ProjectSQLBetween(_)) => "BetweenExpr",
            RowOriginal::Project(E::ProjectSQLScalarCall(_)) => "CallExpr",
            RowOriginal::Project(E::ProjectSQLMembership(_)) => "MembershipExpr",
            RowOriginal::Project(E::ProjectSQLIsNull(_)) => "IsNullExpr",
            // shortcut: another project node's class name is not mapped; add it when one shows.
            RowOriginal::Project(_) => "object",
            RowOriginal::Compiled(_) | RowOriginal::Identity(_) => return Ok(None),
        };
        Err(Raised::new(
            "AttributeError",
            &format!("'{class}' object has no attribute 'operator'"),
        ))
    }

    /// py: line 1211
    /// `self.scalar(value, alias)` of an emitted row value (`_Read.match`'s JOIN predicate).
    pub(crate) fn row_scalar(&mut self, value: &RowValue, alias: &str) -> Result<(), Raised> {
        self.scalar(ScalarNode::Row(value), alias)
    }

    fn scalar(&mut self, value: ScalarNode<'_>, alias: &str) -> Result<(), Raised> {
        let kept = self.kept;
        self.kept = match &value {
            ScalarNode::Row(RowValue::SQLOperation(operation)) if operation.kind == "logical" => {
                kept
            }
            _ => Kept::Any,
        };
        self.kept_scalar(value, alias, kept)?;
        self.kept = kept;
        Ok(())
    }

    fn kept_scalar(
        &mut self,
        value: ScalarNode<'_>,
        alias: &str,
        kept: Kept,
    ) -> Result<(), Raised> {
        use pietto_plan::_project::project_sql_emission_parameters::{
            anchor_suffix, literal_token, sign_open, tag_of, value_nodes,
        };
        use pietto_plan::py::{SQLAnchorOrSQLUnary as AU, SQLLiteralOrSQLParameter as LP};
        match value {
            ScalarNode::Row(RowValue::SQLStageReference(reference)) => {
                let scope = reference.scope.as_ref().map(|s| s.name.clone());
                self.identifier(scope.as_deref().unwrap_or(alias))?;
                self.take(".")?;
                self.identifier(&reference.column.name)?;
            }
            ScalarNode::Row(row) if _now(row) => {
                _need(
                    self.clock.is_some() && self.family == "postgres",
                    "STATEMENT_CLOCK",
                )?;
                self.take("CAST(")?;
                let index = self.base + self.controls.len() as i64 + 1;
                let clock = self.clock.expect("checked").clone();
                self.parameter("clock", UseOwnerValue::Index(0), index, clock, None)?;
                self.take(&anchor_suffix("pg_timestamp", None)?)?;
            }
            ScalarNode::Row(RowValue::SQLOperation(operation)) => {
                let test = if self.in_order && operation.kind == "comparison" {
                    _zero_test(&self.arena, kept, operation)
                } else {
                    ZeroTest::Plain
                };
                match rows::decimal_conversion(&self.arena, self.family, operation) {
                    None => self.operation(operation, test, alias)?,
                    Some(computed) => {
                        let [open, close] = if self.family == "mysql" && computed.checked {
                            rows::decimal_guard(computed.digits)
                        } else {
                            let close = rows::decimal_cast(self.family, computed.digits);
                            ["CAST(".to_owned(), close]
                        };
                        self.take(&open)?;
                        self.operation(operation, test, alias)?;
                        self.take(&close)?;
                    }
                }
            }
            ScalarNode::Row(RowValue::SQLUnary(unary)) | ScalarNode::Unary(unary) => {
                let operator = unary
                    .original
                    .operator(&self.arena)
                    .ok_or_else(|| Raised::new("AttributeError", "the original has no operator"))?
                    .to_owned();
                let nodes = value_nodes(&Constant::SQLUnary(unary.clone()));
                let tag = (nodes.last())
                    .and_then(|leaf| tag_of(&self.arena, leaf.original()))
                    .unwrap_or_default();
                let literal = matches!(unary.operand, AU::SQLAnchor(_));
                self.take(sign_open(self.family, tag, &operator, literal))?;
                match &unary.operand {
                    AU::SQLAnchor(anchor) => self.scalar(ScalarNode::Anchor(anchor), alias)?,
                    AU::SQLUnary(inner) => self.scalar(ScalarNode::Unary(inner), alias)?,
                }
                self.take(")")?;
            }
            ScalarNode::Row(RowValue::SQLAnchor(anchor)) | ScalarNode::Anchor(anchor) => {
                self.take("CAST(")?;
                match &anchor.operand {
                    LP::SQLLiteral(literal) => self.scalar(ScalarNode::Literal(literal), alias)?,
                    LP::SQLParameter(parameter) => {
                        self.scalar(ScalarNode::Parameter(parameter), alias)?
                    }
                }
                self.take(&anchor_suffix(&anchor.physical_type, None)?)?;
            }
            ScalarNode::Row(RowValue::SQLParameterRead(read)) => {
                let parameter = read.r#use.parameter.clone().ok_or_else(|| {
                    Raised::new("AttributeError", "'NoneType' object has no attribute 'tag'")
                })?;
                let value = native_value(
                    parameter.tag(),
                    &occurrence_value(self.artifact, &read.r#use)?,
                    self.family,
                )?;
                self.take(if read.physical_type == "my_uuid_bytes" {
                    "UUID_TO_BIN("
                } else {
                    "CAST("
                })?;
                self.parameter(
                    "original",
                    UseOwnerValue::Original(UseOwner::Parameter(parameter)),
                    read.r#use.server_index,
                    value,
                    Some(&read.r#use),
                )?;
                let storage = &read.realization.storage;
                let decimal = storage
                    .get("precision")
                    .and_then(int_of)
                    .zip(storage.get("scale").and_then(int_of));
                self.take(&anchor_suffix(&read.physical_type, decimal)?)?;
            }
            ScalarNode::Parameter(parameter) => {
                let slot = parameter.r#use.slot.clone().ok_or_else(|| {
                    Raised::new(
                        "AttributeError",
                        "'NoneType' object has no attribute 'site'",
                    )
                })?;
                let (mut value, tag) = match &slot {
                    Slot::Project(s) => (
                        PyValue::from(&self.arena.get(s.site.position.literal).value),
                        s.tag.value(),
                    ),
                    Slot::Compiled(s) => (s.site.position.literal.value.clone(), s.tag.value()),
                };
                if self.family == "mysql"
                    && tag == "Bool"
                    && let PyValue::Bool(b) = value
                {
                    value = PyValue::Int(pyvalue::PyInt::from(i64::from(b)));
                }
                self.parameter(
                    "original",
                    UseOwnerValue::Original(UseOwner::Slot(slot)),
                    parameter.r#use.server_index,
                    value,
                    Some(&parameter.r#use),
                )?;
            }
            ScalarNode::Literal(literal) => {
                let token = literal_token(
                    &self.arena,
                    &ValueNode::SQLLiteral(literal.clone()),
                    self.family,
                );
                self.take(&token)?;
            }
            ScalarNode::Row(_) => return _need(false, "SCALAR"),
        }
        Ok(())
    }

    /// An equality of the sides 0 and 1, which `read` reads, as `test` says.
    fn float_equality(
        &mut self,
        test: ZeroTest,
        operator: &str,
        mut read: impl FnMut(&mut Self, usize) -> Result<(), Raised>,
    ) -> Result<(), Raised> {
        let (equal, low, joined, high, listed) = match operator {
            "!=" => (" <> ", " < ", " OR ", " > ", " NOT IN ("),
            _ => (" = ", " >= ", " AND ", " <= ", " IN ("),
        };
        let mut pair = |sides: [usize; 2], operator: &str, close: &str| {
            read(self, sides[0])?;
            self.take(operator)?;
            read(self, sides[1])?;
            self.take(close)
        };
        match test {
            ZeroTest::Listed { reversed } => {
                let sides = if reversed { [1, 0] } else { [0, 1] };
                return pair(sides, listed, ", NULL)");
            }
            ZeroTest::Bounds => {
                pair([0, 1], low, joined)?;
                return pair([0, 1], high, "");
            }
            ZeroTest::Join => {
                pair([0, 1], low, joined)?;
                pair([0, 1], high, joined)?;
            }
            ZeroTest::Plain => return pair([0, 1], equal, ""),
            ZeroTest::Zeros => {}
        }
        pair([0, 1], &format!(" + 0e0{equal}"), " + 0e0")
    }

    /// An operation without the conversion of its own Decimal type, with an equality as `test` says.
    fn operation(
        &mut self,
        operation: &SQLOperation,
        test: ZeroTest,
        alias: &str,
    ) -> Result<(), Raised> {
        use pietto_plan::_project::project_sql_emission_parameters::sign_open;
        if operation.kind == "sign" {
            let operator = self.operator(operation)?.ok_or_else(|| {
                Raised::new(
                    "TypeError",
                    "startswith first arg must be str or a tuple of str, not NoneType",
                )
            })?;
            let tag = &operation.realization.tag;
            self.take(sign_open(self.family, tag, &operator, false))?;
            self.scalar(ScalarNode::Row(&operation.operands[0]), alias)?;
            return self.take(")");
        }
        self.take("(")?;
        if operation.kind == "null_test" {
            self.scalar(ScalarNode::Row(&operation.operands[0]), alias)?;
            let negated = operation.original.negated(&self.arena);
            return self.take(if negated {
                " IS NOT NULL)"
            } else {
                " IS NULL)"
            });
        }
        if test != ZeroTest::Plain {
            let operator = self.operator(operation)?.unwrap_or_default();
            self.float_equality(test, &operator, |bytes, side| {
                bytes.scalar(ScalarNode::Row(&operation.operands[side]), alias)
            })?;
            return self.take(")");
        }
        let casts = rows::equality_operands(&self.arena, self.family, operation);
        self.operand(operation, 0, casts.first().copied().flatten(), alias)?;
        let Some(operator) = self.operator(operation)? else {
            return Err(Raised::value_error("REFINEMENT_SCALAR_OPERATOR"));
        };
        let operator = match operator.as_str() {
            "==" => "=".to_owned(),
            "!=" => "<>".to_owned(),
            _ if operation.kind == "logical" => operator.to_uppercase(),
            _ => operator,
        };
        self.take(&format!(" {operator} "))?;
        self.operand(operation, 1, casts.get(1).copied().flatten(), alias)?;
        self.take(")")
    }

    /// One side of an operation, under the CAST that a MySQL equality of two exact numbers needs,
    /// or coalesced where MySQL would misread the equality.
    fn operand(
        &mut self,
        operation: &SQLOperation,
        position: usize,
        cast: Option<DecimalType>,
        alias: &str,
    ) -> Result<(), Raised> {
        let operand = (operation.operands.get(position))
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        if let Some(digits) = cast {
            self.take("CAST(")?;
            self.operand(operation, position, None, alias)?;
            return self.take(&rows::decimal_cast(self.family, digits));
        }
        // The arithmetic of a target is exact, so an inner result that fits needs no conversion.
        if rows::nested_decimal(operation, operand)
            && let RowValue::SQLOperation(nested) = operand
            && !rows::decimal_computed(&self.arena, self.family, nested).is_some_and(|c| c.checked)
        {
            return self.operation(nested, ZeroTest::Plain, alias);
        }
        let pushed = self.pushed.get(operation) == Some(&position);
        self.take(if pushed { "COALESCE(" } else { "" })?;
        self.scalar(ScalarNode::Row(operand), alias)?;
        self.take(if pushed { ")" } else { "" })
    }

    fn list_exprs(&mut self, items: &[Arc<Expr>], separator: &str) -> Result<(), Raised> {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.take(separator)?;
            }
            self.expression(Some(item))?;
        }
        Ok(())
    }

    fn list_orders(&mut self, items: &[Arc<Order>]) -> Result<(), Raised> {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.take(", ")?;
            }
            self.order(item)?;
        }
        Ok(())
    }

    pub(crate) fn list_identifiers(
        &mut self,
        items: &[String],
        separator: &str,
    ) -> Result<(), Raised> {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.take(separator)?;
            }
            self.identifier(item)?;
        }
        Ok(())
    }

    /// An `Expr` argument (`self.expression(args[i])`); a non-Expr one is refused there.
    fn arg(args: &[Arg], i: usize) -> Result<Option<Arc<Expr>>, Raised> {
        match args.get(i) {
            Some(Arg::Expr(e)) => Ok(Some(e.clone())),
            Some(_) => Ok(None),
            None => Err(Raised::new("IndexError", "tuple index out of range")),
        }
    }

    /// A WHERE or an ON, which keeps a row where its value is TRUE.
    pub(crate) fn condition(&mut self, value: Option<&Arc<Expr>>) -> Result<(), Raised> {
        let kept = std::mem::replace(&mut self.kept, Kept::True);
        self.expression(value)?;
        self.kept = kept;
        Ok(())
    }

    /// py: line 1294
    pub fn expression(&mut self, value: Option<&Arc<Expr>>) -> Result<(), Raised> {
        let Some(value) = value else {
            return _need(false, "EXPRESSION");
        };
        let (kind, args) = (value.kind.as_str(), &value.args);
        let kept = self.kept;
        self.kept = value.kept(kept);
        self.kept_expression(kind, args)?;
        self.kept = kept;
        Ok(())
    }

    fn kept_expression(&mut self, kind: &str, args: &[Arg]) -> Result<(), Raised> {
        let shape = || Raised::new("TypeError", &format!("refinement {kind} arguments"));
        match kind {
            "ref" => {
                let (Some(Arg::Str(a)), Some(Arg::Str(b))) = (args.first(), args.get(1)) else {
                    return _need(false, "IDENTIFIER");
                };
                self.identifier(a)?;
                self.take(".")?;
                self.identifier(b)?;
            }
            "integer" => {
                let Some(Arg::Int(n)) = args.first() else {
                    return _need(false, "INTEGER");
                };
                self.take(&n.to_string())?;
            }
            "null" => match args.first() {
                Some(Arg::Str(name)) => self.take(&format!("CAST(NULL AS {name})"))?,
                _ => self.take("NULL")?,
            },
            "and" | "or" => {
                self.take("(")?;
                if args.is_empty() {
                    self.take(if kind == "and" { "TRUE" } else { "FALSE" })?;
                } else {
                    for i in 0..args.len() {
                        if i > 0 {
                            self.take(if kind == "and" { " AND " } else { " OR " })?;
                        }
                        self.expression(Self::arg(args, i)?.as_ref())?;
                    }
                }
                self.take(")")?;
            }
            "=" | "<>" | "<" | ">" | "<=" | ">=" | "+" | "-" => {
                self.take("(")?;
                self.expression(Self::arg(args, 0)?.as_ref())?;
                self.take(&format!(" {kind} "))?;
                self.expression(Self::arg(args, 1)?.as_ref())?;
                self.take(")")?;
            }
            "is_null" | "is_not_null" | "not" => {
                self.take("(")?;
                if kind == "not" {
                    self.take("NOT ")?;
                }
                self.expression(Self::arg(args, 0)?.as_ref())?;
                if kind != "not" {
                    self.take(if kind == "is_null" {
                        " IS NULL"
                    } else {
                        " IS NOT NULL"
                    })?;
                }
                self.take(")")?;
            }
            "cast_integer" => {
                self.take("CAST(")?;
                self.expression(Self::arg(args, 0)?.as_ref())?;
                self.take(if self.family == "postgres" {
                    " AS BIGINT)"
                } else {
                    " AS SIGNED)"
                })?;
            }
            "cast_text" => {
                self.take("CAST(")?;
                self.expression(Self::arg(args, 0)?.as_ref())?;
                self.take(if self.family == "postgres" {
                    " AS pg_catalog.text)"
                } else {
                    " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
                })?;
            }
            "case" => {
                self.take("CASE WHEN ")?;
                self.expression(Self::arg(args, 0)?.as_ref())?;
                self.take(" THEN ")?;
                self.expression(Self::arg(args, 1)?.as_ref())?;
                self.take(" ELSE ")?;
                self.expression(Self::arg(args, 2)?.as_ref())?;
                self.take(" END")?;
            }
            "scalar_query" | "exists" => {
                let Some(Arg::Query(query)) = args.first() else {
                    return Err(shape());
                };
                self.take(if kind == "scalar_query" {
                    "("
                } else {
                    "EXISTS ("
                })?;
                self.query(query)?;
                self.take(")")?;
            }
            "original_scalar" => {
                let (Some(Arg::Value(original)), Some(Arg::Str(alias))) =
                    (args.first(), args.get(1))
                else {
                    return Err(shape());
                };
                self.scalar(ScalarNode::Row(original), alias)?;
            }
            "original_aggregate" => {
                let [
                    Arg::Aggregate(original),
                    Arg::Str(alias),
                    Arg::Bool(coalesced),
                ] = args
                else {
                    return Err(shape());
                };
                let arena = self.arena.clone();
                if let Some(argument) = original.argument.as_ref().filter(|argument| {
                    self.family == "postgres"
                        && matches!(original.function.as_str(), "sum" | "avg")
                        && realization_of(&arena, argument, "postgres").tag == "Float"
                }) {
                    // A Float total: one sign of zero, and SUM / COUNT for AVG.
                    let mean = original.function == "avg";
                    self.take(if mean { "(SUM(" } else { "SUM(" })?;
                    self.scalar(ScalarNode::Row(argument), alias)?;
                    self.take(") + 0.0")?;
                    if mean {
                        self.take(") / COUNT(")?;
                        self.scalar(ScalarNode::Row(argument), alias)?;
                        self.take(")")?;
                    }
                    return Ok(());
                }
                self.take(&format!("{}(", original.spelling))?;
                match &original.argument {
                    None => self.take("*")?,
                    Some(argument) => {
                        if original.distinct {
                            self.take("DISTINCT ")?;
                        }
                        if *coalesced {
                            self.take("COALESCE(")?;
                        }
                        self.scalar(ScalarNode::Row(argument), alias)?;
                        if *coalesced {
                            self.take(")")?;
                        }
                    }
                }
                self.take(")")?;
            }
            "window" => {
                let (
                    Some(Arg::Window(original)),
                    Some(Arg::Str(alias)),
                    Some(Arg::Exprs(partitions)),
                    Some(Arg::Orders(orders)),
                    Some(Arg::Bool(full)),
                ) = (
                    args.first(),
                    args.get(1),
                    args.get(2),
                    args.get(3),
                    args.get(4),
                )
                else {
                    return Err(shape());
                };
                if original.result_cast.is_some() {
                    self.take("CAST(")?;
                }
                self.take(&format!("{}(", original.function.to_uppercase()))?;
                for (i, item) in original.arguments.iter().enumerate() {
                    if i > 0 {
                        self.take(", ")?;
                    }
                    match (&item.read, &item.literal) {
                        (Some(read), _) => {
                            self.identifier(alias)?;
                            self.take(".")?;
                            self.identifier(&read.name)?;
                        }
                        (None, Some(literal)) => self.take(literal)?,
                        (None, None) => {
                            return Err(Raised::new(
                                "TypeError",
                                "startswith first arg must be str or a tuple of str, not NoneType",
                            ));
                        }
                    }
                }
                self.take(") OVER (")?;
                if !partitions.is_empty() {
                    self.take("PARTITION BY ")?;
                    self.list_exprs(partitions, ", ")?;
                }
                if !orders.is_empty() {
                    if !partitions.is_empty() {
                        self.take(" ")?;
                    }
                    self.take("ORDER BY ")?;
                    self.list_orders(orders)?;
                }
                if *full {
                    self.take(" ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING")?;
                }
                self.take(")")?;
                if let Some(cast) = &original.result_cast {
                    self.take(&format!(" AS {cast})"))?;
                }
            }
            "page" | "page_limit" => self.page(kind, args)?,
            _ => return _need(false, "EXPRESSION_KIND"),
        }
        Ok(())
    }

    fn page(&mut self, kind: &str, args: &[Arg]) -> Result<(), Raised> {
        let index = match args.first() {
            Some(Arg::Int(i)) if (0..self.controls.len() as i64).contains(i) => *i,
            _ => return _need(false, "PAGE_PARAMETER"),
        };
        let Some(Arg::Str(tag)) = args.get(1) else {
            return Err(Raised::new("TypeError", "refinement page arguments"));
        };
        let bound = |i: usize| match args.get(i) {
            Some(Arg::Int(n)) => Some(*n),
            _ => None,
        };
        let raw = &self.controls[index as usize];
        let postgres = self.family == "postgres";
        let wire = match raw {
            PyValue::None => PyValue::None,
            _ if tag == "Decimal" => PyValue::Str(pyvalue::PyStr::from(py_str(raw)?.as_str())),
            PyValue::Bool(b) if !postgres && tag == "Bool" => {
                PyValue::Int(pyvalue::PyInt::from(i64::from(*b)))
            }
            _ => raw.clone(),
        };
        let owner = UseOwnerValue::Index(index);
        let server_index = self.base + index + 1;
        if !postgres && kind == "page_limit" {
            return self.parameter("page", owner, server_index, wire, None);
        }
        let key_error = || {
            Raised::new(
                "KeyError",
                &pyvalue::repr::repr_str(&pyvalue::PyStr::from(tag.as_str())),
            )
        };
        let cast = if postgres {
            match tag.as_str() {
                "Int" => "BIGINT".to_owned(),
                "Bool" => "BOOLEAN".to_owned(),
                "Text" => "TEXT".to_owned(),
                "Decimal" => "NUMERIC".to_owned(),
                _ => return Err(key_error()),
            }
        } else if tag == "Decimal" {
            let (Some(precision), Some(scale)) = (bound(2), bound(3)) else {
                return _need(false, "PAGE_TYPE");
            };
            _need(
                (1..=65).contains(&precision) && (0..=precision.min(30)).contains(&scale),
                "PAGE_TYPE",
            )?;
            format!("DECIMAL({precision},{scale})")
        } else {
            match tag.as_str() {
                "Int" | "Bool" => "SIGNED".to_owned(),
                "Text" => "CHAR CHARACTER SET utf8mb4".to_owned(),
                _ => return Err(key_error()),
            }
        };
        self.take("CAST(")?;
        self.parameter("page", owner, server_index, wire, None)?;
        self.take(&format!(" AS {cast})"))
    }

    /// py: line 1427
    pub fn order(&mut self, value: &Order) -> Result<(), Raised> {
        _need(["asc", "desc"].contains(&value.direction.as_str()), "ORDER")?;
        self.expression(Some(&value.value))?;
        self.take(if value.direction == "asc" {
            " ASC"
        } else {
            " DESC"
        })
    }

    /// py: line 1432
    pub fn source(&mut self, value: Option<&Source>) -> Result<(), Raised> {
        match value {
            Some(Source::Relation(relation)) => {
                self.list_identifiers(&relation.name, ".")?;
                self.take(" AS ")?;
                self.identifier(&relation.alias)
            }
            Some(Source::Join(join))
                if ["INNER", "CROSS", "LEFT", "RIGHT", "FULL"].contains(&join.kind.as_str()) =>
            {
                self.take("(")?;
                self.source(Some(&join.left))?;
                self.take(&format!(" {} JOIN ", join.kind))?;
                self.source(Some(&join.right))?;
                if join.kind != "CROSS" {
                    self.take(" ON ")?;
                    self.condition(join.condition.as_ref())?;
                }
                self.take(")")
            }
            _ => _need(false, "JOIN"),
        }
    }

    /// py: line 1452
    pub fn query(&mut self, value: &SelectOrSetQuery) -> Result<(), Raised> {
        let value = match value {
            SelectOrSetQuery::SetQuery(set) => {
                _need(
                    ["UNION", "INTERSECT", "EXCEPT"].contains(&set.kind.as_str())
                        && ["ALL", "DISTINCT"].contains(&set.quantifier.as_str()),
                    "SET",
                )?;
                self.take("(")?;
                self.query(&set.left)?;
                self.needs.sets |= ["INTERSECT", "EXCEPT"].contains(&set.kind.as_str());
                self.take(&format!(") {} {} (", set.kind, set.quantifier))?;
                self.query(&set.right)?;
                return self.take(")");
            }
            SelectOrSetQuery::Select(select) => select,
        };
        self.take("SELECT ")?;
        self.select(value)
    }

    /// What follows the SELECT.
    fn select(&mut self, value: &Select) -> Result<(), Raised> {
        if value.distinct {
            self.take("DISTINCT ")?;
        }
        for (i, (name, expression)) in value.columns.iter().enumerate() {
            if i > 0 {
                self.take(", ")?;
            }
            self.expression(Some(expression))?;
            self.take(" AS ")?;
            self.identifier(name)?;
        }
        self.take(" FROM ")?;
        self.source(value.source.as_ref())?;
        if let Some(condition) = &value.r#where {
            self.take(" WHERE ")?;
            self.condition(Some(condition))?;
        }
        if !value.groups.is_empty() {
            self.take(" GROUP BY ")?;
            self.list_exprs(&value.groups, ", ")?;
        }
        if !value.orders.is_empty() {
            self.take(" ORDER BY ")?;
            self.list_orders(&value.orders)?;
        }
        if let Some(limit) = &value.limit {
            self.take(" LIMIT ")?;
            let limit = match limit {
                IntOrExpr::Expr(e) => e.clone(),
                IntOrExpr::Int(n) => integer(*n),
            };
            self.expression(Some(&limit))?;
        }
        if !matches!(value.offset, IntOrExpr::Int(0)) {
            self.take(" OFFSET ")?;
            let offset = match &value.offset {
                IntOrExpr::Int(n) => integer(*n),
                // `integer(<an Expr>)` is no integer.
                IntOrExpr::Expr(e) => Expr::new("integer", vec![Arg::Expr(e.clone())]),
            };
            self.expression(Some(&offset))?;
        }
        Ok(())
    }

    /// py: line 1493
    pub fn run(&mut self) -> Result<(), Raised> {
        let Native::Refinement(native) = self.native else {
            // `_Read` overrides `run`; a guard native never reaches this grammar.
            return _need(false, "NATIVE_ROOT");
        };
        let statement = native.statement.clone();
        if !statement.ctes.is_empty() {
            self.take(if statement.recursive {
                "WITH RECURSIVE "
            } else {
                "WITH "
            })?;
            for (i, cte) in statement.ctes.iter().enumerate() {
                if i > 0 {
                    self.take(", ")?;
                }
                self.identifier(&cte.name)?;
                self.take(" (")?;
                self.list_identifiers(&cte.columns, ", ")?;
                self.take(") AS (")?;
                self.query(&cte.query)?;
                self.take(")")?;
            }
            self.take(" ")?;
        }
        self.statement_select()?;
        self.select(&statement.query)?;
        _need(
            self.position == self.text.len() && self.uses.len() == native.uses.len(),
            "NATIVE_COVERAGE",
        )?;
        _need(!self.misspaced && self.well_hinted(), "NATIVE_SQL")?;
        let expected: Vec<PyValue> = if self.family == "mysql" {
            self.uses.iter().map(|u| u.3.clone()).collect()
        } else {
            let mut seen: Vec<(i64, &str, &UseOwnerValue, &PyValue)> = Vec::new();
            for (domain, owner, index, value) in &self.uses {
                match seen.iter().find(|s| s.0 == *index) {
                    Some((_, old_domain, old_owner, old_value)) => _need(
                        // `UseOwnerValue` equality: `is` for an original, `==` otherwise.
                        domain == old_domain
                            && owner == *old_owner
                            && same_argument(value, old_value),
                        "PARAMETER_REUSE",
                    )?,
                    None => seen.push((*index, domain, owner, value)),
                }
            }
            seen.sort_by_key(|s| s.0);
            _need(
                seen.iter().enumerate().all(|(i, s)| s.0 == i as i64 + 1),
                "PARAMETER_GAP",
            )?;
            seen.iter().map(|s| s.3.clone()).collect()
        };
        _need(
            native.arguments.len() == expected.len()
                && native
                    .arguments
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| same_argument(a, b)),
            "NATIVE_ARGUMENTS",
        )
    }
}

/// py: `_project/project_refinement_verification.py:1536`
/// A checked segment expression is not authority for completed progress: the page statement and
/// its controls (the frontier's checked values, then `size`).
pub fn page_syntax(
    value: &RefinedQuery,
    frontier: Option<&[PyValue]>,
    size: i64,
) -> Result<(Statement, Vec<PyValue>), Raised> {
    _need(size > 0, "PAGE_SIZE")?;
    let mut controls = Vec::new();
    if let Some(frontier) = frontier {
        let coordinates: Vec<Coordinate> = _page_coordinates(value)
            .iter()
            .map(|c| (**c).clone())
            .collect();
        controls = check_coordinates(frontier, &coordinates).map_err(order_error)?;
    }
    controls.push(PyValue::Int(pyvalue::PyInt::from(size)));
    Ok((_page_statement(value, frontier.is_some())?, controls))
}

/// py: `_project/project_refinement_verification.py:1547`
pub fn _page_coordinates(value: &RefinedQuery) -> Vec<Arc<Coordinate>> {
    let unit = value.units.last().expect("a refinement has units");
    let mut coordinates = unit.order_coordinates.clone();
    coordinates.extend(_shift(
        &unit.coordinates,
        unit.order_coordinates.len() as i64,
        &[],
    ));
    coordinates
}

/// py: `_project/project_refinement_verification.py:1554`
/// One page's syntax: a continuation reads every coordinate, and on MySQL its relations are those
/// of `mysql_reads`.
pub fn _page_statement(value: &RefinedQuery, continuation: bool) -> Result<Statement, Raised> {
    let coordinates = _page_coordinates(value);
    let mut predicate = None;
    if continuation {
        let domain = |c: &Coordinate, key: &str| match c.domain.iter().find(|(k, _)| k == key) {
            Some((_, pyvalue::json::Value::Int(n))) => n
                .decimal_unlimited()
                .parse()
                .map(Arg::Int)
                .unwrap_or(Arg::None),
            Some((_, pyvalue::json::Value::Str(s))) => {
                Arg::Str(s.as_str().unwrap_or_default().to_owned())
            }
            _ => Arg::None,
        };
        let arguments: Vec<Arc<Expr>> = (coordinates.iter().enumerate())
            .map(|(index, c)| {
                Expr::new(
                    "page",
                    vec![
                        Arg::Int(index as i64),
                        Arg::Str(c.tag.clone()),
                        domain(c, "precision"),
                        domain(c, "scale"),
                    ],
                )
            })
            .collect();
        let orders = &value.statement.query.orders;
        let values: Vec<Arc<Expr>> = orders.iter().map(|o| o.value.clone()).collect();
        let directions: Vec<&str> = orders.iter().map(|o| o.direction.as_str()).collect();
        predicate = Some(
            before(
                &arguments,
                &values,
                &directions,
                value.original.fields().family(),
            )
            .map_err(order_error)?,
        );
    }
    let count = if continuation {
        coordinates.len() as i64
    } else {
        0
    };
    let limit = Expr::new(
        "page_limit",
        vec![
            Arg::Int(count),
            Arg::Str("Int".to_owned()),
            Arg::None,
            Arg::None,
        ],
    );
    let mut query = (*value.statement.query).clone();
    query.r#where = predicate;
    query.limit = Some(IntOrExpr::Expr(limit));
    let statement = Statement {
        ctes: value.statement.ctes.clone(),
        query: Arc::new(query),
        recursive: value.statement.recursive,
    };
    let fields = value.original.fields();
    Ok(match fields.family() {
        "mysql" => {
            mysql_reads(statement, fields.limits().nodes).map_err(|e| Raised::value_error(&e.0))?
        }
        _ => statement,
    })
}

/// py: `_project/project_refinement_verification.py:1588`
/// The page's controls once `native` is the checked statement (the whole statement when `size` is
/// None) of `value`.
pub fn verify_native(
    native: &NativeStatement,
    value: &RefinedQuery,
    frontier: Option<&[PyValue]>,
    size: Option<i64>,
    clock: Option<&PyValue>,
) -> Result<Vec<PyValue>, Raised> {
    entry(|| {
        verify_refinement(value)?;
        _need(clock.is_some() == reads_now(value)?, "STATEMENT_CLOCK")?;
        let (expected, controls) = match size {
            None => {
                _need(frontier.is_none(), "PAGE_CONTEXT")?;
                ((*value.statement).clone(), Vec::new())
            }
            Some(size) => page_syntax(value, frontier, size)?,
        };
        _need(same(&*native.statement, &expected), "PAGE_STATEMENT")?;
        // The whole statement is no page: no released path runs it.
        let page = size.is_some() && value.original.fields().family() == "mysql";
        _need(!page || mysql_reads_hold(&native.statement), "MYSQL_READS")?;
        let limits = _syntax_resources(&native.statement, value.original.fields())?;
        _need(
            native.sql.len() as i64 <= limits.sql_bytes
                && native.uses.len() as i64 <= limits.parameters,
            "RESOURCE_LIMIT",
        )?;
        _Bytes::new(native, &value.original, &controls, clock)?.run()?;
        Ok(controls)
    })
}
