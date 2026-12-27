//! The values of an `enum` in the SQL of a project: one order on each target, the declaration's.
//!
//! PostgreSQL compares, groups and orders them in the type of their column and shows a label in the
//! statement's last SELECT alone. MySQL reads a label as a text at each use and compares two by
//! their numbers: those of the ENUM where a relation hands its column on as it is, else the place
//! of the text in the declaration.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, EnumDef, Id};
use pietto_plan::_project::project_sql_emission_parameters::{
    LabelCarrier, PyValue, Site, plain_text, scalar_token,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::py::SQLLiteralOrSQLParameter;
use pietto_project_core::_project::model::{ProjectResolvedType, ProjectResolvedTypeKind};
use pietto_semantic::semantic::model::{ResolvedType, TypeKind};
use pyvalue::PyStr;
use pyvalue::json::Value;

use crate::_project::project_sql_emission_ast::{RowColumn, Unit};
use crate::_project::project_sql_emission_contract::{BoundField, retained_json, str_of};
use crate::_project::project_sql_emission_joins::JoinOutput;
use crate::_project::project_sql_emission_rows::{
    self as rows, Dict, PlanRef, ReadCast, Realization, RowValue, SQLOperation, StageColumn, dict,
};
use crate::py::ResultColumnOrResultGroupColumn::{ResultColumn, ResultGroupColumn};

/// The tag of the values of each `enum`. The type's own name says nothing to the emitter.
pub const TAG: &str = "Enum";

/// The tag of a value of this type, None for one that no realization has.
pub fn value_tag(resolved: &ResolvedType) -> Option<&str> {
    match resolved.kind {
        TypeKind::Builtin => Some(&resolved.name),
        TypeKind::Enum => Some(TAG),
        _ => None,
    }
}

/// `value_tag` of the type of a row's field.
pub fn field_tag(resolved: &ProjectResolvedType) -> Option<&str> {
    match resolved.kind {
        ProjectResolvedTypeKind::Builtin => Some(&resolved.name),
        ProjectResolvedTypeKind::Enum => Some(TAG),
        _ => None,
    }
}

/// The name of a type in the compiled records, which have `TAG` for each `enum`.
pub fn recorded(resolved: &ResolvedType) -> &str {
    value_tag(resolved).unwrap_or(&resolved.name)
}

/// `recorded` of the type of a row's field.
pub fn recorded_field(resolved: &ProjectResolvedType) -> &str {
    field_tag(resolved).unwrap_or(&resolved.name)
}

/// The labels of a contract's `enum` domain, in the order of the database.
fn labels(domain: &Dict) -> Option<Vec<&str>> {
    match domain.get("labels")? {
        Value::Array(labels) => labels.iter().map(str_of).collect(),
        _ => None,
    }
}

/// Whether the contract's labels of this field are those of its `enum`, in its order. Any other
/// field has none.
pub fn declared(ast: &Ast, field: &BoundField) -> bool {
    let value = retained_json(&field.representation);
    value.is_some_and(|value| states(ast, field.enumeration, &value))
}

/// `declared` of a field with this `enum`, or none, and this representation in the contract.
pub fn states(ast: &Ast, declared: Option<Id<EnumDef>>, representation: &Value) -> bool {
    let Some(declared) = declared.map(|labels| &ast.get(labels).members) else {
        return true;
    };
    stated(representation).is_some_and(|labels| &labels == declared)
}

/// The labels of a representation in the contract.
fn stated(representation: &Value) -> Option<Vec<String>> {
    let (.., domain) = rows::representation_parts(representation)?;
    Some(labels(&domain)?.into_iter().map(str::to_owned).collect())
}

/// The contract's labels of a field.
pub fn contracted(field: &BoundField) -> Option<Vec<String>> {
    stated(&retained_json(&field.representation)?)
}

/// What repairs a field that is not `declared`.
pub fn labels_way(ast: &Ast, field: &BoundField) -> Option<String> {
    let declared = ast.get(field.enumeration?);
    let contracted = contracted(field)?;
    let (column, name) = (&field.column, &declared.name);
    let [contracted, members] = labels_shown(&contracted, &declared.members);
    Some(format!(
        "The contract gives {column} the labels {contracted}, and enum {name} has {members}: write \
         the enum in the order of the database."
    ))
}

/// Two lists of labels that differ, for a message: whole where both are short, else up to the first
/// label that differs.
pub fn labels_shown(one: &[String], other: &[String]) -> [String; 2] {
    let both = [one, other];
    if both.iter().all(|labels| labels.len() <= 10) {
        return both.map(|labels| labels.join(", "));
    }
    let at = (one.iter().zip(other)).take_while(|(a, b)| a == b).count();
    both.map(|labels| match labels.get(at) {
        Some(label) => format!("... {label} ... (label {} of {})", at + 1, labels.len()),
        None => format!("... ({} labels)", labels.len()),
    })
}

/// The value that a read of a column of this storage gives. PostgreSQL keeps the column's type, and
/// MySQL gives a text of the binary collation (`StageColumn::char_source`).
pub fn read(realization: &Arc<Realization>) -> Arc<Realization> {
    if !rows::kind_is(&realization.storage, "my_enum") {
        return realization.clone();
    }
    let mut value = (**realization).clone();
    value.storage = dict(&[("kind", "my_utf8mb4_text")]);
    Arc::new(value)
}

/// Whether PostgreSQL or MySQL holds `value` as every value of its `enum`.
pub fn carried(value: &Realization) -> bool {
    let held = |kind| rows::kind_is(&value.storage, kind);
    value.tag == TAG
        && rows::kind_is(&value.domain, "enum")
        && (held("pg_enum") || held("my_utf8mb4_text"))
}

/// The carrier that a label beside `value` takes, if `value` is an `enum` that is not a bare NULL.
pub fn carrier(ast: &Ast, value: &RowValue, family: &str) -> Option<Arc<LabelCarrier>> {
    if matches!(value, RowValue::SQLNull(_)) {
        return None;
    }
    let of = rows::realization_of(ast, value, family);
    carried(&of).then(|| {
        Arc::new(LabelCarrier {
            storage: of.storage.clone(),
            domain: of.domain.clone(),
        })
    })
}

/// The type to which the SQL casts a label: the one of the column on PostgreSQL, else its own.
pub fn physical(storage: &Dict, own: &str) -> String {
    if rows::kind_is(storage, "pg_enum") {
        "pg_enum"
    } else {
        own
    }
    .to_owned()
}

/// Whether PostgreSQL holds this value in the type of its column.
pub fn native(value: Option<&Realization>) -> bool {
    value.is_some_and(|value| rows::kind_is(&value.storage, "pg_enum"))
}

/// The end of the CAST of a value to its label.
pub fn label_close(family: &str) -> &'static str {
    if family == "postgres" {
        " AS pg_catalog.text)"
    } else {
        " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    }
}

/// Whether this column is an `enum`.
pub fn ordered(column: &StageColumn) -> bool {
    (column.realization.as_deref()).is_some_and(|value| value.tag == TAG)
}

/// Whether MySQL compares the operands of this test by their numbers, as it orders two `enum`s.
pub fn numbers(ast: &Ast, family: &str, test: &SQLOperation) -> bool {
    family == "mysql"
        && (test.operands.iter()).any(|value| rows::realization_of(ast, value, family).tag == TAG)
}

/// The outputs of the relations of a MySQL statement that are ENUMs, by their ports: the column of a
/// source as it is (`rows::handed_on`), out of SELECTs alone. MySQL makes a text of an ENUM in each
/// function and in a UNION ALL, which a FULL and an asof JOIN are, and `x + 0` of a text is 0.
pub fn handed(family: &str, units: &[Unit]) -> HashSet<PlanRef> {
    let mut handed = HashSet::new();
    if family != "mysql" {
        return handed;
    }
    for unit in units {
        let outputs: Vec<(&StageColumn, &StageColumn)> = match unit {
            Unit::Row(body)
                if body
                    .aggregation
                    .as_ref()
                    .is_none_or(|own| own.sets.is_empty()) =>
            {
                (body.columns.iter())
                    .filter_map(|column| match column {
                        RowColumn::Carry(c) => Some((&*c.read, &*c.column)),
                        RowColumn::AggregateKey(c) => Some((&*c.read, &*c.column)),
                        RowColumn::AggregateProjection(c) => Some((&*c.read, &*c.column)),
                        RowColumn::WindowProjection(c) => Some((&*c.read, &*c.column)),
                        RowColumn::Value(c) => match &c.value {
                            RowValue::SQLStageReference(read) => Some((&*read.column, &*c.column)),
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect()
            }
            Unit::Result(body) => (body.columns.iter())
                .filter_map(|column| match column {
                    ResultColumn(c) => Some((&*c.read, &*c.column)),
                    ResultGroupColumn(_) => None,
                })
                .collect(),
            Unit::Join(body)
                if body.authored_kind() != AuthoredJoinKind::Full && body.latest.is_none() =>
            {
                (body.columns.iter())
                    .filter_map(|column| match column {
                        JoinOutput::Column(c) => Some((&*c.read, &*c.column)),
                        _ => None,
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        for (read, shown) in outputs {
            if rows::handed_on(unit, read, shown) && held(read, &handed) {
                handed.insert(shown.terminal.clone());
            }
        }
    }
    handed
}

/// The cast of a key of MySQL's grouping sets, one text in each clause of a SELECT: a WITH ROLLUP and
/// the UNION ALL of several make a text of an ENUM.
pub fn set_key_cast<'a>(
    unit: &Unit,
    read: &'a StageColumn,
    shown: &StageColumn,
) -> Option<ReadCast<'a>> {
    let label = read.char_source().filter(|cast| *cast == ReadCast::Label);
    label.or_else(|| rows::shown_cast(unit, read, shown))
}

/// Whether `column` is an ENUM as MySQL stores it: a column of a source, or one of `handed`.
pub fn held(column: &StageColumn, handed: &HashSet<PlanRef>) -> bool {
    column.char_source() == Some(ReadCast::Label)
        && (column.source_port.as_ref() == Some(&column.terminal)
            || handed.contains(&column.terminal))
}

/// `held` of the column that `value` is.
pub fn held_value(value: &RowValue, handed: &HashSet<PlanRef>) -> bool {
    match value {
        RowValue::SQLStageReference(read) => held(&read.column, handed),
        RowValue::SQLCapturedReference(read) => held(&read.column, handed),
        _ => false,
    }
}

/// Whether the column at `position` of an equality or a list stands beside labels alone. Then MySQL
/// compares it by the binary collation of the labels without a cast, and an index of an ENUM serves
/// the test.
pub fn beside_labels(value: &SQLOperation, position: usize) -> bool {
    let column = match value.operands.get(position) {
        Some(RowValue::SQLStageReference(read)) => &read.column,
        Some(RowValue::SQLCapturedReference(read)) => &read.column,
        _ => return false,
    };
    let label =
        |value: &RowValue| matches!(value, RowValue::SQLAnchor(anchor) if anchor.label.is_some());
    column.char_source() == Some(ReadCast::Label)
        && (value.operands.iter().enumerate()).all(|(at, other)| at == position || label(other))
}

/// The place, from 1, of a label that the SQL holds as a literal, with the literal's site.
pub fn written_place<'v>(ast: &Ast, value: &'v RowValue) -> Option<(usize, &'v Site)> {
    let RowValue::SQLAnchor(anchor) = value else {
        return None;
    };
    let SQLLiteralOrSQLParameter::SQLLiteral(literal) = &anchor.operand else {
        return None;
    };
    let text = rows::literal_text(ast, value)?;
    let labels = labels(&anchor.label.as_ref()?.domain)?;
    let at = labels.iter().position(|label| *label == text)?;
    Some((at + 1, &literal.site))
}

/// The end of `NULLIF(FIELD(x, ...), 0)`, the place of a label: FIELD gives 0 for None.
pub fn place_close(value: &Realization) -> Result<String, Raised> {
    let labels = labels(&value.domain).ok_or_else(|| Raised::new("ValueError", "enum labels"))?;
    let labels: Vec<String> = (labels.into_iter())
        .map(|label| match plain_text(label) {
            true => format!("'{label}'"),
            false => scalar_token("Text", &PyValue::Str(PyStr::from(label)), "mysql"),
        })
        .collect();
    Ok(format!(", {}), 0)", labels.join(", ")))
}

/// `value` as the statement's last SELECT shows it: an `enum` as the text of its label, whose domain
/// has the `labels`. Any other value is itself.
pub fn shown(value: &Arc<Realization>, family: &str) -> Arc<Realization> {
    let Some(names) = value.domain.get("labels").filter(|_| carried(value)) else {
        return value.clone();
    };
    let widest = (labels(&value.domain).into_iter().flatten())
        .map(|label| label.chars().count())
        .max();
    let (storage, encoding, collation) = match family {
        "postgres" => ("pg_text", "UTF8", "C"),
        _ => ("my_utf8mb4_text", "utf8mb4", "utf8mb4_0900_bin"),
    };
    let mut domain = dict(&[
        ("kind", "text"),
        ("encoding", encoding),
        ("collation", collation),
        ("padding", "NO PAD"),
    ]);
    let widest = widest.and_then(|widest| i64::try_from(widest).ok());
    domain.insert(
        "max_characters".to_owned(),
        rows::int_value(widest.unwrap_or(0)),
    );
    domain.insert("labels".to_owned(), names.clone());
    Arc::new(Realization::new(
        "Text",
        dict(&[("kind", storage)]),
        value.nullable.clone(),
        domain,
        None,
    ))
}
