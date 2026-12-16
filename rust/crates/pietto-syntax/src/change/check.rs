//! Check declarations in source order within one change. External names
//! are requirements, never evidence that a database contains those columns.
use super::{
    Action, Assignment, Column, Filter, Kind, Literal, Name, Predicate, R, Span, Statement, Value,
    error,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum Field<'a> {
    Known(&'a Column),
    External,
    Removed,
}

#[derive(Default)]
struct Table<'a> {
    declared: bool,
    fields: BTreeMap<&'a str, Field<'a>>,
    required: usize,
}

impl<'a> Table<'a> {
    fn add(&mut self, name: &'a Name, field: Field<'a>) -> R<()> {
        if matches!(
            self.fields.get(name.text.as_str()),
            Some(Field::Known(_) | Field::External)
        ) {
            return Err(error(
                &name.span,
                "A column of this name already exists in the table.",
            ));
        }
        self.fields.insert(&name.text, field);
        Ok(())
    }

    fn require(&mut self, name: &'a Name) -> R<Field<'a>> {
        match self.fields.get(name.text.as_str()) {
            Some(Field::Removed) => Err(error(
                &name.span,
                "This column was renamed earlier in the change.",
            )),
            Some(field) => Ok(*field),
            None if self.declared => Err(error(
                &name.span,
                "This change does not declare the column on the selected table.",
            )),
            None => {
                self.fields.insert(&name.text, Field::External);
                Ok(Field::External)
            }
        }
    }

    fn assign(&mut self, start: &Span, values: &'a [Assignment], insert: bool) -> R<()> {
        let mut seen = BTreeSet::new();
        let mut supplied = 0;
        for (name, value) in values {
            if !seen.insert(&name.text) {
                return Err(error(
                    &name.span,
                    "Assign each column only once in the statement.",
                ));
            }
            if let Field::Known(column) = self.require(name)? {
                check_value(column, value)?;
                supplied += usize::from(!column.nullable);
            }
        }
        if insert && supplied != self.required {
            return Err(error(
                start,
                "The insert must supply every required column declared for the table.",
            ));
        }
        Ok(())
    }

    fn filter(&mut self, (name, predicate): &'a Filter) -> R<Span> {
        // Quoting an absent name can still bind a built-in or a whole row.
        let Field::Known(column) = self.require(name)? else {
            return Err(error(
                &name.span,
                "An update or delete predicate needs a typed column from an earlier create table or add column in the same change.",
            ));
        };
        match predicate {
            Predicate::Equal(value) => check_value(column, value)?,
            Predicate::Null { negated: true } if !column.nullable => {
                return Err(error(
                    &name.span,
                    "This column is required. 'is not None' would match every row.",
                ));
            }
            Predicate::Null { .. } => (),
        }
        Ok(column.name.span.clone())
    }
}

fn check_value(column: &Column, value: &Literal) -> R<()> {
    match (&value.value, column.kind) {
        (Value::Int(_), Kind::Int)
        | (Value::Bool(_), Kind::Bool)
        | (Value::Text(_), Kind::Text) => Ok(()),
        (Value::None, _) if column.nullable => Ok(()),
        (Value::None, _) => Err(error(
            &value.span,
            "This required column cannot receive None.",
        )),
        _ => Err(error(
            &value.span,
            "The literal does not match the declared column type.",
        )),
    }
}

pub(super) fn validate(statements: &mut [Statement]) -> R<Vec<String>> {
    let mut tables = BTreeMap::<(Option<&str>, &str), Option<Table<'_>>>::new();
    let mut qualified = BTreeMap::new();
    let mut external = Vec::new();
    for step in statements {
        let name = step.table.name.text.as_str();
        let prefix = step.table.namespace.as_ref().map(|n| n.text.as_str());
        if qualified
            .insert(name, prefix.is_some())
            .is_some_and(|old| old != prefix.is_some())
        {
            return Err(error(
                &step.table.name.span,
                "Use a consistent namespace for this table throughout the change.",
            ));
        }
        if let Action::Create(columns) = &step.action {
            if matches!(tables.get(&(prefix, name)), Some(Some(_))) {
                return Err(error(
                    &step.table.name.span,
                    "This table is already present at this point in the change.",
                ));
            }
            let mut table = Table {
                declared: true,
                ..Table::default()
            };
            for column in columns {
                table.add(&column.name, Field::Known(column))?;
                table.required += usize::from(!column.nullable);
            }
            tables.insert((prefix, name), Some(table));
            continue;
        }
        let entry = tables.entry((prefix, name)).or_insert_with(|| {
            external.push(match prefix {
                Some(prefix) => format!("{prefix}.{name}"),
                None => name.to_owned(),
            });
            Some(Table::default())
        });
        let table = entry.as_mut().ok_or_else(|| {
            error(
                &step.table.name.span,
                "This table was dropped earlier in the change.",
            )
        })?;
        step.external = !table.declared;
        match &step.action {
            Action::Create(_) => unreachable!(),
            Action::Drop => *entry = None,
            Action::Add(column) => {
                if !column.nullable {
                    return Err(error(
                        &column.name.span,
                        "A new column on an existing table must admit None. Write its type with '| None'.",
                    ));
                }
                table.add(&column.name, Field::Known(column))?;
            }
            Action::Rename(before, after) => {
                let field = table.require(before)?;
                table.add(after, field)?;
                table.fields.insert(&before.text, Field::Removed);
            }
            Action::Insert(values) => table.assign(&step.span, values, true)?,
            Action::Update(values, filter) => {
                table.assign(&step.span, values, false)?;
                step.predicate_declaration = Some(table.filter(filter)?);
            }
            Action::Delete(filter) => step.predicate_declaration = Some(table.filter(filter)?),
        }
    }
    Ok(external)
}
