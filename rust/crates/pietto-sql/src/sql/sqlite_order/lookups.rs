//! Int lookups in the final SELECT of a single SQLite statement.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// Reordering the scan can change which failing row is seen first. Accept
/// direct fields and integer scaling only, so the only possible failure
/// of these projections is integer overflow.
fn probe_output(value: &ExpressionIR) -> bool {
    if field(value).is_some() {
        return true;
    }
    let ExpressionIR::BinaryIR(product) = value else {
        return false;
    };
    product.operator == "*"
        && value.value_type().canonical_name == "Int"
        && field(&product.left).is_some()
        && matches!(&product.right, ExpressionIR::LiteralIR(v) if matches!(v.value, StaticValue::Int(_)))
}

/// The group must return its key and only extrema of direct Int fields.
/// Both MIN and MAX keep NULL on a one-row NULL group. Other aggregates,
/// expressions that can fail and predicates must retain their own evaluation.
fn extrema(relation: &RelationIR, key: &ExpressionIR) -> Option<Arc<RelationIR>> {
    if relation.filter.is_some()
        || relation.result_predicate.is_some()
        || relation.qualify.is_some()
        || relation.limit.is_some()
        || !relation.order_by.is_empty()
        || relation.distinct.is_some()
        || !relation.named_windows.is_empty()
    {
        return None;
    }
    let mut single = relation.clone();
    single.group_keys.clear();
    for projection in &mut single.projections {
        if is_key(key, &projection.expression) {
            continue;
        }
        let ExpressionIR::AggregateCallIR(call) = &projection.expression else {
            return None;
        };
        let [argument] = call.arguments.as_slice() else {
            return None;
        };
        if !matches!(call.function.as_str(), "min" | "max")
            || !call.order_by.is_empty()
            || call.or_zero
            || !matches!(field(argument), Some((Input::From(0), _)))
            || argument.value_type().canonical_name != "Int"
        {
            return None;
        }
        let value = argument.clone();
        Arc::make_mut(projection).expression = value;
    }
    Some(Arc::new(single))
}

/// A declaration on the table itself, independent of narrowing by a reader.
pub(super) fn single_key(file: File<'_>, table: &Arc<SymbolId>, name: &str) -> bool {
    file.unique
        .get(table)
        .is_some_and(|keys| keys.iter().any(|key| *key == [name]))
        && file.sources.get(table).is_some_and(|source| {
            source
                .row_schema
                .fields
                .iter()
                .any(|field| field.name == name && field.nullability == NullabilityIR::NonNull)
        })
}

/// Only keys and COUNT(*) reach the reader. Neither can fail on a row
/// of a group that the reader will not use.
fn counts(relation: &RelationIR) -> bool {
    relation.set.is_none()
        && relation.filter.is_none()
        && relation.result_predicate.is_none()
        && relation.qualify.is_none()
        && relation.grouping_sets.is_empty()
        && relation.limit.is_none()
        && relation.order_by.is_empty()
        && relation.distinct.is_none()
        && relation.projections.iter().all(|item| {
            relation
                .group_keys
                .iter()
                .any(|key| is_key(key, &item.expression))
                || matches!(&item.expression, ExpressionIR::AggregateCallIR(call)
                    if call.function == "count" && call.arguments.is_empty()
                        && call.order_by.is_empty() && !call.or_zero)
        })
}

impl<'s, 'a> Plan<'s, 'a> {
    /// A single Int key lookup determines the only group that can
    /// participate. The scalar subquery is empty or single-valued by
    /// declaration. No row or a NULL lookup value rejects every group,
    /// exactly as the original equality does.
    fn point(self, file: File<'_>, at: usize) -> Option<Lookup> {
        let reader = &self.selects[at];
        let r = reader.relation;
        let [first, last] = r.joins.as_slice() else {
            return None;
        };
        lookup(first)?;
        let (common, grouped) = lookup(last)?;
        let group = self.grouped(at, grouped)?;
        let source = reader.target(0)?;
        let (key, value) = fixed(&r.filter.as_ref()?.expression)?;
        let (Input::From(0), column) = field(key)? else {
            return None;
        };
        let ExpressionIR::LiteralIR(literal) = value else {
            return None;
        };
        let StaticValue::Int(number) = literal.value else {
            return None;
        };
        if reader.reads.len() != 1
            || !reader.row_wise()
            || !r.order_by.is_empty()
            || !r.projections.iter().all(|p| field(&p.expression).is_some())
            || !single_key(file, source, column)
            || key.value_type().canonical_name != "Int"
            || !counts(group.relation)
        {
            return None;
        }
        let (_, probe) = field(common)?;
        Some(Lookup::Point {
            source: source.clone(),
            column: column.to_owned(),
            number: i64::try_from(number).ok()?,
            probe: probe.to_owned(),
            key: group.relation.group_keys.first()?.clone(),
        })
    }

    /// The page can stop in the driving table's index order. Keep both
    /// fences, but put the indexed group before the other lookup so that
    /// a small unindexed table is not scanned for every qualifying row.
    fn group_first(self, file: File<'_>, at: usize) -> Option<Lookup> {
        let reader = &self.selects[at];
        let r = reader.relation;
        let [first, last] = r.joins.as_slice() else {
            return None;
        };
        let (a, table) = lookup(first)?;
        let (b, group) = lookup(last)?;
        let group = self.grouped(at, group)?;
        let (_, first_key) = field(table)?;
        let key = group.relation.group_keys.first()?;
        let (_, group_key) = field(key)?;
        (early(r)
            && is_key(a, b)
            && reader.reads.len() == 1
            && row_wise(r)
            && single_key(file, reader.target(first.target_input)?, first_key)
            && single_key(file, group.target(0)?, group_key)
            && r.order_by.iter().any(|item| {
                let value = order_value(r, &item.expression);
                matches!(field(value), Some((Input::From(0), name))
                    if reader.target(0).is_some_and(|id| single_key(file, id, name)))
            })
            && !relation_expressions(r)
                .iter()
                .any(|e| checked(e) || holds_exists(e))
            && extrema(group.relation, key).is_some())
        .then_some(Lookup::GroupFirst)
    }

    /// Grouping by the driving key first lets SQLite read a joined table
    /// in key order. Keep both keys and leave the SELECT list untouched.
    fn key_first(self, file: File<'_>, at: usize) -> Option<Lookup> {
        let reader = &self.selects[at];
        let r = reader.relation;
        let [a, b] = r.group_keys.as_slice() else {
            return None;
        };
        let (input, one) = field(a)?;
        let (other, two) = field(b)?;
        let joined = &self.selects[reader.cte(input)?];
        let [join] = joined.relation.joins.as_slice() else {
            return None;
        };
        let (_, found) = lookup(join)?;
        let (_, column) = field(found)?;
        let (Input::From(0), key) = field(joined.output(two)?)? else {
            return None;
        };
        // When the joined rows already drive the reader, preserving
        // their ordering mark avoids an extra sort on the other input.
        (input == Input::From(1)
            && input == other
            && self.expected.is_few(at, 0)
            && a.value_type().canonical_name == "Int"
            && b.value_type().canonical_name == "Int"
            && counts(r)
            && r.joins.len() == 1
            && lookup(r.joins.first()?).is_some()
            && joined.reads.is_empty()
            && joined.row_wise()
            && joined.relation.filter.is_none()
            && joined.relation.order_by.is_empty()
            && is_key(found, joined.output(one)?)
            && single_key(file, joined.target(0)?, key)
            && single_key(file, joined.target(join.target_input)?, column))
        .then_some(Lookup::KeyFirst)
    }

    pub(super) fn final_lookups(self, file: File<'_>, orders: &mut [JoinOrder]) {
        let Some((reader, inputs)) = orders.split_last_mut() else {
            return;
        };
        let at = inputs.len();
        if reader.lookup.is_some() || !self.expected.beside(at) {
            return;
        }
        if reader.behind.len() == 2 {
            reader.lookup = self.group_first(file, at);
        } else if reader.behind.len() == 1 {
            if let [group] = inputs
                && let Some(point) = self.point(file, at)
            {
                group.lookup = Some(point);
            } else {
                self.joined_lookup(file, reader, inputs);
            }
        }
        if reader.lookup.is_none() {
            reader.lookup = self.key_first(file, at);
        }
    }

    /// A match on the second table of a join also matches the first by
    /// the same Int field. The outer INNER equality rejects every NULL
    /// added by a LEFT JOIN. Keep both tests and expose the other lookup
    /// to SQLite without changing the rows of the joined CTE.
    fn joined_lookup(
        self,
        file: File<'_>,
        order: &mut JoinOrder,
        inputs: &mut [JoinOrder],
    ) -> Option<()> {
        let at = inputs.len();
        let reader = &self.selects[at];
        let [outer] = reader.relation.joins.as_slice() else {
            return None;
        };
        if !reader.row_wise()
            || reader.relation.filter.is_some()
            || !reader.relation.order_by.is_empty()
            || reader.reads.len() != 2
        {
            return None;
        }
        let (a, b) = lookup(outer)?;
        let (group, other) = if self.grouped(at, a).is_some() {
            (a, b)
        } else {
            self.grouped(at, b)?;
            (b, a)
        };
        let (input, name) = field(other)?;
        let cte = reader.cte(input)?;
        let joined = &self.selects[cte];
        let relation = joined.relation;
        let [inner] = relation.joins.as_slice() else {
            return None;
        };
        if self.once.contains(&cte)
            || !joined.reads.is_empty()
            || !joined.row_wise()
            || relation.filter.is_some()
            || !relation.order_by.is_empty()
            || relation.projections.len() >= COLUMNS
            || !matches!(inner.kind, JoinKindIR::Inner | JoinKindIR::Left)
        {
            return None;
        }
        let (first, second) = lookup_fields(inner)?;
        let slot = joined.output(name)?;
        if !is_key(slot, second) {
            // Two different fields of the second table. There is no
            // transitive equality to add. Keep the join fence and bound
            // the indexed probe by the keys actually present in the group.
            let summary = reader.cte(Input::From(1))?;
            let (_, output) = field(group)?;
            let grouped = &self.selects[summary];
            let total = grouped.relation;
            let table = grouped.target(0)?;
            let layout = joined.target(0)?;
            let facts = joined.target(1)?;
            if at != 2
                || input != Input::From(0)
                || !matches!(field(slot), Some((Input::From(1), _)))
                || ![layout, facts, table].iter().all(|id| {
                    file.sources
                        .get(*id)
                        .is_some_and(|s| s.connector.name == "sqlite.table")
                })
                || !reader
                    .relation
                    .projections
                    .iter()
                    .all(|p| field(&p.expression).is_some())
                || !relation
                    .projections
                    .iter()
                    .all(|p| probe_output(&p.expression))
                || self.once.contains(&summary)
            {
                return None;
            }
            let key = total.group_keys.first()?;
            let (_, column) = field(key)?;
            let single = extrema(total, key)?;
            let direct = single_key(file, table, column);
            if direct {
                // When each group contains just one row, MIN/MAX can use
                // the row itself. Start with the probed table. Starting
                // with a tiny dimension can make SQLite scan the other
                // table for every match under skew, even after ANALYZE.
                inputs[summary].lookup = Some(Lookup::Single(single));
                inputs[cte].lookup = Some(Lookup::Drive);
                inputs[cte].behind = vec![inner.target_input];
            } else if facts != table || field(second)?.1 != column {
                return None;
            }
            order.lookup = Some(Lookup::Range {
                first: Arc::clone(layout),
                summary: Arc::clone(&total.symbol),
                key: output.to_owned(),
                value: other.clone(),
                direct,
            });
            return Some(());
        }
        let mut stage = OuterStage::new(relation, "__pietto_key");
        let port = stage.port(first);
        let ExpressionIR::FieldRefIR(mut through) = other.clone() else {
            return None;
        };
        let read = Arc::make_mut(&mut through);
        read.name.clone_from(&port.name);
        Arc::make_mut(read.field.as_mut()?)
            .name
            .clone_from(&port.name);
        let pair = (group.clone(), ExpressionIR::FieldRefIR(through));
        inputs[cte].hidden = Some(stage.hidden.pop()?);
        order.behind.clear();
        order.lookup = Some(Lookup::Link(pair));
        Some(())
    }
}
