//! Mirror of `pietto.source_format` (`src/pietto/source_format.py`, 479 lines; Pietto 10d55d6c):
//! source formatting, where the whitespace between tokens changes and a few tokens take their
//! one spelling; the program stays the same.
//!
//! Offsets are byte offsets into the source without its BOM (Python counts code points; every
//! comparison and slice here keeps the same order and text).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, StrOrPath};

use crate::cst::{Ch, Cst};
use crate::indentation::{
    IndentationResult, find_leading_tab_diagnostics, inject_indentation, join_parenthesized_lines,
};
use crate::lexer::{Tok, lex};
use crate::parser_api::{self, ParseTree, ReadError, Reading};
use crate::source_migration::_line_ending;
use crate::tokens::*;

/// The edits of `_respellings`: a token's start, with the text it takes ("" when it goes).
pub type Edits = HashMap<u32, String>;

/// py: `source_format.py:64` — the formatted source and the parser's diagnostics; the source is
/// `None` when the input is refused.
#[derive(Debug, Clone)]
pub struct FormatResult {
    pub source: Option<String>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
    /// The source as read; empty when it is too large.
    pub input_text: String,
}

impl FormatResult {
    /// py: line 73
    pub fn changed(&self) -> bool {
        self.source
            .as_deref()
            .is_some_and(|source| source != self.input_text)
    }
}

/// py: `source_format.py:77` — the formatted source cannot be returned (`str()` is the message).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatRefusedError(pub String);

impl std::fmt::Display for FormatRefusedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// py: `source_format.py:82`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct _Line {
    /// The indentation as written.
    pub width: usize,
    /// The tokens and the gaps between them, as `_lines` wrote them.
    pub code: String,
    pub comment: String,
    /// Starts a logical line, unlike a line inside parentheses.
    pub block: bool,
    /// Starts an import or export statement.
    pub module: bool,
}

/// py: `source_format.py:90` — read a bounded UTF-8 input (a `pathlib.Path`) and format it
/// without changing the file. The outer error is the read's (`OSError`, `UnicodeDecodeError`).
pub fn format_file(
    path: &pyvalue::PyStr,
) -> Result<Result<FormatResult, FormatRefusedError>, ReadError> {
    let Some(source) = parser_api::read_bounded(path)? else {
        let failure = parser_api::size_failure_result(path);
        return Ok(Ok(FormatResult {
            source: None,
            diagnostics: failure.diagnostics,
            input_text: String::new(),
        }));
    };
    Ok(format_source(&source, Some(StrOrPath::Path(path))))
}

/// py: `source_format.py:108` — format a source that parses without errors; refuse any other.
///
/// The result is lexed, joined and indented again and must give the input's tokens, blocks and
/// logical lines without an error, every line the code and comment formatting gave it, and the
/// same text apart from spaces, tabs and line endings, or `FormatRefusedError` is returned.
pub fn format_source(
    source: &str,
    path: Option<StrOrPath<'_>>,
) -> Result<FormatResult, FormatRefusedError> {
    format_source_with(source, path, _render, &|lines| lines, &|tokens| tokens)
}

/// `_effective_tokens`' result, which [`format_source_with`] lets a test replace.
type Effective<'a> = Option<Vec<(u16, Option<&'a str>)>>;

/// [`format_source`] with the renderer, and a pass over each `_lines` and `_effective_tokens`
/// result, as parameters, so a test can hand the checks a result that drops the source (the
/// Python tests monkeypatch `_render`, `_lines` and `_effective_tokens`).
fn format_source_with(
    source: &str,
    path: Option<StrOrPath<'_>>,
    render: impl Fn(&[_Line], &str) -> String,
    lines_pass: &dyn Fn(Vec<_Line>) -> Vec<_Line>,
    effective_pass: &dyn for<'a> Fn(Effective<'a>) -> Effective<'a>,
) -> Result<FormatResult, FormatRefusedError> {
    let mut trees: Vec<ParseTree> = Vec::new();
    let parsed = parser_api::_parse_contained(source, path, Reading::MODERN, Some(&mut trees));
    if _has_errors(&parsed.diagnostics) {
        return Ok(FormatResult {
            source: None,
            diagnostics: parsed.diagnostics,
            input_text: source.to_owned(),
        });
    }
    let prefix = if source.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let body = &source[prefix.len()..];
    let (raw, joined, errors) = _tokens(body);
    let tree = trees.pop().expect("a clean parse keeps its tree");
    let (edits, binary, named) = _respellings(&raw, body, &tree.cst());
    let expected = effective_pass(_effective_tokens(&joined, errors, body, &edits));
    let kept: HashSet<u32> = joined
        .tokens
        .iter()
        .filter(|item| item.ty == NEWLINE)
        .map(|item| item.b0)
        .collect();
    let lines = lines_pass(_lines(body, &raw, &kept, &edits, Some((&binary, &named))));
    let formatted = format!("{prefix}{}", render(&lines, _line_ending(body)));
    if formatted.len() > parser_api::_MAX_SOURCE_UTF8_BYTES {
        return Err(FormatRefusedError(format!(
            "the formatted source would exceed the maximum supported size of {} UTF-8 bytes; \
             nothing was printed or written",
            parser_api::_MAX_SOURCE_UTF8_BYTES
        )));
    }
    let output = &formatted[prefix.len()..];
    let (output_raw, output_joined, output_errors) = _tokens(output);
    let no_edits = Edits::new();
    let kept_none = HashSet::new();
    if expected.is_none()
        || !find_leading_tab_diagnostics(output).is_empty()
        || effective_pass(_effective_tokens(
            &output_joined,
            output_errors,
            output,
            &no_edits,
        )) != expected
        || _written(&lines_pass(_lines(
            output,
            &output_raw,
            &kept_none,
            &no_edits,
            None,
        ))) != _written(&lines)
        || without_blanks(output) != without_blanks(&_respelled(body, &raw, &edits))
    {
        return Err(FormatRefusedError(
            "formatting would not keep the source's tokens, comments and blocks; \
             nothing was printed or written"
                .to_owned(),
        ));
    }
    Ok(FormatResult {
        source: Some(formatted),
        diagnostics: parsed.diagnostics,
        input_text: source.to_owned(),
    })
}

/// Native only (Q17): the one text of a module's program, whatever comments, blank lines, line
/// breaks in parentheses, spacing, indentation, line ends or BOM `source` has: the formatter's
/// output with each logical line on one line and no comment.
///
/// Refuses a source that does not parse, and one whose canonical text would be too large, would
/// have other tokens or would not be its own canonical text. The size of the comments does not
/// count.
pub fn canonical_source(source: &str) -> Result<String, FormatRefusedError> {
    let respelled = || {
        let mut trees: Vec<ParseTree> = Vec::new();
        let parsed = parser_api::_parse_contained(source, None, Reading::MODERN, Some(&mut trees));
        if _has_errors(&parsed.diagnostics) {
            return None;
        }
        let body = source.strip_prefix('\u{feff}').unwrap_or(source);
        let (edits, ..) = _respellings(&_tokens(body).0, body, &trees.pop()?.cst());
        canonical_text(source, &edits)
    };
    (respelled().filter(|text| is_canonical_source(text)))
        .ok_or_else(|| FormatRefusedError("the source has no canonical text".to_owned()))
}

/// Whether `source` is its own [`canonical_source`], at a third of that call's cost.
#[must_use]
pub fn is_canonical_source(source: &str) -> bool {
    canonical_text(source, &Edits::new()).as_deref() == Some(source)
}

/// Whether a `(` after the token opens its arguments: a name, or a keyword used like one.
fn called(ty: u16) -> bool {
    matches!(
        ty,
        IDENTIFIER
            | ALL
            | ANY
            | CHECK
            | COLLECT
            | FIRST
            | INDEX
            | LAST
            | TABLE
            | UNIQUE
            | VALUES
            | WINDOW
    )
}

/// The canonical text of `source` with the respellings `edits`.
fn canonical_text(source: &str, edits: &Edits) -> Option<String> {
    let body = source.strip_prefix('\u{feff}').unwrap_or(source);
    let (_, joined, errors) = _tokens(body);
    let expected = _effective_tokens(&joined, errors, body, edits)?;
    let mut text = String::with_capacity(body.len());
    let mut depth = 0usize;
    let mut before = NEWLINE;
    for (ty, written) in &expected {
        match *ty {
            NEWLINE => text.push('\n'),
            INDENT => depth += 1,
            DEDENT => depth = depth.checked_sub(1)?,
            EOF => {}
            _ => {
                if matches!(before, NEWLINE | INDENT | DEDENT) {
                    text.push_str(&"    ".repeat(depth));
                } else if !matches!(*ty, COMMA | RPAREN | COLON | DOT)
                    && !matches!(before, LPAREN | DOT | AT)
                    && !(*ty == LPAREN && called(before))
                {
                    // Where `_gap` keeps a blank as written, the tokens alone now decide it.
                    text.push(' ');
                }
                text.push_str((*written)?);
            }
        }
        before = *ty;
    }
    let (_, joined, errors) = _tokens(&text);
    if _effective_tokens(&joined, errors, &text, &Edits::new())? != expected {
        return None;
    }
    format_source(&text, None).ok()?.source
}

/// py: `source_format.py:30` — `text.translate(_BLANKS)`.
fn without_blanks(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n'))
        .collect()
}

/// py: `source_format.py:155`
pub fn _has_errors(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|item| item.severity == Severity::Error)
}

/// py: `source_format.py:159` — the tokens written in another spelling, by start, each with the
/// text it takes, or "" when it goes; the starts of the binary `+` and `-`; and those of the
/// tokens that no blank stands beside: the `=` of a named type argument and the `(` of a
/// `rollup`, `cube` or `grouping sets`. A string takes double quotes; an order item loses its `asc`; an
/// import or export list on one line loses its parentheses and trailing comma. A set of one key in
/// `grouping sets` takes its parentheses.
pub fn _respellings(
    raw: &[Tok],
    body: &str,
    tree: &Cst<'_>,
) -> (Edits, HashSet<u32>, HashSet<u32>) {
    let mut edits = Edits::new();
    let mut binary = HashSet::new();
    let mut named = HashSet::new();
    for token in raw.iter().filter(|token| token.ty == STRING) {
        let written = token.text(body);
        let text = _double_quoted(written);
        if text != written {
            edits.insert(token.b0, text);
        }
    }
    let mut pending = vec![ParseTree::ROOT];
    while let Some(node) = pending.pop() {
        let rule = tree.rule_of(node);
        if rule == RULE_orderItem {
            // `asc` and `nulls last` are the default order.
            let last = tree.tok(node, LAST);
            let nulls = last.and(tree.tok(node, NULLS));
            for word in [tree.tok(node, ASC), nulls, last].into_iter().flatten() {
                edits.insert(tree.tk(word).b0, String::new());
            }
        } else if (rule == RULE_importStatement || rule == RULE_exportStatement)
            && let Some(opening) = tree.tok(node, LPAREN)
        {
            let closing = tree.tok(node, RPAREN).expect("a module list closes");
            let kids = &tree.n(node).kids;
            if tree.tk(opening).line == tree.tk(closing).line {
                edits.insert(tree.tk(opening).b0, String::new());
                edits.insert(tree.tk(closing).b0, String::new());
                // A trailing comma or the last item.
                if let Ch::T(last) = kids[kids.len() - 3] {
                    edits.insert(tree.tk(last).b0, String::new());
                }
            }
        } else if rule == RULE_groupingSets
            && let Some(opening) = tree.tok(node, LPAREN)
        {
            named.insert(tree.tk(opening).b0);
        } else if rule == RULE_groupingSet && tree.tok(node, LPAREN).is_none() {
            // `grouping sets(a, ...)`: a set of one key takes its parentheses.
            let set = tree.n(node);
            let (first, last) = (tree.tk(set.start), tree.tk(set.end - 1));
            if first.b0 == last.b0 {
                edits.insert(first.b0, format!("({})", first.text(body)));
            } else {
                edits.insert(first.b0, format!("({}", first.text(body)));
                edits.insert(last.b0, format!("{})", last.text(body)));
            }
        } else if rule == RULE_additiveExpression || rule == RULE_qualifyAdditiveExpression {
            binary.extend(tree.n(node).kids.iter().filter_map(|child| match child {
                Ch::T(sign) => Some(tree.tk(*sign).b0),
                Ch::N(_) => None,
            }));
        } else if rule == RULE_typeArgument
            && let Some(assign) = tree.tok(node, ASSIGN)
        {
            named.insert(tree.tk(assign).b0);
        }
        pending.extend(tree.n(node).kids.iter().filter_map(|child| match child {
            Ch::N(child) => Some(*child),
            Ch::T(_) => None,
        }));
    }
    (edits, binary, named)
}

/// py: `source_format.py:205` — a string literal with double quotes and the same value: an
/// escaped single quote loses its backslash, a double quote gains one.
pub fn _double_quoted(text: &str) -> String {
    let mut inner = text.chars();
    inner.next();
    inner.next_back();
    let mut written = String::from("\"");
    while let Some(c) = inner.next() {
        if c == '\\' {
            match inner.next() {
                Some('\'') => written.push('\''),
                Some(next) => {
                    written.push('\\');
                    written.push(next);
                }
                None => written.push('\\'),
            }
        } else if c == '"' {
            written.push_str("\\\"");
        } else {
            written.push(c);
        }
    }
    written.push('"');
    written
}

/// py: `source_format.py:218` — the text with each token of `edits` written as it says.
pub fn _respelled(body: &str, raw: &[Tok], edits: &Edits) -> String {
    let mut parts = String::with_capacity(body.len());
    let mut cursor = 0usize;
    for token in raw {
        if let Some(text) = edits.get(&token.b0) {
            parts.push_str(&body[cursor..token.b0 as usize]);
            parts.push_str(text);
            cursor = token.b1 as usize;
        }
    }
    parts.push_str(&body[cursor..]);
    parts
}

/// py: `source_format.py:230` — the lexer's tokens, those left once parentheses join their lines,
/// and whether lexing failed (over the token budget; the lexer reads every other character as a
/// token, so it reports no other error).
pub fn _tokens(body: &str) -> (Vec<Tok>, IndentationResult, bool) {
    let lexed = lex(body, parser_api::_MAX_NON_EOF_TOKENS);
    let failed = lexed.over_budget.is_some();
    let joined = join_parenthesized_lines(&lexed.tokens);
    (lexed.tokens, joined, failed)
}

/// py: `source_format.py:254` — what the parser reads, where blank and comment lines add no
/// NEWLINE, with each token of `edits` written as it says; `None` when the source does not lex,
/// join or indent cleanly.
pub fn _effective_tokens<'a>(
    joined: &IndentationResult,
    errors: bool,
    src: &'a str,
    edits: &'a Edits,
) -> Option<Vec<(u16, Option<&'a str>)>> {
    if errors
        || !joined.diagnostics.is_empty()
        || joined.tokens.iter().any(|token| token.ty == UNKNOWN)
    {
        return None;
    }
    let indented = inject_indentation(&joined.tokens, src);
    if !indented.diagnostics.is_empty() {
        return None;
    }
    let mut effective = Vec::with_capacity(indented.tokens.len());
    let mut previous: Option<u16> = None;
    for token in &indented.tokens {
        if !matches!(token.ty, NEWLINE | INDENT | DEDENT) {
            let text = edits
                .get(&token.b0)
                .map_or_else(|| token.text(src), String::as_str);
            // Only a respelled name holds parentheses beside its text.
            let name = !matches!(token.ty, LPAREN | RPAREN);
            let opened = text.strip_prefix('(').filter(|_| name);
            if opened.is_some() {
                effective.push((LPAREN, Some("(")));
            }
            let text = opened.unwrap_or(text);
            let closed = text.strip_suffix(')').filter(|_| name);
            let text = closed.unwrap_or(text);
            if !text.is_empty() {
                effective.push((token.ty, Some(text)));
            }
            if closed.is_some() {
                effective.push((RPAREN, Some(")")));
            }
        } else if token.ty != NEWLINE || previous.is_some_and(|ty| ty != NEWLINE) {
            effective.push((token.ty, None));
        }
        previous = Some(token.ty);
    }
    Some(effective)
}

/// py: `source_format.py:294` — split the source at its NEWLINE tokens, which `kept` names by
/// start when they survive joining; comments are in the gaps. A token of `edits` is written as
/// it says; one that goes takes the blanks before it along, or leaves them to the next token
/// when it is a `(`, and a line that only held such tokens goes too. When the line began with
/// one that goes, the rest of the line keeps that token's column, and a comma right after it
/// moves to the end of the last line before that is not blank, unless that line has a comment.
/// Given `gaps`, the starts of the binary `+` and `-` and those of the `=` of a named type
/// argument, the gap between two tokens of a line is written as `_gap` says; without them, as
/// written.
pub fn _lines(
    body: &str,
    raw: &[Tok],
    kept: &HashSet<u32>,
    edits: &Edits,
    gaps: Option<(&HashSet<u32>, &HashSet<u32>)>,
) -> Vec<_Line> {
    let mut lines: Vec<_Line> = Vec::new();
    let mut code = String::new();
    let (mut width, mut block, mut cursor, mut module, mut gone, mut led) =
        (0usize, true, 0usize, false, false, false);
    let mut carried: Option<String> = None;
    let mut previous: Option<&Tok> = None; // the last token written
    for token in raw {
        let mut gap: &str = &body[cursor..token.b0 as usize];
        cursor = token.b1 as usize;
        if code.is_empty() {
            let stripped = gap.trim_start_matches([' ', '\t']);
            if !led {
                width += gap.len() - stripped.len();
            }
            gap = stripped;
        }
        let carried_gap = carried.take();
        if let Some(carried_gap) = &carried_gap {
            gap = carried_gap;
        }
        if token.ty == NEWLINE || token.ty == EOF {
            let mut text: &str = &code;
            // A comment runs to the line end, so only this gap can hold one.
            let comment = gap.trim_matches([' ', '\t']);
            if led && text.starts_with(',') {
                let before = lines
                    .iter()
                    .rposition(|line| !line.code.is_empty() || !line.comment.is_empty());
                if let Some(before) = before
                    && lines[before].comment.is_empty()
                {
                    lines[before].code.push(',');
                    text = text[1..].trim_start_matches([' ', '\t']);
                }
            }
            if !text.is_empty() || !comment.is_empty() || !gone {
                lines.push(_Line {
                    width,
                    code: text.to_owned(),
                    comment: comment.to_owned(),
                    block,
                    module,
                });
            }
            width = trailing_indentation(token.text(body)).len();
            block = kept.contains(&token.b0);
            code.clear();
            (module, gone, led) = (false, false, false);
        } else {
            if code.is_empty() {
                module = matches!(token.ty, IMPORT | FROM | EXPORT);
            }
            let text = edits
                .get(&token.b0)
                .map_or(&body[token.b0 as usize..token.b1 as usize], String::as_str);
            if !text.is_empty() {
                if !code.is_empty()
                    && let (Some((binary, named)), Some(previous)) = (gaps, previous)
                {
                    gap = _gap(previous, token, gap, binary, named);
                }
                code.push_str(gap);
                code.push_str(text);
                previous = Some(token);
            } else if token.ty == LPAREN {
                carried = Some(if gap.is_empty() { " " } else { gap }.to_owned());
            }
            led = led || (text.is_empty() && code.is_empty());
            gone = gone || text.is_empty();
        }
    }
    lines
}

/// py: `source_format.py:363` — the one spelling of the gap between two tokens of a line, by the
/// first rule that applies: between two `-`, or a unary sign and the sign after it, a blank stays
/// one space and no blank stays none; no blank before `,` `)` `:` or after `(`, around `.` or the
/// `=` of a named type argument, or after `@` or a unary sign; one space after `,` and `:` and
/// around a comparison, `=`, `->`, `|`, `*`, `/`, `%` or a binary sign; and one space for any
/// other gap that holds a blank.
pub fn _gap(
    before: &Tok,
    after: &Tok,
    gap: &str,
    binary: &HashSet<u32>,
    named: &HashSet<u32>,
) -> &'static str {
    let written = if gap.is_empty() { "" } else { " " };
    let sign = |ty| matches!(ty, PLUS | MINUS);
    let spaced = |ty| {
        matches!(
            ty,
            EQ | NE | LE | GE | LT | GT | ASSIGN | ARROW | PIPE | STAR | SLASH | PERCENT
        )
    };
    let unary = sign(before.ty) && !binary.contains(&before.b0);
    if sign(after.ty) && (unary || before.ty == MINUS && after.ty == MINUS) {
        return written;
    }
    if matches!(after.ty, COMMA | RPAREN | COLON | DOT)
        || matches!(before.ty, LPAREN | DOT | AT)
        || named.contains(&before.b0)
        || named.contains(&after.b0)
        || unary
    {
        return "";
    }
    if matches!(before.ty, COMMA | COLON)
        || spaced(before.ty)
        || spaced(after.ty)
        || binary.contains(&before.b0)
        || binary.contains(&after.b0)
    {
        return " ";
    }
    written
}

/// The argument list of a type, `tokens` of `body`, on one line with the blanks of
/// [`format_source`], and without a parse: an `=` there names an argument, and a sign after a value
/// is binary.
/// shortcut: a keyword that is a name there counts as no value, so `row - 1` gives `row -1`; read
/// the tree when an argument can be more than a constant.
#[must_use]
pub fn type_arguments_text(body: &str, tokens: &[Tok]) -> String {
    let (mut binary, mut named) = (HashSet::new(), HashSet::new());
    let mut text = String::new();
    let mut before: Option<&Tok> = None;
    for token in tokens.iter().filter(|token| token.ty != NEWLINE) {
        if let Some(before) = before {
            let value = matches!(
                before.ty,
                IDENTIFIER | NUMBER | STRING | TRUE | FALSE | NULL | NONE | RPAREN
            );
            if token.ty == ASSIGN {
                named.insert(token.b0);
            } else if value && matches!(token.ty, PLUS | MINUS) {
                binary.insert(token.b0);
            }
            let touches = token.ty == LPAREN && called(before.ty);
            let gap = if touches { "" } else { " " };
            text.push_str(_gap(before, token, gap, &binary, &named));
        }
        let written = token.text(body);
        if token.ty == STRING {
            text.push_str(&_double_quoted(written));
        } else {
            text.push_str(written);
        }
        before = Some(token);
    }
    text
}

/// py: `indentation.py:227` — the indentation after the final line break of a NEWLINE token.
fn trailing_indentation(text: &str) -> &str {
    text.rfind(['\n', '\r']).map_or("", |at| &text[at + 1..])
}

/// py: `source_format.py:399` — each line's code and comment in order; a comment without code
/// is a full-line comment.
pub fn _written(lines: &[_Line]) -> Vec<(&str, &str)> {
    lines
        .iter()
        .filter(|line| !line.code.is_empty() || !line.comment.is_empty())
        .map(|line| (line.code.as_str(), line.comment.as_str()))
        .collect()
}

/// py: `source_format.py:406` — the lines at their indentation, with the blank lines they keep.
pub fn _render(lines: &[_Line], newline: &str) -> String {
    let indents = _indents(lines);
    let entries: Vec<(usize, &_Line, usize)> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.code.is_empty() || !line.comment.is_empty())
        .map(|(index, line)| (index, line, indents[index]))
        .collect();
    // A top-level entry is a declaration line or a comment line at column 0.
    let top: Vec<bool> = entries
        .iter()
        .map(|(_, line, indent)| line.block && *indent == 0)
        .collect();
    let mut blank: Vec<bool> = entries
        .iter()
        .enumerate()
        .map(|(position, (index, _, _))| position > 0 && index - entries[position - 1].0 > 1)
        .collect();
    // Exactly one blank line between top-level declarations, and none between two consecutive
    // imports or exports; the comment lines at column 0 over a declaration belong to it, so the
    // blank line goes above them and none stays among them, except one written under the
    // comment lines that open the file. The comment lines that no declaration follows keep
    // their blank lines.
    let head = (0..entries.len())
        .find(|&position| !entries[position].1.code.is_empty() || blank[position])
        .unwrap_or(0);
    let opened = head < blank.len() && blank[head];
    let mut module = false;
    for (start, (_, line, _)) in entries.iter().enumerate() {
        if !top[start] || line.code.is_empty() {
            continue;
        }
        let mut first = start;
        while first > 0 && top[first - 1] && entries[first - 1].1.code.is_empty() {
            first -= 1;
        }
        blank[first] = first > 0 && !(module && line.module);
        for item in &mut blank[first + 1..=start] {
            *item = false;
        }
        module = line.module;
    }
    if opened {
        blank[head] = true;
    }
    let mut text = String::new();
    for (position, (_, line, indent)) in entries.iter().enumerate() {
        if blank[position] {
            text.push_str(newline);
        }
        text.push_str(&" ".repeat(*indent));
        text.push_str(&line.code);
        if !line.code.is_empty() && !line.comment.is_empty() {
            text.push_str("  ");
        }
        text.push_str(&line.comment);
        text.push_str(newline);
    }
    text
}

/// py: `source_format.py:452` — four spaces per block; a comment line takes the indentation of
/// the line it precedes, or that of the deeper block it was written in; a line inside
/// parentheses moves with the line it continues.
pub fn _indents(lines: &[_Line]) -> Vec<usize> {
    let mut indents = vec![0usize; lines.len()];
    let mut widths = vec![0usize];
    let mut shift: i64 = 0;
    // Comment lines and their written depth.
    let mut pending: Vec<(usize, usize)> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !line.block {
            indents[index] = (line.width as i64 + shift).max(0) as usize;
        } else if line.code.is_empty() {
            let depth = widths.iter().filter(|w| **w <= line.width).count() - 1;
            pending.push((index, depth));
        } else {
            while widths.last().is_some_and(|w| *w > line.width) {
                widths.pop();
            }
            if widths.last().is_some_and(|w| *w < line.width) {
                widths.push(line.width);
            }
            let depth = widths.len() - 1;
            for (comment, written) in pending.drain(..) {
                indents[comment] = 4 * depth.max(written);
            }
            indents[index] = 4 * depth;
            shift = indents[index] as i64 - line.width as i64;
        }
    }
    for (comment, written) in pending {
        indents[comment] = 4 * written;
    }
    indents
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A result that would lose the source, or exceed the size bound, is refused, never
    /// returned (ported from `tests/test_cli_format.py`'s patched `_render` and size budget).
    #[test]
    fn a_result_that_loses_the_source_or_the_bound_is_refused() {
        let source = "shape A:\n  id: Int\n";
        let lost =
            format_source_with(source, None, |_, _| String::new(), &|l| l, &|e| e).unwrap_err();
        assert_eq!(
            lost.0,
            "formatting would not keep the source's tokens, comments and blocks; \
             nothing was printed or written"
        );
        let long = format_source_with(
            source,
            None,
            |lines, newline| {
                _render(lines, newline) + &" ".repeat(parser_api::_MAX_SOURCE_UTF8_BYTES)
            },
            &|l| l,
            &|e| e,
        )
        .unwrap_err();
        assert_eq!(
            long.0,
            "the formatted source would exceed the maximum supported size of 1048576 UTF-8 \
             bytes; nothing was printed or written"
        );
        let kept = format_source_with(source, None, _render, &|l| l, &|e| e).unwrap();
        assert_eq!(kept.source.as_deref(), Some("shape A:\n    id: Int\n"));
    }

    mod format_cases {
        #![allow(dead_code)]
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/forge_l5fp_front1/format_cases.rs"
        ));
    }

    const NOT_KEPT_MESSAGE: &str = "would not keep the source's";

    /// `_checked(text)`: a leading tab, the effective tokens, and each line's code and comment.
    #[allow(clippy::type_complexity)]
    fn checked(
        text: &str,
    ) -> (
        bool,
        Option<Vec<(u16, Option<String>)>>,
        Vec<(String, String)>,
    ) {
        let (raw, joined, errors) = _tokens(text);
        let edits = Edits::new();
        let effective = _effective_tokens(&joined, errors, text, &edits).map(|tokens| {
            tokens
                .into_iter()
                .map(|(ty, item)| (ty, item.map(str::to_owned)))
                .collect()
        });
        let written = _written(&_lines(text, &raw, &HashSet::new(), &edits, None))
            .into_iter()
            .map(|(code, comment)| (code.to_owned(), comment.to_owned()))
            .collect();
        (
            !find_leading_tab_diagnostics(text).is_empty(),
            effective,
            written,
        )
    }

    /// tests/test_parser_format.py::test_output_that_does_not_keep_the_source_is_refused
    #[test]
    fn test_output_that_does_not_keep_the_source_is_refused() {
        for (id, source, output, differs) in format_cases::NOT_KEPT {
            let (before, after) = (checked(source), checked(output));
            let actual = (
                before.0 != after.0,
                before.1 != after.1,
                before.2 != after.2,
            );
            assert_eq!(actual, *differs, "{id}");
            let refused =
                format_source_with(source, None, |_, _| (*output).to_owned(), &|l| l, &|e| e)
                    .unwrap_err();
            assert!(refused.0.contains(NOT_KEPT_MESSAGE), "{id}: {refused:?}");
        }
    }

    /// tests/test_parser_format.py::test_effective_tokens_refuse_any_reported_or_unknown_token
    ///
    /// Python passes the reported diagnostics; Rust's `_effective_tokens` takes the lexer's
    /// over-budget flag beside the joined result, whose own diagnostics it reads. The patched
    /// `inject_indentation` that reports a diagnostic is the pass that turns every result into
    /// `None`.
    #[test]
    fn test_effective_tokens_refuse_any_reported_or_unknown_token() {
        let source = "shape A:\n  id: Int\n";
        let (_, joined, errors) = _tokens(source);
        let edits = Edits::new();
        assert!(!errors && _effective_tokens(&joined, errors, source, &edits).is_some());
        assert!(_effective_tokens(&joined, true, source, &edits).is_none());
        let (_, unknown, unknown_errors) = _tokens("\x01\n");
        assert!(_effective_tokens(&unknown, unknown_errors, "\x01\n", &edits).is_none());
        let reported = find_leading_tab_diagnostics("shape A:\n\tid: Int\n");
        assert!(!reported.is_empty());
        let unjoined = IndentationResult {
            tokens: joined.tokens.clone(),
            diagnostics: reported,
        };
        assert!(_effective_tokens(&unjoined, false, source, &edits).is_none());
        let refused = format_source_with(source, None, _render, &|l| l, &|_| None).unwrap_err();
        assert!(refused.0.contains(NOT_KEPT_MESSAGE), "{refused:?}");
    }

    /// tests/test_parser_format.py::test_the_check_compares_the_text_apart_from_blanks
    #[test]
    fn test_the_check_compares_the_text_apart_from_blanks() {
        let lose_comments = |lines: Vec<_Line>| -> Vec<_Line> {
            lines
                .into_iter()
                .map(|line| _Line {
                    comment: String::new(),
                    ..line
                })
                .collect()
        };
        let kept = format_source_with(
            "shape A:\n    id: Int\n",
            None,
            _render,
            &lose_comments,
            &|e| e,
        )
        .unwrap();
        assert_eq!(kept.source.as_deref(), Some("shape A:\n    id: Int\n"));
        let refused = format_source_with(
            "shape A:  # a\n    id: Int\n",
            None,
            _render,
            &lose_comments,
            &|e| e,
        )
        .unwrap_err();
        assert!(refused.0.contains(NOT_KEPT_MESSAGE), "{refused:?}");
    }

    /// tests/test_parser_format.py::test_the_check_refuses_when_neither_side_can_be_compared
    #[test]
    fn test_the_check_refuses_when_neither_side_can_be_compared() {
        let refused = format_source_with("shape A:\n  id: Int\n", None, _render, &|l| l, &|_| None)
            .unwrap_err();
        assert!(refused.0.contains(NOT_KEPT_MESSAGE), "{refused:?}");
    }

    /// Without a parse, a type's arguments have the text that [`canonical_source`] gives them.
    #[test]
    fn the_arguments_of_a_type_need_no_parse() {
        for written in [
            "Timestamp( tz = 'UTC' )",
            "Text(\n    max=20,  # most\n    note = 'it is \"q\"'\n)",
            "Text(note=\"a (b)\", 1 ,)",
            "Text(-1, + 1, - -1, --1)",
            "Text(max=2*3-1, least = (1+2)-3)",
            "Text(max=1 if True else -2)",
            "Text(max=a.b >= -1 and not (c), at=f (x, order by y desc))",
            "Text()",
        ] {
            let tokens = _tokens(written).0;
            let last = tokens.iter().rposition(|token| token.ty == RPAREN);
            let text = type_arguments_text(written, &tokens[1..=last.expect("a closed list")]);
            let whole = canonical_source(&format!("type T = {written}\n"));
            let name = tokens[0].text(written);
            assert_eq!(whole, Ok(format!("type T = {name}{text}\n")));
        }
    }

    /// tests/test_cli_format.py::test_fmt_fails_closed_when_the_result_would_not_keep_the_source
    ///
    /// Python patches `source_format._render` to drop the source; the CLI prints the refusal
    /// after the path in every mode (`pietto-cli-core` drives that branch with the size bound).
    #[test]
    fn test_fmt_fails_closed_when_the_result_would_not_keep_the_source() {
        let messy = "shape A:\r\n  id: Int   \r\n";
        let refused = format_source_with(
            messy,
            Some(StrOrPath::Str(&"a.pietto".into())),
            |_, _| String::new(),
            &|l| l,
            &|e| e,
        )
        .unwrap_err();
        assert_eq!(
            refused.0,
            "formatting would not keep the source's tokens, comments and blocks; \
             nothing was printed or written"
        );
    }
}
