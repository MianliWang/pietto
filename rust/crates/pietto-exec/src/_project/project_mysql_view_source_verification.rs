//! Mirror of `pietto._project.project_mysql_view_source_verification` (`src/pietto/_project/project_mysql_view_source_verification.py`, 544 lines; Pietto 191f0eed).
//!
//! Independent native-view derivation/closure checking; no live execution grants.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_plan::_project::project_sql_emission_parameters::{PyValue, same_value};

use crate::_project::project_mysql_view_source::{
    Node, Token, ViewDefinition, ViewLimits, ViewSourceError, lex, upper,
};

/// A `(schema, name)` object key.
pub type Key = (String, String);

/// py: `_project/project_mysql_view_source_verification.py:17` (the default category is
/// `MYSQL_VIEW_DERIVATION`).
///
/// # Errors
/// `category` when `condition` is false.
pub fn need(condition: bool, category: &str) -> Result<(), ViewSourceError> {
    if condition {
        Ok(())
    } else {
        Err(ViewSourceError::new(category))
    }
}

const DERIVATION: &str = "MYSQL_VIEW_DERIVATION";

/// py: `_project/project_mysql_view_source_verification.py:22`
#[must_use]
pub fn _word(token: &Token, value: &str) -> bool {
    (token.kind == "word" || token.kind == "symbol") && upper(&token.value) == value
}

/// py: `_project/project_mysql_view_source_verification.py:30`
///
/// # Errors
/// `MYSQL_VIEW_DERIVATION` unless the tokens are 1-3 dotted names.
pub fn _names(tokens: &[Token]) -> Result<Vec<String>, ViewSourceError> {
    need([1, 3, 5].contains(&tokens.len()), DERIVATION)?;
    need(
        tokens
            .iter()
            .step_by(2)
            .all(|t| t.kind == "id" || t.kind == "word"),
        DERIVATION,
    )?;
    need(
        tokens.iter().skip(1).step_by(2).all(|t| _word(t, ".")),
        DERIVATION,
    )?;
    Ok(tokens.iter().step_by(2).map(|t| t.value.clone()).collect())
}

/// One item of a production's surface: a token as upper-cased text (a word or symbol), any
/// other token, or a child node (compared by identity).
enum Word<'a> {
    Text(String),
    Tok,
    Node(&'a Arc<Node>),
}

/// One expected item: text or the very child.
enum Pat<'a> {
    T(&'static str),
    N(&'a Arc<Node>),
}

impl Word<'_> {
    fn is(&self, text: &str) -> bool {
        matches!(self, Word::Text(t) if t == text)
    }
    fn is_node(&self, node: &Arc<Node>) -> bool {
        matches!(self, Word::Node(n) if Arc::ptr_eq(n, node))
    }
    fn matches(&self, pat: &Pat<'_>) -> bool {
        match pat {
            Pat::T(text) => self.is(text),
            Pat::N(node) => self.is_node(node),
        }
    }
    fn in_(&self, texts: &[&str]) -> bool {
        texts.iter().any(|t| self.is(t))
    }
}

/// The surface words of `part`.
fn push_tokens<'a>(surface: &mut Vec<Word<'a>>, part: &'a [Token]) {
    for t in part {
        surface.push(if t.kind == "word" || t.kind == "symbol" {
            Word::Text(upper(&t.value))
        } else {
            Word::Tok
        });
    }
}

/// `words == [..]`.
fn seq(words: &[Word<'_>], pattern: &[Pat<'_>]) -> bool {
    words.len() == pattern.len() && words.iter().zip(pattern).all(|(w, p)| w.matches(p))
}

/// py: `_project/project_mysql_view_source_verification.py:37`
fn _rule(value: &Word<'_>, rules: &[&str]) -> bool {
    matches!(value, Word::Node(n) if rules.contains(&n.rule.as_str()))
}

/// `tokens[start:end]` with Python's clamping (bounds are checked before every use).
fn slice(tokens: &[Token], start: i64, end: i64) -> &[Token] {
    let clamp = |x: i64| x.clamp(0, tokens.len() as i64) as usize;
    let (a, b) = (clamp(start), clamp(end));
    if a < b { &tokens[a..b] } else { &[] }
}

const EXPRESSIONS: &[&str] = &[
    "name",
    "star",
    "literal",
    "introduced",
    "unary",
    "binary",
    "group",
    "subquery",
    "cast",
    "call",
    "is_null",
];
const QUERIES: &[&str] = &["select", "union", "query_group"];
const BINARY: &[&str] = &[
    "OR", "AND", "=", "<>", "!=", "<", ">", "<=", ">=", "<=>", "+", "-", "*", "/", "%", "DIV",
    "MOD",
];

struct ViewCheck<'a> {
    view: &'a ViewDefinition,
    limits: &'a ViewLimits,
    tokens: &'a [Token],
    seen: HashSet<*const Node>,
    names: HashMap<*const Node, Vec<String>>,
    references: Vec<(i64, String, String)>,
}

impl ViewCheck<'_> {
    fn reference(&self, node: &Node) -> bool {
        node.rule == "name"
            && slice(self.tokens, node.start, node.end)
                .iter()
                .step_by(2)
                .all(|t| t.kind == "id")
    }

    fn expression(&self, node: &Node) -> bool {
        EXPRESSIONS.contains(&node.rule.as_str())
            && node.rule != "star"
            && (node.rule != "name" || self.reference(node))
    }

    fn name_len(&self, node: &Arc<Node>) -> usize {
        self.names.get(&Arc::as_ptr(node)).map_or(0, Vec::len)
    }

    fn check(&mut self, node: &Arc<Node>, depth: i64) -> Result<(), ViewSourceError> {
        let tokens = self.tokens;
        need(
            depth <= self.limits.depth && self.seen.len() as i128 <= i128::from(self.limits.tokens),
            "MYSQL_VIEW_RESOURCE_LIMIT",
        )?;
        need(
            !self.seen.contains(&Arc::as_ptr(node)),
            "MYSQL_VIEW_NODE_IDENTITY",
        )?;
        self.seen.insert(Arc::as_ptr(node));
        need(
            0 <= node.start && node.start < node.end && node.end <= tokens.len() as i64,
            DERIVATION,
        )?;
        let mut surface: Vec<Word<'_>> = Vec::new();
        let mut position = node.start;
        let mut raw: Vec<Option<&Token>> = Vec::new();
        for child in &node.children {
            need(
                position <= child.start && child.start < child.end && child.end <= node.end,
                "MYSQL_VIEW_COVERAGE",
            )?;
            let part = slice(tokens, position, child.start);
            push_tokens(&mut surface, part);
            raw.extend(part.iter().map(Some));
            self.check(child, depth + 1)?;
            surface.push(Word::Node(child));
            raw.push(None);
            position = child.end;
        }
        let part = slice(tokens, position, node.end);
        push_tokens(&mut surface, part);
        raw.extend(part.iter().map(Some));
        let words = surface;
        let c = &node.children;
        let n = |k: usize| Pat::N(&c[k]);
        match node.rule.as_str() {
            "name" => {
                need(c.is_empty(), DERIVATION)?;
                let names = _names(slice(tokens, node.start, node.end))?;
                self.names.insert(Arc::as_ptr(node), names);
            }
            "star" => {
                need(c.is_empty(), DERIVATION)?;
                let part = slice(tokens, node.start, node.end);
                let k = part.len();
                need(
                    _word(&part[k - 1], "*") && (k == 1 || k >= 3 && _word(&part[k - 2], ".")),
                    DERIVATION,
                )?;
                if k > 1 {
                    _names(&part[..k - 2])?;
                }
            }
            "literal" => need(
                c.is_empty()
                    && words.len() == 1
                    && (["number", "string"].contains(&tokens[node.start as usize].kind.as_str())
                        || words[0].in_(&["NULL", "TRUE", "FALSE"])),
                DERIVATION,
            )?,
            "introduced" => need(
                c.is_empty()
                    && words.len() == 2
                    && words[0].in_(&["_UTF8MB4", "_UTF8MB3", "_UTF8", "_BINARY", "_LATIN1", "N"])
                    && raw[1].is_some_and(|t| t.kind == "string"),
                DERIVATION,
            )?,
            "unary" => need(
                c.len() == 1
                    && self.expression(&c[0])
                    && words.len() == 2
                    && words[0].in_(&["+", "-", "NOT"])
                    && words[1].is_node(&c[0]),
                DERIVATION,
            )?,
            "binary" => {
                need(
                    c.len() == 2 && c.iter().all(|x| self.expression(x)),
                    DERIVATION,
                )?;
                need(
                    words.len() == 3
                        && words[0].is_node(&c[0])
                        && words[2].is_node(&c[1])
                        && words[1].in_(BINARY),
                    DERIVATION,
                )?;
            }
            "is_null" => need(
                c.len() == 1
                    && self.expression(&c[0])
                    && (seq(&words, &[n(0), Pat::T("IS"), Pat::T("NULL")])
                        || seq(&words, &[n(0), Pat::T("IS"), Pat::T("NOT"), Pat::T("NULL")])),
                DERIVATION,
            )?,
            rule @ ("group" | "subquery" | "query_group") => need(
                c.len() == 1
                    && (if rule == "group" {
                        self.expression(&c[0])
                    } else {
                        QUERIES.contains(&c[0].rule.as_str())
                    })
                    && seq(&words, &[Pat::T("("), n(0), Pat::T(")")]),
                DERIVATION,
            )?,
            "cast" => need(
                c.len() == 1
                    && self.expression(&c[0])
                    && (seq(
                        &words,
                        &[
                            Pat::T("CAST"),
                            Pat::T("("),
                            n(0),
                            Pat::T("AS"),
                            Pat::T("SIGNED"),
                            Pat::T(")"),
                        ],
                    ) || seq(
                        &words,
                        &[
                            Pat::T("CAST"),
                            Pat::T("("),
                            n(0),
                            Pat::T("AS"),
                            Pat::T("SIGNED"),
                            Pat::T("INTEGER"),
                            Pat::T(")"),
                        ],
                    )),
                DERIVATION,
            )?,
            "call" => {
                const CALL: &str = "MYSQL_VIEW_UNQUALIFIED_CALL";
                need(c.len() == 1 && c[0].rule == "name", CALL)?;
                need(
                    c[0].end == c[0].start + 1
                        && _word(&tokens[c[0].start as usize], "CURRENT_USER"),
                    CALL,
                )?;
                need(seq(&words, &[n(0), Pat::T("("), Pat::T(")")]), CALL)?;
            }
            rule @ ("projection" | "relation") => {
                need((1..=2).contains(&c.len()), DERIVATION)?;
                need(
                    if rule == "projection" {
                        self.expression(&c[0]) || c[0].rule == "star"
                    } else {
                        self.reference(&c[0])
                    },
                    DERIVATION,
                )?;
                need(
                    seq(&words, &[n(0)])
                        || c.len() == 2
                            && self.reference(&c[1])
                            && self.name_len(&c[1]) == 1
                            && (seq(&words, &[n(0), n(1)])
                                || seq(&words, &[n(0), Pat::T("AS"), n(1)])),
                    DERIVATION,
                )?;
                if rule == "relation" {
                    let path = self
                        .names
                        .get(&Arc::as_ptr(&c[0]))
                        .cloned()
                        .unwrap_or_default();
                    need(path.len() <= 2, DERIVATION)?;
                    let schema = if path.len() == 1 {
                        self.view.key.0.clone()
                    } else {
                        path[0].clone()
                    };
                    self.references
                        .push((node.start, schema, path[path.len() - 1].clone()));
                }
            }
            "derived" => {
                need(
                    c.len() == 2
                        && QUERIES.contains(&c[0].rule.as_str())
                        && self.reference(&c[1])
                        && self.name_len(&c[1]) == 1,
                    DERIVATION,
                )?;
                need(
                    seq(&words, &[Pat::T("("), n(0), Pat::T(")"), n(1)])
                        || seq(
                            &words,
                            &[Pat::T("("), n(0), Pat::T(")"), Pat::T("AS"), n(1)],
                        ),
                    DERIVATION,
                )?;
            }
            "where" => need(
                c.len() == 1 && self.expression(&c[0]) && seq(&words, &[n(0)]),
                DERIVATION,
            )?,
            "select" => {
                need(!words.is_empty() && words[0].is("SELECT"), DERIVATION)?;
                let mut i = 1;
                let mut projections = 0;
                while i < words.len() && _rule(&words[i], &["projection"]) {
                    projections += 1;
                    i += 1;
                    if i < words.len() && words[i].is(",") {
                        i += 1;
                        need(
                            i < words.len() && _rule(&words[i], &["projection"]),
                            DERIVATION,
                        )?;
                    } else {
                        break;
                    }
                }
                need(projections > 0, DERIVATION)?;
                if i < words.len() && words[i].is("FROM") {
                    i += 1;
                    need(
                        i < words.len() && _rule(&words[i], &["relation", "derived"]),
                        DERIVATION,
                    )?;
                    i += 1;
                }
                if i < words.len() && words[i].is("WHERE") {
                    i += 1;
                    need(i < words.len() && _rule(&words[i], &["where"]), DERIVATION)?;
                    i += 1;
                }
                need(i == words.len(), "MYSQL_VIEW_COMPLETE_SELECT")?;
            }
            "union" => need(
                c.len() == 2
                    && c.iter().all(|x| QUERIES.contains(&x.rule.as_str()))
                    && seq(&words, &[n(0), Pat::T("UNION"), Pat::T("ALL"), n(1)]),
                DERIVATION,
            )?,
            "view" => {
                need(
                    Arc::ptr_eq(node, &self.view.tree)
                        && c.len() == 2
                        && self.reference(&c[0])
                        && QUERIES.contains(&c[1].rule.as_str()),
                    DERIVATION,
                )?;
                // Header fields are data tokens; verify their exact positions without
                // treating a quoted keyword/account name as a syntactic keyword.
                need(raw.len() == 16, DERIVATION)?;
                let expected: [(usize, &str); 10] = [
                    (0, "CREATE"),
                    (1, "ALGORITHM"),
                    (2, "="),
                    (4, "DEFINER"),
                    (5, "="),
                    (7, "@"),
                    (9, "SQL"),
                    (10, "SECURITY"),
                    (12, "VIEW"),
                    (14, "AS"),
                ];
                need(
                    expected
                        .iter()
                        .all(|(i, text)| raw[*i].is_some_and(|t| _word(t, text))),
                    DERIVATION,
                )?;
                need(
                    words[3].in_(&["UNDEFINED", "MERGE", "TEMPTABLE"])
                        && words[11].in_(&["DEFINER", "INVOKER"]),
                    DERIVATION,
                )?;
                need(
                    [6, 8].iter().all(|&i| {
                        raw[i].is_some_and(|t| ["id", "word", "string"].contains(&t.kind.as_str()))
                    }),
                    DERIVATION,
                )?;
                need(
                    words[13].is_node(&c[0]) && words[15].is_node(&c[1]),
                    DERIVATION,
                )?;
            }
            _ => return Err(ViewSourceError::new("MYSQL_VIEW_UNKNOWN_PRODUCTION")),
        }
        Ok(())
    }
}

/// py: `_project/project_mysql_view_source_verification.py:41`
///
/// Check the proposed derivation against all bytes; never invoke its parser.
///
/// # Errors
/// The oracle's categories.
pub fn verify_view(
    view: &ViewDefinition,
    limits: &ViewLimits,
) -> Result<Vec<(i64, String, String)>, ViewSourceError> {
    need(
        [&view.key.0, &view.key.1]
            .iter()
            .all(|x| !x.is_empty() && !x.contains('\0')),
        DERIVATION,
    )?;
    need(
        view.charset == "utf8mb4" && view.collation == "utf8mb4_0900_bin",
        "MYSQL_VIEW_LEXICAL_CONTEXT",
    )?;
    need(
        view.sql_mode == "ONLY_FULL_GROUP_BY,STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION"
            && view.quote_show_create == 1,
        "MYSQL_VIEW_LEXICAL_CONTEXT",
    )?;
    let tokens = lex(&view.sql, limits)?;
    let mut state = ViewCheck {
        view,
        limits,
        tokens: &tokens,
        seen: HashSet::new(),
        names: HashMap::new(),
        references: Vec::new(),
    };
    state.check(&view.tree, 0)?;
    need(
        view.tree.rule == "view" && view.tree.start == 0 && view.tree.end == tokens.len() as i64,
        DERIVATION,
    )?;
    let root_name = state
        .names
        .get(&Arc::as_ptr(&view.tree.children[0]))
        .cloned()
        .unwrap_or_default();
    need(
        root_name == [view.key.1.clone()] || root_name == [view.key.0.clone(), view.key.1.clone()],
        "MYSQL_VIEW_OBJECT_IDENTITY",
    )?;
    let mut refs = state.references;
    refs.sort();
    need(
        view.references == refs && refs.len() as i128 <= i128::from(limits.edges),
        "MYSQL_VIEW_DEPENDENCY_COVERAGE",
    )?;
    Ok(refs)
}

/// py: `_project/project_mysql_view_source_verification.py:332`
///
/// `columns` and `context` are the driver rows as read (each column a
/// `(COLUMN_NAME, EXTRA, GENERATION_EXPRESSION)` row); `verify_closure` checks their shape.
#[derive(Debug, Clone)]
pub struct SourceObject {
    pub key: Key,
    pub kind: String,
    pub engine: Option<String>,
    pub columns: Vec<Vec<PyValue>>,
    pub view: Option<Arc<ViewDefinition>>,
    pub context: Vec<PyValue>,
    pub native_definition: String,
}
impl PartialEq for SourceObject {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SourceObject {}
impl std::hash::Hash for SourceObject {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// A driver cell's `str` (None for any other value).
fn text(value: &PyValue) -> Option<&str> {
    match value {
        // shortcut: a str with a lone surrogate counts as no str; drivers decode strictly.
        PyValue::Str(s) => s.as_str(),
        _ => None,
    }
}

/// `c[0]` of a column row whose shape `verify_closure` checked.
fn column_name(column: &[PyValue]) -> &str {
    column.first().and_then(text).unwrap_or_default()
}

/// The prefixes and column labels a FROM item makes visible.
type Frame = Vec<(Vec<Vec<String>>, Vec<String>)>;

struct Columns<'a> {
    view: &'a ViewDefinition,
    by_key: &'a HashMap<Key, &'a SourceObject>,
    tokens: Vec<Token>,
}

impl Columns<'_> {
    fn name(&self, node: &Node) -> Result<Vec<String>, ViewSourceError> {
        _names(slice(&self.tokens, node.start, node.end))
    }

    fn expression(&self, node: &Node, frames: &[&Frame]) -> Result<(), ViewSourceError> {
        if node.rule == "name" {
            let path = self.name(node)?;
            let (last, prefix) = path.split_last().expect("one name at least");
            for frame in frames {
                let candidates = frame
                    .iter()
                    .filter(|(prefixes, _)| path.len() == 1 || prefixes.iter().any(|p| p == prefix))
                    .flat_map(|(_, columns)| columns)
                    .filter(|c| matches(last, c))
                    .count();
                if candidates > 0 {
                    return need(candidates == 1, "MYSQL_VIEW_COLUMN_AMBIGUITY");
                }
            }
            return Err(ViewSourceError::new("MYSQL_VIEW_UNRESOLVED_COLUMN"));
        }
        if ["literal", "introduced", "call"].contains(&node.rule.as_str()) {
            return Ok(());
        }
        if node.rule == "subquery" {
            self.query(&node.children[0], frames)?;
            return Ok(());
        }
        for child in &node.children {
            self.expression(child, frames)?;
        }
        Ok(())
    }

    fn query(&self, node: &Node, outer: &[&Frame]) -> Result<Vec<String>, ViewSourceError> {
        if node.rule == "query_group" {
            return self.query(&node.children[0], outer);
        }
        if node.rule == "union" {
            let left = self.query(&node.children[0], outer)?;
            let right = self.query(&node.children[1], outer)?;
            need(left.len() == right.len(), "MYSQL_VIEW_UNION_WIDTH")?;
            return Ok(left);
        }
        need(node.rule == "select", DERIVATION)?;
        let mut frame: Frame = Vec::new();
        for relation in &node.children {
            if relation.rule == "relation" {
                let parts = self.name(&relation.children[0])?;
                let key: Option<Key> = match parts.as_slice() {
                    [name] => Some((self.view.key.0.clone(), name.clone())),
                    [schema, name] => Some((schema.clone(), name.clone())),
                    _ => None,
                };
                let Some((key, obj)) = key.and_then(|k| self.by_key.get(&k).map(|&o| (k, o)))
                else {
                    return Err(ViewSourceError::new("MYSQL_VIEW_MISSING_DEPENDENCY"));
                };
                let prefixes = if relation.children.len() == 2 {
                    vec![self.name(&relation.children[1])?]
                } else {
                    vec![vec![key.1.clone()], vec![key.0, key.1]]
                };
                let columns = obj.columns.iter().map(|c| column_name(c).to_owned());
                frame.push((prefixes, columns.collect()));
            } else if relation.rule == "derived" {
                let columns = self.query(&relation.children[0], &[])?;
                frame.push((vec![self.name(&relation.children[1])?], columns));
            }
        }
        let mut frames: Vec<&Frame> = vec![&frame];
        frames.extend_from_slice(outer);
        let mut labels = Vec::new();
        for child in &node.children {
            if child.rule == "projection" {
                let expr = &child.children[0];
                if expr.rule == "star" {
                    let part = slice(&self.tokens, expr.start, expr.end);
                    let prefix = if part.len() == 1 {
                        vec![]
                    } else {
                        _names(&part[..part.len() - 2])?
                    };
                    let chosen: Vec<&Vec<String>> = frame
                        .iter()
                        .filter(|(prefixes, _)| prefix.is_empty() || prefixes.contains(&prefix))
                        .map(|(_, cols)| cols)
                        .collect();
                    need(
                        chosen.len() == 1 && child.children.len() == 1,
                        "MYSQL_VIEW_STAR_SCOPE",
                    )?;
                    labels.extend(chosen[0].iter().cloned());
                    continue;
                }
                self.expression(expr, &frames)?;
                if child.children.len() == 2 {
                    labels.push(self.name(&child.children[1])?.swap_remove(0));
                } else {
                    need(expr.rule == "name", "MYSQL_VIEW_OUTPUT_LABEL")?;
                    labels.push(self.name(expr)?.pop().unwrap_or_default());
                }
            } else if child.rule == "where" {
                self.expression(&child.children[0], &frames)?;
            }
        }
        Ok(labels)
    }
}

/// `a == b or a.isascii() and b.isascii() and a.lower() == b.lower()`.
fn matches(a: &str, b: &str) -> bool {
    a == b || a.is_ascii() && b.is_ascii() && a.eq_ignore_ascii_case(b)
}

/// py: `_project/project_mysql_view_source_verification.py:342`
///
/// # Errors
/// The oracle's categories.
pub fn _verify_columns(
    view: &ViewDefinition,
    by_key: &HashMap<Key, &SourceObject>,
) -> Result<(), ViewSourceError> {
    let columns = Columns {
        view,
        by_key,
        tokens: lex(&view.sql, &ViewLimits::default())?,
    };
    let labels = columns.query(&view.tree.children[1], &[])?;
    let declared: Vec<&str> = by_key
        .get(&view.key)
        .map(|obj| obj.columns.iter().map(|c| column_name(c)).collect())
        .unwrap_or_default();
    need(labels == declared, "MYSQL_VIEW_OUTPUT_SCHEMA")
}

/// Each output column of `view` is NULL in a row that an outer JOIN adds for a missing one. MySQL
/// merges the view into the statement and computes such a column there, for that row too, and a
/// constant one once for the statement. A column, a bare literal and an operation that is NULL when
/// a column it reads is are; `CAST(1 AS SIGNED)`, `-(1)` and `(m IS NULL)` are not.
///
/// # Errors
/// `lex`'s, `MYSQL_VIEW_COMPUTED_COLUMN`.
pub fn verify_view_columns(view: &ViewDefinition) -> Result<(), ViewSourceError> {
    let tokens = lex(&view.sql, &ViewLimits::default())?;
    // NULL when every column that it reads is NULL.
    fn strict(tokens: &[Token], node: &Node) -> bool {
        let c = &node.children;
        match node.rule.as_str() {
            "name" => true,
            "unary" | "group" | "cast" => strict(tokens, &c[0]),
            "binary" => {
                let (left, right) = (strict(tokens, &c[0]), strict(tokens, &c[1]));
                let operator = tokens.get(c[0].end as usize).map(|t| upper(&t.value));
                match operator.as_deref() {
                    Some("AND" | "OR") => left && right,
                    Some("<=>") => false,
                    _ => left || right,
                }
            }
            _ => false,
        }
    }
    let mut pending = vec![&view.tree.children[1]];
    while let Some(node) = pending.pop() {
        for child in &node.children {
            match child.rule.as_str() {
                "select" | "union" | "query_group" => pending.push(child),
                "derived" => pending.push(&child.children[0]),
                "projection" => {
                    let expression = &child.children[0];
                    let bare =
                        ["star", "literal", "introduced"].contains(&expression.rule.as_str());
                    need(
                        bare || strict(&tokens, expression),
                        "MYSQL_VIEW_COMPUTED_COLUMN",
                    )?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// A `(viewing key, reference site, read key)` edge.
pub type Edge = (Key, i64, Key);

/// py: `_project/project_mysql_view_source_verification.py:434`
///
/// Pure structural closure only. It cannot create a live metadata-lock receipt.
///
/// # Errors
/// The oracle's categories.
pub fn verify_closure(
    roots: &[Key],
    objects: &[Arc<SourceObject>],
    context: &[PyValue],
    limits: &ViewLimits,
) -> Result<Vec<Edge>, ViewSourceError> {
    need(
        !objects.is_empty() && objects.len() as i128 <= i128::from(limits.objects),
        "MYSQL_VIEW_OBJECT_LIMIT",
    )?;
    let mut by_key: HashMap<Key, &SourceObject> = HashMap::new();
    for item in objects {
        need(
            !by_key.contains_key(&item.key) && same_row(&item.context, context),
            "MYSQL_VIEW_OBJECT_IDENTITY",
        )?;
        need(
            !item.columns.is_empty()
                && item
                    .columns
                    .iter()
                    .all(|c| c.len() == 3 && c.iter().all(|v| text(v).is_some())),
            "MYSQL_VIEW_COLUMN_METADATA",
        )?;
        let folded: HashSet<String> = item
            .columns
            .iter()
            .map(|c| {
                let name = pyvalue::PyStr::from(column_name(c));
                pyvalue::unicode::casefold(&name)
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        need(
            folded.len() == item.columns.len(),
            "MYSQL_VIEW_COLUMN_AMBIGUITY",
        )?;
        by_key.insert(item.key.clone(), item);
    }
    let mut walk = Closure {
        by_key: &by_key,
        limits,
        active: HashSet::new(),
        visited: HashSet::new(),
        order: Vec::new(),
        edges: Vec::new(),
    };
    for root in roots {
        walk.visit(root, 0)?;
    }
    need(
        walk.order.iter().eq(objects.iter().map(|x| &x.key)),
        "MYSQL_VIEW_COMPLETE_OBJECT_INVENTORY",
    )?;
    Ok(walk.edges)
}

/// Python `==` of two driver rows of str/int/None cells.
fn same_row(left: &[PyValue], right: &[PyValue]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(l, r)| same_value(l, r).unwrap_or(false))
}

struct Closure<'a> {
    by_key: &'a HashMap<Key, &'a SourceObject>,
    limits: &'a ViewLimits,
    active: HashSet<Key>,
    visited: HashSet<Key>,
    order: Vec<Key>,
    edges: Vec<Edge>,
}

impl Closure<'_> {
    fn visit(&mut self, key: &Key, depth: i64) -> Result<(), ViewSourceError> {
        need(
            depth <= self.limits.depth && !self.active.contains(key),
            "MYSQL_VIEW_DEPENDENCY_CYCLE",
        )?;
        let Some(&obj) = self.by_key.get(key) else {
            return Err(ViewSourceError::new("MYSQL_VIEW_MISSING_DEPENDENCY"));
        };
        if self.visited.contains(key) {
            return Ok(());
        }
        self.active.insert(key.clone());
        self.order.push(key.clone());
        if obj.kind == "BASE TABLE" {
            need(
                obj.engine.as_deref() == Some("InnoDB") && obj.view.is_none(),
                "MYSQL_SOURCE_ENGINE",
            )?;
            need(
                !obj.columns.iter().any(|c| {
                    upper(c.get(1).and_then(text).unwrap_or_default()).contains("VIRTUAL GENERATED")
                }),
                "MYSQL_SOURCE_READ_TIME_GENERATED",
            )?;
        } else if obj.kind == "VIEW" {
            let view = obj.view.as_ref().filter(|v| v.key == *key);
            need(
                obj.engine.is_none() && view.is_some(),
                "MYSQL_VIEW_OBJECT_IDENTITY",
            )?;
            let view = view.expect("checked");
            for (site, schema, name) in verify_view(view, self.limits)? {
                let read = (schema, name);
                self.edges.push((key.clone(), site, read.clone()));
                need(
                    self.edges.len() as i128 <= i128::from(self.limits.edges),
                    "MYSQL_VIEW_EDGE_LIMIT",
                )?;
                self.visit(&read, depth + 1)?;
            }
            _verify_columns(view, self.by_key)?;
        } else {
            return Err(ViewSourceError::new("MYSQL_SOURCE_KIND"));
        }
        self.active.remove(key);
        self.visited.insert(key.clone());
        Ok(())
    }
}

/// One invocation path: `(path, key, security, effective account, effective roles)`.
pub type SecurityPath = (Vec<i64>, Key, String, String, String);

/// py: `_project/project_mysql_view_source_verification.py:512`
///
/// Effective CURRENT_USER for EVERY invocation path, including repeated views.
///
/// INVOKER inherits its caller, which can itself be a definer. DEFINER changes the account and
/// delegates applicable default-role privileges to the native authorizer. No caller SELECT on a
/// definer's base rows is inferred here.
///
/// # Errors
/// The oracle's categories (call it on a closure `verify_closure` accepted).
pub fn security_paths(
    roots: &[Key],
    objects: &[Arc<SourceObject>],
    account: &str,
    roles: &str,
    limits: &ViewLimits,
) -> Result<Vec<SecurityPath>, ViewSourceError> {
    let by_key: HashMap<&Key, &SourceObject> =
        objects.iter().map(|obj| (&obj.key, &**obj)).collect();
    let mut paths = Vec::new();
    fn visit(
        by_key: &HashMap<&Key, &SourceObject>,
        limits: &ViewLimits,
        paths: &mut Vec<SecurityPath>,
        key: &Key,
        inherited: &str,
        role_basis: &str,
        path: Vec<i64>,
    ) -> Result<(), ViewSourceError> {
        need(
            path.len() as i128 <= i128::from(limits.depth)
                && (paths.len() as i128) < i128::from(limits.edges),
            "MYSQL_VIEW_SECURITY_LIMIT",
        )?;
        // A verified closure holds every key (Python would raise KeyError).
        let Some(obj) = by_key.get(key) else {
            return Err(ViewSourceError::new("MYSQL_VIEW_MISSING_DEPENDENCY"));
        };
        let Some(view) = &obj.view else {
            paths.push((
                path,
                key.clone(),
                "BASE".to_owned(),
                inherited.to_owned(),
                role_basis.to_owned(),
            ));
            return Ok(());
        };
        let tokens = lex(&view.sql, limits)?;
        // A verified view has its 16 header tokens (Python would raise IndexError).
        let (Some(definer), Some(host), Some(security)) =
            (tokens.get(6), tokens.get(8), tokens.get(11))
        else {
            return Err(ViewSourceError::new("MYSQL_VIEW_DERIVATION"));
        };
        let security = upper(&security.value);
        let definer = format!("{}@{}", definer.value, host.value);
        let definer_view = security == "DEFINER";
        let effective = if definer_view {
            definer.as_str()
        } else {
            inherited
        };
        let effective_roles = if definer_view {
            "NATIVE_DEFINER_DEFAULT_ROLES"
        } else {
            role_basis
        };
        paths.push((
            path.clone(),
            key.clone(),
            security.clone(),
            effective.to_owned(),
            effective_roles.to_owned(),
        ));
        for (site, schema, name) in &view.references {
            let mut next = path.clone();
            next.push(*site);
            let read = (schema.clone(), name.clone());
            visit(
                by_key,
                limits,
                paths,
                &read,
                effective,
                effective_roles,
                next,
            )?;
        }
        Ok(())
    }
    for (position, key) in roots.iter().enumerate() {
        visit(
            &by_key,
            limits,
            &mut paths,
            key,
            account,
            roles,
            vec![position as i64],
        )?;
    }
    Ok(paths)
}
