//! Hand-written lexer reproducing the ANTLR PiettoLexer token stream
//! (longest match, first rule wins ties) with Pietto's line counting:
//! LF, CRLF and a lone CR each end one line; columns and offsets count code points.

use crate::tokens::*;

#[derive(Clone, Debug)]
pub struct Tok {
    pub ty: u16,
    pub line: u32,
    pub col: u32,
    /// Inclusive code point offsets; synthetic and EOF tokens have stop = start - 1.
    pub start: i64,
    pub stop: i64,
    /// Byte range of the text in the source.
    pub b0: u32,
    pub b1: u32,
    /// 0: source text b0..b1, 1: "<EOF>", 2: "\n".
    pub fixed: u8,
}

impl Tok {
    #[inline]
    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        match self.fixed {
            0 => &src[self.b0 as usize..self.b1 as usize],
            1 => "<EOF>",
            _ => "\n",
        }
    }
}

struct Lx<'a> {
    b: &'a [u8],
    i: usize,
    cp: i64,
    line: u32,
    col: u32,
}

#[inline]
fn utf8_len(lead: u8) -> usize {
    if lead < 0x80 {
        1
    } else if lead >= 0xF0 {
        4
    } else if lead >= 0xE0 {
        3
    } else {
        2
    }
}

impl<'a> Lx<'a> {
    #[inline]
    fn peek(&self, k: usize) -> Option<u8> {
        self.b.get(self.i + k).copied()
    }
    /// Consume one code point with the _LineEndSimulator rule.
    #[inline]
    fn adv(&mut self) {
        let c = self.b[self.i];
        if c == b'\n' || (c == b'\r' && self.peek(1) != Some(b'\n')) {
            self.line += 1;
            self.col = 0;
        } else {
            self.col += 1;
        }
        self.i += utf8_len(c);
        self.cp += 1;
    }
}

pub struct LexOutput {
    pub tokens: Vec<Tok>,
    /// The first token beyond the budget, when the budget was exceeded.
    pub over_budget: Option<Tok>,
}

pub fn lex(src: &str, max_non_eof: usize) -> LexOutput {
    let b = src.as_bytes();
    let mut lx = Lx {
        b,
        i: 0,
        cp: 0,
        line: 1,
        col: 0,
    };
    let mut tokens: Vec<Tok> = Vec::with_capacity(b.len() / 3 + 4);
    loop {
        if lx.i >= b.len() {
            tokens.push(Tok {
                ty: EOF,
                line: lx.line,
                col: lx.col,
                start: lx.cp,
                stop: lx.cp - 1,
                b0: lx.i as u32,
                b1: lx.i as u32,
                fixed: 1,
            });
            return LexOutput {
                tokens,
                over_budget: None,
            };
        }
        let (line, col, start_cp, b0) = (lx.line, lx.col, lx.cp, lx.i);
        let c = b[lx.i];

        let ty: u16 = match c {
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while let Some(d) = lx.peek(0) {
                    if d.is_ascii_alphanumeric() || d == b'_' {
                        lx.adv();
                    } else {
                        break;
                    }
                }
                keyword(&src[b0..lx.i]).unwrap_or(IDENTIFIER)
            }
            b'0'..=b'9' => {
                lex_digits(&mut lx);
                if lx.peek(0) == Some(b'.') && matches!(lx.peek(1), Some(b'0'..=b'9')) {
                    lx.adv();
                    lex_digits(&mut lx);
                }
                NUMBER
            }
            b'"' | b'\'' => {
                let quote = c;
                lx.adv();
                let mut closed = false;
                while let Some(d) = lx.peek(0) {
                    if d == b'\\' {
                        // ESCAPE_SEQUENCE never consumes a physical line ending.
                        if matches!(lx.peek(1), None | Some(b'\r' | b'\n')) {
                            break;
                        }
                        lx.adv();
                        lx.adv();
                    } else if d == quote {
                        lx.adv();
                        closed = true;
                        break;
                    } else if d == b'\r' || d == b'\n' {
                        break;
                    } else {
                        lx.adv();
                    }
                }
                if closed { STRING } else { UNTERMINATED_STRING }
            }
            b'\r' | b'\n' => {
                if c == b'\r' && lx.peek(1) == Some(b'\n') {
                    lx.adv();
                }
                lx.adv();
                while let Some(b' ' | b'\t') = lx.peek(0) {
                    lx.adv();
                }
                NEWLINE
            }
            b'#' => {
                while let Some(d) = lx.peek(0) {
                    if d == b'\r' || d == b'\n' {
                        break;
                    }
                    lx.adv();
                }
                continue;
            }
            b' ' | b'\t' => {
                while let Some(b' ' | b'\t') = lx.peek(0) {
                    lx.adv();
                }
                continue;
            }
            _ => {
                let two = |x: u8| lx.peek(1) == Some(x);
                let (t, n) = match c {
                    b'=' if two(b'=') => (EQ, 2),
                    b'!' if two(b'=') => (NE, 2),
                    b'<' if two(b'=') => (LE, 2),
                    b'>' if two(b'=') => (GE, 2),
                    b'-' if two(b'>') => (ARROW, 2),
                    b'<' => (LT, 1),
                    b'>' => (GT, 1),
                    b'=' => (ASSIGN, 1),
                    b'+' => (PLUS, 1),
                    b'-' => (MINUS, 1),
                    b'*' => (STAR, 1),
                    b'/' => (SLASH, 1),
                    b'%' => (PERCENT, 1),
                    b'|' => (PIPE, 1),
                    b'@' => (AT, 1),
                    b'(' => (LPAREN, 1),
                    b')' => (RPAREN, 1),
                    b',' => (COMMA, 1),
                    b'.' => (DOT, 1),
                    b':' => (COLON, 1),
                    b'{' => (LBRACE, 1),
                    b'}' => (RBRACE, 1),
                    _ => (UNKNOWN, 1),
                };
                for _ in 0..n {
                    lx.adv();
                }
                t
            }
        };
        let tok = Tok {
            ty,
            line,
            col,
            start: start_cp,
            stop: lx.cp - 1,
            b0: b0 as u32,
            b1: lx.i as u32,
            fixed: 0,
        };
        if tokens.len() >= max_non_eof {
            return LexOutput {
                tokens: Vec::new(),
                over_budget: Some(tok),
            };
        }
        tokens.push(tok);
    }
}

#[inline]
fn lex_digits(lx: &mut Lx) {
    // DIGIT ('_'? DIGIT)*
    lx.adv();
    loop {
        match (lx.peek(0), lx.peek(1)) {
            (Some(b'0'..=b'9'), _) => lx.adv(),
            (Some(b'_'), Some(b'0'..=b'9')) => {
                lx.adv();
                lx.adv();
            }
            _ => break,
        }
    }
}
