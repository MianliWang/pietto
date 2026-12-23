//! Mirror of `pietto._project.project_sql_emission_joins` (`src/pietto/_project/project_sql_emission_joins.py`, 725 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, AuthoredJoinKind, LiteralValue, Span};
use pietto_plan::_project::project_sql_plan::{
    _nested_port, ProjectSQLDefinition, ProjectSQLPlan, ProjectSQLPlanRef as Ref, entry_owner,
};
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
use pietto_plan::_project::project_sql_plan_expressions::ProjectSQLExpression;
use pietto_plan::_project::project_sql_plan_joins::{
    ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPort, ProjectSQLJoinPortKind,
    ProjectSQLJoinRows, ProjectSQLJoinTail,
};

use pietto_plan::_project::project_sql_plan_joins::ProjectSQLRelationshipMatch;

use crate::_project::project_sql_emission_aggregation as grouping;
use crate::_project::project_sql_emission_ast::{OrCompiled, Producer, SQLSymbol};
use crate::_project::project_sql_emission_results as resulting;
use crate::_project::project_sql_emission_rows::{
    self as rows, PlanRef, Realization, RowValue, StageColumn,
};
use crate::_project::project_sql_emission_sets as setting;
use crate::_project::project_sql_emission_suggestions::{MYSQL_CONDITIONAL_SUM, named_way};
use crate::_project::project_sql_emission_unnest as unnesting;
use crate::_project::project_sql_emission_windows as windowing;
use crate::py::BoolOrStr;
use pietto_plan::_project::project_sql_plan::CompiledSQLPort;
use pietto_project_base::_project::project_compiled_schema::{Address, SchemaError, Value};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::{
    _Compiled, _CompiledRecords, SINGLE_FILE,
};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

/// py: `_project/project_sql_emission_joins.py:28`
#[allow(non_snake_case)] // the Python dict, as its lookup
pub fn NATIVE_KINDS(kind: AuthoredJoinKind) -> Option<&'static str> {
    match kind {
        AuthoredJoinKind::Cross => Some("CROSS JOIN"),
        AuthoredJoinKind::Inner => Some("INNER JOIN"),
        AuthoredJoinKind::Left => Some("LEFT JOIN"),
        AuthoredJoinKind::Right => Some("RIGHT JOIN"),
        AuthoredJoinKind::Full => Some("FULL JOIN"),
        AuthoredJoinKind::Semi | AuthoredJoinKind::Anti => None,
    }
}

/// py: `_project/project_sql_emission_joins.py:35`
#[allow(non_snake_case)] // the Python dict, as its lookup
pub fn MEMBERSHIP(kind: AuthoredJoinKind) -> Option<&'static str> {
    match kind {
        AuthoredJoinKind::Semi => Some("exists"),
        AuthoredJoinKind::Anti => Some("not_exists"),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_joins.py:39` (every authored kind has its rows)
#[allow(non_snake_case)] // the Python dict, as its lookup
pub fn EXPECTED_ROWS(kind: AuthoredJoinKind) -> ProjectSQLJoinRows {
    match kind {
        AuthoredJoinKind::Inner => ProjectSQLJoinRows::MatchedPairs,
        AuthoredJoinKind::Left => ProjectSQLJoinRows::LeftPreserved,
        AuthoredJoinKind::Cross => ProjectSQLJoinRows::CartesianPairs,
        AuthoredJoinKind::Right => ProjectSQLJoinRows::RightPreserved,
        AuthoredJoinKind::Full => ProjectSQLJoinRows::BothPreserved,
        AuthoredJoinKind::Semi => ProjectSQLJoinRows::LeftExists,
        AuthoredJoinKind::Anti => ProjectSQLJoinRows::LeftNotExists,
    }
}

/// py: `_project/project_sql_emission_joins.py:50`
pub const FULL_STORAGE: &[&str] = &["pg_int2", "pg_int4", "pg_int8"];

/// py: `_project/project_sql_emission_joins.py:51`
pub use crate::_project::project_sql_emission_sets::NULLABILITY;

/// py: `_project/project_sql_emission_joins.py:56`
pub const SENTINEL: &str = "1";

/// py: `_project/project_sql_emission_joins.py:60`
pub struct JoinInput {
    pub original: OrCompiled<ProjectSQLJoinInput, CompiledJoinPart>,
    pub ordinal: i64,
    /// The bound scope use (None for a predecessor JOIN's input).
    pub r#use: Option<Arc<crate::_project::project_sql_emission_scopes::ScopeUse>>,
    pub producer: Producer,
    pub symbol: Arc<SQLSymbol>,
    pub columns: Vec<crate::py::StageColumnOrNestedRead>,
    pub ports: Vec<PlanRef>,
    /// The plan source definition this input scans, when it reaches one.
    pub source: Option<PlanRef>,
}
impl PartialEq for JoinInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for JoinInput {}
impl std::hash::Hash for JoinInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_joins.py:75`
pub struct JoinEquality {
    pub original: OrCompiled<ProjectSQLRelationshipMatch, CompiledJoinPart>,
    pub left: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
    pub right: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
    pub left_port: PlanRef,
    pub right_port: PlanRef,
    pub left_scope: Option<Arc<SQLSymbol>>,
    pub right_scope: Option<Arc<SQLSymbol>>,
}
impl PartialEq for JoinEquality {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for JoinEquality {}
impl std::hash::Hash for JoinEquality {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_joins.py:88`
pub struct JoinColumn {
    pub position: i64,
    pub port: OrCompiled<ProjectSQLJoinPort, CompiledSQLPort>,
    pub r#match: OrCompiled<ProjectSQLJoinPort, CompiledSQLPort>,
    pub label: String,
    pub symbol: Arc<SQLSymbol>,
    pub column: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
    pub scope: Option<Arc<SQLSymbol>>,
    pub read: std::sync::Arc<crate::_project::project_sql_emission_rows::StageColumn>,
}
impl PartialEq for JoinColumn {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for JoinColumn {}
impl std::hash::Hash for JoinColumn {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_joins.py:102`
pub struct JoinBody {
    pub join: OrCompiled<ProjectSQLJoin, CompiledJoinSubject>,
    pub index: i64,
    pub inputs: (
        std::sync::Arc<crate::_project::project_sql_emission_joins::JoinInput>,
        std::sync::Arc<crate::_project::project_sql_emission_joins::JoinInput>,
    ),
    pub equalities: Vec<std::sync::Arc<crate::_project::project_sql_emission_joins::JoinEquality>>,
    pub predicate: Option<RowValue>,
    pub columns: Vec<JoinOutput>,
    pub symbol: Arc<SQLSymbol>,
    pub cte_columns: Vec<Arc<SQLSymbol>>,
    pub membership: Option<&'static str>,
    pub sentinel: Option<PlanRef>,
}

impl JoinBody {
    /// In a conjunction of ordinary cross-input equalities the key from
    /// the earlier input can be NULL in the RIGHT arm only on an orphan.
    /// Use the resolved scope, even when the author wrote the keys in reverse.
    /// The port that reads the key comes with it.
    pub(super) fn mysql_full_left_key(&self) -> Option<(&PlanRef, &StageColumn)> {
        let (a, b) = if let Some(pair) = self.equalities.first() {
            (
                (pair.left_scope.as_ref()?, (&pair.left_port, &*pair.left)),
                (pair.right_scope.as_ref()?, (&pair.right_port, &*pair.right)),
            )
        } else {
            let mut node = self.predicate.as_ref()?;
            loop {
                let RowValue::SQLOperation(op) = node else {
                    return None;
                };
                if op.kind == "logical" {
                    node = op.operands.first()?;
                    continue;
                }
                let [
                    RowValue::SQLStageReference(x),
                    RowValue::SQLStageReference(y),
                ] = op.operands.as_slice()
                else {
                    return None;
                };
                break (
                    (x.scope.as_ref()?, (&x.port, &*x.column)),
                    (y.scope.as_ref()?, (&y.port, &*y.column)),
                );
            }
        };
        let (left, right) = &self.inputs;
        if Arc::ptr_eq(a.0, &left.symbol) && Arc::ptr_eq(b.0, &right.symbol) {
            Some(a.1)
        } else if Arc::ptr_eq(b.0, &left.symbol) && Arc::ptr_eq(a.0, &right.symbol) {
            Some(b.1)
        } else {
            None
        }
    }

    /// `unit.join.kind` on either path.
    pub fn kind(&self) -> AuthoredJoinKind {
        match &self.join {
            OrCompiled::Project(join) => join.kind,
            OrCompiled::Compiled(join) => join.kind,
        }
    }
    /// `unit.join.on` on either path.
    pub fn on(&self) -> Option<PlanRef> {
        match &self.join {
            OrCompiled::Project(join) => join.on.clone().map(PlanRef::from),
            OrCompiled::Compiled(join) => join.on.clone().map(PlanRef::from),
        }
    }
}

/// One published output of a JOIN unit (`JoinBody.columns`): a carried port, a withheld nested
/// port (no SELECT item), or a nested group carried whole.
#[derive(Debug, Clone)]
pub enum JoinOutput {
    Column(Arc<JoinColumn>),
    Withheld(Arc<unnesting::WithheldPort>),
    Group(Arc<resulting::ResultGroupColumn>),
}

impl JoinOutput {
    /// `column.port.ref`.
    pub fn port_ref(&self) -> &Arc<Ref> {
        match self {
            Self::Column(c) => &c.port.r#ref,
            Self::Withheld(c) => c.port.r#ref(),
            Self::Group(c) => c.port().r#ref(),
        }
    }
    /// `column.port.ref` on either path.
    pub fn port_plan_ref(&self) -> PlanRef {
        match self {
            Self::Column(c) => c.port.r#ref(),
            Self::Withheld(c) => c.port.plan_ref(),
            Self::Group(c) => c.port().plan_ref(),
        }
    }
}

name_debug!(JoinInput, JoinEquality, JoinColumn, JoinBody);
impl PartialEq for JoinBody {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for JoinBody {}
impl std::hash::Hash for JoinBody {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_joins.py:117`
/// Ordered JOIN occurrences per definition, exactly as the plan retained them.
pub fn joined_definitions(plan: &ProjectSQLPlan) -> IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLJoin>>> {
    let mut result = grouping::_grouped(&plan.joins, |join| &join.definition);
    for items in result.values_mut() {
        items.sort_by_key(|join| join.position);
        if items
            .iter()
            .enumerate()
            .any(|(i, join)| join.position != i as i64)
        {
            return IndexMap::new();
        }
    }
    result
}

/// py: `_project/project_sql_emission_joins.py:131`
#[allow(non_snake_case)] // the Python set, as its membership test
pub fn SITED(expression: &ProjectSQLExpression) -> bool {
    matches!(
        expression,
        E::ProjectSQLBetween(_)
            | E::ProjectSQLConditional(_)
            | E::ProjectSQLMembership(_)
            | E::ProjectSQLCast(_)
            | E::ProjectSQLScalarCall(_)
    )
}

/// py: `_project/project_sql_emission_joins.py:140`
/// A JOIN elsewhere in the statement does not restrict expressions in an
/// independent body or in aggregate arguments. Direct joined sites stay narrower.
pub fn sited_admitted(expression: &ProjectSQLExpression, family: &str) -> bool {
    use pietto_plan::_project::project_sql_plan_expressions::{
        ProjectSQLExpressionRole as Role, ProjectSQLSite as Site,
    };
    let site = expression.site();
    if let Site::ProjectSQLJoinedSite(site) = &site {
        return SITED(expression) && site.role == Role::Select;
    }
    if !rows::extended_expressions(family) {
        return false;
    }
    matches!(expression, E::ProjectSQLAggregateArgumentCall(_))
        || (SITED(expression)
            && match &site {
                Site::ProjectSQLExpressionSite(_) => true,
                Site::ProjectSQLAggregateSite(site) => {
                    matches!(site.role, Role::Select | Role::Satisfying)
                }
                _ => false,
            })
}

/// py: `_project/project_sql_emission_joins.py:172`
/// Whether these record values, through operation operands, hold an operation of one of
/// `roles` whose operator is not `spared`.
pub fn _holds(
    records: &_CompiledRecords,
    values: &[Value],
    roles: &[&str],
    spared: &[(&str, &str)],
) -> _Compiled<bool> {
    let python = |class| SchemaError::Python(class);
    let mut pending: Vec<&Value> = values.iter().collect();
    let mut seen: HashSet<&Address> = HashSet::new();
    while let Some(value) = pending.pop() {
        match value {
            Value::Tuple(items) => pending.extend(items),
            Value::Address(address) if address.kind == "operation" && seen.insert(address) => {
                let record = records.get(address).ok_or(python("KeyError"))?;
                let operator = record.get("operator")?;
                // `operator[0] in roles and operator not in spared`: a str operator's first
                // character is its role (never a SITED one) and it equals no spared pair.
                let (role, is_spared) = match operator {
                    Value::Tuple(parts) => {
                        let role = match parts.first().ok_or(python("IndexError"))? {
                            Value::Str(role) => Some(role.clone()),
                            _ => None,
                        };
                        let is_spared = spared.iter().any(|(r, n)| {
                            matches!(parts.as_slice(), [Value::Str(a), Value::Str(b)] if a == r && b == n)
                        });
                        (role, is_spared)
                    }
                    Value::Str(text) => {
                        let first = text.chars().next().ok_or(python("IndexError"))?;
                        (Some(first.to_string()), false)
                    }
                    _ => return Err(python("TypeError")),
                };
                if role.is_some_and(|role| roles.contains(&role.as_str())) && !is_spared {
                    return Ok(true);
                }
                // `pending.extend(operands)`: a str adds characters, which hold nothing.
                match record.get("operands")? {
                    Value::Tuple(items) => pending.extend(items),
                    Value::Str(_) => {}
                    _ => return Err(python("TypeError")),
                }
            }
            _ => {}
        }
    }
    Ok(false)
}

/// py: `_project/project_sql_emission_joins.py:190`
/// The compiled operator roles of SITED.
pub const SITED_ROLES: &[&str] = &[
    "between",
    "conditional",
    "membership",
    "cast",
    "scalar_call",
];

/// `{records[a].get("owner") for a in executable if a.kind == "join"}`.
fn joined_owners<'a>(
    records: &'a _CompiledRecords,
    executable: &HashSet<Address>,
) -> _Compiled<Vec<&'a Value>> {
    let mut owners: Vec<&Value> = Vec::new();
    for address in executable.iter().filter(|a| a.kind == "join") {
        let record = records
            .get(address)
            .ok_or(SchemaError::Python("KeyError"))?;
        let owner = record.get("owner")?;
        if !owners.contains(&owner) {
            owners.push(owner);
        }
    }
    Ok(owners)
}

/// py: `_project/project_sql_emission_joins.py:193`
/// `sited_admitted` at the sites it refuses in either family, for compiled records of a
/// statement with a JOIN (see the Python docstring).
/// shortcut: `executable` iterates in hash order, not Python's set order; only which of two
/// raising records raises first can differ.
pub fn compiled_joined_sited(
    records: &_CompiledRecords,
    executable: &HashSet<Address>,
) -> _Compiled<bool> {
    let joined = joined_owners(records, executable)?;
    if joined.is_empty() {
        return Ok(false);
    }
    for address in executable {
        let record = records
            .get(address)
            .ok_or(SchemaError::Python("KeyError"))?;
        if address.kind == "join" {
            if _holds(
                records,
                &record.values,
                SITED_ROLES,
                &[("scalar_call", "same_value")],
            )? {
                return Ok(true);
            }
        } else if address.kind == "row" {
            let stage = record.get("stage")?;
            let qualify = matches!(stage, Value::Str(s) if s == "qualify");
            let owned = || -> _Compiled<bool> {
                Ok(joined.contains(&record.get("owner")?)
                    && matches!(stage, Value::Str(s) if s == "let" || s == "where"))
            };
            if (qualify || owned()?) && _holds(records, &record.values, SITED_ROLES, &[])? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether a statement with a JOIN refuses `expression` where it stands: a call, list, chain,
/// conditional or cast that `sited_admitted` does not admit there (`admitted_join_shape`).
pub fn joined_expression_refused(
    expression: &ProjectSQLExpression,
    family: &str,
    nullsafe: &HashSet<Arc<Ref>>,
) -> bool {
    !matches!(
        expression,
        E::ProjectSQLLiteral(_)
            | E::ProjectSQLBoundLiteral(_)
            | E::ProjectSQLParameterRead(_)
            | E::ProjectSQLReference(_)
            | E::ProjectSQLJoinedReference(_)
            | E::ProjectSQLMatchReference(_)
            | E::ProjectSQLUnary(_)
            | E::ProjectSQLBinary(_)
            | E::ProjectSQLComparison(_)
            | E::ProjectSQLIsNull(_)
            | E::ProjectSQLRelationExists(_)
            | E::ProjectSQLAny(_)
            | E::ProjectSQLAnyReference(_)
            | E::ProjectSQLRelationScalar(_)
            | E::ProjectSQLRelationMembership(_)
            | E::ProjectSQLCapturedField(_)
            | E::ProjectSQLListOperation(_)
            | E::ProjectSQLElementReference(_)
            | E::ProjectSQLResultReference(_)
            | E::ProjectSQLWindowReference(_)
    ) && !sited_admitted(expression, family)
        && !nullsafe.contains(expression.r#ref())
}

/// The word of an expression the emitter refuses, by the clause it stands in.
pub fn site_word(expression: &ProjectSQLExpression) -> &'static str {
    use pietto_plan::_project::project_sql_plan_expressions::{
        ProjectSQLExpressionRole as Role, ProjectSQLSite as Site,
    };
    let site = expression.site();
    let joined = matches!(site, Site::ProjectSQLJoinedSite(_));
    match site.role() {
        Role::Match => "join_on_expression_not_admitted",
        Role::Where if joined => "join_where_predicate_not_admitted",
        Role::Where => "where_predicate_not_admitted",
        Role::Let if joined => "joined_let_expression_not_admitted",
        Role::Let => "let_expression_not_admitted",
        Role::Select => "select_expression_not_admitted",
        Role::AggregateArgument => "aggregate_argument_not_admitted",
        Role::Satisfying => "group_test_not_admitted",
        Role::Qualify => "qualify_predicate_not_admitted",
    }
}

/// The way past the form `expression` that `joined_expression_refused` refuses, by where it stands;
/// `refused` holds every such form of the statement. Each way keeps the rows of the source as
/// written, and docs/project-package.md shows it. PostgreSQL and MySQL only.
pub fn refused_form_way(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    expression: &ProjectSQLExpression,
    refused: &[(Span, &ProjectSQLExpression)],
    family: &str,
) -> Option<String> {
    use pietto_plan::_project::project_sql_plan_expressions::{
        ProjectSQLExpressionRole as Role, ProjectSQLSite as Site,
    };
    if !matches!(family, "postgres" | "mysql") {
        return None;
    }
    const PAGE: &str = "docs/project-package.md#a-form-beside-a-join";
    let site = expression.site();
    let here = |e: &ProjectSQLExpression| Arc::ptr_eq(e.site().r#ref(), site.r#ref());
    // The operands of a form that comparisons replace where it stands.
    let read: HashMap<_, _> = plan.expressions.iter().map(|e| (e.r#ref(), e)).collect();
    let operands = |form: &ProjectSQLExpression| -> Vec<&ProjectSQLExpression> {
        let refs: Vec<&Arc<Ref>> = match form {
            E::ProjectSQLBetween(chain) => vec![&chain.value, &chain.lower, &chain.upper],
            E::ProjectSQLMembership(list) if !list.options.is_empty() => {
                std::iter::once(&list.value).chain(&list.options).collect()
            }
            E::ProjectSQLScalarCall(call) if call.callee_symbol.name == "same_value" => {
                call.arguments.iter().collect()
            }
            _ => Vec::new(),
        };
        refs.iter().filter_map(|r| read.get(r).copied()).collect()
    };
    let is_none = |e: &&ProjectSQLExpression| {
        matches!(e, E::ProjectSQLLiteral(read)
            if matches!(ast.get(read.expression).value, LiteralValue::None))
    };
    let values = operands(expression);
    let mut types = (values.iter())
        .filter(|e| !is_none(e))
        .map(|e| e.value_type().resolved_type.name.as_str());
    let first = types.next();
    // Its comparisons, and the form in any other query, are refused for their types.
    let typed = types.any(|name| Some(name) != first)
        || family == "mysql"
            && first == Some("Float")
            && !matches!(expression, E::ProjectSQLBetween(_))
            && (values.iter())
                .filter(|e| !matches!(e, E::ProjectSQLLiteral(_) | E::ProjectSQLBoundLiteral(_)))
                .count()
                > 1;
    let join = match &site {
        Site::ProjectSQLMatchSite(on) => plan
            .joins
            .iter()
            .find(|join| join.site.as_ref().is_some_and(|s| Arc::ptr_eq(s, on))),
        _ => None,
    };
    if let Some(join) = join.filter(|join| join.kind == AuthoredJoinKind::Full) {
        let way = refused_full_way(ast, plan, join, family, typed);
        return Some(if typed {
            way
        } else {
            format!(
                "{way} If a project refuses the test there too, {SINGLE_FILE}; that section shows its FULL \
                 JOIN."
            )
        });
    }
    if typed {
        return named_way("PIE-B1003", "comparison_types_not_admitted", family);
    }
    // The comparisons write an operand twice, which a relation read does not allow
    // (`relation_read_limit_exceeded`, PIE-S2370).
    let mut below: HashMap<&Arc<Ref>, Vec<&Arc<Ref>>> = HashMap::new();
    for operand in &plan.operands {
        below
            .entry(&operand.parent)
            .or_default()
            .push(&operand.child);
    }
    let reads_relation = |operand: &ProjectSQLExpression| {
        let mut pending = vec![operand.r#ref()];
        while let Some(parent) = pending.pop() {
            if matches!(
                read.get(parent),
                Some(
                    E::ProjectSQLRelationScalar(_)
                        | E::ProjectSQLRelationExists(_)
                        | E::ProjectSQLRelationMembership(_)
                )
            ) {
                return true;
            }
            pending.extend(below.get(parent).into_iter().flatten());
        }
        false
    };
    // Comparisons pass in every other place, so such a form without another beside it needs no other
    // query. `None` is no operand of a comparison. A list nests one `or` per item, and an
    // expression nests at most 450 levels (PIE-S2006).
    const LONG: usize = 100;
    let in_place = |e: &ProjectSQLExpression| {
        let values = operands(e);
        !values.is_empty()
            && values.len() <= LONG
            && !values.iter().any(&is_none)
            && !values.iter().any(|value| reads_relation(value))
    };
    if refused.iter().all(|(_, e)| !here(e) || in_place(e)) {
        let (form, tests) = match expression {
            E::ProjectSQLBetween(_) => (
                "this chained comparison",
                "`a <= b <= c` as `(a <= b and b <= c)`",
            ),
            E::ProjectSQLScalarCall(_) => (
                "`same_value`",
                "`same_value(a, b)` as `(a is None and b is None or a is not None and b is not None \
                 and a == b)`",
            ),
            _ => (
                "this in-list",
                "`x in (1, 2)` as `(x == 1 or x == 2)` and `x not in (1, 2)` as `(x != 1 and \
                 x != 2)`",
            ),
        };
        // `resolved_comparison_realization`: PIE-B1005 `decimal_comparison_parameters_conflict`.
        let scales = if first == Some("Decimal") {
            format!(
                " No project compares Decimals of two precisions or scales: there, {SINGLE_FILE}."
            )
        } else {
            String::new()
        };
        return Some(format!(
            "A project statement with a JOIN does not admit {form} here: write {tests}, which gives the \
             same rows.{scales}"
        ));
    }
    let form = match expression {
        E::ProjectSQLBetween(_) => "this chained comparison",
        E::ProjectSQLMembership(_) => "this in-list",
        E::ProjectSQLConditional(_) => "this conditional",
        E::ProjectSQLCast(_) => "this cast",
        _ => "this scalar call",
    };
    // A query selects the nested field of an earlier one only beside a JOIN, and `collect` reads an
    // input over rows that no JOIN made. The LEFT JOIN that brings this input back is a JOIN beside
    // the later clauses.
    let nested =
        definition_of(plan, site.owner()).is_some_and(|own| own.exports.iter().any(_nested_port));
    let back = if nested {
        " Where that replaces the input of a nested field or of a `collect`, `left join` this input \
         back by its unique key."
    } else {
        ""
    };
    let stage = helper_query(plan);
    let joined = format!(
        "select the joined rows, with it as a column such as `ok = lower(name) == \"x\"`, in {stage}, then \
         write every later clause in a query that reads that one with `from`."
    );
    let mut rewritten: Option<&ProjectSQLJoin> = None;
    let way = match &site {
        Site::ProjectSQLMatchSite(_) => {
            let join = join?;
            // No earlier query computes a form over a header parameter.
            let filter = if MEMBERSHIP(join.kind).is_some()
                && (plan.expressions.iter())
                    .any(|e| here(e) && matches!(e, E::ProjectSQLParameterRead(_)))
            {
                rewritten = Some(join);
                format!(" {}", parameter_filter_way(join))
            } else {
                String::new()
            };
            format!(
                "A project statement with a JOIN does not admit {form} in a JOIN `on` or a filter before a \
                 JOIN: select it as a column, such as `low = lower(name)`, in {stage} that this one reads \
                 in place of its input, and match the column.{back} {PAGE} shows a form over both sides or \
                 over earlier JOINs.{filter}"
            )
        }
        Site::ProjectSQLJoinedSite(on) if matches!(on.role, Role::Where | Role::Let) => {
            const PLACE: &str = "only directly in a SELECT item, not in its `where` or `let`";
            if nested {
                format!(
                    "A project query with a JOIN admits {form} {PLACE}: {joined}{back} {PAGE} shows it."
                )
            } else {
                format!(
                    "A project query with a JOIN admits {form} {PLACE}: select the joined rows and the \
                     columns it reads in {stage}, then write it and every later clause in a query that \
                     reads that one with `from`."
                )
            }
        }
        Site::ProjectSQLAggregateSite(_) => format!(
            "A project statement with a JOIN admits {form} inside an aggregate only as a column: select it \
             under a name in {stage}, such as `hi = v in (1, 2)`, then aggregate the column in a query \
             that reads that one with `from`, such as `sum(1 for x in group if x.hi)`."
        ),
        Site::ProjectSQLQualifySite(_) if !nested => format!(
            "A project statement with a JOIN does not admit {form} in `qualify`: select the window and the \
             columns the form reads in {stage}, then write the form as a `where`, and any `distinct`, \
             order and limit, in a query that reads that one with `from`."
        ),
        Site::ProjectSQLQualifySite(_) => format!(
            "A project statement with a JOIN does not admit {form} in `qualify`: {joined}{back} {PAGE} \
             shows a form over a window."
        ),
        // `sited_admitted` admits them everywhere else.
        _ => return None,
    };
    let beside = if plan.parameters.is_empty() && join.is_none() && captured(plan, site.owner()) {
        " What a `let` with `capture` lines gives is a column of that earlier query too, such as `found = \
         exists seen`."
    } else {
        beside_blocks(plan, site.owner(), rewritten)
    };
    let sums = staged_sum(ast, plan, family);
    // Such as a conditional over Decimals of two scales.
    Some(format!(
        "{way}{beside}{sums} If it is refused there too, {SINGLE_FILE}."
    ))
}

/// The rows of a refused FULL JOIN from the queries that a project emits.
pub fn full_as_union(ast: &Ast, join: &ProjectSQLJoin) -> String {
    let name = &ast.get(join.source.source.r#use.clause).target_binding_name;
    format!(
        "as a `union all` of a `left join` on its condition and of the rows of `{name}` without a match; \
         docs/project-package.md#a-full-join-as-a-union-all shows it."
    )
}

/// The rule of a FULL JOIN `on` that `join` breaks (`full_admissible`), and the way past it; `typed`
/// where the `on` compares values that no query of a project compares.
pub fn refused_full_way(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    join: &ProjectSQLJoin,
    family: &str,
    typed: bool,
) -> String {
    let fields = if family == "mysql" {
        "fields of its two sides that have one type other than Float and are no `TEXT` columns"
    } else {
        "Int or Float fields of its two sides that have one stored type"
    };
    let rest = if !typed {
        format!(
            "Write any other FULL JOIN {}{}",
            full_as_union(ast, join),
            staged_sum(ast, plan, family)
        )
    } else {
        // PostgreSQL compares two Float fields.
        let (project, parameter) = if family == "mysql" {
            ("MySQL project", "")
        } else {
            (
                "project",
                " in place of a literal beside a Date or Decimal field, read a header parameter of the \
                 field's type in the key, in a `let` block; otherwise,",
            )
        };
        format!(
            "No {project} compares these types:{parameter} {SINGLE_FILE}; \
             docs/project-package.md#a-full-join-as-a-union-all shows its FULL JOIN."
        )
    };
    let stage = helper_query(plan);
    let beside = (join.site.as_ref()).map_or("", |on| beside_blocks(plan, &on.owner, None));
    // A MySQL FULL JOIN reads each side twice, and a copy of a JOIN chain holds no parameter
    // (`outer_join_chain_read_limit_exceeded`).
    let copied = if family == "mysql" && !plan.parameters.is_empty() {
        " Where JOINs make the rows of that block, the FULL JOIN reads one more block, which only selects \
         its columns."
    } else {
        ""
    };
    format!(
        "A FULL JOIN `on` takes only equalities, joined by `and`, between {fields}. Put a test over one \
         side in the key of that side, in {stage} that the JOIN reads, such as `k = id if region == 3 \
         else None`.{copied}{beside} {rest}"
    )
}

/// The way past a filter before a JOIN, an `any(...)` or `not any(...)`, that reads a header
/// parameter: the JOIN on its test, which reads the rows once.
pub fn parameter_filter_way(filter: &ProjectSQLJoin) -> String {
    let join = if filter.kind == AuthoredJoinKind::Anti {
        "a `left join` on the same test that keeps the rows without a match"
    } else {
        "an `inner join` on the same test with `select distinct`"
    };
    format!(
        "A header parameter is available only in this query and its `let` blocks, beside which \
         `any(...)` is not available: write the filter, with any JOIN before it, in a `let` block that \
         this query reads with `from`, as {join}. \
         docs/project-package.md#a-filter-that-reads-a-header-parameter shows it."
    )
}

/// The definition of the query of `owner`.
fn definition_of<'a>(
    plan: &'a ProjectSQLPlan,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Option<&'a Arc<ProjectSQLDefinition>> {
    (plan.bindings.definitions.iter()).find(|d| Arc::ptr_eq(&entry_owner(&d.entry), owner))
}

/// Where a way puts its helper query: only a `let` block reads a header parameter.
fn helper_query(plan: &ProjectSQLPlan) -> &'static str {
    if plan.parameters.is_empty() {
        "an earlier query"
    } else {
        "a `let` block"
    }
}

/// Whether the query of `owner` reads a `let` with `capture` lines other than by `collect`.
fn captured(plan: &ProjectSQLPlan, owner: &Arc<ProjectDeclarationOccurrence>) -> bool {
    plan.captures.iter().any(|c| {
        Arc::ptr_eq(&c.edge.capture.outer, owner)
            && !(plan.collects.iter()).any(|read| read.captures.contains(&c.r#ref))
    })
}

/// What a way through a `let` block, which only a header parameter needs, asks of the query of `owner`
/// where this has something that no such block holds: an `any(...)` beside the filter that the way has
/// `rewritten`, an asof JOIN, whose `on` holds a `not any(...)`, an Unnest or a `let` with `capture`
/// lines (PIE-S2334, PIE-S2336, PIE-S2807, PIE-S2366). One that `collect` reads stays beside the block.
pub fn beside_blocks(
    plan: &ProjectSQLPlan,
    owner: &Arc<ProjectDeclarationOccurrence>,
    rewritten: Option<&ProjectSQLJoin>,
) -> &'static str {
    if plan.parameters.is_empty() {
        return "";
    }
    let own = definition_of(plan, owner);
    let joins = plan.joins.iter().any(|join| {
        own.is_some_and(|own| Arc::ptr_eq(&join.definition, &own.r#ref))
            && (MEMBERSHIP(join.kind).is_some()
                && rewritten.is_none_or(|filter| !std::ptr::eq(filter, join.as_ref()))
                || (plan.unnests.iter()).any(|unnest| Arc::ptr_eq(&unnest.join, &join.r#ref)))
    });
    let tests = (plan.expressions.iter())
        .any(|e| matches!(e, E::ProjectSQLAny(_)) && Arc::ptr_eq(e.site().owner(), owner));
    if joins || tests || captured(plan, owner) {
        " No `let` block holds `any(...)`, an asof JOIN, an Unnest or a `let` with `capture` lines: first \
         write these, with the JOINs before them, in an earlier query. Where these or those JOINs read a \
         header parameter, docs/project-package.md#what-no-let-block-holds shows the way."
    } else {
        ""
    }
}

/// How the Int totals of a query that a way changes keep emitting on MySQL, which has no range proof
/// for the column of an earlier query.
pub fn staged_sum(ast: &Ast, plan: &ProjectSQLPlan, family: &str) -> String {
    let has = |function: &str| {
        family == "mysql"
            && plan.aggregates.iter().any(|a| {
                // The total of a Float needs no proof.
                grouping::function_name(ast, &a.source).is_some_and(|name| name == function)
                    && (a.arguments.first())
                        .and_then(|read| plan.expressions.get(read.position as usize))
                        .is_some_and(|read| read.value_type().resolved_type.name == "Int")
            })
    };
    let mut text = String::new();
    if has("sum") {
        text += " On MySQL a `sum(qty)` of an Int that then reads an earlier query is written `sum(qty * 1)`.";
    }
    if has("filtered_sum") {
        text += &format!(" On MySQL write {MYSQL_CONDITIONAL_SUM}.");
    }
    text
}

/// Ordered JOIN chains over admitted inputs with the existing row tail.
/// `nullsafe` holds the refs of the JOIN `on` `same_value` calls a cell
/// admits (rows.nullsafe_join_calls); every other call keeps its limits.
pub fn admitted_join_shape(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    family: &str,
    nullsafe: &HashSet<Arc<Ref>>,
) -> bool {
    if plan.joins.is_empty() || !resulting::boundaries_admitted(plan) {
        return false;
    }
    if !setting::bodies_admitted(plan) {
        return false;
    }
    if plan
        .expressions
        .iter()
        .any(|expression| joined_expression_refused(expression, family, nullsafe))
    {
        return false;
    }
    if !grouping::blocks_admitted(plan, false) || !windowing::blocks_admitted(ast, plan, false) {
        return false;
    }
    let grouped = joined_definitions(plan);
    if grouped.is_empty() {
        return false;
    }
    let tails: IndexMap<&Arc<Ref>, &Arc<ProjectSQLJoinTail>> =
        plan.join_tails.iter().map(|t| (&t.definition, t)).collect();
    if tails.keys().copied().collect::<HashSet<_>>() != grouped.keys().collect::<HashSet<_>>() {
        return false;
    }
    let named = plan
        .bindings
        .definitions
        .iter()
        .any(|item| !grouping::is_source_definition(item));
    if !named || (plan.sources.is_empty() && plan.values_bodies.is_empty()) {
        return false;
    }
    let inputs: HashMap<&Arc<Ref>, &Arc<ProjectSQLJoinInput>> =
        plan.join_inputs.iter().map(|i| (&i.r#ref, i)).collect();
    let ports: HashMap<&Arc<Ref>, &Arc<ProjectSQLJoinPort>> =
        plan.join_ports.iter().map(|p| (&p.r#ref, p)).collect();
    for (definition, joins) in &grouped {
        let tail = tails[definition];
        let last = &joins[joins.len() - 1];
        if !Arc::ptr_eq(&tail.join, &last.r#ref) || tail.ports.len() != tail.fields.len() {
            return false;
        }
        if tail.ports.iter().any(|r| !last.outputs.contains(r)) {
            return false;
        }
        for join in joins {
            if join.rows != EXPECTED_ROWS(join.kind) {
                return false;
            }
            if (join.kind == AuthoredJoinKind::Cross)
                != (join.on.is_none() && join.equalities.is_empty())
            {
                return false;
            }
            let (Some(left), Some(right)) =
                (inputs.get(&join.inputs.0), inputs.get(&join.inputs.1))
            else {
                return false;
            };
            if join.outputs.iter().any(|r| !ports.contains_key(r)) {
                return false;
            }
            if (left.ordinal, right.ordinal) != (0, 1) {
                return false;
            }
            for item in [left, right] {
                if item.producer.is_none() == item.predecessor.is_none()
                    || item.binding_use.is_none() != item.producer.is_none()
                    || item.ports.len() != item.source.source_properties.fields.len()
                {
                    return false;
                }
            }
            let width = left.ports.len() + right.ports.len();
            let expected = if MEMBERSHIP(join.kind).is_some() {
                left.ports.len()
            } else {
                width
            };
            if join.outputs.len() != expected {
                return false;
            }
            let matched: Vec<_> = plan
                .join_ports
                .iter()
                .filter(|p| {
                    Arc::ptr_eq(&p.block, &join.r#ref) && p.kind == ProjectSQLJoinPortKind::Match
                })
                .collect();
            if matched.len() != width
                || matched
                    .iter()
                    .map(|p| &p.r#ref)
                    .ne(left.ports.iter().chain(&right.ports))
            {
                return false;
            }
            for (position, reference) in join.outputs.iter().enumerate() {
                let port = ports[reference];
                if !Arc::ptr_eq(&port.block, &join.r#ref)
                    || port.kind != ProjectSQLJoinPortKind::Output
                    || port.position != position as i64
                    || !Arc::ptr_eq(&port.source, &matched[position].r#ref)
                {
                    return false;
                }
            }
        }
    }
    true
}

/// py: `_project/project_sql_emission_joins.py:362`
/// Pre-match ports the join's own effective ON proves cannot be NULL (see the Python
/// docstring): a conjunct proves its own direct comparison operands, the operand of its
/// `is not None` test, and itself when it is a direct field read; retained relationship
/// equalities prove both ports.
pub fn null_rejected_ports(
    ast: &Ast,
    kind: AuthoredJoinKind,
    equalities: &[Arc<JoinEquality>],
    predicate: Option<&RowValue>,
) -> HashSet<PlanRef> {
    let mut nodes: HashMap<usize, ConditionNode<PlanRef>> = HashMap::new();
    let mut pending: Vec<&RowValue> = predicate.into_iter().collect();
    while let Some(value) = pending.pop() {
        let id = value_id(value);
        if nodes.contains_key(&id) {
            continue;
        }
        let node = match value {
            RowValue::SQLStageReference(v) => {
                ("read".to_owned(), None, vec![], Some(v.port.clone()))
            }
            RowValue::SQLOperation(v) => {
                pending.extend(&v.operands);
                let token = if v.kind == "null_test" {
                    Some(if v.original.negated(ast) {
                        "is_not_null"
                    } else {
                        "is_null"
                    })
                } else {
                    v.original.operator(ast)
                };
                (
                    v.kind.clone(),
                    token.map(str::to_owned),
                    v.operands.iter().map(value_id).collect(),
                    None,
                )
            }
            _ => ("opaque".to_owned(), None, vec![], None),
        };
        nodes.insert(id, node);
    }
    let pairs: Vec<(PlanRef, PlanRef)> = equalities
        .iter()
        .map(|e| (e.left_port.clone(), e.right_port.clone()))
        .collect();
    resolved_null_rejected_ports(kind, &pairs, predicate.map(value_id), &nodes)
}

/// Python `id(value)` of a row value node.
fn value_id(value: &RowValue) -> usize {
    match value {
        RowValue::SQLNull(v) => Arc::as_ptr(v) as usize,
        RowValue::SQLAnchor(v) => Arc::as_ptr(v) as usize,
        RowValue::SQLUnary(v) => Arc::as_ptr(v) as usize,
        RowValue::SQLParameterRead(v) => Arc::as_ptr(v) as usize,
        RowValue::SQLStageReference(v) => Arc::as_ptr(v) as usize,
        RowValue::SQLOperation(v) => Arc::as_ptr(v) as usize,
        RowValue::SQLBlockRead(v) => Arc::as_ptr(v) as usize,
        RowValue::SQLCapturedReference(v) => Arc::as_ptr(v) as usize,
        RowValue::SQLListOperation(v) => Arc::as_ptr(v) as usize,
    }
}

/// py: `_project/project_sql_emission_joins.py:397`
/// One resolved condition node: `(operation, operator token, operand addresses, read port)`.
pub type ConditionNode<P> = (String, Option<String>, Vec<usize>, Option<P>);

/// Original ON proof over resolved nodes; keys retain exact use identity. `equalities` are the
/// retained (left, right) pre-match ports, `predicate` the root node's address.
pub fn resolved_null_rejected_ports<P: Clone + Eq + std::hash::Hash>(
    kind: AuthoredJoinKind,
    equalities: &[(P, P)],
    predicate: Option<usize>,
    nodes: &HashMap<usize, ConditionNode<P>>,
) -> HashSet<P> {
    if kind != AuthoredJoinKind::Inner {
        return HashSet::new();
    }
    let mut proved: HashSet<P> = equalities
        .iter()
        .flat_map(|(l, r)| [l.clone(), r.clone()])
        .collect();
    let mut pending: Vec<usize> = predicate.into_iter().collect();
    let mut seen = HashSet::new();
    while let Some(address) = pending.pop() {
        if !seen.insert(address) {
            continue;
        }
        let (operation, token, operands, port) = &nodes[&address];
        if operation == "logical" && token.as_deref() == Some("and") {
            pending.extend(operands);
        } else if operation == "read" {
            proved.insert(port.clone().expect("a read node has its port"));
        } else if operation == "comparison"
            || (operation == "null_test" && token.as_deref() == Some("is_not_null"))
        {
            for a in operands {
                let (op, _, _, port) = &nodes[a];
                if op == "read" {
                    // A read node always carries its port (`nodes[a][3]`).
                    proved.insert(port.clone().expect("a read node has its port"));
                }
            }
        }
    }
    proved
}

/// py: `_project/project_sql_emission_joins.py:417`
/// The exact realization of one joined port over its pre-match carrier (see the Python
/// docstring).
pub fn port_realization(
    port: &ProjectSQLJoinPort,
    read: &StageColumn,
    outer: bool,
    proved: bool,
) -> Result<Arc<Realization>, (&'static str, &'static str)> {
    use pietto_plan::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    use pietto_project_core::_project::model::ProjectResolvedTypeKind;
    let (evidence, nullability) = match &port.field {
        F::ProjectIROutputFieldOccurrence(f) => (&f.evidence, f.effective_nullability),
        F::ProjectIRJoinedRowField(f) => (&f.evidence, f.effective_nullability),
    };
    let logical = &evidence.resolved_type;
    // `NULLABILITY.get` covers every nullability member.
    if logical.kind != ProjectResolvedTypeKind::Builtin {
        return Err(("PIE-B1004", "join_field_type_missing"));
    }
    resolved_port_realization(
        &logical.name,
        &NULLABILITY(nullability),
        read.realization(),
        outer,
        proved,
    )
}

/// py: `_project/project_sql_emission_joins.py:434`
/// The original pre-match/output physical NULL law over resolved inputs.
pub fn resolved_port_realization(
    tag: &str,
    nullable: &BoolOrStr,
    carrier: &Realization,
    outer: bool,
    proved: bool,
) -> Result<Arc<Realization>, (&'static str, &'static str)> {
    if carrier.tag != tag {
        return Err(("PIE-B1002", "internal_join_port_logical_type_drift"));
    }
    if !outer && *nullable != carrier.nullable {
        return Err(("PIE-B1002", "internal_pre_match_port_nullability_drift"));
    }
    if outer
        && *nullable != BoolOrStr::Bool(true)
        && *nullable != carrier.nullable
        && !(*nullable == BoolOrStr::Bool(false) && proved)
    {
        return Err(("PIE-B1002", "internal_join_output_nullability_drift"));
    }
    Ok(Arc::new(Realization::new(
        &carrier.tag,
        carrier.storage.clone(),
        nullable.clone(),
        carrier.domain.clone(),
        carrier.proven_int_range,
    )))
}

/// py: `_project/project_sql_emission_joins.py:455`
/// Check the published restricted FULL domain; other inputs are non-support (Python's unread
/// `join` dropped).
pub fn full_admissible(
    ast: &Ast,
    equalities: &[Arc<JoinEquality>],
    predicate: Option<&RowValue>,
    family: &str,
) -> Option<(&'static str, &'static str)> {
    let unsupported = Some(("PIE-B1003", "full_join_not_admitted"));
    if !rows::extended_expressions(family) {
        return unsupported;
    }
    let mut leaves: Vec<(Arc<Realization>, Arc<Realization>)> = equalities
        .iter()
        .map(|item| {
            (
                item.left.realization().clone(),
                item.right.realization().clone(),
            )
        })
        .collect();
    let condition = _condition_equalities(ast, predicate, &mut leaves);
    if family == "mysql" {
        if condition.is_some()
            || leaves.is_empty()
            || !leaves.iter().all(|(left, right)| {
                left.tag == right.tag
                    && [left, right].into_iter().all(|v| match v.tag.as_str() {
                        "Int" | "Bool" | "Text" => grouping::mysql_distinct_member(v),
                        "Decimal" => {
                            rows::_decimal_parameters(family, v).is_some()
                                && left.storage == right.storage
                        }
                        "Date" | "Timestamp" | "UUID" => {
                            grouping::grouping_problem(v).is_none()
                                && v.storage.get("kind").is_some_and(|k| {
                                    ["my_date", "my_datetime", "my_uuid_bytes"]
                                        .iter()
                                        .any(|kind| rows::str_is(k, kind))
                                })
                        }
                        "Bytes" => {
                            rows::document_or_bytes_carrier(family, "Bytes", &v.storage, &v.domain)
                        }
                        _ => false,
                    })
            })
        {
            return unsupported;
        }
        return None;
    }
    if let Some(problem) = condition {
        return Some(problem);
    }
    if leaves.is_empty() {
        return Some(("PIE-B1003", "full_join_equality_missing"));
    }
    for (left, right) in &leaves {
        // E6: PostgreSQL's float8 `=` is merge- and hash-joinable and matches -0.0 with 0.0,
        // the Float equality law.
        if [left, right]
            .iter()
            .all(|side| rows::float_carrier(side, Some(family), true))
        {
            continue;
        }
        let full = left
            .storage
            .get("kind")
            .is_some_and(|kind| FULL_STORAGE.iter().any(|k| rows::str_is(kind, k)));
        if left.tag != "Int" || right.tag != "Int" || !full || left.storage != right.storage {
            return Some(("PIE-B1003", "full_join_operand_type_not_admitted"));
        }
    }
    None
}

/// py: `_project/project_sql_emission_joins.py:485`
/// Collect the ordered AND tree of direct cross-input builtin equalities.
pub fn _condition_equalities(
    ast: &Ast,
    predicate: Option<&RowValue>,
    leaves: &mut Vec<(Arc<Realization>, Arc<Realization>)>,
) -> Option<(&'static str, &'static str)> {
    let predicate = predicate?;
    let RowValue::SQLOperation(predicate) = predicate else {
        return Some(("PIE-B1003", "full_join_condition_not_admitted"));
    };
    if predicate.kind == "logical" {
        if predicate.original.operator(ast) != Some("and") {
            return Some(("PIE-B1003", "full_join_condition_not_admitted"));
        }
        for operand in &predicate.operands {
            if let Some(problem) = _condition_equalities(ast, Some(operand), leaves) {
                return Some(problem);
            }
        }
        return None;
    }
    if predicate.kind != "comparison" || predicate.original.operator(ast) != Some("==") {
        return Some(("PIE-B1003", "full_join_condition_not_admitted"));
    }
    let [left, right] = predicate.operands.as_slice() else {
        panic!("ValueError: a comparison has two operands");
    };
    let (RowValue::SQLStageReference(left), RowValue::SQLStageReference(right)) = (left, right)
    else {
        return Some(("PIE-B1003", "full_join_operand_not_admitted"));
    };
    let same = match (&left.scope, &right.scope) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    if same {
        return Some(("PIE-B1003", "full_join_equality_not_admitted"));
    }
    leaves.push((left.realization.clone(), right.realization.clone()));
    None
}

/// py: `_project/project_sql_emission_joins.py:514`
pub fn join_rule(kind: AuthoredJoinKind) -> &'static str {
    if MEMBERSHIP(kind).is_some() {
        return "R11";
    }
    match kind {
        AuthoredJoinKind::Full => "R09",
        AuthoredJoinKind::Left | AuthoredJoinKind::Right => "R08",
        _ => "R07",
    }
}

/// py: `_project/project_sql_emission_joins.py:524`
/// Rule attribution for the retained JOIN demand families (`family`: `entry.family.value`; the
/// Python `plan` argument is unread).
pub fn demand_rule(family: &str) -> Option<&'static str> {
    match family {
        "join_rows"
        | "match_input"
        | "match_field"
        | "output_field"
        | "relationship_equality"
        | "single_match"
        | "proof_context" => Some("R07"),
        "post_match_scope" => Some("R08"),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_joins.py:539`
#[derive(Debug)]
pub struct CompiledJoinSubject {
    pub r#ref: Arc<CompiledIRReference>,
    pub kind: pietto_ast::ast_nodes::AuthoredJoinKind,
    pub on: Option<Arc<CompiledIRReference>>,
}
impl PartialEq for CompiledJoinSubject {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledJoinSubject {}
impl std::hash::Hash for CompiledJoinSubject {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_sql_emission_joins.py:546`
#[derive(Debug)]
pub struct CompiledJoinPart {
    pub r#ref: Arc<CompiledIRReference>,
}
impl PartialEq for CompiledJoinPart {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledJoinPart {}
impl std::hash::Hash for CompiledJoinPart {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// One input's image to `build_compiled_unit`: `(producer, source, symbol, columns, use)` as
/// `_emit_compiled` gathers them (the producer, the compiled source's reference when it is
/// one, the input alias, the producer's reads, the input's scope use).
pub type CompiledJoinImage = (
    Producer,
    Option<Arc<CompiledIRReference>>,
    Arc<SQLSymbol>,
    Vec<crate::py::StageColumnOrNestedRead>,
    Arc<crate::_project::project_sql_emission_scopes::ScopeUse>,
);

/// py: `_project/project_sql_emission_joins.py:550`
/// Construct the original binary JOIN carriers from resolved input images.
///
/// # Errors
/// `CompiledError("COMPILED_JOIN_…")` (or `COMPILED_UNNEST_READ`) for a JOIN the compiled
/// semantics cannot image, or the Python exception class a malformed record raises.
pub fn build_compiled_unit(
    plan: &pietto_plan::_project::project_sql_plan::CompiledSQLPlan,
    record: &pietto_project_base::_project::project_compiled_schema::Record,
    images: &[CompiledJoinImage],
    predicate: Option<RowValue>,
) -> Result<Arc<JoinBody>, SchemaError> {
    use crate::_project::project_sql_emission_nested as collecting;
    use crate::_project::project_sql_emission_results::PortObject;
    use crate::py::StageColumnOrNestedRead as Read;
    use pietto_project_base::_project::project_compiled_schema::CompiledError;
    use pietto_semantic::semantic::model::EffectiveNullability;
    let fail = |category: &str| SchemaError::Compiled(CompiledError::new(category));
    let (key_error, value_error, type_error) = (
        || SchemaError::Python("KeyError"),
        || SchemaError::Python("ValueError"),
        || SchemaError::Python("TypeError"),
    );
    let index_error = || SchemaError::Python("IndexError");
    // The compiled originals carry their own operators; the laws' project branches never run.
    let ast = Ast::default();
    let (records, refs) = (&plan.ir.completed.root.records, &plan.references);
    let facts: IndexMap<&Address, _> = (plan.ir.completed.facts.iter())
        .map(|f| (&*f.address, f))
        .collect();
    let at = |value: &Value| value.address().cloned().ok_or_else(key_error);
    let reference = |value: &Value| refs.get(&at(value)?).cloned().ok_or_else(key_error);
    let record_at = |value: &Value| records.get(&at(value)?).ok_or_else(key_error);
    let tuple = |value: &Value| match value {
        Value::Tuple(items) => Ok(items.clone()),
        _ => Err(type_error()),
    };
    let int = |value: &Value| match value {
        Value::Int(number) => Ok(*number),
        _ => Err(type_error()),
    };
    let family = match records
        .get(&Address::new("target", 0))
        .ok_or_else(key_error)?
        .get("family")?
    {
        Value::Str(family) => family.clone(),
        _ => return Err(type_error()),
    };
    let layout = tuple(record.get("layout")?)?;
    let [name, labels, _aliases, _final, index] = layout.as_slice() else {
        return Err(value_error());
    };
    let index = int(index)?;
    let addresses = tuple(record.get("inputs")?)?;
    let mut inputs = Vec::new();
    for (ordinal, (address, (producer, source, symbol, columns, r#use))) in
        addresses.iter().zip(images).enumerate()
    {
        inputs.push(Arc::new(JoinInput {
            original: OrCompiled::Compiled(Arc::new(CompiledJoinPart {
                r#ref: reference(address)?,
            })),
            ordinal: ordinal as i64,
            r#use: Some(r#use.clone()),
            producer: producer.clone(),
            symbol: symbol.clone(),
            columns: columns.clone(),
            ports: (r#use.bindings.iter())
                .map(|p| p.input_port.compiled().r#ref.clone().into())
                .collect(),
            source: source.clone().map(Into::into),
        }));
    }
    if addresses.len() != images.len() {
        return Err(value_error());
    }
    let [left_input, right_input] = inputs.as_slice() else {
        return Err(fail("COMPILED_JOIN_ARITY"));
    };
    let by_use: Vec<(Address, &Arc<JoinInput>)> = (addresses.iter())
        .map(&at)
        .zip(&inputs)
        .map(|(a, i)| a.map(|a| (a, i)))
        .collect::<Result<_, _>>()?;
    // `read(address)`: (input, its column at the port's ordinal, that column's input port).
    let read =
        |address: &Value| -> Result<(Arc<JoinInput>, Read, Arc<CompiledSQLPort>), SchemaError> {
            let item = record_at(address)?;
            let port = record_at(item.get("port")?)?;
            let used = at(item.get("use")?)?;
            let source = (by_use.iter().rev())
                .find(|(a, _)| *a == used)
                .map(|(_, i)| (*i).clone())
                .ok_or_else(key_error)?;
            let ordinal = usize::try_from(int(port.get("ordinal")?)?).map_err(|_| index_error())?;
            let column = source
                .columns
                .get(ordinal)
                .cloned()
                .ok_or_else(index_error)?;
            let r#use = source.r#use.as_ref().expect("a compiled input has its use");
            let bound = r#use.bindings.get(ordinal).ok_or_else(index_error)?;
            let input_port = bound.input_port.compiled().clone();
            Ok((source, column, input_port))
        };
    let stage = |column: &Read| match column {
        Read::StageColumn(column) => Ok(column.clone()),
        Read::NestedRead(_) => Err(SchemaError::Python("AttributeError")),
    };
    let mut equalities = Vec::new();
    for address in tuple(record.get("equalities")?)? {
        let item = record_at(&address)?;
        let (left, left_column, left_port) = read(item.get("left")?)?;
        let (right, right_column, right_port) = read(item.get("right")?)?;
        let (left_column, right_column) = (stage(&left_column)?, stage(&right_column)?);
        if left_column.realization().tag != right_column.realization().tag {
            return Err(fail("COMPILED_JOIN_EQUALITY_TYPE"));
        }
        equalities.push(Arc::new(JoinEquality {
            original: OrCompiled::Compiled(Arc::new(CompiledJoinPart {
                r#ref: reference(&address)?,
            })),
            left: left_column,
            right: right_column,
            left_port: left_port.r#ref.clone().into(),
            right_port: right_port.r#ref.clone().into(),
            left_scope: Some(left.symbol.clone()),
            right_scope: Some(right.symbol.clone()),
        }));
    }
    let kind = match record.get("kind")? {
        Value::Str(kind) => AuthoredJoinKind::from_value(kind),
        _ => None,
    }
    .ok_or_else(value_error)?;
    let subject = Arc::new(CompiledJoinSubject {
        r#ref: reference(&Value::Address(record.address.clone()))?,
        kind,
        on: match record.get("predicate")? {
            Value::None => None,
            on => Some(reference(on)?),
        },
    });
    if (kind == AuthoredJoinKind::Cross) != (equalities.is_empty() && predicate.is_none()) {
        return Err(fail("COMPILED_JOIN_CONDITION"));
    }
    if let Some(predicate) = &predicate {
        let physical = rows::realization_of(&ast, predicate, &family);
        if physical.tag != "Bool"
            || !physical
                .domain
                .get("kind")
                .is_some_and(|kind| rows::str_is(kind, "bool01"))
        {
            return Err(fail("COMPILED_JOIN_PREDICATE"));
        }
    }
    if kind == AuthoredJoinKind::Full
        && full_admissible(&ast, &equalities, predicate.as_ref(), &family).is_some()
    {
        return Err(fail("COMPILED_JOIN_FULL_DOMAIN"));
    }
    let rejected = null_rejected_ports(&ast, kind, &equalities, predicate.as_ref());
    let mut columns = Vec::new();
    for (position, address) in tuple(record.get("outputs")?)?.iter().enumerate() {
        let port = plan.ports.get(&at(address)?).ok_or_else(key_error)?.clone();
        let value = record_at(record_at(address)?.get("source")?)?;
        let object = PortObject::Compiled(port.clone());
        if value.address.kind == "port" {
            let scanned = if matches!(kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti) {
                &inputs[..1]
            } else {
                &inputs[..]
            };
            let pairs: Vec<(&Arc<JoinInput>, usize, _)> = (scanned.iter())
                .flat_map(|source| {
                    let r#use = source.r#use.as_ref().expect("a compiled input has its use");
                    (r#use.bindings.iter().enumerate()).map(move |(i, b)| (source, i, b))
                })
                .collect();
            let Some((source, i, binding)) = pairs.get(position) else {
                return Err(fail("COMPILED_JOIN_COLUMN"));
            };
            let expected = refs.get(&value.address).ok_or_else(key_error)?;
            if !Arc::ptr_eq(&binding.canonical.compiled().r#ref, expected) {
                return Err(fail("COMPILED_JOIN_COLUMN"));
            }
            let Read::NestedRead(actual) = source.columns.get(*i).ok_or_else(index_error)? else {
                return Err(fail("COMPILED_UNNEST_READ"));
            };
            columns.push(JoinOutput::Withheld(Arc::new(unnesting::WithheldPort {
                position: position as i64,
                port: object,
                read: Some(actual.clone()),
            })));
            continue;
        }
        let (source, actual, r#match) = read(value.get("input")?)?;
        let actual = match actual {
            Read::NestedRead(actual) => {
                columns.push(JoinOutput::Group(collecting::carry_group(
                    &actual,
                    &object,
                    position as i64,
                    false,
                    &object,
                    None,
                )));
                continue;
            }
            Read::StageColumn(actual) => actual,
        };
        let fact = facts.get(&at(address)?).ok_or_else(key_error)?;
        let nullable = match fact.value_type.nullability {
            EffectiveNullability::NonNull => BoolOrStr::Bool(false),
            EffectiveNullability::Nullable => BoolOrStr::Bool(true),
            EffectiveNullability::Unknown => BoolOrStr::Str("unknown".to_owned()),
        };
        let proved = rejected.contains(&PlanRef::from(r#match.r#ref.clone()));
        let expected = resolved_port_realization(
            &fact.value_type.resolved_type.name,
            &nullable,
            actual.realization(),
            true,
            proved,
        );
        let realization = fact
            .realization
            .as_ref()
            .ok_or(SchemaError::Python("AttributeError"))?;
        match expected {
            Ok(expected)
                if expected.tag == realization.tag
                    && expected.storage == realization.storage
                    && expected.nullable == realization.nullable
                    && expected.domain == realization.domain => {}
            _ => return Err(fail("COMPILED_JOIN_REALIZATION")),
        }
        let mut terminal = (*actual).clone();
        terminal.position = position as i64;
        terminal.name = port.identity.name.clone();
        terminal.terminal = port.r#ref.clone().into();
        terminal.realization = fact.realization.clone();
        terminal.scope = None;
        columns.push(JoinOutput::Column(Arc::new(JoinColumn {
            position: position as i64,
            port: OrCompiled::Compiled(port.clone()),
            r#match: OrCompiled::Compiled(r#match),
            label: port.identity.name.clone(),
            symbol: SQLSymbol::new(
                position as i64,
                port.r#ref.clone(),
                port.identity.name.clone(),
            ),
            column: Arc::new(terminal),
            scope: Some(source.symbol.clone()),
            read: actual,
        })));
    }
    let labels = tuple(labels)?;
    let published: Vec<&JoinOutput> = (columns.iter())
        .filter(|c| !matches!(c, JoinOutput::Withheld(_)))
        .collect();
    if published.len() != labels.len() {
        return Err(value_error());
    }
    let cte_columns = (published.iter().zip(&labels).enumerate())
        .map(|(i, (c, label))| {
            let Value::Str(label) = label else {
                return Err(type_error());
            };
            let port = match c {
                JoinOutput::Column(c) => c.port.r#ref(),
                JoinOutput::Group(c) => c.port().plan_ref(),
                JoinOutput::Withheld(_) => unreachable!("withheld ports are not published"),
            };
            Ok(SQLSymbol::new(i as i64, port, label.clone()))
        })
        .collect::<Result<_, SchemaError>>()?;
    let Value::Str(name) = name else {
        return Err(type_error());
    };
    let membership = MEMBERSHIP(kind);
    Ok(Arc::new(JoinBody {
        index,
        inputs: (left_input.clone(), right_input.clone()),
        equalities,
        predicate,
        columns,
        symbol: SQLSymbol::new(index, subject.r#ref.clone(), name.clone()),
        cte_columns,
        membership,
        sentinel: membership.map(|_| subject.r#ref.clone().into()),
        join: OrCompiled::Compiled(subject),
    }))
}
