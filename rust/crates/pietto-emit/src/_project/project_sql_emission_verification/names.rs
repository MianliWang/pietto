//! Whether a statement writes each column that it reads, told by its text alone.
//!
//! A statement leaves out the columns that nothing reads, and the walk that compares its text with
//! the units takes them from the same computation as the writer. This check knows neither: it reads
//! the SQL, and each `relation.column` has to name a column that the relation writes.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The columns of a relation, or None for one whose columns the text does not name: a table, or a
/// function or a VALUES list without a list of names.
type Columns = Option<Rc<HashSet<String>>>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Name(String),
    Word(String),
    Value,
    Sign(u8),
}

/// One SELECT: what its FROM names, what it reads and what it writes.
#[derive(Default)]
struct Select {
    relations: HashMap<String, Columns>,
    /// The columns of the FROM or JOIN item at hand, whose alias comes next.
    aliased: Columns,
    reads: Vec<(String, String)>,
    written: HashSet<String>,
    /// Still in the SELECT list.
    listed: bool,
    /// `SELECT *`.
    star: bool,
}

/// What stands between two parentheses, or the whole statement.
#[derive(Default)]
struct Level {
    select: Option<Select>,
    /// The columns of a query, those of the first SELECT of a set operation.
    columns: Columns,
    /// The CTEs are defined here.
    with: bool,
    /// Only the second SELECT of a recursive UNION DISTINCT reads its own CTE.
    step: bool,
    /// A derived table without LATERAL, which reads nothing of the SELECT around it.
    apart: bool,
    /// The CTE that is defined next, with its column list.
    next: Option<(String, Columns)>,
    /// The CTE that this level is the body of.
    cte: Option<(String, Columns)>,
}

/// Whether every read of `sql` finds its column. False too for text that this reader does not know.
pub(super) fn resolve(mysql: bool, sql: &[u8]) -> bool {
    (std::str::from_utf8(sql).ok())
        .and_then(|sql| tokens(mysql, sql))
        .is_some_and(|tokens| read(&tokens).is_some())
}

/// The tokens without comments; None for a quote that nothing closes.
fn tokens(mysql: bool, sql: &str) -> Option<Vec<Token>> {
    let mut found = Vec::new();
    let mut rest = sql;
    while let Some(first) = rest.chars().next() {
        let width = match first {
            '"' | '`' | '\'' => {
                let escaped =
                    first == '\'' && (mysql || found.last() == Some(&Token::Word("E".to_owned())));
                let (text, width) = quoted(rest, first, escaped)?;
                found.push(if first == '\'' {
                    Token::Value
                } else {
                    Token::Name(text)
                });
                width
            }
            '/' if rest.starts_with("/*") => rest.find("*/")? + 2,
            c if c.is_ascii_alphanumeric() || c == '_' => {
                let width = (rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')))
                    .unwrap_or(rest.len());
                found.push(Token::Word(rest.get(..width)?.to_owned()));
                width
            }
            c if c.is_whitespace() => c.len_utf8(),
            c => {
                found.push(Token::Sign(u8::try_from(c).ok()?));
                c.len_utf8()
            }
        };
        rest = rest.get(width..)?;
    }
    Some(found)
}

/// The text between two `quote`s, one of which stands for itself when doubled, and its width.
fn quoted(sql: &str, quote: char, escaped: bool) -> Option<(String, usize)> {
    let mut text = String::new();
    let mut characters = sql.char_indices().skip(1).peekable();
    while let Some((at, c)) = characters.next() {
        if c == quote {
            if characters.next_if(|(_, next)| *next == quote).is_none() {
                return Some((text, at + c.len_utf8()));
            }
        } else if c == '\\' && escaped {
            characters.next();
        }
        text.push(c);
    }
    None
}

/// Reads the statement; None when a read finds no column.
fn read(tokens: &[Token]) -> Option<()> {
    let recursive = matches!(tokens, [Token::Word(with), Token::Word(rec), ..]
        if with == "WITH" && rec == "RECURSIVE");
    let mut ctes: HashMap<String, Columns> = HashMap::new();
    let mut levels = vec![Level::default()];
    // The columns of the query that the last parenthesis closed.
    let mut closed: Columns = None;
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        let before = |n: usize| at.checked_sub(n).and_then(|at| tokens.get(at));
        let word = |n: usize, text: &str| matches!(before(n), Some(Token::Word(w)) if w == text);
        let mut next = at + 1;
        match token {
            Token::Sign(b'(') => {
                let level = levels.last_mut()?;
                let body = level.with && (word(1, "AS") || word(1, "MATERIALIZED"));
                let cte = if body { level.next.take() } else { None };
                levels.push(Level {
                    cte,
                    apart: word(1, "FROM") && !word(2, "DISTINCT") || word(1, "JOIN"),
                    ..Level::default()
                });
            }
            Token::Sign(b')') => {
                let mut level = levels.pop()?;
                level.finish(&mut levels)?;
                let outer = levels.last_mut()?;
                if let Some((name, list)) = level.cte {
                    ctes.insert(name, list.or(level.columns));
                } else {
                    // The first operand of a set operation.
                    if outer.select.is_none() && outer.columns.is_none() {
                        outer.columns.clone_from(&level.columns);
                    }
                    closed = level.columns;
                }
            }
            Token::Sign(b'*') if word(1, "SELECT") || word(1, "DISTINCT") && word(2, "SELECT") => {
                levels.last_mut()?.select.as_mut()?.star = true;
            }
            Token::Word(text) if text == "WITH" => levels.last_mut()?.with = true,
            Token::Word(text) if text == "SELECT" => {
                let mut level = levels.pop()?;
                level.finish(&mut levels)?;
                level.step = recursive
                    && level.cte.is_some()
                    && level.columns.is_some()
                    && word(2, "UNION")
                    && word(1, "DISTINCT");
                level.with = false;
                level.select = Some(Select {
                    listed: true,
                    ..Select::default()
                });
                levels.push(level);
            }
            Token::Word(text) if text == "FROM" && !word(1, "DISTINCT") => {
                if let Some(select) = &mut levels.last_mut()?.select {
                    select.listed = false;
                }
            }
            // The type of a CAST that the database's user made: "app"."mood".
            Token::Name(_) if word(1, "AS") && tokens.get(next) == Some(&Token::Sign(b'.')) => {
                let Some(Token::Name(_)) = tokens.get(next + 1) else {
                    return None;
                };
                next += 2;
            }
            Token::Name(name) => {
                let level = levels.last_mut()?;
                let from = level.select.is_some()
                    && (word(1, "FROM") && !word(2, "DISTINCT") || word(1, "JOIN"));
                // A list of names after a CTE's name or an alias.
                let list = if level.with || word(1, "AS") {
                    names(tokens, next)
                } else {
                    None
                };
                if let Some((_, end)) = &list {
                    next = *end;
                }
                let list = list.map(|(names, _)| Rc::new(names));
                if level.with {
                    level.next = Some((name.clone(), list));
                } else if word(1, "AS") {
                    if let Some(select) = level.select.as_mut().filter(|select| select.listed) {
                        select.written.insert(name.clone());
                    } else {
                        let select = nearest(&mut levels)?;
                        let columns = match before(2)? {
                            Token::Sign(b')') => closed.take(),
                            Token::Name(_) => select.aliased.take(),
                            _ => return None,
                        };
                        select.relations.insert(name.clone(), list.or(columns));
                    }
                } else if tokens.get(next) == Some(&Token::Sign(b'.')) {
                    let Some(Token::Name(column)) = tokens.get(next + 1) else {
                        return None;
                    };
                    next += 2;
                    // An item that is a column alone writes its name.
                    let starts = matches!(before(1), Some(Token::Sign(b',')))
                        || word(1, "SELECT")
                        || word(1, "DISTINCT");
                    let ends = matches!(tokens.get(next), Some(Token::Sign(b',')))
                        || matches!(tokens.get(next), Some(Token::Word(w)) if w == "FROM");
                    if let Some(select) = &mut level.select
                        && select.listed
                        && starts
                        && ends
                    {
                        select.written.insert(column.clone());
                    }
                    let select = nearest(&mut levels)?;
                    if from {
                        select.item(column, None, tokens.get(next));
                    } else {
                        select.reads.push((name.clone(), column.clone()));
                    }
                } else if from {
                    // In a step, the working table has the seed's column list. It is
                    // unavailable in the seed, in nested SELECTs or to other CTEs
                    // until its closing parenthesis.
                    let columns = if level.step
                        && word(1, "JOIN")
                        && let Some((own, list)) = &level.cte
                        && own == name
                    {
                        list.clone().or_else(|| level.columns.clone())
                    } else {
                        ctes.get(name)?.clone()
                    };
                    nearest(&mut levels)?.item(name, columns, tokens.get(next));
                }
            }
            _ => {}
        }
        at = next;
    }
    let mut last = levels.pop()?;
    last.finish(&mut levels)?;
    levels.is_empty().then_some(())
}

/// The names between parentheses that open at `at`, and where the tokens go on after them.
fn names(tokens: &[Token], at: usize) -> Option<(HashSet<String>, usize)> {
    let mut names = HashSet::new();
    let mut after = tokens.get(at..)?.iter();
    if after.next() != Some(&Token::Sign(b'(')) {
        return None;
    }
    for (n, token) in after.enumerate() {
        match token {
            Token::Name(name) => {
                names.insert(name.clone());
            }
            Token::Sign(b')') => return Some((names, at + n + 2)),
            Token::Sign(b',') => {}
            _ => return None,
        }
    }
    None
}

/// The SELECT that a token of the innermost parentheses belongs to.
fn nearest(levels: &mut [Level]) -> Option<&mut Select> {
    (levels.iter_mut().rev()).find_map(|level| level.select.as_mut())
}

/// The SELECT whose relations a query inside `levels` reads, past the one that a derived table
/// stands in.
fn outer(levels: &mut [Level], mut apart: bool) -> Option<&mut Select> {
    (levels.iter_mut().rev()).find_map(|level| {
        let past = level.select.is_some() && apart;
        apart = level.apart || apart && !past;
        level.select.as_mut().filter(|_| !past)
    })
}

impl Select {
    /// A FROM or JOIN item is a relation of this SELECT under its own name only without an alias:
    /// a table can have the name of another item's alias.
    fn item(&mut self, name: &str, columns: Columns, after: Option<&Token>) {
        if matches!(after, Some(Token::Word(word)) if word == "AS") {
            self.aliased = columns;
        } else {
            self.relations.insert(name.to_owned(), columns);
        }
    }
}

impl Level {
    /// Ends the SELECT of this level. A read of a relation that it does not name belongs to the
    /// SELECT around it.
    fn finish(&mut self, around: &mut [Level]) -> Option<()> {
        let Some(select) = self.select.take() else {
            return Some(());
        };
        for (relation, column) in select.reads {
            match select.relations.get(&relation) {
                Some(Some(columns)) if !columns.contains(&column) => return None,
                Some(_) => {}
                None => outer(around, self.apart)?.reads.push((relation, column)),
            }
        }
        if self.columns.is_none() {
            self.columns = if select.star {
                let mut relations = select.relations.into_values();
                let only = relations.next()?;
                if relations.next().is_some() {
                    return None;
                }
                only
            } else {
                Some(Rc::new(select.written))
            };
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_reads_only_the_working_table_of_its_seed() {
        let sql = r#"WITH RECURSIVE "p0" AS (SELECT 1 AS "v" UNION DISTINCT SELECT "e"."dst" AS "v" FROM "app"."edges" AS "e" INNER JOIN "p0" ON "p0"."v" = "e"."src") SELECT "p0"."v" AS "v" FROM "p0""#;
        assert!(resolve(false, sql.as_bytes()));
        for faulty in [
            sql.replace(" RECURSIVE", ""),
            sql.replace("UNION DISTINCT", "UNION ALL"),
            sql.replace(r#"ON "p0"."v""#, r#"ON "p0"."x""#),
            sql.replace(r#"JOIN "p0""#, r#"JOIN "p1""#),
        ] {
            assert!(!resolve(false, faulty.as_bytes()));
        }
    }

    #[test]
    fn a_read_finds_the_column_that_its_relation_writes() {
        for (whole, gone) in [
            (
                r#"WITH "p0" AS (SELECT "s0"."a" AS "c0", "s0"."b" AS "c1" FROM "x"."t" AS "s0") SELECT "t0"."c1" AS "b" FROM "p0" AS "t0""#,
                r#", "s0"."b" AS "c1""#,
            ),
            (
                r#"WITH "p0" ("c0", "c1") AS (VALUES (1, 'a "b" ''c'''), (2, E'\047')) SELECT "t0"."c1" AS "b" FROM "p0" AS "t0""#,
                r#", "c1""#,
            ),
            (
                r#"WITH "p0" AS (SELECT "s0"."a" AS "c0", CAST("s0"."b" AS "x"."mood") AS "c1" FROM "x"."t" AS "s0") SELECT "t0"."c0" AS "a" FROM "p0" AS "t0" WHERE "t0"."c1" > CAST('b' AS "x"."mood")"#,
                r#", CAST("s0"."b" AS "x"."mood") AS "c1""#,
            ),
            (
                r#"SELECT "m0"."a" AS "a", (SELECT "e0"."c0" FROM (SELECT "m0"."b" AS "c0") AS "e0") AS "b" FROM (SELECT 1 AS "a", 2 AS "b") AS "m0" WHERE "m0"."a" IS DISTINCT FROM 3"#,
                r#", 2 AS "b""#,
            ),
            (
                "WITH `p0` AS (SELECT 1 AS `c0`, 2 AS `c1`) SELECT `t0`.`c1` AS `b` FROM (SELECT DISTINCT * FROM `p0`) AS `t0`",
                ", 2 AS `c1`",
            ),
            (
                "WITH `p0` AS (SELECT `s0`.`a` AS `c0`, 1 AS `c1` FROM `x`.`t` AS `s0` UNION ALL SELECT 1, 2) SELECT /*+ X(`q`.`z`) */ `t0`.`c1` AS `b` FROM (SELECT * FROM `p0` LIMIT 9) AS `t0`",
                ", 1 AS `c1`",
            ),
            (
                r#"WITH "p0" AS (WITH "__pietto_apart" AS (SELECT 1) SELECT "s0"."a" AS "c0", "s0"."b" AS "c1" FROM "x"."t" AS "s0"), "p1" AS (SELECT "t0"."c1" AS "c2" FROM "p0" AS "t0") SELECT "t1"."c2" AS "b" FROM "p1" AS "t1""#,
                r#", "s0"."b" AS "c1""#,
            ),
            // The operand of a comparison is no derived table.
            (
                r#"SELECT "m0"."a" IS NOT DISTINCT FROM (SELECT "m0"."b") AS "k" FROM (SELECT 1 AS "a", 2 AS "b") AS "m0""#,
                r#", 2 AS "b""#,
            ),
            // Tables with the names of other items' aliases.
            (
                r#"WITH "p0" AS (SELECT "s0"."a" AS "c0", "s0"."b" AS "c1" FROM "x"."t" AS "s0") SELECT "m0"."c1" AS "a", "m1"."b" AS "b" FROM "p0" AS "m0" INNER JOIN "x"."m0" AS "m1" ON "m0"."c0" = "m1"."a" INNER JOIN "x"."m1" AS "w" ON "w"."a" = "m1"."a""#,
                r#", "s0"."b" AS "c1""#,
            ),
            // The derived table reads the outer "t0", not itself.
            (
                r#"SELECT (SELECT "t0"."c0" FROM (SELECT "t1"."a" AS "c0" FROM "x"."t" AS "t1" WHERE "t1"."b" = "t0"."c1") AS "t0") AS "k" FROM (SELECT 1 AS "c0", 2 AS "c1") AS "t0""#,
                r#", 2 AS "c1""#,
            ),
            (
                r#"SELECT "u0"."c0" AS "a" FROM "x"."t" AS "s0" INNER JOIN LATERAL ROWS FROM (unnest("s0"."a"), unnest("s0"."b")) AS "u0" ("c0", "c1") ON TRUE WHERE EXTRACT(YEAR FROM "s0"."d") = "u0"."c1""#,
                r#", "c1""#,
            ),
            (
                r#"SELECT "w"."c1" AS "a" FROM (SELECT "u"."c0", "u"."c1", MAX("u"."t") OVER (ORDER BY "u"."t", "u"."c0") AS "best" FROM (SELECT "m0"."a" AS "c0", "m0"."b" AS "c1", "m0"."d" AS "t" FROM "x"."t" AS "m0") AS "u") AS "w" WHERE "w"."best" IS NOT NULL"#,
                r#", "u"."c1""#,
            ),
        ] {
            let mysql = whole.contains('`');
            assert!(resolve(mysql, whole.as_bytes()), "{whole}");
            let mutant = whole.replacen(gone, "", 1);
            assert_ne!(mutant, whole);
            assert!(!resolve(mysql, mutant.as_bytes()), "{mutant}");
        }
        // A relation that nothing names, and text that this reader does not know.
        for sql in [
            r#"SELECT "t0"."a" AS "a" FROM "p0" AS "t0""#,
            r#"SELECT "t1"."a" AS "a" FROM "x"."t" AS "t0""#,
            r#"SELECT "t0"."a AS "a" FROM "x"."t" AS "t0""#,
        ] {
            assert!(!resolve(false, sql.as_bytes()), "{sql}");
        }
    }
}
