//! Physical tables, literal relations and the statement's own relations keep their distinct plan
//! identities.
use super::*;
use pietto_plan::_project::project_sql_plan::ProjectSQLDefinition;
use pietto_plan::_project::project_sql_plan_sets::ProjectSQLSetBody;
use pietto_plan::_project::project_sql_plan_values::ProjectSQLValuesBody;
use pietto_project_core::_project::project_values::ProjectValuesLiteral as V;

#[derive(Clone)]
pub enum Input {
    Table(Arc<ProjectSQLSourceBinding>),
    Values(Arc<ProjectSQLValuesBody>),
    Relation(Relation),
    /// The rows of a set operation, whose operands are the inputs after it.
    Set(Arc<ProjectSQLSetBody>),
}

/// A definition that an earlier SELECT of the statement writes.
#[derive(Clone)]
pub struct Relation {
    pub unit: usize,
    pub definition: Arc<ProjectSQLDefinition>,
    /// The positions of the exports that the SELECT writes, in column order.
    pub written: Vec<usize>,
    /// How many columns the SELECT has. The last can be one that nothing names.
    pub columns: usize,
}

impl Input {
    pub(super) fn id(&self) -> &Arc<Ref> {
        match self {
            Self::Table(t) => &t.r#ref,
            Self::Values(b) => &b.definition,
            Self::Relation(r) => &r.definition.r#ref,
            Self::Set(b) => &b.definition,
        }
    }

    pub(super) fn ports(&self, plan: &ProjectSQLPlan) -> Vec<Arc<ProjectSQLPort>> {
        let exports = |definition: &Arc<Ref>| {
            (plan.bindings.definitions.iter())
                .find(|d| d.r#ref == *definition)
                .map(|d| d.exports.clone())
                .unwrap_or_default()
        };
        match self {
            Self::Table(t) => _ports(plan, t),
            Self::Values(b) => exports(&b.definition),
            Self::Set(b) => exports(&b.definition),
            Self::Relation(r) => r.definition.exports.clone(),
        }
    }

    /// The column of the SQL input that holds the field at `position`. A relation leaves out the
    /// fields that nothing reads.
    pub(super) fn column(&self, position: usize) -> Option<usize> {
        match self {
            Self::Relation(r) => r.written.iter().position(|w| *w == position),
            _ => Some(position),
        }
    }

    pub(super) fn entry(&self, contract: &SQLiteContract) -> Option<Arc<SQLiteSource>> {
        let Self::Table(t) = self else { return None };
        let owner = t.source.owner();
        let mut entries = contract
            .sources
            .iter()
            .filter(|s| Arc::ptr_eq(&s.owner, &owner));
        let entry = entries.next()?;
        entries.next().is_none().then(|| entry.clone())
    }

    pub(super) fn table(&self, entry: Option<&Arc<SQLiteSource>>) -> Got<(String, Vec<String>)> {
        Ok(match self {
            Self::Table(_) => {
                let entry = entry.ok_or(Missing)?;
                (entry.name.clone(), _columns_of(entry))
            }
            Self::Values(b) => (
                String::new(),
                (1..=b.columns.len())
                    .map(|n| format!("column{n}"))
                    .collect(),
            ),
            Self::Set(b) => (
                String::new(),
                (0..b.columns.len()).map(positional).collect(),
            ),
            Self::Relation(r) => (String::new(), (0..r.columns).map(positional).collect()),
        })
    }
}

pub(super) fn literal_rows(
    plan: &ProjectSQLPlan,
    body: &ProjectSQLValuesBody,
    subjects: &mut Subjects,
) -> Option<Vec<Vec<SQLiteLiteral>>> {
    if body.rows.is_empty() || body.function.is_some() || body.columns.is_empty() {
        return None;
    }
    let fields = body
        .columns
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let c = plan
                .values_columns
                .iter()
                .find(|c| c.r#ref == *key && c.body == body.r#ref && c.position == i as i64)?;
            matches!(
                c.source.logical_type.as_str(),
                "Int" | "Float" | "Bool" | "Text" | "Decimal"
            )
            .then(|| (number(subjects, key), &c.source))
        })
        .collect::<Option<Vec<_>>>()?;
    body.rows
        .iter()
        .map(|row| {
            if row.len() != fields.len() {
                return None;
            }
            row.iter()
                .zip(&fields)
                .map(|(cell, (subject, field))| {
                    let value = match (field.logical_type.as_str(), cell) {
                        ("Int", V::Int(n)) if cell.as_i64().is_some() => {
                            LiteralValue::Int(n.clone())
                        }
                        ("Decimal", V::Decimal(_)) => {
                            let (precision, scale) = field.decimal?;
                            let digits = DecimalType { precision, scale };
                            LiteralValue::Int(units(cell, Some(digits))?.into())
                        }
                        ("Float", V::Float(f)) if f.is_finite() => LiteralValue::Float(*f),
                        ("Text", V::Str(s)) if !s.contains('\0') => {
                            LiteralValue::Str(s.as_str().into())
                        }
                        ("Bool", V::Bool(b)) => LiteralValue::Bool(*b),
                        (_, V::None) if field.nullable => LiteralValue::None,
                        _ => return None,
                    };
                    Some(SQLiteLiteral {
                        value,
                        subject: *subject,
                    })
                })
                .collect()
        })
        .collect()
}

/// An `Int` cell, or the units of one of a `Decimal` column, which holds it with the column's
/// decimal places.
pub(super) fn units(cell: &V, digits: Option<DecimalType>) -> Option<i64> {
    let V::Decimal(value) = cell else {
        return cell.as_i64();
    };
    let (sign, written, exponent) = value.as_tuple();
    let text: String = written.iter().map(|d| char::from(b'0' + d)).collect();
    let units: i64 = text.parse().ok()?;
    (exponent == -digits?.scale).then_some(if sign == 0 { units } else { -units })
}

pub(super) fn root(plan: &ProjectSQLPlan) -> Option<&ProjectSQLValuesBody> {
    let [body] = plan.values_bodies.as_slice() else {
        return None;
    };
    (plan.sources.is_empty()
        && plan.blocks.is_empty()
        && plan.joins.is_empty()
        && plan.exports.len() == body.columns.len()
        && plan.exports.iter().all(|e| e.owner == body.definition))
    .then_some(body)
}

/// The set operation that the SELECT returns.
pub(super) fn set(plan: &ProjectSQLPlan) -> Option<&Arc<ProjectSQLSetBody>> {
    let [body] = plan.set_bodies.as_slice() else {
        return None;
    };
    (plan.blocks.is_empty()
        && plan.joins.is_empty()
        && body.fold == "source_order_left_fold"
        && plan.exports.len() == body.columns.len()
        && plan.exports.iter().all(|e| e.owner == body.definition))
    .then_some(body)
}

/// The columns of the body, `values` or a set operation, that the SELECT returns as it is.
pub(super) fn direct(plan: &ProjectSQLPlan) -> Option<&[Arc<Ref>]> {
    (root(plan).map(|body| &body.columns[..])).or_else(|| Some(&set(plan)?.columns[..]))
}
