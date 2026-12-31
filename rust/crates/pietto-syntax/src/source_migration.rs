//! Mirror of `pietto.source_migration` (`src/pietto/source_migration.py`, 1244 lines; Pietto
//! 191f0eed): lossless spelling migration using the compiler's bounded concrete parse tree.
//!
//! Offsets are byte offsets into the source without its BOM (Python counts code points; every
//! comparison and slice keeps the same order and text). A token's start is [`s`], one past its
//! end [`e`]; a context's first and last tokens are [`first`] and [`stop`].
#![cfg_attr(not(test), deny(clippy::panic, clippy::unwrap_used))]
#![allow(clippy::too_many_arguments)] // Python signatures kept (RS-6)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{
    Ast, AuthoredJoinKind, Definition, Expr, Id, ModuleStatement, RelationBody, Script, SelectFrom,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation, StrOrPath, source_path};

use crate::cst::{Ch, Cst, NO_PARENT};
use crate::lexer::Tok;
use crate::parser_api::{self, ParseResult, ParseTree, ReadError, Reading};
use crate::tokens::*;

/// py: `source_migration.py:30` — (start, end, replacement).
pub type _Edit = (usize, usize, String);

/// py: `source_migration.py:33`
pub const _LITERAL_WORDS: &[&str] = &["True", "False", "None", "true", "false", "null"];

/// py: `source_migration.py:37` — complete migrated source, or diagnostics without partial output.
#[derive(Debug, Clone)]
pub struct MigrationResult {
    pub source: Option<String>,
    pub diagnostics: Vec<Arc<Diagnostic>>,
}

type Path<'p> = Option<StrOrPath<'p>>;
type Rows = HashMap<String, Option<HashSet<String>>>;
type Clashes = HashMap<(u32, u32), &'static str>;

/// py: `source_migration.py:44` — read a bounded UTF-8 input (a `pathlib.Path`) without changing
/// it.
pub fn migrate_file(path: &pyvalue::PyStr) -> Result<MigrationResult, ReadError> {
    let Some(source) = parser_api::read_bounded(path)? else {
        return Ok(MigrationResult {
            source: None,
            diagnostics: parser_api::size_failure_result(path).diagnostics,
        });
    };
    Ok(migrate_source(&source, Some(StrOrPath::Path(path))))
}

/// py: `source_migration.py:62` — rewrite admitted legacy spellings while retaining all untouched
/// bytes.
pub fn migrate_source(source: &str, path: Path<'_>) -> MigrationResult {
    let modern = _modern_parse(source, path);
    let (legacy, legacy_tree) = parser_api::_parse_migration_source(source, path, false);
    let prefix = if source.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let body = &source[prefix.len()..];
    let mut legacy_tokens = true;
    let (read, tree) = match (legacy.ast, legacy_tree) {
        (Some(_), Some(tree)) => (legacy, tree),
        _ => {
            // Modern tokens the old reader cannot read, such as `T | None`, beside spellings the
            // modern syntax retired: read it as modern to migrate.
            let (read, tree) = parser_api::_parse_migration_source(source, path, true);
            if modern.ast.is_some() {
                let lines = tree.as_ref().map_or(&[][..], |tree| &tree.headers[..]);
                return _without_header(prefix, body, _header(lines, body, path), modern);
            }
            match (read.ast, tree) {
                (Some(_), Some(tree)) => {
                    legacy_tokens = false;
                    (read, tree)
                }
                _ => {
                    // Each reading refuses words of the other: the one that gets further before
                    // each of its errors reads the source as it was written.
                    let places = |reading: &ParseResult| -> Vec<(i64, i64)> {
                        let places = reading.diagnostics.iter().map(|found| &found.location);
                        let places = places.map(|at| (at.line, at.column));
                        places.chain([(i64::MAX, 0)]).collect()
                    };
                    let old = places(&legacy) > places(&read);
                    return MigrationResult {
                        source: None,
                        diagnostics: if old { legacy } else { read }.diagnostics,
                    };
                }
            }
        }
    };
    let c = tree.cst();
    let (ast, script) = (&read.nodes, read.ast.expect("a read tree has its AST"));
    // A bare type is unknown in 0.1.4 and never None in modern syntax, so its meaning is
    // ambiguous whenever the source also has a modern reading: the whole source parses as
    // modern, or the tree was read with modern tokens.
    let ambiguous = modern.ast.is_some() || !legacy_tokens;

    let header = _header(&tree.headers, body, path);
    if modern.ast.is_some()
        && tree.headers.iter().any(|(keyword, value)| {
            keyword.text(body) == "pietto" && value.text(body).contains('_')
        })
    {
        // A digit separator is modern spelling (see _modern_only_context).
        return _without_header(prefix, body, header, modern);
    }
    let mut diagnostics: Vec<Arc<Diagnostic>> = header.1.clone();
    let script_node = ast.get(script);
    let float_is_callable = script_node.definitions.iter().any(|definition| {
        let name = match definition {
            Definition::FunctionDef(id) => Some(ast.get(*id).name.as_str()),
            Definition::ConstraintDef(id) => Some(ast.get(*id).name.as_str()),
            Definition::DeriveDef(id) => Some(ast.get(*id).name.as_str()),
            _ => None,
        };
        name == Some("Float")
    }) || script_node
        .relationship_templates
        .iter()
        .any(|template| ast.get(*template).name == "Float");
    let relationships: HashSet<&str> = script_node
        .relationship_templates
        .iter()
        .map(|template| ast.get(*template).name.as_str())
        .collect();
    let window_clashes = _window_input_clashes(ast, script);
    // Only a source that the modern parser refuses and the old reader reads migrates its ORDER
    // BY keys; one that also uses modern spelling has no old reading to keep, and `check`
    // reports a key of it that is ambiguous.
    let source_rows = (modern.ast.is_none() && legacy_tokens).then(|| _source_rows(ast, script));
    let context = Context {
        c: &c,
        source: body,
        path,
        float_is_callable,
        legacy_tokens,
        window_clashes: &window_clashes,
        source_rows: source_rows.as_ref(),
        ambiguous,
        relationships: &relationships,
    };
    let mut edits: HashMap<u32, Vec<_Edit>> = HashMap::new();
    let mut pending = vec![(ParseTree::ROOT, false)];
    while let Some((node, visited)) = pending.pop() {
        let children = rule_children(&c, node);
        if !visited {
            if modern.ast.is_some() && _modern_only_context(&c, node) {
                return _without_header(prefix, body, header, modern);
            }
            pending.push((node, true));
            pending.extend(children.iter().rev().map(|child| (*child, false)));
            continue;
        }
        let changes: Vec<_Edit> = children
            .iter()
            .flat_map(|child| edits.remove(child).expect("a child is rewritten first"))
            .collect();
        let rewritten = _rewrite(&context, node, changes, &mut diagnostics);
        edits.insert(node, rewritten);
    }
    if !diagnostics.is_empty() {
        diagnostics.sort_by_key(|item| (item.location.line, item.location.column));
        return MigrationResult {
            source: None,
            diagnostics,
        };
    }
    if modern.ast.is_some() {
        return _without_header(prefix, body, header, modern);
    }
    let changes = edits
        .remove(&ParseTree::ROOT)
        .expect("the root is rewritten");
    if changes.is_empty() {
        return MigrationResult {
            source: None,
            diagnostics: modern.diagnostics,
        };
    }
    let first_edit = changes
        .iter()
        .map(|edit| edit.0)
        .min()
        .expect("there are changes");
    let mut all = changes;
    all.extend(header.0);
    let migrated = format!("{prefix}{}", _render(body, 0, body.len(), &all));
    let checked = _modern_parse(&migrated, path);
    if checked.ast.is_none() {
        let token = _first_token(&c, ParseTree::ROOT, first_edit);
        return MigrationResult {
            source: None,
            diagnostics: vec![_manual(
                c.tk(token),
                path,
                "This source needs manual migration; the complete rewrite is not accepted by \
                 the modern grammar. No migrated source was emitted."
                    .to_owned(),
                None,
            )],
        };
    }
    MigrationResult {
        source: Some(migrated),
        diagnostics: checked.diagnostics,
    }
}

/// The facts `_rewrite` reads besides its context and edits.
struct Context<'a, 'p> {
    c: &'a Cst<'a>,
    source: &'a str,
    path: Path<'p>,
    float_is_callable: bool,
    legacy_tokens: bool,
    window_clashes: &'a Clashes,
    source_rows: Option<&'a Rows>,
    ambiguous: bool,
    relationships: &'a HashSet<&'a str>,
}

// ---- the parse tree as ANTLR's contexts read it -----------------------------------------------

/// A token's `start` (an INDENT's text is its indentation, but it starts at the token it
/// anchors to, where that NEWLINE's text ends).
fn s(c: &Cst<'_>, token: u32) -> usize {
    let token = c.tk(token);
    if token.ty == INDENT {
        token.b1 as usize
    } else {
        token.b0 as usize
    }
}

/// A token's `stop + 1`.
fn e(c: &Cst<'_>, token: u32) -> usize {
    c.tk(token).b1 as usize
}

/// `ctx.start`.
fn first(c: &Cst<'_>, node: u32) -> u32 {
    c.n(node).start
}

/// `ctx.stop`.
fn stop(c: &Cst<'_>, node: u32) -> u32 {
    c.n(node).end - 1
}

fn rule_name(c: &Cst<'_>, node: u32) -> &'static str {
    RULES[usize::from(c.rule_of(node))]
}

fn rule_children(c: &Cst<'_>, node: u32) -> Vec<u32> {
    c.n(node)
        .kids
        .iter()
        .filter_map(|child| match child {
            Ch::N(child) => Some(*child),
            Ch::T(_) => None,
        })
        .collect()
}

/// `ctx.getToken(ty, i)`: the `i`th terminal child of type `ty`.
fn nth_token(c: &Cst<'_>, node: u32, ty: u16, i: usize) -> Option<u32> {
    c.n(node)
        .kids
        .iter()
        .filter_map(|child| match child {
            Ch::T(token) if c.tk(*token).ty == ty => Some(*token),
            _ => None,
        })
        .nth(i)
}

fn first_text<'a>(c: &Cst<'a>, node: u32) -> &'a str {
    c.tk_text(first(c, node))
}

/// The byte offset where the line holding `offset` starts (`token.start - token.column`).
fn line_start(source: &str, offset: usize) -> usize {
    source[..offset].rfind(['\n', '\r']).map_or(0, |at| at + 1)
}

/// `str.isspace` of one character.
fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

// ---- the header -----------------------------------------------------------------------------

/// py: `source_migration.py:156`
pub type _Header = (Vec<_Edit>, Vec<Arc<Diagnostic>>);

/// py: `source_migration.py:160` — the rest of a header line after its value: up to a comment,
/// or through the line break.
fn header_line_end(body: &str, at: usize) -> Option<usize> {
    let rest = &body[at..];
    let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let after = &rest[blanks..];
    let taken = if after.is_empty() || after.starts_with('#') {
        0
    } else if after.starts_with("\r\n") {
        2
    } else if after.starts_with(['\n', '\r']) {
        1
    } else {
        return None;
    };
    Some(at + blanks + taken)
}

/// py: `source_migration.py:173` — the deletion of each header line that has no effect, and
/// PIE-P1011 at a `mode loose` or `mode strict` line, which sets the check mode, and at a legacy
/// name `True`, `False` or `None` as a line's value.
pub fn _header(lines: &[(Tok, Tok)], body: &str, path: Path<'_>) -> _Header {
    let mut edits = Vec::new();
    let mut manual = Vec::new();
    for (start, value) in lines {
        let keyword = start.text(body);
        let value_text = value.text(body);
        if matches!(value_text, "True" | "False" | "None") {
            let value = (value, value_text);
            manual.push(_legacy_literal_name(value, value, path));
        }
        if keyword == "mode" && value_text != "checked" {
            let hint = format!(
                "Delete it; in a single file pass `--check-mode {value_text}` instead; a project \
                 never applied it."
            );
            let mut refusal = _manual(
                start,
                path,
                format!(
                    "The header line `mode {value_text}` needs manual migration, as it sets the \
                     check mode. {hint} No migrated source was emitted."
                ),
                Some((value, value_text)),
            );
            Arc::make_mut(&mut refusal).suggestion = Some(hint.into());
            manual.push(refusal);
        } else if let Some(end) = header_line_end(body, value.b1 as usize) {
            edits.push((start.b0 as usize, end, String::new()));
        } else {
            manual.push(_manual(
                start,
                path,
                "Review the text after this header value. No migrated source was emitted.".into(),
                Some((value, value_text)),
            ));
        }
    }
    (edits, manual)
}

/// py: `source_migration.py:189` — a modern source without its header lines, byte-for-byte
/// otherwise.
pub fn _without_header(
    prefix: &str,
    body: &str,
    header: _Header,
    modern: ParseResult,
) -> MigrationResult {
    if !header.1.is_empty() {
        return MigrationResult {
            source: None,
            diagnostics: header.1,
        };
    }
    MigrationResult {
        source: Some(format!(
            "{prefix}{}",
            _render(body, 0, body.len(), &header.0)
        )),
        diagnostics: modern.diagnostics,
    }
}

/// py: `source_migration.py:201` — the modern parse without its warnings, such as PIE-P1009,
/// which `check` reports: `migrate` reports only what stops it. It admits the header lines,
/// which `migrate` deletes.
pub fn _modern_parse(source: &str, path: Path<'_>) -> ParseResult {
    let reading = Reading {
        modern: true,
        admit: true,
        header: true,
    };
    let mut result = parser_api::_parse_contained(source, path, reading, None);
    result
        .diagnostics
        .retain(|item| item.severity == Severity::Error);
    result
}

/// py: `source_migration.py:220` — identify source forms excluded by the legacy grammar, before
/// AST normalization.
pub fn _modern_only_context(c: &Cst<'_>, node: u32) -> bool {
    let rule = rule_name(c, node);
    if let Some(number) = c.tok(node, NUMBER)
        && c.tk_text(number).contains('_')
    {
        return true;
    }
    let has = |ty| c.has_tok(node, ty);
    match rule {
        "relationshipTemplate" | "queryLetDeclaration" | "anyExpression" | "generatorTail" => true,
        // A one-line body.
        "constraintDefinition" | "deriveDefinition" => has(RETURN),
        "qualifyBody" => c.rules(node, RULE_qualifyLine).len() > 1,
        "exportStatement" | "groupByClause" | "selectClause" | "partitionByClause"
        | "orderByClause" | "setOperationBody" | "qualifyClause" => !has(COLON),
        "sourceDefinition" | "checkDefinition" | "uniqueDefinition" | "indexDefinition" => {
            has(ASSIGN)
        }
        "importStatement" => has(FROM),
        "joinClause" => !has(AS),
        "tableBody" => {
            // A WHERE before a JOIN; the legacy body has its one WHERE after them.
            let steps = c.rules(node, RULE_relationStep);
            let last_join = steps
                .iter()
                .rposition(|step| c.rule(*step, RULE_joinClause).is_some());
            steps[..last_join.unwrap_or(0)]
                .iter()
                .any(|step| c.rule(*step, RULE_whereClause).is_some())
        }
        "expressionWindow" | "qualifyInlineWindowSpec" => has(LPAREN),
        "namedWindowDeclaration" => has(LET),
        "satisfyingClause" => has(HAVING),
        "nullabilityModifier" => has(PIPE),
        "comparisonExpression" | "qualifyComparisonExpression" => {
            c.rules(node, RULE_comparisonOperator).len() > 1 || has(NONE)
        }
        "constraintBody" | "deriveBody" if has(RETURN) => !_legacy_return_expression(
            c,
            c.rule(node, RULE_expression)
                .expect("a return body has its expression"),
        ),
        _ => false,
    }
}

/// py: `source_migration.py:288` — whether a preceding `return` identifier forms a legacy
/// expression.
pub fn _legacy_return_expression(c: &Cst<'_>, expression: u32) -> bool {
    let mut lead = first(c, expression);
    if matches!(c.tk(lead).ty, LPAREN | PLUS | MINUS) {
        return true;
    }
    if c.tk(lead).ty == NOT {
        lead = _first_token(c, expression, e(c, lead));
    }
    if c.tk(lead).ty != IN {
        return false;
    }
    let opening = _first_token(c, expression, e(c, lead));
    if c.tk(opening).ty != LPAREN {
        return false;
    }
    let mut pending = vec![expression];
    while let Some(context) = pending.pop() {
        if matches!(rule_name(c, context), "callSuffix" | "callArguments")
            && s(c, first(c, context)) == s(c, opening)
        {
            // A legacy membership cannot be the left operand of arithmetic/comparison.
            return e(c, stop(c, context)) == e(c, stop(c, expression))
                || matches!(
                    c.tk(_first_token(c, expression, e(c, stop(c, context)))).ty,
                    AND | OR | IF
                );
        }
        pending.extend(rule_children(c, context));
    }
    // Without the matching suffix we cannot rule out a legacy reading.
    // Keep it ambiguous so that migration requires manual review.
    true
}

/// py: `source_migration.py:323`
pub fn _replace(c: &Cst<'_>, token: u32, text: &str) -> _Edit {
    (s(c, token), e(c, token), text.to_owned())
}

/// py: `source_migration.py:327` — `source[start:end]` with the edits inside it applied.
pub fn _render(source: &str, start: usize, end: usize, edits: &[_Edit]) -> String {
    let mut sorted: Vec<&_Edit> = edits.iter().collect();
    sorted.sort_by_key(|edit| (edit.0, edit.1));
    let mut pieces = String::new();
    let mut cursor = start;
    for (begin, stop, replacement) in sorted {
        if *begin < start || *stop > end {
            continue;
        }
        assert!(*begin >= cursor, "migration edits must not overlap");
        pieces.push_str(&source[cursor..*begin]);
        pieces.push_str(replacement);
        cursor = *stop;
    }
    pieces.push_str(&source[cursor..end]);
    pieces
}

/// py: `source_migration.py:340` — the last token of a context that is not layout.
pub fn _last_token(c: &Cst<'_>, node: u32) -> u32 {
    c.last_sig(node)
        .expect("successful migration context has no source token")
}

/// py: `source_migration.py:356` — the first token of a context at or after `offset`, else its
/// first token.
pub fn _first_token(c: &Cst<'_>, node: u32, offset: usize) -> u32 {
    let n = c.n(node);
    (n.start..n.end)
        .find(|token| s(c, *token) >= offset)
        .unwrap_or(n.start)
}

/// py: `source_migration.py:383` — PIE-P1011 at a legacy name `True`, `False` or `None`.
fn _legacy_literal_name(
    (start, text): (&Tok, &str),
    stop: (&Tok, &str),
    path: Path<'_>,
) -> Arc<Diagnostic> {
    _manual(
        start,
        path,
        format!(
            "Legacy identifier '{text}' needs manual migration because it is a literal keyword \
             in modern syntax. Confirm the intended meaning and rename any legacy identifier and \
             its references explicitly; no migrated source was emitted."
        ),
        Some(stop),
    )
}

/// py: `source_migration.py:397` — PIE-P1011 at `token`, through `end` (the token and its text).
pub fn _manual(
    token: &Tok,
    path: Path<'_>,
    message: String,
    end: Option<(&Tok, &str)>,
) -> Arc<Diagnostic> {
    Arc::new(Diagnostic::new(
        "PIE-P1011",
        Severity::Error,
        message,
        Arc::new(SourceLocation::new(
            source_path(path),
            i64::from(token.line),
            i64::from(token.col) + 1,
            end.map(|(end, _)| i64::from(end.line)),
            end.map(|(end, text)| i64::from(end.col) + text.chars().count() as i64 + 1),
        )),
        Some(pyvalue::PyStr::from(
            "Rewrite this declaration explicitly, preserving its identities and metadata.",
        )),
    ))
}

/// `_manual` at token `at` of the tree, through token `end`.
fn manual_at(
    context: &Context<'_, '_>,
    at: u32,
    message: String,
    end: Option<u32>,
) -> Arc<Diagnostic> {
    let c = context.c;
    _manual(
        c.tk(at),
        context.path,
        message,
        end.map(|end| (c.tk(end), c.tk_text(end))),
    )
}

/// py: `source_migration.py:389` — collect one context's edits.
fn _rewrite(
    context: &Context<'_, '_>,
    node: u32,
    mut edits: Vec<_Edit>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) -> Vec<_Edit> {
    let c = context.c;
    let source = context.source;
    let rule = rule_name(c, node);
    let colon = c.tok(node, COLON);
    let start = first(c, node);
    let start_text = c.tk_text(start);
    match rule {
        "tableBody" => {
            // A relation body's own rewrites, in order: its ORDER BY keys first, then the windows
            // move: a moved line carries the edits inside it along.
            if let Some(rows) = context.source_rows {
                edits.extend(_input_order_keys(context, node, rows, diagnostics));
            }
            return _move_windows_before_select(context, node, edits, diagnostics);
        }
        "identifier" if matches!(start_text, "True" | "False" | "None") => {
            let end = stop(c, node);
            diagnostics.push(_legacy_literal_name(
                (c.tk(start), start_text),
                (c.tk(end), c.tk_text(end)),
                context.path,
            ));
        }
        "literal" => {
            let modern = match start_text {
                "null" => Some("None"),
                "true" => Some("True"),
                "false" => Some("False"),
                _ => None,
            };
            if let Some(modern) = modern {
                edits.push(_replace(c, start, modern));
            }
        }
        "nullabilityModifier" => {
            if let Some(token) = c.tok(node, NULLABLE) {
                edits.push(_replace(c, token, "| None"));
            }
        }
        "typeExpression" => _rewrite_nullability(context, node, &mut edits, diagnostics),
        "sourceDefinition" => {
            if let Some(token) = c.tok(node, IS) {
                edits.push(_replace(c, token, "="));
            }
        }
        "constraintBody" | "deriveBody" => {
            let expression = c
                .rule(node, RULE_expression)
                .expect("a body has its expression");
            match c.tok(node, RETURN) {
                None => {
                    let at = s(c, first(c, expression));
                    edits.push((at, at, "return ".to_owned()));
                }
                Some(token)
                    if context.legacy_tokens && _legacy_return_expression(c, expression) =>
                {
                    diagnostics.push(manual_at(
                        context,
                        token,
                        "This return body also admits a legacy expression using the identifier \
                         'return'. Confirm its intended meaning explicitly; no migrated source \
                         was emitted."
                            .to_owned(),
                        Some(stop(c, expression)),
                    ));
                }
                Some(_) => {}
            }
        }
        "comparisonExpression" | "qualifyComparisonExpression" => {
            if c.has_tok(node, IS)
                && let Some(token) = c.tok(node, NULL)
            {
                edits.push(_replace(c, token, "None"));
            }
            if let Some(between) = c.tok(node, BETWEEN) {
                let operands = c.rules(
                    node,
                    if rule == "comparisonExpression" {
                        RULE_additiveExpression
                    } else {
                        RULE_qualifyAdditiveExpression
                    },
                );
                let ([value, lower, upper], Some(conjunction)) = (&operands[..], c.tok(node, AND))
                else {
                    diagnostics.push(manual_at(
                        context,
                        between,
                        "Review the bounds of this comparison. No migrated source was emitted."
                            .into(),
                        None,
                    ));
                    return edits;
                };
                let (value, lower, upper) = (*value, *lower, *upper);
                let text_of = |operand| {
                    _render(
                        source,
                        s(c, first(c, operand)),
                        e(c, stop(c, operand)),
                        &edits,
                    )
                };
                let text = [
                    text_of(lower).as_str(),
                    &source[e(c, stop(c, value))..s(c, between)],
                    "<=",
                    &source[e(c, between)..s(c, first(c, lower))],
                    &text_of(value),
                    &source[e(c, stop(c, lower))..s(c, conjunction)],
                    "<=",
                    &source[e(c, conjunction)..s(c, first(c, upper))],
                    &text_of(upper),
                ]
                .concat();
                return vec![(s(c, start), e(c, stop(c, node)), text)];
            }
        }
        "primaryExpression" | "qualifyPrimaryExpression" => {
            if let Some(token) = c.tok(node, CAST) {
                let target = c
                    .rule(node, RULE_typeExpression)
                    .expect("a cast has its target");
                if c.text(target) != "Float" {
                    diagnostics.push(manual_at(
                        context,
                        token,
                        "Only the existing unqualified Float cast has an automatic migration."
                            .to_owned(),
                        None,
                    ));
                } else if context.float_is_callable {
                    diagnostics.push(manual_at(
                        context,
                        token,
                        "Legacy cast to Float needs manual migration because Float is also \
                         declared as a callable; rewriting it would change call resolution."
                            .to_owned(),
                        Some(stop(c, node)),
                    ));
                } else {
                    let as_token = c.tok(node, AS).expect("a cast has its AS");
                    edits.extend([
                        _replace(c, token, "Float"),
                        _replace(c, as_token, ""),
                        (s(c, first(c, target)), e(c, stop(c, target)), String::new()),
                    ]);
                }
            }
        }
        "uniqueDefinition" | "indexDefinition" => {
            let unique = rule == "uniqueDefinition";
            let keyword = c.tok(node, if unique { UNIQUE } else { INDEX });
            if let (Some(keyword), Some(on)) = (keyword, c.tok(node, ON)) {
                let name = c.text(c.rule(node, RULE_identifier).expect("a named definition"));
                let spelling = if unique { "unique" } else { "index" };
                edits.push((s(c, keyword), e(c, on), format!("{name} = {spelling}(")));
                let last = *c
                    .rules(node, RULE_fieldName)
                    .last()
                    .expect("a key has a field");
                let end = e(c, stop(c, last));
                edits.push((end, end, ")".to_owned()));
            }
        }
        "checkDefinition" if colon.is_some() => {
            let colon = colon.expect("checked above");
            let name = c.text(c.rule(node, RULE_identifier).expect("a named check"));
            edits.push((s(c, start), e(c, colon), format!("{name} = check(")));
            let suite = c
                .rule(node, RULE_predicateSuite)
                .expect("a check has its suite");
            let lines = match c.rule(suite, RULE_predicateLine) {
                Some(line) => vec![line],
                None => c.rules(
                    c.rule(suite, RULE_predicateBody).expect("a suite body"),
                    RULE_predicateLine,
                ),
            };
            if lines.len() > 1 {
                for (index, line) in lines.iter().enumerate() {
                    let expression = c.rule(*line, RULE_expression).expect("a predicate");
                    let (begin, end) = (s(c, first(c, expression)), e(c, stop(c, expression)));
                    edits.push((begin, begin, "(".to_owned()));
                    let close = if index < lines.len() - 1 {
                        ") and"
                    } else {
                        ")"
                    };
                    edits.push((end, end, close.to_owned()));
                }
            }
            let last = c
                .rule(*lines.last().expect("a suite has a line"), RULE_expression)
                .expect("a predicate");
            let end = e(c, stop(c, last));
            edits.push((end, end, ")".to_owned()));
        }
        "importStatement" | "exportStatement" if colon.is_some() => {
            let colon = colon.expect("checked above");
            let items = if rule == "importStatement" {
                edits.push(_replace(c, start, "from"));
                edits.push(_replace(c, colon, " import ("));
                let body = c.rule(node, RULE_importBody).expect("an import body");
                c.rules(body, RULE_importItem)
            } else {
                edits.push(_replace(c, colon, " ("));
                let body = c.rule(node, RULE_exportBody).expect("an export body");
                c.rules(body, RULE_exportItem)
            };
            let (last, rest) = items.split_last().expect("a module list has an item");
            for item in rest {
                let end = e(c, _last_token(c, *item));
                edits.push((end, end, ",".to_owned()));
            }
            let end = e(c, _last_token(c, *last));
            edits.push((end, end, ")".to_owned()));
        }
        "relationshipDefinition" if !c.has_tok(node, LPAREN) => {
            diagnostics.push(manual_at(
                context,
                start,
                "Legacy source-bound relationship metadata needs manual migration: shape roles, \
                 actual source identities, and proof provenance cannot be inferred safely."
                    .to_owned(),
                None,
            ));
        }
        "joinClause" if c.has_tok(node, AS) => {
            let rewrite = if matches!(start_text, "semi" | "anti") {
                let names = c.rules(node, RULE_identifier);
                format!(
                    "rewriting it as `where {}any(predicate for {} in {})`",
                    if start_text == "anti" { "not " } else { "" },
                    c.text(names[1]),
                    c.text(names[0])
                )
            } else if start_text == "cross" {
                "introducing let".to_owned()
            } else {
                "introducing let and on".to_owned()
            };
            diagnostics.push(manual_at(
                context,
                start,
                format!(
                    "Legacy JOIN bindings need manual migration: preserve the exact input \
                     occurrence, roles, inferred source, and relationship metadata when {rewrite}."
                ),
                None,
            ));
        }
        "joinClause" if matches!(start_text, "semi" | "anti") => {
            return _existence_filter(context, node, edits, diagnostics);
        }
        "enumDefinition" if colon.is_none() => {
            let name = c.rule(node, RULE_identifier).expect("a named enum");
            let end = e(c, stop(c, name));
            edits.push((end, end, ":".to_owned()));
        }
        "letClause" if colon.is_some() => {
            let colon = colon.expect("checked above");
            let lines = match c.rule(node, RULE_letLine) {
                Some(line) => vec![line],
                None => c.rules(
                    c.rule(node, RULE_letBody).expect("a let body"),
                    RULE_letLine,
                ),
            };
            let column = c.tk(start).col as usize;
            let inline = c.tk(first(c, lines[0])).line == c.tk(start).line;
            edits.push(_replace(
                c,
                colon,
                if inline {
                    _colon_spacing(source, e(c, colon))
                } else {
                    ""
                },
            ));
            if !inline {
                edits.push(_replace(c, start, ""));
            }
            for (number, line) in lines.iter().enumerate() {
                let bindings = c.rules(*line, RULE_letBinding);
                let line_first = s(c, first(c, *line));
                if !inline {
                    edits.push((
                        line_start(source, line_first),
                        line_first,
                        " ".repeat(column),
                    ));
                }
                for (position, binding) in bindings.iter().enumerate() {
                    if inline && number == 0 && position == 0 {
                        continue;
                    }
                    let at = s(c, first(c, *binding));
                    if position > 0 {
                        let comma = nth_token(c, *line, COMMA, position - 1)
                            .expect("bindings are separated by commas");
                        edits.push((
                            s(c, comma),
                            at,
                            format!("{}{}", _line_ending(source), " ".repeat(column)),
                        ));
                    }
                    edits.push((at, at, "let ".to_owned()));
                }
            }
        }
        "windowSpec" | "qualifyInlineWindowSpec" | "namedWindowDeclaration" => {
            if rule == "namedWindowDeclaration" && start_text == "window" {
                let names = c.rules(node, RULE_identifier);
                edits.push(_replace(c, start, "let"));
                if let Some(assignment) = c.tok(node, ASSIGN) {
                    edits.push(_replace(c, assignment, "= window"));
                } else {
                    let end = e(c, stop(c, names[0]));
                    edits.push((end, end, " = window".to_owned()));
                }
            }
            if let Some(colon) = colon {
                edits.push(_replace(c, colon, "("));
                let end = e(c, _last_token(c, node));
                edits.push((end, end, ")".to_owned()));
            }
        }
        "satisfyingClause" => {
            if let Some(token) = c.tok(node, SATISFYING) {
                edits.push(_replace(c, token, "having"));
            }
        }
        _ => {}
    }

    if matches!(
        rule,
        "whereClause"
            | "groupByClause"
            | "selectClause"
            | "satisfyingClause"
            | "orderByClause"
            | "partitionByClause"
    ) && let Some(colon) = colon
    {
        let following = c.tk(_first_token(c, node, e(c, colon)));
        if following.line == c.tk(colon).line && following.ty != NEWLINE {
            edits.push(_replace(c, colon, _colon_spacing(source, e(c, colon))));
        } else if matches!(rule, "partitionByClause" | "orderByClause") && _inside_window(c, node) {
            edits.push(_replace(c, colon, ""));
            let (body_rule, line_rule) = if rule == "partitionByClause" {
                (RULE_windowPartitionBody, RULE_windowPartitionLine)
            } else {
                (RULE_orderByBody, RULE_orderByLine)
            };
            let body = c
                .rule(node, body_rule)
                .expect("a block clause has its body");
            let lines = c.rules(body, line_rule);
            for line in lines.iter().take(lines.len().saturating_sub(1)) {
                let end = e(c, _last_token(c, *line));
                edits.push((end, end, ",".to_owned()));
            }
        }
    }
    edits
}

/// py: `source_migration.py:674` — rewrite `semi join x on p` in place as
/// `where any(p for x in x)`.
///
/// The JOIN's name binds each row of its input in the predicate, as the JOIN target did, so the
/// predicate keeps its text. Before a later JOIN the WHERE filters at the same JOIN prefix; as
/// the last JOIN it becomes the relation's WHERE, unless lets, a WHERE or a `let:` block follow
/// it there. The new binder `x` must hide nothing else the predicate reads as `x`.
fn _existence_filter(
    context: &Context<'_, '_>,
    node: u32,
    edits: Vec<_Edit>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) -> Vec<_Edit> {
    let c = context.c;
    let kind = first_text(c, node);
    let negation = if kind == "anti" { "not " } else { "" };
    let predicate = c.rule(node, RULE_expression);
    let step = c.n(node).parent;
    let body = c.n(step).parent;
    let steps = c.rules(body, RULE_relationStep);
    let at = steps
        .iter()
        .position(|item| *item == step)
        .expect("a JOIN is a step of its body");
    let later = &steps[at + 1..];
    let name = c.text(c.rules(node, RULE_identifier)[0]);
    let reason = match predicate {
        None => "it has no `on` predicate to test".to_owned(),
        Some(_)
            if !later
                .iter()
                .any(|step| c.rule(*step, RULE_joinClause).is_some())
                && (!later.is_empty() || c.rule(body, RULE_letClause).is_some()) =>
        {
            "lets or a WHERE follow it after the last JOIN".to_owned()
        }
        Some(predicate) => match _hidden_by_binder(c, body, node, &name, context.relationships) {
            Some(hidden) => format!("its new binder {name} would hide {hidden}"),
            None => {
                let test = _render(
                    context.source,
                    s(c, first(c, predicate)),
                    e(c, stop(c, predicate)),
                    &edits,
                );
                return vec![(
                    s(c, first(c, node)),
                    e(c, stop(c, predicate)),
                    format!("where {negation}any({test} for {name} in {name})"),
                )];
            }
        },
    };
    diagnostics.push(manual_at(
        context,
        first(c, node),
        format!(
            "This {kind} JOIN needs manual migration to `where {negation}any(...)` because \
             {reason}; no migrated source was emitted."
        ),
        Some(_last_token(c, node)),
    ));
    Vec::new()
}

/// py: `source_migration.py:728` — what else named `name` the ON predicate of `join` reads,
/// which the binder of `any(... for name in name)` would hide, in source order.
fn _hidden_by_binder(
    c: &Cst<'_>,
    body: u32,
    join: u32,
    name: &str,
    relationships: &HashSet<&str>,
) -> Option<String> {
    let last_identifier = |node: u32| {
        *c.rules(node, RULE_identifier)
            .last()
            .expect("an input has its name")
    };
    let mut others = vec![last_identifier(
        c.rule(body, RULE_fromClause).expect("a body has its FROM"),
    )];
    for step in c.rules(body, RULE_relationStep) {
        if let Some(other) = c.rule(step, RULE_joinClause)
            && other != join
        {
            others.push(last_identifier(other));
        }
    }
    if others.iter().any(|other| c.text(*other) == name) {
        return Some(format!(
            "the FROM input or another JOIN of this query named {name}"
        ));
    }
    let mut pending = vec![c.rule(join, RULE_expression).expect("a predicate")];
    while let Some(context) = pending.pop() {
        let mut children = rule_children(c, context);
        let rule = rule_name(c, context);
        if rule == "anyExpression" {
            let relation = c.rule(context, RULE_identifier).expect("an any() relation");
            if c.text(relation) == name {
                return Some(format!(
                    "the relation {name} that its `on` predicate reads in `any(...)`"
                ));
            }
            let binder = c.rule(context, RULE_fieldName).expect("an any() binder");
            children = if c.text(binder) == name {
                Vec::new()
            } else {
                vec![c.rule(context, RULE_expression).expect("an any() test")]
            };
        } else if rule == "primaryExpression"
            && let Some(callee) = c.rule(context, RULE_dottedName)
        {
            let call = c.rule(context, RULE_callArguments);
            let tail = call.and_then(|call| c.rule(call, RULE_generatorTail));
            match (call, tail) {
                (Some(call), Some(tail)) => {
                    // A generator reads its source; its binder hides a name.
                    let source = c.rule(tail, RULE_dottedName).expect("a generator source");
                    if c.text(source) == name {
                        return Some(format!(
                            "the relation {name} that its `on` predicate reads in a generator"
                        ));
                    }
                    let binder = c.rule(tail, RULE_fieldName).expect("a generator binder");
                    children = if c.text(binder) == name {
                        Vec::new()
                    } else {
                        let mut read = c.rules(call, RULE_expression);
                        read.extend(c.rule(tail, RULE_orExpression));
                        read
                    };
                }
                (None, _) => {
                    if c.text(callee) == name {
                        return Some(format!(
                            "the bare name {name} that its `on` predicate reads"
                        ));
                    }
                    children = Vec::new();
                }
                (Some(call), None) => {
                    let relationship = relationships.contains(c.text(callee).as_str());
                    children = c
                        .rules(call, RULE_expression)
                        .into_iter()
                        .filter(|argument| !relationship || c.text(*argument) != name)
                        .collect();
                }
            }
        }
        pending.extend(children.into_iter().rev());
    }
    None
}

/// py: `source_migration.py:795` — move the whole lines of each named window declared after
/// select to the end of the lets, before where, group by or select.
///
/// Windows now share the let namespace, so a window named like a let of its query, or like one
/// of its input fields or relations, which a let cannot take, needs manual migration.
fn _move_windows_before_select(
    context: &Context<'_, '_>,
    body: u32,
    mut edits: Vec<_Edit>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) -> Vec<_Edit> {
    let c = context.c;
    let source = context.source;
    let select = c.rule(body, RULE_selectClause).expect("a body selects");
    let late: Vec<u32> = c
        .rules(body, RULE_namedWindowDeclaration)
        .into_iter()
        .filter(|window| first(c, *window) > first(c, select))
        .collect();
    let names = if late.is_empty() {
        HashSet::new()
    } else {
        _let_names(c, body)
    };
    let mut refused = false;
    for window in &late {
        let name = c.rules(*window, RULE_identifier)[0];
        let name_text = c.text(name);
        let at = c.tk(first(c, *window));
        let clash = context.window_clashes.get(&(at.line, at.col + 1));
        let message = if names.contains(&name_text) {
            format!(
                "The named window {name_text} has the name of a let of its query, and windows \
                 now share the let namespace; rename one of them explicitly. No migrated source \
                 was emitted."
            )
        } else if let Some(clash) = clash {
            format!(
                "The named window {name_text} has the name of {clash} of its query, which a \
                 window, like a let, cannot take now; rename the window explicitly. No migrated \
                 source was emitted."
            )
        } else {
            continue;
        };
        refused = true;
        diagnostics.push(manual_at(
            context,
            first(c, *window),
            message,
            Some(stop(c, name)),
        ));
    }
    if late.is_empty() || refused {
        return edits;
    }
    let steps = c.rules(body, RULE_relationStep);
    let last_join = steps
        .iter()
        .rposition(|step| c.rule(*step, RULE_joinClause).is_some());
    // The relation's own WHERE: the step after the last JOIN, or after `let:`, or the last JOIN
    // itself when it is a semi/anti JOIN that becomes it.
    let mut target = steps[last_join.map_or(0, |at| at + 1)..]
        .iter()
        .find_map(|step| c.rule(*step, RULE_whereClause))
        .or_else(|| c.rule(body, RULE_whereClause));
    if target.is_none()
        && let Some(at) = last_join
        && matches!(first_text(c, steps[at]), "semi" | "anti")
    {
        target = Some(steps[at]);
    }
    let target = target
        .or_else(|| c.rule(body, RULE_groupByClause))
        .unwrap_or(select);
    let mut moved = String::new();
    let mut removed: Vec<[usize; 2]> = Vec::new();
    for window in &late {
        let start = line_start(source, s(c, first(c, *window)));
        let last = e(c, _last_token(c, *window));
        let end = _line_end(source, last);
        let inside: Vec<_Edit> = edits
            .iter()
            .filter(|edit| start <= edit.0 && edit.0 <= last)
            .cloned()
            .collect();
        edits.retain(|edit| !inside.contains(edit));
        let text = _render(source, start, end, &inside);
        moved.push_str(&text);
        if !text.ends_with(['\n', '\r']) {
            moved.push_str(_line_ending(source));
        }
        match removed.last_mut() {
            Some(previous) if previous[1] == start => previous[1] = end,
            _ => removed.push([start, end]),
        }
    }
    let last = removed.last_mut().expect("a window moved");
    if last[1] == source.len() && !source.ends_with(['\n', '\r']) {
        // The file ends without a line end, so the removed last lines take the line end before
        // them.
        last[0] -= if last[0] >= 2 && source[last[0] - 2..].starts_with("\r\n") {
            2
        } else {
            1
        };
    }
    let insert = line_start(source, s(c, first(c, target)));
    edits.extend(
        removed
            .into_iter()
            .map(|[start, end]| (start, end, String::new())),
    );
    edits.push((insert, insert, moved));
    edits
}

/// A relation that `_window_input_clashes` reads the fields of.
#[derive(Clone, Copy)]
enum Relation {
    Source(Id<pietto_ast::ast_nodes::SourceDef>),
    Select(SelectRelation),
    Values(Id<pietto_ast::ast_nodes::ValuesBody>),
    SetOperation(Id<pietto_ast::ast_nodes::SetOperationBody>),
}

/// A `TableDef`, `QueryDef` or `SelectBody`.
#[derive(Clone, Copy)]
enum SelectRelation {
    Table(Id<pietto_ast::ast_nodes::TableDef>),
    Query(Id<pietto_ast::ast_nodes::QueryDef>),
    Body(Id<pietto_ast::ast_nodes::SelectBody>),
}

/// The fields `_window_input_clashes` reads of a select relation.
struct SelectParts<'a> {
    from: SelectFrom,
    select_items: &'a [Id<pietto_ast::ast_nodes::SelectItem>],
    join_clauses: &'a [Id<pietto_ast::ast_nodes::JoinClause>],
    named_windows: &'a [Id<pietto_ast::ast_nodes::NamedWindowDeclaration>],
}

impl SelectRelation {
    fn parts(self, ast: &Ast) -> SelectParts<'_> {
        match self {
            SelectRelation::Table(id) => {
                let n = ast.get(id);
                SelectParts {
                    from: SelectFrom::FromClause(n.from_clause),
                    select_items: &n.select_items,
                    join_clauses: &n.join_clauses,
                    named_windows: &n.named_windows,
                }
            }
            SelectRelation::Query(id) => {
                let n = ast.get(id);
                SelectParts {
                    from: SelectFrom::FromClause(n.from_clause),
                    select_items: &n.select_items,
                    join_clauses: &n.join_clauses,
                    named_windows: &n.named_windows,
                }
            }
            SelectRelation::Body(id) => {
                let n = ast.get(id);
                SelectParts {
                    from: n.from_clause,
                    select_items: &n.select_items,
                    join_clauses: &n.join_clauses,
                    named_windows: &n.named_windows,
                }
            }
        }
    }
}

fn body_relation(body: RelationBody) -> Relation {
    match body {
        RelationBody::SelectBody(id) => Relation::Select(SelectRelation::Body(id)),
        RelationBody::SetOperationBody(id) => Relation::SetOperation(id),
        RelationBody::ValuesBody(id) => Relation::Values(id),
    }
}

/// py: `source_migration.py:888` — the named windows, by position, named like an input field or
/// relation of their body, as far as this file declares the inputs.
pub fn _window_input_clashes(ast: &Ast, script: Id<Script>) -> Clashes {
    let mut shapes: HashMap<&str, HashSet<String>> = HashMap::new();
    let mut relations: HashMap<(Option<&str>, &str), Vec<Relation>> = HashMap::new();
    let mut bodies: Vec<(Option<&str>, SelectRelation)> = Vec::new();
    for definition in &ast.get(script).definitions {
        match *definition {
            Definition::ShapeDef(id) => {
                let shape = ast.get(id);
                shapes.entry(&shape.name).or_default().extend(
                    shape
                        .fields()
                        .into_iter()
                        .map(|field| ast.get(field).name.clone()),
                );
            }
            Definition::BlockRelationDef(id) => {
                let block = ast.get(id);
                relations
                    .entry((None, &block.name))
                    .or_default()
                    .push(body_relation(block.body));
                for let_id in &block.let_relations {
                    let let_relation = ast.get(*let_id);
                    relations
                        .entry((Some(&block.name), &let_relation.name))
                        .or_default()
                        .push(body_relation(let_relation.body));
                }
                let let_bodies = block
                    .let_relations
                    .iter()
                    .map(|let_id| ast.get(*let_id).body);
                for body in std::iter::once(block.body).chain(let_bodies) {
                    if let RelationBody::SelectBody(body) = body {
                        bodies.push((Some(&block.name), SelectRelation::Body(body)));
                    }
                }
            }
            Definition::SetRelationDef(id) => {
                let set = ast.get(id);
                relations
                    .entry((None, &set.name))
                    .or_default()
                    .push(Relation::SetOperation(set.body));
            }
            Definition::SourceDef(id) => {
                relations
                    .entry((None, &ast.get(id).name))
                    .or_default()
                    .push(Relation::Source(id));
            }
            Definition::TableDef(id) => {
                let relation = SelectRelation::Table(id);
                relations
                    .entry((None, &ast.get(id).name))
                    .or_default()
                    .push(Relation::Select(relation));
                bodies.push((None, relation));
            }
            Definition::QueryDef(id) => {
                let relation = SelectRelation::Query(id);
                relations
                    .entry((None, &ast.get(id).name))
                    .or_default()
                    .push(Relation::Select(relation));
                bodies.push((None, relation));
            }
            _ => {}
        }
    }

    fn fields(
        ast: &Ast,
        shapes: &HashMap<&str, HashSet<String>>,
        relations: &HashMap<(Option<&str>, &str), Vec<Relation>>,
        name: &str,
        owner: Option<&str>,
        seen: &HashSet<String>,
    ) -> HashSet<String> {
        let mut found = HashSet::new();
        let mut keys = vec![(owner, name)];
        if owner.is_some() {
            keys.push((None, name));
        }
        for key in keys {
            for relation in relations.get(&key).into_iter().flatten() {
                match *relation {
                    Relation::Source(id) => {
                        let shape = ast.get(id).shape_name.as_deref().unwrap_or("");
                        if let Some(names) = shapes.get(shape) {
                            found.extend(names.iter().cloned());
                        }
                    }
                    Relation::Select(select) => {
                        for item in select.parts(ast).select_items {
                            let item = ast.get(*item);
                            let name = match (&item.alias, item.expression) {
                                (Some(alias), _) if !alias.is_empty() => alias.clone(),
                                (_, Expr::NameExpr(id)) => ast.get(id).name.clone(),
                                (_, Expr::DottedNameExpr(id)) => {
                                    ast.get(id).parts.last().cloned().unwrap_or_default()
                                }
                                _ => String::new(),
                            };
                            found.insert(name);
                        }
                    }
                    Relation::Values(id) => {
                        found.extend(
                            ast.get(id)
                                .columns
                                .iter()
                                .map(|column| ast.get(*column).name.clone()),
                        );
                    }
                    Relation::SetOperation(id) if !seen.contains(name) => {
                        let operand = ast.get(id).operands[0];
                        let mut seen = seen.clone();
                        seen.insert(name.to_owned());
                        found.extend(fields(
                            ast,
                            shapes,
                            relations,
                            &ast.get(operand).relation_name,
                            owner,
                            &seen,
                        ));
                    }
                    Relation::SetOperation(_) => {}
                }
            }
        }
        found
    }

    let mut clashes = Clashes::new();
    let none = HashSet::new();
    for (owner, body) in bodies {
        let parts = body.parts(ast);
        let (mut input_fields, mut input_relations): (HashSet<String>, HashSet<String>) =
            match parts.from {
                SelectFrom::TableFunctionFromClause(id) => {
                    let binding = ast.get(id).binding_name.clone();
                    (HashSet::from([binding.clone()]), HashSet::from([binding]))
                }
                SelectFrom::FromClause(id) => {
                    let from = ast.get(id);
                    let input_fields =
                        fields(ast, &shapes, &relations, &from.source_name, owner, &none);
                    let mut input_relations = HashSet::from([from
                        .binding_name
                        .clone()
                        .unwrap_or_else(|| from.source_name.clone())]);
                    if !parts.join_clauses.is_empty() {
                        input_relations.insert(from.source_name.clone());
                    }
                    (input_fields, input_relations)
                }
            };
        for join in parts.join_clauses {
            let join = ast.get(*join);
            input_relations.insert(join.target_binding_name.clone());
            input_relations.insert(join.target_relation_name.clone());
            if !matches!(join.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti) {
                input_fields.extend(fields(
                    ast,
                    &shapes,
                    &relations,
                    &join.target_relation_name,
                    owner,
                    &none,
                ));
            }
        }
        for window in parts.named_windows {
            let window = ast.get(*window);
            let position = (window.span.line, window.span.column);
            if input_fields.contains(&window.name) {
                clashes.insert(position, "an input field");
            } else if input_relations.contains(&window.name) {
                clashes.insert(position, "an input relation");
            }
        }
    }
    clashes
}

/// py: `source_migration.py:974` — the names the lets of one relation body declare, relation
/// lets included.
pub fn _let_names(c: &Cst<'_>, body: u32) -> HashSet<String> {
    let mut names: HashSet<String> = let_bindings(c, body)
        .into_iter()
        .map(|binding| {
            c.text(
                c.rule(binding, RULE_fieldName)
                    .expect("a let names a field"),
            )
        })
        .collect();
    let mut owner = c.n(body).parent;
    while owner != NO_PARENT
        && !matches!(rule_name(c, owner), "tableDefinition" | "queryDefinition")
    {
        owner = c.n(owner).parent;
    }
    if owner != NO_PARENT {
        names.extend(
            c.rules(owner, RULE_letRelationDefinition)
                .into_iter()
                .map(|let_relation| {
                    c.text(
                        c.rule(let_relation, RULE_identifier)
                            .expect("a let relation has its name"),
                    )
                }),
        );
    }
    names
}

/// The `let` declarations of a relation body, its steps and its `let:` block, in that order.
fn let_bindings(c: &Cst<'_>, body: u32) -> Vec<u32> {
    let mut bindings = c.rules(body, RULE_queryLetDeclaration);
    bindings.extend(
        c.rules(body, RULE_relationStep)
            .into_iter()
            .filter_map(|step| c.rule(step, RULE_queryLetDeclaration)),
    );
    if let Some(clause) = c.rule(body, RULE_letClause) {
        let mut lines: Vec<u32> = c.rule(clause, RULE_letLine).into_iter().collect();
        if let Some(block) = c.rule(clause, RULE_letBody) {
            lines.extend(c.rules(block, RULE_letLine));
        }
        bindings.extend(
            lines
                .into_iter()
                .flat_map(|line| c.rules(line, RULE_letBinding)),
        );
    }
    bindings
}

/// py: `source_migration.py:1009` — the offset just past the line end that follows `offset`, if
/// any.
pub fn _line_end(source: &str, offset: usize) -> usize {
    let bytes = source.as_bytes();
    for position in offset..bytes.len() {
        match bytes[position] {
            b'\n' => return position + 1,
            b'\r' => {
                return position
                    + if bytes.get(position + 1) == Some(&b'\n') {
                        2
                    } else {
                        1
                    };
            }
            _ => {}
        }
    }
    source.len()
}

/// A declaration `_source_rows` counts under its name.
enum Declared {
    Definition(Definition),
    Import,
}

/// py: `source_migration.py:1020` — the input row of each source that this file alone declares.
///
/// A source without a shape has an unknown row (`None`); one with a shape this file declares
/// once has that shape's field names. A name that this file declares more than once or imports,
/// or a source whose shape is not declared here once, is absent: its row is not syntactic.
pub fn _source_rows(ast: &Ast, script: Id<Script>) -> Rows {
    let script = ast.get(script);
    let mut declared: HashMap<&str, Vec<Declared>> = HashMap::new();
    for definition in &script.definitions {
        declared
            .entry(definition_name(ast, *definition))
            .or_default()
            .push(Declared::Definition(*definition));
    }
    for statement in &script.module_statements {
        if let ModuleStatement::ImportStatement(id) = statement {
            for item in &ast.get(*id).items {
                let item = ast.get(*item);
                let name = item.local_name.as_deref().unwrap_or(&item.exported_name);
                declared.entry(name).or_default().push(Declared::Import);
            }
        }
    }
    let mut rows = Rows::new();
    for (name, definitions) in &declared {
        let [Declared::Definition(Definition::SourceDef(source))] = definitions[..] else {
            continue;
        };
        let Some(shape_name) = &ast.get(source).shape_name else {
            rows.insert((*name).to_owned(), None);
            continue;
        };
        if let Some([Declared::Definition(Definition::ShapeDef(shape))]) =
            declared.get(shape_name.as_str()).map(Vec::as_slice)
        {
            let fields = ast
                .get(*shape)
                .fields()
                .into_iter()
                .map(|field| ast.get(field).name.clone())
                .collect();
            rows.insert((*name).to_owned(), Some(fields));
        }
    }
    rows
}

/// `getattr(definition, "name", "")`.
fn definition_name(ast: &Ast, definition: Definition) -> &str {
    match definition {
        Definition::TypeDef(id) => &ast.get(id).name,
        Definition::EnumDef(id) => &ast.get(id).name,
        Definition::ConstraintDef(id) => &ast.get(id).name,
        Definition::DeriveDef(id) => &ast.get(id).name,
        Definition::ShapeDef(id) => &ast.get(id).name,
        Definition::SourceDef(id) => &ast.get(id).name,
        Definition::TableDef(id) => &ast.get(id).name,
        Definition::QueryDef(id) => &ast.get(id).name,
        Definition::SetRelationDef(id) => &ast.get(id).name,
        Definition::BlockRelationDef(id) => &ast.get(id).name,
        Definition::FunctionDef(id) => &ast.get(id).name,
        Definition::CheckRuleDef(id) => &ast.get(id).name,
    }
}

/// py: `source_migration.py:32` — `_BARE_NAME.fullmatch(text)`.
fn is_bare_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// py: `source_migration.py:1053` — keep each ungrouped ORDER BY key, named alone, reading what
/// it read.
///
/// Over a known row such a key read the input field of its name even where a SELECT output of
/// another value had that name too, and over an unknown row its SQL named it alone, which the
/// database reads as that output. A modern key named alone reads the output, and is ambiguous
/// where a known input row has a field of its name. So the key is qualified with the FROM
/// binding where its FROM input is a source of this file whose shape, also of this file, has
/// that field, and kept where that source has no shape or no such field. Which value it read is
/// not syntactic over JOIN inputs or another FROM input (PIE-P1011).
fn _input_order_keys(
    context: &Context<'_, '_>,
    body: u32,
    source_rows: &Rows,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) -> Vec<_Edit> {
    let c = context.c;
    let Some(order) = c.rule(body, RULE_orderByClause) else {
        return Vec::new();
    };
    if c.rule(body, RULE_groupByClause).is_some() {
        return Vec::new();
    }
    let from_clause = c.rule(body, RULE_fromClause).expect("a body has its FROM");
    let from_names = c.rules(from_clause, RULE_identifier);
    let qualifier = c.text(*from_names.last().expect("a FROM names its input"));
    let select = c.rule(body, RULE_selectClause).expect("a body selects");
    let mut select_lines: Vec<u32> = c.rule(select, RULE_selectLine).into_iter().collect();
    if let Some(block) = c.rule(select, RULE_selectBody) {
        select_lines.extend(c.rules(block, RULE_selectLine));
    }
    // Whether every output of a name is that same input field; a window result never is.
    let mut same_field: HashMap<String, bool> = HashMap::new();
    for line in select_lines {
        if let Some(window) = c.rule(line, RULE_selectWindowItem) {
            let name = c.text(
                c.rule(window, RULE_fieldName)
                    .expect("a window output name"),
            );
            same_field.insert(name, false);
            continue;
        }
        for item in c.rules(line, RULE_selectItem) {
            let value = c.text(c.rule(item, RULE_expression).expect("an output value"));
            let parts: Vec<&str> = value.split('.').collect();
            let name = if let Some(field) = c.rule(item, RULE_fieldName) {
                c.text(field)
            } else if parts.len() <= 2 && parts.iter().all(|part| is_bare_name(part)) {
                parts[parts.len() - 1].to_owned()
            } else {
                continue;
            };
            let same = *same_field.get(&name).unwrap_or(&true)
                && (value == name || value == format!("{qualifier}.{name}"));
            same_field.insert(name, same);
        }
    }
    let joined = c
        .rules(body, RULE_relationStep)
        .into_iter()
        .any(|step| c.rule(step, RULE_joinClause).is_some());
    let let_names: HashSet<String> = let_bindings(c, body)
        .into_iter()
        .map(|binding| {
            c.text(
                c.rule(binding, RULE_fieldName)
                    .expect("a let names a field"),
            )
        })
        .collect();
    let input_name = c.text(from_names[0]);
    let syntactic = !joined
        && c.rule(from_clause, RULE_callSuffix).is_none()
        && !let_names.contains(&input_name)
        && source_rows.contains_key(&input_name);
    let mut order_lines: Vec<u32> = c.rule(order, RULE_orderByLine).into_iter().collect();
    if let Some(block) = c.rule(order, RULE_orderByBody) {
        order_lines.extend(c.rules(block, RULE_orderByLine));
    }
    let mut edits = Vec::new();
    for line in order_lines {
        for item in c.rules(line, RULE_orderItem) {
            let key = c.rule(item, RULE_expression).expect("an order key");
            let name = c.text(key);
            if _LITERAL_WORDS.contains(&name.as_str())
                || !is_bare_name(&name)
                || *same_field.get(&name).unwrap_or(&true)
                || let_names.contains(&name)
            {
                continue;
            }
            if !syntactic {
                let place = if joined {
                    "over JOIN inputs".to_owned()
                } else {
                    format!(
                        "over the input '{input_name}', which is no source with a shape \
                         declared in this file,"
                    )
                };
                diagnostics.push(manual_at(
                    context,
                    first(c, key),
                    format!(
                        "ORDER BY key '{name}' names a SELECT output of another value, which a \
                         modern key written alone reads; whether it read an input field {place} \
                         needs manual migration: write the key with its input binding or rename \
                         the output. No migrated source was emitted."
                    ),
                    Some(stop(c, key)),
                ));
                continue;
            }
            if let Some(Some(fields)) = source_rows.get(&input_name)
                && fields.contains(&name)
            {
                let at = s(c, first(c, key));
                edits.push((at, at, format!("{qualifier}.")));
            }
        }
    }
    edits
}

/// py: `source_migration.py:1167` — rewrite one declared type to the modern two nullability
/// states.
///
/// 0.1.4 reads a bare type as unknown nullability, which becomes `T | None`, and `T not null` as
/// never None, which becomes `T`. A cast target is the cast rule's. A `type` alias base keeps a
/// bare type, as 0.1.4 never gave an alias's nullability to a value, and a modern alias cannot
/// include None.
fn _rewrite_nullability(
    context: &Context<'_, '_>,
    node: u32,
    edits: &mut Vec<_Edit>,
    diagnostics: &mut Vec<Arc<Diagnostic>>,
) {
    let c = context.c;
    let role = rule_name(c, c.n(node).parent);
    if matches!(role, "primaryExpression" | "qualifyPrimaryExpression") {
        return;
    }
    match c.rule(node, RULE_nullabilityModifier) {
        None => {
            if role == "typeDefinition" {
                return;
            }
            if context.ambiguous {
                let reference = c.rule(node, RULE_typeReference).expect("a type reference");
                let name = c.text(c.rule(reference, RULE_identifier).expect("a type name"));
                diagnostics.push(manual_at(
                    context,
                    first(c, node),
                    format!(
                        "Bare type '{name}' needs manual migration because 0.1.4 reads it as \
                         unknown nullability and modern syntax as never None. Write '{name} | \
                         None' where a value may be None; a source already written in modern \
                         syntax needs no migration. No migrated source was emitted."
                    ),
                    Some(stop(c, node)),
                ));
                return;
            }
            let end = e(c, stop(c, node));
            edits.push((end, end, " | None".to_owned()));
        }
        Some(modifier) if c.has_tok(modifier, NOT) => {
            let reference = c.rule(node, RULE_typeReference).expect("a type reference");
            edits.push((
                e(c, stop(c, reference)),
                e(c, stop(c, modifier)),
                String::new(),
            ));
        }
        Some(modifier) if role == "typeDefinition" => {
            diagnostics.push(manual_at(
                context,
                first(c, modifier),
                "A nullable type alias needs manual migration because a modern alias names a \
                 type that is never None. Declare the alias with a bare type and write '| None' \
                 on each value of this type that may be None; no migrated source was emitted."
                    .to_owned(),
                None,
            ));
        }
        Some(_) => {}
    }
}

/// py: `source_migration.py:1224`
pub fn _inside_window(c: &Cst<'_>, node: u32) -> bool {
    let mut parent = c.n(node).parent;
    while parent != NO_PARENT {
        match rule_name(c, parent) {
            "windowSpecBody" | "windowInlineClause" => return true,
            "tableBody" => return false,
            _ => parent = c.n(parent).parent,
        }
    }
    false
}

/// py: `source_migration.py:1236` — the first line ending of the source, else `\n`.
pub fn _line_ending(source: &str) -> &'static str {
    match source.find(['\r', '\n']) {
        Some(at) if source[at..].starts_with("\r\n") => "\r\n",
        Some(at) if source.as_bytes()[at] == b'\r' => "\r",
        _ => "\n",
    }
}

/// py: `source_migration.py:1243` — the space a colon at `after` (one past it) needs before what
/// follows on its line.
pub fn _colon_spacing(source: &str, after: usize) -> &'static str {
    if source[after..].chars().next().is_some_and(is_space) {
        ""
    } else {
        " "
    }
}
