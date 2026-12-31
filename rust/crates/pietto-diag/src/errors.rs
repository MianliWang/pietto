//! Mirror of `pietto.errors` (`src/pietto/errors.py`, 1,003 lines; Pietto 191f0eed).
//!
//! Structured parser diagnostics and internal AST construction errors, and
//! [`SyntaxErrorReporter`], the messages of ANTLR's error recovery. The ANTLR
//! runtime stays with the parser: the reporter sees it through [`Recognizer`]
//! and [`RecognitionException`], and keeps only the error-recovery flag its
//! own methods read. `isinstance(ctx, PiettoParser.XContext)` is a rule index
//! test (every such class was a rule's own context class).

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use pyvalue::PyStr;

use crate::generated::pietto_parser as p;
use crate::python_words::{self, SyntaxWay};

/// A set of token types (`frozenset[int]`).
pub type TokenSet = BTreeSet<i32>;

/// py: `errors.py:19` — severity levels exposed by parser diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    /// `ERROR`
    Error,
    /// `WARNING`
    Warning,
}

impl Severity {
    pub const ALL: &'static [Self] = &[Self::Error, Self::Warning];

    pub fn value(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }

    /// `repr(member)`.
    pub fn repr(self) -> String {
        let name = match self {
            Self::Error => "ERROR",
            Self::Warning => "WARNING",
        };
        format!("<Severity.{name}: '{}'>", self.value())
    }
}

impl PartialOrd for Severity {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Severity {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

impl fmt::Display for Severity {
    /// `str(member)` is its value.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.value())
    }
}

fn repr_str(text: &str) -> String {
    pyvalue::repr::repr_str(&PyStr::from(text))
}

fn repr_opt_int(value: Option<i64>) -> String {
    value.map_or_else(|| "None".to_owned(), |value| value.to_string())
}

/// py: `errors.py:26` — a one-based source location with optional half-open
/// end coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceLocation {
    pub path: Option<PyStr>,
    pub line: i64,
    pub column: i64,
    pub end_line: Option<i64>,
    pub end_column: Option<i64>,
}

impl SourceLocation {
    pub fn new(
        path: Option<PyStr>,
        line: i64,
        column: i64,
        end_line: Option<i64>,
        end_column: Option<i64>,
    ) -> Self {
        Self {
            path,
            line,
            column,
            end_line,
            end_column,
        }
    }

    /// `repr(location)` (also its `str`).
    pub fn repr(&self) -> String {
        format!(
            "SourceLocation(path={}, line={}, column={}, end_line={}, end_column={})",
            self.path
                .as_ref()
                .map_or_else(|| "None".to_owned(), pyvalue::repr::repr_str),
            self.line,
            self.column,
            repr_opt_int(self.end_line),
            repr_opt_int(self.end_column),
        )
    }
}

/// One edit that does what a diagnostic says: `text` in place of what stands at `location`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fix {
    pub title: String,
    pub location: Arc<SourceLocation>,
    pub text: String,
    /// Each `)` right after `location` belongs to it too: the tree does not keep where a left
    /// operand in a chain of operators ends.
    pub open: bool,
    /// What the source must hold at `location`, but for spaces, quotes and parentheses, where the
    /// tree alone does not say that it does. The fix is offered nowhere else.
    pub read: Option<String>,
    /// The other edits that belong to it.
    pub also: Vec<Edit>,
}

/// One more edit of a [`Fix`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Edit {
    pub location: Arc<SourceLocation>,
    pub text: Vec<Piece>,
}

/// What an [`Edit`] writes: a text, or a copy of whole lines of the source.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Piece {
    Text(String),
    Lines(i64, i64),
}

/// py: `errors.py:37` — a structured, user-facing parser diagnostic. Two are equal whatever their
/// `fixes` are: what is reported twice is one report.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub message: PyStr,
    pub location: Arc<SourceLocation>,
    pub suggestion: Option<PyStr>,
    /// The quick fixes of an editor; no report shows them.
    pub fixes: Vec<Fix>,
    /// The places that belong to it, for the documents that show some.
    pub related: Vec<Arc<SourceLocation>>,
}

impl PartialEq for Diagnostic {
    fn eq(&self, other: &Self) -> bool {
        self.reported() == other.reported()
    }
}

impl Eq for Diagnostic {}

impl std::hash::Hash for Diagnostic {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.reported().hash(state);
    }
}

impl PartialOrd for Diagnostic {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Diagnostic {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.reported().cmp(&other.reported())
    }
}

impl Diagnostic {
    /// What a report shows.
    fn reported(&self) -> (&str, Severity, &PyStr, &SourceLocation, Option<&PyStr>) {
        let suggestion = self.suggestion.as_ref();
        (
            &self.code,
            self.severity,
            &self.message,
            &self.location,
            suggestion,
        )
    }

    pub fn new(
        code: impl Into<String>,
        severity: Severity,
        message: impl Into<PyStr>,
        location: Arc<SourceLocation>,
        suggestion: Option<PyStr>,
    ) -> Self {
        Self {
            code: code.into(),
            severity,
            message: message.into(),
            location,
            suggestion,
            fixes: Vec::new(),
            related: Vec::new(),
        }
    }

    /// This diagnostic with the quick fix that writes `text` at `location`.
    #[must_use]
    pub fn with_fix(
        self: Arc<Self>,
        title: impl Into<String>,
        location: Arc<SourceLocation>,
        text: impl Into<String>,
    ) -> Arc<Self> {
        self.fixed(Fix {
            title: title.into(),
            location,
            text: text.into(),
            open: false,
            read: None,
            also: Vec::new(),
        })
    }

    /// This diagnostic with `fix` too. What stands on several lines is left to its author, since a
    /// comment in it would be lost.
    #[must_use]
    pub fn fixed(self: Arc<Self>, fix: Fix) -> Arc<Self> {
        if fix.location.end_line != Some(fix.location.line) {
            return self;
        }
        let mut diagnostic = Arc::unwrap_or_clone(self);
        diagnostic.fixes.push(fix);
        Arc::new(diagnostic)
    }

    /// `repr(diagnostic)` (also its `str`).
    pub fn repr(&self) -> String {
        format!(
            "Diagnostic(code={}, severity={}, message={}, location={}, suggestion={})",
            repr_str(&self.code),
            self.severity.repr(),
            pyvalue::repr::repr_str(&self.message),
            self.location.repr(),
            self.suggestion
                .as_ref()
                .map_or_else(|| "None".to_owned(), pyvalue::repr::repr_str),
        )
    }
}

/// py: `errors.py:48`
pub const UNEXPECTED_INDENTATION: &str = "Unexpected indentation.";

/// py: `errors.py:51` — a parse stopped because its caller was interrupted
/// while waiting. `str()` is empty; `repr()` is `ParseCancelled()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct ParseCancelled;

impl fmt::Display for ParseCancelled {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

impl std::error::Error for ParseCancelled {}

/// py: `errors.py:55` — an ordinary source error discovered while
/// constructing the AST. `str()` is the message.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AstBuildError {
    pub message: String,
    pub line: i64,
    pub column: i64,
}

impl AstBuildError {
    pub fn new(message: impl Into<String>, line: i64, column: i64) -> Self {
        Self {
            message: message.into(),
            line,
            column,
        }
    }

    /// `repr(error)`: `AstBuildError(<repr of the message>)`.
    pub fn repr(&self) -> String {
        format!("AstBuildError({})", repr_str(&self.message))
    }
}

impl fmt::Display for AstBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AstBuildError {}

/// A `str | Path` argument: `str()` keeps a `str` and normalizes a `Path`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrOrPath<'a> {
    Str(&'a PyStr),
    /// A `pathlib.Path` built from this text.
    Path(&'a PyStr),
}

/// `str(pathlib.Path(text))` on CPython 3.13: on Windows `PureWindowsPath`'s, elsewhere
/// `posixpath.splitroot`, then the parts without empty and `.` ones.
pub fn path_str(text: &PyStr) -> PyStr {
    if cfg!(windows) {
        return pyvalue::path::PureWindowsPath::new(text).to_pystr();
    }
    pyvalue::path::PurePosixPath::new(text).to_pystr()
}

/// `str(pathlib.PurePosixPath(text))` on CPython 3.13: `posixpath.splitroot`,
/// then the parts without empty and `.` ones.
pub fn posix_path_str(text: &str) -> String {
    let (root, rest) = match text.strip_prefix('/') {
        None => ("", text),
        Some(after) if !after.starts_with('/') || after.starts_with("//") => ("/", after),
        Some(_) => ("//", &text[2..]),
    };
    let parts: Vec<&str> = rest
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let joined = format!("{root}{}", parts.join("/"));
    if joined.is_empty() {
        ".".to_owned()
    } else {
        joined
    }
}

/// py: `errors.py:65` — normalize an optional path for public diagnostic and
/// AST values.
pub fn source_path(path: Option<StrOrPath<'_>>) -> Option<PyStr> {
    path.map(|path| match path {
        StrOrPath::Str(text) => text.clone(),
        StrOrPath::Path(text) => path_str(text),
    })
}

/// py: `errors.py:71` — convert ANTLR lexer and parser errors into Pietto
/// diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticErrorListener {
    pub path: Option<PyStr>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}

impl DiagnosticErrorListener {
    pub fn new(path: Option<StrOrPath<'_>>) -> Self {
        Self {
            path: source_path(path),
            diagnostics: Vec::new(),
        }
    }

    /// `syntaxError`: record an ANTLR syntax callback as a generic Phase 1
    /// error (`column` is ANTLR's 0-based column).
    pub fn syntax_error(&mut self, line: i64, column: i64, msg: &str) {
        self.diagnostics.push(Arc::new(Diagnostic::new(
            "PIE-P1000",
            Severity::Error,
            msg,
            Arc::new(SourceLocation::new(
                self.path.clone(),
                line,
                column + 1,
                None,
                None,
            )),
            None,
        )));
    }
}

pub(crate) fn is_layout(token_type: i32) -> bool {
    matches!(token_type, p::EOF | p::NEWLINE | p::INDENT | p::DEDENT)
}

fn token_display_name(token_type: i32) -> Option<&'static str> {
    match token_type {
        p::EOF => Some("end of file"),
        p::NEWLINE => Some("end of line"),
        p::INDENT => Some("indentation"),
        p::DEDENT => Some("end of block"),
        _ => None,
    }
}

fn expected_display_name(token_type: i32) -> Option<&'static str> {
    match token_type {
        p::EOF => Some("end of file"),
        p::NEWLINE => Some("end of line"),
        p::INDENT => Some("an indented block"),
        p::DEDENT => Some("end of block"),
        p::IDENTIFIER => Some("a name"),
        p::NUMBER => Some("a number"),
        p::STRING => Some("a string"),
        _ => None,
    }
}

/// A keyword in quotes. The vocabulary names a contextual one in capitals alone.
fn keyword(token_type: i32) -> Option<Cow<'static, str>> {
    let at = usize::try_from(token_type).ok()?;
    // CONSTANT_NAME marks a name and is no word.
    if token_type > p::CONSTANT_NAME {
        let name = p::SYMBOLIC_NAMES.get(at)?;
        return Some(format!("'{}'", name.to_lowercase()).into());
    }
    p::LITERAL_NAMES
        .get(at)
        .map(|literal| Cow::Borrowed(*literal))
}

/// Whether an `else` is expected as such: where a name may stand, each word is one.
fn holds_else(expected: &TokenSet) -> bool {
    expected.contains(&p::ELSE) && !expected.contains(&p::IDENTIFIER)
}

/// Whether `expected` holds the keyword `word`, which is in quotes.
fn holds_keyword(expected: &TokenSet, word: &str) -> bool {
    (expected.iter()).any(|item| keyword(*item).as_deref() == Some(word))
}

/// Characters echoed from source that a terminal could act on or hide.
const INVISIBLE: &[char] = &[
    '\u{061c}', '\u{200e}', '\u{200f}', '\u{2028}', '\u{2029}', '\u{202a}', '\u{202b}', '\u{202c}',
    '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}', '\u{feff}',
];

/// Relation clause words, and how a clause-order message names them.
fn clause_word(token_type: i32) -> Option<&'static str> {
    match token_type {
        p::FROM => Some("from"),
        p::LET => Some("let"),
        p::WHERE => Some("where"),
        p::GROUP => Some("group by"),
        p::SELECT => Some("select"),
        p::WINDOW => Some("window"),
        p::SATISFYING => Some("satisfying"),
        p::HAVING => Some("having"),
        p::QUALIFY => Some("qualify"),
        p::ORDER => Some("order by"),
        p::LIMIT => Some("limit"),
        p::INNER | p::LEFT | p::CROSS | p::RIGHT | p::FULL | p::SEMI | p::ANTI | p::ASOF => {
            Some("join")
        }
        _ => None,
    }
}

fn is_join_kind(token_type: i32) -> bool {
    matches!(
        token_type,
        p::INNER | p::LEFT | p::CROSS | p::RIGHT | p::FULL | p::SEMI | p::ANTI
    )
}

const ASOF_KIND_HINT: &str = "Write `asof left join` or `asof inner join`.";
/// The kinds an asof JOIN line admits where a parse error stands in their place.
const ASOF_KIND_TYPES: [i32; 2] = [p::INNER, p::LEFT];
const ASOF_LINE_HINT: &str = "Write the asof `on` on one line.";
const RELATION_BODY_CONTEXTS: [usize; 4] = [
    p::RULE_tableBody,
    p::RULE_tableDefinition,
    p::RULE_queryDefinition,
    p::RULE_letRelationDefinition,
];
/// The rules of an import or export statement and its items.
const MODULE_ITEM_CONTEXTS: [usize; 5] = [
    p::RULE_importStatement,
    p::RULE_importItem,
    p::RULE_exportStatement,
    p::RULE_exportItem,
    p::RULE_moduleDeclarationKind,
];
const CLAUSE_ORDER: &str = "a relation body lists from, joins, let, where, group by, select, having, \
qualify, order by and limit in that order.";
const CHECK_CLAUSE_ORDER: &str = "a check body lists from, joins, let, where, group by, select, \
having and ensure in that order.";
const OVER_HINT: &str = "Write a window function as `rank() window(order by ...)` or `rank() window name`, not OVER (...).";
const CASE_HINT: &str = "Write `a if condition else b` instead of CASE.";
const WITH_HINT: &str = "Write a relation let `let x:` at the start of the body instead of WITH.";

/// Habits from SQL and other languages, recognized from the offending token.
fn word_hint(word: &str) -> Option<&'static str> {
    match word {
        "over" => Some(OVER_HINT),
        "case" => Some(CASE_HINT),
        "with" => Some(WITH_HINT),
        "offset" => Some(OFFSET_HINT),
        "ilike" => Some(ILIKE_HINT),
        "similar" | "rlike" | "regexp" => Some(PATTERN_HINT),
        _ => None,
    }
}

/// Keywords that modern source spells another way, or not at all (`via`), so
/// capitals such as NULL or BETWEEN are not answered with their lowercase.
fn retired_word(word: &str) -> Option<Option<&'static str>> {
    match word {
        "null" => Some(Some("None")),
        "true" => Some(Some("True")),
        "false" => Some(Some("False")),
        "between" => Some(Some("lower <= value <= upper")),
        "nullable" => Some(Some("T | None")),
        "satisfying" => Some(Some("having")),
        "via" => Some(None),
        _ => None,
    }
}

const COMMENT_HINT: &str = "Comments start with `#`.";
/// How a type says that it holds no None.
pub const NOT_NULL_HINT: &str = "Write 'T' instead of 'T not null'; a bare type is never None.";
const OFFSET_HINT: &str = "Pietto has no OFFSET: start after the last row of the page before, as \
`where key > last` with `order by key` and `limit`, or number the rows in one query, \
`n = row_number() window(order by key)`, and test `n` in another that reads it.";
const ILIKE_HINT: &str = "For a match without case, write `lower(x) like \"%text%\"`.";
const PATTERN_HINT: &str = "A regular expression is `matches(x, \"^a\")` (not on SQLite); `x like \"a%\"` takes \
`%` and `_`.";

/// What reads the `part` of `EXTRACT(part FROM x)`.
fn extract_hint(part: &str) -> String {
    let call = match part {
        "year" | "quarter" | "month" | "day" | "hour" | "minute" | "second" | "microsecond" => part,
        "week" => "iso_week",
        "isoyear" => "iso_year",
        "doy" => "day_of_year",
        "dow" | "isodow" => {
            return "Write `weekday(x)`, Monday 0 to Sunday 6, instead of EXTRACT.".to_owned();
        }
        _ => {
            return "Pietto has no EXTRACT: a function such as `year(x)` or `hour(x)` reads one part."
                .to_owned();
        }
    };
    format!("Write `{call}(x)` instead of EXTRACT.")
}

const SUBQUERY_HINT: &str = "A subquery is not written in parentheses: declare it as a relation let \
`let x:` at the start of the body and read it with `in x`, `exists x` or \
`scalar x.c` (EXPLICIT_MODULES projects). A test that also reads the outer row is \
`any(u.id == o.id for u in users)`, in a single file too.";
const FROM_HINT: &str = "A FROM reads a named relation: declare a subquery as a relation let \
`let x:` at the start of the body and write `from x`.";
/// A computed GROUP BY key, such as `group by date_trunc("month", d)`; a
/// single file has only the two-query route, which projects accept too.
const GROUP_BY_HINT: &str = "`group by` lists names: select the value under a name in one query, then \
group by that name in another that reads it with `from`.";
const SUBTOTALS_HINT: &str = "Subtotals are items of `group by` in lower case that hold names: \
`rollup(a, b)`, `cube(a, b)` or `grouping sets((a, b), (a), ())`.";

fn is_computed_key_token(token_type: i32) -> bool {
    matches!(
        token_type,
        p::LPAREN | p::ASSIGN | p::PLUS | p::MINUS | p::STAR | p::SLASH | p::PERCENT
    )
}

/// py: `errors.py:225` — the `||` hint.
pub const PIPE_HINT: &str = "Write `concat(a, b)` to join Text, or `or` for a condition.";
/// py: `errors.py:226` — the 0.1.7 `||` hint, where `concat` names a callable
/// of the program's own (`declares_concat`), not the builtin.
pub const UNJOINED_PIPE_HINT: &str = "String concatenation with `||` is not supported yet.";

fn is_callable_keyword(token_type: i32) -> bool {
    matches!(
        token_type,
        p::DEF | p::CONSTRAINT | p::DERIVE | p::RELATIONSHIP
    )
}

/// Words that an expression follows, so a '(' after them is not a call's;
/// `exists` and `scalar` read a relation, as a subquery would.
pub(crate) const EXPRESSION_WORDS: [&str; 19] = [
    "by", "derive", "distinct", "else", "ensure", "exists", "having", "if", "in", "is", "like",
    "limit", "on", "qualify", "return", "scalar", "select", "when", "where",
];

/// The rules of an expression, which the grammar keeps in two blocks, and those that read one to
/// its end before they choose. A named window reads some between its parentheses.
fn reads_values(rule: usize, expected: &TokenSet) -> bool {
    matches!(
        rule,
        p::RULE_expression..=p::RULE_callSuffix
            | p::RULE_qualifyExpression..=p::RULE_qualifyCallSuffix
            | p::RULE_selectClause
            | p::RULE_selectLine
            | p::RULE_selectItem
            | p::RULE_qualifyInlineWindowSpec
            | p::RULE_constraintBody
            | p::RULE_deriveBody
            | p::RULE_checkDefinition
            | p::RULE_modelItem
    ) || rule == p::RULE_namedWindowDeclaration && expected.contains(&p::RPAREN)
}

/// Clause headers whose block needs ':' at the end of the header line (not
/// QUALIFY: its condition never follows `qualify:` on that line).
fn is_block_header(token_type: i32) -> bool {
    matches!(
        token_type,
        p::SELECT | p::DISTINCT | p::BY | p::LET | p::SATISFYING
    )
}

fn first(rules: &[usize]) -> TokenSet {
    rules
        .iter()
        .flat_map(|rule| p::RULE_FIRST[*rule].iter().copied())
        .collect()
}

/// `_first_sets()`: FIRST sets of an expression, an operand, a name and a
/// declaration.
struct FirstSets {
    expression: TokenSet,
    operand: TokenSet,
    name: TokenSet,
    declaration: TokenSet,
}

fn first_sets() -> &'static FirstSets {
    static SETS: std::sync::OnceLock<FirstSets> = std::sync::OnceLock::new();
    SETS.get_or_init(|| FirstSets {
        expression: first(&[p::RULE_expression]),
        operand: first(&[p::RULE_additiveExpression]),
        name: first(&[p::RULE_namePart]),
        declaration: first(&[
            p::RULE_definition,
            p::RULE_relationshipDefinition,
            p::RULE_moduleStatement,
        ]),
    })
}

/// py: `errors.py:308` — quote source text on one line, escaping controls and
/// invisible marks.
pub fn quoted_source_text(text: &str) -> String {
    let mut escaped = String::from("'");
    for character in text.chars() {
        push_source_character(&mut escaped, character);
    }
    escaped.push('\'');
    escaped
}

/// Show the backslash as written and apply the token display rules to the
/// unsupported character, including literal controls and invisible marks.
pub fn unsupported_string_escape(character: char) -> String {
    let mut message = String::from("Unsupported string escape \"\\");
    push_source_character(&mut message, character);
    message.push_str("\".");
    message
}

fn push_source_character(escaped: &mut String, character: char) {
    let code = u32::from(character);
    match character {
        '\n' => escaped.push_str("\\n"),
        '\r' => escaped.push_str("\\r"),
        '\t' => escaped.push_str("\\t"),
        // The CLI escapes C0 controls and DEL the same way.
        _ if code < 0x20 || code == 0x7F => escaped.push_str(&format!("\\x{code:02x}")),
        _ if (0x80..=0x9F).contains(&code) || INVISIBLE.contains(&character) => {
            escaped.push_str(&format!("\\u{code:04x}"))
        }
        _ => escaped.push(character),
    }
}

/// An ANTLR token as `errors.py` reads it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Token {
    /// `type` ([`p::EOF`] is -1).
    pub token_type: i32,
    /// `text` (`None` when the token has none).
    pub text: Option<String>,
    /// `line`, 1-based.
    pub line: i64,
    /// `column`, 0-based, in code points.
    pub column: i64,
    /// `tokenIndex`: the position in the parsed token list.
    pub token_index: Option<i64>,
}

impl Token {
    /// `token.text or ""`.
    pub(crate) fn text_or_empty(&self) -> &str {
        self.text.as_deref().unwrap_or("")
    }

    /// `token.text` in an f-string.
    fn text_shown(&self) -> &str {
        self.text.as_deref().unwrap_or("None")
    }
}

/// py: `errors.py:327` — whether `tokens` declare a callable `concat`: a
/// `def`, `constraint`, `derive` or relationship template of that name
/// (`shadowed_builtin_names`), read from the tokens, so also in source that
/// does not parse.
pub fn declares_concat(tokens: &[Token]) -> bool {
    tokens.windows(3).any(|window| {
        is_callable_keyword(window[0].token_type)
            && window[1].text.as_deref() == Some("concat")
            && window[2].token_type == p::LPAREN
    })
}

/// py: `errors.py:340` — `diagnostics` with the 0.1.7 `||` hint, for the
/// files of a schema_version = 1 project, one namespace, one of which
/// declares a callable `concat` (`declares_concat`).
pub fn with_unjoined_pipe_hints(diagnostics: &[Arc<Diagnostic>]) -> Vec<Arc<Diagnostic>> {
    diagnostics
        .iter()
        .map(|item| match item.message.strip_suffix(PIPE_HINT) {
            Some(head) if item.code == "PIE-P1000" => {
                let mut replaced = Diagnostic::clone(item);
                replaced.message = head;
                replaced.message.push_str(UNJOINED_PIPE_HINT);
                Arc::new(replaced)
            }
            _ => Arc::clone(item),
        })
        .collect()
}

/// `_index`: a token's stream index; a token the recovery invented has none.
fn index_of(token: &Token) -> i64 {
    token.token_index.unwrap_or(-1)
}

/// py: `errors.py:364`
pub fn token_display(token: &Token) -> String {
    match token_display_name(token.token_type) {
        Some(display) => display.to_owned(),
        None => quoted_source_text(token.text_or_empty()),
    }
}

fn out_of_order(clause: &str) -> String {
    format!("Clause `{clause}` is out of order or repeated; {CLAUSE_ORDER}")
}

/// `_expected_display`: name an expected-token set briefly, categories first,
/// then tokens; `found` is the text in their place.
fn expected_display(expected: &TokenSet, found: &str) -> String {
    // TRUE and FALSE have no single literal in the generated vocabulary.
    if expected.len() == 6
        && [p::NONE, p::TRUE, p::FALSE, p::MINUS, p::NUMBER, p::STRING]
            .iter()
            .all(|token| expected.contains(token))
    {
        return "a change literal (an integer, a string, True, False or None)".to_owned();
    }
    let sets = first_sets();
    // These contextual tokens only start declarations, or a `group by` item that is no name;
    // `model` also names an item's kind, as CONSTANT does.
    let kinds = expected.contains(&p::CONSTANT);
    let mut rest: TokenSet = expected
        .iter()
        .copied()
        .filter(|item| {
            !matches!(
                *item,
                p::CONSTANT_NAME | p::CHANGE | p::ROLLUP | p::CUBE | p::GROUPING
            ) && (kinds || *item != p::MODEL)
        })
        .collect();
    let mut parts: Vec<String> = Vec::new();
    if sets.operand.is_subset(&rest) {
        parts.push("an expression".to_owned());
        rest.retain(|item| !sets.expression.contains(item));
    } else if rest.contains(&p::IDENTIFIER) {
        parts.push("a name".to_owned());
        rest.retain(|item| !sets.name.contains(item));
    }
    if sets.declaration.is_subset(&rest) {
        parts.push("a declaration".to_owned());
        rest.retain(|item| !sets.declaration.contains(item));
    }
    // Only `migrate`'s reader of old source, which refuses `None`, reads its retired spelling.
    if rest.contains(&p::NONE) && found != "None" {
        rest.remove(&p::NULL);
    }
    let mut ordered: Vec<i32> = rest.into_iter().collect();
    // A module item kind list names `def` before `relationship`.
    ordered.sort_by_key(|item| {
        let (major, minor) = if *item == p::RELATIONSHIP {
            (p::DEF, 1)
        } else {
            (*item, 0)
        };
        (is_layout(*item), major, minor)
    });
    for token_type in ordered {
        let display = expected_display_name(token_type).map(Cow::Borrowed);
        parts.push(match display.or_else(|| keyword(token_type)) {
            Some(text) => text.into_owned(),
            None => (*py_get(&p::SYMBOLIC_NAMES, i64::from(token_type))).to_owned(),
        });
    }
    match parts.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, head)) => format!("{} or {last}", head.join(", ")),
        None => panic!("IndexError: list index out of range"),
    }
}

/// `seq[index]` with Python's negative indices; out of range is Python's
/// `IndexError`, a crash in both.
fn py_get<T>(items: &[T], index: i64) -> &T {
    let len = items.len() as i64;
    let at = if index < 0 { index + len } else { index };
    assert!(
        (0..len).contains(&at),
        "IndexError: list index out of range"
    );
    &items[at as usize]
}

/// `seq[start:stop]` with Python's slice bounds.
fn py_slice<T>(items: &[T], start: i64, stop: i64) -> &[T] {
    let len = items.len() as i64;
    let bound = |index: i64| (if index < 0 { index + len } else { index }).clamp(0, len) as usize;
    let (start, stop) = (bound(start), bound(stop));
    if start < stop {
        &items[start..stop]
    } else {
        &[]
    }
}

/// The parser state `errors.py` reads from ANTLR's `recognizer`.
pub trait Recognizer {
    /// `recognizer._ctx.getRuleIndex()`.
    fn rule_index(&self) -> usize;
    /// `recognizer._ctx.parentCtx.getRuleIndex()`; `None` at the root.
    fn parent_rule_index(&self) -> Option<usize>;
    /// `recognizer.getExpectedTokens()`.
    fn expected_tokens(&self) -> TokenSet;
    /// `recognizer.getCurrentToken()`.
    fn current_token(&self) -> Token;
}

/// The ANTLR `RecognitionException`s that `DefaultErrorStrategy.reportError`
/// dispatches on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecognitionException {
    /// `NoViableAltException(startToken, offendingToken)`.
    NoViableAlt {
        start_token: Token,
        offending_token: Token,
    },
    /// `InputMismatchException`; `expected_tokens` is its `getExpectedTokens()`.
    InputMismatch {
        offending_token: Token,
        expected_tokens: TokenSet,
    },
    /// `FailedPredicateException`.
    FailedPredicate { offending_token: Token },
}

/// py: `errors.py:410` — ANTLR's recovery, with messages phrased for a
/// Pietto author.
///
/// Errors are collected with their offending token index, so the parser API
/// keeps one per declaration; a message names the offending token, an
/// expected-token set by category, and a hint for common habits. An error at
/// a synthetic end-of-block or end-of-file token is located just after the
/// last source token before it.
#[derive(Debug, Clone)]
pub struct SyntaxErrorReporter<'a> {
    pub path: Option<PyStr>,
    /// The parsed token list; a stream token's index is its position here.
    pub tokens: &'a [Token],
    pub errors: Vec<(i64, Arc<Diagnostic>)>,
    /// `DefaultErrorStrategy.errorRecoveryMode`.
    error_recovery_mode: bool,
    line_starts: OnceCell<Vec<i64>>,
    sql_comments: OnceCell<Vec<bool>>,
    declares_concat: OnceCell<bool>,
    defs: OnceCell<BTreeSet<&'a str>>,
    parenthesized: OnceCell<Vec<bool>>,
    source_keys: OnceCell<python_words::SourceKeys<'a>>,
}

impl<'a> SyntaxErrorReporter<'a> {
    pub fn new(path: Option<StrOrPath<'_>>, tokens: &'a [Token]) -> Self {
        Self {
            path: source_path(path),
            tokens,
            errors: Vec::new(),
            error_recovery_mode: false,
            line_starts: OnceCell::new(),
            sql_comments: OnceCell::new(),
            declares_concat: OnceCell::new(),
            defs: OnceCell::new(),
            parenthesized: OnceCell::new(),
            source_keys: OnceCell::new(),
        }
    }

    /// `inErrorRecoveryMode`.
    pub fn in_error_recovery_mode(&self) -> bool {
        self.error_recovery_mode
    }

    /// `beginErrorCondition`.
    pub fn begin_error_condition(&mut self) {
        self.error_recovery_mode = true;
    }

    /// `endErrorCondition`.
    pub fn end_error_condition(&mut self) {
        self.error_recovery_mode = false;
    }

    /// `DefaultErrorStrategy.reportError`: report once until the parser
    /// matches a token again.
    pub fn report_error(&mut self, recognizer: &dyn Recognizer, e: &RecognitionException) {
        if self.in_error_recovery_mode() {
            return; // don't report spurious errors
        }
        self.begin_error_condition();
        match e {
            RecognitionException::NoViableAlt {
                start_token,
                offending_token,
            } => self.report_no_viable_alternative(recognizer, start_token, offending_token),
            RecognitionException::InputMismatch {
                offending_token,
                expected_tokens,
            } => self.report_input_mismatch(recognizer, offending_token, expected_tokens),
            RecognitionException::FailedPredicate { offending_token } => {
                self.report_failed_predicate(recognizer, offending_token)
            }
        }
    }

    /// `reportNoViableAlternative`.
    pub fn report_no_viable_alternative(
        &mut self,
        recognizer: &dyn Recognizer,
        start_token: &Token,
        token: &Token,
    ) {
        // The decision's expected set describes its first token, so it also
        // fits an offending token that only blank lines precede.
        let between = py_slice(self.tokens, index_of(start_token), index_of(token));
        let layout_only = between.iter().all(|item| is_layout(item.token_type));
        let expected = layout_only.then(|| recognizer.expected_tokens());
        self.record(recognizer, token, expected.as_ref());
    }

    /// `reportInputMismatch`.
    pub fn report_input_mismatch(
        &mut self,
        recognizer: &dyn Recognizer,
        token: &Token,
        expected: &TokenSet,
    ) {
        self.record(recognizer, token, Some(expected));
    }

    /// `reportFailedPredicate`.
    pub fn report_failed_predicate(&mut self, recognizer: &dyn Recognizer, token: &Token) {
        self.record(recognizer, token, None);
    }

    /// `reportUnwantedToken`.
    pub fn report_unwanted_token(&mut self, recognizer: &dyn Recognizer) {
        if self.in_error_recovery_mode() {
            return;
        }
        self.begin_error_condition();
        let token = recognizer.current_token();
        let expected = recognizer.expected_tokens();
        self.record(recognizer, &token, Some(&expected));
    }

    /// `reportMissingToken`.
    pub fn report_missing_token(&mut self, recognizer: &dyn Recognizer) {
        if self.in_error_recovery_mode() {
            return;
        }
        self.begin_error_condition();
        let token = recognizer.current_token();
        let mut expected = recognizer.expected_tokens();
        // A missing line or block end is an unexpected token to an author, and so is a word in the
        // place of an `else`, or the missing keyword in capitals.
        let text = token.text_or_empty();
        let word = lower(text);
        if expected.iter().any(|item| is_layout(*item))
            || matches!(token.token_type, p::IDENTIFIER | p::FOR) && holds_else(&expected)
            || word != text && holds_keyword(&expected, &format!("'{word}'"))
        {
            self.record(recognizer, &token, Some(&expected));
            return;
        }
        if self.asof_kind_slot(&token) {
            expected = ASOF_KIND_TYPES.into_iter().collect();
        }
        let asof = self.asof_hint(&token);
        let mut message = format!(
            "Missing {} before {}.",
            expected_display(&expected, token.text_or_empty()),
            token_display(&token)
        );
        let way = self.python_way(&token, &expected, false);
        if let Some(way) = &way {
            message += " ";
            message += &sentence(&way.text);
        }
        if self.from_parenthesis(recognizer, &token) {
            message += " ";
            message += FROM_HINT;
        }
        if let Some(asof) = asof {
            message += " ";
            message += &asof;
        }
        self.append(&token, message, way);
    }

    /// py: `errors.py:470` — report a relation step that parses but stands
    /// out of its order.
    ///
    /// The steps after FROM parse as one list; the parser API reports a step
    /// that the list's order does not admit as the parser reports a clause.
    pub fn report_out_of_order(&mut self, token: &Token) {
        let clause = clause_word(token.token_type).expect("KeyError: not a clause word");
        self.append(token, out_of_order(clause), None);
    }

    /// [`Self::report_out_of_order`] in a check body, whose clauses end with `ensure`.
    pub fn report_out_of_check_order(&mut self, token: &Token) {
        let clause = clause_word(token.token_type).expect("KeyError: not a clause word");
        self.append(
            token,
            format!("Clause `{clause}` is out of order or repeated; {CHECK_CLAUSE_ORDER}"),
            None,
        );
    }

    fn token(&self, index: i64) -> Option<&'a Token> {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.tokens.get(index))
    }

    /// Whether an `if` without its `else` stands before `index` in its parentheses, and no `for`.
    fn test_in_front(&self, index: i64) -> bool {
        let (mut depth, mut test) = (0u64, false);
        for at in (self.line_start(index)..index).rev() {
            match self.token(at).map(|token| token.token_type) {
                Some(p::RPAREN) => depth += 1,
                Some(p::LPAREN) if depth == 0 => return test,
                Some(p::LPAREN) => depth -= 1,
                Some(p::FOR) if depth == 0 => return false,
                Some(p::ELSE) if depth == 0 && !test => return false,
                Some(p::IF) if depth == 0 => test = true,
                _ => {}
            }
        }
        false
    }

    /// `_line_start`: the index of the first token of the logical line
    /// holding `index`.
    fn line_start(&self, index: i64) -> i64 {
        match usize::try_from(index) {
            Ok(at) if at < self.tokens.len() => self.line_starts()[at],
            _ => index,
        }
    }

    /// `_line_starts`: the first token of each token's logical line, in one
    /// pass, so a message costs the same however long its line is.
    fn line_starts(&self) -> &[i64] {
        self.line_starts.get_or_init(|| {
            let mut starts = Vec::with_capacity(self.tokens.len());
            let mut start = 0;
            for (index, token) in self.tokens.iter().enumerate() {
                starts.push(start);
                if is_layout(token.token_type) {
                    start = index as i64 + 1;
                }
            }
            starts
        })
    }

    /// Whether an SQL comment, `--`, `/*` or `//`, starts at each token or before it on its line, in
    /// one pass as `line_starts`.
    fn sql_comments(&self) -> &[bool] {
        self.sql_comments.get_or_init(|| {
            let mut commented = false;
            (self.tokens.iter().enumerate())
                .map(|(index, token)| {
                    let next = self.tokens.get(index + 1);
                    commented = !is_layout(token.token_type)
                        && (commented
                            || next.is_some_and(|next| {
                                matches!(
                                    (token.token_type, next.token_type),
                                    (p::MINUS, p::MINUS)
                                        | (p::SLASH, p::STAR)
                                        | (p::SLASH, p::SLASH)
                                ) && (next.line, next.column) == (token.line, token.column + 1)
                            }));
                    commented
                })
                .collect()
        })
    }

    /// Whether `(` or `sets` at `index` belongs to `rollup(`, `cube(` or `grouping sets(` that is
    /// in another case than the grammar's, or no item of `group by`.
    fn writes_subtotals(&self, index: i64) -> bool {
        let word = |at| {
            self.token(at)
                .map_or_else(String::new, |item| lower(item.text_or_empty()))
        };
        let previous = word(index - 1);
        match word(index).as_str() {
            // A `def` of that name, as it is written, is a value like any other.
            "(" => {
                matches!(previous.as_str(), "rollup" | "cube")
                    && word(index - 2) != "."
                    && !(self.token(index - 1))
                        .is_some_and(|name| self.defs().contains(name.text_or_empty()))
            }
            "sets" => previous == "grouping" && word(index + 1) == "(",
            _ => false,
        }
    }

    /// `_asof_hint`: a hint for an asof JOIN line written in another form.
    fn asof_hint(&self, token: &Token) -> Option<String> {
        let index = index_of(token);
        let start = self.line_start(index);
        let first = self.token(start);
        let previous = self.token(index - 1);
        if let Some(previous) = previous
            && token.token_type == p::ASOF
            && is_join_kind(previous.token_type)
            && start == index - 1
        {
            if matches!(previous.token_type, p::INNER | p::LEFT) {
                return Some(format!(
                    "Write `asof {} join NAME on ...`; `asof` comes before the kind.",
                    previous.text_shown()
                ));
            }
            return Some(ASOF_KIND_HINT.to_owned());
        }
        if first.is_none_or(|first| first.token_type != p::ASOF) || start == index {
            return None;
        }
        if is_word(token, "join") && index == start + 1 {
            return Some(ASOF_KIND_HINT.to_owned());
        }
        if !self.asof_join_line(start) {
            // `asof` stays a name: a line that only starts with it keeps its
            // own message.
            return None;
        }
        let kind = self.token(start + 1);
        let target = self.token(start + 3);
        if is_word(token, "as")
            && index == start + 4
            && let (Some(kind), Some(target)) = (kind, target)
        {
            let name = match self.token(index + 1) {
                Some(alias) if !alias.text_or_empty().is_empty() => alias.text_shown(),
                _ => "p",
            };
            return Some(format!(
                "First `let {name} = {}`, then `asof {} join {name} on ...`.",
                target.text_shown(),
                kind.text_shown()
            ));
        }
        if let (p::BY, Some(target)) = (token.token_type, target) {
            let earlier = self.from_binding(start);
            let target = target.text_shown();
            return Some(format!(
                "Match keys in `on`: `on {earlier}.k == {target}.k and {earlier}.t >= {target}.t`."
            ));
        }
        if token.token_type == p::NEWLINE {
            return Some(ASOF_LINE_HINT.to_owned());
        }
        None
    }

    /// `_asof_kind_slot`: whether `token` stands where a line-initial
    /// `asof ... join` has its kind, which only `inner` or `left` fills.
    fn asof_kind_slot(&self, token: &Token) -> bool {
        let index = index_of(token);
        let (asof, following) = (self.token(index - 1), self.token(index + 1));
        asof.is_some_and(|asof| asof.token_type == p::ASOF)
            && self.line_start(index) == index - 1
            && (is_word(token, "join")
                || following.is_some_and(|following| is_word(following, "join")))
    }

    /// `_asof_join_line`: whether the logical line at `start` begins
    /// `asof <kind> join`.
    fn asof_join_line(&self, start: i64) -> bool {
        let (kind, join) = (self.token(start + 1), self.token(start + 2));
        py_get(self.tokens, start).token_type == p::ASOF
            && kind.is_some_and(|kind| is_join_kind(kind.token_type))
            && join.is_some_and(|join| join.token_type == p::JOIN)
    }

    /// `_asof_name_step`: the line-initial `asof` of a relation step that is
    /// no JOIN, such as `asof = 1`: the grammar reads it as an asof JOIN
    /// missing its kind, but the author wrote a name, as before `asof` was a
    /// word.
    fn asof_name_step(&self, recognizer: &dyn Recognizer, token: &Token) -> Option<&'a Token> {
        let index = index_of(token);
        let (asof, before) = (self.token(index - 1), self.token(index - 2));
        let following = self.token(index + 1);
        let asof = asof.filter(|asof| asof.token_type == p::ASOF)?;
        (recognizer.rule_index() == p::RULE_joinKind
            && before.is_none_or(|before| is_layout(before.token_type))
            && !is_word(token, "join")
            && !following.is_some_and(|following| is_word(following, "join")))
        .then_some(asof)
    }

    /// `_from_binding`: the FROM input named on the nearest `from` line
    /// before `index`.
    #[allow(clippy::wrong_self_convention)] // Python's name
    fn from_binding(&self, mut index: i64) -> String {
        while index > 0 {
            index -= 1;
            let token = py_get(self.tokens, index);
            if token.token_type == p::FROM
                && self.line_start(index) == index
                && let Some(following) = self.token(index + 1)
                && !following.text_or_empty().is_empty()
            {
                return following.text_or_empty().to_owned();
            }
        }
        "earlier".to_owned()
    }

    /// `_from_parenthesis`: whether `token` is a '(' where a FROM clause
    /// expects its relation.
    ///
    /// ANTLR reports it as missing or unexpected depending on the token after
    /// it, so both reports ask here.
    #[allow(clippy::wrong_self_convention)] // Python's name
    fn from_parenthesis(&self, recognizer: &dyn Recognizer, token: &Token) -> bool {
        let previous = self.token(index_of(token) - 1);
        token.token_type == p::LPAREN
            && previous.is_some_and(|previous| previous.token_type == p::FROM)
            // The name is a rule of its own inside the FROM clause.
            && recognizer.parent_rule_index() == Some(p::RULE_fromClause)
    }

    /// `_declares_concat`: whether the file declares a callable `concat`; as
    /// for `_parenthesized`, the first message that asks makes the one pass.
    fn declares_concat(&self) -> bool {
        *self
            .declares_concat
            .get_or_init(|| declares_concat(self.tokens))
    }

    /// The names under which the file declares or imports a `def`; the first message that asks
    /// makes the one pass.
    fn defs(&self) -> &BTreeSet<&'a str> {
        self.defs.get_or_init(|| {
            (self.tokens.windows(4))
                .filter(|window| window[0].token_type == p::DEF)
                .map(|window| {
                    let renamed = window[2].token_type == p::AS;
                    window[if renamed { 3 } else { 1 }].text_or_empty()
                })
                .collect()
        })
    }

    /// `_parenthesized`: whether a '(' still open on its logical line
    /// precedes each token.
    ///
    /// Line breaks inside parentheses are not tokens, so every layout token
    /// starts the count again. The first message that asks makes the one
    /// pass, so a message costs the same however long its line is.
    fn parenthesized(&self) -> &[bool] {
        self.parenthesized.get_or_init(|| {
            let mut inside = Vec::with_capacity(self.tokens.len());
            let mut depth = 0u64;
            for token in self.tokens {
                inside.push(depth > 0);
                if is_layout(token.token_type) {
                    depth = 0;
                } else if token.token_type == p::LPAREN {
                    depth += 1;
                } else if token.token_type == p::RPAREN && depth > 0 {
                    depth -= 1;
                }
            }
            inside
        })
    }

    /// `_subquery`: whether `token` is where a query written in parentheses
    /// fails.
    ///
    /// A field may be named select, from or with, so only these count, read
    /// up to `token` and the token after it: `(select` and an operand or
    /// ':', `(select * from` and a name, `(with` and a name before `as`, or
    /// `(from` and a name before `as` or a relation clause, in parentheses
    /// that do not hold a call's or a cast's arguments. Reading these few
    /// tokens keeps the cost of a message the same however long its line is.
    fn subquery(&self, token: &Token) -> bool {
        let sets = first_sets();
        let index = index_of(token);
        let words: Vec<String> = py_slice(self.tokens, (index - 4).max(0), index.max(0))
            .iter()
            .map(|item| lower(item.text_or_empty()))
            .collect();
        let ends_with = |tail: &[&str]| {
            words.len() >= tail.len() && words[words.len() - tail.len()..].iter().eq(tail.iter())
        };
        let after = self.token(index + 1);
        let name = sets.name.contains(&token.token_type);
        let (parenthesis, query) = if ends_with(&["(", "select", "*", "from"]) {
            (index - 4, name)
        } else if ends_with(&["(", "select"]) {
            (
                index - 2,
                sets.operand.contains(&token.token_type) || token.token_type == p::COLON,
            )
        } else if ends_with(&["(", "with"]) {
            (
                index - 2,
                name && after.is_some_and(|after| lower(after.text_or_empty()) == "as"),
            )
        } else if ends_with(&["(", "from"]) {
            (
                index - 2,
                name && after.is_some_and(|after| {
                    clause_word(after.token_type).is_some() || after.token_type == p::AS
                }),
            )
        } else {
            return false;
        };
        let before = self.token(parenthesis - 1);
        query
            && !before.is_some_and(|before| {
                sets.name.contains(&before.token_type)
                    && !EXPRESSION_WORDS.contains(&lower(before.text_or_empty()).as_str())
            })
    }

    /// A relation alias names an input, unlike an assignment in SELECT.
    /// The legacy JOIN body admits `as name`, so a SQL-style JOIN can first
    /// fail at its valid `on`. Point back to the alias on that same line.
    fn input_alias(&self, rule: usize, token: &Token) -> Option<(&'a Token, String)> {
        let index = index_of(token);
        let start = self.line_start(index);
        let head = self.token(start)?;
        let name = |at| {
            self.token(at)
                .filter(|t| p::RULE_FIRST[p::RULE_identifier].contains(&t.token_type))
                .map(Token::text_shown)
        };
        let advice = |alias: &str, input: &str, clause: String| {
            if alias == input {
                format!("Use `{clause}` directly.")
            } else {
                format!("First `let {alias} = {input}`, then `{clause}`.")
            }
        };
        if rule == p::RULE_fromClause
            && head.token_type == p::FROM
            && index == start + 2
            && is_word(token, "as")
        {
            let input = name(start + 1)?;
            let alias = name(index + 1)?;
            return Some((
                self.token(index)?,
                advice(alias, input, format!("from {alias}")),
            ));
        }
        if rule != p::RULE_joinClause
            || !matches!(
                head.token_type,
                p::INNER | p::LEFT | p::RIGHT | p::FULL | p::CROSS
            )
            || self.token(start + 1)?.token_type != p::JOIN
        {
            return None;
        }
        let input = name(start + 2)?;
        let at = self.token(start + 3)?;
        // The parser stops at an `AS` in capitals, but at the `on` behind an `as`.
        let alias = if is_word(at, "as")
            && (index == start + 3 || index == start + 5 && is_word(token, "on"))
        {
            name(start + 4)?
        } else if index == start + 3
            // SQL's `lateral` and `only` stand before a relation.
            && !matches!(lower(input).as_str(), "lateral" | "only")
            && is_word(self.token(index + 1)?, "on")
            && first_sets()
                .expression
                .contains(&self.token(index + 2)?.token_type)
        {
            name(index)?
        } else {
            return None;
        };
        let kind = head.text_shown();
        let on = if head.token_type == p::CROSS {
            ""
        } else {
            " on ..."
        };
        Some((at, advice(alias, input, format!("{kind} join {alias}{on}"))))
    }

    /// `_record`.
    fn record(&mut self, recognizer: &dyn Recognizer, token: &Token, expected: Option<&TokenSet>) {
        let rule = recognizer.rule_index();
        if let Some((at, hint)) = self.input_alias(rule, token) {
            self.append(
                at,
                format!("Unexpected {}. {hint}", token_display(at)),
                None,
            );
            return;
        }
        let previous = self.token(index_of(token) - 1);
        let line_start = previous.is_none_or(|previous| is_layout(previous.token_type));
        let mut expected_types = expected.cloned().unwrap_or_default();
        if expected_types.contains(&p::RPAREN) && expected_types.contains(&p::COMMA) {
            // A generator's `for` may follow the first argument of a call; the
            // message names a call's ordinary continuations only.
            expected_types.remove(&p::FOR);
        }
        if rule == p::RULE_queryHeader
            && expected_types.contains(&p::RPAREN)
            && first_sets().name.contains(&token.token_type)
            && self
                .token(index_of(token) + 1)
                .is_some_and(|t| t.token_type == p::COLON)
        {
            self.append(
                token,
                format!("Missing ',' before {}.", token_display(token)),
                None,
            );
            return;
        }
        let mut clause = clause_word(token.token_type);
        if token.token_type == p::ASOF && !self.asof_join_line(index_of(token)) {
            // `asof` stays a name: only `asof <kind> join` is a JOIN line.
            clause = None;
        }
        let body_line = line_start && RELATION_BODY_CONTEXTS.contains(&recognizer.rule_index());
        let mut located = token;
        let mut way = self.python_way(token, &expected_types, body_line);
        if matches!(rule, p::RULE_changeAssignment | p::RULE_changePredicate) {
            // A change takes no text with a backslash.
            way = way.filter(|way| !way.text.contains('\\'));
        }
        let hint = |way: Option<&SyntaxWay>, expected: &TokenSet| {
            way.map(|way| sentence(&way.text))
                .or_else(|| self.hint(recognizer, token, previous, expected, line_start))
        };
        let message = if let Some(name) = self.asof_name_step(recognizer, token) {
            located = name;
            way = self.python_way(name, &TokenSet::default(), true);
            let mut message = format!("Unknown clause {}; {CLAUSE_ORDER}", token_display(name));
            if let Some(way) = &way {
                message += " ";
                message += &sentence(&way.text);
            }
            message
        } else if expected_types.contains(&p::INDENT)
            && expected_types
                .iter()
                .all(|item| matches!(*item, p::INDENT | p::NEWLINE))
        {
            way = None;
            "Expected an indented block after ':'.".to_owned()
        } else if let (true, Some(clause)) = (body_line, clause) {
            way = None;
            out_of_order(clause)
        } else if body_line && !is_layout(token.token_type) {
            let mut message = format!("Unknown clause {}; {CLAUSE_ORDER}", token_display(token));
            if let Some(hint) = hint(way.as_ref(), &expected_types) {
                message += " ";
                message += &hint;
            }
            message
        } else if token.token_type == p::INDENT {
            way = None;
            let mut message = UNEXPECTED_INDENTATION.to_owned();
            if self.asof_join_line(self.line_start((index_of(token) - 1).max(0))) {
                message += " ";
                message += ASOF_LINE_HINT;
            }
            message
        } else if expected_types.contains(&p::SELECT)
            && !expected_types.contains(&p::ENSURE)
            && matches!(token.token_type, p::DEDENT | p::EOF)
        {
            way = None;
            format!("Missing `select:` clause; {CLAUSE_ORDER}")
        } else {
            if self.asof_kind_slot(token) {
                expected_types = ASOF_KIND_TYPES.into_iter().collect();
            }
            let mut message = format!("Unexpected {}", token_display(token));
            if !expected_types.is_empty() {
                message += &format!(
                    "; expected {}",
                    expected_display(&expected_types, token.text_or_empty())
                );
            }
            message += ".";
            if let Some(hint) = hint(way.as_ref(), &expected_types) {
                message += " ";
                message += &hint;
            }
            message
        };
        self.append(located, message, way);
    }

    /// Whether the value `x if test` ends at `token`, which stands at `at`, and no `else` follows
    /// on the next line or behind the parenthesis.
    fn wants_else(&self, token: &Token, at: usize, expected: &TokenSet) -> bool {
        let ends = is_layout(token.token_type)
            || matches!(
                token.token_type,
                p::COMMA | p::RPAREN | p::AS | p::ASC | p::DESC
            );
        let mut rest = self.tokens.iter().skip(at + 1);
        ends && holds_else(expected)
            && (rest.find(|item| !is_layout(item.token_type)))
                .is_none_or(|item| lower(item.text_or_empty()) != "else")
    }

    /// The way of a word of Python that stands at `token`.
    fn python_way(
        &self,
        token: &Token,
        expected: &TokenSet,
        in_relation: bool,
    ) -> Option<SyntaxWay> {
        let index = index_of(token);
        let at = usize::try_from(index).ok()?;
        let known = (self.source_keys).get_or_init(|| python_words::source_keys(self.tokens));
        let (source, shape) = python_words::rows_at(self.tokens, at, known);
        python_words::syntax_way(python_words::Place {
            tokens: self.tokens,
            at,
            start: usize::try_from(self.line_start(index)).ok()?,
            wants_else: self.wants_else(token, at, expected),
            in_relation,
            in_function: expected.contains(&p::RETURN) && !expected.contains(&p::IDENTIFIER),
            source,
            shape,
            known: Some(known),
        })
    }

    /// `_hint`: a hint for a habit from SQL or another language, if one
    /// applies.
    fn hint(
        &self,
        recognizer: &dyn Recognizer,
        token: &Token,
        previous: Option<&Token>,
        expected: &TokenSet,
        line_start: bool,
    ) -> Option<String> {
        let sets = first_sets();
        let text = token.text_or_empty();
        let index = index_of(token);
        let rule = recognizer.rule_index();
        let ty = token.token_type;
        let previous_is =
            |token_type: i32| previous.is_some_and(|item| item.token_type == token_type);
        let following = self.token(index + 1);
        if rule == p::RULE_script {
            if ty == p::LET || text == "const" {
                return Some(format!(
                    "Write a top-level constant as `name: Type = literal`, without `{text}`."
                ));
            }
            if ty == p::IDENTIFIER && following.is_some_and(|item| item.token_type == p::ASSIGN) {
                return Some(
                    "A top-level constant names its type: `name: Type = literal`.".to_owned(),
                );
            }
        }
        if let Some(asof) = self.asof_hint(token) {
            return Some(asof);
        }
        if ty == p::WINDOW && rule == p::RULE_selectLine {
            return Some("`window` follows a call, such as `sum(amount) window()`.".to_owned());
        }
        if ty == p::WINDOW && previous_is(p::RPAREN) {
            return Some(
                "A window call stands in `select:` or `qualify`: name it in `select:`, and use \
                 that name in a query that reads this one with `from`."
                    .to_owned(),
            );
        }
        if ty == p::COLON && rule == p::RULE_expressionWindow {
            return Some(
                "Inside an expression a window is written on one line, such as `window(order by \
                 id)`."
                    .to_owned(),
            );
        }
        let let_ = self.token(index - 3);
        if ty == p::WINDOW
            && previous_is(p::ASSIGN)
            && let_.is_some_and(|item| item.token_type == p::LET)
        {
            return Some(
                "A named window is a `let` among the lets after FROM and every JOIN, before \
                 `where`, `group by` and `select`."
                    .to_owned(),
            );
        }
        if index >= 0 && *py_get(self.sql_comments(), index) {
            return Some(COMMENT_HINT.to_owned());
        }
        // The set in the first place of a list of names, where the parser reads a name already.
        if ty == p::LPAREN && self.writes_subtotals(index - 1) {
            return Some(SUBTOTALS_HINT.to_owned());
        }
        if matches!(
            rule,
            p::RULE_groupByClause
                | p::RULE_groupByLine
                | p::RULE_groupByItem
                | p::RULE_groupingSets
                | p::RULE_groupingSet
        ) {
            // The form itself, the form after `(`, `=` or an operator, or a set of names in a list
            // of names.
            let form = matches!(rule, p::RULE_groupingSets | p::RULE_groupingSet);
            if self.writes_subtotals(index)
                || self.writes_subtotals(index + 2)
                || form && ty == p::LPAREN && previous_is(p::COMMA)
            {
                return Some(SUBTOTALS_HINT.to_owned());
            }
            if is_computed_key_token(ty) {
                return Some(GROUP_BY_HINT.to_owned());
            }
        }
        // A `=` behind a value compares, also in a call, in parentheses and in the test of a
        // conditional.
        let compares = || {
            reads_values(rule, expected)
                && (expected.is_empty() || expected.contains(&p::RPAREN) || holds_else(expected))
                // The clause word of `select = 1` is no value.
                && !previous_is(p::SELECT)
                && previous.is_some_and(|item| {
                    let value = [p::RPAREN, p::NUMBER, p::STRING, p::NONE, p::TRUE, p::FALSE];
                    value.contains(&item.token_type) || sets.name.contains(&item.token_type)
                })
        };
        if ty == p::ASSIGN
            && (expected.contains(&p::NEWLINE) || expected.contains(&p::EQ) || compares())
        {
            if rule == p::RULE_changePredicate {
                return Some("Use `==` to compare a column with a value.".to_owned());
            }
            if let Some(sign) = following.filter(|t| matches!(t.token_type, p::LT | p::GT)) {
                return Some(format!("Write `{}=`.", sign.text_or_empty()));
            }
            return Some(
                "Compare with `==`; `=` only names a select output, a let binding or a type \
                 argument."
                    .to_owned(),
            );
        }
        if ty == p::NEWLINE && (sets.operand.is_subset(expected) || holds_else(expected)) {
            return Some(
                "A line break ends the clause unless it is inside parentheses.".to_owned(),
            );
        }
        // A generator with its test in front, or with SQL's `where`.
        if ty == p::FOR && (holds_else(expected) || self.test_in_front(index))
            || lower(text) == "where"
                && reads_values(rule, expected)
                && *py_get(self.parenthesized(), index)
        {
            return Some(
                "The test of a generator is an `if` behind its source, as in \
                 `sum(o.m for o in group if o.b)`."
                    .to_owned(),
            );
        }
        if ty == p::RPAREN
            && previous_is(p::LPAREN)
            && self.line_start(index) == index - 3
            && self
                .token(index - 3)
                .is_some_and(|t| t.token_type == p::QUERY)
        {
            return Some(
                "Omit the parentheses for a query without parameters, as in `query name:`."
                    .to_owned(),
            );
        }
        if ty == p::LPAREN && rule == p::RULE_tableDefinition && expected.contains(&p::COLON) {
            return Some(
                "Only an entry query can declare parameters. Write `table name:` for a table."
                    .to_owned(),
            );
        }
        if lower(text) == "as"
            && matches!(
                rule,
                p::RULE_selectClause | p::RULE_selectLine | p::RULE_selectItem
            )
        {
            return Some("Name a select output with `name = expression`.".to_owned());
        }
        if ty == p::JOIN || line_start && lower(text) == "join" {
            return Some(
                "A JOIN starts with its kind: `inner`, `left`, `cross`, `right` or `full`."
                    .to_owned(),
            );
        }
        // D71.02: a table-function Unnest in a JOIN points to the Unnest let.
        let joined = self.token(index - 2);
        if ty == p::LPAREN
            && previous.is_some_and(|item| item.text.as_deref() == Some("unnest"))
            && joined.is_some_and(|item| item.token_type == p::JOIN)
        {
            return Some(
                "Write `let o = unnest(binding.field)` before the JOIN, then join `o`.".to_owned(),
            );
        }
        if lower(text) == "within" && previous_is(p::RPAREN) {
            return Some(
                "Pietto has no ordered-set `WITHIN GROUP`; write `quantile(x, q)` with q a Float \
                 literal from 0.0 to 1.0, or `median(x)`."
                    .to_owned(),
            );
        }
        if ty == p::UNKNOWN && !text.is_ascii() {
            return Some("Names use ASCII letters, digits and `_`.".to_owned());
        }
        if MODULE_ITEM_CONTEXTS.contains(&rule)
            || recognizer
                .parent_rule_index()
                .is_some_and(|parent| MODULE_ITEM_CONTEXTS.contains(&parent))
        {
            if ty == p::STAR {
                return Some("Name each item.".to_owned());
            }
            if matches!(ty, p::CONSTRAINT | p::DERIVE) {
                return Some("Constraint and derive stay in their module.".to_owned());
            }
        }
        if ty == p::STAR && (expected.is_empty() || sets.operand.is_subset(expected)) {
            return Some("`*` is not supported; write `count()` or list the fields.".to_owned());
        }
        if ty == p::GT && previous_is(p::LT) {
            return Some("Write `!=` for not-equal.".to_owned());
        }
        if ty == p::COLON && following.is_some_and(|item| item.token_type == p::COLON)
            || lower(text) == "cast"
        {
            return Some(format!("{}.", python_words::CAST));
        }
        if lower(text) == "from"
            && self
                .token(index - 3)
                .is_some_and(|item| is_word(item, "extract"))
        {
            let part = previous.map_or_else(String::new, |item| lower(item.text_or_empty()));
            return Some(extract_hint(&part));
        }
        if text == "["
            && previous.is_some_and(|item| matches!(item.token_type, p::IDENTIFIER | p::RPAREN))
            || lower(text) == "from"
                && self
                    .token(index - 3)
                    .is_some_and(|item| is_word(item, "substring"))
        {
            return Some(
                "A part of a Text is `substr(x, start, count)`, whose first character is at 1."
                    .to_owned(),
            );
        }
        if ty == p::COMMA && rule == p::RULE_limitClause {
            return Some(OFFSET_HINT.to_owned());
        }
        if ty == p::UNKNOWN && text == ";" {
            return Some("Lines do not end with `;`.".to_owned());
        }
        if ty == p::PIPE && following.is_some_and(|item| item.token_type == p::PIPE) {
            return Some(
                if self.declares_concat() {
                    UNJOINED_PIPE_HINT
                } else {
                    PIPE_HINT
                }
                .to_owned(),
            );
        }
        let before = self.token(index - 2);
        if previous.is_some_and(|item| is_word(item, "distinct"))
            && before.is_some_and(|item| item.token_type == p::LPAREN)
            && (self.token(index - 3)).is_some_and(|callee| is_word(callee, "count"))
        {
            return Some(
                "Write `count_distinct(x)` for COUNT(DISTINCT x), or `count_distinct(x, y)` for \
                 several columns."
                    .to_owned(),
            );
        }
        if text == "["
            && previous_is(p::LPAREN)
            && before.is_some_and(|item| {
                matches!(item.text.as_deref(), Some("len" | "sum" | "any" | "count"))
            })
        {
            return Some(
                "Write the generator without brackets, as in `sum(1 for o in c.xs if ...)`; count \
                 a row's list with `len(c.xs)`."
                    .to_owned(),
            );
        }
        if ty == p::COMMA
            && [index - 4, index - 6].into_iter().any(|at| {
                // `count_distinct((a, b))`, `len(set((o.a, o.b) for o in group))`:
                // a tuple of `a` or `o.a` and more in a call's parentheses.
                let words: Vec<String> = py_slice(self.tokens, at.max(0), (at + 3).max(0))
                    .iter()
                    .map(|item| lower(item.text_or_empty()))
                    .collect();
                words == ["count_distinct", "(", "("] || words == ["set", "(", "("]
            })
        {
            return Some(
                "Write `count_distinct(a, b)` for the distinct combinations of several columns."
                    .to_owned(),
            );
        }
        if self.from_parenthesis(recognizer, token) {
            return Some(FROM_HINT.to_owned());
        }
        if self.subquery(token) {
            return Some(SUBQUERY_HINT.to_owned());
        }
        if previous_is(p::LPAREN) && before.is_some_and(|item| item.token_type == p::VALUES) {
            return Some(
                "A VALUES body has a typed header, `values(id: Int, label: Text | None):`, and \
                 one row per line below it."
                    .to_owned(),
            );
        }
        if rule == p::RULE_qualifyClause && (previous_is(p::QUALIFY) || previous_is(p::COLON)) {
            // Unlike the other clause headers, `qualify:` takes only a block.
            return Some(
                "Write the `qualify:` condition in an indented block on the next line.".to_owned(),
            );
        }
        if let Some(previous) = previous
            && is_block_header(previous.token_type)
            && !*py_get(self.parenthesized(), index)
        {
            // A header word (the `select`, `group`, `order` or `partition`
            // before `distinct` or `by`) heads a clause only where it starts
            // a line, not inside an expression, as in `(select ...)`.
            let header = if matches!(previous.token_type, p::BY | p::DISTINCT) {
                before
            } else {
                Some(previous)
            };
            if let Some(header) = header {
                let ahead = self.token(index_of(header) - 1);
                if ahead.is_none_or(|ahead| is_layout(ahead.token_type)) {
                    return Some(
                        "A clause lists its items on its header line, or in an indented block \
                         after ':'."
                            .to_owned(),
                    );
                }
            }
        }
        if previous.is_some_and(|item| lower(item.text_or_empty()) == "case") {
            return Some(CASE_HINT.to_owned());
        }
        // SQL says behind the type of a field or a column whether it holds NULL. The parser reads
        // the `not` of the lowercase `not null` itself.
        let null = |item: &Token| lower(item.text_or_empty()) == "null";
        let typed = matches!(rule, p::RULE_fieldDefinition | p::RULE_changeColumn)
            && expected.contains(&p::NEWLINE);
        let not = ty == p::IDENTIFIER && lower(text) == "not" && following.is_some_and(null);
        if rule == p::RULE_nullabilityModifier && previous_is(p::NOT) || typed && not {
            return Some(NOT_NULL_HINT.to_owned());
        }
        if typed && null(token) {
            return Some("Write `T | None`.".to_owned());
        }
        if ty == p::IDENTIFIER {
            let lowered = lower(text);
            // `collect` is a word only in a Collect item (D71.01), so `Collect`
            // keeps the message it had before that word existed.
            if lowered != text && lowered != "collect" && {
                let literal = format!("'{lowered}'");
                p::LITERAL_NAMES.contains(&literal.as_str())
                    || holds_keyword(expected, &literal)
                    // An import or export line without parentheses has no expected words.
                    || MODULE_ITEM_CONTEXTS.contains(&rule)
                        && matches!(lowered.as_str(), "constant" | "model")
            } {
                if let Some(modern) = retired_word(&lowered) {
                    return modern.map(|modern| format!("Write `{modern}`."));
                }
                return Some(format!("Keywords are lowercase: write `{lowered}`."));
            }
            if lowered == "with" && !line_start {
                // A common table expression starts a line; a WITH later in a
                // line, as in `with time zone`, is other SQL.
                return None;
            }
            if let Some(hint) = word_hint(&lowered) {
                return Some(hint.to_owned());
            }
        }
        if previous.is_some_and(|item| {
            item.token_type == p::IDENTIFIER && lower(item.text_or_empty()) == "not"
        }) {
            // `NOT b` reads as the name NOT, and a word after it.
            return Some("Keywords are lowercase: write `not`.".to_owned());
        }
        // D71.01: a select line that goes wrong right after the word `collect`
        // points to the Collect item, unless a hint above explains the token.
        if previous_is(p::COLLECT) && rule == p::RULE_selectLine {
            return Some(
                "A Collect read is a whole select item: `name = collect relation`.".to_owned(),
            );
        }
        if self.asof_kind_slot(token) {
            return Some(ASOF_KIND_HINT.to_owned());
        }
        None
    }

    /// `_append`, with the way that `message` names.
    fn append(&mut self, token: &Token, message: String, way: Option<SyntaxWay>) {
        let (mut line, mut column) = (token.line, token.column + 1);
        if matches!(token.token_type, p::DEDENT | p::EOF) {
            // Synthetic block ends sit at the next line's token or past the
            // last line; point just after the last source token instead.
            let mut index = index_of(token) - 1;
            while index >= 0 && is_layout(py_get(self.tokens, index).token_type) {
                index -= 1;
            }
            if index >= 0 {
                let last = py_get(self.tokens, index);
                line = last.line;
                column = last.column + last.text_or_empty().chars().count() as i64 + 1;
            }
        }
        let at = |line, column, end: Option<(i64, i64)>| {
            Arc::new(SourceLocation::new(
                self.path.clone(),
                line,
                column,
                end.map(|end| end.0),
                end.map(|end| end.1),
            ))
        };
        let mut diagnostic = Arc::new(Diagnostic::new(
            "PIE-P1000",
            Severity::Error,
            message,
            at(line, column, None),
            (way.as_ref())
                .filter(|way| way.whole)
                .map(|way| PyStr::from(sentence(&way.text))),
        ));
        if let Some((first, last, text)) = way.and_then(|way| way.edit)
            && let (Some(first), Some(last)) = (self.tokens.get(first), self.tokens.get(last))
        {
            let end = last.column + last.text_or_empty().chars().count() as i64 + 1;
            let place = at(first.line, first.column + 1, Some((last.line, end)));
            diagnostic = diagnostic.with_fix(format!("Write {text}"), place, text);
        }
        self.errors.push((index_of(token), diagnostic));
    }
}

/// A way as a sentence of its own.
pub fn sentence(way: &str) -> String {
    let mut letters = way.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    format!(
        "{}{}.",
        first.map_or_else(String::new, String::from),
        letters.as_str()
    )
}

/// Whether `token` is `word` in any letter case, as SQL writes its keywords.
fn is_word(token: &Token, word: &str) -> bool {
    lower(token.text_or_empty()) == word
}

/// `str.lower()`.
fn lower(text: &str) -> String {
    let lowered = pyvalue::unicode::lower(&PyStr::from(text));
    lowered
        .as_str()
        .expect("the lowercase of a str without surrogates has none")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reprs_match_the_oracle() {
        let location = Arc::new(SourceLocation::new(Some("a/b".into()), 1, 2, None, Some(5)));
        let diagnostic = Diagnostic::new(
            "PIE-P1000",
            Severity::Error,
            "it's \"x\"\n\u{0}é",
            location,
            None,
        );
        assert_eq!(
            diagnostic.repr(),
            "Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, \
             message='it\\'s \"x\"\\n\\x00é', location=SourceLocation(path='a/b', line=1, \
             column=2, end_line=None, end_column=5), suggestion=None)"
        );
        assert_eq!(Severity::Warning.repr(), "<Severity.WARNING: 'warning'>");
        assert_eq!(Severity::Warning.to_string(), "warning");
        assert!(Severity::Error < Severity::Warning);
        assert_eq!(ParseCancelled.to_string(), "");
        let error = AstBuildError::new("m'x", 3, 4);
        assert_eq!(
            (error.repr(), error.to_string()),
            ("AstBuildError(\"m'x\")".to_owned(), "m'x".to_owned())
        );
    }

    #[test]
    fn source_path_matches_pathlib() {
        // (text, str(PurePosixPath(text)), str(PureWindowsPath(text))) from the oracle
        // interpreter; `Path` is the platform's.
        for (text, posix, windows) in [
            ("", ".", "."),
            (".", ".", "."),
            ("./a", "a", "a"),
            ("a//b/", "a/b", r"a\b"),
            ("//a", "//a", r"\\a"),
            ("///a", "/a", r"\\\a"),
            ("a/./b/../c", "a/b/../c", r"a\b\..\c"),
            ("/", "/", r"\"),
            ("//", "//", r"\\"),
            ("///", "/", r"\\\"),
        ] {
            let path = if cfg!(windows) { windows } else { posix };
            assert_eq!(
                source_path(Some(StrOrPath::Path(&PyStr::from(text))))
                    .as_ref()
                    .and_then(PyStr::as_str),
                Some(path),
                "{text:?}"
            );
            assert_eq!(posix_path_str(text), posix, "{text:?}");
            let pure = pyvalue::path::PureWindowsPath::new(&pyvalue::PyStr::from(text));
            assert_eq!(pure.to_pystr().as_str(), Some(windows), "{text:?}");
            assert_eq!(
                source_path(Some(StrOrPath::Str(&PyStr::from(text))))
                    .as_ref()
                    .and_then(PyStr::as_str),
                Some(text)
            );
        }
        assert_eq!(source_path(None), None);
    }

    #[test]
    fn helpers_match_the_oracle() {
        let location = Arc::new(SourceLocation::new(Some("p".into()), 1, 1, None, None));
        let diagnostic = |code: &str, severity, message: String| {
            Arc::new(Diagnostic::new(
                code,
                severity,
                message,
                Arc::clone(&location),
                None,
            ))
        };
        let replaced = with_unjoined_pipe_hints(&[
            diagnostic(
                "PIE-P1000",
                Severity::Error,
                format!("Unexpected x. {PIPE_HINT}"),
            ),
            diagnostic("PIE-S1", Severity::Error, format!("y {PIPE_HINT}")),
            diagnostic("PIE-P1000", Severity::Warning, format!("{PIPE_HINT} z")),
            diagnostic("PIE-P1000", Severity::Warning, PIPE_HINT.to_owned()),
        ]);
        let messages: Vec<&str> = replaced
            .iter()
            .map(|item| item.message.as_str().unwrap())
            .collect();
        assert_eq!(
            messages,
            [
                "Unexpected x. String concatenation with `||` is not supported yet.",
                "y Write `concat(a, b)` to join Text, or `or` for a condition.",
                "Write `concat(a, b)` to join Text, or `or` for a condition. z",
                "String concatenation with `||` is not supported yet.",
            ]
        );
        assert_eq!(
            quoted_source_text("a\tb\n\r\u{0}\u{1f}\u{7f}\u{80}\u{9f}\u{200e}\u{feff}\u{a0}é😀"),
            "'a\\tb\\n\\r\\x00\\x1f\\x7f\\u0080\\u009f\\u200e\\ufeff\u{a0}é😀'"
        );
        let mut listener =
            DiagnosticErrorListener::new(Some(StrOrPath::Str(&PyStr::from("f.pietto"))));
        listener.syntax_error(3, 4, "token recognition error at: '$'");
        assert_eq!(
            listener.diagnostics[0].repr(),
            "Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, message=\"token \
             recognition error at: '$'\", location=SourceLocation(path='f.pietto', line=3, \
             column=5, end_line=None, end_column=None), suggestion=None)"
        );
        let token = |token_type, text: &str| Token {
            token_type,
            text: Some(text.to_owned()),
            line: 1,
            column: 0,
            token_index: None,
        };
        let concat = [
            token(p::DEF, "def"),
            token(p::IDENTIFIER, "concat"),
            token(p::LPAREN, "("),
        ];
        assert!(declares_concat(&concat));
        assert!(!declares_concat(&concat[..2]));
    }
}
