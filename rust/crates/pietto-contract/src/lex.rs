//! The statements of a schema dump, as each target's own client reads the file: strings, quoted
//! names, comments, MySQL's version comments and `DELIMITER` lines, psql's backslash lines and the
//! data after `COPY ... FROM stdin`. A `CREATE TABLE` inside any of them is no statement.

use std::borrow::Cow;

/// The most tokens of one statement kept for reading.
pub const MAX_TOKENS: usize = 200_000;
/// The MySQL release whose version comments (`/*!80023 ... */`) are read as SQL.
const MYSQL: u32 = 80_412;

/// One token; comments and white space are none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token<'a> {
    /// An unquoted word, as written.
    Word(&'a str),
    /// A quoted name's value.
    Name(Cow<'a, str>),
    /// A string literal's text between its quotes, as written.
    Text(&'a str),
    Number(&'a str),
    Mark(char),
}

impl Token<'_> {
    /// Whether this is the unquoted keyword `word` (given in upper case).
    #[must_use]
    pub fn is(&self, word: &str) -> bool {
        matches!(self, Self::Word(text) if text.eq_ignore_ascii_case(word))
    }
}

/// One statement without its terminator.
#[derive(Debug)]
pub struct Statement<'a> {
    /// The line it starts on.
    pub line: usize,
    pub tokens: Vec<Token<'a>>,
    /// It has more than [`MAX_TOKENS`] tokens, and `tokens` holds the first.
    pub cut: bool,
}

/// A place where the text is no SQL of the dialect.
#[derive(Debug, PartialEq, Eq)]
pub struct LexError {
    pub line: usize,
    pub what: &'static str,
}

pub struct Lexer<'a> {
    text: &'a str,
    postgres: bool,
    mysql: bool,
    sqlite: bool,
    at: usize,
    /// Lines before `counted`.
    lines: usize,
    counted: usize,
    /// MySQL's `DELIMITER`.
    delimiter: &'a str,
    /// Inside a version comment that is read as SQL.
    versioned: bool,
    /// A backslash escapes in a plain string: MySQL unless `NO_BACKSLASH_ESCAPES`, PostgreSQL
    /// under `standard_conforming_strings = off`.
    pub backslash: bool,
    /// MySQL's `ANSI_QUOTES`: double quotes hold names.
    pub ansi: bool,
    /// How often psql's `\connect` named a database.
    pub connected: usize,
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$') || b >= 0x80
}

impl<'a> Lexer<'a> {
    #[must_use]
    pub fn new(text: &'a str, dialect: &str) -> Self {
        Self {
            text,
            postgres: dialect == "postgres",
            mysql: dialect == "mysql",
            sqlite: dialect == "sqlite",
            at: 0,
            lines: 1,
            counted: 0,
            delimiter: ";",
            versioned: false,
            backslash: dialect == "mysql",
            ansi: dialect != "mysql",
            connected: 0,
        }
    }

    fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn byte(&self, ahead: usize) -> u8 {
        self.text
            .as_bytes()
            .get(self.at + ahead)
            .copied()
            .unwrap_or(0)
    }

    fn line(&mut self) -> usize {
        let new = self.text.as_bytes().get(self.counted..self.at);
        self.lines += new
            .unwrap_or_default()
            .iter()
            .filter(|b| **b == b'\n')
            .count();
        self.counted = self.at;
        self.lines
    }

    fn fail<T>(&mut self, what: &'static str) -> Result<T, LexError> {
        Err(LexError {
            line: self.line(),
            what,
        })
    }

    /// Past the end of the line.
    fn skip_line(&mut self) {
        self.at += self.rest().find('\n').map_or(self.rest().len(), |n| n + 1);
    }

    /// Past a `/* ... */`; PostgreSQL and DuckDB nest them.
    fn comment(&mut self) -> Result<(), LexError> {
        let nests = !self.mysql && !self.sqlite;
        let mut depth = 0usize;
        loop {
            match (self.byte(0), self.byte(1)) {
                (b'/', b'*') if depth == 0 || nests => {
                    depth += 1;
                    self.at += 2;
                }
                (b'*', b'/') => {
                    depth -= 1;
                    self.at += 2;
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ if self.at >= self.text.len() => {
                    // SQLite ends an open comment at the end of the file.
                    return if self.sqlite {
                        Ok(())
                    } else {
                        self.fail("a comment has no end")
                    };
                }
                _ => self.at += 1,
            }
        }
    }

    /// Past white space and comments, into a version comment that MySQL reads.
    fn blank(&mut self) -> Result<(), LexError> {
        loop {
            match (self.byte(0), self.byte(1)) {
                (b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c, _) => self.at += 1,
                // MySQL's `--` needs white space or a control character behind it.
                (b'-', b'-') if !self.mysql || self.byte(2) <= b' ' => {
                    // PostgreSQL and DuckDB end this comment at a carriage return too.
                    let ends = |c| c == '\n' || c == '\r' && !self.mysql && !self.sqlite;
                    self.at += self.rest().find(ends).unwrap_or(self.rest().len());
                }
                (b'#', _) if self.mysql => self.skip_line(),
                (b'*', b'/') if self.versioned => {
                    self.versioned = false;
                    self.at += 2;
                }
                (b'/', b'*') if self.mysql && self.byte(2) == b'!' && !self.versioned => {
                    let digits = self
                        .rest()
                        .bytes()
                        .skip(3)
                        .take(6)
                        .take_while(u8::is_ascii_digit)
                        .count();
                    let version = self
                        .rest()
                        .get(3..3 + digits)
                        .and_then(|d| d.parse::<u32>().ok());
                    if digits >= 5 && version.is_some_and(|v| v > MYSQL) {
                        self.comment()?;
                    } else {
                        self.versioned = true;
                        self.at += 3 + if digits >= 5 { digits } else { 0 };
                    }
                }
                (b'/', b'*') => self.comment()?,
                _ => return Ok(()),
            }
        }
    }

    /// The text up to the closing `quote`, which doubles inside, and past it.
    fn quoted(&mut self, quote: u8, backslash: bool) -> Result<&'a str, LexError> {
        self.at += 1;
        let start = self.at;
        while self.at < self.text.len() {
            match self.byte(0) {
                b'\\' if backslash => self.at += 2,
                b if b == quote => {
                    if quote != b']' && self.byte(1) == quote {
                        self.at += 2;
                        continue;
                    }
                    let inner = self.text.get(start..self.at).unwrap_or_default();
                    self.at += 1;
                    return Ok(inner);
                }
                _ => self.at += 1,
            }
        }
        self.at = start;
        self.fail("a quoted text has no end")
    }

    fn name(&mut self, quote: char) -> Result<Token<'a>, LexError> {
        let close = if quote == '[' { ']' } else { quote };
        let inner = self.quoted(close as u8, false)?;
        let twice = [close, close].iter().collect::<String>();
        Ok(Token::Name(if quote != '[' && inner.contains(&twice) {
            Cow::Owned(inner.replace(&twice, &close.to_string()))
        } else {
            Cow::Borrowed(inner)
        }))
    }

    /// PostgreSQL's `U&"..."`: a backslash and four hexadecimal digits, or `\+` and six, stand
    /// for a character. Another escape character (`UESCAPE`) is not read.
    fn unicode(&mut self) -> Result<Token<'a>, LexError> {
        let Token::Name(written) = self.name('"')? else {
            return self.fail("a name is missing");
        };
        let mut units: Vec<u16> = Vec::new();
        let mut rest = written.as_ref();
        while let Some(first) = rest.chars().next() {
            let digits = match rest.as_bytes() {
                [b'\\', b'\\', ..] => {
                    units.push(u16::from(b'\\'));
                    rest = &rest[2..];
                    continue;
                }
                [b'\\', b'+', ..] => 2..8,
                [b'\\', ..] => 1..5,
                _ => {
                    units.extend(first.encode_utf16(&mut [0; 2]).iter());
                    rest = &rest[first.len_utf8()..];
                    continue;
                }
            };
            let code = rest
                .get(digits.clone())
                .filter(|code| code.bytes().all(|b| b.is_ascii_hexdigit()))
                .and_then(|code| u32::from_str_radix(code, 16).ok());
            match code {
                // Two escapes may spell the halves of one character.
                Some(code) => match (u16::try_from(code), char::from_u32(code)) {
                    (Ok(unit), _) => units.push(unit),
                    (_, Some(one)) => units.extend(one.encode_utf16(&mut [0; 2]).iter()),
                    _ => return self.fail("a Unicode escape is no character"),
                },
                None => return self.fail("a Unicode escape is not read"),
            }
            rest = &rest[digits.end..];
        }
        match String::from_utf16(&units) {
            Ok(name) => Ok(Token::Name(Cow::Owned(name))),
            Err(_) => self.fail("a Unicode escape is no character"),
        }
    }

    /// `$tag$ ... $tag$` of PostgreSQL and DuckDB; `None` for another `$`.
    fn dollar(&mut self) -> Result<Option<Token<'a>>, LexError> {
        let rest = self.rest();
        let tag = rest
            .bytes()
            .skip(1)
            .take_while(|b| word_byte(*b) && *b != b'$')
            .count();
        if rest.as_bytes().get(tag + 1) != Some(&b'$') || self.byte(1).is_ascii_digit() {
            return Ok(None);
        }
        let mark = rest.get(..tag + 2).unwrap_or_default();
        let body = rest.get(tag + 2..).unwrap_or_default();
        let Some(end) = body.find(mark) else {
            return self.fail("a quoted text has no end");
        };
        self.at += 2 * mark.len() + end;
        Ok(Some(Token::Text(body.get(..end).unwrap_or_default())))
    }

    fn token(&mut self) -> Result<Token<'a>, LexError> {
        let first = self.byte(0);
        match first {
            b'\'' => return Ok(Token::Text(self.quoted(b'\'', self.backslash)?)),
            b'"' if self.ansi => return self.name('"'),
            b'"' => return Ok(Token::Text(self.quoted(b'"', self.backslash)?)),
            b'`' if self.mysql || self.sqlite => return self.name('`'),
            b'[' if self.sqlite => return self.name('['),
            b'$' if !self.mysql && !self.sqlite => {
                if let Some(text) = self.dollar()? {
                    return Ok(text);
                }
            }
            b'0'..=b'9' => {
                let end = self
                    .rest()
                    .bytes()
                    .take_while(|b| word_byte(*b) || *b == b'.')
                    .count();
                let number = self.rest().get(..end).unwrap_or_default();
                self.at += end;
                return Ok(Token::Number(number));
            }
            _ => {}
        }
        if word_byte(first) && first != b'$' {
            let end = self.rest().bytes().take_while(|b| word_byte(*b)).count();
            let word = self.rest().get(..end).unwrap_or_default();
            self.at += end;
            if self.postgres
                && word.eq_ignore_ascii_case("u")
                && (self.byte(0), self.byte(1)) == (b'&', b'"')
            {
                self.at += 1;
                return self.unicode();
            }
            // PostgreSQL's and DuckDB's `E'...'` escapes with backslashes.
            if !self.mysql
                && !self.sqlite
                && word.eq_ignore_ascii_case("e")
                && self.byte(0) == b'\''
            {
                return Ok(Token::Text(self.quoted(b'\'', true)?));
            }
            return Ok(Token::Word(word));
        }
        self.at += 1;
        Ok(Token::Mark(char::from(first)))
    }

    /// The next statement; `None` after the last.
    ///
    /// # Errors
    /// [`LexError`] when a text, comment, parenthesis or `COPY` block has no end.
    pub fn statement(&mut self) -> Result<Option<Statement<'a>>, LexError> {
        let mut tokens: Vec<Token<'a>> = Vec::new();
        let (mut line, mut cut, mut depth) = (0, false, 0usize);
        // A SQLite trigger and a PostgreSQL `BEGIN ATOMIC` body end at `; END ;`.
        let (mut body, mut opened, mut ends) = (false, true, false);
        loop {
            self.blank()?;
            if tokens.is_empty() {
                line = self.line();
                if self.postgres && self.byte(0) == b'\\' {
                    let command = self.rest().split_whitespace().next();
                    self.connected += usize::from(matches!(command, Some("\\connect" | "\\c")));
                    self.skip_line();
                    continue;
                }
                if self.mysql
                    && self.byte(9) <= b' '
                    && self
                        .rest()
                        .get(..9)
                        .is_some_and(|w| w.eq_ignore_ascii_case("DELIMITER"))
                {
                    let end = self.rest().find('\n').unwrap_or(self.rest().len());
                    let mark = self.rest().get(9..end).unwrap_or_default().trim();
                    if mark.is_empty() {
                        return self.fail("DELIMITER names no delimiter");
                    }
                    self.delimiter = mark;
                    self.at += end;
                    continue;
                }
            }
            if self.at >= self.text.len() {
                if depth > 0 || body {
                    return Err(LexError {
                        line,
                        what: "a statement has no end",
                    });
                }
                return Ok((!tokens.is_empty()).then_some(Statement { line, tokens, cut }));
            }
            if self.rest().starts_with(self.delimiter)
                && !(self.postgres && depth > 0)
                && !(body && !ends)
            {
                self.at += self.delimiter.len();
                if tokens.is_empty() {
                    continue;
                }
                self.copied(&tokens, line)?;
                return Ok(Some(Statement { line, tokens, cut }));
            }
            let token = self.token()?;
            match token {
                Token::Mark('(') => depth += 1,
                Token::Mark(')') => depth = depth.saturating_sub(1),
                Token::Word(_)
                    if (self.sqlite && tokens.len() < 3 && token.is("TRIGGER"))
                        || (self.postgres
                            && token.is("ATOMIC")
                            && tokens.last().is_some_and(|t| t.is("BEGIN"))) =>
                {
                    body = tokens.first().is_some_and(|t| t.is("CREATE"));
                }
                _ => {}
            }
            // `ends` holds only right after an END that follows a `;` or the word ATOMIC.
            ends = opened && token.is("END");
            opened = token == Token::Mark(';') || token.is("ATOMIC");
            if tokens.len() < MAX_TOKENS {
                tokens.push(token);
            } else {
                cut = true;
            }
        }
    }

    /// Past the data lines of a `COPY ... FROM stdin` statement.
    fn copied(&mut self, tokens: &[Token<'_>], line: usize) -> Result<(), LexError> {
        if !self.postgres
            || !tokens.first().is_some_and(|t| t.is("COPY"))
            || !tokens
                .windows(2)
                .any(|pair| pair[0].is("FROM") && pair[1].is("STDIN"))
        {
            return Ok(());
        }
        self.skip_line();
        while self.at < self.text.len() {
            let row = self.rest().lines().next().unwrap_or_default();
            self.skip_line();
            if row == "\\." {
                return Ok(());
            }
        }
        Err(LexError {
            line,
            what: "COPY data has no end",
        })
    }
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    fn all(text: &str, dialect: &str) -> Result<Vec<String>, LexError> {
        let mut lexer = Lexer::new(text, dialect);
        let mut found = Vec::new();
        while let Some(statement) = lexer.statement()? {
            let words: Vec<String> = statement
                .tokens
                .iter()
                .map(|t| match t {
                    Token::Word(w) | Token::Number(w) => (*w).to_owned(),
                    Token::Name(n) => format!("<{n}>"),
                    Token::Text(t) => format!("'{t}'"),
                    Token::Mark(c) => c.to_string(),
                })
                .collect();
            found.push(format!("{}: {}", statement.line, words.join(" ")));
        }
        Ok(found)
    }

    #[test]
    fn postgres_statements() {
        let text = "\\restrict x;y\n-- a; b\nSET a = 'x;''y';\nCREATE FUNCTION f() AS $b$ ; $c$ $b$;\n\
                    COPY t (a) FROM stdin;\nCREATE TABLE fake (x int);\n\\.\n/* /* ; */ ; */ SELECT E'\\';', 1;\n\
                    CREATE FUNCTION g() BEGIN ATOMIC SELECT CASE WHEN a THEN 1 END; SELECT 2; END;\n\
                    CREATE RULE r AS ON DELETE TO t DO (DELETE FROM a; DELETE FROM b);\nCREATE TABLE \"a\"\"b\".c";
        assert_eq!(
            all(text, "postgres").unwrap(),
            [
                "3: SET a = 'x;''y'",
                "4: CREATE FUNCTION f ( ) AS ' ; $c$ '",
                "5: COPY t ( a ) FROM stdin",
                "8: SELECT '\\';' , 1",
                "9: CREATE FUNCTION g ( ) BEGIN ATOMIC SELECT CASE WHEN a THEN 1 END ; SELECT 2 ; END",
                "10: CREATE RULE r AS ON DELETE TO t DO ( DELETE FROM a ; DELETE FROM b )",
                "11: CREATE TABLE <a\"b> . c",
            ]
        );
    }

    #[test]
    fn mysql_statements() {
        let text = "/*!40101 SET a=1 */;\n# x;\nCREATE TABLE `a``b` (c int /*!80023 INVISIBLE */ /*!99999 no */, d int /*M! no */) \
                    COMMENT='it\\'s; \"';\nDELIMITER ;;\nCREATE TRIGGER t BEGIN SET a = 1; END;;\nDELIMITER ;\nSELECT 1--1, \"x;\";";
        assert_eq!(
            all(text, "mysql").unwrap(),
            [
                "1: SET a = 1",
                "3: CREATE TABLE <a`b> ( c int INVISIBLE , d int ) COMMENT = 'it\\'s; \"'",
                "5: CREATE TRIGGER t BEGIN SET a = 1 ; END",
                "7: SELECT 1 - - 1 , 'x;'",
            ]
        );
    }

    #[test]
    fn sqlite_statements() {
        let text = "CREATE TRIGGER t AFTER INSERT ON a BEGIN DELETE FROM b; SELECT CASE 1 WHEN 1 THEN 2 END; END;\n\
                    CREATE TABLE [a b] ('c' TEXT, `d` INT); /* open";
        assert_eq!(
            all(text, "sqlite").unwrap(),
            [
                "1: CREATE TRIGGER t AFTER INSERT ON a BEGIN DELETE FROM b ; SELECT CASE 1 WHEN 1 THEN 2 END ; END",
                "2: CREATE TABLE <a b> ( 'c' TEXT , <d> INT )",
            ]
        );
    }

    #[test]
    fn a_line_comment_ends_where_the_client_ends_it() {
        let text = "CREATE TABLE t (a INT, -- one\r b INT, -- two\r\n c INT)";
        for dialect in ["postgres", "duckdb"] {
            let found = all(text, dialect).unwrap();
            assert_eq!(found, ["1: CREATE TABLE t ( a INT , b INT , c INT )"]);
        }
        for dialect in ["mysql", "sqlite"] {
            let found = all(text, dialect).unwrap();
            assert_eq!(found, ["1: CREATE TABLE t ( a INT , c INT )"]);
        }
    }

    #[test]
    fn what_has_no_end_refuses() {
        for (dialect, text, line) in [
            ("postgres", "SELECT 1;\nSELECT 'x", 2),
            ("postgres", "SELECT $a$ x", 1),
            ("postgres", "SELECT (1;\nCREATE TABLE t (a int);", 1),
            ("postgres", "COPY t FROM stdin;\n1\n", 1),
            ("postgres", "SELECT /* 1", 1),
            ("mysql", "SELECT `a", 1),
            ("mysql", "DELIMITER\nSELECT 1", 1),
            ("sqlite", "CREATE TRIGGER t BEGIN SELECT 1;", 1),
        ] {
            let error = all(text, dialect).unwrap_err();
            assert_eq!(error.line, line, "{text}");
        }
    }
}
