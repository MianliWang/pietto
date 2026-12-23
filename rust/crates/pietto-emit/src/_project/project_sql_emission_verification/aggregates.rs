//! Aggregate realizations, bodies, projections and helper carries.

use super::*;

/// py: `_project/project_sql_emission_verification.py:2537`
/// Independent image of a MySQL guarded SUM's argument: a BIGINT or INT of a source field
/// (MC G1), a count, a guarded SUM or an operation, whose range a binding may check;
/// emission's blockers, which verification re-derives first, pin each cell's own.
pub fn _mysql_guarded_argument(realization: &Realization) -> bool {
    let kinds: &[&str] = if realization.binding {
        &["my_signed_int"]
    } else {
        &["my_bigint", "my_int", "my_signed_int"]
    };
    realization.tag == "Int"
        && (kinds.iter()).any(|kind| dict_eq(&realization.storage, &dict(&[("kind", kind)])))
}

/// py: `_project/project_sql_emission_verification.py:2550`
/// Independently re-derive one aggregate result's own physical realization; `window`: it is an
/// aggregate over a window, not a grouped one. `argument` is the argument's realization.
pub fn _aggregate_result_realization(
    family: &str,
    function: &str,
    argument: Option<&Realization>,
    retained: &(String, BoolOrStr),
    window: bool,
) -> Result<Realization, &'static str> {
    let (tag, nullable) = (retained.0.as_str(), &retained.1);
    let nullable_true = matches!(nullable, BoolOrStr::Bool(true));
    let nullable_false = matches!(nullable, BoolOrStr::Bool(false));
    let float = || {
        dict_pairs(&[
            ("kind", Value::Str("finite_float".into())),
            ("format", Value::Str("binary64".into())),
        ])
    };
    let int_range = |low: i64, high: i64| {
        let mut domain = dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
        domain
    };
    let lookup = |table: &[(&str, &'static str)]| {
        table
            .iter()
            .find(|(f, _)| *f == family)
            .map(|(_, kind)| *kind)
    };
    let int_tag = |r: Option<&Realization>, want: &str| r.is_some_and(|r| r.tag == want);
    if grouping::ORDERED_VALUE_FUNCTIONS.contains(&function) {
        // One row's value as it is: the argument's carrier, NULL where that value is or,
        // without GROUP BY, for an empty input; on MySQL only a carrier the S13 qualification
        // kept (`ranked_value`).
        let Some(carrier) = argument.filter(|carrier| {
            matches!(family, "postgres" | "mysql")
                && !(family == "mysql" && !grouping::ranked_value(Some(carrier)))
                && tag == carrier.tag
                && matches!(nullable, BoolOrStr::Bool(_))
                && (carrier.nullable_false() || nullable_true)
        }) else {
            return Err("first or last result domain");
        };
        let mut result = Realization::new(
            &carrier.tag,
            carrier.storage.clone(),
            nullable.clone(),
            carrier.domain.clone(),
            carrier.proven_int_range,
        );
        result.binding = carrier.binding;
        return Ok(result);
    }
    if function == "string_agg" {
        if family != "postgres" || argument.is_none() || tag != "Text" || !nullable_true {
            return Err("string_agg result domain");
        }
        let domain = dict_pairs(&[
            ("kind", Value::Str("text".into())),
            ("max_characters", Value::Null),
            ("encoding", Value::Str("UTF8".into())),
            ("collation", Value::Str("C".into())),
            ("padding", Value::Str("NO PAD".into())),
        ]);
        return Ok(Realization::new(
            "Text",
            dict(&[("kind", "pg_text")]),
            BoolOrStr::Bool(true),
            domain,
            None,
        ));
    }
    if grouping::GROUP_TEST_FUNCTIONS.contains(&function) {
        // A target count compared with 0 gives a computed Bool, never NULL.
        let Some(kind) = lookup(rows::BOOL_RESULT).filter(|_| tag == "Bool" && nullable_false)
        else {
            return Err("group test result domain");
        };
        return Ok(Realization::new(
            "Bool",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(false),
            dict(&[("kind", "bool01")]),
            None,
        ));
    }
    if grouping::FILTERED_FUNCTIONS.contains(&function) {
        // A conditional count, the target's own (on MySQL as its argument law admits it), or a
        // conditional sum narrowed by its checked CAST (on MySQL, S03's guarded SUM of a BIGINT
        // or INT, MC G1): never NULL, 0 when no row matches.
        let count = lookup(grouping::COUNT_STORAGE);
        if count.is_none()
            || family == "mysql"
                && function != "filtered_count"
                && !(function == "filtered_sum" && argument.is_some_and(_mysql_guarded_argument))
            || tag != "Int"
            || !nullable_false
        {
            return Err("conditional aggregate result domain");
        }
        let (low, high) = if function == "filtered_count" {
            (0, grouping::COUNT_MAX)
        } else {
            (i64::MIN, i64::MAX)
        };
        let kind = if family == "mysql" && function == "filtered_sum" {
            "my_signed_int"
        } else {
            count.expect("checked")
        };
        return Ok(Realization::new(
            "Int",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(false),
            int_range(low, high),
            Some((low, high)),
        ));
    }
    if grouping::COUNTING_FUNCTIONS.contains(&function) {
        if tag != "Int" || !nullable_false {
            return Err("count result domain");
        }
        let kind = lookup(grouping::COUNT_STORAGE).ok_or("KeyError")?;
        return Ok(Realization::new(
            "Int",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(false),
            int_range(0, grouping::COUNT_MAX),
            Some((0, grouping::COUNT_MAX)),
        ));
    }
    if matches!(function, "sum" | "avg") && grouping::float_argument(argument) {
        // A Float total, checked for overflow by the target or by its SQL.
        if tag != "Float" || !nullable_true {
            return Err("float sum or avg result domain");
        }
        let kind = if family == "postgres" {
            "pg_float8"
        } else {
            "my_double"
        };
        return Ok(Realization::new(
            "Float",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(true),
            float(),
            None,
        ));
    }
    if function == "sum" {
        // Q1: a PostgreSQL bigint narrowed by its checked CAST, NULL when empty.
        if (family == "postgres" || family == "mysql" && !window)
            && int_tag(argument, "Decimal")
            && tag == "Decimal"
            && nullable_true
        {
            let argument = argument.expect("checked");
            if let Some(result) =
                rows::decimal_sum_realization(family, argument, &BoolOrStr::Bool(true))
            {
                return Ok((*result).clone());
            }
            if family == "postgres" {
                return Err("decimal sum result domain");
            }
        }
        if !int_tag(argument, "Int")
            || tag != "Int"
            || !nullable_true
            || family != "postgres"
                // S02, S03: the guarded SUM of a BIGINT or INT (MC G1); over a window also of
                // a SMALLINT and of what a binding computes in a field's storage.
                && !(family == "mysql" && argument.is_some_and(|a| _mysql_guarded_argument(a)
                    || window && ["my_smallint", "my_int", "my_bigint"]
                        .iter()
                        .any(|kind| a.storage == dict(&[("kind", kind)]))))
        {
            return Err("sum result domain");
        }
        let kind = if family == "postgres" {
            "pg_int8"
        } else {
            "my_signed_int"
        };
        return Ok(Realization::new(
            "Int",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(true),
            int_range(i64::MIN, i64::MAX),
            Some((i64::MIN, i64::MAX)),
        ));
    }
    let float_result = |kind: &str| {
        Ok(Realization::new(
            "Float",
            dict(&[("kind", kind)]),
            BoolOrStr::Bool(true),
            float(),
            None,
        ))
    };
    let pg_or_my = if family == "postgres" {
        "pg_float8"
    } else {
        "my_double"
    };
    if grouping::SPREAD_FUNCTIONS.contains(&function) {
        // CAST(VAR_SAMP(x) AS pg_catalog.float8) (or VAR_POP), under SQRT for a deviation; NULL
        // below two values (sample) or for none (population). A MySQL one (S05) is a DOUBLE of
        // a DOUBLE argument.
        let admitted = argument.is_some_and(|argument| {
            family == "postgres" && matches!(argument.tag.as_str(), "Int" | "Float")
                || family == "mysql" && rows::float_carrier(argument, Some(family), false)
        });
        if !admitted || tag != "Float" || !nullable_true {
            return Err("stddev result domain");
        }
        return float_result(pg_or_my);
    }
    if grouping::QUANTILE_FUNCTIONS.contains(&function) {
        // PERCENTILE_CONT between float8 images of signed 64-bit values.
        if family != "postgres" || !int_tag(argument, "Int") || tag != "Float" || !nullable_true {
            return Err("quantile result domain");
        }
        return float_result("pg_float8");
    }
    if function == "avg" {
        if !int_tag(argument, "Int") || tag != "Float" || !nullable_true {
            return Err("avg result domain");
        }
        return float_result(pg_or_my);
    }
    let Some(carrier) = argument.filter(|_| grouping::EXTREMA_FUNCTIONS.contains(&function)) else {
        return Err("aggregate function outside the promised domain");
    };
    if tag != carrier.tag || !nullable_true {
        return Err("extrema result domain");
    }
    // Both grouped and windowed MySQL extrema of narrow integers use SIGNED.
    let widened = family == "mysql"
        && carrier.tag == "Int"
        && ["my_smallint", "my_int"]
            .iter()
            .any(|kind| dict_eq(&carrier.storage, &dict(&[("kind", kind)])));
    let mut result = Realization::new(
        &carrier.tag,
        if widened {
            dict(&[("kind", "my_signed_int")])
        } else {
            carrier.storage.clone()
        },
        BoolOrStr::Bool(true),
        carrier.domain.clone(),
        carrier.proven_int_range,
    );
    result.binding = carrier.binding;
    Ok(result)
}

/// py: `_project/project_sql_emission_verification.py:2769`
pub fn _verify_body_scope(
    body: &Unit,
    position: i64,
    state: &mut State,
    inline: bool,
) -> Check<()> {
    let symbol = body.symbol();
    let cte_columns = body.cte_columns();
    if inline {
        if body.r#final() || symbol.is_some() || !cte_columns.is_empty() {
            return Err("an inline body publishes no generated scope");
        }
        return Ok(());
    }
    if body.r#final() {
        if symbol.is_some() || !cte_columns.is_empty() {
            return Err("final body publishes no generated scope");
        }
        return Ok(());
    }
    let terminals = unit_terminal_refs(body)?;
    // The CTE is named by its unit index, not its body index.
    let binding = body.checked_block_ref().ok_or("generated stage scope")?;
    let Some(symbol) = symbol.filter(|s| {
        s.position == position && s.binding == binding && s.name == format!("p{position}")
    }) else {
        return Err("generated stage scope");
    };
    if cte_columns.len() != terminals.len() {
        return Err("generated stage scope");
    }
    for (index, (column, terminal)) in cte_columns.iter().zip(&terminals).enumerate() {
        if column.position != index as i64
            || !column.binding.is(terminal)
            || column.name != format!("c{index}")
        {
            return Err("generated terminal column");
        }
    }
    state.symbols.push(symbol.clone());
    state.symbols.extend(cte_columns.iter().cloned());
    Ok(())
}

/// `a is b` of two plan group-key sources.
fn group_key_is(
    a: &pietto_plan::_project::project_sql_plan_aggregation::GroupKey,
    b: &pietto_plan::_project::project_sql_plan_aggregation::GroupKey,
) -> bool {
    use pietto_plan::_project::project_sql_plan_aggregation::GroupKey as K;
    match (a, b) {
        (K::ProjectGroupKeyFact(a), K::ProjectGroupKeyFact(b)) => Arc::ptr_eq(a, b),
        (K::ProjectComputedGroupKeyFact(a), K::ProjectComputedGroupKeyFact(b)) => Arc::ptr_eq(a, b),
        (K::ProjectJoinedGroupKeyOccurrence(a), K::ProjectJoinedGroupKeyOccurrence(b)) => {
            Arc::ptr_eq(a, b)
        }
        (
            K::ProjectJoinedComputedGroupKeyOccurrence(a),
            K::ProjectJoinedComputedGroupKeyOccurrence(b),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `a is b` of two plan aggregate sources.
fn aggregate_is(
    a: &pietto_plan::_project::project_sql_plan_aggregation::Aggregate,
    b: &pietto_plan::_project::project_sql_plan_aggregation::Aggregate,
) -> bool {
    use pietto_plan::_project::project_sql_plan_aggregation::Aggregate as A;
    match (a, b) {
        (A::ProjectAggregateExpressionAnalysis(a), A::ProjectAggregateExpressionAnalysis(b)) => {
            Arc::ptr_eq(a, b)
        }
        (A::ProjectJoinedAggregateOccurrence(a), A::ProjectJoinedAggregateOccurrence(b)) => {
            Arc::ptr_eq(a, b)
        }
        _ => false,
    }
}

/// The verifier's readable scope over one stage's input reads.
pub(super) fn readables_of(
    columns: &crate::_project::project_sql_emission_ast::Available,
) -> Readables {
    (columns.iter())
        .map(|(reference, column)| {
            let readable = match column {
                ReadColumn::StageColumn(c) => Readable::Column(c.clone()),
                ReadColumn::NestedRead(c) => Readable::Nested(c.clone()),
            };
            (ReadKey::of(reference), readable)
        })
        .collect()
}

/// py: `_project/project_sql_emission_verification.py:2799`
/// Independently rebuild one aggregation stage from its retained products. `columns` are the
/// stage's input reads by input port (Python's `columns` dict).
pub fn _verify_aggregate_body(
    ast: &Ast,
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_ast::RowBody,
    block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
    stage: &Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregation>,
    keys: &[Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLGroupKey>],
    values: &[Arc<pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregate>],
    columns: &crate::_project::project_sql_emission_ast::Available,
    children: &Children,
    state: &mut State,
    reference_type: rows::ReferenceNode,
) -> Check<()> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_verification._verify_aggregate_body",
    );
    use crate::_project::project_sql_emission_aggregation::{AggregateOrigin, StageKey};
    use crate::_project::project_sql_emission_ast::RowColumn;
    use pietto_plan::_project::project_sql_plan_aggregation::{self as plan_aggregation, GroupKey};
    use pietto_plan::py::ProjectRowFieldOrLetBindingEtc4210bf as StageKeyOf;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let readable = readables_of(columns);
    let Some(realized) = &body.aggregation else {
        return Err("aggregate stage inventory");
    };
    let split = keys.len();
    if !Arc::ptr_eq(&realized.aggregation, stage)
        || realized.mode != stage.mode.value()
        || realized.empty_input != stage.empty_input.value()
        || body.columns.len() != keys.len() + values.len()
        || realized.keys.len() != split
        || (body.columns[..split].iter().zip(&realized.keys)).any(|pair| match pair {
            (RowColumn::AggregateKey(a), StageKey::Key(b)) => !Arc::ptr_eq(a, b),
            (RowColumn::ResultGroup(a), StageKey::Group(b)) => !Arc::ptr_eq(a, b),
            _ => true,
        })
        || realized.values.len() != values.len()
        || (body.columns[split..].iter().zip(&realized.values))
            .any(|pair| !matches!(pair, (RowColumn::AggregateValue(a), b) if Arc::ptr_eq(a, b)))
        || block.exports.len() != body.columns.len()
        || keys.len() != stage.authority.keys.len()
        || values.len() != stage.authority.aggregates.len()
        // An aggregation stage filters nothing: satisfying is its own later stage.
        || body.predicate.is_some()
        || body.r#final
    {
        return Err("aggregate stage inventory");
    }
    let ports: IndexMap<
        &Arc<Ref>,
        &Arc<pietto_plan::_project::project_sql_plan_expressions::ProjectSQLStagePort>,
    > = plan
        .stage_ports
        .iter()
        .map(|port| (&port.r#ref, port))
        .collect();
    for (index, (key, column)) in keys.iter().zip(&realized.keys).enumerate() {
        let at = index as i64;
        let export = ports.get(&block.exports[index]).copied();
        let read = columns.get(&key.input);
        if let Some(ReadColumn::NestedRead(read)) = read {
            // A nested key (D73.05) carries its whole group, which GROUP BY compares carrier
            // by carrier, on PostgreSQL only.
            let row_column = match column {
                StageKey::Key(c) => RowColumn::AggregateKey(c.clone()),
                StageKey::Group(c) => RowColumn::ResultGroup(c.clone()),
            };
            let port = export.map(|e| PortObject::Stage(e.clone()));
            let (StageKey::Group(group), Some(port), Some(export)) = (column, &port, export) else {
                return Err("nested group determinant");
            };
            if family != "postgres"
                || !group_key_is(&key.source, &stage.authority.keys[index])
                || !Arc::ptr_eq(&export.source, &key.r#ref)
                || !_same_carried_group(
                    &plan,
                    &row_column,
                    Some(&Readable::Nested(read.clone())),
                    port,
                    port,
                    at,
                    false,
                    None,
                )
            {
                return Err("nested group determinant");
            }
            state.nodes += group.carriers.len() as i64;
            state.symbols.push(group.symbol.clone());
            continue;
        }
        let read = match read {
            Some(ReadColumn::StageColumn(read)) => Some(read),
            _ => None,
        };
        let retained = grouping::key_logical(&key.source);
        let label = format!("c{index}");
        let incoming = ports.get(&key.input).copied();
        let own = match &key.source {
            GroupKey::ProjectComputedGroupKeyFact(fact) => {
                Some(StageKeyOf::LetBinding(fact.binding))
            }
            GroupKey::ProjectJoinedComputedGroupKeyOccurrence(occurrence) => Some(
                StageKeyOf::ProjectJoinedLetOccurrence(occurrence.let_value().occurrence.clone()),
            ),
            _ => None,
        };
        if let Some(own) = own {
            let own_is = |key: &StageKeyOf| match (key, &own) {
                (StageKeyOf::LetBinding(a), StageKeyOf::LetBinding(b)) => a == b,
                (
                    StageKeyOf::ProjectJoinedLetOccurrence(a),
                    StageKeyOf::ProjectJoinedLetOccurrence(b),
                ) => Arc::ptr_eq(a, b),
                _ => false,
            };
            // A computed determinant reads exactly its own established LET value.
            if !incoming.is_some_and(|incoming| own_is(&incoming.key))
                || !read.is_some_and(|read| read.field.is_none())
            {
                return Err("computed group determinant");
            }
        }
        let StageKey::Key(column) = column else {
            return Err("group determinant");
        };
        let (Some(export), Some(read), Some(retained)) = (export, read, retained) else {
            return Err("group determinant");
        };
        let realization = read.realization.as_ref().ok_or("AttributeError")?;
        let mut expected =
            StageColumn::new(at, &label, export.r#ref.clone().into(), realization.clone());
        expected.field = read.field.clone();
        expected.source_port = read.source_port.clone();
        expected.literal = read.literal.clone();
        expected.aggregate = Some(Arc::new(AggregateOrigin {
            kind: "group_key".to_owned(),
            aggregation: stage.clone().into(),
            result: export.r#ref.clone().into(),
            inputs: vec![read.terminal.clone()],
            key: Some(key.clone().into()),
            aggregate: None,
            function: None,
        }));
        // A key over another relation's window result is still it.
        expected.window = read.window.clone();
        if column.ordinal != at
            || !Arc::ptr_eq(&column.key, key)
            || !column.input_port.is(&key.input)
            || !group_key_is(&key.source, &stage.authority.keys[index])
            || !Arc::ptr_eq(&export.source, &key.r#ref)
            || !Arc::ptr_eq(&column.export, export)
            || !_same_read(&column.read, read)
            || (realization.tag.clone(), realization.nullable.clone()) != retained
            || grouping::group_key_problem(
                realization,
                true,
                rows::mysql_float_key_admitted(ast, request, realization),
            )
            .is_some()
            || column.label != label
            || column.symbol.position != at + 1
            || !column.symbol.binding.is(&export.r#ref)
            || column.symbol.name != label
            || !identifier_valid(&label, family, false, false)
            || !identifier_valid(&read.name, family, false, false)
            || !_same_read(&column.column, &expected)
            || column.column.scope.is_some()
        {
            return Err("group determinant");
        }
        state.nodes += 1;
        state.symbols.push(column.symbol.clone());
    }
    // A MySQL `first` or `last` only in the S13 statement and carrier classes, derived again
    // from the plan and this verifier's own stage columns.
    let ranked = family == "mysql"
        && grouping::ranked_statement(ast, &plan)
        && grouping::ranked_inputs(ast, &plan, columns, keys, values, reference_type);
    let verify = |state: &mut State, value: &RowValue, reference: &Arc<Ref>| {
        _verify_row_value(
            ast,
            request,
            value,
            reference,
            &readable,
            children,
            state,
            reference_type,
        )
    };
    fn argument_at(
        value: &pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregate,
        i: usize,
    ) -> Check<&Arc<Ref>> {
        value.arguments.get(i).ok_or("IndexError")
    }
    for (offset, (value, column)) in values.iter().zip(&realized.values).enumerate() {
        let index = split + offset;
        let at = index as i64;
        let export = ports.get(&block.exports[index]).copied();
        let label = format!("c{index}");
        let arguments =
            plan_aggregation::arguments(ast, &value.source).map_err(|_| "ValueError")?;
        let mut function = grouping::function_name(ast, &value.source);
        if function.as_deref() == Some("count_distinct") && arguments.len() > 1 {
            function = Some("count_distinct_tuple".to_owned());
        }
        let Some(function) = function.filter(|f| grouping::SPELLING.iter().any(|(k, _)| k == f))
        else {
            return Err("aggregate function outside the promised domain");
        };
        let function = function.as_str();
        let ordered = &ast
            .get(plan_aggregation::aggregate_call(ast, &value.source))
            .aggregate_order_by;
        if arguments.len() != value.arguments.len()
            || ordered.len() != value.order_by.len()
            || grouping::ORDERED_FUNCTIONS.contains(&function) != !ordered.is_empty()
            || !grouping::signature_arity(function, arguments.len() as i64)
        {
            return Err("aggregate argument signature");
        }
        let argument = column.argument.as_ref();
        if function == "count_distinct_tuple" {
            let Some(argument) = argument else {
                return Err("AttributeError");
            };
            let members: Vec<&RowValue> = std::iter::once(argument)
                .chain(&column.extra_arguments)
                .collect();
            if members.len() != value.arguments.len() {
                return Err("count_distinct_tuple arguments");
            }
            for (member, expected) in members.iter().zip(&value.arguments) {
                verify(state, member, expected)?;
                if grouping::argument_problem(function, member, family, false, false, false, false)
                    .is_some()
                {
                    return Err("count_distinct_tuple argument domain");
                }
            }
        } else if function == "string_agg" {
            let (Some(argument), Some(delimiter)) = (argument, &column.delimiter) else {
                return Err("string_agg arguments missing");
            };
            verify(state, argument, argument_at(value, 0)?)?;
            verify(state, delimiter, argument_at(value, 1)?)?;
            let problem = |value: &RowValue| {
                grouping::string_agg_argument_problem(&rows::realization_of(ast, value, "postgres"))
                    .is_some()
            };
            if problem(argument) || problem(delimiter) {
                return Err("string_agg argument domain");
            }
        } else if !value.arguments.is_empty() {
            let Some(argument) = argument else {
                return Err("aggregate argument missing");
            };
            verify(state, argument, argument_at(value, 0)?)?;
            if function == "filtered_sum" {
                let Some(delimiter) = &column.delimiter else {
                    return Err("conditional sum test missing");
                };
                verify(state, delimiter, argument_at(value, 1)?)?;
            }
            let problem = if grouping::FILTERED_FUNCTIONS.contains(&function) {
                grouping::filtered_problem(
                    ast,
                    function,
                    argument,
                    column.delimiter.as_ref().unwrap_or(argument),
                    family,
                    // S03: emission's blockers, which verification re-derives first, leave a
                    // MySQL conditional sum only in its cell.
                    family == "mysql",
                    false,
                )
            } else {
                let mysql_sum = family == "mysql" && function == "sum";
                // S02, S03: emission's blockers, which verification re-derives first, leave a
                // MySQL sum(Int) only in its cell.
                grouping::argument_problem(
                    function,
                    argument,
                    family,
                    mysql_sum,
                    family == "mysql"
                        && grouping::mysql_global_cell(ast, &plan, value, function, argument),
                    ranked,
                    mysql_sum,
                )
            };
            if problem.is_some() {
                return Err("aggregate argument outside its admitted domain");
            }
            if function == "quantile" {
                let Some(delimiter) = &column.delimiter else {
                    return Err("quantile fraction missing");
                };
                verify(state, delimiter, argument_at(value, 1)?)?;
                if !grouping::_input_terminals(delimiter).is_empty()
                    || rows::realization_of(ast, delimiter, family).tag != "Float"
                {
                    return Err("quantile fraction domain");
                }
            }
        } else if argument.is_some() || function != "count" {
            return Err("row count keeps no scalar argument");
        }
        let test = column.delimiter.as_ref();
        if column.repeats.len() != grouping::operand_repeats(family, function, argument, test) {
            return Err("aggregate operand repeat");
        }
        for (again, test_again) in &column.repeats {
            if test_again.is_some() != test.is_some() {
                return Err("aggregate operand repeat");
            }
            let written = std::iter::once(again).chain(test_again);
            for (at, (operand, first)) in written.zip(argument.into_iter().chain(test)).enumerate()
            {
                _verify_repeat(
                    ast,
                    request,
                    operand,
                    argument_at(value, at)?,
                    &readable,
                    children,
                    state,
                    reference_type,
                    &rows::realization_of(ast, first, family),
                )?;
            }
        }
        if column.order_by.len() != value.order_by.len() {
            return Err("internal order denominator");
        }
        for ((actual, expected), authored) in
            column.order_by.iter().zip(&value.order_by).zip(ordered)
        {
            verify(state, &actual.value, expected)?;
            let direction = ast.get(*authored).direction.as_deref().unwrap_or("asc");
            if actual.direction != direction
                || grouping::order_key_problem(
                    function,
                    family,
                    &rows::realization_of(ast, &actual.value, family),
                )
                .is_some()
            {
                return Err("internal order domain");
            }
        }
        let retained = grouping::result_value(&value.source)
            .ok_or("aggregate result logical type evidence")?;
        let argument_realization = argument.and_then(value_realization);
        let expected = _aggregate_result_realization(
            family,
            function,
            argument_realization,
            &retained,
            false,
        )?;
        let Some(export) = export else {
            return Err("aggregate occurrence");
        };
        let inputs: Vec<rows::PlanRef> = if let Some(argument) = argument {
            (std::iter::once(argument)
                .chain(&column.delimiter)
                .chain(&column.extra_arguments))
            .flat_map(grouping::_input_terminals)
            .chain(
                column
                    .order_by
                    .iter()
                    .flat_map(|order| grouping::_input_terminals(&order.value)),
            )
            .collect()
        } else {
            (block.inputs.iter())
                .map(|reference| match columns.get(reference) {
                    Some(ReadColumn::NestedRead(n)) => Ok(n.group.column().terminal.clone()),
                    Some(ReadColumn::StageColumn(c)) => Ok(c.terminal.clone()),
                    None => Err("KeyError"),
                })
                .collect::<Check<_>>()?
        };
        let mut image =
            StageColumn::new(at, &label, export.r#ref.clone().into(), Arc::new(expected));
        image.aggregate = Some(Arc::new(AggregateOrigin {
            kind: "aggregate_result".to_owned(),
            aggregation: stage.clone().into(),
            result: export.r#ref.clone().into(),
            inputs,
            key: None,
            aggregate: Some(value.clone().into()),
            function: Some(function.to_owned()),
        }));
        if column.ordinal != at
            || !Arc::ptr_eq(&column.aggregate, value)
            || !aggregate_is(&value.source, &stage.authority.aggregates[offset])
            || column.function != function
            || column.spelling != grouping::spelling(family, function)
            || column.distinct != grouping::DISTINCT_FUNCTIONS.contains(&function)
            || column.argument_cast != grouping::argument_cast(family, function, argument_realization)
            // Q1: SUM(Int) is cast to bigint before and after it accumulates; a VAR_SAMP is
            // cast to float8 once, under its SQRT; a float8 SUM is not cast.
            || column.result_cast
                != grouping::result_cast(family, function, argument_realization, false)
            || column.delimiter.is_some()
                != ["string_agg", "quantile", "filtered_sum"].contains(&function)
            || !column.order_by.is_empty() != grouping::ORDERED_FUNCTIONS.contains(&function)
            || function != "count_distinct_tuple" && !column.extra_arguments.is_empty()
            || !Arc::ptr_eq(&export.source, &value.r#ref)
            || !Arc::ptr_eq(&column.export, export)
            || column.label != label
            || column.symbol.position != at + 1
            || !column.symbol.binding.is(&export.r#ref)
            || column.symbol.name != label
            || !identifier_valid(&label, family, false, false)
            || !_same_read(&column.column, &image)
        {
            return Err("aggregate occurrence");
        }
        state.nodes += 1;
        state.symbols.push(column.symbol.clone());
    }
    Ok(())
}

/// py: `_project/project_sql_emission_verification.py:3482`
pub fn _verify_helper_carry(
    column: &crate::_project::project_sql_emission_ast::RowColumn,
    ordinal: i64,
    helper: &Arc<ProjectSQLResultPort>,
    columns: &Readables,
) -> bool {
    use crate::_project::project_sql_emission_ast::RowColumn;
    let label = format!("c{ordinal}");
    let Some(Readable::Column(read)) = columns.get(&ReadKey::of(&helper.source)) else {
        // A missing read is False; a NestedRead fails `_same_read` (AttributeError: False too).
        return false;
    };
    let RowColumn::Carry(column) = column else {
        return false;
    };
    let mut expected = (**read).clone();
    expected.position = ordinal;
    expected.name = label.clone();
    expected.terminal = helper.r#ref.clone().into();
    helper.canonical.is_none()
        && column.ordinal == ordinal
        && matches!(
            &column.export,
            crate::_project::project_sql_emission_results::PortObject::Result(port) if Arc::ptr_eq(port, helper)
        )
        && column.input_port.is(&helper.source)
        && column.label == label
        && column.symbol.position == ordinal + 1
        && column.symbol.binding.is(&helper.r#ref)
        && column.symbol.name == label
        && _same_read(&column.read, read)
        && _same_read(&column.column, &expected)
}

/// py: `_project/project_sql_emission_verification.py:3510`
/// The exact canonical visible mapping; a hidden determinant stays hidden. `terminals` defaults
/// to the definition's own; `columns` are the stage's input reads by input port.
pub fn _verify_aggregate_projection(
    request: &PreparedEmission,
    body: &crate::_project::project_sql_emission_ast::RowBody,
    block: &pietto_plan::_project::project_sql_plan::ProjectSQLSelectBlock,
    stage: &pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregation,
    projections: &[Arc<
        pietto_plan::_project::project_sql_plan_aggregation::ProjectSQLAggregateProjection,
    >],
    columns: &crate::_project::project_sql_emission_ast::Available,
    state: &mut State,
    terminals: Option<&[scopes::Terminal]>,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::RowColumn;
    use crate::_project::project_sql_emission_scopes::Terminal as T;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let exports = &body.definition.original.exports;
    let terminals = terminals.unwrap_or(&body.definition.terminals);
    let helpers = terminals.get(exports.len()..).unwrap_or(&[]);
    if body.aggregation.is_some()
        || body.columns.len() != exports.len() + helpers.len()
        || projections.len() != exports.len()
        || terminals.len() < exports.len()
        || body.terminals.len() != terminals.len()
        || (body.terminals.iter().zip(terminals)).any(|(actual, expected)| {
            !matches!(
                (actual, expected),
                (PortObject::Port(a), T::ProjectSQLPort(b)) if Arc::ptr_eq(a, b)
            ) && !matches!(
                (actual, expected),
                (PortObject::Result(a), T::ProjectSQLResultPort(b)) if Arc::ptr_eq(a, b)
            )
        })
    {
        return Err("aggregate projection denominator");
    }
    let readable = readables_of(columns);
    for (offset, (column, helper)) in body.columns[exports.len()..]
        .iter()
        .zip(helpers)
        .enumerate()
    {
        // A canonical port has no `source` (AttributeError in Python).
        let T::ProjectSQLResultPort(helper) = helper else {
            return Err("AttributeError");
        };
        if body.r#final
            || !_verify_helper_carry(column, (exports.len() + offset) as i64, helper, &readable)
        {
            return Err("aggregate projection helper carry");
        }
        if let RowColumn::Carry(carry) = column {
            state.symbols.push(carry.symbol.clone());
        }
    }
    for (position, (((column, projection), export), terminal)) in (body.columns.iter())
        .zip(projections)
        .zip(exports)
        .zip(terminals)
        .enumerate()
    {
        let at = position as i64;
        let read = columns.get(&projection.input);
        if let Some(ReadColumn::NestedRead(read)) = read {
            if !Arc::ptr_eq(&projection.block, &block.r#ref)
                || !Arc::ptr_eq(&projection.aggregation, &stage.r#ref)
                || !Arc::ptr_eq(&projection.export, &export.r#ref)
                || !_same_carried_group(
                    &plan,
                    column,
                    Some(&Readable::Nested(read.clone())),
                    &PortObject::Port(export.clone()),
                    &terminal_port(terminal),
                    at,
                    body.r#final,
                    None,
                )
            {
                return Err("nested aggregate result projection");
            }
            let RowColumn::ResultGroup(group) = column else {
                return Err("nested aggregate result projection");
            };
            state.nodes += 2 * (group.carriers.len() as i64 - 1);
            state.symbols.push(group.symbol.clone());
            continue;
        }
        let label = if body.r#final {
            export.identity.name.clone()
        } else {
            format!("c{position}")
        };
        let (RowColumn::AggregateProjection(column), Some(ReadColumn::StageColumn(read))) =
            (column, read)
        else {
            return Err("aggregate result projection");
        };
        let realization = read
            .realization
            .clone()
            .ok_or("aggregate result projection")?;
        let mut expected = StageColumn::new(
            at,
            &label,
            terminal_ref(terminal).clone().into(),
            realization,
        );
        expected.field = read.field.clone();
        expected.source_port = read.source_port.clone();
        expected.literal = read.literal.clone();
        expected.scope = read.scope.clone();
        expected.aggregate = read.aggregate.clone();
        expected.window = read.window.clone();
        if column.ordinal != at
            || !Arc::ptr_eq(&column.projection, projection)
            || !Arc::ptr_eq(&projection.block, &block.r#ref)
            || !Arc::ptr_eq(&projection.aggregation, &stage.r#ref)
            || !Arc::ptr_eq(&projection.export, &export.r#ref)
            || !Arc::ptr_eq(&column.export, export)
            || !Arc::ptr_eq(&column.input_port, &projection.input)
            || !_same_read(&column.read, read)
            || column.label != label
            || column.symbol.position != at + 1
            || !column.symbol.binding.is(&export.r#ref)
            || column.symbol.name != label
            || !identifier_valid(&label, family, body.r#final, false)
            || !identifier_valid(&read.name, family, false, false)
            || !_same_read(&column.column, &expected)
        {
            return Err("aggregate result projection");
        }
        state.symbols.push(column.symbol.clone());
    }
    Ok(())
}
