//! Mirror of `pietto._project.project_mysql_view_source_verification` (`src/pietto/_project/project_mysql_view_source_verification.py`, 544 lines; Pietto 191f0eed).
//!
//! Independent native-view derivation/closure checking; no live execution grants.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexSet;
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, same_value};

use crate::_project::project_mysql_view_source::{
    CAST_TYPES, FRAME, Node, TRIM_SIDES, Token, UNITS, ViewDefinition, ViewLimits, ViewSourceError,
    lex, upper,
};

use crate::_project::project_mysql_view_admission::{
    self as admission, Generated, Literals, Spelling,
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

/// `tokens[start:end]` with Python's clamping (bounds are checked before every use).
fn slice(tokens: &[Token], start: i64, end: i64) -> &[Token] {
    let clamp = |x: i64| x.clamp(0, tokens.len() as i64) as usize;
    let (a, b) = (clamp(start), clamp(end));
    if a < b { &tokens[a..b] } else { &[] }
}

/// The words of a production, read from the left. Each `take` says whether it found what it names.
struct Reading<'s, 'a> {
    words: &'s [Word<'a>],
    raw: &'s [Option<&'a Token>],
    at: usize,
}

impl Reading<'_, '_> {
    fn text(&mut self, texts: &[&str]) -> bool {
        let found = self.words.get(self.at).is_some_and(|w| w.in_(texts));
        self.at += usize::from(found);
        found
    }
    /// Takes one of `texts`, if it is there.
    fn maybe(&mut self, texts: &[&str]) -> bool {
        self.text(texts);
        true
    }
    /// Each of `texts`, one behind the other.
    fn all(&mut self, texts: &[&str]) -> bool {
        texts.iter().all(|text| self.text(&[text]))
    }
    fn node(&mut self, is: &dyn Fn(&Node) -> bool) -> bool {
        let found = matches!(self.words.get(self.at), Some(Word::Node(n)) if is(n));
        self.at += usize::from(found);
        found
    }
    fn nodes(&mut self, is: &dyn Fn(&Node) -> bool) -> bool {
        let mut found = self.node(is);
        while found && self.text(&[","]) {
            found = self.node(is);
        }
        found
    }
    /// A token of `kind`: `number`, `string` or `word`.
    fn token(&mut self, kind: &str) -> bool {
        let found = matches!(self.raw.get(self.at), Some(Some(t)) if t.kind == kind);
        self.at += usize::from(found);
        found
    }
    fn end(&self) -> bool {
        self.at == self.words.len()
    }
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
    "is_true",
    "case",
    "in",
    "between",
    "like",
    "exists",
    "tuple",
    "convert",
    "collate",
    "interval",
    "extract",
    "trim",
    "over",
];
const QUERIES: &[&str] = &["select", "union", "query_group", "result", "with"];
const TABLES: &[&str] = &["relation", "derived", "join", "join_group"];
const BINARY: &[&str] = &[
    "XOR", "OR", "AND", "=", "<>", "!=", "<", ">", "<=", ">=", "<=>", "+", "-", "*", "/", "%",
    "DIV", "MOD",
];

struct ViewCheck<'a> {
    view: &'a ViewDefinition,
    limits: &'a ViewLimits,
    tokens: &'a [Token],
    seen: HashSet<*const Node>,
    names: HashMap<*const Node, Vec<String>>,
    references: Vec<(i64, String, String)>,
    /// The common table expressions around the node, and those before it.
    ctes: Vec<String>,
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
        let known = self.ctes.len();
        for child in &node.children {
            need(
                position <= child.start && child.start < child.end && child.end <= node.end,
                "MYSQL_VIEW_COVERAGE",
            )?;
            let part = slice(tokens, position, child.start);
            push_tokens(&mut surface, part);
            raw.extend(part.iter().map(Some));
            // The lexer bounds the parentheses, which MySQL writes around each operation and each JOIN.
            let wraps = ["group", "join_group", "query_group"].contains(&child.rule.as_str());
            self.check(child, depth + i64::from(!wraps))?;
            if child.rule == "cte" {
                let name = child.children.first().map(Arc::as_ptr);
                let name = name.and_then(|name| self.names.get(&name)).cloned();
                self.ctes.extend(name.unwrap_or_default());
            }
            surface.push(Word::Node(child));
            raw.push(None);
            position = child.end;
        }
        self.ctes.truncate(known);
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
            "unit" => need(
                c.is_empty() && words.len() == 1 && words[0].in_(UNITS),
                DERIVATION,
            )?,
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
                    && words[0].in_(&[
                        "_UTF8MB4",
                        "_UTF8MB3",
                        "_UTF8",
                        "_BINARY",
                        "_LATIN1",
                        "N",
                        "DATE",
                        "TIME",
                        "TIMESTAMP",
                    ])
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
            "cast" => {
                let mut w = Reading {
                    words: &words,
                    raw: &raw,
                    at: 0,
                };
                let typed = w.all(&["CAST", "("])
                    && w.node(&|n| self.expression(n))
                    && w.text(&["AS"])
                    && w.text(CAST_TYPES)
                    && (!w.text(&["("])
                        || w.token("number")
                            && (!w.text(&[","]) || w.token("number"))
                            && w.text(&[")"]))
                    && (!w.text(&["CHARSET"]) || w.token("word"))
                    && w.maybe(&["INTEGER"]);
                need(
                    c.len() == 1 && typed && w.text(&[")"]) && w.end(),
                    DERIVATION,
                )?;
            }
            "call" => {
                const CALL: &str = "MYSQL_VIEW_UNQUALIFIED_CALL";
                need(c.first().is_some_and(|name| name.rule == "name"), CALL)?;
                let name = &tokens[c[0].start as usize];
                need(c[0].end == c[0].start + 1 && name.kind == "word", CALL)?;
                need(admission::refused(&name.value).is_none(), CALL)?;
                need(
                    !name.value.eq_ignore_ascii_case("current_user") || c.len() == 1,
                    CALL,
                )?;
                let mut w = Reading {
                    words: &words,
                    raw: &raw,
                    at: 1,
                };
                let mut whole = w.text(&["("]);
                if c.len() > 1 {
                    w.text(&["DISTINCT"]);
                    let unit = |n: &Node| n.rule == "unit" && c[0].end + 1 == n.start;
                    whole &= w.nodes(&|n| self.expression(n) || unit(n))
                        && (!w.text(&["ORDER"])
                            || w.text(&["BY"]) && w.nodes(&|n| n.rule == "order_item"))
                        && (!w.text(&["SEPARATOR"]) || w.token("string"));
                }
                need(whole && w.text(&[")"]) && w.end(), CALL)?;
            }
            "is_true" | "case" | "in" | "between" | "like" | "exists" | "tuple" | "convert"
            | "collate" | "interval" | "extract" | "trim" | "over" | "order_item" | "window"
            | "named_window" | "group_by" | "having" | "join" | "join_group" | "cte" | "with"
            | "result" => {
                let mut w = Reading {
                    words: &words,
                    raw: &raw,
                    at: 0,
                };
                let expression = |n: &Node| self.expression(n);
                let query = |n: &Node| QUERIES.contains(&n.rule.as_str());
                let table = |n: &Node| TABLES.contains(&n.rule.as_str());
                let single = |n: &Node| self.reference(n) && n.end == n.start + 1;
                let rule = |rule: &'static str| move |n: &Node| n.rule == rule;
                let whole = match node.rule.as_str() {
                    "is_true" => {
                        w.node(&expression)
                            && w.text(&["IS"])
                            && w.maybe(&["NOT"])
                            && w.text(&["TRUE", "FALSE"])
                    }
                    "case" => {
                        let mut whole = w.text(&["CASE"]);
                        w.node(&expression);
                        whole &= w.text(&["WHEN"]);
                        while whole {
                            whole = w.node(&expression) && w.text(&["THEN"]) && w.node(&expression);
                            if !w.text(&["WHEN"]) {
                                break;
                            }
                        }
                        whole && (!w.text(&["ELSE"]) || w.node(&expression)) && w.text(&["END"])
                    }
                    "in" => {
                        w.node(&expression)
                            && w.maybe(&["NOT"])
                            && w.all(&["IN", "("])
                            && (w.node(&query) || w.nodes(&expression))
                            && w.text(&[")"])
                    }
                    "between" => {
                        w.node(&expression)
                            && w.maybe(&["NOT"])
                            && w.text(&["BETWEEN"])
                            && w.node(&expression)
                            && w.text(&["AND"])
                            && w.node(&expression)
                    }
                    "like" => {
                        w.node(&expression)
                            && w.maybe(&["NOT"])
                            && w.text(&["LIKE"])
                            && w.node(&expression)
                            && (!w.text(&["ESCAPE"]) || w.node(&expression))
                    }
                    "exists" => w.all(&["EXISTS", "("]) && w.node(&query) && w.text(&[")"]),
                    "tuple" => w.text(&["("]) && w.nodes(&expression) && w.text(&[")"]),
                    "convert" => {
                        w.all(&["CONVERT", "("])
                            && w.node(&expression)
                            && w.text(&["USING"])
                            && w.token("word")
                            && w.text(&[")"])
                    }
                    "collate" => w.node(&expression) && w.text(&["COLLATE"]) && w.token("word"),
                    "interval" => w.text(&["INTERVAL"]) && w.node(&expression) && w.text(UNITS),
                    "extract" => {
                        w.all(&["EXTRACT", "("])
                            && w.text(UNITS)
                            && w.text(&["FROM"])
                            && w.node(&expression)
                            && w.text(&[")"])
                    }
                    "trim" => {
                        w.all(&["TRIM", "("])
                            && w.maybe(TRIM_SIDES)
                            && w.node(&expression)
                            && (!w.text(&["FROM"]) || w.node(&expression))
                            && w.text(&[")"])
                    }
                    "over" => {
                        w.node(&rule("call"))
                            && w.text(&["OVER"])
                            && w.node(&|n| n.rule == "window" || single(n))
                    }
                    "order_item" => w.node(&expression) && w.maybe(&["ASC", "DESC"]),
                    "window" => {
                        let mut whole = w.text(&["("]);
                        w.node(&single);
                        if w.text(&["PARTITION"]) {
                            whole &= w.text(&["BY"]) && w.nodes(&expression);
                        }
                        if w.text(&["ORDER"]) {
                            whole &= w.text(&["BY"]) && w.nodes(&rule("order_item"));
                        }
                        while w.text(FRAME) || w.token("number") {}
                        whole && w.text(&[")"])
                    }
                    "named_window" => w.node(&single) && w.text(&["AS"]) && w.node(&rule("window")),
                    "group_by" => w.nodes(&expression),
                    "having" => w.node(&expression),
                    "join" => {
                        w.node(&table)
                            && w.maybe(&["INNER", "CROSS", "LEFT"])
                            && w.text(&["JOIN"])
                            && w.node(&table)
                            && (!w.text(&["ON"]) || w.node(&expression))
                    }
                    "join_group" => w.text(&["("]) && w.node(&table) && w.text(&[")"]),
                    "cte" => {
                        w.node(&single)
                            && (!w.text(&["("]) || w.nodes(&single) && w.text(&[")"]))
                            && w.all(&["AS", "("])
                            && w.node(&query)
                            && w.text(&[")"])
                    }
                    "with" => w.text(&["WITH"]) && w.nodes(&rule("cte")) && w.node(&query),
                    _ => {
                        let mut whole = w.node(&query);
                        if w.text(&["ORDER"]) {
                            whole &= w.text(&["BY"]) && w.nodes(&rule("order_item"));
                        }
                        if w.text(&["LIMIT"]) {
                            whole &= w.token("number") && (!w.text(&[","]) || w.token("number"));
                        }
                        whole && w.at > 1
                    }
                };
                need(whole && w.end(), DERIVATION)?;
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
                    match &path[..] {
                        [name] if self.ctes.contains(name) => {}
                        [.., name] => {
                            let schema = path[..path.len() - 1].first();
                            let schema = schema.unwrap_or(&self.view.key.0).clone();
                            self.references.push((node.start, schema, name.clone()));
                        }
                        [] => return Err(ViewSourceError::new(DERIVATION)),
                    }
                }
            }
            "derived" => {
                let single = |n: &Node| self.reference(n) && n.end == n.start + 1;
                let mut w = Reading {
                    words: &words,
                    raw: &raw,
                    at: 0,
                };
                let whole = w.text(&["("])
                    && w.node(&|n| QUERIES.contains(&n.rule.as_str()))
                    && w.text(&[")"])
                    && w.maybe(&["AS"])
                    && w.node(&single)
                    && (!w.text(&["("]) || w.nodes(&single) && w.text(&[")"]));
                need(whole && w.end(), DERIVATION)?;
            }
            "where" => need(
                c.len() == 1 && self.expression(&c[0]) && seq(&words, &[n(0)]),
                DERIVATION,
            )?,
            "select" => {
                let mut w = Reading {
                    words: &words,
                    raw: &raw,
                    at: 0,
                };
                let mut whole = w.text(&["SELECT"]);
                w.text(&["DISTINCT"]);
                need(whole && w.nodes(&|n| n.rule == "projection"), DERIVATION)?;
                if w.text(&["FROM"]) {
                    whole &= w.text(&["DUAL"]) || w.node(&|n| TABLES.contains(&n.rule.as_str()));
                }
                if w.text(&["WHERE"]) {
                    whole &= w.node(&|n| n.rule == "where");
                }
                if w.text(&["GROUP"]) {
                    whole &= w.text(&["BY"]) && w.node(&|n| n.rule == "group_by");
                }
                if w.text(&["HAVING"]) {
                    whole &= w.node(&|n| n.rule == "having");
                }
                if w.text(&["WINDOW"]) {
                    whole &= w.nodes(&|n| n.rule == "named_window");
                }
                need(whole, DERIVATION)?;
                need(w.end(), "MYSQL_VIEW_COMPLETE_SELECT")?;
            }
            "union" => need(
                c.len() == 2
                    && c.iter().all(|x| QUERIES.contains(&x.rule.as_str()))
                    && (seq(&words, &[n(0), Pat::T("UNION"), Pat::T("ALL"), n(1)])
                        || seq(&words, &[n(0), Pat::T("UNION"), n(1)])),
                DERIVATION,
            )?,
            "view" => {
                let single = |n: &Node| self.reference(n) && n.end == n.start + 1;
                let mut w = Reading {
                    words: &words,
                    raw: &raw,
                    at: 13,
                };
                let whole = Arc::ptr_eq(node, &self.view.tree)
                    && w.node(&|n| self.reference(n))
                    && (!w.text(&["("]) || w.nodes(&single) && w.text(&[")"]))
                    && w.text(&["AS"])
                    && w.node(&|n| QUERIES.contains(&n.rule.as_str()))
                    && (!w.text(&["WITH"])
                        || w.text(&["CASCADED", "LOCAL"]) && w.all(&["CHECK", "OPTION"]));
                need(whole && w.end(), DERIVATION)?;
                // Header fields are data tokens; verify their exact positions without
                // treating a quoted keyword/account name as a syntactic keyword.
                let expected: [(usize, &str); 9] = [
                    (0, "CREATE"),
                    (1, "ALGORITHM"),
                    (2, "="),
                    (4, "DEFINER"),
                    (5, "="),
                    (7, "@"),
                    (9, "SQL"),
                    (10, "SECURITY"),
                    (12, "VIEW"),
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
        view.charset == "utf8mb4" && view.collation.starts_with("utf8mb4_"),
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
        ctes: Vec::new(),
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
pyvalue::identity_eq!(SourceObject);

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

/// What is known of a value.
#[derive(Debug, Clone, Default)]
struct Value {
    /// This is the table column itself, possibly renamed through plain projections.
    plain: bool,
    /// It need not be NULL in a row that an outer JOIN adds for a missing one: MySQL merges the query
    /// into its reader and computes it there.
    computed: bool,
    /// Two equal ones may differ, as `'a'` and `'A'` in most collations or `0.0` and `-0.0`, or the order
    /// of a sum of them changes it.
    uneven: bool,
    /// Set for a text whose collation is that of the session that reads the view.
    spelling: Option<Generated>,
    /// Evidence for comparison with a generated text, even through a label.
    literals: Option<Literals>,
    /// It holds a subquery, which MySQL may compute once for all rows.
    queried: bool,
}

/// A column that a FROM item or a query gives.
#[derive(Debug, Clone)]
struct Column {
    name: String,
    value: Value,
}

/// A FROM item: the prefixes of its columns, the columns, the relation that it reads, and whether an
/// outer JOIN of the same query may find no row of it.
struct Item {
    prefixes: Vec<Vec<String>>,
    columns: Vec<Column>,
    key: Option<Key>,
    outer: bool,
}
type Frame = Vec<Item>;

struct Columns<'a> {
    view: &'a ViewDefinition,
    english_names: bool,
    by_key: &'a HashMap<Key, &'a SourceObject>,
    /// What is known of the views below.
    below: &'a HashMap<Key, ViewTraits>,
    /// Whether the values of a column are `uneven` by the catalog.
    uneven: &'a dyn Fn(&Key, &str) -> bool,
    tokens: Vec<Token>,
    /// Each column of a relation that the view names.
    named: Vec<(Key, String)>,
    /// The common table expressions in sight.
    ctes: Vec<(String, Vec<Column>, IndexSet<Key>)>,
    /// Views whose rows may change between reads, in the order in which we encounter them.
    reads: IndexSet<Key>,
    /// The output names that the clause may use.
    labels: Vec<Column>,
    /// The first grouping or aggregate that may give another value of equal ones, and whether a grouping
    /// or a PARTITION BY is over such values.
    choice: Option<String>,
    groups: bool,
    /// Whether it compares a text with another spelling of it in the collation of its reader.
    misspelled: bool,
    /// Whether the condition of an outer JOIN holds a subquery.
    asked: bool,
    /// A computed column that the view names behind an outer JOIN of its own.
    astray: Option<String>,
    /// Whether the query is an operand, whose columns need no names.
    operand: bool,
}

impl Columns<'_> {
    fn read(&mut self, key: &Key) -> Result<(), ViewSourceError> {
        need(
            self.reads.insert(key.clone()),
            "MYSQL_SOURCE_VIEW_READ_TWICE",
        )
    }

    fn name(&self, node: &Node) -> Result<Vec<String>, ViewSourceError> {
        _names(slice(&self.tokens, node.start, node.end))
    }

    fn label(&self, node: &Node) -> Result<String, ViewSourceError> {
        self.name(node)?
            .pop()
            .ok_or_else(|| ViewSourceError::new(DERIVATION))
    }

    /// Whether the word before the token `at` is `word`.
    fn holds(&self, from: i64, to: i64, word: &str) -> bool {
        slice(&self.tokens, from, to).iter().any(|t| _word(t, word))
    }

    fn resolve(&mut self, path: &[String], frames: &[&Frame]) -> Result<Column, ViewSourceError> {
        let Some((last, prefix)) = path.split_last() else {
            return Err(ViewSourceError::new(DERIVATION));
        };
        for frame in frames {
            let candidates: Vec<_> = (frame.iter())
                .filter(|item| path.len() == 1 || item.prefixes.iter().any(|p| p == prefix))
                .flat_map(|item| item.columns.iter().map(move |c| (item, c)))
                .filter(|(_, c)| matches(last, &c.name))
                .collect();
            if let [(item, column), more @ ..] = &candidates[..] {
                let named = item
                    .key
                    .iter()
                    .map(|key| (key.clone(), column.name.clone()));
                self.named.extend(named);
                if item.outer && column.value.computed {
                    self.astray.get_or_insert_with(|| column.name.clone());
                }
                need(more.is_empty(), "MYSQL_VIEW_COLUMN_AMBIGUITY")?;
                return Ok(Column::clone(column));
            }
        }
        Err(ViewSourceError::new("MYSQL_VIEW_UNRESOLVED_COLUMN"))
    }

    /// Checks each name in `node`, and tells what is known of its value.
    fn expression(&mut self, node: &Node, frames: &[&Frame]) -> Result<Value, ViewSourceError> {
        if node.rule == "name" {
            let path = self.name(node)?;
            return match self.resolve(&path, frames) {
                Err(unresolved) => {
                    let mut labels = self.labels.iter().filter(|_| path.len() == 1);
                    let label = labels.find(|label| matches(&label.name, &path[0]));
                    label.map(|label| label.value.clone()).ok_or(unresolved)
                }
                found => found.map(|column| column.value),
            };
        }
        if QUERIES.contains(&node.rule.as_str()) {
            let operand = std::mem::replace(&mut self.operand, true);
            let columns = self.query(node, frames)?;
            self.operand = operand;
            return Ok(Value {
                plain: false,
                computed: true,
                uneven: columns.iter().any(|column| column.value.uneven),
                spelling: columns
                    .iter()
                    .find_map(|column| column.value.spelling.clone()),
                literals: columns
                    .iter()
                    .filter_map(|c| c.value.literals)
                    .reduce(Literals::common),
                queried: true,
            });
        }
        let called = admission::called(&self.tokens, node).map(|(name, _)| name);
        let parts = &node.children[usize::from(called.is_some())..];
        // The name of a window stands behind OVER.
        let parts = match (node.rule.as_str(), parts) {
            ("over", [call, window]) if window.rule == "name" => std::slice::from_ref(call),
            ("window", [name, rest @ ..])
                if name.rule == "name" && name.start == node.start + 1 =>
            {
                rest
            }
            _ => parts,
        };
        let mut values = Vec::new();
        for part in parts {
            values.push(self.expression(part, frames)?);
        }
        let spelling = self.spelling(node, parts, &values, called.as_deref());
        let literals = self.literals(node, parts, &values, called.as_deref());
        let first = values.first().cloned().unwrap_or(Value {
            computed: true,
            ..Value::default()
        });
        let uneven = |values: &[Value]| values.iter().any(|value| value.uneven);
        let null = values.iter().any(|value| !value.computed);
        let word = |at: i64| self.tokens.get(at as usize).map(|t| upper(&t.value));
        let word = |at: i64| word(at).unwrap_or_default();
        let made = !admission::by_bytes(&self.view.collation);
        let (computed, uneven) = match node.rule.as_str() {
            "literal" => match &self.tokens[node.start as usize] {
                t if t.kind == "string" => (true, made),
                t => (true, t.kind == "number" && t.value.contains(['e', 'E'])),
            },
            "introduced" => {
                let dated = ["DATE", "TIME", "TIMESTAMP"].contains(&word(node.start).as_str());
                (true, !dated)
            }
            "unary" => (first.computed, first.uneven && word(node.start) != "NOT"),
            "group" | "subquery" | "order_item" => (first.computed, first.uneven),
            "cast" => {
                let to = |kind| self.holds(node.children[0].end, node.end, kind);
                let double = to("DOUBLE") || to("FLOAT") || to("JSON");
                let text = to("CHAR");
                // MySQL writes the character set into the view and so reads the text in its default
                // collation. The catalog names the one of the session that made the view, and one that
                // compares bytes would let two texts pass for different ones that MySQL takes for one.
                // server fault: collation-of-a-cast-in-a-view
                self.misspelled |= text && !made && word(node.end) != "COLLATE";
                (first.computed, double || text)
            }
            // Its text has the default collation of the character set.
            "convert" => (first.computed, true),
            "collate" => {
                let collation = self.tokens.get(node.end as usize - 1);
                let even = collation.is_some_and(|t| admission::by_bytes(&t.value));
                (first.computed, !even)
            }
            "extract" | "between" => (first.computed, false),
            "in" => (
                first.computed || QUERIES.contains(&node.children[1].rule.as_str()),
                false,
            ),
            "like" => (!null, false),
            "trim" => (!null, uneven(&values)),
            "case" => {
                let shown = |(part, _): &(&Arc<Node>, &Value)| {
                    ["THEN", "ELSE"].contains(&word(part.start - 1).as_str())
                };
                let mut shown = parts.iter().zip(&values).filter(shown);
                (true, shown.any(|(_, value)| value.uneven))
            }
            "call" => {
                let name = called.unwrap_or_default();
                let nulls: Vec<bool> = values.iter().map(|value| !value.computed).collect();
                // The condition of an IF is no value of it.
                let shown = usize::from(name.eq_ignore_ascii_case("if")).min(values.len());
                let uneven = uneven(&values[shown..]);
                if admission::follows_order(&name, !uneven) {
                    self.choice.get_or_insert_with(|| format!("{name}()"));
                }
                (
                    admission::gives_value(&name, &nulls),
                    admission::is_uneven(&name, uneven),
                )
            }
            "binary" => match word(node.children[0].end).as_str() {
                "AND" | "OR" | "XOR" => (values.iter().any(|value| value.computed), false),
                "<=>" => (true, false),
                "+" | "-" | "*" | "/" | "%" | "DIV" | "MOD" => (!null, uneven(&values)),
                _ => (!null, false),
            },
            "window" => {
                let keys = parts.iter().zip(&values);
                for (_, key) in keys.filter(|(part, _)| part.rule != "order_item") {
                    self.groups |= key.uneven;
                    self.compared(key.spelling.clone());
                }
                (true, false)
            }
            "over" => (true, first.uneven),
            "tuple" => (true, uneven(&values)),
            _ => (true, false),
        };
        Ok(Value {
            plain: false,
            computed,
            uneven,
            spelling,
            literals,
            queried: values.iter().any(|value| value.queried),
        })
    }

    /// Only a comparison with generated text may depend on the reading session.
    fn blend<'n>(values: impl Iterator<Item = &'n Value>) -> Option<Generated> {
        let mut found = None::<Generated>;
        let mut other = false;
        let mut literals = None::<Literals>;
        for value in values {
            if let Some(own) = &value.spelling {
                found = Some(match found {
                    None => own.clone(),
                    Some(previous) => previous.common(own),
                });
            } else {
                other = true;
                if let Some(text) = value.literals {
                    literals = Some(literals.map_or(text, |old| old.common(text)));
                }
            }
        }
        let mut of = found?;
        if let Some(text) = literals {
            of = text.beside(of);
        }
        if other && matches!(of.form, Spelling::Fixed(_) | Spelling::Numerals) {
            // A compatible spelling alone says nothing about the width of an alternative.
            of.form = Spelling::Digits;
        }
        Some(of)
    }

    /// Only literal integer bounds can select a known part of an ASCII text.
    /// SUBSTRING counts from one, or from the end for a negative position.
    fn cut<'a>(&self, name: &str, bounds: &[Arc<Node>], text: &'a str) -> Option<&'a str> {
        if !text.is_ascii() {
            return None;
        }
        let integer = |part: &Node| {
            let (sign, n) = match slice(&self.tokens, part.start, part.end) {
                [n] => (1, n),
                [minus, n] if _word(minus, "-") => (-1, n),
                // MySQL writes a negative literal as e.g. -(8) in a saved view.
                [minus, open, n, close]
                    if _word(minus, "-") && _word(open, "(") && _word(close, ")") =>
                {
                    (-1, n)
                }
                _ => return None,
            };
            (n.kind == "number").then_some(())?;
            Some(sign * n.value.parse::<i32>().ok()?)
        };
        let (start, count) = match bounds {
            [length] if name.eq_ignore_ascii_case("left") => (1, Some(length)),
            [position, rest @ ..]
                if rest.len() <= 1
                    && (name.eq_ignore_ascii_case("substr")
                        || name.eq_ignore_ascii_case("substring")) =>
            {
                (integer(position)?, rest.first())
            }
            _ => return None,
        };
        let offset = if start > 0 {
            start as usize - 1
        } else {
            text.len()
                .checked_add_signed(start as isize)
                .unwrap_or(text.len())
        };
        // Zero or a position past either end produces an empty string.
        let tail = text.get(offset..).unwrap_or("");
        let length = match count {
            Some(length) => integer(length)?.max(0) as usize,
            None => tail.len(),
        };
        tail.get(..length.min(tail.len()))
    }

    /// Collect literal operands as the expression is checked. A constant cut
    /// can discard a differently spelled suffix or expose an interior space.
    fn literals(
        &self,
        node: &Node,
        parts: &[Arc<Node>],
        values: &[Value],
        called: Option<&str>,
    ) -> Option<Literals> {
        if let Some(name) = called
            && let [first, bounds @ ..] = parts
            && let Some(text) = self.literal(first)
            && let Some(kept) = self.cut(name, bounds, text)
        {
            return Some(Literals::text(kept, true));
        }
        // Some strings, such as a GROUP_CONCAT separator, are outside the children.
        let mut at = node.start;
        let mut found = values
            .iter()
            .filter_map(|value| value.literals)
            .reduce(Literals::common);
        for child in parts.iter().map(Some).chain([None]) {
            let until = child.map_or(node.end, |part| part.start);
            for token in slice(&self.tokens, at, until)
                .iter()
                .filter(|t| t.kind == "string")
            {
                let text = Literals::text(&token.value, false);
                found = Some(found.map_or(text, |current| current.common(text)));
            }
            if let Some(part) = child {
                at = part.end;
            }
        }
        let proof = found?;
        match called.or((node.rule == "trim").then_some("trim")) {
            Some(name) => Some(proof.through(name)),
            None => Some(proof),
        }
    }

    fn literal(&self, part: &Node) -> Option<&str> {
        match slice(&self.tokens, part.start, part.end) {
            [text] if text.kind == "string" => Some(&text.value),
            _ => None,
        }
    }

    /// The parser consumes GROUP_CONCAT's optional SEPARATOR outside the arguments.
    fn separator(&self, node: &Node) -> Option<&str> {
        match slice(&self.tokens, node.end - 3, node.end) {
            [word, text, _] if _word(word, "SEPARATOR") && text.kind == "string" => {
                Some(&text.value)
            }
            _ => None,
        }
    }

    /// Joining two names can put an uppercase letter in the middle of a word.
    /// A literal separator must survive even when CONCAT_WS omits NULL inputs.
    fn separates(&self, node: &Node, name: &str, parts: &[Arc<Node>]) -> bool {
        let delimiter_text =
            |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii() && !b.is_ascii_alphabetic());
        let delimiter = |part: &Node| self.literal(part).is_some_and(delimiter_text);
        if name.eq_ignore_ascii_case("concat_ws") {
            return parts.first().is_some_and(|part| delimiter(part));
        }
        if name.eq_ignore_ascii_case("group_concat") {
            if self
                .separator(node)
                .is_some_and(|text| !delimiter_text(text))
            {
                return false;
            }
        } else if !name.eq_ignore_ascii_case("concat") {
            return false;
        }
        let mut name_before = false;
        for part in parts.iter().take_while(|part| part.rule != "order_item") {
            if delimiter(part) {
                name_before = false;
            } else if self.literal(part) != Some("") {
                if name_before {
                    return false;
                }
                name_before = true;
            }
        }
        true
    }

    /// Equality may ignore the positions of punctuation. Ordering may not.
    fn ordered(&self, parts: &[Arc<Node>], values: &[Value]) -> Option<Generated> {
        let of = values.iter().find_map(|value| value.spelling.as_ref())?;
        if matches!(of.form, Spelling::Fixed(_) | Spelling::Numerals)
            && parts
                .iter()
                .zip(values)
                .all(|(part, value)| match &value.spelling {
                    Some(other) => other == of,
                    None => self.literal(part).is_some_and(|text| of.form.orders(text)),
                })
        {
            Some(of.clone())
        } else {
            Some(Generated::MIXED)
        }
    }

    /// The spelling of `node` over the `values` of its `parts`, where it compares none of them.
    fn spelling(
        &mut self,
        node: &Node,
        parts: &[Arc<Node>],
        values: &[Value],
        called: Option<&str>,
    ) -> Option<Generated> {
        let behind = |part: &Node, words: &[&str]| {
            let before = self.tokens.get(part.start as usize - 1);
            before.is_some_and(|t| words.iter().any(|word| _word(t, word)))
        };
        let all = || parts.iter().zip(values);
        let (compared, given) = match node.rule.as_str() {
            "group" | "subquery" | "over" => (None, values[0].spelling.clone()),
            "order_item" => (self.ordered(parts, values), None),
            "in" => (Self::blend(values.iter()), None),
            "between" => (self.ordered(parts, values), None),
            "like" => {
                let prefix = parts.len() == 2 && parts.get(1).is_some_and(|pattern| {
                    matches!(slice(&self.tokens,pattern.start,pattern.end),[t] if t.kind == "string"
                        && !t.value.trim_end_matches('%').contains(['%', '_', '\\']))
                });
                (
                    Self::blend(values.iter()).map(|of| if prefix { of } else { Generated::MIXED }),
                    None,
                )
            }
            "binary" => {
                let operator = self.tokens.get(node.children[0].end as usize);
                let compares = operator
                    .is_some_and(|t| t.kind == "symbol" && t.value.contains(['=', '<', '>']));
                let orders =
                    operator.is_some_and(|t| matches!(t.value.as_str(), "<" | "<=" | ">" | ">="));
                let compared = if orders {
                    self.ordered(parts, values)
                } else {
                    Self::blend(values.iter().filter(|_| compares))
                };
                (compared, None)
            }
            "tuple" => (None, Self::blend(values.iter()).map(|_| Generated::MIXED)),
            "case" => {
                let simple = !behind(&parts[0], &["WHEN"]);
                let tested = all().filter(|(part, _)| simple && !behind(part, &["THEN", "ELSE"]));
                let given = all().filter(|(part, _)| behind(part, &["THEN", "ELSE"]));
                (
                    Self::blend(tested.map(|(_, v)| v)),
                    Self::blend(given.map(|(_, v)| v)),
                )
            }
            "trim" => (
                None,
                Self::blend(values.iter()).and_then(|of| admission::transformed("trim", of)),
            ),
            "call" => {
                let name = called.unwrap_or_default();
                let format = parts.get(1).and_then(|part| self.literal(part));
                let of = Self::blend(
                    values
                        .iter()
                        .skip(usize::from(name.eq_ignore_ascii_case("if"))),
                );
                let ordered = ["max", "min"]
                    .iter()
                    .any(|own| name.eq_ignore_ascii_case(own));
                let given = admission::generated(name, parts.len(), format, self.english_names)
                    .or_else(|| {
                        let mut of = of.clone()?;
                        if let [first, bounds @ ..] = parts
                            && let Some(source) = values.first().and_then(|v| v.spelling.as_ref())
                            && let [_, _, pattern] = first.children.as_slice()
                            && let Some((producer, true)) = admission::called(&self.tokens, first)
                            && let Some(format) = self.literal(pattern)
                            && let Some((layout, spelling)) =
                                admission::cut_layout(&producer, format, &source.form)
                            && let Some(kept) = self.cut(name, bounds, layout)
                        {
                            return Some(Generated::plain(spelling).with_text(kept));
                        }
                        let group = name.eq_ignore_ascii_case("group_concat");
                        if group && let Some(text) = self.separator(node) {
                            if !of.form.fits(text) {
                                return Some(Generated::MIXED);
                            }
                            of = of.with_text(text);
                        }
                        if of.form == Spelling::Title && self.separates(node, name, parts) {
                            return Some(if group { of.cut() } else { of });
                        }
                        admission::transformed(name, of)
                    });
                (
                    if ordered || admission::compares(name) {
                        of.map(|_| Generated::MIXED)
                    } else {
                        of.filter(|_| {
                            parts
                                .first()
                                .is_some_and(|first| behind(first, &["DISTINCT"]))
                        })
                    },
                    given,
                )
            }
            _ => (None, None),
        };
        self.compared(compared);
        given
    }

    /// Notes that the view compares, sorts or groups texts of the spelling `of`: where one is spelled
    /// otherwise, the collation of the reader decides what is equal.
    fn compared(&mut self, of: Option<Generated>) {
        self.misspelled |= of.is_some_and(|of| of.depends_on_reader(&self.view.collation));
    }

    /// Notes a grouping over `keys`, which `word` names.
    fn grouped(&mut self, word: &str, keys: impl Iterator<Item = Value>) {
        for value in keys {
            self.compared(value.spelling);
            if value.uneven {
                self.groups = true;
                self.choice.get_or_insert_with(|| word.to_owned());
            }
        }
    }

    /// Adds the items of the FROM clause `node` to `frame`. The condition of a JOIN stands before the rows
    /// that it leaves without a partner, but behind those of the JOINs inside its operands.
    fn tables(
        &mut self,
        node: &Node,
        frame: &mut Frame,
        around: &[&Frame],
    ) -> Result<(), ViewSourceError> {
        let c = &node.children;
        match node.rule.as_str() {
            "relation" => {
                let parts = self.name(&c[0])?;
                let alias = c.get(1).map(|alias| self.name(alias)).transpose()?;
                let cte = match &parts[..] {
                    [name] => self.ctes.iter().rev().find(|(known, ..)| known == name),
                    _ => None,
                };
                if let Some((name, columns, reads)) = cte {
                    let reads = reads.clone();
                    frame.push(Item {
                        prefixes: vec![alias.unwrap_or_else(|| vec![name.clone()])],
                        columns: columns.clone(),
                        key: None,
                        outer: false,
                    });
                    for key in &reads {
                        self.read(key)?;
                    }
                    return Ok(());
                }
                let key = match parts.as_slice() {
                    [name] => Some((self.view.key.0.clone(), name.clone())),
                    [schema, name] => Some((schema.clone(), name.clone())),
                    _ => None,
                };
                let Some((key, object)) = key.and_then(|k| self.by_key.get(&k).map(|&o| (k, o)))
                else {
                    return Err(ViewSourceError::new("MYSQL_VIEW_MISSING_DEPENDENCY"));
                };
                let below = self.below.get(&key);
                if let Some(view) = below {
                    for key in &view.choices {
                        self.read(key)?;
                    }
                }
                let columns = (object.columns.iter().map(|c| column_name(c))).map(|name| Column {
                    name: name.to_owned(),
                    value: Value {
                        plain: below.is_none_or(|v| v.plain.contains(name)),
                        computed: below.is_some_and(|below| below.computed.contains(name)),
                        uneven: (self.uneven)(&key, name),
                        literals: below.and_then(|view| view.literals.get(name).copied()),
                        spelling: below.and_then(|below| below.spellings.get(name).cloned()),
                        queried: below.is_some_and(|below| below.queried.contains(name)),
                    },
                });
                frame.push(Item {
                    prefixes: alias.map_or_else(
                        || vec![vec![key.1.clone()], vec![key.0.clone(), key.1.clone()]],
                        |alias| vec![alias],
                    ),
                    columns: columns.collect(),
                    key: Some(key),
                    outer: false,
                });
            }
            "derived" => {
                let operand = std::mem::take(&mut self.operand);
                let columns = self.query(&c[0], &[])?;
                self.operand = operand;
                let columns = self.renamed(columns, &c[2..])?;
                frame.push(Item {
                    prefixes: vec![self.name(&c[1])?],
                    columns,
                    key: None,
                    outer: false,
                });
            }
            _ => {
                self.tables(&c[0], frame, around)?;
                let Some(right) = c.get(1) else {
                    return Ok(());
                };
                let kept = frame.len();
                self.tables(right, frame, around)?;
                let mut queried = false;
                if let Some(condition) = c.get(2) {
                    let mut frames: Vec<&Frame> = vec![&*frame];
                    frames.extend_from_slice(around);
                    queried = self.expression(condition, &frames)?.queried;
                }
                if self.holds(c[0].end, right.start, "LEFT") {
                    frame[kept..].iter_mut().for_each(|item| item.outer = true);
                    self.asked |= queried;
                }
            }
        }
        Ok(())
    }

    /// `columns` under the names of a column list, if there is one.
    fn renamed(
        &self,
        mut columns: Vec<Column>,
        names: &[Arc<Node>],
    ) -> Result<Vec<Column>, ViewSourceError> {
        if !names.is_empty() {
            need(names.len() == columns.len(), "MYSQL_VIEW_OUTPUT_SCHEMA")?;
            for (column, name) in columns.iter_mut().zip(names) {
                column.name = self.label(name)?;
            }
        }
        Ok(columns)
    }

    fn query(&mut self, node: &Node, outer: &[&Frame]) -> Result<Vec<Column>, ViewSourceError> {
        let labels = std::mem::take(&mut self.labels);
        let known = self.ctes.len();
        let columns = self.body(node, outer).map(|(columns, _)| columns);
        self.ctes.truncate(known);
        self.labels = labels;
        columns
    }

    /// The columns of a query, and the FROM items that its ORDER BY may name.
    fn body(
        &mut self,
        node: &Node,
        outer: &[&Frame],
    ) -> Result<(Vec<Column>, Frame), ViewSourceError> {
        let c = &node.children;
        match node.rule.as_str() {
            "query_group" => Ok((self.query(&c[0], outer)?, Vec::new())),
            "union" => {
                let left = self.query(&c[0], outer)?;
                let right = self.query(&c[1], outer)?;
                need(left.len() == right.len(), "MYSQL_VIEW_UNION_WIDTH")?;
                let mut left = left;
                for (left, right) in left.iter_mut().zip(&right) {
                    left.value.uneven |= right.value.uneven;
                    left.value.literals = [left.value.literals, right.value.literals]
                        .into_iter()
                        .flatten()
                        .reduce(Literals::common);
                    left.value.spelling = match (&left.value.spelling, &right.value.spelling) {
                        (None, None) => None,
                        (Some(a), Some(b)) => Some(a.common(b)),
                        _ => Some(Generated::MIXED),
                    };
                }
                if !self.holds(c[0].end, c[1].start, "ALL") {
                    self.grouped("UNION", left.iter().map(|column| column.value.clone()));
                }
                Ok((stored(left), Vec::new()))
            }
            "with" => {
                let (body, ctes) = c
                    .split_last()
                    .ok_or_else(|| ViewSourceError::new(DERIVATION))?;
                for cte in ctes {
                    let (query, names) = (cte.children.split_last())
                        .ok_or_else(|| ViewSourceError::new(DERIVATION))?;
                    // A merged CTE reads its sources for each use. A stored one reads them once.
                    let mut reads = IndexSet::new();
                    let merged = self.merges(query);
                    if merged {
                        std::mem::swap(&mut reads, &mut self.reads);
                    }
                    let columns = self.query(query, outer)?;
                    if merged {
                        std::mem::swap(&mut reads, &mut self.reads);
                    }
                    let columns = self.renamed(columns, &names[1..])?;
                    self.ctes.push((self.label(&names[0])?, columns, reads));
                }
                Ok((self.query(body, outer)?, Vec::new()))
            }
            "result" => {
                let (columns, frame) = self.body(&c[0], outer)?;
                let mut frames = vec![&frame];
                frames.extend_from_slice(outer);
                self.labels.clone_from(&columns);
                for item in &c[1..] {
                    self.expression(item, &frames)?;
                }
                let limited = self.holds(c[c.len() - 1].end, node.end, "LIMIT");
                Ok((if limited { stored(columns) } else { columns }, frame))
            }
            _ => self.select(node, outer),
        }
    }

    fn select(
        &mut self,
        node: &Node,
        outer: &[&Frame],
    ) -> Result<(Vec<Column>, Frame), ViewSourceError> {
        need(node.rule == "select", DERIVATION)?;
        let mut frame = Frame::new();
        for child in &node.children {
            if TABLES.contains(&child.rule.as_str()) {
                self.tables(child, &mut frame, outer)?;
            }
        }
        let mut frames: Vec<&Frame> = vec![&frame];
        frames.extend_from_slice(outer);
        let mut columns = Vec::new();
        for child in node
            .children
            .iter()
            .filter(|child| child.rule == "projection")
        {
            let expr = &child.children[0];
            if expr.rule == "star" {
                let part = slice(&self.tokens, expr.start, expr.end);
                let prefix = if part.len() == 1 {
                    vec![]
                } else {
                    _names(&part[..part.len() - 2])?
                };
                let chosen: Vec<_> = (frame.iter())
                    .filter(|item| prefix.is_empty() || item.prefixes.contains(&prefix))
                    .collect();
                need(
                    chosen.len() == 1 && child.children.len() == 1,
                    "MYSQL_VIEW_STAR_SCOPE",
                )?;
                if let Some(key) = &chosen[0].key {
                    let names = chosen[0].columns.iter().map(|c| c.name.clone());
                    self.named.extend(names.map(|name| (key.clone(), name)));
                }
                columns.extend(chosen[0].columns.iter().cloned());
                continue;
            }
            // MySQL takes a literal too for the row that is missing, where a JOIN compares it or it is a
            // `DATE'2024-01-01'`.
            let mut value = self.expression(expr, &frames)?;
            value.computed &= !self.is_null(expr);
            let name = match child.children.get(1) {
                Some(alias) => self.label(alias)?,
                None if self.operand && expr.rule != "name" => String::new(),
                None => {
                    need(expr.rule == "name", "MYSQL_VIEW_OUTPUT_LABEL")?;
                    self.label(expr)?
                }
            };
            columns.push(Column { name, value });
        }
        if self.is_distinct(node) {
            self.grouped(
                "DISTINCT",
                columns.iter().map(|column| column.value.clone()),
            );
        }
        self.labels.clone_from(&columns);
        for child in &node.children {
            let parts = match child.rule.as_str() {
                "where" => {
                    // A WHERE names no output.
                    let labels = std::mem::take(&mut self.labels);
                    self.expression(&child.children[0], &frames)?;
                    self.labels = labels;
                    continue;
                }
                "group_by" | "having" => &child.children[..],
                "named_window" => &child.children[1..],
                _ => continue,
            };
            let mut keys = Vec::new();
            for part in parts {
                keys.push(self.expression(part, &frames)?);
            }
            if child.rule == "group_by" {
                self.grouped("GROUP BY", keys.into_iter());
            }
        }
        let merged = !self.stores(node);
        Ok((if merged { columns } else { stored(columns) }, frame))
    }

    /// Whether MySQL stores the rows of the SELECT `node` and merges it into no reader. It drops a HAVING
    /// that is always true and a named window that nothing uses, so neither of them tells.
    fn stores(&self, node: &Node) -> bool {
        let of = |rules: &[&str]| {
            node.children
                .iter()
                .any(|c| rules.contains(&c.rule.as_str()))
        };
        of(&["group_by"])
            || !of(TABLES)
            || self.is_distinct(node)
            || (node.children.iter().filter(|c| c.rule == "projection")).any(|c| self.gathers(c))
    }

    fn merges(&self, node: &Node) -> bool {
        match node.rule.as_str() {
            "select" => !self.stores(node),
            "union" => false,
            "result" => {
                !self.holds(
                    node.children.last().map_or(node.start, |n| n.end),
                    node.end,
                    "LIMIT",
                ) && self.merges(&node.children[0])
            }
            _ => node.children.last().is_some_and(|child| self.merges(child)),
        }
    }

    fn is_distinct(&self, node: &Node) -> bool {
        self.holds(node.start + 1, node.start + 2, "DISTINCT")
    }

    fn is_null(&self, node: &Node) -> bool {
        node.rule == "literal" && self.holds(node.start, node.end, "NULL")
    }

    /// Whether `node`, an output, holds an aggregate or a window function of its own query. A subquery
    /// there does not tell: MySQL merges a query whose subqueries need no value of it.
    fn gathers(&self, node: &Node) -> bool {
        let aggregate = admission::called(&self.tokens, node)
            .is_some_and(|(name, own)| own && admission::is_aggregate(&name));
        !QUERIES.contains(&node.rule.as_str())
            && (aggregate || node.rule == "over" || node.children.iter().any(|c| self.gathers(c)))
    }
}

/// `columns` as MySQL reads them from the rows that it stored.
fn stored(mut columns: Vec<Column>) -> Vec<Column> {
    for column in &mut columns {
        column.value.computed = false;
        column.value.queried = false;
    }
    columns
}

/// What a statement that reads a view has to know of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewTraits {
    /// Only a plain projection down to a table can rely on the catalog's nullability.
    pub plain: BTreeSet<String>,
    /// A semijoin can lose rows from a UNION DISTINCT stored on disk.
    pub distinct_union: bool,
    /// A membership test or an alternative that may look up a NULL.
    pub null_lookup: bool,
    /// Each choosing view, including one reached through other views.
    pub choices: IndexSet<Key>,
    /// The columns that MySQL may compute for a row that an outer JOIN adds for a missing one.
    pub computed: BTreeSet<String>,
    /// The columns that hold a subquery, which MySQL may compute once for all rows.
    pub queried: BTreeSet<String>,
    /// The columns whose text has the collation of the session that reads them.
    pub spellings: HashMap<String, Generated>,
    literals: HashMap<String, Literals>,
    /// The word or the function by which another read of the view may find other rows.
    pub choice: Option<String>,
    /// The function by which another transaction finds other values.
    pub clock: Option<String>,
    /// Whether MySQL may move a condition of the reader below a grouping, where equal keys differ.
    pub groups: bool,
    /// Whether it, or a view below, has an EXISTS or an IN over a query, a JOIN, and a condition.
    pub tests: bool,
    pub joins: bool,
    pub conditions: bool,
    /// Whether the condition of an outer JOIN in it, or in a view below, holds a subquery.
    pub asked: bool,
}

/// `a == b or a.isascii() and b.isascii() and a.lower() == b.lower()`.
fn matches(a: &str, b: &str) -> bool {
    a == b || a.is_ascii() && b.is_ascii() && a.eq_ignore_ascii_case(b)
}

/// py: `_project/project_mysql_view_source_verification.py:342`
///
/// Each column of a relation that `view` names.
///
/// # Errors
/// The oracle's categories.
pub fn _verify_columns(
    view: &ViewDefinition,
    by_key: &HashMap<Key, &SourceObject>,
) -> Result<Vec<(Key, String)>, ViewSourceError> {
    Ok(
        read_columns(view, by_key, &HashMap::new(), &|_, _| false, false)?
            .0
            .named,
    )
}

fn read_columns<'a>(
    view: &'a ViewDefinition,
    by_key: &'a HashMap<Key, &'a SourceObject>,
    below: &'a HashMap<Key, ViewTraits>,
    uneven: &'a dyn Fn(&Key, &str) -> bool,
    english_names: bool,
) -> Result<(Columns<'a>, Vec<Column>), ViewSourceError> {
    let mut columns = Columns {
        view,
        english_names,
        by_key,
        below,
        uneven,
        tokens: lex(&view.sql, &ViewLimits::default())?,
        named: Vec::new(),
        reads: IndexSet::new(),
        ctes: Vec::new(),
        labels: Vec::new(),
        choice: None,
        groups: false,
        misspelled: false,
        asked: false,
        astray: None,
        operand: false,
    };
    let [_, names @ .., query] = &view.tree.children[..] else {
        return Err(ViewSourceError::new(DERIVATION));
    };
    let outputs = columns.query(query, &[])?;
    let outputs = columns.renamed(outputs, names)?;
    let declared: Vec<&str> = by_key
        .get(&view.key)
        .map(|obj| obj.columns.iter().map(|c| column_name(c)).collect())
        .unwrap_or_default();
    need(
        outputs.iter().map(|c| c.name.as_str()).eq(declared),
        "MYSQL_VIEW_OUTPUT_SCHEMA",
    )?;
    Ok((columns, outputs))
}

/// The traits of each view among `objects`, a closure that [`verify_closure`] accepted. `uneven` says
/// whether two equal values of a column may differ, as `'a'` and `'A'` in most collations or `0.0` and
/// `-0.0`, or whether the order of a sum of them changes it.
///
/// # Errors
/// `MYSQL_VIEW_COMPUTED_COLUMN` for a view that names a computed column behind an outer JOIN of its
/// own, with its key; `_verify_columns`'.
pub fn view_traits(
    objects: &[Arc<SourceObject>],
    uneven: &dyn Fn(&Key, &str) -> bool,
    english_names: bool,
) -> Result<HashMap<Key, ViewTraits>, (Key, ViewSourceError)> {
    let by_key: HashMap<Key, &SourceObject> =
        objects.iter().map(|o| (o.key.clone(), &**o)).collect();
    let mut found: HashMap<Key, ViewTraits> = HashMap::new();
    let mut left: Vec<&ViewDefinition> = objects
        .iter()
        .filter_map(|object| object.view.as_deref())
        .collect();
    // No cycle: each round finds the views that read none of those that are left.
    while !left.is_empty() {
        let waits = |view: &&ViewDefinition| {
            (view.references.iter()).any(|(_, schema, name)| {
                left.iter().any(|v| (&v.key.0, &v.key.1) == (schema, name))
            })
        };
        let (later, now): (Vec<_>, Vec<_>) = left.iter().copied().partition(waits);
        if now.is_empty() {
            let view = left[0].key.clone();
            return Err((view, ViewSourceError::new("MYSQL_VIEW_DEPENDENCY_CYCLE")));
        }
        for view in now {
            let traits = one_view(view, &by_key, &found, uneven, english_names);
            found.insert(view.key.clone(), traits.map_err(|e| (view.key.clone(), e))?);
        }
        left = later;
    }
    Ok(found)
}

fn one_view(
    view: &ViewDefinition,
    by_key: &HashMap<Key, &SourceObject>,
    below: &HashMap<Key, ViewTraits>,
    uneven: &dyn Fn(&Key, &str) -> bool,
    english_names: bool,
) -> Result<ViewTraits, ViewSourceError> {
    let (columns, outputs) = read_columns(view, by_key, below, uneven, english_names)?;
    need(columns.astray.is_none(), "MYSQL_VIEW_COMPUTED_COLUMN")?;
    need(!columns.misspelled, "MYSQL_VIEW_LEXICAL_CONTEXT")?;
    let tokens = &columns.tokens;
    let below: Vec<&ViewTraits> = (view.references.iter())
        .filter_map(|(_, schema, name)| below.get(&(schema.clone(), name.clone())))
        .collect();
    // Each output has its own proof. Other columns of the same projection may compute
    // values, e.g. the token columns of a retained source.
    let projection = view.tree.children.last().is_some_and(|query| {
        query.rule == "select"
            && !columns.stores(query)
            && query
                .children
                .iter()
                .all(|c| matches!(c.rule.as_str(), "projection" | "relation"))
            && view.references.len() == 1
    });
    let mut traits = ViewTraits {
        plain: outputs
            .iter()
            .filter(|c| projection && c.value.plain)
            .map(|c| c.name.clone())
            .collect(),
        distinct_union: below.iter().any(|view| view.distinct_union),
        null_lookup: below.iter().any(|view| view.null_lookup),
        groups: columns.groups || below.iter().any(|view| view.groups),
        tests: below.iter().any(|view| view.tests),
        joins: below.iter().any(|view| view.joins),
        conditions: below.iter().any(|view| view.conditions),
        asked: columns.asked || below.iter().any(|view| view.asked),
        ..ViewTraits::default()
    };
    let spelled = |column: &Column| Some((column.name.clone(), column.value.spelling.clone()?));
    traits.spellings = outputs.iter().filter_map(spelled).collect();
    traits.literals = outputs
        .iter()
        .filter_map(|c| Some((c.name.clone(), c.value.literals?)))
        .collect();
    // `ALGORITHM=TEMPTABLE` stores the rows of a view that MySQL could merge.
    if !tokens.get(3).is_some_and(|t| _word(t, "TEMPTABLE")) {
        let named = |of: fn(&Value) -> bool| {
            let columns = outputs.iter().filter(|column| of(&column.value));
            columns.map(|column| column.name.clone()).collect()
        };
        traits.computed = named(|value| value.computed);
        traits.queried = named(|value| value.queried);
    }
    let mut nodes = Vec::new();
    let mut pending = vec![&view.tree];
    while let Some(node) = pending.pop() {
        pending.extend(node.children.iter().rev());
        nodes.push(node);
    }
    // MySQL can distribute a NOT over an AND and use the same lookup as for OR.
    let word = |value| tokens.iter().any(|t| _word(t, value));
    let alternatives = word("OR") || word("AND") && word("NOT");
    for node in &nodes {
        let part = slice(tokens, node.start, node.end);
        let outside = |word: &str| {
            let mut at = node.start;
            let mut found = false;
            for child in &node.children {
                found |= slice(tokens, at, child.start)
                    .iter()
                    .any(|t| _word(t, word));
                at = child.end;
            }
            found || slice(tokens, at, node.end).iter().any(|t| _word(t, word))
        };
        let rule = node.rule.as_str();
        let membership = rule == "in"
            && node
                .children
                .iter()
                .any(|c| QUERIES.contains(&c.rule.as_str()));
        traits.tests |= rule == "exists" || membership;
        traits.null_lookup |= membership
            || alternatives
                && (rule == "is_null"
                    || rule == "binary" && outside("<=>")
                    || rule == "call" && part.first().is_some_and(|t| _word(t, "ISNULL")));
        traits.joins |= rule == "join";
        traits.distinct_union |= rule == "union" && !outside("ALL");
        traits.conditions |=
            matches!(rule, "where" | "having") || rule == "join" && node.children.len() > 2;
        let choice = match rule {
            "result" if outside("LIMIT") => Some("LIMIT".to_owned()),
            "over" => Some(format!(
                "window function {}()",
                part.first().map_or("", |t| &t.value)
            )),
            _ => None,
        };
        traits.choice = traits.choice.or(choice);
        let clock = admission::called(tokens, node)
            .filter(|(name, _)| admission::reads_clock(name, node.children.len() - 1));
        traits.clock = traits.clock.or(clock.map(|(name, _)| name));
    }
    traits.choice = traits.choice.or(columns.choice.clone());
    if traits.choice.is_some() {
        traits.choices.insert(view.key.clone());
    }
    traits.choices.extend(columns.reads);
    let inherited = below.iter().find_map(|view| view.choice.clone());
    traits.choice = traits.choice.or(inherited);
    let inherited = below.iter().find_map(|view| view.clock.clone());
    traits.clock = traits.clock.or(inherited);
    Ok(traits)
}

/// A `(viewing key, reference site, read key)` edge.
pub type Edge = (Key, i64, Key);

/// py: `_project/project_mysql_view_source_verification.py:434`
///
/// Pure structural closure only. It cannot create a live metadata-lock receipt. `read` says whether
/// the attempt names a column of the root at a place; MySQL computes a `VIRTUAL` generated column
/// where that or the text of a view names it, or where it reads an indexed one in place of its
/// expression ([`replaces`]). `generated` is then that column.
///
/// # Errors
/// The oracle's categories.
pub fn verify_closure(
    roots: &[Key],
    read: &dyn Fn(usize, &str) -> bool,
    objects: &[Arc<SourceObject>],
    context: &[PyValue],
    limits: &ViewLimits,
    generated: &mut Option<GeneratedColumn>,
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
        written: (objects.iter())
            .filter_map(|object| lex(&object.view.as_ref()?.sql, limits).ok())
            .flatten()
            .collect(),
        generated,
    };
    for (place, root) in roots.iter().enumerate() {
        walk.visit(root, 0)?;
        walk.stored(root, &|column| read(place, column), false)?;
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
    /// The texts of the views, each of which can compute with what another hands on.
    written: Vec<Token>,
    generated: &'a mut Option<GeneratedColumn>,
}

/// A generated column that an attempt may not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedColumn {
    pub relation: Key,
    pub column: String,
    /// Whether nobody names it, and MySQL reads it in place of its expression.
    pub replaces: bool,
    /// Whether `column` names an index: MySQL keeps an expression in one as a hidden column.
    pub index: bool,
}

/// What an expression or a column holds, as far as a copy in a column of another type loses it.
#[derive(Debug, Clone, PartialEq)]
enum Held {
    Int,
    /// The digits after the point.
    Decimal(i64),
    Real,
    Date,
    /// The decimal places of the seconds of a DATETIME. A TIMESTAMP is another type: the time zone of
    /// the session stands between the two, and the one that wrote the row had its own.
    Time(i64),
    /// The collation, and the most characters and bytes.
    Text(String, i64, i64),
    Other(String),
    /// What no column holds.
    Never,
}

/// The word that `text` begins with, and the numbers in the parentheses behind it.
fn typed(text: &str) -> (&str, Vec<i64>) {
    let end = text.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    let (word, rest) = text.split_at(end.unwrap_or(text.len()));
    let digits = (rest.strip_prefix('(')).and_then(|rest| rest.split_once(')'));
    let digits = digits.map_or("", |(digits, _)| digits).split(',');
    (word, digits.filter_map(|n| n.trim().parse().ok()).collect())
}

/// The operand of the CAST that `tokens` begin with, its type, and what stands behind it.
fn cast(tokens: &[Token]) -> Option<(&[Token], String, &[Token])> {
    let after =
        (tokens.split_first()).and_then(|(token, after)| _word(token, "CAST").then_some(after))?;
    let end = closing(after)?;
    let place = after[..end].iter().rposition(|token| _word(token, "AS"))?;
    let target = after[place + 1..end].iter();
    let target = target.map(|token| token.value.to_lowercase()).collect();
    Some((&after[1..place], target, &after[end + 1..]))
}

/// A table as `SHOW CREATE TABLE` writes it, and its lines: a column to each, then the keys and the
/// options.
struct Definition<'a> {
    text: &'a str,
    lines: Vec<&'a str>,
}

impl<'a> Definition<'a> {
    /// Splits outside quotes: a name can hold a line break, for which MySQL writes `\n` in a text.
    fn new(text: &'a str) -> Self {
        let (mut lines, mut rest) = (Vec::new(), text);
        while let Some((line, behind)) = split_unquoted(rest, "\n  ") {
            lines.push(line);
            rest = behind;
        }
        lines.push(rest);
        Self { text, lines }
    }

    /// What stands behind the name of `column`.
    fn column(&self, column: &str) -> Option<&'a str> {
        let name = format!("{} ", quoted(column));
        self.lines.iter().find_map(|line| line.strip_prefix(&name))
    }

    /// The name of each generated column.
    fn generated(&self) -> impl Iterator<Item = String> {
        self.lines.iter().filter_map(|line| {
            let (column, _) = split_unquoted(line, GENERATED)?;
            let tokens = lex(column, &ViewLimits::default()).ok()?;
            let name = tokens.first().filter(|token| token.kind == "id")?;
            Some(name.value.clone())
        })
    }

    /// Whether a key has `column`, in whatever place.
    fn has_key(&self, column: &str) -> bool {
        let name = quoted(column);
        (self.lines.iter())
            .any(|line| !line.starts_with('`') && line.contains("KEY ") && line.contains(&name))
    }

    /// Each expression that an index has in the place of a column, and the name of the index.
    fn index_expressions(&self) -> Vec<(String, &'a str)> {
        let mut found = Vec::new();
        for line in &self.lines {
            let line = line.strip_prefix("UNIQUE ").unwrap_or(line);
            let Some(line) = line.strip_prefix("KEY ") else {
                continue;
            };
            let Some((start, end)) = parenthesized(line) else {
                continue;
            };
            let name = line[..start].trim().strip_prefix('`');
            let name = name.and_then(|name| name.strip_suffix('`'));
            let name = name.unwrap_or_default().replace("``", "`");
            let mut parts = &line[start + 1..end];
            while let Some((start, end)) = parenthesized(parts) {
                // Behind a name stands the length of a prefix.
                if matches!(parts[..start].trim_end().chars().last(), None | Some(',')) {
                    found.push((name.clone(), &parts[start..=end]));
                }
                parts = &parts[end + 1..];
            }
        }
        found
    }

    /// What a column of the type that `text` begins with holds.
    fn held(&self, text: &str) -> Held {
        let (word, digits) = typed(text);
        let places = |place: usize| digits.get(place).copied().unwrap_or(0);
        match word {
            "tinyint" | "smallint" | "mediumint" | "int" | "bigint" | "bit" | "year" | "signed" => {
                Held::Int
            }
            "decimal" => Held::Decimal(places(1)),
            "float" | "double" => Held::Real,
            "date" => Held::Date,
            "datetime" => Held::Time(places(0)),
            "char" | "varchar" | "tinytext" | "text" | "mediumtext" | "longtext" => {
                let own = text.split('\'').next().unwrap_or_default();
                let options = self.text.rsplit("\n)").next().unwrap_or_default();
                let named = [
                    (own, " COLLATE "),
                    (own, " CHARACTER SET "),
                    (options, " COLLATE="),
                    (options, " CHARSET="),
                ];
                let named = named.iter().find_map(|(text, key)| text.split_once(key));
                let collation = typed(named.map_or("", |(_, name)| name)).0.to_owned();
                let (most, bytes) = match word {
                    "char" | "varchar" => (places(0), places(0).saturating_mul(4)),
                    "tinytext" => (0xff, 0xff),
                    "text" => (0xffff, 0xffff),
                    "mediumtext" => (0xff_ffff, 0xff_ffff),
                    _ => (0xffff_ffff, 0xffff_ffff),
                };
                Held::Text(collation, most, bytes)
            }
            // A longer one adds zeros.
            "binary" => Held::Other(format!("binary({})", places(0))),
            _ => Held::Other(word.to_owned()),
        }
    }

    /// Whether a column of the type that `text` begins with holds each `value` as it is.
    fn holds(&self, text: &str, value: &Held) -> bool {
        let (word, digits) = typed(text);
        // `CHAR` drops the spaces at the end, and `YEAR` reads 5 as 2005.
        let rounds =
            matches!(word, "float" | "char" | "year") || word == "double" && !digits.is_empty();
        !rounds
            && match (self.held(text), value) {
                (Held::Decimal(own), Held::Decimal(places)) => own >= *places,
                (Held::Time(own), Held::Time(places)) => own >= *places,
                (Held::Time(_), Held::Date) | (Held::Decimal(_), Held::Int) => true,
                // MySQL cuts the spaces at the end of a longer text, in strict mode too.
                (Held::Text(own, most, bytes), Held::Text(name, characters, size)) => {
                    own == *name && most >= *characters && bytes >= *size
                }
                (own, value) => own == *value,
            }
    }

    /// Whether the CAST that `tokens` begin with, if one stands there, loses what its operand holds.
    /// To MySQL two CASTs with the same operand are the same whatever digits each has, `FLOAT` and
    /// `DOUBLE` too, and Pietto's have enough. Only a CAST to `CHAR` counts with its length.
    // server fault: cast-matched-without-its-digits
    fn narrows(&self, tokens: &[Token], written: &[Token]) -> bool {
        let Some((operand, target, _)) = cast(tokens) else {
            return false;
        };
        match (typed(&target).0, self.computed(operand, written, true)) {
            ("float", Some(Held::Int | Held::Decimal(_) | Held::Real)) => true,
            ("datetime", Some(Held::Other(name))) => name == "timestamp",
            ("decimal", Some(value @ Held::Decimal(_)))
            | ("datetime", Some(value @ Held::Time(_))) => !self.holds(&target, &value),
            _ => false,
        }
    }

    /// What `expression` gives where each column of it is `named`; `None` as in [`Definition::value`].
    fn read(
        &self,
        expression: &str,
        named: &dyn Fn(&str) -> bool,
        written: &[Token],
    ) -> Option<Held> {
        // No SQL of Pietto or of an admitted view has a character that the view reader does not know.
        let expression = lex(expression, &ViewLimits::default()).ok()?;
        let mut names = expression.iter().filter(|token| token.kind == "id");
        (names.all(|token| named(&token.value))).then(|| self.value(&expression, written))?
    }

    /// What `expression`, the one of a generated column, gives; `None` for one that no admitted SQL
    /// has as it stands. `written` is the text of the views, whose functions and texts are in it.
    fn value(&self, expression: &[Token], written: &[Token]) -> Option<Held> {
        let expression = bared(expression);
        // MySQL puts no column in the place of another.
        if expression.len() < 2 {
            return None;
        }
        // The SQL of Pietto tests a TIMESTAMP for NULL and else reads it in a CAST to `DATETIME(6)`.
        // Only a view has it bare, and gives what the time zone of the session makes of it, as of the
        // seconds in FROM_UNIXTIME.
        let bare = |(place, token): (usize, &Token)| {
            _word(token, "FROM_UNIXTIME")
                || token.kind == "id"
                    && (self.column(&token.value)).is_some_and(|text| typed(text).0 == "timestamp")
                    && !matches!(&expression[place + 1..], [next, kind, ..]
                        if _word(next, "IS") || _word(next, "AS") && _word(kind, "DATETIME"))
        };
        if expression.iter().enumerate().any(bare) {
            // The column of a CAST stands for a value in it too, but for no column alone.
            let (operand, ..) = unwrapped(expression);
            let read = if operand.len() < 2 {
                expression
            } else {
                operand
            };
            let viewed = read.iter().all(|token| in_view(token, written));
            return viewed.then_some(Held::Never);
        }
        if (0..expression.len()).any(|place| self.narrows(&expression[place..], written))
            || self.hides(expression, written)
        {
            return Some(Held::Never);
        }
        self.computed(expression, written, false)
    }

    /// Whether `expression` is a CAST, a COLLATE or both around a value that a statement can compute,
    /// and does not hold that value. MySQL reads the column of such an expression for the value too.
    // server fault: cast-read-for-its-operand
    fn hides(&self, expression: &[Token], written: &[Token]) -> bool {
        let (operand, collation, target) = unwrapped(expression);
        // MySQL looks into no CAST around a second one.
        let second = matches!(cast(operand), Some((_, _, [])));
        if second || operand.len() < 2 || operand.len() == expression.len() {
            return false;
        }
        // MySQL writes `BINARY(9)` as `char(9) charset binary`.
        let to_text = |kind: &str| kind.starts_with("char") && !kind.ends_with("binary");
        // Nobody computes with a column that a view has only within the whole expression, for which
        // the column of the index stands as it should. But a CHAR without a COLLATE has the collation
        // of the session that made the table, or that made the view.
        let beside = match &target {
            Some(kind) if collation.is_none() && to_text(kind) => written.to_vec(),
            _ => beside(expression, written),
        };
        let named = |token: &Token| token.kind != "id" || in_view(token, &beside);
        if !written.is_empty() && !operand.iter().all(named) {
            return false;
        }
        // shortcut: a view that orders or groups by the text of a JSON path is admitted, until the
        // check knows which values a view hands on: most only cast it, as the index does.
        let path = operand.iter().any(|token| _word(token, "JSON_EXTRACT"));
        let viewed = || !path && operand.iter().all(|token| in_view(token, &beside));
        match (self.computed(operand, written, false), target) {
            (None, _) => false,
            // The SQL of Pietto has texts of two collations only with a COLLATE at one of them.
            (Some(Held::Never), _) => viewed(),
            // Strict mode reports each text that a CHAR cuts. MySQL asks for the collation where it
            // compares, but not where it orders or groups. There the SQL of Pietto has a text that
            // folds only under a COLLATE, and a view may have it without one.
            (Some(Held::Text(own, ..)), kind) if kind.as_deref().is_none_or(to_text) => {
                collation != Some(&own) && (admission::by_bytes(&own) || viewed())
            }
            (Some(value), kind) => !kind.is_some_and(|kind| self.holds(&kind, &value)),
        }
    }

    /// The value of `expression`, or of the operand of a CAST where it stands `within` one. The SQL
    /// of Pietto writes each literal and computes each `Decimal` in a `CAST`, and guards the product
    /// and the quotient of two `Float`s by a `CASE`.
    fn computed(&self, expression: &[Token], written: &[Token], within: bool) -> Option<Held> {
        let (mut values, mut operators) = (Vec::new(), Vec::new());
        let (mut tests, mut cased, mut compares, mut operand) = (0, false, false, false);
        // The places in each open parenthesis, since MySQL writes those of each operation, and
        // whether a `*` stands before the next value.
        let mut places = vec![(0, false)];
        let join = |(places, product): &mut (i64, bool), more: i64| {
            *places = match std::mem::take(product) {
                true => places.saturating_add(more),
                false => more.max(*places),
            };
        };
        let mut literal = false;
        let mut rest = expression;
        while let [token, after @ ..] = rest {
            let here = rest;
            rest = after;
            // Behind anything else a `-` is a sign.
            let signed = !std::mem::replace(
                &mut operand,
                token.kind != "word" && (token.kind != "symbol" || token.value == ")")
                    || _word(token, "CAST")
                    || _word(token, "END"),
            );
            // The type of a CASE is that of its values. MySQL writes `a > CAST(1 AS SIGNED)` as `a > 1`,
            // so a literal in a test says nothing.
            if _word(token, "WHEN") {
                tests += 1;
            } else if _word(token, "THEN") {
                tests -= 1;
            }
            if tests > 0 {
                continue;
            }
            let mut held = None;
            match (token.kind.as_str(), token.value.to_lowercase().as_str()) {
                ("id", _) => {
                    let column = self.column(&token.value);
                    held = Some(column.map_or(Held::Never, |text| self.held(text)));
                }
                ("word", "cast") => {
                    let (operand, target, behind) = cast(here)?;
                    rest = behind;
                    let (word, digits) = typed(&target);
                    held = Some(match (word, behind) {
                        ("signed" | "unsigned", _) => Held::Int,
                        ("double" | "decimal" | "date" | "datetime", _) => self.held(&target),
                        (_, [collate, name, behind @ ..]) if _word(collate, "COLLATE") => {
                            rest = behind;
                            let (most, bytes) = match digits.first() {
                                Some(most) => (*most, most.saturating_mul(4)),
                                None => match self.computed(operand, written, true) {
                                    Some(Held::Text(_, most, bytes)) => (most, bytes),
                                    _ => (i64::MAX, i64::MAX),
                                },
                            };
                            Held::Text(name.value.clone(), most, bytes)
                        }
                        _ if in_view(token, written) => Held::Never,
                        _ => return None,
                    });
                }
                ("word", "is" | "not" | "and" | "or") => compares = true,
                ("word", "case") => cased = true,
                ("word", "trim") => {
                    let end = closing(after)?;
                    rest = &after[end + 1..];
                    // It ends with no space, so MySQL reports a column that is too short.
                    held = Some(match self.computed(&after[..=end], written, within)? {
                        Held::Text(name, ..) => Held::Text(name, 0, 0),
                        value => value,
                    });
                }
                ("word", "abs" | "coalesce" | "nullif") => {}
                // MySQL writes `_utf8mb4'x'` in a table and `'x'` in a view.
                ("word", "then" | "else" | "end" | "null" | "_utf8mb4") => {}
                // A function, or the type of a literal.
                ("word" | "string", _) if in_view(token, written) => held = Some(Held::Never),
                ("word" | "string", _) => return None,
                ("number", text) => {
                    literal |= !in_view(token, written);
                    held = Some(match text.split_once('.') {
                        _ if text.contains('e') => Held::Real,
                        Some((_, digits)) => Held::Decimal(digits.len() as i64),
                        None => Held::Int,
                    });
                }
                (_, "(") => places.push((0, false)),
                (_, ")") => {
                    let (inner, _) = places.pop()?;
                    join(places.last_mut()?, inner);
                }
                (_, ",") => {}
                (_, "-") if signed => {}
                (_, operator @ ("+" | "-" | "*" | "/" | "%")) => {
                    operators.push(token);
                    places.last_mut()?.1 = operator == "*";
                }
                _ => compares = true,
            }
            if let Some(value) = held {
                let more = match value {
                    Held::Decimal(more) | Held::Time(more) => more,
                    _ => 0,
                };
                join(places.last_mut()?, more);
                values.push(value);
            }
        }
        if compares {
            return Some(Held::Int);
        }
        let has = |held: fn(&Held) -> bool| values.iter().any(held);
        let numbers = !has(|v| !matches!(v, Held::Int | Held::Decimal(_) | Held::Real));
        let (real, decimal) = (
            has(|v| *v == Held::Real),
            has(|v| matches!(v, Held::Decimal(_))),
        );
        // The operators that Pietto's SQL writes bare between such values, or in a CASE or a CAST.
        let bare: &[&str] = match numbers {
            true if real && cased => &["+", "-", "*", "/"],
            true if real => &["+", "-"],
            true if !decimal || within => &["+", "-", "*"],
            _ => &[],
        };
        let alone = within && operators.is_empty() && values.len() == 1;
        if literal && !alone
            || !(operators.iter())
                .all(|token| bare.contains(&&*token.value) || in_view(token, written))
        {
            return None;
        }
        let writes = |symbol: &str| operators.iter().any(|token| token.value == symbol);
        let (places, _) = places.first()?;
        Some(match values.first()? {
            _ if numbers && real => Held::Real,
            // MySQL adds four places for the quotient of two whole numbers, and more for others.
            _ if numbers && writes("/") => Held::Decimal(i64::MAX),
            _ if numbers && decimal => Held::Decimal(*places),
            Held::Date | Held::Time(_) if has(|v| matches!(v, Held::Time(_))) => {
                Held::Time(*places)
            }
            first => values
                .iter()
                .try_fold(first.clone(), |held, value| match (held, value) {
                    (Held::Text(name, most, bytes), Held::Text(own, characters, size))
                        if name == *own =>
                    {
                        Some(Held::Text(name, most.max(*characters), bytes.max(*size)))
                    }
                    (held, value) => (held == *value).then_some(held),
                })
                .unwrap_or(Held::Never),
        })
    }
}

/// Whether two tokens are the same to MySQL.
fn same(left: &Token, right: &Token) -> bool {
    left.kind == right.kind && left.value.eq_ignore_ascii_case(&right.value)
}

/// Whether the text of a view has `token` of a table, which writes `_utf8mb4'x'` for the `'x'` of a
/// view.
fn in_view(token: &Token, written: &[Token]) -> bool {
    _word(token, "_UTF8MB4") || written.iter().any(|word| same(word, token))
}

/// The text of the views without each place that has the whole `expression` of a table.
fn beside(expression: &[Token], mut written: &[Token]) -> Vec<Token> {
    let mut rest = Vec::new();
    while let [token, after @ ..] = written {
        written = behind(expression, written).unwrap_or_else(|| {
            rest.push(token.clone());
            after
        });
    }
    rest
}

/// What stands behind the `expression` of a table with which the text of a view begins. The view names
/// the table of each column.
fn behind<'a>(expression: &[Token], mut written: &'a [Token]) -> Option<&'a [Token]> {
    for token in expression.iter().filter(|token| !_word(token, "_UTF8MB4")) {
        while let [_, dot, column @ ..] = written
            && token.kind == "id"
            && _word(dot, ".")
        {
            written = column;
        }
        written = match written {
            [word, after @ ..] if same(word, token) => after,
            _ => return None,
        };
    }
    Some(written)
}

/// `expression` without a COLLATE and a CAST around all of it, the collation and the type.
fn unwrapped(expression: &[Token]) -> (&[Token], Option<&String>, Option<String>) {
    let (mut operand, mut collation, mut target) = (expression, None, None);
    if let [inner @ .., word, name] = operand
        && _word(word, "COLLATE")
    {
        (operand, collation) = (bared(inner), Some(&name.value));
    }
    if let Some((inner, kind, [])) = cast(operand) {
        (operand, target) = (bared(inner), Some(kind));
    }
    (operand, collation, target)
}

/// What stands behind the type of a generated column.
const GENERATED: &str = " GENERATED ALWAYS AS ";

/// The characters of `text` outside quotes, and the place of each.
fn unquoted(text: &str) -> impl Iterator<Item = (usize, char)> {
    let (mut quote, mut escaped) = (None, false);
    text.char_indices().filter(move |&(_, c)| {
        let outside = quote.is_none();
        match (quote, c) {
            _ if escaped => escaped = false,
            (Some('\''), '\\') => escaped = true,
            // The two halves of a doubled quote close and open.
            (Some(open), _) => quote = (c != open).then_some(open),
            (None, '`' | '\'') => quote = Some(c),
            _ => {}
        }
        outside
    })
}

/// What stands before and behind the first `words` of `text` outside quotes.
fn split_unquoted<'a>(text: &'a str, words: &str) -> Option<(&'a str, &'a str)> {
    unquoted(text).find_map(|(place, _)| Some((&text[..place], text[place..].strip_prefix(words)?)))
}

/// The places of the first parenthesis of `text` outside quotes and of the one that closes it.
fn parenthesized(text: &str) -> Option<(usize, usize)> {
    let (mut start, mut depth) = (None, 0);
    for (place, c) in unquoted(text) {
        match c {
            '(' => {
                start = start.or(Some(place));
                depth += 1;
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((start?, place));
                }
            }
            _ => {}
        }
    }
    None
}

/// `tokens` without the parentheses around all of them.
fn bared(mut tokens: &[Token]) -> &[Token] {
    while let [_, inner @ .., _] = tokens
        && closing(tokens) == Some(tokens.len() - 1)
    {
        tokens = inner;
    }
    tokens
}

/// The place of the parenthesis that closes the one at the start of `tokens`.
fn closing(tokens: &[Token]) -> Option<usize> {
    let mut depth = 0;
    tokens.iter().position(|token| {
        depth += i64::from(_word(token, "(")) - i64::from(_word(token, ")"));
        depth == 0
    })
}

/// `name` as MySQL writes it.
fn quoted(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// Whether MySQL may read the generated `column` of `table`, `STORED` or `VIRTUAL`, in place of its
/// expression and find another value there. It does so wherever an index has the column, beside a
/// constant in a `WHERE` and in the keys of an ORDER BY or a GROUP BY, and asks neither whether the
/// column's type, or a CAST in it, holds the value nor in what time zone it was computed:
/// `credit - debit = 0.4e0` finds no row through a `FLOAT`. `named` are the columns that a statement
/// or a view names, `written` is the text of the views.
// server fault: indexed-column-read-for-its-expression
fn replaces(
    definition: &Definition,
    column: &str,
    named: &dyn Fn(&str) -> bool,
    written: &[Token],
) -> bool {
    if !definition.has_key(column) {
        return false;
    }
    let Some((own, rest)) =
        (definition.column(column)).and_then(|text| split_unquoted(text, GENERATED))
    else {
        return true;
    };
    (parenthesized(rest).and_then(|(_, end)| definition.read(&rest[..=end], named, written)))
        .is_some_and(|value| !definition.holds(own, &value))
}

impl Closure<'_> {
    /// No column of `key` that is `named` is computed where it is read, and none is read in place of
    /// an expression over such columns that it does not hold.
    fn stored(
        &mut self,
        key: &Key,
        named: &dyn Fn(&str) -> bool,
        in_view: bool,
    ) -> Result<(), ViewSourceError> {
        let Some(table) = self.by_key.get(key) else {
            return Ok(());
        };
        let written: &[Token] = if in_view { &self.written } else { &[] };
        let definition = Definition::new(&table.native_definition);
        for column in &table.columns {
            let extra = upper(column.get(1).and_then(text).unwrap_or_default());
            let name = column_name(column);
            let computed = extra.contains("VIRTUAL GENERATED") && named(name);
            if computed
                || extra.contains(" GENERATED") && replaces(&definition, name, named, written)
            {
                *self.generated = Some(GeneratedColumn {
                    relation: key.clone(),
                    column: name.to_owned(),
                    replaces: !computed,
                    index: false,
                });
                return Err(ViewSourceError::new("MYSQL_SOURCE_READ_TIME_GENERATED"));
            }
        }
        // The catalog hides a column from an account without a right on it. MySQL reads it for that
        // account all the same.
        let seen = |name: &str| (table.columns.iter()).any(|column| column_name(column) == name);
        let hidden = (definition.generated())
            .find(|name| !seen(name) && replaces(&definition, name, named, written));
        if let Some(column) = hidden {
            *self.generated = Some(GeneratedColumn {
                relation: key.clone(),
                column,
                replaces: true,
                index: false,
            });
            return Err(ViewSourceError::new("MYSQL_SOURCE_READ_TIME_GENERATED"));
        }
        // The hidden column of an index has the type of its expression.
        for (index, expression) in definition.index_expressions() {
            if definition.read(expression, named, written) == Some(Held::Never) {
                *self.generated = Some(GeneratedColumn {
                    relation: key.clone(),
                    column: index,
                    replaces: true,
                    index: true,
                });
                return Err(ViewSourceError::new("MYSQL_SOURCE_READ_TIME_GENERATED"));
            }
        }
        Ok(())
    }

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
            let named = _verify_columns(view, self.by_key)?;
            for (place, (relation, _)) in named.iter().enumerate() {
                if named[..place]
                    .iter()
                    .all(|(earlier, _)| earlier != relation)
                {
                    let named = |name: &str| named.iter().any(|(r, c)| r == relation && c == name);
                    self.stored(relation, &named, true)?;
                }
            }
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
