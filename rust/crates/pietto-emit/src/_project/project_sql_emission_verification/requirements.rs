//! The row path's requirements and generated denominators.

use super::*;

/// The average of a Decimal fits its type, but for one that is cut to the most digits.
fn mean_evidence(family: &str, averaged: Option<&Realization>) -> &'static [&'static str] {
    let digits = averaged.and_then(|averaged| rows::_decimal_parameters(family, averaged));
    match digits.and_then(fractions::mean_digits) {
        Some((_, true)) => &[rows::TARGET_CHECKED_DECIMAL],
        _ => &[],
    }
}

/// The evidence of a `median` or a `quantile` of a Decimal: `mean_evidence` of its own digits.
fn quantile_evidence(
    ast: &Ast,
    family: &str,
    value: Option<&Realization>,
    column: &grouping::AggregateValueColumn,
) -> &'static [&'static str] {
    let fraction = (column
        .delimiter
        .as_ref()
        .filter(|_| column.function == "quantile"))
    .map(|fraction| rows::realization_of(ast, fraction, family));
    match value.and_then(|value| quantiles::digits(family, value, fraction.as_deref())) {
        Some((_, false)) => &[],
        _ => &[rows::TARGET_CHECKED_DECIMAL],
    }
}

/// py: `_project/project_sql_emission_verification.py:10047`: rebuild both denominators from
/// the actual bodies, nodes and premise domains.
pub fn verify_row_requirements(
    ast: &Ast,
    request: &PreparedEmission,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    original: &[OriginalRequirement],
    generated: &[GeneratedRequirement],
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::{original_rule, query_units};
    let plan = request.plan().map_err(|_| "ValueError")?;
    let entries = &request.report.report.entries;
    let generated_scopes = query_units(query).len() > 1;
    if original.len() != plan.demands.len() || entries.len() != plan.demands.len() {
        return Ok(false);
    }
    for ((item, entry), demand) in original.iter().zip(entries).zip(&plan.demands) {
        let rule = original_rule(ast, &plan, entry, generated_scopes);
        if !Arc::ptr_eq(&item.entry, entry) || entry.demand != *demand || item.rule != rule {
            return Ok(false);
        }
    }
    verify_row_generated_requirements(ast, request, query, generated)
}

/// py: `_project/project_sql_emission_verification.py:10104`
/// Independent actual-unit denominator; does not call the builder.
pub fn verify_row_generated_requirements(
    ast: &Ast,
    request: &PreparedEmission,
    query: &crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery,
    generated: &[GeneratedRequirement],
) -> Check<bool> {
    use crate::_project::project_sql_emission_ast::statement_units;
    let units = statement_units(ast, query);
    let recursive = units
        .iter()
        .any(|u| matches!(u, Unit::Set(s) if s.kind == SetOperationKind::RecursiveUnion));
    let mut expect = Expectations::new(ast, request);
    for unit in &units[..units.len().saturating_sub(1)] {
        let Some(block) = unit.checked_block_ref() else {
            return Ok(false);
        };
        expect.named("cte_definition", (&block).into(), "R03");
        for symbol in unit.cte_columns() {
            expect.named("terminal_column", (&symbol.binding).into(), "R03");
        }
    }
    for unit in units {
        match unit {
            Unit::Join(body) => expect.join(body)?,
            Unit::Set(body) => expect.set(unit, body)?,
            Unit::Values(body) => expect.values(unit, body),
            Unit::Result(body) => expect.result(unit, body)?,
            Unit::Row(body) => expect.body(body)?,
        }
    }
    if units.len() > 1 {
        expect.plain(
            if recursive {
                "recursive_with_bytes"
            } else {
                "nonrecursive_with_bytes"
            },
            Subject::Query(query.clone()),
            "R23",
        );
    }
    let expected = expect.out;
    Ok(expected.len() == generated.len()
        && (generated.iter().zip(&expected)).all(|(actual, expected)| {
            actual.subject == expected.subject
                && actual.kind == expected.kind
                && actual.rule == expected.rule
                && _same(&actual.premises, &expected.premises)
                && actual.evidence == expected.evidence
        }))
}

/// The evidence of a Decimal `sum`: none where its type holds every total.
fn _decimal_evidence(family: &str, value: Option<&Realization>) -> &'static [&'static str] {
    match value.and_then(|value| decimals::total(family, value)) {
        Some((_, false)) => &[],
        _ => &[rows::TARGET_CHECKED_DECIMAL],
    }
}

/// `verify_row_generated_requirements`' `expected` list and its nested expectation walkers.
struct Expectations<'a> {
    ast: &'a Ast,
    request: &'a PreparedEmission,
    family: &'a str,
    naming: Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
    operators: Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
    encoding: Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
    out: Vec<GeneratedRequirement>,
}

type Subject = crate::_project::project_sql_emission_ast::Subject;

impl<'a> Expectations<'a> {
    fn new(ast: &'a Ast, request: &'a PreparedEmission) -> Self {
        use crate::_project::project_sql_emission_contract::PremiseScope;
        let statement = |key: &str| {
            (request.premises.iter())
                .filter(|p| matches!(p.scope, PremiseScope::Statement) && p.key == key)
                .cloned()
                .collect()
        };
        Self {
            ast,
            request,
            family: request.family.as_str(),
            naming: statement("identifier_case"),
            operators: statement("operator_environment"),
            encoding: statement("client_encoding"),
            out: Vec::new(),
        }
    }

    fn push(
        &mut self,
        kind: &str,
        subject: Subject,
        rule: &str,
        premises: Vec<Arc<crate::_project::project_sql_emission_contract::Premise>>,
        evidence: &[&str],
    ) {
        let mut requirement = GeneratedRequirement::new(kind, subject, rule, premises);
        requirement.evidence = evidence.iter().map(|token| (*token).to_owned()).collect();
        self.out.push(requirement);
    }

    fn named(&mut self, kind: &str, subject: Subject, rule: &str) {
        self.push(kind, subject, rule, self.naming.clone(), &[]);
    }

    fn plain(&mut self, kind: &str, subject: Subject, rule: &str) {
        self.push(kind, subject, rule, Vec::new(), &[]);
    }

    fn operated(&mut self, kind: &str, subject: Subject, rule: &str, evidence: &[&str]) {
        self.push(kind, subject, rule, self.operators.clone(), evidence);
    }

    /// `encoding if text else ()`.
    fn encoded(
        &self,
        text: bool,
    ) -> Vec<Arc<crate::_project::project_sql_emission_contract::Premise>> {
        if text {
            self.encoding.clone()
        } else {
            Vec::new()
        }
    }

    /// A scanned source: its qualified scan and each field's representation.
    fn scan(&mut self, subject: Subject, producer: &BoundSource) {
        use crate::_project::project_sql_emission_ast::applicable_premises;
        let premises = applicable_premises(self.request, &producer.owner, None);
        self.push("qualified_scan", subject, "R01", premises, &[]);
        for field in &producer.fields {
            let premises = applicable_premises(self.request, &producer.owner, Some(field));
            self.push(
                "source_representation",
                Subject::Field(field.clone()),
                "R02",
                premises,
                &[],
            );
        }
    }

    /// `node_expectations`: one expectation per rendered node, in rendering order.
    fn node(&mut self, value: &RowValue) -> Check<()> {
        use crate::_project::project_sql_emission_ast::node_premises;
        use crate::_project::project_sql_emission_contract::PremiseScope;
        let (ast, request, family) = (self.ast, self.request, self.family);
        for node in rows::required_value_nodes(value) {
            match &node {
                RowValue::SQLParameterRead(read) => {
                    let premises = node_premises(request, &read.realization, &[], "parameter");
                    self.push(
                        "query_parameter",
                        read.original.r#ref().into(),
                        "R04",
                        premises,
                        &[],
                    );
                }
                RowValue::SQLBlockRead(read) => {
                    ensure(
                        matches!(read.kind.as_str(), "exists" | "scalar" | "in" | "not_in"),
                        "block read kind",
                    )?;
                    let kind = rows::requirement_kind(&node);
                    // Python's ValueError, caught as `artifact_structure`.
                    let operands = rows::checked_block_read_operands(ast, read, family)?;
                    let premises = node_premises(request, &read.realization, &operands, kind);
                    self.push(kind, read.original.r#ref().into(), "R11", premises, &[]);
                    let target = &read.target;
                    if target.source.is_some() {
                        let Producer::Source(producer) = &target.producer else {
                            return Err("AttributeError");
                        };
                        self.scan(Subject::Target(target.clone()), producer);
                    } else if let Producer::Unit(unit) = &target.producer
                        && _inline_body(unit)
                    {
                        self.inline(unit)?;
                    }
                }
                RowValue::SQLCapturedReference(reference) => {
                    let premises = node_premises(request, &reference.realization, &[], "capture");
                    self.push(
                        "capture",
                        reference.original.r#ref().into(),
                        "R11",
                        premises,
                        &[],
                    );
                }
                RowValue::SQLListOperation(list) => {
                    let operands: Vec<_> = (list.operands.iter())
                        .map(|o| rows::realization_of(ast, o, family))
                        .collect();
                    let premises =
                        node_premises(request, &list.realization, &operands, "list_operation");
                    let evidence: &[&str] = if list.operation == "sum" {
                        &[TARGET_CHECKED]
                    } else {
                        &[]
                    };
                    self.push(
                        "list_operation",
                        list.original.r#ref().into(),
                        "R05",
                        premises,
                        evidence,
                    );
                }
                RowValue::SQLStageReference(_) | RowValue::SQLOperation(_) => {
                    let kind = rows::requirement_kind(&node);
                    let (original, realization, operands) = match &node {
                        RowValue::SQLOperation(operation) => (
                            &operation.original,
                            &operation.realization,
                            (operation.operands.iter())
                                .map(|o| rows::realization_of(ast, o, family))
                                .collect(),
                        ),
                        RowValue::SQLStageReference(reference) => {
                            (&reference.original, &reference.realization, Vec::new())
                        }
                        _ => unreachable!("matched above"),
                    };
                    let rule = (rows::REQUIREMENT_RULES.iter())
                        .find(|(k, _)| *k == kind)
                        .map(|(_, rule)| *rule)
                        .ok_or("KeyError")?;
                    let evidence = _failure_evidence(ast, family, &node);
                    let premises = node_premises(request, realization, &operands, kind);
                    self.push(kind, original.r#ref().into(), rule, premises, &evidence);
                }
                RowValue::SQLNull(_) | RowValue::SQLAnchor(_) | RowValue::SQLUnary(_) => {
                    let constant = rows::constant_of(&node).ok_or("constant chain")?;
                    for leaf in parameters::value_nodes(&constant) {
                        let kind = match leaf {
                            ValueNode::SQLUnary(_) => "unary",
                            ValueNode::SQLAnchor(_) => "type_anchor",
                            ValueNode::SQLParameter(_) => "parameter",
                            _ => "literal",
                        };
                        let tag = parameters::tag_of(ast, leaf.original()).unwrap_or_default();
                        let premises =
                            parameters::anchor_premises(&request.premises, kind, tag, |p| {
                                matches!(p.scope, PremiseScope::Statement).then_some(p.key.as_str())
                            });
                        let premises = premises.into_iter().cloned().collect();
                        self.push(kind, leaf.original().r#ref().into(), "R04", premises, &[]);
                    }
                }
            }
        }
        Ok(())
    }

    /// `join_expectations`: what this JOIN occurrence's structure introduces.
    fn join(&mut self, unit: &JoinBody) -> Check<()> {
        use crate::_project::project_sql_emission_ast::node_premises;
        use crate::_project::project_sql_emission_joins::join_rule;
        use pietto_ast::ast_nodes::AuthoredJoinKind;
        let join = &unit.join;
        self.named("join", (&join.r#ref).into(), join_rule(join.kind));
        for item in [&unit.inputs.0, &unit.inputs.1] {
            self.named("join_input", (&item.original.r#ref).into(), "R07");
            match &item.producer {
                Producer::Source(producer) => self.scan(Subject::Input(item.clone()), producer),
                Producer::Unit(producer) if _inline_body(producer) => {
                    self.named("lateral_input", (&item.original.r#ref).into(), "R11");
                    self.inline(producer)?;
                }
                _ => {}
            }
        }
        for item in &unit.equalities {
            self.named(
                "relationship_equality",
                (&item.original.r#ref).into(),
                "R07",
            );
        }
        if let Some(predicate) = &unit.predicate {
            let realization = rows::realization_of(self.ast, predicate, self.family);
            let premises = node_premises(self.request, &realization, &[], "match_condition");
            self.push(
                "match_condition",
                join.on.as_ref().into(),
                "R07",
                premises,
                &[],
            );
            self.node(predicate)?;
        }
        if join.kind == AuthoredJoinKind::Full {
            self.named("full_condition", (&join.r#ref).into(), "R09");
        }
        if unit.membership.is_some() {
            self.named("membership", (&join.r#ref).into(), "R11");
            self.named("correlation", (&join.r#ref).into(), "R11");
            let sentinel = unit.sentinel.as_ref().map_or(Subject::None, Subject::from);
            self.named("sentinel", sentinel, "R11");
            if let Producer::Unit(Unit::Result(_) | Unit::Set(_) | Unit::Values(_)) =
                &unit.inputs.1.producer
            {
                self.named(
                    "complete_right_terminal",
                    (&unit.inputs.1.original.r#ref).into(),
                    "R11",
                );
            }
        }
        for column in &unit.columns {
            self.named("join_output", column.port_ref().into(), "R07");
            let port = match column {
                JoinOutput::Column(column) => Some(column.port.project()),
                JoinOutput::Withheld(column) => match &column.port {
                    PortObject::Join(port) => Some(port),
                    _ => None,
                },
                JoinOutput::Group(column) => match column.port() {
                    PortObject::Join(port) => Some(port),
                    _ => None,
                },
            };
            if !port.ok_or("AttributeError")?.nulling.is_empty() {
                self.named("null_extension", column.port_ref().into(), "R08");
            }
        }
        Ok(())
    }

    /// `body_expectations`: one stage body's own structures and values.
    fn body(
        &mut self,
        body: &Arc<crate::_project::project_sql_emission_ast::RowBody>,
    ) -> Check<()> {
        use crate::_project::project_sql_emission_ast::{RowColumn, Scan, terminal_plan_ref};
        let family = self.family;
        match &body.scan {
            Scan::Source(scan) => self.scan(Subject::Scan(scan.clone()), &scan.realization),
            Scan::Named(scan) => {
                self.named("named_use", (&scan.r#use.r#ref()).into(), "R03");
                let written: HashSet<_> = (scan.body.cte_columns().iter())
                    .map(|symbol| &symbol.binding)
                    .collect();
                for link in &scan.binding.bindings {
                    if written.contains(&terminal_plan_ref(&link.terminal)) {
                        self.named(
                            "immediate_terminal",
                            terminal_ref(&link.terminal).into(),
                            "R03",
                        );
                    }
                }
            }
            Scan::Join(scan) => {
                self.named("join_use", (&scan.tail.r#ref()).into(), "R07");
                for symbol in &scan.body.cte_columns {
                    self.named("join_terminal", (&symbol.binding).into(), "R07");
                }
            }
            Scan::Stage(scan) if _inline_body(&Unit::Row(scan.body.clone())) => {
                self.named("inline_stage_use", (&scan.block.r#ref()).into(), "R11");
            }
            Scan::Stage(scan) => {
                self.named("stage_use", (&scan.block.r#ref()).into(), "R03");
                for symbol in &scan.body.cte_columns {
                    self.named("stage_terminal", (&symbol.binding).into(), "R03");
                }
            }
            Scan::Input(input) => {
                self.named("stage_use", (&body.block.r#ref()).into(), "R03");
                if let Producer::Source(producer) = &input.producer {
                    self.scan(Subject::Input(input.clone()), producer);
                }
            }
            // A stage body scans no result use (`verify_row_query` refuses one).
            Scan::Result(_) => return Err("AttributeError"),
        }
        if let Some(aggregation) = &body.aggregation {
            self.operated(
                "aggregation",
                (&aggregation.aggregation.r#ref).into(),
                "R12",
                &[],
            );
        }
        for column in &body.columns {
            match column {
                RowColumn::Carry(column) => {
                    self.plain("carry_projection", column.export.r#ref().into(), "R05");
                }
                RowColumn::ResultGroup(column) => {
                    self.plain("carry_projection", column.export.r#ref().into(), "R05");
                }
                RowColumn::Collect(column) => {
                    // The lateral, its count and each child's array; a DISTINCT let's ordinal
                    // wrapper; a captured let's own bodies.
                    let (collect, lateral) = (&column.collect, &column.lateral);
                    self.named("collect_lateral", (&collect.r#ref).into(), "R27");
                    self.plain("collect_count", (&collect.export).into(), "R27");
                    for child in &collect.children {
                        self.plain("collect_array", child.into(), "R27");
                    }
                    if let Some(wrapper) = &lateral.wrapper {
                        // The terminal's own ORDER, as for a terminal's ordinal.
                        let Producer::Unit(Unit::Result(terminal)) = &lateral.target.producer
                        else {
                            return Err("AttributeError");
                        };
                        let order = terminal.order.as_ref().ok_or("AttributeError")?;
                        self.plain("collect_ordinal", (&order.order.r#ref()).into(), "R27");
                        self.plain(
                            "read_only_select_bytes",
                            Subject::Symbol(wrapper.clone()),
                            "R23",
                        );
                    }
                    if let Producer::Unit(unit) = &lateral.target.producer
                        && _inline_body(unit)
                    {
                        self.inline(unit)?;
                    }
                    self.plain(
                        "read_only_select_bytes",
                        Subject::Lateral(lateral.clone()),
                        "R23",
                    );
                }
                RowColumn::AggregateKey(column) => {
                    self.operated("group_key", (&column.key.r#ref).into(), "R12", &[]);
                }
                RowColumn::AggregateValue(column) => {
                    // Q1: a SUM(Int) rests on the target's checked bigint narrowing rather than a
                    // static range, a sum, avg, variance or deviation of a Float on a checked
                    // binary64 overflow, a PostgreSQL avg on its checked underflow too, as a
                    // PostgreSQL quantile of a Float does alone, and a sum, mean or quantile of a
                    // Decimal whose type may hold less than its values on a checked Decimal
                    // overflow.
                    let value = (column.argument.as_ref())
                        .map(|argument| rows::realization_of(self.ast, argument, family));
                    let tag = value.as_ref().map(|value| value.tag.as_str());
                    let function = column.function.as_str();
                    let spread = grouping::SPREAD_FUNCTIONS.contains(&function);
                    let summed = matches!(function, "sum" | "filtered_sum");
                    let totalled = matches!(function, "sum" | "avg");
                    let evidence: &[&str] = if family == "postgres"
                        && function == "avg"
                        && tag == Some("Float")
                    {
                        &[
                            grouping::TARGET_CHECKED_BINARY64,
                            rows::TARGET_CHECKED_BINARY64_UNDERFLOW,
                        ]
                    } else if family == "postgres"
                        && grouping::QUANTILE_FUNCTIONS.contains(&function)
                        && tag == Some("Float")
                    {
                        &[rows::TARGET_CHECKED_BINARY64_UNDERFLOW]
                    } else if (totalled || spread) && tag == Some("Float") {
                        &[grouping::TARGET_CHECKED_BINARY64]
                    } else if family == "mysql" && summed && matches!(tag, Some("Int" | "Duration"))
                    {
                        &[TARGET_CHECKED]
                    } else if function == "avg" && tag == Some("Decimal") {
                        mean_evidence(family, value.as_deref())
                    } else if function == "sum" && tag == Some("Decimal") {
                        _decimal_evidence(family, value.as_deref())
                    } else if grouping::QUANTILE_FUNCTIONS.contains(&function)
                        && tag == Some("Decimal")
                    {
                        quantile_evidence(self.ast, family, value.as_deref(), column)
                    } else if family == "postgres" && summed {
                        &[TARGET_CHECKED]
                    } else {
                        &[]
                    };
                    self.operated(
                        "aggregate",
                        (&column.aggregate.r#ref).into(),
                        "R13",
                        evidence,
                    );
                    for value in (column.argument.iter())
                        .chain(&column.delimiter)
                        .chain(&column.extra_arguments)
                        .chain(column.order_by.iter().map(|order| &order.value))
                    {
                        self.node(value)?;
                    }
                }
                RowColumn::AggregateProjection(column) => {
                    self.plain(
                        "result_projection",
                        (&column.projection.r#ref).into(),
                        "R12",
                    );
                }
                RowColumn::Window(column) => {
                    let value = (column.arguments.first())
                        .and_then(|arg| arg.read.as_ref())
                        .and_then(|read| read.realization.as_deref());
                    let operand = value.map(|r| r.tag.as_str());
                    let evidence: &[&str] = match (family, column.function.as_str(), operand) {
                        ("postgres" | "mysql", "sum", Some("Int" | "Duration")) => {
                            &[TARGET_CHECKED]
                        }
                        (_, "sum", Some("Decimal")) => _decimal_evidence(family, value),
                        (_, "avg", Some("Decimal")) => mean_evidence(family, value),
                        ("postgres", "avg", Some("Float")) => &[
                            grouping::TARGET_CHECKED_BINARY64,
                            rows::TARGET_CHECKED_BINARY64_UNDERFLOW,
                        ],
                        (_, "sum" | "avg", Some("Float")) => &[grouping::TARGET_CHECKED_BINARY64],
                        _ => &[],
                    };
                    let policy = || Subject::from(&column.window.policy);
                    self.operated(
                        "window_computation",
                        (&column.window.r#ref).into(),
                        "R14",
                        evidence,
                    );
                    self.plain("window_specification", policy(), "R15");
                    let frame = column.specification.frame.iter();
                    let offset = frame.flat_map(|f| &f.parameters).flatten().next();
                    for parameter in (column.arguments.iter())
                        .filter_map(|a| a.parameter.as_ref())
                        .chain(offset)
                    {
                        let premises = crate::_project::project_sql_emission_ast::node_premises(
                            self.request,
                            &parameter.realization,
                            &[],
                            "parameter",
                        );
                        self.push(
                            "query_parameter",
                            parameter.original.r#ref().into(),
                            "R04",
                            premises,
                            &[],
                        );
                    }
                    // R15-INT-OFFSET-V1, enumerated from the retained policy's own frame rather
                    // than from the candidate's rendered bounds. shortcut: the project path only;
                    // lane compiled adds the CompiledPreparedEmission branch (its records).
                    let plan = self.request.plan().map_err(|_| "ValueError")?;
                    let (frame, offsets) = (windowing::window_policies(&plan)
                        .get(&column.window.r#ref))
                    .map_or(Ok((None, Vec::new())), |policy| {
                        _window_frame_expectation(self.ast, policy)
                    })
                    .unwrap_or((None, Vec::new()));
                    if !offsets.is_empty() {
                        self.plain("window_frame_offset_domain", policy(), "R15");
                        if frame.is_some_and(|frame| frame.0 == "range") {
                            self.operated("window_range_arithmetic", policy(), "R15", &[]);
                        }
                    }
                    for (_, read) in &column.specification.partitions {
                        self.plain(
                            "window_partition_comparison",
                            (&read.terminal).into(),
                            "R14",
                        );
                    }
                    for item in &column.specification.orders {
                        self.plain(
                            "window_order_comparison",
                            (&item.read.terminal).into(),
                            "R14",
                        );
                    }
                }
                RowColumn::WindowProjection(column) => {
                    self.plain(
                        "window_result_projection",
                        (&column.projection.r#ref).into(),
                        "R17",
                    );
                }
                RowColumn::Value(column) => {
                    self.plain("computed_projection", column.export.r#ref().into(), "R05");
                    self.node(&column.value)?;
                }
            }
        }
        if let Some(predicate) = &body.predicate {
            let satisfying = body.block.kind().value() == "satisfying";
            self.operated(
                if satisfying {
                    "satisfying_root"
                } else {
                    "predicate_root"
                },
                (&predicate.original.r#ref()).into(),
                if satisfying { "R12" } else { "R06" },
                &[],
            );
            self.node(&predicate.value)?;
        }
        self.plain(
            "read_only_select_bytes",
            Subject::Unit(Unit::Row(body.clone())),
            "R23",
        );
        Ok(())
    }

    /// `inline_expectations`: an inline let's bodies, innermost first.
    fn inline(&mut self, body: &Unit) -> Check<()> {
        if let Some(inner) = _inline_reads(body) {
            self.inline(&Unit::Row(inner))?;
        }
        match body {
            Unit::Result(result) => self.result(body, result),
            Unit::Row(row) => self.body(row),
            _ => Err("AttributeError"),
        }
    }

    /// `result_expectations`: what one result body's own structures introduce.
    fn result(
        &mut self,
        unit: &Unit,
        body: &crate::_project::project_sql_emission_results::RowResultBody,
    ) -> Check<()> {
        use crate::_project::project_sql_emission_results::text_compared;
        use crate::py::ResultColumnOrResultGroupColumn as R;
        let scanned = &body.scan.body;
        if _inline_body(&Unit::Row(scanned.clone())) {
            // A capturing let's ORDER BY and LIMIT over its inline projection.
            self.named("inline_stage_use", (&scanned.block.r#ref()).into(), "R11");
        } else {
            self.named("stage_use", (&scanned.block.r#ref()).into(), "R03");
        }
        for symbol in &scanned.cte_columns {
            self.named("stage_terminal", (&symbol.binding).into(), "R03");
        }
        if let Some(distinct) = &body.distinct {
            self.plain(
                "distinct_quotient",
                (&distinct.distinct.r#ref()).into(),
                "R18",
            );
            ensure(distinct.fields.len() == body.columns.len(), "ValueError")?;
            for (field, column) in distinct.fields.iter().zip(&body.columns) {
                let premises = self.encoded(text_compared(column));
                self.push(
                    "quotient_field_comparison",
                    (&field.r#ref()).into(),
                    "R18",
                    premises,
                    &[],
                );
            }
        }
        if let Some(order) = &body.order {
            self.plain("relation_ordering", (&order.order.r#ref()).into(), "R19");
            for item in &order.items {
                let realization = item.read.realization();
                let premises = self.encoded(realization.tag == "Text");
                self.push(
                    "order_item",
                    (&item.item.r#ref()).into(),
                    "R19",
                    premises,
                    &[],
                );
                if realization.nullable != BoolOrStr::Bool(false) {
                    self.plain("order_null_posture", (&item.item.r#ref()).into(), "R19");
                }
            }
        }
        if let Some(limit) = &body.limit {
            let subject = (&limit.limit.r#ref()).into();
            match limit.parameter() {
                None => self.plain("static_limit", subject, "R21"),
                Some(read) => {
                    use crate::_project::project_sql_emission_ast::node_premises;
                    let premises = node_premises(self.request, &read.realization, &[], "parameter");
                    self.push("query_parameter", subject, "R04", premises, &[]);
                }
            }
        }
        if !body.r#final && (body.order.is_some() || body.limit.is_some()) {
            let first = body
                .boundaries
                .first()
                .ok_or("IndexError: result boundary")?;
            self.named("inner_result_boundary", (&first.r#ref()).into(), "R21");
        }
        for column in &body.columns {
            let output = match column {
                R::ResultColumn(c) => &c.output,
                R::ResultGroupColumn(c) => &c.output,
            };
            self.named("result_terminal_column", (&output.plan_ref()).into(), "R03");
        }
        if let Some(ordinal) = &body.ordinal {
            self.plain(
                "collect_ordinal",
                (&ordinal.order.order.r#ref()).into(),
                "R27",
            );
        }
        self.plain("read_only_select_bytes", Subject::Unit(unit.clone()), "R23");
        Ok(())
    }

    /// `set_expectations`: what one SET unit's own structures introduce.
    fn set(
        &mut self,
        unit: &Unit,
        body: &crate::_project::project_sql_emission_sets::SetBody,
    ) -> Check<()> {
        self.named("set_operation", (&body.body.r#ref).into(), "R22");
        for operand in &body.operands {
            self.named("set_operand", (&operand.operand.r#ref).into(), "R22");
            if operand.source.is_some() {
                let Producer::Source(producer) = &operand.producer else {
                    return Err("AttributeError");
                };
                self.scan(Subject::Source(producer.clone()), producer);
            }
        }
        for column in &body.columns {
            let premises = self.encoded(column.realization.tag == "Text");
            self.push(
                "set_column",
                (&column.source.r#ref).into(),
                "R22",
                premises,
                &[],
            );
        }
        if body.body.requires_equivalence {
            self.plain("set_row_equivalence", (&body.body.r#ref).into(), "R22");
        }
        self.plain("read_only_select_bytes", Subject::Unit(unit.clone()), "R23");
        Ok(())
    }

    /// `values_expectations`: what one VALUES unit's own structures introduce.
    fn values(
        &mut self,
        unit: &Unit,
        body: &crate::_project::project_sql_emission_values::ValuesBody,
    ) {
        if body.function.is_some() {
            self.named("table_function", (&body.body.r#ref).into(), "R04");
            for column in &body.columns {
                self.plain("values_column", (&column.source.r#ref).into(), "R02");
            }
        } else {
            self.named("values_rows", (&body.body.r#ref).into(), "R04");
            for column in &body.columns {
                let premises = self.encoded(column.realization.tag == "Text");
                self.push(
                    "values_column",
                    (&column.source.r#ref).into(),
                    "R02",
                    premises,
                    &[],
                );
            }
        }
        self.plain("read_only_select_bytes", Subject::Unit(unit.clone()), "R23");
    }
}
