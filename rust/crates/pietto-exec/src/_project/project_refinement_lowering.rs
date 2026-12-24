//! Mirror of `pietto._project.project_refinement_lowering` (`src/pietto/_project/project_refinement_lowering.py`, 724 lines; Pietto 191f0eed).
//!
//! Compositional private lowering over the complete verified emission DAG.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission_aggregation::StageKey;
use pietto_emit::_project::project_sql_emission_ast::{
    Producer, ResourceLimits, RowColumn, SQLSymbol, Scan, Unit, resource_limits_of,
};
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::_project::project_sql_emission_extremes::{
    misread_distinct, misread_extremes, misread_operand, misread_rows,
};
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn, last_columns, unit_columns,
};
use pietto_emit::_project::project_sql_emission_joins::{JoinBody, JoinOutput, NATIVE_KINDS};
use pietto_emit::_project::project_sql_emission_results::RowResultUse;
use pietto_emit::_project::project_sql_emission_rows::{
    Realization, RowValue, StageColumn, char_column,
};
use pietto_emit::_project::project_sql_emission_sets::{SetBody, SetColumn};
use pietto_emit::py::{
    BoolOrStr, ResultColumnOrResultGroupColumn as ResultCol,
    SQLColumnOrSQLLiteralColumn as SelectCol, SQLScanOrSQLNamedUse as SelectScan,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::py::SQLNullOrSQLAnchorOrSQLUnary as Constant;
use pietto_results::_project::project_result_output::{
    GeneralOutput, OutputUnit, label_of, source_read_columns,
};

use crate::_project::project_execution::results_raised;
use crate::_project::project_execution_source::RetainedSourceRequirement;
use crate::_project::project_guard_program::column_label;
use crate::_project::project_refinement::{
    UnitRefinement, conjuncts, existence_reads, existence_test,
};
use crate::_project::project_refinement_order::{
    Coordinate, CoordinateAddress as A, before, equality, integer_coordinate, scalar_coordinate,
};
use crate::_project::project_refinement_rendering::{
    Arg, CTE, Expr, Join, Order, Relation, Select, SetQuery, Source, Statement, Syntax, absent_key,
    conjunction, integer, original_aggregate, r#ref, syntax_work,
};
use crate::_project::project_refinement_windows::{WindowRequest, lower_window};
use crate::py::{IntOrExpr, SelectOrSetQuery, ValueError};

/// py: `_project/project_refinement_lowering.py:51`
#[derive(Debug, Clone)]
pub struct Input {
    pub name: String,
    pub fields: Vec<String>,
    pub key_names: Vec<String>,
    pub coordinates: Vec<Arc<Coordinate>>,
    pub order_names: Vec<String>,
    pub order_coordinates: Vec<Arc<Coordinate>>,
    pub directions: Vec<String>,
    pub dependency: i64,
}

impl Input {
    /// `Input(name, fields, key_names, coordinates, dependency=...)`, no order.
    fn new(
        name: String,
        fields: Vec<String>,
        key_names: Vec<String>,
        coordinates: Vec<Arc<Coordinate>>,
        dependency: i64,
    ) -> Self {
        Self {
            name,
            fields,
            key_names,
            coordinates,
            order_names: Vec::new(),
            order_coordinates: Vec::new(),
            directions: Vec::new(),
            dependency,
        }
    }
}

/// py: `_project/project_refinement_lowering.py:62`
pub fn relocated(
    coordinates: &[Arc<Coordinate>],
    offset: i64,
    active: &[(i64, i64)],
) -> Vec<Arc<Coordinate>> {
    (coordinates.iter())
        .map(|c| {
            let mut moved = (**c).clone();
            moved.active = (active.iter().copied())
                .chain(c.active.iter().map(|&(i, v)| (i + offset, v)))
                .collect();
            Arc::new(moved)
        })
        .collect()
}

fn value_error(error: ValueError) -> Raised {
    Raised::value_error(&error.0)
}

fn resource_limit() -> Raised {
    Raised::value_error("REFINEMENT_RESOURCE_LIMIT")
}

fn attribute(message: &str) -> Raised {
    Raised::new("AttributeError", message)
}

fn index_error() -> Raised {
    Raised::new("IndexError", "tuple index out of range")
}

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

/// `tuple(zip(names, values, strict=True))`.
fn pairs(names: &[String], values: Vec<Arc<Expr>>) -> Result<Vec<(String, Arc<Expr>)>, Raised> {
    strict(names.len(), values.len())?;
    Ok(names.iter().cloned().zip(values).collect())
}

/// `(address, *parts)`.
fn addr(address: i64, parts: &[A]) -> A {
    A::Tuple(
        std::iter::once(A::Int(address))
            .chain(parts.iter().cloned())
            .collect(),
    )
}

fn s(text: &str) -> A {
    A::Str(text.to_owned())
}

fn unary(kind: &str, value: Arc<Expr>) -> Arc<Expr> {
    Expr::new(kind, vec![Arg::Expr(value)])
}

fn not(value: Arc<Expr>) -> Arc<Expr> {
    unary("not", value)
}

fn cast_integer(value: Arc<Expr>) -> Arc<Expr> {
    unary("cast_integer", value)
}

/// A source column as its CTE reads it: a `char(n)` as text.
fn source_column(source: &BoundSource, alias: &str, column: &str) -> Arc<Expr> {
    let read = r#ref(alias, column);
    if char_column(source, column) {
        unary("cast_text", read)
    } else {
        read
    }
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

fn values(alias: &str, fields: &[String]) -> Vec<Arc<Expr>> {
    fields.iter().map(|n| r#ref(alias, n)).collect()
}

/// `tuple((n, ref(alias, n)) for n in fields)`.
fn reads(alias: &str, fields: &[String]) -> Vec<(String, Arc<Expr>)> {
    fields
        .iter()
        .map(|n| (n.clone(), r#ref(alias, n)))
        .collect()
}

fn asc(count: usize) -> Vec<&'static str> {
    vec!["asc"; count]
}

fn concat<T: Clone>(a: &[T], b: &[T]) -> Vec<T> {
    a.iter().chain(b).cloned().collect()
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

/// The columns of one output unit (`unit.columns`).
fn output_columns(unit: &OutputUnit) -> Vec<InspectionColumn> {
    match unit {
        OutputUnit::Select(select) => last_columns(&Q::SQLSelect(select.clone())),
        OutputUnit::Unit(unit) => unit_columns(unit),
    }
}

fn realized(realization: &Option<Arc<Realization>>) -> Result<&Realization, Raised> {
    (realization.as_deref()).ok_or_else(|| attribute("'NoneType' object has no attribute 'tag'"))
}

fn scope_name(scope: Option<&Arc<SQLSymbol>>) -> Result<&str, Raised> {
    (scope.map(|s| s.name.as_str()))
        .ok_or_else(|| attribute("'NoneType' object has no attribute 'name'"))
}

fn result_read(column: &ResultCol) -> &Arc<StageColumn> {
    match column {
        ResultCol::ResultColumn(c) => &c.read,
        ResultCol::ResultGroupColumn(c) => &c.read,
    }
}

fn constant(value: &Constant) -> RowValue {
    match value {
        Constant::SQLNull(v) => RowValue::SQLNull(v.clone()),
        Constant::SQLAnchor(v) => RowValue::SQLAnchor(v.clone()),
        Constant::SQLUnary(v) => RowValue::SQLUnary(v.clone()),
    }
}

fn casefold(name: &str) -> String {
    pyvalue::unicode::casefold(&pyvalue::PyStr::from(name))
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// `scalar_coordinate((address, tag, i), realization)` of each item.
fn scalars<'r>(
    address: i64,
    tag: &str,
    realizations: impl IntoIterator<Item = Result<&'r Realization, Raised>>,
) -> Result<Vec<Arc<Coordinate>>, Raised> {
    (realizations.into_iter().enumerate())
        .map(|(i, realization)| {
            let address = addr(address, &[s(tag), A::Int(i as i64)]);
            Ok(Arc::new(
                scalar_coordinate(address, realization?, None).map_err(value_error)?,
            ))
        })
        .collect()
}

/// `(integer_coordinate((address, tag), 0, 0),) + scalars`.
fn class_coordinates(
    address: i64,
    tag: &str,
    scalars: Vec<Arc<Coordinate>>,
) -> Vec<Arc<Coordinate>> {
    std::iter::once(Arc::new(integer_coordinate(addr(address, &[s(tag)]), 0, 0)))
        .chain(scalars)
        .collect()
}

/// The scan a scan unit reads (`unit.scan`).
enum UnitScan<'a> {
    Select(&'a SelectScan),
    Row(&'a Scan),
    Result(&'a Arc<RowResultUse>),
}

/// What one unit's branch decides (the locals `lower` reads after the branch).
struct Branch {
    rule: String,
    dependencies: Vec<i64>,
    key_names: Vec<String>,
    coordinates: Vec<Arc<Coordinate>>,
    order_count: usize,
    order_coordinates: Vec<Arc<Coordinate>>,
    directions: Vec<String>,
    capacity: &'static str,
}

/// The state `lower`'s closures share.
struct Lowering<'a> {
    ast: &'a Ast,
    request: WindowRequest<'a>,
    family: &'a str,
    limits: ResourceLimits,
    prefix: String,
    ctes: Vec<Arc<CTE>>,
    charged_nodes: i64,
    recursive: bool,
    /// Keyed by the identity of a source, a unit or a SELECT body (Python's `inputs` dict).
    inputs: HashMap<usize, Input>,
}

impl Lowering<'_> {
    fn names(&self, kind: &str, count: usize) -> Result<Vec<String>, Raised> {
        if count as i64 > self.limits.columns {
            return Err(resource_limit());
        }
        Ok((0..count)
            .map(|i| format!("{}{kind}{i}", self.prefix))
            .collect())
    }

    /// `publish(name, columns, source, **options)`: `select` carries the columns and options.
    fn publish(&mut self, name: &str, select: Select) -> Result<(), Raised> {
        if select.columns.len() as i64 > self.limits.columns {
            return Err(resource_limit());
        }
        let cte = CTE {
            name: name.to_owned(),
            columns: select.columns.iter().map(|(n, _)| n.clone()).collect(),
            query: SelectOrSetQuery::Select(Arc::new(select)),
        };
        self.charged_nodes +=
            syntax_work(Syntax::Cte(&cte), self.limits.nodes - self.charged_nodes)
                .map_err(value_error)?;
        self.ctes.push(Arc::new(cte));
        Ok(())
    }

    fn exists(&self, source: &str, alias: &str, condition: Arc<Expr>) -> Arc<Expr> {
        let mut select = Select::new(
            vec![(format!("{}one", self.prefix), integer(1))],
            Some(relation(source, alias)),
        );
        select.r#where = Some(condition);
        Expr::new(
            "exists",
            vec![Arg::Query(SelectOrSetQuery::Select(Arc::new(select)))],
        )
    }

    fn input(&self, key: usize) -> Result<&Input, Raised> {
        // shortcut: Python's KeyError names the missing object; a verified DAG never misses one.
        (self.inputs.get(&key)).ok_or_else(|| Raised::new("KeyError", "refinement input"))
    }

    fn input_of(&self, producer: &Producer) -> Result<&Input, Raised> {
        match producer {
            Producer::Source(source) => self.input(ptr(source)),
            Producer::Unit(unit) => self.input(unit_key(unit)),
            Producer::Unnest(unnest) => self.input(ptr(unnest)),
        }
    }

    fn named_input(&self, scan: &UnitScan<'_>) -> Result<&Input, Raised> {
        match scan {
            UnitScan::Select(SelectScan::SQLScan(scan)) => self.input(ptr(&scan.realization)),
            UnitScan::Select(SelectScan::SQLNamedUse(scan)) => self.input(ptr(&scan.cte.body)),
            UnitScan::Row(Scan::Source(scan)) => self.input(ptr(&scan.realization)),
            UnitScan::Row(Scan::Named(scan)) => self.input(unit_key(&scan.body)),
            UnitScan::Row(Scan::Stage(scan)) => self.input(ptr(&scan.body)),
            UnitScan::Row(Scan::Join(scan)) => self.input(ptr(&scan.body)),
            UnitScan::Row(Scan::Result(scan)) | &UnitScan::Result(scan) => {
                self.input(ptr(&scan.body))
            }
        }
    }

    /// One WHERE; each `[not] any(...)` conjunct reads its refined input, as a semi or anti
    /// JOIN's EXISTS does.
    fn r#where(&self, value: &RowValue, alias: &str) -> Result<Arc<Expr>, Raised> {
        if let Some((read, negated)) = existence_test(value) {
            let predicate = (read.predicate.clone()).expect("existence_test reads a predicate");
            let test = self.exists(
                &self.input_of(&read.target.producer)?.name,
                &read.target.symbol.name,
                original_scalar(predicate, alias),
            );
            return Ok(if negated { not(test) } else { test });
        }
        if conjuncts(self.ast, value).len() > 1 && !existence_reads(self.ast, value).is_empty() {
            let RowValue::SQLOperation(operation) = value else {
                unreachable!("several conjuncts come from an AND operation")
            };
            let operands = (operation.operands.iter())
                .map(|o| self.r#where(o, alias).map(Arg::Expr))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Expr::new("and", operands));
        }
        Ok(original_scalar(value.clone(), alias))
    }

    /// Pair equal-class successors; no count, rank, or copy ordinal.
    ///
    /// The recursive native operation is resource bounded by the attempt, and normal
    /// completion is required. A recursion/deadline refusal is never EOF. Keys only label
    /// copies; public values come from the exact quotient. `misread` is `misread_operand` of the
    /// left rows.
    fn set_all_step(
        &mut self,
        left: &Input,
        right: &Input,
        labels: &[String],
        kind: &str,
        name: &str,
        misread: bool,
    ) -> Result<Input, Raised> {
        let family = self.family;
        let [a, b, middle, p] = ["a", "b", "m", "p"].map(|suffix| format!("{name}{suffix}"));
        let all_keys = [left, right];
        let triangle = |n: usize| (n * (n + 1) / 2) as i64;
        if (all_keys.iter()).any(|inp| triangle(inp.key_names.len()) > self.limits.nodes) {
            return Err(resource_limit());
        }
        let mut successor_names = Vec::new();
        for (side, operand) in all_keys.iter().enumerate() {
            let current = values(&a, &operand.key_names);
            let following = values(&b, &operand.key_names);
            let inside = values(&middle, &operand.key_names);
            let ds = asc(current.len());
            let no_between = not(self.exists(
                &operand.name,
                &middle,
                conjunction([
                    equality(&values(&a, labels), &values(&middle, labels)).map_err(value_error)?,
                    before(&current, &inside, &ds, family).map_err(value_error)?,
                    before(&inside, &following, &ds, family).map_err(value_error)?,
                ]),
            ));
            let source = join(
                relation(&operand.name, &a),
                relation(&operand.name, &b),
                "INNER",
                conjunction([
                    equality(&values(&a, labels), &values(&b, labels)).map_err(value_error)?,
                    before(&current, &following, &ds, family).map_err(value_error)?,
                ]),
            );
            let sn = format!("{name}successor{side}");
            successor_names.push(sn.clone());
            let mut columns = pairs(&self.names("c", current.len())?, current.clone())?;
            columns.extend(pairs(&self.names("n", current.len())?, following)?);
            let mut select = Select::new(columns, Some(source));
            select.r#where = Some(no_between);
            self.publish(&sn, select)?;
        }

        let (left_keys, right_keys) = (values(&a, &left.key_names), values(&b, &right.key_names));
        let (pair_left, pair_right) = (
            self.names("l", left_keys.len())?,
            self.names("r", right_keys.len())?,
        );
        let mut initial =
            equality(&values(&a, labels), &values(&b, labels)).map_err(value_error)?;
        for (operand, scope, keys) in [(left, &a, &left_keys), (right, &b, &right_keys)] {
            let test = self.exists(
                &operand.name,
                &middle,
                conjunction([
                    equality(&values(&middle, labels), &values(scope, labels))
                        .map_err(value_error)?,
                    before(
                        &values(&middle, &operand.key_names),
                        keys,
                        &asc(keys.len()),
                        family,
                    )
                    .map_err(value_error)?,
                ]),
            );
            initial = conjunction([initial, not(test)]);
        }
        let pair_names = concat(&pair_left, &pair_right);
        let anchor = Select::new(
            pairs(&pair_names, concat(&left_keys, &right_keys))?,
            Some(join(
                relation(&left.name, &a),
                relation(&right.name, &b),
                "INNER",
                initial,
            )),
        );
        let pair_name = format!("{name}pairs");
        let advance = join(
            relation(&pair_name, &p),
            relation(&successor_names[0], &a),
            "INNER",
            equality(
                &values(&p, &pair_left),
                &values(&a, &self.names("c", pair_left.len())?),
            )
            .map_err(value_error)?,
        );
        let advance = join(
            advance,
            relation(&successor_names[1], &b),
            "INNER",
            equality(
                &values(&p, &pair_right),
                &values(&b, &self.names("c", pair_right.len())?),
            )
            .map_err(value_error)?,
        );
        let step = Select::new(
            pairs(
                &pair_names,
                concat(
                    &values(&a, &self.names("n", pair_left.len())?),
                    &values(&b, &self.names("n", pair_right.len())?),
                ),
            )?,
            Some(advance),
        );
        self.ctes.push(Arc::new(CTE {
            name: pair_name.clone(),
            columns: pair_names,
            query: SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
                left: SelectOrSetQuery::Select(Arc::new(anchor)),
                right: SelectOrSetQuery::Select(Arc::new(step)),
                kind: "UNION".to_owned(),
                quantifier: "ALL".to_owned(),
            })),
        }));
        let quotient = format!("{name}classes");
        let mut classes = Select::new(
            pairs(labels, values(&a, labels))?,
            Some(relation(&left.name, &a)),
        );
        classes.make_distinct(misread);
        self.publish(&quotient, classes)?;
        let paired = self.exists(
            &pair_name,
            &p,
            equality(&values(&p, &pair_left), &left_keys).map_err(value_error)?,
        );
        let selected = if kind == "INTERSECT" {
            paired
        } else {
            not(paired)
        };
        let mut columns = pairs(labels, values(&b, labels))?;
        columns.extend(pairs(&left.key_names, left_keys)?);
        let mut select = Select::new(
            columns,
            Some(join(
                relation(&left.name, &a),
                relation(&quotient, &b),
                "INNER",
                equality(&values(&a, labels), &values(&b, labels)).map_err(value_error)?,
            )),
        );
        select.r#where = Some(selected);
        self.publish(name, select)?;
        Ok(Input::new(
            name.to_owned(),
            labels.to_vec(),
            left.key_names.clone(),
            left.coordinates.clone(),
            -1,
        ))
    }

    /// A set unit (`type(unit) is SetBody`).
    fn set_unit(
        &mut self,
        unit: &SetBody,
        address: i64,
        terminal: &str,
        public_names: &[String],
    ) -> Result<Branch, Raised> {
        let widths = (unit.operands.iter())
            .map(|o| Ok(self.input_of(&o.producer)?.coordinates.len()))
            .collect::<Result<Vec<usize>, Raised>>()?;
        let (kind, quantifier) = (unit.kind.value(), unit.quantifier.value());
        let columns = self.limits.columns;
        if (kind, quantifier) == ("union", "all")
            && (1 + widths.iter().sum::<usize>() + public_names.len()) as i64 > columns
        {
            return Err(resource_limit());
        }
        let widest = widths.iter().copied().max().unwrap_or_default();
        if quantifier == "all" && kind != "union" && 2 * widest as i64 > columns {
            return Err(resource_limit());
        }
        let rule = format!("set_{kind}_{quantifier}");
        let mut operands: Vec<Input> = Vec::new();
        for (j, operand) in unit.operands.iter().enumerate() {
            let inp = self.input_of(&operand.producer)?.clone();
            let alias = &operand.symbol.name;
            let name = format!("{terminal}operand{j}");
            strict(public_names.len(), operand.columns.len())?;
            let mut columns: Vec<(String, Arc<Expr>)> = (public_names.iter())
                .zip(&operand.columns)
                .map(|(n, c)| (n.clone(), r#ref(alias, &c.name)))
                .collect();
            columns.extend(pairs(&inp.key_names, values(alias, &inp.key_names))?);
            self.publish(
                &name,
                Select::new(columns, Some(relation(&inp.name, alias))),
            )?;
            operands.push(Input {
                name,
                fields: public_names.to_vec(),
                ..inp
            });
        }
        let dependencies = operands.iter().map(|o| o.dependency).collect();
        let (kind, quantifier) = (kind.to_uppercase(), quantifier.to_uppercase());
        let mut capacity = "structural_keys";
        let (key_names, coordinates);
        let fold = |queries: Vec<Select>, kind: &str, quantifier: &str| {
            (queries.into_iter())
                .map(|q| SelectOrSetQuery::Select(Arc::new(q)))
                .reduce(|left, right| {
                    SelectOrSetQuery::SetQuery(Arc::new(SetQuery {
                        left,
                        right,
                        kind: kind.to_owned(),
                        quantifier: quantifier.to_owned(),
                    }))
                })
                .ok_or_else(|| Raised::new("IndexError", "list index out of range"))
        };
        if (kind.as_str(), quantifier.as_str()) == ("UNION", "ALL") {
            let mut found = vec![Arc::new(integer_coordinate(
                addr(address, &[s("branch")]),
                0,
                operands.len() as i64 - 1,
            ))];
            for (j, inp) in operands.iter().enumerate() {
                let offset = found.len() as i64;
                found.extend(relocated(&inp.coordinates, offset, &[(0, j as i64)]));
            }
            key_names = self.names("k", found.len())?;
            coordinates = found;
            let mut queries = Vec::new();
            for (j, inp) in operands.iter().enumerate() {
                let alias = format!("{terminal}union");
                let mut key_exprs = vec![cast_integer(integer(j as i64))];
                for (k, other) in operands.iter().enumerate() {
                    if k == j {
                        key_exprs.extend(values(&alias, &other.key_names));
                    } else {
                        let keys = other.coordinates.iter();
                        key_exprs.extend(keys.map(|k| absent_key(self.family, operands.len(), k)));
                    }
                }
                let mut columns = pairs(public_names, values(&alias, public_names))?;
                columns.extend(pairs(&key_names, key_exprs)?);
                queries.push(Select::new(columns, Some(relation(&inp.name, &alias))));
            }
            self.ctes.push(Arc::new(CTE {
                name: terminal.to_owned(),
                columns: concat(public_names, &key_names),
                query: fold(queries, "UNION", "ALL")?,
            }));
        } else if quantifier == "DISTINCT" {
            // A MySQL INTERSECT or EXCEPT, as in the emitted SQL: a column that may be NULL is
            // nullable in every operand, and DISTINCT below keeps the quotient at one reader.
            // A key lookup in the table of a MySQL UNION DISTINCT finds no NULL, so one that
            // may hold one is a UNION ALL that its one reader takes DISTINCT.
            let removing = self.family == "mysql" && kind != "UNION";
            let proven = |column: &SetColumn| {
                column.inputs.iter().all(|c| {
                    (c.realization.as_ref()).is_some_and(|r| r.nullable == BoolOrStr::Bool(false))
                })
            };
            let unique = self.family == "mysql" && kind == "UNION";
            let unique = unique && !unit.columns.iter().all(|column| proven(column));
            let mut reads = values("s", public_names);
            for (read, column) in reads.iter_mut().zip(&unit.columns) {
                if removing && !proven(column) {
                    let null = Expr::new("null", Vec::new());
                    let parts = [conjunction([]), read.clone(), null];
                    *read = Expr::new("case", parts.map(Arg::Expr).to_vec());
                }
            }
            let queries = (operands.iter())
                .map(|inp| {
                    Ok(Select::new(
                        pairs(public_names, reads.clone())?,
                        Some(relation(&inp.name, "s")),
                    ))
                })
                .collect::<Result<Vec<_>, Raised>>()?;
            let quotient = format!("{terminal}quotient");
            self.ctes.push(Arc::new(CTE {
                name: quotient.clone(),
                columns: public_names.to_vec(),
                query: fold(queries, &kind, if unique { "ALL" } else { "DISTINCT" })?,
            }));
            let found = scalars(
                address,
                "class",
                unit.columns.iter().map(|c| Ok(&*c.realization)),
            )?;
            coordinates = class_coordinates(address, "class", found);
            key_names = self.names("k", coordinates.len())?;
            let mut key_exprs = vec![cast_integer(integer(0))];
            key_exprs.extend(values("s", public_names));
            let mut columns = pairs(public_names, values("s", public_names))?;
            columns.extend(pairs(&key_names, key_exprs)?);
            let mut select = Select::new(columns, Some(relation(&quotient, "s")));
            select.distinct = removing || unique;
            self.publish(terminal, select)?;
        } else {
            self.recursive = true;
            capacity = "structural_successor_pairing_native_resource_terminal";
            let mut current = operands.first().ok_or_else(index_error)?.clone();
            for (j, operand) in operands.iter().skip(1).enumerate() {
                let name = format!("{terminal}fold{j}");
                // The steps before make every later left side a JOIN.
                let misread =
                    j == 0 && misread_operand(self.ast, self.family, &unit.operands[0].producer);
                current =
                    self.set_all_step(&current, operand, public_names, &kind, &name, misread)?;
            }
            coordinates = current.coordinates.clone();
            key_names = current.key_names.clone();
            self.publish(
                terminal,
                Select::new(
                    reads("s", &concat(public_names, &key_names)),
                    Some(relation(&current.name, "s")),
                ),
            )?;
        }
        Ok(Branch {
            rule,
            dependencies,
            key_names,
            coordinates,
            order_count: 0,
            order_coordinates: Vec::new(),
            directions: Vec::new(),
            capacity,
        })
    }

    /// A JOIN unit (`type(unit) is JoinBody`).
    fn join_unit(
        &mut self,
        unit: &JoinBody,
        address: i64,
        terminal: &str,
        public_names: &[String],
    ) -> Result<Branch, Raised> {
        let join_kind = unit.kind();
        let rule = format!("join_{}", join_kind.value());
        let (left, right) = (&unit.inputs.0, &unit.inputs.1);
        let mut li = self.input_of(&left.producer)?.clone();
        let mut ri = self.input_of(&right.producer)?.clone();
        let dependencies = vec![li.dependency, ri.dependency];
        let (la, ra) = (&left.symbol.name, &right.symbol.name);
        if self.family == "mysql" && ["left", "right"].contains(&join_kind.value()) {
            let side = usize::from(join_kind.value() == "left");
            let inp = if side == 1 { &ri } else { &li };
            let materialized = format!("{terminal}nullable{side}");
            // Including the complete injective key makes DISTINCT a bijection.
            // It prevents MySQL merging/folding nullable derived constants.
            let fields = [&inp.fields[..], &inp.order_names, &inp.key_names].concat();
            let mut select = Select::new(reads("s", &fields), Some(relation(&inp.name, "s")));
            select.distinct = true;
            self.publish(&materialized, select)?;
            if side == 1 {
                ri.name = materialized;
            } else {
                li.name = materialized;
            }
        }
        let mut condition = Vec::new();
        for e in &unit.equalities {
            condition.push(Expr::new(
                "=",
                vec![
                    Arg::Expr(r#ref(scope_name(e.left_scope.as_ref())?, &e.left.name)),
                    Arg::Expr(r#ref(scope_name(e.right_scope.as_ref())?, &e.right.name)),
                ],
            ));
        }
        condition.extend((unit.predicate.clone()).map(|p| original_scalar(p, "")));
        let condition = conjunction(condition);
        strict(public_names.len(), unit.columns.len())?;
        let mut columns = Vec::new();
        for (n, c) in public_names.iter().zip(&unit.columns) {
            let (scope, read) = match c {
                JoinOutput::Column(c) => (c.scope.as_ref(), &c.read),
                JoinOutput::Group(c) => (c.scope(), &c.read),
                JoinOutput::Withheld(_) => {
                    return Err(attribute("'WithheldPort' object has no attribute 'scope'"));
                }
            };
            columns.push((n.clone(), r#ref(scope_name(scope)?, &read.name)));
        }
        let (source, predicate, coordinates, key_exprs);
        if let Some(membership) = unit.membership {
            source = relation(&li.name, la);
            let test = self.exists(&ri.name, ra, condition);
            predicate = Some(if membership == "not_exists" {
                not(test)
            } else {
                test
            });
            coordinates = li.coordinates.clone();
            key_exprs = values(la, &li.key_names);
        } else {
            let native = NATIVE_KINDS(join_kind)
                .ok_or_else(|| Raised::new("KeyError", join_kind.value()))?;
            let native_kind = native.split(' ').next().unwrap_or_default();
            source = join(
                relation(&li.name, la),
                relation(&ri.name, ra),
                native_kind,
                condition,
            );
            predicate = None;
            let mut found: Vec<Arc<Coordinate>> = Vec::new();
            let mut exprs = Vec::new();
            for (side, inp, scope) in [(0, &li, la), (1, &ri, ra)] {
                let presence = found.len() as i64;
                found.push(Arc::new(integer_coordinate(
                    addr(address, &[s("presence"), A::Int(side)]),
                    0,
                    1,
                )));
                found.extend(relocated(&inp.coordinates, presence + 1, &[(presence, 1)]));
                let first = inp.key_names.first().ok_or_else(index_error)?;
                exprs.push(cast_integer(Expr::new(
                    "case",
                    vec![
                        Arg::Expr(unary("is_null", r#ref(scope, first))),
                        Arg::Expr(integer(0)),
                        Arg::Expr(integer(1)),
                    ],
                )));
                exprs.extend(values(scope, &inp.key_names));
            }
            coordinates = found;
            key_exprs = exprs;
        }
        let key_names = self.names("k", coordinates.len())?;
        columns.extend(pairs(&key_names, key_exprs)?);
        let mut select = Select::new(columns, Some(source));
        select.r#where = predicate;
        self.publish(terminal, select)?;
        Ok(Branch {
            rule,
            dependencies,
            key_names,
            coordinates,
            order_count: 0,
            order_coordinates: Vec::new(),
            directions: Vec::new(),
            capacity: "structural_keys",
        })
    }

    /// A unit over one scan: a SELECT, a row body or a result body.
    fn scan_unit(
        &mut self,
        unit: &OutputUnit,
        address: i64,
        terminal: &str,
        public_names: &[String],
    ) -> Result<Branch, Raised> {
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
                return Err(attribute("'ValuesBody' object has no attribute 'scan'"));
            }
            OutputUnit::Unit(Unit::Join(_) | Unit::Set(_)) => {
                unreachable!("set and JOIN units have their own branches")
            }
        };
        let alias = alias.name.as_str();
        let inp = self.named_input(&scan)?.clone();
        let mut dependencies = vec![inp.dependency];
        let mut relation_name = inp.name.clone();
        let mut key_exprs = values(alias, &inp.key_names);
        let mut coordinates = inp.coordinates.clone();
        if named {
            key_exprs.insert(0, cast_integer(integer(address)));
            coordinates = std::iter::once(Arc::new(integer_coordinate(
                addr(address, &[s("use")]),
                address,
                address,
            )))
            .chain(relocated(&coordinates, 1, &[]))
            .collect();
        }
        let mut order_exprs = values(alias, &inp.order_names);
        let mut order_coordinates = inp.order_coordinates.clone();
        let mut directions = inp.directions.clone();
        let (aggregation, predicate, window) = match unit {
            OutputUnit::Unit(Unit::Row(body)) => (
                body.aggregation.as_ref(),
                body.predicate.as_ref(),
                body.window.is_some(),
            ),
            _ => (None, None, false),
        };
        let mut filter = None;
        if let Some(predicate) = predicate {
            for read in existence_reads(self.ast, &predicate.value) {
                dependencies.push(self.input_of(&read.target.producer)?.dependency);
            }
            filter = Some(self.r#where(&predicate.value, alias)?);
        }
        if window && let Some(condition) = filter.take() {
            // WHERE belongs before the original window's input relation.
            // Materialize that boundary once, without duplicating or
            // rebinding its retained scalar expression inside member scans.
            relation_name = format!("{terminal}filtered");
            let fields = [&inp.fields[..], &inp.key_names, &inp.order_names].concat();
            let mut select = Select::new(reads(alias, &fields), Some(relation(&inp.name, alias)));
            select.r#where = Some(condition);
            self.publish(&relation_name, select)?;
        }
        let mut columns = Vec::new();
        let mut groups = Vec::new();
        let mut rule = "projection";
        let mut capacity = "structural_keys";
        if let Some(aggregation) = aggregation {
            rule = if aggregation.keys.is_empty() {
                "global"
            } else {
                "grouped"
            };
            let keys: Vec<&Arc<StageColumn>> = (aggregation.keys.iter())
                .map(|k| match k {
                    StageKey::Key(c) => &c.read,
                    StageKey::Group(c) => &c.read,
                })
                .collect();
            groups = keys.iter().map(|read| r#ref(alias, &read.name)).collect();
            key_exprs = std::iter::once(cast_integer(integer(0)))
                .chain(groups.iter().cloned())
                .collect();
            let found = scalars(
                address,
                "group",
                keys.iter().map(|r| realized(&r.realization)),
            )?;
            coordinates = class_coordinates(address, "group", found);
            (order_exprs, order_coordinates, directions) = Default::default();
        }
        if let OutputUnit::Unit(Unit::Result(body)) = unit {
            rule = "result";
            if body.distinct.is_some() {
                let quotient = format!("{terminal}quotient");
                let names: Vec<String> = (body.columns.iter())
                    .map(|c| result_read(c).name.clone())
                    .collect();
                let mut select =
                    Select::new(reads(alias, &names), Some(relation(&inp.name, alias)));
                select.make_distinct(misread_distinct(self.ast, self.family, body));
                self.publish(&quotient, select)?;
                relation_name = quotient;
                key_exprs = std::iter::once(cast_integer(integer(0)))
                    .chain(values(alias, &names))
                    .collect();
                let found = scalars(
                    address,
                    "class",
                    (body.columns.iter()).map(|c| match c {
                        ResultCol::ResultColumn(c) => realized(&c.column.realization),
                        ResultCol::ResultGroupColumn(c) => realized(&c.column.realization),
                    }),
                )?;
                coordinates = class_coordinates(address, "class", found);
                (order_exprs, order_coordinates, directions) = Default::default();
            }
            if let Some(order) = &body.order {
                order_exprs = (order.items.iter())
                    .map(|item| r#ref(alias, &item.read.name))
                    .collect();
                order_coordinates = scalars(
                    address,
                    "order",
                    (order.items.iter()).map(|item| realized(&item.read.realization)),
                )?;
                directions = order.items.iter().map(|i| i.direction.clone()).collect();
            }
        }
        let name_at = |position: usize| public_names.get(position).cloned().ok_or_else(index_error);
        match unit {
            OutputUnit::Select(select) => {
                for (position, column) in select.columns.iter().enumerate() {
                    let value = match column {
                        SelectCol::SQLLiteralColumn(c) if c.value.is_some() => {
                            original_scalar(constant(c.value.as_ref().expect("checked")), alias)
                        }
                        SelectCol::SQLLiteralColumn(c) => r#ref(alias, &c.symbol.name),
                        SelectCol::SQLColumn(c) => r#ref(alias, &c.symbol.name),
                    };
                    columns.push((name_at(position)?, value));
                }
            }
            OutputUnit::Unit(Unit::Row(body)) => {
                let misread = misread_extremes(self.ast, self.family, body);
                for (position, column) in body.columns.iter().enumerate() {
                    let value = match column {
                        RowColumn::AggregateValue(c) => {
                            original_aggregate(c.clone(), alias, misread.contains(c))
                        }
                        RowColumn::Window(c) => {
                            let width = inp.key_names.len() + c.specification.orders.len();
                            if (width * (width + 1) / 2) as i64 > self.limits.nodes {
                                return Err(resource_limit());
                            }
                            rule = "window";
                            capacity = "original_native_call_range_structural_frame_endpoints";
                            let (extra, value) = lower_window(
                                c,
                                self.request,
                                self.ast,
                                &relation_name,
                                alias,
                                &inp.key_names,
                                &format!("{terminal}w{position}"),
                                misread_rows(
                                    self.ast,
                                    self.family,
                                    &body.scan,
                                    body.predicate.as_deref(),
                                ),
                            )
                            .map_err(value_error)?;
                            self.ctes.extend(extra);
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
                    columns.push((name_at(position)?, value));
                }
            }
            OutputUnit::Unit(Unit::Result(body)) => {
                for (position, column) in body.columns.iter().enumerate() {
                    columns.push((name_at(position)?, r#ref(alias, &result_read(column).name)));
                }
            }
            OutputUnit::Unit(_) => unreachable!("matched above"),
        }
        let key_names = self.names("k", coordinates.len())?;
        let order_names = self.names("o", order_exprs.len())?;
        columns.extend(pairs(&key_names, key_exprs.clone())?);
        columns.extend(pairs(&order_names, order_exprs.clone())?);
        let mut select = Select::new(columns, Some(relation(&relation_name, alias)));
        if let OutputUnit::Unit(Unit::Result(body)) = unit {
            strict(order_exprs.len(), directions.len())?;
            select.orders = (order_exprs.iter().zip(&directions))
                .map(|(v, d)| {
                    Arc::new(Order {
                        value: v.clone(),
                        direction: d.clone(),
                    })
                })
                .chain(key_exprs.into_iter().map(|v| Arc::new(Order::new(v))))
                .collect();
            select.limit = (body.limit.as_ref())
                .map(|l| {
                    l.count()
                        .map(IntOrExpr::Int)
                        .ok_or_else(|| Raised::value_error("REFINEMENT_LIMIT"))
                })
                .transpose()?;
        }
        select.r#where = filter;
        select.groups = groups;
        self.publish(terminal, select)?;
        Ok(Branch {
            rule: rule.to_owned(),
            dependencies,
            key_names,
            coordinates,
            order_count: order_exprs.len(),
            order_coordinates,
            directions,
            capacity,
        })
    }
}

/// `lower`'s result: the units, the statement and its private prefix.
pub type Lowered = (Vec<Arc<UnitRefinement>>, Arc<Statement>, String);

/// py: `_project/project_refinement_lowering.py:69`
///
/// # Errors
/// `ValueError` REFINEMENT_RESOURCE_LIMIT, REFINEMENT_ORIGINAL_COLUMN, the coordinate and order
/// laws' categories and `lower_window`'s; `source_read_columns`' refusals; Python's
/// AttributeError, KeyError, IndexError and strict `zip` ValueError where the verified DAG has
/// another shape.
pub fn lower(
    output: &GeneralOutput,
    sources: &[Arc<RetainedSourceRequirement>],
) -> Result<Lowered, Raised> {
    static NO_ARENA: std::sync::LazyLock<Ast> = std::sync::LazyLock::new(Ast::default);
    type Parts<'a> = (
        WindowRequest<'a>,
        &'a Ast,
        &'a str,
        &'a [Arc<BoundSource>],
        ResourceLimits,
        HashMap<usize, Vec<String>>,
    );
    let (request, ast, family, request_sources, limits, select_names): Parts<'_> =
        match &output.artifact {
            InspectionArtifact::Project(project) => {
                let base = (project.fields())
                    .ok_or_else(|| attribute("an artifact without the base fields"))?;
                let request = &*base.request;
                let mut select_names = HashMap::new();
                if let Q::SQLSelect(select) = &base.ast {
                    for c in &select.ctes {
                        let names = c.columns.iter().map(|s| s.name.clone()).collect();
                        select_names.insert(ptr(&c.body), names);
                    }
                }
                (
                    WindowRequest::Project(request),
                    &*base.arena,
                    request.family.as_str(),
                    &request.sources[..],
                    resource_limits_of(&request.family, &request.premises),
                    select_names,
                )
            }
            InspectionArtifact::Compiled(base) => (
                WindowRequest::Compiled(&base.request),
                &*NO_ARENA,
                base.request.family.as_str(),
                &base.request.sources[..],
                resource_limits_of(&base.request.family, &base.request.premises),
                HashMap::new(),
            ),
        };
    let mut reserved: Vec<String> = (request_sources.iter())
        .flat_map(|s| s.fields.iter().map(|f| f.column.clone()))
        .collect();
    for unit in &output.units {
        for column in &output_columns(unit) {
            reserved.push(label_of(column).map_err(results_raised)?.to_owned());
        }
    }
    if family == "mysql" {
        reserved = reserved.iter().map(|n| casefold(n)).collect();
    }
    let mut prefix = "__pietto_r2_".to_owned();
    let mut suffix = 0;
    while reserved.iter().any(|n| n.starts_with(&prefix)) {
        suffix += 1;
        prefix = format!("__pietto_r2_{suffix}_");
    }
    let mut l = Lowering {
        ast,
        request,
        family,
        limits,
        prefix: prefix.clone(),
        ctes: Vec::new(),
        charged_nodes: 0,
        recursive: false,
        inputs: HashMap::new(),
    };

    let source_reads = source_read_columns(output).map_err(results_raised)?;
    for (position, requirement) in sources.iter().enumerate() {
        let source = &requirement.source;
        let at = position as i64;
        let name = format!("{prefix}source{position}");
        let alias = format!("{prefix}base");
        let fields = (source_reads.get(position))
            .ok_or_else(|| Raised::new("IndexError", "list index out of range"))?
            .clone();
        let tokens = &requirement.token_columns;
        let key_names = l.names("k", 1 + tokens.len())?;
        let mut coordinates = vec![Arc::new(integer_coordinate(
            A::Tuple(vec![s("source"), A::Int(at)]),
            at,
            at,
        ))];
        coordinates.extend((0..tokens.len()).map(|j| {
            Arc::new(integer_coordinate(
                A::Tuple(vec![s("source"), A::Int(at), s("token"), A::Int(j as i64)]),
                i64::MIN,
                i64::MAX,
            ))
        }));
        let mut columns: Vec<_> = (fields.iter())
            .map(|n| (n.clone(), source_column(source, &alias, n)))
            .collect();
        columns.push((key_names[0].clone(), cast_integer(integer(at))));
        columns.extend(
            (key_names[1..].iter())
                .zip(tokens)
                .map(|(n, physical)| (n.clone(), cast_integer(r#ref(&alias, physical)))),
        );
        let table = Relation {
            name: vec![source.namespace.clone(), source.name.clone()],
            alias,
        };
        l.publish(
            &name,
            Select::new(columns, Some(Source::Relation(Arc::new(table)))),
        )?;
        let input = Input::new(name, fields, key_names, coordinates, -at - 1);
        l.inputs.insert(ptr(source), input);
    }

    let mut units: Vec<Arc<UnitRefinement>> = Vec::new();
    for (address, unit) in output.units.iter().enumerate() {
        let at = address as i64;
        let first = l.ctes.len();
        let terminal = format!("{prefix}unit{address}");
        let mut public_names: Vec<String> = match (select_names.get(&output_key(unit)), unit) {
            (Some(names), _) => names.clone(),
            (None, OutputUnit::Unit(unit)) => {
                unit.cte_columns().iter().map(|s| s.name.clone()).collect()
            }
            (None, OutputUnit::Select(_)) => Vec::new(),
        };
        if public_names.is_empty() {
            public_names = (output_columns(unit).iter())
                .map(|c| label_of(c).map(str::to_owned).map_err(results_raised))
                .collect::<Result<_, _>>()?;
        }
        if family == "mysql"
            && public_names
                .iter()
                .map(|n| casefold(n))
                .collect::<HashSet<_>>()
                .len()
                != public_names.len()
        {
            public_names = l.names("v", public_names.len())?;
        }
        let branch = match unit {
            OutputUnit::Unit(Unit::Set(body)) => l.set_unit(body, at, &terminal, &public_names)?,
            OutputUnit::Unit(Unit::Join(body)) => {
                l.join_unit(body, at, &terminal, &public_names)?
            }
            _ => l.scan_unit(unit, at, &terminal, &public_names)?,
        };
        let order_names = l.names("o", branch.order_count)?;
        units.push(Arc::new(UnitRefinement {
            original: unit.clone(),
            address: at,
            rule: branch.rule,
            dependencies: branch.dependencies,
            ctes: l.ctes[first..].to_vec(),
            terminal: terminal.clone(),
            public_names: public_names.clone(),
            key_names: branch.key_names.clone(),
            coordinates: branch.coordinates.clone(),
            order_names: order_names.clone(),
            order_coordinates: branch.order_coordinates.clone(),
            directions: branch.directions.clone(),
            capacity: branch.capacity.to_owned(),
        }));
        let input = Input {
            name: terminal,
            fields: public_names,
            key_names: branch.key_names,
            coordinates: branch.coordinates,
            order_names,
            order_coordinates: branch.order_coordinates,
            directions: branch.directions,
            dependency: at,
        };
        l.inputs.insert(output_key(unit), input);
    }
    let last = units
        .last()
        .ok_or_else(|| Raised::new("IndexError", "list index out of range"))?;
    let alias = format!("{prefix}result");
    strict(output.columns.len(), last.public_names.len())?;
    let mut final_columns: Vec<(String, Arc<Expr>)> = (output.columns.iter())
        .zip(&last.public_names)
        .map(|(column, name)| (column_label(column).to_owned(), r#ref(&alias, name)))
        .collect();
    let tail = concat(&last.order_names, &last.key_names);
    final_columns.extend(reads(&alias, &tail));
    let directions =
        (last.directions.iter().cloned()).chain(last.key_names.iter().map(|_| "asc".to_owned()));
    strict(tail.len(), last.directions.len() + last.key_names.len())?;
    let mut query = Select::new(final_columns, Some(relation(&last.terminal, &alias)));
    query.orders = (tail.iter().zip(directions))
        .map(|(n, direction)| {
            Arc::new(Order {
                value: r#ref(&alias, n),
                direction,
            })
        })
        .collect();
    let statement = Arc::new(Statement {
        ctes: l.ctes,
        query: Arc::new(query),
        recursive: l.recursive,
    });
    syntax_work(Syntax::Statement(&statement), limits.nodes).map_err(value_error)?;
    Ok((units, statement, prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relocated_prefixes_and_shifts_active_conditions() {
        let mut c = integer_coordinate(A::Int(0), 0, 1);
        c.active = vec![(0, 1), (2, 0)];
        let moved = relocated(&[Arc::new(c)], 3, &[(1, 5)]);
        assert_eq!(moved[0].active, vec![(1, 5), (3, 1), (5, 0)]);
        assert_eq!(
            strict(1, 2).unwrap_err().message,
            "zip() argument 2 is longer than argument 1"
        );
    }
}
