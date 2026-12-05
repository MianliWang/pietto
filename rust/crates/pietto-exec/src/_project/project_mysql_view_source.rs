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
];

/// `sql.startswith(prefix, i)` over code points.
fn starts(sql: &[char], i: usize, prefix: &str) -> bool {
    (i..)
        .zip(prefix.chars())
        .all(|(k, p)| sql.get(k) == Some(&p))
}

/// `[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?` matched at `i`: its length.
fn number_length(sql: &[char], i: usize) -> usize {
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

/// `{"OR": 1, "AND": 2, ...}.get(op, 0)`.
fn precedence(op: &str) -> i64 {
    match op {
        "OR" => 1,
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
            .is_some_and(|t| t.kind != "id" && upper(&t.value) == value)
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
            let query = self.at("SELECT");
            let child = if query {
                self.query()?
            } else {
                self.expression(0, depth + 1)?
            };
            self.take(")")?;
            let rule = if query { "subquery" } else { "group" };
            node = Node::new(rule, start, self.pos(), vec![child]);
        } else if self.at("CAST") {
            self.i += 1;
            self.take("(")?;
            let child = self.expression(0, depth + 1)?;
            self.take("AS")?;
            self.take("SIGNED")?;
            if self.at("INTEGER") {
                self.i += 1;
            }
            self.take(")")?;
            node = Node::new("cast", start, self.pos(), vec![child]);
        } else if self.i < self.tokens.len()
            && (self.kind_in(self.i, &["number", "string"])
                || ["NULL", "TRUE", "FALSE"].iter().any(|x| self.at(x)))
        {
            self.i += 1;
            node = Node::new("literal", start, self.pos(), vec![]);
        } else if self.i + 1 < self.tokens.len()
            && self.tokens[self.i].kind == "word"
            && ["_utf8mb4", "_utf8mb3", "_utf8", "_binary", "_latin1", "n"]
                .contains(&lower(&self.tokens[self.i].value).as_str())
            && self.tokens[self.i + 1].kind == "string"
        {
            self.i += 2;
            node = Node::new("introduced", start, self.pos(), vec![]);
        } else if self.at("*") {
            self.i += 1;
            node = Node::new("star", start, self.pos(), vec![]);
        } else {
            let name = self.name(3)?;
            if self.at("(") {
                self.i += 1;
                let mut children = vec![name];
                if !self.at(")") {
                    children.push(self.expression(0, depth + 1)?);
                    while self.at(",") {
                        self.i += 1;
                        children.push(self.expression(0, depth + 1)?);
                    }
                }
                self.take(")")?;
                node = Node::new("call", start, self.pos(), children);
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
                self.take("NULL")?;
                node = Node::new("is_null", start, self.pos(), vec![node]);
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

    /// py: line 290
    ///
    /// # Errors
    /// The oracle's categories.
    pub fn alias(&mut self) -> Result<Option<Arc<Node>>, ViewSourceError> {
        if self.at("AS") {
            self.i += 1;
            return self.name(1).map(Some);
        }
        if self.kind_in(self.i, &["id", "word"])
            && !["FROM", "WHERE", "UNION"].iter().any(|k| self.at(k))
        {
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
        if self.at("FROM") {
            self.i += 1;
            let begin = self.pos();
            let relation = if self.at("(") {
                self.i += 1;
                let q = self.query()?;
                self.take(")")?;
                let Some(alias) = self.alias()? else {
                    return err("MYSQL_VIEW_DERIVED_ALIAS");
                };
                Node::new("derived", begin, self.pos(), vec![q, alias])
            } else {
                let name = self.name(2)?;
                let alias = self.alias()?;
                let mut items = vec![name];
                items.extend(alias);
                Node::new("relation", begin, self.pos(), items)
            };
            children.push(relation);
        }
        if self.at("WHERE") {
            self.i += 1;
            let expr = self.expression(0, 0)?;
            children.push(Node::new("where", expr.start, expr.end, vec![expr]));
        }
        Ok(Node::new("select", start, self.pos(), children))
    }

    /// py: line 354
    ///
    /// # Errors
    /// The oracle's categories.
    pub fn query(&mut self) -> Result<Arc<Node>, ViewSourceError> {
        let mut node = self.select()?;
        while self.at("UNION") {
            self.i += 1;
            self.take("ALL")?;
            let right = self.select()?;
            node = Node::new("union", node.start, self.pos(), vec![node, right]);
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
        let name = self.name(2)?;
        self.take("AS")?;
        let query = self.query()?;
        if self.i != self.tokens.len() {
            return err("MYSQL_VIEW_TRAILING_SYNTAX");
        }
        Ok(Node::new("view", 0, self.pos(), vec![name, query]))
    }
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
    let mut refs = Vec::new();
    let mut pending = vec![tree.clone()];
    while let Some(node) = pending.pop() {
        if node.rule == "relation" {
            let name = &node.children[0];
            let values: Vec<&str> = tokens[name.start as usize..name.end as usize]
                .iter()
                .filter(|t| t.kind == "id" || t.kind == "word")
                .map(|t| t.value.as_str())
                .collect();
            let schema = if values.len() == 1 {
                key.0.clone()
            } else {
                values[0].to_owned()
            };
            refs.push((node.start, schema, values[values.len() - 1].to_owned()));
        }
        pending.extend(node.children.iter().rev().cloned());
    }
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
