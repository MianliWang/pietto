//! The independent check of the fixed statements of `project_check_emission`: from the rule and the
//! contract's description of its sources alone, it derives the tokens that the two statements must
//! have, and compares them with the tokens of the text that was written.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::Arc;

use pietto_semantic::semantic::data_rules::{DataRule, RuleKind};
use pietto_sql::sql::mysql_pairs::{Operand, quiet_casts};
use pietto_sql::sql::mysql_render::MYSQL_HINT;
use pyvalue::json::Value;

use super::project_check_emission::{Table, rows_output};
use super::project_premise_proof::{MYSQL_COLLATIONS_SQL, POSTGRES_COLLATIONS_SQL};
use super::project_sql_emission_contract::{get_member, str_of};
use super::project_sql_emission_rows::narrow_int;

/// The test of a MySQL date that no calendar has.
const NO_CALENDAR_DAY: &str = "CASE WHEN MONTH(?) = 0 OR DAYOFMONTH(?) = 0 THEN TRUE \
     ELSE DAYOFMONTH(?) > DAYOFMONTH(LAST_DAY(?)) END";

/// Whether `sql` counts, and `rows_sql` selects, exactly the violations of `rule` over `tables`:
/// its subject, then a coverage's parent where that is another source.
pub(super) fn holds(
    family: &str,
    rule: &DataRule,
    tables: &[Arc<Table>],
    sql: &str,
    rows_sql: &str,
) -> bool {
    let reader = Reader { family, tables };
    let Some((count, rows)) = reader.expected(rule) else {
        return false;
    };
    let select = select(family);
    let same = |sql: &str, expected: &Tokens| {
        let found = sql.strip_prefix(&select).and_then(|rest| reader.lex(rest));
        found.is_some_and(|found| expected.0.get(1..) == Some(found.as_slice()))
    };
    same(sql, &count) && same(rows_sql, &rows)
}

/// Whether `sql` counts a violation, and `rows_sql` names the column and the collation, exactly
/// where the catalog gives the column of `field` of `table` no collation of the declared name.
pub(super) fn holds_collation(
    family: &str,
    table: &Table,
    field: &str,
    sql: &str,
    rows_sql: &str,
) -> bool {
    let column = table.columns.iter().find(|column| column.name == field);
    let declared = column.and_then(|column| {
        let domain = get_member(&column.representation, "domain")?;
        str_of(get_member(domain, "collation")?)
    });
    let (Some(column), Some(declared)) = (column, declared) else {
        return false;
    };
    // MySQL writes a text with a backslash or a control character by its bytes.
    let written = |value: &str| {
        let plain = |c: char| c != '\\' && !c.is_control();
        if family == "postgres" || value.chars().all(plain) {
            return Tokens(vec![Token::Text(value.to_owned())]);
        }
        let bytes = value.bytes().map(|byte| format!("{byte:02x}")).collect();
        let mut tokens = Tokens::of("_utf8mb4 X");
        tokens.0.push(Token::Text(bytes));
        tokens
    };
    let (catalog, arguments, of, by) = if family == "postgres" {
        let name = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
        let relation = format!("{}.{}", name(&table.namespace), name(&table.name));
        let relation = written(&relation).text("::pg_catalog.regclass");
        (
            POSTGRES_COLLATIONS_SQL.replace("$1::oid", "?"),
            vec![relation],
            "attname",
            "collname",
        )
    } else {
        let names = vec![written(&table.namespace), written(&table.name)];
        let catalog = MYSQL_COLLATIONS_SQL.replace("%s", "?");
        (catalog, names, "COLUMN_NAME", "COLLATION_NAME")
    };
    let mut arguments = arguments.into_iter();
    let mut inner = Tokens::default();
    for token in Tokens::of(&catalog).0 {
        if token == Token::Sign('?') {
            inner = inner.then(&arguments.next().unwrap_or_default());
        } else {
            inner.0.push(token);
        }
    }
    let (is, counted) = match family {
        "postgres" => ("OPERATOR(pg_catalog.=)", "pg_catalog.COUNT(*) AS"),
        _ => ("=", "COUNT(*) AS"),
    };
    let test = |name: &str, value: &str| {
        let own = Tokens::default().name("c").text(".").name(name);
        own.text(is).then(&written(value))
    };
    let tail = Tokens::of("FROM (SELECT 1 AS")
        .name("one")
        .text(") AS")
        .name("d")
        .text("WHERE NOT EXISTS (SELECT 1 FROM (")
        .then(&inner)
        .text(") AS")
        .name("c")
        .text("WHERE")
        .then(&test(of, &column.column))
        .text("AND")
        .then(&test(by, declared))
        .text(")");
    let count = Tokens::of(counted).name("violations").then(&tail);
    let rows = written(&column.column)
        .text("AS")
        .name("column")
        .text(",")
        .then(&written(declared))
        .text("AS")
        .name("collation")
        .then(&tail);
    let reader = Reader {
        family,
        tables: &[],
    };
    let select = select(family);
    [(sql, count), (rows_sql, rows)]
        .iter()
        .all(|(sql, expected)| {
            let found = sql.strip_prefix(&select).and_then(|rest| reader.lex(rest));
            found.is_some_and(|found| expected.0 == found)
        })
}

/// The first words of a statement: the switches that a MySQL one pins are a comment, which only
/// the text shows.
fn select(family: &str) -> String {
    match family {
        "mysql" => format!("SELECT {MYSQL_HINT} "),
        _ => "SELECT ".to_owned(),
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    /// A keyword, a function or a number, in upper case.
    Word(String),
    /// A quoted identifier, unquoted.
    Name(String),
    /// A string literal's value.
    Text(String),
    Sign(char),
}

/// The tokens of a statement, or a part of one.
#[derive(Default, Clone)]
struct Tokens(Vec<Token>);

impl Tokens {
    /// The tokens of `text`, which names nothing.
    fn of(text: &str) -> Self {
        Self(words(text).unwrap_or_default())
    }

    fn text(mut self, text: &str) -> Self {
        self.0.extend(Self::of(text).0);
        self
    }

    fn name(mut self, name: &str) -> Self {
        self.0.push(Token::Name(name.to_owned()));
        self
    }

    fn then(mut self, other: &Self) -> Self {
        self.0.extend_from_slice(&other.0);
        self
    }

    /// `parts` with the tokens of `between` between each two.
    fn join(parts: &[Self], between: &str) -> Self {
        let mut all = Self::default();
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                all = all.text(between);
            }
            all = all.then(part);
        }
        all
    }
}

/// The number at `key` of `value`, which a contract may write as text.
fn number(value: &Value, key: &str) -> Option<i128> {
    match get_member(value, key)? {
        Value::Int(number) => number.decimal_unlimited().parse().ok(),
        text => str_of(text)?.parse().ok(),
    }
}

/// The tokens of `text` with no quoted identifier in it.
fn words(text: &str) -> Option<Vec<Token>> {
    lex(text, None)
}

/// The tokens of `text`, whose identifiers are quoted by `mark`; `None` for a text that is not
/// closed. A comment is no part of a fixed statement: its characters are signs.
fn lex(text: &str, mark: Option<char>) -> Option<Vec<Token>> {
    let mut found = Vec::new();
    let mut rest = text.chars().peekable();
    while let Some(first) = rest.next() {
        if first == ' ' {
            continue;
        }
        if first == '\'' || Some(first) == mark {
            let mut value = String::new();
            loop {
                let next = rest.next()?;
                if next != first {
                    value.push(next);
                } else if rest.next_if_eq(&first).is_some() {
                    value.push(first);
                } else {
                    break;
                }
            }
            found.push(if first == '\'' {
                Token::Text(value)
            } else {
                Token::Name(value)
            });
        } else if first.is_ascii_alphanumeric() || first == '_' {
            let mut word = first.to_ascii_uppercase().to_string();
            while let Some(next) = rest.next_if(|&next| {
                next.is_ascii_alphanumeric()
                    || next == '_'
                    || (next == '.' && word.starts_with(|c: char| c.is_ascii_digit()))
            }) {
                word.push(next.to_ascii_uppercase());
            }
            found.push(Token::Word(word));
        } else {
            found.push(Token::Sign(first));
        }
    }
    Some(found)
}

struct Reader<'a> {
    family: &'a str,
    tables: &'a [Arc<Table>],
}

impl Reader<'_> {
    fn lex(&self, sql: &str) -> Option<Vec<Token>> {
        lex(
            sql,
            Some(match self.family {
                "postgres" | "duckdb" => '"',
                _ => '`',
            }),
        )
    }

    /// The count and the rows that `rule` must have.
    fn expected(&self, rule: &DataRule) -> Option<(Tokens, Tokens)> {
        let subject = self.tables.first()?;
        let field = |name: &str| self.column("s", 0, name);
        let absent = |name: &str| Some(field(name)?.text("IS NOT NULL"));
        let mut join = Tokens::default();
        let test = match rule.kind {
            RuleKind::NotNull => match rule.fields.as_slice() {
                [name] => {
                    let column = subject.columns.iter().find(|column| column.name == *name)?;
                    let storage = get_member(&column.representation, "storage")?;
                    field(name)?.text(match str_of(get_member(storage, "kind")?)? {
                        "my_date" | "my_datetime" | "my_timestamp" => "<=> NULL",
                        _ => "IS NULL",
                    })
                }
                _ => return None,
            },
            RuleKind::Domain => {
                let [name] = rule.fields.as_slice() else {
                    return None;
                };
                let column = subject.columns.iter().find(|column| column.name == *name)?;
                let outside = Outside::of(self.family, &column.representation)?;
                absent(name)?
                    .text("AND (")
                    .then(&outside.over(&field(name)?))
                    .text(")")
            }
            RuleKind::Unique => {
                let present: Vec<_> = (rule.fields.iter())
                    .map(|name| absent(name))
                    .collect::<Option<_>>()?;
                let keys: Vec<_> = (rule.fields.iter())
                    .map(|name| self.key("s", 0, name))
                    .collect::<Option<_>>()?;
                let groups = Tokens::of("FROM")
                    .then(&self.relation("s", 0)?)
                    .text("WHERE")
                    .then(&Tokens::join(&present, "AND"))
                    .text("GROUP BY")
                    .then(&Tokens::join(&keys, ","))
                    .text("HAVING COUNT(*) > 1");
                let mut outputs = Tokens::default();
                for (key, name) in keys.iter().zip(&rule.fields) {
                    // PostgreSQL and SQLite group the two zeros and show the one they met.
                    let shown = match (self.family, self.domain(0, name)?) {
                        ("postgres", "finite_float") => key.clone().text("+ 0e0"),
                        ("sqlite", "finite_float") => one_zero(key),
                        _ if self.stored(0, name)? == "pg_char" => Tokens::of("ANY_VALUE(")
                            .then(&self.value("s", 0, name)?)
                            .text(")"),
                        _ => key.clone(),
                    };
                    outputs = outputs.then(&shown).text("AS").name(name).text(",");
                }
                let select = match self.family {
                    "mysql" => "SELECT SQL_BIG_RESULT",
                    _ => "SELECT",
                };
                return Some((
                    Tokens::of("SELECT COUNT(*) AS")
                        .name("violations")
                        .text("FROM (")
                        .text(select)
                        .text("1 AS")
                        .name("one")
                        .then(&groups)
                        .text(") AS")
                        .name("d"),
                    Tokens::of(select)
                        .then(&outputs)
                        .text("COUNT(*) AS")
                        .name(&rows_output(&rule.fields))
                        .then(&groups),
                ));
            }
            RuleKind::Check => {
                let coverage = rule.coverage.as_ref()?;
                let parent = self.tables.len() - 1;
                let equal: Vec<_> = (coverage.fields.iter())
                    .map(|(child, name)| self.equal((parent, name), child))
                    .collect::<Option<_>>()?;
                let mut tests: Vec<_> = (coverage.guarded.iter())
                    .map(|name| absent(name))
                    .collect::<Option<_>>()?;
                let table = self.relation("q", parent)?;
                let columns: Vec<_> = (coverage.fields.iter())
                    .map(|(_, name)| self.column("q", parent, name))
                    .collect::<Option<_>>()?;
                let joined = coverage.keyed && columns.len() > 1;
                tests.push(if self.family == "sqlite" && joined {
                    // A row of the subject that no row of the parent joins has NULL in its columns.
                    let on: Vec<_> = (equal.iter())
                        .flat_map(|equal| {
                            let bare = equal.own.0.first() != Some(&Token::Sign('+'));
                            let same = equal.of.clone().text(if bare { "= +" } else { "=" });
                            std::iter::once(same.then(&equal.own)).chain(equal.whole.clone())
                        })
                        .collect();
                    join = Tokens::of("LEFT JOIN").then(&table).text("ON");
                    join = join.then(&Tokens::join(&on, "AND"));
                    columns.first()?.clone().text("IS NULL")
                } else if self.family == "sqlite" {
                    // The values of the subject's row stand among those of the parent's columns.
                    let values: Vec<_> = equal.iter().map(|equal| equal.own.clone()).collect();
                    let mut among = Tokens::of("CASE WHEN (")
                        .then(&Tokens::join(&values, ","))
                        .text(") IN (SELECT")
                        .then(&Tokens::join(&columns, ","))
                        .text("FROM")
                        .then(&table)
                        .text(")");
                    for whole in equal.iter().filter_map(|equal| equal.whole.as_ref()) {
                        among = among.text("AND").then(whole);
                    }
                    among.text("THEN 0 ELSE 1 END")
                } else {
                    let equal: Vec<_> = (equal.iter())
                        .map(|equal| equal.of.clone().text("=").then(&equal.own))
                        .collect();
                    Tokens::of("NOT EXISTS (SELECT 1 FROM")
                        .then(&table)
                        .text("WHERE")
                        .then(&Tokens::join(&equal, "AND"))
                        .text(")")
                });
                Tokens::join(&tests, "AND")
            }
            RuleKind::Enum => {
                let [name] = rule.fields.as_slice() else {
                    return None;
                };
                let column = subject.columns.iter().find(|column| column.name == *name)?;
                let Value::Array(labels) =
                    get_member(get_member(&column.representation, "domain")?, "labels")?
                else {
                    return None;
                };
                let labels: Vec<_> = (labels.iter())
                    .map(|label| Some(Tokens(vec![Token::Text(str_of(label)?.to_owned())])))
                    .collect::<Option<_>>()?;
                absent(name)?
                    .text("AND (")
                    .then(&self.key("s", 0, name)?)
                    .text("NOT IN (")
                    .then(&Tokens::join(&labels, ","))
                    .text("))")
            }
            RuleKind::ShapeCheck | RuleKind::TypeEnsure => return None,
        };
        let outputs: Vec<_> = (subject.columns.iter())
            .map(|column| {
                let shown = self.value("s", 0, &column.name)?;
                Some(shown.text("AS").name(&column.name))
            })
            .collect::<Option<_>>()?;
        let tail = Tokens::of("FROM")
            .then(&self.relation("s", 0)?)
            .then(&join)
            .text("WHERE")
            .then(&test);
        Some((
            Tokens::of("SELECT COUNT(*) AS")
                .name("violations")
                .then(&tail),
            Tokens::of("SELECT")
                .then(&Tokens::join(&outputs, ","))
                .then(&tail),
        ))
    }

    fn relation(&self, alias: &str, at: usize) -> Option<Tokens> {
        let table = self.tables.get(at)?;
        Some(
            if self.family == "duckdb" {
                Tokens::of("temp.main.").name(&format!("pietto_arrow_{at}"))
            } else {
                Tokens::default()
                    .name(&table.namespace)
                    .text(".")
                    .name(&table.name)
            }
            .text("AS")
            .name(alias),
        )
    }

    fn column(&self, alias: &str, at: usize, name: &str) -> Option<Tokens> {
        let of = Tokens::default().name(alias).text(".");
        if self.family != "duckdb" {
            let columns = &self.tables.get(at)?.columns;
            let column = columns.iter().find(|column| column.name == name)?;
            let read = of.name(&column.column);
            // The label of an enum, which its server compares with no text.
            let label = |type_name| Tokens::of("CAST(").then(&read).text(type_name).text(")");
            return Some(match self.stored(at, name)? {
                "pg_enum" => label("AS pg_catalog.text"),
                "my_enum" => label("AS CHAR CHARACTER SET utf8mb4"),
                _ => read,
            });
        }
        // The route numbers the fields of all its sources together.
        let mut number = 0;
        for (position, table) in self.tables.iter().enumerate() {
            for column in &table.columns {
                if position == at && column.name == name {
                    return Some(of.name(&format!("c{number}")));
                }
                number += 1;
            }
        }
        None
    }

    /// The column as a statement shows it, or compares it with a column of another storage: a
    /// `char(n)` of PostgreSQL without the spaces that fill it.
    fn value(&self, alias: &str, at: usize, name: &str) -> Option<Tokens> {
        let column = self.column(alias, at, name)?;
        Some(match self.stored(at, name)? {
            "pg_char" => (Tokens::of("CAST(").then(&column)).text("AS pg_catalog.text)"),
            _ => column,
        })
    }

    /// The kind of the values that a column admits.
    fn domain(&self, at: usize, name: &str) -> Option<&str> {
        let columns = &self.tables.get(at)?.columns;
        let known = columns.iter().find(|column| column.name == name)?;
        str_of(get_member(
            get_member(&known.representation, "domain")?,
            "kind",
        )?)
    }

    /// The equality of a field of the last table and one of the first. MySQL compares two DECIMAL
    /// columns as a third type, which has to hold each value of both. A SQLite file keeps one
    /// number, or one `Instant`, as one value only in one storage at one scale; a column of another is
    /// read as what the last table keeps for its value.
    fn equal(&self, (parent, name): (usize, &str), child: &str) -> Option<Equal> {
        let (of, own) = (self.key("q", parent, name)?, self.key("s", 0, child)?);
        let mut whole = None;
        let digits = |at, name| self.digits(at, name);
        let padded = |at, name| self.stored(at, name) == Some("pg_char");
        let [of, own] = match (digits(parent, name), digits(0, child)) {
            (Some(left), Some(right)) if self.family == "mysql" => {
                let casts = quiet_casts(&[left, right].map(|held| Operand::Decimal(Some(held))))?;
                let mut sides = [of, own];
                for (side, cast) in sides.iter_mut().zip(casts) {
                    if let Some((precision, scale)) = cast {
                        let end = format!("AS DECIMAL({precision}, {scale}))");
                        *side = Tokens::of("CAST(").then(side).text(&end);
                    }
                }
                sides
            }
            _ if self.family == "mysql" && self.places(parent, name) != self.places(0, child) => {
                // A Date has no places, and a DATETIME of any holds it.
                match self.places(parent, name).and(self.places(0, child)) {
                    Some(_) => [of, own]
                        .map(|side| Tokens::of("CAST(").then(&side).text("AS DATETIME(6))")),
                    None => [of, own],
                }
            }
            _ if padded(parent, name) != padded(0, child) => {
                [self.value("q", parent, name)?, self.value("s", 0, child)?]
                    .map(|side| side.text("COLLATE").name("C"))
            }
            _ if self.family == "sqlite"
                && self.domain(parent, name)? == "instant"
                && self.stored(parent, name) != self.stored(0, child) =>
            {
                let micros = self.stored(0, child)? == "sqlite_instant_integer_us";
                let held = if micros {
                    TEXT_OF_MICROS
                } else {
                    MICROS_OF_TEXT
                };
                let own = self.column("s", 0, child)?;
                [of, Outside(vec![held.to_owned()]).over(&own)]
            }
            _ if self.family == "sqlite" && self.domain(parent, name)? == "decimal" => {
                let (left, right) = (self.kept(parent, name)?, self.kept(0, child)?);
                // One text of a number is one value, of whatever collation the columns are.
                let text = left.0 == "sqlite_decimal_text";
                let value = match left == right {
                    true if text => "? COLLATE BINARY".to_owned(),
                    true => "?".to_owned(),
                    false => {
                        let (value, test) = moved(right, left)?;
                        whole = test.map(|test| Outside(vec![test]).over(&own));
                        match text {
                            true => format!("({value}) COLLATE BINARY"),
                            false => value,
                        }
                    }
                };
                [of, Outside(vec![value]).over(&own)]
            }
            _ if matches!(
                self.stored(0, child),
                Some("sqlite_date_text" | "sqlite_timestamp_text_us" | "sqlite_instant_text_us")
            ) =>
            {
                [of, Tokens::of("+").then(&own)]
            }
            _ => [of, own],
        };
        Some(Equal { of, own, whole })
    }

    /// The storage and the scale of a `Decimal` column of a SQLite file.
    fn kept(&self, at: usize, name: &str) -> Option<(&str, u32)> {
        let columns = &self.tables.get(at)?.columns;
        let known = columns.iter().find(|column| column.name == name)?;
        let storage = get_member(&known.representation, "storage")?;
        let domain = get_member(&known.representation, "domain")?;
        let scale = number(domain, "scale")?.try_into().ok()?;
        Some((str_of(get_member(storage, "kind")?)?, scale))
    }

    /// The digits and the places of a DECIMAL column.
    fn digits(&self, at: usize, name: &str) -> Option<(i64, i64)> {
        let columns = &self.tables.get(at)?.columns;
        let known = columns.iter().find(|column| column.name == name)?;
        let storage = get_member(&known.representation, "storage")?;
        let digits = |key| i64::try_from(number(storage, key)?).ok();
        digits("precision").zip(digits("scale"))
    }

    /// The storage kind of a MySQL time and the decimal places of its seconds.
    fn places(&self, at: usize, name: &str) -> Option<(&str, i128)> {
        let columns = &self.tables.get(at)?.columns;
        let known = columns.iter().find(|column| column.name == name)?;
        let storage = get_member(&known.representation, "storage")?;
        Some((
            self.stored(at, name)?,
            number(storage, "fractional_seconds")?,
        ))
    }

    /// The storage kind of the column `name`.
    fn stored(&self, at: usize, name: &str) -> Option<&str> {
        let columns = &self.tables.get(at)?.columns;
        let known = columns.iter().find(|column| column.name == name)?;
        str_of(get_member(
            get_member(&known.representation, "storage")?,
            "kind",
        )?)
    }

    /// The column as a key: values of equal code points, or equal numbers, are one key.
    fn key(&self, alias: &str, at: usize, name: &str) -> Option<Tokens> {
        let column = self.column(alias, at, name)?;
        let text = match (self.family, self.domain(at, name)?) {
            (_, "json") => return None,
            ("postgres", "text" | "enum") => column.text("COLLATE").name("C"),
            ("mysql", "text" | "enum") => column.text("COLLATE utf8mb4_0900_bin"),
            ("sqlite", "text" | "date" | "timestamp") => column.text("COLLATE BINARY"),
            ("sqlite", "instant") if self.stored(at, name)? == "sqlite_instant_text_us" => {
                column.text("COLLATE BINARY")
            }
            ("mysql", "finite_float") => one_zero(&column),
            ("duckdb", "finite_float") => column.text("+ 0e0"),
            _ => column,
        };
        Some(text)
    }
}

/// A field of the parent and the value of the child's field that equals it.
struct Equal {
    of: Tokens,
    own: Tokens,
    /// The test that the parent's column has each decimal place of the child's.
    whole: Option<Tokens>,
}

/// A Float key with one zero; a column of a SQLite file may hold a text beside its numbers.
fn one_zero(column: &Tokens) -> Tokens {
    let tokens = Tokens::of("CASE WHEN").then(column);
    (tokens.text("= 0 THEN 0e0 ELSE").then(column)).text("END")
}

/// The canonical text of the `Instant` that a column of a SQLite file holds as its microseconds `?`.
const TEXT_OF_MICROS: &str = "(DATETIME((? + 1000000000000000000) / 1000000 - 1000000000000, 'unixepoch') \
                              || '.' || SUBSTR(? + 1000000000000000000, -6)) COLLATE BINARY";
/// The microseconds of the `Instant` that one holds as its canonical text `?`.
const MICROS_OF_TEXT: &str =
    "UNIXEPOCH(SUBSTR(?, 1, 19)) * 1000000 + CAST(SUBSTR(?, 21, 6) AS INTEGER)";

/// The value of a `Decimal` column of the storage `kind` times `one`, 10 to its scale, as SQLite
/// computes it from the stored value `?`.
fn decimal_units(kind: &str, one: i64) -> Option<String> {
    Some(match kind {
        "sqlite_decimal_integer" => "?".to_owned(),
        "sqlite_decimal_real" => format!("CAST(ROUND(? * {one}.0) AS INTEGER)"),
        "sqlite_decimal_text" if one == 1 => "CAST(? AS INTEGER)".to_owned(),
        "sqlite_decimal_text" => "CAST(REPLACE(?, '.', '') AS INTEGER)".to_owned(),
        _ => return None,
    })
}

/// What a `Decimal` column of the storage `kind` keeps for the number of `units`, where `one` is 10
/// to its scale.
fn decimal_stored(kind: &str, units: &str, one: i64) -> Option<String> {
    Some(match kind {
        "sqlite_decimal_integer" => units.to_owned(),
        "sqlite_decimal_real" => format!("CAST({units} AS REAL) / {one}.0"),
        "sqlite_decimal_text" if one == 1 => format!("CAST({units} AS TEXT)"),
        "sqlite_decimal_text" => format!(
            "SUBSTR('-', 1, {units} < 0) || ABS({units} / {one}) || '.' \
             || SUBSTR(ABS({units} % {one}) + {one}, 2)"
        ),
        _ => return None,
    })
}

/// What a column of the storage and scale `to` keeps for the number that one of `from` keeps as `?`,
/// and the test that `to` has each decimal place of it, where it has fewer.
fn moved(
    (from, places): (&str, u32),
    (to, scale): (&str, u32),
) -> Option<(String, Option<String>)> {
    let power = |places| 10_i64.checked_pow(places);
    let units = decimal_units(from, power(places)?)?;
    let (more, fewer) = (scale.checked_sub(places), places.checked_sub(scale));
    let (at, test) = match (more, fewer) {
        (Some(0), _) => (units, None),
        (Some(more), _) => (format!("({units} * {})", power(more)?), None),
        (_, fewer) => {
            let by = power(fewer?)?;
            (
                format!("({units} / {by})"),
                Some(format!("{units} % {by} = 0")),
            )
        }
    };
    Some((decimal_stored(to, &at, power(scale)?)?, test))
}

/// The tests of a value outside a contract domain, joined by OR; `?` stands for the value.
struct Outside(Vec<String>);

impl Outside {
    fn over(&self, value: &Tokens) -> Tokens {
        let tests: Vec<_> = (self.0.iter())
            .map(|test| {
                let mut found = Tokens::default();
                for token in Tokens::of(test).0 {
                    if token == Token::Sign('?') {
                        found = found.then(value);
                    } else {
                        found.0.push(token);
                    }
                }
                found
            })
            .collect();
        Tokens::join(&tests, "OR")
    }

    fn of(family: &str, representation: &Value) -> Option<Self> {
        let storage = get_member(representation, "storage")?;
        let domain = get_member(representation, "domain")?;
        let is_kind = |kind| get_member(storage, "kind").and_then(str_of) == Some(kind);
        let tests: Vec<String> = match str_of(get_member(domain, "kind")?)? {
            "int_range" => {
                let signed = |bits: u32| (-(1_i128 << (bits - 1)), (1_i128 << (bits - 1)) - 1);
                let kind = str_of(get_member(storage, "kind")?)?;
                let (least, most) = match kind {
                    "pg_int2" | "my_smallint" => signed(16),
                    "pg_int4" | "my_int" => signed(32),
                    "my_ubigint" => (0, (1_i128 << 64) - 1),
                    kind => narrow_int(kind).map_or(signed(64), |(_, (least, most))| {
                        (i128::from(least), i128::from(most))
                    }),
                };
                // MySQL reads 24 beside a YEAR as 2024.
                let value = if kind == "my_year" { "CAST(? AS SIGNED)" } else { "?" };
                let (min, max) = (number(domain, "min")?, number(domain, "max")?);
                let below = (min > least).then(|| format!("{value} < {min}"));
                let above = (max < most).then(|| format!("{value} > {max}"));
                below.into_iter().chain(above).collect()
            }
            "bool01" if matches!(family, "mysql" | "sqlite") => vec!["? NOT IN (0, 1)".into()],
            "text" => {
                let most = number(domain, "max_characters")?;
                match family {
                    // No value of the storage has more characters.
                    "postgres" if most >= 1_073_741_823 => return None,
                    "duckdb" if most >= 2_147_483_647 => return None,
                    "duckdb" => vec![format!("LENGTH(?) > {most}")],
                    "sqlite" => vec![
                        format!("LENGTH(?) > {most}"),
                        "INSTR(?, CHAR(0)) > 0".into(),
                    ],
                    _ => vec![format!("CHAR_LENGTH(?) > {most}")],
                }
            }
            "decimal" if family == "postgres" => {
                let (precision, scale) = (number(domain, "precision")?, number(domain, "scale")?);
                let mut most = String::new();
                for place in (0..precision.max(scale + 1)).rev() {
                    most.push(if place < precision { '9' } else { '0' });
                    if place == scale && scale > 0 {
                        most.push('.');
                    }
                }
                vec![
                    format!("? > {most}"),
                    format!("? < -{most}"),
                    format!("? <> ROUND(?, {scale})"),
                ]
            }
            "decimal" if family == "duckdb" => {
                let (precision, scale) = (number(domain, "precision")?, number(domain, "scale")?);
                let past = |sign: char, key: &str| {
                    let bound = str_of(get_member(domain, key)?)?;
                    let value = format!("CAST('{bound}' AS DECIMAL({precision}, {scale}))");
                    Some(format!("? {sign} {value}"))
                };
                let declared = [past('<', "min"), past('>', "max")];
                declared.into_iter().flatten().collect()
            }
            "decimal" if family == "sqlite" => {
                let power = |key| 10_i64.checked_pow(number(domain, key)?.try_into().ok()?);
                let (most, one) = (power("precision")? - 1, power("scale")?);
                let kind = str_of(get_member(storage, "kind")?)?;
                let units = decimal_units(kind, one)?;
                let stored = decimal_stored(kind, &units, one)?;
                let own = match kind {
                    "sqlite_decimal_real" => Some(format!("? IS NOT {stored}")),
                    "sqlite_decimal_text" => Some(format!("? IS NOT ({stored}) COLLATE BINARY")),
                    _ => None,
                };
                // A bound is its digits with the decimal places filled up.
                let scale: usize = number(domain, "scale")?.try_into().ok()?;
                let bound = |key: &str, all: i64| match get_member(domain, key) {
                    None => Some(all),
                    Some(bound) => {
                        let text = str_of(bound)?;
                        let (whole, places) = text.split_once('.').unwrap_or((text, ""));
                        let zeros = "0".repeat(scale.checked_sub(places.len())?);
                        format!("{whole}{places}{zeros}").parse().ok()
                    }
                };
                let ends = [
                    format!("{units} < {}", bound("min", -most)?),
                    format!("{units} > {}", bound("max", most)?),
                ];
                own.into_iter().chain(ends).collect()
            }
            "finite_float" => match family {
                "postgres" => vec![
                    "? IN (CAST('NaN' AS pg_catalog.float8), CAST('Infinity' AS pg_catalog.float8), \
                     CAST('-Infinity' AS pg_catalog.float8))"
                        .into(),
                ],
                "duckdb" => vec!["ISNAN(?)".into(), "ISINF(?)".into()],
                "sqlite" => vec![
                    format!("? > {:e}", f64::MAX),
                    format!("? < {:e}", f64::MIN),
                ],
                _ => return None,
            },
            "date" => match family {
                "mysql" => vec![
                    "? < DATE '1000-01-01'".into(),
                    NO_CALENDAR_DAY.into(),
                ],
                "sqlite" => vec![
                    "? IS NOT DATE(?) COLLATE BINARY".into(),
                    "? < '1000-01-01' COLLATE BINARY".into(),
                ],
                _ => vec![
                    "? < DATE '1000-01-01'".into(),
                    "? > DATE '9999-12-31'".into(),
                ],
            },
            "instant" if matches!(family, "postgres" | "duckdb") => vec![
                "? < TIMESTAMPTZ '1000-01-01 00:00:00+00'".into(),
                "? > TIMESTAMPTZ '9999-12-31 23:59:59.499999+00'".into(),
            ],
            "instant" if is_kind("my_timestamp") => vec![NO_CALENDAR_DAY.into()],
            "instant" if is_kind("sqlite_instant_integer_us") => vec![
                "? < -30610224000000000".into(),
                "? > 253402300799499999".into(),
            ],
            // UTC in the storage of a Timestamp.
            "timestamp" | "instant" => {
                let ends = [
                    "? < TIMESTAMP '1000-01-01 00:00:00'",
                    "? > TIMESTAMP '9999-12-31 23:59:59.499999'",
                ];
                let more: &[&str] = match family {
                    "mysql" => &[NO_CALENDAR_DAY],
                    _ => &[],
                };
                let text = [
                    "SUBSTR(?, 1, 19) IS NOT DATETIME(SUBSTR(?, 1, 19)) COLLATE BINARY",
                    "SUBSTR(?, 12, 2) > '23'",
                    "SUBSTR(?, 20) NOT GLOB '.[0-9][0-9][0-9][0-9][0-9][0-9]'",
                    "INSTR(?, CHAR(0)) > 0",
                    "? < '1000-01-01' COLLATE BINARY",
                    "? > '9999-12-31 23:59:59.499999' COLLATE BINARY",
                ];
                if family == "sqlite" {
                    text.map(str::to_owned).to_vec()
                } else {
                    ends.iter().chain(more).map(|&test| test.to_owned()).collect()
                }
            }
            "uuid" if family == "sqlite" => vec!["LENGTH(?) <> 16".into()],
            "bytes" if family == "sqlite" => Vec::new(),
            _ => return None,
        };
        // Any column of a SQLite table that is not STRICT holds values of each class.
        let class = (family == "sqlite").then_some(match str_of(get_member(storage, "kind")?)? {
            "sqlite_integer" | "sqlite_bool01" => "integer",
            "sqlite_decimal_integer" | "sqlite_instant_integer_us" => "integer",
            "sqlite_real" | "sqlite_decimal_real" => "real",
            "sqlite_blob" | "sqlite_uuid_blob" => "blob",
            _ => "text",
        });
        let class = class.map(|class| format!("TYPEOF(?) <> '{class}'"));
        let tests: Vec<String> = class.into_iter().chain(tests).collect();
        (!tests.is_empty()).then_some(Self(tests))
    }
}
