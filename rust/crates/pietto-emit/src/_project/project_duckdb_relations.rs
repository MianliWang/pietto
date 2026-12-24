//! Project blocks whose values must be evaluated once before a later stage reads them.
//! Only checked references identify fields. User labels appear at the final boundary.
use super::*;
use crate::_project::project_asof_joins::{join_tests, latest_row};
use crate::_project::project_duckdb_sql as sql;
use crate::_project::project_sql_emission_results::{IntKey, bound_int_key};
use crate::_project::project_sql_emission_windows as frames;
use pietto_ast::ast_nodes::Expr;
use pietto_plan::_project::project_sql_plan::{ProjectSQLDefinition, ProjectSQLSelectBlock};
use pietto_plan::_project::project_sql_plan_windows::ProjectSQLWindow;
use pietto_project_core::_project::window_semantics::WindowDependencyRole as Role;

/// The most columns that a condition reads once it is written over the stages that DuckDB
/// inlines. 256 reads cost a million rows about 0.1 s, and storing two columns 0.01 s.
const INLINED_READS: usize = 100;

type IdRef = Arc<Ref>;

#[derive(PartialEq, Eq, Clone)]
struct Shape {
    tag: String,
    nullable: bool,
    decimal: Option<(i64, i64)>,
    // The digits that an Int literal writes, which it has beside a Decimal.
    written: Option<(i64, i64)>,
    bounds: Option<(i64, i64)>,
    // A direct aggregate argument has an origin even when the aggregate
    // changes its type or range. Only value-preserving reads reuse the domain.
    source: Option<i64>,
    source_domain: bool,
}
impl Shape {
    fn new(tag: &str, nullable: bool) -> Self {
        Self {
            tag: tag.into(),
            nullable,
            decimal: None,
            written: None,
            bounds: None,
            source: None,
            source_domain: false,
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
    fn kind(&self) -> FieldKind {
        match self.decimal {
            Some((p, s)) => FieldKind::Decimal(p, s),
            None => FieldKind::Name(self.tag.clone()),
        }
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
            "Decimal" => ("arrow_decimal128", object([("kind", string("decimal"))])),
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
    pub(super) fn select(self: &Arc<Self>, plan: &ProjectSQLPlan) -> Arc<DuckDBSelect> {
        Arc::new(DuckDBSelect {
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
            float_aggregates: Default::default(),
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
            && select.float_aggregates.is_empty()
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
        let parameters = c.shape.decimal.map_or(Value::Null, |(p, s)| {
            object([("precision", int(p)), ("scale", int(s))])
        });
        let representation = if let Some((_, _, field)) = origin.filter(|_| c.shape.source_domain) {
            let mut repr = field.representation.clone();
            set(&mut repr, "nullable", Value::Bool(c.shape.nullable));
            repr
        } else {
            c.shape.representation()?
        };
        Ok(object([
            ("ordinal", int(position as i64)),
            ("label", string(&export.identity.name)),
            (
                "logical_type",
                object([
                    ("kind", string("builtin")),
                    ("name", string(&c.shape.tag)),
                    ("parameters", parameters),
                ]),
            ),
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
    pub(super) detail: &'static str,
    pub(super) subject: IdRef,
    pub(super) location: Option<Span>,
}
/// The rule of a Decimal operation whose exact result has too many decimal places.
pub(super) const TOO_FINE: f64 = 8.3;
impl Refusal {
    fn new(rule: f64, subject: &IdRef, location: Option<Span>) -> Self {
        let detail = match (rule * 10.0).round() as u32 {
            70 => "select_expression_not_admitted",
            71 => "aggregate_not_admitted",
            72 => "group_key_not_admitted",
            80 => "filter_predicate_not_admitted",
            81 => "order_key_not_admitted",
            82 => "text_literal_nul_not_admitted",
            83 => "decimal_scale_limit_exceeded",
            160 => "generated_structure_limit_exceeded",
            _ => "query_shape_not_admitted",
        };
        Self {
            rule,
            detail,
            subject: subject.clone(),
            location,
        }
    }
}

struct Builder<'a> {
    values: &'a _Values<'a>,
    slots: HashMap<IdRef, Slot>,
    tables: HashMap<IdRef, String>,
    statement: DuckDBStages,
    // Each CTE: its name, the index of its fence fragment and, for a JOIN stage, the
    // names of the relations it joins.
    ctes: Vec<(String, usize, Vec<String>)>,
    // The second pass writes only the stage columns in `keep`. The first writes them all
    // and records each read with the stage column that makes it (`None` in a clause or a
    // stage that keeps its columns; an ordering by position reads every column of its
    // stage), and the columns of each stage that may drop some.
    keep: Option<HashSet<IdRef>>,
    column: Option<IdRef>,
    reads: Vec<(Option<IdRef>, IdRef)>,
    stages: Vec<Vec<IdRef>>,
    // Each header parameter's placeholder.
    numbers: IndexMap<i64, i64>,
    // The clause being built, and the first node refused in it.
    clause: Option<Refusal>,
    refused: Option<Refusal>,
    // A form beyond the first staged set: lists, calls, typed literals, a None branch,
    // Decimal and Float arithmetic. A single query that takes one keeps its one-stage SQL
    // when one stage writes it.
    wider: bool,
    // A read, since the flag was last cleared, of a Decimal that an earlier block computed.
    computed: bool,
    // Whether an operand is written again, after the read that raises its own failures.
    unguarded: bool,
    // The SQL of each text that was read: every call of a `def` shares its texts, and so do their
    // fragments, which are all built before the limit of the SQL is tested. A text is checked and
    // written once.
    texts: HashMap<*const str, Arc<str>>,
}
impl Builder<'_> {
    /// Build one clause. A refusal inside it names the clause's rule.
    fn within<T>(
        &mut self,
        rule: f64,
        subject: &IdRef,
        location: Option<Span>,
        build: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<T> {
        self.clause = Some(Refusal::new(rule, subject, location));
        let built = build(self);
        if built.is_some() {
            self.clause = None;
            self.refused = None;
        }
        built
    }
    fn refuse(&mut self, rule: f64, subject: &IdRef, location: Option<Span>) {
        if self.refused.is_none() {
            self.refused = Some(Refusal::new(rule, subject, location));
        }
    }
    fn part(
        &mut self,
        owner: &IdRef,
        kind: &'static str,
        role: &'static str,
        text: impl Into<Arc<str>>,
    ) {
        if self.statement.nodes() <= MAX_NODES {
            self.statement.code.push(Fragment {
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
    fn comma(&mut self, owner: &IdRef, i: usize) {
        if i > 0 {
            self.syntax(owner, ", ");
        }
    }
    /// The slot that holds a value, and the port it is held under.
    fn slot(&self, id: &IdRef) -> Option<(IdRef, Slot)> {
        let mut current = id;
        for _ in 0..=self.values.carried.len() {
            if let Some(slot) = self.slots.get(current) {
                return Some((current.clone(), slot.clone()));
            }
            current = self.values.carried.get(current)?;
        }
        None
    }
    fn writes(&self, column: &IdRef) -> bool {
        self.keep.as_ref().is_none_or(|keep| keep.contains(column))
    }
    fn read(&mut self, id: &IdRef, subject: &IdRef) -> Option<Shape> {
        let (key, slot) = self.slot(id)?;
        self.reads.push((self.column.clone(), key));
        // A staged Decimal with no source field is one that an earlier block computed.
        self.computed |= slot.shape.tag == "Decimal" && slot.shape.source.is_none();
        self.part(subject, "identifier", "column", slot.name);
        // A value that is read by a name, also a literal's, has the digits of its type.
        let mut shape = slot.shape;
        shape.written = None;
        Some(shape)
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
    fn literal(&mut self, owner: &IdRef, expr: Expr) -> Option<Shape> {
        let Expr::LiteralExpr(id) = expr else {
            return None;
        };
        let literal = self.values.ast.get(id);
        let value = &literal.value;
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
        let (start, text, end) = sql::_literal(&val);
        let written: Arc<str> = format!("{start}{text}{end}").into();
        if let LiteralValue::Str(text) = value {
            self.texts.insert(Arc::as_ptr(text), written.clone());
        }
        self.part(owner, "literal", "literal", written);
        Some(shape)
    }
    fn parameter(&mut self, owner: &IdRef, parameter: &ProjectSQLQueryParameter) -> Option<Shape> {
        let node = placeholder(parameter, &mut self.numbers)?;
        if data_column(&node.tag) {
            return None;
        }
        for (text, kind, role) in node.fragments() {
            self.part(owner, kind, role, text);
        }
        let mut shape = Shape::new(&node.tag, node.nullable);
        shape.decimal = node.decimal;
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
    fn int_unary(&mut self, id: &IdRef, arg: &IdRef, depth: usize, op: &str) -> Option<Shape> {
        let prefix = match op {
            "abs" => "abs(",
            "negate" => "-(",
            "positive" => "(",
            _ => return None,
        };
        let start = self.statement.code.len();
        self.syntax(id, prefix);
        let input = self.expression(arg, depth + 1)?;
        if matches!(input.tag.as_str(), "Float" | "Decimal") {
            // As in one stage: the type, the Decimal shape and the sign of a zero stay.
            self.wider = true;
            self.syntax(id, ")");
            let mut out = Shape::new(&input.tag, input.nullable);
            out.decimal = input.decimal;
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
            let rule = if self.statement.nodes() > MAX_NODES {
                16.0
            } else {
                self.clause.as_ref().map_or(5.0, |c| c.rule)
            };
            let node = self.values.expression(id).node();
            let location = self.values.ast.node(node).span().cloned();
            self.refuse(rule, id, location);
        }
        shape
    }
    fn node(&mut self, id: &IdRef, depth: usize) -> Option<Shape> {
        if depth > 64 || self.statement.nodes() > MAX_NODES {
            return None;
        }
        let values = self.values;
        let e = values.expression(id);
        if matches!(e, E::ProjectSQLListOperation(_)) {
            return None;
        }
        let ast = values.ast;
        if let Some(port) = e.port() {
            if matches!(e, E::ProjectSQLAnyReference(_)) {
                self.syntax(id, "\"r\".");
            }
            return self.read(port, id);
        }
        match e {
            E::ProjectSQLLiteral(_) | E::ProjectSQLBoundLiteral(_) => {
                self.literal(id, e.expression())
            }
            E::ProjectSQLParameterRead(read) => self.parameter(id, &read.parameter),
            E::ProjectSQLRelationExists(e) => {
                self.syntax(id, "EXISTS (SELECT 1 FROM ");
                self.relation(&self.target(&e.r#use)?.0.r#ref.clone())?;
                self.syntax(id, ")");
                Some(Shape::new("Bool", false))
            }
            E::ProjectSQLRelationScalar(e) => self.subquery(&e.r#use, false),
            E::ProjectSQLRelationMembership(e) => {
                self.syntax(id, "(");
                let left = self.expression(&e.value, depth + 1)?;
                self.syntax(
                    id,
                    if ast.get(e.expression).negated {
                        " NOT IN "
                    } else {
                        " IN "
                    },
                );
                let right = self.subquery(&e.r#use, true)?;
                self.syntax(id, ")");
                (comparable(&left.kind(), &right.kind(), &mut (0, 0)) && !data_column(&left.tag))
                    .then(|| Shape::new("Bool", true))
            }
            E::ProjectSQLAny(a) => {
                self.syntax(id, "EXISTS (SELECT 1 FROM ");
                self.relation(&self.target(&a.r#use)?.0.r#ref.clone())?;
                self.syntax(id, &format!(" AS \"u{}\" WHERE ", a.r#use.position));
                if self.expression(&a.predicate, depth + 1)?.tag != "Bool" {
                    return None;
                }
                self.syntax(id, ")");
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
                self.syntax(id, "(");
                let left = self.statement.code.len();
                let mut l = self.expression(&c.left, depth + 1)?;
                let middle = self.statement.code.len();
                self.syntax(id, &format!(" {op} "));
                let right = self.statement.code.len();
                let mut r = self.expression(&c.right, depth + 1)?;
                if !l.compatible(&r) {
                    let end = self.statement.code.len();
                    if let Some(typed) = self.typed(&c.right, right..end, &l, &mut carrier(&l)) {
                        r = typed;
                    } else if let Some(typed) =
                        self.typed(&c.left, left..middle, &r, &mut carrier(&r))
                    {
                        l = typed;
                    }
                }
                self.syntax(id, ")");
                if !comparable(&l.kind(), &r.kind(), &mut (0, 0)) || data_column(&l.tag) {
                    return None;
                }
                Some(Shape::new("Bool", l.nullable || r.nullable))
            }
            E::ProjectSQLBetween(b) => {
                self.wider = true;
                self.syntax(id, "(");
                let value = self.expression(&b.value, depth + 1)?;
                let mut width = carrier(&value);
                let (mut nullable, mut typed) = (value.nullable, false);
                for (i, bound) in [&b.lower, &b.upper].into_iter().enumerate() {
                    self.syntax(id, if i == 0 { " BETWEEN " } else { " AND " });
                    let shape = self.option(bound, &value, &mut width, depth)?;
                    nullable |= shape.as_ref().is_none_or(|s| s.nullable);
                    typed |= shape.is_some();
                }
                self.syntax(id, ")");
                (typed && !data_column(&value.tag)).then(|| Shape::new("Bool", nullable))
            }
            E::ProjectSQLMembership(m) if !m.options.is_empty() => {
                self.wider = true;
                self.syntax(id, "(");
                let value = self.expression(&m.value, depth + 1)?;
                let negated = ast.get(m.expression).negated;
                self.syntax(id, if negated { " NOT IN (" } else { " IN (" });
                let mut width = carrier(&value);
                let (mut nullable, mut typed) = (value.nullable, false);
                for (i, option) in m.options.iter().enumerate() {
                    self.comma(id, i);
                    let shape = self.option(option, &value, &mut width, depth)?;
                    nullable |= shape.as_ref().is_none_or(|s| s.nullable);
                    typed |= shape.is_some();
                }
                self.syntax(id, "))");
                (typed && !data_column(&value.tag)).then(|| Shape::new("Bool", nullable))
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
                if !yes.compatible(&no) || data_column(&yes.tag) {
                    return None;
                }
                let mut out = Shape::new(&yes.tag, yes.nullable || no.nullable);
                out.decimal = yes.decimal;
                if let (Some((lo, hi)), Some((a, b))) = (yes.bounds, no.bounds) {
                    out.bounds = Some((lo.min(a), hi.max(b)));
                }
                Some(out)
            }
            E::ProjectSQLScalarCall(c) => {
                let name = c.callee_symbol.name.as_str();
                let tag = c.value_type.resolved_type.name.as_str();
                let args = &c.arguments;
                if name == "abs"
                    && matches!(tag, "Int" | "Float" | "Decimal")
                    && let [arg] = args.as_slice()
                {
                    return self.int_unary(id, arg, depth, "abs");
                }
                if let ("add_months", "Date", [date, months], false) =
                    (name, tag, args.as_slice(), self.unguarded)
                {
                    return self.month_shift(id, date, months, depth);
                }
                let Some((open, separator, close)) = sql::calendar_form(name, args.len(), tag)
                else {
                    return self.call(id, name, tag, args, depth);
                };
                self.syntax(id, open);
                let first = self.expression(&args[0], depth + 1)?;
                let mut out = Shape::new(tag, first.nullable);
                match name {
                    "add_months" if first.tag == "Date" => {
                        self.syntax(id, separator);
                        let offset = self.expression(&args[1], depth + 1)?;
                        if offset.tag != "Int" {
                            return None;
                        }
                        out.nullable |= offset.nullable;
                    }
                    "date_trunc" => {
                        let Expr::LiteralExpr(unit) = values.expression(&args[0]).expression()
                        else {
                            return None;
                        };
                        let PyValue::Str(unit) = py_value(&ast.get(unit).value) else {
                            return None;
                        };
                        match unit.as_str()? {
                            "year" | "month" | "day" => {}
                            "hour" | "minute" if tag == "Timestamp" => {}
                            _ => return None,
                        }
                        self.syntax(id, separator);
                        let value = self.expression(&args[1], depth + 1)?;
                        if value.tag != tag {
                            return None;
                        }
                        out.nullable = value.nullable;
                    }
                    "date_of" if first.tag == "Timestamp" => {}
                    "hour" | "minute" if first.tag == "Timestamp" => {
                        out.bounds = Some((0, if name == "hour" { 23 } else { 59 }));
                    }
                    "year" | "month" | "day"
                        if matches!(first.tag.as_str(), "Date" | "Timestamp") =>
                    {
                        // An Arrow date and an unguarded shift can leave the civil range.
                        out.bounds = Some(match name {
                            "month" => (1, 12),
                            "day" => (1, 31),
                            _ => (i64::from(i32::MIN), i64::from(i32::MAX)),
                        });
                    }
                    _ => return None,
                }
                self.syntax(id, close);
                Some(out)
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
                let start = self.statement.code.len();
                self.syntax(id, "(");
                let l = self.expression(&b.left, depth + 1)?;
                let middle = self.statement.code.len();
                self.syntax(id, op);
                let r = self.expression(&b.right, depth + 1)?;
                if tag == "Decimal" {
                    return self.exact(id, op, start, middle, &l, &r);
                }
                if tag == "Float" && l.tag == "Float" && r.tag == "Float" {
                    return self.float(id, op, start, middle, l.nullable || r.nullable);
                }
                if !l.compatible(&r) {
                    return None;
                }
                let mut out = Shape::new(&l.tag, l.nullable || r.nullable);
                if matches!(op, " AND " | " OR ") {
                    self.syntax(id, ")");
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
                self.syntax(id, "(");
                self.expression(&n.value, depth + 1)?;
                self.syntax(
                    id,
                    if ast.get(n.expression).negated {
                        " IS NOT NULL)"
                    } else {
                        " IS NULL)"
                    },
                );
                Some(Shape::new("Bool", false))
            }
            E::ProjectSQLCast(c) => {
                let tag = c.value_type.resolved_type.name.as_str();
                self.call(id, "cast", tag, std::slice::from_ref(&c.value), depth)
            }
            _ => None,
        }
    }
    /// A literal beside a `Date`, `Timestamp` or `Decimal` value takes its type, as in
    /// one stage (`_Values::constant`): a `Text` literal its civil spelling, a number the
    /// exact decimal it writes. Its fragments are replaced; `width` collects the common
    /// Decimal carrier, which must fit 38 digits.
    fn typed(
        &mut self,
        id: &IdRef,
        written: std::ops::Range<usize>,
        against: &Shape,
        width: &mut (i64, i64),
    ) -> Option<Shape> {
        let kind = match (against.tag.as_str(), against.decimal) {
            ("Decimal", Some((p, s))) => FieldKind::Decimal(p, s),
            ("Date" | "Timestamp", _) => FieldKind::Name(against.tag.clone()),
            _ => return None,
        };
        let constant = self.values.constant(id, &mut IndexMap::new(), Some(&kind));
        let Ok(Some((Constant::DuckDBLiteral(literal), found))) = constant else {
            return None;
        };
        if found != kind || !literal_holds(&literal.value) {
            return None;
        }
        if let PyValue::Decimal(value) = &literal.value {
            let (p, s) = literal_decimal(value);
            *width = (width.0.max(p - s), width.1.max(s));
            if width.0 + width.1 > MAX_PRECISION {
                return None;
            }
        }
        let (start, text, end) = sql::_literal(&literal.value);
        let fragment = Fragment {
            text: format!("{start}{text}{end}").into(),
            kind: "literal",
            role: "literal",
            owner: id.clone(),
        };
        self.statement.code.splice(written, [fragment]);
        self.wider = true;
        let mut shape = Shape::new(&against.tag, false);
        shape.decimal = against.decimal;
        Some(shape)
    }
    /// An `in` option or a chain bound: a None, or a value of the tested value's type.
    fn option(
        &mut self,
        id: &IdRef,
        value: &Shape,
        width: &mut (i64, i64),
        depth: usize,
    ) -> Option<Option<Shape>> {
        if null_literal(self.values, id) {
            self.part(id, "literal", "literal", "NULL");
            return Some(None);
        }
        let start = self.statement.code.len();
        let shape = self.expression(id, depth + 1)?;
        let end = self.statement.code.len();
        if !shape.compatible(value)
            && let Some(typed) = self.typed(id, start..end, value, width)
        {
            return Some(Some(typed));
        }
        comparable(&value.kind(), &shape.kind(), width).then_some(Some(shape))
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
        *shape = Shape::new("Decimal", shape.nullable);
        shape.decimal = Some(common);
    }
    fn copy(&mut self, fragments: &[Fragment]) {
        for f in fragments {
            if self.statement.nodes() <= MAX_NODES {
                self.statement.code.push(f.clone());
            }
        }
    }
    /// `add_months` under its guard, which only the first read of an operand keeps inside it.
    fn month_shift(
        &mut self,
        id: &IdRef,
        date: &IdRef,
        months: &IdRef,
        depth: usize,
    ) -> Option<Shape> {
        let mut out = Shape::new("Date", false);
        let mut written = Vec::new();
        for (operand, tag) in [(date, "Date"), (months, "Int")] {
            let start = self.statement.code.len();
            let shape = self.expression(operand, depth + 1)?;
            if shape.tag != tag {
                return None;
            }
            out.nullable |= shape.nullable;
            let first = self.statement.code.split_off(start);
            self.unguarded = true;
            self.expression(operand, depth + 1)?;
            self.unguarded = false;
            written.push((first, self.statement.code.split_off(start)));
        }
        let (reads, close) = sql::month_shift();
        for (i, (text, operand)) in reads.iter().enumerate() {
            self.syntax(id, text);
            let (first, again) = &written[*operand];
            let read_before = reads[..i].iter().any(|(_, before)| before == operand);
            self.copy(if read_before { again } else { first });
        }
        self.syntax(id, close);
        Some(out)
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
                self.part(arg, "literal", "literal", "NULL");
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
                let count = (read.parameter.ordinal, bounds);
                self.statement.counts.push((arg.clone(), count));
            }
            written.push(self.statement.code.split_off(start));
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
        let nullable = match operator {
            "same_value" | "now" => false,
            "nullif" => true,
            "coalesce" => nulls.iter().all(|n| *n),
            _ => nulls.iter().any(|n| *n),
        };
        let mut out = Shape::new(tag, nullable);
        if tag == "Decimal" {
            out.decimal = node.rounded_decimal().or(decimal);
        }
        if operator == "sign" {
            out.bounds = Some((-1, 1));
        }
        Some(out)
    }
    /// Decimal `+`, `-` and `*` as one stage writes them: each operand widened to 38
    /// digits at its own scale, the result cast to its shape, past which it fails.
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
            if matches!(operator, "+" | "-" | "*") {
                let node = self.values.expression(id).node();
                let location = self.values.ast.node(node).span().cloned();
                self.refuse(TOO_FINE, id, location);
            }
            return None;
        };
        self.statement.code.get_mut(start)?.text = "CAST(CAST(".into();
        self.statement.code.get_mut(middle)?.text =
            format!(" AS DECIMAL(38,{})){op}CAST(", inputs[0].1).into();
        let close = format!(
            " AS DECIMAL(38,{})) AS DECIMAL{})",
            inputs[1].1,
            sql::_pair(&result)
        );
        self.syntax(id, &close);
        let mut out = Shape::new("Decimal", l.nullable || r.nullable);
        out.decimal = Some(result);
        Some(out)
    }
    /// Float `+`, `-`, `*` and `/` with the checks of one stage, so that a result outside
    /// binary64, a product or quotient of non-zero values that rounds to 0 and a zero
    /// divisor fail the statement where PostgreSQL's float8 operators fail it.
    fn float(
        &mut self,
        id: &IdRef,
        op: &str,
        start: usize,
        middle: usize,
        nullable: bool,
    ) -> Option<Shape> {
        if !matches!(op, " + " | " - " | " * " | " / ") {
            return None;
        }
        self.wider = true;
        self.syntax(id, ")");
        let value = self.statement.code.split_off(start);
        let split = middle - start;
        let left = value.get(1..split)?.to_vec();
        let right = value.get(split + 1..value.len() - 1)?.to_vec();
        let error = |text: &str| format!(" THEN error({})", sql::_text(text));
        if op == " / " {
            self.syntax(id, "CASE WHEN ");
            self.copy(&right);
            self.syntax(id, " = 0 AND ");
            self.copy(&left);
            self.syntax(
                id,
                &format!(" IS NOT NULL{} WHEN isinf(", error(sql::FLOAT_ZERO_DIVISOR)),
            );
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
    fn window(&mut self, w: &ProjectSQLWindow) -> Option<Shape> {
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
        if !TYPES.contains(&tag.as_str()) {
            return None;
        }
        let mut result = Shape::new(&tag, nullable);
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
        let guard = self.finite_start(id, tag == "Float" && matches!(name, "avg" | "sum"));
        let int_sum = tag == "Int" && name == "sum";
        if int_sum {
            self.syntax(id, "CAST(");
        }
        let called = match name {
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
            if name == "avg" {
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
                self.literal(key, a.expression)?
            };
            if data_column(&shape.tag) {
                return None;
            }
            result.nullable |= by_operands && shape.nullable;
            if name == "avg" {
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
            if name == "sum" && tag == "Decimal" {
                if !self.values.single_decimal_input() || value.source.is_none() {
                    return None;
                }
                result.decimal = Some((38, value.decimal?.1));
            } else if !matches!(name, "avg" | "count") {
                if tag != value.tag {
                    return None;
                }
                result.decimal = value.decimal;
                // A navigation default can fall outside the field's domain.
                if !matches!(name, "sum" | "lag" | "lead") {
                    result.bounds = value.bounds;
                    result.source_domain = value.source_domain;
                }
            }
        }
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
        for (i, u) in partition.iter().enumerate() {
            if i == 0 {
                self.syntax(id, "PARTITION BY ");
            } else {
                self.syntax(id, ", ");
            }
            if data_column(&self.read(u.input.as_ref()?, &u.r#ref)?.tag) {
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
            if data_column(&self.read(u.input.as_ref()?, &u.r#ref)?.tag) {
                return None;
            }
            let desc = policy
                .orders
                .get(u.role_position as usize)?
                .effective_direction
                == "desc";
            self.part(
                &u.r#ref,
                "syntax",
                "order_direction",
                sql::DIRECTIONS[usize::from(desc != reversed)].1,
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
                        // against a single non-null signed ordering domain.
                        let [key] = order.as_slice() else {
                            return None;
                        };
                        let input = self.slot(key.input.as_ref()?)?.1.shape;
                        if input.tag != "Int" || input.nullable {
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
        self.finite_end(id, guard);
        Some(result)
    }
    fn cte(&mut self, id: &IdRef, name: &str, joined: Vec<String>) {
        self.syntax(id, if self.ctes.is_empty() { "WITH " } else { ", " });
        self.part(id, "identifier", "relation", name);
        let at = self.statement.code.len();
        self.ctes.push((name.into(), at, joined));
        self.syntax(id, " AS MATERIALIZED (");
    }
    /// Adds to `stored` the CTEs that a `where` reads by a value which would hold more than
    /// `INLINED_READS` columns with the stages below it written out. DuckDB pushes the condition
    /// down through each stage that it inlines and writes the stage's value for each read of
    /// it, so a chain of stages that each read the value before twice doubles it at each.
    fn store_deep(&self, stored: &mut HashSet<usize>) {
        // The stage of each column, and how many columns its value reads in full.
        let mut held: HashMap<&str, (usize, usize)> = HashMap::new();
        for (stage, (_, at, _)) in self.ctes.iter().enumerate() {
            let mut depth = 0;
            let body = self.statement.code.iter().skip(*at).take_while(|f| {
                if f.kind == "syntax" {
                    depth += f.text.matches('(').count();
                    depth = depth.saturating_sub(f.text.matches(')').count());
                }
                depth > 0
            });
            let body: Vec<&Fragment> = body.collect();
            let clause = body.iter().position(|f| f.role == "where");
            let (outputs, clause) = body.split_at(clause.unwrap_or(body.len()));
            let read = |held: &HashMap<_, _>, stored: &HashSet<_>, f: &Fragment| {
                let name = f.text.rsplit('.').next().unwrap_or_default();
                let (from, reads) = held.get(name).copied().unwrap_or((stage, 1));
                (from, if stored.contains(&from) { 1 } else { reads })
            };
            let columns = clause.iter().filter(|f| f.role == "column");
            let tested: Vec<_> = columns.map(|f| read(&held, stored, f)).collect();
            let all = (tested.iter()).fold(0_usize, |all, (_, reads)| all.saturating_add(*reads));
            if all > INLINED_READS.max(2 * tested.len()) {
                stored.extend((tested.iter()).filter_map(|(from, n)| (*n > 1).then_some(*from)));
            }
            let mut reads = 0_usize;
            for f in outputs {
                if f.role == "column" {
                    reads = reads.saturating_add(read(&held, stored, f).1);
                } else if f.role == "label" {
                    held.insert(&f.text, (stage, reads.max(1)));
                    reads = 0;
                }
            }
        }
    }
    /// A CTE that two or more fragments after it read, a stage that numbers its rows, a
    /// JOIN stage over a CTE of the first kind and one of `store_deep` keep `AS MATERIALIZED (`:
    /// the first is a shared computation, and the third keeps DuckDB from joining two reads of
    /// it first. DuckDB inlines any other CTE.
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
        for (stage, (_, at, _)) in self.ctes.iter().enumerate() {
            if !stored.contains(&stage)
                && let Some(fence) = self.statement.code.get_mut(*at)
            {
                fence.text = " AS (".into();
            }
        }
    }
    /// The stage columns to write: those that a clause, a stage that keeps its columns or a
    /// written column reads, and the first column of a stage that no read keeps, since
    /// DuckDB refuses a relation with no column. Reads point only to earlier stages.
    fn live(&self) -> HashSet<IdRef> {
        let mut edges: HashMap<&IdRef, Vec<&IdRef>> = HashMap::new();
        let mut todo = Vec::new();
        for (reader, read) in &self.reads {
            match reader {
                Some(reader) => edges.entry(reader).or_default().push(read),
                None => todo.push(read),
            }
        }
        let mut live = HashSet::new();
        let mut stages = self.stages.iter().rev();
        loop {
            while let Some(id) = todo.pop() {
                if live.insert(id.clone()) {
                    todo.extend(edges.get(id).into_iter().flatten().copied());
                }
            }
            let Some(columns) = stages.next() else {
                return live;
            };
            if !columns.iter().any(|c| live.contains(c)) {
                todo.extend(columns.first());
            }
        }
    }
    fn stage_value(&mut self, b: &ProjectSQLSelectBlock, out: &IdRef) -> Option<Shape> {
        let v = self.values;
        let p = &v.plan;
        let source = v.carried.get(out)?;
        if let Some(w) = p
            .windows
            .iter()
            .find(|w| w.r#ref == *source && w.block == b.r#ref && w.result == *out)
        {
            let site = Some(v.ast.get(w.authored).span.clone());
            return self.within(5.0, &w.r#ref, site, |s| s.window(w));
        }
        if let Some(a) = p
            .aggregates
            .iter()
            .find(|a| a.r#ref == *source && a.result == *out)
        {
            let site = Some(v.ast.get(aggregate_call(v.ast, &a.source)).span.clone());
            return self.within(7.1, &a.r#ref, site, |s| s.aggregate(a));
        }
        if let Some(k) = p
            .group_keys
            .iter()
            .find(|k| k.r#ref == *source && k.result == *out)
        {
            return self.read(&k.input, &k.r#ref);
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
            return self.within(7.0, &l.r#ref, site, |s| s.expression(&l.expression, 0));
        }
        self.read(source, out)
    }
    fn projection(&mut self, out: &IdRef) -> Option<OutputColumn> {
        let v = self.values;
        let p = &v.plan;
        if let Some(row) = p.projections.iter().find(|row| row.export == *out) {
            let start = self.statement.code.len();
            let site = projection_site_span(v.ast, &row.site);
            let shape = self.within(7.0, &row.r#ref, site, |s| {
                let shape = s.expression(&row.expression, 0)?;
                // A nested constant is still a constant. The flat projection rule
                // requires an input, even in the company of other expressions.
                (staged_inputs(p)
                    || !p.expression_block_uses.is_empty()
                    || s.statement.code[start..]
                        .iter()
                        .any(|part| part.role == "column"))
                .then_some(shape)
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
            types.push(Shape::new(&field.logical_type, field.nullable));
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
                    V::None if shape.nullable => {
                        let kind = match shape.tag.as_str() {
                            "Int" => "BIGINT",
                            "Text" => "VARCHAR",
                            "Bool" => "BOOLEAN",
                            "Float" => "DOUBLE",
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
        let kind = _JOINS.iter().find(|(name, _)| *name == j.kind.value())?.1;
        if j.rows.value() != kind[1] || !j.equalities.is_empty() {
            return None;
        }
        let asof = v.ast.get(j.source.source.r#use.clause).asof;
        let id = &j.r#ref;
        let left = v.inputs.get(&j.inputs.0)?;
        let right = v.inputs.get(&j.inputs.1)?;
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
                let (held, Slot { name, shape }) = self.slot(field)?;
                // A read of the input's field is a read of the column that holds it.
                self.reads.push((Some(field.clone()), held));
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
        let joined = sources
            .iter()
            .map(|s| self.tables.get(*s).cloned())
            .collect::<Option<_>>()?;
        self.cte(id, &table, joined);
        self.statement.width = self.statement.width.max(j.outputs.len() as i64);
        self.syntax(id, "SELECT ");
        let mut n = 0;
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
            self.column = Some(key.clone());
            let mut shape = self.read(&port.source, key)?;
            self.column = None;
            shape.nullable |= !port.nulling.is_empty();
            let name = format!("\"j{}\"", key.position);
            self.syntax(key, " AS ");
            self.part(key, "identifier", "label", name.as_str());
            self.slots.insert(key.clone(), Slot { name, shape });
        }
        self.stages.push(j.outputs.clone());
        self.syntax(id, " FROM ");
        self.relation(sources[0])?;
        if asof {
            self.syntax(id, " AS \"l\"");
            self.asof(j, kind[0], (sources[0], sources[1]), &columns)?;
        } else {
            self.syntax(id, &format!(" AS \"l\" {} JOIN ", kind[0]));
            self.relation(sources[1])?;
            self.syntax(id, " AS \"r\"");
            if let Some(on) = &j.on {
                if kind[0] == "CROSS" {
                    return None;
                }
                let fields = |arg: &IdRef| v.expression(arg).port();
                for test in join_tests(v.ast, &v.plan, on)? {
                    let a = fields(&test.left)?;
                    let b = fields(&test.right)?;
                    if !matches!(test.operator.as_str(), "==" | "same_value")
                        || !(left.ports.contains(a) && right.ports.contains(b)
                            || left.ports.contains(b) && right.ports.contains(a))
                    {
                        return None;
                    }
                }
                self.syntax(id, " ON ");
                if self.expression(on, 0)?.tag != "Bool" {
                    return None;
                }
            } else if kind[0] != "CROSS" {
                return None;
            }
        }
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
                || (n == keys.len() && !matches!(a.tag.as_str(), "Date" | "Timestamp"))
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
        self.reads.push((self.column.clone(), field.clone()));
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
        let table = format!("\"s{}\"", id.position);
        if !last {
            self.cte(id, &table, vec![]);
        } else if !self.ctes.is_empty() {
            self.syntax(id, " ");
        }
        // INTERSECT, EXCEPT and UNION DISTINCT compare every column; UNION ALL compares none.
        let prunable = !last && body.kind == K::Union && body.quantifier == Q::All;
        let columns: Vec<IdRef> = def.exports.iter().map(|out| out.r#ref.clone()).collect();
        let mut shapes: Vec<Option<Shape>> = vec![None; columns.len()];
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
            for (n, (input, out)) in op.fields.iter().zip(&def.exports).enumerate() {
                if prunable && !self.writes(&out.r#ref) {
                    continue;
                }
                let f = p
                    .set_inputs
                    .iter()
                    .find(|f| f.r#ref == *input && f.operand == *key && f.position == n as i64)?;
                self.comma(key, written);
                written += 1;
                self.column = prunable.then(|| out.r#ref.clone());
                let mut shape = self.read(&f.binding.r#ref, input)?;
                self.column = None;
                if shape.tag != out.field.evidence.resolved_type.name || data_column(&shape.tag) {
                    return None;
                }
                match shapes.get_mut(n)? {
                    Some(current) => {
                        if !current.compatible(&shape) {
                            return None;
                        }
                        current.nullable = match body.kind {
                            K::Union => current.nullable || shape.nullable,
                            K::Except => current.nullable,
                            K::Intersect => current.nullable && shape.nullable,
                        };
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
            self.syntax(key, " FROM ");
            self.relation(&op.producer)?;
            if i > 0 && i + 1 < body.operands.len() {
                self.syntax(id, ")");
            }
        }
        for ((out, key), shape) in def.exports.iter().zip(&body.columns).zip(shapes) {
            // A column that the second pass drops has no shape.
            let Some(shape) = shape else {
                continue;
            };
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
        self.boundaries(&def.r#ref, &body.columns, &columns)?;
        if prunable {
            self.stages.push(columns);
        }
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
    fn subquery(&mut self, key: &IdRef, member: bool) -> Option<Shape> {
        let (target, index) = self.target(key)?;
        if member && target.exports.len() != 1 {
            return None;
        }
        let export = target.exports.get(index? as usize)?.r#ref.clone();
        let producer = target.r#ref.clone();
        self.syntax(key, "(SELECT ");
        let mut shape = self.read(&export, key)?;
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
        last: bool,
    ) -> Option<()> {
        let v = self.values;
        let p = &v.plan;
        let id = &b.r#ref;
        let projection = b.kind.value() == "projection";
        let name = format!("\"p{}\"", id.position);
        let from = if let Some(input) = p
            .input_uses
            .iter()
            .find(|i| i.r#ref == b.predecessor && i.consumer == def.r#ref)
        {
            &input.producer
        } else {
            &b.predecessor
        };
        if !last {
            // Above an inlined `row_number() = 1` DuckDB reads the table a second time and joins
            // it to the kept rows, which is dearer when most rows are kept: its own name keeps
            // the fence of the stage that numbers.
            let numbers = self
                .values
                .plan
                .windows
                .iter()
                .any(|w| w.block == b.r#ref && w.function.name == "row_number");
            self.cte(id, &name, if numbers { vec![name.clone()] } else { vec![] });
        } else if !self.ctes.is_empty() {
            self.syntax(id, " ");
        }
        self.part(id, "syntax", "select", "SELECT ");
        let boundaries: Vec<_> = p
            .result_boundaries
            .iter()
            .filter(|b| b.definition == def.r#ref)
            .collect();
        let distinct = boundaries.iter().find(|b| b.kind.value() == "distinct");
        if projection && let Some(d) = distinct {
            self.part(&d.r#ref, "syntax", "distinct", "DISTINCT ");
        }
        let mut selected = Vec::new();
        self.statement.width = self
            .statement
            .width
            .max(b.exports.len().max(b.inputs.len()) as i64);
        // DISTINCT reads every column of its stage.
        let prunable = !last && !(projection && distinct.is_some());
        let mut written = 0;
        for (i, out) in b.exports.iter().enumerate() {
            if prunable && !self.writes(out) {
                continue;
            }
            self.comma(id, written);
            written += 1;
            self.column = prunable.then(|| out.clone());
            let (shape, label) = if projection {
                let export = def.exports.get(i)?;
                if export.r#ref != *out {
                    return None;
                }
                let col = self.projection(out)?;
                let shape = col.shape.clone();
                if shape.tag != export.field.evidence.resolved_type.name
                    || (shape.tag == "Decimal") != shape.decimal.is_some()
                {
                    return None;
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
                )
            } else {
                (self.stage_value(b, out)?, format!("\"f{}\"", out.position))
            };
            self.column = None;
            self.syntax(out, " AS ");
            self.part(out, "identifier", "label", label.as_str());
            self.slots.insert(out.clone(), Slot { name: label, shape });
        }
        if prunable {
            self.stages.push(b.exports.clone());
        }
        self.syntax(id, " FROM ");
        self.relation(from)?;
        self.syntax(from, " AS \"r\"");
        let filter = matches!(b.kind.value(), "where" | "satisfying" | "qualify");
        if filter {
            use pietto_plan::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 as Site;
            let mut matches = p.filters.iter().filter(|f| match &f.site {
                Site::ProjectSQLExpressionSite(s) => s.block == *id,
                Site::ProjectSQLQualifySite(s) => s.block == *id,
                Site::ProjectSQLAggregateSite(s) => s.block == *id,
                Site::ProjectSQLJoinedSite(s) => s.block == *id,
            });
            let f = matches.next()?;
            if matches.next().is_some() {
                return None;
            }
            self.part(&f.r#ref, "syntax", "where", " WHERE ");
            self.within(8.0, &f.r#ref, filter_site_span(v.ast, f), |s| {
                (s.expression(&f.predicate, 0)?.tag == "Bool").then_some(())
            })?;
        }
        for a in p.aggregations.iter().filter(|a| a.block == *id) {
            for (i, key) in a.keys.iter().enumerate() {
                if i == 0 {
                    self.syntax(id, " GROUP BY ");
                } else {
                    self.syntax(id, ", ");
                }
                let k = p.group_keys.iter().find(|k| k.r#ref == *key)?;
                self.within(7.2, key, group_key_site(v.ast, k), |s| {
                    (!data_column(&s.read(&k.input, key)?.tag)).then_some(())
                })?;
            }
        }
        if projection {
            self.boundaries(&def.r#ref, &selected, &b.exports)?;
        }
        if !last {
            self.syntax(id, ")");
        }
        self.tables.insert(id.clone(), name.clone());
        if projection {
            self.tables.insert(def.r#ref.clone(), name);
        }
        Some(())
    }
    fn boundaries(&mut self, def: &IdRef, selected: &[IdRef], columns: &[IdRef]) -> Option<()> {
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
        for b in boundaries {
            match b.kind.value() {
                "distinct" => {}
                "relation_ordering" => {
                    let order = p.orders.iter().find(|o| o.boundary == b.r#ref)?;
                    self.part(&order.r#ref, "syntax", "order_by", " ORDER BY ");
                    for (i, id) in order.items.iter().enumerate() {
                        self.comma(id, i);
                        let item = p.order_items.iter().find(|x| x.r#ref == *id)?;
                        let site = Some(v.ast.get(item.source.item).span.clone());
                        self.within(8.1, id, site, |s| {
                            let root = v.roots.get(&item.expression)?;
                            let operation = bound_int_key(v.ast, p, item);
                            let u = match operation {
                                Some((_, usage)) => usage,
                                None if root.r#ref == item.value && root.operands.is_empty() => {
                                    v.uses.get(root.r#use.as_ref()?)?
                                }
                                _ => return None,
                            };
                            let mut ends = Vec::new();
                            for port in &u.ports {
                                let mut port = port;
                                for _ in 0..v.results.len() {
                                    let Some(r) = v.results.get(port) else {
                                        break;
                                    };
                                    port = &r.source;
                                }
                                if v.results.contains_key(port) {
                                    return None;
                                }
                                ends.push(port);
                            }
                            let end = *ends.first()?;
                            if !ends.iter().all(|f| *f == end) {
                                return None;
                            }
                            if let Some((op, _)) = operation {
                                s.syntax(
                                    id,
                                    match op {
                                        IntKey::Negate => "CAST(-CAST(",
                                        IntKey::Binary(..) => "CAST(CAST(",
                                    },
                                );
                                s.syntax(id, "\"r\".");
                                if s.read(end, id)?.tag != "Int" {
                                    return None;
                                }
                                s.syntax(id, " AS HUGEINT)");
                                if let IntKey::Binary(op, amount) = op {
                                    s.syntax(id, &format!(" {op} "));
                                    s.part(
                                        id,
                                        "literal",
                                        "literal",
                                        format!("CAST({amount} AS BIGINT)"),
                                    );
                                }
                                s.syntax(id, " AS BIGINT)");
                            } else if let Some(n) = selected.iter().position(|x| x == end) {
                                s.part(id, "literal", "order_key", (n + 1).to_string());
                                // A position names a place in the select list, so the
                                // stage keeps every column.
                                s.reads.extend(columns.iter().map(|c| (None, c.clone())));
                            } else {
                                if ordered.len() != kinds.len() {
                                    return None;
                                }
                                s.syntax(id, "\"r\".");
                                if data_column(&s.read(end, id)?.tag) {
                                    return None;
                                }
                            }
                            s.part(
                                id,
                                "syntax",
                                "order_direction",
                                sql::DIRECTIONS
                                    [usize::from(item.source.direction.value() == "desc")]
                                .1,
                            );
                            Some(())
                        })?;
                    }
                }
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
    fn aggregate(&mut self, a: &ProjectSQLAggregate) -> Option<Shape> {
        let ast = self.values.ast;
        let id = &a.r#ref;
        let function = aggregate_name(ast, a);
        let name = function.as_str();
        let (tag, nullable) = _logical(&a.value_type)?;
        if !TYPES.contains(&tag.as_str()) {
            return None;
        }
        let mut result = Shape::new(&tag, nullable);
        let args = &a.arguments;
        let order = &ast.get(aggregate_call(ast, &a.source)).aggregate_order_by;
        if order.len() != a.order_by.len()
            || order.is_empty() == matches!(name, "string_agg" | "first" | "last")
        {
            return None;
        }
        let call = match name {
            "median" | "quantile" if tag == "Float" && nullable => {
                let field = match (name, args.as_slice()) {
                    ("median", [field]) => field,
                    ("quantile", [field, q]) => {
                        let Expr::LiteralExpr(l) = self.values.expression(q).expression() else {
                            return None;
                        };
                        if ast.get(l).value.binary64() != Some(0.5) {
                            return None;
                        }
                        field
                    }
                    _ => return None,
                };
                let port = self.values.expression(field).port()?;
                // Native quantile_cont uses a weighted sum. Read the lower
                // and upper central images instead, then interpolate in the
                // specified order, even when the two extremes nearly cancel.
                for prefix in [
                    "(quantile_disc(CAST(",
                    " + (-quantile_disc(-CAST(",
                    " - quantile_disc(CAST(",
                ] {
                    self.syntax(id, prefix);
                    let input = self.read(port, field)?;
                    if input.tag != "Int" {
                        return None;
                    }
                    result.source = input.source;
                    self.syntax(id, " AS DOUBLE), 0.5)");
                }
                self.syntax(id, ") * CAST(0.5 AS DOUBLE))");
                return Some(result);
            }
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
                        let value = self.expression(&args[0], 0)?;
                        if value.tag != "Int" {
                            return None;
                        }
                        result.source = value.source;
                        (") FILTER (WHERE ", "), 0) AS BIGINT)")
                    }
                    _ => return None,
                };
                self.syntax(id, open);
                if self.expression(args.last()?, 0)?.tag != "Bool" {
                    return None;
                }
                self.syntax(id, close);
                return Some(result);
            }
            "count" if tag == "Int" && args.len() <= 1 => "count",
            "count_distinct" if tag == "Int" && args.len() == 1 => "count",
            "sum" | "avg" | "first" | "last" | "min" | "max" if args.len() == 1 => name,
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
        let guard = self.finite_start(id, tag == "Float" && matches!(name, "avg" | "sum"));
        let int_sum = name == "sum" && tag == "Int";
        if int_sum {
            self.syntax(id, "CAST(");
        }
        self.part(id, "syntax", "aggregate_open", format!("{call}("));
        if name == "count_distinct" {
            self.syntax(id, "DISTINCT ");
        }
        if call == "count" {
            if args.is_empty() {
                self.syntax(id, "*");
            }
            result.bounds = Some((0, i64::MAX));
        }
        if name == "avg" {
            self.syntax(id, "CAST(");
        }
        for (i, key) in args.iter().enumerate() {
            self.comma(id, i);
            self.computed = false;
            let shape = self.expression(key, 0)?;
            if i == 0 {
                result.source = shape.source;
            }
            match name {
                "count" | "count_distinct" if TYPES.contains(&shape.tag.as_str()) => {}
                "avg" if tag == "Float" && matches!(shape.tag.as_str(), "Float" | "Int") => {
                    self.syntax(id, " AS DOUBLE)");
                }
                "sum"
                    if tag == shape.tag && matches!(tag.as_str(), "Float" | "Int" | "Decimal") =>
                {
                    // A Decimal sum reads one source, and no Decimal that an earlier block
                    // computed; it may compute its own argument.
                    if tag == "Decimal" {
                        if !self.values.single_decimal_input() || self.computed {
                            return None;
                        }
                        result.decimal = Some((38, shape.decimal?.1));
                    }
                }
                "string_agg" if shape.tag == "Text" => {}
                "first" | "last" | "min" | "max" if tag == shape.tag => {
                    result = shape;
                    result.written = None;
                    result.nullable = nullable;
                }
                _ => return None,
            }
        }
        for (i, (key, item)) in a.order_by.iter().zip(order).enumerate() {
            self.syntax(id, if i == 0 { " ORDER BY " } else { ", " });
            if data_column(&self.expression(key, 0)?.tag) {
                return None;
            }
            let desc = ast.get(*item).direction.as_deref() == Some("desc");
            self.part(
                key,
                "syntax",
                "order_direction",
                sql::DIRECTIONS[usize::from(desc)].1,
            );
        }
        self.part(
            id,
            "syntax",
            "aggregate_close",
            if int_sum { ") AS BIGINT)" } else { ")" },
        );
        self.finite_end(id, guard);
        Some(result)
    }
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
fn null_literal(values: &_Values<'_>, id: &Ref) -> bool {
    matches!(values.expression(id), E::ProjectSQLLiteral(l)
        if matches!(values.ast.get(l.expression).value, LiteralValue::None))
}

/// The whole and fractional digits of a value's Decimal carrier.
fn carrier(shape: &Shape) -> (i64, i64) {
    shape.decimal.map_or((0, 0), |(p, s)| (p - s, s))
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
pub(super) fn staged_inputs(plan: &ProjectSQLPlan) -> bool {
    !plan.windows.is_empty()
        || plan
            .bindings
            .definitions
            .iter()
            .filter(|d| !is_source_definition(d))
            .nth(1)
            .is_some()
}

// Keep the flat emitter's SQL for single-operation projections. Nested
// calls and expressions need the intermediate types and ranges of a stage.
fn composed_projection(values: &_Values<'_>) -> bool {
    values.plan.projections.iter().any(|p| {
        let expr = values.expression(&p.expression);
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
        if IntKey::parse(values.ast, value.expression()).is_none()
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

// A new sort key must not turn an unsupported filter into a supported
// one merely because the staged renderer accepts more expression shapes.
fn checked_row(values: &_Values<'_>) -> bool {
    use pietto_project_core::_project::project_final_outputs::ProjectRelationOrderSource;
    let plan = &values.plan;
    let filter = checked_filter(values);
    let order = plan.order_items.iter().any(|item| {
        matches!(
            item.source.source,
            ProjectRelationOrderSource::ProjectModuleSelectFact(_)
        ) || bound_int_key(values.ast, plan, item).is_some()
    });
    if !filter && !order {
        return false;
    }
    if !filter
        && plan.filters.iter().any(|f| {
            !matches!(
                values.predicate(&f.predicate, None, &mut IndexMap::new()),
                Ok(Some(_))
            )
        })
    {
        return false;
    }
    values.outputs().iter().all(|(projection, port, owner)| {
        port.is_some()
            || owner.is_some()
            || matches!(
                values.computed(projection.as_ref(), &mut IndexMap::new()),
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
        _ => false,
    })
}

// A Float quotient always needs a stage: one stage writes no Float `/`.
fn float_division(values: &_Values<'_>) -> bool {
    values.plan.expressions.iter().any(|e| {
        matches!(e, E::ProjectSQLBinary(b) if values.ast.get(b.expression).operator == "/")
            && e.value_type().resolved_type.name == "Float"
    })
}

/// The staged statement, or why it is refused (`None` leaves the statement to the
/// one-stage rules), and whether that stands without asking the one-stage rules first:
/// they refuse every statement of more than one query, and a single query keeps stages
/// that take only the first staged forms.
pub(super) fn build(
    values: &_Values<'_>,
    contract: &DuckDBContract,
) -> (Result<Arc<DuckDBStages>, Option<Refusal>>, bool) {
    let plan = &values.plan;
    if (!plan.joins.is_empty() && !staged_inputs(plan))
        || (plan.sources.is_empty() && plan.values_bodies.is_empty())
        || !plan.relationship_matches.is_empty()
        || !plan.single_matches.is_empty()
        || !plan.collects.is_empty()
        || !plan.unnests.is_empty()
        || !plan.captures.is_empty()
        || !plan.literal_slots.is_empty()
        || !plan.bind_uses.is_empty()
    {
        return (Err(None), false);
    }
    let defs: Vec<_> = plan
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
    if !first && plan.let_values.is_empty() && !float_division(values) && !decimal_value(values) {
        return (Err(None), false);
    }
    let Some(selected) = plan.exports.first().map(|e| &e.owner) else {
        return (Err(None), false);
    };
    if defs.last().is_none_or(|d| d.r#ref != *selected) || !covered(plan) {
        return (Err(None), false);
    }
    let pass = |keep| Builder {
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
        keep,
        column: None,
        reads: vec![],
        stages: vec![],
        numbers: IndexMap::new(),
        clause: None,
        refused: None,
        wider: false,
        unguarded: false,
        computed: false,
        texts: HashMap::new(),
    };
    // The first pass decides admission and finds the stage columns that are read; the
    // second, a subset of the first, writes only those.
    let mut builder = pass(None);
    let mut built = builder.definitions(contract, &defs, selected);
    let wider = builder.wider;
    if built.is_some() && builder.statement.columns.len() == plan.exports.len() {
        builder = pass(Some(builder.live()));
        built = builder.definitions(contract, &defs, selected);
    }
    match built {
        Some(()) if builder.statement.columns.len() == plan.exports.len() => {
            builder.fence();
            builder.statement.parameters = builder.numbers.into_keys().collect();
            // One stage keeps its SQL for a statement with parameters.
            let settled = defs.len() > 1 || (first && !wider && plan.parameters.is_empty());
            (Ok(Arc::new(builder.statement)), settled)
        }
        _ => (Err(builder.refused.or(builder.clause)), defs.len() > 1),
    }
}

impl Builder<'_> {
    fn definitions(
        &mut self,
        contract: &DuckDBContract,
        defs: &[&Arc<ProjectSQLDefinition>],
        selected: &IdRef,
    ) -> Option<()> {
        let values = self.values;
        let plan = &values.plan;
        let builder = self;
        let bounds = _bounds(contract, values);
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
                if !TYPES.contains(&shape.tag.as_str()) {
                    return None;
                }
                if shape.tag == "Decimal" {
                    shape.decimal = Some(_decimal(values.ast, plan, port)?);
                }
                shape.source = Some(n);
                shape.source_domain = true;
                shape.bounds = bounds.get(&n).copied();
                builder.slots.insert(
                    port.r#ref().clone(),
                    Slot {
                        name: format!("\"c{n}\""),
                        shape,
                    },
                );
            }
        }
        let mut remaining = plan.blocks.iter().peekable();
        let mut sets = plan.set_bodies.iter().peekable();
        let mut literals = plan.values_bodies.iter().peekable();
        let mut joins = plan.joins.iter().peekable();
        for def in defs.iter().copied() {
            let last = def.r#ref == *selected;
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
                builder.block(block, def, last && projection)?;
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
