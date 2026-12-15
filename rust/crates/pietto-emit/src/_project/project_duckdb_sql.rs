//! Mirror of `pietto._project.project_duckdb_sql` (`src/pietto/_project/project_duckdb_sql.py`, 687 lines; Pietto 191f0eed).
//!
//! The DuckDB adapter's own SQL AST and renderer (AD78.03). Python's `type(x) is C` checks of
//! the validators hold by construction here (the fields are typed); the value checks remain.
#![allow(clippy::upper_case_acronyms)] // Python names kept (RS-6)

use std::sync::Arc;

use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};

use crate::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter as Term;

/// py: `_project/project_duckdb_sql.py:24`
pub const RELATION: &str = "pietto_arrow_0";

/// py: `_project/project_duckdb_sql.py:25`
pub const JOINS: &[&str] = &["INNER", "LEFT"];

/// py: `_project/project_duckdb_sql.py:26`
pub const OPERATORS: &[(&str, &str)] = &[
    ("==", "="),
    ("!=", "<>"),
    ("<", "<"),
    ("<=", "<="),
    (">", ">"),
    (">=", ">="),
];

/// py: `_project/project_duckdb_sql.py:29`
pub const CASTS: &[(&str, &str)] = &[
    ("Int", "BIGINT"),
    ("Float", "DOUBLE"),
    ("Text", "VARCHAR"),
    ("Bool", "BOOLEAN"),
    ("Date", "DATE"),
    ("Timestamp", "TIMESTAMP"),
    ("Decimal", "DECIMAL"),
];

/// py: `_project/project_duckdb_sql.py:40`
pub const MAX_PRECISION: i64 = 38;

const fn civil(year: i32, month: u32, day: u32, time: (u32, u32, u32, u32)) -> Datetime {
    Datetime {
        date: Date { year, month, day },
        hour: time.0,
        minute: time.1,
        second: time.2,
        microsecond: time.3,
        utcoffset: None,
    }
}

/// py: `_project/project_duckdb_sql.py:41`
pub const CIVIL: (Datetime, Datetime) = (
    civil(1000, 1, 1, (0, 0, 0, 0)),
    civil(9999, 12, 31, (23, 59, 59, 499_999)),
);

/// py: `_project/project_duckdb_sql.py:42`
pub const LOGIC: &[&str] = &["AND", "OR", "NOT"];

/// py: `_project/project_duckdb_sql.py:44` (`_VALUE`): the literal value an arithmetic of `tag`
/// admits (`KeyError` outside `Int` and `Float`).
pub fn _value(tag: &str, value: &PyValue) -> bool {
    match tag {
        "Int" => matches!(value, PyValue::Int(_)),
        "Float" => matches!(value, PyValue::Float(_)),
        _ => panic!("KeyError: {tag:?}"),
    }
}

/// py: `_project/project_duckdb_sql.py:47`
pub const DIRECTIONS: &[(bool, &str)] = &[(false, " ASC NULLS LAST"), (true, " DESC NULLS FIRST")];

/// py: `_project/project_duckdb_sql.py:49`
pub const MAX_LIMIT: i64 = i64::MAX;

/// py: `_project/project_duckdb_sql.py:51`
pub const AGGREGATES: &[(&str, &[&str])] = &[
    ("count", &["count(", ")"]),
    ("sum", &["CAST(sum(", ") AS BIGINT)"]),
    ("min", &["min(", ")"]),
    ("max", &["max(", ")"]),
];

/// py: `_project/project_duckdb_sql.py:59`
pub const FLOAT_OVERFLOW: &str = "Pietto Float overflow: the result is outside binary64";

/// py: `_project/project_duckdb_sql.py:60`
pub const FLOAT_UNDERFLOW: &str = "Pietto Float underflow: a product of two non-zero Float values rounded to 0; use Int or scale the values";

/// py: `_project/project_duckdb_sql.py:64`
pub const SIGNED64: (i64, i64) = (i64::MIN, i64::MAX);

fn lookup<'a, K: PartialEq + ?Sized, V: ?Sized>(
    table: &'a [(&K, &'a V)],
    key: &K,
) -> Option<&'a V> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn aggregate(function: &str) -> Option<&'static [&'static str]> {
    AGGREGATES
        .iter()
        .find(|(name, _)| *name == function)
        .map(|(_, texts)| *texts)
}

/// py: `_project/project_duckdb_sql.py:68`
#[derive(Debug, Clone)]
pub struct DuckDBColumn {
    pub field: Option<i64>,
    pub label: String,
    pub function: Option<String>,
    pub value: Option<std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBArithmetic>>,
}

/// py: `_project/project_duckdb_sql.py:80`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBRead {
    pub field: Option<i64>,
    pub function: Option<String>,
}

/// py: `_project/project_duckdb_sql.py:90`
#[derive(Debug, Clone)]
pub struct DuckDBLiteral {
    pub value: PyValue,
}

/// py: `_project/project_duckdb_sql.py:99`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBParameter {
    pub placeholder: i64,
    pub tag: String,
    pub decimal: Option<(i64, i64)>,
}

/// py: `_project/project_duckdb_sql.py:109`
#[derive(Debug, Clone)]
pub struct DuckDBArithmetic {
    pub operator: String,
    pub operands: Vec<crate::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter>,
    pub tag: String,
}

/// py: `_project/project_duckdb_sql.py:124`
#[derive(Debug, Clone)]
pub struct DuckDBComparison {
    pub left: crate::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter,
    pub operator: String,
    pub right: crate::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter,
}

/// py: `_project/project_duckdb_sql.py:133`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBNullTest {
    pub read: std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBRead>,
    pub negated: bool,
}

/// py: `_project/project_duckdb_sql.py:141`
#[derive(Debug, Clone)]
pub struct DuckDBLogic {
    pub operator: String,
    pub operands: Vec<crate::_project::project_duckdb_sql::Predicate>,
}

/// py: `_project/project_duckdb_sql.py:149`
#[derive(Debug, Clone)]
pub enum Predicate {
    DuckDBComparison(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBComparison>),
    DuckDBNullTest(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBNullTest>),
    DuckDBLogic(std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBLogic>),
}

/// py: `_project/project_duckdb_sql.py:153`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBOrderKey {
    pub field: Option<i64>,
    pub function: Option<String>,
    pub descending: bool,
}

/// py: `_project/project_duckdb_sql.py:163`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuckDBJoin {
    pub kind: String,
    pub start: i64,
    pub on: Vec<(i64, i64)>,
}

/// py: `_project/project_duckdb_sql.py:174`
#[derive(Debug, Clone)]
pub struct DuckDBSelect {
    pub relation: String,
    pub columns: Vec<std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBColumn>>,
    /// Source ordinal to scale for native Decimal sums, including order-key restatements.
    pub decimal_sums: std::collections::BTreeMap<i64, i64>,
    pub r#where: Option<crate::_project::project_duckdb_sql::Predicate>,
    pub group_by: Vec<i64>,
    pub having: Option<crate::_project::project_duckdb_sql::Predicate>,
    pub order_by: Vec<std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBOrderKey>>,
    pub limit: Option<i64>,
    pub joins: Vec<std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBJoin>>,
}
impl DuckDBSelect {
    /// py: line 185
    pub fn nodes(&self) -> i64 {
        let arguments = self
            .columns
            .iter()
            .filter(|c| c.function.is_some() && c.field.is_some())
            .count()
            + self
                .columns
                .iter()
                .filter_map(|c| c.value.as_ref())
                .map(|v| v.operands.len())
                .sum::<usize>();
        node_count(
            self.columns.len() as i64,
            arguments as i64,
            self.group_by.len() as i64,
            [&self.r#where, &self.having]
                .into_iter()
                .flatten()
                .map(_size)
                .sum(),
            self.order_by.len() as i64,
            i64::from(self.limit.is_some()),
            self.joins.iter().map(|j| 1 + 4 * j.on.len() as i64).sum(),
        )
    }
}

/// py: `_project/project_duckdb_sql.py:198`
pub fn _size(node: &crate::_project::project_duckdb_sql::Predicate) -> i64 {
    match node {
        Predicate::DuckDBLogic(logic) => 1 + logic.operands.iter().map(_size).sum::<i64>(),
        Predicate::DuckDBNullTest(_) => 2,
        Predicate::DuckDBComparison(_) => 3,
    }
}

/// py: `_project/project_duckdb_sql.py:204`
pub fn node_count(
    columns: i64,
    arguments: i64,
    keys: i64,
    predicates: i64,
    orders: i64,
    limits: i64,
    joins: i64,
) -> i64 {
    2 + 2 * columns + arguments + keys + predicates + 2 * orders + limits + joins
}

/// One element of a token's symbolic `subject` tuple: a name or a position.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SubjectPart {
    Name(&'static str),
    Index(i64),
}

/// py: `_project/project_duckdb_sql.py:224`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Token {
    pub start: i64,
    pub end: i64,
    pub kind: String,
    pub role: String,
    pub subject: Vec<SubjectPart>,
}

/// py: `_project/project_duckdb_sql.py:242`
pub fn _quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// py: `_project/project_duckdb_sql.py:246`
pub fn relation(position: i64) -> String {
    format!("pietto_arrow_{position}")
}

use SubjectPart::{Index as I, Name as N};

fn with(subject: &[SubjectPart], part: SubjectPart) -> Vec<SubjectPart> {
    let mut inner = subject.to_vec();
    inner.push(part);
    inner
}

struct Renderer<'a> {
    ast: &'a DuckDBSelect,
    chunks: Vec<u8>,
    tokens: Vec<Arc<Token>>,
}

impl Renderer<'_> {
    fn emit(&mut self, text: &str, kind: &str, role: &str, subject: &[SubjectPart]) {
        let start = self.chunks.len() as i64;
        self.chunks.extend_from_slice(text.as_bytes());
        self.tokens.push(Arc::new(Token {
            start,
            end: self.chunks.len() as i64,
            kind: kind.to_owned(),
            role: role.to_owned(),
            subject: subject.to_vec(),
        }));
    }

    fn qualifier(&self, field: i64) -> String {
        let position = self.ast.joins.iter().filter(|j| j.start <= field).count();
        _quoted(&relation(position as i64)) + "."
    }

    fn value(
        &mut self,
        field: Option<i64>,
        function: Option<&str>,
        qualified: bool,
        outer: &[SubjectPart],
        inner: &[SubjectPart],
    ) {
        let Some(field) = field else {
            self.emit("count(*)", "syntax", "aggregate", outer);
            return;
        };
        let prefix = if qualified {
            self.qualifier(field)
        } else {
            String::new()
        };
        let column = prefix + &_quoted(&format!("c{field}"));
        match function {
            None => self.emit(&column, "identifier", "column", inner),
            Some(function) => {
                let texts: &[&str] =
                    if function == "sum" && self.ast.decimal_sums.contains_key(&field) {
                        &["sum(", ")"]
                    } else {
                        aggregate(function).unwrap_or_else(|| panic!("KeyError: {function:?}"))
                    };
                self.emit(texts[0], "syntax", "aggregate_open", outer);
                self.emit(&column, "identifier", "column", inner);
                self.emit(texts[1], "syntax", "aggregate_close", outer);
            }
        }
    }

    fn term(&mut self, node: &Term, qualified: bool, subject: &[SubjectPart]) {
        match node {
            Term::DuckDBRead(read) => self.value(
                read.field,
                read.function.as_deref(),
                qualified,
                subject,
                subject,
            ),
            Term::DuckDBParameter(parameter) => {
                self.emit("CAST(", "syntax", "anchor_open", subject);
                let placeholder = format!("${}", parameter.placeholder);
                self.emit(&placeholder, "parameter", "parameter", subject);
                let cast = lookup(CASTS, parameter.tag.as_str())
                    .unwrap_or_else(|| panic!("KeyError: {:?}", parameter.tag))
                    .to_owned()
                    + &parameter.decimal.as_ref().map(_pair).unwrap_or_default();
                self.emit(&format!(" AS {cast})"), "syntax", "anchor_close", subject);
            }
            Term::DuckDBLiteral(literal) => {
                let (before, text, after) = _literal(&literal.value);
                if !before.is_empty() {
                    self.emit(&before, "syntax", "anchor_open", subject);
                }
                self.emit(&text, "literal", "literal", subject);
                if !after.is_empty() {
                    self.emit(&after, "syntax", "anchor_close", subject);
                }
            }
        }
    }

    fn operation(&mut self, node: &DuckDBArithmetic, subject: &[SubjectPart]) {
        if node.operands.len() == 1 {
            if node.operator == "-" {
                self.emit("-", "syntax", "operator", subject);
            }
            self.term(&node.operands[0], false, &with(subject, I(0)));
            return;
        }
        self.term(&node.operands[0], false, &with(subject, I(0)));
        self.emit(
            &format!(" {} ", node.operator),
            "syntax",
            "operator",
            subject,
        );
        self.term(&node.operands[1], false, &with(subject, I(1)));
    }

    fn arithmetic(&mut self, node: &DuckDBArithmetic, subject: &[SubjectPart]) {
        if node.tag != "Float" || node.operands.len() == 1 {
            self.operation(node, subject);
            return;
        }
        self.emit("CASE WHEN isinf(", "syntax", "guard", subject);
        self.operation(node, subject);
        let overflow = format!(") THEN error({})", _text(FLOAT_OVERFLOW));
        self.emit(&overflow, "syntax", "guard", subject);
        if node.operator == "*" {
            self.emit(" WHEN (", "syntax", "guard", subject);
            self.operation(node, subject);
            self.emit(") = 0 AND ", "syntax", "guard", subject);
            self.term(&node.operands[0], false, &with(subject, I(0)));
            self.emit(" <> 0 AND ", "syntax", "guard", subject);
            self.term(&node.operands[1], false, &with(subject, I(1)));
            let text = format!(" <> 0 THEN error({})", _text(FLOAT_UNDERFLOW));
            self.emit(&text, "syntax", "guard", subject);
        }
        self.emit(" ELSE (", "syntax", "guard", subject);
        self.operation(node, subject);
        self.emit(") END", "syntax", "guard", subject);
    }

    fn predicate(&mut self, node: &Predicate, qualified: bool, subject: &[SubjectPart]) {
        match node {
            Predicate::DuckDBLogic(logic) => {
                for (position, operand) in logic.operands.iter().enumerate() {
                    if logic.operator == "NOT" {
                        self.emit("NOT ", "syntax", "not", subject);
                    } else if position > 0 {
                        let text = format!(" {} ", logic.operator);
                        self.emit(&text, "syntax", "logical_operator", subject);
                    }
                    let inner = with(subject, I(position as i64));
                    let grouped = matches!(operand, Predicate::DuckDBLogic(_));
                    if grouped {
                        self.emit("(", "syntax", "group_open", &inner);
                    }
                    self.predicate(operand, qualified, &inner);
                    if grouped {
                        self.emit(")", "syntax", "group_close", &inner);
                    }
                }
            }
            Predicate::DuckDBNullTest(test) => {
                let read = Term::DuckDBRead(test.read.clone());
                self.term(&read, qualified, &with(subject, I(0)));
                let text = if test.negated {
                    " IS NOT NULL"
                } else {
                    " IS NULL"
                };
                self.emit(text, "syntax", "null_test", subject);
            }
            Predicate::DuckDBComparison(comparison) => {
                self.term(&comparison.left, qualified, &with(subject, I(0)));
                let text = format!(" {} ", comparison.operator);
                self.emit(&text, "syntax", "operator", subject);
                self.term(&comparison.right, qualified, &with(subject, I(1)));
            }
        }
    }
}

/// py: `_project/project_duckdb_sql.py:251`
pub fn render(
    ast: &std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBSelect>,
) -> (
    Vec<u8>,
    Vec<std::sync::Arc<crate::_project::project_duckdb_sql::Token>>,
) {
    let mut r = Renderer {
        ast,
        chunks: Vec::new(),
        tokens: Vec::new(),
    };
    r.emit("SELECT ", "syntax", "select", &[N("statement")]);
    for (position, column) in ast.columns.iter().enumerate() {
        let position = position as i64;
        if position > 0 {
            r.emit(", ", "syntax", "separator", &[N("statement")]);
        }
        if let Some(value) = &column.value {
            r.arithmetic(value, &[N("computed"), I(position)]);
        } else {
            let read = if column.function.is_none() {
                "projection"
            } else {
                "argument"
            };
            r.value(
                column.field,
                column.function.as_deref(),
                false,
                &[N("aggregate"), I(position)],
                &[N(read), I(position)],
            );
        }
        r.emit(" AS ", "syntax", "alias", &[N("projection"), I(position)]);
        let label = _quoted(&column.label);
        r.emit(&label, "identifier", "label", &[N("export"), I(position)]);
    }
    r.emit(" FROM temp.main.", "syntax", "from", &[N("statement")]);
    r.emit(
        &_quoted(&ast.relation),
        "identifier",
        "relation",
        &[N("source")],
    );
    for (position, join) in ast.joins.iter().enumerate() {
        let position = position as i64;
        let text = format!(" {} JOIN temp.main.", join.kind);
        r.emit(&text, "syntax", "join", &[N("join"), I(position)]);
        let name = _quoted(&relation(position + 1));
        r.emit(
            &name,
            "identifier",
            "relation",
            &[N("join_source"), I(position)],
        );
        r.emit(" ON ", "syntax", "on", &[N("join"), I(position)]);
        for (pair, sides) in join.on.iter().enumerate() {
            let equality = [N("join_on"), I(position), I(pair as i64)];
            if pair > 0 {
                r.emit(
                    " AND ",
                    "syntax",
                    "logical_operator",
                    &[N("join"), I(position)],
                );
            }
            for (side, field) in [sides.0, sides.1].into_iter().enumerate() {
                if side > 0 {
                    r.emit(" = ", "syntax", "operator", &equality);
                }
                r.value(
                    Some(field),
                    None,
                    false,
                    &[],
                    &with(&equality, I(side as i64)),
                );
            }
        }
    }
    if let Some(predicate) = &ast.r#where {
        r.emit(" WHERE ", "syntax", "where", &[N("filter")]);
        r.predicate(predicate, false, &[N("predicate")]);
    }
    if !ast.group_by.is_empty() {
        r.emit(" GROUP BY ", "syntax", "group_by", &[N("aggregation")]);
        for (position, field) in ast.group_by.iter().enumerate() {
            if position > 0 {
                r.emit(", ", "syntax", "separator", &[N("aggregation")]);
            }
            r.value(
                Some(*field),
                None,
                true,
                &[],
                &[N("group_key"), I(position as i64)],
            );
        }
    }
    if let Some(predicate) = &ast.having {
        r.emit(" HAVING ", "syntax", "having", &[N("having")]);
        r.predicate(predicate, true, &[N("having_predicate")]);
    }
    if !ast.order_by.is_empty() {
        r.emit(" ORDER BY ", "syntax", "order_by", &[N("order")]);
        for (position, key) in ast.order_by.iter().enumerate() {
            let item = [N("order_key"), I(position as i64)];
            if position > 0 {
                r.emit(", ", "syntax", "order_separator", &item);
            }
            r.value(key.field, key.function.as_deref(), true, &item, &item);
            let direction = DIRECTIONS[usize::from(key.descending)].1;
            r.emit(direction, "syntax", "order_direction", &item);
        }
    }
    if let Some(limit) = ast.limit {
        r.emit(" LIMIT ", "syntax", "limit", &[N("limit")]);
        r.emit(&limit.to_string(), "literal", "limit_value", &[N("limit")]);
    }
    (r.chunks, r.tokens)
}

/// py: `_project/project_duckdb_sql.py:419`
pub fn _pair(decimal: &(i64, i64)) -> String {
    format!("({},{})", decimal.0, decimal.1)
}

/// py: `_project/project_duckdb_sql.py:423`: `as_tuple()` of a non-finite Decimal has a str
/// exponent (scale 0) and its payload digits (`Infinity`: one 0).
pub fn literal_decimal(value: &DecimalValue) -> (i64, i64) {
    match value {
        DecimalValue::Finite(decimal) => {
            let (_sign, digits, exponent) = decimal.as_tuple();
            let scale = if exponent < 0 { -exponent } else { 0 };
            ((digits.len() as i64).max(scale), scale)
        }
        DecimalValue::Infinite { .. } => (1, 0),
        DecimalValue::NaN { payload, .. } => (payload.len() as i64, 0),
    }
}

/// `format(Decimal, "f")`.
fn decimal_f(value: &DecimalValue) -> String {
    let sign = |negative: bool| if negative { "-" } else { "" };
    match value {
        DecimalValue::Finite(decimal) => decimal.format_f(),
        DecimalValue::Infinite { negative } => format!("{}Infinity", sign(*negative)),
        DecimalValue::NaN {
            negative,
            signaling,
            payload,
        } => {
            let s = if *signaling { "s" } else { "" };
            format!("{}{s}NaN{payload}", sign(*negative))
        }
    }
}

/// `str(uuid.UUID)`.
fn uuid_text(value: u128) -> String {
    let hex = format!("{value:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// py: `_project/project_duckdb_sql.py:430`
pub fn _literal(value: &PyValue) -> (String, String, String) {
    let cast = |text: String, sql: &str| ("CAST(".to_owned(), text, format!(" AS {sql})"));
    let quoted = |text: &str| (String::new(), _text(text), String::new());
    match value {
        PyValue::Bool(flag) => {
            let text = if *flag { "TRUE" } else { "FALSE" };
            (String::new(), text.to_owned(), String::new())
        }
        PyValue::Int(int) => cast(int.decimal_unlimited(), "BIGINT"),
        PyValue::Float(float) => cast(format!("'{}'", pyvalue::float::repr(*float)), "DOUBLE"),
        PyValue::Datetime(datetime) => {
            cast(format!("'{}'", datetime.isoformat_micro()), "TIMESTAMP")
        }
        PyValue::Date(date) => cast(format!("'{}'", date.isoformat()), "DATE"),
        PyValue::Decimal(decimal) => {
            let pair = _pair(&literal_decimal(decimal));
            cast(
                format!("'{}'", decimal_f(decimal)),
                &format!("DECIMAL{pair}"),
            )
        }
        // Python encodes the SQL text as UTF-8, which fails on a lone surrogate.
        PyValue::Str(text) => quoted(text.as_str().expect("UTF-8 SQL text")),
        PyValue::None => quoted("None"),
        PyValue::Uuid(uuid) => quoted(&uuid_text(*uuid)),
        PyValue::Other => unreachable!("not a literal value"),
    }
}

/// py: `_project/project_duckdb_sql.py:454`
pub fn _text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// py: `_project/project_duckdb_sql.py:459`
pub fn arithmetic_holds(node: &DuckDBArithmetic) -> bool {
    if !node
        .operands
        .iter()
        .any(|o| matches!(o, Term::DuckDBRead(_)))
    {
        return false;
    }
    if node.operands.len() == 2 {
        return ["+", "-", "*"].contains(&node.operator.as_str())
            && ["Int", "Float"].contains(&node.tag.as_str());
    }
    let unary = node.operands.len() == 1 && ["-", "+"].contains(&node.operator.as_str());
    unary && node.tag == "Float"
}

/// py: `_project/project_duckdb_sql.py:473`
pub fn int_bounds(
    node: &std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBArithmetic>,
    bounds: &indexmap::IndexMap<i64, (i64, i64)>,
) -> Option<(i64, i64)> {
    // shortcut: an Int literal beyond i128 counts as out of range; ast_rules_hold admits only
    // signed-64 literals, the only ones the emitter builds.
    let full = (i128::from(SIGNED64.0), i128::from(SIGNED64.1));
    let mut ranges: Vec<(i128, i128)> = Vec::new();
    for operand in &node.operands {
        let range = match operand {
            Term::DuckDBLiteral(literal) => match &literal.value {
                PyValue::Int(int) => {
                    let value: i128 = int.decimal_unlimited().parse().ok()?;
                    (value, value)
                }
                _ => full,
            },
            Term::DuckDBRead(read) if read.field.is_some() => {
                let (low, high) = bounds[&read.field.expect("checked")];
                (i128::from(low), i128::from(high))
            }
            _ => full,
        };
        ranges.push(range);
    }
    let [(a, b), (c, d)] = ranges[..] else {
        panic!("ValueError: too many or not enough values to unpack")
    };
    let (low, high) = match node.operator.as_str() {
        "+" => (a.checked_add(c)?, b.checked_add(d)?),
        "-" => (a.checked_sub(d)?, b.checked_sub(c)?),
        _ => {
            let products = [
                a.checked_mul(c)?,
                a.checked_mul(d)?,
                b.checked_mul(c)?,
                b.checked_mul(d)?,
            ];
            (*products.iter().min()?, *products.iter().max()?)
        }
    };
    (full.0 <= low && high <= full.1).then_some((low as i64, high as i64))
}

/// py: `_project/project_duckdb_sql.py:500`
pub fn written(
    node: &std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBArithmetic>,
) -> i64 {
    if node.tag != "Float" || node.operands.len() == 1 {
        return 1;
    }
    if node.operator == "*" { 4 } else { 2 }
}

/// py: `_project/project_duckdb_sql.py:508`
pub fn literal_holds(value: &PyValue) -> bool {
    match value {
        PyValue::Int(int) => int.decimal_unlimited().parse::<i64>().is_ok(),
        PyValue::Float(float) => float.is_finite(),
        PyValue::Datetime(datetime) => {
            let key = |d: &Datetime| (d.date, d.hour, d.minute, d.second, d.microsecond);
            datetime.utcoffset.is_none()
                && key(&CIVIL.0) <= key(datetime)
                && key(datetime) <= key(&CIVIL.1)
        }
        PyValue::Date(date) => CIVIL.0.date <= *date,
        PyValue::Decimal(decimal) => {
            decimal.is_finite() && literal_decimal(decimal).0 <= MAX_PRECISION
        }
        PyValue::Str(text) => !text.has_surrogates() && !text.code_points().any(|c| c == 0),
        PyValue::Bool(_) => true,
        _ => false,
    }
}

/// py: `_project/project_duckdb_sql.py:529`
pub fn _joins_hold(joins: &[Arc<DuckDBJoin>], fields: i64) -> bool {
    if joins.is_empty() {
        return true;
    }
    let mut starts = vec![0];
    for join in joins {
        let previous = *starts.last().expect("non-empty");
        if !JOINS.contains(&join.kind.as_str())
            || !(previous < join.start && join.start < fields)
            || join.on.is_empty()
        {
            return false;
        }
        starts.push(join.start);
    }
    let ends = starts[2..].iter().copied().chain([fields]);
    for (join, end) in joins.iter().zip(ends) {
        for &(a, b) in &join.on {
            let inside = |field: i64| join.start <= field && field < end;
            if inside(a) == inside(b) || !(0..end).contains(&a) || !(0..end).contains(&b) {
                return false;
            }
        }
    }
    true
}

/// py: `_project/project_duckdb_sql.py:561`
pub fn ast_rules_hold(
    ast: &std::sync::Arc<crate::_project::project_duckdb_sql::DuckDBSelect>,
    fields: i64,
    labels: &[String],
) -> bool {
    if ast.relation != RELATION || !_joins_hold(&ast.joins, fields) || ast.columns.is_empty() {
        return false;
    }
    if !ast.columns.iter().map(|c| &c.label).eq(labels.iter()) {
        return false;
    }
    if !ast.decimal_sums.is_empty() {
        let sums: std::collections::BTreeSet<_> = ast
            .columns
            .iter()
            .filter(|column| column.function.as_deref() == Some("sum"))
            .filter_map(|column| column.field)
            .collect();
        if !ast.joins.is_empty()
            || ast
                .decimal_sums
                .iter()
                .any(|(field, scale)| !sums.contains(field) || !(0..=MAX_PRECISION).contains(scale))
        {
            return false;
        }
    }
    if ast.columns.iter().any(|c| {
        c.value
            .as_ref()
            .is_some_and(|v| !arithmetic_holds(v) || c.field.is_some() || c.function.is_some())
    }) {
        return false;
    }
    if ast.limit.is_some_and(|limit| limit < 0) {
        return false;
    }
    let mut rules = Rules {
        reads: ast.group_by.iter().map(|&k| Some(k)).collect(),
        values: ast
            .columns
            .iter()
            .filter(|c| c.value.is_none())
            .map(|c| (c.field, c.function.clone()))
            .collect(),
        placeholders: Vec::new(),
    };
    let grouped = !ast.group_by.is_empty() || ast.columns.iter().any(|c| c.function.is_some());
    for node in ast.columns.iter().filter_map(|c| c.value.as_ref()) {
        for operand in &node.operands {
            match operand {
                Term::DuckDBRead(read) => {
                    if read.function.is_some() {
                        return false;
                    }
                    rules.values.push((read.field, None));
                }
                Term::DuckDBLiteral(literal) => {
                    if !_value(&node.tag, &literal.value) || !literal_holds(&literal.value) {
                        return false;
                    }
                }
                Term::DuckDBParameter(parameter) => {
                    if parameter.tag != node.tag {
                        return false;
                    }
                    let tag = (parameter.tag.clone(), parameter.decimal);
                    rules.placeholders.push((parameter.placeholder, tag));
                }
            }
        }
    }
    if let Some(r#where) = &ast.r#where
        && !rules.holds(r#where, false)
    {
        return false;
    }
    if let Some(having) = &ast.having
        && (!grouped || !rules.holds(having, true))
    {
        return false;
    }
    // Placeholders are numbered from 1 in the order of their first use, and each keeps one type.
    let mut numbered: indexmap::IndexMap<i64, &PlaceholderType> = indexmap::IndexMap::new();
    for (number, tag) in &rules.placeholders {
        if !numbered.contains_key(number) && *number != numbered.len() as i64 + 1 {
            return false;
        }
        if *numbered.entry(*number).or_insert(tag) != tag {
            return false;
        }
    }
    let mut values = rules.values;
    values.extend(ast.order_by.iter().map(|k| (k.field, k.function.clone())));
    let mut reads = rules.reads;
    for (field, function) in values {
        match function {
            None => {
                // A grouped statement reads a field only through its group key.
                if grouped && !field.is_some_and(|f| ast.group_by.contains(&f)) {
                    return false;
                }
                reads.push(field);
            }
            Some(function) => {
                if aggregate(&function).is_none() || !grouped {
                    return false;
                }
                if field.is_some() || function != "count" {
                    reads.push(field);
                }
            }
        }
    }
    reads
        .iter()
        .all(|k| k.is_some_and(|k| 0 <= k && k < fields))
}

/// A placeholder's cast: its tag and Decimal (precision, scale).
type PlaceholderType = (String, Option<(i64, i64)>);
type Placeholder = (i64, PlaceholderType);

/// The lists `ast_rules_hold`'s nested `term` and `holds` append to.
struct Rules {
    reads: Vec<Option<i64>>,
    values: Vec<(Option<i64>, Option<String>)>,
    placeholders: Vec<Placeholder>,
}

impl Rules {
    /// One comparison side: "read", "constant", or None for no term.
    fn term(&mut self, node: &Term, having: bool) -> Option<&'static str> {
        match node {
            Term::DuckDBRead(read) => {
                if having {
                    self.values.push((read.field, read.function.clone()));
                } else if read.function.is_some() {
                    return None;
                } else {
                    self.reads.push(read.field);
                }
                Some("read")
            }
            Term::DuckDBParameter(parameter) => {
                let typed = lookup(CASTS, parameter.tag.as_str()).is_some()
                    && if parameter.tag != "Decimal" {
                        parameter.decimal.is_none()
                    } else {
                        parameter.decimal.is_some_and(|(p, s)| {
                            0 <= s && s <= p && (1..=MAX_PRECISION).contains(&p)
                        })
                    };
                if !typed {
                    return None;
                }
                let tag = (parameter.tag.clone(), parameter.decimal);
                self.placeholders.push((parameter.placeholder, tag));
                Some("constant")
            }
            Term::DuckDBLiteral(literal) => literal_holds(&literal.value).then_some("constant"),
        }
    }

    fn holds(&mut self, node: &Predicate, having: bool) -> bool {
        match node {
            Predicate::DuckDBLogic(logic) => {
                let arity = if logic.operator == "NOT" { 1 } else { 2 };
                LOGIC.contains(&logic.operator.as_str())
                    && logic.operands.len() == arity
                    && logic.operands.iter().all(|o| self.holds(o, having))
            }
            Predicate::DuckDBNullTest(test) => {
                self.term(&Term::DuckDBRead(test.read.clone()), having) == Some("read")
            }
            Predicate::DuckDBComparison(comparison) => {
                if !OPERATORS.iter().any(|(_, sql)| *sql == comparison.operator) {
                    return false;
                }
                let left = self.term(&comparison.left, having);
                let right = self.term(&comparison.right, having);
                matches!(
                    (left, right),
                    (Some("constant"), Some("read")) | (Some("read"), Some("constant"))
                )
            }
        }
    }
}
