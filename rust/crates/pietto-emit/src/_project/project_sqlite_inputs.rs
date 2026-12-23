//! Physical tables and literal relations keep their distinct plan identities.
use super::*;
use pietto_plan::_project::project_sql_plan_values::ProjectSQLValuesBody;
use pietto_project_core::_project::project_values::ProjectValuesLiteral as V;

#[derive(Clone)]
pub enum Input {
    Table(Arc<ProjectSQLSourceBinding>),
    Values(Arc<ProjectSQLValuesBody>),
}

impl Input {
    pub(super) fn id(&self) -> &Arc<Ref> {
        match self {
            Self::Table(t) => &t.r#ref,
            Self::Values(b) => &b.definition,
        }
    }

    pub(super) fn ports(&self, plan: &ProjectSQLPlan) -> Vec<Arc<ProjectSQLPort>> {
        match self {
            Self::Table(t) => _ports(plan, t),
            Self::Values(b) => plan
                .bindings
                .definitions
                .iter()
                .find(|d| d.r#ref == b.definition)
                .map(|d| d.exports.clone())
                .unwrap_or_default(),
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
                "Int" | "Float" | "Bool" | "Text"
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

/// A path of field-only projections preserves each row and its multiplicity.
/// Only the selected definition can have a result boundary. Each earlier
/// WHERE remains a separate conjunct in producer order. A definition that
/// `skip` takes, a source that only `any(...)` reads, is no step of the path.
pub(super) fn projection_path(
    plan: &ProjectSQLPlan,
    skip: impl Fn(&Arc<Ref>) -> bool,
) -> Option<(usize, usize)> {
    let defs: Vec<_> = (plan.bindings.definitions.iter())
        .filter(|d| !skip(&d.r#ref))
        .collect();
    if defs.len() < 3
        || !plan.joins.is_empty()
        || plan.input_uses.len() + 1 != defs.len()
        || !(defs.windows(2).zip(&plan.input_uses))
            .all(|(pair, read)| read.producer == pair[0].r#ref && read.consumer == pair[1].r#ref)
    {
        return None;
    }
    let root = &defs.last()?.r#ref;
    if plan.result_boundaries.iter().any(|b| &b.definition != root)
        || plan.projections.iter().any(|p| {
            p.source_port.is_none()
                && plan
                    .blocks
                    .get(p.block.position as usize)
                    .is_none_or(|b| &b.definition != root)
        })
    {
        return None;
    }
    let mut blocks = plan.blocks.iter().peekable();
    let mut filters = 0;
    for d in &defs[1..defs.len() - 1] {
        let mut ops = Vec::new();
        while let Some(block) = blocks.next_if(|b| b.definition == d.r#ref) {
            ops.push(
                block
                    .operators
                    .iter()
                    .map(operator_kind)
                    .collect::<Vec<_>>(),
            );
        }
        if ops == _SHAPES[1] {
            filters += 1;
        } else if ops != _SHAPES[0] {
            return None;
        }
    }
    let count = plan.blocks.len() - blocks.len();
    blocks
        .all(|b| &b.definition == root)
        .then_some((count, filters))
}

/// A JOIN of sources that only filters and renames, read by a path of tables and queries that
/// only filter and rename: the selected relation reads the JOIN's rows and fields, as if the
/// JOIN were its own. Each earlier WHERE remains a separate conjunct in producer order.
pub(super) fn joined_path(plan: &ProjectSQLPlan) -> Option<(usize, usize)> {
    let defs = &plan.bindings.definitions;
    let head = &plan.joins.first()?.definition;
    let at = defs.iter().position(|d| Arc::ptr_eq(&d.r#ref, head))?;
    let chain = &defs[at..];
    let root = &chain.last()?.r#ref;
    let reads: Vec<_> = (plan.input_uses.iter())
        .filter(|u| !Arc::ptr_eq(&u.consumer, head))
        .collect();
    if chain.len() < 2
        || plan.joins.iter().any(|j| !Arc::ptr_eq(&j.definition, head))
        || reads.len() + 1 != chain.len()
        || !(chain.windows(2).zip(&reads))
            .all(|(pair, read)| read.producer == pair[0].r#ref && read.consumer == pair[1].r#ref)
        || (plan.input_uses.iter())
            .filter(|u| Arc::ptr_eq(&u.consumer, head))
            .any(|u| !plan.sources.iter().any(|s| s.r#ref == u.producer))
        || plan.result_boundaries.iter().any(|b| &b.definition != root)
        || plan.projections.iter().any(|p| {
            plan.blocks
                .get(p.block.position as usize)
                .is_none_or(|b| &b.definition != root)
                && !matches!(
                    plan.expressions.get(p.expression.position as usize),
                    Some(E::ProjectSQLJoinedReference(_) | E::ProjectSQLReference(_))
                )
        })
    {
        return None;
    }
    let mut blocks = plan.blocks.iter().peekable();
    let mut filters = 0;
    for (k, d) in chain[..chain.len() - 1].iter().enumerate() {
        let mut ops = Vec::new();
        while let Some(block) = blocks.next_if(|b| b.definition == d.r#ref) {
            ops.push(
                block
                    .operators
                    .iter()
                    .map(operator_kind)
                    .collect::<Vec<_>>(),
            );
        }
        let (filtered, plain) = if k == 0 {
            (_JOINED_SHAPES[1], _JOINED_SHAPES[0])
        } else {
            (_SHAPES[1], _SHAPES[0])
        };
        if ops == filtered {
            filters += 1;
        } else if ops != plain {
            return None;
        }
    }
    let count = plan.blocks.len() - blocks.len();
    blocks
        .all(|b| &b.definition == root)
        .then_some((count, filters))
}
