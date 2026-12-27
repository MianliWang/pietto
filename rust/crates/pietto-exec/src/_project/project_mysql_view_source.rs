//! Mirror of `pietto._project.project_mysql_view_source` (`src/pietto/_project/project_mysql_view_source.py`, 418 lines; Pietto 191f0eed).
//!
//! Bounded native CREATE VIEW syntax. This data model grants no live authority.
//! Positions are Python `str` indices (code points), as the oracle's.

use std::sync::Arc;

/// py: `_project/project_mysql_view_source.py:9` (a `ValueError` whose one argument is the
/// category).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewSourceError(pub String);
impl ViewSourceError {
    #[must_use]
    pub fn new(category: &str) -> Self {
        Self(category.to_owned())
    }
}
impl std::fmt::Display for ViewSourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ViewSourceError {}

/// py: `_project/project_mysql_view_source.py:14`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ViewLimits {
    pub bytes: i64,
    pub tokens: i64,
    pub depth: i64,
    pub objects: i64,
    pub edges: i64,
}
impl Default for ViewLimits {
    fn default() -> Self {
        Self {
            bytes: 262_144,
            tokens: 32_768,
            depth: 48,
            objects: 128,
            edges: 1024,
        }
    }
}

/// py: `_project/project_mysql_view_source.py:23`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Token {
    pub kind: String,
    pub value: String,
    pub start: i64,
    pub end: i64,
}

/// py: `_project/project_mysql_view_source.py:31`
#[derive(Debug)]
pub struct Node {
    pub rule: String,
    pub start: i64,
    pub end: i64,
    pub children: Vec<Arc<Node>>,
}
// A flat SELECT can have thousands of operands within the token budget. Its left spine
// must be safe to discard even if the parser never gets to the depth check in verify_view.
impl Drop for Node {
    fn drop(&mut self) {
        let mut pending = std::mem::take(&mut self.children);
        while let Some(child) = pending.pop() {
            if let Some(mut node) = Arc::into_inner(child) {
                pending.append(&mut node.children);
            }
        }
    }
}

impl PartialEq for Node {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Node {}
impl std::hash::Hash for Node {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Node {
    #[must_use]
    pub fn new(rule: &str, start: i64, end: i64, children: Vec<Arc<Node>>) -> Arc<Self> {
        Arc::new(Self {
            rule: rule.to_owned(),
            start,
            end,
            children,
        })
    }
}

/// py: `_project/project_mysql_view_source.py:39`
#[derive(Debug, Clone)]
pub struct ViewDefinition {
    pub key: (String, String),
    pub sql: String,
    pub charset: String,
    pub collation: String,
    pub tree: Arc<Node>,
    pub references: Vec<(i64, String, String)>,
    pub sql_mode: String,
    pub quote_show_create: i64,
}
impl PartialEq for ViewDefinition {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ViewDefinition {}
impl std::hash::Hash for ViewDefinition {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ViewDefinition {
    /// The dataclass defaults of `sql_mode` and `quote_show_create`.
    #[must_use]
    pub fn new(
        key: (String, String),
        sql: String,
        charset: String,
        collation: String,
        tree: Arc<Node>,
        references: Vec<(i64, String, String)>,
    ) -> Self {
        Self {
            key,
            sql,
            charset,
            collation,
            tree,
            references,
            sql_mode: "ONLY_FULL_GROUP_BY,STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION".to_owned(),
            quote_show_create: 1,
        }
    }
}

fn err<T>(category: &str) -> Result<T, ViewSourceError> {
    Err(ViewSourceError::new(category))
}

/// `s.upper()`.
pub(crate) fn upper(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_uppercase();
    }
    let up = pyvalue::unicode::upper(&pyvalue::PyStr::from(s));
    up.as_str().unwrap_or_default().to_owned()
}

/// `s.lower()`.
fn lower(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    let low = pyvalue::unicode::lower(&pyvalue::PyStr::from(s));
    low.as_str().unwrap_or_default().to_owned()
}

fn is_space(c: char) -> bool {
    pyvalue::unicode::is_space(c as u32)
}
fn is_alpha(c: char) -> bool {
    pyvalue::unicode::is_alpha(c as u32)
}
fn is_alnum(c: char) -> bool {
    pyvalue::unicode::is_alnum(c as u32)
}

const SYMBOLS: &[&str] = &[
    "<=>", "<=", ">=", "<>", "!=", "=", "<", ">", "+", "-", "*", "/", "%", ".", ",", "(", ")", "@",
    // The reader stops at these, and names them.
    "|", "&", "^", "~",
];

/// `sql.startswith(prefix, i)` over code points.
fn starts(sql: &[char], i: usize, prefix: &str) -> bool {
    (i..)
        .zip(prefix.chars())
        .all(|(k, p)| sql.get(k) == Some(&p))
}

/// `0x[0-9A-Fa-f]+|[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?` matched at `i`: its length.
fn number_length(sql: &[char], i: usize) -> usize {
    if starts(sql, i, "0x") {
        let hex = sql[i + 2..].iter().take_while(|c| c.is_ascii_hexdigit());
        return 2 + hex.count();
    }
    let digits = |from: usize| {
        sql[from.min(sql.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let mut k = i + digits(i);
    if sql.get(k) == Some(&'.') && digits(k + 1) > 0 {
        k += 1 + digits(k + 1);
    }
    if matches!(sql.get(k), Some('e' | 'E')) {
        let sign = usize::from(matches!(sql.get(k + 1), Some('+' | '-')));
        let n = digits(k + 1 + sign);
        if n > 0 {
            k += 1 + sign + n;
        }
    }
    k - i
}

/// py: `_project/project_mysql_view_source.py:50`
///
/// Trusted shared base: exact spans, quoting/escapes, resource limits, no comments.
///
/// # Errors
/// The `ViewSourceError` category the oracle raises.
pub fn lex(sql: &str, limits: &ViewLimits) -> Result<Vec<Token>, ViewSourceError> {
    if sql.is_empty() || sql.len() as i128 > i128::from(limits.bytes) {
        return err("MYSQL_VIEW_DEFINITION_SIZE");
    }
    let sql: Vec<char> = sql.chars().collect();
    let n = sql.len();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let mut depth: i64 = 0;
    while i < n {
        if is_space(sql[i]) {
            i += 1;
            continue;
        }
        let start = i;
        let c = sql[i];
        if c == '\0'
            || c == '#'
            || starts(&sql, i, "/*")
            || (starts(&sql, i, "--") && (i + 2 == n || is_space(sql[i + 2])))
        {
            return err("MYSQL_VIEW_COMMENT_OR_CONTROL");
        }
        let (kind, text): (&str, String);
        if matches!(c, '`' | '\'' | '"') {
            let quote = c;
            let mut value = String::new();
            i += 1;
            let mut closed = false;
            while i < n {
                if sql[i] == quote {
                    if i + 1 < n && sql[i + 1] == quote {
                        value.push(quote);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                if sql[i] == '\\' && quote != '`' {
                    i += 1;
                    if i == n {
                        return err("MYSQL_VIEW_QUOTE");
                    }
                    value.push(match sql[i] {
                        '0' => '\0',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        'b' => '\u{8}',
                        'Z' => '\u{1a}',
                        other => other,
                    });
                    i += 1;
                } else {
                    value.push(sql[i]);
                    i += 1;
                }
            }
            if !closed {
                return err("MYSQL_VIEW_QUOTE");
            }
            kind = if quote == '`' { "id" } else { "string" };
            if kind == "id" && (value.is_empty() || value.contains('\0')) {
                return err("MYSQL_VIEW_IDENTIFIER");
            }
            text = value;
        } else if c.is_ascii_digit() {
            let length = number_length(&sql, i);
            text = sql[i..i + length].iter().collect();
            i += length;
            if i < n && (is_alpha(sql[i]) || matches!(sql[i], '_' | '$')) {
                return err("MYSQL_VIEW_NUMERIC_TOKEN");
            }
            kind = "number";
        } else if is_alpha(c) || matches!(c, '_' | '$') {
            i += 1;
            while i < n && (is_alnum(sql[i]) || matches!(sql[i], '_' | '$')) {
                i += 1;
            }
            kind = "word";
            text = sql[start..i].iter().collect();
        } else {
            let symbol = ["<=>", "<=", ">=", "<>", "!="]
                .into_iter()
                .find(|x| starts(&sql, i, x));
            text = symbol.map_or_else(|| c.to_string(), str::to_owned);
            if !SYMBOLS.contains(&text.as_str()) {
                return err("MYSQL_VIEW_TOKEN");
            }
            kind = "symbol";
            i += text.chars().count();
            depth += i64::from(text == "(") - i64::from(text == ")");
            if depth < 0 || depth > limits.depth {
                return err("MYSQL_VIEW_NESTING");
            }
        }
        tokens.push(Token {
            kind: kind.to_owned(),
            value: text,
            start: start as i64,
            end: i as i64,
        });
        if tokens.len() as i128 > i128::from(limits.tokens) {
            return err("MYSQL_VIEW_TOKEN_LIMIT");
        }
    }
    if depth != 0 {
        return err("MYSQL_VIEW_NESTING");
    }
    Ok(tokens)
}

/// The words that end an alias's place.
const AFTER_ALIAS: &[&str] = &[
    "FROM",
    "WHERE",
    "UNION",
    "GROUP",
    "HAVING",
    "WINDOW",
    "ORDER",
    "LIMIT",
    "ON",
    "JOIN",
    "INNER",
    "CROSS",
    "LEFT",
    "RIGHT",
    "LATERAL",
    "STRAIGHT_JOIN",
    "INTERSECT",
    "EXCEPT",
    "FOR",
    "USE",
    "FORCE",
    "IGNORE",
    "PARTITION",
];
pub(crate) const TRIM_SIDES: &[&str] = &["LEADING", "TRAILING", "BOTH"];
/// The units that MySQL prints in an INTERVAL and in an EXTRACT.
pub(crate) const UNITS: &[&str] = &[
    "MICROSECOND",
    "SECOND",
    "MINUTE",
    "HOUR",
    "DAY",
    "WEEK",
    "MONTH",
    "QUARTER",
    "YEAR",
    "YEAR_MONTH",
    "DAY_HOUR",
    "DAY_MINUTE",
    "DAY_SECOND",
    "DAY_MICROSECOND",
    "HOUR_MINUTE",
    "HOUR_SECOND",
    "HOUR_MICROSECOND",
    "MINUTE_SECOND",
    "MINUTE_MICROSECOND",
    "SECOND_MICROSECOND",
];
pub(crate) const CAST_TYPES: &[&str] = &[
    "SIGNED", "UNSIGNED", "CHAR", "BINARY", "DECIMAL", "DATE", "DATETIME", "TIME", "YEAR",
    "DOUBLE", "FLOAT", "JSON",
];
pub(crate) const FRAME: &[&str] = &[
    "ROWS",
    "RANGE",
    "BETWEEN",
    "AND",
    "UNBOUNDED",
    "PRECEDING",
    "FOLLOWING",
    "CURRENT",
    "ROW",
];

/// `{"OR": 1, "AND": 2, ...}.get(op, 0)`.
fn precedence(op: &str) -> i64 {
    match op {
        "OR" | "XOR" => 1,
        "AND" => 2,
        "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=" | "<=>" => 3,
        "+" | "-" => 4,
        "*" | "/" | "%" | "DIV" | "MOD" => 5,
        _ => 0,
    }
}

/// py: `_project/project_mysql_view_source.py:159`
#[derive(Debug)]
pub struct _Parser<'a> {
    pub tokens: &'a [Token],
    pub depth_limit: i64,
    pub i: usize,
}
impl<'a> _Parser<'a> {
    /// py: line 160
    #[must_use]
    pub fn new(tokens: &'a [Token], depth: i64) -> Self {
        Self {
            tokens,
            depth_limit: depth,
            i: 0,
        }
    }

    fn pos(&self) -> i64 {
        self.i as i64
    }

    /// py: line 165
    #[must_use]
    pub fn at(&self, value: &str) -> bool {
        self.tokens
            .get(self.i)
            .is_some_and(|t| (t.kind == "word" || t.kind == "symbol") && upper(&t.value) == value)
    }

    fn kind_in(&self, at: usize, kinds: &[&str]) -> bool {
        self.tokens
            .get(at)
            .is_some_and(|t| kinds.contains(&t.kind.as_str()))
    }

    /// py: line 172
    ///
    /// # Errors
    /// `MYSQL_VIEW_SYNTAX` when the next token is not `value`.
    pub fn take(&mut self, value: &str) -> Result<(), ViewSourceError> {
        if !self.at(value) {
            return err("MYSQL_VIEW_SYNTAX");
        }
        self.i += 1;
        Ok(())
    }

    fn any(&self, values: &[&str]) -> bool {
        values.iter().any(|value| self.at(value))
    }

    /// Takes `value` when it is next.
    fn maybe(&mut self, value: &str) -> bool {
        let found = self.at(value);
        self.i += usize::from(found);
        found
    }

    /// `item` once, and again after each comma.
    fn list(
        &mut self,
        into: &mut Vec<Arc<Node>>,
        item: &mut dyn FnMut(&mut Self) -> Result<Arc<Node>, ViewSourceError>,
    ) -> Result<(), ViewSourceError> {
        into.push(item(self)?);
        while self.maybe(",") {
            into.push(item(self)?);
        }
        Ok(())
    }

    /// py: line 177
    ///
    /// # Errors
    /// The oracle's categories.
    pub fn name(&mut self, maximum: usize) -> Result<Arc<Node>, ViewSourceError> {
        let start = self.pos();
        for _ in 0..maximum {
            if !self.kind_in(self.i, &["id", "word"]) {
                return err("MYSQL_VIEW_IDENTIFIER");
            }
            self.i += 1;
            if !self.at(".") {
                return Ok(Node::new("name", start, self.pos(), vec![]));
            }
            self.i += 1;
            if self.at("*") {
                self.i += 1;
                return Ok(Node::new("star", start, self.pos(), vec![]));
            }
        }
        err("MYSQL_VIEW_QUALIFICATION")
    }

    /// py: line 194
    ///
    /// # Errors
    /// The oracle's categories.
    pub fn expression(&mut self, minimum: i64, depth: i64) -> Result<Arc<Node>, ViewSourceError> {
        if depth > self.depth_limit {
            return err("MYSQL_VIEW_NESTING");
        }
        let start = self.pos();
        let mut node;
        if self.at("+") || self.at("-") || self.at("NOT") {
            self.i += 1;
            let child = self.expression(6, depth + 1)?;
            node = Node::new("unary", start, self.pos(), vec![child]);
        } else if self.at("(") {
            self.i += 1;
            let query = self.any(&["SELECT", "WITH"]);
            let mut children = Vec::new();
            if query {
                children.push(self.query()?);
            } else {
                self.list(&mut children, &mut |p| p.expression(0, depth + 1))?;
            }
            self.take(")")?;
            let rule = match (query, children.len()) {
                (true, _) => "subquery",
                (false, 1) => "group",
                _ => "tuple",
            };
            node = Node::new(rule, start, self.pos(), children);
        } else if self.at("CAST") {
            self.i += 1;
            self.take("(")?;
            let child = self.expression(0, depth + 1)?;
            self.take("AS")?;
            self.cast_type()?;
            self.take(")")?;
            node = Node::new("cast", start, self.pos(), vec![child]);
        } else if self.at("CONVERT") && self.follows("(") {
            self.i += 2;
            let child = self.expression(0, depth + 1)?;
            self.take("USING")?;
            self.i += usize::from(self.kind_in(self.i, &["word"]));
            self.take(")")?;
            node = Node::new("convert", start, self.pos(), vec![child]);
        } else if self.at("CASE") {
            self.i += 1;
            let mut children = Vec::new();
            if !self.at("WHEN") {
                children.push(self.expression(0, depth + 1)?);
            }
            loop {
                self.take("WHEN")?;
                children.push(self.expression(0, depth + 1)?);
                self.take("THEN")?;
                children.push(self.expression(0, depth + 1)?);
                if !self.at("WHEN") {
                    break;
                }
            }
            if self.maybe("ELSE") {
                children.push(self.expression(0, depth + 1)?);
            }
            self.take("END")?;
            node = Node::new("case", start, self.pos(), children);
        } else if self.at("EXISTS") && self.follows("(") {
            self.i += 2;
            let child = self.query()?;
            self.take(")")?;
            node = Node::new("exists", start, self.pos(), vec![child]);
        } else if self.at("INTERVAL") && !self.follows("(") {
            self.i += 1;
            let child = self.expression(6, depth + 1)?;
            self.unit()?;
            node = Node::new("interval", start, self.pos(), vec![child]);
        } else if self.at("EXTRACT") && self.follows("(") {
            self.i += 2;
            self.unit()?;
            self.take("FROM")?;
            let child = self.expression(0, depth + 1)?;
            self.take(")")?;
            node = Node::new("extract", start, self.pos(), vec![child]);
        } else if self.at("TRIM") && self.follows("(") {
            self.i += 2;
            let mut children = Vec::new();
            if self.any(TRIM_SIDES) {
                self.i += 1;
                children.push(self.expression(0, depth + 1)?);
                self.take("FROM")?;
            }
            children.push(self.expression(0, depth + 1)?);
            if children.len() == 1 && self.maybe("FROM") {
                children.push(self.expression(0, depth + 1)?);
            }
            self.take(")")?;
            node = Node::new("trim", start, self.pos(), children);
        } else if self.i < self.tokens.len()
            && (self.kind_in(self.i, &["number", "string"])
                || ["NULL", "TRUE", "FALSE"].iter().any(|x| self.at(x)))
        {
            self.i += 1;
            node = Node::new("literal", start, self.pos(), vec![]);
        } else if self.i + 1 < self.tokens.len()
            && self.tokens[self.i].kind == "word"
            && [
                "_utf8mb4",
                "_utf8mb3",
                "_utf8",
                "_binary",
                "_latin1",
                "n",
                "date",
                "time",
                "timestamp",
            ]
            .contains(&lower(&self.tokens[self.i].value).as_str())
            && self.tokens[self.i + 1].kind == "string"
        {
            self.i += 2;
            node = Node::new("introduced", start, self.pos(), vec![]);
        } else if self.at("*") {
            self.i += 1;
            node = Node::new("star", start, self.pos(), vec![]);
        } else if self.any(&["ANY", "ALL"]) {
            return err("MYSQL_VIEW_SYNTAX");
        } else {
            let name = self.name(3)?;
            if self.at("(") {
                self.i += 1;
                let mut children = vec![name];
                if !self.at(")") {
                    self.maybe("DISTINCT");
                    // `timestampdiff(MONTH, a, b)`
                    if self.any(UNITS) && !self.follows("(") {
                        children.push(Node::new("unit", self.pos(), self.pos() + 1, vec![]));
                        self.i += 1;
                        self.take(",")?;
                    }
                    self.list(&mut children, &mut |p| p.expression(0, depth + 1))?;
                    if self.maybe("ORDER") {
                        self.take("BY")?;
                        self.list(&mut children, &mut |p| p.order_item(depth + 1))?;
                    }
                    if self.maybe("SEPARATOR") {
                        self.i += usize::from(self.kind_in(self.i, &["string"]));
                    }
                }
                self.take(")")?;
                node = Node::new("call", start, self.pos(), children);
                if self.maybe("OVER") {
                    let window = if self.at("(") {
                        self.window(depth + 1)?
                    } else {
                        self.name(1)?
                    };
                    node = Node::new("over", start, self.pos(), vec![node, window]);
                }
            } else {
                node = name;
            }
        }
        while self.i < self.tokens.len() {
            if self.at("IS") && minimum <= 3 {
                self.i += 1;
                if self.at("NOT") {
                    self.i += 1;
                }
                if self.any(&["TRUE", "FALSE"]) {
                    self.i += 1;
                    node = Node::new("is_true", start, self.pos(), vec![node]);
                    continue;
                }
                self.take("NULL")?;
                node = Node::new("is_null", start, self.pos(), vec![node]);
                continue;
            }
            if self.maybe("COLLATE") {
                self.i += usize::from(self.kind_in(self.i, &["word"]));
                node = Node::new("collate", start, self.pos(), vec![node]);
                continue;
            }
            let negated = usize::from(self.at("NOT"));
            let test = self
                .tokens
                .get(self.i + negated)
                .filter(|t| t.kind == "word");
            let test = test.map(|t| upper(&t.value)).unwrap_or_default();
            if minimum <= 3 && ["IN", "BETWEEN", "LIKE"].contains(&test.as_str()) {
                self.i += negated + 1;
                let mut children = vec![node];
                let rule = match test.as_str() {
                    "IN" => {
                        self.take("(")?;
                        if self.any(&["SELECT", "WITH"]) {
                            children.push(self.query()?);
                        } else {
                            self.list(&mut children, &mut |p| p.expression(0, depth + 1))?;
                        }
                        self.take(")")?;
                        "in"
                    }
                    "BETWEEN" => {
                        children.push(self.expression(4, depth + 1)?);
                        self.take("AND")?;
                        children.push(self.expression(4, depth + 1)?);
                        "between"
                    }
                    _ => {
                        children.push(self.expression(4, depth + 1)?);
                        if self.maybe("ESCAPE") {
                            children.push(self.expression(4, depth + 1)?);
                        }
                        "like"
                    }
                };
                node = Node::new(rule, start, self.pos(), children);
                continue;
            }
            let token = &self.tokens[self.i];
            let priority = if token.kind == "id" {
                0
            } else {
                precedence(&upper(&token.value))
            };
            if priority == 0 || priority < minimum {
                break;
            }
            self.i += 1;
            let right = self.expression(priority + 1, depth + 1)?;
            node = Node::new("binary", start, self.pos(), vec![node, right]);
        }
        Ok(node)
    }

    fn follows(&self, value: &str) -> bool {
        (self.tokens.get(self.i + 1)).is_some_and(|t| t.kind == "symbol" && t.value == value)
    }

    /// The unit of an INTERVAL or an EXTRACT.
    fn unit(&mut self) -> Result<(), ViewSourceError> {
        if !self.any(UNITS) {
            return err("MYSQL_VIEW_SYNTAX");
        }
        self.i += 1;
        Ok(())
    }

    /// The type of a CAST, up to its closing parenthesis; the verifier reads which it is.
    fn cast_type(&mut self) -> Result<(), ViewSourceError> {
        if !self.any(CAST_TYPES) {
            return err("MYSQL_VIEW_SYNTAX");
        }
        self.i += 1;
        if self.maybe("(") {
            self.i += usize::from(self.kind_in(self.i, &["number"]));
            if self.maybe(",") {
                self.i += usize::from(self.kind_in(self.i, &["number"]));
            }
            self.take(")")?;
        }
        if self.maybe("CHARSET") {
            self.i += usize::from(self.kind_in(self.i, &["word"]));
        }
        self.maybe("INTEGER");
        Ok(())
    }

    fn order_item(&mut self, depth: i64) -> Result<Arc<Node>, ViewSourceError> {
        let start = self.pos();
        let child = self.expression(0, depth)?;
        self.i += usize::from(self.any(&["ASC", "DESC"]));
        Ok(Node::new("order_item", start, self.pos(), vec![child]))
    }

    /// `(PARTITION BY ... ORDER BY ... ROWS ...)`, which may begin with the name of another window.
    fn window(&mut self, depth: i64) -> Result<Arc<Node>, ViewSourceError> {
        let start = self.pos();
        self.take("(")?;
        let mut children = Vec::new();
        if self.kind_in(self.i, &["id"]) {
            children.push(self.name(1)?);
        }
        if self.maybe("PARTITION") {
            self.take("BY")?;
            self.list(&mut children, &mut |p| p.expression(0, depth))?;
        }
        if self.maybe("ORDER") {
            self.take("BY")?;
            self.list(&mut children, &mut |p| p.order_item(depth))?;
        }
        if self.any(&["ROWS", "RANGE"]) {
            while self.any(FRAME) || self.kind_in(self.i, &["number"]) {
                self.i += 1;
            }
        }
        self.take(")")?;
        Ok(Node::new("window", start, self.pos(), children))
    }

    /// py: line 290
    ///
    /// # Errors
    /// The oracle's categories.
    pub fn alias(&mut self) -> Result<Option<Arc<Node>>, ViewSourceError> {
        if self.at("AS") {
            self.i += 1;
            return self.name(1).map(Some);
        }
        if self.kind_in(self.i, &["id", "word"]) && !self.any(AFTER_ALIAS) {
            return self.name(1).map(Some);
        }
        Ok(None)
    }

    /// py: line 302
    ///
    /// # Errors
    /// The oracle's categories.
    pub fn select(&mut self) -> Result<Arc<Node>, ViewSourceError> {
        let start = self.pos();
        if self.at("(") {
            self.i += 1;
            let q = self.query()?;
            self.take(")")?;
            return Ok(Node::new("query_group", start, self.pos(), vec![q]));
        }
        self.take("SELECT")?;
        self.maybe("DISTINCT");
        if self.at("STRAIGHT_JOIN") {
            return err("MYSQL_VIEW_SYNTAX");
        }
        let mut children = Vec::new();
        loop {
            let begin = self.pos();
            let expression = self.expression(0, 0)?;
            let alias = self.alias()?;
            let mut items = vec![expression];
            items.extend(alias);
            children.push(Node::new("projection", begin, self.pos(), items));
            if !self.at(",") {
                break;
            }
            self.i += 1;
        }
        if self.maybe("FROM") && !self.maybe("DUAL") {
            children.push(self.relation_tree(0)?);
        }
        if self.at("WHERE") {
            self.i += 1;
            let expr = self.expression(0, 0)?;
            children.push(Node::new("where", expr.start, expr.end, vec![expr]));
        }
        if self.maybe("GROUP") {
            self.take("BY")?;
            let begin = self.pos();
            let mut keys = Vec::new();
            self.list(&mut keys, &mut |p| p.expression(0, 0))?;
            children.push(Node::new("group_by", begin, self.pos(), keys));
        }
        if self.maybe("HAVING") {
            let expr = self.expression(0, 0)?;
            children.push(Node::new("having", expr.start, expr.end, vec![expr]));
        }
        if self.maybe("WINDOW") {
            self.list(&mut children, &mut |p| {
                let begin = p.pos();
                let name = p.name(1)?;
                p.take("AS")?;
                let window = p.window(0)?;
                Ok(Node::new(
                    "named_window",
                    begin,
                    p.pos(),
                    vec![name, window],
                ))
            })?;
        }
        Ok(Node::new("select", start, self.pos(), children))
    }

    /// A table, a view, a derived table or a JOIN of them.
    fn relation_tree(&mut self, depth: i64) -> Result<Arc<Node>, ViewSourceError> {
        if depth > self.depth_limit {
            return err("MYSQL_VIEW_NESTING");
        }
        let start = self.pos();
        let mut node = self.one_relation(depth)?;
        while self.any(&["JOIN", "INNER", "CROSS", "LEFT"]) {
            if self.any(&["INNER", "CROSS", "LEFT"]) {
                self.i += 1;
            }
            self.take("JOIN")?;
            let mut children = vec![node, self.one_relation(depth)?];
            if self.maybe("ON") {
                children.push(self.expression(0, 0)?);
            }
            node = Node::new("join", start, self.pos(), children);
        }
        Ok(node)
    }

    /// Whether the parenthesis at `at` holds a query. `((select ...` may also begin a JOIN whose first
    /// table is a derived one, and only that has an alias behind its own parenthesis.
    fn opens_query(&self, at: usize) -> bool {
        let word = |i: usize, words: &[&str]| {
            (self.tokens.get(i))
                .is_some_and(|t| t.kind != "string" && words.contains(&upper(&t.value).as_str()))
        };
        if word(at + 1, &["SELECT", "WITH"]) {
            return true;
        }
        if !word(at + 1, &["("]) || !self.opens_query(at + 1) {
            return false;
        }
        let mut open = 0;
        let close = (at + 1..self.tokens.len()).find(|&i| {
            open += i32::from(word(i, &["("])) - i32::from(word(i, &[")"]));
            open == 0
        });
        close.is_some_and(|i| word(i + 1, &[")", "UNION", "ORDER", "LIMIT"]))
    }

    fn one_relation(&mut self, depth: i64) -> Result<Arc<Node>, ViewSourceError> {
        let begin = self.pos();
        if !self.at("(") {
            let name = self.name(2)?;
            let alias = self.alias()?;
            let mut items = vec![name];
            items.extend(alias);
            return Ok(Node::new("relation", begin, self.pos(), items));
        }
        let query = self.opens_query(self.i);
        self.i += 1;
        if !query {
            let join = self.relation_tree(depth + 1)?;
            self.take(")")?;
            return Ok(Node::new("join_group", begin, self.pos(), vec![join]));
        }
        let q = self.query()?;
        self.take(")")?;
        let Some(alias) = self.alias()? else {
            return err("MYSQL_VIEW_DERIVED_ALIAS");
        };
        let mut items = vec![q, alias];
        self.column_names(&mut items)?;
        Ok(Node::new("derived", begin, self.pos(), items))
    }

    /// The column names of a derived table or a common table expression, `(a, b)`, if it has them.
    fn column_names(&mut self, into: &mut Vec<Arc<Node>>) -> Result<(), ViewSourceError> {
        if self.maybe("(") {
            self.list(into, &mut |p| p.name(1))?;
            self.take(")")?;
        }
        Ok(())
    }

    /// py: line 354
    ///
    /// # Errors
    /// The oracle's categories.
    pub fn query(&mut self) -> Result<Arc<Node>, ViewSourceError> {
        let start = self.pos();
        if self.maybe("WITH") {
            if self.at("RECURSIVE") {
                return err("MYSQL_VIEW_SYNTAX");
            }
            let mut children = Vec::new();
            self.list(&mut children, &mut |p| {
                let begin = p.pos();
                let mut items = vec![p.name(1)?];
                p.column_names(&mut items)?;
                p.take("AS")?;
                p.take("(")?;
                items.push(p.query()?);
                p.take(")")?;
                Ok(Node::new("cte", begin, p.pos(), items))
            })?;
            children.push(self.query()?);
            return Ok(Node::new("with", start, self.pos(), children));
        }
        let mut node = self.select()?;
        while self.at("UNION") {
            self.i += 1;
            self.maybe("ALL");
            let right = self.select()?;
            node = Node::new("union", node.start, self.pos(), vec![node, right]);
        }
        if self.any(&["ORDER", "LIMIT"]) {
            let mut children = vec![node];
            if self.maybe("ORDER") {
                self.take("BY")?;
                self.list(&mut children, &mut |p| p.order_item(0))?;
            }
            if self.maybe("LIMIT") {
                self.i += usize::from(self.kind_in(self.i, &["number"]));
                if self.maybe(",") {
                    self.i += usize::from(self.kind_in(self.i, &["number"]));
                }
            }
            node = Node::new("result", start, self.pos(), children);
        }
        Ok(node)
    }

    /// py: line 363
    ///
    /// # Errors
    /// The oracle's categories.
    pub fn view(&mut self) -> Result<Arc<Node>, ViewSourceError> {
        self.take("CREATE")?;
        self.take("ALGORITHM")?;
        self.take("=")?;
        if !["UNDEFINED", "MERGE", "TEMPTABLE"]
            .iter()
            .any(|x| self.at(x))
        {
            return err("MYSQL_VIEW_ALGORITHM");
        }
        self.i += 1;
        self.take("DEFINER")?;
        self.take("=")?;
        for marker in ["@", "SQL"] {
            if !self.kind_in(self.i, &["id", "word", "string"]) {
                return err("MYSQL_VIEW_DEFINER");
            }
            self.i += 1;
            self.take(marker)?;
        }
        self.take("SECURITY")?;
        if !self.at("DEFINER") && !self.at("INVOKER") {
            return err("MYSQL_VIEW_SECURITY");
        }
        self.i += 1;
        self.take("VIEW")?;
        let mut children = vec![self.name(2)?];
        self.column_names(&mut children)?;
        self.take("AS")?;
        children.push(self.query()?);
        // `WITH CASCADED CHECK OPTION` binds who writes through the view.
        if self.at("WITH") && self.tokens.len() == self.i + 4 {
            self.i += 1;
            self.i += usize::from(self.any(&["CASCADED", "LOCAL"]));
            self.take("CHECK")?;
            self.take("OPTION")?;
        }
        if self.i != self.tokens.len() {
            return err("MYSQL_VIEW_TRAILING_SYNTAX");
        }
        Ok(Node::new("view", 0, self.pos(), children))
    }
}

/// Each table or view that `node` reads, with its place: a name in `scope`, those of the common table
/// expressions around it, is none.
fn relations(tokens: &[Token], node: &Node, schema: &str) -> Vec<(i64, String, String)> {
    let names = |node: &Node| -> Vec<String> {
        tokens[node.start as usize..node.end as usize]
            .iter()
            .filter(|t| t.kind == "id" || t.kind == "word")
            .map(|t| t.value.clone())
            .collect()
    };
    // Count references before the independent verifier checks tree depth. A long,
    // flat UNION can reach the edge limit without a single nested parenthesis.
    let mut refs = Vec::new();
    let mut scope = Vec::new();
    let mut pending = vec![(node, None)];
    while let Some((node, exit)) = pending.pop() {
        if let Some(known) = exit {
            scope.truncate(known);
            // A CTE is in scope for its later siblings, never for its own definition.
            if node.rule == "cte" {
                scope.extend(names(&node.children[0]));
            }
        } else if node.rule == "relation" {
            match &names(&node.children[0])[..] {
                [name] if scope.contains(name) => {}
                [name] => refs.push((node.start, schema.to_owned(), name.clone())),
                [schema, .., name] => refs.push((node.start, schema.clone(), name.clone())),
                [] => {}
            }
        } else {
            pending.push((node, Some(scope.len())));
            pending.extend(
                node.children
                    .iter()
                    .rev()
                    .map(|child| (child.as_ref(), None)),
            );
        }
    }
    refs
}

/// What the text holds where the reader stops, for a refusal to name.
#[must_use]
pub fn stopped_at(sql: &str, limits: &ViewLimits) -> Option<String> {
    let tokens = match lex(sql, limits) {
        Ok(tokens) => tokens,
        Err(_) => return None,
    };
    let mut parser = _Parser::new(&tokens, limits.depth);
    parser.view().err()?;
    let mut token = tokens.get(parser.i)?;
    // `lateral (` and `json_table(` read as the name of a table, up to the parenthesis.
    if token.value == "(" {
        let before = parser.i.checked_sub(1).and_then(|i| tokens.get(i));
        token = before.filter(|t| t.kind == "word").unwrap_or(token);
    }
    if token.kind != "word" {
        return Some(token.value.clone());
    }
    let word = upper(&token.value);
    // `WITH ROLLUP`
    let next = (tokens.get(parser.i + 1)).filter(|next| word == "WITH" && next.kind == "word");
    Some(next.map_or(word.clone(), |next| {
        format!("{word} {}", upper(&next.value))
    }))
}

/// py: `_project/project_mysql_view_source.py:394` (`charset="utf8mb4"`,
/// `collation="utf8mb4_0900_bin"` and `limits=ViewLimits()` are the oracle's defaults).
///
/// # Errors
/// The oracle's categories.
pub fn recognize_view(
    key: &(String, String),
    sql: &str,
    charset: &str,
    collation: &str,
    limits: &ViewLimits,
) -> Result<ViewDefinition, ViewSourceError> {
    let tokens = lex(sql, limits)?;
    let tree = _Parser::new(&tokens, limits.depth).view()?;
    let mut refs = relations(&tokens, &tree, &key.0);
    refs.sort();
    if refs.len() as i128 > i128::from(limits.edges) {
        return err("MYSQL_VIEW_EDGE_LIMIT");
    }
    Ok(ViewDefinition::new(
        key.clone(),
        sql.to_owned(),
        charset.to_owned(),
        collation.to_owned(),
        tree,
        refs,
    ))
}
