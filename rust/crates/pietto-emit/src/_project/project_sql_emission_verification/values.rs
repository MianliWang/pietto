//! VALUES and table-function units.

use super::*;

/// py: `_project/project_sql_emission_verification.py:5696`
/// Independent declared-type realization of one VALUES column's fixed cells (`PyValue::None` a
/// NULL cell): the storage kind and the realization.
pub fn _values_column_realization(
    tag: &str,
    decimal: Option<(i64, i64)>,
    nullable: &BoolOrStr,
    cells: &[PyValue],
    family: &str,
) -> Result<(&'static str, Realization), &'static str> {
    let present: Vec<&PyValue> = cells
        .iter()
        .filter(|c| !matches!(c, PyValue::None))
        .collect();
    let int64 = |n: &PyInt| n.decimal_unlimited().parse::<i64>().ok();
    let valid = |v: &PyValue| match (tag, v) {
        ("Bool", PyValue::Bool(_)) => Ok(true),
        ("Int", PyValue::Int(n)) => Ok(int64(n).is_some()),
        ("Float", PyValue::Float(x)) => Ok(x.is_finite()),
        // Written with the places of its column, and no more digits before them.
        ("Decimal", cell) => Ok(decimals::literal_digits(cell).zip(decimal).is_some_and(
            |((precision, places), (most, scale))| places == scale && precision <= most,
        )),
        // A lone surrogate fails `encode("utf-8")` (UnicodeEncodeError, a ValueError).
        ("Text", PyValue::Str(s)) => {
            Ok((family != "postgres" || !s.code_points().any(|c| c == 0)) && s.as_str().is_some())
        }
        ("Bool" | "Int" | "Float" | "Text", _) => Ok(false),
        _ => Err("KeyError"),
    };
    for v in &present {
        if !valid(v)? {
            return Err("values cell domain");
        }
    }
    if present.is_empty() && !["Bool", "Int", "Float", "Decimal", "Text"].contains(&tag) {
        return Err("KeyError");
    }
    let sized = |(precision, scale): (i64, i64)| {
        (1..=65).contains(&precision)
            && (0..=precision).contains(&scale)
            && (family == "postgres" || scale <= 30)
    };
    if decimal.is_some() != (tag == "Decimal") || !decimal.is_none_or(sized) {
        return Err("values column digits");
    }
    let storage = match (family, tag) {
        ("postgres", "Bool") => "pg_bool",
        ("postgres", "Int") => "pg_int8",
        ("postgres", "Float") => "pg_float8",
        ("postgres", "Decimal") => "pg_numeric",
        ("postgres", "Text") => "pg_text",
        ("mysql", "Bool") => "my_signed_bool",
        ("mysql", "Int") => "my_signed_int",
        ("mysql", "Float") => "my_double",
        ("mysql", "Decimal") => "my_decimal",
        ("mysql", "Text") => "my_utf8mb4_text",
        _ => return Err("KeyError"),
    };
    let digits = |kind: &str| {
        let mut described = dict(&[("kind", kind)]);
        for (name, value) in (decimal.iter())
            .flat_map(|(precision, scale)| [("precision", *precision), ("scale", *scale)])
        {
            described.insert(name.to_owned(), rows::int_value(value));
        }
        described
    };
    let mut proven = None;
    let domain = match tag {
        "Int" => {
            let numbers: Vec<i64> = (present.iter())
                .map(|v| match v {
                    PyValue::Int(n) => int64(n).expect("checked"),
                    _ => unreachable!("checked"),
                })
                .collect();
            let low = numbers.iter().min().copied().unwrap_or(i64::MIN);
            let high = numbers.iter().max().copied().unwrap_or(i64::MAX);
            proven = Some((i64::MIN, i64::MAX));
            let mut domain = dict(&[("kind", "int_range")]);
            domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
            domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
            domain
        }
        "Text" => {
            let widest = (present.iter())
                .map(|v| match v {
                    PyValue::Str(s) => s.len(),
                    _ => unreachable!("checked"),
                })
                .max()
                .unwrap_or(0);
            let postgres = family == "postgres";
            dict_pairs(&[
                ("kind", Value::Str("text".into())),
                ("max_characters", Value::Int(PyInt::from(widest as i64))),
                (
                    "encoding",
                    Value::Str((if postgres { "UTF8" } else { "utf8mb4" }).into()),
                ),
                (
                    "collation",
                    Value::Str((if postgres { "C" } else { "utf8mb4_0900_bin" }).into()),
                ),
                ("padding", Value::Str("NO PAD".into())),
            ])
        }
        "Bool" => dict(&[("kind", "bool01")]),
        "Decimal" => digits("decimal"),
        _ => dict(&[("kind", "finite_float"), ("format", "binary64")]),
    };
    Ok((
        storage,
        Realization::new(tag, digits(storage), nullable.clone(), domain, proven),
    ))
}

/// py: `_project/project_sql_emission_verification.py:5743`
/// Independent VALUES correspondence from the retained plan alone: the column inventory, each
/// declared column's type, nullability and fixed cells, every output's realization and the
/// terminal image are re-derived from the plan collections and the authored body.
pub fn _verify_values_unit(
    ast: &Ast,
    request: &PreparedEmission,
    unit: &Unit,
    definition: &Arc<scopes::ScopeDefinition>,
    body: &Arc<ProjectSQLValuesBody>,
    position: i64,
    last: bool,
    state: &mut State,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::{canonical_is, terminal_ref};
    use crate::_project::project_sql_emission_values as valuing;
    use pietto_plan::py::ProjectValuesRelationOrProjectTableFunctionRelation as Relation;
    use pietto_project_core::_project::module_catalog::occ_def_raw;
    use pietto_project_core::_project::project_values::ProjectValuesLiteral;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let plan = request.plan().map_err(|_| "ValueError")?;
    let family = request.family.as_str();
    let exports = &definition.original.exports;
    let mut columns: Vec<&Arc<ProjectSQLValuesColumn>> = plan
        .values_columns
        .iter()
        .filter(|c| Arc::ptr_eq(&c.body, &body.r#ref))
        .collect();
    columns.sort_by_key(|c| c.position);
    let relation = match &body.relation {
        Relation::ProjectValuesRelation(relation) if body.function.is_none() => relation,
        _ => {
            return _verify_function_unit(
                ast, request, unit, definition, body, &columns, position, last, state,
            );
        }
    };
    let authored = ast.get(ast.get(relation.definition).body);
    let owner = definition.original.entry.owner();
    let Unit::Values(values) = unit else {
        return Err("values unit placement");
    };
    // shortcut: Python's `unit.rows is body.rows is relation.rows` reads as equal rows here (the
    // builder copies them); a drifted copy still fails.
    if !Arc::ptr_eq(&values.definition, definition)
        || !Arc::ptr_eq(&values.body, body)
        || values.index != position
        || values.r#final != last
        || values.r#final != Arc::ptr_eq(&owner, &plan.scope.selected_owner)
        // A VALUES unit is never a table function, whatever its rows look like.
        || values.function.is_some()
        || !values.arguments.is_empty()
        || !body.arguments.is_empty()
        || body.row_count.is_some()
        || relation.definition.raw() != occ_def_raw(&owner.definition)
        || !relation.diagnostics.is_empty()
        || values.rows != body.rows
        || body.rows != relation.rows
        || body.rows.len() != authored.rows.len()
        || !refs_eq(columns.iter().map(|c| &c.r#ref), &body.columns)
        || columns.len() != authored.columns.len()
        || values.columns.len() != columns.len()
        || exports.len() != columns.len()
        || definition.terminals.len() != columns.len()
        || body.rows.iter().any(|row| row.len() != columns.len())
        || request
            .layout
            .uses
            .iter()
            .any(|u| Arc::ptr_eq(&u.original.consumer, &definition.original.r#ref))
        || values.scope.position != 0
        || !values.scope.binding.is(&body.r#ref)
        || values.scope.name != format!("v{}", body.r#ref.position)
    {
        return Err("values unit placement");
    }
    for (ordinal, ((((realized, column), export), terminal), declared)) in values
        .columns
        .iter()
        .zip(&columns)
        .zip(exports)
        .zip(&definition.terminals)
        .zip(&authored.columns)
        .enumerate()
    {
        let declared = ast.get(*declared);
        let declared_type = ast.get(declared.r#type);
        let nullability = declared_type.nullability.value();
        let nullable = nullability == "nullable";
        let decimal = declared_decimal(ast, declared.r#type);
        if !matches!(
            declared_type.name.as_str(),
            "Bool" | "Int" | "Float" | "Decimal" | "Text"
        ) || declared_type.arguments.is_empty() != decimal.is_none()
            || column.source.decimal != decimal
            || !matches!(nullability, "nullable" | "not_null")
            || column.source.name != declared.name
            || column.source.logical_type != declared_type.name
            || column.source.nullable != nullable
            || body
                .rows
                .iter()
                .any(|row| matches!(row[ordinal], ProjectValuesLiteral::None) && !nullable)
        {
            return Err("values declared column");
        }
        let cells: Vec<PyValue> = body
            .rows
            .iter()
            .map(|row| valuing::literal(&row[ordinal]))
            .collect();
        let (storage, realization) = _values_column_realization(
            &declared_type.name,
            decimal,
            &BoolOrStr::Bool(nullable),
            &cells,
            family,
        )?;
        let label = if values.r#final {
            export.identity.name.clone()
        } else {
            format!("c{ordinal}")
        };
        let image = StageColumn::new(
            ordinal as i64,
            &label,
            terminal_ref(terminal).clone().into(),
            Arc::new(realization.clone()),
        );
        if realized.ordinal != ordinal as i64
            || !Arc::ptr_eq(&realized.source, column)
            || !Arc::ptr_eq(&realized.export, export)
            || !scopes::same_terminal(&realized.output, terminal)
            || !Arc::ptr_eq(&column.output, terminal_ref(terminal))
            || !canonical_is(terminal, export)
            || column.position != ordinal as i64
            || realized.physical != storage
            || !_same_realization(&realized.realization, &realization)
            || realized.label != label
            || realized.symbol.position != ordinal as i64 + 1
            || !realized.symbol.binding.is(&export.r#ref)
            || realized.symbol.name != label
            || !identifier_valid(&label, family, values.r#final, false)
            || !_same_read(&realized.column, &image)
        {
            return Err("values column");
        }
        state.symbols.push(realized.symbol.clone());
    }
    if !same_terminals(&values.terminals, &definition.terminals) {
        return Err("values terminals");
    }
    _verify_body_scope(unit, position, state, false)?;
    state.nodes += 2 + values.columns.len() as i64 * (1 + values.rows.len() as i64);
    Ok(())
}

/// `tuple(a) == tuple(b)` of two terminal sequences (each element by identity).
pub(super) fn same_terminals(actual: &[scopes::Terminal], expected: &[scopes::Terminal]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| scopes::same_terminal(a, b))
}

/// py: `_project/project_sql_emission_verification.py:5856`
/// Independent table-function correspondence from the authored call: the function identity,
/// three values and row bound are re-derived from the AST; the unit is one PostgreSQL CTE of
/// exactly one non-null Int column.
pub fn _verify_function_unit(
    ast: &Ast,
    request: &PreparedEmission,
    unit: &Unit,
    definition: &Arc<scopes::ScopeDefinition>,
    body: &Arc<ProjectSQLValuesBody>,
    columns: &[&Arc<ProjectSQLValuesColumn>],
    position: i64,
    last: bool,
    state: &mut State,
) -> Check<()> {
    use crate::_project::project_sql_emission_ast::{canonical_is, terminal_ref};
    use crate::_project::project_sql_emission_values as valuing;
    use pietto_plan::py::ProjectValuesRelationOrProjectTableFunctionRelation as Relation;
    use pietto_project_core::_project::module_catalog::occ_def_raw;
    use pietto_qbir::_project::project_query_block_ir_verification::table_function_facts;
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    // A VALUES relation has no table-function facts (Python: `facts is None`).
    let Relation::ProjectTableFunctionRelation(relation) = &body.relation else {
        return Err("table function unit placement");
    };
    let plan = request.plan().map_err(|_| "ValueError")?;
    let authored = ast.get(relation.definition);
    let exports = &definition.original.exports;
    let owner = definition.original.entry.owner();
    let (Some((function, (start, stop, step), row_count)), Unit::Values(values)) =
        (table_function_facts(ast, relation.definition), unit)
    else {
        return Err("table function unit placement");
    };
    let arguments = [start, stop, step];
    if relation.definition.raw() != occ_def_raw(&owner.definition)
        || request.family != "postgres"
        || !Arc::ptr_eq(&values.definition, definition)
        || !Arc::ptr_eq(&values.body, body)
        || values.index != position
        || values.r#final
        || last
        || Arc::ptr_eq(&owner, &plan.scope.selected_owner)
        || !values.rows.is_empty()
        || !body.rows.is_empty()
        || values.function.as_deref() != Some(function)
        || body.function.as_deref() != Some(function)
        || values.function.as_deref() != Some(valuing::SERIES_IDENTITY)
        || values.arguments != arguments
        || body.arguments != arguments
        || body.row_count != Some(row_count)
        || !refs_eq(columns.iter().map(|c| &c.r#ref), &body.columns)
        || columns.len() != 1
        || values.columns.len() != 1
        || exports.len() != 1
        || definition.terminals.len() != 1
        || request
            .layout
            .uses
            .iter()
            .any(|u| Arc::ptr_eq(&u.original.consumer, &definition.original.r#ref))
        || values.scope.position != 0
        || !values.scope.binding.is(&body.r#ref)
        || values.scope.name != authored.name
        || !identifier_valid(&authored.name, "postgres", false, false)
    {
        return Err("table function unit placement");
    }
    let (realized, column, export, terminal) = (
        &values.columns[0],
        columns[0],
        &exports[0],
        &definition.terminals[0],
    );
    let (storage, realization) =
        _values_column_realization("Int", None, &BoolOrStr::Bool(false), &[], "postgres")?;
    let image = StageColumn::new(
        0,
        "c0",
        terminal_ref(terminal).clone().into(),
        Arc::new(realization.clone()),
    );
    if realized.ordinal != 0
        || !Arc::ptr_eq(&realized.source, column)
        || !Arc::ptr_eq(&realized.export, export)
        || !scopes::same_terminal(&realized.output, terminal)
        || !Arc::ptr_eq(&column.output, terminal_ref(terminal))
        || !canonical_is(terminal, export)
        || column.position != 0
        || column.source.name != authored.name
        || column.source.logical_type != "Int"
        || column.source.nullable
        || storage != valuing::SERIES_PHYSICAL
        || realized.physical != storage
        || !_same_realization(&realized.realization, &realization)
        || realized.label != "c0"
        || realized.symbol.position != 1
        || !realized.symbol.binding.is(&export.r#ref)
        || realized.symbol.name != "c0"
        || !_same_read(&realized.column, &image)
    {
        return Err("table function column");
    }
    state.symbols.push(realized.symbol.clone());
    if !same_terminals(&values.terminals, &definition.terminals) {
        return Err("table function terminals");
    }
    _verify_body_scope(unit, position, state, false)?;
    state.nodes += 2 + values.columns.len() as i64 + values.arguments.len() as i64;
    Ok(())
}
