//! A schema dump (`pg_dump`, `mysqldump`, DuckDB `EXPORT DATABASE`, SQLite `.schema`) or written
//! DDL, read into the facts that the target's snapshot query would report of the same database.
//! Those facts pass the snapshot reader's own rules, so a draft from a dump is the draft from a
//! snapshot but for what the dump does not say, which the review lists.
//!
//! The statements are read here from their tokens, not with sqlparser: sqlparser 0.64 refuses
//! statements that `pg_dump` 18 writes for ordinary tables (`NOT NULL ... NO INHERIT`, virtual
//! generated columns, `ALTER INDEX ... ATTACH PARTITION`) and drops words without an error.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use pietto_emit::_project::project_catalog_storage::{ColumnType, EnumType, enum_labels};
use pyvalue::json::Value;

use crate::draft::{DraftError, Item};
use crate::lex::{Lexer, Statement, Token};
use crate::project::{object, string};
use crate::snapshot::{MAX_BYTES, Relation, RelationKind, Snapshot, assemble};
use crate::types::storages;

/// Schemas of a search path: each name without one is looked up in every one of them.
const MAX_PATH: usize = 16;

/// The most relations one dump may create.
pub(crate) const MAX_RELATIONS: usize = 10_000;
/// The most columns or keys of one relation.
pub(crate) const MAX_MEMBERS: usize = 4_096;
/// The most columns of all relations together.
const MAX_COLUMNS: usize = 500_000;
/// The most keys that partitions take from their partitioned tables.
const MAX_INHERITED: usize = 100_000;
/// How deep partitions nest for a key of the root to be followed; a deeper key stays unproven.
const MAX_PARTITION_DEPTH: usize = 16;
/// The most tables above one that leaves its parent that are looked at.
const MAX_ABOVE: usize = 64;
/// The tables, keys and foreign keys that statements which reach other tables pass over, and the
/// names that PostgreSQL passes over for an index that the text does not name.
const MAX_WORK: usize = 5_000_000;
/// The bits that hold a statement's number on its line, of which `MAX_BYTES` have fewer.
const NTH: u32 = 24;
/// The largest number that a type's parentheses hold (PostgreSQL character varying takes 10485760).
const MAX_LENGTH: i64 = 4_294_967_295;
/// The bytes of PostgreSQL's longest name.
const MOST: usize = 63;
/// The word of a relation whose columns the input does not state.
pub const UNSTATED: &str = "source_column_unrepresentable";

/// The error of a file that is no input of a draft.
#[must_use]
pub fn not_admitted(message: impl Into<String>) -> DraftError {
    DraftError {
        kind: "draft_input_not_admitted",
        message: message.into(),
    }
}

type Read<T> = Result<T, String>;
type Name = (String, String);

#[derive(Debug, Clone)]
struct Field {
    name: String,
    text: String,
    sql_type: ColumnType,
    not_null: bool,
    /// False for `ADD CONSTRAINT ... NOT NULL ... NOT VALID`.
    valid: bool,
    no_inherit: bool,
    /// Its schema, on PostgreSQL, and name.
    collation: Option<(String, String)>,
    generated: bool,
    /// MySQL's `INVISIBLE`.
    invisible: bool,
    /// The line of the statement that says NULL of it, or 0.
    null: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Declared {
    Primary,
    Unique,
    Index,
}

impl Declared {
    /// What PostgreSQL calls the key in its name.
    fn word(self) -> &'static str {
        match self {
            Self::Primary => "pkey",
            Self::Unique => "key",
            Self::Index => "idx",
        }
    }
}

#[derive(Debug, Clone)]
struct Key {
    name: String,
    declared: Declared,
    /// The text gives no name.
    made: bool,
    /// Plain indexes are kept too: SQLite's route refuses a table over some of them, and on the
    /// others their names count for those of the keys.
    unique: bool,
    /// Each part's column, `None` for an expression, and whether it is a prefix.
    parts: Vec<(Option<String>, bool)>,
    /// PostgreSQL's columns that an index only holds.
    include: Vec<String>,
    partial: bool,
    /// PostgreSQL's `NULLS NOT DISTINCT`, `DEFERRABLE` and `INITIALLY DEFERRED`.
    nulls: bool,
    deferred: (bool, bool),
    /// The line of PostgreSQL's `ONLY` on a table with partitions, or 0: the index waits for
    /// each partition's, and the partitions that the table has by then do not take it.
    only: usize,
    /// SQLite's `INTEGER PRIMARY KEY DESC` on the column.
    descending: bool,
    /// The line of the statement that makes it.
    line: usize,
}

/// An index but for its name: unique, partial, `NULLS NOT DISTINCT`, its parts and what it holds.
type Shape<'k> = (bool, bool, bool, &'k [(Option<String>, bool)], &'k [String]);

impl Key {
    fn shape(&self) -> Shape<'_> {
        let parts = (&self.parts[..], &self.include[..]);
        (self.unique, self.partial, self.nulls, parts.0, parts.1)
    }

    /// Whether it is an index over an expression.
    fn expression(&self) -> bool {
        self.declared == Declared::Index && self.parts.iter().any(|(column, _)| column.is_none())
    }

    /// The columns in PostgreSQL's name for the index: those of INCLUDE count too.
    fn columns(&self) -> String {
        joined(
            plain(self)
                .chain(&self.include)
                .filter(|_| self.declared != Declared::Primary),
        )
    }

    /// Whether PostgreSQL can rest a foreign key to these columns on the index.
    fn carries(&self, columns: &BTreeSet<&String>) -> bool {
        self.unique
            && !self.partial
            && self.deferred == (false, false)
            && self.parts.len() == columns.len()
            && plain(self).all(|column| columns.contains(column))
            && plain(self).collect::<BTreeSet<_>>() == *columns
    }

    /// Whether foreign keys can rest on the index, which goes, and whether that is sure. They rest
    /// on the first index that can carry them; `before` and `behind` are the table's others. One
    /// that waits for its partitions (`only`) may carry none.
    fn rested_on(&self, only: usize, before: &[Self], behind: &[Self]) -> Option<bool> {
        let columns = plain(self).collect();
        let others = |keys: &[Self]| keys.iter().any(|k| k.carries(&columns));
        let first = |k: &Self| k.only == 0 && k.carries(&columns);
        (self.carries(&columns) && !before.iter().any(first))
            .then(|| !others(before) && (only == 0 || !others(behind)))
    }
}

#[derive(Debug, Clone)]
struct Foreign {
    name: String,
    columns: Vec<String>,
    to: Name,
    /// The number of `to` in `Reader::numbers`.
    number: usize,
    referenced: Vec<String>,
    valid: bool,
    enforced: bool,
}

#[derive(Debug, Clone)]
struct Table {
    /// As its `CREATE` spells it.
    name: Name,
    kind: RelationKind,
    fields: Vec<Field>,
    /// The place of each field, by its name as the target compares it.
    places: HashMap<String, usize>,
    keys: Vec<Key>,
    foreign: Vec<Foreign>,
    /// The names of both, as the target compares them, each with the number from which `free` goes
    /// on. MySQL's foreign keys have names of their own.
    names: HashMap<String, usize>,
    foreign_names: HashMap<String, usize>,
    /// The tables whose partition or inheritance child it is.
    parents: Vec<Name>,
    /// Why the dump does not state its columns.
    unstated: Option<String>,
    /// The line of the last statement that changes its children in a way that is not read, or 0.
    spread: usize,
    /// Made by an `IF NOT EXISTS`, unless an index has the name, which the text does not decide.
    doubtful: bool,
    strict: bool,
    without_rowid: bool,
    /// MySQL's default character set and collation of the table's columns.
    charset: (Option<String>, Option<String>),
    /// A MySQL engine that keeps no foreign keys.
    foreign_ignored: bool,
}

impl Table {
    /// What a statement that compares the table's keys counts as work.
    fn work(&self) -> usize {
        1 + self.keys.iter().map(|k| 1 + k.parts.len()).sum::<usize>()
    }

    /// The names that its indexes can have in the schema.
    fn indexes(&self) -> impl Iterator<Item = &String> {
        self.keys
            .iter()
            .map(|key| &key.name)
            .chain(self.names.keys())
    }

    /// A statement at the line, if any, changed it through a table above it.
    fn changed(&mut self, line: Option<usize>) {
        if let Some(line) = line {
            let why = changed("ALTER TABLE", &self.name, line);
            self.unstated.get_or_insert(why);
            self.spread = self.spread.max(line);
        }
    }
}

/// Tokens read left to right.
#[derive(Debug, Clone)]
struct Cursor<'t, 'a> {
    tokens: &'t [Token<'a>],
    at: usize,
    folds: bool,
    texts: bool,
}

impl<'t, 'a> Cursor<'t, 'a> {
    fn of(&self, tokens: &'t [Token<'a>]) -> Self {
        Self {
            tokens,
            at: 0,
            ..self.clone()
        }
    }

    fn peek(&self) -> Option<&'t Token<'a>> {
        self.tokens.get(self.at)
    }

    fn is(&self, word: &str) -> bool {
        self.peek().is_some_and(|t| t.is(word))
    }

    fn any(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.is(w))
    }

    /// Past the keywords `words` when they come next.
    fn eat(&mut self, words: &[&str]) -> bool {
        let found = words
            .iter()
            .enumerate()
            .all(|(i, w)| self.tokens.get(self.at + i).is_some_and(|t| t.is(w)));
        if found {
            self.at += words.len();
        }
        found
    }

    fn mark(&mut self, mark: char) -> bool {
        let found = self.peek() == Some(&Token::Mark(mark));
        if found {
            self.at += 1;
        }
        found
    }

    fn name(&mut self) -> Read<String> {
        let name = match self.peek() {
            // PostgreSQL folds an unquoted name's ASCII letters.
            Some(Token::Word(w)) if self.folds => w.to_ascii_lowercase(),
            Some(Token::Word(w)) => (*w).to_owned(),
            Some(Token::Name(n)) => n.to_string(),
            // SQLite reads a string where a name must stand.
            Some(Token::Text(t)) if self.texts => t.replace("''", "'"),
            _ => return Err("a name is missing".to_owned()),
        };
        self.at += 1;
        Ok(name)
    }

    /// A label of an enum. One with an escape is not read.
    fn label(&mut self) -> Option<String> {
        let label = match self.peek()? {
            Token::Text(label) if !label.contains('\\') => label.replace("''", "'"),
            _ => return None,
        };
        self.at += 1;
        Some(label)
    }

    /// `[[database.]schema.]name`.
    fn qualified(&mut self) -> Read<(Option<String>, String)> {
        let mut name = self.name()?;
        let mut namespace = None;
        while self.mark('.') {
            namespace = Some(std::mem::replace(&mut name, self.name()?));
        }
        Ok((namespace, name))
    }

    /// Past one token, or past a whole bracketed group.
    fn skip(&mut self) -> bool {
        let mut depth = 0usize;
        while let Some(token) = self.peek() {
            self.at += 1;
            match token {
                Token::Mark('(' | '[' | '{') => depth += 1,
                Token::Mark(')' | ']' | '}') => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                return true;
            }
        }
        false
    }

    /// The inside of the parentheses that come next, and past them.
    fn group(&mut self) -> Option<Self> {
        let start = self.at;
        if self.peek() != Some(&Token::Mark('(')) || !self.skip() {
            self.at = start;
            return None;
        }
        self.tokens
            .get(start + 1..self.at - 1)
            .map(|inner| self.of(inner))
    }

    /// What is left, split at the commas outside brackets.
    fn items(&self) -> Vec<Self> {
        let mut items = Vec::new();
        let mut cursor = self.clone();
        let mut start = cursor.at;
        while cursor.peek().is_some() {
            if cursor.peek() == Some(&Token::Mark(',')) {
                items.push(self.of(&self.tokens[start..cursor.at]));
                cursor.at += 1;
                start = cursor.at;
            } else {
                cursor.skip();
            }
        }
        items.push(self.of(&self.tokens[start..]));
        items
    }

    /// Past the first `words` outside brackets, when they are there.
    fn seek(&mut self, words: &[&str]) -> bool {
        let mut cursor = self.clone();
        while cursor.peek().is_some() {
            if cursor.eat(words) {
                self.at = cursor.at;
                return true;
            }
            cursor.skip();
        }
        false
    }

    fn has(&self, words: &[&str]) -> bool {
        self.clone().seek(words)
    }

    /// The first of what is left, quoted for an error.
    fn rest(&self) -> String {
        let end = self.tokens.len().min(self.at + 20);
        let rest = Self::spell(&self.tokens[self.at..end], str::to_owned);
        format!("{:?}", rest.chars().take(40).collect::<String>())
    }

    /// The tokens as text: `timestamp(3) without time zone`, `enum('a','b')`, `odd."My type"`.
    fn spell(tokens: &[Token<'_>], case: fn(&str) -> String) -> String {
        let mut text = String::new();
        for token in tokens {
            let glued = text.is_empty()
                || text.ends_with(['(', '.', ',', '[', '-'])
                || matches!(token, Token::Mark('(' | ')' | '.' | ',' | '[' | ']'));
            if !glued {
                text.push(' ');
            }
            match token {
                Token::Word(w) => text.push_str(&case(w)),
                Token::Number(n) => text.push_str(n),
                Token::Name(n) => text.push_str(&format!("\"{}\"", n.replace('"', "\"\""))),
                Token::Text(t) => text.push_str(&format!("'{t}'")),
                Token::Mark(c) => text.push(*c),
            }
        }
        text
    }
}

/// The words of a type before its parentheses, the numbers in them, and the words behind. Of
/// parentheses that hold anything but numbers, the first is `i64::MIN`, which no type takes.
fn type_parts(tokens: &[Token<'_>]) -> (String, Vec<i64>, String) {
    let lower: fn(&str) -> String = str::to_ascii_lowercase;
    let open = tokens
        .iter()
        .position(|t| *t == Token::Mark('('))
        .unwrap_or(tokens.len());
    let close = tokens
        .iter()
        .position(|t| *t == Token::Mark(')'))
        .map_or(tokens.len(), |n| n + 1);
    let inner = tokens
        .get(open + 1..close.saturating_sub(1))
        .unwrap_or_default();
    let mods = match inner {
        [] => Vec::new(),
        _ => inner
            .split(|t| *t == Token::Mark(','))
            .map(|one| match one {
                [Token::Number(n)] => n.parse().ok(),
                [Token::Mark('-'), Token::Number(n)] => n.parse::<i64>().ok().map(|n| -n),
                _ => None,
            })
            .collect::<Option<_>>()
            .unwrap_or_else(|| vec![i64::MIN]),
    };
    let split = |range: Option<&[Token<'_>]>| Cursor::spell(range.unwrap_or_default(), lower);
    (split(tokens.get(..open)), mods, split(tokens.get(close..)))
}

/// A PostgreSQL column type as `format_type` writes it, with the catalog's facts of the types
/// that a storage describes; whether it is a `serial`.
fn postgres_type(tokens: &[Token<'_>]) -> (String, ColumnType, bool) {
    const CATALOG: &[&str] = &[
        "bool",
        "bpchar",
        "bytea",
        "date",
        "float4",
        "float8",
        "int2",
        "int4",
        "int8",
        "json",
        "jsonb",
        "numeric",
        "text",
        "timestamp",
        "timestamptz",
        "uuid",
        "varchar",
    ];
    let tokens = match tokens {
        [schema, Token::Mark('.'), rest @ ..]
            if schema.is("PG_CATALOG") || *schema == Token::Name("pg_catalog".into()) =>
        {
            rest
        }
        _ => tokens,
    };
    // `pg_dump --quote-all-identifiers` quotes the catalog's own names; `"char"` is another type.
    let quoted = match tokens {
        [Token::Name(name), rest @ ..] => CATALOG
            .iter()
            .find(|known| **known == name.as_ref())
            .map(|known| [&[Token::Word(known)], rest].concat()),
        _ => None,
    };
    let tokens = quoted.as_deref().unwrap_or(tokens);
    let (head, mods, tail) = type_parts(tokens);
    let mut serial = false;
    let known = match (head.as_str(), &mods[..], tail.as_str()) {
        ("smallserial" | "serial2", [], "") => {
            serial = true;
            Some(("smallint".to_owned(), 21, -1))
        }
        ("serial" | "serial4", [], "") => {
            serial = true;
            Some(("integer".to_owned(), 23, -1))
        }
        ("bigserial" | "serial8", [], "") => {
            serial = true;
            Some(("bigint".to_owned(), 20, -1))
        }
        ("smallint" | "int2", [], "") => Some(("smallint".to_owned(), 21, -1)),
        ("integer" | "int" | "int4", [], "") => Some(("integer".to_owned(), 23, -1)),
        ("bigint" | "int8", [], "") => Some(("bigint".to_owned(), 20, -1)),
        ("boolean" | "bool", [], "") => Some(("boolean".to_owned(), 16, -1)),
        ("text", [], "") => Some(("text".to_owned(), 25, -1)),
        ("double precision" | "float8" | "float", [], "") | ("float", [25..=53], "") => {
            Some(("double precision".to_owned(), 701, -1))
        }
        ("real" | "float4", [], "") | ("float", [1..=24], "") => Some(("real".to_owned(), 700, -1)),
        ("numeric" | "decimal" | "dec", [], "") if tokens.len() == 1 => {
            Some(("numeric".to_owned(), 1700, -1))
        }
        ("numeric" | "decimal" | "dec", [p @ 1..=1000], "") => {
            Some((format!("numeric({p},0)"), 1700, (p << 16) + 4))
        }
        ("numeric" | "decimal" | "dec", [p @ 1..=1000, s @ -1000..=1000], "") => {
            // PostgreSQL packs the signed scale into the low 11 bits.
            let packed = (p << 16) | (s & 0x7ff);
            Some((format!("numeric({p},{s})"), 1700, packed + 4))
        }
        ("date", [], "") => Some(("date".to_owned(), 1082, -1)),
        ("timestamp", [], "" | "without time zone") | ("timestamp without time zone", [], "") => {
            Some(("timestamp without time zone".to_owned(), 1114, -1))
        }
        ("timestamp", [p @ 0..=6], "" | "without time zone") => {
            Some((format!("timestamp({p}) without time zone"), 1114, *p))
        }
        ("timestamp", [], "with time zone")
        | ("timestamptz" | "timestamp with time zone", [], "") => {
            Some(("timestamp with time zone".to_owned(), 1184, -1))
        }
        ("timestamp", [p @ 0..=6], "with time zone") | ("timestamptz", [p @ 0..=6], "") => {
            Some((format!("timestamp({p}) with time zone"), 1184, *p))
        }
        ("uuid", [], "") => Some(("uuid".to_owned(), 2950, -1)),
        ("bytea", [], "") => Some(("bytea".to_owned(), 17, -1)),
        ("json", [], "") => Some(("json".to_owned(), 114, -1)),
        ("jsonb", [], "") => Some(("jsonb".to_owned(), 3802, -1)),
        ("character varying" | "varchar" | "char varying", [], "") => {
            Some(("character varying".to_owned(), 1043, -1))
        }
        ("character varying" | "varchar" | "char varying", [n @ 1..=MAX_LENGTH], "") => {
            Some((format!("character varying({n})"), 1043, n + 4))
        }
        ("character" | "char", [], "") => Some(("character(1)".to_owned(), 1042, 5)),
        ("character" | "char" | "bpchar", [n @ 1..=MAX_LENGTH], "") => {
            Some((format!("character({n})"), 1042, n + 4))
        }
        _ => None,
    };
    let postgres = |oid, typmod, namespace: &str| ColumnType::Postgres {
        oid,
        typmod,
        namespace: namespace.to_owned(),
        enumeration: None,
    };
    match known {
        Some((text, oid, typmod)) => (text, postgres(oid, typmod, "pg_catalog"), serial),
        // An enum, domain, array, extension or other type: no storage describes it.
        None => {
            let text = Cursor::spell(tokens, str::to_ascii_lowercase);
            (text, postgres(0, -1, ""), false)
        }
    }
}

/// A MySQL column type as `information_schema.COLUMNS` reports it.
fn mysql_type(
    tokens: &[Token<'_>],
    charset: Option<&str>,
    real: Option<bool>,
) -> (String, ColumnType) {
    let (mut head, mods, tail) = type_parts(tokens);
    // `int unsigned`: without parentheses the attributes follow the name.
    let (mut unsigned, mut zerofill) = (false, false);
    let mut words: Vec<&str> = tail.split(' ').filter(|w| !w.is_empty()).collect();
    let all = head.clone();
    let mut names: Vec<&str> = all.split(' ').collect();
    for list in [&mut words, &mut names] {
        list.retain(|w| match *w {
            "unsigned" => {
                unsigned = true;
                false
            }
            "zerofill" => {
                (unsigned, zerofill) = (true, true);
                false
            }
            "signed" => false,
            _ => true,
        });
    }
    if !words.is_empty() {
        names.clear();
    }
    head = names.join(" ");
    let unread = head == "real" && real.is_none();
    if head == "real" && real == Some(true) {
        "float".clone_into(&mut head);
    }
    let attributes = match (unsigned, zerofill) {
        (_, true) => " unsigned zerofill",
        (true, _) => " unsigned",
        _ => "",
    };
    // (DATA_TYPE, what its parentheses hold, characters or bytes, precision, scale)
    type Facts = (&'static str, String, Option<i64>, Option<i64>, Option<i64>);
    // A display width, as in `int(11)`, changes nothing that the column stores, and the catalog
    // keeps it for ZEROFILL.
    let width = match &mods[..] {
        [n] if zerofill => format!("({n})"),
        _ => String::new(),
    };
    let whole = |name, precision| -> Option<Facts> {
        Some((name, width.clone(), None, Some(precision), Some(0)))
    };
    let sized =
        |name, size: i64| -> Option<Facts> { Some((name, String::new(), Some(size), None, None)) };
    let counted =
        |name, n: i64| -> Option<Facts> { Some((name, format!("({n})"), Some(n), None, None)) };
    let timed = |name, n: i64| -> Option<Facts> {
        let text = if n == 0 {
            String::new()
        } else {
            format!("({n})")
        };
        Some((name, text, None, None, None))
    };
    let known = match (head.as_str(), &mods[..]) {
        ("bool" | "boolean", []) => Some(("tinyint", "(1)".to_owned(), None, Some(3), Some(0))),
        ("tinyint" | "int1", [1]) if !unsigned => {
            Some(("tinyint", "(1)".to_owned(), None, Some(3), Some(0)))
        }
        (_, [n, ..]) if *n < 0 => None,
        ("tinyint" | "int1", [] | [..=255]) => whole("tinyint", 3),
        ("smallint" | "int2", [] | [..=255]) => whole("smallint", 5),
        ("mediumint" | "int3" | "middleint", [] | [..=255]) => whole("mediumint", 7),
        ("int" | "integer" | "int4", [] | [..=255]) => whole("int", 10),
        ("bigint" | "int8", [] | [..=255]) => whole("bigint", if unsigned { 20 } else { 19 }),
        // MySQL keeps at most 30 places.
        ("decimal" | "dec" | "numeric" | "fixed", [] | [_] | [_, ..=30]) => {
            let p = mods.first().copied().filter(|p| *p != 0).unwrap_or(10);
            let s = mods.get(1).copied().unwrap_or(0);
            Some(("decimal", format!("({p},{s})"), None, Some(p), Some(s)))
        }
        ("double" | "double precision" | "real" | "float8", []) if !unread => {
            Some(("double", String::new(), None, Some(22), None))
        }
        ("double" | "double precision" | "real" | "float8", [p @ 1..=255, s @ ..=30])
            if !unread && s <= p =>
        {
            Some(("double", format!("({p},{s})"), None, Some(*p), Some(*s)))
        }
        ("float", [25..=53]) => Some(("double", String::new(), None, Some(22), None)),
        ("float", [] | [_]) => Some(("float", String::new(), None, Some(12), None)),
        ("varchar" | "character varying" | "char varying" | "varcharacter", [n]) => {
            counted("varchar", *n)
        }
        ("char" | "character", []) => counted("char", 1),
        ("char" | "character", [n]) => counted("char", *n),
        ("tinytext", []) => sized("tinytext", 255),
        ("text", []) => sized("text", 65_535),
        // The smallest of the four that holds so many characters, of up to 4 bytes here.
        ("text", [n @ ..=4_294_967_295]) if charset == Some("utf8mb4") => match n * 4 {
            ..=255 => sized("tinytext", 255),
            256..=65_535 => sized("text", 65_535),
            65_536..=16_777_215 => sized("mediumtext", 16_777_215),
            _ => sized("longtext", 4_294_967_295),
        },
        ("text", [n @ ..=4_294_967_295]) if charset.is_none() => {
            Some(("text", format!("({n})"), None, None, None))
        }
        ("mediumtext" | "long" | "long varchar", []) => sized("mediumtext", 16_777_215),
        ("longtext", []) => sized("longtext", 4_294_967_295),
        ("binary", []) => counted("binary", 1),
        ("binary", [n]) => counted("binary", *n),
        ("varbinary", [n]) => counted("varbinary", *n),
        ("tinyblob", []) => sized("tinyblob", 255),
        ("blob", [] | [..=4_294_967_295]) => sized("blob", 65_535),
        ("mediumblob" | "long varbinary", []) => sized("mediumblob", 16_777_215),
        ("longblob", []) => sized("longblob", 4_294_967_295),
        ("datetime", []) => timed("datetime", 0),
        ("datetime", [n]) => timed("datetime", *n),
        ("timestamp", []) => timed("timestamp", 0),
        ("timestamp", [n]) => timed("timestamp", *n),
        ("time", []) => timed("time", 0),
        ("time", [n]) => timed("time", *n),
        ("date", []) => Some(("date", String::new(), None, None, None)),
        ("year", [] | [4]) => Some(("year", String::new(), None, None, None)),
        ("json", []) => Some(("json", String::new(), None, None, None)),
        _ => None,
    };
    let mysql = |data_type: &str, column_type: String, facts: Facts| ColumnType::Mysql {
        character_set: matches!(
            data_type,
            "varchar" | "char" | "tinytext" | "text" | "mediumtext" | "longtext" | "enum"
        )
        .then(|| charset.map(str::to_owned))
        .flatten(),
        enum_comparison: pietto_emit::_project::project_mysql_enum::Comparison::Unproved,
        data_type: data_type.to_owned(),
        column_type,
        max_characters: facts.2,
        precision: facts.3,
        scale: facts.4,
    };
    match known {
        Some(facts) => {
            let mut text = format!("{}{}{attributes}", facts.0, facts.1);
            // Without its character set no storage describes the column; the note says why.
            let characters = matches!(facts.0, "varchar" | "char") || facts.0.ends_with("text");
            if characters && charset.is_none() {
                text.push_str(" without a stated character set");
            }
            let sql_type = mysql(facts.0, text.clone(), facts);
            (text, sql_type)
        }
        None => {
            let mut text = Cursor::spell(tokens, str::to_ascii_lowercase);
            if unread {
                text.push_str(" under a sql_mode that is not read");
            }
            let named = |name: &str| {
                let none = ("", String::new(), None, None, None);
                mysql(name, text.clone(), none)
            };
            let mut sql_type = named(text.split(['(', ' ']).next().unwrap_or_default());
            // `int identity` is no `int`.
            if !storages(&sql_type).is_empty() && enum_labels(&sql_type).is_none() {
                sql_type = named(&text);
            }
            (text.clone(), sql_type)
        }
    }
}

/// A DuckDB column type as `duckdb_columns()` reports it.
fn duckdb_type(tokens: &[Token<'_>]) -> (String, ColumnType) {
    let (head, mods, tail) = type_parts(tokens);
    // DuckDB folds a quoted type name too. A quoted phrase is still just one name.
    let word = match tokens {
        [Token::Name(name)] | [Token::Name(name), Token::Mark('('), ..]
            if name.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            name.as_ref()
        }
        _ => head.as_str(),
    };
    let upper = word.to_ascii_uppercase();
    let (name, precision, scale) = match (upper.as_str(), &mods[..], tail.as_str()) {
        ("BIGINT" | "INT8" | "LONG" | "INT64", [], "") => ("BIGINT", Some(64), Some(0)),
        ("INTEGER" | "INT" | "INT4" | "SIGNED" | "INT32", [], "") => ("INTEGER", Some(32), Some(0)),
        ("UUID", [], "") => ("UUID", None, None),
        ("BOOLEAN" | "BOOL" | "LOGICAL", [], "") => ("BOOLEAN", None, None),
        (
            "VARCHAR" | "TEXT" | "STRING" | "CHAR" | "BPCHAR" | "NVARCHAR",
            [] | [0..=MAX_LENGTH],
            "",
        ) => ("VARCHAR", None, None),
        ("DOUBLE" | "FLOAT8" | "DOUBLE PRECISION", [], "") => ("DOUBLE", Some(53), Some(0)),
        ("DATE", [], "") => ("DATE", None, None),
        ("TIMESTAMP" | "DATETIME" | "TIMESTAMP WITHOUT TIME ZONE", [] | [6], "") => {
            ("TIMESTAMP", None, None)
        }
        ("TIMESTAMPTZ" | "TIMESTAMP WITH TIME ZONE", [], "") => {
            ("TIMESTAMP WITH TIME ZONE", None, None)
        }
        ("BLOB" | "BYTEA" | "BINARY" | "VARBINARY", [], "") => ("BLOB", None, None),
        ("JSON", [], "") => ("JSON", None, None),
        ("DECIMAL" | "NUMERIC" | "DEC", [], "") => ("DECIMAL", Some(18), Some(3)),
        ("DECIMAL" | "NUMERIC" | "DEC", [p @ 0..=38], "") => ("DECIMAL", Some(*p), Some(0)),
        ("DECIMAL" | "NUMERIC" | "DEC", [p @ 0..=38, s @ 0..=38], "") => {
            ("DECIMAL", Some(*p), Some(*s))
        }
        _ => ("", None, None),
    };
    let text = match (name, precision, scale) {
        // DuckDB writes a space behind each comma but the one between two numbers.
        ("", ..) => {
            let mut text = String::new();
            for part in tokens.split(|t| *t == Token::Mark(',')) {
                if !text.is_empty() {
                    text.push(',');
                    if !matches!(part, [Token::Number(_), ..]) {
                        text.push(' ');
                    }
                }
                text.push_str(&Cursor::spell(part, str::to_owned));
            }
            text
        }
        ("DECIMAL", Some(p), Some(s)) => format!("DECIMAL({p},{s})"),
        _ => name.to_owned(),
    };
    let sql_type = ColumnType::Duckdb {
        name: text.clone(),
        precision,
        scale,
    };
    (text, sql_type)
}

/// The facts of a type that a catalog names in text, such as dbt's.
#[must_use]
pub fn named_type(dialect: &str, text: &str) -> (String, ColumnType) {
    let tokens = match Lexer::new(text, dialect).statement() {
        Ok(Some(statement)) => statement.tokens,
        _ => Vec::new(),
    };
    match dialect {
        "postgres" => {
            let (text, sql_type, _) = postgres_type(&tokens);
            (text, sql_type)
        }
        "mysql" => mysql_type(&tokens, None, Some(false)),
        "duckdb" => duckdb_type(&tokens),
        _ => (
            text.to_owned(),
            ColumnType::Sqlite {
                declared: text.to_owned(),
            },
        ),
    }
}

/// What an `ALTER TABLE` action says.
enum Action {
    Read,
    /// It changes no fact of the draft.
    Idle,
    Unknown,
    /// Not read either, and it changes the table's partitions and inheritance children too.
    Below,
}

struct Reader<'a> {
    dialect: &'a str,
    /// The schemas, or MySQL's database, where a name without one is looked up, first the one
    /// where it is created.
    path: Vec<String>,
    /// By the name as the target compares it.
    tables: BTreeMap<Name, Table>,
    /// The labels of PostgreSQL's enum types, in the order in which the server sorts them.
    enums: HashMap<Name, Vec<String>>,
    /// The temporary tables, views and indexes, whose names hide the others (`hidden`), each index
    /// with its table.
    temporary: HashMap<Name, Option<Name>>,
    /// The table of each index that has a name in its schema: those of `CREATE INDEX` and
    /// PostgreSQL's constraints. One whose table is not known has itself.
    indexes: HashMap<Name, Name>,
    /// The number from which PostgreSQL's search for a free index name goes on, by the name without
    /// one, until a name is free again.
    next: HashMap<Name, usize>,
    /// Each table's partitions and inheritance children, with the lines that make them so.
    children: HashMap<Name, BTreeMap<Name, usize>>,
    /// The columns of all tables.
    columns: usize,
    /// The indexes that `ALTER INDEX parent ATTACH PARTITION child` attaches to each index.
    attached: BTreeMap<Name, BTreeSet<Name>>,
    /// The number that foreign keys hold of each table that they name: a rename takes it along.
    numbers: HashMap<Name, usize>,
    /// For each number itself, or the larger one of a table that took the name.
    joined: Vec<usize>,
    /// How many tables, keys and foreign keys `MAX_WORK` counts.
    work: usize,
    /// The line of the statement that is read and, in the last `NTH` bits, its number there: later
    /// statements have larger ones. The other lines here are of this kind.
    line: usize,
    /// MySQL's `REAL_AS_FLOAT`, or `None` under a mode that is not read.
    real_as_float: Option<bool>,
    /// SQLite's `legacy_alter_table` and `foreign_keys`, and whether a transaction is open, which
    /// keeps the second as it is.
    legacy: bool,
    foreign_keys: bool,
    transaction: bool,
    /// Each kind of statement that is not read, how often it comes and its first lines.
    unread: BTreeMap<String, (usize, Vec<usize>)>,
}

/// Read a schema dump of `dialect`.
///
/// # Errors
/// `draft_input_not_admitted` when the file is no text of the dialect, a `CREATE TABLE` in it is
/// not read, or it creates no relation; `snapshot_limit_exceeded` for a file over the limit.
pub fn read_dump(data: &[u8], dialect: &str) -> Result<Snapshot, DraftError> {
    if data.len() > MAX_BYTES {
        return Err(DraftError {
            kind: "snapshot_limit_exceeded",
            message: format!(
                "The schema dump exceeds {MAX_BYTES} bytes; write it without its data \
                 (pg_dump --schema-only, mysqldump --no-data, sqlite3 FILE .schema)."
            ),
        });
    }
    let text = std::str::from_utf8(data)
        .map_err(|_| not_admitted("The schema dump is not UTF-8 text."))?;
    let mut reader = Reader {
        dialect,
        path: first_path(dialect),
        tables: BTreeMap::new(),
        enums: HashMap::new(),
        temporary: HashMap::new(),
        indexes: HashMap::new(),
        next: HashMap::new(),
        children: HashMap::new(),
        columns: 0,
        attached: BTreeMap::new(),
        numbers: HashMap::new(),
        joined: Vec::new(),
        work: 0,
        line: 0,
        real_as_float: Some(false),
        legacy: false,
        foreign_keys: false,
        transaction: false,
        unread: BTreeMap::new(),
    };
    let mut lexer = Lexer::new(text.trim_start_matches('\u{feff}'), dialect);
    let mut saved = HashMap::new();
    let refused = |line: usize, what: &str| {
        not_admitted(format!(
            "The schema dump is not read at line {line}: {what}."
        ))
    };
    loop {
        let connected = lexer.connected;
        let statement = match lexer.statement() {
            Ok(Some(statement)) => statement,
            Ok(None) => break,
            Err(error) => return Err(refused(error.line, error.what)),
        };
        if lexer.connected != connected && !reader.tables.is_empty() {
            return Err(refused(
                statement.line,
                "\\connect names a second database; dump each into its own file",
            ));
        }
        let real = &mut reader.real_as_float;
        settings(&statement, dialect, &mut lexer, real, &mut saved);
        reader
            .statement(&statement)
            .map_err(|what| refused(statement.line, &what))?;
        if reader.tables.len() > MAX_RELATIONS || reader.columns > MAX_COLUMNS {
            return Err(refused(
                statement.line,
                &format!("it creates more than {MAX_RELATIONS} relations or {MAX_COLUMNS} columns"),
            ));
        }
        reader
            .worked()
            .map_err(|what| refused(statement.line, &what))?;
    }
    if reader.tables.is_empty() {
        return Err(not_admitted(format!(
            "The file is no input of a draft: it is no catalog snapshot, dbt manifest or catalog, \
             Arrow or Parquet file, and as {dialect} SQL it creates no table or view."
        )));
    }
    reader.finish()
}

/// `Reader::path` before any statement changes it.
fn first_path(dialect: &str) -> Vec<String> {
    match dialect {
        "postgres" => vec!["public".to_owned()],
        "mysql" => Vec::new(),
        _ => vec!["main".to_owned()],
    }
}

/// What a MySQL mode says of the text: backslash escapes, ANSI quotes, and whether REAL is FLOAT,
/// `None` when that is not read.
type Mode = (bool, bool, Option<bool>);

/// The mode that a value of `sql_mode` gives, `present` being the one before it. `saved` holds the
/// modes that the text keeps in user variables, as mysqldump does around each trigger.
fn mode(
    mut value: Cursor<'_, '_>,
    present: Mode,
    saved: &HashMap<String, Mode>,
    depth: usize,
) -> Mode {
    let unread = (true, false, None);
    if depth == 0 {
        return unread;
    }
    let _ = value.eat(&["SELECT"]);
    match &value.tokens[value.at..] {
        [Token::Text(mode) | Token::Word(mode)] => {
            let mode = mode.to_ascii_uppercase();
            let real = |mode: &str| matches!(mode.trim(), "ANSI" | "REAL_AS_FLOAT");
            (
                !mode.contains("NO_BACKSLASH_ESCAPES"),
                mode.contains("ANSI"),
                Some(mode.split(',').any(real)),
            )
        }
        [Token::Number("0")] => (true, false, Some(false)),
        [Token::Mark('@'), Token::Word(variable)] => saved
            .get(&variable.to_ascii_lowercase())
            .copied()
            .unwrap_or(unread),
        [Token::Mark('@'), Token::Mark('@'), scope @ .., last] if last.is("SQL_MODE") => {
            if scope.first().is_some_and(|t| t.is("GLOBAL")) {
                (true, false, Some(false))
            } else {
                present
            }
        }
        [Token::Mark('('), ..] => value
            .group()
            .map_or(unread, |inner| mode(inner, present, saved, depth - 1)),
        [Token::Word(function), Token::Mark('('), ..] => {
            value.at += 1;
            let Some(values) = value.group() else {
                return unread;
            };
            let all =
                values
                    .items()
                    .into_iter()
                    .fold((true, false, Some(false)), |all: Mode, value| {
                        let one = mode(value, present, saved, depth - 1);
                        let real = all.2.zip(one.2).map(|(a, b)| a || b);
                        (all.0 && one.0, all.1 || one.1, real)
                    });
            // Another function may take a mode away that its text names.
            if ["CONCAT", "CONCAT_WS"].contains(&function.to_ascii_uppercase().as_str()) {
                all
            } else {
                (true, false, all.2.filter(|real| !real))
            }
        }
        _ => unread,
    }
}

/// What a `SET` changes of how the text itself is read. `saved` holds MySQL's modes that the text
/// keeps in user variables.
fn settings(
    statement: &Statement<'_>,
    dialect: &str,
    lexer: &mut Lexer<'_>,
    real: &mut Option<bool>,
    saved: &mut HashMap<String, Mode>,
) {
    let Some((first, rest)) = statement.tokens.split_first() else {
        return;
    };
    if !first.is("SET") {
        return;
    }
    if dialect == "postgres" {
        for three in rest.windows(3) {
            if let [name, Token::Mark('=') | Token::Word(_), value] = three
                && name.is("STANDARD_CONFORMING_STRINGS")
            {
                lexer.backslash = value.is("OFF") || *value == Token::Text("off");
            }
        }
    }
    if dialect != "mysql" {
        return;
    }
    let rest = Cursor {
        tokens: rest,
        at: 0,
        folds: false,
        texts: false,
    };
    for one in rest.items() {
        let mut sides = one.tokens.splitn(2, |t| *t == Token::Mark('='));
        let (Some(name), Some(value)) = (sides.next(), sides.next()) else {
            continue;
        };
        let name = name.strip_suffix(&[Token::Mark(':')]).unwrap_or(name);
        let present = (lexer.backslash, lexer.ansi, *real);
        let read = |saved: &HashMap<String, Mode>| mode(rest.of(value), present, saved, 8);
        match name {
            [Token::Mark('@'), Token::Word(variable), ..] => {
                let mode = read(saved);
                saved.insert(variable.to_ascii_lowercase(), mode);
            }
            [scope @ .., last]
                if last.is("SQL_MODE")
                    && !scope.iter().any(|t| t.is("GLOBAL") || t.is("PERSIST")) =>
            {
                (lexer.backslash, lexer.ansi, *real) = read(saved);
            }
            _ => {}
        }
    }
}

impl<'a> Reader<'a> {
    fn cursor<'t, 's>(&self, tokens: &'t [Token<'s>]) -> Cursor<'t, 's> {
        Cursor {
            tokens,
            at: 0,
            folds: self.dialect == "postgres",
            texts: self.dialect == "sqlite",
        }
    }

    fn postgres(&self) -> bool {
        self.dialect == "postgres"
    }

    fn mysql(&self) -> bool {
        self.dialect == "mysql"
    }

    fn sqlite(&self) -> bool {
        self.dialect == "sqlite"
    }

    /// Refuse a text whose statements take too long.
    fn worked(&self) -> Read<()> {
        if self.work > MAX_WORK {
            return Err(format!(
                "its DROP and RENAME statements, those that change a constraint and the indexes \
                 without a name pass over more than {MAX_WORK} tables, keys and names"
            ));
        }
        Ok(())
    }

    /// The name of a relation as written, in its schema or database.
    fn written(&self, c: &mut Cursor<'_, '_>) -> Read<Name> {
        let (namespace, name) = c.qualified()?;
        match namespace.or_else(|| self.path.first().cloned()) {
            Some(namespace) => Ok((namespace, name)),
            None if self.postgres() => Err(format!(
                "{name} has no schema, since search_path is empty; write its schema before it"
            )),
            None => Err(format!(
                "{name} has no database; write `USE database;` above it or dump with `mysqldump \
                 --no-data --databases NAME`"
            )),
        }
    }

    /// A name as the target compares it: DuckDB and SQLite do so without letter case.
    fn fold(&self, name: &Name) -> Name {
        if self.duckdb() || self.sqlite() {
            (name.0.to_ascii_lowercase(), name.1.to_ascii_lowercase())
        } else {
            name.clone()
        }
    }

    /// The name in `temporary` of a temporary relation that this name finds first; no table has
    /// one like it. MySQL finds it with its database before it too.
    fn hidden(&self, namespace: Option<String>, name: String) -> Name {
        let schema = namespace.or_else(|| self.path.first().cloned());
        let schema = schema.filter(|_| self.mysql()).unwrap_or_default();
        self.fold(&(format!("\0{schema}"), name))
    }

    /// A temporary relation gets this name. What a later statement changes is its or, once it is
    /// gone with its transaction or session, that of another table with the name. An index is `on`
    /// a temporary table.
    fn hide(&mut self, hidden: Name, on: Option<Name>) {
        self.work += self.tables.len() + self.indexes.len();
        let schema = hidden.0.strip_prefix('\0').filter(|_| self.mysql());
        let indexes = self.indexes.iter().filter(|_| schema.is_none());
        let indexes = indexes.filter(|(index, _)| index.1 == hidden.1);
        let holders: HashSet<Name> = indexes.map(|(_, on)| on.clone()).collect();
        for (name, table) in &mut self.tables {
            let own = name.1 == hidden.1 && schema.is_none_or(|schema| schema == name.0);
            if own || holders.contains(name) {
                table.unstated.get_or_insert(shared(&table.name));
            }
        }
        self.temporary.insert(hidden, on);
    }

    /// The key in `tables` of the relation whose name comes next.
    fn relation(&self, c: &mut Cursor<'_, '_>) -> Read<Name> {
        let mut own = c.clone();
        let (namespace, name) = own.qualified()?;
        let alone = namespace.is_none();
        // DuckDB finds `main.name` too, but not `database.main.name`.
        let main = self.duckdb()
            && own.at == c.at + 3
            && (namespace.as_ref()).is_some_and(|n| n.eq_ignore_ascii_case("main"));
        if alone || main || self.mysql() {
            let hidden = self.hidden(namespace, name);
            if self.temporary.contains_key(&hidden) {
                *c = own;
                return Ok(hidden);
            }
        }
        let written = self.fold(&self.written(c)?);
        let found = alone.then(|| self.look_up(&written.1, None)).flatten();
        Ok(found.unwrap_or(written))
    }

    /// Whether the schema has a relation of this name. MySQL's indexes are none.
    fn taken(&self, name: &Name) -> bool {
        self.tables.contains_key(name) || (!self.mysql() && self.indexes.contains_key(name))
    }

    /// Whether the schema has a relation of this name, which `IF NOT EXISTS` asks, or `None` where
    /// the text does not decide it: the server named the index, or its table is not followed, so
    /// that the index may be gone.
    fn has(&mut self, name: &Name) -> Option<bool> {
        if self.tables.contains_key(name) {
            return Some(true);
        }
        if !self.taken(name) {
            return (!self.guessed(name)).then_some(false);
        }
        let on = self.indexes.get(name).and_then(|on| self.tables.get(on))?;
        self.work += on.keys.len();
        let made = on.keys.iter().any(|k| k.made && k.name == name.1);
        (on.unstated.is_none() && !made).then_some(true)
    }

    /// Whether PostgreSQL may have given this name to an index that the text does not name: one
    /// over an expression, or a partition's for one of its table's.
    /// shortcut: a name of a renamed table, or one that is cut, is not found; keep the names that
    /// the server may give when a text needs it.
    fn guessed(&mut self, name: &Name) -> bool {
        if !self.postgres() {
            return false;
        }
        // The server reads no more of a name.
        let whole = cut(&name.1, MOST).trim_end_matches(|c: char| c.is_ascii_digit());
        for (at, _) in whole.match_indices('_') {
            let own = &whole[..at];
            let Some(table) = self.tables.get(&(name.0.clone(), own.to_owned())) else {
                continue;
            };
            let may = |key: &Key| {
                if !key.expression() {
                    return named(own, &key.columns(), key.declared.word(), "") == whole;
                }
                // The columns before the expression, its own name, which is not read, and `idx`.
                let mut first = joined(key.parts.iter().map_while(|(column, _)| column.as_ref()));
                if !first.is_empty() {
                    first.push('_');
                }
                let rest = whole[at + 1..].strip_suffix("_idx");
                let rest = rest.and_then(|rest| rest.strip_prefix(&first));
                rest.is_some_and(|rest| !rest.is_empty())
            };
            // Its own indexes over an expression, and all those of the partitioned tables above it.
            let unnamed = |key: &&Key| key.made && key.expression();
            let mut found = table.keys.iter().filter(unnamed).any(may);
            let mut open = vec![table];
            for _ in 0..MAX_ABOVE {
                let Some(table) = open.pop() else { break };
                self.work += table.keys.len();
                let above = table
                    .parents
                    .iter()
                    .filter_map(|name| self.tables.get(name));
                for table in above.filter(|t| t.kind == RelationKind::PartitionedTable) {
                    found |= table.keys.iter().any(may);
                    open.push(table);
                }
            }
            if found {
                return true;
            }
        }
        false
    }

    /// Make room for a table that gets this name, spelled `to`: one that is replaced goes, and one
    /// that the text may not have made.
    fn vacate(&mut self, name: &Name, to: &Name, replace: bool) -> Read<()> {
        match self.tables.get(name) {
            Some(old) if !(replace || old.doubtful) => {
                Err(format!("{}.{} is created twice", to.0, to.1))
            }
            Some(_) => {
                self.remove(name.clone());
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// The table or index of a name without a schema: that of the first schema in the path that
    /// has it, `own` being the table that a statement creates or changes.
    fn look_up(&self, name: &str, own: Option<&Name>) -> Option<Name> {
        self.path.iter().find_map(|schema| {
            let name = self.fold(&(schema.clone(), name.to_owned()));
            (self.taken(&name) || own == Some(&name)).then_some(name)
        })
    }

    /// Whether two names of columns or indexes are one: PostgreSQL alone compares letter case.
    fn same(&self, a: &str, b: &str) -> bool {
        a == b || (!self.postgres() && self.place(a) == self.place(b))
    }

    fn skipped(&mut self, statement: &Statement<'_>, action: Option<&Token<'_>>) {
        const KINDS: &[&str] = &[
            "TEMP",
            "TEMPORARY",
            "VIRTUAL",
            "TABLE",
            "VIEW",
            "INDEX",
            "FUNCTION",
            "PROCEDURE",
            "TRIGGER",
            "EVENT",
            "SEQUENCE",
            "TYPE",
            "DOMAIN",
            "SCHEMA",
            "DATABASE",
            "EXTENSION",
            "POLICY",
            "RULE",
            "ROLE",
            "USER",
            "STATISTICS",
            "AGGREGATE",
            "MACRO",
            "PUBLICATION",
            "SERVER",
        ];
        let plain = |token: &Token<'_>| match token {
            Token::Word(w) if w.len() <= 20 && w.bytes().all(|b| b.is_ascii_alphabetic()) => {
                Some(w.to_ascii_uppercase())
            }
            _ => None,
        };
        let first = statement.tokens.first().and_then(plain);
        let mut label = first.unwrap_or_else(|| "other text".to_owned());
        if matches!(label.as_str(), "CREATE" | "ALTER" | "DROP")
            && let Some(kind) = statement
                .tokens
                .iter()
                .take(16)
                .filter_map(plain)
                .find(|w| KINDS.contains(&w.as_str()))
        {
            label = format!("{label} {kind}");
        }
        if let Some(action) = action.and_then(plain) {
            label = format!("{label} ... {action}");
        }
        if self.unread.len() >= 100 && !self.unread.contains_key(&label) {
            "other text".clone_into(&mut label);
        }
        let (count, lines) = self.unread.entry(label).or_default();
        *count += 1;
        if lines.len() < 5 {
            lines.push(statement.line);
        }
    }

    fn statement(&mut self, statement: &Statement<'_>) -> Read<()> {
        self.line = if self.line >> NTH == statement.line {
            self.line + 1
        } else {
            statement.line << NTH
        };
        let mut c = self.cursor(&statement.tokens);
        let read = if c.eat(&["CREATE"]) {
            self.create(&mut c, statement)?
        } else if c.eat(&["ALTER", "TABLE"]) || c.eat(&["ALTER", "FOREIGN", "TABLE"]) {
            return self.alter(&mut c, statement);
        } else if c.eat(&["ALTER", "INDEX"])
            || c.eat(&["ALTER", "VIEW"])
            || c.eat(&["ALTER", "MATERIALIZED", "VIEW"])
        {
            self.alter_other(&mut c).unwrap_or(false)
        } else if self.postgres() && c.eat(&["ALTER", "SCHEMA"]) {
            self.alter_schema(&mut c)?
        } else if self.postgres() && c.eat(&["ALTER", "TYPE"]) {
            self.alter_enum(&mut c)
        } else if self.mysql() && (c.eat(&["RENAME", "TABLE"]) || c.eat(&["RENAME", "TABLES"])) {
            if statement.cut {
                return Err("RENAME TABLE has too many tokens".to_owned());
            }
            self.rename_tables(&c)?
        } else if c.eat(&["DROP"]) {
            self.dropped(&mut c).unwrap_or(false)
        } else if c.eat(&["USE"]) && !self.postgres() && !self.sqlite() {
            let schema = c.qualified()?.1;
            self.look_in(vec![schema])?;
            true
        } else if c.eat(&["SET"]) {
            self.search_path(&mut c)?;
            true
        } else if self.sqlite() && c.eat(&["PRAGMA"]) {
            self.pragma(&mut c).unwrap_or(false)
        } else if self.sqlite() && c.any(&["BEGIN", "COMMIT", "END", "ROLLBACK"]) {
            self.transaction = c.is("BEGIN") || (self.transaction && c.has(&["TO"]));
            false
        } else if self.postgres() && (c.eat(&["RESET", "SEARCH_PATH"]) || c.eat(&["RESET", "ALL"]))
            || self.duckdb() && (c.eat(&["RESET", "SEARCH_PATH"]) || c.eat(&["RESET", "SCHEMA"]))
        {
            self.path = first_path(self.dialect);
            true
        } else if self.postgres()
            && let Some(tokens) = into(&c)
        {
            self.create(&mut self.cursor(&tokens), statement)?
        } else if self.postgres() && c.eat(&["SELECT"]) {
            // pg_dump: SELECT pg_catalog.set_config('search_path', '', false)
            let _ = c.eat(&["PG_CATALOG"]) && c.mark('.');
            match (c.eat(&["SET_CONFIG"]), c.group().map(|g| g.tokens)) {
                (
                    true,
                    Some(
                        [
                            Token::Text("search_path"),
                            Token::Mark(','),
                            Token::Text(path),
                            ..,
                        ],
                    ),
                ) => {
                    self.look_in(schemas(path))?;
                    true
                }
                _ => false,
            }
        } else {
            false
        };
        if !read {
            self.skipped(statement, None);
        }
        Ok(())
    }

    /// SQLite's `PRAGMA [schema.]name = value` or `name(value)`, of which one or two change what a
    /// rename does. `foreign_keys` alone changes nothing that is read.
    fn pragma(&mut self, c: &mut Cursor<'_, '_>) -> Read<bool> {
        let name = c.qualified()?.1.to_ascii_lowercase();
        let value = if c.mark('=') {
            Some(c.clone())
        } else {
            c.group()
        };
        let Some(value) = value.as_ref().and_then(Cursor::peek) else {
            return Ok(false);
        };
        let on = match value {
            Token::Number(number) => number.bytes().any(|digit| (b'1'..=b'9').contains(&digit)),
            Token::Word(word) | Token::Text(word) => {
                let word = word.to_ascii_lowercase();
                ["on", "yes", "true", "1"].contains(&word.as_str())
            }
            _ => false,
        };
        match name.as_str() {
            "legacy_alter_table" => self.legacy = on,
            "foreign_keys" if !self.transaction => self.foreign_keys = on,
            _ => {}
        }
        Ok(name == "legacy_alter_table")
    }

    /// `SET [SESSION | LOCAL] search_path { TO | = } name, ...` of PostgreSQL and DuckDB, and their
    /// `SET SCHEMA 'name'`, which is DuckDB's `SET schema = name` too.
    fn search_path(&mut self, c: &mut Cursor<'_, '_>) -> Read<()> {
        let _ = c.eat(&["SESSION"]) || c.eat(&["LOCAL"]);
        let path = c.eat(&["SEARCH_PATH"]);
        if !(self.postgres() || self.duckdb()) || !(path || c.eat(&["SCHEMA"])) {
            return Ok(());
        }
        if !(c.eat(&["TO"]) || c.mark('=')) && path {
            return Ok(());
        }
        let mut path = Vec::new();
        for mut item in c.items() {
            match item.peek() {
                Some(word) if word.is("DEFAULT") => path.extend(first_path(self.dialect)),
                Some(Token::Text(list)) => path.extend(schemas(list)),
                Some(Token::Name(list)) => path.extend(schemas(list)),
                _ => path.extend(item.name().ok()),
            }
        }
        self.look_in(path)
    }

    /// Take a new path, whose DuckDB names can be `database.schema` and which has `main` last.
    fn look_in(&mut self, mut path: Vec<String>) -> Read<()> {
        if path.len() > MAX_PATH {
            return Err(format!("search_path has more than {MAX_PATH} schemas"));
        }
        if self.duckdb() {
            for schema in &mut path {
                if let Some((_, own)) = schema.rsplit_once('.') {
                    *schema = own.trim_matches('"').to_owned();
                }
            }
            path.push("main".to_owned());
        }
        self.path = path;
        Ok(())
    }

    /// The enum type of a name, None for another type.
    fn enum_named(&self, c: &mut Cursor<'_, '_>) -> Option<Name> {
        let (schema, name) = c.qualified().ok()?;
        let known = |name: &Name| self.enums.contains_key(name);
        match schema {
            Some(schema) => Some((schema, name)).filter(known),
            None => (self.path.iter())
                .map(|schema| (schema.clone(), name.clone()))
                .find(known),
        }
    }

    /// `CREATE TYPE name AS ENUM ('label', ...)`; None for a type of another kind.
    fn create_enum(&mut self, c: &mut Cursor<'_, '_>) -> Option<()> {
        let name = self.written(c).ok()?;
        let list = c.eat(&["AS", "ENUM"]).then(|| c.group())??;
        let labels = (list.items().iter_mut())
            .map(|item| item.label().filter(|_| item.peek().is_none()))
            .collect::<Option<_>>()?;
        self.enums.insert(name, labels);
        Some(())
    }

    /// `ALTER TYPE` of an enum. After a change that is not read no column has its labels.
    fn alter_enum(&mut self, c: &mut Cursor<'_, '_>) -> bool {
        let Some(name) = self.enum_named(c) else {
            return false;
        };
        if c.eat(&["OWNER", "TO"]) {
            return true;
        }
        let changed = (self.enums.remove(&name)).and_then(|labels| changed_labels(labels, c));
        let read = changed.is_some();
        self.enums.extend(changed.map(|labels| (name, labels)));
        read
    }

    /// Drop a relation with its partitions and inheritance children.
    fn remove(&mut self, name: Name) {
        if self.temporary.remove(&name).is_some() {
            self.work += self.temporary.len();
            // Its indexes go with it.
            self.temporary.retain(|_, on| on.as_ref() != Some(&name));
            return;
        }
        let mut gone = vec![name];
        while let Some(name) = gone.pop() {
            if let Some(table) = self.tables.remove(&name) {
                self.columns -= table.fields.len();
                self.next.clear();
                for parent in &table.parents {
                    self.leave(parent, &name);
                }
                for index in table.indexes() {
                    let index = self.fold(&(name.0.clone(), index.clone()));
                    if self.indexes.get(&index) == Some(&name) {
                        self.indexes.remove(&index);
                    }
                }
                if self.postgres() {
                    self.forget_above(table.parents);
                }
            }
            // PostgreSQL's CASCADE drops the foreign keys to it; elsewhere they keep the name.
            if self.postgres() {
                self.numbers.remove(&name);
            }
            gone.extend(self.children.remove(&name).unwrap_or_default().into_keys());
        }
    }

    /// A partition is dropped, which takes the foreign keys to the partitioned tables above along.
    fn forget_above(&mut self, mut above: Vec<Name>) {
        let mut passed: HashSet<Name> = HashSet::new();
        while self.work <= MAX_WORK
            && let Some(name) = above.pop()
        {
            self.work += 1;
            if let Some(table) = self.tables.get(&name)
                && table.kind == RelationKind::PartitionedTable
                && passed.insert(name.clone())
            {
                above.extend(table.parents.iter().cloned());
                self.numbers.remove(&name);
            }
        }
    }

    fn dropped(&mut self, c: &mut Cursor<'_, '_>) -> Read<bool> {
        let _ = c.eat(&["MATERIALIZED"]) || c.eat(&["FOREIGN"]);
        let temporary = self.mysql() && c.eat(&["TEMPORARY"]);
        if c.eat(&["TABLE"]) || c.eat(&["VIEW"]) {
            let _ = c.eat(&["IF", "EXISTS"]);
            for mut item in c.items() {
                let name = self.relation(&mut item)?;
                if !temporary || self.temporary.contains_key(&name) {
                    self.remove(name);
                }
            }
            return Ok(true);
        }
        if self.postgres() && c.eat(&["TYPE"]) {
            let _ = c.eat(&["IF", "EXISTS"]);
            for mut item in c.items() {
                if let Some(name) = self.enum_named(&mut item) {
                    self.enums.remove(&name);
                }
            }
            return Ok(false);
        }
        if c.eat(&["SCHEMA"]) || (!self.postgres() && c.eat(&["DATABASE"])) {
            let _ = c.eat(&["IF", "EXISTS"]);
            for mut item in c.items() {
                let schema = item.name()?;
                self.enums.retain(|name, _| name.0 != schema);
                for name in self.within(schema) {
                    self.remove(name);
                }
            }
            return Ok(true);
        }
        if c.eat(&["INDEX"]) {
            let _ = c.eat(&["CONCURRENTLY"]);
            let _ = c.eat(&["IF", "EXISTS"]);
            let cascade = self.postgres() && c.has(&["CASCADE"]);
            let (mut found, mut sure) = (false, true);
            for mut item in c.items() {
                let mut index = item.clone();
                let name = item.qualified()?.1;
                let on = if item.eat(&["ON"]) {
                    Some(self.relation(&mut item)?)
                } else {
                    let index = self.relation(&mut index)?;
                    if self.temporary.remove(&index).is_some() {
                        continue;
                    }
                    let on = self.indexes.get(&index).filter(|on| **on != index).cloned();
                    if on.is_none() {
                        self.indexes.remove(&index);
                    }
                    on
                };
                let Some(on) = on else {
                    self.unknown_index(&name, None);
                    continue;
                };
                let Some(mut table) = self.tables.remove(&on) else {
                    continue;
                };
                self.work += table.work();
                // PostgreSQL drops no index of a constraint.
                let at = table.keys.iter().rposition(|k| {
                    self.same(&k.name, &name) && (!self.postgres() || k.declared == Declared::Index)
                });
                // The index that MySQL makes for a foreign key has a name too, which counts for
                // those that it makes after it. Without a primary key the columns stay NOT NULL.
                if self.mysql()
                    && !at.is_some_and(|at| {
                        let key = &table.keys[at];
                        key.declared != Declared::Primary && (!key.made || table.foreign.is_empty())
                    })
                {
                    let why = changed("DROP INDEX", &table.name, self.line);
                    table.unstated.get_or_insert(why);
                    self.tables.insert(on, table);
                    sure = false;
                    continue;
                }
                let key = at.map(|at| (table.keys.remove(at), at));
                let mut resting = HashMap::new();
                if let Some((key, at)) = &key {
                    // The names that are free now start at their first numbers again.
                    table.names.remove(&self.place(&key.name));
                    table.names.values_mut().for_each(|n| *n = 0);
                    self.next.clear();
                    let index = self.fold(&(on.0.clone(), key.name.clone()));
                    self.indexes.remove(&index);
                    let (before, behind) = table.keys.split_at(*at);
                    if let Some(number) = self.numbers.get(&on)
                        && let Some(sure) = key.rested_on(key.only, before, behind)
                    {
                        resting.insert(*number, sure);
                    }
                    if table.kind == RelationKind::PartitionedTable {
                        self.drop_below(&on, &table, key, *at, &mut resting);
                    }
                    found = true;
                }
                self.tables.insert(on.clone(), table);
                if key.as_ref().is_some_and(|(key, _)| key.made) {
                    self.unknown_index(&name, Some(&on));
                }
                if let Some((key, _)) = key.filter(|_| cascade) {
                    sure &= self.drop_foreign(&resting, &key);
                }
            }
            return Ok(found && sure);
        }
        Ok(false)
    }

    /// PostgreSQL drops or renames an index by a name that the server gave to one of `on`, or that
    /// no index here has. The server takes the first number that no relation of the schema has,
    /// those that are not read included: so it may be any whose name differs in the number. The
    /// name of an index over an expression is not read, but for the table's before it.
    fn unknown_index(&mut self, name: &str, on: Option<&Name>) {
        if !self.postgres() {
            return;
        }
        let base = |name: &str| {
            name.trim_end_matches(|c: char| c.is_ascii_digit())
                .to_owned()
        };
        let (whole, full, name) = (name.len() < MOST, name, base(name));
        let mut other = false;
        for table in self.tables.values_mut() {
            self.work += table.work();
            let made = |k: &&Key| k.made && k.declared == Declared::Index;
            let mut keys = table.keys.iter().filter(made);
            let of = full.strip_prefix(&*table.name.1);
            other |= of.is_some_and(|rest| rest.starts_with('_'))
                && (keys.clone()).any(|k| k.parts.iter().any(|(column, _)| column.is_none()));
            // A name that is cut has less room before a longer number.
            if keys.any(|k| k.unique && (!whole || base(&k.name) == name)) {
                let why = changed("statement", &table.name, self.line);
                table.unstated.get_or_insert(why);
            }
        }
        if other && let Some(table) = on.and_then(|on| self.tables.get_mut(on)) {
            let why = changed("statement", &table.name, self.line);
            table.unstated.get_or_insert(why);
        }
    }

    /// The tables of a schema or database.
    fn within(&self, schema: String) -> Vec<Name> {
        let first = self.fold(&(schema, String::new()));
        self.tables
            .range(first.clone()..)
            .map(|(name, _)| name.clone())
            .take_while(|name| name.0 == first.0)
            .collect()
    }

    /// Drop the index of each partition that goes with `key`, which was the key `at` of the
    /// partitioned table: of the partition's indexes like it the one of its rank, as `inherit`
    /// gives them, or for a key that `ONLY` made the one that is attached to it. `resting` takes
    /// the partitions whose foreign keys to them go along.
    fn drop_below(
        &mut self,
        name: &Name,
        table: &Table,
        key: &Key,
        at: usize,
        resting: &mut HashMap<usize, bool>,
    ) {
        let shape = key.shape();
        let like = |table: &Table| -> Vec<usize> {
            let keys = table.keys.iter().enumerate();
            keys.filter(|(_, k)| k.shape() == shape)
                .map(|(n, _)| n)
                .collect()
        };
        let place = |key: &Key| (key.only, key.line);
        let before = like(table).into_iter().take_while(|n| *n < at);
        let before: Vec<(usize, usize)> = before.map(|n| place(&table.keys[n])).collect();
        let mut passed: HashSet<Name> = HashSet::new();
        // Each table with the index's name, its `only` and `line`, and those of the ones like it
        // before it.
        let mut open = vec![(name.clone(), key.name.clone(), place(key), before)];
        while let Some((name, index, (only, line), before)) = open.pop() {
            let held = self.attached.remove(&(name.0.clone(), index));
            for (child, from) in self.children.get(&name).into_iter().flatten() {
                let Some(table) = self
                    .tables
                    .get_mut(child)
                    .filter(|_| passed.insert(child.clone()))
                else {
                    continue;
                };
                self.work += table.work();
                let own = like(table);
                let mut above: Vec<(usize, usize)> = Vec::new();
                // The partition got an index for each of the table's when both were there: the
                // first one of its own that had no such part yet, or one that the server made.
                let since = line.max(*from);
                let found = if only < *from {
                    let mut own = own.into_iter().peekable();
                    for (_, line) in before.iter().filter(|(only, _)| only < from) {
                        let since = *line.max(from);
                        let taken = own.next_if(|n| table.keys[*n].line <= since);
                        above.push(taken.map_or((0, since), |n| place(&table.keys[n])));
                    }
                    own.next_if(|n| table.keys[*n].line <= since)
                } else {
                    let attached = |n: &usize| {
                        let index = (child.0.clone(), table.keys[*n].name.clone());
                        held.as_ref().is_some_and(|held| held.contains(&index))
                    };
                    let Some(rank) = own.iter().position(attached) else {
                        continue;
                    };
                    above.extend(own[..rank].iter().map(|n| place(&table.keys[*n])));
                    Some(own[rank])
                };
                let (mut gone, mut at) = (String::new(), (0, since));
                let rested = if let Some(n) = found {
                    let key = table.keys.remove(n);
                    table.names.remove(&key.name);
                    let index = (child.0.clone(), key.name.clone());
                    if self.indexes.get(&index) == Some(child) {
                        self.indexes.remove(&index);
                    }
                    let (before, behind) = table.keys.split_at(n);
                    let rested = key.rested_on(key.only, before, behind);
                    at = place(&key);
                    gone = key.name;
                    rested
                } else {
                    let earlier = table.keys.partition_point(|k| k.line < since);
                    let (before, behind) = table.keys.split_at(earlier);
                    key.rested_on(0, before, behind)
                };
                if let (Some(number), Some(sure)) = (self.numbers.get(child), rested) {
                    resting.insert(*number, sure);
                }
                if table.kind == RelationKind::PartitionedTable {
                    open.push((child.clone(), gone, at, above));
                }
            }
        }
    }

    /// Drop the foreign keys to the columns of an index in the tables of these numbers, which
    /// `DROP INDEX ... CASCADE` takes along; false when one goes that may rest on another index.
    fn drop_foreign(&mut self, resting: &HashMap<usize, bool>, key: &Key) -> bool {
        let mut all = true;
        if resting.is_empty() {
            return all;
        }
        let columns: BTreeSet<&String> = plain(key).collect();
        for table in self.tables.values_mut() {
            self.work += 1 + table.foreign.len();
            table.foreign.retain(|k| {
                let sure = resting
                    .get(&k.number)
                    .filter(|_| k.referenced.len() == columns.len())
                    .filter(|_| {
                        self.work += columns.len();
                        k.referenced.iter().all(|column| columns.contains(column))
                    });
                all &= *sure.unwrap_or(&true);
                sure.is_none()
            });
        }
        all
    }

    /// The name that `RENAME [TO] name` or PostgreSQL's `SET SCHEMA name` gives the relation
    /// `from`, or `None` for another change.
    fn renamed(&self, from: &Name, c: &mut Cursor<'_, '_>) -> Read<Option<Name>> {
        let to = if self.postgres() && c.eat(&["SET", "SCHEMA"]) {
            (c.name()?, from.1.clone())
        } else if !c.eat(&["RENAME"]) {
            return Ok(None);
        } else if !self.mysql() {
            if !c.eat(&["TO"]) {
                return Ok(None);
            }
            (from.0.clone(), c.name()?)
        } else {
            if c.any(&["COLUMN", "INDEX", "KEY"]) {
                return Ok(None);
            }
            let _ = c.eat(&["TO"]) || c.eat(&["AS"]) || c.mark('=');
            self.written(c)?
        };
        Ok(c.peek().is_none().then_some(to))
    }

    /// Give a table, or on PostgreSQL an index, its new name; false when the text has neither.
    fn rename(&mut self, from: &Name, to: Name) -> Read<bool> {
        if let Some(on) = self.temporary.remove(from) {
            let hidden = self.hidden(Some(to.0), to.1);
            self.work += self.temporary.len();
            for on in self.temporary.values_mut().flatten() {
                if on == from {
                    on.clone_from(&hidden);
                }
            }
            self.hide(hidden, on);
            return Ok(true);
        }
        let name = self.fold(&to);
        if !self.tables.contains_key(from) {
            return Ok(self.postgres() && self.rename_index(from, name));
        }
        if name != *from {
            self.vacate(&name, &to, false)?;
        }
        self.next.clear();
        let Some(mut table) = self.tables.remove(from) else {
            return Ok(false);
        };
        let children = self.children.remove(from).unwrap_or_default();
        self.work += 1 + children.len() + table.keys.len() + table.foreign.len();
        for child in children.keys() {
            let parents = self.tables.get_mut(child).map(|child| &mut child.parents);
            for parent in parents.into_iter().flatten().filter(|p| *p == from) {
                parent.clone_from(&name);
            }
        }
        if !children.is_empty() {
            self.children.insert(name.clone(), children);
        }
        for parent in &table.parents {
            if let Some(children) = self.children.get_mut(parent)
                && let Some(line) = children.remove(from)
            {
                children.insert(name.clone(), line);
            }
        }
        for index in table.indexes() {
            let old = self.fold(&(from.0.clone(), index.clone()));
            let new = (name.0.clone(), old.1.clone());
            // Another table's index may have the name that this one was given.
            if self.indexes.get(&old) == Some(from) {
                self.indexes.remove(&old);
                self.indexes.insert(new.clone(), name.clone());
                if new != old {
                    self.move_attached(&old, new);
                }
            }
        }
        // DuckDB renames no table that another one references, and a foreign key of the table to
        // itself keeps the old name there. SQLite's old mode moves none while it checks none, and
        // MySQL none to a table whose engine keeps no foreign keys.
        if !(self.duckdb() || table.foreign_ignored || (self.legacy && !self.foreign_keys))
            && let Some(number) = self.numbers.remove(from)
        {
            // A foreign key may name the new table already.
            let other = self.numbers.get(&name).copied().unwrap_or(number);
            self.joined[number.min(other)] = number.max(other);
            self.numbers.insert(name.clone(), number.max(other));
        }
        let hidden = self.hidden(Some(to.0.clone()), to.1.clone());
        let old = std::mem::replace(&mut table.name, to);
        if self.mysql() {
            // The server gives the names that it made for foreign keys the new table's.
            let made = format!("{}_ibfk_", old.1);
            for key in &mut table.foreign {
                if let Some(n) = key.name.strip_prefix(&made) {
                    key.name = format!("{}_ibfk_{n}", table.name.1);
                    table.foreign_names.entry(key.name.clone()).or_default();
                }
            }
        }
        if let Some(why) = &mut table.unstated {
            let new = format!("{}.{}", table.name.0, table.name.1);
            *why = why.replacen(&format!("{}.{}", old.0, old.1), &new, 1);
        }
        if self.temporary.contains_key(&hidden) {
            table.unstated.get_or_insert(shared(&table.name));
        }
        self.tables.insert(name, table);
        Ok(true)
    }

    fn rename_index(&mut self, from: &Name, to: Name) -> bool {
        self.next.clear();
        let Some(on) = self.indexes.remove(from) else {
            self.indexes.insert(to.clone(), to);
            self.unknown_index(&from.1, None);
            return false;
        };
        let hidden = self.hidden(None, to.1.clone());
        self.indexes.insert(to.clone(), on.clone());
        let Some(table) = self.tables.get_mut(&on) else {
            return false;
        };
        self.work += table.keys.len();
        table.names.remove(&from.1);
        table.names.entry(to.1.clone()).or_default();
        let Some(key) = table.keys.iter_mut().rfind(|k| k.name == from.1) else {
            return false;
        };
        key.name.clone_from(&to.1);
        let made = std::mem::take(&mut key.made);
        if self.temporary.contains_key(&hidden) {
            table.unstated.get_or_insert(shared(&table.name));
        }
        if made {
            self.unknown_index(&from.1, Some(&on));
        }
        self.move_attached(from, to);
        true
    }

    /// An index that is attached, or that others are attached to, has a new name.
    fn move_attached(&mut self, from: &Name, to: Name) {
        self.work += self.attached.len();
        for children in self.attached.values_mut() {
            if children.remove(from) {
                children.insert(to.clone());
            }
        }
        if let Some(children) = self.attached.remove(from) {
            self.attached.insert(to, children);
        }
    }

    /// MySQL's `RENAME TABLE a TO b, ...`, which finds no temporary table.
    fn rename_tables(&mut self, c: &Cursor<'_, '_>) -> Read<bool> {
        let mut found = true;
        for mut item in c.items() {
            let from = self.written(&mut item)?;
            if !item.eat(&["TO"]) {
                return Ok(false);
            }
            let to = self.written(&mut item)?;
            found &= self.rename(&from, to)?;
        }
        Ok(found)
    }

    /// PostgreSQL's `ALTER SCHEMA a RENAME TO b`.
    fn alter_schema(&mut self, c: &mut Cursor<'_, '_>) -> Read<bool> {
        let (Ok(from), true, Ok(to)) = (c.name(), c.eat(&["RENAME", "TO"]), c.name()) else {
            return Ok(false);
        };
        self.enums.retain(|name, _| name.0 != from);
        for name in self.within(from) {
            self.rename(&name, (to.clone(), name.1.clone()))?;
        }
        Ok(true)
    }

    /// `ALTER INDEX parent ATTACH PARTITION child`, and a new name for an index or a view.
    fn alter_other(&mut self, c: &mut Cursor<'_, '_>) -> Read<bool> {
        let _ = c.eat(&["IF", "EXISTS"]);
        let name = self.relation(c)?;
        if let Some(to) = self.renamed(&name, &mut c.clone())? {
            return self.rename(&name, to);
        }
        if !c.eat(&["ATTACH", "PARTITION"]) {
            return Ok(false);
        }
        let child = self.relation(c)?;
        self.attached.entry(name).or_default().insert(child);
        Ok(true)
    }

    fn create(&mut self, c: &mut Cursor<'_, '_>, statement: &Statement<'_>) -> Read<bool> {
        let replace = c.eat(&["OR", "REPLACE"]);
        if self.mysql() && c.any(&["ALGORITHM", "DEFINER", "SQL"]) {
            // CREATE ALGORITHM=... DEFINER=... SQL SECURITY ... VIEW, or a routine.
            const KINDS: &[&str] = &["VIEW", "TRIGGER", "PROCEDURE", "FUNCTION", "EVENT"];
            while c.peek().is_some() && !c.any(KINDS) {
                c.at += 1;
            }
        }
        let _ = c.eat(&["GLOBAL"]) || c.eat(&["LOCAL"]);
        let temporary = c.eat(&["TEMP"]) || c.eat(&["TEMPORARY"]);
        let _ = c.eat(&["UNLOGGED"]) || c.eat(&["RECURSIVE"]);
        let _ = self.mysql() && (c.eat(&["FULLTEXT"]) || c.eat(&["SPATIAL"]));
        let kind = if c.eat(&["TABLE"]) {
            RelationKind::Table
        } else if c.eat(&["FOREIGN", "TABLE"]) {
            RelationKind::ForeignTable
        } else if c.eat(&["VIEW"]) {
            RelationKind::View
        } else if c.eat(&["MATERIALIZED", "VIEW"]) {
            RelationKind::MaterializedView
        } else if c.any(&["UNIQUE", "INDEX"]) {
            // An index that is not read proves nothing, so the table is still drafted.
            return Ok(self.index(c, self.line).unwrap_or(false));
        } else {
            if self.postgres() && c.eat(&["TYPE"]) {
                return Ok(self.create_enum(c).is_some());
            }
            // PostgreSQL's CREATE SCHEMA can hold the tables it creates.
            if self.postgres() && c.eat(&["SCHEMA"]) && c.has(&["CREATE"]) {
                return Err("CREATE SCHEMA holds other statements".to_owned());
            }
            return Ok(false);
        };
        let exists = c.eat(&["IF", "NOT", "EXISTS"]);
        let (namespace, own) = c.clone().qualified()?;
        let session = if self.postgres() { "pg_temp" } else { "temp" };
        let temporary = temporary
            || (!self.mysql()
                && (namespace.as_ref()).is_some_and(|n| n.eq_ignore_ascii_case(session)));
        let hidden = self.hidden(namespace, own);
        // No session but the one that made it reads a temporary relation.
        if temporary {
            self.hide(hidden, None);
            return Ok(false);
        }
        let written = self.written(c)?;
        let name = self.fold(&written);
        let label = format!("{}.{}", written.0, written.1);
        let view = matches!(kind, RelationKind::View | RelationKind::MaterializedView);
        let found = if exists { self.has(&name) } else { Some(false) };
        if found == Some(true) {
            return Ok(true);
        }
        self.vacate(&name, &written, replace)?;
        // SQLite's own tables hold no data of the user's.
        if self.sqlite() && name.1.starts_with("sqlite_") {
            return Ok(true);
        }
        let mut table = Table {
            name: written,
            kind,
            fields: Vec::new(),
            places: HashMap::new(),
            keys: Vec::new(),
            foreign: Vec::new(),
            // A column of this name gives its key another one.
            names: HashMap::from_iter(self.mysql().then(|| ("primary".to_owned(), 0))),
            foreign_names: HashMap::new(),
            parents: Vec::new(),
            unstated: None,
            spread: 0,
            doubtful: found.is_none(),
            strict: false,
            without_rowid: false,
            charset: (None, None),
            foreign_ignored: false,
        };
        if view {
            table.unstated = Some(format!(
                "a schema dump does not state the columns of the {} {label}",
                kind.word()
            ));
        } else {
            if statement.cut {
                return Err(format!("the table {label} has too many tokens"));
            }
            self.body(&mut table, c)
                .map_err(|what| format!("the table {label}: {what}"))?;
            if self.postgres() {
                // No row of a new table breaks a NOT VALID one.
                for key in &mut table.foreign {
                    key.valid = key.enforced;
                }
            }
        }
        if self.temporary.contains_key(&hidden) {
            table.unstated.get_or_insert(shared(&table.name));
        }
        if table.doubtful {
            table.unstated.get_or_insert(format!(
                "the CREATE TABLE IF NOT EXISTS of {label} makes no table where an index has the \
                 name, which the text does not decide"
            ));
        }
        for parent in &table.parents {
            self.join(parent, &name, self.line);
        }
        self.number(&mut table.foreign);
        self.columns += table.fields.len();
        self.index_keys(&name, &table.keys);
        self.tables.insert(name, table);
        Ok(true)
    }

    /// PostgreSQL's constraints have indexes with names in the schema.
    fn index_keys(&mut self, on: &Name, keys: &[Key]) {
        for key in keys.iter().filter(|_| self.dialect == "postgres") {
            let index = (on.0.clone(), key.name.clone());
            self.indexes.insert(index, on.clone());
        }
    }

    /// A statement that is not read gives an index of the table `on` this name.
    fn give(&mut self, on: &Name, table: &mut Table, index: String) {
        table.names.entry(index.clone()).or_default();
        self.indexes.insert((on.0.clone(), index), on.clone());
    }

    /// What follows the name of a `CREATE TABLE`.
    fn body(&mut self, table: &mut Table, c: &mut Cursor<'_, '_>) -> Read<()> {
        let name = table.name.clone();
        let elsewhere = |from: &str| {
            Some(format!(
                "the dump does not list the columns of {}.{}: it takes them from {from}",
                name.0, name.1
            ))
        };
        if c.eat(&["PARTITION", "OF"]) {
            table.parents.push(self.relation(c)?);
            table.unstated = elsewhere("the table it is a partition of");
            // Its keys are its own partitions' too. One that is not read is one key less.
            for mut item in c.group().iter().flat_map(Cursor::items) {
                if let Ok(false) = self.constraint(table, &mut item, 0) {
                    let _ = self.column(table, &mut item, false);
                }
            }
            table.fields.clear();
            table.places.clear();
            self.merge(table);
            if c.has(&["PARTITION", "BY"]) {
                table.kind = RelationKind::PartitionedTable;
            }
            return Ok(());
        }
        if self.postgres() && c.eat(&["OF"]) {
            table.unstated = elsewhere("a type");
            return Ok(());
        }
        let columns = c.group();
        if self.mysql() {
            Self::mysql_options(table, c);
        }
        if c.has(&["AS"]) || c.has(&["SELECT"]) || (c.is("LIKE") && self.mysql()) {
            table.unstated = elsewhere("a query or another table");
            return Ok(());
        }
        let Some(columns) = columns else {
            return Err("it has no column list".to_owned());
        };
        if self.postgres() {
            if c.has(&["PARTITION", "BY"]) {
                table.kind = RelationKind::PartitionedTable;
            }
            let mut parents = c.clone();
            if parents.seek(&["INHERITS"])
                && let Some(parents) = parents.group()
            {
                for mut parent in parents.items() {
                    table.parents.push(self.relation(&mut parent)?);
                }
                table.unstated = elsewhere("the tables it inherits, in part");
                return Ok(());
            }
        }
        if self.sqlite() {
            table.strict = c.has(&["STRICT"]);
            table.without_rowid = c.has(&["WITHOUT", "ROWID"]);
        }
        // PostgreSQL alone keeps a table without columns.
        if self.postgres() && columns.peek().is_none() {
            return Ok(());
        }
        for mut item in columns.items() {
            if item.peek().is_none() {
                return Err("a column is missing".to_owned());
            }
            if !self.constraint(table, &mut item, 0)? {
                self.column(table, &mut item, true)?;
            }
        }
        if self.postgres() {
            self.merge(table);
        }
        Ok(())
    }

    /// PostgreSQL makes one index for the equal keys of one `CREATE TABLE`: the primary key's,
    /// or the first one's. It has the first name that the text gives.
    fn merge(&mut self, table: &mut Table) {
        let mut keys = std::mem::take(&mut table.keys);
        keys.sort_by_key(|k| k.declared != Declared::Primary);
        let (mut found, stated) = (HashMap::new(), keys.len());
        for key in keys {
            let same = (key.parts.clone(), key.include.clone());
            match found.entry((same, key.nulls, key.deferred)) {
                Entry::Vacant(entry) => {
                    entry.insert(table.keys.len());
                    table.keys.push(key);
                }
                Entry::Occupied(entry) => {
                    if let Some(prior) = table.keys.get_mut(*entry.get())
                        && prior.made
                        && !key.made
                    {
                        table.names.remove(&prior.name);
                        (prior.name, prior.made) = (key.name, false);
                    } else {
                        table.names.remove(&key.name);
                    }
                }
            }
        }
        if table.keys.len() < stated {
            // Without the keys that are gone the names start at their first numbers again.
            table.names.values_mut().for_each(|n| *n = 0);
            let mut keys = std::mem::take(&mut table.keys);
            for key in keys.iter().filter(|k| k.made) {
                table.names.remove(&key.name);
            }
            self.next.clear();
            for key in keys.iter_mut().filter(|k| k.made) {
                key.name = self.index_name(table, key);
                table.names.entry(key.name.clone()).or_default();
            }
            table.keys = keys;
        }
    }

    /// The table's default character set and collation, and whether its engine keeps foreign keys.
    fn mysql_options(table: &mut Table, c: &Cursor<'_, '_>) {
        let mut c = c.clone();
        while c.peek().is_some() && !c.is("PARTITION") {
            if c.eat(&["CHARACTER", "SET"]) || c.eat(&["CHARSET"]) {
                c.mark('=');
                table.charset.0 = c.name().ok().map(|n| n.to_ascii_lowercase());
            } else if c.eat(&["COLLATE"]) {
                c.mark('=');
                table.charset.1 = c.name().ok().map(|n| n.to_ascii_lowercase());
            } else if c.eat(&["ENGINE"]) {
                c.mark('=');
                table.foreign_ignored = !c.any(&["INNODB", "NDB", "NDBCLUSTER"]);
            } else {
                c.skip();
            }
        }
    }

    /// The table constraint that comes next, and on SQLite those that follow it without a comma;
    /// false when a column comes next.
    fn constraint(&mut self, table: &mut Table, c: &mut Cursor<'_, '_>, only: usize) -> Read<bool> {
        let mut found = false;
        while (!found || c.peek().is_some()) && self.one_constraint(table, c, only)? {
            Self::options(c);
            found = true;
            if !self.sqlite() {
                break;
            }
        }
        match c.peek() {
            Some(_) if found => Err(format!("a constraint is not read from {}", c.rest())),
            _ => Ok(found),
        }
    }

    /// Whether the words behind a key make it `DEFERRABLE` and `INITIALLY DEFERRED`.
    fn deferred(c: &Cursor<'_, '_>) -> (bool, bool) {
        let (mut c, mut found) = (c.clone(), (false, false));
        loop {
            if c.eat(&["DEFERRABLE"]) {
                found.0 = true;
            } else if c.eat(&["INITIALLY", "DEFERRED"]) {
                found = (true, true);
            } else if c.eat(&["WITH"]) || c.eat(&["USING", "INDEX", "TABLESPACE"]) {
                c.skip();
            } else if !(c.eat(&["NOT", "DEFERRABLE"]) || c.eat(&["INITIALLY", "IMMEDIATE"])) {
                return found;
            }
        }
    }

    /// Past the words behind a table constraint that say nothing of the rows.
    fn options(c: &mut Cursor<'_, '_>) {
        const ALONE: &[&[&str]] = &[
            &["DEFERRABLE"],
            &["NOT", "DEFERRABLE"],
            &["INITIALLY", "DEFERRED"],
            &["INITIALLY", "IMMEDIATE"],
            &["NOT", "VALID"],
            &["NOT", "ENFORCED"],
            &["ENFORCED"],
            &["NO", "INHERIT"],
            &["VISIBLE"],
            &["INVISIBLE"],
        ];
        // One token or group follows.
        const VALUED: &[&[&str]] = &[
            &["WITH", "PARSER"],
            &["WITH"],
            &["USING", "INDEX", "TABLESPACE"],
            &["USING"],
            &["TYPE"],
            &["ON", "CONFLICT"],
            &["COMMENT"],
            &["KEY_BLOCK_SIZE"],
            &["ENGINE_ATTRIBUTE"],
            &["SECONDARY_ENGINE_ATTRIBUTE"],
        ];
        loop {
            if VALUED.iter().any(|words| c.eat(words)) {
                c.mark('=');
                c.skip();
            } else if !ALONE.iter().any(|words| c.eat(words)) {
                return;
            }
        }
    }

    fn one_constraint(
        &mut self,
        table: &mut Table,
        c: &mut Cursor<'_, '_>,
        only: usize,
    ) -> Read<bool> {
        let mut symbol = None;
        while c.eat(&["CONSTRAINT"]) && !c.any(&["PRIMARY", "UNIQUE", "FOREIGN", "CHECK"]) {
            symbol = Some(c.name()?);
            // SQLite takes a name without its constraint.
            if self.sqlite() && c.peek().is_none() {
                return Ok(true);
            }
        }
        let plain = self.mysql() && c.any(&["KEY", "INDEX", "FULLTEXT", "SPATIAL"]);
        if plain || c.eat(&["PRIMARY", "KEY"]) || c.is("UNIQUE") {
            let mut nulls = false;
            let declared = if plain {
                let _ = c.eat(&["FULLTEXT"]) || c.eat(&["SPATIAL"]);
                let _ = c.eat(&["KEY"]) || c.eat(&["INDEX"]);
                Declared::Index
            } else if c.eat(&["UNIQUE"]) {
                let _ = self.mysql() && (c.eat(&["KEY"]) || c.eat(&["INDEX"]));
                nulls = c.eat(&["NULLS", "NOT", "DISTINCT"]);
                let _ = c.eat(&["NULLS", "DISTINCT"]);
                Declared::Unique
            } else {
                Declared::Primary
            };
            if self.mysql() {
                if !c.is("USING") && c.peek() != Some(&Token::Mark('(')) {
                    let own = c.name()?;
                    symbol = Some(own);
                }
                if c.eat(&["USING"]) || c.eat(&["TYPE"]) {
                    c.name()?;
                }
            }
            let Some(parts) = c.group() else {
                return Err("a key lists no columns".to_owned());
            };
            let parts = self.parts(&parts)?;
            let include = Self::include(c)?;
            self.key(table, symbol, declared, parts, include, only)?;
            if let Some(key) = table.keys.last_mut() {
                (key.nulls, key.deferred) = (nulls, Self::deferred(c));
                key.unique = !plain;
            }
            if plain {
                c.at = c.tokens.len();
            }
            return Ok(true);
        }
        if c.eat(&["FOREIGN", "KEY"]) {
            // MySQL ignores the name of the index here.
            if self.mysql() && c.peek() != Some(&Token::Mark('(')) {
                c.name()?;
            }
            let Some(columns) = c.group() else {
                return Err("a foreign key lists no columns".to_owned());
            };
            let columns = names(&columns)?;
            if !c.eat(&["REFERENCES"]) {
                return Err("a foreign key names no table".to_owned());
            }
            self.foreign(table, symbol, columns, c, false)?;
            return Ok(true);
        }
        if self.sqlite() && c.eat(&["CHECK"]) {
            return match c.group() {
                Some(_) => Ok(true),
                None => Err("a CHECK is not read".to_owned()),
            };
        }
        if c.is("CHECK")
            || (self.postgres()
                && c.is("EXCLUDE")
                && (c
                    .tokens
                    .get(c.at + 1)
                    .is_some_and(|t| t.is("USING") || *t == Token::Mark('('))))
        {
            c.at = c.tokens.len();
            return Ok(true);
        }
        if self.postgres() && c.eat(&["NOT", "NULL"]) {
            let column = c.name()?;
            let field = table
                .fields
                .iter_mut()
                .find(|f| f.name == column)
                .ok_or_else(|| format!("NOT NULL names no column {column}"))?;
            field.not_null = true;
            field.valid = !c.has(&["NOT", "VALID"]);
            field.no_inherit = c.has(&["NO", "INHERIT"]);
            return Ok(true);
        }
        if !self.sqlite() && c.is("LIKE") {
            table.unstated = Some(format!(
                "the dump does not list the columns of {}.{}: it copies another table's",
                table.name.0, table.name.1
            ));
            c.at = c.tokens.len();
            return Ok(true);
        }
        if symbol.is_some() {
            return Err("a constraint is not read".to_owned());
        }
        Ok(false)
    }

    /// The parts of a key or index.
    fn parts(&self, list: &Cursor<'_, '_>) -> Read<Vec<(Option<String>, bool)>> {
        let mut parts = Vec::new();
        for mut part in list.items() {
            let column = part.name().ok();
            // MySQL's `name(10)`; elsewhere a call.
            let bracket = part.peek() == Some(&Token::Mark('('));
            let plain = if self.sqlite() {
                // SQLite's parts are any expressions: `a + 1`, `a IS NULL`.
                if part.eat(&["COLLATE"]) {
                    part.name()?;
                }
                let _ = part.eat(&["ASC"]) || part.eat(&["DESC"]);
                // `PRIMARY KEY ("id" AUTOINCREMENT)`
                let _ = part.eat(&["AUTOINCREMENT"]);
                part.peek().is_none()
            } else {
                self.mysql() || !(bracket || part.peek() == Some(&Token::Mark('.')))
            };
            parts.push((column.filter(|_| plain), self.mysql() && bracket));
        }
        Ok(parts)
    }

    /// The columns of PostgreSQL's `INCLUDE (...)` behind a key's own.
    fn include(c: &mut Cursor<'_, '_>) -> Read<Vec<String>> {
        if !c.eat(&["INCLUDE"]) {
            return Ok(Vec::new());
        }
        match c.group() {
            Some(list) => names(&list),
            None => Err("INCLUDE lists no columns".to_owned()),
        }
    }

    /// A free name for a key or foreign key beside `names`, as the server makes one from a number
    /// that is empty at first.
    fn free(
        names: &mut HashMap<String, usize>,
        first: usize,
        make: impl Fn(&str) -> String,
    ) -> String {
        let base = make("");
        if first > 0 && !names.contains_key(&base) {
            return base;
        }
        // Each turn passes one taken name, so the search ends.
        let mut n = first.max(1).max(names.get(&base).copied().unwrap_or(0));
        let mut name = make(&n.to_string());
        while names.contains_key(&name) {
            n += 1;
            name = make(&n.to_string());
        }
        names.insert(base, n + 1);
        name
    }

    /// PostgreSQL's name for a foreign key.
    fn made(table: &mut Table, columns: &[String]) -> String {
        let (own, columns) = (table.name.1.clone(), columns.join("_"));
        Self::free(&mut table.names, 1, |n| named(&own, &columns, "fkey", n))
    }

    /// PostgreSQL's name for the last of the table's keys: no other relation of the schema has it.
    /// That of an index over an expression is not read, so it has none.
    fn index_name(&mut self, table: &Table, key: &Key) -> String {
        if key.expression() {
            return String::new();
        }
        let columns = key.columns();
        let make = |n: &str| named(&table.name.1, &columns, key.declared.word(), n);
        let base = (table.name.0.clone(), make(""));
        let (mut name, mut n) = (base.clone(), 0);
        let taken = |reader: &Self, name: &Name| {
            *name == table.name || table.names.contains_key(&name.1) || reader.taken(name)
        };
        // Each turn passes one of those names.
        while self.work <= MAX_WORK && taken(self, &name) {
            self.work += 1;
            n = match n {
                0 => self.next.get(&base).copied().unwrap_or(1),
                n => n + 1,
            };
            name.1 = make(&n.to_string());
        }
        if n > 0 {
            self.next.insert(base, n + 1);
        }
        name.1
    }

    fn key(
        &mut self,
        table: &mut Table,
        symbol: Option<String>,
        declared: Declared,
        parts: Vec<(Option<String>, bool)>,
        include: Vec<String>,
        only: usize,
    ) -> Read<()> {
        if declared == Declared::Primary
            && table.keys.iter().any(|k| k.declared == Declared::Primary)
        {
            return Err(format!(
                "{}.{} has a second primary key",
                table.name.0, table.name.1
            ));
        }
        if table.keys.len() >= MAX_MEMBERS {
            return Err(format!(
                "{}.{} has more than {MAX_MEMBERS} keys",
                table.name.0, table.name.1
            ));
        }
        if let Some(symbol) = &symbol
            && self.mysql()
            && declared != Declared::Primary
            && table.names.contains_key(&self.place(symbol))
        {
            return Err(format!("two keys have the name {symbol}"));
        }
        let mut key = Key {
            name: String::new(),
            made: symbol.is_none(),
            declared,
            unique: true,
            parts,
            include,
            partial: false,
            nulls: false,
            deferred: (false, false),
            only,
            descending: false,
            line: self.line,
        };
        key.name = match (self.dialect, declared) {
            ("mysql", Declared::Primary) => "PRIMARY".to_owned(),
            ("sqlite", _) => String::new(),
            _ => match (symbol, declared) {
                // `settle` names DuckDB's, which hold the table's last name.
                _ if self.duckdb() => String::new(),
                (Some(symbol), _) => symbol,
                _ if self.mysql() => {
                    let whole = key.parts.iter().all(|(column, _)| column.is_some());
                    let first = (key.parts.first().filter(|_| whole))
                        .and_then(|(column, _)| column.as_deref())
                        .unwrap_or("functional_index");
                    let base = self.place(first);
                    let own = Self::free(&mut table.names, 2, |n| {
                        let gap = if n.is_empty() { "" } else { "_" };
                        format!("{base}{gap}{n}")
                    });
                    format!("{first}{}", own.strip_prefix(&base).unwrap_or_default())
                }
                _ => self.index_name(table, &key),
            },
        };
        table.names.entry(self.place(&key.name)).or_default();
        table.keys.push(key);
        Ok(())
    }

    fn duckdb(&self) -> bool {
        self.dialect == "duckdb"
    }

    /// The parent, its columns and the actions after `REFERENCES`.
    fn foreign(
        &self,
        table: &mut Table,
        symbol: Option<String>,
        columns: Vec<String>,
        c: &mut Cursor<'_, '_>,
        inline: bool,
    ) -> Read<()> {
        // MySQL and SQLite look an unqualified parent up beside the table.
        let mut written = c.clone();
        let (namespace, parent) = c.qualified()?;
        let namespace = match namespace {
            Some(namespace) => namespace,
            None if self.postgres() => match self.look_up(&parent, Some(&table.name)) {
                Some(found) => found.0,
                None => self.written(&mut written)?.0,
            },
            None => table.name.0.clone(),
        };
        let referenced = match c.group() {
            Some(list) => names(&list)?,
            None => Vec::new(),
        };
        let (mut valid, mut enforced) = (true, true);
        loop {
            // SQLite reads `ON INSERT` too, and does nothing.
            if c.eat(&["ON", "DELETE"])
                || c.eat(&["ON", "UPDATE"])
                || (self.sqlite() && c.eat(&["ON", "INSERT"]))
            {
                if c.eat(&["SET", "NULL"]) || c.eat(&["SET", "DEFAULT"]) {
                    c.group();
                } else if !(c.eat(&["CASCADE"]) || c.eat(&["RESTRICT"]) || c.eat(&["NO", "ACTION"]))
                {
                    return Err("a foreign key's action is not read".to_owned());
                }
            } else if c.eat(&["MATCH"]) {
                c.name()?;
            } else if c.eat(&["NOT", "VALID"]) {
                valid = false;
            } else if c.eat(&["NOT", "ENFORCED"]) {
                (valid, enforced) = (false, false);
            } else if !(c.eat(&["ENFORCED"])
                || c.eat(&["DEFERRABLE"])
                || c.eat(&["NOT", "DEFERRABLE"])
                || c.eat(&["INITIALLY", "DEFERRED"])
                || c.eat(&["INITIALLY", "IMMEDIATE"]))
            {
                break;
            }
        }
        // MySQL 8.4 parses a column's REFERENCES and creates no foreign key.
        if inline && self.mysql() {
            return Ok(());
        }
        if table.foreign.len() >= MAX_MEMBERS {
            return Err("it has too many foreign keys".to_owned());
        }
        let name = table.name.1.clone();
        let own = match symbol {
            // `settle` names DuckDB's, which holds the referenced columns.
            _ if self.duckdb() => String::new(),
            Some(symbol) => symbol,
            _ if self.mysql() => {
                Self::free(&mut table.foreign_names, 0, |n| format!("{name}_ibfk_{n}"))
            }
            _ => Self::made(table, &columns),
        };
        let names = if self.mysql() {
            &mut table.foreign_names
        } else {
            &mut table.names
        };
        names.entry(own.clone()).or_default();
        table.foreign.push(Foreign {
            name: own,
            columns,
            to: (namespace, parent),
            number: 0,
            referenced,
            valid,
            enforced,
        });
        Ok(())
    }

    /// Whether a column's type or default ends here.
    fn ends(&self, c: &Cursor<'_, '_>) -> bool {
        const ALL: &[&str] = &[
            "CONSTRAINT",
            "NOT",
            "NULL",
            "DEFAULT",
            "PRIMARY",
            "UNIQUE",
            "REFERENCES",
            "CHECK",
            "COLLATE",
            "GENERATED",
            "AS",
            "DEFERRABLE",
            "INITIALLY",
        ];
        const POSTGRES: &[&str] = &["STORAGE", "COMPRESSION", "OPTIONS", "NO", "ENFORCED"];
        const MYSQL: &[&str] = &[
            "AUTO_INCREMENT",
            "KEY",
            "COMMENT",
            "ON",
            "CHARSET",
            "COLUMN_FORMAT",
            "STORAGE",
            "ENGINE_ATTRIBUTE",
            "SECONDARY_ENGINE_ATTRIBUTE",
            "VISIBLE",
            "INVISIBLE",
            "SRID",
            "ASCII",
            "UNICODE",
            "BINARY",
            "FIRST",
            "AFTER",
            "VIRTUAL",
            "STORED",
        ];
        // `public.storage` is a type's own name.
        let named = c.at > 0 && c.tokens.get(c.at - 1) == Some(&Token::Mark('.'));
        let words = c.any(ALL)
            || match self.dialect {
                "postgres" => c.any(POSTGRES),
                "mysql" => c.any(MYSQL) || c.clone().eat(&["CHARACTER", "SET"]),
                "sqlite" => c.any(&["ON", "AUTOINCREMENT"]),
                _ => c.any(&["USING"]),
            };
        c.peek().is_none() || (words && !named)
    }

    /// The place of a column among its table's.
    fn field(&self, table: &Table, column: &str) -> Option<usize> {
        table.places.get(&self.place(column)).copied()
    }

    /// The name of a column or key as the target compares it: MySQL knows the case of all letters.
    fn place(&self, column: &str) -> String {
        if self.postgres() {
            column.to_owned()
        } else if self.mysql() {
            column.to_lowercase()
        } else {
            column.to_ascii_lowercase()
        }
    }

    /// A column, whose type a partition does not state again.
    fn column(&mut self, table: &mut Table, c: &mut Cursor<'_, '_>, typed: bool) -> Read<()> {
        let name = c.name()?;
        if self.field(table, &name).is_some() || table.fields.len() >= MAX_MEMBERS {
            return Err(format!("the column {name} repeats or is one too many"));
        }
        let start = c.at;
        // SQLite's type may be missing, and a generated DuckDB or SQLite column's; any other
        // word that comes first is a type, such as MySQL's `binary`.
        if typed && !((self.sqlite() || self.duckdb()) && self.ends(c)) {
            c.skip();
        }
        while !self.ends(c) {
            c.skip();
        }
        let spelled = &c.tokens[start..c.at];
        if spelled.is_empty() && typed && !self.sqlite() && !self.duckdb() {
            return Err(format!("the column {name} has no type"));
        }
        let mut field = Field {
            name: name.clone(),
            text: String::new(),
            sql_type: ColumnType::Sqlite {
                declared: String::new(),
            },
            not_null: false,
            valid: true,
            no_inherit: false,
            collation: None,
            generated: false,
            invisible: false,
            null: 0,
        };
        let (mut own_charset, mut symbol, mut binary, mut unset) = (None, None, false, false);
        let keys = table.keys.len();
        // MySQL makes one key of a word that a column repeats.
        let mysql = self.mysql();
        let again = |table: &Table, declared| {
            mysql && table.keys[keys..].iter().any(|k| k.declared == declared)
        };
        while c.peek().is_some() {
            if c.eat(&["CONSTRAINT"]) {
                symbol = Some(c.name()?);
                continue;
            }
            let named = symbol.take();
            if c.eat(&["NOT", "NULL"]) {
                field.not_null = true;
                field.no_inherit = c.eat(&["NO", "INHERIT"]);
            } else if c.eat(&["NULL"]) {
                field.null = self.line;
                // On MySQL the last word holds.
                field.not_null &= !mysql;
            } else if c.eat(&["NOT", "DEFERRABLE"])
                || c.eat(&["DEFERRABLE"])
                || c.eat(&["INITIALLY", "DEFERRED"])
                || c.eat(&["INITIALLY", "IMMEDIATE"])
                || c.eat(&["NOT", "ENFORCED"])
                || c.eat(&["ENFORCED"])
                || c.eat(&["NO", "INHERIT"])
            {
            } else if c.eat(&["DEFAULT"]) {
                unset = c.is("NULL");
                // The first token is the value's, also when it is NULL.
                c.skip();
                while !self.ends(c) {
                    if c.eat(&["IS", "NOT"]) || c.eat(&["IS", "NULL"]) {
                        continue;
                    }
                    c.skip();
                }
            } else if c.eat(&["PRIMARY", "KEY"]) || (self.mysql() && c.eat(&["KEY"])) {
                if again(table, Declared::Primary) {
                    continue;
                }
                let descending = self.sqlite() && c.eat(&["DESC"]);
                let _ = self.sqlite() && c.eat(&["ASC"]);
                let parts = vec![(Some(name.clone()), false)];
                self.key(table, named, Declared::Primary, parts, Vec::new(), 0)?;
                if let Some(key) = table.keys.last_mut() {
                    (key.descending, key.deferred) = (descending, Self::deferred(c));
                }
            } else if c.eat(&["UNIQUE"]) {
                let _ = self.mysql() && c.eat(&["KEY"]);
                if again(table, Declared::Unique) {
                    continue;
                }
                let nulls = c.eat(&["NULLS", "NOT", "DISTINCT"]);
                let _ = c.eat(&["NULLS", "DISTINCT"]);
                let parts = vec![(Some(name.clone()), false)];
                self.key(table, named, Declared::Unique, parts, Vec::new(), 0)?;
                if let Some(key) = table.keys.last_mut() {
                    (key.nulls, key.deferred) = (nulls, Self::deferred(c));
                }
            } else if c.eat(&["REFERENCES"]) {
                self.foreign(table, named, vec![name.clone()], c, true)?;
            } else if c.eat(&["CHECK"]) {
                if c.group().is_none() {
                    return Err(format!("the CHECK of the column {name} is not read"));
                }
            } else if self.duckdb() && c.eat(&["COLLATE"]) {
                // It joins several by dots, as in `NOCASE.NOACCENT`.
                let mut name = c.name()?;
                while c.mark('.') {
                    name = format!("{name}.{}", c.name()?);
                }
                field.collation = Some((String::new(), name));
            } else if c.eat(&["COLLATE"]) {
                let (schema, collation) = c.qualified()?;
                field.collation =
                    Some((schema.unwrap_or_else(|| "pg_catalog".to_owned()), collation));
            } else if c.eat(&["GENERATED"]) || c.is("AS") {
                let _ = c.eat(&["ALWAYS"]) || c.eat(&["BY", "DEFAULT"]);
                if !c.eat(&["AS"]) {
                    return Err(format!("the column {name} is generated in a way not read"));
                }
                if c.eat(&["IDENTITY"]) {
                    field.not_null = true;
                    c.group();
                } else {
                    if c.group().is_none() {
                        return Err(format!("the column {name} is generated in a way not read"));
                    }
                    field.generated = true;
                    let _ = c.eat(&["STORED"]) || c.eat(&["VIRTUAL"]);
                }
            } else if self.mysql() && (c.eat(&["CHARACTER", "SET"]) || c.eat(&["CHARSET"])) {
                c.mark('=');
                own_charset = Some(c.name()?.to_ascii_lowercase());
            } else if self.mysql() && c.eat(&["BINARY"]) {
                binary = true;
            } else if self.mysql() && c.eat(&["ASCII"]) {
                own_charset = Some("latin1".to_owned());
            } else if self.mysql() && c.eat(&["UNICODE"]) {
                own_charset = Some("ucs2".to_owned());
            } else if self.mysql() && c.eat(&["AUTO_INCREMENT"]) {
                // NOT NULL, but for a NULL behind it.
                field.not_null = true;
            } else if self.mysql() && c.eat(&["ON", "UPDATE"]) {
                c.name()?;
                c.group();
            } else if self.mysql()
                && (c.eat(&["COMMENT"])
                    || c.eat(&["COLUMN_FORMAT"])
                    || c.eat(&["STORAGE"])
                    || c.eat(&["SRID"])
                    || c.eat(&["ENGINE_ATTRIBUTE"])
                    || c.eat(&["SECONDARY_ENGINE_ATTRIBUTE"]))
            {
                c.mark('=');
                c.skip();
            } else if self.mysql() && c.eat(&["INVISIBLE"]) {
                field.invisible = true;
            } else if self.mysql()
                && (c.eat(&["VISIBLE"])
                    || c.eat(&["VIRTUAL"])
                    || c.eat(&["STORED"])
                    || c.eat(&["NOT", "SECONDARY"]))
            {
            } else if self.postgres() && (c.eat(&["STORAGE"]) || c.eat(&["COMPRESSION"])) {
                c.name()?;
            } else if self.postgres() && c.eat(&["OPTIONS"]) {
                c.group();
            } else if self.sqlite() && c.eat(&["ON", "CONFLICT"]) {
                c.name()?;
            } else if self.sqlite() && c.eat(&["AUTOINCREMENT"]) {
            } else if self.duckdb() && c.eat(&["USING", "COMPRESSION"]) {
                c.name()?;
            } else {
                return Err(format!("the column {name} is not read from {}", c.rest()));
            }
        }
        match self.dialect {
            "postgres" => {
                let (text, mut sql_type, serial) = postgres_type(spelled);
                let mut named = c.of(spelled);
                if let ColumnType::Postgres {
                    oid: 0,
                    enumeration,
                    ..
                } = &mut sql_type
                    && let Some(name) = self.enum_named(&mut named)
                    && named.peek().is_none()
                {
                    self.work += self.enums.get(&name).map_or(0, Vec::len);
                    // `finish` reads the labels, which a later statement can change.
                    *enumeration = Some(EnumType {
                        schema: name.0,
                        name: name.1,
                        labels: Vec::new(),
                    });
                }
                field.not_null |= serial;
                let primary = (table.keys[keys..].iter()).any(|k| k.declared == Declared::Primary);
                if field.null != 0 && (field.not_null || primary) {
                    return Err(format!("the column {name} is NULL and NOT NULL"));
                }
                if field.collation.is_none()
                    && matches!(
                        sql_type,
                        ColumnType::Postgres {
                            oid: 25 | 1042 | 1043,
                            ..
                        }
                    )
                {
                    field.collation = Some(("pg_catalog".to_owned(), "default".to_owned()));
                }
                (field.text, field.sql_type) = (text, sql_type);
            }
            "mysql" => {
                // As NULL itself, but for a DEFAULT behind it.
                if unset {
                    field.null = self.line;
                }
                let collation = field.collation.take().map(|c| c.1.to_ascii_lowercase());
                let of =
                    |collation: &str| collation.split('_').next().unwrap_or_default().to_owned();
                // The column's own, else the table's: a character set without a collation takes
                // one that the dump does not name.
                let (set, collation) = match (own_charset, collation, &table.charset) {
                    (Some(set), collation, _) => (Some(set), collation),
                    (None, Some(collation), _) => (Some(of(&collation)), Some(collation)),
                    (None, None, (Some(set), collation)) => (Some(set.clone()), collation.clone()),
                    (None, None, (None, Some(collation))) => {
                        (Some(of(collation)), Some(collation.clone()))
                    }
                    _ => (None, None),
                };
                // `varchar(9) BINARY`: the character set's binary collation.
                let collation = match &set {
                    Some(set) if binary => Some(format!("{set}_bin")),
                    _ => collation,
                };
                (field.text, field.sql_type) =
                    mysql_type(spelled, set.as_deref(), self.real_as_float);
                if matches!(
                    &field.sql_type,
                    ColumnType::Mysql {
                        character_set: Some(_),
                        ..
                    }
                ) {
                    field.collation = collation.map(|c| (String::new(), c));
                }
            }
            "duckdb" => (field.text, field.sql_type) = duckdb_type(spelled),
            _ => {
                // A quoted type is the type, and SQLite keeps its own types in capitals.
                field.text = match spelled {
                    [Token::Name(name)] => name.to_string(),
                    [Token::Text(name)] => (*name).to_owned(),
                    _ => Cursor::spell(spelled, str::to_owned),
                };
                let capitals = field.text.to_ascii_uppercase();
                if ["ANY", "BLOB", "INT", "INTEGER", "REAL", "TEXT"].contains(&capitals.as_str()) {
                    field.text = capitals;
                }
                field.sql_type = ColumnType::Sqlite {
                    declared: field.text.clone(),
                };
            }
        }
        table.places.insert(self.place(&name), table.fields.len());
        table.fields.push(field);
        Ok(())
    }

    /// `[UNIQUE] INDEX ... ON table (...)`.
    fn index(&mut self, c: &mut Cursor<'_, '_>, line: usize) -> Read<bool> {
        let unique = c.eat(&["UNIQUE"]);
        if !c.eat(&["INDEX"]) || self.duckdb() {
            return Ok(false);
        }
        let _ = c.eat(&["CONCURRENTLY"]);
        let exists = c.eat(&["IF", "NOT", "EXISTS"]);
        let mut symbol = None;
        if !c.is("ON") {
            symbol = Some(c.qualified()?.1);
        }
        if c.eat(&["USING"]) || (self.mysql() && c.eat(&["TYPE"])) {
            c.name()?;
        }
        if !c.eat(&["ON"]) {
            return Ok(false);
        }
        let only = c.eat(&["ONLY"]);
        let name = self.relation(c)?;
        if self.temporary.contains_key(&name) {
            // The server finds it before another one with its name, too.
            if let Some(symbol) = symbol.filter(|_| !self.mysql()) {
                self.hide(self.hidden(None, symbol), Some(name));
            }
            return Ok(false);
        }
        if c.eat(&["USING"]) {
            c.name()?;
        }
        let Some(parts) = c.group() else {
            return Ok(false);
        };
        let mut parts = self.parts(&parts)?;
        let include = Self::include(c)?;
        let nulls = c.eat(&["NULLS", "NOT", "DISTINCT"]);
        let partial = c.has(&["WHERE"]);
        let Some(table) = self
            .tables
            .get(&name)
            .filter(|t| t.keys.len() < MAX_MEMBERS)
        else {
            return Ok(false);
        };
        if table.unstated.is_none() {
            for (column, _) in &mut parts {
                if column
                    .as_ref()
                    .is_some_and(|c| self.field(table, c).is_none())
                {
                    // SQLite takes a quoted name that is no column for a string.
                    if !self.sqlite() {
                        return Ok(false);
                    }
                    *column = None;
                }
            }
        }
        let own = symbol.as_ref().filter(|_| !self.mysql());
        if let Some(index) = own.map(|own| self.fold(&(name.0.clone(), own.clone())))
            && (exists || self.taken(&index))
        {
            match self.has(&index) {
                Some(true) => return Ok(exists),
                None if exists => return Ok(false),
                // No index has the name, or the text would fail here.
                _ => {}
            }
        }
        let Some(mut table) = self.tables.remove(&name) else {
            return Ok(false);
        };
        let own = symbol.clone();
        let only = usize::from(only && self.children.contains_key(&name)) * line;
        let made = self.key(&mut table, symbol, Declared::Index, parts, include, only);
        if made.is_ok()
            && let Some(key) = table.keys.last_mut()
        {
            (key.partial, key.unique, key.nulls) = (partial, unique, nulls);
            if let (true, Some(own)) = (key.name.is_empty(), own) {
                key.name = own;
            }
            let index = self.fold(&(name.0.clone(), key.name.clone()));
            let hidden = self.hidden(None, index.1.clone());
            if !self.mysql() && self.temporary.contains_key(&hidden) {
                table.unstated.get_or_insert(shared(&table.name));
            }
            if !index.1.is_empty() {
                self.indexes.insert(index, name.clone());
            }
        }
        self.tables.insert(name, table);
        // The review names PostgreSQL's plain ones, of which the draft holds nothing.
        made.map(|()| unique || !self.postgres())
    }

    fn alter(&mut self, c: &mut Cursor<'_, '_>, statement: &Statement<'_>) -> Read<()> {
        let _ = c.eat(&["IF", "EXISTS"]);
        let only = c.eat(&["ONLY"]);
        let name = self.relation(c)?;
        c.mark('*');
        let Some(mut table) = self.tables.remove(&name) else {
            // PostgreSQL gives an index its new name here too, and MySQL a temporary table with
            // its other changes.
            let mut items = c.items().into_iter().rev();
            let to = items.find_map(|mut item| self.renamed(&name, &mut item).ok()?);
            let read = match to {
                Some(to) => self.rename(&name, to)?,
                None => false,
            };
            if !read {
                self.skipped(statement, c.peek());
            }
            return Ok(());
        };
        let mut renamed = None;
        let keys = table.keys.len();
        let stated = table.unstated.clone();
        self.columns -= table.fields.len();
        for mut action in c.items() {
            if !statement.cut
                && let Ok(Some(to)) = self.renamed(&table.name, &mut action.clone())
            {
                renamed = Some(to);
                continue;
            }
            let first = action.peek().cloned();
            let read = match self.action(&name, &mut table, &mut action, only, self.line) {
                _ if statement.cut => Action::Below,
                read => read.unwrap_or(Action::Below),
            };
            if !matches!(read, Action::Read) {
                self.skipped(statement, first.as_ref());
            }
            if matches!(read, Action::Unknown | Action::Below) {
                table.unstated = Some(changed("ALTER TABLE", &table.name, self.line));
            }
            if matches!(read, Action::Below) && !only {
                table.spread = self.line;
            }
        }
        table.unstated = stated.or(table.unstated);
        self.columns += table.fields.len();
        self.index_keys(&name, table.keys.get(keys..).unwrap_or_default());
        self.tables.insert(name.clone(), table);
        if let Some(to) = renamed {
            self.rename(&name, to)?;
        }
        Ok(())
    }

    fn action(
        &mut self,
        name: &Name,
        table: &mut Table,
        c: &mut Cursor<'_, '_>,
        only: bool,
        line: usize,
    ) -> Read<Action> {
        // A partition takes its table's keys and foreign keys (`inherit`); what else changes in
        // the table's children is not followed.
        let below = if !only && self.children.contains_key(name) {
            Action::Below
        } else {
            Action::Read
        };
        if c.eat(&["ADD"]) {
            let (keys, foreign) = (table.keys.len(), table.foreign.len());
            let mut own = c.clone();
            if own.eat(&["CONSTRAINT"]) {
                let symbol = own.name()?;
                // `UNIQUE USING INDEX` is not read, but gives the index this name.
                if self.postgres() && own.has(&["USING", "INDEX"]) {
                    self.give(name, table, symbol);
                }
            }
            let null = (own.eat(&["NOT", "NULL"]) && !own.has(&["NOT", "VALID"]))
                || (own.is("PRIMARY") && table.kind != RelationKind::PartitionedTable);
            let only = usize::from(only && self.children.contains_key(name)) * line;
            let read = match self.constraint(table, c, only) {
                Ok(false) => {
                    let _ = c.eat(&["COLUMN"]);
                    let _ = c.eat(&["IF", "NOT", "EXISTS"]);
                    self.column(table, c, true).map(|()| false)
                }
                read => read,
            };
            // Before any return: a column's REFERENCES and a statement that is not read add some.
            self.number(&mut table.foreign[foreign..]);
            if !read? {
                return Ok(below);
            }
            let mut named = table.keys[keys..]
                .iter()
                .flat_map(plain)
                .chain(table.foreign[foreign..].iter().flat_map(|k| &k.columns));
            if table.unstated.is_none() && !named.all(|column| self.field(table, column).is_some())
            {
                return Err("a key names no column".to_owned());
            }
            return Ok(if null { below } else { Action::Read });
        }
        // `MODIFY name type ...` states the whole column again, in its place.
        if self.mysql() && c.eat(&["MODIFY"]) {
            let _ = c.eat(&["COLUMN"]);
            let column = c.clone().name()?;
            let Some(at) = table.places.remove(&self.place(&column)) else {
                return Ok(Action::Unknown);
            };
            // The last column stands in its place meanwhile. One that is not read stays as it was.
            let old = table.fields.swap_remove(at);
            let read = self.column(table, c, true);
            if read.is_err() {
                table.fields.push(old);
            }
            let last = table.fields.len() - 1;
            table.fields.swap(at, last);
            table.places.insert(self.place(&column), at);
            return read.map(|()| Action::Read);
        }
        if self.postgres() {
            if c.eat(&["ATTACH", "PARTITION"]) {
                let child = self.relation(c)?;
                if let Some(table) = self.tables.get_mut(&child) {
                    table.parents.push(name.clone());
                }
                self.join(name, &child, line);
                // FOR VALUES ... or DEFAULT
                c.at = c.tokens.len();
                return Ok(Action::Read);
            }
            if c.eat(&["DETACH", "PARTITION"]) {
                let child = self.relation(c)?;
                let line = self.changed_above((name, table), &child);
                self.leave(name, &child);
                if let Some(table) = self.tables.get_mut(&child) {
                    table.parents.retain(|parent| parent != name);
                    table.changed(line);
                }
                return Ok(Action::Idle);
            }
            if c.eat(&["INHERIT"]) {
                let parent = self.relation(c)?;
                self.join(&parent, name, line);
                table.parents.push(parent);
                return Ok(Action::Read);
            }
            if c.eat(&["NO", "INHERIT"]) {
                let parent = self.relation(c)?;
                let above = self.tables.get(&parent);
                let line = above.and_then(|above| self.changed_above((&parent, above), name));
                self.leave(&parent, name);
                table.parents.retain(|one| *one != parent);
                table.changed(line);
                return Ok(Action::Idle);
            }
            if c.eat(&["RENAME", "CONSTRAINT"]) {
                c.name()?;
                if c.eat(&["TO"]) {
                    let own = c.name()?;
                    self.give(name, table, own);
                }
                return Ok(Action::Below);
            }
            if c.eat(&["ALTER", "CONSTRAINT"]) || c.is("VALIDATE") {
                let validated = c.eat(&["VALIDATE", "CONSTRAINT"]);
                let own = c.name()?;
                let key = table.foreign.iter_mut().find(|k| k.name == own);
                let enforced = !c.eat(&["NOT", "ENFORCED"]);
                return Ok(match key {
                    Some(key) if validated || !enforced || c.eat(&["ENFORCED"]) => {
                        if validated {
                            key.valid = true;
                        } else {
                            (key.valid, key.enforced) = (enforced, enforced);
                        }
                        if table.kind == RelationKind::PartitionedTable {
                            let key = key.clone();
                            self.change_below(name, &key);
                        }
                        Action::Read
                    }
                    _ if validated || c.is("DEFERRABLE") || c.is("INITIALLY") || c.is("NOT") => {
                        Action::Idle
                    }
                    // `[NO] INHERIT` of a NOT NULL, or a constraint that the text does not name.
                    _ => Action::Below,
                });
            }
            if c.eat(&["ALTER"]) {
                let _ = c.eat(&["COLUMN"]);
                let column = c.name()?;
                let not_null = if c.eat(&["SET", "NOT", "NULL"]) {
                    true
                } else if c.eat(&["DROP", "NOT", "NULL"]) {
                    false
                } else if c.any(&["TYPE"]) || c.clone().eat(&["SET", "DATA"]) {
                    return Ok(Action::Below);
                } else {
                    // DEFAULT, IDENTITY, STATISTICS, STORAGE, COMPRESSION and options.
                    return Ok(Action::Idle);
                };
                let at = self.field(table, &column);
                return Ok(match at.and_then(|at| table.fields.get_mut(at)) {
                    Some(field) => {
                        (field.not_null, field.valid) = (not_null, true);
                        below
                    }
                    None => Action::Below,
                });
            }
            if c.any(&[
                "OWNER", "ENABLE", "DISABLE", "FORCE", "CLUSTER", "REPLICA", "SET", "RESET",
            ]) || c.eat(&["NO", "FORCE"])
            {
                return Ok(Action::Idle);
            }
        }
        if self.mysql() && c.any(&["DISABLE", "ENABLE", "AUTO_INCREMENT", "COMMENT"]) {
            return Ok(Action::Idle);
        }
        Ok(Action::Below)
    }

    /// Give each new foreign key the number of the table that it names.
    fn number(&mut self, foreign: &mut [Foreign]) {
        for key in foreign {
            let next = self.joined.len();
            key.number = *self.numbers.entry(self.fold(&key.to)).or_insert(next);
            if key.number == next {
                self.joined.push(next);
            }
        }
    }

    /// The partitions' foreign keys like `key` of their table are its parts: each is valid and
    /// enforced as it is.
    fn change_below(&mut self, name: &Name, key: &Foreign) {
        let mut passed: HashSet<Name> = HashSet::new();
        let mut open = vec![name.clone()];
        while let Some(name) = open.pop() {
            for child in self
                .children
                .get(&name)
                .into_iter()
                .flat_map(BTreeMap::keys)
            {
                if let Some(table) = self.tables.get_mut(child)
                    && passed.insert(child.clone())
                {
                    self.work += 1 + table.foreign.len();
                    for own in &mut table.foreign {
                        if (&own.columns, own.number, &own.referenced)
                            == (&key.columns, key.number, &key.referenced)
                        {
                            (own.valid, own.enforced) = (key.valid, key.enforced);
                        }
                    }
                    open.push(child.clone());
                }
            }
        }
    }

    /// Give each foreign key the last name of the table that it is to; one whose table PostgreSQL
    /// dropped went with it.
    fn follow(&mut self) {
        for n in (0..self.joined.len()).rev() {
            self.joined[n] = self.joined[self.joined[n]];
        }
        let names: HashMap<usize, (Name, Name)> = self
            .numbers
            .iter()
            .map(|(name, number)| {
                let own = self.tables.get(name).map_or(name, |table| &table.name);
                (self.joined[*number], (name.clone(), own.clone()))
            })
            .collect();
        let mut tables = std::mem::take(&mut self.tables);
        for table in tables.values_mut() {
            table.foreign.retain_mut(|key| {
                let number = self.joined.get(key.number);
                let last = number.and_then(|number| names.get(number));
                if let Some((name, own)) = last
                    && self.fold(&key.to) != *name
                {
                    key.to.clone_from(own);
                }
                last.is_some()
            });
        }
        self.tables = tables;
    }

    /// `child` is a partition or an inheritance child of `parent` from the line on.
    fn join(&mut self, parent: &Name, child: &Name, line: usize) {
        let children = self.children.entry(parent.clone()).or_default();
        children.entry(child.clone()).or_insert(line);
    }

    fn leave(&mut self, parent: &Name, child: &Name) {
        if let Some(children) = self.children.get_mut(parent)
            && children.remove(child).is_some()
            && children.is_empty()
        {
            self.children.remove(parent);
        }
    }

    /// The last line that changed `child` through its `parent`, or through a table above that,
    /// in a way that is not read.
    fn changed_above<'t>(
        &'t self,
        parent: (&'t Name, &'t Table),
        child: &'t Name,
    ) -> Option<usize> {
        let mut open = vec![(parent, child, 0)];
        let mut last = 0;
        for _ in 0..MAX_ABOVE {
            let Some(((name, table), child, from)) = open.pop() else {
                return Some(last).filter(|line| *line > 0);
            };
            let joined = self.children.get(name).and_then(|c| c.get(child));
            let from = joined.map_or(from, |line| from.max(*line));
            if table.spread >= from {
                last = last.max(table.spread);
            }
            let above = |parent| Some(((parent, self.tables.get(parent)?), name, from));
            open.extend(table.parents.iter().filter_map(above));
        }
        // More tables than are followed: any of them may have changed.
        Some(last.max(1))
    }

    /// Leave the columns unstated of each partition and inheritance child that a statement
    /// changed through its table: of those that it was a child of by then. The last statement
    /// goes first, so that each table is passed once.
    fn spread(&mut self) {
        let mut changes: Vec<(usize, Name)> = self
            .tables
            .iter()
            .filter(|(_, table)| table.spread > 0)
            .map(|(name, table)| (table.spread, name.clone()))
            .collect();
        changes.sort();
        let mut passed: HashSet<Name> = HashSet::new();
        for (line, name) in changes.into_iter().rev() {
            let mut open = vec![name];
            while let Some(parent) = open.pop() {
                for (child, from) in self.children.get(&parent).into_iter().flatten() {
                    if let Some(table) = self.tables.get_mut(child)
                        && *from <= line
                        && passed.insert(child.clone())
                    {
                        let why = changed("ALTER TABLE", &table.name, line);
                        table.unstated.get_or_insert(why);
                        open.push(child.clone());
                    }
                }
            }
        }
    }

    /// Give each partition the keys and foreign keys that PostgreSQL makes on it for those of its
    /// partitioned table, but for a key that `ONLY` put on the table when it had the partition.
    fn inherit(&mut self) -> Read<()> {
        let mut left = MAX_INHERITED;
        let mut passed: HashSet<Name> = HashSet::new();
        let mut open: Vec<Name> = self
            .tables
            .iter()
            .filter(|(_, table)| table.parents.is_empty())
            .map(|(name, _)| name.clone())
            .collect();
        while let Some(name) = open.pop() {
            let Some(parent) = self.tables.get(&name) else {
                continue;
            };
            if parent.kind != RelationKind::PartitionedTable {
                continue;
            }
            // A plain index is no key of a partition. Its name counts for that of a unique one, but
            // only where the columns begin alike: a long name is cut.
            let start = |key: &Key| key.columns().bytes().take(20).collect::<Vec<u8>>();
            let known = |key: &&Key| key.declared == Declared::Index && !key.expression();
            let unique = parent.keys.iter().filter(|k| k.unique);
            let starts: HashSet<Vec<u8>> = unique.filter(known).map(start).collect();
            let counts = |key: &&Key| key.unique || (known(key) && starts.contains(&start(key)));
            let keys: Vec<Key> = parent.keys.iter().filter(counts).cloned().collect();
            let foreign = parent.foreign.clone();
            let children = self.children.get(&name).into_iter().flatten();
            let children: Vec<_> = children.map(|(name, line)| (name.clone(), *line)).collect();
            for (child, from) in children {
                if !passed.insert(child.clone()) {
                    continue;
                }
                if let Some(mut table) = self.tables.remove(&child) {
                    let keys = keys.iter().filter(|k| k.only < from);
                    self.take(&mut table, keys, &foreign, &mut left)?;
                    self.worked()?;
                    self.tables.insert(child.clone(), table);
                }
                open.push(child);
            }
        }
        Ok(())
    }

    /// Add to a partition those of its table's `keys` and `foreign` keys that it has not.
    fn take<'k>(
        &mut self,
        table: &mut Table,
        keys: impl Iterator<Item = &'k Key>,
        foreign: &[Foreign],
        left: &mut usize,
    ) -> Read<()> {
        fn join(key: &Foreign) -> (&[String], &Name, &[String]) {
            (&key.columns, &key.to, &key.referenced)
        }
        // PostgreSQL attaches each index of the partition to one of the table's: a constraint's
        // to one of its kind, and any to a plain index.
        let mut own: HashMap<_, VecDeque<usize>> = HashMap::new();
        for (n, key) in table.keys.iter().enumerate() {
            own.entry((key.shape(), key.declared))
                .or_default()
                .push_back(n);
        }
        let mut missing: Vec<&Key> = Vec::new();
        for key in keys {
            let any = [Declared::Primary, Declared::Unique, Declared::Index];
            let kinds = any.into_iter().filter(|kind| match key.declared {
                Declared::Index => true,
                declared => *kind == declared,
            });
            let first = |kind| Some((*own.get(&(key.shape(), kind))?.front()?, kind));
            match kinds.filter_map(first).min_by_key(|(n, _)| *n) {
                Some((_, kind)) => {
                    if let Some(kept) = own.get_mut(&(key.shape(), kind)) {
                        kept.pop_front();
                    }
                }
                None => missing.push(key),
            }
        }
        let own: HashSet<_> = table.foreign.iter().map(join).collect();
        let foreign: Vec<&Foreign> = foreign.iter().filter(|k| !own.contains(&join(k))).collect();
        *left = left
            .checked_sub(missing.len() + foreign.len())
            .ok_or_else(|| {
                format!("partitions take more than {MAX_INHERITED} keys from their tables")
            })?;
        for key in missing {
            // PostgreSQL gives no second primary key.
            if key.declared == Declared::Primary
                && table.keys.iter().any(|k| k.declared == Declared::Primary)
            {
                continue;
            }
            let (parts, include) = (key.parts.clone(), key.include.clone());
            self.key(table, None, key.declared, parts, include, 0)?;
            if let Some(new) = table.keys.last_mut() {
                (new.partial, new.unique, new.nulls) = (key.partial, key.unique, key.nulls);
                new.deferred = key.deferred;
            }
        }
        for key in foreign {
            let mut key = key.clone();
            if table.names.contains_key(&key.name) {
                key.name = Self::made(table, &key.columns);
            }
            table.names.entry(key.name.clone()).or_default();
            table.foreign.push(key);
        }
        Ok(())
    }

    /// The tables with a foreign table among their descendants.
    fn over_foreign(&self) -> BTreeSet<Name> {
        let mut found = BTreeSet::new();
        let mut open: Vec<&Table> = self
            .tables
            .values()
            .filter(|t| t.kind == RelationKind::ForeignTable)
            .collect();
        while let Some(table) = open.pop() {
            for parent in &table.parents {
                if found.insert(parent.clone()) {
                    open.extend(self.tables.get(parent));
                }
            }
        }
        found
    }

    /// The keys that `ONLY` put on a partitioned table and that hold for all of its rows: each
    /// partition the dump attaches has its own index, itself valid, attached to the key's.
    fn covered(&self) -> BTreeSet<(&Name, &str)> {
        let mut children: HashMap<&Name, Vec<(&Name, &Table)>> = HashMap::new();
        for (name, table) in &self.tables {
            for parent in &table.parents {
                children.entry(parent).or_default().push((name, table));
            }
        }
        let above = self.attached.iter();
        let above = above.flat_map(|(parent, children)| children.iter().map(move |c| (c, parent)));
        let above: HashMap<&Name, &Name> = above.collect();
        // The keys of each partition that are attached to each index.
        let mut attached: HashMap<(&Name, &Name), Vec<&Key>> = HashMap::new();
        for (name, table) in self.tables.iter().filter(|_| !above.is_empty()) {
            for key in table.keys.iter().filter(|_| !table.parents.is_empty()) {
                if let Some(parent) = above.get(&(name.0.clone(), key.name.clone())) {
                    attached.entry((*parent, name)).or_default().push(key);
                }
            }
        }
        let mut covered: BTreeSet<(&Name, &str)> = BTreeSet::new();
        for _ in 0..MAX_PARTITION_DEPTH {
            let before = covered.len();
            for (name, table) in &self.tables {
                let Some(partitions) = children.get(name) else {
                    continue;
                };
                for key in table.keys.iter().filter(|k| k.only > 0) {
                    let index = (name.0.clone(), key.name.clone());
                    let whole = partitions.iter().all(|(child, table)| {
                        attached.get(&(&index, *child)).is_some_and(|keys| {
                            keys.iter().any(|k| {
                                table.kind != RelationKind::PartitionedTable
                                    || k.only == 0
                                    || covered.contains(&(*child, k.name.as_str()))
                            })
                        })
                    });
                    if whole {
                        covered.insert((name, &key.name));
                    }
                }
            }
            if covered.len() == before {
                break;
            }
        }
        covered
    }

    /// Give every key and foreign key the columns' own spelling, and the primary key's columns
    /// the NOT NULL that the server gives them.
    fn settle(&mut self) -> Read<()> {
        let (postgres, sqlite, duckdb) = (self.postgres(), self.sqlite(), self.duckdb());
        let mysql = self.mysql();
        let fold = |name: &str| {
            if postgres {
                name.to_owned()
            } else {
                name.to_ascii_lowercase()
            }
        };
        let primary: HashMap<Name, Vec<String>> = self
            .tables
            .iter()
            .filter_map(|(name, table)| {
                let key = table
                    .keys
                    .iter()
                    .find(|k| k.declared == Declared::Primary)?;
                Some((name.clone(), plain(key).cloned().collect()))
            })
            .collect();
        // Before the loop: it holds `tables`.
        let parents: HashMap<Name, Name> = self
            .tables
            .values()
            .flat_map(|table| &table.foreign)
            .map(|key| (key.to.clone(), self.fold(&key.to)))
            .collect();
        for table in self.tables.values_mut() {
            let name = table.name.clone();
            if table.unstated.is_some() {
                continue;
            }
            let fields: HashMap<String, String> = table
                .fields
                .iter()
                .map(|f| (fold(&f.name), f.name.clone()))
                .collect();
            let own = |column: &String| {
                fields.get(&fold(column)).cloned().ok_or_else(|| {
                    format!("a key of {}.{} names no column {column}", name.0, name.1)
                })
            };
            for key in &mut table.keys {
                for column in key.parts.iter_mut().filter_map(|(c, _)| c.as_mut()) {
                    *column = own(column)?;
                }
                if duckdb {
                    let columns: Vec<&str> = plain(key).map(String::as_str).collect();
                    let what = match key.declared {
                        Declared::Primary => "pkey",
                        _ => "key",
                    };
                    let columns = columns.join("_").to_ascii_lowercase();
                    key.name = format!("{}_{columns}_{what}", name.1);
                }
            }
            if table.foreign_ignored {
                table.foreign.clear();
            }
            for key in &mut table.foreign {
                key.columns = key.columns.iter().map(own).collect::<Read<_>>()?;
                if key.referenced.is_empty() && !sqlite {
                    let parent = parents.get(&key.to).and_then(|to| primary.get(to));
                    key.referenced = parent.cloned().unwrap_or_default();
                }
                if duckdb {
                    let columns = [key.columns.join("_"), key.referenced.join("_")].join("_");
                    key.name = format!("{}_{}_fkey", name.1, columns.to_ascii_lowercase());
                }
            }
            if !sqlite || table.without_rowid || (table.strict && !alias(table)) {
                let primary = table.keys.iter().find(|k| k.declared == Declared::Primary);
                let keyed: HashSet<&String> = primary.into_iter().flat_map(plain).collect();
                // MySQL makes a column NOT NULL for a later primary key alone.
                let null = |f: &&Field| f.null >= primary.map_or(usize::MAX, |key| key.line);
                let mut key = table.fields.iter().filter(|f| keyed.contains(&f.name));
                if mysql && let Some(field) = key.find(null) {
                    let (schema, table, column) = (&name.0, &name.1, &field.name);
                    return Err(format!(
                        "the column {column} of {schema}.{table} is NULL and in the primary key"
                    ));
                }
                for field in &mut table.fields {
                    field.not_null |= keyed.contains(&field.name);
                }
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Snapshot, DraftError> {
        self.spread();
        self.follow();
        self.inherit()
            .and_then(|()| self.settle())
            .map_err(|what| not_admitted(format!("The schema dump is not read: {what}.")))?;
        let foreign = self.over_foreign();
        let covered = self.covered();
        let parents: BTreeSet<&Name> = self.tables.values().flat_map(|t| &t.parents).collect();
        let mut unstated = Vec::new();
        let mut keyed = false;
        for table in self.tables.values() {
            keyed |= table.unstated.is_none() && table.keys.iter().any(|k| k.unique);
            if let Some(why) = &table.unstated {
                unstated.push(Relation {
                    namespace: table.name.0.clone(),
                    name: table.name.1.clone(),
                    kind: table.kind,
                    columns: Vec::new(),
                    keys: Vec::new(),
                    foreign_keys: Vec::new(),
                    unreadable: Some((UNSTATED, why.clone())),
                });
            }
        }
        // One at a time: the facts of all tables together take gigabytes.
        let stated = self.tables.iter().filter(|(_, t)| t.unstated.is_none());
        let values = stated.map(|(name, table)| match self.dialect {
            "postgres" => postgres_facts(
                table,
                &self.enums,
                parents.contains(name),
                foreign.contains(name),
                &|key| covered.contains(&(name, key.name.as_str())),
            ),
            "mysql" => mysql_facts(table),
            "duckdb" => duckdb_facts(table),
            _ => sqlite_facts(table),
        });
        let mut review: Vec<Item> = self
            .unread
            .iter()
            .map(|(label, (count, lines))| {
                let lines: Vec<String> = lines.iter().map(usize::to_string).collect();
                Item::detail(
                    "ddl_statement_not_admitted",
                    format!(
                        "{label}: {count} statement{} not read, from line {}{}",
                        if *count == 1 { " is" } else { "s are" },
                        lines.join(", "),
                        if *count > lines.len() { ", ..." } else { "" },
                    ),
                )
            })
            .collect();
        if self.postgres() && keyed {
            review.push(Item::detail(
                "source_key_unproven",
                "the dump is read as the whole database: a key does not cover the rows of an \
                 inheritance child or a partition that the dump leaves out, as pg_dump -t does",
            ));
        }
        let mut snapshot = assemble(self.dialect, Vec::new(), values, unstated, review)
            .map_err(|error| not_admitted(error.message()))?;
        // The catalogs of the two do not give it, so a snapshot has no member for it.
        if matches!(self.dialect, "duckdb" | "sqlite") {
            for relation in &mut snapshot.relations {
                let name = (relation.namespace.clone(), relation.name.clone());
                let fields = self
                    .tables
                    .get(&self.fold(&name))
                    .map_or(&[][..], |table| &table.fields);
                for column in &mut relation.columns {
                    let stated = fields.iter().find(|f| f.name == column.name);
                    let stated = stated.and_then(|f| f.collation.as_ref());
                    column.collation = stated.map(|(_, name)| name.clone());
                }
            }
        }
        Ok(snapshot)
    }
}

/// `labels` after the `ADD VALUE` or `RENAME VALUE` that `c` holds; None for any other change.
fn changed_labels(mut labels: Vec<String>, c: &mut Cursor<'_, '_>) -> Option<Vec<String>> {
    let place = |labels: &[String], label: String| labels.iter().position(|item| *item == label);
    if c.eat(&["RENAME", "VALUE"]) {
        let at = place(&labels, c.label()?)?;
        let label = c.eat(&["TO"]).then(|| c.label())??;
        *labels.get_mut(at)? = label;
        return Some(labels);
    }
    if !c.eat(&["ADD", "VALUE"]) {
        return None;
    }
    let exists = c.eat(&["IF", "NOT", "EXISTS"]);
    let label = c.label()?;
    if labels.contains(&label) {
        return exists.then_some(labels);
    }
    let at = if c.eat(&["BEFORE"]) {
        place(&labels, c.label()?)?
    } else if c.eat(&["AFTER"]) {
        place(&labels, c.label()?)? + 1
    } else {
        labels.len()
    };
    labels.insert(at, label);
    Some(labels)
}

/// The schemas of a `search_path`; `"$user"` stands for none.
fn schemas(path: &str) -> Vec<String> {
    let path = path.split(',').map(|name| name.trim().trim_matches('"'));
    path.filter(|name| !matches!(*name, "" | "$user"))
        .map(str::to_owned)
        .collect()
}

/// The columns of a foreign key's list.
fn names(list: &Cursor<'_, '_>) -> Read<Vec<String>> {
    list.items()
        .iter_mut()
        .map(|item| {
            // PostgreSQL's `FOREIGN KEY (id, PERIOD valid_at)`; its range has no storage.
            if item.folds && item.tokens.len() > 1 {
                item.eat(&["PERIOD"]);
            }
            let name = item.name()?;
            match item.peek() {
                None => Ok(name),
                Some(_) => Err(format!(
                    "a list of columns is not read from {}",
                    item.rest()
                )),
            }
        })
        .collect()
}

/// The columns in PostgreSQL's name for an index: one that repeats has a number.
fn joined<'k>(columns: impl Iterator<Item = &'k String>) -> String {
    let mut found: Vec<String> = Vec::new();
    // An index has 32 columns at most.
    for column in columns.take(32) {
        let mut own = column.clone();
        let mut n = 0;
        while found.contains(&own) {
            n += 1;
            own = format!("{column}{n}");
        }
        found.push(own);
    }
    found.join("_")
}

/// The first `most` bytes of a name, or one to three less where a character ends after them.
fn cut(text: &str, most: usize) -> &str {
    let mut end = most.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or_default()
}

/// PostgreSQL's name for a key or foreign key: the names of the table `own` and of the columns, the
/// longer one cut first, so that the whole has 63 bytes, what the key is and a number.
fn named(own: &str, columns: &str, what: &str, n: &str) -> String {
    let gap = if columns.is_empty() { "" } else { "_" };
    let room = MOST.saturating_sub(what.len() + n.len() + 1 + gap.len());
    let (mut first, mut second) = (own.len().min(MOST), columns.len().min(MOST));
    while first + second > room {
        if first > second {
            first -= 1;
        } else {
            second -= 1;
        }
    }
    let (first, second) = (cut(own, first), cut(columns, second));
    format!("{first}{gap}{second}_{what}{n}")
}

/// Why the columns of a table that an `ALTER TABLE` changed are not stated.
fn changed(what: &str, name: &Name, line: usize) -> String {
    format!(
        "the {what} at line {} changes {}.{} in a way that is not read",
        line >> NTH,
        name.0,
        name.1
    )
}

/// Why a table states no columns that has the name of a temporary relation, or an index with one.
fn shared(name: &Name) -> String {
    format!(
        "{}.{}, or an index of it, has the name of a temporary table, view or index too, and a \
         statement may change either",
        name.0, name.1
    )
}

/// `[TEMP] TABLE name AS` for PostgreSQL's `SELECT ... INTO [TEMP] [TABLE] name ...`, which makes
/// the table that a `CREATE TABLE name AS SELECT ...` makes.
fn into<'a>(c: &Cursor<'_, 'a>) -> Option<Vec<Token<'a>>> {
    let mut c = c.clone();
    while c.mark('(') {}
    if !c.any(&["SELECT", "WITH"]) || !c.seek(&["SELECT"]) {
        return None;
    }
    while c.seek(&["INTO"]) {
        // `AS into` and `t.into` are names.
        let before = c.tokens.get(c.at.checked_sub(2)?)?;
        if before.is("AS") || *before == Token::Mark('.') {
            continue;
        }
        let start = c.at;
        while c.any(&["LOCAL", "GLOBAL", "TEMP", "TEMPORARY", "UNLOGGED"]) {
            c.at += 1;
        }
        let kind = &c.tokens[start..c.at];
        let _ = c.eat(&["TABLE"]);
        let name = c.at;
        c.qualified().ok()?;
        let name = &c.tokens[name..c.at];
        return Some([kind, &[Token::Word("TABLE")], name, &[Token::Word("AS")]].concat());
    }
    None
}

/// SQLite's rowid alias.
fn alias(table: &Table) -> bool {
    !table.without_rowid && integer_key(table)
}

/// Whether the primary key is one column declared INTEGER, without `PRIMARY KEY DESC` on it.
fn integer_key(table: &Table) -> bool {
    let Some(key) = table.keys.iter().find(|k| k.declared == Declared::Primary) else {
        return false;
    };
    let [(Some(column), _)] = &key.parts[..] else {
        return false;
    };
    !key.descending
        && table
            .fields
            .iter()
            .any(|f| f.name == *column && f.text.eq_ignore_ascii_case("INTEGER"))
}

fn int(n: usize) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX).into())
}

fn long(n: Option<i64>) -> Value {
    n.map_or(Value::Null, |n| Value::Int(n.into()))
}

fn text(t: Option<&str>) -> Value {
    t.map_or(Value::Null, string)
}

fn list<'a>(names: impl Iterator<Item = &'a String>) -> Value {
    Value::Array(names.map(|n| string(n)).collect())
}

fn columns(table: &Table, one: impl Fn(usize, &Field) -> Value) -> Value {
    let fields = table.fields.iter().enumerate();
    Value::Array(fields.map(|(i, f)| one(i, f)).collect())
}

fn plain(key: &Key) -> impl Iterator<Item = &String> {
    key.parts.iter().filter_map(|(column, _)| column.as_ref())
}

fn postgres_facts(
    table: &Table,
    enums: &HashMap<Name, Vec<String>>,
    children: bool,
    foreign: bool,
    covered: &dyn Fn(&Key) -> bool,
) -> Value {
    let name = &table.name;
    let partitioned = table.kind == RelationKind::PartitionedTable;
    let valid = |key: &Key| !(partitioned && key.only > 0) || covered(key);
    let fields = columns(table, |i, f| {
        let ColumnType::Postgres {
            oid,
            typmod,
            namespace,
            enumeration,
        } = &f.sql_type
        else {
            return Value::Null;
        };
        let of = (enumeration.as_ref())
            .and_then(|of| enums.get_key_value(&(of.schema.clone(), of.name.clone())));
        object([
            ("ordinal", int(i + 1)),
            ("name", string(&f.name)),
            ("type", string(&f.text)),
            ("type_oid", long(Some(*oid))),
            ("typmod", long(Some(*typmod))),
            (
                "type_name",
                string(if *oid == 1700 {
                    "numeric"
                } else {
                    of.map_or(&f.text, |(name, _)| &name.1)
                }),
            ),
            (
                "type_namespace",
                string(of.map_or(namespace, |(name, _)| &name.0)),
            ),
            ("type_type", string(if of.is_some() { "e" } else { "b" })),
            (
                "enum_labels",
                of.map_or(Value::Null, |(_, labels)| list(labels.iter())),
            ),
            (
                "collation",
                text(f.collation.as_ref().map(|c| c.1.as_str())),
            ),
            (
                "collation_namespace",
                text(f.collation.as_ref().map(|c| c.0.as_str())),
            ),
            (
                "collation_names",
                // The database's default has no name here.
                list(
                    (f.collation.iter())
                        .filter(|(schema, name)| schema == "pg_catalog" && name != "default")
                        .map(|(_, name)| name),
                ),
            ),
            ("not_null", Value::Bool(f.not_null)),
            ("not_null_valid", Value::Bool(f.not_null && f.valid)),
            ("not_null_no_inherit", Value::Bool(f.no_inherit)),
            ("identity", string("")),
            ("generated", string(if f.generated { "s" } else { "" })),
        ])
    });
    let mut constraints: Vec<(&str, Value)> = Vec::new();
    let mut indexes: Vec<(&str, Value)> = Vec::new();
    for key in table.keys.iter().filter(|k| k.unique) {
        if key.declared == Declared::Index {
            let expressions = key.parts.iter().any(|(c, _)| c.is_none());
            let name = match key.name.as_str() {
                "" => "an index that the text does not name",
                name => name,
            };
            indexes.push((
                name,
                object([
                    ("name", string(name)),
                    ("valid", Value::Bool(valid(key))),
                    ("partial", Value::Bool(key.partial)),
                    ("expressions", Value::Bool(expressions)),
                    ("columns", list(plain(key))),
                ]),
            ));
            continue;
        }
        let primary = key.declared == Declared::Primary;
        constraints.push((
            &key.name,
            object([
                ("name", string(&key.name)),
                ("type", string(if primary { "p" } else { "u" })),
                ("valid", Value::Bool(true)),
                ("enforced", Value::Bool(true)),
                ("index_valid", Value::Bool(valid(key))),
                ("columns", list(plain(key))),
                ("references", Value::Null),
            ]),
        ));
    }
    for key in &table.foreign {
        constraints.push((
            &key.name,
            object([
                ("name", string(&key.name)),
                ("type", string("f")),
                ("valid", Value::Bool(key.valid)),
                ("enforced", Value::Bool(key.enforced)),
                ("index_valid", Value::Null),
                ("columns", list(key.columns.iter())),
                (
                    "references",
                    object([
                        ("namespace", string(&key.to.0)),
                        ("name", string(&key.to.1)),
                        ("columns", list(key.referenced.iter())),
                    ]),
                ),
            ]),
        ));
    }
    // In the snapshot query's order.
    let sorted = |mut list: Vec<(&str, Value)>| {
        list.sort_by(|a, b| a.0.cmp(b.0));
        Value::Array(list.into_iter().map(|(_, value)| value).collect())
    };
    object([
        ("namespace", string(&name.0)),
        ("name", string(&name.1)),
        (
            "kind",
            string(match table.kind {
                RelationKind::PartitionedTable => "p",
                RelationKind::ForeignTable => "f",
                _ => "r",
            }),
        ),
        ("has_children", Value::Bool(children)),
        ("has_foreign_descendants", Value::Bool(foreign)),
        ("columns", fields),
        ("constraints", sorted(constraints)),
        ("unique_indexes", sorted(indexes)),
    ])
}

fn mysql_facts(table: &Table) -> Value {
    let name = &table.name;
    let fields = columns(table, |i, f| {
        let ColumnType::Mysql {
            data_type,
            column_type,
            max_characters,
            precision,
            scale,
            character_set,
            ..
        } = &f.sql_type
        else {
            return Value::Null;
        };
        object([
            ("ordinal", int(i + 1)),
            ("name", string(&f.name)),
            ("type", string(column_type)),
            ("data_type", string(data_type)),
            ("max_characters", long(*max_characters)),
            ("precision", long(*precision)),
            ("scale", long(*scale)),
            ("datetime_precision", Value::Null),
            ("character_set", text(character_set.as_deref())),
            (
                "collation",
                text(f.collation.as_ref().map(|c| c.1.as_str())),
            ),
            ("not_null", Value::Bool(f.not_null)),
            (
                "extra",
                string(match (f.generated, f.invisible) {
                    (false, false) => "",
                    (true, false) => "STORED GENERATED",
                    (false, true) => "INVISIBLE",
                    (true, true) => "STORED GENERATED INVISIBLE",
                }),
            ),
        ])
    });
    let mut indexes = Vec::new();
    for key in table.keys.iter().filter(|k| k.unique) {
        for (i, (column, prefix)) in key.parts.iter().enumerate() {
            indexes.push(object([
                ("name", string(&key.name)),
                ("position", int(i + 1)),
                ("column", text(column.as_deref())),
                ("prefix", long(prefix.then_some(1))),
                ("expression", Value::Bool(column.is_none())),
            ]));
        }
    }
    let mut foreign = Vec::new();
    for key in &table.foreign {
        for (i, (column, referenced)) in key.columns.iter().zip(&key.referenced).enumerate() {
            foreign.push(object([
                ("name", string(&key.name)),
                ("position", int(i + 1)),
                ("column", string(column)),
                (
                    "references",
                    object([
                        ("namespace", string(&key.to.0)),
                        ("name", string(&key.to.1)),
                        ("column", string(referenced)),
                    ]),
                ),
            ]));
        }
    }
    object([
        ("namespace", string(&name.0)),
        ("name", string(&name.1)),
        ("kind", string("BASE TABLE")),
        ("columns", fields),
        ("indexes", Value::Array(indexes)),
        ("foreign_keys", Value::Array(foreign)),
    ])
}

fn duckdb_facts(table: &Table) -> Value {
    let name = &table.name;
    let fields = columns(table, |i, f| {
        let ColumnType::Duckdb {
            precision, scale, ..
        } = &f.sql_type
        else {
            return Value::Null;
        };
        object([
            ("ordinal", int(i + 1)),
            ("name", string(&f.name)),
            ("type", string(&f.text)),
            ("not_null", Value::Bool(f.not_null)),
            ("precision", long(*precision)),
            ("scale", long(*scale)),
        ])
    });
    let constraint = |name: &str, kind: &str, columns: Value, references: Value| {
        object([
            ("name", string(name)),
            ("type", string(kind)),
            ("columns", columns),
            ("references", references),
        ])
    };
    let mut constraints = Vec::new();
    for key in &table.keys {
        let primary = key.declared == Declared::Primary;
        constraints.push(constraint(
            &key.name,
            if primary { "PRIMARY KEY" } else { "UNIQUE" },
            list(plain(key)),
            Value::Null,
        ));
    }
    for key in &table.foreign {
        constraints.push(constraint(
            &key.name,
            "FOREIGN KEY",
            list(key.columns.iter()),
            object([
                ("name", string(&key.to.1)),
                ("columns", list(key.referenced.iter())),
            ]),
        ));
    }
    object([
        ("namespace", string(&name.0)),
        ("name", string(&name.1)),
        ("kind", string("table")),
        ("columns", fields),
        ("constraints", Value::Array(constraints)),
    ])
}

fn sqlite_facts(table: &Table) -> Value {
    let name = &table.name;
    let primary = table.keys.iter().find(|k| k.declared == Declared::Primary);
    let fields = columns(table, |i, f| {
        let position = primary
            .and_then(|key| plain(key).position(|c| *c == f.name))
            .map_or(0, |n| n + 1);
        object([
            ("ordinal", int(i + 1)),
            ("name", string(&f.name)),
            ("type", string(&f.text)),
            ("not_null", Value::Bool(f.not_null)),
            ("primary_key_position", int(position)),
            ("hidden", int(usize::from(f.generated) * 2)),
        ])
    });
    // SQLite builds one index for each key but a rowid alias, once for the same columns, that of
    // an INTEGER PRIMARY KEY in a WITHOUT ROWID table last, and lists the newest first.
    let late = integer_key(table);
    let declared = |key: &&Key| {
        key.declared != Declared::Index && !(late && key.declared == Declared::Primary)
    };
    let last = primary.filter(|_| late && table.without_rowid);
    let made = table.keys.iter().filter(|k| k.declared == Declared::Index);
    let alias = alias(table);
    let mut seen: Vec<Vec<&String>> = Vec::new();
    let mut automatic = 0;
    let mut indexes = Vec::new();
    for key in table.keys.iter().filter(declared).chain(last).chain(made) {
        let declared = key.declared != Declared::Index;
        let columns: Vec<&String> = plain(key).collect();
        let keyed = !alias && primary.is_some_and(|p| plain(p).eq(plain(key)));
        let mut own = key.name.clone();
        if declared {
            if seen.contains(&columns) {
                continue;
            }
            seen.push(columns);
            automatic += 1;
            own = format!("sqlite_autoindex_{}_{automatic}", name.1);
        }
        indexes.push(object([
            ("name", string(&own)),
            ("unique", Value::Bool(key.unique)),
            (
                "origin",
                string(match key.declared {
                    Declared::Index => "c",
                    _ if keyed => "pk",
                    _ => "u",
                }),
            ),
            ("partial", Value::Bool(key.partial)),
            (
                "columns",
                Value::Array(key.parts.iter().map(|(c, _)| text(c.as_deref())).collect()),
            ),
        ]));
    }
    indexes.reverse();
    let mut foreign = Vec::new();
    for (id, key) in table.foreign.iter().rev().enumerate() {
        for (i, column) in key.columns.iter().enumerate() {
            foreign.push(object([
                ("id", int(id)),
                ("position", int(i)),
                ("column", string(column)),
                (
                    "references",
                    object([
                        ("name", string(&key.to.1)),
                        ("column", text(key.referenced.get(i).map(String::as_str))),
                    ]),
                ),
            ]));
        }
    }
    object([
        ("namespace", string(&name.0)),
        ("name", string(&name.1)),
        ("kind", string("table")),
        ("strict", Value::Bool(table.strict)),
        ("without_rowid", Value::Bool(table.without_rowid)),
        ("columns", fields),
        ("indexes", Value::Array(indexes)),
        ("foreign_keys", Value::Array(foreign)),
    ])
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)] // tests
mod tests {
    use super::*;

    /// Each relation as `name(column type!, ...) key(columns) key?(columns) foreign(columns)
    /// -> parent`, `!` for a column that holds no NULL and `?` for a key that proves nothing.
    fn read(dialect: &str, text: &str) -> Result<Vec<String>, String> {
        let snapshot = read_dump(text.as_bytes(), dialect).map_err(|e| e.message)?;
        Ok(snapshot
            .relations
            .iter()
            .map(|r| {
                let columns: Vec<String> = r
                    .columns
                    .iter()
                    .map(|c| {
                        format!(
                            "{} {}{}",
                            c.name,
                            c.type_text,
                            ["", "!"][usize::from(c.not_null)]
                        )
                    })
                    .collect();
                let mut text = format!("{}({})", r.name, columns.join(", "));
                for key in &r.keys {
                    let doubt = key.unproven.map_or("", |_| "?");
                    text += &format!(" {}{doubt}({})", key.name, key.columns.join(", "));
                }
                for key in &r.foreign_keys {
                    let doubt = key.unproven.map_or("", |_| "?");
                    let columns = key.columns.join(", ");
                    text += &format!(" {}{doubt}({columns}) -> {}", key.name, key.relation);
                }
                text
            })
            .collect())
    }

    #[test]
    fn a_partitioned_tables_key_holds_when_each_partition_has_its_own() {
        let text = "CREATE TABLE p (a bigint NOT NULL) PARTITION BY RANGE (a);
            CREATE TABLE p1 (a bigint NOT NULL);
            CREATE TABLE p2 (a bigint NOT NULL);
            ALTER TABLE ONLY p ATTACH PARTITION p1 FOR VALUES FROM (0) TO (9);
            ALTER TABLE ONLY p ATTACH PARTITION p2 FOR VALUES FROM (9) TO (99);
            ALTER TABLE ONLY p ADD CONSTRAINT pk PRIMARY KEY (a);
            ALTER TABLE ONLY p1 ADD CONSTRAINT pk1 PRIMARY KEY (a);
            ALTER TABLE ONLY p2 ADD CONSTRAINT pk2 PRIMARY KEY (a);
            ALTER INDEX pk ATTACH PARTITION pk1;\n";
        let half = read("postgres", text).unwrap();
        assert_eq!(half[0], "p(a bigint!) pk?(a)");
        let whole = format!("{text}ALTER INDEX pk ATTACH PARTITION pk2;");
        assert_eq!(read("postgres", &whole).unwrap()[0], "p(a bigint!) pk(a)");
    }

    #[test]
    fn the_server_names_a_key_that_the_text_does_not() {
        assert_eq!(
            read(
                "postgres",
                "CREATE TABLE t (a int PRIMARY KEY, b int UNIQUE, c int, UNIQUE (b, c), UNIQUE (c, b));",
            )
            .unwrap(),
            ["t(a integer!, b integer, c integer) t_b_c_key(b, c) t_b_key(b) t_c_b_key(c, b) t_pkey(a)"]
        );
        // DuckDB writes the columns' names in lower case, but not the table's.
        assert_eq!(
            read(
                "duckdb",
                "CREATE TABLE T (Mixed BIGINT PRIMARY KEY, b TIMESTAMP(6), UNIQUE (b, Mixed));",
            )
            .unwrap(),
            ["T(Mixed BIGINT!, b TIMESTAMP) T_mixed_pkey(Mixed) T_b_mixed_key(b, Mixed)"]
        );
    }

    /// Without a rowid the index of an INTEGER PRIMARY KEY comes after the others, or is the one
    /// that a UNIQUE on the same column has.
    #[test]
    fn sqlite_numbers_its_automatic_indexes() {
        assert_eq!(
            read(
                "sqlite",
                "CREATE TABLE a (id INTEGER PRIMARY KEY, n TEXT UNIQUE) STRICT;
                CREATE TABLE b (id INTEGER PRIMARY KEY, n TEXT UNIQUE) STRICT, WITHOUT ROWID;
                CREATE TABLE c (n TEXT PRIMARY KEY, id INT UNIQUE) STRICT, WITHOUT ROWID;
                CREATE TABLE d (id [integer] UNIQUE, n \"TEXT\" UNIQUE, PRIMARY KEY (id)) STRICT, WITHOUT ROWID;",
            )
            .unwrap(),
            [
                "a(id INTEGER!, n TEXT) PRIMARY KEY(id) sqlite_autoindex_a_1(n)",
                "b(id INTEGER!, n TEXT) PRIMARY KEY(id) sqlite_autoindex_b_1(n)",
                "c(n TEXT!, id INT) PRIMARY KEY(n) sqlite_autoindex_c_2(id)",
                "d(id INTEGER!, n TEXT) PRIMARY KEY(id) sqlite_autoindex_d_2(n)",
            ]
        );
    }

    #[test]
    fn a_column_of_duckdb_or_sqlite_names_its_collation() {
        for (dialect, clause, named) in [
            ("duckdb", "COLLATE nocase.\"DE\"", "nocase.DE"),
            ("sqlite", "COLLATE nocase", "nocase"),
        ] {
            let table = |clause: &str| {
                let text = format!("CREATE TABLE Part (a TEXT {clause} NOT NULL);");
                read_dump(text.as_bytes(), dialect).unwrap()
            };
            let collation = |of: &[&str]| {
                let inputs = of.iter().enumerate().map(|(position, c)| {
                    let label = (*c).to_owned();
                    (crate::draft::InputPath { label, position }, table(c))
                });
                let merged = crate::draft::merge(inputs.collect()).map_err(|e| e.kind)?;
                Ok::<_, &str>(merged.unwrap().relations[0].columns[0].collation.clone())
            };
            assert_eq!(collation(&[""]), Ok(None));
            for of in [&[clause][..], &[clause, ""], &["", clause]] {
                assert_eq!(collation(of), Ok(Some(named.to_owned())), "{of:?}");
            }
            // The engines read a collation's name without regard to letter case.
            let same = [clause, &clause.to_ascii_uppercase()];
            assert_eq!(collation(&same), Ok(Some(named.to_owned())));
            let two = [clause, "COLLATE rtrim"];
            assert_eq!(collation(&two), Err("draft_input_mismatch"));
        }
    }

    #[test]
    fn postgres_keeps_a_table_without_columns() {
        let dump = "CREATE TABLE none (\n);\nCREATE TABLE t (a int);";
        assert_eq!(read("postgres", dump).unwrap(), ["none()", "t(a integer)"]);
        assert!(read("duckdb", dump).is_err());
    }

    #[test]
    fn postgres_numeric_scales_use_the_catalog_typmod() {
        // The contract leaves the digits open, so only the column records the signed scale.
        // extra.edge.nn in snapshot.postgres.json has typmod 329730.
        for (written, canonical, typmod) in [
            ("numeric(5,-2)", "numeric(5,-2)", 329_730),
            ("DECIMAL(5, -1)", "numeric(5,-1)", 329_731),
            ("dec(1,-1000)", "numeric(1,-1000)", 66_588),
            (
                "pg_catalog.numeric(1000,-1000)",
                "numeric(1000,-1000)",
                65_537_052,
            ),
            (r#""pg_catalog"."numeric"(5,-2)"#, "numeric(5,-2)", 329_730),
            ("numeric(1000,1000)", "numeric(1000,1000)", 65_537_004),
            ("numeric(5,2)", "numeric(5,2)", 327_686),
            ("dec", "numeric", -1),
        ] {
            let (text, column) = named_type("postgres", written);
            assert_eq!(text, canonical, "{written}");
            assert_eq!(
                column,
                ColumnType::Postgres {
                    oid: 1700,
                    typmod,
                    namespace: "pg_catalog".to_owned(),
                    enumeration: None,
                },
                "{written}"
            );
        }
    }

    #[test]
    fn a_type_without_a_storage_keeps_the_catalogs_words() {
        for (dialect, text) in [
            ("duckdb", "STRUCT(x BIGINT, \"y z\" DECIMAL(12,2)[])"),
            ("duckdb", "ENUM('a,b', 'c''d')"),
            ("duckdb", "TIMESTAMP WITH TIME ZONE"),
            ("postgres", "interval day to second(3)"),
            ("mysql", "enum('a','b')"),
            ("mysql", "bigint(20) unsigned zerofill"),
        ] {
            assert_eq!(named_type(dialect, text).0, text);
        }
        // MySQL takes an unstated character set from the database, which the text does not show.
        assert_eq!(
            read(
                "mysql",
                "USE d; CREATE TABLE t (a varchar(5), b TEXT CHARSET utf8mb4, c TEXT(100));"
            )
            .unwrap(),
            [
                "t(a varchar(5) without a stated character set, b text, c text(100) without a \
                 stated character set)"
            ]
        );
    }

    /// The words behind the parentheses, as pg_dump writes `timestamp(3) with time zone`, belong to
    /// the type.
    #[test]
    fn a_dump_states_the_places_of_each_time() {
        for (dialect, written, text, storage) in [
            (
                "postgres",
                "timestamp without time zone",
                "",
                "pg_timestamp 6",
            ),
            (
                "postgres",
                "timestamp(3) without time zone",
                "",
                "pg_timestamp 3",
            ),
            (
                "postgres",
                "timestamp with time zone",
                "",
                "pg_timestamptz 6",
            ),
            (
                "postgres",
                "timestamp(6) with time zone",
                "",
                "pg_timestamptz 6",
            ),
            (
                "postgres",
                "timestamp(0) with time zone",
                "",
                "pg_timestamptz 0",
            ),
            (
                "postgres",
                "timestamptz(3)",
                "timestamp(3) with time zone",
                "pg_timestamptz 3",
            ),
            ("postgres", "timestamp(7) with time zone", "", ""),
            ("postgres", "time(3) with time zone", "", ""),
            ("mysql", "datetime", "", "my_datetime 0"),
            ("mysql", "datetime(3)", "", "my_datetime 3"),
            ("mysql", "timestamp", "", "my_timestamp 0"),
            ("mysql", "timestamp(6)", "", "my_timestamp 6"),
            ("mysql", "time(6)", "", ""),
            (
                "duckdb",
                "TIMESTAMP WITH TIME ZONE",
                "",
                "arrow_timestamp_us_utc",
            ),
            (
                "duckdb",
                "timestamptz",
                "TIMESTAMP WITH TIME ZONE",
                "arrow_timestamp_us_utc",
            ),
        ] {
            let (named, sql_type) = named_type(dialect, written);
            assert_eq!(named, if text.is_empty() { written } else { text });
            let found = storages(&sql_type).first().map(|(storage, _)| {
                let places = storage
                    .fractional_seconds
                    .map(|places| format!(" {places}"));
                format!("{}{}", storage.kind, places.unwrap_or_default())
            });
            assert_eq!(found.unwrap_or_default(), storage, "{dialect} {written}");
        }
    }

    /// MySQL 5.7 writes the widths, and 8.4 takes them.
    #[test]
    fn a_width_changes_no_integer_and_no_year() {
        for (written, storage) in [
            ("tinyint(4)", "my_tinyint"),
            ("int(10) unsigned", "my_uint"),
            ("bigint(20) unsigned zerofill", "my_ubigint"),
            ("year", "my_year"),
            ("year(4)", "my_year"),
            ("year(2)", ""),
        ] {
            let (_, sql_type) = named_type("mysql", written);
            let found = storages(&sql_type).first().map(|(storage, _)| storage.kind);
            assert_eq!(found.unwrap_or_default(), storage, "{written}");
        }
    }

    /// Neither a NULL of an earlier statement nor a DEFAULT NULL before another DEFAULT keeps MySQL
    /// from making a primary key of the column.
    #[test]
    fn a_primary_key_takes_a_column_that_said_null() {
        let dump = "USE d; CREATE TABLE t (a int NULL, b int DEFAULT NULL); \
                    ALTER TABLE t ADD PRIMARY KEY (a, b); \
                    CREATE TABLE u (a int DEFAULT NULL DEFAULT 1 PRIMARY KEY);";
        assert_eq!(
            read("mysql", dump).unwrap(),
            ["t(a int!, b int!) PRIMARY(a, b)", "u(a int!) PRIMARY(a)"]
        );
    }

    #[test]
    fn what_no_server_takes_is_refused() {
        for (dialect, text, what) in [
            (
                "postgres",
                "CREATE TABLE t (a int PRIMARY KEY, b int, PRIMARY KEY (b));",
                "second primary key",
            ),
            ("postgres", "CREATE TABLE t (a int, a text);", ""),
            (
                "postgres",
                "CREATE TABLE t (a int, UNIQUE (z));",
                "names no column z",
            ),
            ("postgres", "CREATE TABLE t (a);", ""),
            ("duckdb", "CREATE TABLE t (a INTEGER,, b INTEGER);", ""),
            (
                "postgres",
                "CREATE TABLE t (a int NOT NULL NULL);",
                "a is NULL and NOT NULL",
            ),
            (
                "postgres",
                "CREATE TABLE t (a int NULL PRIMARY KEY);",
                "a is NULL and NOT NULL",
            ),
            (
                "postgres",
                "CREATE TABLE t (a serial NULL);",
                "a is NULL and NOT NULL",
            ),
            (
                "mysql",
                "USE d; CREATE TABLE t (a int NULL NOT NULL PRIMARY KEY);",
                "a of d.t is NULL and in the primary key",
            ),
            (
                "mysql",
                "USE d; CREATE TABLE t (a int DEFAULT NULL, PRIMARY KEY (A));",
                "a of d.t is NULL and in the primary key",
            ),
            (
                "mysql",
                "USE d; CREATE TABLE t (a int PRIMARY KEY); ALTER TABLE t MODIFY a int NULL;",
                "a of d.t is NULL and in the primary key",
            ),
        ] {
            let error = read(dialect, text).unwrap_err();
            assert!(error.contains(what), "{text}: {error}");
        }
        // A type that MySQL does not know has none of its storages.
        for text in [
            "int identity",
            "int(3,4)",
            "decimal(65,31)",
            "int(256)",
            "double(0,0)",
            "double(10,31)",
            "double(5,6)",
            "double(256,2)",
            "blob(4294967296)",
            "text(4294967296)",
            "bigint asc",
            "tinyint(1) desc",
        ] {
            let sql_type = named_type("mysql", text).1;
            assert!(storages(&sql_type).is_empty(), "{text}");
        }
        for (text, kind) in [
            ("double(255,30)", "my_double"),
            ("blob(4294967295)", "my_blob"),
            ("int(255)", "my_int"),
        ] {
            let sql_type = named_type("mysql", text).1;
            assert_eq!(storages(&sql_type)[0].0.kind, kind, "{text}");
        }
        let read = read(
            "mysql",
            "USE d; CREATE TABLE t (a TEXT(63), b TEXT(64), c TEXT(16384), d TEXT(4194304)) \
             CHARSET utf8mb4;",
        );
        assert_eq!(
            read.unwrap(),
            ["t(a tinytext, b text, c mediumtext, d longtext)"]
        );
    }

    #[test]
    fn postgres_partitions_take_their_tables_keys() {
        let dump = |last: &str| {
            let text = "CREATE TABLE parent (id bigint PRIMARY KEY);
                CREATE TABLE t (id bigint NOT NULL, a bigint) PARTITION BY RANGE (id);
                CREATE TABLE t1 (id bigint NOT NULL, a bigint);
                ALTER TABLE t ATTACH PARTITION t1 DEFAULT;";
            read("postgres", &format!("{text}{last}")).map(|found| found[2..].join("; "))
        };
        // pg_dump writes a foreign key on the partitioned table alone.
        assert_eq!(
            dump("ALTER TABLE t ADD CONSTRAINT f FOREIGN KEY (a) REFERENCES parent(id);").unwrap(),
            "t1(id bigint!, a bigint) f(a) -> parent"
        );
        assert_eq!(
            dump("ALTER TABLE t ADD PRIMARY KEY (id), ADD UNIQUE (id, a);").unwrap(),
            "t1(id bigint!, a bigint) t1_id_a_key(id, a) t1_pkey(id)"
        );
        // It has the same key already, and one that another name's partition does not take.
        assert_eq!(
            dump(
                "CREATE UNIQUE INDEX own ON t1 (id);
                CREATE UNIQUE INDEX i ON t (id);
                CREATE UNIQUE INDEX j ON ONLY t (id, a);"
            )
            .unwrap(),
            "t1(id bigint!, a bigint) own(id)"
        );
        // A partition of a partition; dropping the table drops both.
        let deep = "CREATE TABLE t2 (id bigint NOT NULL, a bigint) PARTITION BY RANGE (id);
            ALTER TABLE t ATTACH PARTITION t2 FOR VALUES FROM (0) TO (9);
            CREATE TABLE t3 (id bigint NOT NULL, a bigint);
            ALTER TABLE t2 ATTACH PARTITION t3 DEFAULT;
            CREATE UNIQUE INDEX i ON t (id);";
        assert_eq!(
            dump(deep).unwrap(),
            "t1(id bigint!, a bigint) t1_id_idx(id); t2(id bigint!, a bigint) t2_id_idx(id); \
             t3(id bigint!, a bigint) t3_id_idx(id)"
        );
        let dropped = format!("CREATE TABLE a (b int); {deep} DROP TABLE t;");
        assert_eq!(dump(&dropped).unwrap(), "");
        let many: String = (0..200)
            .map(|n| {
                format!(
                    "CREATE TABLE p{n} (id bigint, a bigint); ALTER TABLE t ATTACH PARTITION p{n} \
                     FOR VALUES IN ({n});"
                )
            })
            .chain((0..600).map(|_| "ALTER TABLE t ADD UNIQUE (id);".to_owned()))
            .collect();
        assert!(dump(&many).unwrap_err().contains("100000 keys"));
    }

    /// What a statement changes of a table is read, or the table's columns are not stated.
    #[test]
    fn an_alter_table_is_read_or_leaves_the_columns_unstated() {
        let whole = "t(a integer!, b integer) t_b_key(b) f(b) -> parent; \
                     t1(a integer!, b integer) f(b) -> parent";
        for (alter, found) in [
            ("ALTER TABLE t SET (fillfactor = 70)", whole),
            (
                "ALTER TABLE t ADD CONSTRAINT c CHECK (a > 1) NOT VALID",
                whole,
            ),
            ("ALTER TABLE ONLY t ALTER COLUMN a SET DEFAULT 1", whole),
            (
                "ALTER TABLE t ALTER CONSTRAINT f NOT ENFORCED",
                "t(a integer!, b integer) t_b_key(b) f?(b) -> parent; \
                 t1(a integer!, b integer) f?(b) -> parent",
            ),
            ("ALTER TABLE t ALTER CONSTRAINT f DEFERRABLE", whole),
            (
                "ALTER TABLE t1 SET SCHEMA zoo",
                "t(a integer!, b integer) t_b_key(b) f(b) -> parent; \
                 t1(a integer!, b integer) f(b) -> parent",
            ),
            (
                "ALTER TABLE t RENAME TO z",
                "t1(a integer!, b integer) f(b) -> parent; \
                 z(a integer!, b integer) t_b_key(b) f(b) -> parent",
            ),
            // Without ONLY these change the partition too.
            ("ALTER TABLE t ALTER COLUMN a DROP NOT NULL", "t(); t1()"),
            (
                "ALTER TABLE t ALTER COLUMN b TYPE numeric(10,2)",
                "t(); t1()",
            ),
            ("ALTER TABLE t ADD COLUMN z date", "t(); t1()"),
            ("ALTER TABLE t ADD CONSTRAINT n NOT NULL b", "t(); t1()"),
            ("ALTER TABLE t RENAME COLUMN a TO c", "t(); t1()"),
            (
                "ALTER TABLE ONLY t ALTER COLUMN b SET NOT NULL",
                "t(a integer!, b integer!) t_b_key(b) f(b) -> parent; \
                 t1(a integer!, b integer) f(b) -> parent",
            ),
            // The partition was made after the change, or is none any more.
            (
                "ALTER TABLE t DETACH PARTITION t1;\nALTER TABLE t ADD COLUMN z date",
                "t(a integer!, b integer, z date) t_b_key(b) f(b) -> parent; \
                 t1(a integer!, b integer)",
            ),
            (
                "ALTER TABLE t ADD COLUMN z date;\nALTER TABLE t DETACH PARTITION t1",
                "t(); t1()",
            ),
            (
                "ALTER TABLE t ADD COLUMN z date;\nALTER TABLE t DETACH PARTITION t1;
                 ALTER TABLE t ATTACH PARTITION t1 DEFAULT",
                "t(); t1()",
            ),
            // A key that names no column leaves its table alone, not the whole text.
            (
                "ALTER TABLE ONLY t1 ADD UNIQUE (nope)",
                "t(a integer!, b integer) t_b_key(b) f(b) -> parent; t1()",
            ),
            ("CREATE UNIQUE INDEX i ON t1 (nope)", whole),
            (
                "ALTER TABLE ONLY t1 ALTER COLUMN nope SET NOT NULL",
                "t(a integer!, b integer) t_b_key(b) f(b) -> parent; t1()",
            ),
        ] {
            let text = format!(
                "CREATE TABLE parent (id int PRIMARY KEY);
                CREATE TABLE t (a int NOT NULL, b int) PARTITION BY LIST (a);
                CREATE TABLE t1 (a int NOT NULL, b int);
                ALTER TABLE t ATTACH PARTITION t1 DEFAULT;
                ALTER TABLE ONLY t ADD UNIQUE (b);
                ALTER TABLE t ADD CONSTRAINT f FOREIGN KEY (b) REFERENCES parent (id);
                {alter};"
            );
            let found_now = read("postgres", &text).unwrap()[1..].join("; ");
            // The key that ONLY gave the table waits for the partition's.
            assert_eq!(found_now, found.replace("t_b_key(", "t_b_key?("), "{alter}");
        }
    }

    /// A change goes down to a partition's partitions, and a table that leaves keeps it.
    #[test]
    fn a_table_that_leaves_its_parent_keeps_what_changed_before() {
        let read = |text: &str| {
            let text = format!(
                "CREATE TABLE p (a int) PARTITION BY LIST (a);
                CREATE TABLE m (a int) PARTITION BY LIST (a);
                CREATE TABLE l (a int); CREATE TABLE n (a int);
                ALTER TABLE p ATTACH PARTITION m DEFAULT;
                {text}"
            );
            read("postgres", &text).unwrap().join("; ")
        };
        let attach = "ALTER TABLE m ATTACH PARTITION l DEFAULT;\n";
        let change = "ALTER TABLE p ADD COLUMN z date;\n";
        let leave = "ALTER TABLE m DETACH PARTITION l;\n";
        let kept = "l(a integer); m(); n(a integer); p()";
        let changed = "l(); m(); n(a integer); p()";
        assert_eq!(read(&format!("{attach}{change}{leave}")), changed);
        assert_eq!(read(&format!("{attach}{leave}{change}")), kept);
        assert_eq!(read(&format!("{change}{attach}{leave}")), kept);
        // The partition of a table that leaves, and an inheritance child.
        let above = "ALTER TABLE p DETACH PARTITION m;\n";
        assert_eq!(read(&format!("{attach}{change}{above}")), changed);
        assert_eq!(read(&format!("{change}{above}{attach}")), kept);
        let child = "ALTER TABLE n INHERIT l;\nALTER TABLE l ADD COLUMN z date;\n";
        let leave = "ALTER TABLE n NO INHERIT l;\n";
        let found = read(&format!("{child}{leave}"));
        assert_eq!(found, "l(); m(a integer); n(); p(a integer)");
        // More tables above it than are followed.
        let deep: String = (0..300)
            .map(|n| {
                format!(
                    "CREATE TABLE d{n} (a int); ALTER TABLE d{n} INHERIT {};\n",
                    match n {
                        0 => "p".to_owned(),
                        n => format!("d{}", n - 1),
                    }
                )
            })
            .collect();
        let found = read(&format!("{deep} ALTER TABLE d299 NO INHERIT d298;"));
        assert!(found.contains("d298(a integer); d299(); "), "{found}");
    }

    /// `ONLY` leaves an index waiting for the partitions that the table has.
    #[test]
    fn only_waits_for_the_partitions_that_there_are() {
        let read = |text: &str| {
            let table = "CREATE TABLE t (a int NOT NULL) PARTITION BY LIST (a);";
            read("postgres", &format!("{table} {text}"))
                .unwrap()
                .join("; ")
        };
        let key = "ALTER TABLE ONLY t ADD UNIQUE (a);";
        assert_eq!(read(key), "t(a integer!) t_a_key(a)");
        assert_eq!(
            read("CREATE UNIQUE INDEX i ON ONLY t (a);"),
            "t(a integer!) i(a)"
        );
        let part = "CREATE TABLE t1 (a int NOT NULL); ALTER TABLE t ATTACH PARTITION t1 DEFAULT;";
        let both = "t(a integer!) t_a_key(a); t1(a integer!) t1_a_key(a)";
        assert_eq!(read(&format!("{key} {part}")), both);
        assert_eq!(
            read(&format!("{part} {key}")),
            "t(a integer!) t_a_key?(a); t1(a integer!)"
        );
        // A partition that comes later takes it.
        let later = "CREATE TABLE t2 (a int NOT NULL);
            ALTER TABLE t ATTACH PARTITION t2 FOR VALUES IN (1);";
        assert_eq!(
            read(&format!("{part} {key}\n{later}")),
            "t(a integer!) t_a_key?(a); t1(a integer!); t2(a integer!) t2_a_key(a)"
        );
        for gone in ["DROP TABLE t1;", "ALTER TABLE t DETACH PARTITION t1;"] {
            let found = read(&format!("{part} {gone} {key}"));
            assert!(found.starts_with("t(a integer!) t_a_key(a)"), "{found}");
        }
    }

    /// PostgreSQL attaches one index of a partition to one of its table's.
    #[test]
    fn a_partition_takes_each_key_that_it_has_not() {
        let read = |table: &str, partition: &str| {
            let text = format!(
                "CREATE TABLE t (a int NOT NULL, b int NOT NULL) PARTITION BY LIST (a);
                {table};
                CREATE TABLE u (a int NOT NULL, b int NOT NULL{partition});
                ALTER TABLE t ATTACH PARTITION u DEFAULT;"
            );
            read("postgres", &text).unwrap()[1].replace("u(a integer!, b integer!)", "")
        };
        let twice = "ALTER TABLE t ADD UNIQUE (a, b); ALTER TABLE t ADD UNIQUE (a, b)";
        assert_eq!(
            read(twice, ", UNIQUE (a, b)"),
            " u_a_b_key(a, b) u_a_b_key1(a, b)"
        );
        // A plain index takes a constraint's, and a constraint no other kind.
        let plain = "CREATE UNIQUE INDEX i ON t (a, b)";
        assert_eq!(read(plain, ", UNIQUE (a, b)"), " u_a_b_key(a, b)");
        assert_eq!(read(plain, ", PRIMARY KEY (a, b)"), " u_pkey(a, b)");
        let nulls = "CREATE UNIQUE INDEX i ON t (a, b) NULLS NOT DISTINCT";
        assert_eq!(
            read(nulls, ", UNIQUE (a, b)"),
            " u_a_b_key(a, b) u_a_b_idx(a, b)"
        );
        assert_eq!(
            read(nulls, ", UNIQUE NULLS NOT DISTINCT (a, b)"),
            " u_a_b_key(a, b)"
        );
        let key = "ALTER TABLE t ADD UNIQUE (a, b)";
        assert_eq!(
            read(key, ", PRIMARY KEY (a, b)"),
            " u_a_b_key(a, b) u_pkey(a, b)"
        );
        // The keys that `PARTITION OF` states are the partition's partitions' too.
        let text = "CREATE TABLE t (a int NOT NULL, b int NOT NULL) PARTITION BY LIST (a);
            CREATE TABLE m PARTITION OF t (b WITH OPTIONS UNIQUE, a DEFAULT 1, UNIQUE (a, b),
                NOT NULL b, CONSTRAINT f FOREIGN KEY (a) REFERENCES r (id), PRIMARY KEY (a))
                DEFAULT PARTITION BY LIST (a);
            CREATE TABLE u (a int NOT NULL, b int NOT NULL);
            ALTER TABLE m ATTACH PARTITION u DEFAULT;";
        assert_eq!(
            self::read("postgres", text).unwrap(),
            [
                "m()",
                "t(a integer!, b integer!)",
                "u(a integer!, b integer!) u_a_b_key(a, b) u_b_key(b) u_pkey(a) f(a) -> r"
            ]
        );
    }

    /// The names and the number of keys that PostgreSQL 18.6 gives the same statements.
    #[test]
    fn postgres_makes_one_key_of_equal_ones_and_cuts_names() {
        let long = "long_table_name_that_goes_on_and_on_for_ever_and_245";
        for (text, found) in [
            (
                "t (a int UNIQUE, UNIQUE (a), b int, UNIQUE (b))",
                "t_a_key(a) t_b_key(b)",
            ),
            ("t (a int UNIQUE PRIMARY KEY, b int)", "t_pkey(a)"),
            (
                "t (a int, b int, PRIMARY KEY (a), CONSTRAINT c UNIQUE (a))",
                "c(a)",
            ),
            (
                "t (a int, b int, UNIQUE (a), CONSTRAINT c UNIQUE (a), CONSTRAINT d UNIQUE (a))",
                "c(a)",
            ),
            (
                "t (a int, b int, UNIQUE (a, b), UNIQUE (a, b), UNIQUE (a) INCLUDE (b))",
                "t_a_b_key(a, b) t_a_b_key1(a)",
            ),
            (
                "t (a int, b int, UNIQUE (a) INCLUDE (a, a, b))",
                "t_a_a1_a2_b_key(a)",
            ),
            // Keys that treat NULL, or the time of the check, in other ways are not equal.
            (
                "t (a int PRIMARY KEY UNIQUE DEFERRABLE UNIQUE NULLS NOT DISTINCT, b int,
                    UNIQUE (a) WITH (fillfactor = 70) DEFERRABLE INITIALLY IMMEDIATE,
                    UNIQUE (a) INITIALLY DEFERRED, UNIQUE NULLS DISTINCT (a) NOT DEFERRABLE)",
                "t_a_key(a) t_a_key1(a) t_a_key2(a) t_pkey(a)",
            ),
        ] {
            let now = read("postgres", &format!("CREATE TABLE {text};")).unwrap();
            assert!(now[0].ends_with(&format!(") {found}")), "{text}: {now:?}");
        }
        for (columns, name) in [
            (
                "Mixed",
                "long_table_name_that_goes_on_and_on_for_ever_and_245_Mixed_key",
            ),
            (
                "Mixed) INCLUDE (Mixed",
                "long_table_name_that_goes_on_and_on_for_ever_a_Mixed_Mixed1_key",
            ),
        ] {
            let columns = columns.replace("Mixed", "\"Mixed\"");
            let text = format!("CREATE TABLE {long} (\"Mixed\" int, UNIQUE ({columns}));");
            let now = read("postgres", &text).unwrap();
            assert!(now[0].contains(&format!(" {name}(")), "{now:?}");
        }
        // Whole characters are cut, and a taken name's number goes behind the word.
        let wide = "\u{e9}".repeat(31);
        let text = format!(
            "CREATE TABLE \"{wide}\" (abc int); ALTER TABLE \"{wide}\" ADD UNIQUE (abc);
            ALTER TABLE \"{wide}\" ADD UNIQUE (abc);"
        );
        let now = read("postgres", &text).unwrap();
        let cut = "\u{e9}".repeat(27);
        assert!(
            now[0].ends_with(&format!(" {cut}_abc_key(abc) {cut}_abc_key1(abc)")),
            "{now:?}"
        );
    }

    #[test]
    fn a_drop_reads_each_name() {
        let text =
            "CREATE SCHEMA s; CREATE TABLE t (a int, b int, c int); CREATE TABLE s.u (a int);
            CREATE TABLE sa.v (a int);
            CREATE UNIQUE INDEX x ON t (a); CREATE UNIQUE INDEX y ON t (b);
            CREATE UNIQUE INDEX z ON t (c);";
        assert_eq!(
            read("postgres", &format!("{text} DROP INDEX x, public.y;")).unwrap()[0],
            "t(a integer, b integer, c integer) z(c)"
        );
        assert_eq!(
            read("postgres", &format!("{text} DROP SCHEMA s, sa CASCADE;")).unwrap(),
            ["t(a integer, b integer, c integer) x(a) y(b) z(c)"]
        );
    }

    /// PostgreSQL drops the index of each partition with that of its table.
    #[test]
    fn a_partitions_index_goes_with_its_tables() {
        for (statements, found) in [
            (
                "CREATE UNIQUE INDEX i ON t (a); DROP INDEX i",
                "t(a integer!); t1(a integer!); t11(a integer!)",
            ),
            // The second index of the table has the partition's second one.
            (
                "CREATE UNIQUE INDEX i ON t (a); CREATE UNIQUE INDEX d ON t1 (a);
                CREATE UNIQUE INDEX j ON t (a); DROP INDEX j",
                "t(a integer!) i(a); t1(a integer!) c(a); t11(a integer!) e(a)",
            ),
            (
                "CREATE UNIQUE INDEX i ON t (a); CREATE UNIQUE INDEX d ON t1 (a);
                CREATE UNIQUE INDEX j ON t (a); DROP INDEX i",
                "t(a integer!) j(a); t1(a integer!) d(a); t11(a integer!) t11_a_idx(a)",
            ),
            // One that is made later than the table's is no part of it.
            (
                "CREATE UNIQUE INDEX i ON t (a); CREATE UNIQUE INDEX j ON t (a);
                CREATE UNIQUE INDEX d ON t1 (a); CREATE UNIQUE INDEX f ON t11 (a); DROP INDEX j",
                "t(a integer!) i(a); t1(a integer!) c(a) d(a); t11(a integer!) e(a) f(a)",
            ),
            (
                "CREATE UNIQUE INDEX i ON t (a); CREATE UNIQUE INDEX j ON t (a);
                CREATE UNIQUE INDEX d ON t1 (a); CREATE UNIQUE INDEX k ON t (a); DROP INDEX k",
                "t(a integer!) i(a) j(a); t1(a integer!) c(a) t1_a_idx(a); \
                 t11(a integer!) e(a) t11_a_idx(a)",
            ),
            // What the server made for t1 has the second one of t11.
            (
                "CREATE UNIQUE INDEX i ON t (a); CREATE UNIQUE INDEX f ON t11 (a);
                CREATE UNIQUE INDEX j ON t (a); CREATE UNIQUE INDEX k ON t (a); DROP INDEX k",
                "t(a integer!) i(a) j(a); t1(a integer!) c(a) t1_a_idx(a); t11(a integer!) e(a) f(a)",
            ),
            // An index that is made later is the partition's own, and so is one of other columns
            // and one of a table that is no partition any more.
            (
                "CREATE UNIQUE INDEX i ON t (a); DROP INDEX i; CREATE UNIQUE INDEX d ON t11 (a)",
                "t(a integer!); t1(a integer!); t11(a integer!) d(a)",
            ),
            (
                "CREATE UNIQUE INDEX i ON t (a) WHERE a > 1; DROP INDEX i",
                "t(a integer!); t1(a integer!) c(a); t11(a integer!) e(a)",
            ),
            (
                "CREATE UNIQUE INDEX i ON t (a); ALTER TABLE t1 DETACH PARTITION t11; DROP INDEX i",
                "t(a integer!); t1(a integer!); t11(a integer!) e(a)",
            ),
            // The index that ONLY made has those that are attached to it, and leaves the others to
            // the next one.
            (
                "CREATE UNIQUE INDEX h ON ONLY t (a); CREATE UNIQUE INDEX i ON t (a); DROP INDEX i",
                "t(a integer!) h?(a); t1(a integer!); t11(a integer!)",
            ),
            (
                "CREATE UNIQUE INDEX i ON ONLY t (a); DROP INDEX i",
                "t(a integer!); t1(a integer!) c(a); t11(a integer!) e(a)",
            ),
            (
                "CREATE UNIQUE INDEX i ON ONLY t (a); ALTER INDEX i ATTACH PARTITION c;
                ALTER INDEX c RENAME TO k; ALTER INDEX i RENAME TO j; DROP INDEX j",
                "t(a integer!); t1(a integer!); t11(a integer!)",
            ),
            (
                "CREATE UNIQUE INDEX i ON ONLY t (a); ALTER INDEX i ATTACH PARTITION c;
                ALTER INDEX c RENAME TO k; ALTER INDEX i RENAME TO j",
                "t(a integer!) j(a); t1(a integer!) k(a); t11(a integer!) e(a)",
            ),
            // The name of one that went is free again.
            (
                "ALTER INDEX c RENAME TO t1_a_idx; CREATE UNIQUE INDEX i ON t (a); DROP INDEX i;
                CREATE UNIQUE INDEX ON t1 (a)",
                "t(a integer!); t1(a integer!) t1_a_idx(a); t11(a integer!) t11_a_idx(a)",
            ),
        ] {
            let text = format!(
                "CREATE TABLE t (a int NOT NULL) PARTITION BY RANGE (a);
                CREATE TABLE t1 (a int NOT NULL) PARTITION BY RANGE (a);
                CREATE TABLE t11 (a int NOT NULL);
                CREATE UNIQUE INDEX e ON t11 (a);
                ALTER TABLE t1 ATTACH PARTITION t11 DEFAULT;
                CREATE UNIQUE INDEX c ON t1 (a);
                ALTER TABLE t ATTACH PARTITION t1 DEFAULT; {statements};"
            );
            let read = read("postgres", &text).unwrap().join("; ");
            assert_eq!(read, found, "{statements}");
        }
        // Four statements that pass over many tables again and again.
        let mut text = "CREATE TABLE p (a int) PARTITION BY RANGE (a);".to_owned();
        for n in 0..5_000 {
            text += &format!("CREATE TABLE c{n} PARTITION OF p DEFAULT;");
        }
        text += &"CREATE UNIQUE INDEX i ON p (a);DROP INDEX i;".repeat(2_100);
        let refused = read("postgres", &text).unwrap_err();
        assert!(
            refused.contains("pass over more than 5000000 tables"),
            "{refused}"
        );
    }

    #[test]
    fn the_time_of_a_dump_grows_with_its_statements() {
        use std::time::{Duration, Instant};
        // Two dumps of as many statements each: a partition has few or many keys, and the table
        // that each statement changes few or many columns.
        let attached = |keys: usize, partitions: usize| {
            let mut text = "CREATE TABLE p (a int) PARTITION BY RANGE (a);".to_owned();
            text.extend((0..partitions).map(|n| {
                format!("CREATE TABLE c{n} (a int); ALTER TABLE p ATTACH PARTITION c{n} DEFAULT;")
            }));
            for k in 0..keys {
                text += &format!("CREATE UNIQUE INDEX p{k} ON ONLY p (a);");
                text.extend((0..partitions).map(|n| {
                    format!(
                        "CREATE UNIQUE INDEX c{n}_{k} ON c{n} (a);
                         ALTER INDEX p{k} ATTACH PARTITION c{n}_{k};"
                    )
                }));
            }
            text
        };
        let modified = |columns: usize| {
            let name = "c".repeat(56);
            let fields: Vec<String> = (0..columns).map(|n| format!("{name}{n:04} int")).collect();
            let table = format!("USE d; CREATE TABLE t ({});", fields.join(", "));
            table + &format!("ALTER TABLE t MODIFY {name}{:04} int;", columns / 2).repeat(20_000)
        };
        // The server cuts the long names to one, so that it numbers the indexes.
        let unnamed = |table: &str| {
            let one = |n| {
                format!("CREATE TABLE {table}{n:05} (a int); CREATE INDEX ON {table}{n:05} (a);")
            };
            (0..4_000).map(one).collect::<String>()
        };
        for (dialect, dumps) in [
            ("postgres", [attached(48, 100), attached(2400, 2)]),
            ("postgres", [unnamed("t"), unnamed(&"t".repeat(57))]),
            ("mysql", [modified(8), modified(4096)]),
        ] {
            let mut least = [Duration::MAX; 2];
            for _ in 0..3 {
                for (least, text) in least.iter_mut().zip(&dumps) {
                    let started = Instant::now();
                    read_dump(text.as_bytes(), dialect).unwrap();
                    *least = started.elapsed().min(*least);
                }
            }
            println!("{dialect} {least:?}");
            assert!(least[1] < least[0] * 5, "{dialect}: {least:?}");
        }
    }

    /// A change that is not read leaves the table's columns in their places for the next one.
    #[test]
    fn a_column_that_is_not_read_again_stays_in_its_place() {
        let table = "USE d; CREATE TABLE t (id bigint PRIMARY KEY, a int, b int, c int NOT NULL);";
        for (statements, found) in [
            (
                "MODIFY c bigint, MODIFY a bigint",
                "t(id bigint!, a bigint, b int, c bigint) PRIMARY(id)",
            ),
            ("MODIFY a int FIRST, MODIFY c bigint", "t()"),
            ("MODIFY a int AFTER c; ALTER TABLE t MODIFY c bigint", "t()"),
            (
                "MODIFY c; ALTER TABLE t MODIFY c bigint, MODIFY id int, ADD d int",
                "t()",
            ),
            (
                "MODIFY a int AFTER b, MODIFY a int AFTER b, MODIFY id int FIRST, MODIFY c int",
                "t()",
            ),
        ] {
            let read = read("mysql", &format!("{table} ALTER TABLE t {statements};")).unwrap();
            assert_eq!(read, [found], "{statements}");
        }
    }

    /// The REFERENCES of a new column is to its own table, not to the first one that is named.
    #[test]
    fn a_new_column_refers_to_the_table_that_it_names() {
        let text =
            "CREATE TABLE a (id INTEGER PRIMARY KEY); CREATE TABLE b (id INTEGER PRIMARY KEY);
            CREATE TABLE c (x INTEGER REFERENCES a (id));
            ALTER TABLE c ADD COLUMN y INTEGER REFERENCES b (id);";
        let table = "c(x integer, y integer) c_x_fkey(x) -> a c_y_fkey(y) -> b";
        assert_eq!(read("postgres", text).unwrap()[2], table);
        let dropped = format!("{text} DROP TABLE a CASCADE;");
        let table = "c(x integer, y integer) c_y_fkey(y) -> b";
        assert_eq!(read("postgres", &dropped).unwrap()[1], table);
        let text = text
            .replace("KEY);", "KEY) STRICT;")
            .replace("a (id));", "a (id)) STRICT;");
        let read = read("sqlite", &text).unwrap();
        assert_eq!(read[2], "c(x INTEGER, y INTEGER) 0?(y) -> b 1?(x) -> a");
    }

    /// What PostgreSQL drops with CASCADE takes the foreign keys to it along.
    #[test]
    fn a_dropped_table_takes_the_foreign_keys_to_it() {
        let text = "CREATE TABLE s.a (id INTEGER PRIMARY KEY, u INTEGER);
            CREATE UNIQUE INDEX i ON s.a (u);
            CREATE TABLE s.b (x INTEGER REFERENCES s.a (id), y INTEGER REFERENCES s.a (u));";
        let a = "CREATE TABLE s.a (id INTEGER PRIMARY KEY, u INTEGER);";
        let whole = "b(x integer, y integer) b_x_fkey(x) -> a b_y_fkey(y) -> a";
        for (statements, found) in [
            (String::new(), whole),
            (
                format!("DROP TABLE s.a CASCADE; {a}"),
                "b(x integer, y integer)",
            ),
            (
                format!(
                    "DROP SCHEMA IF EXISTS s, z CASCADE; {a}
                    CREATE TABLE s.b (x INTEGER, y INTEGER);"
                ),
                "b(x integer, y integer)",
            ),
            (
                "DROP INDEX s.i CASCADE;".to_owned(),
                "b(x integer, y integer) b_x_fkey(x) -> a",
            ),
            // One that comes later is to the new table.
            (
                format!(
                    "DROP TABLE s.a CASCADE; {a}
                    ALTER TABLE s.b ADD CONSTRAINT f FOREIGN KEY (y) REFERENCES s.a (id);"
                ),
                "b(x integer, y integer) f(y) -> a",
            ),
        ] {
            let read = read("postgres", &format!("{text} {statements}")).unwrap();
            assert_eq!(read[1], found, "{statements}");
        }
        // A foreign key to a partitioned table is to each of its partitions, at any depth, and
        // one to an inheritance parent is not to its children.
        let text = "CREATE TABLE q (id INTEGER PRIMARY KEY) PARTITION BY RANGE (id);
            CREATE TABLE s.q1 (id INTEGER PRIMARY KEY) PARTITION BY RANGE (id);
            CREATE TABLE q11 (id INTEGER PRIMARY KEY);
            ALTER TABLE s.q1 ATTACH PARTITION q11 DEFAULT;
            ALTER TABLE q ATTACH PARTITION s.q1 DEFAULT;
            CREATE TABLE p (id INTEGER PRIMARY KEY); CREATE TABLE c () INHERITS (p);
            CREATE TABLE b (x INTEGER REFERENCES q (id), y INTEGER REFERENCES p (id));";
        let (x, y) = (" b_x_fkey(x) -> q", " b_y_fkey(y) -> p");
        for (statements, keys) in [
            ("DROP TABLE c CASCADE;", [x, y]),
            ("DROP TABLE q11 CASCADE;", ["", y]),
            ("DROP TABLE s.q1 CASCADE;", ["", y]),
            ("DROP SCHEMA s CASCADE;", ["", y]),
            (
                "ALTER TABLE q DETACH PARTITION s.q1; DROP TABLE s.q1 CASCADE;",
                [x, y],
            ),
        ] {
            let read = read("postgres", &format!("{text} {statements}")).unwrap();
            assert_eq!(
                read[0],
                format!("b(x integer, y integer){}", keys.concat()),
                "{statements}"
            );
        }
        // SQLite keeps the name, and MySQL does without its check.
        let text = "CREATE TABLE a (id INTEGER PRIMARY KEY) STRICT;
            CREATE TABLE b (x INTEGER REFERENCES a (id)) STRICT; DROP TABLE a;";
        let read = read("sqlite", &format!("{text} CREATE TABLE a (id INT) STRICT;")).unwrap();
        assert_eq!(read[1], "b(x INTEGER) 0?(x) -> a");
    }

    /// A foreign key rests on the first index that can carry it, and goes with that one alone.
    #[test]
    fn a_dropped_index_takes_the_foreign_keys_that_rest_on_it() {
        let (own, none) = (" b_x_fkey(x) -> a", "");
        let plain = "CREATE TABLE a (id INTEGER, u INTEGER); CREATE TABLE b (x INTEGER);";
        // The partition a, whose table has the index i.
        let part = "CREATE TABLE t (id INTEGER, u INTEGER) PARTITION BY RANGE (id);
            CREATE TABLE a (id INTEGER, u INTEGER); CREATE TABLE b (x INTEGER);
            ALTER TABLE t ATTACH PARTITION a DEFAULT;";
        let key = "ALTER TABLE b ADD FOREIGN KEY (x) REFERENCES a (u);";
        let (i, j) = (
            "CREATE UNIQUE INDEX i ON a (u);",
            "CREATE UNIQUE INDEX j ON a (u);",
        );
        let above = "CREATE UNIQUE INDEX i ON t (u);";
        let including = "CREATE UNIQUE INDEX j ON a (u) INCLUDE (id);";
        for (text, statements, found, sure) in [
            (
                plain,
                format!("{i} {key} {j} DROP INDEX i CASCADE;"),
                none,
                true,
            ),
            (
                plain,
                format!("{i} {key} {j} DROP INDEX j CASCADE;"),
                own,
                true,
            ),
            (
                plain,
                format!("{i} {j} {key} DROP INDEX j, i CASCADE;"),
                none,
                true,
            ),
            (
                plain,
                format!(
                    "CREATE UNIQUE INDEX j ON a (u) WHERE u > 1; {i} {key} DROP INDEX j CASCADE;"
                ),
                own,
                true,
            ),
            // One that is not unique, or can wait, carries no foreign key.
            (
                plain,
                format!("CREATE INDEX j ON a (u); {i} {key} DROP INDEX i CASCADE;"),
                none,
                true,
            ),
            (
                plain,
                format!("ALTER TABLE a ADD UNIQUE (u) DEFERRABLE; {i} {key} DROP INDEX i CASCADE;"),
                none,
                true,
            ),
            (
                part,
                format!("{above} {key} DROP INDEX i CASCADE;"),
                none,
                true,
            ),
            (
                part,
                format!("{j} {above} {key} DROP INDEX i CASCADE;"),
                none,
                true,
            ),
            // The index that the server makes for the partition comes before or behind another.
            (
                part,
                format!("{above} {including} {key} DROP INDEX i CASCADE;"),
                none,
                true,
            ),
            (
                part,
                format!("{including} {above} {key} DROP INDEX i CASCADE;"),
                own,
                true,
            ),
            // One that waits for its partitions may carry it or not.
            (
                "CREATE TABLE a (id INTEGER, u INTEGER) PARTITION BY RANGE (id);
                CREATE TABLE b (x INTEGER); CREATE TABLE c PARTITION OF a DEFAULT;",
                format!("CREATE UNIQUE INDEX i ON ONLY a (u); {j} {key} DROP INDEX j CASCADE;"),
                none,
                false,
            ),
            (
                "CREATE TABLE a (id INTEGER, u INTEGER) PARTITION BY RANGE (id);
                CREATE TABLE b (x INTEGER); CREATE TABLE c PARTITION OF a DEFAULT;",
                format!("CREATE UNIQUE INDEX i ON ONLY a (u); {j} {key} DROP INDEX i CASCADE;"),
                none,
                false,
            ),
            // The server drops no index alone that a foreign key rests on.
            (
                "CREATE TABLE a (id INTEGER, u INTEGER) PARTITION BY RANGE (id);
                CREATE TABLE b (x INTEGER); CREATE TABLE c PARTITION OF a DEFAULT;",
                format!("CREATE UNIQUE INDEX i ON ONLY a (u); {j} {key} DROP INDEX j;"),
                own,
                true,
            ),
            // One to another table stays.
            (
                plain,
                format!(
                    "{i} {key} CREATE TABLE d (u INTEGER UNIQUE);
                    ALTER TABLE b ADD FOREIGN KEY (x) REFERENCES d (u); DROP INDEX i CASCADE;"
                ),
                " b_x_fkey1(x) -> d",
                true,
            ),
            // One that names a column twice carries none.
            (
                plain,
                format!("CREATE UNIQUE INDEX i ON a (u, u); {j} {key} DROP INDEX i CASCADE;"),
                own,
                true,
            ),
        ] {
            let snapshot =
                read_dump(format!("{text} {statements}").as_bytes(), "postgres").unwrap();
            let unread = snapshot
                .review
                .iter()
                .any(|item| item.note.contains("DROP INDEX"));
            assert_eq!(unread, !sure, "{statements}");
            let read = read("postgres", &format!("{text} {statements}")).unwrap();
            assert_eq!(read[1], format!("b(x integer){found}"), "{statements}");
        }
        // One of the table to itself goes too.
        let text = format!("{plain} {i} ALTER TABLE a ADD FOREIGN KEY (id) REFERENCES a (u);");
        let read = read("postgres", &format!("{text} DROP INDEX i CASCADE;")).unwrap();
        assert_eq!(read[0], "a(id integer, u integer)");
    }

    /// PostgreSQL holds a partition's foreign key that is like its table's for a part of it.
    #[test]
    fn a_partitions_foreign_key_changes_with_its_tables() {
        for (statements, found) in [
            ("ALTER TABLE t ALTER CONSTRAINT f NOT ENFORCED", "f?|own?"),
            (
                "ALTER TABLE t ALTER CONSTRAINT f NOT ENFORCED;
                ALTER TABLE t ALTER CONSTRAINT f ENFORCED",
                "f|own",
            ),
            (
                "ALTER TABLE t ALTER CONSTRAINT f NOT ENFORCED; ALTER TABLE t DETACH PARTITION t1",
                "f?|own?",
            ),
            (
                "ALTER TABLE t DETACH PARTITION t1; ALTER TABLE t ALTER CONSTRAINT f NOT ENFORCED",
                "f?|own",
            ),
            (
                "ALTER TABLE q RENAME TO z; ALTER TABLE t ALTER CONSTRAINT f NOT ENFORCED",
                "f?|own?",
            ),
        ] {
            let text = format!(
                "CREATE TABLE q (id int PRIMARY KEY);
                CREATE TABLE t (a int CONSTRAINT f REFERENCES q) PARTITION BY RANGE (a);
                CREATE TABLE t1 (a int CONSTRAINT own REFERENCES q);
                ALTER TABLE t ATTACH PARTITION t1 DEFAULT; {statements};"
            );
            let read = read("postgres", &text).unwrap();
            let name = |n: usize| {
                let own = read.iter().filter(|r| r.starts_with('t')).nth(n).unwrap();
                own.split(' ').nth(2).unwrap().split('(').next().unwrap()
            };
            assert_eq!(format!("{}|{}", name(0), name(1)), found, "{statements}");
        }
        // Each partition below follows, but not in a foreign key that is not like the table's.
        let text = "CREATE TABLE q (id int PRIMARY KEY); CREATE TABLE r (id int PRIMARY KEY);
            CREATE TABLE t (a int CONSTRAINT f REFERENCES q) PARTITION BY RANGE (a);
            CREATE TABLE t1 (a int CONSTRAINT g REFERENCES q CONSTRAINT o REFERENCES r)
            PARTITION BY RANGE (a); CREATE TABLE t2 (a int CONSTRAINT h REFERENCES q);
            ALTER TABLE t1 ATTACH PARTITION t2 DEFAULT; ALTER TABLE t ATTACH PARTITION t1 DEFAULT;
            ALTER TABLE t ALTER CONSTRAINT f NOT ENFORCED;";
        assert_eq!(
            read("postgres", text).unwrap()[2..],
            [
                "t(a integer) f?(a) -> q",
                "t1(a integer) g?(a) -> q o(a) -> r",
                "t2(a integer) h?(a) -> q o(a) -> r",
            ]
        );
        // A foreign key that is checked now holds.
        let text = "CREATE TABLE q (id int PRIMARY KEY); CREATE TABLE t (a int);
            ALTER TABLE t ADD CONSTRAINT f FOREIGN KEY (a) REFERENCES q NOT VALID;";
        let checked = format!("{text} ALTER TABLE t VALIDATE CONSTRAINT f;");
        assert_eq!(
            read("postgres", text).unwrap()[1],
            "t(a integer) f?(a) -> q"
        );
        assert_eq!(
            read("postgres", &checked).unwrap()[1],
            "t(a integer) f(a) -> q"
        );
    }

    /// A new name takes along what a table or an index has, and leaves the old one free.
    #[test]
    fn a_new_name_moves_a_table_and_its_indexes() {
        for (dialect, text, found) in [
            // The way that SQLite's own page gives to change a table.
            (
                "sqlite",
                "CREATE TABLE t (id INTEGER PRIMARY KEY, a TEXT UNIQUE) STRICT;
                CREATE TABLE b (x INTEGER REFERENCES T) STRICT;
                CREATE TABLE new_t (id INTEGER PRIMARY KEY, a INTEGER) STRICT;
                CREATE UNIQUE INDEX i ON new_t (a);
                DROP TABLE t; ALTER TABLE New_T RENAME TO t; DROP INDEX i;",
                &[
                    "b(x INTEGER) 0?(x) -> T",
                    "t(id INTEGER!, a INTEGER) PRIMARY KEY(id)",
                ][..],
            ),
            // The names of a dropped table's indexes are free.
            (
                "postgres",
                "SET search_path = s, public;
                CREATE TABLE s.a (x bigint); CREATE UNIQUE INDEX k ON s.a (x);
                CREATE TABLE public.b (y bigint); CREATE UNIQUE INDEX k ON public.b (y);
                DROP TABLE s.a; DROP INDEX k;",
                &["b(y bigint)"],
            ),
            // The old table keeps what names it.
            (
                "sqlite",
                "CREATE TABLE b (x INTEGER REFERENCES t) STRICT;
                CREATE TABLE early (x INTEGER REFERENCES \"t old\") STRICT;
                CREATE TABLE t (id INTEGER PRIMARY KEY, a TEXT UNIQUE) STRICT;
                ALTER TABLE t RENAME TO \"t old\";
                CREATE TABLE t (id INTEGER PRIMARY KEY) STRICT;",
                &[
                    "b(x INTEGER) 0?(x) -> t old",
                    "early(x INTEGER) 0?(x) -> t old",
                    "t(id INTEGER!) PRIMARY KEY(id)",
                    "t old(id INTEGER!, a TEXT) PRIMARY KEY(id) sqlite_autoindex_t old_1(a)",
                ],
            ),
            (
                "duckdb",
                "CREATE TABLE t (id BIGINT PRIMARY KEY, a BIGINT UNIQUE REFERENCES t (id));
                ALTER TABLE T RENAME TO u; CREATE TABLE t (id BIGINT);
                CREATE VIEW v AS SELECT 1; ALTER VIEW v RENAME TO w; CREATE TABLE v (a BIGINT);",
                &[
                    "t(id BIGINT)",
                    "u(id BIGINT!, a BIGINT) u_id_pkey(id) u_a_key(a) u_a_id_fkey(a) -> t",
                    "v(a BIGINT)",
                    "w()",
                ],
            ),
            (
                "mysql",
                "USE d; CREATE TABLE a (id bigint PRIMARY KEY);
                CREATE TABLE b (x bigint, FOREIGN KEY (x) REFERENCES a (id));
                RENAME TABLE a TO c, b TO a;
                ALTER TABLE a RENAME AS b, ADD UNIQUE KEY k (x);
                CREATE TABLE a (y bigint); ALTER TABLE a RENAME = e; DROP TABLE nothing;
                ALTER TABLE b RENAME b2;",
                &[
                    "b2(x bigint) k(x) b2_ibfk_1(x) -> c",
                    "c(id bigint!) PRIMARY(id)",
                    "e(y bigint)",
                ],
            ),
            (
                "postgres",
                "CREATE TABLE t (id int PRIMARY KEY, a int UNIQUE);
                CREATE TABLE b (x int REFERENCES t); CREATE UNIQUE INDEX i ON t (a, id);
                ALTER TABLE t RENAME TO t_old; CREATE TABLE t (id int);
                ALTER TABLE IF EXISTS none RENAME TO t; ALTER INDEX IF EXISTS i RENAME TO j; ALTER INDEX t_a_key RENAME TO own;
                CREATE UNIQUE INDEX k ON b (x); ALTER TABLE k RENAME TO l; DROP INDEX l;
                CREATE UNIQUE INDEX ON b (x); ALTER INDEX b_x_idx RENAME TO m;
                CREATE UNIQUE INDEX ON b (x);",
                &[
                    "b(x integer) b_x_idx(x) m(x) b_x_fkey(x) -> t_old",
                    "t(id integer)",
                    "t_old(id integer!, a integer) own(a) t_pkey(id) j(a, id)",
                ],
            ),
            // A schema's tables, and a partitioned table with its partition.
            (
                "postgres",
                "CREATE TABLE s.t (id int NOT NULL) PARTITION BY RANGE (id);
                CREATE TABLE s.t1 (id int NOT NULL, x int);
                ALTER TABLE s.t ATTACH PARTITION s.t1 DEFAULT;
                CREATE UNIQUE INDEX i ON ONLY s.t (id); CREATE UNIQUE INDEX i1 ON s.t1 (id);
                ALTER INDEX s.i ATTACH PARTITION s.i1; ALTER SCHEMA s OWNER TO me; ALTER SCHEMA s RENAME TO r;
                CREATE TABLE s.t (a int); ALTER TABLE s.t SET SCHEMA z; CREATE TABLE s.t (b int);
                ALTER TABLE r.t RENAME TO whole; ALTER TABLE r.whole ADD UNIQUE (id);
                ALTER TABLE r.t1 RENAME TO part; ALTER MATERIALIZED VIEW r.no RENAME TO x;",
                &[
                    "part(id integer!, x integer) part_id_key(id) i1(id)",
                    "whole(id integer!) whole_id_key(id) i(id)",
                    "t(b integer)",
                    "t(a integer)",
                ],
            ),
        ] {
            assert_eq!(read(dialect, text).unwrap(), found, "{text}");
        }
        let text = "CREATE TABLE a (x int); CREATE TABLE b (x int); ALTER TABLE a RENAME TO b;";
        let refused = read("postgres", text).unwrap_err();
        assert!(refused.contains("public.b is created twice"), "{refused}");
        // The review names the relation that the draft leaves out as it is called now.
        let text = b"CREATE TABLE a (x int); ALTER TABLE a DROP x; ALTER TABLE a RENAME TO b;";
        let snapshot = read_dump(text, "postgres").unwrap();
        let (_, why) = snapshot.relations[0].unreadable.clone().unwrap();
        assert!(why.contains("changes public.b in a way"), "{why}");
    }

    /// The names that MySQL 8.4.12 gives: a plain key has one too, letter case makes no other, and
    /// a number that is free again is taken again.
    #[test]
    fn mysql_counts_the_names_of_all_keys() {
        const LEFT: &str = "t(b bigint, c bigint)";
        for (keys, statements, found) in [
            ("KEY b (c), UNIQUE (b)", "", "b_2(b)"),
            ("KEY (b), UNIQUE (b), UNIQUE (b, c)", "", "b_2(b) b_3(b, c)"),
            (
                "KEY (b), UNIQUE (b), UNIQUE (b, c)",
                "DROP INDEX b_2 ON t",
                "b_3(b, c)",
            ),
            (
                "UNIQUE KEY B (c), UNIQUE (b)",
                "DROP INDEX b ON t",
                "b_2(b)",
            ),
            (
                "UNIQUE KEY `É` (c), UNIQUE KEY e (b)",
                "DROP INDEX é ON t",
                "e(b)",
            ),
            (
                "FULLTEXT INDEX b (c), SPATIAL KEY (b), UNIQUE (b)",
                "",
                "b_3(b)",
            ),
            (
                "INDEX ((b + 1)), UNIQUE (b, (c + 1)), UNIQUE (b)",
                "",
                "b(b) functional_index_2?(b)",
            ),
            (
                "UNIQUE (b)",
                "CREATE INDEX b_2 ON t (c); ALTER TABLE t ADD UNIQUE (b, c)",
                "b(b) b_3(b, c)",
            ),
            (
                "UNIQUE (b), KEY (b)",
                "DROP INDEX b_2 ON t; ALTER TABLE t ADD UNIQUE (b, c)",
                "b(b) b_2(b, c)",
            ),
            ("KEY i (c), UNIQUE (b)", "DROP INDEX I ON t", "b(b)"),
            // `TYPE` is the older `USING`.
            (
                "KEY k TYPE BTREE (c), UNIQUE KEY u TYPE BTREE (b), UNIQUE (c) TYPE BTREE",
                "CREATE UNIQUE INDEX i TYPE BTREE ON t (b, c)",
                "c(c) i(b, c) u(b)",
            ),
        ] {
            let text = format!("USE d; CREATE TABLE t (b bigint, c bigint, {keys}); {statements};");
            assert_eq!(
                read("mysql", &text).unwrap(),
                [format!("{LEFT} {found}")],
                "{text}"
            );
        }
        let text = "USE d; CREATE TABLE t (`primary` bigint, UNIQUE (`primary`));";
        assert_eq!(
            read("mysql", text).unwrap(),
            ["t(primary bigint) primary_2(primary)"]
        );
        // A column that repeats a word has one key of it.
        let text = "USE d; CREATE TABLE t (a bigint PRIMARY KEY KEY, b bigint UNIQUE UNIQUE KEY,
            c bigint, KEY b_2 (c)); ALTER TABLE t MODIFY b bigint UNIQUE;";
        assert_eq!(
            read("mysql", text).unwrap(),
            ["t(a bigint!, b bigint, c bigint) PRIMARY(a) b(b) b_3(b)"]
        );
        for keys in [
            "b bigint UNIQUE, UNIQUE KEY B (c)",
            "b bigint, KEY k (b), KEY k (c)",
        ] {
            let text = format!("USE d; CREATE TABLE t (c bigint, {keys});");
            let error = read("mysql", &text).unwrap_err();
            assert!(error.contains("two keys have the name"), "{error}");
        }
    }

    /// An index that is dropped by a name that the text does not decide leaves no key.
    #[test]
    fn a_dropped_index_that_is_not_known_leaves_the_columns_unstated() {
        for (dialect, text) in [
            // The index of the foreign key has the name b, or the UNIQUE has it.
            (
                "mysql",
                "CREATE TABLE a (b bigint, c bigint, UNIQUE (b), FOREIGN KEY (b, c) REFERENCES p (b, c));
                DROP INDEX b ON a;",
            ),
            ("mysql", "CREATE TABLE a (b bigint UNIQUE); DROP INDEX i ON a;"),
            ("mysql", "CREATE TABLE a (b bigint PRIMARY KEY); DROP INDEX `PRIMARY` ON a;"),
            // The index over an expression has the first name.
            (
                "postgres",
                "CREATE TABLE a (b bigint); CREATE INDEX ON a ((b::text)); CREATE UNIQUE INDEX ON a (b);
                DROP INDEX a_b_idx1;",
            ),
            (
                "postgres",
                "CREATE TABLE a (b bigint); CREATE INDEX ON a ((b::text)); CREATE UNIQUE INDEX ON a (b);
                DROP INDEX a_b_idx;",
            ),
            (
                "postgres",
                "CREATE TABLE a (b bigint); CREATE INDEX ON a ((b::text)); CREATE UNIQUE INDEX ON a (b);
                CREATE UNIQUE INDEX ON a (b) WHERE b > 0; DROP INDEX a_b_idx1;",
            ),
            (
                "postgres",
                "CREATE TABLE a (b bigint); CREATE INDEX ON a ((b::text)); CREATE UNIQUE INDEX ON a (b);
                ALTER INDEX a_b_idx1 RENAME TO i; DROP INDEX i;",
            ),
        ] {
            let text = if dialect == "mysql" { format!("USE d; {text}") } else { text.to_owned() };
            assert_eq!(read(dialect, &text).unwrap(), ["a()"], "{text}");
        }
        let text = "CREATE TABLE a (b bigint); CREATE UNIQUE INDEX ON a (b); DROP INDEX other_idx;";
        assert_eq!(read("postgres", text).unwrap(), ["a(b bigint) a_b_idx(b)"]);
    }

    /// PostgreSQL's relations of one schema share their names: an index that the text does not
    /// name takes the first one that is free, and `IF NOT EXISTS` finds the index of any table.
    #[test]
    fn postgres_indexes_share_the_names_of_their_schema() {
        const TABLES: &str =
            "CREATE TABLE a (u bigint, v bigint); CREATE TABLE b (u bigint, v bigint);";
        const NAMED: &str = "CREATE UNIQUE INDEX a_u_idx ON b (v); CREATE UNIQUE INDEX ON a (u);";
        for (text, a, b) in [
            (NAMED.to_owned(), " a_u_idx1(u)", " a_u_idx(v)"),
            (format!("{NAMED} DROP INDEX a_u_idx;"), " a_u_idx1(u)", ""),
            (
                format!("{NAMED} ALTER INDEX a_u_idx RENAME TO q; DROP INDEX q;"),
                " a_u_idx1(u)",
                "",
            ),
            (
                format!("{NAMED} ALTER TABLE a RENAME TO c; ALTER TABLE c RENAME TO a; DROP INDEX a_u_idx;"),
                " a_u_idx1(u)",
                "",
            ),
            // The name is free for the text, so the server gave the index of `a` another one.
            (
                "CREATE UNIQUE INDEX ON a (u); CREATE UNIQUE INDEX a_u_idx ON b (v); ALTER TABLE a
                RENAME TO c; ALTER TABLE c RENAME TO a; DROP INDEX a_u_idx;"
                    .to_owned(),
                " a_u_idx(u)",
                "",
            ),
            (
                "ALTER TABLE b ADD CONSTRAINT a_u_idx UNIQUE (v); CREATE UNIQUE INDEX ON a (u);
                DROP INDEX a_u_idx1;"
                    .to_owned(),
                "",
                " a_u_idx(v)",
            ),
            (
                "ALTER TABLE b ADD CONSTRAINT a_u_key UNIQUE (v); ALTER TABLE a ADD UNIQUE (u);
                ALTER INDEX a_u_key RENAME TO q;"
                    .to_owned(),
                " a_u_key1(u)",
                " q(v)",
            ),
            (
                "CREATE UNIQUE INDEX ON a (u); CREATE UNIQUE INDEX a_u_idx ON a (v);
                ALTER INDEX a_u_idx RENAME TO q;"
                    .to_owned(),
                " a_u_idx(u) q(v)",
                "",
            ),
            // The server drops no index of a constraint.
            (
                "ALTER TABLE a ADD CONSTRAINT k UNIQUE (u); DROP INDEX k;".to_owned(),
                " k(u)",
                "",
            ),
            // Plain indexes have names too.
            (
                "CREATE INDEX ON a (u); CREATE UNIQUE INDEX ON a (u); DROP INDEX a_u_idx1;".to_owned(),
                "",
                "",
            ),
            (
                "CREATE INDEX i ON a (u); CREATE UNIQUE INDEX IF NOT EXISTS i ON b (v);".to_owned(),
                "",
                "",
            ),
            (
                "CREATE INDEX i ON a (u); DROP INDEX i; CREATE UNIQUE INDEX IF NOT EXISTS i ON b (v);"
                    .to_owned(),
                "",
                " i(v)",
            ),
            (
                "CREATE UNIQUE INDEX i ON a (u); CREATE UNIQUE INDEX IF NOT EXISTS i ON b (v);".to_owned(),
                " i(u)",
                "",
            ),
            (
                "ALTER TABLE a ADD CONSTRAINT i UNIQUE (u); CREATE UNIQUE INDEX IF NOT EXISTS i ON b (v);"
                    .to_owned(),
                " i(u)",
                "",
            ),
            (
                "CREATE UNIQUE INDEX IF NOT EXISTS a ON b (v);".to_owned(),
                "",
                "",
            ),
            // The second one fails on the server.
            (
                "CREATE UNIQUE INDEX i ON a (u); CREATE UNIQUE INDEX i ON b (v);".to_owned(),
                " i(u)",
                "",
            ),
        ] {
            assert_eq!(
                read("postgres", &format!("{TABLES} {text}")).unwrap(),
                [
                    format!("a(u bigint, v bigint){a}"),
                    format!("b(u bigint, v bigint){b}")
                ],
                "{text}"
            );
        }
        // A partition's are named in the order of its table's, and the review speaks of keys alone.
        let text = "CREATE TABLE t (u bigint) PARTITION BY RANGE (u); CREATE TABLE a (u bigint);
            CREATE INDEX ON t (u); CREATE UNIQUE INDEX ON t (u);
            ALTER TABLE t ATTACH PARTITION a DEFAULT;";
        let found = read("postgres", text).unwrap();
        assert_eq!(
            found,
            ["a(u bigint) a_u_idx1(u)", "t(u bigint) t_u_idx1(u)"]
        );
        let text = format!("{TABLES} CREATE INDEX ON a (u);");
        let review = read_dump(text.as_bytes(), "postgres").unwrap().review;
        assert!(
            review
                .iter()
                .all(|item| item.detail == "ddl_statement_not_admitted")
        );
        let text = format!(
            "{TABLES} CREATE UNIQUE INDEX i ON a (u); ALTER TABLE a ADD CONSTRAINT j UNIQUE USING INDEX i;
            CREATE UNIQUE INDEX IF NOT EXISTS j ON b (v);"
        );
        let found = read("postgres", &text).unwrap();
        assert_eq!(found, ["a()", "b(u bigint, v bigint)"]);
        // The dropped column took its index along.
        let text = format!(
            "{TABLES} CREATE UNIQUE INDEX i ON a (v); ALTER TABLE a DROP COLUMN v;
            CREATE UNIQUE INDEX i ON b (v);"
        );
        let found = read("postgres", &text).unwrap();
        assert_eq!(found, ["a()", "b(u bigint, v bigint) i(v)"]);
        // The table's own name counts too.
        let own = format!("{}_u_key", "x".repeat(57));
        let found = read(
            "postgres",
            &format!("CREATE TABLE {own} (u bigint UNIQUE);"),
        )
        .unwrap();
        let key = format!("{}_u_key1", "x".repeat(56));
        assert_eq!(found, [format!("{own}(u bigint) {key}(u)")]);
        let text = "CREATE TABLE a (u INT); CREATE TABLE b (u INT); CREATE INDEX i ON a (u);
            CREATE UNIQUE INDEX IF NOT EXISTS I ON b (u);";
        assert_eq!(read("sqlite", text).unwrap(), ["a(u INT)", "b(u INT)"]);
    }

    /// `IF NOT EXISTS` makes a table or index where the text says that no other has the name. Where
    /// it does not decide that, the table has no columns, and the index is listed and is no key.
    #[test]
    fn if_not_exists_finds_the_names_that_the_text_decides() {
        const TABLES: &str =
            "CREATE TABLE a (u bigint, v bigint); CREATE TABLE b (u bigint, v bigint);";
        const MADE: &str = "CREATE TABLE a (u bigint UNIQUE);
            CREATE TABLE IF NOT EXISTS a_u_key (id bigint PRIMARY KEY);";
        let both = |a: &str, b: &str| {
            let one = |name, keys| format!("{name}(u bigint, v bigint){keys}");
            vec![one("a", a), one("b", b)]
        };
        let whole = |found: &[&str]| found.iter().map(|r| (*r).to_owned()).collect::<Vec<_>>();
        let long = "x".repeat(60);
        for (text, found, listed) in [
            // The constraint or the column took its index along, but the change is not read.
            (
                "CREATE TABLE a (u bigint, v bigint); ALTER TABLE a ADD CONSTRAINT a_b UNIQUE (v);
                ALTER TABLE a DROP CONSTRAINT a_b; CREATE TABLE IF NOT EXISTS a_b (id bigint);"
                    .to_owned(),
                whole(&["a()", "a_b()"]),
                0,
            ),
            (
                format!("{TABLES} CREATE UNIQUE INDEX i ON a (v); ALTER TABLE a DROP COLUMN v;
                    CREATE UNIQUE INDEX IF NOT EXISTS i ON b (v);"),
                whole(&["a()", "b(u bigint, v bigint)"]),
                1,
            ),
            // The server named the index, perhaps with a number.
            (MADE.to_owned(), whole(&["a(u bigint) a_u_key(u)", "a_u_key()"]), 0),
            (
                format!("{MADE} DROP TABLE a; CREATE TABLE a_u_key (id bigint PRIMARY KEY);"),
                whole(&["a_u_key(id bigint!) a_u_key_pkey(id)"]),
                0,
            ),
            (
                format!("{MADE} DROP TABLE a; CREATE TABLE c (id bigint); ALTER TABLE c RENAME TO a_u_key;"),
                whole(&["a_u_key(id bigint)"]),
                0,
            ),
            // No other index counts the name of one over an expression, which is not read.
            (
                format!("{TABLES} CREATE INDEX ON a (u, abs(v)); CREATE UNIQUE INDEX ON a (u);"),
                both(" a_u_idx(u)", ""),
                1,
            ),
            (
                format!("{TABLES} CREATE INDEX ON a (u, abs(v));
                    CREATE UNIQUE INDEX IF NOT EXISTS a_u_idx ON a (u);"),
                both(" a_u_idx(u)", ""),
                1,
            ),
            (
                format!("{TABLES} CREATE INDEX ON a (u, abs(v));
                    CREATE TABLE IF NOT EXISTS a_u_idx (id bigint);"),
                whole(&["a(u bigint, v bigint)", "a_u_idx(id bigint)", "b(u bigint, v bigint)"]),
                1,
            ),
            (
                format!("{TABLES} CREATE INDEX ON a (u, abs(v));
                    CREATE UNIQUE INDEX IF NOT EXISTS a_u_abs_idx ON b (v);"),
                both("", ""),
                2,
            ),
            (
                format!("{TABLES} CREATE INDEX ON a (abs(v)); ALTER INDEX a_abs_idx RENAME TO i;
                    CREATE UNIQUE INDEX IF NOT EXISTS i ON b (v);"),
                both("", ""),
                2,
            ),
            // The index of a partition for its table's, and a constraint's new name.
            (
                "CREATE TABLE a (u bigint, v bigint) PARTITION BY RANGE (u); CREATE TABLE b (u bigint, v bigint);
                CREATE TABLE c PARTITION OF a DEFAULT; CREATE INDEX ON a (u);
                CREATE UNIQUE INDEX IF NOT EXISTS c_u_idx ON b (u);
                CREATE UNIQUE INDEX IF NOT EXISTS c_v_idx ON b (v);"
                    .to_owned(),
                [both("", " c_v_idx(v)"), whole(&["c()"])].concat(),
                2,
            ),
            // The server reads 63 bytes of a name.
            (
                format!("CREATE TABLE a (u bigint, {long} bigint) PARTITION BY RANGE (u); CREATE TABLE b (v bigint);
                CREATE TABLE c PARTITION OF a DEFAULT; CREATE INDEX ON a ({long});
                CREATE UNIQUE INDEX IF NOT EXISTS c_{}_idx_and_more ON b (v);", &long[..57]),
                whole(&[&format!("a(u bigint, {long} bigint)"), "b(v bigint)", "c()"]),
                2,
            ),
            (
                format!("{TABLES} ALTER TABLE a ADD CONSTRAINT k UNIQUE (u);
                    ALTER TABLE a RENAME CONSTRAINT k TO m; CREATE UNIQUE INDEX IF NOT EXISTS m ON b (v);"),
                whole(&["a()", "b(u bigint, v bigint)"]),
                1,
            ),
            // A name that was passed over once is free again.
            (
                format!("{TABLES} CREATE UNIQUE INDEX a_u_idx ON b (v); CREATE INDEX ON a (u);
                    DROP INDEX a_u_idx; CREATE UNIQUE INDEX ON a (u);"),
                both(" a_u_idx(u)", ""),
                1,
            ),
        ] {
            assert_eq!(read("postgres", &text).unwrap(), found, "{text}");
            let review = read_dump(text.as_bytes(), "postgres").unwrap().review;
            let count = |item: &Item| {
                let note = item.note.strip_prefix("CREATE INDEX: ")?;
                note.split(' ').next()?.parse::<usize>().ok()
            };
            let count = review.iter().find_map(count).unwrap_or(0);
            assert_eq!(count, listed, "{text}");
        }
    }

    /// The plain indexes of a partitioned table are no keys that its partitions take, but the
    /// server names them too.
    #[test]
    fn a_partition_takes_no_plain_index() {
        let mut text = "CREATE TABLE p (a bigint, b bigint) PARTITION BY RANGE (a);
            CREATE UNIQUE INDEX ON p (a);"
            .to_owned();
        text.extend((0..12).map(|n| format!("CREATE INDEX i{n} ON p (a, b);")));
        text.extend((0..9_000).map(|n| {
            format!(
                "CREATE TABLE c{n} PARTITION OF p FOR VALUES FROM ({n}) TO ({});",
                n + 1
            )
        }));
        assert_eq!(read("postgres", &text).unwrap().len(), 9_001);
    }

    /// PostgreSQL's `SELECT ... INTO` makes a table, whose columns the text does not state.
    #[test]
    fn a_select_into_makes_a_table() {
        const T: &str = "CREATE TABLE t (id bigint NOT NULL, z bigint);";
        const INDEX: &str = "CREATE UNIQUE INDEX i ON t (z); ALTER TABLE t ALTER z SET NOT NULL;";
        for select in [
            "SELECT 1 AS id, 2 AS z INTO TEMP t",
            "SELECT 1 AS into, x.into INTO TEMPORARY TABLE t FROM x",
            "WITH q AS (SELECT 1 AS id) SELECT id INTO LOCAL TEMP t FROM q",
            "(SELECT 1 AS id INTO pg_temp.t)",
        ] {
            let text = format!("{T} {select}; {INDEX}");
            assert_eq!(read("postgres", &text).unwrap(), ["t()"], "{select}");
        }
        for select in [
            "SELECT 1 AS id INTO b",
            "SELECT 1 AS id INTO UNLOGGED TABLE b UNION ALL SELECT 2",
        ] {
            let text = format!(
                "{T} {select}; CREATE TABLE IF NOT EXISTS b (id bigint PRIMARY KEY, u bigint UNIQUE);"
            );
            let whole = ["b()", "t(id bigint!, z bigint)"];
            assert_eq!(read("postgres", &text).unwrap(), whole, "{select}");
        }
        for other in [
            "WITH q AS (SELECT 1 AS id) INSERT INTO t SELECT id FROM q",
            "SELECT 1 AS into, x.into FROM x",
            "SELECT (SELECT 1) AS id FROM t",
        ] {
            let whole = ["t(id bigint!, z bigint)"];
            assert_eq!(
                read("postgres", &format!("{T} {other};")).unwrap(),
                whole,
                "{other}"
            );
        }
    }

    /// The index of a temporary table is found before another one with its name.
    #[test]
    fn a_temporary_tables_index_hides_the_others_with_its_name() {
        const P: &str = "CREATE TABLE p (a bigint); CREATE TABLE q (a bigint);";
        const OWN: &str = "CREATE UNIQUE INDEX i ON p (a);";
        const TEMPORARY: &str = "CREATE TEMP TABLE x (a bigint); CREATE UNIQUE INDEX i ON x (a);";
        for dialect in ["postgres", "sqlite"] {
            for text in [
                format!("{OWN} {TEMPORARY} DROP INDEX i;"),
                format!("{OWN} {TEMPORARY} DROP INDEX i; DROP INDEX i;"),
                format!("{TEMPORARY} {OWN} DROP INDEX i;"),
            ] {
                let found = read(dialect, &format!("{P} {text}")).unwrap().join("; ");
                assert_eq!(
                    found.to_lowercase(),
                    "p(); q(a bigint)",
                    "{dialect}: {text}"
                );
            }
        }
        for text in [
            format!("{OWN} {TEMPORARY} ALTER INDEX i RENAME TO j; DROP INDEX i;"),
            "CREATE UNIQUE INDEX j ON p (a); CREATE TEMP TABLE x (a bigint); CREATE INDEX i ON x (a);
            ALTER INDEX i RENAME TO j; ALTER INDEX j RENAME TO k;"
                .to_owned(),
            format!("{TEMPORARY} CREATE UNIQUE INDEX j ON p (a); ALTER INDEX j RENAME TO i; DROP TABLE x;
                DROP INDEX i;"),
        ] {
            let found = read("postgres", &format!("{P} {text}")).unwrap();
            assert_eq!(found, ["p()", "q(a bigint)"], "{text}");
        }
    }

    /// The name of a temporary index that is dropped, or whose table is, is free for others.
    #[test]
    fn a_dropped_temporary_index_hides_none() {
        for (drop, found) in [
            ("DROP INDEX i;", "p(a bigint) i(a)"),
            ("DROP TABLE x;", "p(a bigint) i(a)"),
            (
                "ALTER TABLE x RENAME TO y; DROP TABLE y;",
                "p(a bigint) i(a)",
            ),
            (
                "ALTER INDEX i RENAME TO j; ALTER INDEX j RENAME TO i; DROP TABLE x;",
                "p(a bigint) i(a)",
            ),
            ("CREATE TEMP TABLE y (a bigint); DROP TABLE y;", "p()"),
            (
                "DROP INDEX i; CREATE TEMP TABLE y (a bigint); CREATE INDEX i ON y (a); DROP TABLE x;",
                "p()",
            ),
        ] {
            let text = format!(
                "CREATE TABLE p (a bigint); CREATE TEMP TABLE x (a bigint);
                CREATE UNIQUE INDEX i ON x (a); {drop} CREATE UNIQUE INDEX i ON p (a);"
            );
            assert_eq!(read("postgres", &text).unwrap(), [found], "{drop}");
        }
        let text = "CREATE TABLE p (a INT); CREATE TEMP TABLE x (a INT); CREATE INDEX i ON x (a);
            DROP TABLE x; CREATE UNIQUE INDEX i ON p (a);";
        assert_eq!(read("sqlite", text).unwrap(), ["p(a INT) i(a)"]);
    }

    /// A temporary table is found before another one with its name.
    #[test]
    fn a_temporary_table_hides_the_others_with_its_name() {
        const TEMPORARY: &str = "CREATE TEMPORARY TABLE t (a bigint);";
        const INDEX: &str = "CREATE UNIQUE INDEX i ON t (a);";
        for (dialect, before) in [
            ("postgres", ""),
            ("mysql", "USE d;"),
            ("duckdb", ""),
            ("sqlite", ""),
        ] {
            let own = format!("{before} CREATE TABLE t (a bigint); CREATE TABLE u (a bigint);");
            for text in [
                format!("{own} {TEMPORARY} {INDEX}"),
                format!(
                    "{before} {TEMPORARY} CREATE TABLE t (a bigint); CREATE TABLE u (a bigint); {INDEX}"
                ),
                // The rows of a table that is dropped here may be the other's.
                format!("{own} {TEMPORARY} DROP TABLE t; {INDEX}"),
                format!("{own} {TEMPORARY} ALTER TABLE t RENAME TO w;"),
                format!(
                    "{own} CREATE TEMPORARY TABLE w (a bigint); ALTER TABLE w RENAME TO t; {INDEX}"
                ),
            ] {
                let found = read(dialect, &text).unwrap().join("; ").to_lowercase();
                assert_eq!(found, "t(); u(a bigint)", "{dialect}: {text}");
            }
            // One that is gone hides none.
            let text = format!("{before} {TEMPORARY} DROP TABLE t; CREATE TABLE t (a bigint);");
            let found = read(dialect, &text).unwrap().join("; ").to_lowercase();
            assert_eq!(found, "t(a bigint)", "{dialect}");
        }
        let text = "USE d; CREATE TABLE t (a bigint); DROP TEMPORARY TABLE IF EXISTS t;
            CREATE TEMPORARY TABLE e.t (a bigint); CREATE UNIQUE INDEX i ON d.t (a);";
        assert_eq!(read("mysql", text).unwrap(), ["t(a bigint) i(a)"]);
        let own = "CREATE TABLE c (u bigint); CREATE TEMP TABLE b (u bigint);";
        for (name, found) in [
            ("main.b", "c()"),
            ("memory.main.b", "c(u bigint, y bigint)"),
        ] {
            let text =
                format!("{own} ALTER TABLE {name} RENAME TO c; ALTER TABLE c ADD COLUMN y bigint;");
            let whole = read("duckdb", &text).unwrap().join("; ");
            assert_eq!(whole.to_lowercase(), found, "{name}");
        }
        // `RENAME TABLE` finds no temporary table, and `ALTER TABLE` renames one that it changes.
        let own = "USE d; CREATE TABLE t (a bigint); CREATE TABLE u (a bigint);
            CREATE TEMPORARY TABLE t (a bigint);";
        for (statements, found) in [
            (
                "RENAME TABLE t TO w; CREATE TABLE t (a bigint UNIQUE);",
                ["t()", "u(a bigint)", "w()"].as_slice(),
            ),
            (
                "ALTER TABLE t RENAME TO u, ADD UNIQUE (a); CREATE UNIQUE INDEX i ON u (a);",
                &["t()", "u()"],
            ),
        ] {
            let text = format!("{own} {statements}");
            assert_eq!(read("mysql", &text).unwrap(), found, "{statements}");
        }
        // A table that gets the name of a temporary one, too: no statement says when that is gone.
        for (dialect, before) in [
            ("postgres", ""),
            ("mysql", "USE d;"),
            ("duckdb", ""),
            ("sqlite", ""),
        ] {
            let text = format!(
                "{before} CREATE TABLE u (a bigint); {TEMPORARY} ALTER TABLE u RENAME TO t;"
            );
            let found = read(dialect, &text).unwrap().join("; ").to_lowercase();
            assert_eq!(found, "t()", "{dialect}");
        }
        // Table names differ in letter case on MySQL alone.
        let text = "USE d; CREATE TABLE t (a bigint); CREATE TEMPORARY TABLE T (a bigint);";
        assert_eq!(read("mysql", text).unwrap(), ["t(a bigint)"]);
        let text = "CREATE TABLE t (a int); CREATE TEMPORARY TABLE T (a int);";
        assert_eq!(read("sqlite", text).unwrap(), ["t()"]);
        let text = "CREATE TABLE temp.t (a int); CREATE TABLE u (a int);";
        assert_eq!(read("sqlite", text).unwrap(), ["u(a INT)"]);
    }

    #[test]
    fn the_last_word_of_a_mysql_column_says_whether_it_takes_null() {
        let text = "USE d; CREATE TABLE t (a int NOT NULL NULL, b int NULL NOT NULL,
            c int NULL AUTO_INCREMENT UNIQUE);
            CREATE TABLE u (a int AUTO_INCREMENT NULL UNIQUE);";
        assert_eq!(
            read("mysql", text).unwrap(),
            ["t(a int, b int!, c int!) c(c)", "u(a int) a(a)"]
        );
    }

    /// A new table has no row that breaks a key which is NOT VALID.
    #[test]
    fn a_foreign_key_of_a_new_table_is_valid() {
        let of = |text: &str| read("postgres", text).unwrap().pop().unwrap();
        let table = "CREATE TABLE p (a int PRIMARY KEY); CREATE TABLE t (a int";
        let key = "FOREIGN KEY (a) REFERENCES p";
        assert_eq!(
            of(&format!("{table}, {key} NOT VALID);")),
            "t(a integer) t_a_fkey(a) -> p"
        );
        assert_eq!(
            of(&format!("{table}, {key} NOT ENFORCED);")),
            "t(a integer) t_a_fkey?(a) -> p"
        );
        assert_eq!(
            of(&format!("{table}); ALTER TABLE t ADD {key} NOT VALID;")),
            "t(a integer) t_a_fkey?(a) -> p"
        );
    }

    /// A new name is one of the path's first schema, and any other is looked up along the path.
    #[test]
    fn a_name_without_a_schema_is_looked_up_along_the_path() {
        for (dialect, text, found) in [
            (
                "postgres",
                "CREATE TABLE b.t (id int PRIMARY KEY); CREATE TABLE b.u (id int PRIMARY KEY, a int);
                CREATE UNIQUE INDEX i ON b.u (a); SET search_path = \"$user\", a, b;
                CREATE TABLE v (x int REFERENCES t); DROP INDEX i;
                CREATE TABLE u (id int PRIMARY KEY, x int REFERENCES u);
                ALTER TABLE v ADD FOREIGN KEY (x) REFERENCES u; DROP TABLE t CASCADE;",
                &["a.u 1 a.u", "a.v 0 a.u", "b.u 1"][..],
            ),
            (
                "duckdb",
                "CREATE SCHEMA s; CREATE SCHEMA r; CREATE TABLE t (id BIGINT PRIMARY KEY);
                CREATE TABLE r.w (id BIGINT); SET schema = S; ALTER TABLE t RENAME TO u;
                CREATE UNIQUE INDEX i ON u (id); CREATE TABLE t (id BIGINT);
                SET search_path = 's, memory.r'; DROP TABLE w; DROP TABLE t; DROP INDEX i;
                CREATE TABLE v (id BIGINT PRIMARY KEY, x BIGINT REFERENCES v (id));",
                &["main.u 1", "s.v 1 s.v"],
            ),
        ] {
            let snapshot = read_dump(text.as_bytes(), dialect).unwrap();
            let relations = snapshot.relations.iter().map(|r| {
                let to = r.foreign_keys.iter();
                let to = to.map(|k| format!(" {}.{}", k.namespace, k.relation));
                let to: String = to.collect();
                format!("{}.{} {}{to}", r.namespace, r.name, r.keys.len())
            });
            assert_eq!(relations.collect::<Vec<_>>(), found, "{text}");
        }
        let many = format!("SET search_path = a{};", ", b".repeat(16));
        assert!(
            read("postgres", &many)
                .unwrap_err()
                .contains("more than 16 schemas")
        );
    }

    /// DuckDB and SQLite find a table and an index without letter case.
    #[test]
    fn two_targets_compare_names_without_letter_case() {
        assert_eq!(
            read(
                "sqlite",
                "CREATE TABLE users (n TEXT, m TEXT) STRICT; CREATE TABLE old (a INT) STRICT;
                CREATE UNIQUE INDEX U ON Users (N); CREATE UNIQUE INDEX v ON USERS (m);
                DROP INDEX u; DROP TABLE Old;"
            )
            .unwrap(),
            ["users(n TEXT, m TEXT) v(m)"]
        );
        assert_eq!(
            read(
                "duckdb",
                "CREATE TABLE Parent (Id BIGINT PRIMARY KEY);
                CREATE TABLE orders (a INTEGER, b BIGINT, FOREIGN KEY (b) REFERENCES PARENT);
                CREATE TABLE old (a INTEGER); DROP TABLE Old; ALTER TABLE Orders DROP a;
                CREATE TABLE kept (b BIGINT REFERENCES parenT);"
            )
            .unwrap(),
            [
                "Parent(Id BIGINT!) Parent_id_pkey(Id)",
                "kept(b BIGINT) kept_b_id_fkey(b) -> parenT",
                "orders()",
            ]
        );
        assert_eq!(
            read(
                "duckdb",
                "CREATE TABLE App.t (a INTEGER); CREATE TABLE u (a INTEGER); DROP SCHEMA APP CASCADE;"
            )
            .unwrap(),
            ["u(a INTEGER)"]
        );
        let twice = "CREATE TABLE T (a INTEGER); CREATE TABLE t (a INTEGER);";
        assert!(read("duckdb", twice).unwrap_err().contains("created twice"));
        assert_eq!(
            read(
                "postgres",
                "CREATE TABLE \"T\" (a int); CREATE TABLE t (a int);"
            )
            .unwrap()
            .len(),
            2
        );
    }

    #[test]
    fn words_of_each_target_are_read() {
        for (dialect, text, found) in [
            // A temporal foreign key, and a column that is called period.
            (
                "postgres",
                "CREATE TABLE room (id int, valid daterange, PRIMARY KEY (id, valid WITHOUT OVERLAPS));
                CREATE TABLE booking (room int, period daterange, FOREIGN KEY (room, PERIOD period) \
                 REFERENCES room (id, PERIOD valid), FOREIGN KEY (period) REFERENCES room (id));",
                "booking(room integer, period daterange) booking_period_fkey(period) -> room \
                 booking_room_period_fkey(room, period) -> room",
            ),
            // pg_dump --quote-all-identifiers; `\"char\"` is not `char`.
            (
                "postgres",
                "CREATE TABLE \"public\".\"t\" (\"a\" \"text\" COLLATE \"pg_catalog\".\"C\" NOT NULL, \
                 \"b\" \"uuid\", \"c\" \"pg_catalog\".\"jsonb\", \"d\" \"char\", \"e\" \"text\"[]);",
                "t(a text!, b uuid, c jsonb, d \"char\", e text[])",
            ),
            // Types that have the names of words which end a type.
            (
                "postgres",
                "CREATE TABLE t (a public.storage DEFAULT 'a'::public.storage NOT NULL, b s.options);",
                "t(a public.storage!, b s.options)",
            ),
            (
                "postgres",
                "SET search_path = app; SET search_path TO DEFAULT; CREATE TABLE U&\"d\\0061t\\+000061\" (U&\"a\\\\b\" int);",
                "data(a\\b integer)",
            ),
            (
                "postgres",
                "CREATE TABLE t (a int, UNIQUE (a) INCLUDE (b) WITH (fillfactor = 70) USING INDEX \
                 TABLESPACE x DEFERRABLE INITIALLY DEFERRED, b int);",
                "t(a integer, b integer) t_a_b_key(a)",
            ),
            (
                "mysql",
                "CREATE TABLE d.t (a float(24), b float(25), c long varbinary, e long,
                 f float(7,2)) CHARSET=utf8mb4;",
                "t(a float, b double, c mediumblob, e mediumtext, f float(7,2))",
            ),
            (
                "mysql",
                "USE d; CREATE TABLE t (a bigint NOT SECONDARY DEFAULT NULL, UNIQUE KEY a (a) USING \
                 BTREE COMMENT 'x' KEY_BLOCK_SIZE = 8 INVISIBLE);",
                "t(a bigint) a(a)",
            ),
            (
                "sqlite",
                "CREATE TABLE t (\"id\" INTEGER, a INTEGER, PRIMARY KEY (\"id\" AUTOINCREMENT)) STRICT;",
                "t(id INTEGER!, a INTEGER) PRIMARY KEY(id)",
            ),
            // SQLite needs no comma between constraints, nor a constraint behind a name.
            (
                "sqlite",
                "CREATE TABLE t (a INT REFERENCES o ON INSERT CASCADE, b INT CONSTRAINT x, PRIMARY KEY (a) \
                 ON CONFLICT ABORT UNIQUE (b) CHECK (a > 1) FOREIGN KEY (b) REFERENCES o (id) CONSTRAINT y);",
                "t(a INT, b INT) PRIMARY KEY(a) sqlite_autoindex_t_2(b) 0?(b) -> o 1?(a) -> o",
            ),
            // A quoted name that is no column is a string to SQLite.
            (
                "sqlite",
                "CREATE TABLE t (a INT); CREATE UNIQUE INDEX i ON t (a, \"nope\");",
                "t(a INT) i?(a)",
            ),
        ] {
            let read = read(dialect, text).unwrap();
            assert_eq!(read[0], found, "{text}");
        }
        for (dialect, text) in [
            ("postgres", "CREATE TABLE t (a int, UNIQUE (a) b int);"),
            (
                "postgres",
                "CREATE TABLE t (a int, FOREIGN KEY (a b) REFERENCES t (a));",
            ),
            ("postgres", "CREATE TABLE U&\"a\\00zz\" (a int);"),
            ("sqlite", "CREATE TABLE t (a INT, UNIQUE (a) b INT);"),
        ] {
            assert!(read(dialect, text).is_err(), "{text}");
        }
    }

    /// mysqldump puts the mode into a variable around each trigger, and `ANSI` quotes names.
    #[test]
    fn a_saved_sql_mode_comes_back() {
        let text = "USE d; SET @OLD_SQL_MODE=@@SQL_MODE, SQL_MODE='NO_AUTO_VALUE_ON_ZERO,ANSI';
            CREATE TABLE \"a\" (\"x\" bigint);
            SET @saved_sql_mode = @@sql_mode; SET sql_mode = 'NO_BACKSLASH_ESCAPES';
            CREATE TRIGGER t BEFORE INSERT ON a FOR EACH ROW SET @x = 'a\\';
            SET sql_mode = @saved_sql_mode;
            CREATE TABLE \"b\" (\"x\" bigint COMMENT 'it\\'s');
            SET SQL_MODE=@OLD_SQL_MODE; CREATE TABLE c (x bigint COMMENT \"d\");";
        assert_eq!(
            read("mysql", text).unwrap(),
            ["a(x bigint)", "b(x bigint)", "c(x bigint)"]
        );
        // `ANSI` holds REAL_AS_FLOAT, and `ANSI_QUOTES` does not.
        let text = "USE d; SET sql_mode = 'ANSI_QUOTES'; CREATE TABLE a (x real);
            SET @saved = @@sql_mode, sql_mode = 'STRICT_ALL_TABLES,real_as_float';
            CREATE TABLE b (x real, y double precision); SET sql_mode = @saved;
            CREATE TABLE c (x real); SET sql_mode = 'ANSI'; CREATE TABLE d (x real);
            SET @saved = @@sql_mode, sql_mode = ''; SET sql_mode = @saved;
            CREATE TABLE e (x real);";
        assert_eq!(
            read("mysql", text).unwrap(),
            [
                "a(x double)",
                "b(x float, y double)",
                "c(x double)",
                "d(x float)",
                "e(x float)"
            ]
        );
        for (mode, found) in [
            ("ansi", "float"),
            ("REAL_AS_FLOAT", "float"),
            ("ANSI_QUOTES", "double"),
            ("0", "double"),
            ("('ANSI')", "float"),
            ("(SELECT CONCAT(@@sql_mode, ',REAL_AS_FLOAT'))", "float"),
            (
                "CONCAT_WS(',', @@SESSION.sql_mode, 'NO_ZERO_DATE')",
                "double",
            ),
            ("concat('ANSI,', @never_set)", UNREAD),
            ("REPLACE('REAL_AS_FLOAT', 'REAL_AS_FLOAT', '')", UNREAD),
            ("REPLACE(@@sql_mode, 'STRICT_ALL_TABLES', '')", "double"),
            ("@never_set", UNREAD),
            ("1", UNREAD),
        ] {
            let text = format!("USE d; SET SESSION sql_mode := {mode}; CREATE TABLE a (x real);");
            assert_eq!(
                read("mysql", &text).unwrap(),
                [format!("a(x {found})")],
                "{mode}"
            );
        }
    }

    /// The type of a `REAL` whose mode the reader does not know.
    const UNREAD: &str = "real under a sql_mode that is not read";

    /// SQLite's old way to rename leaves the foreign keys at the old name while it checks none.
    #[test]
    fn a_rename_of_sqlites_old_mode_moves_no_foreign_key() {
        let (old, new) = ("b(x INTEGER) 0?(x) -> a", "b(x INTEGER) 0?(x) -> c");
        for (before, found) in [
            ("", new),
            ("PRAGMA legacy_alter_table = ON;", old),
            ("PRAGMA main.legacy_alter_table(1);", old),
            (
                "PRAGMA legacy_alter_table = 'yes'; PRAGMA legacy_alter_table = 0;",
                new,
            ),
            ("PRAGMA legacy_alter_table;", new),
            (
                "PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = ON;",
                new,
            ),
            // Inside a transaction SQLite does not read this one.
            (
                "PRAGMA legacy_alter_table = ON; BEGIN; PRAGMA foreign_keys = ON;",
                old,
            ),
            (
                "PRAGMA legacy_alter_table = ON; BEGIN; COMMIT; PRAGMA foreign_keys = ON;",
                new,
            ),
        ] {
            let text = format!(
                "CREATE TABLE a (id INTEGER) STRICT; CREATE TABLE b (x INTEGER REFERENCES a) STRICT;
                {before} ALTER TABLE a RENAME TO c;"
            );
            let mut read = read("sqlite", &text).unwrap();
            assert_eq!(read.remove(0), found, "{before}");
        }
    }

    #[test]
    fn a_name_without_a_schema_is_refused_in_its_targets_words() {
        let postgres =
            "SELECT pg_catalog.set_config('search_path', '', false); CREATE TABLE a (b int);";
        assert!(
            read("postgres", postgres)
                .unwrap_err()
                .contains("a has no schema, since search_path")
        );
        assert!(
            read("mysql", "CREATE TABLE a (b int);")
                .unwrap_err()
                .contains("mysqldump")
        );
    }

    /// No cut and no changed byte of a dump brings the reader down.
    #[test]
    fn a_damaged_dump_is_read_or_refused() {
        for (dialect, text) in [
            (
                "postgres",
                "SET search_path = a;\nCREATE TABLE p (i bigint NOT NULL, \"T x\" numeric(9,2)[] \
                 DEFAULT '{1}'::numeric[], g text GENERATED ALWAYS AS (lower('A''b')) STORED COLLATE \"C\") \
                 PARTITION BY RANGE (i);\nCREATE TABLE c () INHERITS (p);\nCREATE FUNCTION f() RETURNS int \
                 LANGUAGE sql AS $q$ SELECT 1; $q$;\nALTER TABLE ONLY p ADD CONSTRAINT k PRIMARY KEY (i), \
                 ADD CONSTRAINT r FOREIGN KEY (i) REFERENCES p (i) ON DELETE CASCADE DEFERRABLE NOT VALID;\n\
                 CREATE UNIQUE INDEX u ON ONLY p USING btree (lower(g), i DESC) WHERE (i > 0);\n\
                 COPY p (i) FROM stdin;\n1\ta\\tb\n\\.\n/* a /* b */ */ COMMENT ON TABLE p IS E'\\'';\n",
            ),
            (
                "mysql",
                "/*!40101 SET SQL_MODE='ANSI_QUOTES' */;\nUSE `d`;\nCREATE TABLE `t` (`i` int(11) unsigned NOT NULL \
                 AUTO_INCREMENT, `e` enum('a','b''c') CHARACTER SET utf8mb4 COLLATE utf8mb4_bin DEFAULT 'a' \
                 /*!80023 INVISIBLE */, `v` int GENERATED ALWAYS AS ((`i` + 1)) VIRTUAL, PRIMARY KEY (`i`), \
                 UNIQUE KEY `u` (`e`(3) DESC,(lower(`e`))), CONSTRAINT `f` FOREIGN KEY (`i`) REFERENCES \
                 `d`.`t` (`i`)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;\nDELIMITER ;;\nCREATE TRIGGER x BEFORE \
                 INSERT ON t FOR EACH ROW BEGIN SET @a = 1; END ;;\nDELIMITER ;\n",
            ),
            (
                "duckdb",
                "CREATE SCHEMA s;\nCREATE TYPE m AS ENUM ( 'a,b' );\nCREATE TABLE s.t(i BIGINT PRIMARY KEY, \
                 st STRUCT(x BIGINT, \"y z\" DECIMAL(12,2)[]), n DECIMAL(5,1) CHECK((n > 0)), UNIQUE(i, n), \
                 FOREIGN KEY (i) REFERENCES s.t(i));\nCREATE UNIQUE INDEX q ON s.t(n);\n",
            ),
            (
                "sqlite",
                "CREATE TABLE [t t] (i INTEGER PRIMARY KEY, 'q' TEXT NOT NULL DEFAULT (1), UNIQUE (q COLLATE \
                 NOCASE)) STRICT, WITHOUT ROWID;\nCREATE UNIQUE INDEX u ON [t t] (q) WHERE i > 0;\nCREATE \
                 TRIGGER r AFTER INSERT ON [t t] BEGIN SELECT CASE 1 WHEN 1 THEN 2 END; END;\n",
            ),
        ] {
            assert!(read(dialect, text).is_ok(), "{:?}", read(dialect, text));
            for at in (0..text.len()).filter(|at| text.is_char_boundary(*at)) {
                let _ = read(dialect, &text[..at]);
                for new in [
                    "", "(", ")", ";", ",", "'", "\"", "`", "$", "\\", "\n", "\0",
                ] {
                    let changed = [&text[..at], new, &text[at + 1..]].concat();
                    let _ = read(dialect, &changed);
                }
            }
        }
    }
}
