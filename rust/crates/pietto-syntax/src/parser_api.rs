//! Mirror of `pietto.parser_api` (`src/pietto/parser_api.py`, Pietto 191f0eed):
//! the token pipeline of `_parse_source` (budgets, lexical diagnostics,
//! parenthesis joining, INDENT/DEDENT injection, constant marking), then the
//! parse, the first error per declaration, misplaced steps, header and
//! modern-spelling refusals, the AST build and the PIE-P1009 warnings.
//!
//! The parser is the hand-written route (spike b1 with H1, `probes/h1`): it
//! reproduces ANTLR's tokens, trees and recovery diagnostics, not its mechanics.
#![cfg_attr(not(test), deny(clippy::panic, clippy::unwrap_used))]

use crate::ast_builder::B;
use crate::cst::{Ch, Cst, NO_PARENT, Node};
use crate::indentation::{
    IndentationResult, find_leading_tab_diagnostics, inject_indentation, join_parenthesized_lines,
};
use crate::json::J;
use crate::lexer::{Tok, lex};
use crate::parser::{Fail, FailKind, parse, parse_h1};
use crate::sets::{DECL_KINDS, IDENT, NAME};
use crate::tokens::*;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Id, Script};
use pietto_diag::errors::{
    Diagnostic, NOT_NULL_HINT, Recognizer, Severity, SourceLocation, StrOrPath,
    SyntaxErrorReporter, Token, TokenSet, sentence, source_path,
};
use pietto_diag::generated::pietto_parser as p;
use pietto_diag::python_words::{CAST, brace_way};
use pyvalue::decimal::PyDecimal;

/// py: `parser_api.py:45`
pub const _MAX_SOURCE_UTF8_BYTES: usize = 1_048_576;
/// py: `parser_api.py:46`
pub const _MAX_NON_EOF_TOKENS: usize = 200_000;

/// The most expressions that the nested comparison chains of one file or project write again.
pub const MAX_CHAIN_EXPRESSIONS: usize = 200_000;

/// py: `parser_api.py:75` — the AST and structured diagnostics of a parse.
///
/// `nodes` is the arena `ast` names (blueprint 3.6). `source` is the text
/// `parse_file` read; like Python's `compare=False` field it is not part of
/// the result's identity.
#[derive(Clone, Debug)]
pub struct ParseResult {
    pub changes: Vec<crate::change::Change>,
    pub ast: Option<Id<Script>>,
    pub nodes: Ast,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    pub source: Option<String>,
}

/// Why `parse_file` read no source: `OSError` or `UnicodeDecodeError`, whose
/// `str()` the CLI prints.
#[derive(Debug)]
pub enum ReadError {
    Os(std::io::Error),
    Decode(pyvalue::PyError),
    /// `os.fsencode`'s `UnicodeEncodeError` for the path.
    Encode(pyvalue::PyError),
}

/// The keyword arguments of `_parse_contained` that choose a reading:
/// `modern` (else the 0.1.4 legacy reader), `admit` (refuse retired spellings
/// and warn on `--`; it applies to a modern reading only) and `header` (py:
/// `header_lines` given: admit the retired header lines, which only `migrate`
/// reads; a successful parse's tree carries them as [`ParseTree::headers`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub modern: bool,
    pub admit: bool,
    pub header: bool,
}

impl Reading {
    /// `parse_source`'s reading.
    pub const MODERN: Reading = Reading {
        modern: true,
        admit: true,
        header: false,
    };
    /// `_parse_legacy_source`'s reading.
    pub const LEGACY: Reading = Reading {
        modern: false,
        admit: true,
        header: false,
    };
}

/// A successful parse's tree (py: the `ParserRuleContext` `_parse_contained`
/// appends to `trees`), with the parser's tokens it indexes (after INDENT and
/// DEDENT injection and constant marking; offsets in code points) and the
/// source without its BOM. The root is node [`ParseTree::ROOT`].
#[derive(Debug)]
pub struct ParseTree {
    pub nodes: Vec<Node>,
    pub tokens: Vec<Tok>,
    pub source: String,
    /// py: `header_lines`: the keyword and value token of each retired header
    /// line, which `_take_header_lines` removed from `tokens`.
    pub headers: Vec<(Tok, Tok)>,
}

impl ParseTree {
    pub const ROOT: u32 = 1;
    pub fn cst(&self) -> Cst<'_> {
        Cst {
            nodes: &self.nodes,
            t: &self.tokens,
            src: &self.source,
        }
    }
}

/// py: `parser_api.py:85` — parse modern source.
pub fn parse_source(source: &str, path: Option<StrOrPath<'_>>) -> ParseResult {
    _parse_contained(source, path, Reading::MODERN, None)
}

/// [`parse_source`] of one file of a project, whose files start with one count of
/// [`MAX_CHAIN_EXPRESSIONS`] and take what they write again from it.
pub fn parse_project_source(
    source: &str,
    path: Option<StrOrPath<'_>>,
    chain_expressions_left: &mut usize,
) -> ParseResult {
    let path = source_path(path);
    contained(source, path, Reading::MODERN, None, chain_expressions_left)
}

/// `parse_source(source).diagnostics` of a Python `str` (`pietto._native.parse_source`).
/// The parser reads a Rust `str`, so each lone surrogate is read as a private-use character
/// that `source` does not hold, then put back in the messages and suggestions: the grammar
/// names no class of non-ASCII characters, neither is a space, a control or an invisible
/// mark, and both are one column and three `surrogatepass` bytes, so the parse is the same.
/// `None` when the private-use area has no character left to stand in.
pub fn parse_source_diagnostics(
    source: &pyvalue::PyStr,
    path: Option<StrOrPath<'_>>,
) -> Option<Vec<Arc<Diagnostic>>> {
    if let Some(text) = source.as_str() {
        return Some(parse_source(text, path).diagnostics);
    }
    let held: std::collections::BTreeSet<u32> = source.code_points().collect();
    let mut free = (0xE000..=0xF8FF_u32).filter(|cp| !held.contains(cp));
    let mut stand_in = std::collections::BTreeMap::new();
    for &cp in held.range(0xD800..=0xDFFF) {
        stand_in.insert(cp, free.next()?);
    }
    let text: String = source
        .code_points()
        .map(|cp| char::from_u32(stand_in.get(&cp).copied().unwrap_or(cp)))
        .collect::<Option<_>>()?;
    let back: std::collections::BTreeMap<u32, u32> =
        stand_in.into_iter().map(|(cp, sub)| (sub, cp)).collect();
    let restore = |text: &pyvalue::PyStr| -> pyvalue::PyStr {
        text.code_points()
            .map(|cp| back.get(&cp).copied().unwrap_or(cp))
            .collect()
    };
    let diagnostics = parse_source(&text, path).diagnostics;
    Some(
        diagnostics
            .iter()
            .map(|d| {
                Arc::new(Diagnostic {
                    message: restore(&d.message),
                    suggestion: d.suggestion.as_ref().map(restore),
                    ..Diagnostic::clone(d)
                })
            })
            .collect(),
    )
}

/// py: `parser_api.py:91` — read old spelling only for migration and precise
/// refusal diagnostics.
pub fn _parse_legacy_source(source: &str, path: Option<StrOrPath<'_>>) -> ParseResult {
    _parse_contained(source, path, Reading::LEGACY, None)
}

/// py: `parser_api.py:97` — the successful legacy (or, with `modern`, modern
/// unadmitted) tree with its original token offsets.
pub fn _parse_migration_source(
    source: &str,
    path: Option<StrOrPath<'_>>,
    modern: bool,
) -> (ParseResult, Option<ParseTree>) {
    let mut trees = Vec::new();
    let reading = Reading {
        modern,
        admit: false,
        header: false,
    };
    let result = _parse_contained(source, path, reading, Some(&mut trees));
    let tree = trees.pop().filter(|_| result.ast.is_some());
    (result, tree)
}

/// py: `parser_api.py:113` — the parse under `reading`; a successful parse
/// appends its tree to `trees`.
pub fn _parse_contained(
    source: &str,
    path: Option<StrOrPath<'_>>,
    reading: Reading,
    trees: Option<&mut Vec<ParseTree>>,
) -> ParseResult {
    let path = source_path(path);
    contained(source, path, reading, trees, &mut { MAX_CHAIN_EXPRESSIONS })
}

/// py: `parser_api.py:892` — read and parse a UTF-8 Pietto source file; the
/// path is a `pathlib.Path` built from `path`.
pub fn parse_file(path: &pyvalue::PyStr) -> Result<ParseResult, ReadError> {
    parse_file_with_trees(path, None)
}

/// Keep the authored syntax, when requested, from the same bounded read and parse.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn parse_file_with_trees(
    path: &pyvalue::PyStr,
    trees: Option<&mut Vec<ParseTree>>,
) -> Result<ParseResult, ReadError> {
    let Some(source) = read_bounded(path)? else {
        return Ok(size_failure_result(path));
    };
    let path = source_path(Some(StrOrPath::Path(path)));
    let mut left = MAX_CHAIN_EXPRESSIONS;
    let mut parsed = contained(&source, path, Reading::MODERN, trees, &mut left);
    parsed.source = Some(source);
    Ok(parsed)
}

/// The bounded UTF-8 read that `parse_file`, `format_file` and `migrate_file`
/// share: `None` when the file holds more than `_MAX_SOURCE_UTF8_BYTES`.
pub fn read_bounded(path: &pyvalue::PyStr) -> Result<Option<String>, ReadError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(pyvalue::os::fsencode(path).map_err(ReadError::Encode)?)
        .and_then(|file| {
            file.take(_MAX_SOURCE_UTF8_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(ReadError::Os)?;
    if bytes.len() > _MAX_SOURCE_UTF8_BYTES {
        return Ok(None);
    }
    String::from_utf8(bytes).map(Some).map_err(|error| {
        let bytes = error.into_bytes();
        ReadError::Decode(
            pyvalue::codec::decode_utf8(&bytes, pyvalue::codec::Errors::Strict)
                .expect_err("std and CPython agree on UTF-8 validity"),
        )
    })
}

/// py: `_budget_failure(code="PIE-P1006", ...)` for the file at `path` (a `pathlib.Path`).
pub fn size_failure_result(path: &pyvalue::PyStr) -> ParseResult {
    result(
        Outcome::failed(vec![size_failure()]),
        source_path(Some(StrOrPath::Path(path))),
    )
}

fn size_failure() -> Diag {
    Diag::err(
        "PIE-P1006",
        format!(
            "Source exceeds the maximum supported size of {_MAX_SOURCE_UTF8_BYTES} UTF-8 bytes."
        ),
        1,
        1,
    )
}

/// `_parse_contained` once the path is `source_path`'s. A Rust `str` holds no
/// lone surrogate, so its UTF-8 length is the `surrogatepass` count.
fn contained(
    source: &str,
    path: Option<pyvalue::PyStr>,
    reading: Reading,
    trees: Option<&mut Vec<ParseTree>>,
    chain_expressions_left: &mut usize,
) -> ParseResult {
    if source.len() > _MAX_SOURCE_UTF8_BYTES {
        return result(Outcome::failed(vec![size_failure()]), path);
    }
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    #[cfg(feature = "forge-float-literals")]
    let float_literals = crate::forge_float_literals::reads();
    let parse = move || {
        #[cfg(feature = "forge-float-literals")]
        let _reads = float_literals.then(crate::forge_float_literals::read);
        let mut outcome = _parse_source(
            path.as_ref(),
            source.to_owned(),
            Some(chain_expressions_left),
            reading,
        );
        if let (Some(trees), Some(nodes)) = (trees, outcome.tree.take()) {
            trees.push(ParseTree {
                nodes,
                tokens: outcome.ptoks.take().expect("a tree has its tokens"),
                source: std::mem::take(&mut outcome.src),
                headers: std::mem::take(&mut outcome.headers),
            });
        }
        result(outcome, path)
    };
    on_parse_stack(parse)
}

/// py: the parse runs on a fresh thread, so the depth it reaches never depends on the caller's stack.
/// It needs none on a command's stack, which is as large, and every parse in `run` is on its one
/// thread, for a caller with many small sources. With no room for a thread it runs on the caller's
/// own stack.
pub fn on_parse_stack<T: Send>(run: impl FnOnce() -> T + Send) -> T {
    pyvalue::threading::on_stack(PARSE_STACK_BYTES, run)
}

/// The parse thread's stack: room for [`crate::parser::MAX_RULE_DEPTH`] and for
/// the AST writer and codec, which recurse with the AST's depth (a 200,000-token
/// `x + x + ...` folds to about 100,000 levels).
const PARSE_STACK_BYTES: usize = 512 << 20;

fn result(outcome: Outcome, path: Option<pyvalue::PyStr>) -> ParseResult {
    let diagnostics = outcome
        .diags
        .iter()
        .map(|d| {
            let end = d
                .end
                .map(|(line, column)| (i64::from(line), i64::from(column)));
            let at = |(line, column): (i64, i64), end: Option<(i64, i64)>| {
                Arc::new(SourceLocation::new(
                    path.clone(),
                    line,
                    column,
                    end.map(|e| e.0),
                    end.map(|e| e.1),
                ))
            };
            let diagnostic = Arc::new(Diagnostic::new(
                d.code,
                if d.warning {
                    Severity::Warning
                } else {
                    Severity::Error
                },
                d.message.clone(),
                at((d.line.into(), d.column.into()), end),
                d.suggestion.clone().map(pyvalue::PyStr::from),
            ));
            match d.fix.as_deref() {
                Some(Written { text, from, to }) => {
                    let [from, to] = [from, to].map(|at| (at.0.into(), at.1.into()));
                    diagnostic.with_fix(format!("Write {text}"), at(from, Some(to)), text)
                }
                None => diagnostic,
            }
        })
        .collect();
    // shortcut: the builder writes a pietto-ast-1 document value and the codec reads it into the arena; build the arena directly when parse time matters.
    let (nodes, root) = match &outcome.ast {
        None => (Ast::new(), None),
        Some(tree) => {
            let (nodes, root) = pietto_ast::codec::decode_value(&crate::json::ast_value(tree))
                .expect("the builder writes nodes their __post_init__ accepts");
            (nodes, root)
        }
    };
    let ast = root.map(|raw| nodes.cast::<Script>(raw).expect("the root is a Script"));
    ParseResult {
        changes: outcome.changes,
        ast,
        nodes,
        diagnostics,
        source: None,
    }
}

/// A diagnostic before its path is attached (`Diagnostic` less the location's path).
#[derive(Clone, Debug)]
pub struct Diag {
    pub code: &'static str,
    pub warning: bool,
    pub message: pyvalue::PyStr,
    pub line: u32,
    pub column: u32,
    pub end: Option<(u32, u32)>,
    pub suggestion: Option<String>,
    pub fix: Option<Box<Written>>,
}

/// What a quick fix writes, and the start and the end of what it replaces.
#[derive(Clone, Debug)]
pub struct Written {
    text: String,
    from: (u32, u32),
    to: (u32, u32),
}

impl Diag {
    pub fn err(
        code: &'static str,
        message: impl Into<pyvalue::PyStr>,
        line: u32,
        column: u32,
    ) -> Diag {
        Diag {
            code,
            warning: false,
            message: message.into(),
            line,
            column,
            end: None,
            suggestion: None,
            fix: None,
        }
    }
    pub fn at(code: &'static str, message: impl Into<pyvalue::PyStr>, t: &Tok) -> Diag {
        Diag::err(code, message, t.line, t.col + 1)
    }
    pub fn with_suggestion(mut self, s: impl Into<String>) -> Diag {
        self.suggestion = Some(s.into());
        self
    }
}

/// One parse's stages: raw tokens, the parser's token list, the AST tree
/// and the diagnostics.
pub struct Outcome {
    pub changes: Vec<crate::change::Change>,
    /// Raw lexer tokens (None when nothing was lexed) and the budget flag.
    pub lex: Option<Vec<Tok>>,
    pub budget_exceeded: bool,
    /// The parser's token list, when the parse reached the parser.
    pub ptoks: Option<Vec<Tok>>,
    /// The retired header lines taken from the front of `ptoks`.
    pub headers: Vec<(Tok, Tok)>,
    pub src: String,
    pub ast: Option<J>,
    /// The parse tree, once the AST is built.
    pub tree: Option<Vec<Node>>,
    pub diags: Vec<Diag>,
}

impl Outcome {
    fn failed(diags: Vec<Diag>) -> Outcome {
        Outcome {
            lex: None,
            budget_exceeded: false,
            ptoks: None,
            headers: Vec::new(),
            src: String::new(),
            changes: Vec::new(),
            ast: None,
            tree: None,
            diags,
        }
    }
}

/// py: `parser_api.py:881` — order by line, column and code (a stable sort).
pub fn source_ordered(mut d: Vec<Diag>) -> Vec<Diag> {
    d.sort_by(|a, b| (a.line, a.column, a.code).cmp(&(b.line, b.column, b.code)));
    d
}

pub fn is_layout(ty: u16) -> bool {
    ty == EOF || ty == NEWLINE || ty == INDENT || ty == DEDENT
}

fn is_zs(c: char) -> bool {
    matches!(
        c as u32,
        0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
    )
}

/// py: `parser_api.py:806`
pub fn is_indentation_character(t: &Tok, src: &str) -> bool {
    indentation_character(t, src).is_some()
}

fn indentation_character(t: &Tok, src: &str) -> Option<char> {
    if t.ty != UNKNOWN {
        return None;
    }
    t.text(src)
        .chars()
        .next()
        .filter(|&c| c == '\u{b}' || c == '\u{c}' || is_zs(c))
}

/// py: `parser_api.py:237`; without `build`, the count of the nested chains' expressions left
/// ([`MAX_CHAIN_EXPRESSIONS`]), it stops once the parser has its tokens.
pub fn _parse_source(
    path: Option<&pyvalue::PyStr>,
    src: String,
    build: Option<&mut usize>,
    reading: Reading,
) -> Outcome {
    let lexed = lex(&src, _MAX_NON_EOF_TOKENS);
    if let Some(t) = lexed.over_budget {
        return Outcome {
            lex: Some(Vec::new()),
            budget_exceeded: true,
            ptoks: None,
            headers: Vec::new(),
            changes: Vec::new(),
            ast: None,
            tree: None,
            diags: vec![Diag::at(
                "PIE-P1007",
                format!(
                    "Token count exceeds the maximum supported limit of {} non-EOF tokens.",
                    _MAX_NON_EOF_TOKENS
                ),
                &t,
            )],
            src,
        };
    }
    let mut raw = lexed.tokens;
    if !reading.modern {
        for t in raw.iter_mut() {
            if matches!(
                t.text(&src),
                "None" | "True" | "False" | "having" | "any" | "for"
            ) {
                t.ty = IDENTIFIER;
            }
        }
    }
    let mut diagnostics = find_leading_tab_diagnostics(&src);
    let mut causes: Vec<Diag> = Vec::new();
    // The tokens as a message reads them, once a brace asks for them.
    let mut shown: Option<Vec<Token>> = None;
    let mut line = 0;
    let mut closed = Vec::new();
    for (i, t) in raw.iter().enumerate() {
        if is_layout(t.ty) {
            line = i + 1;
        }
        if t.ty == LBRACE
            && closed.last().is_none_or(|&close| close < i)
            && let Some((way, close)) = brace_way(
                shown.get_or_insert_with(|| diag_tokens(&raw, &src)),
                i,
                line,
            )
        {
            let hint = sentence(&way.text);
            let mut cause = Diag::at("PIE-P1005", format!("Unexpected '{{'. {hint}"), t);
            if way.whole {
                cause = cause.with_suggestion(hint);
            }
            cause.fix = way.edit.map(|(first, last, text)| {
                let (first, last) = (&raw[first], &raw[last]);
                Box::new(Written {
                    text,
                    from: (first.line, first.col + 1),
                    to: (last.line, last.col + 2),
                })
            });
            causes.push(cause);
            closed.extend(close);
        } else if (t.ty == LBRACE || t.ty == RBRACE) && closed.last().is_none_or(|&close| close < i)
        {
            causes.push(
                Diag::at(
                    "PIE-P1005",
                    "Braces are not supported as Pietto block delimiters.",
                    t,
                )
                .with_suggestion("Use a colon followed by an indented block."),
            );
        }
    }
    for (i, t) in raw.iter().enumerate() {
        if (i == 0 || raw[i - 1].ty == NEWLINE)
            && let Some(c) = indentation_character(t, &src)
        {
            causes.push(Diag::at(
                "PIE-P1000",
                format!(
                    "Unexpected character U+{:04X} in indentation; indent with spaces.",
                    u32::from(c)
                ),
                t,
            ));
        }
    }
    let mut work = raw.clone();
    let mut unterminated: Vec<(u32, u32)> = Vec::new();
    for t in work.iter_mut() {
        if t.ty == UNTERMINATED_STRING {
            causes.push(Diag::at(
                "PIE-P1000",
                "Unterminated string literal; close it with a matching quote on the same line.",
                t,
            ));
            unterminated.push((t.line, t.col));
            t.ty = STRING;
        }
    }
    let IndentationResult {
        tokens: joined,
        diagnostics: jdiags,
    } = join_parenthesized_lines(&work);
    if !jdiags.is_empty() {
        let mut all = diagnostics;
        all.extend(causes);
        for d in jdiags {
            let blocked = unterminated
                .iter()
                .any(|&(l, c)| (l, c + 1) > (d.line, d.column) && l == d.line);
            if !blocked {
                all.push(d);
            }
        }
        return Outcome {
            lex: Some(raw),
            budget_exceeded: false,
            ptoks: None,
            headers: Vec::new(),
            changes: Vec::new(),
            ast: None,
            tree: None,
            diags: source_ordered(all),
            src,
        };
    }
    let IndentationResult {
        tokens: mut out,
        diagnostics: indentation,
    } = inject_indentation(&joined, &src);
    causes.extend(indentation);
    diagnostics.extend(causes.iter().cloned());
    let headers = _take_header_lines(&mut out, &src);
    // declaration starts and constant names
    let starts: Vec<usize> = (0..out.len())
        .filter(|&i| {
            let t = &out[i];
            t.col == 0
                && !is_layout(t.ty)
                && !is_indentation_character(t, &src)
                && (i == 0 || is_layout(out[i - 1].ty))
        })
        .collect();
    for &s in &starts {
        if out[s].ty != IDENTIFIER || out[s + 1].ty != COLON {
            continue;
        }
        let mut i = s + 2;
        let mut depth = 0i64;
        while !is_layout(out[i].ty) {
            let k = out[i].ty;
            depth += (k == LPAREN) as i64 - (k == RPAREN) as i64;
            if k == ASSIGN && depth == 0 {
                out[s].ty = CONSTANT_NAME;
                break;
            }
            i += 1;
        }
    }
    contextual_blocks(&mut out, &src);
    let mut outcome = Outcome {
        lex: Some(raw),
        budget_exceeded: false,
        ptoks: Some(out),
        headers,
        changes: Vec::new(),
        ast: None,
        tree: None,
        diags: Vec::new(),
        src,
    };
    if let Some(chain_expressions_left) = build {
        finish(
            path,
            &mut outcome,
            diagnostics,
            causes,
            starts,
            reading,
            chain_expressions_left,
        );
    } else {
        outcome.diags = source_ordered(diagnostics);
    }
    outcome
}

// ---- misplaced steps (parser_api._misplaced_steps) --------------------------
/// The first token of each step out of its body's order, and whether that body is a check's.
fn _misplaced_steps(c: &Cst, root: u32) -> Vec<(u32, bool)> {
    let mut out = Vec::new();
    let mut pending = vec![root];
    'walk: while let Some(n) = pending.pop() {
        let r = c.rule_of(n);
        if r == RULE_tableBody || r == RULE_checkBody {
            let check = r == RULE_checkBody;
            // Only a body whose steps ended where its later clauses begin.
            let ended = if r == RULE_tableBody {
                c.rule(n, RULE_letClause).is_some()
                    || c.rule(n, RULE_groupByClause).is_some()
                    || c.rule(n, RULE_selectClause).is_some()
            } else {
                c.tok(n, ENSURE).is_some()
            };
            if !ended {
                continue;
            }
            let mut steps: Vec<u32> = Vec::new();
            let mut window = false;
            let mut from = 0;
            for s in c.rules(n, RULE_relationStep) {
                let start = c.n(s).start;
                if steps.last().is_some_and(|&last| start <= c.n(last).start) {
                    continue;
                }
                steps.push(s);
                // A JOIN after a named window takes precedence. Only the
                // steps after the final JOIN participate in the WHERE check.
                if c.rule(s, RULE_joinClause).is_some() {
                    if window {
                        out.push((start, check));
                        continue 'walk;
                    }
                    from = steps.len();
                }
                window = window || c.rule(s, RULE_namedWindowDeclaration).is_some();
            }
            let mut where_ = false;
            for &s in &steps[from..] {
                if where_ {
                    out.push((c.n(s).start, check));
                    continue 'walk;
                }
                where_ = c.rule(s, RULE_whereClause).is_some();
            }
            if where_ && let Some(l) = c.rule(n, RULE_letClause) {
                out.push((c.n(l).start, check));
            }
        } else if matches!(
            r,
            RULE_script
                | RULE_definition
                | RULE_tableDefinition
                | RULE_queryDefinition
                | RULE_letRelationDefinition
                | RULE_checkRuleDefinition
        ) {
            for k in c.n(n).kids.iter().rev() {
                if let Ch::N(x) = k {
                    pending.push(*x);
                }
            }
        }
    }
    out
}

// ---- modern spelling admission (_syntax_admission.modern_spelling_diagnostics) ----
fn _first_parenthesis(c: &Cst, n: Option<u32>) -> Option<u32> {
    let mut pending = match n {
        None => vec![],
        Some(n) => vec![n],
    };
    while let Some(x) = pending.pop() {
        let node = c.n(x);
        if node.rule == RULE_primaryExpression
            && let Some(Ch::T(k)) = node.kids.first()
            && c.tk_text(*k) == "("
        {
            return Some(*k);
        }
        for k in node.kids.iter().rev() {
            if let Ch::N(y) = k {
                pending.push(*y);
            }
        }
    }
    None
}
fn is_root(c: &Cst, n: u32) -> bool {
    n == NO_PARENT || c.n(n).rule == u16::MAX
}
fn _retired_literal_suggestion(c: &Cst, n: u32, literal: &str) -> String {
    if literal != "null" {
        return format!("Use {}.", if literal == "true" { "True" } else { "False" });
    }
    let mut comp = c.n(n).parent;
    while !is_root(c, comp) {
        let r = c.rule_of(comp);
        if r == RULE_comparisonExpression || r == RULE_qualifyComparisonExpression {
            break;
        }
        comp = c.n(comp).parent;
    }
    if is_root(c, comp) {
        return "Use None.".into();
    }
    let lit = c.n(n).start;
    let operators = c.rules(comp, RULE_comparisonOperator);
    let operands = if c.rule_of(comp) == RULE_comparisonExpression {
        c.rules(comp, RULE_additiveExpression)
    } else {
        c.rules(comp, RULE_qualifyAdditiveExpression)
    };
    let matches = operands
        .iter()
        .any(|&o| c.n(o).start == lit && c.n(o).end == lit + 1);
    if operators.len() != 1 || !matches {
        return "Use None.".into();
    }
    match c.text(operators[0]).as_str() {
        "==" => "Write 'is None'.".into(),
        "!=" => "Write 'is not None'.".into(),
        _ => "Use None.".into(),
    }
}

fn modern_spelling_diagnostics(c: &Cst, root: u32) -> Vec<Diag> {
    let mut out: Vec<Diag> = Vec::new();
    let mut pending = vec![root];
    while let Some(n) = pending.pop() {
        let node = c.n(n);
        let kind = node.rule;
        let terms = c.toks_text(n);
        let first = terms.first().copied();
        let find = |word: &str| {
            terms
                .iter()
                .find_map(|&(k, text)| (text == word).then_some(k))
        };
        let start = node.start;
        let mut found: Option<(u32, String)> = None;
        match kind {
            RULE_sourceDefinition => {
                found = find("is").map(|k| (k, "Bind the source with '=' instead of 'is'.".into()));
            }
            RULE_nullabilityModifier => {
                let owner = c.n(c.n(n).parent).parent;
                let owner_rule = if is_root(c, owner) { u16::MAX } else { c.rule_of(owner) };
                let at = first.map_or(start, |(k, _)| k);
                if find("not").is_some() {
                    found = Some((at, NOT_NULL_HINT.into()));
                } else if owner_rule == RULE_typeDefinition {
                    found = Some((at, "Declare 'type Name = T' and write 'Name | None' where a value may be None.".into()));
                } else if find("nullable").is_some() {
                    found = Some((at, "Write 'T | None' instead of 'T nullable'.".into()));
                }
            }
            RULE_literal | RULE_changeLiteral => {
                if let Some((k, literal @ ("true" | "false" | "null"))) = first {
                    found = Some((k, _retired_literal_suggestion(c, n, literal)));
                }
            }
            RULE_comparisonExpression | RULE_qualifyComparisonExpression => {
                if let Some(k) = find("between") {
                    found = Some((k, "Write 'lower <= value <= upper' instead of 'value between lower and upper'.".into()));
                } else if let Some(k) = find("null") {
                    found = Some((k, "Write 'is None' or 'is not None'.".into()));
                }
            }
            RULE_primaryExpression | RULE_qualifyPrimaryExpression => {
                found = find("cast").map(|k| (k, format!("{CAST}.")));
            }
            RULE_constraintBody | RULE_deriveBody if find("return").is_none() => found = Some((start, "Add 'return' before the body expression.".into())),
            RULE_uniqueDefinition | RULE_indexDefinition | RULE_checkDefinition if find("=").is_none() => {
                found = Some((start, "Use 'name = unique(fields)', 'name = index(fields)', or 'name = check(predicate)'.".into()))
            }
            RULE_importStatement if matches!(first, Some((_, "import"))) => {
                found = Some((start, "Write from \"path\" import kind Name, retaining each explicit declaration kind.".into()))
            }
            RULE_exportStatement => {
                found = find(":").map(|k| (k, "Write 'export kind Name' or a parenthesized list with explicit kinds.".into()));
            }
            RULE_relationshipDefinition => {
                found = Some((
                    start,
                    "Declare a shape-typed 'relationship Name(role: Shape, ...):' predicate; source-bound metadata requires an explicit migration review.".into(),
                ))
            }
            RULE_joinClause if c.tok(n, ASOF).is_some() => {
                if let Some(p) = _first_parenthesis(c, c.rule(n, RULE_expression)) {
                    found = Some((p, "Write the asof `on` on one line without parentheses.".into()));
                }
            }
            RULE_joinClause if ["semi", "anti"].contains(&c.tk_text(start)) => {
                let join = c.tk_text(start);
                let ids = c.rules(n, RULE_identifier);
                let target = c.text(ids[0]);
                let negation = if join == "anti" { "not " } else { "" };
                if let Some(k) = find("as") {
                    let alias = c.text(ids[1]);
                    found = Some((k, format!("Write 'where {}any(predicate for {} in {})' instead of '{} join {} as {}'; relationship traversal requires an explicit migration review.", negation, alias, target, join, target, alias)));
                } else {
                    found = Some((start, format!("Write 'where {}any(predicate for {} in {})' instead of '{} join {} on predicate'.", negation, target, target, join, target)));
                }
            }
            RULE_joinClause => {
                if let Some(k) = find("as") {
                    let join = c.tk_text(start);
                    let rewrite = if join == "cross" { "join alias" } else { "join alias on predicate" };
                    found = Some((k, format!("Name the input with 'let alias = relation', then write '{} {}'; relationship traversal requires an explicit migration review.", join, rewrite)));
                }
            }
            RULE_enumDefinition if find(":").is_none() => {
                let at = c.rule(n, RULE_enumLine).map_or(start, |line| c.n(line).start);
                found = Some((at, "Write ':' after the enum name, as in 'enum Status: active, suspended'.".into()))
            }
            RULE_letClause => found = Some((start, "Write each new query name as 'let name = expression'.".into())),
            RULE_satisfyingClause if find("satisfying").is_some() => {
                found = Some((start, "Use 'having predicate', or 'having:' followed by an indented block.".into()))
            }
            RULE_namedWindowDeclaration if !matches!(first, Some((_, "let"))) => {
                found = Some((start, "Name the window with 'let name = window(...)' among the lets after FROM and every JOIN, before 'where', 'group by' and 'select'.".into()))
            }
            RULE_namedWindowDeclaration if c.rule_of(node.parent) == RULE_tableBody => {
                found = Some((start, "Move the window before 'select', among the lets after FROM and every JOIN, before 'where' and 'group by'.".into()))
            }
            RULE_windowSpec | RULE_qualifyInlineWindowSpec => {
                found = find(":").map(|k| (k, "Use 'window(partition by ... order by ...)' with parentheses.".into()));
            }
            RULE_groupByClause | RULE_selectClause | RULE_orderByClause | RULE_partitionByClause | RULE_whereClause | RULE_satisfyingClause => {
                if let Some(colon) = find(":") {
                    let colon_tok = c.tk(colon);
                    let following = node.kids.iter().find_map(|k| match k {
                        Ch::N(x) if c.tk(c.n(*x).start).start > colon_tok.start => Some(c.n(*x).start),
                        _ => None,
                    });
                    if let Some(f) = following
                        && c.tk(f).line == colon_tok.line && !c.tk_text(f).trim().is_empty() {
                        found = Some((colon, "Omit ':' for a single-line clause; keep ':' before an indented block.".into()));
                    }
                }
            }
            _ => {}
        }
        if let Some((t, suggestion)) = found {
            let tk = c.tk(t);
            out.push(
                Diag::err(
                    "PIE-P1000",
                    format!(
                        "This spelling is not accepted by the modern syntax. {}",
                        suggestion
                    ),
                    tk.line,
                    tk.col + 1,
                )
                .with_suggestion(suggestion),
            );
        }
        for k in node.kids.iter().rev() {
            if let Ch::N(x) = k {
                pending.push(*x);
            }
        }
    }
    out.sort_by_key(|d| (d.line, d.column));
    out
}

// The retired header lines, read before the grammar exactly as its former
// `header` rule read them: after blank lines, at most one each of `pietto
// NUMBER`, `mode loose|checked|strict`, `dialect NAME` and `encoding NAME`,
// in this order, where NAME is no header word.
const _HEADER_KEYWORDS: [&str; 4] = ["pietto", "mode", "dialect", "encoding"];
const _HEADER_MODES: [&str; 3] = ["loose", "checked", "strict"];

/// py: `parser_api.py:482` — remove the header lines from the start of
/// `tokens`; return the keyword and value token of each.
fn _take_header_lines(tokens: &mut Vec<Tok>, src: &str) -> Vec<(Tok, Tok)> {
    let mut lines = Vec::new();
    let first = tokens
        .iter()
        .position(|token| token.ty != NEWLINE)
        .unwrap_or(tokens.len());
    let mut end = first;
    for keyword in _HEADER_KEYWORDS {
        if let [word, value, newline, ..] = &tokens[end.min(tokens.len())..]
            && word.ty == IDENTIFIER
            && word.text(src) == keyword
            && newline.ty == NEWLINE
            && _header_value(keyword, value, src)
        {
            lines.push((word.clone(), value.clone()));
            end += 3;
        }
    }
    tokens.drain(first..end);
    lines
}

/// py: `parser_api.py:509`
fn _header_value(keyword: &str, value: &Tok, src: &str) -> bool {
    let text = value.text(src);
    match keyword {
        "pietto" => value.ty == NUMBER,
        "mode" => value.ty == IDENTIFIER && _HEADER_MODES.contains(&text),
        _ => {
            NAME.has(value.ty)
                && !_HEADER_KEYWORDS.contains(&text)
                && !_HEADER_MODES.contains(&text)
        }
    }
}

/// py: `parser_api.py:517` — PIE-P1000 at each header line.
fn _header_refusals(lines: &[(Tok, Tok)], src: &str) -> Vec<Diag> {
    let mut out = Vec::new();
    for (keyword_token, value_token) in lines {
        let st = keyword_token;
        let keyword = keyword_token.text(src).to_string();
        let value = value_token.text(src).to_string();
        let what = format!("the header line `{} {}`", keyword, value);
        let hint = if keyword == "mode" && value != "checked" {
            format!(
                "Delete {}; in a single file pass `--check-mode {}` instead; a project never applied it.",
                what, value
            )
        } else if keyword == "dialect" && ["postgres", "mysql", "sqlite"].contains(&value.as_str())
        {
            format!(
                "Delete {}; it has no effect; `emit-sql` takes `--dialect {}`.",
                what, value
            )
        } else {
            format!("Delete {}; it has no effect.", what)
        };
        out.push(
            Diag::err(
                "PIE-P1000",
                format!(
                    "This spelling is not accepted by the modern syntax. {}",
                    hint
                ),
                st.line,
                st.col + 1,
            )
            .with_suggestion(hint),
        );
    }
    out
}

fn _double_minus_warnings(raw: &[Tok]) -> Vec<Diag> {
    const MSG: &str = "`--` is not a comment in Pietto: it is two minus signs, so `a -- b` is `a - (-b)`; start a comment with `#`, or write `- -b` for the minus signs";
    let mut out = Vec::new();
    let mut reported = false;
    for w in raw.windows(2) {
        let (p, t) = (&w[0], &w[1]);
        if t.ty == MINUS && p.ty == MINUS && p.stop + 1 == t.start {
            if !reported {
                let mut d = Diag::err("PIE-P1009", MSG, p.line, p.col + 1);
                d.warning = true;
                d.end = Some((t.line, t.col + 2));
                out.push(d);
            }
            reported = true;
        } else {
            reported = false;
        }
    }
    out
}

/// `d` with the spelling, and its quick fix, of a number that stops at the token `at`: an exponent,
/// or a decimal point without a digit on one of its sides.
fn _with_number(d: Diag, tokens: &[Tok], src: &str, at: usize) -> Diag {
    let Some((written, first, last)) = _meant_number(tokens, src, at) else {
        return d;
    };
    let (first, last) = (&tokens[first], &tokens[last]);
    let length = u32::try_from(last.text(src).len()).unwrap_or(u32::MAX);
    let to = (last.line, last.col.saturating_add(length).saturating_add(1));
    let hint = format!("Write `{written}`.");
    let mut d = d;
    d.message = pyvalue::pycat!(d.message, " ", hint);
    let mut d = d.with_suggestion(hint);
    d.fix = Some(Box::new(Written {
        text: written,
        from: (first.line, first.col + 1),
        to,
    }));
    d
}

/// The digits and the base of the letters and digits after the `0` of `0x10`.
fn base(text: &str) -> Option<(String, u32)> {
    let base = match text.get(..1)? {
        "x" | "X" => 16,
        "o" | "O" => 8,
        "b" | "B" => 2,
        _ => return None,
    };
    Some((text.get(1..)?.replace('_', ""), base))
}

/// The text of the number that the tokens at `at` mean, and its first and last token.
fn _meant_number(tokens: &[Tok], src: &str, at: usize) -> Option<(String, usize, usize)> {
    let after = |index: usize| {
        tokens
            .get(index + 1)
            .filter(|token| tokens[index].stop + 1 == token.start)
    };
    let token = tokens.get(at)?;
    let before = at
        .checked_sub(1)
        .map(|index| &tokens[index])
        .filter(|before| before.stop + 1 == token.start);
    let number = before.filter(|before| before.ty == NUMBER);
    // `digits` with the exponent whose `e` is the token after `index`, and the last token of it.
    let scaled = |digits: String, index: usize| {
        let Some(token) = after(index).filter(|next| NAME.has(next.ty)) else {
            return Some((digits, index));
        };
        let mut exponent = token.text(src).strip_prefix(['e', 'E'])?.to_owned();
        let mut last = index + 1;
        if exponent.is_empty() {
            let sign = after(last).filter(|sign| matches!(sign.ty, PLUS | MINUS))?;
            let digits = after(last + 1).filter(|digits| digits.ty == NUMBER)?;
            exponent = format!("{}{}", sign.text(src), digits.text(src));
            last += 2;
        }
        // A longer number is no Decimal, and nobody wants it spelled out.
        (exponent.parse::<i8>().ok()).filter(|power| power.unsigned_abs() <= 65)?;
        let digits = digits.replace('_', "");
        let number = PyDecimal::from_literal(&format!("{digits}e{exponent}"))?;
        Some((number.format_f(), last))
    };
    let (written, last) = match (token.ty, number) {
        (DOT, None) if before.is_none_or(|before| !NAME.has(before.ty)) => {
            let digits = after(at).filter(|digits| digits.ty == NUMBER)?.text(src);
            (!digits.contains('.')).then(|| scaled(format!("0.{digits}"), at + 1))??
        }
        (DOT, Some(number)) => {
            let digits = number.text(src);
            (!digits.contains('.')).then(|| scaled(format!("{digits}.0"), at))??
        }
        // The digits of `0x10`, `0o17` and `0b11`.
        (_, Some(number)) if number.text(src) == "0" && base(token.text(src)).is_some() => {
            let (digits, base) = base(token.text(src))?;
            (i64::from_str_radix(&digits, base).ok()?.to_string(), at)
        }
        (_, Some(number)) if token.text(src).starts_with(['e', 'E']) => {
            scaled(number.text(src).to_owned(), at.checked_sub(1)?)?
        }
        _ => return None,
    };
    Some((written, at - usize::from(number.is_some()), last))
}

/// `_parse_source` from the parse on: the H1 recovering pass reports every
/// error as `DefaultErrorStrategy` does, then the misplaced steps of the
/// recovered tree.
pub fn finish(
    path: Option<&pyvalue::PyStr>,
    out: &mut Outcome,
    mut diagnostics: Vec<Diag>,
    causes: Vec<Diag>,
    starts: Vec<usize>,
    reading: Reading,
    chain_expressions_left: &mut usize,
) {
    let tokens = out
        .ptoks
        .as_ref()
        .expect("finish runs once the parser has its tokens");
    let src = out.src.as_str();
    let (nodes, fail, ok) = parse(tokens, 0, true);
    let deep = fail
        .as_ref()
        .filter(|f| f.kind == FailKind::TooDeep)
        .map(|f| f.at);
    if let Some(at) = out_of_frames(&nodes, tokens, deep, ok || deep.is_some(), ok) {
        out.diags = vec![_recursion_diagnostic(Some(&tokens[at]), &starts, tokens)];
        return;
    }
    let reported = diag_tokens(tokens, src);
    let mut reporter = SyntaxErrorReporter::new(None, &reported);
    let steps_of = |c: &Cst, root: u32, reporter: &mut SyntaxErrorReporter| {
        for (k, check) in _misplaced_steps(c, root) {
            if check {
                reporter.report_out_of_check_order(&reported[k as usize]);
            } else {
                reporter.report_out_of_order(&reported[k as usize]);
            }
        }
    };
    // Where the declaration of each error begins that the parser reported; those of the steps follow.
    let mut parsed = Vec::new();
    if ok {
        let c = Cst {
            nodes: &nodes,
            t: tokens,
            src,
        };
        steps_of(&c, 1, &mut reporter);
    } else {
        let (recovered, fails, _) = parse_h1(tokens);
        let deep = fails
            .iter()
            .find(|f| f.kind == FailKind::TooDeep)
            .map(|f| f.at);
        if let Some(at) = out_of_frames(&recovered, tokens, deep, true, false) {
            out.diags = vec![_recursion_diagnostic(Some(&tokens[at]), &starts, tokens)];
            return;
        }
        for f in &fails {
            report(&mut reporter, &reported, f);
            parsed.push(f.declaration);
        }
        steps_of(
            &Cst {
                nodes: &recovered,
                t: tokens,
                src,
            },
            1,
            &mut reporter,
        );
        assert!(
            !reporter.errors.is_empty(),
            "a failed fast parse has a recovering-pass error"
        );
    }
    let root = 1u32;
    let errors: Vec<(usize, Diag)> = reporter
        .errors
        .iter()
        .map(|(index, d)| {
            debug_assert_eq!(d.code, "PIE-P1000");
            let at = (d.location.line as u32, d.location.column as u32);
            let mut diag = Diag::err("PIE-P1000", d.message.clone(), at.0, at.1);
            diag.suggestion =
                (d.suggestion.as_ref()).and_then(|way| Some(way.as_str()?.to_owned()));
            diag.fix = d.fixes.first().map(|fix| {
                let place = |line: Option<i64>, column: Option<i64>| {
                    (
                        line.unwrap_or_default() as u32,
                        column.unwrap_or_default() as u32,
                    )
                };
                let at = &fix.location;
                Box::new(Written {
                    text: fix.text.clone(),
                    from: place(Some(at.line), Some(at.column)),
                    to: place(at.end_line, at.end_column),
                })
            });
            (*index as usize, diag)
        })
        .collect();
    if !errors.is_empty() {
        let start_lines: Vec<u32> = starts.iter().map(|&i| tokens[i].line).collect();
        let blocked: Vec<usize> = causes
            .iter()
            .map(|d| start_lines.partition_point(|&l| l <= d.line))
            .collect();
        let mut order: Vec<usize> = (0..errors.len()).collect();
        order.sort_by_key(|&at| errors[at].0);
        let mut seen: Vec<usize> = Vec::new();
        let mut lost = None;
        for at in order {
            let (index, place) = &errors[at];
            let owner = starts.partition_point(|&s| s <= *index);
            let told = |owner| seen.contains(&owner) || blocked.contains(&owner);
            if told(owner) {
                continue;
            }
            // Behind a line that broke off the parser can still stand in an earlier declaration: in
            // that of the line, which has no block but goes on behind `source a: R =`, or in one that
            // the source does not have, which begins inside the line, as at the `table` of
            // `source a: R == postgres.table("a")`. What it finds there, and then before it begins
            // the next one, follows from the line.
            if let Some(&first) = parsed.get(at) {
                let line = starts.partition_point(|&s| s <= first);
                let inside = starts.binary_search(&first).is_err();
                let no_block = matches!(
                    tokens[first].ty,
                    SOURCE | FROM | IMPORT | EXPORT | CONSTANT_NAME
                );
                if no_block && told(line) || inside && (line != owner || lost == Some(owner)) {
                    lost = Some(owner);
                    continue;
                }
            }
            seen.push(owner);
            // The parser reads `any(...)` up to a fault, goes back and stops at a valid word before
            // it on the line. The place stays there, and the text is that of the fault.
            let mut fault = at;
            while (1..parsed.len()).contains(&fault)
                && (tokens.get(errors[fault].0..errors[fault - 1].0)).is_some_and(|words| {
                    !words.is_empty() && !words.iter().any(|word| is_layout(word.ty))
                })
            {
                fault -= 1;
            }
            let (index, text) = &errors[fault];
            diagnostics.push(Diag {
                line: place.line,
                column: place.column,
                .._with_number(text.clone(), tokens, src, *index)
            });
        }
    }
    let ordered = source_ordered(diagnostics);
    if ordered.iter().any(|d| !d.warning) {
        out.diags = ordered;
        return;
    }
    let c = Cst {
        nodes: &nodes,
        t: tokens,
        src,
    };
    let modern_admitted = reading.modern && reading.admit;
    if modern_admitted {
        // The header lines come first in a file, so these stay in source order.
        let mut spelling = if reading.header {
            Vec::new()
        } else {
            _header_refusals(&out.headers, src)
        };
        spelling.extend(modern_spelling_diagnostics(&c, root));
        if !spelling.is_empty() {
            out.diags = spelling;
            return;
        }
    }
    let changes = match crate::change::build(&c, root, path) {
        Ok(changes) => changes,
        Err(errors) => {
            let mut all = ordered;
            all.extend(errors);
            out.diags = source_ordered(all);
            return;
        }
    };
    let mut b = B::new(&c, path, !reading.modern, chain_expressions_left);
    let built = b.script(root);
    if let Some(deepest) = b.deep {
        out.diags = vec![_recursion_diagnostic(
            Some(&tokens[deepest as usize]),
            &starts,
            tokens,
        )];
        return;
    }
    match built {
        Ok(ast) => {
            let mut d = ordered;
            if modern_admitted {
                d.extend(_double_minus_warnings(out.lex.as_deref().unwrap_or(tokens)));
            }
            out.diags = source_ordered(d);
            out.ast = Some(ast);
            out.changes = changes;
            out.tree = Some(nodes);
        }
        Err(e) => {
            let mut d = ordered;
            d.push(Diag::err("PIE-P1000", e.message, e.line, e.column));
            out.diags = source_ordered(d);
        }
    }
}

/// Where the oracle's parse runs out of frames, if it does: the parser's
/// nesting past [`crate::parser::MAX_RULE_DEPTH`] at `deep`, or a long
/// prediction ([`crate::frames::prediction_overflow`]), whichever the parse
/// meets first. A parse that runs out with a guessed decision is parsed again
/// with ANTLR deciding (py: `_parse_source`), so the place is the unguessed one;
/// so is every decision of a parse with errors (`clean` false).
fn out_of_frames(
    nodes: &[Node],
    tokens: &[Tok],
    deep: Option<usize>,
    model: bool,
    clean: bool,
) -> Option<usize> {
    let guessed = clean && deep.is_none();
    let predicted = if model && crate::frames::prediction_overflow(nodes, tokens, guessed).is_some()
    {
        crate::frames::prediction_overflow(nodes, tokens, false)
    } else {
        None
    };
    match (deep, predicted) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// py: `parser_api.py:841` — recursion exhaustion at the start of the
/// top-level declaration holding the deepest token reached (else 1:1).
fn _recursion_diagnostic(deepest: Option<&Tok>, starts: &[usize], tokens: &[Tok]) -> Diag {
    let mut start: Option<&Tok> = None;
    if let Some(deepest) = deepest {
        for &i in starts {
            let candidate = &tokens[i];
            if (candidate.line, candidate.col) > (deepest.line, deepest.col) {
                break;
            }
            start = Some(candidate);
        }
    }
    let (line, column) = start.map_or((1, 1), |t| (t.line, t.col + 1));
    Diag::err(
        "PIE-P1000",
        "Parser recursion limit exceeded while processing source.",
        line,
        column,
    )
}

/// The parser's token list as `errors.py` reads it: a token's index is its
/// position, a synthetic token's text is what `Tok::text` gives.
fn diag_tokens(tokens: &[Tok], src: &str) -> Vec<Token> {
    tokens
        .iter()
        .enumerate()
        .map(|(index, t)| Token {
            token_type: if t.ty == EOF { p::EOF } else { i32::from(t.ty) },
            text: Some(t.text(src).to_owned()),
            line: i64::from(t.line),
            column: i64::from(t.col),
            token_index: Some(index as i64),
        })
        .collect()
}

/// The recognizer state at one H1 failure, as `errors.py` reads it.
struct At<'t> {
    fail: &'t Fail,
    token: &'t Token,
}

impl Recognizer for At<'_> {
    fn rule_index(&self) -> usize {
        usize::from(self.fail.ctx)
    }
    fn parent_rule_index(&self) -> Option<usize> {
        let parent = usize::from(self.fail.parent_ctx);
        (parent < RULES.len()).then_some(parent)
    }
    fn expected_tokens(&self) -> TokenSet {
        self.fail
            .expected
            .members()
            .into_iter()
            .map(|t| if t == EOF { p::EOF } else { i32::from(t) })
            .collect()
    }
    fn current_token(&self) -> Token {
        self.token.clone()
    }
}

/// One error the H1 pass decided, reported as `DefaultErrorStrategy` reports
/// it (the pass already chose deletion or insertion, so the recovery mode is
/// reset before each report).
fn report(reporter: &mut SyntaxErrorReporter, tokens: &[Token], f: &Fail) {
    let at = At {
        fail: f,
        token: &tokens[f.at],
    };
    reporter.end_error_condition();
    match f.kind {
        FailKind::NoViable => {
            reporter.report_no_viable_alternative(&at, &tokens[f.start], &tokens[f.at])
        }
        FailKind::Mismatch => {
            reporter.report_input_mismatch(&at, &tokens[f.at], &at.expected_tokens())
        }
        FailKind::Unwanted => reporter.report_unwanted_token(&at),
        FailKind::Missing => reporter.report_missing_token(&at),
        FailKind::TooDeep => unreachable!("a parse too deep reports PIE-P1000 alone"),
    }
}

/// py: `parser_api.py:913` — whether `source` declares a callable `concat`
/// (`errors.declares_concat` over its raw tokens; none past the token budget).
pub fn source_declares_concat(source: &str) -> bool {
    let lexed = lex(source, _MAX_NON_EOF_TOKENS);
    lexed.over_budget.is_none()
        && pietto_diag::errors::declares_concat(&diag_tokens(&lexed.tokens, source))
}

// `constant` and `model` are an item's kind where a name cannot stand: not after
// another kind and not after `as`.
fn mark_item_kinds(line: &mut [Tok], src: &str) {
    let mut named = false;
    for token in line {
        if token.ty == IDENTIFIER && !named {
            match token.text(src) {
                "constant" => token.ty = CONSTANT,
                "model" => token.ty = MODEL,
                _ => {}
            }
        }
        named = token.ty == AS || DECL_KINDS.has(token.ty);
    }
}

// `rollup`, `cube` and `grouping sets` start an item of a `group by` line where a `(` follows.
fn mark_grouping_sets(line: &mut [Tok], src: &str) {
    let mut depth = 0i64;
    let mut start = true;
    for i in 0..line.len() {
        let ty = line[i].ty;
        let word = |i: usize, name: &str| {
            line.get(i)
                .is_some_and(|t| t.ty == IDENTIFIER && t.text(src) == name)
        };
        let opens = |i: usize| line.get(i).is_some_and(|t| t.ty == LPAREN);
        if start && opens(i + 1) && word(i, "rollup") {
            line[i].ty = ROLLUP;
        } else if start && opens(i + 1) && word(i, "cube") {
            line[i].ty = CUBE;
        } else if start && opens(i + 2) && word(i, "grouping") && word(i + 1, "sets") {
            line[i].ty = GROUPING;
            line[i + 1].ty = SETS;
        }
        depth += i64::from(ty == LPAREN) - i64::from(ty == RPAREN);
        start = depth == 0 && matches!(ty, BY | COLON | COMMA);
    }
}

// Mark only structural words in the new blocks. The lexer still emits
// IDENTIFIER for the same spelling in fields, assignments and ordinary queries.
fn contextual_blocks(tokens: &mut [Tok], src: &str) {
    let mut change = false;
    let mut module = false;
    let mut recursive = false;
    // The depth of the open GROUP BY clause, whose block is deeper.
    let mut group = None;
    let mut depth = 0usize;
    for mut line in tokens.split_mut(|token| token.ty == NEWLINE) {
        while let Some(first) = line.first() {
            match first.ty {
                INDENT => depth += 1,
                DEDENT => {
                    depth = depth.saturating_sub(1);
                    recursive &= depth >= 3;
                }
                _ => break,
            }
            line = &mut line[1..];
        }
        if line.is_empty() {
            continue;
        }
        if depth == 0 {
            module = matches!(line[0].ty, IMPORT | EXPORT | FROM);
        }
        if module {
            mark_item_kinds(line, src);
        }
        group = group.filter(|&clause| depth > clause);
        if line[0].ty == GROUP && line.get(1).is_some_and(|t| t.ty == BY) {
            group = Some(depth);
        }
        if group.is_some() {
            mark_grouping_sets(line, src);
            continue;
        }
        if depth == 0 {
            change = line[0].ty == IDENTIFIER
                && line[0].text(src) == "change"
                && line.get(1).is_some_and(|t| t.ty != COLON);
            if change {
                line[0].ty = CHANGE;
            } else if let [word, name, colon, ..] = line
                && word.ty == IDENTIFIER
                && word.text(src) == "model"
                && IDENT.has(name.ty)
                && colon.ty == COLON
            {
                word.ty = MODEL;
            }
            continue;
        }
        if line[0].ty != IDENTIFIER {
            continue;
        }
        let mark = |line: &mut [Tok], index: usize, name: &str, token: u16| {
            if let Some(t) = line.get_mut(index)
                && t.ty == IDENTIFIER
                && t.text(src) == name
            {
                t.ty = token;
            }
        };
        let word = line[0].text(src);
        if change && depth == 1 {
            line[0].ty = match word {
                "create" => CREATE,
                "alter" => {
                    let op = if line.get(3).is_some_and(|t| t.ty == DOT) {
                        5
                    } else {
                        3
                    };
                    match line.get(op).map(|t| t.text(src)) {
                        Some("add") => mark(line, op, "add", ADD),
                        Some("rename") => {
                            mark(line, op, "rename", RENAME);
                            mark(line, op + 3, "to", TO);
                        }
                        _ => {}
                    }
                    mark(line, op + 1, "column", COLUMN);
                    ALTER
                }
                "drop" => DROP,
                "insert" => {
                    mark(line, 1, "into", INTO);
                    INSERT
                }
                "update" => UPDATE,
                "delete" => DELETE,
                _ => continue,
            };
        } else if change
            && depth == 2
            && word == "set"
            && line.get(1).is_some_and(|t| !matches!(t.ty, ASSIGN | COLON))
        {
            line[0].ty = SET;
        } else if !change
            && depth == 2
            && word == "recursive"
            && line.get(1).is_some_and(|t| t.ty == UNION)
        {
            line[0].ty = RECURSIVE;
            recursive = true;
        } else if recursive && depth == 3 {
            mark(line, 0, "anchor", ANCHOR);
            mark(line, 0, "step", STEP);
        }
    }
}
