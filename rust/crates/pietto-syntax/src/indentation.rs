//! Mirror of `pietto.indentation` (`src/pietto/indentation.py`, Pietto 191f0eed):
//! leading-tab diagnostics, parenthesis line joining and INDENT/DEDENT
//! injection over the lexer's tokens. Diagnostics carry no path yet
//! ([`Diag`]); the parser API attaches it.

use crate::lexer::Tok;
use crate::parser_api::Diag;
use crate::tokens::*;

/// py: `indentation.py:23`
#[derive(Debug, Clone)]
pub struct IndentationResult {
    pub tokens: Vec<Tok>,
    pub diagnostics: Vec<Diag>,
}

/// py: `indentation.py:30` — PIE-P1004 for each line whose leading
/// indentation holds a tab; LF, CRLF and a lone CR each end one line.
pub fn find_leading_tab_diagnostics(src: &str) -> Vec<Diag> {
    let mut out = Vec::new();
    // LF, CRLF and a lone CR each end one line.
    let b = src.as_bytes();
    let mut line = 1u32;
    let mut i = 0usize;
    loop {
        let mut j = i;
        let mut col = 0u32;
        while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
            if b[j] == b'\t' {
                out.push(
                    Diag::err(
                        "PIE-P1004",
                        "Tabs are not allowed in leading indentation.",
                        line,
                        col + 1,
                    )
                    .with_suggestion("Use spaces for indentation."),
                );
                break;
            }
            col += 1;
            j += 1;
        }
        let mut k = i;
        while k < b.len() && b[k] != b'\r' && b[k] != b'\n' {
            k += 1;
        }
        if k >= b.len() {
            break;
        }
        if b[k] == b'\r' && k + 1 < b.len() && b[k + 1] == b'\n' {
            k += 1;
        }
        i = k + 1;
        line += 1;
    }
    out
}

/// py: `indentation.py:62` — drop NEWLINEs inside parentheses, except in a
/// parenthesized `window:` block; PIE-P1008 for each `(` open at EOF.
pub fn join_parenthesized_lines(tokens: &[Tok]) -> IndentationResult {
    let mut joined: Vec<Tok> = Vec::with_capacity(tokens.len());
    let mut diagnostics: Vec<Diag> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut kept_depth: Option<usize> = None;
    for t in tokens {
        if t.ty == NEWLINE && !open.is_empty() {
            let n = joined.len();
            let recent: Vec<u16> = joined[n.saturating_sub(3)..].iter().map(|x| x.ty).collect();
            let last2 = &recent[recent.len().saturating_sub(2)..];
            let first1 = &recent[..recent.len().min(1)];
            let last1 = &recent[recent.len().saturating_sub(1)..];
            if kept_depth.is_none()
                && (last2 == [WINDOW, COLON] || (first1 == [WINDOW] && last1 == [COLON]))
            {
                kept_depth = Some(open.len());
            }
            if kept_depth.is_some() {
                joined.push(t.clone());
            }
            continue;
        }
        if t.ty == LPAREN {
            open.push(joined.len());
        } else if t.ty == RPAREN && !open.is_empty() {
            open.pop();
            if let Some(k) = kept_depth
                && open.len() < k
            {
                kept_depth = None;
            }
        } else if t.ty == EOF
            && let Some(&at) = open.last()
        {
            diagnostics.push(Diag::at("PIE-P1008", "'(' is never closed.", &joined[at]));
        }
        joined.push(t.clone());
    }
    IndentationResult {
        tokens: joined,
        diagnostics,
    }
}

/// py: `indentation.py:119` — INDENT and DEDENT from each NEWLINE's trailing
/// indentation; PIE-P1000 for indented first code, PIE-P1003 for a dedent to
/// no outer width.
pub fn inject_indentation(tokens: &[Tok], src: &str) -> IndentationResult {
    let mut out: Vec<Tok> = Vec::with_capacity(tokens.len() + 16);
    let mut diagnostics: Vec<Diag> = Vec::new();
    let mut stack: Vec<usize> = vec![0];
    let mut code_seen = false;
    if let Some(first) = tokens.first()
        && first.ty != NEWLINE
        && first.ty != EOF
    {
        code_seen = true;
        if first.col > 0 {
            diagnostics.push(Diag::at("PIE-P1000", "Unexpected indentation.", first));
        }
    }
    for (index, t) in tokens.iter().enumerate() {
        if t.ty == EOF {
            if let Some(last) = out.last()
                && last.ty != NEWLINE
            {
                let mut nl = _synthetic_token(t, NEWLINE);
                nl.fixed = 2;
                out.push(nl);
            }
            while stack.len() > 1 {
                stack.pop();
                out.push(_synthetic_token(t, DEDENT));
            }
            out.push(t.clone());
            continue;
        }
        out.push(t.clone());
        if t.ty != NEWLINE {
            continue;
        }
        let next = match tokens.get(index + 1) {
            Some(n) if n.ty != NEWLINE && n.ty != EOF => n,
            _ => continue,
        };
        let text = t.text(src);
        let cut = text.rfind(['\n', '\r']).map_or(0, |p| p + 1);
        let indent_b0 = t.b0 + cut as u32;
        let width = (t.b1 - indent_b0) as usize;
        let previous = stack[stack.len() - 1];
        if !code_seen {
            code_seen = true;
            if width > 0 {
                diagnostics.push(Diag::at("PIE-P1000", "Unexpected indentation.", next));
            }
            continue;
        }
        if width > previous {
            stack.push(width);
            let mut ind = _synthetic_token(next, INDENT);
            ind.b0 = indent_b0;
            ind.b1 = t.b1;
            out.push(ind);
            continue;
        }
        if width == previous {
            continue;
        }
        while stack.len() > 1 && stack[stack.len() - 1] > width {
            stack.pop();
            out.push(_synthetic_token(next, DEDENT));
        }
        if stack[stack.len() - 1] != width {
            diagnostics.push(Diag::at(
                "PIE-P1003",
                "Indentation does not match an outer block.",
                next,
            ));
        }
    }
    IndentationResult {
        tokens: out,
        diagnostics,
    }
}

/// py: `indentation.py:234` — an empty token of `ty` at `anchor`.
pub fn _synthetic_token(anchor: &Tok, ty: u16) -> Tok {
    Tok {
        ty,
        line: anchor.line,
        col: anchor.col,
        start: anchor.start,
        stop: anchor.start - 1,
        b0: anchor.b0,
        b1: anchor.b0,
        fixed: 0,
    }
}
