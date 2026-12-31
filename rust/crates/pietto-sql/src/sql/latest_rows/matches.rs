//! The first matching earlier rows of a single-file INNER ASOF JOIN.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use super::*;
use pietto_ir::ir::model::{
    AggregateCallIR, NullabilityIR, RelationInputIR, RelationInputRoleIR, RelationKindIR,
    RelationSourceIR,
};

/// Keep a right row only if a left row that passes the filter has its keys. Do not
/// test time in this semijoin: with one hot key and no timely price it can visit
/// every pair. A MIN per key then proves existence without choosing a latest row.
pub(super) fn page(
    relation: &RelationIR,
    sources: &Sources,
    native: bool,
    used: &mut BTreeSet<String>,
    next: &mut HashMap<&'static str, u64>,
) -> Option<Relations> {
    let [join] = relation.joins.as_slice() else {
        return None;
    };
    let [left, right] = relation.inputs.as_slice() else {
        return None;
    };
    let latest = join.latest.as_ref()?;
    // The extra grouping costs more than it saves on large pages. The measured
    // small pages go up to 1,000. Keep all uncertain or potentially failing work.
    let table = if native {
        "postgres.table"
    } else {
        "mysql.table"
    };
    let ordered_by_left = |item: &Arc<OrderItemIR>| {
        matches!(&item.expression, ExpressionIR::FieldRefIR(field) if _input_of(field) == Some(0))
            && is_builtin(&item.expression, "Int")
    };
    if relation.kind != RelationKindIR::Query
        || join.kind != JoinKindIR::Inner
        || !join.hops.is_empty()
        || sources.get(&left.target)?.connector.name != table
        || sources.get(&right.target)?.connector.name != table
        || !(1..=1000).contains(&relation.limit.as_ref()?.value)
        || relation.order_by.is_empty()
        || !relation.order_by.iter().all(ordered_by_left)
        || relation
            .projections
            .iter()
            .any(|item| !matches!(&item.expression, ExpressionIR::FieldRefIR(_)))
        || relation.set.is_some()
        || relation.distinct.is_some()
        || !relation.group_keys.is_empty()
        || !relation.grouping_sets.is_empty()
        || relation.result_predicate.is_some()
        || relation.qualify.is_some()
        || !relation.named_windows.is_empty()
    {
        return None;
    }
    let on = conjuncts(join.condition.as_ref()?);
    let (time, keys) = on.split_last()?;
    let pair = |test: &ExpressionIR, key: bool| {
        let ExpressionIR::ComparisonIR(test) = test else {
            return None;
        };
        let (ExpressionIR::FieldRefIR(a), ExpressionIR::FieldRefIR(b)) = (&test.left, &test.right)
        else {
            return None;
        };
        let (right, op) = match (_input_of(a), _input_of(b)) {
            (Some(0), Some(1)) => (b, ">="),
            (Some(1), Some(0)) => (a, "<="),
            _ => return None,
        };
        let same = |name| is_builtin(&test.left, name) && is_builtin(&test.right, name);
        let safe = if key {
            test.operator == "==" && same("Int")
        } else {
            test.operator == op && (same("Date") || same("Timestamp"))
        };
        safe.then(|| right.clone())
    };
    let time = pair(time, false)?;
    if keys.is_empty() || latest.name != time.name {
        return None;
    }
    let mut columns: IndexMap<_, _> = keys
        .iter()
        .map(|test| {
            let field = pair(test, true)?;
            Some((field.name.clone(), field))
        })
        .collect::<Option<_>>()?;
    if columns.len() != keys.len() || columns.insert(time.name.clone(), time).is_some() {
        return None;
    }
    let mut condition = keys.iter().copied().cloned().reduce(both)?;
    if let Some(filter) = &relation.filter {
        let test = &filter.expression;
        if !crate::sql::early_tests::plain(test)
            || _field_refs(&[test])
                .iter()
                .any(|field| _input_of(field) != Some(0))
        {
            return None;
        }
        condition = both(condition, test.clone());
    }
    // Rebind the original right input as FROM and the left as the hidden SEMI target.
    let mut right_rows = RelationIR {
        kind: RelationKindIR::Table,
        source: Arc::new(RelationSourceIR {
            target: right.target.clone(),
            name: right.binding.clone(),
            span: right.span.clone(),
        }),
        inputs: vec![
            Arc::new(RelationInputIR {
                ordinal: 0,
                role: RelationInputRoleIR::From,
                ..(**right).clone()
            }),
            Arc::new(RelationInputIR {
                ordinal: 1,
                role: RelationInputRoleIR::Target,
                visible: false,
                ..(**left).clone()
            }),
        ],
        joins: vec![Arc::new(JoinIR {
            kind: JoinKindIR::Semi,
            condition: Some(condition),
            latest: None,
            ..(**join).clone()
        })],
        row_schema: Arc::new(RowSchemaIR {
            fields: vec![],
            is_unknown: false,
        }),
        filter: None,
        projections: vec![],
        limit: None,
        order_by: vec![],
        ..relation.clone()
    };
    let mut all = Relations::new();
    let first_name = numbered("__pietto_first", used, next);
    let (mut rest, ports) = _full_outer_stage(relation, 0, &first_name).ok()?;
    rest.filter = None;

    // PostgreSQL can read the matching prices three times without an index.
    // Share just their required columns. MySQL can look the latest ones up directly.
    if native {
        let mut needed = columns.clone();
        for item in &relation.projections {
            if let ExpressionIR::FieldRefIR(field) = &item.expression
                && _input_of(field) == Some(1)
            {
                needed.insert(field.name.clone(), field.clone());
            }
        }
        let name = numbered("__pietto_prices", used, next);
        right_rows.name = name.clone();
        right_rows.symbol = symbol(&name);
        right_rows.projections = project(needed);
        let covered = reversed(&right_rows);
        covered.__post_init__().ok()?;
        rest = read_right(rest, &covered.symbol)?;
        right_rows.source = Arc::new(RelationSourceIR {
            target: covered.symbol.clone(),
            name,
            span: right.span.clone(),
        });
        right_rows.inputs.clear();
        right_rows.joins.clear();
        all.insert(covered.symbol.clone(), Arc::new(covered));
    }

    right_rows.name = numbered("__pietto_eligible", used, next);
    right_rows.symbol = symbol(&right_rows.name);
    right_rows.projections = project(columns);
    let (minimum, keys) = right_rows.projections.split_last_mut()?;
    right_rows.group_keys = keys.iter().map(|item| item.expression.clone()).collect();
    let min = Arc::make_mut(minimum);
    let mut value_type = min.expression.value_type().clone();
    Arc::make_mut(&mut value_type).nullability = NullabilityIR::Nullable;
    min.expression = ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
        function: "min".to_owned(),
        span: min.span.clone(),
        value_type,
        arguments: vec![min.expression.clone()],
        order_by: vec![],
        or_zero: false,
    }));
    let eligible = if native {
        map_fields(&right_rows, &mut |field| {
            Some(Arc::new(FieldRefIR {
                qualifier: vec![],
                field: Some(Arc::new(FieldId {
                    input: None,
                    owner: Some(right_rows.source.target.clone()),
                    name: field.name.clone(),
                })),
                ..(**field).clone()
            }))
        })
    } else {
        reversed(&right_rows)
    };
    eligible.__post_init__().ok()?;

    // Each qualifying left row contributes at least one result. Preserve the
    // outer ASOF and LIMIT: several prices can tie at the latest time.
    let mut first = RelationIR {
        name: first_name,
        symbol: rest.source.target.clone(),
        projections: project(ports),
        kind: RelationKindIR::Table,
        row_schema: eligible.row_schema.clone(),
        joins: vec![Arc::new(JoinIR {
            latest: None,
            ..(**join).clone()
        })],
        ..relation.clone()
    };
    if native {
        // An ordered index scan can rescan all groups for each missing left key.
        let item = Arc::make_mut(first.order_by.first_mut()?);
        let key = &item.expression;
        item.expression = called("coalesce", vec![key.clone(), key.clone()], key);
    }
    let first = read_right(first, &eligible.symbol)?;
    all.insert(eligible.symbol.clone(), Arc::new(eligible));
    all.insert(first.symbol.clone(), Arc::new(first));
    all.insert(rest.symbol.clone(), Arc::new(rest));
    Some(all)
}

fn symbol(name: &str) -> Arc<SymbolId> {
    Arc::new(SymbolId {
        namespace: SymbolNamespace::Relation,
        name: name.to_owned(),
    })
}

fn reversed(relation: &RelationIR) -> RelationIR {
    map_fields(relation, &mut |field| {
        let id = field.field.as_ref()?;
        Some(Arc::new(FieldRefIR {
            field: Some(Arc::new(FieldId {
                input: Some(match id.input? {
                    0 => 1,
                    1 => 0,
                    _ => return None,
                }),
                ..(**id).clone()
            })),
            ..(**field).clone()
        }))
    })
}

/// Rebind every reference, including the ASOF time, before checking the new inputs.
fn read_right(mut relation: RelationIR, source: &Arc<SymbolId>) -> Option<RelationIR> {
    Arc::make_mut(relation.inputs.get_mut(1)?).target = source.clone();
    let mapped = map_fields(&relation, &mut |field| {
        let id = field.field.as_ref()?;
        (id.input == Some(1)).then(|| {
            Arc::new(FieldRefIR {
                field: Some(Arc::new(FieldId {
                    owner: Some(source.clone()),
                    ..(**id).clone()
                })),
                ..(**field).clone()
            })
        })
    });
    mapped.__post_init__().ok()?;
    Some(mapped)
}
