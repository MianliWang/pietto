//! Render a checked statement and its review evidence together.
use pietto_cli_text::cli_json::{json_int, json_object, json_str};
use pietto_syntax::change::{
    Action, Column, Filter, Kind, Literal, Name, Predicate, Relation, Statement, Value,
};
use pyvalue::{
    hashlib::{sha256_digest, sha256_hexdigest},
    json::{Key, Value as Json},
};
use std::collections::BTreeMap;

pub(super) struct Target<'a>(pub(super) &'a str);

/// The MySQL CHECKs of the Bool columns that a change declared: the column by table and number.
type Checks = BTreeMap<(String, u32), String>;

impl Target<'_> {
    /// PostgreSQL looks in its own `pg_catalog`, where every name starts with `pg_`, before the
    /// schemas of the search path: a bare `pg_settings` is the system view, also in the
    /// statements behind a `CREATE TABLE pg_settings`.
    pub(super) fn takes_for_its_own(&self, table: &Relation) -> bool {
        self.0 == "postgres" && table.namespace.is_none() && table.name.text.starts_with("pg_")
    }

    // Physical names are checked ASCII identifiers. Backticks also prevent
    // SQLite from treating an unknown double-quoted column as a string.
    fn quote(&self, name: &Name) -> String {
        let quote = if matches!(self.0, "mysql" | "sqlite") {
            '`'
        } else {
            '"'
        };
        format!("{quote}{}{quote}", name.text)
    }

    /// Text compares by code point on every target, as Pietto's `==` does. MySQL and SQLite
    /// store a Bool as an integer, so a CHECK keeps other writers to 0 and 1.
    fn column(&self, table: &Relation, column: &Column, checks: &mut Checks) -> String {
        let name = self.quote(&column.name);
        let ty = match (self.0, column.kind) {
            ("sqlite", Kind::Int | Kind::Bool) => "INTEGER",
            (_, Kind::Int) => "BIGINT",
            (_, Kind::Bool) => "BOOLEAN",
            ("postgres" | "duckdb", Kind::Text) => "TEXT COLLATE \"C\"",
            ("mysql", Kind::Text) => "TEXT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin",
            (_, Kind::Text) => "TEXT",
        };
        let null = if column.nullable { "" } else { " NOT NULL" };
        let check = match (self.0, column.kind) {
            ("mysql", Kind::Bool) => format!(" {}", self.bool_check(table, &column.name, checks)),
            ("sqlite", Kind::Bool) => format!(" CHECK ({name} IN (0, 1))"),
            _ => String::new(),
        };
        format!("{name} {ty}{null}{check}")
    }

    fn table(&self, table: &Relation) -> String {
        let name = self.quote(&table.name);
        match &table.namespace {
            None => name,
            Some(schema) => format!("{}.{name}", self.quote(schema)),
        }
    }

    /// MySQL's Bool CHECK, under the first number from the column's own that no other column of the
    /// table holds at this point of the change.
    fn bool_check(&self, table: &Relation, column: &Name, checks: &mut Checks) -> String {
        let mut key = (self.table(table), check_number(column));
        while checks.contains_key(&key) {
            key.1 += 1;
        }
        let name = check_name(&table.name, column, key.1);
        checks.insert(key, column.text.clone());
        format!("CONSTRAINT {name} CHECK ({} IN (0, 1))", self.quote(column))
    }

    fn value(&self, value: &Literal) -> String {
        match &value.value {
            Value::None => "NULL".into(),
            Value::Text(text) => format!("'{}'", text.replace('\'', "''")),
            Value::Int(i) => i.to_string(),
            Value::Bool(b) if self.0 == "sqlite" => u8::from(*b).to_string(),
            Value::Bool(true) => "TRUE".into(),
            Value::Bool(false) => "FALSE".into(),
        }
    }

    fn filter(&self, table: &str, (column, predicate): &Filter) -> String {
        let field = format!("{table}.{}", self.quote(column));
        match predicate {
            Predicate::Equal(value) => format!("{field} = {}", self.value(value)),
            Predicate::Null { negated: true } => format!("{field} IS NOT NULL"),
            Predicate::Null { negated: false } => format!("{field} IS NULL"),
        }
    }

    pub(super) fn emit(&self, steps: &[Statement]) -> Vec<Json> {
        let mut checks = Checks::new();
        steps
            .iter()
            .map(|s| self.statement(s, &mut checks))
            .collect()
    }

    fn statement(&self, step: &Statement, checks: &mut Checks) -> Json {
        let name = self.quote(&step.table.name);
        let table = self.table(&step.table);
        let mut declare = |column: &Column| self.column(&step.table, column, checks);
        let (kind, sql) = match &step.action {
            Action::Create(fields) => {
                let fields = fields.iter().map(declare).collect::<Vec<_>>().join(", ");
                let strict = if self.0 == "sqlite" { " STRICT" } else { "" };
                (
                    "create_table",
                    format!("CREATE TABLE {table} ({fields}){strict}"),
                )
            }
            Action::Add(field) => (
                "add_column",
                format!("ALTER TABLE {table} ADD COLUMN {}", declare(field)),
            ),
            Action::Rename(from, to) => {
                let mut rename =
                    format!("RENAME COLUMN {} TO {}", self.quote(from), self.quote(to));
                let declared = checks
                    .iter()
                    .find(|((t, _), column)| *t == table && **column == from.text);
                if let Some(key) = declared.map(|(key, _)| key.clone()) {
                    checks.remove(&key);
                    let drop = check_name(&step.table.name, from, key.1);
                    let add = self.bool_check(&step.table, to, checks);
                    rename = format!("DROP CHECK {drop}, {rename}, ADD {add}");
                }
                ("rename_column", format!("ALTER TABLE {table} {rename}"))
            }
            Action::Drop => {
                checks.retain(|(t, _), _| *t != table);
                ("drop_table", format!("DROP TABLE {table}"))
            }
            Action::Insert(row) => {
                let columns = row
                    .iter()
                    .map(|(field, _)| self.quote(field))
                    .collect::<Vec<_>>()
                    .join(", ");
                let values = row
                    .iter()
                    .map(|(_, value)| self.value(value))
                    .collect::<Vec<_>>()
                    .join(", ");
                (
                    "insert",
                    format!("INSERT INTO {table} ({columns}) VALUES ({values})"),
                )
            }
            Action::Update(values, filter) => {
                let pairs = values
                    .iter()
                    .map(|(field, value)| format!("{} = {}", self.quote(field), self.value(value)))
                    .collect::<Vec<_>>()
                    .join(", ");
                (
                    "update",
                    format!(
                        "UPDATE {table} SET {pairs} WHERE {}",
                        self.filter(&name, filter)
                    ),
                )
            }
            Action::Delete(filter) => (
                "delete",
                format!("DELETE FROM {table} WHERE {}", self.filter(&name, filter)),
            ),
        };

        let Json::Object(mut fields) = json_object([
            ("kind", json_str(kind)),
            ("sql", json_str(sql)),
            ("line", json_int(step.span.line.into())),
            ("column", json_int(step.span.column.into())),
            ("binding", json_str("unknown")),
            ("namespace", json_str("not_checked")),
            ("temporary_objects", json_str("not_checked")),
            (
                "columns",
                json_str(if step.external {
                    "external_unverified"
                } else {
                    "file_declarations"
                }),
            ),
        ]) else {
            unreachable!("statement report is a JSON object")
        };
        let mut add = |key: &str, value| fields.push((Key::Str(key.into()), value));
        if let Some(shape) = &step.shape {
            add(
                "shape",
                json_object([
                    ("name", json_str(&shape.name.text)),
                    ("line", json_int(shape.name.span.line.into())),
                    ("column", json_int(shape.name.span.column.into())),
                ]),
            );
        }
        if let Some(span) = &step.predicate_declaration {
            add("predicate_declaration_line", json_int(span.line.into()));
            add("predicate_declaration_column", json_int(span.column.into()));
            add("comparison", json_str("native"));
        }
        match &step.action {
            Action::Update(..) | Action::Delete(..) => {
                add("review", json_str("predicate_may_match_every_row"))
            }
            Action::Drop => add("review", json_str("removes_table_and_data")),
            _ => (),
        }
        Json::Object(fields)
    }
}

/// MySQL refuses to rename a column that a CHECK reads, so a rename drops and re-adds the
/// CHECK by its name, which must be unique in the schema (the table's namespace). MySQL names a
/// CHECK `<table>_chk_<n>` itself and gives a CHECK of that form its table's new name: a rename
/// keeps what follows `_chk_`, but an ALTER TABLE that also changes the table keeps only a
/// number. So the name ends in one, and the table can be created again under its old name. For a
/// table of more than 50 characters the name would pass 64; it is the column's first 47
/// characters and 16 hex digits of SHA-256 of `table.column`.
fn check_name(table: &Name, column: &Name, number: u32) -> String {
    let (table, column) = (&table.text, &column.text);
    if table.len() <= 50 {
        return format!("`{table}_chk_{number}`");
    }
    let digest = sha256_hexdigest(format!("{table}.{column}").as_bytes());
    let prefix = column.get(..47).unwrap_or(column);
    format!("`{prefix}_{}`", digest.get(..16).unwrap_or(&digest))
}

/// A column's own CHECK number: 100000000, so that it always has nine digits, plus the first 7
/// hex digits of SHA-256 of its name.
fn check_number(column: &Name) -> u32 {
    let [a, b, c, d, ..] = sha256_digest(column.text.as_bytes());
    100_000_000 + (u32::from_be_bytes([a, b, c, d]) >> 4)
}
