//! The keys that a MySQL statement hides from every index (`pietto_sql::sql::mysql_lookups`). The
//! verifier takes a hidden key as it takes a plain one, and asks for no reason.

use super::mysql::{Place, Tests, merged_inputs, rowless, split_tests, where_place};
use super::*;
use pietto_ast::ast_nodes::{Definition, Id, RelationshipTemplate, ShapeItem, SourceDef};
use pietto_plan::_project::project_sql_emission_parameters::same_value;
use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputCandidateKey;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_semantic::semantic::data_rules::{references, relationship};
use pietto_sql::sql::mysql_lookups::{
    Choice, Column, Declared, Form, Grouping, Input, Kind, Limit, Output, PAIRED, Part, Reads,
    Relation, TESTED, Test, choose, nested_tests,
};
use pyvalue::PyStr;

use crate::_project::project_sql_emission_aggregation::{AggregateKeyColumn, ranked_body};
use crate::_project::project_sql_emission_ast::{ValueRoot, row_value_roots};
use crate::_project::project_sql_emission_contract::BoundSource;
use crate::_project::project_sql_emission_joins::JoinEquality;
use crate::_project::project_sql_emission_pushed::extended;
use crate::_project::project_sql_emission_unread as unread;
use crate::py::ResultColumnOrResultGroupColumn::{ResultColumn, ResultGroupColumn};

/// Where a key stands.
#[derive(Clone)]
enum Site {
    Test(Arc<SQLOperation>),
    Equality(Arc<JoinEquality>),
    Group(Arc<AggregateKeyColumn>),
}

/// The comparisons and the equalities whose columns a statement hides, and its hidden group keys.
#[derive(Default)]
pub(super) struct Hidden {
    /// Each comparison and the positions of its columns to hide.
    pub tests: HashMap<Arc<SQLOperation>, [bool; 2]>,
    pub equalities: HashSet<Arc<JoinEquality>>,
    pub keys: HashSet<*const AggregateKeyColumn>,
}

/// The keys that the statement of `units` hides. `kept` are the units that MySQL does not merge,
/// whatever they hold, and `apart` says of a comparison that a column of it has a COALESCE already.
pub(super) fn hidden_keys(
    ast: &Ast,
    request: WriterRequest<'_>,
    units: &[Unit],
    nullable: &HashSet<Unit>,
    kept: &dyn Fn(&Unit) -> bool,
    apart: &dyn Fn(&Arc<SQLOperation>) -> bool,
) -> Hidden {
    let mut model = Model {
        ast,
        positions: (units.iter().enumerate())
            .map(|(at, unit)| (unit, at))
            .collect(),
        nullable,
        joined_tests: HashMap::new(),
        test_inputs: HashMap::new(),
        apart,
    };
    let mut statement: Vec<_> = units.iter().map(|unit| model.unit(unit)).collect();
    for (relation, unit) in statement.iter_mut().zip(units) {
        relation.merges &= !kept(unit);
    }
    let times = times_read(&statement);
    // A body beside its row, which MySQL runs for each such row, is no unit: what it reads seems unread.
    let last = units.len().saturating_sub(1);
    for (at, relation) in statement.iter_mut().enumerate() {
        relation.other |= times[at] == 0 && relation.merges && at != last;
    }
    let mut found = Hidden::default();
    let declared = declared(request, units);
    for (sites, choice) in choose(&statement, &declared) {
        if choice != Choice::Hidden {
            continue;
        }
        for site in sites {
            match site {
                Site::Test(test) => {
                    found.tests.insert(test, [true; 2]);
                }
                Site::Equality(pair) => drop(found.equalities.insert(pair)),
                Site::Group(key) => drop(found.keys.insert(Arc::as_ptr(&key))),
            }
        }
    }
    let ranges = model.ranges(units, kept, &statement, &times, &declared);
    found.tests.extend(ranges);
    for (site, side) in nested_tests(&statement) {
        if let Site::Test(test) = site
            && test.operands.iter().enumerate().all(|(i, value)| {
                let kind = if i == side {
                    "join_port"
                } else {
                    "source_port"
                };
                matches!(value,
                RowValue::SQLStageReference(read) if read.realization.tag == "Int"
                    && read.column.terminal.kind() == kind)
            })
        {
            found.tests.entry(test.clone()).or_default()[side] = true;
        }
    }
    found
}

/// Whether a value of this type can be a hidden key.
pub(super) fn exact(column: &rows::StageColumn) -> bool {
    let of = column.realization.as_deref();
    of.is_some_and(|of| matches!(of.tag.as_str(), "Int" | "Decimal"))
}

/// The JOINs through which a unit reads a column, the last first, each with its side, and the table
/// and the field of it that it is, None where MySQL computes it or stores a relation with it.
#[derive(Default, Clone, PartialEq, Eq, Hash)]
struct Route {
    joins: Vec<(usize, usize)>,
    field: Option<(Table, String)>,
}

impl Route {
    /// The JOIN of which these two come from different sides.
    fn parts(&self, other: &Self) -> Option<usize> {
        let mut both = self.joins.iter().zip(&other.joins);
        let (own, other) = both.find(|(own, other)| own != other)?;
        (own.0 == other.0).then_some(own.0)
    }

    /// The JOIN and the side that read the relation itself, whichever unit asks.
    fn input(&self) -> Option<&(usize, usize)> {
        self.joins.last()
    }
}

/// A table of a statement: the address of its source.
pub(super) type Table = usize;
type Read = Relation<Table, Site>;
/// The columns that conditions compare with known values, each with whether from below and from above;
/// an equality does both.
type Given = HashMap<Column, [bool; 2]>;

struct Model<'a> {
    ast: &'a Ast,
    positions: HashMap<&'a Unit, usize>,
    nullable: &'a HashSet<Unit>,
    /// Which JOIN a test merges into in this unit, then by input for the range pass.
    joined_tests: HashMap<Arc<SQLBlockRead>, Kind>,
    test_inputs: HashMap<(usize, usize), Kind>,
    apart: &'a dyn Fn(&Arc<SQLOperation>) -> bool,
}

impl Model<'_> {
    fn unit(&mut self, unit: &Unit) -> Read {
        let mut found = Read {
            inputs: Vec::new(),
            filters: Vec::new(),
            outputs: Vec::new(),
            grouping: None,
            merges: merged_inputs(unit).is_some(),
            limit: Limit::None,
            other: false,
        };
        self.joined_tests.clear();
        let mut joined = Vec::new();
        let field = |input: usize, read: &rows::StageColumn| {
            let name = read.name.clone();
            Output::Field(Column { input, name })
        };
        match unit {
            Unit::Row(body) => {
                self.row(body, unit, &mut found, &mut joined);
            }
            Unit::Result(body) => {
                let scanned = Producer::Unit(Unit::Row(body.scan.body.clone()));
                self.input(&mut found, &scanned, Kind::Inner);
                for column in &body.columns {
                    match column {
                        ResultColumn(column) => {
                            let output = field(0, &column.read);
                            found.outputs.push((column.label.clone(), output));
                        }
                        ResultGroupColumn(_) => found.other = true,
                    }
                }
                if body.limit.is_some() {
                    found.limit = Limit::First;
                }
            }
            Unit::Join(join) => {
                self.join(join, unit, &mut found, &mut joined);
                for column in &join.columns {
                    match column {
                        JoinOutput::Column(column) => {
                            let input = Self::side(join, column.scope.as_ref());
                            let output = input.map(|input| field(input, &column.read));
                            found
                                .outputs
                                .extend(output.map(|item| (column.label.clone(), item)));
                        }
                        _ => found.other = true,
                    }
                }
            }
            Unit::Set(body) => {
                for operand in &body.operands {
                    self.input(&mut found, &operand.producer, Kind::Operand);
                }
                for column in &body.columns {
                    let reads = (column.inputs.iter().enumerate()).map(|(input, read)| Column {
                        input,
                        name: read.name.clone(),
                    });
                    let output = Output::Computed(reads.collect());
                    found.outputs.push((column.label.clone(), output));
                }
            }
            Unit::Values(_) => {}
        }
        for root in row_value_roots(std::slice::from_ref(unit)) {
            let ValueRoot::Value(value) = root else {
                continue;
            };
            for node in rows::value_nodes(&value) {
                if let RowValue::SQLBlockRead(read) = &node {
                    // value_nodes visits the outer test before its predicate.
                    let kind = self.joined_tests.get(read).copied().unwrap_or(Kind::Again);
                    if let Some(predicate) = &read.predicate {
                        self.tests(predicate, Place::Test, kind);
                    }
                    if joined.contains(read) {
                        continue;
                    }
                    // Keep memberships and nested tests as values for lookup keys.
                    if kind != Kind::Again {
                        self.test_inputs
                            .insert((self.positions[unit], found.inputs.len()), kind);
                    }
                    // A question that stands as a value, for which MySQL may run what it reads again.
                    found.other = true;
                    self.input(&mut found, &read.target.producer, Kind::Again);
                }
            }
        }
        found
    }

    fn input(&self, found: &mut Read, producer: &Producer, kind: Kind) {
        let reads = match producer {
            Producer::Source(bound) => Reads::Table(Arc::as_ptr(bound).addr()),
            Producer::Unit(Unit::Values(rows)) if rows.function.is_none() => Reads::List,
            Producer::Unit(unit) => match self.positions.get(unit) {
                Some(at) => Reads::Relation(*at),
                None => Reads::List,
            },
            Producer::Unnest(_) => Reads::List,
        };
        // A list has no key: rows of a function, of a list column or of a body beside its row.
        found.other |= matches!(reads, Reads::List)
            && !matches!(producer, Producer::Unit(Unit::Values(rows)) if rows.function.is_none());
        found.inputs.push(Input::new(reads, kind));
    }

    fn row(
        &mut self,
        body: &Arc<RowBody>,
        unit: &Unit,
        found: &mut Read,
        joined: &mut Vec<Arc<SQLBlockRead>>,
    ) {
        let scanned = match &body.scan {
            Scan::Source(scan) => Producer::Source(scan.realization.clone()),
            Scan::Named(scan) => Producer::Unit(scan.body.clone()),
            Scan::Stage(scan) => Producer::Unit(Unit::Row(scan.body.clone())),
            Scan::Join(scan) => Producer::Unit(Unit::Join(scan.body.clone())),
            Scan::Result(scan) => Producer::Unit(Unit::Row(scan.body.clone())),
            Scan::Input(scan) => scan.producer.clone(),
        };
        self.input(found, &scanned, Kind::Inner);
        found.other |= !body.laterals.is_empty();
        let scope = |scope: Option<&Arc<SQLSymbol>>| {
            let own = scope.is_none_or(|scope| Arc::ptr_eq(scope, body.scan.symbol()));
            own.then_some(0)
        };
        if let Some(predicate) = &body.predicate {
            let bare = !self.nullable.contains(unit);
            let place = where_place(body);
            self.condition(
                &predicate.value,
                None,
                bare.then_some(place),
                &scope,
                found,
                joined,
            );
        }
        for column in &body.columns {
            let read = match column {
                RowColumn::Carry(c) => &c.read,
                RowColumn::AggregateKey(c) => &c.read,
                RowColumn::AggregateProjection(c) => &c.read,
                RowColumn::WindowProjection(c) => &c.read,
                RowColumn::Value(c) => {
                    let read = columns(&c.value, &scope).unwrap_or_default();
                    let output = match &c.value {
                        RowValue::SQLStageReference(_) => {
                            read.into_iter().next().map(Output::Field)
                        }
                        _ => Some(Output::Computed(read)),
                    };
                    found
                        .outputs
                        .extend(output.map(|output| (c.label.clone(), output)));
                    continue;
                }
                RowColumn::AggregateValue(_) | RowColumn::Window(_) => continue,
                RowColumn::Collect(_) | RowColumn::ResultGroup(_) => {
                    found.other = true;
                    continue;
                }
            };
            let Ok(label) = stages::column_label(column) else {
                continue;
            };
            let name = read.name.clone();
            let output = Output::Field(Column { input: 0, name });
            found.outputs.push((label.to_owned(), output));
        }
        // What the totals and the windows read; a condition on one passes to none of them.
        let mut totals = Vec::new();
        for root in row_value_roots(&[Unit::Row(body.clone())]) {
            if let ValueRoot::Value(value) | ValueRoot::Again(value) = &root {
                totals.extend(columns(value, &scope).unwrap_or_default());
            }
        }
        found.outputs.push((String::new(), Output::Total(totals)));
        if let Some(stage) = body.aggregation.as_deref()
            && !stage.keys.is_empty()
        {
            let key = |key: &StageKey| match key {
                StageKey::Key(key) => Some(Column {
                    input: 0,
                    name: key.read.name.clone(),
                }),
                StageKey::Group(_) => None,
            };
            let extreme = |function: &str| matches!(function, "min" | "max");
            // An index that begins with the other keys does not hold this one.
            let site = stage.keys.iter().find_map(|key| match key {
                StageKey::Key(key) if exact(&key.read) => Some(Site::Group(key.clone())),
                _ => None,
            });
            found.grouping = Some(Grouping {
                keys: stage.keys.iter().map(key).collect(),
                extremes: !stage.values.is_empty()
                    && stage.values.iter().all(|value| extreme(&value.function)),
                site: site.filter(|_| !ranked_body("mysql", Some(stage))),
            });
        }
    }

    /// The input of a JOIN that has the name `scope`.
    fn side(join: &JoinBody, scope: Option<&Arc<SQLSymbol>>) -> Option<usize> {
        let sides = [&join.inputs.0, &join.inputs.1];
        (sides.iter()).position(|side| scope.is_some_and(|name| Arc::ptr_eq(name, &side.symbol)))
    }

    fn join(
        &mut self,
        join: &JoinBody,
        unit: &Unit,
        found: &mut Read,
        joined: &mut Vec<Arc<SQLBlockRead>>,
    ) {
        use AuthoredJoinKind::{Anti, Cross, Inner, Left, Semi};
        let bare = !self.nullable.contains(unit);
        let kind = match join.kind() {
            Semi if bare && !rowless(join) => Kind::Any,
            Anti if bare && !rowless(join) => Kind::NotAny,
            Inner | Cross => Kind::Inner,
            Left => Kind::Left,
            _ => Kind::Again,
        };
        found.other |= kind == Kind::Again || join.latest.is_some();
        let (left, right) = &join.inputs;
        self.input(found, &left.producer, Kind::Inner);
        self.input(found, &right.producer, kind);
        let scope = |scope: Option<&Arc<SQLSymbol>>| Self::side(join, scope);
        for pair in &join.equalities {
            let sides = [
                (&pair.left_scope, &pair.left),
                (&pair.right_scope, &pair.right),
            ];
            let types = sides.map(|(_, read)| &**read.realization());
            let plain = rows::equality_types("mysql", &types)
                .is_ok_and(|casts| casts.iter().all(Option::is_none));
            let sides = sides.map(|(name, read)| {
                Some(Column {
                    input: scope(name.as_ref())?,
                    name: read.name.clone(),
                })
            });
            let part = Part::Comparison {
                equality: true,
                sides: sides.clone(),
                exact: exact(&pair.left) && exact(&pair.right),
                hides: plain,
                site: Site::Equality(pair.clone()),
            };
            let read: Vec<_> = sides.into_iter().flatten().collect();
            let test = Test {
                form: Form::Equal(read.clone()),
                read,
                site: None,
            };
            found.other |= !found.inputs[1].take(test, part);
        }
        if let Some(on) = &join.predicate {
            let place = match kind {
                _ if join.membership.is_some() => {
                    self.tests(on, Place::Rerun, kind);
                    None
                }
                Kind::Inner if bare => Some(Place::Once),
                _ => None,
            };
            self.condition(on, Some(1), place, &scope, found, joined);
        }
    }

    /// A semijoin merges into its parent, including an antijoin. A negative test
    /// starts its own antijoin unless a nullable operand keeps it a subquery.
    fn tests(&mut self, condition: &RowValue, place: Place, parent: Kind) -> Tests {
        let tests = split_tests(self.ast, Some(condition), place).1;
        for (test, semijoin) in &tests {
            if *semijoin {
                self.joined_tests.insert(test.clone(), parent);
            } else if rows::checked_block_read_operands(self.ast, test, "mysql").is_ok_and(
                |sides| {
                    sides
                        .iter()
                        .all(|side| side.nullable == BoolOrStr::Bool(false))
                },
            ) {
                self.joined_tests.insert(test.clone(), Kind::NotAny);
            }
        }
        tests
    }

    /// Take in a condition, of the JOIN of the input `position` or of a WHERE. MySQL joins its tests where
    /// it has a `place`.
    fn condition(
        &mut self,
        condition: &RowValue,
        position: Option<usize>,
        place: Option<Place>,
        scope: &dyn Fn(Option<&Arc<SQLSymbol>>) -> Option<usize>,
        found: &mut Read,
        joined: &mut Vec<Arc<SQLBlockRead>>,
    ) {
        let tests = place.map_or_else(Vec::new, |place| self.tests(condition, place, Kind::Any));
        for part in conjuncts(self.ast, condition) {
            let inner = match part {
                RowValue::SQLOperation(node) if node.kind == "not" => &node.operands[0],
                _ => part,
            };
            if let RowValue::SQLBlockRead(test) = inner
                && test.kind == "exists"
                && let Some((_, semijoin)) = tests.iter().find(|(known, _)| known == test)
            {
                joined.push(test.clone());
                let kind = if *semijoin { Kind::Any } else { Kind::NotAny };
                self.input(found, &test.target.producer, kind);
                let at = found.inputs.len() - 1;
                let own = |name: Option<&Arc<SQLSymbol>>| match name {
                    Some(name) if Arc::ptr_eq(name, &test.target.symbol) => Some(at),
                    _ => scope(name),
                };
                for part in test
                    .predicate
                    .iter()
                    .flat_map(|item| conjuncts(self.ast, item))
                {
                    let taken = columns(part, &own).is_some_and(|read| {
                        let (form, site) = (self.form(part, &own), self.site(part));
                        found.inputs[at].take(Test { read, form, site }, self.part(part, &own))
                    });
                    found.other |= !taken;
                }
                continue;
            }
            let read = columns(part, scope);
            found.other |= read.is_none();
            let test = Test {
                read: read.unwrap_or_default(),
                form: self.form(part, scope),
                site: self.site(part),
            };
            match position {
                Some(at) => {
                    found.other |= !found.inputs[at].take(test, self.part(part, scope));
                }
                None => found.filters.push(test),
            }
        }
    }

    fn form(
        &self,
        part: &RowValue,
        scope: &dyn Fn(Option<&Arc<SQLSymbol>>) -> Option<usize>,
    ) -> Form {
        let RowValue::SQLOperation(node) = part else {
            return Form::Other;
        };
        let known = |side: &RowValue| columns(side, scope).is_some_and(|read| read.is_empty());
        let operator = node.original.operator(self.ast).unwrap_or_default();
        let form = match (node.kind.as_str(), node.operands.as_slice()) {
            ("comparison", [left, right]) => {
                let sides = [left, right]
                    .map(|side| (columns(side, scope).unwrap_or_default(), is_column(side)));
                Form::of(operator, sides)
            }
            ("between", [value, low, high]) => {
                let bounds = [low, high].map(|side| rows::written_literal_value(self.ast, side));
                let differ = match bounds {
                    [Some((_, low)), Some((_, high))] => {
                        same_value(&low, &high).is_ok_and(|same| !same)
                    }
                    _ => false,
                };
                Form::range(is_column(value), [low, high].map(known), differ)
            }
            ("membership", [value, options @ ..]) => {
                let negated = node.original.negated(self.ast);
                Form::among(is_column(value), negated, options.iter().map(known))
            }
            ("conditional", [yes, _, no])
                if matches!(
                    rows::written_literal_value(self.ast, yes),
                    Some((_, PyValue::Bool(true)))
                ) && matches!(
                    rows::written_literal_value(self.ast, no),
                    Some((_, PyValue::Bool(false)))
                ) =>
            {
                return Form::Case;
            }
            _ => return Form::Other,
        };
        match form {
            Form::Value | Form::Known
                if self.site(part).is_none() && !operator.ends_with("like") =>
            {
                Form::Other
            }
            _ => form,
        }
    }

    /// The range comparisons beside an equality of an INNER JOIN that bound a column of a table on one
    /// side alone. Where no index serves the equality and MySQL reads that table last, it finds the
    /// rows of the range anew for each row of the other relation by an index of the column, most of
    /// the table each time, in place of a hash join by the equality. The width of the rows alone
    /// can decide which of the two it reads last. A column of an outer JOIN's missing rows stays plain,
    /// and so does each range where the program names few rows to start from ([`named`]). One between two
    /// dimensions joined to a fact by their bare declared keys keeps one side plain:
    /// an index of the range can find the facts of a few days alone.
    fn ranges(
        &self,
        units: &[Unit],
        kept: &dyn Fn(&Unit) -> bool,
        statement: &[Read],
        times: &[usize],
        declared: &Declared<Table>,
    ) -> Vec<(Arc<SQLOperation>, [bool; 2])> {
        let mut equal: Vec<(Route, Route)> = Vec::new();
        let mut direct = Vec::new();
        let mut given = vec![Given::new(); units.len()];
        let mut required = HashSet::new();
        let mut bounds: HashMap<Route, HashSet<bool>> = HashMap::new();
        let mut found = Vec::new();
        // MySQL makes an outer JOIN an inner one for a plain comparison of its missing rows alone.
        let filled = |route: &Route| {
            (route.joins.iter()).any(|(at, side)| match &units[*at] {
                Unit::Join(join) => <[bool; 2]>::from(extended(join))[*side],
                _ => false,
            })
        };
        for (at, unit) in units.iter().enumerate() {
            let condition = match unit {
                Unit::Join(join) => {
                    let inner = join.kind() == AuthoredJoinKind::Inner;
                    join.predicate.as_ref().filter(|_| inner)
                }
                Unit::Row(body) => body.predicate.as_ref().map(|test| &test.value),
                _ => None,
            };
            let route = |name: Option<&Arc<SQLSymbol>>,
                         column: &str,
                         kept: &dyn Fn(&Unit) -> bool| match unit {
                Unit::Join(join) => {
                    let side = Self::side(join, name)?;
                    let input = [&join.inputs.0, &join.inputs.1][side];
                    let mut route = self.route(&input.producer, column, kept);
                    route.joins.insert(0, (at, side));
                    Some(route)
                }
                Unit::Row(body) => {
                    let own = name.is_none_or(|name| Arc::ptr_eq(name, body.scan.symbol()));
                    own.then(|| self.route(&unread::scanned(&body.scan), column, kept))
                }
                _ => None,
            };
            if let Some(test) = condition.filter(|_| !self.nullable.is_empty()) {
                // A second reader may keep the missing rows.
                let stop = |unit: &Unit| {
                    kept(unit) || self.positions.get(unit).is_some_and(|&i| times[i] > 1)
                };
                required.extend(required_sides(self.ast, test, true, &|read| {
                    route(read.scope.as_ref(), &read.column.name, &stop)
                }));
            }
            let route = |name: Option<&Arc<SQLSymbol>>, column: &str| route(name, column, kept);
            if let Unit::Join(join) = unit {
                equal.extend(join.equalities.iter().filter_map(|pair| {
                    let left = route(pair.left_scope.as_ref(), &pair.left.name)?;
                    let right = route(pair.right_scope.as_ref(), &pair.right.name)?;
                    direct.push((left.clone(), right.clone()));
                    Some((left, right))
                }));
            }
            let scope = |name: Option<&Arc<SQLSymbol>>| match unit {
                Unit::Join(join) => Self::side(join, name),
                Unit::Row(body) => {
                    let own = name.is_none_or(|name| Arc::ptr_eq(name, body.scan.symbol()));
                    own.then_some(0)
                }
                _ => None,
            };
            for part in condition.map_or(Vec::new(), |on| conjuncts(self.ast, on)) {
                if let Some((column, by)) = self.given(part, &scope) {
                    give(&mut given[at], column, by);
                }
                // MySQL turns the comparison of a NOT around.
                let (part, turned) = match part {
                    RowValue::SQLOperation(node) if node.kind == "not" => (&node.operands[0], true),
                    _ => (part, false),
                };
                let RowValue::SQLOperation(test) = part else {
                    continue;
                };
                let Some(operator) = test.original.operator(self.ast) else {
                    continue;
                };
                let range = operator.starts_with(['<', '>']);
                if test.kind != "comparison" || !range && (turned || operator != "==") {
                    continue;
                }
                let sides: Vec<Option<Vec<Route>>> = (test.operands.iter())
                    .map(|side| {
                        let reads = rows::value_nodes(side).into_iter();
                        let reads = reads.filter_map(|node| match node {
                            RowValue::SQLStageReference(read) => {
                                Some(route(read.scope.as_ref(), &read.column.name))
                            }
                            RowValue::SQLBlockRead(_) | RowValue::SQLCapturedReference(_) => {
                                Some(None)
                            }
                            _ => None,
                        });
                        reads.collect()
                    })
                    .collect();
                let mut tables = Vec::new();
                for (position, (side, routes)) in test.operands.iter().zip(&sides).enumerate() {
                    if let Some([own]) = routes.as_deref()
                        && is_column(side)
                        && own.field.is_some()
                        && range
                    {
                        let below = operator.starts_with('<') == (turned != (position == 0));
                        bounds.entry(own.clone()).or_default().insert(below);
                        tables.push(own.clone());
                    }
                }
                let [Some(left), Some(right)] = sides.as_slice() else {
                    continue;
                };
                let pairs = || left.iter().flat_map(|a| right.iter().map(move |b| (a, b)));
                let mut parted = pairs().map(|(a, b)| a.parts(b));
                let Some(Some(join)) = parted.next() else {
                    continue;
                };
                if !parted.all(|other| other == Some(join)) {
                    continue;
                }
                let sides = pairs().map(|(a, b)| (a.clone(), b.clone()));
                if !range {
                    // References inside arithmetic connect the inputs, but are not
                    // keys on which MySQL can look up a dimension.
                    if test.operands.iter().all(is_column) {
                        direct.extend(sides.clone());
                    }
                    equal.extend(sides);
                } else if !left.iter().chain(right).any(filled)
                    && matches!(
                        self.part(part, &|_| Some(0)),
                        Part::Comparison { hides: true, .. }
                    )
                {
                    found.push((join, tables, sides.collect::<Vec<_>>(), test.clone()));
                }
            }
        }
        let inner = |at: usize| matches!(&units[at], Unit::Join(join) if join.kind() == AuthoredJoinKind::Inner);
        if found.is_empty() {
            return Vec::new();
        }
        let named = named(units, statement, times, declared, self, &required, given);
        let joined: HashSet<usize> = equal.iter().filter_map(|(a, b)| a.parts(b)).collect();
        // A complete unique key must be joined to the same fact input.
        let keyed = |own: &Route, fact: &Route| {
            let same = |field: &String| {
                let matches = |(a, b): (&Route, &Route)| {
                    a.input() == own.input()
                        && b.input() == fact.input()
                        && a.field.as_ref().is_some_and(|of| of.1 == *field)
                };
                direct
                    .iter()
                    .any(|(a, b)| matches((a, b)) || matches((b, a)))
            };
            let keys = own
                .field
                .as_ref()
                .and_then(|(table, _)| declared.unique.get(table));
            (keys.into_iter().flatten()).any(|key| !key.is_empty() && key.iter().all(same))
        };
        let star = |(a, b): &(Route, Route)| {
            let own = [a.input(), b.input()];
            let apart = |(c, d): &(Route, Route)| {
                own != [c.input(), d.input()] && own != [d.input(), c.input()]
            };
            let joined = |fact: &Route| {
                fact.input().is_some()
                    && !own.contains(&fact.input())
                    && keyed(a, fact)
                    && keyed(b, fact)
            };
            equal.iter().all(apart) && direct.iter().any(|(c, d)| joined(c) || joined(d))
        };
        (found.into_iter())
            .filter(|(join, tables, _, _)| {
                joined.contains(join)
                    && !named.contains(join)
                    && inner(*join)
                    && !tables.is_empty()
                    && tables.iter().all(|own| bounds[own].len() == 1)
            })
            .map(|(_, tables, sides, test)| {
                let one = tables.len() == 2 && matches!(sides.as_slice(), [pair] if star(pair));
                (test, [true, !one])
            })
            .collect()
    }

    /// The column that a condition compares with known values, and how ([`Given`]).
    fn given(
        &self,
        part: &RowValue,
        scope: &dyn Fn(Option<&Arc<SQLSymbol>>) -> Option<usize>,
    ) -> Option<(Column, [bool; 2])> {
        let RowValue::SQLOperation(node) = part else {
            return None;
        };
        let known = |side: &RowValue| columns(side, scope).is_some_and(|read| read.is_empty());
        let operator = node.original.operator(self.ast).unwrap_or_default();
        let (value, by) = match (node.kind.as_str(), node.operands.as_slice()) {
            ("comparison", [left, right]) => {
                let turned = !is_column(left);
                let (value, other) = if turned { (right, left) } else { (left, right) };
                let above = operator.starts_with('<') != turned;
                let by = match operator {
                    "==" => [true; 2],
                    "<" | "<=" | ">" | ">=" => [!above, above],
                    _ => return None,
                };
                (value, known(other).then_some(by)?)
            }
            ("membership", [value, others @ ..]) if !node.original.negated(self.ast) => {
                (value, others.iter().all(known).then_some([true; 2])?)
            }
            ("between", [value, others @ ..]) => {
                (value, others.iter().all(known).then_some([true; 2])?)
            }
            ("logical", sides) if operator == "or" => {
                let mut sides = sides.iter().map(|side| self.given(side, scope));
                let (column, first) = sides.next()??;
                return sides
                    .try_fold(first, |by, side| {
                        let (_, own) = side.filter(|(own, _)| *own == column)?;
                        Some([by[0] && own[0], by[1] && own[1]])
                    })
                    .map(|by| (column, by));
            }
            _ => return None,
        };
        let read = is_column(value).then(|| columns(value, scope))??;
        Some((read.into_iter().next()?, by))
    }

    /// Where the column `name` of an input comes from, through the units that MySQL merges.
    fn route(&self, input: &Producer, name: &str, kept: &dyn Fn(&Unit) -> bool) -> Route {
        let unit = match input {
            Producer::Source(bound) => {
                return Route {
                    joins: Vec::new(),
                    field: Some((Arc::as_ptr(bound).addr(), name.to_owned())),
                };
            }
            Producer::Unit(unit) => unit,
            Producer::Unnest(_) => return Route::default(),
        };
        let at = self.positions.get(unit);
        let Some(at) = at.filter(|_| merged_inputs(unit).is_some() && !kept(unit)) else {
            return Route::default();
        };
        match unit {
            Unit::Row(body) => {
                let read = body.columns.iter().find_map(|column| match column {
                    RowColumn::Carry(c) if c.label == name => Some(&*c.read.name),
                    RowColumn::Value(c) if c.label == name => match &c.value {
                        RowValue::SQLStageReference(read) => Some(&*read.column.name),
                        _ => None,
                    },
                    _ => None,
                });
                let below = unread::scanned(&body.scan);
                read.map_or_else(Route::default, |read| self.route(&below, read, kept))
            }
            Unit::Result(body) => {
                let read = body.columns.iter().find_map(|column| match column {
                    ResultColumn(c) if c.label == name => Some(&*c.read.name),
                    _ => None,
                });
                let below = Producer::Unit(Unit::Row(body.scan.body.clone()));
                read.map_or_else(Route::default, |read| self.route(&below, read, kept))
            }
            Unit::Join(join) => {
                let read = join.columns.iter().find_map(|column| match column {
                    JoinOutput::Column(c) if c.label == name => {
                        Some((Self::side(join, c.scope.as_ref())?, &*c.read.name))
                    }
                    _ => None,
                });
                read.map_or_else(Route::default, |(side, read)| {
                    let input = [&join.inputs.0, &join.inputs.1][side];
                    let mut route = self.route(&input.producer, read, kept);
                    route.joins.insert(0, (*at, side));
                    route
                })
            }
            _ => Route::default(),
        }
    }

    /// A conjunct as the model has it.
    fn part(
        &self,
        part: &RowValue,
        scope: &dyn Fn(Option<&Arc<SQLSymbol>>) -> Option<usize>,
    ) -> Part<Site> {
        let value = rows::written_literal_value(self.ast, part);
        if matches!(value, Some((_, PyValue::Bool(true)))) {
            return Part::True;
        }
        let node = match part {
            RowValue::SQLOperation(node) if node.kind == "conditional" => return Part::Case,
            RowValue::SQLOperation(node) if ["comparison", "between"].contains(&&*node.kind) => {
                node
            }
            _ => return Part::Other,
        };
        let sides = match node.operands.as_slice() {
            [left, right] => [Some(left), Some(right)],
            _ => [None, None],
        };
        let of = |side: &RowValue| rows::realization_of(self.ast, side, "mysql").tag.clone();
        let exact =
            |side: &RowValue| is_column(side) && ["Int", "Decimal"].contains(&of(side).as_str());
        Part::Comparison {
            equality: node.original.operator(self.ast) == Some("=="),
            exact: sides.into_iter().all(|side| side.is_some_and(exact)),
            sides: sides.map(|side| columns(side.filter(|side| is_column(side))?, scope)?.pop()),
            hides: self.hides(node, PAIRED),
            site: Site::Test(node.clone()),
        }
    }

    /// Whether MySQL reads a comparison, a range or an `in` as it stands, of values of `types`, with its
    /// columns in a COALESCE too.
    fn hides(&self, node: &Arc<SQLOperation>, types: &[&str]) -> bool {
        let stands = |(at, side): (usize, &RowValue)| {
            types.contains(&&*rows::realization_of(self.ast, side, "mysql").tag)
                && rows::test_cast(self.ast, "mysql", node, at).is_none()
                && !rows::read_as_float(self.ast, "mysql", node, side)
        };
        let casts = rows::equality_operands(self.ast, "mysql", node);
        node.operands.iter().enumerate().all(stands)
            && casts.iter().all(Option::is_none)
            && !(self.apart)(node)
    }

    /// A comparison, a range or an `in` that can hide its columns.
    fn site(&self, part: &RowValue) -> Option<Site> {
        let RowValue::SQLOperation(node) = part else {
            return None;
        };
        let operator = node.original.operator(self.ast).unwrap_or_default();
        let kinds = ["comparison", "between", "membership"];
        (kinds.contains(&&*node.kind) && !operator.ends_with("like") && self.hides(node, TESTED))
            .then(|| Site::Test(node.clone()))
    }
}

/// JOIN sides whose NULL-extended rows a WHERE or INNER JOIN removes. Follow only
/// direct fields through merged inputs. Either arm of an OR must remove the row.
fn required_sides(
    ast: &Ast,
    test: &RowValue,
    expected: bool,
    route: &dyn Fn(&rows::SQLStageReference) -> Option<Route>,
) -> HashSet<(usize, usize)> {
    let mut tested = std::slice::from_ref(test);
    if let RowValue::SQLOperation(node) = test {
        tested = match (node.kind.as_str(), node.operands.as_slice()) {
            ("not", [inner]) => return required_sides(ast, inner, !expected, route),
            ("logical", [left, right]) => {
                let mut sides = required_sides(ast, left, expected, route);
                let other = required_sides(ast, right, expected, route);
                if (node.original.operator(ast) == Some("and")) == expected {
                    sides.extend(other);
                } else {
                    sides.retain(|side| other.contains(side));
                }
                return sides;
            }
            ("comparison", operands) => operands,
            ("null_test", operands) if node.original.negated(ast) == expected => operands,
            ("between" | "membership", [value, ..]) => std::slice::from_ref(value),
            _ => &[],
        };
    }
    tested
        .iter()
        .filter_map(|value| match value {
            RowValue::SQLStageReference(read) => route(read),
            _ => None,
        })
        .flat_map(|route| route.joins)
        .collect()
}

/// How often the relations of a statement read each of them.
fn times_read(statement: &[Read]) -> Vec<usize> {
    let mut times = vec![0; statement.len()];
    for input in statement.iter().flat_map(|relation| &relation.inputs) {
        if let Reads::Relation(read) = input.reads {
            times[read] += 1;
        }
    }
    times
}

/// Note how a condition bounds a column; whether that is new.
fn give(given: &mut Given, column: Column, by: [bool; 2]) -> bool {
    let known = given.entry(column).or_default();
    let before = *known;
    *known = [before[0] || by[0], before[1] || by[1]];
    *known != before
}

/// The JOINs of which the program names the rows of one side, so that MySQL finds a range for each of
/// these few alone: rows by known values of a unique key or both its bounds, a list, a total of all
/// rows, or rows whose key equals a column of such a relation. A test of another field, as of a kind,
/// can leave much of a table. And the JOINs that MySQL may run again for each row outside.
fn named(
    units: &[Unit],
    statement: &[Read],
    times: &[usize],
    declared: &Declared<Table>,
    model: &Model<'_>,
    required: &HashSet<(usize, usize)>,
    mut given: Vec<Given>,
) -> HashSet<usize> {
    let one = |unit: &Unit| matches!(unit, Unit::Row(body) if body.aggregation.as_ref().is_some_and(|stage| stage.keys.is_empty()));
    let mut few: Vec<bool> = units.iter().map(one).collect();
    let side = |few: &[bool], given: &[Given], at: usize, input: usize| {
        let fixed = |name: &String| {
            let name = name.clone();
            given[at].get(&Column { input, name }) == Some(&[true; 2])
        };
        match &statement[at].inputs[input].reads {
            Reads::Table(table) => (declared.unique.get(table).into_iter().flatten())
                .any(|key| !key.is_empty() && key.iter().all(fixed)),
            Reads::Relation(read) => few[*read],
            Reads::List => !statement[at].other,
        }
    };
    let parts = |unit: &Unit, name: &str| match unit {
        Unit::Row(body) => {
            unread::partitions(&mut body.columns.iter()).is_none_or(|keys| keys.contains(name))
        }
        _ => true,
    };
    // MySQL passes a condition to no relation that two read, nor through a LIMIT, and below windows
    // only on a column that each of them partitions by.
    let pass = |given: &mut [Given], at: usize, stored: bool| {
        let mut changed = false;
        for (column, by) in given[at].clone() {
            if let Reads::Relation(read) = statement[at].inputs[column.input].reads
                && times[read] == 1
                && (stored || statement[read].merges)
                && statement[read].limit == Limit::None
                && let Some(Output::Field(below)) = statement[read].output(&column.name)
                && parts(&units[read], &below.name)
            {
                changed |= give(&mut given[read], below.clone(), by);
            }
        }
        changed
    };
    // A filter merged into the ON of an outer JOIN or an antijoin, or read beside a row,
    // cannot reach a stored relation. Keep a WHERE above that JOIN in the first pass.
    let last = units.len().saturating_sub(1);
    let mut again: Vec<bool> = (statement.iter().enumerate())
        .map(|(at, relation)| times[at] == 0 && relation.merges && at != last)
        .collect();
    let mut joined = again.clone();
    let mut deferred = Vec::new();
    for (at, relation) in statement.iter().enumerate().rev() {
        if joined[at] && !given[at].is_empty() {
            deferred.push((at, std::mem::take(&mut given[at])));
        }
        let outer = match &units[at] {
            Unit::Join(join) => <[bool; 2]>::from(extended(join)),
            _ => [false; 2],
        };
        let last_input = usize::from(matches!(units[at], Unit::Join(_)));
        for (position, input) in relation.inputs.iter().enumerate() {
            if let Reads::Relation(read) = input.reads {
                let value = input.kind == Kind::Again && position > last_input;
                // Keep joined tests with their reader, but not independently evaluated values.
                let kind = model
                    .test_inputs
                    .get(&(at, position))
                    .copied()
                    .unwrap_or(input.kind);
                let merged = kind == Kind::Any
                    || position == 0
                    || position == 1
                        && matches!(&units[at], Unit::Join(join) if join.membership.is_none());
                let missing =
                    outer.get(position) == Some(&true) && !required.contains(&(at, position));
                joined[read] |= (joined[at] && merged || missing || kind == Kind::NotAny)
                    && statement[read].merges;
                again[read] |= (again[at] || value) && statement[read].merges;
            }
        }
    }
    for at in (0..statement.len()).rev() {
        pass(&mut given, at, true);
    }
    // These tests and the key of a JOIN still reach relations that MySQL merges.
    for (at, tests) in deferred {
        for (column, by) in tests {
            give(&mut given[at], column, by);
        }
    }
    let mut changed = true;
    while std::mem::take(&mut changed) {
        for (at, relation) in statement.iter().enumerate().rev() {
            for (position, input) in relation.inputs.iter().enumerate() {
                let pairs = input.pairs.iter().filter(|_| input.kind != Kind::Again);
                for pair in pairs {
                    let [one, other] = &pair.sides;
                    for (own, other) in [(one, other), (other, one)] {
                        let drops = matches!(input.kind, Kind::Inner | Kind::Any);
                        if (own.input == position || drops) && side(&few, &given, at, other.input) {
                            changed |= give(&mut given[at], own.clone(), [true; 2]);
                        }
                    }
                }
            }
            changed |= pass(&mut given, at, false);
        }
        for (at, unit) in units.iter().enumerate() {
            let own = match unit {
                Unit::Join(_) => {
                    let tested = matches!(statement[at].inputs[1].kind, Kind::Any | Kind::NotAny);
                    side(&few, &given, at, 0) && (tested || side(&few, &given, at, 1))
                }
                Unit::Row(_) | Unit::Result(_) => side(&few, &given, at, 0),
                _ => false,
            };
            if own && !few[at] {
                few[at] = true;
                changed = true;
            }
        }
    }
    (units.iter().enumerate())
        .filter(|(at, unit)| {
            matches!(unit, Unit::Join(_))
                && (again[*at] || (0..2).any(|input| side(&few, &given, *at, input)))
        })
        .map(|(at, _)| at)
        .collect()
}

pub(super) fn is_column(value: &RowValue) -> bool {
    matches!(
        value,
        RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
    )
}

/// The columns that a part of a condition reads, by the inputs that `scope` names. None where it asks
/// another relation or reads another row.
fn columns(
    part: &RowValue,
    scope: &dyn Fn(Option<&Arc<SQLSymbol>>) -> Option<usize>,
) -> Option<Vec<Column>> {
    let mut found = Vec::new();
    for node in rows::value_nodes(part) {
        let (name, read) = match &node {
            RowValue::SQLStageReference(read) => (read.scope.as_ref(), &read.column),
            RowValue::SQLCapturedReference(read) => (Some(&read.scope), &read.column),
            RowValue::SQLBlockRead(_) | RowValue::SQLListOperation(_) => return None,
            _ => continue,
        };
        found.push(Column {
            input: scope(name)?,
            name: read.name.clone(),
        });
    }
    Some(found)
}

/// The operands of an `and` tree.
pub(super) fn conjuncts<'v>(ast: &Ast, value: &'v RowValue) -> Vec<&'v RowValue> {
    match value {
        RowValue::SQLOperation(node)
            if node.kind == "logical" && node.original.operator(ast) == Some("and") =>
        {
            let parts = node.operands.iter();
            parts.flat_map(|part| conjuncts(ast, part)).collect()
        }
        _ => vec![value],
    }
}

/// What a program declares of a source of a request: an index that begins with the fields at these
/// positions, or that each of its rows has a row in another source, by equal fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub source: usize,
    pub fields: Vec<i64>,
    pub parent: Option<(usize, Vec<i64>)>,
}

/// The indexes and the checks of the form `references` of the sources of a MySQL request.
pub fn declared_access(request: &PreparedEmission) -> Vec<Access> {
    let (ast, semantic) = (
        &*request.arena,
        &request.verification.completed.semantic_result,
    );
    let mut found = Vec::new();
    if request.family != "mysql" {
        return found;
    }
    let sources: HashMap<Id<SourceDef>, usize> = (request.sources.iter().enumerate())
        .filter_map(|(at, bound)| match bound.owner.as_project()?.definition {
            OccDef::Definition(Definition::SourceDef(id)) => Some((id, at)),
            _ => None,
        })
        .collect();
    let positions = |source: usize, names: &mut dyn Iterator<Item = &String>| {
        let position = |name: &String| {
            let mut fields = request.sources[source].fields.iter();
            fields
                .find(|field| field.name == *name)
                .map(|field| field.ordinal)
        };
        names.map(position).collect::<Option<Vec<_>>>()
    };
    let shapes = semantic.module_type_source_resolutions.iter();
    let shapes = shapes.flat_map(|found| &found.environments);
    for shape in shapes.flat_map(|module| &module.source_shape_resolutions) {
        let OccDef::Definition(Definition::ShapeDef(id)) =
            shape.target_symbol.target_occurrence.definition
        else {
            continue;
        };
        let Some(&source) = sources.get(&shape.reference.source) else {
            continue;
        };
        for item in &ast.get(id).items {
            if let ShapeItem::IndexDef(index) = item
                && ast.get(*index).predicate.is_none()
                && let Some(fields) = positions(source, &mut ast.get(*index).field_names.iter())
            {
                found.push(Access {
                    source,
                    fields,
                    parent: None,
                });
            }
        }
    }
    let written = |path: &PyStr| {
        let mut modules = semantic.modules.iter();
        let module = modules.find(|module| module.path == *path)?;
        Some(module.parsed_input.as_ref()?.written)
    };
    for module in &semantic.modules {
        let Some(input) = &module.parsed_input else {
            continue;
        };
        let relationships = |name: &str| -> Option<Id<RelationshipTemplate>> {
            relationship(ast, input.written, name).or_else(|| {
                let mut imported = input.imported_relationships.iter();
                let (_, path, name) = imported.find(|(local, ..)| local == name)?;
                relationship(ast, written(path)?, name)
            })
        };
        let resolutions = semantic.module_relation_resolutions.iter();
        let names = (resolutions.flat_map(|found| found.find_module_path(&module.path))).next();
        let source = |name: &str| {
            let found = names.as_ref()?.find_relation_name(name);
            let [symbol] = found.as_slice() else {
                return None;
            };
            match symbol.target_occurrence.definition {
                OccDef::Definition(Definition::SourceDef(id)) => sources.get(&id).copied(),
                _ => None,
            }
        };
        for (child, parent, fields) in references(ast, input.written, &relationships) {
            let (Some(child), Some(parent)) = (source(&child), source(&parent)) else {
                continue;
            };
            let own = positions(child, &mut fields.iter().map(|(field, _)| field));
            let other = positions(parent, &mut fields.iter().map(|(_, field)| field));
            // A record names each field once. A relationship may name one twice, as in
            // `p.home == q.id and p.work == q.id`: such a check chooses no text.
            let once = |of: &Vec<i64>| of.iter().collect::<HashSet<_>>().len() == of.len();
            if let (Some(fields), Some(other)) = (own.filter(once), other.filter(once)) {
                found.push(Access {
                    source: child,
                    fields,
                    parent: Some((parent, other)),
                });
            }
        }
    }
    found
}

/// Whether the shape of a table declares an index that begins with these columns, in any order, or a
/// key of them alone. A longer key has its fields in the order of the shape here, and not in that of
/// its index, so it tells nothing.
pub(super) fn begins_index(
    declared: &Declared<Table>,
    bound: &Arc<BoundSource>,
    columns: &[&str],
) -> bool {
    let table = Arc::as_ptr(bound).addr();
    let of = |found: &HashMap<Table, Vec<Vec<String>>>, whole: bool| {
        (found.get(&table).into_iter().flatten()).any(|key| {
            let first = key.get(..columns.len());
            first.is_some_and(|first| first.iter().all(|field| columns.contains(&&**field)))
                && (!whole || key.len() == columns.len())
        })
    };
    of(&declared.indexes, false) || of(&declared.unique, true)
}

/// The edges of the recursive walks that MySQL finds in their table for each step: `begins_index`
/// holds for the fields of the edge key, and each of them is an Int, or a Text of the collation by
/// which the walk compares.
pub(super) fn served_edges(request: WriterRequest<'_>, units: &[Unit]) -> HashSet<Unit> {
    fn served(column: &RowColumn) -> Option<&str> {
        let field = column.copied()?.field.as_ref()?;
        let storage = rows::declared_storage(field)?;
        let real = rows::field_realization(field)?;
        let kept = match real.tag.as_str() {
            "Int" => true,
            "Text" => storage == "my_varchar" && !rows::own_collation(&real),
            _ => false,
        };
        kept.then_some(&*field.column)
    }
    let mut found = setting::recursive_edges(units);
    if found.is_empty() {
        return found;
    }
    let declared = declared(request, units);
    found.retain(|unit| {
        let Unit::Row(rows) = unit else { return false };
        let Scan::Source(scan) = &rows.scan else {
            return false;
        };
        let width = rows.columns.len() / 2;
        let key: Option<Vec<&str>> = (rows.columns.iter().skip(width).take(width))
            .map(served)
            .collect();
        key.is_some_and(|key| begins_index(&declared, &scan.realization, &key))
    });
    found
}

/// What the program declares of the tables that `units` read.
pub(super) fn declared(request: WriterRequest<'_>, units: &[Unit]) -> Declared<Table> {
    let mut found = Declared::default();
    let columns = |bound: &BoundSource, positions: &mut dyn Iterator<Item = i64>| {
        let column = |position| {
            let mut fields = bound.fields.iter();
            fields
                .find(|field| field.ordinal == position)
                .map(|field| field.column.clone())
        };
        positions.map(column).collect::<Option<Vec<_>>>()
    };
    let mut tables: Vec<(&Arc<BoundSource>, PlanRef)> = Vec::new();
    for unit in units {
        match unit {
            Unit::Row(body) => {
                if let Scan::Source(scan) = &body.scan {
                    tables.push((&scan.realization, scan.source.r#ref()));
                }
            }
            Unit::Join(join) => {
                for input in [&join.inputs.0, &join.inputs.1] {
                    if let (Producer::Source(bound), Some(source)) =
                        (&input.producer, &input.source)
                    {
                        tables.push((bound, source.clone()));
                    }
                }
            }
            _ => {}
        }
    }
    let mut unique = |reference: PlanRef, keys: &[Arc<ProjectIROutputCandidateKey>]| {
        for (bound, _) in tables.iter().filter(|(_, own)| *own == reference) {
            let of = keys.iter().filter_map(|key| {
                let mut members =
                    (key.determinants.iter()).filter_map(|class| class.members.first());
                columns(
                    bound,
                    &mut members.by_ref().map(|member| member.field_position),
                )
            });
            found.unique.insert(Arc::as_ptr(bound).addr(), of.collect());
        }
    };
    let (sources, access) = match request {
        WriterRequest::Compiled(request) => {
            for source in &request.plan().sources {
                let keys = &source.source.properties.relational.keys;
                unique(PlanRef::Compiled(source.r#ref.clone()), keys);
            }
            (&request.sources, request.access.clone())
        }
        WriterRequest::Project(request) => {
            for source in request.plan().iter().flat_map(|plan| &plan.sources) {
                let keys = &source.source.active_properties.relational.keys;
                unique(PlanRef::Project(source.r#ref.clone()), keys);
            }
            (&request.sources, declared_access(request))
        }
    };
    let address = |bound: &Arc<BoundSource>| Arc::as_ptr(bound).addr();
    for Access {
        source,
        fields,
        parent,
    } in access
    {
        let child = &sources[source];
        let Some(fields) = columns(child, &mut fields.into_iter()) else {
            continue;
        };
        let Some((parent, others)) = parent else {
            found
                .indexes
                .entry(address(child))
                .or_default()
                .push(fields);
            continue;
        };
        let parent = &sources[parent];
        if let Some(others) = columns(parent, &mut others.into_iter()) {
            let pairs = fields.into_iter().zip(others).collect();
            found
                .references
                .push((address(child), address(parent), pairs));
        }
    }
    found
}
