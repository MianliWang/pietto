//! Mirror of `pietto.sql.mysql_relations` (`src/pietto/sql/mysql_relations.py`, 1116 lines;
//! Pietto 191f0eed): MySQL rendering for minimal relation SELECT statements.
//!
//! The grouped, window-boundary, GROUP BY key, LIMIT and ORDER BY item checks are the
//! PostgreSQL module's with the MySQL target (`relations::validate_grouped_relation` and
//! siblings), as the two Python modules differ only in the target they name.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ir::ir::model::{
    _field_refs, AggregateCallIR, ExpressionIR, FieldId, FieldRefIR, JoinIR, JoinKindIR,
    NamedWindowDeclarationIR, NamedWindowLocalSpecIR, RelationIR, RelationInputIR,
    RelationInputRoleIR, RelationSourceIR, SourceIR, StaticValue, SymbolId, SymbolNamespace,
    TypeKindIR, WindowOrderItemIR, WindowSpecIR, WindowUseKindIR,
};
use pietto_semantic::_generated_names::generated_name;
use pietto_semantic::semantic::decimal_types::DecimalType;
use pietto_semantic::semantic::model::DeclaredDigits;

use crate::sql::decimals;
use crate::sql::expressions::{_builtin_type_name, _signed_int_literal, totals_float};
use crate::sql::joins::{
    ConditionOf, MYSQL, compared_existence, full_join_key, render_conjunction_sql, render_join_sql,
};
use crate::sql::mysql_ctes::{Ctes, map_fields};
use crate::sql::mysql_expressions::{
    _is_integer_division, canonical_key, has_inexact_float_arithmetic, hold_numbers,
    hold_outer_join, hold_times, holds_outer_join, is_double_key, is_mysql_double,
    mysql_float_fields, mysql_rounded_float_fields, output_sql, render_mysql_aggregate_window_call,
    render_mysql_expression, render_mysql_window_call, render_mysql_window_components, types_times,
    with_reader,
};
use crate::sql::mysql_guards::{has_outer_join, keep_groups};
use crate::sql::mysql_laterals::COPIES;
use crate::sql::mysql_render::{
    MYSQL_ALIAS_MAX_CHARACTERS, MYSQL_IDENTIFIER_MAX_CHARACTERS, mysql_error, quote,
    quote_identifier,
};
use crate::sql::postgres::OUTPUT_LIMIT_BYTES;
use crate::sql::relations::{
    _exists_reads, _qualify_outer_stage, _relation_dependencies, _relation_uses_qualified_fields,
    _validate_exists_targets, Relations, Sources, alias_cte_outputs, casefold, generated,
    has_untyped_result_predicate, hidden_table_read, is_window, order_output_positions,
    qualify_alias_captured_order_fields, relation_expressions, render_group_key, render_limit,
    render_order_item, select_keyword, source_order, unnamed_output_read,
    validate_grouped_relation, validate_window_clause_boundaries,
};
use crate::sql::render::{SqlError, SqlErrorKind, SqlResultOf, dropped, from_py_error, hold};
use crate::sql::window_strategy::{
    NamedWindowLoweringDecision, NamedWindowLoweringStrategy, WindowTargetDialect,
    decide_named_window_lowering, guarded_side, named_use_of,
};

/// py: `sql/mysql_relations.py:81`: MySQL's largest LIMIT, which keeps every row.
pub const _EVERY_ROW: &str = "\nLIMIT 18446744073709551615";

/// native: `KEPT_APART` after a relation's SQL.
const _KEPT_APART: &str = "\nHAVING TRUE";

/// py: `sql/mysql_relations.py:84`: each emulated FULL JOIN repeats the inputs before it in
/// both UNION ALL branches, so the SQL doubles with each one.
pub const _MAX_FULL_JOINS: usize = 8;

/// A relation output: its relation and name.
pub type OutputKey = (Arc<SymbolId>, String);

/// The identity of a relation that a CTE writes, `nullable`, `types_times` and whether its statement
/// has an outer JOIN.
type CteKey = (usize, bool, bool, bool);

/// py: `sql/mysql_relations.py:87`: what one MySQL emission decides once, for each statement
/// it renders.
#[derive(Debug, Default)]
pub struct MySqlEmission {
    /// Each relation output decided so far, or being decided (None), and whether both targets
    /// hold it as a DOUBLE.
    pub proved: HashMap<OutputKey, Option<bool>>,
    /// Each relation rendered as a CTE, with its SQL or refusal and whether it refused;
    /// holding the relation keeps its identity unique.
    pub ctes: HashMap<CteKey, (Arc<RelationIR>, String, bool)>,
    /// The bytes of SQL in `ctes`, which no statement's count holds once it is refused.
    cached: usize,
    /// Whether the CTE being rendered is one of `Ctes::nullable`.
    pub nullable: bool,
    /// native: what MySQL makes of the CTEs.
    pub facts: Ctes,
    /// `joins.ASOF_BESIDE_FULL`, which `mysql_paired.emit_paired` sets for its emission.
    pub asof_beside_full: bool,
}

impl MySqlEmission {
    pub fn new(asof_beside_full: bool) -> Self {
        Self {
            asof_beside_full,
            ..Self::default()
        }
    }
}

/// `except ValueError as error: raise MySqlRenderError(str(error))`.
fn as_mysql(error: SqlError) -> SqlError {
    match error.kind {
        SqlErrorKind::ValueError | SqlErrorKind::IdentifierTooLongError => {
            mysql_error(error.message)
        }
        _ => error,
    }
}

fn expression_name(field: &ExpressionIR) -> &str {
    match field {
        ExpressionIR::FieldRefIR(field) => &field.name,
        ExpressionIR::AnyFieldIR(field) => &field.name,
        _ => unreachable!("a Float field is a field reference"),
    }
}

/// native: MySQL 8.4.12 keeps a DECIMAL that it stores in at most 65 digits and clamps a larger
/// one without an error: the running total of a grouped SUM or AVG in its temporary table, a
/// window SUM, a SUM that a CTE, a derived table or a UNION ALL holds, and an AVG, which has 4
/// more decimal places than its values. Fewer than 2^63 values of at most 46 digits always sum
/// within 65, and an average of values of at most 61 digits stays within it, so the SQL of
/// `relation` and of the relations it reads refuses a sum or grouped average of wider values,
/// another average of values over 61 digits, and either of values that `value_digits` does not
/// count. A bare `Decimal` declares no digits and adds none, so a value that reads one keeps its
/// SQL (T14) unless the rest of it already passes the limit.
pub fn refuse_clamped_sums(
    relation: &Arc<RelationIR>,
    relations: &Relations,
    declared: &DeclaredDigits,
) -> SqlResultOf<()> {
    let mut outputs = HashMap::new();
    let read = _relation_dependencies(relation, relations).map_err(as_mysql)?;
    for item in read.iter().chain([relation]) {
        for expression in source_order(relation_expressions(item)) {
            let (function, arguments, window) = match &expression {
                ExpressionIR::AggregateCallIR(call) => (&call.function, &call.arguments, false),
                ExpressionIR::AggregateWindowCallIR(call) => {
                    (&call.function, &call.arguments, true)
                }
                _ => continue,
            };
            let [argument] = arguments.as_slice() else {
                continue;
            };
            if !matches!(function.as_str(), "sum" | "avg")
                || _builtin_type_name(argument) != Some("Decimal")
            {
                continue;
            }
            // A grouped AVG keeps a running total, as a SUM does.
            let average = function == "avg" && (window || item.group_keys.is_empty());
            let limit = if average { 61 } else { 46 };
            let mut count =
                |value: &ExpressionIR| value_digits(value, declared, relations, &mut outputs);
            let counted = match argument {
                // A window over grouped rows adds up group totals, whose sum is one of rows.
                ExpressionIR::AggregateCallIR(inner)
                    if window && function == "sum" && inner.function == "sum" =>
                {
                    inner.arguments.first().map_or(Err(()), &mut count)
                }
                _ => count(argument),
            };
            let values = match counted {
                Ok((precision, _)) if precision > limit => {
                    format!("values of up to {precision} digits")
                }
                Ok(_) => continue,
                Err(()) => "values whose digits Pietto does not count".to_owned(),
            };
            return Err(mysql_error(if average {
                format!(
                    "MySQL stores a Decimal average in at most 65 digits with 4 more decimal places than its values and clamps a larger one without an error: an AVG in its SQL averages {values}, and only values of at most 61 digits keep every average within 65; no MySQL form of such an average exists yet"
                )
            } else {
                let call = if function == "avg" { "an AVG" } else { "a SUM" };
                format!(
                    "MySQL stores a Decimal sum in at most 65 digits and clamps a larger total without an error: {call} in its SQL adds {values}, and only values of at most 46 digits keep every total within 65; no MySQL form of such a sum exists yet"
                )
            }));
        }
    }
    Ok(())
}

/// Whether the SQL of `relation` has a window that adds up DOUBLE values (`MysqlNeeds::windows`).
pub fn adds_window_doubles(relation: &Arc<RelationIR>, relations: &Relations) -> SqlResultOf<bool> {
    let read = _relation_dependencies(relation, relations).map_err(as_mysql)?;
    Ok(read.iter().chain([relation]).any(|item| {
        source_order(relation_expressions(item)).any(|item| {
            matches!(&item, ExpressionIR::AggregateWindowCallIR(call)
                if matches!(call.function.as_str(), "sum" | "avg"))
                && _builtin_type_name(&item) == Some("Float")
        })
    }))
}

/// MySQL computes a Decimal in nine words of nine digits and with at most 30 decimal places: past
/// either it loses decimal places without an error.
pub fn refuse_inexact_decimals(
    relation: &Arc<RelationIR>,
    relations: &Relations,
) -> SqlResultOf<()> {
    const ROUND: &str = "round an operand first, round(x, n)";
    let read = _relation_dependencies(relation, relations).map_err(as_mysql)?;
    for item in read.iter().chain([relation]) {
        for expression in source_order(relation_expressions(item)) {
            let ExpressionIR::BinaryIR(node) = &expression else {
                continue;
            };
            if !matches!(node.operator.as_str(), "+" | "-" | "*")
                || _builtin_type_name(&expression) != Some("Decimal")
            {
                continue;
            }
            let digits = expression.value_type().digits.0;
            let scale = digits.map_or(0, |digits| digits.scale);
            let operator = &node.operator;
            if scale > 30 {
                return Err(mysql_error(format!(
                    "MySQL holds at most 30 decimal places: this `{operator}` needs {scale}; {ROUND}"
                )));
            }
            let source_column = |value: &ExpressionIR| {
                matches!(value, ExpressionIR::FieldRefIR(read)
                    if (read.field.as_ref().and_then(|field| field.owner.as_ref()))
                        .is_some_and(|owner| !relations.contains_key(owner)))
            };
            let words = decimals::mysql_words(operator, &node.left, &node.right, source_column);
            if let Some(words @ 10..) = words {
                return Err(mysql_error(format!(
                    "MySQL computes Decimals in nine words of nine digits and loses decimal places without an error past them: this `{operator}` needs {words}; {ROUND}"
                )));
            }
        }
    }
    Ok(())
}

/// What `value_digits` finds: (p, s), or Err for a value that it does not count.
type Counted = Result<(i64, i64), ()>;

/// native: an upper bound (p, s) of a Decimal or Int value, at most p - s integer digits at a
/// MySQL scale of at most s: that of `own_digits`, or the type that its SQL gives it and fails
/// past (`guarded_decimal`) where this one is narrower.
fn value_digits(
    expression: &ExpressionIR,
    declared: &DeclaredDigits,
    relations: &Relations,
    outputs: &mut HashMap<OutputKey, Counted>,
) -> Counted {
    let own = own_digits(expression, declared, relations, outputs);
    narrower(decimals::checked(expression), own)
}

fn narrower(typed: Option<DecimalType>, own: Counted) -> Counted {
    match (typed, own) {
        (None, own) => own,
        (Some(typed), Ok(own)) if own.0 < typed.precision => Ok(own),
        (Some(typed), _) => Ok((typed.precision, typed.scale)),
    }
}

/// `value_digits` by MySQL's own typing of each kind: a declared source field's, or the bound of
/// the expression that writes a relation's output (each counted once in `outputs`, Err while it
/// is counted). A bare `Decimal` field counts (0, 0), so the bound of a value that reads one is a
/// lower bound of MySQL's.
fn own_digits(
    expression: &ExpressionIR,
    declared: &DeclaredDigits,
    relations: &Relations,
    outputs: &mut HashMap<OutputKey, Counted>,
) -> Counted {
    let mut count = |item: &ExpressionIR| value_digits(item, declared, relations, outputs);
    match expression {
        ExpressionIR::FieldRefIR(read) => {
            let field = read.field.as_ref().ok_or(())?;
            let owner = field.owner.as_ref().ok_or(())?;
            if let Some(found) = declared.get(&(owner.name.clone(), field.name.clone())) {
                return Ok((found.precision, found.scale));
            }
            let Some(relation) = relations.get(owner) else {
                // A source field that declares no digits, a bare `Decimal`.
                return match _builtin_type_name(expression) {
                    Some("Decimal") => Ok((0, 0)),
                    _ => Err(()),
                };
            };
            let key = (owner.clone(), field.name.clone());
            if let Some(known) = outputs.get(&key) {
                return *known;
            }
            outputs.insert(key.clone(), Err(()));
            let output = (relation.projections.iter())
                .find(|item| item.name.as_deref() == Some(&field.name))
                .ok_or(())?;
            // The column of a computed Decimal is converted to its type.
            let found = narrower(
                decimals::output_type(&output.expression),
                value_digits(&output.expression, declared, relations, outputs),
            );
            outputs.insert(key, found);
            found
        }
        ExpressionIR::LiteralIR(literal) => match literal.value {
            StaticValue::Int(value) => Ok((value.unsigned_abs().to_string().len() as i64, 0)),
            StaticValue::None => Ok((0, 0)),
            _ => Err(()),
        },
        ExpressionIR::UnaryIR(unary) if matches!(unary.operator.as_str(), "+" | "-") => {
            count(&unary.operand)
        }
        // MySQL's DIV gives a BIGINT or fails, whatever its operands.
        ExpressionIR::BinaryIR(_) if _is_integer_division(expression) => Ok((19, 0)),
        ExpressionIR::BinaryIR(binary) => {
            let ((p1, s1), (p2, s2)) = (count(&binary.left)?, count(&binary.right)?);
            let scale = s1.max(s2);
            match binary.operator.as_str() {
                // Relations that each square a value double its digits; a bound far past every
                // limit stands for a larger one.
                "*" => {
                    let sum = |a: i64, b: i64| (a + b).min(1 << 60);
                    let scale = sum(s1, s2);
                    Ok((sum(p1 - s1, p2 - s2) + scale, scale))
                }
                "+" | "-" => Ok(((p1 - s1).max(p2 - s2) + 1 + scale, scale)),
                // A remainder is below its divisor and at most its dividend (T8), so an Int sum,
                // a MySQL DECIMAL(41, 0), can give one of more than 19 digits.
                "%" => Ok(((p1 - s1).min(p2 - s2) + scale, scale)),
                _ => Err(()),
            }
        }
        ExpressionIR::ConditionalIR(branches) => {
            widest([&branches.when_true, &branches.when_false].map(count))
        }
        ExpressionIR::CallIR(call) => match (call.callee.as_str(), call.arguments.as_slice()) {
            ("coalesce", values) => widest(values.iter().map(count)),
            ("abs" | "nullif", [value, ..]) => count(value),
            ("round", [value, places @ ..]) => {
                let places = match places {
                    [] => 0,
                    [places] => _signed_int_literal(places)
                        .and_then(|places| i64::try_from(places).ok())
                        .ok_or(())?,
                    _ => return Err(()),
                };
                // Rounding to fewer places may carry into one more integer digit.
                let (p, s) = count(value)?;
                Ok(if places >= s {
                    (p, s)
                } else {
                    let places = places.max(0);
                    (p - s + 1 + places, places)
                })
            }
            // Every other call of an Int, such as `len` or `year`, is a BIGINT or narrower.
            _ if _builtin_type_name(expression) == Some("Int") => Ok((19, 0)),
            _ => Err(()),
        },
        ExpressionIR::WindowCallIR(call) => {
            match (call.identity.name.as_str(), &call.arguments[..]) {
                // The value, and the default of `lag` or `lead`.
                ("lag" | "lead", [value, rest @ ..]) => {
                    widest([Some(value), rest.get(1)].into_iter().flatten().map(count))
                }
                ("first_value" | "last_value" | "nth_value", [value, ..]) => count(value),
                // A rank or bucket is cast to a BIGINT.
                _ if _builtin_type_name(expression) == Some("Int") => Ok((19, 0)),
                _ => Err(()),
            }
        }
        ExpressionIR::AggregateCallIR(_) | ExpressionIR::AggregateWindowCallIR(_) => {
            let (function, arguments) = match expression {
                ExpressionIR::AggregateCallIR(call) => (&call.function, &call.arguments),
                ExpressionIR::AggregateWindowCallIR(call) => (&call.function, &call.arguments),
                _ => return Err(()),
            };
            // A COUNT is a BIGINT: also `count_distinct(a, b)` and `sum(1 for o in group if t)`.
            if matches!(
                function.as_str(),
                "count" | "count_distinct" | "count_distinct_tuple" | "filtered_count"
            ) {
                return Ok((19, 0));
            }
            let [argument] = arguments.as_slice() else {
                return Err(());
            };
            let (p, s) = count(argument)?;
            match function.as_str() {
                // Fewer than 2^63 rows add at most 19 digits.
                "sum" => Ok((p + 19, s)),
                "min" | "max" => Ok((p, s)),
                // shortcut: AVG's scale at MySQL's default div_precision_increment of 4; a
                // session with a larger one can clamp a sum or an average of such averages, as
                // docs/language.md says, until an exact average replaces AVG.
                "avg" => Ok((p + 4, s + 4)),
                _ => Err(()),
            }
        }
        _ => Err(()),
    }
}

/// MySQL types a CASE, a COALESCE and the value and default of a LAG or LEAD by the most integer
/// digits and the largest scale of their values; a None adds neither.
fn widest(values: impl IntoIterator<Item = Counted>) -> Counted {
    let (mut digits, mut scale) = (0, 0);
    for value in values {
        let (p, s) = value?;
        digits = digits.max(p - s);
        scale = scale.max(s);
    }
    Ok((digits + scale, scale))
}

/// py: `sql/mysql_relations.py:99`: a minimal relation, defining the relations it reads as
/// CTEs. `_derived` is the SQL of the derived table that a FULL JOIN emulation reads in place
/// of the relation's first input.
pub fn render_mysql_relation(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
    _include_dependencies: bool,
    _derived: Option<&str>,
) -> SqlResultOf<String> {
    with_reader(&relation.name, || {
        relation_sql(
            relation,
            sources,
            relations,
            emission,
            _include_dependencies,
            _derived,
        )
    })
}

fn relation_sql(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
    _include_dependencies: bool,
    _derived: Option<&str>,
) -> SqlResultOf<String> {
    // From the whole relation: a QUALIFY outer stage keeps its `any` reads.
    let mut dependencies = Vec::new();
    let mut written = relation.clone();
    if _include_dependencies {
        let found = _relation_dependencies(relation, relations).map_err(as_mysql)?;
        let statement: Vec<_> = found.iter().chain([relation]).collect();
        hold_times(&statement);
        hold_outer_join(false);
        match emission.facts.statement(&statement, sources, relations) {
            Ok(relations) => dependencies = relations,
            Err(facts) => {
                let mut again = MySqlEmission::new(emission.asof_beside_full);
                again.facts = *facts;
                return render_mysql_relation(
                    relation, sources, relations, &mut again, true, _derived,
                );
            }
        }
        hold_outer_join(has_outer_join(&dependencies));
        written = dependencies.pop().unwrap_or(written);
    }
    let relation = &written;
    _validate_exists_targets(relation, sources, relations).map_err(as_mysql)?;
    // A FULL JOIN outer stage reads its derived table's ports in place of the fields that this
    // check already passed in the relation it rewrites.
    if _derived.is_none() {
        for field in mysql_rounded_float_fields(relation_expressions(relation)) {
            if !_is_double_column(
                &field,
                Some(relation),
                sources,
                relations,
                &mut emission.proved,
            ) {
                return Err(mysql_error(format!(
                    "MySQL function round(Float) reads Float field {}, which is not proved a DOUBLE on both targets",
                    expression_name(&field)
                )));
            }
        }
    }
    if relation.qualify.is_some() {
        let sql = _render_mysql_qualify_relation(relation, sources, relations, _derived, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    if !relation.joins.is_empty() && _derived.is_none() {
        _refuse_join_aliases(relation)?;
    }
    let full = relation
        .joins
        .iter()
        .position(|join| join.kind == JoinKindIR::Full);
    if full.is_some() && _derived.is_none() {
        // PostgreSQL's checks of each FULL JOIN, in JOIN order, come before the refusals of
        // the emulation.
        let inputs = _join_inputs(relation, sources, relations, None)?;
        dropped(|| {
            render_join_sql(
                relation,
                &inputs,
                &MYSQL,
                Some(JoinKindIR::Left),
                emission.asof_beside_full,
                false,
            )
        })?;
        if relation
            .joins
            .iter()
            .filter(|join| join.kind == JoinKindIR::Full)
            .count()
            > _MAX_FULL_JOINS
        {
            return Err(mysql_error(format!(
                "MySQL emulates at most {_MAX_FULL_JOINS} FULL JOINs in one relation, as each repeats the inputs before it"
            )));
        }
    }
    if let Some(chain) = emission.facts.chain(relation)
        && full.is_none_or(|full| chain.0 <= full)
    {
        let sql = render_mysql_chain(relation, chain, sources, relations, _derived, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    if let Some(full) = full {
        let full = &relation.joins[full];
        let sql =
            _render_mysql_full_relation(relation, full, sources, relations, _derived, emission)?;
        return _with_dependencies(&sql, relation, &dependencies, sources, relations, emission);
    }
    quote(&relation.name, "relation identifier")?;
    let (input_sql, input_reference) = match _derived {
        None => _relation_input_sql(&relation.source.target, sources, relations)?,
        Some(derived) => (format!("(\n{derived}\n)"), relation.source.name.clone()),
    };
    let (join_lines, mut conjuncts) = if relation.joins.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        render_join_sql(
            relation,
            &_join_inputs(relation, sources, relations, _derived)?,
            &MYSQL,
            None,
            emission.asof_beside_full,
            emission.nullable,
        )?
    };
    if relation.projections.is_empty() {
        return Err(mysql_error("MySQL relation emission requires projections"));
    }
    if has_untyped_result_predicate(relation) {
        return Err(mysql_error(
            "MySQL result predicate requires a known Bool type",
        ));
    }
    if relation.result_predicate.is_some() && relation.group_keys.is_empty() {
        return Err(mysql_error("MySQL result predicate requires GROUP BY"));
    }
    validate_window_clause_boundaries(relation, &MYSQL)?;
    let grouped = !relation.group_keys.is_empty();
    // The keys of a DISTINCT are `mysql_ctes`'s own.
    if grouped && relation.distinct.is_none() {
        validate_grouped_relation(relation, &MYSQL)?;
    }
    let mut relation = read_group_keys(&keep_groups(relation), emission);
    let named_decision = decide_named_window_lowering(&relation, WindowTargetDialect::Mysql)?;
    if let Some(decision) = &named_decision
        && decision.strategy == NamedWindowLoweringStrategy::NotLowerable
    {
        return Err(mysql_error(decision.reason.clone().unwrap_or_default()));
    }
    let mut alias = None;
    if relation.joins.is_empty() {
        // A qualified field already aliases the input with its Pietto name; else a captured
        // key is qualified with the table's own name and FROM is kept. A derived table always
        // takes its alias.
        alias = (_derived.is_some() || _relation_uses_qualified_fields(&relation))
            .then(|| relation.source.name.clone());
        let qualifier = match &alias {
            Some(alias) if !alias.is_empty() => alias.clone(),
            _ => input_reference.clone(),
        };
        relation = qualify_alias_captured_order_fields(&relation, &qualifier, true)?;
    }
    let positions = order_output_positions(&relation, true);
    let mut windows = SharedWindows::new(named_decision.as_deref());
    let projections = relation.projections.iter().map(|projection| {
        Ok(format!(
            "    {}",
            _render_projection(
                &projection.expression,
                projection.name.as_deref(),
                named_decision.as_deref(),
                &mut windows
            )?
        ))
    });
    let projection_sql = projections.collect::<SqlResultOf<Vec<_>>>()?.join(",\n");
    let select = if grouped {
        "SELECT"
    } else {
        select_keyword(&relation)
    };
    let mut lines = vec![select.to_owned(), projection_sql];
    if join_lines.is_empty() {
        lines.push(format!(
            "FROM {}",
            _render_input(&input_sql, alias.as_deref())?
        ));
    } else {
        lines.extend(join_lines);
    }
    if let Some(filter) = &relation.filter {
        let filter = compared_existence(
            &filter.expression,
            emission.nullable,
            ConditionOf::Statement,
        );
        conjuncts.push(render_mysql_expression(&filter)?);
    }
    if !conjuncts.is_empty() {
        lines.push(format!("WHERE {}", render_conjunction_sql(&conjuncts)));
    }
    if grouped {
        let keys = relation
            .group_keys
            .iter()
            .map(|key| {
                let sql = render_group_key(key, &MYSQL)?;
                Ok(format!("    {}", canonical_key(key, sql)))
            })
            .collect::<SqlResultOf<Vec<_>>>()?;
        lines.extend(["GROUP BY".to_owned(), keys.join(",\n")]);
        // A DISTINCT that MySQL must not take from keys of an index (`Ctes::extremes_apart`): it
        // reads the rows to count them. A Float key is no column, which does the same.
        if relation.distinct.is_some() && !relation.group_keys.iter().any(is_mysql_double) {
            lines.extend(["HAVING".to_owned(), "    COUNT(*) > 0".to_owned()]);
        }
    }
    if let Some(predicate) = &relation.result_predicate {
        lines.extend([
            "HAVING".to_owned(),
            format!("    {}", render_mysql_expression(&predicate.expression)?),
        ]);
    }
    let authored = (named_decision.iter())
        .filter(|decision| {
            matches!(
                decision.strategy,
                NamedWindowLoweringStrategy::NativePreserve
                    | NamedWindowLoweringStrategy::NativeReorder
            )
        })
        .flat_map(|decision| &decision.emission_declarations)
        .map(|declaration| Ok(format!("    {}", _render_named_declaration(declaration)?)));
    let declared =
        (windows.declared.iter()).map(|(name, over)| Ok(format!("    `{name}` AS {over}")));
    let declarations = (authored.chain(declared)).collect::<SqlResultOf<Vec<_>>>()?;
    if !declarations.is_empty() {
        lines.extend(["WINDOW".to_owned(), declarations.join(",\n")]);
    }
    if !relation.order_by.is_empty() {
        let items = relation.order_by.iter().enumerate().map(|(index, item)| {
            Ok(format!(
                "    {}",
                render_order_item(item, positions.get(&index).copied(), &MYSQL)?
            ))
        });
        lines.extend([
            "ORDER BY".to_owned(),
            items.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
        ]);
    }
    if let Some(limit) = &relation.limit {
        lines.push(format!("LIMIT {}", render_limit(limit.value, &MYSQL)?));
    }
    _with_dependencies(
        &lines.join("\n"),
        &relation,
        &dependencies,
        sources,
        relations,
        emission,
    )
}

/// native: the relation with each GROUP BY key read by a function where MySQL does not know it.
/// MySQL knows a computed key only as a whole SELECT, window or ORDER BY item, and one with
/// `any(...)` not even there: else it misses the fields that the key reads (errors 1055 and 1054),
/// unless each is a key too. Every row of a group has the same key, so MIN is that key. A Float key
/// is a sum in the GROUP BY (`canonical_key`), which MySQL knows nowhere: ANY_VALUE shows the zero
/// of a row of the group, but a HAVING reads only a selected column so, and has MIN too.
fn read_group_keys(relation: &Arc<RelationIR>, emission: &MySqlEmission) -> Arc<RelationIR> {
    let is_key = |field: &Arc<FieldRefIR>| {
        (relation.group_keys.iter()).any(|key| {
            matches!(key, ExpressionIR::FieldRefIR(known) if known.field == field.field)
                && !is_double_key(key)
        })
    };
    let keys: Vec<&ExpressionIR> = (relation.group_keys.iter())
        .filter(|key| is_double_key(key) || !_field_refs(&[key]).iter().all(is_key))
        .collect();
    let having = (relation.result_predicate.as_ref())
        .map(|item| read_keys(&item.expression, &keys, true))
        .map(|item| {
            if emission.facts.reader(relation, "").misreads(&item) {
                read_keys(&item, &relation.group_keys.iter().collect::<Vec<_>>(), true)
            } else {
                item
            }
        });
    if keys.is_empty()
        && having.as_ref()
            == relation
                .result_predicate
                .as_ref()
                .map(|item| &item.expression)
    {
        return relation.clone();
    }
    let has_any = |key: &ExpressionIR| {
        source_order(vec![key.clone()]).any(|item| matches!(item, ExpressionIR::ExistsIR(_)))
    };
    let item = |expression: &ExpressionIR| {
        if keys.contains(&expression) && !has_any(expression) && !is_double_key(expression) {
            expression.clone()
        } else {
            read_keys(expression, &keys, false)
        }
    };
    let window_keys = |keys: &mut [ExpressionIR], order: &mut [Arc<WindowOrderItemIR>]| {
        keys.iter_mut().for_each(|key| *key = item(key));
        for key in order {
            let read = item(&key.expression);
            Arc::make_mut(key).expression = read;
        }
    };
    let named_keys = |spec: &mut Arc<NamedWindowLocalSpecIR>| {
        let spec = Arc::make_mut(spec);
        window_keys(&mut spec.partition_by, &mut spec.order_by);
    };
    let mut read = (**relation).clone();
    for projection in &mut read.projections {
        // An output that is converted is no longer the whole key.
        let output = &projection.expression;
        let output = match decimals::output_type(output) {
            Some(_) => read_keys(output, &keys, false),
            None => item(output),
        };
        let expression = &mut Arc::make_mut(projection).expression;
        *expression = output;
        let (spec, named) = match expression {
            ExpressionIR::WindowCallIR(call) => {
                let call = Arc::make_mut(call);
                (&mut call.spec, &mut call.named_use)
            }
            ExpressionIR::AggregateWindowCallIR(call) => {
                let call = Arc::make_mut(call);
                (&mut call.spec, &mut call.named_use)
            }
            _ => continue,
        };
        let spec = Arc::make_mut(spec);
        window_keys(&mut spec.partition_by, &mut spec.order_by);
        if let Some(named) = named {
            named_keys(&mut Arc::make_mut(named).local_spec);
        }
    }
    for window in &mut read.named_windows {
        named_keys(&mut Arc::make_mut(window).local_spec);
    }
    if let (Some(predicate), Some(having)) = (&mut read.result_predicate, having) {
        Arc::make_mut(predicate).expression = having;
    }
    for order in &mut read.order_by {
        Arc::make_mut(order).expression = item(&order.expression);
    }
    Arc::new(read)
}

/// An expression over groups with each of `keys` in it read by MIN, or a Float outside a HAVING
/// by ANY_VALUE.
pub fn read_keys(expression: &ExpressionIR, keys: &[&ExpressionIR], having: bool) -> ExpressionIR {
    let is_key = keys.iter().any(|key| match (key, expression) {
        (ExpressionIR::FieldRefIR(key), ExpressionIR::FieldRefIR(field)) => {
            key.field == field.field
        }
        _ => *key == expression,
    });
    if is_key {
        let shown = !having && is_double_key(expression);
        return ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
            span: expression.span().clone(),
            value_type: expression.value_type().clone(),
            function: if shown { "any_value" } else { "group_key" }.to_owned(),
            arguments: vec![expression.clone()],
            order_by: Vec::new(),
        }));
    }
    match expression {
        ExpressionIR::AggregateCallIR(_) => expression.clone(),
        _ => expression.map_expression_fields(|item| read_keys(item, keys, having)),
    }
}

/// py: `sql/mysql_relations.py:305`: define each relation the statement reads as a CTE before
/// its SQL.
pub fn _with_dependencies(
    sql: &str,
    relation: &Arc<RelationIR>,
    dependencies: &[Arc<RelationIR>],
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    if dependencies.is_empty() {
        return Ok(sql.to_owned());
    }
    // A QUALIFY runs its windows in a derived table, so MySQL may merge its CTE into each read
    // and run them once per read, and ties may pick different rows each time. MySQL's largest
    // LIMIT keeps every row and stops the merge, so the CTE is materialized once.
    // Other CTEs need it too (`Ctes::limited`).
    let statement: Vec<_> = dependencies.iter().chain([relation]).cloned().collect();
    let limited = emission.facts.limited(&statement);
    let nullable = emission.facts.nullable(&statement);
    let mut bodies = Vec::new();
    let (mut stored, mut apart) = (Vec::new(), Vec::new());
    for (item, cte) in dependencies
        .iter()
        .zip(alias_cte_outputs(dependencies, relation)?)
    {
        emission.nullable = nullable.contains(&item.symbol);
        // A relation that refuses an output without an alias refuses here.
        let mut sql_text;
        if Arc::ptr_eq(&cte, item) {
            sql_text = _cte_sql(item, sources, relations, emission)?;
        } else {
            dropped(|| _cte_sql(item, sources, relations, emission))?;
            sql_text = render_mysql_relation(&cte, sources, relations, emission, false, None)?;
        }
        let kept_apart = (emission.facts.apart).contains_key(&(item.symbol.clone(), None))
            && !emission.facts.kept.contains(&item.symbol);
        // No HAVING can follow an ORDER BY.
        let limited = limited.contains(&item.symbol) || kept_apart && !item.order_by.is_empty();
        if (item.qualify.is_some() || limited) && item.limit.is_none() {
            sql_text.push_str(_EVERY_ROW);
        } else if kept_apart {
            sql_text.push_str(_KEPT_APART);
        }
        apart.push(kept_apart);
        quote(&item.name, "relation identifier")?;
        stored.push(sql_text.ends_with(_EVERY_ROW) || !emission.facts.merges(&item.symbol));
        bodies.push(sql_text);
    }
    emission.nullable = false;
    if let Some((cte, table)) = hidden_table_read(relation, dependencies, sources, relations, true)
    {
        return Err(mysql_error(format!(
            "Its SQL defines relation {cte} as a CTE, which would hide table {table} read in the same SQL; rename the relation or read the table with its schema"
        )));
    }
    // MySQL may compare CTE names without case: one WITH cannot hold both.
    let mut names: HashMap<String, &str> = HashMap::new();
    for item in dependencies {
        let other = *names.entry(casefold(&item.name)).or_insert(&item.name);
        if other != item.name {
            return Err(mysql_error(format!(
                "Its SQL defines relations {other} and {} as CTEs, whose names MySQL may compare without case; rename one of them",
                item.name
            )));
        }
    }
    // MySQL compares column names without case; a CTE's must be unique.
    for item in dependencies {
        if let Some((first, second)) = _caseless_duplicate_outputs(item) {
            return Err(mysql_error(format!(
                "Its SQL defines relation {} as a CTE with outputs {first} and {second}, whose names MySQL compares without case; rename one of them",
                item.name
            )));
        }
    }
    if let Some(unnamed) = unnamed_output_read(relation, dependencies, true) {
        return Err(mysql_error(unnamed));
    }
    let mut sql = sql.to_owned();
    copy_reads(dependencies, &stored, &apart, &mut bodies, &mut sql)?;
    let rerun = &emission.facts.rerun;
    if let Some(twice) = stored_read_twice(dependencies, &stored, rerun, &bodies, &sql) {
        let mut message = format!(
            "Its SQL reads relation {} more than once, and MySQL keeps that relation in one temporary table for the whole statement: MySQL 8.4.12 loses rows of a second read once that table leaves memory, and 8.4.13 can still fail with error 1146, or lose rows of an INTERSECT or EXCEPT. Pietto reads a copy of the relation for each of two reads, but no third, nor a copy of a relation that picks among tied rows by a limit or a row-order window, which can differ; read the relation once, or emit the statement for PostgreSQL",
            twice.name
        );
        if emission.facts.rerun.contains(&twice.symbol) {
            message.push_str(". Pietto has MySQL keep it because it holds an outer JOIN or a not any(...) filter beside another JOIN, and an outer JOIN or an any(...) reads it: MySQL 8.4.12 and 8.4.13 can return wrong rows where they compute such a relation once per outer row; for further reads, declare the relation again under another name");
        }
        return Err(mysql_error(message));
    }
    let definitions = (dependencies.iter().zip(&bodies))
        .map(|(item, body)| format!("`{}` AS (\n{body}\n)", item.name.replace('`', "``")))
        .collect::<Vec<_>>();
    Ok(format!("WITH {}\n{sql}", definitions.join(",\n")))
}

/// native: where MySQL text reads a CTE: the byte range of each `FROM `name`` or `JOIN `name``
/// name outside a string literal, and whether ` AS ` follows it.
fn relation_reads(text: &str, quoted: &str) -> Vec<(usize, usize, bool)> {
    let (bytes, mut found, mut at) = (text.as_bytes(), Vec::new(), 0);
    while at < bytes.len() {
        let quote = bytes[at];
        if quote != b'\'' && quote != b'`' {
            at += 1;
            continue;
        }
        // A literal or an identifier ends at a quote that is not doubled.
        let mut end = at + 1;
        while end < bytes.len() && !(bytes[end] == quote && bytes.get(end + 1) != Some(&quote)) {
            end += if bytes[end] == quote { 2 } else { 1 };
        }
        let end = (end + 1).min(bytes.len());
        let before = &text[..at];
        if quote == b'`'
            && &text[at..end] == quoted
            && (before.ends_with("FROM ") || before.ends_with("JOIN "))
        {
            found.push((at, end, text[end..].starts_with(" AS ")));
        }
        at = end;
    }
    found
}

/// native: each relation that a statement reads twice while MySQL keeps it in one temporary
/// table with more than one row is written in place of each read (lane marker, round 5: MySQL
/// 8.4.12 loses rows of a second read once that table leaves memory; two copies, which MySQL
/// computes and stores apart, were right there, at most twice the time). A copy's own reads
/// count once for each copy, so the relations that it reads may need copies too. A copy ends
/// in a LIMIT, so that MySQL pushes a reader's condition into it no more than into the shared
/// relation. The definitions stay, read nowhere; each body reads only earlier ones. One that is
/// kept `apart` from a LATERAL table is copied for each of its reads, as MySQL computes it for
/// each read that it merges, and ends as it is. Copies of copies can double at each relation, so
/// each is counted before it is written.
fn copy_reads(
    dependencies: &[Arc<RelationIR>],
    stored: &[bool],
    apart: &[bool],
    bodies: &mut [String],
    sql: &mut String,
) -> SqlResultOf<()> {
    let quoted: Vec<String> = (dependencies.iter())
        .map(|item| format!("`{}`", item.name.replace('`', "``")))
        .collect();
    let (count, mut each, mut copied) = (dependencies.len(), Vec::new(), Vec::new());
    each.resize(count, 0usize);
    copied.resize(count, false);
    // What a copy reads is computed again for each copy: none may pick among tied rows.
    let tied = |i: usize| {
        let (mut seen, mut pending) = (vec![i], vec![i]);
        while let Some(body) = pending.pop() {
            for read in (0..body).filter(|&j| !relation_reads(&bodies[body], &quoted[j]).is_empty())
            {
                if !seen.contains(&read) {
                    seen.push(read);
                    pending.push(read);
                }
            }
        }
        seen.iter().any(|&body| picks_tied_rows(&bodies[body]))
    };
    for i in (0..count).rev() {
        // Reads can double at each relation, so their number stops at the largest one.
        let times = (i + 1..count).fold(relation_reads(sql, &quoted[i]).len(), |times, j| {
            let reads = relation_reads(&bodies[j], &quoted[i]).len();
            times.saturating_add(reads.saturating_mul(each[j]))
        });
        copied[i] = if apart[i] {
            (2..=COPIES).contains(&times)
        } else {
            stored[i] && !one_row(&dependencies[i]) && times == 2 && !tied(i)
        };
        each[i] = if stored[i] && !copied[i] {
            times.min(1)
        } else {
            times
        };
    }
    for i in (0..count).filter(|&i| copied[i]) {
        let mut copy = bodies[i].clone();
        if dependencies[i].limit.is_none() && !apart[i] && !copy.ends_with(_EVERY_ROW) {
            copy.push_str(_EVERY_ROW);
        }
        let write = |text: &mut String| -> SqlResultOf<()> {
            for (start, end, aliased) in relation_reads(text, &quoted[i]).into_iter().rev() {
                hold(copy.len())?;
                let alias = if aliased {
                    String::new()
                } else {
                    format!(" AS {}", quoted[i])
                };
                text.replace_range(start..end, &format!("(\n{copy}\n){alias}"));
            }
            Ok(())
        };
        bodies[i + 1..].iter_mut().try_for_each(&write)?;
        write(sql)?;
    }
    Ok(())
}

/// native: whether MySQL text picks among tied rows outside its literals: an authored LIMIT, a
/// window over the order of tied rows or a frame that counts rows, so that two computations of
/// it can differ.
fn picks_tied_rows(text: &str) -> bool {
    let mut words = String::new();
    let mut quote = None;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '\'' || c == '`' => quote = Some(c),
            None => words.push(c),
        }
    }
    // An authored LIMIT has a line of its own. That of an asof JOIN stands in the JOIN's line and
    // chooses among no tied rows: the shape's `unique` leaves one latest row.
    let limits = (words.match_indices("\nLIMIT "))
        .any(|(at, limit)| !words[at + limit.len()..].starts_with("18446744073709551615"));
    let windows = [
        "ROW_NUMBER(",
        "NTILE(",
        "LAG(",
        "LEAD(",
        "FIRST_VALUE(",
        "LAST_VALUE(",
        "NTH_VALUE(",
        "ROWS ",
    ];
    limits || windows.iter().any(|w| words.contains(w))
}

/// A global aggregate: one row (lane marker, round 4: right throughout).
fn one_row(relation: &RelationIR) -> bool {
    relation.group_keys.is_empty()
        && (relation.projections.iter())
            .any(|item| matches!(item.expression, ExpressionIR::AggregateCallIR(_)))
}

/// native: the first relation that a statement reads more than once by name while MySQL keeps
/// it in one temporary table with more than one row (lane marker, round 4: such reads lose rows
/// once the table leaves memory), once `copy_reads` wrote the copies it can. A read through a
/// CTE that MySQL merges counts once for each read of that CTE; each CTE reads only earlier
/// ones, and one that copies stand for is read nowhere. One of `rerun` comes after the others.
fn stored_read_twice<'a>(
    dependencies: &'a [Arc<RelationIR>],
    stored: &[bool],
    rerun: &HashSet<Arc<SymbolId>>,
    bodies: &[String],
    sql: &str,
) -> Option<&'a Arc<RelationIR>> {
    let reads = |text: &str, name: &str| {
        relation_reads(text, &format!("`{}`", name.replace('`', "``"))).len()
    };
    let mut times = vec![0usize; dependencies.len()];
    let mut readers = vec![(sql, 1usize)];
    for (i, item) in dependencies.iter().enumerate().rev() {
        times[i] = (readers.iter())
            .map(|(text, each)| reads(text, &item.name) * each)
            .sum::<usize>()
            .min(2);
        let each = if stored[i] { times[i].min(1) } else { times[i] };
        readers.push((&bodies[i], each));
    }
    (dependencies.iter().enumerate())
        .filter(|(i, item)| times[*i] > 1 && stored[*i] && !one_row(item))
        .map(|(_, item)| item)
        .min_by_key(|item| rerun.contains(&item.symbol))
}

/// py: `sql/mysql_relations.py:369`: a relation as a CTE, or its refusal, once per emission.
pub fn _cte_sql(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let key = (
        Arc::as_ptr(relation).addr(),
        emission.nullable,
        types_times(),
        holds_outer_join(),
    );
    let (sql, refused) = match emission.ctes.get(&key) {
        Some((_, sql, refused)) => {
            hold(sql.len())?;
            (sql.clone(), *refused)
        }
        None => {
            let (sql, refused) =
                match render_mysql_relation(relation, sources, relations, emission, false, None) {
                    Ok(sql) => (sql, false),
                    Err(error) if error.kind == SqlErrorKind::MySqlRenderError => {
                        (error.message, true)
                    }
                    Err(error) => return Err(error),
                };
            emission.cached += sql.len();
            if emission.cached > OUTPUT_LIMIT_BYTES {
                emission.ctes.clear();
                emission.cached = sql.len();
            }
            emission
                .ctes
                .insert(key, (relation.clone(), sql.clone(), refused));
            (sql, refused)
        }
    };
    if refused {
        return Err(mysql_error(sql));
    }
    Ok(sql)
}

/// py: `sql/mysql_relations.py:398`: whether both targets hold a Float field as a DOUBLE,
/// proving each relation output once (`proved`) on an explicit stack.
pub fn _is_double_column(
    field: &ExpressionIR,
    reader: Option<&RelationIR>,
    sources: &Sources,
    relations: &Relations,
    proved: &mut HashMap<OutputKey, Option<bool>>,
) -> bool {
    let owner = _float_field_owner(field);
    if owner
        .as_ref()
        .is_some_and(|owner| sources.contains_key(owner))
    {
        return true;
    }
    let name = expression_name(field);
    let reads = match owner {
        Some(owner) => Some(vec![(owner, name.to_owned())]),
        None => {
            let target = match field {
                ExpressionIR::FieldRefIR(reference) if reference.qualifier.is_empty() => reader,
                _ => None,
            };
            _double_output_reads(target, name, sources)
        }
    };
    let Some(reads) = reads else {
        return false;
    };
    let mut pending = reads.clone();
    while let Some(current) = pending.last().cloned() {
        if proved.get(&current).copied().flatten().is_some() {
            pending.pop();
            continue;
        }
        let current_reads = _double_output_reads(
            relations.get(&current.0).map(|relation| &**relation),
            &current.1,
            sources,
        );
        let undecided: Vec<OutputKey> = current_reads
            .iter()
            .flatten()
            .filter(|read| !proved.contains_key(*read))
            .cloned()
            .collect();
        if !undecided.is_empty() {
            proved.insert(current, None);
            pending.extend(undecided);
            continue;
        }
        pending.pop();
        // An output still being decided reads itself: it is not proved.
        let value = current_reads.is_some_and(|reads| {
            reads
                .iter()
                .all(|read| proved.get(read).copied().flatten() == Some(true))
        });
        proved.insert(current, Some(value));
    }
    reads
        .iter()
        .all(|read| proved.get(read).copied().flatten() == Some(true))
}

/// py: `sql/mysql_relations.py:457`: the symbol that owns a field, if it has identity.
pub fn _float_field_owner(field: &ExpressionIR) -> Option<Arc<SymbolId>> {
    match field {
        ExpressionIR::AnyFieldIR(field) => Some(field.relation.clone()),
        ExpressionIR::FieldRefIR(field) => {
            field.field.as_ref().and_then(|field| field.owner.clone())
        }
        _ => None,
    }
}

/// py: `sql/mysql_relations.py:465`: the relation outputs that a DOUBLE output reads, each
/// once; None when the output is not a DOUBLE on both targets, whatever its reads.
pub fn _double_output_reads(
    relation: Option<&RelationIR>,
    name: &str,
    sources: &Sources,
) -> Option<Vec<OutputKey>> {
    let output = relation?
        .projections
        .iter()
        .find(|item| item.name.as_deref() == Some(name))
        .map(|item| &item.expression)?;
    if !is_mysql_double(output) || has_inexact_float_arithmetic(output) {
        return None;
    }
    let mut reads: IndexMap<OutputKey, ()> = IndexMap::new();
    for item in mysql_float_fields(output) {
        let owner = _float_field_owner(&item)?;
        if !sources.contains_key(&owner) {
            reads.insert((owner, expression_name(&item).to_owned()), ());
        }
    }
    Some(reads.into_keys().collect())
}

/// py: `sql/mysql_relations.py:495`: the first two output names that differ only in case.
pub fn _caseless_duplicate_outputs(relation: &RelationIR) -> Option<(String, String)> {
    let mut names: HashMap<String, &str> = HashMap::new();
    for projection in &relation.projections {
        let Some(name) = projection.name.as_deref().filter(|name| !name.is_empty()) else {
            continue;
        };
        let other = *names.entry(casefold(name)).or_insert(name);
        if other != name {
            return Some((other.to_owned(), name.to_owned()));
        }
    }
    None
}

/// py: `sql/mysql_relations.py:508`
pub fn _render_mysql_qualify_relation(
    relation: &Arc<RelationIR>,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    if relation.qualify.is_none() {
        return Err(mysql_error("MySQL QUALIFY requires an exact predicate"));
    }
    let names: Vec<&str> = relation
        .projections
        .iter()
        .filter_map(|projection| projection.name.as_deref())
        .collect();
    if names.len() != relation.projections.len() || names.iter().any(|name| name.is_empty()) {
        return Err(mysql_error("MySQL QUALIFY requires named selected outputs"));
    }
    let (table, hidden, predicate, order_by) = _qualify_outer_stage(relation).map_err(as_mysql)?;
    let columns =
        (hidden.iter()).filter_map(|port| Some((port.name.as_deref()?, &port.expression)));
    hold_numbers(&relation.name, columns);
    let mut projections = relation.projections.clone();
    projections.extend(hidden);
    let inner = RelationIR {
        qualify: None,
        projections,
        order_by: Vec::new(),
        limit: None,
        ..(**relation).clone()
    };
    inner.__post_init__().map_err(from_py_error)?;
    // A JOIN's alias refusal comes first, as without QUALIFY.
    if !inner.joins.is_empty() && derived.is_none() {
        _refuse_join_aliases(&inner)?;
    }
    // MySQL compares column names without case; a derived table's must be unique.
    if let Some((first, second)) = _caseless_duplicate_outputs(&inner) {
        return Err(mysql_error(format!(
            "Its QUALIFY derived table has outputs {first} and {second}, whose names MySQL compares without case; rename one of them"
        )));
    }
    // The statement defines the relations both stages read, once, at its top.
    let inner_sql = render_mysql_relation(
        &Arc::new(inner),
        sources,
        relations,
        emission,
        false,
        derived,
    )?;
    let limited = emission.facts.reader(relation, "").limits_qualify();
    let selected = names
        .iter()
        .map(|name| Ok(format!("    {}", quote(name, "select-list alias")?)))
        .collect::<SqlResultOf<Vec<_>>>()?
        .join(",\n");
    let mut lines = vec![
        "SELECT".to_owned(),
        selected,
        "FROM (".to_owned(),
        if limited {
            inner_sql + _EVERY_ROW
        } else {
            inner_sql
        },
        format!(") AS {}", quote(&table, "derived table alias")?),
        "WHERE".to_owned(),
        format!("    {}", render_mysql_expression(&predicate)?),
    ];
    if !order_by.is_empty() {
        let items = order_by
            .iter()
            .map(|item| Ok(format!("    {}", render_order_item(item, None, &MYSQL)?)));
        lines.extend([
            "ORDER BY".to_owned(),
            items.collect::<SqlResultOf<Vec<_>>>()?.join(",\n"),
        ]);
    }
    if let Some(limit) = &relation.limit {
        lines.push(format!("LIMIT {}", render_limit(limit.value, &MYSQL)?));
    }
    Ok(lines.join("\n"))
}

/// py: `sql/mysql_relations.py:582`: alias an input only when qualified field SQL needs its
/// logical name.
pub fn _render_input(input_sql: &str, alias: Option<&str>) -> SqlResultOf<String> {
    match alias {
        None => Ok(input_sql.to_owned()),
        Some(alias) => Ok(format!(
            "{input_sql} AS {}",
            quote(alias, "relation identifier")?
        )),
    }
}

// py: `sql/mysql_relations.py:590` `_relation_uses_qualified_fields` is the PostgreSQL
// module's, line for line.

/// py: `sql/mysql_relations.py:603`: each input's `<table> AS <binding>` SQL, in input order.
pub fn _join_inputs(
    relation: &RelationIR,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
) -> SqlResultOf<Vec<String>> {
    let tables = relation
        .inputs
        .iter()
        .enumerate()
        .map(|(ordinal, item)| match derived {
            Some(derived) if ordinal == 0 => Ok(format!("(\n{derived}\n)")),
            _ => Ok(_relation_input_sql(&item.target, sources, relations)?.0),
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    relation
        .inputs
        .iter()
        .zip(tables)
        .map(|(item, table)| {
            Ok(format!(
                "{table} AS {}",
                quote(&item.binding, "relation identifier")?
            ))
        })
        .collect()
}

/// py: `sql/mysql_relations.py:623`: the aliases of a JOIN statement's inputs and `any` reads.
pub fn _join_aliases(relation: &RelationIR) -> Vec<String> {
    relation
        .inputs
        .iter()
        .map(|item| item.binding.clone())
        .chain(
            _exists_reads(relation)
                .iter()
                .map(|item| item.binding.clone()),
        )
        .collect()
}

/// py: `sql/mysql_relations.py:632`: refuse an alias of a JOIN statement that MySQL may
/// confuse with another (lower_case_table_names compares aliases without case).
pub fn _refuse_join_aliases(relation: &RelationIR) -> SqlResultOf<()> {
    let mut names: HashMap<String, String> = HashMap::new();
    for binding in _join_aliases(relation) {
        let other = names
            .entry(casefold(&binding))
            .or_insert_with(|| binding.clone())
            .clone();
        if other != binding {
            return Err(mysql_error(format!(
                "Its SQL aliases inputs {other} and {binding}, whose names MySQL may compare without case; rename one of them"
            )));
        }
    }
    Ok(())
}

/// py: `sql/mysql_relations.py:653`: emulate the relation's first FULL JOIN, which MySQL lacks:
/// the LEFT JOIN of the inputs through it UNION ALL the RIGHT JOIN rows whose first
/// earlier-input key is NULL, as one derived table the rest of the relation reads.
pub fn _render_mysql_full_relation(
    relation: &Arc<RelationIR>,
    full: &JoinIR,
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let asof_beside_full = emission.asof_beside_full;
    let ordinal = usize::try_from(full.target_input).expect("an input ordinal");
    let prefix = joined_prefix(relation, ordinal)?;
    // Both branches hold every earlier one, so the SQL doubles at each FULL JOIN.
    hold(derived.map_or(0, str::len))?;
    let inputs = _join_inputs(&prefix, sources, relations, derived)?;
    let (left, _) = render_join_sql(
        &prefix,
        &inputs,
        &MYSQL,
        Some(JoinKindIR::Left),
        asof_beside_full,
        false,
    )?;
    let (mut right, _) = render_join_sql(
        &prefix,
        &inputs,
        &MYSQL,
        Some(JoinKindIR::Right),
        asof_beside_full,
        false,
    )?;
    let (key, null_safe) = full_join_key(full).expect("a FULL JOIN has a key");
    // The rows of the second arm that match no earlier row. A `same_value` matches NULL with NULL,
    // so its key does not tell: a column that is 1 in every earlier row does.
    let unmatched = if null_safe {
        let mut used: BTreeSet<String> = _join_aliases(relation)
            .iter()
            .map(|alias| casefold(alias))
            .collect();
        let alias = generated_name(
            std::iter::once("__pietto_left".to_owned())
                .chain((2..).map(|n| format!("__pietto_left{n}"))),
            &mut used,
        )
        .expect("an endless candidate list always has a free name");
        right.insert(
            right.len() - 1,
            format!("CROSS JOIN (SELECT 1 AS `m`) AS `{alias}`"),
        );
        format!("`{alias}`.`m`")
    } else {
        render_mysql_expression(&ExpressionIR::FieldRefIR(key.clone()))?
    };
    let binding = &relation.inputs[ordinal].binding;
    let name = derived_name(relation, relations, derived, "__pietto_full");
    let (outer, ports) = _full_outer_stage(relation, ordinal, &name).map_err(as_mysql)?;
    for field in ports.values() {
        let value_type = &field.value_type;
        if value_type.canonical_kind != TypeKindIR::Builtin || value_type.canonical_name == "Any" {
            return Err(mysql_error(format!(
                "MySQL emulates FULL JOIN {binding} with UNION ALL, which keeps the column types of builtin types other than Any only; {}.{} has type {}",
                field.qualifier[0], field.name, value_type.declared_name
            )));
        }
    }
    let ports = if ports.is_empty() {
        IndexMap::from([(format!("{name}_0"), key)])
    } else {
        ports
    };
    let select = select_ports(&ports)?;
    let mut parts = vec![select.clone()];
    parts.extend(left);
    parts.extend(["UNION ALL".to_owned(), select]);
    parts.extend(right);
    parts.push(format!("WHERE {unmatched} IS NULL"));
    let mut full_sql = parts.join("\n");
    // MySQL pushes a condition of the rest into both branches (`Column::limited`).
    let conditions = (outer.filter.iter().map(|item| &item.expression)).chain(
        outer
            .joins
            .iter()
            .filter_map(|join| join.condition.as_ref()),
    );
    let reader = emission.facts.reader(relation, "");
    if _field_refs(&conditions.collect::<Vec<_>>())
        .iter()
        .any(|field| {
            ports.get(&field.name).is_some_and(|read| {
                let column = reader.column(read, ordinal);
                field.qualifier == [name.as_str()] && !column.limited.is_empty()
            })
        })
    {
        full_sql.push_str(_EVERY_ROW);
    }
    hold_ports(&name, ports);
    render_mysql_relation(
        &Arc::new(outer),
        sources,
        relations,
        emission,
        false,
        Some(&full_sql),
    )
}

/// The first inputs of a relation, through `ordinal`, and the JOINs between them.
fn joined_prefix(relation: &RelationIR, ordinal: usize) -> SqlResultOf<RelationIR> {
    let prefix = RelationIR {
        projections: Vec::new(),
        filter: None,
        group_keys: Vec::new(),
        result_predicate: None,
        named_windows: Vec::new(),
        order_by: Vec::new(),
        limit: None,
        inputs: relation.inputs[..=ordinal].to_vec(),
        joins: relation.joins[..ordinal].to_vec(),
        ..relation.clone()
    };
    prefix.__post_init__().map_err(from_py_error)?;
    Ok(prefix)
}

/// The derived table's name avoids each alias of the statement, without case, and each relation of
/// the file, as the rest of `relation` reads it by a symbol of that name; a later derived table of
/// the same `base` that reads this one reuses it.
fn derived_name(
    relation: &RelationIR,
    relations: &Relations,
    derived: Option<&str>,
    base: &str,
) -> String {
    if derived.is_some() && relation.source.name.starts_with(base) {
        return relation.source.name.clone();
    }
    let mut used: BTreeSet<String> = _join_aliases(relation)
        .iter()
        .chain(relations.keys().map(|symbol| &symbol.name))
        .map(|name| casefold(name))
        .collect();
    generated_name(
        std::iter::once(base.to_owned()).chain((2..).map(|n| format!("{base}{n}"))),
        &mut used,
    )
    .expect("an endless candidate list always has a free name")
}

/// The SELECT of a derived table's ports.
fn select_ports(ports: &IndexMap<String, Arc<FieldRefIR>>) -> SqlResultOf<String> {
    let ports = (ports.iter())
        .map(|(port, field)| {
            Ok(format!(
                "    {} AS {}",
                render_mysql_expression(&ExpressionIR::FieldRefIR(field.clone()))?,
                quote_identifier(port, MYSQL_IDENTIFIER_MAX_CHARACTERS, "identifier")?
            ))
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    Ok(format!("SELECT\n{}", ports.join(",\n")))
}

/// Holds what MySQL compares the ports of the derived table `name` as.
fn hold_ports(name: &str, ports: IndexMap<String, Arc<FieldRefIR>>) {
    let fields: Vec<_> = (ports.into_iter())
        .map(|(port, field)| (port, ExpressionIR::FieldRefIR(field)))
        .collect();
    hold_numbers(name, fields.iter().map(|(port, field)| (&**port, field)));
}

/// native: the inputs before the JOIN at `position`, or before the WHERE, as one derived table
/// that the rest of the relation reads, and that ends in a LIMIT or else in `KEPT_APART`. MySQL
/// would run those before a RIGHT or FULL JOIN once per row of the joined input, or join a LATERAL
/// table among the others, with wrong rows (`Ctes::chain`).
fn render_mysql_chain(
    relation: &Arc<RelationIR>,
    (position, limit): (usize, bool),
    sources: &Sources,
    relations: &Relations,
    derived: Option<&str>,
    emission: &mut MySqlEmission,
) -> SqlResultOf<String> {
    let prefix = joined_prefix(relation, position)?;
    let (from, tests) = render_join_sql(
        &prefix,
        &_join_inputs(&prefix, sources, relations, derived)?,
        &MYSQL,
        None,
        emission.asof_beside_full,
        false,
    )?;
    let name = derived_name(relation, relations, derived, "__pietto_chain");
    let (outer, ports) = _full_outer_stage(relation, position, &name).map_err(as_mysql)?;
    let mut parts = vec![if ports.is_empty() {
        "SELECT 1".to_owned()
    } else {
        select_ports(&ports)?
    }];
    parts.extend(from);
    if !tests.is_empty() {
        parts.push(format!("WHERE {}", render_conjunction_sql(&tests)));
    }
    hold_ports(&name, ports);
    let end = if limit { _EVERY_ROW } else { _KEPT_APART };
    render_mysql_relation(
        &Arc::new(outer),
        sources,
        relations,
        emission,
        false,
        Some(&(parts.join("\n") + end)),
    )
}

/// The ports of a FULL JOIN outer stage (`_full_outer_stage`'s `rewrite` closure state).
struct FullPorts<'a> {
    ordinal: i64,
    name: &'a str,
    symbol: Arc<SymbolId>,
    later: bool,
    ports: IndexMap<Arc<FieldId>, String>,
    fields_by_port: IndexMap<String, Arc<FieldRefIR>>,
}

impl FullPorts<'_> {
    /// `rewrite` of one field reference: a field of an input through the FULL JOIN becomes a
    /// port of the derived table; a field of a later input is renumbered.
    fn field(&mut self, value: &Arc<FieldRefIR>) -> Option<Arc<FieldRefIR>> {
        let field = value.field.as_ref()?;
        let input = field.input?;
        if input > self.ordinal {
            return Some(Arc::new(FieldRefIR {
                field: Some(Arc::new(FieldId {
                    input: Some(input - self.ordinal),
                    ..(**field).clone()
                })),
                ..(**value).clone()
            }));
        }
        let count = self.ports.len();
        let port = self
            .ports
            .entry(field.clone())
            .or_insert_with(|| format!("{}_{count}", self.name))
            .clone();
        self.fields_by_port
            .entry(port.clone())
            .or_insert_with(|| value.clone());
        Some(Arc::new(FieldRefIR {
            span: value.span.clone(),
            value_type: value.value_type.clone(),
            name: port.clone(),
            qualifier: vec![self.name.to_owned()],
            field: Some(Arc::new(FieldId {
                owner: Some(self.symbol.clone()),
                name: port,
                input: self.later.then_some(0),
            })),
        }))
    }

    fn renumber(&self, item: i64) -> i64 {
        if item <= self.ordinal {
            0
        } else {
            item - self.ordinal
        }
    }
}

/// py: `sql/mysql_relations.py:735`: the relation after its FULL JOIN `ordinal`, or from the JOIN
/// that follows the input `ordinal`, over its derived table `name`, and each port's field. Ports
/// number in Python's evaluation order: projections, the JOINs from the FULL JOIN on, then
/// filter, GROUP BY keys, HAVING, named windows and ORDER BY.
pub fn _full_outer_stage(
    relation: &RelationIR,
    ordinal: usize,
    name: &str,
) -> SqlResultOf<(RelationIR, IndexMap<String, Arc<FieldRefIR>>)> {
    let symbol = Arc::new(SymbolId {
        namespace: SymbolNamespace::Relation,
        name: name.to_owned(),
    });
    let later = &relation.inputs[ordinal + 1..];
    let offset = ordinal as i64;
    let mut state = FullPorts {
        ordinal: offset,
        name,
        symbol: symbol.clone(),
        later: !later.is_empty(),
        ports: IndexMap::new(),
        fields_by_port: IndexMap::new(),
    };
    let rest = RelationIR {
        joins: relation.joins[ordinal..].to_vec(),
        ..relation.clone()
    };
    let mut outer = map_fields(&rest, &mut |reference| state.field(reference));
    for join in &mut outer.joins {
        let join = Arc::make_mut(join);
        let mut null_extends: Vec<i64> = Vec::new();
        for item in join.null_extends.iter().map(|item| state.renumber(*item)) {
            if !null_extends.contains(&item) {
                null_extends.push(item);
            }
        }
        for hop in &mut join.hops {
            let hop = Arc::make_mut(hop);
            hop.left_input = state.renumber(hop.left_input);
            hop.right_input -= offset;
        }
        join.ordinal -= offset;
        join.source_input = state.renumber(join.source_input);
        join.target_input -= offset;
        join.null_extends = null_extends;
    }
    outer.source = Arc::new(RelationSourceIR {
        target: symbol.clone(),
        name: name.to_owned(),
        span: relation.source.span.clone(),
    });
    outer.inputs = if later.is_empty() {
        Vec::new()
    } else {
        std::iter::once(Arc::new(RelationInputIR {
            ordinal: 0,
            role: RelationInputRoleIR::From,
            target: symbol,
            binding: name.to_owned(),
            visible: true,
            span: relation.source.span.clone(),
        }))
        .chain(later.iter().map(|item| {
            Arc::new(RelationInputIR {
                ordinal: item.ordinal - offset,
                ..(**item).clone()
            })
        }))
        .collect()
    };
    outer.__post_init__().map_err(from_py_error)?;
    Ok((outer, state.fields_by_port))
}

/// py: `sql/mysql_relations.py:833`: the input's FROM SQL and the name that references it
/// unaliased.
pub fn _relation_input_sql(
    target: &Arc<SymbolId>,
    sources: &Sources,
    relations: &Relations,
) -> SqlResultOf<(String, String)> {
    if let Some(source) = sources.get(target) {
        let parts = _mysql_table_name(source)?;
        let sql = parts
            .iter()
            .map(|part| quote(part, "physical table identifier"))
            .collect::<SqlResultOf<Vec<_>>>()?
            .join(".");
        return Ok((sql, parts.last().cloned().unwrap_or_default()));
    }
    if let Some(upstream) = relations.get(target) {
        return Ok((
            quote(&upstream.name, "relation identifier")?,
            upstream.name.clone(),
        ));
    }
    Err(mysql_error(
        "MySQL relation input does not resolve to SourceIR or RelationIR",
    ))
}

/// py: `sql/mysql_relations.py:858`: the static `<table>` or `<schema>.<table>` name parts.
pub fn _mysql_table_name(source: &SourceIR) -> SqlResultOf<Vec<String>> {
    let connector = &source.connector;
    let table = match connector.arguments.as_slice() {
        [StaticValue::Str(table)] if connector.name == "mysql.table" && !table.is_empty() => table,
        _ => {
            return Err(mysql_error(
                "MySQL relation emission requires mysql.table(Text)",
            ));
        }
    };
    let parts: Vec<String> = table.split('.').map(str::to_owned).collect();
    if parts.len() > 2 || parts.iter().any(String::is_empty) {
        return Err(mysql_error(
            "MySQL table name must be <table> or <schema>.<table>",
        ));
    }
    Ok(parts)
}

/// The windows of one SELECT that values of several calls read by name, each declared once.
pub struct SharedWindows {
    used: BTreeSet<String>,
    declared: Vec<(String, String)>,
}

impl SharedWindows {
    fn new(decision: Option<&NamedWindowLoweringDecision>) -> Self {
        let named = decision.map_or(&[][..], |decision| &decision.emission_declarations);
        Self {
            used: named.iter().map(|item| casefold(&item.name)).collect(),
            declared: Vec::new(),
        }
    }

    /// The OVER clause of a value of several calls: the name of its window. `over_sql` is a native
    /// use of an authored window, whose own name stays.
    fn over(&mut self, spec: &WindowSpecIR, over_sql: Option<String>) -> SqlResultOf<String> {
        let over = match over_sql {
            Some(over) if over.starts_with('`') => return Ok(over),
            Some(over) => over,
            None => format!(
                "({})",
                render_mysql_window_components(
                    &spec.partition_by,
                    &spec.order_by,
                    spec.frame.as_ref()
                )?
                .join(" ")
            ),
        };
        let name = match self.declared.iter().find(|(_, declared)| *declared == over) {
            Some((name, _)) => name.clone(),
            None => {
                let name = generated(
                    std::iter::once("__pietto_window".to_owned())
                        .chain((2..).map(|n| format!("__pietto_window{n}"))),
                    &mut self.used,
                );
                self.declared.push((name.clone(), over));
                name
            }
        };
        Ok(format!("`{name}`"))
    }
}

/// py: `sql/mysql_relations.py:875`
pub fn _render_projection(
    expression: &ExpressionIR,
    name: Option<&str>,
    named_decision: Option<&NamedWindowLoweringDecision>,
    windows: &mut SharedWindows,
) -> SqlResultOf<String> {
    if is_window(expression) && name.is_none() {
        return Err(mysql_error(
            "MySQL window projections require an explicit alias",
        ));
    }
    let mut over_sql = None;
    if named_use_of(expression).is_some() {
        let Some(decision) = named_decision else {
            return Err(mysql_error(
                "named window call requires one relation strategy",
            ));
        };
        if matches!(
            decision.strategy,
            NamedWindowLoweringStrategy::NativePreserve
                | NamedWindowLoweringStrategy::NativeReorder
        ) {
            over_sql = Some(_render_named_over(expression)?);
        }
    }
    let sql = match expression {
        ExpressionIR::WindowCallIR(call) => {
            if guarded_side(&call.identity.name, &call.spec).is_some() {
                over_sql = Some(windows.over(&call.spec, over_sql)?);
            }
            render_mysql_window_call(call, over_sql.as_deref())?
        }
        ExpressionIR::AggregateWindowCallIR(call) => {
            if totals_float(&call.function, &call.arguments)
                || guarded_side(&call.function, &call.spec).is_some()
            {
                over_sql = Some(windows.over(&call.spec, over_sql)?);
            }
            render_mysql_aggregate_window_call(call, over_sql.as_deref())?
        }
        _ => render_mysql_expression(expression)?,
    };
    let sql = output_sql(expression, sql);
    match name {
        None => Ok(sql),
        Some(name) => Ok(format!(
            "{sql} AS {}",
            quote_identifier(name, MYSQL_ALIAS_MAX_CHARACTERS, "select-list alias")?
        )),
    }
}

/// py: `sql/mysql_relations.py:912`
pub fn _render_named_over(expression: &ExpressionIR) -> SqlResultOf<String> {
    let Some(named) = named_use_of(expression) else {
        return Err(mysql_error("native named OVER requires named use evidence"));
    };
    let spec = match expression {
        ExpressionIR::WindowCallIR(call) => &call.spec,
        ExpressionIR::AggregateWindowCallIR(call) => &call.spec,
        _ => unreachable!("only window calls have a named use"),
    };
    let local = &named.local_spec;
    let mut frame = local.frame.as_ref();
    if frame.is_none()
        && let Some(effective) = &spec.frame
        && !effective.frame_is_explicit
    {
        frame = Some(effective);
    }
    let components = render_mysql_window_components(&local.partition_by, &local.order_by, frame)?;
    let reference = quote(&named.reference_spelling, "named window identifier")?;
    if components.is_empty() {
        return Ok(if named.occurrence.kind == WindowUseKindIR::NamedExtended {
            format!("({reference})")
        } else {
            reference
        });
    }
    Ok(format!("({reference} {})", components.join(" ")))
}

/// py: `sql/mysql_relations.py:942`
pub fn _render_named_declaration(declaration: &NamedWindowDeclarationIR) -> SqlResultOf<String> {
    let components = render_mysql_window_components(
        &declaration.local_spec.partition_by,
        &declaration.local_spec.order_by,
        declaration.local_spec.frame.as_ref(),
    )?;
    let mut parts = Vec::new();
    if let Some(base) = &declaration.base {
        parts.push(quote(&base.spelling, "named window identifier")?);
    }
    parts.extend(components);
    let name = quote(&declaration.name, "named window identifier")?;
    Ok(format!("{name} AS ({})", parts.join(" ")))
}

// py: `sql/mysql_relations.py:967`-`1116` `_validate_grouped_relation`,
// `_validate_grouped_order_by`, `_validate_window_clause_boundaries`, `_group_key_fields`,
// `_render_group_key`, `_render_limit` and `_render_order_item` are the PostgreSQL module's
// with the MySQL target: `relations::validate_grouped_relation` and siblings with `MYSQL`.
