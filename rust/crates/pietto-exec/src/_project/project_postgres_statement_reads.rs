//! How often PostgreSQL scans what a statement of Pietto names once, told by the statement's text.
//!
//! PostgreSQL merges a WITH query that is named once with the query that reads it, and computes an
//! output of the merged one at each place that names it. A subquery in such an output is copied, and
//! each copy scans for itself. A subquery in a condition may have two plans, of which the partitions
//! of one table choose one each. So a name in FROM or JOIN is one scan, unless a subquery of an
//! expression stands around it, and one in a WITH query whose rows PostgreSQL stores always is.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

/// What a parenthesis holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Frame {
    /// The WITH query at this place of [`Statement::queries`].
    Query(usize),
    /// A query in FROM or JOIN, or an operand of a set operation.
    Relation,
    /// A subquery of an expression.
    Subquery,
    /// Anything else: a list, a call, a condition.
    Other,
}

#[derive(Debug)]
struct Query<'a> {
    name: &'a str,
    /// What MATERIALIZED or NOT MATERIALIZED says.
    stored: Option<bool>,
}

/// A relation that FROM or JOIN names, in the quotes of the text: a table or a view with its
/// schema, or a WITH query.
#[derive(Debug)]
struct Read<'a> {
    schema: Option<&'a str>,
    name: &'a str,
    /// The innermost WITH query that holds it.
    query: Option<usize>,
    /// Whether a subquery of an expression stands between the two.
    subquery: bool,
}

/// The relations and the WITH queries of a statement.
#[derive(Debug, Default)]
pub struct Statement<'a> {
    queries: Vec<Query<'a>>,
    reads: Vec<Read<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    Name(&'a str),
    Word(&'a str),
    Sign(char),
}

/// The tokens of `sql` without its literals and comments. What nothing closes ends the text.
fn tokens(sql: &str) -> Vec<Token<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(first) = sql[at..].chars().next() {
        let rest = &sql[at..];
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        let width = match first {
            '"' | '\'' => {
                let escapes = first == '\'' && found.last() == Some(&Token::Word("E"));
                let width = quoted(rest, first, escapes);
                if first == '"' {
                    found.push(Token::Name(&rest[..width]));
                }
                width
            }
            '/' if rest.starts_with("/*") => rest.find("*/").map_or(rest.len(), |end| end + 2),
            c if word(c) => {
                let width = rest.find(|c| !word(c)).unwrap_or(rest.len());
                found.push(Token::Word(&rest[..width]));
                width
            }
            c => {
                if !c.is_whitespace() {
                    found.push(Token::Sign(c));
                }
                c.len_utf8()
            }
        };
        at += width;
    }
    found
}

/// The width of the text that opens with `quote`, which stands for itself when doubled.
fn quoted(text: &str, quote: char, escapes: bool) -> usize {
    let mut rest = text.char_indices().skip(1).peekable();
    while let Some((at, c)) = rest.next() {
        if c == '\\' && escapes || c == quote && rest.next_if(|(_, c)| *c == quote).is_some() {
            if c == '\\' {
                rest.next();
            }
        } else if c == quote {
            return at + 1;
        }
    }
    text.len()
}

impl<'a> Statement<'a> {
    #[must_use]
    pub fn of(sql: &'a str) -> Self {
        let tokens = tokens(sql);
        let mut found = Self::default();
        let mut frames = vec![Frame::Relation];
        // The name that a WITH query has once its body opens.
        let mut named = "";
        for (at, token) in tokens.iter().enumerate() {
            let before = |n: usize| at.checked_sub(n).and_then(|at| tokens.get(at));
            let word = |n: usize, words: &[&str]| matches!(before(n), Some(Token::Word(w)) if words.contains(w));
            let relation =
                word(1, &["JOIN", "LATERAL"]) || word(1, &["FROM"]) && !word(2, &["DISTINCT"]);
            let opened = tokens[at..]
                .iter()
                .find(|token| **token != Token::Sign('('));
            let query = matches!(opened, Some(Token::Word("SELECT" | "WITH" | "VALUES")));
            match token {
                Token::Sign('(') => {
                    let materialized = word(1, &["MATERIALIZED"]);
                    let set = ["UNION", "INTERSECT", "EXCEPT"];
                    let operand = word(1, &set) || word(1, &["ALL", "DISTINCT"]) && word(2, &set);
                    // `((SELECT ...) UNION ALL ...)`
                    let within = before(1) == Some(&Token::Sign('('))
                        && matches!(frames.last(), Some(Frame::Query(_) | Frame::Relation));
                    frames.push(if materialized || word(1, &["AS"]) && query {
                        found.queries.push(Query {
                            name: named,
                            stored: materialized.then(|| !word(2, &["NOT"])),
                        });
                        Frame::Query(found.queries.len() - 1)
                    } else if relation || operand || within {
                        Frame::Relation
                    } else if query {
                        Frame::Subquery
                    } else {
                        Frame::Other
                    });
                }
                Token::Sign(')') => drop(frames.pop()),
                Token::Name(name) => {
                    let next = |n: usize| tokens.get(at + n);
                    let opens = matches!(next(1), Some(Token::Sign('(') | Token::Word("AS")));
                    if relation {
                        match (next(1), next(2)) {
                            (Some(Token::Sign('.')), Some(Token::Name(own))) => {
                                found.read(&frames, Some(name), own);
                            }
                            _ => found.read(&frames, None, name),
                        }
                    } else if opens
                        && (word(1, &["WITH", "RECURSIVE"]) || before(1) == Some(&Token::Sign(',')))
                    {
                        named = name;
                    }
                }
                _ => {}
            }
        }
        found
    }

    fn read(&mut self, frames: &[Frame], schema: Option<&'a str>, name: &'a str) {
        let body = |frame: &Frame| matches!(frame, Frame::Query(_));
        let within = frames.iter().rposition(body);
        self.reads.push(Read {
            schema,
            name,
            query: within.and_then(|at| match frames.get(at) {
                Some(Frame::Query(query)) => Some(*query),
                _ => None,
            }),
            subquery: (frames.iter().skip(within.unwrap_or_default()))
                .any(|f| *f == Frame::Subquery),
        });
    }

    fn of_name(&self, schema: Option<&str>, name: &str) -> impl Iterator<Item = &Read<'a>> {
        (self.reads.iter()).filter(move |read| (read.schema, read.name) == (schema, name))
    }

    /// How often the text names the relation `schema`.`name`, both in their quotes.
    #[must_use]
    pub fn times(&self, (schema, name): (&str, &str)) -> usize {
        self.of_name(Some(schema), name).count()
    }

    /// Whether PostgreSQL scans that relation once for each place that names it.
    #[must_use]
    pub fn scans_once(&self, (schema, name): (&str, &str)) -> bool {
        (self.of_name(Some(schema), name)).all(|read| self.is_one_scan(read))
    }

    fn is_one_scan(&self, read: &Read<'_>) -> bool {
        let mut read = read;
        // Each step goes to a query that opens later, or the text is none of Pietto's.
        for _ in 0..=self.queries.len() {
            if read.subquery {
                return false;
            }
            let Some(query) = read.query.and_then(|query| self.queries.get(query)) else {
                return true;
            };
            if query.stored == Some(true) {
                return true;
            }
            let known = self.queries.iter().filter(|other| other.name == query.name);
            let mut named = self.of_name(None, query.name);
            match (named.next(), named.next(), known.count(), query.stored) {
                (None, ..) => return true,
                (Some(only), None, 1, _) => read = only,
                // PostgreSQL stores what two places read.
                (_, Some(_), 1, None) => return true,
                _ => return false,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_from_is_one_scan_and_one_in_a_subquery_is_not() {
        const V: (&str, &str) = ("\"f\"", "\"v\"");
        let once = |sql: &str| {
            let statement = Statement::of(sql);
            assert_eq!(statement.times(V), 1, "{sql}");
            statement.scans_once(V)
        };
        for sql in [
            r#"SELECT "s0"."id" AS "id" FROM "f"."v" AS "s0""#,
            r#"WITH "p0" AS (SELECT 1 FROM "f"."t" AS "m0" LEFT JOIN "f"."v" AS "m1" ON (1 = 1)) SELECT 1 FROM "p0" AS "t0""#,
            r#"SELECT 1 FROM (SELECT 1 FROM "f"."v" AS "s0" LIMIT 9) AS "t0""#,
            r#"SELECT 1 FROM "f"."t" AS "m0" LEFT JOIN LATERAL (SELECT 1 FROM "f"."v" AS "e0" LIMIT 1) AS "m1" ON TRUE"#,
            r#"WITH "p0" AS ((SELECT 1 FROM "f"."v" AS "s0") UNION ALL (SELECT 2)) SELECT 1 FROM "p0" AS "t0""#,
            r#"WITH "p0" AS (SELECT 1 UNION ALL SELECT 1 FROM "f"."v" AS "s0") SELECT 1 FROM "p0" AS "t0""#,
            // PostgreSQL stores what two places read, and what the text says.
            r#"WITH "p0" ("c0", "c1") AS (SELECT 1, 2 FROM "f"."v" AS "s0") SELECT 1 FROM "p0" AS "t0" WHERE EXISTS (SELECT 1 FROM "p0" AS "e0")"#,
            r#"WITH "p0" AS MATERIALIZED (SELECT 1 FROM "f"."v" AS "s0") SELECT (SELECT 1 FROM "p0" AS "e0") AS "a""#,
            r#"WITH "p0" AS (WITH "__pietto_apart" AS (SELECT 1) SELECT 1 FROM "f"."v" AS "s0") SELECT 1 FROM "p0" AS "t0""#,
            // The text of a literal is none of the statement.
            r#"SELECT E'\'(SELECT 1 FROM "f"."v"', ' FROM "f"."v" (SELECT ''x' AS "a", "s0"."x" IS DISTINCT FROM "s0"."y" FROM "f"."v" AS "s0""#,
        ] {
            assert!(once(sql), "{sql}");
        }
        for sql in [
            r#"SELECT 1 FROM "f"."t" AS "s0" WHERE (NOT EXISTS (SELECT 1 FROM "f"."v" AS "e0"))"#,
            r#"SELECT 1 FROM "f"."t" AS "s0" WHERE EXISTS (SELECT 1 FROM (SELECT 1 FROM "f"."v" AS "e1") AS "e0")"#,
            r#"SELECT CAST((SELECT 1 FROM "f"."v" AS "e0") AS pg_catalog.int8) AS "a" FROM "f"."t" AS "s0""#,
            r#"WITH "p0" AS (SELECT 1 FROM "f"."v" AS "s0"), "p1" AS (SELECT 1 FROM "p0" AS "t0") SELECT (SELECT 1 FROM "p1" AS "e0") AS "a""#,
            // Stored, but only behind the subquery.
            r#"WITH "p0" AS MATERIALIZED (SELECT (SELECT 1 FROM "f"."v" AS "e0") AS "a") SELECT 1 FROM "p0" AS "t0""#,
            r#"WITH "p0" AS NOT MATERIALIZED (SELECT 1 FROM "f"."v" AS "s0") SELECT 1 FROM "p0" AS "t0" INNER JOIN "p0" AS "t1" ON TRUE"#,
        ] {
            assert!(!once(sql), "{sql}");
        }
        let twice = Statement::of(r#"SELECT 1 FROM "f"."v" AS "a" CROSS JOIN "f"."v" AS "b""#);
        assert_eq!((twice.times(V), twice.times(("\"f\"", "\"a\""))), (2, 0));
    }
}
