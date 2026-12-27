//! The SQLSelect path: the AST check, the bytes and the requirements.

use super::*;

/// py: `_project/project_sql_emission_verification.py:271`
pub fn verify_sql_ast(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    _guarded: Option<&dyn crate::ports::GuardPort>,
) -> bool {
    // Python's `except (AttributeError, TypeError, ValueError, IndexError, KeyError)`.
    _verify_sql_ast(ast, request, query, _guarded).unwrap_or(false)
}

/// A projected export's provenance in `verify_sql_ast`: a transported fixed literal, or the
/// source port, field and scan of a column read.
#[derive(Clone)]
enum ColumnProvenance {
    Literal(Arc<parameters::LiteralOrigin>),
    Field(
        Arc<ProjectSQLPort>,
        Arc<crate::_project::project_sql_emission_contract::BoundField>,
        Arc<crate::_project::project_sql_emission_ast::SQLScan>,
    ),
}

/// `origin_port is terminal` of a literal origin's terminal and a definition terminal.
fn origin_is_terminal(port: &parameters::OriginPort, terminal: &scopes::Terminal) -> bool {
    use parameters::OriginPort as O;
    use scopes::Terminal as T;
    match (port, terminal) {
        (O::ProjectSQLPort(a), T::ProjectSQLPort(b)) => Arc::ptr_eq(a, b),
        (O::ProjectSQLResultPort(a), T::ProjectSQLResultPort(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

fn _verify_sql_ast(
    ast: &Ast,
    request: &Arc<PreparedEmission>,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    guarded: Option<&dyn crate::ports::GuardPort>,
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::{SQLCTE, projection_chain_shape, terminal_ref};
    use crate::py::{
        SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned,
        SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    use pietto_semantic::semantic::source_connectors::identifier_valid;
    let Q::SQLSelect(select) = query else {
        return Ok(false);
    };
    if !prepared_current(ast, request).map_err(|_| "ValueError")?
        || !Arc::ptr_eq(&select.request, request)
    {
        return Ok(false);
    }
    let plan = request.plan().map_err(|_| "ValueError")?;
    if !projection_chain_shape(ast, &plan)
        || !_structural_blockers(ast, request, guarded)?.is_empty()
    {
        return Ok(false);
    }
    let sources: HashMap<*const Ref, &Arc<ProjectSQLSourceBinding>> = plan
        .sources
        .iter()
        .map(|source| (Arc::as_ptr(&source.r#ref), source))
        .collect();
    let definitions: Vec<&Arc<scopes::ScopeDefinition>> = request
        .layout
        .definitions
        .iter()
        .filter(|d| !sources.contains_key(&Arc::as_ptr(&d.original.r#ref)))
        .collect();
    let last = *definitions.last().ok_or("IndexError")?;
    if select.ctes.len() + 1 != definitions.len()
        || !Arc::ptr_eq(&select.definition, last)
        || !Arc::ptr_eq(&last.original.entry.owner(), &plan.scope.selected_owner)
    {
        return Ok(false);
    }
    let mut available: HashMap<*const Ref, &Arc<SQLCTE>> = HashMap::new();
    let mut provenance: HashMap<*const Ref, ColumnProvenance> = HashMap::new();
    let mut expressions_seen: Vec<ProjectSQLExpression> = Vec::new();
    let repeated = OnceCell::new();
    let mut symbols: Vec<*const SQLSymbol> = Vec::new();
    let mut value_nodes: Vec<ValueNode> = Vec::new();
    let mut nodes = 0usize;
    let bodies: Vec<&Arc<crate::_project::project_sql_emission_ast::SQLSelect>> = select
        .ctes
        .iter()
        .map(|cte| &cte.body)
        .chain(std::iter::once(select))
        .collect();
    for (index, (definition, body)) in definitions.iter().zip(&bodies).enumerate() {
        let r#final = Arc::ptr_eq(body, select);
        if !Arc::ptr_eq(&body.request, request)
            || !Arc::ptr_eq(&body.definition, definition)
            || (!r#final && !body.ctes.is_empty())
        {
            return Ok(false);
        }
        let matches: Vec<_> = request
            .layout
            .uses
            .iter()
            .filter(|u| Arc::ptr_eq(&u.consumer, definition))
            .collect();
        if matches.len() != 1 {
            return Ok(false);
        }
        let binding = matches[0];
        let r#use = binding.original.project();
        let scan = &body.scan;
        let (scan_use, scan_binding, scan_symbol) = match scan {
            Scanned::SQLScan(s) => (&s.r#use, &s.binding, &s.symbol),
            Scanned::SQLNamedUse(s) => (&s.r#use, &s.binding, &s.symbol),
        };
        match sources.get(&Arc::as_ptr(&r#use.producer)) {
            Some(source) => {
                let Scanned::SQLScan(scanned) = scan else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&scanned.source, source)
                    || !request
                        .sources
                        .iter()
                        .any(|s| Arc::ptr_eq(&scanned.realization, s))
                    || !Arc::ptr_eq(&scanned.realization.owner, &scanned.source.source.owner())
                {
                    return Ok(false);
                }
            }
            None => {
                let Scanned::SQLNamedUse(named) = scan else {
                    return Ok(false);
                };
                if !available
                    .get(&Arc::as_ptr(&r#use.producer))
                    .is_some_and(|cte| Arc::ptr_eq(&named.cte, cte))
                {
                    return Ok(false);
                }
            }
        }
        if !Arc::ptr_eq(scan_use, r#use)
            || !Arc::ptr_eq(scan_binding, binding)
            || scan_symbol.position != 0
            || !scan_symbol.binding.is(&r#use.r#ref)
            || scan_symbol.name != format!("s{}", r#use.r#ref.position)
        {
            return Ok(false);
        }
        symbols.push(Arc::as_ptr(scan_symbol));
        nodes += 2;
        let blocks: Vec<_> = plan
            .blocks
            .iter()
            .filter(|b| Arc::ptr_eq(&b.definition, &definition.original.r#ref))
            .collect();
        if blocks.len() != 1 {
            return Ok(false);
        }
        let projections: Vec<_> = plan
            .projections
            .iter()
            .filter(|p| Arc::ptr_eq(&p.block, &blocks[0].r#ref))
            .collect();
        let exports = &definition.original.exports;
        if body.columns.len() != exports.len() || projections.len() != exports.len() {
            return Ok(false);
        }
        for (position, ((column, projection), export)) in body
            .columns
            .iter()
            .zip(&projections)
            .zip(exports)
            .enumerate()
        {
            let (ordinal, column_scan, column_projection, column_export, label) = match column {
                C::SQLColumn(c) => (c.ordinal, &c.scan, &c.projection, &c.export, &c.label),
                C::SQLLiteralColumn(c) => (c.ordinal, &c.scan, &c.projection, &c.export, &c.label),
            };
            let expected_label = if r#final {
                export.identity.name.clone()
            } else {
                format!("c{position}")
            };
            if ordinal != position as i64
                || column_scan != scan
                || !Arc::ptr_eq(column_projection, projection)
                || !Arc::ptr_eq(column_export, export)
                || *label != expected_label
            {
                return Ok(false);
            }
            let expression = plan
                .expressions
                .get(usize::try_from(projection.expression.position).map_err(|_| "IndexError")?)
                .ok_or("IndexError")?;
            if !Arc::ptr_eq(expression.r#ref(), &projection.expression)
                || !Arc::ptr_eq(&projection.export, &export.r#ref)
                || !projection
                    .input_use
                    .as_ref()
                    .is_some_and(|u| Arc::ptr_eq(u, &r#use.r#ref))
            {
                return Ok(false);
            }
            if let C::SQLLiteralColumn(column) = column
                && let Some(value) = &column.value
            {
                let origin = &column.origin;
                let terminal = definition.terminals.get(position).ok_or("IndexError")?;
                if !same_chain(&origin.value, value)
                    || !matches!(&origin.export, parameters::OriginPort::ProjectSQLPort(p) if Arc::ptr_eq(p, export))
                    || !origin_is_terminal(&origin.terminal, terminal)
                    || projection.source_port.is_some()
                    || projection.input_port.is_some()
                    || column.producer.is_some()
                    || !column.symbol.binding.is(&export.r#ref)
                    || column.symbol.name != column.label
                    || !_verify_value(
                        ast,
                        request,
                        value,
                        expression,
                        None,
                        &mut expressions_seen,
                        &mut value_nodes,
                        &repeated,
                    )?
                {
                    return Ok(false);
                }
                if !_literal_ports(ast, origin, &[export]) {
                    return Ok(false);
                }
                if column.symbol.position != position as i64 + 1
                    || !identifier_valid(&column.label, &request.family, r#final, false)
                {
                    return Ok(false);
                }
                symbols.push(Arc::as_ptr(&column.symbol));
                nodes += 2;
                provenance.insert(
                    Arc::as_ptr(&export.r#ref),
                    ColumnProvenance::Literal(origin.clone()),
                );
                continue;
            }
            let pairs: Vec<(usize, &Arc<scopes::TerminalBinding>)> = binding
                .bindings
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    projection
                        .input_port
                        .as_ref()
                        .is_some_and(|p| Arc::ptr_eq(&b.input_port.r#ref, p))
                })
                .collect();
            if pairs.len() != 1 {
                return Ok(false);
            }
            let (input_position, link) = pairs[0];
            let (canonical, input_port) = (link.canonical.project(), link.input_port.project());
            let (producer_is_link, input_port_ok) = match column {
                C::SQLColumn(c) => (
                    Arc::ptr_eq(&c.producer, link),
                    Arc::ptr_eq(&c.input_port, input_port),
                ),
                C::SQLLiteralColumn(c) => (
                    c.producer.as_ref().is_some_and(|p| Arc::ptr_eq(p, link)),
                    true,
                ),
            };
            if !producer_is_link
                || !input_port_ok
                || !projection
                    .source_port
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &canonical.r#ref))
                || !Arc::ptr_eq(&projection.export, &export.r#ref)
                || !projection
                    .input_use
                    .as_ref()
                    .is_some_and(|u| Arc::ptr_eq(u, &r#use.r#ref))
            {
                return Ok(false);
            }
            if !matches!(expression, E::ProjectSQLReference(_)) {
                return Ok(false);
            }
            expressions_seen.push(expression.clone());
            let column = match column {
                C::SQLLiteralColumn(column) => {
                    let Scanned::SQLNamedUse(named) = scan else {
                        return Ok(false);
                    };
                    let carried = match provenance.get(&Arc::as_ptr(&canonical.r#ref)) {
                        Some(ColumnProvenance::Literal(origin)) => {
                            Arc::ptr_eq(origin, &column.origin)
                        }
                        _ => false,
                    };
                    if column.value.is_some()
                        || !carried
                        || !_literal_ports(ast, &column.origin, &[canonical, input_port, export])
                    {
                        return Ok(false);
                    }
                    let name = &named
                        .cte
                        .columns
                        .get(input_position)
                        .ok_or("IndexError")?
                        .name;
                    let symbol = &column.symbol;
                    if symbol.position != position as i64 + 1
                        || !symbol.binding.is(&input_port.r#ref)
                        || symbol.name != *name
                        || !identifier_valid(name, &request.family, false, false)
                        || !identifier_valid(&column.label, &request.family, r#final, false)
                    {
                        return Ok(false);
                    }
                    symbols.push(Arc::as_ptr(symbol));
                    nodes += 1;
                    provenance.insert(
                        Arc::as_ptr(&export.r#ref),
                        ColumnProvenance::Literal(column.origin.clone()),
                    );
                    continue;
                }
                C::SQLColumn(column) => column,
            };
            let (physical, field, origin, name) = match scan {
                Scanned::SQLScan(scanned) => {
                    let physical = canonical;
                    let fields: Vec<_> = scanned
                        .realization
                        .fields
                        .iter()
                        .filter(|f| Arc::ptr_eq(&f.field, &physical.field))
                        .collect();
                    if fields.len() != 1
                        || !plan.source_ports.iter().any(|p| Arc::ptr_eq(physical, p))
                    {
                        return Ok(false);
                    }
                    (
                        physical.clone(),
                        Arc::clone(fields[0]),
                        Arc::clone(scanned),
                        fields[0].column.clone(),
                    )
                }
                Scanned::SQLNamedUse(named) => {
                    // Python unpacks the recorded triple: a literal there is a TypeError.
                    let ColumnProvenance::Field(physical, field, origin) = provenance
                        .get(&Arc::as_ptr(&canonical.r#ref))
                        .ok_or("KeyError")?
                        .clone()
                    else {
                        return Err("TypeError");
                    };
                    let cte_column = named.cte.columns.get(input_position).ok_or("IndexError")?;
                    if !cte_column.binding.is(terminal_ref(&link.terminal)) {
                        return Ok(false);
                    }
                    (physical, field, origin, cte_column.name.clone())
                }
            };
            if !Arc::ptr_eq(&column.source_port, &physical)
                || !Arc::ptr_eq(&column.source_field, &field)
                || !Arc::ptr_eq(&column.origin, &origin)
            {
                return Ok(false);
            }
            for port in [canonical, input_port, export] {
                let (logical, original_type) = (
                    &port.field.evidence.resolved_type,
                    &field.field.evidence.resolved_type,
                );
                if logical.kind != original_type.kind
                    || logical.name != original_type.name
                    || port.field.effective_nullability != field.field.effective_nullability
                {
                    return Ok(false);
                }
            }
            let expressions: Vec<_> = plan
                .expressions
                .iter()
                .filter(|e| Arc::ptr_eq(e.r#ref(), &projection.expression))
                .collect();
            if expressions.len() != 1 || !matches!(expressions[0], E::ProjectSQLReference(_)) {
                return Ok(false);
            }
            let symbol = &column.symbol;
            if symbol.position != position as i64 + 1
                || !symbol.binding.is(&input_port.r#ref)
                || symbol.name != name
                || !identifier_valid(&name, &request.family, false, false)
                || !identifier_valid(&column.label, &request.family, r#final, false)
            {
                return Ok(false);
            }
            symbols.push(Arc::as_ptr(symbol));
            nodes += 1;
            provenance.insert(
                Arc::as_ptr(&export.r#ref),
                ColumnProvenance::Field(physical, field, origin),
            );
        }
        if !r#final {
            let cte = &select.ctes[index];
            if !Arc::ptr_eq(&cte.definition, definition)
                || cte.symbol.position != index as i64
                || !cte.symbol.binding.is(&definition.original.r#ref)
                || cte.symbol.name != format!("p{index}")
                || cte.columns.len() != exports.len()
            {
                return Ok(false);
            }
            if cte.columns.len() != definition.terminals.len() {
                return Err("ValueError");
            }
            for (i, (symbol, terminal)) in cte.columns.iter().zip(&definition.terminals).enumerate()
            {
                if symbol.position != i as i64
                    || !symbol.binding.is(terminal_ref(terminal))
                    || symbol.name != format!("c{i}")
                {
                    return Ok(false);
                }
            }
            symbols.push(Arc::as_ptr(&cte.symbol));
            symbols.extend(cte.columns.iter().map(Arc::as_ptr));
            nodes += 1;
            available.insert(Arc::as_ptr(&definition.original.r#ref), cte);
        }
    }
    let unique: HashSet<*const SQLSymbol> = symbols.iter().copied().collect();
    if unique.len() != symbols.len()
        || i64::try_from(nodes + value_nodes.len() + symbols.len()).unwrap_or(i64::MAX)
            > checked_limits(request)?.nodes
    {
        return Ok(false);
    }
    let seen: HashSet<*const Ref> = expressions_seen
        .iter()
        .map(|e| Arc::as_ptr(e.r#ref()))
        .collect();
    let all: HashSet<*const Ref> = plan
        .expressions
        .iter()
        .map(|e| Arc::as_ptr(e.r#ref()))
        .collect();
    Ok(expressions_seen.len() == plan.expressions.len()
        && seen == all
        && request
            .verification
            .envelope
            .as_ref()
            .is_some_and(|envelope| Arc::ptr_eq(envelope, &plan.fixed_envelope))
        && request.verification.literal_policy == plan.literal_policy)
}

/// py: `_project/project_sql_emission_verification.py:724`
pub fn verify_sql_bytes(
    ast: &Ast,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    rendered: &RenderedSQL,
) -> Check<bool> {
    // Python's `except (..., StopIteration, UnicodeError)`: every raise answers False.
    Ok(_verify_sql_bytes(ast, query, rendered).unwrap_or(false))
}

fn _verify_sql_bytes(
    ast: &Ast,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    rendered: &RenderedSQL,
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::SQLSelect;
    use crate::_project::project_sql_emission_rendering::MysqlNeeds;
    use crate::py::{
        SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned,
        SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    let Q::SQLSelect(select) = query else {
        return Err("AttributeError");
    };
    if rendered.ast != *query {
        return Ok(false);
    }
    let request = &select.request;
    std::str::from_utf8(&rendered.sql).map_err(|_| "UnicodeError")?;
    if i64::try_from(rendered.sql.len()).unwrap_or(i64::MAX) > checked_limits(request)?.sql_bytes {
        return Ok(false);
    }
    let family = request.family.as_str();
    if !left_out::select_columns_alone(select, SQLSelect::written(select))
        || !names::resolve(family == "mysql", &rendered.sql)
    {
        return Ok(false);
    }
    let plan = request.plan().map_err(|_| "ValueError")?;
    let scope = RenderSubject::Scope(plan.scope.clone());
    let mut tokens = Tokens::new(request, rendered);
    // PostgreSQL's `char(n)` column is read as text, without its padding, and MySQL's TIMESTAMP as
    // a DATETIME. Each target gives a label as a text.
    let source_cast = |cast: ReadCast<'_>| {
        Some(match cast {
            // `decimal_open` reads its text.
            ReadCast::Digits(..) => return None,
            // An integer has the type of its column in a result.
            ReadCast::Signed | ReadCast::Checked => return None,
            ReadCast::Time => ["timestamp_open", "timestamp_close", " AS DATETIME(6))"],
            ReadCast::Text => ["char_text_open", "char_text_close", " AS pg_catalog.text)"],
            ReadCast::Label if family == "mysql" => [
                "enum_label_open",
                "enum_label_close",
                " AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin",
            ],
            ReadCast::Label => [
                "enum_label_open",
                "enum_label_close",
                " AS pg_catalog.text)",
            ],
        })
    };
    let select_body =
        |tokens: &mut Tokens<'_>, body: &SQLSelect, owner: &RenderSubject| -> Check<()> {
            let scan = &body.scan;
            let (scan_use, scan_symbol) = match scan {
                Scanned::SQLScan(s) => (&s.r#use, &s.symbol),
                Scanned::SQLNamedUse(s) => (&s.r#use, &s.symbol),
            };
            tokens.take("syntax", "select", owner, Some("SELECT "), false)?;
            if family == "mysql"
                && matches!(owner, RenderSubject::Scope(_))
                && tokens.statement_hint(owner)? != MysqlNeeds::default()
            {
                return Err("ValueError: SQL token");
            }
            for (position, column) in body.columns.iter().enumerate() {
                let (projection, export, label, symbol) = match column {
                    C::SQLColumn(c) => (&c.projection, &c.export, &c.label, &c.symbol),
                    C::SQLLiteralColumn(c) => (&c.projection, &c.export, &c.label, &c.symbol),
                };
                let projection_ref = RenderSubject::from(&projection.r#ref);
                if position > 0 {
                    tokens.take("syntax", "separator", &projection_ref, Some(", "), false)?;
                }
                match column {
                    C::SQLLiteralColumn(c) if c.value.is_some() => {
                        tokens.scalar(ast, family, c.value.as_ref().expect("checked"))?;
                    }
                    _ => {
                        let (input_port, port) = match column {
                            C::SQLLiteralColumn(c) => {
                                let producer = c
                                    .producer
                                    .as_ref()
                                    .ok_or("ValueError: literal terminal link missing")?;
                                (
                                    producer.input_port.project().r#ref.clone(),
                                    crate::_project::project_sql_emission_ast::terminal_ref(
                                        &producer.terminal,
                                    )
                                    .clone(),
                                )
                            }
                            C::SQLColumn(c) => (
                                c.input_port.r#ref.clone(),
                                match scan {
                                    Scanned::SQLScan(_) => c.source_port.r#ref.clone(),
                                    Scanned::SQLNamedUse(_) => {
                                        crate::_project::project_sql_emission_ast::terminal_ref(
                                            &c.producer.terminal,
                                        )
                                        .clone()
                                    }
                                },
                            ),
                        };
                        let cast = match (column, scan) {
                            (C::SQLColumn(c), Scanned::SQLScan(_)) => {
                                let kind = rows::declared_storage(&c.source_field);
                                (kind.as_deref() == Some("pg_enum"))
                                    .then_some(ReadCast::Label)
                                    .or(rows::char_field(&c.source_field))
                            }
                            _ => None,
                        };
                        let opened = match cast {
                            Some(ReadCast::Digits(field, digits)) => {
                                Some((tokens.decimal_open(&projection_ref)?, field, digits))
                            }
                            _ => None,
                        };
                        let cast = cast.and_then(source_cast);
                        if let Some([open, ..]) = cast {
                            tokens.take("syntax", open, &projection_ref, Some("CAST("), false)?;
                        }
                        tokens.take(
                            "identifier",
                            "column_scope",
                            &RenderSubject::from(&input_port),
                            Some(&scan_symbol.name),
                            true,
                        )?;
                        tokens.take("syntax", "qualifier", &projection_ref, Some("."), false)?;
                        tokens.take(
                            "identifier",
                            "column",
                            &RenderSubject::from(&port),
                            Some(&symbol.name),
                            true,
                        )?;
                        if let Some((opened, field, digits)) = opened {
                            let of = rows::decimal_site(&request.sources, field)
                                .ok_or("numeric source")?;
                            let digits = (digits.precision, digits.scale);
                            tokens.decimal_close(&opened, digits, of, &projection_ref)?;
                        }
                        if let Some([_, role, close]) = cast {
                            tokens.take("syntax", role, &projection_ref, Some(close), false)?;
                        }
                    }
                }
                tokens.take("syntax", "alias", &projection_ref, Some(" AS "), false)?;
                tokens.take(
                    "identifier",
                    "label",
                    &RenderSubject::from(&export.r#ref),
                    Some(label),
                    true,
                )?;
            }
            match scan {
                Scanned::SQLScan(scanned) => {
                    let reference = RenderSubject::from(&scanned.source.r#ref);
                    tokens.take("syntax", "from", &reference, Some(" FROM "), false)?;
                    tokens.take(
                        "identifier",
                        "namespace",
                        &reference,
                        Some(&scanned.realization.namespace),
                        true,
                    )?;
                    tokens.take("syntax", "qualifier", &reference, Some("."), false)?;
                    tokens.take(
                        "identifier",
                        "relation",
                        &reference,
                        Some(&scanned.realization.name),
                        true,
                    )?;
                }
                Scanned::SQLNamedUse(named) => {
                    let reference = RenderSubject::from(&named.cte.definition.original.r#ref);
                    tokens.take("syntax", "from", &reference, Some(" FROM "), false)?;
                    tokens.take(
                        "identifier",
                        "cte_reference",
                        &reference,
                        Some(&named.cte.symbol.name),
                        true,
                    )?;
                }
            }
            let use_ref = RenderSubject::from(&scan_use.r#ref);
            tokens.take("syntax", "alias", &use_ref, Some(" AS "), false)?;
            tokens.take(
                "identifier",
                "relation_scope",
                &use_ref,
                Some(&scan_symbol.name),
                true,
            )?;
            Ok(())
        };
    let written = SQLSelect::written(select);
    if !written.ctes.is_empty() {
        tokens.take("syntax", "with", &scope, Some("WITH "), false)?;
        for (i, cte) in written.ctes.iter().enumerate() {
            let reference = RenderSubject::from(&cte.definition.original.r#ref);
            if i > 0 {
                tokens.take("syntax", "cte_separator", &reference, Some(", "), false)?;
            }
            tokens.take(
                "identifier",
                "cte_name",
                &reference,
                Some(&cte.symbol.name),
                true,
            )?;
            // The SELECT of each CTE gives its columns the names that the readers use.
            if cte.columns.len() != cte.body.columns.len()
                || !(cte.columns.iter().zip(&cte.body.columns)).all(|(symbol, column)| match column
                {
                    C::SQLColumn(c) => symbol.name == c.label,
                    C::SQLLiteralColumn(c) => symbol.name == c.label,
                })
            {
                return Ok(false);
            }
            tokens.take("syntax", "cte_body_open", &reference, Some(" AS ("), false)?;
            select_body(&mut tokens, &cte.body, &reference)?;
            tokens.take("syntax", "cte_body_close", &reference, Some(")"), false)?;
        }
        tokens.take(
            "syntax",
            "with_body",
            &RenderSubject::from(&select.definition.original.r#ref),
            Some(" "),
            false,
        )?;
    }
    select_body(&mut tokens, written, &scope)?;
    Ok(tokens.finished() && tokens.ranges_match(rendered))
}

/// py: `_project/project_sql_emission_verification.py:1009`
pub fn verify_requirements(
    ast: &Ast,
    request: &PreparedEmission,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    original: &[OriginalRequirement],
    generated: &[GeneratedRequirement],
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::{SQLSelect, Subject, applicable_premises};
    use crate::_project::project_sql_emission_contract::{Premise, PremiseScope};
    use crate::py::{
        SQLColumnOrSQLLiteralColumn as C, SQLScanOrSQLNamedUse as Scanned,
        SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
    };
    let Q::SQLSelect(select) = query else {
        return Err("AttributeError");
    };
    let plan = request.plan().map_err(|_| "ValueError")?;
    let entries = &request.report.report.entries;
    if original.len() != plan.demands.len() || entries.len() != plan.demands.len() {
        return Ok(false);
    }
    for ((item, entry), demand) in original.iter().zip(entries).zip(&plan.demands) {
        let family = entry.family.value();
        let computed = || -> Check<bool> {
            let at = usize::try_from(entry.subject.position).map_err(|_| "IndexError")?;
            Ok(!matches!(
                plan.expressions.get(at).ok_or("IndexError")?,
                E::ProjectSQLReference(_)
            ))
        };
        let rule = if family == "fixed_literal_transport" || (family == "expression" && computed()?)
        {
            "R04"
        } else if !select.ctes.is_empty() && family == "scope" {
            "R03"
        } else if matches!(family, "source_realization" | "expression" | "scope") {
            "R01"
        } else {
            "R02"
        };
        if !Arc::ptr_eq(&item.entry, entry) || entry.demand != *demand || item.rule != rule {
            return Ok(false);
        }
    }
    // The denominator comes from every actual definition/header/reference/body, not from the
    // supplied requirement list or a construction success tag.
    let statement = |keys: &[&str]| -> Vec<Arc<Premise>> {
        request
            .premises
            .iter()
            .filter(|p| {
                matches!(p.scope, PremiseScope::Statement) && keys.contains(&p.key.as_str())
            })
            .cloned()
            .collect()
    };
    let naming = statement(&["identifier_case"]);
    let mut expected: Vec<(&str, Subject, &str, Vec<Arc<Premise>>)> = Vec::new();
    let written = SQLSelect::written(select);
    for cte in &written.ctes {
        expected.push((
            "cte_definition",
            (&cte.definition.original.r#ref).into(),
            "R03",
            naming.clone(),
        ));
        for column in &cte.columns {
            expected.push((
                "terminal_column",
                Subject::Ref(column.binding.clone()),
                "R03",
                naming.clone(),
            ));
        }
    }
    for body in (written.ctes.iter().map(|cte| &cte.body)).chain([written]) {
        match &body.scan {
            Scanned::SQLScan(scan) => {
                let owner = &scan.realization.owner;
                expected.push((
                    "qualified_scan",
                    Subject::SQLScan(scan.clone()),
                    "R01",
                    applicable_premises(request, owner, None),
                ));
                for field in &scan.realization.fields {
                    expected.push((
                        "source_representation",
                        Subject::Field(field.clone()),
                        "R02",
                        applicable_premises(request, owner, Some(field)),
                    ));
                }
            }
            Scanned::SQLNamedUse(scan) => {
                expected.push((
                    "named_use",
                    (&scan.r#use.r#ref).into(),
                    "R03",
                    naming.clone(),
                ));
                for symbol in &scan.cte.columns {
                    expected.push((
                        "immediate_terminal",
                        Subject::Ref(symbol.binding.clone()),
                        "R03",
                        naming.clone(),
                    ));
                }
            }
        }
        for column in &body.columns {
            match column {
                C::SQLLiteralColumn(column) => {
                    expected.push((
                        "value_projection",
                        (&column.projection.r#ref).into(),
                        "R04",
                        Vec::new(),
                    ));
                    for node in column.value.iter().flat_map(parameters::value_nodes) {
                        let kind = match node {
                            ValueNode::SQLUnary(_) => "unary",
                            ValueNode::SQLAnchor(_) => "type_anchor",
                            ValueNode::SQLParameter(_) => "parameter",
                            _ => "literal",
                        };
                        let mut keys = vec!["operator_environment"];
                        if parameters::tag_of(ast, node.original()) == Some("Text") {
                            keys.push("client_encoding");
                        }
                        if kind == "parameter" {
                            keys.push("parameter_protocol");
                        }
                        expected.push((
                            kind,
                            node.original().r#ref().into(),
                            "R04",
                            statement(&keys),
                        ));
                    }
                }
                C::SQLColumn(column) => expected.push((
                    "field_projection",
                    Subject::Column(column.clone()),
                    "R02",
                    applicable_premises(
                        request,
                        &column.origin.realization.owner,
                        Some(&column.source_field),
                    ),
                )),
            }
        }
        expected.push((
            "read_only_select_bytes",
            Subject::Query(Q::SQLSelect(body.clone())),
            "R23",
            Vec::new(),
        ));
    }
    if !select.ctes.is_empty() {
        expected.push((
            "nonrecursive_with_bytes",
            Subject::Query(query.clone()),
            "R23",
            Vec::new(),
        ));
    }
    Ok(expected.len() == generated.len()
        && generated
            .iter()
            .zip(&expected)
            .all(|(requirement, (kind, subject, rule, premises))| {
                requirement.subject == *subject
                    && requirement.kind == *kind
                    && requirement.rule == *rule
                    && requirement.premises.len() == premises.len()
                    && requirement
                        .premises
                        .iter()
                        .zip(premises)
                        .all(|(a, b)| Arc::ptr_eq(a, b))
                    && requirement.evidence.is_empty()
            }))
}
