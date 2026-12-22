//! Render a checked statement and its review evidence together.
use pietto_cli_text::cli_json::{json_int, json_object, json_str};
use pietto_syntax::change::{
    Action, Column, Filter, Kind, Literal, Name, Predicate, Relation, Statement, Value,
};
use pyvalue::json::{Key, Value as Json};

pub(super) struct Target<'a>(pub(super) &'a str);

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

    fn column(&self, column: &Column) -> String {
        let ty = match (self.0, column.kind) {
            ("sqlite", Kind::Int | Kind::Bool) => "INTEGER",
            (_, Kind::Int) => "BIGINT",
            (_, Kind::Bool) => "BOOLEAN",
            (_, Kind::Text) => "TEXT",
        };
        let null = if column.nullable { "" } else { " NOT NULL" };
        format!("{} {ty}{null}", self.quote(&column.name))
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

    pub(super) fn emit(&self, step: &Statement) -> Json {
        let name = self.quote(&step.table.name);
        let table = match &step.table.namespace {
            None => name.clone(),
            Some(schema) => format!("{}.{name}", self.quote(schema)),
        };
        let (kind, sql) = match &step.action {
            Action::Create(fields) => {
                let fields = fields
                    .iter()
                    .map(|f| self.column(f))
                    .collect::<Vec<_>>()
                    .join(", ");
                ("create_table", format!("CREATE TABLE {table} ({fields})"))
            }
            Action::Add(field) => (
                "add_column",
                format!("ALTER TABLE {table} ADD COLUMN {}", self.column(field)),
            ),
            Action::Rename(from, to) => (
                "rename_column",
                format!(
                    "ALTER TABLE {table} RENAME COLUMN {} TO {}",
                    self.quote(from),
                    self.quote(to)
                ),
            ),
            Action::Drop => ("drop_table", format!("DROP TABLE {table}")),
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
